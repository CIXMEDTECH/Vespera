//! Row types and queries.

use std::collections::HashMap;

use anyhow::Result;
use serde::{Deserialize, Serialize};
use sqlx::{AnyPool, FromRow};
use vespera_proto::{BasicInfo, SshEvent, SshFailSummary};

use super::now;

// ---------------------------------------------------------------------------
// nodes
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, FromRow)]
pub struct Node {
    pub id: i64,
    pub uuid: String,
    pub token: String,
    pub name: String,
    pub group_name: String,
    pub tags: String,
    pub weight: i64,
    pub hidden: i64,
    pub remark: String,
    pub public_remark: String,
    pub cpu_name: String,
    pub cpu_cores: i64,
    pub arch: String,
    pub os: String,
    pub kernel: String,
    pub virtualization: String,
    pub mem_total: i64,
    pub swap_total: i64,
    pub disk_total: i64,
    pub ipv4: Option<String>,
    pub ipv6: Option<String>,
    pub agent_version: String,
    pub boot_time: i64,
    pub price: f64,
    pub currency: String,
    pub billing_cycle: i64,
    pub expired_at: Option<i64>,
    pub auto_renew: i64,
    pub traffic_limit: i64,
    pub traffic_limit_type: String,
    pub traffic_reset_day: i64,
    pub traffic_rx_base: i64,
    pub traffic_tx_base: i64,
    pub traffic_boot: i64,
    pub last_seen: Option<i64>,
    pub created_at: i64,
    /// `none`, `monthly` (on `traffic_reset_day`) or `days` (every `traffic_reset_days`).
    pub traffic_reset: String,
    pub traffic_reset_days: i64,
    /// Keep counting across reboots instead of following the system counters.
    pub traffic_persist: i64,
    /// Everything counted so far; never decreases.
    pub traffic_acc_rx: i64,
    pub traffic_acc_tx: i64,
    /// `traffic_acc_*` at the start of the current period.
    pub traffic_base_rx: i64,
    pub traffic_base_tx: i64,
    pub traffic_period_at: i64,
}

impl Node {
    pub fn tags(&self) -> Vec<String> {
        serde_json::from_str(&self.tags).unwrap_or_default()
    }
}

/// Fields editable from the admin UI.
#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct NodeEdit {
    pub name: String,
    pub group_name: String,
    pub tags: Vec<String>,
    pub weight: i64,
    pub hidden: bool,
    pub remark: String,
    pub public_remark: String,
    pub price: f64,
    pub currency: String,
    pub billing_cycle: i64,
    pub expired_at: Option<i64>,
    pub auto_renew: bool,
    pub traffic_limit: i64,
    pub traffic_limit_type: String,
    pub traffic_reset: String,
    pub traffic_reset_day: i64,
    pub traffic_reset_days: i64,
    pub traffic_persist: bool,
}

impl NodeEdit {
    pub fn normalize(&mut self) {
        self.name = self.name.trim().to_string();
        self.group_name = self.group_name.trim().to_string();
        self.tags = self.tags.iter().map(|t| t.trim().to_string()).filter(|t| !t.is_empty()).collect();
        if self.currency.is_empty() {
            self.currency = "$".into();
        }
        if !["sum", "max", "min", "up", "down"].contains(&self.traffic_limit_type.as_str()) {
            self.traffic_limit_type = "sum".into();
        }
        if !["none", "monthly", "days"].contains(&self.traffic_reset.as_str()) {
            self.traffic_reset = "none".into();
        }
        self.traffic_reset_day = self.traffic_reset_day.clamp(1, 31);
        self.traffic_reset_days = if self.traffic_reset_days <= 0 { 30 } else { self.traffic_reset_days.min(3650) };
        self.traffic_limit = self.traffic_limit.max(0);
    }
}

pub async fn nodes_all(pool: &AnyPool) -> Result<Vec<Node>> {
    Ok(sqlx::query_as::<_, Node>("SELECT * FROM nodes ORDER BY weight, id").fetch_all(pool).await?)
}

pub async fn node_get(pool: &AnyPool, id: i64) -> Result<Option<Node>> {
    Ok(sqlx::query_as::<_, Node>("SELECT * FROM nodes WHERE id = $1").bind(id).fetch_optional(pool).await?)
}

pub async fn node_insert(pool: &AnyPool, e: &NodeEdit, uuid: &str, token: &str) -> Result<Node> {
    let id: i64 = sqlx::query_scalar(
        "INSERT INTO nodes (uuid, token, name, group_name, tags, weight, hidden, remark, public_remark, price, currency, \
         billing_cycle, expired_at, auto_renew, traffic_limit, traffic_limit_type, traffic_reset_day, created_at, \
         traffic_reset, traffic_reset_days, traffic_persist, traffic_period_at) \
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9,$10,$11,$12,$13,$14,$15,$16,$17,$18,$19,$20,$21,$22) RETURNING id",
    )
    .bind(uuid)
    .bind(token)
    .bind(&e.name)
    .bind(&e.group_name)
    .bind(serde_json::to_string(&e.tags)?)
    .bind(e.weight)
    .bind(e.hidden as i64)
    .bind(&e.remark)
    .bind(&e.public_remark)
    .bind(e.price)
    .bind(&e.currency)
    .bind(e.billing_cycle)
    .bind(e.expired_at)
    .bind(e.auto_renew as i64)
    .bind(e.traffic_limit)
    .bind(&e.traffic_limit_type)
    .bind(e.traffic_reset_day)
    .bind(now())
    .bind(&e.traffic_reset)
    .bind(e.traffic_reset_days)
    .bind(e.traffic_persist as i64)
    .bind(now())
    .fetch_one(pool)
    .await?;
    Ok(node_get(pool, id).await?.expect("inserted node"))
}

pub async fn node_update(pool: &AnyPool, id: i64, e: &NodeEdit) -> Result<bool> {
    let r = sqlx::query(
        "UPDATE nodes SET name=$1, group_name=$2, tags=$3, weight=$4, hidden=$5, remark=$6, public_remark=$7, price=$8, \
         currency=$9, billing_cycle=$10, expired_at=$11, auto_renew=$12, traffic_limit=$13, traffic_limit_type=$14, \
         traffic_reset_day=$15, traffic_reset=$16, traffic_reset_days=$17, traffic_persist=$18 WHERE id=$19",
    )
    .bind(&e.name)
    .bind(&e.group_name)
    .bind(serde_json::to_string(&e.tags)?)
    .bind(e.weight)
    .bind(e.hidden as i64)
    .bind(&e.remark)
    .bind(&e.public_remark)
    .bind(e.price)
    .bind(&e.currency)
    .bind(e.billing_cycle)
    .bind(e.expired_at)
    .bind(e.auto_renew as i64)
    .bind(e.traffic_limit)
    .bind(&e.traffic_limit_type)
    .bind(e.traffic_reset_day)
    .bind(&e.traffic_reset)
    .bind(e.traffic_reset_days)
    .bind(e.traffic_persist as i64)
    .bind(id)
    .execute(pool)
    .await?;
    Ok(r.rows_affected() > 0)
}

