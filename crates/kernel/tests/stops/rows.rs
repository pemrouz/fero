//! The clean stop's table: the front's stop, each group's part and the
//! leader's side of a leave (HEAL 2.7, "As built in the kernel").

use kernel::members::{DRAINED, DRAINING, RETIRING};
use kernel::stop::{carried, free, keeps, refusal, writes, Exit, Going, Kind, Refusal, Report, Stop};

use super::{asked, hold, row, rows, same, step_yes, stopping, Table};
use crate::heals::{healthy, peer, peers, updated, Got, St, A, AGAIN, B, C, D, E, EVICT, LEAVE, M, NOW, UP, W};

pub const ROWS: Table = &[
    ("a_drain_says_draining_and_a_leave_retiring", a_drain_says_draining_and_a_leave_retiring),
    ("a_leave_goes_only_once_a_ping_said_retiring", a_leave_goes_only_once_a_ping_said_retiring),
    ("a_drain_goes_only_once_a_ping_said_draining", a_drain_goes_only_once_a_ping_said_draining),
    ("a_stopping_server_takes_no_new_ask_once_said", a_stopping_server_takes_no_new_ask_once_said),
    ("drained_once_no_thread_has_an_ask_out_or_a_call", drained_once_no_thread_has_an_ask_out_or_a_call),
    ("the_stop_exits_clean_once_every_thread_is_done", the_stop_exits_clean_once_every_thread_is_done),
    ("a_drain_exits_at_its_due_time", a_drain_exits_at_its_due_time),
    (
        "a_leave_waits_past_its_due_time_while_every_group_keeps_it",
        a_leave_waits_past_its_due_time_while_every_group_keeps_it,
    ),
    (
        "a_leave_stops_at_its_due_time_once_one_group_does_not_keep_it",
        a_leave_stops_at_its_due_time_once_one_group_does_not_keep_it,
    ),
    (
        "a_leave_kept_by_a_group_it_is_no_voter_of_waits_past_its_due_time",
        a_leave_kept_by_a_group_it_is_no_voter_of_waits_past_its_due_time,
    ),
    ("a_leave_holding_no_group_stops_at_its_due_time", a_leave_holding_no_group_stops_at_its_due_time),
    ("the_due_time_comes_at_leave_ms", the_due_time_comes_at_leave_ms),
    ("the_waits_sum_each_threads_last_report", the_waits_sum_each_threads_last_report),
    ("a_new_ask_goes_to_the_target_then_the_leader", a_new_ask_goes_to_the_target_then_the_leader),
    ("a_draining_follower_stays_while_its_leader_drains", a_draining_follower_stays_while_its_leader_drains),
    ("a_draining_follower_goes_once_its_leader_says_drained", a_draining_follower_goes_once_its_leader_says_drained),
    ("a_draining_follower_goes_once_its_leaders_link_closes", a_draining_follower_goes_once_its_leaders_link_closes),
    (
        "a_draining_follower_goes_when_the_voters_that_stay_are_a_majority",
        a_draining_follower_goes_when_the_voters_that_stay_are_a_majority,
    ),
    (
        "a_follower_waits_for_a_leader_not_heard_draining_when_the_rest_drain",
        a_follower_waits_for_a_leader_not_heard_draining_when_the_rest_drain,
    ),
    ("a_gone_voter_does_not_count_as_staying", a_gone_voter_does_not_count_as_staying),
    ("a_follower_hosts_does_not_name_first_waits_too", a_follower_hosts_does_not_name_first_waits_too),
    ("a_follower_that_leads_or_knows_no_leader_is_free", a_follower_that_leads_or_knows_no_leader_is_free),
    ("a_group_is_carried_while_the_leaver_hears_a_majority", a_group_is_carried_while_the_leaver_hears_a_majority),
    ("a_group_whose_other_voters_are_cut_off_is_not_carried", a_group_whose_other_voters_are_cut_off_is_not_carried),
    ("a_gone_voter_whose_link_is_up_is_not_heard", a_gone_voter_whose_link_is_up_is_not_heard),
    ("a_group_whose_heard_voters_all_retire_is_not_carried", a_group_whose_heard_voters_all_retire_is_not_carried),
    ("a_leaver_counts_itself_only_where_it_is_a_voter", a_leaver_counts_itself_only_where_it_is_a_voter),
    ("a_leader_that_appended_its_own_removal_takes_no_write", a_leader_that_appended_its_own_removal_takes_no_write),
    ("a_leader_made_a_learner_takes_no_write", a_leader_made_a_learner_takes_no_write),
    ("a_leaver_asks_once_and_again_after_its_time", a_leaver_asks_once_and_again_after_its_time),
    ("a_yes_at_or_above_its_log_end_ends_the_group", a_yes_at_or_above_its_log_end_ends_the_group),
    ("a_yes_below_its_log_end_is_dropped_and_it_asks_again", a_yes_below_its_log_end_is_dropped_and_it_asks_again),
    ("a_copy_that_dropped_no_yes_takes_every_append", a_copy_that_dropped_no_yes_takes_every_append),
    ("a_held_copy_holds_while_the_group_commits_a_yes_taken", a_held_copy_holds_while_the_group_commits_a_yes_taken),
    ("a_held_copy_offered_committed_entries_starts_no_wait", a_held_copy_offered_committed_entries_starts_no_wait),
    (
        "a_held_copy_takes_again_once_the_commit_stands_still_for_again_ms",
        a_held_copy_takes_again_once_the_commit_stands_still_for_again_ms,
    ),
    ("a_done_group_whose_log_grows_past_the_yes_asks_again", a_done_group_whose_log_grows_past_the_yes_asks_again),
    ("a_stopping_leader_hands_the_group_to_a_caught_up_voter", a_stopping_leader_hands_the_group_to_a_caught_up_voter),
    (
        "a_stopping_leader_sends_a_kept_hints_record_before_it_hands_over",
        a_stopping_leader_sends_a_kept_hints_record_before_it_hands_over,
    ),
    ("a_leaving_leader_hands_the_group_over_too", a_leaving_leader_hands_the_group_over_too),
    ("a_stopping_leader_waits_for_its_calls_to_end", a_stopping_leader_waits_for_its_calls_to_end),
    ("a_leaving_leader_waits_for_its_calls_to_end", a_leaving_leader_waits_for_its_calls_to_end),
    ("a_stopping_leader_hands_to_no_draining_voter", a_stopping_leader_hands_to_no_draining_voter),
    (
        "a_stopping_leader_hands_nothing_when_every_other_voter_drains",
        a_stopping_leader_hands_nothing_when_every_other_voter_drains,
    ),
    ("a_stopping_leader_waits_for_a_voter_that_can_take_it", a_stopping_leader_waits_for_a_voter_that_can_take_it),
    ("a_leader_not_stopping_hands_nothing_over", a_leader_not_stopping_hands_nothing_over),
    ("a_leaving_only_voter_promotes_a_caught_up_learner", a_leaving_only_voter_promotes_a_caught_up_learner),
    ("a_leaving_only_voter_promotes_no_retiring_learner", a_leaving_only_voter_promotes_no_retiring_learner),
    ("a_draining_only_voter_promotes_nothing", a_draining_only_voter_promotes_nothing),
    ("the_leader_removes_a_retiring_leaver_from_two_voters", the_leader_removes_a_retiring_leaver_from_two_voters),
    ("a_leave_with_no_spare_gets_its_yes_and_stays_a_voter", a_leave_with_no_spare_gets_its_yes_and_stays_a_voter),
    ("a_leave_waits_while_a_spare_can_take_its_place", a_leave_waits_while_a_spare_can_take_its_place),
    ("a_placed_spare_that_cannot_be_reached_holds_no_leave", a_placed_spare_that_cannot_be_reached_holds_no_leave),
    ("a_leaver_out_of_the_config_gets_its_yes", a_leaver_out_of_the_config_gets_its_yes),
    ("the_yes_names_the_least_index_the_voters_left_hold", the_yes_names_the_least_index_the_voters_left_hold),
    ("no_yes_while_a_voter_left_lacks_the_commit", no_yes_while_a_voter_left_lacks_the_commit),
    ("no_yes_while_a_change_is_in_flight", no_yes_while_a_change_is_in_flight),
    ("no_yes_without_a_majority_of_the_voters_left", no_yes_without_a_majority_of_the_voters_left),
    ("a_voter_that_says_retiring_is_not_counted_for_the_yes", a_voter_that_says_retiring_is_not_counted_for_the_yes),
    ("a_dead_voter_left_behind_holds_no_yes", a_dead_voter_left_behind_holds_no_yes),
    ("a_dead_new_voter_behind_holds_no_leave", a_dead_new_voter_behind_holds_no_leave),
    ("a_yes_is_given_once_an_ask", a_yes_is_given_once_an_ask),
    (
        "under_steady_writes_a_voter_that_leaves_holds_and_is_done",
        under_steady_writes_a_voter_that_leaves_holds_and_is_done,
    ),
    ("a_dead_voter_is_removed_for_a_leave_past_leave_ms", a_dead_voter_is_removed_for_a_leave_past_leave_ms),
    (
        "a_dead_voter_of_five_is_removed_for_a_leave_past_leave_ms",
        a_dead_voter_of_five_is_removed_for_a_leave_past_leave_ms,
    ),
    ("no_dead_voter_is_removed_before_leave_ms", no_dead_voter_is_removed_before_leave_ms),
    ("no_dead_voter_is_removed_while_a_majority_answers", no_dead_voter_is_removed_while_a_majority_answers),
    ("no_voter_is_removed_for_a_leaver_that_does_not_answer", no_voter_is_removed_for_a_leaver_that_does_not_answer),
    ("a_non_voters_waiting_ask_gives_way_to_the_next", a_non_voters_waiting_ask_gives_way_to_the_next),
    (
        "a_kept_ask_is_dropped_once_the_leaver_is_not_heard_retiring",
        a_kept_ask_is_dropped_once_the_leaver_is_not_heard_retiring,
    ),
    ("no_dead_voter_is_removed_once_the_leave_has_its_yes", no_dead_voter_is_removed_once_the_leave_has_its_yes),
    ("a_gain_forgets_the_last_terms_ask", a_gain_forgets_the_last_terms_ask),
    ("drawn_runs_keep_the_pages_stop_properties", super::world::drawn_runs_keep_the_pages_stop_properties),
];

