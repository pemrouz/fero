//! An applied batch, walked once and handed to every subscriber of its
//! group; and the `DELTA` each remote subscriber gets a round.
//!
//! **The walk** (`positions.1`) reads each record's slot from the log's
//! bytes, the partition's for a change or an outcome and field 11's for a
//! bare mark, with its slot sequence, and keeps for each slot touched the
//! last sequence the batch gave it. The same walk keeps each slot's last
//! sequence applied, and raises a slot's floor when its sequences skip,
//! since the ring then misses a record of the slot. It also copies the
//! records of each partition a member of the group holds (live, or
//! waiting for its picture) into that partition's part ([`crate::part`]),
//! so the apply walks a batch once whatever its subscribers hold.
//!
//! **The hand-out** (`subscribe.6`): the batch joins the ring, then each
//! live subscription of the group gets it, in order: a local one as an
//! [`Effect::Batch`] at once; a remote one finds it in the ring at the next
//! seal, from its place there (`queue`). A batch the ring drops while a
//! remote subscription is still owed it moves to that subscription's queue,
//! where it counts against its link's cap.
//!
//! **A `DELTA`** is made at the round's seal from the runs a subscriber has
//! waiting: its head (the sub number, the slots its runs touched, each at
//! the last sequence, and the count of runs), then each run's time step and
//! count of records, all the subscriber's own bytes, and the run's records,
//! which are the batch's records as the ring holds them, or its
//! partition's part, shared by every subscriber with no copy
//! (`subscribe.32`). A run's time step is its
//! writer time less the last one sent on the subscription, on its first
//! run the writer time itself (`subscribe.41`, SHAPES 7.6 field 4). A
//! [`Plan`] knows a `DELTA`'s length, byte for byte, as each run joins it,
//! so the frame's budget and the link's cap are judged on the bytes that
//! go. A batch that touched no slot (its records are all of kinds a reader
//! may skip) is no run of a `DELTA`: a `DELTA` names at least one slot.

use alloc::collections::BTreeMap;
use alloc::rc::Rc;
use alloc::vec::Vec;
use core::cell::{Cell, RefCell};

use rule::rule;
use wire::batch::{open, read, Checked};
use wire::crc::{combine, crc32, update};
use wire::flow::{begin_delta, begin_delta_of, put_delta_head, put_run, RETRY};
use wire::frame::{end_message, MESSAGE_HEAD};
use wire::num::{ix, ix64, len64, varint_len};
use wire::record::{Body, Record, KIND_SYSTEM};
use wire::{Refused, Version};

use crate::effect::{Cause, Effect, Effects, Of, Piece, Records, Rest};
use crate::part::{partition_of, Part, Run};
use crate::queue::Item;
use crate::ring::{Entry, Touched};
use crate::{GroupNo, LinkId, Links, RingAt, State, ENTRY_COST, EPOCH, HEAD_ROOM, MESSAGE_CAP, TOUCHED_COST};

