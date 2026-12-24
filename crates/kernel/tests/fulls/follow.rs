//! A full follower (HEAL 2.11, F-20), on healing's worlds (`heals`): a
//! follower whose pings say full does not answer now, so healing does not
//! promote it nor count it as holding the commit; one whose pings have said
//! full for longer than `evict.after` is gone to healing, as a silent one
//! is; and a full leader leads on.

use kernel::full;
use kernel::members::{self, Change, Machines, FULL, RETIRING};

use super::*;
use crate::heals::{
    founding, healthy, model, peer, step, updated, who, Built, Got, St, A, AGAIN, B, C, D, EVICT, LEAVE, NOW, T0, W,
};

/// One voter, `A`, placed with `B` and `C`, which are not in the config.
fn grown() -> W {
    W {
        voters: vec![A],
        placement: vec![A, B, C],
        placed_at: 3,
        config_at: 1,
        applied: 3,
        commit: 3,
        record: Some(updated(&[A], &[], &[A, B, C], 3)),
        ..founding()
    }
}

/// Two voters, `A` leading and `B`, and `C` a learner that holds the
/// commit and answers now: the step promotes it.
fn two_and_a_learner() -> W {
    W { voters: vec![A, B], learners: vec![C], config_at: 6, applied: 6, commit: 6, ..grown() }
}

/// Four voters, the placement leaving `D` out: the step removes `D` once
/// the others hold the commit and answer now.
fn four() -> W {
    W {
        voters: vec![A, B, C, D],
        config_at: 14,
        applied: 14,
        commit: 14,
        record: Some(updated(&[A, B, C, D], &[], &[A, B, C], 14)),
        ..healthy()
    }
}

/// One voter and one placed learner, `B`.
fn one_and_a_learner() -> W {
    W {
        voters: vec![A],
        learners: vec![B],
        placement: vec![A, B],
        config_at: 4,
        applied: 4,
        commit: 4,
        record: Some(updated(&[A], &[B], &[A, B], 4)),
        ..founding()
    }
}

/// At `now`, each machine of `w` but this server pings with its own flags
/// but those `says` names, which ping with theirs; each follower answers
/// holding the commit; and the table ticks.
fn live_at(b: &mut Built, w: &W, now: u64, says: &[(u8, u8)]) {
    let mut fx = members::Fx::new();
    for l in w.others() {
        let flags = says.iter().find(|(x, _)| *x == l).map_or(w.m(l).says, |(_, f)| *f);
        if let Some(n) = b.machines.server(peer(l)) {
            b.machines.ping(n, flags, now, &mut fx);
        }
    }
    for &l in w.voters.iter().chain(&w.learners).filter(|&&l| l != w.me) {
        b.heal.answer(peer(l), b.commit, false, now);
    }
    b.machines.tick(now, &mut fx);
}

/// The full learner of [`two_and_a_learner`], caught up, is not promoted:
/// the step gives what the plain model gives for a learner that does not
/// answer now.
fn a_full_learner_caught_up_is_not_promoted() -> Result<(), String> {
    let w = two_and_a_learner();
    same("not full", step(&w), Got::Promote(C))?;
    let full = w.says(C, FULL);
    let got = step(&full);
    hold(got != Got::Promote(C), "the full learner is promoted")?;
    same("full", got, model(&full))
}

/// A full voter caught up is not counted as holding the commit: the
/// surplus removal waits for it.
fn a_full_voter_caught_up_holds_back_a_surplus_removal() -> Result<(), String> {
    same("not full", step(&four()), Got::Remove(D))?;
    same("B full", step(&four().says(B, FULL)), Got::Wait)
}

/// A full voter does not answer now for a leave either (HEAL 2.7): of
/// three voters, `B` leaving and `C` full, the voters left that answer
/// are `A` alone, no majority, so `B` has no yes; past `leave.ms`, `C` is
/// removed as a voter that does not answer is.
fn a_full_voter_does_not_answer_for_a_leave() -> Result<(), String> {
    let asked = |w: &W, age: u64| {
        let mut b = w.build();
        b.heal.leave(peer(B), NOW - age, LEAVE);
        b
    };
    let w = healthy().says(B, RETIRING);
    let mut b = asked(&w, 0);
    b.step(NOW);
    same("not full: the yes", b.heal.yes(), Some((peer(B), 12)))?;
    let w = w.says(C, FULL);
    let mut b = asked(&w, 0);
    same("C full: the step", b.step(NOW), Got::Wait)?;
    same("C full: the yes", b.heal.yes(), None)?;
    same("C full, past leave.ms", asked(&w, LEAVE).step(NOW), Got::Remove(C))
}

