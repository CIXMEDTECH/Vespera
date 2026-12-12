//! The plugin market: a catalog of plugins kept in a repository of its own
//! (`CIXMEDTECH/Vespera-Plugin-Market` by default, any URL in the settings), listing
//! each plugin's metadata, where its package is and the package's SHA-256.
//! Packages stay with their authors; the panel downloads one, checks the digest
//! and installs it like an uploaded zip, so it still has to be approved.

use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::{Manifest, check_vespera, valid_id};
use crate::db::{models, now};
use crate::state::St;
use crate::themes::Text;

/// Where the catalog is unless the settings say otherwise.
pub const DEFAULT_URL: &str = "https://raw.githubusercontent.com/CIXMEDTECH/Vespera-Plugin-Market/main/v1.json";
/// The catalog format this panel reads.
pub const SCHEMA: u64 = 1;
/// A catalog is fetched again after this long, or when asked to.
const FRESH_SECS: i64 = 600;
const MAX_CATALOG: usize = 4 << 20;
/// A package is unpacked to at most 10 MB; compressed it is smaller.
const MAX_PACKAGE: usize = 16 << 20;
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(120);

/// One plugin in the catalog.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Entry {
    /// The plugin's `id`, the same as in its `vespera-plugin.json`.
    pub id: String,
    pub name: Text,
    pub description: Text,
    pub author: Text,
    /// `notify`, `monitoring`, `report`, `integration`, `security`, `display`, `utility`, or empty.
    pub category: String,
    pub icon: String,
    pub version: String,
    /// The panel version it needs, as in the manifest, e.g. `>=0.1.0-beta.8.4`.
    pub vespera: String,
    /// Project page.
    pub url: String,
    /// The zip, an absolute http(s) URL.
    pub download: String,
    /// Lowercase SHA-256 of that exact zip.
    pub sha256: String,
    /// What the manifest asks for, shown before installing; the manifest itself decides.
    pub permissions: Vec<String>,
    /// Size of the zip in bytes, when known.
    pub size: Option<u64>,
}

impl Entry {
    fn check(&self) -> Result<()> {
        if !valid_id(&self.id) {
            bail!("bad id {:?}", self.id);
        }
        if crate::agent_release::parse_version(&self.version).is_none() {
            bail!("{}: bad version {:?}", self.id, self.version);
        }
        if !(self.download.starts_with("https://") || self.download.starts_with("http://")) {
            bail!("{}: the download must be an http(s) URL", self.id);
        }
        if self.sha256.len() != 64 || !self.sha256.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b)) {
            bail!("{}: sha256 must be 64 lowercase hex digits", self.id);
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Default)]
pub struct Catalog {
    pub url: String,
    pub updated_at: String,
    pub plugins: Vec<Entry>,
    /// Entries left out because they were malformed.
    pub skipped: Vec<String>,
}

/// Read a catalog: `{ "schema": 1, "updated_at": "...", "plugins": [...] }`.
pub fn parse_catalog(url: &str, raw: &[u8]) -> Result<Catalog> {
    let v: Value = serde_json::from_slice(raw).context("the catalog is not JSON")?;
    let schema = v.get("schema").and_then(Value::as_u64).unwrap_or(0);
    if schema != SCHEMA {
        bail!("the catalog has format {schema}; this panel reads format {SCHEMA}");
    }
    let list = v.get("plugins").and_then(Value::as_array).ok_or_else(|| anyhow!("the catalog lists no plugins"))?;
    let mut out = Catalog {
        url: url.to_string(),
        updated_at: v.get("updated_at").and_then(Value::as_str).unwrap_or_default().to_string(),
        ..Default::default()
    };
    for item in list {
        let entry = serde_json::from_value::<Entry>(item.clone()).map_err(anyhow::Error::from).and_then(|e| {
            e.check()?;
            Ok(e)
        });
        match entry {
            Ok(e) if out.plugins.iter().any(|p| p.id == e.id) => out.skipped.push(format!("{}: listed twice", e.id)),
            Ok(e) => out.plugins.push(e),
            Err(e) => out.skipped.push(format!("{e:#}")),
        }
    }
    Ok(out)
}

/// The catalog as last fetched.
#[derive(Default)]
pub struct Market {
    state: RwLock<State>,
    /// One fetch at a time.
    fetching: tokio::sync::Mutex<()>,
}

#[derive(Default, Clone)]
struct State {
    catalog: Option<Catalog>,
    fetched_at: i64,
    error: Option<String>,
}

/// The settings' catalog URL, or the default one.
pub fn catalog_url(st: &St) -> String {
    let u = st.settings().plugin_market_url.trim().to_string();
    if u.is_empty() { DEFAULT_URL.to_string() } else { u }
}

