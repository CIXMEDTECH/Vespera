//! Periodic rollups (1m -> 15m -> 1h, raw ping -> hourly) and retention.

use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use serde::{Deserialize, Serialize};
use sqlx::Executor;

use super::{Db, Kind, MonDb, now};

pub const RES_1M: i64 = 60;
pub const RES_15M: i64 = 900;
pub const RES_1H: i64 = 3600;

/// How long each kind of data is kept, in days.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Retention {
    pub metrics_1m: i64,
    pub metrics_15m: i64,
    pub metrics_1h: i64,
    pub ping_raw: i64,
    pub ping_hourly: i64,
    pub ssh: i64,
    pub traffic: i64,
    pub audit: i64,
}

impl Default for Retention {
    fn default() -> Self {
        Self {
            metrics_1m: 2,
            metrics_15m: 31,
            metrics_1h: 400,
            ping_raw: 7,
            ping_hourly: 400,
            ssh: 180,
            traffic: 800,
            audit: 180,
        }
    }
}

impl Retention {
    /// Clamp every value into a sane range.
    pub fn normalized(mut self) -> Self {
        let clamp = |v: &mut i64, lo: i64, hi: i64| *v = (*v).clamp(lo, hi);
        clamp(&mut self.metrics_1m, 1, 30);
        clamp(&mut self.metrics_15m, 1, 365);
        clamp(&mut self.metrics_1h, 1, 3650);
        clamp(&mut self.ping_raw, 1, 90);
        clamp(&mut self.ping_hourly, 1, 3650);
        clamp(&mut self.ssh, 1, 3650);
        // Traffic history backs billing cycles: keep at least two months.
        clamp(&mut self.traffic, 62, 3650);
        clamp(&mut self.audit, 1, 3650);
        self
    }

    /// Seconds a metrics resolution is kept for.
    pub fn metrics_secs(&self, res: i64) -> i64 {
        86400
            * match res {
                RES_1M => self.metrics_1m,
                RES_15M => self.metrics_15m,
                _ => self.metrics_1h,
            }
    }
}

pub fn spawn(meta: Db, mon: Arc<MonDb>, retention: impl Fn() -> Retention + Send + 'static) {
    tokio::spawn(async move {
        // Let the first minute rows land before compacting.
        tokio::time::sleep(Duration::from_secs(90)).await;
        let mut tick = tokio::time::interval(Duration::from_secs(600));
        let mut runs: u64 = 0;
        loop {
            tick.tick().await;
            let r = retention();
            let db = mon.get();
            if let Err(e) = compact(&db, &r).await {
                tracing::error!("compaction failed: {e:#}");
            }
            if let Err(e) = prune_meta(&meta, &r).await {
                tracing::error!("pruning failed: {e:#}");
            }
            runs += 1;
            if runs % 144 == 1 {
                for d in [&meta, &db] {
                    if d.kind == Kind::Sqlite {
                        let _ = d.pool.execute("PRAGMA optimize").await;
                    }
                }
            }
        }
    });
}

/// Rollups and retention for the monitoring store.
pub async fn compact(db: &Db, r: &Retention) -> Result<()> {
    let t = now();
    rollup(db, RES_15M, t - 2 * 3600, t).await?;
    rollup(db, RES_1H, t - 3 * 3600, t).await?;
    ping_hourly(db, t - 3 * 3600, t).await?;

    let p = &db.pool;
    let day = 86400;
    for res in [RES_1M, RES_15M, RES_1H] {
        sqlx::query("DELETE FROM metrics WHERE res = $1 AND ts < $2")
            .bind(res)
            .bind(t - r.metrics_secs(res))
            .execute(p)
            .await?;
    }
    sqlx::query("DELETE FROM ping_records WHERE ts < $1").bind(t - r.ping_raw * day).execute(p).await?;
    sqlx::query("DELETE FROM ping_hourly WHERE ts < $1").bind(t - r.ping_hourly * day).execute(p).await?;
    sqlx::query("DELETE FROM ssh_events WHERE ts < $1").bind(t - r.ssh * day).execute(p).await?;
    sqlx::query("DELETE FROM ssh_fail_stats WHERE window_start < $1").bind(t - r.ssh * day).execute(p).await?;
    let old_day = crate::hub::traffic::day_of(t - r.traffic * day);
    sqlx::query("DELETE FROM traffic_daily WHERE day < $1").bind(old_day).execute(p).await?;
    Ok(())
}

/// Retention for the metadata store.
pub async fn prune_meta(meta: &Db, r: &Retention) -> Result<()> {
    let t = now();
    sqlx::query("DELETE FROM audit_logs WHERE ts < $1").bind(t - r.audit * 86400).execute(&meta.pool).await?;
    sqlx::query("DELETE FROM sessions WHERE expires_at < $1").bind(t).execute(&meta.pool).await?;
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
        let _lock = crate::db::TEST_DB_LOCK.lock().await;
        let dir = std::env::temp_dir().join(format!("vespera-compact-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let url = std::env::var("VESPERA_TEST_DATABASE_URL")
            .unwrap_or_else(|_| format!("sqlite://{}/t.db?mode=rwc", dir.display()));
        let db = Db::connect_mon(&url).await.unwrap();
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
        let writer = Writer::spawn(db.pool.clone(), Arc::new(MonDb::new(db.clone())));
        writer.send(crate::db::writer::WriteOp::Metrics(rows));
        writer.barrier().await;

        let r = Retention::default();
        compact(&db, &r).await.unwrap();
        compact(&db, &r).await.unwrap(); // idempotent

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

        // Shorter retention drops the older 15-minute rows on the next pass.
        let short = Retention { metrics_15m: 1, ..r };
        sqlx::query("UPDATE metrics SET ts = ts - 2 * 86400 WHERE node_id = 7 AND res = $1")
            .bind(RES_15M)
            .execute(&db.pool)
            .await
            .unwrap();
        compact(&db, &short).await.unwrap();
        let n: i64 = sqlx::query_scalar(
            "SELECT CAST(COUNT(*) AS BIGINT) FROM metrics WHERE node_id = 7 AND res = $1 AND ts < $2",
        )
        .bind(RES_15M)
        .bind(base - 86400)
        .fetch_one(&db.pool)
        .await
        .unwrap();
        assert_eq!(n, 0);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
