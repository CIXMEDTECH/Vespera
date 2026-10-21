//! Periodic rollups (1m -> 15m -> 1h, raw ping -> hourly) and retention.

use std::time::Duration;

use anyhow::Result;
use sqlx::Executor;

use super::{Db, Kind, now};

pub const RES_1M: i64 = 60;
pub const RES_15M: i64 = 900;
pub const RES_1H: i64 = 3600;

const KEEP_1M: i64 = 2 * 86400;
const KEEP_15M: i64 = 31 * 86400;
const KEEP_1H: i64 = 400 * 86400;
const KEEP_PING_RAW: i64 = 7 * 86400;
const KEEP_PING_HOURLY: i64 = 400 * 86400;
const KEEP_SSH: i64 = 180 * 86400;
const KEEP_SSH_FAIL: i64 = 90 * 86400;
const KEEP_AUDIT: i64 = 180 * 86400;
const KEEP_TRAFFIC_DAYS: i64 = 800;

pub fn spawn(db: Db) {
    tokio::spawn(async move {
        // Let the first minute rows land before compacting.
        tokio::time::sleep(Duration::from_secs(90)).await;
        let mut tick = tokio::time::interval(Duration::from_secs(600));
        let mut runs: u64 = 0;
        loop {
            tick.tick().await;
            if let Err(e) = compact(&db).await {
                tracing::error!("compaction failed: {e:#}");
            }
            runs += 1;
            if db.kind == Kind::Sqlite && runs % 144 == 1 {
                let _ = db.pool.execute("PRAGMA optimize").await;
            }
        }
    });
}

pub async fn compact(db: &Db) -> Result<()> {
    let t = now();
    rollup(db, RES_15M, t - 2 * 3600, t).await?;
    rollup(db, RES_1H, t - 3 * 3600, t).await?;
    ping_hourly(db, t - 3 * 3600, t).await?;

    let p = &db.pool;
    sqlx::query("DELETE FROM metrics WHERE res = $1 AND ts < $2").bind(RES_1M).bind(t - KEEP_1M).execute(p).await?;
    sqlx::query("DELETE FROM metrics WHERE res = $1 AND ts < $2").bind(RES_15M).bind(t - KEEP_15M).execute(p).await?;
    sqlx::query("DELETE FROM metrics WHERE res = $1 AND ts < $2").bind(RES_1H).bind(t - KEEP_1H).execute(p).await?;
    sqlx::query("DELETE FROM ping_records WHERE ts < $1").bind(t - KEEP_PING_RAW).execute(p).await?;
    sqlx::query("DELETE FROM ping_hourly WHERE ts < $1").bind(t - KEEP_PING_HOURLY).execute(p).await?;
    sqlx::query("DELETE FROM ssh_events WHERE ts < $1").bind(t - KEEP_SSH).execute(p).await?;
    sqlx::query("DELETE FROM ssh_fail_stats WHERE window_start < $1").bind(t - KEEP_SSH_FAIL).execute(p).await?;
    sqlx::query("DELETE FROM audit_logs WHERE ts < $1").bind(t - KEEP_AUDIT).execute(p).await?;
    sqlx::query("DELETE FROM sessions WHERE expires_at < $1").bind(t).execute(p).await?;
    let old_day = crate::hub::traffic::day_of(t - KEEP_TRAFFIC_DAYS * 86400);
    sqlx::query("DELETE FROM traffic_daily WHERE day < $1").bind(old_day).execute(p).await?;
    Ok(())
}

