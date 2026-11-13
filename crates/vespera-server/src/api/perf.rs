//! Performance page: what the panel's own process is doing right now.

use axum::Json;
use axum::extract::State;
use serde_json::{Value, json};

use crate::auth::AdminUser;
use crate::db::now;
use crate::state::St;

/// (resident memory, virtual memory) in bytes and open file descriptors, where the
/// system says.
fn process_stats() -> (Option<u64>, Option<u64>, Option<usize>) {
    #[cfg(target_os = "linux")]
    {
        let statm = std::fs::read_to_string("/proc/self/statm").unwrap_or_default();
        let mut pages = statm.split_whitespace().map(|v| v.parse::<u64>().ok());
        // Static musl builds have no sysconf worth asking; pages are 4 KiB on every target we ship.
        let page = 4096;
        let virt = pages.next().flatten().map(|p| p * page);
        let rss = pages.next().flatten().map(|p| p * page);
        let fds = std::fs::read_dir("/proc/self/fd").ok().map(|d| d.count().saturating_sub(1));
        (rss, virt, fds)
    }
    #[cfg(not(target_os = "linux"))]
    {
        (None, None, None)
    }
}

fn pool_json(pool: &sqlx::AnyPool) -> Value {
    let (size, idle) = (pool.size() as usize, pool.num_idle());
    json!({"size": size, "idle": idle, "busy": size.saturating_sub(idle), "max": pool.options().get_max_connections()})
}

pub async fn summary(State(st): State<St>, _u: AdminUser) -> Json<Value> {
    let (rss, virt, fds) = process_stats();
    let rt = tokio::runtime::Handle::current().metrics();
    let (nodes, online) = st.hub.with(|m| (m.len(), m.values().filter(|l| l.online).count()));
    let mon = st.mon();
    Json(json!({
        "ts": now(),
        "uptime_s": now() - st.started_at,
        "process": {
            "rss": rss, "virt": virt, "fds": fds,
            "threads": std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1),
            "os": std::env::consts::OS, "arch": std::env::consts::ARCH,
        },
        "runtime": {
            "workers": rt.num_workers(),
            "tasks": rt.num_alive_tasks(),
            "queued": rt.global_queue_depth(),
        },
        "db": {
            "meta": pool_json(&st.meta.pool),
            "mon": if st.mon_is_meta() { Value::Null } else { pool_json(&mon.pool) },
            "mon_kind": crate::api::admin::kind_name(mon.kind),
        },
        "hub": {
            "nodes": nodes, "online": online,
            "agents": st.hub.senders().len(),
            "browsers": st.hub.frames.receiver_count(),
        },
        "queues": {
            "writer": {"len": st.writer.backlog(), "max": 4096},
            "alerts": {"len": st.alerts.max_capacity() - st.alerts.capacity(), "max": st.alerts.max_capacity()},
            "geoip": {"len": st.geoip.backlog(), "max": 1024},
        },
        "plugins": st.plugins.stats(),
    }))
}
