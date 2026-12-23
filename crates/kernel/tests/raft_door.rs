//! The raft-door table (spec/SHELL.md 5.3, as built at H4b): Node under
//! `Inside`, its own Raft copies in etcd's async storage writes.
//!
//! Each row is a short run of inputs to one `Inside` Node, its peers'
//! messages written by hand, and the frames, rows and answers wanted
//! (2.6): a storage append hands its rows out and holds its answers until
//! the durable mark reaches the last row needing a flush, one with no rows
//! of its own too; a hard state that moves only the commit index marks no
//! flush; the leader counts its own vote and its own entry only once their
//! flush has landed. Then the reads of a member's Raft verb: where it is
//! taken, where it closes the link, and `links.7`'s bound, read through
//! Node from the golden files at 2^62. Last, three `Inside` Nodes elect a
//! leader and answer a client's write once a majority holds it.

#[allow(dead_code)]
mod common;

extern crate alloc;

use alloc::collections::{BTreeMap, VecDeque};
use std::fs;
use std::path::Path;

use kernel::{
    resource_id, Consensus, Dials, LineCall, Node, NodeIn, NodeOpts, NodeOut, Restore, Row, RowBody, Tape, BAD_SHAPE,
};
use wire::answer::{Member, DONE};
use wire::ask::{begin_ask, put_ask_write, AskHead, AskKind, NO_PATH};
use wire::change::{Step, Type};
use wire::frame::{self, end_message, ANSWER};
use wire::link::{put_hello, Hello, Role};
use wire::raft::{self as rv, AppendHead, Appended, Head, Kind, Raft, Vote, Voted};
use wire::tape::{Group, Header};
use wire::value::{put_value, Value};
use wire::{Keys, Refused};

/// Set in a copy of this test binary to the rule id the copy switches off.
#[cfg(feature = "switch")]
const OFF: &str = "KERNEL_RAFT_DOOR_TEST_OFF";

/// This server, number 0, and its two peers, numbers 1 and 2.
const ME: [u8; 16] = [1; 16];
const PEER: [u8; 16] = [9; 16];
const OTHER: [u8; 16] = [8; 16];

/// Their peer ids, which are their Raft ids.
const ME_ID: u64 = 30;
const PEER_ID: u64 = 10;
const OTHER_ID: u64 = 20;

const MEMBERS: [Member<'static>; 3] = [
    Member { peer: ME_ID, id: ME, address: "me:1" },
    Member { peer: PEER_ID, id: PEER, address: "peer:2" },
    Member { peer: OTHER_ID, id: OTHER, address: "other:3" },
];

/// The links to `PEER` and `OTHER`.
const TO_PEER: u32 = 2;
const TO_OTHER: u32 = 3;

const NAME: &str = "orders";

fn id() -> [u8; 16] {
    resource_id("shop", NAME)
}

fn g0() -> Group {
    Group { resource: id(), group: 0 }
}

/// The shell's dials, with a Raft tick of 1 ms, as a test world's.
fn dials() -> Dials {
    Dials { tick_ms: 1, ..Dials::default() }
}

