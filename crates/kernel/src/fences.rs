//! The fence table (DESIGN 2.5, "Fences"; spec/SURFACE.md 5.16): per
//! `(slot, lock name)`, the highest lock token the group has seen, applied
//! and at the log end.
//!
//! A writer that holds a lock writes under its token, the version of the
//! write that took it (`Guard::Lock`). The judge refuses `fenced` a write
//! whose token is below the fence at the log end (`fence-tokens.1`,
//! `judge.rs`), and each write it takes under a lock raises the fence to
//! the token as its first record is put; that record carries the lock,
//! SHAPES 5.2 field 13, so every copy's apply raises its applied layer at
//! the same place (`fence-tokens.2`). A fence is never taken out, so it
//! stays after the lock row is gone.
//!
//! **Two layers, as the stream table's.** The judge reads and raises the
//! log end; the apply raises the applied layer at each record that carries
//! a lock: from its bytes, or, for an entry this copy judged, from the
//! raises its judge kept, one per record taken under a lock with its tail
//! row's place in the order judged ([`Fences::raise_end`]). A batch put
//! back undoes its raises, last first, each to the fence before it. A loss
//! and a drop set each fence a raise names back to its applied layer, and
//! a gain every fence; then a fold of the tail raises the log end again
//! from the records' locks. A fence a raise made goes when that raise is
//! put back or dropped, so a copy holds only the fences of records it
//! holds, and a leader's table is as large as a follower's. A follower's
//! apply raises only the applied layer, as it notes a stream's.
//!
//! **Its own index.** `(slot, name)` finds a fence's number in an open
//! addressing table, linear probing, entries `id + 1`, 0 empty, that
//! doubles past half full. A probe starts at SipHash-1-3 of the slot and
//! the name under the group's key ([`lock_hash`]), so names a writer picks
//! cannot be made to start in one place. The names sit one after another
//! in one arena. A fence is made by the first raise of its lock; a test
//! of a lock the table does not hold reads (0, 0) and makes nothing.
use alloc::collections::VecDeque;
use alloc::vec;
use alloc::vec::Vec;
use rule::rule;
use wire::num::{ix, ix64, len32, len64};
use wire::record::{Ending, Record};
use wire::Version;

use crate::index::{lock_hash, Key};
use crate::snap::Span;
use crate::streams::back;

/// One lock of one slot: where its name sits in the arena, and its fence
/// in each layer, as a version's number (0 for none).
#[derive(Clone, Copy, Debug)]
struct Fence {
    slot: u16,
    len: u32,
    at: u64,
    applied: u64,
    end: u64,
}

/// A raise at the log end: the place in the order judged of the tail row
/// whose record carries the lock, the fence's number, whether the raise
/// made the fence, the token, and the fence at the log end before it,
/// which a put back sets again.
#[derive(Clone, Copy, Debug)]
struct Raise {
    g: u64,
    id: u32,
    made: bool,
    token: u64,
    before: u64,
}

/// Where the table's probe for one `(slot, name)` ended ([`Fences::at_end`]):
/// its fence's number, or the empty index slot where it would go, good
/// while the table is as it was then. The judge's raise of the write it
/// tested takes it, so a write hashes its lock's name once.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Probe {
    at: Result<u32, u32>,
    era: u32,
}

/// The group's fences.
#[derive(Debug)]
pub(crate) struct Fences {
    /// The index: `id + 1` per slot of the table, 0 empty.
    slots: Vec<u32>,
    /// How many slots the index has, a power of two.
    size: u32,
    list: Vec<Fence>,
    /// Every lock's name, one after another.
    names: Vec<u8>,
    /// The raises at the log end whose tail rows have not been applied, in
    /// the order judged.
    raises: VecDeque<Raise>,
    /// The key its probes start by: the group's.
    key: Key,
    /// Counts each fence made or taken out, so a [`Probe`] from before
    /// one is not used.
    era: u32,
}

/// The first size of the index.
const START: u32 = 16;

/// The fence `old` raised by a write taken under `token`: the larger of
/// the two, since a fence never goes back. Off, it never rises.
fn raised(old: u64, token: u64) -> u64 {
    rule!("fence-tokens.2", old.max(token), off = old)
}

impl Fences {
    /// An empty table whose probes start by `key`.
    pub(crate) fn new(key: Key) -> Fences {
        Fences {
            slots: vec![0; ix(START)],
            size: START,
            list: Vec::new(),
            names: Vec::new(),
            raises: VecDeque::new(),
            key,
            era: 0,
        }
    }

    /// Its index's, its list's, its names' and its raises' room in bytes,
    /// when the tally is built (CP1).
    #[cfg(feature = "tally")]
    pub(crate) fn room(&self) -> u64 {
        use crate::tally::cap;
        cap(&self.slots) + cap(&self.list) + cap(&self.names) + cap(&self.raises)
    }

