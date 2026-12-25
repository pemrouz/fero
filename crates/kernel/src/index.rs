//! A region's key index: a key's hash to its row number, or to its overlay
//! id while it has no place yet (ROWSTORE part 2; DESIGN 2.2).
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
//! second probe (CP3). A hole stays good while its slot is empty and its
//! table neither grows nor has a remove, the two changes that move the
//! entries a probe walks: a put fills only the empty slot that ends its
//! own probe, so the slots a miss walked stay full and keep their entries.
//! And a find can go on from a hole, or from past the first entry of a
//! hash, as a find from the start would go then ([`Index::resume`]). So
//! the judge's warming makes each ask's one find before any is judged,
//! and each ask goes on from where its find stopped, however many keys
//! the asks before it put; [`Index::reserve`] first gives each table room
//! for the step's keys, each counted once, so no table grows meanwhile.
//!
//! No answer hangs on where a hash lands in a walk: a find, a put and a
//! remove walk one probe run, and only a table that grows walks all its
//! old slots, in slot order, to put each entry again.
//!
//! A table is a plain `Vec`, rebuilt in place, since only the group's own
//! thread reads it. ROWSTORE part 2 says what a reader on another thread
//! would need instead.

use alloc::vec;
use alloc::vec::Vec;

use wire::num::{ix, len64};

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
    /// A key judged with no place yet (`overlay.rs`).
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
/// Good while the slot is empty and its table has neither grown nor had a
/// remove. [`Index::first`] also gives one past the entry it found, where
/// a find of the same hash goes on ([`Index::resume`]).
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
    /// Counts the table's grows and removes, the changes that move its
    /// entries, so a hole found before one is refused.
    stamp: u64,
}

impl Table {
    fn mask(&self) -> u32 {
        // A table holds a power of two slots, at most 2^31 (`grow`
        // checks), so its count fits and the mask is at most 2^31 - 1.
        // Keys that spread evenly keep each table at most 2^26 slots. Only
        // keys that fall in few tables can take one past, which a keyed
        // hash leaves to chance (DESIGN 2.2, "The key index's hash, keyed").
        // There a start's bits reach the bits that picked the table: still
        // right, only slower.
        u32::try_from(self.slots.len()).unwrap_or(u32::MAX) - 1
    }
}

/// A region's key index.
#[derive(Debug)]
pub struct Index {
    tables: Vec<Table>,
    len: u32,
    /// The key its hash is keyed by: its group's ([`Key::group`]).
    key: Key,
    /// How many finds it made, when the tally is built (CP3). A cell, so a
    /// find keeps taking the index unchanged.
    #[cfg(feature = "tally")]
    finds: core::cell::Cell<u64>,
    /// How many slots the finds read, going on included, when the tally is
    /// built (CP3).
    #[cfg(feature = "tally")]
    slots: core::cell::Cell<u64>,
    /// How many keys [`Index::hash`] hashed, counted inside it, when the
    /// tally is built (CP4).
    #[cfg(feature = "tally")]
    hashes: core::cell::Cell<u64>,
}

/// The 128-bit key a group's key index hashes by (DESIGN 7.2). A server
/// draws a life's key from its random source and writes it in the life's
/// `node-<E>` record, so a replay makes the same index; Node keys each
/// group's index by [`Key::group`]. Only the world and the tests hand in
/// [`Key::FIXED`]. Its `Debug` does not print it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Key {
    k: [u64; 2],
}

impl Key {
    /// The key the world and the tests hand in: fixed, so a run is the
    /// same each time. A server never runs with it.
    pub const FIXED: Key = Key::new(*b"fero fixed key\0\0");

    /// The key of 16 bytes, read as two little-endian `u64`s.
    #[must_use]
    pub const fn new(b: [u8; 16]) -> Key {
        let [a0, a1, a2, a3, a4, a5, a6, a7, b0, b1, b2, b3, b4, b5, b6, b7] = b;
        Key {
            k: [
                u64::from_le_bytes([a0, a1, a2, a3, a4, a5, a6, a7]),
                u64::from_le_bytes([b0, b1, b2, b3, b4, b5, b6, b7]),
            ],
        }
    }

