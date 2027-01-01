//! A partition's records of one batch, and the run a subscriber gets of a
//! batch (client DESIGN 2.10, F2's picks).
//!
//! A partition's link (selector 2) gets, of each batch, the records of its
//! partition: each change (kind 0) or outcome (kind 1) whose row key's
//! first step is the partition's, its tag and its bytes both, so the text
//! `"5"` and the number 5, which share a slot, are two partitions. They
//! are copied once from the batch, in order and each whole, into a
//! [`Part`] the batch keeps and every subscriber of the partition shares
//! (`subscribe.32`). A bare mark names an output slot and no partition, so
//! it is in no part, but it counts in its slot's last sequence, which the
//! part's slot touched names, so the subscriber's cursor moves past it. A
//! kind a reader may skip names neither, and moves no cursor.
//!
//! The group keeps the partitions its members hold, each hold numbered as
//! it begins. The walk that reads an applied batch builds their parts; a
//! part a later subscriber needs, of a batch last walked before its
//! partition's hold began, is built in one more walk of that batch, which
//! builds the part of every partition held then. A batch keeps only the
//! parts that hold a record, so its parts' records are at most its own.
//!
//! A [`Run`] is what one subscriber gets of one batch: the batch's records
//! as the ring holds them, for a whole resource's subscription, or its
//! partition's part. A part's run holds the part alone, not its batch, so
//! a run waiting in a queue keeps alive only the bytes the queue counts.

use alloc::rc::Rc;
use alloc::vec::Vec;
use core::cell::Cell;

use wire::batch::{open, Batch};
use wire::crc::crc32;
use wire::num::{len64, Reader};
use wire::record::{Body, Record};

use crate::ring::{Entry, Touched};
use crate::{Group, Sub, PART_COST};

/// One partition's records of one batch.
#[derive(Debug)]
pub(crate) struct Part {
    /// The partition's first step, as its bytes.
    pub(crate) key: Vec<u8>,
    /// The records, each whole, its length first, in the batch's order.
    pub(crate) records: Vec<u8>,
    /// How many.
    pub(crate) count: u32,
    /// The partition's slot, at the batch's last sequence in that slot.
    pub(crate) touched: [Touched; 1],
    /// The batch's writer time.
    pub(crate) time: u64,
    /// The records' CRC, worked out the first time a run shares them.
    pub(crate) crc: Cell<Option<u32>>,
}

impl Part {
    /// The part of `count` records of partition `key`, whose slot is
    /// `slot`, in a batch that touched `touched` and was written at `time`;
    /// none when it holds no record. Its records keep no room to spare.
    pub(crate) fn new(
        key: &[u8],
        mut records: Vec<u8>,
        count: u32,
        slot: u16,
        touched: &[Touched],
        time: u64,
    ) -> Option<Rc<Part>> {
        if count == 0 {
            return None;
        }
        records.shrink_to_fit();
        // The batch holds a record of the partition, so it touched its slot.
        let touched = [touched.iter().find(|t| t.slot == slot).copied().unwrap_or(Touched::new(slot, 0, false))];
        Some(Rc::new(Part { key: key.to_vec(), records, count, touched, time, crc: Cell::new(None) }))
    }

    /// The part of `b` that the log reader `s` reads, for it alone: its
    /// partition's records, or of one row of a room the row's and the one
    /// its start names. After those goes the room's last of the batch, if
    /// it is another, so a commit's place is the same whoever reads it.
    pub(crate) fn cut(s: &Sub, b: &Batch<'_>, touched: &[Touched]) -> Option<Rc<Part>> {
        let own = s.read.as_ref().map_or(0, |r| r.own);
        let (mut records, mut count, mut last) = (Vec::new(), 0u32, None);
        for rec in b.records() {
            let Some(key) = key_of(&rec).filter(|k| first_step(k) == Some(&s.key)) else { continue };
            last = Some(rec.bytes);
            if begins(key, &s.of) || rec.seq == own {
                records.extend_from_slice(rec.bytes);
                (count, last) = (count + 1, None);
            }
        }
        if let Some(last) = last.filter(|_| count > 0) {
            records.extend_from_slice(last);
            count += 1;
        }
        Part::new(&s.key, records, count, s.key_slot, touched, b.head().time)
    }

    /// What the ring's cap counts for it: its records' and its key's bytes,
    /// and [`PART_COST`].
    pub(crate) fn cost(&self) -> u64 {
        len64(&self.records) + len64(&self.key) + PART_COST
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

/// The row key a record names, as its list's bytes: a change's or an
/// outcome's; none for a bare mark or a kind a reader may skip.
fn key_of<'a>(rec: &Record<'a>) -> Option<&'a [u8]> {
    match rec.body {
        Body::Change { change, .. } => Some(change.rows().bytes()),
        Body::Outcome { row, .. } => Some(row.bytes()),
        Body::Mark { .. } | Body::Skipped { .. } => None,
    }
}

/// The partition a record is of, as its row key's first step, where it
/// names one.
pub(crate) fn partition_of<'a>(rec: &Record<'a>) -> Option<&'a [u8]> {
    key_of(rec).and_then(first_step)
}

/// Whether the row key `key` begins with the steps of `of`, each a list's
/// bytes: a step's bytes say where they end, and a count is one byte.
pub(crate) fn begins(key: &[u8], of: &[u8]) -> bool {
    key.get(1..).is_some_and(|steps| steps.starts_with(of.get(1..).unwrap_or_default()))
}

