//! Offline IP -> country lookups.
//!
//! Uses `data/geoip/custom.mmdb` when present (e.g. MaxMind GeoLite2-Country),
//! otherwise downloads the free DB-IP "IP to Country Lite" database (CC BY 4.0)
//! and refreshes it monthly. Lookups never leave the machine.

use std::io::Read;
use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use anyhow::{Context, Result};
use chrono::{Datelike, Utc};
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};

use crate::db::models::Node;
use crate::state::St;

const DBIP_FILE: &str = "dbip-country-lite.mmdb";
const CUSTOM_FILE: &str = "custom.mmdb";
const REFRESH_AFTER: Duration = Duration::from_secs(30 * 86400);

type Reader = maxminddb::Reader<Vec<u8>>;

#[derive(Debug, Clone, Default, Serialize)]
pub struct GeoStatus {
    pub enabled: bool,
    pub loaded: bool,
    /// `dbip`, `custom` or empty.
    pub source: String,
    pub database_type: String,
    /// Unix seconds the database was built.
    pub build_epoch: u64,
    pub error: Option<String>,
}

pub struct GeoIp {
    dir: PathBuf,
    reader: RwLock<Option<Arc<Reader>>>,
    status: RwLock<GeoStatus>,
}

#[derive(Deserialize)]
struct Record<'a> {
    #[serde(borrow, default)]
    country: Option<Iso<'a>>,
    #[serde(borrow, default)]
    registered_country: Option<Iso<'a>>,
}

#[derive(Deserialize)]
struct Iso<'a> {
    #[serde(borrow, default)]
    iso_code: Option<&'a str>,
}

fn is_public(ip: &IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => {
            !(v.is_private() || v.is_loopback() || v.is_link_local() || v.is_unspecified() || v.is_documentation())
        }
        IpAddr::V6(v) => {
            let seg = v.segments()[0];
            !(v.is_loopback()
                || v.is_unspecified()
                || (seg & 0xfe00) == 0xfc00
                || (seg & 0xffc0) == 0xfe80
                || seg == 0x2001 && v.segments()[1] == 0x0db8)
        }
    }
}

impl GeoIp {
    pub fn new(data_dir: &std::path::Path) -> Self {
        Self { dir: data_dir.join("geoip"), reader: RwLock::new(None), status: RwLock::new(GeoStatus::default()) }
    }

    pub fn status(&self) -> GeoStatus {
        self.status.read().clone()
    }

    pub fn is_dbip(&self) -> bool {
        let s = self.status.read();
        s.loaded && s.source == "dbip"
    }

    /// ISO 3166 country code for a public IP address.
    pub fn country(&self, ip: &str) -> Option<String> {
        let addr: IpAddr = ip.trim().trim_start_matches('[').trim_end_matches(']').parse().ok()?;
        if !is_public(&addr) {
            return None;
        }
        let reader = self.reader.read().clone()?;
        let rec: Record = reader.lookup(addr).ok()??;
        rec.country.or(rec.registered_country)?.iso_code.map(str::to_string)
    }

    /// Country of a node, from its IPv4 or else IPv6 address.
    pub fn node_region(&self, n: &Node) -> Option<String> {
        n.ipv4.as_deref().and_then(|ip| self.country(ip)).or_else(|| n.ipv6.as_deref().and_then(|ip| self.country(ip)))
    }

    fn load_file(&self, file: &str, source: &str) -> Result<()> {
        let path = self.dir.join(file);
        let reader = Reader::open_readfile(&path).with_context(|| format!("open {}", path.display()))?;
        let mut s = self.status.write();
        s.loaded = true;
        s.source = source.into();
        s.database_type = reader.metadata.database_type.clone();
        s.build_epoch = reader.metadata.build_epoch;
        s.error = None;
        *self.reader.write() = Some(Arc::new(reader));
        tracing::info!(source, path = %path.display(), "GeoIP database loaded");
        Ok(())
    }

    /// Load whatever is on disk. Returns true when a database is active.
    pub fn load_local(&self) -> bool {
        for (file, source) in [(CUSTOM_FILE, "custom"), (DBIP_FILE, "dbip")] {
            if self.dir.join(file).is_file() {
                match self.load_file(file, source) {
                    Ok(()) => return true,
                    Err(e) => self.status.write().error = Some(format!("{e:#}")),
                }
            }
        }
        false
    }