/// URLs to try for something on GitHub: straight first, then through the download
/// mirror of the settings (`mirror_first` turns that around).
fn sources(st: &St, url: &str, mirror_first: bool) -> Vec<String> {
    let mirror = st.settings().install_mirror.trim().to_string();
    let on_github =
        ["https://github.com/", "https://raw.githubusercontent.com/", "https://objects.githubusercontent.com/"]
            .iter()
            .any(|p| url.starts_with(p));
    let mut v = vec![url.to_string()];
    if !mirror.is_empty() && on_github {
        let m = format!("{mirror}{url}");
        if mirror_first { v.insert(0, m) } else { v.push(m) }
    }
    v
}

/// GET `url` into memory, refusing more than `max` bytes.
async fn download(http: &reqwest::Client, url: &str, max: usize, timeout: Duration) -> Result<Vec<u8>> {
    let mut resp = http.get(url).timeout(timeout).send().await?.error_for_status()?;
    if resp.content_length().is_some_and(|n| n > max as u64) {
        bail!("larger than {} MiB", max >> 20);
    }
    let mut out = Vec::new();
    while let Some(chunk) = resp.chunk().await? {
        if out.len() + chunk.len() > max {
            bail!("larger than {} MiB", max >> 20);
        }
        out.extend_from_slice(&chunk);
    }
    Ok(out)
}

impl Market {
    /// The catalog, fetched again when it is older than a few minutes or `refresh` is set.
    pub async fn catalog(&self, st: &St, refresh: bool) -> (Option<Catalog>, i64, Option<String>) {
        let url = catalog_url(st);
        let stale =
            |s: &State| refresh || s.catalog.as_ref().is_none_or(|c| c.url != url) || now() - s.fetched_at > FRESH_SECS;
        if stale(&self.state.read()) {
            let _one = self.fetching.lock().await;
            // Someone else may have fetched it while this waited.
            if stale(&self.state.read()) || refresh {
                let fetched = self.fetch(st, &url).await;
                let mut s = self.state.write();
                s.fetched_at = now();
                match fetched {
                    Ok(c) => {
                        if !c.skipped.is_empty() {
                            tracing::warn!("plugin market: left out {}", c.skipped.join("; "));
                        }
                        s.catalog = Some(c);
                        s.error = None;
                    }
                    Err(e) => {
                        // Keep what was there: an old list is better than none.
                        s.error = Some(format!("{e:#}"));
                        if s.catalog.as_ref().is_some_and(|c| c.url != url) {
                            s.catalog = None;
                        }
                    }
                }
            }
        }
        let s = self.state.read().clone();
        (s.catalog, s.fetched_at, s.error)
    }

    async fn fetch(&self, st: &St, url: &str) -> Result<Catalog> {
        if !(url.starts_with("https://") || url.starts_with("http://")) {
            bail!("the market address must be an http(s) URL");
        }
        // The catalog holds the digests that vouch for packages: straight from its
        // source first, the mirror only when that fails.
        let mut last = anyhow!("nowhere to fetch the catalog from");
        for u in sources(st, url, false) {
            match download(&st.http, &u, MAX_CATALOG, Duration::from_secs(20)).await {
                Ok(raw) => return parse_catalog(url, &raw),
                Err(e) => last = e.context(format!("cannot fetch {u}")),
            }
        }
        Err(last)
    }

    /// The entry for `id` in the current catalog.
    pub async fn entry(&self, st: &St, id: &str) -> Result<Entry> {
        let (catalog, _, error) = self.catalog(st, false).await;
        let catalog =
            catalog.ok_or_else(|| anyhow!("the plugin market is unavailable: {}", error.unwrap_or_default()))?;
        catalog.plugins.into_iter().find(|p| p.id == id).ok_or_else(|| anyhow!("{id} is not in the plugin market"))
    }
}

/// Download a package of the market and check it is the one the catalog vouches for.
pub async fn fetch_package(st: &St, entry: &Entry) -> Result<Vec<u8>> {
    check_vespera(&entry.vespera, crate::consts::VERSION)?;
    let mut last = anyhow!("nowhere to download {} from", entry.id);
    // The digest decides, so a mirror may go first.
    for u in sources(st, &entry.download, true) {
        match download(&st.http, &u, MAX_PACKAGE, DOWNLOAD_TIMEOUT).await {
            Ok(data) => {
                let got = hex::encode(Sha256::digest(&data));
                if got == entry.sha256 {
                    return Ok(data);
                }
                last = anyhow!("the package from {u} has SHA-256 {got}, the market says {}", entry.sha256);
            }
            Err(e) => last = e.context(format!("cannot download {u}")),
        }
    }
    Err(last)
}

