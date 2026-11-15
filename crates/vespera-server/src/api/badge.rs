//! Status badges: small SVG images that show whether a node or a status page is up,
//! or its availability over the last 30 days. Meant to be embedded elsewhere (a
//! README, a forum signature), so they are public and say nothing but that.

use axum::extract::{Path, Query, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;

use crate::db::models;
use crate::db::now;
use crate::state::St;
use crate::uptime::{self, Downtime};

/// How long a rendered badge is reused; the same goes out as `max-age`.
const CACHE_SECS: i64 = 60;
const CACHE_MAX: usize = 500;
const UPTIME_DAYS: i64 = 30;

#[derive(Deserialize)]
pub struct BadgeQuery {
    /// `status` (the default) or `uptime`.
    metric: Option<String>,
    /// Text of the left half; the node's or page's name unless given.
    label: Option<String>,
    /// `zh` or `en`.
    lang: Option<String>,
}

const GREEN: &str = "#2fa36b";
const AMBER: &str = "#d48a0b";
const RED: &str = "#dc3d43";
const GRAY: &str = "#8a909c";

/// Rough width of a string in an 11px sans-serif: wide for CJK, narrow for the rest.
fn text_width(s: &str) -> f64 {
    s.chars().map(|c| if c.is_ascii() { 6.6 } else { 11.4 }).sum()
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// A two-part badge: `label` on gray, `value` on `color`.
pub fn svg(label: &str, value: &str, color: &str) -> String {
    let label: String = label.chars().take(40).collect();
    let (lw, vw) = ((text_width(&label) + 14.0).ceil(), (text_width(value) + 14.0).ceil());
    let w = lw + vw;
    let (label, value) = (escape(&label), escape(value));
    format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="20" role="img" aria-label="{label}: {value}"><title>{label}: {value}</title><clipPath id="r"><rect width="{w}" height="20" rx="4"/></clipPath><g clip-path="url(#r)"><rect width="{lw}" height="20" fill="#444b57"/><rect x="{lw}" width="{vw}" height="20" fill="{color}"/></g><g fill="#fff" text-anchor="middle" font-family="-apple-system,BlinkMacSystemFont,'Segoe UI','PingFang SC','Microsoft YaHei',Verdana,sans-serif" font-size="11"><text x="{lx}" y="14">{label}</text><text x="{vx}" y="14">{value}</text></g></svg>"##,
        lx = lw / 2.0,
        vx = lw + vw / 2.0,
    )
}

fn uptime_text(p: Option<f64>) -> (String, &'static str) {
    match p {
        None => ("–".into(), GRAY),
        Some(p) => {
            let color = if p >= 99.0 {
                GREEN
            } else if p >= 95.0 {
                AMBER
            } else {
                RED
            };
            // Never round a node with downtime up to a clean 100%.
            let text = if p >= 100.0 { "100%".to_string() } else { format!("{:.2}%", p.min(99.99)) };
            (text, color)
        }
    }
}

fn respond(body: String) -> Response {
    (
        [
            (header::CONTENT_TYPE, "image/svg+xml; charset=utf-8".to_string()),
            (header::CACHE_CONTROL, format!("public, max-age={CACHE_SECS}")),
        ],
        body,
    )
        .into_response()
}

/// A badge rendered at most once a minute per address, however often it is embedded.
async fn cached<F, Fut>(st: &St, key: String, render: F) -> Response
where
    F: FnOnce() -> Fut,
    Fut: std::future::Future<Output = Option<String>>,
{
    let t = now();
    if let Some((at, body)) = st.badge_cache.lock().get(&key)
        && t - at < CACHE_SECS
    {
        return respond(body.clone());
    }
    let Some(body) = render().await else { return StatusCode::NOT_FOUND.into_response() };
    let mut cache = st.badge_cache.lock();
    if cache.len() >= CACHE_MAX {
        cache.retain(|_, (at, _)| t - *at < CACHE_SECS);
        if cache.len() >= CACHE_MAX {
            cache.clear();
        }
    }
    cache.insert(key, (t, body.clone()));
    respond(body)
}

/// Availability of some nodes over the last [`UPTIME_DAYS`]: the mean of theirs.
async fn uptime_of(st: &St, nodes: &[(i64, i64)], t: i64) -> Option<f64> {
    let from = t - UPTIME_DAYS * 86400;
    let outages = models::outages_since(&st.meta.pool, from).await.ok()?;
    let each: Vec<f64> = nodes
        .iter()
        .filter_map(|(id, created_at)| {
            let periods: Vec<Downtime> = outages
                .iter()
                .filter(|o| o.node_id == *id)
                .map(|o| Downtime { start: o.started_at, end: o.ended_at, maintenance: o.maintenance != 0 })
                .collect();
            uptime::percent(&periods, from, t, st.uptime_since.max(*created_at))
        })
        .collect();
    (!each.is_empty()).then(|| each.iter().sum::<f64>() / each.len() as f64)
}

/// `/badge/{uuid}.svg`: one node. Hidden nodes and private sites have no badges.
pub async fn node(State(st): State<St>, Path(file): Path<String>, Query(q): Query<BadgeQuery>) -> Response {
    let Some(uuid) = file.strip_suffix(".svg") else { return StatusCode::NOT_FOUND.into_response() };
    if st.settings().private_site {
        return StatusCode::NOT_FOUND.into_response();
    }
    let found = st.hub.with(|m| {
        m.iter()
            .find(|(_, l)| l.node.uuid == uuid && l.node.hidden == 0)
            .map(|(id, l)| (*id, l.node.name.clone(), l.online, l.node.created_at))
    });
    let Some((id, name, online, created_at)) = found else { return StatusCode::NOT_FOUND.into_response() };
    let zh = q.lang.as_deref() == Some("zh");
    let metric = q.metric.clone().unwrap_or_default();
    let label = q.label.clone().filter(|l| !l.trim().is_empty()).unwrap_or(name);
    let key = format!("n:{uuid}:{metric}:{zh}:{label}");
    cached(&st, key, || async {
        let t = now();
        Some(if metric == "uptime" {
            let (text, color) = uptime_text(uptime_of(&st, &[(id, created_at)], t).await);
            svg(&label, &text, color)
        } else if online {
            svg(&label, if zh { "在线" } else { "online" }, GREEN)
        } else if st.in_maintenance(id, t) {
            svg(&label, if zh { "维护中" } else { "maintenance" }, AMBER)
        } else {
            svg(&label, if zh { "离线" } else { "offline" }, RED)
        })
    })
    .await
}

/// `/badge/status/{slug}.svg`: a status page as a whole.
pub async fn status_page(State(st): State<St>, Path(file): Path<String>, Query(q): Query<BadgeQuery>) -> Response {
    let Some(slug) = file.strip_suffix(".svg") else { return StatusCode::NOT_FOUND.into_response() };
    if st.settings().strict_private {
        return StatusCode::NOT_FOUND.into_response();
    }
    let page = st.status_pages.read().iter().find(|p| p.slug == slug && p.enabled != 0).cloned();
    let Some(page) = page else { return StatusCode::NOT_FOUND.into_response() };
    let zh = q.lang.as_deref() == Some("zh");
    let metric = q.metric.clone().unwrap_or_default();
    let label = q.label.clone().filter(|l| !l.trim().is_empty()).unwrap_or_else(|| page.title.clone());
    let key = format!("s:{slug}:{metric}:{zh}:{label}");
    cached(&st, key, || async {
        let t = now();
        let ids = page.node_ids();
        // (id, created, online or in a maintenance window)
        let nodes: Vec<(i64, i64, bool)> = st.hub.with(|m| {
            ids.iter()
                .filter_map(|id| m.get(id).map(|l| (*id, l.node.created_at, l.online || st.in_maintenance(*id, t))))
                .collect()
        });
        Some(if metric == "uptime" {
            let pairs: Vec<(i64, i64)> = nodes.iter().map(|(id, created, _)| (*id, *created)).collect();
            let (text, color) = uptime_text(uptime_of(&st, &pairs, t).await);
            svg(&label, &text, color)
        } else {
            let down = nodes.iter().filter(|(_, _, ok)| !ok).count();
            match (down, nodes.len()) {
                (_, 0) => svg(&label, "–", GRAY),
                (0, _) => svg(&label, if zh { "全部正常" } else { "operational" }, GREEN),
                (d, n) if d == n => svg(&label, if zh { "全部故障" } else { "down" }, RED),
                _ => svg(&label, if zh { "部分故障" } else { "degraded" }, AMBER),
            }
        })
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn badges_are_well_formed() {
        let s = svg("a<b>&\"c", "online", GREEN);
        assert!(s.contains("a&lt;b&gt;&amp;&quot;c"), "names cannot break out of the image");
        assert!(!s.contains("<b>"));
        assert!(s.starts_with("<svg ") && s.ends_with("</svg>"));
        // Wide characters get the room they need.
        assert!(text_width("东京节点") > text_width("tokyo"));
        let long = svg(&"x".repeat(200), "ok", GREEN);
        assert!(long.contains(&"x".repeat(40)) && !long.contains(&"x".repeat(41)), "labels are cut");
    }

    #[test]
    fn availability_text() {
        assert_eq!(uptime_text(Some(100.0)), ("100%".to_string(), GREEN));
        assert_eq!(uptime_text(Some(99.999)).0, "99.99%", "downtime never rounds up to 100%");
        assert_eq!(uptime_text(Some(97.5)), ("97.50%".to_string(), AMBER));
        assert_eq!(uptime_text(Some(80.0)).1, RED);
        assert_eq!(uptime_text(None).0, "–");
    }
}
