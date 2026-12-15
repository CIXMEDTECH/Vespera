//! On-demand admin report. The response is a snapshot, not a live subscription.
//! Keep the output allow-listed: no node credentials, IPs, probe targets, SSH
//! identities or notification templates/bodies in the printable report.

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::header;
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::AnyPool;

use crate::auth::AdminUser;
use crate::db::compact::RES_1D;
use crate::db::{models, report};
use crate::error::{ApiError, ApiResult};
use crate::hub::{Live, traffic};
use crate::state::St;
use crate::uptime::{self, Downtime};

#[derive(Deserialize)]
pub struct ReportQuery {
    range: Option<String>,
}

fn snapshot(l: &Live, latest: Option<&str>) -> Value {
    let n = &l.node;
    let r = l.last.filter(|_| l.online && l.last_at >= l.status_since);
    let (rx, tx) = l.cycle_traffic();
    let last_seen = (l.last_at > 0).then_some(l.last_at).or(n.last_seen);
    json!({
        "name": n.name, "group": n.group_name, "region": l.region,
        "online": l.online, "last_seen": last_seen, "created_at": n.created_at,
        "os": n.os, "arch": n.arch, "kernel": n.kernel, "virtualization": n.virtualization,
        "cpu_name": n.cpu_name, "cpu_cores": n.cpu_cores,
        "mem_total": r.map_or(n.mem_total, |r| r.mem_total as i64),
        "disk_total": r.map_or(n.disk_total, |r| r.disk_total as i64),
        "swap_total": r.map_or(n.swap_total, |r| r.swap_total as i64),
        "agent_version": n.agent_version,
        "update": latest.filter(|v| crate::agent_release::is_newer(v, &n.agent_version)),
        "current": r.map(|r| json!({
            "cpu": r.cpu, "mem": r.mem_used, "disk": r.disk_used, "swap": r.swap_used,
            "load1": r.load1, "net_rx": r.net_rx, "net_tx": r.net_tx,
            "tcp": r.tcp, "udp": r.udp, "procs": r.procs, "uptime": r.uptime,
        })),
        "cycle": {
            "since": l.period_at(), "rx": rx, "tx": tx, "type": n.traffic_limit_type,
            "used": traffic::used(&n.traffic_limit_type, rx, tx), "limit": n.traffic_limit,
        },
        "expired_at": n.expired_at, "auto_renew": n.auto_renew != 0,
        "price": n.price, "currency": n.currency, "billing_cycle": n.billing_cycle,
    })
}

async fn availability(pool: &AnyPool, id: i64, from: i64, to: i64, tracked: i64) -> ApiResult<Value> {
    let from = from.max(tracked).min(to);
    let rows: Vec<models::OutageRow> = sqlx::query_as(
        "SELECT * FROM node_outages WHERE node_id=$1 AND started_at < $2 AND (ended_at IS NULL OR ended_at > $3) \
         ORDER BY started_at DESC",
    )
    .bind(id)
    .bind(to)
    .bind(from)
    .fetch_all(pool)
    .await?;
    let periods: Vec<_> = rows
        .iter()
        .map(|o| Downtime { start: o.started_at.max(from), end: o.ended_at, maintenance: o.maintenance != 0 })
        .filter(|o| o.start < to)
        .collect();
    let recent: Vec<_> = periods
        .iter()
        .take(5)
        .map(|o| {
            json!({
                "from": o.start, "to": o.end.filter(|&e| e <= to), "planned": o.maintenance,
            })
        })
        .collect();
    Ok(json!({
        "from": from, "percent": uptime::percent(&periods, from, to, tracked),
        "down_s": uptime::down_secs(&periods, from, to),
        "outages": periods.iter().filter(|o| !o.maintenance).count(),
        "planned": periods.iter().filter(|o| o.maintenance).count(), "recent": recent,
    }))
}

async fn alerts(pool: &AnyPool, id: i64, from: i64, to: i64) -> ApiResult<Value> {
    let (total, muted, failed, last): (i64, i64, i64, Option<i64>) = sqlx::query_as(
        "SELECT COUNT(*), COUNT(CASE WHEN muted <> 0 THEN 1 END), COUNT(CASE WHEN error <> '' THEN 1 END), MAX(ts) \
         FROM alert_events WHERE node_id=$1 AND ts >= $2 AND ts < $3",
    )
    .bind(id)
    .bind(from)
    .bind(to)
    .fetch_one(pool)
    .await?;
    Ok(json!({"total": total, "muted": muted, "failed": failed, "last": last}))
}

