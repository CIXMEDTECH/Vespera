//! In-memory realtime state: latest report per node, a short sample ring for
//! alerts and live charts, per-minute aggregation and traffic accounting.
//! The database only ever sees aggregated rows produced here.

pub mod traffic;

use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use axum::extract::ws::Utf8Bytes;
use parking_lot::RwLock;
use serde::Serialize;
use tokio::sync::{broadcast, mpsc};
use vespera_proto::{BasicInfo, PingResult, Report, ServerMsg};

use crate::db::compact::RES_1M;
use crate::db::models::Node;
use crate::db::writer::{Baseline, MetricRow, TrafficDelta};

/// How long raw samples are kept in memory.
pub const RING_SECS: i64 = 600;
/// How many recent samples a browser gets on connect: the length of a trend line.
const HISTORY_POINTS: usize = 60;
/// How many per-minute averages are kept in memory (for long alert windows).
pub const MINUTES_KEPT: usize = 1440;
/// How long latency probes are kept in memory, per node and task.
pub const PING_RING_SECS: i64 = 3600;

/// One minute's averages, kept for alert windows longer than the sample ring.
#[derive(Debug, Clone, Copy)]
pub struct MinuteSample {
    pub ts: i64,
    pub cpu: f32,
    pub mem: u64,
    pub swap: u64,
    pub disk: u64,
    pub net_rx: u64,
    pub net_tx: u64,
    pub load1: f32,
}

impl From<&MetricRow> for MinuteSample {
    fn from(r: &MetricRow) -> Self {
        Self {
            ts: r.ts,
            cpu: r.cpu as f32,
            mem: r.mem.max(0) as u64,
            swap: r.swap.max(0) as u64,
            disk: r.disk.max(0) as u64,
            net_rx: r.net_rx.max(0) as u64,
            net_tx: r.net_tx.max(0) as u64,
            load1: r.load1 as f32,
        }
    }
}

#[derive(Debug, Clone, Copy, Serialize)]
pub struct Sample {
    pub ts: i64,
    pub cpu: f32,
    pub mem: u64,
    pub swap: u64,
    pub disk: u64,
    pub net_rx: u64,
    pub net_tx: u64,
    pub load1: f32,
    pub tcp: u32,
    pub udp: u32,
    pub procs: u32,
}

#[derive(Default)]
struct MinuteAcc {
    minute: i64,
    n: u32,
    cpu: f64,
    cpu_max: f32,
    mem: f64,
    swap: f64,
    disk: f64,
    rx: f64,
    tx: f64,
    load: f64,
    tcp: f64,
    udp: f64,
    procs: f64,
}

impl MinuteAcc {
    fn add(&mut self, r: &Report) {
        self.n += 1;
        self.cpu += r.cpu as f64;
        self.cpu_max = self.cpu_max.max(r.cpu);
        self.mem += r.mem_used as f64;
        self.swap += r.swap_used as f64;
        self.disk += r.disk_used as f64;
        self.rx += r.net_rx as f64;
        self.tx += r.net_tx as f64;
        self.load += r.load1 as f64;
        self.tcp += r.tcp as f64;
        self.udp += r.udp as f64;
        self.procs += r.procs as f64;
    }

    fn take(&mut self, node_id: i64) -> MetricRow {
        let n = self.n.max(1) as f64;
        let row = MetricRow {
            node_id,
            res: RES_1M,
            ts: self.minute,
            cpu: self.cpu / n,
            cpu_max: self.cpu_max as f64,
            mem: (self.mem / n) as i64,
            swap: (self.swap / n) as i64,
            disk: (self.disk / n) as i64,
            net_rx: (self.rx / n) as i64,
            net_tx: (self.tx / n) as i64,
            load1: self.load / n,
            tcp: (self.tcp / n) as i64,
            udp: (self.udp / n) as i64,
            procs: (self.procs / n) as i64,
            samples: self.n as i64,
        };
        *self = MinuteAcc::default();
        row
    }
}

#[derive(Debug, Default)]
struct TrafficState {
    /// `rx`/`tx`/`boot` hold the counters of a known boot.
    has_base: bool,
    rx: u64,
    tx: u64,
    boot: i64,
    /// Everything counted so far, and its value at the start of the current period.
    acc: (i64, i64),
    base: (i64, i64),
    period_at: i64,
    pending: Vec<(i64, i64, i64)>,
    dirty: bool,
}

