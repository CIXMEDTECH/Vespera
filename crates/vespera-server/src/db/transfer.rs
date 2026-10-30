//! Backend-neutral table copier, used to move the monitoring store to another
//! database and to import a beta.2 PostgreSQL metadata store into SQLite.
//!
//! Rows are read in key order with keyset pagination and written in batches,
//! one transaction per batch.

use anyhow::{Context, Result};
use sqlx::Row;
use sqlx::any::{AnyArguments, AnyRow};
use sqlx::query::Query;

use super::{Db, Kind, values_placeholders};

const BATCH: usize = 1000;

#[derive(Debug, Clone, Copy)]
pub enum Ty {
    I64,
    F64,
    Text,
    OptI64,
    OptF64,
    OptText,
}

use Ty::*;

pub struct TableSpec {
    pub name: &'static str,
    pub cols: &'static [(&'static str, Ty)],
    /// Ordering key for pagination. Need not be unique (`ping_records` has no key).
    pub key: &'static [&'static str],
    /// Has an auto-increment `id` whose sequence must be advanced on PostgreSQL.
    pub serial: bool,
}

pub const MON_TABLES: &[TableSpec] = &[
    TableSpec {
        name: "metrics",
        cols: &[
            ("node_id", I64),
            ("res", I64),
            ("ts", I64),
            ("cpu", F64),
            ("cpu_max", F64),
            ("mem", I64),
            ("swap", I64),
            ("disk", I64),
            ("net_rx", I64),
            ("net_tx", I64),
            ("load1", F64),
            ("tcp", I64),
            ("udp", I64),
            ("procs", I64),
            ("samples", I64),
        ],
        key: &["node_id", "res", "ts"],
        serial: false,
    },
    TableSpec {
        name: "traffic_daily",
        cols: &[("node_id", I64), ("day", I64), ("rx", I64), ("tx", I64)],
        key: &["node_id", "day"],
        serial: false,
    },
    TableSpec {
        name: "ping_records",
        cols: &[("node_id", I64), ("task_id", I64), ("ts", I64), ("rtt_us", OptI64)],
        key: &["node_id", "task_id", "ts"],
        serial: false,
    },
    TableSpec {
        name: "ping_5m",
        cols: &[("node_id", I64), ("task_id", I64), ("ts", I64), ("avg_us", OptF64), ("ok", I64), ("total", I64)],
        key: &["node_id", "task_id", "ts"],
        serial: false,
    },
    TableSpec {
        name: "ping_hourly",
        cols: &[("node_id", I64), ("task_id", I64), ("ts", I64), ("avg_us", OptF64), ("ok", I64), ("total", I64)],
        key: &["node_id", "task_id", "ts"],
        serial: false,
    },
    TableSpec {
        name: "ping_daily",
        cols: &[("node_id", I64), ("task_id", I64), ("ts", I64), ("avg_us", OptF64), ("ok", I64), ("total", I64)],
        key: &["node_id", "task_id", "ts"],
        serial: false,
    },
    TableSpec {
        name: "metric_daily",
        cols: &[("node_id", I64), ("metric", Text), ("ts", I64), ("avg_value", F64), ("max_value", F64)],
        key: &["node_id", "metric", "ts"],
        serial: false,
    },
    TableSpec {
        name: "ssh_events",
        cols: &[
            ("id", I64),
            ("node_id", I64),
            ("seq", I64),
            ("ts", I64),
            ("username", Text),
            ("ip", Text),
            ("port", I64),
            ("method", Text),
            ("key_fp", OptText),
        ],
        key: &["id"],
        serial: true,
    },
    TableSpec {
        name: "ssh_fail_stats",
        cols: &[
            ("id", I64),
            ("node_id", I64),
            ("window_start", I64),
            ("window_secs", I64),
            ("count", I64),
            ("top_ips", Text),
        ],
        key: &["id"],
        serial: true,
    },
];

