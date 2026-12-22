//! The table's indexes: from a key's hash to a slot of the table, by open
//! addressing with linear probes, kept at most half full, with no
//! tombstones (a remove shifts back the slots after it). A find, an insert
//! and a remove each look at a few places whatever the table's size; an
//! insert that finds the index half full doubles it once, which is the one
//! step whose work grows with the table, as a vector's push.
//!
//! The index holds each slot's full hash beside its number, so a probe
//! compares a key only when the hashes are equal, and a remove finds each
//! slot's first place again without the key.
//!
//! **The hash** is keyed by a seed the caller gives ([`Keys::new`]): a
//! folded multiply (a 64 by 64 bit product, its two halves joined by xor)
//! over 16 bytes a round, each round's words mixed with a key the seed
//! makes. So a name cannot be picked offline to land in one place. It is
//! for speed, not a defence against a caller who can time lookups; the
//! directory's links are on one box and carry no proof, as v4's did.
//! Nothing the table gives depends on where a slot lands: listings follow
//! the table's own chains.

use alloc::vec;
use alloc::vec::Vec;

use wire::num::{ix64, len64};

/// No slot.
pub(crate) const NONE: u32 = u32::MAX;

/// An index's smallest size.
const SMALLEST: u64 = 16;

#[derive(Clone, Copy, Debug)]
struct Place {
    hash: u64,
    id: u32,
}

const EMPTY: Place = Place { hash: 0, id: NONE };

/// One index: a hash to a slot number. Keys live in the table; a find is
/// given a test for them.
#[derive(Debug, Default)]
pub(crate) struct Index {
    places: Vec<Place>,
    len: u64,
}

impl Index {
    /// The slot whose hash is `hash` and for which `same` holds.
    #[inline]
    pub(crate) fn find(&self, hash: u64, mut same: impl FnMut(u32) -> bool) -> Option<u32> {
        let size = len64(&self.places);
        if size == 0 {
            return None;
        }
        let mask = size - 1;
        let mut i = hash & mask;
        loop {
            let p = self.places[ix64(i)];
            if p.id == NONE {
                return None;
            }
            if p.hash == hash && same(p.id) {
                return Some(p.id);
            }
            i = (i + 1) & mask;
        }
    }

    /// Adds slot `id` under `hash`. The caller has found no slot with its
    /// key.
    pub(crate) fn insert(&mut self, hash: u64, id: u32) {
        if (self.len + 1) * 2 > len64(&self.places) {
            self.grow();
        }
        self.place(hash, id);
        self.len += 1;
    }

    fn place(&mut self, hash: u64, id: u32) {
        let mask = len64(&self.places) - 1;
        let mut i = hash & mask;
        while self.places[ix64(i)].id != NONE {
            i = (i + 1) & mask;
        }
        self.places[ix64(i)] = Place { hash, id };
    }

    fn grow(&mut self) {
        let size = (len64(&self.places) * 2).max(SMALLEST);
        let old = core::mem::replace(&mut self.places, vec![EMPTY; ix64(size)]);
        for p in old {
            if p.id != NONE {
                self.place(p.hash, p.id);
            }
        }
    }

    /// Takes slot `id`, held under `hash`, out. A slot it does not hold
    /// changes nothing.
    pub(crate) fn remove(&mut self, hash: u64, id: u32) {
        let size = len64(&self.places);
        if size == 0 {
            return;
        }
        let mask = size - 1;
        let mut hole = hash & mask;
        loop {
            let p = self.places[ix64(hole)];
            if p.id == NONE {
                return;
            }
            if p.id == id {
                break;
            }
            hole = (hole + 1) & mask;
        }
        self.len -= 1;
        // Each later slot of the run moves back into the hole when the hole
        // is on its way from its first place, so no find stops short.
        let mut j = (hole + 1) & mask;
        loop {
            let p = self.places[ix64(j)];
            if p.id == NONE {
                break;
            }
            let first = p.hash & mask;
            if (j.wrapping_sub(first) & mask) >= (j.wrapping_sub(hole) & mask) {
                self.places[ix64(hole)] = p;
                hole = j;
            }
            j = (j + 1) & mask;
        }
        self.places[ix64(hole)] = EMPTY;
    }

    /// How many slots it holds.
    pub(crate) fn len(&self) -> u64 {
        self.len
    }

    /// Its room, in places.
    pub(crate) fn room(&self) -> u64 {
        u64::try_from(self.places.capacity()).unwrap_or(u64::MAX)
    }
}

const K0: u64 = 0xa076_1d64_78bd_642f;
const K1: u64 = 0xe703_7ed1_a0b4_28db;
const K2: u64 = 0x8ebc_6af0_9c88_c6e3;
const K3: u64 = 0x5899_65cc_7537_4cc3;
/// 2^64 over the golden ratio, odd.
const GOLDEN: u64 = 0x9e37_79b9_7f4a_7c15;

/// The product of two words, its halves joined.
#[inline]
fn fold(a: u64, b: u64) -> u64 {
    let p = u128::from(a) * u128::from(b);
    let low = u64::try_from(p & u128::from(u64::MAX)).unwrap_or(0);
    let high = u64::try_from(p >> 64).unwrap_or(0);
    low ^ high
}