impl TrafficState {
    fn start_period(&mut self, at: i64) {
        self.base = self.acc;
        self.period_at = at;
        self.dirty = true;
    }

    fn period(&self) -> (i64, i64) {
        ((self.acc.0 - self.base.0).max(0), (self.acc.1 - self.base.1).max(0))
    }

    /// Account one report's since-boot interface counters.
    fn record(&mut self, now: i64, uptime: u64, rx: u64, tx: u64, persist: bool) {
        let boot = now - uptime as i64;
        // Counters of the same boot: count the difference and log it per day. A new
        // boot (or the first report, whose history is unknown): count the counters
        // as they are, and unless persisting, start over like the system did.
        let (drx, dtx, daily) = if self.has_base && (boot - self.boot).abs() < 300 {
            (rx.saturating_sub(self.rx), tx.saturating_sub(self.tx), true)
        } else {
            let first = !self.has_base;
            if !persist || self.period_at == 0 {
                self.start_period(boot);
            }
            self.has_base = true;
            (rx, tx, !first)
        };
        self.acc.0 += drx as i64;
        self.acc.1 += dtx as i64;
        if daily && (drx > 0 || dtx > 0) {
            let day = traffic::day_of(now);
            match self.pending.iter_mut().find(|p| p.0 == day) {
                Some(p) => {
                    p.1 += drx as i64;
                    p.2 += dtx as i64;
                }
                None => self.pending.push((day, drx as i64, dtx as i64)),
            }
        }
        self.rx = rx;
        self.tx = tx;
        self.boot = boot;
        self.dirty = true;
    }
}

pub struct Live {
    pub node: Node,
    pub conn: Option<(u64, mpsc::Sender<ServerMsg>)>,
    pub online: bool,
    pub status_since: i64,
    pub last: Option<Report>,
    pub last_at: i64,
    pub ring: VecDeque<Sample>,
    /// Per-minute averages, oldest first, at most [`MINUTES_KEPT`].
    pub minutes: VecDeque<MinuteSample>,
    /// Recent probes by task, oldest first: `(ts, rtt_us)`.
    pub pings: HashMap<i64, VecDeque<(i64, Option<u32>)>>,
    /// Optional protocol features announced by the connected agent.
    pub features: Vec<String>,
    /// Last self-update order / result for this node.
    pub upgrade: Option<UpgradeStatus>,
    /// ISO country code derived from the node's public IP.
    pub region: Option<String>,
    acc: MinuteAcc,
    rows: Vec<MetricRow>,
    traffic: TrafficState,
    dirty: bool,
}

impl Live {
    fn new(node: Node) -> Self {
        let traffic = TrafficState {
            has_base: node.traffic_boot != 0,
            rx: node.traffic_rx_base.max(0) as u64,
            tx: node.traffic_tx_base.max(0) as u64,
            boot: node.traffic_boot,
            acc: (node.traffic_acc_rx, node.traffic_acc_tx),
            base: (node.traffic_base_rx, node.traffic_base_tx),
            period_at: node.traffic_period_at,
            ..Default::default()
        };
        Self {
            status_since: node.last_seen.unwrap_or(node.created_at),
            node,
            conn: None,
            online: false,
            last: None,
            last_at: 0,
            ring: VecDeque::new(),
            minutes: VecDeque::new(),
            pings: HashMap::new(),
            features: Vec::new(),
            upgrade: None,
            region: None,
            acc: MinuteAcc::default(),
            rows: Vec::new(),
            traffic,
            dirty: true,
        }
    }

    /// Close the current minute: queue its row for the database and keep its averages.
    fn close_minute(&mut self, id: i64) {
        let row = self.acc.take(id);
        if self.minutes.back().is_none_or(|m| m.ts < row.ts) {
            self.minutes.push_back(MinuteSample::from(&row));
            while self.minutes.len() > MINUTES_KEPT {
                self.minutes.pop_front();
            }
        }
        self.rows.push(row);
    }

    /// Traffic (rx, tx) in the current period.
    pub fn cycle_traffic(&self) -> (i64, i64) {
        self.traffic.period()
    }

