use std::collections::HashMap;

use axum::Json;
use axum::body::Bytes;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, header};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use vespera_proto::{ErrorCode, PingKind, ServerMsg};

use crate::auth::{self, AdminUser, ClientIp};
use crate::consts;
use crate::db::compact::Retention;
use crate::db::models::{self, ChannelEdit, Node, NodeEdit, PingTaskEdit, RuleEdit};
use crate::db::storage::{self, StorageCfg};
use crate::db::{Kind, now};
use crate::error::{ApiError, ApiResult};
use crate::hub::{Live, UpgradeStatus, traffic};
use crate::notify::{self, Notification};
use crate::state::{Settings, St};

type JsonResult = ApiResult<Json<Value>>;

fn ok() -> JsonResult {
    Ok(Json(json!({"ok": true})))
}

// ---------------------------------------------------------------------------
// nodes
// ---------------------------------------------------------------------------

#[derive(Serialize)]
pub struct AdminNode {
    id: i64,
    uuid: String,
    token: String,
    name: String,
    group_name: String,
    tags: Vec<String>,
    weight: i64,
    hidden: bool,
    remark: String,
    public_remark: String,
    cpu_name: String,
    cpu_cores: i64,
    arch: String,
    os: String,
    kernel: String,
    virtualization: String,
    mem_total: i64,
    swap_total: i64,
    disk_total: i64,
    ipv4: Option<String>,
    ipv6: Option<String>,
    agent_version: String,
    price: f64,
    currency: String,
    billing_cycle: i64,
    expired_at: Option<i64>,
    auto_renew: bool,
    traffic_limit: i64,
    traffic_limit_type: String,
    traffic_reset_day: i64,
    traffic_reset: String,
    traffic_reset_days: i64,
    traffic_persist: bool,
    cycle_rx: i64,
    cycle_tx: i64,
    period_at: i64,
    region: Option<String>,
    /// The connected agent accepts upgrade orders.
    can_upgrade: bool,
    /// A newer agent release than this node runs is known.
    upgrade_available: bool,
    upgrade: Option<UpgradeStatus>,
    online: bool,
    last_seen: Option<i64>,
    created_at: i64,
}

fn admin_node(n: &Node, l: Option<&Live>, latest: Option<&str>) -> AdminNode {
    let online = l.is_some_and(|l| l.online);
    let cycle = l.map(|l| l.cycle_traffic()).unwrap_or_default();
    AdminNode {
        id: n.id,
        uuid: n.uuid.clone(),
        token: n.token.clone(),
        name: n.name.clone(),
        group_name: n.group_name.clone(),
        tags: n.tags(),
        weight: n.weight,
        hidden: n.hidden != 0,
        remark: n.remark.clone(),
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
        ipv4: n.ipv4.clone(),
        ipv6: n.ipv6.clone(),
        agent_version: n.agent_version.clone(),
        price: n.price,
        currency: n.currency.clone(),
        billing_cycle: n.billing_cycle,
        expired_at: n.expired_at,
        auto_renew: n.auto_renew != 0,
        traffic_limit: n.traffic_limit,
        traffic_limit_type: n.traffic_limit_type.clone(),
        traffic_reset_day: n.traffic_reset_day,
        traffic_reset: n.traffic_reset.clone(),
        traffic_reset_days: n.traffic_reset_days,
        traffic_persist: n.traffic_persist != 0,
        cycle_rx: cycle.0,
        cycle_tx: cycle.1,
        period_at: l.map(|l| l.period_at()).unwrap_or(n.traffic_period_at),
        region: l.and_then(|l| l.region.clone()),
        can_upgrade: l.is_some_and(|l| l.features.iter().any(|f| f == vespera_proto::FEATURE_UPGRADE)),
        upgrade_available: latest.is_some_and(|v| crate::agent_release::is_newer(v, &n.agent_version)),
        upgrade: l.and_then(|l| l.upgrade.clone()),
        online,
        last_seen: n.last_seen,
        created_at: n.created_at,
    }
}

pub async fn nodes_list(State(st): State<St>, _u: AdminUser) -> Json<Vec<AdminNode>> {
    let latest = st.release.latest().map(|r| r.version);
    let mut v: Vec<AdminNode> =
        st.hub.with(|m| m.values().map(|l| admin_node(&l.node, Some(l), latest.as_deref())).collect());
    v.sort_by(|a, b| a.weight.cmp(&b.weight).then(a.id.cmp(&b.id)));
    Json(v)
}

pub async fn node_create(
    State(st): State<St>,
    _u: AdminUser,
    ClientIp(ip): ClientIp,
    Json(mut e): Json<NodeEdit>,
) -> ApiResult<Json<AdminNode>> {
    e.normalize();
    if e.name.is_empty() {
        return Err(ApiError::bad_request("name is required"));
    }
    let uuid = uuid::Uuid::new_v4().to_string();
    let token = auth::random_token(24);
    let node = models::node_insert(&st.meta.pool, &e, &uuid, &token).await?;
    st.hub.upsert_node(node.clone());
    models::audit(&st.meta.pool, "node_created", &node.name, &ip).await;
    Ok(Json(admin_node(&node, None, None)))
}

pub async fn node_update(
    State(st): State<St>,
    _u: AdminUser,
    Path(id): Path<i64>,
    Json(mut e): Json<NodeEdit>,
) -> ApiResult<Json<AdminNode>> {
    e.normalize();
    if e.name.is_empty() {
        return Err(ApiError::bad_request("name is required"));
    }
    if !models::node_update(&st.meta.pool, id, &e).await? {
        return Err(ApiError::not_found());
    }
    let node = models::node_get(&st.meta.pool, id).await?.ok_or_else(ApiError::not_found)?;
    st.hub.upsert_node(node.clone());
    let latest = st.release.latest().map(|r| r.version);
    Ok(Json(st.hub.with(|m| admin_node(&node, m.get(&id), latest.as_deref()))))
}

pub async fn node_delete(
    State(st): State<St>,
    _u: AdminUser,
    ClientIp(ip): ClientIp,
    Path(id): Path<i64>,
) -> JsonResult {
    let name = st.hub.node(id).map(|n| n.name).unwrap_or_default();
    if !models::node_delete(&st.meta.pool, &st.mon().pool, id).await? {
        return Err(ApiError::not_found());
    }
    if let Some(tx) = st.hub.remove_node(id) {
        let _ = tx.try_send(ServerMsg::Error { code: ErrorCode::BadToken, msg: "node deleted".into() });
    }
    if models::mute_delete(&st.meta.pool, id).await? {
        st.reload_mutes().await?;
    }
    models::audit(&st.meta.pool, "node_deleted", &name, &ip).await;
    ok()
}

pub async fn node_reset_token(State(st): State<St>, _u: AdminUser, Path(id): Path<i64>) -> JsonResult {
    let mut node = st.hub.node(id).ok_or_else(ApiError::not_found)?;
    let token = auth::random_token(24);
    models::node_set_token(&st.meta.pool, id, &token).await?;
    node.token = token.clone();
    st.hub.upsert_node(node);
    if let Some(tx) = st.hub.kick(id) {
        let _ = tx.try_send(ServerMsg::Error { code: ErrorCode::BadToken, msg: "token reset".into() });
    }
    Ok(Json(json!({"token": token})))
}

