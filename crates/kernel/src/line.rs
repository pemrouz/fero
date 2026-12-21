//! The line's calls as Node takes them (SHAPES 10.1; server/DESIGN.md 2.5
//! and 2.6).
//!
//! The line is how the main thread's JavaScript calls into the kernel. Each
//! call is one Node input, put on the tape before Node chooses where it goes
//! (`input-recorder.6`, in `node.rs`). The line checks each call's bytes
//! with the tape's reader before the step (spec/RECORDER.md 7.2 item 4), so
//! Node takes a call as given. A call that fills a buffer carries it, and
//! `NodeOut::line` says how many bytes it filled.
//!
//! As built at S3b (server/DESIGN.md 2.5): a take gathers the items in
//! pick 16's order and hands whole items; a read gives forms 1 and 2 as of
//! the last take; a listen switches both groups' notices; an open makes a
//! resource's two groups, and a close forgets them. Node does nothing with
//! a drain, since the caller copies the tape. Since the deriver's R4, form
//! 3 passes over one partition and form 5 gives a name part's marks; since
//! S6's kernel half, form 3 passes over the whole resource too and form 4
//! gives the count. Since S3f a local subscription goes to `flow` on its local link
//! (`live.rs`), and a take gathers its batches and ends, kinds 1 and 11,
//! after the notices.
//!
//! As built at S5a (server/DESIGN.md 2.10): a hand-in holds own asks, each
//! a local link `u32`, then one whole `ASK` message, read strictly and
//! routed as a client's ask (`route.rs`); their answers come up at a take
//! as kind 9 items, after the notices and before the local readers' items.
//!
//! As built at S7a (server/DESIGN.md 2.9, as built at S7): call 1 also
//! holds hand-ins, each an entry of verb 0, flags 0, its length and SHAPES
//! 10.2's bytes, each into the group it names; and a take hands each call
//! a group took up as kind 2, last, once its resource's kind 10 has gone.
//!
//! As built at S7b (server/DESIGN.md 2.9, as built at S7b): a hand-in of
//! group "none" is a root call's end, read strictly and answered at once
//! on the call's link; a close drops the root calls Node keeps.
//!
//! As built at S6's kernel half (crates/kernel/DESIGN.md 6, "The server's
//! S6, its kernel half"): a notice with bit 2 carries, after its bytes, the
//! row as the last take left it, or the byte 0 for no row (SHAPES 10.6
//! field 5); and a group whose take gives rows to read again gives one
//! kind 8 item in place of its notices (SHAPES 10.3). A read gives form 3
//! over the whole resource, group 0's places then group 1's, the cursor
//! holding the group above bit 32, and form 4, the count of rows there as
//! of the last take, both groups' (SHAPES 10.1 call 6).

use alloc::string::String;
use alloc::vec::Vec;

use wire::answer::{Answer as Said, DONE};
use wire::ask::ask as read_ask;
use wire::frame::{flags_named, ASK};
use wire::hand::Outcome;
use wire::num::{ix, ix64, len64, put_u16, put_u32, put_u64, put_varint, varint_len};
use wire::tape::{Event, Hand};
use wire::version::put_position;
use wire::{Reader, Version};

use crate::chunks::Chunks;
use crate::effect::Span;
use crate::input::Input;
use crate::node::{made, resource_id, HandTo, Node, NodeOut, Resource, LOCAL, SPLIT};
use crate::route::{reason, said, LAYOUT};

/// SHAPES 10.3's item kinds Node makes at S3b, kind 9 since S5a and kind
/// 8 since S6's kernel half.
const CALL: u8 = 2;
const LEADERSHIP: u8 = 3;
const NOTICES: u8 = 7;
const AGAIN: u8 = 8;
pub(crate) const ANSWERS: u8 = 9;
const OPENED: u8 = 10;

/// SHAPES 10.5's row kinds, of slice 1's least: a group, a link, the
/// journal.
const HEALTH_GROUP: u8 = 1;
const HEALTH_LINK: u8 = 2;
const HEALTH_JOURNAL: u8 = 3;

