//! N-sessions (server/DESIGN.md 2.12): `#sessions`' leader half in Node,
//! with no world, on a Node of a cluster of three that drives its own
//! Raft, its peers' messages written by the harness of
//! `tests/common/peers.rs`, as `tests/node.rs` does.
//!
//! - A lease row's table entry comes from an applied update. No lapse
//!   comes before the lease's end, nor before `election_ms` after a gain;
//!   then one remove, in the writer's stream, and none once it applied.
//! - A renew racing a lapse, each way: a renew first meets no lapse until
//!   its own end; a lapse first refuses the renew `conflict`.
//! - A remove answered but `done` or `conflict` is made again with a new
//!   number.
//! - The feed: every other group, at the remove's apply and not before,
//!   and a resource opened later.
//! - A replay rebuilds the table and feeds again.
//! - A row that is no lease is passed over, and its remove feeds nothing.
//! - While its thread is short `#sessions` takes writes, opened before or
//!   while short, and refuses them once low (spec/HEAL.md 2.11).
//!
//! Each of the five ids is switched off in a copy of this binary, and the
//! row it guards turns red.

extern crate alloc;

mod common;

use alloc::collections::{BTreeMap, BTreeSet};

use common::peers::{self, framed, group_of, hello, key_of, lease, part, session, Key, Peers, Raft};
use kernel::{name_hash, LineCall, Node, NodeIn, NodeOpts, NodeOut, Tape};
#[cfg(feature = "switch")]
use rule::copy::bites;
use wire::answer::{Member, DONE, LAPSED};
use wire::ask::{begin_ask, put_ask_write, AskHead, AskKind, Guard, NO_PATH};
use wire::change::{Step, Type};
use wire::code::CONFLICT;
use wire::frame::{self, end_message, ANSWER};
use wire::link::Role;
use wire::record::Body;
use wire::tape::{self, Header};
use wire::value::{put_value, Value};
use wire::{Keys, Version};

/// The names these rows open, each founded in an earlier life, so each
/// opens at once (spec/HEAL.md 2.3, "Wired in Node and `io`").
const KNOWN: &[kernel::Known<'static>] = &[kept("#sessions"), kept("orders"), kept("items")];

/// The id file of `name`, kept, its id the name's hash.
const fn kept(name: &'static str) -> kernel::Known<'static> {
    kernel::Known::kept(name, name_hash("shop", name))
}

/// The cluster: this server is number 0.
const MEMBERS: [Member<'static>; 3] = [
    Member { peer: 30, id: [1; 16], address: "me:1" },
    Member { peer: 10, id: [9; 16], address: "peer:2" },
    Member { peer: 20, id: [8; 16], address: "other:3" },
];

/// The world's spans.
const SESSION_MS: u64 = 1_500;
const ELECTION_MS: u64 = 10;

const SESSIONS: &str = "#sessions";
const ORDERS: &str = "orders";

/// The client link every row's asks come on.
const LINK: u32 = 1;

/// The lapse writer's stream for a life of `seed`: the low 63 bits of
/// FNV-1a 64 over the seed and the word `lapse`.
fn writer(seed: u8) -> u64 {
    let mut b = vec![seed; 16];
    b.extend_from_slice(b"lapse");
    wire::slot::fnv1a64(&b) & !(1 << 63)
}

/// One record of a batch, as a row reads it: its type, its row's steps,
/// its stream and number; an outcome record has the type `None`.
#[derive(Debug, PartialEq, Eq)]
struct R {
    ty: Option<Type>,
    rows: Vec<String>,
    stream: u64,
    number: u64,
}

fn records(batch: &[u8]) -> Vec<R> {
    let b = wire::batch::read(batch, &mut Keys::new()).unwrap();
    b.records()
        .map(|rec| match rec.body {
            Body::Change { numbers, change } => R {
                ty: Some(change.ty()),
                rows: change
                    .rows()
                    .map(|s| match s {
                        Step::Text(t) => t.to_string(),
                        Step::Number(n) => n.to_string(),
                    })
                    .collect(),
                stream: numbers.stream,
                number: numbers.number,
            },
            Body::Outcome { numbers, .. } => {
                R { ty: None, rows: Vec::new(), stream: numbers.stream, number: numbers.number }
            }
            other => panic!("a record a row does not make: {other:?}"),
        })
        .collect()
}

/// The writer's remove of `session`'s lease, number `number` in its stream.
fn lapse(seed: u8, session: u64, number: u64) -> R {
    R { ty: Some(Type::Remove), rows: vec![lease(session)], stream: writer(seed), number }
}

/// A write a row sends: to `name`'s row `rows`, in `stream`, its number and
/// the number before, a remove or a set of 1, with a version guard.
struct W<'a> {
    name: &'a str,
    rows: &'a [&'a str],
    stream: u64,
    number: u64,
    before: u64,
    remove: bool,
    guard: Option<u64>,
}

