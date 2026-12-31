//! A side table by place, in two layers (DESIGN 2.5, "Rows with an end"
//! and "Rows tied to a session"): what a row may hold beside its place
//! that most rows have none of, its end and length (`expiry.rs`) and its
//! tie (`ties.rs`).
//!
//! **Two layers.** Each copy keeps a row's value with the row: applied,
//! and at the log end. Bits of the place's word 4 say whether the row
//! holds one ([`Hook::has`]). The applied value sits in a table by the
//! row's place, an entry only while it has one. The log end's own sits in
//! a second table by place only while the judge has moved it past the
//! applied one, and only where the bits cannot say it: an end at the log
//! end gone, as an expiry's, is its bit alone ([`Hook::at_end`]). So a row
//! whose log end is what it applied, every row of a follower's and of a
//! leader's once its apply catches up, has one entry at most, and a row
//! with none costs no byte (spec/SURFACE.md 5.13 pick 4). A key judged
//! with no place yet keeps its log-end value in a third table by its
//! overlay id, and the place it leaves for takes it.
//!
//! **One find.** The log-end value is one find where the bits say which
//! table holds it ([`Hook::none_applied`]: an end at the log end with
//! none applied is the second table's), or while the second table is
//! empty; else the second table is looked in first, then the first.
//!
//! **The moves.** The apply sets the applied value from a whole-row
//! record and keeps it on a field record; where the log end is not past
//! the record, the log-end value follows the applied one and the second
//! table's entry goes. The judge moves the log-end value alone, and a
//! batch put back, a loss and a drop set it back (`whole.rs`, `lead.rs`):
//! where it is the applied one again, its entry goes. Each change of a
//! log-end value is told to the table's [`Hook`], beside it: the ends'
//! heap by time, the ties' index by session. A hook made again is given
//! every applied value, those whose bits say none at the log end among
//! them, and their count ([`Side::bare`]), so it never reads a place.
//!
//! **Two kinds of table, not one.** The ends and the ties are each a
//! table of this kind, so a row with both pays one find in each where the
//! apply changes it. One table of both would pay one find, but its entry
//! is twice as large: a follower's rows with an end alone held 69 bytes a
//! row in it, past the 64 of spec/SURFACE.md 5.13, "What a ttl costs".

use alloc::collections::BTreeMap;
use alloc::vec::Vec;
use core::cell::Cell;
use core::fmt::Debug;

use wire::num::{ix, ix64};

use crate::chunks::Chunks;
use crate::place::Place;

/// A row's name to a hook: a place's row number, or a key in the
/// overlay's id past this bit.
pub(crate) const IN_OVERLAY: u64 = 1 << 32;

/// What a side table's values mean, and what keeps them in order beside
/// it.
pub(crate) trait Hook {
    /// A row's value; its `Default` is none.
    type V: Copy + Default + PartialEq + Debug;
    /// Whether the place `p`'s bits say it holds a value in either layer.
    fn has(p: &Place) -> bool;
    /// Whether the place `p`'s bits say it may hold a value at the log end.
    fn at_end(p: &Place) -> bool;
    /// Whether the place `p`'s bits say it holds no applied value, so its
    /// log-end value, if any, is the second table's.
    fn none_applied(p: &Place) -> bool;
    /// Sets the place `p`'s bits for a value applied, `a`, and one at the
    /// log end, `e`.
    fn mark(p: &mut Place, a: bool, e: bool);
    /// The log-end value of `who` (a place's row number, or an overlay id
    /// past [`IN_OVERLAY`]) moved from `was` to `now`, while `stale` places
    /// hold none at the log end over a value applied ([`Side::bare`]).
    /// Gives whether the hook asks to be made again from every log-end
    /// value ([`Hook::again`]).
    fn moved(&mut self, was: Self::V, now: Self::V, who: u64, stale: u64) -> bool;
    /// The hook made again from every log-end value, as `(who, value)`:
    /// `applied`, the places' applied ones by row number, then `over`, the
    /// second table's, each over its row's in `applied` and none among
    /// them, and the overlay keys'. `stale` of `applied` are none at the
    /// log end, which the places' bits say ([`Side::bare`]).
    fn again(
        &mut self,
        applied: impl Iterator<Item = (u64, Self::V)>,
        over: impl Iterator<Item = (u64, Self::V)>,
        stale: u64,
    );
}

