//! The routing of asks and the answers out (server/DESIGN.md 2.5, "An ask"
//! and "Answers out").
//!
//! Each `ASK` of a frame, in the order its messages came, is checked
//! (`wrong-cluster` for a check that fails), then routed by its slot to the
//! group its layout names: judged there when this copy leads, forwarded
//! once on the leader's member link when it came from a client and the
//! leader is known (`relay.rs`), and else refused at once, `moved` naming
//! the leader known or `no-leader` (`route-forward.1`). The asks for one
//! group are judged together after the frame's last message.
//!
//! Each answer a group gives goes as an `ANSWER` on its reply's link, a
//! refusal too (`slot-table.3`), with field 12 when the ask's check passed.
//! The kernel's own codes go as they are, its `bad-shape` below bytes
//! (V5-50) among them. Its `LEFT_OUT`, which no `ANSWER` carries and which
//! is never logged, goes as `bad-shape` only on a session's first send,
//! where the client reads that as left out; a resend's, and an ask's on a
//! deriver's stream, get no answer, the strict reading (V5-51;
//! server/DESIGN.md 2.5; crates/kernel/DESIGN.md 2.5). A `moved` naming no
//! server goes as `no-leader`.
//!
//! A server's own asks (server/DESIGN.md 2.10), from call 1, are routed
//! here as a client's, on local link 0, which Node names with bit 31 set
//! ([`LOCAL`]); an answer to one goes up as a kind 9 item, not on a link. A
//! bare mark is routed by the slot it carries.
//!
//! A call (server/DESIGN.md 2.9) is routed by its path's slot: judged alone
//! at the leader, after the asks that came before it, its `ASK` kept until
//! a take hands it up as kind 2; forwarded once or refused as a write is. Its
//! end carries its value or its reason.
//!
//! A root call, whose path holds no row step, is taken at once on any
//! server where its resource is open: no group judges it and it is never
//! forwarded. It goes up as kind 2 as a path call does, and its end
//! is answered at once (`line.rs`). An own call
//! from the line is routed as a client's, so a handler's nested call needs
//! nothing more.
//!
//! A tied write (spec/SURFACE.md 5.17) of a session its thread neither
//! knows nor saw lapse is answered `retry` before any group judges it
//! (`presence-rows.5`; `sessions.rs`).

use alloc::string::String;
use alloc::vec::Vec;

use rule::rule;
use wire::answer::{put_answer, put_check_answer, put_granted, Answer as Said, Group as CheckGroup, Member, Run};
use wire::answer::{Grant, DONE, NO_LEADER_HINT, WRONG_CLUSTER};
use wire::ask::{ask as read_ask, Ask, AskKind, AskParts, Check, Item};
use wire::code::{BAD_PATH, DROPPED, METHODS_ONLY, RETRY};
use wire::frame::{self, ANSWER, ASK, CAP, CREDIT, END, HEAD, SUB};
use wire::line::call::OPEN;
use wire::line::item;
use wire::link::Role;
use wire::num::{ix, ix64, len32, len64, put_u32, put_varint};
use wire::record::MARK_STREAM;
use wire::slot::{slot_group, SLOTS, SLOT_MASK, SPLIT};
use wire::tape::{called, Event};
use wire::value::TEXT;
use wire::Reader;

use crate::consensus::Drive;
use crate::drops::Late;
use crate::effect::{Reply, Span};
use crate::handoff::HeldAhead;
use crate::input::{Ask as Judged, CallAsk, Input};
use crate::judge::LEFT_OUT;
use crate::lead::{MOVED, NO_LEADER, UNKNOWN};
use crate::line::item;
use crate::link::{self, BAD_SHAPE, VERSION};
use crate::node::{Node, NodeOut, LOCAL};
use crate::resource::Held;
use crate::sessions::LAPSE_LINK;

/// Bit 0 of a reply's tag: the answer carries field 12.
const OWED: u32 = 1;

/// Bit 1: the ask is a write, whose answer carries its group's grant
/// (field 14; spec/SURFACE.md 5.19 pick 11).
const WRITE: u32 = 2;

/// The retry-after, in milliseconds, of the `retry` that answers a check
/// of a name the journal held but this server has not opened yet
/// (spec/HEAL.md 2.13, "An open that comes too early").
pub const EARLY_MS: u64 = 100;

/// The retry-after, in milliseconds, of the `retry` of an ask of a group on its
/// way between two starts of a root (spec/DISK.md 2.14), or whose first line of
/// a drop is not committed yet (spec/DROP.md 2).
pub const COMING_MS: u64 = 10;

/// How long, in milliseconds, the ends and ties a dropped batch put back
/// wait for a commit before they are sealed again without one. A commit
/// makes room under Raft's cap, from the next step on; a transfer given up
/// brings none.
pub(crate) const DROPPED_MS: u64 = 1_000;