fn set<'a>(name: &'a str, rows: &'a [&'a str], stream: u64, number: u64) -> W<'a> {
    W { name, rows, stream, number, before: number - 1, remove: false, guard: None }
}

/// A Node, its tape and its effects, the harness's peers, and what a row
/// reads of them.
struct T {
    node: Node,
    tape: Tape,
    out: NodeOut,
    peers: Peers,
    /// Every entry with a batch committed, in order: group and bytes.
    entries: Vec<(Key, Vec<u8>)>,
    /// The answers on `LINK`, each its ask number and code, and the
    /// version's sequence of each `done`, by ask number.
    said: Vec<(u64, u8)>,
    versions: BTreeMap<u64, u64>,
    /// The next ask number on `LINK`.
    ask: u64,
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
    /// A life of seed `seed`, with `#sessions` and `orders` open, a client
    /// on `LINK` and a first tick at 1 ms.
    fn new(seed: u8) -> T {
        let mut t = T::bare(seed);
        t.tick(1);
        t
    }

    /// As [`T::new`], with no tick yet.
    fn bare(seed: u8) -> T {
        common::arm();
        let o = NodeOpts {
            project: "shop",
            member: [1; 16],
            disk: [1; 16],
            seed: [seed; 16],
            index_key: kernel::index::Key::FIXED,
            members: &MEMBERS,
            disks: &[],
            dials: flow::Dials::default(),
            fresh_ms: 20,
            session_ms: SESSION_MS,
            election_ms: ELECTION_MS,
            consensus: peers::DIALS,
            threads: kernel::Threads::One,
            ids: KNOWN,
            one_box: true,
        };
        let mut t = T {
            node: Node::new(&o),
            tape: Tape::new(&Header { epoch: 1, member: [1; 16] }, 1),
            out: NodeOut::default(),
            peers: Peers::new("shop", &MEMBERS, [1; 16], [seed; 16]),
            entries: Vec::new(),
            said: Vec::new(),
            versions: BTreeMap::new(),
            ask: 0,
        };
        assert_eq!(t.open(SESSIONS), 1);
        assert_eq!(t.open(ORDERS), 2);
        t.step(NodeIn::LinkUp { link: LINK, hello: &hello(Role::Client, [0; 16]) });
        t
    }

    /// Steps on one input, and keeps what it appended, committed and
    /// answered.
    fn step(&mut self, i: NodeIn<'_>) {
        self.node.step(i, &mut self.tape, &mut self.out);
        let committed = self.peers.saw(&self.node, &self.out);
        self.entries.extend(committed);
        assert_eq!(self.out.closed, [], "a row closes no link");
        let mut keys = Keys::new();
        for (link, f) in &self.out.frames {
            if *link >= peers::LINK {
                // The harness's member links: Raft's messages.
                continue;
            }
            assert_eq!(*link, LINK, "Node sends on the client's link alone");
            let read = frame::read(f, frame::CAP).unwrap();
            for m in read.messages() {
                assert_eq!(m.verb, ANSWER);
                let a = wire::answer::answer(m.flags, m.body, &mut keys).unwrap();
                self.said.push((a.ask, a.code));
                if let Some(v) = a.version {
                    self.versions.insert(a.ask, v.seq());
                }
            }
        }
    }

