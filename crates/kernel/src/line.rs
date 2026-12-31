//! The line's calls as Node takes them (SHAPES 10.1; server/DESIGN.md 2.5
//! and 2.6).
//!
//! The line is how the main thread's JavaScript calls into the kernel. Each
//! call is one Node input, put on the tape before Node chooses where it goes
//! (`input-recorder.6`, in `node.rs`). The line checks each call's bytes
//! with the tape's reader before the step (spec/RECORDER.md 2.1), so
//! Node takes a call as given. A call that fills a buffer carries it, and
//! `NodeOut::line` says how many bytes it filled.
//!
//! **What each does.** A take gathers the items in server/DESIGN.md 2.5's
//! order and hands whole items (SHAPES 10.3). A read answers as of the last
//! take: forms 1 and 2 a row's, form 3 one partition's rows or the whole
//! resource's (group 0's places then group 1's, the cursor holding the
//! group above bit 32), form 4 the count of rows, both groups', form 5 a
//! name part's marks. A listen switches both groups' notices; an open makes
//! a resource's two groups, and a close forgets them and drops the root
//! calls Node keeps. Node does nothing with a drain, since the caller
//! copies the tape. A local subscription goes to `flow` on its local link
//! (`live.rs`), and a take gathers its batches and ends, kinds 1 and 11,
//! after the notices.
//!
//! **Call 1** holds entries of two sorts. An own ask is a local link `u32`,
//! then one whole `ASK` message, read strictly and routed as a client's ask
//! (`route.rs`); its answer comes up at a take as a kind 9 item, after the
//! notices and before the local readers' items. A hand-in is verb 0, flags
//! 0, its length and SHAPES 10.2's bytes, and goes to the group it names;
//! one of group "none" is a root call's end, read strictly and answered at
//! once on the call's link. A take hands each call a group took up as kind
//! 2, last, once its resource's kind 10 has gone.
//!
//! **Notices.** One with bit 2 carries, after its bytes, the row as the
//! last take left it, or the byte 0 for no row (SHAPES 10.6 field 5). A
//! group whose take gives rows to read again gives one kind 8 item in place
//! of its notices (SHAPES 10.3).

use alloc::string::String;
use alloc::vec::Vec;

use wire::answer::{Answer as Said, DONE};
use wire::ask::ask as read_ask;
use wire::frame::{flags_named, ASK};
use wire::hand::Outcome;
use wire::line::{health, item, HAND_IN_VERB, NOTES_VERB};
use wire::num::{ix, ix64, len64, put_u16, put_u32, put_u64, put_varint, varint_len};
use wire::slot::{slot_group, SLOT_MASK};
use wire::tape::{Event, Hand};
use wire::text::put_text;
use wire::value::{part, Part, FALSE, OBJECT};
use wire::version::put_position;
use wire::{Reader, Version};

use crate::chunks::Chunks;
use crate::effect::Span;
use crate::input::Input;
use crate::node::{made, HandTo, Held, Node, NodeOut, Resource, LOCAL};
use crate::route::{reason, said, LAYOUT};

/// The one local link call 1 serves in slice 1, as call 3 does.
const LINE_LINK: u32 = 0;

/// The room a pass keeps for its end: the 0, and the place to go on from,
/// below 2^33 as a `varint` of 5 bytes at most (SHAPES 10.1 call 6, form
/// 3).
const PASS_END: u64 = 6;

/// What a question's words take at most, but a look's rows: a refusal's, and
/// for each write an op's result (SHAPES 10.2).
const SAID_ROOM: u64 = 32;
const SAID_WRITE: u64 = 9;

