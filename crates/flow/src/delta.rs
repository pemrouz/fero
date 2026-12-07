//! An applied batch, walked once and handed to every subscriber of its
//! group; and the `DELTA` each remote subscriber gets a round.
//!
//! **The walk** (`positions.1`) reads each record's slot from the log's
//! bytes, the partition's for a change or an outcome and field 11's for a
//! bare mark, with its slot sequence, and keeps for each slot touched the
//! last sequence the batch gave it. The same walk keeps each slot's last
//! sequence applied, and raises a slot's floor when its sequences skip,
//! since the ring then misses a record of the slot.
//!
//! **The hand-out** (`subscribe.6`): the batch joins the ring, then each
//! live subscription of the group gets it, in order: a local one as an
//! [`Effect::Batch`] at once, a remote one as a run waiting in its queue.
//!
//! **A `DELTA`** is made at the round's seal from the runs a subscriber has
//! waiting: its head (the sub number, the slots its runs touched, each at
//! the last sequence, and the count of runs), then each run's time step and
//! count of records, all the subscriber's own bytes, and the run's records,
//! which are the batch's records as the ring holds them, shared by every
//! subscriber with no copy (`subscribe.32`). A run's time step is its
//! writer time less the last one sent on the subscription, on its first
//! run the writer time itself (`subscribe.41`, SHAPES 7.6 field 4). A
//! batch that touched no slot (its records are all of kinds a reader may
//! skip) is no run of a `DELTA`: a `DELTA` names at least one slot.

use alloc::rc::Rc;
use alloc::vec::Vec;
use core::cell::Cell;

use rule::rule;
use wire::batch::{open, read, Checked};
use wire::flow::{begin_delta, put_run, RETRY};
use wire::frame::end_message;
use wire::num::{ix, len64};
use wire::record::{Body, Record};
use wire::Version;

use crate::effect::{Effect, Effects, Piece, Records};
use crate::queue::Item;
use crate::ring::Entry;
use crate::{GroupNo, LinkId, Links, RingAt, State, EPOCH};

impl Links {
    /// The fold applied a committed entry. An empty one, Raft's own at a new
    /// term, holds no batch. An index at or below the last one applied is an
    /// entry flow has had, and is skipped. With `checked`, the kernel's mark
    /// that it read these bytes strictly, the batch is opened, not read
    /// again.
    pub(crate) fn applied(
        &mut self,
        no: GroupNo,
        batch: &[u8],
        applied: u64,
        checked: Option<Checked>,
        fx: &mut Effects,
    ) {
        let Some(g) = self.groups.get_mut(&no) else { return };
        if g.applied.is_some_and(|last| applied <= last) {
            return;
        }
        g.applied = Some(applied);
        if batch.is_empty() || g.broken {
            return;
        }
        let b = match checked.map_or_else(|| read(batch, &mut self.keys), |c| open(batch, c)) {
            Ok(b) => b,
            Err(why) => {
                self.fault(no, why, fx);
                return;
            }
        };
        // The walk: each record's slot and sequence.
        self.scratch.clear();
        for rec in b.records() {
            if let Some(slot) = slot_of(&rec, g.mask) {
                let at = ix(u32::from(slot));
                if let (Some(seen), Some(floor)) = (g.seen.get_mut(at), g.floor.get_mut(at)) {
                    // A slot's sequences rise by one: one that skips says
                    // the ring never held the records between.
                    if rec.seq > seen.saturating_add(1) {
                        *floor = (*floor).max(rec.seq - 1);
                    }
                    *seen = (*seen).max(rec.seq);
                }
                self.scratch.push((slot, rec.seq));
            }
        }
        self.scratch.sort_unstable();
        // Keep each slot's last sequence: the entries are sorted by slot,
        // then by sequence.
        let mut touched: Vec<(u16, u64)> = Vec::with_capacity(self.scratch.len());
        for &(slot, seq) in &self.scratch {
            match touched.last_mut() {
                Some(last) if last.0 == slot => last.1 = seq,
                _ => touched.push((slot, seq)),
            }
        }
        // The slots touched are read from this batch's records. Off, they
        // are the batch before's.
        let touched = rule!(
            "positions.1",
            touched,
            off = g.ring.end().checked_sub(1).and_then(|n| g.ring.get(n)).map_or_else(Vec::new, |e| e.touched.clone())
        );
        let records = b.records_bytes();
        let entry = Entry {
            n: g.ring.end(),
            batch: batch.to_vec(),
            records_at: u64::from(wire::batch::HEAD),
            records_len: len64(records),
            count: b.count(),
            time: b.head().time,
            touched,
            crc: Cell::new(None),
        };
        let (cap, floor) = (self.dials.ring_cap, &mut g.floor);
        let e = g.ring.push(entry, cap, floor);
        self.counts.batches += 1;
        // Every live subscription of the group gets the batch. Off, the
        // last one is skipped.
        let members: Vec<(LinkId, u64)> = g.members.iter().copied().collect();
        let n = len64(&members);
        for (k, (link, sub)) in (0u64..).zip(members) {
            if !rule!("subscribe.6", k < n, off = k + 1 < n) {
                continue;
            }
            self.hand(link, sub, no, &e, fx);
        }
    }

