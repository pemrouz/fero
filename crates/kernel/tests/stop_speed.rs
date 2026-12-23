//! The clean stop's and the versions' timed reading (spec/HEAL.md 2.7 and
//! 2.14). A reading, never a bar: every number it prints is provisional
//! until the quiet machine reads it.
//!
//! The gate and the version checks run on every write and every apply of
//! every group, so each must be a field read or two and touch no heap.
//! The stop's work runs rarely, but over every group a server holds, so it
//! is read at 1, 100 and 4,096 groups. The cases, printed in nanoseconds
//! an input (a sweep's line also a group):
//! - `gate? ...`: a write's, a tick's and an apply's read of a group's
//!   `Gate`, each of the four reads in a case of its own;
//! - `gate read`: the gate read again at a system record's apply, on a
//!   home table with settings and a version and a group that took both up;
//! - `raised`, `taken up`: the two guards `home.rs` reads at a version's
//!   and a take-up's apply;
//! - `speaks`: a join's check of one machine (`Codes::speaks`);
//! - `told, exit`: a thread's report at the front and the exit's check
//!   after it, on a process of 8 kernel threads;
//! - `drain sweep`: a thread's report in a drain, over every group it
//!   follows: `stop::free_rows` on each, by the voters' and the leader's
//!   row numbers, its leader up and draining, so the voters that stay are
//!   counted, then `Stop::told` and `Stop::exit`;
//! - `leave sweep`: a thread's report in a leave: each group's `Going`
//!   read (`Going::kept`), half done, and `stop::keeps_rows` on each not
//!   done, then `Stop::told` and `Stop::exit`;
//! - `hold`: a held copy's look at an append offered past its log's end
//!   (`Going::takes`), the commit index moving at each, as under steady
//!   writes;
//! - `hand over`: a stopping leader's step that hands its group to a
//!   voter, one heal a group, every group on one table set, as a thread's
//!   groups share this server's tables, the heal's `won` 2 ms and its
//!   answers' time long, so each step may give the transfer again, the
//!   clock moved on 2 ms;
//! - `yes`: a leader's step that answers a kept leave with its yes, the
//!   ask kept again before each.
//!
//! The yardstick of each is one index into a plain list of words, the
//! floor of any input; a sweep's is that index once a group. Each run of a
//! case is timed right after a run of its yardstick, so a swing of the
//! shared box moves both, and the line prints the median of 5 of each and
//! the median of the 5 ratios. Before the 5, the cases and the yardstick
//! run in turn until each case's time holds within 5 % from one run to the
//! next, at least 10 runs and at most 60. Two forms are read in pairs:
//! warmed together, then in each of the 5 rounds both run, each after its
//! own yardstick, the kept form first in rounds 1, 3 and 5 and the other
//! first in 2 and 4, so neither always runs second on a warm cache. The
//! inputs go through `black_box`, so none is worked out ahead.
//!
//! The pairs. The front's sum moved by each report's difference (kept)
//! against the sum taken again over every thread at each report
//! (`Summed` below): 6.9 against 10.3 ns for a report and the exit's
//! check on 8 threads. A sweep by the voters' row numbers, which Node
//! finds once at each config change (kept), against the same sweep by
//! peer id (`stop::free`, `stop::keeps`), which looks each voter up in
//! the table's tree: a drain's 3.8 to 4.1 ns a group against 9.0 to 9.5
//! at 100 and 4,096 groups (about 57 % less), 8.9 to 9.4 against 11.7 to
//! 12.0 ns at one; a leave's 2.4 to 2.7 against 4.8 to 5.1 (about half),
//! the same at one, in two readings.
//! Earlier pairs, kept in the history: the peer-id form with the
//! leader's row found once against the form that found it twice, 16 to
//! 22 % less a group; and `Going` with its ask's time `u64::MAX` before
//! the first in place of an `Option`, 24 bytes in place of 32, a leave's
//! sweep the same within the swing, so not kept.
//!
//! Read on this box, the box's swing about twice from one run to the next
//! (each line's ratio to its yardstick holds better): each read of a
//! group's gate 0.3 to 0.4 ns (a field read, half a list's index), its
//! fold 0.7 to 0.9; the gate read again at a system record's apply 7.6
//! to 7.7 ns; the two guards 0.7 to 0.8 ns and a join's check 0.9; a
//! thread's drain report 3.8 to 4.1 ns a group with its leader up (about
//! 16 µs at 4,096 groups), a leave's 2.4 to 2.7 (about 11 µs at 4,096); a
//! stopping leader's step that hands its group over 40 to 42 ns a group
//! at 1, 100 and 4,096 groups on one table set (the first reading built a
//! table set a group, and at 4,096 read 148 to 270 ns, the cache's
//! misses, not the step); and a leader's yes 78 to 84 ns, the leaver's
//! peer id found once (a reading that worked it out from the names in
//! the timed loop read 200 to 210 ns, the harness's cost, not the step's).
//! A group's `Heal` is 320 bytes, 16 less since the leave's dials come
//! with each ask, one copy a thread. A held copy's look at an append 2.8
//! ns, about 2.5 times its yardstick, once an append on a leaving copy
//! only. `Going` is 56 bytes with its hold, 32 without: a leave's sweep
//! read 5.1 and 3.0 ns a group at 100 and 4,096 groups against 5.4 and
//! 6.9 without, on a box busy with another run, so the same within the
//! swing.
//!
//! Ignored in the suite: run it alone with
//! `cargo test --release -p kernel --test stop_speed -- --ignored --nocapture`.

