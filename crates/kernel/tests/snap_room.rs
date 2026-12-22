//! A group snapshot's cut and load take no heap room a row (spec/HEAL.md
//! 2.10, "As built in the kernel"; step G2's speed). Beyond the piece the
//! caller hands in, the cut's room is made a run at a time in its first
//! pass, and its second pass and the load's rows make none.
//!
//! The workspace forbids `unsafe`, in its tests too, so no counting
//! allocator can watch the heap calls (the kernel's DESIGN 7.3 item 12, as
//! `tests/alloc.rs` says). Two checks stand in, as there:
//! - the code each row runs through, in `src/snap.rs`, names no word that
//!   makes or gives back a heap block, but the lines [`LEFT_OUT`] names,
//!   each with its reason: a run's keys, made once a walk and let go once
//!   the run has ended. The words are `tests/alloc.rs`'s;
//! - a cut read whole with a warm piece: the piece's room never grows, and
//!   the cut's never grows once its second pass starts. A run's keys go
//!   as it ends, so the cut's room only falls.
//!
//! The load's rows go into the group's own places, key index and long-row
//! buffers, which grow for new keys as an apply's do (`tests/alloc.rs`
//! leaves them out for that reason); the scan holds that the load makes no
//! room of its own a row.

extern crate alloc;

mod common;
mod snaps;

use kernel::snap::{Cut, Piece, Size, PIECE};

/// Words that make or may make a heap block of their own, or give one
/// back: `tests/alloc.rs`'s `MAKES` and `GIVES_BACK`.
const HEAP: &[&str] = &[
    "vec!",
    "Vec::new",
    "VecDeque::new",
    "Vec::<",
    "VecDeque::<",
    "Vec::default",
    "VecDeque::default",
    "Default::default",
    ".repeat(",
    "with_capacity",
    "Vec::from",
    "VecDeque::from",
    "from_iter",
    ".into()",
    "Into::into",
    "From::from",
    "Box",
    "into_boxed",
    "String",
    "collect(",
    "collect::",
    "to_vec",
    "to_owned",
    "to_string",
    "format!",
    "BTreeMap",
    "BTreeSet",
    "Rc<",
    "Arc<",
    ".clone()",
    "concat",
    ".join(",
    "mem::take",
    "mem::replace",
    ".sort(",
    "sort_by(",
    "sort_by_key(",
    "sort_by_cached_key(",
    "shrink_to_fit",
    "shrink_to",
    "split_off",
    "drop(",
];

/// The code each row runs through: the cut's first pass (`walk`, with the
/// order's prefix and slot), its second (`hand_out`, `take`, `before`,
/// `key_at`), an entry read while a cut is open (`keep`), and the load's
/// (`piece`, `put`, `holds_bytes`).
const HOT: &[&str] = &[
    "    fn walk(&mut self",
    "fn prefix(key: &[u8])",
    "fn key_slot(key: &[u8])",
    "fn key_of<'k>(",
    "    fn hand_out(&mut self",
    "    fn take(&mut self)",
    "    fn before(&self",
    "    fn key_at(&self",
    "    pub fn keep(",
    "    pub fn piece<'a>(",
    "    fn put(&mut self",
    "fn holds_bytes(",
];

/// Lines of [`HOT`]'s code that hold a heap word, each with its reason:
/// the body's head, the line, why.
const LEFT_OUT: &[(&str, &str, &str)] = &[
    (
        "    fn walk(&mut self",
        "let mut keys = Vec::with_capacity(scratch.len());",
        "a run's keys, laid in its order: one block a walk of `places` places",
    ),
    ("    fn take(&mut self)", "self.runs[ix(r)].keys = Vec::new();", "an ended run's keys go back: one a run"),
];

