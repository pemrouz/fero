//! The rows of repair, each named for what it holds. The ids that turn a
//! row red when switched off, and the rows that caught each of the page's
//! six changes left out, are named in `tests/repair_plants.rs`.

use kernel::repair::{Counts, Facts, Taken, NEVER};

use super::*;

/// Every row, by name.
pub const ROWS: &[(&str, Row)] = &[
    ("a_copy_with_no_mark_votes_and_stands", a_copy_with_no_mark_votes_and_stands),
    ("boot_marks_each_bad_batch_and_asks_every_other_copy", boot_marks_each_bad_batch_and_asks_every_other_copy),
    ("boot_takes_the_filed_marks", boot_takes_the_filed_marks),
    ("boot_writes_nothing_when_the_file_holds_the_marks", boot_writes_nothing_when_the_file_holds_the_marks),
    ("an_unsure_copy_neither_votes_nor_stands", an_unsure_copy_neither_votes_nor_stands),
    ("a_bad_batch_read_back_is_marked_and_asked_at_once", a_bad_batch_read_back_is_marked_and_asked_at_once),
    ("a_bad_batch_found_twice_is_held_once", a_bad_batch_found_twice_is_held_once),
    ("a_mark_of_another_term_takes_its_index", a_mark_of_another_term_takes_its_index),
    ("marks_rise_by_index_and_first_is_the_lowest", marks_rise_by_index_and_first_is_the_lowest),
    (
        "a_mark_at_or_below_the_applied_index_stops_no_apply_but_still_the_vote",
        a_mark_at_or_below_the_applied_index_stops_no_apply_but_still_the_vote,
    ),
    ("the_copies_leave_this_copy_out", the_copies_leave_this_copy_out),
    ("an_ask_goes_again_each_election_ms", an_ask_goes_again_each_election_ms),
    ("a_kept_answer_is_not_asked_again", a_kept_answer_is_not_asked_again),
    (
        "a_leaders_append_that_replaces_a_marked_entry_drops_its_mark",
        a_leaders_append_that_replaces_a_marked_entry_drops_its_mark,
    ),
    ("an_append_past_every_mark_changes_nothing", an_append_past_every_mark_changes_nothing),
    ("an_installed_snapshot_drops_the_marks_it_covers", an_installed_snapshot_drops_the_marks_it_covers),
    ("a_peer_answers_when_its_entry_has_the_asked_term", a_peer_answers_when_its_entry_has_the_asked_term),
    ("a_peer_whose_entry_has_another_term_does_not_answer", a_peer_whose_entry_has_another_term_does_not_answer),
    ("a_peer_with_no_entry_there_does_not_answer", a_peer_with_no_entry_there_does_not_answer),
    (
        "a_peer_answers_on_its_entrys_term_before_its_commit_covers_it",
        a_peer_answers_on_its_entrys_term_before_its_commit_covers_it,
    ),
    ("with_the_seam_off_a_peer_answers_only_below_its_commit", with_the_seam_off_a_peer_answers_only_below_its_commit),
    ("the_seam_is_off_by_default", the_seam_is_off_by_default),
    ("a_marked_peer_does_not_answer_for_its_mark", a_marked_peer_does_not_answer_for_its_mark),
    ("a_message_of_another_verb_changes_nothing", a_message_of_another_verb_changes_nothing),
    ("a_good_answer_is_kept_and_waits_for_its_flush", a_good_answer_is_kept_and_waits_for_its_flush),
    ("the_mark_clears_only_at_its_own_rows_flush", the_mark_clears_only_at_its_own_rows_flush),
    ("an_answer_of_another_term_is_dropped", an_answer_of_another_term_is_dropped),
    ("an_answer_whose_checksum_fails_is_dropped", an_answer_whose_checksum_fails_is_dropped),
    ("an_answer_that_comes_twice_is_kept_once", an_answer_that_comes_twice_is_kept_once),
    ("an_answer_with_no_mark_waiting_is_late", an_answer_with_no_mark_waiting_is_late),
    ("a_late_answer_of_an_old_history_is_not_kept", a_late_answer_of_an_old_history_is_not_kept),
    ("a_flush_after_the_entry_was_replaced_changes_nothing", a_flush_after_the_entry_was_replaced_changes_nothing),
    ("an_unsure_copy_clears_once_its_commit_passes_its_cut", an_unsure_copy_clears_once_its_commit_passes_its_cut),
    (
        "an_unsure_copy_stays_unsure_while_its_commit_is_not_past_its_cut",
        an_unsure_copy_stays_unsure_while_its_commit_is_not_past_its_cut,
    ),
    ("an_unsure_copy_stays_unsure_on_an_older_terms_commit", an_unsure_copy_stays_unsure_on_an_older_terms_commit),
    (
        "an_unsure_copy_clears_when_a_leader_replaces_its_log_at_or_below_its_cut",
        an_unsure_copy_clears_when_a_leader_replaces_its_log_at_or_below_its_cut,
    ),
    (
        "an_unsure_copy_clears_when_a_snapshot_passes_its_cut_or_drops_its_log",
        an_unsure_copy_clears_when_a_snapshot_passes_its_cut_or_drops_its_log,
    ),
    ("an_unsure_copy_with_a_bad_batch_waits_for_both", an_unsure_copy_with_a_bad_batch_waits_for_both),
    (
        "a_leader_that_marks_a_batch_hands_over_to_the_highest_match",
        a_leader_that_marks_a_batch_hands_over_to_the_highest_match,
    ),
    ("a_leader_still_leading_hands_over_again_to_another", a_leader_still_leading_hands_over_again_to_another),
    (
        "a_leader_passing_over_the_voter_it_tried_reads_each_voters_own_match",
        a_leader_passing_over_the_voter_it_tried_reads_each_voters_own_match,
    ),
    ("a_leader_that_stepped_down_hands_over_no_more", a_leader_that_stepped_down_hands_over_no_more),
    ("a_follower_with_a_mark_hands_nothing_over", a_follower_with_a_mark_hands_nothing_over),
    ("a_lone_voter_hands_over_to_none_but_asks_its_learner", a_lone_voter_hands_over_to_none_but_asks_its_learner),
    ("one_write_of_the_marks_files_at_a_time", one_write_of_the_marks_files_at_a_time),
    ("a_copy_with_no_mark_takes_no_look", a_copy_with_no_mark_takes_no_look),
    ("a_leader_whose_last_mark_clears_needs_no_look", a_leader_whose_last_mark_clears_needs_no_look),
    ("each_reason_is_counted", each_reason_is_counted),
    ("no_drawn_run_loses_a_committed_batch", no_drawn_run_loses_a_committed_batch),
    ("no_drawn_run_mixes_two_histories", no_drawn_run_mixes_two_histories),
    ("no_drawn_run_lets_a_marked_copy_vote_or_stand", no_drawn_run_lets_a_marked_copy_vote_or_stand),
    ("no_drawn_run_clears_a_mark_before_its_batch_is_flushed", no_drawn_run_clears_a_mark_before_its_batch_is_flushed),
    ("every_drawn_run_ends_repaired_but_at_the_edge", every_drawn_run_ends_repaired_but_at_the_edge),
    (
        "an_unsure_copy_does_not_stand_after_a_heartbeat_below_its_cut",
        an_unsure_copy_does_not_stand_after_a_heartbeat_below_its_cut,
    ),
    (
        "an_old_leaders_late_answer_after_a_replacement_is_dropped",
        an_old_leaders_late_answer_after_a_replacement_is_dropped,
    ),
    (
        "a_kept_batch_whose_entry_was_replaced_before_its_flush_is_not_applied",
        a_kept_batch_whose_entry_was_replaced_before_its_flush_is_not_applied,
    ),
    (
        "an_unsure_copy_takes_nothing_from_a_term_below_its_logs_last",
        an_unsure_copy_takes_nothing_from_a_term_below_its_logs_last,
    ),
    ("a_vote_row_lost_at_the_journals_end_is_open", a_vote_row_lost_at_the_journals_end_is_open),
];

