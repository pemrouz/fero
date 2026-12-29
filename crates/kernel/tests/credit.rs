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
//! - P4, pick 5, Node's half: a subscription that the ring skipped past on
//!   a paused link takes a fresh picture at form 14. Red on Node passing
//!   over the effects of form 14.
//! - P5, pick 11 (`admission-credits.3`): each answer to a write carries
//!   its group's grant, the most while the leader's uncommitted bytes are
//!   at most a quarter of Raft's cap, then down in a line to 1 at the cap,
//!   and back as the commit catches up; an answer to a bare mark carries none.
//!   Each is read when the judge answers a write `gap`, at once, so the
//!   bytes appended and not committed are the harness's to count. Red with
//!   the rule off: a grant not shrunk under load.
//! - Which answers carry a grant, each read from the answer's flags and
//!   field 14: a relayed answer the leader's; a call's, an own ask's on the
//!   local link and one from a copy that no longer leads, none; and each
//!   answer its own group's, of two groups in one step. Red on: the relay
//!   passing none; a call tagged as a write; the local link given one; a
//!   copy that does not lead giving one; one group's grant read for both.
//! - The line itself (`kernel::grant_line`), at its edges and against the
//!   line as first worked out. Red on the quarter moved by a byte.

extern crate alloc;

mod common;

use common::peers::{self, framed, hello, part, Peers, Raft};
use flow::LinkId;
use kernel::{name_hash, LineCall, Node, NodeIn, NodeOpts, NodeOut, Tape, Threads};
use wire::answer::Member;
use wire::ask::{begin_ask, put_ask_mark, put_ask_write, AskHead, AskKind, Guard, NO_PATH};
use wire::change::{Step, Type};
use wire::frame::{self, end_message, ANSWER, ASK, DELTA, END, SNAP};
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

