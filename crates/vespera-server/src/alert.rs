//! Alert engine. Event-driven for connect/disconnect and SSH, timer-driven for
//! load, expiry and traffic rules (evaluated against in-memory hub state).

use std::collections::{HashMap, HashSet, VecDeque};
use std::time::Duration;

use chrono::{Datelike, Local, NaiveDate, TimeZone, Timelike};
use futures_util::future::{join, join_all};
use serde_json::{Value, json};
use tokio::sync::mpsc;
use vespera_proto::{PingKind, SshEvent, SshFailSummary};

use crate::db::models::{self, RuleRow};
use crate::db::now;
use crate::hub::traffic;
use crate::notify::{self, Notification};
use crate::state::St;

pub enum AlertEvent {
    Online(i64),
    Offline(i64),
    SshLogin(i64, SshEvent),
    SshFail(i64, SshFailSummary),
    AdminLogin { username: String, ip: String, ok: bool, user_agent: String },
}

pub const KINDS: &[&str] =
    &["offline", "load", "ping", "expiry", "traffic", "ssh_login", "ssh_bruteforce", "admin_login", "traffic_report"];

/// Kinds whose notifications are about one node, and so can be muted with it.
pub const NODE_KINDS: &[&str] = &["offline", "load", "ping", "expiry", "traffic", "ssh_login", "ssh_bruteforce"];

pub fn channel() -> (mpsc::Sender<AlertEvent>, mpsc::Receiver<AlertEvent>) {
    mpsc::channel(1024)
}

struct Rule<'a> {
    row: &'a RuleRow,
    params: Value,
    node_ids: Vec<i64>,
}

impl<'a> Rule<'a> {
    fn parse(row: &'a RuleRow) -> Self {
        Self {
            params: serde_json::from_str(&row.params).unwrap_or(Value::Null),
            node_ids: serde_json::from_str(&row.node_ids).unwrap_or_default(),
            row,
        }
    }
    fn applies(&self, node_id: i64) -> bool {
        self.row.enabled != 0 && models::node_selected(self.row.all_nodes != 0, &self.node_ids, node_id)
    }
    fn f64(&self, key: &str, default: f64) -> f64 {
        self.params.get(key).and_then(Value::as_f64).unwrap_or(default)
    }
    fn i64(&self, key: &str, default: i64) -> i64 {
        self.params.get(key).and_then(Value::as_i64).unwrap_or(default)
    }
    fn bool(&self, key: &str, default: bool) -> bool {
        self.params.get(key).and_then(Value::as_bool).unwrap_or(default)
    }
    /// The custom body for a template kind: recovery messages of load rules have their own.
    fn template(&self, tpl_kind: &str) -> Option<&str> {
        let key = if matches!(tpl_kind, "load_recover" | "ping_recover") { "recover_template" } else { "template" };
        self.params.get(key).and_then(Value::as_str).filter(|s| !s.trim().is_empty())
    }
}

#[derive(Default)]
struct RuleState {
    active: bool,
    last_fired: i64,
    marker: i64,
}

impl RuleState {
    /// Advance a threshold rule. `Some(true)` means alert, `Some(false)` recovered.
    fn step(&mut self, over: bool, cooldown: i64, t: i64) -> Option<bool> {
        if !over {
            return std::mem::take(&mut self.active).then_some(false);
        }
        if self.active || t - self.last_fired < cooldown {
            return None;
        }
        self.active = true;
        self.last_fired = t;
        Some(true)
    }
}

/// Reconnects shorter than this do not count as an outage.
const OUTAGE_GRACE: i64 = 60;
/// Probes a ping rule needs in its window before it judges a node.
const PING_MIN_SAMPLES: usize = 3;

#[derive(Debug, PartialEq)]
struct PingStats {
    /// Average of the probes that got an answer.
    avg_ms: Option<f64>,
    /// Lost probes in percent.
    loss: f64,
}

/// Latency and loss of the probes since `from`; `None` with too few of them.
fn ping_stats(ring: &VecDeque<(i64, Option<u32>)>, from: i64) -> Option<PingStats> {
    let rtts: Vec<Option<u32>> = ring.iter().filter(|(ts, _)| *ts >= from).map(|(_, r)| *r).collect();
    if rtts.len() < PING_MIN_SAMPLES {
        return None;
    }
    let ok: Vec<u32> = rtts.iter().flatten().copied().collect();
    let avg_ms = (!ok.is_empty()).then(|| ok.iter().map(|r| *r as f64).sum::<f64>() / ok.len() as f64 / 1000.0);
    Some(PingStats { avg_ms, loss: 100.0 * (1.0 - ok.len() as f64 / rtts.len() as f64) })
}

/// (window start, failure count, top source IPs)
type FailWindow = (i64, u32, Vec<(String, u32)>);

struct Engine {
    st: St,
    state: HashMap<(i64, i64), RuleState>,
    offline_since: HashMap<i64, i64>,
    offline_notified: HashSet<(i64, i64)>,
    fails: HashMap<i64, VecDeque<FailWindow>>,
    /// Failed admin logins per source IP (timestamps).
    login_fails: HashMap<String, VecDeque<i64>>,
    /// `report_marker:{rule}:{kind}` -> first day of the last reported period.
    report_markers: Option<HashMap<String, String>>,
    started: i64,
    primed: bool,
    /// Nodes with an outage on record that has not ended, and whether it is planned.
    outages: HashMap<i64, bool>,
}

pub fn spawn(st: St, mut rx: mpsc::Receiver<AlertEvent>) {
    tokio::spawn(async move {
        let outages = models::outages_running(&st.meta.pool).await.unwrap_or_default();
        let mut e = Engine {
            st,
            state: HashMap::new(),
            offline_since: HashMap::new(),
            offline_notified: HashSet::new(),
            fails: HashMap::new(),
            login_fails: HashMap::new(),
            report_markers: None,
            started: now(),
            primed: false,
            outages: outages.into_iter().collect(),
        };
        let mut fast = tokio::time::interval(Duration::from_secs(10));
        let mut slow = tokio::time::interval(Duration::from_secs(300));
        let mut minute = tokio::time::interval(Duration::from_secs(60));
        loop {
            tokio::select! {
                ev = rx.recv() => {
                    let Some(ev) = ev else { return };
                    // Online GeoIP services answer asynchronously; give them a moment.
                    let ip = match &ev {
                        AlertEvent::SshLogin(_, x) => Some(x.ip.clone()),
                        AlertEvent::AdminLogin { ip, .. } => Some(ip.clone()),
                        _ => None,
                    };
                    if let Some(ip) = ip {
                        e.st.geoip.warm(&e.st.http, &ip, Duration::from_secs(2)).await;
                    }
                    e.on_event(ev);
                }
                _ = fast.tick() => {
                    e.tick_fast();
                    e.tick_outages().await;
                }
                _ = slow.tick() => e.tick_slow().await,
                _ = minute.tick() => e.tick_reports().await,
            }
        }
    });
}

