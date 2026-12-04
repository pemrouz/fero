//! The overlay (DESIGN 2.2, 2.6): keys the judge took a record for while
//! they had no place yet.
//!
//! A new key's first record is judged long before it is applied, and its
//! place is made only at the apply. Until then the key's log-end facts
//! live here: its version and whether it is there at the log end, with its
//! key's bytes and its 32-bit hash. The key index names it by an overlay id
//! meanwhile, so the judge finds it as it finds a place (`fold-all.2`).
//!
//! **A ring.** The keys' bytes go into one arena in the order judged, and
//! the rows into a ring of the same order. The apply moves a key to its
//! place at the key's first record applied, so keys leave in about the
//! order they came: the ring's head moves past the keys that left, and
//! the arena's bytes before the head's are dropped once they are more than
//! half of it, or all of them when the ring is empty. An overlay id is a
//! row's place in the ring counted from the ring's start, modulo 2^31, so
//! ids stay below the key index's bound and never name two live rows.
//!
//! **No count of pending records.** The model moves a key to its place at
//! its first record applied and the place takes the key's log-end facts
//! from then on, so the overlay keeps no count of the key's records still
//! to apply (a builder's line in STATUS).
use alloc::collections::VecDeque;
use alloc::vec::Vec;
use wire::num::{ix, len32};
use wire::Version;

use crate::index::ID_MAX;

/// How many overlay ids there are: ids count modulo this.
const IDS: u64 = ID_MAX as u64 + 1;

/// One key in the overlay.
#[derive(Clone, Copy, Debug)]
struct Row {
    /// Where its bytes start in the arena, and how many.
    at: u32,
    len: u32,
    hash: u32,
    end: Version,
    here: bool,
    /// Whether the key is still here: it leaves at its first apply.
    live: bool,
}

/// The overlay of one group.
#[derive(Debug, Default)]
pub(crate) struct Overlay {
    keys: Vec<u8>,
    rows: VecDeque<Row>,
    /// The id of the ring's first row.
    first: u64,
}

impl Overlay {
    /// The ring's place of overlay id `id`.
    fn at(&self, id: u32) -> u32 {
        let i = (u64::from(id) + IDS - self.first) % IDS;
        u32::try_from(i).expect("kernel: an overlay place is below 2^31")
    }

    /// The bytes of a row's key.
    fn key(&self, r: &Row) -> &[u8] {
        &self.keys[ix(r.at)..ix(r.at + r.len)]
    }

    /// Puts a key judged with no place in the overlay with its log-end
    /// facts, and gives its overlay id.
    pub(crate) fn put(&mut self, key: &[u8], hash: u32, end: Version, here: bool) -> u32 {
        let held = u64::try_from(self.rows.len()).unwrap_or(u64::MAX);
        assert!(held < IDS, "kernel: the overlay holds fewer than 2^31 keys");
        let id = (self.first + held) % IDS;
        let at = len32(&self.keys).expect("kernel: the overlay's keys hold below 4 GiB");
        let len = len32(key).expect("kernel: a key is below 4 GiB");
        self.keys.extend_from_slice(key);
        self.rows.push_back(Row { at, len, hash, end, here, live: true });
        u32::try_from(id).expect("kernel: an overlay id is below 2^31")
    }

    /// Whether overlay id `id` holds `key`.
    pub(crate) fn key_is(&self, id: u32, key: &[u8]) -> bool {
        self.key(&self.rows[ix(self.at(id))]) == key
    }

    /// The log-end facts of overlay id `id`: its version and whether it is
    /// there.
    pub(crate) fn end(&self, id: u32) -> (Version, bool) {
        let r = &self.rows[ix(self.at(id))];
        (r.end, r.here)
    }

    /// Sets the log-end facts of overlay id `id`.
    pub(crate) fn set_end(&mut self, id: u32, end: Version, here: bool) {
        let i = ix(self.at(id));
        let r = &mut self.rows[i];
        r.end = end;
        r.here = here;
    }

    /// The key's hash of overlay id `id`, which moves its index entry with
    /// no new hash.
    pub(crate) fn hash(&self, id: u32) -> u32 {
        self.rows[ix(self.at(id))].hash
    }

    /// Overlay id `id`'s key left for its place. The ring's head moves past
    /// the keys that left.
    pub(crate) fn leave(&mut self, id: u32) {
        let i = ix(self.at(id));
        self.rows[i].live = false;
        while self.rows.front().is_some_and(|r| !r.live) {
            self.rows.pop_front();
            self.first = (self.first + 1) % IDS;
        }
        match self.rows.front() {
            None => self.keys.clear(),
            Some(f) if ix(f.at) > self.keys.len() / 2 => {
                let cut = f.at;
                self.keys.drain(..ix(cut));
                for r in &mut self.rows {
                    r.at -= cut;
                }
            }
            Some(_) => {}
        }
    }

    /// Each key still in the overlay, in the order judged: its bytes, its
    /// version and whether it is there at the log end.
    pub(crate) fn each(&self, mut f: impl FnMut(&[u8], Version, bool)) {
        for r in self.rows.iter().filter(|r| r.live) {
            f(self.key(r), r.end, r.here);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    fn v(seq: u64) -> Version {
        Version::new(0, seq).unwrap()
    }

    fn keys(o: &Overlay) -> Vec<Vec<u8>> {
        let mut out = Vec::new();
        o.each(|k, _, _| out.push(k.to_vec()));
        out
    }

    #[test]
    fn keys_leave_in_any_order_and_ids_keep_naming_their_rows() {
        let mut o = Overlay::default();
        let ids: Vec<u32> = (0..6u8).map(|k| o.put(&[k; 3], u32::from(k), v(u64::from(k)), true)).collect();
        assert_eq!(ids, [0, 1, 2, 3, 4, 5]);
        o.leave(2);
        o.leave(0);
        // The head moved past 0; 2 waits behind 1.
        assert_eq!(keys(&o), [vec![1; 3], vec![3; 3], vec![4; 3], vec![5; 3]]);
        o.set_end(4, v(9), false);
        o.leave(1);
        // 0 to 2 left: their bytes are half the arena, kept until they are
        // more than half.
        assert_eq!(o.keys.len(), 18);
        o.leave(3);
        assert_eq!(o.keys.len(), 6, "the bytes before the head are dropped");
        for id in [4, 5] {
            let k = u8::try_from(id).unwrap();
            assert!(o.key_is(id, &[k; 3]));
            assert_eq!(o.hash(id), id);
        }
        assert_eq!(o.end(4), (v(9), false));
        assert_eq!(o.end(5), (v(5), true));
        let next = o.put(b"new", 7, v(10), true);
        assert_eq!(next, 6, "an id counts on from the ring's start");
        for id in [4, 5, 6] {
            o.leave(id);
        }
        assert!(o.keys.is_empty() && o.rows.is_empty(), "an empty ring keeps no bytes");
    }

    #[test]
    fn ids_wrap_below_the_key_index_bound() {
        let mut o = Overlay { first: IDS - 2, ..Overlay::default() };
        let ids: Vec<u32> = (0..4u8).map(|k| o.put(&[k], 0, v(1), true)).collect();
        assert_eq!(ids, [ID_MAX - 1, ID_MAX, 0, 1]);
        o.leave(ID_MAX - 1);
        o.leave(ID_MAX);
        assert!(o.key_is(0, &[2]) && o.key_is(1, &[3]));
        assert_eq!(o.first, 0);
    }
}
