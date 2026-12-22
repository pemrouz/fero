//! Repair's timed reading (spec/HEAL.md 2.12; step G13's kernel half).
//! Node reads `votes` at every vote or pre-vote asked of every copy, and
//! `stands` and `due` at every tick of every copy, so a copy with no bad
//! batch must cost one field read there and touch no heap. A reading,
//! never a bar: every number it prints is provisional until the quiet
//! machine reads it.
//!
//! 1, 100 and 2,000 copies, each of a group of three voters, all on one
//! thread, as a shared kernel thread holds many. The cases, printed in
//! nanoseconds a call:
//! - `votes`: a vote asked of a copy with no mark;
//! - `tick`: Node's tick of a copy with no mark: `stands`, and only when
//!   it is false `due` against the time; it calls nothing;
//! - `takes`: a leader's message asked of a copy that is not unsure;
//! - `appended`: a leader's append flushed on a copy that is sure;
//! - `cut`: a leader's append that replaced entries, on a copy with no
//!   mark;
//! - `marked`: a vote asked of a copy that holds a mark;
//! - `look`: a marked copy's look at its `due`, which asks the two other
//!   voters again;
//! - `asked`: a `REPAIR` taken by a peer with no mark, which answers;
//! - `repaired`: a good `REPAIRED` taken and kept, its batch's checksum
//!   run (each copy marked again before it, untimed, and its repair row
//!   flushed after, untimed);
//! - `flushed`: a kept answer's repair row flushed, its mark cleared (each
//!   copy marked and its answer kept before it, untimed).
//!
//! The yardsticks. The first six have nothing to stand beside them but
//! the floor: one word read from each of as many blocks, each the size of
//! a `Repair`, so the memory walked is the same. `look` and `asked` stand
//! beside `wire`'s read of one `REPAIR`, as Node reads each it takes;
//! `repaired` beside `wire::batch::check` of the same batch, the one read
//! a kept answer pays; `flushed` beside the floor, read in rounds as it
//! is. Each run of a case is timed right after a run of its
//! yardstick, so a swing of the shared box moves both, and the line prints
//! the median of 5 of each and the median of the 5 ratios. Before the 5,
//! the case and the yardstick run in turn until the case's time holds
//! within 5 % from one run to the next (at most 30 runs). The calls go
//! through `black_box`, so none is worked out ahead; the loops do no
//! division. `repaired` and `flushed` run in rounds: every copy made
//! ready, untimed, then the call timed for every copy as one batch, less
//! the time two clock reads take, then every copy put back, untimed. A
//! round holds at least 64 copies, so the 1-copy line reads 64 (and says
//! so): the two clock reads stand beside 64 calls or more, never beside
//! one, as they did before G13's review.
//!
//! The faster forms tried, each timed against the form before it in turn
//! on this box, and kept, as each won:
//! - `votes` and `stands` read one field, `held`, which every input that
//!   changes the marks or the unsure mark sets again; the plain form reads
//!   the unsure mark and the marks' length. At 100 and 2,000 copies, 1.0
//!   times the floor against 1.3 to 1.5;
//! - `cut` checks for a mark in a small front the caller inlines and does
//!   its work in a function of its own: 1.0 to 1.3 times the floor,
//!   against 3.0 to 3.3 as one function;
//! - with no mark left nothing is due, so Node's tick reads `stands` alone:
//!   1.0 to 1.2 times the floor, against 1.5 with `due` read too.
//!
//! Beside each time, the room the case grew (`Repair::room`, `Fx::room`),
//! the stand-in for a heap call that tests/repair_room.rs explains; read
//! only with the `tally` feature.
//!
//! Ignored in the suite: run it alone with
//! `cargo test --release -p kernel --features tally --test repair_speed -- --ignored --nocapture`.
//!
//! As read on the cloud box, 2026-12-22, after G13's review, two runs:
//! `votes`, `tick`, `takes`, `appended`, `cut` and `marked` 0.6 to 2.2 ns,
//! 0.9 to 1.5 times the floor beside them; `look` 10 to 14 ns, 0.35 to
//! 0.48 of a `REPAIR`'s read; `asked` 4 to 6 ns, 0.14 to 0.17 of it;
//! `repaired` 22 to 25 ns, 1.14 to 1.28 times the batch's check; `flushed`
//! 6 to 7 ns, 9 to 12 times the floor in rounds; no room grown. The box
//! runs at two speeds from run to run (the batch's check 19 or 28 ns), so
//! a change is read beside the form before it, run in turn: `repaired` and
//! `flushed` searching the marks once, not twice, read 1.15 to 1.27 times
//! the check (one run 1.46) against 1.14 to 1.32, and `flushed` 6.0 to
//! 7.0 ns against 6.6 at the faster speed and 9.9 to 13.2 against 9.8 to
//! 14.5 at the slower: no gain the box can read, with one mark held, and
//! the simpler form is kept.