    fn open(&mut self, name: &str) -> u64 {
        self.step(NodeIn::Line(LineCall::Open { name, options: &[8, 0] }));
        self.out.line
    }

    /// This copy loses group `g` of `name`, and the new leader's log
    /// drops the batches it had not committed.
    fn lose(&mut self, name: &str, g: u16) {
        let key = key_of(name, g);
        self.unseat(key);
        self.supplant(key);
    }

    /// One write on `LINK`, and its ask number.
    fn send(&mut self, w: &W<'_>) -> u64 {
        let ask = self.ask;
        self.ask += 1;
        let head = AskHead {
            ask,
            kind: AskKind::Write,
            resource: name_hash("shop", w.name),
            check: None,
            stream: w.stream,
            number: w.number,
            floor: 0,
            copy: 0,
            call_id: 1,
            time_left: 1000,
            before: w.before,
            stage: 0,
            path: NO_PATH,
            count: 1,
        };
        let mut m = Vec::new();
        let at = begin_ask(&mut m, &head);
        let rows: Vec<Step<'_>> = w.rows.iter().map(|r| Step::Text(r)).collect();
        let guard = w.guard.map_or(Guard::None, |s| Guard::Version(Version::new(0, s).unwrap()));
        if w.remove {
            put_ask_write(&mut m, Type::Remove, &rows, &[], None, None, guard);
        } else {
            let mut v = Vec::new();
            put_value(&mut v, &Value::Int(1));
            put_ask_write(&mut m, Type::Update, &rows, &[], None, Some(&v), guard);
        }
        end_message(&mut m, at, 0).unwrap();
        self.step(NodeIn::Frame { link: LINK, bytes: &framed(&m) });
        ask
    }

    /// The records of the batches appended for group `g` of `name` and not
    /// yet committed.
    fn proposed(&self, name: &str, g: u16) -> Vec<R> {
        let key = key_of(name, g);
        self.peers.pending(key).flat_map(|p| records(&p.2)).collect()
    }

    /// Commits and applies `batch` in group `key`, as a follower of the
    /// harness's helper, in term 1 unless it knows a later one.
    fn follow(&mut self, key: Key, batch: &[u8]) {
        let p = self.peers.helper();
        if self.view(key).term == 0 {
            self.heartbeat(key, 1, p);
        }
        self.feed(key, p, &[batch], true);
    }

    /// The answers on `LINK` since the last call.
    fn said(&mut self) -> Vec<(u64, u8)> {
        core::mem::take(&mut self.said)
    }

    /// Writes `session`'s lease row in group `g` at the current tick, as
    /// the session's first write in its slot, and commits it: its version's
    /// sequence.
    fn register(&mut self, session: u64, g: u16) -> u64 {
        let k = lease(session);
        let ask = self.send(&set(SESSIONS, &[&k], session, 1));
        self.commit(SESSIONS, g);
        assert_eq!(self.said(), [(ask, DONE)]);
        self.versions[&ask]
    }

    /// The tape reads whole.
    fn done(&self) {
        let read = tape::read(&self.tape.buf).unwrap_or_else(|r| panic!("the tape does not read: {r:?}"));
        assert_eq!(read.torn, 0);
    }
}