#![allow(clippy::print_stdout)]

extern crate alloc;

mod heals;

use core::hint::black_box;
use std::time::Instant;

use heals::{healthy, peer, Built, A, B, C, D, E, NOW, UP, W};
use kernel::heal::{Facts, Fx, Heal, Opts, Out};
use kernel::home::{Home, Own};
use kernel::members::{Machines, DRAINING, RETIRING};
use kernel::stop::{free, free_rows, keeps, keeps_rows, Dials, Going, Kind, Report, Stop};
use kernel::version::{self, Build, Gate, Held};

/// The hand-over's heal: its `won` 2 ms, its answers' time and its
/// machines' reach long, so each step may give the transfer again.
const OPTS: Opts =
    Opts { evict_ms: u64::MAX / 4, answer_ms: u64::MAX / 4, again_ms: 1_000, settle_ms: 30_000, won_ms: 2 };

/// The dials a leave's ask comes with.
const DIALS: Dials = Dials { leave_ms: 20_000 };

/// The kernel threads of the front's cases.
const THREADS: u32 = 8;

/// The front's stop with its sum taken again over every thread at each
/// report, read beside the kept form, which moves the sum by the
/// difference.
struct Summed {
    due: u64,
    reports: Vec<Option<Report>>,
    sum: Report,
    unheard: u32,
}

impl Summed {
    fn new(now: u64, leave_ms: u64, threads: u32) -> Summed {
        Summed {
            due: now + leave_ms,
            reports: vec![None; usize::try_from(threads).unwrap()],
            sum: Report::default(),
            unheard: threads,
        }
    }

    #[inline]
    fn told(&mut self, thread: u32, r: Report) {
        let Some(slot) = self.reports.get_mut(usize::try_from(thread).unwrap()) else { return };
        *slot = Some(r);
        let mut sum = Report::default();
        let mut unheard = 0;
        for s in &self.reports {
            match s {
                Some(r) => {
                    sum.asks += r.asks;
                    sum.calls += r.calls;
                    sum.held += r.held;
                    sum.carried += r.carried;
                }
                None => unheard += 1,
            }
        }
        self.sum = sum;
        self.unheard = unheard;
    }

    #[inline]
    fn exit(&self, now: u64) -> u8 {
        let r = self.sum;
        if self.unheard == 0 && r.asks == 0 && r.calls == 0 && r.held == 0 {
            1
        } else if now < self.due {
            0
        } else {
            2
        }
    }
}

/// The calls the front's case makes, so one case times either form.
trait Front {
    fn told(&mut self, thread: u32, r: Report);
    fn exits(&self, now: u64) -> u8;
}

impl Front for Stop {
    #[inline]
    fn told(&mut self, thread: u32, r: Report) {
        Stop::told(self, thread, r);
    }

    #[inline]
    fn exits(&self, now: u64) -> u8 {
        match Stop::exit(self, now) {
            kernel::stop::Exit::Wait => 0,
            kernel::stop::Exit::Clean => 1,
            kernel::stop::Exit::Due => 2,
        }
    }
}

impl Front for Summed {
    #[inline]
    fn told(&mut self, thread: u32, r: Report) {
        Summed::told(self, thread, r);
    }

    #[inline]
    fn exits(&self, now: u64) -> u8 {
        Summed::exit(self, now)
    }
}