impl Links {
    /// The fold applied a committed entry. An empty one, Raft's own at a new
    /// term, holds no batch. An index at or below the last one applied is an
    /// entry flow has had, and is skipped. Node feeds every committed index
    /// in order, so one past the next is a fault: the entries between never
    /// came, and the ring would have a hole no reader can be told of. With
    /// `checked`, the kernel's mark that it read these bytes strictly, the
    /// batch is opened, not read again.
    pub(crate) fn applied(
        &mut self,
        no: GroupNo,
        batch: &[u8],
        applied: u64,
        checked: Option<Checked>,
        fx: &mut Effects,
    ) {
        let Some(g) = self.groups.get_mut(&no) else { return };
        let last = g.applied;
        if last.is_some_and(|last| applied <= last) {
            return;
        }
        g.applied = Some(applied);
        if g.broken {
            return;
        }
        if let Some(last) = last.filter(|&last| applied > last.saturating_add(1)) {
            self.fault(no, Cause::Skipped { last, applied }, fx);
            return;
        }
        if batch.is_empty() {
            return;
        }
        if checked.is_none() {
            self.counts.reads += 1;
        }
        let b = match checked.map_or_else(|| read(batch, &mut self.keys), |c| open(batch, c)) {
            Ok(b) => b,
            Err(why) => {
                self.fault(no, Cause::Bytes(why), fx);
                return;
            }
        };
        // A run is one batch and is not cut, so a batch whose records would
        // pass a message's cap with a head faults its group, as bytes that
        // do not fit, rather than make a frame its peer refuses (SHAPES
        // question 27; client DESIGN 2.10). The judge holds batches far
        // below it.
        if len64(b.records_bytes()) > MESSAGE_CAP - HEAD_ROOM {
            self.fault(no, Cause::Bytes(Refused::TooBig), fx);
            return;
        }
        // The parts of the partitions the group's members hold, as the walk
        // fills them, by first step: each one's records, count and slot. A
        // record's partition is read only while some member holds one.
        let any_held = !g.held.is_empty();
        let mut parts: BTreeMap<&[u8], (Vec<u8>, u32, u16)> = BTreeMap::new();
        // The walk: each record's slot and sequence, and each record of a
        // partition held, into its part.
        self.scratch.clear();
        let mut system = true;
        for rec in b.records() {
            system &= is_system(&rec);
            if let Some(key) = partition_of(&rec).filter(|_| any_held) {
                if let Some(h) = g.held.get(key) {
                    let p = parts.entry(key).or_insert_with(|| (Vec::new(), 0, h.slot));
                    p.0.extend_from_slice(rec.bytes);
                    p.1 += 1;
                }
            }
            if let Some(slot) = slot_of(&rec, g.mask) {
                if let Some(seen) = g.seen.get_mut(ix(u32::from(slot))) {
                    // A slot's sequences rise by one: one that skips says
                    // the ring never held the records between.
                    let skips = rec.seq > seen.saturating_add(1);
                    *seen = (*seen).max(rec.seq);
                    if skips {
                        g.unseen(slot, rec.seq - 1);
                    }
                }
                self.scratch.push((slot, rec.seq, matches!(rec.body, Body::Change { .. })));
            }
        }
        // A batch of system records alone, the home group's first entry,
        // is Node's: as an empty entry, it joins no ring and reaches no
        // reader (spec/HEAL.md 2.3, "Wired in Node and `io`").
        if system {
            return;
        }
        // The slots touched are read from this batch's records. Off, they
        // are the batch before's.
        let touched = rule!(
            "positions.1",
            crate::ring::touched(&mut self.scratch),
            off = g.ring.end().checked_sub(1).and_then(|n| g.ring.get(n)).map_or_else(Vec::new, |e| e.touched.clone())
        );
        let mut made: Vec<Rc<Part>> = parts
            .into_iter()
            .filter_map(|(key, (bytes, count, slot))| Part::new(key, bytes, count, slot, &touched, b.head().time))
            .collect();
        made.shrink_to_fit();
        let cost =
            len64(batch) + ENTRY_COST + TOUCHED_COST * len64(&touched) + made.iter().map(|p| p.cost()).sum::<u64>();
        let entry = Entry {
            n: g.ring.end(),
            parts: RefCell::new(made),
            walked: Cell::new(g.holds),
            cost: Cell::new(cost),
            ..Entry::new(applied, batch, &b, touched)
        };
        let mut dropped = Vec::new();
        let e = g.ring.push(entry, self.dials.ring_cap, &mut g.floor, &mut g.lost, &mut dropped);
        self.counts.batches += 1;
        // The members, in a list the links keep, so a batch makes no heap
        // call for it.
        let mut members = core::mem::take(&mut self.members);
        members.extend(g.members.iter().copied());
        // A batch the ring dropped before a remote subscription got it
        // waits in that subscription's queue instead.
        let mut left = &dropped[..];
        while let Some((d, after)) = left.split_first() {
            for &(link, sub) in &members {
                self.keep(link, sub, d, left);
            }
            left = after;
        }
        // A log reader fed below the ring now needs the log up to its new
        // first entry.
        if !dropped.is_empty() {
            self.log_dropped(no, fx);
        }
        // Every live subscription of the group gets the batch. Off, the
        // last one is skipped.
        let n = len64(&members);
        for (k, &(link, sub)) in (0u64..).zip(&members) {
            let gets = rule!("subscribe.6", k < n, off = k + 1 < n);
            self.hand(link, sub, no, &e, gets, fx);
        }
        members.clear();
        self.members = members;
    }

