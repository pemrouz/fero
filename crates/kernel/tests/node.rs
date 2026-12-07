//! Node's links and frames (server/DESIGN.md 5.3, as built at S3a): the
//! tables N-link and N-frame, one input a row, with no world.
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
//!
//! Each of N6 and N8 to N11 is switched off in a copy of this test binary,
//! which must fail (the kernel's DESIGN 5.4, gate 10).

#[allow(dead_code)]
mod common;

use core::panic::AssertUnwindSafe;
use std::fs;
use std::panic::catch_unwind;
use std::path::Path;

use kernel::{Node, NodeIn, NodeOpts, NodeOut, Tape, BAD_SHAPE, ENDED, WRONG_PROJECT};
use wire::frame::{self, ANSWER, ASK, DELTA, END, HELLO, PING, SNAP, SUB};
use wire::link::{put_hello, Hello, Role};
use wire::tape::{self, Header};

/// Set in a copy of this test binary to the rule id the copy switches off.
#[cfg(feature = "switch")]
const OFF: &str = "KERNEL_NODE_TEST_OFF";

const OPTS: NodeOpts<'static> = NodeOpts { project: "shop", member: [1; 16], seed: [7; 16] };

/// A member of the cluster, and another.
const PEER: [u8; 16] = [9; 16];
const OTHER: [u8; 16] = [8; 16];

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

/// A Node, its tape and its effects.
struct T {
    node: Node,
    tape: Tape,
    out: NodeOut,
}

impl T {
    fn new() -> T {
        start();
        T { node: Node::new(&OPTS), tape: Tape::new(&Header { epoch: 1, member: [1; 16] }, 1), out: NodeOut::default() }
    }

    /// Steps on one input and gives the links it closed.
    fn step(&mut self, i: NodeIn<'_>) -> Vec<(u32, u8)> {
        self.node.step(i, &mut self.tape, &mut self.out);
        // Node makes no frame, proposal or wake at S3a.
        assert!(self.out.frames.is_empty() && self.out.proposals.is_empty() && !self.out.wake);
        self.out.closed.clone()
    }

    fn up(&mut self, link: u32, role: Role, member: [u8; 16]) -> Vec<(u32, u8)> {
        let h = hello("shop", 1, role, member);
        self.step(NodeIn::LinkUp { link, hello: &h })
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
    for name in &names {
        let (_, bytes) = golden(name);
        let [(client, client_asks), (member, member_asks)] = on_both(&framed(&bytes, 1));
        let want = if name.starts_with("bad-") {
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
        let asks: Vec<(u8, Vec<u8>)> =
            if want.0 && bytes[0] == ASK { vec![(bytes[1], bytes[6..].to_vec())] } else { Vec::new() };
        assert_eq!(client_asks, asks, "{name}: the asks a client link keeps");
        if want.1 {
            assert_eq!(member_asks, asks, "{name}: the asks a member link keeps");
        }
        kinds[usize::from(client) + 2 * usize::from(member) + usize::from(!asks.is_empty())] += 1;
    }
    assert!(names.len() >= 150, "only {} message files", names.len());
    // Each way is met: both closed, a member's alone up, both up, both up
    // with an ask.
    assert!(kinds[0] > 50 && kinds[2] > 10 && kinds[3] > 10 && kinds[4] >= 6, "{kinds:?}");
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

#[cfg(feature = "switch")]
#[test]
fn n6_cluster_version_1_off_bites() {
    bites("cluster-version.1", "n_link_node_s_hello_is_one_frame_of_version_1");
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
