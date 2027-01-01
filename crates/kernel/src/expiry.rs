//! A row's end and its expiry (`writer-time.4`, `.5`; spec/SURFACE.md 5.13
//! picks 1, 2 and 4 to 7).
//!
//! **Where an end sits.** A row's end is a time in writer time, past
//! which the leader removes the row, and its length is the ttl it came
//! from (V5-81). Each copy keeps both with the row, as one [`Ending`], in
//! the two layers of a side table by place (`side.rs`): a place's word 4
//! says whether the row has one as applied (bit 61) and at the log end
//! (bit 62). A key judged with no place yet keeps its log-end end by its
//! overlay id; the overlay's own rows hold no end, so they keep their
//! size. So a row with no end costs no byte, and a group whose rows have
//! none holds no table byte.
//!
//! **The apply** sets the applied end and length from a whole-row
//! record's fields 12 and 15, clears them on a whole-row record without
//! them and on any whole remove (an expiry among them), and keeps them on
//! a field record (`apply.rs`).
//!
//! **The judge** moves the log-end end (`judge.rs`): a whole-row set with
//! a ttl, a whole-row op with one and a touch with one set it to W + ttl,
//! the ttl its length; a touch with none sets it to W + the length at the
//! log end, which it keeps; a whole-row set or op without one, and a
//! whole remove, clear it; a field write keeps it. A length goes where
//! its end goes. W is the largest writer time of the leader's judged
//! steps and seals in its term ([`Ends::now`]), so it never goes back in
//! the term; before the first of them there is none, and what needs it is
//! refused `retry`.
//!
//! **The leader's table of ends ordered by time** is a binary heap of
//! (end, row) pairs with lazy removal: a moved or dropped end leaves its
//! pair, and a pair popped whose row's log-end end is no longer that end
//! is skipped. It is made again once its pairs pass twice the live ends
//! plus [`SLACK`], plus the ends applied but gone at the log end, whose
//! pairs a heap made again keeps, since no place is read to leave them
//! out (`side.rs`). It is built at a gain, from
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

use alloc::collections::BinaryHeap;
use alloc::vec::Vec;
use core::cmp::Reverse;

use rule::rule;
use wire::code::DONE;
use wire::num::{len64, Reader};
use wire::record::{Ending, Numbers, Reason};

use crate::batch::{Fit, Put, RECORD_MOST};
use crate::chunks::Chunks;
use crate::group::Group;
use crate::judge::version_of;
use crate::place::Place;
use crate::side::{Hook, Side, IN_OVERLAY};
use crate::streams::OWN;
use crate::streams::{Kept, Side as Layer};
use crate::tail::{Kind, Row, Spot};

/// The pairs the heap may hold past twice the live ends before it is made
/// again from them (spec/SURFACE.md 5.13 pick 5).
const SLACK: u64 = 64;

/// A group's ends: the side table every copy keeps (`side.rs`), and its
/// hook, the leader's heap.
pub(crate) type Expiry = Side<Ends>;

/// The ends' hook: the leader's heap of ends by time, W, and the room an
/// expiry's key is read into.
#[derive(Debug, Default)]
pub(crate) struct Ends {
    /// The leader's (end, row) pairs, the earliest first; a key in the
    /// overlay as its id past [`IN_OVERLAY`].
    heap: BinaryHeap<Reverse<(u64, u64)>>,
    /// The ends at the log end the heap names: places with bit 62 and keys
    /// in the overlay with an end. Counted while [`Ends::built`].
    live: u64,
    /// Whether the heap is kept: from a gain to a loss.
    built: bool,
    /// Whether Node is owed this group's earliest end as its wake: set when
    /// an end goes below every end the heap holds, when the heap is built,
    /// and by Node when the group's wake passes ([`Expiry::take_wake`];
    /// spec/SURFACE.md 5.13, "A quiet group"). A plain write never sets it,
    /// and it sits in the struct's spare room, so its size is as before.
    owes: bool,
    /// Whether the clock's readings are the time itself
    /// ([`Node::whole_clock`](crate::Node::whole_clock)), so an end stands
    /// a millisecond sooner.
    pub(crate) whole: bool,
    /// W: the largest writer time of the leader's judged steps and seals in
    /// its term, an empty batch's seal included; none before the first.
    pub(crate) now: Option<u64>,
    /// Room for an expired row's key, and for a place's key unpacked.
    key: Vec<u8>,
    room: Vec<u8>,
}

impl Hook for Ends {
    type V = Ending;

    fn has(p: &Place) -> bool {
        p.ends()
    }

