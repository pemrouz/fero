//! Growth's and healing's timed reading (spec/HEAL.md 2.5; steps G5's later
//! part and G8: the step runs at each tick of every group a process leads
//! and at each machine fact, so at rest it must cost a few nanoseconds and
//! touch no heap). A reading, never a bar: every number it prints is
//! provisional until the quiet machine reads it.
//!
//! Tables of 3, 100 and 1,000 machines: this server, two voters and the
//! rest spares, every one up on its own link, listed with a load of its
//! own and able to run the resource's code; a group that heals on three
//! machines has a fourth, its one spare, so its line says 4. The cases, printed in
//! nanoseconds an input:
//! - `rest?`: Node's ask of a healthy group's heal whether it is at rest,
//!   which it makes at a tick before it builds the step's facts;
//! - `tick`: a tick of a healthy group of three voters, at rest, its facts
//!   built;
//! - `step`: the full step on that group, every item read, giving nothing;
//! - `pick`: the step on a group whose third voter is gone, giving a
//!   placement with a pick in its place, every machine ranked;
//! - `add`: the step on that group once its placement names the pick,
//!   giving the add;
//! - `promote`: the step once the pick is a learner caught up, giving the
//!   promotion;
//! - `update`: the step on a healthy group whose record names an old
//!   config, giving the record's update, the clock a dial's time on each
//!   time, so no ask waits;
//! - `first`: growth's first step, on a group of one voter placed on
//!   itself whose record took no first placement, giving the first
//!   placement with two picks, every machine ranked twice, the clock a
//!   dial's time on;
//! - `from one`: a group of one voter placed on three, the two others
//!   learners caught up, giving the first promotion, the machines counted;
//! - `dial`: a group whose third voter is gone and whose spares a directory
//!   listed but no link reached, giving a dial of the quietest, the clock a
//!   dial's time on each time;
//! - `dial wait`: the same group while the last dial waits its time,
//!   giving nothing.
//!   After each change, `Heal::dropped`, so the next step gives it again;
//!   after the timed runs, one more step must give the case's change.
//!   (Before G8's review fixes the clock did not move after the first
//!   update, so `update` timed the step that waits on its ask.)
//!
//! The yardsticks. A tick at rest has nothing to stand beside it but the
//! floor of a step: one index into a plain list of words. A step reads the
//! group's record and finds each voter's machine, so its yardstick is
//! those reads alone: the record's lookup in the home table and a lookup
//! of each placed machine in the table of machines. The step that gives
//! nothing also compares the record's voters, learners and placement with
//! the group's, so its yardstick adds those three compares, written as
//! plain slice compares (`!=`), which call the C library's `memcmp`. A
//! pick, a count or a dial reads every machine, so its yardstick is a
//! walk of every machine's copies, the least kept. Each run of a case is timed right after a run of its
//! yardstick, so a swing of the shared box moves both, and the line prints
//! the median of 5 of each and the median of the 5 ratios. Before the 5,
//! the case and the yardstick run in turn until the case's time holds
//! within 5 % from one run to the next (at most 30 runs). The loops do no
//! division; the inputs go through `black_box`, so none is worked out
//! ahead.
//!
//! The faster form tried, and kept: the pick ranks each machine first and
//! reads its filters (placed, gone, full, reached, retiring, its code)
//! only when it ranks better than the best so far, which gives the same
//! pick. Read on this box, the pick at 1,000 machines took 13.1 times its
//! walk with the filters read first, and 3.4 to 3.8 times with the rank
//! first; at 100, 12.4 times and 4.3 to 5.2.
//!
//! Beside each time, the room the case grew (`Heal::room`, `Fx::room`),
//! the stand-in for a heap call that tests/heal_room.rs explains; it reads
//! 0 when built with the `tally` feature, and is not counted without it.
//!
//! Ignored in the suite: run it alone with
//! `cargo test --release -p kernel --features tally --test heal_speed -- --ignored --nocapture`.

#![allow(clippy::print_stdout)]

use core::hint::black_box;
use std::time::Instant;

use kernel::heal::{Codes, Facts, Fx, Heal, Opts, Out};
use kernel::home::{Home, Own};
use kernel::members::{self, Machines, Who};
use wire::link_heal::{self, Link, Machine as Listed};
use wire::system::{put_group, put_placement, put_record, put_settings, Gate, GroupKind, GroupRecord, Settings};

const EVICT: u64 = 600_000;
const AGAIN: u64 = 1_000;
/// The heal's `evict.after` is far longer than the table's, so a clock
/// moved a dial's time on at each input never ages a machine's reach; the
/// table marks a machine gone at its own tick, which the cases never take.
const OPTS: Opts = Opts { evict_ms: u64::MAX / 4, answer_ms: 200, again_ms: AGAIN, settle_ms: 30_000, won_ms: 2_000 };
const T0: u64 = 7_000_000;
const NOW: u64 = T0 + EVICT + 100_000;
const HASH: [u8; 16] = [0x5a; 16];

