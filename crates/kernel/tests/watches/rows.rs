//! The watchdog's rows (spec/HEAL.md 2.8): the front's judge, a thread's
//! verdict, a leader's hand-away on healing's worlds, and the drawn runs of
//! [`super::world`]. Each row names the rule it holds.

use kernel::heal::{Pull, PullFacts, PullState};
use kernel::members::{DRAINING, FULL, RETIRING};
use kernel::quiet::{self, Quiet};
use kernel::watch::{Told, Verdict, Watch, NEVER};
use wire::line::call::TAKE;
use wire::raft::{self, Appended, Head, Kind, Raft};
use wire::tape::Group;

use super::world;
use super::{hold, same, told, Table, T, WAIT};
use crate::heals::{self, healthy, peer, updated, Built, Got, A, ANSWER, B, C, D, E, NOW, SETTLE, WON};

/// Every row, by name.
pub const ROWS: Table = &[
    ("a_new_watch_is_healthy_and_waits_on_nothing", a_new_watch_is_healthy_and_waits_on_nothing),
    ("a_wait_not_taken_for_w_stalls", a_wait_not_taken_for_w_stalls),
    ("a_take_within_w_keeps_it_healthy", a_take_within_w_keeps_it_healthy),
    ("only_a_take_answers", only_a_take_answers),
    ("the_first_wait_since_a_take_starts_w", the_first_wait_since_a_take_starts_w),
    ("a_take_ends_a_stall_at_once", a_take_ends_a_stall_at_once),
    ("a_wait_after_a_take_starts_w_again", a_wait_after_a_take_starts_w_again),
    ("an_idle_main_thread_is_never_stalled", an_idle_main_thread_is_never_stalled),
    ("a_stall_is_given_once", a_stall_is_given_once),
    ("a_pause_shorter_than_w_never_stalls", a_pause_shorter_than_w_never_stalls),
    ("the_judge_counts_its_verdicts_changes", the_judge_counts_its_verdicts_changes),
    ("a_thread_told_nothing_is_healthy", a_thread_told_nothing_is_healthy),
    ("a_thread_told_stalled_stands_for_nothing", a_thread_told_stalled_stands_for_nothing),
    ("a_thread_told_stalled_says_so_in_its_answers", a_thread_told_stalled_says_so_in_its_answers),
    ("a_thread_told_stalled_answers_a_call_busy", a_thread_told_stalled_answers_a_call_busy),
    ("a_thread_told_stalled_hands_its_groups_away", a_thread_told_stalled_hands_its_groups_away),
    ("told_healthy_again_a_thread_is_as_before", told_healthy_again_a_thread_is_as_before),
    ("told_says_whether_the_verdict_changed", told_says_whether_the_verdict_changed),
    (
        "a_stalled_thread_takes_no_transfer_and_asks_no_hand_back",
        a_stalled_thread_takes_no_transfer_and_asks_no_hand_back,
    ),
    ("a_stalled_leader_hands_its_group_away", a_stalled_leader_hands_its_group_away),
    ("it_hands_to_the_preferred_member_first", it_hands_to_the_preferred_member_first),
    ("else_to_the_target_with_the_highest_match", else_to_the_target_with_the_highest_match),
    ("never_to_a_follower_whose_answer_said_stalled", never_to_a_follower_whose_answer_said_stalled),
    ("never_to_a_follower_behind_the_commit", never_to_a_follower_behind_the_commit),
    ("never_to_a_follower_not_answering_now", never_to_a_follower_not_answering_now),
    ("never_to_a_draining_retiring_or_full_follower", never_to_a_draining_retiring_or_full_follower),
    ("with_no_target_it_leads_on_until_one_answers", with_no_target_it_leads_on_until_one_answers),
    ("a_healthy_leader_hands_nothing_away", a_healthy_leader_hands_nothing_away),
    ("healthy_again_it_hands_no_more", healthy_again_it_hands_no_more),
    ("one_hand_away_at_a_time", one_hand_away_at_a_time),
    ("a_change_healing_gives_goes_first", a_change_healing_gives_goes_first),
    ("a_change_in_flight_holds_the_hand_away", a_change_in_flight_holds_the_hand_away),
    ("a_gain_keeps_the_verdict", a_gain_keeps_the_verdict),
    ("a_hand_back_ask_that_can_go_goes", a_hand_back_ask_that_can_go_goes),
    ("a_kept_hint_does_not_hold_the_hand_away", a_kept_hint_does_not_hold_the_hand_away),
    ("a_kept_hints_record_goes_before_the_hand_away", a_kept_hints_record_goes_before_the_hand_away),
    ("heal_says_it_handed_the_group_away", heal_says_it_handed_the_group_away),
    ("a_preferred_member_behind_the_commit_is_passed_over", a_preferred_member_behind_the_commit_is_passed_over),
    (
        "a_tie_goes_to_the_lower_peer_id_whatever_the_answer_order",
        a_tie_goes_to_the_lower_peer_id_whatever_the_answer_order,
    ),
    ("a_healthy_leaders_transfer_is_not_handed_away", a_healthy_leaders_transfer_is_not_handed_away),
    ("a_stalled_leaders_group_stays_awake_until_handed_away", a_stalled_leaders_group_stays_awake_until_handed_away),
    ("the_judge_follows_its_plain_model", world::the_judge_follows_its_plain_model),
    (
        "at_rest_no_stalled_server_leads_a_group_a_healthy_follower_could_lead",
        world::at_rest_no_stalled_server_leads_a_group_a_healthy_follower_could_lead,
    ),
    ("no_copy_stands_while_its_thread_is_told_stalled", world::no_copy_stands_while_its_thread_is_told_stalled),
    (
        "no_transfer_goes_to_a_follower_whose_answer_said_stalled",
        world::no_transfer_goes_to_a_follower_whose_answer_said_stalled,
    ),
    ("every_group_elects_at_rest_on_stalled_votes", world::every_group_elects_at_rest_on_stalled_votes),
    ("a_pause_shorter_than_w_never_hands_anything_away", world::a_pause_shorter_than_w_never_hands_anything_away),
    ("a_call_is_answered_busy_exactly_while_told_stalled", world::a_call_is_answered_busy_exactly_while_told_stalled),
    (
        "a_thread_not_told_stands_and_wins_then_hands_the_group_away",
        world::a_thread_not_told_stands_and_wins_then_hands_the_group_away,
    ),
];