impl Held {
    /// Whether a group may seal: this copy leads it and no sealed batch
    /// waits for its place. One whose batch Raft dropped seals only for
    /// asks judged since, until the step after a commit or [`DROPPED_MS`].
    /// The ends and ties the drop put back would make the same batch,
    /// dropped again without end (`writer-judging.11`), and each drop folds
    /// the whole uncommitted log again, so not each step may try.
    pub(crate) fn again(&self) -> bool {
        self.term.is_some() && !self.waits && (self.dropped.is_none() || self.g.open.count > 0)
    }
}

/// `v` emptied, its room kept.
fn cleared<T>(mut v: Vec<T>) -> Vec<T> {
    v.clear();
    v
}

impl Node {
    /// The step's end lets its touched resources go, but those with a batch
    /// dropped. Once the wait after the drop is over, the next step seals
    /// what the drop put back ([`Held::again`]).
    pub(crate) fn touched_end(&mut self) {
        let Node { touched, resources, now, .. } = self;
        touched.retain(|n| {
            let mut dropped = false;
            for h in resources.get_mut(n).into_iter().flat_map(|r| r.groups.iter_mut().flatten()) {
                dropped |= h.dropped.is_some();
                h.dropped = h.dropped.filter(|at| *now < *at);
            }
            dropped
        });
    }

