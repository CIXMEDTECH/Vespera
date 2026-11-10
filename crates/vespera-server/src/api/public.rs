use std::collections::{BTreeMap, HashMap};

use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::HeaderMap;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::auth::{ClientIp, is_admin, session_user};
use crate::consts;
use crate::db::compact::{PING, RES_1D, RES_1H, RES_1M, RES_5M, Retention, pick_res};
use crate::db::models::Node;
use crate::db::now;
use crate::error::{ApiError, ApiResult};
use crate::hub::Live;
use crate::state::{AGGREGATE_CACHE_SECS, Settings, St};

pub async fn info(State(st): State<St>, headers: HeaderMap) -> Json<Value> {
    let real = st.settings();
    let hidden = real.strict_private && !is_admin(&st, &headers).await;
    let neutral = Settings::neutral();
    let s: &Settings = if hidden { &neutral } else { &real };
    let credits = if hidden { Vec::new() } else { st.geoip.credits() };
    Json(json!({
        "site_name": s.site_name,
        "site_description": s.site_description,
        "version": if hidden { "" } else { consts::VERSION },
        "private_site": s.private_site,
        "strict_private": s.strict_private,
        "show_billing": s.show_billing,
        "show_traffic": s.show_traffic,
        "default_view": s.default_view,
        "logo_version": if hidden { 0 } else { crate::static_files::logo_version(&st) },
        "geoip_attribution": !credits.is_empty(),
        "geoip_credits": credits.iter().map(|(name, url)| json!({"name": name, "url": url})).collect::<Vec<_>>(),
        "home_cards": s.home_cards,
        "offline_position": s.offline_position,
        "card_ping_chart": s.card_ping_chart,
        "card_chart": s.card_chart,
        "card_ping_test_public": s.card_ping_test_public,
        "card_metrics": s.card_metrics,
        "card_spark": s.card_spark,
        "visitor_info": s.visitor_info && !hidden,
        "theme": s.active_theme,
        "color_mode": s.color_mode,
        "bg_light": s.bg_light,
        "bg_dark": s.bg_dark,
        "bg_blur": s.bg_blur,
        "bg_overlay": s.bg_overlay,
        "history_days": s.retention.metrics_days(),
    }))
}

/// The caller's own address and where it is from, for the badge on the home page.
/// Nothing is stored. Off unless the admin turns it on.
pub async fn visitor(
    State(st): State<St>,
    headers: HeaderMap,
    ClientIp(ip): ClientIp,
) -> ApiResult<axum::response::Response> {
    use axum::response::IntoResponse;
    if !st.settings().visitor_info {
        return Err(ApiError::not_found());
    }
    viewer(&st, &headers, &ip).await?;
    if !st.visitor_gate.allow(&ip, std::time::Instant::now()) {
        return Err(ApiError::new(axum::http::StatusCode::TOO_MANY_REQUESTS, "slow down"));
    }
    let g = st.geoip.visitor(&ip).unwrap_or_default();
    let body = json!({
        "ip": ip, "country": g.country, "country_name": g.country_name, "region": g.region, "city": g.city,
        "asn": g.asn, "org": g.org,
    });
    Ok(([(axum::http::header::CACHE_CONTROL, "private, no-store")], Json(body)).into_response())
}

/// What a request may see of the public API.
pub struct Viewer {
    pub admin: bool,
}

/// Rejects guests on a private site; tells callers whether the viewer is an admin.
pub async fn viewer(st: &St, headers: &HeaderMap, ip: &str) -> ApiResult<Viewer> {
    let admin = session_user(st, headers, ip).await.is_some();
    if st.settings().private_site && !admin && !crate::share::allowed(st, headers) {
        return Err(ApiError::new(axum::http::StatusCode::UNAUTHORIZED, "private"));
    }
    Ok(Viewer { admin })
}

