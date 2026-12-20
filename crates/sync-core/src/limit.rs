//! Bandwidth limit and traffic meter. Both are shared
//! handles: the settings page changes them while transfers run.

use std::sync::Arc;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// Bytes-per-second cap; 0 means unlimited. Allows a burst of one second.
/// A limit made with [`RateLimit::under`] also obeys its parent's cap.
#[derive(Clone)]
pub struct RateLimit(Arc<Mutex<Bucket>>, Option<Box<RateLimit>>);

struct Bucket {
    rate: u64,
    tokens: f64,
    last: Instant,
}

impl RateLimit {
    pub fn new(bytes_per_sec: u64) -> Self {
        Self(Arc::new(Mutex::new(Bucket { rate: bytes_per_sec, tokens: 0.0, last: Instant::now() })), None)
    }

    /// A cap of its own that also counts against `parent` (one account under the overall limit).
    pub fn under(parent: &RateLimit, bytes_per_sec: u64) -> Self {
        Self(Self::new(bytes_per_sec).0, Some(Box::new(parent.clone())))
    }

    pub fn set(&self, bytes_per_sec: u64) {
        self.0.lock().unwrap().rate = bytes_per_sec;
    }

    /// Waits until `n` more bytes may go out.
    pub async fn take(&self, n: usize) {
        if let Some(p) = &self.1 {
            Box::pin(p.take(n)).await;
        }
        let wait = {
            let mut b = self.0.lock().unwrap();
            if b.rate == 0 {
                return;
            }
            let now = Instant::now();
            let rate = b.rate as f64;
            b.tokens = (b.tokens + now.duration_since(b.last).as_secs_f64() * rate).min(rate);
            b.last = now;
            b.tokens -= n as f64; // may go negative: that debt is the wait
            if b.tokens >= 0.0 { 0.0 } else { -b.tokens / rate }
        };
        if wait > 0.0 {
            tokio::time::sleep(Duration::from_secs_f64(wait)).await;
        }
    }
}

/// Counts bytes moved; the UI samples it once a second for the speed graph.
/// A meter made with [`Meter::under`] also adds to its parent (the total).
#[derive(Clone, Default)]
pub struct Meter(Arc<AtomicU64>, Option<Arc<AtomicU64>>);

impl Meter {
    pub fn under(parent: &Meter) -> Self {
        Self(Arc::default(), Some(parent.0.clone()))
    }

    pub fn add(&self, n: usize) {
        self.0.fetch_add(n as u64, Ordering::Relaxed);
        if let Some(p) = &self.1 {
            p.fetch_add(n as u64, Ordering::Relaxed);
        }
    }
    pub fn total(&self) -> u64 {
        self.0.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn limit_holds_the_rate() {
        let lim = RateLimit::new(1_000_000); // 1 MB/s
        let t0 = Instant::now();
        for _ in 0..30 {
            lim.take(100_000).await; // 3 MB total
        }
        let secs = t0.elapsed().as_secs_f64();
        assert!((2.7..3.6).contains(&secs), "3 MB at 1 MB/s took {secs:.2}s");
    }

    #[tokio::test]
    async fn account_limit_obeys_the_overall_one() {
        let all = RateLimit::new(1_000_000);
        let acct = RateLimit::under(&all, 0); // no cap of its own
        let t0 = Instant::now();
        for _ in 0..20 {
            acct.take(100_000).await; // 2 MB at the overall 1 MB/s
        }
        assert!(t0.elapsed() >= Duration::from_millis(1700));
        let total = Meter::default();
        let m = Meter::under(&total);
        m.add(5);
        assert_eq!((m.total(), total.total()), (5, 5));
    }

    #[tokio::test]
    async fn zero_means_unlimited_and_change_applies() {
        let lim = RateLimit::new(0);
        let t0 = Instant::now();
        lim.take(50_000_000).await;
        assert!(t0.elapsed() < Duration::from_millis(50));
        lim.set(1_000_000);
        let t0 = Instant::now();
        lim.take(500_000).await;
        lim.take(500_000).await;
        assert!(t0.elapsed() >= Duration::from_millis(900));
    }
}
