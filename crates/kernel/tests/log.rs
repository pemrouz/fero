//! The log over a link, Node's half (spec/LOG.md, L4), with no world: a
//! Node of a cluster of three that drives its own Raft, its peers'
//! messages written by the harness of `tests/common/peers.rs`, as
//! `tests/credit.rs` does.
//!
//! - Pick 5: link 0 is the local link, and `io` numbers every other link
//!   from 1, so a read of the log (kind 21) is its link's by its number.
//!   One that names a remote link is not link 0's reader's, though it names
//!   the same sub: Node passes it over, the local reader's feed as it was,
//!   and link 0's own read then feeds it. Each read is on the tape as it
//!   came, and a replay of the tape steps a new Node to the same feeds and
//!   writes the same tape. Red on a remote link read as link 0.
//! - Pick 8: a sub's own `CREDIT` goes to the thread that holds the sub
//!   (the hub's map, `kernel::hub::Router`); a link's, one of a number no
//!   sub holds on its link, and one after its sub's `END`, to the front. A
//!   frame that holds a sub's `CREDIT` is taken whole under `one`, and on
//!   the sub's thread of `group` in part, with the `SUB` beside it; the
//!   link stays up, the frame is on the tape as it came, and a replay
//!   writes the same tape. Red with `subscribe.34` off: the sub's own goes
//!   to the front, where no count of it is kept.
//!
//! - Pick 5, a remote reader: a log reader on link 1 (selector 4) below
//!   the ring is fed under its own link, its feed of its own beside link
//!   0's reader of the same number; its reads reach `flow` as link 1's and
//!   go out as its `DELTA`s, link 0's feed as it was, and a replay gives
//!   the same feeds and tape. Red with Node looking up link 0's feed for a
//!   remote link.
//! - Pick 5, a time: a whole resource's reader from a time is fed from the
//!   first batch stamped after it, whichever entry its last probe asked.
//!   Red with a feed fed to its end taken on for the next ask.

extern crate alloc;

mod common;

use alloc::collections::BTreeMap;

use common::peers::{self, framed, hello, key_of, part, Peers, Raft};
use common::IN_GROUPS;
use kernel::flow::Ask;
use kernel::hub::{Routed, Router, FRONT};
use kernel::{name_hash, Feed, LineCall, LogRead, Node, NodeIn, NodeOpts, NodeOut, RowBody, Tape, Threads};
#[cfg(feature = "switch")]
use rule::copy::bites_saying;
use wire::answer::Member;
use wire::ask::{begin_ask, put_ask_write, AskHead, AskKind, Guard, NO_PATH};
use wire::change::{Step, Type};
use wire::frame::{self, end_message, CREDIT, DELTA, END, MESSAGE_HEAD, SUB};
use wire::link::Role;
use wire::tape::{self, Event, Header};
use wire::value::{put_value, Value};
use wire::Version;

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

/// The client link, a remote link as `io` numbers one: from 1.
const LINK: u32 = 1;

/// The local link, call 3's.
const LOCAL: u32 = 0;

fn opts(threads: Threads, ring_cap: u64) -> NodeOpts<'static> {
    NodeOpts {
        project: "shop",
        member: [1; 16],
        disk: [1; 16],
        seed: [7; 16],
        index_key: kernel::index::Key::FIXED,
        members: &MEMBERS,
        disks: &[],
        dials: flow::Dials { ring_cap, ..flow::Dials::default() },
        fresh_ms: 20,
        session_ms: 1_500,
        election_ms: 10,
        consensus: peers::DIALS,
        threads,
        ids: KNOWN,
        one_box: true,
    }
}

/// A Node, its tape and its effects, and the harness's peers.
struct T {
    node: Node,
    tape: Tape,
    out: NodeOut,
    peers: Peers,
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
    /// A Node of `o`, no link up.
    fn of(o: &NodeOpts<'_>) -> T {
        common::arm();
        T {
            node: Node::new(o),
            tape: Tape::new(&Header { epoch: 1, member: [1; 16] }, 1),
            out: NodeOut::default(),
            peers: Peers::new("shop", &MEMBERS, [1; 16], [7; 16]),
            ask: 0,
        }
    }