#[derive(Serialize)]
pub struct PublicNode {
    pub uuid: String,
    pub name: String,
    pub group: String,
    pub tags: Vec<String>,
    pub weight: i64,
    pub hidden: bool,
    pub public_remark: String,
    pub cpu_name: String,
    pub cpu_cores: i64,
    pub arch: String,
    pub os: String,
    pub kernel: String,
    pub virtualization: String,
    pub mem_total: i64,
    pub swap_total: i64,
    pub disk_total: i64,
    pub agent_version: String,
    pub boot_time: i64,
    // Billing (omitted for guests when `show_billing` is off).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub price: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub currency: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub billing_cycle: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub expired_at: Option<i64>,
    // Traffic quota (omitted for guests when `show_traffic` is off).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub traffic_limit: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub traffic_limit_type: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub traffic_reset_day: Option<i64>,
    /// `none`, `monthly` or `days`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub traffic_reset: Option<String>,
    pub has_ipv4: bool,
    pub has_ipv6: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ipv4: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ipv6: Option<String>,
    /// ISO country code from GeoIP.
    pub region: Option<String>,
    pub online: bool,
}

/// Which optional groups of fields a viewer gets.
#[derive(Clone, Copy)]
pub struct Visibility {
    pub billing: bool,
    pub traffic: bool,
    pub ip: bool,
}

impl Visibility {
    pub fn for_viewer(st: &St, v: &Viewer) -> Self {
        let s = st.settings();
        Self { billing: v.admin || s.show_billing, traffic: v.admin || s.show_traffic, ip: v.admin || s.public_show_ip }
    }
}

pub fn public_node(n: &Node, l: Option<&Live>, vis: Visibility) -> PublicNode {
    let bill = vis.billing;
    let traf = vis.traffic;
    PublicNode {
        uuid: n.uuid.clone(),
        name: n.name.clone(),
        group: n.group_name.clone(),
        tags: n.tags(),
        weight: n.weight,
        hidden: n.hidden != 0,
        public_remark: n.public_remark.clone(),
        cpu_name: n.cpu_name.clone(),
        cpu_cores: n.cpu_cores,
        arch: n.arch.clone(),
        os: n.os.clone(),
        kernel: n.kernel.clone(),
        virtualization: n.virtualization.clone(),
        mem_total: n.mem_total,
        swap_total: n.swap_total,
        disk_total: n.disk_total,
        agent_version: n.agent_version.clone(),
        boot_time: n.boot_time,
        price: bill.then_some(n.price),
        currency: bill.then(|| n.currency.clone()),
        billing_cycle: bill.then_some(n.billing_cycle),
        expired_at: n.expired_at.filter(|_| bill),
        traffic_limit: traf.then_some(n.traffic_limit),
        traffic_limit_type: traf.then(|| n.traffic_limit_type.clone()),
        traffic_reset_day: traf.then_some(n.traffic_reset_day),
        traffic_reset: traf.then(|| n.traffic_reset.clone()),
        has_ipv4: n.ipv4.is_some(),
        has_ipv6: n.ipv6.is_some(),
        ipv4: n.ipv4.clone().filter(|_| vis.ip),
        ipv6: n.ipv6.clone().filter(|_| vis.ip),
        region: l.and_then(|l| l.region.clone()),
        online: l.is_some_and(|l| l.online),
    }
}

pub async fn nodes(
    State(st): State<St>,
    headers: HeaderMap,
    ClientIp(ip): ClientIp,
) -> ApiResult<Json<Vec<PublicNode>>> {
    let v = viewer(&st, &headers, &ip).await?;
    let vis = Visibility::for_viewer(&st, &v);
    let mut out: Vec<PublicNode> = st.hub.with(|m| {
        m.values().filter(|l| v.admin || l.node.hidden == 0).map(|l| public_node(&l.node, Some(l), vis)).collect()
    });
    out.sort_by(|a, b| a.weight.cmp(&b.weight).then_with(|| a.name.cmp(&b.name)));
    Ok(Json(out))
}

/// Resolve a node uuid, hiding hidden nodes from guests.
async fn visible_node(st: &St, headers: &HeaderMap, ip: &str, uuid: &str) -> ApiResult<Node> {
    node_for(st, &viewer(st, headers, ip).await?, uuid)
}

/// The node `uuid`, unless it is hidden from this viewer.
pub fn node_for(st: &St, v: &Viewer, uuid: &str) -> ApiResult<Node> {
    let node = st.hub.with(|m| m.values().find(|l| l.node.uuid == uuid).map(|l| l.node.clone()));
    let node = node.ok_or_else(ApiError::not_found)?;
    if node.hidden != 0 && !v.admin {
        return Err(ApiError::not_found());
    }
    Ok(node)
}

