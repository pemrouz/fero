//! The table of machines' timed reading (spec/HEAL.md 2.1; step G4: a
//! frame's sign of life and a `PING` run once a frame). A reading, never a
//! bar: every number it prints is provisional until the quiet machine
//! reads it.
//!
//! Tables of 3, 64 and 1,000 machines, each up on its own link and warm
//! (gone and back once, so every effect buffer has its room). The cases,
//! each 1,000,000 inputs spread over every machine, are printed in
//! nanoseconds an input:
//! - `frame`: a frame of a verb not `PING`, a sign of life;
//! - `ping`: a `PING`, its flags the same as the last;
//! - `tick`: a tick at rest, no machine near `evict.after`;
//! - `rescan`: a frame from every machine, then a tick past the soonest
//!   silence's end as the table last saw it, so the tick looks at every
//!   row and finds none gone; its time is a row's, the frame's included.
//!   In life a table at rest looks at its rows about once each
//!   `evict.after`, 10 minutes.
//!
//! The yardstick: the same count of `PING` bodies read by `wire` alone
//! (`link::ping`). Each run of a case is timed right after a run of the
//! yardstick, so a swing of the shared box moves both, and the line prints
//! the median of 5 of each and the median of the 5 ratios. Before the 5,
//! each case and the yardstick run in turn until the case's time holds
//! within 5 % from one run to the next (at most 30 runs). The loops do no
//! division: the machine's number and the yardstick's body come from a
//! counter, and the clock moves once a block of 1,000 inputs; the inputs
//! go through `black_box`, so none is worked out ahead.
//!
//! Beside each time, the room the case grew (`Machines::room` and
//! `Fx::room`), the stand-in for a heap call that tests/members_room.rs
//! explains; it reads 0 when built with the `tally` feature, and is not
//! counted without it.
//!
//! Ignored in the suite: run it alone with
//! `cargo test --release -p kernel --features tally --test members_speed -- --ignored --nocapture`.

#![allow(clippy::print_stdout)]

use core::hint::black_box;
use std::time::Instant;

use kernel::members::{Fx, Machines, Opts, Who, DRAINING};

const EVICT: u64 = 600_000;
const INPUTS: u32 = 1_000_000;
/// Inputs a block: the clock moves once a block.
const BLOCK: u32 = 1_000;
const T0: u64 = 7_000_000;

/// Machine `k`: a member name and disk id of its own, from `k`'s bytes.
fn machine(k: u32) -> Who {
    let mut name = [b'm'; 16];
    name[12..].copy_from_slice(&k.to_be_bytes());
    let mut disk = [b'd'; 16];
    disk[12..].copy_from_slice(&k.to_be_bytes());
    Who { name, disk }
}

/// A warm table of `machines` machines past this server: each up on link
/// `k`, gone and back once.
fn warm(machines: u32) -> (Machines, Fx, u64) {
    let mut t =
        Machines::new(&Opts { me: machine(0), address: "127.0.0.1:7000", hosts: &[], evict_ms: EVICT, dial_ms: 1_000 });
    let mut fx = Fx::new();
    t.tick(T0, &mut fx);
    for k in 1..=machines {
        t.up(k, true, machine(k), T0, &mut fx).unwrap();
    }
    let mut now = T0 + EVICT + 1;
    t.tick(now, &mut fx);
    for n in 1..=machines {
        t.frame(n, now, &mut fx);
        t.ping(n, DRAINING, now, &mut fx);
        t.ping(n, 0, now, &mut fx);
    }
    now += 1;
    t.tick(now, &mut fx);
    fx.clear();
    (t, fx, now)
}

#[cfg(feature = "tally")]
fn room(t: &Machines, fx: &Fx) -> u64 {
    t.room() + fx.room()
}

#[cfg(not(feature = "tally"))]
fn room(_: &Machines, _: &Fx) -> u64 {
    0
}

/// A case: it runs on a warm table and gives the count of its inputs.
type Case = fn(&mut Machines, &mut Fx, &mut u64, u32) -> u32;

/// Tenths of a nanosecond an input.
fn tenths(start: Instant, inputs: u32) -> u128 {
    start.elapsed().as_nanos() * 10 / u128::from(inputs)
}

/// Tenths as a number with one place.
fn shown(tenths: u128) -> String {
    format!("{}.{}", tenths / 10, tenths % 10)
}

/// The next machine number after `n`, from 1 to `machines` and round
/// again: a compare, no division.
#[inline]
fn next(n: u32, machines: u32) -> u32 {
    if n >= machines {
        1
    } else {
        n + 1
    }
}

