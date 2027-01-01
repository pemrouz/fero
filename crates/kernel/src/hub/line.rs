//! The line's calls through the hub (spec/SHELL.md 2.15), pure: which
//! thread each part of a call goes to, and each part's answer put back as
//! the one answer.
//!
//! A [`Line`] is one life's. It holds the routing table, the gathered
//! list and the resource and point numbers, and asks the threads by one
//! door ([`Door`]): a list of parts, each a thread and an input of it,
//! given back as each part's result. The world's door steps the parts'
//! Nodes inside the call; the shell's may queue them all and then wait; a
//! replay's gives back what the threads' own replays gave.
//!
//! Every call is first recorded whole at the front (tape kind 24,
//! `input-recorder.6`), so the record holds a call even when a part of it
//! faults. A part is a pure function of the call, of what the answer of a
//! part before it said (a pass that goes on into group 1), and of which
//! resources are open on which threads.

use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use wire::code;
use wire::flow::put_end;
use wire::frame::MESSAGE_HEAD;
use wire::line::{call::TAKE, health};
use wire::num::{ix, ix64, len64, put_varint};
use wire::slot::{slot_group, SLOT_MASK};
use wire::tape::{called, put_hand, put_sessions, Event, Hand, MOST_TARGET};
use wire::Reader;

use super::{join, one_group, split_read, take, Calls, Gathered, List, Routed, Router, FRONT};
use crate::node::LOCAL;

/// What goes before an entry's message in call 1's buffer: its local link.
const ENTRY_LINK: u32 = 4;

/// What a thread is lent past the caller's room for its health rows: its own
/// journal row at its longest, 12 bytes, and a group row at its longest, 323:
/// 61 and the longest `host:port`.
const HEALTH_PAST: u64 = 335;

/// One part of a call: the thread that takes it, and what it takes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    /// The thread.
    pub thread: u64,
    /// Its input.
    pub ask: Ask,
}

/// What a thread is asked, each one input of its Node.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    /// Call 1: its entries, in the buffer's order.
    HandIn(Vec<u8>),
    /// Call 3: one whole `SUB` or `END` message, on local link 0.
    Sub(Vec<u8>),
    /// Call 4, into a buffer of `room` bytes.
    Health {
        /// The buffer's size.
        room: u64,
    },
    /// Call 6, into a buffer of `room` bytes.
    Read {
        /// The resource's number.
        resource: u64,
        /// The form.
        form: u8,
        /// The form's operands, this thread's.
        operands: Vec<u8>,
        /// The buffer's size.
        room: u64,
    },
    /// Call 10, into a buffer of `room` bytes.
    Step {
        /// The resource's number.
        resource: u64,
        /// The group.
        group: u16,
        /// The questions.
        asks: Vec<u8>,
        /// The buffer's size.
        room: u64,
    },
    /// Call 7.
    Listen {
        /// The resource's number.
        resource: u64,
        /// Whether anything listens.
        on: bool,
        /// The fields.
        fields: Vec<u8>,
    },
    /// A hand-off of the hub's (tape kind 23, forms 4, 10 to 12 and 25),
    /// its body.
    Hand(Vec<u8>),
}

impl Ask {
    /// The hand-off `h`.
    fn hand(h: &Hand<'_>) -> Ask {
        let mut body = Vec::new();
        put_hand(&mut body, h);
        Ask::Hand(body)
    }
}

/// What a thread's step gave for a part.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Got {
    /// The step's `line`: how many entries it took, or bytes it filled; or,
    /// for call 6's form 5 whose marks do not fit the room, the bytes they
    /// need, with none filled.
    pub line: u64,
    /// The bytes it filled, for a read and for health.
    pub filled: Vec<u8>,
    /// At a gather, its items and where each entry of a kind 7 or 8 item
    /// starts in them.
    pub items: Vec<u8>,
    /// See `items`.
    pub cuts: Vec<u64>,
}

