//! The rows of quiet groups, each named for what it holds. The ids that
//! turn a row red when switched off are named in `tests/quiet_plants.rs`.

use kernel::quiet::{Facts, Fx, State, NEVER};
use wire::num::ix64;
use wire::raft_heal::Quiet as Said;

use super::three::{self, World, DEAF, E as TICKS_E};
use super::*;

/// Every row, by name.
pub const ROWS: &[(&str, Row)] = &[
    ("a_leader_goes_quiet_after_two_idle_ticks", a_leader_goes_quiet_after_two_idle_ticks),
    ("something_in_flight_keeps_the_leader_awake", something_in_flight_keeps_the_leader_awake),
    ("a_log_not_all_committed_keeps_the_leader_awake", a_log_not_all_committed_keeps_the_leader_awake),
    ("a_write_starts_the_idle_ticks_again", a_write_starts_the_idle_ticks_again),
    ("a_heard_voter_below_the_commit_keeps_the_leader_awake", a_heard_voter_below_the_commit_keeps_the_leader_awake),
    ("a_silent_voter_below_the_commit_does_not", a_silent_voter_below_the_commit_does_not),
    ("a_voter_never_reached_is_not_heard", a_voter_never_reached_is_not_heard),
    ("a_leader_that_hears_no_majority_stays_awake", a_leader_that_hears_no_majority_stays_awake),
    ("five_voters_go_quiet_only_with_two_heard", five_voters_go_quiet_only_with_two_heard),
    ("two_voters_go_quiet_only_with_the_other_heard", two_voters_go_quiet_only_with_the_other_heard),
    ("four_voters_go_quiet_only_with_two_others_heard", four_voters_go_quiet_only_with_two_others_heard),
    ("a_follower_never_goes_quiet_by_its_ticks", a_follower_never_goes_quiet_by_its_ticks),
    ("a_lone_voter_goes_quiet_and_needs_no_look", a_lone_voter_goes_quiet_and_needs_no_look),
    (
        "a_quiet_leader_looks_again_when_its_majority_could_fall",
        a_quiet_leader_looks_again_when_its_majority_could_fall,
    ),
    ("a_quiet_copys_tick_changes_nothing", a_quiet_copys_tick_changes_nothing),
    ("an_awake_copy_needs_no_look", an_awake_copy_needs_no_look),
    ("a_follower_that_holds_i_goes_quiet", a_follower_that_holds_i_goes_quiet),
    ("a_follower_whose_leader_is_unheard_looks_at_once", a_follower_whose_leader_is_unheard_looks_at_once),
    ("a_follower_going_quiet_hears_its_leader_once_more", a_follower_going_quiet_hears_its_leader_once_more),
    ("a_follower_below_i_asks_the_leader_to_wake", a_follower_below_i_asks_the_leader_to_wake),
    ("quiet_at_from_another_than_the_leader_is_dropped", quiet_at_from_another_than_the_leader_is_dropped),
    ("a_quiet_leader_asked_to_wake_wakes", a_quiet_leader_asked_to_wake_wakes),
    ("a_wake_at_a_follower_is_dropped", a_wake_at_a_follower_is_dropped),
    ("a_woken_leader_answers_for_each_voter_heard_alone", a_woken_leader_answers_for_each_voter_heard_alone),
    ("a_wake_starts_the_two_idle_ticks_again", a_wake_starts_the_two_idle_ticks_again),
    ("a_write_wakes_a_quiet_leader", a_write_wakes_a_quiet_leader),
    ("a_write_wakes_a_quiet_follower", a_write_wakes_a_quiet_follower),
    (
        "a_follower_whose_leader_is_silent_wakes_and_asks_a_wake",
        a_follower_whose_leader_is_silent_wakes_and_asks_a_wake,
    ),
    (
        "a_follower_that_hears_its_leader_stays_quiet_and_looks_later",
        a_follower_that_hears_its_leader_stays_quiet_and_looks_later,
    ),
    ("silence_of_election_ms_is_not_heard", silence_of_election_ms_is_not_heard),
    ("a_quiet_copy_asked_for_a_vote_wakes", a_quiet_copy_asked_for_a_vote_wakes),
    (
        "a_quiet_follower_asked_for_a_vote_asks_its_leader_to_wake",
        a_quiet_follower_asked_for_a_vote_asks_its_leader_to_wake,
    ),
    ("a_quiet_leader_that_hears_no_majority_wakes", a_quiet_leader_that_hears_no_majority_wakes),
    ("a_quiet_leader_with_a_majority_heard_stays_quiet", a_quiet_leader_with_a_majority_heard_stays_quiet),
    ("ping_times_not_one_a_voter_hear_no_voter", ping_times_not_one_a_voter_hear_no_voter),
    ("a_voter_heard_again_gets_one_made_up_answer", a_voter_heard_again_gets_one_made_up_answer),
    ("a_quiet_copy_whose_raft_sends_wakes", a_quiet_copy_whose_raft_sends_wakes),
    ("a_link_back_sends_the_log_end", a_link_back_sends_the_log_end),
    ("a_leader_told_another_log_end_wakes", a_leader_told_another_log_end_wakes),
    ("a_leader_told_its_own_log_end_stays_quiet", a_leader_told_its_own_log_end_stays_quiet),
    ("a_follower_told_a_log_end_does_nothing", a_follower_told_a_log_end_does_nothing),
    ("a_frame_from_the_leader_wakes_a_quiet_follower", a_frame_from_the_leader_wakes_a_quiet_follower),
    ("a_frame_from_an_older_leader_leaves_a_quiet_copy_quiet", a_frame_from_an_older_leader_leaves_a_quiet_copy_quiet),
    ("a_quiet_follower_takes_a_config_change", a_quiet_follower_takes_a_config_change),
    ("a_quiet_leader_whose_voters_change_counts_again", a_quiet_leader_whose_voters_change_counts_again),
    ("the_state_says_since_when", the_state_says_since_when),
    ("each_list_not_one_a_voter_is_counted", each_list_not_one_a_voter_is_counted),
    ("three_voters_go_quiet_and_send_nothing", three_voters_go_quiet_and_send_nothing),
    ("a_write_to_a_quiet_group_commits_and_it_goes_quiet", a_write_to_a_quiet_group_commits_and_it_goes_quiet),
    ("a_copy_that_missed_quiet_at_is_not_left_standing", a_copy_that_missed_quiet_at_is_not_left_standing),
    ("a_quiet_leader_cut_off_steps_down_in_time", a_quiet_leader_cut_off_steps_down_in_time),
    ("a_follower_back_behind_a_quiet_leader_catches_up", a_follower_back_behind_a_quiet_leader_catches_up),
    ("a_crashed_quiet_leader_is_replaced", a_crashed_quiet_leader_is_replaced),
    ("a_cut_link_moves_no_leader_and_leaves_none_stale", a_cut_link_moves_no_leader_and_leaves_none_stale),
    ("a_write_round_a_loop_of_forwards_is_named", a_write_round_a_loop_of_forwards_is_named),
    ("no_drawn_seed_leaves_the_group_stuck", no_drawn_seed_leaves_the_group_stuck),
    ("no_drawn_seed_leaves_a_leader_deaf", no_drawn_seed_leaves_a_leader_deaf),
    ("no_drawn_seed_stands_against_a_known_leader", no_drawn_seed_stands_against_a_known_leader),
];