    /// Its 16 bytes, as [`Key::new`] read them.
    #[must_use]
    pub const fn bytes(&self) -> [u8; 16] {
        let [a0, a1, a2, a3, a4, a5, a6, a7] = self.k[0].to_le_bytes();
        let [b0, b1, b2, b3, b4, b5, b6, b7] = self.k[1].to_le_bytes();
        [a0, a1, a2, a3, a4, a5, a6, a7, b0, b1, b2, b3, b4, b5, b6, b7]
    }

    /// The key of group `group` of the resource whose id is `resource`,
    /// from a life's key: SipHash-1-3 under this key of the id, the group's
    /// number in two little-endian bytes and a last byte of 0, then of 1,
    /// as its two halves. So no two groups of a life share a key, and one
    /// group's key tells nothing of the life's.
    #[must_use]
    pub fn group(&self, resource: &[u8; 16], group: u16) -> Key {
        let [g0, g1] = group.to_le_bytes();
        let mut input = [0u8; 19];
        let (id, tail) = input.split_at_mut(16);
        id.copy_from_slice(resource);
        tail.copy_from_slice(&[g0, g1, 0]);
        let first = sip13(self.k, &input);
        if let Some(last) = input.last_mut() {
            *last = 1;
        }
        Key { k: [first, sip13(self.k, &input)] }
    }
}

impl core::fmt::Debug for Key {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("Key(..)")
    }
}

/// SipHash-1-3 of `bytes` under the key `k`: one compression round a word
/// of 8 bytes and three to finish, Rust's own hash for its hashed maps
/// (Aumasson and Bernstein's SipHash, with its round counts 1 and 3).
#[must_use]
pub fn sip13(k: [u64; 2], bytes: &[u8]) -> u64 {
    let mut v = state(k);
    let mut words = bytes.chunks_exact(8);
    for w in &mut words {
        let mut b = [0u8; 8];
        b.copy_from_slice(w);
        compress(&mut v, u64::from_le_bytes(b));
    }
    // The last word: the bytes left, and the length's low byte at the top.
    let rest = words.remainder();
    let mut b = [0u8; 8];
    if let Some(head) = b.get_mut(..rest.len()) {
        head.copy_from_slice(rest);
    }
    compress(&mut v, u64::from_le_bytes(b) | len64(bytes) << 56);
    finish(v)
}

/// SipHash-1-3 under `key` of a stream's id, its eight bytes
/// little-endian, then a slot's two: where the stream table starts its
/// probe (`streams.rs`; DESIGN 2.2, "The stream table's start, keyed").
/// It is [`sip13`] over those ten bytes, worked on the two numbers with no
/// buffer: one round for the id's word, one for the last word, which holds
/// the slot and the length, and three to finish. It hashes no key.
#[must_use]
#[inline]
pub fn stream_hash(key: &Key, stream: u64, slot: u16) -> u64 {
    let mut v = state(key.k);
    compress(&mut v, stream);
    compress(&mut v, u64::from(slot) | 10 << 56);
    finish(v)
}

/// SipHash-1-3 under `key` of a slot's two bytes, little-endian, then a
/// lock's name: where the fence table starts its probe (`fences.rs`;
/// DESIGN 2.5, "Fences"), keyed as the stream table's start is, so names
/// a writer picks cannot be made to start in one place. It is [`sip13`]
/// over those bytes, taken a byte at a time into its words with no
/// buffer.
#[must_use]
pub fn lock_hash(key: &Key, slot: u16, name: &[u8]) -> u64 {
    let mut v = state(key.k);
    let (mut word, mut fill) = (u64::from(slot), 2u32);
    for &b in name {
        word |= u64::from(b) << (8 * fill);
        fill += 1;
        if fill == 8 {
            compress(&mut v, word);
            (word, fill) = (0, 0);
        }
    }
    compress(&mut v, word | (2 + len64(name)) << 56);
    finish(v)
}

