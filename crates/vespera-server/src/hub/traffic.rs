//! Calendar helpers for daily traffic buckets and billing cycles (server local time).

use chrono::{Datelike, Local, NaiveDate, TimeZone};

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

pub fn cycle_start_now(reset_day: i64) -> i64 {
    cycle_start(reset_day, Local::now().date_naive())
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
    fn usage() {
        assert_eq!(used("sum", 1, 2), 3);
        assert_eq!(used("max", 1, 2), 2);
        assert_eq!(used("down", 1, 2), 1);
    }
}
