//! The table of machines on the hot path takes no heap room (spec/HEAL.md
//! 2.1; step G4's speed). A frame's sign of life and a `PING` run once a
//! frame, so each must be a few stores to one row with no heap call.
//!
//! The workspace forbids `unsafe`, in its tests too, so no counting
//! allocator can watch the heap calls (the kernel's DESIGN 7.3 item 12, as
//! `tests/alloc.rs` says). Two checks stand in, as there:
//! - the code a frame and a `PING` run, `frame`, `ping` and `heard` in
//!   `src/members.rs`, names no word that makes or gives back a heap
//!   block;
//! - with the `tally` feature, a warm table of 64 machines fed frames,
//!   `PING`s whose flags change, ticks, machines gone and back and links
//!   cut and made again holds the same room, its own and its effects',
//!   through more than 500,000 inputs. Run as the kernel's alloc test is:
//!   `cargo test --release -p kernel --features switch,tally --test members_room`.
//!
//! With the `tally` feature it also pins the tick's speed by what it does,
//! not by a clock: a tick at rest, before any row could fall due, looks at
//! no row (`Machines::looked`), and a tick past the soonest end walks each
//! row once.

mod machines;

#[cfg(feature = "tally")]
use machines::{peer, table, who, EVICT, T0};

/// Words that make a heap block of their own, or give one back; as
/// `tests/alloc.rs` lists them, less those only a record's files meet.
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
];

/// The body of the function whose head starts with `head`, to its closing
/// brace at the head's indent.
fn body<'a>(text: &'a str, head: &str) -> &'a str {
    let at = text.find(head).unwrap_or_else(|| panic!("`{head}` is in members.rs"));
    let line_start = text[..at].rfind('\n').map_or(0, |n| n + 1);
    let indent = &text[line_start..at];
    let close = format!("\n{indent}}}\n");
    let end = text[at..].find(&close).unwrap_or_else(|| panic!("`{head}` closes"));
    &text[at..at + end]
}

/// The heap words a body's code names, comments left out.
fn heap_words(body: &str) -> Vec<String> {
    let mut found = Vec::new();
    for line in body.lines() {
        let code = line.split("//").next().unwrap();
        for word in HEAP {
            if code.contains(word) {
                found.push(format!("`{word}`: {}", line.trim()));
            }
        }
    }
    found
}

#[test]
fn a_frame_and_a_ping_name_no_heap_word() {
    let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/members.rs")).unwrap();
    for head in ["pub fn frame(", "pub fn ping(", "fn heard("] {
        let found = heap_words(body(&text, head));
        assert!(found.is_empty(), "{head}: {}", found.join("\n"));
    }
    // The scan can fail: each planted line is found.
    for planted in
        ["let v = Vec::new();", "let s = String::from(a);", "self.by_peer.insert(p, n);", "let w = m.clone();"]
    {
        let text = format!("    pub fn frame(&mut self) {{\n        {planted}\n    }}\n");
        assert!(!heap_words(body(&text, "pub fn frame(")).is_empty(), "the scan missed `{planted}`");
    }
}

/// One round of a warm table's life: every machine gone, then back on a
/// frame, a `PING` whose flags change, its link cut and made again, then
/// 1,000 rounds of frames and ticks. Each round's effects are as many as
/// the one before, so after one round they need no more room.
#[cfg(feature = "tally")]
fn round(t: &mut kernel::members::Machines, fx: &mut kernel::members::Fx, now: &mut u64, flags: u8, machines: u32) {
    *now += EVICT + 1;
    t.tick(*now, fx);
    for n in 1..=machines {
        *now += 1;
        t.frame(n, *now, fx);
        t.ping(n, flags, *now, fx);
        t.down(n, 1_000 + n - 1);
        t.up(1_000 + n - 1, n % 2 == 1, who(1 + u8::try_from(n).unwrap(), 9), *now, fx).unwrap();
    }
    let told = fx.changes.len();
    for _ in 0..1_000 {
        *now += 5;
        for n in 1..=machines {
            t.frame(n, *now, fx);
        }
        t.tick(*now, fx);
    }
    assert_eq!(fx.changes.len(), told, "a frame at rest tells nothing");
    fx.clear();
}

/// With the tally: a tick at rest looks at no row, however many come; a
/// tick past the soonest end looks at each row once, and once all are gone
/// the ticks look at none again.
#[cfg(feature = "tally")]
#[test]
fn a_tick_at_rest_looks_at_no_row() {
    use kernel::members::Change;

    let (mut t, mut fx) = table();
    let machines: u32 = 64;
    for k in 0..machines {
        t.up(1_000 + k, true, who(2 + u8::try_from(k).unwrap(), 9), T0, &mut fx).unwrap();
    }
    fx.clear();
    let mut now = T0;
    while now < T0 + EVICT {
        now += 5;
        t.tick(now, &mut fx);
    }
    assert_eq!(t.looked(), 0, "ticks at rest, up to evict.after");
    t.tick(now + 1, &mut fx);
    assert_eq!(t.looked(), u64::from(machines), "a tick past evict.after");
    assert_eq!(fx.changes.iter().filter(|c| matches!(c, Change::Gone(_))).count(), 64);
    for _ in 0..100_000 {
        now += 5;
        t.tick(now, &mut fx);
    }
    assert_eq!(t.looked(), u64::from(machines), "ticks once every row is gone");
}

/// With the tally: a warm table's room, its effects' too, stays put.
#[cfg(feature = "tally")]
#[test]
fn a_warm_table_takes_no_room_on_the_hot_path() {
    use kernel::members::{Change, DRAINED, DRAINING, RETIRING};

    let (mut t, mut fx) = table();
    let machines: u32 = 64;
    for k in 0..machines {
        let w = who(2 + u8::try_from(k).unwrap(), 9);
        let n = t.up(1_000 + k, k % 2 == 0, w, T0, &mut fx).unwrap();
        assert_eq!(t.server(peer(w)), Some(n));
    }
    fx.clear();
    // Each round's flags differ from the round before's.
    let flags = [DRAINING, DRAINING | RETIRING, DRAINED, 0];
    let mut now = T0;
    round(&mut t, &mut fx, &mut now, flags[0], machines);
    let room = (t.room(), fx.room());
    for (r, &f) in flags.iter().cycle().skip(1).take(7).enumerate() {
        round(&mut t, &mut fx, &mut now, f, machines);
        assert_eq!((t.room(), fx.room()), room, "round {}: the table's room and its effects'", r + 1);
    }
    assert_eq!(t.count(), machines + 1, "no row made again");
    // The rounds kept every machine alive to the last: a tick past
    // `evict.after` tells each one gone.
    t.tick(now + EVICT + 1, &mut fx);
    assert_eq!(fx.changes.iter().filter(|c| matches!(c, Change::Gone(_))).count(), 64);
}