/// The key the side tables' second layer starts its probes under
/// (`side.rs`): SipHash-1-3's state under `key` given one word of 0 with
/// 255 in its top byte, which no other hash here compresses alone. So it
/// tells nothing of the group's key.
#[must_use]
pub(crate) fn place_key(key: &Key) -> u64 {
    let mut v = state(key.k);
    compress(&mut v, 0xff << 56);
    finish(v)
}

/// The state SipHash starts from under the key `k`.
#[inline]
fn state(k: [u64; 2]) -> [u64; 4] {
    let [k0, k1] = k;
    [k0 ^ 0x736f_6d65_7073_6575, k1 ^ 0x646f_7261_6e64_6f6d, k0 ^ 0x6c79_6765_6e65_7261, k1 ^ 0x7465_6462_7974_6573]
}

/// The three rounds that finish, and the state folded to the hash.
#[inline]
fn finish(mut v: [u64; 4]) -> u64 {
    v[2] ^= 0xff;
    round(&mut v);
    round(&mut v);
    round(&mut v);
    v[0] ^ v[1] ^ v[2] ^ v[3]
}

/// One word into the state: one SipRound between its two XORs.
#[inline]
fn compress(v: &mut [u64; 4], m: u64) {
    v[3] ^= m;
    round(v);
    v[0] ^= m;
}

/// SipRound.
#[inline]
fn round(v: &mut [u64; 4]) {
    v[0] = v[0].wrapping_add(v[1]);
    v[1] = v[1].rotate_left(13) ^ v[0];
    v[0] = v[0].rotate_left(32);
    v[2] = v[2].wrapping_add(v[3]);
    v[3] = v[3].rotate_left(16) ^ v[2];
    v[0] = v[0].wrapping_add(v[3]);
    v[3] = v[3].rotate_left(21) ^ v[0];
    v[2] = v[2].wrapping_add(v[1]);
    v[1] = v[1].rotate_left(17) ^ v[2];
    v[2] = v[2].rotate_left(32);
}

/// The 32-bit hash the index keys by: SipHash-1-3 under `key` over the
/// row key's bytes, its two halves folded together by XOR. The kernel's
/// own code hashes a row key whole only through [`Index::hash`], which
/// counts; this is for the tests and the bench. The slot's hash of a key's
/// partition step is `wire`'s `slot_of`, which nothing here counts (DESIGN
/// 5.5, CP4).
#[must_use]
pub fn hash(key: &Key, bytes: &[u8]) -> u32 {
    let h = sip13(key.k, bytes);
    let [a, b, c, d, ..] = (h ^ (h >> 32)).to_le_bytes();
    u32::from_le_bytes([a, b, c, d])
}

impl Index {
    /// Its tables' room in bytes, when the tally is built (CP1).
    #[cfg(feature = "tally")]
    pub(crate) fn room(&self) -> u64 {
        use crate::tally::cap;
        cap(&self.tables) + self.tables.iter().map(|t| cap(&t.slots)).sum::<u64>()
    }

    /// An index with no row key, its hash keyed by `key`: 64 tables of
    /// [`START`] slots.
    #[must_use]
    pub fn new(key: Key) -> Index {
        let tables = (0..TABLES).map(|_| Table { slots: vec![0; ix(START)], len: 0, stamp: 0 }).collect();
        Index {
            tables,
            len: 0,
            key,
            #[cfg(feature = "tally")]
            finds: core::cell::Cell::new(0),
            #[cfg(feature = "tally")]
            slots: core::cell::Cell::new(0),
            #[cfg(feature = "tally")]
            hashes: core::cell::Cell::new(0),
        }
    }

