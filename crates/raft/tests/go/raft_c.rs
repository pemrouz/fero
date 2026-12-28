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

//! Port of a third part of `raft_test.go`: TestReadOnlyForNewLeader to
//! TestCommitAfterRemoveNode, in Go's order. The shared helpers are in
//! `common.rs`.

extern crate std;

use super::common::StateMachine::{self, Nil};
use super::common::{
    data_entry, index_terms, msg, must_append_entry, new_network, new_test_config, new_test_learner_raft,
    new_test_memory_storage, new_test_raft, next_ents, prop, raft_logger, require_equal_entries,
    set_randomized_election_timeout, with_learners, with_peers, SharedStorage, TestRaft,
};
use crate::log::new_log;
use crate::raft::StateType::{self, StateCandidate, StateFollower, StateLeader};
use crate::raft::{new_raft, noLimit, StepFn};
use crate::raftpb as pb;
use crate::raftpb::ConfChangeI;
use crate::tracker;
use crate::util::describe_message;
use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::rc::Rc;
use alloc::vec;
use alloc::vec::Vec;
use core::cell::RefCell;
use core::cmp::min;
use core::mem::take;
use core::panic::AssertUnwindSafe;
use std::panic::catch_unwind;

/// A MsgProp or MsgReadIndex that holds one entry.
fn one_entry(m: pb::Message, e: pb::Entry) -> pb::Message {
    pb::Message { entries: vec![e], ..m }
}

/// A MsgReadIndex whose request context is `ctx`.
fn read_index(from: u64, to: u64, ctx: &[u8]) -> pb::Message {
    one_entry(msg(from, to, pb::MsgReadIndex), data_entry(ctx))
}