/// A copy booted at `T0` with what boot found, its marks' write flushed,
/// and its effects emptied.
fn booted(found: &[Mark], filed: &[Mark], unsure: Option<Unsure>) -> (Repair, Fx) {
    let (mut r, mut fx) = copy();
    r.boot(T0, found, filed, unsure, &mut fx);
    if fx.write {
        fx.clear();
        r.written(&mut fx);
    }
    fx.clear();
    (r, fx)
}

/// The good batch at index 5 of term 2.
fn five() -> Vec<u8> {
    batch(2, 5)
}

/// A batch of term 2 at 5 whose checksum fails.
fn garbled() -> Vec<u8> {
    let mut b = five();
    let k = b.len() / 2;
    if let Some(x) = b.get_mut(k) {
        *x ^= 0x40;
    }
    b
}

fn a_copy_with_no_mark_votes_and_stands() -> Result<(), String> {
    let (r, _) = copy();
    free(&r, "a copy with no mark")?;
    same("due", r.due(), NEVER)?;
    same("first", r.first(0), NEVER)?;
    hold(!r.unsure(), "unsure")?;
    same("marks", marks(&r), vec![])
}

fn boot_marks_each_bad_batch_and_asks_every_other_copy() -> Result<(), String> {
    let (mut r, mut fx) = copy();
    r.boot(T0, &[mark(5, 2), mark(9, 3)], &[], None, &mut fx);
    held(&r, "a copy holding two marks")?;
    same("marks", marks(&r), vec![mark(5, 2), mark(9, 3)])?;
    same("asks", asks(&fx), vec![(B, 5, 2), (C, 5, 2), (D, 5, 2), (B, 9, 3), (C, 9, 3), (D, 9, 3)])?;
    hold(fx.write, "the bad file written")?;
    same("due", r.due(), T0 + E)?;
    same("first", r.first(0), 5)
}

fn boot_takes_the_filed_marks() -> Result<(), String> {
    let (mut r, mut fx) = copy();
    r.boot(T0, &[mark(9, 3)], &[mark(5, 2)], None, &mut fx);
    held(&r, "a copy with a filed mark")?;
    same("marks", marks(&r), vec![mark(5, 2), mark(9, 3)])?;
    same("asks", asks(&fx).len(), 6)?;
    hold(fx.write, "the bad file written with the found mark")
}

fn boot_writes_nothing_when_the_file_holds_the_marks() -> Result<(), String> {
    let (mut r, mut fx) = copy();
    r.boot(T0, &[mark(5, 2)], &[mark(5, 2)], None, &mut fx);
    held(&r, "a copy with a filed mark")?;
    same("marks", marks(&r), vec![mark(5, 2)])?;
    same("asks", asks(&fx), vec![(B, 5, 2), (C, 5, 2), (D, 5, 2)])?;
    hold(!fx.write, "the bad file written again as it was")
}