/// One call over the line: calls 1 to 10 of SHAPES 10.1.
#[derive(Debug, PartialEq, Eq)]
pub enum LineCall<'a> {
    /// Call 1: the writes of runs and own asks, back to back, each a
    /// local link `u32`, which must be 0, then a message's head and body:
    /// one whole `ASK` message, as SHAPES 7.2 draws it, an own ask (a
    /// draft: server/DESIGN.md 2.10); or, verb 0, flags 0 and a length,
    /// then one hand-in of SHAPES 10.2 (2.9).
    HandIn(&'a [u8]),
    /// Call 2: a take, into the caller's buffer.
    Take(&'a mut [u8]),
    /// Call 3: a local subscription's `SUB` or `END` message on local link
    /// `link`, as SHAPES 7.2 draws it. Slice 1 takes local link 0 alone.
    Sub {
        /// The local link's number.
        link: u32,
        /// The whole message: verb, flags, length, body.
        message: &'a [u8],
    },
    /// Call 4: a read of health (SHAPES 10.5, slice 1's least), into the
    /// caller's buffer.
    Health(&'a mut [u8]),
    /// Call 5: a drain of the tape, into a buffer of `room` bytes. The
    /// caller copies the tape itself.
    Drain {
        /// The caller's buffer's size.
        room: u64,
    },
    /// Call 6: a read of rows, in one of SHAPES 10.1's five forms, into the
    /// caller's buffer.
    Read {
        /// The resource's number.
        resource: u64,
        /// The form, 1 to 5.
        form: u8,
        /// The form's operands, as SHAPES 10.1 draws them.
        operands: &'a [u8],
        /// The caller's buffer, which the read fills.
        buf: &'a mut [u8],
    },
    /// Call 7: whether anything listens to a resource's rows, and to which
    /// fields.
    Listen {
        /// The resource's number.
        resource: u64,
        /// Whether anything listens.
        on: bool,
        /// The fields, as SHAPES 10.1 draws them.
        fields: &'a [u8],
    },
    /// Call 8: open a resource by name, with its options as a value.
    Open {
        /// The resource's name.
        name: &'a str,
        /// Its options (SHAPES 4).
        options: &'a [u8],
    },
    /// Call 8: close a resource.
    Close {
        /// The resource's number.
        resource: u64,
    },
    /// Call 9: a fresh point of a resource (server/DESIGN.md 2.13).
    Fresh {
        /// The resource's number.
        resource: u64,
    },
    /// Call 10: questions of steps on one group's partitions, what is said
    /// to each into the caller's buffer.
    Step {
        /// The resource's number.
        resource: u64,
        /// The group.
        group: u16,
        /// The questions, back to back (SHAPES 10.2).
        asks: &'a [u8],
        /// The caller's buffer.
        buf: &'a mut [u8],
    },
}

impl LineCall<'_> {
    /// The call's tape event (SHAPES 10.4): its input whole, a buffer by its
    /// size.
    pub(crate) fn event(&self) -> Event<'_> {
        match self {
            LineCall::HandIn(b) => Event::HandIn(b),
            LineCall::Take(buf) => Event::Take { room: len64(buf) },
            LineCall::Sub { link, message } => Event::Sub { link: *link, message },
            LineCall::Health(buf) => Event::Health { room: len64(buf) },
            LineCall::Drain { room } => Event::Drain { room: *room },
            LineCall::Read { resource, form, operands, buf } => {
                Event::Read { resource: *resource, room: len64(buf), form: *form, operands }
            }
            LineCall::Listen { resource, on, fields } => Event::Listen { resource: *resource, on: *on, fields },
            LineCall::Open { name, options } => Event::Open { name, options },
            LineCall::Close { resource } => Event::Close { resource: *resource },
            LineCall::Fresh { resource } => Event::Fresh { resource: *resource },
            LineCall::Step { resource, group, asks, buf } => {
                Event::Step { resource: *resource, group: *group, room: len64(buf), asks }
            }
        }
    }

    /// The bytes the call filled: the first `line` of its buffer, for a take,
    /// a read, a read of health or a step's questions; none for the others, and none when `line`
    /// is the bytes a read needs past its buffer ([`Node::read`]).
    pub(crate) fn filled(&self, line: u64) -> &[u8] {
        match self {
            LineCall::Take(buf) | LineCall::Read { buf, .. } | LineCall::Health(buf) | LineCall::Step { buf, .. }
                if line <= len64(buf) =>
            {
                &buf[..ix64(line)]
            }
            _ => &[],
        }
    }
}

impl Node {
    /// Takes a call, after its record.
    pub(crate) fn call(&mut self, call: &mut LineCall<'_>, out: &mut NodeOut) {
        assert!(
            self.thread.is_none()
                || !matches!(
                    call,
                    LineCall::Take(_) | LineCall::Open { .. } | LineCall::Close { .. } | LineCall::Fresh { .. }
                ),
            "kernel: a take, an open, a close or a fresh point on a thread of `Threads::Group` is the caller's fault: \
             the hub hands form 12, 10 or 11 in its place (spec/SHELL.md 2.15)"
        );
        match call {
            LineCall::Drain { .. } => out.line = 0,
            LineCall::HandIn(b) => out.line = self.hand_in(b, out),
            LineCall::Sub { link, message } => self.local_sub(*link, message),
            LineCall::Take(buf) => out.line = self.take(buf),
            LineCall::Health(buf) => out.line = self.health(buf),
            LineCall::Read { resource, form, operands, buf } => out.line = self.read(*resource, *form, operands, buf),
            LineCall::Listen { resource, on, .. } => self.listen(*resource, *on),
            LineCall::Open { name, options } => out.line = self.open(name, options, out),
            // A close of an open that waits for its id drops its opener
            // (spec/HEAL.md 2.3, "The wait"), as the hub's line does.
            LineCall::Close { resource } if self.opens.waiting.remove(resource).is_some() => {}
            LineCall::Close { resource } => self.close(*resource, out),
            LineCall::Fresh { resource } => out.line = self.fresh(*resource, out),
            LineCall::Step { resource, group, asks, buf } => {
                out.line = self.questions((*resource, *group), asks, buf, out);
            }
        }
    }