pub const META_TABLES: &[TableSpec] = &[
    TableSpec {
        name: "users",
        cols: &[
            ("id", I64),
            ("username", Text),
            ("password_hash", Text),
            ("totp_secret", OptText),
            ("created_at", I64),
        ],
        key: &["id"],
        serial: true,
    },
    TableSpec {
        name: "sessions",
        cols: &[
            ("token_hash", Text),
            ("user_id", I64),
            ("ip", Text),
            ("user_agent", Text),
            ("created_at", I64),
            ("last_seen", I64),
            ("expires_at", I64),
        ],
        key: &["token_hash"],
        serial: false,
    },
    TableSpec { name: "settings", cols: &[("key", Text), ("value", Text)], key: &["key"], serial: false },
    TableSpec {
        name: "nodes",
        cols: &[
            ("id", I64),
            ("uuid", Text),
            ("token", Text),
            ("name", Text),
            ("group_name", Text),
            ("tags", Text),
            ("weight", I64),
            ("hidden", I64),
            ("remark", Text),
            ("public_remark", Text),
            ("cpu_name", Text),
            ("cpu_cores", I64),
            ("arch", Text),
            ("os", Text),
            ("kernel", Text),
            ("virtualization", Text),
            ("mem_total", I64),
            ("swap_total", I64),
            ("disk_total", I64),
            ("ipv4", OptText),
            ("ipv6", OptText),
            ("agent_version", Text),
            ("boot_time", I64),
            ("price", F64),
            ("currency", Text),
            ("billing_cycle", I64),
            ("expired_at", OptI64),
            ("auto_renew", I64),
            ("traffic_limit", I64),
            ("traffic_limit_type", Text),
            ("traffic_reset_day", I64),
            ("traffic_rx_base", I64),
            ("traffic_tx_base", I64),
            ("traffic_boot", I64),
            ("last_seen", OptI64),
            ("created_at", I64),
        ],
        key: &["id"],
        serial: true,
    },
    TableSpec {
        name: "ping_tasks",
        cols: &[
            ("id", I64),
            ("name", Text),
            ("kind", Text),
            ("target", Text),
            ("interval_s", I64),
            ("all_nodes", I64),
            ("node_ids", Text),
            ("weight", I64),
            ("created_at", I64),
        ],
        key: &["id"],
        serial: true,
    },
    TableSpec {
        name: "notify_channels",
        cols: &[("id", I64), ("name", Text), ("kind", Text), ("config", Text), ("enabled", I64), ("created_at", I64)],
        key: &["id"],
        serial: true,
    },
    TableSpec {
        name: "alert_rules",
        cols: &[
            ("id", I64),
            ("name", Text),
            ("kind", Text),
            ("params", Text),
            ("all_nodes", I64),
            ("node_ids", Text),
            ("channel_ids", Text),
            ("cooldown_s", I64),
            ("enabled", I64),
            ("created_at", I64),
        ],
        key: &["id"],
        serial: true,
    },
    TableSpec {
        name: "audit_logs",
        cols: &[("id", I64), ("ts", I64), ("kind", Text), ("message", Text), ("ip", Text)],
        key: &["id"],
        serial: true,
    },
];

#[derive(Debug, Clone, PartialEq)]
enum Val {
    I(Option<i64>),
    F(Option<f64>),
    T(Option<String>),
}

type AnyQuery<'q> = Query<'q, sqlx::Any, AnyArguments<'q>>;

fn bind<'q>(q: AnyQuery<'q>, v: &Val) -> AnyQuery<'q> {
    match v {
        Val::I(x) => q.bind(*x),
        Val::F(x) => q.bind(*x),
        Val::T(x) => q.bind(x.clone()),
    }
}

