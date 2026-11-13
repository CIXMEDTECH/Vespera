//! Muted nodes: notifications about them are still recorded, but not sent. Muting
//! and lifting a mute happen from the dashboard's list of recent notifications.

use axum::Json;
use axum::extract::{Path, State};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::auth::{AdminUser, ClientIp};
use crate::db::models;
use crate::db::now;
use crate::error::{ApiError, ApiResult};
use crate::state::St;

/// Longest timed mute; anything longer is asked for as permanent.
const MAX_SECS: i64 = 366 * 86400;

/// The mutes still on, newest first.
pub fn active(st: &St) -> Vec<Value> {
    let t = now();
    let mutes = st.mutes.read().clone();
    let mut rows: Vec<&models::MuteRow> = mutes.values().filter(|m| crate::state::mute_covers(m, t)).collect();
    rows.sort_by_key(|m| std::cmp::Reverse(m.created_at));
    rows.into_iter()
        .map(
            |m| json!({"node_id": m.node_id, "node_name": st.hub.node(m.node_id).map(|n| n.name), "until": m.until_ts}),
        )
        .collect()
}

#[derive(Deserialize)]
pub struct MuteReq {
    /// Seconds from now; `null` mutes until it is lifted.
    duration_s: Option<i64>,
}

pub async fn set(
    State(st): State<St>,
    _u: AdminUser,
    ClientIp(ip): ClientIp,
    Path(node_id): Path<i64>,
    Json(req): Json<MuteReq>,
) -> ApiResult<Json<Value>> {
    let node = st.hub.node(node_id).ok_or_else(ApiError::not_found)?;
    if req.duration_s.is_some_and(|d| !(60..=MAX_SECS).contains(&d)) {
        return Err(ApiError::bad_request("duration must be between a minute and a year, or null for permanent"));
    }
    models::mute_set(&st.meta.pool, node_id, req.duration_s.map(|d| now() + d)).await?;
    st.reload_mutes().await?;
    let length = req.duration_s.map_or("permanently".to_string(), |d| format!("for {d}s"));
    models::audit(&st.meta.pool, "node_muted", &format!("{} {length}", node.name), &ip).await;
    Ok(Json(json!({"ok": true})))
}

pub async fn delete(
    State(st): State<St>,
    _u: AdminUser,
    ClientIp(ip): ClientIp,
    Path(node_id): Path<i64>,
) -> ApiResult<Json<Value>> {
    if !models::mute_delete(&st.meta.pool, node_id).await? {
        return Err(ApiError::not_found());
    }
    st.reload_mutes().await?;
    let name = st.hub.node(node_id).map(|n| n.name).unwrap_or_else(|| format!("#{node_id}"));
    models::audit(&st.meta.pool, "node_unmuted", &name, &ip).await;
    Ok(Json(json!({"ok": true})))
}
