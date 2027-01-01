//! Quiet groups in Node (spec/HEAL.md 2.9, "What Node does"): three Nodes
//! linked to each other, each frame carried at once, each row flushed at
//! once, a tick each millisecond. A Raft tick is 1 ms, so `election.ms` is
//! 10, and a `PING` goes every 2 ms: Node runs quiet copies. Idle groups go
//! quiet on every server and send nothing but pings, take no Raft tick, and
//! wake for a write, a lost leader and a link back; a cut-off leader steps
//! down within its bound; and with `PING`s too far apart for an election
//! no copy goes quiet.

use alloc::collections::VecDeque;

use kernel::quiet::State;
use kernel::{name_hash, LineCall, Node, NodeIn, NodeOpts, NodeOut, Tape};
use wire::ask::{begin_ask, put_ask_write, AskHead, AskKind, Guard, NO_PATH};
use wire::change::{Step, Type};
use wire::frame::{end_message, APPENDED, PING, QUIET};
use wire::link::Role;
use wire::raft::{put_vote, Head, Vote};
use wire::tape::{self, Group, Header};
use wire::value::NULL;

use crate::common::peers::{lease, session};

use super::{framed, hello, id, items, w, Member, IN_GROUPS, MEMBERS, NAME, OPTS, W};

/// The resource that holds the leases.
const SESSIONS: &str = "#sessions";

/// Each server's link to server `n` is `LINK + n`.
const LINK: u32 = 100;

/// A client's link, on the server a row writes to.
pub(super) const CLIENT: u32 = 500;

/// `election.ms`, ten Raft ticks of 1 ms.
const E: u64 = 10;

/// The dials of a cluster whose members ping every `ping_ms`.
fn dials(ping_ms: u64) -> kernel::Dials {
    kernel::Dials { tick_ms: 1, ping_ms, ping_most_ms: ping_ms, ping_idle: true, ..crate::common::peers::DIALS }
}

/// An input carried between Nodes, owned.
enum In {
    Frame(u32, Vec<u8>),
    Durable(u64),
    /// The store's answer: a resource, the form and an id.
    Store(u64, u8, [u8; 16]),
}

/// Three Nodes and what is on its way to each.
pub(super) struct C {
    pub(super) nodes: Vec<(Node, Tape, NodeOut)>,
    queue: VecDeque<(usize, In)>,
    pub(super) now: u64,
    /// Whether a server is cut off: its frames go nowhere and none reach it.
    pub(super) cut: [bool; 3],
    /// The last row each server handed out, marked durable in its turn.
    marks: [u64; 3],
    /// The resource number `NAME` has on each server.
    pub(super) res: u64,
    /// The verbs each server sent on its member links since the last
    /// [`C::mark`].
    sent: [Vec<u8>; 3],
    /// A server to which no `APPENDED` of group 0 goes: that group's
    /// answers to its appends and heartbeats are lost, the rest of their
    /// frames are not.
    deaf: Option<usize>,
    /// Whether each frame comes as a part that lists all its messages
    /// (tape 25).
    parts: bool,
    /// How far ahead of the others' each server's wall clock runs, in
    /// milliseconds.
    ahead: [u64; 3],
    /// What a table's drop gave (`drop.rs`).
    pub(super) drops: super::drop::Seen,
}

impl C {
    /// Three servers, linked, `NAME` open on each, ping every `ping_ms`.
    pub(super) fn new(ping_ms: u64) -> C {
        C::made(ping_ms, false)
    }

