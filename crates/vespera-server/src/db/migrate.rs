//! Minimal forward-only migrators for the metadata and monitoring stores.
//! `{PK}` expands to the backend's auto-increment primary key type.
//!
//! Before beta.3 both stores were one database whose v1 created every table;
//! monitoring tables are therefore created with `IF NOT EXISTS` so such a
//! database can keep serving as its own monitoring store.

use anyhow::{Context, Result};
use sqlx::Executor;

use super::{Db, Kind};

const META_MIGRATIONS: &[&str] = &[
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
    // v3: installs that already have an admin skip the first-run wizard
    r#"
INSERT INTO settings (key, value)
SELECT 'setup_done', '1'
WHERE EXISTS (SELECT 1 FROM users) AND NOT EXISTS (SELECT 1 FROM settings WHERE key = 'setup_done')
"#,
    // v4: traffic counted from the system's interface counters, reset only when
    // configured. Clearing traffic_boot makes the next report re-seed every node
    // from its since-boot counters. Also a cache for online GeoIP lookups.
    r#"
ALTER TABLE nodes ADD COLUMN traffic_reset TEXT NOT NULL DEFAULT 'none';
ALTER TABLE nodes ADD COLUMN traffic_reset_days BIGINT NOT NULL DEFAULT 30;
ALTER TABLE nodes ADD COLUMN traffic_persist BIGINT NOT NULL DEFAULT 0;
ALTER TABLE nodes ADD COLUMN traffic_acc_rx BIGINT NOT NULL DEFAULT 0;
ALTER TABLE nodes ADD COLUMN traffic_acc_tx BIGINT NOT NULL DEFAULT 0;
ALTER TABLE nodes ADD COLUMN traffic_base_rx BIGINT NOT NULL DEFAULT 0;
ALTER TABLE nodes ADD COLUMN traffic_base_tx BIGINT NOT NULL DEFAULT 0;
ALTER TABLE nodes ADD COLUMN traffic_period_at BIGINT NOT NULL DEFAULT 0;
UPDATE nodes SET traffic_boot = 0;
CREATE TABLE geoip_cache (
    ip TEXT PRIMARY KEY,
    info TEXT NOT NULL,
    ts BIGINT NOT NULL
)
"#,
    // v5: with "all nodes" on, node_ids now lists excluded nodes. Older releases
    // kept the last picked list there, which would now exclude those nodes.
    r#"
UPDATE alert_rules SET node_ids = '[]' WHERE all_nodes <> 0;
UPDATE ping_tasks SET node_ids = '[]' WHERE all_nodes <> 0
"#,
    // v6: passkeys, public status pages, maintenance windows and node outages
    r#"
ALTER TABLE users ADD COLUMN webauthn_handle TEXT;
CREATE TABLE webauthn_credentials (
    id TEXT PRIMARY KEY,
    user_id BIGINT NOT NULL,
    name TEXT NOT NULL,
    rp_id TEXT NOT NULL,
    static_state TEXT NOT NULL,
    dynamic_state TEXT NOT NULL,
    created_at BIGINT NOT NULL,
    last_used BIGINT
);
CREATE TABLE status_pages (
    id {PK},
    slug TEXT NOT NULL UNIQUE,
    title TEXT NOT NULL,
    description TEXT NOT NULL DEFAULT '',
    node_ids TEXT NOT NULL DEFAULT '[]',
    task_ids TEXT NOT NULL DEFAULT '[]',
    show_latency BIGINT NOT NULL DEFAULT 1,
    enabled BIGINT NOT NULL DEFAULT 1,
    created_at BIGINT NOT NULL
);
CREATE TABLE maintenance_windows (
    id {PK},
    name TEXT NOT NULL,
    all_nodes BIGINT NOT NULL DEFAULT 1,
    node_ids TEXT NOT NULL DEFAULT '[]',
    starts_at BIGINT NOT NULL,
    ends_at BIGINT NOT NULL,
    created_at BIGINT NOT NULL
);
CREATE TABLE node_outages (
    node_id BIGINT NOT NULL,
    started_at BIGINT NOT NULL,
    ended_at BIGINT,
    maintenance BIGINT NOT NULL DEFAULT 0,
    PRIMARY KEY (node_id, started_at)
)
"#,
    // v7: every notification on record, and nodes whose notifications are muted
    r#"
CREATE TABLE alert_events (
    id {PK},
    ts BIGINT NOT NULL,
    kind TEXT NOT NULL,
    rule_id BIGINT,
    node_id BIGINT,
    title TEXT NOT NULL,
    body TEXT NOT NULL,
    muted BIGINT NOT NULL DEFAULT 0,
    error TEXT NOT NULL DEFAULT ''
);
CREATE INDEX idx_alert_events_ts ON alert_events (ts);
CREATE INDEX idx_alert_events_node ON alert_events (node_id, ts);
CREATE TABLE node_mutes (
    node_id BIGINT PRIMARY KEY,
    until_ts BIGINT,
    kinds TEXT NOT NULL DEFAULT '[]',
    reason TEXT NOT NULL DEFAULT '',
    created_at BIGINT NOT NULL
)
"#,
    // v8: plugins and what they store
    r#"
CREATE TABLE plugins (
    id TEXT PRIMARY KEY,
    version TEXT NOT NULL DEFAULT '',
    enabled BIGINT NOT NULL DEFAULT 0,
    builtin BIGINT NOT NULL DEFAULT 0,
    approved_hash TEXT NOT NULL DEFAULT '',
    config TEXT NOT NULL DEFAULT '{}',
    last_error TEXT NOT NULL DEFAULT '',
    installed_at BIGINT NOT NULL,
    updated_at BIGINT NOT NULL
);
CREATE TABLE plugin_kv (
    plugin TEXT NOT NULL,
    key TEXT NOT NULL,
    value TEXT NOT NULL,
    updated_at BIGINT NOT NULL,
    PRIMARY KEY (plugin, key)
)
"#,
];