    pub fn unload(&self) {
        *self.reader.write() = None;
        let mut s = self.status.write();
        s.loaded = false;
        s.source.clear();
    }

    fn needs_download(&self) -> bool {
        if self.dir.join(CUSTOM_FILE).is_file() {
            return false;
        }
        let age = std::fs::metadata(self.dir.join(DBIP_FILE))
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| SystemTime::now().duration_since(t).ok());
        age.is_none_or(|a| a > REFRESH_AFTER)
    }

    /// Download the current DB-IP country database (falls back to last month's).
    pub async fn download(&self, http: &reqwest::Client) -> Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        let now = Utc::now();
        let prev = now.with_day(1).unwrap_or(now) - chrono::Duration::days(1);
        let mut last_err = anyhow::anyhow!("no download attempted");
        for (y, m) in [(now.year(), now.month()), (prev.year(), prev.month())] {
            let url = format!("https://download.db-ip.com/free/dbip-country-lite-{y}-{m:02}.mmdb.gz");
            let attempt = async {
                let gz =
                    http.get(&url).timeout(Duration::from_secs(180)).send().await?.error_for_status()?.bytes().await?;
                let mut raw = Vec::with_capacity(gz.len() * 3);
                flate2::read::GzDecoder::new(&gz[..]).read_to_end(&mut raw)?;
                // Validate before replacing the current file.
                Reader::from_source(raw.clone()).context("downloaded file is not a valid mmdb")?;
                let tmp = self.dir.join(format!("{DBIP_FILE}.tmp"));
                std::fs::write(&tmp, &raw)?;
                std::fs::rename(&tmp, self.dir.join(DBIP_FILE))?;
                Ok::<_, anyhow::Error>(())
            };
            match attempt.await {
                Ok(()) => {
                    tracing::info!(%url, "GeoIP database downloaded");
                    return self.load_file(DBIP_FILE, "dbip");
                }
                Err(e) => last_err = e.context(url),
            }
        }
        self.status.write().error = Some(format!("{last_err:#}"));
        Err(last_err)
    }
}

/// Recompute every node's region from the current database.
pub fn refresh_regions(st: &St) {
    let regions: Vec<(i64, Option<String>)> =
        st.hub.with(|m| m.iter().map(|(id, l)| (*id, st.geoip.node_region(&l.node))).collect());
    for (id, r) in regions {
        st.hub.set_region(id, r);
    }
}

/// Apply the `geoip_enabled` setting: load or download the database, or unload it.
pub async fn sync(st: &St, force_download: bool) -> Result<()> {
    let enabled = st.settings().geoip_enabled;
    st.geoip.status.write().enabled = enabled;
    if !enabled {
        st.geoip.unload();
        refresh_regions(st);
        return Ok(());
    }
    let loaded = st.geoip.load_local();
    let result =
        if force_download || !loaded || st.geoip.needs_download() { st.geoip.download(&st.http).await } else { Ok(()) };
    refresh_regions(st);
    result
}

pub fn spawn(st: St) {
    tokio::spawn(async move {
        loop {
            if let Err(e) = sync(&st, false).await {
                tracing::warn!("GeoIP update failed: {e:#}");
            }
            tokio::time::sleep(Duration::from_secs(6 * 3600)).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn public_ips_only() {
        for ip in ["10.0.0.1", "192.168.1.1", "127.0.0.1", "::1", "fd00::1", "fe80::1", "2001:db8::1", "203.0.113.9"] {
            assert!(!is_public(&ip.parse().unwrap()), "{ip}");
        }
        for ip in ["1.1.1.1", "2606:4700:4700::1111"] {
            assert!(is_public(&ip.parse().unwrap()), "{ip}");
        }
    }

    #[test]
    fn no_database_means_no_country() {
        let g = GeoIp::new(&std::env::temp_dir().join("vespera-geo-none"));
        assert_eq!(g.country("1.1.1.1"), None);
        assert_eq!(g.country("not an ip"), None);
    }
}
