//! Notification channels: Telegram, generic webhook (JSON), SMTP e-mail and Bark (iOS push).

use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use lettre::message::header::ContentType;
use lettre::transport::smtp::authentication::Credentials;
use lettre::{AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::db::models::ChannelRow;

pub struct Notification<'a> {
    /// Event kind, e.g. `ssh_login`, `offline`.
    pub event: &'a str,
    pub title: &'a str,
    pub body: &'a str,
    /// Structured event data (sent to webhooks).
    pub data: &'a Value,
}

#[derive(Deserialize)]
struct TelegramCfg {
    bot_token: String,
    chat_id: String,
    #[serde(default)]
    api_base: String,
    #[serde(default)]
    thread_id: Option<i64>,
}

#[derive(Deserialize)]
struct WebhookCfg {
    url: String,
    #[serde(default)]
    headers: std::collections::HashMap<String, String>,
}

#[derive(Deserialize)]
struct SmtpCfg {
    host: String,
    #[serde(default)]
    port: Option<u16>,
    #[serde(default)]
    username: String,
    #[serde(default)]
    password: String,
    from: String,
    to: String,
    /// `starttls` (default), `tls` or `none`.
    #[serde(default)]
    security: String,
}

#[derive(Deserialize)]
struct BarkCfg {
    /// Bark server; empty means the public `https://api.day.app`.
    #[serde(default)]
    server: String,
    /// One or more device keys, comma separated.
    device_keys: String,
    #[serde(default)]
    group: String,
    #[serde(default)]
    sound: String,
    /// `active`, `timeSensitive`, `passive` or `critical`; empty lets Bark decide.
    #[serde(default)]
    level: String,
    #[serde(default)]
    icon: String,
    /// Opened when the notification is tapped.
    #[serde(default)]
    url: String,
}

pub const KINDS: &[&str] = &["telegram", "webhook", "smtp", "bark"];

pub async fn send(http: &reqwest::Client, ch: &ChannelRow, n: &Notification<'_>) -> Result<()> {
    let cfg: Value = serde_json::from_str(&ch.config).context("channel config is not JSON")?;
    match ch.kind.as_str() {
        "telegram" => telegram(http, serde_json::from_value(cfg)?, n).await,
        "webhook" => webhook(http, serde_json::from_value(cfg)?, n).await,
        "smtp" => smtp(serde_json::from_value(cfg)?, n).await,
        "bark" => bark(http, serde_json::from_value(cfg)?, n).await,
        other => bail!("unknown channel kind {other}"),
    }
}

async fn telegram(http: &reqwest::Client, c: TelegramCfg, n: &Notification<'_>) -> Result<()> {
    let base = if c.api_base.trim().is_empty() { "https://api.telegram.org" } else { c.api_base.trim_end_matches('/') };
    let mut body = json!({
        "chat_id": c.chat_id,
        "text": format!("{}\n\n{}", n.title, n.body),
        "disable_web_page_preview": true,
    });
    if let Some(t) = c.thread_id {
        body["message_thread_id"] = json!(t);
    }
    let resp = http
        .post(format!("{base}/bot{}/sendMessage", c.bot_token.trim()))
        .json(&body)
        .timeout(Duration::from_secs(15))
        .send()
        .await?;
    if !resp.status().is_success() {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        bail!("telegram returned {status}: {}", text.chars().take(300).collect::<String>());
    }
    Ok(())
}

async fn webhook(http: &reqwest::Client, c: WebhookCfg, n: &Notification<'_>) -> Result<()> {
    let mut req = http
        .post(&c.url)
        .json(&json!({
            "event": n.event,
            "title": n.title,
            "message": n.body,
            "data": n.data,
            "ts": chrono::Utc::now().timestamp(),
        }))
        .timeout(Duration::from_secs(15));
    for (k, v) in &c.headers {
        req = req.header(k, v);
    }
    let resp = req.send().await?;
    if !resp.status().is_success() {
        bail!("webhook returned {}", resp.status());
    }
    Ok(())
}

async fn smtp(c: SmtpCfg, n: &Notification<'_>) -> Result<()> {
    let builder = match c.security.as_str() {
        "tls" => AsyncSmtpTransport::<Tokio1Executor>::relay(&c.host)?,
        "none" => AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(&c.host),
        _ => AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&c.host)?,
    };
    let mut builder = builder.timeout(Some(Duration::from_secs(20)));
    if let Some(p) = c.port {
        builder = builder.port(p);
    }
    if !c.username.is_empty() {
        builder = builder.credentials(Credentials::new(c.username.clone(), c.password.clone()));
    }
    let mailer = builder.build();
    for to in c.to.split(',').map(str::trim).filter(|s| !s.is_empty()) {
        let msg = Message::builder()
            .from(c.from.parse().map_err(|e| anyhow!("invalid from address: {e}"))?)
            .to(to.parse().map_err(|e| anyhow!("invalid to address {to}: {e}"))?)
            .subject(n.title)
            .header(ContentType::TEXT_PLAIN)
            .body(n.body.to_string())?;
        mailer.send(msg).await?;
    }
    Ok(())
}

fn bark_request(c: &BarkCfg, n: &Notification<'_>) -> Result<(String, Value)> {
    let keys: Vec<&str> = c.device_keys.split(',').map(str::trim).filter(|s| !s.is_empty()).collect();
    if keys.is_empty() {
        bail!("bark needs at least one device key");
    }
    let base = if c.server.trim().is_empty() { "https://api.day.app" } else { c.server.trim().trim_end_matches('/') };
    let mut body = json!({ "title": n.title, "body": n.body, "device_keys": keys });
    for (k, v) in [("group", &c.group), ("sound", &c.sound), ("level", &c.level), ("icon", &c.icon), ("url", &c.url)] {
        if !v.trim().is_empty() {
            body[k] = json!(v.trim());
        }
    }
    Ok((format!("{base}/push"), body))
}

async fn bark(http: &reqwest::Client, c: BarkCfg, n: &Notification<'_>) -> Result<()> {
    let (url, body) = bark_request(&c, n)?;
    let resp = http.post(url).json(&body).timeout(Duration::from_secs(15)).send().await?;
    let status = resp.status();
    let text = resp.text().await.unwrap_or_default();
    // Bark answers `{"code":200,...}`; batch pushes report per-device results in `data`.
    let code = serde_json::from_str::<Value>(&text).ok().and_then(|v| v.get("code").and_then(Value::as_i64));
    if !status.is_success() || code.is_some_and(|c| c != 200) {
        bail!("bark returned {status}: {}", text.chars().take(300).collect::<String>());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bark_body() {
        let cfg: BarkCfg =
            serde_json::from_value(json!({"device_keys": " a1, b2 ,", "group": "Vespera", "level": ""})).unwrap();
        let data = json!({});
        let n = Notification { event: "test", title: "T", body: "B", data: &data };
        let (url, body) = bark_request(&cfg, &n).unwrap();
        assert_eq!(url, "https://api.day.app/push");
        assert_eq!(body["device_keys"], json!(["a1", "b2"]));
        assert_eq!(body["group"], "Vespera");
        assert!(body.get("level").is_none());

        let cfg: BarkCfg =
            serde_json::from_value(json!({"server": "https://bark.example.com/", "device_keys": "x"})).unwrap();
        assert_eq!(bark_request(&cfg, &n).unwrap().0, "https://bark.example.com/push");
        let cfg: BarkCfg = serde_json::from_value(json!({"device_keys": " , "})).unwrap();
        assert!(bark_request(&cfg, &n).is_err());
    }
}
