//! Admin dashboard: one request with an overview of every node over the last 24 hours.

use std::collections::HashMap;

use axum::Json;
use axum::extract::State;
use serde::Serialize;
use serde_json::{Value, json};

use crate::auth::AdminUser;
use crate::db::compact::{RES_1H, RES_1M, RES_5M};
use crate::db::now;
use crate::error::ApiResult;
use crate::state::{AGGREGATE_CACHE_SECS, St};

const DAY: i64 = 86_400;
/// Bucket of the 24-hour traffic chart.
const BUCKET: i64 = 300;
const TOP: usize = 5;

/// (node, avg cpu, max cpu, avg mem, rx bytes, tx bytes) over the last day.
pub type NodeDay = (i64, f64, f64, f64, f64, f64);
/// (node, task, avg µs, avg µs², replies, probes).
pub type PingDay = (i64, i64, Option<f64>, Option<f64>, i64, i64);
/// The day's aggregates: per node, bandwidth per bucket (bucket, rx, tx) and per ping task.
pub type DayRows = (Vec<NodeDay>, Vec<(i64, f64, f64)>, Vec<PingDay>);

#[derive(Serialize)]
struct NodeRef {
    id: i64,
    uuid: String,
    name: String,
    region: Option<String>,
}

#[derive(Serialize)]
struct Ranked {
    #[serde(flatten)]
    node: NodeRef,
    value: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    peak: Option<f64>,
}

#[derive(Serialize)]
struct PingStat {
    node: NodeRef,
    task: String,
    /// Milliseconds.
    avg: f64,
    loss: f64,
    /// Standard deviation over the mean.
    jitter: f64,
}

/// The nodes with the highest `value(row)`: (value, peak).
fn top(
    rows: &[NodeDay],
    node_ref: impl Fn(i64) -> Option<NodeRef>,
    value: impl Fn(&NodeDay) -> Option<(f64, Option<f64>)>,
) -> Vec<Ranked> {
    let mut v: Vec<Ranked> = rows
        .iter()
        .filter_map(|row| {
            let (value, peak) = value(row)?;
            Some(Ranked { node: node_ref(row.0)?, value, peak })
        })
        .collect();
    v.sort_by(|a, b| b.value.total_cmp(&a.value));
    v.truncate(TOP);
    v
}