    /// Call 4 (SHAPES 10.5, slice 1's least; spec/SHELL.md 2.8): whole
    /// rows, each its kind, its length and its body, in order, until the
    /// first that does not fit: the journal row, the durable mark; each
    /// copy's group row, by resource id and group, its role, term, the
    /// leader it knows (its place in `hosts` plus 1, 0 for none), its commit and
    /// applied indexes, its config's voter and learner counts (slice 2's);
    /// each member link up, by link; each machine of the
    /// table but this server, by number (`machines.rs`). The bytes filled.
    fn health(&mut self, buf: &mut [u8]) -> u64 {
        let (mut rows, mut row, mut ends) = (Vec::new(), Vec::new(), Vec::new());
        let mut put = |kind: u8, row: &mut Vec<u8>, rows: &mut Vec<u8>| {
            rows.push(kind);
            put_varint(rows, len64(row));
            rows.extend_from_slice(row);
            row.clear();
            ends.push(rows.len());
        };
        let d = self.drive.as_ref().expect(crate::node::IN);
        put_varint(&mut row, d.durable_mark());
        put(health::JOURNAL, &mut row, &mut rows);
        for ((id, group), v) in d.views() {
            row.extend_from_slice(&id);
            put_u16(&mut row, group);
            row.push(if v.leads { 1 } else { 2 });
            put_varint(&mut row, v.term);
            put_varint(&mut row, v.leader.and_then(|s| self.machines.place(s)).map_or(0, |k| u64::from(k) + 1));
            put_varint(&mut row, v.commit);
            put_varint(&mut row, v.applied);
            let c = d.config((id, group)).expect("kernel: a copy viewed has a config");
            let count = |l: &[u64]| u8::try_from(l.len()).unwrap_or(u8::MAX);
            row.extend_from_slice(&[count(&c.voters), count(&c.learners)]);
            put(health::GROUP, &mut row, &mut rows);
        }
        let mut links: Vec<u32> = self.member_links().map(|(_, l)| l).collect();
        links.sort_unstable();
        for link in links {
            put_u32(&mut row, link);
            row.push(1);
            put(health::LINK, &mut row, &mut rows);
        }
        self.machine_rows(&mut row, |row| put(health::MACHINE, row, &mut rows));
        // Whole rows that fit, in order: the first that does not ends it.
        let end = ends.into_iter().take_while(|&e| e <= buf.len()).last().unwrap_or(0);
        buf[..end].copy_from_slice(&rows[..end]);
        len64(&rows[..end])
    }

    /// Call 1: own asks and hand-ins, in order. Each own ask is read
    /// strictly and routed as a client's ask from local link 0 (server/
    /// DESIGN.md 2.10); each hand-in goes to the group it names, after the
    /// own asks routed before it are judged (2.9). Then each group with
    /// asks judges them. The notes' entry is for the tape, which has it by
    /// now: it is counted, and not read. The count of entries taken. Node
    /// does not encode an ask again: the line's codec writes the legal form,
    /// and the strict read refuses any other.
    fn hand_in(&mut self, buf: &[u8], out: &mut NodeOut) -> u64 {
        let bad = "kernel: a hand-in that does not read as own asks and hand-ins, each a local link, then a message, \
                   is the caller's fault (server/DESIGN.md 2.10; 2.9)";
        let mut rd = Reader::new(buf);
        let mut judge = Vec::new();
        let mut count = 0;
        while !rd.is_done() {
            let link = rd.u32().expect(bad);
            assert!(
                link == LINE_LINK,
                "kernel: an own ask on local link {link} is the caller's fault: it comes on local link 0 alone \
                 (server/DESIGN.md 2.10)"
            );
            let verb = rd.u8().expect(bad);
            let flags = rd.u8().expect(bad);
            let len = rd.u32().expect(bad);
            let body = rd.take(u64::from(len)).expect(bad);
            count += 1;
            match verb {
                ASK => {
                    assert!(flags & !flags_named(ASK).expect("ASK names its flags") == 0, "{bad}: flags {flags:#x}");
                    let a = read_ask(flags, body, &mut self.keys).unwrap_or_else(|r| panic!("{bad}: {r:?}"));
                    self.ask(LOCAL | link, flags, body, &a, &mut judge, out);
                }
                HAND_IN_VERB if flags == 0 => {
                    self.judge(&judge, out);
                    judge.clear();
                    self.hand(body, out);
                }
                NOTES_VERB if flags == 0 => {}
                _ => panic!("{bad}: verb {verb:#x}, flags {flags:#x}"),
            }
        }
        self.judge(&judge, out);
        count
    }

    /// Call 10: the questions `asks`, in order, each to the group `to`
    /// (`method-steps.2` to `.5`; spec/STEPS.md 1). What is said to each goes
    /// in `buf`, one after another; the bytes filled. One that does not fit
    /// what is left of the open batch is asked again once that has sealed.
    /// When all that is said does not fit `buf`, each look past the room kept
    /// for it is told the size it takes in place of its rows.
    ///
    /// # Panics
    /// The caller's faults: questions that do not read, a resource or a
    /// group not here, a buffer too small for what is said to an end.
    fn questions(&mut self, to: (u64, u16), asks: &[u8], buf: &mut [u8], out: &mut NodeOut) -> u64 {
        let bad = "kernel: a call 10 whose questions do not read is the caller's fault (SHAPES 10.2)";
        let mut rd = Reader::new(asks);
        let mut said = core::mem::take(&mut self.said);
        said.clear();
        // Where each look's words start and end, and the room kept for it.
        let mut looks = Vec::new();
        while !rd.is_done() {
            let q = rd.question(&mut self.keys).unwrap_or_else(|r| panic!("{bad}: {r:?}"));
            let from = said.len();
            loop {
                self.step_judged(to.0, to.1, Input::Step(q), "kernel: a call 10 names an open resource");
                let full = self.fx.full.is_some();
                said.extend_from_slice(&self.fx.said);
                self.answers(to.0, to.1, None, out);
                if !full {
                    break;
                }
                self.seal_full(to.0, to.1, out);
            }
            if q.end.is_none() {
                looks.push((from..said.len(), SAID_ROOM + SAID_WRITE * q.writes.left()));
            }
        }
        if len64(&said) > len64(buf) {
            for (at, kept) in looks.into_iter().rev() {
                let len = len64(&said[at.clone()]);
                if len > kept {
                    let mut short = [wire::step::said::SHORT].to_vec();
                    put_varint(&mut short, len);
                    said.splice(at, short);
                }
            }
        }
        let given = buf.get_mut(..said.len()).expect("kernel: a call 10's buffer holds what is said to each end");
        given.copy_from_slice(&said);
        let n = len64(&said);
        self.said = said;
        n
    }