    /// Gives one batch to one subscription of group `no`, if it is live:
    /// on the local link at once. A remote one finds it in the ring at the
    /// next seal; one that does not get it (`gets` false) has its place
    /// moved past it, and past any batch before it still waiting.
    pub(crate) fn hand(&mut self, link: LinkId, sub: u64, no: GroupNo, e: &Rc<Entry>, gets: bool, fx: &mut Effects) {
        let Some(s) = self.subs.get_mut(&(link, sub)) else { return };
        if !owed_runs(s) || s.group != no {
            // A reader that waits for its time meets each batch.
            if s.group == no && crate::reader::waits(s) {
                self.time_came(link, sub, e, fx);
            }
            return;
        }
        if link.local {
            if gets {
                fx.list.push(Effect::Batch { link, sub, at: RingAt { group: no, n: e.n } });
            }
        } else {
            if !gets {
                s.next = s.next.max(e.n + 1);
            }
            s.note((link, sub), &mut self.due);
        }
    }

    /// A remote live subscription whose place in the ring is the batch the
    /// ring just dropped keeps it, in its queue, as the run it gets of it,
    /// and its place moves past it. A batch that is no run for it (one that
    /// touched no slot, or that holds no record of its partition) is only
    /// passed. One whose picture is being written keeps the run for after
    /// its last part, counted in its link's queue all the same. One live
    /// on a paused link skips first (`skip`). `left` is it and
    /// those dropped with it past it.
    fn keep(&mut self, link: LinkId, sub: u64, d: &Rc<Entry>, left: &[Rc<Entry>]) {
        // A state link behind its credit skips to the newest state. Off,
        // the batch moves into its queue, as on a link not paused.
        if self.pauses > 0 {
            rule!("subscribe.34", {
                self.skip(link, sub, d);
            });
        }
        let Some(s) = self.subs.get_mut(&(link, sub)) else { return };
        let Some(g) = self.groups.get(&s.group) else { return };
        if link.local || !owed_runs(s) || s.next != d.n || crate::reader::dropped(s, g, d.index, left) {
            return;
        }
        s.next = d.n + 1;
        let Some(run) = Run::of(s, d, g) else { return };
        if s.state == State::Live {
            self.enqueue(link, sub, Item::Run(run));
            return;
        }
        self.owe(link, sub, Item::Run(run));
    }

    /// An item for after the last part of a picture being written, counted
    /// in its link's queue, apart as not on its way.
    pub(crate) fn owe(&mut self, link: LinkId, sub: u64, item: Item) {
        let cost = item.cost();
        if !self.charge(link, cost) {
            return;
        }
        if let Some(p) = self.subs.get_mut(&(link, sub)).and_then(|s| s.pic.as_mut()) {
            p.owed.push(item);
        }
        if let Some(l) = self.links.get_mut(&link) {
            l.kept = l.kept.saturating_add(cost);
        }
    }

