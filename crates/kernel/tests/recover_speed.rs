//! The recover command's timed reading (spec/HEAL.md 2.15). Node asks a
//! copy's fence of every Raft frame the copy takes, and a server checks the
//! incarnation of every resource check, so the copy's own incarnation and
//! a first contact must cost one compare and touch no heap. A recovery runs
//! once an operator's call; its pick and listing must be linear in the runs
//! the answers carry. A reading, never a bar: every number it prints is
//! provisional until the quiet machine reads it.
//!
//! The fence and the check on 1, 100 and 2,000 copies, all on one thread,
//! printed in nanoseconds a call:
//! - `frame`: a Raft frame of the copy's own incarnation;
//! - `check`: a resource check naming the server's home incarnation.
//!
//! Their yardstick is the floor: one word of each of as many blocks, each
//! the size of a `Fence`, compared with the incarnation, so the memory
//! walked is the same.
//!
//! A recovery of five voters, each answering a log of 1,000, 100,000 or
//! 1,000,000 entries, made, every answer taken, and its outcome given (the
//! restart, so the listing and the config both), printed in microseconds a
//! recovery:
//! - `terms`: the entries in eight terms, each copy with one term of its
//!   own past the commit at half, so the listing names four spans;
//! - `own`: each entry its own term, the copies agreeing to the commit at
//!   half and each with entries of its own past it, terms no other copy
//!   holds, so the listing names two entries for each entry of a log;
//! - `agreed`: each entry its own term, every copy holding the same log
//!   but committing none of it, so each agreement is searched across the
//!   whole log and nothing is listed.
//!
//! Their yardstick is the least a recovery does with its answers: the five
//! logs' runs copied into a new list and each run's term read.
//!
//! Each run of a case is timed right after a run of its yardstick, so a
//! swing of the shared box moves both, and the line prints the median of 5
//! of each and the median of the 5 ratios. Before the 5, the case and the
//! yardstick run in turn until the case's time holds within 5 % from one
//! run to the next (at most 30 runs, 10 for a recovery). The inputs go
//! through `black_box`, so none is worked out ahead.
//!
//! Beside each time, the room the case's effects grew (`Fx::room`), the
//! stand-in for a heap call that tests/recover_room.rs explains; read only
//! with the `tally` feature. A `Recover` is made once a recovery, so its
//! own room is the recovery's and is not counted: 16 bytes a run its
//! answers carry (80 MB for five logs of 1,000,000 runs), and the listing
//! 32 bytes a span (64 MB for `own`'s 2,000,000).
//!
//! The faster forms tried, each timed against the form before it in turn,
//! A B B A, on this box:
//! - kept: the listing merged from each copy's runs, which rise in term,
//!   the least span first, in place of every span pushed into a list and
//!   sorted. On `own`, 9.9 times the copy twice against 15.6 and 22.1 at
//!   1,000 entries; 4.5 and 4.6 against 13.5 and 13.7 at 100,000; 2.1
//!   twice against 6.6 and 6.7 at 1,000,000;
//! - not kept: each agreement found by a walk of both logs' runs, in place
//!   of a search over the indices both show. On `agreed`, 1.64 and 1.68
//!   times the copy against 1.14 and 1.16 at 1,000,000, and 2.4 and 2.6
//!   against 1.1 and 1.3 at 100,000; it won less than a microsecond on
//!   `terms`.
//!
//! Ignored in the suite: run it alone with
//! `cargo test --release -p kernel --features tally --test recover_speed -- --ignored --nocapture`.
//!
//! As read on the cloud box, three runs: `frame` and `check` 0.9 to 1.6
//! ns, 0.76 to 1.44 times the compare (most 0.9 to 1.1). A recovery of five copies of
//! 1,000,000 entries: `terms` 1.2 to 1.8 us; `own` 69 to 104 ms, 2.1 to
//! 2.5 times the copy; `agreed` 39 to 46 ms, 1.13 to 1.16 times. Past the
//! copy, `own` costs 5.3, 6.0 and 7.3 ns a run at 1,000, 100,000 and
//! 1,000,000 entries, so the pick and the listing are linear in the runs;
//! the copy's own cost a run rises with the size (0.7, 1.7 and 6.6 ns), a
//! new list of 80 MB touched for the first time. No room grown in the
//! effects.

#![allow(clippy::print_stdout)]

use core::hint::black_box;
use core::mem::size_of;

use kernel::recover::{check, Check, Fence, Frame, Fx, Log, Outcome, Recover, Run, NEVER};

#[path = "common/timing.rs"]
mod timing;
use timing::{places, round_all, shown, time, timed, Many, Warm, WARM};

/// `election.ms`.
const E: u64 = 500;
const T0: u64 = 7_000_000;
/// The copies' incarnation, and the server's home incarnation.
const INC: u64 = 3;
const VOTERS: [u64; 5] = [11, 22, 33, 44, 55];
/// A recovery's warming: each run is a whole recovery.
const SLOW: Warm = (3, 10);

/// A block the size of a `Fence`, for the floor.
type Block = [u64; size_of::<Fence>() / 8];

/// The fences of one size.
struct Fences {
    fences: Vec<Fence>,
    blocks: Vec<Block>,
}

impl Many for Fences {
    const INPUTS: u32 = 1_000_000;
    fn copies(&self) -> usize {
        self.fences.len()
    }
    fn clear(&mut self) {}
}

fn fences(n: usize) -> Fences {
    Fences { fences: vec![Fence::new(INC); n], blocks: vec![[INC; size_of::<Fence>() / 8]; n] }
}

