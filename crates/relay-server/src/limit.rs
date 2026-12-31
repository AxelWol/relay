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
        let now = Instant::now();
        let mut m = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if m.len() > 50_000 {
            m.retain(|_, (_, t)| now.duration_since(*t).as_secs() < 600);
        }
        let (tokens, last) = m.entry(key).or_insert((burst, now));
        *tokens = (*tokens + now.duration_since(*last).as_secs_f64() * per_minute / 60.0).min(burst);
        *last = now;
        let wait = Duration::try_from_secs_f64((1.0 - *tokens).max(0.0) * 60.0 / per_minute).unwrap_or(Duration::MAX);
        if wait > patience {
            return None;
        }
        *tokens -= 1.0;
        Some(wait)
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
    fn ipv6_neighbours_share_a_limit() {
        let n = |s: &str| network(s.parse().unwrap());
        assert_eq!(n("2001:db8:1:2::1"), n("2001:db8:1:2:ffff::9"));
        assert_ne!(n("2001:db8:1:2::1"), n("2001:db8:1:3::1"));
        assert_eq!(n("::ffff:10.0.0.1"), "10.0.0.1");
    }
}