    /// The ring dropped `d`: a live subscription on a paused link owed it,
    /// as a run, skips to the newest state (spec/SURFACE.md 5.19 pick 5).
    /// Its runs go, their bytes with them, it is owed nothing more, and it
    /// takes a fresh picture at form 14. Owed a batch that is no run for
    /// it, it only passes it, as `keep` does. The local link is never
    /// paused: the kernel's forms name remote links. Out of line, and only
    /// asked while some link is paused, so a batch's steps are built as
    /// they were before pacing.
    #[cold]
    #[inline(never)]
    fn skip(&mut self, link: LinkId, sub: u64, d: &Rc<Entry>) {
        if !self.links.get(&link).is_some_and(|l| l.paused) {
            return;
        }
        let Some(s) = self.subs.get_mut(&(link, sub)) else { return };
        let Some(g) = self.groups.get(&s.group) else { return };
        if s.state != State::Live || s.next != d.n || s.read.is_some() {
            return;
        }
        s.next = d.n + 1;
        if Run::of(s, d, g).is_none() {
            return;
        }
        s.state = State::Skipped;
        let freed: u64 = s.queue.iter().filter(|i| matches!(i, Item::Run(_))).map(Item::cost).sum();
        s.queue.retain(|i| matches!(i, Item::Msg(_)));
        if let Some(l) = self.links.get_mut(&link) {
            l.queued = l.queued.saturating_sub(freed);
        }
    }

    /// A subscription joins its group's ring at entry `from`: on the local
    /// link it gets each batch from there on, now; a remote one's place in
    /// the ring is set there, and the seals send the batches as its link
    /// takes them.
    pub(crate) fn catch_up(&mut self, link: LinkId, sub: u64, no: GroupNo, from: u64, fx: &mut Effects) {
        let Some(g) = self.groups.get(&no) else { return };
        if !link.local {
            if let Some(s) = self.subs.get_mut(&(link, sub)) {
                s.next = from;
                s.note((link, sub), &mut self.due);
            }
            return;
        }
        let entries: Vec<Rc<Entry>> = g.ring.from(from).cloned().collect();
        for e in &entries {
            self.hand(link, sub, no, e, true, fx);
        }
    }

    /// A batch of the group did not read, or `Applied` skipped an index:
    /// every subscription of the group ends `retry`, and the group serves
    /// no more.
    fn fault(&mut self, no: GroupNo, why: Cause, fx: &mut Effects) {
        let Some(g) = self.groups.get_mut(&no) else { return };
        g.broken = true;
        self.unload(no, fx);
        fx.list.push(Effect::Fault { group: no, why });
    }

    /// Every subscription of the group ends `retry`, as each that comes does
    /// until it is loaded again. Its ring is let go: what the fold holds next
    /// may be far past it, and no reader goes from one to the other. The next
    /// entry applied is the one after the save, whichever that is.
    pub(crate) fn unload(&mut self, no: GroupNo, fx: &mut Effects) {
        let Some(g) = self.groups.get_mut(&no) else { return };
        g.loaded = false;
        g.applied = None;
        g.held.clear();
        g.ring.clear();
        for list in [&mut g.floor, &mut g.lost] {
            list.copy_from_slice(&g.seen);
        }
        let members: Vec<(LinkId, u64)> = core::mem::take(&mut g.members).into_iter().collect();
        for (link, sub) in members {
            self.drop_sub(link, sub);
            self.end_new(link, sub, no, RETRY, None, fx);
        }
    }

