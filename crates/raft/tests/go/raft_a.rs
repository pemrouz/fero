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

//! Port of a first part of `raft_test.go`: TestProgressLeader to TestProposal,
//! in Go's order. The shared helpers are in `common.rs`.

extern crate std;

use super::common::StateMachine::{Nil, NopStepper};
use super::common::{
    data_entry, diffu, ents_with_config, index_terms, ltoa, msg, new_network, new_network_with_config, new_test_config,
    new_test_learner_raft, new_test_memory_storage, new_test_raft, next_ents, pre_vote_config, prop, raft_logger,
    set_randomized_election_timeout, voted_with_config, with_learners, with_peers, ConfigFunc, Network, SharedStorage,
    TestRaft,
};
use crate::log::new_log;
use crate::raft::StateType::{self, StateCandidate, StateFollower, StateLeader, StatePreCandidate};
use crate::raft::{new_raft, NONE};
use crate::raftpb as pb;
use crate::raftpb::ConfChangeI;
use crate::storage::Error;
use crate::util::{payload_size, payloads_size, vote_resp_msg_type};
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::panic::AssertUnwindSafe;
use std::panic::catch_unwind;

#[test]
fn test_progress_leader() {
    let s = new_test_memory_storage(&[with_peers(&[1, 2])]);
    let mut r = new_test_raft(1, 5, 1, s);
    r.become_candidate();
    r.become_leader();
    r.trk.progress.get_mut(&2).unwrap().become_replicate();

    // Send proposals to r1. The first 5 entries should be queued in the unstable log.
    let prop_msg = prop(1, 1, b"foo");
    for i in 0..5 {
        assert_eq!(Ok(()), r.step(prop_msg.clone()), "#{i}");
    }

    assert_eq!(0, r.trk.progress[&1].match_);

    let ents = r.raft_log.next_unstable_ents();
    assert_eq!(6, ents.len());
    assert_eq!(0, ents[0].get_data().len());
    assert_eq!(b"foo", ents[5].get_data());

    r.advance_messages_after_append();

    assert_eq!(6, r.trk.progress[&1].match_);
    assert_eq!(7, r.trk.progress[&1].next);
}

/// TestProgressResumeByHeartbeatResp ensures raft.heartbeat reset progress.paused by heartbeat response.
#[test]
fn test_progress_resume_by_heartbeat_resp() {
    let mut r = new_test_raft(1, 5, 1, new_test_memory_storage(&[with_peers(&[1, 2])]));
    r.become_candidate();
    r.become_leader();

    r.trk.progress.get_mut(&2).unwrap().msg_app_flow_paused = true;

    let _ = r.step(msg(1, 1, pb::MsgBeat));
    assert!(r.trk.progress[&2].msg_app_flow_paused);

    r.trk.progress.get_mut(&2).unwrap().become_replicate();
    assert!(!r.trk.progress[&2].msg_app_flow_paused);
    r.trk.progress.get_mut(&2).unwrap().msg_app_flow_paused = true;
    let _ = r.step(msg(2, 1, pb::MsgHeartbeatResp));
    assert!(!r.trk.progress[&2].msg_app_flow_paused);
}

#[test]
fn test_progress_paused() {
    let mut r = new_test_raft(1, 5, 1, new_test_memory_storage(&[with_peers(&[1, 2])]));
    r.become_candidate();
    r.become_leader();
    let _ = r.step(prop(1, 1, b"somedata"));
    let _ = r.step(prop(1, 1, b"somedata"));
    let _ = r.step(prop(1, 1, b"somedata"));

    let ms = r.read_messages();
    assert_eq!(1, ms.len());
}