fn an_unsure_copy_neither_votes_nor_stands() -> Result<(), String> {
    let (mut r, mut fx) = copy();
    r.boot(T0, &[], &[], unsure(9), &mut fx);
    held(&r, "an unsure copy")?;
    hold(r.unsure(), "not unsure")?;
    same("asks", asks(&fx), vec![])?;
    hold(!fx.write, "a write when the files hold it all")?;
    same("due", r.due(), NEVER)?;
    same("first", r.first(0), NEVER)
}

fn a_bad_batch_read_back_is_marked_and_asked_at_once() -> Result<(), String> {
    let (mut r, mut fx) = booted(&[], &[], None);
    r.found(T0 + 7, mark(7, 3), &follows(B, TERM), &mut fx);
    held(&r, "a copy that found a bad batch")?;
    same("asks", asks(&fx), vec![(B, 7, 3), (C, 7, 3), (D, 7, 3)])?;
    hold(fx.write, "the bad file not written")?;
    same("transfer", fx.transfer, None)?;
    same("due", r.due(), T0 + 7 + E)
}

fn a_bad_batch_found_twice_is_held_once() -> Result<(), String> {
    let (mut r, mut fx) = booted(&[], &[], None);
    r.found(T0, mark(7, 3), &follows(B, TERM), &mut fx);
    r.written(&mut fx);
    fx.clear();
    r.found(T0 + 1, mark(7, 3), &follows(B, TERM), &mut fx);
    same("marks", marks(&r), vec![mark(7, 3)])?;
    same("asks", asks(&fx), vec![])?;
    hold(!fx.write, "the bad file written again for nothing")?;
    same("due", r.due(), T0 + E)
}

fn a_mark_of_another_term_takes_its_index() -> Result<(), String> {
    let (mut r, mut fx) = booted(&[mark(7, 2)], &[], None);
    r.found(T0 + 1, mark(7, 3), &follows(B, TERM), &mut fx);
    same("marks", marks(&r), vec![mark(7, 3)])?;
    same("asks", asks(&fx), vec![(B, 7, 3), (C, 7, 3), (D, 7, 3)])
}

fn marks_rise_by_index_and_first_is_the_lowest() -> Result<(), String> {
    let (mut r, mut fx) = booted(&[], &[], None);
    for i in [9, 5, 7] {
        r.found(T0, mark(i, 3), &follows(B, TERM), &mut fx);
    }
    same("marks", marks(&r), vec![mark(5, 3), mark(7, 3), mark(9, 3)])?;
    same("first", r.first(0), 5)
}

/// A batch read back bad after its apply: its state is in, so the apply
/// goes on past it, up to the next mark above the applied index; the copy
/// still neither votes nor stands.
fn a_mark_at_or_below_the_applied_index_stops_no_apply_but_still_the_vote() -> Result<(), String> {
    let (mut r, mut fx) = booted(&[], &[], None);
    r.found(T0, mark(4, 2), &follows(B, TERM), &mut fx);
    r.found(T0, mark(9, 3), &follows(B, TERM), &mut fx);
    same("first above 3, the mark at 4", r.first(3), 4)?;
    same("first above 4, applied there", r.first(4), 9)?;
    same("first above 6", r.first(6), 9)?;
    same("first above 9", r.first(9), NEVER)?;
    held(&r, "a copy holding a mark at or below its applied index")
}

fn the_copies_leave_this_copy_out() -> Result<(), String> {
    let mut r = Repair::new(ME, opts());
    r.copies(&[B, ME, C], &[]);
    let mut fx = Fx::new();
    r.boot(T0, &[mark(5, 2)], &[], None, &mut fx);
    same("asks", asks(&fx), vec![(B, 5, 2), (C, 5, 2)])
}

fn an_ask_goes_again_each_election_ms() -> Result<(), String> {
    let (mut r, mut fx) = booted(&[mark(5, 2)], &[], None);
    r.look(T0 + E - 1, &follows(B, TERM), &mut fx);
    same("asks before election.ms", asks(&fx), vec![])?;
    same("due", r.due(), T0 + E)?;
    r.look(T0 + E, &follows(B, TERM), &mut fx);
    same("asks at election.ms", asks(&fx), vec![(B, 5, 2), (C, 5, 2), (D, 5, 2)])?;
    same("due", r.due(), T0 + 2 * E)?;
    fx.clear();
    r.look(T0 + 2 * E + 3, &follows(B, TERM), &mut fx);
    same("asks after", asks(&fx).len(), 3)?;
    same("due", r.due(), T0 + 3 * E + 3)
}

fn a_kept_answer_is_not_asked_again() -> Result<(), String> {
    let (mut r, mut fx) = booted(&[mark(5, 2), mark(9, 3)], &[], None);
    let got = r.repaired(&read(&answer(B, 5, 2, &five())), &mut fx);
    same("taken", got, Taken::Keep(mark(5, 2)))?;
    r.look(T0 + E, &follows(B, TERM), &mut fx);
    same("asks", asks(&fx), vec![(B, 9, 3), (C, 9, 3), (D, 9, 3)])?;
    r.repaired(&read(&answer(C, 9, 3, &batch(3, 9))), &mut fx);
    same("due once both are kept", r.due(), NEVER)
}

fn a_leaders_append_that_replaces_a_marked_entry_drops_its_mark() -> Result<(), String> {
    let (mut r, mut fx) = booted(&[mark(5, 2), mark(9, 3)], &[], None);
    r.cut(7, &mut fx);
    same("marks", marks(&r), vec![mark(5, 2)])?;
    hold(fx.write, "the bad file not written")?;
    held(&r, "a copy with a mark left")?;
    fx.clear();
    r.written(&mut fx);
    r.cut(1, &mut fx);
    same("marks", marks(&r), vec![])?;
    free(&r, "a copy whose marks were all replaced")?;
    same("due", r.due(), NEVER)?;
    same("first", r.first(0), NEVER)
}

