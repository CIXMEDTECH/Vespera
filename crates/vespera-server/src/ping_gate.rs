//! Keeps visitors from turning the latency test on home page cards into a flood of
//! probes: a node is measured at most once per cooldown, and each address gets a
//! limited number of tests a minute.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use serde::Serialize;

const NODE_COOLDOWN: Duration = Duration::from_secs(10);
const IP_WINDOW: Duration = Duration::from_secs(60);
const IP_MAX: u32 = 6;

/// A line of a test, before it has a result.
#[derive(Debug, Clone, Serialize)]
pub struct Row {
    pub id: i64,
    pub name: String,
}

/// What one test line came to.
#[derive(Debug, Clone, Serialize)]
pub struct Outcome {
    pub id: i64,
    /// `ok`, `failed`, `offline`, `unsupported` (agent too old) or `timeout`.
    pub status: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rtt_ms: Option<f64>,
}

/// A finished test, to answer with during the cooldown.
#[derive(Debug)]
pub struct Replay {
    pub rows: Vec<Row>,
    pub results: Vec<Outcome>,
}

#[derive(Debug)]
pub enum Claim {
    /// Go ahead and measure.
    Run,
    /// Measured a moment ago: answer with this.
    Replay(Arc<Replay>),
    /// Being measured right now, or this address has had enough.
    Refused,
}

struct Slot {
    started: Instant,
    last: Option<Arc<Replay>>,
}

#[derive(Default)]
pub struct PingGate {
    nodes: Mutex<HashMap<i64, Slot>>,
    ips: Mutex<HashMap<String, (u32, Instant)>>,
}

impl PingGate {
    pub fn claim(&self, node_id: i64, ip: &str, now: Instant) -> Claim {
        {
            let mut ips = self.ips.lock();
            ips.retain(|_, (_, start)| now.duration_since(*start) < IP_WINDOW);
            let (count, _) = ips.entry(ip.to_string()).or_insert((0, now));
            if *count >= IP_MAX {
                return Claim::Refused;
            }
            *count += 1;
        }
        let mut nodes = self.nodes.lock();
        match nodes.get(&node_id) {
            Some(slot) if now.duration_since(slot.started) < NODE_COOLDOWN => {
                slot.last.clone().map_or(Claim::Refused, Claim::Replay)
            }
            _ => {
                nodes.insert(node_id, Slot { started: now, last: None });
                Claim::Run
            }
        }
    }

    /// Remember a finished test for the rest of the cooldown.
    pub fn finish(&self, node_id: i64, replay: Replay) {
        if let Some(slot) = self.nodes.lock().get_mut(&node_id) {
            slot.last = Some(Arc::new(replay));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn replay() -> Replay {
        Replay { rows: vec![], results: vec![] }
    }

    #[test]
    fn a_node_is_measured_once_per_cooldown() {
        let gate = PingGate::default();
        let t = Instant::now();
        assert!(matches!(gate.claim(1, "a", t), Claim::Run));
        assert!(matches!(gate.claim(1, "b", t), Claim::Refused), "still running");
        gate.finish(1, replay());
        assert!(matches!(gate.claim(1, "b", t + Duration::from_secs(5)), Claim::Replay(_)));
        assert!(matches!(gate.claim(2, "b", t), Claim::Run), "other nodes are not held up");
        assert!(matches!(gate.claim(1, "b", t + NODE_COOLDOWN), Claim::Run));
    }

    #[test]
    fn an_address_is_limited_per_window() {
        let gate = PingGate::default();
        let t = Instant::now();
        for node in 0..IP_MAX as i64 {
            assert!(matches!(gate.claim(node, "a", t), Claim::Run));
        }
        assert!(matches!(gate.claim(99, "a", t), Claim::Refused));
        assert!(matches!(gate.claim(99, "b", t), Claim::Run), "others are not affected");
        assert!(matches!(gate.claim(100, "a", t + IP_WINDOW), Claim::Run));
    }
}
