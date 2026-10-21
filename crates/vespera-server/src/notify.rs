//! Notification channels: Telegram, generic webhook (JSON) and SMTP e-mail.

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

pub const KINDS: &[&str] = &["telegram", "webhook", "smtp"];

pub async fn send(http: &reqwest::Client, ch: &ChannelRow, n: &Notification<'_>) -> Result<()> {
    let cfg: Value = serde_json::from_str(&ch.config).context("channel config is not JSON")?;
    match ch.kind.as_str() {
        "telegram" => telegram(http, serde_json::from_value(cfg)?, n).await,
        "webhook" => webhook(http, serde_json::from_value(cfg)?, n).await,
        "smtp" => smtp(serde_json::from_value(cfg)?, n).await,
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
