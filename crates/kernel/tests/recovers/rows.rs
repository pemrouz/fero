//! The rows of the recover command, each named for what it holds. The ids
//! that turn a row red when switched off, and the rows that caught each
//! model finding and each planted mistake, are named in `tests/recover.rs`.

use kernel::recover::{check, home_incarnation, Check, Counts, Fence, Frame, Lost, Push, Recover, Taken};

use super::world;
use super::*;

/// Every row, by name.
pub const ROWS: Table = &[
    ("the_longest_log_can_be_the_staler_one_on_four_voters", the_longest_log_can_be_the_staler_one_on_four_voters),
    (
        "rafts_order_loses_a_known_committed_write_on_five_voters",
        rafts_order_loses_a_known_committed_write_on_five_voters,
    ),
    (
        "five_voters_with_three_dead_list_the_other_write_and_the_past",
        five_voters_with_three_dead_list_the_other_write_and_the_past,
    ),
    ("with_no_commit_known_every_log_is_in_the_order", with_no_commit_known_every_log_is_in_the_order),
    ("ties_go_to_the_lower_peer_id", ties_go_to_the_lower_peer_id),
    ("each_lost_entry_is_named_once_by_term_then_index", each_lost_entry_is_named_once_by_term_then_index),
    ("each_kept_copy_agrees_up_to_where_its_terms_part", each_kept_copy_agrees_up_to_where_its_terms_part),
    (
        "below_the_picked_snapshot_a_copy_agrees_up_to_its_commit",
        below_the_picked_snapshot_a_copy_agrees_up_to_its_commit,
    ),
    (
        "where_terms_differ_at_the_picked_snapshot_a_copy_agrees_up_to_its_commit",
        where_terms_differ_at_the_picked_snapshot_a_copy_agrees_up_to_its_commit,
    ),
    ("a_copys_first_span_starts_past_its_agreement", a_copys_first_span_starts_past_its_agreement),
    ("an_empty_log_is_an_answer", an_empty_log_is_an_answer),
    ("the_config_is_the_answering_voters_rising", the_config_is_the_answering_voters_rising),
    ("the_restart_raises_the_incarnation_by_one", the_restart_raises_the_incarnation_by_one),
    ("the_first_term_is_the_highest_an_answering_copy_holds", the_first_term_is_the_highest_an_answering_copy_holds),
    ("a_dropped_voter_that_still_answers_refuses", a_dropped_voter_that_still_answers_refuses),
    ("the_refusal_names_the_first_in_the_configs_order", the_refusal_names_the_first_in_the_configs_order),
    ("a_voter_unheard_for_election_ms_is_dropped", a_voter_unheard_for_election_ms_is_dropped),
    ("a_voter_with_no_ping_time_given_still_answers", a_voter_with_no_ping_time_given_still_answers),
    ("the_refusal_comes_with_list_too", the_refusal_comes_with_list_too),
    ("with_list_it_lists_and_restarts_nothing", with_list_it_lists_and_restarts_nothing),
    ("no_answer_gives_none", no_answer_gives_none),
    ("the_outcome_waits_for_every_voter_or_election_ms", the_outcome_waits_for_every_voter_or_election_ms),
    ("a_learners_answer_keeps_the_writes_it_holds_committed", a_learners_answer_keeps_the_writes_it_holds_committed),
    ("the_outcome_waits_for_each_learner_too", the_outcome_waits_for_each_learner_too),
    ("an_unanswered_learner_refuses_nothing", an_unanswered_learner_refuses_nothing),
    ("the_outcome_is_given_once", the_outcome_is_given_once),
    ("answers_that_do_not_count_are_dropped_and_counted", answers_that_do_not_count_are_dropped_and_counted),
    ("a_frame_of_its_own_incarnation_is_kept", a_frame_of_its_own_incarnation_is_kept),
    ("a_frame_of_a_lower_incarnation_is_dropped", a_frame_of_a_lower_incarnation_is_dropped),
    ("a_frame_of_a_higher_incarnation_restarts_the_copy", a_frame_of_a_higher_incarnation_restarts_the_copy),
    (
        "a_higher_incarnation_in_the_home_table_restarts_the_copy",
        a_higher_incarnation_in_the_home_table_restarts_the_copy,
    ),
    ("a_kept_copy_drops_old_frames_from_its_restart", a_kept_copy_drops_old_frames_from_its_restart),
    (
        "an_append_to_an_answered_copy_before_the_outcome_changes_nothing",
        an_append_to_an_answered_copy_before_the_outcome_changes_nothing,
    ),
    ("the_outcome_ends_the_hold", the_outcome_ends_the_hold),
    ("a_first_contact_and_an_equal_check_pass", a_first_contact_and_an_equal_check_pass),
    (
        "a_wrong_cluster_answer_names_the_servers_home_incarnation",
        a_wrong_cluster_answer_names_the_servers_home_incarnation,
    ),
    (
        "a_check_from_a_newer_incarnation_restarts_the_home_copy",
        a_check_from_a_newer_incarnation_restarts_the_home_copy,
    ),
    (
        "a_link_is_checked_again_once_the_home_incarnation_rises",
        a_link_is_checked_again_once_the_home_incarnation_rises,
    ),
    ("a_new_link_is_sent_the_check_at_once", a_new_link_is_sent_the_check_at_once),
    (
        "a_server_with_no_home_copy_names_its_tables_incarnation",
        a_server_with_no_home_copy_names_its_tables_incarnation,
    ),
    ("a_link_down_is_named_no_more", a_link_down_is_named_no_more),
    ("the_draws_reach_rafts_figure_8", world::the_draws_reach_rafts_figure_8),
    (
        "no_drawn_recovery_loses_an_entry_an_answering_copy_knows_is_committed",
        world::no_drawn_recovery_loses_an_entry_an_answering_copy_knows_is_committed,
    ),
    (
        "drawn_recoveries_pick_rafts_order_where_the_answers_meet_every_majority",
        world::drawn_recoveries_pick_rafts_order_where_the_answers_meet_every_majority,
    ),
    (
        "each_drawn_listing_names_exactly_the_writes_the_pick_lacks",
        world::each_drawn_listing_names_exactly_the_writes_the_pick_lacks,
    ),
    (
        "each_drawn_acknowledged_write_is_kept_listed_or_past_the_known_commit",
        world::each_drawn_acknowledged_write_is_kept_listed_or_past_the_known_commit,
    ),
    (
        "each_drawn_restart_holds_its_config_agreements_and_term",
        world::each_drawn_restart_holds_its_config_agreements_and_term,
    ),
];