/// A side table in two layers, and its hook.
#[derive(Debug, Default)]
pub(crate) struct Side<H: Hook> {
    /// By the row's place: its applied value, an entry only while it has
    /// one.
    table: BTreeMap<u32, H::V>,
    /// By the row's place: its log-end value, none among them, an entry
    /// only while it is not the applied one.
    moved: ByPlace<H::V>,
    /// The last find in the first table, its row number plus 1 and the
    /// value, 0 for none: the judge of a touch with no ttl reads the row's
    /// length, then its applied value (5.13 pick 7). A write to the table
    /// drops it, but for a new place's first (`made`, `moved_in`): a find
    /// runs only on a place whose bits say it has an applied value, which
    /// a new place has not, so none named it since its row's last write.
    found: Cell<(u64, H::V)>,
    /// By a key's overlay id: its value at the log end, an entry only while
    /// it has one. Cleared with the overlay ([`Side::clear_overlay`]).
    overlay: BTreeMap<u32, H::V>,
    /// The places whose bits say none at the log end over a value
    /// applied, which have no second table entry.
    bare: u64,
    /// What keeps the log-end values in order.
    pub(crate) hook: H,
}

/// Whether `v` is none.
fn none<V: Default + PartialEq>(v: V) -> bool {
    v == V::default()
}

impl<H: Hook + Default> Side<H> {
    /// An empty table whose second layer starts its probes under `key`
    /// (`index::place_key`).
    pub(crate) fn new(key: u64) -> Side<H> {
        Side { moved: ByPlace::new(key), ..Side::default() }
    }
}

impl<H: Hook> Side<H> {
    /// The place `r`'s values, applied and at the log end.
    pub(crate) fn of(&self, c: &Chunks, r: u32) -> (H::V, H::V) {
        let p = c.place(r);
        if !H::has(p) {
            return Default::default();
        }
        let a = self.applied_of(p, r);
        (a, self.end_from(p, r, a))
    }

    /// The log-end value of the place `p`, row number `r`, whose applied
    /// one is `a`: none where its bits say so, else its second table
    /// entry's or `a`.
    fn end_from(&self, p: &Place, r: u32, a: H::V) -> H::V {
        if H::at_end(p) {
            self.moved.get(r).unwrap_or(a)
        } else {
            H::V::default()
        }
    }

    /// Whether the place `p`, row number `r`, holds a log-end value not its
    /// applied one: an entry in the second table, or bits that say none at
    /// the log end over a value applied.
    fn apart(&self, p: &Place, r: u32) -> bool {
        (!H::at_end(p) && !H::none_applied(p)) || self.moved.get(r).is_some()
    }

    /// The place `r`'s value at the log end: one read of its word 4 when
    /// it has none.
    pub(crate) fn at_end(&self, c: &Chunks, r: u32) -> H::V {
        self.end_at(c.place(r), r)
    }

    /// The place `p`'s value at the log end, row number `r`.
    pub(crate) fn end_at(&self, p: &Place, r: u32) -> H::V {
        if H::at_end(p) {
            self.end_of(p, r)
        } else {
            H::V::default()
        }
    }

    /// The log-end value of the place `p`, row number `r`, whose bits say
    /// it may have one (the module's "One find").
    fn end_of(&self, p: &Place, r: u32) -> H::V {
        if H::none_applied(p) {
            return self.moved.get(r).unwrap_or_default();
        }
        if let Some(e) = self.moved.get(r) {
            return e;
        }
        self.find(r)
    }

    /// The applied value of the place `p`, row number `r`: no find when
    /// its bits say it has none.
    pub(crate) fn applied_of(&self, p: &Place, r: u32) -> H::V {
        if H::none_applied(p) {
            H::V::default()
        } else {
            self.find(r)
        }
    }

    /// The first table's value of the row number `r`, none for none.
    fn find(&self, r: u32) -> H::V {
        let (key, kept) = self.found.get();
        if key == u64::from(r) + 1 {
            return kept;
        }
        let v = self.table.get(&r).copied().unwrap_or_default();
        self.found.set((u64::from(r) + 1, v));
        v
    }

    /// Whether a key in the overlay has a value at the log end.
    #[inline]
    pub(crate) fn in_overlay(&self) -> bool {
        !self.overlay.is_empty()
    }