/// Active theme and its configuration values (defaults merged in).
pub async fn theme(State(st): State<St>, headers: HeaderMap, ClientIp(ip): ClientIp) -> ApiResult<Json<Value>> {
    viewer(&st, &headers, &ip).await?;
    Ok(Json(crate::themes::public_info(&st).await))
}

#[derive(Deserialize)]
pub struct RangeQuery {
    #[serde(default)]
    range: String,
}

/// (seconds back, source resolution, bucket size)
fn metric_range(r: &str, keep: &Retention) -> (i64, i64, i64) {
    let (back, bucket) = match r {
        "6h" => (6 * 3600, 60),
        "24h" => (86400, 120),
        "7d" => (7 * 86400, 900),
        "30d" => (30 * 86400, 3600),
        "1y" => (365 * 86400, 43200),
        _ => (3600, 60),
    };
    let daily = crate::db::compact::DAILY_METRICS.iter().map(|m| keep.days(m.0)).max().unwrap_or(0) * RES_1D;
    let kept: Vec<(i64, i64)> =
        [RES_1M, RES_5M, RES_1H].iter().map(|&res| (res, keep.bucket_secs(res))).chain([(RES_1D, daily)]).collect();
    let res = pick_res(&kept, back, bucket);
    (back, res, bucket.max(res))
}

/// Chart columns; a value is null where a metric is not kept at the resolution read.
#[derive(Serialize, Default)]
pub struct Series {
    res: i64,
    ts: Vec<i64>,
    cpu: Vec<Option<f64>>,
    cpu_max: Vec<Option<f64>>,
    mem: Vec<Option<i64>>,
    swap: Vec<Option<i64>>,
    disk: Vec<Option<i64>>,
    net_rx: Vec<Option<i64>>,
    net_tx: Vec<Option<i64>>,
    load1: Vec<Option<f64>>,
    tcp: Vec<Option<i64>>,
    udp: Vec<Option<i64>>,
    procs: Vec<Option<i64>>,
}

type MetricTuple = (i64, f64, f64, i64, i64, i64, i64, i64, f64, i64, i64, i64);

pub async fn metrics(
    State(st): State<St>,
    headers: HeaderMap,
    ClientIp(ip): ClientIp,
    Path(uuid): Path<String>,
    Query(q): Query<RangeQuery>,
) -> ApiResult<Json<Series>> {
    let node = visible_node(&st, &headers, &ip, &uuid).await?;
    let mut s = Series::default();
    if q.range == "live" {
        s.res = 0;
        for x in st.hub.ring(node.id) {
            s.ts.push(x.ts);
            s.cpu.push(Some(x.cpu as f64));
            s.cpu_max.push(Some(x.cpu as f64));
            s.mem.push(Some(x.mem as i64));
            s.swap.push(Some(x.swap as i64));
            s.disk.push(Some(x.disk as i64));
            s.net_rx.push(Some(x.net_rx as i64));
            s.net_tx.push(Some(x.net_tx as i64));
            s.load1.push(Some(x.load1 as f64));
            s.tcp.push(Some(x.tcp as i64));
            s.udp.push(Some(x.udp as i64));
            s.procs.push(Some(x.procs as i64));
        }
        return Ok(Json(s));
    }
    let (back, res, bucket) = metric_range(&q.range, &st.settings().retention);
    s.res = bucket;
    if res == RES_1D {
        daily_series(&st, node.id, now() - back, &mut s).await?;
        return Ok(Json(s));
    }
    let rows: Vec<MetricTuple> = sqlx::query_as(
        "SELECT (ts / $1) * $1 AS b, CAST(AVG(cpu) AS DOUBLE PRECISION), MAX(cpu_max), CAST(AVG(mem) AS BIGINT), \
         CAST(AVG(swap) AS BIGINT), CAST(AVG(disk) AS BIGINT), CAST(AVG(net_rx) AS BIGINT), CAST(AVG(net_tx) AS BIGINT), \
         CAST(AVG(load1) AS DOUBLE PRECISION), CAST(AVG(tcp) AS BIGINT), CAST(AVG(udp) AS BIGINT), CAST(AVG(procs) AS BIGINT) \
         FROM metrics WHERE node_id = $2 AND res = $3 AND ts >= $4 GROUP BY b ORDER BY b",
    )
    .bind(bucket)
    .bind(node.id)
    .bind(res)
    .bind(now() - back)
    .fetch_all(&st.mon().pool)
    .await?;
    for r in rows {
        s.ts.push(r.0);
        s.cpu.push(Some((r.1 * 100.0).round() / 100.0));
        s.cpu_max.push(Some(r.2));
        s.mem.push(Some(r.3));
        s.swap.push(Some(r.4));
        s.disk.push(Some(r.5));
        s.net_rx.push(Some(r.6));
        s.net_tx.push(Some(r.7));
        s.load1.push(Some((r.8 * 100.0).round() / 100.0));
        s.tcp.push(Some(r.9));
        s.udp.push(Some(r.10));
        s.procs.push(Some(r.11));
    }
    Ok(Json(s))
}