fn opts<'a>(member: [u8; 16], members: &'a [Member<'a>], consensus: Consensus) -> NodeOpts<'a> {
    NodeOpts {
        project: "shop",
        member,
        seed: [7; 16],
        index_key: kernel::index::Key::FIXED,
        members,
        dials: flow::Dials::default(),
        fresh_ms: 20,
        session_ms: 1_500,
        election_ms: 10,
        consensus,
        threads: kernel::Threads::One,
    }
}

/// Every rule on, then, in a copy of this binary, the one its caller names
/// off.
fn start() {
    common::arm();
    #[cfg(feature = "switch")]
    if let Some(id) = std::env::var_os(OFF) {
        rule::switch_off(id.to_str().unwrap());
    }
}

/// Runs `test` in a copy of this binary with `id` switched off: it must
/// fail.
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

/// A `HELLO` body.
fn hello(role: Role, member: [u8; 16]) -> Vec<u8> {
    let mut m = Vec::new();
    put_hello(&mut m, &Hello { project: "shop", version: 1, lowest: 1, role, member, nonce: [5; 16] }).unwrap();
    m[6..].to_vec()
}

/// One whole frame holding `messages`.
fn framed(messages: &[u8]) -> Vec<u8> {
    let mut f = Vec::new();
    frame::begin(&mut f);
    f.extend_from_slice(messages);
    frame::seal(&mut f, 1, &[]).unwrap();
    f
}

/// A Raft verb Node sent, or another verb, owned for the tables.
#[derive(Clone, Debug, PartialEq, Eq)]
enum V {
    Vote {
        from: u64,
        to: u64,
        term: u64,
        last: (u64, u64),
        pre: bool,
    },
    Voted {
        from: u64,
        to: u64,
        term: u64,
        pre: bool,
        refused: bool,
    },
    Append {
        from: u64,
        to: u64,
        term: u64,
        prev: (u64, u64),
        commit: u64,
        kind: Kind,
        entries: Vec<(u64, u64)>,
    },
    Appended {
        from: u64,
        to: u64,
        term: u64,
        index: u64,
        kind: Kind,
        refused: bool,
    },
    TimeoutNow {
        from: u64,
        to: u64,
        term: u64,
    },
    /// Another verb, by its byte.
    Other(u8),
}

/// A message to group 0 from `from` to `to` in `term`.
fn head(from: u64, to: u64, term: u64) -> Head {
    head_in(0, from, to, term)
}

/// A message to group `g` from `from` to `to` in `term`.
fn head_in(g: u16, from: u64, to: u64, term: u64) -> Head {
    Head { group: Group { resource: id(), group: g }, from, to, term }
}

fn vote(from: u64, to: u64, term: u64, last: (u64, u64), pre: bool) -> Vec<u8> {
    vote_in(0, from, to, term, last, pre)
}

fn vote_in(g: u16, from: u64, to: u64, term: u64, last: (u64, u64), pre: bool) -> Vec<u8> {
    let mut m = Vec::new();
    let v = Vote { head: head_in(g, from, to, term), last_term: last.0, last_index: last.1, pre, transfer: false };
    rv::put_vote(&mut m, &v).unwrap();
    m
}

fn voted(from: u64, to: u64, term: u64, pre: bool) -> Vec<u8> {
    let mut m = Vec::new();
    rv::put_voted(&mut m, &Voted { head: head(from, to, term), pre, refused: false }).unwrap();
    m
}

/// An `APPEND` of `kind` with Raft's own empty entries at `terms`.
fn append(from: u64, to: u64, term: u64, prev: (u64, u64), commit: u64, kind: Kind, terms: &[u64]) -> Vec<u8> {
    append_in(0, (from, to, term), prev, commit, kind, terms)
}

/// [`append`] to group `g`.
fn append_in(
    g: u16,
    (from, to, term): (u64, u64, u64),
    prev: (u64, u64),
    commit: u64,
    kind: Kind,
    terms: &[u64],
) -> Vec<u8> {
    let mut m = Vec::new();
    let head = head_in(g, from, to, term);
    let a = AppendHead { head, prev_term: prev.0, prev_index: prev.1, commit, kind, context: None };
    let at = rv::begin_append(&mut m, &a, u64::try_from(terms.len()).unwrap());
    for &t in terms {
        rv::put_entry(&mut m, t, None);
    }
    rv::end_append(&mut m, at, &a).unwrap();
    m
}

fn appended(from: u64, to: u64, term: u64, index: u64) -> Vec<u8> {
    let mut m = Vec::new();
    let a = Appended {
        head: head(from, to, term),
        index,
        hint_index: 0,
        hint_term: 0,
        kind: Kind::Entries,
        refused: false,
        context: None,
    };
    rv::put_appended(&mut m, &a).unwrap();
    m
}

/// A Node, its tape and its effects.
struct T {
    node: Node,
    tape: Tape,
    out: NodeOut,
    /// Every row Node handed out, by its chain number: the journal.
    journal: BTreeMap<u64, Row>,
}

impl T {
    /// This server under `consensus`, `NAME` open, its two peers' member
    /// links up.
    fn new(consensus: Consensus) -> T {
        start();
        let mut t = T {
            node: Node::new(&opts(ME, &MEMBERS, consensus)),
            tape: Tape::new(&Header { epoch: 1, member: ME }, 1),
            out: NodeOut::default(),
            journal: BTreeMap::new(),
        };
        t.step(NodeIn::Line(LineCall::Open { name: NAME, options: &[8, 0] }));
        assert_eq!(t.out.line, 1);
        assert_eq!(t.up(TO_PEER, Role::Member, PEER), []);
        assert_eq!(t.up(TO_OTHER, Role::Member, OTHER), []);
        t
    }

    fn inside() -> T {
        T::new(Consensus::Inside(dials()))
    }

    /// Under `Inside` with `dials`, this server elected leader of group 0
    /// in term 1 by its peer's hand-written votes, its own entry at index 1
    /// handed out as row 2 and its flush not landed; the last tick at the
    /// steady time it gives.
    fn leader(dials: Dials) -> (T, u64) {
        let mut t = T::new(Consensus::Inside(dials));
        let mut ms = 0;
        while t.tick(ms).is_empty() {
            ms += dials.tick_ms;
            assert!(ms < 40 * dials.tick_ms, "no pre-vote in 40 ticks");
        }
        t.heard(TO_PEER, &voted(PEER_ID, ME_ID, 1, true));
        t.heard(TO_PEER, &voted(PEER_ID, ME_ID, 1, false));
        t.durable(1);
        assert_eq!(t.rows(), (vec![entry(2, 1, 1)], true));
        (t, ms)
    }

    fn step(&mut self, i: NodeIn<'_>) {
        self.node.step(i, &mut self.tape, &mut self.out);
        for r in &self.out.rows {
            self.journal.insert(r.chain, r.clone());
        }
    }

    /// The journal's entries of `group`, as it holds them after its cut
    /// rows, each with its row's chain number.
    fn entries(&self, group: &Group) -> BTreeMap<u64, (u64, Vec<u8>, u64)> {
        let mut held = BTreeMap::new();
        for r in self.journal.values().filter(|r| r.group == *group) {
            match &r.body {
                RowBody::Cut { from } => held.retain(|i, _| i < from),
                RowBody::Entry { index, term, batch } => {
                    held.insert(*index, (*term, batch.clone(), r.chain));
                }
                RowBody::Hard { .. } => {}
            }
        }
        held
    }

    /// The journal reader's answer to read-back `b`, at most `most`
    /// entries: the top part, ending at its last.
    fn answer(&mut self, b: &kernel::Back, most: usize) {
        let held: Vec<(u64, u64, Vec<u8>, u64)> = self
            .entries(&b.group)
            .range(b.first..=b.last)
            .map(|(i, (term, batch, chain))| (*i, *term, batch.clone(), *chain))
            .collect();
        let held = &held[held.len().saturating_sub(most)..];
        let entries: Vec<kernel::Entry<'_>> =
            held.iter().map(|h| kernel::Entry { index: h.0, term: h.1, data: &h.2 }).collect();
        let chains: Vec<u64> = held.iter().map(|h| h.3).collect();
        self.step(NodeIn::Back { group: b.group, first: held[0].0, entries: &entries, chains: &chains });
    }

    /// A link comes up; the links closed.
    fn up(&mut self, link: u32, role: Role, member: [u8; 16]) -> Vec<(u32, u8)> {
        let h = hello(role, member);
        self.step(NodeIn::LinkUp { link, hello: &h });
        self.out.closed.clone()
    }

    /// One frame of `messages` on `link`; the links closed.
    fn frame(&mut self, link: u32, messages: &[u8]) -> Vec<(u32, u8)> {
        self.step(NodeIn::Frame { link, bytes: &framed(messages) });
        self.out.closed.clone()
    }

    /// One frame of `messages` from a member, which closes nothing; what
    /// Node sent.
    fn heard(&mut self, link: u32, messages: &[u8]) -> Vec<(u32, V)> {
        assert_eq!(self.frame(link, messages), []);
        self.sent()
    }

    fn tick(&mut self, ms: u64) -> Vec<(u32, V)> {
        self.step(NodeIn::Tick { steady_ns: ms * 1_000_000, wall_ms: 1_700_000_000_000 + ms });
        self.sent()
    }

    fn durable(&mut self, chain: u64) -> Vec<(u32, V)> {
        self.step(NodeIn::Durable { chain });
        self.sent()
    }

    /// The last step's rows, and whether one needs a flush.
    fn rows(&self) -> (Vec<Row>, bool) {
        (self.out.rows.clone(), self.out.flush)
    }

    /// The last step's frames, each message read.
    fn sent(&self) -> Vec<(u32, V)> {
        sent(&self.out)
    }
}

/// A step's frames, each message read.
fn sent(out: &NodeOut) -> Vec<(u32, V)> {
    let mut v = Vec::new();
    for (link, f) in &out.frames {
        let read = frame::read(f, frame::CAP).unwrap();
        for m in read.messages() {
            v.push((*link, verb(m.verb, m.flags, m.body)));
        }
    }
    v
}

/// One message, read.
fn verb(verb: u8, flags: u8, body: &[u8]) -> V {
    if !rv::is_raft(verb) {
        return V::Other(verb);
    }
    let r = rv::read(verb, flags, body, rv::MOST).unwrap();
    let h = *r.head();
    assert_eq!(h.group.resource, id());
    match r {
        Raft::Vote(x) => {
            V::Vote { from: h.from, to: h.to, term: h.term, last: (x.last_term, x.last_index), pre: x.pre }
        }
        Raft::Voted(x) => V::Voted { from: h.from, to: h.to, term: h.term, pre: x.pre, refused: x.refused },
        Raft::Append(x) => V::Append {
            from: h.from,
            to: h.to,
            term: h.term,
            prev: (x.fields.prev_term, x.fields.prev_index),
            commit: x.fields.commit,
            kind: x.fields.kind,
            entries: x.entries().map(|e| (e.index, e.term)).collect(),
        },
        Raft::Appended(x) => {
            V::Appended { from: h.from, to: h.to, term: h.term, index: x.index, kind: x.kind, refused: x.refused }
        }
        Raft::TimeoutNow(_) => V::TimeoutNow { from: h.from, to: h.to, term: h.term },
    }
}

fn hard(chain: u64, term: u64, vote: u64, commit: u64) -> Row {
    Row { chain, group: g0(), body: RowBody::Hard { term, vote, commit } }
}

fn entry(chain: u64, index: u64, term: u64) -> Row {
    Row { chain, group: g0(), body: RowBody::Entry { index, term, batch: Vec::new() } }
}

// D1-D4: a follower's storage appends.

/// D1: a vote asked by a peer is a hard state, one row that needs a flush;
/// the `VOTED` waits for the durable mark to reach it.
#[test]
fn d1_a_vote_s_hard_state_is_a_row_and_its_answer_waits_for_the_mark() {
    let mut t = T::inside();
    assert_eq!(t.heard(TO_PEER, &vote(PEER_ID, ME_ID, 1, (0, 0), false)), []);
    assert_eq!(t.rows(), (vec![hard(1, 1, PEER_ID, 0)], true));
    // A mark below the row lets nothing go.
    assert_eq!(t.durable(0), []);
    let voted = V::Voted { from: ME_ID, to: PEER_ID, term: 1, pre: false, refused: false };
    assert_eq!(t.durable(1), [(TO_PEER, voted)]);
    assert_eq!(t.rows(), (vec![], false));
}

/// D2: entries are rows, one an entry; a storage append with no rows of
/// its own, an answer about an entry this copy holds, waits behind the
/// last row needing a flush handed out before it; each answer goes when
/// the mark reaches its own.
#[test]
fn d2_a_storage_append_with_only_answers_waits_for_the_rows_before_it() {
    let mut t = T::inside();
    assert_eq!(t.heard(TO_PEER, &vote(PEER_ID, ME_ID, 1, (0, 0), false)), []);
    let one = append(PEER_ID, ME_ID, 1, (0, 0), 0, Kind::Entries, &[1]);
    assert_eq!(t.heard(TO_PEER, &one), []);
    assert_eq!(t.rows(), (vec![entry(2, 1, 1)], true));
    // The same again: nothing to write, and its answer waits all the same.
    assert_eq!(t.heard(TO_PEER, &one), []);
    assert_eq!(t.rows(), (vec![], false));
    let voted = V::Voted { from: ME_ID, to: PEER_ID, term: 1, pre: false, refused: false };
    assert_eq!(t.durable(1), [(TO_PEER, voted)]);
    let ok = V::Appended { from: ME_ID, to: PEER_ID, term: 1, index: 1, kind: Kind::Entries, refused: false };
    assert_eq!(t.durable(2), [(TO_PEER, ok.clone()), (TO_PEER, ok)]);
}

/// D3: a hard state that moves only the commit index is a row that needs
/// no flush; the entry it commits is applied, from the storage apply.
#[test]
fn d3_a_commit_only_hard_state_marks_no_flush() {
    let mut t = T::inside();
    t.heard(TO_PEER, &vote(PEER_ID, ME_ID, 1, (0, 0), false));
    t.heard(TO_PEER, &append(PEER_ID, ME_ID, 1, (0, 0), 0, Kind::Entries, &[1]));
    t.durable(2);
    assert_eq!(t.node.group(1, 0).unwrap().0.applied(), 0);
    let beat = append(PEER_ID, ME_ID, 1, (0, 0), 1, Kind::Heartbeat, &[]);
    let answer = V::Appended { from: ME_ID, to: PEER_ID, term: 1, index: 0, kind: Kind::Heartbeat, refused: false };
    // A heartbeat's answer is not held: it says nothing of the disk.
    assert_eq!(t.heard(TO_PEER, &beat), [(TO_PEER, answer)]);
    assert_eq!(t.rows(), (vec![hard(3, 1, PEER_ID, 1)], false));
    assert_eq!(t.node.group(1, 0).unwrap().0.applied(), 1);
}

/// HT4's second fix round, item 5 (c) (spec/SHELL.md 2.15): Node counts
/// each entry it applies, of every group it holds, a view for a server's
/// meter, which before followed one resource's applied indexes alone.
#[test]
fn node_entries_counts_every_group_s_entries() {
    let mut t = T::inside();
    assert_eq!(t.node.entries(), 0);
    for (g, terms) in [(0u16, &[1u64, 1, 1][..]), (1, &[1, 1][..])] {
        t.heard(TO_PEER, &vote_in(g, PEER_ID, ME_ID, 1, (0, 0), false));
        t.heard(TO_PEER, &append_in(g, (PEER_ID, ME_ID, 1), (0, 0), 0, Kind::Entries, terms));
        let last = *t.journal.keys().last().unwrap();
        t.durable(last);
        let n = u64::try_from(terms.len()).unwrap();
        t.heard(TO_PEER, &append_in(g, (PEER_ID, ME_ID, 1), (1, n), n, Kind::Heartbeat, &[]));
    }
    assert_eq!(t.node.group(1, 0).unwrap().0.applied(), 3);
    assert_eq!(t.node.group(1, 1).unwrap().0.applied(), 2);
    assert_eq!(t.node.entries(), 5, "every group's entries");
}

/// D4: the durable mark arriving before the rows it names is the
/// caller's fault, as is a mark that falls.
#[test]
#[should_panic(expected = "past the last row handed out")]
fn d4_a_mark_past_the_rows_handed_out_is_the_caller_s_fault() {
    let mut t = T::inside();
    t.heard(TO_PEER, &vote(PEER_ID, ME_ID, 1, (0, 0), false));
    t.durable(2);
}

#[test]
#[should_panic(expected = "below the last")]
fn d4_a_mark_that_falls_is_the_caller_s_fault() {
    let mut t = T::inside();
    t.heard(TO_PEER, &vote(PEER_ID, ME_ID, 1, (0, 0), false));
    t.durable(1);
    t.durable(0);
}

/// D4: a mark that came before a storage append covers it: its answers go
/// at once, in the same step.
#[test]
fn d4_a_mark_that_came_first_lets_a_later_append_s_answers_go_at_once() {
    let mut t = T::inside();
    t.heard(TO_PEER, &vote(PEER_ID, ME_ID, 1, (0, 0), false));
    t.durable(1);
    let one = append(PEER_ID, ME_ID, 1, (0, 0), 0, Kind::Entries, &[1]);
    t.heard(TO_PEER, &one);
    t.durable(2);
    let ok = V::Appended { from: ME_ID, to: PEER_ID, term: 1, index: 1, kind: Kind::Entries, refused: false };
    assert_eq!(t.heard(TO_PEER, &one), [(TO_PEER, ok)]);
}

// D5: a candidate's own vote and a leader's own entry.

/// Ticks from `from` ms on until Node sends something: what.
fn until_sent(t: &mut T, from: u64) -> Vec<(u32, V)> {
    for ms in from..from + 40 {
        let s = t.tick(ms);
        if !s.is_empty() {
            return s;
        }
    }
    panic!("Node sent nothing in 40 ticks");
}

/// D5: a pre-vote, then a vote whose hard state needs a flush; the
/// candidate counts its own vote only once the mark reaches that row, and
/// the leader its own entry only once the mark reaches the entry's.
#[test]
fn d5_a_leader_counts_its_own_vote_and_entry_only_once_flushed() {
    let mut t = T::inside();
    t.tick(0);
    let s = until_sent(&mut t, 1);
    let pre = |to| V::Vote { from: ME_ID, to, term: 1, last: (0, 0), pre: true };
    assert_eq!(s, [(TO_PEER, pre(PEER_ID)), (TO_OTHER, pre(OTHER_ID))]);
    // The pre-vote's own answer needs no row.
    assert_eq!(t.rows(), (vec![], false));
    let real = |to| V::Vote { from: ME_ID, to, term: 1, last: (0, 0), pre: false };
    assert_eq!(
        t.heard(TO_PEER, &voted(PEER_ID, ME_ID, 1, true)),
        [(TO_PEER, real(PEER_ID)), (TO_OTHER, real(OTHER_ID))]
    );
    assert_eq!(t.rows(), (vec![hard(1, 1, ME_ID, 0)], true));
    // One vote of three: its own waits for the flush.
    assert_eq!(t.heard(TO_PEER, &voted(PEER_ID, ME_ID, 1, false)), []);
    let first = |to| V::Append {
        from: ME_ID,
        to,
        term: 1,
        prev: (0, 0),
        commit: 0,
        kind: Kind::Entries,
        entries: vec![(1, 1)],
    };
    assert_eq!(t.durable(1), [(TO_PEER, first(PEER_ID)), (TO_OTHER, first(OTHER_ID))]);
    assert_eq!(t.rows(), (vec![entry(2, 1, 1)], true));
    // The peer holds the entry, but the leader's own copy is not on disk.
    assert_eq!(t.heard(TO_PEER, &appended(PEER_ID, ME_ID, 1, 1)), []);
    assert_eq!(t.rows(), (vec![], false));
    assert_eq!(t.node.group(1, 0).unwrap().0.applied(), 0);
    t.durable(2);
    assert_eq!(t.rows(), (vec![hard(3, 1, ME_ID, 1)], false));
    assert_eq!(t.node.group(1, 0).unwrap().0.applied(), 1);
}

// D6-D8: where a member's Raft verb is read.

/// D6: on a client link a Raft verb closes its link, as in 1a. (Its
/// `Outside` half, a member's verb closing its link there too, went with
/// `Outside` at H4c's step 4.)
#[test]
fn d6_a_raft_verb_from_a_client_closes_the_link() {
    let v = vote(PEER_ID, ME_ID, 1, (0, 0), false);
    let mut t = T::inside();
    assert_eq!(t.up(7, Role::Client, [0; 16]), []);
    assert_eq!(t.frame(7, &v), [(7, BAD_SHAPE)]);
}

/// D7: a verb whose sender is not the link's member, or whose receiver is
/// not this server, closes the link as a bad message does.
#[test]
fn d7_a_verb_naming_another_sender_or_receiver_closes_the_link() {
    let mut t = T::inside();
    assert_eq!(t.frame(TO_PEER, &vote(OTHER_ID, ME_ID, 1, (0, 0), false)), [(TO_PEER, BAD_SHAPE)]);
    let mut t = T::inside();
    assert_eq!(t.frame(TO_PEER, &vote(PEER_ID, OTHER_ID, 1, (0, 0), false)), [(TO_PEER, BAD_SHAPE)]);
    assert_eq!(t.rows(), (vec![], false));
}

/// D8: a verb for a resource not open here, or for a group past 1, is
/// dropped: a peer may open a resource first.
#[test]
fn d8_a_verb_for_a_group_not_here_is_dropped() {
    let mut t = T::inside();
    let mut other = Vec::new();
    let h =
        Head { group: Group { resource: resource_id("shop", "carts"), group: 0 }, from: PEER_ID, to: ME_ID, term: 1 };
    rv::put_vote(&mut other, &Vote { head: h, last_term: 0, last_index: 0, pre: false, transfer: false }).unwrap();
    assert_eq!(t.heard(TO_PEER, &other), []);
    let mut past = Vec::new();
    let h = Head { group: Group { resource: id(), group: 2 }, from: PEER_ID, to: ME_ID, term: 1 };
    rv::put_vote(&mut past, &Vote { head: h, last_term: 0, last_index: 0, pre: false, transfer: false }).unwrap();
    assert_eq!(t.heard(TO_PEER, &past), []);
    assert_eq!(t.rows(), (vec![], false));
}

// D9: `links.7`.

/// A golden file's meaning line and bytes.
fn golden(name: &str) -> (String, Vec<u8>) {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../wire/golden");
    let text = fs::read_to_string(dir.join(format!("{name}.txt"))).unwrap();
    let meaning = text.lines().next().unwrap().to_string();
    let bytes = text
        .lines()
        .skip(1)
        .flat_map(|l| l.split('#').next().unwrap().split_whitespace().map(|t| u8::from_str_radix(t, 16).unwrap()))
        .collect();
    (meaning, bytes)
}

/// The golden files' sender and receiver, by peer id.
const GOLDEN_FROM: u64 = 0x1d4c_7aa8_0e5f_31b2;
const GOLDEN_TO: u64 = 0x9a3e_0b17_c2d4_6f05;

/// D9 (`links.7`): each golden file with a term or an index at 2^62
/// closes its member link `bad-shape` through Node's read, and never
/// reaches Raft; the same bytes at 2^62 - 1 are taken.
#[test]
fn d9_links_7_a_term_or_an_index_at_2_62_closes_the_link() {
    start();
    let members = [
        Member { peer: GOLDEN_TO, id: ME, address: "me:1" },
        Member { peer: GOLDEN_FROM, id: PEER, address: "peer:2" },
        Member { peer: OTHER_ID, id: OTHER, address: "other:3" },
    ];
    let mut names: Vec<String> = fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("../wire/golden"))
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with("bad-raft-") && n.ends_with("-2-62.txt"))
        .map(|n| n.trim_end_matches(".txt").to_string())
        .collect();
    names.sort();
    assert_eq!(names.len(), 15);
    for name in &names {
        let (meaning, bytes) = golden(name);
        assert!(meaning.contains("RaftTooBig"), "{name}: {meaning}");
        assert_eq!(rv::read(bytes[0], bytes[1], &bytes[6..], rv::MOST).err(), Some(Refused::RaftTooBig), "{name}");
        let mut t = T {
            node: Node::new(&opts(ME, &members, Consensus::Inside(dials()))),
            tape: Tape::new(&Header { epoch: 1, member: ME }, 1),
            out: NodeOut::default(),
            journal: BTreeMap::new(),
        };
        t.step(NodeIn::Line(LineCall::Open { name: NAME, options: &[8, 0] }));
        assert_eq!(t.up(TO_PEER, Role::Member, PEER), []);
        assert_eq!(t.frame(TO_PEER, &bytes), [(TO_PEER, BAD_SHAPE)], "{name}");
        assert_eq!(t.rows(), (vec![], false), "{name}");
    }
}

#[cfg(feature = "switch")]
#[test]
fn d9_links_7_off_bites() {
    bites("links.7", "d9_links_7_a_term_or_an_index_at_2_62_closes_the_link");
}

// D10: three Nodes.

/// Three `Inside` Nodes over member links, each link `n + 1` to server
/// `n`, their frames carried at once and each flush landing at once.
struct Three {
    nodes: Vec<T>,
    /// The frames on their way: to which server, on which of its links.
    wire: VecDeque<(u32, u32, Vec<u8>)>,
    /// Each server's rows, by chain number.
    rows: Vec<BTreeMap<u64, Row>>,
    /// The leader each group's `APPEND`s named last, by server.
    leaders: BTreeMap<u16, u32>,
    /// The frames sent to client links, by server.
    clients: Vec<Vec<(u32, Vec<u8>)>>,
}

const IDS: [[u8; 16]; 3] = [[1; 16], [2; 16], [3; 16]];
const THREE: [Member<'static>; 3] = [
    Member { peer: 1, id: IDS[0], address: "a:1" },
    Member { peer: 2, id: IDS[1], address: "b:2" },
    Member { peer: 3, id: IDS[2], address: "c:3" },
];

/// A client's link, on any server.
const CLIENT: u32 = 100;

