//! A full disk (spec/HEAL.md 2.11): every row green, then each marker of
//! `full.rs` switched off in turn (`rule::plants`). The rows are in
//! `fulls/`: the refusals (`rows.rs`), the full follower on healing's
//! worlds (`follow.rs`) and two drawn checks (`props.rs`). `journal.15`
//! is marked four times, for the space's short, which writes are data, a
//! ping that says full, and full past `evict.after`; off, all four are.
//!
//! Node does not call `full.rs` yet (HEAL 6), so no world reaches its
//! markers and `sim-run kernel-events --off` turns no table red for
//! them: these rows are their bites.

extern crate alloc;

mod common;
mod fulls;
// `heals` loads the draws file itself, for the files that take no
// `common`; this one takes both.
#[allow(clippy::duplicate_mod)]
mod heals;

use rule::plants::Plants;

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

#[test]
fn every_row_is_green_and_each_marker_bites() {
    let plants = Plants {
        src: concat!(env!("CARGO_MANIFEST_DIR"), "/src/full.rs"),
        plants: PLANTS,
        tables: &[fulls::rows::ROWS, fulls::follow::ROWS, fulls::props::ROWS],
        ..Plants::NONE
    };
    plants.check();
}
