//! Plugins: the admin's side (install, approve, configure, logs) and the door
//! through which requests reach a plugin's own routes and pages.

use std::net::SocketAddr;
use std::time::Duration;

use axum::Json;
use axum::body::Bytes;
use axum::extract::{ConnectInfo, Path, RawQuery, State};
use axum::http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::auth::{self, AdminUser, ClientIp};
use crate::db::models;
use crate::error::{ApiError, ApiResult};
use crate::plugin::raster::{self, Format, Look};
use crate::state::St;

/// How long a plugin has to answer a request.
const ANSWER_TIMEOUT: Duration = Duration::from_secs(30);
/// What plugin responses are confined to, however they are opened: scripts may run,
/// but in an origin of their own, away from the panel's cookies and API.
const SANDBOX: &str = "sandbox allow-scripts allow-forms allow-popups";
/// The helper pages load to talk to their plugin through the admin page around them.
const SDK: &str = include_str!("../plugin/sdk.js");

type JsonResult = ApiResult<Json<Value>>;

fn bad(e: impl std::fmt::Display) -> ApiError {
    ApiError::bad_request(e.to_string())
}

pub async fn list(State(st): State<St>, _u: AdminUser) -> JsonResult {
    Ok(Json(json!(st.plugins.list(&st).await?)))
}

pub async fn upload(State(st): State<St>, _u: AdminUser, ClientIp(ip): ClientIp, body: Bytes) -> JsonResult {
    let m = st.plugins.install(&st, &body, None).await.map_err(|e| bad(format!("{e:#}")))?;
    models::audit(&st.meta.pool, "plugin_installed", &format!("{} {}", m.id, m.version), &ip).await;
    Ok(Json(json!({"id": m.id, "version": m.version})))
}

#[derive(Deserialize, Default)]
pub struct MarketQuery {
    #[serde(default)]
    refresh: bool,
}

/// The plugin market's catalog, with what is installed of each plugin.
pub async fn market(
    State(st): State<St>,
    _u: AdminUser,
    axum::extract::Query(q): axum::extract::Query<MarketQuery>,
) -> JsonResult {
    Ok(Json(crate::plugin::market::listing(&st, q.refresh).await?))
}

/// Install a plugin from the market, or upgrade to the market's version. Like an
/// upload: a new plugin starts off, an upgrade that asks for more is turned off.
pub async fn market_install(
    State(st): State<St>,
    _u: AdminUser,
    ClientIp(ip): ClientIp,
    Path(id): Path<String>,
) -> JsonResult {
    let m = crate::plugin::market::install(&st, &id).await.map_err(|e| bad(format!("{e:#}")))?;
    models::audit(&st.meta.pool, "plugin_installed", &format!("{} {} (market)", m.id, m.version), &ip).await;
    Ok(Json(json!({"id": m.id, "version": m.version})))
}

#[derive(Deserialize, Default)]
pub struct EnableReq {
    /// `approval_hash` of the permissions shown to the admin.
    #[serde(default)]
    approve: String,
}

pub async fn enable(
    State(st): State<St>,
    _u: AdminUser,
    ClientIp(ip): ClientIp,
    Path(id): Path<String>,
    body: Option<Json<EnableReq>>,
) -> JsonResult {
    let approve = body.map(|b| b.0.approve).unwrap_or_default();
    match st.plugins.enable(&st, &id, &approve).await {
        Ok(()) => {
            models::audit(&st.meta.pool, "plugin_enabled", &id, &ip).await;
            Ok(Json(json!({"ok": true})))
        }
        Err(e) if e == "approval needed" => {
            Err(ApiError::new(StatusCode::CONFLICT, "review the plugin's permissions and approve them to enable it"))
        }
        Err(e) if e == "plugin not found" => Err(ApiError::not_found()),
        Err(e) => Err(bad(format!("the plugin did not start: {e}"))),
    }
}

