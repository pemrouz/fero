// Licensed under the Apache License, Version 2.0.

//! The port's own tests, beside Go's in `../go`: what a small mistake in the
//! core would cost a user, where no test of Go's sees it. The list they
//! close is `crates/raft-harness/mutate/CLASSIFICATION.md`.
//!
//! Each drives one [`Copy`] by its public calls and by messages a peer can
//! send, and reads what it sends and stores.

extern crate std;

mod election;
mod leader;
mod snapshot;
mod store;

use crate::go_tests::common::{
    msg, new_test_config, new_test_memory_storage, with_learners, with_peers, SharedStorage,
};
use crate::raft::{Config, StateType};
use crate::raftpb as pb;
use crate::rawnode::RawNode;
use crate::read_only::ReadState;
use crate::storage::{Error, Storage};
use alloc::rc::Rc;
use alloc::vec;
use alloc::vec::Vec;
use core::cell::RefCell;

/// A store that a test can make fail.
#[derive(Clone)]
struct Disk {
    kept: SharedStorage,
    /// What `term` and `snapshot` fail with, while it is set.
    term_fails: Rc<RefCell<Option<Error>>>,
    snapshot_fails: Rc<RefCell<Option<Error>>>,
}

/// An empty store of a copy whose group is `voters` and `learners`.
fn disk(voters: &[u64], learners: &[u64]) -> Disk {
    Disk {
        kept: new_test_memory_storage(&[with_peers(voters), with_learners(learners)]),
        term_fails: Rc::default(),
        snapshot_fails: Rc::default(),
    }
}

/// The store of a copy of the voters 1, 2 and 3 that starts from `snap`.
fn disk_from(snap: pb::Snapshot) -> Disk {
    let d = disk(&[1, 2, 3], &[]);
    let hs =
        pb::HardState { term: Some(snap.get_metadata_term()), commit: Some(snap.get_metadata_index()), vote: None };
    d.kept.ms().set_hard_state(Some(hs)).unwrap();
    d.kept.ms().apply_snapshot(snap).unwrap();
    d
}

/// A snapshot whose last entry is `index` of `term`, for the group `voters`.
fn snap(index: u64, term: u64, voters: &[u64]) -> pb::Snapshot {
    let conf_state = pb::ConfState { voters: voters.to_vec(), auto_leave: Some(false), ..Default::default() };
    let metadata = pb::SnapshotMetadata { index: Some(index), term: Some(term), conf_state: Some(conf_state) };
    pb::Snapshot { metadata: Some(metadata), ..Default::default() }
}

impl Storage for Disk {
    fn initial_state(&self) -> Result<(Option<pb::HardState>, pb::ConfState), Error> {
        self.kept.initial_state()
    }

    fn entries(&self, lo: u64, hi: u64, max_size: u64) -> Result<Vec<pb::Entry>, Error> {
        self.kept.entries(lo, hi, max_size)
    }

    fn term(&self, i: u64) -> Result<u64, Error> {
        match &*self.term_fails.borrow() {
            Some(err) => Err(err.clone()),
            None => self.kept.term(i),
        }
    }

    fn last_index(&self) -> Result<u64, Error> {
        self.kept.last_index()
    }

    fn first_index(&self) -> Result<u64, Error> {
        self.kept.first_index()
    }

    fn snapshot(&self) -> Result<pb::Snapshot, Error> {
        match &*self.snapshot_fails.borrow() {
            Some(err) => Err(err.clone()),
            None => self.kept.snapshot(),
        }
    }
}

/// One copy of a group with its store, and the reads it answered.
struct Copy {
    node: RawNode<Disk>,
    disk: Disk,
    reads: Vec<ReadState>,
}

/// `m` as its sender sends it in `term`.
fn at(term: u64, m: pb::Message) -> pb::Message {
    pb::Message { term: Some(term), ..m }
}

/// The messages of `ms` that are for `to`.
fn sent_to(to: u64, ms: &[pb::Message]) -> Vec<&pb::Message> {
    ms.iter().filter(|m| m.get_to() == to).collect()
}

impl Copy {
    /// Copy `id` on `disk`: an election timeout of 10 ticks, a heartbeat each
    /// tick, and what `set` changes.
    fn new(id: u64, disk: Disk, set: impl FnOnce(&mut Config<Disk>)) -> Copy {
        let mut c = new_test_config(id, 10, 1, disk.clone());
        set(&mut c);
        Copy { node: RawNode::new(c).unwrap(), disk, reads: Vec::new() }
    }

