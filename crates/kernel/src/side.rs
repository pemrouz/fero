//! A side table by place, in two layers (DESIGN 2.5, "Rows with an end"
//! and "Rows tied to a session"): what a row may hold beside its place
//! that most rows have none of, its end (`expiry.rs`) and its tie
//! (`ties.rs`).
//!
//! **Two layers.** Each copy keeps a row's value with the row: applied,
//! and at the log end. Bits of the place's word 4 say whether the row
//! holds one ([`Hook::has`]), and the values sit in a table by the row's
//! place, an entry only while the bits are set, so a row with none costs
//! no byte. A key judged with no place yet keeps its log-end value in a
//! second table by its overlay id, and the place it leaves for takes it.
//!
//! **The moves.** The apply sets the applied value from a whole-row
//! record and keeps it on a field record; where the log end is not past
//! the record, the log-end value follows the applied one. The judge moves
//! the log-end value alone, and a loss and a drop set it back to the
//! applied one (`lead.rs`). Each change of a log-end value is told to the
//! table's [`Hook`], beside it: the ends' heap by time, the ties' index by
//! session.
//!
//! **Two tables, not one.** The ends and the ties are each a table of
//! this kind, so a row with both pays one find in each where the apply
//! changes it. One table of both would pay one find, but its entry is
//! twice as large: a follower's rows with an end alone held 69 bytes a row
//! in it, past the 64 of spec/SURFACE.md 5.13, "What a ttl costs".

use alloc::collections::btree_map::Entry;
use alloc::collections::BTreeMap;

use crate::chunks::Chunks;
use crate::place::Place;

/// A row's name to a hook: a place's row number, or a key in the
/// overlay's id past this bit.
pub(crate) const IN_OVERLAY: u64 = 1 << 32;

/// What a side table's values mean, and what keeps them in order beside
/// it.
pub(crate) trait Hook {
    /// Whether the place `p`'s bits say it holds an entry.
    fn has(p: &Place) -> bool;
    /// Whether the place `p`'s bits say it may hold a value at the log end.
    fn at_end(p: &Place) -> bool;
    /// Sets the place `p`'s bits for `a` applied and `e` at the log end,
    /// each 0 for none.
    fn mark(p: &mut Place, a: u64, e: u64);
    /// The log-end value of `who` (a place's row number, or an overlay id
    /// past [`IN_OVERLAY`]) moved from `was` to `now`, each 0 for none.
    /// Gives whether the hook asks to be made again from every log-end
    /// value ([`Hook::again`]).
    fn moved(&mut self, was: u64, now: u64, who: u64) -> bool;
    /// The hook made again from every log-end value, as `(who, value)`:
    /// the places' first by row number, then the overlay keys' by id.
    fn again(&mut self, values: &mut dyn Iterator<Item = (u64, u64)>);
}

/// A side table in two layers, and its hook.
#[derive(Debug, Default)]
pub(crate) struct Side<H> {
    /// By the row's place: its value applied and at the log end, 0 for
    /// none, an entry only while the place's bits say so.
    table: BTreeMap<u32, (u64, u64)>,
    /// By a key's overlay id: its value at the log end, an entry only while
    /// it has one. Cleared with the overlay ([`Side::clear_overlay`]).
    overlay: BTreeMap<u32, u64>,
    /// What keeps the log-end values in order.
    pub(crate) hook: H,
}

impl<H: Hook> Side<H> {
    /// The place `r`'s values, applied and at the log end, 0 for none.
    pub(crate) fn of(&self, c: &Chunks, r: u32) -> (u64, u64) {
        if H::has(c.place(r)) {
            self.table.get(&r).copied().unwrap_or_default()
        } else {
            (0, 0)
        }
    }

    /// The place `r`'s value at the log end, 0 for none: one read of its
    /// word 4 when it has none.
    pub(crate) fn at_end(&self, c: &Chunks, r: u32) -> u64 {
        if H::at_end(c.place(r)) {
            self.table.get(&r).map_or(0, |v| v.1)
        } else {
            0
        }
    }

    /// Whether a key in the overlay has a value at the log end.
    #[inline]
    pub(crate) fn in_overlay(&self) -> bool {
        !self.overlay.is_empty()
    }

    /// The overlay key `id`'s value at the log end, 0 for none: one test
    /// while no key in the overlay has one.
    #[inline]
    pub(crate) fn ending(&self, id: u32) -> u64 {
        if self.overlay.is_empty() {
            0
        } else {
            self.overlay_value(id)
        }
    }

    #[cold]
    fn overlay_value(&self, id: u32) -> u64 {
        self.overlay.get(&id).copied().unwrap_or(0)
    }