impl Three {
    fn new() -> Three {
        start();
        let mut nodes = Vec::new();
        for (n, me) in IDS.iter().enumerate() {
            let seed = [u8::try_from(n).unwrap() + 1; 16];
            let o = NodeOpts { seed, ..opts(*me, &THREE, Consensus::Inside(dials())) };
            nodes.push(T {
                node: Node::new(&o),
                tape: Tape::new(&Header { epoch: 1, member: *me }, 1),
                out: NodeOut::default(),
                journal: BTreeMap::new(),
            });
        }
        let mut c = Three {
            nodes,
            wire: VecDeque::new(),
            rows: vec![BTreeMap::new(); 3],
            leaders: BTreeMap::new(),
            clients: vec![Vec::new(); 3],
        };
        for n in 0..3u32 {
            c.step(n, NodeIn::Line(LineCall::Open { name: NAME, options: &[8, 0] }));
            for m in (0..3u32).filter(|&m| m != n) {
                let h = hello(Role::Member, IDS[m as usize]);
                c.step(n, NodeIn::LinkUp { link: m + 1, hello: &h });
            }
            c.step(n, NodeIn::LinkUp { link: CLIENT, hello: &hello(Role::Client, [0; 16]) });
        }
        c
    }

    /// One step of server `n`, then what it sent carried, and its rows
    /// flushed, until all is quiet.
    fn step(&mut self, n: u32, i: NodeIn<'_>) {
        self.one(n, i);
        while let Some((to, link, f)) = self.wire.pop_front() {
            self.one(to, NodeIn::Frame { link, bytes: &f });
        }
    }

    fn one(&mut self, n: u32, i: NodeIn<'_>) {
        let t = &mut self.nodes[n as usize];
        t.step(i);
        assert_eq!(t.out.closed, [], "server {n} closed a link");
        let last = t.out.rows.last().map(|r| r.chain);
        for r in &t.out.rows {
            assert!(self.rows[n as usize].insert(r.chain, r.clone()).is_none(), "a chain number twice");
        }
        for (link, f) in t.out.frames.clone() {
            if link == CLIENT {
                self.clients[n as usize].push((link, f));
                continue;
            }
            for m in frame::read(&f, frame::CAP).unwrap().messages() {
                if let Ok(Raft::Append(a)) = rv::read(m.verb, m.flags, m.body, rv::MOST) {
                    let h = a.fields.head;
                    if a.fields.kind != Kind::ReadIndex {
                        self.leaders.insert(h.group.group, u32::try_from(h.from - 1).unwrap());
                    }
                }
            }
            self.wire.push_back((link - 1, n + 1, f));
        }
        if let Some(chain) = last {
            self.one(n, NodeIn::Durable { chain });
        }
    }

    /// A tick at `ms` on every server.
    fn tick(&mut self, ms: u64) {
        for n in 0..3 {
            self.step(n, NodeIn::Tick { steady_ns: ms * 1_000_000, wall_ms: 1_700_000_000_000 + ms });
        }
    }
}

/// A partition of group 0.
fn part0() -> String {
    (b'a'..=b'z').map(|c| String::from(char::from(c))).find(|p| wire::slot::slot_of(p.as_bytes(), 4095) < 2048).unwrap()
}

/// A client's write of 1 to `[part0, "r"]`, ask 1, number 1 of stream 5.
fn write() -> Vec<u8> {
    write_n(1)
}

/// The same, ask `n`, number `n`.
fn write_n(n: u64) -> Vec<u8> {
    write_guarded(n, wire::ask::Guard::None)
}

/// The same write under `guard`.
fn write_guarded(n: u64, guard: wire::ask::Guard<'_>) -> Vec<u8> {
    write_row(n, guard, "r")
}

/// The same write on row `row` of partition 0, under `guard`.
fn write_row(n: u64, guard: wire::ask::Guard<'_>, row: &str) -> Vec<u8> {
    let head = AskHead {
        ask: n,
        kind: AskKind::Write,
        resource: id(),
        check: None,
        stream: 5,
        number: n,
        floor: 0,
        copy: 0,
        call_id: n,
        time_left: 1_000,
        before: n - 1,
        stage: 0,
        path: NO_PATH,
        count: 1,
    };
    let mut out = Vec::new();
    let at = begin_ask(&mut out, &head);
    let mut v = Vec::new();
    put_value(&mut v, &Value::Int(1));
    let part = part0();
    let rows = [Step::Text(&part), Step::Text(row)];
    put_ask_write(&mut out, Type::Update, &rows, &[], None, Some(&v), guard);
    end_message(&mut out, at, 0).unwrap();
    wire::ask::ask(out[1], &out[6..], &mut Keys::new()).expect("the write reads strictly");
    out
}

/// D10: three `Inside` Nodes elect a leader of each group by their own
/// timers, and the leader answers a client's write `done` once a majority
/// holds it; every server applies it, at the same index.
#[test]
fn d10_three_nodes_elect_a_leader_and_commit_a_write() {
    let mut c = Three::new();
    let mut ms = 0;
    while !c.leaders.contains_key(&0) {
        c.tick(ms);
        ms += 1;
        assert!(ms < 100, "no leader in 100 ms");
    }
    // A few heartbeats, so every copy has applied the leader's own entry.
    for _ in 0..3 {
        c.tick(ms);
        ms += 1;
    }
    let leader = c.leaders[&0];
    let applied: Vec<u64> = (0..3).map(|n| c.nodes[n].node.group(1, 0).unwrap().0.applied()).collect();
    assert_eq!(applied, [1, 1, 1], "the leader's own entry");
    c.step(leader, NodeIn::Frame { link: CLIENT, bytes: &framed(&write()) });
    let mut done = false;
    for (_, f) in &c.clients[leader as usize] {
        for m in frame::read(f, frame::CAP).unwrap().messages() {
            assert_eq!(m.verb, ANSWER);
            let a = wire::answer::answer(m.flags, m.body, &mut Keys::new()).unwrap();
            done |= a.ask == 1 && a.code == DONE;
        }
    }
    assert!(done, "the write is answered done");
    for _ in 0..3 {
        c.tick(ms);
        ms += 1;
    }
    let applied: Vec<u64> = (0..3).map(|n| c.nodes[n].node.group(1, 0).unwrap().0.applied()).collect();
    assert_eq!(applied, [2, 2, 2], "every server applied the write");
    // Every server's rows hold the write's entry at index 2, its batch.
    for n in 0..3 {
        let batches: Vec<&Row> = c.rows[n]
            .values()
            .filter(|r| matches!(&r.body, RowBody::Entry { index: 2, batch, .. } if !batch.is_empty()))
            .collect();
        assert_eq!(batches.len(), 1, "server {n}");
    }
}

// D11-D13: the transfer, writer time and pings.

/// SHAPES 11.7's `moved`.
const MOVED: u8 = 141;

/// A client's write on client link `link`, as one frame: the answers it
/// got in the same step, each its ask, its code and the server it names.
fn client_write(t: &mut T, link: u32) -> Vec<(u64, u8, Option<String>)> {
    client_write_n(t, link, 1)
}

/// The same, ask and number `n`.
fn client_write_n(t: &mut T, link: u32, n: u64) -> Vec<(u64, u8, Option<String>)> {
    client_write_bytes(t, link, &write_n(n))
}

/// The same, the write's bytes given.
fn client_write_bytes(t: &mut T, link: u32, write: &[u8]) -> Vec<(u64, u8, Option<String>)> {
    assert_eq!(t.frame(link, write), []);
    let mut answers = Vec::new();
    for (l, f) in &t.out.frames {
        if *l != link {
            continue;
        }
        for m in frame::read(f, frame::CAP).unwrap().messages() {
            assert_eq!(m.verb, ANSWER);
            let a = wire::answer::answer(m.flags, m.body, &mut Keys::new()).unwrap();
            answers.push((a.ask, a.code, a.moved_to.map(String::from)));
        }
    }
    answers
}

/// D11 (`raft-leader-transfer.2`, no switch): a copy that gains the test
/// dial's group hands it to the dial's server at once; while the transfer
/// runs, a write is refused `moved`, naming the target, never dropped or
/// held; once the target holds the log, it is told to campaign.
#[test]
fn d11_a_write_during_a_transfer_is_refused_naming_the_target() {
    let (mut t, _) = T::leader(Dials { transfer: Some((0, 1)), ..dials() });
    t.durable(2);
    assert_eq!(t.up(7, Role::Client, [0; 16]), []);
    assert_eq!(client_write(&mut t, 7), [(1, MOVED, Some("peer:2".to_string()))]);
    assert_eq!(t.rows(), (vec![], false), "nothing proposed");
    let s = t.heard(TO_PEER, &appended(PEER_ID, ME_ID, 1, 1));
    assert!(s.contains(&(TO_PEER, V::TimeoutNow { from: ME_ID, to: PEER_ID, term: 1 })), "{s:?}");
    // The dial's every-group form hands group 0 on the same way.
    let (mut t, _) = T::leader(Dials { transfer: Some((Dials::EVERY_GROUP, 1)), ..dials() });
    t.durable(2);
    assert_eq!(t.up(7, Role::Client, [0; 16]), []);
    assert_eq!(client_write(&mut t, 7), [(1, MOVED, Some("peer:2".to_string()))]);
    // A dial naming the other group leaves group 0 here: the write is judged.
    let (mut t, _) = T::leader(Dials { transfer: Some((1, 1)), ..dials() });
    t.durable(2);
    assert_eq!(t.up(7, Role::Client, [0; 16]), []);
    assert_eq!(client_write(&mut t, 7).len(), 0);
    // Without the dial the same write is judged and proposed, not answered.
    let (mut t, _) = T::leader(dials());
    t.durable(2);
    assert_eq!(t.up(7, Role::Client, [0; 16]), []);
    assert_eq!(client_write(&mut t, 7).len(), 0);
    assert_eq!(t.rows().0.len(), 1, "the write's entry");
}

/// The time in the batch of the last step's entry row.
fn batch_time(t: &T) -> u64 {
    let rows: Vec<&Row> =
        t.out.rows.iter().filter(|r| matches!(&r.body, RowBody::Entry { batch, .. } if !batch.is_empty())).collect();
    assert_eq!(rows.len(), 1, "{:?}", t.out.rows);
    let RowBody::Entry { batch, .. } = &rows[0].body else { unreachable!() };
    wire::batch::read(batch, &mut Keys::new()).unwrap().head().time
}

/// A `PING` carrying `clock`.
fn ping(clock: u64) -> Vec<u8> {
    let mut m = Vec::new();
    wire::link::put_ping(&mut m, wire::link::Ping { clock, draining: false, retiring: false }).unwrap();
    m
}

/// The wall clock a test's tick at `ms` gives.
const fn wall(ms: u64) -> u64 {
    1_700_000_000_000 + ms
}

/// D12 (`writer-time.1`, `.2`, no switch): each member's `PING` reading is
/// carried forward by this server's steady clock, and a leader stamps the
/// median of its own clock and the readings; with an even count, the
/// lower of the two in the middle.
#[test]
fn d12_writer_time_is_the_median_of_the_readings_carried_forward() {
    // Three clocks: its own, a peer's 1,000 ms ahead and another's 2,000.
    let (mut t, ms) = T::leader(dials());
    t.durable(2);
    t.heard(TO_PEER, &ping(wall(ms) + 1_000));
    t.heard(TO_OTHER, &ping(wall(ms) + 2_000));
    t.tick(ms + 7);
    assert_eq!(t.up(7, Role::Client, [0; 16]), []);
    client_write(&mut t, 7);
    assert_eq!(batch_time(&t), wall(ms) + 1_007, "the middle one, carried forward by 7 ms");
    // Two clocks: the lower in the middle, its own.
    let (mut t, ms) = T::leader(dials());
    t.durable(2);
    t.heard(TO_PEER, &ping(wall(ms) + 1_000));
    assert_eq!(t.up(7, Role::Client, [0; 16]), []);
    client_write(&mut t, 7);
    assert_eq!(batch_time(&t), wall(ms));
    // A reading behind: the median is the peer's, carried forward.
    let (mut t, ms) = T::leader(dials());
    t.durable(2);
    t.heard(TO_PEER, &ping(wall(ms) - 500));
    t.heard(TO_OTHER, &ping(wall(ms) - 900));
    t.tick(ms + 3);
    assert_eq!(t.up(7, Role::Client, [0; 16]), []);
    client_write(&mut t, 7);
    assert_eq!(batch_time(&t), wall(ms) - 497);
}

/// The steady times at which each member link got a `PING`.
fn pings_of(s: &[(u32, V)], at: u64, pinged: &mut BTreeMap<u32, Vec<u64>>) {
    for (link, v) in s {
        if *v == V::Other(frame::PING) {
            pinged.entry(*link).or_default().push(at);
        }
    }
}

/// D13 (`link-pings.1`): a member link gets a `PING` when nothing went on
/// it for `ping_ms`, and at least one every `ping_most_ms` whatever else
/// went. Raft's tick is set long, so only the peer's heartbeats move.
#[test]
fn d13_link_pings_1_members_ping_when_quiet_and_at_least_once_a_second() {
    let mut t = T::new(Consensus::Inside(Dials { tick_ms: 1 << 40, ..dials() }));
    let mut pinged = BTreeMap::new();
    for ms in (0..=1_300).step_by(50) {
        let s = t.tick(ms);
        pings_of(&s, ms, &mut pinged);
        // From 150 on, the peer leads and beats every 50 ms: its link
        // always has a frame out, the answer.
        if ms >= 150 {
            let s = t.heard(TO_PEER, &append(PEER_ID, ME_ID, 1, (0, 0), 0, Kind::Heartbeat, &[]));
            assert!(s.iter().any(|(l, v)| *l == TO_PEER && matches!(v, V::Appended { .. })), "{s:?}");
        }
    }
    // Quiet at 100; then a frame every 50 ms, so only the longest gap
    // brings one, 1,000 ms after the last.
    assert_eq!(pinged[&TO_PEER], [100, 1_100]);
    assert_eq!(pinged[&TO_OTHER], (1..=13).map(|k| k * 100).collect::<Vec<u64>>());
}

#[cfg(feature = "switch")]
#[test]
fn d13_link_pings_1_off_bites() {
    bites("link-pings.1", "d13_link_pings_1_members_ping_when_quiet_and_at_least_once_a_second");
}

/// D14: a Raft tick is `tick_ms` of the steady clock: at 50 ms a tick, the
/// first pre-vote comes between 10 and 20 ticks after the first `Tick`
/// (the election timeout's draw), so between 500 and 1,000 ms.
#[test]
fn d14_a_raft_tick_is_the_dial_s_length() {
    let mut t = T::new(Consensus::Inside(Dials { tick_ms: 50, ..dials() }));
    let mut first = None;
    for ms in (0..1_200).step_by(10) {
        let s = t.tick(ms);
        if first.is_none() && s.iter().any(|(_, v)| matches!(v, V::Vote { pre: true, .. })) {
            first = Some(ms);
        }
    }
    let first = first.expect("a pre-vote");
    assert!((500..1_000).contains(&first), "the first pre-vote at {first} ms");
}

// D15: the floor and a read-back.

