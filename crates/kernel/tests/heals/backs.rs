//! The hand-back's and the lead hints' rows (HEAL 2.6, "As built in the
//! kernel"), each named for what it holds: the leader's half on the
//! worlds of [`super`], the preferred member's ask (`Pull`) and the
//! front's count (`Cap`) alone, and the drawn runs of [`super::pulls`] and
//! [`super::props`]. The ids that turn a row red when switched off are
//! named in `tests/heal.rs`.

use kernel::heal::{Cap, Key, Pull, PullFacts, PullOut, PullState};
use kernel::members::{DRAINING, FULL, RETIRING};

use super::*;

/// Every row, by name.
pub const ROWS: Table = &[
    // The leader's half: a hand-back ask.
    ("a_preferred_members_ask_is_handed_the_leadership", a_preferred_members_ask_is_handed_the_leadership),
    ("an_ask_from_a_machine_not_preferred_is_dropped", an_ask_from_a_machine_not_preferred_is_dropped),
    ("an_ask_from_a_learner_is_dropped", an_ask_from_a_learner_is_dropped),
    ("an_ask_from_a_draining_machine_is_dropped", an_ask_from_a_draining_machine_is_dropped),
    ("an_ask_from_a_retiring_machine_is_dropped", an_ask_from_a_retiring_machine_is_dropped),
    ("an_ask_from_a_stalled_machine_is_dropped", an_ask_from_a_stalled_machine_is_dropped),
    ("an_ask_from_a_voter_behind_the_commit_waits_for_it", an_ask_from_a_voter_behind_the_commit_waits_for_it),
    (
        "an_ask_from_a_voter_that_does_not_answer_now_waits_for_its_answer",
        an_ask_from_a_voter_that_does_not_answer_now_waits_for_its_answer,
    ),
    ("an_ask_that_waits_is_dropped_after_half_of_won", an_ask_that_waits_is_dropped_after_half_of_won),
    ("an_ask_from_a_full_voter_is_dropped", an_ask_from_a_full_voter_is_dropped),
    ("a_stalled_flag_is_the_last_answers", a_stalled_flag_is_the_last_answers),
    ("an_ask_waits_while_a_change_is_in_flight", an_ask_waits_while_a_change_is_in_flight),
    ("healings_change_goes_before_the_transfer", healings_change_goes_before_the_transfer),
    ("an_ask_is_kept_at_most_half_of_won", an_ask_is_kept_at_most_half_of_won),
    (
        "a_hand_back_never_reaches_its_asker_after_it_gave_its_place_up",
        a_hand_back_never_reaches_its_asker_after_it_gave_its_place_up,
    ),
    ("a_second_transfer_waits_won_after_the_first", a_second_transfer_waits_won_after_the_first),
    ("a_tick_after_an_ask_steps", a_tick_after_an_ask_steps),
    ("a_gain_forgets_an_ask_and_a_hint", a_gain_forgets_an_ask_and_a_hint),
    // The leader's half: a lead hint.
    ("a_lead_hint_sends_its_record_first", a_lead_hint_sends_its_record_first),
    ("a_lead_hints_transfer_waits_for_its_record", a_lead_hints_transfer_waits_for_its_record),
    ("a_lead_hint_moves_the_leadership_at_once_once_recorded", a_lead_hint_moves_the_leadership_at_once_once_recorded),
    ("a_lead_hints_record_is_asked_again_only_after_a_while", a_lead_hints_record_is_asked_again_only_after_a_while),
    ("a_lead_hint_naming_the_leader_is_done_once_recorded", a_lead_hint_naming_the_leader_is_done_once_recorded),
    (
        "while_a_lead_hint_is_kept_an_ask_from_another_is_dropped",
        while_a_lead_hint_is_kept_an_ask_from_another_is_dropped,
    ),
    ("a_lead_hint_waits_for_a_target_it_cannot_take_yet", a_lead_hint_waits_for_a_target_it_cannot_take_yet),
    ("a_lead_hint_to_a_draining_machine_waits", a_lead_hint_to_a_draining_machine_waits),
    ("a_lead_hint_to_a_stalled_machine_waits", a_lead_hint_to_a_stalled_machine_waits),
    ("a_lead_hint_to_a_learner_waits", a_lead_hint_to_a_learner_waits),
    ("a_later_lead_hint_replaces_the_first", a_later_lead_hint_replaces_the_first),
    ("a_later_lead_hint_sends_its_record_at_once", a_later_lead_hint_sends_its_record_at_once),
    ("a_lead_hint_naming_no_machine_is_refused", a_lead_hint_naming_no_machine_is_refused),
    ("a_lead_hints_record_goes_while_a_change_is_in_flight", a_lead_hints_record_goes_while_a_change_is_in_flight),
    ("a_lead_hints_record_waits_for_the_groups_record", a_lead_hints_record_waits_for_the_groups_record),
    (
        "a_kept_lead_hint_does_not_undo_the_home_groups_pick_again",
        a_kept_lead_hint_does_not_undo_the_home_groups_pick_again,
    ),
    ("a_lead_hint_is_dropped_once_the_table_names_another", a_lead_hint_is_dropped_once_the_table_names_another),
    (
        "a_lead_hint_naming_a_machine_outside_the_group_is_dropped",
        a_lead_hint_naming_a_machine_outside_the_group_is_dropped,
    ),
    ("a_lead_hint_naming_a_gone_machine_is_dropped", a_lead_hint_naming_a_gone_machine_is_dropped),
    ("a_lead_hint_naming_a_placed_machine_waits_for_its_add", a_lead_hint_naming_a_placed_machine_waits_for_its_add),
    // The preferred member's ask.
    ("the_preferred_member_asks_after_settle_ms", the_preferred_member_asks_after_settle_ms),
    ("a_step_that_does_not_want_settles_again_from_the_start", a_step_that_does_not_want_settles_again_from_the_start),
    ("a_member_not_preferred_never_asks", a_member_not_preferred_never_asks),
    ("a_learner_never_asks", a_learner_never_asks),
    ("a_draining_or_retiring_copy_never_asks", a_draining_or_retiring_copy_never_asks),
    ("a_stalled_copy_never_asks", a_stalled_copy_never_asks),
    ("a_copy_behind_its_commit_never_asks", a_copy_behind_its_commit_never_asks),
    ("a_leader_or_a_copy_with_no_leader_never_asks", a_leader_or_a_copy_with_no_leader_never_asks),
    ("the_ask_carries_the_recent_writes", the_ask_carries_the_recent_writes),
    ("a_grant_sends_transfer_to_the_leader", a_grant_sends_transfer_to_the_leader),
    ("a_grant_no_longer_wanted_is_returned_at_once", a_grant_no_longer_wanted_is_returned_at_once),
    ("a_grant_to_a_copy_that_does_not_wait_is_returned", a_grant_to_a_copy_that_does_not_wait_is_returned),
    ("a_late_grant_leaves_the_copys_due_as_it_was", a_late_grant_leaves_the_copys_due_as_it_was),
    ("a_waiting_copy_waits_on_for_its_grant", a_waiting_copy_waits_on_for_its_grant),
    ("a_place_not_won_within_won_is_returned", a_place_not_won_within_won_is_returned),
    ("a_place_is_returned_once_the_copy_leads", a_place_is_returned_once_the_copy_leads),
    ("a_place_is_returned_once_the_copy_no_longer_wants", a_place_is_returned_once_the_copy_no_longer_wants),
    ("after_a_return_the_copy_settles_again_before_it_asks", after_a_return_the_copy_settles_again_before_it_asks),
    ("due_is_a_settles_end_or_a_give_ups_time", due_is_a_settles_end_or_a_give_ups_time),
    ("a_hand_backs_timeout_now_needs_a_place", a_hand_backs_timeout_now_needs_a_place),
    ("a_leaving_copy_drops_every_timeout_now", a_leaving_copy_drops_every_timeout_now),
    ("a_stalled_copy_drops_every_timeout_now", a_stalled_copy_drops_every_timeout_now),
    ("recent_writes_halve_each_1024_ms", recent_writes_halve_each_1024_ms),
    ("close_says_what_goes_back_to_the_front", close_says_what_goes_back_to_the_front),
    // The front's count.
    ("the_front_grants_at_most_four", the_front_grants_at_most_four),
    ("the_busiest_ask_is_granted_first", the_busiest_ask_is_granted_first),
    ("equal_asks_are_granted_earliest_first", equal_asks_are_granted_earliest_first),
    (
        "an_old_busy_ask_ranks_below_a_new_one_once_its_count_is_less",
        an_old_busy_ask_ranks_below_a_new_one_once_its_count_is_less,
    ),
    (
        "an_old_ask_ranks_above_a_new_one_while_its_count_is_more",
        an_old_ask_ranks_above_a_new_one_while_its_count_is_more,
    ),
    ("an_ask_with_no_writes_ranks_last_whenever_it_came", an_ask_with_no_writes_ranks_last_whenever_it_came),
    ("a_return_frees_a_place_for_the_next", a_return_frees_a_place_for_the_next),
    ("a_return_of_a_place_not_held_changes_nothing", a_return_of_a_place_not_held_changes_nothing),
    ("an_ask_made_twice_costs_one_place_for_one_hand_off", an_ask_made_twice_costs_one_place_for_one_hand_off),
    ("a_closed_copys_waiting_ask_is_withdrawn", a_closed_copys_waiting_ask_is_withdrawn),
    ("a_withdraw_after_the_grant_changes_nothing", a_withdraw_after_the_grant_changes_nothing),
    // Drawn runs, and the whole hand-back of ten groups.
    (
        "ten_groups_are_handed_back_four_at_a_time_busiest_first",
        ten_groups_are_handed_back_four_at_a_time_busiest_first,
    ),
    (
        "the_caps_properties_hold_on_drawn_runs_of_a_members_threads",
        the_caps_properties_hold_on_drawn_runs_of_a_members_threads,
    ),
    ("the_step_with_asks_and_hints_follows_the_pages_model", the_step_with_asks_and_hints_follows_the_pages_model),
    ("the_hand_backs_safety_properties_hold_on_drawn_runs", the_hand_backs_safety_properties_hold_on_drawn_runs),
    ("a_step_with_asks_and_hints_at_rest_stays_at_rest", a_step_with_asks_and_hints_at_rest_stays_at_rest),
];