    /// As [`C::new`]; with `late`, each Node is given its own peer id
    /// alone, as `io` gives a dir that has heard no host, so its copies
    /// take their voters at the other two hosts' `HELLO`s (spec/HEAL.md
    /// 2.1, "The table's rows").
    fn made(ping_ms: u64, late: bool) -> C {
        crate::common::arm();
        let mut nodes = Vec::new();
        for (m, seed) in MEMBERS.iter().zip(1u8..) {
            // With `late` each host's disk id is its member id, which its
            // `HELLO` names, so each is a peer of its own (spec/DISK.md 2.9).
            let peer = |h: &Member<'static>| match (late, h.id == m.id) {
                (false, _) => h.peer,
                (true, true) => kernel::members::peer_id(&m.id),
                (true, false) => 0,
            };
            let members: Vec<Member<'static>> =
                MEMBERS.iter().map(|h| Member { peer: peer(h), id: h.id, address: h.address }).collect();
            let disk = if late { m.id } else { OPTS.disk };
            // A seed each, so their election timeouts differ.
            let opts =
                NodeOpts { member: m.id, seed: [seed; 16], consensus: dials(ping_ms), members: &members, disk, ..OPTS };
            let tape = Tape::new(&Header { epoch: 1, member: m.id }, 1);
            nodes.push((Node::new(&opts), tape, NodeOut::default()));
        }
        let mut c = C {
            nodes,
            queue: VecDeque::new(),
            now: 0,
            cut: [false; 3],
            marks: [0; 3],
            res: 0,
            sent: Default::default(),
            deaf: None,
            parts: false,
            ahead: [0; 3],
            drops: super::drop::Seen::default(),
        };
        c.all_tick();
        for n in 0..3 {
            c.step(n, NodeIn::Line(LineCall::Open { name: NAME, options: IN_GROUPS }));
            c.res = c.nodes[n].2.line;
        }
        for n in 0..3 {
            for (k, m) in MEMBERS.iter().enumerate() {
                if k != n {
                    let h = if late { super::machines::hello_on(m.id, m.id) } else { hello(Role::Member, m.id) };
                    c.step(n, NodeIn::LinkUp { link: LINK + u32::try_from(k).unwrap(), hello: &h });
                }
            }
        }
        c.carry();
        c
    }

    /// One input to server `n`, its frames put on their way and its rows
    /// flushed.
    pub(super) fn step(&mut self, n: usize, input: NodeIn<'_>) {
        let (node, tape, out) = &mut self.nodes[n];
        node.step(input, tape, out);
        tape.buf.clear();
        for (resource, form, id) in self.drops.saw(n, out) {
            self.queue.push_back((n, In::Store(resource, form, id)));
        }
        for (link, f) in &out.frames {
            let Some(to) = link.checked_sub(LINK).and_then(|k| usize::try_from(k).ok()).filter(|&k| k < 3) else {
                continue;
            };
            self.sent[n].extend(messages(f).map(|m| m[0]));
            let f = if self.deaf == Some(to) {
                let lost = |m: &[u8]| m[0] == APPENDED && m[22..24] == [0, 0];
                let kept: Vec<u8> = messages(f).filter(|m| !lost(m)).flatten().copied().collect();
                if kept.is_empty() {
                    continue;
                }
                framed(&kept, 1)
            } else {
                f.clone()
            };
            if !self.cut[n] && !self.cut[to] {
                self.queue.push_back((to, In::Frame(LINK + u32::try_from(n).unwrap(), f)));
            }
        }
        if let Some(chain) = out.rows.iter().map(|r| r.chain).max() {
            self.marks[n] = chain;
            self.queue.push_back((n, In::Durable(chain)));
        }
        // Each look passes: the mark once more.
        if !out.looks.is_empty() {
            self.queue.push_back((n, In::Durable(self.marks[n])));
        }
    }

    /// Every input on its way, and the ones they make.
    pub(super) fn carry(&mut self) {
        let mut most = 100_000;
        while let Some((n, i)) = self.queue.pop_front() {
            match i {
                In::Frame(link, bytes) if self.parts => {
                    let mut list = Vec::new();
                    tape::put_rising(&mut list, &(0..).take(messages(&bytes).count()).collect::<Vec<u64>>());
                    self.step(n, NodeIn::Part { link, list: &list, bytes: &bytes });
                }
                In::Frame(link, bytes) => self.step(n, NodeIn::Frame { link, bytes: &bytes }),
                In::Durable(chain) => self.step(n, NodeIn::Durable { chain }),
                In::Store(resource, form, id) => self.step(n, NodeIn::Store { resource, form, id }),
            }
            most -= 1;
            assert!(most > 0, "the cluster never went still");
        }
    }

    fn all_tick(&mut self) {
        for n in 0..3 {
            let ms = self.now;
            let wall_ms = 1_700_000_000_000 + self.ahead[n] + ms;
            self.step(n, NodeIn::Tick { steady_ns: ms * 1_000_000, wall_ms });
        }
    }

    /// A tick each millisecond up to `ms` past now, each carried.
    pub(super) fn run(&mut self, ms: u64) {
        for _ in 0..ms {
            self.now += 1;
            self.all_tick();
            self.carry();
        }
    }

    /// Runs until `done` holds, at most `ms`; whether it held.
    pub(super) fn until(&mut self, ms: u64, done: impl Fn(&C) -> bool) -> bool {
        for _ in 0..ms {
            if done(self) {
                return true;
            }
            self.run(1);
        }
        done(self)
    }

    fn node(&self, n: usize) -> &Node {
        &self.nodes[n].0
    }

    /// The server whose copy of group `g` leads, if one does and is not cut off.
    pub(super) fn leader(&self, g: u16) -> Option<usize> {
        (0..3).find(|&n| !self.cut[n] && self.node(n).copy(self.res, g).is_some_and(|v| v.leads))
    }

    /// Whether server `n`'s copy of group `g` is quiet.
    fn quiet(&self, n: usize, g: u16) -> bool {
        matches!(self.node(n).quiet(self.res, g), Some(State::Quiet { .. }))
    }

    /// Whether every copy of both groups is quiet.
    fn all_quiet(&self) -> bool {
        (0..3).all(|n| (0..2).all(|g| self.quiet(n, g)))
    }

    /// Forgets the verbs sent so far.
    fn mark(&mut self) {
        self.sent = Default::default();
    }

    /// The verbs server `n` sent since the mark that are neither `PING` nor `QUIET`.
    fn raft_sent(&self, n: usize) -> usize {
        self.sent[n].iter().filter(|&&v| v != PING && v != QUIET).count()
    }

    /// A write to group `g` on a client link to server `n`, ask `ask`.
    fn write(&mut self, n: usize, g: u16, ask: u64) {
        self.write_ttl(n, g, ask, 0);
    }

    /// The same, with a ttl of `ttl` milliseconds, 0 for none.
    fn write_ttl(&mut self, n: usize, g: u16, ask: u64, ttl: u64) {
        if ask == 1 {
            let h = hello(Role::Client, [0; 16]);
            self.step(n, NodeIn::LinkUp { link: CLIENT, hello: &h });
        }
        let f = framed(&W { ttl, ..w(ask, g, ask) }.bytes(), 1);
        self.step(n, NodeIn::Frame { link: CLIENT, bytes: &f });
        self.carry();
    }

    /// Server `n`'s commit index of group `g`.
    fn commit(&self, n: usize, g: u16) -> u64 {
        self.node(n).copy(self.res, g).map_or(0, |v| v.commit)
    }

    /// What server `n`'s main thread takes.
    pub(super) fn take(&mut self, n: usize) -> Vec<(u8, Vec<u8>)> {
        let mut buf = vec![0; 1 << 16];
        let (node, tape, out) = &mut self.nodes[n];
        node.step(NodeIn::Line(LineCall::Take(&mut buf)), tape, out);
        tape.buf.clear();
        buf.truncate(usize::try_from(out.line).unwrap());
        items(&buf)
    }

    /// Server `n`'s fresh points that ended since the last take: each its
    /// number and whether it was reached.
    fn ended(&mut self, n: usize) -> Vec<(u64, bool)> {
        let ended = self.take(n).into_iter().filter(|i| i.0 == 12);
        ended.map(|(_, b)| (u64::from(b[0]), b[1] == 0)).collect()
    }
}

