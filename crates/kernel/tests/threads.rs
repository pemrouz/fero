//! Node over a set of groups (spec/SHELL.md 2.15): Nodes of one server
//! under `Threads::Group`, each a kernel thread that holds one group of a
//! resource, or none (the front, thread 0), each driving its own Raft
//! through the harness of `tests/common/peers.rs`. Every hand-off between
//! them (tape kind 23) is carried by hand, as `io` will carry it, and the
//! hub's pure part (`kernel::hub`) merges and takes their gathers.
//!
//! - Row 1: a resource's two groups are never on one thread. Each Node
//!   holds the one group its form 10 names; a second group of the resource
//!   on a thread, and call 8 on one, are the caller's fault. Red on a build
//!   whose form 10 opens both groups.
//! - Row 2: each group's row numbers are its own places p, 2p + g on the
//!   line, unique across the resource past a chunk a group, and call 6's
//!   form 2 reads each back on its group's thread alone. Red on a build
//!   whose groups share one number space (p on the line).
//! - Row 10: one kind 10 a resource, from the home thread once group 1's
//!   half came (form 5), and group 1's thread hands up no kind 2 before
//!   form 8 says that kind 10 went. Red on a build with no form 8, whose
//!   group 1 hands its calls up at once.
//! - Row 12's merge half: two threads' gathers (form 12) merged by the hub
//!   in pick 16's order, both groups' notices side by side before any
//!   other item, and taken in small rooms with nothing lost. Red on a hub
//!   that lays the parts end to end. It is in `ahead`, with the take made
//!   ahead's rows.
//! - Each form between Nodes: 1 (field 12 names the other group's leader,
//!   and a form of an open the thread does not hold is dropped); 2, 3, 4
//!   and 7 (the lapse's two phases: an attempt held, no end before the
//!   apply, the held attempts judged after it, a thread opened while a
//!   lapse waits holding it, form 7's 0, and the held attempts let go at
//!   a lost lead and dropped at a close); 6 and 11 (a fresh point's
//!   halves, one kind 12); 9 (a sub dropped with no `END`); kind 24 on the
//!   front alone; kind 25 (a thread takes only the messages its list
//!   names); and a forward's ask number tagged with its thread.
//! - Who pings: each thread once at a member link's up, then the front
//!   alone, every `ping_ms`.
//! - The hub's open hands call 8's options to both groups' threads, so
//!   `rows: false` reaches each (`tests/rowless.rs`, R3).
//!
//! `input-recorder.2`'s site at kind 25, `client-sessions.5`'s at the
//! lapse's two phases and `stream-rows.1`'s are each switched off in a copy
//! of this binary, which must fail (gate 10).

mod ahead;
mod common;
mod in_part;
mod lapses;
use common::KNOWN;

extern crate alloc;

use core::panic::AssertUnwindSafe;
use std::panic::catch_unwind;

use common::peers::{self, framed, group_of, hello, key_of, lease, part, session, Key, Peers, Raft};
use kernel::hub::{self, merge, tag, Calls, Gathered, List};
use kernel::{name_hash, HandTo, LineCall, Node, NodeIn, NodeOpts, NodeOut, RowBody, Tape, Threads};
#[cfg(feature = "switch")]
use rule::copy::bites;
use wire::answer::{Member, DONE, LAPSED};
use wire::ask::{begin_ask, put_ask_mark, put_ask_write, put_call, AskHead, AskKind, Check, Guard, NO_PATH};
use wire::change::{Step, Type};
use wire::code::NO_LEADER;
use wire::frame::{self, end_message, ANNOUNCE, ANSWER, ASK, DELTA, END, PING, SNAP, WITHDRAW};
use wire::link::Role;
use wire::raft::Kind;
use wire::tape::{self, put_sessions, read_hand, Hand, Header};
use wire::value::{put_value, Value};
use wire::Keys;

/// The cluster: this server is number 0, third by peer id.
const MEMBERS: [Member<'static>; 3] = [
    Member { peer: 30, id: [1; 16], address: "me:1" },
    Member { peer: 10, id: PEER, address: "peer:2" },
    Member { peer: 20, id: [8; 16], address: "other:3" },
];
const PEER: [u8; 16] = [9; 16];

const SESSION_MS: u64 = 1_500;
const ELECTION_MS: u64 = 10;

const SESSIONS: &str = "#sessions";
const ORDERS: &str = "orders";
const ITEMS: &str = "items";

/// The resource numbers the hub gives in these rows.
const SESSIONS_NO: u64 = 1;
const ORDERS_NO: u64 = 2;
const ITEMS_NO: u64 = 3;

/// The client link every row's asks come on.
const LINK: u32 = 1;

/// Field 12's hints: this server is third by peer id; 255, none known.
const ME: u8 = 2;
const NONE: u8 = 255;

/// SHAPES 10.3's item kinds these rows read.
const CALL: u8 = 2;
const LEADERSHIP: u8 = 3;
const NOTICES: u8 = 7;
const AGAIN: u8 = 8;
const OPENED: u8 = 10;
const FRESH: u8 = 12;
const MORE: u8 = 13;

fn id(name: &str) -> [u8; 16] {
    name_hash("shop", name)
}

/// A write to `name`'s row `rows`, ask `ask`, number `number` in `stream`:
/// an update to the int 1, or a remove; with no check, field 3 naming the
/// resource.
fn write(ask: u64, name: &str, rows: &[&str], stream: u64, number: u64) -> Vec<u8> {
    let head = AskHead {
        ask,
        kind: AskKind::Write,
        resource: id(name),
        check: None,
        stream,
        number,
        floor: 0,
        copy: 0,
        call_id: 1,
        time_left: 1000,
        before: number - 1,
        stage: 0,
        path: NO_PATH,
        count: 1,
    };
    let mut m = Vec::new();
    let at = begin_ask(&mut m, &head);
    let steps: Vec<Step<'_>> = rows.iter().map(|r| Step::Text(r)).collect();
    let mut v = Vec::new();
    put_value(&mut v, &Value::Int(1));
    put_ask_write(&mut m, Type::Update, &steps, &[], None, Some(&v), Guard::None);
    end_message(&mut m, at, 0).unwrap();
    m
}

/// A hint for `ORDERS`, ask `ask`, with a check that passes: its answer
/// carries field 12.
fn hint(ask: u64) -> Vec<u8> {
    let head = AskHead {
        ask,
        kind: AskKind::Hint,
        resource: [0; 16],
        check: Some(Check { name: ORDERS, version: 1, incarnation: 0 }),
        stream: 5,
        number: 0,
        floor: 0,
        copy: 0,
        call_id: 0,
        time_left: 1000,
        before: 0,
        stage: 0,
        path: NO_PATH,
        count: 0,
    };
    let mut m = Vec::new();
    let at = begin_ask(&mut m, &head);
    end_message(&mut m, at, 0).unwrap();
    m
}

/// A path call of method `m` on `["<a partition of g>", "r"]` of `ORDERS`,
/// ask `ask`, number 1 in stream 5, with a check that passes.
fn call(ask: u64, g: u16) -> Vec<u8> {
    call_of(ask, g, 5)
}

/// The same in stream `stream`.
fn call_of(ask: u64, g: u16, stream: u64) -> Vec<u8> {
    let p = part(g);
    let mut path = Vec::new();
    wire::change::put_key(&mut path, &[Step::Text(&p), Step::Text("r")], &[]);
    call_at(ask, stream, 1, &path)
}

/// Call `m` of `ORDERS` with the value 7, ask `ask`, with a check that
/// passes: in stream `stream`, its number `number`, at `path`.
fn call_at(ask: u64, stream: u64, number: u64, path: &[u8]) -> Vec<u8> {
    let head = AskHead {
        ask,
        kind: AskKind::Call,
        resource: [0; 16],
        check: Some(Check { name: ORDERS, version: 1, incarnation: 0 }),
        stream,
        number,
        floor: 0,
        copy: 0,
        call_id: 1,
        time_left: 1000,
        before: 0,
        stage: 0,
        path,
        count: 0,
    };
    let mut m = Vec::new();
    let at = begin_ask(&mut m, &head);
    let mut v = Vec::new();
    put_value(&mut v, &Value::Int(7));
    put_call(&mut m, "m", &v);
    end_message(&mut m, at, 0).unwrap();
    m
}

/// A list's items, each its kind and body.
fn items(mut b: &[u8]) -> Vec<(u8, Vec<u8>)> {
    let mut out = Vec::new();
    while !b.is_empty() {
        let len = usize::try_from(u32::from_le_bytes(b[1..5].try_into().unwrap())).unwrap();
        out.push((b[0], b[5..5 + len].to_vec()));
        b = &b[5 + len..];
    }
    out
}

fn kinds(b: &[u8]) -> Vec<u8> {
    items(b).into_iter().map(|i| i.0).collect()
}

/// A gather's notices (kind 7), each its group and the row number it
/// carries on the line, read at each entry's start the cuts name.
fn numbers(items: &[u8], cuts: &[u64]) -> Vec<(u16, u64)> {
    let mut out = Vec::new();
    let mut at = 0;
    let mut cuts = cuts.iter().map(|&c| usize::try_from(c).unwrap()).peekable();
    while at < items.len() {
        let len = usize::try_from(u32::from_le_bytes(items[at + 1..at + 5].try_into().unwrap())).unwrap();
        let end = at + 5 + len;
        let g = u16::from_le_bytes(items[at + 5 + 16..at + 5 + 18].try_into().unwrap_or([0, 0]));
        while let Some(c) = cuts.next_if(|&c| c < end) {
            assert_eq!(items[at], NOTICES, "a cut falls in a kind 7 item");
            let mut r = wire::Reader::new(&items[c + 1..]);
            out.push((g, r.varint().unwrap()));
        }
        at = end;
    }
    out
}

/// A Node of `Threads::Group`, its tape and effects, the harness's peers,
/// and what the rows read of it.
struct T {
    node: Node,
    tape: Tape,
    out: NodeOut,
    peers: Peers,
    /// The hand-offs its steps made that no row has carried yet.
    hands: Vec<(HandTo, Vec<u8>)>,
    /// The resource numbers and groups it holds, as its forms 10 opened.
    holds: Vec<(u64, u16)>,
    /// The answers on client links, each its link, ask number and code.
    said: Vec<(u32, u64, u8)>,
}

impl Raft for T {
    fn node(&self) -> &Node {
        &self.node
    }
    fn out(&self) -> &NodeOut {
        &self.out
    }
    fn peers(&mut self) -> &mut Peers {
        &mut self.peers
    }
    fn input(&mut self, input: NodeIn<'_>) {
        self.step(input);
    }
}

impl T {
    /// Kernel thread `thread` of a server of life seed 7, with a first tick
    /// at 1 ms.
    fn new(thread: u64) -> T {
        T::with(thread, peers::DIALS)
    }

    /// The same, its Raft on `dials`.
    fn with(thread: u64, dials: kernel::Dials) -> T {
        common::arm();
        let o = NodeOpts {
            project: "shop",
            member: [1; 16],
            disk: [1; 16],
            seed: [7; 16],
            index_key: kernel::index::Key::FIXED,
            members: &MEMBERS,
            disks: &[],
            dials: flow::Dials::default(),
            fresh_ms: 20,
            session_ms: SESSION_MS,
            election_ms: ELECTION_MS,
            consensus: dials,
            threads: Threads::Group { thread },
            ids: KNOWN,
            one_box: true,
        };
        let mut t = T {
            node: Node::new(&o),
            tape: Tape::new(&Header { epoch: 1, member: [1; 16] }, 1),
            out: NodeOut::default(),
            peers: Peers::new("shop", &MEMBERS, [1; 16], [7; 16]),
            hands: Vec::new(),
            holds: Vec::new(),
            said: Vec::new(),
        };
        t.tick(1);
        t
    }

    /// Steps on one input, and keeps its hand-offs, its batches and the
    /// answers on client links.
    fn step(&mut self, i: NodeIn<'_>) {
        self.node.step(i, &mut self.tape, &mut self.out);
        self.peers.saw(&self.node, &self.out);
        self.hands.extend(self.out.hands.iter().cloned());
        let mut keys = Keys::new();
        for (link, f) in &self.out.frames {
            if *link >= peers::LINK {
                continue;
            }
            let read = frame::read(f, frame::CAP).unwrap();
            for m in read.messages().filter(|m| m.verb == ANSWER) {
                let a = wire::answer::answer(m.flags, m.body, &mut keys).unwrap();
                self.said.push((*link, a.ask, a.code));
            }
        }
    }

    /// One hand-off, from its kind 23 body.
    fn hand(&mut self, body: &[u8]) {
        let mut keys = Keys::new();
        let h = read_hand(body, &mut keys).expect("a hand-off a Node made reads");
        self.step(NodeIn::Hand(h));
    }

    /// One hand-off, as the hub or `io` makes it.
    fn form(&mut self, h: &Hand<'_>) {
        self.step(NodeIn::Hand(*h));
    }

    /// Form 10: group `group` of `name`, numbered `number`.
    fn open(&mut self, number: u64, group: u16, name: &str) {
        self.form(&Hand::Open { resource: number, group, id: id(name), founds: false, name, options: &[8, 0] });
        self.holds.push((number, group));
    }

    /// Form 12, its items and its kind 7 and 8 entries' starts, then form 25,
    /// as the hub sends once it has merged them (spec/ROWSTORE.md part 2).
    fn gather(&mut self) -> (Vec<u8>, Vec<u64>) {
        let got = self.ahead();
        self.form(&Hand::Taken);
        got
    }

    /// Form 12 alone: the take made ahead, not yet taken.
    fn ahead(&mut self) -> (Vec<u8>, Vec<u64>) {
        self.form(&Hand::Gather);
        (self.out.items.clone(), self.out.cuts.clone())
    }

    /// Form 10's close of resource `number`, every row handed out marked
    /// durable first, then group `g` of `name` opened again as resource
    /// `number` + 10, restored from the journal as the open asks.
    fn reopen(&mut self, number: u64, g: u16, name: &str) {
        self.durable();
        self.form(&Hand::Close { resource: number });
        self.open(number + 10, g, name);
        assert_eq!(self.out.restores.len(), 1, "a reopen asks the journal");
        let rows: Vec<kernel::Row> = self.peers.journal.values().cloned().collect();
        let (first, last) = (rows[0].chain, rows[rows.len() - 1].chain);
        self.step(NodeIn::Boot { first, last, end: true, rows: &rows });
    }

    /// Server `leader` leads group `g` of `name` in term 1, by its
    /// heartbeat.
    fn follows(&mut self, name: &str, g: u16, leader: u32) {
        self.heartbeat(key_of(name, g), 1, leader);
    }

    /// The helper's `APPENDED` up to entry `index` of group `g` of `name`,
    /// every row marked durable first: the entries up to it commit.
    fn ack_to(&mut self, name: &str, g: u16, index: u64) {
        let key = key_of(name, g);
        self.durable();
        let p = self.peers.helper();
        let (from, me) = (self.peers.id(p), self.peers.me_id());
        let term = self.view(key).term;
        self.by_peer(p, &peers::appended(key, (from, me, term), index, Kind::Entries, None));
    }

    /// The index of the first batch appended for group `g` of `name` and
    /// not yet committed.
    fn first_pending(&self, name: &str, g: u16) -> u64 {
        let key = key_of(name, g);
        self.peers.pending(key).next().expect("a batch appended and not committed").1
    }

    /// The batches appended for group `g` of `name` and not yet committed.
    fn proposed(&self, name: &str, g: u16) -> usize {
        let key = key_of(name, g);
        self.peers.pending(key).count()
    }

    /// A client's link `link` comes up.
    fn client(&mut self, link: u32) {
        self.step(NodeIn::LinkUp { link, hello: &hello(Role::Client, [0; 16]) });
        assert_eq!(self.out.closed, []);
    }

    /// One frame of `messages` on `link`.
    fn send(&mut self, link: u32, messages: &[u8]) {
        self.step(NodeIn::Frame { link, bytes: &framed(messages) });
        assert_eq!(self.out.closed, [], "a row's frame closes no link");
    }

    /// The answers on client links since the last call.
    fn said(&mut self) -> Vec<(u32, u64, u8)> {
        core::mem::take(&mut self.said)
    }

    /// The hand-offs made since the last call.
    fn handed(&mut self) -> Vec<(HandTo, Vec<u8>)> {
        core::mem::take(&mut self.hands)
    }

    /// The last step's messages on `link`, each its verb.
    fn verbs(&self, link: u32) -> Vec<u8> {
        let mut out = Vec::new();
        for (l, f) in &self.out.frames {
            if *l == link {
                out.extend(frame::read(f, frame::CAP).unwrap().messages().map(|m| m.verb));
            }
        }
        out
    }

    /// Field 12's leader hints of `ORDERS`, by a hint's answer on `LINK`.
    fn hints(&mut self) -> [u8; 2] {
        self.send(LINK, &hint(0));
        let mut keys = Keys::new();
        for (l, f) in &self.out.frames {
            if *l != LINK {
                continue;
            }
            if let Some(m) = frame::read(f, frame::CAP).unwrap().messages().find(|m| m.verb == ANSWER) {
                let a = wire::answer::answer(m.flags, m.body, &mut keys).unwrap();
                let c = a.check.expect("a hint's answer carries field 12");
                let h: Vec<u8> = c.groups.map(|g| g.leader).collect();
                self.said.clear();
                return [h[0], h[1]];
            }
        }
        panic!("no answer to the hint");
    }

    /// The tape reads whole: every row's tape must.
    fn done(&self) {
        let read = tape::read(&self.tape.buf).unwrap_or_else(|r| panic!("the tape does not read: {r:?}"));
        assert_eq!(read.torn, 0);
    }

    /// The tape's events, each read whole, its digests passed over.
    fn events(&self) -> Vec<tape::Event<'_>> {
        tape::read(&self.tape.buf).unwrap().iter().filter(|e| !matches!(e, tape::Event::Digest { .. })).collect()
    }
}