    /// Copy `id` of the voters 1, 2 and 3, as `set` changes it.
    fn of_three(id: u64, set: impl FnOnce(&mut Config<Disk>)) -> Copy {
        Copy::new(id, disk(&[1, 2, 3], &[]), set)
    }

    fn term(&self) -> u64 {
        self.node.raft.term
    }

    fn state(&self) -> StateType {
        self.node.raft.state
    }

    fn last_index(&self) -> u64 {
        self.node.raft.raft_log.last_index()
    }

    /// Handles every `Ready` as a host does: stores it, applies its
    /// configuration changes, and gives its messages to the peers.
    fn run(&mut self) -> Vec<pb::Message> {
        let mut out = Vec::new();
        while self.node.has_ready() {
            let mut rd = self.node.ready();
            let kept = &self.disk.kept;
            if let Some(s) = rd.snapshot.clone() {
                kept.ms().apply_snapshot(s).unwrap();
            }
            kept.ms().append(&rd.entries).unwrap();
            if rd.hard_state.is_some() {
                kept.ms().set_hard_state(rd.hard_state.clone()).unwrap();
            }
            for e in rd.committed_entries.iter().filter(|e| e.get_type() == pb::EntryConfChangeV2) {
                self.node.apply_conf_change(&pb::ConfChangeV2::unmarshal(e.get_data()).unwrap());
            }
            out.append(&mut rd.messages);
            self.reads.append(&mut rd.read_states);
            self.node.advance(rd);
        }
        out
    }

    /// Takes `m`, and gives what the copy then sends.
    fn hear(&mut self, m: pb::Message) -> Vec<pb::Message> {
        self.node.step(m).unwrap();
        self.run()
    }

    fn tick(&mut self, ticks: u64) -> Vec<pb::Message> {
        let mut out = Vec::new();
        for _ in 0..ticks {
            self.node.tick();
            out.extend(self.run());
        }
        out
    }

    fn propose(&mut self, data: &[u8]) -> Result<Vec<pb::Message>, Error> {
        self.node.propose(Some(data.to_vec()))?;
        Ok(self.run())
    }

    /// Stands, and wins with copy 2's vote if its own is not enough.
    fn win(&mut self) -> Vec<pb::Message> {
        self.node.campaign().unwrap();
        let mut out = self.run();
        if self.state() != StateType::StateLeader {
            out = self.hear(at(self.term(), msg(2, 1, pb::MsgVoteResp)));
        }
        assert_eq!(StateType::StateLeader, self.state());
        out
    }

    /// A leader steps down: copy 3 asks for a vote in the next term.
    fn step_down(&mut self) {
        self.hear(at(self.term() + 1, msg(3, 1, pb::MsgVote)));
        assert_eq!(StateType::StateFollower, self.state());
    }

    /// Copy `from` holds the leader's log up to `index`.
    fn ack(&mut self, from: u64, index: u64) -> Vec<pb::Message> {
        self.hear(at(self.term(), pb::Message { index: Some(index), ..msg(from, 1, pb::MsgAppResp) }))
    }

    /// Copy `from` answers a heartbeat that carried `context`.
    fn beat_back(&mut self, from: u64, context: Option<Vec<u8>>) -> Vec<pb::Message> {
        self.hear(at(self.term(), pb::Message { context, ..msg(from, 1, pb::MsgHeartbeatResp) }))
    }

    /// Copy `from` refuses the entries after `index`: its log ends at `hint`.
    fn refuse(&mut self, from: u64, index: u64, hint: u64) -> Vec<pb::Message> {
        let no = pb::Message { index: Some(index), reject: Some(true), reject_hint: Some(hint), ..Default::default() };
        self.hear(at(self.term(), pb::Message { from: Some(from), to: Some(1), r#type: Some(pb::MsgAppResp), ..no }))
    }
}

/// A change that adds the learner `id`.
fn add_learner(id: u64) -> pb::ConfChangeV2 {
    let one = pb::ConfChangeSingle { r#type: Some(pb::ConfChangeAddLearnerNode), node_id: Some(id) };
    pb::ConfChangeV2 { changes: vec![one], ..Default::default() }
}
