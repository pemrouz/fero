//! Node over a set of groups (spec/SHELL.md 2.15, as built at HT1): Nodes
//! of one server under `Threads::Group`, each a kernel thread that holds one
//! group of a resource, or none (the front, thread 0), each driving its own
//! Raft through the harness of `tests/common/inside.rs`. Every hand-off
//! between them (tape kind 23) is carried by hand, as `io` will carry it,
//! and the hub's pure part (`kernel::hub`) merges and takes their gathers.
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
//!   that lays the parts end to end.
//! - Each form between Nodes: 1 (field 12 names the other group's leader,
//!   and a form of an open the thread does not hold is dropped); 2, 3, 4
//!   and 7 (the lapse's two phases: an attempt held, no end before the
//!   apply, the held attempts judged after it, a thread opened while a
//!   lapse waits holding it, form 7's 0, and the held attempts let go at
//!   a lost lead and dropped at a close); 6 and 11 (a fresh point's
//!   halves, one kind 12); 9 (a sub dropped with no `END`); kind 24 on the
//!   front alone; kind 25 (a thread takes only the messages its list
//!   names); and a forward's ask number tagged with its thread.
//! - Who pings (as built at HT3, pick 16): each thread once at a member
//!   link's up, then the front alone, every `ping_ms`.
//!
//! `input-recorder.2`'s site at kind 25 and `client-sessions.5`'s at the
//! lapse's two phases are each switched off in a copy of this binary,
//! which must fail (gate 10).

#[allow(dead_code)]
mod common;

extern crate alloc;

use core::panic::AssertUnwindSafe;
use std::panic::catch_unwind;

use common::inside::{self, Key, Peers, Raft};
use kernel::hub::{self, merge, tag, Calls, Gathered, List};
use kernel::{resource_id, Consensus, HandTo, LineCall, Node, NodeIn, NodeOpts, NodeOut, RowBody, Tape, Threads};
use wire::answer::{Member, DONE, LAPSED};
use wire::ask::{begin_ask, put_ask_mark, put_ask_write, put_call, AskHead, AskKind, Check, Guard, NO_PATH};
use wire::change::{Step, Type};
use wire::frame::{self, end_message, ANSWER, ASK, DELTA, END, SNAP};
use wire::link::{put_hello, Hello, Role};
use wire::raft::Kind;
use wire::tape::{self, put_sessions, read_hand, Hand, Header};
use wire::value::{put_value, Value};
use wire::Keys;

/// Set in a copy of this test binary to the rule id the copy switches off.
#[cfg(feature = "switch")]
const OFF: &str = "KERNEL_THREADS_TEST_OFF";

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

/// `no-leader`'s code (`kernel/src/lead.rs`).
const NO_LEADER: u8 = 140;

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

/// Every rule on, then, in a copy of this binary, the one its caller names
/// off.
fn start() {
    common::arm();
    #[cfg(feature = "switch")]
    if let Some(id) = std::env::var_os(OFF) {
        rule::switch_off(id.to_str().unwrap());
    }
}

fn id(name: &str) -> [u8; 16] {
    resource_id("shop", name)
}

/// A group of `name` by its resource id and number.
fn key_of(name: &str, g: u16) -> Key {
    (id(name), g)
}

/// The group of a resource a key's first step falls in.
fn group_of(k: &str) -> u16 {
    u16::from(wire::slot::slot_of(k.as_bytes(), 4095) >= 2048)
}

/// A partition of group `g`.
fn part(g: u16) -> String {
    (b'a'..=b'z').map(|c| String::from(char::from(c))).find(|p| group_of(p) == g).unwrap()
}

/// A lease row's key: a session's id in 16 lower-case hex digits.
fn lease(session: u64) -> String {
    format!("{session:016x}")
}