/// The voters' pings and matches the leader rows tick with.
const BOTH: [u64; 2] = [AT, AT];

// Going quiet (`quiet-groups.1` to `.3`).

fn a_leader_goes_quiet_after_two_idle_ticks() -> Result<(), String> {
    let (mut q, mut fx) = copy(ME, &[B, C]);
    let f = leads(AT, &BOTH);
    q.tick(T0 - 50, &f, &pinged(T0 - 50), &mut fx);
    awake(&q, "after one idle tick")?;
    same("what one idle tick gave", &fx, &Fx::new())?;
    q.tick(T0, &f, &pinged(T0), &mut fx);
    asleep(&q, "after two idle ticks")?;
    hold(fx.slept, "going quiet did not say slept")?;
    same("the state", q.state(), State::Quiet { since: T0, at: AT, leader: ME })?;
    same("the QUIETs", fx.sends, vec![(B, Said::At(AT)), (C, Said::At(AT))])
}

fn something_in_flight_keeps_the_leader_awake() -> Result<(), String> {
    let (mut q, mut fx) = copy(ME, &[B, C]);
    let busy = Facts { busy: true, ..leads(AT, &BOTH) };
    for t in 0..4 {
        q.tick(T0 + t * 50, &busy, &pinged(T0 + t * 50), &mut fx);
        awake(&q, "a tick with a read index in flight")?;
    }
    same("what busy ticks gave", &fx, &Fx::new())?;
    q.tick(T0 + 200, &leads(AT, &BOTH), &pinged(T0 + 200), &mut fx);
    asleep(&q, "the first tick with nothing in flight, two idle ticks on")
}

fn a_log_not_all_committed_keeps_the_leader_awake() -> Result<(), String> {
    let (mut q, mut fx) = copy(ME, &[B, C]);
    let behind = Facts { commit: AT - 1, ..leads(AT, &BOTH) };
    for t in 0..4 {
        q.tick(T0 + t * 50, &behind, &pinged(T0 + t * 50), &mut fx);
        awake(&q, "a tick with its last entry not committed")?;
    }
    q.tick(T0 + 200, &leads(AT, &BOTH), &pinged(T0 + 200), &mut fx);
    asleep(&q, "the first tick with its log all committed")
}

fn a_write_starts_the_idle_ticks_again() -> Result<(), String> {
    let (mut q, mut fx) = copy(ME, &[B, C]);
    let f = leads(AT, &BOTH);
    q.tick(T0, &f, &pinged(T0), &mut fx);
    q.write(T0 + 20, &pinged(T0), &mut fx);
    q.tick(T0 + 50, &f, &pinged(T0 + 50), &mut fx);
    awake(&q, "one idle tick after a write")?;
    q.tick(T0 + 100, &f, &pinged(T0 + 100), &mut fx);
    asleep(&q, "two idle ticks after a write")
}

fn a_heard_voter_below_the_commit_keeps_the_leader_awake() -> Result<(), String> {
    let (mut q, mut fx) = copy(ME, &[B, C]);
    let f = leads(AT, &[AT, AT - 1]);
    for t in 0..4 {
        q.tick(T0 + t * 50, &f, &pinged(T0 + t * 50), &mut fx);
        awake(&q, "a heard voter's match below the commit")?;
    }
    Ok(())
}

fn a_silent_voter_below_the_commit_does_not() -> Result<(), String> {
    let (mut q, mut fx) = copy(ME, &[B, C]);
    let f = leads(AT, &[AT, 3]);
    let pings = [Some(T0), Some(T0 - E - 100)];
    q.tick(T0, &f, &pings, &mut fx);
    q.tick(T0 + 50, &f, &pings, &mut fx);
    asleep(&q, "a silent voter's match below the commit")?;
    same("the QUIETs, to every voter", fx.sends, vec![(B, Said::At(AT)), (C, Said::At(AT))])
}

fn a_voter_never_reached_is_not_heard() -> Result<(), String> {
    let (mut q, mut fx) = copy(ME, &[B, C]);
    let f = leads(AT, &[AT, 0]);
    let pings = [Some(T0), None];
    q.tick(T0, &f, &pings, &mut fx);
    q.tick(T0 + 50, &f, &pings, &mut fx);
    asleep(&q, "a voter never reached, its match 0")
}