// The leader's half: a hand-back ask.

/// [`healthy`], its record naming `B` preferred by a lead hint's record.
fn handing() -> W {
    W { preferred: Some(B), ..healthy() }
}

/// [`handing`], with `B`'s ask that came now.
fn asked() -> W {
    W { ask: Some((B, 0)), ..handing() }
}

fn a_preferred_members_ask_is_handed_the_leadership() -> Result<(), String> {
    let mut b = asked().build();
    same("the step", b.step(NOW), Got::Transfer(B, true))?;
    // Taken: the ask is not kept.
    same("a step a transfer's time later", b.step(NOW + WON), Got::Rest)
}

fn an_ask_from_a_machine_not_preferred_is_dropped() -> Result<(), String> {
    let mut b = W { ask: Some((C, 0)), ..handing() }.build();
    same("the step", b.step(NOW), Got::Rest)?;
    // Dropped, not kept: once the table names `C`, its old ask is not
    // taken.
    b.home.apply(5, &hint(0, C)).map_err(|e| format!("{e:?}"))?;
    same("a step once the table names C", b.step(NOW + 1), Got::Rest)
}

/// Four voters and `D` a learner the placement names, which healing
/// keeps a learner: no standby, and no promotion from four (HEAL 2.5
/// items 6 and 7).
fn a_placed_learner() -> W {
    let (v, p) = ([A, B, C, E], [A, B, C, E, D]);
    W {
        voters: v.to_vec(),
        learners: vec![D],
        placement: p.to_vec(),
        record: Some(updated(&v, &[D], &p, 10)),
        ..healthy()
    }
}

fn an_ask_from_a_learner_is_dropped() -> Result<(), String> {
    expect(&a_placed_learner(), Got::Rest)?;
    expect(&W { preferred: Some(D), ask: Some((D, 0)), ..a_placed_learner() }, Got::Rest)
}

fn an_ask_from_a_draining_machine_is_dropped() -> Result<(), String> {
    expect(&asked().says(B, DRAINING), Got::Rest)
}

fn an_ask_from_a_retiring_machine_is_dropped() -> Result<(), String> {
    expect(&asked().says(B, RETIRING), Got::Rest)
}

fn an_ask_from_a_stalled_machine_is_dropped() -> Result<(), String> {
    expect(&W { stalled: vec![B], ..asked() }, Got::Rest)
}

/// An asker one entry behind the commit is kept and waited on, as a hint
/// waits: in a busy group a follower is behind at about half the steps.
fn an_ask_from_a_voter_behind_the_commit_waits_for_it() -> Result<(), String> {
    let mut b = asked().answer(B, 11, Some(0)).build();
    same("the step", b.step(NOW), Got::Wait)?;
    same("a tick", b.tick(NOW + 1), Got::Wait)?;
    b.heal.answer(peer(B), 12, false, NOW + 2);
    same("a step once B holds the commit", b.step(NOW + 2), Got::Transfer(B, true))
}

/// So is an asker whose last answer is older than two heartbeat
/// intervals, or that has not answered since the gain.
fn an_ask_from_a_voter_that_does_not_answer_now_waits_for_its_answer() -> Result<(), String> {
    for age in [Some(ANSWER + 1), None] {
        let mut b = asked().answer(B, 12, age).build();
        same(&format!("the step, its answer {age:?} ms old"), b.step(NOW), Got::Wait)?;
        b.heal.answer(peer(B), 12, false, NOW + 1);
        same("a step after its answer", b.step(NOW + 1), Got::Transfer(B, true))?;
    }
    Ok(())
}

