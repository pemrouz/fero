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
    /// Until when a take looks again after a millisecond.
    soon: u64,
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
    /// How long a free group waits for the start the share names.
    const TURN_NS: u64 = 50_000_000;

    /// Whether group `g`, which is free, goes on waiting for the start the
    /// share names.
    pub(crate) fn turn(&mut self, g: u16) -> bool {
        let now = clock::steady_ns();
        *self.turns[of(g)].get_or_insert(now + Self::TURN_NS) > now
    }

    /// Group `g` has a holder.
    pub(crate) fn held(&mut self, g: u16) {
        self.turns[of(g)] = None;
    }
}

impl Naps {
    /// How long after its record closed a holder may still look live, at
    /// most: a process that ends closes its files first.
    const SOON_NS: u64 = 100_000_000;
    /// The shortest nap.
    const LEAST_NS: u64 = 1_000_000;

    /// The record of a start followed closed (DISK 2.13): the takes look now.
    pub(crate) fn ended(&self) {
        self.woken.lock().unwrap_or_else(PoisonError::into_inner).soon = clock::steady_ns() + Self::SOON_NS;
        self.wake();
    }

    /// The takes look now, each once.
    pub(crate) fn wake(&self) {
        self.woken.lock().unwrap_or_else(PoisonError::into_inner).count += 1;
        self.wakes.notify_all();
    }

    /// A wait of `ns` at most.
    pub(crate) fn nap(&self, pace: &mut Pace, ns: u64) {
        let woken = self.woken.lock().unwrap_or_else(PoisonError::into_inner);
        let ns = if clock::steady_ns() < woken.soon { ns.min(Self::LEAST_NS) } else { ns };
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
