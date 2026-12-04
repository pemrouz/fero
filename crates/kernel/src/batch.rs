//! The open batch and the record writer (DESIGN 2.2; SHAPES 5.2, 5.3).
//!
//! The judge writes each record it takes into the open batch once, with
//! `wire`'s writers, its change copied from the ask's bytes once (CP2).
//! With the `tally` feature, the open batch counts its records, their bytes
//! and the bytes of changes it copied, at the calls that write them, and
//! the kernel's tests read that no other file the take runs through copies
//! bytes (`tests/rules.rs`).
//! The batch opens with its first record: room for the head first, which
//! the seal fills. The seal, with its checksum and writer time, is step
//! B6's (`batch-checksum.1`, `writer-time.3`), so until then the open
//! batch only grows; [`crate::Group::open`] shows its records.
//!
//! A record takes its slot's next sequence from the log end
//! (`slot-sequence.1`) and carries the writer's stream, number and floor
//! (`stream-numbers.5`).
use alloc::vec::Vec;
use rule::rule;
use wire::batch::begin;
use wire::change::{Change, Steps};
use wire::num::len64;
use wire::record::{put_change_record, put_outcome_record, Numbers, Outcome};

use crate::seq::Seq;

/// What one record holds.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Put<'a> {
    /// A data change, copied whole from the ask.
    Change(&'a Change<'a>),
    /// An outcome with no change, on the row of these steps.
    Outcome(&'a Steps<'a>, Outcome),
}

/// The open batch: its bytes, the head's room first, and how many records
/// it holds.
#[derive(Debug, Default)]
pub(crate) struct Open {
    pub(crate) bytes: Vec<u8>,
    pub(crate) count: u32,
    /// What it wrote, when the tally is built (CP2).
    #[cfg(feature = "tally")]
    pub(crate) wrote: Wrote,
}

/// What the open batch wrote, counted as it writes (CP2).
#[cfg(feature = "tally")]
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Wrote {
    /// Records.
    pub(crate) records: u64,
    /// Their bytes.
    pub(crate) bytes: u64,
    /// Bytes of changes copied from asks.
    pub(crate) changes: u64,
}

impl Open {
    /// Writes one record of `slot` into the open batch, with the writer's
    /// numbers `n`. Gives the sequence it took.
    pub(crate) fn put(&mut self, seq: &mut Seq, slot: u16, n: &Numbers, body: Put<'_>) -> u64 {
        if self.count == 0 {
            begin(&mut self.bytes);
        }
        // The slot's next sequence, from the log end. Off, from the
        // applied one (the leader-path page's plant M1s).
        let last = rule!("slot-sequence.1", seq.end(slot), off = seq.applied_all()[wire::num::ix(u32::from(slot))]);
        let s = last + 1;
        seq.set_end(slot, s);
        // The record carries the writer's number, so the mark moves with
        // it on every copy. Off, the number is written as 0.
        let number = rule!("stream-numbers.5", n.number, off = 0);
        let n = Numbers { stream: n.stream, number, floor: n.floor };
        let from = len64(&self.bytes);
        // The one copy of a change: `wire`'s writer appends its bytes whole.
        let change = match body {
            Put::Change(c) => {
                put_change_record(&mut self.bytes, s, &n, c);
                len64(c.bytes())
            }
            Put::Outcome(row, o) => {
                put_outcome_record(&mut self.bytes, s, &n, row, o);
                0
            }
        };
        self.count += 1;
        self.count_wrote(len64(&self.bytes) - from, change);
        s
    }

    /// Counts a record of `bytes` bytes written, `change` of them copied
    /// from an ask's change, when the tally is built.
    #[cfg(feature = "tally")]
    fn count_wrote(&mut self, bytes: u64, change: u64) {
        self.wrote.records += 1;
        self.wrote.bytes += bytes;
        self.wrote.changes += change;
    }

    #[cfg(not(feature = "tally"))]
    #[inline]
    fn count_wrote(&mut self, _: u64, _: u64) {}
}