/// An ask waited on is kept only within its time: once half of `won`
/// has passed since it came, it is dropped and the step rests.
fn an_ask_that_waits_is_dropped_after_half_of_won() -> Result<(), String> {
    let mut b = asked().answer(B, 11, Some(0)).build();
    same("the step", b.step(NOW), Got::Wait)?;
    same("a step just before", b.step(NOW + WON / 2 - 1), Got::Wait)?;
    same("a step at half of won", b.step(NOW + WON / 2), Got::Rest)?;
    b.heal.answer(peer(B), 12, false, NOW + WON / 2 + 1);
    same("a step once B holds the commit", b.step(NOW + WON / 2 + 1), Got::Rest)
}

fn an_ask_from_a_full_voter_is_dropped() -> Result<(), String> {
    expect(&asked().says(B, FULL), Got::Rest)
}

/// The stalled flag is the last answer's, accepted or refused.
fn a_stalled_flag_is_the_last_answers() -> Result<(), String> {
    let mut b = W { stalled: vec![B], ..asked() }.build();
    b.heal.answer(peer(B), 12, false, NOW + 1);
    same("a step after an answer that is not stalled", b.step(NOW + 1), Got::Transfer(B, true))?;
    let mut b = asked().build();
    b.heal.refused(peer(B), true, NOW + 1);
    same("a step after a refused answer that is stalled", b.step(NOW + 1), Got::Rest)
}

fn an_ask_waits_while_a_change_is_in_flight() -> Result<(), String> {
    let mut b = W { busy: Some(13), ..asked() }.answer(B, 13, Some(0)).build();
    same("the step", b.step(NOW), Got::Wait)?;
    same("a tick", b.tick(NOW + 1), Got::Wait)?;
    b.applied = 13;
    b.commit = 13;
    same("a step once applied", b.step(NOW + 1), Got::Transfer(B, true))
}

/// Healing's changes go first: a transfer comes after item 7.
fn healings_change_goes_before_the_transfer() -> Result<(), String> {
    let w = asked().st(C, St::Gone).with(D, UP);
    let mut b = w.build();
    same("the step", b.step(NOW), Got::Place(vec![A, B, D]))?;
    b.heal.proposed(13);
    same("a step while it is in flight", b.step(NOW + 1), Got::Wait)
}

/// Kept at most half of `won` from its arrival (HEAL 2.6, "Why half of
/// `won`").
fn an_ask_is_kept_at_most_half_of_won() -> Result<(), String> {
    let w = W { busy: Some(13), ..asked() };
    for (later, want) in [(WON / 2 - 1, Got::Transfer(B, true)), (WON / 2, Got::Rest), (WON - 1, Got::Rest)] {
        let mut b = w.build();
        same("the step", b.step(NOW), Got::Wait)?;
        b.applied = 13;
        b.commit = 13;
        b.heal.answer(peer(B), 13, false, NOW + later);
        same(&format!("a step {later} ms later"), b.step(NOW + later), want)?;
    }
    Ok(())
}

/// `B` is granted its place at `NOW - 5`, its `TRANSFER` reaches the leader
/// at `NOW` while a change is in flight, and each frame takes 5 ms.
/// Whenever the change applies, a hand-back the leader then gives must
/// reach `B` while it still holds its place, so its `TIMEOUT-NOW` is taken;
/// one that reaches `B` after it gave its place up `won` after its grant is
/// dropped, and the group refuses writes until Raft's abort.
fn a_hand_back_never_reaches_its_asker_after_it_gave_its_place_up() -> Result<(), String> {
    let d = 5;
    let grant = NOW - d;
    let mut given = 0;
    for later in [0, 10, WON / 2 - 1, WON / 2, WON - 2 * d, WON - d, WON - 1] {
        let mut p = Pull::new(SETTLE, WON);
        p.step(&wants(grant - SETTLE));
        same("the ask", p.step(&wants(grant)), Some(PullOut::Ask { writes: 0 }))?;
        same("the grant", p.granted(&wants(grant)), PullOut::Transfer { to: peer(A) })?;
        let mut b = W { busy: Some(13), ..asked() }.build();
        same("the step at the ask", b.step(NOW), Got::Wait)?;
        b.applied = 13;
        b.commit = 13;
        b.heal.answer(peer(B), 13, false, NOW + later);
        if b.step(NOW + later) == Got::Transfer(B, true) {
            given += 1;
            let at = NOW + later + d;
            p.step(&wants(at));
            hold(
                p.takes(true, false, false),
                &format!("a hand-back given {later} ms after the ask reached B at {} ms after its grant", at - grant),
            )?;
        }
    }
    hold(given >= 3, &format!("only {given} hand-backs given"))
}

/// A second ask, kept within its time, waits until `won` has passed since
/// the first transfer.
fn a_second_transfer_waits_won_after_the_first() -> Result<(), String> {
    let mut b = asked().build();
    same("the step", b.step(NOW), Got::Transfer(B, true))?;
    let again = NOW + WON - WON / 4;
    b.heal.asked(peer(B), again);
    same("a step after a second ask", b.step(again), Got::Wait)?;
    b.heal.answer(peer(B), 12, false, NOW + WON - 1);
    same("a step just before", b.step(NOW + WON - 1), Got::Wait)?;
    b.heal.answer(peer(B), 12, false, NOW + WON);
    same("a step a transfer's time after", b.step(NOW + WON), Got::Transfer(B, true))
}

fn a_tick_after_an_ask_steps() -> Result<(), String> {
    let mut b = handing().build();
    same("the step", b.step(NOW), Got::Rest)?;
    b.heal.asked(peer(B), NOW);
    same("a tick after the ask", b.tick(NOW), Got::Transfer(B, true))
}

fn a_gain_forgets_an_ask_and_a_hint() -> Result<(), String> {
    let mut b = W { lead_hint: Some(C), ..asked() }.build();
    b.heal.lead(12);
    for l in [B, C] {
        b.heal.answer(peer(l), 12, false, NOW);
    }
    same("a step after a gain", b.step(NOW), Got::Rest)
}

// The leader's half: a lead hint.

fn a_lead_hint_sends_its_record_first() -> Result<(), String> {
    expect(&W { lead_hint: Some(C), ..handing() }, Got::Hint(C))
}

fn a_lead_hints_transfer_waits_for_its_record() -> Result<(), String> {
    let mut b = W { lead_hint: Some(C), ..handing() }.build();
    same("the step", b.step(NOW), Got::Hint(C))?;
    same("a step before the record", b.step(NOW + 1), Got::Wait)?;
    same("a tick before the record", b.tick(NOW + 1), Got::Wait)?;
    b.home.apply(5, &hint(0, C)).map_err(|e| format!("{e:?}"))?;
    same("a step once recorded", b.step(NOW + 1), Got::Transfer(C, false))?;
    same("a step after", b.step(NOW + 2), Got::Rest)
}