pub async fn node_set_expiry(pool: &AnyPool, id: i64, expired_at: Option<i64>) -> Result<()> {
    sqlx::query("UPDATE nodes SET expired_at=$1 WHERE id=$2").bind(expired_at).bind(id).execute(pool).await?;
    Ok(())
}

/// Delete a node from the metadata store and its history from the monitoring store.
pub async fn node_delete(meta: &AnyPool, mon: &AnyPool, id: i64) -> Result<bool> {
    let r = sqlx::query("DELETE FROM nodes WHERE id=$1").bind(id).execute(meta).await?;
    sqlx::query("DELETE FROM node_outages WHERE node_id=$1").bind(id).execute(meta).await?;
    let mut tx = mon.begin().await?;
    for table in [
        "metrics",
        "traffic_daily",
        "ping_records",
        "ping_5m",
        "ping_hourly",
        "ping_daily",
        "metric_daily",
        "ssh_events",
        "ssh_fail_stats",
    ] {
        sqlx::query(&format!("DELETE FROM {table} WHERE node_id=$1")).bind(id).execute(&mut *tx).await?;
    }
    tx.commit().await?;
    Ok(r.rows_affected() > 0)
}

pub async fn node_set_token(pool: &AnyPool, id: i64, token: &str) -> Result<()> {
    sqlx::query("UPDATE nodes SET token=$1 WHERE id=$2").bind(token).bind(id).execute(pool).await?;
    Ok(())
}

pub async fn node_set_weights(pool: &AnyPool, order: &[(i64, i64)]) -> Result<()> {
    let mut tx = pool.begin().await?;
    for (id, w) in order {
        sqlx::query("UPDATE nodes SET weight=$1 WHERE id=$2").bind(*w).bind(*id).execute(&mut *tx).await?;
    }
    tx.commit().await?;
    Ok(())
}

pub async fn node_update_info(pool: &AnyPool, id: i64, info: &BasicInfo, agent_version: &str) -> Result<()> {
    sqlx::query(
        "UPDATE nodes SET cpu_name=$1, cpu_cores=$2, arch=$3, os=$4, kernel=$5, virtualization=$6, mem_total=$7, \
         swap_total=$8, disk_total=$9, ipv4=$10, ipv6=$11, agent_version=$12, boot_time=$13 WHERE id=$14",
    )
    .bind(&info.cpu_name)
    .bind(info.cpu_cores as i64)
    .bind(&info.arch)
    .bind(&info.os)
    .bind(&info.kernel)
    .bind(&info.virtualization)
    .bind(info.mem_total as i64)
    .bind(info.swap_total as i64)
    .bind(info.disk_total as i64)
    .bind(&info.ipv4)
    .bind(&info.ipv6)
    .bind(agent_version)
    .bind(info.boot_time as i64)
    .bind(id)
    .execute(pool)
    .await?;
    Ok(())
}

// ---------------------------------------------------------------------------
// users & sessions
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, FromRow)]
pub struct User {
    pub id: i64,
    pub username: String,
    pub password_hash: String,
    pub totp_secret: Option<String>,
}

