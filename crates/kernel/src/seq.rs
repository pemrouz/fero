//! Slot sequences (DESIGN 2.2; SHAPES 5.2 field 4): per slot, the last
//! sequence applied and the last at the log end.
//!
//! A record takes its slot's next sequence from the log end
//! (`slot-sequence.1`, at the record writer in `batch.rs`), and its version
//! is that sequence under epoch 0 (`row-version.1`). The apply raises the
//! applied one, and a gain's fold the one at the log end (step B7). Each
//! copy keeps one number a slot for each layer, so a group of 65,536 slots
//! holds 1 MiB here.
use alloc::vec;
use alloc::vec::Vec;
use wire::num::ix;

/// The slot sequences of one group, applied and at the log end.
#[derive(Debug)]
pub(crate) struct Seq {
    applied: Vec<u64>,
    end: Vec<u64>,
    /// How many slots' sequences were read or written, when the tally is
    /// built (PK7). A read takes the table shared, so the count is a cell.
    #[cfg(feature = "tally")]
    reached: core::cell::Cell<u64>,
}

impl Seq {
    /// A group's sequences before any record: 0 in every slot.
    pub(crate) fn new(slots: u32) -> Seq {
        Seq {
            applied: vec![0; ix(slots)],
            end: vec![0; ix(slots)],
            #[cfg(feature = "tally")]
            reached: core::cell::Cell::new(0),
        }
    }

    /// How many slots' sequences were read or written, counted inside each
    /// way to them, whoever asked (PK7): one slot for each sequence read,
    /// set, applied or set back, and every slot for each walk of a layer
    /// ([`Seq::reset_ends`], [`Seq::applied_all`], [`Seq::end_all`]). Those
    /// are the only ways to a sequence, so a walk of every slot shows here,
    /// wherever it is made.
    #[cfg(feature = "tally")]
    pub(crate) fn reached(&self) -> u64 {
        self.reached.get()
    }

    /// Counts `n` slots read or written, when the tally is built (PK7).
    #[cfg(feature = "tally")]
    fn reach(&self, n: u64) {
        self.reached.set(self.reached.get() + n);
    }

    #[cfg(not(feature = "tally"))]
    #[inline]
    fn reach(&self, _: u64) {}

    /// How many slots the group has, as a count of slots reached.
    fn every(&self) -> u64 {
        u64::from(wire::num::len32(&self.end).unwrap_or(u32::MAX))
    }

    /// The last sequence of `slot` at the log end.
    pub(crate) fn end(&self, slot: u16) -> u64 {
        self.reach(1);
        self.end[ix(u32::from(slot))]
    }

    /// A record of `slot` at the log end took `seq`.
    pub(crate) fn set_end(&mut self, slot: u16, seq: u64) {
        self.reach(1);
        self.end[ix(u32::from(slot))] = seq;
    }

    /// A record of `slot` with `seq` was applied.
    pub(crate) fn apply(&mut self, slot: u16, seq: u64) {
        self.reach(1);
        let a = &mut self.applied[ix(u32::from(slot))];
        *a = (*a).max(seq);
    }

    /// `slot`'s sequence at the log end set back to the applied one (a loss
    /// and a drop, step B7).
    pub(crate) fn reset_end(&mut self, slot: u16) {
        self.reach(1);
        let i = ix(u32::from(slot));
        self.end[i] = self.applied[i];
    }

    /// Every slot's sequence at the log end set back to the applied one: a
    /// gain's start, since a follower's apply moves only the applied one.
    pub(crate) fn reset_ends(&mut self) {
        self.reach(self.every());
        self.end.copy_from_slice(&self.applied);
    }

    /// Each slot's applied sequence, in slot order.
    pub(crate) fn applied_all(&self) -> &[u64] {
        self.reach(self.every());
        &self.applied
    }

    /// Each slot's sequence at the log end, in slot order.
    pub(crate) fn end_all(&self) -> &[u64] {
        self.reach(self.every());
        &self.end
    }
}