/// A lease lapses only past its end, writer time and span, and then once:
/// one remove in the writer's stream, none after it applied. The writer
/// takes its first lease of a group only `election_ms` after its gain.
#[test]
fn a_lease_lapses_once_past_its_end_and_not_before() {
    for g in [0, 1] {
        let mut t = T::new(7);
        t.gain(SESSIONS, g);
        let s = session(g, 1);
        // Written at 1 ms: its batch's writer time is the wall clock's 1.
        t.register(s, g);
        t.tick(1 + SESSION_MS);
        assert_eq!(t.proposed(SESSIONS, g), [], "a lease lapses only past its end");
        t.tick(2 + SESSION_MS);
        assert_eq!(t.proposed(SESSIONS, g), [lapse(7, s, 1)]);
        t.commit(SESSIONS, g);
        t.tick(3_000);
        assert_eq!(t.proposed(SESSIONS, g), [], "a lapse applied is not made again");
        assert_eq!(t.said(), [], "the writer's answers go to no link");
        t.done();
    }
    // A copy that gains a group whose lease has long lapsed waits
    // `election_ms` from its gain.
    let mut t = T::new(7);
    t.gain(SESSIONS, 0);
    let s = session(0, 1);
    t.register(s, 0);
    t.lose(SESSIONS, 0);
    t.tick(5_000);
    t.gain(SESSIONS, 0);
    t.tick(5_000 + ELECTION_MS - 1);
    assert_eq!(t.proposed(SESSIONS, 0), [], "a new leader waits election_ms");
    t.tick(5_000 + ELECTION_MS);
    assert_eq!(t.proposed(SESSIONS, 0), [lapse(7, s, 1)]);
    t.done();
}

/// A gain before the life's first tick waits `election_ms` from that tick.
#[test]
fn a_gain_before_the_first_tick_waits_from_it() {
    let mut t = T::new(7);
    t.gain(SESSIONS, 0);
    let s = session(0, 1);
    t.register(s, 0);
    // A new life: its copy applies the lease, then gains before its first
    // tick.
    let mut u = T::bare(8);
    for (k, b) in &t.entries {
        u.follow(*k, b);
    }
    u.gain(SESSIONS, 0);
    u.tick(9_000);
    assert_eq!(u.proposed(SESSIONS, 0), [], "a gain before the first tick counts from it");
    u.tick(9_000 + ELECTION_MS);
    assert_eq!(u.proposed(SESSIONS, 0), [lapse(8, s, 1)]);
    u.done();
}

/// A renew at the log end first: the remove, guarded at the version held,
/// meets `conflict` once the renew commits, is not made again meanwhile,
/// and the lease lapses at the renew's own end.
#[test]
fn a_renew_first_wins_and_the_lease_lapses_at_its_own_end() {
    let mut t = T::new(7);
    t.gain(SESSIONS, 0);
    let s = session(0, 1);
    let v = t.register(s, 0);
    // The renew, guarded at the registered version, judged at 1,400 ms and
    // proposed, but not yet applied.
    t.tick(1_400);
    let k = lease(s);
    let renew = t.send(&W { guard: Some(v), ..set(SESSIONS, &[&k], s, 2) });
    assert_eq!(t.proposed(SESSIONS, 0).len(), 1);
    t.tick(2 + SESSION_MS);
    assert_eq!(t.proposed(SESSIONS, 0).len(), 1, "the remove met conflict: nothing more is logged");
    t.tick(3 + SESSION_MS);
    assert_eq!(t.proposed(SESSIONS, 0).len(), 1, "a remove out is not made again");
    t.commit(SESSIONS, 0);
    assert_eq!(t.said(), [(renew, DONE)]);
    // The renew's writer time is 1,400: its end is 2,900.
    t.tick(1_400 + SESSION_MS);
    assert_eq!(t.proposed(SESSIONS, 0), []);
    t.tick(1_401 + SESSION_MS);
    assert_eq!(t.proposed(SESSIONS, 0), [lapse(7, s, 2)], "a new number: the first was refused");
    t.done();
}

/// A lapse at the log end first: the renew, guarded at the version the
/// session last held, is refused `conflict`.
#[test]
fn a_lapse_first_refuses_the_renew() {
    let mut t = T::new(7);
    t.gain(SESSIONS, 0);
    let s = session(0, 1);
    let v = t.register(s, 0);
    t.tick(2 + SESSION_MS);
    assert_eq!(t.proposed(SESSIONS, 0), [lapse(7, s, 1)]);
    let k = lease(s);
    let renew = t.send(&W { guard: Some(v), ..set(SESSIONS, &[&k], s, 2) });
    // A refusal on a row at the log end rests on it until it commits.
    assert_eq!(t.said(), []);
    t.commit(SESSIONS, 0);
    assert_eq!(t.said(), [(renew, CONFLICT)]);
    assert_eq!(t.proposed(SESSIONS, 0), []);
    t.done();
}