pub async fn user_count(pool: &AnyPool) -> Result<i64> {
    Ok(sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM users").fetch_one(pool).await?)
}

pub async fn user_by_name(pool: &AnyPool, username: &str) -> Result<Option<User>> {
    Ok(sqlx::query_as::<_, User>("SELECT * FROM users WHERE username=$1").bind(username).fetch_optional(pool).await?)
}

pub async fn user_get(pool: &AnyPool, id: i64) -> Result<Option<User>> {
    Ok(sqlx::query_as::<_, User>("SELECT * FROM users WHERE id=$1").bind(id).fetch_optional(pool).await?)
}

pub async fn user_first(pool: &AnyPool) -> Result<Option<User>> {
    Ok(sqlx::query_as::<_, User>("SELECT * FROM users ORDER BY id LIMIT 1").fetch_optional(pool).await?)
}

pub async fn user_insert(pool: &AnyPool, username: &str, password_hash: &str) -> Result<()> {
    sqlx::query("INSERT INTO users (username, password_hash, created_at) VALUES ($1,$2,$3)")
        .bind(username)
        .bind(password_hash)
        .bind(now())
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn user_set_password(pool: &AnyPool, id: i64, hash: &str) -> Result<()> {
    sqlx::query("UPDATE users SET password_hash=$1 WHERE id=$2").bind(hash).bind(id).execute(pool).await?;
    Ok(())
}

pub async fn user_set_totp(pool: &AnyPool, id: i64, secret: Option<&str>) -> Result<()> {
    sqlx::query("UPDATE users SET totp_secret=$1 WHERE id=$2").bind(secret).bind(id).execute(pool).await?;
    Ok(())
}

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct Session {
    pub token_hash: String,
    pub user_id: i64,
    pub ip: String,
    pub user_agent: String,
    pub created_at: i64,
    pub last_seen: i64,
    pub expires_at: i64,
}

pub async fn session_insert(pool: &AnyPool, s: &Session) -> Result<()> {
    sqlx::query(
        "INSERT INTO sessions (token_hash, user_id, ip, user_agent, created_at, last_seen, expires_at) \
         VALUES ($1,$2,$3,$4,$5,$6,$7)",
    )
    .bind(&s.token_hash)
    .bind(s.user_id)
    .bind(&s.ip)
    .bind(&s.user_agent)
    .bind(s.created_at)
    .bind(s.last_seen)
    .bind(s.expires_at)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn session_get(pool: &AnyPool, token_hash: &str) -> Result<Option<Session>> {
    Ok(sqlx::query_as::<_, Session>("SELECT * FROM sessions WHERE token_hash=$1 AND expires_at > $2")
        .bind(token_hash)
        .bind(now())
        .fetch_optional(pool)
        .await?)
}

/// The user behind a live session: (user id, username, session last seen).
pub async fn session_user(pool: &AnyPool, token_hash: &str) -> Result<Option<(i64, String, i64)>> {
    Ok(sqlx::query_as(
        "SELECT u.id, u.username, s.last_seen FROM sessions s JOIN users u ON u.id = s.user_id \
         WHERE s.token_hash=$1 AND s.expires_at > $2",
    )
    .bind(token_hash)
    .bind(now())
    .fetch_optional(pool)
    .await?)
}

pub async fn session_touch(pool: &AnyPool, token_hash: &str, ip: &str, expires_at: i64) -> Result<()> {
    sqlx::query("UPDATE sessions SET last_seen=$1, ip=$2, expires_at=$3 WHERE token_hash=$4")
        .bind(now())
        .bind(ip)
        .bind(expires_at)
        .bind(token_hash)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn session_delete(pool: &AnyPool, token_hash: &str) -> Result<()> {
    sqlx::query("DELETE FROM sessions WHERE token_hash=$1").bind(token_hash).execute(pool).await?;
    Ok(())
}

pub async fn sessions_delete_user(pool: &AnyPool, user_id: i64, except: Option<&str>) -> Result<()> {
    sqlx::query("DELETE FROM sessions WHERE user_id=$1 AND token_hash <> $2")
        .bind(user_id)
        .bind(except.unwrap_or(""))
        .execute(pool)
        .await?;
    Ok(())
}

/// Drops expired sessions, then the least recently used past `max` (0: no limit). `keep` always stays.
pub async fn sessions_trim(pool: &AnyPool, user_id: i64, keep: &str, max: i64) -> Result<()> {
    sqlx::query("DELETE FROM sessions WHERE user_id=$1 AND token_hash <> $2 AND expires_at <= $3")
        .bind(user_id)
        .bind(keep)
        .bind(now())
        .execute(pool)
        .await?;
    if max > 0 {
        sqlx::query(
            "DELETE FROM sessions WHERE user_id=$1 AND token_hash <> $2 AND token_hash NOT IN \
             (SELECT token_hash FROM sessions WHERE user_id=$1 AND token_hash <> $2 \
             ORDER BY last_seen DESC, created_at DESC LIMIT $3)",
        )
        .bind(user_id)
        .bind(keep)
        .bind(max - 1)
        .execute(pool)
        .await?;
    }
    Ok(())
}

/// Applies a shorter session lifetime to the sessions already open.
pub async fn sessions_cap_ttl(pool: &AnyPool, ttl_secs: i64) -> Result<()> {
    sqlx::query("UPDATE sessions SET expires_at = last_seen + $1 WHERE expires_at > last_seen + $1")
        .bind(ttl_secs)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn sessions_list(pool: &AnyPool, user_id: i64) -> Result<Vec<Session>> {
    Ok(sqlx::query_as::<_, Session>(
        "SELECT * FROM sessions WHERE user_id=$1 AND expires_at > $2 ORDER BY last_seen DESC",
    )
    .bind(user_id)
    .bind(now())
    .fetch_all(pool)
    .await?)
}

// ---------------------------------------------------------------------------
// settings
// ---------------------------------------------------------------------------

pub async fn settings_all(pool: &AnyPool) -> Result<HashMap<String, String>> {
    let rows: Vec<(String, String)> = sqlx::query_as("SELECT key, value FROM settings").fetch_all(pool).await?;
    Ok(rows.into_iter().collect())
}

pub async fn setting_set(pool: &AnyPool, key: &str, value: &str) -> Result<()> {
    sqlx::query(
        "INSERT INTO settings (key, value) VALUES ($1,$2) ON CONFLICT (key) DO UPDATE SET value = excluded.value",
    )
    .bind(key)
    .bind(value)
    .execute(pool)
    .await?;
    Ok(())
}

// ---------------------------------------------------------------------------
// ping tasks
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, FromRow)]
pub struct PingTaskRow {
    pub id: i64,
    pub name: String,
    pub kind: String,
    pub target: String,
    pub interval_s: i64,
    pub all_nodes: i64,
    pub node_ids: String,
    pub weight: i64,
}

impl PingTaskRow {
    pub fn node_ids(&self) -> Vec<i64> {
        serde_json::from_str(&self.node_ids).unwrap_or_default()
    }
    pub fn applies_to(&self, node_id: i64) -> bool {
        node_selected(self.all_nodes != 0, &self.node_ids(), node_id)
    }
}

/// Node selection of rules and ping tasks: with `all_nodes` every node (new ones
/// included) except those listed, otherwise only the listed ones.
pub fn node_selected(all_nodes: bool, node_ids: &[i64], node_id: i64) -> bool {
    node_ids.contains(&node_id) != all_nodes
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct PingTaskEdit {
    pub name: String,
    pub kind: String,
    pub target: String,
    pub interval_s: i64,
    pub all_nodes: bool,
    pub node_ids: Vec<i64>,
    pub weight: i64,
}

pub async fn ping_tasks_all(pool: &AnyPool) -> Result<Vec<PingTaskRow>> {
    Ok(sqlx::query_as::<_, PingTaskRow>("SELECT * FROM ping_tasks ORDER BY weight, id").fetch_all(pool).await?)
}

pub async fn ping_task_insert(pool: &AnyPool, e: &PingTaskEdit) -> Result<i64> {
    Ok(sqlx::query_scalar(
        "INSERT INTO ping_tasks (name, kind, target, interval_s, all_nodes, node_ids, weight, created_at) \
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8) RETURNING id",
    )
    .bind(&e.name)
    .bind(&e.kind)
    .bind(&e.target)
    .bind(e.interval_s)
    .bind(e.all_nodes as i64)
    .bind(serde_json::to_string(&e.node_ids)?)
    .bind(e.weight)
    .bind(now())
    .fetch_one(pool)
    .await?)
}

pub async fn ping_task_update(pool: &AnyPool, id: i64, e: &PingTaskEdit) -> Result<bool> {
    let r = sqlx::query(
        "UPDATE ping_tasks SET name=$1, kind=$2, target=$3, interval_s=$4, all_nodes=$5, node_ids=$6, weight=$7 WHERE id=$8",
    )
    .bind(&e.name)
    .bind(&e.kind)
    .bind(&e.target)
    .bind(e.interval_s)
    .bind(e.all_nodes as i64)
    .bind(serde_json::to_string(&e.node_ids)?)
    .bind(e.weight)
    .bind(id)
    .execute(pool)
    .await?;
    Ok(r.rows_affected() > 0)
}

pub async fn ping_task_delete(meta: &AnyPool, mon: &AnyPool, id: i64) -> Result<bool> {
    let r = sqlx::query("DELETE FROM ping_tasks WHERE id=$1").bind(id).execute(meta).await?;
    let mut tx = mon.begin().await?;
    for table in ["ping_records", "ping_5m", "ping_hourly", "ping_daily"] {
        sqlx::query(&format!("DELETE FROM {table} WHERE task_id=$1")).bind(id).execute(&mut *tx).await?;
    }
    tx.commit().await?;
    Ok(r.rows_affected() > 0)
}

// ---------------------------------------------------------------------------
// status pages
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, FromRow)]
pub struct StatusPageRow {
    pub id: i64,
    pub slug: String,
    pub title: String,
    pub description: String,
    pub node_ids: String,
    pub task_ids: String,
    pub show_latency: i64,
    pub enabled: i64,
}

impl StatusPageRow {
    pub fn node_ids(&self) -> Vec<i64> {
        serde_json::from_str(&self.node_ids).unwrap_or_default()
    }
    pub fn task_ids(&self) -> Vec<i64> {
        serde_json::from_str(&self.task_ids).unwrap_or_default()
    }
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct StatusPageEdit {
    pub slug: String,
    pub title: String,
    pub description: String,
    pub node_ids: Vec<i64>,
    pub task_ids: Vec<i64>,
    pub show_latency: bool,
    pub enabled: bool,
}

pub async fn status_pages_all(pool: &AnyPool) -> Result<Vec<StatusPageRow>> {
    Ok(sqlx::query_as::<_, StatusPageRow>("SELECT * FROM status_pages ORDER BY id").fetch_all(pool).await?)
}

pub async fn status_page_insert(pool: &AnyPool, e: &StatusPageEdit) -> Result<i64> {
    Ok(sqlx::query_scalar(
        "INSERT INTO status_pages (slug, title, description, node_ids, task_ids, show_latency, enabled, created_at) \
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8) RETURNING id",
    )
    .bind(&e.slug)
    .bind(&e.title)
    .bind(&e.description)
    .bind(serde_json::to_string(&e.node_ids)?)
    .bind(serde_json::to_string(&e.task_ids)?)
    .bind(e.show_latency as i64)
    .bind(e.enabled as i64)
    .bind(now())
    .fetch_one(pool)
    .await?)
}

pub async fn status_page_update(pool: &AnyPool, id: i64, e: &StatusPageEdit) -> Result<bool> {
    let r = sqlx::query(
        "UPDATE status_pages SET slug=$1, title=$2, description=$3, node_ids=$4, task_ids=$5, show_latency=$6, \
         enabled=$7 WHERE id=$8",
    )
    .bind(&e.slug)
    .bind(&e.title)
    .bind(&e.description)
    .bind(serde_json::to_string(&e.node_ids)?)
    .bind(serde_json::to_string(&e.task_ids)?)
    .bind(e.show_latency as i64)
    .bind(e.enabled as i64)
    .bind(id)
    .execute(pool)
    .await?;
    Ok(r.rows_affected() > 0)
}

pub async fn status_page_delete(pool: &AnyPool, id: i64) -> Result<bool> {
    Ok(sqlx::query("DELETE FROM status_pages WHERE id=$1").bind(id).execute(pool).await?.rows_affected() > 0)
}

// ---------------------------------------------------------------------------
// maintenance windows
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, FromRow)]
pub struct MaintenanceRow {
    pub id: i64,
    pub name: String,
    pub all_nodes: i64,
    pub node_ids: String,
    pub starts_at: i64,
    pub ends_at: i64,
}

impl MaintenanceRow {
    pub fn node_ids(&self) -> Vec<i64> {
        serde_json::from_str(&self.node_ids).unwrap_or_default()
    }
    /// Whether `node_id` is under maintenance at `t`.
    pub fn covers(&self, node_id: i64, t: i64) -> bool {
        self.starts_at <= t && t < self.ends_at && node_selected(self.all_nodes != 0, &self.node_ids(), node_id)
    }
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct MaintenanceEdit {
    pub name: String,
    pub all_nodes: bool,
    pub node_ids: Vec<i64>,
    pub starts_at: i64,
    pub ends_at: i64,
}

pub async fn maintenance_all(pool: &AnyPool) -> Result<Vec<MaintenanceRow>> {
    Ok(sqlx::query_as::<_, MaintenanceRow>("SELECT * FROM maintenance_windows ORDER BY starts_at DESC, id DESC")
        .fetch_all(pool)
        .await?)
}

pub async fn maintenance_insert(pool: &AnyPool, e: &MaintenanceEdit) -> Result<i64> {
    Ok(sqlx::query_scalar(
        "INSERT INTO maintenance_windows (name, all_nodes, node_ids, starts_at, ends_at, created_at) \
         VALUES ($1,$2,$3,$4,$5,$6) RETURNING id",
    )
    .bind(&e.name)
    .bind(e.all_nodes as i64)
    .bind(serde_json::to_string(&e.node_ids)?)
    .bind(e.starts_at)
    .bind(e.ends_at)
    .bind(now())
    .fetch_one(pool)
    .await?)
}

pub async fn maintenance_update(pool: &AnyPool, id: i64, e: &MaintenanceEdit) -> Result<bool> {
    let r = sqlx::query(
        "UPDATE maintenance_windows SET name=$1, all_nodes=$2, node_ids=$3, starts_at=$4, ends_at=$5 WHERE id=$6",
    )
    .bind(&e.name)
    .bind(e.all_nodes as i64)
    .bind(serde_json::to_string(&e.node_ids)?)
    .bind(e.starts_at)
    .bind(e.ends_at)
    .bind(id)
    .execute(pool)
    .await?;
    Ok(r.rows_affected() > 0)
}

pub async fn maintenance_delete(pool: &AnyPool, id: i64) -> Result<bool> {
    Ok(sqlx::query("DELETE FROM maintenance_windows WHERE id=$1").bind(id).execute(pool).await?.rows_affected() > 0)
}

// ---------------------------------------------------------------------------
// node outages
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, FromRow)]
pub struct OutageRow {
    pub node_id: i64,
    pub started_at: i64,
    pub ended_at: Option<i64>,
    pub maintenance: i64,
}