    /// When the current period started (unix seconds; 0 before the first report).
    pub fn period_at(&self) -> i64 {
        self.traffic.period_at
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct UpgradeStatus {
    pub version: String,
    /// `None` while the order is in flight.
    pub ok: Option<bool>,
    pub message: String,
    pub at: i64,
}

/// Pre-serialized live frames, shared by every browser connection.
#[derive(Clone)]
pub struct Frame {
    pub public: Utf8Bytes,
    pub admin: Utf8Bytes,
}

pub struct Hub {
    nodes: RwLock<HashMap<i64, Live>>,
    tokens: RwLock<HashMap<String, i64>>,
    conn_seq: AtomicU64,
    /// Bumped whenever node metadata changes, so browsers know to refetch it.
    meta_seq: AtomicU64,
    /// Whether guests see cycle traffic in live frames (`show_traffic`).
    public_traffic: std::sync::atomic::AtomicBool,
    /// When the panel started (unix seconds); nodes not seen since are still reconnecting.
    started: i64,
    pub frames: broadcast::Sender<Arc<Frame>>,
}

#[derive(Serialize)]
struct LiveReport {
    cpu: f32,
    mem: u64,
    mem_total: u64,
    swap: u64,
    swap_total: u64,
    disk: u64,
    disk_total: u64,
    rx: u64,
    tx: u64,
    rx_total: u64,
    tx_total: u64,
    load: [f32; 3],
    tcp: u32,
    udp: u32,
    procs: u32,
    uptime: u64,
}

/// Recent samples of a node, oldest first, so trend lines are complete right away.
#[derive(Serialize)]
struct LiveHistory {
    cpu: Vec<f32>,
    /// Memory and disk use in percent.
    mem: Vec<f32>,
    disk: Vec<f32>,
    load: Vec<f32>,
    rx: Vec<u64>,
    tx: Vec<u64>,
}

impl LiveHistory {
    fn of(l: &Live, r: &Report) -> Self {
        // At most one sample per second, the rate of the live frames that continue the line.
        let mut s: Vec<&Sample> = Vec::with_capacity(HISTORY_POINTS);
        for x in l.ring.iter().rev() {
            if s.last().is_some_and(|newer| newer.ts == x.ts) {
                continue;
            }
            s.push(x);
            if s.len() == HISTORY_POINTS {
                break;
            }
        }
        s.reverse();
        let tenth = |v: f32| (v * 10.0).round() / 10.0;
        let pct = |v: u64, total: u64| if total > 0 { tenth((v as f64 / total as f64 * 100.0) as f32) } else { 0.0 };
        Self {
            cpu: s.iter().map(|x| tenth(x.cpu)).collect(),
            mem: s.iter().map(|x| pct(x.mem, r.mem_total)).collect(),
            disk: s.iter().map(|x| pct(x.disk, r.disk_total)).collect(),
            load: s.iter().map(|x| (x.load1 * 100.0).round() / 100.0).collect(),
            rx: s.iter().map(|x| x.net_rx).collect(),
            tx: s.iter().map(|x| x.net_tx).collect(),
        }
    }
}

#[derive(Serialize)]
struct LiveNode {
    online: bool,
    since: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    r: Option<LiveReport>,
    /// Recent samples, ending with `r`; only in the first frame of a connection.
    #[serde(skip_serializing_if = "Option::is_none")]
    history: Option<LiveHistory>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cycle_rx: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cycle_tx: Option<i64>,
    /// When the current traffic period started (unix seconds).
    #[serde(skip_serializing_if = "Option::is_none")]
    period_at: Option<i64>,
}

#[derive(Serialize)]
struct LiveFrame<'a> {
    #[serde(rename = "type")]
    kind: &'static str,
    full: bool,
    ts: i64,
    meta: u64,
    /// Panel start time, in full frames only.
    #[serde(skip_serializing_if = "Option::is_none")]
    started: Option<i64>,
    nodes: &'a HashMap<&'a str, LiveNode>,
}

fn live_node(l: &Live, traffic: bool, history: bool) -> LiveNode {
    let (cycle_rx, cycle_tx) = l.cycle_traffic();
    let last = l.last.filter(|_| l.online);
    LiveNode {
        online: l.online,
        since: l.status_since,
        history: last.filter(|_| history).map(|r| LiveHistory::of(l, &r)),
        r: last.map(|r| LiveReport {
            cpu: (r.cpu * 10.0).round() / 10.0,
            mem: r.mem_used,
            mem_total: r.mem_total,
            swap: r.swap_used,
            swap_total: r.swap_total,
            disk: r.disk_used,
            disk_total: r.disk_total,
            rx: r.net_rx,
            tx: r.net_tx,
            rx_total: r.net_rx_total,
            tx_total: r.net_tx_total,
            load: [r.load1, r.load5, r.load15],
            tcp: r.tcp,
            udp: r.udp,
            procs: r.procs,
            uptime: r.uptime,
        }),
        cycle_rx: traffic.then_some(cycle_rx),
        cycle_tx: traffic.then_some(cycle_tx),
        period_at: traffic.then_some(l.traffic.period_at).filter(|t| *t > 0),
    }
}

fn now_secs() -> i64 {
    chrono::Utc::now().timestamp()
}

impl Hub {
    pub fn new(nodes: Vec<Node>) -> Self {
        let (frames, _) = broadcast::channel(16);
        let hub = Self {
            nodes: RwLock::new(HashMap::new()),
            tokens: RwLock::new(HashMap::new()),
            conn_seq: AtomicU64::new(1),
            meta_seq: AtomicU64::new(1),
            public_traffic: std::sync::atomic::AtomicBool::new(true),
            started: now_secs(),
            frames,
        };
        for n in nodes {
            hub.upsert_node(n);
        }
        hub
    }