fn a_lead_hint_moves_the_leadership_at_once_once_recorded() -> Result<(), String> {
    let mut b = W { preferred: Some(C), lead_hint: Some(C), ..healthy() }.build();
    same("the step", b.step(NOW), Got::Transfer(C, false))?;
    same("a step after", b.step(NOW + WON), Got::Rest)
}

fn a_lead_hints_record_is_asked_again_only_after_a_while() -> Result<(), String> {
    let mut b = W { lead_hint: Some(C), ..handing() }.build();
    same("the step", b.step(NOW), Got::Hint(C))?;
    same("a step soon after", b.step(NOW + AGAIN - 1), Got::Wait)?;
    same("a step a dial's time after", b.step(NOW + AGAIN), Got::Hint(C))
}

fn a_lead_hint_naming_the_leader_is_done_once_recorded() -> Result<(), String> {
    let mut b = W { lead_hint: Some(A), ..handing() }.build();
    same("the step", b.step(NOW), Got::Hint(A))?;
    b.home.apply(5, &hint(0, A)).map_err(|e| format!("{e:?}"))?;
    same("a step once recorded", b.step(NOW + 1), Got::Rest)?;
    // Done: a hand-back ask is taken again, from the member named.
    b.home.apply(6, &hint(0, B)).map_err(|e| format!("{e:?}"))?;
    b.heal.asked(peer(B), NOW + 2);
    b.heal.answer(peer(B), 12, false, NOW + 2);
    same("a step after B's ask", b.step(NOW + 2), Got::Transfer(B, true))
}

fn while_a_lead_hint_is_kept_an_ask_from_another_is_dropped() -> Result<(), String> {
    // `C` is behind, so the hint cannot move the leadership yet.
    let mut b = W { lead_hint: Some(C), ..asked() }.answer(C, 11, Some(0)).build();
    same("the step", b.step(NOW), Got::Hint(C))?;
    same("a step soon after", b.step(NOW + 1), Got::Wait)?;
    b.home.apply(5, &hint(0, C)).map_err(|e| format!("{e:?}"))?;
    same("a step once recorded", b.step(NOW + 1), Got::Wait)?;
    b.heal.answer(peer(C), 12, false, NOW + 2);
    same("a step once C holds the commit", b.step(NOW + 2), Got::Transfer(C, false))
}

fn a_lead_hint_waits_for_a_target_it_cannot_take_yet() -> Result<(), String> {
    let mut b = W { preferred: Some(C), lead_hint: Some(C), ..healthy() }.answer(C, 11, Some(0)).build();
    same("the step", b.step(NOW), Got::Wait)?;
    b.heal.answer(peer(C), 12, false, NOW + 1);
    same("a step once C holds the commit", b.step(NOW + 1), Got::Transfer(C, false))
}

fn a_lead_hint_to_a_draining_machine_waits() -> Result<(), String> {
    expect(&W { preferred: Some(C), lead_hint: Some(C), ..healthy() }.says(C, DRAINING), Got::Wait)
}

fn a_lead_hint_to_a_stalled_machine_waits() -> Result<(), String> {
    expect(&W { preferred: Some(C), lead_hint: Some(C), stalled: vec![C], ..healthy() }, Got::Wait)
}

fn a_lead_hint_to_a_learner_waits() -> Result<(), String> {
    expect(&W { preferred: Some(D), lead_hint: Some(D), ..a_placed_learner() }, Got::Wait)
}

fn a_later_lead_hint_replaces_the_first() -> Result<(), String> {
    let mut b = W { lead_hint: Some(C), ..handing() }.build();
    same("the step", b.step(NOW), Got::Hint(C))?;
    b.heal.lead_hint(peer(B));
    same("a step after a hint naming B", b.step(NOW + 1), Got::Transfer(B, false))?;
    same("a step after", b.step(NOW + WON + 1), Got::Rest)
}

/// A second hint, to a machine the table does not name yet, sends its
/// own record at once: the first hint's wait between records is its own.
fn a_later_lead_hint_sends_its_record_at_once() -> Result<(), String> {
    let w = W {
        voters: vec![A, B, C, D],
        placement: vec![A, B, C, D],
        config_at: 14,
        applied: 14,
        commit: 14,
        record: Some(updated(&[A, B, C, D], &[], &[A, B, C, D], 14)),
        preferred: Some(B),
        lead_hint: Some(C),
        ..healthy()
    };
    let mut b = w.build();
    same("the step", b.step(NOW), Got::Hint(C))?;
    b.heal.lead_hint(peer(D));
    same("a step after a hint naming D", b.step(NOW + 1), Got::Hint(D))
}

/// A lead hint that names no machine (peer 0) is refused: the hint kept
/// stays, its record asked again after its time.
fn a_lead_hint_naming_no_machine_is_refused() -> Result<(), String> {
    let mut b = W { lead_hint: Some(C), ..handing() }.build();
    same("the step", b.step(NOW), Got::Hint(C))?;
    b.heal.lead_hint(0);
    same("a step soon after", b.step(NOW + 1), Got::Wait)?;
    same("a step a dial's time after", b.step(NOW + AGAIN), Got::Hint(C))
}

fn a_lead_hints_record_goes_while_a_change_is_in_flight() -> Result<(), String> {
    expect(&W { busy: Some(13), lead_hint: Some(C), ..handing() }, Got::Hint(C))
}

fn a_lead_hints_record_waits_for_the_groups_record() -> Result<(), String> {
    expect(&W { record: None, lead_hint: Some(C), ..healthy() }, Got::Wait)
}

/// The record names `A`, `B`, `C`, with `C` preferred by a hint's record,
/// and the leader still keeps the hint naming `C`, which retires; healing
/// has moved the group to `A`, `B`, `D`. The update's apply picks `A` again
/// (`handback.5`); the hint's record must not make `C` preferred again, and
/// the step rests.
fn a_kept_lead_hint_does_not_undo_the_home_groups_pick_again() -> Result<(), String> {
    let w = W {
        voters: vec![A, B, D],
        placement: vec![A, B, D],
        record: Some(updated(&[A, B, C], &[], &[A, B, C], 10)),
        preferred: Some(C),
        lead_hint: Some(C),
        config_at: 20,
        placed_at: 19,
        applied: 21,
        commit: 21,
        ..healthy()
    }
    .says(C, RETIRING);
    let mut b = w.build();
    same("the step", b.step(NOW), Got::Update(20))?;
    b.home.apply(5, &group(0, GroupKind::Update, &[A, B, D], &[], &[A, B, D], 20)).map_err(|e| format!("{e:?}"))?;
    same("the preferred member after the update", letter(b.home.preferred(0)), A)?;
    for later in [1, AGAIN, 2 * AGAIN, 100 * AGAIN] {
        same(&format!("a step {later} ms later"), b.step(NOW + later), Got::Rest)?;
    }
    same("the preferred member at the end", letter(b.home.preferred(0)), A)
}