/// The one local link call 1 serves in slice 1, as call 3 does.
const LINE_LINK: u32 = 0;

/// The verb of a hand-in's entry in call 1: no link message has verb 0
/// (server/DESIGN.md 2.9, as built at S7, "In Node", item 5; a draft).
const HAND_IN: u8 = 0;

/// The low 12 bits of a partition's hash: its slot of 4,096 (SHAPES 2).
const MASK: u16 = 4095;

/// The room a pass keeps for its end: the 0, and the place to go on from,
/// below 2^33 as a `varint` of 5 bytes at most (SHAPES 10.1 call 6, form
/// 3).
const PASS_END: u64 = 6;

/// One call over the line: calls 1 to 9 of SHAPES 10.1 (call 4, read
/// health, since step H8 of spec/SHELL.md).
#[derive(Debug, PartialEq, Eq)]
pub enum LineCall<'a> {
    /// Call 1: the writes of runs and own asks, back to back, each a
    /// local link `u32`, which must be 0, then a message's head and body:
    /// one whole `ASK` message, as SHAPES 7.2 draws it, an own ask (a
    /// draft: server/DESIGN.md 2.10, as built at S5a); or, since S7a, verb
    /// 0, flags 0 and a length, then one hand-in of SHAPES 10.2 (2.9, as
    /// built at S7).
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
    /// Call 9: a fresh point of a resource (server/DESIGN.md 2.13, since
    /// S5c).
    Fresh {
        /// The resource's number.
        resource: u64,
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
        }
    }

    /// The bytes the call filled: the first `line` of its buffer, for a take,
    /// a read or a read of health; none for the others.
    pub(crate) fn filled(&self, line: u64) -> &[u8] {
        match self {
            LineCall::Take(buf) | LineCall::Read { buf, .. } | LineCall::Health(buf) => {
                &buf[..ix64(line.min(len64(buf)))]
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
             the hub hands form 12, 10 or 11 in its place (spec/SHELL.md 2.15, as built at HT1, pick 1)"
        );
        match call {
            LineCall::Drain { .. } => out.line = 0,
            LineCall::HandIn(b) => out.line = self.hand_in(b, out),
            LineCall::Sub { link, message } => self.local_sub(*link, message),
            LineCall::Take(buf) => out.line = self.take(buf),
            LineCall::Health(buf) => out.line = self.health(buf),
            LineCall::Read { resource, form, operands, buf } => out.line = self.read(*resource, *form, operands, buf),
            LineCall::Listen { resource, on, .. } => self.listen(*resource, *on),
            LineCall::Open { name, .. } => out.line = self.open(name),
            LineCall::Close { resource } => self.close(*resource),
            LineCall::Fresh { resource } => out.line = self.fresh(*resource, out),
        }
    }

    /// Call 4 (SHAPES 10.5, slice 1's least; spec/SHELL.md 2.8, as built
    /// at H8): whole rows, each its kind, its length and its body, in
    /// order, until the first that does not fit: the journal row, the
    /// durable mark; each copy's group row, by resource id and group, its
    /// role, term, the leader it knows (its place plus 1, 0 for none), its
    /// commit and applied indexes; each member link up, by link. Only under
    /// `Inside` is there a durable mark or a copy. The bytes filled.
    fn health(&mut self, buf: &mut [u8]) -> u64 {
        let mut rows = Vec::new();
        let mut row = Vec::new();
        let put = |kind: u8, row: &mut Vec<u8>, rows: &mut Vec<u8>| {
            rows.push(kind);
            put_varint(rows, len64(row));
            rows.extend_from_slice(row);
            row.clear();
        };
        let d = self.drive.as_ref().expect(crate::node::IN);
        put_varint(&mut row, d.durable_mark());
        put(HEALTH_JOURNAL, &mut row, &mut rows);
        for ((id, group), v) in d.views() {
            row.extend_from_slice(&id);
            put_u16(&mut row, group);
            row.push(if v.leads { 1 } else { 2 });
            put_varint(&mut row, v.term);
            put_varint(&mut row, v.leader.map_or(0, |s| u64::from(s) + 1));
            put_varint(&mut row, v.commit);
            put_varint(&mut row, v.applied);
            put(HEALTH_GROUP, &mut row, &mut rows);
        }
        let mut links: Vec<u32> = self.links.member_links().collect();
        links.sort_unstable();
        for link in links {
            put_u32(&mut row, link);
            row.push(1);
            put(HEALTH_LINK, &mut row, &mut rows);
        }
        // Whole rows that fit, in order: the first that does not ends it.
        let mut rd = Reader::new(&rows);
        let mut end = 0;
        while !rd.is_done() {
            let bad = "kernel: a health row Node wrote reads back";
            rd.u8().expect(bad);
            let len = rd.varint().expect(bad);
            rd.take(len).expect(bad);
            let at = ix64(len64(&rows) - rd.left());
            if at > buf.len() {
                break;
            }
            end = at;
        }
        buf[..end].copy_from_slice(&rows[..end]);
        len64(&rows[..end])
    }

    /// Call 1: own asks and hand-ins, in order. Each own ask is read
    /// strictly and routed as a client's ask from local link 0 (server/
    /// DESIGN.md 2.10, as built at S5a); each hand-in goes to the group it
    /// names, after the own asks routed before it are judged (2.9, as built
    /// at S7). Then each group with asks judges them. The count of entries
    /// taken. Node does not encode an ask again: the line's codec writes
    /// the legal form, and the strict read refuses any other.
    fn hand_in(&mut self, buf: &[u8], out: &mut NodeOut) -> u64 {
        let bad = "kernel: a hand-in that does not read as own asks and hand-ins, each a local link, then a message, \
                   is the caller's fault (server/DESIGN.md 2.10, as built at S5a; 2.9, as built at S7)";
        let mut rd = Reader::new(buf);
        let mut judge = Vec::new();
        let mut count = 0;
        let (mut steps, mut missed) = (0, 0);
        while !rd.is_done() {
            let link = rd.u32().expect(bad);
            assert!(
                link == LINE_LINK,
                "kernel: an own ask on local link {link} is the caller's fault: slice 1 takes local link 0 alone \
                 (server/DESIGN.md 2.10, as built at S5a)"
            );
            let verb = rd.u8().expect(bad);
            if verb == 1 || verb == 2 {
                // The sketch: 1, form A's step, alone in its call 1, whose
                // result is its verdict; 2, form B's batch.
                rd.u8().expect(bad);
                let len = rd.u32().expect(bad);
                let bytes = rd.take(u64::from(len)).expect(bad);
                self.judge(&judge, out);
                judge.clear();
                if verb == 1 {
                    // A line call of steps alone gives a bit for each not taken, and bit 50 for one late.
                    assert!(count == 0 && steps < 50, "sketch: steps come alone, 50 at most");
                    if steps == 0 {
                        self.rounds += 1;
                        self.unsealed = true;
                    }
                    let verdict = self.hand_step(bytes, Some((self.rounds, steps)), out);
                    missed |= u64::from(verdict != 1) << steps | u64::from(verdict == 3) << 50;
                    steps += 1;
                    if rd.is_done() {
                        return missed;
                    }
                    continue;
                }
                self.hand_step(bytes, None, out);
                count += 1;
                continue;
            }
            assert!(verb == ASK || verb == HAND_IN, "{bad}: verb {verb:#x}");
            let flags = rd.u8().expect(bad);
            if verb == HAND_IN {
                assert!(flags == 0, "{bad}: a hand-in's flags {flags:#x}");
                let len = rd.u32().expect(bad);
                let bytes = rd.take(u64::from(len)).expect(bad);
                self.judge(&judge, out);
                judge.clear();
                self.hand(bytes, out);
                count += 1;
                continue;
            }
            assert!(flags & !flags_named(ASK).expect("ASK names its flags") == 0, "{bad}: flags {flags:#x}");
            let len = rd.u32().expect(bad);
            let body = rd.take(u64::from(len)).expect(bad);
            let mut keys = core::mem::take(&mut self.keys);
            let read = read_ask(flags, body, &mut keys);
            self.keys = keys;
            let a = read.unwrap_or_else(|r| panic!("{bad}: {r:?}"));
            self.ask(LOCAL | link, flags, body, &a, &mut judge, out);
            count += 1;
        }
        self.judge(&judge, out);
        count
    }

    /// One hand-in, into the group its field 1 names (2.9, as built at S7,
    /// "In Node", item 5). The group's door reads it whole and strictly.
    fn hand(&mut self, bytes: &[u8], out: &mut NodeOut) {
        let short = "kernel: a hand-in shorter than its group's 18 bytes is the caller's fault (SHAPES 10.2)";
        let id: [u8; 16] = bytes.get(..16).and_then(|b| b.try_into().ok()).expect(short);
        let group = u16::from_le_bytes(bytes.get(16..18).and_then(|b| b.try_into().ok()).expect(short));
        if id == [0; 16] && group == 0 {
            self.root_end(bytes, out);
            return;
        }
        let number = *self.ids.get(&id).expect(
            "kernel: a hand-in naming a resource not open is the caller's fault (server/DESIGN.md 2.9, as built at S7)",
        );
        assert!(
            group < 2,
            "kernel: a hand-in for group {group} is the caller's fault: a resource has groups 0 and 1 (server/DESIGN.md 2.4)"
        );
        // A hand-in that does not fit what is left of the open batch stops
        // before a write (`links.4`; spec/SHELL.md 2.6, "Before H4c's
        // switch"): the group seals, and is handed in again the writes from
        // that one on, with the same head and outcome.
        let mut rest: Option<Vec<u8>> = None;
        loop {
            let now = rest.as_deref().unwrap_or(bytes);
            self.step_judged(number, group, Input::HandIn(now), "kernel: an id names an open resource");
            let full = self.fx.full;
            self.answers(number, out);
            let Some(at) = full else { break };
            let next = (at > 0).then(|| self.writes_from(now, at));
            self.seal_full(number, group, out);
            if next.is_some() {
                rest = next;
            }
        }
    }

    /// The sketch: one step or batch, its checks' length, its checks, then
    /// a hand-in's bytes.
    fn hand_step(&mut self, bytes: &[u8], at: Option<(u64, u64)>, out: &mut NodeOut) -> u8 {
        let mut rd = Reader::new(bytes);
        let bad = "sketch: a step does not read";
        let n = rd.u32().expect(bad);
        let checks = rd.take(u64::from(n)).expect(bad);
        let hand = rd.take(rd.left()).expect(bad);
        let id: [u8; 16] = hand[..16].try_into().expect(bad);
        let group = u16::from_le_bytes(hand[16..18].try_into().expect(bad));
        let number = *self.ids.get(&id).expect(bad);
        loop {
            self.step_judged(number, group, Input::Step { checks, hand, at }, bad);
            let (full, verdict) = (self.fx.full, self.fx.step);
            self.answers(number, out);
            if full.is_none() {
                return verdict;
            }
            self.seal_full(number, group, out);
        }
    }

    pub(crate) fn op_result(&mut self, number: u64, link: u32, ask: u64, n: u64) -> Option<Vec<u8>> {
        let r = self.resources.get_mut(&number)?;
        r.groups.iter_mut().flatten().find_map(|h| h.g.op_result(link, ask, n))
    }

    /// The sketch's reads: 6 rows at the log end by key, 7 a partition at
    /// the log end, 8 a partition and 9 rows by key as of the last take.
    fn read_step(&mut self, number: u64, form: u8, operands: &[u8], buf: &mut [u8]) -> u64 {
        let bad = "sketch: a read does not read";
        let mut o = Vec::new();
        let mut rd = Reader::new(operands);
        let r = self.resources.get_mut(&number).expect(bad);
        // Form 11: many reads in one, each its form, then its key.
        let count = if form == 6 || form == 9 || form == 11 { rd.varint().expect(bad) } else { 1 };
        for _ in 0..count {
            let form = if form == 11 { rd.u8().expect(bad) } else { form };
            let key = rd.steps().expect(bad);
            let slot = key.slot(MASK).expect(bad);
            let g = u16::from(u32::from(slot) >= SPLIT);
            let held = self.drive.as_ref().and_then(|d| d.held((r.id, g)));
            let none = crate::input::NoneHeld;
            let held: &dyn crate::input::Held = match &held {
                Some(h) => h,
                None => &none,
            };
            let group = &mut r.groups[ix(u32::from(g))].as_mut().expect(bad).g;
            match form {
                10 => {
                    group.sketch.hold = Some(slot);
                    o.push(1);
                }
                6 => group.put_end(&r.chunks, key.bytes(), held, &mut o),
                9 => group.put_taken(&r.chunks, key.bytes(), &mut o),
                1 => group.put_row(&r.chunks, key.bytes(), &mut o),
                _ => group.put_part(&r.chunks, &key.bytes()[ix(varint_len(1))..], slot, form == 8, held, &mut o),
            }
        }
        if len64(&o) > len64(buf) {
            return 0;
        }
        buf[..o.len()].copy_from_slice(&o);
        len64(&o)
    }

    /// A hand-in of the same head and outcome as `bytes`, which the door
    /// read whole, holding its writes from the `at`th on, cut from the
    /// bytes as read (`links.4`).
    #[cold]
    fn writes_from(&mut self, bytes: &[u8], at: u32) -> Vec<u8> {
        let mut keys = core::mem::take(&mut self.keys);
        let h = wire::hand::read(bytes, &mut keys).expect("kernel: a hand-in the door read reads again");
        self.keys = keys;
        let mut writes = h.writes();
        for _ in 0..at {
            writes.next();
        }
        let mut out = Vec::with_capacity(bytes.len());
        wire::hand::put_hand_in(&mut out, &h.head(), h.outcome(), writes.left());
        out.extend_from_slice(writes.bytes());
        out
    }

    /// A root call's end, a hand-in of group "none" (2.9, as built at
    /// S7b, "A root call"): read strictly, then answered at once on the
    /// call's link, with field 12 when its check was owed: `done` with the
    /// value, or the code with its reason, as a path call's end is.
    fn root_end(&mut self, bytes: &[u8], out: &mut NodeOut) {
        let mut keys = core::mem::take(&mut self.keys);
        let h = wire::hand::read(bytes, &mut keys).unwrap_or_else(|r| {
            panic!("kernel: a hand-in of group \"none\" that does not read is the caller's fault (SHAPES 10.2): {r:?}")
        });
        self.keys = keys;
        let (link, ask) = (h.head().link, h.head().ask);
        let Some((number, owed)) = self.roots.remove(&(link, ask)) else {
            // Under `Threads::Group` the call's link went down, or its
            // resource closed: no answer could reach it, so the end is
            // dropped (spec/SHELL.md 2.15, HT1's review fixes, pick 2).
            assert!(
                self.thread.is_some(),
                "kernel: the end of root call {ask} on link {link}, which Node does not keep, is the caller's fault \
                 (server/DESIGN.md 2.9, as built at S7b)"
            );
            return;
        };
        self.going.retain(|g| (g.1, g.2) != (link, ask));
        let answer = match h.outcome() {
            Outcome::Refused { code, reason: value } => Said { reason: Some(reason(value)), ..said(ask, code) },
            Outcome::Ended(value) => Said { result: Some(value), ..said(ask, DONE) },
            Outcome::Goes => panic!("kernel: wire's strict read refuses a hand-in of group \"none\" with outcome 0"),
        };
        self.answer_with(link, &answer, owed.then_some(number), out);
    }

    /// Call 8, an open: the resource's number, made the first time its
    /// name is opened, with its id and its two groups over one `Chunks`.
    /// Node reads nothing in the options at S3b.
    fn open(&mut self, name: &str) -> u64 {
        assert!(
            self.thread.is_none(),
            "kernel: call 8 on a thread of `Threads::Group` is the caller's fault: the hub hands form 10 (spec/SHELL.md \
             2.15)"
        );
        if let Some(&number) = self.names.get(name) {
            return number;
        }
        let id = resource_id(&self.project, name);
        assert!(!self.ids.contains_key(&id), "kernel: two names of one project hash to one resource id");
        let number = self.next;
        self.next += 1;
        let groups = [Some(made(id, 0, &self.index_key)), Some(made(id, 1, &self.index_key))];
        let r = Resource {
            id,
            name: String::from(name),
            chunks: Chunks::new(),
            groups,
            opened: false,
            other: crate::node::Other::default(),
        };
        self.resources.insert(number, r);
        self.ids.insert(id, number);
        self.names.insert(String::from(name), number);
        self.flow_open(number);
        self.sessions_opened(number, name);
        // A copy of each group starts (spec/SHELL.md 2.6, as built at H4b).
        self.drive.as_mut().expect(crate::node::IN).open(id, None);
        number
    }

    /// Form 10's open (spec/SHELL.md 2.15, as built at HT1, pick 1): group
    /// `group` of `name`, numbered `number` by the hub, held alone, over a
    /// chunk list and a key index of its own. A number this thread holds
    /// already, or a name, is the hub's fault.
    pub(crate) fn open_group(&mut self, number: u64, group: u16, name: &str) {
        assert!(group < 2, "kernel: form 10 names group {group}: a resource has groups 0 and 1");
        assert!(
            !self.resources.contains_key(&number) && !self.names.contains_key(name),
            "kernel: form 10 opens resource {number} on a thread that holds it (spec/SHELL.md 2.15)"
        );
        let id = resource_id(&self.project, name);
        let mut groups = [None, None];
        groups[ix(u32::from(group))] = Some(made(id, group, &self.index_key));
        let r = Resource {
            id,
            name: String::from(name),
            chunks: Chunks::new(),
            groups,
            opened: false,
            other: crate::node::Other::default(),
        };
        self.resources.insert(number, r);
        self.ids.insert(id, number);
        self.names.insert(String::from(name), number);
        self.next = self.next.max(number + 1);
        self.flow_open(number);
        self.sessions_opened(number, name);
        self.drive.as_mut().expect(crate::node::IN).open(id, Some(group));
    }

    /// Call 8, a close: the resource and its groups go, with what waits on
    /// them. Under `Threads::Group`, form 10's close.
    pub(crate) fn close(&mut self, number: u64) {
        let r = self
            .resources
            .remove(&number)
            .expect("kernel: a close of a resource not open is the caller's fault (server/DESIGN.md 2.5)");
        self.ids.remove(&r.id);
        self.names.remove(&r.name);
        self.relays.closed(number);
        self.leads.retain(|l| l.resource != number);
        self.ups.retain(|_, (n, _)| *n != number);
        self.roots.retain(|_, (n, _)| *n != number);
        self.going.retain(|g| g.0 != number);
        self.drop_hand_answers(number);
        self.fresh_closed(number);
        self.flow_close(number);
        self.lapse_closed(number);
        self.sessions_closed(number);
        self.drive.as_mut().expect(crate::node::IN).close(r.id);
    }

    /// Call 7, a listen: both groups' notices switch at the next take.
    fn listen(&mut self, number: u64, on: bool) {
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
    /// not fit.
    fn read(&mut self, number: u64, form: u8, operands: &[u8], buf: &mut [u8]) -> u64 {
        if form >= 6 {
            return self.read_step(number, form, operands, buf);
        }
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
                    let slot = key.slot(MASK).expect("kernel: a read's key holds its partition");
                    let g = u16::from(u32::from(slot) >= SPLIT);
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
                    let slot = part.slot(MASK).expect("kernel: a partition has its step");
                    (&part.bytes()[ix(varint_len(1))..], u64::from(u32::from(slot) >= SPLIT))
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
        } else {
            0
        };
        self.msg = o;
        filled
    }

    /// Call 2, a take: [`crate::hub::take`] over Node's gathered list
    /// (spec/SHELL.md 2.15, as built at HT1: Node's take and its part moved
    /// out whole, the same bytes). With none left from an earlier take it
    /// gathers first.
    fn take(&mut self, buf: &mut [u8]) -> u64 {
        if self.list.is_empty() {
            self.gather();
        }
        crate::hub::take(&mut self.list, buf)
    }

    /// Gathers the items a take hands (pick 16's order, as amended at S7a):
    /// the leadership events, then each group's notices, in resource number
    /// and group order, then the answers to own asks and handed-in writes,
    /// then each local reader's batches and ends, in the order made, then
    /// each resource held and applied since, then the calls taken, each
    /// once its resource's kind 10 has gone.
    pub(crate) fn gather(&mut self) {
        let two = self.thread.is_some();
        self.list.clear();
        let mut items = core::mem::take(&mut self.list.items);
        let mut cuts = core::mem::take(&mut self.list.cuts);
        for l in core::mem::take(&mut self.leads) {
            let Some(r) = self.resources.get(&l.resource) else { continue };
            item(&mut items, LEADERSHIP, |b| {
                put_group(b, &r.id, l.group);
                b.push(u8::from(l.gained));
                put_varint(b, l.term);
            });
        }
        for (&number, r) in &mut self.resources {
            for h in r.groups.iter_mut().flatten() {
                h.g.step(&mut r.chunks, Input::Take, &mut self.fx);
                h.made = false;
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
                    item(&mut items, AGAIN, |b| {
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
                item(&mut items, NOTICES, |b| {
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
        // Kind 12: the fresh points ended, in the order they ended (since
        // S5c), after the answers, so each entry's notices up to a read
        // index came first.
        for (_, point, reached) in core::mem::take(&mut self.ended) {
            crate::fresh::ended_item(&mut items, point, reached);
        }
        self.gather_local(&mut items);
        for (&number, r) in &mut self.resources {
            if !r.ready() {
                continue;
            }
            r.opened = true;
            // Under `group`, group 1's rows come with its half (form 5),
            // and group 1's thread hands up no kind 2 of this open before
            // form 8 says this kind 10 went.
            let mut rows = r.other.half.map_or(0, |h| h.1);
            for h in r.groups.iter().flatten() {
                h.g.read_pass(&r.chunks, &mut |_, _, _, _| rows += 1);
            }
            if two {
                crate::handoff::hand(
                    &mut self.handing,
                    HandTo::Group { resource: number, group: 1 },
                    &Hand::Gone { resource: number },
                );
            }
            item(&mut items, OPENED, |b| {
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
        // Kind 2: each call whose resource's kind 10 has gone, the link as
        // Node names it, then the whole `ASK` message (since S7a).
        let mut going = core::mem::take(&mut self.going);
        going.retain(|(number, link, _, msg)| {
            if !self.resources.get(number).is_some_and(|r| r.opened) {
                return true;
            }
            item(&mut items, CALL, |b| {
                put_u32(b, *link);
                b.extend_from_slice(msg);
            });
            false
        });
        self.going = going;
        self.list.items = items;
        self.list.cuts = cuts;
    }
}

/// A row number as it goes up the line: under `Threads::Group` the
/// group's place `place` made 2p + g, unique across the resource with its
/// group in its lowest bit (spec/SHELL.md 2.15 item 2); under `one` the
/// place's number as before.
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
fn put_group(out: &mut Vec<u8>, id: &[u8; 16], group: u16) {
    out.extend_from_slice(id);
    put_u16(out, group);
}

#[cfg(test)]
mod tests {
    use super::up;
    use crate::index::ID_MAX;

    /// Row 2's top (spec/SHELL.md 2.15 item 2): group 1's last place goes
    /// up the line as 2^32 - 3, the most a number on the line reaches, and
    /// group 0's as 2^32 - 4; under `one` a place is its own number.
    #[test]
    fn a_group_s_last_place_is_2_to_the_32_less_3_on_the_line() {
        assert_eq!(up(true, ID_MAX, 1), (1 << 32) - 3);
        assert_eq!(up(true, ID_MAX, 0), (1 << 32) - 4);
        assert_eq!(up(true, 0, 1), 1);
        assert_eq!(up(false, ID_MAX, 1), u64::from(ID_MAX));
    }
}
