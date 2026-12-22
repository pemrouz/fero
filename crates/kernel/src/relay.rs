//! The relays (server/DESIGN.md 2.5, as built at S3b, "The relays").
//!
//! A server that does not lead a write's group, and knows who does,
//! forwards a client's copy once on the leader's member link, with an ask
//! number of its own on that link, and keeps a relay entry by that link
//! and number (`client-sessions.14`). The leader's `ANSWER` ends the entry
//! and goes back to the client under the client's own ask number, field 12
//! with it when the client's check passed. A `moved` keeps its `where`
//! (`route-forward.2`) and is passed back, never forwarded again: the
//! client sends its next copy itself. An entry whose deadline passes, or
//! whose leader's link goes down first, is answered `unknown`
//! (`route-forward.3`), since the leader may have taken the copy. Since
//! S5a a server's own ask, from the line, is forwarded as a client's, and
//! its answer goes back up as a kind 9 item.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use rule::rule;
use wire::answer::{answer as read_answer, Answer as Said};
use wire::ask::{ask as read_ask, begin_ask, put_call, put_item, Ask, AskHead, AskKind, NO_PATH};
use wire::frame::end_message;
use wire::num::ix64;

use crate::lead::{MOVED, NO_LEADER, UNKNOWN};
use crate::link::{Kept, Links};
use crate::node::{Node, NodeOut, LOCAL};
use crate::route::fits;

/// One copy forwarded and waiting for its answer.
#[derive(Debug)]
pub(crate) struct Relay {
    /// The client's link and its ask number there.
    pub(crate) origin: u32,
    pub(crate) ask: u64,
    /// Whether the client's answer carries field 12: its check passed.
    pub(crate) owed: bool,
    /// The resource's number and the group the write goes to.
    pub(crate) resource: u64,
    pub(crate) group: u16,
    /// When the copy's time is up, on the steady clock in milliseconds;
    /// before the first tick of a life, counted from 0 until that tick.
    pub(crate) deadline: u64,
    /// The client's `ASK` body as it came, and its flags, for N4's off form,
    /// which forwards it again.
    pub(crate) body: Vec<u8>,
    pub(crate) flags: u8,
}

/// The relay entries, by member link and Node's ask number there, and the
/// next ask number of each member link.
#[derive(Debug, Default)]
pub(crate) struct Relays {
    pub(crate) entries: BTreeMap<(u32, u64), Relay>,
    pub(crate) next: BTreeMap<u32, u64>,
}

impl Relays {
    /// Ends, with no answer, each entry whose client's link is down. A
    /// local link, an own ask's, is always up (server/DESIGN.md 2.10, as
    /// built at S5a).
    pub(crate) fn ended(&mut self, links: &Links) {
        let up = |origin: u32| origin & LOCAL != 0 || links.is_up(origin);
        if self.entries.values().any(|e| !up(e.origin)) {
            self.entries.retain(|_, e| up(e.origin));
        }
    }

    /// Ends each entry of a resource closed.
    pub(crate) fn closed(&mut self, resource: u64) {
        self.entries.retain(|_, e| e.resource != resource);
    }

    /// At the first tick of a life, at `now`: each deadline made before it,
    /// when no clock had been read and so counted from 0, counts from this
    /// tick.
    pub(crate) fn clocked(&mut self, now: u64) {
        for e in self.entries.values_mut() {
            e.deadline = e.deadline.saturating_add(now);
        }
    }
}

impl Node {
    /// Forwards the client's copy `a`, which came on `origin` with `flags`
    /// and `body`, on the member link `to`: an `ASK` with Node's next ask
    /// number on that link, no check, the resource's id, and every other
    /// field as it came, the call id (field 19) among them. Node forwards
    /// in the step it reads the ask, so it held it no time, and field 9
    /// goes as it came (SHAPES 7.5 field 9).
    /// Whether it forwarded: a copy whose message would pass the frame's
    /// cap is not forwarded, takes no ask number and keeps no entry, and
    /// its caller refuses it at once (server/DESIGN.md 2.5, step 6).
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn forward(
        &mut self,
        to: u32,
        origin: u32,
        flags: u8,
        body: &[u8],
        a: &Ask<'_>,
        owed: bool,
        resource: u64,
        group: u16,
        out: &mut NodeOut,
    ) -> bool {
        // A write carries its item; a call its path and its method and
        // argument, as they came (since S7a).
        let mut path: Vec<u8> = Vec::new();
        if a.kind == AskKind::Call {
            path.extend_from_slice(a.rows.bytes());
            path.extend_from_slice(a.path.bytes());
        }
        if a.item.is_none() && a.call.is_none() {
            return false;
        }
        let id = self.resources[&resource].id;
        let c = self.relays.next.get(&to).copied().unwrap_or(0);
        // Under `Threads::Group` a forward's ask number is its thread's tag
        // of its count on the link from 1, so the leader's link thread
        // routes the answer back by it (SHAPES 7.5 field 1; spec/SHELL.md
        // 2.15, as built at HT1, pick 7). Under `one`, the count as before.
        let n = self.thread.map_or(c, |t| crate::hub::tag(t, c + 1));
        self.msg.clear();
        let head = AskHead {
            ask: n,
            kind: a.kind,
            resource: id,
            check: None,
            stream: a.stream,
            number: a.number,
            floor: a.floor,
            copy: a.copy,
            call_id: a.call_id,
            time_left: a.time_left,
            before: a.before,
            stage: a.stage,
            path: if path.is_empty() { NO_PATH } else { &path },
            count: a.count,
        };
        let at = begin_ask(&mut self.msg, &head);
        if let Some(item) = a.item {
            put_item(&mut self.msg, &item);
        }
        if let Some(c) = a.call {
            put_call(&mut self.msg, c.method, c.arg);
        }
        end_message(&mut self.msg, at, 0).expect("kernel: a forwarded ask's length fits its field");
        if !fits(&self.msg) {
            return false;
        }
        self.relays.next.insert(to, c + 1);
        let msg = core::mem::take(&mut self.msg);
        self.send(to, &msg, out);
        self.msg = msg;
        let deadline = self.now.saturating_add(a.time_left);
        let e = Relay { origin, ask: a.ask, owed, resource, group, deadline, body: body.to_vec(), flags };
        self.relays.entries.insert((to, n), e);
        true
    }

