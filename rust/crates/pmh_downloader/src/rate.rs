use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Simple token-bucket limiter shared by transfers. A limit of 0/None means unlimited.
#[derive(Debug)]
pub struct RateLimiter {
    inner: Mutex<Bucket>,
}

#[derive(Debug)]
struct Bucket {
    limit_bps: Option<u64>,
    /// Time at which the "debt" is fully paid; each acquire pushes it forward.
    next_free: Instant,
}

impl RateLimiter {
    pub fn new(limit_bps: Option<u64>) -> Arc<Self> {
        Arc::new(Self {
            inner: Mutex::new(Bucket {
                limit_bps: limit_bps.filter(|v| *v > 0),
                next_free: Instant::now(),
            }),
        })
    }

    pub fn set_limit(&self, limit_bps: Option<u64>) {
        let mut b = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        b.limit_bps = limit_bps.filter(|v| *v > 0);
        b.next_free = Instant::now();
    }

    /// Reserve `n` bytes and return how long the caller should wait.
    pub fn reserve(&self, n: u64) -> Duration {
        let mut b = self.inner.lock().unwrap_or_else(|p| p.into_inner());
        let Some(limit) = b.limit_bps else {
            return Duration::ZERO;
        };
        let now = Instant::now();
        // Allow at most ~250 ms of accumulated burst credit.
        let floor = now.checked_sub(Duration::from_millis(250)).unwrap_or(now);
        if b.next_free < floor {
            b.next_free = floor;
        }
        b.next_free += Duration::from_secs_f64(n as f64 / limit as f64);
        b.next_free.saturating_duration_since(now)
    }

    pub async fn acquire(&self, n: u64) {
        let d = self.reserve(n);
        if !d.is_zero() {
            tokio::time::sleep(d).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unlimited_never_waits() {
        let r = RateLimiter::new(None);
        assert_eq!(r.reserve(10_000_000), Duration::ZERO);
    }

    #[test]
    fn limited_waits_proportionally() {
        let r = RateLimiter::new(Some(1000));
        let d = r.reserve(2000);
        assert!(d >= Duration::from_millis(1700), "{d:?}");
        assert!(d <= Duration::from_millis(2100), "{d:?}");
    }
}