fn decode(row: &AnyRow, t: &TableSpec) -> Result<Vec<Val>> {
    t.cols
        .iter()
        .enumerate()
        .map(|(i, (name, ty))| {
            let v = match ty {
                I64 | OptI64 => Val::I(row.try_get(i)?),
                F64 | OptF64 => Val::F(row.try_get(i)?),
                Text | OptText => Val::T(row.try_get(i)?),
            };
            Ok::<_, sqlx::Error>(v).with_context(|| format!("{}.{name}", t.name))
        })
        .collect()
}

struct Plan {
    cols: String,
    key: String,
    key_idx: Vec<usize>,
}

impl Plan {
    fn new(t: &TableSpec) -> Self {
        let names: Vec<&str> = t.cols.iter().map(|c| c.0).collect();
        let key_idx = t.key.iter().map(|k| names.iter().position(|n| n == k).expect("key column listed")).collect();
        Self { cols: names.join(", "), key: t.key.join(", "), key_idx }
    }

    fn key_of(&self, row: &[Val]) -> Vec<Val> {
        self.key_idx.iter().map(|&i| row[i].clone()).collect()
    }

    fn key_placeholders(&self) -> String {
        (1..=self.key_idx.len()).map(|i| format!("${i}")).collect::<Vec<_>>().join(", ")
    }
}

async fn fetch_after(src: &Db, t: &TableSpec, p: &Plan, after: Option<&[Val]>) -> Result<Vec<Vec<Val>>> {
    let sql = match after {
        None => format!("SELECT {} FROM {} ORDER BY {} LIMIT {BATCH}", p.cols, t.name, p.key),
        Some(_) => format!(
            "SELECT {} FROM {} WHERE ({}) > ({}) ORDER BY {} LIMIT {BATCH}",
            p.cols,
            t.name,
            p.key,
            p.key_placeholders(),
            p.key
        ),
    };
    let mut q = sqlx::query(&sql);
    for v in after.unwrap_or_default() {
        q = bind(q, v);
    }
    q.fetch_all(&src.pool).await?.iter().map(|r| decode(r, t)).collect()
}

async fn fetch_eq(src: &Db, t: &TableSpec, p: &Plan, key: &[Val]) -> Result<Vec<Vec<Val>>> {
    let sql = format!("SELECT {} FROM {} WHERE ({}) = ({})", p.cols, t.name, p.key, p.key_placeholders());
    let mut q = sqlx::query(&sql);
    for v in key {
        q = bind(q, v);
    }
    q.fetch_all(&src.pool).await?.iter().map(|r| decode(r, t)).collect()
}

async fn insert(dst: &Db, t: &TableSpec, p: &Plan, rows: &[Vec<Val>]) -> Result<()> {
    let per = (16_000 / t.cols.len()).clamp(1, 500);
    let mut tx = dst.pool.begin().await?;
    for chunk in rows.chunks(per) {
        let sql =
            format!("INSERT INTO {} ({}) VALUES {}", t.name, p.cols, values_placeholders(chunk.len(), t.cols.len()));
        let mut q = sqlx::query(&sql);
        for row in chunk {
            for v in row {
                q = bind(q, v);
            }
        }
        q.execute(&mut *tx).await.with_context(|| format!("insert into {}", t.name))?;
    }
    tx.commit().await?;
    Ok(())
}

pub async fn count(db: &Db, table: &str) -> Result<u64> {
    let n: i64 =
        sqlx::query_scalar(&format!("SELECT CAST(COUNT(*) AS BIGINT) FROM {table}")).fetch_one(&db.pool).await?;
    Ok(n.max(0) as u64)
}

