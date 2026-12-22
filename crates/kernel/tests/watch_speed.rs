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
//! - `told?`: a thread's check (`Told::hands_away`, `stands`, `unhealthy`
//!   and `busy` in turn): a field read;
//! - `rest`: a healthy leader's step at rest on healing's healthy world,
//!   for scale;
//! - `hand away`: a stalled leader's step that gives the transfer, the
//!   heal's `won` 2 ms and its answers' time long, so each step may give
//!   it again, the clock moved on 2 ms after each;
//! - `no target`: a stalled leader's step whose followers all said they
//!   are stalled, so it leads on and waits.
//!
//! The yardstick of each is one index into a plain list of words, the
//! floor of any input. Each run of a case is timed right after a run of
//! its yardstick, so a swing of the shared box moves both, and the line
//! prints the median of 5 of each and the median of the 5 ratios. Before
//! the 5, the case and the yardstick run in turn until the case's time
//! holds within 5 % from one run to the next (at most 30 runs). The inputs
//! go through `black_box`, so none is worked out ahead.
//!
//! The faster form tried for the judge, and kept: the verdict held in
//! `due` (`u64::MAX - 1` while stalled, a time no tick reaches) and the
//! last take `u64::MAX` before the first, in place of a `bool` and an
//! `Option` (`Plain` below, the first form, read beside the kept one in
//! turn): 24 bytes in place of 40, and a take that reads one field and
//! writes two. Read on this box six times in both orders, the take took
//! 0.9 to 1.5 ns, 1.8 to 2.5 times a list's index, against 1.3 to 2.1 ns,
//! 2.5 to 3.25 times; a round 1.0 to 1.1 ns against 1.2 in the runs the
//! box did not swing; the wait, the tick and another call the same within
//! the swing (0.5 to 0.8 ns, 1.2 to 2 times).
//!
//! Read on this box, the leader's step at rest took about 40 ns, the
//! hand-away 45 to 48 and the step with no target 57 to 63: what they add
//! to the step at rest is the walk of the followers for a target. A
//! healthy leader's step reads the verdict as one field.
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
/// the last take in an `Option`.
#[derive(Clone, Copy)]
struct Plain {
    wait_ms: u64,
    due: u64,
    took: Option<u64>,
    stalled: bool,
}