/// A hint whose machine the table named is dropped once the table names
/// another: here the update of a placement that left `C` out, while `C`
/// is still a voter and a change is in flight. Its record is not sent
/// again.
fn a_lead_hint_is_dropped_once_the_table_names_another() -> Result<(), String> {
    let w = W {
        placement: vec![A, B, D],
        preferred: Some(C),
        lead_hint: Some(C),
        busy: Some(30),
        placed_at: 19,
        applied: 21,
        commit: 21,
        ..healthy()
    };
    let mut b = w.build();
    same("the step", b.step(NOW), Got::Update(19))?;
    b.home.apply(5, &group(0, GroupKind::Update, &[A, B, C], &[], &[A, B, D], 19)).map_err(|e| format!("{e:?}"))?;
    same("the preferred member after the update", letter(b.home.preferred(0)), A)?;
    for later in [1, AGAIN, 2 * AGAIN] {
        same(&format!("a step {later} ms later"), b.step(NOW + later), Got::Wait)?;
    }
    // Once the change is applied, healing goes on and the step rests
    // after it: no hint is kept.
    b.applied = 30;
    b.commit = 30;
    same("a step once applied", b.step(NOW + 3 * AGAIN), Got::Learner(D))?;
    b.heal.proposed(31);
    b.config(31, &[A, B, C], &[D]);
    b.heal.answer(peer(D), 31, false, NOW + 3 * AGAIN);
    same("the next step", b.step(NOW + 3 * AGAIN), Got::Promote(D))?;
    same("the preferred member at the end", letter(b.home.preferred(0)), A)
}

/// A hint naming a machine in neither the config nor the stored
/// placement can never be done: it is dropped at its first step, and the
/// step rests.
fn a_lead_hint_naming_a_machine_outside_the_group_is_dropped() -> Result<(), String> {
    let mut b = W { lead_hint: Some(E), preferred: Some(B), ..healthy() }.with(E, UP).build();
    same("the step", b.step(NOW), Got::Rest)?;
    for later in [1, AGAIN, WON, 600_000] {
        same(&format!("a tick {later} ms later"), b.tick(NOW + later), Got::Rest)?;
    }
    // Dropped, not kept: `B`'s hand-back ask is taken.
    b.heal.asked(peer(B), NOW + 1);
    same("a step after B's ask", b.step(NOW + 1), Got::Transfer(B, true))
}

fn a_lead_hint_naming_a_gone_machine_is_dropped() -> Result<(), String> {
    expect(&W { busy: Some(13), lead_hint: Some(C), ..healthy() }.st(C, St::Gone), Got::Wait)?;
    // With nothing in flight, healing takes `C`'s place; no record names
    // it preferred.
    let w = W { lead_hint: Some(C), ..healthy() }.st(C, St::Gone).with(D, UP);
    let mut b = w.build();
    same("the step", b.step(NOW), Got::Place(vec![A, B, D]))?;
    b.heal.proposed(13);
    same("a step while it is in flight", b.step(NOW + 1), Got::Wait)
}

/// A hint naming a machine the placement names, and the config does not
/// yet, is kept: healing adds it, and the record goes beside.
fn a_lead_hint_naming_a_placed_machine_waits_for_its_add() -> Result<(), String> {
    let w = W { placement: vec![A, B, C, D], busy: Some(13), lead_hint: Some(D), ..healthy() };
    expect(&w, Got::Hint(D))
}

// The preferred member's ask.

/// The facts of `B`'s copy at `now`: the preferred member, a voter caught
/// up, its group led by `A`.
fn wants(now: u64) -> PullFacts {
    PullFacts {
        now,
        me: peer(B),
        preferred: peer(B),
        voter: true,
        leader: peer(A),
        applied: 12,
        commit: 12,
        leaving: false,
        stalled: false,
    }
}

/// A step's output and the state it leaves.
fn pull_step(p: &mut Pull, f: &PullFacts, out: Option<PullOut>, state: PullState) -> Result<(), String> {
    let at = i128::from(f.now) - i128::from(NOW);
    same(&format!("the step at {at}"), p.step(f), out)?;
    same(&format!("the state at {at}"), p.state(), state)
}

/// A copy that asked at [`NOW`] and waits.
fn waiting() -> Result<Pull, String> {
    let mut p = Pull::new(SETTLE, WON);
    pull_step(&mut p, &wants(NOW - SETTLE), None, PullState::Settling { since: NOW - SETTLE })?;
    pull_step(&mut p, &wants(NOW), Some(PullOut::Ask { writes: 0 }), PullState::Waiting)?;
    Ok(p)
}

/// A copy granted a place at [`NOW`], which holds it.
fn holding() -> Result<Pull, String> {
    let mut p = waiting()?;
    same("the grant", p.granted(&wants(NOW)), PullOut::Transfer { to: peer(A) })?;
    same("the state", p.state(), PullState::Holding { since: NOW })?;
    Ok(p)
}

fn the_preferred_member_asks_after_settle_ms() -> Result<(), String> {
    let mut p = Pull::new(SETTLE, WON);
    same("a new copy", p.state(), PullState::Idle)?;
    pull_step(&mut p, &wants(NOW), None, PullState::Settling { since: NOW })?;
    pull_step(&mut p, &wants(NOW + SETTLE - 1), None, PullState::Settling { since: NOW })?;
    pull_step(&mut p, &wants(NOW + SETTLE), Some(PullOut::Ask { writes: 0 }), PullState::Waiting)
}

fn a_step_that_does_not_want_settles_again_from_the_start() -> Result<(), String> {
    let mut p = Pull::new(SETTLE, WON);
    pull_step(&mut p, &wants(NOW), None, PullState::Settling { since: NOW })?;
    pull_step(&mut p, &PullFacts { leader: 0, ..wants(NOW + 10) }, None, PullState::Idle)?;
    pull_step(&mut p, &wants(NOW + 20), None, PullState::Settling { since: NOW + 20 })?;
    pull_step(&mut p, &wants(NOW + SETTLE), None, PullState::Settling { since: NOW + 20 })?;
    pull_step(&mut p, &wants(NOW + 20 + SETTLE), Some(PullOut::Ask { writes: 0 }), PullState::Waiting)
}

/// A copy with facts `f` never asks: stepped through twice `settle.ms`,
/// it stays idle.
fn never_asks(f: impl Fn(u64) -> PullFacts) -> Result<(), String> {
    let mut p = Pull::new(SETTLE, WON);
    for later in [0, 1, SETTLE, SETTLE + 1, 2 * SETTLE] {
        pull_step(&mut p, &f(NOW + later), None, PullState::Idle)?;
    }
    same("its due", p.due(), u64::MAX)
}