    /// The overlay key `id`'s value at the log end: one test while no key
    /// in the overlay has one.
    #[inline]
    pub(crate) fn ending(&self, id: u32) -> H::V {
        if self.overlay.is_empty() {
            H::V::default()
        } else {
            self.overlay_value(id)
        }
    }

    #[cold]
    fn overlay_value(&self, id: u32) -> H::V {
        self.overlay.get(&id).copied().unwrap_or_default()
    }

    /// The place `p`, row number `r`, whose applied value is `a`: its
    /// log-end value moves to `e`, in the second table only where it is
    /// not `a`, and its bits and the hook follow. Gives what it was.
    #[inline(always)]
    #[allow(clippy::inline_always)]
    fn end_to(&mut self, p: &mut Place, r: u32, a: H::V, e: H::V) -> H::V {
        let ends = H::at_end(p);
        self.mark(p, !none(a), !none(e));
        let own = if e != a && H::at_end(p) { self.moved.insert(r, e) } else { self.moved.remove(r) };
        let was = if ends { own.unwrap_or(a) } else { H::V::default() };
        if self.hook.moved(was, e, u64::from(r), self.bare) {
            self.again();
        }
        was
    }

    /// Sets the place `p`'s bits for a value applied, `a`, and one at the
    /// log end, `e`, and keeps [`Side::bare`]'s count.
    #[inline]
    fn mark(&mut self, p: &mut Place, a: bool, e: bool) {
        let bare = |p: &Place| !H::none_applied(p) && !H::at_end(p);
        let was = bare(p);
        H::mark(p, a, e);
        match (was, bare(p)) {
            (false, true) => self.bare += 1,
            (true, false) => self.bare = self.bare.saturating_sub(1),
            _ => {}
        }
    }

    /// Sets the place `r`'s value at the log end to `e`, and keeps its
    /// applied one: gives what it was at the log end. A find of the
    /// applied value where the bits say there is one, and one of the
    /// second table; none for a place that holds none and gets none.
    pub(crate) fn put_end(&mut self, c: &mut Chunks, r: u32, e: H::V) -> H::V {
        let p = c.place_mut(r);
        if !H::has(p) && none(e) {
            return e;
        }
        let a = self.applied_of(p, r);
        self.end_to(p, r, a, e)
    }

    /// Sets the overlay key `id`'s value at the log end: gives what it
    /// was.
    pub(crate) fn put_overlay(&mut self, id: u32, e: H::V) -> H::V {
        let was = if none(e) { self.overlay.remove(&id) } else { self.overlay.insert(id, e) }.unwrap_or_default();
        if self.hook.moved(was, e, IN_OVERLAY | u64::from(id), self.bare) {
            self.again();
        }
        was
    }

    /// The overlay is dropped (`lead.rs`): its keys' values go with it.
    pub(crate) fn clear_overlay(&mut self) {
        for (id, e) in core::mem::take(&mut self.overlay) {
            // No hook asks to be made again for a value gone.
            self.hook.moved(e, H::V::default(), IN_OVERLAY | u64::from(id), self.bare);
        }
    }

    /// The place `r`'s log-end value goes back to its applied one (a
    /// loss's and a drop's reset, `lead.rs`): its second table entry goes.
    pub(crate) fn reset(&mut self, c: &mut Chunks, r: u32) {
        let p = c.place_mut(r);
        if H::has(p) && self.apart(p, r) {
            let a = self.applied_of(p, r);
            self.end_to(p, r, a, a);
        }
    }

    /// The apply's half (`apply.rs`), on the place `p`, row number `r`, a
    /// record changed: `whole` a whole-row record, `v` the value it gives
    /// the row, none for none (a whole remove gives none), and `met`
    /// whether the log end is not past the record. The applied value
    /// follows a whole-row record and stays on a field record; the log-end
    /// value follows the applied one where `met`, its second table entry
    /// gone, else stays. `v` is `None` for a record the leader judged,
    /// whose value it has not read, where `met`: the log end holds it.
    ///
    /// The apply hands it the place it holds, so that it finds the place
    /// once: this and the two below are its only calls on a side table.
    /// A row with no value that gets none costs one test; a field record
    /// on a row whose log end is its applied one finds nothing; a
    /// follower's apply never looks in the second table, which it never
    /// fills.
    #[inline]
    pub(crate) fn applied(&mut self, p: &mut Place, r: u32, whole: bool, v: Option<H::V>, met: bool) {
        if H::has(p) || (whole && v.is_none_or(|v| !none(v))) {
            self.applied_cold(p, r, whole, v, met);
        }
    }

