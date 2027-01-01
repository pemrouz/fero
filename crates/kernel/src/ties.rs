//! Rows tied to a session (`presence-rows.4`, `.6`; spec/SURFACE.md 5.17;
//! DESIGN 2.5, "Rows tied to a session").
//!
//! **Where a tie sits.** A row's tie is the stream of the whole-row write
//! that tied it, a session's id, so a record holds it as a flag, its more
//! flags' bit 1, with no field. Each copy keeps it with the row, in the
//! two layers of a side table by place (`side.rs`), as the ends are: a
//! place's word 4 bit 63 says the row has a tie in either layer. A key
//! judged with no place yet keeps its log-end tie by its overlay id. The
//! table's hook is an index by session of each row tied at the log end,
//! for the removes. So an untied row costs no byte, and a plain write
//! reads only the bit it reads for an end, in the same test.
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
//! the stream the row is tied to at the log end, whose record carries
//! bit 1. A batch or a step's question put back undoes its ties, last first
//! (`whole.rs`); a loss or a drop sets each back to its applied tie, and a
//! gain folds the tail in (`lead.rs`).
//!
//! **The removes** (`presence-rows.6`). A lapse fed to the leader's copy
//! queues its session when a row is tied to it at the log end, and a gain
//! and a drop's rebuild queue each fed session that has one. At each
//! seal, after the ends' expiries, the leader logs an expiry of each row
//! tied to the queue's first session, reason 4 `session`, while each fits
//! what is left of the batch (`links.4`): the rest wait for the next seal.
//! Each is a ttl's expiry in all but its reason ([`Group::expire_one`]).
//! A group that takes no write still seals while the queue holds a
//! session, with no wake: each way a session comes to wait is a step Node
//! notes, and Node seals the groups a step notes at its end. Node notes
//! the group whose leader a lapse fed queued its session (`Node::feed`,
//! `sessions.rs`), and every fact it steps a group through, so a gain's
//! and a drop's rebuild (`Gained`, `Dropped`) and the `Appended` of a
//! batch a seal filled before the queue was empty. A follower queues
//! nothing.

use alloc::collections::{BTreeSet, VecDeque};
use alloc::vec::Vec;

use rule::rule;
use wire::num::len64;
use wire::record::Reason;

use crate::batch::{Fit, RECORD_MOST};
use crate::chunks::Chunks;
use crate::group::Group;
use crate::place::Place;
use crate::side::{Hook, Side, IN_OVERLAY};
use crate::tail::Spot;
use crate::whole::Fact;

/// A group's ties: the side table every copy keeps (`side.rs`), and its
/// hook, the index by session.
pub(crate) type Ties = Side<Sessions>;

/// The ties' hook: the index by session, and the leader's queue of
/// sessions whose rows go.
#[derive(Debug, Default)]
pub(crate) struct Sessions {
    /// Each row tied at the log end, as its session and the row: a
    /// place's row number or a key in the overlay's id past
    /// [`IN_OVERLAY`]. One set of pairs, so a session's rows are a range
    /// of it and a move is one remove and one insert.
    by: BTreeSet<(u64, u64)>,
    /// On the leader's copy: the fed sessions with rows tied at the log
    /// end, the first fed first.
    queue: VecDeque<u64>,
    /// Room for a row's key, and for a place's key unpacked.
    key: Vec<u8>,
    room: Vec<u8>,
}

impl Hook for Sessions {
    type V = u64;

    fn has(p: &Place) -> bool {
        p.tied()
    }

    fn at_end(p: &Place) -> bool {
        p.tied()
    }

    /// One bit for both layers: it cannot say the applied one has none.
    fn none_applied(p: &Place) -> bool {
        !p.tied()
    }

    fn mark(p: &mut Place, a: bool, e: bool) {
        p.set_tied(a || e);
    }

    /// The index: `who` leaves its session `was` and joins `now`.
    fn moved(&mut self, was: u64, now: u64, who: u64, _: u64) -> bool {
        if was == now {
            return false;
        }
        if was != 0 {
            self.by.remove(&(was, who));
        }
        if now != 0 {
            self.by.insert((now, who));
        }
        false
    }

    /// The index is kept as each tie moves, so it is never made again.
    fn again(&mut self, _: impl Iterator<Item = (u64, u64)>, _: impl Iterator<Item = (u64, u64)>, _: u64) {}
}

