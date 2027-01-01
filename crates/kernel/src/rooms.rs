//! The places of each room, in a group whose rows are in groups
//! (spec/GROUPED.md part 3): a partition's rows, found with no walk of the
//! group's.
//!
//! A room's places are a ring: each names the next given to the room, and
//! the newest names the first. The index names the newest alone, by the
//! hash of the room's step, so a new row costs one find there and two
//! words, and a room one entry and no block of its own. Along the ring from the first the places' numbers rise, as places
//! are given, and a walk ends where they do not. The words sit in blocks,
//! one a chunk of places, so none is ever copied. No place leaves a ring
//! (`row-store.7` is slice 3): a removed row's stays, as in the group.

use alloc::boxed::Box;
use alloc::vec;
use alloc::vec::Vec;

use wire::num::{ix, len32};

use crate::chunks::{CHUNK, CHUNK_BITS};
use crate::index::{Id, Index, Key};

/// Each room's ring. A place goes by its number, counted from 0 in the
/// order the group gave them.
#[derive(Debug)]
pub(crate) struct Rooms {
    /// Each room's newest place, as a row's id.
    newest: Index,
    /// For each place, the next of its room.
    next: Vec<Box<[u32]>>,
}

impl Rooms {
    /// No room yet, the rooms' hashes keyed by `key`.
    pub(crate) fn new(key: Key) -> Rooms {
        Rooms { newest: Index::new(key), next: Vec::new() }
    }

    /// Its tables' room in bytes, when the tally is built (CP1).
    #[cfg(feature = "tally")]
    pub(crate) fn room(&self) -> u64 {
        use crate::tally::cap;
        self.newest.room() + cap(&self.next) + u64::from(CHUNK) * 4 * wire::num::len64(&self.next)
    }

    /// Place `k`, just given, goes last in the room of partition `step`;
    /// `is` says whether a place is of it.
    pub(crate) fn add(&mut self, k: u32, step: &[u8], is: impl Fn(u32) -> bool) {
        while len32(&self.next).is_some_and(|n| n <= k >> CHUNK_BITS) {
            self.next.push(vec![0; ix(CHUNK)].into_boxed_slice());
        }
        let hash = self.newest.hash(step);
        match self.newest.find(hash, |id| matches!(id, Id::Row(n) if is(n))) {
            Ok(id) => {
                let last = place(id);
                let first = core::mem::replace(self.next_of(last), k);
                *self.next_of(k) = first;
                self.newest.swap(hash, id, Id::Row(k));
            }
            Err(hole) => {
                *self.next_of(k) = k;
                self.newest.put(hole, Id::Row(k));
            }
        }
    }

    /// The first place of the room of partition `step`, `is` as in
    /// [`Rooms::add`]; none for a room given no place.
    pub(crate) fn first(&self, step: &[u8], is: impl Fn(u32) -> bool) -> Option<u32> {
        let newest = self.newest.find(self.newest.hash(step), |id| matches!(id, Id::Row(n) if is(n)));
        newest.ok().map(|id| self.next(place(id)))
    }

    /// The place after `k` in its room, or none after the newest.
    pub(crate) fn after(&self, k: u32) -> Option<u32> {
        Some(self.next(k)).filter(|&n| n > k)
    }

    fn next(&self, k: u32) -> u32 {
        self.next[ix(k >> CHUNK_BITS)][ix(k & (CHUNK - 1))]
    }

    fn next_of(&mut self, k: u32) -> &mut u32 {
        &mut self.next[ix(k >> CHUNK_BITS)][ix(k & (CHUNK - 1))]
    }
}

/// The place an entry names.
fn place(id: Id) -> u32 {
    let (Id::Row(k) | Id::Overlay(k)) = id;
    k
}
