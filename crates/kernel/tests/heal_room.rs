//! Growth's, healing's and the hand-back's step takes no heap room at
//! rest, and a warm heal makes no heap call for a change like the last
//! (spec/HEAL.md 2.5 and 2.6).
//! The step runs at each tick of every group a process leads and at each
//! machine fact, so at rest it must be a few reads with no heap call; a
//! change writes its placement into the caller's room, which a warm heal
//! has already grown.
//!
//! Two checks stand in for watching the heap calls (`scan::heap` says why):
//! - the code in `src/heal/` names no word that makes or gives back a
//!   heap block, but where the test says why: a hint or a `HELLO` taken, a
//!   seat made, a change's placement, the front's lists;
//! - with the `tally` feature, one warm heal, its room and its caller's,
//!   steps through rounds of every change it gives (a placement with a
//!   pick, an add, a promotion, a removal, an update of the record, a
//!   dial, a place hint and a gone hint written), each round on the same
//!   worlds, and holds the same room (`Heal::room`, `Fx::room`,
//!   `Words::room`) through 100 rounds, and then through a long term of
//!   1,000 turns of answers, gone hints and steps after one gain; and a
//!   warm front's count, through 100 rounds of asks, withdraws, grants
//!   and returns, holds the same room (`Cap::room`).

extern crate alloc;

use scan::heap::Source;

mod heals;

#[test]
fn a_step_names_no_heap_word() {
    let root = env!("CARGO_MANIFEST_DIR");
    let list = "a front's list, which the room check below watches";
    // Each file's items that may name a heap word, and why. Every `.rs`
    // file of `src/heal/` is read: one this list does not name may name
    // none.
    let left_out: &[(&str, &[(&str, &str)])] = &[
        (
            "heal/mod.rs",
            &[
                ("-> Heal {", "made once a gain"),
                ("pub fn answer(", "a new seat, once a voter, a refused answer's too: below"),
                ("pub fn gone_hint(", "a planner's hint, in a list of at most `HINTS`"),
                ("pub fn place_hint(", "the same, in a list that keeps its room"),
                ("fn change(", "a change's placement, written into `Fx`, which the room check below watches"),
            ],
        ),
        (
            "heal/words.rs",
            &[
                ("fn row(", "a new machine's row, once: `said`, `listed` and `spoke` make it here"),
                (
                    "pub fn said(",
                    "a machine's code hashes, once a `HELLO` or a listing, into a row that keeps its room",
                ),
                ("pub fn listed(", "a new machine's listing time, once: a listing names it"),
                (
                    "pub fn spoke(",
                    "a machine's versions, once a `HELLO`, into a row that keeps its room (`tests/stop_room.rs`)",
                ),
            ],
        ),
        ("heal/cap.rs", &[("-> Cap {", "made once"), ("pub fn ask(", list), ("pub fn grant(", list)]),
    ];
    let mut files = Vec::new();
    scan::sources(&std::path::Path::new(root).join("src/heal"), "heal/", &mut files);
    for (file, _) in left_out {
        assert!(files.iter().any(|(f, _)| f == file), "{file} is in src/heal/");
    }
    for (file, _) in &files {
        let items = left_out.iter().find(|(f, _)| f == file).map_or(&[][..], |(_, items)| *items);
        Source::of(root, file).none_but(items, &[]);
    }
    // `answer` pushes only a seat it has not made: once an answer, the seat
    // found first.
    let answer = Source::of(root, "heal/mod.rs").item("pub fn answer(");
    let found = answer.find("iter_mut().find(").expect("an answer finds the seat");
    let pushed = answer.find("push(").expect("an answer makes a seat");
    assert!(found < pushed, "an answer finds the seat before it makes one");
}

