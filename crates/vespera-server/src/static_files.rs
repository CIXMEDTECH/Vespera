//! Web UI delivery: the embedded built-in UI (Vite output with `.br` / `.gz`
//! siblings), the active theme (if any) for public pages, and the site logo.
//! Every `index.html` gets the site title, custom head/body and accent color injected.

use std::collections::HashMap;
use std::sync::Arc;

use axum::body::{Body, Bytes};
use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use parking_lot::RwLock;
use rust_embed::RustEmbed;

use crate::state::{Settings, St};

#[derive(RustEmbed)]
#[folder = "../../web/dist"]
struct Assets;

/// Rendered index pages keyed by theme short name.
static INDEX: RwLock<Option<HashMap<String, Arc<String>>>> = RwLock::new(None);

pub fn invalidate_index() {
    *INDEX.write() = None;
}

fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

const LOGO_TYPES: &[&str] =
    &["image/png", "image/svg+xml", "image/x-icon", "image/vnd.microsoft.icon", "image/webp", "image/jpeg"];

fn logo_paths(st: &St) -> (std::path::PathBuf, std::path::PathBuf) {
    let dir = st.data_dir.join("branding");
    (dir.join("logo"), dir.join("logo.type"))
}

/// Modification time of the custom logo (0 = none); used for cache busting.
pub fn logo_version(st: &St) -> i64 {
    std::fs::metadata(logo_paths(st).0)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub fn save_logo(st: &St, content_type: &str, data: &[u8]) -> anyhow::Result<()> {
    let ct = content_type.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
    anyhow::ensure!(LOGO_TYPES.contains(&ct.as_str()), "unsupported image type {ct:?} (png, svg, ico, webp or jpeg)");
    anyhow::ensure!(!data.is_empty() && data.len() <= 1 << 20, "logo must be at most 1 MB");
    let (file, type_file) = logo_paths(st);
    std::fs::create_dir_all(file.parent().expect("has parent"))?;
    std::fs::write(&file, data)?;
    std::fs::write(&type_file, ct)?;
    invalidate_index();
    Ok(())
}

pub fn delete_logo(st: &St) {
    let (file, type_file) = logo_paths(st);
    let _ = std::fs::remove_file(file);
    let _ = std::fs::remove_file(type_file);
    invalidate_index();
}

fn custom_logo(st: &St) -> Option<(Vec<u8>, String)> {
    let (file, type_file) = logo_paths(st);
    let data = std::fs::read(file).ok()?;
    let ct = std::fs::read_to_string(type_file).unwrap_or_else(|_| "image/png".into());
    Some((data, ct))
}

/// Accent and background of one color mode.
fn mode_vars(accent: &str, bg: &str) -> String {
    let mut v = String::new();
    if crate::api::valid_hex_color(accent) {
        // Text on the accent flips with its brightness.
        let fg = if crate::api::luminance(accent) > 0.4 { "#17130a" } else { "#ffffff" };
        v.push_str(&format!("--accent:{accent};--accent-fg:{fg};"));
    }
    if crate::api::valid_hex_color(bg) {
        v.push_str(&format!("--vespera-bg-color:{bg};"));
    }
    v
}

/// The `<style>` with the global theme settings, for every theme.
fn theme_style(s: &Settings) -> String {
    let mut css = String::new();
    let mut shared = style_vars(s);
    // Both modes by name, for themes that do not switch with a `.dark` class.
    for (name, value) in [
        ("--vespera-accent-light", &s.accent_light),
        ("--vespera-accent-dark", &s.accent_dark),
        ("--vespera-bg-color-light", &s.bg_color_light),
        ("--vespera-bg-color-dark", &s.bg_color_dark),
    ] {
        if crate::api::valid_hex_color(value) {
            shared.push_str(&format!("{name}:{value};"));
        }
    }
    if !shared.is_empty() {
        css.push_str(&format!(":root,.dark{{{shared}}}"));
    }
    let light = mode_vars(&s.accent_light, &s.bg_color_light);
    if !light.is_empty() {
        css.push_str(&format!(":root:not(.dark){{{light}}}"));
    }
    let dark = mode_vars(&s.accent_dark, &s.bg_color_dark);
    if !dark.is_empty() {
        css.push_str(&format!(":root.dark{{{dark}}}"));
    }
    if css.is_empty() { css } else { format!("<style id=\"vespera-theme-vars\">{css}</style>") }
}

/// CSS variables of the global theme settings shared by both color modes.
fn style_vars(s: &Settings) -> String {
    let mut v = String::new();
    if !s.font_family.is_empty() && crate::api::valid_font_family(&s.font_family) {
        v.push_str(&format!("--vespera-font:{};", s.font_family));
    }
    let scale = match s.radius.as_str() {
        "none" => "0",
        "small" => "0.5",
        "large" => "1.5",
        _ => "",
    };
    if !scale.is_empty() {
        v.push_str(&format!("--vespera-radius-scale:{scale};"));
    }
    for (name, url) in [("light", &s.bg_light), ("dark", &s.bg_dark)] {
        if !url.is_empty() && crate::api::valid_css_url(url) {
            v.push_str(&format!("--vespera-bg-{name}:url(\"{url}\");"));
        }
    }
    if !s.bg_light.is_empty() || !s.bg_dark.is_empty() {
        v.push_str(&format!(
            "--vespera-bg-blur:{}px;--vespera-bg-overlay:{};",
            s.bg_blur.min(40),
            f64::from(s.bg_overlay.min(90)) / 100.0
        ));
    }
    v
}

/// Insert title, description, global theme styles, custom head/body and logo version into an index page.
fn inject(html: &str, s: &Settings, logo_version: i64) -> String {
    let mut html = html.to_string();
    if let (Some(a), Some(b)) = (html.find("<title>"), html.find("</title>")) {
        html.replace_range(a + 7..b, &escape_html(&s.site_name));
    }
    if logo_version > 0 {
        html = html.replace("href=\"/favicon.svg\"", &format!("href=\"/favicon.svg?v={logo_version}\""));
    }
    // Read by the boot script of the built-in UI, so they go first.
    let mut meta = format!("<meta name=\"vespera-color-mode\" content=\"{}\">", escape_html(&s.color_mode));
    if crate::themes::is_skin(&s.active_theme) {
        meta.push_str(&format!("<meta name=\"vespera-skin\" content=\"{}\">", s.active_theme));
    }
    match html.find("<head>") {
        Some(i) => html.insert_str(i + 6, &meta),
        None => html = format!("{meta}{html}"),
    }
    let mut head = String::new();
    if !s.site_description.is_empty() {
        head.push_str(&format!("<meta name=\"description\" content=\"{}\">", escape_html(&s.site_description)));
    }
    head.push_str(&theme_style(s));
    head.push_str(&s.custom_head);
    if !head.is_empty() {
        html = html.replacen("</head>", &format!("{head}</head>"), 1);
    }
    if !s.custom_body.is_empty() {
        match html.rfind("</body>") {
            Some(i) => html.insert_str(i, &s.custom_body),
            None => html.push_str(&s.custom_body),
        }
    }
    html
}

fn index_for(st: &St, theme: Option<&crate::themes::LoadedTheme>) -> Option<Arc<String>> {
    let key = theme.map(|t| t.manifest.short.clone()).unwrap_or_default();
    if let Some(i) = INDEX.read().as_ref().and_then(|m| m.get(&key)).cloned() {
        return Some(i);
    }
    let raw = match theme {
        Some(t) => String::from_utf8_lossy(&t.files.get("index.html")?.0).into_owned(),
        None => String::from_utf8_lossy(&Assets::get("index.html")?.data).into_owned(),
    };
    let html = Arc::new(inject(&raw, &st.settings(), logo_version(st)));
    // Debug builds read built-in assets from disk, so their index may change under us.
    if theme.is_some() || !cfg!(debug_assertions) {
        INDEX.write().get_or_insert_default().insert(key, html.clone());
    }
    Some(html)
}

/// Tell the built-in UI where its admin pages are. Only pages under that path carry it,
/// so visitors of the public site cannot read the path from the page source.
fn with_admin_base(html: &str, admin: &str) -> String {
    html.replacen("<head>", &format!("<head><meta name=\"vespera-admin-base\" content=\"/{admin}\">"), 1)
}

fn accepts(headers: &HeaderMap, enc: &str) -> bool {
    headers.get(header::ACCEPT_ENCODING).and_then(|v| v.to_str().ok()).is_some_and(|v| v.contains(enc))
}

fn html_response(html: &str) -> Response {
    ([(header::CONTENT_TYPE, "text/html; charset=utf-8"), (header::CACHE_CONTROL, "no-cache")], html.to_owned())
        .into_response()
}

fn file_response(data: Bytes, mime: &str, cache: &'static str, encoding: Option<&'static str>) -> Response {
    let mut resp = Response::new(Body::from(data));
    let h = resp.headers_mut();
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_str(mime).unwrap_or(HeaderValue::from_static("application/octet-stream")),
    );
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static(cache));
    h.insert(header::VARY, HeaderValue::from_static("Accept-Encoding"));
    if let Some(enc) = encoding {
        h.insert(header::CONTENT_ENCODING, HeaderValue::from_static(enc));
    }
    resp
}

