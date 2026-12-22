//! Growth's, healing's and the hand-back's step takes no heap room at
//! rest, and a warm heal makes no heap call for a change like the last
//! (spec/HEAL.md 2.5 and 2.6; steps G5's later part, G8's and G9's speed).
//! The step runs at each tick of every group a process leads and at each
//! machine fact, so at rest it must be a few reads with no heap call; a
//! change writes its placement into the caller's room, which a warm heal
//! has already grown.
//!
//! The workspace forbids `unsafe`, in its tests too, so no counting
//! allocator can watch the heap calls (the kernel's DESIGN 7.3 item 12, as
//! `tests/alloc.rs` says). Two checks stand in, as `tests/home_room.rs`
//! has them:
//! - the code a step runs, in `src/heal.rs`, names no word that makes or
//!   gives back a heap block, but in `change`, whose one heap word writes
//!   a change's placement into [`Fx`], a list that keeps its room, which
//!   the second check watches; nor do the calls Node makes at each answer
//!   and each proposal, an ask or a lead hint; nor does the preferred
//!   member's ask (`Pull`, plain words with no list), nor the front's
//!   count but where an ask or a grant pushes into its lists;
//! - with the `tally` feature, one warm heal, its room and its caller's,
//!   steps through rounds of every change it gives (a placement with a
//!   pick, an add, a promotion, a removal, an update of the record, a
//!   dial, a place hint and a gone hint written), each round on the same
//!   worlds, and holds the same room (`Heal::room`, `Fx::room`,
//!   `Codes::room`) through 100 rounds, and then through a long term of
//!   1,000 turns of answers, gone hints and steps after one gain; and a
//!   warm front's count, through 100 rounds of asks, withdraws, grants
//!   and returns, holds the same room (`Cap::room`). Run as the kernel's
//!   alloc test is:
//!   `cargo test --release -p kernel --features switch,tally --test heal_room`.

extern crate alloc;

mod heals;

/// Words that make a heap block of their own, or give one back; as
/// `tests/home_room.rs` lists them.
const HEAP: &[&str] = &[
    "vec!",
    "Vec::",
    "String",
    "Box",
    "BTreeMap",
    "BTreeSet",
    "with_capacity",
    "collect",
    "to_vec",
    "to_owned",
    "to_string",
    "format!",
    ".clone()",
    "insert(",
    "entry(",
    "from(",
    ".into()",
    "shrink_to",
    "split_off",
    "drop(",
    "mem::take",
    "mem::replace",
    "resize",
    "push",
    "extend",
];

/// The body of the function whose head starts with `head`, to its closing
/// brace at the head's indent.
fn body<'a>(text: &'a str, head: &str) -> &'a str {
    let at = text.find(head).unwrap_or_else(|| panic!("`{head}` is in heal.rs"));
    let line_start = text[..at].rfind('\n').map_or(0, |n| n + 1);
    let indent = &text[line_start..at];
    let close = format!("\n{indent}}}\n");
    let end = text[at..].find(&close).unwrap_or_else(|| panic!("`{head}` closes"));
    &text[at..at + end]
}

/// The heap words a body's code names, comments left out. A number's
/// widening (`u64::from(`) or narrowing (`u32::try_from(`) makes no
/// block, so it is not read as `from(`.
fn heap_words(body: &str) -> Vec<String> {
    let mut found = Vec::new();
    for line in body.lines() {
        let mut code = line.split("//").next().unwrap().to_string();
        for widen in ["u16::from(", "u32::from(", "u64::from(", "u32::try_from("] {
            code = code.replace(widen, "");
        }
        for word in HEAP {
            if code.contains(word) {
                found.push(format!("`{word}`: {}", line.trim()));
            }
        }
    }
    found
}

#[test]
fn a_step_names_no_heap_word() {
    let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/heal.rs")).unwrap();
    for head in [
        "pub fn step(",
        "pub fn tick(",
        "pub fn at_rest(",
        "pub fn proposed(",
        "pub fn dropped(",
        "pub fn runs(",
        "pub fn clear(",
        "fn record(",
        "fn pick(",
        "fn dial(",
        "fn dial_waits(",
        "fn count(",
        "fn ready(",
        "fn holds(",
        "fn leaving(",
        "fn retiring(&self",
        "fn gone(",
        "fn gone_row(",
        "fn reached(",
        "fn row<",
        "fn member(",
        "fn retiring(n",
        "fn full(",
        "fn rank(",
        "pub fn asked(",
        "pub fn lead_hint(",
        "fn transfer(",
        "fn hint_record(",
        "fn hint_stands(",
        "fn target(",
        "fn barred(",
        "fn caught_up(",
        "fn voter(",
        "fn wants(f",
        "fn halved(",
        "fn busy(",
        "pub fn returned(",
        "pub fn withdrawn(",
        "pub fn held(",
        "pub fn waiting(",
    ] {
        let found = heap_words(body(&text, head));
        assert!(found.is_empty(), "{head}: {}", found.join("\n"));
    }
    // The preferred member's ask, every call.
    let pull = &text[text.find("impl Pull {").expect("Pull's calls")..];
    for head in [
        "pub fn new(",
        "pub fn step(",
        "pub fn granted(",
        "pub fn takes(",
        "pub fn wrote(",
        "pub fn writes(",
        "pub fn due(",
        "pub fn state(",
        "pub fn close(",
        "fn settle(",
        "fn idle(",
        "fn to(",
        "fn back(",
    ] {
        let found = heap_words(body(pull, head));
        assert!(found.is_empty(), "Pull's {head}: {}", found.join("\n"));
    }
    // `answer` and `refused` push only a seat they have not made: once an
    // answer, the seat found first.
    for head in ["pub fn answer(", "pub fn refused("] {
        let answer = body(&text, head);
        let found = answer.find("iter_mut().find(").expect("an answer finds the seat");
        let pushed = answer.find("push(").expect("an answer makes a seat");
        assert!(found < pushed, "{head} finds the seat before it makes one");
    }
    // The scan can fail: each planted line is found.
    for planted in [
        "let v = Vec::new();",
        "let s = String::from(a);",
        "self.seats.push(s);",
        "fx.placement.extend_from_slice(p);",
        "let w = m.clone();",
        "let b = Box::from(u64::from(a));",
    ] {
        let text = format!("    pub fn step(&self) {{\n        {planted}\n    }}\n");
        assert!(!heap_words(body(&text, "pub fn step(")).is_empty(), "the scan missed `{planted}`");
    }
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
                b.codes.said(n, &heals::HASH);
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
        heal.room() + fx.room() + built.iter().map(|b| b.codes.room()).sum::<u64>()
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
