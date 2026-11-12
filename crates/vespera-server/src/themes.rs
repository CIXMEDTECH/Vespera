//! Installable public themes. A theme is a static web app packed as a zip with
//! `vespera-theme.json` and `index.html` at its root. It replaces the public
//! pages; `/admin` and `/login` always use the built-in UI.
//!
//! Besides `default`, the built-in UI ships skins (see [`SKINS`]): they reuse its
//! pages with another look, and keep their options like installed themes do.

use std::collections::HashMap;
use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context, Result, anyhow, bail};
use bytes::Bytes;
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::db::models;
use crate::state::St;

pub const MANIFEST: &str = "vespera-theme.json";
pub const DEFAULT: &str = "default";
/// Built-in skins of the default UI, with their manifests.
pub const SKINS: &[(&str, &str)] =
    &[("ios6", include_str!("themes/ios6.json")), ("aurora", include_str!("themes/aurora.json"))];
const MAX_TOTAL: u64 = 50 << 20;
const MAX_FILES: usize = 2000;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Manifest {
    pub name: String,
    pub short: String,
    pub version: String,
    pub author: String,
    pub description: String,
    /// Path of a preview image inside the theme.
    pub preview: Option<String>,
    /// Sidebar label of the theme's settings page; defaults to "<name> settings".
    pub menu_name: Option<Text>,
    pub configuration: Vec<ConfigItem>,
}

/// A plain string or one per language, e.g. `{ "zh": "标题", "en": "Title" }`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Text {
    Plain(String),
    Localized(HashMap<String, String>),
}

impl Default for Text {
    fn default() -> Self {
        Self::Plain(String::new())
    }
}

/// One user-editable theme option, rendered as a form field in the admin UI.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ConfigItem {
    /// Not needed for `title` items.
    pub key: String,
    /// `string`, `number`, `switch`, `select`, `textarea`, `color`, or `title`,
    /// which starts a group of the items after it (shown as tabs). Plugins also have
    /// `channels`, `nodes` and `list`.
    #[serde(rename = "type")]
    pub kind: String,
    pub name: Text,
    pub help: Option<Text>,
    pub default: Value,
    /// For `select`: strings or `{ "value": ..., "label": ... }` objects.
    pub options: Vec<Value>,
    /// For `list` (plugins): the fields of one entry.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub fields: Vec<ConfigItem>,
}

pub struct LoadedTheme {
    pub manifest: Manifest,
    /// path -> (content, gzip-compressed content for text files)
    pub files: HashMap<String, (Bytes, Option<Bytes>)>,
}

pub struct Themes {
    dir: PathBuf,
    active: RwLock<Option<Arc<LoadedTheme>>>,
}

/// Whether `short` names a built-in skin.
pub fn is_skin(short: &str) -> bool {
    SKINS.iter().any(|(s, _)| *s == short)
}

/// Manifest of a built-in skin.
pub fn skin_manifest(short: &str) -> Option<Manifest> {
    let (_, raw) = SKINS.iter().find(|(s, _)| *s == short)?;
    let mut m: Manifest = serde_json::from_str(raw).expect("built-in skin manifest is valid");
    m.version = crate::consts::VERSION.to_string();
    Some(m)
}

/// Names an uploaded theme may use: not `default` or a built-in skin.
fn valid_short(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 32
        && s != DEFAULT
        && !is_skin(s)
        && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
        && s.chars().next().is_some_and(|c| c.is_ascii_alphanumeric())
}

/// (path relative to the theme root, content)
pub type ThemeFile = (String, Vec<u8>);