    /// One hand-in, into the group its field 1 names (2.9, "In Node", item
    /// 5). The group's door reads it whole and strictly.
    fn hand(&mut self, bytes: &[u8], out: &mut NodeOut) {
        let short = "kernel: a hand-in shorter than its group's 18 bytes is the caller's fault (SHAPES 10.2)";
        let id: [u8; 16] = bytes.get(..16).and_then(|b| b.try_into().ok()).expect(short);
        let group = u16::from_le_bytes(bytes.get(16..18).and_then(|b| b.try_into().ok()).expect(short));
        if id == [0; 16] && group == 0 {
            self.root_end(bytes, out);
            return;
        }
        let number = *self
            .ids
            .get(&id)
            .expect("kernel: a hand-in naming a resource not open is the caller's fault (server/DESIGN.md 2.9)");
        assert!(
            group < 2,
            "kernel: a hand-in for group {group} is the caller's fault: a resource has groups 0 and 1 (server/DESIGN.md 2.4)"
        );
        // A hand-in that does not fit what is left of the open batch stops
        // before a write (`links.4`; spec/SHELL.md 2.6): the group seals,
        // and is handed in again the writes from that one on, with the same
        // head and outcome.
        let mut rest: Option<Vec<u8>> = None;
        loop {
            let now = rest.as_deref().unwrap_or(bytes);
            self.step_judged(number, group, Input::HandIn(now), "kernel: an id names an open resource");
            let full = self.fx.full;
            self.answers(number, group, None, out);
            let Some(at) = full else { break };
            let next = (at > 0).then(|| self.writes_from(now, at));
            self.seal_full(number, group, out);
            if next.is_some() {
                rest = next;
            }
        }
    }

    /// A hand-in of the same head and outcome as `bytes`, which the door
    /// read whole, holding its writes from the `at`th on, cut from the
    /// bytes as read (`links.4`).
    #[cold]
    fn writes_from(&mut self, bytes: &[u8], at: u32) -> Vec<u8> {
        let h = wire::hand::read(bytes, &mut self.keys).expect("kernel: a hand-in the door read reads again");
        let mut writes = h.writes();
        for _ in 0..at {
            writes.next();
        }
        let mut out = Vec::with_capacity(bytes.len());
        let places = h.places().map(|p| p.bytes());
        wire::hand::put_hand_in_as(&mut out, &h.head(), h.outcome(), places, h.whole(), writes.left());
        out.extend_from_slice(writes.bytes());
        out
    }

    /// A root call's end, a hand-in of group "none" (2.9, "A root call"):
    /// read strictly, then answered at once on the call's link, with field
    /// 12 when its check was owed: `done` with the value, or the code with
    /// its reason, as a path call's end is.
    fn root_end(&mut self, bytes: &[u8], out: &mut NodeOut) {
        let h = wire::hand::read(bytes, &mut self.keys).unwrap_or_else(|r| {
            panic!("kernel: a hand-in of group \"none\" that does not read is the caller's fault (SHAPES 10.2): {r:?}")
        });
        let (link, ask) = (h.head().link, h.head().ask);
        let Some((number, owed)) = self.roots.remove(&(link, ask)) else {
            // Under `Threads::Group` the call's link went down, or its
            // resource closed: no answer could reach it, so the end is
            // dropped (spec/SHELL.md 2.15).
            assert!(
                self.thread.is_some(),
                "kernel: the end of root call {ask} on link {link}, which Node does not keep, is the caller's fault \
                 (server/DESIGN.md 2.9)"
            );
            return;
        };
        self.going.retain(|g| (g.1, g.2) != (link, ask));
        let answer = match h.outcome() {
            Outcome::Refused { code, reason: value } => Said { reason: Some(reason(value)), ..said(ask, code) },
            Outcome::Ended(value) => {
                Said { result: Some(value), places: h.places().map(|p| p.bytes()), ..said(ask, DONE) }
            }
            Outcome::Goes => panic!("kernel: wire's strict read refuses a hand-in of group \"none\" with outcome 0"),
        };
        self.answer_with(link, &answer, owed.then_some(number), None, out);
    }

    /// Call 8, an open: the resource's number, made the first time its
    /// name is opened. It opens with its id, its two groups over one
    /// `Chunks`, at once when the dir held the id, else once its opener
    /// holds one (spec/HEAL.md 2.3). Node reads `rows` ([`copy_of`]) and
    /// `methods` in the options and nothing else; a second open of the
    /// name keeps the first's.
    fn open(&mut self, name: &str, options: &[u8], out: &mut NodeOut) -> u64 {
        assert!(
            self.thread.is_none(),
            "kernel: call 8 on a thread of `Threads::Group` is the caller's fault: the hub hands form 10 (spec/SHELL.md \
             2.15)"
        );
        if let Some(&number) = self.names.get(name) {
            return number;
        }
        if let Some((&number, _)) = self.opens.waiting.iter().find(|(_, w)| w.name == name) {
            return number;
        }
        let number = self.next;
        self.next += 1;
        if let Some(opened) = self.open_name(number, name, options, out) {
            self.open_with(number, opened, name, options, None, out);
        }
        number
    }