#![allow(clippy::print_stdout)]

use core::hint::black_box;
use core::mem::size_of;
use std::time::Instant;

use kernel::repair::{Facts, Fx, Opts, Repair, Taken};
use wire::marks::Mark;
use wire::raft_heal::{self, Head, Message, Verb};
use wire::tape::Group;

const INPUTS: u32 = 1_000_000;
/// The fewest copies a round of `rounds` times.
const ROUND: usize = 64;
/// `election.ms`.
const E: u64 = 500;
const ME: u64 = 11;
const VOTERS: [u64; 3] = [11, 22, 33];
const T0: u64 = 7_000_000;
const MARK: Mark = Mark { index: 5, term: 2 };

/// What a follower's Raft says, its commit on its leader's term.
const FOLLOWS: Facts<'static> = Facts { term: 3, lead: 22, commit: 10, commit_term: 3, flushed: 10, matches: &[] };

/// A block the size of a `Repair`, for the floor.
type Block = [u64; size_of::<Repair>() / 8];

/// The copies of one size, and what the cases read.
struct Copies {
    rs: Vec<Repair>,
    fx: Fx,
    blocks: Vec<Block>,
    /// One `REPAIR`'s bytes, one `REPAIRED`'s, and its batch's.
    ask: Vec<u8>,
    answer: Vec<u8>,
    batch: Vec<u8>,
}

fn message(verb: Verb<'_>) -> Vec<u8> {
    let head = Head { group: Group { resource: [7; 16], group: 1 }, incarnation: 1, from: 22, to: ME, term: 3 };
    let mut out = Vec::new();
    raft_heal::put(&mut out, &Message { head, verb }).unwrap();
    out
}

fn read(bytes: &[u8]) -> Message<'_> {
    raft_heal::read(bytes[0], bytes[1], &bytes[6..], wire::raft::MOST).unwrap()
}

/// `n` copies with no mark.
fn copies(n: usize) -> Copies {
    let rs = (0..n)
        .map(|_| {
            let mut r = Repair::new(ME, Opts::new(E));
            r.copies(&VOTERS, &[]);
            r
        })
        .collect();
    let mut batch = Vec::new();
    wire::batch::begin(&mut batch);
    let head = wire::batch::Head { resource: [7; 16], group: 1, term: MARK.term, base: MARK.index, time: 1_000 };
    wire::batch::seal(&mut batch, &head, 0).unwrap();
    let ask = message(Verb::Repair { index: MARK.index, term: MARK.term });
    let answer = message(Verb::Repaired { index: MARK.index, term: MARK.term, batch: &batch });
    Copies { rs, fx: Fx::new(), blocks: vec![[0; size_of::<Repair>() / 8]; n], ask, answer, batch }
}

/// Marks every copy, its ask sent and its effects emptied.
fn mark_all(c: &mut Copies) {
    for r in &mut c.rs {
        r.found(T0, MARK, &FOLLOWS, &mut c.fx);
        r.written(&mut c.fx);
    }
    c.fx.clear();
}

#[cfg(feature = "tally")]
fn room(c: &Copies) -> u64 {
    c.rs.iter().map(Repair::room).sum::<u64>() + c.fx.room()
}

#[cfg(not(feature = "tally"))]
fn room(_: &Copies) -> u64 {
    0
}

/// Tenths of a nanosecond a call.
fn tenths(nanos: u128, calls: u32) -> u128 {
    nanos * 10 / u128::from(calls)
}

/// Tenths as a number with one place.
fn shown(tenths: u128) -> String {
    format!("{}.{}", tenths / 10, tenths % 10)
}

