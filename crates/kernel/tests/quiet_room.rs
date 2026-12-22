//! Quiet groups take no heap room as they go (spec/HEAL.md 2.9, PERF-12;
//! step G11's speed). A quiet copy must cost nothing a tick, and an awake
//! one, its look and its wake no heap call: each runs once a tick, a
//! frame or a look of every group a thread holds.
//!
//! The workspace forbids `unsafe`, in its tests too, so no counting
//! allocator can watch the heap calls (the kernel's DESIGN 7.3 item 12, as
//! `tests/alloc.rs` says). Two checks stand in, as `tests/home_room.rs`
//! has them:
//! - the code each input runs, in `src/quiet.rs`, names no word that makes
//!   or gives back a heap block, but a push into the effects' two lists,
//!   which the caller owns and empties keeping their room;
//! - with the `tally` feature, 2,000 warm copies fed 100 rounds of every
//!   input hold the same room (`Quiet::room`, `Fx::room`) as after the
//!   first. Run as the kernel's alloc test is:
//!   `cargo test --release -p kernel --features switch,tally --test quiet_room`.

extern crate alloc;

mod quiets;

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

/// The pushes allowed: into the effects' lists, which keep their room.
const KEPT: &[&str] = &["fx.sends.push(", "fx.answers.push("];

/// The body of the function whose head starts with `head`, to its closing
/// brace at the head's indent.
fn body<'a>(text: &'a str, head: &str) -> &'a str {
    let at = text.find(head).unwrap_or_else(|| panic!("`{head}` is in quiet.rs"));
    let line_start = text[..at].rfind('\n').map_or(0, |n| n + 1);
    let indent = &text[line_start..at];
    let close = format!("\n{indent}}}\n");
    let end = text[at..].find(&close).unwrap_or_else(|| panic!("`{head}` closes"));
    &text[at..at + end]
}

/// The heap words a body's code names, comments and the kept pushes left
/// out.
fn heap_words(body: &str) -> Vec<String> {
    let mut found = Vec::new();
    for line in body.lines() {
        let mut code = line.split("//").next().unwrap().to_string();
        for kept in KEPT {
            code = code.replace(kept, "");
        }
        for word in HEAP {
            if code.contains(word) {
                found.push(format!("`{word}`: {}", line.trim()));
            }
        }
    }
    found
}

/// The functions the scan leaves out: the two makers and the voters' set,
/// which runs once a config change.
const MAKERS: &[&str] = &["new", "voters"];

/// Each function's head line in the text, from its first word, with its
/// name.
fn heads(text: &str) -> Vec<(&str, &str)> {
    text.lines()
        .filter_map(|line| {
            let line = line.trim_start();
            let head = line.strip_prefix("pub ").unwrap_or(line).strip_prefix("fn ")?;
            let name = head.split(['(', '<']).next()?;
            Some((line, name))
        })
        .collect()
}

#[test]
fn each_input_names_no_heap_word() {
    let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/quiet.rs")).unwrap();
    let heads = heads(&text);
    for input in ["ticks", "due", "tick", "write", "take", "asked", "led", "sends", "back", "look", "wake", "heard"] {
        assert!(heads.iter().any(|&(_, name)| name == input), "`{input}` is in quiet.rs");
    }
    for &(head, name) in heads.iter().filter(|(_, name)| !MAKERS.contains(name)) {
        let found = heap_words(body(&text, head));
        assert!(found.is_empty(), "{name}: {}", found.join("\n"));
    }
    // The scan can fail: each planted line is found.
    for planted in [
        "let v = Vec::new();",
        "self.voters.push(Voter { peer: 1, heard: true });",
        "let w = self.voters.clone();",
        "fx.answers.extend(self.voters.iter().map(|v| v.peer));",
        "let b = Box::from(1u64);",
    ] {
        let text = format!("    pub fn look(&mut self) {{\n        {planted}\n    }}\n");
        assert!(!heap_words(body(&text, "pub fn look(")).is_empty(), "the scan missed `{planted}`");
    }
}

/// With the tally: 2,000 warm copies, leaders and followers, hold their
/// room through rounds of every input: ticks to quiet, looks with a
/// majority heard and with a voter heard again, a wake taken, a log end,
/// a write, "quiet at" taken and a wake asked, a vote asked, a leader's
/// frame, a Raft that sends, a link back; the effects emptied each round.
#[cfg(feature = "tally")]
#[test]
fn warm_copies_take_no_room_as_they_go() {
    use kernel::quiet::{Fx, Quiet};
    use quiets::{follows, leads, said, AT, B, C, E, ME, TERM};
    use wire::raft_heal::Quiet as Said;

    let mut qs: Vec<(Quiet, Quiet)> = (0..2_000)
        .map(|_| {
            let mut l = Quiet::new(ME, E);
            l.voters(&[B, C]);
            let mut f = Quiet::new(ME, E);
            f.voters(&[B, C]);
            (l, f)
        })
        .collect();
    let mut fx = Fx::new();
    let both = [AT, AT];
    let round = |qs: &mut Vec<(Quiet, Quiet)>, fx: &mut Fx, t: u64| {
        for (l, f) in qs.iter_mut() {
            let lead = leads(AT, &both);
            l.tick(t, &lead, &[Some(t), None], fx);
            l.tick(t + 50, &lead, &[Some(t), None], fx);
            l.look(t + 100, &[Some(t + 100), Some(t + 100)], fx);
            l.take(t + 150, &said(C, TERM, Said::End { index: AT, term: TERM }), &lead, &[Some(t), Some(t)], fx);
            l.take(t + 200, &said(B, TERM, Said::Wake), &lead, &[Some(t), Some(t)], fx);
            l.tick(t + 250, &lead, &[Some(t + 250), Some(t + 250)], fx);
            l.tick(t + 300, &lead, &[Some(t + 250), Some(t + 250)], fx);
            l.write(t + 350, &[Some(t + 350), Some(t + 350)], fx);
            l.back(B, &lead, fx);
            let follow = follows(B, AT);
            f.take(t, &said(B, TERM, Said::At(AT)), &follow, &[Some(t), Some(t)], fx);
            f.look(t + E, &[Some(t + 100), Some(t)], fx);
            f.asked(t + E + 10, &[Some(t), Some(t)], fx);
            f.take(t + E + 20, &said(B, TERM, Said::At(AT + 1)), &follow, &[Some(t), Some(t)], fx);
            f.take(t + E + 30, &said(B, TERM, Said::At(AT)), &follow, &[Some(t), Some(t)], fx);
            f.led(t + E + 40, TERM, &follow, &[Some(t), Some(t)], fx);
            f.take(t + E + 50, &said(B, TERM, Said::At(AT)), &follow, &[Some(t), Some(t)], fx);
            f.sends(t + E + 60, &[Some(t), Some(t)], fx);
        }
        fx.clear();
    };
    let room = |qs: &Vec<(Quiet, Quiet)>, fx: &Fx| qs.iter().map(|(l, f)| l.room() + f.room()).sum::<u64>() + fx.room();
    round(&mut qs, &mut fx, 7_000_000);
    let warm = room(&qs, &fx);
    for r in 1..=100 {
        round(&mut qs, &mut fx, 7_000_000 + r * 10_000);
        assert_eq!(room(&qs, &fx), warm, "the room after round {r}");
    }
    assert!(warm > 0, "the room is read");
}
