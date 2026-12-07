//! A partition's records of one batch, and the run a subscriber gets of a
//! batch (client DESIGN 2.10, F2's picks).
//!
//! A partition's link (selector 2) gets, of each batch, the records of its
//! partition: each change (kind 0) or outcome (kind 1) whose row key's
//! first step is the partition's, its tag and its bytes both, so the text
//! `"5"` and the number 5, which share a slot, are two partitions. They
//! are copied once from the batch, in order and each whole, into a
//! [`Part`] the batch keeps and every subscriber of the partition shares
//! (`subscribe.32`). A bare mark names an output slot and no partition,
//! and a kind a reader may skip names none, so neither is in a part; each
//! still counts in its slot's last sequence, which the part's slot touched
//! names, so the subscriber's cursor moves past them.
//!
//! A [`Run`] is what one subscriber gets of one batch: the batch's records
//! as the ring holds them, for a whole resource's subscription, or its
//! partition's part.

use alloc::rc::Rc;
use alloc::vec::Vec;
use core::cell::Cell;

use wire::crc::crc32;
use wire::num::{len64, Reader};
use wire::record::{Body, Record};

use crate::ring::Entry;
use crate::Sub;

/// One partition's records of one batch.
#[derive(Debug)]
pub(crate) struct Part {
    /// The records, each whole, its length first, in the batch's order.
    pub(crate) records: Vec<u8>,
    /// How many.
    pub(crate) count: u32,
    /// The partition's slot, at the batch's last sequence in that slot.
    pub(crate) touched: [(u16, u64); 1],
    /// The records' CRC, worked out the first time a run shares them.
    pub(crate) crc: Cell<Option<u32>>,
}

impl Part {
    /// The part of `count` records, of the partition whose slot is `slot`
    /// in a batch that touched `touched`; none when it holds no record.
    pub(crate) fn new(records: Vec<u8>, count: u32, slot: u16, touched: &[(u16, u64)]) -> Option<Rc<Part>> {
        if count == 0 {
            return None;
        }
        // The batch holds a record of the partition, so it touched its slot.
        let seq = touched.iter().find(|&&(s, _)| s == slot).map_or(0, |&(_, q)| q);
        Some(Rc::new(Part { records, count, touched: [(slot, seq)], crc: Cell::new(None) }))
    }
}

/// The first step of a key's list, as its bytes: its tag, then its
/// payload as the list holds it.
pub(crate) fn first_step(list: &[u8]) -> Option<&[u8]> {
    let mut r = Reader::new(list);
    r.varint().ok()?;
    let start = r;
    r.step().ok()?;
    Some(r.since(start))
}

/// The partition a record is of, as its row key's first step: a change's
/// or an outcome's; none for a bare mark or a kind a reader may skip.
pub(crate) fn partition_of<'a>(rec: &Record<'a>) -> Option<&'a [u8]> {
    match rec.body {
        Body::Change { change, .. } => first_step(change.rows().bytes()),
        Body::Outcome { row, .. } => first_step(row.bytes()),
        Body::Mark { .. } | Body::Skipped { .. } => None,
    }
}

/// What one subscriber gets of one batch: its records whole, or one
/// partition's part.
#[derive(Clone, Debug)]
pub(crate) struct Run {
    pub(crate) entry: Rc<Entry>,
    pub(crate) part: Option<Rc<Part>>,
}

impl Run {
    /// The run `s` gets of `e`, or none: a batch that touched no slot is no
    /// run of a `DELTA`, and a batch with no record of a partition's is no
    /// run on its link.
    pub(crate) fn of(s: &Sub, e: &Rc<Entry>) -> Option<Run> {
        if s.selector == wire::flow::PARTITION {
            let part = e.part(&s.key, s.key_slot)?;
            return Some(Run { entry: Rc::clone(e), part: Some(part) });
        }
        if e.touched.is_empty() {
            return None;
        }
        Some(Run { entry: Rc::clone(e), part: None })
    }

    /// Its records' bytes.
    pub(crate) fn records(&self) -> &[u8] {
        self.part.as_ref().map_or_else(|| self.entry.records(), |p| &p.records)
    }

    /// How many bytes its records take.
    pub(crate) fn records_len(&self) -> u64 {
        self.part.as_ref().map_or(self.entry.records_len, |p| len64(&p.records))
    }

    /// How many records it holds.
    pub(crate) fn count(&self) -> u32 {
        self.part.as_ref().map_or(self.entry.count, |p| p.count)
    }

    /// Its batch's writer time.
    pub(crate) fn time(&self) -> u64 {
        self.entry.time
    }

    /// The slots it touched, rising, each at the batch's last sequence in
    /// it: the batch's, or a part's one slot.
    pub(crate) fn touched(&self) -> &[(u16, u64)] {
        self.part.as_ref().map_or(&self.entry.touched, |p| &p.touched)
    }

    /// Its records' CRC, working it out if no run of them has yet; whether
    /// this call worked it out.
    pub(crate) fn crc_made(&self) -> (u32, bool) {
        let Some(p) = &self.part else { return self.entry.crc_made() };
        match p.crc.get() {
            Some(c) => (c, false),
            None => {
                let c = crc32(&p.records);
                p.crc.set(Some(c));
                (c, true)
            }
        }
    }
}