pub async fn outage_open(pool: &AnyPool, node_id: i64, started_at: i64, maintenance: bool) -> Result<()> {
    sqlx::query(
        "INSERT INTO node_outages (node_id, started_at, maintenance) VALUES ($1,$2,$3) \
         ON CONFLICT (node_id, started_at) DO NOTHING",
    )
    .bind(node_id)
    .bind(started_at)
    .bind(maintenance as i64)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn outage_close(pool: &AnyPool, node_id: i64, ended_at: i64) -> Result<()> {
    sqlx::query("UPDATE node_outages SET ended_at=$1 WHERE node_id=$2 AND ended_at IS NULL")
        .bind(ended_at)
        .bind(node_id)
        .execute(pool)
        .await?;
    Ok(())
}

/// Outages still running, as `(node, planned)`.
pub async fn outages_running(pool: &AnyPool) -> Result<Vec<(i64, bool)>> {
    let rows: Vec<(i64, i64)> =
        sqlx::query_as("SELECT node_id, maintenance FROM node_outages WHERE ended_at IS NULL").fetch_all(pool).await?;
    Ok(rows.into_iter().map(|(id, planned)| (id, planned != 0)).collect())
}

/// Every outage overlapping the time since `from`, newest first.
pub async fn outages_since(pool: &AnyPool, from: i64) -> Result<Vec<OutageRow>> {
    Ok(sqlx::query_as::<_, OutageRow>(
        "SELECT * FROM node_outages WHERE ended_at IS NULL OR ended_at >= $1 ORDER BY started_at DESC",
    )
    .bind(from)
    .fetch_all(pool)
    .await?)
}

// ---------------------------------------------------------------------------
// ssh
// ---------------------------------------------------------------------------

pub async fn ssh_max_seq(pool: &AnyPool, node_id: i64) -> Result<u64> {
    let v: i64 = sqlx::query_scalar("SELECT CAST(COALESCE(MAX(seq), 0) AS BIGINT) FROM ssh_events WHERE node_id=$1")
        .bind(node_id)
        .fetch_one(pool)
        .await?;
    Ok(v.max(0) as u64)
}

/// Store events, returning only the ones that were new.
pub async fn ssh_insert(pool: &AnyPool, node_id: i64, events: &[SshEvent]) -> Result<Vec<SshEvent>> {
    let mut fresh = Vec::new();
    let mut tx = pool.begin().await?;
    for e in events {
        let r = sqlx::query(
            "INSERT INTO ssh_events (node_id, seq, ts, username, ip, port, method, key_fp) VALUES ($1,$2,$3,$4,$5,$6,$7,$8) \
             ON CONFLICT (node_id, seq) DO NOTHING",
        )
        .bind(node_id)
        .bind(e.seq as i64)
        .bind(e.ts)
        .bind(&e.user)
        .bind(&e.ip)
        .bind(e.port as i64)
        .bind(&e.method)
        .bind(&e.key_fp)
        .execute(&mut *tx)
        .await?;
        if r.rows_affected() > 0 {
            fresh.push(e.clone());
        }
    }
    tx.commit().await?;
    Ok(fresh)
}

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct SshEventRow {
    pub id: i64,
    pub node_id: i64,
    pub seq: i64,
    pub ts: i64,
    pub username: String,
    pub ip: String,
    pub port: i64,
    pub method: String,
    pub key_fp: Option<String>,
}

pub async fn ssh_events_list(
    pool: &AnyPool,
    node_id: Option<i64>,
    before_id: Option<i64>,
    limit: i64,
) -> Result<Vec<SshEventRow>> {
    Ok(sqlx::query_as::<_, SshEventRow>(
        "SELECT * FROM ssh_events WHERE ($1 = 0 OR node_id = $1) AND ($2 = 0 OR id < $2) ORDER BY id DESC LIMIT $3",
    )
    .bind(node_id.unwrap_or(0))
    .bind(before_id.unwrap_or(0))
    .bind(limit)
    .fetch_all(pool)
    .await?)
}

pub async fn ssh_fail_insert(pool: &AnyPool, node_id: i64, s: &SshFailSummary) -> Result<()> {
    sqlx::query(
        "INSERT INTO ssh_fail_stats (node_id, window_start, window_secs, count, top_ips) VALUES ($1,$2,$3,$4,$5)",
    )
    .bind(node_id)
    .bind(s.window_start)
    .bind(s.window_secs as i64)
    .bind(s.count as i64)
    .bind(serde_json::to_string(&s.top_ips)?)
    .execute(pool)
    .await?;
    Ok(())
}

#[derive(Debug, Clone, FromRow)]
pub struct SshFailRow {
    pub node_id: i64,
    pub window_start: i64,
    pub count: i64,
    pub top_ips: String,
}

pub async fn ssh_fail_since(pool: &AnyPool, node_id: Option<i64>, since: i64) -> Result<Vec<SshFailRow>> {
    Ok(sqlx::query_as::<_, SshFailRow>(
        "SELECT node_id, window_start, count, top_ips FROM ssh_fail_stats WHERE ($1 = 0 OR node_id = $1) AND window_start >= $2 \
         ORDER BY window_start",
    )
    .bind(node_id.unwrap_or(0))
    .bind(since)
    .fetch_all(pool)
    .await?)
}

// ---------------------------------------------------------------------------
// notification channels & alert rules
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, FromRow)]
pub struct ChannelRow {
    pub id: i64,
    pub name: String,
    pub kind: String,
    pub config: String,
    pub enabled: i64,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct ChannelEdit {
    pub name: String,
    pub kind: String,
    pub config: serde_json::Value,
    pub enabled: bool,
}

pub async fn channels_all(pool: &AnyPool) -> Result<Vec<ChannelRow>> {
    Ok(sqlx::query_as::<_, ChannelRow>("SELECT * FROM notify_channels ORDER BY id").fetch_all(pool).await?)
}

pub async fn channel_insert(pool: &AnyPool, e: &ChannelEdit) -> Result<i64> {
    Ok(sqlx::query_scalar(
        "INSERT INTO notify_channels (name, kind, config, enabled, created_at) VALUES ($1,$2,$3,$4,$5) RETURNING id",
    )
    .bind(&e.name)
    .bind(&e.kind)
    .bind(e.config.to_string())
    .bind(e.enabled as i64)
    .bind(now())
    .fetch_one(pool)
    .await?)
}

pub async fn channel_update(pool: &AnyPool, id: i64, e: &ChannelEdit) -> Result<bool> {
    let r = sqlx::query("UPDATE notify_channels SET name=$1, kind=$2, config=$3, enabled=$4 WHERE id=$5")
        .bind(&e.name)
        .bind(&e.kind)
        .bind(e.config.to_string())
        .bind(e.enabled as i64)
        .bind(id)
        .execute(pool)
        .await?;
    Ok(r.rows_affected() > 0)
}

pub async fn channel_delete(pool: &AnyPool, id: i64) -> Result<bool> {
    Ok(sqlx::query("DELETE FROM notify_channels WHERE id=$1").bind(id).execute(pool).await?.rows_affected() > 0)
}

#[derive(Debug, Clone, Default, FromRow)]
pub struct RuleRow {
    pub id: i64,
    pub name: String,
    pub kind: String,
    pub params: String,
    pub all_nodes: i64,
    pub node_ids: String,
    pub channel_ids: String,
    pub cooldown_s: i64,
    pub enabled: i64,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
#[serde(default)]
pub struct RuleEdit {
    pub name: String,
    pub kind: String,
    pub params: serde_json::Value,
    pub all_nodes: bool,
    pub node_ids: Vec<i64>,
    pub channel_ids: Vec<i64>,
    pub cooldown_s: i64,
    pub enabled: bool,
}

pub async fn rules_all(pool: &AnyPool) -> Result<Vec<RuleRow>> {
    Ok(sqlx::query_as::<_, RuleRow>("SELECT * FROM alert_rules ORDER BY id").fetch_all(pool).await?)
}

pub async fn rule_insert(pool: &AnyPool, e: &RuleEdit) -> Result<i64> {
    Ok(sqlx::query_scalar(
        "INSERT INTO alert_rules (name, kind, params, all_nodes, node_ids, channel_ids, cooldown_s, enabled, created_at) \
         VALUES ($1,$2,$3,$4,$5,$6,$7,$8,$9) RETURNING id",
    )
    .bind(&e.name)
    .bind(&e.kind)
    .bind(e.params.to_string())
    .bind(e.all_nodes as i64)
    .bind(serde_json::to_string(&e.node_ids)?)
    .bind(serde_json::to_string(&e.channel_ids)?)
    .bind(e.cooldown_s)
    .bind(e.enabled as i64)
    .bind(now())
    .fetch_one(pool)
    .await?)
}

pub async fn rule_update(pool: &AnyPool, id: i64, e: &RuleEdit) -> Result<bool> {
    let r = sqlx::query(
        "UPDATE alert_rules SET name=$1, kind=$2, params=$3, all_nodes=$4, node_ids=$5, channel_ids=$6, cooldown_s=$7, \
         enabled=$8 WHERE id=$9",
    )
    .bind(&e.name)
    .bind(&e.kind)
    .bind(e.params.to_string())
    .bind(e.all_nodes as i64)
    .bind(serde_json::to_string(&e.node_ids)?)
    .bind(serde_json::to_string(&e.channel_ids)?)
    .bind(e.cooldown_s)
    .bind(e.enabled as i64)
    .bind(id)
    .execute(pool)
    .await?;
    Ok(r.rows_affected() > 0)
}

pub async fn rule_delete(pool: &AnyPool, id: i64) -> Result<bool> {
    Ok(sqlx::query("DELETE FROM alert_rules WHERE id=$1").bind(id).execute(pool).await?.rows_affected() > 0)
}

// ---------------------------------------------------------------------------
// audit log
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct AuditRow {
    pub id: i64,
    pub ts: i64,
    pub kind: String,
    pub message: String,
    pub ip: String,
}

pub async fn audit(pool: &AnyPool, kind: &str, message: &str, ip: &str) {
    let r = sqlx::query("INSERT INTO audit_logs (ts, kind, message, ip) VALUES ($1,$2,$3,$4)")
        .bind(now())
        .bind(kind)
        .bind(message)
        .bind(ip)
        .execute(pool)
        .await;
    if let Err(e) = r {
        tracing::warn!("audit log write failed: {e}");
    }
}

pub async fn audit_list(pool: &AnyPool, limit: i64) -> Result<Vec<AuditRow>> {
    Ok(sqlx::query_as::<_, AuditRow>("SELECT * FROM audit_logs ORDER BY id DESC LIMIT $1")
        .bind(limit)
        .fetch_all(pool)
        .await?)
}

// ---------------------------------------------------------------------------
// notification history and muted nodes
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, FromRow, Serialize)]
pub struct AlertEventRow {
    pub id: i64,
    pub ts: i64,
    pub kind: String,
    pub rule_id: Option<i64>,
    pub node_id: Option<i64>,
    pub title: String,
    pub body: String,
    pub muted: i64,
    pub error: String,
}