fn lost(from: u64, to: u64, term: u64, holder: u64) -> Lost {
    Lost { from, to, term, holder }
}

/// The recovery model's first terms finding (models/heal-recover-terms):
/// one past of four voters. A leader of term 1 wrote three entries to its
/// own log alone; a leader of term 2, elected by the other three, committed
/// one entry. Two copies answer: the longest log is the term-1 one, never
/// committed, and taking it would lose the acknowledged write.
fn the_longest_log_can_be_the_staler_one_on_four_voters() -> Result<(), String> {
    let a = copy(P1, 1, 0, &[1, 1, 1]);
    let b = copy(P2, 2, 1, &[2]);
    let fx = restart(&[P1, P2, P3, P4], &[&a, &b])?;
    same("the pick", fx.pick, P2)?;
    same("the lost writes", fx.lost, vec![lost(1, 3, 1, P1)])?;
    same("the highest known commit", fx.past, 1)?;
    same("each agreement", fx.agree, vec![0, 1])
}

/// The second finding: Raft's own Figure 8 on five voters. Copy 5, elected
/// at term 3 while index 2 of term 2 was on two copies, wrote two entries
/// alone; the leader of term 4 then put index 2 on a majority with an
/// entry of its own term and told copy 3 the commit at index 2. Copies 3
/// and 5 answer: Raft's order takes copy 5's higher last term and loses a
/// write copy 3 knows is committed; the known order does not.
fn rafts_order_loses_a_known_committed_write_on_five_voters() -> Result<(), String> {
    let s3 = copy(P3, 4, 2, &[1, 2]);
    let s5 = copy(P5, 3, 1, &[1, 3, 3]);
    let fx = restart(&[P1, P2, P3, P4, P5], &[&s3, &s5])?;
    same("the pick", fx.pick, P3)?;
    same("the lost writes", fx.lost, vec![lost(2, 3, 3, P5)])?;
    same("the highest known commit", fx.past, 2)?;
    same("each agreement", fx.agree, vec![2, 1])?;
    same("the first term", fx.term, 4)
}

