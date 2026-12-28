//! The known sessions on one Node of a cluster of three that drives its own
//! Raft (`presence-rows.5`; spec/SURFACE.md 5.17 pick 3), its peers'
//! messages written by `tests/common/peers.rs`, as `tests/sessions.rs`
//! does: a tied write of a session neither known nor lapsed is `retry`,
//! judged by no group, and so is a batch tied past its first item; a
//! register applied, as leader or follower, makes it known; a lapse
//! applied makes it lapsed, and its tied writes go on to meet `lapsed`; a
//! replay rebuilds the set. And a group that takes no write seals the
//! removes of a lapse fed to it (`presence-rows.6`).

use alloc::collections::BTreeMap;

use crate::common::peers::{self, framed, hello, key_of, lease, session, Key, Peers, Raft};
use kernel::{name_hash, LineCall, Node, NodeIn, NodeOpts, NodeOut, Tape};
use wire::answer::{Member, DONE, LAPSED};
use wire::ask::{begin_ask, put_ask_tied_write, put_ask_write, AskHead, AskKind, Guard, NO_PATH};
use wire::change::{Step, Type};
use wire::code::RETRY;
use wire::frame::{self, end_message, ANSWER};
use wire::link::Role;
use wire::record::{Body, Reason};
use wire::tape::Header;
use wire::value::{put_value, Value};
use wire::Keys;