#[derive(Deserialize)]
pub struct OrderItem {
    id: i64,
    weight: i64,
}

pub async fn nodes_order(State(st): State<St>, _u: AdminUser, Json(items): Json<Vec<OrderItem>>) -> JsonResult {
    let pairs: Vec<(i64, i64)> = items.iter().map(|i| (i.id, i.weight)).collect();
    models::node_set_weights(&st.meta.pool, &pairs).await?;
    for (id, w) in pairs {
        if let Some(mut n) = st.hub.node(id) {
            n.weight = w;
            st.hub.upsert_node(n);
        }
    }
    ok()
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct InstallQuery {
    mirror: bool,
    disable_ssh: bool,
    interval: Option<f64>,
    insecure: bool,
    nic_include: String,
    nic_exclude: String,
}

/// Panel URL as seen by agents: the configured one, else derived from the request.
fn panel_url(settings: &Settings, headers: &HeaderMap) -> String {
    if !settings.panel_url.trim().is_empty() {
        return settings.panel_url.trim().trim_end_matches('/').to_string();
    }
    let host = headers
        .get("x-forwarded-host")
        .or_else(|| headers.get(header::HOST))
        .and_then(|v| v.to_str().ok())
        .unwrap_or("localhost:25880");
    let scheme = if auth::is_https(headers) { "https" } else { "http" };
    format!("{scheme}://{host}")
}

fn shell_quote(s: &str) -> String {
    if !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || "-_./:=@,+".contains(c)) {
        s.to_string()
    } else {
        format!("'{}'", s.replace('\'', "'\\''"))
    }
}

/// A PowerShell single-quoted string: nothing inside is expanded, `'` doubles.
fn ps_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}

/// A NIC pattern for the agent command line of the Windows service, which
/// install.ps1 writes unquoted: spaces (adapter names like "Ethernet 2")
/// become `?`, which the agent's glob matches against any one character.
fn windows_nic_pattern(s: &str) -> String {
    s.trim().chars().filter(|c| *c != '"').map(|c| if c.is_whitespace() { '?' } else { c }).collect()
}

