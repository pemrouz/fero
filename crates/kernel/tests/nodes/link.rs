//! N-link and N-frame: what brings a link up, what closes it, and each
//! frame a link takes.
//!
//! - N-link: a client's and a member's `HELLO` bring a link up; another
//!   project closes it `wrong-project`; a `HELLO` that does not read, or of
//!   another version, closes it `bad-shape`; a member's newer link closes
//!   its older one `ended`; clients each keep their own; a link down takes
//!   no more frames; a link up twice panics. Node's own `HELLO` is one
//!   frame of version 1, with a nonce of its own for each link, and a
//!   caller's on a link to a directory.
//! - N-frame: every link message of `wire`'s golden files, put in a frame,
//!   on a client link and on a member link, and every frame file whole,
//!   each closes the link `bad-shape` or keeps it up as 2.11 says; an `ASK`
//!   in a form with one meaning is kept in its legal form, from `wire`'s
//!   `again-` files; a frame past the cap, of another version, or with a
//!   byte flipped closes the link.

use super::peers::hello_to;
use super::*;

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
    let h = hello_to("other", 1, Role::Client, [0; 16]);
    assert_eq!(t.step(NodeIn::LinkUp { link: 1, hello: &h }), [(1, WRONG_PROJECT)]);
    let h = hello_to("shops", 1, Role::Member, PEER);
    assert_eq!(t.step(NodeIn::LinkUp { link: 2, hello: &h }), [(2, WRONG_PROJECT)]);
    let h = hello_to("", 1, Role::Member, PEER);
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
    for name in golden_names("bad-msg-hello-") {
        // A flag is the message's, which `LinkUp` does not carry.
        if name == "bad-msg-hello-flags" {
            continue;
        }
        bodies.push((name.clone(), golden(&name)[6..].to_vec()));
    }
    // Version 2, from SHAPES's member file; a directory link's two, which
    // a member port does not take (SHAPES 7.3); version 0; a body cut
    // short; no body.
    bodies.push(("msg-hello-member".into(), golden("msg-hello-member")[6..].to_vec()));
    for name in ["msg-hello-directory", "msg-hello-directory-caller"] {
        bodies.push((name.into(), golden(name)[6..].to_vec()));
    }
    bodies.push(("version 0".into(), hello_to("shop", 0, Role::Client, [0; 16])));
    let cut = hello(Role::Client, [0; 16]);
    bodies.push(("cut".into(), cut[..cut.len() - 1].to_vec()));
    bodies.push(("empty".into(), Vec::new()));
    assert_eq!(bodies.len(), 20);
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

/// The `PING`s the last step sent: each its link, its clock and its flags.
fn pings(t: &T) -> Vec<(u32, u64, u8)> {
    let mut out = Vec::new();
    for (link, f) in &t.out.frames {
        for m in frame::read(f, frame::CAP).unwrap().messages().filter(|m| m.verb == PING) {
            out.push((*link, wire::link::ping(m.flags, m.body).unwrap().clock, m.flags));
        }
    }
    out
}

/// `link-pings.5`: a client's `PING` is answered in its own step, with this
/// server's clock and no word of its disk; a member's, whose clock is news
/// and no question, is not.
#[test]
fn n_link_a_client_s_ping_is_answered_at_once() {
    let mut t = T::cluster();
    t.client(1);
    t.client(2);
    t.member(3, PEER);
    t.tick(5);
    let mut ping = Vec::new();
    wire::link::put_ping(&mut ping, wire::link::Ping::at(0)).unwrap();
    t.messages(2, &ping);
    assert_eq!(pings(&t), [(2, 1_700_000_000_005, 0)]);
    // Two in one frame are one question.
    t.messages(1, &[ping.clone(), ping.clone()].concat());
    assert_eq!(pings(&t), [(1, 1_700_000_000_005, 0)]);
    // The next step answers none again.
    t.tick(6);
    assert!(pings(&t).iter().all(|p| p.0 == 3));
    t.messages(3, &ping);
    assert_eq!(pings(&t), []);
    t.done();
}

#[cfg(feature = "switch")]
#[test]
fn n8_link_pings_5_off_bites() {
    bites("link-pings.5", "nodes::link::n_link_a_client_s_ping_is_answered_at_once");
}