/// The names these rows open, each founded in an earlier life, so each
/// opens at once (spec/HEAL.md 2.3, "Wired in Node and `io`").
const KNOWN: &[kernel::Known<'static>] = &[kept("#sessions"), kept("orders")];

/// The id file of `name`, kept, its id the name's hash.
const fn kept(name: &'static str) -> kernel::Known<'static> {
    kernel::Known::kept(name, name_hash("shop", name))
}

const MEMBERS: [Member<'static>; 3] = [
    Member { peer: 30, id: [1; 16], address: "me:1" },
    Member { peer: 10, id: [9; 16], address: "peer:2" },
    Member { peer: 20, id: [8; 16], address: "other:3" },
];

pub const SESSIONS: &str = "#sessions";
pub const ORDERS: &str = "orders";
const LINK: u32 = 1;
pub const SESSION_MS: u64 = 1_500;

/// A Node, its tape and effects, the harness's peers, and the answers on
/// `LINK`.
pub struct N {
    node: Node,
    tape: Tape,
    out: NodeOut,
    peers: Peers,
    pub entries: Vec<(Key, Vec<u8>)>,
    said: BTreeMap<u64, u8>,
    ask: u64,
}

impl Raft for N {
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

impl N {
    /// A life of seed `seed` with `#sessions` and `orders` open, a client
    /// on `LINK`, a first tick.
    pub fn new(seed: u8) -> N {
        crate::common::arm();
        let o = NodeOpts {
            project: "shop",
            member: [1; 16],
            disk: [0x0d; 16],
            seed: [seed; 16],
            index_key: kernel::index::Key::FIXED,
            members: &MEMBERS,
            disks: &[],
            dials: flow::Dials::default(),
            fresh_ms: 20,
            session_ms: SESSION_MS,
            election_ms: 10,
            consensus: peers::DIALS,
            threads: kernel::Threads::One,
            ids: KNOWN,
            one_box: true,
        };
        let mut n = N {
            node: Node::new(&o),
            tape: Tape::new(&Header { epoch: 1, member: [1; 16] }, 1),
            out: NodeOut::default(),
            peers: Peers::new("shop", &MEMBERS, [1; 16], [seed; 16]),
            entries: Vec::new(),
            said: BTreeMap::new(),
            ask: 0,
        };
        for name in [SESSIONS, ORDERS] {
            n.step(NodeIn::Line(LineCall::Open { name, options: &[8, 0] }));
        }
        n.step(NodeIn::LinkUp { link: LINK, hello: &hello(Role::Client, [0; 16]) });
        n.tick(1);
        n
    }

    fn step(&mut self, i: NodeIn<'_>) {
        self.node.step(i, &mut self.tape, &mut self.out);
        let committed = self.peers.saw(&self.node, &self.out);
        self.entries.extend(committed);
        let mut keys = Keys::new();
        for (link, f) in &self.out.frames {
            if *link != LINK {
                continue;
            }
            for m in frame::read(f, frame::CAP).unwrap().messages() {
                assert_eq!(m.verb, ANSWER);
                let a = wire::answer::answer(m.flags, m.body, &mut keys).unwrap();
                self.said.insert(a.ask, a.code);
            }
        }
    }

    /// A whole-row set of `row` in `name`, in `stream`, number `number`,
    /// tied or not: its ask number.
    pub fn set(&mut self, name: &str, row: &str, stream: u64, number: u64, tied: bool) -> u64 {
        self.sets(name, &[(row, stream, number, tied)])[0]
    }

    /// The same for each of `writes`, `(row, stream, number, tied)`, in one
    /// frame: their ask numbers.
    pub fn sets(&mut self, name: &str, writes: &[(&str, u64, u64, bool)]) -> Vec<u64> {
        let mut m = Vec::new();
        let mut asks = Vec::new();
        for &(row, stream, number, tied) in writes {
            let ask = self.ask;
            self.ask += 1;
            asks.push(ask);
            let head = AskHead {
                ask,
                kind: AskKind::Write,
                resource: name_hash("shop", name),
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
            let at = begin_ask(&mut m, &head);
            let rows = [Step::Text(row)];
            let mut v = Vec::new();
            put_value(&mut v, &Value::Int(1));
            if tied {
                put_ask_tied_write(&mut m, false, Type::Update, &rows, &[], None, Some(&v), Guard::None, 0, None);
            } else {
                put_ask_write(&mut m, Type::Update, &rows, &[], None, Some(&v), Guard::None);
            }
            end_message(&mut m, at, 0).unwrap();
        }
        self.step(NodeIn::Frame { link: LINK, bytes: &framed(&m) });
        asks
    }

    /// One ask of `items`, `(name, tied)`, each a whole-row set of the row
    /// `[part, name]` of group 0's partition, in `stream`, number `number`:
    /// a batch, its ask number.
    pub fn batch(&mut self, name: &str, items: &[(&str, bool)], stream: u64, number: u64) -> u64 {
        let ask = self.ask;
        self.ask += 1;
        let head = AskHead {
            ask,
            kind: AskKind::Write,
            resource: name_hash("shop", name),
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
            count: items.len() as u64,
        };
        let mut m = Vec::new();
        let at = begin_ask(&mut m, &head);
        let part = peers::part(0);
        let mut v = Vec::new();
        put_value(&mut v, &Value::Int(1));
        for &(row, tied) in items {
            let rows = [Step::Text(&part), Step::Text(row)];
            if tied {
                put_ask_tied_write(&mut m, false, Type::Update, &rows, &[], None, Some(&v), Guard::None, 0, None);
            } else {
                put_ask_write(&mut m, Type::Update, &rows, &[], None, Some(&v), Guard::None);
            }
        }
        end_message(&mut m, at, 0).unwrap();
        self.step(NodeIn::Frame { link: LINK, bytes: &framed(&m) });
        ask
    }

    /// The code given to ask `ask`, if any yet.
    pub fn said(&self, ask: u64) -> Option<u8> {
        self.said.get(&ask).copied()
    }

    /// The records proposed and not yet committed in group `g` of `name`.
    pub fn proposed(&self, name: &str, g: u16) -> usize {
        let key = key_of(name, g);
        self.peers.pending(key).map(|p| records(&p.2)).sum()
    }

    /// `session`'s lease row written in its group, as the session's first
    /// write there, and committed.
    pub fn register(&mut self, s: u64) {
        let g = peers::group_of(&lease(s));
        let k = lease(s);
        let ask = self.set(SESSIONS, &k, s, 1, false);
        self.commit(SESSIONS, g);
        assert_eq!(self.said(ask), Some(DONE));
    }

    /// Applies `batch` in group `key`, as a follower of the helper.
    pub fn follow(&mut self, key: Key, batch: &[u8]) {
        let p = self.peers.helper();
        if self.view(key).term == 0 {
            self.heartbeat(key, 1, p);
        }
        self.feed(key, p, &[batch], true);
    }

    pub fn known(&self) -> u32 {
        self.node.known()
    }

    /// The reasons of the expiries proposed and not yet committed in group
    /// `g` of `name`.
    pub fn expiries(&self, name: &str, g: u16) -> Vec<Reason> {
        let key = key_of(name, g);
        let mut out = Vec::new();
        for p in self.peers.pending(key) {
            let b = wire::batch::read(&p.2, &mut Keys::new()).unwrap();
            out.extend(b.records().filter_map(|r| r.reason()));
        }
        out
    }
}

fn records(batch: &[u8]) -> usize {
    let b = wire::batch::read(batch, &mut Keys::new()).unwrap();
    b.records().filter(|r| matches!(r.body, Body::Change { .. } | Body::Outcome { .. })).count()
}

/// A tied write of a session this Node never registered is `retry` at
/// once, and nothing is logged; the same write untied is judged. Once its
/// register commits and applies, the tied write is judged too.
#[test]
fn a_tied_write_of_a_session_not_known_is_retry_and_logged_nowhere() {
    let mut n = N::new(7);
    n.gain(ORDERS, 0);
    n.gain(SESSIONS, 0);
    n.gain(SESSIONS, 1);
    let s = session(0, 1);
    let row = peers::part(0);
    let a = n.set(ORDERS, &row, s, 1, true);
    assert_eq!(n.said(a), Some(RETRY), "a session not known");
    assert_eq!(n.proposed(ORDERS, 0), 0, "judged by no group, logged nowhere");
    assert_eq!(n.known(), 0);
    n.register(s);
    assert_eq!(n.known(), 1, "its register applied");
    let b = n.set(ORDERS, &row, s, 1, true);
    assert_eq!(n.proposed(ORDERS, 0), 1, "judged once known");
    n.commit(ORDERS, 0);
    assert_eq!(n.said(b), Some(DONE));
    // Another session's untied write is judged whether known or not.
    let t = session(0, 2);
    let c = n.set(ORDERS, &row, t, 1, false);
    n.commit(ORDERS, 0);
    assert_eq!(n.said(c), Some(DONE));
}

/// A batch whose tied write is not its first is a tied ask all the same:
/// for a session not known it is `retry` at the door and logged nowhere;
/// once the session is known it is judged, each item.
#[test]
fn a_batch_tied_past_its_first_item_meets_the_door() {
    let mut n = N::new(7);
    n.gain(ORDERS, 0);
    let s = session(0, 1);
    n.gain(SESSIONS, peers::group_of(&lease(s)));
    let items = [("x", false), ("y", true)];
    let a = n.batch(ORDERS, &items, s, 1);
    assert_eq!(n.said(a), Some(RETRY), "a session not known, tied on its second item");
    assert_eq!(n.proposed(ORDERS, 0), 0, "judged by no group, logged nowhere");
    n.register(s);
    let b = n.batch(ORDERS, &items, s, 1);
    assert_eq!(n.proposed(ORDERS, 0), 2, "judged once known, each item");
    n.commit(ORDERS, 0);
    assert_eq!(n.said(b), Some(DONE));
}

/// A lapsed session's tied write goes on to its group, which was fed the
/// lapse, and meets `lapsed` there; the session is known no more.
#[test]
fn a_lapsed_sessions_tied_write_goes_on_and_meets_lapsed() {
    let mut n = N::new(7);
    n.gain(ORDERS, 0);
    let s = session(0, 1);
    let g = peers::group_of(&lease(s));
    n.gain(SESSIONS, g);
    n.register(s);
    n.tick(2 + SESSION_MS + 10);
    n.commit(SESSIONS, g);
    assert_eq!(n.known(), 0, "the lapse applied: known no more");
    let a = n.set(ORDERS, &peers::part(0), s, 1, true);
    n.commit(ORDERS, 0);
    assert_eq!(n.said(a), Some(LAPSED), "on to the group, which ends the session");
}

/// A follower's applies make a session known as a leader's do, and a new
/// life that replays the entries rebuilds the set.
#[test]
fn a_followers_apply_and_a_replay_rebuild_the_known_set() {
    let mut n = N::new(7);
    let s = session(0, 1);
    let g = peers::group_of(&lease(s));
    n.gain(SESSIONS, g);
    n.register(s);
    let mut m = N::new(8);
    for (k, b) in &n.entries {
        m.follow(*k, b);
    }
    assert_eq!(m.known(), 1);
    m.gain(ORDERS, 0);
    let a = m.set(ORDERS, &peers::part(0), s, 1, true);
    assert_eq!(m.proposed(ORDERS, 0), 1, "known by the follower's apply");
    assert_ne!(m.said(a), Some(RETRY));
}

/// A lapse fed to a group with a row tied to the session makes the group
/// seal its remove at the step's end, though it takes no write: the feed
/// is a wake (DESIGN 2.5, "The removes").
#[test]
fn a_quiet_group_seals_its_removes_once_fed() {
    let mut n = N::new(7);
    n.gain(ORDERS, 0);
    let s = session(0, 1);
    let g = peers::group_of(&lease(s));
    n.gain(SESSIONS, g);
    n.register(s);
    let a = n.set(ORDERS, &peers::part(0), s, 1, true);
    n.commit(ORDERS, 0);
    assert_eq!(n.said(a), Some(DONE));
    assert_eq!(n.proposed(ORDERS, 0), 0);
    n.tick(2 + SESSION_MS + 10);
    // The lapse commits and applies in one step, whose end seals the
    // remove.
    n.ack(key_of(SESSIONS, g));
    assert_eq!(n.known(), 0, "the lapse applied");
    assert_eq!(n.expiries(ORDERS, 0), [Reason::Session], "the remove, sealed with no write");
}
