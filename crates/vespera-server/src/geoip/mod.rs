//! IP -> country lookups.
//!
//! Lookups use an offline mmdb database, downloaded and refreshed monthly:
//! DB-IP "IP to Country Lite" (the default, CC BY 4.0), MaxMind GeoLite2
//! (from a public mirror, or MaxMind itself with a license key), IPinfo Lite
//! (needs a free token) or a `data/geoip/custom.mmdb`.
//! ip-api.com and geojs.io publish no database, so they are online services
//! ([`online`]): they send the IP to a third party, so results are cached and
//! looked up in the background.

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
/// DB-IP "IP to ASN Lite": the network an address belongs to, for the visitor's own IP.
const ASN_FILE: &str = "dbip-asn-lite.mmdb";
const MAXMIND_FILE: &str = "GeoLite2-Country.mmdb";
const IPINFO_FILE: &str = "ipinfo_lite.mmdb";
const CUSTOM_FILE: &str = "custom.mmdb";
/// GeoLite2-Country rebuilt from MaxMind's releases, for use without a license key.
const MAXMIND_MIRRORS: &[&str] = &[
    "https://raw.githubusercontent.com/Loyalsoldier/geoip/release/GeoLite2-Country.mmdb",
    "https://cdn.jsdelivr.net/gh/Loyalsoldier/geoip@release/GeoLite2-Country.mmdb",
];
const REFRESH_AFTER: Duration = Duration::from_secs(30 * 86400);
/// How long online lookups are reused.
const CACHE_TTL: i64 = 7 * 86400;
/// New online lookups a minute spent on visitors' own addresses.
const VISITOR_LOOKUPS_PER_MINUTE: u32 = 30;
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
    /// `dbip`, `maxmind`, `ipinfo`, `custom`, `ipapi` or `geojs`.
    pub source: String,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct GeoStatus {
    pub enabled: bool,
    /// The chosen source (see [`GeoInfo::source`]).
    pub provider: String,
    pub loaded: bool,
    /// Offline database in use: `dbip`, `maxmind`, `ipinfo`, `custom` or empty.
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
            Provider::GeoJs => "",
        }
    }

    /// The database file to download for this source; online services fall back to DB-IP.
    fn offline_file(&self) -> (&'static str, &'static str) {
        match self.provider.as_str() {
            "maxmind" => (MAXMIND_FILE, "maxmind"),
            "ipinfo" => (IPINFO_FILE, "ipinfo"),
            _ => (DBIP_FILE, "dbip"),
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
    /// The ASN database, loaded while visitors are shown their network.
    asn_reader: RwLock<Option<Arc<Reader>>>,
    status: RwLock<GeoStatus>,
    cfg: RwLock<Config>,
    cache: RwLock<HashMap<String, (GeoInfo, i64)>>,
    inflight: Mutex<HashSet<String>>,
    /// (minute, online lookups started for visitors in it).
    visitor_budget: Mutex<(i64, u32)>,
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

/// IPinfo Lite and ip-location-db store flat records.
#[derive(Deserialize)]
struct FlatRecord<'a> {
    #[serde(borrow, default)]
    country_code: Option<&'a str>,
    #[serde(borrow, default)]
    country: Option<&'a str>,
    #[serde(borrow, default)]
    asn: Option<&'a str>,
    #[serde(borrow, default)]
    as_name: Option<&'a str>,
}

/// A record of an ASN database (DB-IP ASN Lite, GeoLite2-ASN).
#[derive(Deserialize)]
struct AsnRecord<'a> {
    #[serde(default)]
    autonomous_system_number: Option<u32>,
    #[serde(borrow, default)]
    autonomous_system_organization: Option<&'a str>,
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
            asn_reader: RwLock::new(None),
            status: RwLock::new(GeoStatus::default()),
            cfg: RwLock::new(Config::default()),
            cache: RwLock::new(HashMap::new()),
            inflight: Mutex::new(HashSet::new()),
            visitor_budget: Mutex::new((0, 0)),
            queue,
            queue_rx: Mutex::new(Some(rx)),
        }
    }

    /// Addresses waiting for an online lookup.
    pub fn backlog(&self) -> usize {
        self.queue.max_capacity() - self.queue.capacity()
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
        let s = self.status.read();
        if s.loaded {
            match s.source.as_str() {
                "dbip" => v.push(("DB-IP", "https://db-ip.com")),
                "maxmind" => v.push(("MaxMind GeoLite2", "https://www.maxmind.com")),
                "ipinfo" => v.push(("IPinfo", "https://ipinfo.io")),
                _ => {}
            }
        }
        if self.asn_reader.read().is_some() && !v.iter().any(|(name, _)| *name == "DB-IP") {
            v.push(("DB-IP", "https://db-ip.com"));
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

    /// What is known about a visitor's own address, without waiting on the network. With
    /// an online service the answer may be the offline one at first and fuller later;
    /// strangers only get a few new lookups a minute out of the service's quota.
    pub fn visitor(&self, ip: &str) -> Option<GeoInfo> {
        let addr = parse_ip(ip).filter(is_public)?;
        if !self.cfg.read().enabled {
            return None;
        }
        let mut info = self.visitor_place(addr).unwrap_or_default();
        if info.asn.is_none()
            && let Some((asn, org)) = self.asn(addr)
        {
            info.asn = Some(asn);
            info.org = info.org.or(org);
        }
        Some(info)
    }

    /// Where a visitor's address is, from the configured source.
    fn visitor_place(&self, addr: IpAddr) -> Option<GeoInfo> {
        let (online, fallback) = {
            let cfg = self.cfg.read();
            (cfg.online(), cfg.fallback)
        };
        if online.is_some() {
            if let Some(info) = self.cached(&addr.to_string()) {
                return Some(info);
            }
            let minute = now() / 60;
            let within_budget = {
                let mut b = self.visitor_budget.lock();
                if b.0 != minute {
                    *b = (minute, 0);
                }
                b.1 += 1;
                b.1 <= VISITOR_LOOKUPS_PER_MINUTE
            };
            if within_budget {
                self.enqueue(addr.to_string());
            }
            if !fallback {
                return None;
            }
        }
        self.offline(addr)
    }

    /// The network of an address from the local ASN database: (`AS13335`, organization).
    fn asn(&self, addr: IpAddr) -> Option<(String, Option<String>)> {
        let reader = self.asn_reader.read().clone()?;
        let rec: AsnRecord = reader.lookup(addr).ok()??;
        let org = rec.autonomous_system_organization.map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
        Some((format!("AS{}", rec.autonomous_system_number?), org))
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
        let source = self.status.read().source.clone();
        // MaxMind-style records nest the country; IPinfo Lite's are flat.
        if let Ok(Some(rec)) = reader.lookup::<Record>(addr)
            && let Some(c) = rec.country.or(rec.registered_country)
        {
            let names = c.names.unwrap_or_default();
            return Some(GeoInfo {
                country: c.iso_code.map(str::to_string),
                country_name: names.get("en").map(|s| s.to_string()),
                source,
                ..Default::default()
            });
        }
        let rec: FlatRecord = reader.lookup(addr).ok()??;
        let own = |s: Option<&str>| s.map(str::trim).filter(|s| !s.is_empty()).map(str::to_string);
        Some(GeoInfo {
            country: own(rec.country_code).map(|c| c.to_uppercase()),
            country_name: own(rec.country),
            asn: own(rec.asn),
            org: own(rec.as_name),
            source,
            ..Default::default()
        })
    }

    /// The database's own record for an address, for the test page.
    fn offline_raw(&self, addr: IpAddr) -> Option<serde_json::Value> {
        let reader = self.reader.read().clone()?;
        reader.lookup::<serde_json::Value>(addr).ok().flatten()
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

    /// Offline files to try for this configuration, best first. DB-IP stays as
    /// a stand-in while the chosen database cannot be downloaded.
    fn candidates(cfg: &Config) -> Vec<(&'static str, &'static str)> {
        let mut v = vec![(CUSTOM_FILE, "custom"), cfg.offline_file()];
        if cfg.offline_file().0 != DBIP_FILE {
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
        let file = cfg.offline_file().0;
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
        self.fetch_dbip(http, "country", DBIP_FILE).await?;
        self.load_file(DBIP_FILE, "dbip")
    }

    /// Fetch this month's (or else last month's) free DB-IP database of one edition.
    async fn fetch_dbip(&self, http: &reqwest::Client, edition: &str, file: &str) -> Result<()> {
        let now = Utc::now();
        let prev = now.with_day(1).unwrap_or(now) - chrono::Duration::days(1);
        let mut last_err = anyhow::anyhow!("no download attempted");
        for (y, m) in [(now.year(), now.month()), (prev.year(), prev.month())] {
            let url = format!("https://download.db-ip.com/free/dbip-{edition}-lite-{y}-{m:02}.mmdb.gz");
            let attempt = async {
                let gz =
                    http.get(&url).timeout(Duration::from_secs(180)).send().await?.error_for_status()?.bytes().await?;
                let mut raw = Vec::with_capacity(gz.len() * 3);
                flate2::read::GzDecoder::new(&gz[..]).read_to_end(&mut raw)?;
                self.install(file, raw)
            };
            match attempt.await {
                Ok(()) => {
                    tracing::info!(%url, "GeoIP database downloaded");
                    return Ok(());
                }
                Err(e) => last_err = e.context(url),
            }
        }
        Err(last_err)
    }

    /// Keep the ASN database on hand while visitors are shown their network, and
    /// let go of it otherwise. A failed download leaves the country lookup working.
    async fn sync_asn(&self, http: &reqwest::Client, wanted: bool, force: bool) {
        if !wanted {
            *self.asn_reader.write() = None;
            return;
        }
        let path = self.dir.join(ASN_FILE);
        let age = std::fs::metadata(&path)
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| SystemTime::now().duration_since(t).ok());
        if (force || age.is_none_or(|a| a > REFRESH_AFTER))
            && let Err(e) = self.fetch_dbip(http, "asn", ASN_FILE).await
        {
            tracing::warn!("ASN database: {e:#}");
        }
        match Reader::open_readfile(&path) {
            Ok(r) => *self.asn_reader.write() = Some(Arc::new(r)),
            Err(e) if path.is_file() => tracing::warn!("ASN database: {e:#}"),
            Err(_) => {}
        }
    }

    /// Download a plain mmdb file from the first URL that works.
    async fn download_mmdb(&self, http: &reqwest::Client, file: &str, urls: &[String]) -> Result<()> {
        let mut last_err = anyhow::anyhow!("no download attempted");
        for url in urls {
            let attempt = async {
                let resp = http.get(url).timeout(Duration::from_secs(180)).send().await?;
                let raw = resp.error_for_status()?.bytes().await?;
                self.install(file, raw.to_vec())
            };
            match attempt.await {
                Ok(()) => return Ok(()),
                // Keep tokens out of logs and the status page.
                Err(e) => last_err = e.context(url.split('?').next().unwrap_or_default().to_string()),
            }
        }
        Err(last_err)
    }

    /// GeoLite2-Country from MaxMind with a license key, or else from a public mirror.
    async fn download_maxmind(&self, http: &reqwest::Client, cfg: &Config, mirror: &str) -> Result<()> {
        if cfg.maxmind_account.is_empty() || cfg.maxmind_key.is_empty() {
            let mut urls: Vec<String> = MAXMIND_MIRRORS.iter().map(|u| u.to_string()).collect();
            if !mirror.is_empty() {
                urls.insert(1, format!("{mirror}{}", MAXMIND_MIRRORS[0]));
            }
            self.download_mmdb(http, MAXMIND_FILE, &urls).await?;
            tracing::info!("GeoLite2 database downloaded from a mirror");
            return self.load_file(MAXMIND_FILE, "maxmind");
        }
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

    /// IPinfo Lite (country and ASN), which needs a free token.
    async fn download_ipinfo(&self, http: &reqwest::Client, cfg: &Config) -> Result<()> {
        anyhow::ensure!(!cfg.ipinfo_token.is_empty(), "enter an IPinfo token to download IPinfo Lite");
        let url = format!("https://ipinfo.io/data/ipinfo_lite.mmdb?token={}", cfg.ipinfo_token);
        let resp = http.get(&url).timeout(Duration::from_secs(300)).send().await.context("ipinfo.io unreachable")?;
        if matches!(resp.status().as_u16(), 401 | 403) {
            anyhow::bail!("IPinfo rejected the token");
        }
        let raw = resp.error_for_status().map_err(|e| e.without_url())?.bytes().await?;
        self.install(IPINFO_FILE, raw.to_vec())?;
        tracing::info!("IPinfo Lite database downloaded");
        self.load_file(IPINFO_FILE, "ipinfo")
    }

    async fn download(&self, http: &reqwest::Client, cfg: &Config, mirror: &str) -> Result<()> {
        let r = match cfg.offline_file().1 {
            "maxmind" => self.download_maxmind(http, cfg, mirror).await,
            "ipinfo" => self.download_ipinfo(http, cfg).await,
            _ => self.download_dbip(http).await,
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
    st.geoip.sync_asn(&st.http, cfg.enabled && st.settings().visitor_info, force_download).await;
    if !cfg.wants_offline() {
        st.geoip.unload();
        refresh_regions(st);
        return Ok(());
    }
    let loaded = st.geoip.load_local(&cfg);
    let result = if force_download || !loaded || st.geoip.needs_download(&cfg) {
        st.geoip.download(&st.http, &cfg, st.settings().install_mirror.trim()).await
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
            if loaded.is_empty() || (loaded != cfg.offline_file().1 && loaded != "custom") {
                Err(anyhow::anyhow!("this database is not loaded yet; save the settings and update the database first"))
            } else {
                st.geoip.offline(addr).context("not found in the database").map(|i| (i, st.geoip.offline_raw(addr)))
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
    fn each_source_has_its_database() {
        let files = |provider: &str| {
            let cfg = Config { provider: provider.into(), ..Default::default() };
            GeoIp::candidates(&cfg).into_iter().map(|(_, s)| s).collect::<Vec<_>>()
        };
        assert_eq!(files("dbip"), ["custom", "dbip"]);
        // DB-IP stands in until the chosen database is downloaded.
        assert_eq!(files("maxmind"), ["custom", "maxmind", "dbip"]);
        assert_eq!(files("ipinfo"), ["custom", "ipinfo", "dbip"]);
        // Online services fall back to DB-IP.
        assert_eq!(files("geojs"), ["custom", "dbip"]);
        assert_eq!(Provider::parse("ipinfo"), None);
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