    fn at_end(p: &Place) -> bool {
        p.ends_at_end()
    }

    fn none_applied(p: &Place) -> bool {
        !p.ends_applied()
    }

    fn mark(p: &mut Place, a: bool, e: bool) {
        p.set_ends_applied(a);
        p.set_ends_at_end(e);
    }

    /// On the leader, the live count, and a pair for a new end; the heap
    /// asks to be made again once it passes its bound: twice the live
    /// ends, plus the `stale` pairs a heap made again keeps ([`Hook::again`]),
    /// plus [`SLACK`]. So stale pairs, many as they may be until the apply
    /// catches up, never make it ask at each end. A length moved alone
    /// moves no pair.
    #[inline(always)]
    #[allow(clippy::inline_always)]
    fn moved(&mut self, was: Ending, now: Ending, who: u64, stale: u64) -> bool {
        let (was, now) = (was.end, now.end);
        if !self.built || was == now {
            return false;
        }
        if was != 0 {
            self.live = self.live.saturating_sub(1);
        }
        if now == 0 {
            return false;
        }
        self.live += 1;
        // Below every end the heap holds: Node's wake must come sooner.
        self.owes |= self.heap.peek().is_none_or(|&Reverse((e, _))| now < e);
        self.heap.push(Reverse((now, who)));
        len64(self.heap.as_slice()) > (2 * self.live).saturating_add(stale) + SLACK
    }

    /// The heap made again from the live ends: each place's applied end,
    /// by row number, then where the log end holds another a search among
    /// them puts it right, and each overlay key's. Only the pairs make the
    /// heap, not their order, so the second table's order does not reach
    /// it. The `stale` places with an end applied and none at the log end
    /// leave a pair each, which the seal passes over as any pair of an end
    /// moved since (`Group::expire`), and are not live.
    fn again(
        &mut self,
        applied: impl Iterator<Item = (u64, Ending)>,
        over: impl Iterator<Item = (u64, Ending)>,
        stale: u64,
    ) {
        let mut pairs = core::mem::take(&mut self.heap).into_vec();
        pairs.clear();
        pairs.extend(applied.map(|(who, e)| Reverse((e.end, who))));
        let placed = pairs.len();
        let mut gone = Vec::new();
        for (who, e) in over {
            let at = if who < IN_OVERLAY {
                pairs[..placed].binary_search_by_key(&who, |&Reverse((_, w))| w)
            } else {
                Err(0)
            };
            match at {
                Ok(i) if e.end == 0 => gone.push(i),
                Ok(i) => pairs[i] = Reverse((e.end, who)),
                Err(_) if e.end != 0 => pairs.push(Reverse((e.end, who))),
                Err(_) => {}
            }
        }
        // From the back, so each index still names its pair.
        gone.sort_unstable();
        for i in gone.into_iter().rev() {
            pairs.swap_remove(i);
        }
        self.live = len64(&pairs).saturating_sub(stale);
        self.heap = BinaryHeap::from(pairs);
    }
}

impl Expiry {
    /// The heap is built, at a gain or after a drop, from the ends at the
    /// log end.
    pub(crate) fn build(&mut self) {
        self.hook.built = true;
        self.hook.owes = true;
        self.again();
    }

    /// A drop's rebuild starts: the heap is not kept until [`Expiry::build`]
    /// makes it again, and W stays, since the term does.
    pub(crate) fn pause(&mut self) {
        self.hook.built = false;
    }

    /// A loss: the heap goes, its room given back, and W with it.
    pub(crate) fn drop_heap(&mut self) {
        let h = &mut self.hook;
        h.built = false;
        h.heap = BinaryHeap::new();
        h.live = 0;
        h.now = None;
    }

    /// The earliest end in the heap, which may be a pair left by an end
    /// that moved. None on a copy that does not lead, whose heap is not
    /// kept.
    #[inline]
    pub(crate) fn next(&self) -> Option<u64> {
        self.hook.heap.peek().map(|&Reverse((end, _))| end)
    }

    /// Whether Node is owed the group's earliest end as its wake.
    #[inline]
    pub(crate) fn owes(&self) -> bool {
        self.hook.owes
    }

    /// Node takes what it is owed: the earliest end, its new wake, if any.
    pub(crate) fn take_wake(&mut self) -> Option<u64> {
        self.hook.owes = false;
        self.next()
    }

    /// The group's wake passed (`Node::woken`): its next seal owes Node the
    /// earliest end it leaves.
    pub(crate) fn owe_wake(&mut self) {
        self.hook.owes = true;
    }

