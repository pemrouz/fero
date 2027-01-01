//! The harness of Node's rows: a Node with its tape and its effects ([`T`]),
//! the asks a row sends ([`W`]), and what Node sent, as a row reads it
//! ([`Sent`]). The cluster is three members ([`MEMBERS`]) with one resource
//! open, whose Raft facts a row hands in through [`Raft`].

mod call;
mod check;
mod drop;
mod follow;
mod fresh;
mod give;
mod held;
mod link;
mod lost;
mod machines;
mod methods;
mod opener;
mod own;
mod quiet;
mod relay;
mod route;
mod saves;
mod shape;
mod space;
mod step;
mod subs;
mod wake;

extern crate alloc;

use crate::common::{
    self,
    golden::{golden, golden_names, golden_said, hex},
    peers::{self, hello, Peers, Raft},
    IN_GROUPS, NO_ROWS,
};

use core::panic::AssertUnwindSafe;
use std::panic::catch_unwind;

use flow::{Ask, Cause, Dials, GroupNo, LinkId};
use kernel::{
    name_hash, Feed, FlowFault, LineCall, LogRead, Node, NodeIn, NodeOpts, NodeOut, Notice, Row, RowBody, Tape,
    BAD_SHAPE, ENDED, WRONG_PROJECT,
};
#[cfg(feature = "switch")]
use rule::copy::{bites, bites_saying};
use wire::answer::Member;
use wire::ask::{
    begin_ask, put_ask_mark, put_ask_marked_write, put_ask_more_write, put_ask_op_write, put_ask_write, put_call,
    AskHead, AskKind, Check, Guard, NO_PATH,
};
use wire::change::{Step, Type};
use wire::code::{self, ABSENT_ROW, CONFLICT, DONE, GAP, MOVED, NO_LEADER, RETRY, THREW, UNKNOWN, WRONG_CLUSTER};
use wire::frame::{self, end_message, ANSWER, ASK, CREDIT, DELTA, END, HELLO, PING, SNAP, SUB};
use wire::link::Role;
use wire::op::Op;
use wire::raft::Kind;
use wire::tape::{self, Ends, Header};
use wire::value::{put_value, Value};
use wire::{Keys, Version};