    /// The hash of `key`, as [`hash`] gives it. The kernel hashes a row
    /// key whole only here, so with the tally it counts every such hash,
    /// whoever makes it:
    /// the judge's warming one an ask, the apply from bytes one a record
    /// with a row, and the apply from tail rows none (CP4).
    #[must_use]
    pub fn hash(&self, key: &[u8]) -> u32 {
        #[cfg(feature = "tally")]
        self.hashes.set(self.hashes.get() + 1);
        hash(&self.key, key)
    }

    /// How many keys [`Index::hash`] hashed (CP4).
    #[cfg(feature = "tally")]
    #[must_use]
    pub fn hashes(&self) -> u64 {
        self.hashes.get()
    }

    /// How many finds it made: each call of [`Index::find`], whoever made
    /// it (CP3).
    #[cfg(feature = "tally")]
    #[must_use]
    pub fn finds(&self) -> u64 {
        self.finds.get()
    }

    /// How many slots its finds read: a find's from the start, the first
    /// find's and each going on's ([`Index::resume`]). One probe reads each
    /// slot of its run once, but for the slot it goes on from, which it
    /// reads again, since a put may have filled it (CP3).
    #[cfg(feature = "tally")]
    #[must_use]
    pub fn slots_read(&self) -> u64 {
        self.slots.get()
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
    pub fn find(&self, hash: u32, is: impl FnMut(Id) -> bool) -> Result<Id, Hole> {
        self.count();
        let table = &self.tables[ix(hash >> (32 - TABLE_BITS))];
        self.walk(table, hash, hash & table.mask(), is).map(|(id, _)| id)
    }

    /// The first entry of `hash`, whatever key it holds, with where a find
    /// of that hash goes on past it; or the hole that ends the probe when
    /// no entry has the hash. The judge's warming makes this find for each
    /// ask before it reads any key (CP3).
    pub fn first(&self, hash: u32) -> Result<(Id, Hole), Hole> {
        self.count();
        let table = &self.tables[ix(hash >> (32 - TABLE_BITS))];
        let mask = table.mask();
        self.walk(table, hash, hash & mask, |_| true)
            .map(|(id, slot)| (id, Hole { hash, slot: (slot + 1) & mask, stamp: table.stamp }))
    }

    /// Goes on with a find of `at`'s hash from where `at` stands, a hole
    /// or the slot past [`Index::first`]'s entry, for the key `is` says yes
    /// to. That is where a find from the hash's start would go now: since
    /// `at` was found, puts only filled empty slots, so the slots a probe
    /// walked to reach it are still full and hold no entry of the key.
    /// `None` when its table grew or had a remove since, which moves the
    /// entries a probe walks. It counts no find: it is the same probe,
    /// gone on from `at`'s slot, and the slots it reads count with the
    /// find's (CP3).
    pub fn resume(&self, at: Hole, is: impl FnMut(Id) -> bool) -> Option<Result<Id, Hole>> {
        let table = &self.tables[ix(at.hash >> (32 - TABLE_BITS))];
        (at.stamp == table.stamp).then(|| self.walk(table, at.hash, at.slot, is).map(|(id, _)| id))
    }

    /// Whether `hole` is still good: its slot is empty, and its table has
    /// neither grown nor had a remove since the find that gave it.
    #[must_use]
    pub fn fresh(&self, hole: &Hole) -> bool {
        let table = &self.tables[ix(hole.hash >> (32 - TABLE_BITS))];
        hole.stamp == table.stamp && table.slots[ix(hole.slot)] == 0
    }

    /// Doubles each table until it holds, at most half full, its keys and
    /// one more for each key of a step, so a put of each new key grows no
    /// table: the judge reserves its asks' room before its warming, so
    /// every hole the warming finds stays good through the step (CP3).
    ///
    /// `hashes` holds the hash of each ask's key, in the step's order, and
    /// `same(i, j)` says whether asks `i` and `j` name one key; it is asked
    /// only of asks whose hashes are equal. Each key counts once, however
    /// many asks name it. A known key counts too, since only a find tells
    /// it from a new one, so a table grows at most one doubling past what
    /// its puts alone would make it. A step whose asks fit their tables
    /// counted one an ask, as most do, is not sorted. Else `order` is room
    /// for the sort, kept from step to step.
    pub fn reserve(&mut self, hashes: &[u32], order: &mut Vec<u64>, mut same: impl FnMut(u32, u32) -> bool) {
        let mut keys = [0u32; ix(TABLES)];
        for &h in hashes {
            keys[ix(h >> (32 - TABLE_BITS))] += 1;
        }
        if self.tables.iter().zip(&keys).all(|(table, &n)| holds(table, n)) {
            return;
        }
        // Each key once: the asks sorted by hash, then by place in the
        // step, so the asks of one hash stand together, and an ask counts
        // unless one before it in its run names its key.
        order.clear();
        order.extend(hashes.iter().zip(0u32..).map(|(&h, i)| entry(h, i)));
        order.sort_unstable();
        keys = [0; ix(TABLES)];
        let mut run = 0;
        for (k, &e) in order.iter().enumerate() {
            let (h, i) = (high(e), low(e));
            if k == 0 || high(order[k - 1]) != h {
                run = k;
            } else if order[run..k].iter().any(|&before| same(low(before), i)) {
                continue;
            }
            keys[ix(h >> (32 - TABLE_BITS))] += 1;
        }
        for (table, &n) in self.tables.iter_mut().zip(&keys) {
            while !holds(table, n) {
                grow(table);
            }
        }
    }

    /// Puts `id` in the hole a find gave. The put that takes its table past
    /// half full doubles that table.
    ///
    /// # Panics
    /// If the hole is stale: its slot was filled, or its table grew or had
    /// a remove since the find; or past [`ID_MAX`].
    pub fn put(&mut self, hole: Hole, id: Id) {
        let code = id.code();
        let table = &mut self.tables[ix(hole.hash >> (32 - TABLE_BITS))];
        assert!(
            hole.stamp == table.stamp && table.slots[ix(hole.slot)] == 0,
            "key index: a hole is used after its slot was filled or its table moved its entries"
        );
        table.slots[ix(hole.slot)] = entry(hole.hash, code);
        table.len += 1;
        if u64::from(table.len) * 2 > u64::from(table.mask()) + 1 {
            grow(table);
        }
        self.len += 1;
    }

    /// Counts a find, when the tally is built.
    #[inline]
    fn count(&self) {
        #[cfg(feature = "tally")]
        self.finds.set(self.finds.get() + 1);
    }

    /// Walks `table` from `slot` for the entry of `hash` whose id `is` says
    /// yes to: that id and its slot, or the hole that ends the walk. Counts
    /// each slot read, when the tally is built.
    fn walk(&self, table: &Table, hash: u32, mut slot: u32, mut is: impl FnMut(Id) -> bool) -> Result<(Id, u32), Hole> {
        let mask = table.mask();
        for _ in 0..=mask {
            #[cfg(feature = "tally")]
            self.slots.set(self.slots.get() + 1);
            let e = table.slots[ix(slot)];
            if e == 0 {
                return Err(Hole { hash, slot, stamp: table.stamp });
            }
            if high(e) == hash {
                let id = Id::of(low(e));
                if is(id) {
                    return Ok((id, slot));
                }
            }
            slot = (slot + 1) & mask;
        }
        full()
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

/// Whether `table` holds `n` more keys while at most half full.
fn holds(table: &Table, n: u32) -> bool {
    (u64::from(table.len) + u64::from(n)) * 2 <= u64::from(table.mask()) + 1
}

/// Doubles a table, putting each entry again from its start, and counts
/// the change, since entries move.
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
    table.stamp += 1;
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