#[test]
fn test_progress_flow_control() {
    let mut cfg = new_test_config(1, 5, 1, new_test_memory_storage(&[with_peers(&[1, 2])]));
    cfg.max_inflight_msgs = 3;
    cfg.max_size_per_msg = 2048;
    cfg.max_inflight_bytes = 9000; // A little over MaxInflightMsgs * MaxSizePerMsg.
    let mut r = new_raft(cfg);
    r.become_candidate();
    r.become_leader();

    // Throw away all the messages relating to the initial election.
    r.read_messages();

    // While node 2 is in probe state, propose a bunch of entries.
    r.trk.progress.get_mut(&2).unwrap().become_probe();
    let blob = [b'a'; 1000];
    let large = [b'b'; 5000];
    for i in 0..22 {
        // Temporarily send large messages.
        let blob: &[u8] = if (10..16).contains(&i) { &large } else { &blob };
        let _ = r.step(prop(1, 1, blob));
    }

    let ms = r.read_messages();
    // First append has two entries: the empty entry to confirm the
    // election, and the first proposal (only one proposal gets sent
    // because we're in probe state).
    assert_eq!(1, ms.len());
    assert_eq!(pb::MsgApp, ms[0].get_type());

    assert_eq!(2, ms[0].entries.len());

    assert!(ms[0].entries[0].get_data().is_empty());
    assert_eq!(1000, ms[0].entries[1].get_data().len());

    let mut ack_and_verify = |index: u64, exp_entries: &[usize]| -> u64 {
        let _ = r.step(pb::Message { index: Some(index), ..msg(2, 1, pb::MsgAppResp) });
        let ms = r.read_messages();
        assert_eq!(exp_entries.len(), ms.len());

        for (i, m) in ms.iter().enumerate() {
            assert_eq!(pb::MsgApp, m.get_type(), "#{i}");
            assert_eq!(exp_entries[i], m.entries.len(), "#{i}");
        }
        match ms[ms.len() - 1].entries.last() {
            None => index,
            Some(last) => last.get_index(),
        }
    };

    // When this append is acked, we change to replicate state and can
    // send multiple messages at once.
    let mut index = ack_and_verify(ms[0].entries[1].get_index(), &[2, 2, 2]);
    // Ack all three of those messages together and get another 3 messages. The
    // third message contains a single large entry, in contrast to 2 before.
    index = ack_and_verify(index, &[2, 1, 1]);
    // All subsequent messages contain one large entry, and we cap at 2 messages
    // because it overflows MaxInflightBytes.
    index = ack_and_verify(index, &[1, 1]);
    index = ack_and_verify(index, &[1, 1]);
    // Start getting small messages again.
    index = ack_and_verify(index, &[1, 2, 2]);
    ack_and_verify(index, &[2]);
}

#[test]
fn test_uncommitted_entry_limit() {
    // Use a relatively large number of entries here to prevent regression of a
    // bug which computed the size before it was fixed. This test would fail
    // with the bug, either because we'd get dropped proposals earlier than we
    // expect them, or because the final tally ends up nonzero. (At the time of
    // writing, the former).
    const MAX_ENTRIES: u64 = 1024;
    let test_entry = data_entry(b"testdata");
    let max_entry_size = MAX_ENTRIES * payload_size(&test_entry);

    assert_eq!(0, payload_size(&pb::Entry { data: None, ..Default::default() }));

    let mut cfg = new_test_config(1, 5, 1, new_test_memory_storage(&[with_peers(&[1, 2, 3])]));
    cfg.max_uncommitted_entries_size = max_entry_size;
    cfg.max_inflight_msgs = 2 * 1024; // avoid interference
    let mut r = new_raft(cfg);
    r.become_candidate();
    r.become_leader();
    assert_eq!(0, r.uncommitted_size);

    // Set the two followers to the replicate state. Commit to tail of log.
    const NUM_FOLLOWERS: u64 = 2;
    r.trk.progress.get_mut(&2).unwrap().become_replicate();
    r.trk.progress.get_mut(&3).unwrap().become_replicate();
    r.uncommitted_size = 0;

    // Send proposals to r1. The first 5 entries should be appended to the log.
    let prop_msg = pb::Message { entries: vec![test_entry.clone()], ..msg(1, 1, pb::MsgProp) };
    let mut prop_ents = Vec::new();
    for i in 0..MAX_ENTRIES {
        assert_eq!(Ok(()), r.step(prop_msg.clone()), "#{i}");
        prop_ents.push(test_entry.clone());
    }

    // Send one more proposal to r1. It should be rejected.
    assert_eq!(Err(Error::ProposalDropped), r.step(prop_msg.clone()));

    // Read messages and reduce the uncommitted size as if we had committed
    // these entries.
    let ms = r.read_messages();
    assert_eq!(MAX_ENTRIES * NUM_FOLLOWERS, ms.len() as u64);
    r.reduce_uncommitted_size(payloads_size(&prop_ents));
    assert_eq!(0, r.uncommitted_size);

    // Send a single large proposal to r1. Should be accepted even though it
    // pushes us above the limit because we were beneath it before the proposal.
    let prop_ents: Vec<pb::Entry> = (0..2 * MAX_ENTRIES).map(|_| test_entry.clone()).collect();
    let prop_msg_large = pb::Message { entries: prop_ents.clone(), ..msg(1, 1, pb::MsgProp) };
    assert_eq!(Ok(()), r.step(prop_msg_large));

    // Send one more proposal to r1. It should be rejected, again.
    assert_eq!(Err(Error::ProposalDropped), r.step(prop_msg));

    // But we can always append an entry with no Data. This is used both for the
    // leader's first empty entry and for auto-transitioning out of joint config
    // states.
    assert_eq!(Ok(()), r.step(pb::Message { entries: vec![pb::Entry::default()], ..msg(1, 1, pb::MsgProp) }));

    // Read messages and reduce the uncommitted size as if we had committed
    // these entries.
    let ms = r.read_messages();
    assert_eq!(2 * NUM_FOLLOWERS, ms.len() as u64);
    r.reduce_uncommitted_size(payloads_size(&prop_ents));
    assert_eq!(0, r.uncommitted_size);
}