/// The messages of frame `f`, in order, each whole.
fn messages(f: &[u8]) -> impl Iterator<Item = &[u8]> {
    let mut at = usize::try_from(wire::frame::HEAD).unwrap();
    core::iter::from_fn(move || {
        let len = 6 + usize::try_from(u32::from_le_bytes(f.get(at + 2..at + 6)?.try_into().unwrap())).unwrap();
        at += len;
        f.get(at - len..at)
    })
}

/// A cluster whose groups each have a leader and have gone quiet.
fn settled() -> C {
    let mut c = C::new(2);
    assert!(c.until(500, |c| c.leader(0).is_some() && c.leader(1).is_some()), "no leader in 500 ms");
    assert!(c.until(200, C::all_quiet), "the groups did not all go quiet within 200 ms of a leader");
    c
}

/// HEAL 2.1 and 2.9: copies that take their voters late, at the other
/// two hosts' `HELLO`s, elect and go quiet as the others do. Each counts
/// the two other voters alone, not itself, so a leader that hears one of
/// them, a majority with itself, still goes quiet.
#[test]
fn late_voters_elect_and_go_quiet_with_one_other_voter_heard() {
    let mut c = C::made(2, true);
    assert!(c.until(500, |c| c.leader(0).is_some() && c.leader(1).is_some()), "no leader in 500 ms");
    assert!(c.until(200, C::all_quiet), "the groups did not all go quiet within 200 ms of a leader");
    let leaders = [c.leader(0), c.leader(1)];
    let cut = (0..3).find(|&n| !leaders.contains(&Some(n))).expect("a server that leads no group");
    c.cut[cut] = true;
    c.write(leaders[0].unwrap(), 0, 1);
    let quiet = |c: &C| (0..2).all(|g| c.leader(g).is_some_and(|l| c.quiet(l, g)));
    assert!(c.until(20 * E, quiet), "a leader that hears one other voter did not go quiet");
}