    /// Opens `name` with `id` as resource `number`, founding it when
    /// `founds`: both groups, or `only` one, over a chunk list and a key
    /// index of their own.
    pub(crate) fn open_with(
        &mut self,
        number: u64,
        (id, founds): ([u8; 16], bool),
        name: &str,
        options: &[u8],
        only: Option<u16>,
        out: &mut NodeOut,
    ) {
        assert!(!self.ids.contains_key(&id), "kernel: two names of one project open with one resource id");
        let methods = String::from(option(options, b"methods").map_or("", reason));
        let held = |g| only.is_none_or(|o| o == g).then(|| copy_of(id, g, &self.index_key, options));
        let r = Resource {
            id,
            name: String::from(name),
            chunks: Chunks::new(),
            groups: [held(0), held(1)],
            opened: false,
            other: crate::node::Other::default(),
            founds: crate::opens::Founds::No,
            woke: false,
            homes: None,
            methods,
        };
        self.resources.insert(number, r);
        self.touch(number);
        self.ids.insert(id, number);
        self.names.insert(String::from(name), number);
        self.flow_open(number);
        self.sessions_opened(number, name);
        self.set_level(number);
        self.next = self.next.max(number + 1);
        let home = only != Some(1);
        let gate = home && self.home_gate(number, id, name, options, founds);
        // A copy of each group starts (spec/SHELL.md 2.6).
        self.drive.as_mut().expect(crate::node::IN).open(id, only, (gate, founds && home));
        self.announce_opened(number, out);
    }

    /// Resource `number`'s home copy: it founds, so its first entry waits;
    /// else, unless `NodeOpts.ids` says the journal holds its first entry,
    /// it may not stand until its log holds a batch, which a log the
    /// journal restores may hold (spec/HEAL.md 2.3, "The first entry"),
    /// and waits for a holder until it hears of a leader. Whether it is
    /// gated.
    fn home_gate(&mut self, number: u64, id: [u8; 16], name: &str, options: &[u8], founds: bool) -> bool {
        let first = self.opens.known.get(name).is_some_and(|k| k.1 == crate::found::Held::First);
        if founds {
            let r = self.resources.get_mut(&number).expect(crate::node::IN);
            r.founds = crate::opens::Founds::First(options.to_vec());
        } else if !first {
            self.opens.unled.push((number, id, self.now, self.wall));
        }
        !founds && !first
    }

    /// Call 8, a close: the resource and its groups go, with what waits on
    /// them. Under `Threads::Group`, form 10's close.
    pub(crate) fn close(&mut self, number: u64, out: &mut NodeOut) {
        let r = self
            .resources
            .remove(&number)
            .expect("kernel: a close of a resource not open is the caller's fault (server/DESIGN.md 2.5)");
        if r.groups[0].is_some() {
            self.withdraw_closed(&r.name, out);
        }
        self.ids.remove(&r.id);
        self.names.remove(&r.name);
        self.opens.held.remove(&r.name);
        self.relays.closed(number);
        self.leads.retain(|l| l.resource != number);
        self.ups.retain(|_, (n, _)| *n != number);
        self.roots.retain(|_, (n, _)| *n != number);
        self.going.retain(|g| g.0 != number);
        self.drop_hand_answers(number);
        self.fresh_closed(number, out);
        self.flow_close(number);
        self.lapse_closed(number);
        self.sessions_closed(number);
        self.space_closed(number);
        self.drive.as_mut().expect(crate::node::IN).close(r.id);
    }

    /// Call 7, a listen: both groups' notices switch at the next take.
    fn listen(&mut self, number: u64, on: bool) {
        self.touch(number);
        let r = self
            .resources
            .get_mut(&number)
            .expect("kernel: a listen to a resource not open is the caller's fault (server/DESIGN.md 2.5)");
        for h in r.groups.iter_mut().flatten() {
            h.g.step(&mut r.chunks, Input::Listen(on), &mut self.fx);
        }
    }

