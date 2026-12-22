//! The hop's split (spec/SHELL.md 2.8, "The hop's cuts, before H8", the
//! split's frame): where a line call's time goes, for `bare`'s
//! `FERO_BARE_SPLIT=1`. A test's switch, off in the product.
//!
//! Each call is marked at four moments on `clock.rs`'s steady clock: t0,
//! the main thread posts it; t1, the kernel thread takes it; t2, its step
//! and effects are done; t3, the main thread has its answer. Its time,
//! t3 − t0, splits into five parts with nothing left over: *wake*, the
//! part of t0 to t1 the kernel thread spent in its park; *behind*, the
//! part spent in other steps, by their input; *loop*, the rest of t0 to
//! t1; *own*, t2 − t1; *back*, t3 − t2. The kernel thread keeps each
//! step's length by its input ([`StepTimes`]); the main thread sums the
//! parts by the call's whole time ([`Sums`]).

use std::sync::atomic::{AtomicU64, Ordering};

use crate::server::Hop;

/// A step's input, as the split keeps it.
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

/// How many inputs the split keeps apart.
pub const INPUTS: usize = 7;

/// Each input's name, in its number's order.
pub const NAMES: [&str; INPUTS] = ["mark", "read", "sent", "member", "client", "tick", "line"];

/// Each input, in its number's order.
pub const ALL: [Input; INPUTS] =
    [Input::Mark, Input::Read, Input::Sent, Input::Member, Input::Client, Input::Tick, Input::Line];

/// What the kernel thread tells of one call, in its answer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Split {
    /// t1: when the kernel thread took the call.
    pub taken_ns: u64,
    /// t2: when its step and effects were done.
    pub done_ns: u64,
    /// The part of t0 to t1 in the kernel thread's park.
    pub parked_ns: u64,
    /// The part of t0 to t1 in other steps, by their input.
    pub behind_ns: [u64; INPUTS],
    /// How many other steps ran in t0 to t1, whole or in part.
    pub steps: u32,
}

/// Each step's length by its input, in the hop's buckets; written by the
/// kernel thread alone, read once it has stopped.
#[derive(Debug)]
pub struct StepTimes {
    buckets: Vec<AtomicU64>,
}

impl Default for StepTimes {
    fn default() -> Self {
        StepTimes { buckets: (0..INPUTS * Hop::BUCKETS).map(|_| AtomicU64::new(0)).collect() }
    }
}

impl StepTimes {
    /// Counts one step of `input` that took `ns`.
    pub fn add(&self, input: Input, ns: u64) {
        let b = usize::try_from(ns / Hop::WIDTH).unwrap_or(usize::MAX).min(Hop::BUCKETS - 1);
        self.buckets[input as usize * Hop::BUCKETS + b].fetch_add(1, Ordering::Relaxed);
    }

    /// One input's steps, as a [`Hop`] of their lengths.
    #[must_use]
    pub fn of(&self, input: Input) -> Hop {
        let mut h = Hop::default();
        let from = input as usize * Hop::BUCKETS;
        for (i, b) in h.buckets.iter_mut().enumerate() {
            *b = self.buckets[from + i].load(Ordering::Relaxed);
        }
        h
    }
}

/// Each input's name and its steps on every kernel thread of `all`
/// together, in the inputs' order.
#[must_use]
pub fn pooled(all: &[&StepTimes]) -> Vec<(&'static str, Hop)> {
    let of = |input: Input| {
        let mut h = Hop::default();
        for t in all {
            h.pool(&t.of(input));
        }
        h
    };
    NAMES.into_iter().zip(ALL.map(of)).collect()
}

/// One call's five parts, in nanoseconds.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Parts {
    /// The call's whole time, t3 − t0.
    pub total: u64,
    /// In the kernel thread's park.
    pub wake: u64,
    /// In other steps, by input.
    pub behind: [u64; INPUTS],
    /// The rest of t0 to t1.
    pub looped: u64,
    /// t2 − t1.
    pub own: u64,
    /// t3 − t2.
    pub back: u64,
    /// Other steps waited behind.
    pub steps: u32,
    /// Whether the main thread parked for the answer.
    pub parked: bool,
}

impl Parts {
    /// A call's parts from its post `t0`, its answer's time `t3`, the
    /// kernel thread's split and whether the main thread parked.
    #[must_use]
    pub fn of(t0: u64, t3: u64, s: &Split, parked: bool) -> Parts {
        let total = t3.saturating_sub(t0);
        // The kernel thread's marks, held inside the call's span: one
        // clock, so only a reading taken out of order could pass it.
        let t1 = s.taken_ns.clamp(t0, t3);
        let t2 = s.done_ns.clamp(t1, t3);
        let wait = t1 - t0;
        let wake = s.parked_ns.min(wait);
        let mut behind = [0; INPUTS];
        let mut left = wait - wake;
        for (b, &ns) in behind.iter_mut().zip(&s.behind_ns) {
            *b = ns.min(left);
            left -= *b;
        }
        Parts { total, wake, behind, looped: left, own: t2 - t1, back: t3 - t2, steps: s.steps, parked }
    }

    /// The time behind other steps, every input's.
    #[must_use]
    pub fn behind_all(&self) -> u64 {
        self.behind.iter().sum()
    }
}

