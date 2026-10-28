//! IP -> country lookups.
//!
//! Offline databases are the default: the free DB-IP "IP to Country Lite"
//! database (CC BY 4.0, downloaded and refreshed monthly), MaxMind GeoLite2
//! (downloaded with the user's license key) or a `data/geoip/custom.mmdb`.
//! Online services ([`online`]) can be chosen instead; they send the IP to a
//! third party, so results are cached and looked up in the background.

pub mod online;

use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};

use anyhow::{Context, Result};
use chrono::{Datelike, Utc};
use parking_lot::{Mutex, RwLock};
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;

use crate::db::models::Node;
use crate::db::now;
use crate::state::{Settings, St};
use online::Provider;

const DBIP_FILE: &str = "dbip-country-lite.mmdb";
const MAXMIND_FILE: &str = "GeoLite2-Country.mmdb";
const CUSTOM_FILE: &str = "custom.mmdb";
const REFRESH_AFTER: Duration = Duration::from_secs(30 * 86400);
/// How long online lookups are reused.
const CACHE_TTL: i64 = 7 * 86400;
/// Settings placeholder for a stored secret; sending it back keeps the secret.
pub const SECRET_MASK: &str = "••••••••";

type Reader = maxminddb::Reader<Vec<u8>>;

/// What is known about an IP address.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct GeoInfo {
    /// ISO 3166 country code.
    pub country: Option<String>,
    pub country_name: Option<String>,
    pub region: Option<String>,
    pub city: Option<String>,
    pub asn: Option<String>,
    pub org: Option<String>,
    /// `dbip`, `maxmind`, `custom`, `ipapi`, `geojs` or `ipinfo`.
    pub source: String,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct GeoStatus {
    pub enabled: bool,
    /// The chosen source (see [`GeoInfo::source`]).
    pub provider: String,
    pub loaded: bool,
    /// Offline database in use: `dbip`, `maxmind`, `custom` or empty.
    pub source: String,
    pub database_type: String,
    /// Unix seconds the database was built.
    pub build_epoch: u64,
    /// Online results kept in the cache.
    pub cached: usize,
    pub error: Option<String>,
}

/// The GeoIP part of the settings.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Config {
    pub enabled: bool,
    pub provider: String,
    pub fallback: bool,
    pub maxmind_account: String,
    pub maxmind_key: String,
    pub ipapi_key: String,
    pub ipinfo_token: String,
}

impl Config {
    pub fn from_settings(s: &Settings) -> Self {
        Self {
            enabled: s.geoip_enabled,
            provider: s.geoip_provider.clone(),
            fallback: s.geoip_fallback,
            maxmind_account: s.geoip_maxmind_account.trim().to_string(),
            maxmind_key: s.geoip_maxmind_key.trim().to_string(),
            ipapi_key: s.geoip_ipapi_key.trim().to_string(),
            ipinfo_token: s.geoip_ipinfo_token.trim().to_string(),
        }
    }

    fn online(&self) -> Option<Provider> {
        Provider::parse(&self.provider)
    }

    pub fn key_for(&self, p: Provider) -> &str {
        match p {
            Provider::IpApi => &self.ipapi_key,
            Provider::IpInfo => &self.ipinfo_token,
            Provider::GeoJs => "",
        }
    }

    /// Whether an offline database is needed (as the source or as fallback).
    fn wants_offline(&self) -> bool {
        self.enabled && (self.online().is_none() || self.fallback)
    }
}

pub struct GeoIp {
    dir: PathBuf,
    reader: RwLock<Option<Arc<Reader>>>,
    status: RwLock<GeoStatus>,
    cfg: RwLock<Config>,
    cache: RwLock<HashMap<String, (GeoInfo, i64)>>,
    inflight: Mutex<HashSet<String>>,
    queue: mpsc::Sender<String>,
    queue_rx: Mutex<Option<mpsc::Receiver<String>>>,
}

#[derive(Deserialize)]
struct Record<'a> {
    #[serde(borrow, default)]
    country: Option<Country<'a>>,
    #[serde(borrow, default)]
    registered_country: Option<Country<'a>>,
}

