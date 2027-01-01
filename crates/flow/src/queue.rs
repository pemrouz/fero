//! Each remote link's send queue, and the round's frames.
//!
//! What waits to go on a link: messages of flow's own in its
//! subscriptions' queues (a picture's parts, an `END`), and each live
//! subscription's runs, which wait in the group's ring from the
//! subscription's place there and cost the link nothing until they are
//! framed. A batch the ring drops before a subscription got it moves into
//! that subscription's queue. The link counts the bytes in its queues and
//! the bytes framed that the network has not taken yet
//! ([`crate::Input::Sent`]). That count has a cap (`subscribe.31`):
//!
//! - an item that would take a queue past it is not added; instead every
//!   waiting item of the link is dropped, `END backpressure` goes on each of
//!   its subscriptions, and the link closes after the frame that carries
//!   them. The reader comes back with its cursor;
//! - runs are framed only while the bytes held, with the `DELTA`'s own,
//!   stay within it; past it that subscription's runs wait for the network
//!   to take some bytes, and the other subscriptions' go on. A round that
//!   holds runs back and frames nothing, with nothing framed that the
//!   network has not taken, leaves no `Sent` to come and make room: the
//!   link cannot move on its own, so it is past its cap too.
//!
//! The ring's cap bounds what a slow reader can owe before it is cut: once
//! the ring drops batches it was owed, they count in its link's queue. So
//! do a picture's parts, which go only while the link has room (`snap`),
//! and the batches the ring drops while a picture is written, which go
//! after its last part.
//!
//! **The seal** makes one frame for each remote link with something to
//! send. A subscription's messages go first, each as it is, then its runs
//! as one `DELTA`; after its last run goes the word, a `DELTA` of nothing,
//! where its `SUB` asked for it (SHAPES 7.6). A frame takes messages up to the frame budget, at least
//! one; the rest wait for the next round. The subscriptions take turns: a
//! link's frame starts with the one after the last that went in its frame
//! before, so a busy one does not starve the others.

use alloc::vec::Vec;

use rule::rule;
use wire::flow::{begin_delta, put_end, At, Places, BACKPRESSURE};
use wire::frame::end_message;
use wire::num::len64;

use crate::delta::Plan;
use crate::effect::{Effect, Effects};
use crate::part::Run;
use crate::{GroupNo, LinkId, Links, State, Sub};

/// One thing waiting in a subscription's queue.
#[derive(Debug)]
pub(crate) enum Item {
    /// A batch the ring dropped before the subscription got it, as the run
    /// of a `DELTA` the subscription gets of it.
    Run(Run),
    /// A whole message of flow's own.
    Msg(Vec<u8>),
}

/// The bytes a run adds beside its records, at most: its time step and
/// its count, each a `varint`.
const RUN_HEAD: u64 = 16;

impl Item {
    /// Its bytes, as the queue counts them: a message's own; a run's
    /// records (a batch's, or a partition's part of it) and the most its
    /// step and count take.
    pub(crate) fn cost(&self) -> u64 {
        match self {
            Item::Run(run) => run.records_len() + RUN_HEAD,
            Item::Msg(m) => len64(m),
        }
    }
}

/// A remote link's counts.
#[derive(Debug, Default)]
pub(crate) struct Link {
    /// Bytes waiting in its subscriptions' queues.
    pub(crate) queued: u64,
    /// Bytes framed that the network has not taken yet.
    pub(crate) sent: u64,
    /// Of `queued`, the bytes kept for pictures that wait: the runs kept
    /// for after a last part, and the copies Node's holds keep. They count
    /// against the cap, but no seal frames them while their picture waits,
    /// so they are not on their way (client DESIGN 2.10, "A picture across
    /// steps").
    pub(crate) kept: u64,
    /// The bytes of rows in the parts its pictures that wait are writing: in
    /// no queue yet, but a picture takes a row only while they fit beside
    /// it (`subscribe.31`).
    pub(crate) writing: u64,
    /// Past its cap: it closes after its next frame.
    pub(crate) closing: bool,
    /// The last subscription that went in its last frame: the next frame
    /// starts after it.
    pub(crate) after: Option<u64>,
    /// Between tape forms 13 and 14 ([`crate::Input::Paused`]): framed
    /// nothing but its `END`s once cut.
    pub(crate) paused: bool,
}