/// A remove answered `unknown`, its leader lost, is made again with a new
/// number once the copy leads again and has waited.
#[test]
fn a_remove_answered_but_done_or_conflict_is_made_again() {
    let mut t = T::new(7);
    t.gain(SESSIONS, 0);
    let s = session(0, 1);
    t.register(s, 0);
    t.tick(2 + SESSION_MS);
    assert_eq!(t.proposed(SESSIONS, 0), [lapse(7, s, 1)]);
    t.lose(SESSIONS, 0);
    t.tick(3 + SESSION_MS);
    t.gain(SESSIONS, 0);
    t.tick(3 + SESSION_MS + ELECTION_MS);
    assert_eq!(t.proposed(SESSIONS, 0), [lapse(7, s, 2)]);
    t.commit(SESSIONS, 0);
    t.tick(4_000);
    assert_eq!(t.proposed(SESSIONS, 0), []);
    t.done();
}

/// The feed: a write of the lapsed session to another resource is done
/// while the remove is only at the log end, and `lapsed` once it applied;
/// a resource opened later is fed; another session goes on.
#[test]
fn a_committed_lapse_feeds_every_other_group() {
    let mut t = T::new(7);
    t.gain(SESSIONS, 0);
    t.gain(ORDERS, 0);
    let s = session(0, 1);
    let other = session(0, s + 1);
    t.register(s, 0);
    let v = t.register(other, 0);
    // Renewed so as not to lapse with `s`.
    t.tick(1_400);
    let k = lease(other);
    let renew = t.send(&W { guard: Some(v), ..set(SESSIONS, &[&k], other, 2) });
    t.commit(SESSIONS, 0);
    assert_eq!(t.said(), [(renew, DONE)]);
    t.tick(2 + SESSION_MS);
    assert_eq!(t.proposed(SESSIONS, 0), [lapse(7, s, 1)]);
    let p = part(0);
    let before = t.send(&set(ORDERS, &[&p, "r"], s, 1));
    t.commit(ORDERS, 0);
    assert_eq!(t.said(), [(before, DONE)], "a lapse not yet committed feeds no group");
    t.commit(SESSIONS, 0);
    let after = t.send(&set(ORDERS, &[&p, "r"], s, 2));
    t.commit(ORDERS, 0);
    assert_eq!(t.said(), [(after, LAPSED)]);
    let goes = t.send(&set(ORDERS, &[&p, "r"], other, 1));
    t.commit(ORDERS, 0);
    assert_eq!(t.said(), [(goes, DONE)], "another session goes on");
    // A resource opened later is fed the lapses before it.
    assert_eq!(t.open("items"), 3);
    t.gain("items", 0);
    let later = t.send(&set("items", &[&p, "r"], s, 1));
    t.commit("items", 0);
    assert_eq!(t.said(), [(later, LAPSED)]);
    t.done();
}

/// A new life's copy applies `#sessions`' log again: its table is rebuilt,
/// so it lapses a lease its last life saw written, and a remove applied
/// feeds again.
#[test]
fn a_replay_rebuilds_the_table_and_feeds_again() {
    let mut t = T::new(7);
    t.gain(SESSIONS, 0);
    let (s, kept) = (session(0, 1), session(0, 100));
    t.register(s, 0);
    t.register(kept, 0);
    t.tick(2 + SESSION_MS);
    assert_eq!(t.proposed(SESSIONS, 0), [lapse(7, s, 1), lapse(7, kept, 1)], "rows in key order, numbers by slot");
    t.commit(SESSIONS, 0);
    let entries = t.entries.clone();
    // Life two applies the two registers alone: the leases come back.
    let mut u = T::new(8);
    for (k, b) in &entries[..2] {
        u.follow(*k, b);
    }
    u.tick(5_000);
    u.gain(SESSIONS, 0);
    u.tick(5_000 + ELECTION_MS);
    assert_eq!(u.proposed(SESSIONS, 0), [lapse(8, s, 1), lapse(8, kept, 1)]);
    u.done();
    // Life three applies the removes too: each feeds again.
    let mut v = T::new(9);
    for (k, b) in &entries {
        v.follow(*k, b);
    }
    v.gain(ORDERS, 0);
    let p = part(0);
    let w = v.send(&set(ORDERS, &[&p, "r"], s, 1));
    v.commit(ORDERS, 0);
    assert_eq!(v.said(), [(w, LAPSED)]);
    v.gain(SESSIONS, 0);
    v.tick(9_000);
    assert_eq!(v.proposed(SESSIONS, 0), [], "a lapse applied leaves no lease");
    v.done();
}

