//! A region's key index: a key's hash to its row number, or to its overlay
//! id while it has no place yet (ROWSTORE part 2; DESIGN 0 pick 11, 2.2).
//!
//! The index is split into 64 small tables, picked by the hash's top 6
//! bits, so no table grows in one long step (NOTES 44). Each table is open
//! addressing with linear probing, from the slot the hash's low bits name.
//! An entry is one `u64`: the 32-bit hash in the high half, and in the low
//! half the id plus 1, with bit 31 set for an overlay id. 0 is an empty
//! slot. A table is at most half full: the put that passes half doubles
//! that table alone, and the others stay as they are. A delete shifts the
//! entries after it back, so no slot is ever marked deleted.
//!
//! The index never compares keys. A find walks the entries whose hash is
//! the key's and asks the caller, for each id, whether its key is the one
//! sought (the place's [`key_is`](crate::Place::key_is), or the overlay's).
//! A miss gives back a [`Hole`], where a put of that key goes with no
//! second probe (CP3). A hole is good only until its table next changes: a
//! put or a remove in another table leaves it good, so the judge's warming
//! can find each ask's hole before it puts any key.
//!
//! No answer hangs on where a hash lands in a walk: a find, a put and a
//! remove walk one probe run, and only a table that grows walks all its
//! old slots, in slot order, to put each entry again.
//!
//! In slice 1b a reader on another thread reads the tables: the kernel then
//! adds a key with one atomic write, and a table that grows is built beside
//! the old one, swapped in, and the old one freed after the next take
//! (ROWSTORE part 2). Until then a table is a plain `Vec`, rebuilt in place.

use alloc::vec;
use alloc::vec::Vec;

use wire::num::ix;
use wire::slot::fnv1a64;

/// The bits of the hash that pick a table.
pub const TABLE_BITS: u32 = 6;

/// How many tables an index holds.
pub const TABLES: u32 = 1 << TABLE_BITS;

/// A table's slots at the start: a power of two.
pub const START: u32 = 8;

/// The highest id the index holds, row or overlay: an entry keeps the id
/// plus 1 in 31 bits.
pub const ID_MAX: u32 = (1 << 31) - 2;

/// The low half's bit that marks an overlay id.
const TAG: u32 = 1 << 31;

/// What a key's entry names: its row number, or its overlay id while it
/// has no place yet.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Id {
    /// A row number: a place in the resource's chunks.
    Row(u32),
    /// A key judged with no place yet (step B5's overlay).
    Overlay(u32),
}

impl Id {
    /// The entry's low half.
    fn code(self) -> u32 {
        let (n, tag) = match self {
            Id::Row(n) => (n, 0),
            Id::Overlay(n) => (n, TAG),
        };
        assert!(n <= ID_MAX, "key index: an id is at most {ID_MAX}, not {n}");
        (n + 1) | tag
    }

    /// The id an entry's low half names.
    fn of(code: u32) -> Id {
        let n = (code & !TAG) - 1;
        if code & TAG == 0 {
            Id::Row(n)
        } else {
            Id::Overlay(n)
        }
    }
}

/// Where a key a find missed goes: the empty slot that ended its probe.
/// Good only until its table next changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Hole {
    hash: u32,
    slot: u32,
    stamp: u64,
}

/// One of the 64 tables.
#[derive(Debug)]
struct Table {
    slots: Vec<u64>,
    len: u32,
    /// Counts the table's changes, so a stale hole is refused.
    stamp: u64,
}

impl Table {
    fn mask(&self) -> u32 {
        // A table holds a power of two slots, at most 2^31 (`grow`
        // checks), so its count fits and the mask is at most 2^31 - 1.
        // Keys that spread evenly keep each table at most 2^26 slots. Keys
        // that fall in few tables can take one past: keys picked to, and
        // counters written as big-endian bytes, whose last bytes move few
        // of the hash's top bits (the bench's spread lines). There a
        // start's bits reach the bits that picked the table: still right,
        // only slower (DESIGN 7.2).
        u32::try_from(self.slots.len()).unwrap_or(u32::MAX) - 1
    }
}

/// A region's key index.
#[derive(Debug)]
pub struct Index {
    tables: Vec<Table>,
    len: u32,
    /// How many finds it made, when the tally is built (CP3). A cell, so a
    /// find keeps taking the index unchanged.
    #[cfg(feature = "tally")]
    finds: core::cell::Cell<u64>,
}

impl Default for Index {
    fn default() -> Index {
        Index::new()
    }
}

/// The 32-bit hash the index keys by: FNV-1a 64 over the key's bytes,
/// its two halves folded together by XOR.
#[must_use]
pub fn hash(key: &[u8]) -> u32 {
    let h = fnv1a64(key);
    let [a, b, c, d, ..] = (h ^ (h >> 32)).to_le_bytes();
    u32::from_le_bytes([a, b, c, d])
}

impl Index {
    /// An index with no key: 64 tables of [`START`] slots.
    #[must_use]
    pub fn new() -> Index {
        let tables = (0..TABLES).map(|_| Table { slots: vec![0; ix(START)], len: 0, stamp: 0 }).collect();
        Index {
            tables,
            len: 0,
            #[cfg(feature = "tally")]
            finds: core::cell::Cell::new(0),
        }
    }

    /// How many finds it made: each call of [`Index::find`], whoever made
    /// it (CP3).
    #[cfg(feature = "tally")]
    #[must_use]
    pub fn finds(&self) -> u64 {
        self.finds.get()
    }