    /// The place `p`, row number `r`, takes the values `f` makes of the
    /// ones it holds: its bits, its entry, and the hook told of its
    /// log-end value. One find of the entry, none for a place that holds
    /// none and gets none. Gives the values it held.
    fn update(&mut self, p: &mut Place, r: u32, f: impl FnOnce((u64, u64)) -> (u64, u64)) -> (u64, u64) {
        let (old, new) = if H::has(p) {
            match self.table.entry(r) {
                Entry::Occupied(mut o) => {
                    let old = *o.get();
                    let new = f(old);
                    if new == (0, 0) {
                        o.remove();
                    } else {
                        o.insert(new);
                    }
                    (old, new)
                }
                Entry::Vacant(v) => {
                    let new = f((0, 0));
                    if new != (0, 0) {
                        v.insert(new);
                    }
                    ((0, 0), new)
                }
            }
        } else {
            let new = f((0, 0));
            if new == (0, 0) {
                // Nothing held and nothing given: the bits stand, and the
                // hook has no move to hear.
                return (0, 0);
            }
            self.table.insert(r, new);
            ((0, 0), new)
        };
        H::mark(p, new.0, new.1);
        if self.hook.moved(old.1, new.1, u64::from(r)) {
            self.again();
        }
        old
    }

    /// Sets the place `r`'s value at the log end to `e`, 0 for none, and
    /// keeps its applied one: gives what it was at the log end.
    pub(crate) fn put_end(&mut self, c: &mut Chunks, r: u32, e: u64) -> u64 {
        self.update(c.place_mut(r), r, |(a, _)| (a, e)).1
    }

    /// Sets the overlay key `id`'s value at the log end, 0 for none: gives
    /// what it was.
    pub(crate) fn put_overlay(&mut self, id: u32, e: u64) -> u64 {
        let was = if e == 0 { self.overlay.remove(&id) } else { self.overlay.insert(id, e) }.unwrap_or(0);
        if self.hook.moved(was, e, IN_OVERLAY | u64::from(id)) {
            self.again();
        }
        was
    }

    /// The overlay is dropped (`lead.rs`): its keys' values go with it.
    pub(crate) fn clear_overlay(&mut self) {
        for (id, e) in core::mem::take(&mut self.overlay) {
            // No hook asks to be made again for a value gone.
            self.hook.moved(e, 0, IN_OVERLAY | u64::from(id));
        }
    }

    /// The place `r`'s log-end value goes back to its applied one (a
    /// loss's and a drop's reset, `lead.rs`).
    pub(crate) fn reset(&mut self, c: &mut Chunks, r: u32) {
        let p = c.place_mut(r);
        if H::has(p) {
            self.update(p, r, |(a, _)| (a, a));
        }
    }

    /// The apply's half (`apply.rs`), on the place `p`, row number `r`, a
    /// record changed: `whole` a whole-row record, `v` the value it gives
    /// the row, 0 for none (a whole remove gives none), and `met` whether
    /// the log end is not past the record. The applied value follows a
    /// whole-row record and stays on a field record; the log-end value
    /// follows the applied one where `met`, else stays.
    ///
    /// The apply hands it the place it holds, so that it finds the place
    /// once: this and the two below are its only calls on a side table,
    /// each cold.
    #[cold]
    pub(crate) fn applied(&mut self, p: &mut Place, r: u32, whole: bool, v: u64, met: bool) {
        self.update(p, r, |(a, e)| {
            let a = if whole { v } else { a };
            (a, if met { a } else { e })
        });
    }

    /// The new place `p`, row number `r`, made by a whole-row set that
    /// gives it `v`, not 0: its value applied and at the log end.
    #[cold]
    pub(crate) fn made(&mut self, p: &mut Place, r: u32, v: u64) {
        self.update(p, r, |_| (v, v));
    }

    /// A key leaves the overlay's id `id` for the new place `p`, row
    /// number `r`, made by a whole-row set that gives it `v`, 0 for none:
    /// the place's log-end value is the overlay key's, which leaves the
    /// overlay.
    #[cold]
    pub(crate) fn moved_in(&mut self, p: &mut Place, r: u32, v: u64, id: u32) {
        let e = self.overlay.remove(&id).unwrap_or(0);
        // No hook asks to be made again for a value gone.
        self.hook.moved(e, 0, IN_OVERLAY | u64::from(id));
        self.update(p, r, |_| (v, e));
    }

    /// The hook made again from every log-end value.
    pub(crate) fn again(&mut self) {
        let Side { table, overlay, hook } = self;
        let places = table.iter().filter(|(_, v)| v.1 != 0).map(|(&r, v)| (u64::from(r), v.1));
        let keys = overlay.iter().map(|(&id, &e)| (IN_OVERLAY | u64::from(id), e));
        hook.again(&mut places.chain(keys));
    }

    /// The entries by place and by overlay id, for the tests.
    pub(crate) fn entries(&self) -> (u64, u64) {
        let n = |x| u64::try_from(x).unwrap_or(u64::MAX);
        (n(self.table.len()), n(self.overlay.len()))
    }
}