const THREADS: u32 = 2;
const T: u64 = 5_000_000;

fn report(asks: u32, calls: u32, held: u32, carried: u32) -> Report {
    Report { asks, calls, held, carried }
}

/// A stop of `kind` asked at [`T`], said, both threads done but `r` on
/// thread 0.
fn said(kind: Kind, r: Report) -> Stop {
    let mut s = Stop::new(kind, T, LEAVE, THREADS);
    s.said();
    s.told(0, r);
    s.told(1, Report::default());
    s
}

fn a_drain_says_draining_and_a_leave_retiring() -> Result<(), String> {
    let d = Stop::new(Kind::Drain, T, LEAVE, THREADS);
    let l = Stop::new(Kind::Leave, T, LEAVE, THREADS);
    same("a drain's flags", d.flags() & (DRAINING | RETIRING), DRAINING)?;
    same("a leave's flags", l.flags() & (DRAINING | RETIRING), RETIRING)
}

/// `meta-members.1`: nothing starts before a ping has said retiring.
fn a_leave_goes_only_once_a_ping_said_retiring() -> Result<(), String> {
    let mut s = Stop::new(Kind::Leave, T, LEAVE, THREADS);
    hold(!s.goes(), "a leave's parts start before any ping said retiring")?;
    s.said();
    hold(s.goes(), "a leave's parts wait after a ping said retiring")
}

/// `meta-members.1` in a drain: its parts too start only once a ping
/// said draining.
fn a_drain_goes_only_once_a_ping_said_draining() -> Result<(), String> {
    let mut s = Stop::new(Kind::Drain, T, LEAVE, THREADS);
    hold(!s.goes(), "a drain's parts start before any ping said draining")?;
    s.said();
    hold(s.goes(), "a drain's parts wait after a ping said draining")
}

fn a_stopping_server_takes_no_new_ask_once_said() -> Result<(), String> {
    let mut s = Stop::new(Kind::Drain, T, LEAVE, THREADS);
    hold(s.takes(), "a new ask refused before the flag went out")?;
    s.said();
    hold(!s.takes(), "a new ask taken once the flag went out")
}

