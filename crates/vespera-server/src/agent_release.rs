//! Tracks the newest agent release on GitHub and pushes upgrade orders to
//! connected agents.

use std::collections::HashMap;
use std::time::Duration;

use anyhow::{Context, Result, anyhow};
use parking_lot::{Mutex, RwLock};
use serde::{Deserialize, Serialize};
use vespera_proto::{FEATURE_UPGRADE, ServerMsg, UpgradeOrder};

use crate::consts::AGENT_REPO;
use crate::db::now;
use crate::hub::UpgradeStatus;
use crate::state::St;

/// Automatic orders for the same node and version are retried at most this often.
const AUTO_RETRY_SECS: i64 = 6 * 3600;

#[derive(Debug, Clone, Serialize)]
pub struct Release {
    pub version: String,
    pub tag: String,
    pub prerelease: bool,
    pub published_at: String,
    #[serde(skip)]
    pub checksums: Vec<(String, String)>,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct ReleaseState {
    pub latest: Option<Release>,
    pub channel: String,
    pub checked_at: i64,
    pub error: Option<String>,
}

#[derive(Default)]
pub struct Releases {
    state: RwLock<ReleaseState>,
    /// (node, version) -> last automatic order time.
    attempts: Mutex<HashMap<(i64, String), i64>>,
}

impl Releases {
    pub fn state(&self) -> ReleaseState {
        self.state.read().clone()
    }

