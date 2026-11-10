//! Passwords (argon2id), sessions (random token in an HttpOnly cookie, SHA-256
//! stored server side), TOTP, login rate limiting and the admin extractor.

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};

use argon2::Argon2;
use argon2::password_hash::rand_core::OsRng;
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use axum::extract::{ConnectInfo, FromRequestParts};
use axum::http::request::Parts;
use axum::http::{HeaderMap, Method, header};
use parking_lot::Mutex;
use rand::RngCore;
use sha2::{Digest, Sha256};
use totp_rs::{Algorithm, Secret, TOTP};

use crate::consts::{SESSION_COOKIE, SESSION_COOKIE_MAX_AGE_SECS};
use crate::db::{models, now};
use crate::error::ApiError;
use crate::state::St;

pub fn hash_password(password: &str) -> anyhow::Result<String> {
    let salt = SaltString::generate(&mut OsRng);
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map(|h| h.to_string())
        .map_err(|e| anyhow::anyhow!("hash password: {e}"))
}

/// A real argon2 hash used to spend the same time on unknown usernames.
pub fn dummy_hash() -> &'static str {
    static H: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    H.get_or_init(|| hash_password("vespera-dummy-password").unwrap_or_default())
}

/// [`verify_password`] on the blocking pool: Argon2 takes tens of milliseconds.
pub async fn verify_password_async(password: &str, hash: &str) -> bool {
    let (password, hash) = (password.to_string(), hash.to_string());
    tokio::task::spawn_blocking(move || verify_password(&password, &hash)).await.unwrap_or(false)
}

/// [`hash_password`] on the blocking pool.
pub async fn hash_password_async(password: &str) -> anyhow::Result<String> {
    let password = password.to_string();
    tokio::task::spawn_blocking(move || hash_password(&password)).await?
}

pub fn verify_password(password: &str, hash: &str) -> bool {
    PasswordHash::new(hash).is_ok_and(|h| Argon2::default().verify_password(password.as_bytes(), &h).is_ok())
}

pub fn random_token(bytes: usize) -> String {
    let mut buf = vec![0u8; bytes];
    rand::thread_rng().fill_bytes(&mut buf);
    hex::encode(buf)
}

/// Human-friendly random password: 16 chars from an unambiguous alphabet.
pub fn random_password() -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZabcdefghijkmnpqrstuvwxyz23456789";
    let mut buf = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut buf);
    buf.iter().map(|b| ALPHABET[*b as usize % ALPHABET.len()] as char).collect()
}

pub fn sha256_hex(s: &str) -> String {
    hex::encode(Sha256::digest(s.as_bytes()))
}

pub fn validate_password(p: &str) -> Result<(), ApiError> {
    if p.chars().count() < 8 || p.len() > 256 {
        return Err(ApiError::bad_request("password must be 8-256 characters"));
    }
    Ok(())
}

pub fn totp_for(secret_b32: &str, username: &str) -> anyhow::Result<TOTP> {
    let bytes =
        Secret::Encoded(secret_b32.to_string()).to_bytes().map_err(|e| anyhow::anyhow!("totp secret: {e:?}"))?;
    let account = username.replace(':', "_");
    TOTP::new(Algorithm::SHA1, 6, 1, 30, bytes, Some("Vespera".into()), account)
        .map_err(|e| anyhow::anyhow!("totp: {e}"))
}

pub fn new_totp_secret() -> String {
    Secret::generate_secret().to_encoded().to_string()
}

pub fn check_totp(secret_b32: &str, username: &str, code: &str) -> bool {
    let code: String = code.chars().filter(|c| c.is_ascii_digit()).collect();
    totp_for(secret_b32, username).ok().and_then(|t| t.check_current(&code).ok()).unwrap_or(false)
}

/// Client IP, honoring `X-Real-IP` / `X-Forwarded-For` only from private or loopback peers.
pub fn client_ip(headers: &HeaderMap, peer: Option<SocketAddr>) -> String {
    let peer_ip = peer.map(|p| p.ip());
    let trusted = peer_ip.is_none_or(|ip| match ip {
        IpAddr::V4(v4) => v4.is_loopback() || v4.is_private() || v4.is_link_local(),
        IpAddr::V6(v6) => v6.is_loopback() || (v6.segments()[0] & 0xfe00) == 0xfc00,
    });
    if trusted {
        let fwd = headers
            .get("x-real-ip")
            .and_then(|v| v.to_str().ok())
            .map(|s| s.trim().to_string())
            .or_else(|| {
                headers
                    .get("x-forwarded-for")
                    .and_then(|v| v.to_str().ok())
                    .and_then(|s| s.split(',').next())
                    .map(|s| s.trim().to_string())
            })
            .filter(|s| s.parse::<IpAddr>().is_ok());
        if let Some(ip) = fwd {
            return ip;
        }
    }
    peer_ip.map(|ip| ip.to_string()).unwrap_or_default()
}

pub fn cookie_token(headers: &HeaderMap) -> Option<String> {
    headers.get_all(header::COOKIE).iter().filter_map(|v| v.to_str().ok()).flat_map(|v| v.split(';')).find_map(|c| {
        let (k, v) = c.trim().split_once('=')?;
        (k == SESSION_COOKIE && !v.is_empty()).then(|| v.to_string())
    })
}

