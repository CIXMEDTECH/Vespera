//! Calendar helpers for daily traffic buckets and billing cycles (server local time).

use chrono::{Datelike, Local, NaiveDate, TimeZone};

/// Seconds in a day.
const DAY: i64 = 86400;

/// `yyyymmdd` of a unix timestamp in the server's local timezone.
pub fn day_of(ts: i64) -> i64 {
    let dt = Local.timestamp_opt(ts, 0).single().unwrap_or_else(Local::now);
    date_key(dt.date_naive())
}

pub fn date_key(d: NaiveDate) -> i64 {
    d.year() as i64 * 10000 + d.month() as i64 * 100 + d.day() as i64
}

fn days_in_month(year: i32, month: u32) -> u32 {
    let (ny, nm) = if month == 12 { (year + 1, 1) } else { (year, month + 1) };
    NaiveDate::from_ymd_opt(ny, nm, 1).and_then(|d| d.pred_opt()).map(|d| d.day()).unwrap_or(28)
}

/// First day (as `yyyymmdd`) of the traffic cycle containing `today`, for a
/// cycle that resets on `reset_day` of each month (clamped to month length).
pub fn cycle_start(reset_day: i64, today: NaiveDate) -> i64 {
    let rd = reset_day.clamp(1, 31) as u32;
    let this = rd.min(days_in_month(today.year(), today.month()));
    if today.day() >= this {
        return date_key(NaiveDate::from_ymd_opt(today.year(), today.month(), this).unwrap_or(today));
    }
    let (py, pm) = if today.month() == 1 { (today.year() - 1, 12) } else { (today.year(), today.month() - 1) };
    let prev = rd.min(days_in_month(py, pm));
    date_key(NaiveDate::from_ymd_opt(py, pm, prev).unwrap_or(today))
}

/// Unix seconds of local midnight on a `yyyymmdd` day.
pub fn day_start(key: i64) -> i64 {
    let d = NaiveDate::from_ymd_opt((key / 10000) as i32, (key / 100 % 100) as u32, (key % 100) as u32);
    d.and_then(|d| d.and_hms_opt(0, 0, 0))
        .and_then(|dt| Local.from_local_datetime(&dt).earliest())
        .map(|dt| dt.timestamp())
        .unwrap_or(0)
}

/// How a node's traffic counter is reset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reset {
    /// Never; only a manual reset starts a new period.
    None,
    /// On `day` of every month (clamped to the month length).
    Monthly(i64),
    /// Every `n` days, counted from the start of the current period.
    Days(i64),
}

impl Reset {
    pub fn parse(mode: &str, day: i64, days: i64) -> Self {
        match mode {
            "monthly" => Self::Monthly(day.clamp(1, 31)),
            "days" => Self::Days(days.clamp(1, 3650)),
            _ => Self::None,
        }
    }

    /// Where a period should be considered to have started when this schedule is
    /// newly chosen at `now`, so choosing it does not reset straight away.
    pub fn adopt_start(self, period_at: i64, now: i64) -> i64 {
        match self {
            Self::None => period_at,
            Self::Monthly(_) => self.next_start(period_at, now).unwrap_or(period_at),
            Self::Days(_) => now,
        }
    }

    /// Start of the period that contains `now`, when one started after
    /// `period_at` (the start of the current period); `None` while it is still running.
    pub fn next_start(self, period_at: i64, now: i64) -> Option<i64> {
        match self {
            Self::None => None,
            Self::Monthly(day) => {
                let today = Local.timestamp_opt(now, 0).single()?.date_naive();
                let start = day_start(cycle_start(day, today));
                (start > period_at).then_some(start)
            }
            Self::Days(n) => {
                let len = n * DAY;
                let periods = (now - period_at) / len;
                (periods >= 1).then_some(period_at + periods * len)
            }
        }
    }
}

/// Traffic counted against the limit for a given accounting type.
pub fn used(kind: &str, rx: i64, tx: i64) -> i64 {
    match kind {
        "max" => rx.max(tx),
        "min" => rx.min(tx),
        "up" => tx,
        "down" => rx,
        _ => rx + tx,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(y: i32, m: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(y, m, day).unwrap()
    }

    #[test]
    fn cycles() {
        assert_eq!(cycle_start(1, d(2026, 10, 21)), 20261001);
        assert_eq!(cycle_start(25, d(2026, 10, 21)), 20260925);
        assert_eq!(cycle_start(21, d(2026, 10, 21)), 20261021);
        assert_eq!(cycle_start(31, d(2026, 2, 28)), 20260228);
        assert_eq!(cycle_start(31, d(2026, 3, 15)), 20260228);
        assert_eq!(cycle_start(15, d(2026, 1, 3)), 20251215);
    }

    #[test]
    fn day_starts() {
        let ts = day_start(20261021);
        assert_eq!(day_of(ts), 20261021);
        assert_eq!(day_of(ts - 1), 20261020);
    }

    #[test]
    fn resets() {
        let at = |key| day_start(key) + 3600;
        assert_eq!(Reset::parse("none", 1, 30).next_start(0, at(20261021)), None);
        assert_eq!(Reset::parse("bogus", 1, 30), Reset::None);

        let monthly = Reset::parse("monthly", 1, 30);
        // Period started before this month's reset day: a new one has begun.
        assert_eq!(monthly.next_start(at(20260915), at(20261021)), Some(day_start(20261001)));
        // Already in the current period.
        assert_eq!(monthly.next_start(day_start(20261001), at(20261021)), None);
        assert_eq!(monthly.next_start(at(20261002), at(20261021)), None);
        // Across the year boundary, and a reset day past the end of the month.
        assert_eq!(monthly.next_start(at(20251220), at(20260103)), Some(day_start(20260101)));
        let end = Reset::parse("monthly", 31, 30);
        assert_eq!(end.next_start(at(20260131), at(20260228)), Some(day_start(20260228)));
        assert_eq!(end.next_start(day_start(20260228), at(20260315)), None);

        // Choosing a schedule never resets on its own.
        let adopted = monthly.adopt_start(at(20260915), at(20261021));
        assert_eq!(monthly.next_start(adopted, at(20261021)), None);
        assert_eq!(monthly.next_start(adopted, at(20261101)), Some(day_start(20261101)));

        let days = Reset::parse("days", 1, 30);
        let start = day_start(20261001);
        assert_eq!(days.next_start(start, start + 29 * DAY), None);
        assert_eq!(days.next_start(start, start + 30 * DAY), Some(start + 30 * DAY));
        // Several periods missed (panel was down): keep the anchor.
        assert_eq!(days.next_start(start, start + 95 * DAY), Some(start + 90 * DAY));
    }

    #[test]
    fn usage() {
        assert_eq!(used("sum", 1, 2), 3);
        assert_eq!(used("max", 1, 2), 2);
        assert_eq!(used("down", 1, 2), 1);
    }
}
