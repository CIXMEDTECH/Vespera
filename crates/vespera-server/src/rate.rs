//! A small fixed-window limit per client address, for public endpoints.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use parking_lot::Mutex;

pub struct IpLimiter {
    max: u32,
    window: Duration,
    seen: Mutex<HashMap<String, (u32, Instant)>>,
}

impl IpLimiter {
    pub fn new(max: u32, window: Duration) -> Self {
        Self { max, window, seen: Mutex::new(HashMap::new()) }
    }

    /// Count a request from `ip`; `false` once it has had its share of the window.
    pub fn allow(&self, ip: &str, now: Instant) -> bool {
        let mut seen = self.seen.lock();
        seen.retain(|_, (_, start)| now.duration_since(*start) < self.window);
        let (count, _) = seen.entry(ip.to_string()).or_insert((0, now));
        if *count >= self.max {
            return false;
        }
        *count += 1;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_per_address_and_window() {
        let l = IpLimiter::new(2, Duration::from_secs(60));
        let t = Instant::now();
        assert!(l.allow("a", t) && l.allow("a", t));
        assert!(!l.allow("a", t), "third in the window");
        assert!(l.allow("b", t), "others are not affected");
        assert!(l.allow("a", t + Duration::from_secs(61)), "a new window");
    }
}
