//! A row's end and its expiry (`writer-time.4`, `.5`; since slice 4's A3;
//! spec/SURFACE.md 5.13 picks 1, 2 and 4 to 6).
//!
//! **Where an end sits.** A row's end is a time in writer time, past
//! which the leader removes the row. Each copy keeps it with the row: a
//! place's word 4 says whether the row has one as applied (bit 61) and at
//! the log end (bit 62), and the ends themselves sit in [`Expiry`]'s side
//! table by the row's place, an entry only while one of the two bits is
//! set. A key judged with no place yet keeps its log-end end in a second
//! side table by its overlay id, and the place it leaves for takes it; the
//! overlay's own rows hold no end, so they keep their size. So a row with
//! no end costs no byte, and a group whose rows have none holds no table
//! byte.
//!
//! **The apply** sets the applied end from a whole-row record's field 12,
//! clears it on a whole-row record without one and on any whole remove
//! (an expiry among them), and keeps it on a field record. Where the log
//! end is not past the record, the log-end end follows it, as a place's
//! other log-end facts do (`apply.rs`).
//!
//! **The judge** moves the log-end end (`judge.rs`): a whole-row set with
//! a ttl, a whole-row op with one and a touch set it to W + ttl; a
//! whole-row set or op without one, and a whole remove, clear it; a field
//! write keeps it. W is the writer time of the leader's last seal in its
//! term, an empty batch's seal included, and never goes back in the term
//! ([`Expiry::now`]); before the term's first seal there is none, and
//! what needs it is refused `retry`.
//!
//! **The leader's table of ends ordered by time** is a binary heap of
//! (end, row) pairs with lazy removal: a moved or dropped end leaves its
//! pair, and a pair popped whose row's log-end end is no longer that end
//! is skipped. It is made again from the live ends alone once its pairs
//! pass twice the live ends plus [`SLACK`]. It is built at a gain, from
//! the ends the applied rows and the tail's fold leave at the log end,
//! built again after a drop, and dropped at a loss (`lead.rs`). A key in
//! the overlay is a pair too, its overlay id past [`IN_OVERLAY`], so ties
//! go to places first, by row number.
//!
//! **The seal** (`batch.rs`) first stamps the time T as now (W becomes T),
//! then makes an expiry record (kind 3, reason `ttl`) for each row whose
//! end is below T, in order of their ends, while each fits what is left
//! of the batch (`links.4`): the rest wait for the next seal. Each is in
//! the slot leader's own stream, its number and floor the record's slot
//! sequence (`stream-numbers.12`'s form), and makes no answer.

use alloc::collections::{BTreeMap, BinaryHeap};
use alloc::vec::Vec;
use core::cmp::Reverse;

use rule::rule;
use wire::num::{len64, Reader};
use wire::record::{Numbers, Reason};

use crate::batch::{Fit, Put, RECORD_MOST};
use crate::chunks::Chunks;
use crate::end::may_hold;
use crate::group::Group;
use crate::hand::OWN;
use crate::judge::version_of;
use crate::place::Place;
use crate::streams::{Kept, Side};
use crate::tail::{Bytes, Kind, Row, Spot};

/// A heap pair's second half for a key in the overlay: its id past this
/// bit. A place's is its row number, below it.
const IN_OVERLAY: u64 = 1 << 32;

/// The pairs the heap may hold past twice the live ends before it is made
/// again from them (spec/SURFACE.md 5.13 pick 5).
const SLACK: u64 = 64;

/// The answer an expiry keeps in its stream: done, with no answer sent.
const DONE: u8 = 0;

/// A group's ends: the side table every copy keeps, and the leader's heap.
#[derive(Debug, Default)]
pub(crate) struct Expiry {
    /// By the row's place: its end applied and at the log end, 0 for none,
    /// an entry only while the place's bit 61 or 62 is set.
    table: BTreeMap<u32, (u64, u64)>,
    /// By a key's overlay id: its end at the log end, an entry only while
    /// it has one. Cleared with the overlay ([`Expiry::clear_overlay`]).
    overlay: BTreeMap<u32, u64>,
    /// The leader's (end, row) pairs, the earliest first; a key in the
    /// overlay as its id past [`IN_OVERLAY`].
    heap: BinaryHeap<Reverse<(u64, u64)>>,
    /// The ends at the log end the heap names: places with bit 62 and keys
    /// in the overlay with an end. Counted while [`Expiry::built`].
    live: u64,
    /// Whether the heap is kept: from a gain to a loss.
    built: bool,
    /// Whether Node is owed this group's earliest end as its wake: set when
    /// an end goes below every end the heap holds, when the heap is built,
    /// and by Node when the group's wake passes ([`Expiry::take_wake`];
    /// spec/SURFACE.md 5.13, "Found on v5"). A plain write never sets it,
    /// and it sits in the struct's spare room, so its size is as before.
    owes: bool,
    /// W: the largest writer time of the leader's seals in its term, the
    /// seal of an empty batch included; none before the term's first seal.
    pub(crate) now: Option<u64>,
    /// Room for an expired row's key, and for a place's key unpacked.
    key: Vec<u8>,
    room: Vec<u8>,
}