/// Daily buckets since `since`, one column per metric; metrics not kept per day stay null.
async fn daily_series(st: &St, node_id: i64, since: i64, s: &mut Series) -> ApiResult<()> {
    let rows: Vec<(i64, String, f64, f64)> = sqlx::query_as(
        "SELECT ts, metric, avg_value, max_value FROM metric_daily WHERE node_id = $1 AND ts >= $2 ORDER BY ts",
    )
    .bind(node_id)
    .bind(since)
    .fetch_all(&st.mon().pool)
    .await?;
    s.ts = rows.iter().map(|r| r.0).collect();
    s.ts.dedup();
    let n = s.ts.len();
    let index: HashMap<i64, usize> = s.ts.iter().enumerate().map(|(i, t)| (*t, i)).collect();
    let floats = || vec![None; n];
    let ints = || vec![None; n];
    (s.cpu, s.cpu_max, s.load1) = (floats(), floats(), floats());
    (s.mem, s.swap, s.disk, s.net_rx, s.net_tx, s.tcp, s.udp, s.procs) =
        (ints(), ints(), ints(), ints(), ints(), ints(), ints(), ints());
    for (ts, metric, avg, max) in rows {
        let i = index[&ts];
        let int = Some(avg.round() as i64);
        match metric.as_str() {
            "cpu" => {
                s.cpu[i] = Some((avg * 100.0).round() / 100.0);
                s.cpu_max[i] = Some(max);
            }
            "load1" => s.load1[i] = Some((avg * 100.0).round() / 100.0),
            "mem" => s.mem[i] = int,
            "swap" => s.swap[i] = int,
            "disk" => s.disk[i] = int,
            "net_rx" => s.net_rx[i] = int,
            "net_tx" => s.net_tx[i] = int,
            "tcp" => s.tcp[i] = int,
            "udp" => s.udp[i] = int,
            "procs" => s.procs[i] = int,
            _ => {}
        }
    }
    Ok(())
}

#[derive(Serialize)]
pub struct PingTaskInfo {
    id: i64,
    name: String,
    kind: String,
    interval_s: i64,
}

#[derive(Serialize, Default)]
pub struct PingSeries {
    avg: Vec<Option<f64>>,
    loss: Vec<Option<f64>>,
}

/// The last probe of a task.
#[derive(Serialize)]
pub struct PingLatest {
    ts: i64,
    /// `None`: it got no answer.
    rtt_ms: Option<f64>,
}

impl PingLatest {
    fn of(l: &Live, task: i64) -> Option<Self> {
        l.pings.get(&task)?.back().map(|(ts, rtt)| Self { ts: *ts, rtt_ms: rtt.map(rtt_ms) })
    }
}

fn rtt_ms(us: u32) -> f64 {
    (us as f64 / 10.0).round() / 100.0
}

#[derive(Serialize)]
pub struct PingResponse {
    bucket: i64,
    tasks: Vec<PingTaskInfo>,
    ts: Vec<i64>,
    series: BTreeMap<i64, PingSeries>,
    /// Absent for tasks not heard from since the panel started.
    latest: BTreeMap<i64, PingLatest>,
}

/// (seconds back, bucket size) of a latency chart range.
fn ping_range(r: &str) -> (i64, i64) {
    match r {
        "6h" => (6 * 3600, 300),
        "24h" => (86400, 600),
        "7d" => (7 * 86400, 3600),
        "30d" => (30 * 86400, 3600),
        "1y" => (365 * 86400, 43200),
        _ => (3600, 60),
    }
}