/// `orders`, founded in an earlier life, so it opens at once (spec/HEAL.md
/// 2.3, "Wired in Node and `io`"), its id the name's hash.
const KNOWN: &[kernel::Known<'static>] = &[kernel::Known::kept(ORDERS, name_hash("shop", ORDERS))];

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
        ids: KNOWN,
        one_box: true,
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
    /// Each ask Node sent on another link: the link and its ask number.
    asked: Vec<(u32, u64)>,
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
        T::of(&opts(threads, consensus))
    }

    /// A Node of `o`, no link up.
    fn of(o: &NodeOpts<'_>) -> T {
        common::arm();
        T {
            node: Node::new(o),
            tape: Tape::new(&Header { epoch: 1, member: [1; 16] }, 1),
            out: NodeOut::default(),
            peers: Peers::new("shop", &MEMBERS, [1; 16], [7; 16]),
            frames: Vec::new(),
            said: Vec::new(),
            asked: Vec::new(),
            ask: 0,
        }
    }

    /// As [`T::new`] under `one`, `ORDERS` open and group 0 led by this copy.
    fn led() -> T {
        T::led_with(peers::DIALS)
    }

    /// As [`T::led`], with Raft's dials `consensus`.
    fn led_with(consensus: kernel::Dials) -> T {
        T::led_of(&opts(Threads::One, consensus))
    }

    /// As [`T::led`], a Node of `o`.
    fn led_of(o: &NodeOpts<'_>) -> T {
        let mut t = T::of(o);
        t.step(NodeIn::LinkUp { link: LINK, hello: &hello(Role::Client, [0; 16]) });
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
            let read = frame::read(f, frame::CAP).unwrap();
            if *link == LINK {
                self.frames.push(read.messages().map(|m| m.verb).collect());
                for m in read.messages().filter(|m| m.verb == ANSWER) {
                    let (a, grant) = wire::answer::granted(m.flags, m.body, &mut wire::Keys::new()).unwrap();
                    self.said.push((a.ask, a.code, grant));
                }
            }
            for m in read.messages().filter(|m| m.verb == ASK) {
                self.asked.push((*link, wire::ask::ask(m.flags, m.body, &mut wire::Keys::new()).unwrap().ask));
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
        self.write_in(0, row, value, stream, n, before)
    }

    /// As [`T::write_of`], to a row of group `g`'s partition.
    fn write_in(&mut self, g: u16, row: &str, value: &Value, stream: u64, n: u64, before: u64) -> Vec<u8> {
        let p = part(g);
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
            resource: name_hash("shop", ORDERS),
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
    let id = name_hash("shop", ORDERS);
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

/// P4, pick 5, Node's half: a paused link's subscription that the ring
/// skipped past takes a fresh picture at form 14, its newest state in a
/// `SNAP`, and nothing goes on the link while it is paused. Red on Node
/// passing over the effects of form 14, so the picture never comes.
#[test]
fn a_skipped_subscription_takes_its_picture_at_form_14() {
    let mut t = T::led_of(&NodeOpts {
        dials: flow::Dials { ring_cap: 1, ..flow::Dials::default() },
        ..opts(Threads::One, peers::DIALS)
    });
    t.send(&sub(1));
    let w = t.write("r1", 1);
    t.send(&w);
    t.commit(ORDERS, 0);
    assert!(t.sent().iter().flatten().any(|&v| v == DELTA), "the first write's delta");
    t.step(NodeIn::Hand(Hand::Paused { link: LINK }));
    for n in 2..5 {
        let w = t.write(&format!("r{n}"), n);
        t.send(&w);
        t.commit(ORDERS, 0);
    }
    let paused: Vec<u8> = t.sent().into_iter().flatten().collect();
    assert!(paused.iter().all(|&v| v == ANSWER), "only answers while paused: {paused:?}");
    t.step(NodeIn::Hand(Hand::Go { link: LINK }));
    let snaps = t.sent().into_iter().flatten().filter(|&v| v == SNAP).count();
    assert!(snaps > 0, "the fresh picture at form 14");
    t.tape_reads();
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

/// The line alone (`kernel::grant_line`) at its edges: a most of 256, 512,
/// 1 and 0 under a 16 MiB cap, at the quarter and a byte past it, at the
/// cap, a byte short of it and past it; a cap of 0, which is none; and
/// `u64::MAX` as the most, the cap and the bytes. Then, at every size of
/// each cap up to 64 bytes, the line as it was first worked out: 1 plus
/// the most less one's share of the cap's room left. Red on the quarter
/// moved by a byte either way.
#[test]
fn the_line_at_its_edges() {
    use kernel::grant_line as line;
    const M: u64 = u64::MAX;
    let cap: u64 = 16 << 20;
    let (q, half) = (cap / 4, (cap - cap / 4) / 2);
    let rows = [
        (256, 0, 256),
        (256, q, 256),
        (256, q + 1, 255),
        (256, q + half, 128),
        (256, cap - 1, 1),
        (256, cap, 1),
        (256, cap + 1, 1),
        (256, M, 1),
        (512, q, 512),
        (512, q + 1, 511),
        (512, q + half, 256),
        (512, cap, 1),
        (1, 0, 1),
        (1, q + 1, 1),
        (1, cap, 1),
        (0, 0, 1),
        (0, cap, 1),
    ];
    for (most, used, want) in rows {
        assert_eq!(line(most, cap, used), want, "most {most}, {used} bytes of {cap}");
    }
    for used in [0, 1, cap, M] {
        assert_eq!(line(256, 0, used), 256, "{used} bytes under no cap");
    }
    assert_eq!(line(M, M, M / 4), M);
    assert_eq!(line(M, M, M / 4 + 1), M - 2);
    assert_eq!(line(M, M, M / 2), 12_297_829_382_473_034_410);
    assert_eq!(line(M, M, M), 1);
    assert_eq!(line(256, M, M / 4 + 1), 255);
    for cap in 1..=64u64 {
        let (q, span) = (cap / 4, cap - cap / 4);
        for most in [1, 2, 3, 256, 512] {
            for used in 0..=cap + 2 {
                let first = 1 + (most - 1) * (span - (used.clamp(q, cap) - q)) / span;
                assert_eq!(line(most, cap, used), first, "most {most}, {used} bytes of {cap}");
            }
        }
    }
}

/// What the frame of a write's grant puts on its answers (spec/SURFACE.md
/// 5.19 picks 7 and 11): the answers that carry one, and those that carry
/// none, each read from the answer's flags and field 14.
impl T {
    /// As [`T::new`] under `one`, `ORDERS` open, group 0 led by server 1,
    /// as its heartbeat says, on the harness's member link.
    fn followed() -> T {
        let mut t = T::dialed(Threads::One, peers::DIALS);
        t.step(NodeIn::Line(LineCall::Open { name: ORDERS, options: &[8, 0] }));
        t.heartbeat(peers::key_of(ORDERS, 0), 1, 1);
        t
    }

    /// The answer of ask `ask` on `LINK`: its code and its grant.
    fn said_to(&self, ask: u64) -> (u8, Option<u64>) {
        let s = self.said.iter().rev().find(|s| s.0 == ask).unwrap_or_else(|| panic!("no answer to {ask}"));
        (s.1, s.2)
    }

    /// A call of method `m` to `ORDERS`'s row `r` of group 0, number `n`
    /// of stream 9 after `n - 1`, under the next ask number.
    fn call(&mut self, n: u64) -> Vec<u8> {
        let p = part(0);
        let mut path = Vec::new();
        wire::change::put_key(&mut path, &[Step::Text(&p), Step::Text("r")], &[]);
        let head = AskHead {
            ask: self.ask,
            kind: AskKind::Call,
            resource: name_hash("shop", ORDERS),
            check: None,
            stream: 9,
            number: n,
            floor: 0,
            copy: 0,
            call_id: 1,
            time_left: 1000,
            before: n - 1,
            stage: 0,
            path: &path,
            count: 0,
        };
        self.ask += 1;
        let mut m = Vec::new();
        let at = begin_ask(&mut m, &head);
        let mut v = Vec::new();
        put_value(&mut v, &Value::Int(7));
        wire::ask::put_call(&mut m, "m", &v);
        end_message(&mut m, at, 0).unwrap();
        m
    }

    /// A take's kind 9 items: each the flags and the grant of its `ANSWER`.
    fn own_answers(&mut self) -> Vec<(u8, Option<u64>)> {
        let mut buf = vec![0; 1 << 16];
        self.step(NodeIn::Line(LineCall::Take(&mut buf)));
        buf.truncate(usize::try_from(self.out.line).unwrap());
        let mut out = Vec::new();
        let mut b = &buf[..];
        while !b.is_empty() {
            let len = usize::try_from(u32::from_le_bytes(b[1..5].try_into().unwrap())).unwrap();
            if b[0] == 9 {
                let mut r = wire::Reader::new(&b[5..5 + len]);
                r.u32().unwrap();
                r.varint().unwrap();
                r.varint().unwrap();
                let m = r.message().unwrap();
                let (_, grant) = wire::answer::granted(m.flags, m.body, &mut wire::Keys::new()).unwrap();
                out.push((m.flags, grant));
            }
            b = &b[5 + len..];
        }
        out
    }
}

/// A follower forwards a client's write to its leader, and the answer the
/// leader sends back carries the leader's grant, which goes on to the
/// client with it (`admission-credits.3`).
#[test]
fn a_relayed_answer_carries_the_leader_s_grant() {
    let mut t = T::followed();
    let m = t.write("r1", 1);
    t.send(&m);
    let &(link, n) = t.asked.last().expect("the write is forwarded");
    assert_eq!(link, peers::LINK + 1, "on the leader's member link");
    let a = wire::answer::Answer {
        ask: n,
        stage: 0,
        code: wire::code::DONE,
        version: Some(wire::Version::new(0, 3).unwrap()),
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
    let mut back = Vec::new();
    wire::answer::put_granted(&mut back, &a, Some(&wire::answer::Grant::new(7))).unwrap();
    t.by_peer(1, &back);
    assert_eq!(t.said_to(0), (wire::code::DONE, Some(7)));
}

/// A call's answer carries no grant: a call is not a write, and the client
/// keeps none of its calls against one (5.19 pick 8).
#[test]
fn a_call_s_answer_carries_no_grant() {
    let mut t = T::led();
    let c = t.call(2);
    t.send(&c);
    assert_eq!(t.said_to(0), (wire::code::GAP, None), "{:?}", t.said);
}

/// An own ask's answer, up on the local link as a kind 9 item, carries no
/// grant: the server's line has no limit.
#[test]
fn an_answer_on_the_local_link_carries_no_grant() {
    let mut t = T::led();
    let w = t.write("r1", 1);
    let entry = [&0u32.to_le_bytes()[..], &w].concat();
    t.step(NodeIn::Line(LineCall::HandIn(&entry)));
    t.commit(ORDERS, 0);
    let own = t.own_answers();
    assert_eq!(own.len(), 1, "the own write's answer");
    assert_eq!(own[0].0 & wire::answer::HAS_GRANT, 0, "no field 14: {own:?}");
}

/// A copy that does not lead hands no grant: a leader that loses its lead
/// with a write pending answers it `unknown`, with none.
#[test]
fn an_answer_from_a_copy_that_no_longer_leads_carries_no_grant() {
    let mut t = T::led();
    let w = t.write("r1", 1);
    t.send(&w);
    assert!(t.said.is_empty(), "the write waits for its commit");
    t.unseat(peers::key_of(ORDERS, 0));
    assert_eq!(t.said_to(0), (wire::code::UNKNOWN, None), "{:?}", t.said);
}

/// Each group's answers carry its own group's grant, in one step: two
/// writes answered at once, and two groups' writes answered at one commit,
/// group 0's loaded past the quarter and group 1's at rest.
#[test]
fn each_answer_carries_its_own_group_s_grant() {
    let most = 256;
    let mut t = T::led_with(kernel::Dials { uncommitted: CAP, grant: most, ..peers::DIALS });
    t.gain(ORDERS, 1);
    for n in 1..=3 {
        let row = Value::Bytes(vec![7; usize::try_from(CAP / 8).unwrap()]);
        let m = t.write_of(&format!("big{n}"), &row, 5, n, n - 1);
        t.send(&m);
    }
    let low = line(most, t.uncommitted());
    assert!(low < most);
    let ask = t.ask;
    let mut both = t.write_in(0, "probe", &Value::Int(1), 9, 2, 1);
    both.extend(t.write_in(1, "probe", &Value::Int(1), 9, 2, 1));
    t.send(&both);
    assert_eq!([t.said_to(ask), t.said_to(ask + 1)], [(wire::code::GAP, Some(low)), (wire::code::GAP, Some(most))]);
    let one = t.write_in(1, "r1", &Value::Int(1), 5, 1, 0);
    t.send(&one);
    let mut acks = Vec::new();
    for g in [0, 1] {
        let key = peers::key_of(ORDERS, g);
        let p = t.peers.helper();
        let (from, me) = (t.peers.id(p), t.peers.me_id());
        let (index, _) = t.peers.last(key);
        let term = t.view(key).term;
        acks.extend(peers::appended(key, (from, me, term), index, wire::raft::Kind::Entries, None));
    }
    t.durable();
    t.by_peer(t.peers.helper(), &acks);
    let done: Vec<Option<u64>> = (0..3).chain([ask + 2]).map(|a| t.said_to(a)).map(|s| s.1).collect();
    assert_eq!(done, [Some(low), Some(low), Some(low), Some(most)], "{:?}", t.said);
}