impl Link {
    /// The bytes the link holds: waiting, and framed but not taken.
    pub(crate) fn held(&self) -> u64 {
        self.queued.saturating_add(self.sent)
    }

    /// The bytes the link holds that are on their way: waiting to be
    /// framed, or framed but not taken; not the bytes kept for pictures
    /// that wait. When none are, nothing will make room but a picture's
    /// own next part.
    pub(crate) fn going(&self) -> u64 {
        self.held().saturating_sub(self.kept)
    }
}

/// Why a subscription's runs stopped joining a `DELTA`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stop {
    /// No run is left, or a message waits before the next.
    Done,
    /// The frame's budget is spent.
    Budget,
    /// The link's cap holds the next run back.
    Cap,
}

/// A subscription's next `DELTA`, as planned: its runs, how many of them
/// come from its queue and their cost there, and its place in the ring
/// after them.
#[derive(Debug)]
struct Take {
    plan: Plan,
    runs: Vec<Run>,
    queued: u64,
    cost: u64,
    /// The subscription's place in the ring before the take, and after.
    from: u64,
    next: u64,
    stop: Stop,
}

impl Links {
    /// Adds an item to a subscription's queue, under its link's cap.
    pub(crate) fn enqueue(&mut self, link: LinkId, sub: u64, item: Item) {
        if !self.subs.contains_key(&(link, sub)) || !self.charge(link, item.cost()) {
            return;
        }
        if let Some(s) = self.subs.get_mut(&(link, sub)) {
            s.queue.push_back(item);
            s.note((link, sub), &mut self.due);
        }
    }

    /// Counts `cost` more bytes in a link's queue, under its cap: past it,
    /// the link is cut and nothing is counted. Gives whether they were.
    pub(crate) fn charge(&mut self, link: LinkId, cost: u64) -> bool {
        let cap = self.dials.queue_cap;
        let l = self.links.entry(link).or_default();
        if l.closing {
            return false;
        }
        let held = l.held().saturating_add(cost);
        // A link's queue never passes its cap: past it, the link is cut.
        // Off, it grows without one.
        if rule!("subscribe.31", held > cap, off = false) {
            self.overflow(link);
            return false;
        }
        l.queued = l.queued.saturating_add(cost);
        self.counts.peak = self.counts.peak.max(l.held());
        true
    }

    /// A link past its cap: every waiting item is dropped, each
    /// subscription ends `backpressure`, and the link closes after its next
    /// frame.
    pub(crate) fn overflow(&mut self, link: LinkId) {
        let subs: Vec<u64> = self.subs.range((link, 0)..=(link, u64::MAX)).map(|(&(_, s), _)| s).collect();
        let mut queued = 0u64;
        for sub in subs {
            let Some(s) = self.subs.get_mut(&(link, sub)) else { continue };
            // Its waiting items go, an `END` not yet sent among them, so
            // every subscription of the link gets this one; so does a
            // picture it waited for, and the runs kept for it.
            s.queue.clear();
            s.pic = None;
            s.state = State::Ending;
            self.readers -= u32::from(s.read.take().is_some());
            let mut msg = Vec::new();
            let _ = put_end(&mut msg, sub, BACKPRESSURE, None, None);
            queued += len64(&msg);
            s.queue.push_back(Item::Msg(msg));
            s.note((link, sub), &mut self.due);
            if let Some(g) = self.groups.get_mut(&s.group) {
                g.leave((link, sub), s.part().map(|p| p.0));
            }
        }
        let l = self.links.entry(link).or_default();
        l.queued = queued;
        l.kept = 0;
        l.closing = true;
    }

    /// Ends a subscription that never joined, or was dropped: on the local
    /// link an [`Effect::Ended`] at once; on a remote link an `END` waiting
    /// on a subscription that is ending.
    pub(crate) fn end_new(
        &mut self,
        link: LinkId,
        sub: u64,
        group: GroupNo,
        code: u8,
        earliest: Option<At<Places<'_>>>,
        fx: &mut Effects,
    ) {
        if link.local {
            // Its own reader keeps a place a slot, so its end names no entry.
            let earliest = earliest.and_then(|e| if let At::Slots(p) = e { Some(fx.note_places(p)) } else { None });
            fx.list.push(Effect::Ended { link, sub, code, earliest });
            return;
        }
        self.ending(link, sub, group);
        self.queue_end(link, sub, code, None, earliest);
    }