#[derive(Deserialize)]
struct Country<'a> {
    #[serde(borrow, default)]
    iso_code: Option<&'a str>,
    #[serde(borrow, default)]
    names: Option<std::collections::BTreeMap<&'a str, &'a str>>,
}

fn parse_ip(ip: &str) -> Option<IpAddr> {
    ip.trim().trim_start_matches('[').trim_end_matches(']').parse().ok()
}

pub fn is_public(ip: &IpAddr) -> bool {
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
        let (queue, rx) = mpsc::channel(1024);
        Self {
            dir: data_dir.join("geoip"),
            reader: RwLock::new(None),
            status: RwLock::new(GeoStatus::default()),
            cfg: RwLock::new(Config::default()),
            cache: RwLock::new(HashMap::new()),
            inflight: Mutex::new(HashSet::new()),
            queue,
            queue_rx: Mutex::new(Some(rx)),
        }
    }

    pub fn status(&self) -> GeoStatus {
        let mut s = self.status.read().clone();
        s.cached = self.cache.read().len();
        s
    }

    /// Attribution the data sources in use ask for: (name, url).
    pub fn credits(&self) -> Vec<(&'static str, &'static str)> {
        let cfg = self.cfg.read();
        if !cfg.enabled {
            return Vec::new();
        }
        let mut v = Vec::new();
        if cfg.online() == Some(Provider::IpInfo) {
            v.push(("IPinfo", "https://ipinfo.io"));
        }
        let s = self.status.read();
        if s.loaded {
            match s.source.as_str() {
                "dbip" => v.push(("DB-IP", "https://db-ip.com")),
                "maxmind" => v.push(("MaxMind GeoLite2", "https://www.maxmind.com")),
                _ => {}
            }
        }
        v
    }

    /// ISO 3166 country code for a public IP address, without waiting on the network.
    pub fn country(&self, ip: &str) -> Option<String> {
        let addr = parse_ip(ip)?;
        if !is_public(&addr) {
            return None;
        }
        let (online, fallback) = {
            let cfg = self.cfg.read();
            if !cfg.enabled {
                return None;
            }
            (cfg.online(), cfg.fallback)
        };
        if online.is_some() {
            if let Some(info) = self.cached(&addr.to_string()) {
                return info.country;
            }
            self.enqueue(addr.to_string());
            if !fallback {
                return None;
            }
        }
        self.offline(addr).and_then(|i| i.country)
    }

    /// Make sure an online result for `ip` is cached, waiting up to `timeout`.
    pub async fn warm(&self, http: &reqwest::Client, ip: &str, timeout: Duration) {
        let Some(addr) = parse_ip(ip).filter(is_public) else { return };
        let cfg = self.cfg.read().clone();
        let Some(p) = cfg.online().filter(|_| cfg.enabled) else { return };
        let key = addr.to_string();
        if self.cached(&key).is_some() {
            return;
        }
        if let Ok(Ok((info, _))) = tokio::time::timeout(timeout, p.lookup(http, &key, cfg.key_for(p))).await {
            self.remember(key, info);
        }
    }

    /// Look an address up in the offline database.
    pub fn offline(&self, addr: IpAddr) -> Option<GeoInfo> {
        let reader = self.reader.read().clone()?;
        let rec: Record = reader.lookup(addr).ok()??;
        let c = rec.country.or(rec.registered_country)?;
        let names = c.names.unwrap_or_default();
        Some(GeoInfo {
            country: c.iso_code.map(str::to_string),
            country_name: names.get("en").map(|s| s.to_string()),
            source: self.status.read().source.clone(),
            ..Default::default()
        })
    }

    /// Country of a node, from its IPv4 or else IPv6 address.
    pub fn node_region(&self, n: &Node) -> Option<String> {
        n.ipv4.as_deref().and_then(|ip| self.country(ip)).or_else(|| n.ipv6.as_deref().and_then(|ip| self.country(ip)))
    }

    fn cached(&self, ip: &str) -> Option<GeoInfo> {
        let c = self.cache.read();
        c.get(ip).filter(|(_, ts)| now() - ts < CACHE_TTL).map(|(i, _)| i.clone())
    }

    fn remember(&self, ip: String, info: GeoInfo) {
        self.cache.write().insert(ip, (info, now()));
    }

    fn enqueue(&self, ip: String) {
        if self.inflight.lock().insert(ip.clone()) && self.queue.try_send(ip.clone()).is_err() {
            self.inflight.lock().remove(&ip);
        }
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

    /// Offline files to try for this configuration, best first.
    fn candidates(cfg: &Config) -> Vec<(&'static str, &'static str)> {
        let mut v = vec![(CUSTOM_FILE, "custom")];
        if cfg.provider == "maxmind" {
            v.push((MAXMIND_FILE, "maxmind"));
        } else {
            v.push((DBIP_FILE, "dbip"));
        }
        v
    }

    /// Load whatever is on disk. Returns true when a database is active.
    fn load_local(&self, cfg: &Config) -> bool {
        for (file, source) in Self::candidates(cfg) {
            if self.dir.join(file).is_file() {
                match self.load_file(file, source) {
                    Ok(()) => return true,
                    Err(e) => self.status.write().error = Some(format!("{e:#}")),
                }
            }
        }
        self.unload();
        false
    }

    pub fn unload(&self) {
        *self.reader.write() = None;
        let mut s = self.status.write();
        s.loaded = false;
        s.source.clear();
    }

    fn needs_download(&self, cfg: &Config) -> bool {
        if self.dir.join(CUSTOM_FILE).is_file() {
            return false;
        }
        let file = if cfg.provider == "maxmind" { MAXMIND_FILE } else { DBIP_FILE };
        let age = std::fs::metadata(self.dir.join(file))
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| SystemTime::now().duration_since(t).ok());
        age.is_none_or(|a| a > REFRESH_AFTER)
    }

    fn install(&self, file: &str, raw: Vec<u8>) -> Result<()> {
        // Validate before replacing the current file.
        Reader::from_source(raw.clone()).context("downloaded file is not a valid mmdb")?;
        std::fs::create_dir_all(&self.dir)?;
        let tmp = self.dir.join(format!("{file}.tmp"));
        std::fs::write(&tmp, &raw)?;
        std::fs::rename(&tmp, self.dir.join(file))?;
        Ok(())
    }

    /// Download the current DB-IP country database (falls back to last month's).
    async fn download_dbip(&self, http: &reqwest::Client) -> Result<()> {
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
                self.install(DBIP_FILE, raw)
            };
            match attempt.await {
                Ok(()) => {
                    tracing::info!(%url, "GeoIP database downloaded");
                    return self.load_file(DBIP_FILE, "dbip");
                }
                Err(e) => last_err = e.context(url),
            }
        }
        Err(last_err)
    }

    /// Download GeoLite2-Country with the user's MaxMind account.
    async fn download_maxmind(&self, http: &reqwest::Client, cfg: &Config) -> Result<()> {
        anyhow::ensure!(
            !cfg.maxmind_account.is_empty() && !cfg.maxmind_key.is_empty(),
            "enter a MaxMind account ID and license key, or place a file at data/geoip/{CUSTOM_FILE}"
        );
        let url = "https://download.maxmind.com/geoip/databases/GeoLite2-Country/download?suffix=tar.gz";
        let resp = http
            .get(url)
            .basic_auth(&cfg.maxmind_account, Some(&cfg.maxmind_key))
            .timeout(Duration::from_secs(180))
            .send()
            .await?;
        if resp.status() == reqwest::StatusCode::UNAUTHORIZED {
            anyhow::bail!("MaxMind rejected the account ID or license key");
        }
        let tgz = resp.error_for_status()?.bytes().await?;
        let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(&tgz[..]));
        let mut raw = None;
        for entry in archive.entries()? {
            let mut entry = entry?;
            if entry.path()?.extension().is_some_and(|e| e == "mmdb") {
                let mut buf = Vec::new();
                entry.read_to_end(&mut buf)?;
                raw = Some(buf);
                break;
            }
        }
        self.install(MAXMIND_FILE, raw.context("no .mmdb file in the MaxMind archive")?)?;
        tracing::info!("MaxMind GeoLite2 database downloaded");
        self.load_file(MAXMIND_FILE, "maxmind")
    }

    async fn download(&self, http: &reqwest::Client, cfg: &Config) -> Result<()> {
        let r = if cfg.provider == "maxmind" {
            self.download_maxmind(http, cfg).await
        } else {
            self.download_dbip(http).await
        };
        if let Err(e) = &r {
            self.status.write().error = Some(format!("{e:#}"));
        }
        r
    }
}