    /// Writes the `DELTA` `plan` planned for subscription `sub`, of `runs`,
    /// into `fx`: the head and each run's step and count as own bytes, each
    /// run's records shared. One whose runs, from an empty queue, reached
    /// the ring's end from its place `from` there is that place's: its head
    /// to its sub number, then the rest as one part, kept for the seal's
    /// other subscriptions at the place.
    pub(crate) fn write_delta(
        &mut self,
        at: (LinkId, u64),
        plan: &Plan,
        runs: &[Run],
        from: Option<u64>,
        fx: &mut Effects,
    ) {
        // The records go as the log's own bytes, built once for every
        // subscriber of the batch, or of the batch and partition, and a
        // place's `DELTA` once for the place. Off, each subscriber's are
        // its own, byte for byte the same.
        let shared = rule!("subscribe.32", true, off = false);
        if let Some(place) = from.filter(|_| shared) {
            return self.write_place(at, place, plan, runs, fx);
        }
        let (link, sub) = at;
        let Some(s) = self.subs.get_mut(&(link, sub)) else { return };
        let mut from = len64(&fx.bytes);
        let head = begin_delta(&mut fx.bytes, sub, s.part().is_none(), &plan.touched, len64(runs));
        let (mut spliced, mut before) = (0u64, 0);
        for run in runs {
            put_run(&mut fx.bytes, time_step(s.last_time, run.time()), run.count().into(), step(&mut before, run));
            s.last_time = Some(s.last_time.map_or(run.time(), |last| last.max(run.time())));
            if shared {
                if run.crc_made().1 {
                    self.counts.parts += 1;
                }
                fx.cut(from);
                fx.pieces.push(Piece::Shared(Records(Of::Run(run.clone()))));
                from = len64(&fx.bytes);
                spliced += run.records_len();
            } else {
                self.counts.parts += 1;
                fx.bytes.extend_from_slice(run.records());
            }
        }
        // The length counts the shared parts' bytes too; a frame holds a few
        // MiB, so it always fits its `u32`.
        let _ = end_message(&mut fx.bytes, head, spliced);
        fx.cut(from);
    }

    /// Writes the `DELTA` of place `from` for subscription `at`, of `runs`,
    /// as `write_delta` would, and keeps the rest for the seal: the slots,
    /// the count of runs, and each run's step, count and records, copied
    /// in, its CRC combined from theirs, so a batch's records are still
    /// checksummed once (CL4).
    fn write_place(&mut self, at: (LinkId, u64), from: u64, plan: &Plan, runs: &[Run], fx: &mut Effects) {
        let Some(s) = self.subs.get_mut(&at) else { return };
        let (group, part, last_time) = (s.group, s.part().map(|p| p.0.to_vec()), s.last_time);
        let mut bytes = Vec::new();
        put_delta_head(&mut bytes, &plan.touched, len64(runs));
        let mut crc = crc32(&[]);
        let (mut own, mut before) = (0, 0);
        for run in runs {
            put_run(&mut bytes, time_step(s.last_time, run.time()), run.count().into(), step(&mut before, run));
            s.last_time = Some(s.last_time.map_or(run.time(), |last| last.max(run.time())));
            crc = update(crc, &bytes[ix64(own)..]);
            let (records, made) = run.crc_made();
            if made {
                self.counts.parts += 1;
            }
            bytes.extend_from_slice(run.records());
            crc = combine(crc, records, run.records_len());
            own = len64(&bytes);
        }
        let place = Place {
            group,
            part,
            from,
            last_time,
            then: (s.next, s.last_time),
            runs: len64(runs),
            rest: Rc::new(Rest { bytes, crc }),
        };
        place.write(at.1, fx);
        self.places.push(place);
    }
}

/// A place's `DELTA`, kept for a seal (client DESIGN 2.10, "One `DELTA` for
/// a place"): the subscriptions it is for, by their group, their part
/// (none for the whole), their place in the ring and the last writer time
/// sent on them; their place and last writer time after it; its count of
/// runs; and all of it after the sub number.
#[derive(Debug)]
pub(crate) struct Place {
    group: GroupNo,
    part: Option<Vec<u8>>,
    from: u64,
    last_time: Option<u64>,
    then: (u64, Option<u64>),
    runs: u64,
    rest: Rc<Rest>,
}

impl Place {
    /// Writes subscription `sub`'s `DELTA`: the message's head and its sub
    /// number as own bytes, then the rest shared.
    fn write(&self, sub: u64, fx: &mut Effects) {
        let from = len64(&fx.bytes);
        let head = begin_delta_of(&mut fx.bytes, sub, self.part.is_none());
        let _ = end_message(&mut fx.bytes, head, len64(&self.rest.bytes));
        fx.cut(from);
        fx.pieces.push(Piece::Shared(Records(Of::Rest(Rc::clone(&self.rest)))));
    }
}