/// What one subscriber gets of one batch: its records whole, or one
/// partition's part.
#[derive(Clone, Debug)]
pub(crate) enum Run {
    /// The batch's records, as the ring holds them.
    Whole(Rc<Entry>),
    /// One partition's part of the batch, which holds what the run needs,
    /// so the batch may go once the ring drops it.
    Part(Rc<Part>),
}

impl Run {
    /// The run `s`, a member of group `g`, gets of `e`, or none: a batch
    /// that touched no slot is no run of a `DELTA`, and a batch with no
    /// record of a partition's is no run on its link. A log reader of one
    /// row of a room gets the batches that hold some of the row's, cut to
    /// those ([`Part::cut`]).
    pub(crate) fn of(s: &Sub, e: &Rc<Entry>, g: &Group) -> Option<Run> {
        if let Some((key, _)) = s.part() {
            let part = e.part(key, g)?;
            if s.of.first() == Some(&2) {
                return Part::cut(s, &open(&e.batch, e.checked).ok()?, &e.touched).map(Run::Part);
            }
            return Some(Run::Part(part));
        }
        if e.touched.is_empty() {
            return None;
        }
        Some(Run::Whole(Rc::clone(e)))
    }

    /// Its records' bytes.
    pub(crate) fn records(&self) -> &[u8] {
        match self {
            Run::Whole(e) => e.records(),
            Run::Part(p) => &p.records,
        }
    }

    /// How many bytes its records take.
    pub(crate) fn records_len(&self) -> u64 {
        match self {
            Run::Whole(e) => e.records_len(),
            Run::Part(p) => len64(&p.records),
        }
    }

    /// How many records it holds.
    pub(crate) fn count(&self) -> u32 {
        match self {
            Run::Whole(e) => e.count,
            Run::Part(p) => p.count,
        }
    }

    /// A whole batch's index in its group's log, which its `DELTA` tells; a
    /// part's `DELTA` tells none.
    pub(crate) fn index(&self) -> Option<u64> {
        match self {
            Run::Whole(e) => Some(e.index),
            Run::Part(_) => None,
        }
    }

    /// Its batch's writer time.
    pub(crate) fn time(&self) -> u64 {
        match self {
            Run::Whole(e) => e.time,
            Run::Part(p) => p.time,
        }
    }

    /// The slots it touched, rising, each at the batch's last sequence in
    /// it: the batch's, or a part's one slot.
    pub(crate) fn touched(&self) -> &[Touched] {
        match self {
            Run::Whole(e) => &e.touched,
            Run::Part(p) => &p.touched,
        }
    }

    /// Its records' CRC, working it out if no run of them has yet; whether
    /// this call worked it out.
    pub(crate) fn crc_made(&self) -> (u32, bool) {
        let p = match self {
            Run::Whole(e) => return e.crc_made(),
            Run::Part(p) => p,
        };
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

#[cfg(test)]
mod tests {
    use alloc::collections::VecDeque;
    use alloc::vec;

    use wire::change::{put_steps, Step};
    use wire::flow::{PARTITION, STATE};
    use wire::num::{put_int, put_u64, put_varint};

    use super::*;
    use crate::{Effects, GroupNo, GroupOpts, Input, Links, State};

    const G: GroupNo = GroupNo { res: 0, group: 1 };

    /// A batch of one whole-row set of partition `key`, at sequence 1.
    fn one(key: &str) -> Vec<u8> {
        let mut rest = vec![0u8];
        put_varint(&mut rest, 1);
        put_u64(&mut rest, 9);
        put_varint(&mut rest, 1);
        put_varint(&mut rest, 1);
        put_steps(&mut rest, &[Step::Text(key)]);
        put_steps(&mut rest, &[]);
        rest.push(5);
        put_int(&mut rest, 1);
        let mut out = Vec::new();
        wire::batch::begin(&mut out);
        put_varint(&mut out, len64(&rest));
        out.extend_from_slice(&rest);
        let head = wire::batch::Head { resource: [7; 16], group: 1, term: 1, base: 1, time: 5 };
        wire::batch::seal(&mut out, &head, 1).unwrap();
        out
    }

    /// A part's run keeps its part alive, not its batch, so a
    /// slow partition's queue holds alive only the bytes it counts.
    #[test]
    fn a_part_s_run_holds_the_part_alone() {
        let mut l = Links::default();
        l.group(G, GroupOpts { resource: [7; 16], slots: 4096 }).unwrap();
        let b = one("u1");
        let mut fx = Effects::new();
        l.step(Input::Applied { group: G, batch: &b, applied: 1, checked: None }, &mut fx);
        let mut list = Vec::new();
        put_steps(&mut list, &[Step::Text("u1")]);
        let key = first_step(&list).unwrap().to_vec();
        let sub = Sub {
            group: G,
            mode: STATE,
            selector: PARTITION,
            key,
            of: Vec::new(),
            key_slot: 0,
            state: State::Live,
            last_time: None,
            next: 0,
            queue: VecDeque::new(),
            feed: None,
            pic: None,
            due: false,
            word: false,
            read: None,
        };
        let e = l.groups.get(&G).and_then(|g| g.ring.get(0)).unwrap();
        let g = l.groups.get(&G).unwrap();
        let run = Run::of(&sub, e, g).unwrap();
        assert_eq!(run.count(), 1);
        assert_eq!(run.time(), 5);
        assert_eq!(Rc::strong_count(e), 1, "the run holds the batch");
    }
}
