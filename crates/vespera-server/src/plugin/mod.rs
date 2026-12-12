//! Plugins: zips with a `vespera-plugin.json` and one JavaScript file, each running
//! in a VM of its own inside the panel (see [`runtime`]). A plugin can only do what
//! its manifest asks for and the admin agreed to: every host call checks a
//! permission (see [`host`]), outgoing requests only reach listed hosts, and its
//! pages are shown in a sandboxed frame.
//!
//! Code lives in `plugins/<id>/` and is replaced on upgrade; configuration and
//! stored values live in the database and stay.
//!
//! No plugin ships inside the binary: each one lives in a repository of its own and
//! is installed by uploading its zip or from the plugin market (see [`market`]).

pub mod host;
pub mod market;
pub mod raster;
pub mod runtime;

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use parking_lot::{Mutex, RwLock};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::db::models::{self, PluginRow};
use crate::db::now;
use crate::state::St;
use crate::themes::{ConfigItem, Text};

pub const MANIFEST: &str = "vespera-plugin.json";
const MAX_TOTAL: u64 = 10 << 20;
const MAX_FILES: usize = 500;
/// Bytes of log kept per plugin.
const LOG_BYTES: usize = 64 << 10;
const UI_TOKEN_SECS: i64 = 12 * 3600;
const DEFAULT_MEMORY_MB: u32 = 64;
const MAX_MEMORY_MB: u32 = 256;
const DEFAULT_TIMEOUT_MS: u32 = 5000;
const MAX_TIMEOUT_MS: u32 = 30_000;

/// Everything a manifest can ask for.
pub const PERMISSIONS: &[&str] = &[
    "nodes",
    "nodes:ip",
    "nodes:billing",
    "events",
    "events:security",
    "notify",
    "http",
    "http:private",
    "routes",
    "routes:public",
];