    /// The apply's half past its one test, inlined in the apply's one
    /// call for a record or a row with more than a plain write's
    /// (`Rows::side_tables`), which is out of the plain write's path.
    #[inline]
    fn applied_cold(&mut self, p: &mut Place, r: u32, whole: bool, v: Option<H::V>, met: bool) {
        if !whole {
            // The applied value stays: the log end moves only where it
            // follows it and had a value of its own.
            if met && self.apart(p, r) {
                let a = self.applied_of(p, r);
                self.end_to(p, r, a, a);
            }
            return;
        }
        let ends = H::at_end(p);
        if met {
            // The log end meets the record: it holds the record's value,
            // which is applied now, and its own entry goes.
            let own = self.moved.remove(r);
            let v = match (v, own) {
                (Some(v), _) | (None, Some(v)) => v,
                // Unread, and the log end is the applied value: the record
                // gives it again, so nothing moves.
                (None, None) if ends || H::none_applied(p) => return,
                // Unread, and the bits say the log end has none.
                (None, None) => H::V::default(),
            };
            let a = self.apply(p, r, v);
            let was = if ends { own.unwrap_or(a) } else { H::V::default() };
            self.mark(p, !none(v), !none(v));
            if was != v && self.hook.moved(was, v, u64::from(r), self.bare) {
                self.again();
            }
            return;
        }
        // The log end is past the record and stays: its value is its own
        // where it is not the new applied one and the bits cannot say it.
        let Some(v) = v else { panic!("row-store.2: a record's end unread on a row whose log end is past it") };
        let own = self.moved.get(r);
        let a = self.apply(p, r, v);
        let e = if ends { own.unwrap_or(a) } else { H::V::default() };
        self.mark(p, !none(v), !none(e));
        if e != v && H::at_end(p) {
            self.moved.insert(r, e);
        } else if own.is_some() {
            self.moved.remove(r);
        }
    }

    /// The place `p`, row number `r`, applies `v`: gives what it had
    /// applied.
    fn apply(&mut self, p: &Place, r: u32, v: H::V) -> H::V {
        self.found.set(Default::default());
        if !none(v) {
            // A row with one applied: one find, and its value set in place.
            if !H::none_applied(p) {
                if let Some(a) = self.table.get_mut(&r) {
                    return core::mem::replace(a, v);
                }
            }
            self.table.insert(r, v).unwrap_or_default()
        } else if H::none_applied(p) {
            v
        } else {
            self.table.remove(&r).unwrap_or_default()
        }
    }

    /// The new place `p`, row number `r`, made by a whole-row set that
    /// gives it `v`, not none: its value applied and at the log end.
    #[cold]
    pub(crate) fn made(&mut self, p: &mut Place, r: u32, v: H::V) {
        self.table.insert(r, v);
        self.mark(p, true, true);
        if self.hook.moved(H::V::default(), v, u64::from(r), self.bare) {
            self.again();
        }
    }

    /// A key leaves the overlay's id `id` for the new place `p`, row
    /// number `r`, made by a whole-row set that gives it `v`, none for
    /// none: the place's log-end value is the overlay key's, which leaves
    /// the overlay, in the second table where it is not `v` and the bits
    /// cannot say it.
    #[cold]
    pub(crate) fn moved_in(&mut self, p: &mut Place, r: u32, v: H::V, id: u32) {
        let e = self.overlay.remove(&id).unwrap_or_default();
        // No hook asks to be made again for a value gone.
        self.hook.moved(e, H::V::default(), IN_OVERLAY | u64::from(id), self.bare);
        if !none(v) {
            self.table.insert(r, v);
        }
        self.mark(p, !none(v), !none(e));
        if e != v && H::at_end(p) {
            self.moved.insert(r, e);
        }
        if self.hook.moved(H::V::default(), e, u64::from(r), self.bare) {
            self.again();
        }
    }

