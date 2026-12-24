//! A short leader (HEAL 2.11, "Its outputs"), on healing's worlds
//! (`heals`): while its thread is short or low (`Heal::short`), a step
//! that leads hands the group to a voter with room by the watchdog's
//! hand-away (2.8): to the preferred member if it is a target, else to the
//! target voter with the highest match; with none it leads on and waits.
//! `A` leads; a row tells its heal short as Node does, at each change of
//! its thread's level.

use kernel::full::Space;
use kernel::heal::Heal;
use kernel::members::{self, DRAINING, FULL};
use kernel::quiet::{self, Quiet};
use kernel::stop::Kind;

use super::{hold, same, space, Level, Row, THRESHOLD};
use crate::heals::{self, healthy, peer, Built, Got, A, B, C, NOW, OPTS, WON};

/// The world built, its leader's heal told short or not.
fn built(w: &heals::W, short: bool) -> Built {
    let mut b = w.build();
    b.heal.short(short);
    b
}

/// The step at [`NOW`] on `w`, its leader's thread short.
fn away(w: &heals::W) -> Got {
    built(w, true).step(NOW)
}

/// A short leader of a healthy group hands it away by a transfer with no
/// hand-back bit. The preferred member is the leader itself, so the
/// target is the voter with the highest match, the lower peer id first.
fn a_short_leader_hands_its_group_to_a_voter_with_room() -> Result<(), String> {
    same("the step", away(&healthy()), Got::Transfer(B, false))
}

/// The preferred member the home table names goes first, when it is a
/// target.
fn a_short_leader_hands_to_the_preferred_member_first() -> Result<(), String> {
    same("the step", away(&heals::W { preferred: Some(C), ..healthy() }), Got::Transfer(C, false))
}

/// Never to a voter whose pings say full, the preferred member too: with
/// every other voter full, none.
fn a_short_leader_never_hands_to_a_voter_whose_pings_say_full() -> Result<(), String> {
    same("B full", away(&healthy().says(B, FULL)), Got::Transfer(C, false))?;
    same(
        "C preferred and full",
        away(&heals::W { preferred: Some(C), ..healthy() }.says(C, FULL)),
        Got::Transfer(B, false),
    )?;
    same("both full", away(&healthy().says(B, FULL).says(C, FULL)), Got::Wait)
}

/// With no voter with room the leader leads on, not at rest, so a ping
/// that frees a voter moves it at the next tick.
fn a_short_leader_with_no_target_leads_on_and_waits() -> Result<(), String> {
    let mut b = built(&healthy().says(B, FULL).says(C, FULL), true);
    same("no target", b.step(NOW), Got::Wait)?;
    same("a tick", b.tick(NOW + 5), Got::Wait)?;
    let n = b.machines.server(peer(C)).ok_or("C has a row")?;
    let mut fx = members::Fx::new();
    b.machines.ping(n, 0, NOW + 10, &mut fx);
    b.heal.answer(peer(C), 12, false, NOW + 10);
    same("C freed", b.tick(NOW + 10), Got::Transfer(C, false))
}

/// A leader whose thread has room hands nothing away and rests; told room
/// again after a hand-away, it hands nothing more.
fn a_leader_with_room_hands_nothing_away() -> Result<(), String> {
    same("room", built(&healthy(), false).step(NOW), Got::Rest)?;
    let mut b = built(&healthy(), true);
    same("short", b.step(NOW), Got::Transfer(B, false))?;
    b.heal.short(false);
    for p in [B, C] {
        b.heal.answer(peer(p), 12, false, NOW + WON);
    }
    same("room again, past won", b.step(NOW + WON), Got::Rest)
}

/// One hand-away at a time: none while the last may still run, `won`, and
/// once that has passed, another.
fn a_short_leader_hands_one_group_away_at_a_time() -> Result<(), String> {
    let mut b = built(&healthy(), true);
    same("the first", b.step(NOW), Got::Transfer(B, false))?;
    same("at once after", b.step(NOW + 1), Got::Wait)?;
    for p in [B, C] {
        b.heal.answer(peer(p), 12, false, NOW + WON);
    }
    same("at won", b.step(NOW + WON), Got::Transfer(B, false))
}

