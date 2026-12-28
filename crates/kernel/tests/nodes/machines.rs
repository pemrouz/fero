//! N-machines: Node's table of machines (spec/HEAL.md 2.1). A wiped dir
//! back under a member's name is a new peer, sent none of the old peer's
//! Raft messages (`raft-config.15`); a machine silent past `evict.after` is
//! gone to health, and back once it speaks, any frame a sign of life
//! (`link-pings.2` to `.4`); a host the caller gives no peer id is a voter
//! once its first `HELLO` names it, and a copy follows and votes before;
//! a check's answer names the hosts heard; health names a leader by its
//! place in `hosts` and shows what a `PING` says; a name `hosts` does not
//! name is refused; late voters reach the log's stored config; and a
//! wiped dir's new peer is given no vote.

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

/// Health's rows (SHAPES 10.5) of kind `kind`, each its bytes.
fn health(t: &mut T, kind: u8) -> Vec<Vec<u8>> {
    let mut buf = vec![0; 4096];
    t.step(NodeIn::Line(LineCall::Health(&mut buf)));
    let mut r = Reader::new(&buf[..usize::try_from(t.out.line).unwrap()]);
    let mut out = Vec::new();
    while !r.is_done() {
        let k = r.u8().unwrap();
        let len = r.varint().unwrap();
        let row = r.take(len).unwrap();
        if k == kind {
            out.push(row.to_vec());
        }
    }
    out
}

/// Health's machine rows: each its peer id, its link, the milliseconds
/// since it was heard, gone, and the flags its last `PING` gave.
fn machine_rows(t: &mut T) -> Vec<(u64, u32, u64, bool, u8)> {
    let rows = health(t, wire::line::health::MACHINE);
    rows.iter()
        .map(|row| {
            let mut b = Reader::new(row);
            (b.u64().unwrap(), b.u32().unwrap(), b.varint().unwrap(), b.u8().unwrap() == 1, b.u8().unwrap())
        })
        .collect()
}

/// Health's machine rows, but the flags.
fn machines(t: &mut T) -> Vec<(u64, u32, u64, bool)> {
    machine_rows(t).into_iter().map(|(p, l, s, g, _)| (p, l, s, g)).collect()
}