/// The threads of one server, and the hand-offs carried between them as
/// `io` carries them.
struct World {
    ts: Vec<T>,
    /// Whether threads are shared (spec/SHELL.md 2.15): forms 2 and 7 go
    /// to every thread but the sender.
    shared: bool,
}

impl World {
    /// Each thread's [`T::done`].
    fn done(&self) {
        self.ts.iter().for_each(T::done);
    }

    /// Every hand-off made and not yet carried, carried to the threads it
    /// names, again until none is left: what went to `io` itself.
    fn carry(&mut self) -> Vec<Vec<u8>> {
        let mut io = Vec::new();
        loop {
            let mut moving = Vec::new();
            for (i, t) in self.ts.iter_mut().enumerate() {
                moving.extend(t.handed().into_iter().map(|h| (i, h)));
            }
            if moving.is_empty() {
                return io;
            }
            for (from, (to, body)) in moving {
                match to {
                    HandTo::Io => io.push(body),
                    HandTo::Group { resource, group } => {
                        for t in self.ts.iter_mut().filter(|t| t.holds.contains(&(resource, group))) {
                            t.hand(&body);
                        }
                    }
                    HandTo::Others { resource, group } => {
                        assert!(self.ts[from].holds.contains(&(resource, group)), "form 2 and 7 name the sender");
                        let shared = self.shared;
                        for (i, t) in self.ts.iter_mut().enumerate() {
                            if i != from && (shared || !t.holds.iter().any(|h| h.0 == resource)) {
                                t.hand(&body);
                            }
                        }
                    }
                }
            }
        }
    }
}

/// `ORDERS` open on two threads: thread 1 holds group 0, thread 2 group 1.
fn two() -> (T, T) {
    let mut a = T::new(1);
    a.open(ORDERS_NO, 0, ORDERS);
    let mut b = T::new(2);
    b.open(ORDERS_NO, 1, ORDERS);
    (a, b)
}

/// The groups a Node's Raft holds a copy of.
fn copies(t: &T) -> Vec<Key> {
    t.node.copies().map(|(k, _)| k).collect()
}

// Row 1.

/// Row 1: each thread holds the one group its form 10 names, its Raft a
/// copy of that group alone; a second group of the resource on a thread,
/// and call 8 on any thread, are the caller's fault, each a panic after
/// its record.
#[test]
fn row_1_a_resource_s_two_groups_are_never_on_one_thread() {
    let (mut a, mut b) = two();
    assert_eq!(copies(&a), [key_of(ORDERS, 0)]);
    assert_eq!(copies(&b), [key_of(ORDERS, 1)]);
    assert!(a.node.group(ORDERS_NO, 0).is_some() && a.node.group(ORDERS_NO, 1).is_none());
    assert!(b.node.group(ORDERS_NO, 1).is_some() && b.node.group(ORDERS_NO, 0).is_none());
    // The other group on a thread that holds one.
    let o = Hand::Open { resource: ORDERS_NO, group: 1, id: id(ORDERS), founds: false, name: ORDERS, options: &[8, 0] };
    let again = catch_unwind(AssertUnwindSafe(|| a.node.step(NodeIn::Hand(o), &mut a.tape, &mut a.out)));
    assert!(again.is_err(), "a thread that holds group 0 takes group 1 of the same resource");
    assert!(matches!(a.events().last(), Some(tape::Event::Hand(Hand::Open { group: 1, .. }))));
    // Call 8 on a thread: the hub hands form 10 in its place.
    let open = LineCall::Open { name: ITEMS, options: &[8, 0] };
    let called = catch_unwind(AssertUnwindSafe(|| b.node.step(NodeIn::Line(open), &mut b.tape, &mut b.out)));
    assert!(called.is_err(), "call 8 on a thread of `Threads::Group`");
    assert!(matches!(b.events().last(), Some(tape::Event::Open { .. })));
    b.done();
}

// Row 2.

/// Row 2: past a chunk of places a group (1,024), every number on the
/// line is 2p + g, its group its lowest bit, none shared between the
/// groups, and call 6's form 2 reads each back on its own group's thread,
/// a number of the other group's naming no place there.
#[test]
fn row_2_each_group_s_numbers_are_its_own_2p_plus_g_on_the_line() {
    let (mut a, mut b) = two();
    a.gain(ORDERS, 0);
    b.gain(ORDERS, 1);
    a.client(LINK);
    b.client(LINK);
    let n = u64::from(kernel::chunks::CHUNK) + 6;
    for (t, g) in [(&mut a, 0u16), (&mut b, 1)] {
        let p = part(g);
        let stream = 5 + u64::from(g);
        let mut k = 1;
        while k <= n {
            let mut m = Vec::new();
            for i in k..(k + 200).min(n + 1) {
                m.extend_from_slice(&write(i, ORDERS, &[&p, &format!("r{i}")], stream, i));
            }
            t.send(LINK, &m);
            t.commit(ORDERS, g);
            k += 200;
        }
        let said = t.said();
        assert_eq!(said.len(), usize::try_from(n).unwrap());
        assert!(said.iter().all(|s| s.2 == DONE), "every write done: {said:?}");
    }
    let (ia, ca) = a.gather();
    let (ib, cb) = b.gather();
    let na = numbers(&ia, &ca);
    let nb = numbers(&ib, &cb);
    assert_eq!(na.len(), usize::try_from(n).unwrap());
    assert_eq!(nb.len(), usize::try_from(n).unwrap());
    assert!(na.iter().all(|&(g, x)| g == 0 && x % 2 == 0), "group 0's numbers are even");
    assert!(nb.iter().all(|&(g, x)| g == 1 && x % 2 == 1), "group 1's numbers are odd");
    let mut all: Vec<u64> = na.iter().chain(&nb).map(|x| x.1).collect();
    all.sort_unstable();
    all.dedup();
    assert_eq!(all.len(), na.len() + nb.len(), "no number is both groups'");
    let top = |v: &[(u16, u64)]| v.iter().map(|x| x.1 / 2).max().unwrap();
    assert!(top(&na) >= u64::from(kernel::chunks::CHUNK) && top(&nb) >= u64::from(kernel::chunks::CHUNK));
    // Form 2 by number: each thread reads its own group's back, and names
    // no place for the other's.
    let last = (na.last().unwrap().1, nb.last().unwrap().1);
    let mut ops = Vec::new();
    wire::num::put_varint(&mut ops, 2);
    wire::num::put_varint(&mut ops, last.0);
    wire::num::put_varint(&mut ops, last.1);
    for (t, g) in [(&mut a, 0u16), (&mut b, 1)] {
        let mut buf = vec![0; 1 << 12];
        t.step(NodeIn::Line(LineCall::Read { resource: ORDERS_NO, form: 2, operands: &ops, buf: &mut buf }));
        let got = &buf[..usize::try_from(t.out.line).unwrap()];
        let mut r = wire::Reader::new(got);
        let mut found = Vec::new();
        for _ in 0..2 {
            let key = r.steps().unwrap();
            if key.left() == 0 {
                found.push(None);
                continue;
            }
            let steps: Vec<String> = key
                .map(|s| match s {
                    Step::Text(t) => t.to_string(),
                    Step::Number(n) => n.to_string(),
                })
                .collect();
            assert_eq!(r.u8().unwrap(), 1, "the row is there");
            r.position().unwrap();
            r.skip_value().unwrap();
            found.push(Some(steps));
        }
        assert!(r.is_done());
        let want = Some(vec![part(g), format!("r{n}")]);
        if g == 0 {
            assert_eq!(found, [want, None], "thread 1 reads group 0's number alone");
        } else {
            assert_eq!(found, [None, want], "thread 2 reads group 1's number alone");
        }
    }
    // The numbers every other way out gives are the same 2p + g numbers:
    // form 1 by key, form 3's pass, and kind 8 after listening went off
    // and on.
    for (t, g, told) in [(&mut a, 0u16, &na), (&mut b, 1, &nb)] {
        let p = part(g);
        let told: Vec<u64> = told.iter().map(|x| x.1).collect();
        // Form 1: the last row by its key.
        let mut ops = Vec::new();
        wire::num::put_varint(&mut ops, 1);
        wire::change::put_steps(&mut ops, &[Step::Text(&p), Step::Text(&format!("r{n}"))]);
        let mut buf = vec![0; 1 << 12];
        t.step(NodeIn::Line(LineCall::Read { resource: ORDERS_NO, form: 1, operands: &ops, buf: &mut buf }));
        let mut r = wire::Reader::new(&buf[..usize::try_from(t.out.line).unwrap()]);
        assert_eq!(r.u8().unwrap(), 1, "the row is there");
        assert_eq!(r.varint().unwrap(), *told.last().unwrap(), "form 1 gives group {g}'s number");
        // Form 3: a pass over the group's partition, place by place.
        let mut passed = Vec::new();
        let mut from = 0;
        loop {
            let mut ops = Vec::new();
            wire::num::put_varint(&mut ops, from);
            ops.push(1);
            wire::change::put_steps(&mut ops, &[Step::Text(&p)]);
            let mut buf = vec![0; 1 << 16];
            t.step(NodeIn::Line(LineCall::Read { resource: ORDERS_NO, form: 3, operands: &ops, buf: &mut buf }));
            let mut r = wire::Reader::new(&buf[..usize::try_from(t.out.line).unwrap()]);
            while r.u8().unwrap() == 1 {
                r.steps().unwrap();
                passed.push(r.varint().unwrap());
                r.position().unwrap();
                r.skip_value().unwrap();
            }
            from = r.varint().unwrap();
            if from == 0 {
                break;
            }
        }
        passed.sort_unstable();
        let mut want = told.clone();
        want.sort_unstable();
        assert_eq!(passed, want, "form 3 gives group {g}'s numbers");
        // Kind 8: listening off and on, three rows written again.
        let listen = |t: &mut T, on: bool| {
            t.step(NodeIn::Line(LineCall::Listen { resource: ORDERS_NO, on, fields: &[0] }));
        };
        listen(t, true);
        t.gather();
        listen(t, false);
        listen(t, true);
        let stream = 5 + u64::from(g);
        let mut m = Vec::new();
        for i in 1..=3 {
            m.extend_from_slice(&write(n + i, ORDERS, &[&p, &format!("r{i}")], stream, n + i));
        }
        t.send(LINK, &m);
        t.commit(ORDERS, g);
        assert_eq!(t.said().len(), 3);
        let (items, cuts) = t.gather();
        assert_eq!(kinds(&items), [AGAIN], "one kind 8 in place of the notices");
        let again: Vec<u64> =
            cuts.iter().map(|&c| wire::Reader::new(&items[usize::try_from(c).unwrap()..]).varint().unwrap()).collect();
        assert_eq!(again, told[..3], "kind 8 gives group {g}'s numbers");
    }
    a.done();
    b.done();
}

// Row 10.

/// Row 10: the home thread gives kind 10 once, with both halves' rows,
/// only after group 1's half (form 5); group 1's thread gives none, and
/// hands up no kind 2 of the open before form 8, so no take carries a call
/// before its resource's kind 10. At a reopen with rows in both groups,
/// its row count is group 0's and group 1's together.
#[test]
fn row_10_one_kind_10_a_resource_with_both_halves_and_no_kind_2_before_it() {
    let (a, b) = two();
    let mut w = World { ts: vec![a, b], shared: false };
    w.ts[0].gain(ORDERS, 0);
    // Group 1's thread takes a call before its copy is held: it leads and
    // has applied, but form 5 has not reached the home thread yet.
    w.ts[1].gain(ORDERS, 1);
    w.ts[1].client(9);
    let c = call(0, 1);
    w.ts[1].send(9, &c);
    w.ts[1].commit(ORDERS, 1);
    // Form 5 and the forms 1 wait; the home thread gives no kind 10.
    let (home, _) = w.ts[0].gather();
    assert!(!kinds(&home).contains(&OPENED), "no kind 10 before group 1's half");
    let (one, _) = w.ts[1].gather();
    assert!(!kinds(&one).contains(&CALL), "group 1 holds its call before form 8");
    assert!(!kinds(&one).contains(&OPENED), "group 1's thread gives no kind 10");
    // Group 1's half reaches the home thread: kind 10, with both halves.
    let halves = w.ts[1].handed();
    assert!(halves.iter().any(|(to, b)| *to == HandTo::Group { resource: ORDERS_NO, group: 0 } && b[0] == 5));
    for (_, body) in &halves {
        w.ts[0].hand(body);
    }
    let (home, _) = w.ts[0].gather();
    let opened: Vec<Vec<u8>> = items(&home).into_iter().filter(|i| i.0 == OPENED).map(|i| i.1).collect();
    assert_eq!(opened.len(), 1, "one kind 10");
    let mut r = wire::Reader::new(&opened[0]);
    assert_eq!(r.varint().unwrap(), ORDERS_NO);
    // Form 8 went with it, to group 1's thread alone.
    let gone = w.ts[0].handed();
    let eights: Vec<_> = gone.iter().filter(|h| h.1[0] == 8).collect();
    assert_eq!(eights.len(), 1);
    assert_eq!(eights[0].0, HandTo::Group { resource: ORDERS_NO, group: 1 });
    // Group 1's thread, gathered before form 8: still no call.
    let (one, _) = w.ts[1].gather();
    assert!(!kinds(&one).contains(&CALL), "no kind 2 before form 8");
    w.ts[1].hand(&eights[0].1);
    let (one, _) = w.ts[1].gather();
    assert_eq!(items(&one).into_iter().filter(|i| i.0 == CALL).count(), 1, "the call goes up after form 8");
    // Later gathers: no kind 10 again.
    w.carry();
    let (home, _) = w.ts[0].gather();
    assert!(!kinds(&home).contains(&OPENED), "kind 10 comes once");
    // Two rows of group 0 and three of group 1, then both groups opened
    // again, numbered `ORDERS_NO` + 10: the reopen's one kind 10 counts
    // all five, group 1's by its form 5.
    let rows = |g: u16, n: u64| -> Vec<u8> {
        (1..=n).flat_map(|i| write(i, ORDERS, &[&part(g), &format!("r{i}")], 5 + u64::from(g), i)).collect()
    };
    w.ts[0].client(LINK);
    w.ts[0].send(LINK, &rows(0, 2));
    w.ts[0].commit(ORDERS, 0);
    w.ts[1].send(9, &rows(1, 3));
    w.ts[1].commit(ORDERS, 1);
    let done = |said: Vec<(u32, u64, u8)>| said.iter().filter(|s| s.2 == DONE).count();
    assert_eq!((done(w.ts[0].said()), done(w.ts[1].said())), (2, 3), "every write done");
    w.ts[0].reopen(ORDERS_NO, 0, ORDERS);
    w.ts[1].reopen(ORDERS_NO, 1, ORDERS);
    w.ts[0].gain(ORDERS, 0);
    w.ts[1].gain(ORDERS, 1);
    w.carry();
    let (home, _) = w.ts[0].gather();
    assert!(!kinds(&home).contains(&OPENED), "group 1's rows wait for their gather");
    w.ts[1].gather();
    w.carry();
    let (home, _) = w.ts[0].gather();
    let opened: Vec<Vec<u8>> = items(&home).into_iter().filter(|i| i.0 == OPENED).map(|i| i.1).collect();
    assert_eq!(opened.len(), 1, "one kind 10 for the reopen");
    let mut r = wire::Reader::new(&opened[0]);
    assert_eq!(r.varint().unwrap(), ORDERS_NO + 10);
    assert_eq!(r.take16().unwrap(), id(ORDERS));
    for _ in 0..r.varint().unwrap() {
        r.u16().unwrap();
        r.varint().unwrap();
        r.u16().unwrap();
        r.take(4).unwrap();
    }
    assert_eq!(r.varint().unwrap(), 2 + 3, "kind 10's rows: group 0's two and group 1's three");
    assert!(r.is_done());
    w.done();
}

/// Founded here and lost before the store said its id is kept (spec/DISK.md
/// 2.6), its first entry applied or not yet, then held again with the id
/// another server start kept: the open waited for that word alone, so the
/// home thread's next gather gives kind 10, and the restore is asked.
#[test]
fn an_open_founded_here_and_kept_by_another_start_is_answered_once_held_again() {
    use kernel::opens::{KEEP, WRITE};
    let key = (id(ORDERS), 0);
    for applied in [true, false] {
        let (mut home, mut other) = (T::new(1), two().1);
        let open =
            Hand::Open { resource: ORDERS_NO, group: 0, id: id(ORDERS), founds: true, name: ORDERS, options: &[8, 0] };
        home.form(&open);
        let (p, term) = (home.peers.helper(), home.view(key).term);
        let (from, me) = (home.peers.id(p), home.peers.me_id());
        home.by_peer(p, &peers::timeout_now(key, from, me, term));
        home.durable();
        home.by_peer(p, &peers::voted(key, from, me, term + 1));
        home.durable();
        home.ack_to(ORDERS, 0, if applied { 2 } else { 1 });
        let kept: Vec<u8> = home.out.stores.iter().map(|a| a.form).collect();
        assert_eq!(kept, if applied { vec![KEEP] } else { vec![] }, "its first entry applied asks to keep");
        other.gain(ORDERS, 1);
        other.gather();
        for (_, body) in other.handed() {
            home.hand(&body);
        }
        home.form(&Hand::Holder { resource: ORDERS_NO, address: "10.0.0.2:4000" });
        home.form(&open);
        assert_eq!(home.out.stores[0].form, WRITE, "asked for again");
        assert!(!kinds(&home.gather().0).contains(&OPENED), "the open waits for the id kept");
        home.step(NodeIn::Store { resource: ORDERS_NO, form: KEEP, id: id(ORDERS) });
        assert_eq!(home.out.restores.len(), 1, "held again, its log is read");
        assert!(kinds(&home.gather().0).contains(&OPENED));
    }
}

// Form 1, and a form of an open not held.

