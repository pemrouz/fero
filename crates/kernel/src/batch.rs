//! The open batch, the record writer and the seal (DESIGN 2.2, 2.4; SHAPES
//! 5.2, 5.3).
//!
//! The judge writes each record it takes into the open batch once, with
//! `wire`'s writers, its change copied from the ask's bytes once (CP2).
//! With the `tally` feature, the open batch counts its records, their bytes
//! and the bytes of changes it copied, at the calls that write them, and
//! the kernel's tests read that no other file the take runs through copies
//! bytes (`tests/rules.rs`).
//! The batch opens with its first record: room for the head first, which
//! the seal fills. Each record's writer gives where the record's field
//! path and value sit in the batch, which the tail row keeps, so the apply
//! from tail rows reads them with no parse (`row-store.2`).
//!
//! A record takes its slot's next sequence from the log end
//! (`slot-sequence.1`) and carries the writer's stream, number and floor
//! (`stream-numbers.5`).
//!
//! **The seal** (step B6) fills the head: the resource and group, the term
//! this copy leads in, the base offset at the log end, the writer time,
//! never back (`writer-time.3`), and the count. Then it appends the
//! checksum over it all, one pass (`batch-checksum.1`), and swaps the
//! sealed bytes into [`Effects::batch`]. The open batch takes the buffer
//! the caller left there, which keeps its room: the caller hands the
//! sealed batch on by swap, and its free list is the buffer it gives back.
use alloc::vec::Vec;
use rule::rule;
use wire::batch::{begin, fill_head, Head};
use wire::change::{Change, Steps};
use wire::crc::crc32;
use wire::num::{len32, len64, put_u32};
use wire::record::{put_change_record, put_mark_record, put_outcome_record, Numbers, Outcome};

use crate::effect::Effects;
use crate::group::Group;
use crate::seq::Seq;
use crate::tail::Bytes;

/// What one record holds.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Put<'a> {
    /// A data change, copied whole from the ask.
    Change(&'a Change<'a>),
    /// An outcome with no change, on the row of these steps.
    Outcome(&'a Steps<'a>, Outcome),
    /// A deriver's bare mark: no change and no key, its output slot alone
    /// (record kind 2; the deriver's design, 2.9).
    Mark(u16),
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

/// What writing one record gave: the sequence it took, and where its field
/// path and value sit in the batch (none for an outcome or a bare mark).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Written {
    pub(crate) seq: u64,
    pub(crate) path: Bytes,
    pub(crate) value: Bytes,
}

impl Open {
    /// Writes one record of `slot` into the open batch, with the writer's
    /// numbers `n`. Gives the sequence it took and where its field path and
    /// value sit.
    pub(crate) fn put(&mut self, seq: &mut Seq, slot: u16, n: &Numbers, body: Put<'_>) -> Written {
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
        let (change, path, value) = match body {
            Put::Change(c) => {
                put_change_record(&mut self.bytes, s, &n, c);
                // The change's bytes end the record: its row key, its field
                // path, then its value, so each sits at a length from the
                // end.
                let end = self.end();
                let start = end - len32_of(c.bytes());
                let at = start + len32_of(c.rows().bytes());
                let path = Bytes { at, len: len32_of(c.path().bytes()) };
                let value = c.value().map_or(Bytes::default(), |v| Bytes { at: end - len32_of(v), len: len32_of(v) });
                (len64(c.bytes()), path, value)
            }
            Put::Outcome(row, o) => {
                put_outcome_record(&mut self.bytes, s, &n, row, o);
                (0, Bytes::default(), Bytes::default())
            }
            Put::Mark(to) => {
                put_mark_record(&mut self.bytes, s, &n, to);
                (0, Bytes::default(), Bytes::default())
            }
        };
        self.count += 1;
        self.count_wrote(len64(&self.bytes) - from, change);
        Written { seq: s, path, value }
    }

    /// The open batch's length.
    fn end(&self) -> u32 {
        len32_of(&self.bytes)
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

/// A length in a batch, which is below 4 GiB (SHAPES 5.3 field 1).
fn len32_of(b: &[u8]) -> u32 {
    len32(b).expect("kernel: a batch is below 4 GiB")
}

impl Group {
    /// E5: seals the open batch, if it holds records, into `fx.batch`, with
    /// writer time from `clock`.
    ///
    /// # Panics
    /// On a copy that leads in no term, since the batch's head names one:
    /// [`crate::Input::Gained`] gives it. And while the batch sealed before
    /// waits for its place in the log.
    pub(crate) fn seal(&mut self, clock: u64, fx: &mut Effects) {
        let count = self.open.count;
        if count == 0 {
            return;
        }
        let Some(term) = self.term else {
            panic!("kernel: a seal on a copy that leads in no term; Input::Gained gives the term first")
        };
        // Each batch takes its place in the log before the next is sealed,
        // so `Appended` names the newest.
        assert!(
            !self.tail.unplaced(),
            "kernel: a seal while the batch sealed before it waits for its place in the log; Input::Appended \
             comes first"
        );
        // Writer time never goes back: the larger of the clock and the
        // last time at the log end. Off, the clock as given.
        let time = rule!("writer-time.3", clock.max(self.time.end), off = clock);
        touch!(self.tally, time, 8);
        self.time.end = time;
        let head = Head { resource: self.opts.resource, group: self.opts.group, term, base: self.next_end, time };
        if let Err(why) = fill_head(&mut self.open.bytes, &head, count) {
            panic!("kernel: the open batch of {count} records does not seal: {why:?}");
        }
        // One checksum a batch, made where the batch is made. Off, 0, which
        // every receiver's check refuses.
        let crc = rule!("batch-checksum.1", crc32(&self.open.bytes), off = 0);
        put_u32(&mut self.open.bytes, crc);
        core::mem::swap(&mut self.open.bytes, &mut fx.batch);
        self.open.count = 0;
        self.next_end += u64::from(count);
        self.tail.seal(term, count, time);
    }
}