    /// Call 6, a read, as of the last take, in forms 1 to 4, and in form 5
    /// as the marks stand; the bytes it filled in `buf`, or 0 when they do
    /// not fit. Under `Threads::Group` marks that do not fit give the bytes
    /// they need instead, more than `buf` holds, and fill nothing: a name
    /// with no marks here gives 0 too, and the hub must tell the two apart
    /// (spec/SHELL.md 2.15).
    fn read(&mut self, number: u64, form: u8, operands: &[u8], buf: &mut [u8]) -> u64 {
        let two = self.thread.is_some();
        let r = self
            .resources
            .get(&number)
            .expect("kernel: a read of a resource not open is the caller's fault (server/DESIGN.md 2.5)");
        let mut o = core::mem::take(&mut self.msg);
        o.clear();
        let mut rd = Reader::new(operands);
        let bad = "kernel: a read's operands that do not read are the caller's fault";
        let (mut room, mut key_room) = (Vec::new(), Vec::new());
        match form {
            // By key: per key, 1, its row number, version and bytes, or 0.
            1 => {
                for _ in 0..rd.varint().expect(bad) {
                    let key = rd.steps().expect(bad);
                    let slot = key.slot(SLOT_MASK).expect("kernel: a read's key holds its partition");
                    let g = slot_group(slot);
                    let h = r.groups[ix(u32::from(g))].as_ref().expect(
                        "kernel: a read of a key of the other group's on a thread is the caller's fault: the hub \
                         splits form 1 by slot (spec/SHELL.md 2.15)",
                    );
                    match h.g.read_row(&r.chunks, key.bytes(), &mut room) {
                        Some((row, version, bytes)) => {
                            o.push(1);
                            put_varint(&mut o, up(two, row, g));
                            put_position(&mut o, version);
                            o.extend_from_slice(bytes);
                        }
                        None => o.push(0),
                    }
                }
            }
            // By number: per number, its place's key (a count of 0 for no
            // place), then 1 with the version and bytes, or 0.
            2 => {
                let mut key = Vec::new();
                for _ in 0..rd.varint().expect(bad) {
                    // A number past a `u32` names no place. Under `group` a
                    // number n is group n mod 2's place n / 2, and one of
                    // the other group's names no place here.
                    let n = rd.varint().expect(bad);
                    let (row, held) = if two {
                        let g = ix64(n & 1);
                        (u32::try_from(n >> 1).ok(), &r.groups[g..=g])
                    } else {
                        (u32::try_from(n).ok(), &r.groups[..])
                    };
                    let mut found = None;
                    for h in row.map_or(&held[..0], |_| held).iter().flatten() {
                        if let Some(k) = h.g.key_at(&r.chunks, row.unwrap_or_default(), &mut key_room) {
                            key.clear();
                            key.extend_from_slice(k);
                            found = Some(h);
                            break;
                        }
                    }
                    let Some(h) = found else {
                        put_varint(&mut o, 0);
                        continue;
                    };
                    o.extend_from_slice(&key);
                    match h.g.read(&r.chunks, &key, &mut room) {
                        Some((version, bytes)) => {
                            o.push(1);
                            put_position(&mut o, version);
                            o.extend_from_slice(bytes);
                        }
                        None => o.push(0),
                    }
                }
            }
            // A pass, from a place, over one partition or the whole
            // resource: per row there, 1, its key, row number, version and
            // bytes; then 0 and the place to go on from, 0 once done. The
            // whole resource's pass gives group 0's places, then group
            // 1's, and its cursor holds the group above bit 32.
            3 => {
                let from = rd.varint().expect(bad);
                // The partition's step as written, and its group: a row's
                // key holds the step first, after its count, and steps end
                // themselves.
                let part = (rd.u8().expect(bad) != 0).then(|| {
                    let part = rd.steps().expect(bad);
                    assert!(
                        part.left() == 1,
                        "kernel: a pass over a partition of {} steps is the caller's fault",
                        part.left()
                    );
                    let slot = part.slot(SLOT_MASK).expect("kernel: a partition has its step");
                    (&part.bytes()[ix(varint_len(1))..], u64::from(slot_group(slot)))
                });
                // The groups the pass may give, the cursor's group and its
                // place there.
                let (step, last, mut g, start) = match part {
                    Some((step, g)) => (step, g + 1, g, from),
                    None => (&[][..], len64(&r.groups), from >> 32, from & u64::from(u32::MAX)),
                };
                let mut gave = false;
                let at_group = core::cell::Cell::new(0u16);
                let mut visit = |row: u32, key: &[u8], version: Version, bytes: &[u8]| {
                    let mut k = Reader::new(key);
                    let count = k.varint().expect("kernel: a row's key reads");
                    if count == 0 || !k.rest().starts_with(step) {
                        return true;
                    }
                    let at = o.len();
                    o.push(1);
                    o.extend_from_slice(key);
                    put_varint(&mut o, up(two, row, at_group.get()));
                    put_position(&mut o, version);
                    o.extend_from_slice(bytes);
                    if len64(&o) + PASS_END > len64(buf) {
                        o.truncate(at);
                        return false;
                    }
                    gave = true;
                    true
                };
                // A place past a u32, or a group past the resource's, is
                // past every place given. A whole pass goes on at the next
                // group's first place.
                let mut place = u32::try_from(start).ok();
                let mut next = None;
                while let Some(k) = place.filter(|_| g < last) {
                    at_group.set(u16::try_from(g).unwrap_or_default());
                    next = match &r.groups[ix64(g)] {
                        Some(h) => h.g.read_pass_from(&r.chunks, k, &mut visit).map(|k| (g, k)),
                        None => None,
                    };
                    g += 1;
                    place = next.is_none().then_some(0);
                }
                match next {
                    // Not even the first row fits: nothing is filled.
                    Some(_) if !gave => {}
                    Some((g, k)) => {
                        o.push(0);
                        put_varint(&mut o, if part.is_some() { 0 } else { g << 32 } + u64::from(k));
                    }
                    None => o.extend_from_slice(&[0, 0]),
                }
            }
            // A count: the rows there as of the last take, both groups'.
            4 => put_varint(&mut o, r.groups.iter().flatten().map(|h| h.g.count()).sum()),
            // Marks: per stream of the name part with an applied mark, its
            // output slot, the stream and the mark, as they stand now.
            5 => {
                let name = rd.u64().expect(bad);
                assert!(name < 1 << 51, "kernel: a name part of {name}, past 51 bits, is the caller's fault");
                for h in r.groups.iter().flatten() {
                    h.g.marks(name, &mut |slot, stream, mark| {
                        put_u16(&mut o, slot);
                        put_u64(&mut o, stream);
                        put_varint(&mut o, mark);
                    });
                }
            }
            _ => panic!("kernel: a read in form {form} is the caller's fault (SHAPES 10.1 call 6)"),
        }
        assert!(rd.is_done(), "{bad}");
        let filled = if len64(&o) <= len64(buf) {
            buf[..o.len()].copy_from_slice(&o);
            len64(&o)
        } else if two && form == 5 {
            len64(&o)
        } else {
            0
        };
        self.msg = o;
        filled
    }