    /// Remote subscription `sub`, which has nothing left but its `END`.
    pub(crate) fn ending(&mut self, link: LinkId, sub: u64, group: GroupNo) {
        let s = Sub {
            group,
            mode: 0,
            selector: 0,
            key: Vec::new(),
            of: Vec::new(),
            key_slot: 0,
            state: State::Ending,
            last_time: None,
            next: 0,
            queue: alloc::collections::VecDeque::new(),
            feed: None,
            pic: None,
            due: false,
            word: false,
            read: None,
        };
        self.subs.insert((link, sub), s);
    }

    /// Puts an `END` last on a subscription's queue; it goes, and the
    /// subscription with it, at a seal.
    pub(crate) fn queue_end(
        &mut self,
        link: LinkId,
        sub: u64,
        code: u8,
        to: Option<&str>,
        earliest: Option<At<Places<'_>>>,
    ) {
        let mut msg = Vec::new();
        let _ = put_end(&mut msg, sub, code, to, earliest);
        self.enqueue(link, sub, Item::Msg(msg));
    }

    /// The network took `bytes` of flow's on the link.
    pub(crate) fn sent(&mut self, link: LinkId, bytes: u64) {
        if let Some(l) = self.links.get_mut(&link) {
            l.sent = l.sent.saturating_sub(bytes);
        }
    }

    /// The round's frames: one for each remote link with something to send,
    /// then [`Effect::Close`] after the frame of a link past its cap. It
    /// clears `fx` first. It looks only at the subscriptions listed since
    /// the last seal, and at those that one left with something to send.
    pub fn seal(&mut self, fx: &mut Effects) {
        fx.clear();
        self.finish_waiting();
        let mut due = core::mem::take(&mut self.due);
        due.sort_unstable();
        due.dedup();
        if self.readers > 0 {
            self.seal_readers(&mut due, fx);
        }
        for of in due.chunk_by(|x, y| x.0 == y.0) {
            // A paused link is framed nothing, so what it has waits listed;
            // one past its cap sends its `END`s and closes (spec/SURFACE.md
            // 5.19 pick 5). Off, a paused link is framed as any other.
            if self.pauses > 0 && rule!("subscribe.33", self.holds(of[0].0, of), off = false) {
                continue;
            }
            self.frame(of[0].0, of, fx);
        }
        // A place's `DELTA` is kept for this seal alone (client DESIGN 2.10,
        // "One `DELTA` for a place").
        self.places.clear();
        // Its room is used again, with what the frames left in `self.due`.
        due.clear();
        due.append(&mut self.due);
        self.due = due;
        #[cfg(feature = "tally")]
        self.none_missed();
    }

    /// Checks the lists a seal looks at against every subscription and
    /// link: none that has something to send, or a close to come, is
    /// unlisted. It is the scan the lists save, so only a test build runs
    /// it.
    #[cfg(feature = "tally")]
    fn none_missed(&self) {
        // A reader its credit holds is left out until its next `CREDIT`
        // lists it again (spec/LOG.md pick 8).
        for (at, s) in self.subs.iter().filter(|(at, s)| !at.0.local && !s.read.as_ref().is_some_and(|r| r.held())) {
            let work = !s.queue.is_empty()
                || s.state == State::Ending
                || (s.word && s.state == State::Live)
                || self.has_runs(at.0, at.1);
            assert!(!work || self.due.contains(at), "flow: {at:?} has something to send and is not listed");
            assert!(!s.due || self.due.contains(at), "flow: {at:?} says it is listed and is not");
            let ends = s.state == State::Picture && s.pic.as_ref().is_some_and(|p| p.walked);
            assert!(!ends || self.ends.contains(at), "flow: {at:?} waits to end its picture and is not listed");
        }
        let paused = self.links.values().filter(|l| l.paused).count();
        assert_eq!(u32::try_from(paused), Ok(self.pauses), "flow: the paused links are miscounted");
        for (link, _) in self.links.iter().filter(|(_, l)| l.closing) {
            assert!(self.due.iter().any(|at| at.0 == *link), "flow: {link:?} is to close and is not listed");
        }
    }