/// A row of `#sessions` that is no lease (another key's shape, an id of 0
/// or with bit 63 set) is never removed, and a remove of one feeds
/// nothing: a feed of 0 or bit 63 would panic, and a session the key's
/// digits would name goes on writing.
#[test]
fn a_row_that_is_no_lease_is_passed_over() {
    let mut t = T::new(7);
    t.gain(SESSIONS, 0);
    t.gain(SESSIONS, 1);
    let (own, zero, high) = (lease(session(0, 1)), lease(0), lease(1 << 63 | 5));
    let rows: [&[&str]; 6] =
        [&["00000000000000AB"], &["000000000000001"], &["zzzzzzzzzzzzzzzz"], &[&zero], &[&high], &[&own, "x"]];
    // Each row in a stream of its own: numbers 1, then 2.
    let write = |t: &mut T, k: usize, number: u64, remove: bool| {
        let ask = t.send(&W { remove, ..set(SESSIONS, rows[k], 10 + k as u64, number) });
        t.commit(SESSIONS, group_of(rows[k][0]));
        assert_eq!(t.said(), [(ask, DONE)]);
    };
    for k in 0..rows.len() {
        write(&mut t, k, 1, false);
    }
    t.tick(5_000);
    assert_eq!(t.proposed(SESSIONS, 0), []);
    assert_eq!(t.proposed(SESSIONS, 1), []);
    for k in 0..rows.len() {
        write(&mut t, k, 2, true);
    }
    t.gain(ORDERS, 0);
    let p = part(0);
    // The sessions the upper-case, the short and the two-step rows' digits
    // would name.
    let named: BTreeSet<u64> = [0xab, 1, session(0, 1)].into();
    for stream in named {
        let w = t.send(&set(ORDERS, &[&p, "r"], stream, 1));
        t.commit(ORDERS, 0);
        assert_eq!(t.said(), [(w, DONE)], "stream {stream:#x} was fed");
    }
    t.done();
}

/// N12 (`client-sessions.5`): off, Node feeds no group.
#[cfg(feature = "switch")]
#[test]
fn n12_client_sessions_5_off_bites() {
    bites("client-sessions.5", "a_committed_lapse_feeds_every_other_group");
}

/// N13 (`client-sessions.9`): off, the writer feeds the groups at a
/// lease's end, before its lapse commits.
#[cfg(feature = "switch")]
#[test]
fn n13_client_sessions_9_off_bites() {
    bites("client-sessions.9", "a_committed_lapse_feeds_every_other_group");
}

/// N14 (`presence-rows.2`): off, no remove is written.
#[cfg(feature = "switch")]
#[test]
fn n14_presence_rows_2_off_bites() {
    bites("presence-rows.2", "a_lease_lapses_once_past_its_end_and_not_before");
}

/// N15 (`presence-rows.3`): off, a new leader does not wait.
#[cfg(feature = "switch")]
#[test]
fn n15_presence_rows_3_off_bites() {
    bites("presence-rows.3", "a_lease_lapses_once_past_its_end_and_not_before");
}

/// N16 (`writer-time.6`): off, a lease never ends.
#[cfg(feature = "switch")]
#[test]
fn n16_writer_time_6_off_bites() {
    bites("writer-time.6", "a_lease_lapses_once_past_its_end_and_not_before");
}