    /// A Node of `o`, a client up on `LINK`.
    fn up(o: &NodeOpts<'_>) -> T {
        let mut t = T::of(o);
        t.step(NodeIn::LinkUp { link: LINK, hello: &hello(Role::Client, [0; 16]) });
        t
    }

    /// Steps on one input; no step closes a link.
    fn step(&mut self, i: NodeIn<'_>) {
        self.node.step(i, &mut self.tape, &mut self.out);
        self.peers.saw(&self.node, &self.out);
        assert_eq!(self.out.closed, [], "a row closes no link");
    }

    /// A write of 1 to row `row` of group 0's partition, the `n`-th of
    /// stream 5, sent on `LINK` and committed.
    fn write(&mut self, row: &str, n: u64) {
        let p = part(0);
        let mut v = Vec::new();
        put_value(&mut v, &Value::Int(1));
        let rows = [Step::Text(&p), Step::Text(row)];
        let head = AskHead {
            ask: self.ask,
            kind: AskKind::Write,
            resource: name_hash("shop", ORDERS),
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
        put_ask_write(&mut m, Type::Update, &rows, &[], None, Some(&v), Guard::None);
        end_message(&mut m, at, 0).unwrap();
        self.step(NodeIn::Frame { link: LINK, bytes: &framed(&m) });
        self.commit(ORDERS, 0);
    }

    /// Group 0's committed batches in the journal, each its index, its
    /// batch and its row's chain number.
    fn batches(&self) -> Vec<(u64, Vec<u8>, u64)> {
        let key = key_of(ORDERS, 0);
        let entry = |r: &kernel::Row| match &r.body {
            RowBody::Entry { index, batch, .. } if (r.group.resource, r.group.group) == key && !batch.is_empty() => {
                Some((*index, batch.clone(), r.chain))
            }
            _ => None,
        };
        self.peers.journal.values().filter_map(entry).collect()
    }

    fn feeds(&self) -> Vec<Feed> {
        self.node.feeds().copied().collect()
    }

    /// The tape's events, its digests left out.
    fn events(&self) -> Vec<Event<'_>> {
        let read = tape::read(&self.tape.buf).unwrap_or_else(|r| panic!("the tape does not read: {r:?}"));
        assert_eq!(read.torn, 0);
        read.iter().filter(|e| !matches!(e, Event::Digest { .. })).collect()
    }
}

/// A whole resource's `SUB` of `ORDERS`'s group `g`, its head kept: in log
/// mode from `cursor`, else in state mode from now.
fn sub_msg(n: u64, g: u16, log: bool, cursor: &[(u16, u64)]) -> Vec<u8> {
    let cursor: Vec<(u16, Version)> = cursor.iter().map(|&(s, q)| (s, Version::new(0, q).unwrap())).collect();
    let (id, mode) = (name_hash("shop", ORDERS), if log { wire::flow::LOG } else { wire::flow::STATE });
    let mut m = Vec::new();
    wire::flow::put_sub(&mut m, n, &id, wire::flow::WHOLE, mode, g, &cursor, None).unwrap();
    m
}

/// A `CREDIT` of sub `sub`, 0 the link's, its head kept.
fn credit_msg(sub: u64, bytes: u64) -> Vec<u8> {
    let mut m = Vec::new();
    wire::flow::put_credit(&mut m, sub, bytes).unwrap();
    m
}

/// A message's body: its head cut.
fn body(m: &[u8]) -> &[u8] {
    &m[usize::try_from(MESSAGE_HEAD).unwrap()..]
}