/// An answer to entries, refused: the receiver holds nothing past
/// `hint`, of `hint_term`.
fn refused(from: u64, to: u64, term: u64, index: u64, hint: (u64, u64)) -> Vec<u8> {
    let mut m = Vec::new();
    let a = Appended {
        head: head(from, to, term),
        index,
        hint_index: hint.0,
        hint_term: hint.1,
        kind: Kind::Entries,
        refused: true,
        context: None,
    };
    rv::put_appended(&mut m, &a).unwrap();
    m
}

/// A heartbeat's answer.
fn beat_answer(from: u64, to: u64, term: u64) -> Vec<u8> {
    let mut m = Vec::new();
    let a = Appended {
        head: head(from, to, term),
        index: 0,
        hint_index: 0,
        hint_term: 0,
        kind: Kind::Heartbeat,
        refused: false,
        context: None,
    };
    rv::put_appended(&mut m, &a).unwrap();
    m
}

/// D15: with the memory cap at 0 the floor is the applied index, above a
/// voter that is down. When the voter comes back below the floor, the
/// leader asks a read-back from the journal, one at a time; its entries go
/// in below the floor, pinned, are sent on the voter's next answer, and
/// are let go once the voter's match passes them. An answer that ends
/// short of the read's last ends no read and changes nothing (as fixed at
/// H4b's review; D16 to D18 hold the rest of the rule).
#[test]
fn d15_a_voter_below_the_floor_is_sent_a_read_back_pinned_until_taken() {
    let (mut t, ms) = T::leader(Dials { memory_cap: 0, ..dials() });
    let mut rows: BTreeMap<u64, Row> = BTreeMap::new();
    let keep = |t: &T, rows: &mut BTreeMap<u64, Row>| {
        for r in &t.out.rows {
            rows.insert(r.chain, r.clone());
        }
    };
    keep(&t, &mut rows);
    t.durable(2);
    t.heard(TO_PEER, &appended(PEER_ID, ME_ID, 1, 1));
    keep(&t, &mut rows);
    t.heard(TO_OTHER, &appended(OTHER_ID, ME_ID, 1, 1));
    assert_eq!(t.up(7, Role::Client, [0; 16]), []);
    for n in 1..=2 {
        assert_eq!(client_write_n(&mut t, 7, n), []);
        keep(&t, &mut rows);
        let chain = t.out.rows.last().unwrap().chain;
        t.durable(chain);
        t.heard(TO_PEER, &appended(PEER_ID, ME_ID, 1, n + 1));
        keep(&t, &mut rows);
    }
    // The other voter took index 1 only and is down: the floor is 3.
    t.tick(ms + 1);
    assert_eq!(t.node.kept(1, 0), Some((4, 3)));
    assert_eq!(t.out.backs, []);
    // It comes back holding index 1 alone: what it lacks is below the
    // floor, so nothing is sent; at the next tick a read-back is asked.
    let s = t.heard(TO_OTHER, &refused(OTHER_ID, ME_ID, 1, 3, (1, 1)));
    assert!(!s.iter().any(|(l, v)| *l == TO_OTHER && matches!(v, V::Append { kind: Kind::Entries, .. })), "{s:?}");
    t.tick(ms + 2);
    assert_eq!(t.out.backs, [kernel::Back { group: g0(), voter: 2, first: 1, last: 3 }]);
    t.tick(ms + 3);
    assert_eq!(t.out.backs, [], "one read-back at a time a voter");
    // The journal's answer: entries 1 to 3, each with its row.
    let mut held: Vec<(u64, u64, Vec<u8>, u64)> = Vec::new();
    for r in rows.values() {
        if let RowBody::Entry { index, term, batch } = &r.body {
            held.push((*index, *term, batch.clone(), r.chain));
        }
    }
    assert_eq!(held.iter().map(|h| h.0).collect::<Vec<_>>(), [1, 2, 3]);
    let entries: Vec<kernel::Entry<'_>> =
        held.iter().map(|h| kernel::Entry { index: h.0, term: h.1, data: &h.2 }).collect();
    let chains: Vec<u64> = held.iter().map(|h| h.3).collect();
    // An answer that stops short of the floor (as an answer to an older
    // read would, the floor risen since) changes nothing, and the read in
    // flight, which ends at 3, stays so: nothing is asked again.
    t.step(NodeIn::Back { group: g0(), first: 1, entries: &entries[..2], chains: &chains[..2] });
    assert_eq!(t.node.kept(1, 0), Some((4, 3)));
    t.tick(ms + 3);
    assert_eq!(t.out.backs, [], "the read is still in flight");
    // An answer from index 1 is kept whole, over the log's start.
    t.step(NodeIn::Back { group: g0(), first: 1, entries: &entries, chains: &chains });
    assert_eq!(t.node.kept(1, 0), Some((1, 3)), "below the floor, pinned");
    // Its next answer brings what it lacks.
    let s = t.heard(TO_OTHER, &beat_answer(OTHER_ID, ME_ID, 1));
    let sent = V::Append {
        from: ME_ID,
        to: OTHER_ID,
        term: 1,
        prev: (1, 1),
        commit: 3,
        kind: Kind::Entries,
        entries: vec![(2, 1), (3, 1)],
    };
    assert!(s.contains(&(TO_OTHER, sent)), "{s:?}");
    t.tick(ms + 4);
    assert_eq!(t.node.kept(1, 0), Some((2, 3)), "pinned until taken: the floor stays at the voter's next less one");
    t.heard(TO_OTHER, &appended(OTHER_ID, ME_ID, 1, 3));
    t.tick(ms + 5);
    assert_eq!(t.node.kept(1, 0), Some((4, 3)), "let go once taken");
}

/// D16 (as fixed at H4b's review): a voter that is down holds neither the
/// floor nor the memory cap, and none is asked a read-back; with the cap
/// at 0 the floor follows the applied index. When it comes back holding
/// nothing, its read-back is asked from index 1, never 0, which no row
/// holds, and the answer is kept whole. A voter that goes down while
/// pinned lets its pin go; back again, it is asked again and catches up.
#[test]
fn d16_a_voter_that_is_down_holds_nothing_and_one_holding_nothing_is_asked_from_1() {
    let (mut t, ms) = T::leader(Dials { memory_cap: 0, ..dials() });
    t.durable(2);
    t.heard(TO_PEER, &appended(PEER_ID, ME_ID, 1, 1));
    assert_eq!(t.up(7, Role::Client, [0; 16]), []);
    for n in 1..=12 {
        assert_eq!(client_write_n(&mut t, 7, n), []);
        let chain = t.out.rows.last().unwrap().chain;
        t.durable(chain);
        t.heard(TO_PEER, &appended(PEER_ID, ME_ID, 1, n + 1));
        t.tick(ms + n);
        assert_eq!(t.out.backs, [], "a voter that is down is asked nothing");
    }
    assert_eq!(t.node.kept(1, 0), Some((14, 13)), "cap 0: the floor follows the applied index");
    // It comes back holding nothing.
    t.heard(TO_OTHER, &refused(OTHER_ID, ME_ID, 1, 13, (0, 0)));
    t.tick(ms + 13);
    let b = t.out.backs.clone();
    assert_eq!(b, [kernel::Back { group: g0(), voter: 2, first: 1, last: 13 }]);
    t.answer(&b[0], usize::MAX);
    assert_eq!(t.node.kept(1, 0), Some((1, 13)), "kept whole, over the log's start");
    // It goes down again before it takes them: once the leader has not
    // seen it recently active for more than an election timeout (10
    // ticks; about two from its last answer, as Raft clears the flag
    // once each), its pin goes and the floor follows the applied index
    // again (2.6, "A pin's release, fixed").
    let mut at = ms + 14;
    for _ in 0..25 {
        t.tick(at);
        t.heard(TO_PEER, &beat_answer(PEER_ID, ME_ID, 1));
        at += 1;
    }
    assert_eq!(t.node.kept(1, 0), Some((14, 13)), "a voter that went down lets its pin go");
    // Back again, still holding nothing: asked again, and caught up.
    t.heard(TO_OTHER, &refused(OTHER_ID, ME_ID, 1, 13, (0, 0)));
    t.tick(at);
    let b = t.out.backs.clone();
    assert_eq!(b, [kernel::Back { group: g0(), voter: 2, first: 1, last: 13 }]);
    t.answer(&b[0], usize::MAX);
    let s = t.heard(TO_OTHER, &beat_answer(OTHER_ID, ME_ID, 1));
    let sent = s.iter().find_map(|(l, v)| match v {
        V::Append { prev, kind: Kind::Entries, entries, .. } if *l == TO_OTHER => Some((*prev, entries.len())),
        _ => None,
    });
    assert_eq!(sent, Some(((0, 0), 13)), "{s:?}");
    t.heard(TO_OTHER, &appended(OTHER_ID, ME_ID, 1, 13));
    t.tick(at + 1);
    assert_eq!(t.node.kept(1, 0), Some((14, 13)), "let go once taken");
}

/// D17 (as fixed at H4b's review): a voter whose next index falls below
/// its read-back's first at a conflict is asked again for what it still
/// lacks, and catches up. The voter is an old leader of term 1 holding a
/// tail the new leader's log replaced.
#[test]
fn d17_a_voter_whose_next_falls_at_a_conflict_is_asked_again() {
    let mut t = T::new(Consensus::Inside(Dials { memory_cap: 0, ..dials() }));
    // PEER leads term 2: this server takes [1 (t1), 2 (t2), 3 (t2)],
    // committed.
    t.heard(TO_PEER, &vote(PEER_ID, ME_ID, 2, (0, 0), false));
    t.durable(1);
    t.heard(TO_PEER, &append(PEER_ID, ME_ID, 2, (0, 0), 3, Kind::Entries, &[1, 2, 2]));
    let last = t.out.rows.last().unwrap().chain;
    t.durable(last);
    assert_eq!(t.node.group(1, 0).unwrap().0.applied(), 3);
    // PEER goes quiet; this server is elected in term 3.
    let mut ms = 0;
    while !t.tick(ms).iter().any(|(_, v)| matches!(v, V::Vote { pre: true, .. })) {
        ms += 1;
        assert!(ms < 200, "no pre-vote");
    }
    t.heard(TO_PEER, &voted(PEER_ID, ME_ID, 3, true));
    t.heard(TO_PEER, &voted(PEER_ID, ME_ID, 3, false));
    for _ in 0..2 {
        let last = *t.journal.keys().last().unwrap();
        t.durable(last);
    }
    t.heard(TO_PEER, &appended(PEER_ID, ME_ID, 3, 4));
    t.tick(ms + 1);
    assert_eq!(t.node.kept(1, 0), Some((4, 4)), "the floor at 3: entry 4 is empty, under the cap");
    // OTHER, term 1's old leader, holds [1 (t1), 2 (t1), 3 (t1)]: it
    // refuses the election's probe at 3, hint (3, 1).
    t.heard(TO_OTHER, &refused(OTHER_ID, ME_ID, 3, 3, (3, 1)));
    t.tick(ms + 2);
    let b = t.out.backs.clone();
    assert_eq!(b, [kernel::Back { group: g0(), voter: 2, first: 2, last: 3 }]);
    t.answer(&b[0], usize::MAX);
    assert_eq!(t.node.kept(1, 0), Some((3, 4)));
    // Its term at 2 is 1, not 2: it refuses again, hint (2, 1), and its
    // next index falls to 2, below the read-back's first.
    t.heard(TO_OTHER, &beat_answer(OTHER_ID, ME_ID, 3));
    t.heard(TO_OTHER, &refused(OTHER_ID, ME_ID, 3, 2, (2, 1)));
    t.tick(ms + 3);
    let b = t.out.backs.clone();
    assert_eq!(b, [kernel::Back { group: g0(), voter: 2, first: 1, last: 2 }], "asked again");
    t.answer(&b[0], usize::MAX);
    assert_eq!(t.node.kept(1, 0), Some((1, 4)));
    let s = t.heard(TO_OTHER, &beat_answer(OTHER_ID, ME_ID, 3));
    let sent = V::Append {
        from: ME_ID,
        to: OTHER_ID,
        term: 3,
        prev: (1, 1),
        commit: 4,
        kind: Kind::Entries,
        entries: vec![(2, 2), (3, 2), (4, 3)],
    };
    assert!(s.contains(&(TO_OTHER, sent)), "{s:?}");
    t.heard(TO_OTHER, &appended(OTHER_ID, ME_ID, 3, 4));
    t.tick(ms + 4);
    assert_eq!(t.node.kept(1, 0), Some((5, 4)), "caught up, the pin let go");
}

/// D18 (as fixed at H4b's review): the journal reader gives a read past
/// its cap a read as its top part, whole entries ending at the floor; the
/// floor falls to that part, and the next tick asks for the rest, until
/// the voter catches up. Here the reader gives three entries a read, of
/// which the first gives only its term, so a voter eleven entries below
/// the floor takes six reads.
#[test]
fn d18_a_read_back_answered_in_parts_completes() {
    let (mut t, ms) = T::leader(Dials { memory_cap: 0, ..dials() });
    t.durable(2);
    t.heard(TO_PEER, &appended(PEER_ID, ME_ID, 1, 1));
    t.heard(TO_OTHER, &appended(OTHER_ID, ME_ID, 1, 1));
    assert_eq!(t.up(7, Role::Client, [0; 16]), []);
    for n in 1..=11 {
        assert_eq!(client_write_n(&mut t, 7, n), []);
        let chain = t.out.rows.last().unwrap().chain;
        t.durable(chain);
        t.heard(TO_PEER, &appended(PEER_ID, ME_ID, 1, n + 1));
    }
    t.tick(ms + 1);
    assert_eq!(t.node.kept(1, 0), Some((13, 12)));
    // It comes back holding index 1 alone.
    t.heard(TO_OTHER, &refused(OTHER_ID, ME_ID, 1, 12, (1, 1)));
    let mut asked = Vec::new();
    let mut at = ms + 2;
    loop {
        t.tick(at);
        at += 1;
        let Some(b) = t.out.backs.first().cloned() else { break };
        asked.push((b.first, b.last));
        t.answer(&b, 3);
        t.heard(TO_OTHER, &beat_answer(OTHER_ID, ME_ID, 1));
        assert!(asked.len() < 10, "{asked:?}");
    }
    assert_eq!(asked, [(1, 12), (1, 10), (1, 8), (1, 6), (1, 4), (1, 2)]);
    let s = t.heard(TO_OTHER, &beat_answer(OTHER_ID, ME_ID, 1));
    assert!(
        s.iter().any(|(l, v)| *l == TO_OTHER && matches!(v, V::Append { prev: (1, 1), kind: Kind::Entries, .. })),
        "{s:?}"
    );
    t.heard(TO_OTHER, &appended(OTHER_ID, ME_ID, 1, 12));
    t.tick(at);
    assert_eq!(t.node.kept(1, 0), Some((13, 12)), "caught up, the pin let go");
}

