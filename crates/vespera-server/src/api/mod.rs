mod admin;
mod auth;
mod backup;
pub mod dashboard;
mod maintenance;
mod mutes;
mod perf;
mod ping_test;
mod plugins;
pub mod public;
mod report;
pub mod status;
mod ws;

use axum::Router;
use axum::extract::DefaultBodyLimit;
use axum::routing::{any, delete, get, post, put};
use tower_http::compression::CompressionLayer;
use tower_http::compression::predicate::{DefaultPredicate, NotForContentType, Predicate};

use crate::state::St;

pub fn valid_hex_color(c: &str) -> bool {
    c.len() == 7 && c.starts_with('#') && c[1..].chars().all(|ch| ch.is_ascii_hexdigit())
}

/// Relative luminance (0 black, 1 white) of a `#rrggbb` color.
pub fn luminance(c: &str) -> f64 {
    let ch = |i: usize| {
        let v = f64::from(u8::from_str_radix(c.get(i..i + 2).unwrap_or("00"), 16).unwrap_or(0)) / 255.0;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * ch(1) + 0.7152 * ch(3) + 0.0722 * ch(5)
}

/// An image URL that is safe inside CSS `url("...")`.
pub fn valid_css_url(u: &str) -> bool {
    (u.starts_with("https://") || u.starts_with("http://") || u.starts_with('/'))
        && u.len() <= 2048
        && !u.chars().any(|c| c.is_whitespace() || c.is_control() || "\"'()<>\\;{}".contains(c))
}

/// A CSS `font-family` list such as `"Inter", sans-serif`.
pub fn valid_font_family(f: &str) -> bool {
    f.len() <= 200 && f.chars().all(|c| c.is_alphanumeric() || " ,-_'\"".contains(c))
}

pub fn router(st: St) -> Router {
    let api = Router::new()
        .route("/api/health", get(|| async { "ok" }))
        .route("/api/public/info", get(public::info))
        .route("/api/public/visitor", get(public::visitor))
        .route("/api/public/nodes", get(public::nodes))
        .route("/api/public/nodes/{uuid}/metrics", get(public::metrics))
        .route("/api/public/nodes/{uuid}/ping", get(public::ping))
        .route("/api/public/nodes/{uuid}/ping-test", post(ping_test::node))
        .route("/api/public/ping-overview", get(public::ping_overview))
        .route("/api/public/theme", get(public::theme))
        .route("/api/status/{slug}", get(status::public))
        .route("/api/auth/login", post(auth::login))
        .route("/api/auth/logout", post(auth::logout))
        .route("/api/auth/me", get(auth::me))
        .route("/api/auth/password", post(auth::change_password))
        .route("/api/auth/2fa/setup", post(auth::totp_setup))
        .route("/api/auth/2fa/enable", post(auth::totp_enable))
        .route("/api/auth/2fa/disable", post(auth::totp_disable))
        .route("/api/auth/passkeys", get(auth::passkeys_list))
        .route("/api/auth/passkeys/{id}", delete(auth::passkey_delete))
        .route("/api/auth/passkey/register/options", post(auth::passkey_register_options))
        .route("/api/auth/passkey/register/verify", post(auth::passkey_register_verify))
        .route("/api/auth/passkey/login/options", post(auth::passkey_login_options))
        .route("/api/auth/passkey/login/verify", post(auth::passkey_login_verify))
        .route("/api/admin/nodes", get(admin::nodes_list).post(admin::node_create))
        .route("/api/admin/nodes/order", post(admin::nodes_order))
        .route("/api/admin/nodes/upgrade-all", post(admin::nodes_upgrade_all))
        .route("/api/admin/nodes/{id}/upgrade", post(admin::node_upgrade))
        .route("/api/admin/agent-release", get(admin::agent_release))
        .route("/api/admin/agent-release/check", post(admin::agent_release_check))
        .route("/api/admin/nodes/{id}", put(admin::node_update).delete(admin::node_delete))
        .route("/api/admin/nodes/{id}/token", post(admin::node_reset_token))
        .route("/api/admin/nodes/{id}/install", get(admin::node_install))
        .route("/api/admin/nodes/{id}/report", get(report::generate))
        .route("/api/admin/nodes/{id}/traffic", get(admin::node_traffic))
        .route("/api/admin/nodes/{id}/traffic/reset", post(admin::node_traffic_reset))
        .route("/api/admin/nodes/{id}/traffic/calibrate", post(admin::node_traffic_calibrate))
        .route("/api/admin/ping-tasks", get(admin::ping_list).post(admin::ping_create))
        .route("/api/admin/ping-tasks/test", post(ping_test::target))
        .route("/api/admin/ping-tasks/{id}", put(admin::ping_update).delete(admin::ping_delete))
        .route("/api/admin/status-pages", get(status::list).post(status::create))
        .route("/api/admin/status-pages/{id}", put(status::update).delete(status::delete))
        .route("/api/admin/maintenance", get(maintenance::list).post(maintenance::create))
        .route("/api/admin/maintenance/{id}", put(maintenance::update).delete(maintenance::delete))
        .route("/api/admin/plugins", get(plugins::list).post(plugins::upload).layer(DefaultBodyLimit::max(16 << 20)))
        .route("/api/admin/plugins/market", get(plugins::market))
        .route("/api/admin/plugins/market/{id}/install", post(plugins::market_install))
        .route("/api/admin/plugins/{id}", delete(plugins::delete))
        .route("/api/admin/plugins/{id}/enable", post(plugins::enable))
        .route("/api/admin/plugins/{id}/disable", post(plugins::disable))
        .route("/api/admin/plugins/{id}/reload", post(plugins::reload))
        .route("/api/admin/plugins/{id}/config", get(plugins::config_get).put(plugins::config_put))
        .route("/api/admin/plugins/{id}/logs", get(plugins::logs))
        .route("/api/admin/plugins/{id}/ui-token", post(plugins::ui_token))
        .route("/api/plugin/{id}/{*rest}", any(plugins::dispatch).layer(DefaultBodyLimit::max(1 << 20)))
        .route("/api/admin/perf/summary", get(perf::summary))
        .route("/api/admin/accent", put(admin::accent_put))
        .route("/api/admin/mutes/{node_id}", put(mutes::set).delete(mutes::delete))
        .route("/api/admin/channels", get(admin::channels_list).post(admin::channel_create))
        .route("/api/admin/channels/{id}", put(admin::channel_update).delete(admin::channel_delete))
        .route("/api/admin/channels/{id}/test", post(admin::channel_test))
        .route("/api/admin/rules", get(admin::rules_list).post(admin::rule_create))
        .route("/api/admin/rules/{id}", put(admin::rule_update).delete(admin::rule_delete))
        .route("/api/admin/ssh/events", get(admin::ssh_events))
        .route("/api/admin/ssh/fails", get(admin::ssh_fails))
        .route("/api/admin/settings", get(admin::settings_get).put(admin::settings_put))
        .route("/api/admin/sessions", get(admin::sessions_list).delete(admin::sessions_delete_others))
        .route("/api/admin/sessions/{id}", delete(admin::session_delete))
        .route("/api/admin/system", get(admin::system))
        .route("/api/admin/dashboard", get(dashboard::dashboard))
        .route("/api/admin/system/vacuum", post(admin::vacuum))
        .route("/api/admin/backup", get(backup::info))
        .route("/api/admin/backup/download", get(backup::download))
        .route(
            "/api/admin/backup/restore",
            post(backup::restore).layer(DefaultBodyLimit::max(crate::backup::MAX_UPLOAD as usize)),
        )
        .route("/api/admin/share", get(admin::share_get).post(admin::share_create).delete(admin::share_revoke))
        .route("/api/admin/storage", get(admin::storage_get))
        .route("/api/admin/storage/test", post(admin::storage_test))
        .route("/api/admin/storage/switch", post(admin::storage_switch))
        .route("/api/admin/storage/status", get(admin::storage_status))
        .route("/api/admin/storage/stats", get(admin::storage_stats))
        .route("/api/admin/storage/pg/create-database", post(admin::storage_create_pg))
        .route("/api/admin/setup", get(admin::setup_get).post(admin::setup_post))
        .route("/api/admin/audit", get(admin::audit))
        .route(
            "/api/admin/themes",
            get(admin::themes_list).post(admin::theme_upload).layer(DefaultBodyLimit::max(64 << 20)),
        )
        .route("/api/admin/themes/{short}", delete(admin::theme_delete))
        .route("/api/admin/themes/{short}/activate", post(admin::theme_activate))
        .route("/api/admin/themes/{short}/config", get(admin::theme_config_get).put(admin::theme_config_put))
        .route("/api/admin/themes/{short}/preview", get(admin::theme_preview))
        .route("/api/admin/branding/logo", post(admin::logo_upload).delete(admin::logo_delete))
        .route("/api/admin/geoip", get(admin::geoip_status))
        .route("/api/admin/geoip/update", post(admin::geoip_update))
        .route("/api/admin/geoip/test", post(admin::geoip_test))
        .route("/api/admin/geoip/cache", delete(admin::geoip_clear_cache))
        // Live picture streams go out as they come: compressing them would hold frames back.
        .layer(
            CompressionLayer::new()
                .compress_when(DefaultPredicate::new().and(NotForContentType::const_new("multipart/x-mixed-replace"))),
        );

    Router::new()
        .merge(api)
        .route(vespera_proto::AGENT_WS_PATH, get(crate::ingest::agent_ws))
        .route("/api/ws", get(ws::browser_ws))
        .fallback(crate::static_files::serve)
        .with_state(st)
}