/// `#sessions` closed and opened again in one life
/// (server/DESIGN.md 2.12): the close keeps the lapse writer's numbers, so
/// its next remove in a slot is numbered past its last, never again from
/// 1, which the group's stream table, restored from the log, would answer
/// as a repeat with no record.
#[test]
fn a_close_of_sessions_keeps_the_writer_s_numbers() {
    let mut t = T::new(7);
    t.gain(SESSIONS, 0);
    let s = session(0, 1);
    t.register(s, 0);
    t.tick(2 + SESSION_MS);
    assert_eq!(t.proposed(SESSIONS, 0), [lapse(7, s, 1)]);
    t.commit(SESSIONS, 0);
    t.tick(3_000);
    t.durable();
    t.step(NodeIn::Line(LineCall::Close { resource: 1 }));
    // Opened again, its copy restores its log from the journal and applies
    // it again, then leads.
    assert_eq!(t.open(SESSIONS), 3);
    assert_eq!(t.out.restores.len(), 1);
    let rows: Vec<kernel::Row> = t.peers.journal.values().cloned().collect();
    let (first, last) = (rows[0].chain, rows[rows.len() - 1].chain);
    t.step(NodeIn::Boot { first, last, end: true, rows: &rows });
    t.gain(SESSIONS, 0);
    // The session renews, its second write in its slot.
    let k = lease(s);
    let ask = t.send(&set(SESSIONS, &[&k], s, 2));
    t.commit(SESSIONS, 0);
    assert_eq!(t.said(), [(ask, DONE)]);
    t.tick(3_001 + SESSION_MS);
    assert_eq!(t.proposed(SESSIONS, 0), [lapse(7, s, 2)], "the writer's next number in the slot");
    t.done();
}

/// `#sessions` opened while its thread is short (spec/HEAL.md 2.11,
/// "Levels"): its groups are set at the level Node gives `#sessions`, so a
/// register is taken, and `orders` refuses a data write. Red where a group
/// made later is set at the plain level: the register is refused
/// `disk-full`.
#[test]
fn sessions_opened_while_short_takes_a_register() {
    let mut t = T::new(7);
    t.step(NodeIn::Line(LineCall::Close { resource: 1 }));
    let threshold = (64 << 20) + (64 << 10);
    t.step(NodeIn::Free { free: threshold + (512 << 10), written: 0, reserve: 64 << 20, threads: 1, room: 0 });
    assert_eq!(t.open(SESSIONS), 3);
    assert_eq!(t.out.restores.len(), 0, "nothing of it to restore");
    t.gain(SESSIONS, 0);
    t.gain(ORDERS, 0);
    let s = session(0, 1);
    t.register(s, 0);
    let p = part(0);
    let data = t.send(&set(ORDERS, &[&p, "r"], s, 1));
    assert_eq!(t.said(), [(data, wire::code::DISK_FULL)]);
    t.done();
}

/// A short thread (spec/HEAL.md 2.11): `#sessions` takes a register and
/// `orders` refuses a data write `disk-full`; once low, `#sessions`
/// refuses one too. The post names a reserve of 64 MiB; the threshold
/// adds an empty group's snapshot room, 64 KiB.
#[test]
fn sessions_takes_writes_while_short_and_refuses_them_once_low() {
    let mut t = T::new(7);
    t.gain(SESSIONS, 0);
    t.gain(ORDERS, 0);
    let threshold = (64 << 20) + (64 << 10);
    let post = |t: &mut T, free: u64| t.step(NodeIn::Free { free, written: 0, reserve: 64 << 20, threads: 1, room: 0 });
    post(&mut t, threshold + (512 << 10));
    let s = session(0, 1);
    t.register(s, 0);
    let p = part(0);
    let data = t.send(&set(ORDERS, &[&p, "r"], s, 1));
    assert_eq!(t.said(), [(data, wire::code::DISK_FULL)]);
    post(&mut t, 0);
    let k = lease(s);
    let renew = t.send(&set(SESSIONS, &[&k], s, 2));
    assert_eq!(t.said(), [(renew, wire::code::DISK_FULL)]);
    t.done();
}