pub fn is_https(headers: &HeaderMap) -> bool {
    headers.get("x-forwarded-proto").and_then(|v| v.to_str().ok()).is_some_and(|p| p.eq_ignore_ascii_case("https"))
}

pub fn session_cookie(token: &str, secure: bool) -> String {
    format!(
        "{SESSION_COOKIE}={token}; Path=/; HttpOnly; SameSite=Lax; Max-Age={SESSION_COOKIE_MAX_AGE_SECS}{}",
        if secure { "; Secure" } else { "" }
    )
}

pub fn clear_cookie() -> String {
    format!("{SESSION_COOKIE}=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0")
}

/// Look up the admin session for a request, refreshing it when stale.
pub async fn session_user(st: &St, headers: &HeaderMap, ip: &str) -> Option<AdminUser> {
    let token = cookie_token(headers)?;
    let hash = sha256_hex(&token);
    let (id, username, last_seen) = models::session_user(&st.meta.pool, &hash).await.ok()??;
    let t = now();
    if t - last_seen > 300 {
        let _ = models::session_touch(&st.meta.pool, &hash, ip, t + st.settings().session_ttl_secs()).await;
    }
    Some(AdminUser { id, username, token_hash: hash })
}

/// Whether a request comes with a live session. Read only, for pages and files that
/// are no sign of activity.
pub async fn is_admin(st: &St, headers: &HeaderMap) -> bool {
    let Some(token) = cookie_token(headers) else { return false };
    matches!(models::session_get(&st.meta.pool, &sha256_hex(&token)).await, Ok(Some(_)))
}

#[derive(Debug, Clone)]
pub struct AdminUser {
    pub id: i64,
    pub username: String,
    pub token_hash: String,
}

/// Rejects cross-site state-changing requests: the `Origin` header, when
/// present, must match `Host`.
pub fn same_origin(method: &Method, headers: &HeaderMap) -> bool {
    if matches!(*method, Method::GET | Method::HEAD | Method::OPTIONS) {
        return true;
    }
    let Some(origin) = headers.get(header::ORIGIN).and_then(|v| v.to_str().ok()) else { return true };
    let host = headers
        .get("x-forwarded-host")
        .or_else(|| headers.get(header::HOST))
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let origin_host = origin.split("://").nth(1).unwrap_or(origin);
    origin_host.eq_ignore_ascii_case(host)
}

impl FromRequestParts<St> for AdminUser {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, st: &St) -> Result<Self, Self::Rejection> {
        if !same_origin(&parts.method, &parts.headers) {
            return Err(ApiError::forbidden("cross-origin request rejected"));
        }
        let peer = parts.extensions.get::<ConnectInfo<SocketAddr>>().map(|c| c.0);
        let ip = client_ip(&parts.headers, peer);
        session_user(st, &parts.headers, &ip).await.ok_or_else(ApiError::unauthorized)
    }
}

/// Client IP extractor.
pub struct ClientIp(pub String);

impl FromRequestParts<St> for ClientIp {
    type Rejection = ApiError;

    async fn from_request_parts(parts: &mut Parts, _st: &St) -> Result<Self, Self::Rejection> {
        let peer = parts.extensions.get::<ConnectInfo<SocketAddr>>().map(|c| c.0);
        Ok(ClientIp(client_ip(&parts.headers, peer)))
    }
}

/// Per-IP failed login counter: at most 10 failures per 10 minutes.
#[derive(Default)]
pub struct LoginLimiter {
    inner: Mutex<HashMap<String, (u32, i64)>>,
}

impl LoginLimiter {
    const MAX: u32 = 10;
    const WINDOW: i64 = 600;

    pub fn blocked(&self, ip: &str) -> bool {
        let t = now();
        let mut m = self.inner.lock();
        m.retain(|_, (_, start)| t - *start < Self::WINDOW);
        m.get(ip).is_some_and(|(n, _)| *n >= Self::MAX)
    }

    pub fn fail(&self, ip: &str) {
        let t = now();
        let mut m = self.inner.lock();
        let e = m.entry(ip.to_string()).or_insert((0, t));
        e.0 += 1;
    }

    pub fn reset(&self, ip: &str) {
        self.inner.lock().remove(ip);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn password_roundtrip() {
        let h = hash_password("correct horse").unwrap();
        assert!(verify_password("correct horse", &h));
        assert!(!verify_password("wrong", &h));
        assert!(!verify_password("x", "not-a-hash"));
    }

    #[test]
    fn totp_roundtrip() {
        let secret = new_totp_secret();
        let t = totp_for(&secret, "admin").unwrap();
        let code = t.generate_current().unwrap();
        assert!(check_totp(&secret, "admin", &code));
        assert!(!check_totp(&secret, "admin", "000000") || code == "000000");
    }

    #[test]
    fn cookies() {
        let mut h = HeaderMap::new();
        h.insert(header::COOKIE, "a=1; vespera_session=abc; b=2".parse().unwrap());
        assert_eq!(cookie_token(&h).as_deref(), Some("abc"));
    }

    #[test]
    fn forwarded_ip_only_from_private_peer() {
        let mut h = HeaderMap::new();
        h.insert("x-forwarded-for", "203.0.113.9, 10.0.0.1".parse().unwrap());
        assert_eq!(client_ip(&h, Some("127.0.0.1:1".parse().unwrap())), "203.0.113.9");
        assert_eq!(client_ip(&h, Some("198.51.100.1:1".parse().unwrap())), "198.51.100.1");
    }
}