/// Machine `k`: a member name and disk id of its own, from `k`'s bytes.
fn machine(k: u32) -> Who {
    let mut name = [b'm'; 16];
    name[12..].copy_from_slice(&k.to_be_bytes());
    let mut disk = [b'd'; 16];
    disk[12..].copy_from_slice(&k.to_be_bytes());
    Who { name, disk }
}

fn peer(k: u32) -> u64 {
    let w = machine(k);
    members::peer_id(&w.name, &w.disk)
}

fn record(body: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    put_record(&mut out, body, &[]);
    out
}

fn group(kind: GroupKind, voters: &[u64], learners: &[u64], placement: &[u64], at: u64) -> Vec<u8> {
    let mut v = voters.to_vec();
    v.sort_unstable();
    let mut l = learners.to_vec();
    l.sort_unstable();
    let leader = if v.is_empty() { 0 } else { peer(0) };
    let mut body = Vec::new();
    put_group(
        &mut body,
        &GroupRecord { group: 0, incarnation: 0, voters: &v, learners: &l, leader, placement, preferred: 0, kind, at },
    );
    record(&body)
}

/// A world: the tables a step reads, and its heal.
struct World {
    machines: Machines,
    codes: Codes,
    home: Home,
    own: Own,
    heal: Heal,
    fx: Fx,
    voters: Vec<u64>,
    learners: Vec<u64>,
    config_at: u64,
    commit: u64,
    now: u64,
    /// The yardsticks' lists: a word a machine, and the placed peers.
    words: Vec<u64>,
    placed: Vec<u64>,
}

/// Which group: the shapes the cases step.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Shape {
    /// Three voters, 0, 1 and 2, placed on them, the record the same.
    Healthy,
    /// The same, voter 2 gone.
    Gone,
    /// Voter 2 gone, the placement 0, 1 and 3.
    Healed,
    /// That, and 3 a learner caught up.
    Learning,
    /// Healthy, its record naming voters 0 and 1 alone.
    Behind,
    /// One voter, 0, placed on itself, its record founding's alone.
    Founding,
    /// One voter, 0, placed on 0, 1 and 2, the two others learners caught
    /// up, the record the same.
    OneVoter,
    /// Gone, every spare listed but on no link.
    Unreached,
}

/// A table of `n` machines and a group of `shape` on it.
fn world(n: u32, shape: Shape) -> World {
    let me = machine(0);
    let mut t = Machines::new(&members::Opts { me, address: "me:7000", hosts: &[], evict_ms: EVICT, dial_ms: AGAIN });
    let mut mfx = members::Fx::new();
    t.tick(T0, &mut mfx);
    let gone = matches!(shape, Shape::Gone | Shape::Healed | Shape::Learning | Shape::Unreached);
    let addresses: Vec<String> = (0..n).map(|k| format!("10.0.{}.{}:7000", k / 250, k % 250)).collect();
    let list = |ks: &[u32]| -> Vec<u8> {
        let entries: Vec<Listed<'_>> = ks
            .iter()
            .map(|&k| Listed {
                peer: peer(k),
                address: &addresses[usize::try_from(k).unwrap()],
                copies: u64::from(k % 7) + 1,
                room: u8::try_from(k % 200).unwrap(),
                hashes: &[],
            })
            .collect();
        let mut out = Vec::new();
        link_heal::put_listing_machines(&mut out, 4, &entries).unwrap();
        out
    };
    let take = |t: &mut Machines, bytes: &[u8], at: u64, mfx: &mut members::Fx| match link_heal::read(
        bytes[0],
        bytes[1],
        &bytes[6..],
    )
    .unwrap()
    {
        Link::ListingMachines { machines, .. } => t.listing(&machines, at, mfx),
        _ => panic!("a listing"),
    };
    if gone {
        take(&mut t, &list(&[2]), T0, &mut mfx);
    }
    let live: Vec<u32> = (1..n).filter(|&k| !(gone && k == 2)).collect();
    take(&mut t, &list(&live), NOW - 1_000, &mut mfx);
    for &k in live.iter().filter(|&&k| shape != Shape::Unreached || k < 3) {
        t.up(k, true, machine(k), NOW, &mut mfx).unwrap();
    }
    t.tick(NOW, &mut mfx);
    let mut codes = Codes::new();
    for (k, _) in t.rows() {
        codes.said(k, &HASH);
    }
    let three = [peer(0), peer(1), peer(2)];
    let healed = [peer(0), peer(1), peer(3)];
    let one = [peer(0)];
    let placement: &[u64] = match shape {
        Shape::Healed | Shape::Learning => &healed,
        Shape::Founding => &one,
        _ => &three,
    };
    let (voters, learners): (&[u64], Vec<u64>) = match shape {
        Shape::Learning => (&three, vec![peer(3)]),
        Shape::Founding => (&one, Vec::new()),
        Shape::OneVoter => (&one, vec![peer(1), peer(2)]),
        _ => (&three, Vec::new()),
    };
    let config_at = if learners.is_empty() { 10 } else { 13 };
    let mut home = Home::new();
    let options = [wire::value::OBJECT, 0];
    let mut body = Vec::new();
    put_settings(&mut body, &Settings { version: 1, options: &options, hashes: &HASH, gate: Gate::Open });
    home.apply(1, &record(&body)).unwrap();
    home.apply(1, &group(GroupKind::Founding, &[peer(0)], &[], &[peer(0)], 0)).unwrap();
    if shape != Shape::Founding {
        home.apply(2, &group(GroupKind::FirstPlacement, &[], &[], &three, 0)).unwrap();
        let (rv, rat): (&[u64], u64) = if shape == Shape::Behind { (&three[..2], 8) } else { (voters, config_at) };
        home.apply(3, &group(GroupKind::Update, rv, &learners, placement, rat)).unwrap();
    }
    let mut own = Own::new(0);
    let mut body = Vec::new();
    put_placement(&mut body, placement);
    own.apply(9, &record(&body)).unwrap();
    let mut voters = voters.to_vec();
    voters.sort_unstable();
    let mut learners = learners;
    learners.sort_unstable();
    let mut heal = Heal::new(OPTS);
    heal.lead(config_at);
    for &p in voters.iter().chain(&learners) {
        heal.answer(p, config_at, false, NOW);
    }
    let words = (0..1_024).collect();
    World {
        machines: t,
        codes,
        home,
        own,
        heal,
        fx: Fx::new(),
        voters,
        learners,
        config_at,
        commit: config_at,
        now: NOW,
        words,
        placed: placement.to_vec(),
    }
}

