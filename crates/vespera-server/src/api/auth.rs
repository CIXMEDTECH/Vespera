use axum::Json;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::json;

use crate::alert::AlertEvent;
use crate::auth::{self, AdminUser, ClientIp};
use crate::db::models::{self, Session};
use crate::db::now;
use crate::error::{ApiError, ApiResult};
use crate::passkey::{self, LoginAttempt, Site, Stored};
use crate::state::St;

#[derive(Deserialize)]
pub struct LoginReq {
    username: String,
    password: String,
    #[serde(default)]
    totp: String,
}

pub async fn login(
    State(st): State<St>,
    headers: HeaderMap,
    ClientIp(ip): ClientIp,
    Json(req): Json<LoginReq>,
) -> ApiResult<Response> {
    if st.limiter.blocked(&ip) {
        return Err(ApiError::new(StatusCode::TOO_MANY_REQUESTS, "too many failed attempts, try again later"));
    }
    let ua = user_agent(&headers);
    let notify = |username: &str, ok: bool| {
        let _ = st.alerts.try_send(AlertEvent::AdminLogin {
            username: username.to_string(),
            ip: ip.clone(),
            ok,
            user_agent: ua.clone(),
        });
    };
    let user = models::user_by_name(&st.meta.pool, req.username.trim()).await?;
    // Always run a verification to keep timing similar for unknown users.
    let ok = match &user {
        Some(u) => auth::verify_password_async(&req.password, &u.password_hash).await,
        None => {
            auth::verify_password_async(&req.password, auth::dummy_hash()).await;
            false
        }
    };
    let Some(user) = user.filter(|_| ok) else {
        st.limiter.fail(&ip);
        notify(req.username.trim(), false);
        models::audit(&st.meta.pool, "login_failed", &format!("user={}", req.username.trim()), &ip).await;
        return Err(ApiError::new(StatusCode::UNAUTHORIZED, "invalid username or password"));
    };
    if let Some(secret) = &user.totp_secret {
        if req.totp.trim().is_empty() {
            return Ok(
                (StatusCode::UNAUTHORIZED, Json(json!({"error": "totp required", "need_totp": true}))).into_response()
            );
        }
        if !auth::check_totp(secret, &user.username, &req.totp) {
            st.limiter.fail(&ip);
            notify(&user.username, false);
            models::audit(&st.meta.pool, "login_failed", &format!("user={} (bad totp)", user.username), &ip).await;
            return Ok(
                (StatusCode::UNAUTHORIZED, Json(json!({"error": "invalid code", "need_totp": true}))).into_response()
            );
        }
    }
    notify(&user.username, true);
    issue_session(&st, &headers, &ip, user.id, &user.username, &ua, "login").await
}

/// The caller proved who they are: open a session and hand out its cookie.
async fn issue_session(
    st: &St,
    headers: &HeaderMap,
    ip: &str,
    user_id: i64,
    username: &str,
    user_agent: &str,
    audit_action: &str,
) -> ApiResult<Response> {
    st.limiter.reset(ip);
    let token = auth::random_token(32);
    let token_hash = auth::sha256_hex(&token);
    let t = now();
    let settings = st.settings();
    models::session_insert(
        &st.meta.pool,
        &Session {
            token_hash: token_hash.clone(),
            user_id,
            ip: ip.to_string(),
            user_agent: user_agent.to_string(),
            created_at: t,
            last_seen: t,
            expires_at: t + settings.session_ttl_secs(),
        },
    )
    .await?;
    models::sessions_trim(&st.meta.pool, user_id, &token_hash, settings.session_max).await?;
    models::audit(&st.meta.pool, audit_action, &format!("user={username}"), ip).await;
    let cookie = auth::session_cookie(&token, auth::is_https(headers));
    Ok((
        [(header::SET_COOKIE, cookie)],
        Json(json!({"ok": true, "username": username, "admin_path": format!("/{}", st.admin_path())})),
    )
        .into_response())
}

fn user_agent(headers: &HeaderMap) -> String {
    headers.get(header::USER_AGENT).and_then(|v| v.to_str().ok()).unwrap_or("").chars().take(256).collect()
}

pub async fn logout(State(st): State<St>, headers: HeaderMap) -> ApiResult<Response> {
    if let Some(token) = auth::cookie_token(&headers) {
        models::session_delete(&st.meta.pool, &auth::sha256_hex(&token)).await?;
    }
    Ok(([(header::SET_COOKIE, auth::clear_cookie())], Json(json!({"ok": true}))).into_response())
}

pub async fn me(State(st): State<St>, user: AdminUser) -> ApiResult<Json<serde_json::Value>> {
    let u = models::user_get(&st.meta.pool, user.id).await?.ok_or_else(ApiError::unauthorized)?;
    Ok(Json(json!({
        "id": u.id, "username": u.username, "totp_enabled": u.totp_secret.is_some(),
        // Only signed-in admins learn where the admin UI is.
        "admin_path": format!("/{}", st.admin_path()),
    })))
}