fn an_append_past_every_mark_changes_nothing() -> Result<(), String> {
    let (mut r, mut fx) = booted(&[mark(5, 2), mark(9, 3)], &[], None);
    r.cut(10, &mut fx);
    same("marks", marks(&r), vec![mark(5, 2), mark(9, 3)])?;
    hold(!fx.write, "the bad file written for nothing")
}

fn an_installed_snapshot_drops_the_marks_it_covers() -> Result<(), String> {
    let (mut r, mut fx) = booted(&[mark(5, 2), mark(6, 2), mark(9, 3)], &[], None);
    r.installed(6, true, &mut fx);
    same("marks past a kept log", marks(&r), vec![mark(9, 3)])?;
    hold(fx.write, "the bad file not written")?;
    let (mut r, mut fx) = booted(&[mark(5, 2), mark(9, 3)], &[], None);
    r.installed(6, false, &mut fx);
    same("marks with the log dropped", marks(&r), vec![])?;
    free(&r, "a copy whose log a snapshot took")
}

fn a_peer_answers_when_its_entry_has_the_asked_term() -> Result<(), String> {
    let (mut r, mut fx) = copy();
    r.asked(&read(&ask(B, 5, 2)), Some(2), 10, &mut fx);
    same("answers", fx.answers.clone(), vec![(B, mark(5, 2))])?;
    same("answered", r.counts().answered, 1)
}

fn a_peer_whose_entry_has_another_term_does_not_answer() -> Result<(), String> {
    let (mut r, mut fx) = copy();
    r.asked(&read(&ask(B, 5, 2)), Some(1), 10, &mut fx);
    r.asked(&read(&ask(C, 5, 2)), Some(3), 10, &mut fx);
    same("answers", fx.answers.clone(), vec![])?;
    same("refused", r.counts().refused, 2)
}

fn a_peer_with_no_entry_there_does_not_answer() -> Result<(), String> {
    let (mut r, mut fx) = copy();
    r.asked(&read(&ask(B, 12, 3)), None, 10, &mut fx);
    same("answers", fx.answers.clone(), vec![])
}

/// Needs the seam on (HEAL 7.3 item 15), so it sets it.
fn a_peer_answers_on_its_entrys_term_before_its_commit_covers_it() -> Result<(), String> {
    let (mut r, mut fx) = copy_with(Opts { by_term: true, ..Opts::new(E) });
    r.asked(&read(&ask(B, 12, 3)), Some(3), 10, &mut fx);
    same("answers", fx.answers.clone(), vec![(B, mark(12, 3))])
}

fn with_the_seam_off_a_peer_answers_only_below_its_commit() -> Result<(), String> {
    let (mut r, mut fx) = copy_with(Opts::new(E));
    r.asked(&read(&ask(B, 12, 3)), Some(3), 10, &mut fx);
    same("answers past the commit", fx.answers.clone(), vec![])?;
    r.asked(&read(&ask(B, 8, 3)), Some(3), 10, &mut fx);
    r.asked(&read(&ask(C, 7, 3)), Some(2), 10, &mut fx);
    same("answers below it", fx.answers.clone(), vec![(B, mark(8, 3))])
}

/// HEAL 7.3 item 15 is the owner's and open, so the defaults keep
/// `par-repair.3`'s words: a peer whose commit does not cover the index
/// does not answer.
fn the_seam_is_off_by_default() -> Result<(), String> {
    same("the seam", Opts::new(E).by_term, false)?;
    let (mut r, mut fx) = copy_with(Opts::new(E));
    r.asked(&read(&ask(B, 12, 3)), Some(3), 10, &mut fx);
    same("answers past the commit", fx.answers.clone(), vec![])
}

fn a_marked_peer_does_not_answer_for_its_mark() -> Result<(), String> {
    let (mut r, mut fx) = booted(&[mark(5, 2)], &[], None);
    r.asked(&read(&ask(B, 5, 2)), Some(2), 10, &mut fx);
    same("answers for its mark", fx.answers.clone(), vec![])?;
    r.asked(&read(&ask(B, 6, 2)), Some(2), 10, &mut fx);
    same("answers for another index", fx.answers.clone(), vec![(B, mark(6, 2))])
}

fn a_message_of_another_verb_changes_nothing() -> Result<(), String> {
    let (mut r, mut fx) = booted(&[mark(5, 2)], &[], None);
    let before = r.clone();
    r.asked(&read(&answer(B, 5, 2, &five())), Some(2), 10, &mut fx);
    same("a REPAIRED taken as asked", r.clone(), before.clone())?;
    same("taken", r.repaired(&read(&ask(B, 5, 2)), &mut fx), Taken::Other)?;
    same("a REPAIR taken as repaired", r.clone(), before)?;
    same("effects", fx, Fx::new())
}

