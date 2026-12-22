//! Quiet groups' timed reading (spec/HEAL.md 2.9, PERF-12; step G11's
//! kernel half). A reading, never a bar: every number it prints is
//! provisional until the quiet machine reads it.
//!
//! 1, 100 and 2,000 groups, each a copy that leads a group of three voters
//! (the costlier side: a leader's go-quiet says "quiet at" to each voter,
//! and its wake names the voters heard), all on one thread, as a shared
//! kernel thread holds many (about 500 at 2,000 groups on 4 threads);
//! under `group` a thread holds one. The cases, printed in nanoseconds a
//! call:
//! - `tick`: an awake leader's tick with a read index in flight, so it
//!   stays awake: what each Raft tick of a busy group adds;
//! - `follower`: an awake follower's tick;
//! - `skip`: a quiet copy's tick, which Node skips: it reads `ticks`, and
//!   `due` against the time, and calls nothing;
//! - `look`: a quiet leader's look at its `due` with a majority heard, so
//!   it stays quiet and says when it next looks; with three voters a
//!   majority is one other, so the look reads the newest ping time;
//! - `look5`: the same for a leader of five voters with three others heard,
//!   whose next look needs the rank walk (the second newest ping time);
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
//! Then, for a thread that holds many quiet copies (HEAL 2.9, "What a
//! quiet copy costs"), at 500 copies, what a shared thread holds at 2,000
//! groups on 4 threads: `scan`, finding the earliest `due` by reading every
//! copy's; `heap`, taking the earliest from a heap of dues and putting the
//! copy back at its next due, as a thread would once its look is done.
//!
//! The last lines read what parked threads cost the processor, which is
//! what counts under the reading of PERF-12 that counts the whole process:
//! N threads, each parked with a timeout drawn near a period, woken by the
//! timer, counting its wakes and reading its own CPU time (the kernel's
//! count of its run time, `/proc/thread-self/schedstat`) at its start and
//! end; printed as the share of one core over the wall time and the CPU
//! time a wake. N is 4 (a shared thread a processor on 4) and 2,000 (a
//! thread a group); the period 50 ms (a wake for each `PING` of two peers,
//! ten a second each) and 475 ms (about one look an `election.ms`). Linux
//! only; the box's load moves it.
//!
//! Ignored in the suite: run it alone with
//! `cargo test --release -p kernel --features tally --test quiet_speed -- --ignored --nocapture`.

#![allow(clippy::print_stdout)]

extern crate alloc;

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
/// A five-voter group's other voters and their matches.
const VOTERS5: [u64; 4] = [22, 33, 44, 55];
const MATCHES5: [u64; 4] = [10, 10, 10, 10];
/// Copies a shared thread holds at 2,000 groups on 4 threads.
const HELD: usize = 500;

/// What a leader's Raft says: it leads, its log committed at 10.
const LEADS: Facts<'static> =
    Facts { term: 3, lead: ME, commit: 10, last: 10, last_term: 3, busy: false, matches: &MATCHES };
/// The same, with a read index in flight.
const BUSY: Facts<'static> =
    Facts { term: 3, lead: ME, commit: 10, last: 10, last_term: 3, busy: true, matches: &MATCHES };
/// What a follower's Raft says.
const FOLLOWS: Facts<'static> =
    Facts { term: 3, lead: 22, commit: 10, last: 10, last_term: 3, busy: false, matches: &MATCHES };
/// What a five-voter leader's Raft says.
const LEADS5: Facts<'static> =
    Facts { term: 3, lead: ME, commit: 10, last: 10, last_term: 3, busy: false, matches: &MATCHES5 };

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

/// Five-voter leaders, each gone quiet with three others heard at
/// distinct times, so each look runs the rank walk; with their ping times.
fn quiet5(n: usize) -> (Vec<Quiet>, Vec<[Option<u64>; 4]>, Fx, u64) {
    let now = 7_000_000;
    let pings: Vec<[Option<u64>; 4]> = (0..n).map(|_| [Some(now - 10), Some(now - 40), Some(now - 20), None]).collect();
    let mut fx = Fx::new();
    let qs = pings
        .iter()
        .map(|p| {
            let mut q = Quiet::new(ME, E);
            q.voters(&VOTERS5);
            q.tick(now, &LEADS5, p, &mut fx);
            q.tick(now, &LEADS5, p, &mut fx);
            assert!(
                !q.ticks() && q.due() == now - 20 + E,
                "a five-voter leader went quiet, its look due at the second newest"
            );
            q
        })
        .collect();
    fx.clear();
    (qs, pings, fx, now)
}