/// The names these rows open, each founded in an earlier life, so each
/// opens at once (spec/HEAL.md 2.3, "Wired in Node and `io`").
const KNOWN: &[kernel::Known<'static>] = &[kept("#sessions"), kept("orders"), kept("other"), kept("totals")];

/// The id file of `name`, kept, its id the name's hash.
const fn kept(name: &'static str) -> kernel::Known<'static> {
    kernel::Known::kept(name, name_hash("shop", name))
}

/// A member of the cluster, and another.
const PEER: [u8; 16] = [9; 16];

const OTHER: [u8; 16] = [8; 16];

/// The cluster: this server is number 0, `PEER` 1 and `OTHER` 2. By peer
/// id they come `PEER`, `OTHER`, this server, so a check's answer names
/// them in that order.
const MEMBERS: [Member<'static>; 3] = [
    Member { peer: 30, id: [1; 16], address: "me:1" },
    Member { peer: 10, id: PEER, address: "peer:2" },
    Member { peer: 20, id: OTHER, address: "other:3" },
];

const OPTS: NodeOpts<'static> = NodeOpts {
    project: "shop",
    member: [1; 16],
    disk: [0x0d; 16],
    seed: [7; 16],
    index_key: kernel::index::Key::FIXED,
    members: &MEMBERS,
    disks: &[],
    dials: DIALS,
    fresh_ms: FRESH_MS,
    session_ms: SESSION_MS,
    election_ms: ELECTION_MS,
    consensus: peers::DIALS,
    threads: kernel::Threads::One,
    ids: KNOWN,
    one_box: true,
};

/// How long a fresh point waits, as the world gives it.
const FRESH_MS: u64 = 20;

const SESSION_MS: u64 = 1_500;

const ELECTION_MS: u64 = 10;

/// `flow`'s own dials, as the world gives them.
const DIALS: Dials = Dials {
    ring_cap: flow::RING_CAP,
    queue_cap: flow::QUEUE_CAP,
    part_cap: flow::PART_CAP,
    frame_budget: flow::FRAME_BUDGET,
    past_cap: flow::PAST_CAP,
};

/// One whole frame of `version` holding `messages`.
fn framed(messages: &[u8], version: u8) -> Vec<u8> {
    let mut f = Vec::new();
    frame::begin(&mut f);
    f.extend_from_slice(messages);
    frame::seal(&mut f, version, &[]).unwrap();
    f
}

/// A Node, its tape and its effects, and the harness's peers; and a link
/// whose frames every step keeps, with them, for a row that watches one.
struct T {
    node: Node,
    tape: Tape,
    out: NodeOut,
    peers: Peers,
    watched: Option<(u32, Vec<Vec<u8>>)>,
    /// The bytes of the rows the steps handed `io` since a row last took
    /// them (`nodes/space.rs`).
    handed: u64,
    /// Every store ask the steps made (`nodes/opener.rs`).
    stores: Vec<kernel::opens::StoreAsk>,
    /// The resource an answer's check names: [`id`], unless a row opens another.
    named: [u8; 16],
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
    fn new() -> T {
        T::made(&OPTS)
    }

    /// A Node made with `opts`.
    fn made(opts: &NodeOpts<'_>) -> T {
        common::arm();
        let tape = Tape::new(&Header { epoch: 1, member: opts.member }, 1);
        let peers = Peers::new(opts.project, opts.members, opts.member, opts.seed);
        let node = Node::new(opts);
        T { node, tape, out: NodeOut::default(), peers, watched: None, handed: 0, stores: Vec::new(), named: id() }
    }

    /// Steps on one input and gives the links it closed.
    fn step(&mut self, i: NodeIn<'_>) -> Vec<(u32, u8)> {
        if let NodeIn::LinkDown { link } = i {
            self.peers.down(link);
        }
        self.node.step(i, &mut self.tape, &mut self.out);
        self.handed += self.out.rows.iter().map(Row::bytes).sum::<u64>();
        self.stores.extend(self.out.stores.iter().cloned());
        self.peers.saw(&self.node, &self.out);
        if let Some((link, kept)) = &mut self.watched {
            kept.extend(self.out.frames.iter().filter(|(l, _)| l == link).map(|(_, f)| f.clone()));
        }
        self.out.closed.clone()
    }

    /// A link comes up, and the links that closed: a member's link takes
    /// the place of the harness's own for that member, which goes down
    /// first, unseen by the row.
    fn up(&mut self, link: u32, role: Role, member: [u8; 16]) -> Vec<(u32, u8)> {
        let h = hello(role, member);
        if let Some(old) = self.peers.harness_link(member).filter(|_| role == Role::Member) {
            self.step(NodeIn::LinkDown { link: old });
        }
        let closed = self.step(NodeIn::LinkUp { link, hello: &h });
        if role == Role::Member && !closed.iter().any(|c| c.0 == link) {
            self.peers.linked(member, link);
        }
        closed
    }

    fn frame(&mut self, link: u32, bytes: &[u8]) -> Vec<(u32, u8)> {
        self.step(NodeIn::Frame { link, bytes })
    }

    /// Whether `link` was up: a frame of a `SNAP`, which a server never
    /// takes, closes a link that is up and changes nothing on one that is
    /// not. So the probe closes the link.
    fn was_up(&mut self, link: u32) -> bool {
        let snap = framed(&golden("msg-snap-whole"), 1);
        match self.frame(link, &snap)[..] {
            [] => false,
            [(l, BAD_SHAPE)] if l == link => true,
            ref c => panic!("a SNAP on link {link} closed {c:?}"),
        }
    }

    /// The tape reads whole: every row's tape must.
    fn done(&self) {
        let read = tape::read(&self.tape.buf).unwrap_or_else(|r| panic!("the tape does not read: {r:?}"));
        assert_eq!(read.torn, 0);
    }
}

/// Whether `bytes` are one frame by their length field, the form a `Frame`
/// input takes.
fn one_frame(bytes: &[u8]) -> bool {
    bytes.len() >= 12 && u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize + 12 == bytes.len()
}

/// The resource the rows open.
const NAME: &str = "orders";

/// Its id.
fn id() -> [u8; 16] {
    name_hash("shop", NAME)
}

const LEFT_OUT_AS: u8 = 5;

const BAD_SHAPE_CODE: u8 = 5;

/// The leader hints of field 12 when no leader is known, and when this
/// server leads group 0: it is third by peer id.
const NONE: [u8; 2] = [255, 255];

const ME_0: [u8; 2] = [2, 255];

/// When `PEER`, first by peer id, leads group 0.
const PEER_0: [u8; 2] = [0, 255];

/// A partition whose slot falls in group `g`'s half.
fn part(g: u16) -> String {
    (b'a'..=b'z')
        .map(|c| String::from(char::from(c)))
        .find(|p| wire::slot::part_group(p.as_bytes()) == g)
        .expect("a letter for each half")
}

/// A guard a row's write carries.
#[derive(Clone, Copy, Debug)]
enum G {
    None,
    Version(u64),
    /// Left out: an op whose operand is a text, which the judge leaves out
    /// until the owner answers spec/SURFACE.md 7.3 item 11.
    LeftOut,
}

/// One ask a row sends.
#[derive(Clone, Debug)]
struct W {
    ask: u64,
    kind: AskKind,
    part: String,
    field: Option<&'static str>,
    check: Option<(&'static str, u8, u64)>,
    resource: [u8; 16],
    stream: u64,
    number: u64,
    before: u64,
    copy: u64,
    /// Field 19; a hint carries 0 whatever this says.
    call: u64,
    time: u64,
    guard: G,
    mark: bool,
    /// A marked write, on a deriver's stream (bit 63), not a bare mark.
    marked: bool,
    /// A bare mark's output slot.
    slot: u16,
    /// The value is bytes, `[1, 2]`, not `value`.
    bytes: bool,
    /// With `bytes`, this many bytes instead, when not 0.
    pad: usize,
    /// When not 0, the value is an array of this many ints, 1, 2, ...,
    /// not `value`.
    items: i32,
    value: i32,
    /// The row key's second step, after the partition; empty for a row of
    /// one step.
    row: &'static str,
    /// A remove of the row, with no value.
    remove: bool,
    /// A whole-row set's ttl in milliseconds, field 20; 0 for none.
    ttl: u64,
}

/// A write to `["<a partition of group g>", "r"]`, ask `ask` on its link,
/// number `number` in stream 5, with a check that passes.
fn w(ask: u64, g: u16, number: u64) -> W {
    W {
        ask,
        kind: AskKind::Write,
        part: part(g),
        field: None,
        check: Some((NAME, 1, 0)),
        resource: [0; 16],
        stream: 5,
        number,
        before: number - 1,
        copy: 0,
        call: 1,
        time: 1000,
        guard: G::None,
        mark: false,
        marked: false,
        slot: 7,
        bytes: false,
        pad: 0,
        items: 0,
        value: 1,
        row: "r",
        remove: false,
        ttl: 0,
    }
}

impl W {
    /// With no check: field 3 names the resource.
    fn plain(self) -> W {
        W { check: None, resource: id(), ..self }
    }

    /// The `ASK` message's bytes, read back strictly.
    fn bytes(&self) -> Vec<u8> {
        let write = self.kind == AskKind::Write;
        let stream = if self.mark || self.marked { self.stream | 1 << 63 } else { self.stream };
        let head = AskHead {
            ask: self.ask,
            kind: self.kind,
            resource: self.resource,
            check: self.check.map(|(name, version, incarnation)| Check { name, version, incarnation }),
            stream,
            number: if write { self.number } else { 0 },
            floor: 0,
            copy: self.copy,
            call_id: if self.kind == AskKind::Hint { 0 } else { self.call },
            time_left: self.time,
            before: if write { self.before } else { 0 },
            stage: 0,
            path: NO_PATH,
            count: u64::from(write),
        };
        let mut out = Vec::new();
        let at = begin_ask(&mut out, &head);
        let mut v = Vec::new();
        match self.kind {
            AskKind::Write if self.mark => put_ask_mark(&mut out, self.slot),
            AskKind::Write => {
                let value = match (self.bytes, self.pad) {
                    (true, 0) => Value::Bytes(vec![1, 2]),
                    (true, n) => Value::Bytes(vec![7; n]),
                    _ if self.items > 0 => Value::Array((1..=self.items).map(Value::Int).collect()),
                    _ => Value::Int(self.value),
                };
                put_value(&mut v, &value);
                let path: Vec<Step<'_>> = self.field.iter().map(|f| Step::Text(f)).collect();
                let guard = match self.guard {
                    G::None => Guard::None,
                    G::Version(seq) => Guard::Version(Version::new(0, seq).unwrap()),
                    G::LeftOut => Guard::None,
                };
                let rows = [Step::Text(&self.part), Step::Text(self.row)];
                let rows = &rows[..2 - usize::from(self.row.is_empty())];
                if self.remove {
                    put_ask_write(&mut out, Type::Remove, rows, &path, None, None, guard);
                } else if matches!(self.guard, G::LeftOut) {
                    let mut t = Vec::new();
                    put_value(&mut t, &Value::Text("a".into()));
                    put_ask_op_write(&mut out, self.marked, rows, &path, &t, Guard::None, Op::Add);
                } else if self.marked {
                    put_ask_marked_write(&mut out, Type::Update, rows, &path, None, Some(&v), guard);
                } else if self.ttl != 0 {
                    put_ask_more_write(
                        &mut out,
                        false,
                        Type::Update,
                        rows,
                        &path,
                        None,
                        Some(&v),
                        guard,
                        self.ttl,
                        None,
                    );
                } else {
                    put_ask_write(&mut out, Type::Update, rows, &path, None, Some(&v), guard);
                }
            }
            AskKind::Call => {
                put_value(&mut v, &Value::Null);
                put_call(&mut out, "m", &v);
            }
            AskKind::Hint => {}
        }
        end_message(&mut out, at, 0).unwrap();
        wire::ask::ask(out[1], &out[6..], &mut Keys::new()).expect("a row's ask reads strictly");
        out
    }
}

/// An `ANSWER` a member sends: ask `ask`, `code`, a version's sequence when
/// done, `where` with `moved`.
fn answer_msg(ask: u64, code: u8, version: Option<u64>, moved_to: Option<&str>) -> Vec<u8> {
    let a = wire::answer::Answer {
        version: version.map(|s| Version::new(0, s).unwrap()),
        moved_to,
        ..wire::answer::Answer::of(ask, code)
    };
    let mut out = Vec::new();
    wire::answer::put_answer(&mut out, &a).unwrap();
    out
}

/// An answer Node sent, as a row reads it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct A {
    link: u32,
    ask: u64,
    code: u8,
    /// The version's sequence, on a done answer.
    version: Option<u64>,
    /// The current version's sequence, on a `conflict`.
    current: Option<u64>,
    skipped: bool,
    retry: Option<u64>,
    to: Option<String>,
    /// Field 12's two leader hints.
    hints: Option<[u8; 2]>,
}

/// An ask Node forwarded, as a row reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Q {
    link: u32,
    ask: u64,
    resource: [u8; 16],
    check: bool,
    stream: u64,
    number: u64,
    copy: u64,
    call: u64,
    time: u64,
}

