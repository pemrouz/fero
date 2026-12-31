//! The log read below the ring (client DESIGN 2.10, F2's picks; V5-49
//! item 4).
//!
//! A log reader whose cursor is below the last change the ring dropped in
//! some slot needs entries the ring no longer holds. Flow gives
//! [`Effect::NeedLog`] with `to`, the log index of the ring's first entry
//! (one past the last index applied when the ring holds none, 0 when none
//! was), and Node feeds the group's committed entries below it from its log:
//! first [`crate::Input::LogFrom`], the log's first kept index and each
//! slot's last change below it, then each entry from that index up as
//! [`crate::Input::Past`], a few a step under [`crate::Dials::past_cap`].
//!
//! - **Expired**: a slot whose cursor (0 for a slot it leaves out) is
//!   below its last change under the cut ends the reader `expired`, with
//!   the cut's places. An outcome or a bare mark under the cut is no
//!   change, so a reader past the changes has missed nothing. A log that
//!   starts past `to` and names no place ends it too, with the last
//!   changes the ring dropped.
//! - **The feed** is read as the ring's entries are: none goes up before
//!   the first with a record past the cursor, and from it on each batch
//!   goes up whole, in index order, as [`Effect::Past`] (`subscribe.6`);
//!   an empty entry, Raft's own, goes nowhere. Each is read strictly, as
//!   Node's log gives no mark. An index below the next is a replay, and is
//!   passed over; one past it, or a `Past` before `LogFrom`, ends the
//!   reader `retry` (`subscribe.7`); a batch that does not read, or a
//!   `LogFrom` whose cut flow cannot read, ends it `retry` with
//!   [`Effect::Fault`], and the group is served on.
//! - **The join**: once every index below `to` is fed, the reader joins
//!   the ring at its first entry at or past `to`, as at F1 from there.
//!   While the feed goes on, a batch the ring drops raises `to` to the
//!   ring's new first entry, and flow gives `NeedLog` again, so the
//!   entries it dropped come the same way.
//! - **A later `LogFrom`**, which Node gives at each `NeedLog`, restates
//!   the log's start: at or below the feed's next index it changes
//!   nothing; past it, entries the reader has not had are gone, so a
//!   reader that has had a batch go up ends `expired`, and one that has
//!   not is checked as at the first.
//!
//! A `LogFrom` or a `Past` for a subscription not reading the log is
//! passed over, since Node may have read ahead of the feed's end.

use alloc::vec::Vec;

use rule::rule;
use wire::batch::read;
use wire::cursor::Place;
use wire::flow::{At, Places, EXPIRED, PARTITION};
use wire::{Refused, Version};

use crate::delta::{is_system, slot_of};
use crate::effect::{Ask, Cause, Effect, Effects};
use crate::part::partition_of;
use crate::{GroupNo, LinkId, Links, State, EPOCH};

/// A log reader's feed, while it reads below the ring.
#[derive(Debug)]
pub(crate) struct Feed {
    /// The log index the feed ends before: the ring's first entry's when
    /// it was asked for, raised as the ring drops batches.
    pub(crate) to: u64,
    /// The next index it takes; none before `LogFrom`.
    pub(crate) next: Option<u64>,
    /// Whether a batch has gone up: from then on, each one does.
    pub(crate) started: bool,
    /// The reader's cursor, each slot it names with its sequence, rising
    /// by slot; once a batch has gone up, the place it has reached.
    pub(crate) cursor: Vec<(u16, u64)>,
    /// The index it reads from, a remote reader's (`reader.rs`); 0 from
    /// the log's start, past its cursor.
    pub(crate) from: u64,
    /// A reader's from `'earliest'`: all that the log keeps.
    pub(crate) earliest: bool,
}

impl Feed {
    /// The cursor's sequence in `slot`, 0 for a slot it leaves out.
    pub(crate) fn at(&self, slot: u16) -> u64 {
        self.cursor.binary_search_by_key(&slot, |&(s, _)| s).ok().and_then(|k| self.cursor.get(k)).map_or(0, |c| c.1)
    }

    /// Once a batch has gone up, the cursor is the place it has reached:
    /// each slot a fed batch touched, raised to its last sequence there.
    pub(crate) fn raise(&mut self, slot: u16, seq: u64) {
        match self.cursor.binary_search_by_key(&slot, |&(s, _)| s) {
            Ok(k) => self.cursor.get_mut(k).into_iter().for_each(|c| c.1 = c.1.max(seq)),
            Err(k) => self.cursor.insert(k, (slot, seq)),
        }
    }
}