impl Expiry {
    /// The place `r`'s ends, applied and at the log end, 0 for none.
    pub(crate) fn of(&self, c: &Chunks, r: u32) -> (u64, u64) {
        self.of_place(c.place(r), r)
    }

    /// [`Expiry::of`] on the place `p`, row number `r`, already found.
    fn of_place(&self, p: &Place, r: u32) -> (u64, u64) {
        if !p.ends() {
            return (0, 0);
        }
        let (a, e) = self.table.get(&r).copied().unwrap_or_default();
        (if p.ends_applied() { a } else { 0 }, if p.ends_at_end() { e } else { 0 })
    }

    /// The place `r`'s end at the log end, 0 for none: one read of its
    /// word 4 when it has none.
    pub(crate) fn at_end(&self, c: &Chunks, r: u32) -> u64 {
        if c.place(r).ends_at_end() {
            self.table.get(&r).map_or(0, |e| e.1)
        } else {
            0
        }
    }

    /// The overlay key `id`'s end at the log end, 0 for none: one test
    /// while no key in the overlay has one.
    #[inline]
    pub(crate) fn ending(&self, id: u32) -> u64 {
        if self.overlay.is_empty() {
            0
        } else {
            self.overlay_end(id)
        }
    }

    #[cold]
    fn overlay_end(&self, id: u32) -> u64 {
        self.overlay.get(&id).copied().unwrap_or(0)
    }

    /// Writes the place `r`'s ends, `(applied, log end)`, 0 for none: its
    /// two bits, its table entry, and on the leader the live count and a
    /// pair for a new log-end end.
    pub(crate) fn put(&mut self, c: &mut Chunks, r: u32, ends: (u64, u64)) {
        self.put_place(c.place_mut(r), r, ends);
    }

    /// [`Expiry::put`] on the place `p`, row number `r`, already found.
    fn put_place(&mut self, p: &mut Place, r: u32, (a, e): (u64, u64)) {
        let was = if p.ends_at_end() { self.table.get(&r).map_or(0, |x| x.1) } else { 0 };
        p.set_ends_applied(a != 0);
        p.set_ends_at_end(e != 0);
        if a == 0 && e == 0 {
            self.table.remove(&r);
        } else {
            self.table.insert(r, (a, e));
        }
        self.moved(was, e, u64::from(r));
    }

    /// Sets the overlay key `id`'s end at the log end, 0 for none.
    pub(crate) fn put_overlay(&mut self, id: u32, e: u64) {
        let was = if e == 0 { self.overlay.remove(&id) } else { self.overlay.insert(id, e) };
        self.moved(was.unwrap_or(0), e, IN_OVERLAY | u64::from(id));
    }

    /// The overlay is dropped (`lead.rs`): its keys' ends go with it.
    pub(crate) fn clear_overlay(&mut self) {
        self.overlay.clear();
    }

    /// A log-end end moved from `was` to `now` for `who`: on the leader,
    /// the live count, and a pair for a new end, the heap made again from
    /// the live ends once it passes its bound.
    fn moved(&mut self, was: u64, now: u64, who: u64) {
        if !self.built || was == now {
            return;
        }
        if was != 0 {
            self.live = self.live.saturating_sub(1);
        }
        if now == 0 {
            return;
        }
        self.live += 1;
        // Below every end the heap holds: Node's wake must come sooner.
        self.owes |= self.heap.peek().is_none_or(|&Reverse((e, _))| now < e);
        self.heap.push(Reverse((now, who)));
        if len64(self.heap.as_slice()) > 2 * self.live + SLACK {
            self.remake();
        }
    }

