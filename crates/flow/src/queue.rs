//! Each remote link's send queue, and the round's frames.
//!
//! What waits to go on a link waits in its subscriptions' queues, in order:
//! runs (a batch shared with the ring) and messages of flow's own (a
//! picture's parts, an `END`). The link counts their bytes and the bytes
//! framed that the network has not taken yet ([`crate::Input::Sent`]). That
//! count has a cap (`subscribe.31`): an item that would pass it is not
//! added; instead every waiting item of the link is dropped, `END
//! backpressure` goes on each of its subscriptions, and the link closes
//! after the frame that carries them. The reader comes back with its
//! cursor.
//!
//! **The seal** makes one frame for each remote link with something
//! waiting: a subscription's runs in a row go as one `DELTA`, and each
//! message as it is. A frame takes items up to the frame budget, at least
//! one; the rest wait for the next round. The subscriptions take turns: a
//! link's frame starts with the one after the last that went in its frame
//! before, so a busy one does not starve the others.

use alloc::rc::Rc;
use alloc::vec::Vec;

use rule::rule;
use wire::flow::{put_end, BACKPRESSURE};
use wire::num::len64;
use wire::Version;

use crate::effect::{Effect, Effects};
use crate::ring::Entry;
use crate::{GroupNo, LinkId, Links, State, Sub};

/// One thing waiting on a subscription.
#[derive(Debug)]
pub(crate) enum Item {
    /// A batch, as a run of a `DELTA`.
    Run(Rc<Entry>),
    /// A whole message of flow's own.
    Msg(Vec<u8>),
}

/// The bytes a run adds beside its records: its time step and count.
const RUN_HEAD: u64 = 16;

