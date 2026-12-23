//! Node's links and frames (server/DESIGN.md 5.3) and its routing, relays,
//! refusals and wake: the tables N-link, N-frame, N-route, N-relay,
//! N-refuse and N-wake, one input a row, with no world, on a Node of a
//! cluster of three whose Raft facts a row hands in.
//!
//! - N-link: a client's and a member's `HELLO` bring a link up; another
//!   project closes it `wrong-project`; a `HELLO` that does not read, or of
//!   another version, closes it `bad-shape`; a member's newer link closes
//!   its older one `ended`; clients each keep their own; a link down takes
//!   no more frames; a link up twice panics. Node's own `HELLO` is one
//!   frame of version 1, with a nonce of its own for each link.
//! - N-frame: every link message of `wire`'s golden files, put in a frame,
//!   on a client link and on a member link, and every frame file whole,
//!   each closes the link `bad-shape` or keeps it up as 2.11 says; an `ASK`
//!   in a form with one meaning is kept in its legal form, from `wire`'s
//!   `again-` files; a frame past the cap, of another version, or with a
//!   byte flipped closes the link.
//! - N-route: a hint and a write whose check passed get field 12; a check
//!   that fails gets `wrong-cluster` alone; a write at the leader is judged
//!   there, its batch proposed at the step's end and its answer sent at its
//!   commit; each write goes to the group its slot names; a root call is
//!   taken with no answer until its end, and a bare mark goes by the slot
//!   it carries.
//! - N-relay: a client's write to a group another server leads is
//!   forwarded once on that server's member link, and its answer comes
//!   back under the client's own ask number; a relayed `moved` keeps its
//!   `where`; a relayed refusal goes back and the copy is not forwarded
//!   again; a deadline answers `unknown`; a late answer, and one for a
//!   client gone, go nowhere. Two Nodes, one forwarding to the other that
//!   leads, carry a write and its answer end to end in their own bytes.
//! - N-refuse: no leader known, or a relayed copy here, is refused at once;
//!   the judge's refusals go out, its `bad-shape` below bytes as itself,
//!   the left-out code as `bad-shape` on a session's first send only and
//!   with no answer on a resend or a marked write; a loss answers `unknown`
//!   and a drop `moved` to its target or `no-leader`.
//! - N-wake: a wake when an item waits and the main thread has taken since
//!   the last; none at a take; the take's items in order, whole; the
//!   calls' caller's faults, each a panic after its record.
//!
//! - S3's review rows (`r01` to `r21`): the forwarded copy byte for byte,
//!   a copy too big to forward refused at once and a relayed answer too
//!   big to pass back answered `unknown`, the leader known after a relayed
//!   `moved` and after drops, field 12's hint, a deadline before the first
//!   tick, the slots at the split, the seal's clock, the wake on a notice
//!   and on an open, a loss's item, reads and listens on group 1, a read
//!   that just fits, and answers in more frames than one.
//! - S3c's rows (`r22` to `r28`): the leader known from Raft's fact 8, a
//!   follower forwarding to it, `no-leader` when it names none, one naming
//!   this server, Raft's word over a relayed one, field 12's hint, who is
//!   next while this copy leads, and the fact's two faults.
//! - N-flow: a client's `SUB` before the fold is loaded ends `retry`, then
//!   gets its picture or its `DELTA`s, beside Node's own answers in one
//!   frame; a partition's picture and a one-time read; a link down, a
//!   queue past its cap closing its link `backpressure`, and `Sent` giving
//!   `flow` its share; a local reader's batches as kind 1 items and its
//!   end as kind 11, each batch though the ring dropped it; a reader below
//!   the ring fed the log; and a call 3 on a local link other than 0, the
//!   caller's fault.
//! - N-flow's rows from S3f's review: `Sent` over frames and steps, two
//!   links' frames in one seal, `Loaded`'s slots, sequences and moment, a
//!   group with nothing committed, an `expired` item's places, group 1's
//!   items and picture, the feeds at an `END`, a `SUB`, a close, a second
//!   `NeedLog` and a later `LogFrom`, Node's own close, the cap between
//!   Node's bytes and `flow`'s, the take's order and wake with local
//!   items, call 3's two faults of form, and a leader's applied bytes that
//!   `flow` cannot read.
//!
//! - N-own: a server's own asks, in call 1: at the leader answered as kind
//!   9 items at their commit, field 12 on the hint's; refused at once with
//!   no leader known; forwarded once to the leader known and its answer, a
//!   relayed `moved` and the deadline's `unknown` back as kind 9; the
//!   judge's refusals and a loss's `unknown` as kind 9; a take's order,
//!   kind 9 between the notices and kind 10, and the wake for one; a bare
//!   mark from the line by its slot; and call 1's caller's faults, each a
//!   panic after its record.
//! - N-call: a path call at the leader taken and handed up once as kind 2,
//!   the link and the whole `ASK`, after its resource's kind 10; a run's
//!   hand-ins in call 1, each write answered as kind 9 with its number in
//!   the run, and the call's end on its link at its commit, with its value
//!   or its reason; a late hand-in's writes `unknown`; no leader known,
//!   refused at once; a loss before the take, `unknown` and no kind 2; a
//!   write before a call in one frame judged first; a call forwarded once
//!   with its path and method, its end relayed back; an own ask and a
//!   hand-in in one call 1; and the hand-in's faults, each a panic after
//!   its record.
//!
//! Each of N1 to N11, N17 and N18 is switched off in a copy of this test
//! binary, which must fail (the kernel's DESIGN 5.4, gate 10); N1 and N5
//! also on an own-ask row.

#[allow(dead_code)]
mod common;

extern crate alloc;

use common::inside::{self, Peers, Raft};

use core::panic::AssertUnwindSafe;
use std::fs;
use std::panic::catch_unwind;
use std::path::Path;

use flow::{Cause, Dials, GroupNo, LinkId};
use kernel::{
    resource_id, Feed, FlowFault, LineCall, LogRead, Node, NodeIn, NodeOpts, NodeOut, Notice, Row, RowBody, Tape,
    BAD_SHAPE, ENDED, WRONG_PROJECT,
};
use wire::answer::Member;
use wire::ask::{
    begin_ask, put_ask_mark, put_ask_marked_write, put_ask_more_write, put_ask_op_write, put_ask_write, put_call,
    AskHead, AskKind, Check, Guard, NO_PATH,
};
use wire::change::{Step, Type};
use wire::frame::{self, end_message, ANSWER, ASK, DELTA, END, HELLO, PING, SNAP, SUB};
use wire::hand::{put_hand_in, put_number, Head, Outcome};
use wire::link::{put_hello, Hello, Role};
use wire::op::Op;
use wire::raft::Kind;
use wire::tape::{self, Header};
use wire::value::{put_value, Value};
use wire::{Keys, Version};

/// Set in a copy of this test binary to the rule id the copy switches off.
#[cfg(feature = "switch")]
const OFF: &str = "KERNEL_NODE_TEST_OFF";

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
    seed: [7; 16],
    index_key: kernel::index::Key::FIXED,
    members: &MEMBERS,
    dials: DIALS,
    fresh_ms: FRESH_MS,
    session_ms: SESSION_MS,
    election_ms: ELECTION_MS,
    consensus: inside::DIALS,
    threads: kernel::Threads::One,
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

/// Every rule on, then, in a copy of this binary, the one its caller names
/// off.
fn start() {
    common::arm();
    #[cfg(feature = "switch")]
    if let Some(id) = std::env::var_os(OFF) {
        rule::switch_off(id.to_str().unwrap());
    }
}

/// A golden file's meaning line and bytes.
fn golden(name: &str) -> (String, Vec<u8>) {
    let text = fs::read_to_string(dir().join(format!("{name}.txt"))).unwrap();
    let meaning = text.lines().next().unwrap().to_string();
    let bytes = text
        .lines()
        .skip(1)
        .flat_map(|l| l.split('#').next().unwrap().split_whitespace().map(|t| u8::from_str_radix(t, 16).unwrap()))
        .collect();
    (meaning, bytes)
}

fn dir() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../wire/golden")
}

/// The golden files a prefix starts, sorted, without `.txt`.
fn files(prefix: &str) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with(prefix))
        .map(|n| n.trim_end_matches(".txt").to_string())
        .collect();
    names.sort();
    names
}

/// Hex digits to bytes.
fn hex(s: &str) -> Vec<u8> {
    (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap()).collect()
}

/// A `HELLO` body.
fn hello(project: &str, version: u8, role: Role, member: [u8; 16]) -> Vec<u8> {
    let mut m = Vec::new();
    put_hello(&mut m, &Hello { project, version, lowest: 1, role, member, nonce: [5; 16] }).unwrap();
    m[6..].to_vec()
}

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
        start();
        let tape = Tape::new(&Header { epoch: 1, member: opts.member }, 1);
        let peers = Peers::new(opts.project, opts.members, opts.member, opts.seed);
        T { node: Node::new(opts), tape, out: NodeOut::default(), peers, watched: None }
    }

    /// Steps on one input and gives the links it closed.
    fn step(&mut self, i: NodeIn<'_>) -> Vec<(u32, u8)> {
        if let NodeIn::LinkDown { link } = i {
            self.peers.down(link);
        }
        self.node.step(i, &mut self.tape, &mut self.out);
        self.peers.saw(&self.out);
        if let Some((link, kept)) = &mut self.watched {
            kept.extend(self.out.frames.iter().filter(|(l, _)| l == link).map(|(_, f)| f.clone()));
        }
        self.out.closed.clone()
    }

    /// A link comes up, and the links that closed: a member's link takes
    /// the place of the harness's own for that member, whose close the
    /// row does not see.
    fn up(&mut self, link: u32, role: Role, member: [u8; 16]) -> Vec<(u32, u8)> {
        let h = hello("shop", 1, role, member);
        let old = if role == Role::Member { self.peers.harness_link(member) } else { None };
        let mut closed = self.step(NodeIn::LinkUp { link, hello: &h });
        closed.retain(|c| Some(c.0) != old);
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
        let snap = framed(&golden("msg-snap-whole").1, 1);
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

// N-link.

#[test]
fn n_link_a_hello_brings_a_link_up() {
    let mut t = T::new();
    assert_eq!(t.up(1, Role::Client, [0; 16]), []);
    assert_eq!(t.up(2, Role::Member, PEER), []);
    // Clients each keep their own link: a client's member id is zero.
    assert_eq!(t.up(3, Role::Client, [0; 16]), []);
    assert_eq!(t.up(4, Role::Member, OTHER), []);
    for link in 1..=4 {
        assert!(t.was_up(link), "link {link}");
    }
    t.done();
}

/// N9 (`links.2`): a peer of another project is refused.
#[test]
fn n_link_another_project_is_refused() {
    let mut t = T::new();
    let h = hello("other", 1, Role::Client, [0; 16]);
    assert_eq!(t.step(NodeIn::LinkUp { link: 1, hello: &h }), [(1, WRONG_PROJECT)]);
    let h = hello("shops", 1, Role::Member, PEER);
    assert_eq!(t.step(NodeIn::LinkUp { link: 2, hello: &h }), [(2, WRONG_PROJECT)]);
    let h = hello("", 1, Role::Member, PEER);
    assert_eq!(t.step(NodeIn::LinkUp { link: 3, hello: &h }), [(3, WRONG_PROJECT)]);
    for link in 1..=3 {
        assert!(!t.was_up(link), "link {link}");
    }
    t.done();
}

#[test]
fn n_link_a_hello_that_does_not_read_or_of_another_version_closes_its_link() {
    let mut t = T::new();
    let mut bodies: Vec<(String, Vec<u8>)> = Vec::new();
    for name in files("bad-msg-hello-") {
        // A flag is the message's, which `LinkUp` does not carry.
        if name == "bad-msg-hello-flags" {
            continue;
        }
        bodies.push((name.clone(), golden(&name).1[6..].to_vec()));
    }
    // Version 2, from SHAPES's member file; version 0; a body cut short;
    // no body.
    bodies.push(("msg-hello-member".into(), golden("msg-hello-member").1[6..].to_vec()));
    bodies.push(("version 0".into(), hello("shop", 0, Role::Client, [0; 16])));
    let cut = hello("shop", 1, Role::Client, [0; 16]);
    bodies.push(("cut".into(), cut[..cut.len() - 1].to_vec()));
    bodies.push(("empty".into(), Vec::new()));
    assert_eq!(bodies.len(), 7);
    for (n, (name, body)) in bodies.iter().enumerate() {
        let link = u32::try_from(n).unwrap() + 1;
        assert_eq!(t.step(NodeIn::LinkUp { link, hello: body }), [(link, BAD_SHAPE)], "{name}");
        assert!(!t.was_up(link), "{name}");
    }
    t.done();
}

/// N8 (`links.1`): two machines keep one link.
#[test]
fn n_link_a_member_s_newer_link_closes_its_older() {
    let mut t = T::new();
    assert_eq!(t.up(1, Role::Member, PEER), []);
    assert_eq!(t.up(2, Role::Member, OTHER), []);
    assert_eq!(t.up(3, Role::Member, PEER), [(1, ENDED)]);
    // The older link takes no more frames; the newer and the other do.
    assert!(!t.was_up(1));
    assert!(t.was_up(3));
    assert!(t.was_up(2));
    // A member whose link went down has none: its next link closes none.
    assert_eq!(t.up(4, Role::Member, OTHER), []);
    assert_eq!(t.step(NodeIn::LinkDown { link: 4 }), []);
    assert_eq!(t.up(5, Role::Member, OTHER), []);
    assert_eq!(t.up(6, Role::Member, OTHER), [(5, ENDED)]);
    t.done();
}

#[test]
fn n_link_a_link_down_takes_no_more_frames() {
    let mut t = T::new();
    assert_eq!(t.up(1, Role::Client, [0; 16]), []);
    assert_eq!(t.step(NodeIn::LinkDown { link: 1 }), []);
    assert!(!t.was_up(1));
    // A link down, a frame and bytes sent on a link never up, and a tick,
    // change nothing.
    assert_eq!(t.step(NodeIn::LinkDown { link: 99 }), []);
    assert_eq!(t.step(NodeIn::Sent { link: 99, count: 5 }), []);
    assert_eq!(t.step(NodeIn::Tick { steady_ns: 1, wall_ms: 2 }), []);
    assert!(!t.was_up(99));
    t.done();
}

#[test]
fn n_link_a_link_up_twice_panics_after_its_record() {
    let mut t = T::new();
    assert_eq!(t.up(1, Role::Client, [0; 16]), []);
    let h = hello("shop", 1, Role::Client, [0; 16]);
    let again =
        catch_unwind(AssertUnwindSafe(|| t.node.step(NodeIn::LinkUp { link: 1, hello: &h }, &mut t.tape, &mut t.out)));
    assert!(again.is_err());
    let events: Vec<_> = tape::read(&t.tape.buf).unwrap().iter().collect();
    assert!(matches!(events.last(), Some(tape::Event::LinkUp { link: 1, .. })));
}

/// The nonce of `link`, as the server's page 2.11 says, with a hash of
/// this file's own.
fn nonce(seed: [u8; 16], link: u32) -> [u8; 16] {
    let mut n = [0; 16];
    for i in 0..2u8 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for &b in seed.iter().chain(&link.to_le_bytes()).chain(&[i]) {
            h = (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3);
        }
        n[usize::from(i) * 8..usize::from(i) * 8 + 8].copy_from_slice(&h.to_le_bytes());
    }
    n
}

/// N6 (`cluster-version.1`): every frame Node makes carries its version.
#[test]
fn n_link_node_s_hello_is_one_frame_of_version_1() {
    start();
    let node = Node::new(&OPTS);
    let mut f = Vec::new();
    node.hello(5, &mut f);
    let read = frame::read(&f, frame::CAP).unwrap();
    assert_eq!(read.head.version, 1);
    let m: Vec<_> = read.messages().collect();
    assert_eq!(m.len(), 1);
    assert_eq!(m[0].verb, HELLO);
    let h = wire::link::hello(m[0].body).unwrap();
    assert_eq!((h.project, h.version, h.lowest, h.role, h.member), ("shop", 1, 1, Role::Member, [1; 16]));
    assert_eq!(h.nonce, nonce([7; 16], 5));
    // Another link, another nonce; another seed, another nonce; the same
    // options and link, the same bytes.
    let nonce_of = |f: &[u8]| {
        let r = frame::read(f, frame::CAP).unwrap();
        wire::link::hello(r.messages().next().unwrap().body).unwrap().nonce
    };
    let mut g = Vec::new();
    node.hello(6, &mut g);
    assert_eq!(nonce_of(&g), nonce([7; 16], 6));
    assert_ne!(nonce_of(&g), h.nonce);
    Node::new(&NodeOpts { seed: [8; 16], ..OPTS }).hello(5, &mut g);
    assert_ne!(nonce_of(&g), h.nonce);
    Node::new(&OPTS).hello(5, &mut g);
    assert_eq!(g, f);
    // A peer's Node takes it.
    let mut t = T::new();
    assert_eq!(t.step(NodeIn::LinkUp { link: 1, hello: m[0].body }), []);
    assert!(t.was_up(1));
    t.done();
}

// N-frame.

/// Whether a link stayed up, and the asks it kept, each its flags and its
/// legal body.
type Seen = (bool, Vec<(u8, Vec<u8>)>);

/// What a frame does on a client link and on a member link: whether each
/// stays up, and the asks it keeps, each its flags and legal body.
fn on_both(bytes: &[u8]) -> [Seen; 2] {
    [(Role::Client, [0; 16]), (Role::Member, PEER)].map(|(role, member)| {
        let mut t = T::new();
        assert_eq!(t.up(1, role, member), []);
        let closed = t.frame(1, bytes);
        let asks: Vec<(u8, Vec<u8>)> = t
            .node
            .asks()
            .map(|(link, flags, body)| {
                assert_eq!(link, 1);
                (flags, body.to_vec())
            })
            .collect();
        let up = match closed[..] {
            [] => true,
            [(1, BAD_SHAPE)] => false,
            ref c => panic!("the frame closed {c:?}"),
        };
        assert!(up || asks.is_empty(), "a frame that closed its link passed asks on");
        assert_eq!(up, t.was_up(1));
        t.done();
        (up, asks)
    })
}

#[test]
fn n_frame_each_link_message_in_a_frame() {
    let names: Vec<String> = files("msg-").into_iter().chain(files("bad-msg-")).collect();
    let mut kinds = [0; 5];
    let mut legal_again = 0;
    for name in &names {
        let (_, bytes) = golden(name);
        let [(client, client_asks), (member, member_asks)] = on_both(&framed(&bytes, 1));
        // An `ASK` the strict read refuses only for a form with one meaning
        // is kept in its legal form (`links.5`), as a long call id is.
        let legal = (bytes[0] == ASK).then(|| one_meaning(bytes[1], &bytes[6..])).flatten();
        let want = if legal.is_some() {
            legal_again += 1;
            (true, true)
        } else if name.starts_with("bad-") {
            (false, false)
        } else {
            match bytes[0] {
                PING | SUB | END | ASK => (true, true),
                // An answer comes only from a member, to a relayed ask.
                ANSWER => (false, true),
                // A second `HELLO`, and what a server never takes.
                HELLO | SNAP | DELTA => (false, false),
                v => panic!("{name}: verb {v:#x}"),
            }
        };
        assert_eq!((client, member), want, "{name}: up on a client link, on a member link");
        let asks: Vec<(u8, Vec<u8>)> = match &legal {
            Some(body) => vec![(bytes[1], body.clone())],
            None if want.0 && bytes[0] == ASK => vec![(bytes[1], bytes[6..].to_vec())],
            None => Vec::new(),
        };
        assert_eq!(client_asks, asks, "{name}: the asks a client link keeps");
        if want.1 {
            assert_eq!(member_asks, asks, "{name}: the asks a member link keeps");
        }
        kinds[usize::from(client) + 2 * usize::from(member) + usize::from(!asks.is_empty())] += 1;
    }
    assert!(names.len() >= 150, "only {} message files", names.len());
    // Each way is met: both closed, a member's alone up, both up, both up
    // with an ask; and a bad file kept in its legal form.
    assert!(kinds[0] > 50 && kinds[2] > 10 && kinds[3] > 10 && kinds[4] >= 6, "{kinds:?}");
    assert!(legal_again >= 1, "no message file holds a form with one meaning");
}

/// The legal body of an `ASK` body the strict read refuses only for a
/// form with one meaning (`LongVarint`, `IntAsFloat`, `OtherNan`), which
/// the read that encodes again writes and the strict read then takes;
/// `None` for any other body.
fn one_meaning(flags: u8, body: &[u8]) -> Option<Vec<u8>> {
    use wire::Refused::{IntAsFloat, LongVarint, OtherNan};
    let why = wire::ask::ask(flags, body, &mut Keys::new()).err()?;
    if !matches!(why, LongVarint | IntAsFloat | OtherNan) {
        return None;
    }
    let mut out = Vec::new();
    wire::again::ask(flags, body, &mut out).ok()?;
    wire::ask::ask(flags, &out, &mut Keys::new()).ok()?;
    Some(out)
}

#[test]
fn n_frame_each_frame_file_whole() {
    let (mut checked, mut cut) = (0, 0);
    for name in files("frame-").into_iter().chain(files("bad-frame-")) {
        let (meaning, bytes) = golden(&name);
        if !one_frame(&bytes) {
            // A link layer never hands Node bytes it did not cut as one
            // frame: Node panics before its record.
            let mut t = T::new();
            assert_eq!(t.up(1, Role::Client, [0; 16]), []);
            let r = catch_unwind(AssertUnwindSafe(|| {
                t.node.step(NodeIn::Frame { link: 1, bytes: &bytes }, &mut t.tape, &mut t.out)
            }));
            assert!(r.is_err(), "{name}");
            assert_eq!(tape::read(&t.tape.buf).unwrap().iter().count(), 2, "{name}: went on the tape");
            cut += 1;
            continue;
        }
        let up = !name.starts_with("bad-") && meaning.contains("\"version\":\"1\"");
        let [(client, _), (member, _)] = on_both(&bytes);
        assert_eq!((client, member), (up, up), "{name}");
        checked += 1;
    }
    assert!(checked >= 8 && cut >= 2, "{checked} frames checked, {cut} not one frame");
}

/// N11 (`links.5`): an `ASK` in a form with one meaning is kept in its
/// legal form; one with none closes the link.
#[test]
fn n_frame_again_files_keep_the_legal_form() {
    let names: Vec<String> = files("again-").into_iter().chain(files("bad-again-")).collect();
    let mut kept = 0;
    for name in &names {
        let (meaning, bytes) = golden(name);
        let both = on_both(&framed(&bytes, 1));
        if meaning.contains("\"strict\":null") {
            let legal = meaning.split("\"legal\":\"").nth(1).unwrap().split('"').next().unwrap();
            let legal = hex(legal);
            let want = (true, vec![(bytes[1], legal[6..].to_vec())]);
            assert_eq!(both, [want.clone(), want], "{name}");
            kept += 1;
        } else {
            assert_eq!(both, [(false, Vec::new()), (false, Vec::new())], "{name}");
        }
    }
    assert!(kept >= 30, "only {kept} files kept");
}

/// N10 (`links.3`): a frame that does not decode closes its link, and none
/// of it goes on.
#[test]
fn n_frame_a_flipped_byte_closes_the_link() {
    let (_, three) = golden("frame-three");
    assert!(on_both(&three)[0].0);
    for i in (0..three.len()).filter(|i| !(4..8).contains(i)) {
        let mut b = three.clone();
        b[i] ^= 0x10;
        assert_eq!(on_both(&b)[0], (false, Vec::new()), "byte {i} flipped");
    }
    // An `ASK` that reads, then a message that does not: the link closes,
    // and the ask does not go on.
    let mut two = golden("msg-ask-write").1;
    two.extend_from_slice(&golden("bad-msg-ping-trailing").1);
    assert_eq!(on_both(&framed(&two, 1)), [(false, Vec::new()), (false, Vec::new())]);
}

#[test]
fn n_frame_past_the_cap_or_of_another_version_closes_the_link() {
    let ping = golden("msg-ping").1;
    for (version, up) in [(0, false), (1, true), (2, false), (255, false)] {
        assert_eq!(on_both(&framed(&ping, version))[0].0, up, "version {version}");
    }
    // A body one byte past the cap of 2^22, as one message.
    let mut big = vec![PING, 0];
    big.extend_from_slice(&((1u32 << 22) + 1 - 6).to_le_bytes());
    big.resize((1 << 22) + 1, 0);
    let f = framed(&big, 1);
    assert_eq!(on_both(&f), [(false, Vec::new()), (false, Vec::new())]);
    // It is the cap that refuses it, not its message.
    let read = frame::read(&f, frame::CAP).err();
    assert_eq!(read, Some(wire::Refused::TooBig));
}

/// Runs `test` in a copy of this binary with `id` switched off, and wants
/// it to fail.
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

/// N6 (`cluster-version.1`): Node's `HELLO`, and since S3f a frame sealed
/// over `flow`'s shared parts, the two links' `DELTA`s, carry version 1.
#[cfg(feature = "switch")]
#[test]
fn n6_cluster_version_1_off_bites() {
    bites("cluster-version.1", "n_link_node_s_hello_is_one_frame_of_version_1");
    bites_saying("cluster-version.1", "n_flow_two_links_get_their_deltas_in_one_step", "every frame carries version 1");
}

#[cfg(feature = "switch")]
#[test]
fn n8_links_1_off_bites() {
    bites("links.1", "n_link_a_member_s_newer_link_closes_its_older");
}

#[cfg(feature = "switch")]
#[test]
fn n9_links_2_off_bites() {
    bites("links.2", "n_link_another_project_is_refused");
}

#[cfg(feature = "switch")]
#[test]
fn n10_links_3_off_bites() {
    bites("links.3", "n_frame_a_flipped_byte_closes_the_link");
}

#[cfg(feature = "switch")]
#[test]
fn n11_links_5_off_bites() {
    bites("links.5", "n_frame_again_files_keep_the_legal_form");
}
// S3b: the routing, the relays, the refusals and the wake, on a cluster of
// three (`MEMBERS`) with one resource open.

/// The resource the rows open.
const NAME: &str = "orders";

/// Its id.
fn id() -> [u8; 16] {
    resource_id("shop", NAME)
}

/// SHAPES 11.7's codes these rows read.
const DONE: u8 = 0;
const LEFT_OUT_AS: u8 = 5;
const BAD_SHAPE_CODE: u8 = 5;
const ABSENT_ROW: u8 = 15;
const CONFLICT: u8 = 50;
const UNKNOWN: u8 = 91;
const WRONG_CLUSTER: u8 = 124;
const NO_LEADER: u8 = 140;
const MOVED: u8 = 141;
const GAP: u8 = 144;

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
        .find(|p| u16::from(wire::slot::slot_of(p.as_bytes(), 4095) >= 2048) == g)
        .expect("a letter for each half")
}