/// Feeds `t`'s tape to a new Node of `o`, each input as the tape holds it,
/// a log's entry by its chain number from `rows`. The replay's tape is the
/// same bytes at every step. The feeds after each read of the log.
fn replay(t: &T, o: &NodeOpts<'_>, rows: &BTreeMap<u64, Vec<u8>>) -> Vec<Vec<Feed>> {
    let mut r = T::of(o);
    let mut feeds = Vec::new();
    for e in t.events() {
        let mut cut = Vec::new();
        let i = match e {
            Event::Tick { steady_ns, wall_ms } => NodeIn::Tick { steady_ns, wall_ms },
            Event::Fsync { durable } => NodeIn::Durable { chain: durable },
            Event::LinkUp { link, hello } => NodeIn::LinkUp { link, hello },
            Event::Frame { link, frame } => NodeIn::Frame { link, bytes: frame },
            Event::Part { link, list, of, part } => NodeIn::Taken { link, list, of, part },
            Event::Open { name, options } => NodeIn::Line(LineCall::Open { name, options }),
            Event::Sub { link, message } => NodeIn::Line(LineCall::Sub { link, message }),
            Event::LogFrom { link, sub, first, cut: c } => {
                cut.extend(tape::cut(c));
                NodeIn::Log { link, sub, read: LogRead::From { first, cut: &cut } }
            }
            Event::Past { link, sub, index, entry } => {
                let batch = if entry.count == 0 { &[][..] } else { &rows[&entry.first][..] };
                NodeIn::Log { link, sub, read: LogRead::Past { index, batch, chain: entry.first } }
            }
            e => panic!("an event this row does not make: {e:?}"),
        };
        let log = matches!(i, NodeIn::Log { .. });
        r.node.step(i, &mut r.tape, &mut r.out);
        let got = &r.tape.buf[..];
        assert_eq!(t.tape.buf.get(..got.len()), Some(got), "the replay parts from the tape at {e:?}");
        if log {
            feeds.push(r.feeds());
        }
    }
    assert_eq!(r.tape.buf, t.tape.buf, "the replay's tape");
    feeds
}

/// Pick 5: a local reader below the ring, sub 3 on link 0, is fed only by
/// link 0's reads. A read of the log for sub 3 of remote link 1, where
/// start and entry, is passed over: the local reader's feed is as it was,
/// and `flow` faults on nothing. Then link 0's own read feeds it. Each
/// read is on the tape under its own link, and a replay of the tape gives
/// the same feeds at each read and the same tape. Red on a remote link
/// read as link 0, which feeds the local reader with link 1's reads.
#[test]
fn a_remote_link_s_log_read_is_not_link_0_s() {
    let o = opts(Threads::One, 1);
    let mut t = T::up(&o);
    t.step(NodeIn::Line(LineCall::Open { name: ORDERS, options: IN_GROUPS }));
    assert_eq!(t.out.line, 1);
    t.gain(ORDERS, 0);
    for n in 1..4 {
        t.write(&format!("r{n}"), n);
    }
    let b = t.batches();
    assert_eq!(b.iter().map(|b| b.0).collect::<Vec<_>>(), [2, 3, 4], "three batches, from index 2");
    let s = wire::slot::slot_of(part(0).as_bytes(), 4095);
    t.step(NodeIn::Line(LineCall::Sub { link: LOCAL, message: &sub_msg(3, 0, true, &[(s, 0)]) }));
    let owed = Feed { link: LOCAL, sub: 3, resource: 1, group: 0, to: 4, next: None, owed: true, ask: Ask::From(0) };
    assert_eq!(t.feeds(), [owed], "the local reader below the ring");
    let mut feeds = Vec::new();
    let remote = [LogRead::From { first: 2, cut: &[] }, LogRead::Past { index: 2, batch: &b[0].1, chain: b[0].2 }];
    for read in remote {
        t.step(NodeIn::Log { link: LINK, sub: 3, read });
        assert_eq!(t.feeds(), [owed], "a remote link's read is not link 0's: {read:?}");
        feeds.push(t.feeds());
    }
    assert_eq!(t.node.faults(), [], "nothing reached flow");
    t.step(NodeIn::Log { link: LOCAL, sub: 3, read: LogRead::From { first: 2, cut: &[] } });
    let fed = Feed { next: Some(2), owed: false, ..owed };
    assert_eq!(t.feeds(), [fed], "link 0's own read feeds it");
    feeds.push(t.feeds());
    let reads: Vec<(u32, u64)> = t
        .events()
        .iter()
        .filter_map(|e| match *e {
            Event::LogFrom { link, sub, .. } | Event::Past { link, sub, .. } => Some((link, sub)),
            _ => None,
        })
        .collect();
    assert_eq!(reads, [(LINK, 3), (LINK, 3), (LOCAL, 3)], "each read on the tape under its own link");
    let rows: BTreeMap<u64, Vec<u8>> = b.iter().map(|(_, batch, chain)| (*chain, batch.clone())).collect();
    assert_eq!(replay(&t, &o, &rows), feeds, "the replay's feeds");
}