/// The third finding: five voters with three dead, where two pasts leave
/// the answering copies the same with a different write acknowledged in
/// each, so no order keeps every write. The pick keeps one; the listing
/// names the other, and the mark past the highest known commit says the
/// rest.
fn five_voters_with_three_dead_list_the_other_write_and_the_past() -> Result<(), String> {
    let a = copy(P1, 2, 1, &[1, 2]);
    let b = copy(P2, 3, 1, &[1, 3]);
    let fx = restart(&[P1, P2, P3, P4, P5], &[&a, &b])?;
    same("the pick", fx.pick, P2)?;
    same("the lost writes", fx.lost, vec![lost(2, 2, 2, P1)])?;
    same("the highest known commit", fx.past, 1)
}

/// With no commit known every log holds the known prefix, so the order is
/// Raft's: the last entry's term, then the length.
fn with_no_commit_known_every_log_is_in_the_order() -> Result<(), String> {
    let a = copy(P1, 1, 0, &[1, 1, 1]);
    let b = copy(P2, 2, 0, &[2]);
    let fx = restart(&[P1, P2, P3], &[&a, &b])?;
    same("the pick", fx.pick, P2)?;
    same("the highest known commit", fx.past, 0)?;
    same("the lost writes", fx.lost, vec![lost(1, 3, 1, P1)])
}

/// Two logs alike: the lower peer id, whichever answered first.
fn ties_go_to_the_lower_peer_id() -> Result<(), String> {
    let a = copy(P1, 2, 1, &[1, 2]);
    let b = copy(P2, 2, 1, &[1, 2]);
    let fx = restart(&[P2, P1, P3], &[&b, &a])?;
    same("the pick", fx.pick, P1)?;
    same("the lost writes", fx.lost, vec![])
}

/// Two copies hold the same term-3 entries past where they part from the
/// pick: each is named once, in one span where one copy holds them all,
/// and the spans come by term, then index.
fn each_lost_entry_is_named_once_by_term_then_index() -> Result<(), String> {
    let p = copy(P1, 5, 2, &[1, 1, 5]);
    let x = copy(P2, 3, 2, &[1, 1, 3, 3, 3]);
    let y = copy(P3, 4, 2, &[1, 1, 3, 3, 4, 4]);
    let z = copy(P4, 2, 1, &[1, 2, 2, 2]);
    let fx = restart(&[P1, P2, P3, P4, P5], &[&p, &x, &y, &z])?;
    same("the pick", fx.pick, P1)?;
    same("the lost writes", fx.lost, vec![lost(2, 4, 2, P4), lost(3, 5, 3, P2), lost(5, 6, 4, P3)])?;
    same("each agreement", fx.agree, vec![3, 2, 2, 1])
}

/// Each kept copy's last index that agrees with the pick: the pick's own
/// last, a copy that is a prefix of it, one that parts after a shared run,
/// and one that holds more of the pick's term than its commit.
fn each_kept_copy_agrees_up_to_where_its_terms_part() -> Result<(), String> {
    let p = copy(P1, 4, 3, &[1, 1, 2, 2, 4, 4]);
    let prefix = copy(P2, 4, 2, &[1, 1, 2]);
    let parts = copy(P3, 3, 3, &[1, 1, 2, 3, 3]);
    let more = copy(P4, 4, 1, &[1, 1, 2, 2, 4]);
    let fx = restart(&[P1, P2, P3, P4], &[&p, &prefix, &parts, &more])?;
    same("the pick", fx.pick, P1)?;
    same("each agreement", fx.agree, vec![6, 3, 3, 5])?;
    same("the lost writes", fx.lost, vec![lost(4, 5, 3, P3)])?;
    same("the picked log's first and last index", (fx.first, fx.last), (1, 6))
}

/// The picked copy holds index 5 on as a snapshot, so below it a copy can
/// be compared only up to its own commit: its entries 3 and 4 are listed,
/// though the pick may hold them, and none is lost unlisted.
fn below_the_picked_snapshot_a_copy_agrees_up_to_its_commit() -> Result<(), String> {
    let p = snapped(P2, 3, 6, 5, &[2, 2, 3]);
    let x = copy(P1, 2, 2, &[1, 1, 2, 2]);
    let fx = restart(&[P1, P2, P3], &[&p, &x])?;
    same("the pick", fx.pick, P2)?;
    same("each agreement", fx.agree, vec![2, 7])?;
    same("the lost writes", fx.lost, vec![lost(3, 4, 2, P1)])?;
    same("the picked log's first and last index", (fx.first, fx.last), (5, 7))
}