impl Links {
    /// A log reader below the ring: it waits for Node's feed of the log
    /// below the ring, and is a member of its group meanwhile, so
    /// a batch the ring drops moves its feed's end.
    pub(crate) fn need_log(
        &mut self,
        link: LinkId,
        sub: u64,
        no: GroupNo,
        cursor: wire::cursor::Slots<'_>,
        earliest: bool,
        fx: &mut Effects,
    ) {
        let Some(g) = self.groups.get_mut(&no) else { return };
        let Some(s) = self.subs.get_mut(&(link, sub)) else { return };
        let cursor = cursor.map(|(slot, v)| (slot, v.seq())).collect();
        let to = g.log_to();
        s.set(State::Log);
        s.feed = Some(Feed { to, next: None, started: false, cursor, from: 0, earliest });
        g.join((link, sub), s.part());
        fx.list.push(Effect::NeedLog { link, sub, group: no, to, ask: Ask::From(0) });
    }

    /// Node's `LogFrom`: the log's first kept index, and each slot's last
    /// change below it.
    pub(crate) fn log_from(
        &mut self,
        link: LinkId,
        sub: u64,
        first: u64,
        slots: &[u16],
        seqs: &[u64],
        fx: &mut Effects,
    ) {
        // A row's reader over a link reads its own slot alone (`log-reader.6`):
        // a cut of other slots alone takes nothing it reads.
        let Some(s) = self.subs.get(&(link, sub)) else { return };
        let own = (s.selector == PARTITION).then_some(s.key_slot);
        if self.seek_from(link, sub, first, slots.iter().any(|&c| own.is_none_or(|o| o == c)), fx) {
            return;
        }
        let Some(s) = self.subs.get_mut(&(link, sub)) else { return };
        let no = s.group;
        let (State::Log, Some(f)) = (s.state, s.feed.as_mut()) else { return };
        // A feed from an index is fed from it, or the log no longer holds
        // it.
        if f.from > 0 && f.next.is_none() {
            if first > f.from {
                return self.log_expired(link, sub, first, &[], fx);
            }
            f.next = Some(first);
        }
        // The cut's places, each one a version can name, one for each
        // slot; else flow cannot read them, and the reader ends `retry`.
        let at = |(&slot, &seq): (&u16, &u64)| Version::new(EPOCH, seq).map(|v| (slot, v));
        let cut = match slots.iter().zip(seqs).map(at).collect::<Result<Vec<_>, Refused>>() {
            Ok(cut) if slots.len() == seqs.len() => cut,
            cut => return self.unread(link, sub, no, cut.err().unwrap_or(Refused::BadCount), fx),
        };
        // The log starts past the next index the feed takes: entries the
        // reader has not had are gone, unless its cursor is past them all.
        let mut told = None;
        if f.next.is_none_or(|next| first > next) {
            // From `'earliest'`, before a batch has gone up, it reads from
            // the cut's places (LOG.md pick 6), told at the first piece by
            // a second `SNAP` (pick 2).
            if f.earliest && !f.started {
                f.cursor = cut.iter().filter(|c| own.is_none_or(|o| o == c.0)).map(|&(s, v)| (s, v.seq())).collect();
                f.cursor.sort_unstable();
                // Its slot at the cut's place, or the log's start; the root's
                // is the last entry gone.
                let place = if s.key.is_empty() { first.saturating_sub(1) } else { f.at(s.key_slot) };
                told = f.next.is_none().then_some(place);
            }
            let below = cut.iter().any(|&(slot, v)| own.is_none_or(|o| o == slot) && f.at(slot) < v.seq());
            if f.started || below {
                return self.log_expired(link, sub, first, &cut, fx);
            }
            // Past the cut's changes, a reader misses nothing that a log cut
            // above `to` lacks: the ring holds every entry from `to` on.
            if first > f.to && cut.is_empty() {
                return self.log_expired(link, sub, first, &[], fx);
            }
            f.next = Some(first);
        }
        let join = f.next.is_some_and(|next| next >= f.to);
        if let Some(place) = told {
            self.read_snap(link, sub, place);
        }
        if join {
            self.log_join(link, sub, fx);
        }
    }