pub async fn dashboard(State(st): State<St>, _u: AdminUser) -> ApiResult<Json<Value>> {
    let t = now();
    let since = t - DAY;
    let mon = st.mon();

    // Live state.
    struct Snap {
        r: NodeRef,
        online: bool,
        since: i64,
        cores: i64,
        mem_total: i64,
        disk_total: i64,
        mem: Option<u64>,
        disk: Option<u64>,
        cpu: Option<f32>,
        expired_at: Option<i64>,
        auto_renew: bool,
    }
    let snaps: Vec<Snap> = st.hub.with(|m| {
        m.iter()
            .map(|(id, l)| {
                let r = l.last.filter(|_| l.online);
                Snap {
                    r: NodeRef {
                        id: *id,
                        uuid: l.node.uuid.clone(),
                        name: l.node.name.clone(),
                        region: l.region.clone(),
                    },
                    online: l.online,
                    since: l.status_since,
                    cores: l.node.cpu_cores,
                    mem_total: r.map_or(l.node.mem_total, |r| r.mem_total as i64),
                    disk_total: r.map_or(l.node.disk_total, |r| r.disk_total as i64),
                    mem: r.map(|r| r.mem_used),
                    disk: r.map(|r| r.disk_used),
                    cpu: r.map(|r| r.cpu),
                    expired_at: l.node.expired_at,
                    auto_renew: l.node.auto_renew != 0,
                }
            })
            .collect()
    });
    let by_id: HashMap<i64, &Snap> = snaps.iter().map(|s| (s.r.id, s)).collect();
    let node_ref = |id: i64| {
        by_id.get(&id).map(|s| NodeRef {
            id,
            uuid: s.r.uuid.clone(),
            name: s.r.name.clone(),
            region: s.r.region.clone(),
        })
    };

    let online = snaps.iter().filter(|s| s.online).count();
    let mut offline: Vec<Value> = snaps
        .iter()
        .filter(|s| !s.online)
        .map(|s| json!({"id": s.r.id, "uuid": s.r.uuid, "name": s.r.name, "region": s.r.region, "since": s.since}))
        .collect();
    offline.sort_by_key(|v| std::cmp::Reverse(v["since"].as_i64()));

    let live: Vec<&Snap> = snaps.iter().filter(|s| s.online).collect();
    let cpu_avg = if live.is_empty() {
        0.0
    } else {
        live.iter().filter_map(|s| s.cpu).map(f64::from).sum::<f64>() / live.len() as f64
    };
    let resources = json!({
        "cores": snaps.iter().map(|s| s.cores).sum::<i64>(),
        "cpu": cpu_avg,
        "mem_total": snaps.iter().map(|s| s.mem_total).sum::<i64>(),
        "mem_used": live.iter().filter_map(|s| s.mem).sum::<u64>(),
        "disk_total": snaps.iter().map(|s| s.disk_total).sum::<i64>(),
        "disk_used": live.iter().filter_map(|s| s.disk).sum::<u64>(),
    });

    let mut disk: Vec<Ranked> = live
        .iter()
        .filter(|s| s.disk_total > 0)
        .map(|s| Ranked {
            node: node_ref(s.r.id).expect("listed"),
            value: s.disk.unwrap_or(0) as f64 / s.disk_total as f64 * 100.0,
            peak: None,
        })
        .collect();
    disk.sort_by(|a, b| b.value.total_cmp(&a.value));

    let mut expiring: Vec<Value> = snaps
        .iter()
        .filter_map(|s| {
            let exp = s.expired_at?;
            (!s.auto_renew && exp > t - 3 * DAY && exp <= t + 7 * DAY).then(
                || json!({"id": s.r.id, "uuid": s.r.uuid, "name": s.r.name, "region": s.r.region, "expired_at": exp}),
            )
        })
        .collect();
    expiring.sort_by_key(|v| v["expired_at"].as_i64());

    // Per-node averages over the last day, from the finest buckets still covering it.
    let keep = &st.settings().retention;
    let res = [RES_1M, RES_5M].into_iter().find(|&r| keep.bucket_secs(r) >= DAY).unwrap_or(RES_1H);
    // These scan a day of every node's history, so reloads share one result for a while.
    let day = match st.dashboard_cache.get(&res, AGGREGATE_CACHE_SECS) {
        Some(d) => d,
        None => {
            let per_node: Vec<NodeDay> = sqlx::query_as(&format!(
                "SELECT node_id, CAST(AVG(cpu) AS DOUBLE PRECISION), CAST(MAX(cpu_max) AS DOUBLE PRECISION), \
             CAST(AVG(mem) AS DOUBLE PRECISION), CAST(SUM(net_rx) AS DOUBLE PRECISION) * {res}, \
             CAST(SUM(net_tx) AS DOUBLE PRECISION) * {res} FROM metrics WHERE res = $1 AND ts >= $2 GROUP BY node_id"
            ))
            .bind(res)
            .bind(since)
            .fetch_all(&mon.pool)
            .await?;
            // Whole-site bandwidth: average rate per node and bucket, summed over nodes.
            let series: Vec<(i64, f64, f64)> = sqlx::query_as(
                "SELECT b, CAST(SUM(rx) AS DOUBLE PRECISION), CAST(SUM(tx) AS DOUBLE PRECISION) FROM \
             (SELECT (ts / $1) * $1 AS b, node_id, AVG(net_rx) AS rx, AVG(net_tx) AS tx FROM metrics \
              WHERE res = $2 AND ts >= $3 GROUP BY b, node_id) per_node GROUP BY b ORDER BY b",
            )
            .bind(BUCKET.max(res))
            .bind(res)
            .bind(since)
            .fetch_all(&mon.pool)
            .await?;
            // Latency per (node, task).
            let pings: Vec<PingDay> = sqlx::query_as(
                "SELECT node_id, task_id, CAST(AVG(rtt_us) AS DOUBLE PRECISION), \
             CAST(AVG(CAST(rtt_us AS DOUBLE PRECISION) * rtt_us) AS DOUBLE PRECISION), COUNT(rtt_us), COUNT(*) \
             FROM ping_records WHERE ts >= $1 GROUP BY node_id, task_id",
            )
            .bind(since)
            .fetch_all(&mon.pool)
            .await?;
            st.dashboard_cache.put(res, (per_node, series, pings))
        }
    };
    let (per_node, series, pings) = (&day.0, &day.1, &day.2);
    let cpu_top = top(per_node, node_ref, |r| Some((r.1, Some(r.2))));
    let mem_top = top(per_node, node_ref, |r| {
        let total = by_id.get(&r.0)?.mem_total;
        (total > 0).then(|| (r.3 / total as f64 * 100.0, None))
    });
    let traffic_top: Vec<Value> = {
        let mut v: Vec<(i64, f64, f64)> = per_node.iter().map(|r| (r.0, r.4, r.5)).collect();
        v.sort_by(|a, b| (b.1 + b.2).total_cmp(&(a.1 + a.2)));
        v.into_iter()
            .filter_map(|(id, rx, tx)| Some(json!({"node": node_ref(id)?, "rx": rx as i64, "tx": tx as i64})))
            .take(TOP)
            .collect()
    };

    let (rx24, tx24) = per_node.iter().fold((0.0, 0.0), |(a, b), r| (a + r.4, b + r.5));
    let traffic = json!({
        "bucket": BUCKET.max(res),
        "ts": series.iter().map(|r| r.0).collect::<Vec<_>>(),
        "rx": series.iter().map(|r| r.1.round() as i64).collect::<Vec<_>>(),
        "tx": series.iter().map(|r| r.2.round() as i64).collect::<Vec<_>>(),
        "total_rx": rx24 as i64,
        "total_tx": tx24 as i64,
        "top": traffic_top,
    });

    let tasks: HashMap<i64, String> = st.ping_tasks.read().iter().map(|t| (t.id, t.name.clone())).collect();
    let stats: Vec<PingStat> = pings
        .iter()
        .copied()
        .filter_map(|(node, task, avg, sq, ok, total)| {
            let task = tasks.get(&task)?.clone();
            let node = node_ref(node)?;
            let loss = if total > 0 { 1.0 - ok as f64 / total as f64 } else { 0.0 };
            let (avg_ms, jitter) = match (avg, sq) {
                (Some(a), Some(s)) if a > 0.0 => (a / 1000.0, (s - a * a).max(0.0).sqrt() / a),
                _ => (0.0, f64::INFINITY),
            };
            Some(PingStat { node, task, avg: (avg_ms * 100.0).round() / 100.0, loss, jitter })
        })
        .collect();
    let pick = |mut v: Vec<&PingStat>, key: &dyn Fn(&PingStat) -> f64, desc: bool| {
        v.sort_by(|a, b| if desc { key(b).total_cmp(&key(a)) } else { key(a).total_cmp(&key(b)) });
        v.truncate(TOP);
        json!(v)
    };
    let measured: Vec<&PingStat> = stats.iter().filter(|s| s.avg > 0.0).collect();
    let ping = json!({
        "stable": pick(measured.clone(), &|s| s.jitter, false),
        "unstable": pick(measured, &|s| s.jitter, true),
        "loss": pick(stats.iter().filter(|s| s.loss > 0.0).collect(), &|s| s.loss, true),
    });

    let events = crate::db::models::alert_events_recent(&st.meta.pool, None, 10).await?;
    let alerts: Vec<Value> = if events.is_empty() {
        // Nothing recorded since the upgrade to beta.8 yet: fall back to the audit log.
        let old: Vec<(i64, String)> =
            sqlx::query_as("SELECT ts, message FROM audit_logs WHERE kind = 'alert' ORDER BY id DESC LIMIT 10")
                .fetch_all(&st.meta.pool)
                .await?;
        old.into_iter().map(|(ts, message)| json!({"ts": ts, "message": message, "muted": false})).collect()
    } else {
        events
            .into_iter()
            .map(|e| {
                let message = format!("{} | {}", e.title, e.body.replace('\n', " / "));
                json!({"ts": e.ts, "message": message, "muted": e.muted != 0, "node_id": e.node_id})
            })
            .collect()
    };

    // Nodes that keep notifying, and the ones already muted.
    let settings = st.settings();
    let noisy: Vec<Value> = if settings.noisy_threshold == 0 {
        Vec::new()
    } else {
        let since = t - i64::from(settings.noisy_window_min) * 60;
        let rows =
            crate::db::models::alert_events_noisy(&st.meta.pool, since, i64::from(settings.noisy_threshold)).await?;
        // What each of them keeps notifying about, so a mute can name exactly that.
        let mut kinds: HashMap<i64, HashMap<String, i64>> = HashMap::new();
        if !rows.is_empty() {
            for (id, kind, n) in crate::db::models::alert_events_by_kind(&st.meta.pool, since).await? {
                *kinds.entry(id).or_default().entry(crate::state::base_kind(&kind).to_string()).or_default() += n;
            }
        }
        rows.into_iter()
            .filter(|(id, _, _)| !st.mutes.read().get(id).is_some_and(|m| m.until_ts.is_none_or(|u| u > t)))
            .filter_map(|(id, count, last)| {
                let mut by_kind: Vec<(String, i64)> = kinds.remove(&id).unwrap_or_default().into_iter().collect();
                by_kind.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
                let by_kind: Vec<Value> = by_kind.into_iter().map(|(k, n)| json!({"kind": k, "count": n})).collect();
                Some(json!({"node": node_ref(id)?, "count": count, "last_ts": last, "kinds": by_kind}))
            })
            .collect()
    };
    let mutes: Vec<Value> = {
        let all = st.mutes.read().clone();
        let mut rows: Vec<_> = all.values().filter(|m| m.until_ts.is_none_or(|u| u > t)).collect();
        rows.sort_by_key(|m| std::cmp::Reverse(m.created_at));
        rows.into_iter().map(|m| super::mutes::mute_json(&st, m)).collect()
    };

    Ok(Json(json!({
        "ts": t,
        "nodes": snaps.len(),
        "online": online,
        "offline": offline,
        "resources": resources,
        "expiring": expiring,
        "traffic": traffic,
        "cpu_top": cpu_top,
        "mem_top": mem_top,
        "disk": disk.into_iter().take(8).collect::<Vec<_>>(),
        "ping": ping,
        "alerts": alerts,
        "noisy": noisy,
        "noisy_window_min": settings.noisy_window_min,
        "noisy_threshold": settings.noisy_threshold,
        "mutes": mutes,
        "storage": {
            "meta": st.meta.size().await,
            "mon": if st.mon_is_meta() { 0 } else { mon.size().await },
            "mon_kind": crate::api::admin::kind_name(mon.kind),
        },
    })))
}
