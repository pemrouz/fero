//! Each marker of founding bites (spec/HEAL.md 4; the kernel's DESIGN 5.4
//! gate 10, for sites no door input reaches yet): with the rule switched
//! off, the rows named for it go red, and with every rule on every row is
//! green.
//!
//! Node does not call `found.rs` until step HT ends (HEAL 6), so no world
//! reaches these sites, and `sim-run kernel-events --off` turns no table
//! red for them: these rows are their bites. The switch is one number for
//! the whole process, so this binary has one test, which switches each
//! rule off in turn. Run with `--features switch`.

#![cfg(feature = "switch")]

extern crate alloc;

mod founds;

use alloc::collections::BTreeSet;
use core::panic::AssertUnwindSafe;
use std::panic::catch_unwind;

/// Each id with a marker in `found.rs`, and a row its off form must turn
/// red; an id listed twice must turn both red. HEAL 4's tests, the
/// kernel's half: `.2`, the candidate on the disk before any create;
/// `.3`, a found only on the store's answer of its own candidate; `.4`, a
/// group record of every group and only the home share's seed rows in the
/// first entry; `.5`, the stored id kept over its own candidate; `.6`, a
/// dir that holds the id never founds; `.7`, settings that name another
/// box never found; `.8`, each group opening only its own share;
/// `growth.5`, the least loaded listed machine as first voter (its first
/// site) and only the machine a record names making the group (its
/// second); `soft-directory.10`, the directories asked again after a
/// growing delay, never given up. For each id one row of the drawn runs
/// is red too.
const PLANTS: &[(&str, &str)] = &[
    ("genesis-conditional-create.2", "a_dir_with_nothing_writes_a_candidate_first"),
    ("genesis-conditional-create.2", "the_store_is_asked_only_once_the_candidate_is_written"),
    ("genesis-conditional-create.2", "drawn_runs_found_one_id_a_name"),
    ("genesis-conditional-create.3", "another_id_stored_is_kept_and_never_founded"),
    ("genesis-conditional-create.3", "drawn_runs_found_one_id_a_name"),
    ("genesis-conditional-create.4", "the_first_entry_holds_the_records_in_the_pages_order"),
    ("genesis-conditional-create.4", "every_group_gets_a_founding_record_the_home_group_first"),
    ("genesis-conditional-create.4", "the_first_entry_holds_the_home_shares_rows_and_no_other"),
    ("genesis-conditional-create.4", "the_model_the_first_entry_applies_no_other_groups_row"),
    ("genesis-conditional-create.4", "drawn_runs_first_entries_read_back_as_the_page_says"),
    ("genesis-conditional-create.5", "another_id_stored_is_kept_and_never_founded"),
    ("genesis-conditional-create.5", "drawn_runs_end_with_every_opener_holding_the_id"),
    ("genesis-conditional-create.6", "a_dir_that_holds_the_id_opens_at_once"),
    ("genesis-conditional-create.6", "a_dir_that_holds_the_id_never_founds_whatever_comes"),
    ("genesis-conditional-create.6", "drawn_runs_never_found_from_a_dir_that_holds_the_id"),
    ("genesis-conditional-create.7", "any_other_host_is_another_box"),
    ("genesis-conditional-create.7", "drawn_runs_never_found_across_boxes"),
    ("genesis-conditional-create.8", "an_opening_holds_its_placement_then_its_shares_rows"),
    ("genesis-conditional-create.8", "every_seed_row_lands_once_in_the_group_of_its_slot"),
    ("genesis-conditional-create.8", "the_model_each_group_opens_only_its_own_share"),
    ("genesis-conditional-create.8", "drawn_runs_first_entries_read_back_as_the_page_says"),
    ("growth.5", "the_first_voter_is_the_listed_machine_of_fewest_groups"),
    ("growth.5", "first_voters_spread_as_groups_are_made"),
    ("growth.5", "only_the_machine_a_record_names_makes_the_group"),
    ("growth.5", "a_record_naming_another_voter_makes_nothing_here"),
    ("growth.5", "the_model_only_the_named_machine_makes_a_group_once"),
    ("growth.5", "drawn_runs_first_entries_read_back_as_the_page_says"),
    ("soft-directory.10", "the_directories_are_asked_again_after_a_growing_delay"),
    ("soft-directory.10", "it_never_gives_up_looking"),
    ("soft-directory.10", "drawn_runs_end_with_every_opener_holding_the_id"),
];

/// The rows that are red now, a panic counted as red.
fn red() -> Vec<&'static str> {
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let red = founds::rows::ROWS
        .iter()
        .filter(|(_, row)| !matches!(catch_unwind(AssertUnwindSafe(row)), Ok(Ok(()))))
        .map(|(name, _)| *name)
        .collect();
    std::panic::set_hook(hook);
    red
}

/// Every id marked in `found.rs`.
fn marked() -> BTreeSet<String> {
    let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/found.rs")).unwrap();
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
    assert_eq!(marked(), ids, "the ids found.rs marks, and the ids with a plant");
    rule::switch_all_on();
    assert_eq!(red(), Vec::<&str>::new(), "red with every rule on");
    let mut missed = Vec::new();
    for id in &ids {
        rule::switch_off(id);
        let red = red();
        rule::switch_all_on();
        println!("{id} off: {} of {} rows red: {}", red.len(), founds::rows::ROWS.len(), red.join(", "));
        for &(_, row) in PLANTS.iter().filter(|(i, _)| i == id) {
            if !red.contains(&row) {
                missed.push(format!("{id}: {row} stayed green (red: {red:?})"));
            }
        }
    }
    assert!(missed.is_empty(), "plants not caught:\n{}", missed.join("\n"));
}