fn a_leader_that_hears_no_majority_stays_awake() -> Result<(), String> {
    let (mut q, mut fx) = copy(ME, &[B, C]);
    let f = leads(AT, &BOTH);
    for t in 0..4 {
        let now = T0 + t * 50;
        q.tick(now, &f, &[None, Some(now - E)], &mut fx);
        awake(&q, "no other voter heard")?;
    }
    same("what it gave", &fx, &Fx::new())
}

fn five_voters_go_quiet_only_with_two_heard() -> Result<(), String> {
    let (mut q, mut fx) = copy(ME, &[B, C, D, F]);
    let f = leads(AT, &[AT; 4]);
    for t in 0..3 {
        q.tick(T0 + t * 50, &f, &[Some(T0), None, None, Some(T0 - E)], &mut fx);
        awake(&q, "one of four other voters heard")?;
    }
    q.tick(T0 + 150, &f, &[Some(T0), None, Some(T0 + 100), None], &mut fx);
    asleep(&q, "two of four other voters heard")?;
    let want: Vec<_> = [B, C, D, F].iter().map(|&v| (v, Said::At(AT))).collect();
    same("the QUIETs", fx.sends, want)
}

/// Two voters: the other must be heard, a majority of one.
fn two_voters_go_quiet_only_with_the_other_heard() -> Result<(), String> {
    let (mut q, mut fx) = copy(ME, &[B]);
    let f = leads(AT, &[AT]);
    for t in 0..4 {
        q.tick(T0 + t * 50, &f, &[None], &mut fx);
        awake(&q, "two voters, the other never reached")?;
        q.tick(T0 + t * 50, &f, &[Some(T0 - E)], &mut fx);
        awake(&q, "two voters, the other silent for election.ms")?;
    }
    same("what it gave", &fx, &Fx::new())?;
    q.tick(T0 + 200, &f, &[Some(T0 + 150)], &mut fx);
    asleep(&q, "two voters, the other heard")?;
    same("its next look: the other's ping plus election.ms", q.due(), T0 + 150 + E)?;
    same("the QUIETs", fx.sends, vec![(B, Said::At(AT))])
}

/// Four voters: two of the three others must be heard.
fn four_voters_go_quiet_only_with_two_others_heard() -> Result<(), String> {
    let (mut q, mut fx) = copy(ME, &[B, C, D]);
    let f = leads(AT, &[AT; 3]);
    for t in 0..3 {
        q.tick(T0 + t * 50, &f, &[Some(T0), None, Some(T0 - E)], &mut fx);
        awake(&q, "one of three other voters heard")?;
    }
    q.tick(T0 + 150, &f, &[Some(T0), None, Some(T0 + 100)], &mut fx);
    asleep(&q, "two of three other voters heard")?;
    same("its next look: when the older of the two goes silent", q.due(), T0 + E)?;
    q.look(T0 + E, &[Some(T0), None, Some(T0 + 100)], &mut fx);
    awake(&q, "a quiet leader of four voters down to one other heard")
}

fn a_follower_never_goes_quiet_by_its_ticks() -> Result<(), String> {
    let (mut q, mut fx) = copy(ME, &[B, C]);
    let f = Facts { matches: &BOTH, ..follows(B, AT) };
    for t in 0..6 {
        q.tick(T0 + t * 50, &f, &pinged(T0 + t * 50), &mut fx);
        awake(&q, "a follower's tick")?;
    }
    same("what its ticks gave", &fx, &Fx::new())
}

fn a_lone_voter_goes_quiet_and_needs_no_look() -> Result<(), String> {
    let (mut q, mut fx) = copy(ME, &[]);
    let f = leads(AT, &[]);
    q.tick(T0, &f, &[], &mut fx);
    q.tick(T0 + 50, &f, &[], &mut fx);
    asleep(&q, "a lone voter after two idle ticks")?;
    same("its next look", q.due(), NEVER)?;
    same("its QUIETs", fx.sends, vec![])
}

fn a_quiet_leader_looks_again_when_its_majority_could_fall() -> Result<(), String> {
    let (q, _) = quiet_leader(&[Some(T0 - 100), Some(T0 - 300)])?;
    same("three voters: the next look", q.due(), T0 - 100 + E)?;
    let (mut q, mut fx) = copy(ME, &[B, C, D, F]);
    let f = leads(AT, &[AT; 4]);
    let pings = [Some(T0 - 50), Some(T0 - 200), Some(T0 - 100), None];
    q.tick(T0, &f, &pings, &mut fx);
    q.tick(T0, &f, &pings, &mut fx);
    asleep(&q, "five voters, three others heard")?;
    same("five voters: the next look, when the second most recent goes silent", q.due(), T0 - 100 + E)
}

fn a_quiet_copys_tick_changes_nothing() -> Result<(), String> {
    let (mut q, mut fx) = quiet_leader(&pinged(T0))?;
    let before = q.clone();
    q.tick(T0 + 50, &leads(AT, &BOTH), &pinged(T0 + 50), &mut fx);
    same("the copy", &q, &before)?;
    same("what it gave", &fx, &Fx::new())
}

fn an_awake_copy_needs_no_look() -> Result<(), String> {
    let (mut q, mut fx) = copy(ME, &[B, C]);
    same("a new copy's next look", q.due(), NEVER)?;
    let before = q.clone();
    q.look(T0, &pinged(T0), &mut fx);
    same("an awake copy looked at", &q, &before)?;
    same("what the look gave", &fx, &Fx::new())?;
    let (mut q, mut fx) = quiet_leader(&pinged(T0))?;
    q.write(T0 + 10, &pinged(T0), &mut fx);
    same("a woken copy's next look", q.due(), NEVER)
}

// A follower told "quiet at i" (`quiet-groups.4`).