#[derive(Deserialize)]
pub struct PasswordReq {
    old_password: String,
    new_password: String,
    #[serde(default)]
    username: Option<String>,
}

pub async fn change_password(
    State(st): State<St>,
    user: AdminUser,
    ClientIp(ip): ClientIp,
    Json(req): Json<PasswordReq>,
) -> ApiResult<Json<serde_json::Value>> {
    let u = models::user_get(&st.meta.pool, user.id).await?.ok_or_else(ApiError::unauthorized)?;
    if !auth::verify_password_async(&req.old_password, &u.password_hash).await {
        return Err(ApiError::bad_request("current password is incorrect"));
    }
    auth::validate_password(&req.new_password)?;
    models::user_set_password(&st.meta.pool, u.id, &auth::hash_password_async(&req.new_password).await?).await?;
    if let Some(name) = req.username.map(|n| n.trim().to_string()).filter(|n| !n.is_empty() && *n != u.username) {
        sqlx::query("UPDATE users SET username=$1 WHERE id=$2").bind(&name).bind(u.id).execute(&st.meta.pool).await?;
    }
    // Sign out every other session.
    models::sessions_delete_user(&st.meta.pool, u.id, Some(&user.token_hash)).await?;
    models::audit(&st.meta.pool, "password_changed", &format!("user={}", u.username), &ip).await;
    Ok(Json(json!({"ok": true})))
}

pub async fn totp_setup(State(st): State<St>, user: AdminUser) -> ApiResult<Json<serde_json::Value>> {
    let secret = auth::new_totp_secret();
    let url = auth::totp_for(&secret, &user.username)?.get_url();
    st.pending_totp.lock().insert(user.id, secret.clone());
    Ok(Json(json!({"secret": secret, "otpauth_url": url})))
}

#[derive(Deserialize)]
pub struct CodeReq {
    #[serde(default)]
    code: String,
    #[serde(default)]
    password: String,
}

pub async fn totp_enable(
    State(st): State<St>,
    user: AdminUser,
    ClientIp(ip): ClientIp,
    Json(req): Json<CodeReq>,
) -> ApiResult<Json<serde_json::Value>> {
    let secret =
        st.pending_totp.lock().get(&user.id).cloned().ok_or_else(|| ApiError::bad_request("run setup first"))?;
    if !auth::check_totp(&secret, &user.username, &req.code) {
        return Err(ApiError::bad_request("invalid code"));
    }
    models::user_set_totp(&st.meta.pool, user.id, Some(&secret)).await?;
    st.pending_totp.lock().remove(&user.id);
    models::audit(&st.meta.pool, "2fa_enabled", &format!("user={}", user.username), &ip).await;
    Ok(Json(json!({"ok": true})))
}

pub async fn totp_disable(
    State(st): State<St>,
    user: AdminUser,
    ClientIp(ip): ClientIp,
    Json(req): Json<CodeReq>,
) -> ApiResult<Json<serde_json::Value>> {
    let u = models::user_get(&st.meta.pool, user.id).await?.ok_or_else(ApiError::unauthorized)?;
    if !auth::verify_password_async(&req.password, &u.password_hash).await {
        return Err(ApiError::bad_request("password is incorrect"));
    }
    models::user_set_totp(&st.meta.pool, user.id, None).await?;
    models::audit(&st.meta.pool, "2fa_disabled", &format!("user={}", user.username), &ip).await;
    Ok(Json(json!({"ok": true})))
}

#[derive(Deserialize)]
pub struct PasskeyOptionsReq {
    password: String,
}

/// Adding a passkey needs the password again: it signs in without one, and without
/// 2FA, so a stolen session must not be able to plant one.
pub async fn passkey_register_options(
    State(st): State<St>,
    user: AdminUser,
    headers: HeaderMap,
    ClientIp(ip): ClientIp,
    Json(req): Json<PasskeyOptionsReq>,
) -> ApiResult<Json<serde_json::Value>> {
    if st.limiter.blocked(&ip) {
        return Err(ApiError::new(StatusCode::TOO_MANY_REQUESTS, "too many failed attempts, try again later"));
    }
    let u = models::user_get(&st.meta.pool, user.id).await?.ok_or_else(ApiError::unauthorized)?;
    if !auth::verify_password_async(&req.password, &u.password_hash).await {
        st.limiter.fail(&ip);
        return Err(ApiError::bad_request("password is incorrect"));
    }
    let site = Site::of(&headers)?;
    let handle = models::user_webauthn_handle(&st.meta.pool, u.id, &passkey::new_handle()).await?;
    let existing: Vec<String> = models::passkeys_of(&st.meta.pool, u.id)
        .await?
        .into_iter()
        .filter(|p| p.rp_id == site.rp_id)
        .map(|p| p.id)
        .collect();
    Ok(Json(st.passkeys.start_registration(&site, &u.username, &handle, &existing)?))
}