    /// The name of the fence numbered `id`.
    fn name(&self, id: u32) -> &[u8] {
        let f = &self.list[ix(id)];
        &self.names[ix64(f.at)..ix64(f.at + u64::from(f.len))]
    }

    /// Where `(slot, name)` starts its probe in an index of `mask + 1`
    /// slots: the low bits of [`lock_hash`].
    fn start(key: &Key, slot: u16, name: &[u8], mask: u32) -> u32 {
        let [a, b, c, d, ..] = lock_hash(key, slot, name).to_le_bytes();
        u32::from_le_bytes([a, b, c, d]) & mask
    }

    /// The probe for `(slot, name)`: its fence's number, or the empty
    /// index slot where it would go.
    fn probe(&self, slot: u16, name: &[u8]) -> Result<u32, u32> {
        let mask = self.size - 1;
        let mut at = Fences::start(&self.key, slot, name, mask);
        loop {
            match self.slots[ix(at)] {
                0 => return Err(at),
                e => {
                    if self.list[ix(e - 1)].slot == slot && self.name(e - 1) == name {
                        return Ok(e - 1);
                    }
                }
            }
            at = (at + 1) & mask;
        }
    }

    /// The number of `(slot, name)`'s fence, made if the table has none,
    /// and whether it was made.
    fn find(&mut self, slot: u16, name: &[u8]) -> (u32, bool) {
        let at = self.probe(slot, name);
        self.make(slot, name, at)
    }

    /// [`Fences::find`] once its probe gave `at`.
    fn make(&mut self, slot: u16, name: &[u8], at: Result<u32, u32>) -> (u32, bool) {
        let hole = match at {
            Ok(id) => return (id, false),
            Err(hole) => hole,
        };
        self.era = self.era.wrapping_add(1);
        let id = len32(&self.list).filter(|&n| n < u32::MAX).expect("kernel: fewer than 2^32 fences in a group");
        let len = len32(name).expect("kernel: a lock's name is below 4 GiB");
        self.list.push(Fence { slot, len, at: len64(&self.names), applied: 0, end: 0 });
        self.names.extend_from_slice(name);
        self.slots[ix(hole)] = id + 1;
        if u64::from(id + 1) * 2 > u64::from(self.size) {
            self.grow();
        }
        (id, true)
    }

    /// Takes out fence `id`, made by a raise put back or dropped: its index
    /// slot is emptied and its name leaves the arena. Only the newest fence
    /// is taken out, so this is safe for linear probing: each fence made
    /// after it went first, last first, and each other one was put in, or
    /// put again in its number's order as the index grew, before it, so no
    /// other's probe crosses its slot. The index is then as it was before
    /// the fence was made, or larger.
    fn unmake(&mut self, id: u32) {
        self.era = self.era.wrapping_add(1);
        let f = self.list[ix(id)];
        let mask = self.size - 1;
        let mut at = Fences::start(&self.key, f.slot, self.name(id), mask);
        while self.slots[ix(at)] != id + 1 {
            at = (at + 1) & mask;
        }
        self.slots[ix(at)] = 0;
        self.names.truncate(ix64(f.at));
        self.list.pop();
    }

    /// Whether the raise `r`, put back or dropped, takes out the fence it
    /// made: it made it, nothing applied raised it, and it is the newest.
    /// Undone last first, a fence a raise made is the newest by then, as
    /// any made later was made by a later raise; the test keeps a slip from
    /// taking out another.
    fn goes(&self, r: &Raise) -> bool {
        r.made && self.list[ix(r.id)].applied == 0 && len32(&self.list) == Some(r.id + 1)
    }
    /// Doubles the index and puts each fence in again.
    fn grow(&mut self) {
        let size = self.size.checked_mul(2).expect("kernel: a fence index below 2^32 slots");
        let mask = size - 1;
        let mut slots = vec![0; ix(size)];
        for id in 0..len32(&self.list).unwrap_or(u32::MAX) {
            let f = self.list[ix(id)];
            let mut at = Fences::start(&self.key, f.slot, self.name(id), mask);
            while slots[ix(at)] != 0 {
                at = (at + 1) & mask;
            }
            slots[ix(at)] = id + 1;
        }
        self.slots = slots;
        self.size = size;
    }

    /// The fence the judge tests a write under the lock `name` in `slot`
    /// against: the log end's, (0, 0) for a lock never raised, and the
    /// probe that found it. It makes nothing.
    pub(crate) fn at_end(&self, slot: u16, name: &str) -> (Version, Probe) {
        let at = self.probe(slot, name.as_bytes());
        let fence = match at {
            Ok(id) => back(self.list[ix(id)].end),
            Err(_) => Version::ZERO,
        };
        (fence, Probe { at, era: self.era })
    }

