//! Periodic rollups and retention of the monitoring store.
//!
//! Agents' minute rows are rolled up into 5-minute and hourly buckets, each
//! kept for a global time (minutes / hours). Daily buckets are kept per metric
//! in `metric_daily` (latency in `ping_daily`) for a number of days set per
//! metric; 0 stops keeping that metric. Latency probes follow the same buckets.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Result;
use serde::{Deserialize, Serialize};
use sqlx::Executor;

use super::{Db, Kind, MonDb, now};

pub const RES_1M: i64 = 60;
pub const RES_5M: i64 = 300;
pub const RES_1H: i64 = 3600;
pub const RES_1D: i64 = 86400;

/// Metrics with a daily bucket: (key, average expression, peak expression) over `metrics` rows.
pub const DAILY_METRICS: &[(&str, &str, &str)] = &[
    ("cpu", "cpu", "cpu_max"),
    ("mem", "mem", "mem"),
    ("swap", "swap", "swap"),
    ("disk", "disk", "disk"),
    ("net_rx", "net_rx", "net_rx"),
    ("net_tx", "net_tx", "net_tx"),
    ("load1", "load1", "load1"),
    ("tcp", "tcp", "tcp"),
    ("udp", "udp", "udp"),
    ("procs", "procs", "procs"),
];
/// The latency metric; its daily buckets live in `ping_daily`.
pub const PING: &str = "ping";

pub const DEFAULT_METRIC_DAYS: i64 = 365;

/// How long monitoring data is kept.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Retention {
    /// Minutes 1-minute buckets (and raw latency probes) are kept.
    pub bucket_1m_minutes: i64,
    /// Minutes 5-minute buckets are kept.
    pub bucket_5m_minutes: i64,
    /// Hours hourly buckets are kept.
    pub bucket_1h_hours: i64,
    /// Days the daily buckets of each metric are kept, by key ([`DAILY_METRICS`]
    /// and [`PING`]); 0 stops keeping that metric.
    pub metric_days: BTreeMap<String, i64>,
    pub ssh: i64,
    pub traffic: i64,
    pub audit: i64,
    /// Day counts of releases up to beta.5.2, mapped by [`Retention::normalized`].
    #[serde(skip_serializing)]
    metrics_1m: Option<i64>,
    #[serde(skip_serializing)]
    metrics_5m: Option<i64>,
    #[serde(skip_serializing)]
    metrics_15m: Option<i64>,
    #[serde(skip_serializing)]
    metrics_1h: Option<i64>,
    #[serde(skip_serializing)]
    metrics_1d: Option<i64>,
    #[serde(skip_serializing)]
    ping_hourly: Option<i64>,
}

impl Default for Retention {
    fn default() -> Self {
        Self {
            bucket_1m_minutes: 600,
            bucket_5m_minutes: 3000,
            bucket_1h_hours: 600,
            metric_days: metric_keys().map(|k| (k.to_string(), DEFAULT_METRIC_DAYS)).collect(),
            ssh: 180,
            traffic: 800,
            audit: 180,
            metrics_1m: None,
            metrics_5m: None,
            metrics_15m: None,
            metrics_1h: None,
            metrics_1d: None,
            ping_hourly: None,
        }
    }
}

/// Keys of every metric with a daily retention.
pub fn metric_keys() -> impl Iterator<Item = &'static str> {
    DAILY_METRICS.iter().map(|m| m.0).chain([PING])
}