/// The hub's door to the threads and to what its process keeps beside them.
pub trait Door {
    /// The front's record of call `call`, its input as SHAPES 10.1 draws
    /// it, and for a take the threads it gathers, rising (tape kind 24).
    /// It comes before any part of the call; nothing waits on it.
    fn record(&mut self, call: u8, input: &[u8], threads: &[u64]);

    /// Steps each part on its thread, those of one thread in the list's
    /// order, and gives each part's result, in the list's order. The line
    /// reads what a gather, a read and health gave; a door may give any
    /// other part's result empty, and before its thread has stepped it
    /// (spec/SHELL.md 2.15).
    fn step(&mut self, parts: Vec<Part>) -> Vec<Got>;

    /// Call 6 in form `form` whose rows are all `thread`'s: its answer in
    /// the caller's buffer, and its length, 0 when it does not fit. One
    /// part by [`Door::step`] unless the door writes its thread's answer
    /// straight into `buf` (spec/SHELL.md 2.15).
    fn read(&mut self, thread: u64, resource: u64, form: u8, operands: &[u8], buf: &mut [u8]) -> u64 {
        let ask = Ask::Read { resource, form, operands: operands.to_vec(), room: len64(buf) };
        self.step(vec![Part { thread, ask }]).first().map_or(0, |g| fill(&g.filled, buf))
    }

    /// Call 10, whose questions are all of `group`, `thread`'s: what is said
    /// to each in the caller's buffer, and its length. As [`Door::read`].
    fn ask(&mut self, thread: u64, (resource, group): (u64, u16), asks: &[u8], buf: &mut [u8]) -> u64 {
        let ask = Ask::Step { resource, group, asks: asks.to_vec(), room: len64(buf) };
        self.step(vec![Part { thread, ask }]).first().map_or(0, |g| fill(&g.filled, buf))
    }

    /// Before call 1's entries are routed, its record made, while a root
    /// call is kept: the calls whose link the front saw end before that
    /// record leave `calls` (spec/SHELL.md 2.15). Nothing by default: a
    /// door whose caller lets them go before the call.
    fn ended(&mut self, _calls: &mut Calls) {}

    /// The woken set, emptied: the threads that woke since each was last
    /// gathered, rising.
    fn woken(&mut self) -> Vec<u64>;

    /// Every thread of the life, rising, the front first.
    fn threads(&mut self) -> Vec<u64>;

    /// The threads of resource `number`'s two groups, `name` its name and
    /// `id` its id: made at the name's first open in a life, each handed
    /// the links that are up; the same ones at a reopen. The one place that
    /// says where a group runs.
    fn place(&mut self, number: u64, name: &str, id: [u8; 16]) -> [u64; 2];

    /// Resource `number` closes: its groups no longer count on their
    /// threads, for a place that weighs them ([`super::Seats`]).
    fn unplace(&mut self, _number: u64) {}

    /// The life's lapsed sessions, and those whose lapse waits (form 4).
    fn lapses(&mut self) -> (Vec<u64>, Vec<u64>);

    /// The life's known sessions (form 24; `presence-rows.5`), read in the
    /// same hold as [`Door::lapses`], rising. None by default: a door whose
    /// threads hand no register on.
    fn known(&mut self) -> Vec<u64> {
        Vec::new()
    }

    /// The journal thread's durable mark, a chain number (call 4).
    fn durable(&mut self) -> u64;

    /// The routing table changed, by an open whose parts were handed on,
    /// or by a close whose parts were not yet: what keeps a copy of it
    /// takes one now.
    fn routed(&mut self, _router: &Router) {}
}

/// `out` at the start of the caller's buffer: its length, or 0 with nothing
/// written when the buffer is too small.
fn fill(out: &[u8], buf: &mut [u8]) -> u64 {
    let Some(to) = buf.get_mut(..out.len()) else { return 0 };
    to.copy_from_slice(out);
    len64(out)
}

