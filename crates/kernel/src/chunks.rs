//! The resource's list of chunks of places (ROWSTORE part 4; DESIGN 2.2).
//!
//! A row number is a place's index in this list: the chunk's number times
//! [`CHUNK`], plus the place's index in the chunk. The list belongs to the
//! resource, not to one group, so it is passed into each step and each
//! view, never held by a group: two groups can share one with no state
//! shared between steps.
//!
//! A region, one group's part of the store, takes whole chunks when it
//! needs places, and a chunk stays its region's ([`Share`]). So row numbers
//! stay small and dense across the resource. The list grows by a chunk and
//! never copies a place: each chunk is its own heap block, and only the
//! list of blocks grows.
//!
//! The chunk's size is a dial: 1,024 places, 128 KiB. The bench does not
//! tell its value from 256 or 4,096 (DESIGN 7.2). [`Chunks::take`] makes a
//! chunk when it is asked for one.

use alloc::boxed::Box;
use alloc::vec;
use alloc::vec::Vec;

use wire::num::{ix, len32};

use crate::index::ID_MAX;
use crate::place::Place;

/// The bits of a row number that name a place in its chunk.
pub const CHUNK_BITS: u32 = 10;

/// Places in a chunk: a power of two.
pub const CHUNK: u32 = 1 << CHUNK_BITS;

/// The most chunks a resource takes, so every row number is an id the key
/// index can hold.
pub const CHUNKS_MAX: u32 = (ID_MAX + 1) >> CHUNK_BITS;

/// The resource's chunks of places.
#[derive(Debug, Default)]
pub struct Chunks {
    chunks: Vec<Box<[Place]>>,
    /// The chunks a region gave back ([`Share::back`]), each with no place.
    free: Vec<u32>,
    /// Places handed out to read, when the tally is built (PK7). A read
    /// takes the list shared, so the count is a cell, as the key index's
    /// counts are.
    #[cfg(feature = "tally")]
    reads: core::cell::Cell<u64>,
    /// Places handed out to write, when the tally is built (PK7).
    #[cfg(feature = "tally")]
    writes: u64,
}

impl Chunks {
    /// A list with no chunk yet.
    #[must_use]
    pub fn new() -> Chunks {
        Chunks::default()
    }

    /// The row number of place `at` in chunk `chunk`.
    #[must_use]
    pub const fn row(chunk: u32, at: u32) -> u32 {
        (chunk << CHUNK_BITS) | (at & (CHUNK - 1))
    }

    /// A chunk of empty places, by its number: one given back whose number
    /// is above `after`, the last of the region that asks, else a new one.
    ///
    /// # Panics
    /// Past [`CHUNKS_MAX`] chunks.
    pub fn take(&mut self, after: Option<u32>) -> u32 {
        let empty = || vec![Place::EMPTY; ix(CHUNK)].into_boxed_slice();
        if let Some(k) = self.free.iter().position(|&n| after.is_none_or(|a| n > a)) {
            let n = self.free.remove(k);
            self.chunks[ix(n)] = empty();
            return n;
        }
        let n = self.count();
        assert!(n < CHUNKS_MAX, "row-store.1: a resource holds at most {CHUNKS_MAX} chunks");
        self.chunks.push(empty());
        n
    }

    /// How many places were handed out to read, counted inside
    /// [`Chunks::place`], whoever called it (PK7).
    #[cfg(feature = "tally")]
    #[must_use]
    pub fn reads(&self) -> u64 {
        self.reads.get()
    }

    /// How many places were handed out to write, counted inside
    /// [`Chunks::place_mut`], whoever called it (PK7). A test reads it and
    /// [`Chunks::reads`] before and after a step. Those two are the only
    /// ways to a place, so a walk of every place shows in one of the two
    /// counts, wherever the walk is made, whether it reads each place or
    /// writes it.
    #[cfg(feature = "tally")]
    #[must_use]
    pub fn writes(&self) -> u64 {
        self.writes
    }

    /// How many chunks the resource has taken, those given back among them.
    #[must_use]
    pub fn count(&self) -> u32 {
        len32(&self.chunks).unwrap_or(u32::MAX)
    }

    /// The place with row number `row`. It is the one way to read a
    /// place, so with the tally built it counts each place it hands out,
    /// whoever asks (PK7).
    ///
    /// # Panics
    /// If its chunk was never taken.
    #[must_use]
    pub fn place(&self, row: u32) -> &Place {
        #[cfg(feature = "tally")]
        self.reads.set(self.reads.get() + 1);
        match self.chunks.get(ix(row >> CHUNK_BITS)) {
            Some(c) => &c[ix(row & (CHUNK - 1))],
            None => no_chunk(row),
        }
    }

