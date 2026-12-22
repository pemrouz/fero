//! The watchdog's timed reading (spec/HEAL.md 2.8; step G12's kernel
//! half). The front records every line call and looks at each tick, and
//! each kernel thread reads its verdict at every record it guards, so each
//! must cost a nanosecond or two: a take's record a field write or two, a
//! healthy tick one compare, a thread's check one field read. A reading,
//! never a bar: every number it prints is provisional until the quiet
//! machine reads it.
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
//! 60. The judge's two forms are read in pairs: warmed together, then in
//! each of the 5 rounds both run, each after its own yardstick, the kept
//! form first in rounds 1, 3 and 5 and the first form first in 2 and 4,
//! so neither always runs second on a warm cache. The inputs go through
//! `black_box`, so none is worked out ahead, and each case is its own
//! inlined loop, never a call through a function pointer.
//!
//! The faster form tried for the judge, and kept: the verdict held in
//! `due` (`u64::MAX - 1` while stalled, a time no tick reaches) and the
//! last take `u64::MAX` before the first, in place of a `bool` and an
//! `Option` (`Plain` below, the first form): 32 bytes in place of 48,
//! each with its count of changes since the step's review (24 and 40
//! before), and a take that reads one field and writes two. Read in
//! pairs, the order changed every round (since the step's review: before,
//! the kept form always ran first and warming stopped after 3 runs), the
//! take took 1.1 to 1.2 ns, 2.75 to 3.0 times a list's index, against 1.4
//! to 1.5, 3.5 to 3.75 times; the tick 0.5 against 0.5 to 0.6; another
//! call and the wait the same (0.5 to 0.7 ns); but the round 1.2 to 1.4
//! ns against 1.1 to 1.2. The round's loss is the kept form's guard at the
//! clock's far end in `Watch::woke` (a wait's end held below the stalled
//! mark), which the first form does not need: with the guard taken out,
//! tried and not kept, the round is the same as the first form's; with
//! the guard as a wrapping add and a compare it still loses. The take is
//! the line call every turn of a busy main thread makes, and the tick
//! comes every 5 ms, so the kept form stays.
//!
//! A thread's check is 0.3 ns, 0.75 times a list's index, for each of the
//! five reads (since the step's review: the first reading timed a 4-way
//! `match` beside the read, 0.7 ns).
//!
//! Read on this box: a leader's tick at rest 1.7 to 1.9 ns (4.25 to 4.5
//! times a list's index); a stalled leader's tick that hands the group
//! away 44 to 48 ns, then, while its transfer may still run, 42 to 45 ns a
//! tick, and with no target 48 to 52 ns a tick. So a group a stalled
//! server leads adds about 40 ns a tick over a healthy one's 2 (the whole
//! step, run since it is never at rest), and about 48 with no target:
//! from the stall until the group's target wins, about an `election.ms`
//! when a follower can take it, and for as long as none can at worst.
//! (The first reading timed the step at rest, about 40 ns, as the rest
//! case: but at rest Node calls `Heal::tick`, which gives nothing at
//! once.)
//!
//! The walk for a target with none to find (since the step's review)
//! reads each seat's own fields first, its answer's time, its match and
//! its stalled flag, and the config and the machine's row only for a seat
//! that passes them; it searched the seats twice more for each seat
//! before. Read with the old walk in turn, the tick with no target took
//! 48 to 52 ns, 119 to 130 times a list's index, against 60 to 61 ns, 150
//! to 154 times; the hand-away and the tick that waits the same within
//! the swing. Tried and not kept: a target's two checks the other way
//! round (its answer before its row), the same within the swing on every
//! case.
//!
//! Ignored in the suite: run it alone with
//! `cargo test --release -p kernel --test watch_speed -- --ignored --nocapture`.

#![allow(clippy::print_stdout)]

extern crate alloc;

mod heals;

use core::hint::black_box;
use std::time::Instant;

use heals::{healthy, peer, Built, B, C, NOW, W};
use kernel::heal::{Facts, Heal, Opts, Out};
use kernel::watch::{Told, Verdict, Watch, NEVER, TAKE};