/// Traffic reports were part of the alert rules before beta.8, and a built-in plugin
/// until the plugins moved out of the panel.
pub const TRAFFIC_REPORT: &str = "traffic-report";

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Limits {
    pub memory_mb: u32,
    pub timeout_ms: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Page {
    /// An HTML file under `ui/`.
    pub file: String,
    pub title: Text,
    pub icon: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Manifest {
    pub id: String,
    pub name: Text,
    pub description: Text,
    pub author: String,
    pub version: String,
    pub url: String,
    pub icon: String,
    /// Oldest panel version it runs on, e.g. `>=0.1.0-beta.8`.
    pub vespera: String,
    /// The script, `main.js` unless named.
    pub entry: String,
    pub permissions: Vec<String>,
    /// Hosts `http.fetch` may reach: names, or `*.example.com` for subdomains.
    pub http: Vec<String>,
    /// Route paths anyone may call; the rest need an admin session.
    pub public_routes: Vec<String>,
    pub limits: Limits,
    pub configuration: Vec<ConfigItem>,
    pub pages: Vec<Page>,
}

fn text_is_empty(t: &Text) -> bool {
    match t {
        Text::Plain(s) => s.trim().is_empty(),
        Text::Localized(m) => m.values().all(|s| s.trim().is_empty()),
    }
}

pub fn valid_id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 32
        && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
        && s.chars().next().is_some_and(|c| c.is_ascii_alphanumeric())
        // The admin API has `/api/admin/plugins/market` next to `/api/admin/plugins/{id}`.
        && s != "market"
}

impl Manifest {
    /// Check a manifest against the files that come with it, filling in defaults.
    pub fn validate(&mut self, has_file: &dyn Fn(&str) -> bool) -> Result<()> {
        if !valid_id(&self.id) {
            bail!("manifest `id` must be 1-32 chars of a-z, 0-9, - or _");
        }
        if text_is_empty(&self.name) {
            bail!("manifest `name` is required");
        }
        if self.entry.is_empty() {
            self.entry = "main.js".into();
        }
        if !has_file(&self.entry) {
            bail!("the script {} is not in the package", self.entry);
        }
        if let Some(bad) = self.permissions.iter().find(|p| !PERMISSIONS.contains(&p.as_str())) {
            bail!("unknown permission {bad:?}");
        }
        self.permissions.sort();
        self.permissions.dedup();
        for h in &self.http {
            let name = h.strip_prefix("*.").unwrap_or(h);
            if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == ':') {
                bail!("bad host {h:?} under `http`");
            }
        }
        if !self.http.is_empty() && !self.allows("http") {
            bail!("`http` lists hosts but the \"http\" permission is missing");
        }
        if let Some(bad) = self.public_routes.iter().find(|r| !r.starts_with('/')) {
            bail!("public route {bad:?} must start with /");
        }
        if !self.public_routes.is_empty() && !self.allows("routes:public") {
            bail!("`public_routes` is set but the \"routes:public\" permission is missing");
        }
        for p in &self.pages {
            if !p.file.starts_with("ui/") || !p.file.ends_with(".html") || p.file.contains("..") {
                bail!("page {:?} must be an .html file under ui/", p.file);
            }
            if !has_file(&p.file) {
                bail!("page {} is not in the package", p.file);
            }
            if text_is_empty(&p.title) {
                bail!("page {} needs a title", p.file);
            }
        }
        if !self.pages.is_empty() && !self.allows("routes") {
            // Pages talk to the plugin through its routes; without them they are just files.
            self.permissions.push("routes".into());
            self.permissions.sort();
        }
        self.limits.memory_mb = match self.limits.memory_mb {
            0 => DEFAULT_MEMORY_MB,
            m => m.min(MAX_MEMORY_MB),
        };
        self.limits.timeout_ms = match self.limits.timeout_ms {
            0 => DEFAULT_TIMEOUT_MS,
            t => t.clamp(100, MAX_TIMEOUT_MS),
        };
        self.check_version(crate::consts::VERSION)
    }

    fn check_version(&self, current: &str) -> Result<()> {
        check_vespera(&self.vespera, current).map_err(|e| anyhow!("manifest `vespera`: {e}"))
    }

    pub fn allows(&self, permission: &str) -> bool {
        self.permissions.iter().any(|p| p == permission)
    }

    /// What the admin agrees to when enabling the plugin. An upgrade that asks for
    /// anything else has to be agreed to again.
    pub fn approval_hash(&self) -> String {
        let mut http = self.http.clone();
        http.sort();
        let mut routes = self.public_routes.clone();
        routes.sort();
        let asked = json!({"permissions": self.permissions, "http": http, "public_routes": routes});
        hex::encode(Sha256::digest(asked.to_string().as_bytes()))
    }

    /// Whether `path` (of a route) is open to everyone.
    pub fn is_public_route(&self, path: &str) -> bool {
        self.allows("routes:public")
            && self.public_routes.iter().any(|r| match r.strip_suffix("/*") {
                Some(prefix) => path == prefix || path.starts_with(&format!("{prefix}/")),
                None => r == path,
            })
    }
}

/// Whether `current` satisfies a requirement such as `>=0.1.0-beta.8`; empty asks for nothing.
pub fn check_vespera(wanted: &str, current: &str) -> Result<()> {
    let wanted = wanted.trim().trim_start_matches(">=").trim();
    if wanted.is_empty() {
        return Ok(());
    }
    let min = crate::agent_release::parse_version(wanted).ok_or_else(|| anyhow!("must look like >=0.1.0-beta.8"))?;
    // Builds without a parseable version (development) run anything.
    if crate::agent_release::parse_version(current).is_some_and(|c| c < min) {
        bail!("this plugin needs Vespera {min} or newer (this is {current})");
    }
    Ok(())
}

/// Validate a plugin zip and return its manifest and files.
pub fn parse_zip(data: &[u8]) -> Result<(Manifest, Vec<crate::themes::ThemeFile>)> {
    let files = crate::themes::read_zip(data, MANIFEST, MAX_TOTAL, MAX_FILES)?;
    let raw = &files.iter().find(|(n, _)| n == MANIFEST).expect("read_zip found it").1;
    let mut manifest: Manifest = serde_json::from_slice(raw).context("invalid vespera-plugin.json")?;
    manifest.validate(&|path| files.iter().any(|(n, _)| n == path))?;
    Ok((manifest, files))
}