/// A message Node sent.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Sent {
    A(A),
    Q(Q),
}

/// Answer `ask` on `link` with `code`, every other field as a row starts
/// it: `retry` 0 where the code carries it.
fn a(link: u32, ask: u64, code: u8) -> A {
    let retry = wire::answer::has_retry(code).then_some(0);
    A { link, ask, code, retry, ..A::default() }
}

impl A {
    fn hints(self, hints: [u8; 2]) -> A {
        A { hints: Some(hints), ..self }
    }
    fn version(self, seq: u64) -> A {
        A { version: Some(seq), ..self }
    }
    fn to(self, address: &str) -> A {
        A { to: Some(address.into()), ..self }
    }
    fn sent(self) -> Sent {
        Sent::A(self)
    }
}

impl T {
    /// A Node with `NAME` open as resource 1.
    fn cluster() -> T {
        let mut t = T::new();
        assert_eq!(t.open(NAME), 1);
        t
    }

    /// Opens `name` with rows in groups, as [`w`] writes them.
    fn open(&mut self, name: &str) -> u64 {
        self.open_as(name, IN_GROUPS)
    }

    fn open_as(&mut self, name: &str, options: &[u8]) -> u64 {
        self.step(NodeIn::Line(LineCall::Open { name, options }));
        self.out.line
    }

