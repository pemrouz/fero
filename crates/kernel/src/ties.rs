//! Rows tied to a session (`presence-rows.4`, `.6`; spec/SURFACE.md 5.17;
//! DESIGN 2.5, "Rows tied to a session").
//!
//! **Where a tie sits.** A row's tie is the stream of the whole-row write
//! that tied it, a session's id, so a record holds it as a flag, its more
//! flags' bit 1, with no field. Each copy keeps it with the row, in two
//! layers as the ends are (`expiry.rs`): applied, and at the log end. A
//! place's word 4 bit 63 says the row has a tie in either layer, and the
//! ties sit in [`Ties`]'s side table by the row's place, an entry only
//! while the bit is set. A key judged with no place yet keeps its log-end
//! tie in a second table by its overlay id, which the place it leaves for
//! takes. An index by session holds each row tied at the log end, for the
//! removes. So an untied row costs no byte, and a plain write reads only
//! the bit it reads for an end, in the same test.
//!
//! **The apply** ties the applied layer to a whole-row record's stream
//! when the record has bit 1, unties it on a whole-row record without it
//! and on any whole remove (an expiry among them), and keeps it on a
//! field record. Where the log end is not past the record, the log-end
//! tie follows it (`apply.rs`), as an end does.
//!
//! **The judge** moves the log-end tie (`judge.rs`): a whole-row set or op
//! with bit 1 ties its row to its stream, one without unties it, and so
//! does a whole remove; a field write keeps it, and so does a touch from
//! the stream the row is tied to at the log end, whose record carries bit 1. A batch or a whole hand-in
//! put back undoes its ties, last first (`whole.rs`); a loss or a drop
//! sets each back to its applied tie, and a gain folds the tail in
//! (`lead.rs`).
//!
//! **The removes** (`presence-rows.6`). A lapse fed to the leader's copy
//! queues its session when a row is tied to it at the log end, and a gain
//! and a drop's rebuild queue each fed session that has one. At each
//! seal, after the ends' expiries, the leader logs an expiry of each row
//! tied to the queue's first session, reason 4 `session`, while each fits
//! what is left of the batch (`links.4`): the rest wait for the next seal.
//! Each is a ttl's expiry in all but its reason ([`Group::expire_one`]).
//! While the queue holds a session, the group owes Node a wake at once,
//! so a group that takes no write still seals. A follower queues nothing.

use alloc::collections::{BTreeMap, BTreeSet, VecDeque};
use alloc::vec::Vec;

use rule::rule;
use wire::num::len64;
use wire::record::Reason;

use crate::batch::{Fit, RECORD_MOST};
use crate::chunks::Chunks;
use crate::expiry::IN_OVERLAY;
use crate::group::Group;
use crate::place::Place;
use crate::tail::Spot;
use crate::whole::Fact;

/// A group's ties: the side tables every copy keeps, the index by
/// session, and the leader's queue of sessions whose rows go.
#[derive(Debug, Default)]
pub(crate) struct Ties {
    /// By the row's place: its tie applied and at the log end, 0 for none,
    /// an entry only while the place's bit 63 is set.
    table: BTreeMap<u32, (u64, u64)>,
    /// By a key's overlay id: its tie at the log end, an entry only while
    /// it has one. Cleared with the overlay ([`Ties::clear_overlay`]).
    overlay: BTreeMap<u32, u64>,
    /// By session: each row tied to it at the log end, a place's row
    /// number or a key in the overlay's id past [`IN_OVERLAY`].
    by: BTreeMap<u64, BTreeSet<u64>>,
    /// On the leader's copy: the fed sessions with rows tied at the log
    /// end, the first fed first.
    queue: VecDeque<u64>,
    /// Room for a row's key, and for a place's key unpacked.
    key: Vec<u8>,
    room: Vec<u8>,
}

impl Ties {
    /// The place `r`'s ties, applied and at the log end, 0 for none.
    pub(crate) fn of(&self, c: &Chunks, r: u32) -> (u64, u64) {
        self.of_place(c.place(r), r)
    }

    fn of_place(&self, p: &Place, r: u32) -> (u64, u64) {
        if !p.tied() {
            return (0, 0);
        }
        self.table.get(&r).copied().unwrap_or_default()
    }

    /// Whether a key in the overlay has a tie at the log end.
    #[inline]
    pub(crate) fn in_overlay(&self) -> bool {
        !self.overlay.is_empty()
    }