// The front's judge.

/// A new judge is healthy, has seen no take and waits on nothing, so no
/// tick, however late, stalls it.
fn a_new_watch_is_healthy_and_waits_on_nothing() -> Result<(), String> {
    let mut w = Watch::new(WAIT);
    same("the wait", w.wait_ms(), WAIT)?;
    same("the start", (w.stalled(), w.took(), w.due(), w.flips()), (false, None, NEVER, 0))?;
    for now in [0, T, T + 100 * WAIT, NEVER - 1] {
        same("a tick", w.tick(now), None)?;
    }
    same("after the ticks", (w.stalled(), w.due()), (false, NEVER))
}

/// A wait the main thread does not take for W stalls it, at the first tick
/// at or past W and not before (HEAL 2.8).
fn a_wait_not_taken_for_w_stalls() -> Result<(), String> {
    let mut w = Watch::new(WAIT);
    w.woke(T);
    same("the wait's end", w.due(), T + WAIT)?;
    same("a tick before W", w.tick(T + WAIT - 1), None)?;
    hold(!w.stalled(), "healthy before W")?;
    same("the tick at W", w.tick(T + WAIT), Some(Verdict::Stalled))?;
    same("stalled", (w.stalled(), w.due()), (true, NEVER))
}

/// A take before W ends the wait: no tick after it stalls.
fn a_take_within_w_keeps_it_healthy() -> Result<(), String> {
    let mut w = Watch::new(WAIT);
    w.woke(T);
    same("the take, healthy", w.called(TAKE, T + WAIT - 1), None)?;
    same("after the take", (w.took(), w.due()), (Some(T + WAIT - 1), NEVER))?;
    for now in [T + WAIT, T + 10 * WAIT] {
        same("a tick", w.tick(now), None)?;
    }
    hold(!w.stalled(), "healthy")
}

