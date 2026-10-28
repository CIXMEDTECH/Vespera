//! Moving the monitoring store to another database while the panel runs.
//!
//! Writers are paused (rows are held in memory by the db writer), every
//! monitoring table is copied, then the new store is swapped in. Reads keep
//! using the old store until the swap.

use anyhow::{Context, Result};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};

use crate::db::storage::{self, StorageCfg};
use crate::db::{Db, models, now, store_id, transfer};
use crate::state::St;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    /// Copy the current history into the new store.
    Migrate,
    /// Use the new store as it is.
    Fresh,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct JobStatus {
    /// `idle`, `running`, `done` or `failed`.
    pub state: &'static str,
    pub table: String,
    pub copied: u64,
    pub total: u64,
    pub error: Option<String>,
    pub started_at: i64,
    pub finished_at: i64,
    /// `migrate` or `fresh`.
    pub mode: &'static str,
    /// Redacted descriptions of the old and new store.
    pub from: String,
    pub to: String,
}

/// Settings key holding the most recent storage changes (newest first).
pub const HISTORY_KEY: &str = "storage_history";
const HISTORY_LEN: usize = 10;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HistoryEntry {
    pub started_at: i64,
    pub finished_at: i64,
    pub mode: String,
    pub from: String,
    pub to: String,
    pub ok: bool,
    pub rows: u64,
    pub error: Option<String>,
}

pub async fn history(st: &St) -> Vec<HistoryEntry> {
    let all = models::settings_all(&st.meta.pool).await.unwrap_or_default();
    all.get(HISTORY_KEY).and_then(|v| serde_json::from_str(v).ok()).unwrap_or_default()
}

async fn push_history(st: &St, e: HistoryEntry) -> Result<()> {
    let mut h = history(st).await;
    h.insert(0, e);
    h.truncate(HISTORY_LEN);
    models::setting_set(&st.meta.pool, HISTORY_KEY, &serde_json::to_string(&h)?).await
}

/// Human-readable store location with the password hidden.
pub fn describe(s: &StorageCfg) -> String {
    match s {
        StorageCfg::Sqlite { path } => format!("SQLite {path}"),
        StorageCfg::Postgres { url } => format!("PostgreSQL {}", storage::redact_url(url)),
    }
}

/// Why a connection test failed, for targeted hints in the UI.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TestError {
    Invalid,
    Unreachable,
    Tls,
    Auth,
    DbMissing,
    Permission,
    Other,
}

pub fn classify(e: &anyhow::Error) -> TestError {
    for cause in e.chain() {
        if let Some(err) = cause.downcast_ref::<sqlx::Error>() {
            return match err {
                sqlx::Error::Database(d) => match d.code().as_deref() {
                    Some("28P01" | "28000") => TestError::Auth,
                    Some("3D000") => TestError::DbMissing,
                    Some("42501") => TestError::Permission,
                    _ => TestError::Other,
                },
                sqlx::Error::Tls(_) => TestError::Tls,
                sqlx::Error::Io(_) | sqlx::Error::PoolTimedOut => TestError::Unreachable,
                sqlx::Error::Configuration(_) => TestError::Invalid,
                _ => TestError::Other,
            };
        }
    }
    let msg = format!("{e:#}");
    if msg.contains("timed out") {
        TestError::Unreachable
    } else if msg.starts_with("expected postgres://") || msg.contains("is required") || msg.contains("must not") {
        TestError::Invalid
    } else {
        TestError::Other
    }
}

