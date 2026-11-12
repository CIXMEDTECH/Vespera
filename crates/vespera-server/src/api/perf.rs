//! Performance page: what the process is doing right now, and CPU profiles sampled
//! on request. Go's pprof has no twin in Rust, so this covers the part that matters
//! in practice: where the CPU time goes.

use std::time::Duration;

use axum::Json;
use axum::extract::{Query, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::auth::{AdminUser, ClientIp};
use crate::db::models;
use crate::db::now;
use crate::error::{ApiError, ApiResult};
use crate::state::St;

const MIN_SECS: u64 = 1;
const MAX_SECS: u64 = 30;
const DEFAULT_SECS: u64 = 10;
/// Samples a second; off the round numbers so periodic work is not always or never hit.
const FREQUENCY_HZ: i32 = 99;

/// One profile at a time: the sampler is process-wide.
static SAMPLING: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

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

/// Why CPU profiles cannot be taken here, if so.
fn profiler_unavailable() -> Option<&'static str> {
    if cfg!(not(all(feature = "profiling", unix))) {
        return Some("this build has no profiler");
    }
    None
}

pub async fn summary(State(st): State<St>, _u: AdminUser) -> Json<Value> {
    let (rss, virt, fds) = process_stats();
    let rt = tokio::runtime::Handle::current().metrics();
    let (nodes, online) = st.hub.with(|m| (m.len(), m.values().filter(|l| l.online).count()));
    let mon = st.mon();
    let unavailable = profiler_unavailable();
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
        "cpu_profile": {
            "available": unavailable.is_none(),
            "reason": unavailable,
            "busy": SAMPLING.try_lock().is_err(),
            "min_s": MIN_SECS, "max_s": MAX_SECS, "default_s": DEFAULT_SECS,
        },
    }))
}

#[derive(Deserialize)]
pub struct CpuQuery {
    seconds: Option<u64>,
    /// `flamegraph` (an SVG to look at) or `pprof` (gzipped protobuf for `go tool pprof` and friends).
    format: Option<String>,
}

/// Sample the whole process for a few seconds and hand back the profile.
pub async fn cpu(
    State(st): State<St>,
    _u: AdminUser,
    ClientIp(ip): ClientIp,
    Query(q): Query<CpuQuery>,
) -> ApiResult<Response> {
    let seconds = q.seconds.unwrap_or(DEFAULT_SECS);
    if !(MIN_SECS..=MAX_SECS).contains(&seconds) {
        return Err(ApiError::bad_request(format!("seconds must be between {MIN_SECS} and {MAX_SECS}")));
    }
    let flame = match q.format.as_deref().unwrap_or("flamegraph") {
        "flamegraph" => true,
        "pprof" => false,
        _ => return Err(ApiError::bad_request("format must be flamegraph or pprof")),
    };
    if let Some(reason) = profiler_unavailable() {
        return Err(ApiError::new(StatusCode::NOT_IMPLEMENTED, reason));
    }
    // No queueing: a second request would only measure the first one's bookkeeping.
    let Ok(_one) = SAMPLING.try_lock() else {
        return Err(ApiError::new(StatusCode::CONFLICT, "a profile is already being taken"));
    };
    models::audit(&st.meta.pool, "cpu_profile", &format!("{seconds}s"), &ip).await;
    let data = sample(Duration::from_secs(seconds), flame).await.map_err(|e| {
        tracing::warn!("CPU profile failed: {e:#}");
        ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, format!("profiling failed: {e:#}"))
    })?;
    let (mime, name) =
        if flame { ("image/svg+xml", "vespera-cpu.svg") } else { ("application/octet-stream", "vespera-cpu.pb.gz") };
    Ok((
        [
            (header::CONTENT_TYPE, mime.to_string()),
            (header::CACHE_CONTROL, "no-store".to_string()),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_string()),
            (header::CONTENT_DISPOSITION, format!("attachment; filename=\"{name}\"")),
        ],
        data,
    )
        .into_response())
}

/// Dropping the future (the browser went away) stops the sampler with it.
#[cfg(all(feature = "profiling", unix))]
async fn sample(length: Duration, flame: bool) -> anyhow::Result<Vec<u8>> {
    use anyhow::Context;
    let guard = pprof::ProfilerGuardBuilder::default().frequency(FREQUENCY_HZ).build().context("start the sampler")?;
    tokio::time::sleep(length).await;
    // Resolving symbols walks the binary; keep it off the async threads.
    tokio::task::spawn_blocking(move || {
        let report = guard.report().build().context("build the report")?;
        let mut out = Vec::new();
        if flame {
            report.flamegraph(&mut out).context("draw the flame graph")?;
        } else {
            use pprof::protos::Message;
            use std::io::Write;
            let profile = report.pprof().context("encode the profile")?;
            let mut gz = flate2::write::GzEncoder::new(&mut out, flate2::Compression::default());
            gz.write_all(&profile.encode_to_vec())?;
            gz.finish()?;
        }
        Ok(out)
    })
    .await?
}

#[cfg(not(all(feature = "profiling", unix)))]
async fn sample(_length: Duration, _flame: bool) -> anyhow::Result<Vec<u8>> {
    let _ = FREQUENCY_HZ;
    anyhow::bail!("this build has no profiler")
}