/// Form 1: each group's thread hands its term and leader known to the
/// other group's thread at each change, and field 12 there names it; a
/// form 1 of a resource number the thread does not hold is dropped.
#[test]
fn form_1_field_12_names_the_other_group_s_leader() {
    let (a, b) = two();
    let mut w = World { ts: vec![a, b], shared: false };
    w.carry();
    for t in &mut w.ts {
        t.client(LINK);
    }
    assert_eq!(w.ts[1].hints(), [NONE, NONE]);
    w.ts[0].gain(ORDERS, 0);
    assert_eq!(w.ts[1].hints(), [NONE, NONE], "not before the hand-off");
    w.carry();
    assert_eq!(w.ts[1].hints(), [ME, NONE], "group 0's leader, by form 1");
    w.ts[1].follows(ORDERS, 1, 1);
    w.carry();
    assert_eq!(w.ts[0].hints(), [ME, 0], "group 1's leader, the peer first by id");
    // Group 0 loses with no leader known: group 1's thread hears it.
    w.ts[0].unseat(key_of(ORDERS, 0));
    w.carry();
    assert_eq!(w.ts[1].hints(), [NONE, 0]);
    // A form of another open: dropped.
    let g = tape::Group { resource: id(ORDERS), group: 0 };
    w.ts[1].form(&Hand::Leader { resource: 9, group: g, term: 7, leader: 1 });
    assert_eq!(w.ts[1].hints(), [NONE, 0], "resource 9 is no open here");
    w.done();
}

// Forms 6 and 11: a fresh point.

impl T {
    /// Read index `index` for point `point` of group `g` of `ORDERS`, as its
    /// leader, server 1, answers this follower.
    fn read_index(&mut self, g: u16, index: u64, point: u64) {
        let key = key_of(ORDERS, g);
        let v = self.view(key);
        let ctx = self.peers.context(point);
        let (from, me) = (self.peers.id(1), self.peers.me_id());
        let m = peers::appended(key, (from, me, v.term), index, Kind::ReadIndex, Some(&ctx));
        self.by_peer(1, &m);
    }

    /// The kind 12 items a gather gives: each point and whether it was
    /// reached.
    fn fresh_ended(&mut self) -> Vec<(u64, bool)> {
        items(&self.gather().0)
            .into_iter()
            .filter(|i| i.0 == FRESH)
            .map(|(_, b)| {
                let mut r = wire::Reader::new(&b);
                (r.varint().unwrap(), r.u8().unwrap() == 0)
            })
            .collect()
    }
}

/// Forms 11 and 6: each thread asks its own group's read index; group 1's
/// thread hands its half to the home thread, which gives the one kind 12,
/// reached only when both halves are.
#[test]
fn forms_6_and_11_a_fresh_point_s_halves_and_one_kind_12() {
    let (a, b) = two();
    let mut w = World { ts: vec![a, b], shared: false };
    w.ts[0].follows(ORDERS, 0, 1);
    w.ts[1].follows(ORDERS, 1, 1);
    w.carry();
    let fresh = Hand::Fresh { resource: ORDERS_NO, point: 1 };
    w.ts[0].form(&fresh);
    w.ts[1].form(&fresh);
    // Group 1 reaches first: its half goes home; nothing ends yet.
    w.ts[1].read_index(1, 0, 1);
    let half = w.ts[1].handed();
    assert_eq!(half.len(), 1);
    assert_eq!(half[0].0, HandTo::Group { resource: ORDERS_NO, group: 0 });
    assert_eq!(half[0].1[0], 6);
    w.ts[0].hand(&half[0].1);
    assert_eq!(w.ts[0].fresh_ended(), [], "group 0 has not reached");
    w.ts[0].read_index(0, 1, 1);
    w.ts[0].feed(key_of(ORDERS, 0), 1, &[&[]], true);
    assert_eq!(w.ts[0].fresh_ended(), [(1, true)], "both halves reached");
    assert_eq!(w.ts[1].fresh_ended(), [], "group 1's thread gives no kind 12");
    // Point 2: group 1 knows no leader, so its half ends at once.
    w.ts[1].vote_in(key_of(ORDERS, 1), 2);
    let fresh = Hand::Fresh { resource: ORDERS_NO, point: 2 };
    w.ts[0].form(&fresh);
    w.ts[1].form(&fresh);
    w.ts[0].read_index(0, 1, 2);
    assert_eq!(w.ts[0].fresh_ended(), [], "group 1's half has not come");
    w.carry();
    assert_eq!(w.ts[0].fresh_ended(), [(2, false)], "one half ended first: not reached");
    w.done();
}

/// The home thread keeps a fresh point's halves with its resource's
/// number, and a close drops them with its points.
#[test]
fn a_close_drops_a_fresh_point_s_halves() {
    let (mut a, _) = two();
    a.form(&Hand::Fresh { resource: ORDERS_NO, point: 1 });
    assert_eq!(a.node.halves(), 1, "group 0's half, ended at once with no leader known, waits for group 1's");
    a.form(&Hand::Close { resource: ORDERS_NO });
    assert_eq!(a.node.halves(), 0, "the close drops it");
    assert_eq!(a.fresh_ended(), []);
    a.done();
}

/// Forms 5 and 6 behind the rows they speak of (spec/SHELL.md 2.15): group
/// 1's thread applies a change and with it reaches a point, and is opened
/// again over its rows. Neither half goes home before the gather that takes
/// the change, since the main thread reads these rows as of it; with
/// nothing waiting to be gathered a half goes at once. Handed both at once,
/// a take that gathered the home thread alone would say "reached" or "open"
/// while a read of group 1's rows missed them.
#[test]
fn a_half_waits_for_the_gather_of_the_rows_it_speaks_of() {
    let (_, mut leads) = two();
    leads.gain(ORDERS, 1);
    leads.client(LINK);
    leads.send(LINK, &write(1, ORDERS, &[&part(1), "r"], 5, 1));
    let batch = leads.peers.pending.last().expect("the write's batch").2.clone();
    let (_, mut b) = two();
    b.follows(ORDERS, 1, 1);
    b.gather();
    b.handed();
    let of = |t: &mut T, form: u8| t.handed().iter().filter(|h| h.1[0] == form).count();
    b.form(&Hand::Fresh { resource: ORDERS_NO, point: 1 });
    b.read_index(1, 1, 1);
    b.feed(key_of(ORDERS, 1), 1, &[&batch], true);
    assert_eq!(b.view(key_of(ORDERS, 1)).applied, 1, "the point's index is applied");
    b.tick(2);
    assert_eq!(of(&mut b, 6), 0, "the change waits for a gather, and the half with it");
    b.ahead();
    assert_eq!(of(&mut b, 6), 0, "and for form 25, which says the main thread has it");
    b.form(&Hand::Taken);
    assert_eq!(of(&mut b, 6), 1, "the take of the change hands the half");
    b.form(&Hand::Fresh { resource: ORDERS_NO, point: 2 });
    b.read_index(1, 1, 2);
    assert_eq!(of(&mut b, 6), 1, "nothing waits: at once");

    b.reopen(ORDERS_NO, 1, ORDERS);
    assert_eq!(b.view(key_of(ORDERS, 1)).applied, 1, "opened again over its row");
    assert_eq!(of(&mut b, 5), 0, "the row restored waits for a gather");
    b.gather();
    assert_eq!(of(&mut b, 5), 1);
    b.done();
}

// Form 9: a sub dropped.

/// Form 9: `flow` drops the sub with no `END` and no later `DELTA`, and
/// `io` gets the form back as it came; the sub's number then starts a new
/// sub.
#[test]
fn form_9_a_sub_dropped_with_no_end() {
    let (mut a, _) = two();
    a.gain(ORDERS, 0);
    a.client(LINK);
    let mut sub = Vec::new();
    wire::flow::put_sub(&mut sub, 5, &id(ORDERS), wire::flow::WHOLE, wire::flow::STATE, 0, &[], None).unwrap();
    a.send(LINK, &sub);
    assert!(a.verbs(LINK).contains(&SNAP), "the sub's picture");
    let p = part(0);
    a.send(LINK, &write(1, ORDERS, &[&p, "r"], 5, 1));
    a.commit(ORDERS, 0);
    assert!(a.verbs(LINK).contains(&DELTA), "the sub's delta");
    a.handed();
    a.form(&Hand::Dropped { link: LINK, sub: 5 });
    assert!(!a.verbs(LINK).contains(&END), "no END for a sub dropped");
    let io = a.handed();
    let mut want = Vec::new();
    tape::put_hand(&mut want, &Hand::Dropped { link: LINK, sub: 5 });
    assert_eq!(io, [(HandTo::Io, want)], "form 9 back to io as it came");
    a.send(LINK, &write(2, ORDERS, &[&p, "r"], 5, 2));
    a.commit(ORDERS, 0);
    assert!(!a.verbs(LINK).contains(&DELTA), "no delta for a sub dropped");
    a.send(LINK, &sub);
    assert!(a.verbs(LINK).contains(&SNAP), "the number starts a new sub");
    a.done();
}

// Kind 24 and kind 25.

/// Kind 24: the front steps a line call's record and nothing more; any
/// other thread is the caller's fault, after its record.
#[test]
fn kind_24_the_front_records_a_line_call_and_nothing_more() {
    let mut f = T::new(0);
    let mut threads = Vec::new();
    tape::put_rising(&mut threads, &[1, 2]);
    let mut room = Vec::new();
    wire::num::put_varint(&mut room, 1 << 16);
    f.step(NodeIn::Called { call: 2, input: &room, threads: &threads });
    assert!(f.out.frames.is_empty() && f.out.hands.is_empty() && f.out.items.is_empty() && !f.out.wake);
    assert!(matches!(f.events().last(), Some(tape::Event::Called { call: 2, .. })));
    f.done();
    let (mut a, _) = two();
    let called = catch_unwind(AssertUnwindSafe(|| {
        a.node.step(NodeIn::Called { call: 2, input: &room, threads: &threads }, &mut a.tape, &mut a.out);
    }));
    assert!(called.is_err());
    assert!(matches!(a.events().last(), Some(tape::Event::Called { .. })));
}

/// RP4 at the front (`input-recorder.6`): off, the front's record of a line
/// call is on no tape, as a call's under one thread is.
#[cfg(feature = "switch")]
#[test]
fn input_recorder_6_off_at_kind_24_bites() {
    bites("input-recorder.6", "kind_24_the_front_records_a_line_call_and_nothing_more");
}

/// Kind 25: one client frame with a write for each group goes whole to
/// both threads, each with the list of its own message, and each judges
/// only its own; the tape keeps the list, the frame's header and that
/// message, and no byte of the other's (`input-recorder.2`).
#[test]
fn kind_25_each_thread_takes_only_its_listed_messages() {
    let (mut a, mut b) = two();
    a.gain(ORDERS, 0);
    b.gain(ORDERS, 1);
    a.client(LINK);
    b.client(LINK);
    let (p0, p1) = (part(0), part(1));
    let mut m = write(1, ORDERS, &[&p1, "r"], 6, 1);
    let first = m.len();
    m.extend_from_slice(&write(2, ORDERS, &[&p0, "r"], 5, 1));
    let f = framed(&m);
    for (t, place, g, mine, other) in
        [(&mut a, 1u64, 0u16, &m[first..], &m[..first]), (&mut b, 0, 1, &m[..first], &m[first..])]
    {
        let mut list = Vec::new();
        tape::put_rising(&mut list, &[place]);
        t.step(NodeIn::Part { link: LINK, list: &list, bytes: &f });
        assert_eq!(t.out.closed, []);
        assert_eq!(t.proposed(ORDERS, g), 1, "one batch, of its own group");
        t.commit(ORDERS, g);
        let ask = if g == 0 { 2 } else { 1 };
        assert_eq!(t.said(), [(LINK, ask, DONE)], "only its own ask answered");
        let parts: Vec<_> = t
            .events()
            .into_iter()
            .filter_map(|e| match e {
                tape::Event::Part { link, list, of, part } => {
                    Some((link, tape::rising(list).collect::<Vec<u64>>(), of, part.to_vec()))
                }
                _ => None,
            })
            .collect();
        let part = [&f[..12], mine].concat();
        assert_eq!(parts, [(LINK, vec![place], 2, part)], "kind 25: the list and its message under the frame's header");
        assert!(in_part::has(&t.tape.buf, mine) && !in_part::has(&t.tape.buf, other), "no byte of the other message");
        t.done();
    }
}

#[cfg(feature = "switch")]
#[test]
fn input_recorder_2_off_at_kind_25_bites() {
    bites("input-recorder.2", "kind_25_each_thread_takes_only_its_listed_messages");
}

// The forward's tag.

/// A forward under `Threads::Group` carries the ask number `tag(thread,
/// n)`, n its count on that member link from 1, and the leader's answer
/// under that number comes back to the client under its own.
#[test]
fn a_forward_s_ask_number_is_its_thread_s_tag() {
    let (_, mut b) = two();
    b.follows(ORDERS, 1, 1);
    b.client(LINK);
    let p = part(1);
    let mut asks = Vec::new();
    for (k, ask) in [(1u64, 40u64), (2, 41)] {
        b.send(LINK, &write(ask, ORDERS, &[&p, "r"], 5, k));
        let link = b.peers.links[&1].0;
        let mut keys = Keys::new();
        for (l, f) in &b.out.frames {
            for m in frame::read(f, frame::CAP).unwrap().messages().filter(|m| m.verb == ASK) {
                assert_eq!(*l, link, "forwarded on the leader's member link");
                asks.push(wire::ask::ask(m.flags, m.body, &mut keys).unwrap().ask);
            }
        }
    }
    assert_eq!(asks, [tag(2, 1), tag(2, 2)], "thread 2's tag of its count from 1");
    assert_eq!(hub::tagged(asks[0]), 2);
    // The leader's answer under the tagged number: the client's own back.
    let said = wire::answer::Answer {
        ask: asks[0],
        stage: 0,
        code: DONE,
        version: Some(wire::Version::new(0, 1).unwrap()),
        skipped: false,
        retry_after: None,
        moved_to: None,
        current: None,
        reason: None,
        result: None,
        methods: 0,
        check: None,
        home: None,
    };
    let mut m = Vec::new();
    wire::answer::put_answer(&mut m, &said).unwrap();
    b.by_peer(1, &m);
    assert_eq!(b.said(), [(LINK, 40, DONE)]);
    b.done();
}

// Who pings (`link-pings.1`).

/// Under `Threads::Group` the front alone pings a member link: at its up,
/// and after that every `ping_ms`, whatever else went on it; no other
/// thread does, its group held or not, so no `PING` says a level but the
/// front's (spec/HEAL.md 2.11). Red on a build where every thread pings at
/// a link's up, or as `Threads::One`'s Node does: its front, which holds no
/// group, never pings, and its group's thread does.
#[test]
fn the_front_alone_pings_a_member_link_at_its_up_and_every_ping_ms() {
    const PEER_LINK: u32 = 7;
    let dials = kernel::Dials { ping_ms: 100, ping_most_ms: 1_000, ..peers::DIALS };
    for idle in [false, true] {
        let dials = kernel::Dials { ping_idle: idle, ..dials };
        let (mut front, mut b) = (T::with(0, dials), T::with(2, dials));
        b.open(ORDERS_NO, 1, ORDERS);
        front.step(NodeIn::LinkUp { link: PEER_LINK, hello: &hello(Role::Member, PEER) });
        assert_eq!(front.verbs(PEER_LINK), [PING], "the front's first frame on the link");
        b.step(NodeIn::LinkUp { link: PEER_LINK, hello: &hello(Role::Member, PEER) });
        assert!(!b.verbs(PEER_LINK).contains(&PING), "group 1's thread at the link's up, ping_idle {idle}");
        for ms in 2..=301 {
            // The front answers an ask that names no open resource now and
            // then, so the link is never quiet for `ping_ms`.
            if ms % 50 == 0 {
                front.send(PEER_LINK, &write(ms, "nowhere", &["a", "r"], 5, ms));
                assert_eq!(front.verbs(PEER_LINK), [ANSWER]);
            }
            front.tick(ms);
            let want: &[u8] = if ms % 100 == 1 { &[PING] } else { &[] };
            assert_eq!(front.verbs(PEER_LINK), want, "the front at {ms} ms, ping_idle {idle}");
            b.tick(ms);
            assert!(!b.verbs(PEER_LINK).contains(&PING), "group 1's thread at {ms} ms, ping_idle {idle}");
        }
    }
}

// Forms 2, 3, 4 and 7: a session's lapse in two phases.

/// `#sessions` on threads 1 and 2, `ORDERS`' group 0 on thread 3, and the
/// front, thread 0: each leading its group, a client on `LINK` of each.
fn lapse_world() -> World {
    lapse_world_with(peers::DIALS)
}

/// The same, `#sessions`' group 0 thread's Raft on `dials`.
fn lapse_world_with(dials: kernel::Dials) -> World {
    let mut s0 = T::with(1, dials);
    s0.open(SESSIONS_NO, 0, SESSIONS);
    let mut s1 = T::new(2);
    s1.open(SESSIONS_NO, 1, SESSIONS);
    let mut o = T::new(3);
    o.open(ORDERS_NO, 0, ORDERS);
    let f = T::new(0);
    let mut w = World { ts: vec![f, s0, s1, o], shared: false };
    w.ts[1].gain(SESSIONS, 0);
    w.ts[2].gain(SESSIONS, 1);
    w.ts[3].gain(ORDERS, 0);
    for t in &mut w.ts {
        t.client(LINK);
    }
    w.carry();
    w
}

/// Session `s`'s lease row written on `#sessions`' group 0 thread, at its
/// tick, then its lapse proposed there once past its end: its remove
/// waits for its commit.
fn lapse_proposed(w: &mut World, s: u64) {
    let k = lease(s);
    w.ts[1].send(LINK, &write(0, SESSIONS, &[&k], s, 1));
    w.ts[1].commit(SESSIONS, 0);
    assert_eq!(w.ts[1].said(), [(LINK, 0, DONE)]);
    w.ts[1].tick(2 + SESSION_MS);
    assert_eq!(w.ts[1].proposed(SESSIONS, 0), 1, "the lapse's remove");
}

