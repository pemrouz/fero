//! The front thread's count of the places its server's copies hold for
//! the hand-back (spec/HEAL.md 2.6, "The front's count"): a copy asks for
//! a place by its group's [`Key`], and [`Cap`] grants at most the cap at a
//! time, the busiest first.
//!
//! It is pure state: asks, returns and the time go in, grants come out, so
//! a life replays from its inputs alone.

use alloc::collections::BinaryHeap;
use alloc::vec::Vec;

use rule::rule;
use wire::num::ix;

/// A group, among every resource's: the key of a place.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Key {
    /// The resource's number.
    pub resource: u64,
    /// The group's number.
    pub group: u16,
}

/// An ask's rank at the front (HEAL 2.6, "Busiest first, as time
/// passes"), fixed when the front takes it: 0 for no recent writes; else
/// `now`, plus 1, plus the log of the writes, base 2, in 1,024ths (1,024 k
/// for a top bit k, plus the ten bits after it). A count halves each
/// 1,024 ms as the time gains 1,024, so two ranks compare as their counts
/// would at any later time.
fn busy(writes: u64, now: u64) -> u64 {
    if writes == 0 {
        return 0;
    }
    let k = writes.ilog2();
    let tail = if k >= 10 { writes >> (k - 10) } else { writes << (10 - k) };
    now.saturating_add(1).saturating_add(u64::from(k) * 1_024 + (tail & 1_023))
}

/// An ask the front holds: its group, and one number that orders it, its
/// rank ([`busy`]) in the high half and its order counted down in the
/// low, so the higher rank comes first, the earlier of equals, by one
/// compare.
#[derive(Clone, Copy, Debug)]
struct Asked {
    key: Key,
    first: u128,
}

impl PartialEq for Asked {
    fn eq(&self, o: &Asked) -> bool {
        self.first == o.first
    }
}

impl Eq for Asked {}

impl PartialOrd for Asked {
    fn partial_cmp(&self, o: &Asked) -> Option<core::cmp::Ordering> {
        Some(self.cmp(o))
    }
}

impl Ord for Asked {
    fn cmp(&self, o: &Asked) -> core::cmp::Ordering {
        self.first.cmp(&o.first)
    }
}

/// The front thread's count of the places this server's copies hold, at
/// most the cap (HEAL 2.6, "The front's count"). It frees a place only at
/// its return, never by its own clock: the asking thread's time-out
/// returns it, so the count is the places held plus the returns on their
/// way (the elections model's `CountRight`).
#[derive(Clone, Debug)]
pub struct Cap {
    most: u32,
    /// The places granted and not yet given back.
    held: Vec<Key>,
    /// The asks not yet granted, the next grant on top.
    waiting: BinaryHeap<Asked>,
    seq: u64,
}

impl Cap {
    /// A count that holds no place, its cap `most`.
    #[must_use]
    pub fn new(most: u32) -> Cap {
        Cap { most, held: Vec::new(), waiting: BinaryHeap::new(), seq: 0 }
    }

    /// A copy asks for a place, with its recent writes, at `now`, the time
    /// the front takes it. An ask made twice is kept twice: each grant
    /// comes back as a return.
    pub fn ask(&mut self, key: Key, writes: u64, now: u64) {
        // `handback.3`: the busiest first, by recent writes as time
        // passes, the earliest of equals. Off, every ask ranks the same:
        // the earliest first.
        let rank = rule!("handback.3", busy(writes, now), off = 0);
        let first = (u128::from(rank) << 64) | u128::from(u64::MAX - self.seq);
        self.waiting.push(Asked { key, first });
        self.seq += 1;
    }

    /// A place given back: false for a key that holds none, which changes
    /// nothing.
    pub fn returned(&mut self, key: Key) -> bool {
        match self.held.iter().position(|&k| k == key) {
            Some(k) => {
                self.held.swap_remove(k);
                true
            }
            None => false,
        }
    }

    /// A closed copy's ask withdrawn: true when an ask of `key` waited,
    /// which goes; false when none did, as it was granted first, which
    /// changes nothing. A group's hand-offs come in order and a key is
    /// never used again in a life (SHELL 2.15), so the ask that waits is
    /// the closed copy's.
    pub fn withdrawn(&mut self, key: Key) -> bool {
        let before = self.waiting.len();
        let mut gone = false;
        self.waiting.retain(|a| {
            let this = !gone && a.key == key;
            gone |= this;
            !this
        });
        self.waiting.len() < before
    }

    /// The next grant: the busiest waiting ask, the earliest of equals,
    /// while fewer than the cap are held (`handback.3`). Node calls it
    /// after each input until it gives none.
    pub fn grant(&mut self) -> Option<Key> {
        // `handback.3`: at most the cap held. Off, no cap.
        if self.waiting.is_empty() || !rule!("handback.3", self.held.len() < ix(self.most), off = true) {
            return None;
        }
        let key = self.waiting.pop()?.key;
        self.held.push(key);
        Some(key)
    }

    /// How many places are held: granted and not yet given back.
    #[must_use]
    pub fn held(&self) -> u32 {
        u32::try_from(self.held.len()).unwrap_or(u32::MAX)
    }

    /// How many asks wait.
    #[must_use]
    pub fn waiting(&self) -> u32 {
        u32::try_from(self.waiting.len()).unwrap_or(u32::MAX)
    }

    /// The room its lists hold, in bytes.
    #[cfg(feature = "tally")]
    #[must_use]
    pub fn room(&self) -> u64 {
        use crate::tally::cap;
        let room = size_of::<Asked>().saturating_mul(self.waiting.capacity());
        let waiting = u64::try_from(room).unwrap_or(u64::MAX);
        cap(&self.held) + waiting
    }
}
