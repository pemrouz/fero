//! The peers of the kernel's Node tests, played by hand (spec/SHELL.md
//! 5.1): Node drives its own Raft, and a row moves a copy only by its
//! peers' messages, written by hand as the raft-door table writes them,
//! and by the durable mark.
//!
//! - A gain: a peer's `TIMEOUT-NOW` in the copy's term makes it campaign
//!   at once, with no tick; once the vote's row is marked durable, the
//!   peer's `VOTED` makes it lead. Its own empty entry is then marked
//!   durable and the peer's `APPENDED` commits it, so a copy that gains
//!   has applied its own entry, and a row's next entry is one index on.
//! - A commit: every row handed out marked durable, then the peer's
//!   `APPENDED` up to the copy's last entry; Node applies in that step.
//! - A follower: a peer's heartbeat in a term makes it the leader known;
//!   its `APPEND` of batches with their commit, and the durable mark,
//!   apply them. A peer's `VOTE` for a transfer in a later term makes the
//!   copy lose with no leader known; that peer's own entry, right after
//!   the copy's commit, then cuts the copy's tail.
//!
//! The dials ([`DIALS`]) are the shell's first values but a Raft tick and
//! a `PING` that no row's clock reaches, so no election, heartbeat or
//! check of a quorum comes but by a row's own messages, and a row's clock
//! stays as it was.

extern crate alloc;

use alloc::collections::BTreeMap;

use kernel::{name_hash, CopyView, Dials, Node, NodeIn, NodeOut, Row, RowBody};
use wire::answer::Member;
use wire::frame;
use wire::link::{put_hello, Hello, Role};
use wire::raft::{self as rv, AppendHead, Appended, Head, Kind, Vote, Voted};
use wire::tape::Group;

/// The harness's Raft dials: the shell's first values (2.6), but a Raft
/// tick and a member's `PING` past any row's clock, the `PING`s too far
/// apart for Node to run quiet copies (spec/HEAL.md 2.9, "What Node does"),
/// and each copy's members its voters, with no heal (2.4, "The config").
pub const DIALS: Dials = Dials {
    tick_ms: 1 << 40,
    committed_per_ready: 64 << 10,
    inflight_bytes: 8 << 20,
    uncommitted: 16 << 20,
    grant: 256,
    memory_cap: 64 << 20,
    ping_ms: 1 << 43,
    ping_most_ms: 1 << 40,
    first_chain: 1,
    held: false,
    transfer: None,
    ping_idle: false,
    members_vote: true,
};

/// The harness brings up a member link of its own for server `n`, when a
/// row has none up, as link `LINK + n`.
pub const LINK: u32 = 900;

/// A group by its resource id and number.
pub type Key = ([u8; 16], u16);

/// Group `g` of the resource `name` of the project "shop".
pub fn key_of(name: &str, g: u16) -> Key {
    (name_hash("shop", name), g)
}

/// The group of a resource a key's first step falls in.
pub fn group_of(k: &str) -> u16 {
    wire::slot::part_group(k.as_bytes())
}

/// A partition of group `g`.
pub fn part(g: u16) -> String {
    (b'a'..=b'z').map(|c| String::from(char::from(c))).find(|p| group_of(p) == g).unwrap()
}

/// A lease row's key: a session's id in 16 lower-case hex digits.
pub fn lease(session: u64) -> String {
    format!("{session:016x}")
}

/// The first session from `from` whose lease row falls in group `g`.
pub fn session(g: u16, from: u64) -> u64 {
    (from..).find(|&s| group_of(&lease(s)) == g).unwrap()
}

/// A `HELLO` body to project `shop`, version 1.
pub fn hello(role: Role, member: [u8; 16]) -> Vec<u8> {
    hello_to("shop", 1, role, member)
}

/// A `HELLO` body to `project`, its highest version `version`.
pub fn hello_to(project: &str, version: u8, role: Role, member: [u8; 16]) -> Vec<u8> {
    let mut m = Vec::new();
    put_hello(&mut m, &Hello { lowest: 1, role, member, ..Hello::client(project, version, [5; 16]) }).unwrap();
    m[6..].to_vec()
}

/// One whole frame of `messages`, version 1.
pub fn framed(messages: &[u8]) -> Vec<u8> {
    let mut f = Vec::new();
    frame::begin(&mut f);
    f.extend_from_slice(messages);
    frame::seal(&mut f, 1, &[]).unwrap();
    f
}

