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
use wire::Reader;

use crate::big::Big;
use crate::index::{Key, ID_MAX};
use crate::place::{KeyWords, Place};
use crate::rooms::Rooms;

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
#[derive(Debug)]
pub struct Share {
    mine: Vec<u32>,
    given: u32,
    /// Keys the rooms' index.
    key: Key,
    /// Each room's places, once a key of two steps was given one: a
    /// resource's rows are all of one step or all in groups
    /// (`resource-shape.1`).
    rooms: Option<Rooms>,
}

impl Share {
    /// Its list's room in bytes, when the tally is built (CP1).
    #[cfg(feature = "tally")]
    pub(crate) fn room(&self) -> u64 {
        crate::tally::cap(&self.mine) + self.rooms.as_ref().map_or(0, Rooms::room)
    }

    /// A share with no chunk yet, its group's hashes keyed by `key`.
    #[must_use]
    pub fn new(key: Key) -> Share {
        Share { mine: Vec::new(), given: 0, key, rooms: None }
    }

    /// The row number of the region's next unused place, for `key`'s bytes
    /// (SHAPES 5.1's row-key list, its count first), taking a new chunk
    /// from `chunks` when the region's last one is full. A key of two steps
    /// goes in its room, `big` the region's long rows, whose keys tell it.
    ///
    /// # Panics
    /// Past [`CHUNKS_MAX`] chunks in the resource.
    pub fn give(&mut self, chunks: &mut Chunks, big: &Big, key: &[u8]) -> u32 {
        let k = self.given >> CHUNK_BITS;
        if k == len32(&self.mine).unwrap_or(u32::MAX) {
            self.mine.push(chunks.take(self.mine.last().copied()));
        }
        let row = Chunks::row(self.mine[ix(k)], self.given);
        if key.first() != Some(&1) {
            let start = room_of(key);
            let Share { mine, given, key, rooms } = self;
            rooms.get_or_insert_with(|| Rooms::new(*key)).add(*given, &start[1..], within(mine, chunks, big, start));
        }
        self.given += 1;
        row
    }

    /// The first place, at `from` or past it, of the room whose partition's
    /// key is `one`, a count and a step: its number, or none past its last.
    /// `from` costs one look when it is the room's own.
    pub(crate) fn room_from(&self, chunks: &Chunks, big: &Big, one: &[u8], from: u32) -> Option<u32> {
        let rooms = self.rooms.as_ref()?;
        let is = within(&self.mine, chunks, big, one);
        if from != 0 && from < self.given && is(from) {
            return Some(from);
        }
        let mut at = rooms.first(&one[1..], is);
        while at.is_some_and(|k| k < from) {
            at = at.and_then(|k| rooms.after(k));
        }
        at
    }

    /// The place after the room's place `k` in its room, none after its
    /// last.
    pub(crate) fn room_after(&self, k: u32) -> Option<u32> {
        self.rooms.as_ref()?.after(k)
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

    /// Whether its rows are in rooms. With none, a partition is one row,
    /// found by its key.
    pub(crate) fn has_rooms(&self) -> bool {
        self.rooms.is_some()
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

/// The bytes each key of `key`'s room starts with: its count and its first
/// step. A key was read strictly, so they read.
fn room_of(key: &[u8]) -> &[u8] {
    let start = Reader::new(key);
    let mut r = start;
    r.varint().and_then(|_| r.step()).map_or(key, |_| r.since(start))
}

/// Whether a place, by its number in the chunks `mine`, holds a key of the
/// room whose step is the one in `start`, after its count.
fn within<'a>(mine: &'a [u32], chunks: &'a Chunks, big: &'a Big, start: &'a [u8]) -> impl Fn(u32) -> bool + 'a {
    let words = KeyWords::room(start);
    move |k| chunks.place(Chunks::row(mine[ix(k >> CHUNK_BITS)], k)).starts(big, &words)
}

/// The fault of a row number whose chunk was never taken.
fn no_chunk(row: u32) -> ! {
    panic!("row-store.1: row {row} is in a chunk not taken")
}
