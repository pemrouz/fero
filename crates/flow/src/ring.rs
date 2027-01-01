//! A group's ring (client DESIGN 2.10): its last committed batches, under a
//! byte cap, with each slot's floor.
//!
//! An entry is one applied batch: its bytes as the log holds them, its
//! writer time, its count of records, and the slots it touched, each with
//! the last sequence it gave that slot, rising by slot. It keeps the parts
//! of the partitions its group's members held when it was walked
//! ([`crate::part`]), only those that hold a record. The ring keeps entries
//! in offset order and numbers them from 0 as they come; a subscriber's
//! place in it is an entry's number ([`crate::RingAt`]).
//!
//! **The cap** counts what the ring keeps, not only its batches' bytes:
//! each entry's [`Entry::cost`], its parts' among it, with a fixed charge
//! for each entry, slot touched and part, as a 64-bit build lays them out
//! (`crate::ENTRY_COST`, `crate::TOUCHED_COST`, `crate::PART_COST`). The
//! same charges on every machine make the ring drop the same batches.
//!
//! **A slot's floor** is the highest sequence of the slot that the ring may
//! not hold: a cursor at or above it in every slot can be served from the
//! ring alone. It rises when the ring drops a batch that touched the slot,
//! and when flow learns that the fold took records of the slot that flow
//! never saw (a gap in the slot's sequences, or a `Loaded` past them), as
//! at a restart whose replay starts after the log's first entry.
//!
//! **A slot's last change dropped** rises with the floor, but passes over an
//! outcome and a bare mark: a log reader past it has missed nothing. A state
//! reader is held to the floor, since its place counts every record.

use alloc::collections::{BTreeMap, VecDeque};
use alloc::rc::Rc;
use alloc::vec::Vec;
use core::cell::{Cell, RefCell};

use wire::batch::{Batch, Checked, EMPTY, HEAD};
use wire::crc::crc32;
use wire::num::{ix, len64};

use crate::delta::slot_of;
use crate::effect::slice;
use crate::part::{partition_of, Part};
use crate::Group;
#[cfg(doc)]
use crate::{ENTRY_COST, TOUCHED_COST};

/// A slot a batch touched, in the 16 bytes [`TOUCHED_COST`] counts for it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Touched {
    pub(crate) slot: u16,
    /// The last sequence the batch gave it.
    pub(crate) seq: u64,
    /// How many records the batch holds of the slot past its last change
    /// there; [`Touched::NO_CHANGE`] when none is a change.
    bare: u32,
}

impl Touched {
    const NO_CHANGE: u32 = u32::MAX;

    /// The slot at the batch's first record of it.
    pub(crate) fn new(slot: u16, seq: u64, change: bool) -> Touched {
        Touched { slot, seq, bare: if change { 0 } else { Touched::NO_CHANGE } }
    }

    /// Takes the batch's next record of the slot.
    pub(crate) fn take(&mut self, seq: u64, change: bool) {
        self.seq = seq;
        self.bare = if change { 0 } else { self.bare.saturating_add(1) };
    }

    /// The slot's last change in the batch. A gap in its records raised the
    /// place of each one before it (`Group::unseen`), so the count serves.
    pub(crate) fn change(&self) -> Option<u64> {
        (self.bare != Touched::NO_CHANGE).then(|| self.seq.saturating_sub(self.bare.into()))
    }
}

/// The slots a batch touched, from each record's slot, sequence and
/// whether it is a change: one a slot, rising, taking the slot's records
/// in order (`positions.1`).
#[inline]
pub(crate) fn touched(of: &mut [(u16, u64, bool)]) -> Vec<Touched> {
    of.sort_unstable();
    let mut touched: Vec<Touched> = Vec::with_capacity(of.chunk_by(|x, y| x.0 == y.0).count());
    for &(slot, seq, change) in &*of {
        match touched.last_mut() {
            Some(t) if t.slot == slot => t.take(seq, change),
            _ => touched.push(Touched::new(slot, seq, change)),
        }
    }
    touched
}

