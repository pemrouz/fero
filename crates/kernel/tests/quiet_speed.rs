//! Quiet groups' timed reading (spec/HEAL.md 2.9, PERF-12; step G11's
//! kernel half). A reading, never a bar: every number it prints is
//! provisional until the quiet machine reads it.
//!
//! 1, 100 and 2,000 groups, each a copy that leads a group of three voters
//! (the costlier side: a leader's go-quiet says "quiet at" to each voter,
//! and its wake names the voters heard), all on one thread, as one thread
//! would hold them under `Threads::One`; with a thread a group, each holds
//! one. The cases, printed in nanoseconds a call:
//! - `tick`: an awake leader's tick with a read index in flight, so it
//!   stays awake: what each Raft tick of a busy group adds;
//! - `follower`: an awake follower's tick;
//! - `skip`: a quiet copy's tick, which Node skips: it reads `ticks`, and
//!   `due` against the time, and calls nothing;
//! - `look`: a quiet leader's look at its `due` with a majority heard, so
//!   it stays quiet and says when it next looks;
//! - `quiet`: the tick that makes an awake leader quiet;
//! - `wake`: a write that wakes a quiet leader.
//!
//! `quiet` and `wake` change a copy's state, so each runs in rounds: every
//! group is made ready (untimed), then the call is timed once for every
//! group, as one batch, and the time two clock reads take with nothing
//! between them, read in the same round, is taken off. At 1 group a batch
//! is one call and the clock's own time is most of what is read, so those
//! two lines are rough. The other cases go round every group, 1,000,000
//! calls a run, with no clock read inside.
//!
//! The yardstick: `wire`'s read of one `QUIET` ("quiet at i", as Node
//! reads each it takes), timed the same way as the case beside it. Each
//! run of a case is timed right after a run of its yardstick, so a swing
//! of the shared box moves both, and the line prints the median of 5 of
//! each and the median of the 5 ratios. Before the 5, the case and the
//! yardstick run in turn until the case's time holds within 5 % from one
//! run to the next (at most 30 runs). The calls go through `black_box`, so
//! none is worked out ahead; the loops do no division.
//!
//! Beside each time, the room the case grew: the copies' (`Quiet::room`)
//! and the effects' (`Fx::room`), the stand-in for a heap call that
//! `tests/quiet_room.rs` explains; read only with the `tally` feature.
//!
//! The last line times two threads that wake each other in turn, each
//! parked between: a round is two wakes, and half a round is what a quiet
//! group's look costs when its thread must wake for it, under the reading
//! that counts the whole process (HEAL 2.9, "What a quiet copy costs").
//!
//! Ignored in the suite: run it alone with
//! `cargo test --release -p kernel --features tally --test quiet_speed -- --ignored --nocapture`.

#![allow(clippy::print_stdout)]

use core::hint::black_box;
use std::time::Instant;

use kernel::quiet::{Facts, Fx, Quiet};
use wire::raft_heal::{self, Head, Message, Quiet as Said, Verb};
use wire::tape::Group;

const INPUTS: u32 = 1_000_000;
/// `election.ms`.
const E: u64 = 500;
const ME: u64 = 11;
const VOTERS: [u64; 2] = [22, 33];
const MATCHES: [u64; 2] = [10, 10];

/// What a leader's Raft says: it leads, its log committed at 10.
const LEADS: Facts<'static> =
    Facts { term: 3, lead: ME, commit: 10, last: 10, last_term: 3, busy: false, matches: &MATCHES };
/// The same, with a read index in flight.
const BUSY: Facts<'static> =
    Facts { term: 3, lead: ME, commit: 10, last: 10, last_term: 3, busy: true, matches: &MATCHES };
/// What a follower's Raft says.
const FOLLOWS: Facts<'static> =
    Facts { term: 3, lead: 22, commit: 10, last: 10, last_term: 3, busy: false, matches: &MATCHES };

/// The groups of one size.
struct Groups {
    qs: Vec<Quiet>,
    /// Each group's voters' ping times.
    pings: Vec<[Option<u64>; 2]>,
    fx: Fx,
    now: u64,
    /// One `QUIET`'s bytes: the yardstick's.
    said: Vec<u8>,
}

fn groups(n: u32) -> Groups {
    let now = 7_000_000;
    let qs = (0..n)
        .map(|_| {
            let mut q = Quiet::new(ME, E);
            q.voters(&VOTERS);
            q
        })
        .collect();
    let mut said = Vec::new();
    let head = Head { group: Group { resource: [7; 16], group: 1 }, incarnation: 1, from: ME, to: 22, term: 3 };
    raft_heal::put(&mut said, &Message { head, verb: Verb::Quiet(Said::At(10)) }).unwrap();
    Groups { qs, pings: (0..n).map(|_| [Some(now - 10), Some(now - 20)]).collect(), fx: Fx::new(), now, said }
}

