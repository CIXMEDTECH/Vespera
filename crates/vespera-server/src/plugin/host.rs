//! What plugins can ask of the panel: named operations with JSON in and out, each
//! behind the permission it needs. Nothing here knows about the JavaScript engine.

use std::net::IpAddr;
use std::time::Duration;

use serde_json::{Value, json};

use super::PluginCtx;
use crate::alert::Composed;
use crate::db::models;
use crate::db::now;
use crate::state::St;

/// Largest value a plugin can store under one key.
const MAX_VALUE: usize = 64 << 10;
const MAX_KEY: usize = 128;
const MAX_KEYS: i64 = 1000;
/// Notifications a plugin may send an hour.
const NOTIFY_PER_HOUR: usize = 30;
const HTTP_TIMEOUT: Duration = Duration::from_secs(15);
const HTTP_MAX_BODY: usize = 1 << 20;

/// Operations and the permission each one needs; `""` for none.
const OPS: &[(&str, &str)] = &[
    ("config.get", ""),
    ("storage.get", ""),
    ("storage.set", ""),
    ("storage.delete", ""),
    ("storage.keys", ""),
    ("site.info", ""),
    ("util.token", ""),
    ("nodes.list", "nodes"),
    ("nodes.live", "nodes"),
    ("traffic.between", "nodes"),
    ("nodes.uptime", "nodes"),
    ("status.pages", "nodes"),
    ("notify.channels", "notify"),
    ("notify.send", "notify"),
    ("http.fetch", "http"),
];

type OpResult = Result<Value, String>;

fn str_arg<'a>(args: &'a Value, key: &str) -> Result<&'a str, String> {
    args.get(key).and_then(Value::as_str).ok_or_else(|| format!("`{key}` must be a string"))
}

fn db<T>(r: anyhow::Result<T>) -> Result<T, String> {
    r.map_err(|e| {
        tracing::warn!("plugin host call failed: {e:#}");
        "database error".to_string()
    })
}

