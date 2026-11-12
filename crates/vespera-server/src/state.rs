use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use anyhow::Result;
use parking_lot::{Mutex, RwLock};
use serde::{Deserialize, Serialize};
use tokio::sync::{mpsc, oneshot};
use vespera_proto::{PingKind, PingTask, ProbeOrder, ProbeResult, ServerMsg};

use crate::alert::AlertEvent;
use crate::auth::LoginLimiter;
use crate::db::compact::Retention;
use crate::db::models::{self, ChannelRow, MaintenanceRow, MuteRow, PingTaskRow, RuleRow, StatusPageRow};
use crate::db::storage::StorageCfg;
use crate::db::writer::Writer;
use crate::db::{Db, MonDb};
use crate::hub::Hub;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub site_name: String,
    pub site_description: String,
    /// Public URL agents use to reach the panel (used in install commands).
    pub panel_url: String,
    /// Optional GitHub proxy prefix for install script/binary downloads, e.g. `https://ghfast.top/`.
    pub install_mirror: String,
    /// Extra HTML injected into `<head>` of the web UI.
    pub custom_head: String,
    /// Extra HTML injected before `</body>` of the web UI.
    pub custom_body: String,
    /// The single accent of releases before beta.8; moved into the two below on load.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub accent_color: String,
    /// Accent color overrides for light and dark mode, `#rrggbb`; empty keeps the theme's own.
    pub accent_light: String,
    pub accent_dark: String,
    /// Page background overrides for light and dark mode, `#rrggbb`; empty keeps the theme's own.
    pub bg_color_light: String,
    pub bg_color_dark: String,
    /// Color scheme for visitors without a saved choice: `auto`, `light` or `dark`.
    pub color_mode: String,
    /// Background image URLs for light and dark mode; empty for none.
    pub bg_light: String,
    pub bg_dark: String,
    /// Background blur radius in px (0-40).
    pub bg_blur: u32,
    /// Black overlay over the background image in percent (0-90).
    pub bg_overlay: u32,
    /// CSS font family list; empty keeps the built-in font stack.
    pub font_family: String,
    /// Corner radius: `none`, `small`, `default` or `large`.
    pub radius: String,
    /// Require login for every page and public API.
    pub private_site: bool,
    /// Beyond `private_site`: guests get a bare login page and nothing else, not even
    /// status pages, share links or the site's name.
    pub strict_private: bool,
    /// Show node IP addresses to guests.
    pub public_show_ip: bool,
    /// Show price / expiry to guests.
    pub show_billing: bool,
    /// Show cycle traffic and limits to guests.
    pub show_traffic: bool,
    /// Show visitors their own IP address and where it is from, on the home page.
    pub visitor_info: bool,
    /// Home page layout when the visitor has no saved preference: `cards` or `table`.
    pub default_view: String,
    /// Look up countries for node and SSH source IPs.
    pub geoip_enabled: bool,
    /// `dbip`, `maxmind`, `ipinfo` (offline databases) or `ipapi`, `geojs` (online services).
    pub geoip_provider: String,
    /// With an online service, answer from the offline database until it replies or when it fails.
    pub geoip_fallback: bool,
    /// Optional: without them GeoLite2 comes from a public mirror.
    pub geoip_maxmind_account: String,
    pub geoip_maxmind_key: String,
    pub geoip_ipapi_key: String,
    /// Needed to download IPinfo Lite.
    pub geoip_ipinfo_token: String,
    /// Summary items shown on the home page by default.
    pub home_cards: Vec<String>,
    /// Where offline nodes go on the home page: `last`, `first` or `keep`.
    pub offline_position: String,
    /// Show a latency chart button on home page cards.
    pub card_ping_chart: bool,
    /// What the chart button on home page cards opens first (see [`CARD_CHARTS`]).
    pub card_chart: String,
    /// Let visitors run the latency test; admins always can.
    pub card_ping_test_public: bool,
    /// What the built-in theme's node cards show (see [`CARD_METRICS`]).
    pub card_metrics: Vec<String>,
    /// What the trend line on node cards plots: `cpu`, `mem`, `disk`, `net` or `load`.
    pub card_spark: String,
    /// Push agent releases to nodes automatically.
    pub agent_auto_update: bool,
    /// `beta` (includes pre-releases) or `stable`.
    pub agent_channel: String,
    /// First path segment of the admin UI.
    pub admin_path: String,
    /// A node with this many notifications within the window below is called out on the
    /// dashboard. 0: never.
    pub noisy_threshold: u32,
    pub noisy_window_min: u32,
    /// Ask GitHub once an hour whether a newer panel release is out.
    pub update_check: bool,
    /// Short name of the public theme; `default` is the built-in UI.
    pub active_theme: String,
    /// Sessions end after this many hours without activity.
    pub session_ttl_hours: i64,
    /// Sessions kept per user; signing in past it ends the least recently used. 0: no limit.
    pub session_max: i64,
    /// How long monitoring data, SSH events and audit logs are kept.
    pub retention: Retention,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            site_name: "Vespera".into(),
            site_description: String::new(),
            panel_url: String::new(),
            install_mirror: String::new(),
            custom_head: String::new(),
            custom_body: String::new(),
            accent_color: String::new(),
            accent_light: String::new(),
            accent_dark: String::new(),
            bg_color_light: String::new(),
            bg_color_dark: String::new(),
            color_mode: "auto".into(),
            bg_light: String::new(),
            bg_dark: String::new(),
            bg_blur: 0,
            bg_overlay: 0,
            font_family: String::new(),
            radius: "default".into(),
            private_site: false,
            strict_private: false,
            public_show_ip: false,
            show_billing: true,
            show_traffic: true,
            visitor_info: false,
            default_view: "cards".into(),
            geoip_enabled: true,
            geoip_provider: "dbip".into(),
            geoip_fallback: true,
            geoip_maxmind_account: String::new(),
            geoip_maxmind_key: String::new(),
            geoip_ipapi_key: String::new(),
            geoip_ipinfo_token: String::new(),
            home_cards: HOME_CARDS.iter().map(|s| s.to_string()).collect(),
            offline_position: "last".into(),
            card_ping_chart: true,
            card_chart: "ping".into(),
            card_ping_test_public: false,
            card_metrics: CARD_METRICS_DEFAULT.iter().map(|s| s.to_string()).collect(),
            card_spark: "cpu".into(),
            agent_auto_update: true,
            agent_channel: "beta".into(),
            admin_path: DEFAULT_ADMIN_PATH.into(),
            noisy_threshold: 10,
            noisy_window_min: 60,
            update_check: true,
            active_theme: "default".into(),
            session_ttl_hours: DEFAULT_SESSION_TTL_HOURS,
            session_max: 0,
            retention: Retention::default(),
        }
    }
}

