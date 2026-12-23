//! Repair from a peer, the kernel's half (spec/HEAL.md 2.12): every row
//! green, then each marker of `repair.rs` switched off in turn
//! (`rule::plants`). The rows are in `repairs/rows.rs`, each run with
//! HEAL 7.3 item 15's seam off and on.
//!
//! Node does not call `repair.rs` yet (HEAL 6), so no world reaches its
//! markers and `sim-run kernel-events --off` turns no table red for
//! them: these rows are their bites.

extern crate alloc;

mod repairs;

use rule::plants::Plants;

/// Each id with a marker in `repair.rs`, and a row its off form must turn
/// red; an id listed twice must turn both red. HEAL 4's `repair` tests,
/// the kernel's half: `disk-incarnation.1`, no mark taken at boot or at a
/// read-back, no unsure mark (change 1) or one cleared on any append, and
/// a mark left on an entry a leader's append or snapshot replaced (change
/// 6), so a drawn copy votes on a bad batch it was told of and clears a
/// mark it never held; `.1`, a marked or unsure copy that votes, in a row
/// and in a drawn run; `.2`, one that stands, and a marked leader that
/// does not hand over (change 3), so a drawn group with a leader's own
/// batch bad and no other copy of it never ends repaired; `.3`, a peer
/// that answers with no entry there or one of another term (change 2's
/// other half), and past its commit with the seam off; `.4`, a marked peer
/// that answers; `.5`, no ask, and an answer kept late, twice, of another
/// term (change 2) or with a checksum that fails, so a drawn copy keeps a
/// garbled batch and clears its mark on bad bytes; `.6`, a mark cleared at
/// the keep, before its repair row is flushed (change 5), so a drawn copy
/// votes while its disk still holds the bad batch.
const PLANTS: &[(&str, &str)] = &[
    ("disk-incarnation.1", "boot_marks_each_bad_batch_and_asks_every_other_copy"),
    ("disk-incarnation.1", "an_unsure_copy_neither_votes_nor_stands"),
    ("disk-incarnation.1", "a_bad_batch_read_back_is_marked_and_asked_at_once"),
    ("disk-incarnation.1", "an_unsure_copy_stays_unsure_on_an_older_terms_commit"),
    ("disk-incarnation.1", "an_unsure_copy_stays_unsure_while_its_commit_is_not_past_its_cut"),
    ("disk-incarnation.1", "an_unsure_copy_clears_when_a_leader_replaces_its_log_at_or_below_its_cut"),
    ("disk-incarnation.1", "an_unsure_copy_takes_nothing_from_a_term_below_its_logs_last"),
    ("disk-incarnation.1", "a_leaders_append_that_replaces_a_marked_entry_drops_its_mark"),
    ("disk-incarnation.1", "an_installed_snapshot_drops_the_marks_it_covers"),
    ("disk-incarnation.1", "no_drawn_run_lets_a_marked_copy_vote_or_stand"),
    ("disk-incarnation.1", "no_drawn_run_clears_a_mark_before_its_batch_is_flushed"),
    ("par-repair.1", "boot_marks_each_bad_batch_and_asks_every_other_copy"),
    ("par-repair.1", "an_unsure_copy_neither_votes_nor_stands"),
    ("par-repair.1", "a_good_answer_is_kept_and_waits_for_its_flush"),
    ("par-repair.1", "no_drawn_run_lets_a_marked_copy_vote_or_stand"),
    ("par-repair.2", "boot_marks_each_bad_batch_and_asks_every_other_copy"),
    ("par-repair.2", "an_unsure_copy_neither_votes_nor_stands"),
    ("par-repair.2", "a_leader_that_marks_a_batch_hands_over_to_the_highest_match"),
    ("par-repair.2", "a_leader_still_leading_hands_over_again_to_another"),
    ("par-repair.2", "no_drawn_run_lets_a_marked_copy_vote_or_stand"),
    ("par-repair.2", "every_drawn_run_ends_repaired_but_at_the_edge"),
    ("par-repair.3", "a_peer_whose_entry_has_another_term_does_not_answer"),
    ("par-repair.3", "a_peer_with_no_entry_there_does_not_answer"),
    ("par-repair.3", "with_the_seam_off_a_peer_answers_only_below_its_commit"),
    ("par-repair.3", "the_seam_is_off_by_default"),
    ("par-repair.4", "a_marked_peer_does_not_answer_for_its_mark"),
    ("par-repair.5", "an_ask_goes_again_each_election_ms"),
    ("par-repair.5", "an_answer_of_another_term_is_dropped"),
    ("par-repair.5", "an_answer_whose_checksum_fails_is_dropped"),
    ("par-repair.5", "an_answer_that_comes_twice_is_kept_once"),
    ("par-repair.5", "a_late_answer_of_an_old_history_is_not_kept"),
    ("par-repair.5", "no_drawn_run_mixes_two_histories"),
    ("par-repair.5", "no_drawn_run_clears_a_mark_before_its_batch_is_flushed"),
    ("par-repair.5", "every_drawn_run_ends_repaired_but_at_the_edge"),
    ("par-repair.6", "a_good_answer_is_kept_and_waits_for_its_flush"),
    ("par-repair.6", "the_mark_clears_only_at_its_own_rows_flush"),
    ("par-repair.6", "no_drawn_run_lets_a_marked_copy_vote_or_stand"),
    ("par-repair.6", "no_drawn_run_clears_a_mark_before_its_batch_is_flushed"),
];

#[test]
fn every_row_is_green_and_each_marker_bites() {
    let plants = Plants {
        src: concat!(env!("CARGO_MANIFEST_DIR"), "/src/repair.rs"),
        plants: PLANTS,
        tables: &[repairs::rows::ROWS],
        ways: &[|| repairs::set_by_term(false), || repairs::set_by_term(true)],
        ..Plants::NONE
    };
    plants.check();
}