    pub fn set_public_traffic(&self, show: bool) {
        self.public_traffic.store(show, Ordering::Relaxed);
    }

    pub fn bump_meta(&self) {
        self.meta_seq.fetch_add(1, Ordering::Relaxed);
    }

    pub fn node_by_token(&self, token: &str) -> Option<i64> {
        self.tokens.read().get(token).copied()
    }

    /// Insert or replace node metadata, keeping live state.
    pub fn upsert_node(&self, node: Node) {
        self.bump_meta();
        let mut nodes = self.nodes.write();
        let mut tokens = self.tokens.write();
        tokens.retain(|_, id| *id != node.id);
        tokens.insert(node.token.clone(), node.id);
        match nodes.get_mut(&node.id) {
            Some(l) => {
                let old = &l.node;
                let t = &mut l.traffic;
                if (old.traffic_reset.as_str(), old.traffic_reset_day, old.traffic_reset_days)
                    != (node.traffic_reset.as_str(), node.traffic_reset_day, node.traffic_reset_days)
                    && t.period_at != 0
                {
                    let reset =
                        traffic::Reset::parse(&node.traffic_reset, node.traffic_reset_day, node.traffic_reset_days);
                    t.period_at = reset.adopt_start(t.period_at, now_secs());
                    t.dirty = true;
                }
                // Stopping persistence: follow the system counters of the current boot again.
                if old.traffic_persist != 0 && node.traffic_persist == 0 && t.has_base {
                    t.base = (t.acc.0 - t.rx as i64, t.acc.1 - t.tx as i64);
                    t.period_at = t.period_at.max(t.boot);
                    t.dirty = true;
                }
                l.node = node;
                l.dirty = true;
            }
            None => {
                nodes.insert(node.id, Live::new(node));
            }
        }
    }

    pub fn remove_node(&self, id: i64) -> Option<mpsc::Sender<ServerMsg>> {
        self.bump_meta();
        self.tokens.write().retain(|_, nid| *nid != id);
        self.nodes.write().remove(&id).and_then(|l| l.conn.map(|(_, tx)| tx))
    }

    /// Kick the current agent connection of a node (e.g. after a token reset).
    pub fn kick(&self, id: i64) -> Option<mpsc::Sender<ServerMsg>> {
        self.nodes.write().get_mut(&id).and_then(|l| l.conn.take().map(|(_, tx)| tx))
    }

    pub fn with<R>(&self, f: impl FnOnce(&HashMap<i64, Live>) -> R) -> R {
        f(&self.nodes.read())
    }

    pub fn node(&self, id: i64) -> Option<Node> {
        self.nodes.read().get(&id).map(|l| l.node.clone())
    }

