//! Each marker of a full disk bites (spec/HEAL.md 2.11 and 4; the
//! kernel's DESIGN 5.4 gate 10, for sites no door input reaches yet):
//! with the rule switched off, the rows named for it fail a check, and
//! with every rule on every row is green. The rows are `fulls/rows.rs`
//! and `fulls/follow.rs`, and the two property checks of `fulls/props.rs`
//! run as two rows more. `journal.15` is marked four times in `full.rs`:
//! the space's short, which writes are data, a ping that says full, and
//! full past `evict.after`; its off form turns all four off at once.
//!
//! Node does not post free space nor set a group's flag until step HT
//! ends (HEAL 6), so no world reaches these sites, and `sim-run
//! kernel-events --off` turns no table red for them: these rows are their
//! bites. The switch is one number for the whole process, so this binary
//! has one test, which switches each rule off in turn. Run with
//! `--features switch`.
//!
//! By hand, each site taken out alone in a copy of the code, the rows run,
//! then put back. The four markers: the short read as `free <= threshold`
//! turns `space_exactly_at_the_threshold_is_not_short`,
//! `a_write_at_exactly_the_threshold_is_taken`, five more and the drawn
//! refusal check red; `data` true for every write,
//! `each_remove_and_bare_mark_is_taken_while_short`, eight more and the
//! drawn refusal check; `says` false for every row,
//! `a_full_learner_caught_up_is_not_promoted`, five more and the drawn
//! healing check; `gone` false for every row, the eight rows of a machine
//! full past `evict.after`. The sites that read them: no door in
//! `judge.rs` but for a hand-in's changes, eleven rows and the drawn
//! refusal check; no check beside `too-large`,
//! `a_whole_hand_in_with_a_set_is_refused_whole` and the drawn refusal
//! check; `heal.rs` not reading `full_past`, four rows of a full machine
//! past `evict.after`.
//!
//! Four mistakes, each planted in a copy of the code, the rows run, then
//! taken out:
//! 1. a batch refused only when its first write is data, so a batch of
//!    removes with a set after them is taken while short:
//!    `a_batch_whose_last_write_is_a_set_is_refused`,
//!    `a_batch_with_one_set_is_refused_whole` and the drawn
//!    `no_data_write_is_taken_while_short`;
//! 2. a ping that stops saying full keeps its first full time, so a
//!    machine freed for one ping is gone at once when it says full again:
//!    `a_voter_freed_for_one_ping_starts_its_count_again`,
//!    `the_table_keeps_when_a_machine_first_said_full`,
//!    `the_table_tells_full_past_evict_after_once` and
//!    `a_row_says_full_and_is_gone_past_evict_after`;
//! 3. the door's refusal naming copy 0, not the ask's:
//!    `a_later_copy_refused_while_short_names_its_copy`;
//! 4. a whole hand-in's `disk-full` judged before its `cross-partition`:
//!    `a_whole_hand_in_across_partitions_is_refused_cross_partition_while_short`.
//!
//! Full past `evict.after` read from the time at each step of healing, not
//! as the table's fact told at a tick, turns healing's own row
//! `a_step_at_rest_stays_at_rest_as_time_passes` (`heals/`) red, since time
//! alone then moves a step at rest;
//! `a_heal_at_rest_beside_a_full_voter_wakes_at_the_table_s_word` holds the
//! form built.

#![cfg(feature = "switch")]

extern crate alloc;

mod common;
mod fulls;
mod heals;

use alloc::collections::BTreeSet;
use core::panic::AssertUnwindSafe;
use std::panic::catch_unwind;

/// Each id with a marker in `full.rs`, and a row its off form must turn
/// red by a failed check, not a panic; an id listed twice must turn both
/// red. HEAL 4's `journal.15` tests, the kernel's half: a data write of
/// each kind refused while short and taken once freed, a hand-in's change
/// and a whole hand-in refused, a full learner not promoted and a full
/// voter not counted as holding the commit, and a machine full past
/// `evict.after` gone to healing, told once by the table.
const PLANTS: &[(&str, &str)] = &[
    ("journal.15", "space_below_the_threshold_is_short"),
    ("journal.15", "space_short_goes_only_past_the_band"),
    ("journal.15", "space_counts_each_row_handed_between_two_posts"),
    ("journal.15", "the_rows_taken_between_two_posts_stop_at_the_threshold"),
    ("journal.15", "each_data_write_is_refused_while_short"),
    ("journal.15", "a_write_is_taken_again_once_freed"),
    ("journal.15", "short_and_freed_within_one_batch"),
    ("journal.15", "a_batch_with_one_set_is_refused_whole"),
    ("journal.15", "a_hand_in_s_sets_are_refused_and_its_removes_taken"),
    ("journal.15", "a_whole_hand_in_with_a_set_is_refused_whole"),
    ("journal.15", "a_full_learner_caught_up_is_not_promoted"),
    ("journal.15", "a_full_voter_caught_up_holds_back_a_surplus_removal"),
    ("journal.15", "a_full_voter_past_evict_after_is_gone"),
    ("journal.15", "a_full_learner_past_evict_after_is_dropped"),
    ("journal.15", "the_table_tells_full_past_evict_after_once"),
    ("journal.15", "a_heal_at_rest_beside_a_full_voter_wakes_at_the_table_s_word"),
    ("journal.15", "no_data_write_is_taken_while_short"),
    ("journal.15", "healing_never_promotes_a_full_follower"),
];