/// HEAL 2.7, "A whole project stops at once": drained once said and no
/// thread has an ask out or a call running; a thread not heard from yet
/// may have either.
fn drained_once_no_thread_has_an_ask_out_or_a_call() -> Result<(), String> {
    let mut s = Stop::new(Kind::Drain, T, LEAVE, THREADS);
    s.told(0, Report::default());
    s.told(1, Report::default());
    hold(s.flags() & DRAINED == 0, "drained before a ping said draining")?;
    s.said();
    hold(s.flags() & DRAINED != 0, "not drained with nothing out")?;
    s.told(1, report(1, 0, 0, 0));
    hold(s.flags() & DRAINED == 0, "drained with an ask out")?;
    s.told(1, report(0, 2, 3, 0));
    hold(s.flags() & DRAINED == 0, "drained with a call running")?;
    s.told(1, report(0, 0, 3, 1));
    hold(s.flags() & DRAINED != 0, "not drained with groups held but nothing out")?;
    let mut fresh = Stop::new(Kind::Drain, T, LEAVE, THREADS);
    fresh.said();
    fresh.told(0, Report::default());
    hold(fresh.flags() & DRAINED == 0, "drained before every thread reported")
}

fn the_stop_exits_clean_once_every_thread_is_done() -> Result<(), String> {
    let mut s = Stop::new(Kind::Leave, T, LEAVE, THREADS);
    s.said();
    s.told(0, Report::default());
    same("one thread unheard", s.exit(T + 1), Exit::Wait)?;
    s.told(1, report(0, 0, 1, 1));
    same("a group held", s.exit(T + 1), Exit::Wait)?;
    s.told(1, Report::default());
    same("every part done", s.exit(T + 1), Exit::Clean)
}

fn a_drain_exits_at_its_due_time() -> Result<(), String> {
    let s = said(Kind::Drain, report(0, 1, 2, 2));
    same("before its due time", s.exit(T + LEAVE - 1), Exit::Wait)?;
    same("at its due time", s.exit(T + LEAVE), Exit::Due)
}

/// `clean-stop.3`: past `leave.ms` a leaver waits on only while every
/// group it holds keeps it.
fn a_leave_waits_past_its_due_time_while_every_group_keeps_it() -> Result<(), String> {
    let s = said(Kind::Leave, report(0, 0, 2, 2));
    same("every group kept", s.exit(T + LEAVE), Exit::Wait)?;
    same("long after", s.exit(T + 100 * LEAVE), Exit::Wait)
}

/// `clean-stop.3` and the clean-stop model's `CrashStop`: at `leave.ms` a
/// leaver stops as a crash would once one group it holds cannot be
/// carried, though another still could be: one carried group does not
/// keep it waiting.
fn a_leave_stops_at_its_due_time_once_one_group_does_not_keep_it() -> Result<(), String> {
    let s = said(Kind::Leave, report(0, 0, 2, 1));
    same("before its due time", s.exit(T + LEAVE - 1), Exit::Wait)?;
    same("one of two kept", s.exit(T + LEAVE), Exit::Due)?;
    let s = said(Kind::Leave, report(0, 0, 2, 0));
    same("none kept", s.exit(T + LEAVE), Exit::Due)
}

/// `B` is none of the voters of `A`, `C` and `D`, and hears none of
/// them.
fn out_and_cut_off() -> W {
    let three = [A, C, D];
    W {
        me: B,
        voters: three.to_vec(),
        placement: three.to_vec(),
        record: Some(updated(&three, &[], &three, 10)),
        ..healthy()
    }
    .st(A, St::Down(10))
    .st(C, St::Down(10))
    .st(D, St::Down(10))
}

/// `clean-stop.3`, the clean-stop model's `CrashStop`, which reads only a
/// group the leaver is a voter of: a group that does not count it is not
/// carried, yet keeps it, and the leave waits on for its yes.
fn a_leave_kept_by_a_group_it_is_no_voter_of_waits_past_its_due_time() -> Result<(), String> {
    let b = out_and_cut_off().build();
    let three = rows(&b.machines, &[A, C, D]);
    hold(!carried(&three, &b.machines), "a group carried with no voter heard")?;
    let kept = keeps(&three, &b.machines);
    hold(kept, "a group the leaver is no voter of does not keep it")?;
    let s = said(Kind::Leave, report(0, 0, 1, u32::from(kept)));
    same("past the due time", s.exit(T + LEAVE), Exit::Wait)?;
    let w = healthy().st(B, St::Down(10)).st(C, St::Down(10));
    let b = w.build();
    hold(!keeps(&rows(&b.machines, &[A, B, C]), &b.machines), "a voter's group that cannot be carried keeps it")
}

/// Past `leave.ms`, a leave that holds no group exits as a drain does, a
/// call still out ending `unknown`.
fn a_leave_holding_no_group_stops_at_its_due_time() -> Result<(), String> {
    let s = said(Kind::Leave, report(1, 2, 0, 0));
    same("before its due time", s.exit(T + LEAVE - 1), Exit::Wait)?;
    same("at it", s.exit(T + LEAVE), Exit::Due)
}

fn the_due_time_comes_at_leave_ms() -> Result<(), String> {
    let s = said(Kind::Leave, report(0, 0, 1, 1));
    hold(!s.late(T + LEAVE - 1), "late before the due time")?;
    hold(s.late(T + LEAVE), "not late at the due time")
}

fn the_waits_sum_each_threads_last_report() -> Result<(), String> {
    let mut s = Stop::new(Kind::Drain, T, LEAVE, THREADS);
    s.told(0, report(1, 2, 3, 4));
    s.told(1, report(10, 20, 30, 40));
    s.told(0, report(0, 1, 1, 0));
    same("the sum", s.waits(), report(10, 21, 31, 40))
}

fn a_new_ask_goes_to_the_target_then_the_leader() -> Result<(), String> {
    let (me, other, target) = (peer(A), peer(B), peer(C));
    same("a hand-over", refusal(me, me, target), Refusal::Moved(target))?;
    same("another leads", refusal(me, other, 0), Refusal::Moved(other))?;
    same("it leads, no target", refusal(me, me, 0), Refusal::NoLeader)?;
    same("no leader", refusal(me, 0, 0), Refusal::NoLeader)
}

/// `free` on world `w`, this server `A` following `B`'s group of three.
fn free_of(w: &W) -> bool {
    let b = w.build();
    free(Some(row(&b.machines, B)), &rows(&b.machines, &[A, B, C]), &b.machines)
}

/// `clean-stop.7`: the leader `B` is draining and `C` too: no majority
/// stays without `A`, so `A` waits for `B`'s drained flag.
fn a_draining_follower_stays_while_its_leader_drains() -> Result<(), String> {
    hold(!free_of(&healthy().says(B, DRAINING).says(C, DRAINING)), "a follower left a group its leader still drains")
}