pub async fn node_install(
    State(st): State<St>,
    _u: AdminUser,
    headers: HeaderMap,
    Path(id): Path<i64>,
    Query(q): Query<InstallQuery>,
) -> JsonResult {
    let node = st.hub.node(id).ok_or_else(ApiError::not_found)?;
    let settings = st.settings();
    let endpoint = panel_url(&settings, &headers);
    let mirror = settings.install_mirror.trim().to_string();
    let use_mirror = q.mirror && !mirror.is_empty();
    let script = consts::install_script_url();
    let script_url = if use_mirror { format!("{mirror}{script}") } else { script.clone() };

    let mut args = vec!["-e".to_string(), shell_quote(&endpoint), "-t".into(), shell_quote(&node.token)];
    if use_mirror {
        args.push("--mirror".into());
        args.push(shell_quote(&mirror));
    }
    if q.disable_ssh {
        args.push("--disable-ssh".into());
    }
    if q.insecure {
        args.push("--insecure".into());
    }
    if let Some(i) = q.interval.filter(|i| *i > 0.0 && (*i - 1.0).abs() > f64::EPSILON) {
        args.push("--interval".into());
        args.push(i.to_string());
    }
    if !q.nic_include.trim().is_empty() {
        args.push("--nic-include".into());
        args.push(shell_quote(q.nic_include.trim()));
    }
    if !q.nic_exclude.trim().is_empty() {
        args.push("--nic-exclude".into());
        args.push(shell_quote(q.nic_exclude.trim()));
    }
    let command = format!("curl -fsSL {} | sudo bash -s -- {}", shell_quote(&script_url), args.join(" "));

    // Windows: install.ps1 in an elevated PowerShell. Agent flags travel as one
    // -AgentArgs string; --disable-ssh is left out, there is no SSH monitoring
    // on Windows.
    let ps1 = consts::install_ps1_url();
    let windows_script_url = if use_mirror { format!("{mirror}{ps1}") } else { ps1 };
    let mut agent_args: Vec<String> = Vec::new();
    if q.insecure {
        agent_args.push("--insecure".into());
    }
    if let Some(i) = q.interval.filter(|i| *i > 0.0 && (*i - 1.0).abs() > f64::EPSILON) {
        agent_args.push(format!("--interval {i}"));
    }
    if !q.nic_include.trim().is_empty() {
        agent_args.push(format!("--nic-include {}", windows_nic_pattern(&q.nic_include)));
    }
    if !q.nic_exclude.trim().is_empty() {
        agent_args.push(format!("--nic-exclude {}", windows_nic_pattern(&q.nic_exclude)));
    }
    let mut ps_args = vec!["-Endpoint".to_string(), ps_quote(&endpoint), "-Token".into(), ps_quote(&node.token)];
    if use_mirror {
        ps_args.push("-Mirror".into());
        ps_args.push(ps_quote(&mirror));
    }
    if !agent_args.is_empty() {
        ps_args.push("-AgentArgs".into());
        ps_args.push(ps_quote(&agent_args.join(" ")));
    }
    // Windows PowerShell 5.1 on older systems does not offer TLS 1.2 by default,
    // which GitHub requires; 3072 is Tls12.
    let windows_command = format!(
        "[Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor 3072; \
         & ([scriptblock]::Create((irm {}))) {}",
        ps_quote(&windows_script_url),
        ps_args.join(" ")
    );
    Ok(Json(json!({
        "command": command,
        "windows_command": windows_command,
        "endpoint": endpoint,
        "token": node.token,
        "script_url": script_url,
        "windows_script_url": windows_script_url,
        "mirror_available": !mirror.is_empty(),
    })))
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct DaysQuery {
    days: i64,
}

pub async fn node_traffic(
    State(st): State<St>,
    _u: AdminUser,
    Path(id): Path<i64>,
    Query(q): Query<DaysQuery>,
) -> JsonResult {
    let node = st.hub.node(id).ok_or_else(ApiError::not_found)?;
    let days = if q.days <= 0 { 31 } else { q.days.min(800) };
    let since = traffic::day_of(now() - days * 86400);
    let rows = models::traffic_daily(&st.mon().pool, id, since).await?;
    let ((rx, tx), period_at) =
        st.hub.with(|m| m.get(&id).map(|l| (l.cycle_traffic(), l.period_at())).unwrap_or_default());
    Ok(Json(json!({
        "days": rows.iter().map(|(d, rx, tx)| json!({"day": d, "rx": rx, "tx": tx})).collect::<Vec<_>>(),
        "cycle_start": traffic::day_of(period_at),
        "period_at": period_at,
        "cycle_rx": rx,
        "cycle_tx": tx,
        "used": traffic::used(&node.traffic_limit_type, rx, tx),
        "limit": node.traffic_limit,
    })))
}

#[derive(Deserialize)]
pub struct CalibrateBody {
    rx: i64,
    tx: i64,
    /// Optional new start of the current period (unix seconds).
    #[serde(default)]
    period_at: Option<i64>,
}

/// Start a new traffic period for a node now.
pub async fn node_traffic_reset(
    State(st): State<St>,
    _u: AdminUser,
    ClientIp(ip): ClientIp,
    Path(id): Path<i64>,
) -> JsonResult {
    let node = st.hub.node(id).ok_or_else(ApiError::not_found)?;
    st.hub.reset_traffic(id, now());
    models::audit(&st.meta.pool, "traffic_reset", &node.name, &ip).await;
    ok()
}

/// Set the current period's traffic, e.g. to match the provider's control panel.
pub async fn node_traffic_calibrate(
    State(st): State<St>,
    _u: AdminUser,
    ClientIp(ip): ClientIp,
    Path(id): Path<i64>,
    Json(b): Json<CalibrateBody>,
) -> JsonResult {
    let node = st.hub.node(id).ok_or_else(ApiError::not_found)?;
    if b.rx < 0 || b.tx < 0 || b.period_at.is_some_and(|t| t <= 0 || t > now()) {
        return Err(ApiError::bad_request("invalid traffic values"));
    }
    if let Some(at) = b.period_at {
        st.hub.reset_traffic(id, at);
    }
    st.hub.calibrate_traffic(id, b.rx, b.tx);
    let msg = format!("{}: rx={} tx={}", node.name, crate::alert::fmt_bytes(b.rx), crate::alert::fmt_bytes(b.tx));
    models::audit(&st.meta.pool, "traffic_calibrated", &msg, &ip).await;
    ok()
}

// ---------------------------------------------------------------------------
// ping tasks
// ---------------------------------------------------------------------------

#[derive(Serialize)]
pub struct PingTaskView {
    id: i64,
    name: String,
    kind: String,
    target: String,
    interval_s: i64,
    all_nodes: bool,
    node_ids: Vec<i64>,
    weight: i64,
}

pub async fn ping_list(State(st): State<St>, _u: AdminUser) -> Json<Vec<PingTaskView>> {
    Json(
        st.ping_tasks
            .read()
            .iter()
            .map(|t| PingTaskView {
                id: t.id,
                name: t.name.clone(),
                kind: t.kind.clone(),
                target: t.target.clone(),
                interval_s: t.interval_s,
                all_nodes: t.all_nodes != 0,
                node_ids: t.node_ids(),
                weight: t.weight,
            })
            .collect(),
    )
}

pub(super) fn validate_ping_target(kind: &str, target: &str) -> ApiResult<PingKind> {
    let Some(parsed) = PingKind::parse(kind) else {
        return Err(ApiError::bad_request("kind must be icmp, tcp or http"));
    };
    if parsed == PingKind::Tcp && !target.contains(':') {
        return Err(ApiError::bad_request("tcp target must be host:port"));
    }
    Ok(parsed)
}

fn validate_ping(e: &mut PingTaskEdit) -> ApiResult<()> {
    e.name = e.name.trim().to_string();
    e.target = e.target.trim().to_string();
    if e.name.is_empty() || e.target.is_empty() {
        return Err(ApiError::bad_request("name and target are required"));
    }
    validate_ping_target(&e.kind, &e.target)?;
    e.interval_s = if e.interval_s <= 0 { 60 } else { e.interval_s.clamp(5, 86400) };
    Ok(())
}

pub async fn ping_create(State(st): State<St>, _u: AdminUser, Json(mut e): Json<PingTaskEdit>) -> JsonResult {
    validate_ping(&mut e)?;
    let id = models::ping_task_insert(&st.meta.pool, &e).await?;
    st.reload_ping_tasks().await?;
    Ok(Json(json!({"id": id})))
}

pub async fn ping_update(
    State(st): State<St>,
    _u: AdminUser,
    Path(id): Path<i64>,
    Json(mut e): Json<PingTaskEdit>,
) -> JsonResult {
    validate_ping(&mut e)?;
    if !models::ping_task_update(&st.meta.pool, id, &e).await? {
        return Err(ApiError::not_found());
    }
    st.reload_ping_tasks().await?;
    ok()
}

pub async fn ping_delete(State(st): State<St>, _u: AdminUser, Path(id): Path<i64>) -> JsonResult {
    if !models::ping_task_delete(&st.meta.pool, &st.mon().pool, id).await? {
        return Err(ApiError::not_found());
    }
    st.reload_ping_tasks().await?;
    ok()
}

// ---------------------------------------------------------------------------
// notification channels
// ---------------------------------------------------------------------------

#[derive(Serialize)]
pub struct ChannelView {
    id: i64,
    name: String,
    kind: String,
    config: Value,
    enabled: bool,
}

pub async fn channels_list(State(st): State<St>, _u: AdminUser) -> Json<Vec<ChannelView>> {
    Json(
        st.channels
            .read()
            .iter()
            .map(|c| ChannelView {
                id: c.id,
                name: c.name.clone(),
                kind: c.kind.clone(),
                config: serde_json::from_str(&c.config).unwrap_or(Value::Null),
                enabled: c.enabled != 0,
            })
            .collect(),
    )
}

fn validate_channel(e: &mut ChannelEdit) -> ApiResult<()> {
    e.name = e.name.trim().to_string();
    if e.name.is_empty() {
        return Err(ApiError::bad_request("name is required"));
    }
    if !notify::KINDS.contains(&e.kind.as_str()) {
        return Err(ApiError::bad_request("unknown channel kind"));
    }
    if !e.config.is_object() {
        return Err(ApiError::bad_request("config must be an object"));
    }
    Ok(())
}

pub async fn channel_create(State(st): State<St>, _u: AdminUser, Json(mut e): Json<ChannelEdit>) -> JsonResult {
    validate_channel(&mut e)?;
    let id = models::channel_insert(&st.meta.pool, &e).await?;
    st.reload_channels().await?;
    Ok(Json(json!({"id": id})))
}

pub async fn channel_update(
    State(st): State<St>,
    _u: AdminUser,
    Path(id): Path<i64>,
    Json(mut e): Json<ChannelEdit>,
) -> JsonResult {
    validate_channel(&mut e)?;
    if !models::channel_update(&st.meta.pool, id, &e).await? {
        return Err(ApiError::not_found());
    }
    st.reload_channels().await?;
    ok()
}

pub async fn channel_delete(State(st): State<St>, _u: AdminUser, Path(id): Path<i64>) -> JsonResult {
    if !models::channel_delete(&st.meta.pool, id).await? {
        return Err(ApiError::not_found());
    }
    st.reload_channels().await?;
    ok()
}

pub async fn channel_test(State(st): State<St>, _u: AdminUser, Path(id): Path<i64>) -> JsonResult {
    let ch = st.channels.read().iter().find(|c| c.id == id).cloned().ok_or_else(ApiError::not_found)?;
    let site = st.settings().site_name.clone();
    let title = format!("[{site}] 测试通知 / Test notification");
    let body = format!("这是一条来自 Vespera 的测试消息。\nThis is a test message from Vespera.\n{}", crate::db::now());
    let data = json!({"test": true});
    let n = Notification { event: "test", title: &title, body: &body, data: &data };
    notify::send(&st.http, &ch, &n).await.map_err(|e| ApiError::bad_request(format!("send failed: {e:#}")))?;
    ok()
}

// ---------------------------------------------------------------------------
// alert rules
// ---------------------------------------------------------------------------

#[derive(Serialize)]
pub struct RuleView {
    id: i64,
    name: String,
    kind: String,
    params: Value,
    all_nodes: bool,
    node_ids: Vec<i64>,
    channel_ids: Vec<i64>,
    cooldown_s: i64,
    enabled: bool,
}

pub async fn rules_list(State(st): State<St>, _u: AdminUser) -> Json<Vec<RuleView>> {
    Json(
        st.rules
            .read()
            .iter()
            .map(|r| RuleView {
                id: r.id,
                name: r.name.clone(),
                kind: r.kind.clone(),
                params: serde_json::from_str(&r.params).unwrap_or(json!({})),
                all_nodes: r.all_nodes != 0,
                node_ids: serde_json::from_str(&r.node_ids).unwrap_or_default(),
                channel_ids: serde_json::from_str(&r.channel_ids).unwrap_or_default(),
                cooldown_s: r.cooldown_s,
                enabled: r.enabled != 0,
            })
            .collect(),
    )
}

fn validate_rule(e: &mut RuleEdit) -> ApiResult<()> {
    e.name = e.name.trim().to_string();
    if e.name.is_empty() {
        return Err(ApiError::bad_request("name is required"));
    }
    if !crate::alert::KINDS.contains(&e.kind.as_str()) {
        return Err(ApiError::bad_request("unknown rule kind"));
    }
    if e.params.is_null() {
        e.params = json!({});
    }
    if !e.params.is_object() {
        return Err(ApiError::bad_request("params must be an object"));
    }
    e.cooldown_s = e.cooldown_s.clamp(0, 30 * 86400);
    if e.kind == "load" {
        let p = &mut e.params;
        let duration = p.get("duration_s").and_then(Value::as_i64).unwrap_or(300);
        p["duration_s"] = json!(duration.clamp(60, crate::alert::MAX_LOAD_WINDOW));
        let ratio = p.get("ratio").and_then(Value::as_f64).unwrap_or(0.8);
        p["ratio"] = json!(ratio.clamp(0.01, 1.0));
    }
    if e.kind == "ping" {
        let p = &mut e.params;
        if p.get("task_id").and_then(Value::as_i64).unwrap_or(0) <= 0 {
            return Err(ApiError::bad_request("pick a ping task"));
        }
        let loss = p.get("metric").and_then(Value::as_str) == Some("loss");
        p["metric"] = json!(if loss { "loss" } else { "latency" });
        let threshold = p.get("threshold").and_then(Value::as_f64).unwrap_or(if loss { 20.0 } else { 200.0 });
        p["threshold"] = json!(if loss { threshold.clamp(0.0, 100.0) } else { threshold.max(0.0) });
        let duration = p.get("duration_s").and_then(Value::as_i64).unwrap_or(300);
        p["duration_s"] = json!(duration.clamp(60, crate::hub::PING_RING_SECS));
    }
    Ok(())
}

pub async fn rule_create(State(st): State<St>, _u: AdminUser, Json(mut e): Json<RuleEdit>) -> JsonResult {
    validate_rule(&mut e)?;
    let id = models::rule_insert(&st.meta.pool, &e).await?;
    st.reload_rules().await?;
    Ok(Json(json!({"id": id})))
}

pub async fn rule_update(
    State(st): State<St>,
    _u: AdminUser,
    Path(id): Path<i64>,
    Json(mut e): Json<RuleEdit>,
) -> JsonResult {
    validate_rule(&mut e)?;
    if !models::rule_update(&st.meta.pool, id, &e).await? {
        return Err(ApiError::not_found());
    }
    st.reload_rules().await?;
    ok()
}

pub async fn rule_delete(State(st): State<St>, _u: AdminUser, Path(id): Path<i64>) -> JsonResult {
    if !models::rule_delete(&st.meta.pool, id).await? {
        return Err(ApiError::not_found());
    }
    st.reload_rules().await?;
    ok()
}

// ---------------------------------------------------------------------------
// ssh
// ---------------------------------------------------------------------------

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct SshQuery {
    node_id: Option<i64>,
    before: Option<i64>,
    limit: Option<i64>,
    hours: Option<i64>,
}

pub async fn ssh_events(State(st): State<St>, _u: AdminUser, Query(q): Query<SshQuery>) -> JsonResult {
    let limit = q.limit.unwrap_or(100).clamp(1, 500);
    let rows = models::ssh_events_list(&st.mon().pool, q.node_id, q.before, limit).await?;
    let names: HashMap<i64, String> = st.hub.with(|m| m.iter().map(|(id, l)| (*id, l.node.name.clone())).collect());
    let items: Vec<Value> = rows
        .iter()
        .map(|r| {
            let mut v = serde_json::to_value(r).unwrap_or(Value::Null);
            v["node_name"] = json!(names.get(&r.node_id).cloned().unwrap_or_default());
            v["country"] = json!(st.geoip.country(&r.ip));
            v
        })
        .collect();
    Ok(Json(json!({ "items": items, "has_more": rows.len() as i64 == limit })))
}

pub async fn ssh_fails(State(st): State<St>, _u: AdminUser, Query(q): Query<SshQuery>) -> JsonResult {
    let hours = q.hours.unwrap_or(24).clamp(1, 24 * 90);
    let since = now() - hours * 3600;
    let bucket: i64 = if hours <= 48 { 3600 } else { 86400 };
    let rows = models::ssh_fail_since(&st.mon().pool, q.node_id, since).await?;
    let mut buckets: std::collections::BTreeMap<i64, i64> = std::collections::BTreeMap::new();
    let start = since / bucket * bucket;
    let mut t = start;
    while t <= now() {
        buckets.insert(t, 0);
        t += bucket;
    }
    let mut ips: HashMap<String, i64> = HashMap::new();
    let mut per_node: HashMap<i64, i64> = HashMap::new();
    let mut total = 0;
    for r in rows {
        *buckets.entry(r.window_start / bucket * bucket).or_default() += r.count;
        *per_node.entry(r.node_id).or_default() += r.count;
        total += r.count;
        let top: Vec<(String, u32)> = serde_json::from_str(&r.top_ips).unwrap_or_default();
        for (ip, n) in top {
            *ips.entry(ip).or_default() += n as i64;
        }
    }
    let mut top: Vec<(String, i64)> = ips.into_iter().collect();
    top.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    top.truncate(20);
    let names: HashMap<i64, String> = st.hub.with(|m| m.iter().map(|(id, l)| (*id, l.node.name.clone())).collect());
    Ok(Json(json!({
        "bucket": bucket,
        "total": total,
        "series": buckets.into_iter().map(|(ts, count)| json!({"ts": ts, "count": count})).collect::<Vec<_>>(),
        "top_ips": top
            .into_iter()
            .map(|(ip, count)| json!({"ip": ip, "count": count, "country": st.geoip.country(&ip)}))
            .collect::<Vec<_>>(),
        "by_node": per_node.into_iter().map(|(id, count)| json!({"node_id": id, "node_name": names.get(&id), "count": count})).collect::<Vec<_>>(),
    })))
}

// ---------------------------------------------------------------------------
// settings, sessions, system
// ---------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct AccentReq {
    /// `#rrggbb`, or empty for the theme's own accent.
    color: String,
}

