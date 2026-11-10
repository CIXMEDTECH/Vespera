//! Backups of the panel's own data and restoring them.
//!
//! A backup is a zip with `manifest.json`, a snapshot of the metadata store
//! (`vespera.db`), installed themes and the custom logo, and optionally a
//! snapshot of a SQLite monitoring store (`metrics.db`). A restore is staged in
//! `restore-pending/` and swapped in by [`apply_pending`] when the panel starts
//! again; the files it replaces are kept in `pre-restore-<time>/`.

use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use zip::write::SimpleFileOptions;

use crate::db::storage::{StorageCfg, sqlite_url};
use crate::db::{Db, Kind, migrate, now};
use crate::state::St;

pub const FORMAT: u32 = 1;
const MANIFEST: &str = "manifest.json";
const META: &str = "vespera.db";
const METRICS: &str = "metrics.db";
const DIRS: &[&str] = &["themes", "branding", "plugins"];
const PENDING: &str = "restore-pending";
/// Largest backup accepted for a restore.
pub const MAX_UPLOAD: u64 = 4 << 30;

#[derive(Debug, Serialize, Deserialize)]
pub struct Manifest {
    pub format: u32,
    pub version: String,
    pub created_at: i64,
    pub meta_schema: i64,
    /// Path of the SQLite monitoring store, relative to the data directory,
    /// when its snapshot is included.
    pub metrics: Option<String>,
}

/// The monitoring store's file inside the data directory, when it is a separate SQLite file there.
pub fn mon_file(st: &St) -> Option<String> {
    if st.mon().kind != Kind::Sqlite || st.mon_is_meta() {
        return None;
    }
    match &*st.storage.read() {
        StorageCfg::Sqlite { path } => {
            let p = Path::new(path.trim());
            (p.is_relative() && !path.contains("..")).then(|| path.trim().to_string())
        }
        StorageCfg::Postgres { .. } => None,
    }
}

async fn snapshot(db: &Db, to: &Path) -> Result<()> {
    let _ = std::fs::remove_file(to);
    sqlx::query("VACUUM INTO $1").bind(to.to_string_lossy().to_string()).execute(&db.pool).await?;
    Ok(())
}

/// Write a backup zip into a temporary file in the data directory and return its path.
pub async fn create(st: &St, with_metrics: bool) -> Result<PathBuf> {
    let work = st.data_dir.join(format!(".backup-{}-{}", now(), std::process::id()));
    std::fs::create_dir_all(&work)?;
    let result = async {
        snapshot(&st.meta, &work.join(META)).await.context("snapshot of the metadata store")?;
        let metrics = if with_metrics { mon_file(st) } else { None };
        if metrics.is_some() {
            snapshot(&st.mon(), &work.join(METRICS)).await.context("snapshot of the monitoring store")?;
        }
        let manifest = Manifest {
            format: FORMAT,
            version: crate::consts::VERSION.to_string(),
            created_at: now(),
            meta_schema: migrate::meta_version(),
            metrics,
        };
        let data_dir = st.data_dir.clone();
        let work2 = work.clone();
        tokio::task::spawn_blocking(move || write_zip(&data_dir, &work2, &manifest)).await?
    }
    .await;
    let _ = std::fs::remove_file(work.join(META));
    let _ = std::fs::remove_file(work.join(METRICS));
    match result {
        Ok(zip) => Ok(zip),
        Err(e) => {
            let _ = std::fs::remove_dir_all(&work);
            Err(e)
        }
    }
}