impl Item {
    /// Its bytes, as the queue counts them.
    pub(crate) fn cost(&self) -> u64 {
        match self {
            Item::Run(e) => e.records_len + RUN_HEAD,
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
    /// Past its cap: it closes after its next frame.
    pub(crate) closing: bool,
    /// The last subscription that went in its last frame: the next frame
    /// starts after it.
    pub(crate) after: Option<u64>,
}

impl Link {
    /// The bytes the link holds: waiting, and framed but not taken.
    pub(crate) fn held(&self) -> u64 {
        self.queued.saturating_add(self.sent)
    }
}

impl Links {
    /// Adds an item to a subscription's queue, under its link's cap.
    pub(crate) fn enqueue(&mut self, link: LinkId, sub: u64, item: Item) {
        let cap = self.dials.queue_cap;
        let l = self.links.entry(link).or_default();
        if l.closing {
            return;
        }
        let held = l.held().saturating_add(item.cost());
        // A link's queue never passes its cap: past it, the link is cut.
        // Off, it grows without one.
        if rule!("subscribe.31", held > cap, off = false) {
            self.overflow(link);
            return;
        }
        let Some(s) = self.subs.get_mut(&(link, sub)) else { return };
        l.queued = l.queued.saturating_add(item.cost());
        self.counts.peak = self.counts.peak.max(l.held());
        s.queue.push_back(item);
    }

    /// A link past its cap: every waiting item is dropped, each
    /// subscription ends `backpressure`, and the link closes after its next
    /// frame.
    fn overflow(&mut self, link: LinkId) {
        let subs: Vec<u64> = self.subs.range((link, 0)..=(link, u64::MAX)).map(|(&(_, s), _)| s).collect();
        let mut queued = 0u64;
        for sub in subs {
            let Some(s) = self.subs.get_mut(&(link, sub)) else { continue };
            // Its waiting items go, an `END` not yet sent among them, so
            // every subscription of the link gets this one.
            s.queue.clear();
            s.state = State::Ending;
            let mut msg = Vec::new();
            let _ = put_end(&mut msg, sub, BACKPRESSURE, None, None);
            queued += len64(&msg);
            s.queue.push_back(Item::Msg(msg));
            let group = s.group;
            if let Some(g) = self.groups.get_mut(&group) {
                g.members.remove(&(link, sub));
            }
        }
        let l = self.links.entry(link).or_default();
        l.queued = queued;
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
        earliest: Option<&[(u16, Version)]>,
        fx: &mut Effects,
    ) {
        if link.local {
            let earliest = earliest.map(|e| fx.note_places(e));
            fx.list.push(Effect::Ended { link, sub, code, earliest });
            return;
        }
        let s = Sub {
            group,
            mode: 0,
            selector: 0,
            key: Vec::new(),
            key_slot: 0,
            state: State::Ending,
            last_time: None,
            queue: alloc::collections::VecDeque::new(),
        };
        self.subs.insert((link, sub), s);
        self.queue_end(link, sub, code, earliest);
    }

    /// Puts an `END` last on a subscription's queue; it goes, and the
    /// subscription with it, at a seal.
    pub(crate) fn queue_end(&mut self, link: LinkId, sub: u64, code: u8, earliest: Option<&[(u16, Version)]>) {
        let mut msg = Vec::new();
        let _ = put_end(&mut msg, sub, code, None, earliest);
        self.enqueue(link, sub, Item::Msg(msg));
    }

    /// The network took `bytes` of the link.
    pub(crate) fn sent(&mut self, link: LinkId, bytes: u64) {
        if let Some(l) = self.links.get_mut(&link) {
            l.sent = l.sent.saturating_sub(bytes);
        }
    }

    /// The round's frames: one for each remote link with something waiting,
    /// then [`Effect::Close`] after the frame of a link past its cap. It
    /// clears `fx` first.
    pub fn seal(&mut self, fx: &mut Effects) {
        fx.clear();
        let links: Vec<LinkId> = self.links.keys().copied().collect();
        for link in links {
            self.frame(link, fx);
        }
    }

    /// One link's frame.
    fn frame(&mut self, link: LinkId, fx: &mut Effects) {
        let budget = self.dials.frame_budget;
        let first_piece = len64(&fx.pieces);
        let mut used = 0u64;
        let mut full = false;
        let mut last = None;
        let mut subs: Vec<u64> = self.subs.range((link, 0)..=(link, u64::MAX)).map(|(&(_, s), _)| s).collect();
        if let Some(after) = self.links.get(&link).and_then(|l| l.after) {
            let k = subs.partition_point(|&s| s <= after);
            subs.rotate_left(k);
        }
        for sub in subs {
            while let Some(s) = self.subs.get_mut(&(link, sub)) {
                let Some(front) = s.queue.front() else { break };
                if used > 0 && used.saturating_add(front.cost()) > budget {
                    full = true;
                    break;
                }
                match front {
                    Item::Msg(_) => {
                        let Some(Item::Msg(m)) = s.queue.pop_front() else { break };
                        used += len64(&m);
                        let from = len64(&fx.bytes);
                        fx.bytes.extend_from_slice(&m);
                        fx.cut(from);
                        self.took(link, len64(&m));
                        last = Some(sub);
                    }
                    Item::Run(_) => {
                        // The runs in a row, as many as fit, go as one DELTA.
                        let mut runs = Vec::new();
                        while let Some(Item::Run(e)) = s.queue.front() {
                            let cost = e.records_len + RUN_HEAD;
                            if used > 0 && used.saturating_add(cost) > budget {
                                full = true;
                                break;
                            }
                            used += cost;
                            runs.push(Rc::clone(e));
                            s.queue.pop_front();
                        }
                        let cost: u64 = runs.iter().map(|e| e.records_len + RUN_HEAD).sum();
                        self.write_delta(link, sub, &runs, fx);
                        self.took(link, cost);
                        last = Some(sub);
                    }
                }
                if full {
                    break;
                }
            }
            if let Some(s) = self.subs.get(&(link, sub)) {
                if s.state == State::Ending && s.queue.is_empty() {
                    self.subs.remove(&(link, sub));
                }
            }
            if full {
                break;
            }
        }
        let pieces = fx.pieces_since(first_piece);
        if pieces.len > 0 {
            let bytes = fx.frame_len(pieces);
            if let Some(l) = self.links.get_mut(&link) {
                l.sent = l.sent.saturating_add(bytes);
                l.after = last;
            }
            fx.list.push(Effect::Frame { link, pieces });
        }
        let waiting = self.subs.range((link, 0)..=(link, u64::MAX)).any(|(_, s)| !s.queue.is_empty());
        if self.links.get(&link).is_some_and(|l| l.closing) && !waiting {
            fx.list.push(Effect::Close { link });
            let subs: Vec<u64> = self.subs.range((link, 0)..=(link, u64::MAX)).map(|(&(_, s), _)| s).collect();
            for sub in subs {
                self.drop_sub(link, sub);
            }
            self.links.remove(&link);
        }
    }

    /// Items of `cost` bytes left the link's queue for a frame.
    fn took(&mut self, link: LinkId, cost: u64) {
        if let Some(l) = self.links.get_mut(&link) {
            l.queued = l.queued.saturating_sub(cost);
        }
    }
}