/// The first session from `from` whose lease row falls in group `g`.
fn session(g: u16, from: u64) -> u64 {
    (from..).find(|&s| group_of(&lease(s)) == g).unwrap()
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
    let p = part(g);
    let mut path = Vec::new();
    wire::change::put_key(&mut path, &[Step::Text(&p), Step::Text("r")], &[]);
    let head = AskHead {
        ask,
        kind: AskKind::Call,
        resource: [0; 16],
        check: Some(Check { name: ORDERS, version: 1, incarnation: 0 }),
        stream: 5,
        number: 1,
        floor: 0,
        copy: 0,
        call_id: 1,
        time_left: 1000,
        before: 0,
        stage: 0,
        path: &path,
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

/// One whole frame of version 1 holding `messages`.
fn framed(messages: &[u8]) -> Vec<u8> {
    let mut f = Vec::new();
    frame::begin(&mut f);
    f.extend_from_slice(messages);
    frame::seal(&mut f, 1, &[]).unwrap();
    f
}

/// A `HELLO` body.
fn hello(role: Role, member: [u8; 16]) -> Vec<u8> {
    let mut m = Vec::new();
    put_hello(&mut m, &Hello { project: "shop", version: 1, lowest: 1, role, member, nonce: [5; 16] }).unwrap();
    m[6..].to_vec()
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
    /// The batches appended and not yet committed, each its group, index
    /// and bytes.
    pending: Vec<(Key, u64, Vec<u8>)>,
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
        T::with(thread, inside::DIALS)
    }

    /// The same, its Raft on `dials`.
    fn with(thread: u64, dials: kernel::Dials) -> T {
        start();
        let o = NodeOpts {
            project: "shop",
            member: [1; 16],
            seed: [7; 16],
            index_key: kernel::index::Key::FIXED,
            members: &MEMBERS,
            dials: flow::Dials::default(),
            fresh_ms: 20,
            session_ms: SESSION_MS,
            election_ms: ELECTION_MS,
            consensus: Consensus::Inside(dials),
            threads: Threads::Group { thread },
        };
        let mut t = T {
            node: Node::new(&o),
            tape: Tape::new(&Header { epoch: 1, member: [1; 16] }, 1),
            out: NodeOut::default(),
            peers: Peers::new("shop", &MEMBERS, [1; 16], [7; 16]),
            hands: Vec::new(),
            holds: Vec::new(),
            said: Vec::new(),
            pending: Vec::new(),
        };
        t.tick(1);
        t
    }

    /// Steps on one input, and keeps its hand-offs, its batches and the
    /// answers on client links.
    fn step(&mut self, i: NodeIn<'_>) {
        self.node.step(i, &mut self.tape, &mut self.out);
        self.peers.saw(&self.out);
        self.hands.extend(self.out.hands.iter().cloned());
        for r in &self.out.rows {
            let key = (r.group.resource, r.group.group);
            match &r.body {
                RowBody::Entry { index, batch, .. } if !batch.is_empty() => {
                    self.pending.push((key, *index, batch.clone()));
                }
                RowBody::Cut { from } => self.pending.retain(|p| p.0 != key || p.1 < *from),
                _ => {}
            }
        }
        let commits: Vec<(Key, u64)> = self.node.copies().map(|(k, v)| (k, v.commit)).collect();
        self.pending.retain(|p| !commits.iter().any(|c| c.0 == p.0 && c.1 >= p.1));
        let mut keys = Keys::new();
        for (link, f) in &self.out.frames {
            if *link >= inside::LINK {
                continue;
            }
            let read = frame::read(f, frame::CAP).unwrap();
            for m in read.messages().filter(|m| m.verb == ANSWER) {
                let a = wire::answer::answer(m.flags, m.body, &mut keys).unwrap();
                self.said.push((*link, a.ask, a.code));
            }
        }
    }

    /// A tick at `ms` on the steady clock.
    fn tick(&mut self, ms: u64) {
        self.step(NodeIn::Tick { steady_ns: ms * 1_000_000, wall_ms: 1_700_000_000_000 + ms });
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
        self.form(&Hand::Open { resource: number, group, name, options: &[8, 0] });
        self.holds.push((number, group));
    }

    /// Form 12: what this thread gathered, its items and its kind 7 and 8
    /// entries' starts.
    fn gather(&mut self) -> (Vec<u8>, Vec<u64>) {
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

    /// This copy leads group `g` of `name` in the term after its own.
    fn gain(&mut self, name: &str, g: u16) {
        let key = key_of(name, g);
        let term = self.view(key).term + 1;
        self.elect(key, term);
    }

    /// Server `leader` leads group `g` of `name` in term 1, by its
    /// heartbeat.
    fn follows(&mut self, name: &str, g: u16, leader: u32) {
        self.heartbeat(key_of(name, g), 1, leader);
    }

    /// Every batch appended for group `g` of `name` committed and applied,
    /// as its leader.
    fn commit(&mut self, name: &str, g: u16) {
        let key = key_of(name, g);
        while self.pending.iter().any(|p| p.0 == key) {
            let before = self.pending.len();
            self.ack(key);
            assert!(self.pending.len() < before, "a commit of {name}'s group {g} commits nothing");
        }
    }

    /// The helper's `APPENDED` up to entry `index` of group `g` of `name`,
    /// every row marked durable first: the entries up to it commit.
    fn ack_to(&mut self, name: &str, g: u16, index: u64) {
        let key = key_of(name, g);
        self.durable();
        let p = self.peers.helper();
        let (from, me) = (self.peers.id(p), self.peers.me_id());
        let term = self.view(key).term;
        self.by_peer(p, &inside::appended(key, (from, me, term), index, Kind::Entries, None));
    }

    /// The index of the first batch appended for group `g` of `name` and
    /// not yet committed.
    fn first_pending(&self, name: &str, g: u16) -> u64 {
        let key = key_of(name, g);
        self.pending.iter().find(|p| p.0 == key).expect("a batch appended and not committed").1
    }

    /// The batches appended for group `g` of `name` and not yet committed.
    fn proposed(&self, name: &str, g: u16) -> usize {
        let key = key_of(name, g);
        self.pending.iter().filter(|p| p.0 == key).count()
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
}

impl World {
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
                        for t in self.ts.iter_mut().filter(|t| !t.holds.iter().any(|h| h.0 == resource)) {
                            t.hand(&body);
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

/// Runs `test` in a copy of this binary with `id` off: it must fail.
#[cfg(feature = "switch")]
fn bites(id: &str, test: &str) {
    if std::env::var_os(OFF).is_some() {
        return;
    }
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", test, "--test-threads", "1"])
        .env(OFF, id)
        .env_remove("RULE_OFF")
        .env_remove("RULE_HIT_FILE")
        .output()
        .unwrap();
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(!out.status.success() && text.contains(" 1 failed;"), "the copy with {id} off:\n{text}");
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
    let o = Hand::Open { resource: ORDERS_NO, group: 1, name: ORDERS, options: &[8, 0] };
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
    // The numbers every other way out gives are the same 2p + g numbers
    // (HT1's review fixes, pick 8): form 1 by key, form 3's pass, and kind
    // 8 after listening went off and on.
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
/// its row count is group 0's and group 1's together (HT1's review fixes,
/// pick 8).
#[test]
fn row_10_one_kind_10_a_resource_with_both_halves_and_no_kind_2_before_it() {
    let (a, b) = two();
    let mut w = World { ts: vec![a, b] };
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
    for t in &w.ts {
        t.done();
    }
}

// Row 12, the merge half.

/// Row 12's merge half: two threads' gathers, merged by the hub, are one
/// list in pick 16's order with the resource's two groups' leaderships
/// and notices side by side (group 0's first), before kind 10; taken in
/// small rooms, every item comes out whole and in that order, with kind
/// 13 after each room but the last.
#[test]
fn row_12_two_threads_gathers_merge_in_pick_16_s_order() {
    let (a, b) = two();
    let mut w = World { ts: vec![a, b] };
    w.ts[0].gain(ORDERS, 0);
    w.ts[1].gain(ORDERS, 1);
    w.carry();
    for (i, g) in [(0usize, 0u16), (1, 1)] {
        let t = &mut w.ts[i];
        t.client(LINK);
        let p = part(g);
        let mut m = Vec::new();
        for k in 1..=3 {
            m.extend_from_slice(&write(k, ORDERS, &[&p, &format!("r{k}")], 5, k));
        }
        t.send(LINK, &m);
        t.commit(ORDERS, g);
    }
    let (ia, ca) = w.ts[0].gather();
    let (ib, cb) = w.ts[1].gather();
    assert_eq!(kinds(&ia), [LEADERSHIP, NOTICES, OPENED]);
    assert_eq!(kinds(&ib), [LEADERSHIP, NOTICES]);
    let mut parts = [
        Gathered { thread: 2, from: Some((ORDERS_NO, 1)), items: &ib, cuts: &cb },
        Gathered { thread: 1, from: Some((ORDERS_NO, 0)), items: &ia, cuts: &ca },
    ];
    let mut list = List::default();
    let mut calls = Calls::new();
    merge(&mut parts, &mut list, &mut calls);
    let merged = list.items.clone();
    assert_eq!(kinds(&merged), [LEADERSHIP, LEADERSHIP, NOTICES, NOTICES, OPENED], "by kind, both groups side by side");
    let groups: Vec<u16> = items(&merged)
        .iter()
        .filter(|i| i.0 == NOTICES)
        .map(|i| u16::from_le_bytes(i.1[16..18].try_into().unwrap()))
        .collect();
    assert_eq!(groups, [0, 1], "group 0's notices first");
    // Taken in rooms too small for the whole list: nothing lost, the
    // notices cut at their entries' starts.
    let mut got = Vec::new();
    let mut takes = 0;
    while !list.is_empty() {
        let mut buf = vec![0; 64];
        let n = hub::take(&mut list, &mut buf);
        let room = &buf[..usize::try_from(n).unwrap()];
        let k = kinds(room);
        assert!(k.iter().all(|&x| x != MORE) || (k.last() == Some(&MORE) && !list.is_empty()), "kind 13 last: {k:?}");
        got.extend(items(room).into_iter().filter(|i| i.0 != MORE));
        takes += 1;
    }
    assert!(takes > 2, "the rooms are small: {takes} takes");
    let entries = |v: &[(u8, Vec<u8>)]| -> Vec<(u8, Vec<u8>)> {
        // A notices item given in parts: each part its group and entries.
        let mut out: Vec<(u8, Vec<u8>)> = Vec::new();
        for (k, body) in v {
            match out.last_mut() {
                Some((lk, lb)) if *k == NOTICES && *lk == NOTICES && lb[..18] == body[..18] => {
                    lb.extend_from_slice(&body[18..]);
                }
                _ => out.push((*k, body.clone())),
            }
        }
        out
    };
    assert_eq!(entries(&got), entries(&items(&merged)), "every item whole, in the merged order");
    for t in &w.ts {
        t.done();
    }
}

// Form 1, and a form of an open not held.

/// Form 1: each group's thread hands its term and leader known to the
/// other group's thread at each change, and field 12 there names it; a
/// form 1 of a resource number the thread does not hold is dropped.
#[test]
fn form_1_field_12_names_the_other_group_s_leader() {
    let (a, b) = two();
    let mut w = World { ts: vec![a, b] };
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
    for t in &w.ts {
        t.done();
    }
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
        let m = inside::appended(key, (from, me, v.term), index, Kind::ReadIndex, Some(&ctx));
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
    let mut w = World { ts: vec![a, b] };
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
    for t in &w.ts {
        t.done();
    }
}

/// HT1's review fixes, pick 6: the home thread keeps a fresh point's
/// halves with its resource's number, and a close drops them with its
/// points. Red on HT1's code, whose halves outlived the close.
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

/// Forms 5 and 6 behind the rows they speak of (spec/SHELL.md 2.15, as
/// built at HT3, after its review, 1): group 1's thread applies a change
/// and with it reaches a point, and is opened again over its rows. Neither
/// half goes home before the gather that takes the change, since the main
/// thread reads these rows as of it; with nothing waiting to be gathered a
/// half goes at once. Red on HT1's code, which handed both at once, so that
/// a take that gathered the home thread alone said "reached" or "open"
/// while a read of group 1's rows missed them.
#[test]
fn a_half_waits_for_the_gather_of_the_rows_it_speaks_of() {
    let (_, mut leads) = two();
    leads.gain(ORDERS, 1);
    leads.client(LINK);
    leads.send(LINK, &write(1, ORDERS, &[&part(1), "r"], 5, 1));
    let batch = leads.pending.last().expect("the write's batch").2.clone();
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
    b.gather();
    assert_eq!(of(&mut b, 6), 1, "the gather that takes the change hands the half");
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
/// only its own; the tape keeps the list beside the whole frame
/// (`input-recorder.2`).
#[test]
fn kind_25_each_thread_takes_only_its_listed_messages() {
    let (mut a, mut b) = two();
    a.gain(ORDERS, 0);
    b.gain(ORDERS, 1);
    a.client(LINK);
    b.client(LINK);
    let (p0, p1) = (part(0), part(1));
    let mut m = write(1, ORDERS, &[&p1, "r"], 6, 1);
    m.extend_from_slice(&write(2, ORDERS, &[&p0, "r"], 5, 1));
    let f = framed(&m);
    for (t, place, g) in [(&mut a, 1u64, 0u16), (&mut b, 0, 1)] {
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
                tape::Event::Part { link, list, frame } => {
                    Some((link, tape::rising(list).collect::<Vec<u64>>(), frame.to_vec()))
                }
                _ => None,
            })
            .collect();
        assert_eq!(parts, [(LINK, vec![place], f.clone())], "kind 25: the list and the whole frame");
        t.done();
    }
}

/// HT4's review fixes, pick 5: a frame taken in part with the link
/// thread's parts (`Node::step_part`) is walked by them, and Node reads no
/// frame itself. Lent the good frame's parts beside a frame whose checksum
/// is broken, each thread takes its own listed write and proposes its
/// batch, which only a Node that reads no frame does; the tape keeps the
/// frame as it came with the list, and the parts come back as they went.
/// Stepped as kind 25 with no parts, Node reads the broken frame itself
/// and closes the link `bad-shape`.
#[test]
fn kind_25_with_the_link_thread_s_parts_reads_no_frame() {
    use wire::parts::{Limits, Parts};
    let limits =
        Limits { version: frame::VERSION, frame: frame::CAP, batch: 1 << 20, bound: wire::raft::MOST, again: true };
    let (mut a, mut b) = two();
    a.gain(ORDERS, 0);
    b.gain(ORDERS, 1);
    a.client(LINK);
    b.client(LINK);
    let (p0, p1) = (part(0), part(1));
    let mut m = write(1, ORDERS, &[&p1, "r"], 6, 1);
    m.extend_from_slice(&write(2, ORDERS, &[&p0, "r"], 5, 1));
    let f = framed(&m);
    let mut good = Parts::default();
    wire::parts::read(&f, Role::Client, &limits, &mut Keys::new(), &mut Vec::new(), &mut good).unwrap();
    let mut broken = f.clone();
    broken[9] ^= 0xff;
    assert!(frame::read(&broken, frame::CAP).is_err(), "the planted frame does not read");
    for (t, place, g) in [(&mut a, 1u64, 0u16), (&mut b, 0, 1)] {
        let mut list = Vec::new();
        tape::put_rising(&mut list, &[place]);
        let mut parts = good.clone();
        t.node.step_part(LINK, &list, &broken, &mut parts, &mut t.tape, &mut t.out);
        assert_eq!(parts, good, "the parts come back as they went");
        assert_eq!(t.out.closed, [], "the lent parts were walked: no frame read");
        let own = t.out.rows.iter().filter(|r| r.group.group == g);
        let batches = own.filter(|r| matches!(&r.body, RowBody::Entry { batch, .. } if !batch.is_empty())).count();
        assert_eq!(batches, 1, "one batch, of its own group");
        let parts: Vec<_> = t
            .events()
            .into_iter()
            .filter_map(|e| match e {
                tape::Event::Part { link, list, frame } => {
                    Some((link, tape::rising(list).collect::<Vec<u64>>(), frame.to_vec()))
                }
                _ => None,
            })
            .collect();
        assert_eq!(parts, [(LINK, vec![place], broken.clone())], "kind 25: the list and the frame as it came");
        t.done();
    }
    // With no parts, Node reads the frame itself: the broken one closes
    // the link.
    let (mut c, _) = two();
    c.gain(ORDERS, 0);
    c.client(LINK);
    let mut list = Vec::new();
    tape::put_rising(&mut list, &[1]);
    c.step(NodeIn::Part { link: LINK, list: &list, bytes: &broken });
    assert_eq!(c.out.closed, [(LINK, 5)], "read by Node itself, closed bad-shape");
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
    };
    let mut m = Vec::new();
    wire::answer::put_answer(&mut m, &said).unwrap();
    b.by_peer(1, &m);
    assert_eq!(b.said(), [(LINK, 40, DONE)]);
    b.done();
}

// Who pings (2.15 item 3, "Pings"; as built at HT3, pick 16).

/// Under `Threads::Group` each thread's first frame on a member link is a
/// `PING`, and after it the front alone pings the link, every `ping_ms`,
/// whatever else went on it; no other thread does, its group held or not.
/// Red on a build where every thread pings as `Threads::One`'s Node does:
/// its front, which holds no group, never pings, and its group's thread
/// does.
#[test]
fn after_each_thread_s_first_ping_the_front_alone_pings_every_ping_ms() {
    const PEER_LINK: u32 = 7;
    let dials = kernel::Dials { ping_ms: 100, ping_most_ms: 1_000, ..inside::DIALS };
    for idle in [false, true] {
        let dials = kernel::Dials { ping_idle: idle, ..dials };
        let (mut front, mut b) = (T::with(0, dials), T::with(2, dials));
        b.open(ORDERS_NO, 1, ORDERS);
        for t in [&mut front, &mut b] {
            t.step(NodeIn::LinkUp { link: PEER_LINK, hello: &hello(Role::Member, PEER) });
            assert_eq!(t.verbs(PEER_LINK), [frame::PING], "each thread's first frame on the link");
        }
        for ms in 2..=301 {
            // The front answers an ask that names no open resource now and
            // then, so the link is never quiet for `ping_ms`.
            if ms % 50 == 0 {
                front.send(PEER_LINK, &write(ms, "nowhere", &["a", "r"], 5, ms));
                assert_eq!(front.verbs(PEER_LINK), [ANSWER]);
            }
            front.tick(ms);
            let want: &[u8] = if ms % 100 == 1 { &[frame::PING] } else { &[] };
            assert_eq!(front.verbs(PEER_LINK), want, "the front at {ms} ms, ping_idle {idle}");
            b.tick(ms);
            assert!(!b.verbs(PEER_LINK).contains(&frame::PING), "group 1's thread at {ms} ms, ping_idle {idle}");
        }
    }
}

// Forms 2, 3, 4 and 7: a session's lapse in two phases.

/// `#sessions` on threads 1 and 2, `ORDERS`' group 0 on thread 3, and the
/// front, thread 0: each leading its group, a client on `LINK` of each.
fn lapse_world() -> World {
    lapse_world_with(inside::DIALS)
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
    let mut w = World { ts: vec![f, s0, s1, o] };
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
        assert_eq!(w.ts[i].pending.len(), 0, "held: no end before the apply");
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
    for t in &w.ts {
        t.done();
    }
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
    for t in &w.ts {
        t.done();
    }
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
    assert_eq!(t.pending.len(), 0);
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

/// HT1's review fixes, pick 4: forms 2, 3 and 7 carry the `#sessions`
/// open's number. `#sessions` closes with its lapse's entry kept, its
/// form 3 and form 7 (0) still on their way, and opens again: its restored
/// entry is kept behind a form 2 of the reopen's number, which `ORDERS`'
/// thread keeps with the session it holds. The old open's form 3 applies
/// nothing on the reopen, a form 3 of the reopen naming other sessions
/// applies nothing, and the old open's form 7 lets no hold of the reopen
/// go; the reopen's own form 3 applies, and its form 7 releases. Red on
/// HT1's code, whose stale form 3 applied the reopen's kept entry and
/// whose stale form 7 let its hold go.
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
    for t in &w.ts {
        t.done();
    }
}

/// A root call of `ORDERS`, ask `ask`, with a check that passes: a call
/// with no row key.
fn root_call(ask: u64) -> Vec<u8> {
    let head = AskHead {
        ask,
        kind: AskKind::Call,
        resource: [0; 16],
        check: Some(Check { name: ORDERS, version: 1, incarnation: 0 }),
        stream: 5,
        number: 0,
        floor: 0,
        copy: 0,
        call_id: 1,
        time_left: 1000,
        before: 0,
        stage: 0,
        path: NO_PATH,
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

/// HT1's review fixes, pick 2, Node's half: under `group` a root call of a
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

/// HT1's review fixes, pick 1: a `#sessions` copy that keeps its lapse's
/// entry K, with K + 1 appended after it, then loses its lead and gains
/// it again before form 3, folds the kept entry ahead of Raft's tail,
/// whose applied index counts K as given: its log end is built through
/// every entry its log holds. At form 3 the kept entries apply in order,
/// form 7 goes out, and the copy goes on leading. Red on HT1's code,
/// whose gain's tail started at K + 1 and failed its log end's check.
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
    for t in &w.ts {
        t.done();
    }
}

/// Its twin at a drop: the copy keeps K, appends K + 1, and Raft drops
/// the next batch (its bytes past the dial's uncommitted cap). The drop's
/// tail starts past K, as the gain's does; the kept entry is folded ahead
/// of it, the batch dropped is answered `no-leader`, and at form 3 K
/// applies, then K + 1 commits and applies. Red on HT1's code.
#[test]
fn a_batch_dropped_while_a_lapse_entry_is_kept_folds_it_ahead() {
    let mut w = lapse_world_with(kernel::Dials { uncommitted: 1, ..inside::DIALS });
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
    for t in &w.ts {
        t.done();
    }
}

#[cfg(feature = "switch")]
#[test]
fn client_sessions_5_off_at_the_two_phases_bites() {
    bites("client-sessions.5", "forms_2_3_4_and_7_a_lapse_in_two_phases");
}

// Row 13 (spec/SHELL.md 2.15, as built at HT2).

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

/// Row 13 (spec/SHELL.md 2.15 item 7; as built at HT2, picks 1 to 5): two
/// threads of a resource number their rows from 1 each, the journal
/// interleaving them in one chain; each takes its marks by its own
/// numbers; closed and opened again, each asks a restore by its own last
/// row and its group, and restores from pieces of its group's rows alone,
/// named by their chain numbers, which tile the chain from 1. Each copy
/// comes back as it was, and each thread's own numbers run on after it.
/// Red on a build whose restore names no group, and on one that checks a
/// piece's rows as under `one`, every chain number from its first.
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

/// Row 13, the boot under `group` (HT2 review fix 1): a thread whose life
/// begins on a journal that holds rows. Its first chain number is 1 (its
/// own numbers start over), `held` tells the journal holds rows, and
/// `restore_at_open` is on, so the first open of a resource asks a restore
/// by its own last row, 0, and its group; the rows come in pieces of the
/// group's rows alone, and the copy comes back as the first life left it.
/// Red on a build that reads the dial as `first_chain > 1`, which under
/// `group` is never so, and starts the copy empty.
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
    let dials = kernel::Dials { held: true, restore_at_open: true, ..inside::DIALS };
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

/// Kind 25's pointer form (SHAPES 10.4; spec/SHELL.md 2.15, as built at
/// HT2, pick 7): two follower threads take one leader frame in part, each
/// the `APPEND` of its own group. Each tape puts the frame in its pointer
/// form: the list, its own row of its batch by its own number, and the
/// frame with that batch left out and the other group's batch still in,
/// which `wire` puts back whole from the rows. Red with the other
/// messages' batches left out too, and with `input-recorder.3` off.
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
    let batch = |t: &T, g: u16| t.pending.iter().find(|p| p.0 == key_of(ORDERS, g)).unwrap().2.clone();
    let batches = [batch(&la, 0), batch(&lb, 1)];

    let (mut fa, mut fb) = two();
    fa.follows(ORDERS, 0, 1);
    fb.follows(ORDERS, 1, 1);
    let (from, me) = (fa.peers.id(1), fa.peers.me_id());
    let mut m = Vec::new();
    for (g, b) in [(0u16, &batches[0]), (1, &batches[1])] {
        let append = |k| inside::append(k, (from, me, 1), (0, 0), 0, Kind::Entries, None, &[(1, Some(b.as_slice()))]);
        m.extend_from_slice(&append(key_of(ORDERS, g)));
    }
    let f = framed(&m);
    let link = inside::LINK + 1;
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
                tape::Event::PartPointed { link, list, count, rows, frame } => {
                    Some((link, tape::rising(list).collect::<Vec<u64>>(), count, rows.to_vec(), frame.to_vec()))
                }
                _ => None,
            })
            .collect();
        assert_eq!(pointed.len(), 1, "the frame in its pointer form");
        let (l, places, count, rows, left) = &pointed[0];
        assert_eq!((*l, places.as_slice(), *count), (link, [place].as_slice(), 1));
        assert_eq!(tape::chains(rows).collect::<Vec<u64>>(), [own], "its own row, by its own number");
        assert_eq!(left.len(), f.len() - batches[g].len(), "its own batch left out, the other's still in");
        let mut whole = Vec::new();
        let got = |c: u64| (c == own).then_some(batches[g].as_slice());
        tape::put_back_listed(left, &list, rows, got, &mut whole).unwrap();
        assert_eq!(whole, f, "put back whole");
        t.done();
    }
}

#[cfg(feature = "switch")]
#[test]
fn input_recorder_3_off_at_kind_25_bites() {
    bites("input-recorder.3", "kind_25_s_pointer_form_names_its_own_rows_alone");
}

// The hub's `Line` (as built at HT3, pick 5).

/// A server of three threads with its hub: the front made at once, a
/// thread a group at the open, every hand-off carried after each call.
struct Hubbed {
    w: World,
    woken: alloc::collections::BTreeSet<u64>,
    /// The records the front took, each its call and its threads.
    records: Vec<(u8, Vec<u64>)>,
    /// The parts of the last call, each its thread and what it was asked.
    parts: Vec<(u64, hub::Ask)>,
    /// Each hand-in's say between its record and its split: the records
    /// then.
    handings: Vec<usize>,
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
                // A call whole to the front, of a resource not open: its
                // Node faults on it, so it is kept and not stepped here.
                hub::Ask::Close { .. } | hub::Ask::Fresh { .. } => {}
                hub::Ask::Listen { .. } | hub::Ask::Read { .. } if p.thread == 0 => {}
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
    /// Two threads at the one name's first open, the same two at a reopen.
    fn place(&mut self, number: u64, _name: &str) -> [u64; 2] {
        if self.w.ts.len() > 1 {
            for g in 0..2u16 {
                self.w.ts[usize::from(g) + 1].holds.push((number, g));
            }
            return [1, 2];
        }
        let at = u64::try_from(self.w.ts.len()).unwrap();
        for g in 0..2 {
            let mut t = T::new(at + u64::from(g));
            t.holds.push((number, g));
            self.w.ts.push(t);
        }
        [at, at + 1]
    }
    fn lapses(&mut self) -> (Vec<u64>, Vec<u64>) {
        (Vec::new(), Vec::new())
    }
    fn durable(&mut self) -> u64 {
        300
    }
    fn handing(&mut self, _router: &mut hub::Router) {
        assert!(self.parts.is_empty(), "the say comes before the split's parts");
        self.handings.push(self.records.len());
    }
}

/// A server's hub and its threads, `ORDERS` open and led on both groups,
/// with `rows` rows a group, `["<part(g)>", "r<k>"]`, each a write of the
/// client's `LINK`, all taken.
fn hubbed(rows: u64) -> (hub::Line, Hubbed) {
    let mut line = hub::Line::new("shop");
    let mut door = Hubbed {
        w: World { ts: vec![T::new(0)] },
        woken: alloc::collections::BTreeSet::new(),
        records: Vec::new(),
        parts: Vec::new(),
        handings: Vec::new(),
    };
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

/// Call 8's open input.
fn open_input(name: &str) -> Vec<u8> {
    let mut i = vec![1, u8::try_from(name.len()).unwrap()];
    i.extend_from_slice(name.as_bytes());
    i.extend_from_slice(&[8, 0]);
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
/// come back as if they were every one (spec/SHELL.md 2.15, as built at
/// HT3, after its review, 6).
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

/// Call 4 through the hub: one journal row with the journal thread's mark,
/// both groups' rows by group, the front's link rows alone; whole rows in
/// every room, the same ones a longer room starts with.
#[test]
fn the_hub_s_health_is_one_server_s_rows() {
    let (mut line, mut door) = hubbed(1);
    for t in &mut door.w.ts {
        t.step(NodeIn::LinkUp { link: 7, hello: &hello(Role::Member, PEER) });
    }
    let mut read = |room: usize| {
        let mut buf = vec![0; room];
        let mut i = Vec::new();
        wire::num::put_varint(&mut i, u64::try_from(room).unwrap());
        let n = usize::try_from(line.call(4, &i, &mut buf, &mut door)).unwrap();
        buf.truncate(n);
        buf
    };
    let whole = read(1 << 10);
    let mut r = wire::Reader::new(&whole);
    let mut rows = Vec::new();
    while !r.is_done() {
        let kind = r.u8().unwrap();
        let len = r.varint().unwrap();
        rows.push((kind, r.take(len).unwrap().to_vec()));
    }
    assert_eq!(rows.iter().map(|r| r.0).collect::<Vec<_>>(), [3, 1, 1, 2]);
    assert_eq!(rows[0].1, [0xac, 0x02], "the journal thread's mark, 300");
    assert_eq!(rows[1].1[16..18], [0, 0]);
    assert_eq!(rows[2].1[16..18], [1, 0]);
    assert_eq!(rows[3].1, [7, 0, 0, 0, 1]);
    // Every row's end is where a room that ends there stops.
    let mut ends = vec![0];
    for (_, body) in &rows {
        ends.push(ends.last().unwrap() + 2 + body.len());
    }
    for room in 0..whole.len() {
        let end = *ends.iter().rev().find(|&&e| e <= room).unwrap();
        assert_eq!(read(room), whole[..end], "health in {room} bytes");
    }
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
    let kinds = |line: &mut hub::Line, door: &mut Hubbed| {
        let read = |line: &mut hub::Line, door: &mut Hubbed, size: usize| {
            let mut buf = vec![0; size];
            let n = usize::try_from(line.call(4, &room(&buf), &mut buf, door)).unwrap();
            buf.truncate(n);
            buf
        };
        let whole = read(line, door, 1 << 10);
        let (mut r, mut rows, mut ends) = (wire::Reader::new(&whole), Vec::new(), vec![0]);
        while !r.is_done() {
            let kind = r.u8().unwrap();
            let len = r.varint().unwrap();
            let body = r.take(len).unwrap();
            rows.push(if kind == 1 { (kind, body[16]) } else { (kind, 0) });
            ends.push(ends.last().unwrap() + 2 + body.len());
        }
        for size in 0..whole.len() {
            let end = *ends.iter().rev().find(|&&e| e <= size).unwrap();
            assert_eq!(read(line, door, size), whole[..end], "health in {size} bytes");
        }
        rows
    };
    assert_eq!(kinds(&mut line, &mut door), [(3, 0), (2, 0)], "no copy on either thread");
    // Group 1's journal first, then group 0's.
    let boot = |door: &mut Hubbed, t: usize| {
        let t = &mut door.w.ts[t];
        let rows: Vec<kernel::Row> = t.peers.journal.values().cloned().collect();
        let (first, last) = (rows[0].chain, rows[rows.len() - 1].chain);
        t.step(NodeIn::Boot { first, last, end: true, rows: &rows });
    };
    boot(&mut door, 2);
    assert_eq!(kinds(&mut line, &mut door), [(3, 0), (1, 1), (2, 0)], "group 1's row, with group 0 being restored");
    boot(&mut door, 1);
    assert_eq!(kinds(&mut line, &mut door), [(3, 0), (1, 0), (1, 1), (2, 0)]);
}

/// A listen, a read, a close or a fresh point of a resource not open goes
/// whole to the front, whose Node faults on it as one Node does, and
/// moves no number (spec/SHELL.md 2.15, as built at HT5, pick 3); a
/// hand-in's say comes between its record and its split. Red before: the
/// hub panicked on the caller's thread.
#[test]
fn a_call_naming_no_open_resource_goes_whole_to_the_front() {
    let (mut line, mut door) = hubbed(1);
    let before = door.records.len();
    assert_eq!(line.call(9, &[7], &mut [], &mut door), 0);
    assert_eq!(door.parts, [(0, hub::Ask::Fresh { resource: 7 })]);
    line.call(8, &[2, 7], &mut [], &mut door);
    assert_eq!(door.parts, [(0, hub::Ask::Close { resource: 7 })]);
    line.call(7, &[7, 1, 0], &mut [], &mut door);
    assert_eq!(door.parts, [(0, hub::Ask::Listen { resource: 7, on: true, fields: vec![0] })]);
    let mut input = Vec::new();
    tape::put_body(&mut input, &tape::Event::Read { resource: 7, room: 16, form: 4, operands: &[] });
    assert_eq!(line.call(6, &input, &mut [0; 16], &mut door), 0);
    assert_eq!(door.parts, [(0, hub::Ask::Read { resource: 7, form: 4, operands: vec![], room: 16 })]);
    let calls: Vec<u8> = door.records[before..].iter().map(|r| r.0).collect();
    assert_eq!(calls, [9, 8, 7, 6], "each recorded whole first");
    assert_eq!(line.call(9, &[1], &mut [], &mut door), 1, "no point number given to the front's");
    assert_eq!(line.router.threads(1), Some([1, 2]), "the table as it was");
    let n = door.records.len();
    line.call(1, &[], &mut [], &mut door);
    assert_eq!(door.handings, [n + 1], "the hand-in's say after its record");
    door.w.ts.iter().for_each(T::done);
}

/// The line's other calls through the hub: a name open already keeps its
/// number, a point is numbered by the hub and its form 11 goes to both
/// threads, a listen to both, a local `SUB` to its group's thread and a
/// second of its number to the other's once the first has ended there, and
/// a close out of the table before its form 10s; each whole on the
/// front's tape, in order.
#[test]
fn the_hub_s_other_calls_reach_their_threads() {
    let (mut line, mut door) = hubbed(1);
    assert_eq!(line.call(8, &open_input(ORDERS), &mut [], &mut door), 1, "a name open already");
    assert!(door.parts.is_empty());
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
    wire::flow::put_end(&mut end, 9, wire::flow::ENDED, None, None).unwrap();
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