/// The body of the item whose head starts with `head`, to its closing
/// brace at the head's indent.
fn body<'a>(text: &'a str, head: &str) -> &'a str {
    let at = text.find(head).unwrap_or_else(|| panic!("`{head}` is in snap.rs"));
    assert!(text[at + 1..].find(head).is_none(), "`{head}` is in snap.rs once");
    let line_start = text[..at].rfind('\n').map_or(0, |n| n + 1);
    let indent = &text[line_start..at + head.len() - head.trim_start().len()];
    let close = format!("\n{indent}}}\n");
    let end = text[at..].find(&close).unwrap_or_else(|| panic!("`{head}` closes"));
    &text[at..at + end]
}

/// The heap words a body's code names, comments and the lines left out
/// passed over.
fn heap_words(head: &str, body: &str) -> Vec<String> {
    let mut found = Vec::new();
    for line in body.lines() {
        let code = line.split("//").next().unwrap();
        if LEFT_OUT.iter().any(|&(h, l, _)| h == head && line.trim() == l) {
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
fn a_rows_code_names_no_heap_word() {
    let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/snap.rs")).unwrap();
    for head in HOT {
        let found = heap_words(head, body(&text, head));
        assert!(found.is_empty(), "{head}: {}", found.join("\n"));
    }
    // Each line left out is still there, as written.
    for (head, line, why) in LEFT_OUT {
        assert!(body(&text, head).lines().any(|l| l.trim() == *line), "{head} no longer holds `{line}` ({why})");
    }
    // The scan can fail: each planted line is found.
    for planted in [
        "let v = Vec::new();",
        "let k = key.to_vec();",
        "self.ready = Vec::with_capacity(32);",
        "let w = run.keys.clone();",
        "out.rows.shrink_to_fit();",
        "let keys = Vec::with_capacity(scratch.len());",
    ] {
        let text = format!("    fn hand_out(&mut self) {{\n        {planted}\n    }}\n");
        let head = "    fn hand_out(&mut self";
        assert!(!heap_words(head, body(&text, head)).is_empty(), "the scan missed `{planted}`");
    }
}

/// The cut's room and the piece's at each step of a cut of `x` read
/// whole, and whether the step was in the second pass.
fn rooms(x: &snaps::Copy, size: Size, piece: &mut Piece) -> Vec<(bool, u64, u64)> {
    let mut cut = Cut::open(&x.g);
    let mut seen = Vec::new();
    loop {
        piece.clear();
        let handing = cut.handing_out();
        let done = cut.piece(&x.g, &x.c, size, piece);
        seen.push((handing, cut.room(), piece.room()));
        if done {
            return seen;
        }
    }
}

#[test]
fn a_cuts_second_pass_and_a_warm_piece_take_no_room() {
    let x = snaps::history(31, 160);
    let rows = snaps::cut_whole(&x, PIECE).rows.len();
    assert!(rows > 150, "the history makes rows: {rows}");
    for size in [
        Size { rows: 3, bytes: 1 << 20, places: 5, keys: u32::MAX },
        Size { rows: 64, bytes: 200, places: 7, keys: u32::MAX },
        Size { rows: 1, bytes: 1, places: 64, keys: 1 },
    ] {
        let mut piece = Piece::new();
        // A first cut warms the piece.
        rooms(&x, size, &mut piece);
        let warm = piece.room();
        let seen = rooms(&x, size, &mut piece);
        for (k, s) in seen.iter().enumerate() {
            assert_eq!(s.2, warm, "{size:?}: a warm piece's room at step {k}");
        }
        // From the first pass's last step, whose end readies the second.
        let first = seen.iter().position(|s| s.0).expect("a second pass");
        let second = &seen[first - 1..];
        assert!(second.len() > 3, "{size:?}: the second pass takes steps");
        for w in second.windows(2) {
            assert!(w[1].1 <= w[0].1, "{size:?}: the cut's room grew in its second pass: {} to {}", w[0].1, w[1].1);
        }
        assert!(second[second.len() - 1].1 < second[0].1, "{size:?}: the ended runs' keys go");
    }
}
