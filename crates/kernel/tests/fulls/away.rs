//! A short leader (HEAL 2.11, "Its outputs"), on healing's worlds
//! (`heals`): while its thread is short or low (`Heal::short`), a step
//! that leads hands the group to a voter with room by the watchdog's
//! hand-away (2.8): to the preferred member if it is a target, else to the
//! target voter with the highest match; with none it leads on and waits.
//! `A` leads; a row tells its heal short as Node does, at each change of
//! its thread's level.

use kernel::members::{self, FULL};
use kernel::stop::Kind;

use super::{hold, same, Row};
use crate::heals::{self, healthy, peer, Built, Got, B, C, NOW, WON};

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
];
