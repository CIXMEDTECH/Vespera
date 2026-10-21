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
    /// Exit 0 when the local panel answers /api/health (used by the Docker HEALTHCHECK)
    Healthcheck,
}

#[derive(Debug, Clone, Args)]
pub struct Config {
    /// Listen address
    #[arg(long, env = "VESPERA_LISTEN", default_value = "0.0.0.0:25880", global = true)]
    pub listen: String,

    /// Data directory (SQLite database lives here)
    #[arg(long, env = "VESPERA_DATA_DIR", default_value = "./data", global = true)]
    pub data_dir: PathBuf,

    /// Database URL: sqlite://path/to.db or postgres://user:pass@host/db (default: SQLite in the data dir)
    #[arg(long, env = "VESPERA_DATABASE_URL", global = true)]
    pub database_url: Option<String>,

    /// Initial admin username (first start only)
    #[arg(long, env = "VESPERA_ADMIN_USERNAME", default_value = "admin", global = true)]
    pub admin_username: String,

    /// Initial admin password (first start only; random when unset)
    #[arg(long, env = "VESPERA_ADMIN_PASSWORD", hide_env_values = true, global = true)]
    pub admin_password: Option<String>,

    /// Log filter, e.g. info or vespera=debug
    #[arg(long, env = "VESPERA_LOG", default_value = "info", global = true)]
    pub log: String,
}

impl Config {
    pub fn database_url(&self) -> String {
        match &self.database_url {
            Some(u) if !u.trim().is_empty() => u.trim().to_string(),
            _ => format!("sqlite://{}?mode=rwc", self.data_dir.join("vespera.db").display()),
        }
    }

    pub fn listen_port(&self) -> u16 {
        self.listen.rsplit(':').next().and_then(|p| p.parse().ok()).unwrap_or(25880)
    }
}