    /// Node's `Past`: the committed entry at log index `applied`, below the
    /// ring.
    pub(crate) fn past(&mut self, link: LinkId, sub: u64, batch: &[u8], applied: u64, fx: &mut Effects) {
        if self.seek_past(link, sub, batch, applied, fx) {
            return;
        }
        let Some(s) = self.subs.get_mut(&(link, sub)) else { return };
        let no = s.group;
        let (State::Log, Some(f)) = (s.state, s.feed.as_mut()) else { return };
        // A feed not begun, or an entry past the next one, is out of order.
        let Some(next) = f.next.filter(|&n| applied <= n) else {
            self.retry(link, sub, no, fx);
            return;
        };
        if applied < next {
            return;
        }
        f.next = Some(next + 1);
        let to = f.to;
        if !batch.is_empty() {
            let mask = self.groups.get(&no).map_or(0, |g| g.mask);
            match read(batch, &mut self.keys) {
                // A batch of system records alone goes to no reader, as
                // in the ring (`delta.rs`).
                Ok(b) if b.records().all(|r| is_system(&r)) => {}
                Ok(b) => {
                    // A remote partition reader starts at its own
                    // partition's first record past its cursor, which names
                    // its slot alone.
                    let key = (!link.local && s.selector == PARTITION).then_some(s.key.as_slice());
                    if !f.started {
                        f.started = b.records().any(|r| {
                            key.is_none_or(|k| partition_of(&r) == Some(k))
                                && slot_of(&r, mask).is_some_and(|slot| r.seq > f.at(slot))
                        });
                    }
                    // Each fed batch from the first with a record past the
                    // cursor goes up whole. Off, none does.
                    let up = f.started;
                    if up && link.local {
                        rule!("subscribe.6", {
                            fx.list.push(Effect::Past { link, sub });
                        });
                    }
                    // A remote reader's batch goes to its queue as its run.
                    if up && !link.local {
                        self.read_past(link, sub, &b, batch, applied);
                    }
                }
                Err(why) => return self.unread(link, sub, no, why, fx),
            }
        }
        if next + 1 >= to {
            self.log_join(link, sub, fx);
        }
    }

    /// What Node fed a reader did not read: it ends `retry`, with a fault,
    /// and its group is served on.
    fn unread(&mut self, link: LinkId, sub: u64, no: GroupNo, why: Refused, fx: &mut Effects) {
        self.retry(link, sub, no, fx);
        fx.list.push(Effect::Fault { group: no, why: Cause::Bytes(why) });
    }

    /// The ring dropped batches of group `no`: each reader feeding below it
    /// has its feed's end raised to the ring's new first entry, and needs
    /// the log again up to there.
    pub(crate) fn log_dropped(&mut self, no: GroupNo, fx: &mut Effects) {
        let Some(g) = self.groups.get(&no) else { return };
        let to = g.log_to();
        for &(link, sub) in &g.members {
            let Some(s) = self.subs.get_mut(&(link, sub)) else { continue };
            let (State::Log | State::Picture, Some(f)) = (s.state, s.feed.as_mut()) else { continue };
            if to > f.to {
                f.to = to;
                fx.list.push(Effect::NeedLog { link, sub, group: no, to, ask: Ask::From(f.from) });
            }
        }
    }

    /// Every index below the feed's end is fed: the reader joins the ring
    /// at its first entry at or past the end, from there on if a batch has
    /// gone up, else from the first with a record past its cursor.
    fn log_join(&mut self, link: LinkId, sub: u64, fx: &mut Effects) {
        let Some(s) = self.subs.get_mut(&(link, sub)) else { return };
        let no = s.group;
        let Some(f) = s.feed.take() else { return };
        s.state = State::Live;
        let Some(g) = self.groups.get(&no) else { return };
        // From `'earliest'`, the ring's entries below the log's first kept
        // index are cut: past the cut's change in a slot, one may hold an
        // outcome (LOG.md pick 6).
        let at = g.ring.at_index(if f.earliest { f.next.map_or(f.to, |n| n.max(f.to)) } else { f.to });
        let from = if f.started {
            at
        } else {
            crate::by_slot(&mut self.cursor, g.opts.slots, 0, f.cursor.iter().copied());
            g.ring.first_past(at, &self.cursor)
        };
        self.catch_up(link, sub, no, from, fx);
    }

    /// Ends a reader `expired`, with the earliest place still kept: for the
    /// root's over a link, the last entry gone, the one before `first`, the
    /// log's first kept index; for another, the last changes `cut` below it
    /// or, with none of its slot's, those the ring dropped.
    pub(crate) fn log_expired(&mut self, link: LinkId, sub: u64, first: u64, cut: Places<'_>, fx: &mut Effects) {
        let Some(s) = self.subs.get(&(link, sub)) else { return };
        let Some(g) = self.groups.get(&s.group) else { return };
        let (no, own) = (s.group, s.part().map(|p| p.1));
        let mine = |c: &(u16, Version)| own.is_none_or(|o| o == c.0);
        let mut places: Vec<_> = cut.iter().copied().filter(mine).collect();
        if places.is_empty() {
            let lost = |&s: &u16| Version::new(EPOCH, g.lost(s)).ok().map(|v| (s, v));
            places = g.slots.iter().filter_map(lost).filter(mine).collect();
        }
        let gone = Version::new(EPOCH, first.saturating_sub(1)).ok().filter(|_| !link.local && own.is_none());
        self.drop_sub(link, sub);
        let earliest = gone.map_or(At::Slots(&places[..]), |at| At::Entry(Place { at, count: 0 }));
        self.end_new(link, sub, no, EXPIRED, Some(earliest), fx);
    }
}