/// Create the database named in a PostgreSQL URL, connecting with the same
/// credentials to the server's maintenance database. Returns false when it already existed.
pub async fn create_pg_database(url: &str) -> Result<bool> {
    use sqlx::Connection;
    let mut u = reqwest::Url::parse(url.trim()).context("invalid URL")?;
    anyhow::ensure!(matches!(u.scheme(), "postgres" | "postgresql"), "expected postgres://user:pass@host:5432/db");
    let name = u.path().trim_start_matches('/').to_string();
    anyhow::ensure!(
        !name.is_empty()
            && name.len() <= 63
            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
            && !name.starts_with(|c: char| c.is_ascii_digit()),
        "database name may only contain letters, digits, _ and -"
    );
    sqlx::any::install_default_drivers();
    let mut last = None;
    for maint in ["postgres", "template1"] {
        u.set_path(&format!("/{maint}"));
        let connect = sqlx::AnyConnection::connect(u.as_str());
        let mut conn = match tokio::time::timeout(std::time::Duration::from_secs(8), connect).await {
            Err(_) => anyhow::bail!("timed out connecting"),
            Ok(Err(e)) => {
                last = Some(e);
                continue;
            }
            Ok(Ok(c)) => c,
        };
        let exists: i64 = sqlx::query_scalar("SELECT CAST(COUNT(*) AS BIGINT) FROM pg_database WHERE datname = $1")
            .bind(&name)
            .fetch_one(&mut conn)
            .await?;
        if exists == 0 {
            sqlx::query(&format!("CREATE DATABASE \"{name}\"")).execute(&mut conn).await?;
        }
        let _ = conn.close().await;
        return Ok(exists == 0);
    }
    Err(last.map(anyhow::Error::from).unwrap_or_else(|| anyhow::anyhow!("cannot connect")))
}

#[derive(Default)]
pub struct Jobs {
    status: Mutex<JobStatus>,
}

impl Jobs {
    pub fn status(&self) -> JobStatus {
        let s = self.status.lock().clone();
        if s.state.is_empty() { JobStatus { state: "idle", ..s } } else { s }
    }

    fn update(&self, f: impl FnOnce(&mut JobStatus)) {
        f(&mut self.status.lock());
    }
}

/// The target already holds monitoring rows; copying into it needs `wipe`.
#[derive(Debug)]
pub struct NotEmpty(pub u64);

impl std::fmt::Display for NotEmpty {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "the target database already holds {} monitoring rows", self.0)
    }
}

impl std::error::Error for NotEmpty {}

/// Check that a store can be reached; returns its backend name.
pub async fn test(target: &StorageCfg, st: &St) -> Result<&'static str> {
    use sqlx::Connection;
    target.validate()?;
    sqlx::any::install_default_drivers();
    // One direct connection: a pool would keep retrying until its acquire timeout.
    let connect = sqlx::AnyConnection::connect(&target.url(&st.data_dir));
    let mut conn = tokio::time::timeout(std::time::Duration::from_secs(8), connect)
        .await
        .map_err(|_| anyhow::anyhow!("timed out connecting"))??;
    sqlx::query("SELECT 1").execute(&mut conn).await?;
    let _ = conn.close().await;
    Ok(match target {
        StorageCfg::Sqlite { .. } => "sqlite",
        StorageCfg::Postgres { .. } => "postgres",
    })
}

/// Validate, connect and prepare the target, then run the switch in the background.
pub async fn start(st: &St, target: StorageCfg, mode: Mode, wipe: bool) -> Result<()> {
    let new = begin(st, &target, mode, wipe).await?;
    let st = st.clone();
    tokio::spawn(async move {
        let r = finish(&st, target, new, mode).await;
        end(&st, r);
    });
    Ok(())
}

/// Like [`start`] but waits for completion.
pub async fn run(st: &St, target: StorageCfg, mode: Mode, wipe: bool) -> Result<()> {
    let new = begin(st, &target, mode, wipe).await?;
    let r = finish(st, target, new, mode).await;
    let out = r.as_ref().map(|_| ()).map_err(|e| anyhow::anyhow!("{e:#}"));
    end(st, r);
    out
}

async fn begin(st: &St, target: &StorageCfg, mode: Mode, wipe: bool) -> Result<Db> {
    anyhow::ensure!(!st.storage_locked, "the monitoring database is set by VESPERA_DATABASE_URL");
    target.validate()?;
    anyhow::ensure!(
        target.url(&st.data_dir) != st.storage.read().url(&st.data_dir),
        "this is the database currently in use"
    );
    {
        let mut s = st.storage_job.status.lock();
        anyhow::ensure!(s.state != "running", "a migration is already running");
        *s = JobStatus {
            state: "running",
            started_at: now(),
            mode: if mode == Mode::Migrate { "migrate" } else { "fresh" },
            from: describe(&st.storage.read()),
            to: describe(target),
            ..Default::default()
        };
    }
    let r = prepare(st, target, mode, wipe).await;
    if let Err(e) = &r {
        let msg = format!("{e:#}");
        let needs_confirm = e.is::<NotEmpty>();
        st.storage_job.update(|s| {
            if needs_confirm {
                // Not a failure: the UI asks whether to wipe the target.
                *s = JobStatus::default();
            } else {
                s.state = "failed";
                s.error = Some(msg.clone());
                s.finished_at = now();
            }
        });
        if !needs_confirm {
            let s = st.storage_job.status();
            let entry = HistoryEntry {
                started_at: s.started_at,
                finished_at: s.finished_at,
                mode: s.mode.into(),
                from: s.from,
                to: s.to,
                ok: false,
                rows: 0,
                error: Some(msg),
            };
            if let Err(e) = push_history(st, entry).await {
                tracing::warn!("saving storage history: {e:#}");
            }
        }
    }
    r
}