impl Links {
    /// Writes subscription `at`'s `DELTA` as its place's, when the seal
    /// kept one for it and all of it fits in a frame that holds `used`
    /// bytes already: its first run goes whatever its size in an empty
    /// frame, and its length only grows as runs join, so the whole length
    /// is the one to judge. Gives its length; none when it plans its own.
    pub(crate) fn shared(&mut self, at: (LinkId, u64), used: u64, fx: &mut Effects) -> Option<u64> {
        let s = self.subs.get(&at)?;
        if !s.queue.is_empty() || s.state != State::Live || at.0.local {
            return None;
        }
        let part = s.part().map(|p| p.0);
        let p = self
            .places
            .iter()
            .find(|p| (p.group, p.from, p.last_time) == (s.group, s.next, s.last_time) && p.part.as_deref() == part)?;
        let len = u64::from(MESSAGE_HEAD) + u64::from(varint_len(at.1)) + len64(&p.rest.bytes);
        let fits = (used == 0 && p.runs == 1) || used.saturating_add(len) <= self.dials.frame_budget;
        let held = self.links.get(&at.0).map_or(0, crate::Link::held);
        if !fits || held.saturating_add(len) > self.dials.queue_cap {
            return None;
        }
        p.write(at.1, fx);
        let then = p.then;
        let s = self.subs.get_mut(&at)?;
        (s.next, s.last_time) = then;
        Some(len)
    }
}

/// Whether a subscription is owed each batch its group applies, from its
/// place in the ring: a live one, and one whose picture is being written
/// but a one-time read's, which ends after its picture, and a reader's
/// that is not to be live after it.
fn owed_runs(s: &crate::Sub) -> bool {
    s.state == State::Live || (s.state == State::Picture && owed_after(s))
}

/// Whether a subscription whose picture is being written is owed each
/// batch: out of line, so a live one's batch is handed as before.
#[cold]
#[inline(never)]
fn owed_after(s: &crate::Sub) -> bool {
    s.pic.is_some() && s.selector != wire::flow::ONE_READ && !crate::reader::seeks(s)
}

/// A run's time step: its writer time less the last one sent on the
/// subscription, or the time itself on the subscription's first run. Off,
/// every step is 0.
fn time_step(last: Option<u64>, time: u64) -> u64 {
    let step = last.map_or(time, |last| time.saturating_sub(last));
    rule!("subscribe.41", step, off = 0)
}

/// A run's index step, from the run before it, whose index is `before`, or
/// from 0: a whole batch's alone.
fn step(before: &mut u64, run: &Run) -> Option<u64> {
    let index = run.index()?;
    Some(index - core::mem::replace(before, index))
}

/// A `DELTA` being planned: the slots its runs touched, merged, and its
/// exact length as each run joins it.
#[derive(Debug)]
pub(crate) struct Plan {
    sub: u64,
    /// The slots touched, rising, each at the last sequence its runs gave
    /// it.
    pub(crate) touched: Vec<(u16, Version)>,
    /// Their bytes in the head: each slot's two, then its position.
    touched_bytes: u64,
    runs: u64,
    /// The runs' bytes: each one's step and count, then its records.
    run_bytes: u64,
    /// The writer time the steps are taken from, as the runs go, and the
    /// last run's index.
    last_time: Option<u64>,
    before: u64,
}

/// A slot's bytes in a `DELTA`'s head: the slot, then its position (epoch 0,
/// one byte, then the sequence).
fn slot_bytes(v: Version) -> u64 {
    3 + u64::from(varint_len(v.seq()))
}

fn vlen(v: u64) -> u64 {
    u64::from(varint_len(v))
}