impl Retention {
    /// Map old settings, then clamp every value into a sane range, with each
    /// bucket kept at least as long as the finer one.
    pub fn normalized(mut self) -> Self {
        if let Some(m1) = self.metrics_1m.take() {
            let days = |v: Option<i64>| v.filter(|&d| d > 0);
            self.bucket_1m_minutes = m1 * 1440;
            self.bucket_5m_minutes = days(self.metrics_5m).unwrap_or(m1.max(2)) * 1440;
            self.bucket_1h_hours = days(self.metrics_1h).unwrap_or(25) * 24;
            let long = [self.metrics_1h, self.metrics_1d, self.metrics_15m].into_iter().flatten().max().unwrap_or(0);
            let keep = if long > 0 { long } else { DEFAULT_METRIC_DAYS };
            for k in DAILY_METRICS.iter().map(|m| m.0) {
                self.metric_days.insert(k.to_string(), keep);
            }
            self.metric_days.insert(PING.into(), days(self.ping_hourly).unwrap_or(keep));
        }
        self.metrics_5m = None;
        self.metrics_15m = None;
        self.metrics_1h = None;
        self.metrics_1d = None;
        self.ping_hourly = None;

        self.bucket_1m_minutes = self.bucket_1m_minutes.clamp(60, 30 * 1440);
        self.bucket_5m_minutes = self.bucket_5m_minutes.clamp(self.bucket_1m_minutes, 365 * 1440);
        self.bucket_1h_hours = self.bucket_1h_hours.clamp((self.bucket_5m_minutes + 59) / 60, 3650 * 24);
        self.metric_days.retain(|k, _| metric_keys().any(|m| m == k));
        for k in metric_keys() {
            let d = self.metric_days.entry(k.to_string()).or_insert(DEFAULT_METRIC_DAYS);
            *d = (*d).clamp(0, 3650);
        }
        self.ssh = self.ssh.clamp(1, 3650);
        // Traffic history backs billing cycles: keep at least two months.
        self.traffic = self.traffic.clamp(62, 3650);
        self.audit = self.audit.clamp(1, 3650);
        self
    }

    /// Seconds buckets of a resolution are kept for (`0` = raw latency probes, kept like minutes).
    pub fn bucket_secs(&self, res: i64) -> i64 {
        match res {
            RES_5M => self.bucket_5m_minutes * 60,
            RES_1H => self.bucket_1h_hours * 3600,
            _ => self.bucket_1m_minutes * 60,
        }
    }

    /// Days a metric's daily buckets are kept.
    pub fn days(&self, metric: &str) -> i64 {
        self.metric_days.get(metric).copied().unwrap_or(DEFAULT_METRIC_DAYS)
    }

    /// Days of metric history kept at any resolution.
    pub fn metrics_days(&self) -> i64 {
        let daily = DAILY_METRICS.iter().map(|m| self.days(m.0)).max().unwrap_or(0);
        daily.max(self.bucket_1h_hours / 24)
    }