/// W, in milliseconds.
const WAIT: u64 = 2_000;

/// The hand-away's heal: its `won` 2 ms, its answers' time and its
/// machines' reach long, so each step may give the transfer again.
const OPTS: Opts =
    Opts { evict_ms: u64::MAX / 4, answer_ms: u64::MAX / 4, again_ms: 1_000, settle_ms: 30_000, won_ms: 2 };

/// The first form, read beside the kept one: the verdict in a `bool` and
/// the last take in an `Option`, with the kept form's count of changes.
#[derive(Clone, Copy)]
struct Plain {
    wait_ms: u64,
    due: u64,
    took: Option<u64>,
    stalled: bool,
    flips: u64,
}

impl Plain {
    fn new(wait_ms: u64) -> Plain {
        Plain { wait_ms, due: NEVER, took: None, stalled: false, flips: 0 }
    }

    #[inline]
    fn called(&mut self, call: u8, now: u64) -> Option<Verdict> {
        if call != TAKE {
            return None;
        }
        self.took = Some(now);
        self.due = NEVER;
        if self.stalled {
            self.stalled = false;
            self.flips += 1;
            return Some(Verdict::Healthy);
        }
        None
    }

    #[inline]
    fn woke(&mut self, now: u64) {
        if self.due == NEVER && !self.stalled {
            self.due = now.saturating_add(self.wait_ms);
        }
    }

    #[inline]
    fn tick(&mut self, now: u64) -> Option<Verdict> {
        if now < self.due {
            return None;
        }
        self.due = NEVER;
        self.stalled = true;
        self.flips += 1;
        Some(Verdict::Stalled)
    }
}

/// The calls the timed cases make, so one case times either form.
trait Judge {
    fn called(&mut self, call: u8, now: u64) -> Option<Verdict>;
    fn woke(&mut self, now: u64);
    fn tick(&mut self, now: u64) -> Option<Verdict>;
}

impl Judge for Watch {
    #[inline]
    fn called(&mut self, call: u8, now: u64) -> Option<Verdict> {
        Watch::called(self, call, now)
    }

    #[inline]
    fn woke(&mut self, now: u64) {
        Watch::woke(self, now);
    }

    #[inline]
    fn tick(&mut self, now: u64) -> Option<Verdict> {
        Watch::tick(self, now)
    }
}

impl Judge for Plain {
    #[inline]
    fn called(&mut self, call: u8, now: u64) -> Option<Verdict> {
        Plain::called(self, call, now)
    }

    #[inline]
    fn woke(&mut self, now: u64) {
        Plain::woke(self, now);
    }