fn a_follower_that_holds_i_goes_quiet() -> Result<(), String> {
    let (mut q, mut fx) = copy(ME, &[B, C]);
    q.take(T0, &said(B, TERM, Said::At(AT)), &follows(B, AT), &[Some(T0 - 30), Some(T0)], &mut fx);
    asleep(&q, "a follower that holds i")?;
    hold(fx.slept, "going quiet did not say slept")?;
    same("the state", q.state(), State::Quiet { since: T0, at: AT, leader: B })?;
    same("its next look: its leader's ping plus election.ms", q.due(), T0 - 30 + E)?;
    same("its QUIETs", fx.sends, vec![])
}

/// A follower that holds i goes quiet even when its leader's ping is old,
/// as the model's hold reads no ping; but its look is due at once, and
/// that look wakes it and asks the leader to wake (`quiet-groups.6`).
fn a_follower_whose_leader_is_unheard_looks_at_once() -> Result<(), String> {
    let (mut q, mut fx) = copy(ME, &[B, C]);
    q.take(T0, &said(B, TERM, Said::At(AT)), &follows(B, AT), &[Some(T0 - 2 * E), Some(T0)], &mut fx);
    asleep(&q, "a follower that holds i, its leader unheard")?;
    same("its next look: at once", q.due(), T0)?;
    fx.clear();
    q.look(T0, &[Some(T0 - 2 * E), Some(T0)], &mut fx);
    awake(&q, "the look of a follower whose leader is unheard")?;
    same("its QUIETs", fx.sends, vec![(B, Said::Wake)])
}

fn a_follower_going_quiet_hears_its_leader_once_more() -> Result<(), String> {
    let (mut q, mut fx) = copy(ME, &[B, C]);
    q.take(T0, &said(B, TERM, Said::At(AT)), &follows(B, AT + 2), &pinged(T0), &mut fx);
    asleep(&q, "a follower that holds i and more")?;
    same("the made-up heartbeat: its leader, at its term", fx.heartbeat, Some((B, TERM)))
}

fn a_follower_below_i_asks_the_leader_to_wake() -> Result<(), String> {
    let (mut q, mut fx) = copy(ME, &[B, C]);
    q.take(T0, &said(B, TERM, Said::At(AT)), &follows(B, AT - 1), &pinged(T0), &mut fx);
    awake(&q, "a follower below i")?;
    hold(!fx.slept && fx.heartbeat.is_none(), "a follower below i went quiet")?;
    same("its QUIETs", fx.sends, vec![(B, Said::Wake)])
}

fn quiet_at_from_another_than_the_leader_is_dropped() -> Result<(), String> {
    for (from, term) in [(C, TERM), (B, TERM - 1), (B, TERM + 1), (ME, TERM)] {
        let (mut q, mut fx) = copy(ME, &[B, C]);
        q.take(T0, &said(from, term, Said::At(AT)), &follows(B, AT), &pinged(T0), &mut fx);
        awake(&q, &format!("\"quiet at\" from {from} at term {term}"))?;
        same(&format!("what \"quiet at\" from {from} at term {term} gave"), &fx, &Fx::new())?;
    }
    Ok(())
}

fn a_quiet_leader_asked_to_wake_wakes() -> Result<(), String> {
    let (mut q, mut fx) = quiet_leader(&pinged(T0))?;
    let now = T0 + 100;
    q.take(now, &said(B, TERM, Said::Wake), &leads(AT, &BOTH), &pinged(now), &mut fx);
    awake(&q, "a quiet leader asked to wake")?;
    hold(fx.woke, "the wake did not say woke")?;
    same("the state", q.state(), State::Awake { since: now })?;
    same("its next look", q.due(), NEVER)?;
    same("its made-up answers", fx.answers, vec![B, C])
}

fn a_wake_at_a_follower_is_dropped() -> Result<(), String> {
    let (mut q, mut fx) = quiet_follower()?;
    q.take(T0 + 10, &said(C, TERM, Said::Wake), &follows(B, AT), &pinged(T0 + 10), &mut fx);
    asleep(&q, "a quiet follower asked to wake")?;
    same("what it gave", &fx, &Fx::new())
}

fn a_woken_leader_answers_for_each_voter_heard_alone() -> Result<(), String> {
    let (mut q, mut fx) = quiet_leader(&pinged(T0))?;
    let now = T0 + 100;
    q.write(now, &[Some(now), Some(now - E)], &mut fx);
    awake(&q, "a quiet leader written to")?;
    same("its made-up answers: the voters heard", fx.answers, vec![B])
}

fn a_wake_starts_the_two_idle_ticks_again() -> Result<(), String> {
    type Wake = fn(&mut Quiet, u64, &mut Fx);
    let wakes: [(&str, Wake); 3] = [
        ("a wake taken", |q, now, fx| q.take(now, &said(B, TERM, Said::Wake), &leads(AT, &BOTH), &pinged(now), fx)),
        ("a vote asked", |q, now, fx| q.asked(now, &pinged(now), fx)),
        ("its Raft sending", |q, now, fx| q.sends(now, &pinged(now), fx)),
    ];
    for (what, wake) in wakes {
        let (mut q, mut fx) = quiet_leader(&pinged(T0))?;
        wake(&mut q, T0 + 100, &mut fx);
        awake(&q, what)?;
        q.tick(T0 + 150, &leads(AT, &BOTH), &pinged(T0 + 150), &mut fx);
        awake(&q, &format!("one idle tick after {what}"))?;
        q.tick(T0 + 200, &leads(AT, &BOTH), &pinged(T0 + 200), &mut fx);
        asleep(&q, &format!("two idle ticks after {what}"))?;
    }
    Ok(())
}

// Writes (`quiet-groups.5`).

fn a_write_wakes_a_quiet_leader() -> Result<(), String> {
    let (mut q, mut fx) = quiet_leader(&pinged(T0))?;
    q.write(T0 + 100, &pinged(T0 + 100), &mut fx);
    awake(&q, "a quiet leader written to")?;
    hold(fx.woke, "the write did not say woke")?;
    same("its made-up answers", fx.answers, vec![B, C])
}

