//! The watchdog's timed reading (spec/HEAL.md 2.8). The front records
//! every line call and looks at each tick, and each kernel thread reads
//! its verdict at every record it guards, so each must cost a nanosecond
//! or two: a take's record a field write or two, a healthy tick one
//! compare, a thread's check one field read. A reading, never a bar:
//! every number it prints is provisional until the quiet machine reads
//! it.
//!
//! The cases, printed in nanoseconds an input:
//! - `take`: a take's record (`Watch::called` with call 2) on a healthy
//!   judge, the clock moving on a ms each time;
//! - `other call`: another line call's record, which moves nothing;
//! - `wait`: a wait while the judge already waits (`Watch::woke`), the
//!   most common wait: a compare;
//! - `tick`: a healthy judge's tick, its wait not run out: a compare;
//! - `round`: a wait, a tick and a take, what a busy main thread gives the
//!   front between two takes;
//! - `told? ...`: a thread's check, one read of `Told` a loop, each of the
//!   five reads in a case of its own;
//! - `rest`: a healthy leader's tick at rest on healing's healthy world,
//!   its facts built: what Node pays at a tick for each group it leads
//!   while healthy (`Heal::tick`, which gives nothing at once);
//! - `hand away`: a stalled leader's tick that gives the transfer, the
//!   heal's `won` 2 ms and its answers' time long, so each may give it
//!   again, the clock moved on 2 ms after each;
//! - `handed, waits`: a stalled leader's tick while its transfer may still
//!   run (within `won`): it is never at rest, so each tick runs the step;
//! - `no target`: a stalled leader's tick whose followers all said they
//!   are stalled, so it leads on and waits.
//!
//! The yardstick of each is one index into a plain list of words, the
//! floor of any input. Each run of a case is timed right after a run of
//! its yardstick, so a swing of the shared box moves both, and the line
//! prints the median of 5 of each and the median of the 5 ratios. Before
//! the 5, the cases and the yardstick run in turn until each case's time
//! holds within 5 % from one run to the next, at least 10 runs and at most
//! 60. The inputs go through `black_box`, so none is worked out ahead, and
//! each case is its own inlined loop, never a call through a function
//! pointer.
//!
//! The faster form tried for the judge, and kept: the verdict held in `due`
//! (`u64::MAX - 1` while stalled, a time no tick reaches) and the last take
//! `u64::MAX` before the first, in place of a `bool` and an `Option` (the
//! plain form, not kept): 32 bytes in place of 48, each with its count of
//! changes, and a take that reads one field and writes two. Read beside
//! each other, the order changed every round, the take took 1.1 to 1.2 ns,
//! 2.75 to 3.0 times a list's index, against 1.4 to 1.5, 3.5 to 3.75 times;
//! the tick 0.5 against 0.5 to 0.6; another call and the wait the same (0.5
//! to 0.7 ns); but the round 1.2 to 1.4 ns against 1.1 to 1.2. The round's
//! loss is the kept form's guard at the clock's far end in `Watch::woke` (a
//! wait's end held below the stalled mark), which the plain form does not
//! need: with the guard taken out, tried and not kept, the round is the
//! same as the plain form's; with the guard as a wrapping add and a compare
//! it still loses. The take is the line call every turn of a busy main
//! thread makes, and the tick comes every 5 ms, so the kept form stays.
//!
//! A thread's check is 0.3 ns, 0.75 times a list's index, for each of the
//! five reads.
//!
//! Read on this box: a leader's tick at rest 1.7 to 1.9 ns (4.25 to 4.5
//! times a list's index); a stalled leader's tick that hands the group
//! away 44 to 48 ns, then, while its transfer may still run, 42 to 45 ns a
//! tick, and with no target 48 to 52 ns a tick. So a group a stalled
//! server leads adds about 40 ns a tick over a healthy one's 2 (the whole
//! step, run since it is never at rest), and about 48 with no target:
//! from the stall until the group's target wins, about an `election.ms`
//! when a follower can take it, and for as long as none can at worst.
//! (The rest case times `Heal::tick`, which Node calls at rest and which
//! gives nothing at once; the whole step at rest reads about 40 ns.)
//!
//! The walk for a target with none to find reads each seat's own fields
//! first, its answer's time, its match and its stalled flag, and the config
//! and the machine's row only for a seat that passes them, in place of a
//! walk that searched the seats twice more for each seat. Read beside that
//! walk in turn, the tick with no target took 48 to 52 ns, 119 to 130 times
//! a list's index, against 60 to 61 ns, 150 to 154 times; the hand-away and
//! the tick that waits the same within the swing. Tried and not kept: a
//! target's two checks the other way round (its answer before its row), the
//! same within the swing on every case.
//!
//! Ignored in the suite: run it alone with
//! `cargo test --release -p kernel --test watch_speed -- --ignored --nocapture`.