impl World {
    /// One input at the world's time: a step, a tick, or the ask whether
    /// the heal is at rest, which gives nothing.
    #[inline]
    fn step(&mut self, how: How) -> Option<Out> {
        if how == How::Rest {
            black_box(black_box(&self.heal).at_rest());
            return None;
        }
        let f = Facts {
            now: black_box(self.now),
            voters: &self.voters,
            learners: &self.learners,
            config_at: self.config_at,
            applied: self.commit,
            commit: self.commit,
            machines: &self.machines,
            codes: &self.codes,
            home: &self.home,
            own: &self.own,
        };
        if how == How::Tick {
            self.heal.tick(black_box(&f), &mut self.fx)
        } else {
            self.heal.step(black_box(&f), &mut self.fx)
        }
    }
}

#[cfg(feature = "tally")]
fn room(w: &World) -> u64 {
    w.heal.room() + w.fx.room()
}

#[cfg(not(feature = "tally"))]
fn room(_: &World) -> u64 {
    0
}

/// Which input a case times.
#[derive(Clone, Copy, PartialEq, Eq)]
enum How {
    Step,
    Tick,
    /// `Heal::at_rest` alone.
    Rest,
}

/// A case: `inputs` steps on a warm world, the change each must give.
#[derive(Clone, Copy)]
struct Case {
    name: &'static str,
    shape: Shape,
    how: How,
    want: Option<Out>,
    yard: Yard,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Yard {
    /// One index into a plain list of words.
    Word,
    /// The group's record looked up, and each placed machine.
    Reads,
    /// Those, and the record's three lists compared with the group's.
    Compared,
    /// A walk of every machine's copies, the least kept.
    Walk,
}

fn run(w: &mut World, c: &Case, inputs: u32) -> u128 {
    let start = Instant::now();
    for _ in 0..inputs {
        let out = w.step(c.how);
        if c.want.is_some() {
            w.heal.dropped();
        }
        if matches!(out, Some(Out::Update { .. } | Out::First | Out::Dial(_))) {
            w.now += AGAIN;
        }
        black_box(out);
    }
    start.elapsed().as_nanos() * 10 / u128::from(inputs)
}

fn yard(w: &World, which: Yard, inputs: u32) -> u128 {
    let start = Instant::now();
    let mask = w.words.len() - 1;
    let mut k = 0usize;
    for _ in 0..inputs {
        match which {
            Yard::Word => {
                k = (k + 1) & mask;
                black_box(w.words[black_box(k)]);
            }
            Yard::Reads => {
                black_box(w.home.record(black_box(0)));
                for &p in &w.placed {
                    black_box(w.machines.server(black_box(p)));
                }
            }
            Yard::Compared => {
                let r = w.home.record(black_box(0)).unwrap();
                let p = w.own.placement();
                black_box(r.voters != black_box(&w.voters[..]));
                black_box(r.learners != black_box(&w.learners[..]));
                black_box(r.placement != black_box(p));
                for &p in &w.placed {
                    black_box(w.machines.server(black_box(p)));
                }
            }
            Yard::Walk => {
                black_box(w.machines.rows().map(|(_, m)| m.copies).min());
            }
        }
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

#[test]
#[ignore = "a timed reading: run alone, see the file's head"]
fn speed() {
    let gone = Some(Out::Place);
    let step = |name, shape, want, yard| Case { name, shape, how: How::Step, want, yard };
    let cases = [
        Case { name: "rest?", shape: Shape::Healthy, how: How::Rest, want: None, yard: Yard::Word },
        Case { name: "tick", shape: Shape::Healthy, how: How::Tick, want: None, yard: Yard::Word },
        step("step", Shape::Healthy, None, Yard::Compared),
        step("pick", Shape::Gone, gone, Yard::Walk),
        step("add", Shape::Healed, Some(Out::Learner(peer(3))), Yard::Reads),
        step("promote", Shape::Learning, Some(Out::Promote(peer(3))), Yard::Reads),
        step("update", Shape::Behind, Some(Out::Update { at: 10 }), Yard::Reads),
        step("first", Shape::Founding, Some(Out::First), Yard::Walk),
        step("from one", Shape::OneVoter, Some(Out::Promote(peer(1))), Yard::Walk),
        step("dial", Shape::Unreached, Some(Out::Dial(0)), Yard::Walk),
        step("dial wait", Shape::Unreached, None, Yard::Walk),
    ];
    for n in [3u32, 100, 1_000] {
        for c in &cases {
            // Three machines hold no spare: a group that heals has a fourth.
            let rows = if n == 3 && matches!(c.shape, Shape::Gone | Shape::Healed | Shape::Learning | Shape::Unreached)
            {
                4
            } else {
                n
            };
            let mut w = world(rows, c.shape);
            let mut first = w.step(c.how);
            if c.name == "dial wait" {
                // The dial is asked; until its time passes, the step waits.
                assert!(matches!(first, Some(Out::Dial(_))), "{} on {n} machines: the dial first", c.name);
                first = w.step(c.how);
                assert!(!w.heal.at_rest(), "{} on {n} machines: waits", c.name);
            }
            match c.want {
                Some(Out::Dial(_)) => assert!(matches!(first, Some(Out::Dial(_))), "{} on {n} machines", c.name),
                want => assert_eq!(first, want, "{} on {n} machines: the change", c.name),
            }
            if c.want.is_some() {
                w.heal.dropped();
            }
            // An ask or a dial is made again only a dial's time on.
            if matches!(first, Some(Out::Update { .. } | Out::First | Out::Dial(_))) {
                w.now += AGAIN;
            }
            if matches!(c.how, How::Tick | How::Rest) {
                assert_eq!(w.step(How::Step), None, "{} on {n} machines: nothing", c.name);
                assert!(w.heal.at_rest(), "at rest");
            }
            let inputs: u32 = if c.yard == Yard::Walk { 4_000_000 / (n + 10) } else { 1_000_000 };
            let mut last = u128::MAX;
            let mut warmed = 0;
            while warmed < 30 {
                black_box(yard(&w, c.yard, inputs));
                let took = run(&mut w, c, inputs);
                warmed += 1;
                if warmed >= 3 && took.abs_diff(last) * 20 <= last {
                    break;
                }
                last = took;
            }
            let before = room(&w);
            let (mut times, mut yards, mut ratios) = (Vec::new(), Vec::new(), Vec::new());
            for _ in 0..5 {
                let y = yard(&w, c.yard, inputs).max(1);
                let took = run(&mut w, c, inputs);
                times.push(took);
                yards.push(y);
                ratios.push(took * 100 / y);
            }
            let grew = room(&w) - before;
            // The timed inputs gave the change, not a wait.
            let last = w.step(c.how);
            assert_eq!(core::mem::discriminant(&last), core::mem::discriminant(&c.want), "{} on {n}: timed", c.name);
            if let (Some(x), Some(y)) = (last, c.want) {
                assert_eq!(core::mem::discriminant(&x), core::mem::discriminant(&y), "{} on {n}: timed", c.name);
            }
            let yard = match c.yard {
                Yard::Word => "a list's index",
                Yard::Reads => "the record and the placed machines found",
                Yard::Compared => "those, and the record's lists compared",
                Yard::Walk => "a walk of every machine's copies",
            };
            let ratio = median(ratios);
            println!(
                "{rows:>5} machines {:<9} {:>7} ns, {yard} {:>7} ns, {}.{:02} times; warmed {warmed}, room grew {grew}",
                c.name,
                shown(median(times)),
                shown(median(yards)),
                ratio / 100,
                ratio % 100,
            );
        }
    }
}
