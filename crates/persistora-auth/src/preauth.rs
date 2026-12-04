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
//! - Each attempt reserves budget atomically before the credential lookup and is
//!   refunded unless it fails, so concurrent attempts cannot overshoot the budget:
//!   at most `per_minute` attempts per client can be in flight or failed per window.

use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex};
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

    /// Reserve one authentication attempt for `ip` before any credential lookup.
    ///
    /// Reservation is atomic (one lock covers check and debit), so concurrent attempts
    /// from one client can never exceed its remaining budget. The returned permit
    /// refunds the attempt when dropped (successful or not-counted outcomes); call
    /// [`PreAuthPermit::failed`] to keep it debited. `Err(wait)`: budget exhausted.
    pub fn acquire(self: &Arc<Self>, ip: IpAddr) -> Result<PreAuthPermit, Duration> {
        self.acquire_at(ip, Instant::now())
    }

    pub fn acquire_at(
        self: &Arc<Self>,
        ip: IpAddr,
        now: Instant,
    ) -> Result<PreAuthPermit, Duration> {
        if !self.enabled() {
            return Ok(PreAuthPermit { limiter: None, ip });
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
        if b.tokens >= 1.0 {
            b.tokens -= 1.0;
            Ok(PreAuthPermit {
                limiter: Some(Arc::clone(self)),
                ip,
            })
        } else {
            let rate = cap / 60.0;
            Err(Duration::from_secs_f64(
                ((1.0 - b.tokens) / rate).max(0.001),
            ))
        }
    }

    fn refund(&self, ip: IpAddr) {
        let cap = f64::from(self.per_minute);
        let mut map = self.buckets.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(b) = map.get_mut(&ip) {
            self.refill(b, Instant::now());
            b.tokens = (b.tokens + 1.0).min(cap);
            // A full bucket carries no state: drop it so successful clients are not tracked.
            if b.tokens >= cap {
                map.remove(&ip);
            }
        }
    }

    /// Number of clients currently tracked (tests, diagnostics).
    pub fn tracked(&self) -> usize {
        self.buckets.lock().unwrap_or_else(|p| p.into_inner()).len()
    }
}

/// One reserved authentication attempt. Dropping it refunds the attempt; a failed
/// authentication calls [`PreAuthPermit::failed`] so the attempt stays counted.
#[derive(Debug)]
#[must_use = "dropping the permit immediately refunds the attempt"]
pub struct PreAuthPermit {
    limiter: Option<Arc<PreAuthLimiter>>,
    ip: IpAddr,
}

impl PreAuthPermit {
    /// The attempt failed authentication: keep it debited from the client's budget.
    pub fn failed(mut self) {
        self.limiter = None;
    }
}

impl Drop for PreAuthPermit {
    fn drop(&mut self) {
        if let Some(l) = self.limiter.take() {
            l.refund(self.ip);
        }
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
        let l = Arc::new(PreAuthLimiter::new(3));
        let t = Instant::now();
        for _ in 0..3 {
            l.acquire_at(ip(1), t).expect("within budget").failed();
        }
        assert!(l.acquire_at(ip(1), t).is_err(), "budget exhausted");
        assert!(l.acquire_at(ip(2), t).is_ok(), "other clients unaffected");
        // 3/min refill = one attempt every 20 s.
        assert!(l.acquire_at(ip(1), t + Duration::from_secs(21)).is_ok());
    }

    #[test]
    fn successful_attempts_are_refunded_and_untracked() {
        let l = Arc::new(PreAuthLimiter::new(2));
        for _ in 0..100 {
            let p = l.acquire(ip(1)).expect("never blocked by successes");
            drop(p);
        }
        assert_eq!(l.tracked(), 0);
    }

    #[test]
    fn concurrent_attempts_cannot_overshoot() {
        let l = Arc::new(PreAuthLimiter::new(5));
        let barrier = Arc::new(std::sync::Barrier::new(32));
        let handles: Vec<_> = (0..32)
            .map(|_| {
                let l = Arc::clone(&l);
                let barrier = Arc::clone(&barrier);
                std::thread::spawn(move || {
                    barrier.wait();
                    // Hold the permit (in-flight lookup), then fail.
                    match l.acquire(ip(7)) {
                        Ok(p) => {
                            std::thread::sleep(Duration::from_millis(20));
                            p.failed();
                            true
                        }
                        Err(_) => false,
                    }
                })
            })
            .collect();
        let admitted = handles
            .into_iter()
            .map(|h| h.join().unwrap())
            .filter(|a| *a)
            .count();
        // The refill during the test is far below one token (5/min).
        assert_eq!(admitted, 5);
    }

    #[test]
    fn disabled_never_blocks() {
        let l = Arc::new(PreAuthLimiter::new(0));
        let t = Instant::now();
        for _ in 0..1000 {
            l.acquire_at(ip(1), t).unwrap().failed();
        }
        assert!(l.acquire_at(ip(1), t).is_ok());
        assert_eq!(l.tracked(), 0);
    }
}