    /// The hook made again from every log-end value: each place's applied
    /// one by row number, then the second table's and each overlay key's,
    /// each over its row's applied one where it has one. Of the applied
    /// ones, [`Side::bare`]'s count are none at the log end, as the places'
    /// bits say, which the hook is not given.
    pub(crate) fn again(&mut self) {
        let Side { table, moved, overlay, hook, bare, .. } = self;
        let applied = table.iter().map(|(&r, &v)| (u64::from(r), v));
        let keys = overlay.iter().map(|(&id, &e)| (IN_OVERLAY | u64::from(id), e));
        hook.again(applied, moved.iter().map(|(r, v)| (u64::from(r), v)).chain(keys), *bare);
    }

    /// For the tests: the places with a value in either layer, and the
    /// entries of the second table and of the overlay's.
    pub(crate) fn entries(&self) -> (u64, u64, u64) {
        let n = |x| u64::try_from(x).unwrap_or(u64::MAX);
        let only_moved = self.moved.iter().filter(|(r, e)| !none(*e) && !self.table.contains_key(r)).count();
        (n(self.table.len() + only_moved), u64::from(self.moved.len), n(self.overlay.len()))
    }
}

/// The second table: by the row's place, open addressing on its row
/// number. Its entries come at each end the judge moves and go at each
/// apply that catches up, so a find, a put and a take are each a few
/// probes, where a tree's walk its depth and its nodes' room
/// (spec/SURFACE.md 5.13, "What a ttl costs"). A probe starts from the
/// row number under a key that no client holds, since places are given in
/// order and a writer could pick rows whose starts crowd one run (DESIGN
/// 2.2, "The key index's hash, keyed"). Its order is the hash's, the same
/// on every run under one key: only the hook's rebuild walks it, and what
/// it makes does not hang on the order.
#[derive(Debug)]
struct ByPlace<V> {
    /// The slots: a row number plus 1, the slot's key, and its value; 0
    /// for an empty slot.
    slots: Vec<(u64, V)>,
    /// The entries held.
    len: u32,
    /// The slots' count less 1; 0 while there are none.
    mask: u64,
    /// 64 less the bits of the slots' count, so a hash's top bits name the
    /// slot.
    shift: u32,
    /// The odd multiplier a probe's start is made with, from the key.
    mult: u64,
}

/// The multiplier of a table made with no key, for the tests: 2^64 over
/// the golden ratio.
const GOLDEN: u64 = 0x9E37_79B9_7F4A_7C15;

impl<V> Default for ByPlace<V> {
    fn default() -> ByPlace<V> {
        ByPlace::new(GOLDEN)
    }
}

/// The fewest slots a second table holds once it holds an entry.
const SLOTS_LEAST: u32 = 16;

/// The slots a second table keeps as it empties: it gives half its room
/// back once it holds an eighth of it only past these. The judge fills it
/// and the apply empties it at each step, so a table that gave its room
/// back when it emptied was made again at every step; 1,024 slots hold a
/// step of 512 moved ends with no growth, in 24 KiB (spec/SURFACE.md 5.13,
/// "What a ttl costs").
const SLOTS_KEPT: u32 = 1024;

impl<V> ByPlace<V> {
    /// An empty table under `key`.
    const fn new(key: u64) -> ByPlace<V> {
        ByPlace { slots: Vec::new(), len: 0, mask: 0, shift: 64, mult: key | 1 }
    }
}

impl<V: Copy + Default> ByPlace<V> {
    /// The slot the probe of the slot key `k`, a row number plus 1, starts
    /// at: the top bits of `k` times the key's odd multiplier:
    /// multiply-shift, a universal hash, so for any two rows at most 2 keys
    /// in m give them one start, m the slots' count. Rows given in order
    /// stay spread, as under the golden ratio's. SipHash, as the other
    /// tables start from, would cost a write with a ttl, which finds its
    /// row here up to three times, past its line. Called only while there
    /// are slots, so the shift is below 64.
    #[inline]
    fn home_of(&self, k: u64) -> u64 {
        k.wrapping_mul(self.mult).wrapping_shr(self.shift) & self.mask
    }

    /// The slot the probe of the row number `r` starts at.
    #[cfg(test)]
    fn home(&self, r: u32) -> u64 {
        self.home_of(u64::from(r) + 1)
    }