/// With the tally: one warm heal, stepped through rounds of every change
/// it gives on the same worlds, each world's step after a gain, its
/// members' answers and its hints, holds the same room, its own, its
/// caller's and the code tables', through 100 rounds and a long term.
#[cfg(feature = "tally")]
#[test]
fn a_warm_heal_takes_no_room_on_a_change_like_the_last() {
    use heals::{healthy, peer, peers, updated, St, A, B, C, D, E, NOW, OPTS, UP, W};
    use kernel::heal::{Fx, Heal, Out};

    let c_gone = || healthy().st(C, St::Gone).with(D, UP);
    let healed = || W {
        placement: vec![A, B, D],
        placed_at: 11,
        record: Some(updated(&[A, B, C], &[], &[A, B, D], 11)),
        ..c_gone()
    };
    let learning = || W {
        learners: vec![D],
        config_at: 13,
        applied: 13,
        commit: 13,
        record: Some(updated(&[A, B, C], &[D], &[A, B, D], 13)),
        ..healed()
    };
    let four = W { voters: vec![A, B, C, D], learners: vec![], config_at: 14, applied: 14, commit: 14, ..learning() };
    let behind = W { record: Some(updated(&[A, B], &[C], &[A, B, C], 8)), ..healthy() };
    let abd = peers(&[A, B, D]);
    // Each world, its hints, and the change it gives, `None` at rest.
    struct Case {
        w: W,
        gone: Vec<u64>,
        place: Vec<u64>,
        ask: Option<u64>,
        hint: u64,
        want: Option<Out>,
        placement: Vec<u64>,
    }
    let case = |w: W, want: Option<Out>, placement: &[u64]| Case {
        w,
        gone: Vec::new(),
        place: Vec::new(),
        ask: None,
        hint: 0,
        want,
        placement: placement.to_vec(),
    };
    // Twenty gone hints for machines the table does not hold: the list's
    // bound of 16, its oldest dropped, as each comes.
    let many: Vec<u64> = (0..20u64).map(|k| 0xfeed_0000 + k).collect();
    let mut cases = vec![
        case(healthy().with(D, UP), None, &[]),
        case(c_gone(), Some(Out::Place), &abd),
        case(healed(), Some(Out::Learner(peer(D))), &[]),
        case(learning(), Some(Out::Promote(peer(D))), &[]),
        case(four, Some(Out::Remove(peer(C))), &[]),
        case(behind, Some(Out::Update { at: 10 }), &[]),
        case(healthy().st(C, St::Gone).st(D, St::Listed).with(E, UP), Some(Out::Place), &peers(&[A, B, E])),
        Case { place: abd.clone(), ..case(healthy().with(D, UP), Some(Out::Place), &abd) },
        Case { gone: vec![peer(C)], ..case(healthy().st(C, St::Down(10)).with(D, UP), Some(Out::Place), &abd) },
        Case { gone: many, ..case(healthy().with(D, UP), None, &[]) },
        // A hand-back, a lead hint's record and its transfer.
        Case {
            ask: Some(peer(B)),
            ..case(W { preferred: Some(B), ..healthy() }, Some(Out::Transfer { to: peer(B), hand_back: true }), &[])
        },
        Case { hint: peer(C), ..case(W { preferred: Some(B), ..healthy() }, Some(Out::Hint(peer(C))), &[]) },
        Case {
            hint: peer(C),
            ..case(W { preferred: Some(C), ..healthy() }, Some(Out::Transfer { to: peer(C), hand_back: false }), &[])
        },
    ];
    // A dial: the one spare known only by the directory.
    let dial = healthy().st(C, St::Gone).st(D, St::Listed);
    let n = dial.build().machines.server(peer(D)).unwrap();
    cases.push(case(dial, Some(Out::Dial(n)), &[]));
    let mut built: Vec<_> = cases.iter().map(|c| c.w.build()).collect();

    let mut heal = Heal::new(OPTS);
    let mut fx = Fx::new();
    let round = |heal: &mut Heal, fx: &mut Fx, built: &mut Vec<heals::Built>| {
        for (c, b) in cases.iter().zip(built.iter_mut()) {
            let rows: Vec<u32> = b.machines.rows().map(|(n, _)| n).collect();
            for n in rows {
                b.words.said(n, &heals::HASH);
            }
            heal.lead(b.applied);
            for &p in b.voters.iter().chain(&b.learners) {
                heal.answer(p, b.commit, false, NOW);
            }
            for &p in &c.gone {
                heal.gone_hint(p);
            }
            if !c.place.is_empty() {
                heal.place_hint(&c.place);
            }
            if let Some(p) = c.ask {
                heal.asked(p, NOW);
            }
            if c.hint != 0 {
                heal.lead_hint(c.hint);
            }
            let out = heal.step(&b.facts(NOW), fx);
            assert_eq!(out, c.want, "{:?}", c.w);
            if out == Some(Out::Place) {
                assert_eq!(fx.placement, c.placement, "the placement");
            }
            assert_eq!(heal.at_rest(), out.is_none(), "at rest when it gives nothing");
            if c.hint != 0 {
                // A hint is kept until done; the next gain forgets it.
                heal.lead(b.applied);
            }
            if out.is_some() {
                heal.dropped();
            }
        }
    };
    let room = |heal: &Heal, fx: &Fx, built: &[heals::Built]| {
        heal.room() + fx.room() + built.iter().map(|b| b.words.room()).sum::<u64>()
    };
    round(&mut heal, &mut fx, &mut built);
    round(&mut heal, &mut fx, &mut built);
    let warm = room(&heal, &fx, &built);
    assert!(warm > 0, "the heal holds room");
    for k in 2..100 {
        round(&mut heal, &mut fx, &mut built);
        assert_eq!(room(&heal, &fx, &built), warm, "round {k}: the room");
    }
    // A long term on the healthy world: one gain, then at each of 1,000
    // turns every voter's answer, a gone hint for a new machine the table
    // does not hold, a step and a tick, time passing. Its seats and its
    // hints, at their bound, keep the room the rounds left.
    let b = &built[0];
    heal.lead(b.applied);
    for k in 0..1_000u64 {
        let now = NOW + k;
        for &p in &b.voters {
            heal.answer(p, b.commit + k, false, now);
        }
        heal.gone_hint(0xbeef_0000 + k);
        assert_eq!(heal.step(&b.facts(now), &mut fx), None, "turn {k}: the step");
        assert_eq!(heal.tick(&b.facts(now), &mut fx), None, "turn {k}: the tick");
        assert!(heal.at_rest(), "turn {k}: at rest");
        assert_eq!(room(&heal, &fx, &built), warm, "turn {k}: the room");
    }
}