/// Set the site's accent for both color modes: the droplet menu of the admin UI.
pub async fn accent_put(
    State(st): State<St>,
    _u: AdminUser,
    ClientIp(ip): ClientIp,
    Json(req): Json<AccentReq>,
) -> JsonResult {
    let color = req.color.trim().to_lowercase();
    if !color.is_empty() && !super::valid_hex_color(&color) {
        return Err(ApiError::bad_request("colors must look like #rrggbb"));
    }
    let mut s = (*st.settings()).clone();
    s.accent_light = color.clone();
    s.accent_dark = color;
    st.save_settings(s).await?;
    crate::static_files::invalidate_index();
    models::audit(&st.meta.pool, "settings_changed", "accent", &ip).await;
    ok()
}

pub async fn settings_get(State(st): State<St>, _u: AdminUser) -> Json<Settings> {
    Json(st.settings().masked())
}

pub async fn settings_put(
    State(st): State<St>,
    u: AdminUser,
    ClientIp(ip): ClientIp,
    Json(mut s): Json<Settings>,
) -> JsonResult {
    let old = st.settings();
    s.unmask(&old);
    normalize_settings(&mut s)?;
    // The active theme is managed through the theme endpoints.
    s.active_theme = old.active_theme.clone();
    s.admin_path = s.admin_path.trim().trim_matches('/').to_lowercase();
    if s.admin_path.is_empty() || st.admin_path_override.is_some() {
        s.admin_path = old.admin_path.clone();
    }
    if s.admin_path != old.admin_path {
        if !super::status::valid_admin_path(&s.admin_path) {
            return Err(ApiError::bad_request(
                "admin path must be 1-48 lowercase letters, digits, dashes or underscores and not one the panel uses",
            ));
        }
        if st.status_pages.read().iter().any(|p| p.slug == s.admin_path) {
            return Err(ApiError::bad_request("a status page already uses this path"));
        }
    }
    // Showing visitors their network needs the ASN database.
    let geoip_changed = crate::geoip::Config::from_settings(&old) != crate::geoip::Config::from_settings(&s)
        || old.visitor_info != s.visitor_info;
    let channel_changed = old.agent_channel != s.agent_channel;
    let update_check_changed = old.update_check != s.update_check;
    let (session_ttl, session_max) = (s.session_ttl_secs(), s.session_max);
    st.save_settings(s).await?;
    if session_ttl < old.session_ttl_secs() {
        models::sessions_cap_ttl(&st.meta.pool, session_ttl).await?;
    }
    if session_max != old.session_max {
        models::sessions_trim(&st.meta.pool, u.id, &u.token_hash, session_max).await?;
    }
    if geoip_changed {
        let st = st.clone();
        tokio::spawn(async move {
            if let Err(e) = crate::geoip::sync(&st, false).await {
                tracing::warn!("GeoIP: {e:#}");
            }
        });
    }
    if update_check_changed {
        let st = st.clone();
        tokio::spawn(async move { crate::agent_release::check_panel(&st).await });
    }
    if channel_changed {
        let st = st.clone();
        tokio::spawn(async move {
            let _ = crate::agent_release::check(&st).await;
        });
    }
    crate::static_files::invalidate_index();
    models::audit(&st.meta.pool, "settings_changed", "", &ip).await;
    ok()
}

