//! Minimal forward-only migrator. `{PK}` expands to the backend's
//! auto-increment primary key type.

use anyhow::{Context, Result};
use sqlx::Executor;

use super::{Db, Kind};

const MIGRATIONS: &[&str] = &[
    // v1: initial schema
    r#"
CREATE TABLE users (
    id {PK},
    username TEXT NOT NULL UNIQUE,
    password_hash TEXT NOT NULL,
    totp_secret TEXT,
    created_at BIGINT NOT NULL
);
CREATE TABLE sessions (
    token_hash TEXT PRIMARY KEY,
    user_id BIGINT NOT NULL,
    ip TEXT NOT NULL DEFAULT '',
    user_agent TEXT NOT NULL DEFAULT '',
    created_at BIGINT NOT NULL,
    last_seen BIGINT NOT NULL,
    expires_at BIGINT NOT NULL
);
CREATE TABLE settings (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
CREATE TABLE nodes (
    id {PK},
    uuid TEXT NOT NULL UNIQUE,
    token TEXT NOT NULL UNIQUE,
    name TEXT NOT NULL,
    group_name TEXT NOT NULL DEFAULT '',
    tags TEXT NOT NULL DEFAULT '[]',
    weight BIGINT NOT NULL DEFAULT 0,
    hidden BIGINT NOT NULL DEFAULT 0,
    remark TEXT NOT NULL DEFAULT '',
    public_remark TEXT NOT NULL DEFAULT '',
    cpu_name TEXT NOT NULL DEFAULT '',
    cpu_cores BIGINT NOT NULL DEFAULT 0,
    arch TEXT NOT NULL DEFAULT '',
    os TEXT NOT NULL DEFAULT '',
    kernel TEXT NOT NULL DEFAULT '',
    virtualization TEXT NOT NULL DEFAULT '',
    mem_total BIGINT NOT NULL DEFAULT 0,
    swap_total BIGINT NOT NULL DEFAULT 0,
    disk_total BIGINT NOT NULL DEFAULT 0,
    ipv4 TEXT,
    ipv6 TEXT,
    agent_version TEXT NOT NULL DEFAULT '',
    boot_time BIGINT NOT NULL DEFAULT 0,
    price DOUBLE PRECISION NOT NULL DEFAULT 0,
    currency TEXT NOT NULL DEFAULT '$',
    billing_cycle BIGINT NOT NULL DEFAULT 30,
    expired_at BIGINT,
    auto_renew BIGINT NOT NULL DEFAULT 0,
    traffic_limit BIGINT NOT NULL DEFAULT 0,
    traffic_limit_type TEXT NOT NULL DEFAULT 'sum',
    traffic_reset_day BIGINT NOT NULL DEFAULT 1,
    traffic_rx_base BIGINT NOT NULL DEFAULT 0,
    traffic_tx_base BIGINT NOT NULL DEFAULT 0,
    traffic_boot BIGINT NOT NULL DEFAULT 0,
    last_seen BIGINT,
    created_at BIGINT NOT NULL
);
CREATE TABLE metrics (
    node_id BIGINT NOT NULL,
    res BIGINT NOT NULL,
    ts BIGINT NOT NULL,
    cpu DOUBLE PRECISION NOT NULL,
    cpu_max DOUBLE PRECISION NOT NULL,
    mem BIGINT NOT NULL,
    swap BIGINT NOT NULL,
    disk BIGINT NOT NULL,
    net_rx BIGINT NOT NULL,
    net_tx BIGINT NOT NULL,
    load1 DOUBLE PRECISION NOT NULL,
    tcp BIGINT NOT NULL,
    udp BIGINT NOT NULL,
    procs BIGINT NOT NULL,
    samples BIGINT NOT NULL,
    PRIMARY KEY (node_id, res, ts)
);
CREATE TABLE traffic_daily (
    node_id BIGINT NOT NULL,
    day BIGINT NOT NULL,
    rx BIGINT NOT NULL DEFAULT 0,
    tx BIGINT NOT NULL DEFAULT 0,
    PRIMARY KEY (node_id, day)
);
CREATE TABLE ping_tasks (
    id {PK},
    name TEXT NOT NULL,
    kind TEXT NOT NULL,
    target TEXT NOT NULL,
    interval_s BIGINT NOT NULL DEFAULT 60,
    all_nodes BIGINT NOT NULL DEFAULT 1,
    node_ids TEXT NOT NULL DEFAULT '[]',
    weight BIGINT NOT NULL DEFAULT 0,
    created_at BIGINT NOT NULL
);
CREATE TABLE ping_records (
    node_id BIGINT NOT NULL,
    task_id BIGINT NOT NULL,
    ts BIGINT NOT NULL,
    rtt_us BIGINT
);
CREATE INDEX idx_ping_records ON ping_records (node_id, ts);
CREATE TABLE ping_hourly (
    node_id BIGINT NOT NULL,
    task_id BIGINT NOT NULL,
    ts BIGINT NOT NULL,
    avg_us DOUBLE PRECISION,
    ok BIGINT NOT NULL,
    total BIGINT NOT NULL,
    PRIMARY KEY (node_id, task_id, ts)
);
CREATE TABLE ssh_events (
    id {PK},
    node_id BIGINT NOT NULL,
    seq BIGINT NOT NULL,
    ts BIGINT NOT NULL,
    username TEXT NOT NULL,
    ip TEXT NOT NULL,
    port BIGINT NOT NULL,
    method TEXT NOT NULL,
    key_fp TEXT,
    UNIQUE (node_id, seq)
);
CREATE INDEX idx_ssh_events_ts ON ssh_events (ts);
CREATE TABLE ssh_fail_stats (
    id {PK},
    node_id BIGINT NOT NULL,
    window_start BIGINT NOT NULL,
    window_secs BIGINT NOT NULL,
    count BIGINT NOT NULL,
    top_ips TEXT NOT NULL
);
CREATE INDEX idx_ssh_fail_ts ON ssh_fail_stats (window_start);
CREATE TABLE notify_channels (
    id {PK},
    name TEXT NOT NULL,
    kind TEXT NOT NULL,
    config TEXT NOT NULL,
    enabled BIGINT NOT NULL DEFAULT 1,
    created_at BIGINT NOT NULL
);
CREATE TABLE alert_rules (
    id {PK},
    name TEXT NOT NULL,
    kind TEXT NOT NULL,
    params TEXT NOT NULL DEFAULT '{}',
    all_nodes BIGINT NOT NULL DEFAULT 1,
    node_ids TEXT NOT NULL DEFAULT '[]',
    channel_ids TEXT NOT NULL DEFAULT '[]',
    cooldown_s BIGINT NOT NULL DEFAULT 0,
    enabled BIGINT NOT NULL DEFAULT 1,
    created_at BIGINT NOT NULL
);
CREATE TABLE audit_logs (
    id {PK},
    ts BIGINT NOT NULL,
    kind TEXT NOT NULL,
    message TEXT NOT NULL,
    ip TEXT NOT NULL DEFAULT ''
);
CREATE INDEX idx_audit_ts ON audit_logs (ts);
"#,
    // v2: default admin login notification for existing installs
    r#"
INSERT INTO alert_rules (name, kind, params, all_nodes, node_ids, channel_ids, cooldown_s, enabled, created_at)
SELECT '后台登录 / Admin login', 'admin_login', '{"on_success":true,"on_failure":true,"failure_threshold":3}', 1, '[]', '[]', 0, 1, 0
WHERE NOT EXISTS (SELECT 1 FROM alert_rules WHERE kind = 'admin_login')
"#,
];

pub async fn run(db: &Db) -> Result<()> {
    db.pool
        .execute("CREATE TABLE IF NOT EXISTS schema_version (version BIGINT NOT NULL)")
        .await
        .context("create schema_version")?;
    let current: i64 =
        sqlx::query_scalar::<_, i64>("SELECT CAST(COALESCE(MAX(version), 0) AS BIGINT) FROM schema_version")
            .fetch_one(&db.pool)
            .await?;
    let pk = match db.kind {
        Kind::Sqlite => "INTEGER PRIMARY KEY AUTOINCREMENT",
        Kind::Postgres => "BIGSERIAL PRIMARY KEY",
    };
    for (i, sql) in MIGRATIONS.iter().enumerate() {
        let version = i as i64 + 1;
        if version <= current {
            continue;
        }
        let mut tx = db.pool.begin().await?;
        for stmt in sql.replace("{PK}", pk).split(';').map(str::trim).filter(|s| !s.is_empty()) {
            sqlx::query(stmt).execute(&mut *tx).await.with_context(|| format!("migration {version}: {stmt}"))?;
        }
        sqlx::query("INSERT INTO schema_version (version) VALUES ($1)").bind(version).execute(&mut *tx).await?;
        tx.commit().await?;
        tracing::info!(version, "applied database migration");
    }
    Ok(())
}