    /// The earliest end in the heap, its pair, if it is below `now`.
    pub(crate) fn due(&self, now: u64) -> Option<(u64, u64)> {
        let &Reverse((end, who)) = self.hook.heap.peek()?;
        // Each row whose end is below now goes, and one whose end is now
        // stays. Off, none goes.
        rule!("writer-time.4", end < now, off = false).then_some((end, who))
    }

    /// The pairs in the heap, the places and overlay keys with an end in
    /// either layer, and the live ends, for the tests.
    pub(crate) fn held(&self) -> (u64, u64, u64) {
        let (places, _, overlay) = self.entries();
        (len64(self.hook.heap.as_slice()), places.saturating_add(overlay), self.hook.live)
    }
}

impl Group {
    /// The expiries of a seal at time `now` (`writer-time.4`, `.5`; the
    /// module's "The seal"): each row whose end is below `now` goes, the
    /// earliest first, while its record fits what is left of the open
    /// batch.
    #[cold]
    pub(crate) fn expire(&mut self, c: &mut Chunks, now: u64) {
        let mask = self.opts.mask();
        let mut key = core::mem::take(&mut self.expiry.hook.key);
        while let Some((end, who)) = self.expiry.due(now) {
            // The pair's row, if its end at the log end is still this one.
            let spot = if who < IN_OVERLAY {
                let r = u32::try_from(who).expect("kernel: a place's row number is a u32");
                let p = c.place(r);
                let live = p.here_at_end() && self.expiry.at_end(c, r).end == end;
                key.clear();
                if live {
                    key.extend_from_slice(p.key(&self.big, &mut self.expiry.hook.room));
                }
                live.then_some(Spot::Row(r))
            } else {
                let id = u32::try_from(who & !IN_OVERLAY).expect("kernel: an overlay id is below 2^31");
                // An overlay key holds an end only while it is in the
                // overlay; a key there at the log end gives its bytes.
                key.clear();
                let there = if self.expiry.ending(id).end == end { self.overlay.there_key(id) } else { None };
                if let Some(k) = there {
                    key.extend_from_slice(k);
                }
                there.map(|_| Spot::Overlay(id))
            };
            let Some(spot) = spot else {
                self.expiry.hook.heap.pop();
                continue;
            };
            // `links.4`: what does not fit waits for the next seal.
            if self.fit(RECORD_MOST + len64(&key)) != Fit::Fits {
                break;
            }
            self.expiry.hook.heap.pop();
            self.expire_one(c, spot, &key, mask, Reason::Ttl);
        }
        self.expiry.hook.key = key;
    }

    /// One expiry, for `why`: the record, the row's log end a whole
    /// remove's, its end and its tie cleared (`ties.rs`), its stream noted,
    /// and its tail row, with no answer.
    pub(crate) fn expire_one(&mut self, c: &mut Chunks, spot: Spot, key: &[u8], mask: u16, why: Reason) {
        let Ok(steps) = Reader::new(key).steps() else { panic!("kernel: a row's key reads as steps") };
        let slot = steps.slot(mask).unwrap_or_default();
        // The record, in the slot leader's own stream, numbered by its
        // slot sequence. Off, no record: the end is dropped at the log end
        // alone, and the row stays on every copy.
        let s = self.seq.end(slot) + 1;
        let n = Numbers { stream: OWN, number: s, floor: s };
        let body = Put::Expiry(key, why);
        let written = rule!("writer-time.5", Some(self.open.put(&mut self.seq, slot, &n, body)), off = None);
        // Its end goes at the log end, with the record or without it.
        if let Spot::Row(r) = spot {
            self.expiry.put_end(c, r, Ending::NONE);
        } else if let Spot::Overlay(id) = spot {
            self.expiry.put_overlay(id, Ending::NONE);
        }
        self.tie_moved::<false>(c, spot, 0);
        let Some(w) = written else { return };
        let v = version_of(w.seq);
        match spot {
            Spot::Row(r) => c.place_mut(r).move_end(v, false, false),
            Spot::Overlay(id) => self.overlay.expired(id, v),
            Spot::None => {}
        }
        let sid = self.streams.find(slot, OWN);
        let kept = Kept::new(s, DONE, false, Some(v), None, self.tail.open_mark());
        self.streams.note(sid, Layer::End, s, kept, true);
        self.tail.push_silent(Row { spot, path: w.path, version: v, ..Row::new(w.seq, &n, sid, slot, Kind::Remove) });
    }
}