pub async fn disable(
    State(st): State<St>,
    _u: AdminUser,
    ClientIp(ip): ClientIp,
    Path(id): Path<String>,
) -> JsonResult {
    st.plugins.disable(&st, &id).await.map_err(|e| bad(format!("{e:#}")))?;
    models::audit(&st.meta.pool, "plugin_disabled", &id, &ip).await;
    Ok(Json(json!({"ok": true})))
}

pub async fn reload(State(st): State<St>, _u: AdminUser, Path(id): Path<String>) -> JsonResult {
    st.plugins.reload(&st, &id).await.map_err(|e| bad(format!("the plugin did not start: {e}")))?;
    Ok(Json(json!({"ok": true})))
}

pub async fn delete(State(st): State<St>, _u: AdminUser, ClientIp(ip): ClientIp, Path(id): Path<String>) -> JsonResult {
    st.plugins.delete(&st, &id).await.map_err(|e| bad(format!("{e:#}")))?;
    models::audit(&st.meta.pool, "plugin_deleted", &id, &ip).await;
    Ok(Json(json!({"ok": true})))
}

pub async fn config_get(State(st): State<St>, _u: AdminUser, Path(id): Path<String>) -> JsonResult {
    let manifest = st.plugins.manifest(&id).map_err(|_| ApiError::not_found())?;
    Ok(Json(json!({"configuration": manifest.configuration, "values": st.plugins.config(&st, &id).await})))
}

pub async fn config_put(
    State(st): State<St>,
    _u: AdminUser,
    ClientIp(ip): ClientIp,
    Path(id): Path<String>,
    Json(values): Json<Value>,
) -> JsonResult {
    if !values.is_object() {
        return Err(bad("config must be an object"));
    }
    if values.to_string().len() > 256 << 10 {
        return Err(bad("the configuration is too large"));
    }
    if models::plugin_get(&st.meta.pool, &id).await?.is_none() {
        return Err(ApiError::not_found());
    }
    models::plugin_set_config(&st.meta.pool, &id, &values.to_string()).await?;
    models::audit(&st.meta.pool, "plugin_configured", &id, &ip).await;
    // A running plugin starts over with the new values.
    let restarted = st.plugins.reload(&st, &id).await;
    Ok(Json(json!({"ok": true, "error": restarted.err()})))
}

pub async fn logs(State(st): State<St>, _u: AdminUser, Path(id): Path<String>) -> Json<Value> {
    Json(json!({"lines": st.plugins.logs(&id)}))
}

pub async fn ui_token(State(st): State<St>, _u: AdminUser, Path(id): Path<String>) -> JsonResult {
    let token = st.plugins.ui_token(&id).ok_or_else(|| bad("the plugin is not running"))?;
    Ok(Json(json!({"token": token})))
}