#[test]
fn idle_groups_go_quiet_on_every_server_and_send_nothing_but_pings() {
    let mut c = settled();
    c.mark();
    c.run(20 * E);
    assert!(c.all_quiet(), "a group woke with nothing to do");
    for n in 0..3 {
        assert_eq!(c.raft_sent(n), 0, "server {n} sent Raft verbs while its groups were quiet: {:?}", c.sent[n]);
        assert!(c.sent[n].contains(&PING), "server {n} sent no ping");
    }
}

#[test]
fn a_quiet_copy_takes_no_raft_tick() {
    let mut c = settled();
    let ticks: Vec<_> = (0..3).map(|n| c.node(n).raft_ticks(c.res, 0)).collect();
    c.run(20 * E);
    let after: Vec<_> = (0..3).map(|n| c.node(n).raft_ticks(c.res, 0)).collect();
    assert_eq!(ticks, after, "a quiet copy took Raft ticks");
}

#[test]
fn a_write_wakes_a_quiet_group_which_commits_it_and_goes_quiet_again() {
    let mut c = settled();
    let l = c.leader(0).unwrap();
    let before = c.commit(l, 0);
    c.write(l, 0, 1);
    assert!(!c.quiet(l, 0), "a write left its leader quiet");
    assert!(c.until(10 * E, |c| (0..3).all(|n| c.commit(n, 0) > before)), "the write did not commit everywhere");
    assert!(c.until(20 * E, C::all_quiet), "the group did not go quiet again");
    assert_eq!(c.leader(0), Some(l), "the leader moved");
}

#[test]
fn quiet_followers_whose_leader_is_cut_off_elect_another_and_it_steps_down() {
    let mut c = settled();
    let l = c.leader(0).unwrap();
    c.cut[l] = true;
    let cut = c.now;
    // The cut-off leader steps down within 3E - 1 Raft ticks, here with a
    // tick's slack each way (HEAL 2.9, fix 3).
    let leads = |c: &C| c.node(l).copy(c.res, 0).is_some_and(|v| v.leads);
    assert!(c.until(3 * E + 10, |c| !leads(c)), "the cut-off leader still led at {} ms", c.now - cut);
    assert!(c.until(10 * E, |c| c.leader(0).is_some_and(|n| n != l)), "the others elected no leader");
}

#[test]
fn a_thread_whose_copies_are_all_quiet_parks_until_its_next_due() {
    let mut c = settled();
    // A tick takes the floors of the copies the last frames stirred.
    c.run(1);
    for n in 0..3 {
        let at = c.node(n).idle_until().expect("a thread of quiet copies parks");
        assert!(at > c.now && at <= c.now + E + 2, "server {n} parks until {at}, at {}", c.now);
    }
    let l = c.leader(0).unwrap();
    c.write(l, 0, 1);
    assert_eq!(c.node(l).idle_until(), None, "a thread with an awake copy parked");
}

#[test]
fn a_link_back_sends_each_copy_s_log_end_on_it() {
    let mut c = settled();
    let l = c.leader(0).unwrap();
    let f = (l + 1) % 3;
    c.step(l, NodeIn::LinkDown { link: LINK + u32::try_from(f).unwrap() });
    c.mark();
    let h = hello(Role::Member, MEMBERS[f].id);
    c.step(l, NodeIn::LinkUp { link: LINK + u32::try_from(f).unwrap(), hello: &h });
    let quiets = c.sent[l].iter().filter(|&&v| v == QUIET).count();
    assert_eq!(quiets, 2, "a link back sent {:?}", c.sent[l]);
    c.carry();
    c.run(10 * E);
    assert!(c.all_quiet(), "a link back to a follower at the leader's end woke a group");
}