/// A log reader's `SUB` of `ORDERS`'s group 0 on a link (selector 4), its
/// head kept: on partition `p`, from the earliest, no end.
fn reader_msg(n: u64, p: &str) -> Vec<u8> {
    let mut m = Vec::new();
    let (rows, start) = ([Step::Text(p)], wire::flow::Start::Earliest);
    wire::flow::put_log_read(
        &mut m,
        n,
        &name_hash("shop", ORDERS),
        0,
        wire::flow::At::Slots(&[]),
        (&rows, &[]),
        start,
        wire::flow::Until::Never,
    )
    .unwrap();
    m
}

/// The last step's `DELTA`s for `sub` on `link`, each its slots touched,
/// at their sequences, and its count of records.
fn deltas(t: &T, link: u32, sub: u64) -> Vec<(Vec<u64>, u64)> {
    let mut keys = wire::value::Keys::new();
    let mut out = Vec::new();
    for (_, f) in t.out.frames.iter().filter(|(l, _)| *l == link) {
        for m in frame::read(f, frame::CAP).unwrap().messages().filter(|m| m.verb == DELTA) {
            let d = wire::flow::delta(m.flags, m.body, &mut keys).unwrap();
            if d.sub == sub {
                let records = d.runs.map(|r| r.count).sum();
                out.push((d.touched.map(|(_, v)| v.seq()).collect(), records));
            }
        }
    }
    out
}

/// Pick 5, a remote reader: sub 3 on link 1 reads the log from the
/// earliest, below the ring, and sub 3 on link 0 too. Node keeps a feed
/// for each, under its own link. Link 1's reads, its start and each entry
/// below the ring, reach `flow` as link 1's: each entry goes out on link 1
/// in sub 3's `DELTA`s, the last with the ring's batch, and link 1's feed
/// ends once all are fed; link 0's feed is as it was. A replay of the tape gives the
/// same feeds at each read and the same tape. Red with Node looking up
/// link 0's feed for a remote link.
#[test]
fn a_remote_reader_s_reads_reach_flow_under_its_own_link() {
    let o = opts(Threads::One, 1);
    let mut t = T::up(&o);
    t.step(NodeIn::Line(LineCall::Open { name: ORDERS, options: IN_GROUPS }));
    t.gain(ORDERS, 0);
    for n in 1..4 {
        t.write(&format!("r{n}"), n);
    }
    let b = t.batches();
    let s = wire::slot::slot_of(part(0).as_bytes(), 4095);
    t.step(NodeIn::Line(LineCall::Sub { link: LOCAL, message: &sub_msg(3, 0, true, &[(s, 0)]) }));
    t.step(NodeIn::Frame { link: LINK, bytes: &framed(&reader_msg(3, &part(0))) });
    let local = Feed { link: LOCAL, sub: 3, resource: 1, group: 0, to: 4, next: None, owed: true, ask: Ask::From(0) };
    let remote = Feed { link: LINK, ..local };
    assert_eq!(t.feeds(), [local, remote], "a feed of its own for each, under its own link");
    let mut feeds = Vec::new();
    let mut sent = Vec::new();
    let reads = [
        LogRead::From { first: 2, cut: &[] },
        LogRead::Past { index: 2, batch: &b[0].1, chain: b[0].2 },
        LogRead::Past { index: 3, batch: &b[1].1, chain: b[1].2 },
    ];
    for read in reads {
        t.step(NodeIn::Log { link: LINK, sub: 3, read });
        feeds.push(t.feeds());
        sent.extend(deltas(&t, LINK, 3));
    }
    assert_eq!(t.node.faults(), [], "no fault");
    assert_eq!(t.feeds(), [local], "link 1's feed fed to its end, link 0's as it was");
    // The last entry below the ring and the ring's own go in one `DELTA`,
    // the slot at its last sequence.
    assert_eq!(sent, [(vec![1], 1), (vec![3], 2)], "each entry, then the ring's, sub 3's DELTAs on link 1");
    let rows: BTreeMap<u64, Vec<u8>> = b.iter().map(|(_, batch, chain)| (*chain, batch.clone())).collect();
    assert_eq!(replay(&t, &o, &rows), feeds, "the replay's feeds");
}