/// One notification, sent or muted.
pub struct AlertEventNew<'a> {
    pub kind: &'a str,
    pub rule_id: Option<i64>,
    pub node_id: Option<i64>,
    pub title: &'a str,
    pub body: &'a str,
    pub muted: bool,
    pub error: &'a str,
}

pub async fn alert_event_insert(pool: &AnyPool, e: &AlertEventNew<'_>) {
    let r = sqlx::query(
        "INSERT INTO alert_events (ts, kind, rule_id, node_id, title, body, muted, error) VALUES ($1,$2,$3,$4,$5,$6,$7,$8)",
    )
    .bind(now())
    .bind(e.kind)
    .bind(e.rule_id)
    .bind(e.node_id)
    .bind(e.title)
    .bind(e.body)
    .bind(e.muted as i64)
    .bind(e.error)
    .execute(pool)
    .await;
    if let Err(e) = r {
        tracing::warn!("notification history write failed: {e}");
    }
}

pub async fn alert_events_recent(pool: &AnyPool, node_id: Option<i64>, limit: i64) -> Result<Vec<AlertEventRow>> {
    Ok(match node_id {
        Some(n) => {
            sqlx::query_as("SELECT * FROM alert_events WHERE node_id=$1 ORDER BY id DESC LIMIT $2")
                .bind(n)
                .bind(limit)
                .fetch_all(pool)
                .await?
        }
        None => {
            sqlx::query_as("SELECT * FROM alert_events ORDER BY id DESC LIMIT $1").bind(limit).fetch_all(pool).await?
        }
    })
}