/// Only a take (call 2) answers: a main thread that hands in, reads or
/// asks for health but never takes is stalled at W.
fn only_a_take_answers() -> Result<(), String> {
    let mut w = Watch::new(WAIT);
    w.woke(T);
    for call in [1, 3, 4, 5, 6, 7, 8, 9] {
        same("another call", w.called(call, T + u64::from(call)), None)?;
    }
    same("the wait's end", (w.due(), w.took()), (T + WAIT, None))?;
    same("the tick at W", w.tick(T + WAIT), Some(Verdict::Stalled))
}

/// The first wait since the last take starts W; later waits move nothing,
/// so a main thread woken again and again is still judged from the first.
fn the_first_wait_since_a_take_starts_w() -> Result<(), String> {
    let mut w = Watch::new(WAIT);
    w.woke(T);
    w.woke(T + 500);
    w.woke(T + 1_500);
    same("the wait's end", w.due(), T + WAIT)?;
    same("the tick at W from the first", w.tick(T + WAIT), Some(Verdict::Stalled))
}

/// A take ends a stall at once: the take itself gives healthy, and keeps
/// its time.
fn a_take_ends_a_stall_at_once() -> Result<(), String> {
    let mut w = Watch::new(WAIT);
    w.woke(T);
    same("stalled", w.tick(T + WAIT), Some(Verdict::Stalled))?;
    same("the take", w.called(TAKE, T + WAIT + 700), Some(Verdict::Healthy))?;
    same("after the take", (w.stalled(), w.took(), w.due()), (false, Some(T + WAIT + 700), NEVER))?;
    same("a later tick", w.tick(T + 10 * WAIT), None)
}

/// After a take, the next wait starts W again from its own time.
fn a_wait_after_a_take_starts_w_again() -> Result<(), String> {
    let mut w = Watch::new(WAIT);
    w.woke(T);
    same("a take", w.called(TAKE, T + 100), None)?;
    w.woke(T + 5_000);
    same("the wait's end", w.due(), T + 5_000 + WAIT)?;
    same("a tick before W", w.tick(T + 5_000 + WAIT - 1), None)?;
    same("the tick at W", w.tick(T + 5_000 + WAIT), Some(Verdict::Stalled))
}

/// A main thread with nothing to take is idle, not stalled, however long
/// since its last take.
fn an_idle_main_thread_is_never_stalled() -> Result<(), String> {
    let mut w = Watch::new(WAIT);
    same("a take", w.called(TAKE, T), None)?;
    for k in 1..=100 {
        same("a tick", w.tick(T + k * WAIT), None)?;
    }
    same("idle", (w.stalled(), w.took()), (false, Some(T)))
}

/// A stall is given once: later ticks and waits give nothing until a take.
fn a_stall_is_given_once() -> Result<(), String> {
    let mut w = Watch::new(WAIT);
    w.woke(T);
    same("stalled", w.tick(T + WAIT), Some(Verdict::Stalled))?;
    w.woke(T + WAIT + 10);
    same("waiting on a take alone", w.due(), NEVER)?;
    for k in 1..=10 {
        same("a later tick", w.tick(T + WAIT + k * 500), None)?;
    }
    hold(w.stalled(), "still stalled")
}

/// A pause shorter than W never stalls: waits taken after up to W less a
/// millisecond, the front ticking every 5 ms, two hundred times over.
fn a_pause_shorter_than_w_never_stalls() -> Result<(), String> {
    let mut w = Watch::new(WAIT);
    let mut d = heals::Draw(7);
    let mut now = T;
    for _ in 0..200 {
        w.woke(now);
        let pause = if d.one_in(4) { WAIT - 1 } else { d.below(WAIT) };
        let take = now + pause;
        while now < take {
            same("a tick in a short pause", w.tick(now), None)?;
            now += 5;
        }
        same("the take", w.called(TAKE, take), None)?;
        now = take + d.below(50);
        same("a tick after the take", w.tick(now), None)?;
    }
    hold(!w.stalled(), "never stalled")
}