/// The files of a package zip (a theme or a plugin) with `manifest` at its root.
/// Zips that wrap everything in one top-level folder are accepted too.
pub fn read_zip(data: &[u8], manifest: &str, max_total: u64, max_files: usize) -> Result<Vec<ThemeFile>> {
    let mut zip = zip::ZipArchive::new(Cursor::new(data)).context("not a zip file")?;
    if zip.len() > max_files {
        bail!("too many files (max {max_files})");
    }
    let mut files = Vec::new();
    let mut total = 0u64;
    for i in 0..zip.len() {
        let mut f = zip.by_index(i)?;
        if f.is_dir() {
            continue;
        }
        let name = f.enclosed_name().ok_or_else(|| anyhow!("unsafe path in zip: {}", f.name()))?;
        let name = name.to_string_lossy().replace('\\', "/");
        if name.starts_with("__MACOSX/") || name.ends_with(".DS_Store") {
            continue;
        }
        total += f.size();
        if total > max_total {
            bail!("the package is larger than {} MB", max_total >> 20);
        }
        let mut buf = Vec::with_capacity(f.size() as usize);
        f.by_ref().take(max_total).read_to_end(&mut buf)?;
        files.push((name, buf));
    }
    if !files.iter().any(|(n, _)| n == manifest) {
        let prefix = files
            .iter()
            .find(|(n, _)| n.ends_with(&format!("/{manifest}")) && n.matches('/').count() == 1)
            .map(|(n, _)| n.trim_end_matches(manifest).to_string())
            .ok_or_else(|| anyhow!("{manifest} not found"))?;
        files = files.into_iter().filter_map(|(n, d)| n.strip_prefix(&prefix).map(|r| (r.to_string(), d))).collect();
    }
    Ok(files)
}

/// Validate a theme zip and return its manifest and files.
pub fn parse_zip(data: &[u8]) -> Result<(Manifest, Vec<ThemeFile>)> {
    let files = read_zip(data, MANIFEST, MAX_TOTAL, MAX_FILES)?;
    let manifest_raw = files.iter().find(|(n, _)| n == MANIFEST).map(|(_, d)| d.clone()).expect("checked above");
    let manifest: Manifest = serde_json::from_slice(&manifest_raw).context("invalid vespera-theme.json")?;
    if !valid_short(&manifest.short) {
        bail!("manifest `short` must be 1-32 chars of a-z, 0-9, - or _ (and not the name of a built-in theme)");
    }
    if manifest.name.trim().is_empty() {
        bail!("manifest `name` is required");
    }
    if !files.iter().any(|(n, _)| n == "index.html") {
        bail!("index.html not found");
    }
    Ok((manifest, files))
}

fn compressible(path: &str) -> bool {
    [".html", ".js", ".mjs", ".css", ".json", ".svg", ".txt", ".map", ".xml"].iter().any(|e| path.ends_with(e))
}

fn gzip(data: &[u8]) -> Option<Bytes> {
    let mut enc = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    enc.write_all(data).ok()?;
    enc.finish().ok().map(Bytes::from)
}

impl Themes {
    pub fn new(data_dir: &Path) -> Self {
        Self { dir: data_dir.join("themes"), active: RwLock::new(None) }
    }

    pub fn active(&self) -> Option<Arc<LoadedTheme>> {
        self.active.read().clone()
    }

    fn manifest_of(&self, short: &str) -> Result<Manifest> {
        let raw = std::fs::read(self.dir.join(short).join(MANIFEST))?;
        Ok(serde_json::from_slice(&raw)?)
    }

    pub fn list(&self) -> Vec<Manifest> {
        let Ok(rd) = std::fs::read_dir(&self.dir) else { return Vec::new() };
        let mut out: Vec<Manifest> = rd
            .filter_map(|e| e.ok())
            .filter_map(|e| e.file_name().to_str().map(str::to_string))
            .filter(|n| valid_short(n))
            .filter_map(|n| self.manifest_of(&n).ok())
            .collect();
        out.sort_by(|a, b| a.name.cmp(&b.name));
        out
    }