/// How many entries call 1's buffer holds: a hand-in takes every one
/// (spec/SHELL.md 2.15). `entries` was walked by its heads already
/// ([`Router::split_hand_in`]).
fn count(entries: &[u8]) -> u64 {
    let (mut n, mut at) = (0, 0);
    while let Some(len) = entries.get(at + ix(ENTRY_LINK + 2)..at + ix(ENTRY_LINK + MESSAGE_HEAD)) {
        let len = u32::from_le_bytes(len.try_into().expect("a message's length is 4 bytes"));
        at += ix(ENTRY_LINK + MESSAGE_HEAD) + ix(len);
        n += 1;
    }
    n
}

/// One life's line under `group`.
#[derive(Debug, Default)]
pub struct Line {
    /// The names whose id the dir holds, each with its id: held at boot,
    /// named by the front in the life with an id its opener kept, or
    /// founded here once kept. Each opens at once (spec/HEAL.md 2.3, "The
    /// wait").
    held: alloc::collections::BTreeMap<String, [u8; 16]>,
    /// The opens that wait for the front's opener to name their id, by
    /// number: each name and its options.
    waiting: alloc::collections::BTreeMap<u64, (String, Vec<u8>)>,
    /// The opens this server founds, by number, each with its name, until
    /// the home group's kind 10 says it is kept (spec/HEAL.md 2.3, "The
    /// wait"): then it is held. A close drops it.
    founding: alloc::collections::BTreeMap<u64, String>,
    /// The routing table, each link's sub numbers and the root calls handed
    /// up.
    pub router: Router,
    /// The items gathered and not yet handed to the main thread.
    list: List,
    /// The last resource number given, and the last point's.
    resource: u64,
    point: u64,
    /// The front's kind 14 items taken in the life: a take that takes one
    /// gave the main thread's wake its answer, though no item reaches it
    /// (spec/HEAL.md 2.3).
    named: u64,
}

impl Line {
    /// A life's line, with `NodeOpts.ids`, the id files the dir held.
    #[must_use]
    pub fn new(ids: &[crate::found::Known<'_>]) -> Line {
        let held = ids.iter().rev().filter_map(|k| Some((String::from(k.name), k.dir.id()?)));
        Line { held: held.collect(), ..Line::default() }
    }

    /// The front's kind 14 items taken in the life.
    #[must_use]
    pub fn named(&self) -> u64 {
        self.named
    }

    /// Whether open `number` waits for the front to name its id.
    #[must_use]
    pub fn waits(&self, number: u64) -> bool {
        self.waiting.contains_key(&number)
    }

    /// Whether every item gathered went: the next take gathers.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.list.is_empty()
    }

    /// Call `call` of SHAPES 10.1, its input as 10.1 draws it, into the
    /// caller's buffer; what the call gives.
    ///
    /// # Panics
    /// The caller's faults a Node of `Threads::One` panics on: an input
    /// that does not read, a resource not open, a take too small for its
    /// next item.
    pub fn call(&mut self, call: u8, input: &[u8], buf: &mut [u8], door: &mut impl Door) -> u64 {
        let e = called(call, input).unwrap_or_else(|b| {
            panic!("kernel: a line call {call} whose input does not read is the caller's fault (SHAPES 10.1): {b:?}")
        });
        self.step(&e, call, input, buf, door)
    }

