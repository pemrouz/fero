//! Founding's opener and checks take no heap room (spec/HEAL.md 2.3, "As
//! built in the kernel"; step G5's founding parts). The opener steps once
//! an answer or a tick, and the born check runs once a frame for a group
//! the server does not hold, so neither may make a heap call; the seed's
//! index holds a list a row, and the entries write into the buffer they
//! are given.
//!
//! The workspace forbids `unsafe`, in its tests too, so no counting
//! allocator can watch the heap calls (the kernel's DESIGN 7.3 item 12, as
//! `tests/alloc.rs` says). Two checks stand in, as `tests/home_room.rs`
//! has them:
//! - the opener's struct and the code of the opener, the one-box check,
//!   the first voter's pick, the born check, the vote's gate and the
//!   seed's share and its length, in `src/found.rs`, name no word that
//!   makes or gives back a heap block;
//! - with the `tally` feature, the seed's index holds a row's 16 bytes and
//!   at most twice that, as a list that doubles does, and none for no
//!   seed. Run as the kernel's alloc test is:
//!   `cargo test --release -p kernel --features switch,tally --test found_room`.

extern crate alloc;

mod founds;

/// Words that make a heap block of their own, or give one back; as
/// `tests/home_room.rs` lists them, with `Vec` for any of its forms.
const HEAP: &[&str] = &[
    "vec!",
    "Vec",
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

/// The body of the item whose head starts with `head`, to its closing
/// brace at the head's indent.
fn body<'a>(text: &'a str, head: &str) -> &'a str {
    let at = text.find(head).unwrap_or_else(|| panic!("`{head}` is in found.rs"));
    let line_start = text[..at].rfind('\n').map_or(0, |n| n + 1);
    let indent = &text[line_start..at];
    let close = format!("\n{indent}}}\n");
    let end = text[at..].find(&close).unwrap_or_else(|| panic!("`{head}` closes"));
    &text[at..at + end]
}

/// The heap words a body's code names, comments left out. A number's
/// widening (`u64::from(`) makes no block, so it is not read as `from(`.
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
fn the_opener_and_the_checks_name_no_heap_word() {
    let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/found.rs")).unwrap();
    for head in [
        "pub struct Opener {",
        "impl Opener {",
        "fn candidate(",
        "pub fn one_box(",
        "fn host(",
        "fn loopback(",
        "fn v4_loopback(",
        "pub fn first_voter(",
        "fn share(",
        "fn share_len(",
        "pub fn of(",
        "pub fn born(",
        "pub fn votes(",
    ] {
        let found = heap_words(body(&text, head));
        assert!(found.is_empty(), "{head}: {}", found.join("\n"));
    }
    // The scan can fail: each planted line is found.
    for planted in ["let v = Vec::new();", "let s = String::from(a);", "self.asks.push(0);", "let w = m.clone();"] {
        let text = format!("pub fn born() {{\n    {planted}\n}}\n");
        assert!(!heap_words(body(&text, "pub fn born(")).is_empty(), "the scan missed `{planted}`");
    }
}

/// With the tally: the seed's index holds a row's 16 bytes (its slot, its
/// length and where it starts), and at most twice that a row as its list
/// doubles; no seed, none.
#[cfg(feature = "tally")]
#[test]
fn the_seeds_index_holds_a_list_a_row() {
    use founds::Rows;
    use kernel::found::Seed;

    assert_eq!(Seed::none().room(), 0, "no seed holds no room");
    for n in [1u64, 2, 100, 4_096, 4_097, 10_000] {
        let rows = Rows::of(&(0..n).collect::<Vec<u64>>());
        let room = rows.seed().room();
        assert!(room >= n * 16, "{n} rows: {room} bytes, below a row's 16");
        assert!(room <= n.max(4) * 32, "{n} rows: {room} bytes, past twice a row's 16");
    }
}