    /// Call 2, a take: [`crate::hub::take`] over Node's gathered list
    /// (spec/SHELL.md 2.15: Node's take and its part moved out whole, the
    /// same bytes). With none left from an earlier take it gathers first.
    fn take(&mut self, buf: &mut [u8]) -> u64 {
        if self.list.is_empty() {
            self.gather();
        }
        crate::hub::take(&mut self.list, buf)
    }

    /// Form 25: the main thread has the take made ahead, so each closed
    /// window's copies go, and the step's end looks at each resource whose
    /// form 5 or reached form 6 waited for it. A window a listener's rows
    /// joined owes the next take (spec/ROWSTORE.md part 2).
    pub(crate) fn taken_all(&mut self) {
        for number in core::mem::take(&mut self.closed) {
            let Some(r) = self.resources.get_mut(&number) else { continue };
            let mut owes = false;
            for h in r.groups.iter_mut().flatten() {
                if h.g.window.closed() {
                    h.g.step(&mut r.chunks, Input::Taken, &mut self.fx);
                    h.owes = h.g.window.owes();
                    owes |= h.owes;
                }
            }
            crate::node::note(&mut self.touched, number);
            if owes {
                crate::node::note(&mut self.owing, number);
            }
        }
    }

    /// Gathers the items a take hands (pick 16's order): the leadership
    /// events, then each group's notices, in resource number and group
    /// order, then the answers to own asks and handed-in writes, then each
    /// local reader's batches and ends, in the order made, then each
    /// resource held and applied since, then the calls taken, each once its
    /// resource's kind 10 has gone.
    pub(crate) fn gather(&mut self) {
        let two = self.thread.is_some();
        self.list.clear();
        let mut items = core::mem::take(&mut self.list.items);
        let mut cuts = core::mem::take(&mut self.list.cuts);
        for l in core::mem::take(&mut self.leads) {
            let Some(r) = self.resources.get(&l.resource) else { continue };
            item(&mut items, item::LEADERSHIP, |b| {
                put_group(b, &r.id, l.group);
                b.push(u8::from(l.gained));
                put_varint(b, l.term);
            });
        }
        // Only a resource touched since the last gather has something to
        // take: a take of a group left alone since the last changes nothing.
        let mut owing = core::mem::take(&mut self.owing);
        for &number in &owing {
            let Some(r) = self.resources.get_mut(&number) else { continue };
            // Its form 5 waited for this gather: the step's end looks.
            if two && !r.other.halved && r.ungathered() {
                crate::node::note(&mut self.touched, number);
            }
            for h in r.groups.iter_mut().flatten() {
                // Under `group` form 25 says the main thread has the take;
                // under `one` it has it at once (spec/ROWSTORE.md part 2).
                let take = if two { Input::Ahead } else { Input::Take };
                h.g.step(&mut r.chunks, take, &mut self.fx);
                h.owes = false;
                for c in &self.fx.calls {
                    let (_, msg) = self
                        .ups
                        .remove(&(c.reply.link, c.reply.ask))
                        .expect("kernel: a call a take hands up is one Node kept");
                    self.going.push((number, c.reply.link, c.reply.ask, msg));
                }
                let fx = &self.fx;
                let group = h.g.opts().group;
                let span = |s: Span| &fx.arena[ix(s.at)..ix(s.at) + ix(s.len)];
                // Kind 8 in place of the notices, at a take something
                // listens to whose window had nothing listening at some
                // moment since the take before: each row, once, in row
                // number order, as `data` was last told it (SHAPES 10.3).
                if !fx.again.is_empty() {
                    item(&mut items, item::AGAIN, |b| {
                        put_group(b, &r.id, group);
                        for a in &fx.again {
                            cuts.push(len64(b));
                            put_varint(b, up(two, a.row, group));
                            match a.before {
                                Some((version, s)) => {
                                    b.push(1);
                                    put_position(b, version);
                                    b.extend_from_slice(span(s));
                                }
                                None => b.push(0),
                            }
                        }
                    });
                }
                if fx.notices.is_empty() {
                    continue;
                }
                item(&mut items, item::NOTICES, |b| {
                    put_group(b, &r.id, group);
                    let mut before = fx.before.iter();
                    for n in &fx.notices {
                        cuts.push(len64(b));
                        b.push(n.flags);
                        put_varint(b, up(two, n.row, group));
                        put_position(b, n.version);
                        if let Some(s) = n.bytes {
                            b.extend_from_slice(span(s));
                        }
                        // Field 5: the row as the last take left it, or
                        // the byte 0, no value's tag, when it was not there.
                        if n.before() {
                            let s = *before.next().expect("kernel: a notice with bit 2 has its bytes before");
                            if s.len == 0 {
                                b.push(0);
                            } else {
                                b.extend_from_slice(span(s));
                            }
                        }
                    }
                });
            }
        }
        items.extend_from_slice(&self.answered);
        self.answered.clear();
        self.hand_marks.clear();
        // Kind 12: the fresh points ended, in the order they ended, after
        // the answers, so each entry's notices up to a read index came
        // first.
        for (_, point, reached) in core::mem::take(&mut self.ended) {
            crate::fresh::ended_item(&mut items, point, reached);
        }
        self.gather_local(&mut items);
        for &number in &owing {
            let Some(r) = self.resources.get_mut(&number) else { continue };
            if !r.ready() {
                continue;
            }
            r.opened = true;
            // Under `group`, group 1's rows come with its half (form 5),
            // and group 1's thread hands up no kind 2 of this open before
            // form 8 says this kind 10 went.
            let mut rows = r.other.half.map_or(0, |h| h.1);
            for h in r.groups.iter().flatten() {
                rows += h.g.window.at_take();
            }
            if two {
                crate::handoff::hand(
                    &mut self.handing,
                    HandTo::Group { resource: number, group: 1 },
                    &Hand::Gone { resource: number },
                );
            }
            item(&mut items, item::OPENED, |b| {
                put_varint(b, number);
                b.extend_from_slice(&r.id);
                put_varint(b, len64(&LAYOUT));
                for run in &LAYOUT {
                    put_u16(b, run.first);
                    put_varint(b, run.len);
                    put_u16(b, run.group);
                    b.extend_from_slice(&[0; 4]);
                }
                put_varint(b, rows);
            });
        }
        self.opens.said(&mut items);
        // Kind 2: each call whose resource's kind 10 has gone, the link as
        // Node names it, then the whole `ASK` message.
        let mut going = core::mem::take(&mut self.going);
        going.retain(|(number, link, _, msg)| {
            if !self.resources.get(number).is_some_and(|r| r.opened) {
                return true;
            }
            item(&mut items, item::CALL, |b| {
                put_u32(b, *link);
                b.extend_from_slice(msg);
            });
            false
        });
        self.going = going;
        if two {
            self.closed.clone_from(&owing);
        }
        // The front's ids named, last (SHAPES 10.3 kind 14).
        self.opens.gather(&mut items);
        owing.clear();
        self.owing = owing;
        self.list.items = items;
        self.list.cuts = cuts;
    }
}

