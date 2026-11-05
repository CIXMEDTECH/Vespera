//! Passkeys: WebAuthn registration and discoverable login. Ceremonies live in
//! memory for a short time and can be completed once.
//!
//! The relying party is the host the panel was reached at, so a panel with
//! several names works; a passkey only works on the name it was created on.

use std::net::IpAddr;
use std::num::NonZeroU32;

use axum::http::{HeaderMap, StatusCode, header};
use parking_lot::Mutex;
use serde_json::Value;
use webauthn_rp::bin::{Decode, Encode};
use webauthn_rp::request::auth::AuthenticationVerificationOptions;
use webauthn_rp::request::register::{
    CredProtect, PublicKeyCredentialUserEntity, RegistrationVerificationOptions, USER_HANDLE_MAX_LEN, UserHandle64,
    Username,
};
use webauthn_rp::request::{
    AsciiDomain, BackupReq, ExtensionInfo, FixedCapHashSet, InsertResult, PublicKeyCredentialDescriptor, RpId,
};
use webauthn_rp::response::register::{CompressedPubKey, DynamicState, StaticState};
use webauthn_rp::response::{AuthTransports, CredentialId};
use webauthn_rp::{
    AuthenticatedCredential, DiscoverableAuthentication64, DiscoverableAuthenticationServerState,
    DiscoverableCredentialRequestOptions, PublicKeyCredentialCreationOptions, Registration, RegistrationServerState,
};

use crate::error::{ApiError, ApiResult};

/// How long a browser has to finish a ceremony.
const TIMEOUT_MS: NonZeroU32 = NonZeroU32::new(120_000).unwrap();
/// Ceremonies kept at once; expired ones make room.
const MAX_PENDING: usize = 4096;

type PubKey = CompressedPubKey<[u8; 32], [u8; 32], [u8; 48], Vec<u8>>;

fn failed() -> ApiError {
    ApiError::new(StatusCode::UNAUTHORIZED, "passkey verification failed")
}

/// Who the browser thinks it is talking to.
pub struct Site {
    pub rp_id: String,
    rp: RpId,
    origin: String,
}

impl Site {
    pub fn of(headers: &HeaderMap) -> ApiResult<Self> {
        let host = headers
            .get("x-forwarded-host")
            .or_else(|| headers.get(header::HOST))
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.split(',').next())
            .unwrap_or("");
        let mut site = Self::parse(host.trim())?;
        // Proxies often forward the host without its port; the browser's own word
        // for it fills that in, as long as the name itself is the same.
        if let Some(origin) = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()).map(str::to_ascii_lowercase)
            && let Some(rest) = origin.strip_prefix("https://")
            && rest.rsplit_once(':').map_or(rest, |(name, _)| name) == site.rp_id
        {
            site.origin = origin;
        }
        Ok(site)
    }

    /// `host` is a `Host` header value. Browsers allow WebAuthn over https, and on
    /// localhost over http too, and never on a bare IP address.
    fn parse(host: &str) -> ApiResult<Self> {
        let host = host.to_ascii_lowercase();
        let name = host.rsplit_once(':').map_or(host.as_str(), |(name, _)| name);
        let unusable = || ApiError::bad_request("passkeys need the panel to be reached by a domain name");
        if name.is_empty() || name.starts_with('[') || name.parse::<IpAddr>().is_ok() {
            return Err(unusable());
        }
        let domain = AsciiDomain::try_from(name.to_string()).map_err(|_| unusable())?;
        let local = name == "localhost" || name.ends_with(".localhost");
        let origin = format!("{}://{host}", if local { "http" } else { "https" });
        Ok(Self { rp_id: name.to_string(), rp: RpId::Domain(domain), origin })
    }
}

/// A credential ready to be stored; hex encoded like everything passkey in the database.
#[derive(Debug)]
pub struct NewCredential {
    pub id: String,
    pub static_state: String,
    pub dynamic_state: String,
}

/// What is stored about a credential, as login needs it.
pub struct Stored<'a> {
    pub static_state: &'a str,
    pub dynamic_state: &'a str,
}

pub fn new_handle() -> String {
    hex::encode(UserHandle64::new())
}