/// Configuration with the manifest's defaults filled in.
pub fn merged_config(items: &[ConfigItem], stored: &serde_json::Map<String, Value>) -> Value {
    let mut out = serde_json::Map::new();
    for item in items.iter().filter(|i| i.kind != "title" && !i.key.is_empty()) {
        let default = || match item.kind.as_str() {
            "list" | "channels" if item.default.is_null() => json!([]),
            "nodes" if item.default.is_null() => json!({"all_nodes": true, "node_ids": []}),
            _ => item.default.clone(),
        };
        out.insert(item.key.clone(), stored.get(&item.key).cloned().unwrap_or_else(default));
    }
    Value::Object(out)
}

const MIGRATED_KEY: &str = "migrated:traffic_report_plugin";
/// The rules as they were, should anyone need them back.
const LEGACY_KEY: &str = "legacy:traffic_report_rules";

/// What a `traffic_report` rule of before beta.8 becomes: one entry of the plugin's reports.
fn report_from_rule(r: &models::RuleRow) -> Value {
    let p: Value = serde_json::from_str(&r.params).unwrap_or(Value::Null);
    let flag = |k: &str, default: bool| p.get(k).and_then(Value::as_bool).unwrap_or(default);
    let num = |k: &str, default: i64| p.get(k).and_then(Value::as_i64).unwrap_or(default);
    json!({
        // The rule's id, so what it already sent stays sent.
        "id": r.id.to_string(),
        "name": r.name,
        "enabled": r.enabled != 0,
        "daily": flag("daily", true),
        "weekly": flag("weekly", false),
        "monthly": flag("monthly", true),
        "hour": num("hour", 9).clamp(0, 23),
        "weekday": num("weekday", 1).clamp(1, 7).to_string(),
        "channels": serde_json::from_str::<Value>(&r.channel_ids).unwrap_or_else(|_| json!([])),
        "nodes": {
            "all_nodes": r.all_nodes != 0,
            "node_ids": serde_json::from_str::<Value>(&r.node_ids).unwrap_or_else(|_| json!([])),
        },
        "template": p.get("template").and_then(Value::as_str).unwrap_or(""),
    })
}

/// Once, on the first start of beta.8 or later: turn the `traffic_report` rules into
/// the configuration of the traffic report plugin, with the record of what each already
/// sent. The plugin itself is no longer part of the panel: the row waits, off, for it to
/// be installed from the market, and keeps the reports until then. Without any rules
/// nothing is written. All in one transaction, so a crash leaves either the old state or the new.
pub async fn migrate_traffic_reports(db: &crate::db::Db) -> Result<()> {
    let settings = models::settings_all(&db.pool).await?;
    if settings.contains_key(MIGRATED_KEY) {
        return Ok(());
    }
    let rules: Vec<models::RuleRow> =
        models::rules_all(&db.pool).await?.into_iter().filter(|r| r.kind == "traffic_report").collect();
    let reports: Vec<Value> = rules.iter().map(report_from_rule).collect();
    let legacy: Vec<Value> = rules
        .iter()
        .map(|r| {
            json!({
                "id": r.id, "name": r.name, "kind": r.kind, "params": r.params, "all_nodes": r.all_nodes,
                "node_ids": r.node_ids, "channel_ids": r.channel_ids, "cooldown_s": r.cooldown_s, "enabled": r.enabled,
            })
        })
        .collect();
    let t = now();
    let mut tx = db.pool.begin().await?;
    if !rules.is_empty() {
        sqlx::query(
            "INSERT INTO plugins (id, version, enabled, builtin, config, installed_at, updated_at) VALUES ($1,'',0,0,$2,$3,$3) \
             ON CONFLICT (id) DO NOTHING",
        )
        .bind(TRAFFIC_REPORT)
        .bind(json!({"reports": reports}).to_string())
        .bind(t)
        .execute(&mut *tx)
        .await?;
    }
    for (key, marker) in settings.iter().filter(|(k, _)| k.starts_with("report_marker:")) {
        // report_marker:{rule}:{kind} -> marker:{report}:{kind}; stored values are JSON.
        let Some(rest) = key.strip_prefix("report_marker:") else { continue };
        sqlx::query(
            "INSERT INTO plugin_kv (plugin, key, value, updated_at) VALUES ($1,$2,$3,$4) ON CONFLICT (plugin, key) DO NOTHING",
        )
        .bind(TRAFFIC_REPORT)
        .bind(format!("marker:{rest}"))
        .bind(json!(marker).to_string())
        .bind(t)
        .execute(&mut *tx)
        .await?;
    }
    let set = "INSERT INTO settings (key, value) VALUES ($1,$2) ON CONFLICT (key) DO UPDATE SET value = excluded.value";
    if !rules.is_empty() {
        sqlx::query(set).bind(LEGACY_KEY).bind(Value::Array(legacy).to_string()).execute(&mut *tx).await?;
    }
    sqlx::query("DELETE FROM alert_rules WHERE kind = 'traffic_report'").execute(&mut *tx).await?;
    sqlx::query("DELETE FROM settings WHERE key LIKE 'report_marker:%'").execute(&mut *tx).await?;
    sqlx::query(set).bind(MIGRATED_KEY).bind(t.to_string()).execute(&mut *tx).await?;
    tx.commit().await?;
    if !rules.is_empty() {
        tracing::info!(
            reports = rules.len(),
            "traffic report rules moved into the traffic-report plugin; install it from the plugin market"
        );
    }
    Ok(())
}

