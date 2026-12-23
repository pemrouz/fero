//! Settings, versions and the fold version (spec/HEAL.md 2.14): every
//! row green, then each marker of `version.rs` switched off in turn
//! (`rule::plants`). The rows are in `versions/rows.rs`, and one runs
//! the drawn world (`versions/world.rs`).
//!
//! Node does not call `version.rs` yet (HEAL 6), so no world reaches
//! its markers and `sim-run kernel-events --off` turns no table red for
//! them: these rows are their bites.

extern crate alloc;

mod heals;
mod versions;

use rule::plants::Plants;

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

#[test]
fn every_row_is_green_and_each_marker_bites() {
    let plants = Plants {
        src: concat!(env!("CARGO_MANIFEST_DIR"), "/src/version.rs"),
        plants: PLANTS,
        tables: &[versions::rows::ROWS],
        ..Plants::NONE
    };
    plants.check();
}