/// Nodes with at least `threshold` delivered notifications since `since`: (node, count, latest).
pub async fn alert_events_noisy(pool: &AnyPool, since: i64, threshold: i64) -> Result<Vec<(i64, i64, i64)>> {
    Ok(sqlx::query_as(
        "SELECT node_id, CAST(COUNT(*) AS BIGINT), CAST(MAX(ts) AS BIGINT) FROM alert_events \
         WHERE ts >= $1 AND node_id IS NOT NULL AND muted = 0 GROUP BY node_id HAVING COUNT(*) >= $2 \
         ORDER BY COUNT(*) DESC",
    )
    .bind(since)
    .bind(threshold)
    .fetch_all(pool)
    .await?)
}

/// Delivered notifications since `since` per node and kind: (node, kind, count).
pub async fn alert_events_by_kind(pool: &AnyPool, since: i64) -> Result<Vec<(i64, String, i64)>> {
    Ok(sqlx::query_as(
        "SELECT node_id, kind, CAST(COUNT(*) AS BIGINT) FROM alert_events \
         WHERE ts >= $1 AND node_id IS NOT NULL AND muted = 0 GROUP BY node_id, kind",
    )
    .bind(since)
    .fetch_all(pool)
    .await?)
}

#[derive(Debug, Clone, FromRow)]
pub struct MuteRow {
    pub node_id: i64,
    /// `None`: until it is lifted by hand.
    pub until_ts: Option<i64>,
    pub kinds: String,
    pub reason: String,
    pub created_at: i64,
}