/// One applied batch, held whole.
#[derive(Debug)]
pub(crate) struct Entry {
    /// Its number in its group's ring.
    pub(crate) n: u64,
    /// Its index in the group's log.
    pub(crate) index: u64,
    /// The batch's bytes, SHAPES 5.3, as the log holds them.
    pub(crate) batch: Vec<u8>,
    /// The mark of the strict read that took them, so a part's walk opens
    /// them and does not read them again.
    pub(crate) checked: Checked,
    /// SHAPES 5.3 field 8: how many records.
    pub(crate) count: u32,
    /// SHAPES 5.3 field 6: its writer time, milliseconds since 1970.
    pub(crate) time: u64,
    /// The slots it touched, rising (`positions.1`).
    pub(crate) touched: Vec<Touched>,
    /// The records' CRC, worked out the first time a run shares them.
    pub(crate) crc: Cell<Option<u32>>,
    /// The parts a walk of it built, of the partitions held then, each
    /// holding a record, rising by the partition's first step, with no
    /// room to spare.
    pub(crate) parts: RefCell<Vec<Rc<Part>>>,
    /// The group's count of holds begun when a walk of it last built
    /// parts: a partition whose hold began by then has its part built, or
    /// has no record here.
    pub(crate) walked: Cell<u64>,
    /// What the ring's cap counts for it: its batch's bytes,
    /// [`TOUCHED_COST`] a slot touched, [`ENTRY_COST`], and each part's
    /// cost; a part built while the ring holds it counts from then.
    pub(crate) cost: Cell<u64>,
}

impl Entry {
    /// The batch at log index `index`, read as `b`, that touched `touched`:
    /// numbered past the ring, with no part, costing its bytes, as a
    /// reader's run from the log is. The ring's own entry sets those.
    pub(crate) fn new(index: u64, batch: &[u8], b: &Batch<'_>, touched: Vec<Touched>) -> Entry {
        Entry {
            n: u64::MAX,
            index,
            batch: batch.to_vec(),
            checked: b.checked(),
            count: b.count(),
            time: b.head().time,
            touched,
            crc: Cell::new(None),
            parts: RefCell::new(Vec::new()),
            walked: Cell::new(0),
            cost: Cell::new(len64(batch)),
        }
    }

    /// How many bytes its records take: all but the batch's head and CRC.
    pub(crate) fn records_len(&self) -> u64 {
        len64(&self.batch).saturating_sub(EMPTY.into())
    }

    /// The records' bytes.
    pub(crate) fn records(&self) -> &[u8] {
        slice(&self.batch, HEAD.into(), self.records_len())
    }

    /// Whether it holds a record of `slot`.
    pub(crate) fn touches(&self, slot: u16) -> bool {
        self.touched.binary_search_by_key(&slot, |t| t.slot).is_ok()
    }

    /// The records' CRC, working it out if no run has yet; whether this
    /// call worked it out.
    pub(crate) fn crc_made(&self) -> (u32, bool) {
        match self.crc.get() {
            Some(c) => (c, false),
            None => {
                let c = crc32(self.records());
                self.crc.set(Some(c));
                (c, true)
            }
        }
    }

    /// The part of the partition whose first step is `key`, of a batch of
    /// group `g`, or none when the batch holds no record of it. The walk
    /// that read the batch built it if `g` held the partition then; else
    /// the first need of it walks the batch once more and builds the part
    /// of every partition `g` holds now, so subscribers that joined
    /// together share the walk, and no partition held since walks it again.
    pub(crate) fn part(&self, key: &[u8], g: &Group) -> Option<Rc<Part>> {
        if let Some(p) = self.find(key) {
            return Some(p);
        }
        if g.covers(key, self.walked.get()) {
            return None;
        }
        g.walks.set(g.walks.get() + 1);
        let mut all: BTreeMap<&[u8], (Vec<u8>, u32, u16)> = BTreeMap::new();
        // The batch was read strictly when it was applied, so it opens; were
        // it ever not to, no part holds a record.
        if let Ok(b) = wire::batch::open(&self.batch, self.checked) {
            for rec in b.records() {
                let Some(k) = partition_of(&rec).filter(|&k| k == key || g.held.contains_key(k)) else { continue };
                if let Some(slot) = slot_of(&rec, g.mask) {
                    let p = all.entry(k).or_insert_with(|| (Vec::new(), 0, slot));
                    p.0.extend_from_slice(rec.bytes);
                    p.1 += 1;
                }
            }
        }
        let mut added = 0u64;
        {
            let mut parts = self.parts.borrow_mut();
            // Only the parts kept before are in order, so a part is looked
            // for among them alone; `all` holds each partition once.
            let had = parts.len();
            for (k, (records, count, slot)) in all {
                if parts[..had].binary_search_by(|p| p.key.as_slice().cmp(k)).is_err() {
                    if let Some(p) = Part::new(k, records, count, slot, &self.touched, self.time) {
                        added += p.cost();
                        parts.push(p);
                    }
                }
            }
            parts.sort_unstable_by(|x, y| x.key.cmp(&y.key));
            parts.shrink_to_fit();
        }
        self.walked.set(g.holds);
        // The parts count from now, while the ring holds the batch; the ring
        // drops its oldest batches to fit at the next batch it takes.
        self.cost.set(self.cost.get() + added);
        if g.ring.get(self.n).is_some() {
            g.ring.charge(added);
        }
        self.find(key)
    }