/// The judge counts the verdict's changes, either way, for health (HEAL
/// 2.8, "Health"): none while it waits or ticks with no change, one at a
/// stall, one at the take that ends it. A main thread that takes every
/// 2,010 ms, with work always waiting (a take that leaves something
/// behind gives a wait at once), the front ticking every 5 ms, flips the
/// verdict 58 times in a minute.
fn the_judge_counts_its_verdicts_changes() -> Result<(), String> {
    let mut w = Watch::new(WAIT);
    same("a new judge", w.flips(), 0)?;
    w.woke(T);
    w.tick(T + WAIT - 1);
    same("before W", w.flips(), 0)?;
    w.tick(T + WAIT);
    w.tick(T + WAIT + 5);
    w.woke(T + WAIT + 6);
    same("stalled", w.flips(), 1)?;
    w.called(TAKE, T + WAIT + 10);
    w.called(TAKE, T + WAIT + 20);
    same("healthy again", w.flips(), 2)?;
    let mut w = Watch::new(WAIT);
    let (mut now, mut next) = (0, 2_010);
    w.woke(0);
    while now < 60_000 {
        now += 5;
        w.tick(now);
        if now >= next {
            w.called(TAKE, now);
            w.woke(now);
            next = now + 2_010;
        }
    }
    same("a minute of takes every 2,010 ms", w.flips(), 58)
}

// A thread's verdict.

/// A thread told nothing is healthy: its copies stand, its answers say
/// healthy, its calls go up, its leaders hand nothing away.
fn a_thread_told_nothing_is_healthy() -> Result<(), String> {
    let t = Told::new();
    same(
        "a new thread",
        (t.stalled(), t.stands(), t.hands_away(), t.keeps_awake(), t.unhealthy(), t.busy()),
        (false, true, false, false, false, false),
    )
}

/// `watchdog.2`: a thread told stalled stands for no group it follows.
fn a_thread_told_stalled_stands_for_nothing() -> Result<(), String> {
    let t = told(Verdict::Stalled);
    same("told stalled", (t.stalled(), t.stands()), (true, false))
}

/// `watchdog.3`: a thread told stalled says so in each `APPENDED` its
/// copies send, bit 5, and a healthy one does not; the leader reads it.
fn a_thread_told_stalled_says_so_in_its_answers() -> Result<(), String> {
    let said = |t: &Told| -> Result<bool, String> {
        let a = Appended {
            head: Head {
                group: Group { resource: [7; 16], group: 0 },
                incarnation: 0,
                from: peer(B),
                to: peer(A),
                term: 3,
            },
            index: 12,
            hint_index: 0,
            hint_term: 0,
            kind: Kind::Entries,
            refused: false,
            context: None,
            unhealthy: t.unhealthy(),
        };
        let mut m = Vec::new();
        raft::put_appended(&mut m, &a).map_err(|e| format!("{e:?}"))?;
        let read = raft::read(m[0], m[1], &m[6..], raft::MOST).map_err(|e| format!("{e:?}"))?;
        let Raft::Appended(b) = read else { return Err("the answer reads back as another verb".into()) };
        hold(b.index == 12, "the answer reads back")?;
        Ok(b.unhealthy)
    };
    same("a healthy thread's answer", said(&Told::new())?, false)?;
    same("a stalled thread's answer", said(&told(Verdict::Stalled))?, true)
}

/// `error-shape.4`, the kernel's half: a thread told stalled answers a call
/// or an app-rule write `busy` in place of handing it up.
fn a_thread_told_stalled_answers_a_call_busy() -> Result<(), String> {
    same("busy", (Told::new().busy(), told(Verdict::Stalled).busy()), (false, true))
}

/// `watchdog.1`: a thread told stalled hands away each group it leads.
fn a_thread_told_stalled_hands_its_groups_away() -> Result<(), String> {
    same("hands away", (Told::new().hands_away(), told(Verdict::Stalled).hands_away()), (false, true))
}

/// Told healthy again, a thread is as it was before the stall.
fn told_healthy_again_a_thread_is_as_before() -> Result<(), String> {
    let mut t = told(Verdict::Stalled);
    t.told(Verdict::Healthy);
    same("healthy again", t, Told::new())?;
    same(
        "its reads",
        (t.stalled(), t.stands(), t.hands_away(), t.keeps_awake(), t.unhealthy(), t.busy()),
        (false, true, false, false, false, false),
    )
}