/// With the tally: a warm front's count, through rounds of asks past its
/// cap, withdraws, grants until it gives none, and returns, holds the same
/// room.
#[cfg(feature = "tally")]
#[test]
fn a_warm_front_takes_no_room_on_a_round_like_the_last() {
    use kernel::heal::{Cap, Key};

    let mut cap = Cap::new(4);
    let round = |cap: &mut Cap| {
        for g in 0..64u16 {
            cap.ask(Key { resource: u64::from(g % 3), group: g }, u64::from(g % 7), u64::from(g) * 300);
        }
        // A fifth of them withdrawn, their copies closed while they wait.
        for g in (0..64u16).step_by(5) {
            assert!(cap.withdrawn(Key { resource: u64::from(g % 3), group: g }), "a withdraw finds its ask");
        }
        let mut given = 13;
        while given < 64 {
            let mut held = Vec::new();
            while let Some(k) = cap.grant() {
                held.push(k);
            }
            assert!(cap.held() <= 4, "the cap");
            given += held.len();
            for k in held {
                assert!(cap.returned(k), "a return finds its place");
            }
        }
        assert_eq!((cap.held(), cap.waiting()), (0, 0), "every place back");
    };
    round(&mut cap);
    let warm = cap.room();
    assert!(warm > 0, "the count holds room");
    for k in 1..100 {
        round(&mut cap);
        assert_eq!(cap.room(), warm, "round {k}: the room");
    }
}
