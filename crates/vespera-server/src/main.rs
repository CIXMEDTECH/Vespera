mod agent_release;
mod alert;
mod api;
mod auth;
mod backup;
mod config;
mod consts;
mod db;
mod error;
mod geoip;
mod hub;
mod ingest;
mod notify;
mod passkey;
mod ping_gate;
mod plugin;
mod rate;
mod share;
mod state;
mod static_files;
mod storage_job;
mod themes;
mod uptime;

use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use clap::Parser;
use parking_lot::{Mutex, RwLock};
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use crate::config::{Cli, Cmd, Config};
use crate::db::models::{self, RuleEdit};
use crate::db::writer::{WriteOp, Writer};
use crate::db::{Db, MonDb, storage};
use crate::hub::Hub;
use crate::state::{AppState, St};

#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();
    let filter = tracing_subscriber::EnvFilter::try_new(&cli.cfg.log).unwrap_or_else(|_| "info".into());
    tracing_subscriber::fmt().with_env_filter(filter).with_target(false).init();

    match cli.cmd.unwrap_or(Cmd::Serve) {
        Cmd::Serve => serve(cli.cfg).await,
        Cmd::Healthcheck => healthcheck(&cli.cfg).await,
        Cmd::ResetPassword { username, password } => reset_password(&cli.cfg, username, password).await,
        Cmd::Disable2fa { username } => disable_2fa(&cli.cfg, username).await,
        Cmd::AdminPath { set, reset } => admin_path(&cli.cfg, set, reset).await,
    }
}

async fn healthcheck(cfg: &Config) -> Result<()> {
    let addr = format!("127.0.0.1:{}", cfg.listen_port());
    let fut = async {
        let mut s = tokio::net::TcpStream::connect(&addr).await?;
        s.write_all(b"GET /api/health HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n").await?;
        let mut buf = vec![0u8; 64];
        let n = s.read(&mut buf).await?;
        anyhow::ensure!(buf[..n].starts_with(b"HTTP/1.1 200"), "unhealthy");
        Ok::<_, anyhow::Error>(())
    };
    match tokio::time::timeout(Duration::from_secs(5), fut).await {
        Ok(Ok(())) => Ok(()),
        _ => std::process::exit(1),
    }
}

async fn pick_user(db: &Db, username: Option<String>) -> Result<models::User> {
    match username {
        Some(u) => models::user_by_name(&db.pool, &u).await?.with_context(|| format!("no user named {u}")),
        None => models::user_first(&db.pool).await?.context("no admin user exists yet"),
    }
}

async fn reset_password(cfg: &Config, username: Option<String>, password: Option<String>) -> Result<()> {
    let db = storage::open_meta(cfg).await?;
    let user = pick_user(&db, username).await?;
    let password = password.unwrap_or_else(auth::random_password);
    models::user_set_password(&db.pool, user.id, &auth::hash_password(&password)?).await?;
    models::sessions_delete_user(&db.pool, user.id, None).await?;
    println!("Password for '{}' reset to: {password}", user.username);
    Ok(())
}

async fn disable_2fa(cfg: &Config, username: Option<String>) -> Result<()> {
    let db = storage::open_meta(cfg).await?;
    let user = pick_user(&db, username).await?;
    models::user_set_totp(&db.pool, user.id, None).await?;
    println!("Two-factor authentication disabled for '{}'", user.username);
    Ok(())
}

/// Show or change where the admin UI lives, for when the path was forgotten or mistyped.
async fn admin_path(cfg: &Config, set: Option<String>, reset: bool) -> Result<()> {
    let db = storage::open_meta(cfg).await?;
    let mut s = AppState::load_settings(&db).await?;
    let wanted = if reset { Some(state::DEFAULT_ADMIN_PATH.to_string()) } else { set };
    if let Some(p) = wanted {
        let p = p.trim().trim_matches('/').to_lowercase();
        anyhow::ensure!(
            api::status::valid_admin_path(&p),
            "the path must be 1-48 lowercase letters, digits, dashes or underscores and not one the panel uses"
        );
        let taken = models::status_pages_all(&db.pool).await?.iter().any(|page| page.slug == p);
        anyhow::ensure!(!taken, "a status page already uses /{p}");
        s.admin_path = p;
        AppState::store_settings(&db, &s).await?;
        println!("Restart the panel for the change to take effect.");
    }
    println!("Admin UI: /{}", s.admin_path);
    if let Some(env) = cfg.admin_path.as_deref().filter(|p| !p.is_empty()) {
        println!("VESPERA_ADMIN_PATH is set and wins over it: /{}", env.trim_matches('/'));
    }
    Ok(())
}