/// A conf change of one node.
fn conf_change(node_id: u64, r#type: pb::ConfChangeType) -> pb::ConfChange {
    pb::ConfChange { node_id: Some(node_id), r#type: Some(r#type), ..Default::default() }
}

/// An entry that holds a conf change.
fn conf_change_entry(cc: &pb::ConfChange) -> pb::Entry {
    pb::Entry { r#type: Some(pb::EntryConfChange), ..data_entry(&cc.marshal()) }
}

/// Go's snapshot literal: only the metadata is set.
fn snapshot(index: u64, term: u64, conf_state: pb::ConfState) -> pb::Snapshot {
    pb::Snapshot {
        metadata: Some(pb::SnapshotMetadata { index: Some(index), term: Some(term), conf_state: Some(conf_state) }),
        ..Default::default()
    }
}

/// The snapshot that most restore tests use, with their magic number 11 as
/// its index and its term.
fn snapshot_11(voters: &[u64], learners: &[u64]) -> pb::Snapshot {
    snapshot(11, 11, pb::ConfState { voters: voters.to_vec(), learners: learners.to_vec(), ..Default::default() })
}

/// Raft 1 of the group 1, 2, as its leader in term 1.
fn leader_of_two() -> TestRaft {
    let mut r = new_test_raft(1, 10, 1, new_test_memory_storage(&[with_peers(&[1, 2])]));
    r.become_candidate();
    r.become_leader();
    r
}

fn progress(r: &mut TestRaft, id: u64) -> &mut tracker::Progress {
    r.trk.progress.get_mut(&id).unwrap()
}

#[test]
fn test_read_only_for_new_leader() {
    // id, committed, applied, compact_index
    let node_configs: [(u64, u64, u64, u64); 3] = [(1, 1, 1, 0), (2, 2, 2, 2), (3, 2, 2, 2)];
    let mut peers: Vec<StateMachine> = Vec::new();
    for (id, committed, applied, compact_index) in node_configs {
        let storage = new_test_memory_storage(&[with_peers(&[1, 2, 3])]);
        storage.ms().append(&index_terms(1, &[1, 1])).unwrap();
        let hs = pb::HardState { term: Some(1), commit: Some(committed), ..Default::default() };
        let _ = storage.ms().set_hard_state(Some(hs));
        if compact_index != 0 {
            let _ = storage.ms().compact(compact_index);
        }
        let mut cfg = new_test_config(id, 10, 1, storage);
        cfg.applied = applied;
        peers.push(new_raft(cfg).into());
    }
    let mut nt = new_network(peers);

    // Drop MsgApp to forbid peer a to commit any log entry at its term after it becomes leader.
    nt.ignore(pb::MsgApp);
    // Force peer a to become leader.
    nt.send(msg(1, 1, pb::MsgHup));

    assert_eq!(StateLeader, nt.raft(1).state);

    // Ensure peer a drops read only request.
    let windex: u64 = 4;
    let wctx = b"ctx";
    nt.send(read_index(1, 1, wctx));
    assert!(nt.raft(1).read_states.is_empty());

    nt.recover();

    // Force peer a to commit a log entry at its term
    for _ in 0..nt.raft(1).heartbeat_timeout {
        nt.raft_mut(1).tick();
    }
    nt.send(one_entry(msg(1, 1, pb::MsgProp), pb::Entry::default()));
    let sm = nt.raft(1);
    assert_eq!(4, sm.raft_log.committed);
    let last_log_term = sm.raft_log.zero_term_on_out_of_bounds(sm.raft_log.term(sm.raft_log.committed));
    assert_eq!(sm.term, last_log_term);

    // Ensure peer a processed postponed read only request after it committed an entry at its term.
    assert_eq!(1, sm.read_states.len());
    let rs = &sm.read_states[0];
    assert_eq!(windex, rs.index);
    assert_eq!(wctx, &rs.request_ctx[..]);

    // Ensure peer a accepts read only request after it committed an entry at its term.
    nt.send(read_index(1, 1, wctx));
    let sm = nt.raft(1);
    assert_eq!(2, sm.read_states.len());
    let rs = &sm.read_states[1];
    assert_eq!(windex, rs.index);
    assert_eq!(wctx, &rs.request_ctx[..]);
}

/// TestReadOnlyForNewSingleVoterLeader ensures that the read index of a leader
/// whose configuration was reduced to itself by a removal includes the entries
/// committed before the read.
#[test]
fn test_read_only_for_new_single_voter_leader() {
    let mut nt = new_network(vec![Nil, Nil]);
    nt.send(msg(2, 2, pb::MsgHup));

    // Peer 2 proposes its removal (index 2) and x (index 3), and commits both;
    // peer 1 learns that the removal is committed, but not x. Both peers then
    // apply the removal.
    let cc = conf_change(2, pb::ConfChangeRemoveNode);
    nt.msg_hook = Some(Box::new(|m| m.get_to() != 1 || m.get_commit() < 3));
    nt.send_all(vec![one_entry(msg(2, 2, pb::MsgProp), conf_change_entry(&cc)), prop(2, 2, b"x")]);
    assert_eq!(2, nt.raft(1).raft_log.committed);
    assert_eq!(3, nt.raft(2).raft_log.committed);
    nt.raft_mut(1).apply_conf_change(&cc.as_v2());
    nt.raft_mut(2).apply_conf_change(&cc.as_v2());

    // Peer 1, now the only voter, becomes leader.
    nt.raft_mut(1).become_candidate();
    nt.raft_mut(1).become_leader();

    // Ensure the read index of a read issued now includes x.
    let wctx = b"ctx";
    nt.send(read_index(1, 1, wctx));
    let rs = nt.raft(1).read_states.iter().find(|rs| rs.request_ctx == wctx);
    let rs = rs.expect("no read state for the read");
    assert!(rs.index >= 3, "read index {}", rs.index);
}

/// TestReadOnlyDuplicateRequest ensures that sending multiple ReadIndex requests
/// with the same RequestCtx does not cause invalid readStates to be returned.
#[test]
fn test_read_only_duplicate_request() {
    let r1 = new_test_raft(1, 10, 1, new_test_memory_storage(&[with_peers(&[1, 2, 3])]));
    let r2 = new_test_raft(2, 10, 1, new_test_memory_storage(&[with_peers(&[1, 2, 3])]));
    let r3 = new_test_raft(3, 10, 1, new_test_memory_storage(&[with_peers(&[1, 2, 3])]));
    let mut net = new_network(vec![r1.into(), r2.into(), r3.into()]);

    // These will be delayed until a new leader gets elected and commits a new entry
    let delayed_msgs: Rc<RefCell<Vec<pb::Message>>> = Rc::default();

    // net hook that delays (but doesn't duplicate) only heartbeat responses
    let delayed = delayed_msgs.clone();
    let delay_heartbeat_resps = move |m: &pb::Message| {
        if m.get_type() == pb::MsgHeartbeatResp {
            delayed.borrow_mut().push(m.clone());
            return false;
        }
        true
    };

    // elect r1 as leader
    net.send(msg(1, 1, pb::MsgHup));

    // Create readIndexMsgA; its eventual readIndex must be least readIndexMinimumA
    let read_index_msg_a = read_index(2, 1, b"A");
    let read_index_minimum_a = net.raft(1).raft_log.committed;

    // Explicitly duplicate readIndexMsgA for later; this would be done either by
    // the network itself, or by users of the raft library retrying `ReadIndex()`.
    delayed_msgs.borrow_mut().push(read_index_msg_a.clone());

    // Process readIndex request, but delay heartbeats until the end of this test
    net.msg_hook = Some(Box::new(delay_heartbeat_resps));
    net.send(read_index_msg_a);
    net.msg_hook = None; // stop delaying

    // tick and send whatever raft wants to send; this will finish processing readIndexA
    let r1 = net.raft_mut(1);
    r1.tick();
    r1.advance_messages_after_append();
    let msgs = take(&mut r1.msgs);
    net.send_all(msgs);

    net.isolate(1);

    // elect r2 as leader, and commit a new entry
    net.send(msg(2, 2, pb::MsgHup));
    net.send(prop(2, 2, b"someOp"));

    // Try reading from the disconnected and stale leader r1
    // Create readIndexMsgB; its eventual readIndex must be least readIndexMinimumB
    let read_index_msg_b = read_index(1, 1, b"B");
    let read_index_minimum_b = net.raft(2).raft_log.committed;

    net.send(read_index_msg_b);
    net.recover();
    // First send the delayed readIndexMsgA, then the delayed heartbeats. This
    // should not cause B to be confirmed.
    net.send_all(delayed_msgs.take());

    // make sure the readIndexes aren't too small (which would violate linearizability)
    for rd in net.rafts().flat_map(|(_, r)| &r.read_states) {
        if rd.request_ctx == b"A" {
            assert!(
                rd.index >= read_index_minimum_a,
                "readIndex for A is {} (should be >= {read_index_minimum_a})",
                rd.index
            );
        } else if rd.request_ctx == b"B" {
            assert!(
                rd.index >= read_index_minimum_b,
                "readIndex for B is {} (should be >= {read_index_minimum_b})",
                rd.index
            );
        }
    }
}

/// TestReadOnlyForRemovedLeader ensures that the read index of a leader that
/// removed itself includes the entries the remaining voter has committed since.
#[test]
fn test_read_only_for_removed_leader() {
    let mut nt = new_network(vec![Nil, Nil]);
    nt.send(msg(2, 2, pb::MsgHup));

    // Peer 2 removes itself (index 2), and both peers apply the removal once it
    // commits. Peer 2 stays leader.
    let cc = conf_change(2, pb::ConfChangeRemoveNode);
    nt.send(one_entry(msg(2, 2, pb::MsgProp), conf_change_entry(&cc)));
    assert_eq!(2, nt.raft(1).raft_log.committed);
    assert_eq!(2, nt.raft(2).raft_log.committed);
    nt.raft_mut(1).apply_conf_change(&cc.as_v2());
    nt.raft_mut(2).apply_conf_change(&cc.as_v2());

    // Peer 1, now the only voter, becomes leader and commits y.
    nt.raft_mut(1).become_candidate();
    nt.raft_mut(1).become_leader();
    nt.send(prop(1, 1, b"y"));
    let y = nt.raft(1).raft_log.last_index();
    assert_eq!(y, nt.raft(1).raft_log.committed);

    // Ensure the read index of a read issued now at peer 2 includes y.
    let wctx = b"ctx";
    nt.send(read_index(2, 2, wctx));
    for rs in &nt.raft(2).read_states {
        if rs.request_ctx == wctx {
            assert!(rs.index >= y, "read index {} (should be >= {y})", rs.index);
        }
    }
}

#[test]
fn test_leader_app_resp() {
    // initial progress: match = 0; next = 3
    // index, reject, then the progress (wmatch, wnext), then the message
    // (wmsg_num, windex, wcommitted)
    #[rustfmt::skip]
    let tests: [(u64, bool, u64, u64, usize, u64, u64); 4] = [
        (3, true, 0, 3, 0, 0, 0),  // stale resp; no replies
        (2, true, 0, 2, 1, 1, 0),  // denied resp; leader does not commit; decrease next and send probing msg
        (2, false, 2, 4, 2, 2, 2), // accept resp; leader commits; broadcast with commit index
        // Follower is StateProbing at 0, it sends MsgAppResp for 0 (which
        // matches the pr.Match) so it is moved to StateReplicate and as many
        // entries as possible are sent to it (1, 2, and 3). Correspondingly the
        // Next is then 4 (an Entry at 4 does not exist, indicating the follower
        // will be up to date should it process the emitted MsgApp).
        (0, false, 0, 4, 1, 0, 0),
    ];

    for (i, (index, reject, wmatch, wnext, wmsg_num, windex, wcommitted)) in tests.into_iter().enumerate() {
        // sm term is 1 after it becomes the leader.
        // thus the last log term must be 1 to be committed.
        let mut sm = new_test_raft(1, 10, 1, new_test_memory_storage(&[with_peers(&[1, 2, 3])]));
        sm.raft_log = new_log(SharedStorage::with_ents(index_terms(0, &[0, 1, 1])), raft_logger());
        sm.become_candidate();
        sm.become_leader();
        sm.read_messages();
        let m = pb::Message {
            from: Some(2),
            r#type: Some(pb::MsgAppResp),
            index: Some(index),
            term: Some(sm.term),
            reject: Some(reject),
            reject_hint: Some(index),
            ..Default::default()
        };
        assert_eq!(Ok(()), sm.step(m), "#{i}");

        let p = &sm.trk.progress[&2];
        assert_eq!(wmatch, p.match_, "#{i}");
        assert_eq!(wnext, p.next, "#{i}");

        let msgs = sm.read_messages();

        assert_eq!(wmsg_num, msgs.len(), "#{i}");
        for m in &msgs {
            assert_eq!(windex, m.get_index(), "#{i}: {}", describe_message(m, None));
            assert_eq!(wcommitted, m.get_commit(), "#{i}: {}", describe_message(m, None));
        }
    }
}

/// TestBcastBeat is when the leader receives a heartbeat tick, it should
/// send a MsgHeartbeat with m.Index = 0, m.LogTerm=0 and empty entries.
#[test]
fn test_bcast_beat() {
    let offset = 1000;
    // make a state machine with log.offset = 1000
    let s = snapshot(offset, 1, pb::ConfState { voters: vec![1, 2, 3], ..Default::default() });
    let storage = SharedStorage::new();
    let _ = storage.ms().apply_snapshot(s);
    let mut sm = new_test_raft(1, 10, 1, storage);
    sm.term = 1;

    sm.become_candidate();
    sm.become_leader();
    for i in 0..10 {
        must_append_entry(&mut sm, vec![pb::Entry { index: Some(i + 1), ..Default::default() }]);
    }
    sm.advance_messages_after_append();

    // slow follower
    let pr = progress(&mut sm, 2);
    (pr.match_, pr.next) = (5, 6);
    // normal follower
    let last = sm.raft_log.last_index();
    let pr = progress(&mut sm, 3);
    (pr.match_, pr.next) = (last, last + 1);

    let _ = sm.step(pb::Message { r#type: Some(pb::MsgBeat), ..Default::default() });
    let msgs = sm.read_messages();
    assert_eq!(2, msgs.len());

    let mut want_commit_map = BTreeMap::from([
        (2, min(sm.raft_log.committed, sm.trk.progress[&2].match_)),
        (3, min(sm.raft_log.committed, sm.trk.progress[&3].match_)),
    ]);
    for (i, m) in msgs.iter().enumerate() {
        assert_eq!(pb::MsgHeartbeat, m.get_type(), "#{i}");
        assert_eq!(0, m.get_index(), "#{i}");
        assert_eq!(0, m.get_log_term(), "#{i}");

        let commit = want_commit_map.remove(&m.get_to());
        assert_eq!(commit, Some(m.get_commit()), "#{i}");

        assert!(m.get_entries().is_empty(), "#{i}");
    }
}

/// TestRecvMsgBeat tests the output of the state machine when receiving MsgBeat
#[test]
fn test_recv_msg_beat() {
    let tests: [(StateType, usize); 3] = [
        (StateLeader, 2),
        // candidate and follower should ignore MsgBeat
        (StateCandidate, 0),
        (StateFollower, 0),
    ];

    for (i, (state, w_msg)) in tests.into_iter().enumerate() {
        let mut sm = new_test_raft(1, 10, 1, new_test_memory_storage(&[with_peers(&[1, 2, 3])]));
        sm.raft_log = new_log(SharedStorage::with_ents(index_terms(0, &[0, 1, 1])), raft_logger());
        sm.term = 1;
        sm.state = state;
        match state {
            StateFollower => sm.step = StepFn::Follower,
            StateCandidate => sm.step = StepFn::Candidate,
            StateLeader => sm.step = StepFn::Leader,
            StateType::StatePreCandidate => {}
        }
        let _ = sm.step(msg(1, 1, pb::MsgBeat));

        let msgs = sm.read_messages();
        assert_eq!(w_msg, msgs.len(), "#{i}");
        for m in &msgs {
            assert_eq!(pb::MsgHeartbeat, m.get_type(), "#{i}");
        }
    }
}

#[test]
fn test_leader_increase_next() {
    let previous_ents = index_terms(1, &[1, 2, 3]);
    // The progress (state, next), then wnext.
    let tests: [(tracker::StateType, u64, u64); 2] = [
        // state replicate, optimistically increase next
        // previous entries + noop entry + propose + 1
        (tracker::StateType::StateReplicate, 2, previous_ents.len() as u64 + 1 + 1 + 1),
        // state probe, not optimistically increase next
        (tracker::StateType::StateProbe, 2, 2),
    ];

    for (i, (state, next, wnext)) in tests.into_iter().enumerate() {
        let mut sm = new_test_raft(1, 10, 1, new_test_memory_storage(&[with_peers(&[1, 2])]));
        sm.raft_log.append(&previous_ents);
        sm.become_candidate();
        sm.become_leader();
        progress(&mut sm, 2).state = state;
        progress(&mut sm, 2).next = next;
        let _ = sm.step(prop(1, 1, b"somedata"));

        assert_eq!(wnext, sm.trk.progress[&2].next, "#{i}");
    }
}

#[test]
fn test_send_append_for_progress_probe() {
    let mut r = leader_of_two();
    r.read_messages();
    progress(&mut r, 2).become_probe();

    // each round is a heartbeat
    for i in 0..3 {
        if i == 0 {
            // we expect that raft will only send out one msgAPP on the first
            // loop. After that, the follower is paused until a heartbeat response is
            // received.
            must_append_entry(&mut r, vec![data_entry(b"somedata")]);
            r.send_append(2);
            let msg = r.read_messages();
            assert_eq!(1, msg.len());
            assert_eq!(0, msg[0].get_index());
        }

        assert!(r.trk.progress[&2].msg_app_flow_paused);
        for _ in 0..10 {
            must_append_entry(&mut r, vec![data_entry(b"somedata")]);
            r.send_append(2);
            assert!(r.read_messages().is_empty());
        }

        // do a heartbeat
        for _ in 0..r.heartbeat_timeout {
            let _ = r.step(msg(1, 1, pb::MsgBeat));
        }
        assert!(r.trk.progress[&2].msg_app_flow_paused);

        // consume the heartbeat
        let msg = r.read_messages();
        assert_eq!(1, msg.len());
        assert_eq!(pb::MsgHeartbeat, msg[0].get_type());
    }

    // a heartbeat response will allow another message to be sent
    let _ = r.step(msg(2, 1, pb::MsgHeartbeatResp));
    let msg = r.read_messages();
    assert_eq!(1, msg.len());
    assert_eq!(0, msg[0].get_index());
    assert!(r.trk.progress[&2].msg_app_flow_paused);
}

#[test]
fn test_send_append_for_progress_replicate() {
    let mut r = leader_of_two();
    r.read_messages();
    progress(&mut r, 2).become_replicate();

    for i in 0..10 {
        must_append_entry(&mut r, vec![data_entry(b"somedata")]);
        r.send_append(2);
        let msgs = r.read_messages();
        assert_eq!(1, msgs.len(), "#{i}");
    }
}

#[test]
fn test_send_append_for_progress_snapshot() {
    let mut r = leader_of_two();
    r.read_messages();
    progress(&mut r, 2).become_snapshot(10);

    for i in 0..10 {
        must_append_entry(&mut r, vec![data_entry(b"somedata")]);
        r.send_append(2);
        let msgs = r.read_messages();
        assert!(msgs.is_empty(), "#{i}");
    }
}

#[test]
fn test_recv_msg_unreachable() {
    let previous_ents = index_terms(1, &[1, 2, 3]);
    let s = new_test_memory_storage(&[with_peers(&[1, 2])]);
    let _ = s.ms().append(&previous_ents);
    let mut r = new_test_raft(1, 10, 1, s);
    r.become_candidate();
    r.become_leader();
    r.read_messages();
    // set node 2 to state replicate
    progress(&mut r, 2).match_ = 3;
    progress(&mut r, 2).become_replicate();
    progress(&mut r, 2).next = 6;

    let _ = r.step(msg(2, 1, pb::MsgUnreachable));

    assert_eq!(tracker::StateType::StateProbe, r.trk.progress[&2].state);
    let wnext = r.trk.progress[&2].match_ + 1;
    assert_eq!(wnext, r.trk.progress[&2].next);
}

#[test]
fn test_restore() {
    let s = snapshot_11(&[1, 2, 3], &[]);

    let storage = new_test_memory_storage(&[with_peers(&[1, 2])]);
    let mut sm = new_test_raft(1, 10, 1, storage);
    assert!(sm.restore(s.clone()));

    assert_eq!(s.get_metadata_index(), sm.raft_log.last_index());
    assert_eq!(s.get_metadata_term(), sm.raft_log.term(s.get_metadata_index()).unwrap());
    assert_eq!(vec![1, 2, 3], sm.trk.voter_nodes());

    assert!(!sm.restore(s));
    for _ in 0..sm.randomized_election_timeout {
        sm.tick();
    }
    assert_eq!(StateFollower, sm.state);
}

/// TestRestoreWithLearner restores a snapshot which contains learners.
#[test]
fn test_restore_with_learner() {
    let (voters, learners) = ([1, 2], [3]);
    let s = snapshot_11(&voters, &learners);

    let storage = new_test_memory_storage(&[with_peers(&[1, 2]), with_learners(&[3])]);
    let mut sm = new_test_learner_raft(3, 8, 2, storage);
    assert!(sm.restore(s.clone()));

    assert_eq!(s.get_metadata_index(), sm.raft_log.last_index());
    assert_eq!(s.get_metadata_term(), sm.raft_log.term(s.get_metadata_index()).unwrap());

    let sg = sm.trk.voter_nodes();
    assert_eq!(voters.len(), sg.len());

    let lns = sm.trk.learner_nodes();
    assert_eq!(learners.len(), lns.len());

    for n in voters {
        assert!(!sm.trk.progress[&n].is_learner);
    }
    for n in learners {
        assert!(sm.trk.progress[&n].is_learner);
    }

    assert!(!sm.restore(s));
}

/// TestRestoreWithVotersOutgoing tests if outgoing voter can receive and apply snapshot correctly.
#[test]
fn test_restore_with_voters_outgoing() {
    let cs = pb::ConfState { voters: vec![2, 3, 4], voters_outgoing: vec![1, 2, 3], ..Default::default() };
    let s = snapshot(11, 11, cs); // magic number

    let storage = new_test_memory_storage(&[with_peers(&[1, 2])]);
    let mut sm = new_test_raft(1, 10, 1, storage);
    assert!(sm.restore(s.clone()));

    assert_eq!(s.get_metadata_index(), sm.raft_log.last_index());
    assert_eq!(sm.raft_log.term(s.get_metadata_index()).unwrap(), s.get_metadata_term());

    let sg = sm.trk.voter_nodes();
    assert_eq!(vec![1, 2, 3, 4], sg);

    assert!(!sm.restore(s));

    // It should not campaign before actually applying data.
    for _ in 0..sm.randomized_election_timeout {
        sm.tick();
    }
    assert_eq!(StateFollower, sm.state);
}

/// TestRestoreVoterToLearner verifies that a normal peer can be downgraded to a
/// learner through a snapshot. At the time of writing, we don't allow
/// configuration changes to do this directly, but note that the snapshot may
/// compress multiple changes to the configuration into one: the voter could have
/// been removed, then readded as a learner and the snapshot reflects both
/// changes. In that case, a voter receives a snapshot telling it that it is now
/// a learner. In fact, the node has to accept that snapshot, or it is
/// permanently cut off from the Raft log.
#[test]
fn test_restore_voter_to_learner() {
    let s = snapshot_11(&[1, 2], &[3]);

    let storage = new_test_memory_storage(&[with_peers(&[1, 2, 3])]);
    let mut sm = new_test_raft(3, 10, 1, storage);

    assert!(!sm.is_learner);
    assert!(sm.restore(s));
}

/// TestRestoreLearnerPromotion checks that a learner can become to a follower after
/// restoring snapshot.
#[test]
fn test_restore_learner_promotion() {
    let s = snapshot_11(&[1, 2, 3], &[]);

    let storage = new_test_memory_storage(&[with_peers(&[1, 2]), with_learners(&[3])]);
    let mut sm = new_test_learner_raft(3, 10, 1, storage);

    assert!(sm.is_learner);
    assert!(sm.restore(s));
    assert!(!sm.is_learner);
}

/// TestLearnerReceiveSnapshot tests that a learner can receive a snpahost from leader
#[test]
fn test_learner_receive_snapshot() {
    // restore the state machine from a snapshot so it has a compacted log and a snapshot
    let s = snapshot_11(&[1], &[2]);

    let store = new_test_memory_storage(&[with_peers(&[1]), with_learners(&[2])]);
    let mut n1 = new_test_learner_raft(1, 10, 1, store.clone());
    let n2 = new_test_learner_raft(2, 10, 1, new_test_memory_storage(&[with_peers(&[1]), with_learners(&[2])]));

    n1.restore(s);
    let snap = n1.raft_log.next_unstable_snapshot().unwrap();
    let _ = store.ms().apply_snapshot(snap.clone());
    n1.applied_snap(&snap);

    let mut nt = new_network(vec![n1.into(), n2.into()]);

    let n1 = nt.raft_mut(1);
    set_randomized_election_timeout(n1, n1.election_timeout);
    for _ in 0..n1.election_timeout {
        n1.tick();
    }

    nt.send(msg(1, 1, pb::MsgBeat));

    assert_eq!(nt.raft(1).raft_log.committed, nt.raft(2).raft_log.committed);
}

#[test]
fn test_restore_ignore_snapshot() {
    let previous_ents = index_terms(1, &[1, 1, 1]);
    let commit = 1;
    let storage = new_test_memory_storage(&[with_peers(&[1, 2])]);
    let mut sm = new_test_raft(1, 10, 1, storage);
    sm.raft_log.append(&previous_ents);
    sm.raft_log.commit_to(commit);

    let mut s = snapshot(commit, 1, pb::ConfState { voters: vec![1, 2], ..Default::default() });

    // ignore snapshot
    assert!(!sm.restore(s.clone()));
    assert_eq!(sm.raft_log.committed, commit);

    // ignore snapshot and fast forward commit
    s.metadata.as_mut().unwrap().index = Some(commit + 1);
    assert!(!sm.restore(s));
    assert_eq!(sm.raft_log.committed, commit + 1);
}

#[test]
fn test_provide_snap() {
    // restore the state machine from a snapshot so it has a compacted log and a snapshot
    let s = snapshot_11(&[1, 2], &[]);
    let storage = new_test_memory_storage(&[with_peers(&[1])]);
    let mut sm = new_test_raft(1, 10, 1, storage);
    sm.restore(s);

    sm.become_candidate();
    sm.become_leader();

    // force set the next of node 2, so that node 2 needs a snapshot
    let first = sm.raft_log.first_index();
    progress(&mut sm, 2).next = first;
    let _ = sm.step(pb::Message { index: Some(first - 1), reject: Some(true), ..msg(2, 1, pb::MsgAppResp) });

    let msgs = sm.read_messages();
    assert_eq!(1, msgs.len());
    assert_eq!(msgs[0].get_type(), pb::MsgSnap);
}

#[test]
fn test_ignore_providing_snap() {
    // restore the state machine from a snapshot so it has a compacted log and a snapshot
    let s = snapshot_11(&[1, 2], &[]);
    let storage = new_test_memory_storage(&[with_peers(&[1])]);
    let mut sm = new_test_raft(1, 10, 1, storage);
    sm.restore(s);

    sm.become_candidate();
    sm.become_leader();

    // force set the next of node 2, so that node 2 needs a snapshot
    // change node 2 to be inactive, expect node 1 ignore sending snapshot to 2
    let first = sm.raft_log.first_index();
    progress(&mut sm, 2).next = first - 1;
    progress(&mut sm, 2).recent_active = false;

    let _ = sm.step(prop(1, 1, b"somedata"));

    let msgs = sm.read_messages();
    assert!(msgs.is_empty());
}

#[test]
fn test_restore_from_snap_msg() {
    let s = snapshot_11(&[1, 2], &[]);
    let m = pb::Message {
        r#type: Some(pb::MsgSnap),
        from: Some(1),
        term: Some(2),
        snapshot: Some(s),
        ..Default::default()
    };

    let mut sm = new_test_raft(2, 10, 1, new_test_memory_storage(&[with_peers(&[1, 2])]));
    let _ = sm.step(m);

    assert_eq!(1, sm.lead);
    // TODO(bdarnell): what should this test?
}

#[test]
fn test_slow_node_restore() {
    let mut nt = new_network(vec![Nil, Nil, Nil]);
    nt.send(msg(1, 1, pb::MsgHup));

    nt.isolate(3);
    for _ in 0..=100 {
        nt.send(one_entry(msg(1, 1, pb::MsgProp), pb::Entry::default()));
    }
    let storage = nt.storage[&1].clone();
    let lead = nt.raft_mut(1);
    next_ents(lead, &storage);
    let cs = pb::ConfState { voters: lead.trk.voter_nodes(), ..Default::default() };
    let _ = storage.ms().create_snapshot(lead.raft_log.applied, Some(&cs), None);
    let _ = storage.ms().compact(lead.raft_log.applied);

    nt.recover();
    // send heartbeats so that the leader can learn everyone is active.
    // node 3 will only be considered as active when node 1 receives a reply from it.
    loop {
        nt.send(msg(1, 1, pb::MsgBeat));
        if nt.raft(1).trk.progress[&3].recent_active {
            break;
        }
    }

    // trigger a snapshot
    nt.send(one_entry(msg(1, 1, pb::MsgProp), pb::Entry::default()));

    // trigger a commit
    nt.send(one_entry(msg(1, 1, pb::MsgProp), pb::Entry::default()));
    assert_eq!(nt.raft(1).raft_log.committed, nt.raft(3).raft_log.committed);
}

/// A MsgProp of an empty conf change.
fn prop_empty_conf_change() -> pb::Message {
    one_entry(msg(1, 1, pb::MsgProp), pb::Entry { r#type: Some(pb::EntryConfChange), ..Default::default() })
}

/// TestStepConfig tests that when raft step msgProp in EntryConfChange type,
/// it appends the entry to log and sets pendingConf to be true.
#[test]
fn test_step_config() {
    // a raft that cannot make progress
    let mut r = leader_of_two();
    let index = r.raft_log.last_index();
    let _ = r.step(prop_empty_conf_change());
    assert_eq!(index + 1, r.raft_log.last_index());
    assert_eq!(index + 1, r.pending_conf_index);
}

/// TestStepIgnoreConfig tests that if raft step the second msgProp in
/// EntryConfChange type when the first one is uncommitted, the node will set
/// the proposal to noop and keep its original state.
#[test]
fn test_step_ignore_config() {
    // a raft that cannot make progress
    let mut r = leader_of_two();
    let _ = r.step(prop_empty_conf_change());
    let index = r.raft_log.last_index();
    let pending_conf_index = r.pending_conf_index;
    let _ = r.step(prop_empty_conf_change());
    let wents = [pb::Entry { r#type: Some(pb::EntryNormal), term: Some(1), index: Some(3), data: None }];
    let ents = r.raft_log.entries(index + 1, noLimit).unwrap();
    require_equal_entries(&wents, &ents);
    assert_eq!(pending_conf_index, r.pending_conf_index);
}

/// TestNewLeaderPendingConfig tests that new leader sets its pendingConfigIndex
/// based on uncommitted entries.
#[test]
fn test_new_leader_pending_config() {
    // add_entry, wpending_index
    let tests: [(bool, u64); 2] = [(false, 0), (true, 1)];
    for (i, (add_entry, wpending_index)) in tests.into_iter().enumerate() {
        let mut r = new_test_raft(1, 10, 1, new_test_memory_storage(&[with_peers(&[1, 2])]));
        if add_entry {
            must_append_entry(&mut r, vec![pb::Entry { r#type: Some(pb::EntryNormal), ..Default::default() }]);
        }
        r.become_candidate();
        r.become_leader();
        assert_eq!(wpending_index, r.pending_conf_index, "#{i}");
    }
}

/// TestAddNode tests that addNode could update nodes correctly.
#[test]
fn test_add_node() {
    let mut r = new_test_raft(1, 10, 1, new_test_memory_storage(&[with_peers(&[1])]));
    r.apply_conf_change(&conf_change(2, pb::ConfChangeAddNode).as_v2());
    let nodes = r.trk.voter_nodes();
    assert_eq!(vec![1, 2], nodes);
}

/// TestAddLearner tests that addLearner could update nodes correctly.
#[test]
fn test_add_learner() {
    let mut r = new_test_raft(1, 10, 1, new_test_memory_storage(&[with_peers(&[1])]));
    // Add new learner peer.
    r.apply_conf_change(&conf_change(2, pb::ConfChangeAddLearnerNode).as_v2());
    assert!(!r.is_learner);
    let nodes = r.trk.learner_nodes();
    assert_eq!(vec![2], nodes);
    assert!(r.trk.progress[&2].is_learner);

    // Promote peer to voter.
    r.apply_conf_change(&conf_change(2, pb::ConfChangeAddNode).as_v2());
    assert!(!r.trk.progress[&2].is_learner);

    // Demote r.
    r.apply_conf_change(&conf_change(1, pb::ConfChangeAddLearnerNode).as_v2());
    assert!(r.trk.progress[&1].is_learner);
    assert!(r.is_learner);

    // Promote r again.
    r.apply_conf_change(&conf_change(1, pb::ConfChangeAddNode).as_v2());
    assert!(!r.trk.progress[&1].is_learner);
    assert!(!r.is_learner);
}

/// TestAddNodeCheckQuorum tests that addNode does not trigger a leader election
/// immediately when checkQuorum is set.
#[test]
fn test_add_node_check_quorum() {
    let mut r = new_test_raft(1, 10, 1, new_test_memory_storage(&[with_peers(&[1])]));
    r.check_quorum = true;

    r.become_candidate();
    r.become_leader();

    for _ in 0..r.election_timeout - 1 {
        r.tick();
    }

    r.apply_conf_change(&conf_change(2, pb::ConfChangeAddNode).as_v2());

    // This tick will reach electionTimeout, which triggers a quorum check.
    r.tick();

    // Node 1 should still be the leader after a single tick.
    assert_eq!(StateLeader, r.state);

    // After another electionTimeout ticks without hearing from node 2,
    // node 1 should step down.
    for _ in 0..r.election_timeout {
        r.tick();
    }

    assert_eq!(StateFollower, r.state);
}

/// Removes node 1, the remaining voter of `r`, which will panic.
#[track_caller]
fn remove_last_voter(r: &mut TestRaft) {
    let cc = conf_change(1, pb::ConfChangeRemoveNode).as_v2();
    assert!(catch_unwind(AssertUnwindSafe(|| r.apply_conf_change(&cc))).is_err(), "did not panic");
}

/// TestRemoveNode tests that removeNode could update nodes and
/// removed list correctly.
#[test]
fn test_remove_node() {
    let mut r = new_test_raft(1, 10, 1, new_test_memory_storage(&[with_peers(&[1, 2])]));
    r.apply_conf_change(&conf_change(2, pb::ConfChangeRemoveNode).as_v2());
    assert_eq!(vec![1], r.trk.voter_nodes());

    remove_last_voter(&mut r);
}

/// TestRemoveLearner tests that removeNode could update nodes and
/// removed list correctly.
#[test]
fn test_remove_learner() {
    let mut r = new_test_learner_raft(1, 10, 1, new_test_memory_storage(&[with_peers(&[1]), with_learners(&[2])]));
    r.apply_conf_change(&conf_change(2, pb::ConfChangeRemoveNode).as_v2());
    assert_eq!(vec![1], r.trk.voter_nodes());

    assert!(r.trk.learner_nodes().is_empty());

    remove_last_voter(&mut r);
}

#[test]
fn test_promotable() {
    let id = 1;
    let tests: [(&[u64], bool); 4] = [(&[1], true), (&[1, 2, 3], true), (&[], false), (&[2, 3], false)];
    for (i, (peers, wp)) in tests.into_iter().enumerate() {
        let r = new_test_raft(id, 5, 1, new_test_memory_storage(&[with_peers(peers)]));
        assert_eq!(wp, r.promotable(), "#{i}");
    }
}

#[test]
fn test_raft_nodes() {
    let tests: [([u64; 3], [u64; 3]); 2] = [([1, 2, 3], [1, 2, 3]), ([3, 2, 1], [1, 2, 3])];
    for (i, (ids, wids)) in tests.into_iter().enumerate() {
        let r = new_test_raft(1, 10, 1, new_test_memory_storage(&[with_peers(&ids)]));
        assert_eq!(wids, r.trk.voter_nodes()[..], "#{i}");
    }
}

#[test]
fn test_campaign_while_leader() {
    run_campaign_while_leader(false);
}

#[test]
fn test_pre_campaign_while_leader() {
    run_campaign_while_leader(true);
}

fn run_campaign_while_leader(pre_vote: bool) {
    let mut cfg = new_test_config(1, 5, 1, new_test_memory_storage(&[with_peers(&[1])]));
    cfg.pre_vote = pre_vote;
    let mut r = new_raft(cfg);
    assert_eq!(StateFollower, r.state);
    // We don't call campaign() directly because it comes after the check
    // for our current state.
    let _ = r.step(msg(1, 1, pb::MsgHup));
    r.advance_messages_after_append();
    assert_eq!(StateLeader, r.state);

    let term = r.term;
    let _ = r.step(msg(1, 1, pb::MsgHup));
    r.advance_messages_after_append();
    assert_eq!(StateLeader, r.state);
    assert_eq!(term, r.term);
}

/// TestCommitAfterRemoveNode verifies that pending commands can become
/// committed when a config change reduces the quorum requirements.
#[test]
fn test_commit_after_remove_node() {
    // Create a cluster with two nodes.
    let s = new_test_memory_storage(&[with_peers(&[1, 2])]);
    let mut r = new_test_raft(1, 5, 1, s.clone());
    r.become_candidate();
    r.become_leader();

    // Begin to remove the second node.
    let cc = conf_change(2, pb::ConfChangeRemoveNode);
    let msg_prop = pb::Message { r#type: Some(pb::MsgProp), ..Default::default() };
    let _ = r.step(one_entry(msg_prop.clone(), conf_change_entry(&cc)));

    // Stabilize the log and make sure nothing is committed yet.
    assert!(next_ents(&mut r, &s).is_empty());
    let cc_index = r.raft_log.last_index();

    // While the config change is pending, make another proposal.
    let _ = r.step(one_entry(msg_prop, pb::Entry { r#type: Some(pb::EntryNormal), ..data_entry(b"hello") }));

    // Node 2 acknowledges the config change, committing it.
    let _ = r.step(pb::Message {
        r#type: Some(pb::MsgAppResp),
        from: Some(2),
        index: Some(cc_index),
        ..Default::default()
    });
    let ents = next_ents(&mut r, &s);
    assert_eq!(2, ents.len());
    assert_eq!(pb::EntryNormal, ents[0].get_type());
    assert!(ents[0].data.is_none());
    assert_eq!(pb::EntryConfChange, ents[1].get_type());

    // Apply the config change. This reduces quorum requirements so the
    // pending command can now commit.
    r.apply_conf_change(&cc.as_v2());
    let ents = next_ents(&mut r, &s);
    assert_eq!(1, ents.len());
    assert_eq!(pb::EntryNormal, ents[0].get_type());
    assert_eq!(b"hello", ents[0].get_data());
}