pub async fn ping(
    State(st): State<St>,
    headers: HeaderMap,
    ClientIp(ip): ClientIp,
    Path(uuid): Path<String>,
    Query(q): Query<RangeQuery>,
) -> ApiResult<Json<PingResponse>> {
    let node = visible_node(&st, &headers, &ip, &uuid).await?;
    let tasks: Vec<PingTaskInfo> = st
        .ping_tasks
        .read()
        .iter()
        .filter(|t| t.applies_to(node.id))
        .map(|t| PingTaskInfo { id: t.id, name: t.name.clone(), kind: t.kind.clone(), interval_s: t.interval_s })
        .collect();
    let (back, bucket) = ping_range(&q.range);
    let res = ping_res(&st.settings().retention, back, bucket);
    let bucket = bucket.max(res);
    let since = now() - back;
    // (task, bucket, avg_us, ok, total)
    let sql = if res > 0 {
        let table = ping_table(res);
        format!(
            "SELECT task_id, (ts / $1) * $1 AS b, CAST(SUM(avg_us * ok) / NULLIF(SUM(ok), 0) AS DOUBLE PRECISION), \
             CAST(SUM(ok) AS BIGINT), CAST(SUM(total) AS BIGINT) FROM {table} WHERE node_id = $2 AND ts >= $3 \
             GROUP BY task_id, b ORDER BY b"
        )
    } else {
        "SELECT task_id, (ts / $1) * $1 AS b, CAST(AVG(rtt_us) AS DOUBLE PRECISION), COUNT(rtt_us), COUNT(*) \
         FROM ping_records WHERE node_id = $2 AND ts >= $3 GROUP BY task_id, b ORDER BY b"
            .to_string()
    };
    let rows: Vec<(i64, i64, Option<f64>, i64, i64)> =
        sqlx::query_as(&sql).bind(bucket).bind(node.id).bind(since).fetch_all(&st.mon().pool).await?;

    let mut ts: Vec<i64> = rows.iter().map(|r| r.1).collect();
    ts.sort_unstable();
    ts.dedup();
    let index: HashMap<i64, usize> = ts.iter().enumerate().map(|(i, t)| (*t, i)).collect();
    let mut series: BTreeMap<i64, PingSeries> = BTreeMap::new();
    for t in &tasks {
        series.insert(t.id, PingSeries { avg: vec![None; ts.len()], loss: vec![None; ts.len()] });
    }
    for (task, b, avg, ok, total) in rows {
        let Some(s) = series.get_mut(&task) else { continue };
        let i = index[&b];
        s.avg[i] = avg.map(|v| (v / 10.0).round() / 100.0);
        s.loss[i] = (total > 0).then(|| 1.0 - ok as f64 / total as f64);
    }
    let latest = st.hub.with(|m| {
        let live = m.get(&node.id);
        tasks.iter().filter_map(|t| Some((t.id, PingLatest::of(live?, t.id)?))).collect()
    });
    Ok(Json(PingResponse { bucket, tasks, ts, series, latest }))
}

/// Which latency tier to read; 0 stands for the raw probes.
fn ping_res(keep: &Retention, back: i64, bucket: i64) -> i64 {
    // Raw probes are kept like 1-minute buckets.
    let kept = [
        (0, keep.bucket_secs(RES_1M)),
        (RES_5M, keep.bucket_secs(RES_5M)),
        (RES_1H, keep.bucket_secs(RES_1H)),
        (RES_1D, keep.days(PING) * RES_1D),
    ];
    pick_res(&kept, back, bucket)
}

fn ping_table(res: i64) -> &'static str {
    match res {
        RES_5M => "ping_5m",
        RES_1H => "ping_hourly",
        _ => "ping_daily",
    }
}

#[derive(Serialize)]
pub struct OverviewCell {
    #[serde(skip_serializing_if = "Option::is_none")]
    latest: Option<PingLatest>,
    /// Over the last 24 hours.
    avg_ms: Option<f64>,
    /// Lost share over the last 24 hours, 0..=1.
    loss: Option<f64>,
}

#[derive(Serialize)]
pub struct OverviewNode {
    uuid: String,
    name: String,
    region: Option<String>,
    online: bool,
    cells: BTreeMap<i64, OverviewCell>,
}