/// Hand-off `h`'s kind 23 body.
fn bytes(h: &Hand<'_>) -> Vec<u8> {
    let mut b = Vec::new();
    tape::put_hand(&mut b, h);
    b
}

/// The lapse's two phases: the `#sessions` thread keeps the entry that
/// lapses a session unapplied and hands form 2 to every other thread but
/// its resource's other group's; each holds that session's attempts,
/// unjudged, and acknowledges; at form 3 the entry applies and form 7
/// goes out in that step, and each thread then judges its held attempts:
/// the session's end at the first, `lapsed` once it commits. No end comes
/// before the apply. A thread opened while the lapse waits holds it from
/// form 4.
#[test]
fn forms_2_3_4_and_7_a_lapse_in_two_phases() {
    let mut w = lapse_world();
    let s = session(0, 1);
    lapse_proposed(&mut w, s);
    let p = part(0);
    // Before the commit: the session's attempt is taken.
    w.ts[3].send(LINK, &write(1, ORDERS, &[&p, "r"], s, 1));
    w.ts[3].commit(ORDERS, 0);
    assert_eq!(w.ts[3].said(), [(LINK, 1, DONE)]);
    // The commit: the entry is kept unapplied, form 2 goes out.
    w.ts[1].commit(SESSIONS, 0);
    let coming = w.ts[1].hands.clone();
    assert_eq!(coming.len(), 1, "{coming:?}");
    assert_eq!(coming[0].0, HandTo::Others { resource: SESSIONS_NO, group: 0 });
    let mut want = Vec::new();
    put_sessions(&mut want, &[s]);
    let form_2 = bytes(&Hand::Coming { resource: SESSIONS_NO, sessions: &want });
    assert_eq!(coming[0].1, form_2, "form 2: the `#sessions` open's number and the sessions it lapses");
    let held = w.carry();
    assert_eq!(held.len(), 2, "each thread form 2 reached acknowledges: the front and `ORDERS`'");
    let form_3 = bytes(&Hand::Held { resource: SESSIONS_NO, sessions: &want });
    assert!(held.iter().all(|h| *h == form_3), "form 3: the number and the sessions");
    assert!(w.ts[2].tape.buf.len() < w.ts[3].tape.buf.len(), "`#sessions`' other group got no form 2");
    // A thread opened while the lapse waits: form 4 after its open.
    let mut late = T::new(4);
    late.open(ITEMS_NO, 0, ITEMS);
    late.form(&Hand::Lapses { lapsed: &[0], waiting: &want });
    late.gain(ITEMS, 0);
    late.client(LINK);
    assert!(late.handed().iter().all(|h| h.1[0] == 1), "form 4 owes no acknowledgement");
    w.ts.push(late);
    // Each thread holds the session's next attempt, unjudged.
    w.ts[3].send(LINK, &write(2, ORDERS, &[&p, "r"], s, 2));
    w.ts[4].send(LINK, &write(3, ITEMS, &[&p, "r"], s, 1));
    for i in [3, 4] {
        assert_eq!(w.ts[i].said(), [], "held: no answer");
        assert_eq!(w.ts[i].peers.pending.len(), 0, "held: no end before the apply");
    }
    // Another session goes by.
    let other = session(0, s + 1);
    w.ts[3].send(LINK, &write(4, ORDERS, &[&p, "r"], other, 1));
    w.ts[3].commit(ORDERS, 0);
    assert_eq!(w.ts[3].said(), [(LINK, 4, DONE)]);
    // Form 3: the entry applies, form 7 (1) goes out in that step.
    w.ts[1].hand(&held[0]);
    let applied = w.ts[1].hands.clone();
    assert_eq!(applied.len(), 1, "{applied:?}");
    assert_eq!(applied[0].0, HandTo::Others { resource: SESSIONS_NO, group: 0 });
    assert_eq!(applied[0].1[0], 7);
    assert_eq!(*applied[0].1.last().unwrap(), 1, "applied");
    w.carry();
    // Each held attempt is judged: the session's end, then `lapsed`.
    w.ts[3].commit(ORDERS, 0);
    assert_eq!(w.ts[3].said(), [(LINK, 2, LAPSED)]);
    w.ts[4].commit(ITEMS, 0);
    assert_eq!(w.ts[4].said(), [(LINK, 3, LAPSED)]);
    // Later attempts are `lapsed` at once, fed by form 7.
    w.ts[3].send(LINK, &write(5, ORDERS, &[&p, "r"], s, 3));
    w.ts[3].commit(ORDERS, 0);
    assert_eq!(w.ts[3].said(), [(LINK, 5, LAPSED)]);
    w.done();
}

/// A call is an attempt too (`client-sessions.5`): one of a session whose
/// lapse is coming is held as a write is, not taken, so it runs no handler
/// after the lapse applied, and it is told `lapsed` after form 7.
#[test]
fn a_call_of_a_session_whose_lapse_is_coming_is_held() {
    let mut w = lapse_world();
    let s = session(0, 1);
    lapse_proposed(&mut w, s);
    w.ts[1].commit(SESSIONS, 0);
    let held = w.carry();
    // Form 3: the lapse applies on its thread, and form 7 is on its way to
    // `ORDERS`' thread when the call comes there.
    w.ts[1].hand(&held[0]);
    w.ts[3].send(LINK, &call_of(1, 0, s));
    assert_eq!(w.ts[3].proposed(ORDERS, 0), 0, "held: no take after the lapse applied");
    w.carry();
    w.ts[3].commit(ORDERS, 0);
    assert_eq!(w.ts[3].said(), [(LINK, 1, LAPSED)]);
    let (up, _) = w.ts[3].gather();
    assert!(!kinds(&up).contains(&CALL), "the call goes up to no handler");
    w.done();
}

/// Form 7 with 0: a lapse never applied in this life lets each held
/// attempt go as if form 2 had not come; and form 4's lapsed sessions are
/// fed at once.
#[test]
fn form_7_never_applied_releases_the_holds_and_form_4_feeds() {
    let mut w = lapse_world();
    let s = session(0, 1);
    let mut list = Vec::new();
    put_sessions(&mut list, &[s]);
    let p = part(0);
    w.ts[3].form(&Hand::Coming { resource: SESSIONS_NO, sessions: &list });
    w.ts[3].send(LINK, &write(1, ORDERS, &[&p, "r"], s, 1));
    assert_eq!(w.ts[3].said(), [], "held");
    w.ts[3].form(&Hand::Applied { resource: SESSIONS_NO, sessions: &list, applied: false });
    w.ts[3].commit(ORDERS, 0);
    assert_eq!(w.ts[3].said(), [(LINK, 1, DONE)], "judged as if no lapse came");
    // Form 4's lapsed sessions: fed at the open.
    let mut late = T::new(4);
    late.open(ITEMS_NO, 0, ITEMS);
    late.form(&Hand::Lapses { lapsed: &list, waiting: &[0] });
    late.gain(ITEMS, 0);
    late.client(LINK);
    late.send(LINK, &write(2, ITEMS, &[&p, "r"], s, 1));
    late.commit(ITEMS, 0);
    assert_eq!(late.said(), [(LINK, 2, LAPSED)]);
    late.done();
    w.done();
}

/// A lost lead: a thread whose copy stops leading lets that resource's
/// held attempts go in the same step, as any ask of a copy that does not
/// lead, forwarded on the new leader's member link or answered
/// `no-leader`; the attempts held of a resource it still leads stay held
/// until form 7.
#[test]
fn a_lost_lead_lets_its_held_attempts_go_as_now() {
    let mut w = lapse_world();
    let s = session(0, 1);
    let mut list = Vec::new();
    put_sessions(&mut list, &[s]);
    let p = part(0);
    let t = &mut w.ts[3];
    t.open(ITEMS_NO, 0, ITEMS);
    t.gain(ITEMS, 0);
    t.form(&Hand::Coming { resource: SESSIONS_NO, sessions: &list });
    t.send(LINK, &write(1, ORDERS, &[&p, "r"], s, 1));
    t.send(LINK, &write(2, ITEMS, &[&p, "r"], s, 1));
    assert_eq!(t.said(), [], "both held");
    // `ORDERS`' copy follows server 1 in a later term: its attempt is
    // forwarded on server 1's link, in that step.
    let key = key_of(ORDERS, 0);
    let term = t.view(key).term + 1;
    t.heartbeat(key, term, 1);
    let link = t.peers.links[&1].0;
    let mut keys = Keys::new();
    let mut forwarded = Vec::new();
    for (l, f) in &t.out.frames {
        for m in frame::read(f, frame::CAP).unwrap().messages().filter(|m| m.verb == ASK) {
            assert_eq!(*l, link, "forwarded on the leader's member link");
            let a = wire::ask::ask(m.flags, m.body, &mut keys).unwrap();
            forwarded.push((a.ask, a.resource));
        }
    }
    assert_eq!(forwarded, [(tag(3, 1), id(ORDERS))], "`ORDERS`' attempt went, `ITEMS`' stayed");
    assert_eq!(t.said(), []);
    // `ITEMS`' copy steps down with no leader known: its attempt is
    // answered `no-leader` at once, with no form 7.
    t.unseat(key_of(ITEMS, 0));
    assert_eq!(t.said(), [(LINK, 2, NO_LEADER)]);
    // Form 7 finds nothing held.
    t.form(&Hand::Applied { resource: SESSIONS_NO, sessions: &list, applied: false });
    assert_eq!(t.said(), []);
    assert_eq!(t.peers.pending.len(), 0);
    t.done();
}

/// A close: the attempts held of a resource closed go with no answer, as
/// its close drops its asks, and none reaches its reopen; on `#sessions`'
/// thread the entries kept for a lapse go too, never applied in this life,
/// so its reopen's restored lapse waits behind a form 2 of its own.
#[test]
fn a_close_drops_its_held_attempts_and_its_kept_entries() {
    let mut w = lapse_world();
    let s = session(0, 1);
    let mut list = Vec::new();
    put_sessions(&mut list, &[s]);
    let p = part(0);
    let t = &mut w.ts[3];
    t.form(&Hand::Coming { resource: SESSIONS_NO, sessions: &list });
    t.send(LINK, &write(1, ORDERS, &[&p, "r"], s, 1));
    assert_eq!(t.said(), [], "held");
    t.reopen(ORDERS_NO, 0, ORDERS);
    t.form(&Hand::Lapses { lapsed: &[0], waiting: &list });
    t.gain(ORDERS, 0);
    t.form(&Hand::Applied { resource: SESSIONS_NO, sessions: &list, applied: false });
    assert_eq!(t.proposed(ORDERS, 0), 0, "nothing of the first open reaches the reopen");
    assert_eq!(t.said(), []);
    t.done();
    // `#sessions`' thread closes with the lapse's entry kept, and opens
    // again: its restored entries hand form 2 again.
    lapse_proposed(&mut w, s);
    w.ts[1].commit(SESSIONS, 0);
    assert!(w.ts[1].handed().iter().any(|h| h.1[0] == 2), "form 2: the entry kept");
    w.ts[1].reopen(SESSIONS_NO, 0, SESSIONS);
    w.ts[1].gain(SESSIONS, 0);
    let coming: Vec<_> = w.ts[1].handed().into_iter().filter(|h| h.1[0] == 2).collect();
    assert_eq!(coming.len(), 1, "a form 2 of its own: {coming:?}");
    let form_2 = bytes(&Hand::Coming { resource: SESSIONS_NO + 10, sessions: &list });
    assert_eq!(coming[0].1, form_2, "the reopen's number and the restored lapse's session");
    w.ts[1].done();
}

/// Forms 2, 3 and 7 carry the `#sessions`
/// open's number. `#sessions` closes with its lapse's entry kept, its
/// form 3 and form 7 (0) still on their way, and opens again: its restored
/// entry is kept behind a form 2 of the reopen's number, which `ORDERS`'
/// thread keeps with the session it holds. The old open's form 3 applies
/// nothing on the reopen, a form 3 of the reopen naming other sessions
/// applies nothing, and the old open's form 7 lets no hold of the reopen
/// go; the reopen's own form 3 applies, and its form 7 releases.
#[test]
fn a_stale_form_3_or_7_of_a_closed_sessions_open_does_nothing_on_its_reopen() {
    let mut w = lapse_world();
    let s = session(0, 1);
    let mut list = Vec::new();
    put_sessions(&mut list, &[s]);
    lapse_proposed(&mut w, s);
    w.ts[1].commit(SESSIONS, 0);
    let old = w.carry();
    assert_eq!(old[0], bytes(&Hand::Held { resource: SESSIONS_NO, sessions: &list }));
    // The reopen, numbered `SESSIONS_NO` + 10: form 2 again, carried.
    w.ts[1].reopen(SESSIONS_NO, 0, SESSIONS);
    w.ts[1].gain(SESSIONS, 0);
    let now = w.carry();
    let reopen = SESSIONS_NO + 10;
    assert!(now.contains(&bytes(&Hand::Held { resource: reopen, sessions: &list })), "{now:?}");
    let p = part(0);
    w.ts[3].send(LINK, &write(1, ORDERS, &[&p, "r"], s, 1));
    assert_eq!(w.ts[3].said(), [], "held");
    // The old open's form 3, and the reopen's naming other sessions.
    w.ts[1].hand(&old[0]);
    let mut others = Vec::new();
    put_sessions(&mut others, &[s + 1]);
    w.ts[1].form(&Hand::Held { resource: reopen, sessions: &others });
    let applied = w.ts[1].handed().into_iter().filter(|h| h.1[0] == 7).count();
    // The old open's form 7 (0), late.
    w.ts[3].form(&Hand::Applied { resource: SESSIONS_NO, sessions: &list, applied: false });
    w.ts[3].commit(ORDERS, 0);
    assert_eq!(
        (applied, w.ts[3].said()),
        (0, vec![]),
        "a stale form 3 applied nothing and a stale form 7 let no hold go"
    );
    // The reopen's form 3: its form 7 (1) releases the hold.
    w.ts[1].form(&Hand::Held { resource: reopen, sessions: &list });
    let form_7 = bytes(&Hand::Applied { resource: reopen, sessions: &list, applied: true });
    assert_eq!(w.ts[1].hands.iter().filter(|h| h.1 == form_7).count(), 1, "{:?}", w.ts[1].hands);
    w.carry();
    w.ts[3].commit(ORDERS, 0);
    assert_eq!(w.ts[3].said(), [(LINK, 1, LAPSED)]);
    w.done();
}

/// A root call of `ORDERS`, ask `ask`, with a check that passes: a call
/// with no row key.
fn root_call(ask: u64) -> Vec<u8> {
    call_at(ask, 5, 0, NO_PATH)
}

/// Call 1's buffer: one hand-in of group "none", the end of root call
/// `ask` on `link`, its value 8.
fn root_end(link: u32, ask: u64) -> Vec<u8> {
    let mut v = Vec::new();
    put_value(&mut v, &Value::Int(8));
    let mut b = Vec::new();
    wire::hand::put_hand_in(&mut b, &wire::hand::Head::of_no_group(link, ask), wire::hand::Outcome::Ended(&v), 0);
    let len = u32::try_from(b.len()).unwrap().to_le_bytes();
    [&0u32.to_le_bytes()[..], &[0, 0], &len, &b].concat()
}

/// Under `group` a root call of a
/// link that went down goes at the down, and its end, which the hub sends
/// to the front once it has let the link's calls go, is dropped with
/// nothing done, on the front and on the home thread alike. An end on a
/// link still up is answered as before.
#[test]
fn a_root_call_s_end_after_its_link_went_down_is_dropped() {
    let (mut a, _) = two();
    a.gain(ORDERS, 0);
    a.client(LINK);
    a.send(LINK, &root_call(1));
    assert_eq!(a.said(), [], "taken: no answer until its end");
    a.step(NodeIn::LinkDown { link: LINK });
    a.step(NodeIn::Line(LineCall::HandIn(&root_end(LINK, 1))));
    assert_eq!(a.out.line, 1, "the entry is taken");
    assert!(a.out.frames.is_empty(), "and dropped: no answer, no fault");
    let mut f = T::new(0);
    f.step(NodeIn::Line(LineCall::HandIn(&root_end(LINK, 1))));
    assert!(f.out.frames.is_empty(), "the front drops it too");
    // A link up: the end is answered at once.
    a.client(LINK + 1);
    a.send(LINK + 1, &root_call(1));
    a.step(NodeIn::Line(LineCall::HandIn(&root_end(LINK + 1, 1))));
    assert_eq!(a.said(), [(LINK + 1, 1, DONE)]);
    a.done();
    f.done();
}

/// A `#sessions` copy that keeps its lapse's
/// entry K, with K + 1 appended after it, then loses its lead and gains
/// it again before form 3, folds the kept entry ahead of Raft's tail,
/// whose applied index counts K as given: its log end is built through
/// every entry its log holds. At form 3 the kept entries apply in order,
/// form 7 goes out, and the copy goes on leading.
#[test]
fn a_lead_lost_and_gained_while_a_lapse_entry_is_kept_folds_it_ahead() {
    let mut w = lapse_world();
    let s = session(0, 1);
    lapse_proposed(&mut w, s);
    let k = w.ts[1].first_pending(SESSIONS, 0);
    // A second write, K + 1, appended behind the lapse's remove.
    let other = session(0, s + 1);
    w.ts[1].send(LINK, &write(1, SESSIONS, &[&lease(other)], other, 1));
    assert_eq!(w.ts[1].proposed(SESSIONS, 0), 2);
    // K commits alone: kept unapplied, form 2 out.
    w.ts[1].ack_to(SESSIONS, 0, k);
    assert!(w.ts[1].hands.iter().any(|h| h.1[0] == 2), "form 2: entry {k} kept");
    let held = w.carry();
    assert_eq!(held.len(), 2, "the front's and `ORDERS`' acknowledgements");
    // Unseated, then the lead again, before form 3.
    let key = key_of(SESSIONS, 0);
    w.ts[1].unseat(key);
    assert_eq!(w.ts[1].said(), [(LINK, 1, 91)], "the second write's answer goes `unknown` at the loss");
    w.ts[1].gain(SESSIONS, 0);
    assert!(w.ts[1].view(key).leads);
    // Form 3: K and every entry after it apply, form 7 goes out.
    w.ts[1].hand(&held[0]);
    let applied: Vec<_> = w.ts[1].handed().into_iter().filter(|h| h.1[0] == 7).collect();
    assert_eq!(applied.len(), 1, "form 7, once");
    // The copy goes on leading: a write is taken and committed.
    let third = session(0, other + 1);
    w.ts[1].send(LINK, &write(2, SESSIONS, &[&lease(third)], third, 1));
    w.ts[1].commit(SESSIONS, 0);
    assert_eq!(w.ts[1].said(), [(LINK, 2, DONE)]);
    w.done();
}