/// Copy every row of `t` from `src` to `dst`, calling `progress` with the running total.
/// The destination table must exist; rows are appended.
pub async fn copy_table(src: &Db, dst: &Db, t: &TableSpec, mut progress: impl FnMut(u64)) -> Result<u64> {
    let p = Plan::new(t);
    let mut cursor: Option<Vec<Val>> = None;
    let mut copied = 0u64;
    loop {
        let mut rows = fetch_after(src, t, &p, cursor.as_deref()).await?;
        let Some(last) = rows.last().map(|r| p.key_of(r)) else { break };
        let full = rows.len() == BATCH;
        if full {
            // The page may end in the middle of rows sharing the last key: take them all.
            rows.retain(|r| p.key_of(r) != last);
            rows.extend(fetch_eq(src, t, &p, &last).await?);
        }
        insert(dst, t, &p, &rows).await?;
        copied += rows.len() as u64;
        progress(copied);
        cursor = Some(last);
        if !full {
            break;
        }
    }
    if t.serial && dst.kind == Kind::Postgres {
        sqlx::query(&format!(
            "SELECT setval(pg_get_serial_sequence('{0}', 'id'), COALESCE((SELECT MAX(id) FROM {0}), 0) + 1, false)",
            t.name
        ))
        .execute(&dst.pool)
        .await?;
    }
    Ok(copied)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// SQLite -> SQLite always; SQLite -> PostgreSQL when VESPERA_TEST_DATABASE_URL is set.
    #[tokio::test]
    async fn copies_monitoring_tables() {
        let _lock = crate::db::TEST_DB_LOCK.lock().await;
        let dir = std::env::temp_dir().join(format!("vespera-transfer-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let src = Db::connect_mon(&format!("sqlite://{}/src.db?mode=rwc", dir.display())).await.unwrap();
        let dst_url = std::env::var("VESPERA_TEST_DATABASE_URL")
            .unwrap_or_else(|_| format!("sqlite://{}/dst.db?mode=rwc", dir.display()));
        let dst = Db::connect_mon(&dst_url).await.unwrap();
        for t in MON_TABLES {
            sqlx::query(&format!("DELETE FROM {}", t.name)).execute(&dst.pool).await.unwrap();
        }

        // 2500 ping rows with heavy key duplication across page boundaries.
        for chunk in (0..2500i64).collect::<Vec<_>>().chunks(250) {
            let sql = format!(
                "INSERT INTO ping_records (node_id, task_id, ts, rtt_us) VALUES {}",
                values_placeholders(chunk.len(), 4)
            );
            let mut q = sqlx::query(&sql);
            for i in chunk {
                q = q.bind(1i64).bind(1i64).bind(i / 7).bind(if i % 5 == 0 { None } else { Some(*i) });
            }
            q.execute(&src.pool).await.unwrap();
        }
        sqlx::query(
            "INSERT INTO ssh_events (node_id, seq, ts, username, ip, port, method, key_fp) VALUES (1, 1, 10, 'root', '1.2.3.4', 22, 'password', NULL)",
        )
        .execute(&src.pool)
        .await
        .unwrap();
        sqlx::query("INSERT INTO metrics VALUES (1, 60, 120, 1.5, 2.5, 1, 2, 3, 4, 5, 0.25, 6, 7, 8, 60)")
            .execute(&src.pool)
            .await
            .unwrap();

        for t in MON_TABLES {
            let n = copy_table(&src, &dst, t, |_| {}).await.unwrap();
            assert_eq!(n, count(&src, t.name).await.unwrap(), "{}", t.name);
            assert_eq!(count(&dst, t.name).await.unwrap(), n, "{}", t.name);
        }
        let nulls: i64 = sqlx::query_scalar("SELECT CAST(COUNT(*) AS BIGINT) FROM ping_records WHERE rtt_us IS NULL")
            .fetch_one(&dst.pool)
            .await
            .unwrap();
        assert_eq!(nulls, 500);
        let cpu: f64 = sqlx::query_scalar("SELECT cpu FROM metrics").fetch_one(&dst.pool).await.unwrap();
        assert_eq!(cpu, 1.5);
        // The id sequence continues after copied rows.
        sqlx::query(
            "INSERT INTO ssh_events (node_id, seq, ts, username, ip, port, method) VALUES (1, 2, 11, 'root', '1.2.3.4', 22, 'password')",
        )
        .execute(&dst.pool)
        .await
        .unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