/// The leader each of health's group rows names: its place in `hosts`
/// plus 1, 0 for none.
fn leaders(t: &mut T) -> Vec<u64> {
    let rows = health(t, wire::line::health::GROUP);
    rows.iter()
        .map(|row| {
            let mut b = Reader::new(&row[19..]);
            b.varint().unwrap();
            b.varint().unwrap()
        })
        .collect()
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
    // A vote ask waits for the flush of its term and vote (SHELL 2.6).
    let now = peers::timeout_now(key, peer, 30, 2);
    assert_eq!(t.frame(5, &framed(&now, 1)), []);
    t.durable();
    assert!(!verbs_on(&t, 5).iter().any(|m| m.0 == frame::VOTE), "it stood with no voters");
    // OTHER's HELLO: each host has a row, and the copy's voters are theirs,
    // which moves what its floor reads, so the next tick looks at it.
    t.tick(1);
    t.tick(2);
    assert_eq!(t.step(NodeIn::LinkUp { link: 6, hello: &hello_on(OTHER, [3; 16]) }), []);
    t.tick(3);
    assert_eq!(t.frame(5, &framed(&now, 1)), []);
    t.durable();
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

/// Hosts as `io` gives them to a dir that heard none: this server's peer
/// id alone, and this server second in `hosts`, so `PEER`'s number (1,
/// its row's) is not its place (0).
const SECOND: [Member<'static>; 3] = [
    Member { peer: 0, id: PEER, address: "peer:2" },
    Member { peer: 30, id: [1; 16], address: "me:1" },
    Member { peer: 0, id: OTHER, address: "other:3" },
];

/// SHAPES 10.5: health names a group's leader by its place in `hosts`
/// plus 1, not by its server number plus 1, where the two differ.
#[test]
fn n_machines_health_names_a_leader_by_its_place_in_hosts() {
    let mut t = T::made(&NodeOpts { members: &SECOND, ..OPTS });
    assert_eq!(t.open(NAME), 1);
    assert_eq!(t.step(NodeIn::LinkUp { link: 5, hello: &hello_on(PEER, [2; 16]) }), []);
    let peer = kernel::members::peer_id(&PEER, &[2; 16]);
    let beat = peers::append(T::key(0), (peer, 30, 1), (0, 0), 0, Kind::Heartbeat, None, &[]);
    assert_eq!(t.frame(5, &framed(&beat, 1)), []);
    assert_eq!(t.node.copy(1, 0).unwrap().leader, Some(1), "PEER is number 1");
    assert_eq!(leaders(&mut t), [1, 0], "group 0's leader is PEER, at place 0 in hosts");
    t.done();
}

/// `meta-members.1` (HEAL 2.1, "Pings say who is leaving"): a `PING` that
/// says draining shows in health's machine row, and one that does not
/// clears it.
#[test]
fn n_machines_a_draining_ping_shows_in_health() {
    let mut t = T::new();
    t.tick(1);
    t.member(5, PEER);
    for (draining, says) in [(true, kernel::members::DRAINING), (false, 0)] {
        let mut ping = Vec::new();
        let p = wire::link::Ping { clock: 7, draining, retiring: false, full: false, drained: false };
        wire::link::put_ping(&mut ping, p).unwrap();
        assert_eq!(t.frame(5, &framed(&ping, 1)), []);
        assert_eq!(machine_rows(&mut t)[0].4, says, "draining {draining}");
    }
}

/// HEAL 2.1, "The table's rows": a member's `HELLO` from a name `hosts`
/// does not name is refused `wrong-cluster`, as `io` refuses it, and
/// makes no row.
#[test]
fn n_machines_a_hello_from_a_name_hosts_does_not_name_is_refused() {
    let mut t = T::new();
    assert_eq!(t.step(NodeIn::LinkUp { link: 7, hello: &hello_on([4; 16], [1; 16]) }), [(7, WRONG_CLUSTER)]);
    assert_eq!(machines(&mut t).len(), 2, "a row was made for it");
}

/// HEAL 2.1, "The table's rows": a copy that opened before each host had
/// a row takes its voters late, and its log's stored config holds them
/// too, so a snapshot made from its storage names them.
#[test]
fn n_machines_late_voters_reach_the_log_s_stored_config() {
    let hosts = [
        Member { peer: 30, id: [1; 16], address: "me:1" },
        Member { peer: 0, id: PEER, address: "peer:2" },
        Member { peer: 0, id: OTHER, address: "other:3" },
    ];
    let mut t = T::made(&NodeOpts { members: &hosts, ..OPTS });
    assert_eq!(t.open(NAME), 1);
    assert_eq!(t.node.stored_voters(1, 0), Some(Vec::new()), "no voters before each host has a row");
    let mut want = vec![30];
    for (link, name, disk) in [(5, PEER, [2; 16]), (6, OTHER, [3; 16])] {
        assert_eq!(t.step(NodeIn::LinkUp { link, hello: &hello_on(name, disk) }), []);
        want.push(kernel::members::peer_id(&name, &disk));
    }
    want.sort_unstable();
    for g in 0..2 {
        let mut held = t.node.stored_voters(1, g).unwrap();
        held.sort_unstable();
        assert_eq!(held, want, "group {g}");
    }
    t.done();
}

/// `raft-config.15`: a wiped dir back under a host's name is a new peer,
/// none of this copy's voters, so its ask for a vote is dropped, even
/// with the longer log; a voter's same ask is granted.
#[test]
fn n_machines_a_wiped_dir_is_given_no_vote() {
    let mut t = T::cluster();
    t.tick(1);
    t.member(peers::LINK + 1, PEER);
    t.step(NodeIn::LinkDown { link: peers::LINK + 1 });
    assert_eq!(t.step(NodeIn::LinkUp { link: 7, hello: &hello_on(PEER, [1; 16]) }), []);
    let new = kernel::members::peer_id(&PEER, &[1; 16]);
    let granted = |t: &T, link| verbs_on(t, link).iter().any(|&(v, f)| v == frame::VOTED && f & 2 == 0);
    assert_eq!(t.frame(7, &framed(&peers::vote(T::key(0), new, 30, 5, (4, 100), false), 1)), []);
    t.durable();
    assert!(!granted(&t, 7), "the wiped dir's new peer was given a vote");
    t.member(peers::LINK + 2, OTHER);
    assert_eq!(t.frame(peers::LINK + 2, &framed(&peers::vote(T::key(0), 20, 30, 5, (4, 100), false), 1)), []);
    t.durable();
    assert!(granted(&t, peers::LINK + 2), "a voter's ask: {:?}", verbs_on(&t, peers::LINK + 2));
    t.done();
}