impl MuteRow {
    pub fn kinds(&self) -> Vec<String> {
        serde_json::from_str(&self.kinds).unwrap_or_default()
    }
}

pub async fn mutes_all(pool: &AnyPool) -> Result<Vec<MuteRow>> {
    Ok(sqlx::query_as("SELECT * FROM node_mutes WHERE until_ts IS NULL OR until_ts > $1")
        .bind(now())
        .fetch_all(pool)
        .await?)
}

pub async fn mute_set(
    pool: &AnyPool,
    node_id: i64,
    until_ts: Option<i64>,
    kinds: &[String],
    reason: &str,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO node_mutes (node_id, until_ts, kinds, reason, created_at) VALUES ($1,$2,$3,$4,$5) \
         ON CONFLICT (node_id) DO UPDATE SET until_ts=excluded.until_ts, kinds=excluded.kinds, \
         reason=excluded.reason, created_at=excluded.created_at",
    )
    .bind(node_id)
    .bind(until_ts)
    .bind(serde_json::to_string(kinds)?)
    .bind(reason)
    .bind(now())
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn mute_delete(pool: &AnyPool, node_id: i64) -> Result<bool> {
    Ok(sqlx::query("DELETE FROM node_mutes WHERE node_id=$1").bind(node_id).execute(pool).await?.rows_affected() > 0)
}

// ---------------------------------------------------------------------------
// plugins
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, FromRow)]
pub struct PluginRow {
    pub id: String,
    pub version: String,
    pub enabled: i64,
    pub builtin: i64,
    /// Hash of the permissions the admin agreed to; see `plugin::Manifest::approval_hash`.
    pub approved_hash: String,
    pub config: String,
    pub last_error: String,
    pub installed_at: i64,
    pub updated_at: i64,
}

pub async fn plugins_all(pool: &AnyPool) -> Result<Vec<PluginRow>> {
    Ok(sqlx::query_as("SELECT * FROM plugins ORDER BY builtin DESC, id").fetch_all(pool).await?)
}

pub async fn plugin_get(pool: &AnyPool, id: &str) -> Result<Option<PluginRow>> {
    Ok(sqlx::query_as("SELECT * FROM plugins WHERE id=$1").bind(id).fetch_optional(pool).await?)
}

