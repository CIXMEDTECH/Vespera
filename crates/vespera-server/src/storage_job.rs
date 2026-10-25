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
        *s = JobStatus { state: "running", started_at: now(), ..Default::default() };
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
                s.error = Some(msg);
                s.finished_at = now();
            }
        });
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
    let what = match &target {
        StorageCfg::Sqlite { path } => format!("sqlite {path}"),
        StorageCfg::Postgres { url } => format!("postgres {}", storage::redact_url(url)),
    };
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
    st.storage_job.update(|s| {
        s.state = if error.is_some() { "failed" } else { "done" };
        s.error = error;
        s.finished_at = now();
    });
}