/// Recompute every node's region from the current sources.
pub fn refresh_regions(st: &St) {
    let regions: Vec<(i64, Option<String>)> =
        st.hub.with(|m| m.iter().map(|(id, l)| (*id, st.geoip.node_region(&l.node))).collect());
    for (id, r) in regions {
        st.hub.set_region(id, r);
    }
}

async fn load_cache(st: &St, provider: &str) -> Result<()> {
    let rows: Vec<(String, String, i64)> = sqlx::query_as("SELECT ip, info, ts FROM geoip_cache WHERE ts > $1")
        .bind(now() - CACHE_TTL)
        .fetch_all(&st.meta.pool)
        .await?;
    let mut cache = st.geoip.cache.write();
    cache.clear();
    for (ip, info, ts) in rows {
        if let Ok(info) = serde_json::from_str::<GeoInfo>(&info)
            && info.source == provider
        {
            cache.insert(ip, (info, ts));
        }
    }
    Ok(())
}

async fn store_cache(st: &St, ip: &str, info: &GeoInfo) -> Result<()> {
    sqlx::query(
        "INSERT INTO geoip_cache (ip, info, ts) VALUES ($1, $2, $3) \
         ON CONFLICT (ip) DO UPDATE SET info = excluded.info, ts = excluded.ts",
    )
    .bind(ip)
    .bind(serde_json::to_string(info)?)
    .bind(now())
    .execute(&st.meta.pool)
    .await?;
    Ok(())
}