    /// The slot that holds `r`, or the empty one its probe ends at. Called
    /// only while there are slots.
    #[inline]
    fn find(&self, r: u32) -> (u64, bool) {
        let key = u64::from(r) + 1;
        let mut i = self.home_of(key);
        loop {
            match self.slots[ix64(i)].0 {
                k if k == key => return (i, true),
                0 => return (i, false),
                _ => i = i.wrapping_add(1) & self.mask,
            }
        }
    }

    /// The value of `r`, if it has an entry.
    #[inline]
    fn get(&self, r: u32) -> Option<V> {
        if self.len == 0 {
            return None;
        }
        match self.find(r) {
            (i, true) => Some(self.slots[ix64(i)].1),
            _ => None,
        }
    }

    /// Sets `r`'s value: gives what it was. The table grows once it would
    /// pass half full: `(len + 1) * 2 > mask + 1`.
    #[inline]
    fn insert(&mut self, r: u32, v: V) -> Option<V> {
        if u64::from(self.len) * 2 >= self.mask {
            self.grow();
        }
        let (i, there) = self.find(r);
        let slot = &mut self.slots[ix64(i)];
        if there {
            return Some(core::mem::replace(&mut slot.1, v));
        }
        *slot = (u64::from(r) + 1, v);
        self.len += 1;
        None
    }

    /// The table made again at twice the slots its entries and one more
    /// need, [`SLOTS_LEAST`] at least.
    #[cold]
    fn grow(&mut self) {
        self.resize((self.len + 1).next_power_of_two().max(SLOTS_LEAST / 2) * 2);
    }

    /// Takes `r`'s entry: gives its value. The entries after it in its
    /// probe run move back, so no slot is left marked, and a table past
    /// [`SLOTS_KEPT`] slots that holds an eighth of its room is made again
    /// at half of it.
    #[inline(always)]
    #[allow(clippy::inline_always)]
    fn remove(&mut self, r: u32) -> Option<V> {
        if self.len == 0 {
            return None;
        }
        let (mut hole, true) = self.find(r) else { return None };
        let v = self.slots[ix64(hole)].1;
        let mask = self.mask;
        let mut j = hole;
        loop {
            j = j.wrapping_add(1) & mask;
            let k = self.slots[ix64(j)].0;
            if k == 0 {
                break;
            }
            // The entry at `j` moves to the hole unless its home lies
            // after the hole, up to `j`, in the run's order.
            let home = self.home_of(k);
            if (j.wrapping_sub(home) & mask) >= (j.wrapping_sub(hole) & mask) {
                self.slots[ix64(hole)] = self.slots[ix64(j)];
                hole = j;
            }
        }
        self.slots[ix64(hole)] = (0, V::default());
        self.len -= 1;
        // Past the slots kept and an eighth full: `slots > SLOTS_KEPT` and
        // `len * 8 < mask + 1`.
        if mask >= u64::from(SLOTS_KEPT) && u64::from(self.len) * 8 <= mask {
            self.shrink();
        }
        Some(v)
    }

    /// The table made again at half its slots.
    #[cold]
    fn shrink(&mut self) {
        self.resize(u32::try_from(self.mask.div_ceil(2)).unwrap_or(u32::MAX));
    }

    /// The table made again with `n` slots, a power of two.
    fn resize(&mut self, n: u32) {
        let old = core::mem::replace(&mut self.slots, alloc::vec![(0, V::default()); ix(n)]);
        self.shift = 64 - n.trailing_zeros();
        self.mask = u64::from(n) - 1;
        for (k, v) in old {
            if k != 0 {
                let (i, _) = self.find(u32::try_from(k - 1).unwrap_or(u32::MAX));
                self.slots[ix64(i)] = (k, v);
            }
        }
    }

    /// Each entry, as `(row number, value)`, in the slots' order.
    fn iter(&self) -> impl Iterator<Item = (u32, V)> + '_ {
        self.slots.iter().filter(|&&(k, _)| k != 0).map(|&(k, v)| (u32::try_from(k - 1).unwrap_or(u32::MAX), v))
    }
}

#[cfg(test)]
mod tests {
    use alloc::collections::BTreeMap;

    use wire::num::ix;

    use super::{ByPlace, GOLDEN, SLOTS_KEPT};