fn a_draining_follower_goes_once_its_leader_says_drained() -> Result<(), String> {
    hold(free_of(&healthy().says(B, DRAINING | DRAINED).says(C, DRAINING)), "a follower waits on a drained leader")
}

fn a_draining_follower_goes_once_its_leaders_link_closes() -> Result<(), String> {
    hold(free_of(&healthy().st(B, St::Down(10)).says(C, DRAINING)), "a follower waits on a leader whose link closed")
}

/// The clean-stop model's `keepmajority`: `B` and `C` stay, a majority
/// of three without `A`.
fn a_draining_follower_goes_when_the_voters_that_stay_are_a_majority() -> Result<(), String> {
    hold(free_of(&healthy()), "a follower waits though no other voter drains")?;
    // Five voters, the leader `B` draining: `C`, `D` and `E` stay.
    let b = healthy().with(D, UP).with(E, UP).says(B, DRAINING).build();
    let (leader, five) = (Some(row(&b.machines, B)), rows(&b.machines, &[A, B, C, D, E]));
    hold(free(leader, &five, &b.machines), "a follower waits though three of five stay")?;
    let b = healthy().with(D, UP).with(E, UP).says(B, DRAINING).says(C, DRAINING).build();
    hold(!free(leader, &five, &b.machines), "a follower left with two of five staying")
}

/// The clean-stop model's third finding: pings lag, so `B` may drain
/// unheard; `C` drains, so only `B` might stay: `A` waits.
fn a_follower_waits_for_a_leader_not_heard_draining_when_the_rest_drain() -> Result<(), String> {
    hold(!free_of(&healthy().says(C, DRAINING)), "a follower left on a leader not heard draining")
}

fn a_gone_voter_does_not_count_as_staying() -> Result<(), String> {
    hold(!free_of(&healthy().says(B, DRAINING).st(C, St::Gone)), "a gone voter counted as one that stays")?;
    // Nor a voter with no row, given as `u32::MAX`: `B` alone stays of
    // three.
    let b = healthy().build();
    hold(
        !free(Some(row(&b.machines, B)), &[0, row(&b.machines, B), u32::MAX], &b.machines),
        "a voter with no row stays",
    )
}

/// `hosts` names `A`, then this server, `B`: `A` leads and drains, `C`
/// too, and `A`'s row, the table's first, is not read as `B`'s own.
fn a_follower_hosts_does_not_name_first_waits_too() -> Result<(), String> {
    let w = W { me: B, hosts: true, ..healthy() }.says(A, DRAINING).says(C, DRAINING);
    let b = w.build();
    let v = rows(&b.machines, &[A, B, C]);
    hold(!free(Some(row(&b.machines, A)), &v, &b.machines), "a follower left a group its leader still drains")?;
    hold(free(Some(row(&b.machines, B)), &v, &b.machines), "a leader waits on itself")?;
    let two = rows(&b.machines, &[A, C]);
    hold(keeps(&two, &b.machines), "a group the leaver is no voter of does not keep it")
}

fn a_follower_that_leads_or_knows_no_leader_is_free() -> Result<(), String> {
    let b = healthy().says(B, DRAINING).says(C, DRAINING).build();
    let v = rows(&b.machines, &[A, B, C]);
    hold(free(Some(row(&b.machines, A)), &v, &b.machines), "a leader waits on itself")?;
    hold(free(None, &v, &b.machines), "a follower waits on no leader")
}

fn carried_of(w: &W) -> bool {
    let b = w.build();
    carried(&rows(&b.machines, &[A, B, C]), &b.machines)
}

/// `clean-stop.3`'s `Carry`: `A` and `B` are a majority of three, and
/// `B` is not retiring.
fn a_group_is_carried_while_the_leaver_hears_a_majority() -> Result<(), String> {
    hold(carried_of(&healthy().st(C, St::Down(10))), "a group not carried with two of three heard")
}

fn a_group_whose_other_voters_are_cut_off_is_not_carried() -> Result<(), String> {
    hold(!carried_of(&healthy().st(B, St::Down(10)).st(C, St::Gone)), "a group carried with no other voter heard")?;
    // A voter with no row, given as `u32::MAX`, is not heard: `A` and `B`
    // are two of four.
    let b = healthy().build();
    let four = [0, row(&b.machines, B), u32::MAX, u32::MAX];
    hold(!carried(&four, &b.machines), "a group carried by voters with no row")
}

/// A voter whose link is up but that has been silent past `evict.after`
/// is gone (HEAL 2.1), so it is not heard: `A` hears no other voter of
/// three. No listing names `B`, so its last word is its `HELLO`.
fn a_gone_voter_whose_link_is_up_is_not_heard() -> Result<(), String> {
    let b = healthy().with(B, M { st: St::Up(EVICT + 1), listed: false, ..UP }).st(C, St::Down(10)).build();
    let m = b.machines.get(row(&b.machines, B)).ok_or("B has a row")?;
    hold(m.link.is_some() && m.gone, "B's link is up and B is gone")?;
    hold(!carried(&rows(&b.machines, &[A, B, C]), &b.machines), "a group carried by a gone voter whose link is up")
}

fn a_group_whose_heard_voters_all_retire_is_not_carried() -> Result<(), String> {
    hold(!carried_of(&healthy().says(B, RETIRING).st(C, St::Down(10))), "a group carried by a voter that retires too")
}

/// The clean-stop model's `Carry` counts the leaver among the group's
/// voters only: `B` is out of `A`, `C` and `D` and hears `A` alone, one
/// of three, so the group is not carried.
fn a_leaver_counts_itself_only_where_it_is_a_voter() -> Result<(), String> {
    let three = [A, C, D];
    let w = W {
        me: B,
        voters: three.to_vec(),
        placement: three.to_vec(),
        record: Some(updated(&three, &[], &three, 10)),
        ..healthy()
    }
    .st(C, St::Down(10))
    .st(D, St::Down(10));
    let b = w.build();
    hold(!carried(&rows(&b.machines, &three), &b.machines), "a leaver out of the config counted itself")?;
    let w = healthy().st(C, St::Down(10));
    hold(carried_of(&w), "a voter that hears one other of three not carried")
}

/// `clean-stop.6`.
fn a_leader_that_appended_its_own_removal_takes_no_write() -> Result<(), String> {
    hold(writes(peer(A), &peers(&[A, B, C])), "a leader in its config refused a write")?;
    hold(!writes(peer(A), &peers(&[B, C, D])), "a leader that appended its own removal took a write")
}