/// Forget every online result.
pub async fn clear_cache(st: &St) -> Result<()> {
    st.geoip.cache.write().clear();
    sqlx::query("DELETE FROM geoip_cache").execute(&st.meta.pool).await?;
    Ok(())
}

/// Apply the GeoIP settings: load or download the offline database, or unload it.
pub async fn sync(st: &St, force_download: bool) -> Result<()> {
    let cfg = Config::from_settings(&st.settings());
    let prev = std::mem::replace(&mut *st.geoip.cfg.write(), cfg.clone());
    if prev.provider != cfg.provider || prev == Config::default() {
        load_cache(st, &cfg.provider).await?;
    }
    {
        let mut s = st.geoip.status.write();
        s.enabled = cfg.enabled;
        s.provider = cfg.provider.clone();
        s.error = None;
    }
    if !cfg.wants_offline() {
        st.geoip.unload();
        refresh_regions(st);
        return Ok(());
    }
    let loaded = st.geoip.load_local(&cfg);
    let result = if force_download || !loaded || st.geoip.needs_download(&cfg) {
        st.geoip.download(&st.http, &cfg).await
    } else {
        Ok(())
    };
    refresh_regions(st);
    result
}

/// Background lookups for online providers, spaced to stay within free quotas.
async fn resolver(st: St, mut rx: mpsc::Receiver<String>) {
    let mut last = Instant::now() - Duration::from_secs(60);
    while let Some(ip) = rx.recv().await {
        let cfg = st.geoip.cfg.read().clone();
        let done = |st: &St| {
            st.geoip.inflight.lock().remove(&ip);
        };
        let Some(p) = cfg.online().filter(|_| cfg.enabled) else {
            done(&st);
            continue;
        };
        if st.geoip.cached(&ip).is_some() {
            done(&st);
            continue;
        }
        let key = cfg.key_for(p);
        let wait = p.spacing(!key.is_empty()).saturating_sub(last.elapsed());
        tokio::time::sleep(wait).await;
        last = Instant::now();
        match p.lookup(&st.http, &ip, key).await {
            Ok((info, _)) => {
                if let Err(e) = store_cache(&st, &ip, &info).await {
                    tracing::warn!("GeoIP cache: {e:#}");
                }
                st.geoip.remember(ip.clone(), info);
                refresh_regions(&st);
            }
            Err(e) => {
                let msg = format!("{e:#}");
                tracing::warn!(%ip, "GeoIP lookup failed: {msg}");
                // Back off when the service is rate limiting us.
                if msg.contains("429") {
                    tokio::time::sleep(Duration::from_secs(60)).await;
                }
                st.geoip.status.write().error = Some(msg);
            }
        }
        done(&st);
    }
}

