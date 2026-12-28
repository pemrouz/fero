//! Credits and pacing, Node's half (spec/SURFACE.md 5.19), with no world:
//! a Node of a cluster of three that drives its own Raft, its peers'
//! messages written by the harness of `tests/common/peers.rs`, as
//! `tests/sessions.rs` does.
//!
//! - P3, pick 3: no frame to a client holds an `ANSWER` and a message of
//!   `flow`'s, and each answer goes before the `DELTA`s of its step. Red on
//!   the flush before pick 3, which put `flow`'s messages after Node's own
//!   answers in one frame, so a paused link would hold its answers too.
//! - P3, pick 4: forms 13 and 14 reach `flow`, under `one` and on a
//!   thread of `group`, each on the tape as it came, and a replay of the
//!   tape makes the same `flow` and the same tape.

extern crate alloc;

mod common;

use common::peers::{self, framed, hello, part, Peers, Raft};
use flow::LinkId;
use kernel::{resource_id, LineCall, Node, NodeIn, NodeOpts, NodeOut, Tape, Threads};
use wire::answer::Member;
use wire::ask::{begin_ask, put_ask_write, AskHead, AskKind, Guard, NO_PATH};
use wire::change::{Step, Type};
use wire::frame::{self, end_message, ANSWER, DELTA, END, SNAP};
use wire::link::Role;
use wire::tape::{self, Event, Hand, Header};
use wire::value::{put_value, Value};

/// The cluster: this server is number 0.
const MEMBERS: [Member<'static>; 3] = [
    Member { peer: 30, id: [1; 16], address: "me:1" },
    Member { peer: 10, id: [9; 16], address: "peer:2" },
    Member { peer: 20, id: [8; 16], address: "other:3" },
];

const ORDERS: &str = "orders";

/// The client link every row's asks come on.
const LINK: u32 = 1;

fn opts(threads: Threads) -> NodeOpts<'static> {
    NodeOpts {
        project: "shop",
        member: [1; 16],
        disk: [1; 16],
        seed: [7; 16],
        index_key: kernel::index::Key::FIXED,
        members: &MEMBERS,
        disks: &[],
        dials: flow::Dials::default(),
        fresh_ms: 20,
        session_ms: 1_500,
        election_ms: 10,
        consensus: peers::DIALS,
        threads,
        held: &[],
    }
}

/// A Node, its tape and its effects, the harness's peers, and the verbs of
/// each frame the last steps sent on `LINK`.
struct T {
    node: Node,
    tape: Tape,
    out: NodeOut,
    peers: Peers,
    frames: Vec<Vec<u8>>,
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
    /// A Node of `threads`, a client up on `LINK`.
    fn new(threads: Threads) -> T {
        let mut t = T::bare(threads);
        t.step(NodeIn::LinkUp { link: LINK, hello: &hello(Role::Client, [0; 16]) });
        t
    }

    /// A Node of `threads`, no link up.
    fn bare(threads: Threads) -> T {
        common::arm();
        T {
            node: Node::new(&opts(threads)),
            tape: Tape::new(&Header { epoch: 1, member: [1; 16] }, 1),
            out: NodeOut::default(),
            peers: Peers::new("shop", &MEMBERS, [1; 16], [7; 16]),
            frames: Vec::new(),
            ask: 0,
        }
    }

    /// As [`T::new`] under `one`, `ORDERS` open and group 0 led by this copy.
    fn led() -> T {
        let mut t = T::new(Threads::One);
        t.step(NodeIn::Line(LineCall::Open { name: ORDERS, options: &[8, 0] }));
        assert_eq!(t.out.line, 1);
        t.gain(ORDERS, 0);
        t
    }

    /// Steps on one input, and keeps the verbs of each frame on `LINK`.
    fn step(&mut self, i: NodeIn<'_>) {
        self.node.step(i, &mut self.tape, &mut self.out);
        self.peers.saw(&self.node, &self.out);
        assert_eq!(self.out.closed, [], "a row closes no link");
        for (link, f) in &self.out.frames {
            if *link == LINK {
                let read = frame::read(f, frame::CAP).unwrap();
                self.frames.push(read.messages().map(|m| m.verb).collect());
            }
        }
    }

    /// One frame of `messages` on `LINK`.
    fn send(&mut self, messages: &[u8]) {
        self.step(NodeIn::Frame { link: LINK, bytes: &framed(messages) });
    }

    /// The frames sent on `LINK` since the last call, each its verbs.
    fn sent(&mut self) -> Vec<Vec<u8>> {
        core::mem::take(&mut self.frames)
    }