/// `Told::told` says whether the verdict changed, so Node tells each copy's
/// heal only at a change.
fn told_says_whether_the_verdict_changed() -> Result<(), String> {
    let mut t = Told::new();
    let got = [
        t.told(Verdict::Healthy),
        t.told(Verdict::Stalled),
        t.told(Verdict::Stalled),
        t.told(Verdict::Healthy),
        t.told(Verdict::Healthy),
    ];
    same("changes", got, [false, true, false, true, false])
}

/// `watchdog.2` at HEAL 2.6's sites, given the verdict as told: a stalled
/// thread drops a `TIMEOUT-NOW` and its preferred copy does not ask for
/// the leadership back; a healthy one takes it and starts to settle.
fn a_stalled_thread_takes_no_transfer_and_asks_no_hand_back() -> Result<(), String> {
    let p = Pull::new(SETTLE, WON);
    same(
        "a TIMEOUT-NOW",
        (p.takes(false, false, Told::new().stalled()), p.takes(false, false, told(Verdict::Stalled).stalled())),
        (true, false),
    )?;
    let state = |t: &Told| {
        let mut p = Pull::new(SETTLE, WON);
        let f = PullFacts {
            now: NOW,
            me: peer(B),
            preferred: peer(B),
            voter: true,
            leader: peer(A),
            applied: 12,
            commit: 12,
            leaving: false,
            stalled: t.stalled(),
        };
        let out = p.step(&f);
        (out, p.state())
    };
    same("a healthy preferred copy", state(&Told::new()), (None, PullState::Settling { since: NOW }))?;
    same("a stalled preferred copy", state(&told(Verdict::Stalled)), (None, PullState::Idle))
}

// The hand-away (`watchdog.1`), on healing's worlds: `A` leads, its heal
// told stalled through a thread's verdict as Node tells it.

/// The world built, its leader's heal told the verdict `v` as Node tells
/// it.
fn built(w: &heals::W, v: Verdict) -> Built {
    let mut b = w.build();
    b.heal.stalled(told(v).hands_away());
    b
}

/// The step at [`NOW`] on `w`, its leader told stalled.
fn away(w: &heals::W) -> Got {
    built(w, Verdict::Stalled).step(NOW)
}

/// A stalled leader of a healthy group hands it away by a transfer with
/// no hand-back bit. The preferred member is the leader itself, so the
/// target is the follower with the highest match, the lower peer id first
/// among equals.
fn a_stalled_leader_hands_its_group_away() -> Result<(), String> {
    same("the step", away(&healthy()), Got::Transfer(B, false))
}

/// The preferred member the home table names goes first, when it is a
/// target.
fn it_hands_to_the_preferred_member_first() -> Result<(), String> {
    same("the step", away(&heals::W { preferred: Some(C), ..healthy() }), Got::Transfer(C, false))
}

/// Else the target with the highest match: five voters, the commit at the
/// third highest, `E` behind it, `C` ahead of `B` and `D`.
fn else_to_the_target_with_the_highest_match() -> Result<(), String> {
    let five = [A, B, C, D, E];
    let w = heals::W {
        voters: five.to_vec(),
        placement: five.to_vec(),
        record: Some(updated(&five, &[], &five, 10)),
        applied: 13,
        commit: 13,
        ..healthy()
    }
    .answer(B, 13, Some(0))
    .answer(C, 14, Some(0))
    .answer(D, 13, Some(0))
    .answer(E, 12, Some(0));
    same("the step", away(&w), Got::Transfer(C, false))
}

/// `watchdog.2`'s site at the leader: never to a follower whose last answer
/// said its main thread is stalled; with every follower so, none.
fn never_to_a_follower_whose_answer_said_stalled() -> Result<(), String> {
    same("B stalled", away(&heals::W { stalled: vec![B], ..healthy() }), Got::Transfer(C, false))?;
    same("both stalled", away(&heals::W { stalled: vec![B, C], ..healthy() }), Got::Wait)
}

