//! Rate limits, kept in memory only. Addresses are never written to disk.

use std::{collections::HashMap, net::IpAddr, sync::Mutex, time::{Duration, Instant}};

#[derive(Default)]
pub struct Limits(Mutex<HashMap<String, (f64, Instant)>>);

impl Limits {
    /// Token bucket: `burst` at once, then `per_minute`.
    pub fn allow(&self, key: String, per_minute: f64, burst: f64) -> bool {
        self.wait(key, per_minute, burst, Duration::ZERO).is_some()
    }
    /// How long to hold somebody back who is too fast. Whoever would have to wait longer than
    /// `patience` gets nothing.
    pub fn wait(&self, key: String, per_minute: f64, burst: f64, patience: Duration) -> Option<Duration> {
        self.take(key, 1.0, per_minute, burst, patience)
    }
    /// The same for something that counts `n` times. More than a whole burst at once never fits.
    pub fn take(&self, key: String, n: f64, per_minute: f64, burst: f64, patience: Duration) -> Option<Duration> {
        let now = Instant::now();
        let mut m = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if m.len() > 50_000 {
            m.retain(|_, (_, t)| now.duration_since(*t).as_secs() < 600);
        }
        let (tokens, last) = m.entry(key).or_insert((burst, now));
        *tokens = (*tokens + now.duration_since(*last).as_secs_f64() * per_minute / 60.0).min(burst);
        *last = now;
        let wait = Duration::try_from_secs_f64((n - *tokens).max(0.0) * 60.0 / per_minute).unwrap_or(Duration::MAX);
        if wait > patience || n > burst.max(1.0) {
            return None;
        }
        *tokens -= n;
        Some(wait)
    }
    /// Whether something was counted under this name lately.
    pub fn knows(&self, key: &str) -> bool {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).contains_key(key)
    }
    /// Whether nothing is left, without counting.
    pub fn spent(&self, key: &str, per_minute: f64) -> bool {
        self.0.lock().unwrap_or_else(|e| e.into_inner()).get(key).is_some_and(|(tokens, last)| tokens + last.elapsed().as_secs_f64() * per_minute / 60.0 < 1.0)
    }
}

/// Providers give a customer up to a /48, which has 65536 of those networks.
pub fn wide_network(ip: IpAddr) -> Option<String> {
    match ip.to_canonical() {
        IpAddr::V4(_) => None,
        IpAddr::V6(a) => Some(a.segments()[..3].iter().map(|s| format!("{s:x}")).collect::<Vec<_>>().join(":")),
    }
}
/// One household or company usually owns a whole IPv6 /64, so it counts as one address.
pub fn network(ip: IpAddr) -> String {
    match ip.to_canonical() {
        IpAddr::V4(a) => a.to_string(),
        IpAddr::V6(a) => a.segments()[..4].iter().map(|s| format!("{s:x}")).collect::<Vec<_>>().join(":"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_apply_per_key() {
        let l = Limits::default();
        assert_eq!((0..10).filter(|_| l.allow("a".into(), 1.0, 5.0)).count(), 5);
        assert!(l.allow("b".into(), 1.0, 5.0));
    }
    #[test]
    fn who_is_too_fast_waits_at_first() {
        let l = Limits::default();
        let next = || l.wait("a".into(), 600.0, 5.0, Duration::from_secs(1));
        assert!((0..5).all(|_| next() == Some(Duration::ZERO)));
        let waits: Vec<_> = std::iter::from_fn(next).take(100).collect();
        assert!(waits.is_sorted() && (9..=11).contains(&waits.len()) && waits[0] > Duration::from_millis(90), "{waits:?}");
        assert_eq!(l.wait("b".into(), 0.0, 0.0, Duration::from_secs(1)), None);
    }
    #[test]
    fn some_things_count_more_than_once() {
        let l = Limits::default();
        let take = |n| l.take("a".into(), n, 1.0, 10.0, Duration::ZERO).is_some();
        assert!(!take(11.0), "more than fits");
        assert!(take(8.0) && !take(3.0) && take(2.0) && l.spent("a", 1.0));
        assert!(l.knows("a") && !l.knows("b") && !l.spent("b", 1.0));
    }
    #[test]
    fn ipv6_neighbours_share_a_limit() {
        let n = |s: &str| network(s.parse().unwrap());
        assert_eq!(n("2001:db8:1:2::1"), n("2001:db8:1:2:ffff::9"));
        assert_ne!(n("2001:db8:1:2::1"), n("2001:db8:1:3::1"));
        assert_eq!(n("::ffff:10.0.0.1"), "10.0.0.1");
        let w = |s: &str| wide_network(s.parse().unwrap());
        assert_eq!(w("2001:db8:1:2::1"), w("2001:db8:1:ffff::1"));
        assert_ne!(w("2001:db8:1::1"), w("2001:db8:2::1"));
        assert_eq!(w("::ffff:10.0.0.1"), None);
    }
}