/// A learner that says full and retiring together is not promoted either.
fn a_learner_full_and_retiring_is_not_promoted() -> Result<(), String> {
    hold(step(&two_and_a_learner().says(C, FULL | RETIRING)) != Got::Promote(C), "promoted")
}

/// The table of machines keeps when a machine's pings first said full,
/// while they still say it, and forgets it at the first that does not.
fn the_table_keeps_when_a_machine_first_said_full() -> Result<(), String> {
    let mut b = healthy().build();
    let n = b.machines.server(peer(C)).ok_or("C has a row")?;
    let mut fx = members::Fx::new();
    let full_at = |b: &Built| b.machines.get(n).and_then(|m| m.full);
    same("before", full_at(&b), None)?;
    b.machines.ping(n, FULL, NOW + 10, &mut fx);
    same("first full", full_at(&b), Some(NOW + 10))?;
    b.machines.ping(n, FULL, NOW + 20, &mut fx);
    same("full again", full_at(&b), Some(NOW + 10))?;
    b.machines.ping(n, FULL | RETIRING, NOW + 30, &mut fx);
    same("full and retiring", full_at(&b), Some(NOW + 10))?;
    b.machines.frame(n, NOW + 35, &mut fx);
    same("a frame", full_at(&b), Some(NOW + 10))?;
    b.machines.ping(n, RETIRING, NOW + 40, &mut fx);
    same("no longer full", full_at(&b), None)?;
    b.machines.ping(n, FULL, NOW + 50, &mut fx);
    same("full once more", full_at(&b), Some(NOW + 50))
}

/// `full::says` and `full::gone` read a row as health reads them.
fn a_row_says_full_and_is_gone_past_evict_after() -> Result<(), String> {
    let mut b = healthy().build();
    let n = b.machines.server(peer(C)).ok_or("C has a row")?;
    let mut fx = members::Fx::new();
    b.machines.ping(n, FULL, NOW, &mut fx);
    let m = b.machines.get(n).ok_or("C's row")?.clone();
    same("says", full::says(&m), true)?;
    same("gone at evict.after", full::gone(&m, NOW + EVICT, EVICT), false)?;
    same("gone past it", full::gone(&m, NOW + EVICT + 1, EVICT), true)?;
    b.machines.ping(n, 0, NOW + 1, &mut fx);
    let m = b.machines.get(n).ok_or("C's row")?.clone();
    same("says once freed", full::says(&m), false)?;
    same("gone once freed", full::gone(&m, NOW + 2 * EVICT, EVICT), false)
}

/// The table finds a machine full past `evict.after` at a tick, whether
/// it pings or not, and tells it once, as [`Change::Full`]; a ping that
/// does not say full clears it, and the count starts again.
fn the_table_tells_full_past_evict_after_once() -> Result<(), String> {
    let mut b = healthy().build();
    let n = b.machines.server(peer(C)).ok_or("C has a row")?;
    let mut fx = members::Fx::new();
    let past = |b: &Built| b.machines.get(n).is_some_and(|m| m.full_past);
    // C's own changes: the others fall silent as time passes.
    let told = |fx: &members::Fx| -> Vec<Change> {
        fx.changes.iter().copied().filter(|c| matches!(c, Change::Full(k) | Change::Said(k) if *k == n)).collect()
    };
    b.machines.ping(n, FULL, NOW + 10, &mut fx);
    fx.clear();
    b.machines.tick(NOW + 10 + EVICT, &mut fx);
    same("at evict.after", (told(&fx), past(&b)), (Vec::new(), false))?;
    b.machines.ping(n, FULL, NOW + 11 + EVICT, &mut fx);
    b.machines.tick(NOW + 11 + EVICT, &mut fx);
    same("past it", (told(&fx), past(&b)), (vec![Change::Full(n)], true))?;
    fx.clear();
    b.machines.tick(NOW + 12 + EVICT, &mut fx);
    b.machines.tick(NOW + 3 * EVICT, &mut fx);
    same("told once", told(&fx), Vec::new())?;
    b.machines.ping(n, 0, NOW + 3 * EVICT, &mut fx);
    same("freed", (told(&fx), past(&b)), (vec![Change::Said(n)], false))?;
    b.machines.ping(n, FULL, NOW + 3 * EVICT + 1, &mut fx);
    fx.clear();
    b.machines.tick(NOW + 4 * EVICT + 1, &mut fx);
    same("full again, at evict.after", past(&b), false)?;
    b.machines.tick(NOW + 4 * EVICT + 2, &mut fx);
    same("full again, silent and past it", (told(&fx), past(&b)), (vec![Change::Full(n)], true))
}

