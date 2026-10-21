//! Embedded web UI. Assets are built by Vite (with `.br` / `.gz` siblings) and
//! compiled into the binary; `index.html` gets the site title and custom head injected.

use std::sync::Arc;

use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, HeaderValue, Method, StatusCode, Uri, header};
use axum::response::{IntoResponse, Response};
use parking_lot::RwLock;
use rust_embed::RustEmbed;

use crate::state::St;

#[derive(RustEmbed)]
#[folder = "../../web/dist"]
struct Assets;

static INDEX: RwLock<Option<Arc<String>>> = RwLock::new(None);

pub fn invalidate_index() {
    *INDEX.write() = None;
}

fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn index_html(st: &St) -> Option<Arc<String>> {
    if let Some(i) = INDEX.read().clone() {
        return Some(i);
    }
    let file = Assets::get("index.html")?;
    let mut html = String::from_utf8_lossy(&file.data).into_owned();
    let s = st.settings();
    let title = escape_html(&s.site_name);
    if let (Some(a), Some(b)) = (html.find("<title>"), html.find("</title>")) {
        html.replace_range(a + 7..b, &title);
    }
    if !s.site_description.is_empty() {
        let meta = format!("<meta name=\"description\" content=\"{}\">", escape_html(&s.site_description));
        html = html.replacen("</head>", &format!("{meta}</head>"), 1);
    }
    if !s.custom_head.is_empty() {
        html = html.replacen("</head>", &format!("{}</head>", s.custom_head), 1);
    }
    let html = Arc::new(html);
    // Debug builds read assets from disk, so the index may change under us.
    if !cfg!(debug_assertions) {
        *INDEX.write() = Some(html.clone());
    }
    Some(html)
}

fn accepts(headers: &HeaderMap, enc: &str) -> bool {
    headers.get(header::ACCEPT_ENCODING).and_then(|v| v.to_str().ok()).is_some_and(|v| v.contains(enc))
}

pub async fn serve(State(st): State<St>, method: Method, uri: Uri, headers: HeaderMap) -> Response {
    let path = uri.path().trim_start_matches('/');
    if path.starts_with("api/") {
        return (StatusCode::NOT_FOUND, axum::Json(serde_json::json!({"error": "not found"}))).into_response();
    }
    if method != Method::GET && method != Method::HEAD {
        return StatusCode::METHOD_NOT_ALLOWED.into_response();
    }

    let is_asset = !path.is_empty() && path != "index.html" && Assets::get(path).is_some();
    if !is_asset {
        // SPA route: always the (customized) index.
        let Some(html) = index_html(&st) else {
            return (StatusCode::NOT_FOUND, "web UI not built (run `npm run build` in web/)").into_response();
        };
        return (
            [(header::CONTENT_TYPE, "text/html; charset=utf-8"), (header::CACHE_CONTROL, "no-cache")],
            html.as_str().to_owned(),
        )
            .into_response();
    }

    let mime = mime_guess::from_path(path).first_or_octet_stream();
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
    let mut resp = Response::new(Body::from(data.into_owned()));
    let h = resp.headers_mut();
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_str(mime.as_ref()).unwrap_or(HeaderValue::from_static("application/octet-stream")),
    );
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static(cache));
    h.insert(header::VARY, HeaderValue::from_static("Accept-Encoding"));
    if let Some(enc) = encoding {
        h.insert(header::CONTENT_ENCODING, HeaderValue::from_static(enc));
    }
    resp
}
