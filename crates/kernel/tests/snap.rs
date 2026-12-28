//! A group's local snapshot (spec/HEAL.md 2.10): every row green, then
//! each marker of `snap.rs` switched off in turn (`rule::plants`). The
//! rows are in `snaps/rows.rs`.
//!
//! Node does not call `snap.rs` yet (HEAL 6), so no world reaches its
//! markers and `sim-run kernel-events --off` turns no table red for
//! them: these rows are their bites.
//!
//! Beside the rows, drawn runs of a cut and a load (`snaps/drawn.rs`), and
//! a cut whose saved copies pass 4 GiB, which wants about 10 GB of memory:
//!
//!     cargo test --release -p kernel --test snap -- --ignored

extern crate alloc;

mod common;
mod snaps;

use kernel::snap::{Cut, Piece, PIECE};
use rule::plants::Plants;
use snaps::{enc, key, Copy, Op, OPTS, W, WRITERS};
use wire::value::Value;

/// Each id with a marker in `snap.rs`, and a row its off form must turn
/// red; an id listed twice must turn both red. HEAL 4's tests, the
/// kernel's half: `judging-state.1`, `snapshot-equal` with the tables left
/// out (the streams, the ended sessions and the writer time missing from
/// the cut, and a loaded copy that judges a repeat and an ended session's
/// attempt anew); `tier.8`, `trim-safe` with a history setting; `tier.10`,
/// a reader or a pin that names log or a snapshot file the trim would
/// drop. And the `raft-snapshot` records the kernel holds: `.1`, a cut
/// named one past its applied index (9 rows red); `.4`, the floor with no
/// snapshot flushed (1); `.5`, the floor one past the flushed snapshot's
/// index (4); `.9`, an install that keeps the log by its index alone (1).
const PLANTS: &[(&str, &str)] = &[
    ("judging-state.1", "the_cut_holds_each_streams_mark_and_kept_answers"),
    ("judging-state.1", "the_cut_holds_the_ended_sessions"),
    ("judging-state.1", "the_cut_holds_the_writer_time"),
    ("judging-state.1", "the_cut_holds_a_sessions_groups_lapses_and_lease_times"),
    ("judging-state.1", "a_calls_kept_answer_crosses_a_load"),
    ("judging-state.1", "a_loaded_copy_answers_a_repeat_as_the_first_copy_did"),
    ("judging-state.1", "a_loaded_copy_refuses_an_attempt_of_an_ended_session"),
    ("tier.8", "the_history_window_holds_the_log_back"),
    ("tier.10", "a_reader_or_a_pin_holds_the_log_back"),
    ("tier.10", "a_segment_a_reader_needs_stays"),
    ("tier.10", "a_snapshot_a_pin_names_stays"),
    ("raft-snapshot.1", "a_cut_stands_at_the_applied_index"),
    ("raft-snapshot.1", "a_load_then_a_cut_gives_the_same_bytes"),
    ("raft-snapshot.4", "no_log_goes_before_a_snapshot_is_flushed"),
    ("raft-snapshot.5", "log_goes_only_below_the_flushed_snapshots_index"),
    ("raft-snapshot.5", "a_segment_goes_once_its_last_entry_is_below_the_floor"),
    ("raft-snapshot.9", "an_install_drops_the_whole_log_when_the_term_differs"),
];

#[test]
fn every_row_is_green_and_each_marker_bites() {
    let plants = Plants {
        src: concat!(env!("CARGO_MANIFEST_DIR"), "/src/snap.rs"),
        plants: PLANTS,
        tables: &[snaps::rows::ROWS],
        ..Plants::NONE
    };
    plants.check();
}

/// A copy loaded from a cut answers and logs as one that applied the log
/// (`judging-state.1`), on drawn runs.
#[test]
fn a_loaded_copy_goes_on_as_a_follower_does_on_drawn_runs() {
    for seed in 1..=150 {
        snaps::drawn::run(seed).unwrap_or_else(|e| panic!("seed {seed}: {e}"));
    }
}

/// While a cut is open each row it holds is edited once, so the cut saves
/// every row's value: more than 4 GiB of them. The cut hands each out as
/// it stood at its index.
#[test]
#[ignore = "wants about 10 GB of memory: run it alone, in release"]
fn a_cut_whose_saved_values_pass_4_gib_ends_right() {
    // A batch takes at most 1 MiB in.
    const ROWS: u32 = 4_400;
    const SIZE: usize = 1_000_000;
    let write = |k: u32, op: Op, number: u64, before: u64| W {
        part: "a".into(),
        row: format!("r{k:05}"),
        op,
        stream: WRITERS[0],
        number,
        before,
        copy: 0,
    };
    let mut l = Copy::leader(&OPTS);
    let put = |l: &mut Copy, k: u32, op: Op, cut: Option<&mut Cut>| {
        let at = l.last();
        l.write(&[write(k, op, at + 1, at)], 1_000 + at, cut).expect("a batch");
        // The log goes, or it would hold every row once more.
        l.base = (at + 1, 1);
        l.log.clear();
    };
    let old = Value::Object(vec![("b".into(), Value::Bytes(vec![7; SIZE])), ("f".into(), Value::Int(1))]);
    for k in 0..ROWS {
        put(&mut l, k, Op::Set(old.clone()), None);
    }
    let bytes = enc(&old);
    let mut cut = Cut::open(&l.g);
    for k in 0..ROWS {
        put(&mut l, k, Op::Field("f", Value::Int(2)), Some(&mut cut));
    }
    let (mut piece, mut rows) = (Piece::new(), 0);
    while !cut.done() {
        piece.clear();
        cut.piece(&l.g, &l.c, PIECE, &mut piece);
        for r in piece.rows() {
            assert_eq!(r.key, key("a", &format!("r{rows:05}")), "row {rows}'s key");
            assert!(r.bytes == bytes, "row {rows}'s value is not the one at the cut's index");
            rows += 1;
        }
    }
    assert_eq!(rows, ROWS, "the rows cut");
}