pub async fn call(st: &St, p: &PluginCtx, op: &str, args: Value) -> OpResult {
    let Some((_, needs)) = OPS.iter().find(|(name, _)| *name == op) else {
        return Err(format!("unknown operation {op}"));
    };
    if !needs.is_empty() && !p.allows(needs) {
        return Err(format!("{op} needs the \"{needs}\" permission in vespera-plugin.json"));
    }
    match op {
        "config.get" => Ok(st.plugins.config(st, &p.id).await),
        "storage.get" => {
            let v = db(models::plugin_kv_get(&st.meta.pool, &p.id, str_arg(&args, "key")?).await)?;
            Ok(v.and_then(|s| serde_json::from_str(&s).ok()).unwrap_or(Value::Null))
        }
        "storage.set" => {
            let key = str_arg(&args, "key")?;
            if key.is_empty() || key.len() > MAX_KEY {
                return Err(format!("storage keys are 1-{MAX_KEY} bytes"));
            }
            let value = args.get("value").cloned().unwrap_or(Value::Null).to_string();
            if value.len() > MAX_VALUE {
                return Err(format!("a stored value may be at most {} KiB", MAX_VALUE >> 10));
            }
            let pool = &st.meta.pool;
            if db(models::plugin_kv_get(pool, &p.id, key).await)?.is_none()
                && db(models::plugin_kv_count(pool, &p.id).await)? >= MAX_KEYS
            {
                return Err(format!("a plugin can store at most {MAX_KEYS} keys"));
            }
            db(models::plugin_kv_set(pool, &p.id, key, &value).await)?;
            Ok(Value::Null)
        }
        "storage.delete" => {
            db(models::plugin_kv_delete(&st.meta.pool, &p.id, str_arg(&args, "key")?).await)?;
            Ok(Value::Null)
        }
        "storage.keys" => {
            let prefix = args.get("prefix").and_then(Value::as_str).unwrap_or("");
            let keys = db(models::plugin_kv_keys(&st.meta.pool, &p.id).await)?;
            Ok(json!(keys.into_iter().filter(|k| k.starts_with(prefix)).collect::<Vec<_>>()))
        }
        "site.info" => {
            let s = st.settings();
            Ok(json!({
                "name": s.site_name, "url": s.panel_url, "version": crate::consts::VERSION,
                // Public routes stay open on a private site: each plugin decides for itself.
                "private": s.private_site,
            }))
        }
        // A secret from the system's random source: scripts only have Math.random.
        "util.token" => Ok(json!(crate::auth::random_token(24))),
        "nodes.list" => Ok(nodes(st, p.allows("nodes:ip"), p.allows("nodes:billing"))),
        "nodes.uptime" => uptime(st, &args).await,
        "status.pages" => Ok(json!(
            st.status_pages
                .read()
                .iter()
                .map(|s| json!({"slug": s.slug, "title": s.title, "enabled": s.enabled != 0, "node_ids": s.node_ids()}))
                .collect::<Vec<_>>()
        )),
        "nodes.live" => {
            let id = args.get("id").and_then(Value::as_i64);
            Ok(st.hub.with(|m| match id {
                Some(id) => m.get(&id).map(|l| live(st, id, l)).unwrap_or(Value::Null),
                None => Value::Object(m.iter().map(|(id, l)| (id.to_string(), live(st, *id, l))).collect()),
            }))
        }
        "traffic.between" => {
            let day = |k: &str| args.get(k).and_then(Value::as_i64).ok_or(format!("`{k}` must be a day like 20261101"));
            let rows = db(models::traffic_between(&st.mon().pool, day("from")?, day("to")?).await)?;
            Ok(Value::Object(
                rows.into_iter().map(|(id, (rx, tx))| (id.to_string(), json!({"rx": rx, "tx": tx}))).collect(),
            ))
        }
        "notify.channels" => Ok(json!(
            st.channels
                .read()
                .iter()
                .map(|c| json!({"id": c.id, "name": c.name, "kind": c.kind, "enabled": c.enabled != 0}))
                .collect::<Vec<_>>()
        )),
        "notify.send" => notify(st, p, &args).await,
        "http.fetch" => fetch(p, &args).await,
        _ => unreachable!("listed in OPS"),
    }
}

fn nodes(st: &St, with_ip: bool, with_billing: bool) -> Value {
    st.hub.with(|m| {
        let mut v: Vec<(i64, i64, Value)> = m
            .iter()
            .map(|(id, l)| {
                let n = &l.node;
                let mut o = json!({
                    "id": id, "uuid": n.uuid, "name": n.name, "group": n.group_name,
                    "tags": serde_json::from_str::<Value>(&n.tags).unwrap_or_else(|_| json!([])),
                    "weight": n.weight, "hidden": n.hidden != 0, "online": l.online, "region": l.region,
                    "os": n.os, "arch": n.arch, "cpu_cores": n.cpu_cores, "mem_total": n.mem_total,
                    "disk_total": n.disk_total, "expired_at": n.expired_at, "traffic_limit": n.traffic_limit,
                });
                if with_ip {
                    o["ipv4"] = json!(n.ipv4);
                    o["ipv6"] = json!(n.ipv6);
                }
                if with_billing {
                    o["price"] = json!(n.price);
                    o["currency"] = json!(n.currency);
                    // Days between payments; 0 when the node is not billed in cycles.
                    o["billing_cycle"] = json!(n.billing_cycle);
                    o["auto_renew"] = json!(n.auto_renew != 0);
                }
                (n.weight, *id, o)
            })
            .collect();
        v.sort_by_key(|(w, id, _)| (*w, *id));
        Value::Array(v.into_iter().map(|(_, _, o)| o).collect())
    })
}

fn live(st: &St, id: i64, l: &crate::hub::Live) -> Value {
    json!({
        "online": l.online, "since": l.status_since, "report": l.last.filter(|_| l.online),
        "maintenance": st.in_maintenance(id, now()),
    })
}