    /// Makes the heap again from the live ends alone: each place's end at
    /// the log end, then each overlay key's.
    fn remake(&mut self) {
        let mut pairs = core::mem::take(&mut self.heap).into_vec();
        pairs.clear();
        for (&r, &(_, e)) in &self.table {
            if e != 0 {
                pairs.push(Reverse((e, u64::from(r))));
            }
        }
        for (&id, &e) in &self.overlay {
            pairs.push(Reverse((e, IN_OVERLAY | u64::from(id))));
        }
        self.live = len64(&pairs);
        self.heap = BinaryHeap::from(pairs);
    }

    /// The heap is built, at a gain or after a drop, from the ends at the
    /// log end.
    pub(crate) fn build(&mut self) {
        self.built = true;
        self.owes = true;
        self.remake();
    }

    /// A drop's rebuild starts: the heap is not kept until [`Expiry::build`]
    /// makes it again, and W stays, since the term does.
    pub(crate) fn pause(&mut self) {
        self.built = false;
    }

    /// A loss: the heap goes, its room given back, and W with it.
    pub(crate) fn drop_heap(&mut self) {
        self.built = false;
        self.heap = BinaryHeap::new();
        self.live = 0;
        self.now = None;
    }

    /// The earliest end in the heap, which may be a pair left by an end
    /// that moved. None on a copy that does not lead, whose heap is not
    /// kept.
    #[inline]
    pub(crate) fn next(&self) -> Option<u64> {
        self.heap.peek().map(|&Reverse((end, _))| end)
    }

    /// Whether Node is owed the group's earliest end as its wake.
    #[inline]
    pub(crate) fn owes(&self) -> bool {
        self.owes
    }

    /// Node takes what it is owed: the earliest end, its new wake, if any.
    pub(crate) fn take_wake(&mut self) -> Option<u64> {
        self.owes = false;
        self.next()
    }

    /// The group's wake passed (`Node::woken`): its next seal owes Node the
    /// earliest end it leaves.
    pub(crate) fn owe_wake(&mut self) {
        self.owes = true;
    }

    /// The earliest end in the heap, its pair, if it is below `now`.
    pub(crate) fn due(&self, now: u64) -> Option<(u64, u64)> {
        let &Reverse((end, who)) = self.heap.peek()?;
        // Each row whose end is below now goes, and one whose end is now
        // stays. Off, none goes.
        rule!("writer-time.4", end < now, off = false).then_some((end, who))
    }

    /// The place `r`'s log end goes back to its applied end (a loss's and
    /// a drop's reset, `lead.rs`).
    pub(crate) fn reset(&mut self, c: &mut Chunks, r: u32) {
        let p = c.place_mut(r);
        if !p.ends() {
            return;
        }
        let a = if p.ends_applied() { self.table.get(&r).map_or(0, |x| x.0) } else { 0 };
        p.set_ends_at_end(a != 0);
        if a == 0 {
            self.table.remove(&r);
        } else {
            self.table.insert(r, (a, a));
        }
    }

    /// The pairs in the heap, the two side tables' entries and the live
    /// ends, for the tests.
    pub(crate) fn held(&self) -> (u64, u64, u64) {
        let entries = self.table.len().saturating_add(self.overlay.len());
        (len64(self.heap.as_slice()), u64::try_from(entries).unwrap_or(u64::MAX), self.live)
    }

    /// The apply's half (`apply.rs`), on the place `r` a record changed:
    /// `whole` a whole-row record, `end` its field 12, 0 for none (a whole
    /// remove has none), and `met` whether the log end is not past the
    /// record. The applied end follows a whole-row record and stays on a
    /// field record; the log-end end follows the applied one where `met`,
    /// else stays.
    ///
    /// The apply hands it the place it holds, `p`, so that it finds the
    /// place once: this and the two below are its only calls on an end,
    /// each cold.
    #[cold]
    pub(crate) fn applied(&mut self, p: &mut Place, r: u32, whole: bool, end: u64, met: bool) {
        let (a, e) = self.of_place(p, r);
        let a = if whole { end } else { a };
        self.put_place(p, r, (a, if met { a } else { e }));
    }

    /// The new place `p`, row number `r`, made by a whole-row set whose
    /// end is `end`, not 0: its end applied and at the log end.
    #[cold]
    pub(crate) fn made(&mut self, p: &mut Place, r: u32, end: u64) {
        self.put_place(p, r, (end, end));
    }