    /// Its part of partition `key`, if a walk built one.
    pub(crate) fn find(&self, key: &[u8]) -> Option<Rc<Part>> {
        let parts = self.parts.borrow();
        parts.binary_search_by(|p| p.key.as_slice().cmp(key)).ok().and_then(|k| parts.get(k)).cloned()
    }

    /// Whether the batch holds a record past `cursor` in any slot it
    /// touched: `cursor` gives each slot's sequence, by slot.
    pub(crate) fn past(&self, cursor: &[u64]) -> bool {
        self.touched.iter().any(|t| cursor.get(ix(u32::from(t.slot))).is_none_or(|&c| t.seq > c))
    }
}

/// Whether an entry of the ring touched `slot`, when one is named.
fn of((slots, e): &(u64, Rc<Entry>), slot: Option<u16>) -> bool {
    slot.is_none_or(|s| slots & bit(s) != 0 && e.touches(s))
}

/// The bit of `slot` in an entry's 64. Two slots may share one.
fn bit(slot: u16) -> u64 {
    1 << (slot % 64)
}

/// A group's ring.
#[derive(Debug)]
pub(crate) struct Ring {
    /// The entries, oldest first, each with [`bit`] of every slot it
    /// touched: a walk for one slot passes the others without a look at them.
    entries: VecDeque<(u64, Rc<Entry>)>,
    /// The number the next entry takes.
    next: u64,
    /// What the cap counts of the entries held: each one's cost.
    bytes: Cell<u64>,
}

impl Ring {
    pub(crate) fn new() -> Ring {
        Ring { entries: VecDeque::new(), next: 0, bytes: Cell::new(0) }
    }

    /// Lets every entry go; the numbers go on.
    pub(crate) fn clear(&mut self) {
        self.entries.clear();
        self.bytes.set(0);
    }

    /// The number the next entry takes: one past the last entry's.
    pub(crate) fn end(&self) -> u64 {
        self.next
    }

    /// The number of the oldest entry held, or the end when none is.
    pub(crate) fn first(&self) -> u64 {
        self.entries.front().map_or(self.next, |e| e.1.n)
    }

    /// The log index of the oldest entry held, if any is.
    pub(crate) fn first_index(&self) -> Option<u64> {
        self.entries.front().map(|e| e.1.index)
    }

    /// The number of the first entry at or past log index `index`, or the
    /// end when none is.
    pub(crate) fn at_index(&self, index: u64) -> u64 {
        let k = self.entries.partition_point(|e| e.1.index < index);
        self.entries.get(k).map_or(self.next, |e| e.1.n)
    }

    /// The entry numbered `n`, while the ring holds it.
    pub(crate) fn get(&self, n: u64) -> Option<&Rc<Entry>> {
        let k = n.checked_sub(self.first())?;
        self.entries.get(wire::num::ix64(k)).map(|e| &e.1)
    }

    /// The entries from number `n` on, oldest first.
    pub(crate) fn from(&self, n: u64) -> impl Iterator<Item = &Rc<Entry>> {
        let skip = n.saturating_sub(self.first());
        self.entries.range(wire::num::ix64(skip).min(self.entries.len())..).map(|e| &e.1)
    }