/// One timed run of `case`, in tenths of a nanosecond an input.
fn run(case: Case, t: &mut Machines, fx: &mut Fx, now: &mut u64, machines: u32) -> u128 {
    let start = Instant::now();
    let inputs = case(t, fx, now, machines);
    let took = tenths(start, inputs);
    assert!(fx.changes.is_empty() && fx.dials.is_empty() && fx.closed.is_empty(), "a case at rest tells nothing");
    took
}

/// The median of a list.
fn median(mut v: Vec<u128>) -> u128 {
    v.sort_unstable();
    v[v.len() / 2]
}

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

/// `case` on a warm table of `machines`: runs of it and of the yardstick
/// in turn until the case holds within 5 %, then 5 timed pairs.
fn time(machines: u32, case: Case, bodies: &[[u8; 8]]) -> Read {
    let (mut t, mut fx, mut now) = warm(machines);
    let mut last = u128::MAX;
    let mut warmed = 0;
    while warmed < 30 {
        black_box(read(bodies));
        let took = run(case, &mut t, &mut fx, &mut now, machines);
        warmed += 1;
        if warmed >= 3 && took.abs_diff(last) * 20 <= last {
            break;
        }
        last = took;
    }
    let before = room(&t, &fx);
    let (mut cases, mut yards, mut ratios) = (Vec::new(), Vec::new(), Vec::new());
    for _ in 0..5 {
        let yard = read(bodies).max(1);
        let took = run(case, &mut t, &mut fx, &mut now, machines);
        cases.push(took);
        yards.push(yard);
        ratios.push(took * 100 / yard);
    }
    let grew = room(&t, &fx) - before;
    black_box(&t);
    Read { case: median(cases), yard: median(yards), ratio: median(ratios), warmed, grew }
}

fn frame(t: &mut Machines, fx: &mut Fx, now: &mut u64, machines: u32) -> u32 {
    let mut n = 0;
    for _ in 0..INPUTS / BLOCK {
        *now += 1;
        let at = black_box(*now);
        for _ in 0..BLOCK {
            n = next(n, machines);
            t.frame(black_box(n), at, fx);
        }
    }
    INPUTS
}

fn ping(t: &mut Machines, fx: &mut Fx, now: &mut u64, machines: u32) -> u32 {
    let mut n = 0;
    for _ in 0..INPUTS / BLOCK {
        *now += 1;
        let at = black_box(*now);
        for _ in 0..BLOCK {
            n = next(n, machines);
            t.ping(black_box(n), black_box(0), at, fx);
        }
    }
    INPUTS
}

fn tick(t: &mut Machines, fx: &mut Fx, now: &mut u64, _: u32) -> u32 {
    for _ in 0..INPUTS {
        t.tick(black_box(*now), fx);
    }
    *now += 1;
    INPUTS
}

/// Each round: every machine's frame at `now`, then a tick at `now` plus
/// `evict.after`, past the last round's soonest end and at no row's end.
fn rescan(t: &mut Machines, fx: &mut Fx, now: &mut u64, machines: u32) -> u32 {
    let rounds = INPUTS / machines;
    // The first round's tick may find the last case's soonest end far off.
    for n in 1..=machines {
        t.frame(n, *now, fx);
    }
    t.tick(*now + EVICT, fx);
    for _ in 0..rounds {
        *now += 1;
        let at = black_box(*now);
        for n in 1..=machines {
            t.frame(black_box(n), at, fx);
        }
        t.tick(black_box(at + EVICT), fx);
    }
    rounds * machines
}

/// The yardstick: `INPUTS` `PING` bodies read by `wire`, each body in turn
/// by a counter, in tenths of a nanosecond a read.
fn read(bodies: &[[u8; 8]]) -> u128 {
    let start = Instant::now();
    let mut k = 0;
    for _ in 0..INPUTS {
        k = if k + 1 >= bodies.len() { 0 } else { k + 1 };
        black_box(wire::link::ping(black_box(0), black_box(&bodies[k])).unwrap());
    }
    tenths(start, INPUTS)
}

#[test]
#[ignore = "a timed reading: run alone, see the file's head"]
fn speed() {
    let bodies: Vec<[u8; 8]> = (0..64u64).map(|k| (T0 + k).to_be_bytes()).collect();
    let cases: [(&str, Case); 4] = [("frame", frame), ("ping", ping), ("tick", tick), ("rescan", rescan)];
    for machines in [3, 64, 1_000] {
        for (name, case) in cases {
            let r = time(machines, case, &bodies);
            println!(
                "{machines:>5} machines  {name:<7} {:>6} ns an input  a PING read {:>5} ns  {}.{:02} reads  warm runs {:>2}  room grew {}",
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