    /// The place with row number `row`, to write. It is the one way to
    /// write a place, so with the tally built it counts each place it hands
    /// out, whoever asks (PK7).
    ///
    /// # Panics
    /// If its chunk was never taken.
    pub fn place_mut(&mut self, row: u32) -> &mut Place {
        #[cfg(feature = "tally")]
        {
            self.writes += 1;
        }
        match self.chunks.get_mut(ix(row >> CHUNK_BITS)) {
            Some(c) => &mut c[ix(row & (CHUNK - 1))],
            None => no_chunk(row),
        }
    }
}

/// A region's share of the resource's chunks: the chunks it took, in the
/// order it took them, and how many of their places it has given out.
/// Places are given in order and none is given back alone (`row-store.7` is
/// slice 3); the region's go back together ([`Share::back`]).
#[derive(Debug, Default)]
pub struct Share {
    mine: Vec<u32>,
    given: u32,
    /// Whether a key given a place has more than one step.
    rooms: bool,
}

impl Share {
    /// Its list's room in bytes, when the tally is built (CP1).
    #[cfg(feature = "tally")]
    pub(crate) fn room(&self) -> u64 {
        crate::tally::cap(&self.mine)
    }

    /// A share with no chunk yet.
    #[must_use]
    pub fn new() -> Share {
        Share::default()
    }

    /// The row number of the region's next unused place, for `key`'s bytes
    /// (SHAPES 5.1's row-key list, its count first), taking a new chunk
    /// from `chunks` when the region's last one is full.
    ///
    /// # Panics
    /// Past [`CHUNKS_MAX`] chunks in the resource.
    pub fn give(&mut self, chunks: &mut Chunks, key: &[u8]) -> u32 {
        let k = self.given >> CHUNK_BITS;
        if k == len32(&self.mine).unwrap_or(u32::MAX) {
            self.mine.push(chunks.take(self.mine.last().copied()));
        }
        let row = Chunks::row(self.mine[ix(k)], self.given);
        self.given += 1;
        self.rooms |= key.first() != Some(&1);
        row
    }

    /// Gives every chunk of the region back, its places with them: the
    /// group whose they are holds nothing after.
    pub fn back(self, chunks: &mut Chunks) {
        for n in self.mine {
            chunks.chunks[ix(n)] = Box::default();
            chunks.free.push(n);
        }
        chunks.free.sort_unstable();
    }

    /// How many places the region has given out.
    #[must_use]
    pub fn given(&self) -> u32 {
        self.given
    }

    /// Whether a partition may hold more than one row: a key given a place
    /// has more than one step. With none, a partition is one row, found by
    /// its key (client/DESIGN.md 2.10, "A picture across steps").
    #[must_use]
    pub fn rooms(&self) -> bool {
        self.rooms
    }

    /// Whether the region has given the place of row number `row`: its
    /// chunk is the region's, and the place is not past the last given.
    /// Cold code: it walks the region's list of chunks.
    #[must_use]
    pub fn holds(&self, row: u32) -> bool {
        let chunk = row >> CHUNK_BITS;
        match self.mine.iter().position(|&c| c == chunk) {
            Some(k) => {
                let k = u32::try_from(k).unwrap_or(u32::MAX);
                k.checked_mul(CHUNK).is_some_and(|first| first + (row & (CHUNK - 1)) < self.given)
            }
            None => false,
        }
    }

    /// The row number of the region's `k`th place, counted from 0 in the
    /// order given; none past the last given.
    #[must_use]
    pub fn row(&self, k: u32) -> Option<u32> {
        (k < self.given).then(|| Chunks::row(self.mine[ix(k >> CHUNK_BITS)], k))
    }

    /// The place of row number `row`, counted from 0 in the order given:
    /// the inverse of [`Share::row`], none for a row whose place the region
    /// has not given. The region's chunks rise, as [`Chunks::take`] gives
    /// them, so the walk is a search.
    #[must_use]
    pub fn number(&self, row: u32) -> Option<u32> {
        let k = u32::try_from(self.mine.binary_search(&(row >> CHUNK_BITS)).ok()?).ok()?;
        let n = k.checked_mul(CHUNK)? + (row & (CHUNK - 1));
        (n < self.given).then_some(n)
    }
}

/// The fault of a row number whose chunk was never taken.
fn no_chunk(row: u32) -> ! {
    panic!("row-store.1: row {row} is in a chunk not taken")
}
