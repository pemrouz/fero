//! How long each kernel step took, by its input: a timed run's reading
//! (spec/SHELL.md 5.5, "The rows on the addon"), off in the product.

use std::sync::atomic::{AtomicU64, Ordering};

/// A step's input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Input {
    /// A durable mark from the journal: on a server of one, where the
    /// committed entries are applied.
    Mark = 0,
    /// A reader's answer: a restore's piece or a read-back.
    Read = 1,
    /// A link's `Sent`.
    Sent = 2,
    /// A member link's input: a frame, an up or a down.
    Member = 3,
    /// A client link's input.
    Client = 4,
    /// A tick.
    Tick = 5,
    /// A line call.
    Line = 6,
}

/// How many inputs are kept apart.
pub const INPUTS: usize = 7;

/// Each input's name, in its number's order.
pub const NAMES: [&str; INPUTS] = ["mark", "read", "sent", "member", "client", "tick", "line"];

/// Each input, in its number's order.
pub const ALL: [Input; INPUTS] =
    [Input::Mark, Input::Read, Input::Sent, Input::Member, Input::Client, Input::Tick, Input::Line];

/// Times in 0.5 µs buckets; the last holds every time past 10 ms.
#[derive(Clone, Debug)]
pub struct Times {
    /// Each bucket's count: bucket `i` holds times in `[500 i, 500 (i + 1))`
    /// nanoseconds.
    pub buckets: Vec<u64>,
}

impl Default for Times {
    fn default() -> Self {
        Times { buckets: vec![0; Times::BUCKETS] }
    }
}

impl Times {
    /// A bucket's width, in nanoseconds.
    pub const WIDTH: u64 = 500;
    /// Buckets up to 10 ms, and one past.
    pub const BUCKETS: usize = 20_001;

    /// Adds another's counts.
    pub fn pool(&mut self, other: &Times) {
        for (a, b) in self.buckets.iter_mut().zip(&other.buckets) {
            *a += b;
        }
    }

    /// How many times.
    #[must_use]
    pub fn count(&self) -> u64 {
        self.buckets.iter().sum()
    }

    /// The top of the bucket that holds quantile `per` per million, in
    /// nanoseconds: `990_000` is the p99.
    #[must_use]
    pub fn quantile(&self, per: u64) -> u64 {
        let n = self.count();
        let want = (n * per).div_ceil(1_000_000).max(1);
        let mut seen = 0;
        for (i, c) in self.buckets.iter().enumerate() {
            seen += c;
            if seen >= want {
                return (u64::try_from(i).unwrap_or(u64::MAX) + 1) * Times::WIDTH;
            }
        }
        0
    }
}

/// Each step's length by its input, in [`Times`]' buckets; written by the
/// kernel thread alone, read once it has stopped.
#[derive(Debug)]
pub struct StepTimes {
    buckets: Vec<AtomicU64>,
}

impl Default for StepTimes {
    fn default() -> Self {
        StepTimes { buckets: (0..INPUTS * Times::BUCKETS).map(|_| AtomicU64::new(0)).collect() }
    }
}

impl StepTimes {
    /// Counts one step of `input` that took `ns`.
    pub fn add(&self, input: Input, ns: u64) {
        let b = usize::try_from(ns / Times::WIDTH).unwrap_or(usize::MAX).min(Times::BUCKETS - 1);
        self.buckets[input as usize * Times::BUCKETS + b].fetch_add(1, Ordering::Relaxed);
    }

    /// One input's steps, as [`Times`].
    #[must_use]
    pub fn of(&self, input: Input) -> Times {
        let mut h = Times::default();
        let from = input as usize * Times::BUCKETS;
        for (i, b) in h.buckets.iter_mut().enumerate() {
            *b = self.buckets[from + i].load(Ordering::Relaxed);
        }
        h
    }
}

/// Each input's name and its steps on every kernel thread of `all`
/// together, in the inputs' order.
#[must_use]
pub fn pooled(all: &[&StepTimes]) -> Vec<(&'static str, Times)> {
    let of = |input: Input| {
        let mut h = Times::default();
        for t in all {
            h.pool(&t.of(input));
        }
        h
    };
    NAMES.into_iter().zip(ALL.map(of)).collect()
}