/// `clean-stop.6`: a leader whose newest config made it a learner is none
/// of its voters, so it takes no write; an only voter takes one.
fn a_leader_made_a_learner_takes_no_write() -> Result<(), String> {
    hold(!writes(peer(A), &peers(&[B, C, D])), "a leader made a learner took a write")?;
    hold(writes(peer(A), &peers(&[A])), "an only voter refused a write")
}

fn a_leaver_asks_once_and_again_after_its_time() -> Result<(), String> {
    let mut g = Going::new();
    hold(g.ask(T, AGAIN), "no first ask")?;
    hold(!g.ask(T + 1, AGAIN), "an ask again at once")?;
    hold(g.ask(T + AGAIN, AGAIN), "no ask again after its time")
}

fn a_yes_at_or_above_its_log_end_ends_the_group() -> Result<(), String> {
    let mut g = Going::new();
    g.ask(T, AGAIN);
    hold(g.yes(12, 12), "a yes at the log end not taken")?;
    hold(g.done(), "the group not done")?;
    hold(!g.ask(T + 10 * AGAIN, AGAIN), "a done group asks again")?;
    let mut g = Going::new();
    g.ask(T, AGAIN);
    hold(g.yes(14, 12), "a yes above the log end not taken")
}

/// `clean-stop.2`, the clean-stop model's `goindex`: a copy that took a
/// write after the yes drops the yes and asks again at once.
fn a_yes_below_its_log_end_is_dropped_and_it_asks_again() -> Result<(), String> {
    let mut g = Going::new();
    g.ask(T, AGAIN);
    hold(!g.yes(11, 12), "a yes below the log end taken")?;
    same("done", g.done(), false)?;
    same("dropped", g.dropped(), 1)?;
    hold(g.ask(T + 1, AGAIN), "no ask again at once after a dropped yes")
}

/// A copy that dropped no yes takes every append (HEAL 2.7).
fn a_copy_that_dropped_no_yes_takes_every_append() -> Result<(), String> {
    let mut g = Going::new();
    hold(g.takes(T, AGAIN, 0, 100), "a copy not asking took no append")?;
    g.ask(T, AGAIN);
    hold(g.yes(12, 12), "a yes at the log end not taken")?;
    hold(g.takes(T + 10 * AGAIN, AGAIN, 12, 13), "a copy done with no yes dropped took no append")?;
    hold(!g.holds(), "a hold with no yes dropped")
}

/// `clean-stop.2`: a held copy takes no entry past its log's end, and
/// neither a yes taken (the model's `s-liftyes`) nor time while the group
/// commits without it ends the hold: each newer commit index starts the
/// wait again.
fn a_held_copy_holds_while_the_group_commits_a_yes_taken() -> Result<(), String> {
    let mut g = Going::new();
    g.ask(T, AGAIN);
    hold(!g.yes(11, 12), "a yes below the log end taken")?;
    hold(g.holds(), "no hold after a dropped yes")?;
    hold(g.ask(T, AGAIN), "no ask again at once")?;
    hold(g.yes(12, 12), "a yes at the log end not taken")?;
    for k in 0..10 {
        let now = T + k * AGAIN / 2;
        hold(!g.takes(now, AGAIN, 12 + k, 13 + k), "a held copy took an entry while the group commits")?;
    }
    hold(g.holds() && g.done(), "the hold or the yes lost")
}

/// An append whose entries are all committed starts no wait: the group
/// commits without the copy. The wait starts at the first that offers an
/// entry past the commit index.
fn a_held_copy_offered_committed_entries_starts_no_wait() -> Result<(), String> {
    let mut g = Going::new();
    g.ask(T, AGAIN);
    g.yes(11, 12);
    hold(!g.takes(T, AGAIN, 14, 14), "a held copy took committed entries")?;
    hold(!g.takes(T + 2 * AGAIN, AGAIN, 14, 14), "a held copy took committed entries past again.ms")?;
    hold(!g.takes(T + 2 * AGAIN, AGAIN, 14, 15), "a held copy took an entry with no wait")?;
    hold(!g.takes(T + 3 * AGAIN - 1, AGAIN, 14, 15), "a held copy took an entry before again.ms")?;
    hold(g.takes(T + 3 * AGAIN, AGAIN, 14, 15), "no entry taken at again.ms")
}

/// `clean-stop.2`, the model's `AgainMs`: a held copy whose group cannot
/// commit without it, the commit index standing still while an append
/// offers an entry past it, takes the entries once that has lasted
/// `again.ms`; its log then past the next yes, it drops it and holds
/// again.
fn a_held_copy_takes_again_once_the_commit_stands_still_for_again_ms() -> Result<(), String> {
    let mut g = Going::new();
    g.ask(T, AGAIN);
    hold(!g.yes(11, 12), "a yes below the log end taken")?;
    hold(!g.takes(T, AGAIN, 12, 13), "a held copy took an entry")?;
    hold(!g.takes(T + AGAIN - 1, AGAIN, 12, 14), "a held copy took an entry before again.ms")?;
    hold(g.takes(T + AGAIN, AGAIN, 12, 14), "no entry taken once the commit stood still for again.ms")?;
    hold(!g.holds(), "the hold kept past its end")?;
    hold(g.takes(T + AGAIN + 1, AGAIN, 14, 15), "an append refused once the hold ended")?;
    g.ask(T + AGAIN + 1, AGAIN);
    hold(!g.yes(13, 15), "a yes below the log end taken")?;
    hold(g.holds(), "no hold after the second dropped yes")
}

/// `clean-stop.7`: the watchdog's pick (HEAL 2.8): the preferred member is
/// this server, so the voter with the highest match, the lower peer first.
fn a_stopping_leader_hands_the_group_to_a_caught_up_voter() -> Result<(), String> {
    let mut b = stopping(&healthy(), Kind::Drain);
    same("the step", b.step(NOW), Got::Transfer(B, false))?;
    let mut b = stopping(&W { preferred: Some(C), ..healthy() }, Kind::Drain);
    same("to the preferred member", b.step(NOW), Got::Transfer(C, false))
}

/// HEAL 2.7 and 2.8: a kept lead hint's record goes before a stopping
/// leader's hand-over, as before the watchdog's hand-away, else it is lost
/// with this leadership.
fn a_stopping_leader_sends_a_kept_hints_record_before_it_hands_over() -> Result<(), String> {
    let mut b = stopping(&W { lead_hint: Some(C), ..healthy() }, Kind::Drain);
    same("the first step", b.step(NOW), Got::Hint(C))?;
    same("the next", b.step(NOW + 1), Got::Transfer(B, false))
}