/// Availability in percent of every node over the last `days` (1-90): `{id: percent}`,
/// `null` for a node not tracked that long ago. Planned maintenance does not count against it.
async fn uptime(st: &St, args: &Value) -> OpResult {
    use crate::uptime::{Downtime, percent};
    let days = args.get("days").and_then(Value::as_i64).unwrap_or(30).clamp(1, 90);
    let t = now();
    let from = t - days * 86400;
    let outages = db(models::outages_since(&st.meta.pool, from).await)?;
    let nodes: Vec<(i64, i64)> = st.hub.with(|m| m.iter().map(|(id, l)| (*id, l.node.created_at)).collect());
    Ok(Value::Object(
        nodes
            .into_iter()
            .map(|(id, created_at)| {
                let periods: Vec<Downtime> = outages
                    .iter()
                    .filter(|o| o.node_id == id)
                    .map(|o| Downtime { start: o.started_at, end: o.ended_at, maintenance: o.maintenance != 0 })
                    .collect();
                (id.to_string(), json!(percent(&periods, from, t, st.uptime_since.max(created_at))))
            })
            .collect(),
    ))
}

/// Send a notification through the panel's channels. It is recorded like any other,
/// and one about a muted node stays unsent.
async fn notify(st: &St, p: &PluginCtx, args: &Value) -> OpResult {
    let title = str_arg(args, "title")?.trim();
    let body = args.get("body").and_then(Value::as_str).unwrap_or("");
    if title.is_empty() || title.len() > 300 || body.len() > 8000 {
        return Err("a notification needs a title of up to 300 bytes and a body of up to 8000".into());
    }
    // `channels`: ids to send to; none or empty for every enabled channel.
    let wanted: Vec<i64> = args
        .get("channels")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_i64).collect())
        .unwrap_or_default();
    let channels: Vec<models::ChannelRow> = st
        .channels
        .read()
        .iter()
        .filter(|c| c.enabled != 0 && (wanted.is_empty() || wanted.contains(&c.id)))
        .cloned()
        .collect();
    if channels.is_empty() {
        return Err("no enabled channel to send to".into());
    }
    {
        let mut sent = p.sent.lock();
        let t = now();
        while sent.front().is_some_and(|at| t - at >= 3600) {
            sent.pop_front();
        }
        if sent.len() >= NOTIFY_PER_HOUR {
            return Err(format!("a plugin may send {NOTIFY_PER_HOUR} notifications an hour"));
        }
        sent.push_back(t);
    }
    let event = args.get("event").and_then(Value::as_str).filter(|e| !e.is_empty()).unwrap_or("plugin");
    let c = Composed {
        from_plugin: true,
        event: event_name(&p.id, event),
        rule_id: None,
        node_id: args.get("node_id").and_then(Value::as_i64),
        title: title.to_string(),
        body: body.to_string(),
        data: args.get("data").cloned().unwrap_or(Value::Null),
    };
    let n = channels.len();
    crate::alert::deliver(st, channels, &c).await.map_err(|e| format!("{e:#}"))?;
    Ok(json!({"channels": n}))
}

/// Notifications that were the panel's own before they moved into a plugin keep their
/// plain event names, as webhooks know them: (plugin, event).
const PLAIN_EVENTS: &[(&str, &str)] = &[(crate::plugin::TRAFFIC_REPORT, "traffic_report")];

/// The event a plugin's notification goes out as: `plugin:<id>:<event>`.
pub fn event_name(plugin: &str, event: &str) -> String {
    if PLAIN_EVENTS.contains(&(plugin, event)) { event.to_string() } else { format!("plugin:{plugin}:{event}") }
}

/// Whether `host` is one the manifest lists: an exact name or `*.example.com`.
pub fn host_allowed(allowed: &[String], host: &str) -> bool {
    let host = host.to_ascii_lowercase();
    allowed.iter().any(|a| {
        let a = a.to_ascii_lowercase();
        match a.strip_prefix("*.") {
            Some(suffix) => {
                host.len() > suffix.len() && host.ends_with(suffix) && host[..host.len() - suffix.len()].ends_with('.')
            }
            None => a == host,
        }
    })
}