/// One timed run of `inputs` inputs of `f`, in tenths of a ns an input.
fn timed(inputs: u32, mut f: impl FnMut(u32)) -> u128 {
    let start = Instant::now();
    for k in 0..inputs {
        f(k);
    }
    start.elapsed().as_nanos() * 10 / u128::from(inputs)
}

fn median(mut v: Vec<u128>) -> u128 {
    v.sort_unstable();
    v[v.len() / 2]
}

fn shown(tenths: u128) -> String {
    format!("{}.{}", tenths / 10, tenths % 10)
}

/// The fewest warming runs, and the most.
const WARM: (u32, u32) = (10, 60);

/// Warms each case with its yardstick before it, in turn, until each
/// case's time holds within 5 % from one run to the next, at least
/// [`WARM`]'s first and at most its second; gives the runs made.
fn warm(cases: &mut [&mut dyn FnMut() -> u128], yard: &mut dyn FnMut() -> u128) -> u32 {
    let mut last = vec![u128::MAX; cases.len()];
    let mut warmed = 0;
    while warmed < WARM.1 {
        let mut held = true;
        for (case, last) in cases.iter_mut().zip(&mut last) {
            black_box(yard());
            let took = case();
            held &= took.abs_diff(*last).saturating_mul(20) <= *last;
            *last = took;
        }
        warmed += 1;
        if warmed >= WARM.0 && held {
            break;
        }
    }
    warmed
}

/// One line: a case's median time, its yardstick's, the median ratio, and
/// with `groups` above 1 the time a group.
fn line(name: &str, groups: u32, times: Vec<u128>, yards: Vec<u128>, ratios: Vec<u128>, warmed: u32, inputs: u32) {
    let ratio = median(ratios);
    let time = median(times);
    let each = if groups > 1 { format!(", {} ns a group", shown(time / u128::from(groups))) } else { String::new() };
    println!(
        "{name:<28} {:>9} ns, its yardstick {:>9} ns, {}.{:02} times{each}; warmed {warmed}, {inputs} inputs",
        shown(time),
        shown(median(yards)),
        ratio / 100,
        ratio % 100,
    );
}

/// A case, warmed, then 5 rounds of its yardstick and it.
fn read(name: &str, groups: u32, inputs: u32, mut case: impl FnMut() -> u128, mut yard: impl FnMut() -> u128) {
    let warmed = warm(&mut [&mut case], &mut yard);
    let (mut times, mut yards, mut ratios) = (Vec::new(), Vec::new(), Vec::new());
    for _ in 0..5 {
        let y = yard().max(1);
        let took = case();
        times.push(took);
        yards.push(y);
        ratios.push(took * 100 / y);
    }
    line(name, groups, times, yards, ratios, warmed, inputs);
}

/// The kept form and the other, warmed together, then 5 rounds, each
/// form's run right after a run of its yardstick, the order changed every
/// round.
fn pair(
    name: &str,
    other: &str,
    groups: u32,
    inputs: u32,
    mut kept: impl FnMut() -> u128,
    mut first: impl FnMut() -> u128,
    mut yard: impl FnMut() -> u128,
) {
    let warmed = warm(&mut [&mut kept, &mut first], &mut yard);
    let mut runs = [(Vec::new(), Vec::new(), Vec::new()), (Vec::new(), Vec::new(), Vec::new())];
    for round in 0..5 {
        for turn in 0..2 {
            let which = (round + turn) % 2;
            let y = yard().max(1);
            let took = if which == 0 { kept() } else { first() };
            let (times, yards, ratios) = &mut runs[which];
            times.push(took);
            yards.push(y);
            ratios.push(took * 100 / y);
        }
    }
    let [(kt, ky, kr), (ft, fy, fr)] = runs;
    line(&format!("{name}, kept"), groups, kt, ky, kr, warmed, inputs);
    line(&format!("{name}, {other}"), groups, ft, fy, fr, warmed, inputs);
}

/// A heal's step on a built world at `now`, its facts built as Node
/// builds them.
fn step(b: &mut Built, now: u64) -> Option<Out> {
    let f = Facts {
        now,
        voters: &b.voters,
        learners: &b.learners,
        config_at: b.config_at,
        applied: b.applied,
        commit: b.commit,
        machines: &b.machines,
        codes: &b.codes,
        home: &b.home,
        own: &b.own,
    };
    b.heal.step(&f, &mut b.fx)
}