fn fmt_time(ts: i64) -> String {
    Local.timestamp_opt(ts, 0).single().map(|t| t.format("%Y-%m-%d %H:%M:%S").to_string()).unwrap_or_default()
}

fn fmt_date(ts: i64) -> String {
    Local.timestamp_opt(ts, 0).single().map(|t| t.format("%Y-%m-%d").to_string()).unwrap_or_default()
}

fn fmt_duration(secs: i64) -> String {
    let s = secs.max(0);
    let (d, h, m) = (s / 86400, s % 86400 / 3600, s % 3600 / 60);
    if d > 0 {
        format!("{d}d {h}h {m}m")
    } else if h > 0 {
        format!("{h}h {m}m")
    } else if m > 0 {
        format!("{m}m {}s", s % 60)
    } else {
        format!("{s}s")
    }
}

pub fn fmt_bytes(b: i64) -> String {
    const UNITS: [&str; 6] = ["B", "KiB", "MiB", "GiB", "TiB", "PiB"];
    let mut v = b.max(0) as f64;
    let mut i = 0;
    while v >= 1024.0 && i < UNITS.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 { format!("{b} B") } else { format!("{v:.2} {}", UNITS[i]) }
}

/// Regional-indicator flag for an ISO country code, e.g. `CN` -> 🇨🇳.
pub fn flag(code: &str) -> String {
    code.chars()
        .filter(|c| c.is_ascii_alphabetic())
        .filter_map(|c| char::from_u32(0x1F1E6 + (c.to_ascii_uppercase() as u32 - 'A' as u32)))
        .collect()
}

pub fn render(tpl: &str, vars: &[(&str, String)]) -> String {
    let mut out = tpl.to_string();
    for (k, v) in vars {
        out = out.replace(&format!("{{{k}}}"), v);
    }
    out
}

fn default_template(kind: &str) -> (&'static str, &'static str) {
    match kind {
        "offline" => ("🔴 {node} 离线", "节点 {node} 已离线 {duration}。\n离线时间：{time}\n诊断：{diagnosis}"),
        "online" => ("🟢 {node} 恢复上线", "节点 {node} 已恢复上线，离线时长 {duration}。\n时间：{time}"),
        "load" => (
            "⚠️ {node} {metric} 过高",
            "{metric} 在过去 {duration} 内有 {ratio} 的时间超过阈值 {threshold}。\n平均 {avg}，峰值 {peak}\n时间：{time}",
        ),
        "load_recover" => (
            "✅ {node} {metric} 恢复正常",
            "{metric} 已回落，过去 {duration} 内超过阈值 {threshold} 的时间为 {ratio}，平均 {avg}。\n时间：{time}",
        ),
        "ping" => (
            "⚠️ {node} {task} {metric}过高",
            "任务 {task} 过去 {duration} 的{metric}为 {value}，超过阈值 {threshold}。\n时间：{time}",
        ),
        "ping_recover" => (
            "✅ {node} {task} {metric}恢复正常",
            "任务 {task} 过去 {duration} 的{metric}为 {value}，已回落到阈值 {threshold} 以下。\n时间：{time}",
        ),
        "expiry" => ("⏰ {node} 即将到期", "节点 {node} 将于 {expire_date} 到期（剩余 {days} 天）。"),
        "expired" => ("⛔ {node} 已到期", "节点 {node} 已于 {expire_date} 到期。"),
        "traffic" => ("📶 {node} 流量告警", "本周期已用 {used} / {limit}（{percent}），周期起始 {cycle_start}。"),
        "ssh_login" => {
            ("🔐 {node} SSH 登录", "用户：{user}\n来源：{ip}:{port}{location}\n方式：{method}{key_fp}\n时间：{time}")
        }
        "ssh_bruteforce" => ("🚨 {node} SSH 暴力破解", "过去 {duration} 内认证失败 {count} 次\n主要来源：\n{top_ips}"),
        "admin_login" => {
            ("👤 后台登录：{user}", "用户 {user} 登录了面板\n来源：{ip}{location}\n设备：{user_agent}\n时间：{time}")
        }
        "admin_login_failed" => (
            "🚫 后台登录失败",
            "来源 {ip}{location} 在 10 分钟内登录失败 {count} 次\n最近尝试的用户名：{user}\n时间：{time}",
        ),
        "traffic_report" => {
            ("📊 流量{period_name} {period}", "{lines}\n\n合计：↑ {total_tx}  ↓ {total_rx}  共 {total}")
        }
        _ => ("{node}", "{time}"),
    }
}

/// Period covered by a traffic report sent on `today`: (first day, last day, label).
/// Weekly reports go out on `weekday` (1 = Monday … 7 = Sunday) and monthly ones on the 1st.
pub fn report_period(kind: &str, today: NaiveDate, weekday: u32) -> Option<(NaiveDate, NaiveDate, String)> {
    match kind {
        "weekly" if today.weekday().number_from_monday() != weekday.clamp(1, 7) => None,
        "monthly" if today.day() != 1 => None,
        _ => last_period(kind, today),
    }
}

/// The most recent complete period before `today`, whatever the day: yesterday,
/// the 7 days up to yesterday, or the previous calendar month.
pub fn last_period(kind: &str, today: NaiveDate) -> Option<(NaiveDate, NaiveDate, String)> {
    let yesterday = today.pred_opt()?;
    match kind {
        "daily" => Some((yesterday, yesterday, yesterday.format("%Y-%m-%d").to_string())),
        "weekly" => {
            let from = today - chrono::Duration::days(7);
            Some((from, yesterday, format!("{} ~ {}", from.format("%Y-%m-%d"), yesterday.format("%Y-%m-%d"))))
        }
        "monthly" => {
            let to = today.with_day(1)?.pred_opt()?;
            let from = to.with_day(1)?;
            Some((from, to, from.format("%Y-%m").to_string()))
        }
        _ => None,
    }
}

pub fn report_name(kind: &str) -> &'static str {
    match kind {
        "weekly" => "周报",
        "monthly" => "月报",
        _ => "日报",
    }
}

