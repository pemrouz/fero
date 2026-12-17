//! The time an ask takes inside a server, for the server pins
//! (spec/SHELL.md 5.5, "The server pins on `bare` and `load`"): from the
//! link thread cutting the frame that holds the ask to the socket taking
//! the last byte of the frame that holds its answer, matched by the link
//! and the ask number, in 1 µs buckets up to 1 s. A test's setting, which `bare`
//! turns on with `FERO_BARE_ASKS=1`: the product never makes one.
//!
//! Nothing is counted until [`AskTimes::start`], so a run's fill and
//! warm-up stay out; an ask read before it is not timed even if answered
//! after. Only an ask answered `done` is timed: a refused one is counted
//! apart ([`AskTimes::refusals`]), since its write goes again as another
//! ask.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

/// Asks' times, shared by the link threads.
#[derive(Debug)]
pub struct AskTimes {
    on: AtomicBool,
    buckets: Box<[AtomicU64]>,
    refused: AtomicU64,
}

impl Default for AskTimes {
    fn default() -> Self {
        AskTimes {
            on: AtomicBool::new(false),
            buckets: (0..AskTimes::BUCKETS).map(|_| AtomicU64::new(0)).collect(),
            refused: AtomicU64::new(0),
        }
    }
}

impl AskTimes {
    /// A bucket's width, in nanoseconds.
    pub const WIDTH: u64 = 1_000;
    /// Buckets up to 1 s, and one past that holds every longer time (a
    /// server under load queues asks for tens of milliseconds).
    pub const BUCKETS: usize = 1_000_001;

    /// Starts counting.
    pub fn start(&self) {
        self.on.store(true, Ordering::Release);
    }

    /// Whether counting has started.
    #[must_use]
    pub fn on(&self) -> bool {
        self.on.load(Ordering::Acquire)
    }

    /// Counts one ask's time.
    pub fn add(&self, ns: u64) {
        let i = usize::try_from(ns / AskTimes::WIDTH).unwrap_or(usize::MAX).min(AskTimes::BUCKETS - 1);
        self.buckets[i].fetch_add(1, Ordering::Relaxed);
    }

    /// Counts one timed ask answered with a refusal.
    pub fn refused(&self) {
        self.refused.fetch_add(1, Ordering::Relaxed);
    }

    /// How many timed asks were answered with a refusal.
    #[must_use]
    pub fn refusals(&self) -> u64 {
        self.refused.load(Ordering::Acquire)
    }

    /// Each bucket's count, as it stands.
    #[must_use]
    pub fn counts(&self) -> Vec<u64> {
        self.buckets.iter().map(|b| b.load(Ordering::Acquire)).collect()
    }

    /// How many asks were timed.
    #[must_use]
    pub fn count(&self) -> u64 {
        self.buckets.iter().map(|b| b.load(Ordering::Acquire)).sum()
    }

    /// The top of the bucket that holds quantile `per` per million, in
    /// nanoseconds, as the hop's (`server::Hop`): `990_000` is the p99 and
    /// `1_000_000` the bucket of the longest; 0 when none was timed.
    #[must_use]
    pub fn quantile(&self, per: u64) -> u64 {
        let counts = self.counts();
        let n: u64 = counts.iter().sum();
        if n == 0 {
            return 0;
        }
        let want = (n * per).div_ceil(1_000_000).max(1);
        let mut seen = 0;
        for (i, c) in counts.iter().enumerate() {
            seen += c;
            if seen >= want {
                return (u64::try_from(i).unwrap_or(u64::MAX) + 1) * AskTimes::WIDTH;
            }
        }
        0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quantile_is_the_top_of_its_bucket() {
        let t = AskTimes::default();
        assert_eq!(t.quantile(990_000), 0, "none timed");
        for us in 1..=100 {
            t.add(us * 1_000 - 1);
        }
        assert_eq!(t.count(), 100);
        assert_eq!(t.quantile(500_000), 50_000);
        assert_eq!(t.quantile(990_000), 99_000);
        assert_eq!(t.quantile(1_000_000), 100_000);
        t.add(150_000_000);
        assert_eq!(t.quantile(1_000_000), 150_001_000, "150 ms: its own bucket");
        t.add(5_000_000_000);
        assert_eq!(t.quantile(1_000_000), 1_000_001_000, "past 1 s: the last bucket");
    }
}
