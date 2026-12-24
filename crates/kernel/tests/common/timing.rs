//! How a timed reading times and tells: a case and its yardstick run in
//! turn until the case's time holds, then five rounds of both, and the
//! medians. Each reading keeps its cases and its printed line, and says at
//! its head how to run it; no gate runs one.
//!
//! A time is in tenths of a nanosecond an input, a ratio in hundredths, so
//! no float is worked with. The cases are generic where a round calls them,
//! and each call is a whole run of its inputs, so sharing the loops here
//! costs a reading nothing it would show.

#![allow(dead_code)]

use core::hint::black_box;
use std::time::Instant;

/// The median of a list.
pub fn median(mut v: Vec<u128>) -> u128 {
    v.sort_unstable();
    v[v.len() / 2]
}

/// The same, of a reading that keeps its times as floats.
pub fn median_float(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}

/// Tenths as a number with one place.
pub fn shown(tenths: u128) -> String {
    format!("{}.{}", tenths / 10, tenths % 10)
}

/// Hundredths as a number with two places.
pub fn places(hundredths: u128) -> String {
    format!("{}.{:02}", hundredths / 100, hundredths % 100)
}

/// Tenths of a nanosecond an input, of `inputs` in `nanos`.
pub fn tenths(nanos: u128, inputs: impl Into<u128>) -> u128 {
    nanos * 10 / inputs.into()
}

/// One timed run of `inputs` inputs of `f`.
pub fn timed(inputs: u32, mut f: impl FnMut(u32)) -> u128 {
    let start = Instant::now();
    for k in 0..inputs {
        f(k);
    }
    tenths(start.elapsed().as_nanos(), inputs)
}

/// How many runs warm a case: the fewest, and the most.
pub type Warm = (u32, u32);

/// The warming of most readings.
pub const WARM: Warm = (3, 30);

/// Warms each case with its yardstick before it, in turn, until each
/// case's time holds within 5 % from one run to the next, at least `runs`'
/// first and at most its second; gives the runs made.
fn warm<W>(
    w: &mut W,
    runs: Warm,
    cases: &mut [&mut dyn FnMut(&mut W) -> u128],
    yard: &mut dyn FnMut(&mut W) -> u128,
) -> u32 {
    let mut last = vec![u128::MAX; cases.len()];
    let mut warmed = 0;
    while warmed < runs.1 {
        let mut held = true;
        for (case, last) in cases.iter_mut().zip(&mut last) {
            black_box(yard(w));
            let took = case(w);
            held &= took.abs_diff(*last).saturating_mul(20) <= *last;
            *last = took;
        }
        warmed += 1;
        if warmed >= runs.0 && held {
            break;
        }
    }
    warmed
}

/// What a case read: its median time, its yardstick's, the median of the
/// rounds' ratios, the warming runs it took, and the room its world grew by
/// in the five rounds.
pub struct Read {
    pub case: u128,
    pub yard: u128,
    pub ratio: u128,
    pub warmed: u32,
    pub grew: u64,
}

/// The rounds of one case.
#[derive(Default)]
struct Rounds {
    cases: Vec<u128>,
    yards: Vec<u128>,
    ratios: Vec<u128>,
}

impl Rounds {
    /// One round: the yardstick, then the case right after it, so a swing
    /// of the box moves both.
    fn run<W>(&mut self, w: &mut W, case: &mut impl FnMut(&mut W) -> u128, yard: &mut impl FnMut(&mut W) -> u128) {
        let y = yard(w).max(1);
        let took = case(w);
        self.cases.push(took);
        self.yards.push(y);
        self.ratios.push(took * 100 / y);
    }

    fn read(self, warmed: u32, grew: u64) -> Read {
        Read { case: median(self.cases), yard: median(self.yards), ratio: median(self.ratios), warmed, grew }
    }
}

