//! Each marker of repair bites (spec/HEAL.md 4; the kernel's DESIGN 5.4
//! gate 10, for sites no door input reaches yet): with the rule switched
//! off, the rows named for it go red, and with every rule on every row is
//! green. Every row runs with HEAL 7.3 item 15's seam off and on; a row is
//! red when either way is.
//!
//! Node does not call `repair.rs` until step HT ends (HEAL 6), so no world
//! reaches these sites, and `sim-run kernel-events --off` turns no table
//! red for them: these rows are their bites. The switch is one number for
//! the whole process, so this binary has one test, which switches each
//! rule off in turn. Run with `--features switch`.
//!
//! By hand, each planted in a copy of `repair.rs`, the rows run, then
//! taken out, the rows caught the page's six changes left out (HEAL 2.12
//! items 1 to 6) and two mistakes of the builder's own:
//! 1. boot takes no unsure mark: `an_unsure_copy_neither_votes_nor_stands`
//!    and two more unsure rows, and the drawn
//!    `no_drawn_run_lets_a_marked_copy_vote_or_stand` (a copy that lost a
//!    committed entry at boot's cut stands, or votes, for a leader without
//!    it);
//! 2. an answer kept whatever its term: `an_answer_of_another_term_is_dropped`,
//!    `a_late_answer_of_an_old_history_is_not_kept`, `each_reason_is_counted`,
//!    and the world's scripted
//!    `an_old_leaders_late_answer_after_a_replacement_is_dropped` (two
//!    histories mixed); the drawn world never brings an answer of another
//!    term, which needs the same index to go bad twice across a
//!    replacement;

//! 3. a marked leader that never hands over: four hand-over rows,
//!    `each_reason_is_counted`, and the drawn
//!    `every_drawn_run_ends_repaired_but_at_the_edge` (a leader's own new
//!    batch goes bad before it is sent, and the group never commits again,
//!    the model's F3);
//! 4. a peer that answers only below its commit, as with the seam off,
//!    now the default (HEAL 7.3 item 15):
//!    `a_peer_answers_on_its_entrys_term_before_its_commit_covers_it`, the
//!    world's scripted answer of another term, and, with the seam on, the
//!    drawn `every_drawn_run_ends_repaired_but_at_the_edge` (two copies
//!    hold a batch bad before any commit is known, and the one good copy
//!    never answers, the model's F4, which with the seam off the world
//!    counts as item 15's edge);
//! 5. a repair row's flush not tied to its mark (any flush of a kept mark
//!    at that index clears it): `the_mark_clears_only_at_its_own_rows_flush`;
//! 6. an ask sent once and never again: nine rows,
//!    `an_ask_goes_again_each_election_ms` and the drawn
//!    `every_drawn_run_ends_repaired_but_at_the_edge` among them; and a
//!    leader's append that leaves the mark of the entry it replaced:
//!    `a_leaders_append_that_replaces_a_marked_entry_drops_its_mark`,
//!    `a_flush_after_the_entry_was_replaced_changes_nothing` and the drawn
//!    `every_drawn_run_ends_repaired_but_at_the_edge`;
//! 7. the builder's own, an append's cut that keeps a mark at its first
//!    index (`<=` for `<`): `a_flush_after_the_entry_was_replaced_changes_nothing`
//!    and the drawn `every_drawn_run_ends_repaired_but_at_the_edge`;
//! 8. the builder's own, a hand-over to the voter with the lowest match:
//!    three hand-over rows.

#![cfg(feature = "switch")]

extern crate alloc;

mod repairs;

use alloc::collections::BTreeSet;
use core::panic::AssertUnwindSafe;
use std::panic::catch_unwind;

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

/// The rows that are red now, with HEAL 7.3 item 15's seam off or on, a
/// panic counted as red.
fn red() -> Vec<&'static str> {
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let mut red = Vec::new();
    for by_term in [false, true] {
        repairs::set_by_term(by_term);
        for (name, row) in repairs::rows::ROWS {
            if !red.contains(name) && !matches!(catch_unwind(AssertUnwindSafe(row)), Ok(Ok(()))) {
                red.push(*name);
            }
        }
    }
    repairs::set_by_term(false);
    std::panic::set_hook(hook);
    red
}

/// Every id marked in `repair.rs`.
fn marked() -> BTreeSet<String> {
    let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/repair.rs")).unwrap();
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
    assert_eq!(marked(), ids, "the ids repair.rs marks, and the ids with a plant");
    rule::switch_all_on();
    assert_eq!(red(), Vec::<&str>::new(), "red with every rule on");
    let mut missed = Vec::new();
    for id in &ids {
        rule::switch_off(id);
        let red = red();
        rule::switch_all_on();
        println!("{id} off: {} of {} rows red: {}", red.len(), repairs::rows::ROWS.len(), red.join(", "));
        for &(_, row) in PLANTS.iter().filter(|(i, _)| i == id) {
            if !red.contains(&row) {
                missed.push(format!("{id}: {row} stayed green (red: {red:?})"));
            }
        }
    }
    assert!(missed.is_empty(), "plants not caught:\n{}", missed.join("\n"));
}