    /// The overlay key `id`'s tie at the log end, 0 for none: one test
    /// while no key in the overlay has one.
    #[inline]
    pub(crate) fn ending(&self, id: u32) -> u64 {
        if self.overlay.is_empty() {
            0
        } else {
            self.overlay_tie(id)
        }
    }

    #[cold]
    fn overlay_tie(&self, id: u32) -> u64 {
        self.overlay.get(&id).copied().unwrap_or(0)
    }

    /// Writes the place `r`'s ties, `(applied, log end)`, 0 for none: its
    /// bit, its table entry and the index.
    pub(crate) fn put(&mut self, c: &mut Chunks, r: u32, ties: (u64, u64)) {
        self.put_place(c.place_mut(r), r, ties);
    }

    fn put_place(&mut self, p: &mut Place, r: u32, (a, e): (u64, u64)) {
        let (_, was) = self.of_place(p, r);
        p.set_tied(a != 0 || e != 0);
        if a == 0 && e == 0 {
            self.table.remove(&r);
        } else {
            self.table.insert(r, (a, e));
        }
        self.index(was, e, u64::from(r));
    }

    /// Sets the overlay key `id`'s tie at the log end, 0 for none.
    pub(crate) fn put_overlay(&mut self, id: u32, e: u64) {
        let was = if e == 0 { self.overlay.remove(&id) } else { self.overlay.insert(id, e) };
        self.index(was.unwrap_or(0), e, IN_OVERLAY | u64::from(id));
    }

    /// The overlay is dropped (`lead.rs`): its keys' ties go with it.
    pub(crate) fn clear_overlay(&mut self) {
        for (id, s) in core::mem::take(&mut self.overlay) {
            self.index(s, 0, IN_OVERLAY | u64::from(id));
        }
    }

    /// `who`'s tie at the log end moved from `was` to `now`.
    fn index(&mut self, was: u64, now: u64, who: u64) {
        if was == now {
            return;
        }
        if let Some(rows) = self.by.get_mut(&was) {
            rows.remove(&who);
            if rows.is_empty() {
                self.by.remove(&was);
            }
        }
        if now != 0 {
            self.by.entry(now).or_default().insert(who);
        }
    }

    /// The place `r`'s log-end tie goes back to its applied tie (a loss's
    /// and a drop's reset, `lead.rs`).
    pub(crate) fn reset(&mut self, c: &mut Chunks, r: u32) {
        let p = c.place_mut(r);
        let (a, _) = self.of_place(p, r);
        self.put_place(p, r, (a, a));
    }

    /// The apply's half (`apply.rs`), on the place `r` a record changed:
    /// `whole` a whole-row record, `tie` the session it ties its row to, 0
    /// for none, and `met` whether the log end is not past the record. The
    /// applied tie follows a whole-row record and stays on a field record;
    /// the log-end tie follows the applied one where `met`, else stays.
    #[cold]
    pub(crate) fn applied(&mut self, p: &mut Place, r: u32, whole: bool, tie: u64, met: bool) {
        let (a, e) = self.of_place(p, r);
        let a = if whole { tie } else { a };
        self.put_place(p, r, (a, if met { a } else { e }));
    }

    /// The new place `p`, row number `r`, made by a whole-row set that
    /// ties it to `tie`, not 0.
    #[cold]
    pub(crate) fn made(&mut self, p: &mut Place, r: u32, tie: u64) {
        self.put_place(p, r, (tie, tie));
    }

    /// A key leaves the overlay's id `id` for the new place `r`, made by a
    /// whole-row set that ties it to `tie`, 0 for none: the place's
    /// log-end tie is the overlay key's, which leaves the overlay.
    #[cold]
    pub(crate) fn moved_in(&mut self, p: &mut Place, r: u32, tie: u64, id: u32) {
        let e = self.overlay.remove(&id).unwrap_or(0);
        self.index(e, 0, IN_OVERLAY | u64::from(id));
        self.put_place(p, r, (tie, e));
    }

    /// Queues `session` if a row is tied to it at the log end: whether it
    /// was.
    fn feed(&mut self, session: u64) -> bool {
        let tied = self.by.contains_key(&session) && !self.queue.contains(&session);
        if tied {
            self.queue.push_back(session);
        }
        tied
    }

    /// Whether a session waits for its rows to go.
    #[inline]
    pub(crate) fn waiting(&self) -> bool {
        !self.queue.is_empty()
    }

    /// The queue goes: a loss.
    pub(crate) fn drop_queue(&mut self) {
        self.queue = VecDeque::new();
    }