    /// Routes the last frame's asks, takes its answers to the relays and
    /// its `SUB`s and `END`s to `flow`, in the order they came; then each
    /// group with asks judges them.
    pub(crate) fn route(&mut self, out: &mut NodeOut) {
        let (bytes, spans) = self.links.lend();
        let mut judge: Vec<(u64, u16, Judged<'_>)> = Vec::new();
        for k in &spans {
            let body = &bytes[ix64(k.from)..ix64(k.to)];
            match k.verb {
                ANSWER => {
                    self.relayed(*k, &bytes, out);
                    continue;
                }
                SUB | END | CREDIT => {
                    self.remote_sub(k.link, k.verb, k.flags, body, out);
                    continue;
                }
                // A member's Raft verb goes to its copy
                // after the routing.
                v if crate::consensus::verbs::is_verb(v) => continue,
                // A member's group record, for the home group's leader.
                _ if wire::system::is_system_ask(body) => {
                    self.system_ask_in(k.link, k.flags, body, out);
                    continue;
                }
                _ => {}
            }
            let a = read_ask(k.flags, body, &mut self.keys).expect("kernel: an ask kept reads, as it did at the frame");
            self.ask(k.link, k.flags, body, &a, &mut judge, out);
        }
        self.judge(&judge, out);
        drop(judge);
        self.links.lend_back(bytes, spans);
    }

    /// Steps group `group` of the resource numbered `number` with an ask
    /// or a step's question, `open` the panic's text for a resource not open. The
    /// door is given the batches the group's copy holds whole in Raft's
    /// log, sealed and not yet applied, which the judge reads for the value
    /// at the log end (DESIGN 2.5, and every value check, spec/SURFACE.md
    /// 5.6): a handle to each, no byte copied; on `#sessions`, those of the
    /// entries kept for a lapse too. First the group's W is set
    /// to the step's writer time (`Group::clocked`), which a ttl, a touch
    /// and an `expired` guard count from.
    pub(crate) fn step_judged(&mut self, number: u64, group: u16, input: Input<'_>, open: &str) {
        self.touch(number);
        let clock = self.writer_clock();
        let r = self.resources.get_mut(&number).expect(open);
        let g = &mut r.groups[ix(u32::from(group))].as_mut().expect(crate::resource::HELD).g;
        g.clocked(clock);
        match self.drive.as_ref().and_then(|d| d.held((r.id, group))) {
            Some(log) if self.sessions.is(number) => {
                let held = HeldAhead { kept: self.lapse.kept_in(group), log };
                g.step_held(&mut r.chunks, input, &held, &mut self.fx);
            }
            Some(log) => g.step_held(&mut r.chunks, input, &log, &mut self.fx),
            None => g.step(&mut r.chunks, input, &mut self.fx),
        }
    }

    /// Each group with asks in `judge` judges them, in resource and group
    /// order, the asks of a group in the order they came; then its answers
    /// go out.
    pub(crate) fn judge(&mut self, judge: &[(u64, u16, Judged<'_>)], out: &mut NodeOut) {
        let mut groups: Vec<(u64, u16)> = judge.iter().map(|j| (j.0, j.1)).collect();
        groups.sort_unstable();
        groups.dedup();
        let mut asks = Vec::new();
        for (number, group) in groups {
            asks.clear();
            asks.extend(judge.iter().filter(|j| j.0 == number && j.1 == group).map(|j| j.2));
            self.judge_group(number, group, &asks, "kernel: a resource routed to is open", out);
        }
    }

    /// Where a client of a table that the server at `holder` holds, `""`
    /// for none known, is sent: there. This server's own address, which a
    /// dead start's record from another computer may name, sends nobody
    /// anywhere (spec/DISK.md 2.10).
    pub(crate) fn moved_to<'s>(&self, holder: &'s str) -> Option<&'s str> {
        Some(holder).filter(|h| !h.is_empty() && *h != self.address_of(self.me))
    }

    /// What ask `ask` for a table that the server at `holder` holds is told
    /// (spec/DISK.md 2.10): `moved` there, after the wait of an early
    /// `retry`, so a client that two servers send to each other goes round
    /// no faster, or at once where its rows here go on (`on`), since that
    /// holder's `start` was read; `retry` when that is nowhere.
    fn sent_on<'s>(&self, ask: u64, holder: &'s str, on: bool) -> Said<'s> {
        let to = self.moved_to(holder);
        let code = if to.is_some() { MOVED } else { RETRY };
        let wait = (!on || to.is_none()).then_some(EARLY_MS);
        Said { moved_to: to, retry_after: wait, ..said(ask, code) }
    }

    /// The table open here that an ask's check names, or else its id.
    pub(crate) fn found(&self, check: Option<Check<'_>>, id: &[u8; 16]) -> Option<u64> {
        let Some(c) = check else { return self.ids.get(id).copied() };
        let number = self.names.get(c.name).copied()?;
        let same = *id == [0; 16] || *id == self.resources[&number].id;
        (c.version == VERSION && c.incarnation == 0 && same).then_some(number)
    }

    /// The ask `what`, whose table is not open here, is told so.
    pub(crate) fn not_open(
        &mut self,
        what: (u32, u64, Late),
        check: Option<Check<'_>>,
        id: &[u8; 16],
        out: &mut NodeOut,
    ) {
        let (link, ask, _) = what;
        if self.early(link, check, id) {
            // An open that waits for a table a live server holds sends
            // the client there (spec/DISK.md 2.10).
            let holder: String = check.and_then(|c| self.opens.holder(c.name)).unwrap_or_default().into();
            self.answer_with(link, &self.sent_on(ask, &holder, false), None, None, out);
        } else if *id != [0; 16] {
            // The table it had, maybe dropped since (spec/DROP.md 2).
            self.late(id, what, out);
        } else {
            self.answer_code(link, ask, WRONG_CLUSTER, None, out);
        }
    }

    /// The ask `(link, number)` of a table lost: the client goes to the
    /// server that holds it, if one lives (spec/DISK.md 2.6), but for one
    /// that can be answered `here` while the table is followed (2.13).
    /// Whether it was answered so.
    pub(crate) fn lost_says(
        &mut self,
        number: u64,
        (link, ask): (u32, u64),
        here: bool,
        owed: bool,
        out: &mut NodeOut,
    ) -> bool {
        let lost = self.resources[&number].lost.as_ref();
        let Some(l) = lost.filter(|l| !here || !l.goes_on()) else { return false };
        let on = l.goes_on();
        let holder = self.holder_of(number).map(String::from);
        let said = match holder.as_deref() {
            Some(holder) => self.sent_on(ask, holder, on),
            None if on => coming(ask),
            None => said(ask, NO_LEADER),
        };
        self.answer_with(link, &said, owed.then_some(number), None, out);
        true
    }

    /// Group `group` of the resource numbered `number` judges `asks`, and
    /// their answers go out; `open` is as [`Node::step_judged`]'s. An ask
    /// that does not fit what is left of the open batch stops the step
    /// (`links.4`): the group seals, and the asks from it on are stepped
    /// again, into the next batch.
    #[inline]
    pub(crate) fn judge_group(&mut self, number: u64, group: u16, asks: &[Judged<'_>], open: &str, out: &mut NodeOut) {
        let mut from = 0;
        loop {
            self.step_judged(number, group, Input::Asks(&asks[from..]), open);
            let full = self.fx.full;
            self.answers(number, group, None, out);
            let Some(at) = full else { break };
            from += ix(at);
            self.seal_full(number, group, out);
        }
    }

    /// One ask, from `link`: its check, its kind, its slot, and where it
    /// goes (server/DESIGN.md 2.5, "An ask", steps 1 to 7). A write or a
    /// bare mark for a group this copy leads joins `judge`. A local `link`,
    /// bit 31 set, is the line's: an own ask.
    pub(crate) fn ask<'b>(
        &mut self,
        link: u32,
        flags: u8,
        body: &'b [u8],
        a: &Ask<'b>,
        judge: &mut Vec<(u64, u16, Judged<'b>)>,
        out: &mut NodeOut,
    ) {
        // 1. The resource check, or field 3's id.
        let found = self.found(a.check, &a.resource);
        let dead = self.drops.shut(found);
        let Some(number) = found else {
            self.not_open((link, a.ask, Late::Ask), a.check, &a.resource, out);
            return;
        };
        let owed = a.check.is_some();
        // One followed is open here: its check is answered and its root calls
        // run, and the app's own asks go to the holder from here (2.13; step
        // 6).
        let root = a.kind == AskKind::Call && a.rows.slot(SLOT_MASK).is_none();
        let here = link & LOCAL != 0 || a.kind == AskKind::Hint || root;
        if self.lost_says(number, (link, a.ask), here, owed, out) {
            return;
        }
        let r = &self.resources[&number];
        // One that is being dropped. An ask that names no id is a new open's:
        // it waits for the table to be gone (spec/DROP.md 2).
        if dead {
            let code = if a.resource == [0; 16] { RETRY } else { DROPPED };
            self.answer_with(
                link,
                &Said { retry_after: (code == RETRY).then_some(EARLY_MS), ..said(a.ask, code) },
                None,
                None,
                out,
            );
            return;
        }
        // One whose log says other rows than this server's open closes here.
        if r.differs() {
            self.answer_code(link, a.ask, NO_LEADER, owed.then_some(number), out);
            return;
        }
        // Each key has a row of as many steps as the log says, whoever
        // leads; no record, as below.
        if rule!("resource-shape.1", !r.shape.is_in(a.fits), off = false) {
            self.answer_code(link, a.ask, BAD_PATH, owed.then_some(number), out);
            return;
        }
        // 2. A hint: done, with field 12.
        if a.kind == AskKind::Hint {
            self.answer_code(link, a.ask, DONE, owed.then_some(number), out);
            return;
        }
        // 3. A bare mark goes by the output slot it carries, as a write by
        // its partition's slot. A call goes by its path's slot, its row
        // key's first step; a root call, with no row step, is taken here at
        // once. A write is told apart here too: its answer carries its
        // group's grant, a mark's and a call's none.
        let parts = a.parts();
        let (slot, write) = match (a.kind, &parts) {
            (AskKind::Call, _) => match a.rows.slot(SLOT_MASK) {
                Some(slot) => (slot, false),
                None => {
                    self.take_root(number, link, flags, body, a.ask, owed);
                    return;
                }
            },
            (_, Some(AskParts { item: Item::Write(w), .. })) => (w.change.slot(SLOT_MASK), true),
            (_, Some(AskParts { item: Item::Mark(slot), .. })) => (*slot, false),
            (_, None) => return,
        };
        // 4. The slot and its group.
        let group = slot_group(slot);
        let r = &self.resources[&number];
        // `methods-only`: a client's plain write or mark where this server
        // has methods, whoever leads; no record (spec/METHODS.md pick 19).
        if !r.methods.is_empty()
            && parts.is_some()
            && link & LOCAL == 0
            && self.links.role(link) == Some(Role::Client)
            && ((write && rule!("write-surface.14", true, off = false))
                || (!write && rule!("write-surface.15", true, off = false)))
        {
            let names = r.methods.clone();
            let answer = Said { reason: Some(&names), ..said(a.ask, METHODS_ONLY) };
            self.answer_with(link, &answer, owed.then_some(number), None, out);
            return;
        }
        let h = r.groups[ix(u32::from(group))].as_ref().expect(
            "kernel: an ask for the other group's slot on a thread is the hub's fault: it routes each ask by its \
             slot (spec/SHELL.md 2.15)",
        );
        // 5. This copy leads: the judge, a write with the frame's other
        // asks, a call alone.
        if h.term.is_some() {
            // `raft-leader-transfer.2` (no switch, server/DESIGN.md 4.4):
            // while this copy's Raft hands its leadership on, a write is
            // refused `moved`, naming the target, never dropped or held.
            let to = self.drive.as_ref().expect(crate::node::IN).transferee((self.resources[&number].id, group));
            if to.is_some() && parts.is_some() {
                self.elsewhere(link, a.ask, to, owed.then_some(number), out);
                return;
            }
            // The group is on its way to another start of this root.
            if self.gives(number, parts.is_none()) {
                self.answer_with(link, &coming(a.ask), owed.then_some(number), None, out);
                return;
            }
            // Under `Threads::Group`, an attempt of a session whose lapse is
            // coming is held, unjudged, until form 7 (`client-sessions.5`;
            // spec/SHELL.md 2.15). Under `one` none is held. One on
            // `#sessions` itself never is: a lapse is fed to every other
            // resource's groups, and a thread may hold both (spec/SHELL.md
            // 2.15).
            if self.lapse.holds(a.stream) && !self.sessions.is(number) {
                self.lapse.held.push((number, link, flags, body.to_vec()));
                return;
            }
            // A tied write of a session this thread neither knows nor saw
            // lapse is `retry`, judged by no group and logged nowhere: its
            // register is one apply behind (`presence-rows.5`; spec/SURFACE.md
            // 5.17 pick 3). Off, it goes on to the judge.
            if a.tied && rule!("presence-rows.5", !self.takes_tie(a.stream), off = false) {
                self.answer_code(link, a.ask, RETRY, owed.then_some(number), out);
                return;
            }
            let reply =
                Reply { link, tag: OWED * u32::from(owed) + WRITE * u32::from(write), ask: a.ask, session: a.stream };
            // A write the app checks waits for its check (`app-judging.2`;
            // `checks.rs`). Off, it is judged as any other.
            if rule!("app-judging.2", self.resources[&number].checked, off = false) {
                let checked = |p: &AskParts<'_>| matches!(p.item, Item::Write(w) if !w.marked);
                if parts.as_ref().is_none_or(checked) && self.waits((number, slot), write, reply, flags, body) {
                    return;
                }
            }
            match parts {
                Some(parts) => judge.push((number, group, Judged { reply, parts })),
                None => self.take_call(number, group, reply, flags, body, a, judge, out),
            }
            return;
        }
        let leader = h.leader.filter(|&l| l != self.me);
        // 6. Another leads, known, and the ask came from a client or the
        // line: forward it once on the leader's member link, or on the link
        // to the start of this root that holds the table followed.
        // A copy whose forwarded message would pass the frame's cap is not
        // forwarded, and goes to step 7.
        if link & LOCAL != 0 || self.links.role(link) == Some(Role::Client) {
            if let Some(to) = self.followed_on(number).or_else(|| leader.and_then(|l| self.link_of(l))) {
                if self.forward(to, link, flags, body, a, owed, number, group, out) {
                    return;
                }
            }
        }
        // 7. `route-forward.1`: refused at once, never dropped nor held.
        // Off, dropped with no answer (N1).
        if rule!("route-forward.1", false, off = true) {
            return;
        }
        self.elsewhere(link, a.ask, leader, owed.then_some(number), out);
    }

    /// Ask `ask` refused here, as [`Node::answer_with`] sends it: `moved`,
    /// naming server `to`, or `no-leader` with none.
    pub(crate) fn elsewhere(&mut self, link: u32, ask: u64, to: Option<u32>, owed: Option<u64>, out: &mut NodeOut) {
        let address = to.map(|n| String::from(self.address_of(n)));
        let code = if to.is_some() { MOVED } else { NO_LEADER };
        self.answer_with(link, &Said { moved_to: address.as_deref(), ..said(ask, code) }, owed, None, out);
    }

    /// A call for group `group` of resource `number`, which this copy
    /// leads (server/DESIGN.md 2.9, "In Node", item 2): the asks routed
    /// before it are judged first, in the order they came, then the call
    /// alone. Its whole `ASK` message is kept by its link and ask number
    /// until a take hands it up or an answer to it leaves.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn take_call<'b>(
        &mut self,
        number: u64,
        group: u16,
        reply: Reply,
        flags: u8,
        body: &[u8],
        a: &Ask<'_>,
        judge: &mut Vec<(u64, u16, Judged<'b>)>,
        out: &mut NodeOut,
    ) {
        self.judge(judge, out);
        judge.clear();
        self.ups.insert((reply.link, reply.ask), (number, whole_ask(flags, body)));
        let call = CallAsk {
            reply,
            stream: a.stream,
            number: a.number,
            floor: a.floor,
            copy: a.copy,
            before: a.before,
            rows: a.rows,
        };
        // A call that does not fit what is left of the open batch waits for
        // the seal, and is stepped again (`links.4`).
        loop {
            self.touch(number);
            let r = self.resources.get_mut(&number).expect("kernel: a resource routed to is open");
            r.groups[ix(u32::from(group))].as_mut().expect(crate::resource::HELD).g.step(
                &mut r.chunks,
                Input::Call(call),
                &mut self.fx,
            );
            let full = self.fx.full;
            self.answers(number, group, None, out);
            if full.is_none() {
                break;
            }
            self.seal_full(number, group, out);
        }
    }

    /// A root call of resource `number`, from `link` (server/DESIGN.md 2.9,
    /// "A root call"): taken at once, on any server, with no group and no
    /// leader. It is kept by its link and ask number, with whether its
    /// answer owes field 12, until its end of group "none" or a close; its
    /// whole `ASK` message waits with the calls to go up, after its
    /// resource's kind 10.
    fn take_root(&mut self, number: u64, link: u32, flags: u8, body: &[u8], ask: u64, owed: bool) {
        self.roots.insert((link, ask), (number, owed));
        self.going.push((number, link, ask, whole_ask(flags, body)));
    }

    /// The answers the last group step of resource `number` gave, out:
    /// each on its reply's link, a call's end with its value or its reason.
    pub(crate) fn answers(&mut self, number: u64, group: u16, d: Option<&Drive>, out: &mut NodeOut) {
        if self.fx.answers.is_empty() {
            return;
        }
        let answers = core::mem::take(&mut self.fx.answers);
        // One grant for the step's answers to writes, read and its bytes
        // made once, from the group's Raft as it stands
        // (`admission-credits.3`): Node's, or, while it is out, the one
        // handed down.
        let key = answers.iter().any(|a| a.reply.tag & WRITE != 0).then(|| (self.resources[&number].id, group));
        let grant = key.and_then(|k| d.or(self.drive.as_ref())?.grant(k)).map(Grant::new);
        let grant = grant.as_ref();
        let ends = core::mem::take(&mut self.fx.ends);
        let retold = core::mem::take(&mut self.fx.retold);
        let results = core::mem::take(&mut self.fx.results);
        let bytes = |s: Span| &results[ix(s.at)..ix(s.at + s.len)];
        // At a door not yet closed for good, `retry` waits for its line.
        let shut = self.resources[&number].groups[ix(u32::from(group))].as_ref().is_some_and(|h| h.g.is_shut());
        let (mut ended, mut told) = (ends.iter().peekable(), retold.iter().peekable());
        for (i, a) in (0u32..).zip(&answers) {
            let end = ended.next_if(|e| e.answer == i);
            // A repeat whose first answer said more waits for the entry that
            // has it, or comes again when too many wait.
            let late = told.next_if(|t| t.answer == i);
            let again = crate::Answer::plain(a.reply, a.copy, RETRY);
            let a = match late {
                Some(t) if self.retell_later((number, group, t.at), *a, bytes(t.plan)) => continue,
                Some(_) => &again,
                None => a,
            };
            // The lapse writer's own answers go to it alone.
            if a.reply.link == LAPSE_LINK {
                self.lapse_answer(a);
                continue;
            }
            // A call answered before a take handed it up goes up no more.
            self.ups.remove(&(a.reply.link, a.reply.ask));
            self.going.retain(|g| (g.1, g.2) != (a.reply.link, a.reply.ask));
            // `slot-table.3`: a refusal a leader gives goes as an answer.
            // Off, it is not sent (N5).
            if rule!("slot-table.3", false, off = a.code != DONE) {
                continue;
            }
            let (code, server) = match (a.code, a.server) {
                // `LEFT_OUT` is never logged, and the client reads
                // `bad-shape` as left out only on a session's first send.
                // Elsewhere no answer, as V5-51 keeps until slice 1's end
                // (server/DESIGN.md 2.5; the kernel page's 2.5).
                (LEFT_OUT, _) if a.copy == 0 && a.reply.session & MARK_STREAM == 0 => (BAD_SHAPE, None),
                (LEFT_OUT, _) => continue,
                (MOVED, Some(n)) => (MOVED, Some(n)),
                (MOVED, None) => (NO_LEADER, None),
                (c, _) => (c, None),
            };
            let address = server.map(|n| String::from(self.address_of(n)));
            // A call's end: its return value with done, its reason, a text,
            // with a refusal (2.9, "In Node", item 7). A write's: what it
            // made with done, else the place of a batch's write refused.
            let value = end.map(|e| bytes(e.value));
            let write = a.reply.tag & WRITE != 0;
            let said = Said {
                version: a.version,
                current: a.current,
                skipped: a.skipped,
                moved_to: address.as_deref(),
                result: value.filter(|_| code == DONE),
                reason: value.filter(|_| code != DONE && !write).map(reason),
                item: value.filter(|_| code != DONE && write).and_then(|v| Reader::new(v).varint().ok()),
                places: end.map(|e| bytes(e.places)).filter(|p| !p.is_empty()),
                ..said(a.reply.ask, code)
            };
            let owed = (a.reply.tag & OWED != 0).then_some(number);
            // The words of a check that refused it.
            let why = self.checks.reason(&a.reply, code);
            let said = Said { reason: said.reason.or(why.as_deref()), ..said };
            let wait = (shut && code == RETRY).then_some(COMING_MS);
            let said = Said { retry_after: wait.or(said.retry_after), ..said };
            self.answer_with(a.reply.link, &said, owed, grant.filter(|_| write), out);
        }
        let late = !retold.is_empty();
        self.fx.answers = cleared(answers);
        self.fx.ends = cleared(ends);
        self.fx.retold = cleared(retold);
        self.fx.results = cleared(results);
        if late {
            self.retell_near(number, group);
            self.answers(number, group, d, out);
        }
    }

    /// Whether `a`'s check, failed here, names a name not open here whose
    /// id the dir held at boot, or whose open waits for its id, so its open
    /// comes too early (spec/HEAL.md 2.13): a check this server would pass
    /// once the name opens, with field 3 zero or that id. A member's
    /// forward carries no check (`relay.rs`), and is early whatever id it
    /// names: the server that sent it has it open, and this one has not yet
    /// or has no more. A client's id alone will not do, since the client
    /// may be of another cluster. A search, with no allocation and no disk
    /// read.
    fn early(&self, link: u32, check: Option<Check<'_>>, id: &[u8; 16]) -> bool {
        let Some(c) = check else {
            return self.links.role(link) == Some(Role::Member);
        };
        c.version == VERSION && c.incarnation == 0 && self.opens.early(c.name, id)
    }

    /// The front's record of line call `call` (tape kind 24): an open or
    /// a close, as the hub numbers them (`opens.rs`).
    pub(crate) fn called(&mut self, call: u8, input: &[u8], out: &mut NodeOut) {
        if call != OPEN {
            return;
        }
        let bad = "kernel: a call 8 whose input does not read is the caller's fault (server/DESIGN.md 2.5)";
        match called(call, input).expect(bad) {
            Event::Open { name, options } => self.front_called(Some((name, options)), None, out),
            Event::Close { resource } => self.front_called(None, Some((resource, false)), out),
            Event::Dropped { resource } => self.front_called(None, Some((resource, true)), out),
            _ => panic!("{bad}"),
        }
    }

    /// An answer of `code` alone to ask `ask` on `link`, with field 12 for
    /// resource `owed` when given.
    pub(crate) fn answer_code(&mut self, link: u32, ask: u64, code: u8, owed: Option<u64>, out: &mut NodeOut) {
        self.answer_with(link, &said(ask, code), owed, None, out);
    }

    /// `said` as an `ANSWER` on `link`, with field 12 for resource `owed`
    /// when given, but never on `wrong-cluster`, and field 14, `grant`,
    /// when given, but never on a local link: the server's line has no
    /// limit (spec/SURFACE.md 5.19 pick 11). One for a link that is not
    /// up goes nowhere. One on a local link goes up as a kind 9 item: the
    /// local link, the ask number, then the whole `ANSWER` message
    /// (server/DESIGN.md 2.10).
    pub(crate) fn answer_with(
        &mut self,
        link: u32,
        said: &Said<'_>,
        owed: Option<u64>,
        grant: Option<&Grant>,
        out: &mut NodeOut,
    ) {
        let local = link & LOCAL != 0;
        if !local && !self.links.is_up(link) {
            return;
        }
        let mut check = core::mem::take(&mut self.check);
        let mut msg = core::mem::take(&mut self.msg);
        msg.clear();
        let owed = owed.filter(|_| said.code != WRONG_CLUSTER);
        if let Some(number) = owed {
            check.clear();
            self.put_check(number, &mut check);
        }
        let read =
            owed.map(|_| Reader::new(&check).check_answer().expect("kernel: a check's answer Node writes reads"));
        let a = Said { check: read, ..*said };
        put_granted(&mut msg, &a, grant.filter(|_| !local)).expect("kernel: an answer fits a message");
        // Only a relayed answer can pass the frame's cap: the leader's,
        // with a long text or result, and the client's ask number and field
        // 12 put on it. It goes back as `unknown`, never wrong when the copy
        // may have been taken.
        if !fits(&msg) {
            msg.clear();
            put_answer(&mut msg, &Said { check: read, ..self::said(a.ask, UNKNOWN) })
                .expect("kernel: an answer fits a message");
        }
        if local {
            item(&mut self.answered, item::ANSWERS, |b| {
                put_u32(b, link & !LOCAL);
                put_varint(b, a.ask);
                b.extend_from_slice(&msg);
            });
        } else {
            self.send(link, &msg, out);
        }
        self.msg = msg;
        self.check = check;
    }

    /// The address of the server known to lead group `g` of resource `number`,
    /// or of the other live server of this folder that holds it: as its copy
    /// here knows, or, under `Threads::Group`, as the other group's thread
    /// last handed it as form 1 (spec/SHELL.md 2.15). This server only while
    /// this copy leads: a relayed `moved` can name it before its `Gained`
    /// comes.
    fn led_at(&self, number: u64, g: u16) -> Option<&str> {
        let r = &self.resources[&number];
        let (leader, holder) = match &r.groups[ix(u32::from(g))] {
            Some(h) => (h.leader.filter(|&l| l != self.me || h.term.is_some()), self.holder_of(number)),
            None => (r.other.leader.and_then(|(_, l)| l), Some(&*r.other.holder).filter(|a| !a.is_empty())),
        };
        leader.map(|l| self.address_of(l)).or(holder)
    }

    /// Resource `number`'s check answer (SHAPES 7.5 field 12): its id,
    /// version 1, incarnation 0, the layout's two runs, and both groups of
    /// incarnation 0 with each host that has a row, in rising peer id
    /// (HEAL 2.1), this one with each live server of its folder (spec/DISK.md
    /// 2.14), and the leader known's place among them, or 255.
    fn put_check(&self, number: u64, out: &mut Vec<u8>) {
        let r = &self.resources[&number];
        let mut members: Vec<Member<'_>> = Vec::new();
        for (n, m) in self.by_peer.iter().filter_map(|&n| Some((n, self.machines.get(n)?))) {
            let (peer, id) = (m.peer, m.who.map_or([0; 16], |w| w.name));
            let beside = self.beside.iter().filter(|_| n == self.me);
            let mut all: Vec<&str> = beside.map(|a| &**a).chain([&*m.address]).collect();
            all.sort_unstable();
            all.dedup();
            members.extend(all.into_iter().map(|address| Member { peer, id, address }));
        }
        let hint = |g| {
            let at = self.led_at(number, g).and_then(|a| members.iter().position(|m| m.address == a));
            at.and_then(|p| u8::try_from(p).ok()).unwrap_or(NO_LEADER_HINT)
        };
        let group = |number| CheckGroup { number, incarnation: 0, members: &members, leader: hint(number) };
        put_check_answer(out, &r.id, (VERSION, 0), &LAYOUT, &[group(0), group(1)], r.shape);
    }

    /// Puts `msg`, one whole message, in this step's frame to `link`, or in
    /// a new one when it would pass the frame's cap. One for a link that is
    /// not up goes nowhere.
    ///
    /// # Panics
    /// When `msg` alone passes the frame's cap: a frame past it is never
    /// sealed, and every caller checks with [`fits`] first.
    pub(crate) fn send(&mut self, link: u32, msg: &[u8], out: &mut NodeOut) {
        assert!(fits(msg), "kernel: a message past the frame's cap is never sealed (server/DESIGN.md 2.5)");
        if !self.links.is_up(link) {
            return;
        }
        let f = self.sending.entry(link).or_default();
        if f.is_empty() {
            frame::begin(f);
        } else if len64(f) - u64::from(HEAD) + len64(msg) > u64::from(CAP) {
            let mut full = core::mem::take(f);
            link::seal(&mut full, &[]);
            out.frames.push((link, full));
            frame::begin(f);
        }
        f.extend_from_slice(msg);
    }
}