impl Settings {
    pub fn session_ttl_secs(&self) -> i64 {
        self.session_ttl_hours * 3600
    }

    /// Before beta.8 one accent served both modes.
    pub fn split_accent(&mut self) {
        let old = std::mem::take(&mut self.accent_color);
        if !old.is_empty() && self.accent_light.is_empty() && self.accent_dark.is_empty() {
            self.accent_light = old.clone();
            self.accent_dark = old;
        }
    }

    /// What a guest of a strictly private panel may learn: nothing about this site.
    pub fn neutral() -> Self {
        Self { private_site: true, strict_private: true, ..Self::default() }
    }
}

const SETTINGS_KEY: &str = "settings";
pub const DEFAULT_ADMIN_PATH: &str = "admin";
pub const DEFAULT_SESSION_TTL_HOURS: i64 = 30 * 24;

/// The node asked for a one-off test and where its answer goes.
type ProbeWaiter = (i64, oneshot::Sender<Option<u32>>);

/// Removes a waiter however its test ends, including a caller that went away.
struct ForgetProbe<'a>(&'a Mutex<HashMap<u64, ProbeWaiter>>, u64);

impl Drop for ForgetProbe<'_> {
    fn drop(&mut self) {
        self.0.lock().remove(&self.1);
    }
}

/// How long a one-off latency test may take; agents give up on a probe after 3s.
const PROBE_TIMEOUT: Duration = Duration::from_secs(8);

/// Every summary item the home page knows.
pub const HOME_CARDS: &[&str] = &["time", "online", "regions", "traffic", "speed"];

