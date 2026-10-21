mod admin;
mod auth;
mod public;
mod ws;

use axum::Router;
use axum::routing::{delete, get, post, put};
use tower_http::compression::CompressionLayer;

use crate::state::St;

pub fn router(st: St) -> Router {
    let api = Router::new()
        .route("/api/health", get(|| async { "ok" }))
        .route("/api/public/info", get(public::info))
        .route("/api/public/nodes", get(public::nodes))
        .route("/api/public/nodes/{uuid}/metrics", get(public::metrics))
        .route("/api/public/nodes/{uuid}/ping", get(public::ping))
        .route("/api/auth/login", post(auth::login))
        .route("/api/auth/logout", post(auth::logout))
        .route("/api/auth/me", get(auth::me))
        .route("/api/auth/password", post(auth::change_password))
        .route("/api/auth/2fa/setup", post(auth::totp_setup))
        .route("/api/auth/2fa/enable", post(auth::totp_enable))
        .route("/api/auth/2fa/disable", post(auth::totp_disable))
        .route("/api/admin/nodes", get(admin::nodes_list).post(admin::node_create))
        .route("/api/admin/nodes/order", post(admin::nodes_order))
        .route("/api/admin/nodes/{id}", put(admin::node_update).delete(admin::node_delete))
        .route("/api/admin/nodes/{id}/token", post(admin::node_reset_token))
        .route("/api/admin/nodes/{id}/install", get(admin::node_install))
        .route("/api/admin/nodes/{id}/traffic", get(admin::node_traffic))
        .route("/api/admin/ping-tasks", get(admin::ping_list).post(admin::ping_create))
        .route("/api/admin/ping-tasks/{id}", put(admin::ping_update).delete(admin::ping_delete))
        .route("/api/admin/channels", get(admin::channels_list).post(admin::channel_create))
        .route("/api/admin/channels/{id}", put(admin::channel_update).delete(admin::channel_delete))
        .route("/api/admin/channels/{id}/test", post(admin::channel_test))
        .route("/api/admin/rules", get(admin::rules_list).post(admin::rule_create))
        .route("/api/admin/rules/{id}", put(admin::rule_update).delete(admin::rule_delete))
        .route("/api/admin/ssh/events", get(admin::ssh_events))
        .route("/api/admin/ssh/fails", get(admin::ssh_fails))
        .route("/api/admin/settings", get(admin::settings_get).put(admin::settings_put))
        .route("/api/admin/sessions", get(admin::sessions_list))
        .route("/api/admin/sessions/{id}", delete(admin::session_delete))
        .route("/api/admin/system", get(admin::system))
        .route("/api/admin/system/vacuum", post(admin::vacuum))
        .route("/api/admin/audit", get(admin::audit))
        .layer(CompressionLayer::new());

    Router::new()
        .merge(api)
        .route(vespera_proto::AGENT_WS_PATH, get(crate::ingest::agent_ws))
        .route("/api/ws", get(ws::browser_ws))
        .fallback(crate::static_files::serve)
        .with_state(st)
}