/// Where the copy's entry at the picked snapshot's index has another
/// term, the copy agrees up to its commit, which the pick holds, not up to
/// the index below the snapshot: entries 3 to 5 are the pick's loss.
fn where_terms_differ_at_the_picked_snapshot_a_copy_agrees_up_to_its_commit() -> Result<(), String> {
    let p = snapped(P2, 3, 6, 5, &[2, 2, 3]);
    let x = copy(P1, 1, 2, &[1, 1, 1, 1, 1]);
    let fx = restart(&[P1, P2, P3], &[&p, &x])?;
    same("the pick", fx.pick, P2)?;
    same("each agreement", fx.agree, vec![2, 7])?;
    same("the lost writes", fx.lost, vec![lost(3, 5, 1, P1)])
}

/// A copy's first span past its agreement starts there, not at its run's
/// first index: entries 1 and 2 the pick holds are not named lost.
fn a_copys_first_span_starts_past_its_agreement() -> Result<(), String> {
    let p = copy(P1, 2, 2, &[1, 1, 2]);
    let x = copy(P2, 1, 2, &[1, 1, 1, 1]);
    let fx = restart(&[P1, P2, P3], &[&p, &x])?;
    same("the pick", fx.pick, P1)?;
    same("each agreement", fx.agree, vec![3, 2])?;
    same("the lost writes", fx.lost, vec![lost(3, 4, 1, P2)])
}

/// A voter that lost its log answers with none; it is kept, agreeing at 0.
fn an_empty_log_is_an_answer() -> Result<(), String> {
    let p = copy(P2, 2, 1, &[1, 2]);
    let wiped = copy(P1, 0, 0, &[]);
    let fx = restart(&[P1, P2, P3], &[&wiped, &p])?;
    same("the pick", fx.pick, P2)?;
    same("the config", fx.config, vec![P1, P2])?;
    same("each agreement", fx.agree, vec![0, 2])?;
    same("the lost writes", fx.lost, vec![])
}

/// The config is the voters that answered, rising, whatever the old
/// config's order; each agreement follows it.
fn the_config_is_the_answering_voters_rising() -> Result<(), String> {
    let a = copy(P3, 2, 1, &[1, 2, 2]);
    let b = copy(P1, 2, 1, &[1, 2]);
    let fx = restart(&[P3, P2, P1], &[&a, &b])?;
    same("the config", fx.config, vec![P1, P3])?;
    same("each agreement", fx.agree, vec![2, 3])?;
    same("the pick", fx.pick, P3)
}

/// `meta-directory.2`: the restart raises the group's incarnation by one.
fn the_restart_raises_the_incarnation_by_one() -> Result<(), String> {
    let a = copy(P1, 2, 1, &[1, 2]);
    let fx = restart(&[P1, P2, P3], &[&a])?;
    same("the incarnation", fx.incarnation, INC + 1)
}

/// The new group's first term is the highest any answering copy holds,
/// here above the picked copy's own.
fn the_first_term_is_the_highest_an_answering_copy_holds() -> Result<(), String> {
    let behind = copy(P1, 5, 0, &[1]);
    let p = copy(P2, 3, 2, &[1, 1, 3]);
    let fx = restart(&[P1, P2, P3], &[&behind, &p])?;
    same("the pick", fx.pick, P2)?;
    same("the first term", fx.term, 5)
}

/// `recover.2`: a voter that has not answered but was heard 100 ms ago
/// still answers, so the command refuses, naming it, and lists nothing.
fn a_dropped_voter_that_still_answers_refuses() -> Result<(), String> {
    let a = copy(P1, 2, 1, &[1, 2]);
    let heard = [T0 + E, T0 + E - 100, NEVER];
    let (out, fx) = recover(&[P1, P2, P3], &[&a], &heard, false);
    same("the outcome", out, Outcome::Refused { voter: P2 })?;
    same("the listing", (fx.pick, fx.lost.len(), fx.config.len()), (0, 0, 0))
}

fn the_refusal_names_the_first_in_the_configs_order() -> Result<(), String> {
    let a = copy(P1, 2, 1, &[1, 2]);
    let heard = [T0 + E - 1, NEVER, T0 + E - 1];
    let (out, _) = recover(&[P3, P1, P2], &[&a], &heard, false);
    same("the outcome", out, Outcome::Refused { voter: P3 })
}

/// A voter last heard `election.ms` ago no longer answers: it is dropped.
fn a_voter_unheard_for_election_ms_is_dropped() -> Result<(), String> {
    let a = copy(P1, 2, 1, &[1, 2]);
    let heard = [T0 + E, T0, NEVER];
    let (out, fx) = recover(&[P1, P2, P3], &[&a], &heard, false);
    same("the outcome", out, Outcome::Restart)?;
    same("the config", fx.config, vec![P1])
}