/// Never to a follower that does not hold the commit index.
fn never_to_a_follower_behind_the_commit() -> Result<(), String> {
    same("B behind", away(&healthy().answer(B, 11, Some(0))), Got::Transfer(C, false))?;
    same("both behind", away(&healthy().answer(B, 11, Some(0)).answer(C, 10, Some(0))), Got::Wait)
}

/// Never to a follower whose last answer is older than two heartbeat
/// intervals, or that never answered.
fn never_to_a_follower_not_answering_now() -> Result<(), String> {
    same("B late", away(&healthy().answer(B, 12, Some(ANSWER + 1))), Got::Transfer(C, false))?;
    same("B silent", away(&healthy().answer(B, 12, None)), Got::Transfer(C, false))
}

/// Never to a follower that says draining or retiring (`planner-hints.6`),
/// or whose disk is full.
fn never_to_a_draining_retiring_or_full_follower() -> Result<(), String> {
    for says in [DRAINING, RETIRING, FULL] {
        same("B says so", away(&healthy().says(B, says)), Got::Transfer(C, false))?;
    }
    Ok(())
}

/// With no target the leader leads on, not at rest, so an answer that
/// makes a target moves it at the next step.
fn with_no_target_it_leads_on_until_one_answers() -> Result<(), String> {
    let mut b = built(&heals::W { stalled: vec![B, C], ..healthy() }, Verdict::Stalled);
    same("no target", b.step(NOW), Got::Wait)?;
    same("a tick", b.tick(NOW + 5), Got::Wait)?;
    b.heal.answer(peer(B), 12, false, NOW + 10);
    same("B answers healthy", b.tick(NOW + 10), Got::Transfer(B, false))
}

/// A healthy leader of a healthy group hands nothing away: it rests.
fn a_healthy_leader_hands_nothing_away() -> Result<(), String> {
    same("the step", built(&healthy(), Verdict::Healthy).step(NOW), Got::Rest)
}

/// Told healthy again, it hands nothing more away and rests, and says it
/// handed nothing since.
fn healthy_again_it_hands_no_more() -> Result<(), String> {
    let mut b = built(&healthy(), Verdict::Stalled);
    same("stalled", b.step(NOW), Got::Transfer(B, false))?;
    b.heal.stalled(Told::new().hands_away());
    hold(!b.heal.handed(), "nothing handed since it was told healthy")?;
    for p in [B, C] {
        b.heal.answer(peer(p), 12, false, NOW + WON);
    }
    same("healthy again, past won", b.step(NOW + WON), Got::Rest)
}

/// One hand-away at a time: none while the last may still run, `won`, and
/// once that has passed, another.
fn one_hand_away_at_a_time() -> Result<(), String> {
    let mut b = built(&healthy(), Verdict::Stalled);
    same("the first", b.step(NOW), Got::Transfer(B, false))?;
    same("at once after", b.step(NOW + 1), Got::Wait)?;
    for p in [B, C] {
        b.heal.answer(peer(p), 12, false, NOW + WON - 1);
    }
    same("just inside won", b.step(NOW + WON - 1), Got::Wait)?;
    for p in [B, C] {
        b.heal.answer(peer(p), 12, false, NOW + WON);
    }
    same("at won", b.step(NOW + WON), Got::Transfer(B, false))
}

/// Healing's changes go first (HEAL 2.6's place): a group with a gone voter
/// and a spare gives, told stalled, the change it gives when healthy.
fn a_change_healing_gives_goes_first() -> Result<(), String> {
    let w = healthy().st(C, heals::St::Gone).st(D, heals::St::Up(0));
    let healthy_step = built(&w, Verdict::Healthy).step(NOW);
    hold(!matches!(healthy_step, Got::Rest | Got::Wait | Got::Transfer(..)), "the world heals")?;
    same("told stalled", away(&w), healthy_step)
}

/// A change in flight holds the hand-away, as it holds every transfer.
fn a_change_in_flight_holds_the_hand_away() -> Result<(), String> {
    same("a change in flight", away(&heals::W { busy: Some(13), ..healthy() }), Got::Wait)?;
    let mut b = built(&heals::W { busy: Some(13), ..healthy() }, Verdict::Stalled);
    same("in flight", b.step(NOW), Got::Wait)?;
    b.applied = 13;
    b.commit = 13;
    for p in [B, C] {
        b.heal.answer(peer(p), 13, false, NOW + 10);
    }
    same("applied", b.step(NOW + 10), Got::Transfer(B, false))
}