    /// Group `g` of `NAME`, as the harness names it.
    fn key(g: u16) -> peers::Key {
        (id(), g)
    }

    /// This copy leads group `g` in `term`, its own empty entry applied.
    fn gain(&mut self, g: u16, term: u64) {
        self.elect(T::key(g), term);
    }

    /// Every entry of group `g` committed and applied, as this copy leads
    /// it: what the step that committed them sent.
    fn commits(&mut self, g: u16) -> Vec<Sent> {
        self.ack(T::key(g));
        self.sent()
    }

    /// This copy of group `g` loses, to a peer's vote for a transfer in
    /// the next term, no leader known: what that step sent.
    fn lose(&mut self, g: u16) -> Vec<Sent> {
        self.unseat(T::key(g));
        self.sent()
    }

    /// `PEER` leads group `g` in term 1, as its heartbeat says.
    fn peer_leads(&mut self, g: u16) {
        self.heartbeat(T::key(g), 1, 1);
    }

    /// A client's link `link` comes up.
    fn client(&mut self, link: u32) {
        assert_eq!(self.up(link, Role::Client, [0; 16]), []);
    }

    /// A member's link `link` comes up.
    fn member(&mut self, link: u32, id: [u8; 16]) {
        assert_eq!(self.up(link, Role::Member, id), []);
    }