#[test]
fn n_link_a_link_up_twice_panics_after_its_record() {
    let mut t = T::new();
    assert_eq!(t.up(1, Role::Client, [0; 16]), []);
    let h = hello(Role::Client, [0; 16]);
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
    common::arm();
    let node = Node::new(&OPTS);
    let mut f = Vec::new();
    node.hello(5, &mut f);
    let read = frame::read(&f, frame::CAP).unwrap();
    assert_eq!(read.head.version, 1);
    let m: Vec<_> = read.messages().collect();
    assert_eq!(m.len(), 1);
    assert_eq!(m[0].verb, HELLO);
    let h = wire::link::hello(m[0].body).unwrap();
    assert_eq!(
        (h.project, h.version, h.lowest, h.role, h.member, h.disk),
        ("shop", 1, 1, Role::Member, [1; 16], [0x0d; 16])
    );
    // No code hash or fold version until Node holds a build's (HEAL 2.14).
    assert_eq!((h.hashes, h.folds.count()), (&[][..], 0));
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
    // A peer's Node takes it; its own refuses it, as it names this
    // server's own member name (spec/HEAL.md 2.1, "The table's rows").
    let mut t = T::made(&NodeOpts { member: PEER, ..OPTS });
    assert_eq!(t.step(NodeIn::LinkUp { link: 1, hello: m[0].body }), []);
    assert!(t.was_up(1));
    t.done();
    let mut own = T::new();
    assert_eq!(own.step(NodeIn::LinkUp { link: 1, hello: m[0].body }), [(1, WRONG_CLUSTER)]);
}

/// On a link it dialled to a directory (its number holds `DIRECTORY`),
/// Node's `HELLO` is a caller's (SHAPES 7.3): role 3, the rest as on a
/// member link.
#[test]
fn n_link_node_s_hello_to_a_directory_is_a_caller_s() {
    common::arm();
    let node = Node::new(&OPTS);
    let (mut f, mut g) = (Vec::new(), Vec::new());
    node.hello(5, &mut f);
    node.hello(5 | kernel::DIRECTORY, &mut g);
    let read = |b: &[u8]| frame::read(b, frame::CAP).unwrap().messages().next().unwrap().body.to_vec();
    let (member, caller) = (read(&f), read(&g));
    let (m, c) = (wire::link::hello(&member).unwrap(), wire::link::hello(&caller).unwrap());
    assert_eq!((m.role, c.role), (Role::Member, Role::Directory));
    assert_eq!(c, wire::link::Hello { role: Role::Directory, nonce: c.nonce, ..m });
    assert_eq!(c.nonce, nonce([7; 16], 5 | kernel::DIRECTORY));
}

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
    let names: Vec<String> = golden_names("msg-").into_iter().chain(golden_names("bad-msg-")).collect();
    let mut kinds = [0; 5];
    let mut legal_again = 0;
    for name in &names {
        let bytes = golden(name);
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
                // An answer comes only from a member, to a relayed ask; a
                // link's credit only from a client (spec/SURFACE.md 5.19).
                ANSWER => (false, true),
                CREDIT => (true, false),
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
    for name in golden_names("frame-").into_iter().chain(golden_names("bad-frame-")) {
        let (meaning, bytes) = golden_said(&name);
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
    let names: Vec<String> = golden_names("again-").into_iter().chain(golden_names("bad-again-")).collect();
    let mut kept = 0;
    for name in &names {
        let (meaning, bytes) = golden_said(name);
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
    let three = golden("frame-three");
    assert!(on_both(&three)[0].0);
    for i in (0..three.len()).filter(|i| !(4..8).contains(i)) {
        let mut b = three.clone();
        b[i] ^= 0x10;
        assert_eq!(on_both(&b)[0], (false, Vec::new()), "byte {i} flipped");
    }
    // An `ASK` that reads, then a message that does not: the link closes,
    // and the ask does not go on.
    let mut two = golden("msg-ask-write");
    two.extend_from_slice(&golden("bad-msg-ping-trailing"));
    assert_eq!(on_both(&framed(&two, 1)), [(false, Vec::new()), (false, Vec::new())]);
}

#[test]
fn n_frame_past_the_cap_or_of_another_version_closes_the_link() {
    let ping = golden("msg-ping");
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

/// N6 (`cluster-version.1`): Node's `HELLO`, and a frame sealed over `flow`'s
/// shared parts, the two links' `DELTA`s, carry version 1.
#[cfg(feature = "switch")]
#[test]
fn n6_cluster_version_1_off_bites() {
    bites("cluster-version.1", "nodes::link::n_link_node_s_hello_is_one_frame_of_version_1");
    bites_saying(
        "cluster-version.1",
        "nodes::subs::n_flow_two_links_get_their_deltas_in_one_step",
        "every frame carries version 1",
    );
}

#[cfg(feature = "switch")]
#[test]
fn n8_links_1_off_bites() {
    bites("links.1", "nodes::link::n_link_a_member_s_newer_link_closes_its_older");
}

#[cfg(feature = "switch")]
#[test]
fn n9_links_2_off_bites() {
    bites("links.2", "nodes::link::n_link_another_project_is_refused");
}

#[cfg(feature = "switch")]
#[test]
fn n10_links_3_off_bites() {
    bites("links.3", "nodes::link::n_frame_a_flipped_byte_closes_the_link");
}

#[cfg(feature = "switch")]
#[test]
fn n11_links_5_off_bites() {
    bites("links.5", "nodes::link::n_frame_again_files_keep_the_legal_form");
}