#![allow(clippy::print_stdout)]

extern crate alloc;

mod heals;

use core::hint::black_box;

use heals::{healthy, peer, Built, B, C, NOW, W};
use kernel::heal::{Facts, Heal, Opts, Out};
use kernel::watch::{Told, Verdict, Watch};
use wire::line::call::TAKE;

#[path = "common/timing.rs"]
mod timing;
use timing::{places, shown, time_alone, timed, Warm};

/// W, in milliseconds.
const WAIT: u64 = 2_000;

/// The hand-away's heal: its `won` 2 ms, its answers' time and its
/// machines' reach long, so each step may give the transfer again.
const OPTS: Opts = Opts { evict_ms: u64::MAX / 4, answer_ms: u64::MAX / 4, again_ms: 1_000, won_ms: 2 };

/// The fewest warming runs, and the most.
const WARM: Warm = (10, 60);

/// A case beside its yardstick: a line of its median time, its
/// yardstick's, and the median ratio.
fn read(name: &str, inputs: u32, case: impl FnMut() -> u128, yard: impl FnMut() -> u128) {
    let r = time_alone(WARM, case, yard);
    println!(
        "{name:<20} {:>6} ns, a list's index {:>6} ns, {} times; warmed {}, {inputs} inputs",
        shown(r.case),
        shown(r.yard),
        places(r.ratio),
        r.warmed,
    );
}

/// A heal's tick on a built world at `now`, its facts built as Node
/// builds them.
fn tick(b: &mut Built, now: u64) -> Option<Out> {
    let f = Facts {
        now,
        voters: &b.voters,
        learners: &b.learners,
        joint: false,
        config_at: b.config_at,
        applied: b.applied,
        commit: b.commit,
        machines: &b.machines,
        words: &b.words,
        home: &b.home,
        own: &b.own,
    };
    b.heal.tick(&f, &mut b.fx)
}

/// World `w` built, its heal made again with [`OPTS`] and fed as the world
/// feeds it, told `v`.
fn built(w: &W, v: Verdict) -> Built {
    let mut b = w.build();
    let mut heal = Heal::new(OPTS);
    heal.lead(b.applied);
    for &l in w.voters.iter().filter(|&&l| l != w.me) {
        heal.answer(peer(l), b.commit, w.stalled.contains(&l), NOW);
    }
    let mut told = Told::new();
    told.told(v);
    heal.stalled(told.hands_away());
    b.heal = heal;
    b
}

/// A take's record, the clock moved on a ms each time.
fn take(j: &mut Watch, at: &mut u64, inputs: u32) -> u128 {
    timed(inputs, |_| {
        *at += 1;
        if let Some(v) = black_box(&mut *j).called(black_box(TAKE), black_box(*at)) {
            black_box(v);
        }
    })
}

/// Another call's record (calls 1 and 4 in turn), which moves nothing.
fn other(j: &mut Watch, at: u64, inputs: u32) -> u128 {
    timed(inputs, |k| {
        let call = black_box(u8::try_from(k & 1).unwrap() * 3 + 1);
        if let Some(v) = black_box(&mut *j).called(call, black_box(at)) {
            black_box(v);
        }
    })
}

/// A wait while the judge already waits.
fn wait(j: &mut Watch, inputs: u32) -> u128 {
    timed(inputs, |k| {
        black_box(&mut *j).woke(black_box(NOW + u64::from(k & 1_023)));
    })
}

/// A healthy judge's tick, its wait not run out.
fn look(j: &mut Watch, inputs: u32) -> u128 {
    timed(inputs, |k| {
        if let Some(v) = black_box(&mut *j).tick(black_box(NOW + u64::from(k & 1_023))) {
            black_box(v);
        }
    })
}

/// A wait, a tick and a take.
fn round(j: &mut Watch, at: &mut u64, inputs: u32) -> u128 {
    timed(inputs, |_| {
        *at += 1;
        let now = black_box(*at);
        let w = black_box(&mut *j);
        w.woke(now);
        if let Some(v) = w.tick(now).or(w.called(TAKE, now)) {
            black_box(v);
        }
    })
}