    /// The second table against a tree, on drawn puts and takes of few row
    /// numbers, so probe runs meet, wrap past the last slot and move back
    /// at a take; and on runs that grow it and empty it again. Under two
    /// keys, so the probes start in other places.
    #[test]
    fn the_second_table_holds_what_a_tree_holds() {
        holds_what_a_tree_holds(GOLDEN);
        holds_what_a_tree_holds(0x5e3c_a1f0_0d15_ea5e);
    }

    /// Rows picked so that their probes start in one slot under the golden
    /// ratio's multiplier, which any writer knows, start apart under a key
    /// (DESIGN 2.2, "The key index's hash, keyed"): 512 entries in 1,024
    /// slots make one run under the first, and only short runs under the
    /// key.
    #[test]
    fn rows_picked_under_one_key_spread_under_another() {
        let longest = |t: &ByPlace<u64>| t.slots.split(|&(k, _)| k == 0).map(<[_]>::len).max().unwrap_or(0);
        let mut probe = ByPlace::<u64>::default();
        probe.resize(1024);
        let picked: alloc::vec::Vec<u32> = (0..).filter(|&r| probe.home(r) == 0).take(512).collect();
        let (mut under, mut other) = (ByPlace::default(), ByPlace::new(0x5e3c_a1f0_0d15_ea5e));
        for &r in &picked {
            under.insert(r, 1);
            other.insert(r, 1);
        }
        assert_eq!((under.slots.len(), longest(&under)), (1024, 512), "one run under the key they were picked for");
        assert!(longest(&other) < 64, "a run of {} under another key", longest(&other));
    }

    /// A table that a judge's step fills and its apply empties again keeps
    /// its room: the second step and every one after it grows it never and
    /// gives none back, and a table grown past [`SLOTS_KEPT`] keeps that
    /// many once it empties.
    #[test]
    fn an_emptied_table_keeps_its_room() {
        let mut t = ByPlace::<u64>::default();
        let mut room = None;
        for step in 0..8u32 {
            for r in 0..64 {
                t.insert(step * 64 + r, 1);
            }
            let full = (t.slots.as_ptr(), t.slots.len());
            for r in 0..64 {
                t.remove(step * 64 + r);
            }
            assert_eq!(t.len, 0);
            assert_eq!((t.slots.as_ptr(), t.slots.len()), full, "step {step}'s takes made the table again");
            assert_eq!(*room.get_or_insert(full), full, "step {step}'s puts made the table again");
        }
        for r in 0..100_000 {
            t.insert(r, 1);
        }
        for r in 0..100_000 {
            t.remove(r);
        }
        assert_eq!(t.slots.len(), ix(SLOTS_KEPT), "an emptied table keeps its room, at most SLOTS_KEPT slots");
    }

    fn holds_what_a_tree_holds(key: u64) {
        let mut t = ByPlace::<u64>::new(key);
        let mut m = BTreeMap::new();
        let mut x = 0x2545_F491_4F6C_DD1Du64;
        for step in 0..200_000u64 {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            // Few rows at first, then many, then few again.
            let span = if (step / 20_000) % 2 == 0 { 40 } else { 5_000 };
            let r = u32::try_from(x % span).unwrap();
            if x & (1 << 40) == 0 {
                assert_eq!(t.insert(r, step), m.insert(r, step), "a put of {r}");
            } else {
                assert_eq!(t.remove(r), m.remove(&r), "a take of {r}");
            }
            if step % 997 == 0 {
                for r in 0..span {
                    let r = u32::try_from(r).unwrap();
                    assert_eq!(t.get(r), m.get(&r).copied(), "a find of {r}");
                }
                let mut all: alloc::vec::Vec<(u32, u64)> = t.iter().collect();
                all.sort_unstable();
                assert_eq!(all, m.iter().map(|(&r, &v)| (r, v)).collect::<alloc::vec::Vec<_>>());
            }
            assert_eq!(u64::from(t.len), u64::try_from(m.len()).unwrap());
            assert!(t.len == 0 || t.len * 2 <= u32::try_from(t.slots.len()).unwrap(), "at most half full");
        }
        for r in m.keys().copied().collect::<alloc::vec::Vec<_>>() {
            t.remove(r);
        }
        assert_eq!(t.len, 0);
        assert!(t.slots.len() <= ix(SLOTS_KEPT), "an emptied table keeps at most SLOTS_KEPT slots");
    }
}