#[test]
fn no_copy_goes_quiet_while_two_pings_do_not_fit_an_election() {
    let mut c = C::new(E / 2 + 1);
    assert!(c.until(500, |c| c.leader(0).is_some()), "no leader in 500 ms");
    c.run(30 * E);
    assert!((0..3).all(|n| c.node(n).quiet(c.res, 0).is_none()), "Node ran a quiet copy");
}

#[test]
fn a_leader_that_has_a_follower_s_read_index_to_confirm_stays_awake() {
    let mut c = settled();
    let l = c.leader(0).unwrap();
    // A follower of group 0 that leads neither group, so both its read
    // indexes go to their leaders.
    let f = (0..3).find(|&n| n != l && c.leader(1) != Some(n)).unwrap();
    read_with_answers_lost(&mut c, l, f);
}

#[test]
fn a_leader_that_has_its_own_read_index_to_confirm_stays_awake() {
    let mut c = settled();
    let l = c.leader(0).unwrap();
    read_with_answers_lost(&mut c, l, l);
}

/// A fresh point asked on server `n` while the answers to the heartbeats
/// of `l`, group 0's leader, are lost for a while: the leader stays awake
/// until they come, and then the group goes quiet and the point is reached.
fn read_with_answers_lost(c: &mut C, l: usize, n: usize) {
    c.deaf = Some(l);
    c.step(n, NodeIn::Line(LineCall::Fresh { resource: c.res }));
    let point = c.nodes[n].2.line;
    c.carry();
    c.run(5);
    assert!(!c.quiet(l, 0), "the leader went quiet with a read index of server {n} unconfirmed");
    c.deaf = None;
    assert!(c.until(15, |c| c.quiet(l, 0)), "the group did not go quiet once the read index was confirmed");
    assert_eq!(c.ended(n), [(point, true)], "server {n}'s fresh point");
}

#[test]
fn a_quiet_leader_whose_raft_sends_wakes() {
    let mut c = settled();
    let l = c.leader(0).unwrap();
    let f = (0..3).find(|&n| n != l && c.leader(1) != Some(n)).unwrap();
    // The follower's read index reaches the quiet leader, whose Raft sends
    // heartbeats to confirm it (fix 5).
    c.step(f, NodeIn::Line(LineCall::Fresh { resource: c.res }));
    c.carry();
    assert!(!c.quiet(l, 0), "a quiet leader sent heartbeats and stayed quiet");
}

#[test]
fn a_quiet_follower_wakes_at_its_leader_s_append() {
    let mut c = settled();
    let l = c.leader(0).unwrap();
    c.write(l, 0, 1);
    for n in (0..3).filter(|&n| n != l) {
        assert!(!c.quiet(n, 0), "server {n}'s copy took its leader's append and stayed quiet");
    }
}

#[test]
fn a_quiet_follower_asked_for_a_pre_vote_wakes_and_asks_its_leader_to_wake() {
    let mut c = settled();
    let l = c.leader(0).unwrap();
    let (f, o) = ((l + 1) % 3, (l + 2) % 3);
    let v = c.node(f).copy(c.res, 0).unwrap();
    let head = Head {
        group: Group { resource: id(), group: 0 },
        incarnation: 0,
        from: MEMBERS[o].peer,
        to: MEMBERS[f].peer,
        term: v.term + 1,
    };
    let mut m = Vec::new();
    put_vote(&mut m, &Vote { head, last_term: v.term, last_index: v.commit, pre: true, transfer: false }).unwrap();
    c.mark();
    c.step(f, NodeIn::Frame { link: LINK + u32::try_from(o).unwrap(), bytes: &framed(&m, 1) });
    assert!(!c.quiet(f, 0), "a quiet follower asked for a pre-vote stayed quiet");
    assert!(c.sent[f].contains(&QUIET), "it did not ask its leader to wake: {:?}", c.sent[f]);
}

#[test]
fn a_thread_of_quiet_copies_parks_no_later_than_its_next_ping() {
    let mut c = settled();
    c.run(1);
    for n in 0..3 {
        let at = c.node(n).idle_until().expect("a thread of quiet copies parks");
        assert!(at <= c.now + 2, "server {n} parks until {at}, at {}, past its next ping", c.now);
    }
}