fn a_good_answer_is_kept_and_waits_for_its_flush() -> Result<(), String> {
    let (mut r, mut fx) = booted(&[mark(5, 2)], &[], None);
    let got = r.repaired(&read(&answer(B, 5, 2, &five())), &mut fx);
    same("taken", got, Taken::Keep(mark(5, 2)))?;
    held(&r, "a copy whose repair row is not flushed")?;
    same("marks", marks(&r), vec![mark(5, 2)])?;
    same("first", r.first(0), 5)?;
    hold(!fx.write, "the bad file written before the flush")?;
    same("due", r.due(), NEVER)?;
    same("cleared at the flush", r.flushed(mark(5, 2), &mut fx), true)?;
    free(&r, "a copy whose repair row is flushed")?;
    same("marks", marks(&r), vec![])?;
    same("first", r.first(0), NEVER)?;
    hold(fx.write, "the bad file not written at the clear")
}

fn the_mark_clears_only_at_its_own_rows_flush() -> Result<(), String> {
    let (mut r, mut fx) = booted(&[mark(5, 2), mark(9, 3)], &[], None);
    same("cleared, a flush before any answer", r.flushed(mark(5, 2), &mut fx), false)?;
    same("marks, a flush before any answer", marks(&r), vec![mark(5, 2), mark(9, 3)])?;
    r.repaired(&read(&answer(B, 5, 2, &five())), &mut fx);
    let others = [mark(5, 3), mark(9, 3), mark(6, 2)].map(|m| r.flushed(m, &mut fx));
    same("cleared, other flushes", others, [false; 3])?;
    same("marks, other flushes", marks(&r), vec![mark(5, 2), mark(9, 3)])?;
    hold(!fx.write, "the bad file written")?;
    same("cleared, its flush", r.flushed(mark(5, 2), &mut fx), true)?;
    same("marks, its flush", marks(&r), vec![mark(9, 3)])?;
    held(&r, "a copy with a mark left")
}

fn an_answer_of_another_term_is_dropped() -> Result<(), String> {
    let (mut r, mut fx) = booted(&[mark(5, 2)], &[], None);
    let got = r.repaired(&read(&answer(B, 5, 3, &batch(3, 5))), &mut fx);
    same("taken", got, Taken::Term)?;
    same("dropped for its term", r.counts().term, 1)?;
    held(&r, "a copy that took another history's batch")?;
    r.look(T0 + E, &follows(B, TERM), &mut fx);
    same("asked again", asks(&fx).len(), 3)
}

fn an_answer_whose_checksum_fails_is_dropped() -> Result<(), String> {
    hold(wire::batch::check(&garbled()).is_err(), "the garbled batch passes its checksum")?;
    let (mut r, mut fx) = booted(&[mark(5, 2)], &[], None);
    let got = r.repaired(&read(&answer(B, 5, 2, &garbled())), &mut fx);
    same("taken", got, Taken::Checksum)?;
    same("dropped for its checksum", r.counts().checksum, 1)?;
    same("due", r.due(), T0 + E)?;
    let got = r.repaired(&read(&answer(C, 5, 2, &five())), &mut fx);
    same("the good one after it", got, Taken::Keep(mark(5, 2)))
}

fn an_answer_that_comes_twice_is_kept_once() -> Result<(), String> {
    let (mut r, mut fx) = booted(&[mark(5, 2)], &[], None);
    let one = r.repaired(&read(&answer(B, 5, 2, &five())), &mut fx);
    let two = r.repaired(&read(&answer(C, 5, 2, &five())), &mut fx);
    same("taken", (one, two), (Taken::Keep(mark(5, 2)), Taken::Doubled))?;
    let c = r.counts();
    same("kept, doubled", (c.kept, c.doubled), (1, 1))
}

fn an_answer_with_no_mark_waiting_is_late() -> Result<(), String> {
    let (mut r, mut fx) = booted(&[mark(5, 2)], &[], None);
    same("never asked", r.repaired(&read(&answer(B, 6, 2, &batch(2, 6))), &mut fx), Taken::Late)?;
    r.repaired(&read(&answer(B, 5, 2, &five())), &mut fx);
    same("cleared", r.flushed(mark(5, 2), &mut fx), true)?;
    same("after the clear", r.repaired(&read(&answer(C, 5, 2, &five())), &mut fx), Taken::Late)?;
    same("late", r.counts().late, 2)?;
    same("marks", marks(&r), vec![])
}

fn a_late_answer_of_an_old_history_is_not_kept() -> Result<(), String> {
    // Asked for (5, 2); a leader's append replaces 5 by term 3, which goes
    // bad too; the old answer for (5, 2) comes then.
    let (mut r, mut fx) = booted(&[mark(5, 2)], &[], None);
    r.cut(5, &mut fx);
    r.found(T0 + 1, mark(5, 3), &follows(B, TERM), &mut fx);
    let got = r.repaired(&read(&answer(B, 5, 2, &five())), &mut fx);
    same("taken", got, Taken::Term)?;
    same("marks", marks(&r), vec![mark(5, 3)])
}

/// A repair row whose entry a leader's append replaced before its flush
/// clears nothing, and says so: Node applies a kept batch only when
/// `flushed` gives true, and this one is another history's.
fn a_flush_after_the_entry_was_replaced_changes_nothing() -> Result<(), String> {
    let (mut r, mut fx) = booted(&[mark(5, 2)], &[], None);
    r.repaired(&read(&answer(B, 5, 2, &five())), &mut fx);
    r.cut(5, &mut fx);
    same("marks", marks(&r), vec![])?;
    r.written(&mut fx);
    fx.clear();
    same("cleared, the kept batch to apply", r.flushed(mark(5, 2), &mut fx), false)?;
    same("marks", marks(&r), vec![])?;
    hold(!fx.write, "the bad file written for nothing")
}