fn a_write_wakes_a_quiet_follower() -> Result<(), String> {
    let (mut q, mut fx) = quiet_follower()?;
    q.write(T0 + 100, &pinged(T0 + 100), &mut fx);
    awake(&q, "a quiet follower written to")?;
    hold(fx.woke, "the write did not say woke")?;
    same("a follower's made-up answers", fx.answers, vec![])
}

// A silent leader (`quiet-groups.6`) and a vote asked (fix 1).

fn a_follower_whose_leader_is_silent_wakes_and_asks_a_wake() -> Result<(), String> {
    let (mut q, mut fx) = quiet_follower()?;
    same("its next look", q.due(), T0 + E)?;
    q.look(T0 + E, &[Some(T0), Some(T0 + E)], &mut fx);
    awake(&q, "a follower whose leader was silent for election.ms")?;
    hold(fx.woke, "the look did not say woke")?;
    same("its QUIETs", fx.sends, vec![(B, Said::Wake)])
}

fn a_follower_that_hears_its_leader_stays_quiet_and_looks_later() -> Result<(), String> {
    let (mut q, mut fx) = quiet_follower()?;
    q.look(T0 + E, &[Some(T0 + E - 50), Some(T0)], &mut fx);
    asleep(&q, "a follower that heard its leader 50 ms ago")?;
    same("its next look", q.due(), T0 + 2 * E - 50)?;
    same("what the look gave", &fx, &Fx::new())
}

fn silence_of_election_ms_is_not_heard() -> Result<(), String> {
    let (mut q, mut fx) = quiet_follower()?;
    q.look(T0 + E - 1, &pinged(T0), &mut fx);
    asleep(&q, "a follower whose leader was silent for election.ms less 1")?;
    q.look(T0 + E, &pinged(T0), &mut fx);
    awake(&q, "a follower whose leader was silent for election.ms")?;
    let (mut q, mut fx) = quiet_leader(&pinged(T0))?;
    q.look(T0 + E - 1, &pinged(T0), &mut fx);
    asleep(&q, "a leader whose voters were silent for election.ms less 1")?;
    q.look(T0 + E, &pinged(T0), &mut fx);
    awake(&q, "a leader whose voters were silent for election.ms")
}

fn a_quiet_copy_asked_for_a_vote_wakes() -> Result<(), String> {
    let (mut q, mut fx) = quiet_follower()?;
    q.asked(T0 + 10, &pinged(T0 + 10), &mut fx);
    awake(&q, "a quiet follower asked for a vote")?;
    hold(fx.woke, "the vote did not say woke")?;
    let (mut q, mut fx) = quiet_leader(&pinged(T0))?;
    q.asked(T0 + 10, &pinged(T0 + 10), &mut fx);
    awake(&q, "a quiet leader asked for a vote")?;
    same("its made-up answers", fx.answers, vec![B, C])
}

/// A quiet follower asked for a vote also asks its leader to wake, so a
/// leader cut off from the copy that stands, and from it alone, wakes and
/// heartbeats the others; a quiet leader asked sends no wake.
fn a_quiet_follower_asked_for_a_vote_asks_its_leader_to_wake() -> Result<(), String> {
    let (mut q, mut fx) = quiet_follower()?;
    q.asked(T0 + 10, &pinged(T0 + 10), &mut fx);
    awake(&q, "a quiet follower asked for a vote")?;
    same("its QUIETs", fx.sends, vec![(B, Said::Wake)])?;
    let (mut q, mut fx) = quiet_leader(&pinged(T0))?;
    q.asked(T0 + 10, &pinged(T0 + 10), &mut fx);
    same("a quiet leader's QUIETs", fx.sends, vec![])?;
    let (mut q, mut fx) = copy(ME, &[B, C]);
    q.asked(T0 + 10, &pinged(T0 + 10), &mut fx);
    same("what an awake copy asked gave", &fx, &Fx::new())
}

// A deaf leader (fix 3, `raft-prevote-checkquorum.7`).

fn a_quiet_leader_that_hears_no_majority_wakes() -> Result<(), String> {
    let (mut q, mut fx) = quiet_leader(&pinged(T0))?;
    same("its next look", q.due(), T0 + E)?;
    q.look(T0 + E, &pinged(T0), &mut fx);
    awake(&q, "a quiet leader whose voters were silent for election.ms")?;
    hold(fx.woke, "the look did not say woke")?;
    same("its made-up answers", fx.answers, vec![])
}

fn a_quiet_leader_with_a_majority_heard_stays_quiet() -> Result<(), String> {
    let (mut q, mut fx) = quiet_leader(&pinged(T0))?;
    q.look(T0 + E, &[Some(T0 + E - 20), Some(T0)], &mut fx);
    asleep(&q, "a quiet leader that heard one voter 20 ms ago")?;
    same("its next look", q.due(), T0 + 2 * E - 20)?;
    same("what the look gave", &fx, &Fx::new())
}

/// Ping times are one a voter, in the voters' order; a list of another
/// length is Node's mistake, and hears no voter, so the copy stays awake
/// or wakes and never goes quiet on it.
fn ping_times_not_one_a_voter_hear_no_voter() -> Result<(), String> {
    let (mut q, mut fx) = copy(ME, &[B, C]);
    let f = leads(AT, &BOTH);
    for t in 0..3 {
        let now = T0 + t * 50;
        q.tick(now, &f, &[Some(now)], &mut fx);
        awake(&q, "a leader given one ping time for two voters")?;
        q.tick(now, &f, &[Some(now); 3], &mut fx);
        awake(&q, "a leader given three ping times for two voters")?;
    }
    same("what it gave", &fx, &Fx::new())?;
    let (mut q, mut fx) = quiet_leader(&pinged(T0))?;
    q.look(T0 + 100, &[Some(T0 + 100)], &mut fx);
    awake(&q, "a quiet leader given one ping time for two voters")?;
    same("its made-up answers", &fx.answers, &vec![])?;
    let (mut q, mut fx) = quiet_follower()?;
    q.look(T0 + 100, &[Some(T0 + 100)], &mut fx);
    awake(&q, "a quiet follower given one ping time for two voters")?;
    same("its QUIETs", fx.sends, vec![(B, Said::Wake)])
}