/// A request to a host the manifest lists. The name is resolved here and the
/// connection pinned to that address, so a name cannot point at the panel's own
/// network on the second look; redirects are handed back instead of followed.
async fn fetch(p: &PluginCtx, args: &Value) -> OpResult {
    let url = reqwest::Url::parse(str_arg(args, "url")?).map_err(|e| format!("bad url: {e}"))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err("only http and https URLs can be fetched".into());
    }
    let host = url.host_str().ok_or("the url has no host")?.to_string();
    if !host_allowed(&p.manifest.http, &host) {
        return Err(format!("{host} is not listed under \"http\" in vespera-plugin.json"));
    }
    let port = url.port_or_known_default().unwrap_or(443);
    let addrs: Vec<std::net::SocketAddr> = tokio::net::lookup_host((host.as_str(), port))
        .await
        .map_err(|e| format!("cannot resolve {host}: {e}"))?
        .collect();
    let private_ok = p.allows("http:private");
    let addr = addrs
        .into_iter()
        .find(|a| private_ok || crate::geoip::is_public(&a.ip()))
        .ok_or_else(|| format!("{host} resolves to a private address, which needs the \"http:private\" permission"))?;
    let mut builder = reqwest::Client::builder()
        .timeout(HTTP_TIMEOUT)
        .redirect(reqwest::redirect::Policy::none())
        .user_agent(format!("vespera-plugin/{} ({})", crate::consts::VERSION, p.id));
    if host.parse::<IpAddr>().is_err() {
        builder = builder.resolve(&host, addr);
    }
    let client = builder.build().map_err(|e| e.to_string())?;
    let method = args.get("method").and_then(Value::as_str).unwrap_or("GET").to_ascii_uppercase();
    let method = reqwest::Method::from_bytes(method.as_bytes()).map_err(|_| "bad method".to_string())?;
    let mut req = client.request(method, url);
    if let Some(headers) = args.get("headers").and_then(Value::as_object) {
        for (k, v) in headers {
            if let Some(v) = v.as_str() {
                req = req.header(k, v);
            }
        }
    }
    match args.get("body") {
        Some(Value::String(s)) => req = req.body(s.clone()),
        Some(Value::Null) | None => {}
        Some(other) => req = req.header("content-type", "application/json").body(other.to_string()),
    }
    let mut resp = req.send().await.map_err(|e| format!("request failed: {e}"))?;
    let status = resp.status().as_u16();
    let headers: serde_json::Map<String, Value> =
        resp.headers().iter().filter_map(|(k, v)| Some((k.to_string(), json!(v.to_str().ok()?)))).collect();
    let mut body = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(|e| format!("reading the response failed: {e}"))? {
        if body.len() + chunk.len() > HTTP_MAX_BODY {
            return Err(format!("the response is larger than {} MiB", HTTP_MAX_BODY >> 20));
        }
        body.extend_from_slice(&chunk);
    }
    Ok(json!({"status": status, "headers": headers, "body": String::from_utf8_lossy(&body)}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listed_hosts() {
        let allowed = vec!["api.example.com".to_string(), "*.example.org".to_string()];
        assert!(host_allowed(&allowed, "api.example.com"));
        assert!(host_allowed(&allowed, "API.example.com"));
        assert!(host_allowed(&allowed, "a.b.example.org"));
        assert!(!host_allowed(&allowed, "example.org"), "the wildcard is for subdomains");
        assert!(!host_allowed(&allowed, "evilexample.org"));
        assert!(!host_allowed(&allowed, "example.com"));
        assert!(!host_allowed(&[], "example.com"));
    }

    #[test]
    fn every_operation_names_a_known_permission() {
        for (op, needs) in OPS {
            assert!(needs.is_empty() || super::super::PERMISSIONS.contains(needs), "{op}");
        }
    }
}