async fn prepare(st: &St, target: &StorageCfg, mode: Mode, wipe: bool) -> Result<Db> {
    test(target, st).await?;
    let new = storage::open_mon(&st.meta, target, &st.data_dir).await.context("connect")?;
    anyhow::ensure!(store_id(&new).await? != store_id(&st.mon()).await?, "this is the database currently in use");
    let mut rows = 0;
    for t in transfer::MON_TABLES {
        rows += transfer::count(&new, t.name).await?;
    }
    if rows > 0 {
        if wipe {
            for t in transfer::MON_TABLES {
                sqlx::query(&format!("DELETE FROM {}", t.name)).execute(&new.pool).await?;
            }
        } else if mode == Mode::Migrate {
            return Err(NotEmpty(rows).into());
        }
    }
    Ok(new)
}

async fn finish(st: &St, target: StorageCfg, new: Db, mode: Mode) -> Result<()> {
    let old = st.mon();
    let _paused = st.mon_db.pause_writes().await;
    if mode == Mode::Migrate {
        let mut total = 0;
        for t in transfer::MON_TABLES {
            total += transfer::count(&old, t.name).await?;
        }
        st.storage_job.update(|s| s.total = total);
        let mut done = 0;
        for t in transfer::MON_TABLES {
            st.storage_job.update(|s| s.table = t.name.into());
            let n = transfer::copy_table(&old, &new, t, |n| st.storage_job.update(|s| s.copied = done + n))
                .await
                .with_context(|| t.name)?;
            done += n;
        }
    }
    storage::save(&st.meta, &target).await?;
    st.mon_db.set(new);
    *st.storage.write() = target.clone();
    let what = describe(&target);
    let how = if mode == Mode::Migrate { "migrated" } else { "switched" };
    models::audit(&st.meta.pool, "storage_changed", &format!("{how} to {what}"), "").await;
    tracing::info!("monitoring store {how} to {what}");
    Ok(())
}

fn end(st: &St, r: Result<()>) {
    let error = r.err().map(|e| {
        tracing::error!("monitoring store change failed: {e:#}");
        format!("{e:#}")
    });
    let mut done = JobStatus::default();
    st.storage_job.update(|s| {
        s.state = if error.is_some() { "failed" } else { "done" };
        s.error = error;
        s.finished_at = now();
        done = s.clone();
    });
    let st = st.clone();
    tokio::spawn(async move {
        let entry = HistoryEntry {
            started_at: done.started_at,
            finished_at: done.finished_at,
            mode: done.mode.into(),
            from: done.from,
            to: done.to,
            ok: done.error.is_none(),
            rows: done.copied,
            error: done.error,
        };
        if let Err(e) = push_history(&st, entry).await {
            tracing::warn!("saving storage history: {e:#}");
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn create_database_rejects_bad_names() {
        for url in ["mysql://h/db", "postgres://u:p@h:5432/", "postgres://u:p@h/a;drop", "postgres://u:p@h/1db"] {
            assert!(create_pg_database(url).await.is_err(), "{url}");
        }
    }

    #[test]
    fn classifies_errors() {
        assert_eq!(classify(&anyhow::anyhow!("timed out connecting")), TestError::Unreachable);
        let io = sqlx::Error::Io(std::io::Error::from(std::io::ErrorKind::ConnectionRefused));
        assert_eq!(classify(&anyhow::Error::from(io).context("connect")), TestError::Unreachable);
        let bad = StorageCfg::Postgres { url: "mysql://x".into() }.validate().unwrap_err();
        assert_eq!(classify(&bad), TestError::Invalid);
    }
}
