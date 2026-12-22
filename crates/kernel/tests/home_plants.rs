//! Each marker of the home records bites (spec/HEAL.md 4; the kernel's
//! DESIGN 5.4 gate 10, for sites no door input reaches yet): with the rule
//! switched off, the rows named for it go red, and with every rule on every
//! row is green.
//!
//! Node does not call `home.rs` until step HT ends (HEAL 6), so no world
//! reaches these sites, and `sim-run kernel-events --off` turns no table
//! red for them: these rows are their bites. The switch is one number for
//! the whole process, so this binary has one test, which switches each
//! rule off in turn. Run with `--features switch`.

#![cfg(feature = "switch")]

extern crate alloc;

mod homes;

use alloc::collections::BTreeSet;
use core::panic::AssertUnwindSafe;
use std::panic::catch_unwind;

/// Each id with a marker in `home.rs`, and a row its off form must turn
/// red; an id listed twice must turn both red. HEAL 4's tests, the
/// kernel's half: `home-records.1`, every copy holding the same records,
/// and not none; `growth.5`, a group's record written once; `handback.5`,
/// a lead hint never undone, by a first placement or an update;
/// `handback.6`, the pick of the stored placement's first machine, in its
/// order, at a first placement and at an update that drops the preferred
/// member; `meta-directory.1`, an update making the record its group's
/// config; `meta-directory.4`, a removed copy's delete only once the
/// record leaves it out. The page's model row is red for each id but
/// `meta-directory.4`, whose check is a lookup the model does not make.
const PLANTS: &[(&str, &str)] = &[
    ("home-records.1", "the_first_entry_makes_every_record"),
    ("home-records.1", "two_copies_fed_one_log_hold_one_table"),
    ("home-records.1", "the_table_follows_the_pages_model"),
    ("growth.5", "a_founding_record_in_a_later_entry_changes_nothing"),
    ("growth.5", "a_second_founding_record_of_one_group_changes_nothing"),
    ("growth.5", "the_first_entry_is_the_first_the_table_takes"),
    ("growth.5", "the_table_follows_the_pages_model"),
    ("handback.5", "a_lead_hint_before_the_first_placement_is_kept"),
    ("handback.5", "an_update_never_undoes_a_lead_hint"),
    ("handback.5", "an_update_whose_placement_keeps_the_preferred_member_keeps_it"),
    ("handback.5", "an_update_keeps_a_hint_outside_the_placement"),
    ("handback.5", "the_table_follows_the_pages_model"),
    ("handback.6", "a_first_placement_picks_its_least_preferred_machine"),
    ("handback.6", "the_order_breaks_ties_by_the_lower_peer_id"),
    ("handback.6", "first_placements_spread_the_preferred_members"),
    ("handback.6", "a_hint_the_placement_leaves_out_is_picked_again"),
    ("handback.6", "an_update_whose_placement_drops_the_preferred_member_picks_its_first"),
    ("handback.6", "the_table_follows_the_pages_model"),
    ("meta-directory.1", "an_update_makes_the_record_its_groups_config"),
    ("meta-directory.1", "an_update_with_a_shorter_placement_takes_its_config_alone"),
    ("meta-directory.1", "the_table_follows_the_pages_model"),
    ("meta-directory.4", "a_removed_copy_may_delete_once_the_record_leaves_it_out"),
    ("meta-directory.4", "a_copy_added_after_the_records_at_is_not_removed"),
];

/// The rows that are red now, a panic counted as red.
fn red() -> Vec<&'static str> {
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let red = homes::rows::ROWS
        .iter()
        .filter(|(_, row)| !matches!(catch_unwind(AssertUnwindSafe(row)), Ok(Ok(()))))
        .map(|(name, _)| *name)
        .collect();
    std::panic::set_hook(hook);
    red
}

/// Every id marked in `home.rs`.
fn marked() -> BTreeSet<String> {
    let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/home.rs")).unwrap();
    text.split("rule!(")
        .skip(1)
        .map(|part| part.trim_start().strip_prefix('"').unwrap().split('"').next().unwrap().to_string())
        .collect()
}

/// Each id off in turn: its rows red, and every row green with all on.
/// Prints, for each id, the rows its off form turns red. Every id the file
/// marks is in the list, and each listed id is marked, so a marker added
/// without a plant fails here.
#[test]
#[allow(clippy::print_stdout)]
fn each_marker_bites() {
    let ids: BTreeSet<String> = PLANTS.iter().map(|(id, _)| (*id).to_string()).collect();
    assert_eq!(marked(), ids, "the ids home.rs marks, and the ids with a plant");
    rule::switch_all_on();
    assert_eq!(red(), Vec::<&str>::new(), "red with every rule on");
    let mut missed = Vec::new();
    for id in &ids {
        rule::switch_off(id);
        let red = red();
        rule::switch_all_on();
        println!("{id} off: {} of {} rows red: {}", red.len(), homes::rows::ROWS.len(), red.join(", "));
        for &(_, row) in PLANTS.iter().filter(|(i, _)| i == id) {
            if !red.contains(&row) {
                missed.push(format!("{id}: {row} stayed green (red: {red:?})"));
            }
        }
    }
    assert!(missed.is_empty(), "plants not caught:\n{}", missed.join("\n"));
}
