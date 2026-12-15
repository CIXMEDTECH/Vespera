//! Read one node's retained history. A minute, an hour and a day have different
//! weights, and the same interval can be present in all three tables.

use std::collections::BTreeMap;

use anyhow::Result;
use serde::Serialize;
use sqlx::AnyPool;

use super::compact::{RES_1D, RES_1H, RES_1M, RES_5M, Retention};

#[derive(Debug, PartialEq)]
struct Band {
    res: i64,
    start: i64,
    end: i64,
}

/// Partition [from, to) at whole bucket boundaries, taking the finest
/// retained tier first. Even when adjacent tiers expire together their
/// cutover must be aligned to the next *used* tier, not a skipped one.
fn bands(from: i64, to: i64, keep: &Retention) -> Vec<Band> {
    let mut start = from;
    let mut out = Vec::new();
    for (res, finer) in [(RES_1D, RES_1H), (RES_1H, RES_5M), (RES_5M, RES_1M)] {
        // Avoid scanning weeks of raw probes when the user keeps all tiers for months.
        let max_span = match finer {
            RES_1M => RES_1D,
            RES_5M => 7 * RES_1D,
            _ => 30 * RES_1D,
        };
        let cutoff = to - keep.bucket_secs(finer).min(max_span);
        if cutoff <= start {
            continue;
        }
        // Choose only complete aggregates inside the window. Don't give a
        // still-open hour/day to an aggregate that hasn't been written yet.
        let end = ((cutoff + res - 1) / res * res).min(to / res * res);
        if start < end {
            out.push(Band { res, start, end });
            start = end;
        }
    }
    if start < to {
        out.push(Band { res: RES_1M, start, end: to });
    }
    out
}

#[derive(Debug, Serialize)]
pub struct Metric {
    avg: f64,
    p95: f64,
    peak: f64,
    /// Nominal span of buckets with data, not agent uptime or sample count.
    covered_s: i64,
    trend: Vec<Option<f64>>,
}

#[derive(Default)]
struct Accumulator {
    values: Vec<(f64, i64)>,
    peak: f64,
    trend: Vec<(f64, i64)>,
}

impl Accumulator {
    fn add(&mut self, avg: f64, peak: f64, mut start: i64, end: i64, step: i64) {
        self.values.push((avg, end - start));
        self.peak = self.peak.max(peak);
        while start < end {
            let index = (start / step) as usize;
            let next = end.min((index as i64 + 1) * step);
            let (sum, weight) = &mut self.trend[index];
            *sum += avg * (next - start) as f64;
            *weight += next - start;
            start = next;
        }
    }

    fn finish(mut self) -> Metric {
        let covered_s = self.values.iter().map(|(_, w)| w).sum::<i64>();
        let avg = self.values.iter().map(|(v, w)| v * *w as f64).sum::<f64>() / covered_s as f64;
        self.values.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        let mut remaining = (95 * covered_s + 99) / 100;
        let mut p95 = 0.0;
        for (value, weight) in self.values {
            remaining -= weight;
            if remaining <= 0 {
                p95 = value;
                break;
            }
        }
        let trend = self.trend.into_iter().map(|(sum, w)| (w > 0).then(|| sum / w as f64)).collect();
        Metric { avg, p95, peak: self.peak, covered_s, trend }
    }
}

#[derive(Default)]
pub struct Probes {
    pub ok: i64,
    pub total: i64,
    sum_us: f64,
}

impl Probes {
    pub fn avg_ms(&self) -> Option<f64> {
        (self.ok > 0).then(|| self.sum_us / self.ok as f64 / 1000.0)
    }
}

pub struct History {
    pub metrics: BTreeMap<String, Metric>,
    pub probes: BTreeMap<i64, Probes>,
}