    /// One frame of `asks` on `link`, and what Node sent.
    fn send(&mut self, link: u32, asks: &[W]) -> Vec<Sent> {
        let bytes: Vec<u8> = asks.iter().flat_map(W::bytes).collect();
        self.messages(link, &bytes)
    }

    /// One frame of `messages` on `link`, and what Node sent.
    fn messages(&mut self, link: u32, messages: &[u8]) -> Vec<Sent> {
        assert_eq!(self.frame(link, &framed(messages, 1)), []);
        self.sent()
    }

    /// The store's word on each id of no open table the last step asked
    /// about, whether that table was dropped (spec/DROP.md 2), and what `read`
    /// then finds.
    fn store_says<S>(&mut self, dropped: bool, read: impl Fn(&T) -> Vec<S>) -> Vec<S> {
        let asked: Vec<_> = self.out.stores.iter().filter(|s| s.resource == 0).map(|s| (s.form, s.id)).collect();
        assert!(!asked.is_empty(), "the store is asked");
        let mut got = Vec::new();
        for (form, id) in asked {
            self.step(NodeIn::Store { resource: 0, form, id: if dropped { id } else { [0; 16] } });
            got.extend(read(self));
        }
        got
    }

    /// A tick at `ms` on the steady clock, and what Node sent.
    fn tick(&mut self, ms: u64) -> Vec<Sent> {
        self.step(NodeIn::Tick { steady_ns: ms * 1_000_000, wall_ms: 1_700_000_000_000 + ms });
        self.sent()
    }

    /// A take into `room` bytes: what it filled.
    fn take(&mut self, room: usize) -> Vec<u8> {
        let mut buf = vec![0; room];
        self.step(NodeIn::Line(LineCall::Take(&mut buf)));
        assert!(!self.out.wake, "a take woke the main thread");
        buf.truncate(usize::try_from(self.out.line).unwrap());
        buf
    }

    /// The batches the last step's journal rows hold, each its group: on a
    /// leader, the batches it proposed, each a row of its own.
    fn proposed(&self) -> Vec<(u16, Vec<u8>)> {
        self.out
            .rows
            .iter()
            .filter_map(|r| match &r.body {
                RowBody::Entry { batch, .. } if !batch.is_empty() => {
                    assert_eq!(r.group.resource, id());
                    Some((r.group.group, batch.clone()))
                }
                _ => None,
            })
            .collect()
    }

    /// The last step's frames, each message read.
    fn sent(&self) -> Vec<Sent> {
        let mut out = Vec::new();
        let mut keys = Keys::new();
        for (link, f) in &self.out.frames {
            // A watched link's frames are its watcher's to read.
            if self.watched.as_ref().is_some_and(|w| w.0 == *link) {
                continue;
            }
            let read = frame::read(f, frame::CAP).unwrap();
            assert_eq!(read.head.version, 1, "every frame carries version 1");
            for m in read.messages() {
                match m.verb {
                    ANSWER => out.push(Sent::A(read_a(*link, m.flags, m.body, &mut keys, self.named))),
                    ASK => {
                        let q = wire::ask::ask(m.flags, m.body, &mut keys).unwrap();
                        out.push(Sent::Q(Q {
                            link: *link,
                            ask: q.ask,
                            resource: q.resource,
                            check: q.check.is_some(),
                            stream: q.stream,
                            number: q.number,
                            copy: q.copy,
                            call: q.call_id,
                            time: q.time_left,
                        }));
                    }
                    // Its Raft's messages and its pings: the harness's.
                    v if v == PING || wire::raft::is_raft(v) => {}
                    v => panic!("Node sent verb {v:#x}"),
                }
            }
        }
        out
    }
}