    /// Register a new agent connection. Returns its id and the previous
    /// connection's sender, if one was replaced.
    pub fn attach(&self, id: i64, tx: mpsc::Sender<ServerMsg>) -> (u64, Option<mpsc::Sender<ServerMsg>>) {
        let conn_id = self.conn_seq.fetch_add(1, Ordering::Relaxed);
        let mut nodes = self.nodes.write();
        let Some(l) = nodes.get_mut(&id) else { return (conn_id, None) };
        let old = l.conn.replace((conn_id, tx)).map(|(_, t)| t);
        l.features.clear();
        if !l.online {
            l.online = true;
            l.status_since = now_secs();
        }
        l.dirty = true;
        (conn_id, old)
    }

    /// Returns true when this connection was the node's current one (node is now offline).
    pub fn detach(&self, id: i64, conn_id: u64) -> bool {
        let mut nodes = self.nodes.write();
        let Some(l) = nodes.get_mut(&id) else { return false };
        if l.conn.as_ref().map(|(c, _)| *c) != Some(conn_id) {
            return false;
        }
        l.conn = None;
        l.online = false;
        l.status_since = now_secs();
        l.dirty = true;
        if l.acc.n > 0 {
            l.close_minute(id);
        }
        true
    }

    /// Queue a message for a node's agent; false when it is not connected.
    pub fn send_to(&self, id: i64, msg: ServerMsg) -> bool {
        self.nodes.read().get(&id).and_then(|l| l.conn.as_ref()).is_some_and(|(_, tx)| tx.try_send(msg).is_ok())
    }

    pub fn set_region(&self, id: i64, region: Option<String>) {
        if let Some(l) = self.nodes.write().get_mut(&id)
            && l.region != region
        {
            l.region = region;
            self.meta_seq.fetch_add(1, Ordering::Relaxed);
        }
    }

    pub fn set_features(&self, id: i64, features: Vec<String>) {
        if let Some(l) = self.nodes.write().get_mut(&id) {
            l.features = features;
        }
    }

    /// Remember probe results for current latency and latency alerts.
    pub fn record_pings(&self, id: i64, results: &[PingResult]) {
        let mut nodes = self.nodes.write();
        let Some(l) = nodes.get_mut(&id) else { return };
        for p in results {
            let ring = l.pings.entry(p.task_id).or_default();
            ring.push_back((p.ts, p.rtt_us));
            while ring.front().is_some_and(|(ts, _)| p.ts - *ts > PING_RING_SECS) {
                ring.pop_front();
            }
        }
    }

    /// Forget probes of tasks that no longer exist.
    pub fn retain_pings(&self, known: &[i64]) {
        for l in self.nodes.write().values_mut() {
            l.pings.retain(|task, _| known.contains(task));
        }
    }

    pub fn set_upgrade(&self, id: i64, status: UpgradeStatus) {
        if let Some(l) = self.nodes.write().get_mut(&id) {
            l.upgrade = Some(status);
        }
    }

    pub fn senders(&self) -> Vec<(i64, mpsc::Sender<ServerMsg>)> {
        self.nodes.read().iter().filter_map(|(id, l)| l.conn.as_ref().map(|(_, t)| (*id, t.clone()))).collect()
    }

    /// Apply BasicInfo; returns the updated node when anything changed.
    pub fn update_info(&self, id: i64, info: &BasicInfo, agent_version: &str) -> Option<Node> {
        let mut nodes = self.nodes.write();
        let l = nodes.get_mut(&id)?;
        let n = &mut l.node;
        let changed = n.cpu_name != info.cpu_name
            || n.cpu_cores != info.cpu_cores as i64
            || n.arch != info.arch
            || n.os != info.os
            || n.kernel != info.kernel
            || n.virtualization != info.virtualization
            || n.mem_total != info.mem_total as i64
            || n.swap_total != info.swap_total as i64
            || n.disk_total != info.disk_total as i64
            || n.ipv4 != info.ipv4
            || n.ipv6 != info.ipv6
            || n.agent_version != agent_version
            || (n.boot_time - info.boot_time as i64).abs() > 60;
        if !changed {
            return None;
        }
        n.cpu_name = info.cpu_name.clone();
        n.cpu_cores = info.cpu_cores as i64;
        n.arch = info.arch.clone();
        n.os = info.os.clone();
        n.kernel = info.kernel.clone();
        n.virtualization = info.virtualization.clone();
        n.mem_total = info.mem_total as i64;
        n.swap_total = info.swap_total as i64;
        n.disk_total = info.disk_total as i64;
        n.ipv4 = info.ipv4.clone();
        n.ipv6 = info.ipv6.clone();
        n.agent_version = agent_version.to_string();
        n.boot_time = info.boot_time as i64;
        self.meta_seq.fetch_add(1, Ordering::Relaxed);
        Some(n.clone())
    }