fn a_leaving_leader_hands_the_group_over_too() -> Result<(), String> {
    let mut b = stopping(&healthy(), Kind::Leave);
    same("the step", b.step(NOW), Got::Transfer(B, false))
}

fn a_stopping_leader_waits_for_its_calls_to_end() -> Result<(), String> {
    let mut b = stopping(&healthy(), Kind::Drain);
    b.heal.calls(true);
    same("calls running", b.step(NOW), Got::Wait)?;
    b.heal.calls(false);
    same("calls ended", b.step(NOW), Got::Transfer(B, false))
}

/// `clean-stop.7` in a leave: a leaving leader, as a draining one, hands
/// its group over only once the group's calls at it have ended.
fn a_leaving_leader_waits_for_its_calls_to_end() -> Result<(), String> {
    let mut b = stopping(&healthy(), Kind::Leave);
    b.heal.calls(true);
    same("calls running", b.step(NOW), Got::Wait)?;
    b.heal.calls(false);
    same("calls ended", b.step(NOW), Got::Transfer(B, false))
}

fn a_stopping_leader_hands_to_no_draining_voter() -> Result<(), String> {
    let mut b = stopping(&healthy().says(B, DRAINING), Kind::Drain);
    same("the step", b.step(NOW), Got::Transfer(C, false))?;
    let mut b = stopping(&healthy().says(B, RETIRING), Kind::Drain);
    same("not to a retiring voter", b.step(NOW), Got::Transfer(C, false))
}

/// HEAL 2.7, "A whole project stops at once": no one to hand to, so
/// nothing is handed over and nothing waits.
fn a_stopping_leader_hands_nothing_when_every_other_voter_drains() -> Result<(), String> {
    let mut b = stopping(&healthy().says(B, DRAINING).says(C, DRAINING), Kind::Drain);
    same("the step", b.step(NOW), Got::Rest)?;
    let mut b = stopping(&healthy().says(B, DRAINING).st(C, St::Gone).answer(C, 12, None), Kind::Drain);
    same("one draining, one gone", b.step(NOW), Got::Rest)
}

/// `C` is behind and `B` drains: `C` may catch up, so the leader waits.
fn a_stopping_leader_waits_for_a_voter_that_can_take_it() -> Result<(), String> {
    let mut b = stopping(&healthy().says(B, DRAINING).answer(C, 9, Some(0)), Kind::Drain);
    same("the step", b.step(NOW), Got::Wait)
}

fn a_leader_not_stopping_hands_nothing_over() -> Result<(), String> {
    let mut b = healthy().build();
    b.heal.calls(false);
    same("the step", b.step(NOW), Got::Rest)
}

/// A group founded on `A` alone with `B` a caught-up learner placed, and
/// `C` a third machine known, so growth waits for a second learner before
/// it promotes.
fn one_and_a_learner() -> W {
    W {
        voters: vec![A],
        learners: vec![B],
        placement: vec![A, B],
        record: Some(updated(&[A], &[B], &[A, B], 10)),
        ..healthy()
    }
    .with(C, UP)
}

/// `clean-stop.4`: an only voter that leaves promotes a caught-up learner.
fn a_leaving_only_voter_promotes_a_caught_up_learner() -> Result<(), String> {
    let mut b = stopping(&one_and_a_learner(), Kind::Leave);
    same("the step", b.step(NOW), Got::Promote(B))
}

fn a_leaving_only_voter_promotes_no_retiring_learner() -> Result<(), String> {
    let mut b = stopping(&one_and_a_learner().says(B, RETIRING), Kind::Leave);
    let got = b.step(NOW);
    hold(got != Got::Promote(B), "a retiring learner promoted")
}

fn a_draining_only_voter_promotes_nothing() -> Result<(), String> {
    let mut b = stopping(&one_and_a_learner(), Kind::Drain);
    let got = b.step(NOW);
    hold(got != Got::Promote(B), "a drain promoted a learner")
}

/// `clean-stop.4`'s last part: the old only voter, now a follower,
/// retiring, is removed from two voters.
fn the_leader_removes_a_retiring_leaver_from_two_voters() -> Result<(), String> {
    let w =
        W { voters: vec![A, B], placement: vec![A, B], record: Some(updated(&[A, B], &[], &[A, B], 10)), ..healthy() }
            .says(B, RETIRING);
    let mut b = asked(&w, B, 0);
    same("the step", b.step(NOW), Got::Remove(B))
}

/// Three voters, `B` retiring and asking, no machine to take its place.
fn three_no_spare() -> W {
    healthy().says(B, RETIRING)
}

/// `clean-stop.1`: the leaver stays a voter, absent, and gets its yes.
fn a_leave_with_no_spare_gets_its_yes_and_stays_a_voter() -> Result<(), String> {
    let mut b = asked(&three_no_spare(), B, 0);
    let (got, yes) = step_yes(&mut b);
    hold(got != Got::Remove(B), "a retiring voter with no spare removed")?;
    same("the yes", yes, Some((B, 12)))
}

/// A spare `D` can take `B`'s place: the step heals first, and the leave
/// waits for it.
fn a_leave_waits_while_a_spare_can_take_its_place() -> Result<(), String> {
    let mut b = asked(&three_no_spare().with(D, UP), B, 0);
    let (got, yes) = step_yes(&mut b);
    same("the yes", yes, None)?;
    hold(matches!(got, Got::Place(_)), &format!("the step gave {got:?}, not the spare's place"))
}

/// The clean-stop model's `Heals` reads `Ans(l, s)`: a placed spare
/// counts only while it can be reached. `D`, placed in `B`'s stead and
/// added as a learner, has gone down without a word (a server that left
/// before a ping said so is one), so it cannot take `B`'s place and the
/// yes comes, with no wait on `D` until `evict.after` (found by the drawn
/// world).
fn a_placed_spare_that_cannot_be_reached_holds_no_leave() -> Result<(), String> {
    let w = W {
        learners: vec![D],
        placement: vec![A, C, D],
        record: Some(updated(&[A, B, C], &[D], &[A, C, D], 10)),
        ..three_no_spare()
    }
    .with(D, M { st: St::Down(10), ..UP })
    .answer(D, 0, None);
    let mut b = asked(&w, B, 0);
    let mut yes = None;
    for k in 0..3 {
        b.step(NOW + k);
        yes = yes.or(b.heal.yes().map(|(p, i)| (crate::heals::letter(p), i)));
    }
    same("the yes", yes, Some((B, 12)))?;
    let mut b = asked(&w.answer(D, 12, Some(0)), B, 0);
    let (_, yes) = step_yes(&mut b);
    same("a learner that answers", yes, None)
}