    /// The coarsest bucket kept for at least two days (fewest rows): what daily buckets are built from.
    fn daily_source(&self) -> i64 {
        [RES_1H, RES_5M, RES_1M].into_iter().find(|&r| self.bucket_secs(r) >= 2 * RES_1D).unwrap_or(RES_1H)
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

/// The first `res` bucket at or after `t - keep`: older buckets are partly gone from a source kept `keep` seconds.
fn covered_from(t: i64, keep: i64, res: i64) -> i64 {
    (t - keep + res - 1).div_euclid(res) * res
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
    let minute_from = covered_from(t, r.bucket_secs(RES_1M), RES_1H);
    rollup(db, RES_5M, (t - 2 * 3600).max(minute_from), t).await?;
    rollup(db, RES_1H, (t - 3 * 3600).max(minute_from), t).await?;
    ping_rollup(db, "ping_5m", RES_5M, (t - 2 * 3600).max(minute_from), t).await?;
    ping_rollup(db, "ping_hourly", RES_1H, (t - 3 * 3600).max(minute_from), t).await?;

    // Yesterday and today, from rows the source still fully covers.
    let src = r.daily_source();
    let from = (t - 2 * RES_1D).max(covered_from(t, r.bucket_secs(src), RES_1D));
    let daily: Vec<&(&str, &str, &str)> = DAILY_METRICS.iter().filter(|m| r.days(m.0) > 0).collect();
    daily_rollup(db, &daily, src, from, t).await?;
    if r.days(PING) > 0 {
        ping_daily(db, src, from, t).await?;
    }

    let p = &db.pool;
    for res in [RES_1M, RES_5M, RES_1H] {
        sqlx::query("DELETE FROM metrics WHERE res = $1 AND ts < $2")
            .bind(res)
            .bind(t - r.bucket_secs(res))
            .execute(p)
            .await?;
    }
    for (table, res) in [("ping_records", RES_1M), ("ping_5m", RES_5M), ("ping_hourly", RES_1H)] {
        sqlx::query(&format!("DELETE FROM {table} WHERE ts < $1")).bind(t - r.bucket_secs(res)).execute(p).await?;
    }
    for (metric, ..) in DAILY_METRICS {
        sqlx::query("DELETE FROM metric_daily WHERE metric = $1 AND ts < $2")
            .bind(*metric)
            .bind(t - r.days(metric) * RES_1D)
            .execute(p)
            .await?;
    }
    sqlx::query("DELETE FROM ping_daily WHERE ts < $1").bind(t - r.days(PING) * RES_1D).execute(p).await?;

    let day = 86400;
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
    sqlx::query("DELETE FROM alert_events WHERE ts < $1").bind(t - r.audit * 86400).execute(&meta.pool).await?;
    sqlx::query("DELETE FROM node_mutes WHERE until_ts IS NOT NULL AND until_ts < $1")
        .bind(t)
        .execute(&meta.pool)
        .await?;
    Ok(())
}

/// Re-aggregate completed `res`-sized buckets in `[from, to)` from 1-minute rows.
async fn rollup(db: &Db, res: i64, from: i64, to: i64) -> Result<()> {
    let from = from.div_euclid(res) * res;
    let to = to / res * res;
    if from >= to {
        return Ok(());
    }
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

/// Daily buckets of `metrics` in `[from, to)` (whole days) from `src`-resolution rows.
async fn daily_rollup(db: &Db, metrics: &[&(&str, &str, &str)], src: i64, from: i64, to: i64) -> Result<()> {
    let (from, to) = (from.div_euclid(RES_1D) * RES_1D, to / RES_1D * RES_1D);
    if from >= to {
        return Ok(());
    }
    for (metric, avg, peak) in metrics {
        sqlx::query(&format!(
            "INSERT INTO metric_daily (node_id, metric, ts, avg_value, max_value) \
             SELECT node_id, '{metric}', (ts / {RES_1D}) * {RES_1D} AS d, CAST(AVG({avg}) AS DOUBLE PRECISION), \
             CAST(MAX({peak}) AS DOUBLE PRECISION) FROM metrics WHERE res = $1 AND ts >= $2 AND ts < $3 GROUP BY node_id, d \
             ON CONFLICT (node_id, metric, ts) DO UPDATE SET avg_value=excluded.avg_value, max_value=excluded.max_value"
        ))
        .bind(src)
        .bind(from)
        .bind(to)
        .execute(&db.pool)
        .await?;
    }
    Ok(())
}

/// Average completed `res`-sized buckets of raw probes in `[from, to)` into `table`.
async fn ping_rollup(db: &Db, table: &str, res: i64, from: i64, to: i64) -> Result<()> {
    let from = from.div_euclid(res) * res;
    let to = to / res * res;
    if from >= to {
        return Ok(());
    }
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

/// Daily latency buckets in `[from, to)` from the latency table matching `src`.
async fn ping_daily(db: &Db, src: i64, from: i64, to: i64) -> Result<()> {
    let (from, to) = (from.div_euclid(RES_1D) * RES_1D, to / RES_1D * RES_1D);
    if from >= to {
        return Ok(());
    }
    let select = match src {
        RES_1M => "CAST(AVG(rtt_us) AS DOUBLE PRECISION), COUNT(rtt_us), COUNT(*) FROM ping_records".to_string(),
        res => format!(
            "CAST(SUM(avg_us * ok) / NULLIF(SUM(ok), 0) AS DOUBLE PRECISION), CAST(SUM(ok) AS BIGINT), \
             CAST(SUM(total) AS BIGINT) FROM {}",
            if res == RES_5M { "ping_5m" } else { "ping_hourly" }
        ),
    };
    sqlx::query(&format!(
        "INSERT INTO ping_daily (node_id, task_id, ts, avg_us, ok, total) \
         SELECT node_id, task_id, (ts / {RES_1D}) * {RES_1D} AS d, {select} \
         WHERE ts >= $1 AND ts < $2 GROUP BY node_id, task_id, d \
         ON CONFLICT (node_id, task_id, ts) DO UPDATE SET avg_us=excluded.avg_us, ok=excluded.ok, total=excluded.total"
    ))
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
        sqlx::query("DELETE FROM metric_daily WHERE node_id = 7").execute(&db.pool).await.unwrap();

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
        // 12 five-minute buckets and 1 hourly bucket.
        assert_eq!(got.len(), 13, "{got:?}");
        assert_eq!(got[0], (RES_5M, base, 2.0, 5.0, 100, 300));
        assert_eq!(got[12], (RES_1H, base, 29.5, 60.0, 100, 3600));

        // Shorter bucket retention drops older rows on the next pass.
        sqlx::query("UPDATE metrics SET ts = ts - 3 * 86400 WHERE node_id = 7 AND res = $1")
            .bind(RES_5M)
            .execute(&db.pool)
            .await
            .unwrap();
        compact(&db, &r).await.unwrap();
        let n: i64 = sqlx::query_scalar(
            "SELECT CAST(COUNT(*) AS BIGINT) FROM metrics WHERE node_id = 7 AND res = $1 AND ts < $2",
        )
        .bind(RES_5M)
        .bind(base - 86400)
        .fetch_one(&db.pool)
        .await
        .unwrap();
        assert_eq!(n, 0);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[tokio::test]
    async fn daily_buckets_per_metric() {
        let _lock = crate::db::TEST_DB_LOCK.lock().await;
        let dir = std::env::temp_dir().join(format!("vespera-daily-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let url = std::env::var("VESPERA_TEST_DATABASE_URL")
            .unwrap_or_else(|_| format!("sqlite://{}/t.db?mode=rwc", dir.display()));
        let db = Db::connect_mon(&url).await.unwrap();
        sqlx::query("DELETE FROM metric_daily WHERE node_id = 8").execute(&db.pool).await.unwrap();
        let day = now() / RES_1D * RES_1D - RES_1D;
        for h in 0..24 {
            sqlx::query(
                "INSERT INTO metrics (node_id, res, ts, cpu, cpu_max, mem, swap, disk, net_rx, net_tx, load1, tcp, udp, procs, samples) \
                 VALUES (8, $1, $2, $3, $4, 100, 0, 0, 0, 0, 0.5, 1, 1, 1, 3600)",
            )
            .bind(RES_1H)
            .bind(day + h * 3600)
            .bind(h as f64)
            .bind(h as f64 + 10.0)
            .execute(&db.pool)
            .await
            .unwrap();
        }
        // Memory is not kept per day.
        let mut r = Retention::default();
        r.metric_days.insert("mem".into(), 0);
        compact(&db, &r).await.unwrap();
        let rows: Vec<(String, f64, f64)> = sqlx::query_as(
            "SELECT metric, avg_value, max_value FROM metric_daily WHERE node_id = 8 AND ts = $1 ORDER BY metric",
        )
        .bind(day)
        .fetch_all(&db.pool)
        .await
        .unwrap();
        assert!(rows.iter().any(|r| r.0 == "cpu" && r.1 == 11.5 && r.2 == 33.0), "{rows:?}");
        assert!(!rows.iter().any(|r| r.0 == "mem"));
        sqlx::query("DELETE FROM metrics WHERE node_id = 8").execute(&db.pool).await.unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn maps_old_settings() {
        let old: Retention = serde_json::from_str(
            r#"{"metrics_1m":2,"metrics_15m":31,"metrics_1h":400,"ping_raw":7,"ping_hourly":200,"ssh":30,"traffic":400,"audit":90}"#,
        )
        .unwrap();
        let r = old.normalized();
        assert_eq!(r.bucket_1m_minutes, 2880);
        assert_eq!(r.bucket_5m_minutes, 2880);
        assert_eq!(r.bucket_1h_hours, 400 * 24);
        assert_eq!(r.days("cpu"), 400);
        assert_eq!(r.days(PING), 200);
        assert_eq!(r.ssh, 30);
        let json = serde_json::to_value(&r).unwrap();
        assert!(json.get("metrics_1m").is_none());
        // Buckets are kept at least as long as the finer ones.
        let odd =
            Retention { bucket_1m_minutes: 5000, bucket_5m_minutes: 100, bucket_1h_hours: 1, ..Retention::default() }
                .normalized();
        assert_eq!((odd.bucket_5m_minutes, odd.bucket_1h_hours), (5000, 84));
    }

    #[test]
    fn picks_resolution() {
        let kept = [(RES_1M, 10 * 3600), (RES_5M, 50 * 3600), (RES_1H, 25 * RES_1D), (RES_1D, 365 * RES_1D)];
        assert_eq!(pick_res(&kept, 3600, 60), RES_1M);
        assert_eq!(pick_res(&kept, RES_1D, 120), RES_5M);
        assert_eq!(pick_res(&kept, 7 * RES_1D, 900), RES_1H);
        assert_eq!(pick_res(&kept, 30 * RES_1D, 3600), RES_1D);
        assert_eq!(pick_res(&kept, 365 * RES_1D, 43200), RES_1D);
    }
}
