//! Founding, the kernel's half (spec/HEAL.md 2.3): every row green,
//! then each marker of `found.rs` switched off in turn
//! (`rule::plants`). The rows are in `founds/rows.rs`.
//!
//! Node does not call `found.rs` yet (HEAL 6), so no world reaches its
//! markers and `sim-run kernel-events --off` turns no table red for
//! them: these rows are their bites.

extern crate alloc;

mod founds;

use kernel::name_hash;
use rule::plants::Plants;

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
    ("genesis-conditional-create.6", "a_kept_answer_to_a_write_or_a_create_opens_at_once"),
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

#[test]
fn every_row_is_green_and_each_marker_bites() {
    let plants = Plants {
        src: concat!(env!("CARGO_MANIFEST_DIR"), "/src/found.rs"),
        plants: PLANTS,
        tables: &[founds::rows::ROWS],
        ..Plants::NONE
    };
    plants.check();
}

#[test]
fn a_name_hash_is_the_same_for_the_same_project_and_name() {
    assert_eq!(name_hash("shop", "orders"), name_hash("shop", "orders"));
    assert_ne!(name_hash("shop", "orders"), name_hash("shop", "order"));
    assert_ne!(name_hash("shop", "orders"), name_hash("shopo", "rders"));
    assert_ne!(name_hash("shop", "orders")[..8], name_hash("shop", "orders")[8..]);
}

/// One hash's value, worked out apart from this code: FNV-1a 64 of
/// `shop`, 0, `orders`, 0 is 0xa621_412b_e1e4_f08e, and with the last
/// byte 1 it is 0xa621_422b_e1e4_f241; each goes low byte first.
#[test]
fn a_name_hash_has_the_value_the_page_gives() {
    let want = [0x8e, 0xf0, 0xe4, 0xe1, 0x2b, 0x41, 0x21, 0xa6, 0x41, 0xf2, 0xe4, 0xe1, 0x2b, 0x42, 0x21, 0xa6];
    assert_eq!(name_hash("shop", "orders"), want);
}