/// D18, between two Raft ticks: a read-back's answer that brings only the
/// top part is asked on at the shell's next tick, with no Raft tick and no
/// message from the voter in between. The floors look only at the copies
/// that something stirred, and an answer stirs its copy. Red with the
/// answer not noted.
#[test]
fn d18_the_rest_of_a_read_back_is_asked_at_the_next_tick() {
    let (mut t, ms) = T::leader(Dials { memory_cap: 0, ..dials() });
    t.durable(2);
    t.heard(TO_PEER, &appended(PEER_ID, ME_ID, 1, 1));
    t.heard(TO_OTHER, &appended(OTHER_ID, ME_ID, 1, 1));
    assert_eq!(t.up(7, Role::Client, [0; 16]), []);
    for n in 1..=6 {
        assert_eq!(client_write_n(&mut t, 7, n), []);
        let chain = t.out.rows.last().unwrap().chain;
        t.durable(chain);
        t.heard(TO_PEER, &appended(PEER_ID, ME_ID, 1, n + 1));
    }
    t.tick(ms + 1);
    t.heard(TO_OTHER, &refused(OTHER_ID, ME_ID, 1, 7, (1, 1)));
    let mut asked = Vec::new();
    // Every tick at one time: the first gives Raft its tick, the rest none.
    t.tick(ms + 2);
    while let Some(b) = t.out.backs.first().cloned() {
        asked.push((b.first, b.last));
        t.answer(&b, 3);
        t.tick(ms + 2);
    }
    assert_eq!(asked, [(1, 7), (1, 5), (1, 3)]);
}

/// An `APPEND` from PEER in term 1 holding one entry, its batch `batch`.
fn append_batch(batch: &[u8]) -> Vec<u8> {
    let mut m = Vec::new();
    let a = AppendHead {
        head: head(PEER_ID, ME_ID, 1),
        prev_term: 0,
        prev_index: 0,
        commit: 0,
        kind: Kind::Entries,
        context: None,
    };
    let at = rv::begin_append(&mut m, &a, 1);
    rv::put_entry(&mut m, 1, Some(batch));
    rv::end_append(&mut m, at, &a).unwrap();
    m
}

/// D19 (`batch-checksum.1`, as fixed at H4b's review): a member's batch is
/// checked as it comes, at the link's read: one whose checksum is wrong
/// (the frame's checksum leaves batches out) closes the link `bad-shape`
/// before Raft takes it, so it is never a row, an answer or a count
/// toward a commit. A good batch is taken.
#[test]
fn d19_batch_checksum_1_a_member_s_bad_batch_closes_the_link_before_it_is_a_row() {
    let mut t = T::inside();
    t.heard(TO_PEER, &vote(PEER_ID, ME_ID, 1, (0, 0), false));
    t.durable(1);
    let mut good = Vec::new();
    wire::batch::begin(&mut good);
    let h = wire::batch::Head { resource: id(), group: 0, term: 1, base: 1, time: 1 };
    wire::batch::seal(&mut good, &h, 0).unwrap();
    // A byte of its checksum changed on the way.
    let mut bad = good.clone();
    *bad.last_mut().unwrap() ^= 1;
    assert_eq!(t.frame(TO_PEER, &append_batch(&bad)), [(TO_PEER, BAD_SHAPE)]);
    assert_eq!(t.rows(), (vec![], false), "no row");
    assert_eq!(t.durable(1), [], "no answer");
    // Its length and checksum right, a good batch is taken.
    assert_eq!(t.up(TO_PEER, Role::Member, PEER), []);
    assert_eq!(t.frame(TO_PEER, &append_batch(&good)), []);
    let row = Row { chain: 2, group: g0(), body: RowBody::Entry { index: 1, term: 1, batch: good } };
    assert_eq!(t.rows(), (vec![row], true));
}

#[cfg(feature = "switch")]
#[test]
fn d19_batch_checksum_1_off_bites() {
    bites("batch-checksum.1", "d19_batch_checksum_1_a_member_s_bad_batch_closes_the_link_before_it_is_a_row");
}

/// D19, since the cuts before H4c's switch (spec/SHELL.md 2.6): the link's
/// read reads a member's batch strictly, its records too, so a batch whose
/// checksum is right but whose records do not read closes the link
/// `bad-shape` there, never a row; before, the apply faulted on it after
/// its row was written.
#[test]
fn d19_batch_checksum_1_a_member_s_batch_whose_records_do_not_read_closes_the_link() {
    let mut t = T::inside();
    t.heard(TO_PEER, &vote(PEER_ID, ME_ID, 1, (0, 0), false));
    t.durable(1);
    let mut bad = Vec::new();
    wire::batch::begin(&mut bad);
    // One record's length, then bytes that are no record.
    bad.extend_from_slice(&[3, 0xff, 0xff, 0xff]);
    let h = wire::batch::Head { resource: id(), group: 0, term: 1, base: 1, time: 1 };
    wire::batch::seal(&mut bad, &h, 1).unwrap();
    assert_eq!(wire::batch::check(&bad), Ok(()), "its length and checksum are right");
    assert_eq!(t.frame(TO_PEER, &append_batch(&bad)), [(TO_PEER, BAD_SHAPE)]);
    assert_eq!(t.rows(), (vec![], false), "no row");
}

#[cfg(feature = "switch")]
#[test]
fn d19_batch_checksum_1_off_bites_the_records() {
    bites("batch-checksum.1", "d19_batch_checksum_1_a_member_s_batch_whose_records_do_not_read_closes_the_link");
}

/// D19, since the cuts before H4c's switch (spec/SHELL.md 2.6): a follower
/// runs each batch's checksum once. The link's strict read marks a
/// member's batch, the mark rides with the entry through Raft, and the
/// apply opens the batch by it: with the tally built, no follower's apply
/// reads a record, where without the mark it reads each. Every server
/// applies the write at the same index.
#[test]
fn d19_batch_checksum_1_a_follower_applies_a_member_s_batch_by_its_mark() {
    let mut c = Three::new();
    let mut ms = 0;
    while !c.leaders.contains_key(&0) {
        c.tick(ms);
        ms += 1;
        assert!(ms < 100, "no leader in 100 ms");
    }
    for _ in 0..3 {
        c.tick(ms);
        ms += 1;
    }
    let leader = c.leaders[&0];
    c.step(leader, NodeIn::Frame { link: CLIENT, bytes: &framed(&write()) });
    for _ in 0..3 {
        c.tick(ms);
        ms += 1;
    }
    let applied: Vec<u64> = (0..3).map(|n| c.nodes[n].node.group(1, 0).unwrap().0.applied()).collect();
    assert_eq!(applied, [2, 2, 2], "every server applied the write");
    #[cfg(feature = "tally")]
    {
        let reads: Vec<u64> = (0..3).map(|n| c.nodes[n].node.group(1, 0).unwrap().0.tally().apply_reads).collect();
        assert_eq!(reads, [0, 0, 0], "the leader applies from its tail rows, each follower by the mark");
    }
}

#[cfg(all(feature = "switch", feature = "tally"))]
#[test]
fn d19_batch_checksum_1_off_bites_the_mark() {
    bites("batch-checksum.1", "d19_batch_checksum_1_a_follower_applies_a_member_s_batch_by_its_mark");
}

/// The kinds of the items a take gives.
fn kinds(t: &mut T) -> Vec<u8> {
    let mut buf = vec![0; 1 << 16];
    t.step(NodeIn::Line(LineCall::Take(&mut buf)));
    buf.truncate(usize::try_from(t.out.line).unwrap());
    let mut b = &buf[..];
    let mut out = Vec::new();
    while !b.is_empty() {
        let len = usize::try_from(u32::from_le_bytes(b[1..5].try_into().unwrap())).unwrap();
        out.push(b[0]);
        b = &b[5 + len..];
    }
    out
}

/// D20 (as fixed at H4b's review): a resource closed and opened again in
/// one life restores its copies from the journal, so they keep their
/// vote, their term and the entries they acked. Its copies start only at
/// the restore's last piece; until then a member's verb for them is
/// dropped, and the open's kind 10 waits for the replay.
#[test]
fn d20_a_reopen_restores_its_copies_from_the_journal() {
    let mut t = T::inside();
    // A vote for PEER in term 1, then entries 1 and 2, 1 committed.
    t.heard(TO_PEER, &vote(PEER_ID, ME_ID, 1, (0, 0), false));
    t.durable(1);
    t.heard(TO_PEER, &append(PEER_ID, ME_ID, 1, (0, 0), 1, Kind::Entries, &[1, 1]));
    let last = *t.journal.keys().last().unwrap();
    t.durable(last);
    assert_eq!(t.node.group(1, 0).unwrap().0.applied(), 1);
    assert_eq!(kinds(&mut t), [10]);
    t.step(NodeIn::Line(LineCall::Close { resource: 1 }));
    t.step(NodeIn::Line(LineCall::Open { name: NAME, options: &[8, 0] }));
    assert_eq!(t.out.line, 2);
    assert_eq!(t.out.restores, [Restore { resource: id(), last, group: None }]);
    assert_eq!(t.node.kept(2, 0), None, "no copy before the restore's last piece");
    // OTHER asks for a vote in term 1 meanwhile: dropped.
    assert_eq!(t.heard(TO_OTHER, &vote(OTHER_ID, ME_ID, 1, (1, 2), false)), []);
    assert_eq!(t.rows(), (vec![], false));
    // The journal's answer, in two pieces.
    let rows: Vec<Row> = t.journal.values().cloned().collect();
    t.step(NodeIn::Boot { first: 1, last: 2, end: false, rows: &rows[..2] });
    assert_eq!(t.node.kept(2, 0), None);
    assert_eq!(kinds(&mut t), [], "no kind 10 before the replay ends");
    t.step(NodeIn::Boot { first: 3, last, end: true, rows: &rows[2..] });
    assert_eq!(t.node.kept(2, 0), Some((2, 2)), "applied 1, entry 2 above it");
    assert_eq!(t.node.group(2, 0).unwrap().0.applied(), 1);
    assert_eq!(kinds(&mut t), [10]);
    // OTHER's vote in the same term is refused: the copy voted for PEER.
    let s = t.heard(TO_OTHER, &vote(OTHER_ID, ME_ID, 1, (1, 2), false));
    assert_eq!(s, [(TO_OTHER, V::Voted { from: ME_ID, to: OTHER_ID, term: 1, pre: false, refused: true })]);
    // PEER's next entry follows entry 2: taken, and acked once flushed.
    t.heard(TO_PEER, &append(PEER_ID, ME_ID, 1, (1, 2), 2, Kind::Entries, &[1]));
    assert_eq!(t.rows().0.first(), Some(&entry(last + 1, 3, 1)));
    let chain = t.out.rows.last().unwrap().chain;
    let s = t.durable(chain);
    assert!(s.iter().any(|(_, v)| matches!(v, V::Appended { index: 3, refused: false, .. })), "{s:?}");
}

/// D20: a resource closed while its restore runs drops it; its pieces are
/// still taken and passed over, and a reopen asks again.
#[test]
fn d20_a_close_during_a_restore_drops_it() {
    let mut t = T::inside();
    t.heard(TO_PEER, &vote(PEER_ID, ME_ID, 1, (0, 0), false));
    t.durable(1);
    t.step(NodeIn::Line(LineCall::Close { resource: 1 }));
    t.step(NodeIn::Line(LineCall::Open { name: NAME, options: &[8, 0] }));
    assert_eq!(t.out.restores, [Restore { resource: id(), last: 1, group: None }]);
    t.step(NodeIn::Line(LineCall::Close { resource: 2 }));
    t.step(NodeIn::Line(LineCall::Open { name: NAME, options: &[8, 0] }));
    assert_eq!(t.out.restores, [Restore { resource: id(), last: 1, group: None }], "asked again");
    let rows: Vec<Row> = t.journal.values().cloned().collect();
    t.step(NodeIn::Boot { first: 1, last: 1, end: true, rows: &rows });
    assert_eq!(t.node.kept(3, 0), None, "the first answer is passed over");
    t.step(NodeIn::Boot { first: 1, last: 1, end: true, rows: &rows });
    assert_eq!(t.node.kept(3, 0), Some((1, 0)));
    let s = t.heard(TO_OTHER, &vote(OTHER_ID, ME_ID, 1, (0, 0), false));
    assert_eq!(s, [(TO_OTHER, V::Voted { from: ME_ID, to: OTHER_ID, term: 1, pre: false, refused: true })]);
}

/// D20: a piece with no restore waiting is the caller's fault until H6
/// builds boot.
#[test]
#[should_panic(expected = "no restore waiting")]
fn d20_a_piece_with_no_restore_waiting_is_the_caller_s_fault() {
    let mut t = T::inside();
    t.heard(TO_PEER, &vote(PEER_ID, ME_ID, 1, (0, 0), false));
    let rows: Vec<Row> = t.journal.values().cloned().collect();
    t.step(NodeIn::Boot { first: 1, last: 1, end: true, rows: &rows });
}

/// D21 (`link-pings.1`, as fixed at H4b's review): a member link's first
/// frame after `HELLO` is a `PING`, so a reading of its clock exists
/// before the first write; a client's link gets none.
#[test]
fn d21_link_pings_1_a_member_link_s_first_frame_is_a_ping() {
    start();
    let mut t = T {
        node: Node::new(&opts(ME, &MEMBERS, Consensus::Inside(dials()))),
        tape: Tape::new(&Header { epoch: 1, member: ME }, 1),
        out: NodeOut::default(),
        journal: BTreeMap::new(),
    };
    t.step(NodeIn::Line(LineCall::Open { name: NAME, options: &[8, 0] }));
    assert_eq!(t.up(TO_PEER, Role::Member, PEER), []);
    assert_eq!(t.sent(), [(TO_PEER, V::Other(frame::PING))]);
    assert_eq!(t.up(7, Role::Client, [0; 16]), []);
    assert_eq!(t.sent(), []);
}

#[cfg(feature = "switch")]
#[test]
fn d21_link_pings_1_off_bites() {
    bites("link-pings.1", "d21_link_pings_1_a_member_link_s_first_frame_is_a_ping");
}

/// D21 (as fixed at H4b's review): the pings keep only member links, and
/// forget one at its `LinkDown`, as at a close Node makes.
#[test]
fn d21_the_pings_keep_member_links_alone_and_forget_one_that_goes_down() {
    let (mut t, ms) = T::leader(dials());
    t.durable(2);
    assert_eq!(t.up(7, Role::Client, [0; 16]), []);
    assert_eq!(client_write_n(&mut t, 7, 1), []);
    let chain = t.out.rows.last().unwrap().chain;
    t.durable(chain);
    t.heard(TO_PEER, &appended(PEER_ID, ME_ID, 1, 2));
    assert!(t.out.frames.iter().any(|(l, _)| *l == 7), "the client's answer went");
    t.tick(ms + 1);
    assert_eq!(t.node.ping_links(), [TO_PEER, TO_OTHER], "a client's link is not kept");
    t.step(NodeIn::LinkDown { link: TO_OTHER });
    assert_eq!(t.node.ping_links(), [TO_PEER], "forgotten at its LinkDown");
}