#[test]
fn test_leader_election() {
    run_leader_election(false);
}

#[test]
fn test_leader_election_pre_vote() {
    run_leader_election(true);
}

fn run_leader_election(pre_vote: bool) {
    let mut cfg: ConfigFunc = None;
    let mut cand_state = StateCandidate;
    let mut cand_term = 1;
    if pre_vote {
        cfg = Some(pre_vote_config);
        // In pre-vote mode, an election that fails to complete
        // leaves the node in pre-candidate state without advancing
        // the term.
        cand_state = StatePreCandidate;
        cand_term = 0;
    }
    let ents = |terms: &[u64]| ents_with_config(cfg, terms).into();
    let tests: Vec<(Network, StateType, u64)> = vec![
        (new_network_with_config(cfg, vec![Nil, Nil, Nil]), StateLeader, 1),
        (new_network_with_config(cfg, vec![Nil, Nil, NopStepper]), StateLeader, 1),
        (new_network_with_config(cfg, vec![Nil, NopStepper, NopStepper]), cand_state, cand_term),
        (new_network_with_config(cfg, vec![Nil, NopStepper, NopStepper, Nil]), cand_state, cand_term),
        (new_network_with_config(cfg, vec![Nil, NopStepper, NopStepper, Nil, Nil]), StateLeader, 1),
        // three logs further along than 0, but in the same term so rejections
        // are returned instead of the votes being ignored.
        (new_network_with_config(cfg, vec![Nil, ents(&[1]), ents(&[1]), ents(&[1, 1]), Nil]), StateFollower, 1),
    ];

    for (i, (mut tt, state, exp_term)) in tests.into_iter().enumerate() {
        tt.send(msg(1, 1, pb::MsgHup));
        let sm = tt.raft(1);
        assert_eq!(state, sm.state, "#{i}");
        assert_eq!(exp_term, sm.term, "#{i}");
    }
}

/// A raft of the learner tests, whose group is the voter 1 and the learner 2.
fn voter_1_learner_2(id: u64) -> TestRaft {
    new_test_learner_raft(id, 10, 1, new_test_memory_storage(&[with_peers(&[1]), with_learners(&[2])]))
}

/// Ticks `r` until its election times out: a loop that Go's learner tests repeat.
fn tick_to_election(r: &mut TestRaft) {
    set_randomized_election_timeout(r, r.election_timeout);
    for _ in 0..r.election_timeout {
        r.tick();
    }
}

/// TestLearnerElectionTimeout verfies that the leader should not start election even
/// when times out.
#[test]
fn test_learner_election_timeout() {
    let mut n1 = voter_1_learner_2(1);
    let mut n2 = voter_1_learner_2(2);

    n1.become_follower(1, NONE);
    n2.become_follower(1, NONE);

    // n2 is learner. Learner should not start election even when times out.
    tick_to_election(&mut n2);

    assert_eq!(StateFollower, n2.state);
}