/// Its twin at a drop: the copy keeps K, appends K + 1, and Raft drops
/// the next batch (its bytes past the dial's uncommitted cap). The drop's
/// tail starts past K, as the gain's does; the kept entry is folded ahead
/// of it, the batch dropped is answered `no-leader`, and at form 3 K
/// applies, then K + 1 commits and applies.
#[test]
fn a_batch_dropped_while_a_lapse_entry_is_kept_folds_it_ahead() {
    let mut w = lapse_world_with(kernel::Dials { uncommitted: 1, ..peers::DIALS });
    let s = session(0, 1);
    lapse_proposed(&mut w, s);
    let k = w.ts[1].first_pending(SESSIONS, 0);
    w.ts[1].ack_to(SESSIONS, 0, k);
    assert!(w.ts[1].hands.iter().any(|h| h.1[0] == 2), "form 2: entry {k} kept");
    let held = w.carry();
    // K + 1 appended; the next batch dropped while it waits.
    let other = session(0, s + 1);
    w.ts[1].send(LINK, &write(1, SESSIONS, &[&lease(other)], other, 1));
    assert_eq!(w.ts[1].proposed(SESSIONS, 0), 1, "K + 1");
    let third = session(0, other + 1);
    w.ts[1].send(LINK, &write(2, SESSIONS, &[&lease(third)], third, 1));
    assert_eq!(w.ts[1].said(), [(LINK, 2, NO_LEADER)], "the batch dropped");
    // Form 3: K applies and form 7 goes out; then K + 1 commits.
    w.ts[1].hand(&held[0]);
    assert_eq!(w.ts[1].handed().iter().filter(|h| h.1[0] == 7).count(), 1, "form 7, once");
    w.ts[1].commit(SESSIONS, 0);
    assert_eq!(w.ts[1].said(), [(LINK, 1, DONE)]);
    w.done();
}

#[cfg(feature = "switch")]
#[test]
fn client_sessions_5_off_at_the_two_phases_bites() {
    bites("client-sessions.5", "forms_2_3_4_and_7_a_lapse_in_two_phases");
}

// Shared threads (spec/SHELL.md 2.15): a thread holds groups of several
// resources.

/// `ORDERS` and `ITEMS` crossed on two threads: thread 1 holds group 0 of
/// `ORDERS` and group 1 of `ITEMS`, thread 2 the other two, each leading.
fn crossed() -> World {
    let mut a = T::new(1);
    a.open(ORDERS_NO, 0, ORDERS);
    a.open(ITEMS_NO, 1, ITEMS);
    let mut b = T::new(2);
    b.open(ORDERS_NO, 1, ORDERS);
    b.open(ITEMS_NO, 0, ITEMS);
    a.gain(ORDERS, 0);
    a.gain(ITEMS, 1);
    b.gain(ORDERS, 1);
    b.gain(ITEMS, 0);
    World { ts: vec![a, b], shared: true }
}

/// The numbers of the resources a gather's kinds 10 name, each with its
/// row count.
fn opens(bytes: &[u8]) -> Vec<(u64, u64)> {
    let mut out = Vec::new();
    for (_, body) in items(bytes).into_iter().filter(|i| i.0 == OPENED) {
        let mut r = wire::Reader::new(&body);
        let number = r.varint().unwrap();
        r.take16().unwrap();
        for _ in 0..r.varint().unwrap() {
            r.u16().unwrap();
            r.varint().unwrap();
            r.u16().unwrap();
            r.take(4).unwrap();
        }
        out.push((number, r.varint().unwrap()));
    }
    out
}

/// S2 and S3: two resources crossed on two threads. Each opens once, from
/// its own home thread, with both halves; and a take over both threads
/// has each resource's notices side by side, though each thread gave
/// notices of both. A group's row numbers are its own, 2p + g, whatever
/// else its thread holds.
#[test]
fn s2_two_resources_crossed_on_two_threads_each_open_once_and_take_side_by_side() {
    let mut w = crossed();
    w.carry();
    for t in &mut w.ts {
        t.client(LINK);
    }
    for (i, name, g) in [(0usize, ORDERS, 0u16), (0, ITEMS, 1), (1, ORDERS, 1), (1, ITEMS, 0)] {
        let t = &mut w.ts[i];
        let rows: Vec<u8> = (1..=2u64).flat_map(|k| write(k, name, &[&part(g), &format!("r{k}")], 5, k)).collect();
        t.send(LINK, &rows);
        t.commit(name, g);
        assert_eq!(t.said(), [(LINK, 1, DONE), (LINK, 2, DONE)]);
    }
    let (ia, ca) = w.ts[0].gather();
    let (ib, cb) = w.ts[1].gather();
    assert_eq!(opens(&ia), [(ORDERS_NO, 2)], "`ORDERS` from thread 1, its home, group 1's half held no row yet");
    assert_eq!(opens(&ib), [(ITEMS_NO, 2)], "`ITEMS` from thread 2");
    let mut parts = [
        Gathered { thread: 2, from: Some((ORDERS_NO, 1)), items: &ib, cuts: &cb },
        Gathered { thread: 1, from: Some((ORDERS_NO, 0)), items: &ia, cuts: &ca },
    ];
    let mut list = List::default();
    merge(&mut parts, &mut list, &mut Calls::new());
    let told: Vec<([u8; 16], u16)> = items(&list.items)
        .iter()
        .filter(|i| i.0 == NOTICES)
        .map(|i| (i.1[..16].try_into().unwrap(), u16::from_le_bytes([i.1[16], i.1[17]])))
        .collect();
    assert_eq!(told, [key_of(ORDERS, 0), key_of(ORDERS, 1), key_of(ITEMS, 0), key_of(ITEMS, 1)]);
    assert_eq!(numbers(&ia, &ca), [(0, 0), (0, 2), (1, 1), (1, 3)], "each group from its own place 0");
    assert_eq!(numbers(&ib, &cb), [(1, 1), (1, 3), (0, 0), (0, 2)]);
    // Later gathers open nothing again.
    w.carry();
    for t in &mut w.ts {
        assert_eq!(opens(&t.gather().0), []);
        t.done();
    }
}

/// S5: `#sessions`' group 0 shares thread 1 with `ORDERS`' group 0, and
/// its group 1 shares thread 2 with `ITEMS`' group 0. A lapse in group 0:
/// - goes, coming, to every other thread, `#sessions`' other thread too,
///   whose `ITEMS` holds the session's attempt with no end before the
///   apply;
/// - holds no attempt on `#sessions` itself;
/// - is fed, in the step that applies it, to `ORDERS` on its own thread;
/// - is known to a resource opened later on a thread already running, with
///   no form 4: held while it waits, `lapsed` once applied.
#[test]
fn s5_a_lapse_reaches_every_resource_a_shared_thread_holds() {
    const CARTS_NO: u64 = 4;
    const LATE_NO: u64 = 5;
    let mut s0 = T::new(1);
    s0.open(SESSIONS_NO, 0, SESSIONS);
    s0.open(ORDERS_NO, 0, ORDERS);
    let mut s1 = T::new(2);
    s1.open(SESSIONS_NO, 1, SESSIONS);
    s1.open(ITEMS_NO, 0, ITEMS);
    let mut w = World { ts: vec![T::new(0), s0, s1], shared: true };
    w.ts[1].gain(SESSIONS, 0);
    w.ts[1].gain(ORDERS, 0);
    w.ts[2].gain(SESSIONS, 1);
    w.ts[2].gain(ITEMS, 0);
    for t in &mut w.ts {
        t.client(LINK);
    }
    w.carry();
    let s = session(0, 1);
    let mut list = Vec::new();
    put_sessions(&mut list, &[s]);
    lapse_proposed(&mut w, s);
    let p = part(0);
    w.ts[1].commit(SESSIONS, 0);
    let held = w.carry();
    let form_3 = bytes(&Hand::Held { resource: SESSIONS_NO, sessions: &list });
    assert_eq!(held, [form_3.clone(), form_3], "the front and `#sessions`' other thread acknowledge");
    // Its thread holds the session's attempt on `ITEMS`, unjudged, and on
    // a resource opened on it now, but not one on `#sessions` itself.
    w.ts[2].open(CARTS_NO, 0, "carts");
    w.ts[2].gain("carts", 0);
    w.ts[2].send(LINK, &write(1, ITEMS, &[&p, "r"], s, 1));
    w.ts[2].send(LINK, &write(2, "carts", &[&p, "r"], s, 1));
    assert_eq!((w.ts[2].proposed(ITEMS, 0), w.ts[2].proposed("carts", 0)), (0, 0), "held: no end before the apply");
    let row = lease(session(1, 1));
    w.ts[2].send(LINK, &write(3, SESSIONS, &[&row], s, 1));
    w.ts[2].commit(SESSIONS, 1);
    assert_eq!(w.ts[2].said(), [(LINK, 3, DONE)], "an attempt on `#sessions` is judged as it comes");
    // Until the apply the lapse's own thread takes the session's attempts.
    w.ts[1].send(LINK, &write(4, ORDERS, &[&p, "r"], s, 1));
    w.ts[1].commit(ORDERS, 0);
    assert_eq!(w.ts[1].said(), [(LINK, 4, DONE)]);
    // The apply: `ORDERS` is fed in that step, `ITEMS` and `carts` by form 7.
    w.ts[1].hand(&held[0]);
    w.ts[1].send(LINK, &write(5, ORDERS, &[&p, "r"], s, 2));
    w.ts[1].commit(ORDERS, 0);
    assert_eq!(w.ts[1].said(), [(LINK, 5, LAPSED)]);
    w.carry();
    w.ts[2].commit(ITEMS, 0);
    w.ts[2].commit("carts", 0);
    assert_eq!(w.ts[2].said(), [(LINK, 1, LAPSED), (LINK, 2, LAPSED)]);
    // A resource opened after it, on either thread, with no form 4.
    for i in [1usize, 2] {
        let t = &mut w.ts[i];
        let name = if i == 1 { "late" } else { "later" };
        t.open(LATE_NO, 0, name);
        t.gain(name, 0);
        t.send(LINK, &write(6, name, &[&p, "r"], s, 1));
        t.commit(name, 0);
        assert_eq!(t.said(), [(LINK, 6, LAPSED)]);
    }
    w.done();
}

/// S6, the kernel's half: a thread that holds two groups numbers both
/// groups' rows in one run, and a reopen of one asks its restore by how
/// many rows that group handed out, not by the thread's last: the reader
/// counts the group's rows. The copy comes back as it was, with the other
/// group untouched. Red with the restore's last the thread's own number.
#[test]
fn s6_a_restore_counts_its_own_group_s_rows() {
    let mut w = crossed();
    let t = &mut w.ts[0];
    let mut s = Stream::default();
    t.client(LINK);
    s.take(1, t);
    for n in 1..=3u64 {
        for (name, g) in [(ORDERS, 0u16), (ITEMS, 1)] {
            t.send(LINK, &write(n, name, &[&part(g), &format!("r{n}")], 5, n));
            t.commit(name, g);
        }
        s.take(1, t);
    }
    t.durable();
    let of = |s: &Stream, name: &str, g: u16| -> Vec<u64> {
        let key = key_of(name, g);
        s.rows.iter().filter(|r| (r.group.resource, r.group.group) == key).map(|r| r.chain).collect()
    };
    let mine = of(&s, ORDERS, 0);
    let count = wire::num::len64(&mine);
    assert!(count > 3 && count < t.peers.last_chain(), "the thread's rows are of two groups");
    let (before, beside) = (t.view(key_of(ORDERS, 0)), t.view(key_of(ITEMS, 1)));
    t.form(&Hand::Close { resource: ORDERS_NO });
    t.open(ORDERS_NO + 10, 0, ORDERS);
    assert_eq!(t.out.restores, [kernel::Restore { resource: id(ORDERS), last: count, group: Some(0) }]);
    for (first, last, end, rows) in &s.pieces(ORDERS, 0, *mine.last().unwrap(), 3) {
        t.step(NodeIn::Boot { first: *first, last: *last, end: *end, rows });
    }
    let after = t.view(key_of(ORDERS, 0));
    assert_eq!((after.term, after.commit, after.applied), (before.term, before.commit, before.applied));
    // The other group, untouched: its next write follows on.
    let now = t.view(key_of(ITEMS, 1));
    assert_eq!((now.term, now.commit), (beside.term, beside.commit));
    t.said();
    t.send(LINK, &write(9, ITEMS, &[&part(1), "r9"], 5, 4));
    t.commit(ITEMS, 1);
    assert_eq!(t.said(), [(LINK, 9, DONE)]);
    t.done();
}

// Row 13 (spec/SHELL.md 2.15).

/// The journal thread's numbering as `io` gives it: each thread's rows,
/// numbered by the thread from 1, given chain numbers in the order their
/// buffers come, in one stream.
#[derive(Default)]
struct Stream {
    /// Every row, its chain number given, as the journal writes it.
    rows: Vec<kernel::Row>,
    /// For each thread, the chain number given each own number, from 1.
    given: alloc::collections::BTreeMap<u64, Vec<u64>>,
}

impl Stream {
    /// Takes the rows thread `thread` (Node `t`) handed out since the
    /// last take, in its own order, each own number one past the last.
    fn take(&mut self, thread: u64, t: &T) {
        let given = self.given.entry(thread).or_default();
        let from = wire::num::len64(given) + 1;
        for (own, row) in t.peers.journal.range(from..) {
            assert_eq!(*own, wire::num::len64(given) + 1, "a thread's own numbers run on one by one from 1");
            let chain = wire::num::len64(&self.rows) + 1;
            given.push(chain);
            self.rows.push(kernel::Row { chain, ..row.clone() });
        }
    }

    /// The chain number given thread `thread`'s own row `own`.
    fn chain(&self, thread: u64, own: u64) -> u64 {
        self.given[&thread][usize::try_from(own - 1).unwrap()]
    }

    /// A restore's pieces as the reader makes them: the rows of `g` of
    /// `name` up to chain number `to`, in pieces of `rows` rows that tile
    /// the chain numbers from 1 to `to`, the last one the end.
    fn pieces(&self, name: &str, g: u16, to: u64, rows: usize) -> Vec<(u64, u64, bool, Vec<kernel::Row>)> {
        let mine: Vec<kernel::Row> = self
            .rows
            .iter()
            .filter(|r| r.chain <= to && (r.group.resource, r.group.group) == key_of(name, g))
            .cloned()
            .collect();
        let mut out = Vec::new();
        let mut first = 1;
        for (k, part) in mine.chunks(rows).enumerate() {
            let end = (k + 1) * rows >= mine.len();
            let last = if end { to } else { part[part.len() - 1].chain };
            out.push((first, last, end, part.to_vec()));
            first = last + 1;
        }
        out
    }
}

/// Row 13 (spec/SHELL.md 2.15): two threads of a resource number their rows from 1 each, the journal interleaving them
/// in one chain; each takes its marks by its own numbers; closed and opened again, each asks a restore by its own last
/// row and its group, and restores from pieces of its group's rows alone, named by their chain numbers, which tile the
/// chain from 1. Each copy comes back as it was, and each thread's own numbers run on after it. Red on a build whose
/// restore names no group, and on one that checks a piece's rows as under `one`, every chain number from its first.
#[test]
fn row_13_marks_and_restores_by_own_numbers() {
    let (mut a, mut b) = two();
    let mut s = Stream::default();
    a.gain(ORDERS, 0);
    s.take(1, &a);
    b.gain(ORDERS, 1);
    s.take(2, &b);
    a.client(LINK);
    b.client(LINK);
    let (p0, p1) = (part(0), part(1));
    for n in 1..=3u64 {
        a.send(LINK, &write(n, ORDERS, &[&p0, &format!("r{n}")], 5, n));
        s.take(1, &a);
        b.send(LINK, &write(10 + n, ORDERS, &[&p1, &format!("r{n}")], 6, n));
        s.take(2, &b);
        a.commit(ORDERS, 0);
        s.take(1, &a);
        b.commit(ORDERS, 1);
        s.take(2, &b);
    }
    assert!(a.said().iter().chain(&b.said()).all(|x| x.2 == DONE));
    // Both threads' rows sit in one chain, side by side, each thread's
    // numbered from 1 by itself: the marks a thread took were its own.
    let (la, lb) = (a.peers.last_chain(), b.peers.last_chain());
    assert!(la >= 6 && lb >= 6, "rows handed out: {la} and {lb}");
    assert_eq!(wire::num::len64(&s.rows), la + lb);
    // A mark is the thread's own number: one past its own last row is
    // the caller's fault, and the stream's chain numbers run past both.
    a.durable();
    b.durable();
    assert_eq!((a.peers.marked, b.peers.marked), (la, lb), "each thread marked to its own last row");
    let before = [a.view(key_of(ORDERS, 0)), b.view(key_of(ORDERS, 1))];

    for (t, thread, g) in [(&mut a, 1u64, 0u16), (&mut b, 2, 1)] {
        let last = t.peers.last_chain();
        t.form(&Hand::Close { resource: ORDERS_NO });
        t.open(ORDERS_NO + 10, g, ORDERS);
        let asked = t.out.restores.clone();
        assert_eq!(asked, [kernel::Restore { resource: id(ORDERS), last, group: Some(g) }], "by own last and group");
        let to = s.chain(thread, last);
        let pieces = s.pieces(ORDERS, g, to, 3);
        assert!(pieces.len() >= 3, "{} pieces", pieces.len());
        assert!(
            pieces.iter().any(|p| wire::num::len64(&p.3) < p.1 - p.0 + 1),
            "a piece holds the group's rows alone, with chain numbers between them"
        );
        for (first, last, end, rows) in &pieces {
            assert!(t.node.copies().all(|(k, _)| k != key_of(ORDERS, g)), "no copy before the last piece");
            t.step(NodeIn::Boot { first: *first, last: *last, end: *end, rows });
        }
    }
    let after = [a.view(key_of(ORDERS, 0)), b.view(key_of(ORDERS, 1))];
    for (x, y) in before.iter().zip(&after) {
        assert_eq!((x.term, x.commit, x.applied), (y.term, y.commit, y.applied), "the copy comes back as it was");
    }
    // Each thread's next rows follow on its own numbers.
    a.gain(ORDERS, 0);
    s.take(1, &a);
    b.gain(ORDERS, 1);
    s.take(2, &b);
    assert!(a.peers.last_chain() > la && b.peers.last_chain() > lb);
    a.done();
    b.done();
    let chain = wire::num::len64(&s.rows);
    assert!(chain > a.peers.last_chain());
    let past = catch_unwind(AssertUnwindSafe(|| a.step(NodeIn::Durable { chain })));
    assert!(past.is_err(), "a mark by the stream's last chain number is past the thread's own rows");
}

