//! Muted nodes: their notifications are still recorded, but not sent. Unlike a
//! maintenance window, a mute does not change how outages are judged.

use axum::Json;
use axum::extract::{Path, Query, State};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::auth::{AdminUser, ClientIp};
use crate::db::models;
use crate::db::now;
use crate::error::{ApiError, ApiResult};
use crate::state::St;

/// Longest timed mute; anything longer is asked for as permanent.
const MAX_SECS: i64 = 366 * 86400;

pub fn mute_json(st: &St, m: &models::MuteRow) -> Value {
    json!({
        "node_id": m.node_id,
        "node_name": st.hub.node(m.node_id).map(|n| n.name),
        "until": m.until_ts,
        "kinds": m.kinds(),
        "reason": m.reason,
        "created_at": m.created_at,
    })
}

pub async fn list(State(st): State<St>, _u: AdminUser) -> Json<Vec<Value>> {
    let t = now();
    let mutes = st.mutes.read().clone();
    let mut rows: Vec<&models::MuteRow> = mutes.values().filter(|m| m.until_ts.is_none_or(|u| u > t)).collect();
    rows.sort_by_key(|m| std::cmp::Reverse(m.created_at));
    Json(rows.into_iter().map(|m| mute_json(&st, m)).collect())
}

#[derive(Deserialize)]
pub struct MuteReq {
    /// Seconds from now; `null` mutes until it is lifted.
    duration_s: Option<i64>,
    /// Rule kinds to mute; empty for all but the security ones.
    #[serde(default)]
    kinds: Vec<String>,
    #[serde(default)]
    reason: String,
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
    let mut kinds = req.kinds;
    kinds.sort();
    kinds.dedup();
    if let Some(bad) = kinds.iter().find(|k| !crate::alert::NODE_KINDS.contains(&k.as_str())) {
        return Err(ApiError::bad_request(format!("unknown kind {bad:?}")));
    }
    let reason: String = req.reason.trim().chars().take(200).collect();
    let until = req.duration_s.map(|d| now() + d);
    models::mute_set(&st.meta.pool, node_id, until, &kinds, &reason).await?;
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

#[derive(Deserialize)]
pub struct EventsQuery {
    node_id: Option<i64>,
    limit: Option<i64>,
}

/// The latest notifications, sent or muted.
pub async fn events(State(st): State<St>, _u: AdminUser, Query(q): Query<EventsQuery>) -> ApiResult<Json<Vec<Value>>> {
    let rows = models::alert_events_recent(&st.meta.pool, q.node_id, q.limit.unwrap_or(50).clamp(1, 500)).await?;
    Ok(Json(
        rows.into_iter()
            .map(|e| {
                let node_name = e.node_id.and_then(|id| st.hub.node(id)).map(|n| n.name);
                json!({
                    "id": e.id, "ts": e.ts, "kind": e.kind, "rule_id": e.rule_id, "node_id": e.node_id,
                    "node_name": node_name, "title": e.title, "body": e.body, "muted": e.muted != 0, "error": e.error,
                })
            })
            .collect(),
    ))
}