    /// Unpack a theme zip into `themes/<short>`, replacing an existing copy.
    pub fn install(&self, data: &[u8]) -> Result<Manifest> {
        let (manifest, files) = parse_zip(data)?;
        std::fs::create_dir_all(&self.dir)?;
        let staging = self.dir.join(format!(".{}.tmp", manifest.short));
        let _ = std::fs::remove_dir_all(&staging);
        for (name, content) in &files {
            let path = staging.join(name);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(&path, content)?;
        }
        let target = self.dir.join(&manifest.short);
        let _ = std::fs::remove_dir_all(&target);
        std::fs::rename(&staging, &target)?;
        Ok(manifest)
    }

    pub fn delete(&self, short: &str) -> Result<()> {
        if !valid_short(short) {
            bail!("invalid theme name");
        }
        std::fs::remove_dir_all(self.dir.join(short)).context("theme not found")?;
        Ok(())
    }

    /// Load a theme into memory and make it the active one (`default` and the skins clear it).
    pub fn activate(&self, short: &str) -> Result<()> {
        if short == DEFAULT || short.is_empty() || is_skin(short) {
            *self.active.write() = None;
            return Ok(());
        }
        if !valid_short(short) {
            bail!("invalid theme name");
        }
        let root = self.dir.join(short);
        let manifest = self.manifest_of(short).with_context(|| format!("theme {short} is not installed"))?;
        let mut files = HashMap::new();
        let mut stack = vec![root.clone()];
        while let Some(dir) = stack.pop() {
            for entry in std::fs::read_dir(&dir)? {
                let path = entry?.path();
                if path.is_dir() {
                    stack.push(path);
                    continue;
                }
                let rel = path.strip_prefix(&root)?.to_string_lossy().replace('\\', "/");
                let data = std::fs::read(&path)?;
                let gz = (compressible(&rel) && data.len() > 1024).then(|| gzip(&data)).flatten();
                files.insert(rel, (Bytes::from(data), gz));
            }
        }
        *self.active.write() = Some(Arc::new(LoadedTheme { manifest, files }));
        Ok(())
    }

    /// Manifest of an installed theme or a built-in skin.
    pub fn installed(&self, short: &str) -> Option<Manifest> {
        skin_manifest(short).or_else(|| valid_short(short).then(|| self.manifest_of(short).ok()).flatten())
    }
}

fn config_key(short: &str) -> String {
    format!("theme_config:{short}")
}

pub async fn load_config(st: &St, short: &str) -> serde_json::Map<String, Value> {
    let all = models::settings_all(&st.meta.pool).await.unwrap_or_default();
    all.get(&config_key(short))
        .and_then(|v| serde_json::from_str::<Value>(v).ok())
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default()
}

pub async fn save_config(st: &St, short: &str, values: &Value) -> Result<()> {
    if !values.is_object() {
        bail!("config must be an object");
    }
    models::setting_set(&st.meta.pool, &config_key(short), &values.to_string()).await
}

/// Configuration with manifest defaults filled in.
pub fn merged_config(manifest: &Manifest, stored: &serde_json::Map<String, Value>) -> Value {
    let mut out = serde_json::Map::new();
    for item in manifest.configuration.iter().filter(|i| i.kind != "title" && !i.key.is_empty()) {
        out.insert(item.key.clone(), stored.get(&item.key).cloned().unwrap_or_else(|| item.default.clone()));
    }
    Value::Object(out)
}

