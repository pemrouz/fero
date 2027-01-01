//! How a take that waits does so (spec/DISK.md 2.10, 2.13): a poll at a
//! time, less while a holder may be making its first `start` and once one
//! ends, and woken when another group is to be taken.

use std::sync::{Condvar, Mutex, PoisonError};
use std::time::Duration;

use crate::clock;
use crate::tables::of;

/// How a take waits: a poll at a time, or less once a holder ends.
#[derive(Debug, Default)]
pub struct Naps {
    woken: Mutex<Woken>,
    wakes: Condvar,
}

#[derive(Debug, Default)]
struct Woken {
    /// When the record of a start followed last closed.
    ended: Option<u64>,
    /// How often the takes were woken.
    count: u64,
}

/// One thread's takes, as they wait.
#[derive(Debug, Default)]
pub struct Pace {
    /// How long the last wait was for a holder not followed yet.
    soon: u64,
    /// The wakes heard: one since ends the next wait.
    heard: u64,
    /// Whether the last try waited for a holder: the table's folders stood.
    pub(crate) waited: bool,
    /// Until when each group that is free waits for the start the share names
    /// (spec/DISK.md 2.14).
    turns: [Option<u64>; 2],
}

impl Pace {
    /// Whether group `g`, which is free, goes on waiting for the start the
    /// share names, `turn` nanoseconds at most.
    pub(crate) fn turn(&mut self, g: u16, turn: u64) -> bool {
        let now = clock::steady_ns();
        *self.turns[of(g)].get_or_insert(now + turn) > now
    }

    /// This start let group `g` go itself, `ago` nanoseconds since, and no
    /// other took it: its turn began then.
    pub(crate) fn left(&mut self, g: u16, ago: u64, turn: u64) {
        let _ = self.turns[of(g)].get_or_insert(clock::steady_ns() + turn.saturating_sub(ago));
    }

    /// Group `g` has a holder.
    pub(crate) fn held(&mut self, g: u16) {
        self.turns[of(g)] = None;
    }
}

impl Naps {
    /// The shortest nap.
    const LEAST_NS: u64 = 1_000_000;

    /// The record of a start followed closed (DISK 2.13): the takes look now.
    pub(crate) fn ended(&self) {
        self.woken.lock().unwrap_or_else(PoisonError::into_inner).ended = Some(clock::steady_ns());
        self.wake();
    }

    /// The takes look now, each once.
    pub(crate) fn wake(&self) {
        self.woken.lock().unwrap_or_else(PoisonError::into_inner).count += 1;
        self.wakes.notify_all();
    }

    /// The longest nap `since` nanoseconds after the record of a start closed.
    /// A process that ends closes its files first, and may look live until it
    /// is gone: the longer that takes, the longer each nap.
    fn most(since: u64) -> u64 {
        (since / 8).max(Self::LEAST_NS)
    }

    /// A wait of `ns` at most.
    pub(crate) fn nap(&self, pace: &mut Pace, ns: u64) {
        let woken = self.woken.lock().unwrap_or_else(PoisonError::into_inner);
        let ns = woken.ended.map_or(ns, |at| ns.min(Self::most(clock::steady_ns().saturating_sub(at))));
        let heard = |w: &mut Woken| w.count == pace.heard;
        let woken = self.wakes.wait_timeout_while(woken, Duration::from_nanos(ns), heard);
        pace.heard = woken.unwrap_or_else(PoisonError::into_inner).0.count;
    }

    /// A try found a live holder at each group: the wait before the next,
    /// `poll` while all are `followed`. One that cannot be followed yet may be
    /// making its first `start`: the next look is soon, and each after it
    /// twice as late; so is one while a free group waits for its turn, which
    /// it does not outlast.
    pub(crate) fn wait(&self, pace: &mut Pace, followed: bool, poll: u64) {
        pace.waited = true;
        pace.soon = if followed { 0 } else { pace.soon.saturating_mul(2).max(Self::LEAST_NS).min(poll) };
        let turn = pace.turns.iter().flatten().min().map_or(poll, |t| t.saturating_sub(clock::steady_ns()));
        self.nap(pace, if followed { poll } else { pace.soon.min(turn) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A holder's record closed, and the holder looks live for `dies` more
    /// milliseconds: how long after that a take has looked, and how often it
    /// looked until then.
    fn late(dies: u64) -> (u64, u32) {
        let (mut at, mut looks) = (0, 0);
        while at < dies * Naps::LEAST_NS {
            at += Naps::most(at).min(500 * Naps::LEAST_NS);
            looks += 1;
        }
        (at / Naps::LEAST_NS - dies, looks)
    }

    #[test]
    fn a_holder_slow_to_die_is_found_dead_soon() {
        for dies in [1, 5, 30, 300, 2_000] {
            let (after, looks) = late(dies);
            assert!(after <= dies / 8 + 1 && looks <= 60, "one that takes {dies} ms: {after} ms after, {looks} looks");
        }
    }

    #[test]
    fn a_take_naps_as_long_as_it_says_until_a_record_closes() {
        let (naps, mut pace, poll) = (Naps::default(), Pace::default(), 20_000_000);
        let nap = |pace: &mut Pace| {
            let from = clock::steady_ns();
            naps.nap(pace, poll);
            clock::steady_ns() - from
        };
        assert!(nap(&mut pace) >= poll);
        naps.ended();
        assert!(nap(&mut pace) < poll, "woken");
        assert!(nap(&mut pace) < poll, "and the next is short");
    }
}
