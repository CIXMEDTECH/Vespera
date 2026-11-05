pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const GIT_SHA: &str = env!("VESPERA_GIT_SHA");
pub const BUILD_TIME: &str = env!("VESPERA_BUILD_TIME");

/// GitHub repository of the agent; release binaries and `install.sh` live here.
pub const AGENT_REPO: &str = "CIXMEDTECH/Vespera-Agent";
/// GitHub repository of the panel itself.
pub const SERVER_REPO: &str = "CIXMEDTECH/Vespera";

pub const SESSION_COOKIE: &str = "vespera_session";
pub const SESSION_TTL_SECS: i64 = 30 * 86400;

/// Raw URL of the agent install script on the agent repository's main branch.
pub fn install_script_url() -> String {
    format!("https://raw.githubusercontent.com/{AGENT_REPO}/main/scripts/install.sh")
}