/// A gain keeps the verdict: a heal told stalled that gains the group
/// again, its log at 12, hands it away once that entry is applied.
fn a_gain_keeps_the_verdict() -> Result<(), String> {
    let mut b = built(&healthy(), Verdict::Stalled);
    b.heal.lead(12);
    for p in [B, C] {
        b.heal.answer(peer(p), 12, false, NOW);
    }
    same("after the gain", b.step(NOW), Got::Transfer(B, false))
}

/// A hand-back ask its asker can take goes as it would, with its bit: the
/// group goes to a healthy target either way.
fn a_hand_back_ask_that_can_go_goes() -> Result<(), String> {
    same("the ask", away(&heals::W { preferred: Some(C), ask: Some((C, 0)), ..healthy() }), Got::Transfer(C, true))
}

/// A lead hint kept until the home table names its machine does not hold
/// the hand-away once its record has gone: a stalled leader does not wait
/// on the table. The record went while healthy; told stalled, the leader
/// hands the group away at once.
fn a_kept_hint_does_not_hold_the_hand_away() -> Result<(), String> {
    let mut b = built(&heals::W { lead_hint: Some(C), ..healthy() }, Verdict::Healthy);
    same("healthy: the record", b.step(NOW), Got::Hint(C))?;
    b.heal.stalled(told(Verdict::Stalled).hands_away());
    same("told stalled, the table not naming C yet", b.step(NOW + 1), Got::Transfer(B, false))
}

/// While stalled, a kept hint's record that has never gone goes before the
/// hand-away (HEAL 2.8): the record at one step, the transfer at the next,
/// also when the hint names the hand-away's own target. Sent after the
/// hand-away, the record would be lost whenever the target won first,
/// and the hint with it. A group the home table holds no record of has
/// no table to name the hint in: its hint does not hold the hand-away.
fn a_kept_hints_record_goes_before_the_hand_away() -> Result<(), String> {
    for h in [C, B] {
        let mut b = built(&heals::W { lead_hint: Some(h), ..healthy() }, Verdict::Stalled);
        same("the record first", b.step(NOW), Got::Hint(h))?;
        same("then the hand-away", b.step(NOW + 1), Got::Transfer(B, false))?;
    }
    let w = heals::W { record: None, lead_hint: Some(C), ..healthy() };
    same("no record of the group", away(&w), Got::Transfer(B, false))
}

/// The heal says it handed the group away since it was last told: not
/// before its transfer, and not once told again.
fn heal_says_it_handed_the_group_away() -> Result<(), String> {
    let mut b = built(&healthy(), Verdict::Stalled);
    hold(!b.heal.handed(), "nothing handed before the step")?;
    same("the step", b.step(NOW), Got::Transfer(B, false))?;
    hold(b.heal.handed(), "handed after the transfer")?;
    b.heal.stalled(Told::new().hands_away());
    hold(!b.heal.handed(), "not once told healthy")?;
    b.heal.stalled(told(Verdict::Stalled).hands_away());
    hold(!b.heal.handed(), "not when told stalled again, before a transfer")
}

/// The preferred member is taken only as a target: one behind the commit,
/// or not answering now, is passed over for the target with the highest
/// match (HEAL 2.8, `.1`), though it says neither draining nor stalled.
fn a_preferred_member_behind_the_commit_is_passed_over() -> Result<(), String> {
    let pref = || heals::W { preferred: Some(C), ..healthy() };
    same("C preferred, at the commit", away(&pref()), Got::Transfer(C, false))?;
    same("C preferred, behind the commit", away(&pref().answer(C, 11, Some(0))), Got::Transfer(B, false))?;
    same("C preferred, not answering now", away(&pref().answer(C, 12, Some(ANSWER + 1))), Got::Transfer(B, false))
}

/// Among targets of an equal match, the lower peer id goes first, whatever
/// order their answers came in: `C` answers before `B`, both at the
/// commit, and the group goes to `B`.
fn a_tie_goes_to_the_lower_peer_id_whatever_the_answer_order() -> Result<(), String> {
    let mut b = built(&healthy().answer(B, 12, None), Verdict::Stalled);
    b.heal.answer(peer(B), 12, false, NOW);
    same("C answered first, then B", b.step(NOW), Got::Transfer(B, false))
}