impl Plan {
    /// No run yet, for subscription `sub`, whose last run sent had writer
    /// time `last_time`.
    pub(crate) fn new(sub: u64, last_time: Option<u64>) -> Plan {
        Plan { sub, touched: Vec::new(), touched_bytes: 0, runs: 0, run_bytes: 0, last_time, before: 0 }
    }

    /// How many runs it holds.
    pub(crate) fn runs(&self) -> u64 {
        self.runs
    }

    /// Its length: the message head, the sub number, the slots, the count
    /// of runs and the runs.
    pub(crate) fn len(&self) -> u64 {
        u64::from(MESSAGE_HEAD)
            + vlen(self.sub)
            + vlen(len64(&self.touched))
            + self.touched_bytes
            + vlen(self.runs)
            + self.run_bytes
    }

    /// The slots and their bytes in the head once `e` joins: one count of
    /// bytes, which both the length a run would give and the run's adding
    /// read, so they cannot differ.
    fn merged(&self, e: &Run) -> (u64, u64) {
        let (mut slots, mut bytes) = (len64(&self.touched), self.touched_bytes);
        for &Touched { slot, seq, .. } in e.touched() {
            let Ok(v) = Version::new(EPOCH, seq) else { continue };
            match self.touched.binary_search_by_key(&slot, |&(s, _)| s) {
                Ok(k) => {
                    if let Some(&(_, old)) = self.touched.get(k) {
                        if v.seq() > old.seq() {
                            bytes = bytes - slot_bytes(old) + slot_bytes(v);
                        }
                    }
                }
                Err(_) => {
                    slots += 1;
                    bytes += slot_bytes(v);
                }
            }
        }
        (slots, bytes)
    }

    /// The bytes of `e` as the next run: its step, its count, a whole
    /// batch's index and its records.
    fn run_len(&self, e: &Run) -> u64 {
        let index = step(&mut { self.before }, e).map_or(0, vlen);
        vlen(time_step(self.last_time, e.time())) + vlen(e.count().into()) + index + e.records_len()
    }

    /// Its length with `e` as its next run.
    pub(crate) fn len_with(&self, e: &Run) -> u64 {
        let (slots, bytes) = self.merged(e);
        u64::from(MESSAGE_HEAD)
            + vlen(self.sub)
            + vlen(slots)
            + bytes
            + vlen(self.runs + 1)
            + self.run_bytes
            + self.run_len(e)
    }

    /// Adds `e` as its next run.
    pub(crate) fn add(&mut self, e: &Run) {
        self.touched_bytes = self.merged(e).1;
        self.run_bytes += self.run_len(e);
        step(&mut self.before, e);
        for &Touched { slot, seq, .. } in e.touched() {
            let Ok(v) = Version::new(EPOCH, seq) else { continue };
            match self.touched.binary_search_by_key(&slot, |&(s, _)| s) {
                Ok(k) => {
                    if let Some(old) = self.touched.get_mut(k) {
                        old.1 = old.1.max(v);
                    }
                }
                Err(k) => self.touched.insert(k, (slot, v)),
            }
        }
        self.last_time = Some(self.last_time.map_or(e.time(), |last| last.max(e.time())));
        self.runs += 1;
    }
}

/// Whether a record is a system record (kind 4), which a log's batch takes
/// and no reader sees.
pub(crate) fn is_system(rec: &Record<'_>) -> bool {
    matches!(rec.body, Body::Skipped { kind: KIND_SYSTEM })
}

/// A record's slot, from the log's bytes: the partition's, hashed, for a
/// change or an outcome; field 11's for a bare mark. A kind a reader may
/// skip names none that slice 1 reads.
pub(crate) fn slot_of(rec: &Record<'_>, mask: u16) -> Option<u16> {
    match rec.body {
        Body::Change { change, .. } => Some(change.slot(mask)),
        Body::Outcome { row, .. } => row.slot(mask),
        Body::Mark { slot, .. } => Some(slot),
        Body::Skipped { .. } => None,
    }
}