    pub fn ingest(&self, id: i64, r: Report) {
        let now = now_secs();
        let mut nodes = self.nodes.write();
        let Some(l) = nodes.get_mut(&id) else { return };

        // Per-minute aggregate.
        let minute = now / 60 * 60;
        if l.acc.n > 0 && l.acc.minute != minute {
            l.close_minute(id);
        }
        l.acc.minute = minute;
        l.acc.add(&r);

        // Sample ring.
        l.ring.push_back(Sample {
            ts: now,
            cpu: r.cpu,
            mem: r.mem_used,
            swap: r.swap_used,
            disk: r.disk_used,
            net_rx: r.net_rx,
            net_tx: r.net_tx,
            load1: r.load1,
            tcp: r.tcp,
            udp: r.udp,
            procs: r.procs,
        });
        while l.ring.front().is_some_and(|s| s.ts < now - RING_SECS) {
            l.ring.pop_front();
        }

        // Traffic accounting from the since-boot counters.
        let persist = l.node.traffic_persist != 0;
        l.traffic.record(now, r.uptime, r.net_rx_total, r.net_tx_total, persist);

        l.last = Some(r);
        l.last_at = now;
        l.dirty = true;
    }

    /// Seed the per-minute history from the database after a restart (rows oldest first).
    pub fn backfill_minutes(&self, rows: &[MetricRow]) {
        let mut nodes = self.nodes.write();
        for r in rows {
            let Some(l) = nodes.get_mut(&r.node_id) else { continue };
            if l.minutes.back().is_none_or(|m| m.ts < r.ts) {
                l.minutes.push_back(MinuteSample::from(r));
                if l.minutes.len() > MINUTES_KEPT {
                    l.minutes.pop_front();
                }
            }
        }
    }

    /// Collect everything that should be persisted now.
    pub fn take_flush(&self) -> (Vec<MetricRow>, Vec<TrafficDelta>, Vec<Baseline>) {
        let now = now_secs();
        let minute = now / 60 * 60;
        let mut rows = Vec::new();
        let mut deltas = Vec::new();
        let mut bases = Vec::new();
        let mut nodes = self.nodes.write();
        for (id, l) in nodes.iter_mut() {
            if l.acc.n > 0 && l.acc.minute < minute {
                l.close_minute(*id);
            }
            rows.append(&mut l.rows);
            for (day, rx, tx) in l.traffic.pending.drain(..) {
                deltas.push(TrafficDelta { node_id: *id, day, rx, tx });
            }
            if l.traffic.dirty {
                l.traffic.dirty = false;
                let t = &l.traffic;
                bases.push(Baseline {
                    node_id: *id,
                    rx: t.rx as i64,
                    tx: t.tx as i64,
                    boot: if t.has_base { t.boot } else { 0 },
                    last_seen: (l.last_at > 0).then_some(l.last_at),
                    acc: t.acc,
                    base: t.base,
                    period_at: t.period_at,
                });
            }
        }
        (rows, deltas, bases)
    }

    /// Start a new traffic period for a node now, or at a scheduled reset time.
    pub fn reset_traffic(&self, id: i64, at: i64) -> bool {
        let mut nodes = self.nodes.write();
        let Some(l) = nodes.get_mut(&id) else { return false };
        l.traffic.start_period(at);
        l.dirty = true;
        true
    }