pub fn head(key: Key, from: u64, to: u64, term: u64) -> Head {
    Head { group: Group { resource: key.0, group: key.1 }, incarnation: 0, from, to, term }
}

/// A `TIMEOUT-NOW`.
pub fn timeout_now(key: Key, from: u64, to: u64, term: u64) -> Vec<u8> {
    let mut m = Vec::new();
    rv::put_timeout_now(&mut m, &rv::TimeoutNow { head: head(key, from, to, term), hand_back: false }).unwrap();
    m
}

/// A `VOTE`: a transfer's when `transfer`, which a copy takes in a later
/// term whatever leader it knows.
pub fn vote(key: Key, from: u64, to: u64, term: u64, last: (u64, u64), transfer: bool) -> Vec<u8> {
    let mut m = Vec::new();
    let v = Vote { head: head(key, from, to, term), last_term: last.0, last_index: last.1, pre: false, transfer };
    rv::put_vote(&mut m, &v).unwrap();
    m
}

/// A `VOTED` that grants.
pub fn voted(key: Key, from: u64, to: u64, term: u64) -> Vec<u8> {
    let mut m = Vec::new();
    rv::put_voted(&mut m, &Voted { head: head(key, from, to, term), pre: false, refused: false }).unwrap();
    m
}

/// An `APPEND` of `kind`: for entries, each its term and its batch, none
/// for Raft's own empty entry.
pub fn append(
    key: Key,
    (from, to, term): (u64, u64, u64),
    prev: (u64, u64),
    commit: u64,
    kind: Kind,
    context: Option<&[u8]>,
    entries: &[(u64, Option<&[u8]>)],
) -> Vec<u8> {
    let mut m = Vec::new();
    let a =
        AppendHead { head: head(key, from, to, term), prev_term: prev.0, prev_index: prev.1, commit, kind, context };
    let at = rv::begin_append(&mut m, &a, u64::try_from(entries.len()).unwrap());
    for (t, batch) in entries {
        rv::put_entry(&mut m, *t, batch.map_or(rv::Data::Empty, rv::Data::Batch));
    }
    rv::end_append(&mut m, at, &a).unwrap();
    m
}

/// An `APPENDED` of `kind` that does not refuse.
pub fn appended(
    key: Key,
    (from, to, term): (u64, u64, u64),
    index: u64,
    kind: Kind,
    context: Option<&[u8]>,
) -> Vec<u8> {
    let mut m = Vec::new();
    let a = Appended {
        head: head(key, from, to, term),
        index,
        hint_index: 0,
        hint_term: 0,
        kind,
        refused: false,
        context,
        unhealthy: false,
    };
    rv::put_appended(&mut m, &a).unwrap();
    m
}

/// A Node's cluster and its journal, as the harness keeps them.
#[derive(Debug)]
pub struct Peers {
    /// The project.
    pub project: String,
    /// Each server's member id and Raft id, by its number.
    pub cluster: Vec<([u8; 16], u64)>,
    /// This server's number.
    pub me: u32,
    /// The life's tag: its seed's first 8 bytes, which a read index's
    /// context carries before its point.
    pub life: [u8; 8],
    /// Each peer's member link up, by its number, and whether the harness
    /// brought it up.
    pub links: BTreeMap<u32, (u32, bool)>,
    /// Every row Node handed out, by its chain number.
    pub journal: BTreeMap<u64, Row>,
    /// The durable mark the harness last gave.
    pub marked: u64,
    /// The context of the last heartbeat each group's copy sent with one:
    /// a leader's read index rides it, its context Raft's own.
    pub beats: BTreeMap<Key, Vec<u8>>,
    /// The batches appended whose entry the copy has not committed yet,
    /// each its group, index and bytes, in the order appended.
    pub pending: Vec<(Key, u64, Vec<u8>)>,
}