/// The admin path from the environment, when it is usable.
fn admin_path_override(cfg: &Config) -> Option<String> {
    let p = cfg.admin_path.as_deref()?.trim().trim_matches('/').to_lowercase();
    if p.is_empty() {
        return None;
    }
    if api::status::valid_admin_path(&p) {
        Some(p)
    } else {
        tracing::warn!("VESPERA_ADMIN_PATH={p:?} is not a usable path, ignoring it");
        None
    }
}

/// First start: create the admin account and a couple of sensible default alert rules.
async fn bootstrap(db: &Db, cfg: &Config) -> Result<()> {
    if models::user_count(&db.pool).await? > 0 {
        return Ok(());
    }
    let (password, generated) = match cfg.admin_password.as_deref().filter(|p| !p.is_empty()) {
        Some(p) => (p.to_string(), false),
        None => (auth::random_password(), true),
    };
    let username = cfg.admin_username.trim();
    models::user_insert(&db.pool, username, &auth::hash_password(&password)?).await?;
    if generated {
        let line = "=".repeat(60);
        tracing::warn!(
            "\n{line}\n  Vespera admin account created\n  username: {username}\n  password: {password}\n  Change it after logging in.\n{line}"
        );
    } else {
        tracing::info!(username, "admin account created from VESPERA_ADMIN_PASSWORD");
    }
    let defaults = [
        RuleEdit {
            name: "节点离线 / Node offline".into(),
            kind: "offline".into(),
            params: json!({"grace_s": 180, "notify_recover": true}),
            all_nodes: true,
            enabled: true,
            ..Default::default()
        },
        RuleEdit {
            name: "SSH 登录 / SSH login".into(),
            kind: "ssh_login".into(),
            params: json!({"trusted_cidrs": []}),
            all_nodes: true,
            enabled: true,
            ..Default::default()
        },
        RuleEdit {
            name: "SSH 暴力破解 / SSH brute force".into(),
            kind: "ssh_bruteforce".into(),
            params: json!({"threshold": 50, "window_s": 300}),
            all_nodes: true,
            cooldown_s: 3600,
            enabled: true,
            ..Default::default()
        },
    ];
    for r in &defaults {
        models::rule_insert(&db.pool, r).await?;
    }
    Ok(())
}