/// One read of a thread's verdict a loop: `read` is a function item, so
/// each read is its own copy of the loop, inlined, never a call through a
/// pointer.
fn check(told: &Told, inputs: u32, read: impl Fn(&Told) -> bool) -> u128 {
    timed(inputs, |_| {
        black_box(read(black_box(told)));
    })
}

#[test]
#[ignore = "a timed reading: run alone, see the file's head"]
fn speed() {
    println!("sizes: Watch {} bytes, Told {}", size_of::<Watch>(), size_of::<Told>());
    let words: Vec<u64> = (0..4_096).collect();
    let mask = 1_023;
    let word = |inputs: u32| {
        let w = &words;
        move || {
            timed(inputs, |k| {
                black_box(w[black_box(usize::try_from(k).unwrap() & mask)]);
            })
        }
    };
    let inputs = 4_000_000;
    println!("the judge:");
    let (mut w, mut at) = (Watch::new(WAIT), NOW);
    read("take", inputs, || take(&mut w, &mut at, inputs), word(inputs));
    read("other call", inputs, || other(&mut w, at, inputs), word(inputs));
    let mut w = Watch::new(WAIT);
    w.woke(NOW);
    read("wait", inputs, || wait(&mut w, inputs), word(inputs));
    read("tick", inputs, || look(&mut w, inputs), word(inputs));
    assert!(!w.stalled(), "healthy throughout");
    let (mut w, mut at) = (Watch::new(WAIT), NOW);
    read("round", inputs, || round(&mut w, &mut at, inputs), word(inputs));
    assert!(!w.stalled(), "healthy throughout");

    println!("a thread's check, one read a loop:");
    let mut told = Told::new();
    told.told(Verdict::Stalled);
    read("told? stands", inputs, || check(&told, inputs, Told::stands), word(inputs));
    read("told? hands_away", inputs, || check(&told, inputs, Told::hands_away), word(inputs));
    read("told? keeps_awake", inputs, || check(&told, inputs, Told::keeps_awake), word(inputs));
    read("told? unhealthy", inputs, || check(&told, inputs, Told::unhealthy), word(inputs));
    read("told? busy", inputs, || check(&told, inputs, Told::busy), word(inputs));

    println!("a leader's heal at each tick, its facts built:");
    let inputs = 1_000_000;
    let mut b = built(&healthy(), Verdict::Healthy);
    assert_eq!(tick(&mut b, NOW), None, "rest");
    assert!(b.heal.at_rest(), "at rest");
    read(
        "rest",
        inputs,
        || {
            timed(inputs, |_| {
                if let Some(o) = tick(black_box(&mut b), black_box(NOW)) {
                    black_box(o);
                }
            })
        },
        word(inputs),
    );
    let mut b = built(&healthy(), Verdict::Stalled);
    let mut now = NOW;
    assert_eq!(tick(&mut b, now), Some(Out::Transfer { to: peer(B), hand_back: false }), "hand away");
    read(
        "hand away",
        inputs,
        || {
            timed(inputs, |_| {
                now += 2;
                if let Some(o) = tick(black_box(&mut b), black_box(now)) {
                    black_box(o);
                }
            })
        },
        word(inputs),
    );
    now += 2;
    assert_eq!(tick(&mut b, now), Some(Out::Transfer { to: peer(B), hand_back: false }), "hand away, timed");
    let mut b = built(&healthy(), Verdict::Stalled);
    assert_eq!(tick(&mut b, NOW), Some(Out::Transfer { to: peer(B), hand_back: false }), "handed");
    assert_eq!(tick(&mut b, NOW + 1), None, "handed: it waits");
    assert!(!b.heal.at_rest(), "handed: not at rest");
    read(
        "handed, waits",
        inputs,
        || {
            timed(inputs, |_| {
                if let Some(o) = tick(black_box(&mut b), black_box(NOW + 1)) {
                    black_box(o);
                }
            })
        },
        word(inputs),
    );
    let mut b = built(&W { stalled: vec![B, C], ..healthy() }, Verdict::Stalled);
    assert_eq!(tick(&mut b, NOW), None, "no target");
    assert!(!b.heal.at_rest(), "no target: it waits");
    read(
        "no target",
        inputs,
        || {
            timed(inputs, |_| {
                if let Some(o) = tick(black_box(&mut b), black_box(NOW)) {
                    black_box(o);
                }
            })
        },
        word(inputs),
    );
}