    /// [`Line::call`] for a caller that has read the call's input already:
    /// `e` is what [`called`] gave of `call` and `input`.
    ///
    /// # Panics
    /// As [`Line::call`], but for an input that does not read.
    pub fn step(&mut self, e: &Event<'_>, call: u8, input: &[u8], buf: &mut [u8], door: &mut impl Door) -> u64 {
        if call != TAKE {
            door.record(call, input, &[]);
        }
        match *e {
            Event::HandIn(entries) => {
                if !self.router.calls.is_empty() {
                    door.ended(&mut self.router.calls);
                }
                let parts = self.router.split_hand_in(entries);
                let parts = parts.into_iter().map(|(thread, e)| Part { thread, ask: Ask::HandIn(e) }).collect();
                door.step(parts);
                count(entries)
            }
            Event::Take { .. } => self.take(input, buf, door),
            Event::Sub { link, message } => {
                self.sub(link, message, door);
                0
            }
            Event::Health { .. } => self.health(buf, door),
            Event::Read { resource, form, operands, .. } => self.read(resource, form, operands, buf, door),
            Event::Listen { resource, on, fields } => {
                let parts = self.of(resource, "listen to");
                let ask = Ask::Listen { resource, on, fields: fields.to_vec() };
                door.step(parts.map(|thread| Part { thread, ask: ask.clone() }).into());
                0
            }
            Event::Open { name, options } => self.open(name, options, door),
            // A close of an open that waits for its id: the front's record
            // drops its opener.
            Event::Close { resource } if self.waiting.remove(&resource).is_some() => 0,
            Event::Close { resource } | Event::Dropped { resource } => {
                self.founding.remove(&resource);
                let threads = self.of(resource, "close of");
                let name = self.router.close(resource);
                // The dir holds a dropped table's id no more: its name's
                // next open waits for an id of its own.
                if let (Event::Dropped { .. }, Some(name)) = (e, name) {
                    self.held.remove(&name);
                }
                door.unplace(resource);
                door.routed(&self.router);
                let ask = Ask::hand(&Hand::Close { resource });
                door.step(threads.map(|thread| Part { thread, ask: ask.clone() }).into());
                0
            }
            Event::Fresh { resource } => {
                let threads = self.of(resource, "fresh point of");
                self.point += 1;
                let point = self.point;
                assert!(
                    point <= MOST_TARGET,
                    "kernel: a life's fresh points pass 2^32, Raft's target bound (SHAPES 10.1, call 9; server/DESIGN.md 2.13)"
                );
                let ask = Ask::hand(&Hand::Fresh { resource, point });
                door.step(threads.map(|thread| Part { thread, ask: ask.clone() }).into());
                point
            }
            Event::Step { resource, group, asks, .. } => {
                let threads = self.of(resource, "step's question to");
                let thread = threads.get(ix(u32::from(group)));
                let thread = thread.expect("kernel: a call 10 to a group past 1 is the caller's fault (SHAPES 10.1)");
                door.ask(*thread, (resource, group), asks, buf)
            }
            // Call 5: the front's tape, which the caller copies itself.
            _ => 0,
        }
    }

    /// The threads of resource `number`'s groups.
    ///
    /// # Panics
    /// A resource not open: the caller's fault.
    fn of(&self, number: u64, what: &str) -> [u64; 2] {
        self.router.threads(number).unwrap_or_else(|| {
            panic!("kernel: a {what} a resource not open is the caller's fault (server/DESIGN.md 2.5): {number}")
        })
    }

    /// Call 2: with the list empty, a gather of every thread in the woken
    /// set, merged in pick 16's order, then form 25 to each, since the main
    /// thread has their items (spec/ROWSTORE.md part 2); then the take from
    /// the list's front. A turn gathers at most once: with the list not
    /// empty it gathers nothing.
    fn take(&mut self, input: &[u8], buf: &mut [u8], door: &mut impl Door) -> u64 {
        if self.list.is_empty() {
            let threads = door.woken();
            door.record(TAKE, input, &threads);
            let gather = Ask::hand(&Hand::Gather);
            let mut got = door.step(threads.iter().map(|&thread| Part { thread, ask: gather.clone() }).collect());
            let mut named = Vec::new();
            for (g, _) in got.iter_mut().zip(&threads).filter(|(_, &t)| t == FRONT) {
                take_named(&mut g.items, &mut named);
            }
            // Only while an open founded here waits for its keep.
            let look = if self.founding.is_empty() { &got[..0] } else { &got[..] };
            for (_, body) in look.iter().flat_map(|g| each(&g.items)).filter(|i| i.0 == wire::line::item::OPENED) {
                let mut r = Reader::new(body);
                let bad = "kernel: a kind 10 item reads (SHAPES 10.3)";
                if let Some(name) = self.founding.remove(&r.varint().expect(bad)) {
                    self.held.insert(name, r.take(16).expect(bad).try_into().expect(bad));
                }
            }
            let mut parts: Vec<Gathered<'_>> = threads
                .iter()
                .zip(&got)
                .map(|(&thread, g)| Gathered {
                    thread,
                    from: self.router.first(thread),
                    items: &g.items,
                    cuts: &g.cuts,
                })
                .collect();
            self.router.merge(&mut parts, &mut self.list);
            let taken = Ask::hand(&Hand::Taken);
            door.step(threads.iter().map(|&thread| Part { thread, ask: taken.clone() }).collect());
            self.named += len64(&named);
            for (number, id, founds) in named {
                if let Some((name, options)) = self.waiting.remove(&number) {
                    self.open_id(number, (id, founds), &name, &options, door);
                    if founds {
                        self.founding.insert(number, name);
                    } else {
                        self.held.entry(name).or_insert(id);
                    }
                }
            }
        } else {
            door.record(TAKE, input, &[]);
        }
        take(&mut self.list, buf)
    }