    /// A write of 1 to `ORDERS`'s row `row` of group 0's partition, the
    /// `n`-th of stream 5, under the next ask number.
    fn write(&mut self, row: &str, n: u64) -> Vec<u8> {
        let head = AskHead {
            ask: self.ask,
            kind: AskKind::Write,
            resource: resource_id("shop", ORDERS),
            check: None,
            stream: 5,
            number: n,
            floor: 0,
            copy: 0,
            call_id: 1,
            time_left: 1000,
            before: n - 1,
            stage: 0,
            path: NO_PATH,
            count: 1,
        };
        self.ask += 1;
        let mut m = Vec::new();
        let at = begin_ask(&mut m, &head);
        let p = part(0);
        let mut v = Vec::new();
        put_value(&mut v, &Value::Int(1));
        put_ask_write(&mut m, Type::Update, &[Step::Text(&p), Step::Text(row)], &[], None, Some(&v), Guard::None);
        end_message(&mut m, at, 0).unwrap();
        m
    }
}

/// A whole resource's `SUB` in state mode, from now, of group 0.
fn sub(n: u64) -> Vec<u8> {
    let mut m = Vec::new();
    let id = resource_id("shop", ORDERS);
    wire::flow::put_sub(&mut m, n, &id, wire::flow::WHOLE, wire::flow::STATE, 0, &[], None).unwrap();
    m
}

/// Whether a verb is one of `flow`'s.
fn flows(verb: u8) -> bool {
    matches!(verb, SNAP | DELTA | END)
}

/// P3, pick 3: a client's frames each hold Node's answers or `flow`'s
/// messages, never both, and a step's answers go before its `DELTA`s, over
/// a picture, writes one a frame and several, and an `END`.
#[test]
fn no_client_frame_holds_an_answer_and_a_message_of_flow_s() {
    let mut t = T::led();
    t.send(&sub(1));
    assert_eq!(t.sent(), [vec![SNAP]], "the picture, empty, alone");
    let mut seen = 0;
    for (k, many) in [(1, 1), (2, 3), (5, 2)] {
        let asks: Vec<u8> = (k..k + many).flat_map(|n| t.write(&format!("r{n}"), n)).collect();
        t.send(&asks);
        t.commit(ORDERS, 0);
        let got = t.sent();
        for f in &got {
            assert!(f.iter().all(|&v| v == ANSWER) || f.iter().all(|&v| flows(v)), "a frame of both: {got:?}");
        }
        let answers = got.iter().flatten().filter(|&&v| v == ANSWER).count();
        assert_eq!(answers, usize::try_from(many).unwrap(), "every write answered: {got:?}");
        let first_delta = got.iter().position(|f| f.contains(&DELTA)).expect("the sub's delta");
        let last_answer = got.iter().rposition(|f| f.contains(&ANSWER)).unwrap();
        assert!(last_answer < first_delta, "an answer after a delta of its step: {got:?}");
        seen += 1;
    }
    let mut end = Vec::new();
    wire::flow::put_end(&mut end, 1, wire::code::END, None, None).unwrap();
    let mut both = t.write("r9", 7);
    both.extend(end);
    t.send(&both);
    t.commit(ORDERS, 0);
    assert_eq!(t.sent(), [vec![ANSWER]], "after the END, the answer alone");
    assert_eq!(seen, 3);
    t.tape_reads();
}

impl T {
    /// The tape reads whole.
    fn tape_reads(&self) {
        let read = tape::read(&self.tape.buf).unwrap_or_else(|r| panic!("the tape does not read: {r:?}"));
        assert_eq!(read.torn, 0);
    }

    fn paused(&self) -> bool {
        self.node.flow().paused(LinkId { no: LINK, local: false })
    }
}

/// P3, pick 4: forms 13 and 14 reach `flow` under `one` and on a thread
/// of `group`, a form 14 with none before it changes nothing, and each is
/// on the tape as it came. A replay of the tape's events steps a new Node
/// to the same `flow` at each event, and writes the same tape.
#[test]
fn forms_13_and_14_reach_flow_and_replay() {
    let forms =
        [Hand::Go { link: LINK }, Hand::Paused { link: LINK }, Hand::Paused { link: LINK }, Hand::Go { link: LINK }];
    for threads in [Threads::One, Threads::Group { thread: 1 }] {
        let mut t = T::new(threads);
        let mut states = Vec::new();
        for h in forms {
            t.step(NodeIn::Hand(h));
            states.push(t.paused());
        }
        assert_eq!(states, [false, true, true, false], "{threads:?}");
        t.tape_reads();
        let read = tape::read(&t.tape.buf).unwrap();
        let events: Vec<Event<'_>> = read.iter().filter(|e| !matches!(e, Event::Digest { .. })).collect();
        let hands: Vec<Hand<'_>> =
            events.iter().filter_map(|e| if let Event::Hand(h) = e { Some(*h) } else { None }).collect();
        assert_eq!(hands, forms, "{threads:?}: the forms on the tape");
        let mut r = T::bare(threads);
        let mut again = Vec::new();
        for e in &events {
            match *e {
                Event::LinkUp { link, hello } => r.step(NodeIn::LinkUp { link, hello }),
                Event::Hand(h) => {
                    r.step(NodeIn::Hand(h));
                    again.push(r.paused());
                }
                ref other => panic!("an event this row does not make: {other:?}"),
            }
        }
        assert_eq!(again, states, "{threads:?}: the replay's flow");
        assert_eq!(r.tape.buf, t.tape.buf, "{threads:?}: the replay's tape");
    }
}
