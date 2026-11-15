//! A calendar feed of when nodes expire, for any calendar app to subscribe to.
//! Calendar apps cannot sign in, so the address carries a random token instead;
//! making a new one cuts off whoever had the old.

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use chrono::{Local, TimeZone, Utc};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::auth::{self, AdminUser, ClientIp};
use crate::db::models::{self, Node};
use crate::error::ApiResult;
use crate::state::St;

pub const TOKEN_KEY: &str = "calendar_token";

fn path_of(token: &str) -> String {
    format!("/api/calendar/{token}.ics")
}

pub async fn get(State(st): State<St>, _u: AdminUser) -> Json<Value> {
    Json(json!({"path": st.calendar_token.read().as_deref().map(path_of)}))
}

/// Make the feed's address, or a new one that replaces it.
pub async fn create(State(st): State<St>, _u: AdminUser, ClientIp(ip): ClientIp) -> ApiResult<Json<Value>> {
    let token = auth::random_token(24);
    models::setting_set(&st.meta.pool, TOKEN_KEY, &token).await?;
    *st.calendar_token.write() = Some(token.clone());
    models::audit(&st.meta.pool, "calendar_link_created", "", &ip).await;
    Ok(Json(json!({"path": path_of(&token)})))
}

pub async fn delete(State(st): State<St>, _u: AdminUser, ClientIp(ip): ClientIp) -> ApiResult<Json<Value>> {
    models::setting_set(&st.meta.pool, TOKEN_KEY, "").await?;
    *st.calendar_token.write() = None;
    models::audit(&st.meta.pool, "calendar_link_removed", "", &ip).await;
    Ok(Json(json!({"ok": true})))
}

#[derive(Deserialize)]
pub struct FeedQuery {
    /// `en` for English titles; Chinese otherwise.
    lang: Option<String>,
}

pub async fn feed(State(st): State<St>, Path(file): Path<String>, Query(q): Query<FeedQuery>) -> Response {
    let token = st.calendar_token.read().clone();
    let valid = file
        .strip_suffix(".ics")
        .zip(token.as_deref())
        .is_some_and(|(given, token)| auth::sha256_hex(given) == auth::sha256_hex(token));
    if !valid {
        return StatusCode::NOT_FOUND.into_response();
    }
    let nodes: Vec<Node> = st.hub.with(|m| m.values().map(|l| l.node.clone()).collect());
    let body = ical(&st.settings().site_name, &nodes, q.lang.as_deref() == Some("en"), Utc::now().timestamp());
    (
        [
            (header::CONTENT_TYPE, "text/calendar; charset=utf-8"),
            (header::CACHE_CONTROL, "private, max-age=300"),
            (header::CONTENT_DISPOSITION, "inline; filename=\"vespera.ics\""),
        ],
        body,
    )
        .into_response()
}

/// Text as iCalendar wants it.
fn text(s: &str) -> String {
    s.replace('\\', "\\\\").replace(';', "\\;").replace(',', "\\,").replace('\n', "\\n").replace('\r', "")
}

/// One content line, folded at 75 octets as the format asks.
fn line(out: &mut String, s: &str) {
    let mut width = 0;
    for c in s.chars() {
        if width + c.len_utf8() > 75 {
            out.push_str("\r\n ");
            width = 1;
        }
        out.push(c);
        width += c.len_utf8();
    }
    out.push_str("\r\n");
}