/// Install (or upgrade to) the market's version of `id`.
pub async fn install(st: &St, id: &str) -> Result<Manifest> {
    let entry = st.plugins.market.entry(st, id).await?;
    let data = fetch_package(st, &entry).await?;
    st.plugins.install(st, &data, Some((&entry.id, &entry.version))).await
}

/// The catalog for the admin UI, each plugin with what is installed of it.
pub async fn listing(st: &St, refresh: bool) -> Result<Value> {
    let (catalog, fetched_at, error) = st.plugins.market.catalog(st, refresh).await;
    let installed = models::plugins_all(&st.meta.pool).await?;
    let plugins: Vec<Value> = catalog
        .as_ref()
        .map(|c| c.plugins.as_slice())
        .unwrap_or_default()
        .iter()
        .map(|e| {
            let row = installed.iter().find(|r| r.id == e.id);
            // A plugin whose files are gone has a version on record but nothing to run.
            let present = row.is_some() && st.plugins.manifest(&e.id).is_ok();
            let current = row.filter(|_| present).map(|r| r.version.clone());
            let update = current.as_deref().is_some_and(|v| crate::agent_release::is_newer(&e.version, v));
            let incompatible = check_vespera(&e.vespera, crate::consts::VERSION).err().map(|e| format!("{e:#}"));
            let mut v = json!(e);
            v["installed"] = json!(current);
            v["update"] = json!(update);
            v["incompatible"] = json!(incompatible);
            v
        })
        .collect();
    Ok(json!({
        "url": catalog_url(st),
        "default_url": DEFAULT_URL,
        "updated_at": catalog.as_ref().map(|c| c.updated_at.clone()),
        "fetched_at": fetched_at,
        "error": error,
        "skipped": catalog.as_ref().map(|c| c.skipped.len()).unwrap_or(0),
        "plugins": plugins,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: &str) -> Value {
        json!({
            "id": id, "name": {"zh": "演示", "en": "Demo"}, "version": "1.0.0",
            "download": format!("https://example.com/{id}.zip"), "sha256": "a".repeat(64),
        })
    }

    #[test]
    fn reads_a_catalog_and_leaves_out_bad_entries() {
        let raw = json!({
            "schema": 1, "updated_at": "2026-11-16T00:00:00Z",
            "plugins": [
                entry("good"),
                entry("good"),
                {"id": "Bad", "version": "1.0.0", "download": "https://x/y.zip", "sha256": "a".repeat(64)},
                {"id": "nosum", "version": "1.0.0", "download": "https://x/y.zip", "sha256": "A".repeat(64)},
                {"id": "ftp", "version": "1.0.0", "download": "ftp://x/y.zip", "sha256": "a".repeat(64)},
                {"id": "ver", "version": "one", "download": "https://x/y.zip", "sha256": "a".repeat(64)},
                {"id": "market", "version": "1.0.0", "download": "https://x/y.zip", "sha256": "a".repeat(64)},
            ],
        });
        let c = parse_catalog("u", raw.to_string().as_bytes()).unwrap();
        assert_eq!(c.plugins.len(), 1);
        assert_eq!(c.plugins[0].id, "good");
        assert_eq!(c.skipped.len(), 6, "{:?}", c.skipped);
        assert_eq!(c.updated_at, "2026-11-16T00:00:00Z");
    }

    #[test]
    fn refuses_other_formats() {
        assert!(parse_catalog("u", b"[]").is_err());
        assert!(parse_catalog("u", br#"{"schema":2,"plugins":[]}"#).is_err());
        assert!(parse_catalog("u", br#"{"schema":1}"#).is_err());
        assert!(parse_catalog("u", b"not json").is_err());
    }

    #[test]
    fn version_requirements() {
        assert!(check_vespera("", "0.1.0").is_ok());
        assert!(check_vespera(">=0.1.0-beta.8", "0.1.0-beta.9").is_ok());
        assert!(check_vespera(">=0.1.0-beta.10", "0.1.0-beta.9").is_err());
        assert!(check_vespera(">=0.1.0-beta.8.3", "0.1.0-beta.8.4").is_ok());
        assert!(check_vespera(">=0.1.0-beta.8.4", "0.1.0-beta.8.3").is_err());
        assert!(check_vespera(">=0.1.0-beta.8.3", "0.1.0").is_ok(), "a release is newer than its betas");
        assert!(check_vespera(">=99.0.0", "dev").is_ok(), "development builds run anything");
        assert!(check_vespera(">=soon", "0.1.0").is_err());
    }
}