impl Plain {
    fn new(wait_ms: u64) -> Plain {
        Plain { wait_ms, due: NEVER, took: None, stalled: false }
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
        Some(Verdict::Stalled)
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

/// A case and its yardstick in turn until the case's time holds within 5
/// %, then 5 of each: the medians and the median ratio.
fn read(name: &str, inputs: u32, mut case: impl FnMut() -> u128, mut yard: impl FnMut() -> u128) {
    let mut last = u128::MAX;
    let mut warmed = 0;
    while warmed < 30 {
        black_box(yard());
        let took = case();
        warmed += 1;
        if warmed >= 3 && took.abs_diff(last) * 20 <= last {
            break;
        }
        last = took;
    }
    let (mut times, mut yards, mut ratios) = (Vec::new(), Vec::new(), Vec::new());
    for _ in 0..5 {
        let y = yard().max(1);
        let took = case();
        times.push(took);
        yards.push(y);
        ratios.push(took * 100 / y);
    }
    let ratio = median(ratios);
    println!(
        "{name:<16} {:>6} ns, a list's index {:>6} ns, {}.{:02} times; warmed {warmed}, {inputs} inputs",
        shown(median(times)),
        shown(median(yards)),
        ratio / 100,
        ratio % 100,
    );
}

/// A heal's step on a built world at `now`.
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
    for form in ["kept", "plain"] {
        println!("the judge, {form}:");
        let mut watch = Watch::new(WAIT);
        let mut plain = Plain::new(WAIT);
        let kept = form == "kept";
        let mut at = NOW;
        read(
            "take",
            inputs,
            || {
                timed(inputs, |_| {
                    at += 1;
                    let v = if kept {
                        black_box(&mut watch).called(black_box(TAKE), black_box(at))
                    } else {
                        black_box(&mut plain).called(black_box(TAKE), black_box(at))
                    };
                    if let Some(v) = v {
                        black_box(v);
                    }
                })
            },
            word(inputs),
        );
        read(
            "other call",
            inputs,
            || {
                timed(inputs, |k| {
                    let call = black_box(u8::try_from(k & 1).unwrap() * 3 + 1);
                    let v = if kept {
                        black_box(&mut watch).called(call, black_box(at))
                    } else {
                        black_box(&mut plain).called(call, black_box(at))
                    };
                    if let Some(v) = v {
                        black_box(v);
                    }
                })
            },
            word(inputs),
        );
        watch.woke(NOW);
        plain.woke(NOW);
        read(
            "wait",
            inputs,
            || {
                timed(inputs, |k| {
                    let now = black_box(NOW + u64::from(k & 1_023));
                    if kept {
                        black_box(&mut watch).woke(now);
                    } else {
                        black_box(&mut plain).woke(now);
                    }
                })
            },
            word(inputs),
        );
        read(
            "tick",
            inputs,
            || {
                timed(inputs, |k| {
                    let now = black_box(NOW + u64::from(k & 1_023));
                    let v = if kept { black_box(&mut watch).tick(now) } else { black_box(&mut plain).tick(now) };
                    if let Some(v) = v {
                        black_box(v);
                    }
                })
            },
            word(inputs),
        );
        assert!(!watch.stalled(), "{form}: healthy throughout");
        let mut at = NOW;
        read(
            "round",
            inputs,
            || {
                timed(inputs, |_| {
                    at += 1;
                    let now = black_box(at);
                    let (a, b) = if kept {
                        let w = black_box(&mut watch);
                        w.woke(now);
                        (w.tick(now), w.called(TAKE, now))
                    } else {
                        let w = black_box(&mut plain);
                        w.woke(now);
                        (w.tick(now), w.called(TAKE, now))
                    };
                    if let Some(v) = a.or(b) {
                        black_box(v);
                    }
                })
            },
            word(inputs),
        );
        assert!(!watch.stalled(), "{form}: healthy throughout");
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
    }

    println!("a thread's check:");
    let mut told = Told::new();
    told.told(Verdict::Stalled);
    read(
        "told?",
        inputs,
        || {
            timed(inputs, |k| {
                let t = black_box(&told);
                black_box(match k & 3 {
                    0 => t.hands_away(),
                    1 => t.stands(),
                    2 => t.unhealthy(),
                    _ => t.busy(),
                });
            })
        },
        word(inputs),
    );

    println!("the leader's step:");
    let inputs = 1_000_000;
    let mut b = built(&healthy(), Verdict::Healthy);
    assert_eq!(step(&mut b, NOW), None, "rest");
    read(
        "rest",
        inputs,
        || {
            timed(inputs, |_| {
                if let Some(o) = step(black_box(&mut b), black_box(NOW)) {
                    black_box(o);
                }
            })
        },
        word(inputs),
    );
    let mut b = built(&healthy(), Verdict::Stalled);
    let mut now = NOW;
    assert_eq!(step(&mut b, now), Some(Out::Transfer { to: peer(B), hand_back: false }), "hand away");
    read(
        "hand away",
        inputs,
        || {
            timed(inputs, |_| {
                now += 2;
                if let Some(o) = step(black_box(&mut b), black_box(now)) {
                    black_box(o);
                }
            })
        },
        word(inputs),
    );
    now += 2;
    assert_eq!(step(&mut b, now), Some(Out::Transfer { to: peer(B), hand_back: false }), "hand away, timed");
    let mut b = built(&W { stalled: vec![B, C], ..healthy() }, Verdict::Stalled);
    assert_eq!(step(&mut b, NOW), None, "no target");
    assert!(!b.heal.at_rest(), "no target: it waits");
    read(
        "no target",
        inputs,
        || {
            timed(inputs, |_| {
                if let Some(o) = step(black_box(&mut b), black_box(NOW)) {
                    black_box(o);
                }
            })
        },
        word(inputs),
    );
}