/// `case` on the world `w`, warmed, then five rounds of its yardstick and
/// it. `room` says how much room the world holds.
pub fn time<W>(
    w: &mut W,
    runs: Warm,
    room: impl Fn(&W) -> u64,
    mut case: impl FnMut(&mut W) -> u128,
    mut yard: impl FnMut(&mut W) -> u128,
) -> Read {
    let warmed = warm(w, runs, &mut [&mut case], &mut yard);
    let before = room(w);
    let mut rounds = Rounds::default();
    for _ in 0..5 {
        rounds.run(w, &mut case, &mut yard);
    }
    let grew = room(w) - before;
    rounds.read(warmed, grew)
}

/// The same, of a case and a yardstick that hold what they run on.
pub fn time_alone(runs: Warm, mut case: impl FnMut() -> u128, mut yard: impl FnMut() -> u128) -> Read {
    time(&mut (), runs, |()| 0, |()| case(), |()| yard())
}

/// Two forms of one case, warmed together, then five rounds, each form's
/// run right after a run of its yardstick. The order changes every round
/// (`a` first in rounds 1, 3 and 5), so neither form is always the one that
/// runs on a warmer cache.
pub fn pair(
    runs: Warm,
    mut a: impl FnMut() -> u128,
    mut b: impl FnMut() -> u128,
    mut yard: impl FnMut() -> u128,
) -> [Read; 2] {
    let (mut a, mut b, mut yard) = (|(): &mut ()| a(), |(): &mut ()| b(), |(): &mut ()| yard());
    let warmed = warm(&mut (), runs, &mut [&mut a, &mut b], &mut yard);
    let (mut of_a, mut of_b) = (Rounds::default(), Rounds::default());
    for round in 0..5 {
        for turn in 0..2 {
            if (round + turn) % 2 == 0 {
                of_a.run(&mut (), &mut a, &mut yard);
            } else {
                of_b.run(&mut (), &mut b, &mut yard);
            }
        }
    }
    [of_a.read(warmed, 0), of_b.read(warmed, 0)]
}

/// A world of many copies, which a reading calls in turn.
pub trait Many {
    /// The calls a run makes.
    const INPUTS: u32;
    fn copies(&self) -> usize;
    /// Empties what the calls gave.
    fn clear(&mut self);
    /// What a run does each time it has gone round every copy, timed.
    fn round(&mut self) {}
}

/// Calls `each` with every copy in turn, [`Many::INPUTS`] calls in all. No
/// division: one counter.
#[inline]
pub fn round_all<W: Many>(w: &mut W, mut each: impl FnMut(&mut W, usize)) -> u128 {
    let n = w.copies();
    let start = Instant::now();
    let mut k = 0;
    for _ in 0..W::INPUTS {
        each(w, k);
        k += 1;
        if k == n {
            k = 0;
            w.round();
        }
    }
    tenths(start.elapsed().as_nanos(), W::INPUTS)
}

/// The time two clock reads take with nothing between them, in
/// nanoseconds.
pub fn floor() -> u128 {
    let start = Instant::now();
    black_box(start.elapsed().as_nanos())
}

/// Rounds of: `ready` for every copy, untimed; then `call` for every copy,
/// timed as one batch, less the clock's own time; then `after` for every
/// copy, untimed. About [`Many::INPUTS`] calls in all.
pub fn rounds<W: Many>(
    w: &mut W,
    ready: impl Fn(&mut W, usize),
    call: impl Fn(&mut W, usize),
    after: impl Fn(&mut W, usize),
) -> u128 {
    let n = u32::try_from(w.copies()).unwrap();
    let count = (W::INPUTS / n).max(1);
    let mut nanos = 0;
    for _ in 0..count {
        for k in 0..w.copies() {
            ready(w, k);
        }
        w.clear();
        let start = Instant::now();
        for k in 0..w.copies() {
            call(w, k);
        }
        let took = start.elapsed().as_nanos();
        nanos += took.saturating_sub(floor());
        w.clear();
        for k in 0..w.copies() {
            after(w, k);
        }
        w.clear();
    }
    tenths(nanos, count * n)
}