    /// Whether a link is framed nothing, as it is paused and not cut: its
    /// subscriptions stay listed for the seal after form 14. Out of line,
    /// and only asked while some link is paused, so a frame is built as it
    /// was before pacing.
    #[cold]
    #[inline(never)]
    fn holds(&mut self, link: LinkId, due: &[(LinkId, u64)]) -> bool {
        if !self.links.get(&link).is_some_and(|l| l.paused && !l.closing) {
            return false;
        }
        self.due.extend_from_slice(due);
        true
    }

    /// Counts `n` bytes framed for a link, and `queued` of its queue's gone.
    /// Gives what it then holds.
    fn framed(&mut self, link: LinkId, queued: u64, n: u64) -> u64 {
        let Some(l) = self.links.get_mut(&link) else { return 0 };
        l.queued = l.queued.saturating_sub(queued);
        l.sent = l.sent.saturating_add(n);
        l.held()
    }

    /// One link's frame, from the subscriptions `due` on it, in the order
    /// of their numbers. Gives its bytes.
    pub(crate) fn frame(&mut self, link: LinkId, due: &[(LinkId, u64)], fx: &mut Effects) -> u64 {
        let budget = self.dials.frame_budget;
        let first_piece = len64(&fx.pieces);
        let mut used = 0u64;
        let mut full = false;
        // Whether the cap held some subscription's runs back.
        let mut held_back = false;
        let mut last = None;
        let after = self.links.get(&link).and_then(|l| l.after);
        let (before, from) = due.split_at(after.map_or(0, |after| due.partition_point(|at| at.1 <= after)));
        let mut subs = from.iter().chain(before);
        while let Some(&(_, sub)) = subs.next() {
            // Whether it may still have something to send after this seal.
            let mut left = true;
            while let Some(s) = self.subs.get_mut(&(link, sub)) {
                if let Some(Item::Msg(m)) = s.queue.front() {
                    let n = len64(m);
                    if used > 0 && used.saturating_add(n) > budget {
                        full = true;
                        break;
                    }
                    let Some(Item::Msg(m)) = s.queue.pop_front() else { break };
                    let from = len64(&fx.bytes);
                    fx.bytes.extend_from_slice(&m);
                    fx.cut(from);
                    used += n;
                    last = Some(sub);
                    self.framed(link, n, n);
                    continue;
                }
                let asked = s.word;
                if !self.has_runs(link, sub) {
                    if asked && self.word(link, sub) {
                        continue;
                    }
                    left = false;
                    break;
                }
                if let Some(n) = self.shared((link, sub), used, fx) {
                    used += n;
                    last = Some(sub);
                    self.counts.peak = self.counts.peak.max(self.framed(link, 0, n));
                    continue;
                }
                let Some(t) = self.take(link, sub, used) else { break };
                if let Some(s) = self.subs.get_mut(&(link, sub)) {
                    for _ in 0..t.queued {
                        s.queue.pop_front();
                    }
                    s.next = t.next;
                }
                if !t.runs.is_empty() {
                    let whole = t.queued == 0 && matches!(t.stop, Stop::Done);
                    self.write_delta((link, sub), &t.plan, &t.runs, whole.then_some(t.from), fx);
                    let n = t.plan.len();
                    used += n;
                    last = Some(sub);
                    self.counts.peak = self.counts.peak.max(self.framed(link, t.cost, n));
                }
                match t.stop {
                    Stop::Done => {}
                    Stop::Budget => {
                        full = true;
                        break;
                    }
                    Stop::Cap => {
                        // This subscription's runs wait; the next one's
                        // may fit.
                        held_back = true;
                        break;
                    }
                }
            }
            if let Some(s) = self.subs.get_mut(&(link, sub)) {
                if s.state == State::Ending && s.queue.is_empty() {
                    self.subs.remove(&(link, sub));
                } else {
                    s.due = left;
                    if left {
                        self.due.push((link, sub));
                    }
                }
            }
            if full {
                // Those the frame did not reach are due at the next seal.
                self.due.extend(subs);
                break;
            }
        }
        let pieces = fx.pieces_since(first_piece);
        if pieces.len > 0 {
            if let Some(l) = self.links.get_mut(&link) {
                l.after = last;
            }
            fx.list.push(Effect::Frame { link, pieces });
        } else if held_back && self.links.get(&link).is_some_and(|l| l.sent == 0) {
            // Nothing framed and nothing for the network to take, so no
            // `Sent` will come to make room for the runs held back.
            self.overflow(link);
            let all: Vec<(LinkId, u64)> = self.subs.range((link, 0)..=(link, u64::MAX)).map(|(&at, _)| at).collect();
            return self.frame(link, &all, fx);
        }
        if self.links.get(&link).is_some_and(|l| l.closing)
            && self.subs.range((link, 0)..=(link, u64::MAX)).all(|(_, s)| s.queue.is_empty())
        {
            fx.list.push(Effect::Close { link });
            let subs: Vec<u64> = self.subs.range((link, 0)..=(link, u64::MAX)).map(|(&(_, s), _)| s).collect();
            for sub in subs {
                self.drop_sub(link, sub);
            }
            self.unlink(link);
        }
        used
    }