pub async fn public_info(st: &St) -> Value {
    let manifest = match st.themes.active() {
        Some(t) => Some(t.manifest.clone()),
        None => skin_manifest(&st.settings().active_theme),
    };
    match manifest {
        Some(m) => {
            let stored = load_config(st, &m.short).await;
            json!({
                "short": m.short,
                "name": m.name,
                "version": m.version,
                "config": merged_config(&m, &stored),
            })
        }
        None => json!({ "short": DEFAULT, "name": "Vespera", "version": crate::consts::VERSION, "config": {} }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zip::write::SimpleFileOptions;

    fn make_zip(entries: &[(&str, &str)]) -> Vec<u8> {
        let mut w = zip::ZipWriter::new(Cursor::new(Vec::new()));
        let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        for (name, content) in entries {
            w.start_file(*name, opts).unwrap();
            w.write_all(content.as_bytes()).unwrap();
        }
        w.finish().unwrap().into_inner()
    }

    const MANIFEST_JSON: &str = r#"{"name":"Demo","short":"demo","version":"1.0","menu_name":{"zh":"演示","en":"Demo"},
        "configuration":[{"type":"title","name":"General"},{"key":"title","type":"string","name":{"zh":"标题"},"default":"Hi"}]}"#;

    #[test]
    fn parses_flat_and_wrapped() {
        let flat = make_zip(&[(MANIFEST, MANIFEST_JSON), ("index.html", "<html>"), ("assets/a.js", "x")]);
        let (m, files) = parse_zip(&flat).unwrap();
        assert_eq!(m.short, "demo");
        assert!(files.iter().any(|(n, _)| n == "assets/a.js"));

        let wrapped =
            make_zip(&[("demo-theme/vespera-theme.json", MANIFEST_JSON), ("demo-theme/index.html", "<html>")]);
        let (_, files) = parse_zip(&wrapped).unwrap();
        assert!(files.iter().any(|(n, _)| n == "index.html"));
    }

    #[test]
    fn rejects_bad_themes() {
        assert!(parse_zip(b"not a zip").is_err());
        assert!(parse_zip(&make_zip(&[("index.html", "x")])).is_err());
        assert!(parse_zip(&make_zip(&[(MANIFEST, MANIFEST_JSON)])).is_err());
        for short in ["default", "ios6", "aurora"] {
            let bad_short = format!(r#"{{"name":"x","short":"{short}"}}"#);
            assert!(parse_zip(&make_zip(&[(MANIFEST, &bad_short), ("index.html", "x")])).is_err());
        }
        let slip = make_zip(&[(MANIFEST, MANIFEST_JSON), ("index.html", "x"), ("../evil.sh", "rm")]);
        assert!(parse_zip(&slip).unwrap_err().to_string().contains("unsafe path"));
    }

    #[test]
    fn skins() {
        for (short, _) in SKINS {
            let m = skin_manifest(short).unwrap();
            assert_eq!(&m.short, short);
            assert!(!merged_config(&m, &serde_json::Map::new()).as_object().unwrap().is_empty());
        }
        let themes = Themes::new(&std::env::temp_dir().join("vespera-no-themes"));
        assert_eq!(themes.installed("ios6").unwrap().name, "iOS 6");
        assert!(themes.installed("nope").is_none());
    }

    #[test]
    fn install_activate_delete() {
        let dir = std::env::temp_dir().join(format!("vespera-themes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let themes = Themes::new(&dir);
        let big = "a".repeat(4096);
        themes
            .install(&make_zip(&[(MANIFEST, MANIFEST_JSON), ("index.html", "<html>"), ("app.js", big.as_str())]))
            .unwrap();
        assert_eq!(themes.list().len(), 1);
        themes.activate("demo").unwrap();
        let t = themes.active().unwrap();
        assert!(t.files["app.js"].1.is_some(), "large text files are pre-gzipped");
        let cfg = merged_config(&t.manifest, &serde_json::Map::new());
        assert_eq!(cfg["title"], "Hi");
        assert_eq!(cfg.as_object().unwrap().len(), 1, "title items hold no value");
        assert!(matches!(t.manifest.menu_name, Some(Text::Localized(_))));
        themes.activate(DEFAULT).unwrap();
        assert!(themes.active().is_none());
        themes.activate("aurora").unwrap();
        assert!(themes.active().is_none(), "skins use the built-in UI");
        themes.delete("demo").unwrap();
        assert!(themes.list().is_empty());
        assert!(themes.delete("aurora").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
