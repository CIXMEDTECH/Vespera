//! Alert engine. Event-driven for connect/disconnect and SSH, timer-driven for
//! load, expiry and traffic rules (evaluated against in-memory hub state).

use std::collections::{HashMap, HashSet, VecDeque};
use std::time::Duration;

use chrono::{Local, TimeZone};
use serde_json::{Value, json};
use tokio::sync::mpsc;
use vespera_proto::{SshEvent, SshFailSummary};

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
}

pub const KINDS: &[&str] = &["offline", "load", "expiry", "traffic", "ssh_login", "ssh_bruteforce"];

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
        self.row.enabled != 0 && (self.row.all_nodes != 0 || self.node_ids.contains(&node_id))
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
    fn template(&self) -> Option<&str> {
        self.params.get("template").and_then(Value::as_str).filter(|s| !s.trim().is_empty())
    }
}

#[derive(Default)]
struct RuleState {
    active: bool,
    last_fired: i64,
    marker: i64,
}

/// (window start, failure count, top source IPs)
type FailWindow = (i64, u32, Vec<(String, u32)>);

struct Engine {
    st: St,
    state: HashMap<(i64, i64), RuleState>,
    offline_since: HashMap<i64, i64>,
    offline_notified: HashSet<(i64, i64)>,
    fails: HashMap<i64, VecDeque<FailWindow>>,
    started: i64,
    primed: bool,
}

pub fn spawn(st: St, mut rx: mpsc::Receiver<AlertEvent>) {
    tokio::spawn(async move {
        let mut e = Engine {
            st,
            state: HashMap::new(),
            offline_since: HashMap::new(),
            offline_notified: HashSet::new(),
            fails: HashMap::new(),
            started: now(),
            primed: false,
        };
        let mut fast = tokio::time::interval(Duration::from_secs(10));
        let mut slow = tokio::time::interval(Duration::from_secs(300));
        loop {
            tokio::select! {
                ev = rx.recv() => {
                    let Some(ev) = ev else { return };
                    e.on_event(ev);
                }
                _ = fast.tick() => e.tick_fast(),
                _ = slow.tick() => e.tick_slow().await,
            }
        }
    });
}