    /// The word a live subscription asked for as it resumed, last on its
    /// queue, once: all it was owed has gone. Gives whether it was put.
    #[cold]
    #[inline(never)]
    fn word(&mut self, link: LinkId, sub: u64) -> bool {
        let Some(s) = self.subs.get_mut(&(link, sub)).filter(|s| s.state == State::Live) else { return false };
        s.word = false;
        let mut msg = Vec::new();
        let at = begin_delta(&mut msg, sub, s.part().is_none(), &[], 0);
        let _ = end_message(&mut msg, at, 0);
        if let Some(l) = self.links.get_mut(&link) {
            l.queued = l.queued.saturating_add(len64(&msg));
        }
        s.queue.push_back(Item::Msg(msg));
        true
    }

    /// Whether a subscription has runs to send: one in its queue, or, live
    /// on a remote link, a batch in its ring from its place there.
    fn has_runs(&self, link: LinkId, sub: u64) -> bool {
        let Some(s) = self.subs.get(&(link, sub)) else { return false };
        if matches!(s.queue.front(), Some(Item::Run(_))) {
            return true;
        }
        s.queue.is_empty()
            && !link.local
            && s.state == State::Live
            && self.groups.get(&s.group).is_some_and(|g| s.next < g.ring.end())
    }

    /// Plans a subscription's next `DELTA` in a frame that holds `used`
    /// bytes already: the runs waiting in its queue, then, once its queue
    /// is empty, those in its group's ring from its place there, each while
    /// the `DELTA` stays within the frame's budget (its first run in an
    /// empty frame goes whatever its size) and the bytes the link would
    /// hold stay within its cap. A batch that is no run for it is passed:
    /// one that touched no slot, or that holds no record of its partition.
    fn take(&self, link: LinkId, sub: u64, used: u64) -> Option<Take> {
        let s = self.subs.get(&(link, sub))?;
        let (budget, cap) = (self.dials.frame_budget, self.dials.queue_cap);
        let held = self.links.get(&link).map_or(0, Link::held);
        let mut t = Take {
            plan: Plan::new(sub, s.last_time),
            runs: Vec::new(),
            queued: 0,
            cost: 0,
            from: s.next,
            next: s.next,
            stop: Stop::Done,
        };
        // Whether `e`, whose queue cost is `cost`, joins the `DELTA`.
        let judge = |t: &Take, e: &Run, cost: u64| -> Stop {
            let len = t.plan.len_with(e);
            if (used > 0 || t.plan.runs() > 0) && used.saturating_add(len) > budget {
                return Stop::Budget;
            }
            let after = held.saturating_sub(t.cost + cost).saturating_add(len);
            // Runs go only while the link stays within its cap. Off, they
            // go whatever it holds.
            if rule!("subscribe.31", after > cap, off = false) {
                return Stop::Cap;
            }
            Stop::Done
        };
        for item in &s.queue {
            let Item::Run(e) = item else {
                return Some(t);
            };
            match judge(&t, e, item.cost()) {
                Stop::Done => {
                    t.plan.add(e);
                    t.runs.push(e.clone());
                    t.queued += 1;
                    t.cost += item.cost();
                }
                stop => {
                    t.stop = stop;
                    return Some(t);
                }
            }
        }
        if link.local || s.state != State::Live {
            return Some(t);
        }
        let g = self.groups.get(&s.group)?;
        for e in g.ring.from(s.next) {
            if let Some(run) = Run::of(s, e, g) {
                match judge(&t, &run, 0) {
                    Stop::Done => {
                        t.plan.add(&run);
                        t.runs.push(run);
                    }
                    stop => {
                        t.stop = stop;
                        return Some(t);
                    }
                }
            }
            t.next = e.n + 1;
        }
        Some(t)
    }
}