/// Every item a node card can show: usage bars, the CPU sparkline and detail rows.
/// What the chart button on node cards can open.
pub const CARD_CHARTS: &[&str] = &["ping", "cpu", "mem", "net", "load", "conns", "disk"];
pub const CARD_METRICS: &[&str] =
    &["cpu", "mem", "disk", "swap", "spark", "net", "traffic", "load", "uptime", "conns", "procs"];
pub const CARD_METRICS_DEFAULT: &[&str] = &["cpu", "mem", "disk", "spark", "net", "traffic", "load", "uptime"];

impl Settings {
    /// A copy safe to send to the browser: stored secrets are replaced by a mask.
    pub fn masked(&self) -> Self {
        let mut s = self.clone();
        for v in [&mut s.geoip_maxmind_key, &mut s.geoip_ipapi_key, &mut s.geoip_ipinfo_token] {
            if !v.is_empty() {
                *v = crate::geoip::SECRET_MASK.into();
            }
        }
        s
    }

    /// Keep stored secrets the browser sent back masked.
    pub fn unmask(&mut self, old: &Settings) {
        let pairs = [
            (&mut self.geoip_maxmind_key, &old.geoip_maxmind_key),
            (&mut self.geoip_ipapi_key, &old.geoip_ipapi_key),
            (&mut self.geoip_ipinfo_token, &old.geoip_ipinfo_token),
        ];
        for (new, old) in pairs {
            if new == crate::geoip::SECRET_MASK {
                *new = old.clone();
            }
        }
    }
}

/// The last result of an expensive query, reused for a short while.
pub struct Cached<K, T>(Mutex<Option<(K, i64, Arc<T>)>>);

impl<K, T> Default for Cached<K, T> {
    fn default() -> Self {
        Self(Mutex::new(None))
    }
}

impl<K: PartialEq, T> Cached<K, T> {
    /// The value stored for `key` less than `ttl` seconds ago.
    pub fn get(&self, key: &K, ttl: i64) -> Option<Arc<T>> {
        let slot = self.0.lock();
        let (k, at, v) = slot.as_ref()?;
        (k == key && crate::db::now() - at < ttl).then(|| v.clone())
    }

    pub fn put(&self, key: K, value: T) -> Arc<T> {
        let value = Arc::new(value);
        *self.0.lock() = Some((key, crate::db::now(), value.clone()));
        value
    }
}

/// How long the aggregates behind the latency overview and the dashboard are reused.
pub const AGGREGATE_CACHE_SECS: i64 = 30;

pub struct AppState {
    pub data_dir: std::path::PathBuf,
    /// `VESPERA_ADMIN_PATH`: wins over the setting, so a forgotten path can be recovered.
    pub admin_path_override: Option<String>,
    /// Users, nodes, rules, settings: always the local SQLite store.
    pub meta: Db,
    /// Metrics, pings, traffic and SSH history; see [`AppState::mon`].
    pub mon_db: Arc<MonDb>,
    /// Where the monitoring store lives.
    pub storage: RwLock<StorageCfg>,
    /// The monitoring store comes from `VESPERA_DATABASE_URL` and cannot be changed here.
    pub storage_locked: bool,
    pub storage_job: crate::storage_job::Jobs,
    pub hub: Arc<Hub>,
    pub writer: Writer,
    pub settings: RwLock<Arc<Settings>>,
    pub ping_tasks: RwLock<Arc<Vec<PingTaskRow>>>,
    pub rules: RwLock<Arc<Vec<RuleRow>>>,
    pub channels: RwLock<Arc<Vec<ChannelRow>>>,
    pub alerts: mpsc::Sender<AlertEvent>,
    pub http: reqwest::Client,
    pub limiter: LoginLimiter,
    /// TOTP secrets generated but not yet confirmed, by user id.
    pub pending_totp: Mutex<HashMap<i64, String>>,
    pub passkeys: crate::passkey::Ceremonies,
    /// One-off latency tests waiting for their agent: id -> (node, reply).
    pub probes: Mutex<HashMap<u64, ProbeWaiter>>,
    pub probe_seq: AtomicU64,
    pub ping_gate: crate::ping_gate::PingGate,
    pub maintenance: RwLock<Arc<Vec<MaintenanceRow>>>,
    pub status_pages: RwLock<Arc<Vec<StatusPageRow>>>,
    /// Keeps one address from hammering `/api/public/visitor`.
    pub visitor_gate: crate::rate::IpLimiter,
    /// Nodes whose notifications are muted, by node id.
    pub mutes: RwLock<Arc<HashMap<i64, MuteRow>>>,
    /// Rendered public status pages by slug: (when, body).
    pub status_cache: Mutex<HashMap<String, (i64, Arc<serde_json::Value>)>>,
    /// Day aggregates of the latency overview, by resolution.
    pub ping_overview_cache: Cached<i64, crate::api::public::PingDayRows>,
    /// Day aggregates of the admin dashboard, by resolution.
    pub dashboard_cache: Cached<i64, crate::api::dashboard::DayRows>,
    /// Since when node outages are recorded (unix seconds).
    pub uptime_since: i64,
    pub started_at: i64,
    pub release: crate::agent_release::Releases,
    pub geoip: crate::geoip::GeoIp,
    pub themes: crate::themes::Themes,
    pub plugins: crate::plugin::Plugins,
}

