//! Where the monitoring store lives, and opening both stores at startup.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use super::{Db, models, transfer};
use crate::config::Config;

/// Settings key holding the monitoring store as JSON.
pub const STORAGE_KEY: &str = "storage";
/// Settings key set once the first-run wizard has been completed.
pub const SETUP_DONE_KEY: &str = "setup_done";

const META_FILE: &str = "vespera.db";
const MON_FILE: &str = "metrics.db";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum StorageCfg {
    /// File path, relative to the data directory unless absolute.
    Sqlite {
        path: String,
    },
    Postgres {
        url: String,
    },
}

impl Default for StorageCfg {
    fn default() -> Self {
        Self::Sqlite { path: MON_FILE.into() }
    }
}

impl StorageCfg {
    /// From a `VESPERA_DATABASE_URL` style URL.
    pub fn from_url(url: &str) -> Self {
        let url = url.trim();
        if url.starts_with("sqlite:") {
            let path = url.trim_start_matches("sqlite://").trim_start_matches("sqlite:");
            Self::Sqlite { path: path.split('?').next().unwrap_or(path).to_string() }
        } else {
            Self::Postgres { url: url.to_string() }
        }
    }

    pub fn url(&self, data_dir: &Path) -> String {
        match self {
            Self::Sqlite { path } => sqlite_url(&resolve(data_dir, path)),
            Self::Postgres { url } => url.trim().to_string(),
        }
    }

    pub fn validate(&self) -> Result<()> {
        match self {
            Self::Sqlite { path } => {
                let p = path.trim();
                anyhow::ensure!(!p.is_empty(), "file name is required");
                anyhow::ensure!(!Path::new(p).components().any(|c| c.as_os_str() == ".."), "path must not contain ..");
            }
            Self::Postgres { url } => {
                let u = url.trim();
                anyhow::ensure!(
                    u.starts_with("postgres://") || u.starts_with("postgresql://"),
                    "expected postgres://user:pass@host:5432/db"
                );
            }
        }
        Ok(())
    }

    /// Copy safe to show in the UI (password hidden).
    pub fn redacted(&self) -> Self {
        match self {
            Self::Postgres { url } => Self::Postgres { url: redact_url(url) },
            other => other.clone(),
        }
    }
}

/// `postgres://user:secret@host/db` -> `postgres://user:***@host/db`.
pub fn redact_url(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else { return url.to_string() };
    let Some((auth, host)) = rest.rsplit_once('@') else { return url.to_string() };
    match auth.split_once(':') {
        Some((user, _)) => format!("{scheme}://{user}:***@{host}"),
        None => url.to_string(),
    }
}

fn resolve(data_dir: &Path, path: &str) -> PathBuf {
    let p = Path::new(path.trim());
    if p.is_absolute() { p.to_path_buf() } else { data_dir.join(p) }
}

pub fn sqlite_url(path: &Path) -> String {
    format!("sqlite://{}?mode=rwc", path.display())
}

pub fn meta_url(data_dir: &Path) -> String {
    sqlite_url(&data_dir.join(META_FILE))
}

pub struct Stores {
    pub meta: Db,
    pub mon: Db,
    pub storage: StorageCfg,
    /// Set by `VESPERA_DATABASE_URL`; cannot be changed from the UI.
    pub locked: bool,
}

/// Open both stores, importing a beta.2 PostgreSQL metadata store on first start.
pub async fn open(cfg: &Config) -> Result<Stores> {
    let meta = open_meta(cfg).await?;
    let (storage, locked) = match env_url(cfg) {
        Some(url) => (StorageCfg::from_url(url), true),
        None => (load_or_init(&meta).await?, false),
    };
    let mon = open_mon(&meta, &storage, &cfg.data_dir).await?;
    Ok(Stores { meta, mon, storage, locked })
}

fn env_url(cfg: &Config) -> Option<&str> {
    cfg.database_url.as_deref().map(str::trim).filter(|u| !u.is_empty())
}

/// The metadata store. Before beta.3 a PostgreSQL panel kept everything in
/// PostgreSQL; on its first start with a local store, copy the metadata over.
pub async fn open_meta(cfg: &Config) -> Result<Db> {
    let path = cfg.data_dir.join(META_FILE);
    if !path.exists()
        && let Some(url) = env_url(cfg).filter(|u| u.starts_with("postgres"))
        && let Err(e) = import_legacy(cfg, url).await
    {
        anyhow::bail!("importing settings from {}: {e:#}", redact_url(url));
    }
    Db::connect_meta(&meta_url(&cfg.data_dir)).await
}

async fn import_legacy(cfg: &Config, url: &str) -> Result<()> {
    let src = Db::open(url).await?;
    if !src.has_table("users").await? || transfer::count(&src, "users").await? == 0 {
        return Ok(());
    }
    tracing::info!("importing users, nodes and settings from {} into the local SQLite store", redact_url(url));
    // Import into a side file and rename it once complete, so a failed import is retried.
    let tmp = cfg.data_dir.join(format!("{META_FILE}.import"));
    let _ = std::fs::remove_file(&tmp);
    let dst = Db::connect_meta(&sqlite_url(&tmp)).await?;
    for t in transfer::META_TABLES {
        sqlx::query(&format!("DELETE FROM {}", t.name)).execute(&dst.pool).await?;
        let n = transfer::copy_table(&src, &dst, t, |_| {}).await.with_context(|| t.name)?;
        tracing::info!(table = t.name, rows = n, "imported");
    }
    // The copied baselines predate migration v4; re-seed traffic like any upgrade.
    sqlx::query("UPDATE nodes SET traffic_boot = 0").execute(&dst.pool).await?;
    models::setting_set(&dst.pool, SETUP_DONE_KEY, "1").await?;
    let storage = serde_json::to_string(&StorageCfg::Postgres { url: url.to_string() })?;
    models::setting_set(&dst.pool, STORAGE_KEY, &storage).await?;
    dst.pool.close().await;
    src.pool.close().await;
    std::fs::rename(&tmp, cfg.data_dir.join(META_FILE)).context("move imported store into place")?;
    Ok(())
}