pub async fn serve(State(st): State<St>, method: Method, uri: Uri, headers: HeaderMap) -> Response {
    let path = uri.path().trim_start_matches('/');
    if path.starts_with("api/") {
        return (StatusCode::NOT_FOUND, axum::Json(serde_json::json!({"error": "not found"}))).into_response();
    }
    if method != Method::GET && method != Method::HEAD {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }

    // Guests of a strictly private panel get the bare built-in UI, without any of this site.
    let strict = st.settings().strict_private;
    let guest = strict && !path.starts_with("assets/") && !crate::auth::is_admin(&st, &headers).await;

    // Site logo, also used as favicon.
    if (path == "favicon.svg" || path == "logo")
        && !guest
        && let Some((data, ct)) = custom_logo(&st)
    {
        return file_response(Bytes::from(data), &ct, "public, max-age=300", None);
    }

    // A share link: remember it in a cookie and drop it from the address.
    if !strict
        && let Some(token) = uri.query().and_then(|q| q.split('&').find_map(|kv| kv.strip_prefix("share=")))
        && let Some(cookie) = crate::share::cookie(token, crate::auth::is_https(&headers))
    {
        let rest: Vec<&str> = uri.query().unwrap_or("").split('&').filter(|kv| !kv.starts_with("share=")).collect();
        let location =
            if rest.is_empty() { uri.path().to_string() } else { format!("{}?{}", uri.path(), rest.join("&")) };
        return (StatusCode::FOUND, [(header::LOCATION, location), (header::SET_COOKIE, cookie)]).into_response();
    }

    // Themes only replace public pages; admin and login always use the built-in UI.
    let admin = st.admin_path();
    let admin_route = path.strip_prefix(admin.as_str()).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'));
    let builtin_route =
        path == "login" || admin_route || path == "latency" || st.status_pages.read().iter().any(|p| p.slug == path);
    let theme = if builtin_route {
        None
    } else {
        match st.themes.active() {
            Some(t) if st.settings().private_site => {
                let admin = crate::auth::is_admin(&st, &headers).await;
                // Guests on a private site get the built-in UI, which redirects to login.
                (admin || crate::share::allowed(&st, &headers)).then_some(t)
            }
            other => other,
        }
    };

    let mime = mime_guess::from_path(path).first_or_octet_stream();
    if let Some(t) = &theme
        && path != "index.html"
        && let Some((data, gz)) = t.files.get(path)
    {
        return match gz {
            Some(gz) if accepts(&headers, "gzip") => {
                file_response(gz.clone(), mime.as_ref(), "public, max-age=3600", Some("gzip"))
            }
            _ => file_response(data.clone(), mime.as_ref(), "public, max-age=3600", None),
        };
    }

    let is_asset = !path.is_empty() && path != "index.html" && Assets::get(path).is_some();
    if !is_asset {
        if guest {
            return match Assets::get("index.html") {
                Some(f) => {
                    let html = inject(&String::from_utf8_lossy(&f.data), &Settings::neutral(), 0);
                    html_response(&if admin_route { with_admin_base(&html, &admin) } else { html })
                }
                None => StatusCode::NOT_FOUND.into_response(),
            };
        }
        // SPA route: the (customized) index of the theme or the built-in UI.
        return match index_for(&st, theme.as_deref()) {
            Some(html) if admin_route => html_response(&with_admin_base(&html, &admin)),
            Some(html) => html_response(&html),
            None => (StatusCode::NOT_FOUND, "web UI not built (run `npm run build` in web/)").into_response(),
        };
    }

    let cache =
        if path.starts_with("assets/") { "public, max-age=31536000, immutable" } else { "public, max-age=3600" };
    let (data, encoding) = if accepts(&headers, "br")
        && let Some(f) = Assets::get(&format!("{path}.br"))
    {
        (f.data, Some("br"))
    } else if accepts(&headers, "gzip")
        && let Some(f) = Assets::get(&format!("{path}.gz"))
    {
        (f.data, Some("gzip"))
    } else {
        (Assets::get(path).map(|f| f.data).unwrap_or_default(), None)
    };
    file_response(Bytes::from(data.into_owned()), mime.as_ref(), cache, encoding)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn injection() {
        let s = Settings {
            site_name: "A <b>".into(),
            accent_light: "#112233".into(),
            accent_dark: "#ffcc66".into(),
            bg_color_dark: "#101418".into(),
            custom_body: "<script>x()</script>".into(),
            ..Default::default()
        };
        let html = inject(
            "<html><head><title>Vespera</title><link rel=\"icon\" href=\"/favicon.svg\" /></head><body></body></html>",
            &s,
            42,
        );
        assert!(html.contains("<title>A &lt;b&gt;</title>"));
        assert!(html.contains(":root:not(.dark){--accent:#112233;--accent-fg:#ffffff;}"));
        assert!(html.contains(":root.dark{--accent:#ffcc66;--accent-fg:#17130a;--vespera-bg-color:#101418;}"));
        assert!(html.contains("--vespera-accent-light:#112233;--vespera-accent-dark:#ffcc66;"));
        assert!(html.contains("favicon.svg?v=42"));
        assert!(html.contains("<script>x()</script></body>"));
        let bad = Settings {
            accent_light: "red;}</style><script>".into(),
            bg_color_light: "x;}</style><script>".into(),
            font_family: "x;}</style><script>".into(),
            bg_light: "https://a/b.png\");}</style><script>".into(),
            ..Default::default()
        };
        let html = inject("<head></head>", &bad, 0);
        assert!(!html.contains("<script>"));
        assert!(!html.contains("--vespera-bg-light"));

        let s = Settings {
            font_family: "\"Inter\", sans-serif".into(),
            radius: "large".into(),
            bg_dark: "/bg.webp".into(),
            bg_blur: 8,
            bg_overlay: 30,
            color_mode: "dark".into(),
            active_theme: "aurora".into(),
            ..Default::default()
        };
        let html = inject("<head></head>", &s, 0);
        assert!(html.contains("--vespera-font:\"Inter\", sans-serif;"));
        assert!(html.contains("--vespera-radius-scale:1.5;"));
        assert!(html.contains("--vespera-bg-dark:url(\"/bg.webp\");"));
        assert!(html.contains("--vespera-bg-blur:8px;--vespera-bg-overlay:0.3;"));
        assert!(html.starts_with("<head><meta name=\"vespera-color-mode\" content=\"dark\">"));
        assert!(html.contains("<meta name=\"vespera-skin\" content=\"aurora\">"));
        assert!(!html.contains("vespera-admin-base"), "public pages do not name the admin path");
        assert!(
            with_admin_base(&html, "console")
                .starts_with("<head><meta name=\"vespera-admin-base\" content=\"/console\">")
        );
    }
}