/// `look5`: a quiet five-voter leader's look, `INPUTS` calls round 2,000
/// copies, in tenths of a nanosecond a call.
fn look5() -> (u128, u64) {
    let (mut qs, pings, mut fx, now) = quiet5(2_000);
    let before = qs.iter().map(room_of).sum::<u64>();
    let mut runs = Vec::new();
    for _ in 0..5 {
        let start = Instant::now();
        let mut k = 0;
        for _ in 0..INPUTS {
            qs[k].look(black_box(now), &pings[k], &mut fx);
            k += 1;
            if k == qs.len() {
                k = 0;
            }
        }
        runs.push(tenths(start.elapsed().as_nanos(), INPUTS));
        assert!(!qs[0].ticks(), "the look kept it quiet");
    }
    (median(runs), qs.iter().map(room_of).sum::<u64>() - before)
}

#[cfg(feature = "tally")]
fn room_of(q: &Quiet) -> u64 {
    q.room()
}

#[cfg(not(feature = "tally"))]
fn room_of(_: &Quiet) -> u64 {
    0
}

/// `HELD` quiet copies' dues, each a look's next due: drawn over one
/// `election.ms`, as ping times spread them.
fn dues() -> Vec<u64> {
    let mut x = 0x9e37_79b9_7f4a_7c15u64;
    (0..HELD)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            7_000_000 + x % E
        })
        .collect()
}

/// `scan` and `heap`, in tenths of a nanosecond for each earliest due found
/// and the copy put back at its next: the median of 5 runs of `INPUTS`.
fn find_earliest() -> (u128, u128) {
    use alloc::collections::BinaryHeap;
    use core::cmp::Reverse;
    let mut scans = Vec::new();
    let mut heaps = Vec::new();
    for _ in 0..5 {
        let mut due = dues();
        let start = Instant::now();
        for _ in 0..INPUTS {
            let d = black_box(&due);
            let (mut at, mut min) = (0, u64::MAX);
            for (k, &t) in d.iter().enumerate() {
                if t < min {
                    (at, min) = (k, t);
                }
            }
            due[at] = min + E;
        }
        scans.push(tenths(start.elapsed().as_nanos(), INPUTS));
        let mut heap: BinaryHeap<Reverse<(u64, u32)>> =
            dues().into_iter().zip(0u32..).map(|(t, k)| Reverse((t, k))).collect();
        let start = Instant::now();
        for _ in 0..INPUTS {
            let Reverse((t, k)) = black_box(&mut heap).pop().unwrap();
            heap.push(Reverse((t + E, k)));
        }
        heaps.push(tenths(start.elapsed().as_nanos(), INPUTS));
    }
    (median(scans), median(heaps))
}

/// This thread's CPU time so far, in nanoseconds: the first field of
/// `/proc/thread-self/schedstat`.
fn cpu_ns() -> u128 {
    let s = std::fs::read_to_string("/proc/thread-self/schedstat").unwrap();
    s.split(' ').next().unwrap().parse().unwrap()
}

/// `n` threads, each parked with a timeout drawn within 10 % of
/// `period_ms`, for `secs` seconds: the share of one core in hundredths
/// of a percent, the CPU time a wake in tenths of a microsecond, and the
/// wakes a second.
fn parked(n: u32, period_ms: u64, secs: u64) -> (u128, u128, u128) {
    use core::time::Duration;
    use std::thread;
    let stop = Instant::now() + Duration::from_secs(secs);
    let start = Instant::now();
    let threads: Vec<_> = (0..n)
        .map(|i| {
            thread::Builder::new()
                .stack_size(64 * 1024)
                .spawn(move || {
                    let mut x = u64::from(i).wrapping_mul(0x9e37_79b9) | 1;
                    let cpu = cpu_ns();
                    let mut wakes = 0u128;
                    while Instant::now() < stop {
                        x ^= x << 13;
                        x ^= x >> 7;
                        x ^= x << 17;
                        let ms = period_ms - period_ms / 10 + x % (period_ms / 5).max(1);
                        thread::park_timeout(Duration::from_millis(ms));
                        wakes += 1;
                    }
                    (cpu_ns() - cpu, wakes)
                })
                .unwrap()
        })
        .collect();
    let (mut cpu, mut wakes) = (0u128, 0u128);
    for t in threads {
        let (c, w) = t.join().unwrap();
        cpu += c;
        wakes += w;
    }
    let wall = start.elapsed().as_nanos();
    (cpu * 10_000 / wall, cpu * 10 / 1_000 / wakes.max(1), wakes * 1_000_000_000 / wall)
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
    let (look5, grew) = look5();
    println!("2000 groups  look5    {:>6} ns a call  five voters, three others heard  room grew {grew}", shown(look5));
    let (scan, heap) = find_earliest();
    println!(
        "{HELD} quiet copies on a thread: the earliest due by a scan {} ns, by a heap {} ns",
        shown(scan),
        shown(heap)
    );
    for (n, period, secs) in [(4, 50, 5), (4, 475, 10), (2_000, 475, 5), (2_000, 50, 3)] {
        let (share, per, rate) = parked(n, period, secs);
        println!(
            "{n:>5} threads parked, a wake every ~{period} ms: {}.{:02} % of a core, {} wakes a second, {}.{} us of CPU a wake",
            share / 100,
            share % 100,
            rate,
            per / 10,
            per % 10
        );
    }
}