/// A heal's step on `b`'s tables, `heal` and `fx` in place of its own.
fn step_on(b: &Built, heal: &mut Heal, fx: &mut Fx, now: u64) -> Option<Out> {
    let f = Facts {
        now,
        voters: &b.voters,
        learners: &b.learners,
        config_at: b.config_at,
        applied: b.applied,
        commit: b.commit,
        machines: &b.machines,
        codes: &b.codes,
        home: &b.home,
        own: &b.own,
    };
    heal.step(&f, fx)
}

/// World `w` built, its heal made again with [`OPTS`], fed each voter's
/// answer, and told `kind` with its calls ended.
fn stopping(w: &W, kind: Option<Kind>) -> Built {
    let mut b = w.build();
    let mut heal = Heal::new(OPTS);
    heal.lead(b.applied);
    for &l in w.voters.iter().filter(|&&l| l != w.me) {
        heal.answer(peer(l), b.commit, false, NOW);
    }
    heal.stopping(kind);
    heal.calls(false);
    b.heal = heal;
    b
}

/// A thread's groups: each three voters of five machines, this server `A`
/// among them, led by another, by peer id and by row number, and the table
/// of machines as `A` holds it.
struct Groups {
    me: u64,
    voters: Vec<[u64; 3]>,
    leaders: Vec<u64>,
    rows: Vec<[u32; 3]>,
    leader_rows: Vec<u32>,
    machines: Machines,
}

fn groups(n: u32, says: u8) -> Groups {
    let w = healthy().with(D, UP).with(E, UP).says(B, says).says(C, says);
    let machines = w.build().machines;
    let others = [B, C, D, E];
    let mut voters = Vec::new();
    let mut leaders = Vec::new();
    for k in 0..n {
        let k = usize::try_from(k).unwrap();
        let (x, y) = (others[k % 4], others[(k + 1) % 4]);
        voters.push([peer(A), peer(x), peer(y)]);
        leaders.push(peer(x));
    }
    let row = |p: u64| machines.server(p).unwrap();
    let rows = voters.iter().map(|v| v.map(row)).collect();
    let leader_rows = leaders.iter().map(|&l| row(l)).collect();
    Groups { me: peer(A), voters, leaders, rows, leader_rows, machines }
}

/// A drain's report over `g`, then the front's report and exit, by the
/// voters' row numbers (`free_rows`) or by their peer ids (`free`).
#[inline]
fn drain_sweep(g: &Groups, front: &mut Stop, now: u64, by_rows: bool) -> u8 {
    let me = black_box(g.me);
    let mut held = 0;
    if by_rows {
        for (v, &l) in g.rows.iter().zip(&g.leader_rows) {
            held += u32::from(!free_rows(Some(l), v, &g.machines));
        }
    } else {
        for (v, &l) in g.voters.iter().zip(&g.leaders) {
            held += u32::from(!free(me, l, v, &g.machines));
        }
    }
    front.told(0, Report { asks: 0, calls: 0, held, carried: 0 });
    front.exits(now)
}

/// A leave's report over `g` and `parts`, then the front's report and
/// exit, by the voters' row numbers (`keeps_rows`) or by their peer ids
/// (`keeps`).
#[inline]
fn leave_sweep(g: &Groups, parts: &mut [Going], front: &mut Stop, now: u64, by_rows: bool) -> u8 {
    let me = black_box(g.me);
    let (mut held, mut carry) = (0, 0);
    for ((v, r), p) in g.voters.iter().zip(&g.rows).zip(parts.iter_mut()) {
        if !p.kept(black_box(10)) {
            held += 1;
            let k = if by_rows { keeps_rows(r, &g.machines) } else { keeps(me, v, &g.machines) };
            carry += u32::from(k);
        }
    }
    front.told(0, Report { asks: 0, calls: 0, held, carried: carry });
    front.exits(now)
}