fn confined(mut resp: Response) -> Response {
    let h = resp.headers_mut();
    h.insert(header::CONTENT_SECURITY_POLICY, HeaderValue::from_static(SANDBOX));
    h.insert(header::X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    h.remove(header::SET_COOKIE);
    resp
}

/// Everything under `/api/plugin/{id}/`: the files of the plugin's pages (for a page
/// token) and its own routes, which need an admin session unless the manifest opens them.
pub async fn dispatch(
    State(st): State<St>,
    Path((id, rest)): Path<(String, String)>,
    method: Method,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    body: Bytes,
) -> Response {
    let Some(manifest) = st.plugins.running_manifest(&id) else {
        return ApiError::not_found().into_response();
    };
    let ip = auth::client_ip(&headers, Some(peer));

    // Page files: `ui/~<token>/<file>`. Sandboxed frames send no cookies, hence the token.
    if let Some(rest) = rest.strip_prefix("ui/~") {
        let Some((token, file)) = rest.split_once('/') else { return ApiError::not_found().into_response() };
        if method != Method::GET && method != Method::HEAD {
            return StatusCode::METHOD_NOT_ALLOWED.into_response();
        }
        let data = if file == "_sdk.js" { Some(SDK.as_bytes().to_vec()) } else { st.plugins.ui_file(&id, token, file) };
        let Some(data) = data else { return ApiError::not_found().into_response() };
        let mime = mime_guess::from_path(file).first_or_octet_stream();
        let mut resp = (
            [
                (header::CONTENT_TYPE, mime.as_ref().to_string()),
                (header::CACHE_CONTROL, "private, no-store".to_string()),
                // An opaque origin loads its own scripts and styles as cross-origin.
                (header::ACCESS_CONTROL_ALLOW_ORIGIN, "*".to_string()),
            ],
            data,
        )
            .into_response();
        resp = confined(resp);
        return resp;
    }

    let path = format!("/{rest}");
    let admin = if manifest.is_public_route(&path) {
        if !st.plugins.public_gate.allow(&ip, std::time::Instant::now()) {
            return ApiError::new(StatusCode::TOO_MANY_REQUESTS, "slow down").into_response();
        }
        auth::is_admin(&st, &headers).await
    } else {
        if !manifest.allows("routes") {
            return ApiError::not_found().into_response();
        }
        if !auth::same_origin(&method, &headers) {
            return ApiError::forbidden("cross-origin request rejected").into_response();
        }
        if auth::session_user(&st, &headers, &ip).await.is_none() {
            return ApiError::unauthorized().into_response();
        }
        true
    };

    let Ok(text) = String::from_utf8(body.to_vec()) else {
        return bad("the request body must be text").into_response();
    };
    // The session stays with the panel: plugins never see cookies or credentials.
    let passed: serde_json::Map<String, Value> = headers
        .iter()
        .filter(|(k, _)| !matches!(k.as_str(), "cookie" | "authorization" | "proxy-authorization"))
        .filter_map(|(k, v)| Some((k.to_string(), json!(v.to_str().ok()?))))
        .collect();
    let query = query.unwrap_or_default();
    // What viewers of the very same picture share.
    let address = format!("{id}|{path}?{query}");
    let req = json!({
        "method": method.as_str(), "path": path, "query": query,
        "headers": passed, "body": text, "admin": admin, "ip": ip,
    });
    let Some(rx) = st.plugins.http(&id, req) else {
        return ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "the plugin is busy").into_response();
    };
    let answer = match tokio::time::timeout(ANSWER_TIMEOUT, rx).await {
        Ok(Ok(v)) => v,
        Ok(Err(_)) => return ApiError::new(StatusCode::BAD_GATEWAY, "the plugin stopped").into_response(),
        Err(_) => return ApiError::new(StatusCode::GATEWAY_TIMEOUT, "the plugin did not answer").into_response(),
    };
    if let Some(stream) = answer.get("stream").and_then(Value::as_u64) {
        return confined(live(st, id, address, stream, &answer).await);
    }
    if let Some(svg) = answer.get("image").and_then(Value::as_str) {
        return confined(picture(&st, &id, svg, &answer).await);
    }
    confined(plugin_response(&answer))
}

fn format_of(v: &Value) -> Format {
    match v.get("format").and_then(Value::as_str) {
        Some("jpeg" | "jpg") => Format::Jpeg,
        _ => Format::Png,
    }
}

/// Turn a plugin's SVG into a picture, off the async threads.
async fn draw(st: &St, plugin: &str, svg: String, look: Look) -> Result<Bytes, String> {
    let fonts = st.plugins.fonts(plugin);
    match tokio::task::spawn_blocking(move || raster::render(&svg, &fonts, look)).await {
        Ok(Ok(data)) => Ok(Bytes::from(data)),
        Ok(Err(e)) => Err(format!("{e:#}")),
        Err(_) => Err("drawing failed".into()),
    }
}