fn a_member_not_preferred_never_asks() -> Result<(), String> {
    never_asks(|now| PullFacts { preferred: peer(C), ..wants(now) })?;
    never_asks(|now| PullFacts { preferred: 0, ..wants(now) })
}

fn a_learner_never_asks() -> Result<(), String> {
    never_asks(|now| PullFacts { voter: false, ..wants(now) })
}

fn a_draining_or_retiring_copy_never_asks() -> Result<(), String> {
    never_asks(|now| PullFacts { leaving: true, ..wants(now) })
}

fn a_stalled_copy_never_asks() -> Result<(), String> {
    never_asks(|now| PullFacts { stalled: true, ..wants(now) })
}

fn a_copy_behind_its_commit_never_asks() -> Result<(), String> {
    never_asks(|now| PullFacts { applied: 11, ..wants(now) })
}

fn a_leader_or_a_copy_with_no_leader_never_asks() -> Result<(), String> {
    never_asks(|now| PullFacts { leader: peer(B), ..wants(now) })?;
    never_asks(|now| PullFacts { leader: 0, ..wants(now) })
}

fn the_ask_carries_the_recent_writes() -> Result<(), String> {
    let mut p = Pull::new(SETTLE, WON);
    pull_step(&mut p, &wants(NOW), None, PullState::Settling { since: NOW })?;
    p.wrote(40, NOW + SETTLE - 1_500);
    let writes = p.writes(NOW + SETTLE);
    hold(writes > 0 && writes < 40, &format!("40 writes {SETTLE} ms ago count {writes}"))?;
    pull_step(&mut p, &wants(NOW + SETTLE), Some(PullOut::Ask { writes }), PullState::Waiting)
}

fn a_grant_sends_transfer_to_the_leader() -> Result<(), String> {
    let p = holding()?;
    same("its due", p.due(), NOW + WON)
}

fn a_grant_no_longer_wanted_is_returned_at_once() -> Result<(), String> {
    let mut p = waiting()?;
    same("the grant", p.granted(&PullFacts { leaving: true, ..wants(NOW + 1) }), PullOut::Return)?;
    same("the state", p.state(), PullState::Idle)
}

fn a_grant_to_a_copy_that_does_not_wait_is_returned() -> Result<(), String> {
    let mut p = Pull::new(SETTLE, WON);
    same("a grant to an idle copy", p.granted(&wants(NOW)), PullOut::Return)?;
    same("its state", p.state(), PullState::Idle)?;
    pull_step(&mut p, &wants(NOW), None, PullState::Settling { since: NOW })?;
    same("a grant to a settling copy", p.granted(&wants(NOW + 1)), PullOut::Return)?;
    same("its state", p.state(), PullState::Settling { since: NOW })?;
    let mut p = holding()?;
    same("a second grant", p.granted(&wants(NOW + 1)), PullOut::Return)?;
    same("its state", p.state(), PullState::Holding { since: NOW })
}

/// A grant that comes late, to a copy idle, settling or holding, leaves
/// its due as it was: an idle copy is never stepped for it.
fn a_late_grant_leaves_the_copys_due_as_it_was() -> Result<(), String> {
    let mut p = Pull::new(SETTLE, WON);
    same("a grant to an idle copy", p.granted(&wants(NOW)), PullOut::Return)?;
    same("its due", p.due(), u64::MAX)?;
    pull_step(&mut p, &wants(NOW), None, PullState::Settling { since: NOW })?;
    same("a grant to a settling copy", p.granted(&wants(NOW + 1)), PullOut::Return)?;
    same("its due", p.due(), NOW + SETTLE)?;
    let mut p = holding()?;
    same("a second grant", p.granted(&wants(NOW + 1)), PullOut::Return)?;
    same("its due", p.due(), NOW + WON)
}

fn a_waiting_copy_waits_on_for_its_grant() -> Result<(), String> {
    let mut p = waiting()?;
    pull_step(&mut p, &PullFacts { stalled: true, ..wants(NOW + 1) }, None, PullState::Waiting)?;
    pull_step(&mut p, &wants(NOW + 10 * SETTLE), None, PullState::Waiting)?;
    same("its due", p.due(), u64::MAX)
}

fn a_place_not_won_within_won_is_returned() -> Result<(), String> {
    let mut p = holding()?;
    pull_step(&mut p, &wants(NOW + WON - 1), None, PullState::Holding { since: NOW })?;
    pull_step(&mut p, &wants(NOW + WON), Some(PullOut::Return), PullState::Settling { since: NOW + WON })
}

fn a_place_is_returned_once_the_copy_leads() -> Result<(), String> {
    let mut p = holding()?;
    pull_step(&mut p, &PullFacts { leader: peer(B), ..wants(NOW + 1) }, Some(PullOut::Return), PullState::Idle)
}

fn a_place_is_returned_once_the_copy_no_longer_wants() -> Result<(), String> {
    for f in [
        PullFacts { leaving: true, ..wants(NOW + 1) },
        PullFacts { stalled: true, ..wants(NOW + 1) },
        PullFacts { preferred: peer(C), ..wants(NOW + 1) },
        PullFacts { voter: false, ..wants(NOW + 1) },
    ] {
        let mut p = holding()?;
        pull_step(&mut p, &f, Some(PullOut::Return), PullState::Idle)?;
    }
    Ok(())
}

fn after_a_return_the_copy_settles_again_before_it_asks() -> Result<(), String> {
    let mut p = holding()?;
    pull_step(&mut p, &wants(NOW + WON), Some(PullOut::Return), PullState::Settling { since: NOW + WON })?;
    let back = NOW + WON + SETTLE;
    pull_step(&mut p, &wants(back - 1), None, PullState::Settling { since: NOW + WON })?;
    pull_step(&mut p, &wants(back), Some(PullOut::Ask { writes: 0 }), PullState::Waiting)
}

fn due_is_a_settles_end_or_a_give_ups_time() -> Result<(), String> {
    let mut p = Pull::new(SETTLE, WON);
    same("idle", p.due(), u64::MAX)?;
    pull_step(&mut p, &wants(NOW), None, PullState::Settling { since: NOW })?;
    same("settling", p.due(), NOW + SETTLE)?;
    same("waiting", waiting()?.due(), u64::MAX)?;
    same("holding", holding()?.due(), NOW + WON)
}

/// `Pull::takes` for each of the hand-back bit, leaving and stalled.
fn takes(p: &Pull) -> [bool; 8] {
    let mut out = [false; 8];
    for (k, o) in out.iter_mut().enumerate() {
        *o = p.takes(k & 1 != 0, k & 2 != 0, k & 4 != 0);
    }
    out
}