/// A full time from before the table's first tick counts from that tick,
/// as a row's silence does.
fn a_full_time_before_the_first_tick_counts_from_it() -> Result<(), String> {
    let o = members::Opts { me: who(A), address: "me:7000", hosts: &[], evict_ms: EVICT, dial_ms: AGAIN };
    let mut t = Machines::new(&o);
    let mut fx = members::Fx::new();
    let n = t.up(1, true, who(C), T0 - 50, &mut fx).map_err(|why| format!("{why:?}"))?;
    t.ping(n, FULL, T0 - 50, &mut fx);
    t.tick(T0, &mut fx);
    same("full from the first tick", t.get(n).and_then(|m| m.full), Some(T0))?;
    t.ping(n, FULL, T0 + EVICT, &mut fx);
    t.tick(T0 + EVICT, &mut fx);
    same("at evict.after from it", t.get(n).is_some_and(|m| m.full_past), false)?;
    t.tick(T0 + EVICT + 1, &mut fx);
    same("past it", t.get(n).is_some_and(|m| m.full_past), true)
}

/// A heal at rest beside a full voter stays at rest as time passes, since
/// time alone moves nothing healing reads; once the table tells the voter
/// full past `evict.after`, the step Node calls at that change heals as
/// for a silent voter: its place given to `D`, as [`four`]'s is.
fn a_heal_at_rest_beside_a_full_voter_wakes_at_the_table_s_word() -> Result<(), String> {
    let w = healthy().st(D, St::Up(300)).says(C, FULL);
    let mut b = w.build();
    same("full within evict.after", b.step(NOW), Got::Rest)?;
    let at = NOW + EVICT + 1;
    same("a tick past it, before the table's tick", b.tick(at), Got::Rest)?;
    let n = b.machines.server(peer(C)).ok_or("C has a row")?;
    let mut fx = members::Fx::new();
    for l in w.others() {
        if let Some(k) = b.machines.server(peer(l)) {
            b.machines.ping(k, w.m(l).says, at, &mut fx);
        }
    }
    b.machines.tick(at, &mut fx);
    hold(fx.changes.contains(&Change::Full(n)), "the table told C full past evict.after")?;
    same("a tick after the table's word, still at rest", b.tick(at), Got::Rest)?;
    for &l in &[B, C] {
        b.heal.answer(peer(l), b.commit, false, at);
    }
    same("the step at the change", b.step(at), Got::Place(vec![A, B, D]))
}

/// A voter whose pings have said full for longer than `evict.after` is
/// gone to healing, though it pings and answers: removed from four as a
/// silent voter is. At exactly `evict.after` it is not yet.
fn a_full_voter_past_evict_after_is_gone() -> Result<(), String> {
    let w = four().says(C, FULL);
    let mut b = w.build();
    same("full now", b.step(NOW), Got::Wait)?;
    let at = NOW + EVICT;
    live_at(&mut b, &w, at, &[]);
    same("full for evict.after", b.step(at), Got::Wait)?;
    live_at(&mut b, &w, at + 1, &[]);
    same("full past it", b.step(at + 1), step(&four().st(C, St::Gone)))
}