/// Row 13, the boot under `group`: a thread whose life begins on a journal that holds rows. Its first chain number is 1
/// (its own numbers start over), and `held` tells the journal holds rows, so the first open of a resource asks a
/// restore by its own last row, 0, and its group; the rows come in pieces of the group's rows alone, and the copy comes
/// back as the first life left it. Red on a build that reads `held` as `first_chain > 1`, which under `group` is never
/// so, and starts the copy empty.
#[test]
fn row_13_a_group_thread_s_first_open_after_a_boot_restores() {
    let (mut a, mut b) = two();
    let mut s = Stream::default();
    a.gain(ORDERS, 0);
    s.take(1, &a);
    b.gain(ORDERS, 1);
    s.take(2, &b);
    a.client(LINK);
    b.client(LINK);
    let (p0, p1) = (part(0), part(1));
    for n in 1..=3u64 {
        a.send(LINK, &write(n, ORDERS, &[&p0, &format!("r{n}")], 5, n));
        s.take(1, &a);
        b.send(LINK, &write(10 + n, ORDERS, &[&p1, &format!("r{n}")], 6, n));
        s.take(2, &b);
        a.commit(ORDERS, 0);
        s.take(1, &a);
        b.commit(ORDERS, 1);
        s.take(2, &b);
    }
    a.durable();
    b.durable();
    let before = [a.view(key_of(ORDERS, 0)), b.view(key_of(ORDERS, 1))];
    let dials = kernel::Dials { held: true, ..peers::DIALS };
    for (old, thread, g) in [(&a, 1u64, 0u16), (&b, 2, 1)] {
        let mut t = T::with(thread, dials);
        t.open(ORDERS_NO, g, ORDERS);
        let asked = t.out.restores.clone();
        assert_eq!(
            asked,
            [kernel::Restore { resource: id(ORDERS), last: 0, group: Some(g) }],
            "by own last 0 and group"
        );
        assert!(t.node.copies().all(|(k, _)| k != key_of(ORDERS, g)), "no copy before the last piece");
        let to = s.chain(thread, old.peers.last_chain());
        let pieces = s.pieces(ORDERS, g, to, 3);
        assert!(pieces.len() >= 3, "{} pieces", pieces.len());
        for (first, last, end, rows) in &pieces {
            t.step(NodeIn::Boot { first: *first, last: *last, end: *end, rows });
        }
        let now = t.view(key_of(ORDERS, g));
        let was = &before[usize::from(g)];
        assert_eq!((now.term, now.commit, now.applied), (was.term, was.commit, was.applied), "group {g} as it was");
        assert!(now.commit > 0, "the restore gave rows, not an empty copy");
    }
}

/// Row 14, a group made while its restore runs (spec/HEAL.md 2.4, "The config"; `growth.5`): under `held`, as on the
/// disk form, where every open restores (spec/DISK.md 2.3), group 1's thread may take the home entry's records (form
/// 26), which name this server the group's one voter, before its restore's last piece. The make waits for that piece,
/// and the copy, its log empty, is then made, this server its one voter. Red on a build that drops the make of a copy
/// whose restore runs, which left the group with no voter for ever.
#[test]
fn row_14_a_group_made_while_its_restore_runs_is_made_at_its_last_piece() {
    let dials = kernel::Dials { held: true, members_vote: false, ..peers::DIALS };
    let mut t = T::with(2, dials);
    t.open(ORDERS_NO, 1, ORDERS);
    assert!(t.node.copies().all(|(k, _)| k != key_of(ORDERS, 1)), "no copy before the last piece");
    let me = t.peers.me_id();
    let founder =
        wire::system::Member { peer: me, name: [1; 16], disk: [1; 16], address: MEMBERS[0].address, gone: false };
    let settings =
        wire::system::Settings { version: 1, options: &[8, 0], hashes: &[7; 16], gate: wire::system::Gate::Open };
    let f = kernel::found::Founding { founder, settings, version: 1, groups: 2 };
    let mut records = Vec::new();
    kernel::found::first_entry(&f, &kernel::found::Seed::none(), &mut records).expect("a founding of two groups");
    t.form(&Hand::Records { resource: ORDERS_NO, index: 1, records: &records });
    t.step(NodeIn::Boot { first: 1, last: 0, end: true, rows: &[] });
    for ms in [2, 60] {
        t.durable();
        t.tick(ms);
    }
    assert_eq!(t.node.stored_voters(ORDERS_NO, 1), Some(vec![me]), "made at the last piece, this server its voter");
    assert!(t.view(key_of(ORDERS, 1)).leads, "and it leads, its one voter");
}

/// Kind 25's pointer form (SHAPES 10.4; spec/SHELL.md 2.15): two follower threads take one leader frame in part, each
/// the `APPEND` of its own group. Each tape puts the frame in its pointer form: the list, its own row of its batch by
/// its own number, and its `APPEND` with that batch left out, which `wire` puts back from the rows, and no byte of the
/// other group's batch. Each tape then replays. Red with the other message on the tape, and with `input-recorder.3` off.
#[test]
fn kind_25_s_pointer_form_names_its_own_rows_alone() {
    // Two batches, one a group, as two leader threads made them.
    let (mut la, mut lb) = two();
    la.gain(ORDERS, 0);
    lb.gain(ORDERS, 1);
    la.client(LINK);
    lb.client(LINK);
    la.send(LINK, &write(1, ORDERS, &[&part(0), "r"], 5, 1));
    lb.send(LINK, &write(2, ORDERS, &[&part(1), "r"], 6, 1));
    let batch = |t: &T, g: u16| t.peers.pending(key_of(ORDERS, g)).next().unwrap().2.clone();
    let batches = [batch(&la, 0), batch(&lb, 1)];

    let (mut fa, mut fb) = two();
    fa.follows(ORDERS, 0, 1);
    fb.follows(ORDERS, 1, 1);
    let (from, me) = (fa.peers.id(1), fa.peers.me_id());
    let mut m = Vec::new();
    for (g, b) in [(0u16, &batches[0]), (1, &batches[1])] {
        let append = |k| peers::append(k, (from, me, 1), (0, 0), 0, Kind::Entries, None, &[(1, Some(b.as_slice()))]);
        m.extend_from_slice(&append(key_of(ORDERS, g)));
    }
    let f = framed(&m);
    let link = peers::LINK + 1;
    for (t, place, g) in [(&mut fa, 0u64, 0usize), (&mut fb, 1, 1)] {
        let mut list = Vec::new();
        tape::put_rising(&mut list, &[place]);
        t.step(NodeIn::Part { link, list: &list, bytes: &f });
        assert_eq!(t.out.closed, []);
        let own = t
            .out
            .rows
            .iter()
            .find(|r| matches!(&r.body, RowBody::Entry { batch, .. } if *batch == batches[g]))
            .map(|r| r.chain)
            .expect("its own batch's row");
        let pointed: Vec<_> = t
            .events()
            .into_iter()
            .filter_map(|e| match e {
                tape::Event::PartPointed { link, list, of, count, rows, part } => {
                    Some((link, tape::rising(list).collect::<Vec<u64>>(), of, count, rows.to_vec(), part.to_vec()))
                }
                _ => None,
            })
            .collect();
        assert_eq!(pointed.len(), 1, "the frame in its pointer form");
        let (l, places, of, count, rows, left) = &pointed[0];
        assert_eq!((*l, places.as_slice(), *of, *count), (link, [place].as_slice(), 2, 1));
        assert_eq!(tape::chains(rows).collect::<Vec<u64>>(), [own], "its own row, by its own number");
        let mut part = Vec::new();
        assert_eq!(tape::part_of(&f, &list, &mut part), Some(2));
        assert_eq!(left.len(), part.len() - batches[g].len(), "its own batch left out");
        assert!(batches.iter().all(|b| !in_part::has(&t.tape.buf, b)), "neither group's batch on the tape");
        let mut whole = Vec::new();
        let got = |c: u64| (c == own).then_some(batches[g].as_slice());
        tape::put_back(left, rows, got, &mut whole).unwrap();
        assert_eq!(whole, part, "put back as it was taken");
        in_part::replays(t, place + 1, &[(own, batches[g].clone())]);
        t.done();
    }
}

#[cfg(feature = "switch")]
#[test]
fn input_recorder_3_off_at_kind_25_bites() {
    bites("input-recorder.3", "kind_25_s_pointer_form_names_its_own_rows_alone");
}

/// How many Raft ticks each of the resources 1 to `n` had its copy take
/// in the tick at `ms`.
fn ticked(t: &mut T, n: u64, ms: u64) -> Vec<u64> {
    let all = |t: &T| -> Vec<u64> { (1..=n).map(|r| t.node.raft_ticks(r, home(r)).unwrap()).collect() };
    let before = all(t);
    t.tick(ms);
    all(t).iter().zip(&before).map(|(a, b)| a - b).collect()
}

/// The group of resource `r` the thread of [`crowd`] holds.
fn home(r: u64) -> u16 {
    u16::try_from(r % 2).unwrap()
}

/// A thread of `n` groups, each of a resource of its own, on the shell's
/// Raft tick.
fn crowd(n: u64) -> T {
    let mut t = T::with(1, kernel::Dials { tick_ms: 50, ..peers::DIALS });
    for r in 1..=n {
        t.open(r, home(r), &format!("r{r}"));
    }
    t
}

/// spec/SHELL.md 2.15: a thread of 100 groups gives at most 32 of them
/// their Raft tick in one of the shell's ticks, each one every 50 ms, and
/// a thread of 32 gives all of them in the same one; the places a close
/// leaves are taken by the next opens.
#[test]
fn a_thread_s_raft_ticks_go_in_turns() {
    let mut t = crowd(100);
    for round in 0..4 {
        let mut took = vec![0; 100];
        let mut steps = Vec::new();
        for k in 1..=10 {
            let d = ticked(&mut t, 100, 1 + 50 * round + 5 * k);
            steps.push(d.iter().filter(|&&n| n > 0).count());
            took.iter_mut().zip(d).for_each(|(a, b)| *a += b);
        }
        // The first turn falls at the 50 ms, the others in between.
        assert_eq!(steps, [32, 32, 4, 0, 0, 0, 0, 0, 0, 32], "round {round}: copies that took a Raft tick, by step");
        assert!(took.iter().all(|&n| n == 1), "round {round}: one each: {took:?}");
    }
    let mut few = crowd(32);
    let steps: Vec<u64> = (1..=10).map(|k| ticked(&mut few, 32, 1 + 5 * k).iter().sum()).collect();
    assert_eq!(steps, [0, 0, 0, 0, 0, 0, 0, 0, 0, 32], "few copies tick together, at the 50 ms");
    // Two of the first turn close, and the next to open take their places.
    for r in [3, 4] {
        t.form(&Hand::Close { resource: r });
    }
    for r in [101, 102, 103] {
        t.open(r, home(r), &format!("r{r}"));
    }
    let before: Vec<u64> = (101..=103).map(|r| t.node.raft_ticks(r, home(r)).unwrap()).collect();
    assert_eq!(before, [0, 0, 0]);
    let mut first = Vec::new();
    for k in 1..=10 {
        t.tick(201 + 5 * k);
        first.push((101..=103).map(|r| t.node.raft_ticks(r, home(r)).unwrap()).sum::<u64>());
    }
    assert_eq!(first, [0, 0, 1, 1, 1, 1, 1, 1, 1, 3], "two in the first turn, the third where there was room");
    // Copies of every turn close and open again: each still has one turn.
    let mut now: Vec<u64> = (1..=100).filter(|r| ![3, 4].contains(r)).chain(101..=103).collect();
    for (n, i) in (201..).zip([0, 40, 41, 70, 97, 98]) {
        t.form(&Hand::Close { resource: now[i] });
        let name = format!("r{}", now[i]);
        t.open(n, home(now[i]), &name);
        now[i] = n;
    }
    let group = |r: u64| [0, 1].into_iter().find(|&g| t.node.raft_ticks(r, g).is_some()).unwrap();
    let on: Vec<(u64, u16)> = now.iter().map(|&r| (r, group(r))).collect();
    let all = |t: &T| -> Vec<u64> { on.iter().map(|&(r, g)| t.node.raft_ticks(r, g).unwrap()).collect() };
    let before = all(&t);
    for k in 1..=10 {
        t.tick(251 + 5 * k);
    }
    let took: Vec<u64> = all(&t).iter().zip(&before).map(|(a, b)| a - b).collect();
    assert!(took.iter().all(|&n| n == 1), "one each: {took:?}");
}

/// S9's last part: past 320 copies the turns stay level.
#[test]
fn a_thread_of_many_groups_keeps_its_turns_level() {
    let mut t = crowd(405);
    let steps: Vec<usize> =
        (1..=10).map(|k| ticked(&mut t, 405, 1 + 5 * k).iter().filter(|&&n| n > 0).count()).collect();
    assert_eq!(steps, [41, 41, 41, 41, 40, 40, 40, 40, 40, 41]);
}

/// spec/SHELL.md 2.15: a tick that comes late gives each copy the Raft
/// ticks its turn came round for, at most ten, and the next ones fall on
/// time.
#[test]
fn a_late_tick_gives_each_copy_its_own_count() {
    let mut t = crowd(100);
    // At 121 ms, 120 after the first tick: the first turn passed at 50 and
    // 100, the second at 5, 55 and 105, the third and the fourth, at 10 and
    // 15, as often.
    let late = ticked(&mut t, 100, 121);
    assert!(late[..32].iter().all(|&n| n == 2) && late[32..].iter().all(|&n| n == 3), "{late:?}");
    let back = ticked(&mut t, 100, 60);
    assert!(back.iter().all(|&n| n == 0), "a time gone back gives none: {back:?}");
    let next: Vec<u64> = (1..=10).map(|k| ticked(&mut t, 100, 121 + 5 * k).iter().sum()).collect();
    assert_eq!(next, [0, 0, 0, 0, 0, 32, 32, 32, 4, 0], "and then each on time");
    // A second later: an election timeout's worth, and no more owed.
    let gone = ticked(&mut t, 100, 1_171);
    assert!(gone.iter().all(|&n| n == 10), "{gone:?}");
    let after: Vec<u64> = (1..=10).map(|k| ticked(&mut t, 100, 1_171 + 5 * k).iter().sum()).collect();
    assert_eq!(after, [32, 32, 4, 0, 0, 0, 0, 0, 0, 32]);
}

/// A step's cost beside quiet groups (spec/SHELL.md 2.15): one busy group
/// and `QUIET` others on one thread, each quiet one with `SUBS` live
/// subscriptions of a client; 200 writes to the busy one and then 200
/// ticks. It is not run in the suite: the page's reading counts the
/// instructions of `Node::step` under each of the two functions below, by
/// callgrind, for a few values of `QUIET`. That no group is missed is
/// checked at every step with the feature `tally` (`Node::none_missed`).
#[test]
#[ignore = "a reading, by callgrind (spec/SHELL.md 2.15)"]
fn a_step_s_cost_beside_quiet_groups() {
    let set = |name: &str| -> u64 { std::env::var(name).ok().and_then(|q| q.parse().ok()).unwrap_or(0) };
    let (quiet, subs) = (set("QUIET"), set("SUBS"));
    let mut t = T::new(1);
    t.open(1, 0, "busy");
    t.gain("busy", 0);
    for (k, group) in (0..quiet).zip([0u16, 1].into_iter().cycle()) {
        let name = format!("quiet{k}");
        t.open(2 + k, group, &name);
        t.follows(&name, group, 1);
    }
    t.client(LINK);
    t.gather();
    if subs > 0 {
        t.client(LINK + 1);
        let mut m = Vec::new();
        for (k, group) in (0..quiet).zip([0u16, 1].into_iter().cycle()) {
            for s in 0..subs {
                let (n, of) = (k * subs + s + 1, id(&format!("quiet{k}")));
                wire::flow::put_sub(&mut m, n, &of, wire::flow::WHOLE, wire::flow::STATE, group, &[], None).unwrap();
            }
        }
        t.send(LINK + 1, &m);
        let pictures = u64::try_from(t.verbs(LINK + 1).iter().filter(|&&v| v == SNAP).count()).unwrap();
        assert_eq!(pictures, quiet * subs, "each subscription has its picture");
    }
    cost_of_writes(&mut t);
    cost_of_ticks(&mut t);
}