/// A row number as it goes up the line: under `Threads::Group` the
/// group's place `place` made 2p + g, unique across the resource with its
/// group in its lowest bit (spec/SHELL.md 2.15); under `one` the place's
/// number as before.
pub(crate) fn up(two: bool, place: u32, group: u16) -> u64 {
    if two {
        2 * u64::from(place) + u64::from(group)
    } else {
        u64::from(place)
    }
}

/// Appends one item (SHAPES 10.3): its kind, its body's length as a `u32`,
/// and the body `body` writes.
pub(crate) fn item(out: &mut Vec<u8>, kind: u8, body: impl FnOnce(&mut Vec<u8>)) {
    out.push(kind);
    let at = out.len();
    put_u32(out, 0);
    body(out);
    let len = u32::try_from(out.len() - at - 4).expect("kernel: an item's body is under 4 GiB");
    out[at..at + 4].copy_from_slice(&len.to_le_bytes());
}

/// A group as SHAPES 10.4 writes it: the resource id, then the group's
/// number as a `u16`: 18 bytes.
pub(crate) fn put_group(out: &mut Vec<u8>, id: &[u8; 16], group: u16) {
    out.extend_from_slice(id);
    put_u16(out, group);
}

/// A new copy of group `group` of the resource `id`, told whether it keeps
/// rows: none when the open's `rows` is `false` (`stream-rows.1`;
/// spec/SURFACE.md 5.18 pick 2). Any other options, ones that do not read
/// among them, keep rows.
fn copy_of(id: [u8; 16], group: u16, key: &crate::index::Key, options: &[u8]) -> Held {
    let mut held = made(id, group, key);
    held.g.keep_rows(option(options, b"rows") != Some(&[FALSE]));
    held
}

/// Option `name`'s value in call 8's `options`, when they are an object
/// that holds it.
fn option<'a>(options: &'a [u8], name: &[u8]) -> Option<&'a [u8]> {
    let Ok(Part::Object(fields)) = part(options) else { return None };
    fields.find(name).ok().flatten()
}

/// The settings a founding logs: call 8's `options` but for `methods`,
/// which are this server's alone (spec/METHODS.md pick 15).
pub(crate) fn settings_of(options: &[u8]) -> Vec<u8> {
    let Ok(Part::Object(fields)) = part(options) else { return options.to_vec() };
    let kept = fields.flatten().filter(|f| f.0 != "methods");
    let mut out = alloc::vec![OBJECT];
    put_varint(&mut out, fields.left() - u64::from(option(options, b"methods").is_some()));
    for (name, value) in kept {
        put_text(&mut out, name);
        out.extend_from_slice(value);
    }
    out
}

impl Resource {
    /// Whether a change a group here applied is not yet the main thread's:
    /// it waits for a gather, or for the take made ahead to be taken, so a
    /// read (call 6) does not give it yet (spec/SHELL.md 2.15).
    pub(crate) fn untaken(&self) -> bool {
        self.ungathered() || self.groups.iter().flatten().any(|h| h.g.window.closed())
    }
}

#[cfg(test)]
mod tests {
    use super::up;
    use crate::index::ID_MAX;

    /// Row 2's top (spec/SHELL.md 2.15): group 1's last place goes up the
    /// line as 2^32 - 3, the most a number on the line reaches, and group
    /// 0's as 2^32 - 4; under `one` a place is its own number.
    #[test]
    fn a_group_s_last_place_is_2_to_the_32_less_3_on_the_line() {
        assert_eq!(up(true, ID_MAX, 1), (1 << 32) - 3);
        assert_eq!(up(true, ID_MAX, 0), (1 << 32) - 4);
        assert_eq!(up(true, 0, 1), 1);
        assert_eq!(up(false, ID_MAX, 1), u64::from(ID_MAX));
    }
}
