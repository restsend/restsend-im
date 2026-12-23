//! In-memory rate limiters (Go `ratelimiter.go` parity subset).
//!
//! Fixed-window-per-second counters, keyed by arbitrary strings (user id,
//! client IP). Zero rate disables limiting at the call site.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Instant;

const SOFT_BUCKET_LIMIT: usize = 65_536;
const HARD_BUCKET_LIMIT: usize = 262_144;
const CLEANUP_INTERVAL_SECS: u64 = 5;

pub struct RateLimiter {
    inner: Mutex<Inner>,
    started_at: Instant,
}

struct Inner {
    buckets: HashMap<String, Bucket>,
    last_cleanup: Instant,
}

struct Bucket {
    window: u64,
    count: u32,
}

impl Default for RateLimiter {
    fn default() -> Self {
        Self::new()
    }
}

impl RateLimiter {
    pub fn new() -> Self {
        Self {
            inner: Mutex::new(Inner {
                buckets: HashMap::new(),
                last_cleanup: Instant::now(),
            }),
            started_at: Instant::now(),
        }
    }

    /// Returns true when the request is allowed within `rate` per second.
    pub fn allow(&self, key: &str, rate: u64) -> bool {
        if rate == 0 {
            return true;
        }
        let current_window = self.started_at.elapsed().as_secs();
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());

        // Sweep expired keys at most once per interval instead of on every
        // request while the map is above the soft limit (otherwise a key
        // spray turns each request into an O(n) scan).
        if inner.buckets.len() > SOFT_BUCKET_LIMIT
            && inner.last_cleanup.elapsed().as_secs() >= CLEANUP_INTERVAL_SECS
        {
            let current_window = current_window;
            inner
                .buckets
                .retain(|_, bucket| bucket.window + 2 >= current_window);
            inner.last_cleanup = Instant::now();
        }
        // Absolute memory bound if an attacker keeps spraying fresh keys.
        if inner.buckets.len() > HARD_BUCKET_LIMIT {
            inner.buckets.clear();
            inner.last_cleanup = Instant::now();
        }

        let bucket = inner.buckets.entry(key.to_string()).or_insert(Bucket {
            window: current_window,
            count: 0,
        });
        if bucket.window != current_window {
            bucket.window = current_window;
            bucket.count = 0;
        }
        if bucket.count >= rate as u32 {
            return false;
        }
        bucket.count += 1;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allows_within_rate_and_rejects_above() {
        let limiter = RateLimiter::new();
        for _ in 0..3 {
            assert!(limiter.allow("u1", 3));
        }
        assert!(!limiter.allow("u1", 3));
        // independent keys
        assert!(limiter.allow("u2", 3));
    }

    #[test]
    fn zero_rate_disables_limiting() {
        let limiter = RateLimiter::new();
        for _ in 0..1000 {
            assert!(limiter.allow("u1", 0));
        }
    }
}