fn parse_handle(s: &str) -> Option<UserHandle64> {
    let bytes: [u8; USER_HANDLE_MAX_LEN] = hex::decode(s).ok()?.try_into().ok()?;
    UserHandle64::decode(bytes).ok()
}

fn dynamic_hex(d: DynamicState) -> Result<String, ApiError> {
    d.encode().map(hex::encode).map_err(|_| failed())
}

pub struct Ceremonies {
    reg: Mutex<FixedCapHashSet<RegistrationServerState<USER_HANDLE_MAX_LEN>>>,
    auth: Mutex<FixedCapHashSet<DiscoverableAuthenticationServerState>>,
}

impl Default for Ceremonies {
    fn default() -> Self {
        Self { reg: Mutex::new(FixedCapHashSet::new(MAX_PENDING)), auth: Mutex::new(FixedCapHashSet::new(MAX_PENDING)) }
    }
}

fn started(r: InsertResult) -> ApiResult<()> {
    match r {
        InsertResult::Success => Ok(()),
        _ => Err(ApiError::new(StatusCode::TOO_MANY_REQUESTS, "too many passkey requests, try again later")),
    }
}

impl Ceremonies {
    /// Options for `navigator.credentials.create`. `exclude` holds the raw ids the user
    /// already has here, so one authenticator does not register twice.
    pub fn start_registration(
        &self,
        site: &Site,
        username: &str,
        handle: &str,
        exclude: &[String],
    ) -> ApiResult<Value> {
        let id = parse_handle(handle).ok_or_else(failed)?;
        let name = Username::try_from(username).or_else(|_| Username::try_from("admin")).map_err(|_| failed())?;
        let user = PublicKeyCredentialUserEntity { name, id: &id, display_name: None };
        let exclude = exclude
            .iter()
            .filter_map(|c| {
                let id = CredentialId::<Vec<u8>>::decode(hex::decode(c).ok()?).ok()?;
                Some(PublicKeyCredentialDescriptor { id, transports: AuthTransports::decode(0).ok()? })
            })
            .collect();
        let mut options = PublicKeyCredentialCreationOptions::passkey(&site.rp, user, exclude);
        options.timeout = TIMEOUT_MS;
        // Ask for the strictest policy without enforcing it: browsers refuse authenticators
        // that lack credProtect when it is enforced, which rules out most platform passkeys.
        // Login requires user verification either way.
        options.extensions.cred_protect = CredProtect::UserVerificationRequired(ExtensionInfo::AllowDontEnforceValue);
        let (server, client) = options.start_ceremony().map_err(|_| failed())?;
        started(self.reg.lock().insert_or_replace_all_expired(server))?;
        serde_json::to_value(&client).map_err(|_| failed())
    }

    /// Check a new credential against the ceremony it answers, for the user `handle`.
    pub fn finish_registration(&self, site: &Site, handle: &str, json: &[u8]) -> ApiResult<NewCredential> {
        let reg = Registration::from_json_relaxed(json).map_err(|_| failed())?;
        let challenge = reg.challenge_relaxed().map_err(|_| failed())?;
        let server = self.reg.lock().take(&challenge).ok_or_else(failed)?;
        let options = RegistrationVerificationOptions::<&str, &str> {
            allowed_origins: &[site.origin.as_str()],
            error_on_unsolicited_extensions: false,
            ..Default::default()
        };
        let cred = server.verify(&site.rp, &reg, &options).map_err(|e| {
            tracing::debug!("passkey registration rejected: {e}");
            failed()
        })?;
        if hex::encode(cred.user_id()) != handle {
            return Err(failed());
        }
        Ok(NewCredential {
            id: hex::encode(cred.id()),
            static_state: cred.static_state().encode().map(hex::encode).map_err(|_| failed())?,
            dynamic_state: dynamic_hex(cred.dynamic_state())?,
        })
    }

    /// Options for `navigator.credentials.get`; any passkey for this site may answer.
    pub fn start_login(&self, site: &Site) -> ApiResult<Value> {
        let mut options = DiscoverableCredentialRequestOptions::passkey(&site.rp);
        options.0.timeout = TIMEOUT_MS;
        let (server, client) = options.start_ceremony().map_err(|_| failed())?;
        started(self.auth.lock().insert_or_replace_all_expired(server))?;
        serde_json::to_value(&client).map_err(|_| failed())
    }