fn an_unsure_copy_clears_once_its_commit_passes_its_cut() -> Result<(), String> {
    let (mut r, mut fx) = booted(&[], &[], unsure(9));
    r.appended(&caught(10, 10), &mut fx);
    free(&r, "a copy holding its leader's log past its cut")?;
    hold(!r.unsure(), "still unsure")?;
    hold(fx.write, "the unsure file not written")
}

/// The review's case: a heartbeat's commit, held to the copy's last index,
/// lands on an entry of the leader's term at or below the cut. The batch
/// boot cut may be a committed one of that same term, which the copy does
/// not hold.
fn an_unsure_copy_stays_unsure_while_its_commit_is_not_past_its_cut() -> Result<(), String> {
    let (mut r, mut fx) = booted(&[], &[], unsure(10));
    r.appended(&caught(10, 10), &mut fx);
    hold(r.unsure(), "cleared on a commit at its cut")?;
    r.appended(&caught(7, 10), &mut fx);
    hold(r.unsure(), "cleared on a commit below its cut")?;
    r.appended(&caught(12, 11), &mut fx);
    hold(r.unsure(), "cleared on a commit past what it flushed")?;
    held(&r, "an unsure copy")?;
    hold(!fx.write, "the unsure file written")?;
    r.appended(&caught(11, 11), &mut fx);
    hold(!r.unsure(), "still unsure past its cut")
}

fn an_unsure_copy_stays_unsure_on_an_older_terms_commit() -> Result<(), String> {
    let (mut r, mut fx) = booted(&[], &[], unsure(9));
    r.appended(&follows(B, TERM - 1), &mut fx);
    hold(r.unsure(), "cleared on an older term's commit")?;
    r.appended(&Facts { lead: 0, ..caught(10, 10) }, &mut fx);
    hold(r.unsure(), "cleared with no leader")?;
    r.appended(&Facts { lead: ME, ..caught(10, 10) }, &mut fx);
    hold(r.unsure(), "cleared by its own lead")?;
    r.appended(&caught(0, 10), &mut fx);
    hold(r.unsure(), "cleared with no commit")?;
    held(&r, "an unsure copy")?;
    hold(!fx.write, "the unsure file written")
}

/// An idle leader's log may end at or below the cut, so its commit never
/// passes it; its append then replaces the copy's log there.
fn an_unsure_copy_clears_when_a_leader_replaces_its_log_at_or_below_its_cut() -> Result<(), String> {
    let (mut r, mut fx) = booted(&[], &[], unsure(10));
    r.cut(11, &mut fx);
    hold(r.unsure(), "cleared by a replacement past its cut")?;
    hold(!fx.write, "the unsure file written")?;
    r.cut(10, &mut fx);
    free(&r, "a copy whose leader's log differs at its cut")?;
    hold(fx.write, "the unsure file not written")?;
    let (mut r, mut fx) = booted(&[mark(4, 2)], &[], unsure(10));
    r.cut(6, &mut fx);
    hold(!r.unsure(), "still unsure")?;
    same("marks", marks(&r), vec![mark(4, 2)])?;
    held(&r, "a copy with a mark left")?;
    same("due", r.due(), T0 + E)
}

fn an_unsure_copy_clears_when_a_snapshot_passes_its_cut_or_drops_its_log() -> Result<(), String> {
    let (mut r, mut fx) = booted(&[], &[], unsure(10));
    r.installed(10, true, &mut fx);
    hold(r.unsure(), "cleared by a snapshot at its cut, its log kept")?;
    hold(!fx.write, "the unsure file written")?;
    r.installed(11, true, &mut fx);
    free(&r, "a copy holding its leader's state past its cut")?;
    hold(fx.write, "the unsure file not written")?;
    let (mut r, mut fx) = booted(&[], &[], unsure(10));
    r.installed(6, false, &mut fx);
    free(&r, "a copy whose log a snapshot took at its cut")
}

fn an_unsure_copy_with_a_bad_batch_waits_for_both() -> Result<(), String> {
    let (mut r, mut fx) = booted(&[mark(5, 2)], &[], unsure(9));
    r.appended(&caught(10, 10), &mut fx);
    hold(!r.unsure(), "still unsure")?;
    held(&r, "a copy with a bad batch")?;
    r.repaired(&read(&answer(B, 5, 2, &five())), &mut fx);
    same("cleared", r.flushed(mark(5, 2), &mut fx), true)?;
    free(&r, "a copy sure and repaired")
}

fn a_leader_that_marks_a_batch_hands_over_to_the_highest_match() -> Result<(), String> {
    let (mut r, mut fx) = booted(&[], &[], None);
    r.found(T0, mark(7, 3), &leads(&[8, 10]), &mut fx);
    same("transfer", fx.transfer, Some(C))?;
    let (mut r, mut fx) = booted(&[], &[], None);
    r.found(T0, mark(7, 3), &leads(&[10, 8]), &mut fx);
    same("transfer", fx.transfer, Some(B))?;
    same("transfers", r.counts().transfers, 1)
}

fn a_leader_still_leading_hands_over_again_to_another() -> Result<(), String> {
    let (mut r, mut fx) = booted(&[], &[], None);
    r.found(T0, mark(7, 3), &leads(&[8, 10]), &mut fx);
    same("transfer at once", fx.transfer, Some(C))?;
    fx.clear();
    r.look(T0 + E - 1, &leads(&[8, 10]), &mut fx);
    same("transfer before election.ms", fx.transfer, None)?;
    r.look(T0 + E, &leads(&[8, 10]), &mut fx);
    same("transfer at election.ms", fx.transfer, Some(B))?;
    fx.clear();
    r.look(T0 + 2 * E, &leads(&[8, 10]), &mut fx);
    same("transfer after", fx.transfer, Some(C))
}

