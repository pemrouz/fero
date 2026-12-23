//! The clean stop and the versions take no heap room (spec/HEAL.md 2.7 and
//! 2.14; step G10's kernel half). The gate and the version checks run on
//! every write and every apply of every group, and a stop's parts over
//! every group a server holds, so none of it may make a heap call: the
//! gate's reads are field reads, a thread's report a walk of its groups,
//! and a stopping leader's step a few reads and the change it gives.
//!
//! The workspace forbids `unsafe`, in its tests too, so no counting
//! allocator can watch the heap calls (the kernel's DESIGN 7.3 item 12, as
//! `tests/alloc.rs` says). Three checks stand in, as `tests/watch_room.rs`
//! has them:
//! - `Gate`, `Going`, `Report`, `Held`, the dials and every answer are
//!   `Copy`, so they hold no heap block at all;
//! - the code in `src/stop.rs` and `src/version.rs`, but where a `Stop` or
//!   a `Build` is made once, and the calls and the steps it adds to
//!   `src/heal.rs`, name no word that makes or gives back a heap block;
//!   `Codes::spoke`, a `HELLO`'s words written into a row that keeps its
//!   room, is watched by the third check;
//! - with the `tally` feature, warm heals, each leading a world a stop or
//!   a leave moves, a gain, its answers, the stop or the ask and a step
//!   round after round, and a table of codes told each machine's words at
//!   each of its links again, hold the same room (`Heal::room`,
//!   `Fx::room`, `Codes::room`) through 100 rounds. Run as the kernel's
//!   alloc test is:
//!   `cargo test --release -p kernel --features switch,tally --test stop_room`.

extern crate alloc;

mod heals;

/// Words that make a heap block of their own, or give one back; as
/// `tests/watch_room.rs` lists them.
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