    pub fn latest(&self) -> Option<Release> {
        self.state.read().latest.clone()
    }
}

/// Parse `v1.2.3-beta.4` / `1.2.3-beta.4`.
pub fn parse_version(v: &str) -> Option<semver::Version> {
    semver::Version::parse(v.trim().trim_start_matches('v')).ok()
}

/// True when `latest` is strictly newer than `current`. Unparseable versions
/// (dev builds) are never upgraded automatically.
pub fn is_newer(latest: &str, current: &str) -> bool {
    match (parse_version(latest), parse_version(current)) {
        (Some(l), Some(c)) => l > c,
        _ => false,
    }
}

#[derive(Deserialize)]
struct GhRelease {
    tag_name: String,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    published_at: Option<String>,
}

/// Pick the newest release allowed by `channel` (`beta` includes pre-releases).
fn pick(releases: &[GhRelease], channel: &str) -> Option<(semver::Version, usize)> {
    releases
        .iter()
        .enumerate()
        .filter(|(_, r)| !r.draft && (channel == "beta" || !r.prerelease))
        .filter_map(|(i, r)| parse_version(&r.tag_name).map(|v| (v, i)))
        .filter(|(v, _)| channel == "beta" || v.pre.is_empty())
        .max_by(|a, b| a.0.cmp(&b.0))
}

pub fn parse_sums(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter_map(|l| {
            let mut it = l.split_whitespace();
            let sum = it.next()?;
            let name = it.next()?.trim_start_matches('*');
            (sum.len() == 64 && sum.chars().all(|c| c.is_ascii_hexdigit()))
                .then(|| (name.to_string(), sum.to_lowercase()))
        })
        .collect()
}

fn download_base(tag: &str) -> String {
    format!("https://github.com/{AGENT_REPO}/releases/download/{tag}")
}

/// Query GitHub for the newest agent release and its checksums.
pub async fn check(st: &St) -> Result<()> {
    let channel = st.settings().agent_channel.clone();
    let result = fetch(st, &channel).await;
    {
        let mut s = st.release.state.write();
        s.channel = channel;
        s.checked_at = now();
        match &result {
            Ok(r) => {
                s.latest = Some(r.clone());
                s.error = None;
            }
            Err(e) => s.error = Some(format!("{e:#}")),
        }
    }
    let release = result?;
    tracing::info!(version = %release.version, "latest agent release");
    if st.settings().agent_auto_update {
        let ids: Vec<i64> = st.hub.with(|m| m.keys().copied().collect());
        for id in ids {
            let _ = order(st, id, true);
        }
    }
    Ok(())
}

async fn fetch(st: &St, channel: &str) -> Result<Release> {
    let url = format!("https://api.github.com/repos/{AGENT_REPO}/releases?per_page=20");
    let resp = st
        .http
        .get(&url)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .context("query GitHub releases")?;
    if resp.status() == reqwest::StatusCode::NOT_FOUND {
        anyhow::bail!("repository {AGENT_REPO} not found or not public yet");
    }
    let list: Vec<GhRelease> = resp.error_for_status().context("query GitHub releases")?.json().await?;
    let (version, i) = pick(&list, channel).ok_or_else(|| anyhow!("no {channel} release found in {AGENT_REPO}"))?;
    let r = &list[i];

    // Checksums straight from GitHub first; the mirror is only a fallback, so a
    // mirror cannot swap both the binary and its checksum.
    let direct = format!("{}/SHA256SUMS", download_base(&r.tag_name));
    let mirror = st.settings().install_mirror.clone();
    let mut sums = Err(anyhow!("no checksum source"));
    for u in std::iter::once(direct.clone()).chain((!mirror.is_empty()).then(|| format!("{mirror}{direct}"))) {
        sums = async {
            let text =
                st.http.get(&u).timeout(Duration::from_secs(30)).send().await?.error_for_status()?.text().await?;
            Ok::<_, anyhow::Error>(parse_sums(&text))
        }
        .await;
        if sums.is_ok() {
            break;
        }
    }
    let checksums = sums.context("download SHA256SUMS")?;
    anyhow::ensure!(!checksums.is_empty(), "SHA256SUMS of {} is empty", r.tag_name);
    Ok(Release {
        version: version.to_string(),
        tag: r.tag_name.clone(),
        prerelease: r.prerelease,
        published_at: r.published_at.clone().unwrap_or_default(),
        checksums,
    })
}

/// Send an upgrade order to one node. `auto` orders respect the retry window
/// and are skipped silently; manual ones report why they cannot be sent.
pub fn order(st: &St, node_id: i64, auto: bool) -> Result<(), String> {
    let release = st.release.latest().ok_or("no agent release known yet; check for updates first")?;
    let (online, version, supported) = st
        .hub
        .with(|m| {
            m.get(&node_id)
                .map(|l| (l.online, l.node.agent_version.clone(), l.features.iter().any(|f| f == FEATURE_UPGRADE)))
        })
        .ok_or("node not found")?;
    if !online {
        return Err("node is offline".into());
    }
    if !supported {
        return Err("this agent cannot update itself (too old, or started with --disable-auto-update)".into());
    }
    if !is_newer(&release.version, &version) {
        return Err(format!("already up to date ({version})"));
    }
    if auto {
        let mut attempts = st.release.attempts.lock();
        let key = (node_id, release.version.clone());
        if attempts.get(&key).is_some_and(|t| now() - t < AUTO_RETRY_SECS) {
            return Err("recently attempted".into());
        }
        attempts.insert(key, now());
    }
    let mirror = st.settings().install_mirror.clone();
    let msg = ServerMsg::Upgrade(UpgradeOrder {
        version: release.version.clone(),
        base_url: format!("{mirror}{}", download_base(&release.tag)),
        checksums: release.checksums.clone(),
    });
    if !st.hub.send_to(node_id, msg) {
        return Err("node is offline".into());
    }
    st.hub.set_upgrade(
        node_id,
        UpgradeStatus { version: release.version.clone(), ok: None, message: "sent".into(), at: now() },
    );
    tracing::info!(node_id, to = %release.version, from = %version, auto, "agent upgrade ordered");
    Ok(())
}

pub fn spawn(st: St) {
    tokio::spawn(async move {
        tokio::time::sleep(Duration::from_secs(20)).await;
        let mut tick = tokio::time::interval(Duration::from_secs(3600));
        loop {
            tick.tick().await;
            if let Err(e) = check(&st).await {
                tracing::warn!("agent release check failed: {e:#}");
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions() {
        assert!(is_newer("0.1.0-beta.2", "0.1.0-beta.1"));
        assert!(is_newer("v0.1.0", "0.1.0-rc.1"));
        assert!(is_newer("0.1.0-beta.10", "0.1.0-beta.9"));
        assert!(!is_newer("0.1.0-beta.1", "0.1.0-beta.1"));
        assert!(!is_newer("0.1.0", "dev"));
    }

    #[test]
    fn channel_pick() {
        let rel =
            |t: &str, pre: bool| GhRelease { tag_name: t.into(), prerelease: pre, draft: false, published_at: None };
        let list =
            vec![rel("v0.1.0-beta.2", true), rel("v0.0.9", false), rel("v0.1.0-beta.1", true), rel("junk", false)];
        assert_eq!(pick(&list, "beta").unwrap().0.to_string(), "0.1.0-beta.2");
        assert_eq!(pick(&list, "stable").unwrap().0.to_string(), "0.0.9");
        assert!(pick(&[rel("v1.0.0-rc.1", true)], "stable").is_none());
    }

    #[test]
    fn checksum_file() {
        let a = "a".repeat(64);
        let text = format!("{a}  vespera-agent-linux-amd64\n{a} *install.sh\nbogus line\n");
        let sums = parse_sums(&text);
        assert_eq!(sums.len(), 2);
        assert_eq!(sums[1].0, "install.sh");
    }
}