/// Variables and webhook data of a traffic report over `from..=to` for the rule's nodes.
pub async fn report_vars(
    st: &St,
    row: &RuleRow,
    kind: &str,
    (from, to, label): (NaiveDate, NaiveDate, String),
) -> anyhow::Result<(Vec<(&'static str, String)>, Value)> {
    let rule = Rule::parse(row);
    let sums = models::traffic_between(&st.mon().pool, traffic::date_key(from), traffic::date_key(to)).await?;
    let rows: Vec<(String, i64, i64)> = st.hub.with(|m| {
        m.iter()
            .filter(|(id, _)| models::node_selected(row.all_nodes != 0, &rule.node_ids, **id))
            .map(|(id, l)| {
                let (rx, tx) = sums.get(id).copied().unwrap_or((0, 0));
                (l.node.name.clone(), rx, tx)
            })
            .collect()
    });
    let nodes = rows.len();
    let (lines, rx, tx) = report_lines(rows);
    Ok((
        vec![
            ("period_name", report_name(kind).to_string()),
            ("period", label.clone()),
            ("lines", lines),
            ("nodes", nodes.to_string()),
            ("total_rx", fmt_bytes(rx)),
            ("total_tx", fmt_bytes(tx)),
            ("total", fmt_bytes(rx + tx)),
        ],
        json!({"kind": kind, "period": label, "rx": rx, "tx": tx}),
    ))
}

/// A rendered notification ready to deliver.
pub struct Composed {
    pub event: String,
    pub rule_id: Option<i64>,
    pub node_id: Option<i64>,
    pub title: String,
    pub body: String,
    pub data: Value,
}

/// Render a rule's notification with the given template kind and variables.
fn compose(
    st: &St,
    rule: &Rule<'_>,
    tpl_kind: &str,
    node_id: Option<i64>,
    mut vars: Vec<(&'static str, String)>,
    mut data: Value,
) -> Composed {
    let site = st.settings().site_name.clone();
    let node =
        node_id.map(|id| st.hub.node(id).map(|n| n.name).unwrap_or_else(|| format!("#{id}"))).unwrap_or_default();
    vars.push(("node", node.clone()));
    vars.push(("site", site.clone()));
    if !vars.iter().any(|(k, _)| *k == "time") {
        vars.push(("time", fmt_time(now())));
    }
    let (dt, db) = default_template(tpl_kind);
    let title = format!("[{site}] {}", render(dt, &vars));
    let body = render(rule.template(tpl_kind).unwrap_or(db), &vars);
    if let Some(id) = node_id {
        data["node"] = json!(node);
        data["node_id"] = json!(id);
    }
    Composed { event: tpl_kind.to_string(), rule_id: Some(rule.row.id), node_id, title, body, data }
}

/// Other nodes asked about an offline one.
const DIAGNOSIS_PEERS: usize = 3;

/// What the answers of `asked` nodes, `reachable` of which got through, say about an
/// offline node. Hedged on purpose: a node nobody reaches may just be behind a firewall.
fn verdict(asked: usize, reachable: usize) -> String {
    match (asked, reachable) {
        (0, _) => "无法判断，没有可用于探测的在线节点或该节点的 IP".to_string(),
        (_, 0) => format!("{asked} 个节点都连不上这台机器，可能是宕机或网络中断（也可能是防火墙拦截）"),
        _ => format!("{reachable}/{asked} 个节点仍能连到这台机器，可能是 Agent 进程或它到面板的连接出了问题"),
    }
}

/// Ask a few online nodes whether they can still reach `node_id`, by ICMP and by TCP
/// on `port`, since many machines drop pings.
async fn diagnose(st: &St, node_id: i64, port: u16) -> String {
    let ip = st
        .hub
        .node(node_id)
        .and_then(|n| n.ipv4.filter(|ip| !ip.is_empty()).or_else(|| n.ipv6.filter(|ip| !ip.is_empty())));
    let Some(ip) = ip else { return verdict(0, 0) };
    let tcp = if ip.contains(':') { format!("[{ip}]:{port}") } else { format!("{ip}:{port}") };
    let mut peers: Vec<(i64, String, i64)> = st.hub.with(|m| {
        m.iter()
            .filter(|(id, l)| {
                **id != node_id && l.online && l.features.iter().any(|f| f == vespera_proto::FEATURE_PROBE)
            })
            .map(|(id, l)| (l.node.weight, l.node.name.clone(), *id))
            .collect()
    });
    peers.sort();
    peers.truncate(DIAGNOSIS_PEERS);
    let answers = join_all(
        peers
            .iter()
            .map(|(_, _, peer)| join(st.probe(*peer, PingKind::Icmp, &ip), st.probe(*peer, PingKind::Tcp, &tcp))),
    )
    .await;
    // A peer that said nothing at all knows nothing about the node.
    let asked = answers.iter().filter(|(icmp, tcp)| icmp.is_some() || tcp.is_some()).count();
    let reachable =
        answers.iter().filter(|(icmp, tcp)| matches!(icmp, Some(Some(_))) || matches!(tcp, Some(Some(_)))).count();
    verdict(asked, reachable)
}

/// The enabled channels a rule sends to (none selected means all of them).
fn channels_for(st: &St, row: &RuleRow) -> Vec<models::ChannelRow> {
    let wanted: Vec<i64> = serde_json::from_str(&row.channel_ids).unwrap_or_default();
    st.channels
        .read()
        .iter()
        .filter(|c| c.enabled != 0 && (wanted.is_empty() || wanted.contains(&c.id)))
        .cloned()
        .collect()
}

/// Record the notification and send it to every channel at once, unless its node is
/// muted; returns the first error.
pub async fn deliver(st: &St, channels: Vec<models::ChannelRow>, c: &Composed) -> anyhow::Result<()> {
    let muted = c.node_id.is_some_and(|id| st.is_muted(id, &c.event, now()));
    let line = format!("{} | {}", c.title, c.body.replace('\n', " / "));
    models::audit(&st.meta.pool, "alert", &if muted { format!("[muted] {line}") } else { line }, "").await;
    let mut first_err = None;
    if !muted {
        let n = Notification { event: &c.event, title: &c.title, body: &c.body, data: &c.data };
        let sent = join_all(channels.iter().map(|ch| notify::send(&st.http, ch, &n))).await;
        for (ch, r) in channels.iter().zip(sent) {
            if let Err(e) = r {
                tracing::warn!(channel = %ch.name, "notification failed: {e:#}");
                first_err.get_or_insert(anyhow::anyhow!("{}: {e:#}", ch.name));
            }
        }
    }
    let error = first_err.as_ref().map(|e| format!("{e:#}")).unwrap_or_default();
    let event = models::AlertEventNew {
        kind: &c.event,
        rule_id: c.rule_id,
        node_id: c.node_id,
        title: &c.title,
        body: &c.body,
        muted,
        error: &error,
    };
    models::alert_event_insert(&st.meta.pool, &event).await;
    // Plugins hear of every notification but their own.
    if !c.event.starts_with("plugin:") {
        let kind = crate::state::base_kind(&c.event);
        let security = matches!(kind, "ssh_login" | "ssh_bruteforce" | "admin_login");
        let payload = json!({
            "kind": c.event, "rule_id": c.rule_id, "node_id": c.node_id, "title": c.title, "body": c.body,
            "data": c.data, "muted": muted,
        });
        st.plugins.emit("alert", payload, security);
    }
    first_err.map_or(Ok(()), Err)
}

/// Build the latest complete traffic report of a rule; send it unless previewing.
pub async fn send_report(st: &St, row: &RuleRow, kind: &str, preview: bool) -> anyhow::Result<(String, String)> {
    let period = last_period(kind, Local::now().date_naive()).ok_or_else(|| anyhow::anyhow!("unknown report kind"))?;
    let (vars, data) = report_vars(st, row, kind, period).await?;
    let rule = Rule::parse(row);
    let c = compose(st, &rule, "traffic_report", None, vars, data);
    if !preview {
        let channels = channels_for(st, row);
        if channels.is_empty() {
            anyhow::bail!("no enabled channel");
        }
        deliver(st, channels, &c).await?;
    }
    Ok((c.title, c.body))
}

/// Report lines (largest first, at most 30) and totals (rx, tx).
pub fn report_lines(mut rows: Vec<(String, i64, i64)>) -> (String, i64, i64) {
    rows.sort_by_key(|(name, rx, tx)| (std::cmp::Reverse(rx + tx), name.clone()));
    let (rx, tx) = rows.iter().fold((0, 0), |(a, b), (_, r, t)| (a + r, b + t));
    let mut lines: Vec<String> = rows
        .iter()
        .take(30)
        .map(|(name, r, t)| format!("{name}：↑ {}  ↓ {}  共 {}", fmt_bytes(*t), fmt_bytes(*r), fmt_bytes(r + t)))
        .collect();
    if rows.len() > 30 {
        lines.push(format!("……其余 {} 台", rows.len() - 30));
    }
    if lines.is_empty() {
        lines.push("（无数据）".into());
    }
    (lines.join("\n"), rx, tx)
}

impl Engine {
    fn rules(&self) -> std::sync::Arc<Vec<RuleRow>> {
        self.st.rules.read().clone()
    }

    /// Send a notification for `rule` with the given template kind and variables.
    fn fire(
        &self,
        rule: &Rule<'_>,
        tpl_kind: &str,
        node_id: Option<i64>,
        vars: Vec<(&'static str, String)>,
        data: Value,
    ) {
        let c = compose(&self.st, rule, tpl_kind, node_id, vars, data);
        let channels = channels_for(&self.st, rule.row);
        tracing::info!(rule = %rule.row.name, kind = tpl_kind, node = ?node_id, channels = channels.len(), "alert fired");
        let st = self.st.clone();
        tokio::spawn(async move {
            let _ = deliver(&st, channels, &c).await;
        });
    }

    /// Like [`Self::fire`], with the other nodes' view of the offline one in the message.
    fn fire_offline(&self, row: RuleRow, node_id: i64, since: i64, t: i64) {
        let st = self.st.clone();
        tokio::spawn(async move {
            let rule = Rule::parse(&row);
            let diagnosis = if rule.bool("diagnose", true) {
                diagnose(&st, node_id, rule.i64("diagnose_port", 22).clamp(1, 65535) as u16).await
            } else {
                "未启用".to_string()
            };
            let vars = vec![
                ("duration", fmt_duration(t - since)),
                ("time", fmt_time(since)),
                ("diagnosis", diagnosis.clone()),
            ];
            let c =
                compose(&st, &rule, "offline", Some(node_id), vars, json!({"since": since, "diagnosis": diagnosis}));
            let channels = channels_for(&st, &row);
            tracing::info!(rule = %row.name, kind = "offline", node = node_id, channels = channels.len(), "alert fired");
            let _ = deliver(&st, channels, &c).await;
        });
    }

    fn cooled(&mut self, rule: &RuleRow, node_id: i64, t: i64) -> bool {
        let s = self.state.entry((rule.id, node_id)).or_default();
        if t - s.last_fired < rule.cooldown_s {
            return false;
        }
        s.last_fired = t;
        true
    }

    /// Pass what happened on to the plugins that listen for it.
    fn tell_plugins(&self, ev: &AlertEvent) {
        let node = |id: &i64| json!({"node_id": id, "node": self.st.hub.node(*id).map(|n| n.name)});
        let (name, payload, security) = match ev {
            AlertEvent::Online(id) => ("node.online", node(id), false),
            AlertEvent::Offline(id) => ("node.offline", node(id), false),
            AlertEvent::SshLogin(id, e) => {
                let mut p = node(id);
                p["user"] = json!(e.user);
                p["ip"] = json!(e.ip);
                p["method"] = json!(e.method);
                p["ts"] = json!(e.ts);
                ("ssh.login", p, true)
            }
            AlertEvent::SshFail(id, s) => {
                let mut p = node(id);
                p["count"] = json!(s.count);
                p["window_secs"] = json!(s.window_secs);
                p["top_ips"] = json!(s.top_ips);
                ("ssh.failures", p, true)
            }
            AlertEvent::AdminLogin { username, ip, ok, .. } => {
                ("admin.login", json!({"username": username, "ip": ip, "ok": ok}), true)
            }
        };
        self.st.plugins.emit(name, payload, security);
    }

    fn on_event(&mut self, ev: AlertEvent) {
        self.tell_plugins(&ev);
        let rules = self.rules();
        let t = now();
        match ev {
            AlertEvent::Offline(id) => {
                self.offline_since.insert(id, t);
            }
            AlertEvent::Online(id) => {
                let since = self.offline_since.remove(&id);
                if self.outages.remove(&id).is_some() {
                    let pool = self.st.meta.pool.clone();
                    tokio::spawn(async move {
                        if let Err(e) = models::outage_close(&pool, id, t).await {
                            tracing::warn!("cannot close outage: {e:#}");
                        }
                    });
                }
                for row in rules.iter().filter(|r| r.kind == "offline") {
                    let rule = Rule::parse(row);
                    if self.offline_notified.remove(&(row.id, id)) && rule.bool("notify_recover", true) {
                        let dur = since.map(|s| t - s).unwrap_or(0);
                        self.fire(
                            &rule,
                            "online",
                            Some(id),
                            // Custom offline templates are used for this message too.
                            vec![("duration", fmt_duration(dur)), ("diagnosis", "已恢复上线".to_string())],
                            json!({"offline_secs": dur}),
                        );
                    }
                }
            }
            AlertEvent::SshLogin(id, e) => {
                for row in rules.iter().filter(|r| r.kind == "ssh_login") {
                    let rule = Rule::parse(row);
                    if !rule.applies(id) || trusted(&rule, &e.ip) || !self.cooled(row, id, t) {
                        continue;
                    }
                    let fp = e.key_fp.as_ref().map(|f| format!("\n密钥：{f}")).unwrap_or_default();
                    let country = self.st.geoip.country(&e.ip);
                    self.fire(
                        &rule,
                        "ssh_login",
                        Some(id),
                        vec![
                            ("user", e.user.clone()),
                            ("ip", e.ip.clone()),
                            ("port", e.port.to_string()),
                            ("method", e.method.clone()),
                            ("key_fp", fp),
                            ("location", location(&country)),
                            ("country", country.clone().unwrap_or_default()),
                            ("time", fmt_time(e.ts)),
                        ],
                        json!({"user": e.user, "ip": e.ip, "port": e.port, "method": e.method, "key_fp": e.key_fp, "ts": e.ts, "country": country}),
                    );
                }
            }
            AlertEvent::SshFail(id, s) => {
                let q = self.fails.entry(id).or_default();
                q.push_back((s.window_start, s.count, s.top_ips));
                while q.front().is_some_and(|f| f.0 < t - 86400) {
                    q.pop_front();
                }
                for row in rules.iter().filter(|r| r.kind == "ssh_bruteforce") {
                    let rule = Rule::parse(row);
                    if !rule.applies(id) {
                        continue;
                    }
                    let window = rule.i64("window_s", 300).clamp(60, 86400);
                    let threshold = rule.i64("threshold", 30).max(1);
                    let q = &self.fails[&id];
                    let mut count = 0i64;
                    let mut ips: HashMap<&str, u32> = HashMap::new();
                    for (ts, c, top) in q.iter().filter(|f| f.0 >= t - window) {
                        let _ = ts;
                        count += *c as i64;
                        for (ip, n) in top {
                            *ips.entry(ip.as_str()).or_default() += n;
                        }
                    }
                    let mut top: Vec<_> = ips.into_iter().collect();
                    top.sort_by_key(|a| std::cmp::Reverse(a.1));
                    let top_s: Vec<String> = top.iter().take(5).map(|(ip, n)| format!("{ip} × {n}")).collect();
                    let top_json: Vec<Value> =
                        top.iter().take(10).map(|(ip, n)| json!({"ip": ip, "count": n})).collect();
                    if count < threshold {
                        continue;
                    }
                    let cooldown = row.cooldown_s.max(window);
                    let st = self.state.entry((row.id, id)).or_default();
                    if t - st.last_fired < cooldown {
                        continue;
                    }
                    st.last_fired = t;
                    self.fire(
                        &rule,
                        "ssh_bruteforce",
                        Some(id),
                        vec![
                            ("duration", fmt_duration(window)),
                            ("count", count.to_string()),
                            ("top_ips", top_s.join("\n")),
                        ],
                        json!({"count": count, "window_s": window, "top_ips": top_json}),
                    );
                }
            }
            AlertEvent::AdminLogin { username, ip, ok, user_agent } => {
                let country = self.st.geoip.country(&ip);
                let window = self.login_fails.entry(ip.clone()).or_default();
                if !ok {
                    window.push_back(t);
                }
                while window.front().is_some_and(|f| *f < t - 600) {
                    window.pop_front();
                }
                let fails = window.len() as i64;
                if ok {
                    self.login_fails.remove(&ip);
                }
                for row in rules.iter().filter(|r| r.kind == "admin_login" && r.enabled != 0) {
                    let rule = Rule::parse(row);
                    let vars = vec![
                        ("user", username.clone()),
                        ("ip", ip.clone()),
                        ("location", location(&country)),
                        ("country", country.clone().unwrap_or_default()),
                        ("user_agent", user_agent.chars().take(120).collect()),
                        ("count", fails.to_string()),
                    ];
                    let data = json!({"user": username, "ip": ip, "ok": ok, "country": country, "failures": fails});
                    if ok && rule.bool("on_success", true) {
                        self.fire(&rule, "admin_login", None, vars, data);
                    } else if !ok && rule.bool("on_failure", true) && fails == rule.i64("failure_threshold", 3).max(1) {
                        self.fire(&rule, "admin_login_failed", None, vars, data);
                    }
                }
            }
        }
    }

    /// Daily / weekly / monthly traffic reports at the configured local hour.
    async fn tick_reports(&mut self) {
        let rules = self.rules();
        if !rules.iter().any(|r| r.kind == "traffic_report" && r.enabled != 0) {
            return;
        }
        if self.report_markers.is_none() {
            let all = models::settings_all(&self.st.meta.pool).await.unwrap_or_default();
            self.report_markers = Some(all.into_iter().filter(|(k, _)| k.starts_with("report_marker:")).collect());
        }
        let local = Local::now();
        let today = local.date_naive();
        for row in rules.iter().filter(|r| r.kind == "traffic_report" && r.enabled != 0) {
            let rule = Rule::parse(row);
            if (local.hour() as i64) < rule.i64("hour", 9).clamp(0, 23) {
                continue;
            }
            for (kind, default) in [("daily", true), ("weekly", false), ("monthly", true)] {
                if !rule.bool(kind, default) {
                    continue;
                }
                let weekday = rule.i64("weekday", 1).clamp(1, 7) as u32;
                let Some(period) = report_period(kind, today, weekday) else { continue };
                let key = format!("report_marker:{}:{kind}", row.id);
                let marker = period.0.format("%Y%m%d").to_string();
                if self.report_markers.as_ref().and_then(|m| m.get(&key)) == Some(&marker) {
                    continue;
                }
                let (vars, data) = match report_vars(&self.st, row, kind, period).await {
                    Ok(v) => v,
                    Err(e) => {
                        tracing::warn!("traffic report query failed: {e:#}");
                        continue;
                    }
                };
                self.fire(&rule, "traffic_report", None, vars, data);
                if let Err(e) = models::setting_set(&self.st.meta.pool, &key, &marker).await {
                    tracing::warn!("cannot persist report marker: {e:#}");
                }
                self.report_markers.get_or_insert_default().insert(key, marker);
            }
        }
    }

    fn tick_fast(&mut self) {
        let t = now();
        let rules = self.rules();
        if !self.primed && t - self.started > 60 {
            // Nodes that never came back after a panel restart count as offline since start.
            self.primed = true;
            let offline: Vec<i64> =
                self.st.hub.with(|m| m.iter().filter(|(_, l)| !l.online).map(|(id, _)| *id).collect());
            for id in offline {
                self.offline_since.entry(id).or_insert(self.started);
            }
        }

        // Offline grace periods.
        for row in rules.iter().filter(|r| r.kind == "offline") {
            let rule = Rule::parse(row);
            let grace = rule.i64("grace_s", 180).max(10);
            let due: Vec<(i64, i64)> = self
                .offline_since
                .iter()
                .filter(|(id, since)| {
                    rule.applies(**id)
                        && t - **since >= grace
                        && !self.offline_notified.contains(&(row.id, **id))
                        && !self.st.in_maintenance(**id, t)
                })
                .map(|(id, s)| (*id, *s))
                .collect();
            for (id, since) in due {
                if self.st.hub.node(id).is_none() {
                    self.offline_since.remove(&id);
                    continue;
                }
                self.offline_notified.insert((row.id, id));
                self.fire_offline(row.clone(), id, since, t);
            }
        }

        // Load thresholds: alert when enough of the window is above the threshold.
        for row in rules.iter().filter(|r| r.kind == "load") {
            let rule = Rule::parse(row);
            let metric = rule.params.get("metric").and_then(Value::as_str).unwrap_or("cpu").to_string();
            let threshold = rule.f64("threshold", 90.0);
            let duration = rule.i64("duration_s", 300).clamp(60, MAX_LOAD_WINDOW);
            let ratio = rule.f64("ratio", 0.8).clamp(0.01, 1.0);
            let candidates: Vec<(i64, Option<WindowStats>)> = self.st.hub.with(|m| {
                m.iter()
                    .filter(|(id, l)| l.online && rule.applies(**id) && !self.st.in_maintenance(**id, t))
                    .map(|(id, l)| (*id, window_stats(l, &metric, t, duration, threshold)))
                    .collect()
            });
            for (id, w) in candidates {
                let Some(w) = w else { continue };
                let over = w.over >= ratio;
                let Some(firing) = self.state.entry((row.id, id)).or_default().step(over, row.cooldown_s, t) else {
                    continue;
                };
                if !firing && !rule.bool("notify_recover", true) {
                    continue;
                }
                let unit = metric_unit(&metric);
                self.fire(
                    &rule,
                    if over { "load" } else { "load_recover" },
                    Some(id),
                    vec![
                        ("metric", metric_label(&metric).to_string()),
                        ("value", format!("{:.2}{unit}", w.avg)),
                        ("avg", format!("{:.2}{unit}", w.avg)),
                        ("peak", format!("{:.2}{unit}", w.peak)),
                        ("ratio", format!("{:.0}%", w.over * 100.0)),
                        ("threshold", format!("{threshold}{unit}")),
                        ("duration", fmt_duration(duration)),
                    ],
                    json!({
                        "metric": metric, "value": w.avg, "peak": w.peak, "ratio": w.over,
                        "threshold": threshold, "duration_s": duration, "recovered": !over,
                    }),
                );
            }
        }

        // Latency and packet loss of one ping task.
        for row in rules.iter().filter(|r| r.kind == "ping") {
            let rule = Rule::parse(row);
            let tasks = self.st.ping_tasks.read().clone();
            let Some(task) = tasks.iter().find(|x| x.id == rule.i64("task_id", 0)) else { continue };
            let loss = rule.params.get("metric").and_then(Value::as_str) == Some("loss");
            let threshold = rule.f64("threshold", if loss { 20.0 } else { 200.0 });
            let duration = rule.i64("duration_s", 300).clamp(60, crate::hub::PING_RING_SECS);
            let candidates: Vec<(i64, Option<PingStats>)> = self.st.hub.with(|m| {
                m.iter()
                    .filter(|(id, l)| {
                        l.online && rule.applies(**id) && task.applies_to(**id) && !self.st.in_maintenance(**id, t)
                    })
                    .map(|(id, l)| (*id, l.pings.get(&task.id).and_then(|r| ping_stats(r, t - duration))))
                    .collect()
            });
            for (id, w) in candidates {
                let Some(w) = w else { continue };
                // With every probe lost there is no latency to judge; loss rules cover that.
                let Some(value) = (if loss { Some(w.loss) } else { w.avg_ms }) else { continue };
                let over = value > threshold;
                let Some(firing) = self.state.entry((row.id, id)).or_default().step(over, row.cooldown_s, t) else {
                    continue;
                };
                if !firing && !rule.bool("notify_recover", true) {
                    continue;
                }
                let unit = if loss { "%" } else { " ms" };
                self.fire(
                    &rule,
                    if over { "ping" } else { "ping_recover" },
                    Some(id),
                    vec![
                        ("task", task.name.clone()),
                        ("metric", if loss { "丢包" } else { "延迟" }.to_string()),
                        ("value", format!("{value:.1}{unit}")),
                        ("threshold", format!("{threshold}{unit}")),
                        ("duration", fmt_duration(duration)),
                    ],
                    json!({
                        "task_id": task.id, "metric": if loss { "loss" } else { "latency" }, "value": value,
                        "threshold": threshold, "duration_s": duration, "recovered": !over,
                    }),
                );
            }
        }
    }

    /// Put nodes that stayed away long enough on record as down.
    async fn tick_outages(&mut self) {
        let t = now();
        let due: Vec<(i64, i64)> = self
            .offline_since
            .iter()
            .filter(|(id, since)| t - **since >= OUTAGE_GRACE && !self.outages.contains_key(*id))
            .map(|(id, since)| (*id, *since))
            .collect();
        for (id, since) in due {
            if self.st.hub.node(id).is_none() {
                continue;
            }
            let planned = self.st.in_maintenance(id, since) || self.st.in_maintenance(id, t);
            match models::outage_open(&self.st.meta.pool, id, since, planned).await {
                Ok(()) => {
                    self.outages.insert(id, planned);
                }
                Err(e) => tracing::warn!("cannot record outage: {e:#}"),
            }
        }
        // Still down when the maintenance window ended: from here on it counts.
        let overrun: Vec<i64> = self
            .outages
            .iter()
            .filter(|(id, planned)| **planned && !self.st.in_maintenance(**id, t))
            .map(|(id, _)| *id)
            .collect();
        for id in overrun {
            let pool = &self.st.meta.pool;
            let split = async {
                models::outage_close(pool, id, t).await?;
                models::outage_open(pool, id, t, false).await
            };
            match split.await {
                Ok(()) => {
                    self.outages.insert(id, false);
                }
                Err(e) => tracing::warn!("cannot record outage: {e:#}"),
            }
        }
    }

    async fn tick_slow(&mut self) {
        let t = now();
        let rules = self.rules();
        let nodes: Vec<_> =
            self.st.hub.with(|m| m.values().map(|l| (l.node.clone(), (l.cycle_traffic(), l.period_at()))).collect());

        // Auto-renew expired nodes.
        for (n, _) in &nodes {
            if n.auto_renew != 0
                && n.billing_cycle > 0
                && let Some(mut exp) = n.expired_at
                && exp <= t
            {
                while exp <= t {
                    exp += n.billing_cycle * 86400;
                }
                if models::node_set_expiry(&self.st.meta.pool, n.id, Some(exp)).await.is_ok() {
                    let mut n2 = n.clone();
                    n2.expired_at = Some(exp);
                    self.st.hub.upsert_node(n2);
                }
            }
        }

        for row in rules.iter() {
            let rule = Rule::parse(row);
            match row.kind.as_str() {
                "expiry" => {
                    let days_before = rule.i64("days_before", 7).max(0);
                    for (n, _) in &nodes {
                        let Some(exp) = n.expired_at else { continue };
                        if !rule.applies(n.id) || n.auto_renew != 0 {
                            continue;
                        }
                        let left = exp - t;
                        let (kind, due) = if left <= 0 {
                            ("expired", left > -86400 * 3)
                        } else {
                            ("expiry", left <= days_before * 86400)
                        };
                        if !due {
                            continue;
                        }
                        let st = self.state.entry((row.id, n.id)).or_default();
                        // Once per day at most; reset when the expiry date changes.
                        if st.marker != exp {
                            st.marker = exp;
                            st.last_fired = 0;
                        }
                        if t - st.last_fired < row.cooldown_s.max(86400) {
                            continue;
                        }
                        st.last_fired = t;
                        let date = Local
                            .timestamp_opt(exp, 0)
                            .single()
                            .map(|d| d.format("%Y-%m-%d").to_string())
                            .unwrap_or_default();
                        self.fire(
                            &rule,
                            kind,
                            Some(n.id),
                            vec![("expire_date", date), ("days", ((left.max(0) + 86399) / 86400).to_string())],
                            json!({"expired_at": exp}),
                        );
                    }
                }
                "traffic" => {
                    let percent = rule.f64("percent", 80.0).clamp(1.0, 1000.0);
                    for (n, ((rx, tx), period_at)) in &nodes {
                        if !rule.applies(n.id) || n.traffic_limit <= 0 {
                            continue;
                        }
                        let used = traffic::used(&n.traffic_limit_type, *rx, *tx);
                        let pct = used as f64 / n.traffic_limit as f64 * 100.0;
                        let st = self.state.entry((row.id, n.id)).or_default();
                        // Re-arm when a new period starts.
                        if st.marker != *period_at {
                            st.marker = *period_at;
                            st.active = false;
                        }
                        if pct < percent || st.active {
                            continue;
                        }
                        st.active = true;
                        st.last_fired = t;
                        self.fire(
                            &rule,
                            "traffic",
                            Some(n.id),
                            vec![
                                ("used", fmt_bytes(used)),
                                ("limit", fmt_bytes(n.traffic_limit)),
                                ("percent", format!("{pct:.1}%")),
                                ("cycle_start", fmt_date(*period_at)),
                            ],
                            json!({"used": used, "limit": n.traffic_limit, "percent": pct}),
                        );
                    }
                }
                _ => {}
            }
        }
    }
}

fn location(country: &Option<String>) -> String {
    country.as_deref().map(|c| format!(" ({} {c})", flag(c))).unwrap_or_default()
}

fn metric_label(m: &str) -> &'static str {
    match m {
        "cpu" => "CPU",
        "mem" => "内存",
        "swap" => "Swap",
        "disk" => "磁盘",
        "load1" => "负载",
        "net_rx" => "下行带宽",
        "net_tx" => "上行带宽",
        _ => "指标",
    }
}

/// Longest window a load rule may look at (the per-minute history kept in memory).
pub const MAX_LOAD_WINDOW: i64 = crate::hub::MINUTES_KEPT as i64 * 60;

fn metric_unit(metric: &str) -> &'static str {
    if metric == "load1" {
        ""
    } else if metric.starts_with("net") {
        " Mbps"
    } else {
        "%"
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
struct WindowStats {
    /// Share of samples above the threshold (0..=1).
    over: f64,
    avg: f64,
    peak: f64,
}

/// Statistics of `metric` over the last `duration` seconds: raw samples for short
/// windows, per-minute averages for longer ones. `None` until the window is mostly covered.
fn window_stats(l: &crate::hub::Live, metric: &str, t: i64, duration: i64, threshold: f64) -> Option<WindowStats> {
    let last = l.last?;
    let pct = |v: u64, total: u64| if total > 0 { v as f64 / total as f64 * 100.0 } else { 0.0 };
    let value = |cpu: f32, mem: u64, swap: u64, disk: u64, rx: u64, tx: u64, load1: f32| match metric {
        "mem" => pct(mem, last.mem_total),
        "swap" => pct(swap, last.swap_total),
        "disk" => pct(disk, last.disk_total),
        "load1" => load1 as f64,
        "net_rx" => rx as f64 * 8.0 / 1_000_000.0,
        "net_tx" => tx as f64 * 8.0 / 1_000_000.0,
        _ => cpu as f64,
    };
    let from = t - duration;
    let points: Vec<(i64, f64)> = if duration <= crate::hub::RING_SECS {
        l.ring
            .iter()
            .filter(|s| s.ts >= from)
            .map(|s| (s.ts, value(s.cpu, s.mem, s.swap, s.disk, s.net_rx, s.net_tx, s.load1)))
            .collect()
    } else {
        // A minute's row is stamped with its start.
        l.minutes
            .iter()
            .filter(|m| m.ts >= from - 60)
            .map(|m| (m.ts, value(m.cpu, m.mem, m.swap, m.disk, m.net_rx, m.net_tx, m.load1)))
            .collect()
    };
    window_of(&points, from, duration, threshold)
}

fn window_of(points: &[(i64, f64)], from: i64, duration: i64, threshold: f64) -> Option<WindowStats> {
    // Require the window to be mostly covered.
    let first = points.first()?;
    if first.0 > from + duration / 5 {
        return None;
    }
    let n = points.len() as f64;
    let over = points.iter().filter(|(_, v)| *v > threshold).count() as f64 / n;
    let avg = points.iter().map(|(_, v)| v).sum::<f64>() / n;
    let peak = points.iter().map(|(_, v)| *v).fold(f64::MIN, f64::max);
    Some(WindowStats { over, avg, peak })
}

fn trusted(rule: &Rule<'_>, ip: &str) -> bool {
    let Ok(addr) = ip.parse::<std::net::IpAddr>() else { return false };
    rule.params
        .get("trusted_cidrs")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter().filter_map(Value::as_str).any(|c| {
                let c = c.trim();
                c.parse::<ipnet::IpNet>()
                    .map(|n| n.contains(&addr))
                    .unwrap_or_else(|_| c.parse::<std::net::IpAddr>().ok() == Some(addr))
            })
        })
        .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offline_verdicts() {
        assert!(verdict(0, 0).starts_with("无法判断"));
        assert!(verdict(3, 0).contains("3 个节点都连不上"));
        assert!(verdict(3, 1).contains("1/3 个节点仍能连到"));
    }

    #[test]
    fn offline_template_carries_the_diagnosis() {
        let (_, body) = default_template("offline");
        let text = render(body, &[("diagnosis", verdict(2, 2))]);
        assert!(text.contains("诊断：2/2 个节点"), "{text}");
    }

    #[test]
    fn threshold_rule_steps() {
        let mut s = RuleState::default();
        assert_eq!(s.step(false, 60, 100), None);
        assert_eq!(s.step(true, 60, 100), Some(true));
        // Still over: one alert per episode.
        assert_eq!(s.step(true, 60, 500), None);
        assert_eq!(s.step(false, 60, 510), Some(false));
        // A new episode inside the cooldown stays quiet until it ends.
        s.last_fired = 500;
        assert_eq!(s.step(true, 60, 520), None);
        assert_eq!(s.step(true, 60, 570), Some(true));
    }

    #[test]
    fn ping_window() {
        let ring: VecDeque<_> =
            [(0, Some(9_000_000)), (10, Some(10_000)), (20, None), (30, Some(30_000)), (40, None)].into();
        assert_eq!(ping_stats(&ring, 10), Some(PingStats { avg_ms: Some(20.0), loss: 50.0 }));
        // Too few probes to judge.
        assert_eq!(ping_stats(&ring, 25), None);
        let lost: VecDeque<_> = [(1, None), (2, None), (3, None)].into();
        assert_eq!(ping_stats(&lost, 0), Some(PingStats { avg_ms: None, loss: 100.0 }));
    }

    #[test]
    fn templates() {
        let s = render(
            "{node} from {ip}:{port} {missing}",
            &[("node", "a".into()), ("ip", "1.1.1.1".into()), ("port", "22".into())],
        );
        assert_eq!(s, "a from 1.1.1.1:22 {missing}");
    }

    #[test]
    fn periods() {
        let d = |y, m, day| NaiveDate::from_ymd_opt(y, m, day).unwrap();
        // 2026-10-19 is a Monday.
        assert_eq!(report_period("daily", d(2026, 10, 19), 1).unwrap().2, "2026-10-18");
        let (from, to, _) = report_period("weekly", d(2026, 10, 19), 1).unwrap();
        assert_eq!((from, to), (d(2026, 10, 12), d(2026, 10, 18)));
        assert!(report_period("weekly", d(2026, 10, 20), 1).is_none());
        // Weekly on Fridays.
        let (from, to, _) = report_period("weekly", d(2026, 10, 23), 5).unwrap();
        assert_eq!((from, to), (d(2026, 10, 16), d(2026, 10, 22)));
        let (from, to, label) = report_period("monthly", d(2026, 3, 1), 1).unwrap();
        assert_eq!((from, to, label.as_str()), (d(2026, 2, 1), d(2026, 2, 28), "2026-02"));
        assert!(report_period("monthly", d(2026, 3, 2), 1).is_none());
        let (from, _, _) = report_period("monthly", d(2026, 1, 1), 1).unwrap();
        assert_eq!(from, d(2025, 12, 1));
        // Sent by hand mid-month: the previous month.
        let (from, to, _) = last_period("monthly", d(2026, 3, 17)).unwrap();
        assert_eq!((from, to), (d(2026, 2, 1), d(2026, 2, 28)));
        assert_eq!(last_period("weekly", d(2026, 10, 21)).unwrap().0, d(2026, 10, 14));
    }

    #[test]
    fn load_windows() {
        let pts: Vec<(i64, f64)> = (0..10).map(|i| (1000 + i * 60, if i < 8 { 95.0 } else { 10.0 })).collect();
        let w = window_of(&pts, 1000, 600, 90.0).unwrap();
        assert!((w.over - 0.8).abs() < 1e-9);
        assert_eq!(w.peak, 95.0);
        assert!((w.avg - 78.0).abs() < 1e-9);
        // Window not covered yet.
        assert!(window_of(&pts[5..], 1000, 600, 90.0).is_none());
        assert!(window_of(&[], 1000, 600, 90.0).is_none());
    }

    #[test]
    fn node_selection() {
        // "All nodes" lists exclusions, so new nodes are covered automatically.
        assert!(models::node_selected(true, &[], 7));
        assert!(!models::node_selected(true, &[7], 7));
        assert!(models::node_selected(true, &[7], 8));
        assert!(models::node_selected(false, &[7], 7));
        assert!(!models::node_selected(false, &[7], 8));
    }

    #[test]
    fn report_body() {
        let gib = 1 << 30;
        let (lines, rx, tx) = report_lines(vec![("a".into(), gib, 0), ("b".into(), 2 * gib, gib)]);
        assert!(lines.starts_with("b："), "{lines}");
        assert_eq!((rx, tx), (3 * gib, gib));
        let many: Vec<_> = (0..35).map(|i| (format!("n{i}"), i, 0)).collect();
        assert!(report_lines(many).0.ends_with("其余 5 台"));
        assert_eq!(flag("cn"), "🇨🇳");
    }

    #[test]
    fn durations_and_bytes() {
        assert_eq!(fmt_duration(59), "59s");
        assert_eq!(fmt_duration(3661), "1h 1m");
        assert_eq!(fmt_bytes(1536), "1.50 KiB");
    }

    #[test]
    fn trusted_cidrs() {
        let row = RuleRow {
            id: 1,
            name: "x".into(),
            kind: "ssh_login".into(),
            params: r#"{"trusted_cidrs":["10.0.0.0/8","2001:db8::1"]}"#.into(),
            all_nodes: 1,
            node_ids: "[]".into(),
            channel_ids: "[]".into(),
            cooldown_s: 0,
            enabled: 1,
        };
        let r = Rule::parse(&row);
        assert!(trusted(&r, "10.1.2.3"));
        assert!(trusted(&r, "2001:db8::1"));
        assert!(!trusted(&r, "11.0.0.1"));
    }
}
