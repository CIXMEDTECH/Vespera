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
use vespera_proto::{BasicInfo, Report, ServerMsg};

use crate::db::compact::RES_1M;
use crate::db::models::Node;
use crate::db::writer::{Baseline, MetricRow, TrafficDelta};

/// How long raw samples are kept in memory.
pub const RING_SECS: i64 = 600;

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

#[derive(Default)]
struct TrafficState {
    has_base: bool,
    rx: u64,
    tx: u64,
    boot: i64,
    pending: Vec<(i64, i64, i64)>,
    dirty: bool,
}

pub struct Live {
    pub node: Node,
    pub conn: Option<(u64, mpsc::Sender<ServerMsg>)>,
    pub online: bool,
    pub status_since: i64,
    pub last: Option<Report>,
    pub last_at: i64,
    pub ring: VecDeque<Sample>,
    /// Traffic in the current billing cycle (rx, tx), flushed part.
    pub cycle: (i64, i64),
    /// Traffic received since the last flush (rx, tx).
    pub cycle_pending: (i64, i64),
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
            cycle: (0, 0),
            cycle_pending: (0, 0),
            features: Vec::new(),
            upgrade: None,
            region: None,
            acc: MinuteAcc::default(),
            rows: Vec::new(),
            traffic,
            dirty: true,
        }
    }

    pub fn cycle_traffic(&self) -> (i64, i64) {
        (self.cycle.0 + self.cycle_pending.0, self.cycle.1 + self.cycle_pending.1)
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

#[derive(Serialize)]
struct LiveNode {
    online: bool,
    since: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    r: Option<LiveReport>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cycle_rx: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    cycle_tx: Option<i64>,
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
    nodes: HashMap<&'a str, LiveNode>,
}

fn live_node(l: &Live, traffic: bool) -> LiveNode {
    let (cycle_rx, cycle_tx) = l.cycle_traffic();
    LiveNode {
        online: l.online,
        since: l.status_since,
        r: l.last.filter(|_| l.online).map(|r| LiveReport {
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
            let row = l.acc.take(id);
            l.rows.push(row);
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
            let row = l.acc.take(id);
            l.rows.push(row);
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
        let boot = now - r.uptime as i64;
        let t = &mut l.traffic;
        if !t.has_base {
            t.has_base = true;
        } else {
            let same_boot = (boot - t.boot).abs() < 300;
            let (drx, dtx) = if same_boot {
                (r.net_rx_total.saturating_sub(t.rx), r.net_tx_total.saturating_sub(t.tx))
            } else {
                (r.net_rx_total, r.net_tx_total)
            };
            if drx > 0 || dtx > 0 {
                let day = traffic::day_of(now);
                match t.pending.iter_mut().find(|p| p.0 == day) {
                    Some(p) => {
                        p.1 += drx as i64;
                        p.2 += dtx as i64;
                    }
                    None => t.pending.push((day, drx as i64, dtx as i64)),
                }
                l.cycle_pending.0 += drx as i64;
                l.cycle_pending.1 += dtx as i64;
            }
        }
        t.rx = r.net_rx_total;
        t.tx = r.net_tx_total;
        t.boot = boot;
        t.dirty = true;

        l.last = Some(r);
        l.last_at = now;
        l.dirty = true;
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
                let row = l.acc.take(*id);
                l.rows.push(row);
            }
            rows.append(&mut l.rows);
            for (day, rx, tx) in l.traffic.pending.drain(..) {
                deltas.push(TrafficDelta { node_id: *id, day, rx, tx });
            }
            // Move pending cycle traffic into the flushed part; it is about to be in the DB.
            l.cycle.0 += l.cycle_pending.0;
            l.cycle.1 += l.cycle_pending.1;
            l.cycle_pending = (0, 0);
            if l.traffic.dirty {
                l.traffic.dirty = false;
                bases.push(Baseline {
                    node_id: *id,
                    rx: l.traffic.rx as i64,
                    tx: l.traffic.tx as i64,
                    boot: l.traffic.boot,
                    last_seen: l.last_at,
                });
            }
        }
        (rows, deltas, bases)
    }

    /// Replace the flushed cycle traffic with values recomputed from the database.
    pub fn set_cycle(&self, id: i64, rx: i64, tx: i64) {
        if let Some(l) = self.nodes.write().get_mut(&id) {
            l.cycle = (rx, tx);
        }
    }

    pub fn ring(&self, id: i64) -> Vec<Sample> {
        self.nodes.read().get(&id).map(|l| l.ring.iter().copied().collect()).unwrap_or_default()
    }

    fn frame(&self, full: bool) -> Frame {
        let ts = chrono::Utc::now().timestamp_millis();
        let meta = self.meta_seq.load(Ordering::Relaxed);
        let mut nodes = self.nodes.write();
        let mut public = HashMap::new();
        let mut admin = HashMap::new();
        let public_traffic = self.public_traffic.load(Ordering::Relaxed);
        for l in nodes.values_mut() {
            if !full && !l.dirty {
                continue;
            }
            if !full {
                l.dirty = false;
            }
            let uuid = l.node.uuid.as_str();
            if l.node.hidden == 0 {
                public.insert(uuid, live_node(l, public_traffic));
            }
            admin.insert(uuid, live_node(l, true));
        }
        let started = full.then_some(self.started);
        let enc = |nodes| {
            let s =
                serde_json::to_string(&LiveFrame { kind: "live", full, ts, meta, started, nodes }).unwrap_or_default();
            Utf8Bytes::from(s)
        };
        Frame { public: enc(public), admin: enc(admin) }
    }

    pub fn full_frame(&self) -> Frame {
        self.frame(true)
    }

    /// Called once per second: publish changes to every browser connection.
    pub fn tick(&self) {
        if self.frames.receiver_count() == 0 {
            return;
        }
        let f = self.frame(false);
        let _ = self.frames.send(Arc::new(f));
    }
}
