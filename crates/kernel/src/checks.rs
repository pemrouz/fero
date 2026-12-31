//! The asks that wait for a check of the app's own (spec/RULES.md 3,
//! "How it runs").
//!
//! A resource whose open says `check` has its writes checked by the main
//! thread. Each slot of it has one queue here, in the order its asks came.
//! At a step's end a queue with no look out has its asks tried at the log
//! end (`check.rs`): the first ones that would change nothing are judged at
//! once, and the rows of those behind them go up as one look, a kind 16
//! (SHAPES 10.3). The check's word comes down by call 1 (10.2). If the
//! slot's log end is still the one the look read, the asks it took are
//! judged, by the code that judges every ask, and the one it refused is
//! refused; else the word counts for nothing. Then the queue is looked at
//! again.
//!
//! So nothing of an ask is judged, logged or answered before its check, but
//! one that would change nothing; and one that lands lands on the row its
//! check saw. A queue whose copy leads no more, or that holds an ask of a
//! session whose lapse is coming (`handoff.rs`), is emptied, and each of its
//! asks goes as one that comes then.
//!
//! A call waits here only behind an ask of its own stream, so no number is
//! judged before the one ahead of it. A deriver's marked write never waits.

use alloc::collections::{BTreeMap, VecDeque};
use alloc::string::String;
use alloc::vec::Vec;

use rule::rule;
use wire::ask::ask as read_ask;
use wire::line::item;
use wire::num::{ix, put_u16, put_varint};
use wire::slot::slot_group;
use wire::Reader;

use crate::batch::Fit;
use crate::check::Stamp;
use crate::effect::Reply;
use crate::input::{Ask as Judged, Input};
use crate::line;
use crate::node::{Node, NodeOut};
use crate::resource::HELD;

/// The most asks a look tries: one behind a refused one is tried again, so
/// a long queue of refused writes would be tried whole once for each.
const LOOK_ASKS: u32 = 256;

/// The most bytes of a look one item carries: a take's room holds it
/// whole, whatever else the take brings.
const PART: u32 = 256 << 10;

const OPEN: &str = "kernel: a queue's resource is open";

/// An ask that waits: how it is answered, and its message.
#[derive(Debug)]
struct Waiting {
    reply: Reply,
    flags: u8,
    body: Vec<u8>,
}

/// The look a queue has out.
#[derive(Debug)]
struct Look {
    number: u64,
    /// How many asks it looked at, and the log end it read.
    count: u32,
    stamp: Stamp,
    /// The room its writes need in one batch.
    need: u64,
    /// What it says, until a take has it.
    said: Vec<u8>,
}

#[derive(Debug, Default)]
struct Queue {
    asks: VecDeque<Waiting>,
    look: Option<Look>,
}

/// A resource's number and one of its slots.
type At = (u64, u16);

#[derive(Debug, Default)]
pub(crate) struct Checks {
    queues: BTreeMap<At, Queue>,
    /// The queues to look at, at the step's end.
    due: Vec<At>,
    /// The last look's number.
    last: u64,
    /// The queues whose look no take has yet.
    up: Vec<At>,
    /// The reason of each ask a check refused, until its answer leaves, by
    /// its link and ask number: its resource, its code and its words.
    reasons: BTreeMap<(u32, u64), (u64, u8, String)>,
}

impl Checks {
    /// Whether a look of a resource that `known` names waits for a take.
    pub(crate) fn wakes(&self, known: impl Fn(&u64) -> bool) -> bool {
        self.up.iter().any(|at| known(&at.0))
    }

    /// The reason of the ask `reply` names, answered now by `code`.
    pub(crate) fn reason(&mut self, reply: &Reply, code: u8) -> Option<String> {
        self.reasons.remove(&(reply.link, reply.ask)).filter(|r| r.1 == code).map(|r| r.2)
    }

    /// The copy of group `group` of `resource` leads no more: its queues are
    /// emptied at the step's end ([`Node::unled`]).
    pub(crate) fn lost(&mut self, resource: u64, group: u16) {
        for (at, q) in self.queues.range_mut((resource, 0)..=(resource, u16::MAX)) {
            if slot_group(at.1) == group {
                q.look = None;
                self.due.push(*at);
            }
        }
    }

    /// Resource `number` closed: what waits of it goes with no answer.
    pub(crate) fn closed(&mut self, number: u64) {
        self.queues.retain(|at, _| at.0 != number);
        self.reasons.retain(|_, r| r.0 != number);
    }
}