async fn serve(cfg: Config) -> Result<()> {
    tracing::info!("Vespera {} ({})", consts::VERSION, consts::GIT_SHA);
    backup::apply_pending(&cfg.data_dir).context("restore the staged backup")?;
    let stores = storage::open(&cfg).await?;
    let db = stores.meta;
    let mon = Arc::new(MonDb::new(stores.mon));
    tracing::info!("database ready");
    bootstrap(&db, &cfg).await?;
    plugin::migrate_traffic_reports(&db).await.context("move traffic reports into their plugin")?;
    share::load(&db.pool).await?;

    let hub = Arc::new(Hub::new(models::nodes_all(&db.pool).await?));
    match models::metrics_minutes_since(&mon.get().pool, db::now() - 86_400).await {
        Ok(rows) => hub.backfill_minutes(&rows),
        Err(e) => tracing::warn!("cannot load recent metrics for alerts: {e:#}"),
    }
    let writer = Writer::spawn(db.pool.clone(), mon.clone());
    let (alerts_tx, alerts_rx) = alert::channel();
    let settings = AppState::load_settings(&db).await?;
    hub.set_public_traffic(settings.show_traffic);
    let http = reqwest::Client::builder()
        .user_agent(format!("vespera/{}", consts::VERSION))
        .timeout(Duration::from_secs(20))
        .build()?;

    let st: St = Arc::new(AppState {
        hub: hub.clone(),
        writer: writer.clone(),
        settings: RwLock::new(Arc::new(settings)),
        ping_tasks: RwLock::new(Arc::new(models::ping_tasks_all(&db.pool).await?)),
        rules: RwLock::new(Arc::new(models::rules_all(&db.pool).await?)),
        channels: RwLock::new(Arc::new(models::channels_all(&db.pool).await?)),
        alerts: alerts_tx,
        http,
        limiter: Default::default(),
        pending_totp: Mutex::new(Default::default()),
        passkeys: Default::default(),
        probes: Mutex::new(Default::default()),
        probe_seq: Default::default(),
        ping_gate: Default::default(),
        maintenance: RwLock::new(Arc::new(models::maintenance_all(&db.pool).await?)),
        status_pages: RwLock::new(Arc::new(models::status_pages_all(&db.pool).await?)),
        mutes: Default::default(),
        badge_cache: Mutex::new(Default::default()),
        calendar_token: RwLock::new(
            models::settings_all(&db.pool).await?.remove("calendar_token").filter(|t| !t.is_empty()),
        ),
        visitor_gate: rate::IpLimiter::new(20, Duration::from_secs(60)),
        status_cache: Mutex::new(Default::default()),
        ping_overview_cache: Default::default(),
        dashboard_cache: Default::default(),
        uptime_since: uptime::tracked_since(&db.pool).await?,
        started_at: db::now(),
        release: Default::default(),
        geoip: geoip::GeoIp::new(&cfg.data_dir),
        themes: themes::Themes::new(&cfg.data_dir),
        plugins: plugin::Plugins::new(&cfg.data_dir),
        data_dir: cfg.data_dir.clone(),
        admin_path_override: admin_path_override(&cfg),
        meta: db.clone(),
        mon_db: mon.clone(),
        storage: RwLock::new(stores.storage),
        storage_locked: stores.locked,
        storage_job: Default::default(),
    });

    st.reload_mutes().await?;
    let theme = st.settings().active_theme.clone();
    if let Err(e) = st.themes.activate(&theme) {
        tracing::warn!(theme, "cannot load theme, using the built-in UI: {e:#}");
    }
    alert::spawn(st.clone(), alerts_rx);
    st.plugins.start_all(&st).await;
    agent_release::spawn(st.clone());
    geoip::spawn(st.clone());
    ingest::spawn_flusher(st.clone());
    {
        let st = st.clone();
        db::compact::spawn(db.clone(), mon.clone(), move || st.settings().retention.clone());
    }
    {
        let hub = hub.clone();
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(Duration::from_secs(1));
            loop {
                tick.tick().await;
                hub.tick();
            }
        });
    }

    let app = api::router(st.clone());
    let listener = tokio::net::TcpListener::bind(&cfg.listen).await.with_context(|| format!("bind {}", cfg.listen))?;
    tracing::info!("listening on http://{}, admin UI at /{}", cfg.listen, st.admin_path());
    let (stop_tx, mut stop_rx) = tokio::sync::watch::channel(false);
    let server = axum::serve(listener, app.into_make_service_with_connect_info::<SocketAddr>()).with_graceful_shutdown(
        async move {
            let _ = stop_rx.changed().await;
        },
    );
    let server = tokio::spawn(server.into_future());
    shutdown_signal().await;
    let _ = stop_tx.send(true);
    // Long-lived WebSockets never finish on their own; give requests a moment, then move on.
    let _ = tokio::time::timeout(Duration::from_secs(5), server).await;

    st.plugins.stop_all().await;
    // Persist what is still in memory before exiting.
    let (rows, deltas, bases) = hub.take_flush();
    writer.send(WriteOp::Metrics(rows));
    writer.send(WriteOp::Traffic(deltas));
    writer.send(WriteOp::Baselines(bases));
    writer.barrier().await;
    tracing::info!("bye");
    Ok(())
}

async fn shutdown_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        let mut term = signal(SignalKind::terminate()).expect("signal handler");
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = term.recv() => {}
        }
    }
    #[cfg(not(unix))]
    let _ = tokio::signal::ctrl_c().await;
    tracing::info!("shutting down");
}