fn a_leaver_out_of_the_config_gets_its_yes() -> Result<(), String> {
    let w = W {
        voters: vec![A, C, D],
        placement: vec![A, C, D],
        record: Some(updated(&[A, C, D], &[], &[A, C, D], 10)),
        ..healthy()
    }
    .says(B, RETIRING);
    let mut b = asked(&w, B, 0);
    let (_, yes) = step_yes(&mut b);
    same("the yes", yes, Some((B, 12)))
}

/// `clean-stop.2` and the model's `goindex`: the yes names the least index
/// the voters left hold, `C`'s.
fn the_yes_names_the_least_index_the_voters_left_hold() -> Result<(), String> {
    let mut b = asked(&three_no_spare().answer(C, 14, Some(0)), B, 0);
    let (_, yes) = step_yes(&mut b);
    same("the yes", yes, Some((B, 14)))
}

fn no_yes_while_a_voter_left_lacks_the_commit() -> Result<(), String> {
    let mut b = asked(&three_no_spare().answer(C, 11, Some(0)), B, 0);
    let (got, yes) = step_yes(&mut b);
    same("the yes", yes, None)?;
    same("the step", got, Got::Wait)
}

fn no_yes_while_a_change_is_in_flight() -> Result<(), String> {
    let mut b = asked(&W { busy: Some(13), ..three_no_spare() }, B, 0);
    let (_, yes) = step_yes(&mut b);
    same("the yes", yes, None)
}

/// `C` does not answer now: the voters left that answer, `A` alone, are
/// not a majority of three.
fn no_yes_without_a_majority_of_the_voters_left() -> Result<(), String> {
    let mut b = asked(&three_no_spare().answer(C, 12, Some(5_000)), B, 0);
    let (got, yes) = step_yes(&mut b);
    same("the yes", yes, None)?;
    same("the step", got, Got::Wait)
}

/// A voter that says retiring leaves too, so it is not counted for the
/// yes's majority: `B` and `C` of three both retire, and neither has a
/// yes, which would leave `A` one voter of three once both went. Of five,
/// `A`, `D` and `E` stay, a majority, and `B` alone has its yes.
fn a_voter_that_says_retiring_is_not_counted_for_the_yes() -> Result<(), String> {
    let w = three_no_spare().says(C, RETIRING);
    let mut b = asked(&w, B, 0);
    let (got, yes) = step_yes(&mut b);
    same("the yes, of three", yes, None)?;
    same("the step, of three", got, Got::Wait)?;
    let five = [A, B, C, D, E];
    let w = W {
        voters: five.to_vec(),
        placement: five.to_vec(),
        record: Some(updated(&five, &[], &five, 10)),
        ..healthy()
    }
    .says(B, RETIRING)
    .says(C, RETIRING);
    let mut b = asked(&w, B, 0);
    let (_, yes) = step_yes(&mut b);
    same("the yes, of five", yes, Some((B, 12)))
}

/// Five voters, `B` retiring with no spare, `E` not answering and behind
/// the commit.
fn five_one_behind() -> W {
    let five = [A, B, C, D, E];
    W { voters: five.to_vec(), placement: five.to_vec(), record: Some(updated(&five, &[], &five, 10)), ..healthy() }
        .says(B, RETIRING)
        .answer(E, 10, Some(5_000))
}

/// `clean-stop.2` (HEAL 2.7, "One reading"): the voters left that
/// answer, `A`, `C` and `D`, are a majority of five and hold the commit,
/// so `E`, dead behind it, holds no yes.
fn a_dead_voter_left_behind_holds_no_yes() -> Result<(), String> {
    let mut b = asked(&five_one_behind(), B, 0);
    let (_, yes) = step_yes(&mut b);
    same("the yes", yes, Some((B, 12)))
}

/// The clean-stop model's `lv-nomajhold`: `B` is out of the config `A`,
/// `C`, `D`, and `D`, its new voter, is gone for good behind the commit,
/// with no spare. `A` and `C` answer, a majority, so the yes comes; read
/// over every voter left, none would, and the leave would wait for good.
fn a_dead_new_voter_behind_holds_no_leave() -> Result<(), String> {
    let three = [A, C, D];
    let w = W {
        voters: three.to_vec(),
        placement: three.to_vec(),
        record: Some(updated(&three, &[], &three, 10)),
        ..healthy()
    }
    .says(B, RETIRING)
    .st(D, St::Gone)
    .answer(D, 10, Some(5_000));
    let mut b = asked(&w, B, 10 * LEAVE);
    let (_, yes) = step_yes(&mut b);
    same("the yes", yes, Some((B, 12)))
}

/// `clean-stop.2`, the clean-stop model's third reading: under a write
/// each round trip, the voters' answers trail the leader's appends by
/// one, so the first yes names an index below the leaving voter's own log
/// end, which took the newest append. It drops that yes and its copy
/// holds, taking no entry past its log's end, so the next yes names that
/// end, and the group stays done while the commit moves on without it.
/// Without the hold it drops every yes, 50 rounds of 2 ms.
fn under_steady_writes_a_voter_that_leaves_holds_and_is_done() -> Result<(), String> {
    const ROUND: u64 = 2;
    let mut b = three_no_spare().build();
    let mut going = Going::new();
    let (mut end, mut mine, mut yeses) = (b.commit, b.commit, 0u32);
    let first = b.commit + 1;
    for k in 0..50 {
        let now = NOW + k * ROUND;
        // A write appended; `C` takes it, `B` only as its hold says, and
        // the answers name the one before.
        end += 1;
        b.commit = end - 1;
        b.applied = b.commit;
        if going.takes(now, AGAIN, b.commit, end) {
            mine = end;
        }
        going.kept(mine);
        b.heal.answer(peer(B), mine.min(end - 1), false, now);
        b.heal.answer(peer(C), end - 1, false, now);
        if going.ask(now, AGAIN) {
            b.heal.leave(peer(B), now, LEAVE);
        }
        b.step(now);
        if let Some((_, index)) = b.heal.yes() {
            yeses += 1;
            same("the yes's index", index, end - 1)?;
            going.yes(index, mine);
        }
    }
    same("the yeses", yeses, 2)?;
    same("those dropped", going.dropped(), 1)?;
    same("the leaver's log end", mine, first)?;
    hold(going.done() && going.holds(), "the group not done, or not held, under steady writes")
}