/// Three other voters: passing over the one tried last must not shift the
/// matches read for the voters after it.
fn a_leader_passing_over_the_voter_it_tried_reads_each_voters_own_match() -> Result<(), String> {
    const X: u64 = 55;
    let mut r = Repair::new(ME, opts());
    r.copies(&[ME, B, C, X], &[D]);
    let mut fx = Fx::new();
    let matches = [10, 5, 8];
    r.found(T0, mark(7, 3), &leads(&matches), &mut fx);
    same("transfer at once, the highest match", fx.transfer, Some(B))?;
    fx.clear();
    r.look(T0 + E, &leads(&matches), &mut fx);
    same("transfer again, past B, the higher of C's 5 and X's 8", fx.transfer, Some(X))
}

fn a_leader_that_stepped_down_hands_over_no_more() -> Result<(), String> {
    let (mut r, mut fx) = booted(&[], &[], None);
    r.found(T0, mark(7, 3), &leads(&[8, 10]), &mut fx);
    fx.clear();
    r.look(T0 + E, &follows(C, TERM), &mut fx);
    same("transfer", fx.transfer, None)?;
    same("asks", asks(&fx).len(), 3)?;
    same("due", r.due(), T0 + 2 * E)
}

fn a_follower_with_a_mark_hands_nothing_over() -> Result<(), String> {
    let (mut r, mut fx) = booted(&[], &[], None);
    r.found(T0, mark(7, 3), &follows(B, TERM), &mut fx);
    same("transfer", fx.transfer, None)?;
    r.look(T0 + E, &follows(B, TERM), &mut fx);
    same("transfer", fx.transfer, None)
}

fn a_lone_voter_hands_over_to_none_but_asks_its_learner() -> Result<(), String> {
    let mut r = Repair::new(ME, opts());
    r.copies(&[ME], &[D]);
    let mut fx = Fx::new();
    r.found(T0, mark(7, 3), &leads(&[]), &mut fx);
    same("transfer", fx.transfer, None)?;
    same("asks", asks(&fx), vec![(D, 7, 3)])
}

fn one_write_of_the_marks_files_at_a_time() -> Result<(), String> {
    let (mut r, mut fx) = copy();
    r.boot(T0, &[mark(5, 2)], &[], None, &mut fx);
    hold(fx.write, "boot's write")?;
    fx.clear();
    r.found(T0, mark(7, 3), &follows(B, TERM), &mut fx);
    r.cut(6, &mut fx);
    hold(!fx.write, "a second write while the first is in flight")?;
    r.written(&mut fx);
    hold(fx.write, "the changes since, not written once the first is flushed")?;
    fx.clear();
    r.written(&mut fx);
    hold(!fx.write, "a write with nothing changed")
}

fn a_copy_with_no_mark_takes_no_look() -> Result<(), String> {
    let (mut r, mut fx) = booted(&[], &[], None);
    let before = r.clone();
    r.look(T0 + 10 * E, &leads(&[8, 10]), &mut fx);
    r.appended(&follows(B, TERM), &mut fx);
    r.cut(1, &mut fx);
    r.installed(9, false, &mut fx);
    same("the copy", r, before)?;
    same("effects", fx, Fx::new())
}

fn a_leader_whose_last_mark_clears_needs_no_look() -> Result<(), String> {
    let (mut r, mut fx) = booted(&[], &[], None);
    r.found(T0, mark(5, 2), &leads(&[8, 10]), &mut fx);
    same("transfer", fx.transfer, Some(C))?;
    r.repaired(&read(&answer(B, 5, 2, &five())), &mut fx);
    same("due, the hand-over again", r.due(), T0 + E)?;
    same("cleared", r.flushed(mark(5, 2), &mut fx), true)?;
    free(&r, "a leader repaired")?;
    same("due", r.due(), NEVER)
}

fn each_reason_is_counted() -> Result<(), String> {
    let (mut r, mut fx) = booted(&[], &[], None);
    r.found(T0, mark(5, 2), &leads(&[8, 10]), &mut fx);
    r.asked(&read(&ask(B, 6, 2)), Some(2), 10, &mut fx);
    r.asked(&read(&ask(B, 7, 2)), None, 10, &mut fx);
    r.repaired(&read(&answer(B, 6, 2, &batch(2, 6))), &mut fx);
    r.repaired(&read(&answer(B, 5, 3, &batch(3, 5))), &mut fx);
    r.repaired(&read(&answer(B, 5, 2, &garbled())), &mut fx);
    r.repaired(&read(&answer(B, 5, 2, &five())), &mut fx);
    r.repaired(&read(&answer(C, 5, 2, &five())), &mut fx);
    let want =
        Counts { asks: 3, answered: 1, refused: 1, kept: 1, late: 1, doubled: 1, term: 1, checksum: 1, transfers: 1 };
    same("counts", r.counts(), want)
}

/// The seeds the drawn rows run, and the inputs of each.
const SEEDS: u64 = 400;
const STEPS: u64 = 300;

/// Runs every seed, and gives the sums of what they reached; `Err` at the
/// first run that broke `prop`.
fn drawn(prop: world::Prop) -> Result<world::Reach, String> {
    let mut reach = world::Reach::default();
    for seed in 1..=SEEDS {
        let w = world::run(seed, STEPS);
        if let Some((p, why)) = &w.broke {
            if *p == prop {
                return Err(why.clone());
            }
        }
        reach.add(&w.reach);
    }
    Ok(reach)
}