    /// How many keys the index holds.
    #[must_use]
    pub fn len(&self) -> u32 {
        self.len
    }

    /// Whether the index holds no key.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// How many keys table `t` holds, and how many slots it has.
    ///
    /// # Panics
    /// If `t` is 64 or more.
    #[must_use]
    pub fn table(&self, t: u32) -> (u32, u32) {
        let table = &self.tables[ix(t)];
        (table.len, table.mask() + 1)
    }

    /// The key whose hash is `hash` and for whose id `is` says yes; or
    /// else the hole where a put of that key goes.
    pub fn find(&self, hash: u32, mut is: impl FnMut(Id) -> bool) -> Result<Id, Hole> {
        #[cfg(feature = "tally")]
        self.finds.set(self.finds.get() + 1);
        let table = &self.tables[ix(hash >> (32 - TABLE_BITS))];
        let mask = table.mask();
        let mut slot = hash & mask;
        for _ in 0..=mask {
            let e = table.slots[ix(slot)];
            if e == 0 {
                return Err(Hole { hash, slot, stamp: table.stamp });
            }
            if high(e) == hash {
                let id = Id::of(low(e));
                if is(id) {
                    return Ok(id);
                }
            }
            slot = (slot + 1) & mask;
        }
        full()
    }

    /// Whether `hole` is still good: its table has not changed since the
    /// find that gave it.
    #[must_use]
    pub fn fresh(&self, hole: &Hole) -> bool {
        hole.stamp == self.tables[ix(hole.hash >> (32 - TABLE_BITS))].stamp
    }

    /// Puts `id` in the hole a find gave. The put that takes its table past
    /// half full doubles that table.
    ///
    /// # Panics
    /// If its table changed since the find (the hole is stale), or past
    /// [`ID_MAX`].
    pub fn put(&mut self, hole: Hole, id: Id) {
        let code = id.code();
        let table = &mut self.tables[ix(hole.hash >> (32 - TABLE_BITS))];
        assert!(hole.stamp == table.stamp, "key index: a hole is used before the index changes");
        table.slots[ix(hole.slot)] = entry(hole.hash, code);
        table.len += 1;
        if u64::from(table.len) * 2 > u64::from(table.mask()) + 1 {
            grow(table);
        }
        table.stamp += 1;
        self.len += 1;
    }

    /// Names `to` where the entry of `hash` named `from`, with no new hash:
    /// a key's overlay id becomes its row number when it gets its place.
    ///
    /// # Panics
    /// If no entry of `hash` names `from`, or `to` is past [`ID_MAX`].
    pub fn swap(&mut self, hash: u32, from: Id, to: Id) {
        let to = to.code();
        let (table, slot) = self.locate(hash, from);
        table.slots[ix(slot)] = entry(hash, to);
    }

    /// Takes out the entry of `hash` that names `id`, and shifts back the
    /// entries after it that may move nearer their start.
    ///
    /// # Panics
    /// If no entry of `hash` names `id`.
    pub fn remove(&mut self, hash: u32, id: Id) {
        let (table, slot) = self.locate(hash, id);
        let mask = table.mask();
        let mut hole = slot;
        let mut next = (hole + 1) & mask;
        for _ in 0..mask {
            let e = table.slots[ix(next)];
            if e == 0 {
                break;
            }
            // The entry may move back to the hole if the hole is no nearer
            // than its start: counted back from `next`, its start is as far
            // as the hole or farther.
            let start = high(e) & mask;
            if next.wrapping_sub(start) & mask >= next.wrapping_sub(hole) & mask {
                table.slots[ix(hole)] = e;
                hole = next;
            }
            next = (next + 1) & mask;
        }
        table.slots[ix(hole)] = 0;
        table.len -= 1;
        table.stamp += 1;
        self.len -= 1;
    }

    /// The table and slot of the entry of `hash` that names `id`.
    fn locate(&mut self, hash: u32, id: Id) -> (&mut Table, u32) {
        let want = entry(hash, id.code());
        let table = &mut self.tables[ix(hash >> (32 - TABLE_BITS))];
        let mask = table.mask();
        let mut slot = hash & mask;
        for _ in 0..=mask {
            let e = table.slots[ix(slot)];
            if e == want {
                return (table, slot);
            }
            assert!(e != 0, "key index: no entry of hash {hash:#010x} names {id:?}");
            slot = (slot + 1) & mask;
        }
        full()
    }
}

/// Doubles a table, putting each entry again from its start.
fn grow(table: &mut Table) {
    let room = (table.mask() + 1).checked_mul(2).expect("key index: a table holds at most 2^31 slots");
    let old = core::mem::replace(&mut table.slots, vec![0; ix(room)]);
    let mask = room - 1;
    for e in old.into_iter().filter(|&e| e != 0) {
        let mut slot = high(e) & mask;
        while table.slots[ix(slot)] != 0 {
            slot = (slot + 1) & mask;
        }
        table.slots[ix(slot)] = e;
    }
}

/// An entry: the hash, then the id's code.
fn entry(hash: u32, code: u32) -> u64 {
    (u64::from(hash) << 32) | u64::from(code)
}

fn high(e: u64) -> u32 {
    let [_, _, _, _, a, b, c, d] = e.to_le_bytes();
    u32::from_le_bytes([a, b, c, d])
}

fn low(e: u64) -> u32 {
    let [a, b, c, d, ..] = e.to_le_bytes();
    u32::from_le_bytes([a, b, c, d])
}

/// A table with no empty slot, which half full never allows.
fn full() -> ! {
    panic!("key index: a probe found no empty slot in a table at most half full")
}