/// A kept lead hint's record that has never gone goes first, as before the
/// watchdog's hand-away (HEAL 2.8), so the hint outlives the leadership.
fn a_kept_hint_s_record_goes_before_a_short_leader_s_hand_away() -> Result<(), String> {
    let mut b = built(&heals::W { lead_hint: Some(C), ..healthy() }, true);
    same("the record first", b.step(NOW), Got::Hint(C))?;
    same("then the hand-away", b.step(NOW + 1), Got::Transfer(B, false))
}

/// A short leader's hand-away is not the watchdog's: `Heal::handed`, the
/// groups handed away for a stalled main thread, stays false.
fn a_short_leader_s_hand_away_is_not_the_watchdog_s() -> Result<(), String> {
    let mut b = built(&healthy(), true);
    same("the step", b.step(NOW), Got::Transfer(B, false))?;
    hold(!b.heal.handed(), "the watchdog's count took a short leader's hand-away")
}

/// A gain keeps the level: a heal told short that gains the group again,
/// its log at 12, hands it away once that entry is applied.
fn a_gain_keeps_a_short_leader_s_level() -> Result<(), String> {
    let mut b = built(&healthy(), true);
    b.heal.lead(12);
    for p in [B, C] {
        b.heal.answer(peer(p), 12, false, NOW);
    }
    same("after the gain", b.step(NOW), Got::Transfer(B, false))
}

/// A stopping leader that is short hands over as a stop does (HEAL 2.7):
/// once the group's calls at it have ended, not before.
fn a_stopping_short_leader_hands_over_once_its_calls_end() -> Result<(), String> {
    let mut b = built(&healthy(), true);
    b.heal.stopping(Some(Kind::Drain));
    b.heal.calls(true);
    same("its calls run", b.step(NOW), Got::Wait)?;
    b.heal.calls(false);
    same("its calls ended", b.step(NOW + 1), Got::Transfer(B, false))
}

/// A heal Node makes while its thread is short is told before its first
/// step (HEAL 2.11, as 2.8 has it for the watchdog's verdict): a short
/// server can win an election, or boot on a full disk. Told before its
/// gain, its first step hands the group away.
fn a_heal_told_short_before_its_first_step_hands_away() -> Result<(), String> {
    let mut b = built(&healthy(), false);
    b.heal = Heal::new(OPTS);
    b.heal.short(true);
    b.heal.lead(12);
    for p in [B, C] {
        b.heal.answer(peer(p), 12, false, NOW);
    }
    same("its first step", b.step(NOW), Got::Transfer(B, false))
}

/// A heal at rest told short wakes: the next tick hands the group away,
/// though no other input came.
fn a_heal_at_rest_told_short_hands_away_at_the_next_tick() -> Result<(), String> {
    let mut b = built(&healthy(), false);
    same("room", b.step(NOW), Got::Rest)?;
    b.heal.short(true);
    same("told short, a tick", b.tick(NOW + 1), Got::Transfer(B, false))
}

/// A change in flight holds a short leader's hand-away, as it holds every
/// transfer (HEAL 2.6's place): the step waits, and once the change is
/// applied the group is handed away.
fn a_change_in_flight_holds_a_short_leader_s_hand_away() -> Result<(), String> {
    let mut b = built(&heals::W { busy: Some(13), ..healthy() }, true);
    same("in flight", b.step(NOW), Got::Wait)?;
    (b.applied, b.commit) = (13, 13);
    for p in [B, C] {
        b.heal.answer(peer(p), 13, false, NOW + 1);
    }
    same("applied", b.step(NOW + 1), Got::Transfer(B, false))
}

/// A leader both stopping and short with no voter left to take its group,
/// every other voter draining, rests as a stop alone does (HEAL 2.11 and
/// 2.7): it hands nothing over and does not wait.
fn a_stopping_short_leader_with_no_voter_left_rests_as_a_stop_does() -> Result<(), String> {
    let w = healthy().says(B, DRAINING).says(C, DRAINING);
    let step = |short: bool| {
        let mut b = built(&w, short);
        b.heal.stopping(Some(Kind::Drain));
        b.heal.calls(false);
        b.step(NOW)
    };
    same("stopping alone, then stopping and short", (step(false), step(true)), (Got::Rest, Got::Rest))
}