fn a_voter_heard_again_gets_one_made_up_answer() -> Result<(), String> {
    let (mut q, mut fx) = quiet_leader(&[Some(T0), None])?;
    q.look(T0 + 300, &[Some(T0 + 300), Some(T0 + 290)], &mut fx);
    asleep(&q, "a quiet leader that hears a voter again")?;
    same("its made-up answers at the look", &fx.answers, &vec![C])?;
    fx.clear();
    q.look(T0 + 400, &[Some(T0 + 400), Some(T0 + 390)], &mut fx);
    same("its made-up answers at the next look", &fx, &Fx::new())?;
    q.look(T0 + 390 + E, &[Some(T0 + 400 + E - 10), Some(T0 + 390)], &mut fx);
    same("its made-up answers once C fell silent", &fx, &Fx::new())?;
    q.look(T0 + 2 * E, &pinged(T0 + 2 * E), &mut fx);
    same("its made-up answers once C was heard again", fx.answers, vec![C])
}

// A quiet copy's Raft sends (fix 5).

fn a_quiet_copy_whose_raft_sends_wakes() -> Result<(), String> {
    let (mut q, mut fx) = quiet_leader(&pinged(T0))?;
    q.sends(T0 + 100, &pinged(T0 + 100), &mut fx);
    awake(&q, "a quiet leader whose Raft sent")?;
    hold(fx.woke, "the send did not say woke")?;
    same("its made-up answers", fx.answers, vec![B, C])?;
    let (mut q, mut fx) = quiet_follower()?;
    q.sends(T0 + 100, &pinged(T0 + 100), &mut fx);
    awake(&q, "a quiet follower whose Raft sent")
}

// A link back (`quiet-groups.7`).

fn a_link_back_sends_the_log_end() -> Result<(), String> {
    let (q, mut fx) = copy(ME, &[B, C]);
    let f = Facts { last: 12, last_term: 2, ..follows(B, 12) };
    q.back(C, &f, &mut fx);
    same("its QUIETs", fx.sends, vec![(C, Said::End { index: 12, term: 2 })])
}

fn a_leader_told_another_log_end_wakes() -> Result<(), String> {
    for (index, term) in [(AT - 1, TERM), (AT, TERM - 1), (AT + 1, TERM)] {
        let (mut q, mut fx) = quiet_leader(&pinged(T0))?;
        q.take(T0 + 10, &said(C, TERM, Said::End { index, term }), &leads(AT, &BOTH), &pinged(T0 + 10), &mut fx);
        awake(&q, &format!("a quiet leader told a log end at {index} of term {term}"))?;
    }
    Ok(())
}

fn a_leader_told_its_own_log_end_stays_quiet() -> Result<(), String> {
    let (mut q, mut fx) = quiet_leader(&pinged(T0))?;
    let end = Said::End { index: AT, term: TERM };
    q.take(T0 + 10, &said(C, TERM, end), &leads(AT, &BOTH), &pinged(T0 + 10), &mut fx);
    asleep(&q, "a quiet leader told its own log end")?;
    same("what it gave", &fx, &Fx::new())
}

fn a_follower_told_a_log_end_does_nothing() -> Result<(), String> {
    let (mut q, mut fx) = quiet_follower()?;
    q.take(T0 + 10, &said(C, 1, Said::End { index: 1, term: 1 }), &follows(B, AT), &pinged(T0 + 10), &mut fx);
    asleep(&q, "a quiet follower told a log end")?;
    same("what it gave", &fx, &Fx::new())
}

// A frame from the leader.

fn a_frame_from_the_leader_wakes_a_quiet_follower() -> Result<(), String> {
    let (mut q, mut fx) = quiet_follower()?;
    q.led(T0 + 10, TERM, &follows(B, AT), &pinged(T0 + 10), &mut fx);
    awake(&q, "a quiet follower sent an append")?;
    hold(fx.woke, "the frame did not say woke")?;
    same("a follower's made-up answers", fx.answers, vec![])
}

/// A frame from a leader of an older term leaves a quiet copy quiet: Raft
/// answers it with the newer term, which steps that leader down, as the
/// model's `Rebuff` does; a frame of a newer term wakes it, so its Raft
/// takes the term and follows.
fn a_frame_from_an_older_leader_leaves_a_quiet_copy_quiet() -> Result<(), String> {
    let (mut q, mut fx) = quiet_follower()?;
    q.led(T0 + 10, TERM - 1, &follows(B, AT), &pinged(T0 + 10), &mut fx);
    asleep(&q, "a quiet follower sent a heartbeat from a leader of an older term")?;
    same("what it gave", &fx, &Fx::new())?;
    q.led(T0 + 20, TERM + 1, &follows(B, AT), &pinged(T0 + 20), &mut fx);
    awake(&q, "a quiet follower sent an append from a leader of a newer term")?;
    let (mut q, mut fx) = quiet_leader(&pinged(T0))?;
    q.led(T0 + 10, TERM - 1, &leads(AT, &BOTH), &pinged(T0 + 10), &mut fx);
    asleep(&q, "a quiet leader sent a heartbeat from a leader of an older term")?;
    same("what the quiet leader gave", &fx, &Fx::new())
}

// A config change applied while quiet.

/// A follower may apply a config change while quiet, since its apply can
/// lag the commit its leader's last heartbeat carried: it stays quiet, and
/// looks at once.
fn a_quiet_follower_takes_a_config_change() -> Result<(), String> {
    let (mut q, mut fx) = quiet_follower()?;
    q.voters(&[B, C, D]);
    asleep(&q, "a quiet follower that applied a config change")?;
    hold(q.due() <= T0 + 10, &format!("its next look is not at once: {}", q.due()))?;
    q.look(T0 + 10, &[Some(T0), Some(T0), None], &mut fx);
    asleep(&q, "its look, its leader heard")?;
    same("its next look then", q.due(), T0 + E)?;
    same("what the look gave", &fx, &Fx::new())
}