/// At most 30 points per metric go to the browser. Daily retention is
/// independent per metric; absent values never enter another metric's divisor.
pub async fn history(pool: &AnyPool, id: i64, from: i64, to: i64, keep: &Retention) -> Result<History> {
    let bins = match (to - from) / RES_1D {
        1 => 24,
        7 => 28,
        _ => 30,
    };
    let step = (to - from + bins - 1) / bins;
    let mut metrics = BTreeMap::<String, Accumulator>::new();
    let mut probes = BTreeMap::<i64, Probes>::new();
    for Band { res, start, end } in bands(from, to, keep) {
        let mut add = |key: &str, ts: i64, avg: f64, peak: f64| {
            let acc = metrics
                .entry(key.to_owned())
                .or_insert_with(|| Accumulator { trend: vec![(0.0, 0); bins as usize], ..Default::default() });
            acc.add(avg, peak, ts - from, (ts + res).min(end) - from, step);
        };
        // Only closed metric buckets. Raw probes below run up to the snapshot second.
        let until = end / res * res;
        if res == RES_1D {
            let rows: Vec<(String, i64, f64, f64)> = sqlx::query_as(
                "SELECT metric, ts, avg_value, max_value FROM metric_daily WHERE node_id=$1 AND ts >= $2 AND ts < $3",
            )
            .bind(id)
            .bind(start)
            .bind(until)
            .fetch_all(pool)
            .await?;
            for (key, ts, avg, peak) in rows {
                add(&key, ts, avg, peak);
            }
        } else {
            type Row = (i64, f64, f64, i64, i64, i64, i64, i64, f64, i64, i64, i64);
            let rows: Vec<Row> = sqlx::query_as(
                "SELECT ts, cpu, cpu_max, mem, swap, disk, net_rx, net_tx, load1, tcp, udp, procs FROM metrics \
                 WHERE node_id=$1 AND res=$2 AND ts >= $3 AND ts < $4",
            )
            .bind(id)
            .bind(res)
            .bind(start)
            .bind(until)
            .fetch_all(pool)
            .await?;
            for (ts, cpu, max, mem, swap, disk, rx, tx, load, tcp, udp, procs) in rows {
                add("cpu", ts, cpu, max);
                add("load1", ts, load, load);
                for (key, v) in [
                    ("mem", mem),
                    ("swap", swap),
                    ("disk", disk),
                    ("net_rx", rx),
                    ("net_tx", tx),
                    ("tcp", tcp),
                    ("udp", udp),
                    ("procs", procs),
                ] {
                    add(key, ts, v as f64, v as f64);
                }
            }
        }

        let sql = if res == RES_1M {
            "SELECT task_id, CAST(SUM(CAST(rtt_us AS DOUBLE PRECISION)) AS DOUBLE PRECISION), COUNT(rtt_us), COUNT(*) \
             FROM ping_records WHERE node_id=$1 AND ts >= $2 AND ts < $3 GROUP BY task_id"
                .to_string()
        } else {
            let table = match res {
                RES_5M => "ping_5m",
                RES_1H => "ping_hourly",
                _ => "ping_daily",
            };
            format!(
                "SELECT task_id, CAST(SUM(avg_us * ok) AS DOUBLE PRECISION), CAST(SUM(ok) AS BIGINT), \
                 CAST(SUM(total) AS BIGINT) FROM {table} WHERE node_id=$1 AND ts >= $2 AND ts < $3 GROUP BY task_id"
            )
        };
        let rows: Vec<(i64, Option<f64>, i64, i64)> =
            sqlx::query_as(&sql).bind(id).bind(start).bind(end).fetch_all(pool).await?;
        for (task, sum, ok, total) in rows {
            let p = probes.entry(task).or_default();
            p.sum_us += sum.unwrap_or_default();
            p.ok += ok;
            p.total += total;
        }
    }
    Ok(History { metrics: metrics.into_iter().map(|(k, v)| (k, v.finish())).collect(), probes })
}

#[derive(Serialize)]
pub struct Ssh {
    logins: i64,
    passwords: i64,
    last_login: Option<i64>,
    failures: i64,
}