/// Pick 5, a time: six batches, five of them below the ring, and a reader
/// of the whole resource from just before each, one after another. The
/// halving search may find its start at the index its last probe asked, and
/// the start's feed is a new one all the same: every reader is fed each
/// batch from its start, once, and none ends. The reads are given as `io`
/// gives them: from the feed's next index, else the one it asks from. Red
/// with the probe's feed, fed to its end, taken on by the start's ask.
#[test]
fn a_reader_from_a_time_is_fed_from_the_batch_it_finds() {
    let mut t = T::up(&opts(Threads::One, 1));
    t.step(NodeIn::Line(LineCall::Open { name: ORDERS, options: IN_GROUPS }));
    t.gain(ORDERS, 0);
    for n in 1..7 {
        t.tick(10 * n);
        t.write(&format!("r{n}"), n);
    }
    let log: BTreeMap<u64, (Vec<u8>, u64)> = t.batches().into_iter().map(|(i, b, chain)| (i, (b, chain))).collect();
    let mut had = [0; 6];
    for (n, fed) in (1u64..).zip(&mut had) {
        let mut m = Vec::new();
        let start = wire::flow::Start::Time(1_700_000_000_000 + 10 * n - 1);
        let (id, none) = (name_hash("shop", ORDERS), wire::flow::At::Slots(&[][..]));
        wire::flow::put_log_read(&mut m, n, &id, 0, none, (&[], &[]), start, wire::flow::Until::Never).unwrap();
        t.step(NodeIn::Frame { link: LINK, bytes: &framed(&m) });
        while let Some(f) = t.feeds().first().copied() {
            let Ask::From(from) = f.ask else { panic!("a time is searched for by index: {f:?}") };
            let first = f.next.unwrap_or(from).max(1);
            if f.owed {
                t.step(NodeIn::Log { link: LINK, sub: n, read: LogRead::From { first, cut: &[] } });
                *fed += deltas(&t, LINK, n).iter().map(|d| d.1).sum::<u64>();
            }
            for index in first..f.to {
                let (batch, chain) = log.get(&index).cloned().unwrap_or_default();
                t.step(NodeIn::Log { link: LINK, sub: n, read: LogRead::Past { index, batch: &batch, chain } });
                *fed += deltas(&t, LINK, n).iter().map(|d| d.1).sum::<u64>();
            }
        }
    }
    assert_eq!(had, [6, 5, 4, 3, 2, 1], "each reader is fed the batch its time is just before, and each after it");
    assert_eq!(t.node.faults(), [], "no fault");
}

