//! Storage layer over `sqlx::Any`, so SQLite and PostgreSQL share one code path.
//!
//! Two stores: the metadata store (users, nodes, rules, settings, ...) is always
//! SQLite in the data directory; the monitoring store (metrics, pings, traffic,
//! SSH events) is SQLite or PostgreSQL and can be swapped at runtime.
//!
//! Rules for portable SQL in this crate:
//! - placeholders are `$1, $2, ...` (understood by both backends);
//! - integers are BIGINT and decoded as `i64`, booleans are stored as 0/1;
//! - every `AVG`/`SUM` is wrapped in an explicit `CAST` (PostgreSQL would
//!   otherwise return NUMERIC, which `Any` cannot decode).

pub mod compact;
pub mod migrate;
pub use migrate::store_id;
pub mod models;
pub mod report;
pub mod storage;
pub mod transfer;
pub mod writer;

use std::str::FromStr;
use std::time::Duration;

use anyhow::{Context, Result};
use parking_lot::RwLock;
use sqlx::any::{AnyConnectOptions, AnyPoolOptions};
use sqlx::{AnyPool, Executor};
use tokio::sync::{RwLock as GateLock, RwLockReadGuard, RwLockWriteGuard};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Sqlite,
    Postgres,
}

#[derive(Clone)]
pub struct Db {
    pub pool: AnyPool,
    pub kind: Kind,
}

impl Db {
    /// Open the metadata store and bring its schema up to date.
    pub async fn connect_meta(url: &str) -> Result<Self> {
        let db = Self::open(url).await?;
        migrate::run_meta(&db).await?;
        Ok(db)
    }

    /// Open a monitoring store and bring its schema up to date.
    pub async fn connect_mon(url: &str) -> Result<Self> {
        let db = Self::open(url).await?;
        migrate::run_mon(&db).await?;
        Ok(db)
    }

    /// Connect without running migrations.
    pub async fn open(url: &str) -> Result<Self> {
        sqlx::any::install_default_drivers();
        let kind = if url.starts_with("postgres://") || url.starts_with("postgresql://") {
            Kind::Postgres
        } else if url.starts_with("sqlite:") {
            Kind::Sqlite
        } else {
            anyhow::bail!("unsupported database url (expected sqlite:// or postgres://)");
        };
        if kind == Kind::Sqlite {
            let path = url.trim_start_matches("sqlite://").trim_start_matches("sqlite:");
            let path = path.split('?').next().unwrap_or(path);
            if let Some(parent) = std::path::Path::new(path).parent()
                && !parent.as_os_str().is_empty()
            {
                std::fs::create_dir_all(parent).with_context(|| format!("create {}", parent.display()))?;
            }
        }
        let opts = AnyConnectOptions::from_str(url).context("parse database url")?;
        let pool = AnyPoolOptions::new()
            .max_connections(if kind == Kind::Sqlite { 4 } else { 16 })
            .acquire_timeout(Duration::from_secs(15))
            .after_connect(move |conn, _| {
                Box::pin(async move {
                    if kind == Kind::Sqlite {
                        conn.execute("PRAGMA journal_mode = WAL").await?;
                        conn.execute("PRAGMA synchronous = NORMAL").await?;
                        conn.execute("PRAGMA busy_timeout = 5000").await?;
                        conn.execute("PRAGMA temp_store = MEMORY").await?;
                        conn.execute("PRAGMA cache_size = -16000").await?;
                    }
                    Ok(())
                })
            })
            .connect_with(opts)
            .await
            .context("connect database")?;
        Ok(Self { pool, kind })
    }

    /// Whether `table` exists in this database.
    pub async fn has_table(&self, table: &str) -> Result<bool> {
        let sql = match self.kind {
            Kind::Sqlite => "SELECT CAST(COUNT(*) AS BIGINT) FROM sqlite_master WHERE type = 'table' AND name = $1",
            Kind::Postgres => {
                "SELECT CAST(COUNT(*) AS BIGINT) FROM information_schema.tables WHERE table_schema = current_schema() AND table_name = $1"
            }
        };
        Ok(sqlx::query_scalar::<_, i64>(sql).bind(table).fetch_one(&self.pool).await? > 0)
    }

    /// Database size in bytes, best effort.
    pub async fn size(&self) -> i64 {
        let sql = match self.kind {
            Kind::Sqlite => {
                "SELECT CAST(page_count * page_size AS BIGINT) FROM pragma_page_count(), pragma_page_size()"
            }
            Kind::Postgres => "SELECT CAST(pg_database_size(current_database()) AS BIGINT)",
        };
        sqlx::query_scalar::<_, i64>(sql).fetch_one(&self.pool).await.unwrap_or(0)
    }

    pub async fn vacuum(&self) -> Result<()> {
        match self.kind {
            Kind::Sqlite => {
                self.pool.execute("VACUUM").await?;
            }
            Kind::Postgres => {
                self.pool.execute("VACUUM ANALYZE").await?;
            }
        }
        Ok(())
    }
}

/// The monitoring store: swappable at runtime, with a gate that pauses writers
/// while data is being moved to a new store.
pub struct MonDb {
    cur: RwLock<Db>,
    gate: GateLock<()>,
}

impl MonDb {
    pub fn new(db: Db) -> Self {
        Self { cur: RwLock::new(db), gate: GateLock::new(()) }
    }

    pub fn get(&self) -> Db {
        self.cur.read().clone()
    }

    pub fn set(&self, db: Db) {
        *self.cur.write() = db;
    }

    /// Permission to write to the current store; `None` while a migration holds the gate.
    pub fn try_write_access(&self) -> Option<RwLockReadGuard<'_, ()>> {
        self.gate.try_read().ok()
    }

    /// Blocks writers until the guard is dropped.
    pub async fn pause_writes(&self) -> RwLockWriteGuard<'_, ()> {
        self.gate.write().await
    }
}

/// `($1,$2,$3),($4,$5,$6),...` for multi-row inserts.
pub fn values_placeholders(rows: usize, cols: usize) -> String {
    let mut s = String::with_capacity(rows * cols * 4);
    let mut n = 1;
    for r in 0..rows {
        if r > 0 {
            s.push(',');
        }
        s.push('(');
        for c in 0..cols {
            if c > 0 {
                s.push(',');
            }
            s.push('$');
            s.push_str(&n.to_string());
            n += 1;
        }
        s.push(')');
    }
    s
}

pub fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

/// Tests sharing `VESPERA_TEST_DATABASE_URL` take this so their migrations do not race.
#[cfg(test)]
pub static TEST_DB_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

#[cfg(test)]
mod tests {
    #[test]
    fn placeholders() {
        assert_eq!(super::values_placeholders(2, 2), "($1,$2),($3,$4)");
    }
}