    /// Gives one batch to one subscription of group `no`, if it is live.
    pub(crate) fn hand(&mut self, link: LinkId, sub: u64, no: GroupNo, e: &Rc<Entry>, fx: &mut Effects) {
        let Some(s) = self.subs.get_mut(&(link, sub)) else { return };
        if s.state != State::Live || s.group != no {
            return;
        }
        if link.local {
            fx.list.push(Effect::Batch { link, sub, at: RingAt { group: no, n: e.n } });
        } else if !e.touched.is_empty() {
            // A batch that touched no slot is no run: a `DELTA` names at
            // least one slot.
            self.enqueue(link, sub, Item::Run(Rc::clone(e)));
        }
    }

    /// A subscription joins its group's ring at entry `from`: it gets each
    /// batch from there on, now.
    pub(crate) fn catch_up(&mut self, link: LinkId, sub: u64, no: GroupNo, from: u64, fx: &mut Effects) {
        let Some(g) = self.groups.get(&no) else { return };
        let entries: Vec<Rc<Entry>> = g.ring.from(from).cloned().collect();
        for e in &entries {
            self.hand(link, sub, no, e, fx);
        }
    }

    /// A batch of the group did not read: every subscription of the group
    /// ends `retry`, and the group serves no more.
    fn fault(&mut self, no: GroupNo, why: wire::Refused, fx: &mut Effects) {
        let Some(g) = self.groups.get_mut(&no) else { return };
        g.broken = true;
        let members: Vec<(LinkId, u64)> = core::mem::take(&mut g.members).into_iter().collect();
        for (link, sub) in members {
            self.drop_sub(link, sub);
            self.end_new(link, sub, no, RETRY, None, fx);
        }
        fx.list.push(Effect::Fault { group: no, why });
    }

    /// Writes one `DELTA` for subscription `sub`, from the runs at the head
    /// of `runs`, into `fx`: the head and each run's step and count as own
    /// bytes, each run's records shared.
    pub(crate) fn write_delta(&mut self, link: LinkId, sub: u64, runs: &[Rc<Entry>], fx: &mut Effects) {
        let Some(s) = self.subs.get_mut(&(link, sub)) else { return };
        // The slots touched: each run's, merged, each at its last sequence.
        self.scratch.clear();
        for e in runs {
            self.scratch.extend_from_slice(&e.touched);
        }
        self.scratch.sort_unstable();
        let mut touched: Vec<(u16, Version)> = Vec::with_capacity(self.scratch.len());
        for &(slot, seq) in &self.scratch {
            let Ok(v) = Version::new(EPOCH, seq) else { continue };
            match touched.last_mut() {
                Some(last) if last.0 == slot => last.1 = v,
                _ => touched.push((slot, v)),
            }
        }
        let mut from = len64(&fx.bytes);
        let at = begin_delta(&mut fx.bytes, sub, &touched, len64(runs));
        let mut shared = 0u64;
        for e in runs {
            let step = s.last_time.map_or(e.time, |last| e.time.saturating_sub(last));
            // Each run carries its writer time, as a step from the last one
            // sent on this subscription. Off, every step is 0.
            let step = rule!("subscribe.41", step, off = 0);
            s.last_time = Some(s.last_time.map_or(e.time, |last| last.max(e.time)));
            put_run(&mut fx.bytes, step, u64::from(e.count));
            // The records go as the log's own bytes, built once for every
            // subscriber of the batch. Off, each subscriber's are its own,
            // byte for byte the same.
            if rule!("subscribe.32", true, off = false) {
                if e.crc_made().1 {
                    self.counts.parts += 1;
                }
                fx.cut(from);
                fx.pieces.push(Piece::Shared(Records(Rc::clone(e))));
                from = len64(&fx.bytes);
                shared += len64(e.records());
            } else {
                self.counts.parts += 1;
                fx.bytes.extend_from_slice(e.records());
            }
        }
        // The length counts the shared parts' bytes too; a frame holds a few
        // MiB, so it always fits its `u32`.
        let _ = end_message(&mut fx.bytes, at, shared);
        fx.cut(from);
    }
}

/// A record's slot, from the log's bytes: the partition's, hashed, for a
/// change or an outcome; field 11's for a bare mark. A kind a reader may
/// skip names none that slice 1 reads.
fn slot_of(rec: &Record<'_>, mask: u16) -> Option<u16> {
    match rec.body {
        Body::Change { change, .. } => Some(change.slot(mask)),
        Body::Outcome { row, .. } => row.slot(mask),
        Body::Mark { slot, .. } => Some(slot),
        Body::Skipped { .. } => None,
    }
}