/// A quiet leader whose voters change works out its majority again: two of
/// four others now, where one of two was enough.
fn a_quiet_leader_whose_voters_change_counts_again() -> Result<(), String> {
    let (mut q, mut fx) = quiet_leader(&pinged(T0))?;
    q.voters(&[B, C, D, F]);
    asleep(&q, "a quiet leader whose voters changed")?;
    hold(q.due() <= T0 + 10, &format!("its next look is not at once: {}", q.due()))?;
    q.look(T0 + 10, &[Some(T0), None, Some(T0), None], &mut fx);
    asleep(&q, "two of four others heard")?;
    same("its made-up answers: the voters heard, none heard before", &fx.answers, &vec![B, D])?;
    fx.clear();
    let (mut q, mut fx) = quiet_leader(&pinged(T0))?;
    q.voters(&[B, C, D, F]);
    q.look(T0 + 10, &[Some(T0), None, None, None], &mut fx);
    awake(&q, "one of four others heard")
}

// Health.

fn the_state_says_since_when() -> Result<(), String> {
    let (q, _) = copy(ME, &[B, C]);
    same("a new copy", q.state(), State::Awake { since: 0 })?;
    let (mut q, mut fx) = quiet_leader(&pinged(T0))?;
    same("gone quiet", q.state(), State::Quiet { since: T0, at: AT, leader: ME })?;
    q.write(T0 + 70, &pinged(T0 + 70), &mut fx);
    same("woken", q.state(), State::Awake { since: T0 + 70 })
}

/// Each input that reads a list of ping times, or a leader's list of
/// matches, not one a voter is counted once for health; an input that
/// reads none, or lists that fit, is not.
fn each_list_not_one_a_voter_is_counted() -> Result<(), String> {
    // A leader reads its lists at its second idle tick, once a tick.
    let (mut q, mut fx) = copy(ME, &[B, C]);
    let f = leads(AT, &BOTH);
    q.tick(T0, &f, &[Some(T0)], &mut fx);
    same("a first idle tick, which reads no list", q.bad_lists(), 0)?;
    q.tick(T0 + 50, &f, &[Some(T0 + 50)], &mut fx);
    same("one short list of pings", q.bad_lists(), 1)?;
    q.tick(T0 + 100, &leads(AT, &[AT]), &pinged(T0 + 100), &mut fx);
    same("then one short list of matches", q.bad_lists(), 2)?;
    awake(&q, "a leader given lists not one a voter")?;
    q.tick(T0 + 150, &f, &pinged(T0 + 150), &mut fx);
    asleep(&q, "the leader given good lists")?;
    same("good lists", q.bad_lists(), 2)?;
    // A quiet leader woken, or looking, reads its pings once.
    let (mut q, mut fx) = quiet_leader(&pinged(T0))?;
    q.write(T0 + 10, &[Some(T0); 3], &mut fx);
    awake(&q, "a quiet leader woken by a write")?;
    same("a quiet leader woken with a long list", q.bad_lists(), 1)?;
    same("its answers", fx.answers.len(), 0)?;
    let (mut q, mut fx) = quiet_leader(&pinged(T0))?;
    q.look(T0 + 10, &[], &mut fx);
    awake(&q, "a quiet leader looking with no ping times")?;
    same("a quiet leader's look with no ping times", q.bad_lists(), 1)?;
    // A follower reads its leader's ping time at "quiet at" and a look.
    let (mut q, mut fx) = copy(ME, &[B, C]);
    q.take(T0, &said(B, TERM, Said::At(AT)), &follows(B, AT), &[Some(T0)], &mut fx);
    same("a follower's \"quiet at\" with a short list", q.bad_lists(), 1)?;
    same("its look", q.due(), T0)?;
    let (mut q, mut fx) = quiet_follower()?;
    q.look(T0 + 100, &[Some(T0 + 100)], &mut fx);
    awake(&q, "a quiet follower given one ping time for two voters")?;
    same("a follower's look with a short list", q.bad_lists(), 1)?;
    // A follower woken reads no list.
    let (mut q, mut fx) = quiet_follower()?;
    q.asked(T0 + 10, &[], &mut fx);
    awake(&q, "a quiet follower asked for a vote")?;
    same("a follower woken, which reads no list", q.bad_lists(), 0)
}

// One group of three voters (`three.rs`).

/// Ticks `w` until its group has settled, at most `three::CALM` ticks.
fn settle(w: &mut World, what: &str) -> Result<(), String> {
    for _ in 0..three::CALM {
        w.tick();
        if let Some(l) = w.looped.first() {
            return Err(format!("{what}: {l}"));
        }
        if w.done() {
            return Ok(());
        }
    }
    Err(format!("{what}: not settled in {} ticks: {}", three::CALM, w.brief()))
}

fn three_voters_go_quiet_and_send_nothing() -> Result<(), String> {
    let mut w = World::new(1);
    settle(&mut w, "three voters from the start")?;
    let sent = w.sent;
    for _ in 0..50 * TICKS_E {
        w.tick();
        hold(w.done(), &format!("left its settled state: {}", w.brief()))?;
    }
    same("frames sent while settled", w.sent, sent)?;
    same("the stands", w.stands, 0)
}

fn a_write_to_a_quiet_group_commits_and_it_goes_quiet() -> Result<(), String> {
    for at in 0..3 {
        let mut w = World::new(2);
        settle(&mut w, "three voters from the start")?;
        let len = w.m[0].log.len();
        w.write(at);
        settle(&mut w, &format!("a write at machine {at}"))?;
        same(&format!("the log after a write at machine {at}"), w.m[0].log.len(), len + 1)?;
        same("the stands", w.stands, 0)?;
    }
    Ok(())
}