pub type St = Arc<AppState>;

/// Kinds a mute only covers when it names them: nobody should lose these by accident.
pub const SECURITY_KINDS: &[&str] = &["ssh_login", "ssh_bruteforce"];

/// The rule kind a notification belongs to: recoveries count as what they recover from.
pub fn base_kind(event: &str) -> &str {
    match event {
        "online" => "offline",
        e => e.strip_suffix("_recover").unwrap_or(e),
    }
}

/// Whether a mute holds back notifications of `kind` at `t`. Without a list of kinds
/// it covers everything but the security ones.
pub fn mute_covers(m: &MuteRow, kind: &str, t: i64) -> bool {
    if m.until_ts.is_some_and(|u| u <= t) {
        return false;
    }
    let kind = base_kind(kind);
    let kinds = m.kinds();
    if kinds.is_empty() { !SECURITY_KINDS.contains(&kind) } else { kinds.iter().any(|k| k == kind) }
}

impl AppState {
    pub async fn load_settings(db: &Db) -> Result<Settings> {
        let all = models::settings_all(&db.pool).await?;
        let mut s: Settings = all.get(SETTINGS_KEY).and_then(|s| serde_json::from_str(s).ok()).unwrap_or_default();
        // Also maps the retention settings of older releases.
        s.retention = std::mem::take(&mut s.retention).normalized();
        s.split_accent();
        Ok(s)
    }

    /// Write settings straight to the store, for commands that run without the server.
    pub async fn store_settings(db: &Db, s: &Settings) -> Result<()> {
        models::setting_set(&db.pool, SETTINGS_KEY, &serde_json::to_string(s)?).await
    }

    /// First path segment of the admin UI, without slashes.
    pub fn admin_path(&self) -> String {
        if let Some(p) = &self.admin_path_override {
            return p.clone();
        }
        let s = self.settings();
        if crate::api::status::valid_admin_path(&s.admin_path) {
            s.admin_path.clone()
        } else {
            DEFAULT_ADMIN_PATH.into()
        }
    }

    /// The current monitoring store.
    pub fn mon(&self) -> Db {
        self.mon_db.get()
    }

    /// The monitoring tables live in the metadata file (installs from before beta.3).
    pub fn mon_is_meta(&self) -> bool {
        self.storage.read().url(&self.data_dir) == crate::db::storage::meta_url(&self.data_dir)
    }

    pub async fn save_settings(&self, mut s: Settings) -> Result<()> {
        s.retention = s.retention.normalized();
        models::setting_set(&self.meta.pool, SETTINGS_KEY, &serde_json::to_string(&s)?).await?;
        self.hub.set_public_traffic(s.show_traffic);
        // Visibility changes alter what /api/public/nodes returns.
        self.hub.bump_meta();
        *self.settings.write() = Arc::new(s);
        Ok(())
    }

    pub fn settings(&self) -> Arc<Settings> {
        self.settings.read().clone()
    }

    pub async fn reload_rules(&self) -> Result<()> {
        *self.rules.write() = Arc::new(models::rules_all(&self.meta.pool).await?);
        Ok(())
    }

    pub async fn reload_channels(&self) -> Result<()> {
        *self.channels.write() = Arc::new(models::channels_all(&self.meta.pool).await?);
        Ok(())
    }