/// A short leader's group stays awake until it is handed away (HEAL 2.11,
/// 2.9): Node gives quiet's busy fact as true on each copy it leads while
/// its thread is short or low (`Space::keeps_awake`), so its Raft ticks,
/// its followers answer, and its heal steps. Here each transfer is
/// dropped (Raft's in flight for `election.ms`, then given up), and the
/// leader hands the group away again after each `won`. With quiet's busy
/// fact its Raft's own alone, the group went quiet once the first
/// transfer was given up, its followers sent no more answers, so no voter
/// answered now, and the group was never handed away.
fn a_short_leader_s_group_stays_awake_until_handed_away() -> Result<(), String> {
    const BEAT: u64 = 100;
    const ELECTION: u64 = 500;
    let mut short = space();
    short.post(THRESHOLD, 0);
    // Each transfer's time from `NOW`.
    let run = |s: &Space, until: u64| -> Vec<u64> {
        let mut b = built(&healthy(), s.level() != Level::Room);
        let mut q = Quiet::new(peer(A), ELECTION);
        q.voters(&[peer(B), peer(C)]);
        let mut fx = quiet::Fx::new();
        let (mut transfers, mut moving) = (Vec::new(), 0);
        let mut now = NOW;
        while now <= until {
            if q.ticks() {
                for p in [B, C] {
                    b.heal.answer(peer(p), 12, false, now);
                }
                if let Got::Transfer(..) = b.tick(now) {
                    transfers.push(now - NOW);
                    moving = now + ELECTION;
                }
                let busy = now < moving || s.keeps_awake();
                let f = quiet::Facts {
                    term: 3,
                    lead: peer(A),
                    commit: 12,
                    last: 12,
                    last_term: 3,
                    busy,
                    matches: &[12, 12],
                };
                q.tick(now, &f, &[Some(now), Some(now)], &mut fx);
            }
            now += BEAT;
        }
        transfers
    };
    same("room: nothing handed", run(&space(), NOW + 10_000), Vec::new())?;
    same("short, each transfer dropped: the transfers", run(&short, NOW + 2 * WON), vec![0, WON, 2 * WON])?;
    same("the read", (space().keeps_awake(), short.keeps_awake()), (false, true))
}

pub const ROWS: &[(&str, Row)] = &[
    ("a_short_leader_hands_its_group_to_a_voter_with_room", a_short_leader_hands_its_group_to_a_voter_with_room),
    ("a_short_leader_hands_to_the_preferred_member_first", a_short_leader_hands_to_the_preferred_member_first),
    (
        "a_short_leader_never_hands_to_a_voter_whose_pings_say_full",
        a_short_leader_never_hands_to_a_voter_whose_pings_say_full,
    ),
    ("a_short_leader_with_no_target_leads_on_and_waits", a_short_leader_with_no_target_leads_on_and_waits),
    ("a_leader_with_room_hands_nothing_away", a_leader_with_room_hands_nothing_away),
    ("a_short_leader_hands_one_group_away_at_a_time", a_short_leader_hands_one_group_away_at_a_time),
    (
        "a_kept_hint_s_record_goes_before_a_short_leader_s_hand_away",
        a_kept_hint_s_record_goes_before_a_short_leader_s_hand_away,
    ),
    ("a_short_leader_s_hand_away_is_not_the_watchdog_s", a_short_leader_s_hand_away_is_not_the_watchdog_s),
    ("a_gain_keeps_a_short_leader_s_level", a_gain_keeps_a_short_leader_s_level),
    ("a_stopping_short_leader_hands_over_once_its_calls_end", a_stopping_short_leader_hands_over_once_its_calls_end),
    ("a_heal_told_short_before_its_first_step_hands_away", a_heal_told_short_before_its_first_step_hands_away),
    ("a_heal_at_rest_told_short_hands_away_at_the_next_tick", a_heal_at_rest_told_short_hands_away_at_the_next_tick),
    ("a_change_in_flight_holds_a_short_leader_s_hand_away", a_change_in_flight_holds_a_short_leader_s_hand_away),
    (
        "a_stopping_short_leader_with_no_voter_left_rests_as_a_stop_does",
        a_stopping_short_leader_with_no_voter_left_rests_as_a_stop_does,
    ),
    ("a_short_leader_s_group_stays_awake_until_handed_away", a_short_leader_s_group_stays_awake_until_handed_away),
];