#[test]
#[ignore = "a timed reading: run alone, see the file's head"]
#[allow(clippy::too_many_lines)]
fn speed() {
    println!(
        "sizes: Gate {} bytes, Going {}, Report {}, Stop {}, Heal {}",
        size_of::<Gate>(),
        size_of::<Going>(),
        size_of::<Report>(),
        size_of::<Stop>(),
        size_of::<Heal>()
    );
    let words: Vec<u64> = (0..4_096).collect();
    let mask = 1_023;
    let word = |inputs: u32, each: u32| {
        let w = &words;
        move || {
            timed(inputs, |k| {
                for j in 0..each {
                    black_box(w[black_box(usize::try_from(k + j).unwrap() & mask)]);
                }
            })
        }
    };

    println!("the gate and the version checks:");
    let inputs = 4_000_000;
    let b = healthy().build();
    let mut home: Home = b.home.clone();
    home.apply(100, &versions_settings(2)).expect("settings");
    home.apply(101, &versions_version(2)).expect("a version");
    let mut own = Own::new(1);
    own.apply(10, &versions_settings_taken(2)).expect("a take-up");
    own.apply(11, &versions_version_taken(2)).expect("a take-up");
    let build = Build::new(1, 3, &[(1, 1), (1, 2)]);
    let mut gate = Gate::new();
    gate.read(&home, &own, &build, Held::default());
    assert_eq!(gate.writes(), 0, "the gate is open");
    assert!(gate.stands() && gate.applies(), "it stands and applies");
    read(
        "gate? writes",
        1,
        inputs,
        || timed(inputs, |_| consume(black_box(black_box(&gate).writes()))),
        word(inputs, 1),
    );
    read(
        "gate? stands",
        1,
        inputs,
        || timed(inputs, |_| consume(black_box(black_box(&gate).stands()))),
        word(inputs, 1),
    );
    read(
        "gate? applies",
        1,
        inputs,
        || timed(inputs, |_| consume(black_box(black_box(&gate).applies()))),
        word(inputs, 1),
    );
    read("gate? fold", 1, inputs, || timed(inputs, |_| consume(black_box(black_box(&gate).fold()))), word(inputs, 1));
    let reads = 1_000_000;
    read(
        "gate read",
        1,
        reads,
        || {
            timed(reads, |_| {
                let mut g = black_box(gate);
                g.read(black_box(&home), black_box(&own), black_box(&build), black_box(Held::default()));
                black_box(g);
            })
        },
        word(reads, 1),
    );
    read(
        "raised",
        1,
        inputs,
        || {
            timed(inputs, |k| {
                consume(black_box(version::raised(black_box(2), black_box(u8::try_from(k & 3).unwrap()))))
            })
        },
        word(inputs, 1),
    );
    read(
        "taken up",
        1,
        inputs,
        || timed(inputs, |k| consume(black_box(version::taken_up(black_box(2), black_box(u64::from(k & 3)))))),
        word(inputs, 1),
    );
    let mut b = healthy().build();
    let n = b.machines.server(peer(B)).unwrap();
    b.codes.spoke(n, 1, 3, &[(1, 1)]);
    read(
        "speaks",
        1,
        inputs,
        || {
            timed(inputs, |k| {
                consume(black_box(black_box(&b.codes).speaks(black_box(n), u8::try_from(k & 3).unwrap())))
            })
        },
        word(inputs, 1),
    );

    println!("the front, a thread's report and the exit, the kept form and the sum taken again in turn:");
    let (mut kept, mut summed) = (Stop::new(Kind::Drain, NOW, 20_000, THREADS), Summed::new(NOW, 20_000, THREADS));
    let report = |k: u32| Report { asks: k & 1, calls: (k >> 1) & 1, held: (k >> 2) & 3, carried: 0 };
    pair(
        "told, exit",
        "summed",
        1,
        inputs,
        || timed(inputs, |k| front_case(&mut kept, k, report(k))),
        || timed(inputs, |k| front_case(&mut summed, k, report(k))),
        word(inputs, 1),
    );

    for n in [1, 100, 4_096] {
        let inputs = 2_000_000 / n.min(1_000);
        println!("{n} groups:");
        let g = groups(n, DRAINING);
        let (mut kfront, mut ofront) = (Stop::new(Kind::Drain, NOW, 20_000, 1), Stop::new(Kind::Drain, NOW, 20_000, 1));
        assert!(!free(peer(A), g.leaders[0], &g.voters[0], &g.machines), "the leader drains: the follower stays");
        for (k, (v, &l)) in g.voters.iter().zip(&g.leaders).enumerate() {
            let r = free_rows(Some(g.leader_rows[k]), &g.rows[k], &g.machines);
            assert_eq!(free(g.me, l, v, &g.machines), r, "the same answer");
        }
        pair(
            &format!("drain sweep, {n}"),
            "by peer id",
            n,
            inputs,
            || timed(inputs, |_| consume(black_box(drain_sweep(black_box(&g), &mut kfront, NOW, true)))),
            || timed(inputs, |_| consume(black_box(drain_sweep(black_box(&g), &mut ofront, NOW, false)))),
            word(inputs, n),
        );
        let g = groups(n, 0);
        let (mut kfront, mut pfront) = (Stop::new(Kind::Leave, NOW, 20_000, 1), Stop::new(Kind::Leave, NOW, 20_000, 1));
        let parts = |n: u32| -> Vec<Going> {
            (0..n)
                .map(|k| {
                    let mut p = Going::new();
                    p.yes(10 - u64::from(k & 1), 10);
                    p
                })
                .collect()
        };
        let (mut kept, mut by_peer) = (parts(n), parts(n));
        for (v, r) in g.voters.iter().zip(&g.rows) {
            assert_eq!(keeps(g.me, v, &g.machines), keeps_rows(r, &g.machines), "the same answer");
        }
        pair(
            &format!("leave sweep, {n}"),
            "by peer id",
            n,
            inputs,
            || timed(inputs, |_| consume(black_box(leave_sweep(black_box(&g), &mut kept, &mut kfront, NOW, true)))),
            || timed(inputs, |_| consume(black_box(leave_sweep(black_box(&g), &mut by_peer, &mut pfront, NOW, false)))),
            word(inputs, n),
        );

        // A held copy's look at an append offered past its log's end, the
        // commit index moving at each, as under steady writes (HEAL 2.7).
        if n == 1 {
            let steps = 2_000_000;
            let mut held = Going::new();
            held.yes(9, 10);
            assert!(held.holds(), "a dropped yes holds");
            let mut c = 10;
            read(
                "hold",
                1,
                steps,
                || {
                    timed(steps, |_| {
                        c += 1;
                        consume(black_box(held.takes(black_box(NOW), 1_000, black_box(c), c + 1)));
                    })
                },
                word(steps, 1),
            );
            assert!(held.holds(), "the hold kept while the commit moves");
        }

        // The hand-over: one heal a group, every group on one table set,
        // as one thread's groups share this server's tables.
        let steps = 200_000 / n.min(100);
        let w = healthy().says(B, 0);
        let mut tables = stopping(&w, Some(Kind::Drain));
        let mut heals: Vec<Heal> = (0..n).map(|_| tables.heal.clone()).collect();
        let mut now = NOW;
        for h in &mut heals {
            assert_eq!(
                step_on(&tables, h, &mut tables.fx.clone(), now),
                Some(Out::Transfer { to: peer(B), hand_back: false }),
                "hand over"
            );
        }
        let mut fx = Fx::new();
        read(
            &format!("hand over, {n}"),
            n,
            steps,
            || {
                timed(steps, |_| {
                    now += 2;
                    for h in &mut heals {
                        black_box(step_on(black_box(&tables), black_box(h), &mut fx, black_box(now)));
                    }
                })
            },
            word(steps, n),
        );
        drop(heals);
        tables.fx.clear();
    }

    println!("a leader's yes:");
    let steps = 200_000;
    let w = healthy().says(B, RETIRING);
    let mut b = stopping(&w, None);
    b.heal.leave(peer(B), NOW, &DIALS);
    assert_eq!(step(&mut b, NOW), None, "the yes");
    assert_eq!(b.heal.yes(), Some((peer(B), 12)), "the yes names the commit");
    // The leaver's peer id found once: the harness's `peer` works it out
    // from the names each call, which costs about as much as the step.
    let leaver = peer(B);
    read(
        "yes",
        1,
        steps,
        || {
            timed(steps, |_| {
                // The leaver's ask again each time, which wants a new yes
                // (another peer's would be dropped: only `B` retires).
                b.heal.leave(black_box(leaver), NOW, &DIALS);
                black_box(step(black_box(&mut b), black_box(NOW)));
                black_box(b.heal.yes());
            })
        },
        word(steps, 1),
    );
}

/// Keeps `v` from being worked out ahead.
#[inline]
fn consume<T>(v: T) {
    black_box(v);
}

/// The front's case: a report, then the exit's check.
#[inline]
fn front_case(f: &mut impl Front, k: u32, r: Report) {
    black_box(&mut *f).told(black_box(k % THREADS), black_box(r));
    black_box(f.exits(black_box(NOW)));
}

/// The settings record of version `v`, the gate open, the old hash.
fn versions_settings(v: u64) -> Vec<u8> {
    versions::settings(v, &heals::HASH, None)
}

fn versions_version(v: u8) -> Vec<u8> {
    versions::version(v)
}

fn versions_settings_taken(v: u64) -> Vec<u8> {
    versions::settings_taken(v)
}

fn versions_version_taken(v: u8) -> Vec<u8> {
    versions::version_taken(v)
}

mod versions;