/// `Heal::handed` counts only a transfer given for the stall: a healthy
/// leader's hand-back and a lead hint's transfer leave it false.
fn a_healthy_leaders_transfer_is_not_handed_away() -> Result<(), String> {
    let mut b = built(&heals::W { preferred: Some(C), ask: Some((C, 0)), ..healthy() }, Verdict::Healthy);
    same("a hand-back", b.step(NOW), Got::Transfer(C, true))?;
    hold(!b.heal.handed(), "not handed after a healthy leader's hand-back")?;
    let mut b = built(&heals::W { preferred: Some(C), lead_hint: Some(C), ..healthy() }, Verdict::Healthy);
    same("a lead hint's transfer", b.step(NOW), Got::Transfer(C, false))?;
    hold(!b.heal.handed(), "not handed after a healthy leader's hint")
}

/// `watchdog.1`, a line of it (HEAL 2.8, "What Node does after HT"; 2.9's
/// `Facts`): while a copy leads and its thread is told stalled, Node gives
/// quiet's busy fact as true (`Told::keeps_awake`), so the group never
/// goes quiet before it is handed away. Its leader, `A`, wired as Node
/// wires it: a tick each heartbeat while its quiet state ticks it, none
/// once quiet; awake, it heartbeats and each follower answers. Told
/// healthy, the group goes quiet at its second idle tick. Told stalled,
/// with every follower's last answer stalled until 5 s, it stays awake,
/// hands the group to `B` once `B` answers healthy, and, that transfer
/// dropped (Raft's in flight for `election.ms`, then given up), again
/// after `won`. A stalled leader that went quiet, at once or once its
/// first transfer was given up, would never hand the group away.
fn a_stalled_leaders_group_stays_awake_until_handed_away() -> Result<(), String> {
    const BEAT: u64 = 100;
    const ELECTION: u64 = 500;
    same("the read", (Told::new().keeps_awake(), told(Verdict::Stalled).keeps_awake()), (false, true))?;
    // The ticks it was awake, and each transfer's time from `NOW`.
    let run = |t: &Told, healthy_at: u64, until: u64| -> (u64, Vec<u64>) {
        let mut b = heals::W { stalled: vec![B, C], ..healthy() }.build();
        b.heal.stalled(t.hands_away());
        let mut q = Quiet::new(peer(A), ELECTION);
        q.voters(&[peer(B), peer(C)]);
        let mut fx = quiet::Fx::new();
        let (mut awake, mut transfers, mut moving) = (0, Vec::new(), 0);
        let mut now = NOW;
        while now <= until {
            if q.ticks() {
                awake += 1;
                for p in [B, C] {
                    b.heal.answer(peer(p), 12, now < healthy_at, now);
                }
                if let Got::Transfer(..) = b.tick(now) {
                    transfers.push(now - NOW);
                    moving = now + ELECTION;
                }
                let f = quiet::Facts {
                    term: 3,
                    lead: peer(A),
                    commit: 12,
                    last: 12,
                    last_term: 3,
                    busy: now < moving || t.keeps_awake(),
                    matches: &[12, 12],
                };
                q.tick(now, &f, &[Some(now), Some(now)], &mut fx);
            }
            now += BEAT;
        }
        (awake, transfers)
    };
    same("told healthy: quiet at the second tick", run(&Told::new(), NOW, NOW + 10_000), (2, Vec::new()))?;
    let (awake, transfers) = run(&told(Verdict::Stalled), NOW + 5_000, NOW + 5_000 + WON);
    same("told stalled, its followers stalled until 5 s: the transfers", transfers, vec![5_000, 5_000 + WON])?;
    same("awake throughout", awake, (5_000 + WON) / BEAT + 1)?;
    let (_, transfers) = run(&told(Verdict::Stalled), NOW, NOW + 2 * WON);
    same("told stalled, its first transfer dropped: the transfers", transfers, vec![0, WON, 2 * WON])
}