    /// Spend the ceremony a login answers, whatever comes of it.
    pub fn take_login(&self, attempt: &LoginAttempt) -> ApiResult<DiscoverableAuthenticationServerState> {
        let challenge = attempt.0.challenge_relaxed().map_err(|_| failed())?;
        self.auth.lock().take(&challenge).ok_or_else(failed)
    }
}

/// A browser's answer to a login ceremony, not yet verified.
pub struct LoginAttempt(DiscoverableAuthentication64);

impl LoginAttempt {
    pub fn parse(json: &[u8]) -> ApiResult<Self> {
        DiscoverableAuthentication64::from_json_relaxed(json).map(Self).map_err(|_| failed())
    }

    /// The credential it claims to be from.
    pub fn credential_id(&self) -> String {
        hex::encode(self.0.raw_id())
    }

    /// Check the signature; returns the new dynamic state to store.
    pub fn verify(
        &self,
        site: &Site,
        server: DiscoverableAuthenticationServerState,
        stored: Stored<'_>,
        handle: &str,
    ) -> ApiResult<String> {
        if hex::encode(self.0.response().user_handle()) != handle {
            return Err(failed());
        }
        let user = parse_handle(handle).ok_or_else(failed)?;
        let static_state = hex::decode(stored.static_state).map_err(|_| failed())?;
        let static_state = StaticState::<PubKey>::decode(static_state.as_slice()).map_err(|_| failed())?;
        let dynamic: [u8; 7] =
            hex::decode(stored.dynamic_state).ok().and_then(|d| d.try_into().ok()).ok_or_else(failed)?;
        let dynamic = DynamicState::decode(dynamic).map_err(|_| failed())?;
        let mut cred =
            AuthenticatedCredential::new(self.0.raw_id(), &user, static_state, dynamic).map_err(|_| failed())?;
        let options = AuthenticationVerificationOptions::<&str, &str> {
            allowed_origins: &[site.origin.as_str()],
            error_on_unsolicited_extensions: false,
            // Synced passkeys may get backed up after registration.
            backup_requirement: Some(BackupReq::None),
            ..Default::default()
        };
        server.verify(&site.rp, &self.0, &mut cred, &options).map_err(|e| {
            tracing::debug!("passkey login rejected: {e}");
            failed()
        })?;
        dynamic_hex(cred.dynamic_state())
    }
}

#[cfg(test)]
mod tests {
    use data_encoding::BASE64URL_NOPAD as B64;
    use p256::ecdsa::signature::Signer;
    use p256::ecdsa::{Signature, SigningKey};
    use serde_json::json;
    use sha2::{Digest, Sha256};

    use super::*;

    const UP: u8 = 0x01;
    const UV: u8 = 0x04;
    const AT: u8 = 0x40;

    /// A minimal ES256 authenticator and browser in one.
    struct Authenticator {
        key: SigningKey,
        cred_id: Vec<u8>,
        handle: String,
    }