pub async fn generate(
    State(st): State<St>,
    _user: AdminUser,
    Path(key): Path<String>,
    Query(q): Query<ReportQuery>,
) -> ApiResult<Response> {
    let days = match q.range.as_deref().unwrap_or("7d") {
        "24h" => 1,
        "7d" => 7,
        "30d" => 30,
        _ => return Err(ApiError::bad_request("range must be 24h, 7d or 30d")),
    };
    let generated = chrono::Local::now();
    let to = generated.timestamp();
    let from = to - days * RES_1D;
    let latest = st.release.latest().map(|r| r.version);
    // Public node details know the uuid; the admin list also has a numeric id.
    let (id, node, tracked) = st
        .hub
        .with(|nodes| {
            let l = match key.parse::<i64>() {
                Ok(id) => nodes.get(&id),
                Err(_) => nodes.values().find(|l| l.node.uuid == key),
            }?;
            let tracked = if l.last_at > 0 || l.node.last_seen.is_some() {
                st.uptime_since.max(l.node.created_at)
            } else {
                to // Never reported: don't give this node a perfect uptime.
            };
            Some((l.node.id, snapshot(l, latest.as_deref()), tracked))
        })
        .ok_or_else(ApiError::not_found)?;

    let mon = st.mon();
    let keep = &st.settings().retention;
    let history = report::history(&mon.pool, id, from, to, keep).await?;
    let probes: Vec<_> = st
        .ping_tasks
        .read()
        .iter()
        .filter(|t| t.applies_to(id))
        .map(|task| {
            let p = history.probes.get(&task.id);
            json!({"id": task.id, "name": task.name, "kind": task.kind,
            "ok": p.map_or(0, |p| p.ok), "total": p.map_or(0, |p| p.total),
            "avg_ms": p.and_then(report::Probes::avg_ms)})
        })
        .collect();
    let uptime = availability(&st.meta.pool, id, from, to, tracked).await?;
    let ssh = report::ssh(&mon.pool, id, from, to).await?;
    let alerts = alerts(&st.meta.pool, id, from, to).await?;
    // These are actual counter deltas by local calendar day, not an integral
    // of sparsely sampled bandwidth. Label their separate start explicitly.
    let today = traffic::date_key(generated.date_naive());
    let first = traffic::date_key(generated.date_naive() - chrono::Days::new((days - 1) as u64));
    let daily = models::traffic_daily(&mon.pool, id, first).await?;
    let (mut rx, mut tx, mut recorded_days) = (0_i64, 0_i64, 0);
    for (_, down, up) in daily.into_iter().filter(|(day, ..)| *day <= today) {
        rx += down;
        tx += up;
        recorded_days += 1;
    }
    let body = json!({
        "from": from, "to": to, "node": node, "maintenance": st.in_maintenance(id, to),
        "uptime": uptime, "metrics": history.metrics, "probes": probes,
        "traffic": {"from": first, "to": today, "days": recorded_days, "rx": rx, "tx": tx},
        "ssh": ssh, "alerts": alerts, "retention": {"ssh": keep.ssh, "alerts": keep.audit},
    });
    Ok(([(header::CACHE_CONTROL, "private, no-store")], Json(body)).into_response())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Db;
    use crate::hub::Hub;

    #[test]
    fn disconnected_node_keeps_its_quota_but_not_a_live_sample() {
        let hub = Hub::new(vec![models::Node {
            id: 1,
            token: "not-for-export".into(),
            remark: "not-for-export".into(),
            ipv4: Some("not-for-export".into()),
            traffic_limit_type: "up".into(),
            ..Default::default()
        }]);
        let (tx, _rx) = tokio::sync::mpsc::channel(1);
        let (conn, _) = hub.attach(1, tx);
        hub.ingest(1, vespera_proto::Report { cpu: 50.0, net_rx_total: 200, net_tx_total: 100, ..Default::default() });
        let read = || hub.with(|m| snapshot(&m[&1], None));
        assert_eq!(read()["current"]["cpu"], 50.0);
        hub.detach(1, conn);
        let node = read();
        assert_eq!(node["cycle"]["used"], 100);
        assert!(node["current"].is_null());
        assert!(!node.to_string().contains("not-for-export"));
    }

    #[tokio::test]
    async fn clips_outages_and_counts_only_this_nodes_events() -> anyhow::Result<()> {
        let dir = std::env::temp_dir().join(format!("vespera-meta-report-{}", uuid::Uuid::new_v4()));
        let db = Db::connect_meta(&format!("sqlite://{}/meta.db?mode=rwc", dir.display())).await?;
        let pool = &db.pool;
        sqlx::query(
            "INSERT INTO node_outages (node_id,started_at,ended_at,maintenance) VALUES \
            (1,10,60,0),(1,70,80,1),(1,90,NULL,0),(2,50,NULL,0)",
        )
        .execute(pool)
        .await?;
        let up = availability(pool, 1, 20, 100, 50).await.unwrap();
        assert_eq!(up["percent"], 60.0);
        assert_eq!(up["down_s"], 20);
        assert_eq!(up["outages"], 2);
        assert_eq!(up["planned"], 1);
        assert!(up["recent"][0]["to"].is_null());
        assert!(availability(pool, 1, 20, 100, 100).await.unwrap()["percent"].is_null());
        sqlx::query(
            "INSERT INTO alert_events (node_id,ts,kind,title,body,muted,error) VALUES \
            (1,20,'load','','',1,''),(1,21,'load','','',0,'failed'),(2,30,'load','','',0,''),(1,100,'load','','',0,'')",
        )
        .execute(pool)
        .await?;
        assert_eq!(alerts(pool, 1, 20, 100).await.unwrap(), json!({"total":2,"muted":1,"failed":1,"last":21}));
        pool.close().await;
        let _ = std::fs::remove_dir_all(dir);
        Ok(())
    }
}