/// A row's end is in writer time (`writer-time.2`), so a leader whose own
/// wall clock runs an hour ahead still parks while a row's end is far off:
/// read by its own clock, each end would be past, and it would never park.
#[test]
fn a_leader_whose_wall_clock_runs_ahead_parks_until_a_row_s_end() {
    let mut c = settled();
    let l = c.leader(0).unwrap();
    c.ahead[l] = 3_600_000;
    c.run(1);
    c.write_ttl(l, 0, 1, 10_000);
    assert!(c.until(20 * E, C::all_quiet), "the groups did not go quiet again");
    let mut most = 0;
    for _ in 0..E {
        c.run(1);
        most = most.max(c.node(l).idle_until().map_or(0, |at| at - c.now));
    }
    assert_eq!(most, 2, "it parks until its next ping at the most");
}

/// A lease's end is in writer time too (`writer-time.6`): the leader of
/// `#sessions` whose own wall clock runs an hour ahead parks while a lease's
/// end is far off.
#[test]
fn a_leader_whose_wall_clock_runs_ahead_parks_until_a_lease_s_end() {
    let mut c = settled();
    for n in 0..3 {
        c.step(n, NodeIn::Line(LineCall::Open { name: SESSIONS, options: &[8, 0] }));
        c.res = c.nodes[n].2.line;
    }
    assert!(c.until(500, |c| c.leader(0).is_some() && c.leader(1).is_some()), "no leader in 500 ms");
    let l = c.leader(0).unwrap();
    c.ahead[l] = 3_600_000;
    c.run(1);
    let s = session(0, 1);
    let mut m = Vec::new();
    let head = AskHead {
        ask: 1,
        kind: AskKind::Write,
        resource: name_hash("shop", SESSIONS),
        check: None,
        stream: s,
        number: 1,
        floor: 0,
        copy: 0,
        call_id: 1,
        time_left: 1000,
        before: 0,
        stage: 0,
        path: NO_PATH,
        count: 1,
    };
    let at = begin_ask(&mut m, &head);
    put_ask_write(&mut m, Type::Update, &[Step::Text(&lease(s))], &[], None, Some(&[NULL]), Guard::None);
    end_message(&mut m, at, 0).unwrap();
    c.step(l, NodeIn::LinkUp { link: CLIENT, hello: &hello(Role::Client, [0; 16]) });
    c.step(l, NodeIn::Frame { link: CLIENT, bytes: &framed(&m, 1) });
    c.carry();
    assert_eq!(c.node(l).known(), 1, "the lease is registered");
    // Past the wait of a new leader (`presence-rows.3`), a park's end too.
    c.run(2 * E);
    assert!(c.until(20 * E, C::all_quiet), "the groups did not go quiet again");
    let mut most = 0;
    for _ in 0..E {
        c.run(1);
        most = most.max(c.node(l).idle_until().map_or(0, |at| at - c.now));
    }
    assert_eq!(most, 2, "it parks until its next ping at the most");
}

#[test]
fn a_thread_with_no_member_link_parks_until_its_copies_next_look() {
    let mut c = settled();
    c.cut[0] = true;
    for k in 1..3 {
        c.step(0, NodeIn::LinkDown { link: LINK + k });
    }
    c.run(1);
    let at = c.node(0).idle_until().expect("a thread of quiet copies parks");
    assert!(at <= c.now + E, "it parks until {at}, at {}, past its copies' looks", c.now);
}

#[test]
fn a_thread_with_a_copy_in_its_turn_takes_each_tick() {
    let mut c = settled();
    let l = c.leader(0).unwrap();
    c.write(l, 0, 1);
    // A tick alone takes the floors the frames stirred; the copy is still
    // in its turn.
    c.now += 1;
    let ms = c.now;
    c.step(l, NodeIn::Tick { steady_ns: ms * 1_000_000, wall_ms: 1_700_000_000_000 + ms });
    assert_eq!(c.node(l).idle_until(), None, "a thread with an awake copy parked");
}

#[test]
fn groups_whose_frames_come_in_parts_go_quiet() {
    let mut c = C::new(2);
    c.parts = true;
    assert!(c.until(500, |c| c.leader(0).is_some() && c.leader(1).is_some()), "no leader in 500 ms");
    assert!(c.until(200, C::all_quiet), "the groups did not all go quiet within 200 ms of a leader");
}