/// Pick 8, the hub's map: a sub's own `CREDIT` goes to the thread that
/// holds the sub, by its link and number. A link's (sub 0) goes to the
/// front, though a `SUB` took the number 0; so do one of a number no sub
/// holds, one of another link's sub, and one after its sub's `END`. Red
/// with `subscribe.34` off, every one to the front.
#[test]
fn a_sub_s_credit_goes_to_its_thread() {
    common::arm();
    let mut r = Router::new();
    r.open(1, name_hash("shop", ORDERS), ORDERS, [3, 4]);
    let credit = |r: &mut Router, link, sub| r.route(link, CREDIT, 0, body(&credit_msg(sub, 64 << 10)));
    assert_eq!(credit(&mut r, 9, 5), Routed::To(FRONT), "no sub holds the number yet");
    assert_eq!(r.route(9, SUB, 0, body(&sub_msg(5, 1, false, &[]))), Routed::To(4));
    assert_eq!(credit(&mut r, 9, 5), Routed::To(4), "a sub's own CREDIT to its thread");
    assert_eq!(r.route(9, SUB, 0, body(&sub_msg(0, 0, false, &[]))), Routed::To(3));
    assert_eq!(credit(&mut r, 9, 0), Routed::To(FRONT), "the link's, though a SUB took the number 0");
    assert_eq!(credit(&mut r, 9, 6), Routed::To(FRONT), "a number no sub holds");
    assert_eq!(credit(&mut r, 8, 5), Routed::To(FRONT), "another link's sub");
    let mut end = Vec::new();
    wire::flow::put_end(&mut end, 5, wire::code::END, None, None).unwrap();
    assert_eq!(r.route(9, END, 0, body(&end)), Routed::To(4));
    assert_eq!(credit(&mut r, 9, 5), Routed::To(FRONT), "after its sub's END");
}

/// Pick 8, Node's half: a frame of the link's `CREDIT`, a `SUB` and that
/// sub's own `CREDIT` is taken whole under `one`; under `group` the hub
/// splits it as `io` does, the `SUB` and its `CREDIT` to the sub's thread,
/// which takes its part. The link stays up, the frame is on the tape as it
/// came, and a replay writes the same tape.
#[test]
fn a_frame_with_a_sub_s_credit_is_taken_under_one_and_group() {
    let messages = [credit_msg(0, 2 << 20), sub_msg(1, 0, false, &[]), credit_msg(1, 64 << 10)].concat();
    let f = framed(&messages);
    for threads in [Threads::One, Threads::Group { thread: 1 }] {
        let o = opts(threads, flow::RING_CAP);
        let mut t = T::up(&o);
        let list = if matches!(threads, Threads::One) {
            t.step(NodeIn::Frame { link: LINK, bytes: &f });
            None
        } else {
            let mut r = Router::new();
            r.open(1, name_hash("shop", ORDERS), ORDERS, [1, 2]);
            let read = frame::read(&f, frame::CAP).unwrap();
            let routed: Vec<Routed> = read.messages().map(|m| r.route(LINK, m.verb, m.flags, m.body)).collect();
            assert_eq!(routed, [Routed::To(FRONT), Routed::To(1), Routed::To(1)], "the sub's CREDIT beside its SUB");
            let mut list = Vec::new();
            tape::put_rising(&mut list, &[1, 2]);
            t.step(NodeIn::Part { link: LINK, list: &list, bytes: &f });
            Some(list)
        };
        let events = t.events();
        let last = events.last().copied();
        match &list {
            None => assert_eq!(last, Some(Event::Frame { link: LINK, frame: &f }), "{threads:?}"),
            Some(list) => {
                let Some(Event::Part { link, list: l, of, .. }) = last else { panic!("{threads:?}: {last:?}") };
                assert_eq!((link, l, of), (LINK, &list[..], 3), "{threads:?}: its part, on the tape as it came");
            }
        }
        replay(&t, &o, &BTreeMap::new());
    }
}

/// Pick 8's plant: with `subscribe.34` off, a sub's own `CREDIT` goes to
/// the front.
#[cfg(feature = "switch")]
#[test]
fn subscribe_34_switched_off_bites() {
    bites_saying("subscribe.34", "a_sub_s_credit_goes_to_its_thread", "a sub's own CREDIT to its thread");
}
