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
//! to apply.
//!
//! **Ids a tail row names**. A leader's tail row names the overlay id its
//! key had when judged. The key leaves at its first whole-row set applied,
//! and a later record of it judged before then still names that id, so a
//! row stays in the ring, with the row number of the place its key left
//! for, until no tail row names it: the apply from tail rows finds the
//! place there, with no hash. A follower's apply names no id, so its rows
//! go as their keys leave.
use alloc::collections::VecDeque;
use alloc::vec::Vec;
use wire::num::{ix, len32};
use wire::Version;

use crate::index::{Id, Index, ID_MAX};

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
    /// Whether a record judged for it may hold bytes (value tag 10): the
    /// key has no applied value, so every record judged for it is past it.
    bytes: bool,
    /// Whether the key is still here: it leaves at its first apply.
    live: bool,
    /// How many tail rows name this id; the row stays in the ring while
    /// one does, even once its key has left.
    refs: u32,
    /// The row number of the place its key left for.
    place: u32,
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
    /// Whether it holds no key.
    pub(crate) fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// Its keys' and rows' room in bytes, when the tally is built (CP1).
    #[cfg(feature = "tally")]
    pub(crate) fn room(&self) -> u64 {
        crate::tally::cap(&self.keys) + crate::tally::cap(&self.rows)
    }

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
        self.rows.push_back(Row { at, len, hash, end, here, bytes: false, live: true, refs: 0, place: 0 });
        u32::try_from(id).expect("kernel: an overlay id is below 2^31")
    }

    /// Takes back overlay id `id`, the last key put, before a batch's
    /// first item put it (`writer-judging.6`; `whole.rs`): no tail row
    /// names it any more, and its index entry is gone.
    pub(crate) fn unput(&mut self, id: u32) {
        let held = u64::try_from(self.rows.len()).unwrap_or(u64::MAX);
        assert!(
            held > 0 && (self.first + held - 1) % IDS == u64::from(id),
            "kernel: a batch takes back only the overlay's last key"
        );
        if let Some(r) = self.rows.pop_back() {
            assert!(r.refs == 0, "kernel: a key taken back is named by no tail row");
            self.keys.truncate(ix(r.at));
        }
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

    /// Moves the log end of overlay id `id` as `Place::move_end` does:
    /// nothing of an overlay key is applied, so only its records and this
    /// one may hold bytes.
    #[inline]
    pub(crate) fn move_end(&mut self, id: u32, end: Version, here: bool, holds: bool) {
        self.set_end(id, end, here);
        self.set_bytes(id, holds || self.bytes(id));
    }

    /// For an expiry (`expiry.rs`), off the write's path: the key of
    /// overlay id `id` if it is still in the overlay and there at the log
    /// end. It reads the row itself, so the write's own helpers keep the
    /// callers they had.
    #[cold]
    pub(crate) fn there_key(&self, id: u32) -> Option<&[u8]> {
        let i = u32::try_from((u64::from(id) + IDS - self.first) % IDS).ok()?;
        let r = self.rows.get(ix(i))?;
        (r.live && r.here).then(|| &self.keys[ix(r.at)..ix(r.at + r.len)])
    }

    /// An expiry's record removed overlay id `id`'s key at the log end, at
    /// version `v`: not there, and named by the expiry's tail row until it
    /// is applied. Off the write's path, as [`Overlay::there_key`] is.
    #[cold]
    pub(crate) fn expired(&mut self, id: u32, v: Version) {
        let i = ix(self.at(id));
        let r = &mut self.rows[i];
        r.end = v;
        r.here = false;
        r.refs += 1;
    }

    /// Whether a record judged for overlay id `id` may hold bytes.
    pub(crate) fn bytes(&self, id: u32) -> bool {
        self.rows[ix(self.at(id))].bytes
    }

    /// Sets whether a record judged for overlay id `id` may hold bytes.
    pub(crate) fn set_bytes(&mut self, id: u32, on: bool) {
        let i = ix(self.at(id));
        self.rows[i].bytes = on;
    }

    /// The key's hash of overlay id `id`, which moves its index entry with
    /// no new hash.
    pub(crate) fn hash(&self, id: u32) -> u32 {
        self.rows[ix(self.at(id))].hash
    }

    /// The key's bytes of overlay id `id`.
    pub(crate) fn key_of(&self, id: u32) -> &[u8] {
        self.key(&self.rows[ix(self.at(id))])
    }

    /// A tail row names overlay id `id`: the id keeps its row until the
    /// tail row lets it go.
    pub(crate) fn hold(&mut self, id: u32) {
        let i = ix(self.at(id));
        self.rows[i].refs += 1;
    }

    /// A tail row that named overlay id `id` is gone.
    pub(crate) fn release(&mut self, id: u32) {
        let i = ix(self.at(id));
        self.rows[i].refs -= 1;
        self.trim();
    }

    /// The row number of the place overlay id `id`'s key left for, or none
    /// while the key is still here.
    pub(crate) fn moved(&self, id: u32) -> Option<u32> {
        let r = &self.rows[ix(self.at(id))];
        (!r.live).then_some(r.place)
    }

    /// Overlay id `id`'s key left for the place of row number `place`. The
    /// ring's head moves past the keys that left, once no tail row names
    /// them.
    pub(crate) fn leave(&mut self, id: u32, place: u32) {
        let i = ix(self.at(id));
        self.rows[i].live = false;
        self.rows[i].place = place;
        self.trim();
    }

    /// Moves the ring's head past the keys that left and that no tail row
    /// names, and drops their bytes once they are half the arena. Kept
    /// inline, as the window's save is (spec/SURFACE.md 5.13).
    #[inline]
    fn trim(&mut self) {
        while self.rows.front().is_some_and(|r| !r.live && r.refs == 0) {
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

    /// E9, E5: every key leaves the overlay, and its entry leaves the key
    /// index. Ids count on from the ring's end, so none names a key that
    /// went.
    pub(crate) fn clear(&mut self, index: &mut Index) {
        for (r, k) in self.rows.iter().zip(0u64..) {
            if r.live {
                let id = u32::try_from((self.first + k) % IDS).expect("kernel: an overlay id is below 2^31");
                index.remove(r.hash, Id::Overlay(id));
            }
        }
        let held = u64::try_from(self.rows.len()).unwrap_or(u64::MAX);
        self.first = (self.first + held) % IDS;
        self.rows.clear();
        self.keys.clear();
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
    use crate::v;
    use alloc::vec;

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
        o.leave(2, 0);
        o.leave(0, 0);
        // The head moved past 0; 2 waits behind 1.
        assert_eq!(keys(&o), [vec![1; 3], vec![3; 3], vec![4; 3], vec![5; 3]]);
        o.set_end(4, v(9), false);
        o.leave(1, 0);
        // 0 to 2 left: their bytes are half the arena, kept until they are
        // more than half.
        assert_eq!(o.keys.len(), 18);
        o.leave(3, 0);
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
            o.leave(id, 0);
        }
        assert!(o.keys.is_empty() && o.rows.is_empty(), "an empty ring keeps no bytes");
    }

    /// A key that left stays in the ring, with its place, while a tail row
    /// names its id, and goes when the last lets it go.
    #[test]
    fn a_key_held_by_tail_rows_stays_with_its_place_until_let_go() {
        let mut o = Overlay::default();
        let a = o.put(b"a", 1, v(1), true);
        let b = o.put(b"b", 2, v(2), true);
        o.hold(a);
        o.hold(a);
        assert_eq!(o.moved(a), None);
        o.leave(a, 40);
        o.leave(b, 41);
        assert_eq!((o.moved(a), o.moved(b)), (Some(40), Some(41)));
        assert!(keys(&o).is_empty(), "a key that left is not in the overlay's view");
        o.release(a);
        assert_eq!(o.rows.len(), 2, "one tail row still names a");
        o.release(a);
        assert!(o.rows.is_empty() && o.keys.is_empty(), "both go once none is named");
        assert_eq!(o.put(b"c", 3, v(3), true), 2);
    }

    #[test]
    fn ids_wrap_below_the_key_index_bound() {
        let mut o = Overlay { first: IDS - 2, ..Overlay::default() };
        let ids: Vec<u32> = (0..4u8).map(|k| o.put(&[k], 0, v(1), true)).collect();
        assert_eq!(ids, [ID_MAX - 1, ID_MAX, 0, 1]);
        o.leave(ID_MAX - 1, 0);
        o.leave(ID_MAX, 0);
        assert!(o.key_is(0, &[2]) && o.key_is(1, &[3]));
        assert_eq!(o.first, 0);
    }
}
