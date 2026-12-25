//! N-machines: Node's table of machines (spec/HEAL.md 2.1). A wiped dir
//! back under a member's name is a new peer, sent none of the old peer's
//! Raft messages (`raft-config.15`); a machine silent past `evict.after` is
//! gone to health, and back once it speaks, any frame a sign of life
//! (`link-pings.2` to `.4`); a host the caller gives no peer id is a voter
//! once its first `HELLO` names it, and a copy follows and votes before;
//! a check's answer names the hosts heard.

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

/// Each message Node sent on `link` in the last step: its verb and flags.
fn verbs_on(t: &T, link: u32) -> Vec<(u8, u8)> {
    let on = t.out.frames.iter().filter(|(l, _)| *l == link);
    on.flat_map(|(_, f)| frame::read(f, frame::CAP).unwrap().messages().map(|m| (m.verb, m.flags)).collect::<Vec<_>>())
        .collect()
}

/// HEAL 2.1, "The table's rows": hosts the caller gives no peer id, as
/// `io` gives them, are numbered by their first `HELLO`. A copy opens at
/// once with no voters: it follows a leader and votes, but never stands,
/// so a server that restarts while a host is down serves under the
/// others' leader; once each host has a row, its voters are theirs.
#[test]
fn n_machines_a_copy_follows_and_votes_before_each_host_is_known() {
    let hosts = [
        Member { peer: 30, id: [1; 16], address: "me:1" },
        Member { peer: 0, id: PEER, address: "peer:2" },
        Member { peer: 0, id: OTHER, address: "other:3" },
    ];
    let mut t = T::made(&NodeOpts { members: &hosts, ..OPTS });
    assert_eq!(t.open(NAME), 1);
    assert_eq!(t.node.copies().count(), 2, "both copies open at once");
    assert_eq!(t.step(NodeIn::LinkUp { link: 5, hello: &hello_on(PEER, [2; 16]) }), []);
    let (peer, key) = (kernel::members::peer_id(&PEER, &[2; 16]), T::key(0));
    // PEER leads in term 1: the copy follows it and answers its heartbeat.
    let beat = peers::append(key, (peer, 30, 1), (0, 0), 0, Kind::Heartbeat, None, &[]);
    assert_eq!(t.frame(5, &framed(&beat, 1)), []);
    let v = t.node.copies().find(|(k, _)| *k == key).unwrap().1;
    assert_eq!((v.term, v.leader, v.leads), (1, Some(1), false), "the leader known");
    assert!(verbs_on(&t, 5).iter().any(|m| m.0 == frame::APPENDED), "{:?}", verbs_on(&t, 5));
    // It votes: PEER's vote for a transfer in term 2 is granted.
    let vote = peers::vote(key, peer, 30, 2, (0, 0), true);
    assert_eq!(t.frame(5, &framed(&vote, 1)), []);
    t.durable();
    assert!(verbs_on(&t, 5).iter().any(|&(v, f)| v == frame::VOTED && f & 2 == 0), "{:?}", verbs_on(&t, 5));
    // It never stands while OTHER is unheard, not even when told to.
    let now = peers::timeout_now(key, peer, 30, 2);
    assert_eq!(t.frame(5, &framed(&now, 1)), []);
    assert!(!verbs_on(&t, 5).iter().any(|m| m.0 == frame::VOTE), "it stood with no voters");
    // OTHER's HELLO: each host has a row, and the copy's voters are theirs,
    // which moves what its floor reads, so the next tick looks at it.
    t.tick(1);
    t.tick(2);
    assert_eq!(t.step(NodeIn::LinkUp { link: 6, hello: &hello_on(OTHER, [3; 16]) }), []);
    t.tick(3);
    assert_eq!(t.frame(5, &framed(&now, 1)), []);
    for link in [5, 6] {
        assert!(verbs_on(&t, link).iter().any(|m| m.0 == frame::VOTE), "no vote asked on {link}");
    }
    let peers: Vec<u64> = machines(&mut t).iter().map(|m| m.0).collect();
    assert_eq!(peers, [peer, kernel::members::peer_id(&OTHER, &[3; 16])]);
    t.done();
}

/// Group 0's members in the check's answer Node sent on `link` in the
/// last step: each its peer id and address.
fn check_members(t: &T, link: u32) -> Vec<(u64, String)> {
    let (_, f) = t.out.frames.iter().find(|(l, _)| *l == link).unwrap();
    let read = frame::read(f, frame::CAP).unwrap();
    let m = read.messages().next().unwrap();
    let r = wire::answer::answer(m.flags, m.body, &mut Keys::new()).unwrap();
    let g = r.check.unwrap().groups.next().unwrap();
    g.members.map(|m| (m.peer, String::from(m.address))).collect()
}

/// HEAL 2.1, "The table's rows": before each host has a row, a check's
/// answer names the hosts that have one, in rising peer id (SHAPES 7.5
/// field 12), never no member.
#[test]
fn n_machines_a_check_before_each_host_is_known_names_the_hosts_heard() {
    let hosts = [
        Member { peer: 30, id: [1; 16], address: "me:1" },
        Member { peer: 0, id: PEER, address: "peer:2" },
        Member { peer: 0, id: OTHER, address: "other:3" },
    ];
    let mut t = T::made(&NodeOpts { members: &hosts, ..OPTS });
    assert_eq!(t.open(NAME), 1);
    t.client(1);
    let hint = W { kind: AskKind::Hint, ..w(4, 0, 1) };
    let mut want = vec![(30, String::from("me:1"))];
    assert_eq!(t.send(1, core::slice::from_ref(&hint)), [a(1, 4, DONE).hints(NONE).sent()]);
    assert_eq!(check_members(&t, 1), want, "no host heard yet");
    let heard = [(5, PEER, [2; 16], "peer:2"), (6, OTHER, [3; 16], "other:3")];
    for (link, name, disk, address) in heard {
        assert_eq!(t.step(NodeIn::LinkUp { link, hello: &hello_on(name, disk) }), []);
        want.push((kernel::members::peer_id(&name, &disk), String::from(address)));
        want.sort();
        assert_eq!(t.send(1, core::slice::from_ref(&hint)), [a(1, 4, DONE).hints(NONE).sent()]);
        assert_eq!(check_members(&t, 1), want, "after {address}'s HELLO");
    }
    t.done();
}
