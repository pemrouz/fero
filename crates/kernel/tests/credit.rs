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
//! - P5, pick 11 (`admission-credits.3`): each answer to a write carries
//!   its group's grant, the most while the leader's uncommitted bytes are
//!   at most a quarter of Raft's cap, then down in a line to 1 at the cap,
//!   and back as the commit catches up; an answer to a bare mark carries none.
//!   Each is read when the judge answers a write `gap`, at once, so the
//!   bytes appended and not committed are the harness's to count. Red with
//!   the rule off: a grant not shrunk under load.

extern crate alloc;

mod common;

use common::peers::{self, framed, hello, part, Peers, Raft};
use flow::LinkId;
use kernel::{resource_id, LineCall, Node, NodeIn, NodeOpts, NodeOut, Tape, Threads};
use wire::answer::Member;
use wire::ask::{begin_ask, put_ask_mark, put_ask_write, AskHead, AskKind, Guard, NO_PATH};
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

fn opts(threads: Threads, consensus: kernel::Dials) -> NodeOpts<'static> {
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
        consensus,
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
    /// Each answer on `LINK`: its ask number, its code and its grant.
    said: Vec<(u64, u8, Option<u64>)>,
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
        T::dialed(threads, peers::DIALS)
    }

    /// As [`T::new`], with Raft's dials `consensus`.
    fn dialed(threads: Threads, consensus: kernel::Dials) -> T {
        let mut t = T::bare(threads, consensus);
        t.step(NodeIn::LinkUp { link: LINK, hello: &hello(Role::Client, [0; 16]) });
        t
    }

    /// A Node of `threads`, no link up.
    fn bare(threads: Threads, consensus: kernel::Dials) -> T {
        common::arm();
        T {
            node: Node::new(&opts(threads, consensus)),
            tape: Tape::new(&Header { epoch: 1, member: [1; 16] }, 1),
            out: NodeOut::default(),
            peers: Peers::new("shop", &MEMBERS, [1; 16], [7; 16]),
            frames: Vec::new(),
            said: Vec::new(),
            ask: 0,
        }
    }

    /// As [`T::new`] under `one`, `ORDERS` open and group 0 led by this copy.
    fn led() -> T {
        T::led_with(peers::DIALS)
    }

    /// As [`T::led`], with Raft's dials `consensus`.
    fn led_with(consensus: kernel::Dials) -> T {
        let mut t = T::dialed(Threads::One, consensus);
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
                for m in read.messages().filter(|m| m.verb == ANSWER) {
                    let (a, grant) = wire::answer::granted(m.flags, m.body, &mut wire::Keys::new()).unwrap();
                    self.said.push((a.ask, a.code, grant));
                }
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
        self.write_of(row, &Value::Int(1), 5, n, n - 1)
    }

    /// A write of `value` to `row`, number `n` of `stream` after `before`.
    fn write_of(&mut self, row: &str, value: &Value, stream: u64, n: u64, before: u64) -> Vec<u8> {
        let p = part(0);
        let mut v = Vec::new();
        put_value(&mut v, value);
        let rows = [Step::Text(&p), Step::Text(row)];
        self.ask_of(AskKind::Write, stream, n, before, |m| {
            put_ask_write(m, Type::Update, &rows, &[], None, Some(&v), Guard::None);
        })
    }

    /// An ask of `kind` to `ORDERS` under the next ask number, number `n`
    /// of `stream` after `before`, its items put by `items`.
    fn ask_of(&mut self, kind: AskKind, stream: u64, n: u64, before: u64, items: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
        let write = kind == AskKind::Write;
        let head = AskHead {
            ask: self.ask,
            kind,
            resource: resource_id("shop", ORDERS),
            check: None,
            stream,
            number: n,
            floor: 0,
            copy: 0,
            call_id: u64::from(write),
            time_left: 1000,
            before,
            stage: 0,
            path: NO_PATH,
            count: u64::from(write),
        };
        self.ask += 1;
        let mut m = Vec::new();
        let at = begin_ask(&mut m, &head);
        items(&mut m);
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
        let mut r = T::bare(threads, peers::DIALS);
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

/// Raft's cap on uncommitted bytes in P5's rows, and a grant's most.
const CAP: u64 = 64 << 10;

/// The grant pick 11 draws, worked out here: the most up to a quarter of
/// the cap, 1 at the cap and past it, a line between.
fn line(most: u64, used: u64) -> u64 {
    if used <= CAP / 4 {
        most
    } else if used >= CAP {
        1
    } else {
        1 + (most - 1) * (CAP - used) / (CAP - CAP / 4)
    }
}

impl T {
    /// The bytes of group 0's batches appended and not committed.
    fn uncommitted(&self) -> u64 {
        let key = peers::key_of(ORDERS, 0);
        self.peers.pending(key).map(|p| u64::try_from(p.2.len()).unwrap()).sum()
    }

    /// A write the judge answers `gap` at once, stream 9's number 2 with 1
    /// never written: its answer's grant.
    fn probe(&mut self) -> Option<u64> {
        let m = self.write_of("probe", &Value::Int(1), 9, 2, 1);
        self.send(&m);
        let &(_, code, grant) = self.said.last().expect("the probe's answer");
        assert_eq!(code, wire::code::GAP, "the probe is answered gap");
        grant
    }

    /// A bare mark of marked stream 9's number 2 with 1 never written,
    /// answered `gap` at once: its answer carries no grant, as a mark is
    /// not a write.
    fn mark_has_no_grant(&mut self) {
        let slot = wire::slot::slot_of(part(0).as_bytes(), wire::slot::SLOT_MASK);
        let mark = self.ask_of(AskKind::Write, 9 | 1 << 63, 2, 1, |m| put_ask_mark(m, slot));
        self.send(&mark);
        assert_eq!(self.said.last().map(|s| (s.1, s.2)), Some((wire::code::GAP, None)), "{:?}", self.said);
    }
}

/// P5 (`admission-credits.3`): at each uncommitted size the grant is the
/// line's, down to 1 and back up as the commit catches up, for a most of
/// 256, 512 and 1; an answer at commit carries one too, and a bare mark's none.
#[test]
fn the_grant_follows_the_uncommitted_bytes_down_to_1_and_back() {
    for most in [256, 512, 1] {
        let mut t = T::led_with(kernel::Dials { uncommitted: CAP, grant: most, ..peers::DIALS });
        assert_eq!(t.probe(), Some(most), "at rest");
        t.mark_has_no_grant();
        let mut seen = vec![most];
        // Rows of an eighth of the cap each: the grant falls past a quarter.
        for n in 1..=7 {
            let row = Value::Bytes(vec![7; usize::try_from(CAP / 8).unwrap()]);
            let m = t.write_of(&format!("big{n}"), &row, 5, n, n - 1);
            t.send(&m);
            let used = t.uncommitted();
            assert!(used >= n * CAP / 8, "{used} bytes appended and not committed");
            let g = t.probe().unwrap();
            assert_eq!(g, line(most, used), "most {most}, {used} bytes uncommitted");
            seen.push(g);
        }
        // Every write's answer at the commit carries one, as Raft counts
        // the bytes then: its own leave the count once their apply is
        // told, after the answers. The next answer has the most back.
        t.commit(ORDERS, 0);
        let done: Vec<Option<u64>> = t.said.iter().filter(|s| s.1 == wire::code::DONE).map(|s| s.2).collect();
        assert_eq!(done, [seen.last().copied(); 7], "the answers at the commit: {:?}", t.said);
        assert_eq!(t.probe(), Some(most), "after the commit");
        let falls = seen.windows(2).all(|w| w[1] <= w[0]);
        assert!(falls && (most == 1 || seen.last() < seen.first()), "most {most}: {seen:?}");
        // A single batch past the cap, appended alone: 1.
        let huge = Value::Bytes(vec![7; usize::try_from(CAP + 1024).unwrap()]);
        let m = t.write_of("huge", &huge, 5, 8, 7);
        t.send(&m);
        assert!(t.uncommitted() > CAP);
        assert_eq!(t.probe(), Some(1), "most {most}, past the cap");
        t.commit(ORDERS, 0);
        assert_eq!(t.probe(), Some(most), "most {most}, after the commit");
    }
}

/// P5's plant: with `admission-credits.3` off the grant is the most under
/// any load, a grant not shrunk.
#[cfg(feature = "switch")]
#[test]
fn p5_admission_credits_3_switched_off_bites() {
    rule::copy::bites("admission-credits.3", "the_grant_follows_the_uncommitted_bytes_down_to_1_and_back");
}