/// An `ANSWER`'s body, sent on `link`, as a row reads it.
fn read_a(link: u32, flags: u8, body: &[u8], keys: &mut Keys, named: [u8; 16]) -> A {
    let r = wire::answer::answer(flags, body, keys).unwrap();
    let hints = r.check.map(|c| {
        assert_eq!(c.resource, named);
        let h: Vec<u8> = c.groups.map(|g| g.leader).collect();
        [h[0], h[1]]
    });
    A {
        link,
        ask: r.ask,
        code: r.code,
        version: r.version.map(|v| v.seq()),
        current: r.current.map(|v| v.seq()),
        skipped: r.skipped,
        retry: r.retry_after,
        to: r.moved_to.map(String::from),
        hints,
    }
}

/// The forwarded copy of a client's write `ask` number `number`, as the
/// row's `w` makes it, with Node's ask number `n` on member link `link`.
fn q(link: u32, n: u64, number: u64) -> Sent {
    Sent::Q(Q { link, ask: n, resource: id(), check: false, stream: 5, number, copy: 0, call: 1, time: 1000 })
}

/// The `Q` of `q`.
fn qq(link: u32, n: u64, number: u64) -> Q {
    match q(link, n, number) {
        Sent::Q(q) => q,
        Sent::A(_) => unreachable!(),
    }
}

/// Items as a take gives them: each its kind and body.
fn items(mut b: &[u8]) -> Vec<(u8, Vec<u8>)> {
    let mut out = Vec::new();
    while !b.is_empty() {
        let len = usize::try_from(u32::from_le_bytes(b[1..5].try_into().unwrap())).unwrap();
        out.push((b[0], b[5..5 + len].to_vec()));
        b = &b[5 + len..];
    }
    out
}

/// A group's 18 bytes.
fn group_bytes(g: u16) -> Vec<u8> {
    let mut b = id().to_vec();
    b.extend_from_slice(&g.to_le_bytes());
    b
}

/// A version's bytes, a position of epoch 0.
fn position(seq: u64) -> Vec<u8> {
    let mut b = Vec::new();
    wire::version::put_position(&mut b, Version::new(0, seq).unwrap());
    b
}

/// Steps a cluster through a write to group 0 applied, and both groups
/// held and applied: what a take then gives.
fn applied() -> T {
    let mut t = T::cluster();
    t.gain(0, 1);
    t.gain(1, 1);
    t.client(1);
    assert_eq!(t.send(1, &[w(0, 0, 1)]), []);
    t.commits(0);
    t
}

/// Steps `bad`, which must panic, and gives its message and what the step
/// put on the tape: a caller's fault is on the tape before Node panics.
fn fault(t: &mut T, bad: NodeIn<'_>) -> (String, Vec<u8>) {
    let before = t.tape.buf.len();
    let r = catch_unwind(AssertUnwindSafe(|| t.node.step(bad, &mut t.tape, &mut t.out)));
    let e = r.expect_err("the caller's fault panics");
    let said = e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| (*s).to_string()));
    (said.unwrap(), t.tape.buf[before..].to_vec())
}

/// A partition whose slot is `slot`.
fn part_at(slot: u16) -> String {
    (0u32..).map(|n| format!("p{n}")).find(|p| wire::slot::slot_of(p.as_bytes(), 4095) == slot).unwrap()
}

/// A hint for `NAME`, ask `ask`, on the row's first group.
fn hint(ask: u64) -> W {
    W { kind: AskKind::Hint, ..w(ask, 0, 1) }
}

/// A partition's slot.
fn slot(p: &str) -> u16 {
    wire::slot::slot_of(p.as_bytes(), 4095)
}

/// One own ask's entry in a hand-in: local link `link`, then the whole
/// `ASK` message.
fn entry(link: u32, w: &W) -> Vec<u8> {
    [link.to_le_bytes().to_vec(), w.bytes()].concat()
}