fn write_zip(data_dir: &Path, work: &Path, manifest: &Manifest) -> Result<PathBuf> {
    let path = work.join("backup.zip");
    let mut zip = zip::ZipWriter::new(File::create(&path)?);
    let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated).large_file(true);
    zip.start_file(MANIFEST, opts)?;
    zip.write_all(&serde_json::to_vec_pretty(manifest)?)?;
    for name in [META, METRICS] {
        let file = work.join(name);
        if file.exists() {
            zip.start_file(name, opts)?;
            std::io::copy(&mut File::open(&file)?, &mut zip)?;
        }
    }
    for dir in DIRS {
        let root = data_dir.join(dir);
        let mut stack = vec![root.clone()];
        while let Some(d) = stack.pop() {
            let Ok(rd) = std::fs::read_dir(&d) else { continue };
            for entry in rd.flatten() {
                let p = entry.path();
                if p.is_dir() {
                    stack.push(p);
                    continue;
                }
                let rel = p.strip_prefix(data_dir)?.to_string_lossy().replace('\\', "/");
                zip.start_file(rel, opts)?;
                std::io::copy(&mut File::open(&p)?, &mut zip)?;
            }
        }
    }
    zip.finish()?;
    Ok(path)
}

/// Check an uploaded backup and unpack it into `restore-pending/`.
pub async fn stage(data_dir: &Path, zip_path: &Path) -> Result<Manifest> {
    let pending = data_dir.join(PENDING);
    let _ = std::fs::remove_dir_all(&pending);
    let (dd, zp) = (data_dir.to_path_buf(), zip_path.to_path_buf());
    let staged = tokio::task::spawn_blocking(move || unpack(&dd, &zp)).await?;
    let manifest = match staged {
        Ok(m) => m,
        Err(e) => {
            let _ = std::fs::remove_dir_all(&pending);
            return Err(e);
        }
    };
    // The snapshot must open and must not come from a newer release.
    let check = async {
        let db = Db::open(&sqlite_url(&pending.join(META))).await?;
        let v: i64 = sqlx::query_scalar("SELECT CAST(COALESCE(MAX(version), 0) AS BIGINT) FROM schema_version")
            .fetch_one(&db.pool)
            .await
            .context("the backup's database has no schema version")?;
        db.pool.close().await;
        ensure!(v <= migrate::meta_version(), "this backup comes from a newer Vespera release");
        Ok(())
    }
    .await;
    if let Err(e) = check {
        let _ = std::fs::remove_dir_all(&pending);
        return Err(e);
    }
    Ok(manifest)
}

fn unpack(data_dir: &Path, zip_path: &Path) -> Result<Manifest> {
    let mut zip = zip::ZipArchive::new(File::open(zip_path)?).context("not a zip file")?;
    let manifest: Manifest = {
        let mut f = zip.by_name(MANIFEST).context("not a Vespera backup (manifest.json missing)")?;
        let mut buf = Vec::new();
        f.read_to_end(&mut buf)?;
        serde_json::from_slice(&buf).context("invalid manifest.json")?
    };
    ensure!(manifest.format == FORMAT, "unsupported backup format {}", manifest.format);
    if let Some(m) = &manifest.metrics {
        ensure!(Path::new(m).is_relative() && !m.contains(".."), "invalid monitoring store path");
    }
    let pending = data_dir.join(PENDING);
    for i in 0..zip.len() {
        let mut f = zip.by_index(i)?;
        if f.is_dir() {
            continue;
        }
        let name = f.enclosed_name().with_context(|| format!("unsafe path in backup: {}", f.name()))?;
        let top = name.components().next().map(|c| c.as_os_str().to_string_lossy().to_string()).unwrap_or_default();
        let allowed = [MANIFEST, META, METRICS].contains(&top.as_str()) || DIRS.contains(&top.as_str());
        if !allowed {
            continue;
        }
        let out = pending.join(&name);
        if let Some(parent) = out.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::io::copy(&mut f, &mut File::create(&out)?)?;
    }
    let mut head = [0u8; 16];
    File::open(pending.join(META))
        .and_then(|mut f| f.read_exact(&mut head))
        .context("the backup has no metadata database")?;
    ensure!(&head == b"SQLite format 3\0", "vespera.db is not a SQLite database");
    if manifest.metrics.is_some() && !pending.join(METRICS).exists() {
        bail!("the backup lists monitoring data but does not contain it");
    }
    Ok(manifest)
}

