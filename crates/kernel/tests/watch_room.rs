//! The watchdog takes no heap room (spec/HEAL.md 2.8; step G12's speed).
//! The front records every line call and looks at each tick, and each
//! kernel thread reads its verdict at every record it guards, so none of
//! it may make a heap call; a stalled leader's step that hands its group
//! away runs at each tick of every group it leads.
//!
//! The workspace forbids `unsafe`, in its tests too, so no counting
//! allocator can watch the heap calls (the kernel's DESIGN 7.3 item 12, as
//! `tests/alloc.rs` says). Three checks stand in, as `tests/heal_room.rs`
//! has them:
//! - `Watch` and `Told` are `Copy`, so they hold no heap block at all;
//! - the code in `src/watch.rs`, and the calls and the hand-away it adds
//!   to `src/heal.rs`, name no word that makes or gives back a heap block
//!   (`tests/heal_room.rs` scans the rest of the step);
//! - with the `tally` feature, warm heals, each leading a world whose
//!   hand-away gives a transfer or waits, told stalled and healthy again
//!   and gaining their groups round after round, hold the same room
//!   (`Heal::room`, `Fx::room`, `Codes::room`) through 100 rounds. Run as
//!   the kernel's alloc test is:
//!   `cargo test --release -p kernel --features switch,tally --test watch_room`.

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
    "extend",
    "push",
];

/// The body of the function whose head starts with `head`, to its closing
/// brace at the head's indent.
fn body<'a>(text: &'a str, head: &str) -> &'a str {
    let at = text.find(head).unwrap_or_else(|| panic!("`{head}` is in the file"));
    let line_start = text[..at].rfind('\n').map_or(0, |n| n + 1);
    let indent = &text[line_start..at];
    let close = format!("\n{indent}}}\n");
    let end = text[at..].find(&close).unwrap_or_else(|| panic!("`{head}` closes"));
    &text[at..at + end]
}

/// The heap words a text's code names, comments left out.
fn heap_words(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    for line in text.lines() {
        let code = line.split("//").next().unwrap();
        for word in HEAP {
            if code.contains(word) {
                found.push(format!("`{word}`: {}", line.trim()));
            }
        }
    }
    found
}

/// Holds only for a type that owns no heap block.
fn copy<T: Copy>() {}

#[test]
fn the_watchdog_names_no_heap_word() {
    copy::<kernel::watch::Watch>();
    copy::<kernel::watch::Told>();
    copy::<kernel::watch::Verdict>();
    let watch = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/watch.rs")).unwrap();
    let found = heap_words(&watch);
    assert!(found.is_empty(), "watch.rs: {}", found.join("\n"));
    let heal = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/heal.rs")).unwrap();
    for head in ["pub fn stalled(", "pub fn handed(", "fn transfer(", "fn hand_away(", "fn asked_for("] {
        let found = heap_words(body(&heal, head));
        assert!(found.is_empty(), "heal.rs's {head}: {}", found.join("\n"));
    }
    // The scan can fail: each planted line is found.
    for planted in ["let v = Vec::new();", "self.seats.push(s);", "let w = m.clone();", "let b = Box::from(a);"] {
        let text = format!("    pub fn tick(&self) {{\n        {planted}\n    }}\n");
        assert!(!heap_words(body(&text, "pub fn tick(")).is_empty(), "the scan missed `{planted}`");
    }
}

/// With the tally: warm heals, each leading a world its hand-away moves,
/// told stalled, stepped, told healthy and stepped again, and gaining
/// their group, round after round, time moving past `won` each round so
/// each hand-away may go again, hold the same room. A kept lead hint's
/// record goes first, so that world takes two steps to hand away.
#[cfg(feature = "tally")]
#[test]
fn a_warm_heal_takes_no_room_handing_its_group_away() {
    use heals::{healthy, peer, Built, Got, A, B, C, D, E, NOW, W, WON};
    use kernel::watch::{Told, Verdict};

    let five = [A, B, C, D, E];
    let worlds = [
        (healthy(), vec![Got::Transfer(B, false)]),
        (W { preferred: Some(C), ..healthy() }, vec![Got::Transfer(C, false)]),
        (W { stalled: vec![B], ..healthy() }, vec![Got::Transfer(C, false)]),
        (W { stalled: vec![B, C], ..healthy() }, vec![Got::Wait]),
        (W { preferred: Some(C), ask: Some((C, 0)), ..healthy() }, vec![Got::Transfer(C, true)]),
        (W { lead_hint: Some(C), ..healthy() }, vec![Got::Hint(C), Got::Transfer(B, false)]),
        (
            W {
                voters: five.to_vec(),
                placement: five.to_vec(),
                record: Some(heals::updated(&five, &[], &five, 10)),
                applied: 13,
                commit: 13,
                ..healthy()
            }
            .answer(B, 13, Some(0))
            .answer(C, 14, Some(0))
            .answer(D, 13, Some(0))
            .answer(E, 12, Some(0)),
            vec![Got::Transfer(C, false)],
        ),
    ];
    let mut built: Vec<Built> = worlds.iter().map(|(w, _)| w.build()).collect();
    let mut told = Told::new();
    let round = |k: u64, built: &mut Vec<Built>, told: &mut Told| {
        let now = NOW + k * WON;
        for ((w, wants), b) in worlds.iter().zip(built.iter_mut()) {
            // A gain, each follower's answer and the world's ask and hint,
            // as the world was built.
            b.heal.lead(b.applied);
            for &l in w.voters.iter().chain(&w.learners).filter(|&&l| l != w.me) {
                let (matched, age) = w.answers.get(&l).copied().unwrap_or((w.commit, Some(0)));
                if age.is_some() {
                    b.heal.answer(peer(l), matched, w.stalled.contains(&l), now);
                }
            }
            if let Some((l, _)) = w.ask {
                b.heal.asked(peer(l), now);
            }
            if let Some(l) = w.lead_hint {
                b.heal.lead_hint(peer(l));
            }
            told.told(Verdict::Stalled);
            b.heal.stalled(told.hands_away());
            let mut got = Got::Wait;
            for want in wants {
                got = b.step(now);
                assert_eq!(&got, want, "round {k}, told stalled: {w:?}");
            }
            assert_eq!(b.heal.handed(), matches!(got, Got::Transfer(..)), "round {k}: handed");
            if matches!(got, Got::Transfer(..)) {
                b.heal.dropped();
            }
            told.told(Verdict::Healthy);
            b.heal.stalled(told.hands_away());
            assert!(!b.heal.handed(), "round {k}: told healthy, nothing handed since");
        }
    };
    let room = |built: &[Built]| built.iter().map(|b| b.heal.room() + b.fx.room() + b.codes.room()).sum::<u64>();
    round(0, &mut built, &mut told);
    round(1, &mut built, &mut told);
    let warm = room(&built);
    assert!(warm > 0, "the heals hold room");
    for k in 2..100 {
        round(k, &mut built, &mut told);
        assert_eq!(room(&built), warm, "round {k}: the room");
    }
}
