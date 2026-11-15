//! Public status pages: chosen nodes shown at a custom path, without login.
//! They are published on purpose, so they ignore `private_site` and `hidden`,
//! but not `strict_private`.
//! Only what the page shows leaves here: no IPs, hardware or probe targets.

use std::collections::VecDeque;
use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, State};
use axum::http::HeaderMap;
use chrono::{Days, Local, NaiveDate, NaiveTime, TimeZone};
use serde_json::{Value, json};

use crate::auth::{AdminUser, ClientIp};
use crate::db::models::{self, StatusPageEdit, StatusPageRow};
use crate::db::now;
use crate::error::{ApiError, ApiResult};
use crate::state::St;
use crate::uptime::{self, Downtime};

/// How long a rendered page is served before it is built again.
const CACHE_SECS: i64 = 30;
const HISTORY_DAYS: u64 = 90;
const INCIDENTS_SHOWN: usize = 20;
/// First path segments the panel itself uses.
const RESERVED: &[&str] = &["api", "admin", "login", "node", "latency", "assets", "flags", "logo", "badge"];

/// Whether `s` can be the first path segment of the admin UI.
pub fn valid_admin_path(s: &str) -> bool {
    (1..=48).contains(&s.len())
        && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
        && (s == crate::state::DEFAULT_ADMIN_PATH || !RESERVED.contains(&s))
}

pub fn valid_slug(s: &str) -> bool {
    (1..=48).contains(&s.len())
        && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !s.starts_with('-')
        && !s.ends_with('-')
        && !RESERVED.contains(&s)
}

fn page_json(p: &StatusPageRow) -> Value {
    json!({
        "id": p.id, "slug": p.slug, "title": p.title, "description": p.description, "node_ids": p.node_ids(),
        "task_ids": p.task_ids(), "show_latency": p.show_latency != 0, "enabled": p.enabled != 0,
    })
}

fn validate(st: &St, id: Option<i64>, e: &mut StatusPageEdit) -> ApiResult<()> {
    e.slug = e.slug.trim().trim_matches('/').to_lowercase();
    e.title = e.title.trim().to_string();
    e.description = e.description.trim().to_string();
    if e.title.is_empty() {
        return Err(ApiError::bad_request("title is required"));
    }
    if !valid_slug(&e.slug) {
        return Err(ApiError::bad_request(
            "path must be 1-48 lowercase letters, digits or dashes and not one the panel uses",
        ));
    }
    if e.slug == st.admin_path() || st.status_pages.read().iter().any(|p| p.slug == e.slug && Some(p.id) != id) {
        return Err(ApiError::bad_request("this path is already in use"));
    }
    Ok(())
}

pub async fn list(State(st): State<St>, _u: AdminUser) -> Json<Vec<Value>> {
    Json(st.status_pages.read().iter().map(page_json).collect())
}

pub async fn create(
    State(st): State<St>,
    _u: AdminUser,
    ClientIp(ip): ClientIp,
    Json(mut e): Json<StatusPageEdit>,
) -> ApiResult<Json<Value>> {
    validate(&st, None, &mut e)?;
    let id = models::status_page_insert(&st.meta.pool, &e).await?;
    st.reload_status_pages().await?;
    models::audit(&st.meta.pool, "status_page_created", &e.slug, &ip).await;
    Ok(Json(json!({"id": id})))
}

pub async fn update(
    State(st): State<St>,
    _u: AdminUser,
    ClientIp(ip): ClientIp,
    Path(id): Path<i64>,
    Json(mut e): Json<StatusPageEdit>,
) -> ApiResult<Json<Value>> {
    validate(&st, Some(id), &mut e)?;
    if !models::status_page_update(&st.meta.pool, id, &e).await? {
        return Err(ApiError::not_found());
    }
    st.reload_status_pages().await?;
    models::audit(&st.meta.pool, "status_page_updated", &e.slug, &ip).await;
    Ok(Json(json!({"ok": true})))
}

pub async fn delete(
    State(st): State<St>,
    _u: AdminUser,
    ClientIp(ip): ClientIp,
    Path(id): Path<i64>,
) -> ApiResult<Json<Value>> {
    if !models::status_page_delete(&st.meta.pool, id).await? {
        return Err(ApiError::not_found());
    }
    st.reload_status_pages().await?;
    models::audit(&st.meta.pool, "status_page_deleted", &id.to_string(), &ip).await;
    Ok(Json(json!({"ok": true})))
}

/// The page at `slug`, for anyone.
pub async fn public(State(st): State<St>, headers: HeaderMap, Path(slug): Path<String>) -> ApiResult<Json<Arc<Value>>> {
    // The one thing that overrides publishing a page.
    if st.settings().strict_private && !crate::auth::is_admin(&st, &headers).await {
        return Err(ApiError::not_found());
    }
    let page = st.status_pages.read().iter().find(|p| p.slug == slug && p.enabled != 0).cloned();
    let page = page.ok_or_else(ApiError::not_found)?;
    let t = now();
    if let Some((at, body)) = st.status_cache.lock().get(&slug)
        && t - at < CACHE_SECS
    {
        return Ok(Json(body.clone()));
    }
    let body = Arc::new(render(&st, &page, t).await?);
    st.status_cache.lock().insert(slug, (t, body.clone()));
    Ok(Json(body))
}

fn day_start(d: NaiveDate) -> i64 {
    Local.from_local_datetime(&d.and_time(NaiveTime::MIN)).earliest().map(|x| x.timestamp()).unwrap_or(0)
}