/// A voter whose ping time is missing from those given counts as heard
/// now (HEAL 2.15, "The refusal"), the stricter side: P3 is not dropped
/// but refuses. Node gives `now` for its own copy.
fn a_voter_with_no_ping_time_given_still_answers() -> Result<(), String> {
    let a = copy(P1, 2, 1, &[1, 2]);
    let heard = [T0, NEVER];
    let (out, _) = recover(&[P1, P2, P3], &[&a], &heard, false);
    same("the outcome", out, Outcome::Refused { voter: P3 })
}

fn the_refusal_comes_with_list_too() -> Result<(), String> {
    let a = copy(P1, 2, 1, &[1, 2]);
    let heard = [NEVER, T0 + E - 10, NEVER];
    let (out, _) = recover(&[P1, P2, P3], &[&a], &heard, true);
    same("the outcome", out, Outcome::Refused { voter: P2 })
}

/// `{ list }` lists and changes nothing: no config, no incarnation.
fn with_list_it_lists_and_restarts_nothing() -> Result<(), String> {
    let s3 = copy(P3, 4, 2, &[1, 2]);
    let s5 = copy(P5, 3, 1, &[1, 3, 3]);
    let (out, fx) = recover(&[P1, P2, P3, P4, P5], &[&s3, &s5], &[], true);
    same("the outcome", out, Outcome::Listed)?;
    same("the listing", (fx.pick, fx.lost.clone(), fx.past), (P3, vec![lost(2, 3, 3, P5)], 2))?;
    same("the restart", (fx.config.len(), fx.agree.len(), fx.incarnation), (0, 0, 0))
}

fn no_answer_gives_none() -> Result<(), String> {
    let (out, fx) = recover(&[P1, P2, P3], &[], &[], false);
    same("the outcome", out, Outcome::Empty)?;
    same("the parts", (fx.pick, fx.lost.len(), fx.config.len()), (0, 0, 0))
}

/// The outcome waits until every voter has answered or `election.ms` has
/// passed since the asks, and comes at once when the last voter answers.
fn the_outcome_waits_for_every_voter_or_election_ms() -> Result<(), String> {
    let a = copy(P1, 2, 1, &[1, 2]);
    let b = copy(P2, 2, 1, &[1, 2]);
    let mut r = Recover::new(GROUP, INC, &[P1, P2], &[], E, false, T0);
    same("the copies asked", r.asked(), &[P1, P2][..])?;
    same("when it is due", r.due(), T0 + E)?;
    let mut fx = Fx::new();
    a.answer(&mut r);
    same("before election.ms", r.look(T0 + E - 1, &[NEVER, NEVER], &mut fx), Outcome::Wait)?;
    same("at election.ms", r.look(T0 + E, &[NEVER, NEVER], &mut fx), Outcome::Restart)?;
    let mut r = Recover::new(GROUP, INC, &[P1, P2], &[], E, false, T0);
    a.answer(&mut r);
    b.answer(&mut r);
    same("once every voter answered", r.look(T0 + 1, &[T0, T0], &mut fx), Outcome::Restart)?;
    same("the config", fx.config.clone(), vec![P1, P2])
}

/// Voters P1 to P3 and learner P4 (HEAL 2.15, "The command"): P1 and P2
/// acknowledged two writes P4 holds at its commit 3, then were lost for
/// good; of the voters only P3 answers, with entry 1 alone. P4's log is
/// picked, so both writes are kept, and P4 stays a learner.
fn a_learners_answer_keeps_the_writes_it_holds_committed() -> Result<(), String> {
    let p3 = copy(P3, 1, 1, &[1]);
    let p4 = copy(P4, 2, 3, &[1, 2, 2]);
    let fx = restart_of(&[P1, P2, P3], &[P4], &[&p3, &p4])?;
    same("the pick", fx.pick, P4)?;
    same("the highest known commit", fx.past, 3)?;
    same("the config", fx.config.clone(), vec![P3])?;
    same("the learners", fx.learners.clone(), vec![P4])?;
    same("each agreement, the config's then the learners'", fx.agree.clone(), vec![1, 3])?;
    same("the lost writes", fx.lost.clone(), vec![])?;
    same("the first term", fx.term, 2)
}