impl Peers {
    /// The cluster of `members`, this server `member`, in a life of `seed`.
    pub fn new(project: &str, members: &[Member<'_>], member: [u8; 16], seed: [u8; 16]) -> Peers {
        let cluster: Vec<([u8; 16], u64)> = members.iter().map(|m| (m.id, m.peer)).collect();
        let me = u32::try_from(cluster.iter().position(|c| c.0 == member).unwrap()).unwrap();
        let mut life = [0; 8];
        life.copy_from_slice(&seed[..8]);
        Peers {
            project: project.into(),
            cluster,
            me,
            life,
            links: BTreeMap::new(),
            journal: BTreeMap::new(),
            marked: 0,
            beats: BTreeMap::new(),
            pending: Vec::new(),
        }
    }

    /// What a step of `node` handed out: its rows, its heartbeats with a
    /// context, and the links it closed. Gives the batches it committed,
    /// each its group and bytes, in the order appended.
    pub fn saw(&mut self, node: &Node, out: &NodeOut) -> Vec<(Key, Vec<u8>)> {
        for r in &out.rows {
            self.journal.insert(r.chain, r.clone());
            let key = (r.group.resource, r.group.group);
            match &r.body {
                RowBody::Entry { index, batch, .. } if !batch.is_empty() => {
                    self.pending.push((key, *index, batch.clone()));
                }
                RowBody::Cut { from } => self.pending.retain(|p| p.0 != key || p.1 < *from),
                _ => {}
            }
        }
        for (_, f) in &out.frames {
            let read = frame::read(f, frame::CAP).expect("the harness: a frame Node sent reads");
            for m in read.messages().filter(|m| m.verb == frame::APPEND) {
                let Ok(rv::Raft::Append(a)) = rv::read(m.verb, m.flags, m.body, rv::MOST) else {
                    panic!("the harness: an APPEND Node sent does not read");
                };
                if let (Kind::Heartbeat, Some(c)) = (a.fields.kind, a.fields.context) {
                    let g = a.fields.head.group;
                    self.beats.insert((g.resource, g.group), c.to_vec());
                }
            }
        }
        for (link, _) in &out.closed {
            self.links.retain(|_, l| l.0 != *link);
        }
        let commits: Vec<(Key, u64)> = node.copies().map(|(k, v)| (k, v.commit)).collect();
        let committed = |p: &(Key, u64, Vec<u8>)| commits.iter().any(|c| c.0 == p.0 && c.1 >= p.1);
        let (done, left): (Vec<_>, Vec<_>) = self.pending.drain(..).partition(committed);
        self.pending = left;
        done.into_iter().map(|p| (p.0, p.2)).collect()
    }

    /// The batches of `key` that wait to be committed.
    pub fn pending(&self, key: Key) -> impl Iterator<Item = &(Key, u64, Vec<u8>)> {
        self.pending.iter().filter(move |p| p.0 == key)
    }

    /// The member link the harness brought up for `member`, if one is up:
    /// a row's own link for that member closes it, as a newer link closes
    /// an older, and the row does not see that close.
    pub fn harness_link(&self, member: [u8; 16]) -> Option<u32> {
        let n = self.number(member)?;
        self.links.get(&n).filter(|l| l.1).map(|l| l.0)
    }

    /// A row's member link `link` came up for `member`: the harness sends
    /// that server's messages on it.
    pub fn linked(&mut self, member: [u8; 16], link: u32) {
        if let Some(n) = self.number(member) {
            self.links.insert(n, (link, false));
        }
    }

    /// A row's link `link` went down.
    pub fn down(&mut self, link: u32) {
        self.links.retain(|_, l| l.0 != link);
    }

    /// A server's number by its member id.
    pub fn number(&self, member: [u8; 16]) -> Option<u32> {
        self.cluster.iter().position(|c| c.0 == member).map(|n| u32::try_from(n).unwrap())
    }

    /// This server's Raft id.
    pub fn me_id(&self) -> u64 {
        self.id(self.me)
    }

    /// Server `n`'s Raft id.
    pub fn id(&self, n: u32) -> u64 {
        self.cluster[usize::try_from(n).unwrap()].1
    }

    /// The peer whose messages a row's facts are written as: the first
    /// server of the cluster that is not this one.
    pub fn helper(&self) -> u32 {
        (0..).find(|&n| n != self.me).unwrap()
    }

    /// The last row handed out, 0 for none.
    pub fn last_chain(&self) -> u64 {
        self.journal.keys().next_back().copied().unwrap_or(0)
    }

    /// The entries of `key` the journal holds after its cut rows, each its
    /// term and batch.
    pub fn entries(&self, key: Key) -> BTreeMap<u64, (u64, Vec<u8>)> {
        let mut held = BTreeMap::new();
        for r in self.journal.values().filter(|r| (r.group.resource, r.group.group) == key) {
            match &r.body {
                RowBody::Cut { from } => held.retain(|i, _| i < from),
                RowBody::Entry { index, term, batch } => {
                    held.insert(*index, (*term, batch.clone()));
                }
                RowBody::Member { index, term, .. } => {
                    held.insert(*index, (*term, Vec::new()));
                }
                RowBody::Hard { .. } => {}
            }
        }
        held
    }

    /// The last entry of `key` the journal holds, its index and term;
    /// `(0, 0)` for none.
    pub fn last(&self, key: Key) -> (u64, u64) {
        self.entries(key).iter().next_back().map_or((0, 0), |(i, (t, _))| (*i, *t))
    }

    /// A read index's context: the life's tag, then the point.
    pub fn context(&self, point: u64) -> Vec<u8> {
        let mut c = self.life.to_vec();
        c.extend_from_slice(&point.to_le_bytes());
        c
    }
}

/// A test's Node, driven by the harness. A row's own steps go through
/// [`Raft::input`], which steps Node and hands the harness what it saw.
pub trait Raft {
    /// The Node.
    fn node(&self) -> &Node;
    /// The last step's effects.
    fn out(&self) -> &NodeOut;
    /// The harness's state.
    fn peers(&mut self) -> &mut Peers;
    /// Steps Node on `input`, then [`Peers::saw`] on its effects.
    fn input(&mut self, input: NodeIn<'_>);

    /// A tick at `ms` on the steady clock; the wall clock is 1,700,000,000
    /// seconds and `ms`.
    fn tick(&mut self, ms: u64) {
        self.input(NodeIn::Tick { steady_ns: ms * 1_000_000, wall_ms: 1_700_000_000_000 + ms });
    }

    /// A copy as its Raft and Node know it.
    fn view(&mut self, key: Key) -> CopyView {
        self.node().copies().find(|(k, _)| *k == key).map(|(_, v)| v).expect("the harness: a copy of the group")
    }

    /// The durable mark at the last row handed out, if any is past it.
    fn durable(&mut self) {
        let last = self.peers().last_chain();
        if last > self.peers().marked {
            self.peers().marked = last;
            self.input(NodeIn::Durable { chain: last });
        }
    }

    /// The oldest looks asked passed: the last mark once more.
    fn looked(&mut self) {
        let chain = self.peers().marked;
        self.input(NodeIn::Durable { chain });
    }

    /// A frame of `messages` from server `from`, on its member link; the
    /// harness brings one up first when none is.
    fn by_peer(&mut self, from: u32, messages: &[u8]) {
        self.by_peer_closing(from, messages);
        assert_eq!(self.out().closed, [], "the harness: a peer's frame closed a link");
    }

    /// The same, where the step may close a client's link (an apply that
    /// takes a link past its queue cap): it gives the links closed.
    fn by_peer_closing(&mut self, from: u32, messages: &[u8]) -> Vec<(u32, u8)> {
        let link = match self.peers().links.get(&from) {
            Some(l) => l.0,
            None => {
                let (project, member) =
                    (self.peers().project.clone(), self.peers().cluster[usize::try_from(from).unwrap()].0);
                let link = LINK + from;
                self.input(NodeIn::LinkUp { link, hello: &hello_to(&project, 1, Role::Member, member) });
                assert_eq!(self.out().closed, [], "the harness: its member link closed a link");
                self.peers().links.insert(from, (link, true));
                link
            }
        };
        self.input(NodeIn::Frame { link, bytes: &framed(messages) });
        self.out().closed.clone()
    }

    /// This copy of `key` leads in `term`, the term after its own, its own
    /// empty entry committed and applied.
    fn elect(&mut self, key: Key, term: u64) {
        self.stand(key, term);
        self.ack(key);
    }

    /// This copy of `key` wins `term`, the term after its own, and nothing
    /// it holds is committed by that yet.
    fn stand(&mut self, key: Key, term: u64) {
        let v = self.view(key);
        assert!(!v.leads && v.term + 1 == term, "the harness: a gain in term {term} of a copy at {v:?}");
        let p = self.peers().helper();
        let (from, me) = (self.peers().id(p), self.peers().me_id());
        self.by_peer(p, &timeout_now(key, from, me, v.term));
        self.durable();
        self.by_peer(p, &voted(key, from, me, term));
        assert!(self.view(key).leads, "the harness: the copy does not lead");
    }

    /// This copy leads group `g` of `name` in the term after its own.
    fn gain(&mut self, name: &str, g: u16) {
        let key = key_of(name, g);
        let term = self.view(key).term + 1;
        self.elect(key, term);
    }

    /// Commits and applies each batch appended for group `g` of `name`,
    /// and any it seals meanwhile, as its leader.
    fn commit(&mut self, name: &str, g: u16) {
        let key = key_of(name, g);
        while self.peers().pending(key).next().is_some() {
            let before = self.peers().pending.len();
            self.ack(key);
            assert!(self.peers().pending.len() < before, "a commit of {name}'s group {g} commits nothing");
        }
    }

    /// Every row handed out marked durable, then the helper's `APPENDED`
    /// up to the last entry of `key`: on a copy that leads, every entry
    /// commits and Node applies it, in this last step.
    fn ack(&mut self, key: Key) {
        self.durable();
        let p = self.peers().helper();
        let (from, me) = (self.peers().id(p), self.peers().me_id());
        let (index, _) = self.peers().last(key);
        let term = self.view(key).term;
        self.by_peer(p, &appended(key, (from, me, term), index, Kind::Entries, None));
    }

    /// The same, where the apply may close a client's link: it gives the
    /// links closed.
    fn ack_closing(&mut self, key: Key) -> Vec<(u32, u8)> {
        self.durable();
        let p = self.peers().helper();
        let (from, me) = (self.peers().id(p), self.peers().me_id());
        let (index, _) = self.peers().last(key);
        let term = self.view(key).term;
        self.by_peer_closing(p, &appended(key, (from, me, term), index, Kind::Entries, None))
    }

    /// Server `leader`'s heartbeat in `term`, committing nothing: the copy
    /// of `key` follows it, the leader known.
    fn heartbeat(&mut self, key: Key, term: u64, leader: u32) {
        let (from, me) = (self.peers().id(leader), self.peers().me_id());
        self.by_peer(leader, &append(key, (from, me, term), (0, 0), 0, Kind::Heartbeat, None, &[]));
    }

    /// As a follower of `leader` in the copy's term: `batches` appended
    /// after the copy's last entry (an empty one Raft's own entry),
    /// committed when `commit`, then the durable mark, at which Node
    /// applies what is committed.
    fn feed(&mut self, key: Key, leader: u32, batches: &[&[u8]], commit: bool) {
        let (from, me) = (self.peers().id(leader), self.peers().me_id());
        let term = self.view(key).term;
        let prev = self.peers().last(key);
        let entries: Vec<(u64, Option<&[u8]>)> =
            batches.iter().map(|b| (term, (!b.is_empty()).then_some(*b))).collect();
        let to = if commit { prev.0 + u64::try_from(batches.len()).unwrap() } else { self.view(key).commit };
        self.by_peer(leader, &append(key, (from, me, term), (prev.1, prev.0), to, Kind::Entries, None, &entries));
        self.durable();
    }

    /// The helper's `VOTE` for a transfer in `term`, past the copy's: the
    /// copy of `key` steps down, if it led, knows no leader, and votes.
    fn vote_in(&mut self, key: Key, term: u64) {
        let p = self.peers().helper();
        let (from, me) = (self.peers().id(p), self.peers().me_id());
        let (index, last) = self.peers().last(key);
        self.by_peer(p, &vote(key, from, me, term, (last, index), true));
    }

    /// The same in the term after the copy's.
    fn unseat(&mut self, key: Key) {
        let term = self.view(key).term + 1;
        self.vote_in(key, term);
    }

    /// The helper leads in the copy's term: its own empty entry, right
    /// after the copy's commit, cuts every entry the copy holds past it,
    /// as a new leader's log drops a batch its last leader did not
    /// commit; then the durable mark.
    fn supplant(&mut self, key: Key) {
        let p = self.peers().helper();
        let (from, me) = (self.peers().id(p), self.peers().me_id());
        let v = self.view(key);
        let at = self.peers().entries(key).get(&v.commit).map_or(0, |e| e.0);
        self.by_peer(
            p,
            &append(key, (from, me, v.term), (at, v.commit), v.commit, Kind::Entries, None, &[(v.term, None)]),
        );
        self.durable();
    }
}
