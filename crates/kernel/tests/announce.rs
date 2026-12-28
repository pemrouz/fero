//! A server's announcements to the soft directory (spec/HEAL.md 2.13,
//! "Announcements"): every row green, then each marker of
//! `src/announce.rs` switched off in turn (`rule::plants`). Each row is a
//! Node of `Threads::One`, the home of every resource it opens, with links
//! to directories this server dialled (numbered with [`DIRECTORY`]).
//!
//! The world's `directory` and `dirhost` read the same rules end to end;
//! these rows are the markers' bites in the kernel.

extern crate alloc;

mod common;

use common::peers::{self, hello_to};
use kernel::{
    flow, name_hash, LineCall, Node, NodeIn, NodeOpts, NodeOut, Tape, Threads, BAD_SHAPE, DIRECTORY, WRONG_PROJECT,
};
use rule::plants::{hold, same, Plants, Table};
use wire::answer::Member;
use wire::frame::{self, ASK, LISTING, PING};
use wire::link::{put_hello, Hello, Role};
use wire::link_heal::{self, Link};
use wire::tape::Header;

/// The names these rows open, each founded in an earlier life, so each
/// opens at once (spec/HEAL.md 2.3, "Wired in Node and `io`").
const KNOWN: &[kernel::Known<'static>] = &[kept("orders"), kept("items"), kept("gone")];

/// The id file of `name`, kept, its id the name's hash.
const fn kept(name: &'static str) -> kernel::Known<'static> {
    kernel::Known::kept(name, name_hash("shop", name))
}

/// Each id marked in `announce.rs`, and a row its off form must turn red.
/// HEAL 4's tests: `.1`, "a live copy not found"; `.3`, "a new host's
/// table stays empty"; `.5`, "a client given a copy no longer held".
const PLANTS: &[(&str, &str)] = &[
    ("soft-directory.1", "an_open_is_announced_on_each_directory_link"),
    ("soft-directory.3", "a_new_directory_link_is_told_each_resource_held"),
    ("soft-directory.5", "a_close_is_withdrawn_on_each_directory_link"),
];

const ROWS: Table = &[
    ("an_open_is_announced_on_each_directory_link", an_open_is_announced_on_each_directory_link),
    ("a_new_directory_link_is_told_each_resource_held", a_new_directory_link_is_told_each_resource_held),
    ("a_close_is_withdrawn_on_each_directory_link", a_close_is_withdrawn_on_each_directory_link),
    ("a_directory_link_takes_pings_and_listings_alone", a_directory_link_takes_pings_and_listings_alone),
    ("a_member_or_client_link_refuses_the_directory_s_verbs", a_member_or_client_link_refuses_the_directory_s_verbs),
    ("a_directory_hello_is_taken_on_a_dialled_link_alone", a_directory_hello_is_taken_on_a_dialled_link_alone),
    ("each_directory_link_is_pinged_each_ping_ms", each_directory_link_is_pinged_each_ping_ms),
];

#[test]
fn every_row_is_green_and_each_marker_bites() {
    let plants = Plants {
        src: concat!(env!("CARGO_MANIFEST_DIR"), "/src/announce.rs"),
        plants: PLANTS,
        tables: &[ROWS],
        ..Plants::NONE
    };
    plants.check();
}

/// The cluster: this server is `me:1`.
const MEMBERS: [Member<'static>; 3] = [
    Member { peer: 30, id: [1; 16], address: "me:1" },
    Member { peer: 10, id: [9; 16], address: "peer:2" },
    Member { peer: 20, id: [8; 16], address: "other:3" },
];

const OPTS: NodeOpts<'static> = NodeOpts {
    project: "shop",
    member: [1; 16],
    disk: [0x0d; 16],
    seed: [7; 16],
    index_key: kernel::index::Key::FIXED,
    members: &MEMBERS,
    disks: &[],
    dials: flow::Dials {
        ring_cap: flow::RING_CAP,
        queue_cap: flow::QUEUE_CAP,
        part_cap: flow::PART_CAP,
        frame_budget: flow::FRAME_BUDGET,
        past_cap: flow::PAST_CAP,
    },
    fresh_ms: 20,
    session_ms: 1_500,
    election_ms: 10,
    consensus: kernel::Dials { ping_ms: 100, ..peers::DIALS },
    threads: Threads::One,
    ids: KNOWN,
    one_box: true,
};

/// Two directory links, and a client's.
const D1: u32 = DIRECTORY | 1;
const D2: u32 = DIRECTORY | 2;
const CLIENT: u32 = 3;

/// A Node and what its steps sent.
struct T {
    node: Node,
    tape: Tape,
    out: NodeOut,
    /// Every frame each step sent, by link.
    sent: Vec<(u32, Vec<u8>)>,
    closed: Vec<(u32, u8)>,
    now: u64,
}

impl T {
    fn new() -> T {
        common::arm();
        let tape = Tape::new(&Header { epoch: 1, member: OPTS.member }, 1);
        let mut t =
            T { node: Node::new(&OPTS), tape, out: NodeOut::default(), sent: Vec::new(), closed: Vec::new(), now: 0 };
        t.tick(1);
        t
    }

    fn step(&mut self, i: NodeIn<'_>) {
        self.node.step(i, &mut self.tape, &mut self.out);
        self.sent.extend(self.out.frames.iter().cloned());
        self.closed.extend(self.out.closed.iter().copied());
    }

    /// Ticks of 1 ms each, `n` of them.
    fn tick(&mut self, n: u64) {
        for _ in 0..n {
            self.now += 1;
            self.step(NodeIn::Tick { steady_ns: self.now * 1_000_000, wall_ms: 1_700_000_000_000 + self.now });
        }
    }

    /// A link up with `hello`'s body.
    fn up(&mut self, link: u32, hello: &[u8]) {
        self.step(NodeIn::LinkUp { link, hello });
    }

    /// A directory link up, its `HELLO` the directory's own.
    fn directory(&mut self, link: u32) {
        self.up(link, &body(&Hello::directory(1, [4; 16])));
    }

    fn open(&mut self, name: &str) -> u64 {
        self.step(NodeIn::Line(LineCall::Open { name, options: &[8, 0] }));
        self.out.line
    }

    /// The directory's messages sent on `link` since the last take, read by
    /// `wire`: every `PING` left out.
    fn told(&mut self, link: u32) -> Result<Vec<String>, String> {
        let mut told = Vec::new();
        for (_, f) in self.sent.iter().filter(|(l, _)| *l == link) {
            for (verb, flags, body) in messages(f)? {
                if verb == PING {
                    continue;
                }
                told.push(match link_heal::read(verb, flags, &body).map_err(|e| format!("{e:?}"))? {
                    Link::AnnounceResource { name, id, address } => {
                        format!("announce {name} {} {address}", if id == name_hash("shop", name) { "id" } else { "?" })
                    }
                    Link::WithdrawResource(name) => format!("withdraw {name}"),
                    other => format!("{other:?}"),
                });
            }
        }
        Ok(told)
    }

    /// The `PING`s sent on `link` since the last take.
    fn pings(&self, link: u32) -> Result<usize, String> {
        let mut n = 0;
        for (_, f) in self.sent.iter().filter(|(l, _)| *l == link) {
            n += messages(f)?.iter().filter(|m| m.0 == PING).count();
        }
        Ok(n)
    }

    fn take(&mut self) {
        self.sent.clear();
        self.closed.clear();
    }
}

/// A `HELLO`'s body.
fn body(h: &Hello<'_>) -> Vec<u8> {
    let mut m = Vec::new();
    put_hello(&mut m, h).unwrap();
    m[6..].to_vec()
}

/// A frame's messages: verb, flags and body.
fn messages(f: &[u8]) -> Result<Vec<(u8, u8, Vec<u8>)>, String> {
    let read = frame::read(f, frame::CAP).map_err(|e| format!("a frame Node sent does not read: {e:?}"))?;
    let mut r = wire::Reader::new(read.body);
    let mut out = Vec::new();
    while !r.is_done() {
        let m = r.message().map_err(|e| format!("{e:?}"))?;
        out.push((m.verb, m.flags, m.body.to_vec()));
    }
    Ok(out)
}

/// One whole frame of `messages`.
fn framed(messages: &[u8]) -> Vec<u8> {
    let mut f = Vec::new();
    frame::begin(&mut f);
    f.extend_from_slice(messages);
    frame::seal(&mut f, 1, &[]).unwrap();
    f
}

/// `soft-directory.1`: a resource opened is announced on each directory
/// link, its id and this server's member address, and on no other link.
fn an_open_is_announced_on_each_directory_link() -> Result<(), String> {
    let mut t = T::new();
    t.directory(D1);
    t.directory(D2);
    t.up(CLIENT, &hello_to("shop", 1, Role::Client, [0; 16]));
    t.take();
    t.open("orders");
    t.tick(1);
    for link in [D1, D2] {
        same("what a directory link is told", t.told(link)?, vec!["announce orders id me:1".to_string()])?;
    }
    same("what the client is told", t.told(CLIENT)?, vec![])
}

/// `soft-directory.3`: a directory link that comes up is told each
/// resource this thread holds, in the order opened; one closed is not.
fn a_new_directory_link_is_told_each_resource_held() -> Result<(), String> {
    let mut t = T::new();
    t.open("orders");
    t.open("items");
    let gone = t.open("gone");
    t.step(NodeIn::Line(LineCall::Close { resource: gone }));
    t.take();
    t.directory(D1);
    t.tick(1);
    same(
        "what the new link is told",
        t.told(D1)?,
        vec!["announce orders id me:1".into(), "announce items id me:1".into()],
    )
}

/// `soft-directory.5`: a resource closed is withdrawn on each directory
/// link, and the links stay up.
fn a_close_is_withdrawn_on_each_directory_link() -> Result<(), String> {
    let mut t = T::new();
    t.directory(D1);
    t.directory(D2);
    let orders = t.open("orders");
    t.take();
    t.step(NodeIn::Line(LineCall::Close { resource: orders }));
    t.tick(1);
    for link in [D1, D2] {
        same("what a directory link is told", t.told(link)?, vec!["withdraw orders".to_string()])?;
    }
    same("the links closed", t.closed.clone(), vec![])
}

/// SHAPES 7.3: a directory sends `PING`s and `LISTING`s, which Node takes
/// and passes over, since it makes no lookup; any other verb closes the
/// link `bad-shape`, as an `ANNOUNCE` from a member does.
fn a_directory_link_takes_pings_and_listings_alone() -> Result<(), String> {
    let mut t = T::new();
    t.directory(D1);
    let mut msgs = Vec::new();
    wire::link::put_ping(&mut msgs, wire::link::Ping::at(1_700_000_000_000)).unwrap();
    link_heal::put_listing_addresses(&mut msgs, 1, &["peer:2"]).unwrap();
    t.take();
    t.step(NodeIn::Frame { link: D1, bytes: &framed(&msgs) });
    same("closed by a ping and a listing", t.closed.clone(), vec![])?;
    let mut ask = Vec::new();
    frame::begin_message(&mut ask, ASK, 0);
    t.step(NodeIn::Frame { link: D1, bytes: &framed(&ask) });
    same("closed by an ask", t.closed.clone(), vec![(D1, BAD_SHAPE)])?;
    let mut t = T::new();
    t.up(CLIENT, &hello_to("shop", 1, Role::Client, [0; 16]));
    let mut listing = Vec::new();
    link_heal::put_listing_addresses(&mut listing, 1, &[]).unwrap();
    t.step(NodeIn::Frame { link: CLIENT, bytes: &framed(&listing) });
    same("a client's listing", t.closed.clone(), vec![(CLIENT, BAD_SHAPE)])?;
    hold(LISTING != PING, "two verbs")
}

/// SHAPES 7.3: the directory's verbs go on a directory link alone, so a
/// member's or a client's `LISTING`, `ANNOUNCE`, `WITHDRAW` or `LOOKUP`
/// closes its link `bad-shape`.
fn a_member_or_client_link_refuses_the_directory_s_verbs() -> Result<(), String> {
    let mut listing = Vec::new();
    link_heal::put_listing_addresses(&mut listing, 1, &["peer:2"]).map_err(|e| format!("{e:?}"))?;
    let mut msgs = vec![("a listing", listing)];
    for (what, m) in [
        ("an announcement", Link::AnnounceResource { name: "orders", id: [3; 16], address: "peer:2" }),
        ("a withdrawal", Link::WithdrawResource("orders")),
        ("a lookup", Link::LookupResource { number: 1, name: "orders" }),
    ] {
        let mut msg = Vec::new();
        link_heal::put(&mut msg, &m).map_err(|e| format!("{e:?}"))?;
        msgs.push((what, msg));
    }
    for (role, link) in [(Role::Member, 11), (Role::Client, CLIENT)] {
        for (what, msg) in &msgs {
            let mut t = T::new();
            t.up(link, &hello_to("shop", 1, role, [9; 16]));
            t.step(NodeIn::Frame { link, bytes: &framed(msg) });
            same(&format!("a {role:?}'s {what}"), t.closed.clone(), vec![(link, BAD_SHAPE)])?;
        }
    }
    Ok(())
}

/// A directory's own `HELLO` (role 3, no project, SHAPES 7.3) is taken on
/// a link this server dialled to a directory alone, and it names no
/// project, so `links.2` does not reach it (V5-83); a dialled link takes no
/// other `HELLO`, and a caller's `HELLO`, which names a project, nowhere.
fn a_directory_hello_is_taken_on_a_dialled_link_alone() -> Result<(), String> {
    let mut t = T::new();
    t.directory(D1);
    t.up(5, &body(&Hello::directory(1, [4; 16])));
    t.up(DIRECTORY | 6, &hello_to("shop", 1, Role::Client, [0; 16]));
    t.up(DIRECTORY | 7, &body(&Hello::caller("shop", 1, [9; 16], [3; 16], [4; 16])));
    t.up(DIRECTORY | 8, &body(&Hello::directory(2, [4; 16])));
    t.up(9, &hello_to("other", 1, Role::Client, [0; 16]));
    same(
        "the links closed",
        t.closed.clone(),
        vec![
            (5, BAD_SHAPE),
            (DIRECTORY | 6, BAD_SHAPE),
            (DIRECTORY | 7, BAD_SHAPE),
            (DIRECTORY | 8, BAD_SHAPE),
            (9, WRONG_PROJECT),
        ],
    )
}

/// spec/HEAL.md 2.13, "The take-over": the host ends a link silent for 20
/// beats, so Node pings each directory link at once and each `ping.ms`
/// after (100 ms here), with no resource open as with one.
fn each_directory_link_is_pinged_each_ping_ms() -> Result<(), String> {
    let mut t = T::new();
    t.directory(D1);
    same("pings at the link's up", t.pings(D1)?, 1)?;
    t.take();
    t.tick(1_000);
    let n = t.pings(D1)?;
    hold((9..=11).contains(&n), &format!("{n} pings in 1 s"))?;
    t.open("orders");
    t.take();
    t.tick(1_000);
    let n = t.pings(D1)?;
    hold((9..=11).contains(&n), &format!("{n} pings in 1 s with a resource open"))
}