/// The same voter silent past `evict.after` is healed the same way, its
/// place given to `D` first: the two are one to healing.
fn a_silent_voter_is_healed_as_a_full_one_is() -> Result<(), String> {
    same("silent", step(&four().st(C, St::Gone)), Got::Place(vec![A, B, D]))
}

/// A voter whose pings stopped saying full, even for one ping, counts its
/// time full again from its next full ping.
fn a_voter_freed_for_one_ping_starts_its_count_again() -> Result<(), String> {
    let w = four().says(C, FULL);
    let mut b = w.build();
    live_at(&mut b, &w, NOW + EVICT / 2, &[(C, 0)]);
    live_at(&mut b, &w, NOW + EVICT / 2 + 1, &[]);
    let at = NOW + EVICT + 1;
    live_at(&mut b, &w, at, &[]);
    same("past evict.after from its first ping", b.step(at), Got::Wait)?;
    let later = NOW + EVICT / 2 + 1 + EVICT + 1;
    live_at(&mut b, &w, later, &[]);
    same("past it from its new first ping", b.step(later), Got::Place(vec![A, B, D]))
}

/// A learner full past `evict.after` is dropped, as a gone learner is; full
/// within it, it stays.
fn a_full_learner_past_evict_after_is_dropped() -> Result<(), String> {
    let w = one_and_a_learner().says(B, FULL);
    let mut b = w.build();
    let within = b.step(NOW);
    hold(within != Got::Remove(B), "dropped while full within evict.after")?;
    hold(within != Got::Promote(B), "promoted while full")?;
    let at = NOW + EVICT + 1;
    live_at(&mut b, &w, at, &[]);
    same("past it", b.step(at), Got::Remove(B))
}

/// A full leader leads on: its own row is never gone, however long it has
/// said full, and its heal still gives changes, which the reserve takes.
fn a_full_leader_is_never_gone_and_still_heals() -> Result<(), String> {
    let w = two_and_a_learner();
    let mut b = w.build();
    let mut fx = members::Fx::new();
    b.machines.ping(0, FULL, NOW, &mut fx);
    let at = NOW + 2 * EVICT;
    live_at(&mut b, &w, at, &[]);
    b.machines.ping(0, FULL, at, &mut fx);
    let me = b.machines.get(0).ok_or("this server's row")?.clone();
    same("its row is full past evict.after", full::gone(&me, at, EVICT), true)?;
    same("its heal", b.step(at), Got::Promote(C))
}

pub const ROWS: Table = &[
    ("a_full_learner_caught_up_is_not_promoted", a_full_learner_caught_up_is_not_promoted),
    ("a_full_voter_caught_up_holds_back_a_surplus_removal", a_full_voter_caught_up_holds_back_a_surplus_removal),
    ("a_full_voter_does_not_answer_for_a_leave", a_full_voter_does_not_answer_for_a_leave),
    ("a_learner_full_and_retiring_is_not_promoted", a_learner_full_and_retiring_is_not_promoted),
    ("the_table_keeps_when_a_machine_first_said_full", the_table_keeps_when_a_machine_first_said_full),
    ("a_row_says_full_and_is_gone_past_evict_after", a_row_says_full_and_is_gone_past_evict_after),
    ("a_full_voter_past_evict_after_is_gone", a_full_voter_past_evict_after_is_gone),
    ("a_silent_voter_is_healed_as_a_full_one_is", a_silent_voter_is_healed_as_a_full_one_is),
    ("the_table_tells_full_past_evict_after_once", the_table_tells_full_past_evict_after_once),
    ("a_full_time_before_the_first_tick_counts_from_it", a_full_time_before_the_first_tick_counts_from_it),
    (
        "a_heal_at_rest_beside_a_full_voter_wakes_at_the_table_s_word",
        a_heal_at_rest_beside_a_full_voter_wakes_at_the_table_s_word,
    ),
    ("a_voter_freed_for_one_ping_starts_its_count_again", a_voter_freed_for_one_ping_starts_its_count_again),
    ("a_full_learner_past_evict_after_is_dropped", a_full_learner_past_evict_after_is_dropped),
    ("a_full_leader_is_never_gone_and_still_heals", a_full_leader_is_never_gone_and_still_heals),
];
