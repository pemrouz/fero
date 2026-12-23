//! A full follower (HEAL 2.11, F-20), on healing's worlds (`heals`): a
//! follower whose pings say full does not answer now, so healing does not
//! promote it nor count it as holding the commit; one whose pings have said
//! full for longer than `evict.after` is gone to healing, as a silent one
//! is; and a full leader leads on.

use kernel::full;
use kernel::members::{self, FULL, RETIRING};

use super::*;
use crate::heals::{founding, healthy, model, peer, step, updated, Built, Got, St, A, B, C, D, EVICT, NOW, W};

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
    same("full past it", b.step(at + 1), Got::Remove(C))
}

/// The same voter silent past `evict.after` is removed the same way: the
/// two are one to healing.
fn a_silent_voter_is_removed_as_a_full_one_is() -> Result<(), String> {
    same("silent", step(&four().st(C, St::Gone)), Got::Remove(C))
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
    same("past it from its new first ping", b.step(later), Got::Remove(C))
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

pub const ROWS: &[(&str, Row)] = &[
    ("a_full_learner_caught_up_is_not_promoted", a_full_learner_caught_up_is_not_promoted),
    ("a_full_voter_caught_up_holds_back_a_surplus_removal", a_full_voter_caught_up_holds_back_a_surplus_removal),
    ("a_learner_full_and_retiring_is_not_promoted", a_learner_full_and_retiring_is_not_promoted),
    ("the_table_keeps_when_a_machine_first_said_full", the_table_keeps_when_a_machine_first_said_full),
    ("a_row_says_full_and_is_gone_past_evict_after", a_row_says_full_and_is_gone_past_evict_after),
    ("a_full_voter_past_evict_after_is_gone", a_full_voter_past_evict_after_is_gone),
    ("a_silent_voter_is_removed_as_a_full_one_is", a_silent_voter_is_removed_as_a_full_one_is),
    ("a_voter_freed_for_one_ping_starts_its_count_again", a_voter_freed_for_one_ping_starts_its_count_again),
    ("a_full_learner_past_evict_after_is_dropped", a_full_learner_past_evict_after_is_dropped),
    ("a_full_leader_is_never_gone_and_still_heals", a_full_leader_is_never_gone_and_still_heals),
];
