//! Rate limits, kept in memory only. Addresses are never written to disk.

use std::{collections::HashMap, net::IpAddr, sync::Mutex, time::Instant};

#[derive(Default)]
pub struct Limits(Mutex<HashMap<String, (f64, Instant)>>);

impl Limits {
    /// Token bucket: `burst` at once, then `per_minute`.
    pub fn allow(&self, key: String, per_minute: f64, burst: f64) -> bool {
        let now = Instant::now();
        let mut m = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if m.len() > 50_000 {
            m.retain(|_, (_, t)| now.duration_since(*t).as_secs() < 600);
        }
        let (tokens, last) = m.entry(key).or_insert((burst, now));
        *tokens = (*tokens + now.duration_since(*last).as_secs_f64() * per_minute / 60.0).min(burst);
        *last = now;
        if *tokens < 1.0 {
            return false;
        }
        *tokens -= 1.0;
        true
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
    fn ipv6_neighbours_share_a_limit() {
        let n = |s: &str| network(s.parse().unwrap());
        assert_eq!(n("2001:db8:1:2::1"), n("2001:db8:1:2:ffff::9"));
        assert_ne!(n("2001:db8:1:2::1"), n("2001:db8:1:3::1"));
        assert_eq!(n("::ffff:10.0.0.1"), "10.0.0.1");
    }
}