fn median(mut v: Vec<u128>) -> u128 {
    v.sort_unstable();
    v[v.len() / 2]
}

/// Calls `each` with every copy in turn, `INPUTS` calls in all; the
/// effects emptied each time round. No division: one counter.
#[inline]
fn round_all(c: &mut Copies, mut each: impl FnMut(&mut Copies, usize)) -> u128 {
    let n = c.rs.len();
    let start = Instant::now();
    let mut k = 0;
    for _ in 0..INPUTS {
        each(c, k);
        k += 1;
        if k == n {
            k = 0;
            c.fx.clear();
        }
    }
    tenths(start.elapsed().as_nanos(), INPUTS)
}

/// The time two clock reads take with nothing between them.
fn floor() -> u128 {
    let start = Instant::now();
    black_box(start.elapsed().as_nanos())
}

/// Rounds of: `ready` for every copy, untimed; `call` for every copy,
/// timed as one batch, less the clock's own time; `after` for every copy,
/// untimed. About `INPUTS` calls in all.
fn rounds(
    c: &mut Copies,
    ready: impl Fn(&mut Copies, usize),
    call: impl Fn(&mut Copies, usize),
    after: impl Fn(&mut Copies, usize),
) -> u128 {
    let n = u32::try_from(c.rs.len()).unwrap();
    let count = (INPUTS / n).max(1);
    let mut nanos = 0;
    for _ in 0..count {
        for k in 0..c.rs.len() {
            ready(c, k);
        }
        c.fx.clear();
        let start = Instant::now();
        for k in 0..c.rs.len() {
            call(c, k);
        }
        nanos += start.elapsed().as_nanos().saturating_sub(floor());
        for k in 0..c.rs.len() {
            after(c, k);
        }
        c.fx.clear();
    }
    tenths(nanos, count * n)
}

fn votes_case(c: &mut Copies) -> u128 {
    round_all(c, |c, k| {
        black_box(black_box(&c.rs[k]).votes());
    })
}

fn tick_case(c: &mut Copies) -> u128 {
    let mut called = 0u32;
    let took = round_all(c, |c, k| {
        let r = black_box(&c.rs[k]);
        if !r.stands() && black_box(T0) >= r.due() {
            called += 1;
        }
    });
    assert_eq!(called, 0, "a copy with no mark was called");
    took
}

fn appended_case(c: &mut Copies) -> u128 {
    round_all(c, |c, k| c.rs[k].appended(black_box(&FOLLOWS), &mut c.fx))
}

fn cut_case(c: &mut Copies) -> u128 {
    round_all(c, |c, k| c.rs[k].cut(black_box(4), &mut c.fx))
}

fn look_case(c: &mut Copies) -> u128 {
    round_all(c, |c, k| {
        let due = c.rs[k].due();
        c.rs[k].look(black_box(due), &FOLLOWS, &mut c.fx);
    })
}

fn asked_case(c: &mut Copies) -> u128 {
    let ask = c.ask.clone();
    let m = read(&ask);
    round_all(c, |c, k| c.rs[k].asked(black_box(&m), Some(MARK.term), 10, &mut c.fx))
}

fn takes_case(c: &mut Copies) -> u128 {
    round_all(c, |c, k| {
        black_box(black_box(&c.rs[k]).takes(black_box(3)));
    })
}

fn repaired_case(c: &mut Copies) -> u128 {
    let answer = c.answer.clone();
    let m = read(&answer);
    rounds(
        c,
        |c, k| {
            c.rs[k].found(T0, MARK, &FOLLOWS, &mut c.fx);
            c.rs[k].written(&mut c.fx);
        },
        |c, k| {
            let got = c.rs[k].repaired(black_box(&m), &mut c.fx);
            debug_assert_eq!(got, Taken::Keep(MARK));
            black_box(got);
        },
        |c, k| {
            let _ = c.rs[k].flushed(MARK, &mut c.fx);
            c.rs[k].written(&mut c.fx);
        },
    )
}