fn source(name: &str) -> String {
    std::fs::read_to_string(format!("{}/src/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

fn none_in(text: &str, file: &str, heads: &[&str]) {
    for head in heads {
        let found = heap_words(body(text, head));
        assert!(found.is_empty(), "{file}'s {head}: {}", found.join("\n"));
    }
}

#[test]
fn the_stop_and_the_versions_name_no_heap_word() {
    copy::<kernel::stop::Kind>();
    copy::<kernel::stop::Dials>();
    copy::<kernel::stop::Report>();
    copy::<kernel::stop::Exit>();
    copy::<kernel::stop::Refusal>();
    copy::<kernel::stop::Going>();
    copy::<kernel::version::Held>();
    copy::<kernel::version::Gate>();
    copy::<kernel::version::Take>();
    copy::<kernel::version::Raise>();
    copy::<kernel::version::Differs>();
    let stop = source("stop.rs");
    none_in(
        &stop,
        "stop.rs",
        &[
            "pub fn kind(",
            "pub fn said(",
            "pub fn flags(",
            "pub fn goes(",
            "pub fn takes(",
            "pub fn told(",
            "pub fn waits(",
            "pub fn exit(",
            "pub fn refusal(",
            "pub fn free(",
            "pub fn free_rows(",
            "fn free_of<",
            "pub fn carried(",
            "pub fn carried_rows(",
            "fn carried_of<",
            "pub fn keeps(",
            "pub fn keeps_rows(",
            "pub fn late(",
            "pub fn writes(",
            "pub fn ask(",
            "pub fn yes(",
            "pub fn kept(",
            "pub fn done(",
            "pub fn dropped(",
            "fn row(",
            "pub(crate) mod sites",
        ],
    );
    let version = source("version.rs");
    none_in(
        &version,
        "version.rs",
        &[
            "pub fn speaks(",
            "pub fn runs(",
            "pub fn folds(",
            "pub fn range(",
            "pub fn read(",
            "pub fn writes(",
            "pub fn stands(",
            "pub fn fold(",
            "pub fn applies(",
            "pub fn raise(",
            "pub fn fold_raise(",
            "fn every(",
            "pub fn fold_due(",
            "pub fn take(",
            "pub fn joins(",
            "pub fn check(",
            "pub fn open(",
            "pub fn alter(",
            "pub fn raised(",
            "pub fn taken_up(",
        ],
    );
    let heal = source("heal.rs");
    none_in(
        &heal,
        "heal.rs",
        &[
            "pub fn down(",
            "pub fn speaks(",
            "pub fn folds(",
            "pub fn stopping(",
            "pub fn calls(",
            "pub fn stop_dials(",
            "pub fn leave(",
            "pub fn yes(",
            "pub fn leaver(",
            "fn promote_first(",
            "fn leave_step(",
            "fn can_replace(",
            "fn hand_over(",
            "fn away_target(",
        ],
    );
    // The scan can fail: each planted line is found.
    for planted in ["let v = Vec::new();", "self.reports.push(r);", "let w = m.clone();", "let b = Box::from(a);"] {
        let text = format!("    pub fn told(&self) {{\n        {planted}\n    }}\n");
        assert!(!heap_words(body(&text, "pub fn told(")).is_empty(), "the scan missed `{planted}`");
    }
}

/// With the tally: warm heals, each leading a world a stop or a leave
/// moves, given a gain, their followers' answers and the stop or the ask
/// before each step, round after round, time moving past `won` each round
/// so each hand-over may go again; and a table of codes told each
/// machine's words again at each round, as at each new link's `HELLO`;
/// hold the same room.
#[cfg(feature = "tally")]
#[test]
fn a_warm_heal_takes_no_room_through_a_stop() {
    use heals::{healthy, peer, updated, Built, Got, St, A, B, C, NOW, UP, W, WON};
    use kernel::members::RETIRING;
    use kernel::stop::{Dials, Kind};

    /// A world, its stop, its kept ask and its age, and its step's change.
    type Case = (W, Option<Kind>, Option<(u8, u64)>, Got);

    const LEAVE: u64 = 20_000;
    let one_and_a_learner = W {
        voters: vec![A],
        learners: vec![B],
        placement: vec![A, B],
        record: Some(updated(&[A], &[B], &[A, B], 10)),
        ..healthy()
    }
    .with(C, UP);
    // Each world, the stop it is told (none for a leave's ask at a leader
    // that does not stop), the ask it keeps, and what its step must give.
    let worlds: [Case; 6] = [
        (healthy(), Some(Kind::Drain), None, Got::Transfer(B, false)),
        (healthy().says(B, kernel::members::DRAINING), Some(Kind::Drain), None, Got::Transfer(C, false)),
        (healthy(), Some(Kind::Leave), None, Got::Transfer(B, false)),
        (one_and_a_learner, Some(Kind::Leave), None, Got::Promote(B)),
        (healthy().says(B, RETIRING), None, Some((B, 0)), Got::Rest),
        (
            healthy().says(B, RETIRING).st(C, St::Down(10)).answer(C, 12, Some(5_000)),
            None,
            Some((B, LEAVE)),
            Got::Remove(C),
        ),
    ];
    let mut built: Vec<Built> = worlds.iter().map(|(w, ..)| w.build()).collect();
    let round = |k: u64, built: &mut Vec<Built>| {
        let now = NOW + k * WON;
        for ((w, kind, ask, want), b) in worlds.iter().zip(built.iter_mut()) {
            b.heal.lead(b.applied);
            b.heal.stop_dials(Dials { leave_ms: LEAVE, by_answer: false });
            for &l in w.voters.iter().chain(&w.learners).filter(|&&l| l != w.me) {
                let (matched, age) = w.answers.get(&l).copied().unwrap_or((w.commit, Some(0)));
                if let Some(age) = age {
                    b.heal.answer(peer(l), matched, false, now - age);
                }
            }
            if kind.is_some() {
                b.heal.stopping(*kind);
                b.heal.calls(false);
            }
            if let Some((l, age)) = ask {
                b.heal.leave(peer(*l), now - age);
            }
            let got = b.step(now);
            assert_eq!(&got, want, "round {k}: {w:?}");
            if let Some((l, _)) = ask {
                let yes = b.heal.yes();
                assert_eq!(yes.is_some(), *want == Got::Rest, "round {k}: the yes for {l}");
            }
            b.heal.dropped();
            // Each machine's words again, as at a new link's `HELLO`.
            for n in 1..b.machines.count() {
                b.codes.down(n);
                b.codes.spoke(n, 1, 2, &[(1, 1), (1, 2)]);
            }
        }
    };
    let room = |built: &[Built]| built.iter().map(|b| b.heal.room() + b.fx.room() + b.codes.room()).sum::<u64>();
    round(0, &mut built);
    round(1, &mut built);
    let warm = room(&built);
    assert!(warm > 0, "the heals hold room");
    for k in 2..100 {
        round(k, &mut built);
        assert_eq!(room(&built), warm, "round {k}: the room");
    }
}