pub async fn ssh(pool: &AnyPool, id: i64, from: i64, to: i64) -> Result<Ssh> {
    let (logins, passwords, last_login) = sqlx::query_as(
        "SELECT COUNT(*), COUNT(CASE WHEN method='password' THEN 1 END), MAX(ts) \
         FROM ssh_events WHERE node_id=$1 AND ts >= $2 AND ts < $3",
    )
    .bind(id)
    .bind(from)
    .bind(to)
    .fetch_one(pool)
    .await?;
    let failures = sqlx::query_scalar(
        "SELECT CAST(COALESCE(SUM(count), 0) AS BIGINT) FROM ssh_fail_stats \
         WHERE node_id=$1 AND window_start >= $2 AND window_start < $3",
    )
    .bind(id)
    .bind(from)
    .bind(to)
    .fetch_one(pool)
    .await?;
    Ok(Ssh { logins, passwords, last_login, failures })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Db;

    #[test]
    fn adjacent_tiers_never_count_the_same_time() {
        let mut keep = Retention::default();
        for hours in [1, 25, 50, 600] {
            keep.bucket_1m_minutes = hours * 60;
            keep.bucket_5m_minutes = hours * 60;
            keep.bucket_1h_hours = hours;
            for days in [1, 7, 30] {
                let to = 99 * RES_1D + 9529;
                let from = to - days * RES_1D;
                let mut cursor = from;
                for b in bands(from, to, &keep) {
                    assert_eq!(b.start, cursor);
                    assert!(b.end > cursor);
                    if b.res != RES_1M {
                        assert_eq!(b.end % b.res, 0);
                    }
                    cursor = b.end;
                }
                assert_eq!(cursor, to);
            }
        }
    }

    #[tokio::test]
    async fn mixed_history_weights_buckets_and_replies_and_keeps_gaps() -> Result<()> {
        let _lock = crate::db::TEST_DB_LOCK.lock().await;
        let dir = std::env::temp_dir().join(format!("vespera-report-{}", uuid::Uuid::new_v4()));
        let url = std::env::var("VESPERA_TEST_DATABASE_URL")
            .unwrap_or_else(|_| format!("sqlite://{}/t.db?mode=rwc", dir.display()));
        let db = Db::connect_mon(&url).await?;
        let pool = &db.pool;
        let to = 100 * RES_1D;
        let from = to - 30 * RES_1D;
        let keep = Retention::default();
        let id = -1001;
        let empty = history(pool, id, from, to, &keep).await?;
        assert!(empty.metrics.is_empty() && empty.probes.is_empty());
        let empty = ssh(pool, id, from, to).await?;
        assert_eq!((empty.logins, empty.failures, empty.last_login), (0, 0, None));
        sqlx::query("INSERT INTO metric_daily (node_id, metric, ts, avg_value, max_value) VALUES ($1,'cpu',$2,10,73)")
            .bind(id)
            .bind(from)
            .execute(pool)
            .await?;
        // A recent 5m aggregate overlaps the 1m sample, and must be ignored.
        for (res, ts, cpu) in [
            (RES_1H, to - 3 * RES_1D, 20.0),
            (RES_5M, to - RES_1D, 40.0),
            (RES_5M, to - 300, 100.0),
            (RES_1M, to - 60, 50.0),
        ] {
            sqlx::query("INSERT INTO metrics (node_id,res,ts,cpu,cpu_max,mem,swap,disk,net_rx,net_tx,load1,tcp,udp,procs,samples) \
                         VALUES ($1,$2,$3,$4,$4,1,0,0,0,0,0,0,0,0,1)")
                .bind(id).bind(res).bind(ts).bind(cpu).execute(pool).await?;
        }
        sqlx::query("INSERT INTO ping_daily (node_id,task_id,ts,avg_us,ok,total) VALUES ($1,1,$2,2000,3,4)")
            .bind(id)
            .bind(from)
            .execute(pool)
            .await?;
        sqlx::query(
            "INSERT INTO ping_records (node_id,task_id,ts,rtt_us) VALUES ($1,1,$2,6000),($1,2,$2,NULL),($1,1,$3,5000)",
        )
        .bind(id)
        .bind(to - 2)
        .bind(to)
        .execute(pool)
        .await?;
        sqlx::query(
            "INSERT INTO ssh_events (node_id,seq,ts,username,ip,port,method) VALUES \
             ($1,1,$2,'','',0,'password'),($1,2,$3,'','',0,'publickey'),($1,3,$4,'','',0,'password')",
        )
        .bind(id)
        .bind(from)
        .bind(to - 1)
        .bind(to)
        .execute(pool)
        .await?;
        sqlx::query(
            "INSERT INTO ssh_fail_stats (node_id,window_start,window_secs,count,top_ips) VALUES \
             ($1,$2,60,7,'[]'),($1,$3,60,5,'[]'),($1,$4,60,11,'[]')",
        )
        .bind(id)
        .bind(from)
        .bind(to - 60)
        .bind(from - 60)
        .execute(pool)
        .await?;
        let log = ssh(pool, id, from, to).await?;
        assert_eq!((log.logins, log.passwords, log.failures, log.last_login), (2, 1, 12, Some(to - 1)));
        let h = history(pool, id, from, to, &keep).await?;
        let cpu = &h.metrics["cpu"];
        assert_eq!(cpu.covered_s, 90360);
        assert_eq!(cpu.avg, (864000.0 + 72000.0 + 12000.0 + 3000.0) / 90360.0);
        assert_eq!((cpu.p95, cpu.peak), (10.0, 73.0));
        assert_eq!(cpu.trend[0], Some(10.0));
        assert_eq!(cpu.trend[1], None);
        assert_eq!(h.metrics["mem"].covered_s, 3960);
        assert_eq!(h.probes[&1].avg_ms(), Some(3.0));
        assert_eq!((h.probes[&1].ok, h.probes[&1].total), (4, 5));
        assert_eq!(h.probes[&2].avg_ms(), None);
        assert_eq!(h.probes[&2].total, 1);
        assert!(history(pool, id - 1, from, to, &keep).await?.metrics.is_empty());
        for table in ["metrics", "metric_daily", "ping_daily", "ping_records", "ssh_events", "ssh_fail_stats"] {
            sqlx::query(&format!("DELETE FROM {table} WHERE node_id=$1")).bind(id).execute(pool).await?;
        }
        pool.close().await;
        let _ = std::fs::remove_dir_all(dir);
        Ok(())
    }
}