impl Node {
    /// Puts an ask for `slot` of resource `at.0`, whose writes are checked,
    /// in its slot's queue: a `write`, or a call behind an ask of its own
    /// stream. Gives whether it waits there.
    pub(crate) fn waits(&mut self, at: At, write: bool, reply: Reply, flags: u8, body: &[u8]) -> bool {
        let behind = |q: &Queue| q.asks.iter().any(|w| w.reply.session == reply.session);
        if !write && !self.checks.queues.get(&at).is_some_and(behind) {
            return false;
        }
        let q = self.checks.queues.entry(at).or_default();
        q.asks.push_back(Waiting { reply, flags, body: body.to_vec() });
        if q.look.is_none() {
            self.checks.due.push(at);
        }
        true
    }

    /// Whether the asks of `at`'s queue may not be judged here now: this
    /// copy leads no more, or one is of a session whose lapse is coming.
    fn passes_on(&self, at: At, asks: &VecDeque<Waiting>) -> bool {
        let group = &self.resources[&at.0].groups[ix(u32::from(slot_group(at.1)))];
        group.as_ref().is_none_or(|h| h.term.is_none()) || asks.iter().any(|w| self.lapse.holds(w.reply.session))
    }

    /// Each ask of a queue goes as one that comes now.
    fn pass_on(&mut self, number: u64, asks: VecDeque<Waiting>, out: &mut NodeOut) {
        let asks: Vec<_> = asks.into_iter().map(|w| (number, w.reply.link, w.flags, w.body)).collect();
        self.step_again(&asks, out);
    }

