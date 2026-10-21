use std::collections::HashMap;
use std::sync::Arc;

use anyhow::Result;
use parking_lot::{Mutex, RwLock};
use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;
use vespera_proto::{PingKind, PingTask, ServerMsg};

use crate::alert::AlertEvent;
use crate::auth::LoginLimiter;
use crate::db::Db;
use crate::db::models::{self, ChannelRow, PingTaskRow, RuleRow};
use crate::db::writer::Writer;
use crate::hub::Hub;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub site_name: String,
    pub site_description: String,
    /// Public URL agents use to reach the panel (used in install commands).
    pub panel_url: String,
    /// Optional GitHub proxy prefix for install script/binary downloads, e.g. `https://ghfast.top/`.
    pub install_mirror: String,
    /// Extra HTML injected into `<head>` of the web UI.
    pub custom_head: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            site_name: "Vespera".into(),
            site_description: String::new(),
            panel_url: String::new(),
            install_mirror: String::new(),
            custom_head: String::new(),
        }
    }
}

const SETTINGS_KEY: &str = "settings";

pub struct AppState {
    pub db: Db,
    pub hub: Arc<Hub>,
    pub writer: Writer,
    pub settings: RwLock<Arc<Settings>>,
    pub ping_tasks: RwLock<Arc<Vec<PingTaskRow>>>,
    pub rules: RwLock<Arc<Vec<RuleRow>>>,
    pub channels: RwLock<Arc<Vec<ChannelRow>>>,
    pub alerts: mpsc::Sender<AlertEvent>,
    pub http: reqwest::Client,
    pub limiter: LoginLimiter,
    /// TOTP secrets generated but not yet confirmed, by user id.
    pub pending_totp: Mutex<HashMap<i64, String>>,
    pub started_at: i64,
}

pub type St = Arc<AppState>;

impl AppState {
    pub async fn load_settings(db: &Db) -> Result<Settings> {
        let all = models::settings_all(&db.pool).await?;
        Ok(all.get(SETTINGS_KEY).and_then(|s| serde_json::from_str(s).ok()).unwrap_or_default())
    }

    pub async fn save_settings(&self, s: Settings) -> Result<()> {
        models::setting_set(&self.db.pool, SETTINGS_KEY, &serde_json::to_string(&s)?).await?;
        *self.settings.write() = Arc::new(s);
        Ok(())
    }

    pub fn settings(&self) -> Arc<Settings> {
        self.settings.read().clone()
    }

    pub async fn reload_rules(&self) -> Result<()> {
        *self.rules.write() = Arc::new(models::rules_all(&self.db.pool).await?);
        Ok(())
    }

    pub async fn reload_channels(&self) -> Result<()> {
        *self.channels.write() = Arc::new(models::channels_all(&self.db.pool).await?);
        Ok(())
    }

    /// Reload ping tasks and push the new per-node lists to connected agents.
    pub async fn reload_ping_tasks(&self) -> Result<()> {
        *self.ping_tasks.write() = Arc::new(models::ping_tasks_all(&self.db.pool).await?);
        for (id, tx) in self.hub.senders() {
            let _ = tx.try_send(ServerMsg::PingTasks(self.ping_tasks_for(id)));
        }
        Ok(())
    }

    pub fn ping_tasks_for(&self, node_id: i64) -> Vec<PingTask> {
        self.ping_tasks
            .read()
            .iter()
            .filter(|t| t.applies_to(node_id))
            .filter_map(|t| {
                Some(PingTask {
                    id: t.id,
                    kind: PingKind::parse(&t.kind)?,
                    target: t.target.clone(),
                    interval_s: t.interval_s.clamp(1, 86400) as u32,
                })
            })
            .collect()
    }
}