// The rows below came of the review of H4b: each one a one-line plant of
// it found no test to turn red.

/// D22 (`raft-leader-transfer.2`'s site, no switch): during a transfer a
/// write the judge would answer at once, with no batch (a version guard
/// that fails), is refused `moved`, naming the target, by the route's
/// site. Raft has no proposal to drop here, so only the site names the
/// target; without the dial the same write is refused `conflict` at once.
#[test]
fn d22_raft_leader_transfer_2_a_write_with_no_batch_is_refused_naming_the_target() {
    const CONFLICT: u8 = 50;
    let guarded = write_guarded(1, wire::ask::Guard::Version(wire::Version::new(0, 9).unwrap()));
    let (mut t, _) = T::leader(Dials { transfer: Some((0, 1)), ..dials() });
    t.durable(2);
    assert_eq!(t.up(7, Role::Client, [0; 16]), []);
    assert_eq!(client_write_bytes(&mut t, 7, &guarded), [(1, MOVED, Some("peer:2".to_string()))]);
    let (mut t, _) = T::leader(dials());
    t.durable(2);
    assert_eq!(t.up(7, Role::Client, [0; 16]), []);
    assert_eq!(client_write_bytes(&mut t, 7, &guarded), [(1, CONFLICT, None)]);
}

/// D23 (the floor, 2.6): under the memory cap the floor is the slowest
/// voter's match, so entries a voter that is down lacks stay in memory.
#[test]
fn d23_under_the_cap_the_floor_is_the_slowest_voter_s_match() {
    let (mut t, ms) = T::leader(dials());
    t.durable(2);
    t.heard(TO_PEER, &appended(PEER_ID, ME_ID, 1, 1));
    t.heard(TO_OTHER, &appended(OTHER_ID, ME_ID, 1, 1));
    assert_eq!(t.up(7, Role::Client, [0; 16]), []);
    for n in 1..=2 {
        assert_eq!(client_write_n(&mut t, 7, n), []);
        let chain = t.out.rows.last().unwrap().chain;
        t.durable(chain);
        t.heard(TO_PEER, &appended(PEER_ID, ME_ID, 1, n + 1));
    }
    t.tick(ms + 1);
    assert_eq!(t.node.group(1, 0).unwrap().0.applied(), 3);
    assert_eq!(t.node.kept(1, 0), Some((2, 3)), "the floor at the other voter's match, 1");
}

/// D24 (2.6, "The drain"): under `Inside` a read state whose context names
/// another life is dropped, and one of this life reaches its point.
#[test]
fn d24_a_read_state_of_another_life_is_dropped() {
    let mut t = T::inside();
    // PEER leads both groups in term 1.
    for g in 0..2 {
        let mut m = Vec::new();
        let a = AppendHead {
            head: head_in(g, PEER_ID, ME_ID, 1),
            prev_term: 0,
            prev_index: 0,
            commit: 0,
            kind: Kind::Heartbeat,
            context: None,
        };
        let at = rv::begin_append(&mut m, &a, 0);
        rv::end_append(&mut m, at, &a).unwrap();
        t.heard(TO_PEER, &m);
    }
    let last = *t.journal.keys().last().unwrap();
    t.durable(last);
    assert_eq!(kinds(&mut t), [10]);
    t.step(NodeIn::Line(LineCall::Fresh { resource: 1 }));
    assert_eq!(t.out.line, 1, "point 1");
    // The leader's answers to the read index, by group, with a context.
    let answer = |g: u16, life: [u8; 8]| {
        let mut ctx = life.to_vec();
        ctx.extend_from_slice(&1u64.to_le_bytes());
        let mut m = Vec::new();
        let a = Appended {
            head: head_in(g, PEER_ID, ME_ID, 1),
            index: 0,
            hint_index: 0,
            hint_term: 0,
            kind: Kind::ReadIndex,
            refused: false,
            context: Some(&ctx),
        };
        rv::put_appended(&mut m, &a).unwrap();
        m
    };
    for g in 0..2 {
        t.heard(TO_PEER, &answer(g, [6; 8]));
    }
    assert_eq!(kinds(&mut t), [], "another life's read states are dropped");
    for g in 0..2 {
        t.heard(TO_PEER, &answer(g, [7; 8]));
    }
    assert_eq!(kinds(&mut t), [12], "this life's reach the point");
}

/// The heartbeats to PEER among `s`.
fn beats(s: &[(u32, V)]) -> usize {
    s.iter().filter(|(l, v)| *l == TO_PEER && matches!(v, V::Append { kind: Kind::Heartbeat, .. })).count()
}

/// D25 (2.6, "Settings"): a `Tick` gives a copy one Raft tick for each
/// whole `tick_ms` since the last, keeping the remainder, and at most an
/// election timeout's worth (10), dropping the rest. A leader beats each
/// Raft tick, so its heartbeats count them.
#[test]
fn d25_a_tick_gives_its_whole_raft_ticks_keeps_a_remainder_and_drops_past_ten() {
    let (mut t, ms) = T::leader(Dials { tick_ms: 10, ..dials() });
    t.durable(2);
    let at = |t: &mut T, now: u64| {
        let n = beats(&t.tick(ms + now));
        t.heard(TO_PEER, &beat_answer(PEER_ID, ME_ID, 1));
        n
    };
    assert_eq!(at(&mut t, 35), 3, "three whole ticks; 5 ms kept");
    assert_eq!(at(&mut t, 40), 1, "the 5 ms kept and 5 more");
    assert_eq!(at(&mut t, 195), 10, "fifteen ticks: ten given");
    assert_eq!(at(&mut t, 204), 0, "the rest dropped: 9 ms since");
    assert_eq!(at(&mut t, 205), 1);
}

/// D26 (2.6, "Rows"; `journal.7`'s order from Node): a follower whose
/// tail a new leader's entries replace hands out a cut row first, then
/// the entries, then the hard state.
#[test]
fn d26_a_follower_s_cut_row_comes_before_the_entries_that_replace_its_tail() {
    let mut t = T::inside();
    t.heard(TO_PEER, &append(PEER_ID, ME_ID, 1, (0, 0), 0, Kind::Entries, &[1, 1]));
    let last = *t.journal.keys().last().unwrap();
    t.durable(last);
    // OTHER leads term 2: its entry 2 replaces the copy's.
    t.heard(TO_OTHER, &append(OTHER_ID, ME_ID, 2, (1, 1), 1, Kind::Entries, &[2]));
    let c = last + 1;
    let cut = Row { chain: c, group: g0(), body: RowBody::Cut { from: 2 } };
    assert_eq!(t.rows(), (vec![cut, entry(c + 1, 2, 2), hard(c + 2, 2, 0, 1)], true));
}

/// D26's bite: with `journal.7` off the cut row goes after the entries.
#[cfg(feature = "switch")]
#[test]
fn d26_journal_7_off_bites() {
    bites("journal.7", "d26_a_follower_s_cut_row_comes_before_the_entries_that_replace_its_tail");
}

// D27 to D29: the leader's seal at 1 MiB (`links.4`'s batch half;
// spec/SHELL.md 2.6, "Before H4c's switch"; SHAPES question 27).

/// 400 KiB.
const KIB_400: usize = 400 << 10;
/// `too-large` (SHAPES 11.7).
const TOO_LARGE: u8 = 11;

/// A client's write of bytes of `len` bytes to `[part0, row]`, ask `n`,
/// number `n` of stream 5.
fn big_write(n: u64, row: &str, len: usize) -> Vec<u8> {
    let head = AskHead {
        ask: n,
        kind: AskKind::Write,
        resource: id(),
        check: None,
        stream: 5,
        number: n,
        floor: 0,
        copy: 0,
        call_id: n,
        time_left: 1_000,
        before: n - 1,
        stage: 0,
        path: NO_PATH,
        count: 1,
    };
    let mut out = Vec::new();
    let at = begin_ask(&mut out, &head);
    let mut v = Vec::new();
    put_value(&mut v, &Value::Bytes(vec![7; len]));
    let part = part0();
    put_ask_write(
        &mut out,
        Type::Update,
        &[Step::Text(&part), Step::Text(row)],
        &[],
        None,
        Some(&v),
        wire::ask::Guard::None,
    );
    end_message(&mut out, at, 0).unwrap();
    out
}

/// The batches the last step's entry rows hold: each its bytes and its
/// records.
fn sealed(t: &T) -> Vec<(usize, u32)> {
    let mut keys = Keys::new();
    t.out
        .rows
        .iter()
        .filter_map(|r| match &r.body {
            RowBody::Entry { batch, .. } if !batch.is_empty() => {
                Some((batch.len(), wire::batch::read(batch, &mut keys).unwrap().count()))
            }
            _ => None,
        })
        .collect()
}

/// The last step's answers on `link`: each its ask and its code.
fn answered(t: &T, link: u32) -> Vec<(u64, u8)> {
    let mut out = Vec::new();
    for (l, f) in t.out.frames.iter().filter(|(l, _)| *l == link) {
        assert_eq!(*l, link);
        for m in frame::read(f, frame::CAP).unwrap().messages().filter(|m| m.verb == ANSWER) {
            let a = wire::answer::answer(m.flags, m.body, &mut Keys::new()).unwrap();
            out.push((a.ask, a.code));
        }
    }
    out
}

/// Every row handed out flushed, then the peer holding the log to
/// `index`: the leader commits it.
fn commit_to(t: &mut T, index: u64) {
    let chain = *t.journal.keys().last().unwrap();
    t.durable(chain);
    t.heard(TO_PEER, &appended(PEER_ID, ME_ID, 1, index));
}

/// D27 (`links.4`): a leader that takes three writes of 400 KiB in one
/// frame seals the first two in a batch when the third does not fit, the
/// batch takes its place in the same step, and the third goes into the
/// next: two batches, each at most 2^20 bytes, and every write answered
/// `done` at the commit. Off, one batch of about 1.2 MiB.
#[test]
fn d27_links_4_a_leader_seals_at_1_mib_and_steps_the_next_ask_into_the_next_batch() {
    let (mut t, _) = T::leader(dials());
    t.durable(2);
    assert_eq!(t.up(7, Role::Client, [0; 16]), []);
    let asks = [big_write(1, "a", KIB_400), big_write(2, "b", KIB_400), big_write(3, "c", KIB_400)].concat();
    assert_eq!(client_write_bytes(&mut t, 7, &asks), []);
    let batches = sealed(&t);
    assert_eq!(batches.iter().map(|b| b.1).collect::<Vec<_>>(), [2, 1], "{batches:?}");
    assert!(batches.iter().all(|b| b.0 <= 1 << 20), "{batches:?}");
    commit_to(&mut t, 3);
    assert_eq!(answered(&t, 7), [(1, DONE), (2, DONE), (3, DONE)]);
}

#[cfg(feature = "switch")]
#[test]
fn d27_links_4_off_bites() {
    bites("links.4", "d27_links_4_a_leader_seals_at_1_mib_and_steps_the_next_ask_into_the_next_batch");
}

/// D27b (`links.4`): a frame whose asks seal three batches in one step:
/// five writes of 400 KiB and a small one make batches of two, two and two
/// records, and every write is answered once, in order. The loop's place
/// in the asks moves on by what each pass took (`from += at`).
#[test]
fn d27b_links_4_one_step_that_seals_three_batches_answers_each_write_once_in_order() {
    let (mut t, _) = T::leader(dials());
    t.durable(2);
    assert_eq!(t.up(7, Role::Client, [0; 16]), []);
    let mut asks = Vec::new();
    for n in 1..=5u64 {
        asks.extend(big_write(n, &format!("r{n}"), KIB_400));
    }
    asks.extend(big_write(6, "r6", 10));
    assert_eq!(client_write_bytes(&mut t, 7, &asks), []);
    let batches = sealed(&t);
    assert_eq!(batches.iter().map(|b| b.1).collect::<Vec<_>>(), [2, 2, 2], "{batches:?}");
    assert!(batches.iter().all(|b| b.0 <= 1 << 20), "{batches:?}");
    commit_to(&mut t, 4);
    assert_eq!(answered(&t, 7), (1..=6).map(|n| (n, DONE)).collect::<Vec<_>>());
}

/// D28 (`links.4`; SHAPES question 27): a write more than any batch takes
/// in is refused `too-large` at once, with no row. Off, it is taken and
/// its batch passes the cap.
#[test]
fn d28_links_4_a_write_too_large_for_any_batch_is_refused_too_large_with_no_row() {
    let (mut t, _) = T::leader(dials());
    t.durable(2);
    assert_eq!(t.up(7, Role::Client, [0; 16]), []);
    assert_eq!(client_write_bytes(&mut t, 7, &big_write(1, "a", 1 << 20)), [(1, TOO_LARGE, None)]);
    assert_eq!(t.rows(), (vec![], false), "no row");
}

#[cfg(feature = "switch")]
#[test]
fn d28_links_4_off_bites() {
    bites("links.4", "d28_links_4_a_write_too_large_for_any_batch_is_refused_too_large_with_no_row");
}

/// A path call of method `m` on `[part0, "r"]`, ask `n` on its link,
/// number `n` of stream 6.
fn call_ask(n: u64) -> Vec<u8> {
    let part = part0();
    let mut path = Vec::new();
    wire::change::put_key(&mut path, &[Step::Text(&part), Step::Text("r")], &[]);
    let head = AskHead {
        ask: n,
        kind: AskKind::Call,
        resource: id(),
        check: None,
        stream: 6,
        number: n,
        floor: 0,
        copy: 0,
        call_id: n,
        time_left: 1_000,
        before: n - 1,
        stage: 0,
        path: &path,
        count: 0,
    };
    let mut out = Vec::new();
    let at = begin_ask(&mut out, &head);
    let mut v = Vec::new();
    put_value(&mut v, &Value::Int(7));
    wire::ask::put_call(&mut out, "m", &v);
    end_message(&mut out, at, 0).unwrap();
    out
}

/// The kind 9 items a take gives: each a handed-in write's number in its
/// run and its answer's code.
fn hand_answers(t: &mut T) -> Vec<(u64, u8)> {
    let mut buf = vec![0; 1 << 16];
    t.step(NodeIn::Line(LineCall::Take(&mut buf)));
    buf.truncate(usize::try_from(t.out.line).unwrap());
    let mut out = Vec::new();
    let mut b = &buf[..];
    while !b.is_empty() {
        let len = usize::try_from(u32::from_le_bytes(b[1..5].try_into().unwrap())).unwrap();
        if b[0] == 9 {
            let mut r = wire::Reader::new(&b[5..5 + len]);
            r.u32().unwrap();
            r.varint().unwrap();
            let number = r.varint().unwrap();
            assert_eq!(r.u8().unwrap(), ANSWER);
            let flags = r.u8().unwrap();
            let n = r.u32().unwrap();
            let a = wire::answer::answer(flags, r.take(u64::from(n)).unwrap(), &mut Keys::new()).unwrap();
            out.push((number, a.code));
        }
        b = &b[5 + len..];
    }
    out
}