fn frame_case(c: &mut Fences) -> u128 {
    let mut other = 0u32;
    let took = round_all(c, |c, k| {
        if c.fences[k].frame(black_box(INC)) != Frame::Keep {
            other += 1;
        }
    });
    assert_eq!(other, 0, "a frame of the copy's own incarnation was not kept");
    took
}

fn check_case(c: &mut Fences) -> u128 {
    let mut other = 0u32;
    let took = round_all(c, |c, k| {
        if check(black_box(INC), black_box(c.blocks[k][0])) != Check::Pass {
            other += 1;
        }
    });
    assert_eq!(other, 0, "a check of the home incarnation did not pass");
    took
}

/// The floor: one word of each block, compared.
fn compare(c: &mut Fences) -> u128 {
    let mut other = 0u32;
    let took = round_all(c, |c, k| {
        if black_box(&c.blocks[k])[0] != black_box(INC) {
            other += 1;
        }
    });
    assert_eq!(other, 0);
    took
}

/// One copy's answer: its term, commit and last index, and its runs.
struct Answer {
    term: u64,
    commit: u64,
    last: u64,
    runs: Vec<Run>,
}

/// The five answers of one shape, and the effects' buffers.
struct World {
    answers: Vec<Answer>,
    fx: Fx,
    /// What the listing must name, as a count of spans.
    lost: usize,
}

#[derive(Clone, Copy)]
enum Shape {
    Terms,
    Own,
    Agreed,
}

/// Five answers of `n` entries each, of `shape`.
fn world(shape: Shape, n: u64) -> World {
    let half = n / 2;
    let answers = (0..5)
        .map(|k: u64| {
            let runs: Vec<Run> = match shape {
                // Seven shared terms to the commit at half, then one of the
                // copy's own.
                Shape::Terms => {
                    let mut runs: Vec<Run> = (0..7).map(|t| Run { first: 1 + t * half / 7, term: t + 1 }).collect();
                    runs.push(Run { first: half + 1, term: 8 + k });
                    runs
                }
                // Each entry its own term: the shared ones to half, then
                // each copy's own, rising, no two copies' the same.
                Shape::Own => (1..=n)
                    .map(|i| Run { first: i, term: if i <= half { i } else { half + (i - half) * 5 + k } })
                    .collect(),
                Shape::Agreed => (1..=n).map(|i| Run { first: i, term: i }).collect(),
            };
            let term = runs.last().map_or(0, |r| r.term);
            let commit = if matches!(shape, Shape::Agreed) { 0 } else { half };
            Answer { term, commit, last: n, runs }
        })
        .collect();
    let lost = match shape {
        Shape::Terms => 4,
        Shape::Own => usize::try_from(4 * (n - half)).unwrap(),
        Shape::Agreed => 0,
    };
    World { answers, fx: Fx::new(), lost }
}

/// One recovery: made, every answer taken, the outcome given.
fn recover_case(w: &mut World) -> u128 {
    let took = timed(1, |_| {
        let mut r = Recover::new(3, INC, &VOTERS, &[], E, false, T0);
        for (a, &v) in w.answers.iter().zip(&VOTERS) {
            let log = Log { term: a.term, commit: a.commit, last: a.last, runs: &a.runs };
            black_box(r.answered(black_box(v), &log));
        }
        let got = r.look(black_box(T0 + 1), &[NEVER; 5], &mut w.fx);
        assert_eq!(got, Outcome::Restart);
        black_box(&w.fx);
    });
    assert_eq!(w.fx.lost.len(), w.lost, "the listing's spans");
    took
}

/// The yardstick: the five logs' runs copied into a new list, and each
/// run's term read.
fn copy_runs(w: &mut World) -> u128 {
    timed(1, |_| {
        let mut all = Vec::new();
        for a in &w.answers {
            all.extend_from_slice(black_box(&a.runs));
        }
        let mut sum = 0u64;
        for r in &all {
            sum = sum.wrapping_add(r.term);
        }
        black_box(sum);
    })
}

#[cfg(feature = "tally")]
fn room(w: &World) -> u64 {
    w.fx.room()
}

#[cfg(not(feature = "tally"))]
fn room(_: &World) -> u64 {
    0
}

/// A case or a yardstick on the fences: tenths of a nanosecond a call.
type FenceCase = fn(&mut Fences) -> u128;

#[test]
#[ignore = "a timed reading: run it alone, in release"]
fn recover_speed() {
    let cases: [(&str, FenceCase); 2] = [("frame", frame_case), ("check", check_case)];
    println!("recover_speed: ns a call (yardstick), the median ratio, warm runs");
    for n in [1, 100, 2_000] {
        for &(name, case) in &cases {
            let mut c = fences(n);
            let r = time(&mut c, WARM, |_| 0, case, compare);
            println!(
                "{n:>5} {name:<6} {:>6} ns (compare {:>6} ns) x{}  warm {:>2}",
                shown(r.case),
                shown(r.yard),
                places(r.ratio),
                r.warmed
            );
        }
    }
    println!("recover_speed: us a recovery of five copies (copy the runs), the median ratio, warm runs, room grown");
    for n in [1_000, 100_000, 1_000_000] {
        for (name, shape) in [("terms", Shape::Terms), ("own", Shape::Own), ("agreed", Shape::Agreed)] {
            let mut w = world(shape, n);
            let r = time(&mut w, SLOW, room, recover_case, copy_runs);
            // Tenths of a nanosecond, shown as microseconds.
            println!(
                "{n:>9} {name:<6} {:>10} us (copy {:>9} us) x{}  warm {:>2}  room +{}",
                shown(r.case / 1_000),
                shown(r.yard / 1_000),
                places(r.ratio),
                r.warmed,
                r.grew
            );
        }
    }
}
