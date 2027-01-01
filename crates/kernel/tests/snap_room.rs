//! A group snapshot's cut and load take no heap room a row (spec/HEAL.md
//! 2.10, "As built in the kernel"). Beyond the piece the caller hands in,
//! the cut's room is made a run at a time in its first pass, and its
//! second pass and the load's rows make none.
//!
//! Two checks stand in for watching the heap calls (`scan::heap` says why):
//! - the code in `src/snap.rs`, but what a cut makes once, names no word
//!   that makes or gives back a heap block, but for a run's keys, made once
//!   a walk and let go once the run has ended;
//! - a cut read whole with a warm piece: the piece's room never grows, and
//!   the cut's never grows once its second pass starts. A run's keys go
//!   as it ends, so the cut's room only falls.
//!
//! The load's rows go into the group's own places, key index and long-row
//! buffers, which grow for new keys as an apply's do (`tests/alloc.rs`
//! leaves them out for that reason); the scan holds that the load makes no
//! room of its own a row.

extern crate alloc;

use scan::heap::Source;

mod common;
mod snaps;

use kernel::snap::{Cut, Piece, Size, PIECE};

/// The two statements of a cut's walks that touch the heap, each with the
/// function it stands in.
const KEYS: (&str, &str) = ("fn walk(&mut self", "let mut keys = Vec::with_capacity(scratch.len());");
const BACK: (&str, &str) = ("fn take(&mut self)", "self.runs[ix(r)].keys = Vec::new();");

#[test]
fn a_rows_code_names_no_heap_word() {
    let snap = Source::of(env!("CARGO_MANIFEST_DIR"), "snap.rs").may_grow();
    snap.none_but(
        &[
            ("w: Writer, out: &mut Vec<u8>)", "the tables' order, once a cut, by the writer"),
            ("-> Tables {", "the tables, once a cut"),
            ("-> Cut {", "a cut, made once"),
            ("fn build(", "the tree over the runs, once between the two passes"),
        ],
        &[
            (KEYS.1, "a run's keys, laid in its order: one block a walk"),
            (BACK.1, "an ended run's keys go back: one a run"),
            ("then(Vec::new);", "a load over a group with rows: which it holds, once a load"),
        ],
    );
    for (head, line) in [KEYS, BACK] {
        assert!(snap.item(head).contains(line), "`{line}` has left `{head}`");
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
