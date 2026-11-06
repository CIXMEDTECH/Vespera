//! Temporary share links for a private site: `/?share=<token>` sets a cookie
//! that lets the visitor see the public pages, as a guest, until it expires.

use anyhow::Result;
use axum::http::{HeaderMap, header};
use parking_lot::RwLock;
use sqlx::AnyPool;

use crate::auth::{random_token, sha256_hex};
use crate::db::{models, now};
use crate::state::St;

pub const COOKIE: &str = "vespera_share";
const TOKEN_KEY: &str = "share_token";
const EXPIRES_KEY: &str = "share_expires_at";
/// Longest a link may stay valid.
pub const MAX_HOURS: i64 = 24 * 90;

#[derive(Clone)]
pub struct Share {
    pub token: String,
    pub expires_at: i64,
}

static CURRENT: RwLock<Option<Share>> = RwLock::new(None);

pub async fn load(pool: &AnyPool) -> Result<()> {
    let all = models::settings_all(pool).await?;
    let share = match (all.get(TOKEN_KEY), all.get(EXPIRES_KEY).and_then(|v| v.parse().ok())) {
        (Some(token), Some(expires_at)) if !token.is_empty() => Some(Share { token: token.clone(), expires_at }),
        _ => None,
    };
    *CURRENT.write() = share;
    Ok(())
}

/// The current link, unless it has expired.
pub fn current() -> Option<Share> {
    CURRENT.read().clone().filter(|s| s.expires_at > now())
}

pub async fn create(pool: &AnyPool, hours: i64) -> Result<Share> {
    let share = Share { token: random_token(24), expires_at: now() + hours.clamp(1, MAX_HOURS) * 3600 };
    models::setting_set(pool, TOKEN_KEY, &share.token).await?;
    models::setting_set(pool, EXPIRES_KEY, &share.expires_at.to_string()).await?;
    *CURRENT.write() = Some(share.clone());
    Ok(share)
}

pub async fn revoke(pool: &AnyPool) -> Result<()> {
    models::setting_set(pool, TOKEN_KEY, "").await?;
    models::setting_set(pool, EXPIRES_KEY, "0").await?;
    *CURRENT.write() = None;
    Ok(())
}

/// Whether `token` is the current, unexpired link. Compares digests so the
/// comparison time says nothing about the token.
pub fn valid(token: &str) -> bool {
    current().is_some_and(|s| !token.is_empty() && sha256_hex(token) == sha256_hex(&s.token))
}

/// Whether the request carries a valid share cookie.
/// Whether a share cookie lets this visitor in: never on a strictly private panel.
pub fn allowed(st: &St, headers: &HeaderMap) -> bool {
    !st.settings().strict_private && granted(headers)
}

fn granted(headers: &HeaderMap) -> bool {
    headers
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.split(';'))
        .filter_map(|c| c.trim().split_once('='))
        .any(|(k, v)| k == COOKIE && valid(v))
}

/// Cookie for a valid link, expiring with it.
pub fn cookie(token: &str, secure: bool) -> Option<String> {
    let s = current().filter(|_| valid(token))?;
    Some(format!(
        "{COOKIE}={token}; Path=/; HttpOnly; SameSite=Lax; Max-Age={}{}",
        (s.expires_at - now()).max(0),
        if secure { "; Secure" } else { "" }
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validity() {
        *CURRENT.write() = Some(Share { token: "abc".into(), expires_at: now() + 60 });
        assert!(valid("abc"));
        assert!(!valid("abd"));
        assert!(!valid(""));
        let mut h = HeaderMap::new();
        h.insert(header::COOKIE, "a=1; vespera_share=abc".parse().unwrap());
        assert!(granted(&h));
        assert!(cookie("abc", true).unwrap().ends_with("; Secure"));
        *CURRENT.write() = Some(Share { token: "abc".into(), expires_at: now() - 1 });
        assert!(!valid("abc"));
        assert!(!granted(&h));
        *CURRENT.write() = None;
    }
}