/// Eight bytes, or fewer padded with zeros, as a word.
#[inline]
fn word(b: &[u8]) -> u64 {
    let mut w = [0u8; 8];
    let n = b.len().min(8);
    w[..n].copy_from_slice(&b[..n]);
    u64::from_le_bytes(w)
}

/// The hash's keys, made from the caller's seed.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Keys {
    a: u64,
    b: u64,
    c: u64,
}

impl Keys {
    pub(crate) fn new(seed: u64) -> Keys {
        Keys { a: fold(seed ^ K0, K1) ^ K2, b: fold(seed ^ K1, K2) ^ K3, c: fold(seed ^ K2, K3) ^ K0 }
    }

    /// The hash of `tag` and bytes.
    #[inline]
    pub(crate) fn text(&self, tag: u64, bytes: &[u8]) -> u64 {
        let mut h = fold(tag ^ self.a, len64(bytes) ^ self.b);
        let mut rounds = bytes.chunks_exact(16);
        for r in &mut rounds {
            h = fold(word(&r[..8]) ^ self.c ^ h, word(&r[8..]) ^ self.b);
        }
        let rest = rounds.remainder();
        let (one, two) = if rest.len() > 8 { (&rest[..8], &rest[8..]) } else { (rest, &rest[rest.len()..]) };
        fold(word(one) ^ self.c ^ h, word(two) ^ self.a)
    }

    /// The hash of one number, in one multiply: for a key the host numbers,
    /// which no caller picks. The product's upper half is what spreads
    /// numbers in a row or a stride apart, at any seed; a folded product
    /// with a key from the seed piled them up at a few seeds.
    #[inline]
    pub(crate) fn number(&self, x: u64) -> u64 {
        (x ^ self.a).wrapping_mul(GOLDEN) >> 32
    }

    /// The hash of two numbers.
    #[inline]
    pub(crate) fn pair(&self, x: u64, y: u64) -> u64 {
        fold(fold(x ^ self.a, y ^ self.b) ^ self.c, K3 ^ self.a)
    }
}

#[cfg(test)]
mod tests {
    use alloc::collections::BTreeMap;

    use super::*;

    /// Inserts and removes drawn by a small seeded source, with hashes so
    /// narrow that most slots share a first place, held to a plain map
    /// after each: every slot found, none found once removed.
    #[test]
    fn crowded_hashes_find_what_a_map_finds() {
        for spread in [1u64, 3, 40, 1 << 40] {
            let mut ix = Index::default();
            let mut map: BTreeMap<u32, u64> = BTreeMap::new();
            let mut x = 0x2545_f491_4f6c_dd1d_u64 ^ spread;
            for _ in 0..20_000 {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                let id = u32::try_from(x % 300).unwrap_or(0);
                let hash = (u64::from(id) * 0x9E37) % spread;
                if map.remove(&id).is_some() {
                    ix.remove(hash, id);
                } else {
                    ix.insert(hash, id);
                    map.insert(id, hash);
                }
                assert_eq!(ix.len(), u64::try_from(map.len()).unwrap_or(0));
                if x.is_multiple_of(7) {
                    for probe in 0..300u32 {
                        let hash = (u64::from(probe) * 0x9E37) % spread;
                        let found = ix.find(hash, |s| s == probe);
                        assert_eq!(found.is_some(), map.contains_key(&probe), "id {probe}, spread {spread}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_remove_of_what_it_does_not_hold_changes_nothing() {
        let mut ix = Index::default();
        ix.remove(5, 1);
        ix.insert(5, 1);
        ix.remove(5, 2);
        ix.remove(6, 1);
        assert_eq!(ix.find(5, |s| s == 1), Some(1));
        assert_eq!(ix.len(), 1);
    }

    /// The one-multiply hash spreads numbers a host might give (in a row, or
    /// by a stride) over an index half full, whatever the seed: a find
    /// looks at few places.
    #[test]
    fn numbers_spread_whatever_the_seed() {
        for seed in (0..2_000).chain([u64::MAX, 1 << 63]) {
            let keys = Keys::new(seed);
            for shift in [0, 8, 16, 24] {
                let mut ix = Index::default();
                for n in 0..4096u32 {
                    ix.insert(keys.number(u64::from(n) << shift), n);
                }
                let mask = len64(&ix.places) - 1;
                let (mut sum, mut most) = (0, 0);
                for (at, p) in (0u64..).zip(&ix.places) {
                    if p.id != NONE {
                        let far = at.wrapping_sub(p.hash) & mask;
                        sum += far;
                        most = most.max(far);
                    }
                }
                assert!(sum < 4096 && most < 64, "seed {seed}, shift {shift}: {sum} places past, {most} at most");
            }
        }
    }

    #[test]
    fn the_seed_moves_the_hash() {
        let (a, b) = (Keys::new(1), Keys::new(2));
        assert_ne!(a.text(0, b"orders"), b.text(0, b"orders"));
        assert_ne!(a.text(0, b"orders"), a.text(1, b"orders"));
        assert_ne!(a.text(0, b"orders"), a.text(0, b"orders\0"));
        assert_ne!(a.pair(1, 2), a.pair(2, 1));
        // Texts of 0 to 40 bytes, every length and both halves of a round.
        let long = [7u8; 40];
        let mut seen = Vec::new();
        for n in 0..=40 {
            let h = a.text(0, &long[..n]);
            assert!(!seen.contains(&h));
            seen.push(h);
        }
    }
}