/// The parts summed over a set of calls.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Sum {
    /// Calls.
    pub calls: u64,
    /// Their whole times.
    pub total: u64,
    /// Each part, summed.
    pub wake: u64,
    /// By input.
    pub behind: [u64; INPUTS],
    /// The loop's.
    pub looped: u64,
    /// Their own steps'.
    pub own: u64,
    /// The way back's.
    pub back: u64,
    /// Calls that waited on the kernel thread's park.
    pub woke: u64,
    /// Calls that waited behind another step.
    pub waited: u64,
    /// Calls whose main thread parked for the answer.
    pub parked: u64,
}

impl Sum {
    fn add(&mut self, p: &Parts) {
        self.calls += 1;
        self.total += p.total;
        self.wake += p.wake;
        for (a, b) in self.behind.iter_mut().zip(&p.behind) {
            *a += b;
        }
        self.looped += p.looped;
        self.own += p.own;
        self.back += p.back;
        self.woke += u64::from(p.wake > 0);
        self.waited += u64::from(p.steps > 0);
        self.parked += u64::from(p.parked);
    }

    fn pool(&mut self, o: &Sum) {
        self.calls += o.calls;
        self.total += o.total;
        self.wake += o.wake;
        for (a, b) in self.behind.iter_mut().zip(&o.behind) {
            *a += b;
        }
        self.looped += o.looped;
        self.own += o.own;
        self.back += o.back;
        self.woke += o.woke;
        self.waited += o.waited;
        self.parked += o.parked;
    }

    /// One line: the calls, then each part's sum in nanoseconds, then the
    /// counts.
    #[must_use]
    pub fn line(&self, name: &str) -> String {
        let mut s = format!(
            "split {name} calls {} total {} wake {} behind {} loop {} own {} back {} woke {} waited {} parked {} |",
            self.calls,
            self.total,
            self.wake,
            self.behind.iter().sum::<u64>(),
            self.looped,
            self.own,
            self.back,
            self.woke,
            self.waited,
            self.parked
        );
        for (n, b) in NAMES.iter().zip(&self.behind) {
            s.push_str(&format!(" {n} {b}"));
        }
        s
    }
}

/// The main thread's sums: each call's parts, summed by the hop's bucket
/// of its whole time, so the tail past any bucket can be read at the end;
/// and the slowest calls whole.
#[derive(Clone, Debug)]
pub struct Sums {
    by: Vec<Sum>,
    slow: Vec<Parts>,
}

impl Default for Sums {
    fn default() -> Self {
        Sums { by: vec![Sum::default(); Hop::BUCKETS], slow: Vec::new() }
    }
}

impl Sums {
    /// How many slowest calls are kept whole.
    pub const SLOW: usize = 10;

    /// Adds one call's parts.
    pub fn add(&mut self, p: &Parts) {
        let b = usize::try_from(p.total / Hop::WIDTH).unwrap_or(usize::MAX).min(Hop::BUCKETS - 1);
        self.by[b].add(p);
        if self.slow.len() < Sums::SLOW || self.slow.last().is_some_and(|l| p.total > l.total) {
            let at = self.slow.partition_point(|s| s.total >= p.total);
            self.slow.insert(at, *p);
            self.slow.truncate(Sums::SLOW);
        }
    }

    /// The calls whose whole time is at or past `ns`'s bucket.
    #[must_use]
    pub fn from(&self, ns: u64) -> Sum {
        let b = usize::try_from(ns / Hop::WIDTH).unwrap_or(usize::MAX).min(Hop::BUCKETS - 1);
        let mut s = Sum::default();
        for x in &self.by[b..] {
            s.pool(x);
        }
        s
    }

    /// The slowest calls, slowest first.
    #[must_use]
    pub fn slowest(&self) -> &[Parts] {
        &self.slow
    }
}

/// One slow call as a line.
#[must_use]
pub fn slow_line(p: &Parts) -> String {
    let mut s = format!(
        "slow total {} wake {} behind {} loop {} own {} back {} steps {} parked {} |",
        p.total,
        p.wake,
        p.behind_all(),
        p.looped,
        p.own,
        p.back,
        p.steps,
        u8::from(p.parked)
    );
    for (n, b) in NAMES.iter().zip(&p.behind).filter(|(_, b)| **b > 0) {
        s.push_str(&format!(" {n} {b}"));
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_calls_parts_add_up_to_its_time() {
        let s = Split { taken_ns: 150, done_ns: 170, parked_ns: 30, behind_ns: [0, 0, 0, 0, 40, 0, 0], steps: 1 };
        let p = Parts::of(100, 200, &s, true);
        assert_eq!((p.total, p.wake, p.behind_all(), p.looped, p.own, p.back), (100, 30, 20, 0, 20, 30));
        assert_eq!(p.wake + p.behind_all() + p.looped + p.own + p.back, p.total);
        // Marks out of order are held inside the span.
        let s = Split { taken_ns: 90, done_ns: 300, ..Split::default() };
        let p = Parts::of(100, 200, &s, false);
        assert_eq!((p.wake, p.looped, p.own, p.back), (0, 0, 100, 0));
    }

    #[test]
    fn the_tail_sums_the_calls_past_a_bucket() {
        let mut s = Sums::default();
        for t in [1_000, 2_000, 30_000, 60_000] {
            s.add(&Parts { total: t, own: t, ..Parts::default() });
        }
        assert_eq!(s.from(30_000).calls, 2);
        assert_eq!(s.from(30_500).calls, 1);
        assert_eq!(s.from(0).own, 93_000);
        assert_eq!(s.slowest()[0].total, 60_000);
        assert_eq!(s.slowest().len(), 4);
    }
}