fn a_copy_that_missed_quiet_at_is_not_left_standing() -> Result<(), String> {
    for seed in 1..=20 {
        let mut w = World::new(seed);
        w.cut(0, 2);
        for _ in 0..8 * TICKS_E {
            w.tick();
        }
        w.restore(0, 2);
        settle(&mut w, &format!("seed {seed}: a link cut before the quiet and back"))?;
        hold(w.agree(), "committed entries differ")?;
    }
    Ok(())
}

fn a_quiet_leader_cut_off_steps_down_in_time() -> Result<(), String> {
    for seed in 1..=20 {
        let mut w = World::new(seed);
        settle(&mut w, "three voters from the start")?;
        let l = w.leader().ok_or("no leader")?;
        w.isolate(l);
        for _ in 0..6 * TICKS_E {
            w.tick();
        }
        hold(w.deafest <= DEAF, &format!("seed {seed}: a cut-off quiet leader led {} ticks, past {DEAF}", w.deafest))?;
        let others = three::others(l);
        hold(
            others.iter().any(|&o| w.m[o].role == three::Role::Leader),
            &format!("seed {seed}: the two linked copies elected none: {}", w.brief()),
        )?;
        w.heal();
        settle(&mut w, &format!("seed {seed}: the leader's links back"))?;
    }
    Ok(())
}

fn a_follower_back_behind_a_quiet_leader_catches_up() -> Result<(), String> {
    for seed in 1..=20 {
        let mut w = World::new(seed);
        settle(&mut w, "three voters from the start")?;
        let l = w.leader().ok_or("no leader")?;
        let f = three::others(l)[0];
        w.isolate(f);
        w.write(l);
        for _ in 0..4 * TICKS_E {
            w.tick();
        }
        hold(w.m[f].log.len() < w.m[l].log.len(), "the cut-off follower took the write")?;
        w.heal();
        settle(&mut w, &format!("seed {seed}: a follower back behind"))?;
        same("the follower's log", w.m[f].log.len(), w.m[l].log.len())?;
        hold(w.stood.is_empty(), &format!("seed {seed}: {:?}", w.stood))?;
    }
    Ok(())
}

fn a_crashed_quiet_leader_is_replaced() -> Result<(), String> {
    for seed in 1..=20 {
        let mut w = World::new(seed);
        settle(&mut w, "three voters from the start")?;
        let l = w.leader().ok_or("no leader")?;
        w.crash(l);
        let mut led = false;
        for _ in 0..6 * TICKS_E {
            w.tick();
            led |= three::others(l).iter().any(|&o| w.m[o].role == three::Role::Leader);
        }
        hold(led, &format!("seed {seed}: no new leader after the quiet leader crashed: {}", w.brief()))?;
        w.restart(l);
        settle(&mut w, &format!("seed {seed}: the old leader back"))?;
    }
    Ok(())
}

/// One link cut between a settled group's quiet leader and a follower,
/// for `40E` ticks: the follower cut off stands again and again, and each
/// time the other follower, asked, wakes and asks the leader to wake, so
/// the leader heartbeats it and it refuses (it is in the leader's lease).
/// So the leader never moves and no old leader is left leading, as with
/// Raft awake; then the link comes back and the group settles.
fn a_cut_link_moves_no_leader_and_leaves_none_stale() -> Result<(), String> {
    for seed in 1..=100 {
        let mut w = World::new(seed);
        settle(&mut w, "three voters from the start")?;
        let l = w.leader().ok_or("no leader")?;
        let f = three::others(l)[ix64(w.below(2))];
        w.cut(l, f);
        for _ in 0..40 * TICKS_E {
            w.tick();
            let leaders: Vec<usize> = (0..3).filter(|&i| w.m[i].role == three::Role::Leader).collect();
            hold(
                leaders == [l],
                &format!("seed {seed}: link {l}-{f} cut, the leaders are {leaders:?}: {}", w.brief()),
            )?;
        }
        w.restore(l, f);
        settle(&mut w, &format!("seed {seed}: the link back"))?;
    }
    Ok(())
}

/// The world's own guard: two followers that name each other as leader
/// would forward a write between them for ever; past `FORWARDS` hops it is
/// dropped and named, so a drawn run fails on it, not the process.
fn a_write_round_a_loop_of_forwards_is_named() -> Result<(), String> {
    let mut w = World::new(1);
    for (i, lead) in [(1, 2), (2, 1)] {
        w.m[i].role = three::Role::Follower;
        w.m[i].lead = Some(lead);
    }
    w.write(1);
    same("the writes named as looped", w.looped.len(), 1)
}

/// The seeds and rounds the drawn rows run.
const SEEDS: u64 = 300;
const ROUNDS: u64 = 4;

fn no_drawn_seed_leaves_the_group_stuck() -> Result<(), String> {
    for seed in 1..=SEEDS {
        three::run(seed, ROUNDS)?;
    }
    Ok(())
}

fn no_drawn_seed_leaves_a_leader_deaf() -> Result<(), String> {
    let mut deafest = 0;
    for seed in 1..=SEEDS {
        let w = three::run(seed, ROUNDS)?;
        deafest = deafest.max(w.deafest);
        hold(w.deafest <= DEAF, &format!("seed {seed}: a cut-off leader led {} ticks, past {DEAF}", w.deafest))?;
    }
    hold(deafest > 0, "no seed cut a leader off")
}

fn no_drawn_seed_stands_against_a_known_leader() -> Result<(), String> {
    let mut stands = 0;
    for seed in 1..=SEEDS {
        let w = three::run(seed, ROUNDS)?;
        stands += w.stands;
        if let Some(s) = w.stood.first() {
            return Err(format!("seed {seed}: {s}"));
        }
        if let Some(s) = w.two.first() {
            return Err(format!("seed {seed}: {s}"));
        }
    }
    hold(stands > 0, "no seed stood")
}