/// The feed: an all-day event on the day each node expires. A node that renews on
/// its own repeats every billing cycle, since its date moves on by itself.
pub fn ical(site: &str, nodes: &[Node], english: bool, now: i64) -> String {
    let stamp = Utc.timestamp_opt(now, 0).single().unwrap_or_else(Utc::now).format("%Y%m%dT%H%M%SZ").to_string();
    let mut out = String::new();
    for l in
        ["BEGIN:VCALENDAR", "VERSION:2.0", "PRODID:-//Vespera//Node expiry//EN", "CALSCALE:GREGORIAN", "METHOD:PUBLISH"]
    {
        line(&mut out, l);
    }
    let name = if english { format!("{site}: node expiry") } else { format!("{site} 节点到期") };
    line(&mut out, &format!("X-WR-CALNAME:{}", text(&name)));
    line(&mut out, "REFRESH-INTERVAL;VALUE=DURATION:PT12H");
    line(&mut out, "X-PUBLISHED-TTL:PT12H");
    let mut nodes: Vec<&Node> = nodes.iter().filter(|n| n.expired_at.is_some_and(|t| t > 0)).collect();
    nodes.sort_by_key(|n| (n.expired_at, n.id));
    for n in nodes {
        let Some(day) = n.expired_at.and_then(|t| Local.timestamp_opt(t, 0).single()).map(|d| d.date_naive()) else {
            continue;
        };
        let renews = n.auto_renew != 0 && n.billing_cycle > 0;
        let title = match (english, renews) {
            (true, true) => format!("{} renews", n.name),
            (true, false) => format!("{} expires", n.name),
            (false, true) => format!("{} 续费", n.name),
            (false, false) => format!("{} 到期", n.name),
        };
        let mut notes = Vec::new();
        if n.price > 0.0 {
            let cycle = if n.billing_cycle > 0 {
                if english { format!(" / {} days", n.billing_cycle) } else { format!(" / {} 天", n.billing_cycle) }
            } else {
                String::new()
            };
            notes.push(format!("{} {}{cycle}", n.price, n.currency).trim().to_string());
        }
        if renews {
            notes.push(if english { "Renews automatically".into() } else { "自动续费".into() });
        }
        line(&mut out, "BEGIN:VEVENT");
        line(&mut out, &format!("UID:node-{}@vespera", n.uuid));
        line(&mut out, &format!("DTSTAMP:{stamp}"));
        line(&mut out, &format!("DTSTART;VALUE=DATE:{}", day.format("%Y%m%d")));
        if let Some(next) = day.succ_opt() {
            line(&mut out, &format!("DTEND;VALUE=DATE:{}", next.format("%Y%m%d")));
        }
        if renews {
            line(&mut out, &format!("RRULE:FREQ=DAILY;INTERVAL={}", n.billing_cycle));
        }
        line(&mut out, &format!("SUMMARY:{}", text(&title)));
        if !notes.is_empty() {
            line(&mut out, &format!("DESCRIPTION:{}", text(&notes.join("\n"))));
        }
        line(&mut out, "TRANSP:TRANSPARENT");
        // A nudge three days ahead, for calendars that honor it.
        for l in ["BEGIN:VALARM", "ACTION:DISPLAY", "TRIGGER:-P3D"] {
            line(&mut out, l);
        }
        line(&mut out, &format!("DESCRIPTION:{}", text(&title)));
        line(&mut out, "END:VALARM");
        line(&mut out, "END:VEVENT");
    }
    line(&mut out, "END:VCALENDAR");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(name: &str, expired_at: Option<i64>, auto_renew: i64) -> Node {
        Node {
            id: 1,
            uuid: format!("uuid-{name}"),
            name: name.into(),
            expired_at,
            auto_renew,
            billing_cycle: 30,
            price: 5.0,
            currency: "USD".into(),
            ..Default::default()
        }
    }

    #[test]
    fn feed_lists_nodes_that_expire() {
        // Noon UTC, so the local day is the same wherever the tests run.
        let day = Utc.with_ymd_and_hms(2026, 12, 24, 12, 0, 0).unwrap().timestamp();
        let nodes = [node("a, b; c", Some(day), 0), node("renewing", Some(day), 1), node("forever", None, 0)];
        let s = ical("Site", &nodes, true, 0);
        assert!(s.starts_with("BEGIN:VCALENDAR\r\n") && s.ends_with("END:VCALENDAR\r\n"));
        assert_eq!(s.matches("BEGIN:VEVENT").count(), 2, "nodes without a date are left out");
        assert!(s.contains("SUMMARY:a\\, b\\; c expires\r\n"), "text is escaped");
        assert!(s.contains("SUMMARY:renewing renews\r\n"));
        assert_eq!(s.matches("RRULE:FREQ=DAILY;INTERVAL=30").count(), 1, "only the renewing one repeats");
        let local = Local.timestamp_opt(day, 0).unwrap().date_naive();
        assert!(s.contains(&format!("DTSTART;VALUE=DATE:{}", local.format("%Y%m%d"))));
        assert!(s.contains("DESCRIPTION:5 USD / 30 days\r\n"));
        assert!(ical("站点", &nodes, false, 0).contains("到期"));
    }

    #[test]
    fn long_lines_are_folded() {
        let mut out = String::new();
        line(&mut out, &format!("SUMMARY:{}", "节点".repeat(40)));
        assert!(out.lines().all(|l| l.len() <= 75), "{out}");
        assert!(out.lines().skip(1).all(|l| l.starts_with(' ')));
        assert_eq!(out.replace("\r\n ", "").trim_end(), format!("SUMMARY:{}", "节点".repeat(40)));
    }
}
