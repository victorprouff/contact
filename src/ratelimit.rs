//! Limite d'envois par IP et par formulaire, en mémoire (fenêtre fixe d'une
//! heure). Rien n'est persisté. Les IPv6 sont regroupées par préfixe /64,
//! un même client disposant généralement de tout le préfixe.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const WINDOW: Duration = Duration::from_secs(3600);
const MAX_ENTRIES: usize = 100_000;

struct Bucket {
    start: Instant,
    count: u32,
}

pub struct RateLimiter {
    buckets: Mutex<HashMap<(IpAddr, String), Bucket>>,
    max_entries: usize,
}

impl Default for RateLimiter {
    fn default() -> Self {
        Self::with_capacity(MAX_ENTRIES)
    }
}

impl RateLimiter {
    pub fn new() -> Self {
        Self::default()
    }

    fn with_capacity(max_entries: usize) -> Self {
        RateLimiter { buckets: Mutex::new(HashMap::new()), max_entries }
    }

    /// Renvoie `true` si l'envoi est autorisé (et le comptabilise).
    pub fn check(&self, ip: IpAddr, form: &str, limit: u32, now: Instant) -> bool {
        let key = (normalize(ip), form.to_string());
        let mut buckets = self.buckets.lock().unwrap_or_else(|e| e.into_inner());
        if !buckets.contains_key(&key) && buckets.len() >= self.max_entries {
            purge_expired(&mut buckets, now);
            if buckets.len() >= self.max_entries {
                // Table pleine (attaque probable) : on refuse plutôt que de
                // laisser passer ou de grossir sans limite.
                return false;
            }
        }
        let bucket = buckets.entry(key).or_insert(Bucket { start: now, count: 0 });
        if now.duration_since(bucket.start) >= WINDOW {
            *bucket = Bucket { start: now, count: 0 };
        }
        if bucket.count >= limit {
            return false;
        }
        bucket.count += 1;
        true
    }

    pub fn purge(&self, now: Instant) {
        let mut buckets = self.buckets.lock().unwrap_or_else(|e| e.into_inner());
        purge_expired(&mut buckets, now);
    }
}

fn purge_expired(buckets: &mut HashMap<(IpAddr, String), Bucket>, now: Instant) {
    buckets.retain(|_, b| now.duration_since(b.start) < WINDOW);
}

fn normalize(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V4(_) => ip,
        IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
            Some(v4) => IpAddr::V4(v4),
            None => {
                let mut s = v6.segments();
                s[4..].fill(0);
                IpAddr::V6(s.into())
            }
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_per_ip_and_form_then_resets() {
        let rl = RateLimiter::new();
        let ip: IpAddr = "203.0.113.7".parse().unwrap();
        let t0 = Instant::now();
        assert!(rl.check(ip, "main", 2, t0));
        assert!(rl.check(ip, "main", 2, t0));
        assert!(!rl.check(ip, "main", 2, t0));
        assert!(rl.check(ip, "other", 2, t0));
        assert!(rl.check("203.0.113.8".parse().unwrap(), "main", 2, t0));
        assert!(rl.check(ip, "main", 2, t0 + WINDOW));
    }

    #[test]
    fn groups_ipv6_by_prefix() {
        let rl = RateLimiter::new();
        let t0 = Instant::now();
        assert!(rl.check("2001:db8::1".parse().unwrap(), "main", 1, t0));
        assert!(!rl.check("2001:db8::ffff:2".parse().unwrap(), "main", 1, t0));
        assert!(rl.check("2001:db8:0:1::1".parse().unwrap(), "main", 1, t0));
    }

    #[test]
    fn full_table_refuses_new_clients() {
        let rl = RateLimiter::with_capacity(1);
        let t0 = Instant::now();
        assert!(rl.check("192.0.2.1".parse().unwrap(), "main", 5, t0));
        assert!(!rl.check("192.0.2.2".parse().unwrap(), "main", 5, t0));
        assert!(rl.check("192.0.2.2".parse().unwrap(), "main", 5, t0 + WINDOW));
    }
}