    /// The fence applied of the lock `name` in `slot`, (0, 0) for one never
    /// raised.
    pub(crate) fn applied_of(&self, slot: u16, name: &[u8]) -> Version {
        self.probe(slot, name).map_or(Version::ZERO, |id| back(self.list[ix(id)].applied))
    }

    /// The judge's raise (`fence-tokens.2`): the log end's fence of the
    /// lock `name` in `slot` rises to `token` as the record of the tail
    /// row at `g` in the order judged is put, and the raise is kept until
    /// that row is applied or goes. `probe` is the test's of the same
    /// write, if it was tested, used while the table is as it was then.
    pub(crate) fn raise_end(&mut self, slot: u16, name: &str, token: Version, g: u64, probe: Option<Probe>) {
        let at = match probe {
            Some(p) if p.era == self.era => p.at,
            _ => self.probe(slot, name.as_bytes()),
        };
        let (id, made) = self.make(slot, name.as_bytes(), at);
        let f = &mut self.list[ix(id)];
        let before = f.end;
        f.end = raised(before, token.number());
        self.raises.push_back(Raise { g, id, made, token: token.number(), before });
    }

    /// The apply's raise from a record's bytes: the applied layer's fence
    /// of the lock `name` in `slot` rises to `token`.
    pub(crate) fn raise_applied(&mut self, slot: u16, name: &str, token: Version) {
        let (id, _) = self.find(slot, name.as_bytes());
        let f = &mut self.list[ix(id)];
        f.applied = raised(f.applied, token.number());
    }

    /// The apply from bytes' raise (`fence-tokens.2`): the record `rec` of
    /// `slot`, which has more flags, raises the applied layer by the lock
    /// it carries, if it does. Gives its row's end and length, fields 12
    /// and 15, none for none, which the same flags say.
    #[cold]
    pub(crate) fn applied_from(&mut self, slot: u16, rec: &Record<'_>) -> Ending {
        if let Some(l) = rec.lock() {
            self.raise_applied(slot, l.name, l.token);
        }
        rec.ending().unwrap_or_default()
    }

    /// The tail rows before `popped` in the order judged were applied:
    /// their raises leave, and with `rows`, an entry applied from its tail
    /// rows, each raises the applied layer as its record's bytes would.
    #[inline]
    pub(crate) fn applied_to(&mut self, popped: u64, rows: bool) {
        if self.raises.front().is_some_and(|r| r.g < popped) {
            self.applied_cold(popped, rows);
        }
    }

    #[cold]
    fn applied_cold(&mut self, popped: u64, rows: bool) {
        while let Some(r) = self.raises.front().copied().filter(|r| r.g < popped) {
            self.raises.pop_front();
            if rows {
                let f = &mut self.list[ix(r.id)];
                f.applied = raised(f.applied, r.token);
            }
        }
    }

    /// A batch put back to where the tail had pushed `pushed` rows: each
    /// raise of a row since leaves, last first, its fence set back to what
    /// it was before, or taken out if the raise made it
    /// (`writer-judging.6`).
    pub(crate) fn undo(&mut self, pushed: u64) {
        while let Some(r) = self.raises.back().copied().filter(|r| r.g >= pushed) {
            self.raises.pop_back();
            if self.goes(&r) {
                self.unmake(r.id);
            } else {
                self.list[ix(r.id)].end = r.before;
            }
        }
    }

    /// A loss or a drop: each fence a raise names goes back to its applied
    /// layer, last first, and one the raise made is taken out; the raises
    /// go.
    pub(crate) fn reset_raised(&mut self) {
        while let Some(r) = self.raises.pop_back() {
            if self.goes(&r) {
                self.unmake(r.id);
            } else {
                let f = &mut self.list[ix(r.id)];
                f.end = f.applied;
            }
        }
    }

    /// A gain's start: every fence's log end goes back to its applied
    /// layer, since a follower's apply raises only that one.
    pub(crate) fn reset_ends(&mut self) {
        self.raises.clear();
        for f in &mut self.list {
            f.end = f.applied;
        }
    }

    /// The applied layer, for a cut (`snap.rs`): each fence an applied
    /// record raised, its slot, where its lock's name sits in the names, and
    /// its token, in the order the fences were made; and the names.
    pub(crate) fn applied(&self) -> (Vec<(u16, Span, Version)>, Vec<u8>) {
        let one = |f: &Fence| (f.slot, Span { at: f.at, len: f.len }, back(f.applied));
        (self.list.iter().filter(|f| f.applied != 0).map(one).collect(), self.names.clone())
    }

    /// How many fences the table holds.
    pub(crate) fn count(&self) -> u32 {
        len32(&self.list).unwrap_or(u32::MAX)
    }