    /// Reload ping tasks and push the new per-node lists to connected agents.
    pub async fn reload_ping_tasks(&self) -> Result<()> {
        *self.ping_tasks.write() = Arc::new(models::ping_tasks_all(&self.meta.pool).await?);
        let known: Vec<i64> = self.ping_tasks.read().iter().map(|t| t.id).collect();
        self.hub.retain_pings(&known);
        for (id, tx) in self.hub.senders() {
            let _ = tx.try_send(ServerMsg::PingTasks(self.ping_tasks_for(id)));
        }
        Ok(())
    }

    pub async fn reload_maintenance(&self) -> Result<()> {
        *self.maintenance.write() = Arc::new(models::maintenance_all(&self.meta.pool).await?);
        self.status_cache.lock().clear();
        Ok(())
    }

    pub async fn reload_status_pages(&self) -> Result<()> {
        *self.status_pages.write() = Arc::new(models::status_pages_all(&self.meta.pool).await?);
        self.status_cache.lock().clear();
        Ok(())
    }

    pub async fn reload_mutes(&self) -> Result<()> {
        let rows = models::mutes_all(&self.meta.pool).await?;
        *self.mutes.write() = Arc::new(rows.into_iter().map(|m| (m.node_id, m)).collect());
        Ok(())
    }

    /// Whether notifications of `kind` about `node_id` are muted at `t`.
    pub fn is_muted(&self, node_id: i64, kind: &str, t: i64) -> bool {
        self.mutes.read().get(&node_id).is_some_and(|m| mute_covers(m, kind, t))
    }

    /// Whether alerts about `node_id` are silenced at `t`.
    pub fn in_maintenance(&self, node_id: i64, t: i64) -> bool {
        self.maintenance.read().iter().any(|m| m.covers(node_id, t))
    }

    /// Ask a node's agent to measure a target once. `None` when no answer came:
    /// the agent went away or took too long.
    pub async fn probe(&self, node_id: i64, kind: PingKind, target: &str) -> Option<Option<u32>> {
        let id = self.probe_seq.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        self.probes.lock().insert(id, (node_id, tx));
        let _forget = ForgetProbe(&self.probes, id);
        let order = ProbeOrder { id, kind, target: target.to_string() };
        if self.hub.send_to(node_id, ServerMsg::Probe(order)) {
            tokio::time::timeout(PROBE_TIMEOUT, rx).await.ok().and_then(|r| r.ok())
        } else {
            None
        }
    }

    /// An agent answered a test; only the node that was asked counts.
    pub fn finish_probe(&self, node_id: i64, r: ProbeResult) {
        let mut probes = self.probes.lock();
        if probes.get(&r.id).is_some_and(|(n, _)| *n == node_id)
            && let Some((_, tx)) = probes.remove(&r.id)
        {
            let _ = tx.send(r.rtt_us);
        }
    }

    pub fn ping_tasks_for(&self, node_id: i64) -> Vec<PingTask> {
        self.ping_tasks
            .read()
            .iter()
            .filter(|t| t.applies_to(node_id))
            .filter_map(|t| {
                Some(PingTask {
                    id: t.id,
                    kind: PingKind::parse(&t.kind)?,
                    target: t.target.clone(),
                    interval_s: t.interval_s.clamp(1, 86400) as u32,
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mute(until_ts: Option<i64>, kinds: &str) -> MuteRow {
        MuteRow { node_id: 1, until_ts, kinds: kinds.into(), reason: String::new(), created_at: 0 }
    }

    #[test]
    fn mutes_cover_what_they_name() {
        let all = mute(None, "[]");
        assert!(mute_covers(&all, "offline", 100));
        assert!(mute_covers(&all, "online", 100), "recoveries follow their alert");
        assert!(mute_covers(&all, "load_recover", 100));
        assert!(!mute_covers(&all, "ssh_login", 100), "security alerts need naming");
        assert!(!mute_covers(&all, "ssh_bruteforce", 100));

        let some = mute(Some(200), r#"["load","ssh_login"]"#);
        assert!(mute_covers(&some, "load", 100));
        assert!(mute_covers(&some, "ssh_login", 100));
        assert!(!mute_covers(&some, "offline", 100));
        assert!(!mute_covers(&some, "load", 200), "over once the time is up");
    }
}