/// The outcome waits for each learner asked as for each voter, and comes
/// at once when the last copy answers.
fn the_outcome_waits_for_each_learner_too() -> Result<(), String> {
    let mut r = Recover::new(GROUP, INC, &[P1, P2], &[P3], E, false, T0);
    copy(P1, 2, 1, &[1, 2]).answer(&mut r);
    copy(P2, 2, 1, &[1, 2]).answer(&mut r);
    let mut fx = Fx::new();
    same("with the learner unanswered", r.look(T0 + 1, &[T0, T0], &mut fx), Outcome::Wait)?;
    same("its answer", copy(P3, 2, 2, &[1, 2]).answer(&mut r), Taken::Kept)?;
    same("once it answers", r.look(T0 + 1, &[T0, T0], &mut fx), Outcome::Restart)?;
    same("the learners", fx.learners.clone(), vec![P3])
}

/// Only voters refuse (`recover.2`): a learner that never answers is not
/// kept, whatever its ping time, and the voters' ping times are all the
/// look takes.
fn an_unanswered_learner_refuses_nothing() -> Result<(), String> {
    let p1 = copy(P1, 2, 1, &[1, 2]);
    let p2 = copy(P2, 2, 1, &[1, 2]);
    let (out, fx) = recover_of(&[P1, P2], &[P3], &[&p1, &p2], &[T0, T0], false);
    same("the outcome", out, Outcome::Restart)?;
    same("the config and learners", (fx.config, fx.learners), (vec![P1, P2], vec![]))
}

/// Given once: a later look is `Said`, a later answer `Late`, and no look
/// is due.
fn the_outcome_is_given_once() -> Result<(), String> {
    let a = copy(P1, 2, 1, &[1, 2]);
    let b = copy(P2, 2, 1, &[1, 2]);
    let mut r = Recover::new(GROUP, INC, &[P1, P2], &[], E, false, T0);
    a.answer(&mut r);
    let mut fx = Fx::new();
    same("the first look", r.look(T0 + E, &[NEVER, NEVER], &mut fx), Outcome::Restart)?;
    same("a second look", r.look(T0 + 2 * E, &[NEVER, NEVER], &mut fx), Outcome::Said)?;
    same("a late answer", b.answer(&mut r), Taken::Late)?;
    same("when it is due", r.due(), NEVER)?;
    same("the counts", r.counts(), Counts { late: 1, ..Counts::default() })
}

/// An answer from no voter, a second one, and ones that do not hold
/// together are dropped and counted; the rest are kept.
fn answers_that_do_not_count_are_dropped_and_counted() -> Result<(), String> {
    let mut r = Recover::new(GROUP, INC, &[P1, P2, P3], &[], E, false, T0);
    let good = copy(P1, 2, 1, &[1, 2]);
    same("a voter's", good.answer(&mut r), Taken::Kept)?;
    same("a stranger's", copy(P4, 2, 1, &[1, 2]).answer(&mut r), Taken::Stranger)?;
    same("a second", good.answer(&mut r), Taken::Twice)?;
    let falling = [Run { first: 1, term: 2 }, Run { first: 2, term: 1 }];
    let doubled = [Run { first: 1, term: 1 }, Run { first: 1, term: 2 }];
    let high = [Run { first: 3, term: 1 }];
    let bad: [Log<'_>; 6] = [
        Log { term: 2, commit: 1, last: 2, runs: &falling },
        Log { term: 2, commit: 1, last: 2, runs: &doubled },
        Log { term: 2, commit: 3, last: 2, runs: &[Run { first: 1, term: 2 }] },
        Log { term: 1, commit: 1, last: 2, runs: &[Run { first: 1, term: 2 }] },
        Log { term: 1, commit: 1, last: 4, runs: &high },
        Log { term: 1, commit: 0, last: 1, runs: &[] },
    ];
    for (k, log) in bad.iter().enumerate() {
        same(&format!("broken answer {k}"), r.answered(P2, log), Taken::Bad)?;
    }
    same("the counts", r.counts(), Counts { strangers: 1, twice: 1, bad: 6, late: 0 })?;
    let mut fx = Fx::new();
    same("the outcome", r.look(T0 + E, &[NEVER; 3], &mut fx), Outcome::Restart)?;
    same("the config", fx.config, vec![P1])
}

/// A frame of the copy's own incarnation is stepped.
fn a_frame_of_its_own_incarnation_is_kept() -> Result<(), String> {
    let mut f = Fence::new(3);
    same("its own", f.frame(3), Frame::Keep)?;
    same("dropped", f.dropped(), 0)
}