    /// Of the entries from number `n` on, oldest first, those that touched
    /// `slot` when one is named.
    pub(crate) fn touching(&self, n: u64, slot: Option<u16>) -> impl Iterator<Item = &Rc<Entry>> {
        let skip = wire::num::ix64(n.saturating_sub(self.first())).min(self.entries.len());
        self.entries.range(skip..).filter(move |e| of(e, slot)).map(|e| &e.1)
    }

    /// The newest entry under number `n`, of those that touched `slot` when
    /// one is named: nothing of the others is read.
    pub(crate) fn below(&self, n: u64, slot: Option<u16>) -> Option<&Rc<Entry>> {
        let held = wire::num::ix64(n.saturating_sub(self.first())).min(self.entries.len());
        self.entries.range(..held).rev().find(|e| of(e, slot)).map(|e| &e.1)
    }

    /// The number of the first entry from number `n` on with a record past
    /// `cursor`, or the end when none has one.
    pub(crate) fn first_past(&self, n: u64, cursor: &[u64]) -> u64 {
        self.from(n).find(|e| e.past(cursor)).map_or(self.next, |e| e.n)
    }

    /// Takes the next applied batch, numbered [`Ring::end`], then drops the
    /// oldest entries while what the cap counts passes `cap`, never the
    /// newest.
    /// Each dropped entry raises the floor of each slot it touched to the
    /// last sequence it gave the slot, and the slot's place in `lost` to its
    /// last change there, and joins `dropped`, oldest first, so a
    /// subscription still owed it can keep it.
    pub(crate) fn push(
        &mut self,
        e: Entry,
        cap: u64,
        floor: &mut [u64],
        lost: &mut [u64],
        dropped: &mut Vec<Rc<Entry>>,
    ) -> Rc<Entry> {
        let e = Rc::new(e);
        self.charge(e.cost.get());
        self.next += 1;
        self.entries.push_back((e.touched.iter().fold(0, |m, t| m | bit(t.slot)), Rc::clone(&e)));
        while self.bytes.get() > cap && self.entries.len() > 1 {
            let Some((_, old)) = self.entries.pop_front() else { break };
            self.bytes.set(self.bytes.get().saturating_sub(old.cost.get()));
            for t in &old.touched {
                let at = ix(u32::from(t.slot));
                if let (Some(f), Some(l)) = (floor.get_mut(at), lost.get_mut(at)) {
                    *f = (*f).max(t.seq);
                    *l = (*l).max(t.change().unwrap_or(0));
                }
            }
            dropped.push(old);
        }
        e
    }

    /// What the cap counts of the entries held.
    pub(crate) fn bytes(&self) -> u64 {
        self.bytes.get()
    }

    /// Counts `cost` more: a part built of an entry held.
    pub(crate) fn charge(&self, cost: u64) {
        self.bytes.set(self.bytes.get().saturating_add(cost));
    }

    /// How many entries the ring holds.
    pub(crate) fn len(&self) -> u64 {
        len64(self.entries.as_slices().0) + len64(self.entries.as_slices().1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ENTRY_COST, PART_COST, TOUCHED_COST};

    /// The fixed charges cover what a 64-bit build lays out:
    /// an entry with its `Rc`'s two counts and its place in the ring, which
    /// may keep twice the room its entries take, and 16 bytes of the
    /// allocator's own for each of its four blocks (the entry, its batch,
    /// its slots touched, its list of parts); a part with its two counts,
    /// its place in its batch's list, and 16 bytes for each of its three
    /// blocks (the part, its records, its key).
    #[test]
    fn the_charges_cover_the_layout() {
        if size_of::<&u8>() != 8 {
            return;
        }
        let size = |n| u64::try_from(n).unwrap_or(u64::MAX);
        let entry = size(size_of::<Entry>()) + 16 + 2 * 8 + 4 * 16;
        let part = size(size_of::<Part>()) + 16 + 8 + 3 * 16;
        assert!(entry <= ENTRY_COST, "an entry lays out {entry} bytes");
        assert!(part <= PART_COST, "a part lays out {part} bytes");
        assert_eq!(size(size_of::<Touched>()), TOUCHED_COST);
        assert!(
            entry > ENTRY_COST / 2 && part > PART_COST / 2,
            "an entry {entry}, a part {part}: the charges are loose"
        );
    }
}