fn a_hand_backs_timeout_now_needs_a_place() -> Result<(), String> {
    let mut settling = Pull::new(SETTLE, WON);
    settling.step(&wants(NOW));
    for (what, p) in [("idle", Pull::new(SETTLE, WON)), ("settling", settling), ("waiting", waiting()?)] {
        let t = takes(&p);
        same(&format!("{what}: a hand-over's, a hand-back's"), (t[0], t[1]), (true, false))?;
    }
    let t = takes(&holding()?);
    same("holding: a hand-over's, a hand-back's", (t[0], t[1]), (true, true))
}

fn a_leaving_copy_drops_every_timeout_now() -> Result<(), String> {
    for (what, p) in [("idle", Pull::new(SETTLE, WON)), ("holding", holding()?)] {
        let t = takes(&p);
        same(&format!("{what}, leaving: a hand-over's, a hand-back's"), (t[2], t[3]), (false, false))?;
    }
    Ok(())
}

fn a_stalled_copy_drops_every_timeout_now() -> Result<(), String> {
    for (what, p) in [("idle", Pull::new(SETTLE, WON)), ("holding", holding()?)] {
        let t = takes(&p);
        same(&format!("{what}, stalled: a hand-over's, a hand-back's"), (t[4], t[5]), (false, false))?;
        same(&format!("{what}, leaving and stalled"), (t[6], t[7]), (false, false))?;
    }
    Ok(())
}

fn recent_writes_halve_each_1024_ms() -> Result<(), String> {
    let t = 4 * 1_024;
    let mut p = Pull::new(SETTLE, WON);
    p.wrote(64, t);
    p.wrote(16, t + 10);
    same("at once", p.writes(t + 1_023), 80)?;
    same("a second on", p.writes(t + 1_024), 40)?;
    same("three seconds on", p.writes(t + 3 * 1_024), 10)?;
    p.wrote(1, t + 3 * 1_024);
    same("one more write", p.writes(t + 3 * 1_024), 11)?;
    same("a minute on", p.writes(t + 60 * 1_024), 0)?;
    // A write at an earlier time than the last counts at the last's.
    p.wrote(5, t);
    same("a late write", p.writes(t + 3 * 1_024), 16)
}

/// A copy that goes gives back a place it holds, withdraws an ask that
/// waits, and sends nothing else.
fn close_says_what_goes_back_to_the_front() -> Result<(), String> {
    let mut p = holding()?;
    same("holding", p.close(), Some(PullOut::Return))?;
    same("its state", p.state(), PullState::Idle)?;
    same("again", p.close(), None)?;
    let mut p = waiting()?;
    same("waiting", p.close(), Some(PullOut::Withdraw))?;
    same("its state", p.state(), PullState::Idle)?;
    same("its due", p.due(), u64::MAX)?;
    let mut p = Pull::new(SETTLE, WON);
    pull_step(&mut p, &wants(NOW), None, PullState::Settling { since: NOW })?;
    same("settling", p.close(), None)
}

// The front's count.

fn key(group: u16) -> Key {
    Key { resource: 7, group }
}

/// Every grant the count gives now.
fn grants(cap: &mut Cap) -> Vec<u16> {
    let mut out = Vec::new();
    while let Some(k) = cap.grant() {
        out.push(k.group);
    }
    out
}

fn the_front_grants_at_most_four() -> Result<(), String> {
    let mut cap = Cap::new(4);
    for g in 0..6 {
        cap.ask(key(g), 10, NOW);
    }
    same("the grants", grants(&mut cap), vec![0, 1, 2, 3])?;
    same("held and waiting", (cap.held(), cap.waiting()), (4, 2))?;
    cap.ask(key(9), 1_000, NOW);
    same("the grants with the cap full", grants(&mut cap), vec![])
}

fn the_busiest_ask_is_granted_first() -> Result<(), String> {
    let mut cap = Cap::new(2);
    for (g, w) in [(0, 5), (1, 50), (2, 7), (3, 500), (4, 6)] {
        cap.ask(key(g), w, NOW);
    }
    same("the first two", grants(&mut cap), vec![3, 1])?;
    same("a return", cap.returned(key(3)), true)?;
    same("the next", grants(&mut cap), vec![2])?;
    same("a return", cap.returned(key(1)), true)?;
    same("a return", cap.returned(key(2)), true)?;
    same("the rest", grants(&mut cap), vec![4, 0])
}

fn equal_asks_are_granted_earliest_first() -> Result<(), String> {
    let mut cap = Cap::new(4);
    for g in [5, 2, 9, 1, 7] {
        cap.ask(key(g), 3, NOW);
    }
    cap.ask(Key { resource: 1, group: 0 }, 3, NOW);
    same("the grants", grants(&mut cap), vec![5, 2, 9, 1])?;
    for g in [5, 2, 9, 1] {
        cap.returned(key(g));
    }
    same("the rest", grants(&mut cap), vec![7, 0])
}

/// A group that wrote 1,000 times asks, and waits behind a full cap. A
/// group that wrote 10 times asks 20 s later, when the first's count has
/// halved to 0. The newer ask is the busier one now, so it goes first.
fn an_old_busy_ask_ranks_below_a_new_one_once_its_count_is_less() -> Result<(), String> {
    let mut cap = Cap::new(1);
    cap.ask(key(0), 1, NOW);
    same("the place", grants(&mut cap), vec![0])?;
    cap.ask(key(1), 1_000, NOW);
    cap.ask(key(2), 10, NOW + 20_000);
    same("the return", cap.returned(key(0)), true)?;
    same("the next", grants(&mut cap), vec![2])
}

/// The same, 1,024 ms apart: the first count has halved once, to 500,
/// still more than 10, so the older ask goes first. The ranks compare at
/// any later time as at the second ask: 500 halving and 10 halving keep
/// their order.
fn an_old_ask_ranks_above_a_new_one_while_its_count_is_more() -> Result<(), String> {
    let mut cap = Cap::new(1);
    cap.ask(key(0), 1, NOW);
    same("the place", grants(&mut cap), vec![0])?;
    cap.ask(key(1), 1_000, NOW);
    cap.ask(key(2), 10, NOW + 1_024);
    cap.ask(key(3), 499, NOW + 1_024);
    cap.ask(key(4), 501, NOW + 1_024);
    same("the return", cap.returned(key(0)), true)?;
    same("the next", grants(&mut cap), vec![4])?;
    same("the return", cap.returned(key(4)), true)?;
    same("the next", grants(&mut cap), vec![1])?;
    same("the return", cap.returned(key(1)), true)?;
    same("the next", grants(&mut cap), vec![3])
}