/// `meta-directory.2`'s fence: a frame of an incarnation below the copy's
/// is dropped and counted.
fn a_frame_of_a_lower_incarnation_is_dropped() -> Result<(), String> {
    let mut f = Fence::new(3);
    same("a lower one", f.frame(2), Frame::Drop)?;
    same("0", f.frame(0), Frame::Drop)?;
    same("dropped", f.dropped(), 2)
}

/// `meta-directory.3`: a frame above the copy's incarnation restarts it.
fn a_frame_of_a_higher_incarnation_restarts_the_copy() -> Result<(), String> {
    let mut f = Fence::new(3);
    same("a higher one", f.frame(4), Frame::Restart)?;
    same("dropped", f.dropped(), 0)
}

/// `meta-directory.3` by the home log: a higher incarnation the home table
/// names for the copy's group restarts it; its own or a lower one, which a
/// lagging table may still name, does not.
fn a_higher_incarnation_in_the_home_table_restarts_the_copy() -> Result<(), String> {
    let f = Fence::new(3);
    same("each one", (f.home(2), f.home(3), f.home(4)), (false, false, true))
}

/// `meta-directory.2` from the restart on: P1, P2 and P3 at incarnation 2,
/// P1 alone answering, and P2, cut off and unheard, leading the old config
/// at term 6. P1 restarts at 3 with its recover record not yet applied; it
/// must drop P2's append of incarnation 2, or it would follow P2 and drop
/// the record. A raise never lowers the fence.
fn a_kept_copy_drops_old_frames_from_its_restart() -> Result<(), String> {
    let p1 = copy(P1, 5, 2, &[1, 1, 5]);
    let fx = restart(&[P1, P2, P3], &[&p1])?;
    same("the incarnation", fx.incarnation, INC + 1)?;
    let mut f = Fence::new(INC);
    f.hold();
    same("the forced config taken", f.kept(fx.incarnation), true)?;
    same("P2's append of the old incarnation", f.frame(INC), Frame::Drop)?;
    same("frames of the new one and above", (f.frame(INC + 1), f.frame(INC + 2)), (Frame::Keep, Frame::Restart))
}

/// The hold (HEAL 2.15, "As built"): P1 and P3 answer; P2, cut off from the
/// server asked and unheard, leads term 6 and appends to P1 before the
/// outcome. P1 holds from its answer, so it steps no frame and its log at
/// the outcome is the one it answered: the outcome from the logs as they
/// stand is the outcome given. Stepped, the append would make P1's log
/// `[1, 1, 6, 6, 6]`, and the restart would cut it at index 3, keeping an
/// entry of term 6 the listing never named and losing the one of term 5 it
/// said was kept.
fn an_append_to_an_answered_copy_before_the_outcome_changes_nothing() -> Result<(), String> {
    let mut p1 = copy(P1, 5, 2, &[1, 1, 5]);
    let p3 = copy(P3, 4, 2, &[1, 1, 4, 4]);
    let mut r = Recover::new(GROUP, INC, &[P1, P2, P3], &[], E, false, T0);
    let mut fence = Fence::new(INC);
    p1.answer(&mut r);
    fence.hold();
    p3.answer(&mut r);
    let step = fence.frame(INC);
    if step == Frame::Keep {
        p1 = copy(P1, 6, 2, &[1, 1, 6, 6, 6]);
    }
    let mut fx = Fx::new();
    same("the outcome", r.look(T0 + E, &[NEVER; 3], &mut fx), Outcome::Restart)?;
    same("P2's append", step, Frame::Hold)?;
    same("the outcome from the logs at the outcome", restart(&[P1, P2, P3], &[&p1, &p3])?, fx)
}

/// A held copy steps no frame of its own incarnation; lower ones are still
/// dropped and higher ones still restart it. A release ends the hold; so
/// does its forced config, taken only while it holds and above its
/// incarnation, which raises the fence. One that comes after a release, a
/// second, or one not above is refused and changes nothing.
fn the_outcome_ends_the_hold() -> Result<(), String> {
    let mut f = Fence::new(INC);
    same("before the answer", (f.held(), f.frame(INC)), (false, Frame::Keep))?;
    f.hold();
    same("held", f.held(), true)?;
    same("each frame", (f.frame(INC), f.frame(INC - 1), f.frame(INC + 1)), (Frame::Hold, Frame::Drop, Frame::Restart))?;
    same("a forced config not above", f.kept(INC), false)?;
    f.release();
    same("released", (f.held(), f.frame(INC)), (false, Frame::Keep))?;
    same("a forced config after the release", (f.kept(INC + 1), f.incarnation()), (false, INC))?;
    f.hold();
    same("a forced config while held", f.kept(INC + 1), true)?;
    same(
        "after it",
        (f.held(), f.incarnation(), f.frame(INC + 1), f.frame(INC)),
        (false, INC + 1, Frame::Keep, Frame::Drop),
    )?;
    same("a second", f.kept(INC + 2), false)?;
    same("dropped", f.dropped(), 2)
}