    #[inline]
    fn tick(&mut self, now: u64) -> Option<Verdict> {
        Plain::tick(self, now)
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

/// One line: a case's median time, its yardstick's, and the median ratio.
fn line(name: &str, times: Vec<u128>, yards: Vec<u128>, ratios: Vec<u128>, warmed: u32, inputs: u32) {
    let ratio = median(ratios);
    println!(
        "{name:<20} {:>6} ns, a list's index {:>6} ns, {}.{:02} times; warmed {warmed}, {inputs} inputs",
        shown(median(times)),
        shown(median(yards)),
        ratio / 100,
        ratio % 100,
    );
}

/// A case, warmed, then 5 rounds of its yardstick and it: the medians and
/// the median ratio.
fn read(name: &str, inputs: u32, mut case: impl FnMut() -> u128, mut yard: impl FnMut() -> u128) {
    let warmed = warm(&mut [&mut case], &mut yard);
    let (mut times, mut yards, mut ratios) = (Vec::new(), Vec::new(), Vec::new());
    for _ in 0..5 {
        let y = yard().max(1);
        let took = case();
        times.push(took);
        yards.push(y);
        ratios.push(took * 100 / y);
    }
    line(name, times, yards, ratios, warmed, inputs);
}

/// The kept form and the first, warmed together, then 5 rounds, each
/// form's run right after a run of its yardstick, the order changed every
/// round (kept first in rounds 1, 3 and 5, the first form first in 2 and
/// 4), so neither form is always the one that runs on a warmer cache.
fn pair(
    name: &str,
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
    line(&format!("{name}, kept"), kt, ky, kr, warmed, inputs);
    line(&format!("{name}, first"), ft, fy, fr, warmed, inputs);
}

/// A heal's tick on a built world at `now`, its facts built as Node
/// builds them.
fn tick(b: &mut Built, now: u64) -> Option<Out> {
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
fn take(j: &mut impl Judge, at: &mut u64, inputs: u32) -> u128 {
    timed(inputs, |_| {
        *at += 1;
        if let Some(v) = black_box(&mut *j).called(black_box(TAKE), black_box(*at)) {
            black_box(v);
        }
    })
}

/// Another call's record (calls 1 and 4 in turn), which moves nothing.
fn other(j: &mut impl Judge, at: u64, inputs: u32) -> u128 {
    timed(inputs, |k| {
        let call = black_box(u8::try_from(k & 1).unwrap() * 3 + 1);
        if let Some(v) = black_box(&mut *j).called(call, black_box(at)) {
            black_box(v);
        }
    })
}

/// A wait while the judge already waits.
fn wait(j: &mut impl Judge, inputs: u32) -> u128 {
    timed(inputs, |k| {
        black_box(&mut *j).woke(black_box(NOW + u64::from(k & 1_023)));
    })
}

/// A healthy judge's tick, its wait not run out.
fn look(j: &mut impl Judge, inputs: u32) -> u128 {
    timed(inputs, |k| {
        if let Some(v) = black_box(&mut *j).tick(black_box(NOW + u64::from(k & 1_023))) {
            black_box(v);
        }
    })
}

/// A wait, a tick and a take.
fn round(j: &mut impl Judge, at: &mut u64, inputs: u32) -> u128 {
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
    println!("sizes: Watch {} bytes, Plain {}, Told {}", size_of::<Watch>(), size_of::<Plain>(), size_of::<Told>());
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
    println!("the judge, the kept form and the first in turn:");
    let (mut kw, mut fw) = (Watch::new(WAIT), Plain::new(WAIT));
    let (mut ka, mut fa) = (NOW, NOW);
    pair("take", inputs, || take(&mut kw, &mut ka, inputs), || take(&mut fw, &mut fa, inputs), word(inputs));
    pair("other call", inputs, || other(&mut kw, ka, inputs), || other(&mut fw, fa, inputs), word(inputs));
    let (mut kw, mut fw) = (Watch::new(WAIT), Plain::new(WAIT));
    kw.woke(NOW);
    fw.woke(NOW);
    pair("wait", inputs, || wait(&mut kw, inputs), || wait(&mut fw, inputs), word(inputs));
    pair("tick", inputs, || look(&mut kw, inputs), || look(&mut fw, inputs), word(inputs));
    assert!(!kw.stalled() && !fw.stalled, "healthy throughout");
    let (mut kw, mut fw) = (Watch::new(WAIT), Plain::new(WAIT));
    let (mut ka, mut fa) = (NOW, NOW);
    pair("round", inputs, || round(&mut kw, &mut ka, inputs), || round(&mut fw, &mut fa, inputs), word(inputs));
    assert!(!kw.stalled() && !fw.stalled, "healthy throughout");
    // The forms give the same verdicts.
    let (mut w, mut l) = (Watch::new(WAIT), Plain::new(WAIT));
    for (k, now) in [NOW, NOW + 1, NOW + WAIT, NOW + WAIT + 1, NOW + 2 * WAIT].into_iter().enumerate() {
        w.woke(now);
        l.woke(now);
        assert_eq!(w.tick(now + WAIT), l.tick(now + WAIT), "{k}: the tick");
        if k % 2 == 1 {
            assert_eq!(w.called(TAKE, now + WAIT), l.called(TAKE, now + WAIT), "{k}: the take");
        }
    }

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