/// An `ASK` message whole, as kind 2 carries it: its verb, its flags, its
/// body's length and its body.
fn whole_ask(flags: u8, body: &[u8]) -> Vec<u8> {
    let mut msg = Vec::with_capacity(body.len() + 6);
    msg.push(ASK);
    msg.push(flags);
    put_u32(&mut msg, len32(body).expect("kernel: an ask's body fits its length field"));
    msg.extend_from_slice(body);
    msg
}

/// Whether `msg`, one whole message, fits a frame alone: a frame's body is
/// at most the cap (SHAPES 7.1).
pub(crate) fn fits(msg: &[u8]) -> bool {
    len64(msg) <= u64::from(CAP)
}

/// A refusal's reason, a value, as an `ANSWER`'s field 9, a text: its text
/// when it is one, else an empty text (server/DESIGN.md 2.9). The value was
/// read strictly.
pub(crate) fn reason(value: &[u8]) -> &str {
    match value.split_first() {
        Some((&TEXT, rest)) => Reader::new(rest).text().unwrap_or(""),
        _ => "",
    }
}

/// The layout of every resource: group 0 holds slots 0 to 2,047, group 1
/// slots 2,048 to 4,095 (server/DESIGN.md 2.4).
pub(crate) const LAYOUT: [Run; 2] = [Run { first: 0, len: 2048, group: 0 }, Run { first: 2048, len: 2048, group: 1 }];

// The layout splits the slots where Node's groups do.
const _: () = assert!(SPLIT == 2048 && SLOTS == 4096);

/// What ask `ask` is told of a group on its way to its next holder.
fn coming<'a>(ask: u64) -> Said<'a> {
    Said { retry_after: Some(COMING_MS), ..said(ask, RETRY) }
}

/// An answer of `code` to ask `ask`, every other field empty: stage 0, and
/// on `wrong-cluster` home incarnation 0 (SHAPES 7.5 `ANSWER`), as every
/// name's is while the resource check in `ask` passes only incarnation 0.
pub(crate) fn said<'a>(ask: u64, code: u8) -> Said<'a> {
    Said { retry_after: crate::full::retry_after(code), ..Said::of(ask, code) }
}