/// TestLearnerPromotion verifies that the learner should not election until
/// it is promoted to a normal peer.
#[test]
fn test_learner_promotion() {
    let mut n1 = voter_1_learner_2(1);
    let mut n2 = voter_1_learner_2(2);

    n1.become_follower(1, NONE);
    n2.become_follower(1, NONE);

    let mut nt = new_network(vec![n1.into(), n2.into()]);

    assert_ne!(StateLeader, nt.raft(1).state);

    // n1 should become leader
    tick_to_election(nt.raft_mut(1));
    nt.raft_mut(1).advance_messages_after_append();

    assert_eq!(StateLeader, nt.raft(1).state);
    assert_eq!(StateFollower, nt.raft(2).state);

    nt.send(msg(1, 1, pb::MsgBeat));

    let cc = pb::ConfChange { node_id: Some(2), r#type: Some(pb::ConfChangeAddNode), ..Default::default() };
    nt.raft_mut(1).apply_conf_change(&cc.as_v2());
    nt.raft_mut(2).apply_conf_change(&cc.as_v2());
    assert!(!nt.raft(2).is_learner);

    // n2 start election, should become leader
    tick_to_election(nt.raft_mut(2));
    nt.raft_mut(2).advance_messages_after_append();

    nt.send(msg(2, 2, pb::MsgBeat));

    assert_eq!(StateFollower, nt.raft(1).state);
    assert_eq!(StateLeader, nt.raft(2).state);
}

/// TestLearnerCanVote checks that a learner can vote when it receives a valid Vote request.
/// See (*raft).Step for why this is necessary and correct behavior.
#[test]
fn test_learner_can_vote() {
    let mut n2 = voter_1_learner_2(2);

    n2.become_follower(1, NONE);

    let _ = n2.step(pb::Message { term: Some(2), log_term: Some(11), index: Some(11), ..msg(1, 2, pb::MsgVote) });

    let msgs = n2.read_messages();
    assert_eq!(1, msgs.len());
    assert_eq!(msgs[0].get_type(), pb::MsgVoteResp);
    assert!(!msgs[0].get_reject(), "expected learner to not reject vote");
}

#[test]
fn test_leader_cycle() {
    run_leader_cycle(false);
}

#[test]
fn test_leader_cycle_pre_vote() {
    run_leader_cycle(true);
}

/// testLeaderCycle verifies that each node in a cluster can campaign
/// and be elected in turn. This ensures that elections (including
/// pre-vote) work when not starting from a clean slate (as they do in
/// TestLeaderElection)
fn run_leader_cycle(pre_vote: bool) {
    let mut cfg: ConfigFunc = None;
    if pre_vote {
        cfg = Some(pre_vote_config);
    }
    let mut n = new_network_with_config(cfg, vec![Nil, Nil, Nil]);
    for campaigner_id in 1..=3 {
        n.send(msg(campaigner_id, campaigner_id, pb::MsgHup));

        for &id in n.peers.keys() {
            let sm = n.raft(id);
            if sm.id == campaigner_id {
                assert_eq!(StateLeader, sm.state, "preVote={pre_vote}: campaigning node {}", sm.id);
            } else {
                assert_eq!(
                    StateFollower, sm.state,
                    "preVote={pre_vote}: campaigning node {campaigner_id}, current node {}",
                    sm.id
                );
            }
        }
    }
}

/// TestLeaderElectionOverwriteNewerLogs tests a scenario in which a
/// newly-elected leader does *not* have the newest (i.e. highest term)
/// log entries, and must overwrite higher-term log entries with
/// lower-term ones.
#[test]
fn test_leader_election_overwrite_newer_logs() {
    run_leader_election_overwrite_newer_logs(false);
}

#[test]
fn test_leader_election_overwrite_newer_logs_pre_vote() {
    run_leader_election_overwrite_newer_logs(true);
}

fn run_leader_election_overwrite_newer_logs(pre_vote: bool) {
    let mut cfg: ConfigFunc = None;
    if pre_vote {
        cfg = Some(pre_vote_config);
    }
    // This network represents the results of the following sequence of
    // events:
    // - Node 1 won the election in term 1.
    // - Node 1 replicated a log entry to node 2 but died before sending
    //   it to other nodes.
    // - Node 3 won the second election in term 2.
    // - Node 3 wrote an entry to its logs but died without sending it
    //   to any other nodes.
    //
    // At this point, nodes 1, 2, and 3 all have uncommitted entries in
    // their logs and could win an election at term 3. The winner's log
    // entry overwrites the losers'. (TestLeaderSyncFollowerLog tests
    // the case where older log entries are overwritten, so this test
    // focuses on the case where the newer entries are lost).
    let mut n = new_network_with_config(
        cfg,
        vec![
            ents_with_config(cfg, &[1]).into(),  // Node 1: Won first election
            ents_with_config(cfg, &[1]).into(),  // Node 2: Got logs from node 1
            ents_with_config(cfg, &[2]).into(),  // Node 3: Won second election
            voted_with_config(cfg, 3, 2).into(), // Node 4: Voted but didn't get logs
            voted_with_config(cfg, 3, 2).into(), // Node 5: Voted but didn't get logs
        ],
    );

    // Node 1 campaigns. The election fails because a quorum of nodes
    // know about the election that already happened at term 2. Node 1's
    // term is pushed ahead to 2.
    n.send(msg(1, 1, pb::MsgHup));
    let sm1 = n.raft(1);
    assert_eq!(StateFollower, sm1.state);
    assert_eq!(2, sm1.term);

    // Node 1 campaigns again with a higher term. This time it succeeds.
    n.send(msg(1, 1, pb::MsgHup));
    let sm1 = n.raft(1);
    assert_eq!(StateLeader, sm1.state);
    assert_eq!(3, sm1.term);

    // Now all nodes agree on a log entry with term 1 at index 1 (and
    // term 3 at index 2).
    for &i in n.peers.keys() {
        let sm = n.raft(i);
        let entries = sm.raft_log.all_entries();
        assert_eq!(2, entries.len(), "node {i}");
        assert_eq!(1, entries[0].get_term(), "node {i}");
        assert_eq!(3, entries[1].get_term(), "node {i}");
    }
}

#[test]
fn test_vote_from_any_state() {
    run_vote_from_any_state(pb::MsgVote);
}

#[test]
fn test_pre_vote_from_any_state() {
    run_vote_from_any_state(pb::MsgPreVote);
}

fn run_vote_from_any_state(vt: pb::MessageType) {
    // Go counts from 0 to numStates.
    for st in [StateFollower, StateCandidate, StateLeader, StatePreCandidate] {
        let mut r = new_test_raft(1, 10, 1, new_test_memory_storage(&[with_peers(&[1, 2, 3])]));
        r.term = 1;

        match st {
            StateFollower => r.become_follower(r.term, 3),
            StatePreCandidate => r.become_pre_candidate(),
            StateCandidate => r.become_candidate(),
            StateLeader => {
                r.become_candidate();
                r.become_leader();
            }
        }

        // Note that setting our state above may have advanced r.Term
        // past its initial value.
        let orig_term = r.term;
        let new_term = r.term + 1;

        let m = pb::Message { term: Some(new_term), log_term: Some(new_term), index: Some(42), ..msg(2, 1, vt) };
        assert_eq!(Ok(()), r.step(m), "{vt},{st}");
        let msgs = r.read_messages();
        assert_eq!(1, msgs.len(), "{vt},{st}");
        let resp = &msgs[0];
        assert_eq!(vote_resp_msg_type(vt), resp.get_type(), "{vt},{st}");
        assert!(!resp.get_reject(), "{vt},{st}");

        // If this was a real vote, we reset our state and term.
        if vt == pb::MsgVote {
            assert_eq!(StateFollower, r.state, "{vt},{st}");
            assert_eq!(new_term, r.term, "{vt},{st}");
            assert_eq!(2, r.vote, "{vt},{st}");
        } else {
            // In a prevote, nothing changes.
            assert_eq!(st, r.state, "{vt},{st}");
            assert_eq!(orig_term, r.term, "{vt},{st}");
            // if st == StateFollower or StatePreCandidate, r hasn't voted yet.
            // In StateCandidate or StateLeader, it's voted for itself.
            assert!(r.vote == NONE || r.vote == 1, "{vt},{st}: vote {}, want {NONE} or 1", r.vote);
        }
    }
}

#[test]
fn test_log_replication() {
    let tests: Vec<(Network, Vec<pb::Message>, u64)> = vec![
        (new_network(vec![Nil, Nil, Nil]), vec![prop(1, 1, b"somedata")], 2),
        (
            new_network(vec![Nil, Nil, Nil]),
            vec![prop(1, 1, b"somedata"), msg(1, 2, pb::MsgHup), prop(1, 2, b"somedata")],
            4,
        ),
    ];

    for (i, (mut tt, msgs, wcommitted)) in tests.into_iter().enumerate() {
        tt.send(msg(1, 1, pb::MsgHup));

        for m in &msgs {
            tt.send(m.clone());
        }

        let ids: Vec<u64> = tt.peers.keys().copied().collect();
        for j in ids {
            let storage = tt.storage[&j].clone();
            let sm = tt.raft_mut(j);

            assert_eq!(wcommitted, sm.raft_log.committed, "#{i}.{j}");

            let mut ents = next_ents(sm, &storage);
            ents.retain(|e| e.data.is_some());
            let props = msgs.iter().filter(|m| m.get_type() == pb::MsgProp);
            for (k, m) in props.enumerate() {
                assert_eq!(m.entries[0].get_data(), ents[k].get_data(), "#{i}.{j}");
            }
        }
    }
}

/// TestLearnerLogReplication tests that a learner can receive entries from the leader.
#[test]
fn test_learner_log_replication() {
    let n1 = voter_1_learner_2(1);
    let n2 = voter_1_learner_2(2);

    let mut nt = new_network(vec![n1.into(), n2.into()]);
    nt.t = true;

    nt.raft_mut(1).become_follower(1, NONE);
    nt.raft_mut(2).become_follower(1, NONE);

    tick_to_election(nt.raft_mut(1));
    nt.raft_mut(1).advance_messages_after_append();

    nt.send(msg(1, 1, pb::MsgBeat));

    // n1 is leader and n2 is learner
    assert_eq!(StateLeader, nt.raft(1).state);
    assert!(nt.raft(2).is_learner);

    let next_committed = 2;
    nt.send(prop(1, 1, b"somedata"));

    let (n1, n2) = (nt.raft(1), nt.raft(2));
    assert_eq!(next_committed, n1.raft_log.committed);
    assert_eq!(n1.raft_log.committed, n2.raft_log.committed);

    let match_ = n1.trk.progress[&2].match_;
    assert_eq!(n2.raft_log.committed, match_);
}

#[test]
fn test_single_node_commit() {
    let s = new_test_memory_storage(&[with_peers(&[1])]);
    let cfg = new_test_config(1, 10, 1, s);
    let r = new_raft(cfg);
    let mut tt = new_network(vec![r.into()]);
    tt.send(msg(1, 1, pb::MsgHup));
    tt.send(prop(1, 1, b"some data"));
    tt.send(prop(1, 1, b"some data"));

    let sm = tt.raft(1);
    assert_eq!(3, sm.raft_log.committed);
}

/// TestCannotCommitWithoutNewTermEntry tests the entries cannot be committed
/// when leader changes, no new proposal comes in and ChangeTerm proposal is
/// filtered.
#[test]
fn test_cannot_commit_without_new_term_entry() {
    let mut tt = new_network(vec![Nil, Nil, Nil, Nil, Nil]);
    tt.send(msg(1, 1, pb::MsgHup));

    // 0 cannot reach 2,3,4
    tt.cut(1, 3);
    tt.cut(1, 4);
    tt.cut(1, 5);

    tt.send(prop(1, 1, b"some data"));
    tt.send(prop(1, 1, b"some data"));

    assert_eq!(1, tt.raft(1).raft_log.committed);

    // network recovery
    tt.recover();
    // avoid committing ChangeTerm proposal
    tt.ignore(pb::MsgApp);

    // elect 2 as the new leader with term 2
    tt.send(msg(2, 2, pb::MsgHup));

    // no log entries from previous term should be committed
    assert_eq!(1, tt.raft(2).raft_log.committed);

    tt.recover();
    // send heartbeat; reset wait
    tt.send(msg(2, 2, pb::MsgBeat));
    // append an entry at current term
    tt.send(prop(2, 2, b"some data"));
    // expect the committed to be advanced
    assert_eq!(5, tt.raft(2).raft_log.committed);
}

/// TestCommitWithoutNewTermEntry tests the entries could be committed
/// when leader changes, no new proposal comes in.
#[test]
fn test_commit_without_new_term_entry() {
    let mut tt = new_network(vec![Nil, Nil, Nil, Nil, Nil]);
    tt.send(msg(1, 1, pb::MsgHup));

    // 0 cannot reach 3,4,5
    tt.cut(1, 3);
    tt.cut(1, 4);
    tt.cut(1, 5);

    tt.send(prop(1, 1, b"some data"));
    tt.send(prop(1, 1, b"some data"));

    assert_eq!(1, tt.raft(1).raft_log.committed);

    // network recovery
    tt.recover();

    // elect 2 as the new leader with term 2
    // after append a ChangeTerm entry from the current term, all entries
    // should be committed
    tt.send(msg(2, 2, pb::MsgHup));

    assert_eq!(4, tt.raft(1).raft_log.committed);
}

#[test]
fn test_dueling_candidates() {
    let s1 = new_test_memory_storage(&[with_peers(&[1, 2, 3])]);
    let s2 = new_test_memory_storage(&[with_peers(&[1, 2, 3])]);
    let s3 = new_test_memory_storage(&[with_peers(&[1, 2, 3])]);
    let a = new_test_raft(1, 10, 1, s1);
    let b = new_test_raft(2, 10, 1, s2);
    let c = new_test_raft(3, 10, 1, s3);

    let mut nt = new_network(vec![a.into(), b.into(), c.into()]);
    nt.cut(1, 3);

    nt.send(msg(1, 1, pb::MsgHup));
    nt.send(msg(3, 3, pb::MsgHup));

    // 1 becomes leader since it receives votes from 1 and 2
    assert_eq!(StateLeader, nt.raft(1).state);

    // 3 stays as candidate since it receives a vote from 3 and a rejection from 2
    assert_eq!(StateCandidate, nt.raft(3).state);

    nt.recover();

    // candidate 3 now increases its term and tries to vote again
    // we expect it to disrupt the leader 1 since it has a higher term
    // 3 will be follower again since both 1 and 2 rejects its vote request since 3 does not have a long enough log
    nt.send(msg(3, 3, pb::MsgHup));
    assert_eq!(StateFollower, nt.raft(3).state);

    let tests = [
        // sm, state, term, lastIndex
        (nt.raft(1), StateFollower, 2, 1),
        (nt.raft(2), StateFollower, 2, 1),
        (nt.raft(3), StateFollower, 2, 0),
    ];

    for (i, (sm, state, term, last_index)) in tests.into_iter().enumerate() {
        assert_eq!(state, sm.state, "#{i}");
        assert_eq!(term, sm.term, "#{i}");
        assert_eq!(last_index, sm.raft_log.last_index(), "#{i}");
    }
}

#[test]
fn test_dueling_pre_candidates() {
    let mut cfg_a = new_test_config(1, 10, 1, new_test_memory_storage(&[with_peers(&[1, 2, 3])]));
    let mut cfg_b = new_test_config(2, 10, 1, new_test_memory_storage(&[with_peers(&[1, 2, 3])]));
    let mut cfg_c = new_test_config(3, 10, 1, new_test_memory_storage(&[with_peers(&[1, 2, 3])]));
    cfg_a.pre_vote = true;
    cfg_b.pre_vote = true;
    cfg_c.pre_vote = true;
    let a = new_raft(cfg_a);
    let b = new_raft(cfg_b);
    let c = new_raft(cfg_c);

    let mut nt = new_network(vec![a.into(), b.into(), c.into()]);
    nt.t = true;
    nt.cut(1, 3);

    nt.send(msg(1, 1, pb::MsgHup));
    nt.send(msg(3, 3, pb::MsgHup));

    // 1 becomes leader since it receives votes from 1 and 2
    assert_eq!(StateLeader, nt.raft(1).state);

    // 3 campaigns then reverts to follower when its PreVote is rejected
    assert_eq!(StateFollower, nt.raft(3).state);

    nt.recover();

    // Candidate 3 now increases its term and tries to vote again.
    // With PreVote, it does not disrupt the leader.
    nt.send(msg(3, 3, pb::MsgHup));

    let tests = [
        // sm, state, term, lastIndex
        (nt.raft(1), StateLeader, 1, 1),
        (nt.raft(2), StateFollower, 1, 1),
        (nt.raft(3), StateFollower, 1, 0),
    ];

    for (i, (sm, state, term, last_index)) in tests.into_iter().enumerate() {
        assert_eq!(state, sm.state, "#{i}");
        assert_eq!(term, sm.term, "#{i}");
        assert_eq!(last_index, sm.raft_log.last_index(), "#{i}");
    }
}

/// The text of a log that holds the leader's empty entry and one of `data`,
/// both of term 1.
fn log_of_one_proposal(data: &[u8]) -> String {
    let ents = vec![
        pb::Entry::default(),
        pb::Entry { data: None, term: Some(1), index: Some(1), ..Default::default() },
        pb::Entry { term: Some(1), index: Some(2), ..data_entry(data) },
    ];
    ltoa(&new_log(SharedStorage::with_ents(ents), raft_logger()))
}

#[test]
fn test_candidate_concede() {
    let mut tt = new_network(vec![Nil, Nil, Nil]);
    tt.isolate(1);

    tt.send(msg(1, 1, pb::MsgHup));
    tt.send(msg(3, 3, pb::MsgHup));

    // heal the partition
    tt.recover();
    // send heartbeat; reset wait
    tt.send(msg(3, 3, pb::MsgBeat));

    let data = b"force follower";
    // send a proposal to 3 to flush out a MsgApp to 1
    tt.send(prop(3, 3, data));
    // send heartbeat; flush out commit
    tt.send(msg(3, 3, pb::MsgBeat));

    let a = tt.raft(1);
    assert_eq!(StateFollower, a.state);
    assert_eq!(1, a.term);

    let want_log = log_of_one_proposal(data);
    for (i, sm) in tt.rafts() {
        let l = ltoa(&sm.raft_log);
        assert_eq!("", diffu(&want_log, &l), "#{i}");
    }
}

#[test]
fn test_single_node_candidate() {
    let mut tt = new_network(vec![Nil]);
    tt.send(msg(1, 1, pb::MsgHup));

    assert_eq!(StateLeader, tt.raft(1).state);
}

#[test]
fn test_single_node_pre_candidate() {
    let mut tt = new_network_with_config(Some(pre_vote_config), vec![Nil]);
    tt.send(msg(1, 1, pb::MsgHup));

    assert_eq!(StateLeader, tt.raft(1).state);
}

#[test]
fn test_old_messages() {
    let mut tt = new_network(vec![Nil, Nil, Nil]);
    // make 0 leader @ term 3
    tt.send(msg(1, 1, pb::MsgHup));
    tt.send(msg(2, 2, pb::MsgHup));
    tt.send(msg(1, 1, pb::MsgHup));
    // pretend we're an old leader trying to make progress; this entry is expected to be ignored.
    tt.send(pb::Message { term: Some(2), entries: index_terms(3, &[2]), ..msg(2, 1, pb::MsgApp) });
    // commit a new entry
    tt.send(prop(1, 1, b"somedata"));

    let mut ents = index_terms(0, &[0, 1, 2, 3, 3]);
    ents[4].data = Some(b"somedata".to_vec().into());
    let ilog = new_log(SharedStorage::with_ents(ents), raft_logger());
    let base = ltoa(&ilog);
    for (i, sm) in tt.rafts() {
        let l = ltoa(&sm.raft_log);
        assert_eq!("", diffu(&base, &l), "#{i}");
    }
}

// TestOldMessagesReply - optimization - reply with new term.

#[test]
fn test_proposal() {
    let tests: Vec<(Network, bool)> = vec![
        (new_network(vec![Nil, Nil, Nil]), true),
        (new_network(vec![Nil, Nil, NopStepper]), true),
        (new_network(vec![Nil, NopStepper, NopStepper]), false),
        (new_network(vec![Nil, NopStepper, NopStepper, Nil]), false),
        (new_network(vec![Nil, NopStepper, NopStepper, Nil, Nil]), true),
    ];

    for (j, (mut tt, success)) in tests.into_iter().enumerate() {
        let mut send = |m: pb::Message| {
            if success {
                tt.send(m);
            } else {
                // only recover if we expect it to panic (success==false)
                let _ = catch_unwind(AssertUnwindSafe(|| tt.send(m)));
            }
        };

        let data = b"somedata";

        // promote 1 to become leader
        send(msg(1, 1, pb::MsgHup));
        send(prop(1, 1, data));
        let r = tt.raft(1);

        let base =
            if success { log_of_one_proposal(data) } else { ltoa(&new_log(SharedStorage::new(), raft_logger())) };
        for (i, sm) in tt.rafts() {
            let l = ltoa(&sm.raft_log);
            assert_eq!("", diffu(&base, &l), "#{j}, peer {i}");
        }
        assert_eq!(1, r.term, "#{j}");
    }
}