#[inline(never)]
fn cost_of_writes(t: &mut T) {
    let p = part(0);
    for n in 1..=200 {
        t.send(LINK, &write(n, "busy", &[&p, &format!("r{}", n % 50)], 5, n));
        t.commit("busy", 0);
        t.gather();
    }
}

#[inline(never)]
fn cost_of_ticks(t: &mut T) {
    for k in 0..200 {
        t.tick(10 + 5 * k);
    }
}

// The hub's `Line`.

/// A server of three threads with its hub: the front made at once, a
/// thread a group at the open, every hand-off carried after each call.
struct Hubbed {
    w: World,
    woken: alloc::collections::BTreeSet<u64>,
    /// The records the front took, each its call and its threads.
    records: Vec<(u8, Vec<u64>)>,
    /// The parts of the last call, each its thread and what it was asked.
    parts: Vec<(u64, hub::Ask)>,
    /// Which thread each group runs on.
    seats: hub::Seats,
}

impl Hubbed {
    /// The front alone; at most `most` threads made for groups.
    fn new(most: Option<u64>) -> Hubbed {
        Hubbed {
            w: World { ts: vec![T::new(0)], shared: most.is_some() },
            woken: alloc::collections::BTreeSet::new(),
            records: Vec::new(),
            parts: Vec::new(),
            seats: hub::Seats::new(most),
        }
    }
}

impl hub::Door for Hubbed {
    fn record(&mut self, call: u8, input: &[u8], threads: &[u64]) {
        let mut list = Vec::new();
        if call == 2 {
            tape::put_rising(&mut list, threads);
        }
        self.parts.clear();
        self.records.push((call, threads.to_vec()));
        self.w.ts[0].step(NodeIn::Called { call, input, threads: &list });
    }
    fn step(&mut self, parts: Vec<hub::Part>) -> Vec<hub::Got> {
        let mut out = Vec::new();
        for p in parts {
            let t = &mut self.w.ts[usize::try_from(p.thread).unwrap()];
            let mut filled = Vec::new();
            match &p.ask {
                hub::Ask::HandIn(b) => t.step(NodeIn::Line(LineCall::HandIn(b))),
                hub::Ask::Sub(message) => t.step(NodeIn::Line(LineCall::Sub { link: 0, message })),
                hub::Ask::Health { room } => {
                    filled.resize(usize::try_from(*room).unwrap(), 0);
                    t.step(NodeIn::Line(LineCall::Health(&mut filled)));
                }
                hub::Ask::Read { resource, form, operands, room } => {
                    filled.resize(usize::try_from(*room).unwrap(), 0);
                    let (resource, form) = (*resource, *form);
                    t.step(NodeIn::Line(LineCall::Read { resource, form, operands, buf: &mut filled }));
                }
                hub::Ask::Listen { resource, on, fields } => {
                    t.step(NodeIn::Line(LineCall::Listen { resource: *resource, on: *on, fields }));
                }
                hub::Ask::Hand(body) => t.hand(body),
            }
            if t.out.wake {
                self.woken.insert(p.thread);
            }
            filled.truncate(usize::try_from(t.out.line).unwrap());
            let (items, cuts) = (t.out.items.clone(), t.out.cuts.clone());
            out.push(hub::Got { line: t.out.line, filled, items, cuts });
            self.parts.push((p.thread, p.ask));
        }
        out
    }
    fn woken(&mut self) -> Vec<u64> {
        core::mem::take(&mut self.woken).into_iter().collect()
    }
    fn threads(&mut self) -> Vec<u64> {
        (0..).zip(&self.w.ts).map(|(i, _)| i).collect()
    }
    fn place(&mut self, number: u64, name: &str, _id: [u8; 16]) -> [u64; 2] {
        let seat = self.seats.open(number, name);
        for (g, (thread, made)) in (0..).zip(seat.threads.into_iter().zip(seat.made)) {
            if made {
                assert_eq!(thread, u64::try_from(self.w.ts.len()).unwrap());
                self.w.ts.push(T::new(thread));
            }
            self.w.ts[usize::try_from(thread).unwrap()].holds.push((number, g));
        }
        seat.threads
    }
    fn unplace(&mut self, number: u64) {
        self.seats.close(number);
    }
    fn lapses(&mut self) -> (Vec<u64>, Vec<u64>) {
        (Vec::new(), Vec::new())
    }
    fn durable(&mut self) -> u64 {
        300
    }
}

/// A server's hub and its threads, `ORDERS` open and led on both groups,
/// with `rows` rows a group, `["<part(g)>", "r<k>"]`, each a write of the
/// client's `LINK`, all taken.
fn hubbed(rows: u64) -> (hub::Line, Hubbed) {
    let mut line = hub::Line::new(KNOWN);
    let mut door = Hubbed::new(None);
    assert_eq!(line.call(8, &open_input(ORDERS), &mut [], &mut door), 1);
    let form = |a: &hub::Ask| match a {
        hub::Ask::Hand(b) => b[0],
        _ => 0,
    };
    let made: Vec<(u64, u8)> = door.parts.iter().map(|(t, a)| (*t, form(a))).collect();
    assert_eq!(made, [(1, 10), (1, 4), (2, 10), (2, 4)], "each thread's open, then its lapses");
    door.w.carry();
    for g in 0..2u16 {
        let t = &mut door.w.ts[usize::from(g) + 1];
        t.gain(ORDERS, g);
        t.client(LINK);
        let mut m = Vec::new();
        for i in 1..=rows {
            m.extend_from_slice(&write(i, ORDERS, &[&part(g), &format!("r{i}")], 5 + u64::from(g), i));
        }
        t.send(LINK, &m);
        t.commit(ORDERS, g);
        door.woken.insert(u64::from(g) + 1);
    }
    door.w.carry();
    let mut buf = vec![0; 1 << 16];
    let n = line.call(2, &room(&buf), &mut buf, &mut door);
    assert_eq!(kinds(&buf[..usize::try_from(n).unwrap()]).iter().filter(|&&k| k == NOTICES).count(), 2);
    assert!(line.is_empty());
    assert_eq!(door.records.last().unwrap(), &(2, vec![1, 2]), "a take's record names its threads");
    (line, door)
}

/// Call 8's open input, its options `{}`.
fn open_input(name: &str) -> Vec<u8> {
    open_with(name, &[8, 0])
}

/// The same with the options `options`, a value's bytes.
fn open_with(name: &str, options: &[u8]) -> Vec<u8> {
    let mut i = vec![1, u8::try_from(name.len()).unwrap()];
    i.extend_from_slice(name.as_bytes());
    i.extend_from_slice(options);
    i
}

/// A call's input that is its buffer's size.
fn room(buf: &[u8]) -> Vec<u8> {
    let mut i = Vec::new();
    wire::num::put_varint(&mut i, u64::try_from(buf.len()).unwrap());
    i
}

/// Call 6 on resource 1 into a room of `room` bytes: what it filled.
fn hub_read(line: &mut hub::Line, door: &mut Hubbed, form: u8, operands: &[u8], room: usize) -> Vec<u8> {
    let mut buf = vec![0xaa; room];
    let mut i = Vec::new();
    wire::num::put_varint(&mut i, 1);
    wire::num::put_varint(&mut i, u64::try_from(room).unwrap());
    i.push(form);
    i.extend_from_slice(operands);
    let n = usize::try_from(line.call(6, &i, &mut buf, door)).unwrap();
    assert!(buf[n..].iter().all(|&b| b == 0xaa), "nothing written past what it filled");
    buf.truncate(n);
    buf
}

/// A row as call 6 gives it: its key's steps, when the form gives them, and
/// its number; the reader past its version and value.
fn row_of(r: &mut wire::Reader<'_>, key: bool, number: bool) -> (Vec<String>, u64) {
    let steps = if key { r.steps().unwrap().map(|s| format!("{s:?}")).collect() } else { Vec::new() };
    let n = if number { r.varint().unwrap() } else { 0 };
    r.position().unwrap();
    r.skip_value().unwrap();
    (steps, n)
}

/// A pass of the whole resource 1 in rooms of `room` bytes, each row's key
/// and number in the order given; `None` when a room holds not even a row.
fn passed(line: &mut hub::Line, door: &mut Hubbed, room: usize) -> Option<Vec<(Vec<String>, u64)>> {
    let mut rows = Vec::new();
    let mut from = 0;
    loop {
        let mut ops = Vec::new();
        wire::num::put_varint(&mut ops, from);
        ops.push(0);
        let got = hub_read(line, door, 3, &ops, room);
        if got.is_empty() {
            return None;
        }
        let mut r = wire::Reader::new(&got);
        while r.u8().unwrap() == 1 {
            rows.push(row_of(&mut r, true, true));
        }
        let next = r.varint().unwrap();
        assert!(r.is_done());
        if next == 0 {
            return Some(rows);
        }
        assert!(next > from, "a pass goes on from a later place: {from}, {next}");
        from = next;
    }
}

/// Call 6 through the hub over two threads' groups: forms 1 and 2 in the
/// caller's order, whichever group each entry is in; form 3 on from group
/// 0's rows into group 1's in one room, in any room each row once; form 4
/// the sum; and an answer that does not fit fills nothing.
#[test]
fn the_hub_s_reads_put_both_groups_answers_back_as_one() {
    let (mut line, mut door) = hubbed(9);
    let (p0, p1) = (part(0), part(1));
    // Form 1, the groups' keys mixed, one with no row.
    let keys = [(&p1, "r3"), (&p0, "r1"), (&p0, "none"), (&p1, "r1"), (&p0, "r9")];
    let mut ops = Vec::new();
    wire::num::put_varint(&mut ops, 5);
    for (p, r) in keys {
        wire::change::put_steps(&mut ops, &[Step::Text(p), Step::Text(r)]);
    }
    let got = hub_read(&mut line, &mut door, 1, &ops, 1 << 12);
    let mut r = wire::Reader::new(&got);
    let mut numbers = Vec::new();
    for (p, _) in keys {
        numbers.push((r.u8().unwrap() == 1).then(|| row_of(&mut r, false, true).1));
        if let Some(Some(n)) = numbers.last() {
            assert_eq!(n % 2, u64::from(group_of(p)), "a row's number says its group");
        }
    }
    assert!(r.is_done());
    assert!(numbers[2].is_none() && numbers.iter().flatten().count() == 4, "{numbers:?}");
    // One byte less than it needs: nothing.
    assert_eq!(hub_read(&mut line, &mut door, 1, &ops, got.len()), got);
    assert_eq!(hub_read(&mut line, &mut door, 1, &ops, got.len() - 1), []);
    // Form 2, those numbers in another order, and one of no place.
    let asked = [numbers[4].unwrap(), numbers[0].unwrap(), 1 << 20, numbers[3].unwrap(), numbers[1].unwrap()];
    let mut ops = Vec::new();
    wire::num::put_varint(&mut ops, 5);
    asked.iter().for_each(|&n| wire::num::put_varint(&mut ops, n));
    let got = hub_read(&mut line, &mut door, 2, &ops, 1 << 12);
    let mut r = wire::Reader::new(&got);
    let want = [Some((&p0, "r9")), Some((&p1, "r3")), None, Some((&p1, "r1")), Some((&p0, "r1"))];
    for w in want {
        let mut at = r;
        if at.varint().unwrap() == 0 {
            r = at;
            assert_eq!(w, None);
            continue;
        }
        let key: Vec<String> = r.steps().unwrap().map(|s| format!("{s:?}")).collect();
        let (p, k) = w.expect("a place where none was asked");
        assert_eq!(key, [format!("{:?}", Step::Text(p)), format!("{:?}", Step::Text(k))]);
        assert_eq!(r.u8().unwrap(), 1);
        row_of(&mut r, false, false);
    }
    assert!(r.is_done());
    assert_eq!(hub_read(&mut line, &mut door, 2, &ops, got.len() - 1), []);
    // Form 3 in one room, then in every room down to one that holds no row.
    let whole = passed(&mut line, &mut door, 1 << 12).unwrap();
    assert_eq!(whole.len(), 18);
    assert!(whole[..9].iter().all(|r| r.1 % 2 == 0) && whole[9..].iter().all(|r| r.1 % 2 == 1), "group 0's first");
    let mut held = 0;
    for room in (1..400).rev() {
        match passed(&mut line, &mut door, room) {
            Some(rows) => assert_eq!(rows, whole, "a pass in rooms of {room} bytes"),
            None => held = held.max(room),
        }
    }
    assert!(held > 0 && held < 60, "the most a room holds with no row in it: {held}");
    // Over one partition: its group's thread alone.
    let mut ops = vec![0, 1];
    wire::change::put_steps(&mut ops, &[Step::Text(&p1)]);
    let got = hub_read(&mut line, &mut door, 3, &ops, 1 << 12);
    assert!(got.ends_with(&[0, 0]));
    assert_eq!(door.parts.iter().map(|p| p.0).collect::<Vec<_>>(), [2]);
    // Forms 4 and 5.
    assert_eq!(hub_read(&mut line, &mut door, 4, &[], 10), [18]);
    assert_eq!(hub_read(&mut line, &mut door, 4, &[], 0), []);
    let mut name = Vec::new();
    wire::num::put_u64(&mut name, 5);
    assert_eq!(hub_read(&mut line, &mut door, 5, &name, 10), [], "no marks of that name");
    door.w.ts.iter().for_each(T::done);
}

/// Call 6's form 5 through the hub: a name's marks on both groups, group
/// 0's first, whole or not at all in every room. Red on a hub that takes a
/// thread's 0 for no marks: in a room the other thread's marks fit, those
/// come back as if they were every one (spec/SHELL.md 2.15).
#[test]
fn the_hub_s_marks_are_every_one_or_none() {
    const H: u64 = 0x2a;
    let mark = |ask: u64, slot: u16, number: u64| {
        let head = AskHead {
            ask,
            kind: AskKind::Write,
            resource: id(ORDERS),
            check: None,
            stream: 1 << 63 | H << 12 | 3,
            number,
            floor: 0,
            copy: 0,
            call_id: 1,
            time_left: 1000,
            before: 0,
            stage: 0,
            path: NO_PATH,
            count: 1,
        };
        let mut m = Vec::new();
        let at = begin_ask(&mut m, &head);
        put_ask_mark(&mut m, slot);
        end_message(&mut m, at, 0).unwrap();
        m
    };
    let (mut line, mut door) = hubbed(1);
    // One mark on group 0, two on group 1, so each thread needs a room of
    // its own size.
    door.w.ts[1].send(LINK, &mark(50, 7, 255));
    door.w.ts[1].commit(ORDERS, 0);
    door.w.ts[2].send(LINK, &[mark(51, 2_100, 511), mark(52, 4_000, 511)].concat());
    door.w.ts[2].commit(ORDERS, 1);
    let mut name = Vec::new();
    wire::num::put_u64(&mut name, H);
    let whole = hub_read(&mut line, &mut door, 5, &name, 1 << 10);
    let mut want = Vec::new();
    for (slot, number) in [(7, 255), (2_100, 511), (4_000, 511)] {
        wire::num::put_u16(&mut want, slot);
        wire::num::put_u64(&mut want, 1 << 63 | H << 12 | 3);
        wire::num::put_varint(&mut want, number);
    }
    assert_eq!(whole, want);
    for room in 0..whole.len() {
        assert_eq!(hub_read(&mut line, &mut door, 5, &name, room), [], "in {room} bytes");
    }
    door.w.ts.iter().for_each(T::done);
}

/// Each row of a health (SHAPES 10.5): its kind and its body.
fn health_rows(bytes: &[u8]) -> Vec<(u8, Vec<u8>)> {
    let (mut r, mut rows) = (wire::Reader::new(bytes), Vec::new());
    while !r.is_done() {
        let kind = r.u8().unwrap();
        let len = r.varint().unwrap();
        rows.push((kind, r.take(len).unwrap().to_vec()));
    }
    rows
}

/// Call 4 through the hub: its rows, whole in a room of any size.
fn hub_health(line: &mut hub::Line, door: &mut Hubbed) -> Vec<(u8, Vec<u8>)> {
    let read = |line: &mut hub::Line, door: &mut Hubbed, size: usize| {
        let mut buf = vec![0; size];
        let n = usize::try_from(line.call(4, &room(&buf), &mut buf, door)).unwrap();
        buf.truncate(n);
        buf
    };
    let whole = read(line, door, 1 << 10);
    let rows = health_rows(&whole);
    // Each row's start: a room that ends short of the row's end stops there.
    let starts: Vec<usize> = rows.iter().scan(0, |e, r| Some(core::mem::replace(e, *e + 2 + r.1.len()))).collect();
    for size in 0..whole.len() {
        let end = *starts.iter().rev().find(|&&e| e <= size).unwrap();
        assert_eq!(read(line, door, size), whole[..end], "health in {size} bytes");
    }
    rows
}

/// Call 4 through the hub: one journal row with the journal thread's mark,
/// both groups' rows by group, the front's link and machine rows alone.
#[test]
fn the_hub_s_health_is_one_server_s_rows() {
    let (mut line, mut door) = hubbed(1);
    for t in &mut door.w.ts {
        t.step(NodeIn::LinkUp { link: 7, hello: &hello(Role::Member, PEER) });
    }
    let rows = hub_health(&mut line, &mut door);
    assert_eq!(rows.iter().map(|r| r.0).collect::<Vec<_>>(), [3, 1, 1, 2, 5, 5]);
    assert_eq!(rows[0].1, [0xac, 0x02], "the journal thread's mark, 300");
    assert_eq!(rows[1].1[16..18], [0, 0]);
    assert_eq!(rows[2].1[16..18], [1, 0]);
    assert_eq!(rows[3].1, [7, 0, 0, 0, 1]);
}

