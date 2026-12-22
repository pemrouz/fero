//! Each marker of a group's local snapshot bites (spec/HEAL.md 4; the
//! kernel's DESIGN 5.4 gate 10, for sites no door input reaches yet): with
//! the rule switched off, the rows named for it go red, and with every
//! rule on every row is green.
//!
//! Node does not call `snap.rs` until step HT ends (HEAL 6), so no world
//! reaches these sites, and `sim-run kernel-events --off` turns no table
//! red for them: these rows are their bites. The switch is one number for
//! the whole process, so this binary has one test, which switches each
//! rule off in turn; `common::group` switches every rule on, so the rows
//! switch the plant's rule off again after each group they make
//! (`snaps::OFF`). Run with `--features switch`.

#![cfg(feature = "switch")]

extern crate alloc;

mod common;
mod snaps;

use alloc::collections::BTreeSet;
use core::panic::AssertUnwindSafe;
use std::panic::catch_unwind;

/// Each id with a marker in `snap.rs`, and a row its off form must turn
/// red; an id listed twice must turn both red. HEAL 4's tests, the
/// kernel's half: `judging-state.1`, `snapshot-equal` with the tables left
/// out (the streams, the ended sessions and the writer time missing from
/// the cut, and a loaded copy that judges a repeat and an ended session's
/// attempt anew); `tier.8`, `trim-safe` with a history setting; `tier.10`,
/// a reader or a pin that names log or a snapshot file the trim would
/// drop. And since G4's review, whose wall reads the port's word outside
/// strings, the `raft-snapshot` records the kernel holds: `.1`, a cut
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

/// The rows that are red now, a panic counted as red.
fn red() -> Vec<&'static str> {
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let red = snaps::rows::ROWS
        .iter()
        .filter(|(_, row)| !matches!(catch_unwind(AssertUnwindSafe(row)), Ok(Ok(()))))
        .map(|(name, _)| *name)
        .collect();
    std::panic::set_hook(hook);
    red
}

/// Every id marked in `snap.rs`.
fn marked() -> BTreeSet<String> {
    let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/snap.rs")).unwrap();
    text.split("rule!(")
        .skip(1)
        .map(|part| part.trim_start().strip_prefix('"').unwrap().split('"').next().unwrap().to_string())
        .collect()
}

/// Switches `id` off, for the rows and for each group they make.
fn off(id: &'static str) {
    *snaps::OFF.lock().unwrap() = Some(id);
    rule::switch_off(id);
}

/// Every rule on again.
fn all_on() {
    *snaps::OFF.lock().unwrap() = None;
    rule::switch_all_on();
}

/// Each id off in turn: its rows red, and every row green with all on.
/// Prints, for each id, the rows its off form turns red. Every id the file
/// marks is in the list, and each listed id is marked, so a marker added
/// without a plant fails here.
#[test]
#[allow(clippy::print_stdout)]
fn each_marker_bites() {
    let ids: BTreeSet<&'static str> = PLANTS.iter().map(|(id, _)| *id).collect();
    assert_eq!(
        marked(),
        ids.iter().map(|id| (*id).to_string()).collect(),
        "the ids snap.rs marks, and the ids with a plant"
    );
    all_on();
    assert_eq!(red(), Vec::<&str>::new(), "red with every rule on");
    let mut missed = Vec::new();
    for &id in &ids {
        off(id);
        let red = red();
        all_on();
        println!("{id} off: {} of {} rows red: {}", red.len(), snaps::rows::ROWS.len(), red.join(", "));
        for &(_, row) in PLANTS.iter().filter(|(i, _)| *i == id) {
            if !red.contains(&row) {
                missed.push(format!("{id}: {row} stayed green (red: {red:?})"));
            }
        }
    }
    assert!(missed.is_empty(), "plants not caught:\n{}", missed.join("\n"));
}