    /// Make the current period show `rx`/`tx`, e.g. to match the provider's figure.
    pub fn calibrate_traffic(&self, id: i64, rx: i64, tx: i64) -> bool {
        let mut nodes = self.nodes.write();
        let Some(l) = nodes.get_mut(&id) else { return false };
        let t = &mut l.traffic;
        t.base = (t.acc.0 - rx.max(0), t.acc.1 - tx.max(0));
        t.dirty = true;
        l.dirty = true;
        true
    }

    /// Start new periods for nodes whose reset schedule has come around.
    pub fn roll_periods(&self, now: i64) -> Vec<i64> {
        let mut rolled = Vec::new();
        let mut nodes = self.nodes.write();
        for (id, l) in nodes.iter_mut() {
            let n = &l.node;
            let reset = traffic::Reset::parse(&n.traffic_reset, n.traffic_reset_day, n.traffic_reset_days);
            // Nothing to reset before the first report has started a period.
            if l.traffic.period_at == 0 {
                continue;
            }
            if let Some(at) = reset.next_start(l.traffic.period_at, now) {
                l.traffic.start_period(at);
                l.dirty = true;
                rolled.push(*id);
            }
        }
        rolled
    }

    pub fn ring(&self, id: i64) -> Vec<Sample> {
        self.nodes.read().get(&id).map(|l| l.ring.iter().copied().collect()).unwrap_or_default()
    }

    fn frame(&self, full: bool, history: bool) -> Frame {
        let ts = chrono::Utc::now().timestamp_millis();
        let meta = self.meta_seq.load(Ordering::Relaxed);
        let public_traffic = self.public_traffic.load(Ordering::Relaxed);
        let started = full.then_some(self.started);
        let build = |live: &mut dyn Iterator<Item = &Live>| {
            // Build the guest view first. When traffic is public we can add
            // hidden nodes after encoding it, or share the encoded bytes.
            let mut visible = HashMap::with_capacity(live.size_hint().0);
            let mut admin = HashMap::new();
            for l in live {
                let uuid = l.node.uuid.as_str();
                if l.node.hidden == 0 {
                    visible.insert(uuid, live_node(l, public_traffic, history));
                }
                if !public_traffic || l.node.hidden != 0 {
                    admin.insert(uuid, live_node(l, true, history));
                }
            }
            let enc = |nodes: &HashMap<&str, LiveNode>| {
                let s = serde_json::to_string(&LiveFrame { kind: "live", full, ts, meta, started, nodes })
                    .unwrap_or_default();
                Utf8Bytes::from(s)
            };
            let public = enc(&visible);
            let admin = if !public_traffic {
                enc(&admin)
            } else if admin.is_empty() {
                public.clone()
            } else {
                visible.extend(admin);
                enc(&visible)
            };
            Frame { public, admin }
        };
        if full {
            // Full frames change nothing, so new connections do not hold up agent reports.
            return build(&mut self.nodes.read().values());
        }
        let mut nodes = self.nodes.write();
        build(&mut nodes.values_mut().filter_map(|l| std::mem::take(&mut l.dirty).then_some(&*l)))
    }

    /// Every node's current state, to resync a browser that fell behind.
    pub fn full_frame(&self) -> Frame {
        self.frame(true, false)
    }

    /// The first frame of a connection: the current state plus each node's recent samples.
    pub fn first_frame(&self) -> Frame {
        self.frame(true, true)
    }

