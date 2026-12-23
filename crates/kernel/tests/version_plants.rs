//! Each marker of the versions bites (spec/HEAL.md 2.14 and 4; the
//! kernel's DESIGN 5.4 gate 10, for sites no door input reaches yet): with
//! the rule switched off, the rows named for it fail a check, and with
//! every rule on every row is green. The rows are `versions/rows.rs`, and
//! one runs the drawn world (`versions/world.rs`). Every marker sits in
//! `version.rs`; `home.rs` and `heal.rs` call its sites and mark none.
//!
//! Node does not call `version.rs` until step HT ends (HEAL 6), so no
//! world reaches these sites, and `sim-run kernel-events --off` turns no
//! table red for them: these rows are their bites. The switch is one
//! number for the whole process, so this binary has one test, which
//! switches each rule off in turn. Run with `--features switch`.
//!
//! By hand, each planted in a copy of the code, the rows run, then taken
//! out:
//! - a mistake of the builder's own: a build's range read without its
//!   top (`a_build_speaks_its_range_and_version_0`, four more rows and the
//!   world);
//! - one that G10's review planted and no row caught then: the gate's lag
//!   read without the version the group took up past the home table's
//!   (`a_table_behind_the_groups_version_take_up_waits`);
//! - the format model's fixes left out: `now`, a raise that counts only
//!   the copies that said, so a copy down is skipped
//!   (`a_copy_that_is_down_holds_a_raise`,
//!   `a_raise_waits_for_every_copy_to_say_it_speaks_it`,
//!   `a_learner_holds_a_raise_too`, the world); `stand`, a copy that
//!   stands on any build
//!   (`a_copy_that_cannot_run_its_held_fold_does_not_stand`,
//!   `a_copy_that_cannot_speak_its_groups_version_takes_no_write`,
//!   `a_copy_raised_past_its_build_in_the_home_table_does_not_stand`, the
//!   world); `rtake`, no group taking a raised version up
//!   (`a_raised_version_is_taken_up_only_under_a_leader_that_speaks_it`,
//!   `a_group_takes_up_nothing_it_has`); `peerset`, an open checked
//!   against the copy's own record
//!   (`a_returning_copy_opens_against_a_live_peers_newer_settings`).

#![cfg(feature = "switch")]

extern crate alloc;

mod heals;
mod versions;

use alloc::collections::BTreeSet;
use core::panic::AssertUnwindSafe;
use std::panic::catch_unwind;

/// Each id with a marker in `version.rs`, and a row its off form must
/// turn red by a failed check, not a panic; an id listed twice must turn
/// both red. HEAL 4's tests, the kernel's half: `cluster-version.2`, a
/// raise past a copy that has not said it speaks it; `.3`, a join and a
/// resource check that take a build that cannot speak the version; `.5`,
/// a version lowered; `fold-version.1`, the first fold not picked; `.4`,
/// an entry applied under a fold the build does not run; `.5`, a copy
/// that stands on a build that cannot run its logs; `.6`, a fold raise
/// past a copy; `meta-catalog.1`, an open that differs taken; `.2`, an
/// alter that drops a hash a copy runs alone; `.4`, a write taken while
/// read-only; `.5`, the take-ups.
const PLANTS: &[(&str, &str)] = &[
    ("cluster-version.2", "a_copy_that_is_down_holds_a_raise"),
    ("cluster-version.2", "drawn_runs_keep_the_pages_version_properties"),
    ("cluster-version.3", "a_machine_that_has_not_said_it_speaks_the_version_is_not_made_a_copy"),
    ("cluster-version.3", "the_resource_check_refuses_a_build_that_cannot_speak_the_version"),
    ("cluster-version.5", "a_raise_is_never_at_or_below_the_tables_version"),
    ("cluster-version.5", "the_home_table_takes_no_version_below_its_own"),
    ("cluster-version.5", "a_group_takes_up_no_version_below_its_own"),
    ("fold-version.1", "a_log_that_names_no_fold_gets_the_highest_every_copy_runs"),
    ("fold-version.1", "a_learner_is_counted_for_the_first_fold"),
    ("fold-version.4", "a_copy_applies_only_under_a_fold_it_runs"),
    ("fold-version.4", "drawn_runs_keep_the_pages_version_properties"),
    ("fold-version.5", "a_copy_that_cannot_run_its_held_fold_does_not_stand"),
    ("fold-version.5", "drawn_runs_keep_the_pages_version_properties"),
    ("fold-version.6", "a_fold_raise_waits_for_every_copy_of_the_group"),
    ("fold-version.6", "a_learner_holds_a_fold_raise"),
    ("meta-catalog.1", "an_open_whose_hash_is_not_allowed_is_refused"),
    ("meta-catalog.1", "an_open_with_other_options_is_refused"),
    ("meta-catalog.2", "an_alter_drops_no_hash_a_copy_still_runs_alone"),
    ("meta-catalog.4", "every_write_is_refused_while_the_gate_is_read_only"),
    ("meta-catalog.4", "drawn_runs_keep_the_pages_version_properties"),
    ("meta-catalog.5", "a_group_takes_up_no_settings_below_its_own"),
    ("meta-catalog.5", "a_group_takes_up_the_settings_the_home_table_holds"),
];

/// The rows that are red now: those that failed a check, and those that
/// panicked, apart.
fn red() -> (Vec<&'static str>, Vec<&'static str>) {
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let (mut failed, mut panicked) = (Vec::new(), Vec::new());
    for &(name, row) in versions::rows::ROWS {
        match catch_unwind(AssertUnwindSafe(row)) {
            Ok(Ok(())) => {}
            Ok(Err(_)) => failed.push(name),
            Err(_) => panicked.push(name),
        }
    }
    std::panic::set_hook(hook);
    (failed, panicked)
}

/// Every id marked in `version.rs`.
fn marked() -> BTreeSet<String> {
    let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/version.rs")).unwrap();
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
    assert_eq!(marked(), ids, "the ids version.rs marks, and the ids with a plant");
    rule::switch_all_on();
    assert_eq!(red(), (Vec::new(), Vec::new()), "red with every rule on");
    let mut missed = Vec::new();
    for id in &ids {
        rule::switch_off(id);
        let (failed, panicked) = red();
        rule::switch_all_on();
        println!(
            "{id} off: {} of {} rows failed a check: {}; {} panicked{}{}",
            failed.len(),
            versions::rows::ROWS.len(),
            failed.join(", "),
            panicked.len(),
            if panicked.is_empty() { "" } else { ": " },
            panicked.join(", ")
        );
        for &(_, row) in PLANTS.iter().filter(|(i, _)| i == id) {
            if !failed.contains(&row) {
                let how = if panicked.contains(&row) { "panicked" } else { "stayed green" };
                missed.push(format!("{id}: {row} {how} (failed: {failed:?})"));
            }
        }
    }
    assert!(missed.is_empty(), "plants not caught:\n{}", missed.join("\n"));
}