/// The last lines a plugin logged.
#[derive(Default)]
pub struct LogBuf {
    lines: Mutex<(VecDeque<String>, usize)>,
}

impl LogBuf {
    fn push(&self, level: &str, msg: &str) {
        let msg: String = msg.chars().take(4000).collect();
        let line = format!("{} {:<5} {msg}", chrono::Local::now().format("%m-%d %H:%M:%S"), level);
        let mut g = self.lines.lock();
        g.1 += line.len();
        g.0.push_back(line);
        while g.1 > LOG_BYTES {
            match g.0.pop_front() {
                Some(old) => g.1 -= old.len(),
                None => break,
            }
        }
    }

    pub fn lines(&self) -> Vec<String> {
        self.lines.lock().0.iter().cloned().collect()
    }
}

/// What a running plugin is and may do; shared with its VM thread.
pub struct PluginCtx {
    pub id: String,
    pub manifest: Manifest,
    logs: Arc<LogBuf>,
    /// When it sent its notifications of the last hour.
    pub sent: Mutex<VecDeque<i64>>,
}

impl PluginCtx {
    pub fn allows(&self, permission: &str) -> bool {
        self.manifest.allows(permission)
    }

    pub fn log(&self, level: &str, msg: &str) {
        self.logs.push(level, msg);
    }
}

struct Running {
    ctx: Arc<PluginCtx>,
    handle: runtime::Handle,
}

pub struct Plugins {
    dir: PathBuf,
    running: RwLock<HashMap<String, Arc<Running>>>,
    logs: Mutex<HashMap<String, Arc<LogBuf>>>,
    /// Tokens that let a plugin's sandboxed pages load their files: token -> (plugin, expiry).
    ui_tokens: Mutex<HashMap<String, (String, i64)>>,
    /// Installing, starting and stopping happen one at a time.
    lifecycle: tokio::sync::Mutex<()>,
    pub public_gate: crate::rate::IpLimiter,
    /// Fonts of each plugin, loaded when it first draws a picture.
    fonts: Mutex<HashMap<String, Arc<raster::fontdb::Database>>>,
    /// Live streams open per plugin.
    streams: Mutex<HashMap<String, usize>>,
    /// The last picture of each stream address: (when, JPEG). Viewers of the same
    /// address share it, so a hundred of them cost one drawing.
    frames: Mutex<HashMap<String, (std::time::Instant, bytes::Bytes)>>,
    /// The catalog of the plugin market, as last fetched.
    pub market: market::Market,
}

/// Live streams one plugin may have open at once.
pub const MAX_STREAMS: usize = 32;

