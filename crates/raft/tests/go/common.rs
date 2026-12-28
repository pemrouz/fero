// Copyright 2015 The etcd Authors
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.
//
// This file is a Rust port of etcd raft (go.etcd.io/raft/v3) at commit
// c51f010c851edd0dada5af41bafbf68e54617767. See ../../NOTICE.

//! The helpers that Go's raft tests share: those of `raft_test.go`,
//! `commitNoopEntry` and `acceptAndReply` of `raft_paper_test.go`, and
//! `ltoa` and `diffu` of `diff_test.go`.
//!
//! What differs from Go, and why:
//! - A Go test and its raft hold the same `*MemoryStorage`. Here both hold a
//!   [`SharedStorage`]: a clone is the same storage, and `ms()` opens it.
//! - A Go test keeps its `*raft` after it gave it to a network. Here the
//!   network owns its peers: read one with `nt.raft(1)`, change it with
//!   `nt.raft_mut(1)`.
//! - Go's nil peer and `nopStepper` are `Nil` and `NopStepper` of
//!   [`StateMachine`]; `r.into()` makes a raft a peer.
//! - Go draws the election jitter and the network's drops from global random
//!   sources. Here one seeded source per thread serves both. The test runner
//!   gives each test its own thread, so a test draws the same numbers each run.

// The files that use these helpers do not all use each of them.
#![allow(dead_code)]

extern crate std;

use crate::log::RaftLog;
use crate::node::Ready;
use crate::num::{ix, len64};
use crate::raft::{new_raft, noLimit, Config, Raft, Rand, RandRef, StateType};
use crate::raftpb as pb;
use crate::rawnode::RawNode;
use crate::seeded::{self, Seeded};
use crate::storage::{Error, MemoryStorage, Storage};
use crate::tracker::{Progress, ProgressTracker};
use crate::util::describe_message;
use alloc::boxed::Box;
use alloc::collections::{BTreeMap, BTreeSet, VecDeque};
use alloc::format;
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::{RefCell, RefMut};
use core::mem::take;

// Go's `index(3).terms(2)` is `index_terms(3, &[2])`.
#[allow(unused_imports)]
pub(crate) use super::log::{index_term_range, index_terms, raft_logger};

std::thread_local! {
    /// Go's `globalRand`, and its `rand.Float64`.
    static GLOBAL_RAND: RandRef = seeded::source(1);
}

/// Go's `*MemoryStorage`: every clone is the same storage.
#[derive(Clone, Debug)]
pub(crate) struct SharedStorage(Rc<RefCell<MemoryStorage>>);

impl SharedStorage {
    /// NewMemoryStorage.
    pub(crate) fn new() -> SharedStorage {
        SharedStorage(Rc::new(RefCell::new(MemoryStorage::new())))
    }

    /// Go's `&MemoryStorage{ents: ents}`.
    pub(crate) fn with_ents(ents: Vec<pb::Entry>) -> SharedStorage {
        let s = SharedStorage::new();
        s.ms().ents = ents;
        s
    }

    /// The storage itself, for its own methods and fields. Drop it before the
    /// raft that shares the storage runs again.
    pub(crate) fn ms(&self) -> RefMut<'_, MemoryStorage> {
        self.0.borrow_mut()
    }
}

impl Storage for SharedStorage {
    fn initial_state(&self) -> Result<(Option<pb::HardState>, pb::ConfState), Error> {
        self.0.borrow().initial_state()
    }

    fn entries(&self, lo: u64, hi: u64, max_size: u64) -> Result<Vec<pb::Entry>, Error> {
        self.0.borrow().entries(lo, hi, max_size)
    }

    fn term(&self, i: u64) -> Result<u64, Error> {
        self.0.borrow().term(i)
    }

    fn last_index(&self) -> Result<u64, Error> {
        self.0.borrow().last_index()
    }

    fn first_index(&self) -> Result<u64, Error> {
        self.0.borrow().first_index()
    }