/// Schema version of a fully migrated metadata store.
pub fn meta_version() -> i64 {
    META_MIGRATIONS.len() as i64
}

const MON_MIGRATIONS: &[&str] = &[
    // v1: monitoring tables
    r#"
CREATE TABLE IF NOT EXISTS metrics (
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
CREATE TABLE IF NOT EXISTS traffic_daily (
    node_id BIGINT NOT NULL,
    day BIGINT NOT NULL,
    rx BIGINT NOT NULL DEFAULT 0,
    tx BIGINT NOT NULL DEFAULT 0,
    PRIMARY KEY (node_id, day)
);
CREATE TABLE IF NOT EXISTS ping_records (
    node_id BIGINT NOT NULL,
    task_id BIGINT NOT NULL,
    ts BIGINT NOT NULL,
    rtt_us BIGINT
);
CREATE INDEX IF NOT EXISTS idx_ping_records ON ping_records (node_id, ts);
CREATE TABLE IF NOT EXISTS ping_hourly (
    node_id BIGINT NOT NULL,
    task_id BIGINT NOT NULL,
    ts BIGINT NOT NULL,
    avg_us DOUBLE PRECISION,
    ok BIGINT NOT NULL,
    total BIGINT NOT NULL,
    PRIMARY KEY (node_id, task_id, ts)
);
CREATE TABLE IF NOT EXISTS ssh_events (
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
CREATE INDEX IF NOT EXISTS idx_ssh_events_ts ON ssh_events (ts);
CREATE TABLE IF NOT EXISTS ssh_fail_stats (
    id {PK},
    node_id BIGINT NOT NULL,
    window_start BIGINT NOT NULL,
    window_secs BIGINT NOT NULL,
    count BIGINT NOT NULL,
    top_ips TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_ssh_fail_ts ON ssh_fail_stats (window_start)
"#,
    // v2: random id telling stores apart, whatever URL they are reached by
    r#"
CREATE TABLE IF NOT EXISTS store_identity (id TEXT NOT NULL)
"#,
    // v3: 15-minute latency averages
    r#"
CREATE TABLE IF NOT EXISTS ping_15m (
    node_id BIGINT NOT NULL,
    task_id BIGINT NOT NULL,
    ts BIGINT NOT NULL,
    avg_us DOUBLE PRECISION,
    ok BIGINT NOT NULL,
    total BIGINT NOT NULL,
    PRIMARY KEY (node_id, task_id, ts)
)
"#,
    // v4: buckets kept by time (1m / 5m / 1h) and daily buckets kept per metric;
    // older hourly and daily rows become daily buckets
    r#"
CREATE TABLE IF NOT EXISTS metric_daily (
    node_id BIGINT NOT NULL,
    metric TEXT NOT NULL,
    ts BIGINT NOT NULL,
    avg_value DOUBLE PRECISION NOT NULL,
    max_value DOUBLE PRECISION NOT NULL,
    PRIMARY KEY (node_id, metric, ts)
);
CREATE TABLE IF NOT EXISTS ping_5m (
    node_id BIGINT NOT NULL,
    task_id BIGINT NOT NULL,
    ts BIGINT NOT NULL,
    avg_us DOUBLE PRECISION,
    ok BIGINT NOT NULL,
    total BIGINT NOT NULL,
    PRIMARY KEY (node_id, task_id, ts)
);
CREATE TABLE IF NOT EXISTS ping_daily (
    node_id BIGINT NOT NULL,
    task_id BIGINT NOT NULL,
    ts BIGINT NOT NULL,
    avg_us DOUBLE PRECISION,
    ok BIGINT NOT NULL,
    total BIGINT NOT NULL,
    PRIMARY KEY (node_id, task_id, ts)
);
INSERT INTO metric_daily (node_id, metric, ts, avg_value, max_value) SELECT node_id, 'cpu', (ts / 86400) * 86400 AS d, CAST(AVG(cpu) AS DOUBLE PRECISION), CAST(MAX(cpu_max) AS DOUBLE PRECISION) FROM metrics WHERE res = 3600 GROUP BY node_id, d;
INSERT INTO metric_daily (node_id, metric, ts, avg_value, max_value) SELECT node_id, 'mem', (ts / 86400) * 86400 AS d, CAST(AVG(mem) AS DOUBLE PRECISION), CAST(MAX(mem) AS DOUBLE PRECISION) FROM metrics WHERE res = 3600 GROUP BY node_id, d;
INSERT INTO metric_daily (node_id, metric, ts, avg_value, max_value) SELECT node_id, 'swap', (ts / 86400) * 86400 AS d, CAST(AVG(swap) AS DOUBLE PRECISION), CAST(MAX(swap) AS DOUBLE PRECISION) FROM metrics WHERE res = 3600 GROUP BY node_id, d;
INSERT INTO metric_daily (node_id, metric, ts, avg_value, max_value) SELECT node_id, 'disk', (ts / 86400) * 86400 AS d, CAST(AVG(disk) AS DOUBLE PRECISION), CAST(MAX(disk) AS DOUBLE PRECISION) FROM metrics WHERE res = 3600 GROUP BY node_id, d;
INSERT INTO metric_daily (node_id, metric, ts, avg_value, max_value) SELECT node_id, 'net_rx', (ts / 86400) * 86400 AS d, CAST(AVG(net_rx) AS DOUBLE PRECISION), CAST(MAX(net_rx) AS DOUBLE PRECISION) FROM metrics WHERE res = 3600 GROUP BY node_id, d;
INSERT INTO metric_daily (node_id, metric, ts, avg_value, max_value) SELECT node_id, 'net_tx', (ts / 86400) * 86400 AS d, CAST(AVG(net_tx) AS DOUBLE PRECISION), CAST(MAX(net_tx) AS DOUBLE PRECISION) FROM metrics WHERE res = 3600 GROUP BY node_id, d;
INSERT INTO metric_daily (node_id, metric, ts, avg_value, max_value) SELECT node_id, 'load1', (ts / 86400) * 86400 AS d, CAST(AVG(load1) AS DOUBLE PRECISION), CAST(MAX(load1) AS DOUBLE PRECISION) FROM metrics WHERE res = 3600 GROUP BY node_id, d;
INSERT INTO metric_daily (node_id, metric, ts, avg_value, max_value) SELECT node_id, 'tcp', (ts / 86400) * 86400 AS d, CAST(AVG(tcp) AS DOUBLE PRECISION), CAST(MAX(tcp) AS DOUBLE PRECISION) FROM metrics WHERE res = 3600 GROUP BY node_id, d;
INSERT INTO metric_daily (node_id, metric, ts, avg_value, max_value) SELECT node_id, 'udp', (ts / 86400) * 86400 AS d, CAST(AVG(udp) AS DOUBLE PRECISION), CAST(MAX(udp) AS DOUBLE PRECISION) FROM metrics WHERE res = 3600 GROUP BY node_id, d;
INSERT INTO metric_daily (node_id, metric, ts, avg_value, max_value) SELECT node_id, 'procs', (ts / 86400) * 86400 AS d, CAST(AVG(procs) AS DOUBLE PRECISION), CAST(MAX(procs) AS DOUBLE PRECISION) FROM metrics WHERE res = 3600 GROUP BY node_id, d;
INSERT INTO metric_daily (node_id, metric, ts, avg_value, max_value) SELECT node_id, 'cpu', ts, CAST(cpu AS DOUBLE PRECISION), CAST(cpu_max AS DOUBLE PRECISION) FROM metrics WHERE res = 86400 ON CONFLICT (node_id, metric, ts) DO NOTHING;
INSERT INTO metric_daily (node_id, metric, ts, avg_value, max_value) SELECT node_id, 'mem', ts, CAST(mem AS DOUBLE PRECISION), CAST(mem AS DOUBLE PRECISION) FROM metrics WHERE res = 86400 ON CONFLICT (node_id, metric, ts) DO NOTHING;
INSERT INTO metric_daily (node_id, metric, ts, avg_value, max_value) SELECT node_id, 'swap', ts, CAST(swap AS DOUBLE PRECISION), CAST(swap AS DOUBLE PRECISION) FROM metrics WHERE res = 86400 ON CONFLICT (node_id, metric, ts) DO NOTHING;
INSERT INTO metric_daily (node_id, metric, ts, avg_value, max_value) SELECT node_id, 'disk', ts, CAST(disk AS DOUBLE PRECISION), CAST(disk AS DOUBLE PRECISION) FROM metrics WHERE res = 86400 ON CONFLICT (node_id, metric, ts) DO NOTHING;
INSERT INTO metric_daily (node_id, metric, ts, avg_value, max_value) SELECT node_id, 'net_rx', ts, CAST(net_rx AS DOUBLE PRECISION), CAST(net_rx AS DOUBLE PRECISION) FROM metrics WHERE res = 86400 ON CONFLICT (node_id, metric, ts) DO NOTHING;
INSERT INTO metric_daily (node_id, metric, ts, avg_value, max_value) SELECT node_id, 'net_tx', ts, CAST(net_tx AS DOUBLE PRECISION), CAST(net_tx AS DOUBLE PRECISION) FROM metrics WHERE res = 86400 ON CONFLICT (node_id, metric, ts) DO NOTHING;
INSERT INTO metric_daily (node_id, metric, ts, avg_value, max_value) SELECT node_id, 'load1', ts, CAST(load1 AS DOUBLE PRECISION), CAST(load1 AS DOUBLE PRECISION) FROM metrics WHERE res = 86400 ON CONFLICT (node_id, metric, ts) DO NOTHING;
INSERT INTO metric_daily (node_id, metric, ts, avg_value, max_value) SELECT node_id, 'tcp', ts, CAST(tcp AS DOUBLE PRECISION), CAST(tcp AS DOUBLE PRECISION) FROM metrics WHERE res = 86400 ON CONFLICT (node_id, metric, ts) DO NOTHING;
INSERT INTO metric_daily (node_id, metric, ts, avg_value, max_value) SELECT node_id, 'udp', ts, CAST(udp AS DOUBLE PRECISION), CAST(udp AS DOUBLE PRECISION) FROM metrics WHERE res = 86400 ON CONFLICT (node_id, metric, ts) DO NOTHING;
INSERT INTO metric_daily (node_id, metric, ts, avg_value, max_value) SELECT node_id, 'procs', ts, CAST(procs AS DOUBLE PRECISION), CAST(procs AS DOUBLE PRECISION) FROM metrics WHERE res = 86400 ON CONFLICT (node_id, metric, ts) DO NOTHING;
INSERT INTO ping_daily (node_id, task_id, ts, avg_us, ok, total) SELECT node_id, task_id, (ts / 86400) * 86400 AS d, CAST(SUM(avg_us * ok) / NULLIF(SUM(ok), 0) AS DOUBLE PRECISION), CAST(SUM(ok) AS BIGINT), CAST(SUM(total) AS BIGINT) FROM ping_hourly GROUP BY node_id, task_id, d;
DELETE FROM metrics WHERE res NOT IN (60, 300, 3600);
DROP TABLE IF EXISTS ping_15m
"#,
];

pub async fn run_meta(db: &Db) -> Result<()> {
    run(db, "schema_version", META_MIGRATIONS).await
}

/// The metadata schema of an older release, for upgrade tests.
#[cfg(test)]
pub async fn run_meta_upto(db: &Db, version: usize) -> Result<()> {
    run(db, "schema_version", &META_MIGRATIONS[..version]).await
}

pub async fn run_mon(db: &Db) -> Result<()> {
    run(db, "mon_schema_version", MON_MIGRATIONS).await?;
    sqlx::query("INSERT INTO store_identity (id) SELECT $1 WHERE NOT EXISTS (SELECT 1 FROM store_identity)")
        .bind(uuid::Uuid::new_v4().to_string())
        .execute(&db.pool)
        .await?;
    Ok(())
}

/// The monitoring store's identity (see migration v2).
pub async fn store_id(db: &Db) -> Result<String> {
    Ok(sqlx::query_scalar("SELECT id FROM store_identity").fetch_one(&db.pool).await?)
}

async fn run(db: &Db, table: &str, migrations: &[&str]) -> Result<()> {
    db.pool
        .execute(format!("CREATE TABLE IF NOT EXISTS {table} (version BIGINT NOT NULL)").as_str())
        .await
        .with_context(|| format!("create {table}"))?;
    let current: i64 =
        sqlx::query_scalar::<_, i64>(&format!("SELECT CAST(COALESCE(MAX(version), 0) AS BIGINT) FROM {table}"))
            .fetch_one(&db.pool)
            .await?;
    let pk = match db.kind {
        Kind::Sqlite => "INTEGER PRIMARY KEY AUTOINCREMENT",
        Kind::Postgres => "BIGSERIAL PRIMARY KEY",
    };
    for (i, sql) in migrations.iter().enumerate() {
        let version = i as i64 + 1;
        if version <= current {
            continue;
        }
        let mut tx = db.pool.begin().await?;
        for stmt in sql.replace("{PK}", pk).split(';').map(str::trim).filter(|s| !s.is_empty()) {
            sqlx::query(stmt).execute(&mut *tx).await.with_context(|| format!("migration {version}: {stmt}"))?;
        }
        sqlx::query(&format!("INSERT INTO {table} (version) VALUES ($1)")).bind(version).execute(&mut *tx).await?;
        tx.commit().await?;
        tracing::info!(table, version, "applied database migration");
    }
    Ok(())
}