/// (node, task) -> (average µs, replies, probes) over the last day.
pub type PingDayRows = HashMap<(i64, i64), (Option<f64>, i64, i64)>;

#[derive(Serialize)]
pub struct PingOverview {
    tasks: Vec<PingTaskInfo>,
    nodes: Vec<OverviewNode>,
}

/// Every visible node against every ping task, for the latency overview.
pub async fn ping_overview(
    State(st): State<St>,
    headers: HeaderMap,
    ClientIp(ip): ClientIp,
) -> ApiResult<Json<PingOverview>> {
    let v = viewer(&st, &headers, &ip).await?;
    let back = 86400;
    let res = ping_res(&st.settings().retention, back, RES_1H);
    let sql = if res > 0 {
        format!(
            "SELECT node_id, task_id, CAST(SUM(avg_us * ok) / NULLIF(SUM(ok), 0) AS DOUBLE PRECISION), \
             CAST(SUM(ok) AS BIGINT), CAST(SUM(total) AS BIGINT) FROM {} WHERE ts >= $1 GROUP BY node_id, task_id",
            ping_table(res)
        )
    } else {
        "SELECT node_id, task_id, CAST(AVG(rtt_us) AS DOUBLE PRECISION), COUNT(rtt_us), COUNT(*) \
         FROM ping_records WHERE ts >= $1 GROUP BY node_id, task_id"
            .to_string()
    };
    // The scan covers every node, so guests share one result for a while.
    let stats = match st.ping_overview_cache.get(&res, AGGREGATE_CACHE_SECS) {
        Some(s) => s,
        None => {
            let rows: Vec<(i64, i64, Option<f64>, i64, i64)> =
                sqlx::query_as(&sql).bind(now() - back).fetch_all(&st.mon().pool).await?;
            let stats = rows.into_iter().map(|(n, t, avg, ok, total)| ((n, t), (avg, ok, total))).collect();
            st.ping_overview_cache.put(res, stats)
        }
    };

    let all = st.ping_tasks.read().clone();
    let mut nodes: Vec<(i64, OverviewNode)> = st.hub.with(|m| {
        m.iter()
            .filter(|(_, l)| v.admin || l.node.hidden == 0)
            .map(|(id, l)| {
                let cells = all
                    .iter()
                    .filter(|t| t.applies_to(*id))
                    .map(|t| {
                        let s = stats.get(&(*id, t.id));
                        let cell = OverviewCell {
                            latest: PingLatest::of(l, t.id),
                            avg_ms: s.and_then(|s| s.0).map(|us| (us / 10.0).round() / 100.0),
                            loss: s.filter(|s| s.2 > 0).map(|s| 1.0 - s.1 as f64 / s.2 as f64),
                        };
                        (t.id, cell)
                    })
                    .collect();
                let node = OverviewNode {
                    uuid: l.node.uuid.clone(),
                    name: l.node.name.clone(),
                    region: l.region.clone(),
                    online: l.online,
                    cells,
                };
                (l.node.weight, node)
            })
            .collect()
    });
    nodes.sort_by(|a, b| (a.0, &a.1.name).cmp(&(b.0, &b.1.name)));
    let nodes: Vec<OverviewNode> = nodes.into_iter().map(|(_, n)| n).collect();
    let tasks = all
        .iter()
        .filter(|t| nodes.iter().any(|n| n.cells.contains_key(&t.id)))
        .map(|t| PingTaskInfo { id: t.id, name: t.name.clone(), kind: t.kind.clone(), interval_s: t.interval_s })
        .collect();
    Ok(Json(PingOverview { tasks, nodes }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coarser_resolution_when_not_kept() {
        let keep = Retention::default();
        assert_eq!(metric_range("1h", &keep), (3600, RES_1M, 60));
        assert_eq!(metric_range("24h", &keep), (86400, RES_5M, 300));
        assert_eq!(metric_range("7d", &keep), (7 * 86400, RES_1H, 3600));
        assert_eq!(metric_range("30d", &keep), (30 * 86400, RES_1D, 86400));
        let mut long = keep.clone();
        long.bucket_1m_minutes = 2880;
        assert_eq!(metric_range("24h", &long), (86400, RES_1M, 120));
    }
}