    /// Called once per second: publish changes to every browser connection.
    pub fn tick(&self) {
        if self.frames.receiver_count() == 0 {
            return;
        }
        let f = self.frame(false, false);
        let _ = self.frames.send(Arc::new(f));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GB: u64 = 1 << 30;

    #[test]
    fn shared_frames_respect_node_and_traffic_visibility() {
        let hub = Hub::new(vec![Node { id: 1, uuid: "a".into(), ..Default::default() }]);
        let frame = hub.full_frame();
        assert_eq!(frame.public.as_ptr(), frame.admin.as_ptr());
        hub.upsert_node(Node { id: 2, uuid: "b".into(), hidden: 1, ..Default::default() });
        for show in [true, false] {
            hub.set_public_traffic(show);
            hub.nodes.write().values_mut().for_each(|l| l.dirty = true);
            for frame in [hub.first_frame(), hub.full_frame(), hub.frame(false, false)] {
                let public: serde_json::Value = serde_json::from_str(&frame.public).unwrap();
                let admin: serde_json::Value = serde_json::from_str(&frame.admin).unwrap();
                assert!(public["nodes"].get("b").is_none());
                assert!(admin["nodes"]["b"].is_object());
                assert!(admin["nodes"]["a"]["cycle_rx"].is_number());
                assert_eq!(public["nodes"]["a"]["cycle_rx"].is_number(), show);
            }
        }
    }

    #[test]
    fn first_frame_carries_recent_samples() {
        let hub = Hub::new(vec![Node { id: 1, uuid: "a".into(), ..Default::default() }]);
        let node = |f: Frame| serde_json::from_str::<serde_json::Value>(&f.public).unwrap()["nodes"]["a"].clone();
        let (tx, _rx) = mpsc::channel(1);
        let (conn, _) = hub.attach(1, tx);
        assert!(node(hub.first_frame()).get("history").is_none(), "nothing reported yet");

        hub.ingest(1, Report { cpu: 7.0, mem_used: GB, mem_total: 4 * GB, net_rx: 99, ..Default::default() });
        {
            // Two reports per second for 100 seconds, then the report above.
            let mut nodes = hub.nodes.write();
            let ring = &mut nodes.get_mut(&1).unwrap().ring;
            let last = ring.pop_back().unwrap();
            for i in 0..200i64 {
                ring.push_back(Sample { ts: last.ts - 100 + i / 2, net_rx: i as u64, ..last });
            }
            ring.push_back(last);
        }
        let h = node(hub.first_frame())["history"].clone();
        for k in ["cpu", "mem", "disk", "load", "rx", "tx"] {
            assert_eq!(h[k].as_array().unwrap().len(), HISTORY_POINTS, "{k}");
        }
        let rx: Vec<u64> = h["rx"].as_array().unwrap().iter().map(|v| v.as_u64().unwrap()).collect();
        assert_eq!(rx[HISTORY_POINTS - 3..], [197, 199, 99], "oldest first, the newest sample of each second");
        assert_eq!(
            (h["cpu"][0].as_f64(), h["mem"][0].as_f64(), h["disk"][0].as_f64()),
            (Some(7.0), Some(25.0), Some(0.0))
        );

        assert!(node(hub.full_frame()).get("history").is_none(), "only on connect");
        assert!(node(hub.frame(false, false)).get("history").is_none(), "only on connect");
        hub.detach(1, conn);
        assert!(node(hub.first_frame()).get("history").is_none(), "offline nodes draw no line");
    }

    #[test]
    fn first_report_counts_since_boot_traffic() {
        let mut t = TrafficState::default();
        t.record(10_000, 3_600, 5 * GB, 2 * GB, false);
        assert_eq!(t.period(), (5 * GB as i64, 2 * GB as i64), "matches the system counters");
        assert!(t.pending.is_empty(), "history of unknown days is not logged per day");
        assert_eq!(t.period_at, 10_000 - 3_600);

        t.record(10_060, 3_660, 5 * GB + 100, 2 * GB + 50, false);
        assert_eq!(t.period(), (5 * GB as i64 + 100, 2 * GB as i64 + 50));
        assert_eq!(t.pending.iter().map(|p| (p.1, p.2)).collect::<Vec<_>>(), vec![(100, 50)]);
    }

    #[test]
    fn reboot_follows_system_unless_persisting() {
        for persist in [false, true] {
            let mut t = TrafficState::default();
            t.record(10_000, 3_600, 1000, 500, persist);
            t.record(10_060, 3_660, 1100, 600, persist);
            // Rebooted: uptime and counters start over.
            t.record(20_000, 30, 40, 20, persist);
            let expect = if persist { (1140, 620) } else { (40, 20) };
            assert_eq!(t.period(), expect, "persist={persist}");
            assert_eq!(t.acc, (1140, 620), "the accumulator never goes backwards");
        }
    }

    #[test]
    fn reset_and_calibrate() {
        let mut t = TrafficState::default();
        t.record(10_000, 3_600, 1000, 500, true);
        t.start_period(10_500);
        assert_eq!(t.period(), (0, 0));
        t.record(10_560, 4_160, 1300, 700, true);
        assert_eq!(t.period(), (300, 200));
        assert_eq!(t.period_at, 10_500);
    }
}