#[cfg(feature = "tally")]
fn room(g: &Groups) -> u64 {
    g.qs.iter().map(Quiet::room).sum::<u64>() + g.fx.room()
}

#[cfg(not(feature = "tally"))]
fn room(_: &Groups) -> u64 {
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

/// The median of a list.
fn median(mut v: Vec<u128>) -> u128 {
    v.sort_unstable();
    v[v.len() / 2]
}

/// Calls `each` with every group in turn, `INPUTS` calls in all. No
/// division: one counter.
#[inline]
fn round_all(g: &mut Groups, mut each: impl FnMut(&mut Groups, usize)) -> u128 {
    let n = g.qs.len();
    let start = Instant::now();
    let mut k = 0;
    for _ in 0..INPUTS {
        each(g, k);
        k += 1;
        if k == n {
            k = 0;
        }
    }
    tenths(start.elapsed().as_nanos(), INPUTS)
}

/// The time two clock reads take with nothing between them, in
/// nanoseconds.
fn floor() -> u128 {
    let start = Instant::now();
    black_box(start.elapsed().as_nanos())
}

/// Rounds of: `ready` for every group, untimed; then `call` for every
/// group, timed as one batch, less the clock's own time; then `after` for
/// every group, untimed. About `INPUTS` calls in all.
fn rounds(
    g: &mut Groups,
    ready: impl Fn(&mut Groups, usize),
    call: impl Fn(&mut Groups, usize),
    after: impl Fn(&mut Groups, usize),
) -> u128 {
    let n = u32::try_from(g.qs.len()).unwrap();
    let count = (INPUTS / n).max(1);
    let mut nanos = 0;
    for _ in 0..count {
        for k in 0..g.qs.len() {
            ready(g, k);
        }
        g.fx.clear();
        let start = Instant::now();
        for k in 0..g.qs.len() {
            call(g, k);
        }
        let took = start.elapsed().as_nanos();
        nanos += took.saturating_sub(floor());
        g.fx.clear();
        for k in 0..g.qs.len() {
            after(g, k);
        }
        g.fx.clear();
    }
    tenths(nanos, count * n)
}

fn tick_case(g: &mut Groups) -> u128 {
    round_all(g, |g, k| {
        let now = g.now;
        g.qs[k].tick(now, black_box(&BUSY), &g.pings[k], &mut g.fx);
    })
}

fn follower_case(g: &mut Groups) -> u128 {
    round_all(g, |g, k| {
        let now = g.now;
        g.qs[k].tick(now, black_box(&FOLLOWS), &g.pings[k], &mut g.fx);
    })
}

/// Makes every group quiet: two idle ticks.
fn all_quiet(g: &mut Groups) {
    for k in 0..g.qs.len() {
        let now = g.now;
        g.qs[k].tick(now, &LEADS, &g.pings[k], &mut g.fx);
        g.qs[k].tick(now, &LEADS, &g.pings[k], &mut g.fx);
        assert!(!g.qs[k].ticks(), "a group went quiet");
    }
    g.fx.clear();
}

/// Wakes every group.
fn all_awake(g: &mut Groups) {
    for k in 0..g.qs.len() {
        let now = g.now;
        g.qs[k].write(now, &g.pings[k], &mut g.fx);
    }
    g.fx.clear();
}

fn skip_case(g: &mut Groups) -> u128 {
    let mut called = 0u32;
    let took = round_all(g, |g, k| {
        let q = black_box(&g.qs[k]);
        if q.ticks() || g.now >= q.due() {
            called += 1;
        }
    });
    assert_eq!(called, 0, "a quiet group was called");
    took
}

fn look_case(g: &mut Groups) -> u128 {
    round_all(g, |g, k| {
        let now = g.now;
        g.qs[k].look(black_box(now), &g.pings[k], &mut g.fx);
    })
}

fn quiet_case(g: &mut Groups) -> u128 {
    rounds(
        g,
        |g, k| {
            let now = g.now;
            g.qs[k].tick(now, &LEADS, &g.pings[k], &mut g.fx);
        },
        |g, k| {
            let now = g.now;
            g.qs[k].tick(now, black_box(&LEADS), &g.pings[k], &mut g.fx);
        },
        |g, k| {
            let now = g.now;
            g.qs[k].write(now, &g.pings[k], &mut g.fx);
        },
    )
}

fn wake_case(g: &mut Groups) -> u128 {
    rounds(
        g,
        |g, k| {
            let now = g.now;
            g.qs[k].tick(now, &LEADS, &g.pings[k], &mut g.fx);
            g.qs[k].tick(now, &LEADS, &g.pings[k], &mut g.fx);
        },
        |g, k| {
            let now = g.now;
            g.qs[k].write(black_box(now), &g.pings[k], &mut g.fx);
        },
        |_, _| {},
    )
}

/// The yardstick, as the case beside it is timed: a `QUIET` read once a
/// call, in a loop or in rounds.
fn yard(g: &mut Groups, batched: bool) -> u128 {
    let read = |g: &Groups| {
        let b = black_box(&g.said);
        black_box(raft_heal::read(b[0], b[1], &b[6..], wire::raft::MOST).unwrap());
    };
    if batched {
        rounds(g, |_, _| {}, |g, _| read(g), |_, _| {})
    } else {
        round_all(g, |g, _| read(g))
    }
}

/// A case: it runs on warm groups and gives tenths of a nanosecond a call.
type Case = fn(&mut Groups) -> u128;

/// What one case read: its median time, the yardstick's median beside it,
/// the median of the runs' ratios in hundredths, the warm runs it took and
/// the room the timed runs grew.
struct Read {
    case: u128,
    yard: u128,
    ratio: u128,
    warmed: u32,
    grew: u64,
}

/// `case` on warm groups: runs of it and of the yardstick in turn until
/// the case holds within 5 %, then 5 timed pairs.
fn time(g: &mut Groups, case: Case, batched: bool) -> Read {
    let mut last = u128::MAX;
    let mut warmed = 0;
    while warmed < 30 {
        black_box(yard(g, batched));
        let took = case(g);
        warmed += 1;
        if warmed >= 3 && took.abs_diff(last) * 20 <= last {
            break;
        }
        last = took;
    }
    let before = room(g);
    let (mut cases, mut yards, mut ratios) = (Vec::new(), Vec::new(), Vec::new());
    for _ in 0..5 {
        let y = yard(g, batched).max(1);
        let took = case(g);
        cases.push(took);
        yards.push(y);
        ratios.push(took * 100 / y);
    }
    let grew = room(g) - before;
    Read { case: median(cases), yard: median(yards), ratio: median(ratios), warmed, grew }
}

/// Two threads that wake each other in turn through channels, each parked
/// between, in nanoseconds a round of two wakes: the median of 5 runs of
/// 20,000 rounds.
fn thread_wake() -> u128 {
    use std::sync::mpsc;
    use std::thread;
    let mut runs = Vec::new();
    for _ in 0..5 {
        let (tx, rx) = mpsc::channel::<u32>();
        let (back, done) = mpsc::channel::<()>();
        let t = thread::spawn(move || {
            while let Ok(n) = rx.recv() {
                if n == 0 {
                    break;
                }
                back.send(()).unwrap();
            }
        });
        let start = Instant::now();
        for _ in 0..20_000 {
            tx.send(1).unwrap();
            done.recv().unwrap();
        }
        runs.push(start.elapsed().as_nanos() / 20_000);
        tx.send(0).unwrap();
        t.join().unwrap();
    }
    median(runs)
}

#[test]
#[ignore = "a timed reading: run alone, see the file's head"]
fn speed() {
    let awake: [(&str, Case, bool); 4] = [
        ("tick", tick_case, false),
        ("follower", follower_case, false),
        ("quiet", quiet_case, true),
        ("wake", wake_case, true),
    ];
    let quiet: [(&str, Case, bool); 2] = [("skip", skip_case, false), ("look", look_case, false)];
    for n in [1, 100, 2_000] {
        let mut g = groups(n);
        let line = |g: &mut Groups, name: &str, case: Case, batched: bool| {
            let r = time(g, case, batched);
            println!(
                "{n:>5} groups  {name:<8} {:>6} ns a call  a QUIET read {:>5} ns  {}.{:02} of it  warm runs {:>2}  room grew {}",
                shown(r.case),
                shown(r.yard),
                r.ratio / 100,
                r.ratio % 100,
                r.warmed,
                r.grew
            );
        };
        for (name, case, batched) in awake {
            line(&mut g, name, case, batched);
        }
        all_quiet(&mut g);
        for (name, case, batched) in quiet {
            line(&mut g, name, case, batched);
        }
        all_awake(&mut g);
        println!("{n:>5} groups  the clock read twice {} ns; a copy {} bytes", floor(), size_of::<Quiet>());
    }
    let round = thread_wake();
    println!("two threads waking each other: {round} ns a round, {} ns a wake", round / 2);
}