/// `{image: svg, format: "png" | "jpeg", scale?, background?, quality?}`: one picture.
async fn picture(st: &St, plugin: &str, svg: &str, v: &Value) -> Response {
    let look = Look::from_answer(v, format_of(v));
    match draw(st, plugin, svg.to_string(), look).await {
        Ok(data) => {
            let mime = if look.format == Format::Jpeg { "image/jpeg" } else { "image/png" };
            let status = v.get("status").and_then(Value::as_u64).and_then(|s| StatusCode::from_u16(s as u16).ok());
            let mut resp = (status.unwrap_or(StatusCode::OK), data).into_response();
            resp.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
            plugin_headers(resp.headers_mut(), v);
            resp.headers_mut().insert(header::CONTENT_TYPE, HeaderValue::from_static(mime));
            resp
        }
        Err(e) => ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, format!("the picture could not be drawn: {e}"))
            .into_response(),
    }
}

/// Pictures in a stream are this far apart at least, and at most.
const MIN_INTERVAL_MS: u64 = 1000;
const MAX_INTERVAL_MS: u64 = 60_000;
/// A stream ends after this long; whoever still watches can load it again.
const STREAM_LIFE: Duration = Duration::from_secs(3600);
/// How long a plugin has to draw one picture.
const FRAME_TIMEOUT: Duration = Duration::from_secs(10);
const BOUNDARY: &str = "vespera-frame";

/// One viewer's live stream. Dropped when the viewer goes away, which tells the plugin.
struct Live {
    st: St,
    plugin: String,
    stream: u64,
    address: String,
    interval: Duration,
    look: Look,
    started: std::time::Instant,
    /// The picture drawn before the response went out.
    first: Option<Bytes>,
    failures: u32,
}

impl Drop for Live {
    fn drop(&mut self) {
        self.st.plugins.end_stream(&self.plugin, self.stream);
    }
}

impl Live {
    /// The next picture: the one another viewer of the same address just got, or a new one.
    async fn next(&self) -> Result<Bytes, String> {
        if let Some(f) = self.st.plugins.shared_frame(&self.address, self.interval) {
            return Ok(f);
        }
        let rx = self.st.plugins.frame(&self.plugin, self.stream).ok_or("the plugin is not running or is busy")?;
        let v = match tokio::time::timeout(FRAME_TIMEOUT, rx).await {
            Ok(Ok(v)) => v,
            Ok(Err(_)) => return Err("the plugin stopped".into()),
            Err(_) => return Err("the plugin did not draw in time".into()),
        };
        let Some(svg) = v.get("svg").and_then(Value::as_str) else {
            return Err(v.get("error").and_then(Value::as_str).unwrap_or("no picture").to_string());
        };
        let frame = draw(&self.st, &self.plugin, svg.to_string(), self.look).await?;
        self.st.plugins.keep_frame(self.address.clone(), frame.clone());
        Ok(frame)
    }
}

/// One part of a multipart stream.
fn part(jpeg: &[u8]) -> Bytes {
    let mut out = Vec::with_capacity(jpeg.len() + 96);
    out.extend_from_slice(
        format!("--{BOUNDARY}\r\nContent-Type: image/jpeg\r\nContent-Length: {}\r\n\r\n", jpeg.len()).as_bytes(),
    );
    out.extend_from_slice(jpeg);
    out.extend_from_slice(b"\r\n");
    Bytes::from(out)
}