/// Call 4 through the hub gives the machine rows one thread gives (SHAPES
/// 10.5; HEAL 2.1, "Health"): one for each other machine, not one a
/// thread, as the front's table holds it.
#[test]
fn the_hub_s_health_names_each_other_machine_once() {
    let (mut line, mut door) = hubbed(1);
    for t in &mut door.w.ts {
        t.step(NodeIn::LinkUp { link: 7, hello: &hello(Role::Member, PEER) });
    }
    let machines =
        |rows: Vec<(u8, Vec<u8>)>| rows.into_iter().filter(|r| r.0 == wire::line::health::MACHINE).collect::<Vec<_>>();
    let mut one = vec![0; 1 << 10];
    door.w.ts[0].step(NodeIn::Line(LineCall::Health(&mut one)));
    one.truncate(usize::try_from(door.w.ts[0].out.line).unwrap());
    let front = machines(health_rows(&one));
    assert!(!front.is_empty(), "the front knows another machine");
    assert_eq!(machines(hub_health(&mut line, &mut door)), front, "each other machine's row");
}

/// Call 4 while a resource opened again waits for its journal: a group no
/// thread holds a copy of yet is left out, as it is under one thread, and
/// every row after it stays. Red on a merge that takes a row no thread gave
/// for one that did not fit, and ends there: then the whole health of a
/// server is its journal row while any one group is being restored.
#[test]
fn a_group_being_restored_leaves_the_other_rows_of_the_hub_s_health() {
    let (mut line, mut door) = hubbed(1);
    for t in &mut door.w.ts {
        t.step(NodeIn::LinkUp { link: 7, hello: &hello(Role::Member, PEER) });
        t.durable();
    }
    line.call(8, &[2, 1], &mut [], &mut door);
    assert_eq!(line.call(8, &open_input(ORDERS), &mut [], &mut door), 2);
    // Each row's kind, and a group row's group.
    let kinds = |line: &mut hub::Line, door: &mut Hubbed| {
        hub_health(line, door).into_iter().map(|(k, b)| (k, if k == 1 { b[16] } else { 0 })).collect::<Vec<_>>()
    };
    assert_eq!(kinds(&mut line, &mut door), [(3, 0), (2, 0), (5, 0), (5, 0)], "no copy on either thread");
    // Group 1's journal first, then group 0's.
    let boot = |door: &mut Hubbed, t: usize| {
        let t = &mut door.w.ts[t];
        let rows: Vec<kernel::Row> = t.peers.journal.values().cloned().collect();
        let (first, last) = (rows[0].chain, rows[rows.len() - 1].chain);
        t.step(NodeIn::Boot { first, last, end: true, rows: &rows });
    };
    boot(&mut door, 2);
    assert_eq!(kinds(&mut line, &mut door), [(3, 0), (1, 1), (2, 0), (5, 0), (5, 0)], "group 0 being restored");
    boot(&mut door, 1);
    assert_eq!(kinds(&mut line, &mut door), [(3, 0), (1, 0), (1, 1), (2, 0), (5, 0), (5, 0)]);
}

/// The line's other calls through the hub: a name open already keeps its
/// number and is handed to its threads again, in case it was lost
/// (spec/DISK.md 2.6), a point is numbered by the hub and its form 11 goes to both
/// threads, a listen to both, a local `SUB` to its group's thread and a
/// second of its number to the other's once the first has ended there, and
/// a close out of the table before its form 10s; each whole on the
/// front's tape, in order.
#[test]
fn the_hub_s_other_calls_reach_their_threads() {
    let (mut line, mut door) = hubbed(1);
    assert_eq!(line.call(8, &open_input(ORDERS), &mut [], &mut door), 1, "a name open already");
    let again = |group: u16| {
        let o = Hand::Open { resource: 1, group, id: id(ORDERS), founds: false, name: ORDERS, options: &[8, 0] };
        let mut body = Vec::new();
        tape::put_hand(&mut body, &o);
        (u64::from(group) + 1, hub::Ask::Hand(body))
    };
    assert_eq!(core::mem::take(&mut door.parts), [again(0), again(1)]);
    assert_eq!(line.call(9, &[1], &mut [], &mut door), 1);
    assert_eq!(line.call(9, &[1], &mut [], &mut door), 2);
    let mut point = Vec::new();
    tape::put_hand(&mut point, &Hand::Fresh { resource: 1, point: 2 });
    assert_eq!(door.parts, [(1, hub::Ask::Hand(point.clone())), (2, hub::Ask::Hand(point))]);
    line.call(7, &[1, 1, 0], &mut [], &mut door);
    assert_eq!(door.parts.iter().map(|p| p.0).collect::<Vec<_>>(), [1, 2]);
    let sub = |g: u16| {
        let mut m = Vec::new();
        wire::flow::put_sub(&mut m, 9, &id(ORDERS), wire::flow::WHOLE, wire::flow::LOG, g, &[], None).unwrap();
        let mut i = 0u32.to_le_bytes().to_vec();
        i.extend_from_slice(&m);
        (i, m)
    };
    let ((i0, m0), (i1, m1)) = (sub(0), sub(1));
    line.call(3, &i0, &mut [], &mut door);
    assert_eq!(door.parts, [(1, hub::Ask::Sub(m0))]);
    line.call(3, &i1, &mut [], &mut door);
    let mut end = Vec::new();
    wire::flow::put_end(&mut end, 9, wire::code::END, None, None).unwrap();
    assert_eq!(door.parts, [(1, hub::Ask::Sub(end)), (2, hub::Ask::Sub(m1))]);
    line.call(8, &[2, 1], &mut [], &mut door);
    assert_eq!(line.router.threads(1), None);
    let calls: Vec<u8> = door.records.iter().map(|r| r.0).collect();
    assert_eq!(calls, [8, 2, 8, 9, 9, 7, 3, 3, 8]);
    let events = door.w.ts[0].events();
    let on: Vec<u8> = events
        .iter()
        .filter_map(|e| if let tape::Event::Called { call, .. } = e { Some(*call) } else { None })
        .collect();
    assert_eq!(on, calls, "every call whole on the front's tape, in order");
    door.w.ts.iter().for_each(T::done);
}

/// R3's hub half (`stream-rows.1`; `tests/rowless.rs`): the hub hands
/// call 8's options to both groups' threads in form 10, so `{ rows: false
/// }` makes each group keep no rows, and `{}` or `{ rows: true }` keeps
/// them.
#[test]
fn the_hub_s_open_hands_its_options_to_both_groups() {
    for (rows, keeps) in [(None, true), (Some(false), false), (Some(true), true)] {
        let mut options = Vec::new();
        put_value(&mut options, &Value::Object(rows.map(|r| ("rows".into(), Value::Bool(r))).into_iter().collect()));
        let (mut line, mut door) = (hub::Line::new(KNOWN), Hubbed::new(None));
        assert_eq!(line.call(8, &open_with(ORDERS, &options), &mut [], &mut door), 1);
        for g in 0..2u16 {
            let held = door.w.ts[usize::from(g) + 1].node.group(1, g).map(|(g, _)| g.keeps_rows());
            assert_eq!(held, Some(keeps), "group {g}, rows {rows:?}");
        }
    }
}

/// The hub's held open (spec/HEAL.md 2.3, "The wait"): call 8 of a name
/// whose id the dir did not hold gives its number at once, and no thread
/// is placed or handed form 10 until the front's gather names its id; then
/// each group's thread gets form 10 with that id, and only the home
/// group's is told it founds; and so again at a reopen before the keep.
#[test]
fn the_hub_holds_an_open_until_the_front_names_its_id() {
    let mut line = hub::Line::new(&[]);
    let mut door = Hubbed::new(None);
    assert_eq!(line.call(8, &open_input("fresh"), &mut [], &mut door), 1);
    assert_eq!(line.router.threads(1), None, "nothing is placed before the id");
    assert_eq!(door.w.ts.len(), 1, "no thread is made");
    let asks: Vec<(u64, u8, [u8; 16])> = door.w.ts[0].out.stores.iter().map(|a| (a.resource, a.form, a.id)).collect();
    let [(1, kernel::opens::WRITE, c)] = asks[..] else { panic!("the front's opener writes: {asks:?}") };
    let mut buf = vec![0; 1 << 16];
    for form in [kernel::opens::WRITE, kernel::opens::CREATE] {
        door.w.ts[0].step(NodeIn::Store { resource: 1, form, id: c });
        if door.w.ts[0].out.wake {
            door.woken.insert(0);
        }
        if form == kernel::opens::WRITE {
            line.call(2, &room(&buf), &mut buf, &mut door);
            assert_eq!(line.router.threads(1), None, "written is not held: the open waits");
        }
    }
    assert!(door.woken.contains(&0), "the front's named id wakes the main thread");
    line.call(2, &room(&buf), &mut buf, &mut door);
    let threads = line.router.threads(1).expect("once named, the open is placed");
    let opens = |door: &Hubbed| -> Vec<(u64, u16, [u8; 16], bool)> {
        let mut keys = Keys::new();
        door.parts
            .iter()
            .filter_map(|(t, a)| match a {
                hub::Ask::Hand(b) => match read_hand(b, &mut keys).expect("a hand-off reads") {
                    Hand::Open { group, id, founds, .. } => Some((*t, group, id, founds)),
                    _ => None,
                },
                _ => None,
            })
            .collect()
    };
    let want = [(threads[0], 0, c, true), (threads[1], 1, c, false)];
    assert_eq!(opens(&door), want, "form 10 with the id; the home founds");
    // Closed before its first entry applies, and opened again in the life:
    // the open waits, the front's opener asks the store with the candidate
    // written, and once it is named the home founds on it again.
    line.call(8, &[2, 1], &mut [], &mut door);
    assert_eq!(line.call(8, &open_input("fresh"), &mut [], &mut door), 2);
    assert_eq!(line.router.threads(2), None, "not held: the open waits");
    let asks: Vec<(u64, u8, [u8; 16])> = door.w.ts[0].out.stores.iter().map(|a| (a.resource, a.form, a.id)).collect();
    assert_eq!(asks, [(2, kernel::opens::CREATE, c)], "the candidate written goes to the store at once");
    door.w.ts[0].step(NodeIn::Store { resource: 2, form: kernel::opens::CREATE, id: c });
    door.woken.insert(0);
    line.call(2, &room(&buf), &mut buf, &mut door);
    let t = line.router.threads(2).expect("once named, the open is placed");
    assert_eq!(opens(&door), [(t[0], 0, c, true), (t[1], 1, c, false)], "form 10: the home founds on it again");
}

#[cfg(feature = "switch")]
#[test]
fn stream_rows_1_off_at_the_hub_s_open_bites() {
    bites("stream-rows.1", "the_hub_s_open_hands_its_options_to_both_groups");
}

/// The hub's line where groups share threads (spec/SHELL.md 2.15): three
/// resources on two threads, seated by the placer. Each opens once with
/// both groups' rows; each read, and health, finds every group on its
/// thread; a take has each resource's notices side by side; and a close
/// leaves the other resources on its threads as they were, and a reopen
/// goes back to its threads.
#[test]
fn the_hub_s_line_over_threads_that_share_groups() {
    let mut line = hub::Line::new(KNOWN);
    let mut door = Hubbed::new(Some(2));
    let names = ["a", "b", "c"];
    let seats = [[1u64, 2], [2, 1], [1, 2]];
    for (n, (name, seat)) in (1u64..).zip(names.iter().zip(seats)) {
        assert_eq!(line.call(8, &open_input(name), &mut [], &mut door), n);
        assert_eq!(line.router.threads(n), Some(seat), "{name}");
        // Form 4 goes to a thread just made, and not to one that runs.
        let forms: Vec<(u64, u8)> =
            door.parts.iter().map(|(t, a)| (*t, if let hub::Ask::Hand(b) = a { b[0] } else { 0 })).collect();
        let [home, other] = seat;
        if n == 1 {
            assert_eq!(forms, [(home, 10), (home, 4), (other, 10), (other, 4)]);
        } else {
            assert_eq!(forms, [(home, 10), (other, 10)], "{name}");
        }
        door.w.carry();
    }
    assert_eq!(door.w.ts.len(), 3, "two threads and the front");
    for t in &mut door.w.ts[1..] {
        t.client(LINK);
    }
    // Resource k's groups each write k rows.
    for (k, (name, seat)) in (1u64..).zip(names.iter().zip(seats)) {
        for (g, thread) in (0u16..).zip(seat) {
            let t = &mut door.w.ts[usize::try_from(thread).unwrap()];
            t.gain(name, g);
            let rows: Vec<u8> =
                (1..=k).flat_map(|r| write(10 * k + r, name, &[&part(g), &format!("r{r}")], 5, r)).collect();
            t.send(LINK, &rows);
            t.commit(name, g);
            door.woken.insert(thread);
        }
        door.w.carry();
    }
    let take = |line: &mut hub::Line, door: &mut Hubbed| {
        let mut buf = vec![0; 1 << 16];
        let n = line.call(2, &room(&buf), &mut buf, door);
        assert!(line.is_empty());
        buf.truncate(usize::try_from(n).unwrap());
        door.w.carry();
        buf
    };
    let told = |bytes: &[u8]| -> Vec<([u8; 16], u16)> {
        items(bytes)
            .iter()
            .filter(|i| i.0 == NOTICES)
            .map(|i| (i.1[..16].try_into().unwrap(), u16::from_le_bytes([i.1[16], i.1[17]])))
            .collect()
    };
    let got = take(&mut line, &mut door);
    assert_eq!(told(&got), [("a", 0), ("a", 1), ("b", 0), ("b", 1), ("c", 0), ("c", 1)].map(|(n, g)| key_of(n, g)));
    let mut opened = opens(&got);
    opened.sort_unstable();
    assert_eq!(opened.iter().map(|o| o.0).collect::<Vec<_>>(), [1, 2, 3], "each once");
    // The rows of each resource, through call 6's form 4.
    let count = |line: &mut hub::Line, door: &mut Hubbed, number: u8| {
        let mut buf = [0; 16];
        let n = line.call(6, &[number, 16, 4], &mut buf, door);
        assert_eq!(n, 1);
        buf[0]
    };
    for number in 1..=3 {
        assert_eq!(count(&mut line, &mut door, number), 2 * number, "resource {number}'s rows");
    }
    let groups = |line: &mut hub::Line, door: &mut Hubbed| {
        let mut buf = vec![0; 1 << 10];
        let n = line.call(4, &room(&buf), &mut buf, door);
        buf.truncate(usize::try_from(n).unwrap());
        let mut r = wire::Reader::new(&buf);
        let mut out = Vec::new();
        while !r.is_done() {
            let kind = r.u8().unwrap();
            let len = r.varint().unwrap();
            let body = r.take(len).unwrap();
            if kind == 1 {
                out.push((<[u8; 16]>::try_from(&body[..16]).unwrap(), u16::from_le_bytes([body[16], body[17]])));
            }
        }
        out
    };
    let mut want: Vec<_> = names.iter().flat_map(|n| [key_of(n, 0), key_of(n, 1)]).collect();
    want.sort_unstable();
    assert_eq!(groups(&mut line, &mut door), want, "a row a group, by id and group");
    // `b` closes: `a` and `c`, on the same two threads, go on.
    line.call(8, &[2, 2], &mut [], &mut door);
    door.w.carry();
    want.retain(|k| k.0 != key_of("b", 0).0);
    assert_eq!(groups(&mut line, &mut door), want);
    for (g, thread) in [(0u16, 1usize), (1, 2)] {
        let t = &mut door.w.ts[thread];
        t.send(LINK, &write(90, "c", &[&part(g), "last"], 5, 4));
        t.commit("c", g);
        door.woken.insert(u64::try_from(thread).unwrap());
    }
    let got = take(&mut line, &mut door);
    assert_eq!(told(&got), [key_of("c", 0), key_of("c", 1)]);
    assert_eq!([1, 3].map(|n| count(&mut line, &mut door, n)), [2, 8]);
    // Opened again it goes back to its two threads, and no thread is made.
    assert_eq!(line.call(8, &open_input("b"), &mut [], &mut door), 4);
    assert_eq!(line.router.threads(4), Some(seats[1]));
    assert_eq!(door.w.ts.len(), 3);
    // A close frees its groups' places: with `a` alone open, a new name's
    // group 0 goes to the thread with no group 0 (spec/SHELL.md 2.15).
    for number in [3, 4] {
        line.call(8, &[2, number], &mut [], &mut door);
    }
    assert_eq!(line.call(8, &open_input("d"), &mut [], &mut door), 5);
    assert_eq!(line.router.threads(5), Some([2, 1]));
}

/// A directory link (spec/HEAL.md 2.13, "Announcements") under `Threads::Group`: every thread takes its up, the
/// front alone pings it, and a resource's home thread, group 0's, alone announces it, at its open and on a new link,
/// and withdraws it at its close. Red where each thread holding a group announces, or the front does not ping.
#[test]
fn a_resource_s_home_thread_alone_tells_the_directory() {
    const D: u32 = kernel::DIRECTORY | 1;
    let mut own = Vec::new();
    wire::link::put_hello(&mut own, &wire::link::Hello::directory(1, [4; 16])).unwrap();
    let mut t = [T::new(0), T::new(1), T::new(2)];
    let up = |t: &mut T| t.step(NodeIn::LinkUp { link: D, hello: &own[6..] });
    let verbs = |t: &[T; 3]| t.iter().map(|t| t.verbs(D)).collect::<Vec<_>>();
    t.iter_mut().for_each(up);
    assert!(t.iter().all(|t| t.out.closed.is_empty()), "a thread closed the directory link");
    assert_eq!(verbs(&t), [vec![PING], vec![], vec![]]);
    t[1].open(1, 0, "orders");
    t[2].open(1, 1, "orders");
    assert_eq!((t[1].verbs(D), t[2].verbs(D)), (vec![ANNOUNCE], vec![]));
    t.iter_mut().for_each(|t| t.step(NodeIn::LinkDown { link: D }));
    t.iter_mut().for_each(up);
    assert_eq!(verbs(&t), [vec![PING], vec![ANNOUNCE], vec![]]);
    t[1..].iter_mut().for_each(|t| t.form(&Hand::Close { resource: 1 }));
    assert_eq!((t[1].verbs(D), t[2].verbs(D)), (vec![WITHDRAW], vec![]));
}
