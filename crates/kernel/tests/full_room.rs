//! A full disk's door takes no heap room (spec/HEAL.md 2.11; step G3's
//! kernel half and its speed). The door sits on every group's write path
//! (the kernel's DESIGN 5.6, PK1): while space is not short it is one read
//! of the group's flag, which `tests/alloc.rs` already runs through in its
//! steady records (`judge.rs` and `hand.rs` are in its scan); while short,
//! a refusal must make no heap block either, since a writer whose disk is
//! full asks again and again.
//!
//! The workspace forbids `unsafe`, in its tests too, so no counting
//! allocator can watch the heap calls (the kernel's DESIGN 7.3 item 12, as
//! `tests/alloc.rs` says). Two checks stand in, as `tests/heal_room.rs`
//! has them:
//! - the code of `src/full.rs` names no word that makes or gives back a
//!   heap block, but the one push of a refusal's answer into [`Effects`]'s
//!   answers, a list that keeps its room, which the second check watches;
//! - with the `tally` feature, one group told short, through 100 rounds of
//!   whole-row sets refused, batches with a set refused whole, field sets
//!   refused and ops refused, holds the same room, its own
//!   (`Group::room`) and its effects' answers, and so after a remove
//!   taken while short. The table's full time and healing's reads are
//!   held by `tests/members_room.rs` and `tests/heal_room.rs`, which scan
//!   the bodies they sit in. Run as the kernel's alloc test is:
//!   `cargo test --release -p kernel --features switch,tally --test full_room`.

extern crate alloc;

mod common;
mod fulls;
// `heals` loads the draws file itself, for the files that take no
// `common`; this one takes both.
#[allow(clippy::duplicate_mod)]
mod heals;

/// Words that make a heap block of their own, or give one back; as
/// `tests/heal_room.rs` lists them.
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

/// The one heap word `src/full.rs` may name: a refusal's answer pushed
/// into the effects' answers, which keep their room.
const ANSWER: &str = "fx.answers.push(answer(ask, DISK_FULL, None, None, false));";

/// The heap words a text's code names, comments left out, but the
/// refusal's one push.
fn heap_words(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    for line in text.lines() {
        let code = line.split("//").next().unwrap();
        if code.trim() == ANSWER {
            continue;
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
fn a_full_disk_s_code_names_no_heap_word() {
    let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/full.rs")).unwrap();
    let found = heap_words(&text);
    assert!(found.is_empty(), "{}", found.join("\n"));
    // The one push is there once, in the refusal.
    assert_eq!(text.lines().filter(|l| l.trim() == ANSWER).count(), 1, "a refusal pushes its answer once");
    let refused = &text[text.find("fn refused(").expect("the door's refusal")..];
    assert!(refused.find(ANSWER).is_some_and(|at| at < refused.find("\n}\n").unwrap()), "the push is the refusal's");
    // The scan can fail: each planted line is found.
    for planted in [
        "let v = Vec::new();",
        "let s = String::from(a);",
        "fx.answers.extend_from_slice(a);",
        "let w = m.clone();",
        "fx.results.push(r);",
        "let b = Box::from(u64::from(a));",
    ] {
        let text = format!("fn refused() {{\n    {planted}\n}}\n");
        assert!(!heap_words(&text).is_empty(), "the scan missed `{planted}`");
    }
}

/// With the tally: one group told short, the same asks each round (a
/// writer whose disk is full asks again with the same numbers), holds the
/// same room through 100 rounds after its first.
#[cfg(feature = "tally")]
#[test]
fn a_short_group_s_refusals_take_no_room() {
    use fulls::{It, DISK_FULL, J};

    let room = |j: &J| {
        let cap = |n: usize| u64::try_from(n).unwrap();
        j.g.room().steady() + cap(j.fx.answers.capacity()) * cap(size_of::<kernel::Answer>())
    };
    let mut j = J::new();
    // Rows there before the disk fills: `o` an object, `a` an int.
    j.ask(&It::Merge("o", "f", 1));
    j.ask(&It::Set("a", 1));
    j.through();
    j.short(true);
    let sets = [It::Set("a", 2), It::Field("o", "f", 3), It::Add("o", "f", 1), It::Ttl("a", 4, 60_000)];
    let mut held = None;
    for round in 0..=100u64 {
        // The data writes, each refused `disk-full` at once, numbered past
        // the stream's mark each round the same.
        for (n, it) in (j.next..).zip(&sets) {
            let now = j.ask_as(it, n);
            assert_eq!(fulls::codes(&now), [DISK_FULL], "round {round}: {it:?} is refused");
        }
        // A batch with one set, refused whole.
        let number = j.next;
        let (_, now) = j.batch(&[It::Remove("a"), It::Set("b", 5)]);
        j.next = number;
        assert_eq!(fulls::codes(&now), [DISK_FULL], "round {round}: the batch is refused whole");
        assert_eq!(j.records(), 0, "round {round}: nothing refused leaves a record");
        if round == 0 {
            held = Some(room(&j));
        } else {
            assert_eq!(Some(room(&j)), held, "round {round}: the refusals took no room");
        }
    }
    // A remove of a row not there is taken while short, and a refusal
    // after it takes no room either.
    let (_, now) = j.ask(&It::Remove("gone"));
    assert!(fulls::codes(&now).iter().all(|&c| c != DISK_FULL), "a remove is taken while short: {now:?}");
    let before = room(&j);
    let n = j.next;
    for it in &sets {
        let now = j.ask_as(it, n);
        assert_eq!(fulls::codes(&now), [DISK_FULL]);
    }
    assert_eq!(room(&j), before, "a refusal after a taken remove takes no room");
}