fn move_aside(from: &Path, aside: &Path) -> Result<()> {
    if from.exists() {
        std::fs::create_dir_all(aside)?;
        let name = from.file_name().context("no file name")?;
        std::fs::rename(from, aside.join(name)).with_context(|| format!("move {} aside", from.display()))?;
    }
    Ok(())
}

fn sqlite_files(path: &Path) -> Vec<PathBuf> {
    ["", "-wal", "-shm"].iter().map(|s| PathBuf::from(format!("{}{s}", path.display()))).collect()
}

/// Swap in a staged restore. Runs at startup, before any store is opened.
pub fn apply_pending(data_dir: &Path) -> Result<()> {
    let pending = data_dir.join(PENDING);
    let Ok(raw) = std::fs::read(pending.join(MANIFEST)) else { return Ok(()) };
    let manifest: Manifest = serde_json::from_slice(&raw).context("invalid restore manifest")?;
    let aside = data_dir.join(format!("pre-restore-{}", chrono::Local::now().format("%Y%m%d-%H%M%S")));
    tracing::warn!(from = manifest.created_at, kept = %aside.display(), "restoring a backup");

    for f in sqlite_files(&data_dir.join(META)) {
        move_aside(&f, &aside)?;
    }
    for (from, to) in sqlite_files(&pending.join(META)).into_iter().zip(sqlite_files(&data_dir.join(META))) {
        if from.exists() {
            std::fs::rename(from, to)?;
        }
    }
    for dir in DIRS {
        move_aside(&data_dir.join(dir), &aside)?;
        if pending.join(dir).exists() {
            std::fs::rename(pending.join(dir), data_dir.join(dir))?;
        }
    }
    if let Some(rel) = &manifest.metrics {
        let target = data_dir.join(rel);
        let mon_aside = aside.join("monitoring");
        for f in sqlite_files(&target) {
            move_aside(&f, &mon_aside)?;
        }
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::rename(pending.join(METRICS), &target)?;
    }
    std::fs::remove_dir_all(&pending)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn roundtrip() {
        let dir = std::env::temp_dir().join(format!("vespera-backup-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("themes/demo")).unwrap();
        std::fs::write(dir.join("themes/demo/index.html"), "old").unwrap();

        // A metadata store with a theme and a logo, zipped up.
        let db = Db::connect_meta(&sqlite_url(&dir.join(META))).await.unwrap();
        let work = dir.join("work");
        std::fs::create_dir_all(&work).unwrap();
        snapshot(&db, &work.join(META)).await.unwrap();
        db.pool.close().await;
        std::fs::create_dir_all(dir.join("branding")).unwrap();
        std::fs::write(dir.join("branding/logo"), "png").unwrap();
        std::fs::write(dir.join("themes/demo/index.html"), "backed up").unwrap();
        let manifest = Manifest { format: FORMAT, version: "x".into(), created_at: 1, meta_schema: 1, metrics: None };
        let zip = write_zip(&dir, &work, &manifest).unwrap();

        // Changes after the backup are undone by the restore and kept aside.
        std::fs::write(dir.join("themes/demo/index.html"), "newer").unwrap();
        stage(&dir, &zip).await.unwrap();
        apply_pending(&dir).unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("themes/demo/index.html")).unwrap(), "backed up");
        assert!(dir.join(META).exists());
        assert!(!dir.join(PENDING).exists());
        let aside = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .find(|e| e.file_name().to_string_lossy().starts_with("pre-restore-"));
        let aside = aside.expect("old files kept").path();
        assert_eq!(std::fs::read_to_string(aside.join("themes/demo/index.html")).unwrap(), "newer");
        // Nothing pending: a no-op.
        apply_pending(&dir).unwrap();

        // Junk is rejected and leaves nothing staged.
        std::fs::write(dir.join("junk.zip"), "nope").unwrap();
        assert!(stage(&dir, &dir.join("junk.zip")).await.is_err());
        assert!(!dir.join(PENDING).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