/// A check naming 0 is a first contact, and one naming the server's home
/// incarnation matches: both pass.
fn a_first_contact_and_an_equal_check_pass() -> Result<(), String> {
    same("each", (check(0, 2), check(2, 2), check(0, 0)), (Check::Pass, Check::Pass, Check::Pass))
}

/// The recovery model's second change (`meta-directory.7`): a check from a
/// client that checked before the recovery fails `wrong-cluster` naming the
/// server's home incarnation, which the client takes.
fn a_wrong_cluster_answer_names_the_servers_home_incarnation() -> Result<(), String> {
    same("a lower check", check(1, 2), Check::Older { home: 2 })
}

/// A check above the server's home incarnation is from a client that read
/// the recovery: the server's home copy is the old one and restarts
/// (`meta-directory.3`), and the answer names the server's.
fn a_check_from_a_newer_incarnation_restarts_the_home_copy() -> Result<(), String> {
    same("a higher check", check(3, 2), Check::Newer { home: 2 })?;
    same("on a server never recovered", check(1, 0), Check::Newer { home: 0 })
}

/// The recovery model's first change (`meta-directory.7`): once the home
/// incarnation rises, each live link whose check passed below it is named,
/// to carry a hint with the check.
fn a_link_is_checked_again_once_the_home_incarnation_rises() -> Result<(), String> {
    let mut p = Push::new();
    let mut out = Vec::new();
    p.up(7, 0, &mut out);
    p.up(4, 0, &mut out);
    p.up(9, 0, &mut out);
    p.passed(4, 1);
    p.rose(1, &mut out);
    same("at 1", out.clone(), vec![7, 9])?;
    out.clear();
    p.rose(2, &mut out);
    same("at 2", out.clone(), vec![4, 7, 9])?;
    p.passed(7, 2);
    out.clear();
    p.rose(2, &mut out);
    same("once 7 is checked at 2", out, vec![4, 9])
}

/// The model's `PushNow` on a new link: once there has been a recovery to
/// tell of, a link that comes up is named at once, to be sent a hint with
/// the check whatever traffic it carries, so an old copy on a link no
/// resource asks on is told too. At 0 there is nothing to tell.
fn a_new_link_is_sent_the_check_at_once() -> Result<(), String> {
    let mut p = Push::new();
    let mut out = Vec::new();
    p.up(1, 0, &mut out);
    same("at 0", out.clone(), vec![])?;
    p.up(2, 2, &mut out);
    same("at 2", out.clone(), vec![2])?;
    p.passed(2, 2);
    out.clear();
    p.rose(2, &mut out);
    same("checked, it is not named again at 2", out, vec![1])
}

/// The model's `Hinc`: a server with a home copy says and pushes its copy's
/// incarnation; one with none, its home table's. With 0 there, a check it
/// makes would be a first contact and pass at every old copy, and the
/// recovery model's bound where the recovered copy goes down would leave
/// the window open (models/heal-recover, `down`).
fn a_server_with_no_home_copy_names_its_tables_incarnation() -> Result<(), String> {
    let copy = Fence::new(4);
    same("with a home copy", home_incarnation(Some(&copy), 3), 4)?;
    same("with none", home_incarnation(None, 3), 3)?;
    same("its check of an old copy's link", check(2, home_incarnation(None, 3)), Check::Older { home: 3 })?;
    let mut p = Push::new();
    let mut out = Vec::new();
    p.up(7, home_incarnation(None, 3), &mut out);
    same("its new link", out, vec![7])
}

fn a_link_down_is_named_no_more() -> Result<(), String> {
    let mut p = Push::new();
    let mut out = Vec::new();
    p.up(1, 0, &mut out);
    p.up(2, 0, &mut out);
    p.down(1);
    p.down(5);
    p.rose(1, &mut out);
    same("at 1", out, vec![2])
}