/// `{stream, interval?, scale?, background?, quality?}`: an MJPEG stream, a new JPEG
/// every `interval` milliseconds for as long as someone watches (up to an hour).
async fn live(st: St, plugin: String, address: String, stream: u64, v: &Value) -> Response {
    if !st.plugins.open_stream(&plugin) {
        st.plugins.close_stream(&plugin, stream);
        return ApiError::new(StatusCode::SERVICE_UNAVAILABLE, "too many live streams; try again later")
            .into_response();
    }
    let interval = v.get("interval").and_then(Value::as_u64).unwrap_or(2000).clamp(MIN_INTERVAL_MS, MAX_INTERVAL_MS);
    let mut live = Live {
        st,
        plugin,
        stream,
        address,
        interval: Duration::from_millis(interval),
        look: Look::from_answer(v, Format::Jpeg),
        started: std::time::Instant::now(),
        first: None,
        failures: 0,
    };
    // A stream that cannot draw its first picture is an error, not an empty stream.
    match live.next().await {
        Ok(f) => live.first = Some(f),
        Err(e) => {
            return ApiError::new(StatusCode::INTERNAL_SERVER_ERROR, format!("the picture could not be drawn: {e}"))
                .into_response();
        }
    }
    let body = futures_util::stream::unfold(live, |mut s| async move {
        if let Some(first) = s.first.take() {
            return Some((Ok::<_, std::convert::Infallible>(part(&first)), s));
        }
        tokio::time::sleep(s.interval).await;
        if s.started.elapsed() > STREAM_LIFE {
            return None;
        }
        match s.next().await {
            Ok(f) => {
                s.failures = 0;
                Some((Ok(part(&f)), s))
            }
            // A hiccup keeps the last picture up; three in a row end the stream.
            Err(_) if s.failures < 2 => {
                s.failures += 1;
                Some((Ok(Bytes::new()), s))
            }
            Err(_) => None,
        }
    });
    let mut resp = Response::new(axum::body::Body::from_stream(body));
    let h = resp.headers_mut();
    plugin_headers(h, v);
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_str(&format!("multipart/x-mixed-replace; boundary={BOUNDARY}")).expect("valid"),
    );
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache, no-store"));
    // Reverse proxies such as nginx would otherwise hold frames back.
    h.insert(HeaderName::from_static("x-accel-buffering"), HeaderValue::from_static("no"));
    resp
}

/// The headers a plugin asked for, but not the ones that frame the response.
fn plugin_headers(h: &mut HeaderMap, v: &Value) {
    if let Some(headers) = v.get("headers").and_then(Value::as_object) {
        for (k, val) in headers {
            let (Ok(name), Some(Ok(value))) =
                (HeaderName::from_bytes(k.as_bytes()), val.as_str().map(HeaderValue::from_str))
            else {
                continue;
            };
            if !matches!(name.as_str(), "content-length" | "transfer-encoding" | "connection" | "set-cookie") {
                h.insert(name, value);
            }
        }
    }
}

/// `{status, headers, body | json}` from a plugin as an HTTP response.
fn plugin_response(v: &Value) -> Response {
    let status = v.get("status").and_then(Value::as_u64).and_then(|s| StatusCode::from_u16(s as u16).ok());
    let (default_type, body) = match (v.get("json"), v.get("body")) {
        (Some(j), _) if !j.is_null() => ("application/json", j.to_string()),
        (_, Some(Value::String(s))) => ("text/plain; charset=utf-8", s.clone()),
        (_, Some(Value::Null)) | (_, None) => ("text/plain; charset=utf-8", String::new()),
        (_, Some(other)) => ("application/json", other.to_string()),
    };
    let mut resp = (status.unwrap_or(StatusCode::OK), body).into_response();
    let h = resp.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static(default_type));
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    plugin_headers(h, v);
    resp
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plugin_answers_become_responses() {
        let r = confined(plugin_response(&json!({"json": {"a": 1}, "headers": {"set-cookie": "x=1", "x-demo": "1"}})));
        assert_eq!(r.status(), StatusCode::OK);
        assert_eq!(r.headers()[header::CONTENT_TYPE], "application/json");
        assert_eq!(r.headers()["x-demo"], "1");
        assert!(r.headers().get(header::SET_COOKIE).is_none(), "plugins cannot set cookies");
        assert_eq!(r.headers()[header::CONTENT_SECURITY_POLICY], SANDBOX);

        let r = plugin_response(&json!({"status": 404, "body": "nope"}));
        assert_eq!(r.status(), StatusCode::NOT_FOUND);
        assert!(r.headers()[header::CONTENT_TYPE].to_str().unwrap().starts_with("text/plain"));
    }
}