/// Record an installed version; an existing row keeps its state and configuration.
pub async fn plugin_upsert(pool: &AnyPool, id: &str, version: &str, builtin: bool) -> Result<()> {
    sqlx::query(
        "INSERT INTO plugins (id, version, builtin, installed_at, updated_at) VALUES ($1,$2,$3,$4,$4) \
         ON CONFLICT (id) DO UPDATE SET version=excluded.version, builtin=excluded.builtin, updated_at=excluded.updated_at",
    )
    .bind(id)
    .bind(version)
    .bind(builtin as i64)
    .bind(now())
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn plugin_set_state(
    pool: &AnyPool,
    id: &str,
    enabled: bool,
    approved_hash: &str,
    last_error: &str,
) -> Result<()> {
    sqlx::query("UPDATE plugins SET enabled=$1, approved_hash=$2, last_error=$3, updated_at=$4 WHERE id=$5")
        .bind(enabled as i64)
        .bind(approved_hash)
        .bind(last_error)
        .bind(now())
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn plugin_set_config(pool: &AnyPool, id: &str, config: &str) -> Result<()> {
    sqlx::query("UPDATE plugins SET config=$1, updated_at=$2 WHERE id=$3")
        .bind(config)
        .bind(now())
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

/// Forget a plugin and everything it stored.
pub async fn plugin_delete(pool: &AnyPool, id: &str) -> Result<()> {
    sqlx::query("DELETE FROM plugin_kv WHERE plugin=$1").bind(id).execute(pool).await?;
    sqlx::query("DELETE FROM plugins WHERE id=$1").bind(id).execute(pool).await?;
    Ok(())
}

pub async fn plugin_kv_get(pool: &AnyPool, plugin: &str, key: &str) -> Result<Option<String>> {
    let row: Option<(String,)> = sqlx::query_as("SELECT value FROM plugin_kv WHERE plugin=$1 AND key=$2")
        .bind(plugin)
        .bind(key)
        .fetch_optional(pool)
        .await?;
    Ok(row.map(|r| r.0))
}

pub async fn plugin_kv_set(pool: &AnyPool, plugin: &str, key: &str, value: &str) -> Result<()> {
    sqlx::query(
        "INSERT INTO plugin_kv (plugin, key, value, updated_at) VALUES ($1,$2,$3,$4) \
         ON CONFLICT (plugin, key) DO UPDATE SET value=excluded.value, updated_at=excluded.updated_at",
    )
    .bind(plugin)
    .bind(key)
    .bind(value)
    .bind(now())
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn plugin_kv_delete(pool: &AnyPool, plugin: &str, key: &str) -> Result<()> {
    sqlx::query("DELETE FROM plugin_kv WHERE plugin=$1 AND key=$2").bind(plugin).bind(key).execute(pool).await?;
    Ok(())
}

pub async fn plugin_kv_keys(pool: &AnyPool, plugin: &str) -> Result<Vec<String>> {
    let rows: Vec<(String,)> =
        sqlx::query_as("SELECT key FROM plugin_kv WHERE plugin=$1 ORDER BY key").bind(plugin).fetch_all(pool).await?;
    Ok(rows.into_iter().map(|r| r.0).collect())
}

pub async fn plugin_kv_count(pool: &AnyPool, plugin: &str) -> Result<i64> {
    let (n,): (i64,) = sqlx::query_as("SELECT CAST(COUNT(*) AS BIGINT) FROM plugin_kv WHERE plugin=$1")
        .bind(plugin)
        .fetch_one(pool)
        .await?;
    Ok(n)
}

// ---------------------------------------------------------------------------
// traffic
// ---------------------------------------------------------------------------

/// (node, ts, cpu, mem, swap, disk, net_rx, net_tx, load1)
type MinuteTuple = (i64, i64, f64, i64, i64, i64, i64, i64, f64);

/// Per-minute metric rows since `since`, oldest first (to refill in-memory history).
pub async fn metrics_minutes_since(pool: &AnyPool, since: i64) -> Result<Vec<crate::db::writer::MetricRow>> {
    let rows: Vec<MinuteTuple> = sqlx::query_as(
        "SELECT node_id, ts, cpu, mem, swap, disk, net_rx, net_tx, load1 FROM metrics \
         WHERE res = $1 AND ts >= $2 ORDER BY ts",
    )
    .bind(crate::db::compact::RES_1M)
    .bind(since)
    .fetch_all(pool)
    .await?;
    Ok(rows
        .into_iter()
        .map(|(node_id, ts, cpu, mem, swap, disk, net_rx, net_tx, load1)| crate::db::writer::MetricRow {
            node_id,
            res: crate::db::compact::RES_1M,
            ts,
            cpu,
            cpu_max: cpu,
            mem,
            swap,
            disk,
            net_rx,
            net_tx,
            load1,
            tcp: 0,
            udp: 0,
            procs: 0,
            samples: 1,
        })
        .collect())
}

/// Traffic per node between two `yyyymmdd` days, inclusive.
pub async fn traffic_between(pool: &AnyPool, from_day: i64, to_day: i64) -> Result<HashMap<i64, (i64, i64)>> {
    let rows: Vec<(i64, i64, i64)> = sqlx::query_as(
        "SELECT node_id, CAST(SUM(rx) AS BIGINT), CAST(SUM(tx) AS BIGINT) FROM traffic_daily \
         WHERE day >= $1 AND day <= $2 GROUP BY node_id",
    )
    .bind(from_day)
    .bind(to_day)
    .fetch_all(pool)
    .await?;
    Ok(rows.into_iter().map(|(n, rx, tx)| (n, (rx, tx))).collect())
}

pub async fn traffic_daily(pool: &AnyPool, node_id: i64, since_day: i64) -> Result<Vec<(i64, i64, i64)>> {
    Ok(sqlx::query_as("SELECT day, rx, tx FROM traffic_daily WHERE node_id=$1 AND day >= $2 ORDER BY day")
        .bind(node_id)
        .bind(since_day)
        .fetch_all(pool)
        .await?)
}

// ---------------------------------------------------------------------------
// passkeys
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, FromRow)]
pub struct PasskeyRow {
    pub id: String,
    pub user_id: i64,
    pub name: String,
    pub rp_id: String,
    pub static_state: String,
    pub dynamic_state: String,
    pub created_at: i64,
    pub last_used: Option<i64>,
}

/// The stable WebAuthn user handle of a user, created on first use.
pub async fn user_webauthn_handle(pool: &AnyPool, user_id: i64, new: &str) -> Result<String> {
    sqlx::query("UPDATE users SET webauthn_handle=$1 WHERE id=$2 AND webauthn_handle IS NULL")
        .bind(new)
        .bind(user_id)
        .execute(pool)
        .await?;
    Ok(sqlx::query_scalar("SELECT webauthn_handle FROM users WHERE id=$1").bind(user_id).fetch_one(pool).await?)
}

pub async fn passkeys_of(pool: &AnyPool, user_id: i64) -> Result<Vec<PasskeyRow>> {
    Ok(sqlx::query_as::<_, PasskeyRow>("SELECT * FROM webauthn_credentials WHERE user_id=$1 ORDER BY created_at")
        .bind(user_id)
        .fetch_all(pool)
        .await?)
}

pub async fn passkey_get(pool: &AnyPool, id: &str) -> Result<Option<PasskeyRow>> {
    Ok(sqlx::query_as::<_, PasskeyRow>("SELECT * FROM webauthn_credentials WHERE id=$1")
        .bind(id)
        .fetch_optional(pool)
        .await?)
}

pub async fn passkey_insert(pool: &AnyPool, row: &PasskeyRow) -> Result<()> {
    sqlx::query(
        "INSERT INTO webauthn_credentials (id, user_id, name, rp_id, static_state, dynamic_state, created_at) \
         VALUES ($1,$2,$3,$4,$5,$6,$7)",
    )
    .bind(&row.id)
    .bind(row.user_id)
    .bind(&row.name)
    .bind(&row.rp_id)
    .bind(&row.static_state)
    .bind(&row.dynamic_state)
    .bind(row.created_at)
    .execute(pool)
    .await?;
    Ok(())
}

pub async fn passkey_used(pool: &AnyPool, id: &str, dynamic_state: &str) -> Result<()> {
    sqlx::query("UPDATE webauthn_credentials SET dynamic_state=$1, last_used=$2 WHERE id=$3")
        .bind(dynamic_state)
        .bind(now())
        .bind(id)
        .execute(pool)
        .await?;
    Ok(())
}

pub async fn passkey_delete(pool: &AnyPool, user_id: i64, id: &str) -> Result<bool> {
    let r = sqlx::query("DELETE FROM webauthn_credentials WHERE id=$1 AND user_id=$2")
        .bind(id)
        .bind(user_id)
        .execute(pool)
        .await?;
    Ok(r.rows_affected() > 0)
}

/// The WebAuthn handle of a user, if it has one.
pub async fn webauthn_handle_of(pool: &AnyPool, user_id: i64) -> Result<Option<String>> {
    Ok(sqlx::query_scalar("SELECT webauthn_handle FROM users WHERE id=$1")
        .bind(user_id)
        .fetch_optional(pool)
        .await?
        .flatten())
}
