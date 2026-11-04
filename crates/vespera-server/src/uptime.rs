//! Node availability, computed from recorded outages. Metrics cannot answer this:
//! they follow the retention settings and their daily rows hold no online time.

use anyhow::Result;
use sqlx::AnyPool;

use crate::db::{models, now};

const SINCE_KEY: &str = "uptime_since";

/// When outages started being recorded, set on the first start of a release that records them.
pub async fn tracked_since(pool: &AnyPool) -> Result<i64> {
    if let Some(t) = models::settings_all(pool).await?.get(SINCE_KEY).and_then(|v| v.parse().ok()) {
        return Ok(t);
    }
    let t = now();
    models::setting_set(pool, SINCE_KEY, &t.to_string()).await?;
    Ok(t)
}

/// A period a node was down.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Downtime {
    pub start: i64,
    /// `None` while still down.
    pub end: Option<i64>,
    /// Planned: does not lower availability.
    pub maintenance: bool,
}

/// Seconds of unplanned downtime in `[from, to)`; overlapping periods count once.
pub fn down_secs(periods: &[Downtime], from: i64, to: i64) -> i64 {
    let mut spans: Vec<(i64, i64)> = periods
        .iter()
        .filter(|p| !p.maintenance)
        .map(|p| (p.start.max(from), p.end.unwrap_or(to).min(to)))
        .filter(|(a, b)| a < b)
        .collect();
    spans.sort_unstable();
    let (mut total, mut covered) = (0, from);
    for (a, b) in spans {
        total += (b - a.max(covered)).max(0);
        covered = covered.max(b);
    }
    total
}

/// Availability in percent over `[from, to)`, counting only time since `tracked`.
/// `None` when nothing of that span was tracked.
pub fn percent(periods: &[Downtime], from: i64, to: i64, tracked: i64) -> Option<f64> {
    let from = from.max(tracked);
    if from >= to {
        return None;
    }
    Some(100.0 * (1.0 - down_secs(periods, from, to) as f64 / (to - from) as f64))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn down(start: i64, end: Option<i64>, maintenance: bool) -> Downtime {
        Downtime { start, end, maintenance }
    }

    #[test]
    fn counts_clipped_and_merged() {
        let p = [down(10, Some(20), false), down(15, Some(30), false), down(90, None, false)];
        assert_eq!(down_secs(&p, 0, 100), 30);
        assert_eq!(down_secs(&p, 25, 95), 10);
        assert_eq!(down_secs(&[], 0, 100), 0);
    }

    #[test]
    fn maintenance_is_not_downtime() {
        let p = [down(0, Some(50), true), down(60, Some(70), false)];
        assert_eq!(percent(&p, 0, 100, 0), Some(90.0));
    }

    #[test]
    fn only_tracked_time_counts() {
        let p = [down(60, Some(70), false)];
        assert_eq!(percent(&p, 0, 100, 50), Some(80.0));
        assert_eq!(percent(&p, 0, 100, 100), None);
        assert_eq!(percent(&p, 0, 100, 200), None);
    }
}
