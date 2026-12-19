pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const GIT_SHA: &str = env!("VESPERA_GIT_SHA");
pub const BUILD_TIME: &str = env!("VESPERA_BUILD_TIME");

/// GitHub repository of the agent; release binaries and `install.sh` live here.
pub const AGENT_REPO: &str = "CIXMEDTECH/Vespera-Agent";
/// GitHub repository of the panel itself.
pub const SERVER_REPO: &str = "CIXMEDTECH/Vespera";

pub const SESSION_COOKIE: &str = "vespera_session";
/// Lifetime of the cookie, past the longest session: the server decides when a session ends.
pub const SESSION_COOKIE_MAX_AGE_SECS: i64 = 366 * 86400;

/// Raw URL of the agent install script on the agent repository's main branch.
pub fn install_script_url() -> String {
    format!("https://raw.githubusercontent.com/{AGENT_REPO}/main/scripts/install.sh")
}

/// Raw URL of the Windows (PowerShell) install script.
pub fn install_ps1_url() -> String {
    format!("https://raw.githubusercontent.com/{AGENT_REPO}/main/scripts/install.ps1")
}