fn a_yes_is_given_once_an_ask() -> Result<(), String> {
    let mut b = asked(&three_no_spare(), B, 0);
    let (_, yes) = step_yes(&mut b);
    same("the first yes", yes, Some((B, 12)))?;
    let (_, yes) = step_yes(&mut b);
    same("a second step", yes, None)?;
    b.heal.leave(peer(B), NOW, LEAVE);
    let (_, yes) = step_yes(&mut b);
    same("a new ask", yes, Some((B, 12)))
}

/// Three voters, `B` retiring and asking, `C` dead: not answering, gone
/// or not.
fn three_one_dead() -> W {
    three_no_spare().answer(C, 12, Some(5_000))
}

/// `clean-stop.5`: past `leave.ms` since the ask first came, the voters
/// but the leaver that answer, `A`, are not a majority: `C` goes.
fn a_dead_voter_is_removed_for_a_leave_past_leave_ms() -> Result<(), String> {
    let mut b = asked(&three_one_dead(), B, LEAVE);
    same("the step", b.step(NOW), Got::Remove(C))
}

/// `clean-stop.5` of five: `B` leaving, `D` and `E` dead: `A` and `C`
/// answer, two of five, not a majority, so past `leave.ms` the lowest dead
/// voter, `D`, goes.
fn a_dead_voter_of_five_is_removed_for_a_leave_past_leave_ms() -> Result<(), String> {
    let five = [A, B, C, D, E];
    let w = W {
        voters: five.to_vec(),
        placement: five.to_vec(),
        record: Some(updated(&five, &[], &five, 10)),
        ..healthy()
    }
    .says(B, RETIRING)
    .answer(D, 12, Some(5_000))
    .answer(E, 12, Some(5_000));
    let mut b = asked(&w, B, LEAVE);
    same("the step", b.step(NOW), Got::Remove(D))
}

fn no_dead_voter_is_removed_before_leave_ms() -> Result<(), String> {
    let mut b = asked(&three_one_dead(), B, LEAVE - 1);
    same("the step", b.step(NOW), Got::Wait)
}

/// Five voters, `B` leaving, `E` dead: `A`, `C` and `D` answer, a
/// majority, so nothing is removed for the leave.
fn no_dead_voter_is_removed_while_a_majority_answers() -> Result<(), String> {
    let mut b = asked(&five_one_behind(), B, LEAVE);
    let got = b.step(NOW);
    hold(got != Got::Remove(E), "a dead voter removed while a majority answers")
}

/// A leaver that stopped as a crash after its ask, with `C` cut from the
/// leader: removing `C` would leave the leader alone among live voters,
/// so nothing is removed while the leaver does not answer.
fn no_voter_is_removed_for_a_leaver_that_does_not_answer() -> Result<(), String> {
    let w = three_one_dead().answer(B, 12, Some(5_000));
    let mut b = asked(&w, B, LEAVE);
    same("the step", b.step(NOW), Got::Wait)
}

/// HEAL 2.7: `D`, a retiring learner, asks first, and its yes waits (`B`
/// retires too, `C` is dead: only `A` stays). Kept, its ask would hold
/// the place for good; it gives way to `B`'s, a voter's, whose leave then
/// has `C` removed past `leave.ms`, not passed over (found by the drawn
/// world with two stoppers).
fn a_non_voters_waiting_ask_gives_way_to_the_next() -> Result<(), String> {
    let w = W {
        learners: vec![D],
        placement: vec![A, B, C, D],
        record: Some(updated(&[A, B, C], &[D], &[A, B, C, D], 10)),
        ..three_one_dead()
    }
    .says(D, RETIRING);
    let mut b = w.build();
    b.heal.leave(peer(D), NOW - LEAVE, LEAVE);
    same("the learner's ask", b.step(NOW), Got::Wait)?;
    b.heal.leave(peer(B), NOW - LEAVE, LEAVE);
    same("the ask kept", b.heal.leaver().map(crate::heals::letter), Some(B))?;
    same("the voter's leave", b.step(NOW + 1), Got::Remove(C))
}

/// The clean-stop model's `Ret(l, Lv)` on `RemoveDead`: a leaver that came
/// back as a new life says nothing, its leave no longer runs, and the ask
/// it left is dropped, so no voter is removed and no yes is given for it:
/// `C` stays.
fn a_kept_ask_is_dropped_once_the_leaver_is_not_heard_retiring() -> Result<(), String> {
    let mut b = asked(&healthy().answer(C, 12, Some(5_000)), B, LEAVE);
    let got = b.step(NOW);
    hold(got != Got::Remove(C), "a dead voter removed for a leave that no longer runs")?;
    same("the ask kept", b.heal.leaver().map(crate::heals::letter), None)?;
    let mut b = asked(&healthy(), B, 0);
    let (_, yes) = step_yes(&mut b);
    same("the yes", yes, None)
}

/// The clean-stop model's `deadask`: once the ask has its yes, a voter
/// that dies later is not removed for it.
fn no_dead_voter_is_removed_once_the_leave_has_its_yes() -> Result<(), String> {
    let mut b = asked(&three_no_spare(), B, LEAVE);
    let (_, yes) = step_yes(&mut b);
    same("the yes", yes, Some((B, 12)))?;
    // Time passes: only the leaver answers now, `C` does not.
    let later = NOW + 10 * LEAVE;
    b.heal.answer(peer(B), 12, false, later);
    let got = b.step(later);
    hold(got != Got::Remove(C), "a dead voter removed after the leave's yes")
}

fn a_gain_forgets_the_last_terms_ask() -> Result<(), String> {
    let mut b = asked(&three_no_spare(), B, 0);
    b.heal.lead(12);
    same("the leaver kept", b.heal.leaver(), None)?;
    let (_, yes) = step_yes(&mut b);
    same("the yes", yes, None)
}

/// `clean-stop.2` at the exit: a copy still a voter keeps taking appends
/// after its yes, and one past the yes's index is not done.
fn a_done_group_whose_log_grows_past_the_yes_asks_again() -> Result<(), String> {
    let mut g = Going::new();
    g.ask(T, AGAIN);
    hold(g.yes(14, 12), "a yes above the log end not taken")?;
    hold(g.kept(14), "a done group at the yes's index not kept")?;
    hold(!g.kept(15), "a done group past the yes's index kept")?;
    same("done", g.done(), false)?;
    same("dropped", g.dropped(), 1)?;
    hold(g.ask(T + 1, AGAIN), "no ask again at once")
}
