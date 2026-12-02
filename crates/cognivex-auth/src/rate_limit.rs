use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum RateDecision {
    Allow,
    /// Denied; retry after this duration.
    Deny(Duration),
}

#[derive(Debug, Clone, Copy)]
struct Bucket {
    tokens: f64,
    last: Instant,
}

/// Per-key token bucket. Capacity = `per_minute` (allows a burst of one minute's quota),
/// refill = `per_minute / 60` tokens per second.
///
/// Limits are per server process; with several replicas the effective limit is
/// multiplied by the replica count (documented limitation of v0.1).
#[derive(Debug, Default)]
pub struct RateLimiter {
    buckets: Mutex<HashMap<Uuid, Bucket>>,
}

const MAX_TRACKED: usize = 100_000;

impl RateLimiter {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn check(&self, key: Uuid, per_minute: u32) -> RateDecision {
        self.check_at(key, per_minute, Instant::now())
    }

    pub fn check_at(&self, key: Uuid, per_minute: u32, now: Instant) -> RateDecision {
        let cap = f64::from(per_minute.max(1));
        let rate_per_sec = cap / 60.0;
        let mut map = match self.buckets.lock() {
            Ok(m) => m,
            Err(poisoned) => poisoned.into_inner(),
        };
        if map.len() >= MAX_TRACKED && !map.contains_key(&key) {
            // Bound memory: drop buckets that have fully refilled (idle > 1 minute).
            map.retain(|_, b| now.duration_since(b.last) < Duration::from_secs(60));
        }
        let b = map.entry(key).or_insert(Bucket {
            tokens: cap,
            last: now,
        });
        let elapsed = now.saturating_duration_since(b.last).as_secs_f64();
        b.tokens = (b.tokens + elapsed * rate_per_sec).min(cap);
        b.last = now;
        if b.tokens >= 1.0 {
            b.tokens -= 1.0;
            RateDecision::Allow
        } else {
            let wait = (1.0 - b.tokens) / rate_per_sec;
            RateDecision::Deny(Duration::from_secs_f64(wait.max(0.001)))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn burst_then_deny_then_refill() {
        let rl = RateLimiter::new();
        let k = Uuid::from_u128(1);
        let t = Instant::now();
        for _ in 0..60 {
            assert_eq!(rl.check_at(k, 60, t), RateDecision::Allow);
        }
        assert!(matches!(rl.check_at(k, 60, t), RateDecision::Deny(_)));
        // 1 token/sec refill
        assert_eq!(
            rl.check_at(k, 60, t + Duration::from_millis(1001)),
            RateDecision::Allow
        );
    }

    #[test]
    fn keys_are_independent() {
        let rl = RateLimiter::new();
        let t = Instant::now();
        assert_eq!(rl.check_at(Uuid::from_u128(1), 1, t), RateDecision::Allow);
        assert!(matches!(
            rl.check_at(Uuid::from_u128(1), 1, t),
            RateDecision::Deny(_)
        ));
        assert_eq!(rl.check_at(Uuid::from_u128(2), 1, t), RateDecision::Allow);
    }
}