    /// Call 3: a local `SUB` to the group it names, an `END` to the thread
    /// that holds its number; one that names neither to the front. A `SUB`
    /// of a number live at another thread first ends it there, as `flow`
    /// ends it when one thread holds both.
    fn sub(&mut self, link: u32, message: &[u8], door: &mut impl Door) {
        assert!(
            link == 0,
            "kernel: a call 3 on local link {link}, not local link 0, is the caller's fault (server/DESIGN.md 2.11)"
        );
        let bad = "kernel: a call 3 whose message does not read is the caller's fault (server/DESIGN.md 2.11)";
        let (verb, flags) = (message.first().expect(bad), message.get(1).expect(bad));
        let body = message.get(ix(MESSAGE_HEAD)..).expect(bad);
        let to = match self.router.route(LOCAL | link, *verb, *flags, body) {
            Routed::To(t) => t,
            Routed::Every => panic!("{bad}"),
            Routed::Again { held, to } => {
                let sub = Reader::new(body).varint().expect(bad);
                let mut end = Vec::new();
                put_end(&mut end, sub, code::END, None, None).expect(bad);
                door.step(vec![Part { thread: held, ask: Ask::Sub(end) }]);
                to
            }
        };
        door.step(vec![Part { thread: to, ask: Ask::Sub(message.to_vec()) }]);
    }

    /// Call 4: every thread's rows as one server's (SHAPES 10.5): the
    /// journal row with the journal thread's mark, each open group's row by
    /// resource id and group, the front's link rows, then its machine rows;
    /// whole rows, until the first that does not fit. A group no thread
    /// gives a row of has no copy yet (opened again, its journal being
    /// read), and is left out as one thread leaves it out. Each thread is lent [`HEALTH_PAST`] bytes
    /// more than the caller's room, so a row it left out for want of room
    /// would start past that room here too, where no row goes.
    fn health(&mut self, buf: &mut [u8], door: &mut impl Door) -> u64 {
        let room = len64(buf);
        let threads = door.threads();
        let got = door.step(
            threads.iter().map(|&thread| Part { thread, ask: Ask::Health { room: room + HEALTH_PAST } }).collect(),
        );
        let mut out = vec![health::JOURNAL];
        let mut mark = Vec::new();
        put_varint(&mut mark, door.durable());
        put_varint(&mut out, len64(&mark));
        out.extend_from_slice(&mark);
        let bad = "kernel: a thread's health rows read";
        // Each group's row by its body's first 18 bytes, and the front's
        // other rows, as they came: every thread knows the same machines and
        // servers.
        let mut groups: Vec<(&[u8], &[u8])> = Vec::new();
        let mut fronts: Vec<&[u8]> = Vec::new();
        for (&thread, g) in threads.iter().zip(&got) {
            let mut rd = Reader::new(&g.filled);
            while !rd.is_done() {
                let from = rd;
                let kind = rd.u8().expect(bad);
                let len = rd.varint().expect(bad);
                let body = rd.take(len).expect(bad);
                match kind {
                    health::GROUP => groups.push((&body[..18], rd.since(from))),
                    health::LINK | health::MACHINE | health::BESIDE if thread == FRONT => fronts.push(rd.since(from)),
                    _ => {}
                }
            }
        }
        let mut rows: Vec<&[u8]> = Vec::new();
        for (id, group) in self.router.groups() {
            rows.extend(
                groups.iter().find(|(k, _)| k[..16] == id && k[16..] == group.to_le_bytes()).map(|(_, row)| *row),
            );
        }
        rows.append(&mut fronts);
        if len64(&out) > room {
            return 0;
        }
        for row in rows {
            if len64(&out) + len64(row) > room {
                break;
            }
            out.extend_from_slice(row);
        }
        buf[..out.len()].copy_from_slice(&out);
        len64(&out)
    }