fn normalize_settings(s: &mut Settings) -> ApiResult<()> {
    s.site_name = s.site_name.trim().to_string();
    if s.site_name.is_empty() {
        s.site_name = "Vespera".into();
    }
    s.panel_url = s.panel_url.trim().trim_end_matches('/').to_string();
    if !s.panel_url.is_empty() && !s.panel_url.starts_with("http://") && !s.panel_url.starts_with("https://") {
        return Err(ApiError::bad_request("panel URL must start with http:// or https://"));
    }
    s.install_mirror = s.install_mirror.trim().to_string();
    if !s.install_mirror.is_empty() && !s.install_mirror.ends_with('/') {
        s.install_mirror.push('/');
    }
    s.plugin_market_url = s.plugin_market_url.trim().to_string();
    if s.plugin_market_url == crate::plugin::market::DEFAULT_URL {
        s.plugin_market_url.clear();
    }
    if !s.plugin_market_url.is_empty()
        && !s.plugin_market_url.starts_with("https://")
        && !s.plugin_market_url.starts_with("http://")
    {
        return Err(ApiError::bad_request("the plugin market address must start with http:// or https://"));
    }
    s.split_accent();
    for c in [&mut s.accent_light, &mut s.accent_dark, &mut s.bg_color_light, &mut s.bg_color_dark] {
        *c = c.trim().to_lowercase();
        if !c.is_empty() && !super::valid_hex_color(c) {
            return Err(ApiError::bad_request("colors must look like #rrggbb"));
        }
    }
    // Text keeps its own colors, so a background has to stay on its side of the scale.
    if !s.bg_color_light.is_empty() && super::luminance(&s.bg_color_light) < 0.6 {
        return Err(ApiError::bad_request("the light mode background is too dark for dark text"));
    }
    if !s.bg_color_dark.is_empty() && super::luminance(&s.bg_color_dark) > 0.12 {
        return Err(ApiError::bad_request("the dark mode background is too light for light text"));
    }
    if !["light", "dark"].contains(&s.color_mode.as_str()) {
        s.color_mode = "auto".into();
    }
    for (url, name) in [(&mut s.bg_light, "light"), (&mut s.bg_dark, "dark")] {
        *url = url.trim().to_string();
        if !url.is_empty() && !super::valid_css_url(url) {
            return Err(ApiError::bad_request(format!(
                "{name} background must be an http(s):// or /path URL without quotes, spaces or brackets"
            )));
        }
    }
    s.bg_blur = s.bg_blur.min(40);
    s.bg_overlay = s.bg_overlay.min(90);
    s.font_family = s.font_family.trim().to_string();
    if !super::valid_font_family(&s.font_family) {
        return Err(ApiError::bad_request(
            "font family may only contain letters, digits, spaces, commas, quotes, - and _",
        ));
    }
    if !["none", "small", "large"].contains(&s.radius.as_str()) {
        s.radius = "default".into();
    }
    if s.default_view != "table" {
        s.default_view = "cards".into();
    }
    if s.agent_channel != "stable" {
        s.agent_channel = "beta".into();
    }
    if !["dbip", "maxmind", "ipapi", "geojs", "ipinfo"].contains(&s.geoip_provider.as_str()) {
        s.geoip_provider = "dbip".into();
    }
    let known = crate::state::HOME_CARDS;
    s.home_cards.retain(|c| known.contains(&c.as_str()));
    s.home_cards.dedup();
    let mut seen = std::collections::HashSet::new();
    s.card_metrics.retain(|c| crate::state::CARD_METRICS.contains(&c.as_str()) && seen.insert(c.clone()));
    if !["mem", "disk", "net", "load"].contains(&s.card_spark.as_str()) {
        s.card_spark = "cpu".into();
    }
    if !["first", "keep"].contains(&s.offline_position.as_str()) {
        s.offline_position = "last".into();
    }
    s.retention = std::mem::take(&mut s.retention).normalized();
    s.session_ttl_hours = match s.session_ttl_hours {
        h if h <= 0 => crate::state::DEFAULT_SESSION_TTL_HOURS,
        h => h.min(365 * 24),
    };
    s.session_max = s.session_max.clamp(0, 100);
    s.private_site |= s.strict_private;
    if !crate::state::CARD_CHARTS.contains(&s.card_chart.as_str()) {
        s.card_chart = "ping".into();
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// monitoring store & first-run setup
// ---------------------------------------------------------------------------

pub(crate) fn kind_name(k: Kind) -> &'static str {
    match k {
        Kind::Sqlite => "sqlite",
        Kind::Postgres => "postgres",
    }
}

fn storage_view(st: &St) -> Value {
    json!({
        "storage": st.storage.read().redacted(),
        "locked": st.storage_locked,
        "kind": kind_name(st.mon().kind),
        "job": st.storage_job.status(),
    })
}

/// Connection problems are the user's to fix: show them the reason.
fn storage_error(e: anyhow::Error) -> ApiError {
    if let Some(n) = e.downcast_ref::<crate::storage_job::NotEmpty>() {
        return ApiError::new(axum::http::StatusCode::CONFLICT, n.to_string());
    }
    ApiError::bad_request(format!("{e:#}"))
}

pub async fn storage_get(State(st): State<St>, _u: AdminUser) -> Json<Value> {
    let mut v = storage_view(&st);
    v["history"] = json!(crate::storage_job::history(&st).await);
    Json(v)
}

/// Sizes and row counts of both stores (counting can take a moment on big tables).
pub async fn storage_stats(State(st): State<St>, _u: AdminUser) -> JsonResult {
    let mon = st.mon();
    let mut tables = Vec::new();
    for t in crate::db::transfer::MON_TABLES {
        tables.push(json!({"name": t.name, "rows": crate::db::transfer::count(&mon, t.name).await?}));
    }
    Ok(Json(json!({
        "meta_path": st.data_dir.join("vespera.db").display().to_string(),
        "meta_size": st.meta.size().await,
        "mon_kind": kind_name(mon.kind),
        "mon_size": if st.mon_is_meta() { 0 } else { mon.size().await },
        "mon_is_meta": st.mon_is_meta(),
        "tables": tables,
    })))
}

pub async fn storage_status(State(st): State<St>, _u: AdminUser) -> Json<crate::storage_job::JobStatus> {
    Json(st.storage_job.status())
}

#[derive(Deserialize)]
pub struct StorageTestReq {
    storage: StorageCfg,
}

/// Always 200: `{ok: true, kind}` or `{ok: false, code, error}`.
pub async fn storage_test(State(st): State<St>, _u: AdminUser, Json(req): Json<StorageTestReq>) -> JsonResult {
    Ok(Json(match crate::storage_job::test(&req.storage, &st).await {
        Ok(kind) => json!({"ok": true, "kind": kind}),
        Err(e) => json!({"ok": false, "code": crate::storage_job::classify(&e), "error": format!("{e:#}")}),
    }))
}

#[derive(Deserialize)]
pub struct CreateDbReq {
    url: String,
}

pub async fn storage_create_pg(
    State(st): State<St>,
    _u: AdminUser,
    ClientIp(ip): ClientIp,
    Json(req): Json<CreateDbReq>,
) -> JsonResult {
    let created = crate::storage_job::create_pg_database(&req.url).await.map_err(storage_error)?;
    if created {
        models::audit(&st.meta.pool, "pg_database_created", &storage::redact_url(&req.url), &ip).await;
    }
    Ok(Json(json!({"ok": true, "created": created})))
}

#[derive(Deserialize)]
pub struct StorageSwitchReq {
    storage: StorageCfg,
    mode: crate::storage_job::Mode,
    #[serde(default)]
    wipe: bool,
}

pub async fn storage_switch(
    State(st): State<St>,
    _u: AdminUser,
    ClientIp(ip): ClientIp,
    Json(req): Json<StorageSwitchReq>,
) -> JsonResult {
    crate::storage_job::start(&st, req.storage, req.mode, req.wipe).await.map_err(storage_error)?;
    models::audit(&st.meta.pool, "storage_change_started", "", &ip).await;
    Ok(Json(storage_view(&st)))
}

pub async fn setup_get(State(st): State<St>, _u: AdminUser) -> JsonResult {
    let s = st.settings();
    let mut v = storage_view(&st);
    v["done"] = json!(storage::setup_done(&st.meta).await?);
    v["retention"] = json!(s.retention);
    v["site_name"] = json!(s.site_name);
    v["panel_url"] = json!(s.panel_url);
    v["private_site"] = json!(s.private_site);
    Ok(Json(v))
}

#[derive(Deserialize)]
pub struct SetupReq {
    /// Omitted to keep the current monitoring store.
    storage: Option<StorageCfg>,
    retention: Retention,
    site_name: String,
    panel_url: String,
    private_site: bool,
    /// Replaces the generated admin password when set.
    new_password: Option<String>,
}

pub async fn setup_post(
    State(st): State<St>,
    user: AdminUser,
    ClientIp(ip): ClientIp,
    Json(req): Json<SetupReq>,
) -> JsonResult {
    if let Some(p) = req.new_password.as_deref().filter(|p| !p.is_empty()) {
        auth::validate_password(p)?;
    }
    let mut s = (*st.settings()).clone();
    s.site_name = req.site_name;
    s.panel_url = req.panel_url;
    s.private_site = req.private_site;
    s.retention = req.retention;
    normalize_settings(&mut s)?;

    // The store first: it is the step most likely to fail.
    if let Some(target) = req.storage.filter(|t| !st.storage_locked && *t != *st.storage.read()) {
        crate::storage_job::run(&st, target, crate::storage_job::Mode::Fresh, false).await.map_err(storage_error)?;
    }
    if let Some(p) = req.new_password.as_deref().filter(|p| !p.is_empty()) {
        models::user_set_password(&st.meta.pool, user.id, &auth::hash_password_async(p).await?).await?;
        models::sessions_delete_user(&st.meta.pool, user.id, Some(&user.token_hash)).await?;
        models::audit(&st.meta.pool, "password_changed", &format!("user={}", user.username), &ip).await;
    }
    st.save_settings(s).await?;
    crate::static_files::invalidate_index();
    storage::mark_setup_done(&st.meta).await?;
    models::audit(&st.meta.pool, "setup_completed", "", &ip).await;
    ok()
}

#[derive(Serialize)]
pub struct SessionView {
    id: String,
    ip: String,
    user_agent: String,
    created_at: i64,
    last_seen: i64,
    expires_at: i64,
    current: bool,
}

pub async fn sessions_list(State(st): State<St>, u: AdminUser) -> ApiResult<Json<Vec<SessionView>>> {
    let rows = models::sessions_list(&st.meta.pool, u.id).await?;
    Ok(Json(
        rows.into_iter()
            .map(|s| SessionView {
                current: s.token_hash == u.token_hash,
                id: s.token_hash,
                ip: s.ip,
                user_agent: s.user_agent,
                created_at: s.created_at,
                last_seen: s.last_seen,
                expires_at: s.expires_at,
            })
            .collect(),
    ))
}

pub async fn session_delete(
    State(st): State<St>,
    u: AdminUser,
    ClientIp(ip): ClientIp,
    Path(id): Path<String>,
) -> JsonResult {
    let rows = models::sessions_list(&st.meta.pool, u.id).await?;
    let Some(session) = rows.iter().find(|s| s.token_hash == id) else {
        return Err(ApiError::not_found());
    };
    models::session_delete(&st.meta.pool, &id).await?;
    let detail = format!("user={} ip={}", u.username, session.ip);
    models::audit(&st.meta.pool, "session_revoked", &detail, &ip).await;
    ok()
}

/// Signs out every session of the caller but the one making the request.
pub async fn sessions_delete_others(State(st): State<St>, u: AdminUser, ClientIp(ip): ClientIp) -> JsonResult {
    models::sessions_delete_user(&st.meta.pool, u.id, Some(&u.token_hash)).await?;
    models::audit(&st.meta.pool, "sessions_revoked", &format!("user={}", u.username), &ip).await;
    ok()
}

pub async fn system(State(st): State<St>, _u: AdminUser) -> JsonResult {
    let (nodes, online) = st.hub.with(|m| (m.len(), m.values().filter(|l| l.online).count()));
    let panel = st.release.panel();
    let has_update = panel.has_update();
    Ok(Json(json!({
        "version": consts::VERSION,
        "git_sha": consts::GIT_SHA,
        "build_time": consts::BUILD_TIME,
        "db_kind": kind_name(st.mon().kind),
        "db_size": st.mon().size().await + if st.mon_is_meta() { 0 } else { st.meta.size().await },
        "meta_size": st.meta.size().await,
        "storage_locked": st.storage_locked,
        "nodes": nodes,
        "online": online,
        "uptime_s": now() - st.started_at,
        "agent_repo": consts::AGENT_REPO,
        "server_repo": consts::SERVER_REPO,
        "admin_path": format!("/{}", st.admin_path()),
        "admin_path_locked": st.admin_path_override.is_some(),
        "update": {
            "latest": panel.latest, "url": panel.url, "has_update": has_update,
            "checked_at": panel.checked_at, "error": panel.error,
        },
    })))
}

// ---------------------------------------------------------------------------
// share links
// ---------------------------------------------------------------------------

fn share_json(s: Option<crate::share::Share>) -> Value {
    match s {
        Some(s) => json!({"path": format!("/?share={}", s.token), "expires_at": s.expires_at}),
        None => json!({"path": null, "expires_at": null}),
    }
}

pub async fn share_get(_u: AdminUser) -> JsonResult {
    Ok(Json(share_json(crate::share::current())))
}

#[derive(Deserialize)]
pub struct ShareReq {
    hours: i64,
}

pub async fn share_create(
    State(st): State<St>,
    _u: AdminUser,
    ClientIp(ip): ClientIp,
    Json(req): Json<ShareReq>,
) -> JsonResult {
    if st.settings().strict_private {
        return Err(ApiError::bad_request("share links are off while the panel is fully private"));
    }
    let s = crate::share::create(&st.meta.pool, req.hours).await?;
    models::audit(&st.meta.pool, "share_created", &format!("expires {}", s.expires_at), &ip).await;
    Ok(Json(share_json(Some(s))))
}

pub async fn share_revoke(State(st): State<St>, _u: AdminUser, ClientIp(ip): ClientIp) -> JsonResult {
    crate::share::revoke(&st.meta.pool).await?;
    models::audit(&st.meta.pool, "share_revoked", "", &ip).await;
    ok()
}

pub async fn vacuum(State(st): State<St>, _u: AdminUser) -> JsonResult {
    st.meta.vacuum().await?;
    if !st.mon_is_meta() {
        st.mon().vacuum().await?;
    }
    ok()
}

pub async fn audit(State(st): State<St>, _u: AdminUser) -> ApiResult<Json<Vec<models::AuditRow>>> {
    Ok(Json(models::audit_list(&st.meta.pool, 200).await?))
}

// ---------------------------------------------------------------------------
// agent releases & upgrades
// ---------------------------------------------------------------------------

pub async fn agent_release(State(st): State<St>, _u: AdminUser) -> JsonResult {
    let s = st.release.state();
    let settings = st.settings();
    let outdated = s
        .latest
        .as_ref()
        .map(|r| {
            st.hub.with(|m| {
                m.values().filter(|l| crate::agent_release::is_newer(&r.version, &l.node.agent_version)).count()
            })
        })
        .unwrap_or(0);
    Ok(Json(json!({
        "latest": s.latest,
        "channel": settings.agent_channel,
        "auto_update": settings.agent_auto_update,
        "checked_at": s.checked_at,
        "error": s.error,
        "outdated": outdated,
        "repo": consts::AGENT_REPO,
    })))
}

pub async fn agent_release_check(State(st): State<St>, _u: AdminUser) -> JsonResult {
    crate::agent_release::check(&st).await.map_err(|e| ApiError::bad_request(format!("{e:#}")))?;
    agent_release(State(st), _u).await
}

pub async fn node_upgrade(
    State(st): State<St>,
    _u: AdminUser,
    ClientIp(ip): ClientIp,
    Path(id): Path<i64>,
) -> JsonResult {
    crate::agent_release::order(&st, id, false).map_err(ApiError::bad_request)?;
    let name = st.hub.node(id).map(|n| n.name).unwrap_or_default();
    models::audit(&st.meta.pool, "agent_upgrade", &name, &ip).await;
    ok()
}

pub async fn nodes_upgrade_all(State(st): State<St>, _u: AdminUser, ClientIp(ip): ClientIp) -> JsonResult {
    let ids: Vec<i64> = st.hub.with(|m| m.keys().copied().collect());
    let sent = ids.into_iter().filter(|id| crate::agent_release::order(&st, *id, false).is_ok()).count();
    models::audit(&st.meta.pool, "agent_upgrade", &format!("all ({sent} nodes)"), &ip).await;
    Ok(Json(json!({"sent": sent})))
}

// ---------------------------------------------------------------------------
// GeoIP
// ---------------------------------------------------------------------------

pub async fn geoip_status(State(st): State<St>, _u: AdminUser) -> Json<crate::geoip::GeoStatus> {
    Json(st.geoip.status())
}

#[derive(Deserialize)]
pub struct GeoTestReq {
    ip: String,
    /// Test this source instead of the saved one.
    #[serde(default)]
    provider: Option<String>,
    #[serde(default)]
    ipapi_key: Option<String>,
}

pub async fn geoip_test(
    State(st): State<St>,
    _u: AdminUser,
    Json(req): Json<GeoTestReq>,
) -> Json<crate::geoip::TestResult> {
    let mut cfg = crate::geoip::Config::from_settings(&st.settings());
    if let Some(p) = req.provider {
        cfg.provider = p;
    }
    let mask = crate::geoip::SECRET_MASK;
    if let Some(k) = req.ipapi_key.filter(|k| k != mask) {
        cfg.ipapi_key = k.trim().to_string();
    }
    Json(crate::geoip::test(&st, &req.ip, &cfg).await)
}

pub async fn geoip_clear_cache(State(st): State<St>, _u: AdminUser) -> ApiResult<Json<crate::geoip::GeoStatus>> {
    crate::geoip::clear_cache(&st).await?;
    crate::geoip::refresh_regions(&st);
    Ok(Json(st.geoip.status()))
}

pub async fn geoip_update(State(st): State<St>, _u: AdminUser) -> ApiResult<Json<crate::geoip::GeoStatus>> {
    if !st.settings().geoip_enabled {
        return Err(ApiError::bad_request("GeoIP is disabled in settings"));
    }
    crate::geoip::sync(&st, true).await.map_err(|e| ApiError::bad_request(format!("{e:#}")))?;
    Ok(Json(st.geoip.status()))
}

// ---------------------------------------------------------------------------
// themes & branding
// ---------------------------------------------------------------------------

pub async fn themes_list(State(st): State<St>, _u: AdminUser) -> JsonResult {
    let active = st.settings().active_theme.clone();
    let skins = crate::themes::SKINS.iter().filter_map(|(short, _)| crate::themes::skin_manifest(short));
    let themes: Vec<Value> = skins
        .map(|m| (m, true))
        .chain(st.themes.list().into_iter().map(|m| (m, false)))
        .map(|(m, builtin)| {
            let mut v = serde_json::to_value(&m).unwrap_or(Value::Null);
            v["active"] = json!(m.short == active);
            v["builtin"] = json!(builtin);
            v
        })
        .collect();
    Ok(Json(json!({ "active": active, "themes": themes })))
}

async fn set_active_theme(st: &St, short: &str) -> ApiResult<()> {
    st.themes.activate(short).map_err(|e| ApiError::bad_request(format!("{e:#}")))?;
    let mut s = (*st.settings()).clone();
    s.active_theme = short.to_string();
    st.save_settings(s).await?;
    crate::static_files::invalidate_index();
    Ok(())
}

pub async fn theme_upload(State(st): State<St>, _u: AdminUser, ClientIp(ip): ClientIp, body: Bytes) -> JsonResult {
    let manifest = st.themes.install(&body).map_err(|e| ApiError::bad_request(format!("{e:#}")))?;
    if st.settings().active_theme == manifest.short {
        // Reload the updated files.
        set_active_theme(&st, &manifest.short).await?;
    }
    models::audit(&st.meta.pool, "theme_installed", &format!("{} {}", manifest.short, manifest.version), &ip).await;
    Ok(Json(serde_json::to_value(&manifest).unwrap_or(Value::Null)))
}

pub async fn theme_activate(
    State(st): State<St>,
    _u: AdminUser,
    ClientIp(ip): ClientIp,
    Path(short): Path<String>,
) -> JsonResult {
    set_active_theme(&st, &short).await?;
    models::audit(&st.meta.pool, "theme_activated", &short, &ip).await;
    ok()
}

pub async fn theme_delete(
    State(st): State<St>,
    _u: AdminUser,
    ClientIp(ip): ClientIp,
    Path(short): Path<String>,
) -> JsonResult {
    if crate::themes::is_skin(&short) {
        return Err(ApiError::bad_request("built-in themes cannot be deleted"));
    }
    if st.settings().active_theme == short {
        set_active_theme(&st, crate::themes::DEFAULT).await?;
    }
    st.themes.delete(&short).map_err(|e| ApiError::bad_request(format!("{e:#}")))?;
    models::audit(&st.meta.pool, "theme_deleted", &short, &ip).await;
    ok()
}

pub async fn theme_config_get(State(st): State<St>, _u: AdminUser, Path(short): Path<String>) -> JsonResult {
    let manifest = st.themes.installed(&short).ok_or_else(ApiError::not_found)?;
    let stored = crate::themes::load_config(&st, &short).await;
    Ok(Json(json!({
        "configuration": manifest.configuration,
        "values": crate::themes::merged_config(&manifest, &stored),
    })))
}

pub async fn theme_config_put(
    State(st): State<St>,
    _u: AdminUser,
    Path(short): Path<String>,
    Json(values): Json<Value>,
) -> JsonResult {
    st.themes.installed(&short).ok_or_else(ApiError::not_found)?;
    crate::themes::save_config(&st, &short, &values).await.map_err(|e| ApiError::bad_request(format!("{e:#}")))?;
    ok()
}

pub async fn theme_preview(
    State(st): State<St>,
    _u: AdminUser,
    Path(short): Path<String>,
) -> ApiResult<axum::response::Response> {
    use axum::response::IntoResponse;
    let manifest = st.themes.installed(&short).ok_or_else(ApiError::not_found)?;
    let rel = manifest.preview.filter(|p| !p.contains("..")).ok_or_else(ApiError::not_found)?;
    let path = st.data_dir.join("themes").join(&short).join(rel.trim_start_matches('/'));
    let data = std::fs::read(&path).map_err(|_| ApiError::not_found())?;
    let mime = mime_guess::from_path(&path).first_or_octet_stream().to_string();
    Ok(([(header::CONTENT_TYPE, mime)], data).into_response())
}

pub async fn logo_upload(State(st): State<St>, _u: AdminUser, headers: HeaderMap, body: Bytes) -> JsonResult {
    let ct = headers.get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).unwrap_or("");
    crate::static_files::save_logo(&st, ct, &body).map_err(|e| ApiError::bad_request(format!("{e:#}")))?;
    st.hub.bump_meta();
    Ok(Json(json!({ "logo_version": crate::static_files::logo_version(&st) })))
}

pub async fn logo_delete(State(st): State<St>, _u: AdminUser) -> JsonResult {
    crate::static_files::delete_logo(&st);
    ok()
}

#[cfg(test)]
mod tests {
    use super::{ps_quote, shell_quote, windows_nic_pattern};

    #[test]
    fn quoting() {
        assert_eq!(shell_quote("https://a.b:1/x"), "https://a.b:1/x");
        assert_eq!(shell_quote("a b"), "'a b'");
        assert_eq!(shell_quote("it's"), "'it'\\''s'");
        assert_eq!(ps_quote("https://a.b/x"), "'https://a.b/x'");
        assert_eq!(ps_quote("it's $x"), "'it''s $x'");
        assert_eq!(windows_nic_pattern(" Ethernet 2 "), "Ethernet?2");
        assert_eq!(windows_nic_pattern("vEthernet*,\"Wi-Fi\""), "vEthernet*,Wi-Fi");
    }
}