/// An ask with no recent writes ranks below every ask with some, however
/// long before it came; two of them go earliest first.
fn an_ask_with_no_writes_ranks_last_whenever_it_came() -> Result<(), String> {
    let mut cap = Cap::new(1);
    cap.ask(key(0), 1, NOW);
    same("the place", grants(&mut cap), vec![0])?;
    cap.ask(key(1), 1, NOW);
    cap.ask(key(2), 0, NOW + 100_000);
    cap.ask(key(3), 0, NOW + 1);
    cap.ask(key(4), 1, NOW + 60_000);
    for (gave, next) in [(0, 4), (4, 1), (1, 2), (2, 3)] {
        same("the return", cap.returned(key(gave)), true)?;
        same("the next", grants(&mut cap), vec![next])?;
    }
    Ok(())
}

fn a_return_frees_a_place_for_the_next() -> Result<(), String> {
    let mut cap = Cap::new(1);
    cap.ask(key(0), 1, NOW);
    cap.ask(key(1), 1, NOW);
    same("the first", grants(&mut cap), vec![0])?;
    same("none more", grants(&mut cap), vec![])?;
    same("the return", cap.returned(key(0)), true)?;
    same("the next", grants(&mut cap), vec![1])?;
    same("held", cap.held(), 1)
}

fn a_return_of_a_place_not_held_changes_nothing() -> Result<(), String> {
    let mut cap = Cap::new(1);
    cap.ask(key(0), 1, NOW);
    cap.ask(key(1), 1, NOW);
    same("the first", grants(&mut cap), vec![0])?;
    same("a return of a place not held", cap.returned(key(1)), false)?;
    same("a return of another resource's", cap.returned(Key { resource: 8, group: 0 }), false)?;
    same("held", cap.held(), 1)?;
    same("no grant", grants(&mut cap), vec![])?;
    same("the return", cap.returned(key(0)), true)?;
    same("its second return", cap.returned(key(0)), false)?;
    same("held", cap.held(), 0)
}

/// A group closed and opened again, its old ask granted before its
/// withdraw came, asks twice: each grant comes back as a return, the
/// second at once.
fn an_ask_made_twice_costs_one_place_for_one_hand_off() -> Result<(), String> {
    let mut cap = Cap::new(4);
    let mut p = waiting()?;
    cap.ask(key(0), 0, NOW);
    same("the old grant", grants(&mut cap), vec![0])?;
    same("the old copy closed", p.close(), Some(PullOut::Withdraw))?;
    same("its withdraw, after the grant", cap.withdrawn(key(0)), false)?;
    let mut p = waiting()?;
    cap.ask(key(0), 0, NOW);
    same("the new grant", grants(&mut cap), vec![0])?;
    same("the first", p.granted(&wants(NOW + 1)), PullOut::Transfer { to: peer(A) })?;
    same("the second", p.granted(&wants(NOW + 1)), PullOut::Return)?;
    same("the return", cap.returned(key(0)), true)?;
    same("held", cap.held(), 1)
}

/// A copy closed while its ask waits withdraws it: the busier dead ask
/// is not granted, and the live one takes the next place.
fn a_closed_copys_waiting_ask_is_withdrawn() -> Result<(), String> {
    let mut cap = Cap::new(1);
    cap.ask(key(0), 1, NOW);
    same("the place", grants(&mut cap), vec![0])?;
    let mut p = waiting()?;
    cap.ask(key(1), 1_000, NOW);
    cap.ask(key(2), 10, NOW);
    same("the copy closed", p.close(), Some(PullOut::Withdraw))?;
    same("the withdraw", cap.withdrawn(key(1)), true)?;
    same("waiting", cap.waiting(), 1)?;
    same("the return", cap.returned(key(0)), true)?;
    same("the next", grants(&mut cap), vec![2])?;
    same("held", cap.held(), 1)
}

/// A withdraw that finds no ask of its group waiting, as its ask was
/// granted first, changes nothing: the grant comes back as a return.
fn a_withdraw_after_the_grant_changes_nothing() -> Result<(), String> {
    let mut cap = Cap::new(2);
    cap.ask(key(0), 1, NOW);
    cap.ask(key(1), 1, NOW);
    cap.ask(key(2), 1, NOW);
    same("the places", grants(&mut cap), vec![0, 1])?;
    same("a withdraw of a granted ask", cap.withdrawn(key(0)), false)?;
    same("a withdraw of another resource's", cap.withdrawn(Key { resource: 8, group: 2 }), false)?;
    same("held and waiting", (cap.held(), cap.waiting()), (2, 1))?;
    same("the return", cap.returned(key(0)), true)?;
    same("the next", grants(&mut cap), vec![2])
}

// Drawn runs, and the whole hand-back of ten groups.

fn ten_groups_are_handed_back_four_at_a_time_busiest_first() -> Result<(), String> {
    pulls::ten_groups()
}

fn the_caps_properties_hold_on_drawn_runs_of_a_members_threads() -> Result<(), String> {
    pulls::hold(&[21, 22, 23], 300, 200, 20)
}

fn the_step_with_asks_and_hints_follows_the_pages_model() -> Result<(), String> {
    let mut seen: BTreeMap<String, u64> = BTreeMap::new();
    for seed in [31u64, 32, 33] {
        let mut d = Draw(seed);
        for k in 0..2_000 {
            let w = d.back_world();
            let want = model(&w);
            let got = step(&w);
            if got != want {
                return Err(format!("seed {seed}, world {k}: got {got:?}, the model {want:?}: {w:?}"));
            }
            let kind = match got {
                Got::Transfer(_, true) => "hand-back",
                Got::Transfer(_, false) => "transfer",
                Got::Hint(_) => "hint",
                _ => "other",
            };
            *seen.entry(kind.to_string()).or_default() += 1;
        }
    }
    let few = ["hand-back", "transfer", "hint"].into_iter().find(|k| seen.get(*k).copied().unwrap_or(0) < 50);
    hold(few.is_none(), &format!("{few:?} came up fewer than 50 times: {seen:?}"))
}

fn the_hand_backs_safety_properties_hold_on_drawn_runs() -> Result<(), String> {
    props::hold(&[41, 42, 43], 1_000, 40, 10, true)
}

/// A step at rest on a world with the hand-back's facts gives nothing
/// later too, ticked or stepped in full.
fn a_step_with_asks_and_hints_at_rest_stays_at_rest() -> Result<(), String> {
    let mut rested = 0;
    for seed in [44u64, 45] {
        let mut d = Draw(seed);
        for k in 0..2_000 {
            let w = d.back_world();
            let mut b = w.build();
            if b.step(NOW) != Got::Rest {
                continue;
            }
            rested += 1;
            for later in [1, ANSWER + 1, AGAIN, WON, EVICT / 2] {
                let tick = b.tick(NOW + later);
                let mut again = w.build();
                let full = again.step(NOW + later);
                if tick != Got::Rest || !matches!(full, Got::Rest | Got::Wait) {
                    return Err(format!(
                        "seed {seed}, world {k}: at rest, then a tick {tick:?} and a step {full:?} {later} ms later: {w:?}"
                    ));
                }
            }
        }
    }
    hold(rested > 200, &format!("only {rested} drawn worlds at rest"))
}