    /// Call 6: each form's operands to the threads that hold their rows,
    /// and the answers put back as one thread's: none that does not fit
    /// whole, but a pass, which gives the rows that do.
    fn read(&mut self, resource: u64, form: u8, operands: &[u8], buf: &mut [u8], door: &mut impl Door) -> u64 {
        let threads = self.of(resource, "read of");
        let room = len64(buf);
        let part = |g: u32, operands: &[u8], room: u64| Part {
            thread: threads[ix(g)],
            ask: Ask::Read { resource, form, operands: operands.to_vec(), room },
        };
        if let Some(g) = one_group(form, operands) {
            // One thread's rows alone: its answer is the call's.
            return door.read(threads[ix(u32::from(g))], resource, form, operands, buf);
        }
        let out = match form {
            1 | 2 => {
                let split = split_read(form, operands).expect("kernel: forms 1 and 2 split");
                let asked: Vec<u32> = (0..2).filter(|&g| split.order.iter().any(|&o| u32::from(o) == g)).collect();
                let got = door.step(asked.iter().map(|&g| part(g, &split.groups[ix(g)], room)).collect());
                if got.iter().any(|g| g.filled.is_empty()) {
                    return 0;
                }
                let mut answers = [&[][..]; 2];
                for (&g, got) in asked.iter().zip(&got) {
                    answers[ix(g)] = &got.filled;
                }
                join(form, &split.order, answers)
            }
            3 => return Self::pass((resource, threads), operands, buf, door),
            4 => {
                let got = door.step(vec![part(0, operands, room), part(1, operands, room)]);
                if got.iter().any(|g| g.filled.is_empty()) {
                    return 0;
                }
                let count = |g: &Got| Reader::new(&g.filled).varint().expect("kernel: a count reads");
                let mut out = Vec::new();
                put_varint(&mut out, got.iter().map(count).sum());
                out
            }
            5 => {
                let got = door.step(vec![part(0, operands, room), part(1, operands, room)]);
                if got.iter().any(|g| g.line > room) {
                    return 0;
                }
                got.into_iter().flat_map(|g| g.filled).collect()
            }
            _ => panic!("kernel: a read in form {form} is the caller's fault (SHAPES 10.1 call 6)"),
        };
        fill(&out, buf)
    }

    /// Call 6's form 3: a pass over one partition, its group's thread's
    /// alone; or over the whole resource from the cursor's group (above bit
    /// 32), group 0's going on into group 1's with the room its rows left.
    fn pass((resource, threads): (u64, [u64; 2]), operands: &[u8], buf: &mut [u8], door: &mut impl Door) -> u64 {
        let bad = "kernel: a read's operands that do not read are the caller's fault";
        let mut rd = Reader::new(operands);
        let from = rd.varint().expect(bad);
        if rd.u8().expect(bad) != 0 {
            let slot = rd.steps().expect(bad).slot(SLOT_MASK).expect("kernel: a partition has its step");
            return door.read(threads[ix(u32::from(slot_group(slot)))], resource, 3, operands, buf);
        }
        if from >> 32 > 0 {
            return door.read(threads[1], resource, 3, operands, buf);
        }
        let n = ix64(door.read(threads[0], resource, 3, operands, buf));
        // A pass ends with a 0 and its cursor, whose last byte is 0 only for
        // the cursor 0: group 0's rows are done, so group 1's go on in the
        // room left, from its first place.
        if n == 0 || buf[n - 1] != 0 {
            return len64(&buf[..n]);
        }
        let n = n - 2;
        // Its operands: group 1's first place, and no partition.
        let mut on = Vec::new();
        put_varint(&mut on, 1 << 32);
        on.push(0);
        let rest = door.read(threads[1], resource, 3, &on, &mut buf[n..]);
        if rest > 0 || n == 0 {
            return len64(&buf[..n]) + rest;
        }
        // Group 1's first row does not fit after group 0's.
        let mut end = vec![0];
        put_varint(&mut end, 1 << 32);
        buf[n..n + end.len()].copy_from_slice(&end);
        len64(&buf[..n + end.len()])
    }