/// D29 (`links.4`): a hand-in of three writes of 400 KiB, more than one
/// batch takes in, spans two batches in order, each at most 2^20 bytes:
/// the door stops before the third and Node hands in the rest with the
/// end. At the commit every write is answered `done` and the call ends.
/// Off, one batch of about 1.2 MiB.
#[test]
fn d29_links_4_a_hand_in_past_one_batch_spans_two_in_order() {
    let (mut t, _) = T::leader(dials());
    t.durable(2);
    assert_eq!(t.up(7, Role::Client, [0; 16]), []);
    assert_eq!(client_write_bytes(&mut t, 7, &call_ask(1)), [], "a call taken answers at its end");
    let mut h = Vec::new();
    let mut one = Vec::new();
    put_value(&mut one, &Value::Int(8));
    let head = wire::hand::Head { resource: id(), group: 0, link: 7, ask: 1 };
    wire::hand::put_hand_in(&mut h, &head, wire::hand::Outcome::Ended(&one), 3);
    let part = part0();
    let mut v = Vec::new();
    put_value(&mut v, &Value::Bytes(vec![7; KIB_400]));
    for n in 1..=3u64 {
        wire::hand::put_number(&mut h, n);
        let row = format!("h{n}");
        put_ask_write(
            &mut h,
            Type::Update,
            &[Step::Text(&part), Step::Text(&row)],
            &[],
            None,
            Some(&v),
            wire::ask::Guard::None,
        );
    }
    let len = u32::try_from(h.len()).unwrap().to_le_bytes();
    let entry = [&0u32.to_le_bytes()[..], &[0, 0], &len, &h].concat();
    t.step(NodeIn::Line(LineCall::HandIn(&entry)));
    let batches = sealed(&t);
    assert_eq!(batches.iter().map(|b| b.1).collect::<Vec<_>>(), [2, 1], "{batches:?}");
    assert!(batches.iter().all(|b| b.0 <= 1 << 20), "{batches:?}");
    commit_to(&mut t, 4);
    assert_eq!(answered(&t, 7), [(1, DONE)], "the call's end");
    assert_eq!(hand_answers(&mut t), [(1, DONE), (2, DONE), (3, DONE)]);
}

#[cfg(feature = "switch")]
#[test]
fn d29_links_4_off_bites() {
    bites("links.4", "d29_links_4_a_hand_in_past_one_batch_spans_two_in_order");
}

/// The rows a life hands out before it ends: a vote for PEER in term 1,
/// then entries 1 and 2 with 1 committed, each flushed.
fn a_life_before() -> Vec<Row> {
    let mut t = T::inside();
    t.heard(TO_PEER, &vote(PEER_ID, ME_ID, 1, (0, 0), false));
    t.durable(1);
    t.heard(TO_PEER, &append(PEER_ID, ME_ID, 1, (0, 0), 1, Kind::Entries, &[1, 1]));
    let last = *t.journal.keys().last().unwrap();
    t.durable(last);
    t.journal.values().cloned().collect()
}

/// This server in a life whose first chain number follows `rows`, with
/// `restore_at_open` as given, `NAME` opened; the restores the open asked.
fn a_life_after(rows: &[Row], restore: bool) -> (T, Vec<Restore>) {
    start();
    let first_chain = rows.last().unwrap().chain + 1;
    let d = Dials { first_chain, held: first_chain > 1, restore_at_open: restore, ..dials() };
    let mut t = T {
        node: Node::new(&opts(ME, &MEMBERS, Consensus::Inside(d))),
        tape: Tape::new(&Header { epoch: 2, member: ME }, 1),
        out: NodeOut::default(),
        journal: rows.iter().map(|r| (r.chain, r.clone())).collect(),
    };
    t.step(NodeIn::Line(LineCall::Open { name: NAME, options: &[8, 0] }));
    let asked = t.out.restores.clone();
    assert_eq!(t.up(TO_PEER, Role::Member, PEER), []);
    assert_eq!(t.up(TO_OTHER, Role::Member, OTHER), []);
    (t, asked)
}

/// D30 (spec/SHELL.md 5.1, "As built at H4c"): with `restore_at_open`, a
/// life that began on a journal holding rows restores its copies at the
/// open, as a reopen does: no copy before the restore's last piece, then
/// the copy keeps its vote, its term, its entries and its commit, and
/// `Node::copy` shows it so.
#[test]
fn d30_a_life_on_a_journal_restores_its_copies_at_the_open() {
    let rows = a_life_before();
    let last = rows.last().unwrap().chain;
    let (mut t, asked) = a_life_after(&rows, true);
    assert_eq!(asked, [Restore { resource: id(), last, group: None }]);
    assert_eq!((t.node.kept(1, 0), t.node.copy(1, 0)), (None, None), "no copy before the restore's last piece");
    t.step(NodeIn::Boot { first: 1, last, end: true, rows: &rows });
    assert_eq!(t.node.kept(1, 0), Some((2, 2)), "applied 1, entry 2 above it");
    let want = kernel::CopyView { term: 1, leader: None, leads: false, commit: 1, applied: 1, told: (1, None) };
    assert_eq!(t.node.copy(1, 0), Some(want));
    assert_eq!(t.node.group(1, 0).unwrap().0.applied(), 1);
    // OTHER's vote in the same term is refused: the copy voted for PEER.
    let s = t.heard(TO_OTHER, &vote(OTHER_ID, ME_ID, 1, (1, 2), false));
    assert_eq!(s, [(TO_OTHER, V::Voted { from: ME_ID, to: OTHER_ID, term: 1, pre: false, refused: true })]);
    // The next row follows the journal's last.
    t.heard(TO_PEER, &append(PEER_ID, ME_ID, 1, (1, 2), 2, Kind::Entries, &[1]));
    assert_eq!(t.rows().0.first(), Some(&entry(last + 1, 3, 1)));
}

/// D30: without the dial, the shell's first value, the same life starts
/// its copies empty at the open and asks no restore, as before H4c; so
/// does a life on a new journal with the dial on.
#[test]
fn d30_without_the_dial_or_on_a_new_journal_the_copies_start_empty() {
    let rows = a_life_before();
    let (t, asked) = a_life_after(&rows, false);
    assert_eq!(asked, []);
    assert_eq!(t.node.kept(1, 0), Some((1, 0)));
    let want = kernel::CopyView { term: 0, leader: None, leads: false, commit: 0, applied: 0, told: (0, None) };
    assert_eq!(t.node.copy(1, 0), Some(want));
    start();
    let mut t = T::new(Consensus::Inside(Dials { restore_at_open: true, ..dials() }));
    assert_eq!(t.node.kept(1, 0), Some((1, 0)), "first chain 1: nothing to restore");
    t.step(NodeIn::Line(LineCall::Open { name: "totals", options: &[8, 0] }));
    assert_eq!(t.out.restores, []);
}

/// Two batches a leader sealed, of writes 1 and 2 by a client: real
/// batches, which a follower's link reads strictly.
fn two_batches() -> (Vec<u8>, Vec<u8>) {
    let (mut t, _) = T::leader(dials());
    t.durable(2);
    assert_eq!(t.up(7, Role::Client, [0; 16]), []);
    let batch = |t: &T| {
        t.out.rows.iter().find_map(|r| match &r.body {
            RowBody::Entry { batch, .. } if !batch.is_empty() => Some(batch.clone()),
            _ => None,
        })
    };
    client_write_n(&mut t, 7, 1);
    let one = batch(&t).unwrap();
    client_write_n(&mut t, 7, 2);
    (one, batch(&t).unwrap())
}

/// The tape's events from byte `at` on, the header before it.
fn events_from(tape: &Tape, at: usize) -> Vec<wire::tape::Event<'_>> {
    let mut r = wire::num::Reader::new(&tape.buf[at..]);
    let mut out = Vec::new();
    while !r.is_done() {
        out.push(r.tape_event().unwrap());
    }
    out
}

