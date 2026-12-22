//! The home records' lookups take no heap room, and a warm table's apply
//! of a record the same size as the last makes no heap call (spec/HEAL.md
//! 2.2; step G5's speed). A lookup may run once a frame or an ask, so each
//! must be an index into a list with no heap call; the apply runs once a
//! home-log record, and a record like the last one must fit the room the
//! last one left.
//!
//! The workspace forbids `unsafe`, in its tests too, so no counting
//! allocator can watch the heap calls (the kernel's DESIGN 7.3 item 12, as
//! `tests/alloc.rs` says). Two checks stand in, as `tests/members_room.rs`
//! has them:
//! - the code a lookup runs, in `src/home.rs`, names no word that makes or
//!   gives back a heap block;
//! - with the `tally` feature, a warm table of 1,000 groups fed rounds of
//!   every record it keeps, each the same size as the round before's,
//!   holds the same room (`Home::room`, `Own::room`) through 100 rounds.
//!   Run as the kernel's alloc test is:
//!   `cargo test --release -p kernel --features switch,tally --test home_room`.

extern crate alloc;

mod homes;

/// Words that make a heap block of their own, or give one back; as
/// `tests/members_room.rs` lists them.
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
];

/// The body of the function whose head starts with `head`, to its closing
/// brace at the head's indent.
fn body<'a>(text: &'a str, head: &str) -> &'a str {
    let at = text.find(head).unwrap_or_else(|| panic!("`{head}` is in home.rs"));
    let line_start = text[..at].rfind('\n').map_or(0, |n| n + 1);
    let indent = &text[line_start..at];
    let close = format!("\n{indent}}}\n");
    let end = text[at..].find(&close).unwrap_or_else(|| panic!("`{head}` closes"));
    &text[at..at + end]
}