    /// Each fence, in the order they were made: its slot, its lock's name,
    /// and its fence applied and at the log end.
    pub(crate) fn each(&self, f: &mut dyn FnMut(u16, &str, Version, Version)) {
        for id in 0..self.count() {
            let fence = self.list[ix(id)];
            let name = core::str::from_utf8(self.name(id)).unwrap_or_default();
            f(fence.slot, name, back(fence.applied), back(fence.end));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::v;
    use alloc::format;
    use alloc::string::{String, ToString};

    #[test]
    fn a_fence_keeps_its_number_as_the_index_grows() {
        let mut t = Fences::new(Key::FIXED);
        let names: Vec<String> = (0..200).map(|i| format!("lock-{i}")).collect();
        for (i, n) in (0u64..).zip(&names) {
            t.raise_end(u16::try_from(i % 3).unwrap(), n, v(i + 1), i, None);
        }
        assert_eq!(t.count(), 200);
        assert!(t.size >= 512, "grown past half full: {}", t.size);
        for (i, n) in (0u64..).zip(&names) {
            assert_eq!(t.at_end(u16::try_from(i % 3).unwrap(), n).0, v(i + 1), "{n}");
            // The same name in another slot is another lock.
            assert_eq!(t.at_end(u16::try_from(i % 3 + 3).unwrap(), n).0, Version::ZERO, "{n}");
        }
        // A test of a lock never raised makes nothing.
        assert_eq!(t.at_end(9, "none").0, Version::ZERO);
        assert_eq!(t.count(), 200);
    }

    #[test]
    fn fences_made_and_put_back_go_and_the_rest_still_read() {
        let mut t = Fences::new(Key::FIXED);
        let name = |i: u64| format!("lock-{i}");
        let slot = |i: u64| u16::try_from(i % 3).unwrap();
        for i in 0..100 {
            t.raise_end(slot(i), &name(i), v(i + 1), i, None);
        }
        t.applied_to(100, true);
        // A hundred more, the index growing among them, then a put back of
        // them all, last first: each goes, its index slot and its name too.
        for i in 100..200 {
            t.raise_end(slot(i), &name(i), v(i + 1), i, None);
        }
        assert!(t.size >= 512);
        t.undo(100);
        assert_eq!((t.count(), len64(&t.names)), (100, (0..100).map(|i| len64(name(i).as_bytes())).sum()));
        for i in 0..200 {
            let want = if i < 100 { v(i + 1) } else { Version::ZERO };
            assert_eq!(t.at_end(slot(i), &name(i)).0, want, "{i}");
        }
        // Made again, in another order: each found where it was put.
        for i in (100..200).rev() {
            t.raise_end(slot(i), &name(i), v(i + 2), 100 + 199 - i, None);
        }
        for i in 0..200 {
            let want = if i < 100 { v(i + 1) } else { v(i + 2) };
            assert_eq!(t.at_end(slot(i), &name(i)).0, want, "{i}");
        }
        // A drop: the ones its raises made go, the applied ones stay.
        t.raise_end(0, &name(0), v(900), 300, None);
        t.reset_raised();
        assert_eq!((t.count(), t.at_end(0, &name(0)).0, t.at_end(1, &name(199)).0), (100, v(1), Version::ZERO));
    }

    #[test]
    fn raises_undo_last_first_and_apply_once() {
        let mut t = Fences::new(Key::FIXED);
        t.raise_end(1, "a", v(5), 0, None);
        t.raise_end(1, "a", v(7), 1, None);
        t.raise_end(1, "b", v(2), 2, None);
        // A put back to two rows: b's raise goes, and b with it, since the
        // raise made it; then the rest stay.
        t.undo(2);
        assert_eq!((t.at_end(1, "a").0, t.at_end(1, "b").0, t.count()), (v(7), Version::ZERO, 1));
        t.undo(1);
        assert_eq!(t.at_end(1, "a").0, v(5));
        // The row at 0 applied from its tail row raises the applied layer.
        t.applied_to(1, true);
        let mut seen = Vec::new();
        t.each(&mut |slot, name, a, e| seen.push((slot, name.to_string(), a, e)));
        assert_eq!(seen, [(1, "a".into(), v(5), v(5))]);
        // A raise from bytes, then a loss: the log end goes back to applied.
        t.raise_end(1, "a", v(9), 1, None);
        t.raise_applied(1, "b", v(3));
        t.reset_raised();
        assert_eq!((t.at_end(1, "a").0, t.at_end(1, "b").0), (v(5), Version::ZERO));
        // A gain: every log end from the applied layer.
        t.reset_ends();
        assert_eq!(t.at_end(1, "b").0, v(3));
    }
}