pub fn spawn(st: St) {
    if let Some(rx) = st.geoip.queue_rx.lock().take() {
        tokio::spawn(resolver(st.clone(), rx));
    }
    tokio::spawn(async move {
        loop {
            if let Err(e) = sync(&st, false).await {
                tracing::warn!("GeoIP update failed: {e:#}");
            }
            tokio::time::sleep(Duration::from_secs(6 * 3600)).await;
        }
    });
}

/// Result of a manual test lookup.
#[derive(Debug, Serialize)]
pub struct TestResult {
    pub ok: bool,
    pub info: Option<GeoInfo>,
    pub raw: Option<serde_json::Value>,
    pub ms: u64,
    pub error: Option<String>,
    /// A private or reserved address: no source knows it.
    pub not_public: bool,
}

/// Look `ip` up with `cfg`'s source directly, bypassing the cache.
pub async fn test(st: &St, ip: &str, cfg: &Config) -> TestResult {
    let started = Instant::now();
    let fail = |e: String, not_public: bool| TestResult {
        ok: false,
        info: None,
        raw: None,
        ms: started.elapsed().as_millis() as u64,
        error: Some(e),
        not_public,
    };
    let Some(addr) = parse_ip(ip) else { return fail("not an IP address".into(), false) };
    if !is_public(&addr) {
        return fail("not a public address".into(), true);
    }
    let result = match Provider::parse(&cfg.provider) {
        Some(p) => p.lookup(&st.http, &addr.to_string(), cfg.key_for(p)).await.map(|(i, raw)| (i, Some(raw))),
        None => {
            let loaded = st.geoip.status.read().source.clone();
            let expect = if cfg.provider == "maxmind" { "maxmind" } else { "dbip" };
            if loaded.is_empty() || (loaded != expect && loaded != "custom") {
                Err(anyhow::anyhow!("this database is not loaded yet; save the settings and update the database first"))
            } else {
                st.geoip.offline(addr).context("not found in the database").map(|i| (i, None))
            }
        }
    };
    match result {
        Ok((info, raw)) => TestResult {
            ok: true,
            info: Some(info),
            raw,
            ms: started.elapsed().as_millis() as u64,
            error: None,
            not_public: false,
        },
        Err(e) => fail(format!("{e:#}"), false),
    }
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
        g.cfg.write().enabled = true;
        assert_eq!(g.country("1.1.1.1"), None);
        assert_eq!(g.country("not an ip"), None);
    }

    #[test]
    fn online_results_come_from_the_cache() {
        let g = GeoIp::new(&std::env::temp_dir().join("vespera-geo-online"));
        *g.cfg.write() = Config { enabled: true, provider: "geojs".into(), fallback: false, ..Default::default() };
        // Unknown yet: queued for the background resolver.
        assert_eq!(g.country("1.1.1.1"), None);
        assert!(g.inflight.lock().contains("1.1.1.1"));
        g.remember("1.1.1.1".into(), GeoInfo { country: Some("AU".into()), ..Default::default() });
        assert_eq!(g.country("1.1.1.1").as_deref(), Some("AU"));
        // Private addresses are never sent anywhere.
        assert_eq!(g.country("10.0.0.1"), None);
        assert!(!g.inflight.lock().contains("10.0.0.1"));
    }
}
