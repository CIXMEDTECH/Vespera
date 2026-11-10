use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};

#[derive(Debug, Parser)]
#[command(name = "vespera", version = crate::consts::VERSION, about = "Vespera monitoring panel")]
pub struct Cli {
    #[command(subcommand)]
    pub cmd: Option<Cmd>,
    #[command(flatten)]
    pub cfg: Config,
}

#[derive(Debug, Subcommand)]
pub enum Cmd {
    /// Run the panel (default)
    Serve,
    /// Reset an admin password (prints a random one when --password is omitted)
    ResetPassword {
        #[arg(long)]
        username: Option<String>,
        #[arg(long)]
        password: Option<String>,
    },
    /// Turn off two-factor authentication for an admin
    Disable2fa {
        #[arg(long)]
        username: Option<String>,
    },
    /// Show, change (--set) or reset (--reset) the path of the admin UI
    AdminPath {
        /// One path segment of lowercase letters, digits, dashes or underscores
        #[arg(long)]
        set: Option<String>,
        /// Back to /admin
        #[arg(long)]
        reset: bool,
    },
    /// Exit 0 when the local panel answers /api/health (used by the Docker HEALTHCHECK)
    Healthcheck,
}

#[derive(Debug, Clone, Args)]
pub struct Config {
    /// Listen address
    #[arg(long, env = "VESPERA_LISTEN", default_value = "0.0.0.0:25880", global = true)]
    pub listen: String,

    /// Data directory (the SQLite metadata store lives here)
    #[arg(long, env = "VESPERA_DATA_DIR", default_value = "./data", global = true)]
    pub data_dir: PathBuf,

    /// Monitoring database URL: sqlite://path/to.db or postgres://user:pass@host/db.
    /// Overrides the choice made in the web UI (default: metrics.db in the data dir)
    #[arg(long, env = "VESPERA_DATABASE_URL", global = true)]
    pub database_url: Option<String>,

    /// Initial admin username (first start only)
    #[arg(long, env = "VESPERA_ADMIN_USERNAME", default_value = "admin", global = true)]
    pub admin_username: String,

    /// Initial admin password (first start only; random when unset)
    #[arg(long, env = "VESPERA_ADMIN_PASSWORD", hide_env_values = true, global = true)]
    pub admin_password: Option<String>,

    /// Path of the admin UI, e.g. `console` for /console. Overrides the one set in the web UI
    #[arg(long, env = "VESPERA_ADMIN_PATH", global = true)]
    pub admin_path: Option<String>,

    /// Log filter, e.g. info or vespera=debug
    #[arg(long, env = "VESPERA_LOG", default_value = "info", global = true)]
    pub log: String,
}

impl Config {
    pub fn listen_port(&self) -> u16 {
        self.listen.rsplit(':').next().and_then(|p| p.parse().ok()).unwrap_or(25880)
    }
}