    /// A key leaves the overlay `o`'s id `id` for the new place `r`, made
    /// by a whole-row set whose end is `end`, 0 for none: the place's
    /// log-end end is the overlay key's, which leaves the overlay.
    #[cold]
    pub(crate) fn moved_in(&mut self, p: &mut Place, r: u32, end: u64, id: u32) {
        let e = self.overlay.remove(&id).unwrap_or(0);
        // Its end leaves the overlay key, which is no longer live, so the
        // place's is counted below as a new one.
        if e != 0 && self.built {
            self.live = self.live.saturating_sub(1);
        }
        self.put_place(p, r, (end, e));
    }
}

impl Group {
    /// The expiries of a seal at time `now` (`writer-time.4`, `.5`; the
    /// module's "The seal"): each row whose end is below `now` goes, the
    /// earliest first, while its record fits what is left of the open
    /// batch.
    #[cold]
    pub(crate) fn expire(&mut self, c: &mut Chunks, now: u64) {
        let mask = u16::try_from(self.opts.slots - 1).expect("kernel: at most 65,536 slots");
        let mut key = core::mem::take(&mut self.expiry.key);
        while let Some((end, who)) = self.expiry.due(now) {
            // The pair's row, if its end at the log end is still this one.
            let spot = if who < IN_OVERLAY {
                let r = u32::try_from(who).expect("kernel: a place's row number is a u32");
                let p = c.place(r);
                let live = p.here_at_end() && self.expiry.at_end(c, r) == end;
                key.clear();
                if live {
                    key.extend_from_slice(p.key(&self.big, &mut self.expiry.room));
                }
                live.then_some(Spot::Row(r))
            } else {
                let id = u32::try_from(who & !IN_OVERLAY).expect("kernel: an overlay id is below 2^31");
                // An overlay key holds an end only while it is in the
                // overlay; a key there at the log end gives its bytes.
                key.clear();
                let there = if self.expiry.ending(id) == end { self.overlay.there_key(id) } else { None };
                if let Some(k) = there {
                    key.extend_from_slice(k);
                }
                there.map(|_| Spot::Overlay(id))
            };
            let Some(spot) = spot else {
                self.expiry.heap.pop();
                continue;
            };
            // `links.4`: what does not fit waits for the next seal.
            if self.fit(RECORD_MOST + len64(&key)) != Fit::Fits {
                break;
            }
            self.expiry.heap.pop();
            self.expire_one(c, spot, &key, mask);
        }
        self.expiry.key = key;
    }

    /// One expiry: the record, the row's log end a whole remove's, its end
    /// cleared, its stream noted, and its tail row, with no answer.
    fn expire_one(&mut self, c: &mut Chunks, spot: Spot, key: &[u8], mask: u16) {
        let Ok(steps) = Reader::new(key).steps() else { panic!("kernel: a row's key reads as steps") };
        let slot = steps.slot(mask).unwrap_or_default();
        // The record, in the slot leader's own stream, numbered by its
        // slot sequence. Off, no record: the end is dropped at the log end
        // alone, and the row stays on every copy.
        let s = self.seq.end(slot) + 1;
        let n = Numbers { stream: OWN, number: s, floor: s };
        let body = Put::Expiry(key, Reason::Ttl);
        let written = rule!("writer-time.5", Some(self.open.put(&mut self.seq, slot, &n, body)), off = None);
        // Its end goes at the log end, with the record or without it.
        if let Spot::Row(r) = spot {
            let (a, _) = self.expiry.of(c, r);
            self.expiry.put(c, r, (a, 0));
        } else if let Spot::Overlay(id) = spot {
            self.expiry.put_overlay(id, 0);
        }
        let Some(w) = written else { return };
        let v = version_of(w.seq);
        match spot {
            Spot::Row(r) => {
                let p = c.place_mut(r);
                let settled = p.end() == p.applied();
                let bytes = may_hold(p.bytes_applied(), p.bytes_pending(), settled, false);
                p.set_end(v, false);
                p.set_bytes_pending(bytes);
            }
            Spot::Overlay(id) => self.overlay.expired(id, v),
            Spot::None => {}
        }
        let sid = self.streams.find(slot, OWN);
        let kept = Kept::new(s, DONE, false, Some(v), None, self.tail.open_mark());
        self.streams.note(sid, Side::End, s, kept, true);
        self.tail.push_quiet(Row {
            seq: w.seq,
            number: s,
            floor: s,
            sid,
            slot,
            kind: Kind::Remove,
            spot,
            path: w.path,
            value: Bytes::default(),
            version: v,
            reply: None,
        });
    }
}