fn flushed_case(c: &mut Copies) -> u128 {
    let answer = c.answer.clone();
    let m = read(&answer);
    rounds(
        c,
        |c, k| {
            c.rs[k].found(T0, MARK, &FOLLOWS, &mut c.fx);
            c.rs[k].written(&mut c.fx);
            let got = c.rs[k].repaired(&m, &mut c.fx);
            debug_assert_eq!(got, Taken::Keep(MARK));
        },
        |c, k| {
            black_box(c.rs[k].flushed(black_box(MARK), &mut c.fx));
        },
        |c, k| c.rs[k].written(&mut c.fx),
    )
}

/// The floor: one word of each block.
fn word(c: &mut Copies, _: bool) -> u128 {
    round_all(c, |c, k| {
        black_box(black_box(&c.blocks[k])[1]);
    })
}

/// The floor in rounds, as `flushed` is timed: one word of each block.
fn word_rounds(c: &mut Copies, _: bool) -> u128 {
    rounds(
        c,
        |_, _| {},
        |c, k| {
            black_box(black_box(&c.blocks[k])[1]);
        },
        |_, _| {},
    )
}

/// `wire`'s read of one `REPAIR`.
fn ask_read(c: &mut Copies, _: bool) -> u128 {
    round_all(c, |c, _| {
        black_box(read(black_box(&c.ask)));
    })
}

/// `wire::batch::check` of the batch, in rounds as `repaired` is timed.
fn check(c: &mut Copies, _: bool) -> u128 {
    rounds(
        c,
        |_, _| {},
        |c, _| {
            black_box(wire::batch::check(black_box(&c.batch))).unwrap();
        },
        |_, _| {},
    )
}

type Case = fn(&mut Copies) -> u128;
type Yard = fn(&mut Copies, bool) -> u128;

/// What one case read: its median, its yardstick's, the median ratio in
/// hundredths, the warm runs it took and the room the timed runs grew.
struct Read {
    case: u128,
    yard: u128,
    ratio: u128,
    warmed: u32,
    grew: u64,
}

fn time(c: &mut Copies, case: Case, yard: Yard) -> Read {
    let mut last = u128::MAX;
    let mut warmed = 0;
    while warmed < 30 {
        black_box(yard(c, false));
        let took = case(c);
        warmed += 1;
        if warmed >= 3 && took.abs_diff(last) * 20 <= last {
            break;
        }
        last = took;
    }
    let before = room(c);
    let (mut cases, mut yards, mut ratios) = (Vec::new(), Vec::new(), Vec::new());
    for _ in 0..5 {
        let y = yard(c, false).max(1);
        let took = case(c);
        cases.push(took);
        yards.push(y);
        ratios.push(took * 100 / y);
    }
    let grew = room(c) - before;
    Read { case: median(cases), yard: median(yards), ratio: median(ratios), warmed, grew }
}

#[test]
#[ignore = "a timed reading: run it alone, in release"]
fn repair_speed() {
    // Name, case, yardstick, its name, marked first, timed in rounds.
    let cases: [(&str, Case, Yard, &str, bool, bool); 10] = [
        ("votes", votes_case, word, "word", false, false),
        ("tick", tick_case, word, "word", false, false),
        ("takes", takes_case, word, "word", false, false),
        ("appended", appended_case, word, "word", false, false),
        ("cut", cut_case, word, "word", false, false),
        ("marked", votes_case, word, "word", true, false),
        ("look", look_case, ask_read, "read REPAIR", true, false),
        ("asked", asked_case, ask_read, "read REPAIR", false, false),
        ("repaired", repaired_case, check, "batch check", false, true),
        ("flushed", flushed_case, word_rounds, "word", false, true),
    ];
    println!("repair_speed: ns a call (yardstick), the median ratio, warm runs, room grown in bytes");
    for n in [1, 100, 2_000] {
        for &(name, case, yard, yname, marked, in_rounds) in &cases {
            // A round times at least `ROUND` copies, so two clock reads
            // stand beside many calls, never one.
            let size = if in_rounds { n.max(ROUND) } else { n };
            let mut c = copies(size);
            if marked {
                mark_all(&mut c);
            }
            let r = time(&mut c, case, yard);
            println!(
                "{size:>5} {name:<9} {:>6} ns ({yname} {:>6} ns) x{}.{:02}  warm {:>2}  room +{}",
                shown(r.case),
                shown(r.yard),
                r.ratio / 100,
                r.ratio % 100,
                r.warmed,
                r.grew
            );
        }
    }
}