/// The drawn refusal check, one seed, as a row.
fn no_data_write_is_taken_while_short() -> Result<(), String> {
    fulls::props::refusal(11, 200, 60).map(|_| ())
}

/// The drawn healing check, one seed, as a row.
fn healing_never_promotes_a_full_follower() -> Result<(), String> {
    fulls::props::healing(21, 300, 60).map(|_| ())
}

/// Every row: both tables and the two drawn checks.
fn rows() -> Vec<(&'static str, fulls::Row)> {
    let mut all: Vec<(&'static str, fulls::Row)> = fulls::rows::ROWS.to_vec();
    all.extend_from_slice(fulls::follow::ROWS);
    all.push(("no_data_write_is_taken_while_short", no_data_write_is_taken_while_short));
    all.push(("healing_never_promotes_a_full_follower", healing_never_promotes_a_full_follower));
    all
}

/// The rows that are red now: those that failed a check, and those that
/// panicked, apart.
fn red(rows: &[(&'static str, fulls::Row)]) -> (Vec<&'static str>, Vec<&'static str>) {
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let (mut failed, mut panicked) = (Vec::new(), Vec::new());
    for &(name, row) in rows {
        match catch_unwind(AssertUnwindSafe(row)) {
            Ok(Ok(())) => {}
            Ok(Err(_)) => failed.push(name),
            Err(_) => panicked.push(name),
        }
    }
    std::panic::set_hook(hook);
    (failed, panicked)
}

/// Every id marked in `full.rs`.
fn marked() -> BTreeSet<String> {
    let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/full.rs")).unwrap();
    text.split("rule!(")
        .skip(1)
        .map(|part| part.trim_start().strip_prefix('"').unwrap().split('"').next().unwrap().to_string())
        .collect()
}

/// Each id off in turn: its rows red by a failed check, not a panic, and
/// every row green with all on. Prints, for each id, the rows its off form
/// turns red, the panics apart. Every id the file marks is in the list,
/// and each listed id is marked, so a marker added without a plant fails
/// here.
#[test]
#[allow(clippy::print_stdout)]
fn each_marker_bites() {
    let ids: BTreeSet<String> = PLANTS.iter().map(|(id, _)| (*id).to_string()).collect();
    assert_eq!(marked(), ids, "the ids full.rs marks, and the ids with a plant");
    let rows = rows();
    rule::switch_all_on();
    assert_eq!(red(&rows), (Vec::new(), Vec::new()), "red with every rule on");
    let mut missed = Vec::new();
    let mut done = BTreeSet::new();
    for &(id, _) in PLANTS {
        if !done.insert(id) {
            continue;
        }
        // Each group a row makes switches every rule on; `fulls` switches
        // this one off again after it.
        *fulls::OFF.lock().unwrap() = Some(id);
        rule::switch_off(id);
        let (failed, panicked) = red(&rows);
        *fulls::OFF.lock().unwrap() = None;
        rule::switch_all_on();
        println!(
            "{id} off: {} of {} rows failed a check: {}; {} panicked{}{}",
            failed.len(),
            rows.len(),
            failed.join(", "),
            panicked.len(),
            if panicked.is_empty() { "" } else { ": " },
            panicked.join(", ")
        );
        for &(_, row) in PLANTS.iter().filter(|(i, _)| *i == id) {
            if !failed.contains(&row) {
                let how = if panicked.contains(&row) { "panicked" } else { "stayed green" };
                missed.push(format!("{id}: {row} {how} (failed: {failed:?})"));
            }
        }
    }
    assert!(missed.is_empty(), "plants not caught:\n{}", missed.join("\n"));
}