    fn snapshot(&self) -> Result<pb::Snapshot, Error> {
        self.0.borrow().snapshot()
    }
}

pub(crate) type TestRaft = Raft<SharedStorage>;
pub(crate) type TestConfig = Config<SharedStorage>;
/// Go's `func(*Config)`, which may be nil.
pub(crate) type ConfigFunc = Option<fn(&mut TestConfig)>;

/// A message with only what every Go literal sets. Fill in the rest with
/// `pb::Message { term: Some(2), ..msg(1, 2, pb::MsgApp) }`.
pub(crate) fn msg(from: u64, to: u64, r#type: pb::MessageType) -> pb::Message {
    pb::Message { from: Some(from), to: Some(to), r#type: Some(r#type), ..Default::default() }
}

/// Go's `pb.Entry{Data: data}`.
pub(crate) fn data_entry(data: &[u8]) -> pb::Entry {
    pb::Entry { data: Some(data.to_vec().into()), ..Default::default() }
}

/// A MsgProp of one entry that holds `data`.
pub(crate) fn prop(from: u64, to: u64, data: &[u8]) -> pb::Message {
    pb::Message { entries: alloc::vec![data_entry(data)], ..msg(from, to, pb::MsgProp) }
}

/// requireEqualEntries asserts that two entry slices are semantically equal.
/// Rust's `==` compares as Go's `proto.Equal` does: field by field, and an
/// absent field is not equal to its zero value.
#[track_caller]
pub(crate) fn require_equal_entries(expected: &[pb::Entry], actual: &[pb::Entry]) {
    assert_eq!(expected.len(), actual.len());
    for (i, (e, a)) in expected.iter().zip(actual).enumerate() {
        assert_eq!(e, a, "entry {i} mismatch");
    }
}

/// assertEqualMessages asserts that two message slices are semantically equal.
#[track_caller]
pub(crate) fn assert_equal_messages(expected: &[pb::Message], actual: &[pb::Message]) {
    assert_eq!(expected.len(), actual.len());
    for (i, (e, a)) in expected.iter().zip(actual).enumerate() {
        assert_eq!(e, a, "message {i} mismatch");
    }
}

/// requireEqualReady asserts that two Ready values are semantically equal.
#[track_caller]
pub(crate) fn require_equal_ready(expected: &Ready, actual: &Ready) {
    require_equal_entries(&expected.entries, &actual.entries);
    require_equal_entries(&expected.committed_entries, &actual.committed_entries);
    assert_equal_messages(&expected.messages, &actual.messages);
    assert_eq!(expected, actual);
}

/// nextEnts returns the appliable entries and updates the applied index.
/// `s` is the storage that `r` holds.
pub(crate) fn next_ents(r: &mut TestRaft, s: &SharedStorage) -> Vec<pb::Entry> {
    // Append unstable entries.
    s.ms().append(r.raft_log.next_unstable_ents()).unwrap();
    r.raft_log.stable_to(r.raft_log.last_entry_id());

    // Run post-append steps.
    r.advance_messages_after_append();

    // Return committed entries.
    let ents = r.raft_log.next_committed_ents(true);
    r.raft_log.applied_to(r.raft_log.committed, 0 /* size */);
    ents
}

#[track_caller]
pub(crate) fn must_append_entry<S: Storage>(r: &mut Raft<S>, ents: Vec<pb::Entry>) {
    assert!(r.append_entry(ents), "entry unexpectedly dropped");
}

impl<S: Storage> Raft<S> {
    pub(crate) fn read_messages(&mut self) -> Vec<pb::Message> {
        self.advance_messages_after_append();
        take(&mut self.msgs)
    }

    pub(crate) fn advance_messages_after_append(&mut self) {
        loop {
            let msgs = self.take_messages_after_append();
            if msgs.is_empty() {
                break;
            }
            // Go drops the error here too.
            let _ = self.step_or_send(msgs);
        }
    }

    pub(crate) fn take_messages_after_append(&mut self) -> Vec<pb::Message> {
        take(&mut self.msgs_after_append)
    }

    pub(crate) fn step_or_send(&mut self, msgs: Vec<pb::Message>) -> Result<(), Error> {
        for m in msgs {
            if m.get_to() == self.id {
                self.step(m)?;
            } else {
                self.msgs.push(m);
            }
        }
        Ok(())
    }
}

pub(crate) fn ents_with_config(config_func: ConfigFunc, terms: &[u64]) -> TestRaft {
    let storage = SharedStorage::new();
    for (i, &term) in (0_u64..).zip(terms) {
        storage.ms().append(&index_terms(i + 1, &[term])).unwrap();
    }
    let mut cfg = new_test_config(1, 5, 1, storage);
    if let Some(f) = config_func {
        f(&mut cfg);
    }
    let mut sm = new_raft(cfg);
    sm.reset(terms[terms.len() - 1]);
    sm
}

/// votedWithConfig creates a raft state machine with Vote and Term set
/// to the given value but no log entries (indicating that it voted in
/// the given term but has not received any logs).
pub(crate) fn voted_with_config(config_func: ConfigFunc, vote: u64, term: u64) -> TestRaft {
    let storage = SharedStorage::new();
    storage
        .ms()
        .set_hard_state(Some(pb::HardState { vote: Some(vote), term: Some(term), ..Default::default() }))
        .unwrap();
    let mut cfg = new_test_config(1, 5, 1, storage);
    if let Some(f) = config_func {
        f(&mut cfg);
    }
    let mut sm = new_raft(cfg);
    sm.reset(term);
    sm
}

#[track_caller]
pub(crate) fn expect_one_message<S: Storage>(r: &mut Raft<S>) -> pb::Message {
    let mut msgs = r.read_messages();
    assert_eq!(1, msgs.len(), "expect one message");
    msgs.remove(0)
}

/// Go's `stateMachine` interface, by the three things that a test puts
/// behind it.
pub(crate) enum StateMachine {
    /// Go's nil: the network makes a new raft in its place.
    Nil,
    Raft(Box<TestRaft>),
    /// Go's `nopStepper`, a `blackHole`: it drops all it gets.
    NopStepper,
}

impl From<TestRaft> for StateMachine {
    fn from(r: TestRaft) -> StateMachine {
        StateMachine::Raft(Box::new(r))
    }
}

/// Go's `msgHook`: true sends the message, false drops it.
pub(crate) type MsgHook = Box<dyn FnMut(&pb::Message) -> bool>;

pub(crate) struct Network {
    /// Go's optional `t`: when true, each message is logged.
    pub(crate) t: bool,

    pub(crate) peers: BTreeMap<u64, StateMachine>,
    /// The storages of the rafts that the network made. A raft that the test
    /// made has none here, as in Go.
    pub(crate) storage: BTreeMap<u64, SharedStorage>,
    pub(crate) dropm: BTreeMap<Connem, f64>,
    pub(crate) ignorem: BTreeSet<pb::MessageType>,

    /// msgHook is called for each message sent. It may inspect the
    /// message and return true to send it or false to drop it.
    pub(crate) msg_hook: Option<MsgHook>,
}

/// newNetwork initializes a network from peers.
/// A nil node will be replaced with a new *stateMachine.
/// A *stateMachine will get its k, id.
/// When using stateMachine, the address list is always [1, n].
pub(crate) fn new_network(peers: Vec<StateMachine>) -> Network {
    new_network_with_config(None, peers)
}

/// newNetworkWithConfig is like newNetwork but calls the given func to
/// modify the configuration of any state machines it creates.
pub(crate) fn new_network_with_config(config_func: ConfigFunc, peers: Vec<StateMachine>) -> Network {
    let peer_addrs = ids_by_size(len64(&peers));

    let mut npeers = BTreeMap::new();
    let mut nstorage = BTreeMap::new();

    for (&id, p) in peer_addrs.iter().zip(peers) {
        let sm = match p {
            StateMachine::Nil => {
                let storage = new_test_memory_storage(&[with_peers(&peer_addrs)]);
                nstorage.insert(id, storage.clone());
                let mut cfg = new_test_config(id, 10, 1, storage);
                if let Some(f) = config_func {
                    f(&mut cfg);
                }
                new_raft(cfg).into()
            }
            StateMachine::Raft(mut v) => {
                // TODO(tbg): this is all pretty confused. Clean this up.
                let learners = v.trk.config.learners.clone().unwrap_or_default();
                v.id = id;
                v.trk = ProgressTracker::make(v.trk.max_inflight, v.trk.max_inflight_bytes);
                if !learners.is_empty() {
                    v.trk.config.learners = Some(BTreeSet::new());
                }
                for &addr in &peer_addrs {
                    let mut pr = Progress::default();
                    if learners.contains(&addr) {
                        pr.is_learner = true;
                        v.trk.config.learners.get_or_insert_default().insert(addr);
                    } else {
                        v.trk.config.voters.0[0].0.insert(addr);
                    }
                    v.trk.progress.insert(addr, pr);
                }
                v.reset(v.term);
                StateMachine::Raft(v)
            }
            StateMachine::NopStepper => StateMachine::NopStepper,
        };
        npeers.insert(id, sm);
    }
    Network {
        t: false,
        peers: npeers,
        storage: nstorage,
        dropm: BTreeMap::new(),
        ignorem: BTreeSet::new(),
        msg_hook: None,
    }
}

pub(crate) fn pre_vote_config(c: &mut TestConfig) {
    c.pre_vote = true;
}

impl Network {
    /// Go's `nw.peers[id].(*raft)`, which panics when the peer is no raft.
    #[track_caller]
    pub(crate) fn raft(&self, id: u64) -> &TestRaft {
        match self.peers.get(&id) {
            Some(StateMachine::Raft(r)) => r,
            _ => panic!("peer {id} is not a raft"),
        }
    }

    /// As `raft`, for writing.
    #[track_caller]
    pub(crate) fn raft_mut(&mut self, id: u64) -> &mut TestRaft {
        match self.peers.get_mut(&id) {
            Some(StateMachine::Raft(r)) => r,
            _ => panic!("peer {id} is not a raft"),
        }
    }

    /// The peers that are rafts, by id: Go's walk over `nw.peers` with
    /// `if sm, ok := p.(*raft); ok`.
    pub(crate) fn rafts(&self) -> impl Iterator<Item = (u64, &TestRaft)> {
        self.peers.iter().filter_map(|(&id, p)| match p {
            StateMachine::Raft(r) => Some((id, &**r)),
            _ => None,
        })
    }

    /// Go's `nw.send(msgs...)` for one message, which nearly every test sends.
    pub(crate) fn send(&mut self, m: pb::Message) {
        self.send_all(alloc::vec![m]);
    }

    /// Go's `nw.send(msgs...)`: sends the messages and all that they lead to.
    // The runner shows a test's output only when the test fails.
    #[allow(clippy::print_stdout)]
    pub(crate) fn send_all(&mut self, msgs: Vec<pb::Message>) {
        let mut msgs = VecDeque::from(msgs);
        while let Some(m) = msgs.pop_front() {
            if self.t {
                std::println!("{}", describe_message(&m, None));
            }
            let replies = match self.peers.get_mut(&m.get_to()) {
                Some(StateMachine::Raft(p)) => {
                    let _ = p.step(m);
                    p.advance_messages_after_append();
                    p.read_messages()
                }
                Some(StateMachine::NopStepper) => Vec::new(),
                Some(StateMachine::Nil) | None => panic!("no peer {}: nil pointer dereference", m.get_to()),
            };
            msgs.extend(self.filter(replies));
        }
    }

    pub(crate) fn drop(&mut self, from: u64, to: u64, perc: f64) {
        self.dropm.insert(Connem { from, to }, perc);
    }

    pub(crate) fn cut(&mut self, one: u64, other: u64) {
        self.drop(one, other, 2.0); // always drop
        self.drop(other, one, 2.0); // always drop
    }

    pub(crate) fn isolate(&mut self, id: u64) {
        for i in 0..self.peers.len() as u64 {
            let nid = i + 1;
            if nid != id {
                self.drop(id, nid, 1.0); // always drop
                self.drop(nid, id, 1.0); // always drop
            }
        }
    }

    pub(crate) fn ignore(&mut self, t: pb::MessageType) {
        self.ignorem.insert(t);
    }

    pub(crate) fn recover(&mut self) {
        self.dropm.clear();
        self.ignorem.clear();
    }

    pub(crate) fn filter(&mut self, msgs: Vec<pb::Message>) -> Vec<pb::Message> {
        let mut mm = Vec::new();
        for m in msgs {
            if self.ignorem.contains(&m.get_type()) {
                continue;
            }
            // hups never go over the network, so don't drop them but panic
            assert_ne!(pb::MsgHup, m.get_type(), "unexpected msgHup");
            let perc = self.dropm.get(&Connem { from: m.get_from(), to: m.get_to() }).copied().unwrap_or(0.0);
            if rand_float64() < perc {
                continue;
            }
            if let Some(hook) = &mut self.msg_hook {
                if !hook(&m) {
                    continue;
                }
            }
            mm.push(m);
        }
        mm
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Connem {
    pub(crate) from: u64,
    pub(crate) to: u64,
}

/// Go's `rand.Float64()`: a number in [0, 1).
// Only the test network's drop rate is a float; no raft state is.
#[allow(clippy::float_arithmetic)]
fn rand_float64() -> f64 {
    let n = GLOBAL_RAND.with(|r| r.intn(1 << 32));
    f64::from(u32::try_from(n).unwrap()) / 4_294_967_296.0
}

/// Go's `rand.Intn(n)`, from the generator that a random test seeds itself.
pub(crate) fn rand_intn(r: &Seeded, n: u64) -> u64 {
    assert_ne!(0, n, "Go's Intn panics here");
    u64::try_from(r.intn(i64::try_from(n).unwrap())).unwrap()
}

/// Go's `rand.Perm(n)`: the numbers in [0, n), shuffled.
pub(crate) fn rand_perm(r: &Seeded, n: u64) -> Vec<u64> {
    let mut m: Vec<u64> = (0..n).collect();
    for i in 1..n {
        m.swap(ix(i), ix(rand_intn(r, i + 1)));
    }
    m
}

pub(crate) fn ids_by_size(size: u64) -> Vec<u64> {
    (1..=size).collect()
}

/// setRandomizedElectionTimeout set up the value by caller instead of choosing
/// by system, in some test scenario we need to fill in some expected value to
/// ensure the certainty
pub(crate) fn set_randomized_election_timeout<S: Storage>(r: &mut Raft<S>, v: i64) {
    r.randomized_election_timeout = v;
}

pub(crate) fn new_test_config<S: Storage>(id: u64, election: i64, heartbeat: i64, storage: S) -> Config<S> {
    Config {
        election_tick: election,
        heartbeat_tick: heartbeat,
        max_size_per_msg: noLimit,
        max_inflight_msgs: 256,
        rand: GLOBAL_RAND.with(Clone::clone),
        ..seeded::config(id, storage, 0)
    }
}

pub(crate) type TestMemoryStorageOption = Box<dyn Fn(&mut MemoryStorage)>;

pub(crate) fn with_peers(peers: &[u64]) -> TestMemoryStorageOption {
    let peers = peers.to_vec();
    Box::new(move |ms| {
        let md = pb::ensure_snapshot_metadata(&mut ms.snapshot.metadata);
        pb::ensure_conf_state(&mut md.conf_state).voters = peers.clone();
    })
}

pub(crate) fn with_learners(learners: &[u64]) -> TestMemoryStorageOption {
    let learners = learners.to_vec();
    Box::new(move |ms| {
        let md = pb::ensure_snapshot_metadata(&mut ms.snapshot.metadata);
        pb::ensure_conf_state(&mut md.conf_state).learners = learners.clone();
    })
}

pub(crate) fn new_test_memory_storage(opts: &[TestMemoryStorageOption]) -> SharedStorage {
    let s = SharedStorage::new();
    for o in opts {
        o(&mut s.ms());
    }
    s
}

pub(crate) fn new_test_raft<S: Storage>(id: u64, election: i64, heartbeat: i64, storage: S) -> Raft<S> {
    new_raft(new_test_config(id, election, heartbeat, storage))
}

pub(crate) fn new_test_learner_raft<S: Storage>(id: u64, election: i64, heartbeat: i64, storage: S) -> Raft<S> {
    let cfg = new_test_config(id, election, heartbeat, storage);
    new_raft(cfg)
}

/// newTestRawNode sets up a RawNode with the given peers. The configuration will
/// not be reflected in the Storage.
pub(crate) fn new_test_raw_node<S: Storage>(id: u64, election: i64, heartbeat: i64, storage: S) -> RawNode<S> {
    let cfg = new_test_config(id, election, heartbeat, storage);
    match RawNode::new(cfg) {
        Ok(rn) => rn,
        Err(err) => panic!("{err}"),
    }
}

/// Of `raft_paper_test.go`. `s` is the storage that `r` holds.
pub(crate) fn commit_noop_entry(r: &mut TestRaft, s: &SharedStorage) {
    assert_eq!(StateType::StateLeader, r.state, "it should only be used when it is the leader");
    r.bcast_append();
    // simulate the response of MsgApp
    let msgs = r.read_messages();
    for m in &msgs {
        assert!(
            m.get_type() == pb::MsgApp && m.entries.len() == 1 && m.entries[0].data.is_none(),
            "not a message to append noop entry"
        );
        let _ = r.step(accept_and_reply(m));
    }
    // ignore further messages to refresh followers' commit index
    r.read_messages();
    s.ms().append(r.raft_log.next_unstable_ents()).unwrap();
    r.raft_log.applied_to(r.raft_log.committed, 0 /* size */);
    r.raft_log.stable_to(r.raft_log.last_entry_id());
}

/// Of `raft_paper_test.go`.
pub(crate) fn accept_and_reply(m: &pb::Message) -> pb::Message {
    assert_eq!(pb::MsgApp, m.get_type(), "type should be MsgApp");
    pb::Message {
        from: m.to,
        to: m.from,
        term: m.term,
        r#type: Some(pb::MsgAppResp),
        index: Some(m.get_index() + len64(&m.entries)),
        ..Default::default()
    }
}

/// Of `diff_test.go`: the lines in which `a` and `b` differ, or nothing when
/// they are equal. Go runs the `diff` command for this.
pub(crate) fn diffu(a: &str, b: &str) -> String {
    let (mut la, mut lb) = (a.lines(), b.lines());
    let mut out = String::new();
    loop {
        let (x, y) = (la.next(), lb.next());
        if x.is_none() && y.is_none() {
            return out;
        }
        if x != y {
            out.extend(x.map(|x| format!("-{x}\n")));
            out.extend(y.map(|y| format!("+{y}\n")));
        }
    }
}

/// Of `diff_test.go`: a log as text, to compare two logs with `diffu`.
pub(crate) fn ltoa<S: Storage>(l: &RaftLog<S>) -> String {
    let mut s = format!("lastIndex: {}\n", l.last_index());
    s += &format!("applied:  {}\n", l.applied);
    s += &format!("applying:  {}\n", l.applying);
    for (i, e) in l.all_entries().iter().enumerate() {
        s += &format!("#{i}: {e:?}\n");
    }
    s
}
