//! Repair takes no heap room as it goes (spec/HEAL.md 2.12; step G13's
//! kernel half). A copy with no bad batch must cost one field read at each
//! vote asked and each tick, and nothing it runs often may take a heap
//! call: a look, an ask taken, an answer kept, a flush, an append.
//!
//! The workspace forbids `unsafe`, in its tests too, so no counting
//! allocator can watch the heap calls (the kernel's DESIGN 7.3 item 12, as
//! `tests/alloc.rs` says). Two checks stand in, as `tests/quiet_room.rs`
//! has them:
//! - the code each input runs, in `src/repair.rs`, names no word that makes
//!   or gives back a heap block, but a push into the effects' two lists,
//!   which the caller owns and empties keeping their room. Left out: the
//!   makers (`new`, `copies`, once a config change), `boot` (once an open)
//!   and `hold`, where a newly found bad batch takes its place in the
//!   marks' list, the one place that list grows, once a batch goes bad;
//! - with the `tally` feature, 2,000 warm copies fed 100 rounds of every
//!   input hold the same room (`Repair::room`, `Fx::room`) as after the
//!   first. Run as the kernel's alloc test is:
//!   `cargo test --release -p kernel --features switch,tally --test repair_room`.

extern crate alloc;

mod repairs;

/// Words that make a heap block of their own, or give one back; as
/// `tests/quiet_room.rs` lists them.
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
const KEPT: &[&str] = &["fx.asks.push(", "fx.answers.push("];

/// The functions the scan leaves out: the makers, boot, and the one place
/// the marks' list grows.
const MAKERS: &[&str] = &["new", "copies", "boot", "hold"];

/// The body of the function whose head starts with `head`, to its closing
/// brace at the head's indent.
fn body<'a>(text: &'a str, head: &str) -> &'a str {
    let at = text.find(head).unwrap_or_else(|| panic!("`{head}` is in repair.rs"));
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
    let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/repair.rs")).unwrap();
    let heads = heads(&text);
    for input in [
        "votes",
        "stands",
        "takes",
        "due",
        "first",
        "found",
        "asked",
        "repaired",
        "flushed",
        "appended",
        "cut",
        "installed",
        "look",
        "written",
    ] {
        assert!(heads.iter().any(|&(_, name)| name == input), "`{input}` is in repair.rs");
    }
    for &(head, name) in heads.iter().filter(|(_, name)| !MAKERS.contains(name)) {
        let found = heap_words(body(&text, head));
        assert!(found.is_empty(), "{name}: {}", found.join("\n"));
    }
    // The scan can fail: each planted line is found.
    for planted in [
        "let v = Vec::new();",
        "self.bad.push(b);",
        "let w = self.bad.clone();",
        "fx.asks.extend(self.copies.iter().map(|c| (c.peer, m)));",
        "let b = Box::from(1u64);",
        "self.bad.insert(0, b);",
    ] {
        let text = format!("    pub fn look(&mut self) {{\n        {planted}\n    }}\n");
        assert!(!heap_words(body(&text, "pub fn look(")).is_empty(), "the scan missed `{planted}`");
    }
}

/// With the tally: 2,000 warm copies hold their room through rounds of
/// every input: a bad batch found while leading and handed over, an ask
/// again at the look, an ask taken and answered, a garbled answer, a good
/// one kept and doubled, its row flushed, the files written; a second mark
/// cut by a leader's append and a third dropped by a snapshot; an append
/// flushed; the effects emptied each round.
#[cfg(feature = "tally")]
#[test]
fn warm_copies_take_no_room_as_they_go() {
    use kernel::repair::{Fx, Repair};
    use repairs::{answer, ask, batch, copy, follows, leads, mark, read, B, C, E, TERM};

    let good = batch(2, 5);
    let mut bad = good.clone();
    let mid = bad.len() / 2;
    bad[mid] ^= 0x40;
    let asked = ask(B, 6, 2);
    let kept = answer(B, 5, 2, &good);
    let twice = answer(C, 5, 2, &good);
    let garbled = answer(C, 5, 2, &bad);
    let mut rs: Vec<Repair> = (0..2_000).map(|_| copy().0).collect();
    let mut fx = Fx::new();
    let round = |rs: &mut Vec<Repair>, fx: &mut Fx, t: u64| {
        for r in rs.iter_mut() {
            r.found(t, mark(5, 2), &leads(&[8, 10]), fx);
            r.found(t, mark(9, 3), &leads(&[8, 10]), fx);
            r.found(t, mark(12, 3), &leads(&[8, 10]), fx);
            r.look(t + E, &leads(&[8, 10]), fx);
            r.asked(&read(&asked), Some(2), 10, fx);
            r.repaired(&read(&garbled), fx);
            r.repaired(&read(&kept), fx);
            r.repaired(&read(&twice), fx);
            let _ = r.flushed(mark(5, 2), fx);
            r.cut(10, fx);
            r.installed(9, true, fx);
            r.written(fx);
            r.written(fx);
            r.appended(&follows(B, TERM), fx);
            assert!(r.votes() && r.stands(), "a copy repaired each round");
        }
        fx.clear();
    };
    let room = |rs: &Vec<Repair>, fx: &Fx| rs.iter().map(Repair::room).sum::<u64>() + fx.room();
    round(&mut rs, &mut fx, 7_000_000);
    let warm = room(&rs, &fx);
    for r in 1..=100 {
        round(&mut rs, &mut fx, 7_000_000 + r * 10_000);
        assert_eq!(room(&rs, &fx), warm, "the room after round {r}");
    }
    assert!(warm > 0, "the room is read");
}