    fn client_data(kind: &str, challenge: &str, origin: &str) -> Vec<u8> {
        format!(r#"{{"type":"{kind}","challenge":"{challenge}","origin":"{origin}","crossOrigin":false}}"#).into_bytes()
    }

    fn auth_data(rp_id: &str, flags: u8, count: u32) -> Vec<u8> {
        let mut d = Sha256::digest(rp_id.as_bytes()).to_vec();
        d.push(flags);
        d.extend_from_slice(&count.to_be_bytes());
        d
    }

    /// CBOR byte string of a length below 256.
    fn cbor_bytes(b: &[u8]) -> Vec<u8> {
        let mut out = if b.len() < 24 { vec![0x40 + b.len() as u8] } else { vec![0x58, b.len() as u8] };
        out.extend_from_slice(b);
        out
    }

    impl Authenticator {
        fn new(handle: &str) -> Self {
            let key = SigningKey::random(&mut rand::rngs::OsRng);
            Self { key, cred_id: vec![7; 32], handle: handle.to_string() }
        }

        fn cose_key(&self) -> Vec<u8> {
            let point = self.key.verifying_key().to_encoded_point(false);
            let mut k = vec![0xa5, 0x01, 0x02, 0x03, 0x26, 0x20, 0x01, 0x21];
            k.extend(cbor_bytes(point.x().unwrap()));
            k.push(0x22);
            k.extend(cbor_bytes(point.y().unwrap()));
            k
        }

        fn create(&self, options: &Value, origin: &str, rp_id: &str) -> Vec<u8> {
            let challenge = options["challenge"].as_str().unwrap();
            let cdj = client_data("webauthn.create", challenge, origin);
            let mut data = auth_data(rp_id, UP | UV | AT, 0);
            data.extend_from_slice(&[0; 16]);
            data.extend_from_slice(&(self.cred_id.len() as u16).to_be_bytes());
            data.extend_from_slice(&self.cred_id);
            data.extend(self.cose_key());
            let mut att = vec![0xa3, 0x63];
            att.extend_from_slice(b"fmt");
            att.extend_from_slice(&[0x64]);
            att.extend_from_slice(b"none");
            att.push(0x67);
            att.extend_from_slice(b"attStmt");
            att.push(0xa0);
            att.push(0x68);
            att.extend_from_slice(b"authData");
            att.extend(cbor_bytes(&data));
            let id = B64.encode(&self.cred_id);
            serde_json::to_vec(&json!({
                "id": id, "rawId": id, "type": "public-key", "clientExtensionResults": {},
                "response": {
                    "clientDataJSON": B64.encode(&cdj),
                    "attestationObject": B64.encode(&att),
                    "transports": ["internal"],
                },
            }))
            .unwrap()
        }

        fn get(&self, options: &Value, origin: &str, rp_id: &str, flags: u8) -> Vec<u8> {
            let cdj = client_data("webauthn.get", options["challenge"].as_str().unwrap(), origin);
            let data = auth_data(rp_id, flags, 0);
            let mut signed = data.clone();
            signed.extend_from_slice(&Sha256::digest(&cdj));
            let sig: Signature = self.key.sign(&signed);
            let id = B64.encode(&self.cred_id);
            serde_json::to_vec(&json!({
                "id": id, "rawId": id, "type": "public-key", "clientExtensionResults": {},
                "response": {
                    "clientDataJSON": B64.encode(&cdj),
                    "authenticatorData": B64.encode(&data),
                    "signature": B64.encode(sig.to_der().as_bytes()),
                    "userHandle": B64.encode(&hex::decode(&self.handle).unwrap()),
                },
            }))
            .unwrap()
        }
    }

    fn registered() -> (Ceremonies, Site, Authenticator, NewCredential) {
        let c = Ceremonies::default();
        let site = Site::parse("panel.example.com:8443").unwrap();
        let handle = new_handle();
        let a = Authenticator::new(&handle);
        let options = c.start_registration(&site, "admin", &handle, &[]).unwrap();
        let body = a.create(&options, &site.origin, &site.rp_id);
        let cred = c.finish_registration(&site, &handle, &body).unwrap();
        (c, site, a, cred)
    }

    fn login(c: &Ceremonies, site: &Site, a: &Authenticator, cred: &NewCredential, body: &[u8]) -> ApiResult<String> {
        let attempt = LoginAttempt::parse(body)?;
        let server = c.take_login(&attempt)?;
        let stored = Stored { static_state: &cred.static_state, dynamic_state: &cred.dynamic_state };
        attempt.verify(site, server, stored, &a.handle)
    }

    #[test]
    fn site_from_host() {
        let s = Site::parse("Panel.Example.com:8443").unwrap();
        assert_eq!((s.rp_id.as_str(), s.origin.as_str()), ("panel.example.com", "https://panel.example.com:8443"));
        let s = Site::parse("localhost:5173").unwrap();
        assert_eq!((s.rp_id.as_str(), s.origin.as_str()), ("localhost", "http://localhost:5173"));
        for bad in ["", "1.2.3.4", "1.2.3.4:25880", "[::1]:25880"] {
            assert!(Site::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn site_takes_only_the_port_from_the_origin_header() {
        let site = |host: &str, origin: &str| {
            let mut h = HeaderMap::new();
            h.insert(header::HOST, host.parse().unwrap());
            h.insert(header::ORIGIN, origin.parse().unwrap());
            Site::of(&h).unwrap().origin
        };
        assert_eq!(site("a.example.com", "https://a.example.com:8443"), "https://a.example.com:8443");
        assert_eq!(site("a.example.com", "https://evil.example.net:8443"), "https://a.example.com");
        assert_eq!(site("a.example.com", "http://a.example.com:8443"), "https://a.example.com");
    }

    #[test]
    fn registers_and_logs_in() {
        let (c, site, a, cred) = registered();
        assert_eq!(cred.id, hex::encode(&a.cred_id));
        let options = c.start_login(&site).unwrap();
        let body = a.get(&options, &site.origin, &site.rp_id, UP | UV);
        assert_eq!(LoginAttempt::parse(&body).unwrap().credential_id(), cred.id);
        assert!(login(&c, &site, &a, &cred, &body).is_ok());
    }

    #[test]
    fn registration_does_not_enforce_cred_protect() {
        let site = Site::parse("panel.example.com").unwrap();
        let options = Ceremonies::default().start_registration(&site, "admin", &new_handle(), &[]).unwrap();
        assert_eq!(options["extensions"]["credentialProtectionPolicy"], "userVerificationRequired");
        assert_eq!(options["extensions"]["enforceCredentialProtectionPolicy"], false);
        assert_eq!(options["authenticatorSelection"]["userVerification"], "required");
    }

    #[test]
    fn registration_rejects_a_wrong_user_or_origin() {
        let c = Ceremonies::default();
        let site = Site::parse("panel.example.com").unwrap();
        let handle = new_handle();
        let a = Authenticator::new(&handle);
        let options = c.start_registration(&site, "admin", &handle, &[]).unwrap();
        let body = a.create(&options, &site.origin, &site.rp_id);
        assert!(c.finish_registration(&site, &new_handle(), &body).is_err());
        let options = c.start_registration(&site, "admin", &handle, &[]).unwrap();
        let body = a.create(&options, "https://evil.example.net", &site.rp_id);
        assert!(c.finish_registration(&site, &handle, &body).is_err());
    }

    #[test]
    fn login_rejects_a_wrong_origin() {
        let (c, site, a, cred) = registered();
        let options = c.start_login(&site).unwrap();
        let body = a.get(&options, "https://evil.example.net", &site.rp_id, UP | UV);
        assert!(login(&c, &site, &a, &cred, &body).is_err());
    }

    #[test]
    fn login_rejects_a_wrong_rp_id() {
        let (c, site, a, cred) = registered();
        let options = c.start_login(&site).unwrap();
        let body = a.get(&options, &site.origin, "evil.example.net", UP | UV);
        assert!(login(&c, &site, &a, &cred, &body).is_err());
    }

    #[test]
    fn login_requires_user_verification() {
        let (c, site, a, cred) = registered();
        let options = c.start_login(&site).unwrap();
        let body = a.get(&options, &site.origin, &site.rp_id, UP);
        assert!(login(&c, &site, &a, &cred, &body).is_err());
    }

    #[test]
    fn login_rejects_a_replay() {
        let (c, site, a, cred) = registered();
        let options = c.start_login(&site).unwrap();
        let body = a.get(&options, &site.origin, &site.rp_id, UP | UV);
        assert!(login(&c, &site, &a, &cred, &body).is_ok());
        assert!(login(&c, &site, &a, &cred, &body).is_err());
    }

    #[test]
    fn login_rejects_another_key() {
        let (c, site, a, cred) = registered();
        let options = c.start_login(&site).unwrap();
        let other = Authenticator { key: SigningKey::random(&mut rand::rngs::OsRng), ..Authenticator::new(&a.handle) };
        let body = other.get(&options, &site.origin, &site.rp_id, UP | UV);
        assert!(login(&c, &site, &a, &cred, &body).is_err());
    }
}
