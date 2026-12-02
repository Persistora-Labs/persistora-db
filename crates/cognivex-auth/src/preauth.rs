//! Pre-authentication abuse protection: a per-client budget of FAILED authentication
//! attempts. A client that exhausts its budget is rejected before any credential
//! lookup (no database work) until the budget refills.
//!
//! Scope and limits (documented in docs/SECURITY_MODEL.md):
//! - State is per server process (per replica), like the per-agent rate limiter.
//! - Clients are identified by IP address: the TCP peer, or a configured header set by
//!   a trusted reverse proxy. Behind a proxy without that header, every client shares
//!   the proxy's address, so the budget becomes shared; configure the header or rely
//!   on the gateway's own limits in that case.
//! - Only failures consume budget; successful requests are never limited here.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy)]
struct Bucket {
    tokens: f64,
    last: Instant,
}

/// Bound on tracked clients; idle (fully refilled) entries are evicted first.
const MAX_TRACKED: usize = 100_000;

#[derive(Debug)]
pub struct PreAuthLimiter {
    per_minute: u32,
    buckets: Mutex<HashMap<IpAddr, Bucket>>,
}

impl PreAuthLimiter {
    /// `per_minute == 0` disables the limiter.
    pub fn new(per_minute: u32) -> Self {
        Self {
            per_minute,
            buckets: Mutex::new(HashMap::new()),
        }
    }

    pub fn enabled(&self) -> bool {
        self.per_minute > 0
    }

    fn refill(&self, b: &mut Bucket, now: Instant) {
        let cap = f64::from(self.per_minute);
        let elapsed = now.saturating_duration_since(b.last).as_secs_f64();
        b.tokens = (b.tokens + elapsed * cap / 60.0).min(cap);
        b.last = now;
    }

    /// If `ip` has exhausted its failure budget, how long until one more attempt is allowed.
    pub fn blocked(&self, ip: IpAddr) -> Option<Duration> {
        self.blocked_at(ip, Instant::now())
    }

    pub fn blocked_at(&self, ip: IpAddr, now: Instant) -> Option<Duration> {
        if !self.enabled() {
            return None;
        }
        let mut map = self.buckets.lock().unwrap_or_else(|p| p.into_inner());
        let b = map.get_mut(&ip)?;
        self.refill(b, now);
        if b.tokens >= 1.0 {
            None
        } else {
            let rate = f64::from(self.per_minute) / 60.0;
            Some(Duration::from_secs_f64(
                ((1.0 - b.tokens) / rate).max(0.001),
            ))
        }
    }

    /// Record one failed authentication attempt from `ip`.
    pub fn record_failure(&self, ip: IpAddr) {
        self.record_failure_at(ip, Instant::now());
    }

    pub fn record_failure_at(&self, ip: IpAddr, now: Instant) {
        if !self.enabled() {
            return;
        }
        let cap = f64::from(self.per_minute);
        let mut map = self.buckets.lock().unwrap_or_else(|p| p.into_inner());
        if map.len() >= MAX_TRACKED && !map.contains_key(&ip) {
            map.retain(|_, b| now.saturating_duration_since(b.last) < Duration::from_secs(60));
            if map.len() >= MAX_TRACKED {
                // Still full of active clients: forget the stalest entry.
                if let Some(k) = map.iter().min_by_key(|(_, b)| b.last).map(|(k, _)| *k) {
                    map.remove(&k);
                }
            }
        }
        let b = map.entry(ip).or_insert(Bucket {
            tokens: cap,
            last: now,
        });
        self.refill(b, now);
        b.tokens = (b.tokens - 1.0).max(0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(n: u8) -> IpAddr {
        IpAddr::from([10, 0, 0, n])
    }

    #[test]
    fn blocks_after_budget_and_recovers() {
        let l = PreAuthLimiter::new(3);
        let t = Instant::now();
        for _ in 0..3 {
            assert!(l.blocked_at(ip(1), t).is_none());
            l.record_failure_at(ip(1), t);
        }
        assert!(l.blocked_at(ip(1), t).is_some(), "budget exhausted");
        assert!(l.blocked_at(ip(2), t).is_none(), "other clients unaffected");
        // 3/min refill = one attempt every 20 s.
        assert!(l.blocked_at(ip(1), t + Duration::from_secs(21)).is_none());
    }

    #[test]
    fn disabled_never_blocks() {
        let l = PreAuthLimiter::new(0);
        let t = Instant::now();
        for _ in 0..1000 {
            l.record_failure_at(ip(1), t);
        }
        assert!(l.blocked_at(ip(1), t).is_none());
    }

    #[test]
    fn unknown_clients_are_not_blocked() {
        let l = PreAuthLimiter::new(1);
        assert!(l.blocked(ip(9)).is_none());
    }
}