/// Re-aggregate completed `res`-sized buckets in `[from, to)` from 1-minute rows.
async fn rollup(db: &Db, res: i64, from: i64, to: i64) -> Result<()> {
    let from = from / res * res;
    let to = to / res * res;
    sqlx::query(
        "INSERT INTO metrics (node_id, res, ts, cpu, cpu_max, mem, swap, disk, net_rx, net_tx, load1, tcp, udp, procs, samples) \
         SELECT node_id, $1, (ts / $1) * $1 AS bts, CAST(AVG(cpu) AS DOUBLE PRECISION), MAX(cpu_max), \
         CAST(AVG(mem) AS BIGINT), CAST(AVG(swap) AS BIGINT), CAST(AVG(disk) AS BIGINT), CAST(AVG(net_rx) AS BIGINT), \
         CAST(AVG(net_tx) AS BIGINT), CAST(AVG(load1) AS DOUBLE PRECISION), CAST(AVG(tcp) AS BIGINT), \
         CAST(AVG(udp) AS BIGINT), CAST(AVG(procs) AS BIGINT), CAST(SUM(samples) AS BIGINT) \
         FROM metrics WHERE res = $2 AND ts >= $3 AND ts < $4 GROUP BY node_id, bts \
         ON CONFLICT (node_id, res, ts) DO UPDATE SET cpu=excluded.cpu, cpu_max=excluded.cpu_max, mem=excluded.mem, \
         swap=excluded.swap, disk=excluded.disk, net_rx=excluded.net_rx, net_tx=excluded.net_tx, load1=excluded.load1, \
         tcp=excluded.tcp, udp=excluded.udp, procs=excluded.procs, samples=excluded.samples",
    )
    .bind(res)
    .bind(RES_1M)
    .bind(from)
    .bind(to)
    .execute(&db.pool)
    .await?;
    Ok(())
}

async fn ping_hourly(db: &Db, from: i64, to: i64) -> Result<()> {
    let from = from / 3600 * 3600;
    let to = to / 3600 * 3600;
    sqlx::query(
        "INSERT INTO ping_hourly (node_id, task_id, ts, avg_us, ok, total) \
         SELECT node_id, task_id, (ts / 3600) * 3600 AS bts, CAST(AVG(rtt_us) AS DOUBLE PRECISION), COUNT(rtt_us), COUNT(*) \
         FROM ping_records WHERE ts >= $1 AND ts < $2 GROUP BY node_id, task_id, bts \
         ON CONFLICT (node_id, task_id, ts) DO UPDATE SET avg_us=excluded.avg_us, ok=excluded.ok, total=excluded.total",
    )
    .bind(from)
    .bind(to)
    .execute(&db.pool)
    .await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::writer::{MetricRow, Writer};

    /// Runs against SQLite by default; set VESPERA_TEST_DATABASE_URL to test PostgreSQL.
    #[tokio::test]
    async fn rollups_from_minute_rows() {
        let dir = std::env::temp_dir().join(format!("vespera-compact-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let url = std::env::var("VESPERA_TEST_DATABASE_URL")
            .unwrap_or_else(|_| format!("sqlite://{}/t.db?mode=rwc", dir.display()));
        let db = Db::connect(&url).await.unwrap();
        sqlx::query("DELETE FROM metrics WHERE node_id = 7").execute(&db.pool).await.unwrap();

        // One full hour of minute rows ending at the last hour boundary; cpu = minute index.
        let base = now() / 3600 * 3600 - 3600;
        let rows: Vec<MetricRow> = (0..60)
            .map(|i| MetricRow {
                node_id: 7,
                res: RES_1M,
                ts: base + i * 60,
                cpu: i as f64,
                cpu_max: i as f64 + 1.0,
                mem: 100,
                swap: 0,
                disk: 0,
                net_rx: 10,
                net_tx: 20,
                load1: 1.0,
                tcp: 1,
                udp: 1,
                procs: 1,
                samples: 60,
            })
            .collect();
        let writer = Writer::spawn(db.pool.clone());
        writer.send(crate::db::writer::WriteOp::Metrics(rows));
        writer.barrier().await;

        compact(&db).await.unwrap();
        compact(&db).await.unwrap(); // idempotent

        let got: Vec<(i64, i64, f64, f64, i64, i64)> = sqlx::query_as(
            "SELECT res, ts, cpu, cpu_max, mem, samples FROM metrics WHERE node_id = 7 AND res <> 60 ORDER BY res, ts",
        )
        .fetch_all(&db.pool)
        .await
        .unwrap();
        assert_eq!(got.len(), 5, "{got:?}");
        assert_eq!(got[0], (RES_15M, base, 7.0, 15.0, 100, 900));
        assert_eq!(got[3], (RES_15M, base + 2700, 52.0, 60.0, 100, 900));
        assert_eq!(got[4], (RES_1H, base, 29.5, 60.0, 100, 3600));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