    /// Call 8, an open: the number of a name open already; else the next
    /// one, its two groups' threads handed form 10 and then form 4, and
    /// form 24 when any session is known, and only then the table
    /// (spec/SHELL.md 2.15). A thread that holds another open group gets
    /// no form 4 or 24: it stepped every form 2, 7 and 24 itself, and the
    /// thread whose lapse waits would hold its own sessions' attempts for
    /// nothing (spec/SHELL.md 2.15).
    fn open(&mut self, name: &str, options: &[u8], door: &mut impl Door) -> u64 {
        if let Some(number) = self.router.number(name) {
            return number;
        }
        if let Some((&number, _)) = self.waiting.iter().find(|(_, w)| w.0 == name) {
            return number;
        }
        self.resource += 1;
        let number = self.resource;
        match self.held.get(name) {
            Some(&id) => self.open_id(number, (id, false), name, options, door),
            // The front's opener names its id (SHAPES 10.3 kind 14).
            None => drop(self.waiting.insert(number, (String::from(name), options.to_vec()))),
        }
        number
    }

    /// Opens `name` as `number` with `id`, founded on the home group's
    /// thread when `founds`: form 10 to each group's thread, then form 4
    /// and 24, then the table.
    fn open_id(
        &mut self,
        number: u64,
        (id, founds): ([u8; 16], bool),
        name: &str,
        options: &[u8],
        door: &mut impl Door,
    ) {
        let threads = door.place(number, name, id);
        let (lapsed, waiting) = door.lapses();
        let known = door.known();
        let (mut l, mut w, mut k) = (Vec::new(), Vec::new(), Vec::new());
        put_sessions(&mut l, &lapsed);
        put_sessions(&mut w, &waiting);
        put_sessions(&mut k, &known);
        let mut parts = Vec::new();
        for (group, thread) in (0u16..).zip(threads) {
            let open = Hand::Open { resource: number, group, id, founds: founds && group == 0, name, options };
            parts.push(Part { thread, ask: Ask::hand(&open) });
            if self.router.first(thread).is_none() {
                parts.push(Part { thread, ask: Ask::hand(&Hand::Lapses { lapsed: &l, waiting: &w }) });
                if !known.is_empty() {
                    parts.push(Part { thread, ask: Ask::hand(&Hand::Known { sessions: &k }) });
                }
            }
        }
        door.step(parts);
        self.router.open(number, id, name, threads);
        door.routed(&self.router);
    }
}

/// Takes the front's kind 14 items, last in its gather, out of `items`:
/// each open's number, its id and whether this server founds it.
fn take_named(items: &mut Vec<u8>, named: &mut Vec<(u64, [u8; 16], bool)>) {
    let (bad, mut cut) = ("kernel: the front's kind 14 item reads (SHAPES 10.3)", items.len());
    for (_, body) in each(items).filter(|i| i.0 == wire::line::item::NAMED) {
        cut -= 5 + body.len();
        let mut r = Reader::new(body);
        let (number, id) = (r.varint().expect(bad), r.take(16).expect(bad).try_into().expect(bad));
        named.push((number, id, r.u8().expect(bad) == 1));
    }
    items.truncate(cut);
}

/// Each item of a gather's `items`, its kind and its body.
fn each(items: &[u8]) -> impl Iterator<Item = (u8, &[u8])> {
    let mut r = Reader::new(items);
    core::iter::from_fn(move || Some((r.u8().ok()?, r.u32().ok().and_then(|len| r.take(u64::from(len)).ok())?)))
}