/// D31 (R12; `input-recorder.3`'s third site, since H4c; SHAPES 10.4, kind
/// 1): under `Inside` a member frame whose batches the step wrote as entry
/// rows goes on the tape in its pointer form, naming those rows in the
/// frame's order, and the frame put back from them is the frame heard; a
/// frame whose batches the step did not write, as Raft already held them,
/// stays whole.
#[test]
fn d31_a_follower_s_frame_goes_on_the_tape_by_the_rows_it_wrote() {
    let (b1, b2) = two_batches();
    start();
    let mut t = T::inside();
    let mut m = Vec::new();
    let a = AppendHead {
        head: head(PEER_ID, ME_ID, 1),
        prev_term: 0,
        prev_index: 0,
        commit: 0,
        kind: Kind::Entries,
        context: None,
    };
    let at = rv::begin_append(&mut m, &a, 3);
    rv::put_entry(&mut m, 1, Some(&b1));
    rv::put_entry(&mut m, 1, None);
    rv::put_entry(&mut m, 1, Some(&b2));
    rv::end_append(&mut m, at, &a).unwrap();
    let whole = framed(&m);
    let from = t.tape.buf.len();
    t.heard(TO_PEER, &m);
    let rows: BTreeMap<u64, Vec<u8>> = t
        .out
        .rows
        .iter()
        .filter_map(|r| match &r.body {
            RowBody::Entry { batch, .. } if !batch.is_empty() => Some((r.chain, batch.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(rows.values().cloned().collect::<Vec<_>>(), [b1.clone(), b2.clone()]);
    let events = events_from(&t.tape, from);
    let wire::tape::Event::Pointed { link, count, rows: list, frame } = events[0] else {
        panic!("not the pointer form: {:?}", events[0]);
    };
    assert_eq!((link, count), (TO_PEER, 2));
    assert_eq!(wire::tape::chains(list).collect::<Vec<_>>(), rows.keys().copied().collect::<Vec<_>>());
    let mut again = Vec::new();
    wire::tape::put_back(frame, list, |c| rows.get(&c).map(Vec::as_slice), &mut again).unwrap();
    assert_eq!(again, whole);
    assert!(matches!(events[1], wire::tape::Event::Digest { .. }), "the digest after the event, as before");
    // The same frame again: Raft holds its entries, so the step writes no
    // entry row, and the frame stays whole.
    let from = t.tape.buf.len();
    t.heard(TO_PEER, &m);
    assert!(t.out.rows.iter().all(|r| !matches!(r.body, RowBody::Entry { .. })));
    let events = events_from(&t.tape, from);
    assert_eq!(events[0], wire::tape::Event::Frame { link: TO_PEER, frame: &whole });
}

/// D31's bite: with `input-recorder.3` off the frame stays whole.
#[cfg(feature = "switch")]
#[test]
fn d31_input_recorder_3_off_bites() {
    bites("input-recorder.3", "d31_a_follower_s_frame_goes_on_the_tape_by_the_rows_it_wrote");
}

/// A frame on a link with bit 31 set is the caller's fault, before its
/// record: the bit marks kind 1's pointer form (SHAPES 10.4).
#[test]
fn a_frame_on_a_link_with_bit_31_is_the_caller_s_fault_before_its_record() {
    let mut t = T::inside();
    let at = t.tape.buf.len();
    let f = framed(&appended(PEER_ID, ME_ID, 1, 0));
    let r = std::panic::catch_unwind(core::panic::AssertUnwindSafe(|| {
        t.node.step(NodeIn::Frame { link: TO_PEER | wire::tape::POINTED, bytes: &f }, &mut t.tape, &mut t.out);
    }));
    assert!(r.is_err());
    assert_eq!(t.tape.buf.len(), at, "nothing recorded");
}

/// D32 (`link-pings.1`, spec/SHELL.md 2.2, "As built at H6"): with
/// `Dials::ping_idle`, the shell's setting, Node pings every member link
/// that is up while it holds no group, so a member link does not fall
/// silent before the first open; without it, the world's, none goes after
/// the first.
#[test]
fn d32_link_pings_1_with_ping_idle_member_links_are_pinged_before_any_open() {
    start();
    let ms = dials().ping_ms;
    for (idle, want) in
        [(true, vec![(TO_PEER, V::Other(frame::PING)), (TO_OTHER, V::Other(frame::PING))]), (false, vec![])]
    {
        let consensus = Consensus::Inside(Dials { ping_idle: idle, ..dials() });
        let mut t = T {
            node: Node::new(&opts(ME, &MEMBERS, consensus)),
            tape: Tape::new(&Header { epoch: 1, member: ME }, 1),
            out: NodeOut::default(),
            journal: BTreeMap::new(),
        };
        t.tick(1);
        assert_eq!(t.up(TO_PEER, Role::Member, PEER), []);
        assert_eq!(t.up(TO_OTHER, Role::Member, OTHER), []);
        assert_eq!(t.up(7, Role::Client, [0; 16]), []);
        assert_eq!(t.tick(2 + ms), want, "ping_idle {idle}");
        assert_eq!(t.tick(3 + 2 * ms), want, "ping_idle {idle}: again a ping time later");
    }
}

#[cfg(feature = "switch")]
#[test]
fn d32_link_pings_1_off_bites() {
    bites("link-pings.1", "d32_link_pings_1_with_ping_idle_member_links_are_pinged_before_any_open");
}

/// D33 (`links.8`'s kernel half, spec/SHELL.md 2.2, "As built at H6"):
/// `Node::step_frame` walks the parts the link thread read, and reads no
/// frame itself. A client's write stepped with its parts is answered as
/// one stepped plain; the same parts lent beside a frame whose checksum
/// is broken are still taken, which only a Node that reads no frame does;
/// parts with no message leave the frame to Node's own read, which closes
/// that link `bad-shape`; and the caller's parts come back as they went.
#[test]
fn d33_links_8_node_takes_the_link_thread_s_parts_and_reads_no_frame() {
    use wire::parts::{Limits, Parts};
    let limits =
        Limits { version: frame::VERSION, frame: frame::CAP, batch: 1 << 20, bound: wire::raft::MOST, again: true };
    let parts_of = |f: &[u8]| {
        let mut p = Parts::default();
        wire::parts::read(f, Role::Client, &limits, &mut Keys::new(), &mut Vec::new(), &mut p).unwrap();
        p
    };
    let answers = |t: &T, link: u32| -> Vec<(u64, u8)> {
        let mut out = Vec::new();
        for (_, f) in t.out.frames.iter().filter(|(l, _)| *l == link) {
            for m in frame::read(f, frame::CAP).unwrap().messages() {
                let a = wire::answer::answer(m.flags, m.body, &mut Keys::new()).unwrap();
                out.push((a.ask, a.code));
            }
        }
        out
    };
    // Plain, then with the link thread's parts: the same answers.
    let (mut plain, _) = T::leader(dials());
    plain.durable(2);
    assert_eq!(plain.up(7, Role::Client, [0; 16]), []);
    assert_eq!(client_write_n(&mut plain, 7, 1), []);
    let rows = plain.out.rows.len();
    assert!(rows > 0, "the write was judged and its batch handed out");
    let (mut t, _) = T::leader(dials());
    t.durable(2);
    assert_eq!(t.up(7, Role::Client, [0; 16]), []);
    let f = framed(&write_n(1));
    let mut parts = parts_of(&f);
    let before = parts.clone();
    t.node.step_frame(7, &f, &mut parts, &mut t.tape, &mut t.out);
    assert_eq!(parts, before, "the parts come back as they went");
    assert_eq!((t.out.closed.clone(), t.out.rows.len()), (vec![], rows), "taken as the plain step took it");
    // A frame with a broken checksum, lent the good frame's parts: taken,
    // since Node walks the parts and runs no frame read.
    let g = framed(&write_n(2));
    let mut parts = parts_of(&g);
    let mut broken = g.clone();
    broken[9] ^= 0xff;
    assert!(frame::read(&broken, frame::CAP).is_err(), "the planted frame does not read");
    t.node.step_frame(7, &broken, &mut parts, &mut t.tape, &mut t.out);
    assert!(t.out.closed.is_empty() && !t.out.rows.is_empty(), "the lent parts were taken: {:?}", t.out.closed);
    assert!(answers(&t, 7).iter().all(|&(_, code)| code != 5), "no bad-shape");
    // Parts with no message: Node reads the frame itself, and the broken
    // one closes its link.
    let mut none = Parts::default();
    t.node.step_frame(7, &broken, &mut none, &mut t.tape, &mut t.out);
    assert_eq!(t.out.closed, [(7, 5)], "read by Node itself, closed bad-shape");
}

/// A leader of group 0 in term 1 with the memory cap at 0, so its floor
/// is its applied index: 30 writes taken by PEER, while OTHER, holding
/// index 1 alone, comes back 30 entries below the floor; the last tick's
/// steady time. From the tick after it, both voters answer each heartbeat.
fn far_below() -> (T, u64) {
    let (mut t, ms) = T::leader(Dials { memory_cap: 0, ..dials() });
    t.durable(2);
    t.heard(TO_PEER, &appended(PEER_ID, ME_ID, 1, 1));
    t.heard(TO_OTHER, &appended(OTHER_ID, ME_ID, 1, 1));
    assert_eq!(t.up(7, Role::Client, [0; 16]), []);
    for n in 1..=30 {
        assert_eq!(client_write_n(&mut t, 7, n), []);
        let chain = t.out.rows.last().unwrap().chain;
        t.durable(chain);
        t.heard(TO_PEER, &appended(PEER_ID, ME_ID, 1, n + 1));
    }
    t.tick(ms + 1);
    assert_eq!(t.node.kept(1, 0), Some((32, 31)));
    t.heard(TO_OTHER, &refused(OTHER_ID, ME_ID, 1, 31, (1, 1)));
    (t, ms + 1)
}

/// D34 (2.6, "A pin's release, fixed"): a voter that answers every
/// heartbeat keeps its pin for as long as its catch-up takes, though
/// check-quorum clears its recent activity once each election timeout.
/// With the memory cap at 0 the floor is the applied index; the voter comes
/// back holding index 1 alone, 30 entries below the floor, and the reader
/// gives three entries a read, two of them below the floor, one read a
/// tick: about 15 reads, past one election timeout of ticks. As built
/// before the fix, the pin went at the first tick after a clear, the floor
/// rose back over what was read, and the reads started again for ever.
#[test]
fn d34_a_voter_that_answers_keeps_its_pin_past_an_election_timeout() {
    let (mut t, ms) = far_below();
    let mut asked = Vec::new();
    let mut at = ms + 1;
    let mut sent = false;
    while !sent {
        t.tick(at);
        at += 1;
        if let Some(b) = t.out.backs.first().cloned() {
            asked.push((b.first, b.last));
            t.answer(&b, 3);
        }
        t.heard(TO_PEER, &beat_answer(PEER_ID, ME_ID, 1));
        let s = t.heard(TO_OTHER, &beat_answer(OTHER_ID, ME_ID, 1));
        sent =
            s.iter().any(|(l, v)| *l == TO_OTHER && matches!(v, V::Append { prev: (1, 1), kind: Kind::Entries, .. }));
        assert!(at < ms + 100, "not caught up in 100 ticks; the reads asked: {asked:?}");
    }
    let want: Vec<(u64, u64)> = (0..15).map(|k| (1, 31 - 2 * k)).collect();
    assert_eq!(asked, want, "each read once, from the voter's next less one up to the floor as it falls");
    assert!(at - ms > 1 + 10, "the catch-up outlasted an election timeout, so a clear came inside it");
    t.heard(TO_OTHER, &appended(OTHER_ID, ME_ID, 1, 31));
    t.tick(at);
    assert_eq!(t.node.kept(1, 0), Some((32, 31)), "caught up, the pin let go");
}

/// D34: Node looks at a pinned voter's recent activity before each Raft
/// tick it gives, so a `Tick` that gives a run of them, after a pause,
/// misses no answer. The leader came in just after the tick at `ms - 1`,
/// so its Raft clears the voters' activity at the tick at `ms + 9`, and
/// again at `ms + 19`. OTHER, pinned, answers after the clear at
/// `ms + 9`; then one `Tick` gives ten Raft ticks, the last of them the
/// next clear. Raft's own check there counts OTHER active, and its pin
/// stays; a look only at the floor saw it last before the first clear,
/// eleven ticks back, and let the pin go.
#[test]
fn d34_a_run_of_raft_ticks_in_one_tick_misses_no_answer() {
    let (mut t, ms) = far_below();
    for at in ms + 1..ms + 9 {
        t.tick(at);
        let b = t.out.backs.first().cloned().expect("a read a tick while the voter answers");
        t.answer(&b, 3);
        t.heard(TO_PEER, &beat_answer(PEER_ID, ME_ID, 1));
        t.heard(TO_OTHER, &beat_answer(OTHER_ID, ME_ID, 1));
    }
    let pinned = t.node.kept(1, 0).unwrap();
    assert!(pinned.0 < 32, "pinned below the floor: {pinned:?}");
    t.tick(ms + 9);
    assert_eq!(t.out.backs, [], "the clear: OTHER is not recently active at this floor");
    assert_eq!(t.node.kept(1, 0), Some(pinned), "nor long enough to lose its pin");
    t.heard(TO_PEER, &beat_answer(PEER_ID, ME_ID, 1));
    t.heard(TO_OTHER, &beat_answer(OTHER_ID, ME_ID, 1));
    t.tick(ms + 19);
    assert_eq!(t.out.backs, [], "the next clear, the last of the run");
    assert_eq!(t.node.kept(1, 0), Some(pinned), "OTHER answered inside the last election timeout: still pinned");
}

/// D35 (2.8, "A resource's notices told in parts"): a resource closed and
/// opened again restores its copies from the journal, and the restore's
/// applies make one notices item of every record restored, which can pass
/// the main thread's room (at H6, about 31,000 entries made 1.5 MB against
/// 1 MiB). A take into a room too small for it gives it in parts, each an
/// item of kind 7 for group 0 with whole notices, kind 13 after each take
/// but the last, and the parts joined are the item a take with room
/// gives. Red before the cut: the first take panicked.
#[test]
fn d35_a_reopen_s_notices_past_the_take_room_are_told_in_parts() {
    let make = || {
        let (mut t, _) = T::leader(dials());
        t.durable(2);
        t.heard(TO_PEER, &appended(PEER_ID, ME_ID, 1, 1));
        t.heard(TO_OTHER, &appended(OTHER_ID, ME_ID, 1, 1));
        assert_eq!(t.up(7, Role::Client, [0; 16]), []);
        // Forty rows, so forty notices (one a row a take, spec/SURFACE.md
        // 5.15).
        for n in 1..=40 {
            assert_eq!(client_write_bytes(&mut t, 7, &write_row(n, wire::ask::Guard::None, &format!("r{n}"))), []);
            let chain = t.out.rows.last().unwrap().chain;
            t.durable(chain);
            t.heard(TO_PEER, &appended(PEER_ID, ME_ID, 1, n + 1));
        }
        assert_eq!(t.node.group(1, 0).unwrap().0.applied(), 41);
        let mut buf = vec![0; 1 << 16];
        t.step(NodeIn::Line(LineCall::Take(&mut buf)));
        t.step(NodeIn::Line(LineCall::Close { resource: 1 }));
        t.step(NodeIn::Line(LineCall::Open { name: NAME, options: &[8, 0] }));
        let last = *t.journal.keys().last().unwrap();
        assert_eq!(t.out.restores, [Restore { resource: id(), last, group: None }]);
        let rows: Vec<Row> = t.journal.values().cloned().collect();
        t.step(NodeIn::Boot { first: 1, last, end: true, rows: &rows });
        assert_eq!(t.node.group(2, 0).unwrap().0.applied(), 41, "the restore applied every entry");
        t
    };
    let take = |t: &mut T, room: usize| {
        let mut buf = vec![0; room];
        t.step(NodeIn::Line(LineCall::Take(&mut buf)));
        buf.truncate(usize::try_from(t.out.line).unwrap());
        let mut b = &buf[..];
        let mut out = Vec::new();
        while !b.is_empty() {
            let len = usize::try_from(u32::from_le_bytes(b[1..5].try_into().unwrap())).unwrap();
            out.push((b[0], b[5..5 + len].to_vec()));
            b = &b[5 + len..];
        }
        out
    };
    let whole = take(&mut make(), 1 << 16);
    assert_eq!(
        whole.iter().map(|i| i.0).collect::<Vec<_>>(),
        [7, 10],
        "the restore's notices, then the open's kind 10"
    );
    let notices = &whole[0].1;
    let mut group = id().to_vec();
    group.extend_from_slice(&0u16.to_le_bytes());
    assert!(notices.starts_with(&group) && notices.len() > 120, "{} bytes", notices.len());
    // Each notice's end, read on its own: nothing listens, so a notice is
    // its flags, its row and its version (SHAPES 10.6).
    let mut ends = Vec::new();
    let mut r = wire::Reader::new(&notices[18..]);
    while !r.is_done() {
        r.u8().unwrap();
        r.varint().unwrap();
        r.position().unwrap();
        ends.push(notices.len() - 18 - r.rest().len());
    }
    assert_eq!(ends.len(), 40, "a notice for each write restored");
    let mut t = make();
    let room = 64;
    let mut joined = group.clone();
    let mut after = Vec::new();
    let mut takes = 0;
    loop {
        let got = take(&mut t, room);
        takes += 1;
        assert!(takes < 100);
        let more = got.last().is_some_and(|i| i.0 == 13);
        for (k, body) in got.iter().filter(|i| i.0 != 13) {
            if *k == 7 {
                assert!(after.is_empty() && body.starts_with(&group) && body.len() > group.len());
                joined.extend_from_slice(&body[group.len()..]);
                assert!(ends.contains(&(joined.len() - 18)), "a part ends at a notice's end");
            } else {
                after.push((*k, body.clone()));
            }
        }
        if !more {
            break;
        }
    }
    assert!(takes > 3, "{takes} takes");
    assert_eq!(&joined, notices, "the parts joined are the whole item, in apply order");
    assert_eq!(after, [whole[1].clone()], "the open's kind 10 after the last part");
}

/// Call 4's rows, read back: each `(kind, body)`.
fn health_rows(bytes: &[u8]) -> Vec<(u8, Vec<u8>)> {
    let mut r = wire::Reader::new(bytes);
    let mut rows = Vec::new();
    while !r.is_done() {
        let kind = r.u8().unwrap();
        let len = r.varint().unwrap();
        rows.push((kind, r.take(len).unwrap().to_vec()));
    }
    rows
}

/// Call 4 (SHAPES 10.5, slice 1's least; spec/SHELL.md 2.8, as built at
/// H8): the journal row, each copy's group row by resource id and group,
/// then each member link up by link, whole rows only, and on the tape as
/// kind 16 with its buffer's size.
#[test]
fn d36_call_4_reads_health_in_whole_rows() {
    let (mut t, _) = T::leader(dials());
    let mut buf = vec![0xee; 256];
    let from = t.tape.buf.len();
    t.step(NodeIn::Line(LineCall::Health(&mut buf)));
    let n = usize::try_from(t.out.line).unwrap();
    let rows = health_rows(&buf[..n]);
    let group = |g: u16, role: u8, term: u64, leader: u64, commit: u64, applied: u64| {
        let mut b = id().to_vec();
        b.extend_from_slice(&g.to_le_bytes());
        b.push(role);
        for v in [term, leader, commit, applied] {
            wire::num::put_varint(&mut b, v);
        }
        (1, b)
    };
    let copies = t.node.copies().map(|((_, g), v)| (g, v.commit, v.applied)).collect::<Vec<_>>();
    assert_eq!(copies.len(), 2);
    let (c0, a0) = (copies[0].1, copies[0].2);
    let (c1, a1) = (copies[1].1, copies[1].2);
    // This server is the members' first, so its place plus 1 is 1.
    let want = vec![
        (3, vec![1]),
        group(0, 1, 1, 1, c0, a0),
        group(1, 2, 0, 0, c1, a1),
        (2, [TO_PEER.to_le_bytes().as_slice(), &[1]].concat()),
        (2, [TO_OTHER.to_le_bytes().as_slice(), &[1]].concat()),
    ];
    assert_eq!(rows, want);
    assert!(buf[n..].iter().all(|&b| b == 0xee), "nothing past the rows is written");
    let events = events_from(&t.tape, from);
    assert!(
        events.iter().any(|e| matches!(e, wire::tape::Event::Health { room: 256 })),
        "a read of health is on the tape with its buffer's size: {events:?}"
    );
    // A buffer that holds the journal row and the first group row, and part
    // of the second, gets the two whole rows alone.
    let two: usize = 3 + (2 + want[1].1.len());
    let mut small = vec![0u8; two + 4];
    t.step(NodeIn::Line(LineCall::Health(&mut small)));
    assert_eq!(t.out.line, u64::try_from(two).unwrap());
    assert_eq!(health_rows(&small[..two]), want[..2]);
    // A buffer that ends exactly at the second row's end holds both rows
    // (H8's review, plant C: a row that fits exactly left out).
    let mut exact = vec![0u8; two];
    t.step(NodeIn::Line(LineCall::Health(&mut exact)));
    assert_eq!(t.out.line, u64::try_from(two).unwrap(), "a row that ends at the buffer's end fits");
    assert_eq!(health_rows(&exact), want[..2]);
    let mut none = vec![0u8; 2];
    t.step(NodeIn::Line(LineCall::Health(&mut none)));
    assert_eq!(t.out.line, 0, "a buffer that holds no whole row gets none");
}