    /// The table's and the overlay table's entries, the rows the index
    /// holds and the sessions queued, for the tests.
    pub(crate) fn held(&self) -> [u64; 4] {
        let n = |x| u64::try_from(x).unwrap_or(u64::MAX);
        let rows = self.by.values().map(|s| n(s.len())).sum();
        [n(self.table.len()), n(self.overlay.len()), rows, n(self.queue.len())]
    }
}

impl Group {
    /// The row at `spot`'s tie at the log end, 0 for none: what a touch of
    /// it keeps when it is the touch's own stream (5.17 pick 1).
    #[cold]
    pub(crate) fn tie_at(&self, c: &Chunks, spot: Spot) -> u64 {
        match spot {
            Spot::Row(r) => self.ties.of(c, r).1,
            Spot::Overlay(o) => self.ties.ending(o),
            Spot::None => 0,
        }
    }

    /// The judge's half: the row at `spot`'s tie at the log end moves to
    /// `tie`, 0 for none, and with `B` what it was is written down first,
    /// so a batch put back puts it back (`writer-judging.6`).
    #[cold]
    pub(crate) fn tie_moved<const B: bool>(&mut self, c: &mut Chunks, spot: Spot, tie: u64) {
        let (a, was) = match spot {
            Spot::Row(r) => self.ties.of(c, r),
            Spot::Overlay(o) => (0, self.ties.ending(o)),
            Spot::None => return,
        };
        if was == tie {
            return;
        }
        if B {
            self.whole.facts.push(Fact::Tie { spot, tie: was });
        }
        match spot {
            Spot::Row(r) => self.ties.put(c, r, (a, tie)),
            Spot::Overlay(o) => self.ties.put_overlay(o, tie),
            Spot::None => {}
        }
    }

    /// `#sessions` committed `session`'s lapse (`Input::Lapsed`): every
    /// copy keeps it (`lapse.rs`), and the leader's queues it when a row is
    /// tied to it at the log end, owing Node a wake at once.
    pub(crate) fn lapse_fed(&mut self, session: u64) {
        self.lapses.feed(session);
        if self.term.is_some() && self.ties.feed(session) {
            self.expiry.owe_wake();
        }
    }

    /// A gain, or a drop's rebuild: each fed session with a row tied at
    /// the log end is queued, as it was fed.
    pub(crate) fn queue_ties(&mut self) {
        let Group { ties, lapses, .. } = self;
        ties.queue.clear();
        for session in lapses.fed() {
            ties.feed(session);
        }
    }

    /// The removes of a seal (`presence-rows.6`; the module's "The
    /// removes"): each row tied to a queued session at the log end goes,
    /// the first session's first, while its expiry fits what is left of
    /// the open batch.
    #[cold]
    pub(crate) fn remove_tied(&mut self, c: &mut Chunks) {
        // Off, no row goes by its session's lapse.
        if !rule!("presence-rows.6", true, off = false) {
            self.ties.drop_queue();
            return;
        }
        let mask = self.opts.mask();
        let mut key = core::mem::take(&mut self.ties.key);
        while let Some(&session) = self.ties.queue.front() {
            let Some(who) = self.ties.by.get(&session).and_then(|rows| rows.first().copied()) else {
                self.ties.queue.pop_front();
                continue;
            };
            key.clear();
            let (spot, tie) = if who < IN_OVERLAY {
                let r = u32::try_from(who).expect("kernel: a place's row number is a u32");
                let p = c.place(r);
                if p.here_at_end() {
                    key.extend_from_slice(p.key(&self.big, &mut self.ties.room));
                }
                (Spot::Row(r), self.ties.of(c, r).1)
            } else {
                let id = u32::try_from(who & !IN_OVERLAY).expect("kernel: an overlay id is below 2^31");
                if let Some(k) = self.overlay.there_key(id) {
                    key.extend_from_slice(k);
                }
                (Spot::Overlay(id), self.ties.ending(id))
            };
            assert_eq!(tie, session, "kernel: the ties' index names a row not tied to its session at the log end");
            // A row tied at the log end is there, but with a rule off: its
            // tie alone goes.
            if key.is_empty() {
                self.tie_moved::<false>(c, spot, 0);
                continue;
            }
            // `links.4`: what does not fit waits for the next seal.
            if self.fit(RECORD_MOST + len64(&key)) != Fit::Fits {
                break;
            }
            self.expire_one(c, spot, &key, mask, Reason::Session);
        }
        self.ties.key = key;
        if self.ties.waiting() {
            self.expiry.owe_wake();
        }
    }
}