impl Sessions {
    /// The first row tied to `session` at the log end, by its name in the
    /// index.
    fn first(&self, session: u64) -> Option<u64> {
        self.by.range((session, 0)..).next().filter(|&&(s, _)| s == session).map(|&(_, who)| who)
    }

    /// The first session past `after` with a row tied at the log end.
    fn next(&self, after: u64) -> Option<u64> {
        self.by.range((after.checked_add(1)?, 0)..).next().map(|&(s, _)| s)
    }
}

impl Ties {
    /// Queues `session`, a lapse newly fed, if a row is tied to it at the
    /// log end. A session is fed once, so it is queued once.
    fn feed(&mut self, session: u64) {
        let h = &mut self.hook;
        if h.first(session).is_some() {
            h.queue.push_back(session);
        }
    }

    /// Whether a session waits for its rows to go.
    #[inline]
    pub(crate) fn waiting(&self) -> bool {
        !self.hook.queue.is_empty()
    }

    /// The queue goes: a loss.
    pub(crate) fn drop_queue(&mut self) {
        self.hook.queue = VecDeque::new();
    }

    /// The places tied in either layer, the overlay table's entries, the
    /// rows the index holds and the sessions queued, for the tests.
    pub(crate) fn held(&self) -> [u64; 4] {
        let n = |x| u64::try_from(x).unwrap_or(u64::MAX);
        let rows = n(self.hook.by.len());
        let (places, _, overlay) = self.entries();
        [places, overlay, rows, n(self.hook.queue.len())]
    }
}

impl Group {
    /// The row at `spot`'s tie at the log end, 0 for none: what a touch of
    /// it keeps when it is the touch's own stream (5.17 pick 1).
    #[cold]
    pub(crate) fn tie_at(&self, c: &Chunks, spot: Spot) -> u64 {
        match spot {
            Spot::Row(r) => self.ties.at_end(c, r),
            Spot::Overlay(o) => self.ties.ending(o),
            Spot::None => 0,
        }
    }

    /// The judge's half: the row at `spot`'s tie at the log end moves to
    /// `tie`, 0 for none, and with `B` what it was is written down first,
    /// so a batch put back puts it back (`writer-judging.6`).
    #[cold]
    pub(crate) fn tie_moved<const B: bool>(&mut self, c: &mut Chunks, spot: Spot, tie: u64) {
        // One find: the table gives back what it held.
        let was = match spot {
            Spot::Row(r) => self.ties.put_end(c, r, tie),
            Spot::Overlay(o) => self.ties.put_overlay(o, tie),
            Spot::None => return,
        };
        if B && was != tie {
            self.whole.facts.push(Fact::Tie { spot, tie: was });
        }
    }

    /// `#sessions` committed `session`'s lapse (`Input::Lapsed`): every
    /// copy keeps it (`lapse.rs`), and the leader's queues it when a row is
    /// tied to it at the log end. Node notes the group then, so the step's
    /// end seals it (the module's "The removes").
    pub(crate) fn lapse_fed(&mut self, session: u64) {
        self.shifts += 1;
        if self.lapses.feed(session) && self.term.is_some() {
            self.ties.feed(session);
        }
    }

    /// A gain, or a drop's rebuild: each fed session with a row tied at
    /// the log end is queued, rising, as the fed set holds them. It walks
    /// the sessions the index holds, not every session ever fed.
    pub(crate) fn queue_ties(&mut self) {
        let Group { ties, lapses, .. } = self;
        let h = &mut ties.hook;
        h.queue.clear();
        let mut at = h.by.first().map(|&(s, _)| s);
        while let Some(session) = at {
            if lapses.is_fed(session) {
                h.queue.push_back(session);
            }
            at = h.next(session);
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
        let mut key = core::mem::take(&mut self.ties.hook.key);
        while let Some(&session) = self.ties.hook.queue.front() {
            let Some(who) = self.ties.hook.first(session) else {
                self.ties.hook.queue.pop_front();
                continue;
            };
            key.clear();
            let (spot, tie) = if who < IN_OVERLAY {
                let r = u32::try_from(who).expect("kernel: a place's row number is a u32");
                let p = c.place(r);
                if p.here_at_end() {
                    key.extend_from_slice(p.key(&self.big, &mut self.ties.hook.room));
                }
                (Spot::Row(r), self.ties.at_end(c, r))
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
        self.ties.hook.key = key;
    }
}