/// A guard a row's write carries.
#[derive(Clone, Copy, Debug)]
enum G {
    None,
    Version(u64),
    /// Left out: an op whose operand is a text, which the judge leaves out
    /// until the owner answers spec/SURFACE.md 7.3 item 11 (since A3's ttl
    /// step `expired` is judged: 5.13 pick 13).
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
    /// The row key's second step, after the partition.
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
                if self.remove {
                    put_ask_write(&mut out, Type::Remove, &rows, &path, None, None, guard);
                } else if matches!(self.guard, G::LeftOut) {
                    let mut t = Vec::new();
                    put_value(&mut t, &Value::Text("a".into()));
                    put_ask_op_write(&mut out, self.marked, &rows, &path, &t, Guard::None, Op::Add);
                } else if self.marked {
                    put_ask_marked_write(&mut out, Type::Update, &rows, &path, None, Some(&v), guard);
                } else if self.ttl != 0 {
                    put_ask_more_write(
                        &mut out,
                        false,
                        Type::Update,
                        &rows,
                        &path,
                        None,
                        Some(&v),
                        guard,
                        self.ttl,
                        None,
                    );
                } else {
                    put_ask_write(&mut out, Type::Update, &rows, &path, None, Some(&v), guard);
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
        ask,
        stage: 0,
        code,
        version: version.map(|s| Version::new(0, s).unwrap()),
        skipped: false,
        retry_after: None,
        moved_to,
        current: None,
        reason: None,
        result: None,
        methods: 0,
        check: None,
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

    fn open(&mut self, name: &str) -> u64 {
        self.step(NodeIn::Line(LineCall::Open { name, options: &[8, 0] }));
        self.out.line
    }

    /// Group `g` of `NAME`, as the harness names it.
    fn key(g: u16) -> inside::Key {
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
                    ANSWER => out.push(Sent::A(read_a(*link, m.flags, m.body, &mut keys))),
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
fn read_a(link: u32, flags: u8, body: &[u8], keys: &mut Keys) -> A {
    let r = wire::answer::answer(flags, body, keys).unwrap();
    let hints = r.check.map(|c| {
        assert_eq!(c.resource, id());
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

// N-route.

#[test]
fn n_route_a_hint_gets_done_and_field_12() {
    let mut t = T::cluster();
    t.client(1);
    let hint = W { kind: AskKind::Hint, ..w(4, 0, 1) };
    assert_eq!(t.send(1, core::slice::from_ref(&hint)), [a(1, 4, DONE).hints(NONE).sent()]);
    // Field 12 whole: the id, version 1, incarnation 0, no method, the
    // layout's two runs at 2,048, and both groups with the three servers
    // by peer id.
    let (_, f) = &t.out.frames[0];
    let read = frame::read(f, frame::CAP).unwrap();
    let m = read.messages().next().unwrap();
    let r = wire::answer::answer(m.flags, m.body, &mut Keys::new()).unwrap();
    let c = r.check.unwrap();
    assert_eq!((c.resource, c.version, c.incarnation), (id(), 1, 0));
    let runs: Vec<_> = c.layout.map(|r| (r.first, r.len, r.group)).collect();
    assert_eq!(runs, [(0, 2048, 0), (2048, 2048, 1)]);
    for (n, g) in c.groups.enumerate() {
        assert_eq!((g.number, g.incarnation), (u16::try_from(n).unwrap(), 0));
        let peers: Vec<(u64, &str)> = g.members.map(|m| (m.peer, m.address)).collect();
        assert_eq!(peers, [(10, "peer:2"), (20, "other:3"), (30, "me:1")]);
    }
    // Once this copy leads group 0, the hint names it.
    t.gain(0, 1);
    assert_eq!(t.send(1, &[hint]), [a(1, 4, DONE).hints(ME_0).sent()]);
    t.done();
}

#[test]
fn n_route_a_check_that_fails_gets_wrong_cluster_alone() {
    let mut t = T::cluster();
    t.client(1);
    let other = resource_id("shop", "other");
    let bad = [
        W { check: Some(("other", 1, 0)), ..w(0, 0, 1) },
        W { check: Some((NAME, 2, 0)), ..w(1, 0, 1) },
        W { check: Some((NAME, 1, 1)), ..w(2, 0, 1) },
        W { resource: other, ..w(3, 0, 1) },
        W { resource: other, ..w(4, 0, 1).plain() },
        W { resource: [0; 16], ..w(5, 0, 1).plain() },
    ];
    let want: Vec<Sent> = (0..6).map(|n| a(1, n, WRONG_CLUSTER).sent()).collect();
    assert_eq!(t.send(1, &bad), want);
    // A check whose field 3 is the id passes, and so does no check with
    // the id: no leader is known, and only the check's answer has field 12.
    let good = [W { resource: id(), ..w(6, 0, 1) }, w(7, 0, 1).plain()];
    let want = [a(1, 6, NO_LEADER).hints(NONE).sent(), a(1, 7, NO_LEADER).sent()];
    assert_eq!(t.send(1, &good), want);
    t.done();
}

#[test]
fn n_route_a_write_at_the_leader_is_answered_at_its_commit() {
    let mut t = T::cluster();
    t.gain(0, 1);
    t.client(1);
    // Judged here; its batch goes to Raft at the step's end, and takes its
    // place there: a journal row of its own.
    assert_eq!(t.send(1, &[w(0, 0, 1)]), []);
    let first = t.proposed();
    assert_eq!(first.iter().map(|p| p.0).collect::<Vec<_>>(), [0]);
    // So a second write's batch goes at its own step's end, before the
    // first commits.
    assert_eq!(t.send(1, &[w(1, 0, 2).plain()]), []);
    assert_eq!(t.proposed().len(), 1, "the next batch goes, the last has its place");
    // Each answer goes at its commit, here both at one: field 12 for the
    // check alone.
    let want = [a(1, 0, DONE).version(1).hints(ME_0).sent(), a(1, 1, DONE).version(2).sent()];
    assert_eq!(t.commits(0), want);
    // The commit of a batch to a client gone sends nothing.
    assert_eq!(t.send(1, &[w(2, 0, 3)]), []);
    assert_eq!(t.step(NodeIn::LinkDown { link: 1 }), []);
    assert_eq!(t.commits(0), []);
    t.done();
}

#[test]
fn n_route_each_write_goes_to_the_group_its_slot_names() {
    let mut t = T::cluster();
    t.gain(0, 1);
    t.gain(1, 1);
    t.client(1);
    assert_eq!(t.send(1, &[w(0, 1, 1), w(1, 0, 1)]), []);
    assert_eq!(t.proposed().iter().map(|p| p.0).collect::<Vec<_>>(), [0, 1]);
    // Each batch holds its group's write: group 0's names group 0.
    for (g, batch) in t.proposed() {
        assert_eq!(&batch[4..20], &id(), "group {g}'s batch names the resource");
    }
    assert_eq!(t.commits(1), [a(1, 0, DONE).version(1).hints([2, 2]).sent()]);
    t.done();
}

/// The expiry records a batch holds, each its reason (`wire`'s record
/// read in place).
fn expiries(batch: &[u8]) -> Vec<Option<wire::record::Reason>> {
    let mut keys = Keys::new();
    let b = wire::batch::read(batch, &mut keys).expect("a proposed batch reads strictly");
    b.records().map(|r| r.reason()).collect()
}

/// A row with a ttl in a group that takes no other write goes once its
/// end passes, at a tick and nothing else (spec/SURFACE.md 5.13, "Found on
/// v5"; 7.2 item 31). An expiry record is made at a seal, and a step's
/// end seals only the groups the step touched (spec/SHELL.md 2.15), so
/// before the fix a tick made no batch, and the row stayed for ever.
#[test]
fn n_route_a_quiet_group_s_row_goes_at_a_tick_past_its_end() {
    let mut t = T::cluster();
    t.tick(10);
    t.gain(0, 1);
    t.client(1);
    assert_eq!(t.send(1, &[W { ttl: 1_000, ..w(0, 0, 1) }]), []);
    assert_eq!(t.proposed().len(), 1, "the write's batch");
    assert_eq!(t.commits(0), [a(1, 0, DONE).version(1).hints(ME_0).sent()]);
    // Ticks alone: none before the end makes a batch.
    for ms in [20, 500, 1_000] {
        t.tick(ms);
        assert_eq!(t.proposed(), [], "no batch at {ms} ms, before the row's end");
    }
    // The first tick past the end seals the group: one expiry, reason ttl.
    t.tick(1_100);
    let p = t.proposed();
    assert_eq!(p.iter().map(|b| b.0).collect::<Vec<_>>(), [0], "the quiet group's batch at the tick past its end");
    assert_eq!(expiries(&p[0].1), [Some(wire::record::Reason::Ttl)]);
    // Committed, the row is gone, and no tick after makes another batch.
    assert_eq!(t.commits(0), []);
    for ms in [1_200, 5_000] {
        t.tick(ms);
        assert_eq!(t.proposed(), [], "no batch at {ms} ms: nothing is left to go");
    }
    t.done();
}

/// A follower that gains builds its heap of ends from the rows it applied,
/// and so owes Node its earliest end as a wake (spec/SURFACE.md 5.13,
/// "Found on v5"): a row with a ttl it applied from its leader goes at the
/// first tick past its end once it leads, with no write.
#[test]
fn n_route_a_follower_s_row_goes_once_it_leads() {
    let mut first = T::cluster();
    first.tick(10);
    first.gain(0, 1);
    first.client(1);
    assert_eq!(first.send(1, &[W { ttl: 1_000, ..w(0, 0, 1) }]), []);
    let batch = first.proposed().remove(0).1;
    let mut t = T::cluster();
    t.tick(10);
    t.peer_leads(0);
    t.feed(T::key(0), 1, &[&[], &batch], true);
    t.tick(20);
    t.gain(0, 2);
    for ms in [30, 1_000] {
        t.tick(ms);
        assert_eq!(t.proposed(), [], "no batch at {ms} ms, before the row's end");
    }
    t.tick(1_100);
    let p = t.proposed();
    assert_eq!(p.iter().map(|b| b.0).collect::<Vec<_>>(), [0], "the batch at the tick past its end");
    assert_eq!(expiries(&p[0].1), [Some(wire::record::Reason::Ttl)]);
    t.done();
}

/// A copy that leads again builds its heap of ends from the rows it holds,
/// and so owes Node its earliest end as a wake (spec/SURFACE.md 5.13,
/// "Found on v5"): a row with a ttl set in its first term goes at the
/// first tick past its end once it leads again, with no write.
#[test]
fn n_route_a_row_s_end_wakes_a_copy_that_leads_again() {
    let mut t = T::cluster();
    t.tick(10);
    t.gain(0, 1);
    t.client(1);
    assert_eq!(t.send(1, &[W { ttl: 1_000, ..w(0, 0, 1) }]), []);
    assert_eq!(t.commits(0).len(), 1, "the write's answer");
    t.lose(0);
    t.tick(20);
    t.gain(0, 3);
    for ms in [30, 1_000] {
        t.tick(ms);
        assert_eq!(t.proposed(), [], "no batch at {ms} ms, before the row's end");
    }
    t.tick(1_100);
    let p = t.proposed();
    assert_eq!(p.iter().map(|b| b.0).collect::<Vec<_>>(), [0], "the batch at the tick past its end");
    assert_eq!(expiries(&p[0].1), [Some(wire::record::Reason::Ttl)]);
    t.done();
}

/// The wakes over two groups, a row written again with no ttl, and the
/// heap made again (spec/SURFACE.md 5.13, "Found on v5"): each group's
/// rows go at the first tick past their end, a wake whose end went makes
/// no batch, and 65 wakes each below the last, one past the heap's first
/// room of 64, so the last seal makes it again, all still go, each at the
/// first tick past its end.
#[test]
fn n_route_a_quiet_group_s_wakes_keep_each_end() {
    let mut t = T::cluster();
    t.tick(10);
    t.gain(0, 1);
    t.gain(1, 1);
    t.client(1);
    let set = |t: &mut T, ask: u64, g: u16, number: u64, row: &'static str, ttl: u64| {
        assert_eq!(t.send(1, &[W { ttl, row, ..w(ask, g, number) }]), []);
        assert_eq!(t.commits(g).len(), 1, "the write's answer");
    };
    // Group 0 ends at 1,010 and group 1 at 2,010; group 0's other row is
    // written again with no ttl, so its wake at 510 finds no end.
    set(&mut t, 0, 0, 1, "a", 1_000);
    set(&mut t, 1, 1, 1, "b", 2_000);
    set(&mut t, 2, 0, 2, "c", 500);
    set(&mut t, 3, 0, 3, "c", 0);
    t.tick(600);
    assert_eq!(t.proposed(), [], "the wake at 510 finds its end gone: no batch");
    t.tick(1_100);
    let p = t.proposed();
    assert_eq!(p.iter().map(|b| b.0).collect::<Vec<_>>(), [0], "group 0's row goes, group 1's waits");
    assert_eq!(expiries(&p[0].1), [Some(wire::record::Reason::Ttl)]);
    t.commits(0);
    t.tick(2_100);
    let p = t.proposed();
    assert_eq!(p.iter().map(|b| b.0).collect::<Vec<_>>(), [1], "group 1's row goes at its end");
    t.commits(1);
    // 65 rows, each set at the same writer time, 2,100, with a ttl below
    // the one before: every seal pushes a wake.
    let rows: Vec<&'static str> = (0..65).map(|k| &*Box::leak(format!("w{k}").into_boxed_str())).collect();
    for (k, row) in (0u64..).zip(&rows) {
        set(&mut t, 10 + k, 0, 4 + k, row, 10_000 - 100 * k);
    }
    // Row k ends at 12,100 - 100 k, from 5,700 to 12,100; at each tick,
    // the rows whose end is below it have gone, and no other.
    let mut gone = 0;
    for ms in (5_000..12_400).step_by(50) {
        t.tick(ms);
        for (g, batch) in t.proposed() {
            assert_eq!(g, 0);
            gone += expiries(&batch).len();
        }
        let due = (0..65u64).filter(|k| 12_100 - 100 * k < ms).count();
        assert_eq!(gone, due, "the rows gone at {ms}");
        t.commits(0);
    }
    assert_eq!(gone, 65, "every row went");
    t.done();
}

/// A root call is taken at once, with no answer until its end (N-call's
/// rows). A bare mark goes by the output slot it carries, as a write by
/// its partition's: judged in the group its slot names when this copy
/// leads it, refused at once when no leader is known, and forwarded once
/// when another is (server/DESIGN.md 2.10).
#[test]
fn n_route_a_root_call_is_taken_and_a_bare_mark_goes_by_its_slot() {
    let mut t = T::cluster();
    t.gain(0, 1);
    t.client(1);
    let call = W { kind: AskKind::Call, ..w(0, 0, 1) };
    let mark = |ask: u64, slot: u16| W { mark: true, slot, check: None, resource: id(), ..w(ask, 0, 1) };
    // Slot 2,048 is group 1's: no leader is known there.
    assert_eq!(t.send(1, &[call, mark(1, 7), mark(2, 2048)]), [a(1, 2, NO_LEADER).sent()]);
    assert_eq!(t.proposed().iter().map(|p| p.0).collect::<Vec<_>>(), [0]);
    // A bare mark's answer carries no version: it changes no row.
    assert_eq!(t.commits(0), [a(1, 1, DONE).sent()]);
    // Slot 2,047 is group 0's, judged here; slot 4,095 group 1's, whose
    // leader, `PEER`, is known: forwarded once.
    t.peer_leads(1);
    t.member(2, PEER);
    let sent = t.send(1, &[W { stream: 6, ..mark(3, 2047) }, mark(4, 4095)]);
    assert_eq!(sent, [Sent::Q(Q { stream: 5 | 1 << 63, ..qq(2, 0, 1) })]);
    assert_eq!(t.proposed().iter().map(|p| p.0).collect::<Vec<_>>(), [0]);
    t.done();
}

// N-relay.

#[test]
fn n_relay_a_client_s_write_is_forwarded_once_and_its_answer_comes_back() {
    let mut t = T::cluster();
    t.peer_leads(0);
    t.member(2, PEER);
    t.client(1);
    assert_eq!(t.send(1, &[w(7, 0, 1)]), [q(2, 0, 1)]);
    assert_eq!(t.messages(2, &answer_msg(0, DONE, Some(3), None)), [a(1, 7, DONE).version(3).hints(PEER_0).sent()]);
    // The entry is gone: a late copy of the answer goes nowhere.
    assert_eq!(t.messages(2, &answer_msg(0, DONE, Some(3), None)), []);
    // The next copy takes the link's next number, with no check.
    assert_eq!(t.send(1, &[w(8, 0, 2).plain()]), [q(2, 1, 2)]);
    assert_eq!(
        t.messages(2, &answer_msg(1, CONFLICT, None, None)),
        [A { current: Some(0), ..a(1, 8, CONFLICT) }.sent()]
    );
    t.done();
}

#[test]
fn n_relay_a_moved_keeps_its_where_and_no_copy_goes_again() {
    let mut t = T::cluster();
    t.peer_leads(0);
    t.member(2, PEER);
    t.client(1);
    assert_eq!(t.send(1, &[w(7, 0, 1)]), [q(2, 0, 1)]);
    // `OTHER` leads now, says `PEER`: the client hears where, and sends
    // its next copy itself. Raft's word stands: field 12 names `PEER`.
    let moved = t.messages(2, &answer_msg(0, MOVED, None, Some("other:3")));
    assert_eq!(moved, [a(1, 7, MOVED).to("other:3").hints(PEER_0).sent()]);
    // The entry is gone: no copy goes again, and a late answer goes
    // nowhere.
    assert_eq!(t.messages(2, &answer_msg(0, NO_LEADER, None, None)), []);
    t.done();
}

/// The `Q` of `q`.
fn qq(link: u32, n: u64, number: u64) -> Q {
    match q(link, n, number) {
        Sent::Q(q) => q,
        Sent::A(_) => unreachable!(),
    }
}

#[test]
fn n_relay_a_deadline_answers_unknown() {
    let mut t = T::cluster();
    t.peer_leads(0);
    t.member(2, PEER);
    t.client(1);
    assert_eq!(t.tick(5), []);
    assert_eq!(t.send(1, &[w(7, 0, 1)]), [q(2, 0, 1)]);
    assert_eq!(t.tick(1004), []);
    assert_eq!(t.tick(1005), [a(1, 7, UNKNOWN).hints(PEER_0).sent()]);
    assert_eq!(t.messages(2, &answer_msg(0, DONE, Some(3), None)), [], "a late answer goes nowhere");
    t.done();
}

/// The leader's link down (server/DESIGN.md 2.5): each entry on it is
/// answered `unknown` in that step, one on another member's link is not,
/// and nothing more comes, not a late answer nor the deadline's. A newer
/// link of the same member ends the older one's entries too.
#[test]
fn n_relay_the_leader_s_link_down_answers_unknown_at_once() {
    let mut t = T::cluster();
    t.peer_leads(0);
    t.member(2, PEER);
    t.member(3, OTHER);
    t.heartbeat(T::key(1), 1, 2);
    t.client(1);
    assert_eq!(t.tick(5), []);
    let sent = t.send(1, &[w(7, 0, 1), w(8, 0, 2).plain(), w(9, 1, 1).plain()]);
    assert_eq!(sent, [q(2, 0, 1), q(2, 1, 2), q(3, 0, 1)]);
    // Field 12 names both leaders known, `PEER` and `OTHER`.
    let gone = [a(1, 7, UNKNOWN).hints([0, 1]).sent(), a(1, 8, UNKNOWN).sent()];
    assert_eq!(t.step(NodeIn::LinkDown { link: 2 }), []);
    assert_eq!(t.sent(), gone);
    // A newer link of `OTHER`, with the older one still up.
    assert_eq!(t.messages(2, &answer_msg(0, DONE, Some(3), None)), [], "a late answer goes nowhere");
    assert_eq!(t.up(4, Role::Member, OTHER), [(3, ENDED)]);
    assert_eq!(t.sent(), [a(1, 9, UNKNOWN).sent()]);
    assert_eq!(t.tick(5000), [], "nothing more at the deadline");
    t.done();
}

#[test]
fn n_relay_a_client_gone_ends_its_entries() {
    let mut t = T::cluster();
    t.peer_leads(0);
    t.member(2, PEER);
    t.client(1);
    assert_eq!(t.send(1, &[w(7, 0, 1)]), [q(2, 0, 1)]);
    assert_eq!(t.step(NodeIn::LinkDown { link: 1 }), []);
    assert_eq!(t.messages(2, &answer_msg(0, DONE, Some(3), None)), []);
    assert_eq!(t.tick(5000), []);
    t.done();
}

impl T {
    /// A second Node of the same cluster: `PEER`, with `NAME` open as
    /// resource 1.
    fn peer() -> T {
        let mut t = T::made(&NodeOpts { member: PEER, seed: [6; 16], ..OPTS });
        assert_eq!(t.open(NAME), 1);
        t
    }

    /// The one frame the last step sent, on `link`.
    fn frame_to(&self, link: u32) -> Vec<u8> {
        match &self.out.frames[..] {
            [(l, f)] if *l == link => f.clone(),
            f => panic!("the last step sent {f:?}, not one frame on link {link}"),
        }
    }
}

#[test]
fn n_relay_two_nodes_carry_a_write_and_its_answer_end_to_end() {
    // This server knows `PEER` leads group 0; `PEER` does.
    let mut t = T::cluster();
    t.peer_leads(0);
    t.member(2, PEER);
    t.client(1);
    let mut p = T::peer();
    p.gain(0, 1);
    p.member(4, [1; 16]);
    // The client's copy goes on to `PEER` in Node's own bytes, and `PEER`
    // judges it there and proposes its batch.
    assert_eq!(t.send(1, &[w(7, 0, 1)]), [q(2, 0, 1)]);
    assert_eq!(p.frame(4, &t.frame_to(2)), []);
    assert_eq!(p.sent(), []);
    assert_eq!(p.proposed().len(), 1);
    // At its commit `PEER` answers on the member link, under this server's
    // ask number, with no field 12: the copy it took had no check.
    assert_eq!(p.commits(0), [a(4, 0, DONE).version(1).sent()]);
    // That answer, in `PEER`'s own bytes, goes back to the client under
    // its ask number, with field 12.
    assert_eq!(t.frame(2, &p.frame_to(4)), []);
    assert_eq!(t.sent(), [a(1, 7, DONE).version(1).hints(PEER_0).sent()]);
    t.done();
    p.done();
}

// N-refuse.

#[test]
fn n_refuse_with_no_leader_known_at_once() {
    let mut t = T::cluster();
    t.client(1);
    assert_eq!(t.send(1, &[w(0, 0, 1)]), [a(1, 0, NO_LEADER).hints(NONE).sent()]);
    // The leader known, with its member link down: `moved` to it.
    t.peer_leads(1);
    t.step(NodeIn::LinkDown { link: inside::LINK + 1 });
    assert_eq!(t.send(1, &[w(1, 1, 1)]), [a(1, 1, MOVED).to("peer:2").hints([255, 0]).sent()]);
    t.done();
}

#[test]
fn n_refuse_a_relayed_copy_this_copy_does_not_lead() {
    let mut t = T::cluster();
    t.member(2, PEER);
    // A member's copy is never forwarded again: `no-leader`, or `moved`
    // to the leader known.
    assert_eq!(t.send(2, &[w(0, 0, 1).plain()]), [a(2, 0, NO_LEADER).sent()]);
    t.peer_leads(0);
    t.member(3, OTHER);
    assert_eq!(t.send(3, &[w(0, 0, 1).plain()]), [a(3, 0, MOVED).to("peer:2").sent()]);
    t.done();
}

#[test]
fn n_refuse_the_judge_s_refusals_go_out() {
    let mut t = T::cluster();
    t.gain(0, 1);
    t.client(1);
    let asks = [
        // A stale guard, a field write to a row not there, what slice 1
        // leaves out, and a number before past the mark, each in a stream
        // of its own.
        W { guard: G::Version(5), stream: 1, ..w(0, 0, 1) },
        W { field: Some("f"), stream: 2, ..w(1, 0, 1) },
        W { guard: G::LeftOut, stream: 3, ..w(2, 0, 1) },
        W { stream: 4, ..w(3, 0, 3) },
    ];
    let want = [
        A { current: Some(0), ..a(1, 0, CONFLICT) }.hints(ME_0).sent(),
        a(1, 1, ABSENT_ROW).hints(ME_0).sent(),
        a(1, 2, LEFT_OUT_AS).hints(ME_0).sent(),
        a(1, 3, GAP).hints(ME_0).sent(),
    ];
    assert_eq!(t.send(1, &asks), want);
    assert_eq!(t.proposed(), []);
    t.done();
}

/// Since V5-50 the kernel answers a field write below bytes `bad-shape`
/// itself, and Node sends it as it is. The kernel's `LEFT_OUT` is never
/// logged, and the client reads `bad-shape` as logged on a resend and on a
/// marked write, so Node sends `bad-shape` for it on a session's first
/// send only, and no answer to a resend's or a marked write's
/// (server/DESIGN.md 2.5, "After the owner's answer"). Since stage M's M2
/// the judge takes a marked write as any write, so the marked write here
/// is one slice 1 leaves out, by its guard, as the session's are.
#[test]
fn n_refuse_bad_shape_below_bytes_goes_out_and_left_out_only_on_a_first_send() {
    let mut t = T::cluster();
    t.gain(0, 1);
    t.client(1);
    // A row of bytes, then a field write below them by a name, in a
    // stream of its own: refused `bad-shape`, resting on the open batch.
    let asks = [W { bytes: true, stream: 6, ..w(0, 0, 1) }, W { field: Some("c"), stream: 7, ..w(1, 0, 1) }];
    assert_eq!(t.send(1, &asks), []);
    assert_eq!(t.proposed().len(), 1);
    let sent = t.commits(0);
    assert_eq!(sent, [a(1, 0, DONE).version(1).hints(ME_0).sent(), a(1, 1, BAD_SHAPE_CODE).hints(ME_0).sent()]);
    // What slice 1 leaves out: `bad-shape` on a first send; on a resend,
    // and on a marked write's first send, no answer.
    let left = [
        W { guard: G::LeftOut, stream: 8, ..w(2, 0, 1) },
        W { guard: G::LeftOut, stream: 9, copy: 1, ..w(3, 0, 1) },
        W { guard: G::LeftOut, marked: true, stream: 10, ..w(4, 0, 1) },
    ];
    assert_eq!(t.send(1, &left), [a(1, 2, LEFT_OUT_AS).hints(ME_0).sent()]);
    assert_eq!(t.proposed(), []);
    t.done();
}

/// `shape-rule.2` read through Node's own door (crates/kernel/DESIGN.md
/// 2.5, since SR2b's review): Node seals and proposes each step's batch,
/// and the judge of a later step reads it back from the copy's Raft log
/// (`Log::view`, `Drive::held`, `Node::step_judged`), before the durable
/// mark, so before any commit or apply. A field write below a number is
/// refused `bad-shape`; on an array, an append at its length is taken and
/// the array kept, an index past its end or a name refused; first on keys
/// in the overlay, then on a placed row past its applied version. Every
/// answer goes at the commit.
#[test]
fn n_judge_reads_shape_rule_2_through_the_batches_raft_holds() {
    let mut t = T::cluster();
    t.gain(0, 1);
    t.client(1);
    // Row `r` a number, row `q` an array of two: each sealed and proposed
    // in its own step, neither durable.
    let at = |ask: u64, stream: u64, row: &'static str| W { stream, row, ..w(ask, 0, 1) };
    assert_eq!(t.send(1, &[W { value: 5, ..at(0, 6, "r") }]), []);
    assert_eq!(t.send(1, &[W { items: 2, ..at(1, 7, "q") }]), []);
    assert_eq!(t.proposed().len(), 1, "each step seals and proposes its batch");
    let below = |ask: u64, stream: u64, row: &'static str, field: &'static str| W {
        field: Some(field),
        ..at(ask, stream, row)
    };
    let asks = [
        below(2, 8, "r", "f"),
        below(3, 9, "q", "2"),
        below(4, 10, "q", "3"),
        below(5, 11, "q", "5"),
        below(6, 12, "q", "x"),
    ];
    assert_eq!(t.send(1, &asks), [], "every answer waits for the commit");
    let sent = t.commits(0);
    assert_eq!(
        sent,
        [
            a(1, 0, DONE).version(1).hints(ME_0).sent(),
            a(1, 1, DONE).version(2).hints(ME_0).sent(),
            a(1, 2, BAD_SHAPE_CODE).hints(ME_0).sent(),
            a(1, 3, DONE).version(3).hints(ME_0).sent(),
            a(1, 4, DONE).version(4).hints(ME_0).sent(),
            a(1, 5, BAD_SHAPE_CODE).hints(ME_0).sent(),
            a(1, 6, BAD_SHAPE_CODE).hints(ME_0).sent(),
        ]
    );
    // Applied, each row has its place. Row `r` set to an array, past its
    // applied version, sealed; then below it, in a later step.
    assert_eq!(t.send(1, &[W { items: 1, ..at(7, 13, "r") }]), []);
    assert_eq!(t.send(1, &[below(8, 14, "r", "1"), below(9, 15, "r", "f")]), []);
    let sent = t.commits(0);
    assert_eq!(
        sent,
        [
            a(1, 7, DONE).version(5).hints(ME_0).sent(),
            a(1, 8, DONE).version(6).hints(ME_0).sent(),
            a(1, 9, BAD_SHAPE_CODE).hints(ME_0).sent(),
        ]
    );
    t.done();
}

/// A loss answers `unknown`. A batch Raft drops past its dial of bytes
/// not yet committed, with no transfer under way, answers `no-leader`. A
/// write during a transfer is refused `moved` at the route, naming the
/// target, so Raft drops no batch for one (the raft-door table's D11).
#[test]
fn n_refuse_a_loss_answers_unknown_and_a_drop_no_leader() {
    let mut t = T::cluster();
    t.gain(0, 1);
    t.client(1);
    assert_eq!(t.send(1, &[w(0, 0, 1)]), []);
    assert_eq!(t.lose(0), [a(1, 0, UNKNOWN).hints(NONE).sent()]);
    t.done();
    let mut t = T::made(&NodeOpts { consensus: kernel::Dials { uncommitted: 1, ..inside::DIALS }, ..OPTS });
    assert_eq!(t.open(NAME), 1);
    t.gain(0, 1);
    t.client(1);
    assert_eq!(t.send(1, &[w(1, 0, 1)]), []);
    assert_eq!(t.proposed().len(), 1);
    assert_eq!(t.send(1, &[W { stream: 6, ..w(2, 0, 1) }]), [a(1, 2, NO_LEADER).hints(ME_0).sent()]);
    assert_eq!(t.proposed(), []);
    t.done();
}

// N-wake and the calls.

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

/// N7 (`main-wake.1`): a wake only once the main thread has taken.
#[test]
fn n_wake_once_the_main_thread_has_taken_since_the_last() {
    // Under `Inside` an open holds both groups, applied at 0, in its step:
    // its kind 10 wakes the main thread.
    let mut t = T::cluster();
    assert!(t.out.wake, "the open's item wakes the main thread");
    t.tick(1);
    assert!(!t.out.wake, "no wake again before a take");
    assert_eq!(items(&t.take(1 << 16)).iter().map(|i| i.0).collect::<Vec<_>>(), [10]);
    assert_eq!(t.take(1 << 16), [], "nothing new");
    t.tick(2);
    assert!(!t.out.wake, "no item, no wake");
    assert_eq!(t.open("other"), 2);
    assert!(t.out.wake, "a take came since the last wake");
    t.done();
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

/// One notice a row (spec/SURFACE.md 5.15): a window whose rows were all
/// made and removed hands up no notice, so it owes the main thread nothing
/// and Node wakes it for nothing (`main-wake.1`); a row made and removed
/// beside one that stays wakes it for the one that stays.
#[test]
fn n_wake_a_window_of_rows_made_and_removed_wakes_nothing() {
    let mut t = applied();
    t.take(1 << 16);
    // A row made and removed in one batch.
    let made = W { row: "s", ..w(1, 0, 2) };
    let gone = W { row: "s", remove: true, ..w(2, 0, 3) };
    assert_eq!(t.send(1, &[made, gone]), []);
    t.commits(0);
    assert!(!t.out.wake, "a window of a row made and removed wakes nothing");
    assert_eq!(items(&t.take(1 << 16)), [], "and its take gives nothing");
    // The same, beside a write to the row that stays: one notice, its wake.
    let made = W { row: "s", ..w(3, 0, 4) };
    let gone = W { row: "s", remove: true, ..w(4, 0, 5) };
    let stays = W { value: 2, ..w(5, 0, 6) };
    assert_eq!(t.send(1, &[made, gone, stays]), []);
    t.commits(0);
    assert!(t.out.wake, "the row that stays wakes the main thread");
    let got = items(&t.take(1 << 16));
    assert_eq!(got.iter().map(|i| i.0).collect::<Vec<_>>(), [7], "one notice item");
    t.done();
}

#[test]
fn n_wake_a_take_hands_its_items_in_order_and_whole() {
    let mut t = applied();
    let got = items(&t.take(1 << 16));
    let gained = |g: u16| [group_bytes(g), vec![1, 1]].concat();
    // One notice, with no bytes: nothing listens. Then the open's item:
    // its number, its id, the two runs and its one row.
    // Flags 0, an update (SHAPES 5.1's change type 0), and row 0.
    let notice = [group_bytes(0), vec![0, 0], position(1)].concat();
    let runs = [&[2u8][..], &[0, 0, 0x80, 0x10, 0, 0, 0, 0, 0, 0], &[0, 8, 0x80, 0x10, 1, 0, 0, 0, 0, 0]].concat();
    let opened = [vec![1], id().to_vec(), runs, vec![1]].concat();
    assert_eq!(got, [(3, gained(0)), (3, gained(1)), (7, notice.clone()), (10, opened.clone())]);
    // The same items, through a buffer that holds one at a time: each
    // but the last with kind 13's five bytes after it, so a take ends
    // with kind 13 when items remain, and a take without it left nothing
    // behind (SHAPES 10.3, kind 13).
    let mut t = applied();
    let lens: Vec<usize> = got.iter().map(|i| i.1.len() + 5).collect();
    let last = got.len() - 1;
    for (n, item) in got.iter().enumerate() {
        if n < last {
            let one = t.take(lens[n] + 5);
            assert_eq!(items(&one), [item.clone(), (13, vec![])]);
        } else {
            let one = t.take(lens[n]);
            assert_eq!(items(&one), core::slice::from_ref(item));
        }
    }
    assert_eq!(t.take(64), []);
    // Two items with room for both but not kind 13 after the second:
    // the take keeps room for kind 13 and stops after one, so kind 13
    // never comes alone.
    let mut t = applied();
    let one = t.take(lens[0] + lens[1] + 4);
    assert_eq!(items(&one), [got[0].clone(), (13, vec![])]);
    // The rest, with room for every item: no kind 13.
    let rest = t.take(1 << 16);
    assert_eq!(items(&rest), got[1..]);
    assert_eq!(t.take(64), []);
    // A buffer that cannot hold the next item, though empty, is the
    // caller's fault, after its record.
    let mut t = applied();
    let mut small = [0u8; 8];
    let r = catch_unwind(AssertUnwindSafe(|| {
        t.node.step(NodeIn::Line(LineCall::Take(&mut small)), &mut t.tape, &mut t.out)
    }));
    assert!(r.is_err());
    let events: Vec<_> = tape::read(&t.tape.buf).unwrap().iter().collect();
    assert!(matches!(events.last(), Some(tape::Event::Take { room: 8 })));
    // So is one that holds the first item whole but not kind 13 after
    // it, when items remain: kind 13 alone would say "more" for ever.
    let mut t = applied();
    let mut tight = vec![0u8; lens[0] + 4];
    let r = catch_unwind(AssertUnwindSafe(|| {
        t.node.step(NodeIn::Line(LineCall::Take(&mut tight)), &mut t.tape, &mut t.out)
    }));
    assert!(r.is_err());
    let events: Vec<_> = tape::read(&t.tape.buf).unwrap().iter().collect();
    let room = u64::try_from(lens[0] + 4).unwrap();
    assert!(matches!(events.last(), Some(tape::Event::Take { room: r }) if *r == room));
    t.done();
}

/// Takes into `room` bytes until a take ends without kind 13 (SHAPES
/// 10.7): each take's items, kind 13 left out. Each take fills at most
/// `room`, and kind 13 comes only at a take's end.
fn turn(t: &mut T, room: usize) -> Vec<Vec<(u8, Vec<u8>)>> {
    let mut takes = Vec::new();
    loop {
        let got = t.take(room);
        assert!(got.len() <= room);
        let mut got = items(&got);
        let more = got.last().is_some_and(|i| i.0 == 13);
        if more {
            got.pop();
        }
        assert!(got.iter().all(|i| i.0 != 13), "kind 13 only at a take's end");
        takes.push(got);
        if !more {
            return takes;
        }
        assert!(takes.len() < 1_000, "a turn that never ends");
    }
}

/// Where each entry of a kind 7 or kind 8 item's body ends, counted after
/// its group, read on their own from SHAPES 10.3 and 10.6: a notice is its
/// flags, its row, its version, its bytes when `listened` and flag bits 3
/// and 5 are clear, and with bit 2 the row before or 0; a kind 8 row is
/// its number, then 1, a version and bytes, or 0.
fn entry_ends(kind: u8, listened: bool, body: &[u8]) -> Vec<usize> {
    let entries = &body[18..];
    let mut r = wire::Reader::new(entries);
    let mut ends = Vec::new();
    while !r.is_done() {
        if kind == 7 {
            let flags = r.u8().unwrap();
            r.varint().unwrap();
            r.position().unwrap();
            if listened && flags & (Notice::SAME | Notice::GONE) == 0 {
                r.skip_value().unwrap();
            }
            if flags & Notice::BEFORE != 0 {
                if r.rest()[0] == 0 {
                    r.u8().unwrap();
                } else {
                    r.skip_value().unwrap();
                }
            }
        } else {
            r.varint().unwrap();
            if r.u8().unwrap() == 1 {
                r.position().unwrap();
                r.skip_value().unwrap();
            }
        }
        ends.push(entries.len() - r.rest().len());
    }
    ends
}

/// Each take of `takes` gives one item of `kind` for group 0, a part of
/// `whole`, the only item there is, whose entries end at `ends`: the most
/// whole entries that fit `room` with kind 13's 5 bytes after them, or the
/// rest whole once it fits (spec/SHELL.md 2.8).
fn greedy_parts(takes: &[Vec<(u8, Vec<u8>)>], kind: u8, whole: &[u8], ends: &[usize], room: usize) {
    let (g0, entries) = whole.split_at(18);
    assert_eq!(g0, group_bytes(0));
    let mut want = Vec::new();
    let mut at = 0;
    while at < entries.len() {
        let to = if 5 + 18 + entries.len() - at <= room {
            entries.len()
        } else {
            *ends.iter().filter(|&&e| e > at && 5 + 18 + e - at + 5 <= room).max().expect("a first entry that fits")
        };
        want.push(vec![(kind, [g0, &entries[at..to]].concat())]);
        at = to;
    }
    assert_eq!(takes, want, "room {room}");
}

/// Rows `a` to `l` of group 0's partition.
const ROWS: [&str; 12] = ["a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l"];

/// 24 rows of group 0's partition, `r` not among them, for 24 notices (one
/// a row a take, spec/SURFACE.md 5.15).
const ROWS24: [&str; 24] = [
    "a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l", "m", "n", "o", "p", "q", "s", "t", "u", "v", "w", "x",
    "y",
];

/// A cluster that has taken `applied()`'s items, then listens from the
/// next take, and has taken that.
fn listening() -> T {
    let mut t = applied();
    t.take(1 << 16);
    t.step(NodeIn::Line(LineCall::Listen { resource: 1, on: true, fields: &[0] }));
    t.take(1 << 16);
    t
}

/// The first part of a resource's notices (2.8, "A resource's notices told
/// in parts"): a take whose first item, a group's kind 7, does not fit
/// gives an item of the same kind and group with the most whole notices
/// that fit with kind 13 after them, then kind 13; the rest is the next
/// item, cut again while it does not fit. Joined, the parts are the item
/// a take with room gives. Here 24 records on 24 rows, while something
/// listens, so the notices carry their bytes and their bytes before (the
/// byte 0: each row is made in the take), and differ in length. Red before
/// the cut: the first take panicked.
#[test]
fn n_wake_a_group_s_notices_past_the_room_are_told_in_parts() {
    let make = || {
        let mut t = listening();
        let ws: Vec<W> = (1..=24u64)
            .map(|k| W {
                row: ROWS24[usize::try_from(k - 1).unwrap()],
                value: i32::try_from(k * k * 997).unwrap(),
                ..w(k, 0, k + 1)
            })
            .collect();
        assert_eq!(t.send(1, &ws), []);
        t.commit_all();
        t
    };
    let whole = items(&make().take(1 << 16));
    assert_eq!(whole.iter().map(|i| i.0).collect::<Vec<_>>(), [7]);
    let whole = &whole[0].1;
    let ends = entry_ends(7, true, whole);
    assert_eq!((ends.len(), ends.last().copied()), (24, Some(whole.len() - 18)), "24 notices, read to the end");
    for (room, least) in [(64, 6), (100, 3), (151, 2)] {
        let mut t = make();
        let takes = turn(&mut t, room);
        assert!(takes.len() >= least, "room {room}: cut in {} takes", takes.len());
        greedy_parts(&takes, 7, whole, &ends, room);
        assert_eq!(t.take(64), [], "nothing left");
    }
    // A room that holds it whole: one take, as before.
    let mut t = make();
    assert_eq!(turn(&mut t, whole.len() + 5), [vec![(7, whole.clone())]]);
}

/// A kind 8 item is told in parts as kind 7's: each part the group and
/// whole rows, each row once, in row number order across the parts. Here
/// listening goes off and on between two takes, and twelve rows written
/// before are written again. Red before the cut: the first take panicked.
#[test]
fn n_wake_a_kind_8_item_past_the_room_is_told_in_parts() {
    let make = || {
        let mut t = listening();
        let first: Vec<W> =
            (1..=12u64).map(|k| W { row: ROWS[usize::try_from(k - 1).unwrap()], ..w(k, 0, k + 1) }).collect();
        assert_eq!(t.send(1, &first), []);
        t.commit_all();
        t.take(1 << 16);
        t.step(NodeIn::Line(LineCall::Listen { resource: 1, on: false, fields: &[0] }));
        t.step(NodeIn::Line(LineCall::Listen { resource: 1, on: true, fields: &[0] }));
        let again: Vec<W> = (13..=24u64)
            .map(|k| W { row: ROWS[usize::try_from(k - 13).unwrap()], value: 7, ..w(k, 0, k + 1) })
            .collect();
        assert_eq!(t.send(1, &again), []);
        t.commit_all();
        t
    };
    let whole = items(&make().take(1 << 16));
    assert_eq!(whole.iter().map(|i| i.0).collect::<Vec<_>>(), [8]);
    let whole = &whole[0].1;
    let ends = entry_ends(8, true, whole);
    assert_eq!((ends.len(), ends.last().copied()), (12, Some(whole.len() - 18)), "12 rows, read to the end");
    for (room, least) in [(48, 4), (90, 2)] {
        let mut t = make();
        let takes = turn(&mut t, room);
        assert!(takes.len() >= least, "room {room}: cut in {} takes", takes.len());
        greedy_parts(&takes, 8, whole, &ends, room);
    }
}

/// A part takes the take's first item only: an item that fits a take on
/// its own still goes whole into the next take, and items after a part
/// come after it. A notice that does not fit with the item's head, its
/// group and kind 13 after it stays the caller's fault, after its record;
/// so does a first item of another kind, as before.
#[test]
fn n_wake_only_a_first_item_is_cut_and_one_notice_too_big_is_the_caller_s_fault() {
    // Group 1's loss (kind 3), group 0's 24 notices, then group 1's one:
    // the first take gives the loss alone, as group 0's notices do not
    // fit after it, and they are cut only once they come first; group 1's
    // item, which fits, comes whole after their last part.
    let make = || {
        let mut t = listening();
        let ws: Vec<W> =
            (1..=24u64).map(|k| W { row: ROWS24[usize::try_from(k - 1).unwrap()], ..w(k, 0, k + 1) }).collect();
        assert_eq!(t.send(1, &ws), []);
        t.commit_all();
        assert_eq!(t.send(1, &[w(25, 1, 1)]), []);
        t.commit_all();
        assert_eq!(t.lose(1), []);
        t
    };
    let whole = items(&make().take(1 << 16));
    assert_eq!(whole.iter().map(|i| i.0).collect::<Vec<_>>(), [3, 7, 7]);
    let room = whole[0].1.len() + 5 + whole[2].1.len() + 5 + 5;
    assert!(whole[1].1.len() + 5 > room, "group 0's notices do not fit whole");
    let mut t = make();
    let takes = turn(&mut t, room);
    assert_eq!(takes[0], [whole[0].clone()], "the loss alone: the notices after it wait, whole");
    let flat: Vec<(u8, Vec<u8>)> = takes[1..].concat();
    assert_eq!(flat.last(), Some(&whole[2]), "group 1's item whole, after group 0's last part");
    // Group 0's parts: each the group and whole notices, joined as they
    // were.
    let ends = entry_ends(7, true, &whole[1].1);
    let g0 = group_bytes(0);
    let mut joined = g0.clone();
    for (k, body) in &flat[..flat.len() - 1] {
        assert!(*k == 7 && body.starts_with(&g0) && body.len() > 18);
        joined.extend_from_slice(&body[18..]);
        assert!(ends.contains(&(joined.len() - 18)), "a part ends at a notice's end");
    }
    assert!(flat.len() > 2);
    assert_eq!(joined, whole[1].1);
    // One notice of a row of 300 bytes, with its bytes before, into a
    // room of 200: the caller's fault, after its record.
    let mut t = listening();
    assert_eq!(t.send(1, &[W { bytes: true, pad: 300, ..w(1, 0, 2) }]), []);
    t.commit_all();
    let mut buf = vec![0; 200];
    let (said, _) = fault(&mut t, NodeIn::Line(LineCall::Take(&mut buf)));
    assert!(said.contains("caller's fault") && said.contains("its first entry"), "{said}");
    let events: Vec<_> = tape::read(&t.tape.buf).unwrap().iter().collect();
    assert!(matches!(events.last(), Some(tape::Event::Take { room: 200 })), "{events:?}");
}

/// A read's operands: a count, then each key as a row-key list.
fn keys(list: &[&str]) -> Vec<u8> {
    let mut b = vec![u8::try_from(list.len()).unwrap()];
    for p in list {
        wire::change::put_steps(&mut b, &[Step::Text(p), Step::Text("r")]);
    }
    b
}

impl T {
    /// Call 6 on resource 1, in `form`, into 256 bytes: what it filled.
    fn read(&mut self, form: u8, operands: &[u8]) -> Vec<u8> {
        let mut buf = vec![0; 256];
        self.step(NodeIn::Line(LineCall::Read { resource: 1, form, operands, buf: &mut buf }));
        buf.truncate(usize::try_from(self.out.line).unwrap());
        buf
    }
}

#[test]
fn n_wake_reads_are_as_of_the_last_take_and_a_listen_brings_bytes() {
    let mut t = applied();
    let (p, q) = (part(0), part(1));
    // Before a take, the row was not there yet.
    assert_eq!(t.read(1, &keys(&[&p, &q])), [0, 0]);
    t.take(1 << 16);
    let mut value = Vec::new();
    put_value(&mut value, &Value::Int(1));
    let row = [vec![1, 0], position(1), value.clone()].concat();
    assert_eq!(t.read(1, &keys(&[&p, &q])), [row, vec![0]].concat());
    // By number: row 0 is that row; row 7 names no place.
    let mut key = Vec::new();
    wire::change::put_steps(&mut key, &[Step::Text(&p), Step::Text("r")]);
    assert_eq!(t.read(2, &[2, 0, 7]), [key, vec![1], position(1), value.clone(), vec![0]].concat());
    // A read that does not fit fills nothing.
    let mut tiny = [0u8; 2];
    t.step(NodeIn::Line(LineCall::Read { resource: 1, form: 1, operands: &keys(&[&p]), buf: &mut tiny }));
    assert_eq!(t.out.line, 0);
    // A listen: the next take switches, so the write after it carries its
    // bytes.
    t.step(NodeIn::Line(LineCall::Listen { resource: 1, on: true, fields: &[0] }));
    assert_eq!(t.out.line, 0);
    t.take(1 << 16);
    assert_eq!(t.send(1, &[W { value: 2, ..w(1, 0, 2) }]), []);
    t.commits(0);
    let mut two = Vec::new();
    put_value(&mut two, &Value::Int(2));
    // The row's first notice in the take has bit 2, and after its bytes
    // the row as the last take left it (SHAPES 10.6 field 5).
    let notice = [group_bytes(0), vec![Notice::BEFORE, 0], position(2), two, value].concat();
    assert_eq!(items(&t.take(1 << 16)), [(7, notice)]);
    t.done();
}

/// S6's kernel half (crates/kernel/DESIGN.md 6): while something listens,
/// a row's notice in a take, one a row (spec/SURFACE.md 5.15), has bit 2
/// and, after its bytes, the row as the last take left it, or the byte 0
/// for a row made in the take; it comes at its first record's place, with
/// its last record's version and bytes. A take after listening went off
/// and came back gives one kind 8 item in place of the group's notices:
/// each row they named, once, in row number order, with the version and
/// bytes of the last take, or 0 for no row (SHAPES 10.3, 10.6). The take
/// after it gives notices again.
#[test]
fn n_wake_a_row_s_first_notice_brings_its_bytes_before_and_listening_off_and_on_reads_again() {
    let mut t = applied();
    t.take(1 << 16);
    t.step(NodeIn::Line(LineCall::Listen { resource: 1, on: true, fields: &[0] }));
    assert!(items(&t.take(1 << 16)).iter().all(|i| i.0 != 8), "nothing changed in the window: no kind 8");
    let int = |n: i32| {
        let mut b = Vec::new();
        put_value(&mut b, &Value::Int(n));
        b
    };
    let g0 = group_bytes(0);
    // Row 0 is there as of the last take; row "s", row 1, is made.
    assert_eq!(t.send(1, &[W { value: 2, ..w(1, 0, 2) }, W { row: "s", value: 3, ..w(2, 0, 3) }]), []);
    t.commit_all();
    assert_eq!(t.send(1, &[W { value: 4, ..w(3, 0, 4) }]), []);
    t.commit_all();
    let b = Notice::BEFORE;
    let notices = [&g0[..], &[b, 0], &position(4), &int(4), &int(1), &[b, 1], &position(3), &int(3), &[0]].concat();
    assert_eq!(items(&t.take(1 << 16)), [(7, notices)]);
    // Off and on again between two takes: some of the window's records
    // may have been applied while nothing listened.
    t.step(NodeIn::Line(LineCall::Listen { resource: 1, on: false, fields: &[0] }));
    t.step(NodeIn::Line(LineCall::Listen { resource: 1, on: true, fields: &[0] }));
    let made = W { row: "t", value: 7, ..w(4, 0, 5) };
    assert_eq!(t.send(1, &[made, W { row: "s", value: 6, ..w(5, 0, 6) }, W { value: 5, ..w(6, 0, 7) }]), []);
    t.commit_all();
    let again = [&g0[..], &[0, 1], &position(4), &int(4), &[1, 1], &position(3), &int(3), &[2, 0]].concat();
    assert_eq!(items(&t.take(1 << 16)), [(8, again)], "rows 0 to 2, each once, as the last take left them");
    assert_eq!(t.send(1, &[W { value: 8, ..w(7, 0, 8) }]), []);
    t.commit_all();
    let notice = [&g0[..], &[b, 0], &position(8), &int(8), &int(5)].concat();
    assert_eq!(items(&t.take(1 << 16)), [(7, notice)], "notices again, from the rows as the kind 8 take left them");
    t.done();
}

/// A pass's operands (call 6, form 3): the cursor, then 1 and the
/// partition `p` as a row-key list of one step.
fn pass(cursor: u64, p: &str) -> Vec<u8> {
    let mut b = Vec::new();
    wire::num::put_varint(&mut b, cursor);
    b.push(1);
    wire::change::put_steps(&mut b, &[Step::Text(p)]);
    b
}

/// Row `row` of partition `p`'s key, as a row-key list.
fn row_key(p: &str, row: &str) -> Vec<u8> {
    let mut b = Vec::new();
    wire::change::put_steps(&mut b, &[Step::Text(p), Step::Text(row)]);
    b
}

/// The partitions of group 0's half, in letter order.
fn parts_0() -> Vec<String> {
    (b'a'..=b'z')
        .map(|c| String::from(char::from(c)))
        .filter(|p| wire::slot::slot_of(p.as_bytes(), 4095) < 2048)
        .collect()
}

impl T {
    /// Commits and applies each batch the last step proposed, as this
    /// copy leads each group.
    fn commit_all(&mut self) {
        self.apply_all(&self.proposed());
    }

    /// Commits and applies `batches`, each a group's, as this copy leads
    /// each group: every entry of its group up to them.
    fn apply_all(&mut self, batches: &[(u16, Vec<u8>)]) {
        let mut groups: Vec<u16> = batches.iter().map(|b| b.0).collect();
        groups.dedup();
        for g in groups {
            self.ack(T::key(g));
        }
    }

    /// Call 6 on resource 1, in form 3, into `room` bytes: what it filled.
    fn pass_in(&mut self, operands: &[u8], room: usize) -> Vec<u8> {
        let mut buf = vec![0; room];
        self.step(NodeIn::Line(LineCall::Read { resource: 1, form: 3, operands, buf: &mut buf }));
        buf.truncate(usize::try_from(self.out.line).unwrap());
        buf
    }
}

/// Call 6's form 3 over one partition (server/derive/DESIGN.md 1.2): the
/// partition's rows alone, each 1, its key, then as form 1 gives it, from
/// its group, in the order places were given, as of the last take; then 0
/// and the place to go on from, 0 once done. A room gives as many whole
/// rows as fit with the longest end, 6 bytes; a room that holds not even
/// the first fills nothing.
#[test]
fn n_wake_a_pass_gives_one_partition_s_rows_and_where_to_go_on() {
    let mut t = T::cluster();
    t.gain(0, 1);
    t.gain(1, 1);
    t.client(1);
    let halves = parts_0();
    let (p, q, none, z) = (halves[0].clone(), halves[1].clone(), halves[2].clone(), part(1));
    // Each write on a stream of its own, so none waits on another.
    let at = |part: &str, row: &'static str, ask: u64| W { part: part.into(), row, stream: 5 + ask, ..w(ask, 0, 1) };
    let asks = [at(&p, "a", 0), at(&q, "r", 1), at(&p, "b", 2), at(&z, "r", 3), at(&p, "c", 4)];
    assert_eq!(t.send(1, &asks), []);
    t.commit_all();
    // Before a take, no row was there yet.
    assert_eq!(t.read(3, &pass(0, &p)), [0, 0]);
    t.take(1 << 16);
    // Each row as form 1 reads it by key, after a 1 and its key.
    let by_key = |t: &mut T, part: &str, row: &str| {
        let got = t.read(1, &[vec![1], row_key(part, row)].concat());
        assert_eq!(got[0], 1, "{part}/{row} is there");
        [vec![1], row_key(part, row), got[1..].to_vec()].concat()
    };
    let rows: Vec<Vec<u8>> = ["a", "b", "c"].iter().map(|r| by_key(&mut t, &p, r)).collect();
    let z_row = by_key(&mut t, &z, "r");
    assert_eq!(t.read(3, &pass(0, &p)), [rows.concat(), vec![0, 0]].concat());
    // A partition of group 1's half is read from group 1.
    assert_eq!(t.read(3, &pass(0, &z)), [z_row, vec![0, 0]].concat());
    // A partition with no row, and a cursor past every place, or past a
    // `u32`, end the pass at once.
    assert_eq!(t.read(3, &pass(0, &none)), [0, 0]);
    assert_eq!(t.read(3, &pass(1000, &p)), [0, 0]);
    assert_eq!(t.read(3, &pass(1 << 40, &p)), [0, 0]);
    // A room that holds one row and the longest end: each pass gives one
    // row, then the place of the next row of the partition, past `q`'s;
    // the last gives 0. Places count from 0 in the order given: a, q, b, c.
    let len = rows[0].len();
    assert!(rows.iter().all(|r| r.len() == len));
    let mut cursor = 0;
    for (n, (row, next)) in rows.iter().zip([2u8, 3, 0]).enumerate() {
        let got = t.pass_in(&pass(cursor, &p), len + 6);
        assert_eq!(got, [row.clone(), vec![0, next]].concat(), "pass {n}");
        cursor = u64::from(next);
    }
    // A room a byte short of the first row and the longest end fills
    // nothing, though the row alone would fit.
    assert_eq!(t.pass_in(&pass(0, &p), len + 5), []);
    // As of the last take: a row written, committed and applied since is
    // not in the pass until the next take.
    assert_eq!(t.send(1, &[at(&p, "d", 5)]), []);
    t.commit_all();
    assert_eq!(t.read(3, &pass(0, &p)), [rows.concat(), vec![0, 0]].concat());
    t.take(1 << 16);
    let d = by_key(&mut t, &p, "d");
    assert_eq!(t.read(3, &pass(0, &p)), [rows.concat(), d, vec![0, 0]].concat());
    t.done();
}

/// Call 6's form 3 over the whole resource and form 4 (SHAPES 10.1; the
/// kernel's DESIGN 6): every row there as of the last take, group 0's
/// places in the order given, then group 1's, each as a pass over one
/// partition gives it; a cursor names a place by its index in its group's
/// order, plus 2^32 for group 1, and one of group 2 or past ends the pass
/// at once. The count is the rows there as of the last take, both groups'.
#[test]
fn n_wake_a_pass_over_the_whole_resource_and_a_count() {
    let mut t = T::cluster();
    t.gain(0, 1);
    t.gain(1, 1);
    t.client(1);
    let halves = parts_0();
    let (p, q, z) = (halves[0].clone(), halves[1].clone(), part(1));
    let at = |part: &str, row: &'static str, ask: u64| W { part: part.into(), row, stream: 5 + ask, ..w(ask, 0, 1) };
    let asks = [at(&p, "a", 0), at(&q, "r", 1), at(&p, "b", 2), at(&z, "r", 3)];
    assert_eq!(t.send(1, &asks), []);
    t.commit_all();
    let count = |t: &mut T| wire::Reader::new(&t.read(4, &[])).varint().unwrap();
    let whole = |cursor: u64| {
        let mut b = Vec::new();
        wire::num::put_varint(&mut b, cursor);
        b.push(0);
        b
    };
    // Before a take, no row was there yet.
    assert_eq!((t.read(3, &whole(0)), count(&mut t)), (vec![0, 0], 0));
    t.take(1 << 16);
    assert_eq!(count(&mut t), 4);
    let by_key = |t: &mut T, part: &str, row: &str| {
        let got = t.read(1, &[vec![1], row_key(part, row)].concat());
        assert_eq!(got[0], 1, "{part}/{row} is there");
        [vec![1], row_key(part, row), got[1..].to_vec()].concat()
    };
    // Group 0's places in the order given, a, q's r, b; then group 1's.
    let rows = [by_key(&mut t, &p, "a"), by_key(&mut t, &q, "r"), by_key(&mut t, &p, "b"), by_key(&mut t, &z, "r")];
    assert_eq!(t.read(3, &whole(0)), [rows.concat(), vec![0, 0]].concat());
    // A room that holds one row and the longest end: each pass gives one
    // row, then its cursor; group 1's first place is 2^32.
    let room = rows.iter().map(Vec::len).max().unwrap() + 6;
    let mut cursor = 0;
    for (n, (row, next)) in rows.iter().zip([1, 2, 1 << 32, 0]).enumerate() {
        let got = t.pass_in(&whole(cursor), room);
        let mut end = vec![0];
        wire::num::put_varint(&mut end, next);
        assert_eq!(got, [row.clone(), end].concat(), "pass {n}");
        cursor = next;
    }
    // A place past its group's places goes on at the next group's first;
    // a group past the resource's ends the pass at once.
    assert_eq!(t.read(3, &whole(1000)), [rows[3].clone(), vec![0, 0]].concat());
    assert_eq!(t.read(3, &whole((1 << 32) + 1)), [0, 0]);
    assert_eq!(t.read(3, &whole(2 << 32)), [0, 0]);
    // A room that holds not even the first row fills nothing.
    assert_eq!(t.pass_in(&whole(0), rows[0].len() + 5), []);
    // As of the last take: a row made since counts from the next take.
    assert_eq!(t.send(1, &[at(&q, "s", 4)]), []);
    t.commit_all();
    assert_eq!(count(&mut t), 4);
    t.take(1 << 16);
    assert_eq!(count(&mut t), 5);
    // A row the open window holds changed reads as the last take left it,
    // in a pass over the whole resource as by key: its saved copy, with
    // its version and bytes, until the next take.
    let s = by_key(&mut t, &q, "s");
    let whole_pass = |t: &mut T| t.read(3, &whole(0));
    let before = [rows[0].clone(), rows[1].clone(), rows[2].clone(), s, rows[3].clone(), vec![0, 0]].concat();
    assert_eq!(whole_pass(&mut t), before);
    assert_eq!(t.send(1, &[W { value: 9, ..at(&p, "a", 5) }]), []);
    t.commit_all();
    assert_eq!(whole_pass(&mut t), before, "row a was changed since the take, and reads as then");
    assert_eq!(count(&mut t), 5);
    t.take(1 << 16);
    let after = whole_pass(&mut t);
    assert_eq!(after.len(), before.len());
    assert_ne!(after, before, "the next take shows row a changed");
    assert_eq!(after[after.len() - 2..], [0, 0]);
    t.done();
}

/// Call 6's form 5 (server/derive/DESIGN.md 2.4): each stream of one name
/// part with an applied mark, group 0's then group 1's, as its output slot,
/// the stream and the mark; committed marks only (`srchi-marks.14`), as
/// they stand at the call, with no take since. Another name part's
/// streams, and a plain stream with the name part's bits, are not read.
#[test]
fn n_wake_a_marks_read_gives_a_name_part_s_streams_as_they_stand() {
    const H: u64 = 0x2a;
    let mut t = T::cluster();
    t.gain(0, 1);
    t.gain(1, 1);
    t.client(1);
    // A deriver's numbers are q * 256 + w (server/derive/DESIGN.md 2.4):
    // record 1's first write, and record 1's bare mark, w = 255.
    let first = |ask: u64, number: u64| W { before: 0, ..w(ask, 0, number) };
    let asks = [
        W { marked: true, stream: H << 12 | 3, ..first(0, 256) },
        W { mark: true, slot: 4095, check: None, resource: id(), stream: H << 12 | 9, ..first(1, 511) },
        W { marked: true, stream: (H + 1) << 12 | 3, ..first(2, 256) },
        W { stream: H << 12 | 4, ..w(3, 0, 1) },
    ];
    assert_eq!(t.send(1, &asks), []);
    let name = H.to_le_bytes();
    let batches = t.proposed();
    assert_eq!(t.read(5, &name), [], "nothing committed yet");
    t.apply_all(&batches);
    let mut want = Vec::new();
    wire::num::put_u16(&mut want, wire::slot::slot_of(part(0).as_bytes(), 4095));
    wire::num::put_u64(&mut want, 1 << 63 | H << 12 | 3);
    wire::num::put_varint(&mut want, 256);
    wire::num::put_u16(&mut want, 4095);
    wire::num::put_u64(&mut want, 1 << 63 | H << 12 | 9);
    wire::num::put_varint(&mut want, 511);
    assert_eq!(t.read(5, &name), want);
    // A room too small for them fills nothing (server/derive/DESIGN.md 7.2
    // item 7: the same as a name part with none).
    let mut small = vec![0; want.len() - 1];
    t.step(NodeIn::Line(LineCall::Read { resource: 1, form: 5, operands: &name, buf: &mut small }));
    assert_eq!(t.out.line, 0);
    t.done();
}

/// DESIGN 2.2, "The key index's hash, keyed": each group Node makes
/// hashes its key index by its own key, made from the life's key (`index_key`), the
/// resource's id and the group's number; another life's key makes others.
#[test]
fn each_group_node_makes_hashes_by_a_key_from_the_lifes_key() {
    let life = kernel::index::Key::new([0x5e; 16]);
    let mut t = T::made(&NodeOpts { index_key: life, ..OPTS });
    assert_eq!(t.open(NAME), 1);
    for g in 0..2 {
        let (group, _) = t.node.group(1, g).unwrap();
        assert_eq!(group.opts().key, life.group(&id(), g), "group {g}");
        assert_ne!(group.opts().key, OPTS.index_key.group(&id(), g), "group {g} under another life's key");
    }
}

#[test]
fn n_wake_an_open_gives_one_number_a_name_and_a_close_forgets_it() {
    let mut t = T::cluster();
    assert_eq!(t.open(NAME), 1, "the same name, the same number");
    assert_eq!(t.open("other"), 2);
    assert_eq!((t.node.resource(NAME), t.node.resource("none")), (Some(1), None));
    let (g, _) = t.node.group(1, 1).unwrap();
    assert_eq!((g.opts().resource, g.opts().slots, g.opts().held), (id(), 4096, (2048, 2048)));
    t.step(NodeIn::Line(LineCall::Close { resource: 1 }));
    assert!(t.node.resource(NAME).is_none() && t.node.group(1, 0).is_none());
    assert_eq!(t.open(NAME), 3, "a number is never used again");
    // A close of a resource not open and a listen to one are the
    // caller's faults; the rows after this one hold the rest.
    for bad in [
        NodeIn::Line(LineCall::Close { resource: 1 }),
        NodeIn::Line(LineCall::Listen { resource: 1, on: true, fields: &[0] }),
    ] {
        let r = catch_unwind(AssertUnwindSafe(|| t.node.step(bad, &mut t.tape, &mut t.out)));
        assert!(r.is_err());
    }
    t.done();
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

/// N-wake's caller's faults (finding S6): a read of a resource not open, a
/// read whose operands do not read, a read of no form from 1 to 5, a pass
/// over a partition of more than one step, and a marks read of a name part
/// past 51 bits. Each panics after its record, the input whole as the
/// step's one event. A read whose operands or form the tape's reader
/// refuses leaves a tape that does not read: the line checks each call
/// with that reader before the step, so only a caller past the line meets
/// it (spec/RECORDER.md 2.1).
#[test]
fn n_wake_the_caller_s_faults_panic_after_their_record() {
    let (p, q) = (part(0), part(1));
    let mut pass = vec![0, 1];
    wire::change::put_steps(&mut pass, &[Step::Text(&p), Step::Text("r")]);
    let mark = (1u64 << 51).to_le_bytes().to_vec();
    // The resource, the form, the operands, what the panic says, and
    // whether the tape still reads.
    let reads: [(u64, u8, Vec<u8>, &str, bool); 9] = [
        (9, 1, keys(&[&p]), "a read of a resource not open", true),
        (9, 2, vec![1, 0], "a read of a resource not open", true),
        (1, 1, vec![1], "operands that do not read", false),
        (1, 1, [keys(&[&p, &q]), vec![0]].concat(), "operands that do not read", false),
        (1, 2, vec![2, 0], "operands that do not read", false),
        (1, 6, vec![0], "a read in form 6", false),
        (1, 0, vec![0], "a read in form 0", false),
        (1, 3, pass, "a pass over a partition of 2 steps", true),
        (1, 5, mark, "past 51 bits", false),
    ];
    for (resource, form, operands, says, reads) in reads {
        let mut t = applied();
        let mut buf = vec![0; 256];
        let call = LineCall::Read { resource, form, operands: &operands, buf: &mut buf };
        let (said, grew) = fault(&mut t, NodeIn::Line(call));
        assert!(said.contains(says), "form {form}: {said}");
        let mut want = Vec::new();
        tape::put_event(&mut want, &tape::Event::Read { resource, room: 256, form, operands: &operands });
        assert_eq!(grew, want, "form {form}: the step's one event is the read, whole");
        assert_eq!(tape::read(&t.tape.buf).is_ok(), reads, "form {form}");
    }
}

#[cfg(feature = "switch")]
#[test]
fn n1_route_forward_1_off_bites() {
    bites("route-forward.1", "n_refuse_with_no_leader_known_at_once");
}

#[cfg(feature = "switch")]
#[test]
fn n2_route_forward_2_off_bites() {
    bites("route-forward.2", "n_relay_a_moved_keeps_its_where_and_no_copy_goes_again");
}

#[cfg(feature = "switch")]
#[test]
fn n3_route_forward_3_off_bites() {
    bites("route-forward.3", "n_relay_a_deadline_answers_unknown");
    bites("route-forward.3", "n_relay_the_leader_s_link_down_answers_unknown_at_once");
}

#[cfg(feature = "switch")]
#[test]
fn n4_client_sessions_14_off_bites() {
    bites("client-sessions.14", "n_relay_a_moved_keeps_its_where_and_no_copy_goes_again");
}

#[cfg(feature = "switch")]
#[test]
fn n5_slot_table_3_off_bites() {
    bites("slot-table.3", "n_refuse_the_judge_s_refusals_go_out");
}

#[cfg(feature = "switch")]
#[test]
fn n7_main_wake_1_off_bites() {
    bites("main-wake.1", "n_wake_once_the_main_thread_has_taken_since_the_last");
}

// The rows of S3's review (server/DESIGN.md 5.3): each catches a mistake
// the rows above let through, or holds a fix the review asked for.

/// An `ASK` write's message: ask `ask`, a check when given, field 3
/// `resource`, number `number`, floor `floor`, number before `before` and
/// call id `call` in stream 5, and a write of `value` to `[part, "r"]`.
#[allow(clippy::too_many_arguments)]
fn ask_bytes(
    ask: u64,
    check: Option<(&str, u8, u64)>,
    resource: [u8; 16],
    number: u64,
    floor: u64,
    before: u64,
    call: u64,
    part: &str,
    value: &[u8],
) -> Vec<u8> {
    let head = AskHead {
        ask,
        kind: AskKind::Write,
        resource,
        check: check.map(|(name, version, incarnation)| Check { name, version, incarnation }),
        stream: 5,
        number,
        floor,
        copy: 0,
        call_id: call,
        time_left: 1000,
        before,
        stage: 0,
        path: NO_PATH,
        count: 1,
    };
    let mut out = Vec::new();
    let at = begin_ask(&mut out, &head);
    put_ask_write(&mut out, Type::Update, &[Step::Text(part), Step::Text("r")], &[], None, Some(value), Guard::None);
    end_message(&mut out, at, 0).unwrap();
    out
}

/// A message `make` writes, `cap` bytes long: `make` is given a length to
/// fill, and the search moves it until the message is exactly `cap`.
fn exactly(cap: usize, make: impl Fn(usize) -> Vec<u8>) -> Vec<u8> {
    let mut len = cap - 200;
    loop {
        let m = make(len);
        match m.len().cmp(&cap) {
            core::cmp::Ordering::Equal => return m,
            core::cmp::Ordering::Less => len += cap - m.len(),
            core::cmp::Ordering::Greater => len -= m.len() - cap,
        }
    }
}

/// A client's write whose message is the frame's cap: ask number 5, no
/// check.
fn big_write() -> Vec<u8> {
    let p = part(0);
    exactly(usize::try_from(frame::CAP).unwrap(), |len| {
        let mut v = Vec::new();
        put_value(&mut v, &Value::Text("x".repeat(len)));
        ask_bytes(5, None, id(), 1, 0, 0, 1, &p, &v)
    })
}

/// A follower that knows `PEER` leads group 0 and has forwarded 128 copies
/// on member link 2, so its next ask number there takes two bytes; then a
/// client's write alone in a frame at the cap. The frames it sent on link
/// 2 in those two steps.
fn over_cap() -> (T, Vec<Vec<u8>>) {
    let mut t = T::cluster();
    t.peer_leads(0);
    t.member(2, PEER);
    t.client(1);
    let small: Vec<W> = (0..128u64).map(|k| W { stream: 100 + k, ..w(k, 0, 1).plain() }).collect();
    assert_eq!(t.send(1, &small).len(), 128);
    let mut to_leader = vec![t.frame_to(2)];
    assert_eq!(t.frame(1, &framed(&big_write(), 1)), [], "the client's frame is at the cap, not past it");
    to_leader.extend(t.out.frames.iter().filter(|(l, _)| *l == 2).map(|(_, f)| f.clone()));
    (t, to_leader)
}

/// Finding 1 of S3's review: a forwarded copy never passes the frame's cap;
/// one that would is refused at once, `moved` to the leader known, takes
/// no ask number on the member link and keeps no entry.
#[test]
fn r19_a_copy_too_big_to_forward_is_refused_at_once() {
    let (mut t, _) = over_cap();
    for (link, f) in &t.out.frames {
        assert_eq!(frame::read(f, frame::CAP).err(), None, "Node sent a frame past the cap on link {link}");
    }
    assert_eq!(t.sent(), [a(1, 5, MOVED).to("peer:2").sent()]);
    // The next copy forwarded takes number 128: the refused one took none.
    let next = t.send(1, &[W { stream: 300, ..w(6, 0, 1).plain() }]);
    assert_eq!(next, [Sent::Q(Q { stream: 300, ..qq(2, 128, 1) })]);
    t.done();
}

/// Finding 1's harm, seen from the leader: it takes every frame the
/// follower sends on their member link, the copy after the 128th too, and
/// keeps the link up.
#[test]
fn r19b_the_leader_keeps_the_member_link_up() {
    let (mut t, mut to_leader) = over_cap();
    assert_eq!(t.send(1, &[W { stream: 300, ..w(6, 0, 1).plain() }]).len(), 1);
    to_leader.push(t.frame_to(2));
    let mut p = T::peer();
    p.gain(0, 1);
    p.member(4, [1; 16]);
    for f in &to_leader {
        assert_eq!(p.frame(4, f), [], "the leader closed the member link");
    }
    assert_eq!(p.node.asks().count(), 1, "the leader read the copy after the 128th");
    t.done();
    p.done();
}

/// The recheck of S3's fixes: a copy whose message is exactly the frame's
/// cap is forwarded, since the cap itself is legal (`frame::read` refuses
/// only a frame past it); the forward's frame body is the cap, to the byte.
#[test]
fn r19d_a_copy_at_the_cap_is_forwarded() {
    let mut t = T::cluster();
    t.peer_leads(0);
    t.member(2, PEER);
    t.client(1);
    assert_eq!(t.frame(1, &framed(&big_write(), 1)), []);
    let f = t.frame_to(2);
    let read = frame::read(&f, frame::CAP).unwrap();
    assert_eq!(read.head.len, frame::CAP);
    assert_eq!(read.messages().count(), 1);
    t.done();
}

/// A relayed answer that would pass the frame's cap goes back as `unknown`,
/// with field 12, never sealed past the cap.
#[test]
fn r19c_a_relayed_answer_past_the_cap_goes_back_as_unknown() {
    let mut t = T::cluster();
    t.peer_leads(0);
    t.member(2, PEER);
    t.client(1);
    assert_eq!(t.send(1, &[w(7, 0, 1)]), [q(2, 0, 1)]);
    // The leader's `moved` fills its frame to the cap with a long `where`.
    let moved = exactly(usize::try_from(frame::CAP).unwrap(), |len| answer_msg(0, MOVED, None, Some(&"x".repeat(len))));
    // Raft's word stands: field 12 names `PEER`.
    assert_eq!(t.messages(2, &moved), [a(1, 7, UNKNOWN).hints(PEER_0).sent()]);
    t.done();
}

/// Finding 2 of S3's review: a relayed `moved` that names this server
/// before its `Gained` makes neither the refusal nor field 12 say it leads:
/// Raft's word, `PEER`, stands.
#[test]
fn r21_a_relayed_moved_naming_this_server_names_no_leader_before_its_gain() {
    let mut t = T::cluster();
    t.peer_leads(0);
    t.member(2, PEER);
    t.client(1);
    assert_eq!(t.send(1, &[w(7, 0, 1)]), [q(2, 0, 1)]);
    // `PEER` hands the group to this server, whose `Gained` has not come.
    let back = t.messages(2, &answer_msg(0, MOVED, None, Some("me:1")));
    assert_eq!(back, [a(1, 7, MOVED).to("me:1").hints(PEER_0).sent()]);
    // The client's next copy here goes to `PEER` again.
    assert_eq!(t.send(1, &[W { copy: 1, ..w(8, 0, 1) }]), [Sent::Q(Q { copy: 1, ..qq(2, 1, 1) })]);
    // Its `Gained` comes: now the hint names this server.
    t.gain(0, 2);
    assert_eq!(t.send(1, &[W { kind: AskKind::Hint, ..w(9, 0, 1) }]), [a(1, 9, DONE).hints(ME_0).sent()]);
    t.done();
}

/// Finding 10 (b) of S3's review: a deadline made before the first tick of
/// a life counts from that tick, so the first tick does not answer a copy
/// that has had no time.
#[test]
fn r20_a_deadline_made_before_the_first_tick_counts_from_it() {
    let mut t = T::cluster();
    t.peer_leads(0);
    t.member(2, PEER);
    t.client(1);
    assert_eq!(t.send(1, &[w(7, 0, 1)]), [q(2, 0, 1)]);
    assert_eq!(t.tick(10_000), [], "the first tick of a life answered unknown");
    // A deadline made after the first tick counts from the last tick.
    assert_eq!(t.send(1, &[w(8, 0, 2)]), [q(2, 1, 2)]);
    assert_eq!(t.tick(10_999), []);
    assert_eq!(t.tick(11_000), [a(1, 7, UNKNOWN).hints(PEER_0).sent(), a(1, 8, UNKNOWN).hints(PEER_0).sent()]);
    t.done();
}

#[test]
fn r01_the_forwarded_copy_is_the_client_s_but_fields_1_3_and_4() {
    let mut t = T::cluster();
    t.peer_leads(0);
    t.member(2, PEER);
    t.client(1);
    let mut v = Vec::new();
    put_value(&mut v, &Value::Int(9));
    let p = part(0);
    // Number 6, floor 2, number before 4 and call id 300, two bytes in
    // field 19: every field but 1, 3 and 4, and flag bit 0, goes on as it
    // came.
    t.messages(1, &ask_bytes(7, Some((NAME, 1, 0)), [0; 16], 6, 2, 4, 300, &p, &v));
    let want = ask_bytes(0, None, id(), 6, 2, 4, 300, &p, &v);
    assert_eq!(t.out.frames.len(), 1);
    let (link, f) = &t.out.frames[0];
    assert_eq!(*link, 2);
    assert_eq!(&f[12..], &want[..], "the forwarded copy's bytes");
    t.done();
}

#[test]
fn r02_a_close_drops_its_relays_with_no_answer() {
    let mut t = T::cluster();
    t.peer_leads(0);
    t.member(2, PEER);
    t.client(1);
    assert_eq!(t.tick(1), []);
    assert_eq!(t.send(1, &[w(7, 0, 1)]), [q(2, 0, 1)]);
    t.step(NodeIn::Line(LineCall::Close { resource: 1 }));
    assert_eq!(t.sent(), []);
    assert_eq!(t.tick(5000), [], "a deadline of a relay of a resource closed");
    assert_eq!(t.messages(2, &answer_msg(0, DONE, Some(3), None)), []);
    t.done();
}

#[test]
fn r03_a_relayed_moved_after_a_gain_leaves_this_copy_the_leader_known() {
    let mut t = T::cluster();
    t.peer_leads(0);
    t.member(2, PEER);
    t.client(1);
    assert_eq!(t.send(1, &[w(7, 0, 1)]), [q(2, 0, 1)]);
    t.gain(0, 2);
    let back = t.messages(2, &answer_msg(0, MOVED, None, Some("other:3")));
    assert_eq!(back, [a(1, 7, MOVED).to("other:3").hints(ME_0).sent()]);
    t.done();
}

#[test]
fn r04_an_answer_ends_only_the_entry_of_its_own_link() {
    let mut t = T::cluster();
    t.peer_leads(0);
    t.member(2, PEER);
    t.member(3, OTHER);
    t.client(1);
    assert_eq!(t.send(1, &[w(7, 0, 1)]), [q(2, 0, 1)]);
    assert_eq!(t.messages(3, &answer_msg(0, DONE, Some(3), None)), [], "OTHER's answer 0 is not link 2's");
    assert_eq!(t.messages(2, &answer_msg(0, DONE, Some(3), None)), [a(1, 7, DONE).version(3).hints(PEER_0).sent()]);
    t.done();
}

/// A partition whose slot is `slot`.
fn part_at(slot: u16) -> String {
    (0u32..).map(|n| format!("p{n}")).find(|p| wire::slot::slot_of(p.as_bytes(), 4095) == slot).unwrap()
}

#[test]
fn r05_slots_2047_and_2048_go_to_groups_0_and_1() {
    let mut t = T::cluster();
    t.gain(0, 1);
    t.gain(1, 1);
    t.client(1);
    assert_eq!(t.send(1, &[W { part: part_at(2047), ..w(0, 0, 1) }]), []);
    assert_eq!(t.proposed().iter().map(|p| p.0).collect::<Vec<_>>(), [0]);
    assert_eq!(t.send(1, &[W { part: part_at(2048), stream: 6, ..w(1, 0, 1) }]), []);
    assert_eq!(t.proposed().iter().map(|p| p.0).collect::<Vec<_>>(), [1]);
    t.done();
}

#[test]
fn r06_a_relayed_wrong_cluster_goes_back_without_field_12() {
    let mut t = T::cluster();
    t.peer_leads(0);
    t.member(2, PEER);
    t.client(1);
    assert_eq!(t.send(1, &[w(7, 0, 1)]), [q(2, 0, 1)]);
    assert_eq!(t.messages(2, &answer_msg(0, WRONG_CLUSTER, None, None)), [a(1, 7, WRONG_CLUSTER).sent()]);
    t.done();
}

#[test]
fn r07_a_batch_carries_the_last_tick_s_wall_clock() {
    let mut t = T::cluster();
    t.tick(5);
    t.gain(0, 1);
    t.client(1);
    assert_eq!(t.send(1, &[w(0, 0, 1)]), []);
    let b = t.proposed().remove(0).1;
    // SHAPES 5.3: length 4, resource 16, group 2, term 8, base 8, time 8.
    assert_eq!(b[38..46], 1_700_000_000_005u64.to_le_bytes());
    t.done();
}

#[test]
fn r08_an_apply_s_notice_wakes_the_main_thread() {
    let mut t = applied();
    t.take(1 << 16);
    assert_eq!(t.send(1, &[W { value: 2, ..w(1, 0, 2) }]), []);
    assert!(!t.out.wake);
    // Its row durable: not yet committed.
    t.durable();
    assert!(!t.out.wake);
    // Committed and applied in one step.
    t.commits(0);
    assert!(t.out.wake, "a notice made since the last take wakes the main thread");
    t.done();
}

#[test]
fn r09_a_loss_queues_its_kind_3_item_with_the_term_it_led_in() {
    let mut t = T::cluster();
    t.gain(0, 1);
    t.take(1 << 16);
    // The loss comes in term 2; its item names term 1.
    t.lose(0);
    assert!(t.out.wake);
    assert_eq!(items(&t.take(1 << 16)), [(3, [group_bytes(0), vec![0, 1]].concat())]);
    t.done();
}

/// Both groups led in term 1, a write applied in each.
fn both() -> T {
    let mut t = T::cluster();
    t.gain(0, 1);
    t.gain(1, 1);
    t.client(1);
    assert_eq!(t.send(1, &[w(0, 0, 1), W { stream: 6, ..w(1, 1, 1) }]), []);
    let batches = t.proposed();
    assert_eq!(batches.iter().map(|b| b.0).collect::<Vec<_>>(), [0, 1]);
    t.apply_all(&batches);
    t
}

#[test]
fn r10_a_row_of_group_1_counts_and_reads_by_key_and_by_number() {
    let mut t = both();
    let got = items(&t.take(1 << 16));
    let opened = got.iter().find(|i| i.0 == 10).expect("a kind 10 item");
    assert_eq!(*opened.1.last().unwrap(), 2, "the open's item counts both rows");
    let one = t.read(1, &keys(&[&part(1)]));
    assert_eq!(one.first(), Some(&1), "group 1's row by key");
    let row = wire::Reader::new(&one[1..]).varint().unwrap();
    let mut ops = vec![1u8];
    wire::num::put_varint(&mut ops, row);
    let mut key = Vec::new();
    wire::change::put_steps(&mut key, &[Step::Text(&part(1)), Step::Text("r")]);
    let mut value = Vec::new();
    put_value(&mut value, &Value::Int(1));
    assert_eq!(t.read(2, &ops), [key, vec![1], position(1), value].concat(), "group 1's row by number");
    t.done();
}

#[test]
fn r11_a_read_that_just_fits_fills_its_buffer() {
    let mut t = applied();
    t.take(1 << 16);
    let ops = keys(&[&part(0)]);
    let full = t.read(1, &ops);
    assert!(full.len() > 1);
    let mut exact = vec![0u8; full.len()];
    t.step(NodeIn::Line(LineCall::Read { resource: 1, form: 1, operands: &ops, buf: &mut exact }));
    assert_eq!(t.out.line, u64::try_from(full.len()).unwrap());
    assert_eq!(exact, full);
    t.done();
}

#[test]
fn r13_a_resource_held_and_applied_alone_wakes_the_main_thread() {
    // Under `Inside` the open holds both groups, applied at 0, in its step.
    let mut t = T::cluster();
    assert!(t.out.wake, "both groups held and applied");
    assert_eq!(items(&t.take(1 << 16)).iter().map(|i| i.0).collect::<Vec<_>>(), [10]);
    t.done();
}

#[test]
fn r15_answers_past_the_frame_cap_go_in_more_frames() {
    let mut t = T::cluster();
    t.client(1);
    let hint = W { kind: AskKind::Hint, ..w(0, 0, 1) };
    let n = 20_000u64;
    let bytes: Vec<u8> = (0..n).flat_map(|k| W { ask: k, ..hint.clone() }.bytes()).collect();
    let sent = t.messages(1, &bytes);
    assert!(t.out.frames.len() >= 2, "{} frames", t.out.frames.len());
    let asks: Vec<u64> = sent
        .iter()
        .map(|s| match s {
            Sent::A(a) => a.ask,
            Sent::Q(_) => panic!("a forward"),
        })
        .collect();
    assert_eq!(asks, (0..n).collect::<Vec<_>>());
    t.done();
}

#[test]
fn r18_a_listen_switches_both_groups() {
    let mut t = both();
    t.take(1 << 16);
    t.step(NodeIn::Line(LineCall::Listen { resource: 1, on: true, fields: &[0] }));
    t.take(1 << 16);
    assert_eq!(t.send(1, &[W { value: 2, stream: 6, ..w(2, 1, 2) }]), []);
    t.commits(1);
    let mut two = Vec::new();
    put_value(&mut two, &Value::Int(2));
    let got = items(&t.take(1 << 16));
    assert_eq!(got.len(), 1);
    assert_eq!((got[0].0, &got[0].1[..18]), (7, &group_bytes(1)[..]));
    let mut one = Vec::new();
    put_value(&mut one, &Value::Int(1));
    assert!(
        got[0].1.ends_with(&[two, one].concat()),
        "group 1's notice carries its bytes, then the row as the last take left it"
    );
    t.done();
}

// S3c: the leader known from Raft's fact 8 (server/DESIGN.md 2.5, "The
// leader known").

impl T {
    /// Raft's word for group `g`, its fact 8: server `leader` leads in
    /// `term`, by its heartbeat, or none is known in `term`, by a peer's
    /// vote for a transfer.
    fn leads(&mut self, g: u16, term: u64, leader: Option<u32>) {
        match leader {
            Some(l) => self.heartbeat(T::key(g), term, l),
            None => self.vote_in(T::key(g), term),
        }
        assert_eq!(self.view(T::key(g)).told, (term, leader));
    }
}

/// A hint for `NAME`, ask `ask`, on the row's first group.
fn hint(ask: u64) -> W {
    W { kind: AskKind::Hint, ..w(ask, 0, 1) }
}

#[test]
fn r22_a_follower_forwards_to_the_leader_fact_8_names() {
    let mut t = T::cluster();
    t.member(2, PEER);
    t.client(1);
    // No word of who leads: refused at once.
    assert_eq!(t.send(1, &[w(6, 0, 1)]), [a(1, 6, NO_LEADER).hints(NONE).sent()]);
    // Raft names `PEER` for group 0: the next copy goes there, with no
    // transfer seen, and its answer comes back.
    t.leads(0, 2, Some(1));
    assert_eq!(t.send(1, &[W { copy: 1, ..w(7, 0, 1) }]), [Sent::Q(Q { copy: 1, ..qq(2, 0, 1) })]);
    assert_eq!(t.messages(2, &answer_msg(0, DONE, Some(3), None)), [a(1, 7, DONE).version(3).hints(PEER_0).sent()]);
    // With its member link down, `moved` to it.
    assert_eq!(t.step(NodeIn::LinkDown { link: 2 }), []);
    assert_eq!(t.send(1, &[w(8, 0, 2)]), [a(1, 8, MOVED).to("peer:2").hints(PEER_0).sent()]);
    // Group 1 has had no word: no leader there.
    assert_eq!(t.send(1, &[w(9, 1, 1)]), [a(1, 9, NO_LEADER).hints(PEER_0).sent()]);
    t.done();
}

#[test]
fn r23_fact_8_with_none_answers_no_leader() {
    let mut t = T::cluster();
    t.peer_leads(0);
    t.member(2, PEER);
    t.client(1);
    // `PEER` was the leader known by its heartbeat; Raft now knows none.
    t.leads(0, 2, None);
    assert_eq!(t.send(1, &[w(7, 0, 1)]), [a(1, 7, NO_LEADER).hints(NONE).sent()]);
    // Raft's next word names `PEER` again.
    t.leads(0, 3, Some(1));
    assert_eq!(t.send(1, &[W { copy: 1, ..w(8, 0, 1) }]), [Sent::Q(Q { copy: 1, ..qq(2, 0, 1) })]);
    t.done();
}

#[test]
fn r25_a_relayed_moved_after_fact_8_leaves_raft_s_leader() {
    let mut t = T::cluster();
    t.member(2, PEER);
    t.member(3, OTHER);
    t.client(1);
    t.leads(0, 2, Some(1));
    assert_eq!(t.send(1, &[w(7, 0, 1)]), [q(2, 0, 1)]);
    // `PEER` says `OTHER` leads: the client hears it, and Raft's word
    // stands, so field 12 still names `PEER`.
    let back = t.messages(2, &answer_msg(0, MOVED, None, Some("other:3")));
    assert_eq!(back, [a(1, 7, MOVED).to("other:3").hints(PEER_0).sent()]);
    assert_eq!(t.send(1, &[W { copy: 1, ..w(8, 0, 1) }]), [Sent::Q(Q { copy: 1, ..qq(2, 1, 1) })]);
    // A relayed `no-leader` leaves it too.
    assert_eq!(t.messages(2, &answer_msg(1, NO_LEADER, None, None)), [a(1, 8, NO_LEADER).hints(PEER_0).sent()]);
    assert_eq!(t.send(1, &[W { copy: 2, ..w(9, 0, 1) }]), [Sent::Q(Q { copy: 2, ..qq(2, 2, 1) })]);
    // Raft's next word moves it.
    t.leads(0, 3, Some(2));
    assert_eq!(t.send(1, &[W { copy: 3, ..w(10, 0, 1) }]), [Sent::Q(Q { copy: 3, ..qq(3, 0, 1) })]);
    t.done();
}

#[test]
fn r26_a_follower_s_field_12_names_the_leader_fact_8_names() {
    let mut t = T::cluster();
    t.client(1);
    assert_eq!(t.send(1, &[hint(0)]), [a(1, 0, DONE).hints(NONE).sent()]);
    // `PEER` leads group 0 and `OTHER` group 1: one hint names both, by
    // their places in rising peer id.
    t.leads(0, 1, Some(1));
    t.leads(1, 1, Some(2));
    assert_eq!(t.send(1, &[hint(1)]), [a(1, 1, DONE).hints([0, 1]).sent()]);
    t.done();
}

/// Raft's word of a later term while this copy leads: its lead ends in
/// that step, and the leader the word names is the leader known.
#[test]
fn r27_a_word_of_a_later_term_ends_the_lead_and_names_the_next() {
    let mut t = T::cluster();
    t.gain(0, 1);
    t.client(1);
    assert_eq!(t.send(1, &[hint(0)]), [a(1, 0, DONE).hints(ME_0).sent()]);
    t.leads(0, 2, Some(1));
    assert!(!t.view(T::key(0)).leads);
    assert_eq!(items(&t.take(1 << 16)).iter().filter(|i| i.0 == 3).count(), 2, "the gain's item and the loss's");
    assert_eq!(t.send(1, &[hint(1)]), [a(1, 1, DONE).hints(PEER_0).sent()]);
    t.done();
}

/// The recheck of S3's fixes: Raft's word on who leads outlasts this copy's
/// own gain and loss. A copy forwarded before the gain is answered `moved`
/// after the loss; the client hears it, but the leader known stays the
/// one the facts gave (none, since no target was named while leading), so
/// the next copy is refused `no-leader`, not sent where the relayed word
/// points.
#[test]
fn r29_raft_s_word_outlasts_a_gain_and_a_loss() {
    let mut t = T::cluster();
    t.member(2, PEER);
    t.member(3, OTHER);
    t.client(1);
    t.leads(0, 1, Some(1));
    assert_eq!(t.send(1, &[w(7, 0, 1)]), [q(2, 0, 1)]);
    t.gain(0, 2);
    assert_eq!(t.lose(0), []);
    let back = t.messages(2, &answer_msg(0, MOVED, None, Some("other:3")));
    assert_eq!(back, [a(1, 7, MOVED).to("other:3").hints(NONE).sent()]);
    assert_eq!(t.send(1, &[W { copy: 1, ..w(8, 0, 1) }]), [a(1, 8, NO_LEADER).hints(NONE).sent()]);
    t.done();
}

// N-flow (server/DESIGN.md 2.11 and 5.3).

/// SHAPES 7.6's `END` codes these rows read.
const END_RETRY: u8 = 142;
const END_ENDED: u8 = 143;
const END_EXPIRED: u8 = 104;
const END_BACKPRESSURE: u8 = 72;

/// What a subscriber's link got: each message of a frame Node sent on it.
#[derive(Clone, Debug, PartialEq, Eq)]
enum F {
    /// Node's own answer.
    Answer,
    /// A picture's part: its sub number, its rows' first steps, whether
    /// it is the last part.
    Snap { sub: u64, rows: Vec<String>, last: bool },
    /// A `DELTA`: its sub number, and each record's sequence.
    Delta { sub: u64, seqs: Vec<u64> },
    /// An `END`: its sub number and its code.
    End { sub: u64, code: u8 },
}

/// Two partitions whose slots fall in group 0's half.
fn parts0() -> (String, String) {
    let mut p = (b'a'..=b'z').map(|c| String::from(char::from(c))).filter(|p| slot(p) < 2048);
    (p.next().unwrap(), p.next().unwrap())
}

/// A partition's slot.
fn slot(p: &str) -> u16 {
    wire::slot::slot_of(p.as_bytes(), 4095)
}

/// A `SUB` message: `sub`, of `resource`, the selector, the mode, group
/// `g`, a cursor of `(slot, sequence)`, and a partition's key.
fn sub_msg(
    sub: u64,
    resource: [u8; 16],
    selector: u8,
    mode: u8,
    g: u16,
    cursor: &[(u16, u64)],
    key: Option<&str>,
) -> Vec<u8> {
    let cursor: Vec<(u16, Version)> = cursor.iter().map(|&(s, q)| (s, Version::new(0, q).unwrap())).collect();
    let step = key.map(|k| [Step::Text(k)]);
    let mut m = Vec::new();
    wire::flow::put_sub(&mut m, sub, &resource, selector, mode, g, &cursor, step.as_ref().map(|s| &s[..])).unwrap();
    m
}

/// A whole resource's `SUB` in state mode, from now, of group `g`.
fn whole(sub: u64, g: u16) -> Vec<u8> {
    sub_msg(sub, id(), wire::flow::WHOLE, wire::flow::STATE, g, &[], None)
}

/// A local reader's `SUB`: log mode, the whole resource, group 0.
fn reader(sub: u64, cursor: &[(u16, u64)]) -> Vec<u8> {
    sub_msg(sub, id(), wire::flow::WHOLE, wire::flow::LOG, 0, cursor, None)
}

/// A subscriber's `END`.
fn end_msg(sub: u64) -> Vec<u8> {
    let mut m = Vec::new();
    wire::flow::put_end(&mut m, sub, END_ENDED, None, None).unwrap();
    m
}

impl T {
    /// A Node with `dials`, `NAME` open as resource 1.
    fn dialed(dials: Dials) -> T {
        let mut t = T::made(&NodeOpts { dials, ..OPTS });
        assert_eq!(t.open(NAME), 1);
        t
    }

    /// `NAME`, its rows written and marked durable, closed and opened
    /// again in this life, as resource 2: its copies wait for the restore
    /// the open asked of the journal, so neither group's fold is loaded
    /// (spec/SHELL.md 2.6). Under `Inside` this is how a group's fold is
    /// not loaded: an open with no restore holds both groups, applied at
    /// 0, in its step.
    fn reopen(&mut self) {
        self.durable();
        self.step(NodeIn::Line(LineCall::Close { resource: 1 }));
        assert_eq!(self.open(NAME), 2);
        assert_eq!(self.out.restores.len(), 1);
    }

    /// `NAME` led and its items taken, then reopened ([`T::reopen`]).
    fn reopened() -> T {
        let mut t = T::cluster();
        t.gain(0, 1);
        t.take(1 << 16);
        t.reopen();
        t
    }

    /// The journal's answer to the restore the last open asked: every row
    /// handed out, in one piece.
    fn restore(&mut self) {
        let rows: Vec<Row> = self.peers.journal.values().cloned().collect();
        let (first, last) = (rows[0].chain, rows[rows.len() - 1].chain);
        self.step(NodeIn::Boot { first, last, end: true, rows: &rows });
    }

    /// Client link `link`'s write `n` to `[p, "r"]` of group 0, which this
    /// copy leads, committed and applied: its batch.
    fn commit(&mut self, link: u32, p: &str, n: u64) -> Vec<u8> {
        self.commit_at(link, p, n)
    }

    /// As [`T::commit`], the write number `number` in its stream.
    fn commit_at(&mut self, link: u32, p: &str, number: u64) -> Vec<u8> {
        self.commit_w(link, &W { part: p.into(), ..w(number, 0, number).plain() })
    }

    /// As [`T::commit`], the write `w`, in the group its partition's slot
    /// names, which this copy leads.
    fn commit_w(&mut self, link: u32, w: &W) -> Vec<u8> {
        let g = u16::from(slot(&w.part) >= 2048);
        assert_eq!(self.frame(link, &framed(&w.bytes(), 1)), []);
        let batch = self.proposed().remove(0).1;
        self.ack(T::key(g));
        batch
    }

    /// Call 3 on local link 0.
    fn call3(&mut self, message: &[u8]) {
        self.step(NodeIn::Line(LineCall::Sub { link: 0, message }));
        assert_eq!(self.out.line, 0);
    }

    /// A read of the log for local reader `sub`.
    fn log(&mut self, sub: u64, read: LogRead<'_>) {
        self.step(NodeIn::Log { link: 0, sub, read });
    }

    /// The last step's frames on `link`, each its messages read, each
    /// frame read whole: its checksum over `flow`'s shared parts in place,
    /// and version 1.
    fn flows(&self, link: u32) -> Vec<Vec<F>> {
        let mut keys = Keys::new();
        let mut out = Vec::new();
        for (l, f) in &self.out.frames {
            if *l != link {
                continue;
            }
            let read = frame::read(f, frame::CAP).unwrap();
            assert_eq!(read.head.version, 1, "every frame carries version 1");
            let mut got = Vec::new();
            for m in read.messages() {
                got.push(match m.verb {
                    ANSWER => F::Answer,
                    SNAP => {
                        let s = wire::flow::snap(m.flags, m.body, &mut keys).unwrap();
                        let rows = s
                            .rows
                            .map(|r| match r.key.into_iter().next().unwrap() {
                                Step::Text(t) => t.to_string(),
                                s => panic!("a row key's first step {s:?}"),
                            })
                            .collect();
                        F::Snap { sub: s.sub, rows, last: s.last }
                    }
                    DELTA => {
                        let d = wire::flow::delta(m.body, &mut keys).unwrap();
                        F::Delta { sub: d.sub, seqs: d.runs.flat_map(|r| r.records()).map(|r| r.seq).collect() }
                    }
                    END => {
                        let e = wire::flow::end(m.body).unwrap();
                        F::End { sub: e.sub, code: e.code }
                    }
                    v => panic!("Node sent verb {v:#x}"),
                });
            }
            out.push(got);
        }
        out
    }

    /// A take's local items: each kind 1 item's sub number and batch, and
    /// each kind 11 item's sub number and `END` code.
    fn local(&mut self) -> Vec<(u8, u64, Vec<u8>)> {
        items(&self.take(1 << 20))
            .into_iter()
            .filter(|i| i.0 == 1 || i.0 == 11)
            .map(|(kind, body)| {
                let mut r = wire::num::Reader::new(&body);
                let sub = r.varint().unwrap();
                let rest = r.rest();
                if kind == 1 {
                    assert_eq!(rest[..18], group_bytes(0), "a batch's group");
                    (1, sub, rest[18..].to_vec())
                } else {
                    let e = wire::flow::end(rest).unwrap();
                    assert_eq!(e.sub, sub);
                    (11, sub, vec![e.code])
                }
            })
            .collect()
    }

    fn feeds(&self) -> Vec<Feed> {
        self.node.feeds().copied().collect()
    }

    /// The kinds of a take's items, in order.
    fn kinds(&mut self) -> Vec<u8> {
        items(&self.take(1 << 20)).into_iter().map(|i| i.0).collect()
    }
}

/// N17 (`subscribe.4`'s Node half): a client's `SUB` before the group has
/// applied what was committed at the open ends `retry` (under `Inside`, a
/// reopen's before its restore); then a picture, then each batch as a
/// `DELTA` whose shared records sit in place under the frame's checksum,
/// beside Node's own answer in one frame; an `END` stops them; a resource
/// not open ends `retry`.
#[test]
fn n_flow_a_sub_waits_for_the_fold_then_gets_its_picture_and_its_deltas() {
    let mut t = T::cluster();
    t.gain(0, 1);
    t.reopen();
    t.client(3);
    let p = part(0);
    // Before the restore, the fold is not loaded. Off (N17), its picture
    // goes.
    t.frame(3, &framed(&whole(1, 0), 1));
    assert_eq!(t.flows(3), [vec![F::End { sub: 1, code: END_RETRY }]], "a SUB before the fold is loaded ends retry");
    t.restore();
    t.gain(0, 2);
    t.commit(3, &p, 1);
    t.commit(3, &p, 2);
    // A hint and a `SUB` from sequence 1 in one frame: the hint's answer,
    // then the batch at sequence 2 out of the ring, in one frame.
    let mut both = hint(10).bytes();
    both.extend(sub_msg(2, id(), wire::flow::WHOLE, wire::flow::STATE, 0, &[(slot(&p), 1)], None));
    t.frame(3, &framed(&both, 1));
    assert_eq!(t.flows(3), [vec![F::Answer, F::Delta { sub: 2, seqs: vec![2] }]]);
    // Each later batch, at its apply, in one frame with the write's
    // answer: the commit and the apply come in one step.
    t.commit(3, &p, 3);
    assert_eq!(t.flows(3), [vec![F::Answer, F::Delta { sub: 2, seqs: vec![3] }]]);
    // From now: a picture of the one row, in one part.
    t.frame(3, &framed(&whole(4, 0), 1));
    assert_eq!(t.flows(3), [vec![F::Snap { sub: 4, rows: vec![p.clone()], last: true }]]);
    // An `END` stops them.
    t.frame(3, &framed(&[end_msg(2), end_msg(4)].concat(), 1));
    t.commit(3, &p, 4);
    assert_eq!(t.flows(3), [vec![F::Answer]], "the write's answer alone");
    // A resource not open, and a group past the resource's two.
    // Group 1 is loaded, so a group 2 `SUB` sent to group 1 would get a
    // picture, not `retry`.
    let other = sub_msg(5, [5; 16], wire::flow::WHOLE, wire::flow::STATE, 0, &[], None);
    t.frame(3, &framed(&[other, whole(6, 2)].concat(), 1));
    assert_eq!(t.flows(3), [vec![F::End { sub: 5, code: END_RETRY }, F::End { sub: 6, code: END_RETRY }]]);
    t.done();
}

/// A partition's picture holds its partition's rows alone; a one-time
/// read ends `ended` after its picture.
#[test]
fn n_flow_a_partition_s_picture_and_a_one_time_read() {
    let mut t = T::cluster();
    t.gain(0, 1);
    t.client(3);
    let (p, q) = parts0();
    t.commit(3, &p, 1);
    // A stream's numbers are a slot's: `q`'s write is the first of its own.
    t.commit_w(3, &W { part: q.clone(), stream: 7, ..w(2, 0, 1).plain() });
    let a = sub_msg(1, id(), wire::flow::PARTITION, wire::flow::STATE, 0, &[], Some(&p));
    t.frame(3, &framed(&a, 1));
    assert_eq!(t.flows(3), [vec![F::Snap { sub: 1, rows: vec![p.clone()], last: true }]]);
    let b = sub_msg(2, id(), wire::flow::ONE_READ, wire::flow::STATE, 0, &[], Some(&q));
    t.frame(3, &framed(&b, 1));
    assert_eq!(
        t.flows(3),
        [vec![F::Snap { sub: 2, rows: vec![q.clone()], last: true }, F::End { sub: 2, code: END_ENDED }]]
    );
    t.done();
}

/// A link down drops its subscriptions; a queue past its cap closes its
/// link `backpressure` after the frame of its `END` (`subscribe.31`'s Node
/// half, with no switch); `Sent` gives `flow` its share of the bytes alone.
#[test]
fn n_flow_links_down_closes_and_bytes_sent() {
    let mut t = T::cluster();
    t.client(4);
    t.frame(4, &framed(&whole(1, 1), 1));
    let four = LinkId { no: 4, local: false };
    assert!(t.node.flow().has(four, 1));
    t.step(NodeIn::LinkDown { link: 4 });
    assert!(!t.node.flow().has(four, 1), "a link down drops its subscriptions");
    // The picture of group 1, empty, names its 2,048 slots: past a queue
    // cap of 64 bytes.
    let mut t = T::dialed(Dials { queue_cap: 64, ..DIALS });
    t.client(3);
    let closed = t.frame(3, &framed(&whole(1, 1), 1));
    assert_eq!(t.flows(3), [vec![F::End { sub: 1, code: END_BACKPRESSURE }]]);
    assert_eq!(closed, [(3, END_BACKPRESSURE)], "flow's Close closes the link backpressure");
    assert!(!t.was_up(3));
    // A hint and a `SUB` in one frame: the answer's bytes and the header
    // are Node's, the picture's `flow`'s.
    let mut t = T::cluster();
    t.client(3);
    t.frame(3, &framed(&[hint(10).bytes(), whole(1, 1)].concat(), 1));
    assert_eq!(t.out.frames.len(), 1);
    let len = u64::try_from(t.out.frames[0].1.len()).unwrap();
    let three = LinkId { no: 3, local: false };
    let theirs = t.node.flow().waiting(three);
    let ours = len - theirs;
    assert!(theirs > 4096 && ours > 12, "{ours} of Node's, {theirs} of flow's");
    t.step(NodeIn::Sent { link: 3, count: ours - 1 });
    assert_eq!(t.node.flow().waiting(three), theirs);
    t.step(NodeIn::Sent { link: 3, count: 6 });
    assert_eq!(t.node.flow().waiting(three), theirs - 5);
    t.step(NodeIn::Sent { link: 3, count: len });
    assert_eq!(t.node.flow().waiting(three), 0, "a count past what was handed is passed over");
    t.done();
}

/// A local reader (call 3): from now, each later batch as a kind 1 item,
/// whole and in order, none for Raft's own empty entry; before the fold
/// is loaded (a reopen's, before its restore), `retry` as a kind 11 item;
/// an `END` stops them; a call 3 that does not read panics after its
/// record.
#[test]
fn n_flow_a_local_reader_gets_each_batch_as_a_kind_1_item() {
    let mut t = T::cluster();
    t.gain(0, 1);
    t.reopen();
    t.client(3);
    let p = part(0);
    t.call3(&reader(3, &[]));
    assert_eq!(t.local(), [(11, 3, vec![END_RETRY])]);
    t.restore();
    t.gain(0, 2);
    t.commit(3, &p, 1);
    t.call3(&reader(3, &[]));
    let b2 = t.commit(3, &p, 2);
    // Raft's own entry, empty, at a gain in a later term.
    t.lose(0);
    t.gain(0, 4);
    let b4 = t.commit_at(3, &p, 3);
    assert_eq!(t.local(), [(1, 3, b2), (1, 3, b4)]);
    t.call3(&end_msg(3));
    t.commit_at(3, &p, 4);
    assert_eq!(t.local(), []);
    // A body cut short, its length right: the caller's fault.
    let (said, grew) = fault(&mut t, NodeIn::Line(LineCall::Sub { link: 0, message: &[0x30, 0, 1, 0, 0, 0, 0x80] }));
    assert!(said.contains("call 3 whose message does not read"), "{said}");
    let mut want = Vec::new();
    tape::put_event(&mut want, &tape::Event::Sub { link: 0, message: &[0x30, 0, 1, 0, 0, 0, 0x80] });
    assert_eq!(grew, want, "the call is on the tape before it panics");
    t.done();
}

/// A call 3 that names a link other than local link 0 is the caller's
/// fault, a panic after its record, before `flow` takes it: items of kinds
/// 1 and 11 name no link, so a second local link's could not be told
/// apart (server/DESIGN.md 2.11).
#[test]
fn n_flow_a_call_3_on_another_local_link_panics_after_its_record() {
    let mut t = T::cluster();
    let m = reader(3, &[]);
    let (said, grew) = fault(&mut t, NodeIn::Line(LineCall::Sub { link: 1, message: &m }));
    assert!(said.contains("not local link 0"), "{said}");
    let mut want = Vec::new();
    tape::put_event(&mut want, &tape::Event::Sub { link: 1, message: &m });
    assert_eq!(grew, want, "the call is on the tape before it panics");
    assert!(!t.node.flow().has(LinkId { no: 1, local: true }, 3), "flow never took it");
    t.done();
}

/// The same for a local `END`: a call 3 on local link 1 is the caller's
/// fault whatever its message, so an `END` there never reaches `flow`.
#[test]
fn n_flow_a_call_3_end_on_another_local_link_panics_after_its_record() {
    let mut t = T::cluster();
    let m = end_msg(3);
    let (said, grew) = fault(&mut t, NodeIn::Line(LineCall::Sub { link: 1, message: &m }));
    assert!(said.contains("not local link 0"), "{said}");
    let mut want = Vec::new();
    tape::put_event(&mut want, &tape::Event::Sub { link: 1, message: &m });
    assert_eq!(grew, want, "the call is on the tape before it panics");
    t.done();
}

/// N18 (`subscribe.6`'s Node half): a reader gets every batch, though a
/// ring of one batch drops each before the take. The reader is its group's
/// first member, so `flow`'s own half of the id, off in the same copy,
/// skips the second reader, not it.
#[test]
fn n_flow_a_reader_gets_every_batch_though_the_ring_drops_it() {
    let mut t = T::dialed(Dials { ring_cap: 1, ..DIALS });
    t.gain(0, 1);
    t.client(3);
    let p = part(0);
    t.commit(3, &p, 1);
    t.call3(&reader(3, &[]));
    t.call3(&reader(4, &[]));
    let batches: Vec<Vec<u8>> = (2..5).map(|n| t.commit(3, &p, n)).collect();
    assert_eq!(t.node.flow().ring(GroupNo { res: 1, group: 0 }).0, 1, "the ring holds one batch");
    let got: Vec<Vec<u8>> = t.local().into_iter().filter(|i| i.1 == 3).map(|i| i.2).collect();
    assert_eq!(got, batches, "the first member gets every batch");
    t.done();
}

/// A reader below the ring is fed the log: `Node::feeds()` says what to
/// give, `LogFrom` then each `Past`; its batches come up as kind 1 items,
/// then it joins the ring. A log cut past its place ends it `expired`, a
/// `Past` past the next index `retry`, a `Past` that does not read is a
/// fault of the log, and a read for no feed is passed over.
#[test]
fn n_flow_a_reader_below_the_ring_is_fed_the_log() {
    let mut t = T::dialed(Dials { ring_cap: 1, ..DIALS });
    t.gain(0, 1);
    t.client(3);
    let p = part(0);
    let b: Vec<Vec<u8>> = (1..4).map(|n| t.commit(3, &p, n)).collect();
    let s = slot(&p);
    t.call3(&reader(3, &[(s, 0)]));
    let feed = |sub, next, owed| Feed { link: 0, sub, resource: 1, group: 0, to: 4, next, owed };
    assert_eq!(t.feeds(), [feed(3, None, true)]);
    t.log(3, LogRead::From { first: 2, cut: &[] });
    assert_eq!(t.feeds(), [feed(3, Some(2), false)]);
    t.log(3, LogRead::Past { index: 2, batch: &b[0], chain: 1 });
    assert_eq!(t.feeds(), [feed(3, Some(3), false)]);
    t.log(3, LogRead::Past { index: 3, batch: &b[1], chain: 2 });
    assert_eq!(t.feeds(), [], "every index below the ring fed, the reader joins it");
    assert_eq!(t.local(), [(1, 3, b[0].clone()), (1, 3, b[1].clone()), (1, 3, b[2].clone())]);
    // The log cut past the reader's place.
    t.call3(&reader(4, &[(s, 0)]));
    t.log(4, LogRead::From { first: 3, cut: &[(s, 1)] });
    assert_eq!(t.feeds(), []);
    assert_eq!(t.local(), [(11, 4, vec![END_EXPIRED])]);
    // A `Past` past the next index.
    t.call3(&reader(5, &[(s, 0)]));
    t.log(5, LogRead::From { first: 2, cut: &[] });
    t.log(5, LogRead::Past { index: 3, batch: &b[1], chain: 2 });
    assert_eq!(t.local(), [(11, 5, vec![END_RETRY])]);
    // A `Past` that does not read.
    t.call3(&reader(6, &[(s, 0)]));
    t.log(6, LogRead::From { first: 2, cut: &[] });
    t.log(6, LogRead::Past { index: 2, batch: &[1, 2, 3], chain: 9 });
    assert_eq!(t.local(), [(11, 6, vec![END_RETRY])]);
    let [f] = t.node.faults() else { panic!("{:?}", t.node.faults()) };
    assert!(matches!(f, FlowFault { resource: 1, group: 0, why: Cause::Bytes(_), log: true }), "{f:?}");
    // A read for no feed.
    t.log(9, LogRead::From { first: 2, cut: &[] });
    assert_eq!((t.feeds(), t.local()), (vec![], vec![]));
    t.done();
}

// N-flow's rows from S3f's review: each holds what a planted mistake in
// Node's glue let through (server/DESIGN.md 5.3).

/// `Sent` shares out the bytes of more than one frame, over more than one
/// step: a frame of Node's alone, then one of Node's and `flow`'s; a count
/// that ends in Node's bytes gives `flow` nothing, bytes taken before are
/// not counted again, and the part of a count past what was handed is
/// passed over, so the next frame is counted from its own start.
#[test]
fn n_flow_sent_shares_out_the_bytes_of_frames_over_steps() {
    let mut t = T::cluster();
    t.client(3);
    let three = LinkId { no: 3, local: false };
    t.frame(3, &framed(&hint(10).bytes(), 1));
    let first = u64::try_from(t.out.frames[0].1.len()).unwrap();
    t.frame(3, &framed(&[hint(11).bytes(), whole(1, 1)].concat(), 1));
    assert_eq!(t.out.frames.len(), 1);
    let len = u64::try_from(t.out.frames[0].1.len()).unwrap();
    let theirs = t.node.flow().waiting(three);
    let ours = len - theirs;
    t.step(NodeIn::Sent { link: 3, count: first + ours - 1 });
    assert_eq!(t.node.flow().waiting(three), theirs, "Node's bytes of two frames are Node's");
    t.step(NodeIn::Sent { link: 3, count: 6 });
    assert_eq!(t.node.flow().waiting(three), theirs - 5);
    t.step(NodeIn::Sent { link: 3, count: 5 });
    assert_eq!(t.node.flow().waiting(three), theirs - 10, "bytes taken before are not counted again");
    t.step(NodeIn::Sent { link: 3, count: 2 * len });
    assert_eq!(t.node.flow().waiting(three), 0);
    // A picture again: its frame's 12 header bytes are Node's.
    t.frame(3, &framed(&whole(2, 1), 1));
    let next = t.node.flow().waiting(three);
    assert!(next > 0);
    t.step(NodeIn::Sent { link: 3, count: 13 });
    assert_eq!(t.node.flow().waiting(three), next - 1, "a frame after an over-count is counted from its start");
    t.done();
}

/// Two links each get a `DELTA` in one step: each frame is sealed over its
/// own shared parts alone, so each reads.
#[test]
fn n_flow_two_links_get_their_deltas_in_one_step() {
    let mut t = T::cluster();
    t.gain(0, 1);
    t.client(3);
    t.client(4);
    let p = part(0);
    t.commit(3, &p, 1);
    t.frame(3, &framed(&whole(1, 0), 1));
    t.frame(4, &framed(&whole(1, 0), 1));
    t.commit(3, &p, 2);
    // The apply's step: one frame a link, both sealed in one flush, link
    // 3's with its write's answer, at the same commit.
    assert_eq!(t.flows(4), [vec![F::Delta { sub: 1, seqs: vec![2] }]]);
    assert_eq!(t.flows(3), [vec![F::Answer, F::Delta { sub: 1, seqs: vec![2] }]]);
    t.done();
}

/// A group is loaded with its own half of the slots alone: a cursor of
/// group 0 that names a slot of group 1's half ends `bad-cursor`.
#[test]
fn n_flow_a_cursor_of_the_other_group_s_slot_ends_bad_cursor() {
    let mut t = T::cluster();
    t.gain(0, 1);
    t.client(3);
    t.commit(3, &part(0), 1);
    let s = sub_msg(1, id(), wire::flow::WHOLE, wire::flow::STATE, 0, &[(2048, 0)], None);
    t.frame(3, &framed(&s, 1));
    assert_eq!(t.flows(3), [vec![F::End { sub: 1, code: wire::flow::BAD_CURSOR }]]);
    t.done();
}

/// `Loaded` comes after the `Applied` of the index the first `Committed`
/// named, with each slot's sequence: a cursor at 0 catches up from the
/// ring, and one at the fold's sequence waits for the next batch.
#[test]
fn n_flow_loaded_comes_after_its_apply_with_each_slot_s_sequence() {
    let mut t = T::cluster();
    t.gain(0, 1);
    t.client(3);
    let p = part(0);
    t.commit(3, &p, 1);
    let s = slot(&p);
    t.frame(3, &framed(&sub_msg(1, id(), wire::flow::WHOLE, wire::flow::STATE, 0, &[(s, 0)], None), 1));
    assert_eq!(t.flows(3), [vec![F::Delta { sub: 1, seqs: vec![1] }]], "the ring holds the batch at 1");
    t.frame(3, &framed(&sub_msg(2, id(), wire::flow::WHOLE, wire::flow::STATE, 0, &[(s, 1)], None), 1));
    assert_eq!(t.flows(3), Vec::<Vec<F>>::new(), "the fold is at the cursor");
    t.done();
}

/// Under `Inside` a group's fold is not loaded only while a reopen's
/// restore runs: a `SUB` then ends `retry`. At the restore's last piece
/// each copy commits what the journal held and applies it, and its fold
/// is loaded: group 0's with its row, and group 1's, with nothing
/// committed, at its commit of 0.
#[test]
fn n_flow_a_reopened_group_loads_once_its_restore_is_applied() {
    let mut t = T::cluster();
    t.gain(0, 1);
    t.client(3);
    let p = part(0);
    t.commit(3, &p, 1);
    t.reopen();
    t.frame(3, &framed(&[whole(1, 0), whole(2, 1)].concat(), 1));
    let retry = [F::End { sub: 1, code: END_RETRY }, F::End { sub: 2, code: END_RETRY }];
    assert_eq!(t.flows(3), [retry.to_vec()]);
    t.restore();
    t.frame(3, &framed(&[whole(3, 0), whole(4, 1)].concat(), 1));
    let pictures =
        [F::Snap { sub: 3, rows: vec![p.clone()], last: true }, F::Snap { sub: 4, rows: vec![], last: true }];
    assert_eq!(t.flows(3), [pictures.to_vec()]);
    t.done();
}

/// An `expired` kind 11 item carries the cut's places.
#[test]
fn n_flow_an_expired_item_carries_the_cut_s_places() {
    let mut t = T::dialed(Dials { ring_cap: 1, ..DIALS });
    t.gain(0, 1);
    t.client(3);
    let p = part(0);
    for n in 1..4 {
        t.commit(3, &p, n);
    }
    let s = slot(&p);
    t.call3(&reader(4, &[(s, 0)]));
    t.log(4, LogRead::From { first: 2, cut: &[(s, 1)] });
    let got = items(&t.take(1 << 20));
    let (_, body) = got.iter().find(|i| i.0 == 11).unwrap();
    let mut r = wire::num::Reader::new(body);
    assert_eq!(r.varint().unwrap(), 4);
    let e = wire::flow::end(r.rest()).unwrap();
    assert_eq!(e.code, END_EXPIRED);
    let places: Vec<(u16, u64)> = e.earliest.unwrap().into_iter().map(|(sl, v)| (sl, v.seq())).collect();
    assert_eq!(places, [(s, 1)]);
    t.done();
}

/// A local reader of group 1 gets kind 1 items whose 18 group bytes name
/// group 1, low byte first.
#[test]
fn n_flow_a_reader_of_group_1_gets_items_naming_group_1() {
    let mut t = T::cluster();
    t.gain(1, 1);
    t.client(3);
    t.commit_w(3, &w(1, 1, 1).plain());
    t.call3(&sub_msg(3, id(), wire::flow::WHOLE, wire::flow::LOG, 1, &[], None));
    let b = t.commit_w(3, &w(2, 1, 2).plain());
    let got = items(&t.take(1 << 20));
    let (_, body) = got.iter().find(|i| i.0 == 1).unwrap();
    let mut r = wire::num::Reader::new(body);
    assert_eq!(r.varint().unwrap(), 3);
    let rest = r.rest();
    assert_eq!(rest[..18], group_bytes(1), "a batch's group");
    assert_eq!(rest[18..], b[..]);
    t.done();
}

/// A feed ends at its reader's `END`, and a `SUB` that uses its number
/// again starts a fresh one, not the old feed's next index.
#[test]
fn n_flow_a_feed_ends_at_an_end_and_starts_fresh_at_a_sub() {
    let mut t = T::dialed(Dials { ring_cap: 1, ..DIALS });
    t.gain(0, 1);
    t.client(3);
    let p = part(0);
    let b: Vec<Vec<u8>> = (1..4).map(|n| t.commit(3, &p, n)).collect();
    let s = slot(&p);
    let feed = |next, owed| Feed { link: 0, sub: 3, resource: 1, group: 0, to: 4, next, owed };
    t.call3(&reader(3, &[(s, 0)]));
    t.call3(&end_msg(3));
    assert_eq!(t.feeds(), [], "an END ends the feed");
    t.call3(&reader(3, &[(s, 0)]));
    t.log(3, LogRead::From { first: 2, cut: &[] });
    t.log(3, LogRead::Past { index: 2, batch: &b[0], chain: 1 });
    assert_eq!(t.feeds(), [feed(Some(3), false)]);
    t.call3(&reader(3, &[(s, 0)]));
    assert_eq!(t.feeds(), [feed(None, true)], "a SUB of the same number starts a fresh feed");
    t.done();
}

/// A feed ends at its resource's close, and a read of the log for it
/// after the close is passed over.
#[test]
fn n_flow_a_feed_ends_at_its_resource_s_close() {
    let mut t = T::dialed(Dials { ring_cap: 1, ..DIALS });
    t.gain(0, 1);
    t.client(3);
    let p = part(0);
    let b: Vec<Vec<u8>> = (1..4).map(|n| t.commit(3, &p, n)).collect();
    t.call3(&reader(3, &[(slot(&p), 0)]));
    assert_eq!(t.feeds().len(), 1);
    t.step(NodeIn::Line(LineCall::Close { resource: 1 }));
    assert_eq!(t.feeds(), [], "a close ends its resource's feeds");
    t.log(3, LogRead::From { first: 2, cut: &[] });
    t.log(3, LogRead::Past { index: 2, batch: &b[0], chain: 1 });
    assert_eq!((t.feeds(), t.local()), (vec![], vec![]), "a read for a feed that ended is passed over");
    t.done();
}

/// A ring that drops a batch while a reader is fed the log moves the
/// feed's end to the ring's new first, and owes a `LogFrom` again.
#[test]
fn n_flow_a_second_need_log_moves_the_feed_and_owes_a_log_from() {
    let mut t = T::dialed(Dials { ring_cap: 1, ..DIALS });
    t.gain(0, 1);
    t.client(3);
    let p = part(0);
    for n in 1..4 {
        t.commit(3, &p, n);
    }
    t.call3(&reader(3, &[(slot(&p), 0)]));
    t.log(3, LogRead::From { first: 2, cut: &[] });
    t.commit(3, &p, 4);
    assert_eq!(t.feeds(), [Feed { link: 0, sub: 3, resource: 1, group: 0, to: 5, next: Some(2), owed: true }]);
    t.done();
}

/// A `LogFrom` again whose first kept index is past the feed's next (the
/// log was cut meanwhile) moves the feed's next to it, as `flow`'s.
#[test]
fn n_flow_a_log_from_past_the_next_index_moves_the_feed() {
    let mut t = T::dialed(Dials { ring_cap: 1, ..DIALS });
    t.gain(0, 1);
    t.client(3);
    let p = part(0);
    for n in 1..4 {
        t.commit(3, &p, n);
    }
    let s = slot(&p);
    t.call3(&reader(3, &[(s, 1)]));
    t.log(3, LogRead::From { first: 2, cut: &[] });
    t.commit(3, &p, 4);
    t.log(3, LogRead::From { first: 3, cut: &[(s, 1)] });
    assert_eq!(t.feeds(), [Feed { link: 0, sub: 3, resource: 1, group: 0, to: 5, next: Some(3), owed: false }]);
    t.done();
}

/// A link Node closes itself drops its subscriptions in `flow`.
#[test]
fn n_flow_node_s_own_close_drops_the_link_s_subscriptions() {
    let mut t = T::cluster();
    t.client(3);
    t.frame(3, &framed(&whole(1, 1), 1));
    let three = LinkId { no: 3, local: false };
    assert!(t.node.flow().has(three, 1));
    assert!(t.was_up(3), "a SNAP from a client closes its link bad-shape");
    assert!(!t.node.flow().has(three, 1), "Node's own close drops the link's subscriptions");
    t.done();
}

/// Node's answers near the cap and a picture of `flow`'s go in two frames,
/// each under the cap, the second the picture alone.
#[test]
fn n_flow_node_s_and_flow_s_bytes_past_the_cap_go_in_two_frames() {
    let mut t = T::cluster();
    t.client(3);
    let base = 1u64 << 15;
    t.frame(3, &framed(&hint(base).bytes(), 1));
    let one = u64::try_from(t.out.frames[0].1.len()).unwrap() - u64::from(frame::HEAD);
    let n = (u64::from(frame::CAP) - 64) / one;
    let mut bytes: Vec<u8> = (0..n).flat_map(|k| hint(base + 1 + k).bytes()).collect();
    bytes.extend(whole(1, 1));
    t.frame(3, &framed(&bytes, 1));
    for (_, f) in &t.out.frames {
        assert_eq!(frame::read(f, frame::CAP).err(), None, "a frame past the cap");
    }
    let got = t.flows(3);
    assert_eq!(got.len(), 2, "two frames");
    assert!(matches!(got[1][..], [F::Snap { sub: 1, last: true, .. }]), "{:?}", got[1]);
    t.done();
}

/// A picture of group 1 holds group 1's rows.
#[test]
fn n_flow_a_picture_of_group_1_holds_its_rows() {
    let mut t = T::cluster();
    t.gain(1, 1);
    t.client(3);
    t.commit_w(3, &w(1, 1, 1).plain());
    t.frame(3, &framed(&whole(1, 1), 1));
    assert_eq!(t.flows(3), [vec![F::Snap { sub: 1, rows: vec![part(1)], last: true }]]);
    t.done();
}

/// A take gives a local reader's items after the notices and before an
/// open's item: a leadership event (kind 3), a notice (7), a batch (1),
/// then the resource held and applied (10).
#[test]
fn n_flow_a_take_gives_local_items_after_notices_and_before_an_open() {
    let mut t = T::cluster();
    t.gain(0, 1);
    t.client(3);
    let p = part(0);
    t.commit(3, &p, 1);
    t.call3(&reader(3, &[]));
    t.commit(3, &p, 2);
    assert_eq!(t.kinds(), [3, 7, 1, 10]);
    t.done();
}

/// A local item alone wakes the main thread: a kind 11 from a call 3 makes
/// no notice.
#[test]
fn n_flow_a_local_item_alone_wakes_the_main_thread() {
    // Under `Inside`, a fold not loaded is a reopen's, before its restore.
    let mut t = T::reopened();
    t.call3(&reader(3, &[]));
    assert!(t.out.wake, "a kind 11 item waits");
    assert_eq!(t.local(), [(11, 3, vec![END_RETRY])]);
    t.done();
}

/// A call 3 whose message carries a flag does not read: the caller's
/// fault, a panic after its record.
#[test]
fn n_flow_a_call_3_with_a_flag_panics_after_its_record() {
    let mut t = T::cluster();
    let mut m = reader(3, &[]);
    m[1] = 1;
    let (said, grew) = fault(&mut t, NodeIn::Line(LineCall::Sub { link: 0, message: &m }));
    assert!(said.contains("call 3 whose message does not read"), "{said}");
    let mut want = Vec::new();
    tape::put_event(&mut want, &tape::Event::Sub { link: 0, message: &m });
    assert_eq!(grew, want, "the call is on the tape before it panics");
    t.done();
}

/// A call 3 that is not one message by its length panics before its
/// record, since the tape could not read it.
#[test]
fn n_flow_a_call_3_not_one_message_by_its_length_panics_before_its_record() {
    let mut t = T::cluster();
    let mut m = reader(3, &[]);
    m.push(0);
    let (said, grew) = fault(&mut t, NodeIn::Line(LineCall::Sub { link: 0, message: &m }));
    assert!(said.contains("not one SUB or END message by its length"), "{said}");
    assert_eq!(grew, Vec::<u8>::new(), "nothing on the tape");
    t.done();
}

/// N17: `Loaded` at the open serves a `SUB` from a fold not loaded.
#[cfg(feature = "switch")]
#[test]
fn n17_subscribe_4_node_s_half_off_bites() {
    bites_saying(
        "subscribe.4",
        "n_flow_a_sub_waits_for_the_fold_then_gets_its_picture_and_its_deltas",
        "a SUB before the fold is loaded ends retry",
    );
}

/// N18: a batch copied at the take is lost when the ring dropped it.
#[cfg(feature = "switch")]
#[test]
fn n18_subscribe_6_node_s_half_off_bites() {
    bites_saying(
        "subscribe.6",
        "n_flow_a_reader_gets_every_batch_though_the_ring_drops_it",
        "the first member gets every batch",
    );
}

/// As [`bites`], and the copy fails where `says` says.
#[cfg(feature = "switch")]
fn bites_saying(id: &str, test: &str, says: &str) {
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
    assert!(
        !out.status.success() && text.contains(" 1 failed;") && text.contains(says),
        "the copy with {id} off:\n{text}"
    );
}

// N-own (server/DESIGN.md 2.10): a server's own asks, in call 1, and their
// answers, kind 9 items.

/// One own ask's entry in a hand-in: local link `link`, then the whole
/// `ASK` message.
fn entry(link: u32, w: &W) -> Vec<u8> {
    [link.to_le_bytes().to_vec(), w.bytes()].concat()
}

impl T {
    /// One hand-in of `asks`, each on local link 0: the count Node took,
    /// with nothing sent on a link.
    fn hand(&mut self, asks: &[W]) -> u64 {
        let b: Vec<u8> = asks.iter().flat_map(|w| entry(0, w)).collect();
        self.step(NodeIn::Line(LineCall::HandIn(&b)));
        self.out.line
    }

    /// A take's kind 9 items, each read as a row reads an answer on its
    /// local link: the local link, the ask number, the number 0, then one
    /// whole `ANSWER` message to the item's end, whose ask number is the
    /// item's.
    fn own(&mut self) -> Vec<Sent> {
        let mut keys = Keys::new();
        let mut out = Vec::new();
        for (kind, body) in items(&self.take(1 << 16)) {
            if kind != 9 {
                continue;
            }
            let mut r = wire::Reader::new(&body);
            let link = r.u32().unwrap();
            let ask = r.varint().unwrap();
            assert_eq!(r.varint().unwrap(), 0, "an own ask's number in a run is 0 (since S7a)");
            assert_eq!(r.u8().unwrap(), ANSWER, "a kind 9 item holds an ANSWER message");
            let flags = r.u8().unwrap();
            let len = r.u32().unwrap();
            let said = r.take(u64::from(len)).unwrap();
            assert!(r.is_done(), "the message ends the item");
            let a = read_a(link, flags, said, &mut keys);
            assert_eq!(a.ask, ask, "the item's ask number is its answer's");
            out.push(a.sent());
        }
        out
    }
}

#[test]
fn n_own_asks_at_the_leader_are_answered_as_kind_9_at_their_commit() {
    let mut t = T::cluster();
    t.gain(0, 1);
    let hint = W { kind: AskKind::Hint, ..w(0, 0, 1) };
    assert_eq!(t.hand(&[hint, w(1, 0, 1), w(2, 0, 2).plain()]), 3);
    assert_eq!(t.sent(), [], "an own ask's answer goes on no link");
    assert_eq!(t.proposed().iter().map(|p| p.0).collect::<Vec<_>>(), [0]);
    assert_eq!(t.own(), [a(0, 0, DONE).hints(ME_0).sent()], "the hint at once, field 12 with it");
    assert_eq!(t.commits(0), []);
    assert!(t.out.wake, "an answer waits: the main thread is woken");
    let done = [a(0, 1, DONE).version(1).hints(ME_0).sent(), a(0, 2, DONE).version(2).sent()];
    assert_eq!(t.own(), done);
    assert_eq!(t.own(), [], "each answer goes up once");
    // An empty hand-in takes nothing.
    assert_eq!(t.hand(&[]), 0);
    t.done();
}

/// N5 (`slot-table.3`) on an own ask: the judge's refusals go up.
#[test]
fn n_own_the_judge_s_refusals_go_up_as_kind_9() {
    let mut t = T::cluster();
    t.gain(0, 1);
    let asks = [W { guard: G::Version(5), stream: 1, ..w(0, 0, 1) }, W { stream: 4, ..w(1, 0, 3) }];
    assert_eq!(t.hand(&asks), 2);
    let want = [A { current: Some(0), ..a(0, 0, CONFLICT) }.hints(ME_0).sent(), a(0, 1, GAP).hints(ME_0).sent()];
    assert_eq!(t.own(), want);
    assert_eq!(t.proposed(), []);
    t.done();
}

/// N1 (`route-forward.1`) on an own ask: refused at once.
#[test]
fn n_own_with_no_leader_known_is_refused_at_once() {
    let mut t = T::cluster();
    // The open's kind 10 taken, so the next item wakes.
    t.take(1 << 16);
    assert_eq!(t.hand(&[w(0, 0, 1)]), 1);
    assert!(t.out.wake, "the refusal waits for a take");
    assert_eq!(t.own(), [a(0, 0, NO_LEADER).hints(NONE).sent()]);
    // The leader known, with its member link down: `moved` to it.
    t.peer_leads(1);
    t.step(NodeIn::LinkDown { link: inside::LINK + 1 });
    assert_eq!(t.hand(&[w(1, 1, 1)]), 1);
    assert_eq!(t.own(), [a(0, 1, MOVED).to("peer:2").hints([255, 0]).sent()]);
    t.done();
}

#[test]
fn n_own_forwarded_once_and_its_answer_back_as_kind_9() {
    let mut t = T::cluster();
    t.peer_leads(0);
    t.member(2, PEER);
    assert_eq!(t.tick(5), []);
    assert_eq!(t.hand(&[w(7, 0, 1)]), 1);
    assert_eq!(t.sent(), [q(2, 0, 1)]);
    // Its relay outlasts the step's end, though its origin is no link up.
    assert_eq!(t.messages(2, &answer_msg(0, DONE, Some(3), None)), []);
    assert_eq!(t.own(), [a(0, 7, DONE).version(3).hints(PEER_0).sent()]);
    // A relayed `moved` keeps its `where`, and the copy is not forwarded
    // again.
    assert_eq!(t.hand(&[w(8, 0, 2)]), 1);
    assert_eq!(t.sent(), [q(2, 1, 2)]);
    assert_eq!(t.messages(2, &answer_msg(1, MOVED, None, Some("other:3"))), []);
    assert_eq!(t.own(), [a(0, 8, MOVED).to("other:3").hints(PEER_0).sent()]);
    // Raft's word stands: the next copy goes to `PEER` again; at the
    // relay's deadline, `unknown`.
    assert_eq!(t.hand(&[W { copy: 1, ..w(9, 0, 2) }]), 1);
    assert_eq!(t.sent(), [Sent::Q(Q { copy: 1, ..qq(2, 2, 2) })]);
    assert_eq!(t.tick(1004), []);
    assert_eq!(t.own(), []);
    assert_eq!(t.tick(1005), []);
    assert_eq!(t.own(), [a(0, 9, UNKNOWN).hints(PEER_0).sent()]);
    t.done();
}

#[test]
fn n_own_a_loss_answers_unknown_as_kind_9() {
    let mut t = T::cluster();
    t.gain(0, 1);
    assert_eq!(t.hand(&[w(0, 0, 1)]), 1);
    assert_eq!(t.lose(0), []);
    assert_eq!(t.own(), [a(0, 0, UNKNOWN).hints(NONE).sent()]);
    t.done();
}

/// Pick 16's order: leadership, notices, answers, log items, opened.
#[test]
fn n_own_a_take_gives_kind_9_after_the_notices_and_before_an_open() {
    let mut t = T::cluster();
    t.gain(0, 1);
    t.gain(1, 1);
    assert_eq!(t.hand(&[w(0, 0, 1)]), 1);
    t.commits(0);
    let kinds: Vec<u8> = items(&t.take(1 << 16)).iter().map(|i| i.0).collect();
    assert_eq!(kinds, [3, 3, 7, 9, 10]);
    // An answer alone wakes the main thread once it has taken.
    assert_eq!(t.hand(&[W { kind: AskKind::Hint, ..w(1, 0, 1) }]), 1);
    assert!(t.out.wake);
    assert_eq!(t.hand(&[W { kind: AskKind::Hint, ..w(2, 0, 1) }]), 1);
    assert!(!t.out.wake, "no wake again before a take");
    assert_eq!(t.own(), [a(0, 1, DONE).hints([2, 2]).sent(), a(0, 2, DONE).hints([2, 2]).sent()]);
    t.done();
}

/// The same order with a local reader (call 3) in the take: the answers
/// come before the local readers' items (2.10, "Up: kind 9", item 5).
#[test]
fn n_own_a_take_gives_kind_9_before_the_local_readers_items() {
    let mut t = T::cluster();
    t.gain(0, 1);
    t.client(3);
    let p = part(0);
    t.commit(3, &p, 1);
    t.call3(&reader(3, &[]));
    let b2 = t.commit(3, &p, 2);
    assert_eq!(t.hand(&[W { kind: AskKind::Hint, ..w(0, 0, 1) }]), 1);
    let got = items(&t.take(1 << 20));
    let kinds: Vec<u8> = got.iter().map(|i| i.0).collect();
    assert_eq!(kinds, [3, 7, 9, 1, 10], "the answer, then the reader's batch, then the open's item");
    assert!(got[3].1.ends_with(&b2), "the batch is the reader's");
    t.done();
}

#[test]
fn n_own_a_bare_mark_from_the_line_goes_by_its_slot() {
    let mut t = T::cluster();
    t.gain(1, 1);
    let mark = |ask: u64, slot: u16| W { mark: true, slot, check: None, resource: id(), ..w(ask, 0, 1) };
    assert_eq!(t.hand(&[mark(0, 4095), W { stream: 6, ..mark(1, 7) }]), 2);
    assert_eq!(t.proposed().iter().map(|p| p.0).collect::<Vec<_>>(), [1]);
    assert_eq!(t.own(), [a(0, 1, NO_LEADER).sent()]);
    assert_eq!(t.commits(1), []);
    // A bare mark's answer carries no version: it changes no row.
    assert_eq!(t.own(), [a(0, 0, DONE).sent()]);
    t.done();
}

/// Call 1's caller's faults: a buffer that does not read as own asks, a
/// local link other than 0, another verb, an unnamed flag, an ask that
/// does not read strictly or is in a form with one meaning not its legal
/// one; and a `LinkUp` past 2^31. Each panics after its record, the input
/// whole as the step's one event.
#[test]
fn n_own_call_1_s_faults_panic_after_their_record() {
    let good = w(0, 0, 1).bytes();
    let with = |verb: u8, flags: u8, body: &[u8]| {
        let mut b = 0u32.to_le_bytes().to_vec();
        b.extend_from_slice(&[verb, flags]);
        b.extend_from_slice(&u32::try_from(body.len()).unwrap().to_le_bytes());
        b.extend_from_slice(body);
        b
    };
    // The ask number, 0, as a long varint: a form with one meaning.
    let long = [&[0x80u8, 0x00][..], &good[7..]].concat();
    let cut = entry(0, &w(0, 0, 1));
    let rows: [(Vec<u8>, &str); 9] = [
        (vec![1, 2, 3], "does not read as own asks"),
        (vec![0, 0, 0, 0], "does not read as own asks"),
        (entry(1, &w(0, 0, 1)), "local link 1"),
        (with(ANSWER, good[1], &good[6..]), "verb 0x21"),
        (with(ASK, good[1] | 2, &good[6..]), "flags 0x3"),
        (cut[..cut.len() - 1].to_vec(), "does not read as own asks"),
        (with(ASK, good[1], &[&good[6..], &[0][..]].concat()), "Trailing"),
        (with(ASK, 0, &good[6..]), "does not read as own asks"),
        (with(ASK, good[1], &long), "LongVarint"),
    ];
    for (n, (bad, says)) in rows.iter().enumerate() {
        let mut t = T::cluster();
        let (said, grew) = fault(&mut t, NodeIn::Line(LineCall::HandIn(bad)));
        assert!(said.contains(says), "row {n}: {said}");
        let mut want = Vec::new();
        tape::put_event(&mut want, &tape::Event::HandIn(bad));
        assert_eq!(grew, want, "row {n}: the step's one event is the hand-in, whole");
    }
    let mut t = T::cluster();
    let h = hello("shop", 1, Role::Client, [0; 16]);
    let (said, grew) = fault(&mut t, NodeIn::LinkUp { link: 1 << 31, hello: &h });
    assert!(said.contains("past 2^31"), "{said}");
    let mut want = Vec::new();
    tape::put_event(&mut want, &tape::Event::LinkUp { link: 1 << 31, hello: &h });
    assert_eq!(grew, want);
}

#[cfg(feature = "switch")]
#[test]
fn n1_route_forward_1_off_bites_an_own_ask() {
    bites("route-forward.1", "n_own_with_no_leader_known_is_refused_at_once");
}

#[cfg(feature = "switch")]
#[test]
fn n5_slot_table_3_off_bites_an_own_ask() {
    bites("slot-table.3", "n_own_the_judge_s_refusals_go_up_as_kind_9");
}

// N-call (server/DESIGN.md 2.9): a path call judged at the leader and
// handed up as kind 2, hand-ins in call 1, a handed-in write's answer as
// kind 9 with its number in the run, and the call's end.

/// A path call of method `m`, its argument the int 7, on
/// `["<a partition of group g>", "r"]`: ask `ask` on its link, number
/// `number` in stream 5, with a check that passes. The whole `ASK` message.
fn call(ask: u64, g: u16, number: u64) -> Vec<u8> {
    call_on(ask, g, 5, number)
}

/// A call as [`call`], on stream `stream`.
fn call_on(ask: u64, g: u16, stream: u64, number: u64) -> Vec<u8> {
    call_in(NAME, ask, g, stream, number)
}

/// A call as [`call_on`], of resource `name`.
fn call_in(name: &'static str, ask: u64, g: u16, stream: u64, number: u64) -> Vec<u8> {
    let p = part(g);
    let mut path = Vec::new();
    wire::change::put_key(&mut path, &[Step::Text(&p), Step::Text("r")], &[]);
    let head = AskHead {
        ask,
        kind: AskKind::Call,
        resource: [0; 16],
        check: Some(Check { name, version: 1, incarnation: 0 }),
        stream,
        number,
        floor: 0,
        copy: 0,
        call_id: 1,
        time_left: 1000,
        before: number - 1,
        stage: 0,
        path: &path,
        count: 0,
    };
    let mut out = Vec::new();
    let at = begin_ask(&mut out, &head);
    let mut v = Vec::new();
    put_value(&mut v, &Value::Int(7));
    put_call(&mut out, "m", &v);
    end_message(&mut out, at, 0).unwrap();
    wire::ask::ask(out[1], &out[6..], &mut Keys::new()).expect("a row's call reads strictly");
    out
}

/// One hand-in for the call of `link` and `ask` in group `g`: `outcome`,
/// then each of `numbers` a whole-row set of `["<a partition of g>",
/// "h<n>"]` to the int n.
fn hand_in(g: u16, link: u32, ask: u64, outcome: Outcome<'_>, numbers: &[u64]) -> Vec<u8> {
    hand_in_of(id(), g, link, ask, outcome, numbers)
}

/// A hand-in as [`hand_in`], of the resource of id `resource`.
fn hand_in_of(resource: [u8; 16], g: u16, link: u32, ask: u64, outcome: Outcome<'_>, numbers: &[u64]) -> Vec<u8> {
    let mut b = Vec::new();
    let head = Head { resource, group: g, link, ask };
    put_hand_in(&mut b, &head, outcome, u64::try_from(numbers.len()).unwrap());
    let p = part(g);
    for &n in numbers {
        put_number(&mut b, n);
        let row = format!("h{n}");
        let mut v = Vec::new();
        put_value(&mut v, &Value::Int(i32::try_from(n).unwrap()));
        put_ask_write(&mut b, Type::Update, &[Step::Text(&p), Step::Text(&row)], &[], None, Some(&v), Guard::None);
    }
    b
}

/// A hand-in's entry in call 1: local link 0, verb 0, flags 0, its length,
/// then its bytes.
fn hand_entry(bytes: &[u8]) -> Vec<u8> {
    let len = u32::try_from(bytes.len()).unwrap().to_le_bytes();
    [&0u32.to_le_bytes()[..], &[0, 0], &len, bytes].concat()
}

/// An int's value bytes.
fn int(n: i32) -> Vec<u8> {
    let mut v = Vec::new();
    put_value(&mut v, &Value::Int(n));
    v
}

/// A text's value bytes.
fn text(s: &str) -> Vec<u8> {
    let mut v = Vec::new();
    put_value(&mut v, &Value::Text(s.into()));
    v
}

/// An item a take gave, as the main thread reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Up {
    /// Kind 2: the link, then the whole `ASK` message.
    Call(u32, Vec<u8>),
    /// Kind 9 of a handed-in write: the call's link and ask number, the
    /// write's number in the run, and its answer.
    Hand(u32, u64, u64, A),
    /// Kind 9 of an own ask: number 0.
    Own(A),
    /// Any other kind.
    Kind(u8),
}

/// A call's end as it went on a link: its link, ask, code, value and
/// reason.
#[derive(Clone, Debug, PartialEq, Eq)]
struct End {
    link: u32,
    ask: u64,
    code: u8,
    result: Option<Vec<u8>>,
    reason: Option<String>,
}

impl T {
    /// One call 1 of `b`: the count Node took.
    fn line1(&mut self, b: &[u8]) -> u64 {
        self.step(NodeIn::Line(LineCall::HandIn(b)));
        self.out.line
    }

    /// A take that hands the kind 10: both groups of `NAME` are held and
    /// applied from their open, and the main thread knows the resource.
    fn held(&mut self) {
        assert!(items(&self.take(1 << 16)).iter().any(|i| i.0 == 10));
    }

    /// A take's items, as the main thread reads them, notices (kind 7)
    /// passed over: these rows read calls and answers.
    fn ups(&mut self) -> Vec<Up> {
        let mut keys = Keys::new();
        let mut out = Vec::new();
        for (kind, body) in items(&self.take(1 << 16)).into_iter().filter(|i| i.0 != 7) {
            let mut r = wire::Reader::new(&body);
            match kind {
                2 => {
                    let link = r.u32().unwrap();
                    out.push(Up::Call(link, body[4..].to_vec()));
                }
                9 => {
                    let link = r.u32().unwrap();
                    let ask = r.varint().unwrap();
                    let number = r.varint().unwrap();
                    assert_eq!(r.u8().unwrap(), ANSWER);
                    let flags = r.u8().unwrap();
                    let len = r.u32().unwrap();
                    let a = read_a(link, flags, r.take(u64::from(len)).unwrap(), &mut keys);
                    assert!(r.is_done(), "the message ends the item");
                    assert_eq!(a.ask, ask, "the item's ask number is its answer's");
                    out.push(if number == 0 { Up::Own(a) } else { Up::Hand(link, ask, number, a) });
                }
                k => out.push(Up::Kind(k)),
            }
        }
        out
    }

    /// The last step's `ANSWER`s, each with its value and its reason.
    fn ends(&self) -> Vec<End> {
        let mut keys = Keys::new();
        let mut out = Vec::new();
        for (link, f) in &self.out.frames {
            let read = frame::read(f, frame::CAP).unwrap();
            for m in read.messages().filter(|m| m.verb == ANSWER) {
                let a = wire::answer::answer(m.flags, m.body, &mut keys).unwrap();
                out.push(End {
                    link: *link,
                    ask: a.ask,
                    code: a.code,
                    result: a.result.map(<[u8]>::to_vec),
                    reason: a.reason.map(String::from),
                });
            }
        }
        out
    }

    /// The last step's one batch, of group `g`, committed: the answers
    /// that commit sent.
    fn place(&mut self, g: u16) -> Vec<End> {
        let batch = self.proposed();
        assert_eq!(batch.len(), 1, "one batch proposed");
        assert_eq!(batch[0].0, g);
        self.ack(T::key(g));
        self.ends()
    }
}

/// A call's end, done, with its value.
fn ended(link: u32, ask: u64, value: Vec<u8>) -> End {
    End { link, ask, code: DONE, result: Some(value), reason: None }
}

#[test]
fn n_call_at_the_leader_goes_up_once_as_kind_2_and_ends_at_its_commit() {
    let mut t = T::cluster();
    t.gain(0, 1);
    t.held();
    t.client(9);
    let c = call(0, 0, 1);
    assert_eq!(t.messages(9, &c), [], "a call taken is answered at its end, not at once");
    assert!(t.out.wake, "a call taken waits for a take: the main thread is woken");
    // Its take record is the group's batch.
    assert_eq!(t.place(0), []);
    assert_eq!(t.ups(), [Up::Call(9, c.clone())], "the link, then the whole ASK message");
    assert_eq!(t.ups(), [], "a call goes up once");
    // The run's hand-in: outcome 1, the value 8, and one write.
    let h = hand_in(0, 9, 0, Outcome::Ended(&int(8)), &[1]);
    assert_eq!(t.line1(&hand_entry(&h)), 1);
    assert_eq!(t.ends(), [], "nothing answers before the commit");
    assert_eq!(t.place(0), [ended(9, 0, int(8))], "the call's end at the commit, with its value");
    assert_eq!(t.ups(), [Up::Hand(9, 0, 1, a(9, 0, DONE).version(2))], "the write's answer, numbered, on no link");
    t.done();
}

#[test]
fn n_call_a_run_s_hand_ins_a_throw_and_a_late_hand_in() {
    let mut t = T::cluster();
    t.gain(1, 1);
    t.held();
    t.client(9);
    assert_eq!(t.messages(9, &call(0, 1, 1)), []);
    assert_eq!(t.place(1), []);
    assert_eq!(t.ups().len(), 1);
    // A yield: outcome 0 and two writes, answered at their commit.
    assert_eq!(t.line1(&hand_entry(&hand_in(1, 9, 0, Outcome::Goes, &[1, 2]))), 1);
    assert_eq!(t.place(1), []);
    let hands = [Up::Hand(9, 0, 1, a(9, 0, DONE).version(2)), Up::Hand(9, 0, 2, a(9, 0, DONE).version(3))];
    assert_eq!(t.ups(), hands);
    // A throw: `threw`, its reason a text, with the write made since.
    let threw = Outcome::Refused { code: 56, reason: &text("boom") };
    assert_eq!(t.line1(&hand_entry(&hand_in(1, 9, 0, threw, &[3]))), 1);
    let end = End { link: 9, ask: 0, code: 56, result: None, reason: Some("boom".into()) };
    assert_eq!(t.place(1), [end]);
    assert_eq!(t.ups(), [Up::Hand(9, 0, 3, a(9, 0, DONE).version(4))]);
    // A hand-in for the call, ended: late, each change `unknown` at once.
    assert_eq!(t.line1(&hand_entry(&hand_in(1, 9, 0, Outcome::Goes, &[4]))), 1);
    assert_eq!(t.proposed(), []);
    assert_eq!(t.ups(), [Up::Hand(9, 0, 4, a(9, 0, UNKNOWN))]);
    t.done();
}

/// A reason that is not a text goes as an empty text; a code with no
/// reason field carries none.
#[test]
fn n_call_a_reason_that_is_no_text() {
    let mut t = T::cluster();
    t.gain(0, 1);
    t.held();
    t.client(9);
    for (ask, code, reason, said) in [(0, 56, int(3), Some("")), (1, 22, text("m"), None)] {
        assert_eq!(t.messages(9, &call(ask, 0, ask + 1)), []);
        assert_eq!(t.place(0), []);
        assert_eq!(t.ups().len(), 1);
        let refused = Outcome::Refused { code, reason: &reason };
        assert_eq!(t.line1(&hand_entry(&hand_in(0, 9, ask, refused, &[]))), 1);
        // An end that logs nothing waits for the take record alone, which
        // committed: it goes in the hand-in's own step.
        let end = End { link: 9, ask, code, result: None, reason: said.map(String::from) };
        assert_eq!(t.ends(), [end]);
        assert_eq!(t.proposed(), []);
    }
    t.done();
}

/// A client's ask numbers on a link rise (SHAPES 7.5 field 1). A call that
/// repeats the number of an earlier call on its link, on the stream of the
/// first or on another, breaks the link's rule: the link closes `bad-shape`
/// as for any bad frame, and the call goes nowhere.
#[test]
fn n_call_a_repeated_or_falling_ask_number_closes_the_link() {
    for (second, why) in [
        (call(0, 0, 2), "the same ask number, the same stream"),
        (call_on(0, 0, 6, 1), "the same ask number, another stream"),
    ] {
        let mut t = T::cluster();
        t.gain(0, 1);
        t.held();
        t.client(9);
        assert_eq!(t.messages(9, &call(0, 0, 1)), []);
        assert_eq!(t.place(0), []);
        assert_eq!(t.ups().len(), 1);
        assert_eq!(t.frame(9, &framed(&second, 1)), [(9, BAD_SHAPE)], "{why}");
        assert_eq!(t.proposed(), [], "{why}: no call was taken");
        // The first call runs on, its link gone: its end goes nowhere, its
        // write's answer goes up, and nothing panics.
        let h = hand_in(0, 9, 0, Outcome::Ended(&int(8)), &[1]);
        assert_eq!(t.line1(&hand_entry(&h)), 1);
        assert_eq!(t.place(0), [], "{why}");
        assert_eq!(t.ups().len(), 1, "{why}: the write's answer");
        // A lower number falls too, on a link that is up.
        t.client(10);
        assert_eq!(t.messages(10, &call_on(3, 0, 7, 1)), []);
        assert_eq!(t.frame(10, &framed(&call_on(2, 0, 7, 2), 1)), [(10, BAD_SHAPE)], "{why}: a falling number");
        t.done();
    }
}

/// Plain writes keep nothing by link and ask number, so a repeated number
/// is no hole: each is judged by its stream and answered by its number.
#[test]
fn n_a_write_that_repeats_an_ask_number_is_judged_and_answered_as_any_write() {
    let mut t = T::cluster();
    t.gain(0, 1);
    t.held();
    t.client(9);
    let mut other = w(0, 0, 1);
    other.stream = 6;
    assert_eq!(t.messages(9, &w(0, 0, 1).bytes()), []);
    assert_eq!(t.place(0), [ended_write(9, 0, 1)]);
    assert_eq!(t.messages(9, &other.bytes()), []);
    assert_eq!(t.place(0), [ended_write(9, 0, 1)]);
    t.done();
}

/// A close ends the runs of its resource: the kind 9 a hand-in's commit
/// queued for a write of one goes with it, and one of another resource stays.
#[test]
fn n_call_a_close_drops_the_queued_kind_9_of_its_resource_s_runs() {
    for close in [false, true] {
        let mut t = T::cluster();
        t.gain(0, 1);
        t.held();
        t.client(9);
        assert_eq!(t.messages(9, &call(0, 0, 1)), []);
        assert_eq!(t.place(0), []);
        assert_eq!(t.ups().len(), 1);
        let h = hand_in(0, 9, 0, Outcome::Ended(&int(8)), &[1]);
        assert_eq!(t.line1(&hand_entry(&h)), 1);
        assert_eq!(t.place(0), [ended(9, 0, int(8))]);
        // The write's kind 9 is queued, not taken yet.
        if close {
            t.step(NodeIn::Line(LineCall::Close { resource: 1 }));
            assert_eq!(t.ups(), [], "a closed resource's run gets no kind 9");
        } else {
            assert_eq!(t.ups(), [Up::Hand(9, 0, 1, a(9, 0, DONE).version(2))]);
        }
        t.done();
    }
}

#[test]
fn n_call_with_no_leader_is_refused_and_a_loss_before_the_take_sends_no_kind_2() {
    let mut t = T::cluster();
    t.held();
    t.client(9);
    let none = t.messages(9, &call(0, 0, 1));
    assert_eq!(none, [a(9, 0, NO_LEADER).hints(NONE).sent()], "no leader known: refused at once");
    t.gain(0, 1);
    assert_eq!(t.messages(9, &call(1, 0, 1)), []);
    assert_eq!(t.lose(0), [a(9, 1, UNKNOWN).hints(NONE).sent()]);
    assert_eq!(t.ups(), [Up::Kind(3), Up::Kind(3)], "the gain and the loss, and no call");
    t.done();
}

#[test]
fn n_call_a_write_before_a_call_in_one_frame_is_judged_first() {
    let mut t = T::cluster();
    t.gain(0, 1);
    t.held();
    t.client(9);
    let both = [w(0, 0, 1).bytes(), call(1, 0, 2)].concat();
    assert_eq!(t.messages(9, &both), [], "no gap: the write came first and is judged first");
    assert_eq!(t.place(0), [ended_write(9, 0, 1)]);
    assert_eq!(t.ups().len(), 1, "the call goes up");
    t.done();
}

/// A write's done answer on `link`, with field 12, as a row reads it.
fn ended_write(link: u32, ask: u64, seq: u64) -> End {
    let _ = seq;
    End { link, ask, code: DONE, result: None, reason: None }
}

/// A call goes up after its resource's kind 10. Under `Inside` the open's
/// kind 10 waits from the open, and a call needs a copy that leads, so a
/// take gives the kind 10 first, then the call; a call that waits for its
/// kind 10 is a root call's, on a reopen before its restore (the rows of
/// root calls below).
#[test]
fn n_call_goes_up_after_its_resource_s_kind_10() {
    let mut t = T::cluster();
    t.gain(0, 1);
    t.client(9);
    let c = call(0, 0, 1);
    assert_eq!(t.messages(9, &c), []);
    assert_eq!(t.ups(), [Up::Kind(3), Up::Kind(10), Up::Call(9, c)], "kind 10 before kind 2");
    t.done();
}

#[test]
fn n_call_forwarded_once_with_its_path_and_method_and_its_end_relayed_back() {
    let mut t = T::cluster();
    t.peer_leads(0);
    t.member(2, PEER);
    t.client(9);
    assert_eq!(t.tick(5), []);
    let c = call(4, 0, 2);
    t.messages(9, &c);
    let (link, f) = t.out.frames[0].clone();
    assert_eq!(link, 2);
    let read = frame::read(&f, frame::CAP).unwrap();
    let m = read.messages().next().unwrap();
    let mut keys = Keys::new();
    let q = wire::ask::ask(m.flags, m.body, &mut keys).unwrap();
    let mine = wire::ask::ask(c[1], &c[6..], &mut keys).unwrap();
    assert_eq!((q.kind, q.ask, q.resource, q.check.is_none()), (AskKind::Call, 0, id(), true));
    assert_eq!((q.rows.bytes(), q.path.bytes()), (mine.rows.bytes(), mine.path.bytes()), "its path as it came");
    assert_eq!(q.call, mine.call, "its method and argument as they came");
    assert_eq!((q.stream, q.number, q.before, q.call_id), (5, 2, 1, 1));
    // The leader's end, with its value, back under the client's ask number.
    let said = wire::answer::Answer { result: Some(&int(8)), ..answer_said(0, DONE) };
    let mut msg = Vec::new();
    wire::answer::put_answer(&mut msg, &said).unwrap();
    t.messages(2, &msg);
    let back = t.ends();
    assert_eq!(back.len(), 1);
    assert_eq!((back[0].link, back[0].ask, back[0].code, back[0].result.clone()), (9, 4, DONE, Some(int(8))));
    t.done();
}

/// An `ANSWER` of `code` to `ask`, every other field empty.
fn answer_said(ask: u64, code: u8) -> wire::answer::Answer<'static> {
    wire::answer::Answer {
        ask,
        stage: 0,
        code,
        version: None,
        skipped: false,
        retry_after: None,
        moved_to: None,
        current: None,
        reason: None,
        result: None,
        methods: 0,
        check: None,
    }
}

#[test]
fn n_call_an_own_ask_and_a_hand_in_in_one_call_1() {
    let mut t = T::cluster();
    t.gain(0, 1);
    t.held();
    t.client(9);
    assert_eq!(t.messages(9, &call(0, 0, 1)), []);
    assert_eq!(t.place(0), []);
    assert_eq!(t.ups().len(), 1);
    let b = [
        entry(0, &W { stream: 6, ..w(3, 0, 1).plain() }),
        hand_entry(&hand_in(0, 9, 0, Outcome::Ended(&int(1)), &[1])),
    ]
    .concat();
    assert_eq!(t.line1(&b), 2, "an own ask and a hand-in, each counted");
    assert_eq!(t.place(0), [ended(9, 0, int(1))]);
    let got = t.ups();
    assert_eq!(got.len(), 2);
    assert!(got.contains(&Up::Own(a(0, 3, DONE).version(2))), "{got:?}");
    assert!(got.contains(&Up::Hand(9, 0, 1, a(9, 0, DONE).version(3))), "{got:?}");
    t.done();
}

/// Call 1's faults: a hand-in naming a resource not open, group 2, and
/// flags that are not 0; since S7b, a hand-in of group "none" for a call
/// Node does not keep, and one that does not read. Each panics after its
/// record, the input whole as the step's one event.
#[test]
fn n_call_a_hand_in_s_faults_panic_after_their_record() {
    let other = {
        let mut b = hand_in(0, 9, 0, Outcome::Goes, &[]);
        b[..16].copy_from_slice(&[7; 16]);
        b
    };
    let two = {
        let mut b = hand_in(0, 9, 0, Outcome::Goes, &[]);
        b[16] = 2;
        b
    };
    let none = root_end(9, 0, Outcome::Ended(&int(1)));
    let goes = root_end(9, 0, Outcome::Goes);
    let mut flagged = hand_entry(&hand_in(0, 9, 0, Outcome::Goes, &[]));
    flagged[5] = 1;
    let rows: [(Vec<u8>, &str); 5] = [
        (hand_entry(&other), "a resource not open"),
        (hand_entry(&two), "group 2"),
        (hand_entry(&none), "which Node does not keep"),
        (hand_entry(&goes), "does not read"),
        (flagged, "flags 0x1"),
    ];
    for (n, (bad, says)) in rows.iter().enumerate() {
        let mut t = T::cluster();
        let (said, grew) = fault(&mut t, NodeIn::Line(LineCall::HandIn(bad)));
        assert!(said.contains(says), "row {n}: {said}");
        let mut want = Vec::new();
        tape::put_event(&mut want, &tape::Event::HandIn(bad));
        assert_eq!(grew, want, "row {n}: the step's one event is the hand-in, whole");
    }
}

// N-call, S7b (server/DESIGN.md 2.9): a root call taken at once on any
// server, its end of group "none" answered at once; an own call of the
// line taken at its leader and handed up on local link 0 with bit 31; and
// the two rows S7a's recheck asked for.

/// Node's name for local link 0: bit 31 set.
const LOCAL: u32 = 1 << 31;

/// SHAPES 11.7's `threw`.
const THREW: u8 = 56;

/// A root call of method `m`, its argument the int 7, of resource `name`:
/// ask `ask` on its link, in stream `stream` with number 0, with a check
/// that passes, and a path of no step. The whole `ASK` message.
fn root_call(ask: u64, name: &'static str, stream: u64) -> Vec<u8> {
    let head = AskHead {
        ask,
        kind: AskKind::Call,
        resource: [0; 16],
        check: Some(Check { name, version: 1, incarnation: 0 }),
        stream,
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
    let mut out = Vec::new();
    let at = begin_ask(&mut out, &head);
    put_call(&mut out, "m", &int(7));
    end_message(&mut out, at, 0).unwrap();
    wire::ask::ask(out[1], &out[6..], &mut Keys::new()).expect("a root call reads strictly");
    out
}

/// A root call's end: one hand-in of group "none" for the call `ask` on
/// `link`, with no change.
fn root_end(link: u32, ask: u64, outcome: Outcome<'_>) -> Vec<u8> {
    let mut b = Vec::new();
    put_hand_in(&mut b, &Head::of_no_group(link, ask), outcome, 0);
    b
}

/// An own ask's entry in call 1: local link 0, then the whole message.
fn own_entry(message: &[u8]) -> Vec<u8> {
    [&0u32.to_le_bytes()[..], message].concat()
}

#[test]
fn n_call_a_root_call_is_taken_at_once_and_its_end_answered_at_once() {
    let mut t = T::reopened();
    t.client(9);
    // This copy leads nothing, and the resource is not held yet: its
    // restore has not come.
    let c = root_call(0, NAME, 5);
    assert_eq!(t.messages(9, &c), [], "taken, with no group and no leader: no answer until its end");
    assert!(!t.out.wake, "nothing to hand up before its resource's kind 10");
    assert_eq!(t.proposed(), [], "no group logs it");
    t.restore();
    assert!(t.out.wake, "the kind 10 and the call wait: the main thread is woken");
    assert_eq!(t.ups(), [Up::Kind(10), Up::Call(9, c)], "after its kind 10, the link and the whole ASK message");
    assert_eq!(t.ups(), [], "a root call goes up once");
    // Its end, of group "none": answered at once, done, with the value and
    // field 12, since its check was owed.
    assert_eq!(t.line1(&hand_entry(&root_end(9, 0, Outcome::Ended(&int(8))))), 1);
    assert_eq!(t.ends(), [ended(9, 0, int(8))]);
    assert_eq!(t.sent(), [a(9, 0, DONE).hints(NONE).sent()], "with field 12");
    assert_eq!(t.proposed(), [], "no group logs its end");
    // A second ends with a throw: `threw` and its reason.
    assert_eq!(t.messages(9, &root_call(1, NAME, 5)), []);
    assert!(t.out.wake, "a root call taken wakes the main thread once its kind 10 has gone");
    assert_eq!(t.ups().len(), 1);
    let threw = text("boom");
    assert_eq!(t.line1(&hand_entry(&root_end(9, 1, Outcome::Refused { code: THREW, reason: &threw }))), 1);
    assert_eq!(t.ends(), [End { link: 9, ask: 1, code: THREW, result: None, reason: Some("boom".into()) }]);
    t.done();
}

/// A root call answered while it waits for its resource's kind 10 goes up
/// no more: its end took it out of the calls Node holds.
#[test]
fn n_call_a_root_call_answered_while_it_waits_for_its_kind_10_goes_up_no_more() {
    let mut t = T::reopened();
    t.client(9);
    assert_eq!(t.messages(9, &root_call(0, NAME, 5)), []);
    assert_eq!(t.ups(), [], "taken, and waiting for the kind 10");
    assert_eq!(t.line1(&hand_entry(&root_end(9, 0, Outcome::Ended(&int(8))))), 1);
    assert_eq!(t.ends(), [ended(9, 0, int(8))], "its end answers it");
    t.restore();
    assert_eq!(t.ups(), [Up::Kind(10)], "the open, and no call");
    t.done();
}

#[test]
fn n_call_an_own_call_goes_up_on_local_link_0_with_bit_31_and_ends_as_kind_9() {
    let mut t = T::cluster();
    t.gain(0, 1);
    t.held();
    // A root call of the line, a handler's call on its root lens: taken at
    // once, up with Node's name for the local link, ended as kind 9.
    let root = root_call(0, NAME, 6);
    assert_eq!(t.line1(&own_entry(&root)), 1);
    assert_eq!(t.ups(), [Up::Call(LOCAL, root)]);
    assert_eq!(t.line1(&hand_entry(&root_end(LOCAL, 0, Outcome::Ended(&int(8))))), 1);
    assert_eq!(t.out.frames, [], "an own ask's answer goes on no link");
    assert_eq!(t.ups(), [Up::Own(a(0, 0, DONE).hints(ME_0))], "number 0, on local link 0, with field 12");
    // A path call of the line, at the leader of its group.
    let c = call_on(1, 0, 6, 1);
    assert_eq!(t.line1(&own_entry(&c)), 1);
    assert_eq!(t.place(0), []);
    assert_eq!(t.ups(), [Up::Call(LOCAL, c)]);
    // Its run's hand-in names that link: its write's answer comes up on it
    // with its number, and the call's end as an own ask's, number 0.
    assert_eq!(t.line1(&hand_entry(&hand_in(0, LOCAL, 1, Outcome::Ended(&int(9)), &[1]))), 1);
    assert_eq!(t.place(0), [], "nothing on a link");
    assert_eq!(t.ups(), [Up::Hand(LOCAL, 1, 1, a(LOCAL, 1, DONE).version(2)), Up::Own(a(0, 1, DONE).hints(ME_0))]);
    t.done();
}

#[test]
fn n_call_a_close_drops_a_root_call_kept() {
    let mut t = T::cluster();
    t.held();
    t.client(9);
    assert_eq!(t.messages(9, &root_call(0, NAME, 5)), []);
    t.step(NodeIn::Line(LineCall::Close { resource: 1 }));
    assert_eq!(t.sent(), [], "dropped with no answer");
    assert_eq!(t.ups(), [], "and it never goes up");
    // Its end now names a call Node does not keep: the caller's fault.
    let end = hand_entry(&root_end(9, 0, Outcome::Ended(&int(1))));
    let (said, _) = fault(&mut t, NodeIn::Line(LineCall::HandIn(&end)));
    assert!(said.contains("which Node does not keep"), "{said}");
}

/// The ask-number check is per link (S7a's "In Node", item 9): a second
/// link's call may carry a number at or below the first link's; its link
/// stays up and its call is taken. Asked for by S7a's recheck.
#[test]
fn n_call_ask_numbers_rise_per_link_not_across_links() {
    let mut t = T::cluster();
    t.gain(0, 1);
    t.held();
    for link in [9, 10, 11] {
        t.client(link);
    }
    let (first, below, same) = (call(5, 0, 1), call_on(3, 0, 6, 1), call_on(5, 0, 7, 1));
    assert_eq!(t.messages(9, &first), []);
    assert_eq!(t.place(0), []);
    assert_eq!(t.messages(10, &below), [], "a number below the first link's: the link stays up");
    assert_eq!(t.place(0), []);
    assert_eq!(t.messages(11, &same), [], "the first link's own number: the link stays up");
    assert_eq!(t.place(0), []);
    assert_eq!(t.ups(), [Up::Call(9, first), Up::Call(10, below), Up::Call(11, same)], "each call taken");
    t.done();
}

/// A close takes the queued kind 9 of its own runs alone: a second
/// resource's run's kind 9 and an own ask's, queued before and after the
/// one it drops, stay, in their order. Asked for by S7a's recheck.
#[test]
fn n_call_a_close_keeps_another_resource_s_queued_kind_9_and_an_own_ask_s_in_order() {
    const OTHER: &str = "totals";
    let other = resource_id("shop", OTHER);
    let mut t = T::cluster();
    assert_eq!(t.open(OTHER), 2);
    for r in [id(), other] {
        t.elect((r, 0), 1);
    }
    assert_eq!(items(&t.take(1 << 16)).iter().filter(|i| i.0 == 10).count(), 2);
    let commit = |t: &mut T, resource: [u8; 16]| t.ack((resource, 0));
    t.client(9);
    // A call of each resource, each taken at its group 0.
    let (mine, theirs) = (call(0, 0, 1), call_in(OTHER, 1, 0, 6, 1));
    assert_eq!(t.messages(9, &[&mine[..], &theirs].concat()), []);
    commit(&mut t, id());
    commit(&mut t, other);
    assert_eq!(t.ups(), [Up::Call(9, mine), Up::Call(9, theirs)]);
    // Queued in this order: the second resource's run's write, the first's,
    // then an own write to the second resource.
    assert_eq!(t.line1(&hand_entry(&hand_in_of(other, 0, 9, 1, Outcome::Goes, &[1]))), 1);
    commit(&mut t, other);
    assert_eq!(t.line1(&hand_entry(&hand_in(0, 9, 0, Outcome::Goes, &[1]))), 1);
    commit(&mut t, id());
    // With no check: field 3 names the resource, and no field 12 comes back.
    let own = W { check: None, resource: other, stream: 7, ..w(3, 0, 1) };
    assert_eq!(t.line1(&entry(0, &own)), 1);
    commit(&mut t, other);
    t.step(NodeIn::Line(LineCall::Close { resource: 1 }));
    let got = t.ups();
    assert_eq!(got.len(), 2, "the closed resource's run's kind 9 goes, and only it: {got:?}");
    assert!(matches!(got[0], Up::Hand(9, 1, 1, _)), "the second resource's run's first: {got:?}");
    assert!(matches!(&got[1], Up::Own(x) if x.ask == 3 && x.code == DONE), "then the own ask's: {got:?}");
    t.done();
}

// ---- N-fresh: a fresh point (server/DESIGN.md 2.13) ----

/// A Node with `NAME` open, a follower whose leader known is server 1 on
/// both groups, in term 1.
fn followed() -> T {
    let mut t = T::cluster();
    for g in 0..2 {
        t.peer_leads(g);
    }
    t
}

impl T {
    /// Call 9 on resource 1: the point's number, and the read indexes it
    /// asked, each its group and point, as they went out: a follower's to
    /// its leader, its context the life's tag and the point; a leader's on
    /// its heartbeat to its peers, whose context is Raft's own.
    fn fresh(&mut self) -> (u64, Vec<(u16, u64)>) {
        self.step(NodeIn::Line(LineCall::Fresh { resource: 1 }));
        let point = self.out.line;
        let mut reads = Vec::new();
        for (_, f) in &self.out.frames {
            let read = frame::read(f, frame::CAP).unwrap();
            for m in read.messages().filter(|m| m.verb == frame::APPEND) {
                let Ok(wire::raft::Raft::Append(a)) = wire::raft::read(m.verb, m.flags, m.body, wire::raft::MOST)
                else {
                    panic!("an APPEND that does not read");
                };
                let (Some(c), g) = (a.fields.context, a.fields.head.group) else { continue };
                assert_eq!(g.resource, id());
                let read = if a.fields.kind == Kind::ReadIndex {
                    assert_eq!(&c[..8], &self.peers.life[..]);
                    (g.group, u64::from_le_bytes(c[8..16].try_into().unwrap()))
                } else {
                    (g.group, point)
                };
                if !reads.contains(&read) {
                    reads.push(read);
                }
            }
        }
        (point, reads)
    }

    /// Read index `index` for point `point` of group `g`, as Raft gives it
    /// back: on a follower, its leader's answer; on a leader, its peer's
    /// answer to the last heartbeat that carried one, whose index is the
    /// leader's commit when it was asked, and whose point is the one asked.
    fn read_index(&mut self, g: u16, index: u64, point: u64) {
        let key = T::key(g);
        let v = self.view(key);
        let (from, kind, ctx) = match v.leader {
            Some(l) if !v.leads => (l, Kind::ReadIndex, self.peers.context(point)),
            _ => (self.peers.helper(), Kind::Heartbeat, self.peers.beats[&key].clone()),
        };
        let (id, me) = (self.peers.id(from), self.peers.id(self.peers.me));
        let m = inside::appended(key, (id, me, v.term), index, kind, Some(&ctx));
        self.by_peer(from, &m);
    }

    /// Group `g`'s leader, server 1, commits Raft's own entry after the
    /// copy's last, and the copy applies it.
    fn apply_own(&mut self, g: u16) {
        self.feed(T::key(g), 1, &[&[]], true);
    }

    /// The kind 12 items of a take: each point and whether it was reached.
    fn ended(&mut self) -> Vec<(u64, bool)> {
        items(&self.take(1 << 16))
            .into_iter()
            .filter(|i| i.0 == 12)
            .map(|(_, b)| {
                let mut r = wire::Reader::new(&b);
                let point = r.varint().unwrap();
                let state = r.u8().unwrap();
                assert!(r.is_done() && state <= 1, "a kind 12 item of one form: {b:?}");
                (point, state == 0)
            })
            .collect()
    }
}

#[test]
fn n_fresh_a_point_is_reached_once_both_groups_apply_their_read_index() {
    let mut t = followed();
    assert_eq!(t.fresh(), (1, vec![(0, 1), (1, 1)]));
    assert_eq!(t.ended(), []);
    // Group 1's read index is applied already; group 0's is not.
    t.read_index(1, 0, 1);
    t.read_index(0, 2, 1);
    t.apply_own(0);
    assert_eq!(t.ended(), [], "group 0 has applied 1 of 2");
    t.apply_own(0);
    assert!(t.out.wake, "the point's end wakes the main thread");
    assert_eq!(t.ended(), [(1, true)]);
    // The next point is 2, and a read index Raft gives for the point that
    // ended is passed over.
    t.read_index(0, 9, 1);
    assert_eq!(t.fresh().0, 2);
    t.done();
}

#[test]
fn n_fresh_a_group_that_reaches_first_waits_for_the_other() {
    let mut t = followed();
    t.fresh();
    t.read_index(1, 0, 1);
    assert_eq!(t.ended(), [], "group 0 has no read index yet");
    t.read_index(0, 1, 1);
    // A second read index for group 0 is passed over: the first stands.
    t.read_index(0, 0, 1);
    assert_eq!(t.ended(), [], "group 0 waits for index 1");
    t.apply_own(0);
    assert_eq!(t.ended(), [(1, true)]);
    t.done();
}

#[test]
fn n_fresh_a_read_index_names_its_own_group() {
    // Group 1 applying past group 0's read index reaches nothing.
    let mut t = followed();
    t.fresh();
    t.read_index(0, 1, 1);
    t.read_index(1, 0, 1);
    t.apply_own(1);
    t.apply_own(1);
    assert_eq!(t.ended(), []);
    t.apply_own(0);
    assert_eq!(t.ended(), [(1, true)]);
}

#[test]
fn n_fresh_no_leader_known_ends_the_point_at_once() {
    let mut t = T::cluster();
    t.peer_leads(0);
    t.take(1 << 16);
    let (point, reads) = t.fresh();
    assert_eq!((point, reads), (1, vec![]), "no read index asked while group 1 knows no leader");
    assert!(t.out.wake);
    assert_eq!(t.ended(), [(1, false)]);
    // A copy that leads knows a leader: itself.
    t.gain(1, 1);
    assert_eq!(t.fresh(), (2, vec![(0, 2), (1, 2)]));
    t.done();
}

#[test]
fn n_fresh_a_point_past_its_wait_ends_not_reached() {
    let mut t = followed();
    t.tick(100);
    t.fresh();
    t.tick(100 + FRESH_MS - 1);
    assert_eq!(t.ended(), []);
    t.tick(100 + FRESH_MS);
    assert_eq!(t.ended(), [(1, false)]);
    // Its read index, late, is passed over.
    t.read_index(0, 0, 1);
    t.read_index(1, 0, 1);
    assert_eq!(t.ended(), []);
    t.done();
}

#[test]
fn n_fresh_a_point_before_the_first_tick_is_timed_from_it() {
    let mut t = followed();
    t.fresh();
    t.tick(1000);
    t.tick(1000 + FRESH_MS - 1);
    assert_eq!(t.ended(), [], "timed from the first tick, not from 0");
    t.tick(1000 + FRESH_MS);
    assert_eq!(t.ended(), [(1, false)]);
}

#[test]
fn n_fresh_a_close_drops_its_points_with_no_item() {
    let mut t = followed();
    t.fresh();
    t.step(NodeIn::Line(LineCall::Close { resource: 1 }));
    t.tick(1000);
    t.tick(1000 + FRESH_MS);
    assert_eq!(t.ended(), []);
    t.done();
}

#[test]
fn n_fresh_a_close_drops_a_point_ended_but_not_yet_taken() {
    // A row of S5c's review: a point that ended before the close, its item
    // not yet gathered, goes with the close too (SHAPES 10.3, kind 12).
    let mut t = T::cluster();
    t.peer_leads(0);
    assert_eq!(t.fresh(), (1, vec![]), "group 1 knows no leader: the point ends at once");
    t.step(NodeIn::Line(LineCall::Close { resource: 1 }));
    assert_eq!(t.ended(), []);
    t.done();
}

#[test]
fn n_fresh_a_point_on_a_leader_is_reached() {
    // A row of S5c's review: a copy that leads both groups asks its own read
    // index, and is reached once Raft gives it.
    let mut t = T::cluster();
    t.gain(0, 1);
    t.gain(1, 1);
    assert_eq!(t.fresh(), (1, vec![(0, 1), (1, 1)]));
    t.read_index(0, 0, 1);
    assert_eq!(t.ended(), []);
    t.read_index(1, 0, 1);
    assert_eq!(t.ended(), [(1, true)]);
    t.done();
}

#[test]
fn n_fresh_kind_12_comes_after_the_notices_of_its_entries() {
    // An entry with a batch applied in the step that reaches the point: its
    // notices go up in the same take, before kind 12. This take turns
    // listening on, so its rows go up to read again, as kind 8, in place of
    // the notices (SHAPES 10.3), and before kind 12 too.
    let mut t = followed();
    t.step(NodeIn::Line(LineCall::Listen { resource: 1, on: true, fields: &[0] }));
    t.fresh();
    // Group 0's read index is its write's entry, after the gain's own.
    t.read_index(0, 2, 1);
    t.read_index(1, 0, 1);
    t.gain(0, 2);
    t.client(9);
    assert_eq!(t.send(9, &[w(1, 0, 1)]), []);
    t.commits(0);
    let kinds: Vec<u8> =
        items(&t.take(1 << 16)).iter().map(|i| i.0).filter(|k| (7..=8).contains(k) || *k == 12).collect();
    assert_eq!(kinds, [8, 12]);
}

#[test]
fn n_fresh_the_tape_holds_the_call_and_the_read_index() {
    let mut t = followed();
    t.fresh();
    t.read_index(0, 3, 1);
    let read = tape::read(&t.tape.buf).unwrap();
    let events: Vec<_> = read.iter().collect();
    let at = events.iter().position(|e| matches!(e, tape::Event::Fresh { resource: 1 })).expect("the call");
    // The read index comes back in its leader's frame, on the tape as that
    // frame, the last input.
    let frame = |e: &&tape::Event<'_>| matches!(e, tape::Event::Frame { link, .. } if *link == inside::LINK + 1);
    assert_eq!(events[at..].iter().filter(frame).count(), 1, "{events:?}");
    t.done();
}

#[test]
fn n_fresh_of_a_resource_not_open_panics_after_its_record() {
    let mut t = T::new();
    let r = catch_unwind(AssertUnwindSafe(|| {
        t.node.step(NodeIn::Line(LineCall::Fresh { resource: 4 }), &mut t.tape, &mut t.out);
    }));
    assert!(r.is_err());
    let events: Vec<_> = tape::read(&t.tape.buf).unwrap().iter().collect();
    assert!(matches!(events.last(), Some(tape::Event::Fresh { resource: 4 })));
}

// N-held: a picture built across steps (client/DESIGN.md 2.10, "A picture
// across steps"; server/DESIGN.md 2.11, "Pictures").

/// A step's walks of pictures visit at most this many places and write at
/// most this many bytes of rows, and the row or piece that reaches it (the
/// client page's 2.10, "A picture across steps").
const WALK_PLACES: u32 = 4096;
const WALK_BYTES: u64 = 64 << 10;

/// Rows by key: each one's version's sequence and value's bytes.
type Rows = alloc::collections::BTreeMap<Vec<u8>, (u64, Vec<u8>)>;

/// What a watcher made of its link's frames: the picture's rows and
/// place, then the rows with each `DELTA` after it folded in; each
/// `DELTA` record's slot and sequence, in order; the `END`s; and each
/// step's picture rows and their bytes.
#[derive(Default)]
struct Watcher {
    rows: Rows,
    place: Option<Vec<(u16, u64)>>,
    state: Rows,
    seqs: Vec<(u16, u64)>,
    ends: Vec<u8>,
    steps: Vec<(u64, u64)>,
}

impl Watcher {
    /// Whether the picture's last part came.
    fn done(&self) -> bool {
        self.place.is_some()
    }

    /// One frame, read strictly as a client reads it; a picture's rows
    /// here are whole, and a `DELTA` comes only after the last part.
    fn read(&mut self, f: &[u8], step: &mut (u64, u64)) {
        let mut keys = Keys::new();
        let read = frame::read(f, frame::CAP).unwrap();
        for m in read.messages() {
            match m.verb {
                SNAP => {
                    assert!(!self.done(), "a part after the last");
                    let s = wire::flow::snap(m.flags, m.body, &mut keys).unwrap();
                    assert!(s.piece.is_none() && !s.cut, "no row is cut here");
                    for r in s.rows {
                        let key = r.key.bytes().to_vec();
                        step.0 += 1;
                        step.1 += u64::try_from(key.len() + r.value.len()).unwrap() + 2;
                        self.rows.insert(key, (r.version.seq(), r.value.to_vec()));
                    }
                    if let Some(place) = s.place {
                        self.place = Some(place.map(|(slot, v)| (slot, v.seq())).collect());
                        self.state = self.rows.clone();
                    }
                }
                DELTA => {
                    assert!(self.done(), "a DELTA before the picture's last part");
                    let d = wire::flow::delta(m.body, &mut keys).unwrap();
                    for run in d.runs {
                        for rec in run.records() {
                            let wire::record::Body::Change { change, .. } = rec.body else { continue };
                            self.seqs.push((change.slot(4095), rec.seq));
                            assert_eq!(change.path().left(), 0, "whole-row sets alone here");
                            let key = change.rows().bytes().to_vec();
                            match change.value() {
                                Some(v) => self.state.insert(key, (rec.seq, v.to_vec())),
                                None => self.state.remove(&key),
                            };
                        }
                    }
                }
                END => self.ends.push(wire::flow::end(m.body).unwrap().code),
                v => panic!("verb {v:#x} on a watched link"),
            }
        }
    }
}

/// Row names `r<k>` for `k` in `range`.
fn names(range: core::ops::Range<u64>) -> Vec<&'static str> {
    range.map(|k| &*Box::leak(format!("r{k}").into_boxed_str())).collect()
}

impl T {
    /// Group 0's rows as they stand.
    fn rows0(&self) -> Rows {
        let (g, c) = self.node.group(1, 0).unwrap();
        let mut rows = Rows::new();
        g.rows(c, &mut |key, v, value| {
            rows.insert(key.to_vec(), (v.seq(), value.to_vec()));
        });
        rows
    }

    /// A whole-row set of each of `rows` of partition `p` in group 0, a
    /// value of `pad` bytes, in frames of 500 on client link `link`, each
    /// committed and applied; `n`, the stream's last number, counts them.
    fn fill(&mut self, link: u32, p: &str, rows: &[&'static str], pad: usize, n: &mut u64) {
        for chunk in rows.chunks(500) {
            let asks: Vec<W> = chunk
                .iter()
                .map(|&row| {
                    *n += 1;
                    W { part: p.into(), row, bytes: true, pad, ..w(*n, 0, *n).plain() }
                })
                .collect();
            self.send(link, &asks);
            self.ack(T::key(0));
        }
    }

    /// One frame of a whole-row set of each of `rows` of partition `p` in
    /// group 0, a value of `pad` bytes, on client link `link`, committed
    /// and applied as one batch: the links its apply closed.
    fn fill_once(&mut self, link: u32, p: &str, rows: &[&'static str], pad: usize, n: &mut u64) -> Vec<(u32, u8)> {
        let asks: Vec<W> = rows
            .iter()
            .map(|&row| {
                *n += 1;
                W { part: p.into(), row, bytes: true, pad, ..w(*n, 0, *n).plain() }
            })
            .collect();
        self.send(link, &asks);
        self.ack_closing(T::key(0))
    }

    /// Link `link` a client's, its frames kept, and its whole resource's
    /// `SUB` of group 0 sent on it.
    fn watch(&mut self, link: u32) {
        self.client(link);
        self.watched = Some((link, Vec::new()));
        assert_eq!(self.frame(link, &framed(&whole(1, 0), 1)), []);
    }

    /// Rounds until the watched link's picture has gone and nothing more
    /// comes: each round reads the frames the link was handed, calls
    /// `mid`, then the network takes those frames (`Sent`, a step). It
    /// gives the rounds.
    fn drive(&mut self, w: &mut Watcher, mid: &mut dyn FnMut(&mut T, u64)) -> u64 {
        let link = self.watched.as_ref().unwrap().0;
        for round in 1..=10_000 {
            let frames = core::mem::take(&mut self.watched.as_mut().unwrap().1);
            let mut step = (0, 0);
            for f in &frames {
                w.read(f, &mut step);
            }
            w.steps.push(step);
            if (w.done() || !w.ends.is_empty()) && frames.is_empty() && round > 8 {
                return round;
            }
            mid(self, round);
            let count = frames.iter().map(|f| u64::try_from(f.len()).unwrap()).sum();
            self.step(NodeIn::Sent { link, count });
        }
        panic!("the picture never went");
    }
}

/// A whole resource's picture larger than its link's queue cap is served
/// whole across steps: no `END`, the queue never past its cap, and the
/// rows the group's.
#[test]
fn n_held_a_picture_past_the_queue_cap_is_served_whole() {
    let cap = 16 << 10;
    let mut t = T::dialed(Dials { queue_cap: cap, ..DIALS });
    t.gain(0, 1);
    t.client(3);
    let (p, mut n) = (part(0), 0);
    t.fill(3, &p, &names(0..300), 100, &mut n);
    t.watch(4);
    let mut w = Watcher::default();
    t.drive(&mut w, &mut |_, _| {});
    assert_eq!(w.ends, [], "no END");
    assert!(w.done(), "the last part came");
    assert!(w.steps.iter().filter(|s| s.0 > 0).count() > 2, "the picture went across steps: {:?}", w.steps);
    assert_eq!(w.state, t.rows0(), "the picture holds the group's rows");
    let c = t.node.flow().counts();
    assert!(c.peak <= cap, "peak {} past the cap {cap}", c.peak);
    assert_eq!(c.waited, 1, "one picture waited for room");
    t.done();
}

/// Writes that land while a picture is part sent, a leader change among
/// them, reach the subscriber once each: none in the picture, which holds
/// the rows as they stood at its start, each as a `DELTA` record after
/// its last part, and the rows the client folds are the group's.
#[test]
fn n_held_writes_while_a_picture_is_part_sent_reach_it_once() {
    let mut t = T::dialed(Dials { queue_cap: 12 << 10, ..DIALS });
    t.gain(0, 1);
    t.client(3);
    let (p, mut n) = (part(0), 0);
    t.fill(3, &p, &names(0..300), 100, &mut n);
    let start = t.rows0();
    t.watch(4);
    let mut w = Watcher::default();
    let mut after = 0;
    t.drive(&mut w, &mut |t, round| {
        let rows = match round {
            2 => names(0..10),
            3 => names(290..300),
            4 => {
                t.lose(0);
                t.gain(0, 3);
                names(140..150)
            }
            5 => names(295..305),
            _ => return,
        };
        assert!(t.node.pictures().0 == 1, "round {round}: the picture is part sent");
        after += rows.len();
        t.fill(3, &p, &rows, 50 + usize::try_from(round).unwrap(), &mut n);
    });
    assert_eq!(w.ends, [], "no END");
    assert_eq!(w.rows, start, "the picture holds the rows as they stood at its start");
    let place = w.place.clone().unwrap();
    let at = place.iter().find(|s| s.0 == slot(&p)).unwrap().1;
    assert!(w.seqs.iter().all(|&(s, q)| s == slot(&p) && q > at), "no DELTA record is in the picture");
    let mut seqs = w.seqs.clone();
    seqs.dedup();
    assert_eq!((seqs.len(), w.seqs.len()), (after, after), "each write once");
    assert_eq!(w.state, t.rows0(), "the client's rows are the group's");
    assert_eq!(t.node.pictures(), (0, 0), "the hold and its copies went");
    t.done();
}

/// A link closed while its picture is part sent lets its hold go, and a
/// later picture on a new link is whole; a resource closed while its
/// picture is part sent lets its hold go too.
#[test]
fn n_held_a_link_or_a_resource_closed_mid_picture_lets_its_hold_go() {
    let mut t = T::dialed(Dials { queue_cap: 16 << 10, ..DIALS });
    t.gain(0, 1);
    t.client(3);
    let (p, mut n) = (part(0), 0);
    t.fill(3, &p, &names(0..300), 100, &mut n);
    t.watch(4);
    assert_eq!(t.node.pictures().0, 1, "the picture waits for room");
    t.fill(3, &p, &names(290..300), 60, &mut n);
    assert!(t.node.pictures().1 > 0, "rows not yet walked were saved");
    t.step(NodeIn::LinkDown { link: 4 });
    assert_eq!(t.node.pictures(), (0, 0), "the hold went with its link");
    t.fill(3, &p, &names(0..10), 70, &mut n);
    t.watch(5);
    let mut w = Watcher::default();
    t.drive(&mut w, &mut |_, _| {});
    assert_eq!(w.ends, [], "no END");
    assert_eq!(w.state, t.rows0(), "a new link's picture is whole");
    t.client(6);
    t.frame(6, &framed(&whole(1, 0), 1));
    assert_eq!(t.node.pictures().0, 1, "the picture waits for room");
    t.step(NodeIn::Line(LineCall::Close { resource: 1 }));
    assert_eq!(t.node.pictures(), (0, 0), "the hold went with its resource");
    t.done();
}

/// No step's walk passes the bound: at most 4,096 places and 64 KiB of
/// rows a step, and the row that reaches it, with the queue's cap far
/// off: on a picture of large rows, on one of many small ones, and on one
/// of places whose rows were removed, which the walk visits and writes
/// nothing of. A step frames the parts its walk wrote and the part the
/// step before left open.
#[test]
fn n_held_no_step_s_walk_passes_the_bound() {
    let part_cap = 2 << 10;
    let one = part_cap + 1100;
    for (rows, pad, removed) in [(200, 1000, 0), (6000, 1, 0), (6000, 1, 5700)] {
        let mut t = T::dialed(Dials { part_cap, ..DIALS });
        t.gain(0, 1);
        t.client(3);
        let (p, mut n) = (part(0), 0);
        t.fill(3, &p, &names(0..rows), pad, &mut n);
        for chunk in names(0..removed).chunks(500) {
            let asks: Vec<W> = chunk
                .iter()
                .map(|&row| {
                    n += 1;
                    W { part: p.clone(), row, remove: true, ..w(n, 0, n).plain() }
                })
                .collect();
            t.send(3, &asks);
            t.ack(T::key(0));
        }
        t.watch(4);
        let mut walks = Vec::new();
        let mut w = Watcher::default();
        t.drive(&mut w, &mut |t, _| walks.push(t.node.walked()));
        walks.push(t.node.walked());
        assert_eq!(w.ends, [], "no END");
        assert_eq!(w.state, t.rows0(), "the picture is whole");
        assert_eq!(u64::try_from(w.rows.len()).unwrap(), rows - removed);
        for &(places, bytes) in &w.steps {
            assert!(places <= u64::from(WALK_PLACES) + one / 10, "{places} rows in a step: {:?}", w.steps);
            assert!(bytes <= WALK_BYTES + 2 * one, "{bytes} bytes of rows in a step: {:?}", w.steps);
        }
        for &(places, bytes) in &walks {
            assert!(places <= WALK_PLACES && bytes <= WALK_BYTES + 1100, "a walk of {places} places, {bytes} bytes");
        }
        assert!(walks.iter().filter(|w| w.0 > 0).count() > 1, "the walk went across steps: {walks:?}");
        t.done();
    }
}

/// A write at the held place itself, while a picture is walked across
/// steps, reaches the subscriber once: one batch writes every row again
/// while the walk is in the middle, so the row at the place the walk holds
/// is among them. Its copy is saved before the apply, so the picture holds
/// the row as it stood at the start and the write comes once, as a `DELTA`
/// after the last part. The copies go as the walk passes their places: at
/// each round, the rows saved are at most the rows the subscriber has not
/// yet had.
#[test]
fn n_held_a_write_at_the_held_place_reaches_it_once() {
    let mut t = T::dialed(Dials { part_cap: 2 << 10, ..DIALS });
    t.gain(0, 1);
    t.client(3);
    let (p, mut n, rows) = (part(0), 0, 6000);
    t.fill(3, &p, &names(0..rows), 100, &mut n);
    let start = t.rows0();
    t.watch(4);
    let mut w = Watcher::default();
    let mut saved = Vec::new();
    t.drive(&mut w, &mut |t, round| {
        if round == 2 {
            assert_eq!(t.node.pictures().0, 1, "the picture walks across steps");
            assert_eq!(t.fill_once(3, &p, &names(0..rows), 52, &mut n), [], "no link closes");
        }
        if t.node.pictures().0 == 1 {
            saved.push((round, t.node.pictures().1));
        }
    });
    assert_eq!(w.ends, [], "no END");
    assert_eq!(w.rows, start, "the picture holds the rows as they stood at its start");
    let place = w.place.clone().unwrap();
    let at = place.iter().find(|s| s.0 == slot(&p)).unwrap().1;
    assert!(w.seqs.iter().all(|&(s, q)| s == slot(&p) && q > at), "no DELTA record is in the picture");
    let mut seqs = w.seqs.clone();
    seqs.dedup();
    let all = usize::try_from(rows).unwrap();
    assert_eq!((seqs.len(), w.seqs.len()), (all, all), "each write once");
    assert_eq!(w.state, t.rows0(), "the client's rows are the group's");
    assert!(
        saved.iter().find(|s| s.0 == 2).is_some_and(|s| s.1 > 0),
        "the writes saved the rows not yet walked: {saved:?}"
    );
    let mut had = 0;
    for (round, step) in (1..).zip(&w.steps) {
        had += step.0;
        for &(r, s) in saved.iter().filter(|s| s.0 == round) {
            assert!(u64::from(s) <= rows - had, "round {r}: {s} rows saved, {had} of {rows} had: {saved:?}");
        }
    }
    assert!(saved.iter().filter(|s| s.0 > 2).count() > 1, "the walk went on after the writes: {saved:?}");
    assert_eq!(t.node.pictures(), (0, 0), "the hold and its copies went");
    t.done();
}

/// A row made since a picture's start has a place at or past the places
/// given then: the walk never reads it, so no copy of it is saved when it
/// is written again. Its writes reach the subscriber once each, as
/// `DELTA`s after the last part.
#[test]
fn n_held_rows_made_since_the_start_are_not_copied() {
    let mut t = T::dialed(Dials { queue_cap: 12 << 10, ..DIALS });
    t.gain(0, 1);
    t.client(3);
    let (p, mut n) = (part(0), 0);
    t.fill(3, &p, &names(0..300), 100, &mut n);
    let start = t.rows0();
    t.watch(4);
    let mut w = Watcher::default();
    t.drive(&mut w, &mut |t, round| {
        if round == 2 || round == 3 {
            assert_eq!(t.node.pictures().0, 1, "round {round}: the picture is part sent");
            t.fill(3, &p, &names(300..320), 50 + usize::try_from(round).unwrap(), &mut n);
            assert_eq!(t.node.pictures(), (1, 0), "round {round}: no row made since the start is saved");
        }
    });
    assert_eq!(w.ends, [], "no END");
    assert_eq!(w.rows, start, "the picture holds the rows as they stood at its start");
    let mut seqs = w.seqs.clone();
    seqs.dedup();
    assert_eq!((seqs.len(), w.seqs.len()), (40, 40), "each write once");
    assert_eq!(w.state, t.rows0(), "the client's rows are the group's");
    t.done();
}

/// A hold `flow` no longer waits for goes at the step's end even when the
/// step's bound is spent: one frame ends a picture part sent and starts a
/// new one, whose walk at once spends the bound; the ended picture's hold
/// and its copies go in that step.
#[test]
fn n_held_an_ended_picture_s_hold_goes_though_the_bound_is_spent() {
    let mut t = T::dialed(DIALS);
    t.gain(0, 1);
    t.client(3);
    let (p, mut n) = (part(0), 0);
    t.fill(3, &p, &names(0..600), 1000, &mut n);
    t.watch(4);
    assert_eq!(t.node.pictures().0, 1, "the picture walks across steps");
    t.fill(3, &p, &names(550..600), 900, &mut n);
    assert!(t.node.pictures().1 > 0, "rows not yet walked were saved");
    let mut m = end_msg(1);
    m.extend(whole(2, 0));
    assert_eq!(t.frame(4, &framed(&m, 1)), []);
    assert!(t.node.walked().1 >= WALK_BYTES, "the new picture's walk spent the bound: {:?}", t.node.walked());
    assert_eq!(t.node.pictures(), (1, 0), "the ended picture's hold and its copies went");
    t.done();
}

/// `batch-checksum.1`: an entry Node reads to save a held picture's
/// copies is checked once. A leader applies its own entries from its tail
/// rows, so `flow` checks each one itself; while a picture is held, Node
/// checks it first and gives its mark to the apply and to `flow`, which
/// then checks none.
#[test]
fn n_held_an_entry_read_for_copies_is_checked_once() {
    let mut t = T::dialed(Dials { queue_cap: 12 << 10, ..DIALS });
    t.gain(0, 1);
    t.client(3);
    let (p, mut n) = (part(0), 0);
    let reads = t.node.flow().counts().reads;
    t.fill(3, &p, &names(0..300), 100, &mut n);
    let before = t.node.flow().counts().reads;
    assert!(before > reads, "flow checks a leader's entries itself while no picture is held");
    t.watch(4);
    assert_eq!(t.node.pictures().0, 1, "the picture waits for room");
    t.fill(3, &p, &names(290..300), 60, &mut n);
    assert_eq!(t.node.pictures().0, 1, "the picture waits still");
    assert_eq!(t.node.flow().counts().reads, before, "flow checked none of the entries the copies read");
    t.done();
}

/// Held pictures take turns at the step's bound: a step's walks start
/// after the picture walked last, so two pictures each far larger than
/// the bound, on links with room, both go on, neither waiting for the
/// other's end.
#[test]
fn n_held_pictures_take_turns_at_the_bound() {
    let mut t = T::dialed(Dials { part_cap: 2 << 10, ..DIALS });
    t.gain(0, 1);
    t.client(3);
    let (p, mut n) = (part(0), 0);
    t.fill(3, &p, &names(0..600), 1000, &mut n);
    for link in [4, 5] {
        t.client(link);
        assert_eq!(t.frame(link, &framed(&whole(1, 0), 1)), []);
    }
    assert_eq!(t.node.pictures().0, 2, "both pictures walk across steps");
    let snaps = |t: &T, link: u32| {
        t.out
            .frames
            .iter()
            .filter(|(l, _)| *l == link)
            .any(|(_, f)| frame::read(f, frame::CAP).unwrap().messages().any(|m| m.verb == SNAP))
    };
    let mut turns = Vec::new();
    for ms in 1..=4 {
        t.step(NodeIn::Tick { steady_ns: ms * 1_000_000, wall_ms: 1_700_000_000_000 + ms });
        turns.push((snaps(&t, 4), snaps(&t, 5)));
    }
    let (four, five) = (turns.iter().filter(|s| s.0).count(), turns.iter().filter(|s| s.1).count());
    assert!(four >= 2 && five >= 2, "each picture went on in two of four steps: {turns:?}");
    assert_eq!(t.node.pictures().0, 2, "both still walk");
    t.done();
}

/// The copies' bound (the client page's 2.10, "A picture across steps",
/// pick 2 as amended at the step's review): a hold's copies count in its
/// link's held bytes against the queue cap. A storm of writes under a
/// picture whose link the network never takes from ends that link
/// `backpressure`, as any slow link, and the hold and its copies go with
/// it.
#[test]
fn n_held_a_write_storm_on_a_stalled_link_ends_backpressure() {
    let cap = 16 << 10;
    let mut t = T::dialed(Dials { queue_cap: cap, ..DIALS });
    t.gain(0, 1);
    t.client(3);
    let (p, mut n) = (part(0), 0);
    t.fill(3, &p, &names(0..300), 100, &mut n);
    t.watch(4);
    assert_eq!(t.node.pictures().0, 1, "the picture waits for room");
    let four = LinkId { no: 4, local: false };
    let before = t.node.flow().waiting(four);
    t.fill(3, &p, &names(290..300), 60, &mut n);
    assert_eq!(t.node.pictures(), (1, 10), "ten rows not yet walked are saved");
    let held = t.node.flow().waiting(four);
    assert!(held >= before + 10 * 128, "the copies count in the link's held bytes: {before} then {held}");
    let closed = t.fill_once(3, &p, &names(0..300), 70, &mut n);
    assert_eq!(closed, [(4, END_BACKPRESSURE)], "the copies took the link past its cap");
    let mut w = Watcher::default();
    for f in &core::mem::take(&mut t.watched.as_mut().unwrap().1) {
        w.read(f, &mut (0, 0));
    }
    assert_eq!(w.ends, [END_BACKPRESSURE], "the link ends backpressure");
    assert!(!w.done(), "the picture never finished");
    assert_eq!(t.node.pictures(), (0, 0), "the hold and its copies went");
    assert_eq!(t.node.flow().waiting(four), 0, "the link is gone");
    let peak = t.node.flow().counts().peak;
    assert!(peak <= cap, "peak {peak} past the cap {cap}");
    t.done();
}

/// A walk stopped at the step's bound asks for a step at once (the client
/// page's 2.10, "A picture across steps", pick 7 as amended at the review
/// fixes): `walk_owed` holds after each step whose walk reached the bound
/// while a picture is still held, and the shell then steps a `Tick`. Here
/// nothing else comes: the network takes no byte, so each step is a
/// `Tick`, and the picture, under the queue cap, is whole once the view
/// lets go. A picture that waits for room asks for no step.
#[test]
fn n_held_a_walk_stopped_at_the_bound_asks_for_a_step() {
    let mut t = T::dialed(DIALS);
    t.gain(0, 1);
    t.client(3);
    let (p, mut n) = (part(0), 0);
    t.fill(3, &p, &names(0..1000), 1000, &mut n);
    t.watch(4);
    assert_eq!(t.node.pictures().0, 1, "the picture is held");
    assert!(t.node.walk_owed(), "the walk stopped at the bound: {:?}", t.node.walked());
    let mut ticks = 0;
    while t.node.walk_owed() {
        ticks += 1;
        assert!(ticks < 100, "the walk never ended");
        t.step(NodeIn::Tick { steady_ns: ticks * 1_000_000, wall_ms: 1_700_000_000_000 + ticks });
    }
    assert!(ticks > 1, "the picture went across steps: {ticks}");
    assert_eq!(t.node.pictures().0, 0, "the walk is done");
    let mut w = Watcher::default();
    for f in &core::mem::take(&mut t.watched.as_mut().unwrap().1) {
        w.read(f, &mut (0, 0));
    }
    assert_eq!(w.ends, [], "no END");
    assert!(w.done(), "the last part came");
    assert_eq!(w.state, t.rows0(), "the picture holds the group's rows");
    t.done();

    let mut t = T::dialed(Dials { queue_cap: 16 << 10, ..DIALS });
    t.gain(0, 1);
    t.client(3);
    let (p, mut n) = (part(0), 0);
    t.fill(3, &p, &names(0..300), 100, &mut n);
    t.watch(4);
    assert_eq!(t.node.pictures().0, 1, "the picture waits for room");
    assert!(!t.node.walk_owed(), "a walk that waits for room asks for no step");
    t.step(NodeIn::Tick { steady_ns: 1_000_000, wall_ms: 1_700_000_000_001 });
    assert!(!t.node.walk_owed(), "nor after a tick");
    t.done();
}