fn no_drawn_run_loses_a_committed_batch() -> Result<(), String> {
    let reach = drawn(world::Prop::Lost)?;
    hold(reach.unsure > 0, "no run cut a bad end")?;
    hold(reach.commits > 0, "no run committed")?;
    hold(reach.leaders > 1, "no run changed its leader")
}

fn no_drawn_run_mixes_two_histories() -> Result<(), String> {
    let reach = drawn(world::Prop::Mixed)?;
    hold(reach.repaired > 0, "no run kept a repair")?;
    hold(reach.checksum > 0, "no run dropped a garbled answer")
}

fn no_drawn_run_lets_a_marked_copy_vote_or_stand() -> Result<(), String> {
    let reach = drawn(world::Prop::Voted)?;
    hold(reach.refused_votes > 0, "no run asked a marked copy for its vote")?;
    hold(reach.transfers > 0, "no run handed a marked leader's group over")
}

fn no_drawn_run_clears_a_mark_before_its_batch_is_flushed() -> Result<(), String> {
    let reach = drawn(world::Prop::Cleared)?;
    hold(reach.cleared > 0, "no run cleared a mark")?;
    hold(reach.doubled > 0 && reach.late > 0, "no run took a doubled and a late answer")?;
    hold(reach.lost_keeps > 0, "no run lost a repair row in a crash")
}

fn every_drawn_run_ends_repaired_but_at_the_edge() -> Result<(), String> {
    let reach = drawn(world::Prop::Stuck)?;
    hold(reach.calm > 0, "no run ended repaired")
}

/// The review's case, run on the world's plain Raft stand-in: a heartbeat
/// whose commit is held to the unsure copy's last index, below the row boot
/// cut, leaves it unsure, so it does not stand without the committed batch
/// once its leader goes down, and the calm part ends repaired.
fn an_unsure_copy_does_not_stand_after_a_heartbeat_below_its_cut() -> Result<(), String> {
    let w = world::unsure_after_a_heartbeat_below_its_cut();
    if let Some((p, why)) = &w.broke {
        return Err(format!("{p:?}: {why}"));
    }
    hold(w.reach.calm == 1, "the calm part did not end repaired")
}

/// The world's scripted answer of another term: dropped, and the learner
/// repaired from the new leader's batch. Needs the seam on (HEAL 7.3 item
/// 15), which the world sets: with it off no peer answers for an entry a
/// later leader can replace.
fn an_old_leaders_late_answer_after_a_replacement_is_dropped() -> Result<(), String> {
    let w = world::a_late_answer_after_a_replacement();
    if let Some((p, why)) = &w.broke {
        return Err(format!("{p:?}: {why}"));
    }
    same("answers dropped for their term", w.reach.term, 1)?;
    hold(w.reach.calm == 1, "the calm part did not end repaired")
}

/// The world's scripted keep whose entry a leader's append replaced before
/// its repair row's flush: the batch is not applied, and the calm part ends
/// repaired. Needs the seam on, which the world sets.
fn a_kept_batch_whose_entry_was_replaced_before_its_flush_is_not_applied() -> Result<(), String> {
    let w = world::a_keep_replaced_before_its_flush();
    if let Some((p, why)) = &w.broke {
        return Err(format!("{p:?}: {why}"));
    }
    hold(w.reach.calm == 1, "the calm part did not end repaired")
}

/// HEAL 7.2 item 14: a term row lost at the journal's end can leave the
/// copy's Raft term below its log's last term, which Raft never does; an
/// unsure copy takes no leader's append, heartbeat or snapshot of a term
/// below its log's last after the cut, as Raft would not have with the row
/// kept. Once sure, its Raft's own term check is enough.
fn an_unsure_copy_takes_nothing_from_a_term_below_its_logs_last() -> Result<(), String> {
    let (mut r, mut fx) = booted(&[], &[], Some(Unsure { end: 9, term: 5 }));
    hold(!r.takes(4), "took a stale leader's term 4 below its log's last, 5")?;
    hold(r.takes(5) && r.takes(6), "refused its log's last term or a higher one")?;
    r.cut(8, &mut fx);
    hold(!r.unsure() && r.takes(1), "a copy made sure by a leader's append refuses a term")?;
    let (r, _) = copy();
    hold(r.takes(0), "a copy never unsure refuses a term")
}

/// HEAL 7.2 item 14, open, the owner's: the world's scripted case. With
/// the copy's vote row kept, the stale leader steps down and the run ends
/// repaired; with it lost at the journal's end, a stale leader of the
/// copy's old term commits through it, and the new leader's append then
/// loses that batch. No guard of the copy's own stops it: the lost term is
/// in no row boot reads. This row turns red once a fix lands, and is then
/// to be turned round.
fn a_vote_row_lost_at_the_journals_end_is_open() -> Result<(), String> {
    let kept = world::a_vote_row_lost_at_the_journals_end(false);
    if let Some((p, why)) = &kept.broke {
        return Err(format!("with the row kept: {p:?}: {why}"));
    }
    hold(kept.reach.calm == 1, "with the row kept, the calm part did not end repaired")?;
    let lost = world::a_vote_row_lost_at_the_journals_end(true);
    match &lost.broke {
        Some((world::Prop::Lost, _)) => Ok(()),
        other => Err(format!("with the row lost: a committed batch kept, or another break: {other:?}")),
    }
}
