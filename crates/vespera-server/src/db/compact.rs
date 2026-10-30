//! Periodic rollups (1m -> 5m / 15m / 1h -> 1d, raw ping -> 15m / hourly) and retention.

use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use serde::{Deserialize, Serialize};
use sqlx::Executor;

use super::{Db, Kind, MonDb, now};

pub const RES_1M: i64 = 60;
pub const RES_5M: i64 = 300;
pub const RES_15M: i64 = 900;
pub const RES_1H: i64 = 3600;
pub const RES_1D: i64 = 86400;

/// Metric resolutions, finest first.
pub const METRIC_RES: [i64; 5] = [RES_1M, RES_5M, RES_15M, RES_1H, RES_1D];

/// How long each kind of data is kept, in days. 0 turns a rollup tier off
/// (minute metrics and raw pings are the sources of the others and stay on).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Retention {
    pub metrics_1m: i64,
    pub metrics_5m: i64,
    pub metrics_15m: i64,
    pub metrics_1h: i64,
    pub metrics_1d: i64,
    pub ping_raw: i64,
    pub ping_15m: i64,
    pub ping_hourly: i64,
    pub ssh: i64,
    pub traffic: i64,
    pub audit: i64,
}

impl Default for Retention {
    fn default() -> Self {
        Self {
            metrics_1m: 2,
            metrics_5m: 7,
            metrics_15m: 31,
            metrics_1h: 400,
            metrics_1d: 1825,
            ping_raw: 7,
            ping_15m: 31,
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
        clamp(&mut self.metrics_5m, 0, 90);
        clamp(&mut self.metrics_15m, 0, 365);
        clamp(&mut self.metrics_1h, 0, 3650);
        clamp(&mut self.metrics_1d, 0, 3650);
        clamp(&mut self.ping_raw, 1, 90);
        clamp(&mut self.ping_15m, 0, 365);
        clamp(&mut self.ping_hourly, 0, 3650);
        clamp(&mut self.ssh, 1, 3650);
        // Traffic history backs billing cycles: keep at least two months.
        clamp(&mut self.traffic, 62, 3650);
        clamp(&mut self.audit, 1, 3650);
        self
    }

    /// Seconds a metrics resolution is kept for (0 when it is off).
    pub fn metrics_secs(&self, res: i64) -> i64 {
        86400
            * match res {
                RES_1M => self.metrics_1m,
                RES_5M => self.metrics_5m,
                RES_15M => self.metrics_15m,
                RES_1H => self.metrics_1h,
                _ => self.metrics_1d,
            }
    }

    /// Days of metric history kept at any resolution.
    pub fn metrics_days(&self) -> i64 {
        METRIC_RES.iter().map(|&r| self.metrics_secs(r) / 86400).max().unwrap_or(0)
    }

    /// Seconds latency data of a resolution is kept for (`0` = raw probes).
    pub fn ping_secs(&self, res: i64) -> i64 {
        86400
            * match res {
                0 => self.ping_raw,
                RES_15M => self.ping_15m,
                _ => self.ping_hourly,
            }
    }
}

/// The resolution to read for a chart of the last `back` seconds with
/// `bucket`-sized points: the coarsest kept tier no coarser than a bucket that
/// still covers the range, else the finest one covering it, else the one kept
/// longest. `kept` lists (resolution, seconds kept), finest first.
pub fn pick_res(kept: &[(i64, i64)], back: i64, bucket: i64) -> i64 {
    let on: Vec<(i64, i64)> = kept.iter().copied().filter(|&(_, k)| k > 0).collect();
    let covering: Vec<i64> = on.iter().filter(|&&(_, k)| k >= back).map(|&(r, _)| r).collect();
    covering
        .iter()
        .copied()
        .filter(|&r| r <= bucket)
        .max()
        .or_else(|| covering.first().copied())
        .or_else(|| on.iter().max_by_key(|&&(r, k)| (k, r)).map(|&(r, _)| r))
        .unwrap_or(kept.first().map(|&(r, _)| r).unwrap_or(0))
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
    for (res, window) in [(RES_5M, 2 * 3600), (RES_15M, 2 * 3600), (RES_1H, 3 * 3600)] {
        if r.metrics_secs(res) > 0 {
            rollup(db, res, RES_1M, t - window, t).await?;
        }
    }
    if r.metrics_1d > 0 {
        // Days come from the coarsest tier that keeps at least two days, so
        // yesterday is complete; only buckets the source still fully covers are rebuilt.
        let src =
            [RES_1H, RES_15M, RES_5M].into_iter().find(|&res| r.metrics_secs(res) >= 2 * RES_1D).unwrap_or(RES_1M);
        let covered = (t - r.metrics_secs(src) + RES_1D - 1) / RES_1D * RES_1D;
        rollup(db, RES_1D, src, (t - 2 * RES_1D).max(covered), t).await?;
    }
    for (table, res, window) in [("ping_15m", RES_15M, 2 * 3600), ("ping_hourly", RES_1H, 3 * 3600)] {
        if r.ping_secs(res) > 0 {
            ping_rollup(db, table, res, t - window, t).await?;
        }
    }

    let p = &db.pool;
    for res in METRIC_RES {
        sqlx::query("DELETE FROM metrics WHERE res = $1 AND ts < $2")
            .bind(res)
            .bind(t - r.metrics_secs(res))
            .execute(p)
            .await?;
    }
    let day = 86400;
    for (table, res) in [("ping_records", 0), ("ping_15m", RES_15M), ("ping_hourly", RES_1H)] {
        sqlx::query(&format!("DELETE FROM {table} WHERE ts < $1")).bind(t - r.ping_secs(res)).execute(p).await?;
    }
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

/// Re-aggregate completed `res`-sized buckets in `[from, to)` from `src`-resolution rows.
async fn rollup(db: &Db, res: i64, src: i64, from: i64, to: i64) -> Result<()> {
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
    .bind(src)
    .bind(from)
    .bind(to)
    .execute(&db.pool)
    .await?;
    Ok(())
}

/// Average completed `res`-sized buckets of raw probes in `[from, to)` into `table`.
async fn ping_rollup(db: &Db, table: &str, res: i64, from: i64, to: i64) -> Result<()> {
    let from = from / res * res;
    let to = to / res * res;
    sqlx::query(&format!(
        "INSERT INTO {table} (node_id, task_id, ts, avg_us, ok, total) \
         SELECT node_id, task_id, (ts / $1) * $1 AS bts, CAST(AVG(rtt_us) AS DOUBLE PRECISION), COUNT(rtt_us), COUNT(*) \
         FROM ping_records WHERE ts >= $2 AND ts < $3 GROUP BY node_id, task_id, bts \
         ON CONFLICT (node_id, task_id, ts) DO UPDATE SET avg_us=excluded.avg_us, ok=excluded.ok, total=excluded.total"
    ))
    .bind(res)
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
        // 12 five-minute, 4 fifteen-minute and 1 hourly bucket.
        assert_eq!(got.len(), 17, "{got:?}");
        assert_eq!(got[0], (RES_5M, base, 2.0, 5.0, 100, 300));
        assert_eq!(got[12], (RES_15M, base, 7.0, 15.0, 100, 900));
        assert_eq!(got[15], (RES_15M, base + 2700, 52.0, 60.0, 100, 900));
        assert_eq!(got[16], (RES_1H, base, 29.5, 60.0, 100, 3600));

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

        // A tier turned off is neither built nor kept.
        let off = Retention { metrics_5m: 0, ..r };
        compact(&db, &off).await.unwrap();
        let n: i64 = sqlx::query_scalar("SELECT CAST(COUNT(*) AS BIGINT) FROM metrics WHERE node_id = 7 AND res = $1")
            .bind(RES_5M)
            .fetch_one(&db.pool)
            .await
            .unwrap();
        assert_eq!(n, 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn picks_resolution() {
        let kept = [(RES_1M, 2 * RES_1D), (RES_5M, 7 * RES_1D), (RES_15M, 31 * RES_1D), (RES_1H, 400 * RES_1D)];
        assert_eq!(pick_res(&kept, RES_1D, 120), RES_1M);
        assert_eq!(pick_res(&kept, 7 * RES_1D, 900), RES_15M);
        assert_eq!(pick_res(&kept, 7 * RES_1D, 600), RES_5M);
        assert_eq!(pick_res(&kept, 365 * RES_1D, 43200), RES_1H);
        // Off tiers are skipped; nothing covering falls back to the longest kept.
        let sparse = [(RES_1M, RES_1D), (RES_5M, 0), (RES_15M, 0), (RES_1H, 30 * RES_1D)];
        assert_eq!(pick_res(&sparse, 7 * RES_1D, 900), RES_1H);
        assert_eq!(pick_res(&sparse, 365 * RES_1D, 43200), RES_1H);
    }
}