#[derive(Deserialize)]
pub struct PasskeyRegisterReq {
    name: String,
    credential: serde_json::Value,
}

pub async fn passkey_register_verify(
    State(st): State<St>,
    user: AdminUser,
    headers: HeaderMap,
    ClientIp(ip): ClientIp,
    Json(req): Json<PasskeyRegisterReq>,
) -> ApiResult<Json<serde_json::Value>> {
    let site = Site::of(&headers)?;
    let handle = models::user_webauthn_handle(&st.meta.pool, user.id, &passkey::new_handle()).await?;
    let json = serde_json::to_vec(&req.credential).map_err(|e| ApiError::bad_request(e.to_string()))?;
    let cred = st.passkeys.finish_registration(&site, &handle, &json)?;
    let name: String = req.name.trim().chars().take(64).collect();
    let name = if name.is_empty() { "Passkey".to_string() } else { name };
    models::passkey_insert(
        &st.meta.pool,
        &models::PasskeyRow {
            id: cred.id,
            user_id: user.id,
            name: name.clone(),
            rp_id: site.rp_id,
            static_state: cred.static_state,
            dynamic_state: cred.dynamic_state,
            created_at: now(),
            last_used: None,
        },
    )
    .await?;
    models::audit(&st.meta.pool, "passkey_added", &format!("user={} name={name}", user.username), &ip).await;
    Ok(Json(json!({"ok": true})))
}

pub async fn passkeys_list(State(st): State<St>, user: AdminUser) -> ApiResult<Json<Vec<serde_json::Value>>> {
    let rows = models::passkeys_of(&st.meta.pool, user.id).await?;
    Ok(Json(
        rows.iter()
            .map(|p| {
                json!({
                    "id": p.id, "name": p.name, "rp_id": p.rp_id, "created_at": p.created_at, "last_used": p.last_used,
                })
            })
            .collect(),
    ))
}

pub async fn passkey_delete(
    State(st): State<St>,
    user: AdminUser,
    ClientIp(ip): ClientIp,
    Path(id): Path<String>,
) -> ApiResult<Json<serde_json::Value>> {
    if !models::passkey_delete(&st.meta.pool, user.id, &id).await? {
        return Err(ApiError::not_found());
    }
    models::audit(&st.meta.pool, "passkey_removed", &format!("user={}", user.username), &ip).await;
    Ok(Json(json!({"ok": true})))
}

pub async fn passkey_login_options(
    State(st): State<St>,
    headers: HeaderMap,
    ClientIp(ip): ClientIp,
) -> ApiResult<Json<serde_json::Value>> {
    if st.limiter.blocked(&ip) {
        return Err(ApiError::new(StatusCode::TOO_MANY_REQUESTS, "too many failed attempts, try again later"));
    }
    Ok(Json(st.passkeys.start_login(&Site::of(&headers)?)?))
}

/// A verified passkey signs in without a password or 2FA code: it requires user
/// verification, so it already is two factors.
pub async fn passkey_login_verify(
    State(st): State<St>,
    headers: HeaderMap,
    ClientIp(ip): ClientIp,
    body: axum::body::Bytes,
) -> ApiResult<Response> {
    if st.limiter.blocked(&ip) {
        return Err(ApiError::new(StatusCode::TOO_MANY_REQUESTS, "too many failed attempts, try again later"));
    }
    let ua = user_agent(&headers);
    let site = Site::of(&headers)?;
    let result = async {
        let attempt = LoginAttempt::parse(&body)?;
        let server = st.passkeys.take_login(&attempt)?;
        let cred_id = attempt.credential_id();
        let denied = || ApiError::new(StatusCode::UNAUTHORIZED, "passkey verification failed");
        let row = models::passkey_get(&st.meta.pool, &cred_id).await?.ok_or_else(denied)?;
        if row.rp_id != site.rp_id {
            return Err(denied());
        }
        let handle = models::webauthn_handle_of(&st.meta.pool, row.user_id).await?.ok_or_else(denied)?;
        let stored = Stored { static_state: &row.static_state, dynamic_state: &row.dynamic_state };
        let dynamic = attempt.verify(&site, server, stored, &handle)?;
        let user = models::user_get(&st.meta.pool, row.user_id).await?.ok_or_else(denied)?;
        models::passkey_used(&st.meta.pool, &cred_id, &dynamic).await?;
        Ok::<_, ApiError>(user)
    }
    .await;
    let notify = |username: &str, ok: bool| {
        let _ = st.alerts.try_send(AlertEvent::AdminLogin {
            username: username.to_string(),
            ip: ip.clone(),
            ok,
            user_agent: ua.clone(),
        });
    };
    match result {
        Ok(user) => {
            notify(&user.username, true);
            issue_session(&st, &headers, &ip, user.id, &user.username, &ua, "login_passkey").await
        }
        Err(e) => {
            st.limiter.fail(&ip);
            notify("passkey", false);
            models::audit(&st.meta.pool, "login_failed", "passkey", &ip).await;
            Err(e)
        }
    }
}