/// The heap words a body's code names, comments left out. A number's
/// widening (`u32::from(`) makes no block, so it is not read as `from(`.
fn heap_words(body: &str) -> Vec<String> {
    let mut found = Vec::new();
    for line in body.lines() {
        let mut code = line.split("//").next().unwrap().to_string();
        for widen in ["u16::from(", "u32::from(", "u64::from("] {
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
fn a_lookup_names_no_heap_word() {
    let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/home.rs")).unwrap();
    for head in [
        "pub fn record(",
        "pub fn preferred(",
        "pub fn incarnation(",
        "pub fn leader(",
        "pub fn prefers(",
        "pub fn without(",
        "pub fn member(",
        "pub fn group_of(",
        "fn rec(",
        "fn count_of(",
        "fn read(&self)",
    ] {
        let found = heap_words(body(&text, head));
        assert!(found.is_empty(), "{head}: {}", found.join("\n"));
    }
    // The scan can fail: each planted line is found.
    for planted in [
        "let v = Vec::new();",
        "let s = String::from(a);",
        "self.slots.push(0);",
        "let w = m.clone();",
        "let b = Box::from(u32::from(a));",
    ] {
        let text = format!("    pub fn record(&self) {{\n        {planted}\n    }}\n");
        assert!(!heap_words(body(&text, "pub fn record(")).is_empty(), "the scan missed `{planted}`");
    }
}

/// With the tally: a table of a resource with 16 runs or fewer keeps no
/// list of each slot's group, 8 KiB that would be most of its room, and
/// one past 16 runs keeps it.
#[cfg(feature = "tally")]
#[test]
fn a_small_table_keeps_no_slot_list() {
    use homes::{even_slots, founding, members, settings, version, A, B, C, D, E};
    use kernel::home::Home;

    let table = |groups: u16| {
        let mut h = Home::new();
        let five = [(A, "a:1", false), (B, "b:1", false), (C, "c:1", false), (D, "d:1", false), (E, "e:1", false)];
        h.apply(1, &members(&five)).unwrap();
        h.apply(1, &settings(1, 1, None)).unwrap();
        h.apply(1, &even_slots(groups)).unwrap();
        h.apply(1, &version(1)).unwrap();
        for g in 0..groups {
            h.apply(1, &founding(g, &[A], &[A])).unwrap();
        }
        h.room()
    };
    let (two, sixteen, seventeen) = (table(2), table(16), table(17));
    assert!(two < 8_192, "two groups: {two} bytes, the list's 8 KiB not kept");
    assert!(sixteen < 8_192, "sixteen groups: {sixteen} bytes, the list's 8 KiB not kept");
    assert!(seventeen > sixteen + 8_192, "seventeen groups: {seventeen} bytes, the list kept");
}

/// With the tally: a warm table's room stays put through rounds of every
/// record it keeps, each round's records the same size as the last's: a
/// lead hint of each group, then an update whose placement drops the
/// hinted machine, so a pick is made again each round, two of each by
/// turns; a members record, the settings, the slot table, the version and
/// a recover of the home group; and a group's own records beside it.
#[cfg(feature = "tally")]
#[test]
fn a_warm_table_takes_no_room_on_a_record_like_the_last() {
    use homes::{
        even_slots, first_placement, fold, founding, hint, members, placement, recover, settings, settings_taken,
        update, version, version_taken, A, B, C, D, E,
    };
    use kernel::home::{Home, Own};

    let groups: u16 = 1_000;
    let mut h = Home::new();
    let mut o = Own::new(0);
    let five = |gone: bool| {
        members(&[(A, "a:1", false), (B, "b:1", gone), (C, "c:1", false), (D, "d:1", false), (E, "e:1", false)])
    };
    h.apply(1, &five(false)).unwrap();
    h.apply(1, &settings(1, 1, None)).unwrap();
    h.apply(1, &even_slots(groups)).unwrap();
    h.apply(1, &version(1)).unwrap();
    for g in 0..groups {
        h.apply(1, &founding(g, &[A], &[A])).unwrap();
    }
    for g in 0..groups {
        h.apply(2, &first_placement(g, 0, &[C, B, A])).unwrap();
    }
    let round = |h: &mut Home, o: &mut Own, k: u64| {
        let index = 3 + k;
        let even = k.is_multiple_of(2);
        let (voters, leader, place): (&[u64], u64, &[u64]) =
            if even { (&[A, B, C], A, &[A, B, C]) } else { (&[A, B, D], B, &[A, B, D]) };
        for g in 0..groups {
            h.apply(index, &hint(g, 0, if even { D } else { C })).unwrap();
            h.apply(index, &update(g, 0, voters, &[E], leader, place, index)).unwrap();
        }
        h.apply(index, &five(!even)).unwrap();
        h.apply(index, &settings(k, 2, if even { Some("a roll") } else { Some("a ro11") })).unwrap();
        h.apply(index, &even_slots(groups)).unwrap();
        h.apply(index, &version(2)).unwrap();
        h.apply(index, &recover(0, index, &[A])).unwrap();
        o.apply(index, &placement(&[C, A, B])).unwrap();
        o.apply(index, &settings_taken(k)).unwrap();
        o.apply(index, &version_taken(2)).unwrap();
        o.apply(index, &fold(4, k)).unwrap();
        o.apply(index, &recover(0, index, &[A, B])).unwrap();
    };
    round(&mut h, &mut o, 0);
    round(&mut h, &mut o, 1);
    let room = (h.room(), o.room());
    assert!(room.0 > 0, "the table holds room");
    for k in 2..100 {
        round(&mut h, &mut o, k);
        assert_eq!((h.room(), o.room()), room, "round {k}: the table's room and the group's own");
    }
    assert_eq!(h.groups().count(), usize::from(groups), "no record made again");
    // Each group's pick made again, of A, but the home group's: round 0's
    // hint named D outside its placement, so its update kept D, and round
    // 0's recover raised its incarnation above every later update's.
    assert_eq!(h.prefers(A), u32::from(groups) - 1, "each group's pick made again, of A");
    assert_eq!(h.preferred(0), D, "the home group keeps round 0's hint");
}
