//! N-machines: Node's table of machines (spec/HEAL.md 2.1). A wiped dir
//! back under a member's name is a new peer, sent none of the old peer's
//! Raft messages (`raft-config.15`); a machine silent past `evict.after` is
//! gone to health, and back once it speaks, any frame a sign of life
//! (`link-pings.2` to `.4`); a host the caller gives no peer id is a voter
//! once its first `HELLO` names it, and no copy starts before.

use wire::link::{put_hello, Hello};
use wire::Reader;

use super::*;

/// `evict.after`, 10 minutes, in milliseconds.
const EVICT: u64 = 600_000;

/// A member's `HELLO` body, its dir's disk id `disk`.
fn hello_on(member: [u8; 16], disk: [u8; 16]) -> Vec<u8> {
    let mut m = Vec::new();
    let h = Hello { lowest: 1, role: Role::Member, member, disk, ..Hello::client("shop", 1, [5; 16]) };
    put_hello(&mut m, &h).unwrap();
    m[6..].to_vec()
}

/// Health's machine rows (SHAPES 10.5): each its peer id, its link, the
/// milliseconds since it was heard, and gone.
fn machines(t: &mut T) -> Vec<(u64, u32, u64, bool)> {
    let mut buf = vec![0; 4096];
    t.step(NodeIn::Line(LineCall::Health(&mut buf)));
    let mut r = Reader::new(&buf[..usize::try_from(t.out.line).unwrap()]);
    let mut out = Vec::new();
    while !r.is_done() {
        let kind = r.u8().unwrap();
        let len = r.varint().unwrap();
        let mut b = Reader::new(r.take(len).unwrap());
        if kind == 5 {
            let row = (b.u64().unwrap(), b.u32().unwrap(), b.varint().unwrap(), b.u8().unwrap() == 1);
            b.u8().unwrap();
            out.push(row);
        }
    }
    out
}

/// Whether a frame Node sent on `link` carries an `APPEND`.
fn appends_on(t: &T, link: u32) -> bool {
    t.out
        .frames
        .iter()
        .filter(|(l, _)| *l == link)
        .any(|(_, f)| frame::read(f, frame::CAP).unwrap().messages().any(|m| m.verb == frame::APPEND))
}

/// `raft-config.15`: a member whose dir was wiped comes back under its
/// name on another disk. It is a new peer, so the leader's heartbeats to
/// the old peer never go on its link.
#[test]
fn n_machines_a_wiped_dir_is_sent_none_of_the_old_peers_raft() {
    let mut t = T::cluster();
    t.gain(0, 1);
    t.tick(1);
    // PEER's dir is wiped: its link drops, and it comes back on link 7.
    t.step(NodeIn::LinkDown { link: peers::LINK + 1 });
    assert_eq!(t.step(NodeIn::LinkUp { link: 7, hello: &hello_on(PEER, [1; 16]) }), []);
    for ms in 2..40 {
        t.tick(ms);
        assert!(!appends_on(&t, 7), "a heartbeat to the old peer went on the new peer's link at {ms} ms");
    }
    t.done();
}

/// `link-pings.3` and `.4`: a member silent past `evict.after` is gone to
/// health, and back at its next frame.
#[test]
fn n_machines_a_silent_member_is_gone_and_back_when_it_speaks() {
    let mut t = T::new();
    t.tick(1);
    t.member(5, PEER);
    t.tick(EVICT);
    assert_eq!(machines(&mut t)[0], (10, 5, EVICT - 1, false));
    t.tick(EVICT + 2);
    assert_eq!(machines(&mut t)[0], (10, 5, EVICT + 1, true), "silent past evict.after");
    let mut ping = Vec::new();
    let p = wire::link::Ping { clock: 7, draining: false, retiring: false, full: false, drained: false };
    wire::link::put_ping(&mut ping, p).unwrap();
    assert_eq!(t.frame(5, &framed(&ping, 1)), []);
    assert_eq!(machines(&mut t)[0], (10, 5, 0, false), "back at its PING");
}

/// `link-pings.2`: a member that sends Raft messages but no `PING` is
/// heard from, so never gone.
#[test]
fn n_machines_a_member_that_sends_appends_but_no_ping_is_not_gone() {
    let mut t = T::cluster();
    t.tick(1);
    for k in 1..=4 {
        t.peer_leads(0);
        t.tick(k * EVICT / 3);
    }
    let peer = machines(&mut t).into_iter().find(|m| m.0 == 10).unwrap();
    assert!(!peer.3, "a member heard by its heartbeats is gone: {peer:?}");
}

/// HEAL 2.1, "The table's rows": hosts the caller gives no peer id, as
/// `io` gives them, are numbered by their first `HELLO`, and no copy
/// starts before each has one; then each copy's voters are theirs.
#[test]
fn n_machines_copies_wait_for_each_hosts_first_hello() {
    let hosts = [
        Member { peer: 30, id: [1; 16], address: "me:1" },
        Member { peer: 0, id: PEER, address: "peer:2" },
        Member { peer: 0, id: OTHER, address: "other:3" },
    ];
    let mut t = T::made(&NodeOpts { members: &hosts, ..OPTS });
    assert_eq!(t.open(NAME), 1);
    assert_eq!(t.node.copies().count(), 0, "a copy started before its voters were known");
    assert_eq!(t.step(NodeIn::LinkUp { link: 5, hello: &hello_on(PEER, [2; 16]) }), []);
    assert_eq!(t.node.copies().count(), 0, "a copy started with one host unheard");
    assert_eq!(t.step(NodeIn::LinkUp { link: 6, hello: &hello_on(OTHER, [3; 16]) }), []);
    assert_eq!(t.node.copies().count(), 2, "both copies start once each host has a peer id");
    let peers: Vec<u64> = machines(&mut t).iter().map(|m| m.0).collect();
    let want = [kernel::members::peer_id(&PEER, &[2; 16]), kernel::members::peer_id(&OTHER, &[3; 16])];
    assert_eq!(peers, want);
    t.done();
}