/// Start of each of the last [`HISTORY_DAYS`] local days, oldest first.
fn day_starts() -> Vec<i64> {
    let today = Local::now().date_naive();
    (0..HISTORY_DAYS).rev().filter_map(|i| today.checked_sub_days(Days::new(i))).map(day_start).collect()
}

/// Latest latency and recent loss of one task, from what is kept in memory.
fn ping_summary(ring: Option<&VecDeque<(i64, Option<u32>)>>) -> (Option<f64>, Option<f64>) {
    let Some(ring) = ring.filter(|r| !r.is_empty()) else { return (None, None) };
    let lost = ring.iter().filter(|(_, r)| r.is_none()).count();
    let rtt = ring.back().and_then(|(_, r)| *r).map(|us| (us as f64 / 10.0).round() / 100.0);
    (rtt, Some(100.0 * lost as f64 / ring.len() as f64))
}

async fn render(st: &St, page: &StatusPageRow, t: i64) -> ApiResult<Value> {
    let days = day_starts();
    let history_from = days.first().copied().unwrap_or(t);
    let outages = models::outages_since(&st.meta.pool, history_from).await?;
    let tasks = st.ping_tasks.read().clone();
    let shown: Vec<i64> = page.node_ids();
    let task_ids = page.task_ids();

    let mut names: Vec<(i64, String)> = Vec::new();
    let mut nodes: Vec<Value> = Vec::new();
    let (mut up, mut down, mut planned) = (0, 0, 0);
    for id in &shown {
        let node = st.hub.with(|m| {
            m.get(id).map(|l| {
                let pings: Vec<Value> = tasks
                    .iter()
                    .filter(|x| page.show_latency != 0 && task_ids.contains(&x.id) && x.applies_to(*id))
                    .map(|x| {
                        let (rtt, loss) = ping_summary(l.pings.get(&x.id));
                        json!({"task": x.name, "rtt_ms": rtt, "loss": loss})
                    })
                    .collect();
                (l.node.name.clone(), l.region.clone(), l.online, l.node.created_at, pings)
            })
        });
        let Some((name, region, online, created_at, pings)) = node else { continue };
        let periods: Vec<Downtime> = outages
            .iter()
            .filter(|o| o.node_id == *id)
            .map(|o| Downtime { start: o.started_at, end: o.ended_at, maintenance: o.maintenance != 0 })
            .collect();
        let tracked = st.uptime_since.max(created_at);
        let status = if online {
            up += 1;
            "up"
        } else if st.in_maintenance(*id, t) {
            planned += 1;
            "maintenance"
        } else {
            down += 1;
            "down"
        };
        let bars: Vec<Value> = days
            .iter()
            .enumerate()
            .map(|(i, from)| {
                let to = days.get(i + 1).copied().unwrap_or(t);
                let planned = periods.iter().any(|p| p.maintenance && p.start < to && p.end.is_none_or(|e| e > *from));
                json!({
                    "ts": from,
                    "uptime": uptime::percent(&periods, *from, to, tracked),
                    "down_s": uptime::down_secs(&periods, (*from).max(tracked), to),
                    "planned": planned,
                })
            })
            .collect();
        nodes.push(json!({
            "name": name,
            "region": region,
            "status": status,
            "uptime_24h": uptime::percent(&periods, t - 86400, t, tracked),
            "uptime_30d": uptime::percent(&periods, t - 30 * 86400, t, tracked),
            "uptime_90d": uptime::percent(&periods, history_from, t, tracked),
            "days": bars,
            "pings": pings,
        }));
        names.push((*id, name));
    }

    let incidents: Vec<Value> = outages
        .iter()
        .filter_map(|o| names.iter().find(|(id, _)| *id == o.node_id).map(|(_, name)| (o, name)))
        .take(INCIDENTS_SHOWN)
        .map(|(o, name)| {
            json!({"node": name, "started_at": o.started_at, "ended_at": o.ended_at, "maintenance": o.maintenance != 0})
        })
        .collect();
    let windows = st.maintenance.read().clone();
    let maintenance: Vec<Value> = windows
        .iter()
        .filter(|m| m.ends_at > t)
        .filter(|m| {
            let ids = m.node_ids();
            shown.iter().any(|id| models::node_selected(m.all_nodes != 0, &ids, *id))
        })
        .map(|m| json!({"name": m.name, "starts_at": m.starts_at, "ends_at": m.ends_at}))
        .collect();
    let overall = match (down, planned) {
        (0, 0) => "ok",
        (0, _) => "maintenance",
        _ if up == 0 && planned == 0 => "down",
        _ => "partial",
    };
    Ok(json!({
        "site_name": st.settings().site_name,
        "title": page.title,
        "description": page.description,
        "updated_at": t,
        "tracked_since": st.uptime_since,
        "overall": overall,
        "nodes": nodes,
        "incidents": incidents,
        "maintenance": maintenance,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs() {
        for ok in ["status", "my-status", "a", "s1"] {
            assert!(valid_slug(ok), "{ok}");
        }
        for bad in ["", "admin", "api", "login", "node", "latency", "assets", "A", "a/b", "a.b", "-a", "a-", "中文"] {
            assert!(!valid_slug(bad), "{bad}");
        }
        assert!(!valid_slug(&"a".repeat(49)));
    }

    #[test]
    fn admin_paths() {
        for ok in ["admin", "console", "my_panel-2", "a"] {
            assert!(valid_admin_path(ok), "{ok}");
        }
        for bad in ["", "api", "login", "node", "assets", "a/b", "A", "a.b", "中文"] {
            assert!(!valid_admin_path(bad), "{bad}");
        }
        assert!(!valid_admin_path(&"a".repeat(49)));
    }
}