/// The configured monitoring store; on first start picks and remembers a default.
async fn load_or_init(meta: &Db) -> Result<StorageCfg> {
    let all = models::settings_all(&meta.pool).await?;
    if let Some(s) = all.get(STORAGE_KEY).and_then(|v| serde_json::from_str::<StorageCfg>(v).ok()) {
        return Ok(s);
    }
    // Installs from before the split keep their history in the metadata file.
    let s = if meta.has_table("metrics").await? {
        StorageCfg::Sqlite { path: META_FILE.into() }
    } else {
        StorageCfg::default()
    };
    models::setting_set(&meta.pool, STORAGE_KEY, &serde_json::to_string(&s)?).await?;
    Ok(s)
}

/// Connect a monitoring store; one pointing at the metadata file shares its pool.
pub async fn open_mon(meta: &Db, storage: &StorageCfg, data_dir: &Path) -> Result<Db> {
    let url = storage.url(data_dir);
    let db = if url == meta_url(data_dir) {
        let db = meta.clone();
        super::migrate::run_mon(&db).await?;
        db
    } else {
        Db::connect_mon(&url).await?
    };
    tracing::info!(kind = ?db.kind, "monitoring store ready");
    Ok(db)
}

pub async fn save(meta: &Db, storage: &StorageCfg) -> Result<()> {
    models::setting_set(&meta.pool, STORAGE_KEY, &serde_json::to_string(storage)?).await
}

pub async fn setup_done(meta: &Db) -> Result<bool> {
    Ok(models::settings_all(&meta.pool).await?.contains_key(SETUP_DONE_KEY))
}

pub async fn mark_setup_done(meta: &Db) -> Result<()> {
    models::setting_set(&meta.pool, SETUP_DONE_KEY, "1").await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls() {
        assert_eq!(redact_url("postgres://u:p@h:5432/db"), "postgres://u:***@h:5432/db");
        assert_eq!(redact_url("postgres://h/db"), "postgres://h/db");
        assert_eq!(
            StorageCfg::from_url("sqlite:///data/x.db?mode=rwc"),
            StorageCfg::Sqlite { path: "/data/x.db".into() }
        );
        let dir = Path::new("/data");
        assert_eq!(StorageCfg::default().url(dir), "sqlite:///data/metrics.db?mode=rwc");
        assert!(StorageCfg::Sqlite { path: "../x.db".into() }.validate().is_err());
        assert!(StorageCfg::Postgres { url: "mysql://x".into() }.validate().is_err());
    }

    /// A pre-split SQLite database keeps serving as its own monitoring store.
    #[tokio::test]
    async fn legacy_single_file_layout() {
        let dir = std::env::temp_dir().join(format!("vespera-storage-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        // Simulate a beta.2 database: metadata schema plus monitoring tables and an admin.
        let old = Db::open(&meta_url(&dir)).await.unwrap();
        super::super::migrate::run_meta_upto(&old, 2).await.unwrap();
        super::super::migrate::run_mon(&old).await.unwrap();
        sqlx::query("DROP TABLE mon_schema_version").execute(&old.pool).await.unwrap();
        sqlx::query("DELETE FROM settings").execute(&old.pool).await.unwrap();
        models::user_insert(&old.pool, "admin", "x").await.unwrap();
        sqlx::query("INSERT INTO nodes (uuid, token, name, traffic_boot, created_at) VALUES ('u', 't', 'n', 123, 0)")
            .execute(&old.pool)
            .await
            .unwrap();
        old.pool.close().await;

        let cfg = Config {
            listen: String::new(),
            data_dir: dir.clone(),
            database_url: None,
            admin_username: "admin".into(),
            admin_password: None,
            admin_path: None,
            log: String::new(),
        };
        let s = open(&cfg).await.unwrap();
        assert_eq!(s.storage, StorageCfg::Sqlite { path: "vespera.db".into() });
        assert!(!s.locked);
        assert!(s.meta.has_table("metrics").await.unwrap());
        assert!(setup_done(&s.meta).await.unwrap(), "existing installs skip the wizard");
        let n = &models::nodes_all(&s.meta.pool).await.unwrap()[0];
        assert_eq!((n.traffic_boot, n.traffic_reset.as_str()), (0, "none"), "traffic re-seeds after upgrading");
        drop(s);
        // Reopening is idempotent.
        let s = open(&cfg).await.unwrap();
        assert_eq!(s.storage, StorageCfg::Sqlite { path: "vespera.db".into() });

        // A fresh data directory gets a separate monitoring file and shows the wizard.
        let fresh = dir.join("fresh");
        let cfg = Config { data_dir: fresh.clone(), ..cfg };
        let s = open(&cfg).await.unwrap();
        assert_eq!(s.storage, StorageCfg::default());
        assert!(!s.meta.has_table("metrics").await.unwrap());
        assert!(s.mon.has_table("metrics").await.unwrap());
        assert!(!setup_done(&s.meta).await.unwrap());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