fn fmt_time(ts: i64) -> String {
    Local.timestamp_opt(ts, 0).single().map(|t| t.format("%Y-%m-%d %H:%M:%S").to_string()).unwrap_or_default()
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

pub fn render(tpl: &str, vars: &[(&str, String)]) -> String {
    let mut out = tpl.to_string();
    for (k, v) in vars {
        out = out.replace(&format!("{{{k}}}"), v);
    }
    out
}

fn default_template(kind: &str) -> (&'static str, &'static str) {
    match kind {
        "offline" => ("🔴 {node} 离线", "节点 {node} 已离线 {duration}。\n离线时间：{time}"),
        "online" => ("🟢 {node} 恢复上线", "节点 {node} 已恢复上线，离线时长 {duration}。\n时间：{time}"),
        "load" => (
            "⚠️ {node} {metric} 过高",
            "{metric} 在过去 {duration} 内平均为 {value}，超过阈值 {threshold}。\n时间：{time}",
        ),
        "expiry" => ("⏰ {node} 即将到期", "节点 {node} 将于 {expire_date} 到期（剩余 {days} 天）。"),
        "expired" => ("⛔ {node} 已到期", "节点 {node} 已于 {expire_date} 到期。"),
        "traffic" => ("📶 {node} 流量告警", "本周期已用 {used} / {limit}（{percent}），周期起始 {cycle_start}。"),
        "ssh_login" => ("🔐 {node} SSH 登录", "用户：{user}\n来源：{ip}:{port}\n方式：{method}{key_fp}\n时间：{time}"),
        "ssh_bruteforce" => ("🚨 {node} SSH 暴力破解", "过去 {duration} 内认证失败 {count} 次\n主要来源：\n{top_ips}"),
        _ => ("{node}", "{time}"),
    }
}

impl Engine {
    fn rules(&self) -> std::sync::Arc<Vec<RuleRow>> {
        self.st.rules.read().clone()
    }

    fn node_name(&self, id: i64) -> Option<String> {
        self.st.hub.node(id).map(|n| n.name)
    }

    /// Send a notification for `rule` with the given template kind and variables.
    fn fire(&self, rule: &Rule<'_>, tpl_kind: &str, node_id: i64, mut vars: Vec<(&'static str, String)>, data: Value) {
        let site = self.st.settings().site_name.clone();
        let node = self.node_name(node_id).unwrap_or_else(|| format!("#{node_id}"));
        vars.push(("node", node.clone()));
        vars.push(("site", site.clone()));
        if !vars.iter().any(|(k, _)| *k == "time") {
            vars.push(("time", fmt_time(now())));
        }
        let (dt, db) = default_template(tpl_kind);
        let title = format!("[{site}] {}", render(dt, &vars));
        let body = render(rule.template().unwrap_or(db), &vars);

        let wanted: Vec<i64> = serde_json::from_str(&rule.row.channel_ids).unwrap_or_default();
        let channels: Vec<_> = self
            .st
            .channels
            .read()
            .iter()
            .filter(|c| c.enabled != 0 && (wanted.is_empty() || wanted.contains(&c.id)))
            .cloned()
            .collect();
        tracing::info!(rule = %rule.row.name, kind = tpl_kind, %node, channels = channels.len(), "alert fired");
        let st = self.st.clone();
        let event = tpl_kind.to_string();
        let mut data = data;
        data["node"] = json!(node);
        data["node_id"] = json!(node_id);
        tokio::spawn(async move {
            models::audit(&st.db.pool, "alert", &format!("{title} | {}", body.replace('\n', " / ")), "").await;
            for ch in channels {
                let n = Notification { event: &event, title: &title, body: &body, data: &data };
                if let Err(e) = notify::send(&st.http, &ch, &n).await {
                    tracing::warn!(channel = %ch.name, "notification failed: {e:#}");
                }
            }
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

    fn on_event(&mut self, ev: AlertEvent) {
        let rules = self.rules();
        let t = now();
        match ev {
            AlertEvent::Offline(id) => {
                self.offline_since.insert(id, t);
            }
            AlertEvent::Online(id) => {
                let since = self.offline_since.remove(&id);
                for row in rules.iter().filter(|r| r.kind == "offline") {
                    let rule = Rule::parse(row);
                    if self.offline_notified.remove(&(row.id, id)) && rule.bool("notify_recover", true) {
                        let dur = since.map(|s| t - s).unwrap_or(0);
                        self.fire(
                            &rule,
                            "online",
                            id,
                            vec![("duration", fmt_duration(dur))],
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
                    self.fire(
                        &rule,
                        "ssh_login",
                        id,
                        vec![
                            ("user", e.user.clone()),
                            ("ip", e.ip.clone()),
                            ("port", e.port.to_string()),
                            ("method", e.method.clone()),
                            ("key_fp", fp),
                            ("time", fmt_time(e.ts)),
                        ],
                        json!({"user": e.user, "ip": e.ip, "port": e.port, "method": e.method, "key_fp": e.key_fp, "ts": e.ts}),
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
                        id,
                        vec![
                            ("duration", fmt_duration(window)),
                            ("count", count.to_string()),
                            ("top_ips", top_s.join("\n")),
                        ],
                        json!({"count": count, "window_s": window, "top_ips": top_json}),
                    );
                }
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
                    rule.applies(**id) && t - **since >= grace && !self.offline_notified.contains(&(row.id, **id))
                })
                .map(|(id, s)| (*id, *s))
                .collect();
            for (id, since) in due {
                if self.st.hub.node(id).is_none() {
                    self.offline_since.remove(&id);
                    continue;
                }
                self.offline_notified.insert((row.id, id));
                self.fire(
                    &rule,
                    "offline",
                    id,
                    vec![("duration", fmt_duration(t - since)), ("time", fmt_time(since))],
                    json!({"since": since}),
                );
            }
        }

        // Load thresholds over the in-memory sample ring.
        for row in rules.iter().filter(|r| r.kind == "load") {
            let rule = Rule::parse(row);
            let metric = rule.params.get("metric").and_then(Value::as_str).unwrap_or("cpu").to_string();
            let threshold = rule.f64("threshold", 90.0);
            let duration = rule.i64("duration_s", 300).clamp(10, crate::hub::RING_SECS);
            let candidates: Vec<(i64, Option<f64>)> = self.st.hub.with(|m| {
                m.iter()
                    .filter(|(id, l)| l.online && rule.applies(**id))
                    .map(|(id, l)| (*id, window_avg(l, &metric, t, duration)))
                    .collect()
            });
            for (id, avg) in candidates {
                let Some(avg) = avg else { continue };
                let over = avg > threshold;
                let st = self.state.entry((row.id, id)).or_default();
                if !over {
                    st.active = false;
                    continue;
                }
                if st.active || t - st.last_fired < row.cooldown_s {
                    continue;
                }
                st.active = true;
                st.last_fired = t;
                let unit = if metric == "load1" {
                    ""
                } else if metric.starts_with("net") {
                    " Mbps"
                } else {
                    "%"
                };
                self.fire(
                    &rule,
                    "load",
                    id,
                    vec![
                        ("metric", metric_label(&metric).to_string()),
                        ("value", format!("{avg:.2}{unit}")),
                        ("threshold", format!("{threshold}{unit}")),
                        ("duration", fmt_duration(duration)),
                    ],
                    json!({"metric": metric, "value": avg, "threshold": threshold, "duration_s": duration}),
                );
            }
        }
    }

    async fn tick_slow(&mut self) {
        let t = now();
        let rules = self.rules();
        let nodes: Vec<_> = self.st.hub.with(|m| m.values().map(|l| (l.node.clone(), l.cycle_traffic())).collect());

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
                if models::node_set_expiry(&self.st.db.pool, n.id, Some(exp)).await.is_ok() {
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
                            n.id,
                            vec![("expire_date", date), ("days", ((left.max(0) + 86399) / 86400).to_string())],
                            json!({"expired_at": exp}),
                        );
                    }
                }
                "traffic" => {
                    let percent = rule.f64("percent", 80.0).clamp(1.0, 1000.0);
                    for (n, (rx, tx)) in &nodes {
                        if !rule.applies(n.id) || n.traffic_limit <= 0 {
                            continue;
                        }
                        let used = traffic::used(&n.traffic_limit_type, *rx, *tx);
                        let pct = used as f64 / n.traffic_limit as f64 * 100.0;
                        let cycle = traffic::cycle_start_now(n.traffic_reset_day);
                        let st = self.state.entry((row.id, n.id)).or_default();
                        if st.marker != cycle {
                            st.marker = cycle;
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
                            n.id,
                            vec![
                                ("used", fmt_bytes(used)),
                                ("limit", fmt_bytes(n.traffic_limit)),
                                ("percent", format!("{pct:.1}%")),
                                ("cycle_start", cycle.to_string()),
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

fn window_avg(l: &crate::hub::Live, metric: &str, t: i64, duration: i64) -> Option<f64> {
    let from = t - duration;
    let samples: Vec<_> = l.ring.iter().filter(|s| s.ts >= from).collect();
    // Require the window to be mostly covered.
    if samples.is_empty() || samples[0].ts > from + duration / 5 {
        return None;
    }
    let pct = |v: u64, total: i64| if total > 0 { v as f64 / total as f64 * 100.0 } else { 0.0 };
    let last = l.last?;
    let sum: f64 = samples
        .iter()
        .map(|s| match metric {
            "mem" => pct(s.mem, last.mem_total as i64),
            "swap" => pct(s.swap, last.swap_total as i64),
            "disk" => pct(s.disk, last.disk_total as i64),
            "load1" => s.load1 as f64,
            "net_rx" => s.net_rx as f64 * 8.0 / 1_000_000.0,
            "net_tx" => s.net_tx as f64 * 8.0 / 1_000_000.0,
            _ => s.cpu as f64,
        })
        .sum();
    Some(sum / samples.len() as f64)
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
    fn templates() {
        let s = render(
            "{node} from {ip}:{port} {missing}",
            &[("node", "a".into()), ("ip", "1.1.1.1".into()), ("port", "22".into())],
        );
        assert_eq!(s, "a from 1.1.1.1:22 {missing}");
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