    /// The writes at the head of `asks`, as the judge reads them: none when
    /// a call is there.
    fn heads<'a>(&mut self, asks: &'a VecDeque<Waiting>, most: u32) -> Vec<Judged<'a>> {
        let mut read = |w: &'a Waiting| {
            let a = read_ask(w.flags, &w.body, &mut self.keys).expect("kernel: an ask that waits reads, as it did");
            Some(Judged { reply: w.reply, parts: a.parts()? })
        };
        asks.iter().take(ix(most)).map_while(&mut read).collect()
    }

    /// At the step's end, before its seal: looks at each queue that is due.
    pub(crate) fn looks(&mut self, out: &mut NodeOut) {
        while let Some(at) = self.checks.due.pop() {
            let Some(mut q) = self.checks.queues.remove(&at) else { continue };
            while q.look.is_none() && !q.asks.is_empty() {
                if self.passes_on(at, &q.asks) {
                    self.pass_on(at.0, core::mem::take(&mut q.asks), out);
                    break;
                }
                q.look = self.look(at, &mut q.asks, out);
            }
            if !q.asks.is_empty() {
                self.checks.queues.insert(at, q);
            }
        }
    }

    /// Looks at the asks of `at`'s queue. When the first needs no check it
    /// is judged, and taken out, in place of a look; when the open batch is
    /// full it seals.
    fn look(&mut self, at: At, asks: &mut VecDeque<Waiting>, out: &mut NodeOut) -> Option<Look> {
        let (number, group) = (at.0, slot_group(at.1));
        let list = self.heads(asks, LOOK_ASKS);
        if list.is_empty() {
            let Waiting { reply, flags, body } = asks.pop_front()?;
            let a = read_ask(flags, &body, &mut self.keys).expect("kernel: an ask that waits reads, as it did");
            self.take_call(number, group, reply, flags, &body, &a, &mut Vec::new(), out);
            return None;
        }
        self.step_judged(number, group, Input::Look(&list), OPEN);
        if self.fx.full.is_some() {
            self.seal_full(number, group, out);
            return None;
        }
        let count = self.fx.looked;
        if count == 0 {
            self.judge_group(number, group, &list[..1], OPEN, out);
            asks.pop_front();
            return None;
        }
        self.checks.last += 1;
        self.checks.up.push(at);
        let said = core::mem::take(&mut self.fx.said);
        Some(Look { number: self.checks.last, count, stamp: self.stamp_at(at), need: self.fx.need, said })
    }

    fn stamp_at(&self, at: At) -> Stamp {
        self.resources[&at.0].groups[ix(u32::from(slot_group(at.1)))].as_ref().expect(HELD).g.stamp(at.1)
    }

    /// A check's word (SHAPES 10.2), an entry of call 1. One for a look that
    /// is not out, since its copy lost its lead or its resource closed, is
    /// dropped.
    ///
    /// # Panics
    /// The caller's faults: a word that does not read, or one of more writes
    /// than its look has.
    pub(crate) fn word(&mut self, body: &[u8], out: &mut NodeOut) {
        let mut rd = Reader::new(body);
        let w = rd.word().ok().filter(|_| rd.is_done());
        let w = w.expect("kernel: a check's word that does not read is the caller's fault (SHAPES 10.2)");
        let at = (w.resource, w.slot);
        let Some(q) = self.checks.queues.get_mut(&at) else { return };
        let Some(look) = q.look.take_if(|l| l.number == w.look) else { return };
        let told = w.taken.saturating_add(u64::from(w.refused.is_some()));
        assert!(told <= u64::from(look.count), "kernel: a check's word of {told} writes, of a look at {}", look.count);
        let told = u32::try_from(told).expect("kernel: a look has few asks");
        self.checks.due.push(at);
        let mut asks = core::mem::take(&mut q.asks);
        let list = self.heads(&asks, told);
        if self.as_looked(at, &look, &asks, out) {
            let (number, group) = (at.0, slot_group(at.1));
            let taken = ix(told - u32::from(w.refused.is_some()));
            self.judge_group(number, group, &list[..taken], OPEN, out);
            if let (Some((code, reason)), Some(ask)) = (w.refused, list.get(taken)) {
                self.checks.reasons.insert((ask.reply.link, ask.reply.ask), (number, code, String::from(reason)));
                self.step_judged(number, group, Input::Refuse(ask, code), OPEN);
                self.answers(number, group, None, out);
            }
            asks.drain(..list.len());
        }
        self.checks.queues.entry(at).or_default().asks = asks;
    }

    /// Whether the head of `at`'s queue `asks` can be judged as `look` found
    /// it: the log end is the one it read, and all of it fits the open batch,
    /// which seals first when that makes the room. Were they to go in two
    /// batches and the first be dropped, the second would land on a row its
    /// check never saw.
    fn as_looked(&mut self, at: At, look: &Look, asks: &VecDeque<Waiting>, out: &mut NodeOut) -> bool {
        let (number, group) = (at.0, slot_group(at.1));
        for again in [false, true] {
            // Off, the word counts whatever joined the slot meanwhile.
            if self.passes_on(at, asks) || rule!("app-judging.1", self.stamp_at(at) != look.stamp, off = false) {
                return false;
            }
            match self.resources[&number].groups[ix(u32::from(group))].as_ref().expect(HELD).g.fit(look.need) {
                Fit::Fits => return true,
                Fit::Full if !again => self.seal_full(number, group, out),
                _ => return false,
            }
        }
        false
    }

    /// After a step's settle: the asks of each queue whose copy stopped
    /// leading in it go as any ask of a copy that does not lead.
    pub(crate) fn unled(&mut self, out: &mut NodeOut) {
        for at in core::mem::take(&mut self.checks.due) {
            let Some(q) = self.checks.queues.get_mut(&at) else { continue };
            let asks = core::mem::take(&mut q.asks);
            if self.passes_on(at, &asks) {
                self.checks.queues.remove(&at);
                self.pass_on(at.0, asks, out);
            } else {
                self.checks.queues.entry(at).or_default().asks = asks;
                self.checks.due.push(at);
            }
        }
    }

    /// The kind 16 items of a gather (SHAPES 10.3): each look no take has
    /// yet, once its resource's kind 10 has gone, in parts.
    pub(crate) fn gather_looks(&mut self, items: &mut Vec<u8>) {
        for at in core::mem::take(&mut self.checks.up) {
            let look = self.checks.queues.get_mut(&at).and_then(|q| q.look.as_mut());
            let Some(look) = look.filter(|l| !l.said.is_empty()) else { continue };
            if !self.resources[&at.0].opened {
                self.checks.up.push(at);
                continue;
            }
            let said = core::mem::take(&mut look.said);
            let mut parts = said.chunks(ix(PART)).peekable();
            while let Some(part) = parts.next() {
                line::item(items, item::CHECK, |b| {
                    put_varint(b, at.0);
                    put_u16(b, at.1);
                    put_varint(b, look.number);
                    b.push(u8::from(parts.peek().is_some()));
                    b.extend_from_slice(part);
                });
            }
        }
    }
}