    /// An `ANSWER` a member sent on `link`: to its relay entry, which it
    /// ends, and back to the client. One with no entry, late or unknown,
    /// is dropped.
    pub(crate) fn relayed(&mut self, k: Kept, bytes: &[u8], out: &mut NodeOut) {
        let body = &bytes[ix64(k.from)..ix64(k.to)];
        let mut keys = core::mem::take(&mut self.keys);
        let said = read_answer(k.flags, body, &mut keys).expect("kernel: an answer kept reads, as it did at the frame");
        self.keys = keys;
        let Some(e) = self.relays.entries.remove(&(k.link, said.ask)) else { return };
        if !self.resources.contains_key(&e.resource) {
            return;
        }
        if said.code == MOVED || said.code == NO_LEADER {
            // A relayed word never moves the leader known: Raft names one
            // for each copy from its start, and its word stands
            // (server/DESIGN.md 2.5; spec/SHELL.md 5.1, "Step 4's kernel
            // half, the picks").
            // `client-sessions.14`: a copy is forwarded once; the refusal
            // goes back and the client sends its next copy itself. Off,
            // the same copy goes again, to the server `moved` names or to
            // the same leader, and the entry stays (N4).
            if rule!("client-sessions.14", false, off = true) {
                self.again(k.link, e, out);
                return;
            }
        }
        // `route-forward.2`: a `moved` keeps its `where`. Off, it is lost
        // (N2).
        let moved_to = if said.code == MOVED { rule!("route-forward.2", said.moved_to, off = Some("")) } else { None };
        let back = Said { ask: e.ask, moved_to, check: None, ..said };
        self.answer_with(e.origin, &back, e.owed.then_some(e.resource), out);
    }

    /// N4's off form: forwards `e`'s copy again, to the leader known, or on
    /// `link` when none is known or its link is down.
    fn again(&mut self, link: u32, e: Relay, out: &mut NodeOut) {
        let leader =
            self.resources[&e.resource].groups[wire::num::ix(u32::from(e.group))].as_ref().and_then(|h| h.leader);
        let to = leader
            .filter(|&l| l != self.me)
            .and_then(|l| self.links.member(&self.cluster[wire::num::ix(l)].id))
            .unwrap_or(link);
        let mut keys = core::mem::take(&mut self.keys);
        let a = read_ask(e.flags, &e.body, &mut keys).expect("kernel: a kept ask reads, as it did at the frame");
        self.keys = keys;
        self.forward(to, e.origin, e.flags, &e.body, &a, e.owed, e.resource, e.group, out);
    }

    /// At a tick, each entry whose deadline is at or before now is answered
    /// `unknown` and ends (`route-forward.3`): the leader may have taken
    /// the copy.
    pub(crate) fn deadlines(&mut self, out: &mut NodeOut) {
        let now = self.now;
        if self.relays.entries.values().all(|e| e.deadline > now) {
            return;
        }
        self.unsaid(|_, e| e.deadline <= now, out);
    }

    /// In a step in which a member's link went down, each entry sent on a
    /// link that is down is answered `unknown` at once and ends: its
    /// answer can come on no other link (server/DESIGN.md 2.5, "The
    /// leader's link down").
    pub(crate) fn leader_gone(&mut self, out: &mut NodeOut) {
        let mut down: Vec<u32> = self.relays.entries.keys().map(|&(to, _)| to).collect();
        down.dedup();
        down.retain(|&to| !self.links.is_up(to));
        if !down.is_empty() {
            self.unsaid(|to, _| down.contains(&to), out);
        }
    }

    /// Ends each entry `ends` names, by its member link, with `unknown`.
    fn unsaid(&mut self, ends: impl Fn(u32, &Relay) -> bool, out: &mut NodeOut) {
        let mut due = Vec::new();
        self.relays.entries.retain(|&(to, _), e| {
            let ends = ends(to, e);
            if ends {
                due.push((e.origin, e.ask, e.owed, e.resource));
            }
            !ends
        });
        // Off, `retry` (142), as if the copy surely was not taken (N3).
        let code = rule!("route-forward.3", UNKNOWN, off = 142);
        for (origin, ask, owed, resource) in due {
            let owed = (owed && self.resources.contains_key(&resource)).then_some(resource);
            self.answer_code(origin, ask, code, owed, out);
        }
    }
}