impl Plugins {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            dir: data_dir.join("plugins"),
            running: RwLock::new(HashMap::new()),
            logs: Mutex::new(HashMap::new()),
            ui_tokens: Mutex::new(HashMap::new()),
            lifecycle: tokio::sync::Mutex::new(()),
            // Generous: images embedded elsewhere are often fetched through one shared proxy.
            public_gate: crate::rate::IpLimiter::new(240, Duration::from_secs(60)),
            fonts: Mutex::new(HashMap::new()),
            streams: Mutex::new(HashMap::new()),
            frames: Mutex::new(HashMap::new()),
            market: market::Market::default(),
        }
    }

    fn root(&self, id: &str) -> PathBuf {
        self.dir.join(id)
    }

    /// The manifest of an installed plugin, checked again against what is on disk.
    pub fn manifest(&self, id: &str) -> Result<Manifest> {
        if !valid_id(id) {
            bail!("invalid plugin id");
        }
        let root = self.root(id);
        let raw = std::fs::read(root.join(MANIFEST)).with_context(|| format!("plugin {id} is not installed"))?;
        let mut m: Manifest = serde_json::from_slice(&raw).context("invalid vespera-plugin.json")?;
        m.validate(&|path| !path.contains("..") && root.join(path).is_file())?;
        if m.id != id {
            bail!("the manifest in plugins/{id} is for {}", m.id);
        }
        Ok(m)
    }

    fn logbuf(&self, id: &str) -> Arc<LogBuf> {
        self.logs.lock().entry(id.to_string()).or_default().clone()
    }

    pub fn logs(&self, id: &str) -> Vec<String> {
        self.logs.lock().get(id).map(|l| l.lines()).unwrap_or_default()
    }

    fn write_files(&self, id: &str, files: &[(&str, &[u8])]) -> Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        let staging = self.dir.join(format!(".{id}.tmp"));
        let _ = std::fs::remove_dir_all(&staging);
        for (name, content) in files {
            let path = staging.join(name);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(&path, content)?;
        }
        let target = self.root(id);
        let _ = std::fs::remove_dir_all(&target);
        std::fs::rename(&staging, &target)?;
        Ok(())
    }

    /// Start everything that is enabled.
    pub async fn start_all(&self, st: &St) {
        if let Err(e) = self.unbundle(st).await {
            tracing::error!("cannot take over the plugins that used to be built in: {e:#}");
        }
        let rows = match models::plugins_all(&st.meta.pool).await {
            Ok(r) => r,
            Err(e) => return tracing::error!("cannot list plugins: {e:#}"),
        };
        for row in rows.into_iter().filter(|r| r.enabled != 0) {
            if let Err(e) = self.start(st, &row).await {
                tracing::warn!(plugin = %row.id, "plugin not started: {e}");
            }
        }
    }

    /// Start an enabled plugin's VM. On failure the plugin is turned off with the reason.
    async fn start(&self, st: &St, row: &PluginRow) -> Result<(), String> {
        let started = self.try_start(st, row).await;
        if let Err(e) = &started {
            self.logbuf(&row.id).push("error", e);
            let _ = models::plugin_set_state(&st.meta.pool, &row.id, false, &row.approved_hash, e).await;
        }
        started
    }

    /// Before beta.8.4 the traffic report, billing calendar and status image plugins came
    /// with the panel, unpacked into `plugins/` on every start and run without approval.
    /// Their files are still there: they become plugins like any other, approved for
    /// what they ask for now if they were on, so nothing stops working. Updates then
    /// come from the plugin market. One whose files are gone stays listed, off, with
    /// its configuration, until it is installed again.
    async fn unbundle(&self, st: &St) -> Result<()> {
        for row in models::plugins_all(&st.meta.pool).await?.into_iter().filter(|r| r.builtin != 0) {
            match self.manifest(&row.id) {
                Ok(m) => {
                    let hash = if row.enabled != 0 { m.approval_hash() } else { row.approved_hash.clone() };
                    models::plugin_unbundle(&st.meta.pool, &row.id, &m.version, row.enabled != 0, &hash).await?;
                    tracing::info!(plugin = %row.id, version = %m.version, "plugin is no longer built in; it updates from the plugin market");
                }
                Err(_) => {
                    models::plugin_unbundle(&st.meta.pool, &row.id, &row.version, false, &row.approved_hash).await?;
                    tracing::warn!(plugin = %row.id, "plugin is no longer built in and its files are gone; install it from the plugin market");
                }
            }
        }
        Ok(())
    }

    async fn try_start(&self, st: &St, row: &PluginRow) -> Result<(), String> {
        let manifest = self.manifest(&row.id).map_err(|e| format!("{e:#}"))?;
        if manifest.approval_hash() != row.approved_hash {
            return Err("its permissions changed: review and enable it again".into());
        }
        let script = std::fs::read_to_string(self.root(&row.id).join(&manifest.entry))
            .map_err(|e| format!("cannot read {}: {e}", manifest.entry))?;
        let limits = runtime::Limits {
            memory: (manifest.limits.memory_mb as usize) << 20,
            timeout: Duration::from_millis(u64::from(manifest.limits.timeout_ms)),
        };
        let logs = self.logbuf(&row.id);
        logs.push("info", &format!("starting {} {}", row.id, manifest.version));
        let wait = limits.timeout + Duration::from_secs(5);
        let ctx = Arc::new(PluginCtx { id: row.id.clone(), manifest, logs, sent: Mutex::new(VecDeque::new()) });
        let (ready_tx, ready_rx) = tokio::sync::oneshot::channel();
        let handle = runtime::start(st.clone(), ctx.clone(), script, limits, ready_tx)
            .map_err(|e| format!("cannot start a thread: {e}"))?;
        match tokio::time::timeout(wait, ready_rx).await {
            Ok(Ok(Ok(()))) => {
                self.running.write().insert(row.id.clone(), Arc::new(Running { ctx, handle }));
                tracing::info!(plugin = %row.id, "plugin started");
                Ok(())
            }
            Ok(Ok(Err(e))) => {
                handle.stop().await;
                Err(e)
            }
            _ => {
                handle.stop().await;
                Err("the script did not finish loading".into())
            }
        }
    }

    /// The fonts a plugin ships, for turning its SVG into pictures.
    pub fn fonts(&self, id: &str) -> Arc<raster::fontdb::Database> {
        if let Some(f) = self.fonts.lock().get(id) {
            return f.clone();
        }
        let f = raster::load_fonts(&self.root(id));
        self.fonts.lock().insert(id.to_string(), f.clone());
        f
    }

    /// Count a new stream of a plugin, unless it has as many as it may.
    pub fn open_stream(&self, id: &str) -> bool {
        let mut s = self.streams.lock();
        let n = s.entry(id.to_string()).or_default();
        if *n >= MAX_STREAMS {
            return false;
        }
        *n += 1;
        true
    }

    /// A stream ended: tell the plugin and count it out.
    pub fn end_stream(&self, id: &str, stream: u64) {
        if let Some(n) = self.streams.lock().get_mut(id) {
            *n = n.saturating_sub(1);
        }
        self.close_stream(id, stream);
    }

    /// Let the plugin drop a stream it answered with, counted or not.
    pub fn close_stream(&self, id: &str, stream: u64) {
        if let Some(r) = self.running.read().get(id) {
            r.handle.close_stream(stream);
        }
    }

    /// Ask a running plugin for the next picture of a stream.
    pub fn frame(&self, id: &str, stream: u64) -> Option<tokio::sync::oneshot::Receiver<Value>> {
        let r = self.running.read().get(id).cloned()?;
        r.handle.frame(stream)
    }

    /// The picture last drawn for a stream address, if it is not older than `fresh`.
    pub fn shared_frame(&self, key: &str, fresh: Duration) -> Option<bytes::Bytes> {
        let frames = self.frames.lock();
        frames.get(key).filter(|(at, _)| at.elapsed() < fresh).map(|(_, f)| f.clone())
    }

    pub fn keep_frame(&self, key: String, frame: bytes::Bytes) {
        let mut frames = self.frames.lock();
        if frames.len() > 256 {
            frames.retain(|_, (at, _)| at.elapsed() < Duration::from_secs(300));
            if frames.len() > 256 {
                frames.clear();
            }
        }
        frames.insert(key, (std::time::Instant::now(), frame));
    }

    async fn stop(&self, id: &str) {
        self.fonts.lock().remove(id);
        self.frames.lock().retain(|k, _| !k.starts_with(&format!("{id}|")));
        let running = self.running.write().remove(id);
        if let Some(r) = running {
            r.ctx.log("info", "stopped");
            r.handle.stop().await;
        }
    }

    /// A plugin's VM gave up on its own.
    pub async fn failed(&self, st: &St, id: &str, error: &str) {
        self.running.write().remove(id);
        tracing::warn!(plugin = id, "plugin turned off: {error}");
        if let Ok(Some(row)) = models::plugin_get(&st.meta.pool, id).await {
            let _ = models::plugin_set_state(&st.meta.pool, id, false, &row.approved_hash, error).await;
        }
    }

    pub async fn stop_all(&self) {
        let ids: Vec<String> = self.running.read().keys().cloned().collect();
        for id in ids {
            self.stop(&id).await;
        }
    }

    /// Install or upgrade a plugin from a zip. It keeps its configuration and stored
    /// values; it stays on only if it asks for nothing new. `expect` is the (id, version)
    /// the package has to be, when it comes from the market.
    pub async fn install(&self, st: &St, data: &[u8], expect: Option<(&str, &str)>) -> Result<Manifest> {
        let (manifest, files) = parse_zip(data)?;
        if let Some((id, version)) = expect
            && (manifest.id != id || manifest.version != version)
        {
            bail!("the package is {} {}, not {id} {version} as the market says", manifest.id, manifest.version);
        }
        let _one = self.lifecycle.lock().await;
        let id = manifest.id.clone();
        self.stop(&id).await;
        let files: Vec<(&str, &[u8])> = files.iter().map(|(n, d)| (n.as_str(), d.as_slice())).collect();
        self.write_files(&id, &files)?;
        models::plugin_upsert(&st.meta.pool, &id, &manifest.version).await?;
        let row = models::plugin_get(&st.meta.pool, &id).await?.context("just written")?;
        if row.enabled != 0 {
            // `start` turns it off with the reason when the permissions changed.
            let _ = self.start(st, &row).await;
        } else if !row.last_error.is_empty() {
            models::plugin_set_state(&st.meta.pool, &id, false, &row.approved_hash, "").await?;
        }
        Ok(manifest)
    }

    /// Turn a plugin on. `approve` is the hash of the permissions the admin was shown.
    pub async fn enable(&self, st: &St, id: &str, approve: &str) -> Result<(), String> {
        let _one = self.lifecycle.lock().await;
        let manifest = self.manifest(id).map_err(|e| format!("{e:#}"))?;
        let row = models::plugin_get(&st.meta.pool, id).await.ok().flatten().ok_or("plugin not found")?;
        let hash = manifest.approval_hash();
        if approve != hash {
            return Err("approval needed".into());
        }
        self.stop(id).await;
        models::plugin_set_state(&st.meta.pool, id, true, &hash, "").await.map_err(|e| format!("{e:#}"))?;
        let row = PluginRow { enabled: 1, approved_hash: hash, ..row };
        self.start(st, &row).await
    }

    pub async fn disable(&self, st: &St, id: &str) -> Result<()> {
        let _one = self.lifecycle.lock().await;
        let row = models::plugin_get(&st.meta.pool, id).await?.context("plugin not found")?;
        self.stop(id).await;
        models::plugin_set_state(&st.meta.pool, id, false, &row.approved_hash, "").await
    }

    /// Start an enabled plugin afresh, e.g. after its configuration changed.
    pub async fn reload(&self, st: &St, id: &str) -> Result<(), String> {
        let _one = self.lifecycle.lock().await;
        let row = models::plugin_get(&st.meta.pool, id).await.ok().flatten().ok_or("plugin not found")?;
        if row.enabled == 0 {
            return Ok(());
        }
        self.stop(id).await;
        self.start(st, &row).await
    }

    /// Remove a plugin with its files, configuration and stored values.
    pub async fn delete(&self, st: &St, id: &str) -> Result<()> {
        if !valid_id(id) {
            bail!("invalid plugin id");
        }
        let _one = self.lifecycle.lock().await;
        self.stop(id).await;
        let _ = std::fs::remove_dir_all(self.root(id));
        self.logs.lock().remove(id);
        self.ui_tokens.lock().retain(|_, (p, _)| p != id);
        models::plugin_delete(&st.meta.pool, id).await
    }

    /// A plugin's configuration with defaults filled in; `{}` for an unknown plugin.
    pub async fn config(&self, st: &St, id: &str) -> Value {
        let items = match self.running.read().get(id) {
            Some(r) => r.ctx.manifest.configuration.clone(),
            None => self.manifest(id).map(|m| m.configuration).unwrap_or_default(),
        };
        let stored = models::plugin_get(&st.meta.pool, id)
            .await
            .ok()
            .flatten()
            .and_then(|r| serde_json::from_str::<Value>(&r.config).ok())
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default();
        merged_config(&items, &stored)
    }

    /// Tell running plugins about something that happened. Security events only reach
    /// plugins that asked for them.
    pub fn emit(&self, name: &str, payload: Value, security: bool) {
        let running = self.running.read();
        if running.is_empty() {
            return;
        }
        let needs = if security { "events:security" } else { "events" };
        for r in running.values().filter(|r| r.ctx.allows(needs)) {
            r.handle.event(name, &payload);
        }
    }

    /// The manifest of a running plugin.
    pub fn running_manifest(&self, id: &str) -> Option<Manifest> {
        self.running.read().get(id).map(|r| r.ctx.manifest.clone())
    }

    /// Hand a request to a running plugin; `None` when it is not running or is swamped.
    pub fn http(&self, id: &str, req: Value) -> Option<tokio::sync::oneshot::Receiver<Value>> {
        let r = self.running.read().get(id).cloned()?;
        r.handle.http(req)
    }

    /// A token for the pages of a running plugin.
    pub fn ui_token(&self, id: &str) -> Option<String> {
        self.running.read().get(id)?;
        let token = crate::auth::random_token(24);
        let t = now();
        let mut tokens = self.ui_tokens.lock();
        tokens.retain(|_, (_, expires)| *expires > t);
        tokens.insert(token.clone(), (id.to_string(), t + UI_TOKEN_SECS));
        Some(token)
    }

    /// A file under `ui/` of a running plugin, for a valid token.
    pub fn ui_file(&self, id: &str, token: &str, path: &str) -> Option<Vec<u8>> {
        let valid = self.ui_tokens.lock().get(token).is_some_and(|(p, expires)| p == id && *expires > now());
        if !valid || !self.running.read().contains_key(id) {
            return None;
        }
        if path.is_empty() || path.split('/').any(|seg| seg.is_empty() || seg.starts_with('.')) || path.contains('\\') {
            return None;
        }
        std::fs::read(self.root(id).join("ui").join(path)).ok()
    }

    /// Everything installed, for the admin UI.
    pub async fn list(&self, st: &St) -> Result<Vec<Value>> {
        let rows = models::plugins_all(&st.meta.pool).await?;
        Ok(rows
            .into_iter()
            .map(|row| {
                let running = self.running.read().get(&row.id).cloned();
                let stats = running.as_ref().map(|r| {
                    json!({
                        "memory": r.handle.memory.load(std::sync::atomic::Ordering::Relaxed),
                        "dropped_events": r.handle.queued_dropped(),
                    })
                });
                match self.manifest(&row.id) {
                    Ok(m) => {
                        let hash = m.approval_hash();
                        json!({
                            "id": row.id, "version": row.version, "manifest": m, "enabled": row.enabled != 0, "running": running.is_some(),
                            "missing": false, "last_error": row.last_error,
                            "approval_hash": hash, "needs_approval": hash != row.approved_hash,
                            "installed_at": row.installed_at, "updated_at": row.updated_at, "stats": stats,
                        })
                    }
                    // Files gone or broken: still listed, so it can be installed again or removed.
                    Err(e) => {
                        let missing = !self.root(&row.id).join(MANIFEST).exists();
                        json!({
                            "id": row.id, "version": row.version, "manifest": Value::Null, "enabled": false, "running": false,
                            "missing": missing,
                            "last_error": if missing { String::new() } else { format!("{e:#}") },
                            "approval_hash": "", "needs_approval": false, "installed_at": row.installed_at,
                            "updated_at": row.updated_at, "stats": Value::Null,
                        })
                    }
                }
            })
            .collect())
    }

    /// What the performance page shows of each running plugin.
    pub fn stats(&self) -> Vec<Value> {
        let mut v: Vec<Value> = self
            .running
            .read()
            .iter()
            .map(|(id, r)| {
                json!({
                    "id": id,
                    "memory": r.handle.memory.load(std::sync::atomic::Ordering::Relaxed),
                    "dropped_events": r.handle.queued_dropped(),
                })
            })
            .collect();
        v.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
        v
    }
}

#[cfg(test)]
mod tests;
