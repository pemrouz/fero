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

//! Port of a last part of `raft_test.go`, TestLeaderTransferToUpToDateNode to
//! TestFastLogRejection and TestLogReplicationWithReorderedMessage, and of all
//! of `raft_snap_test.go` and `raft_flow_control_test.go`, in Go's order. The
//! shared helpers are in `common.rs`.

extern crate std;

use super::common::StateMachine::Nil;
use super::common::{
    data_entry, expect_one_message, index_terms, msg, must_append_entry, new_network, new_test_memory_storage,
    new_test_raft, next_ents, prop, set_randomized_election_timeout, with_peers, Network, SharedStorage, TestRaft,
};
use crate::raft::StateType::{self, StateCandidate, StateFollower, StateLeader, StatePreCandidate};
use crate::raft::NONE;
use crate::raftpb as pb;
use crate::raftpb::ConfChangeI;
use crate::storage::Error;
use crate::tracker;
use alloc::boxed::Box;
use alloc::rc::Rc;
use alloc::vec;
use alloc::vec::Vec;
use core::cell::RefCell;

/// Go's MsgProp to node 1 with `Entries: []*pb.Entry{{}}`: one entry without data.
fn empty_prop() -> pb::Message {
    pb::Message { entries: vec![pb::Entry::default()], ..msg(1, 1, pb::MsgProp) }
}

/// The start of nearly every transfer test: `newNetwork(nil, nil, nil)`, then a
/// MsgHup to node 1.
fn network_led_by_1() -> Network {
    let mut nt = new_network(vec![Nil, Nil, Nil]);
    nt.send(msg(1, 1, pb::MsgHup));
    nt
}

/// Go's `newTestRaft(id, 10, 1, newTestMemoryStorage(withPeers(1, 2, 3)))`, then
/// `becomeFollower(1, None)`, as the pre-vote tests make each node.
fn follower_of_3(id: u64) -> TestRaft {
    let mut n = new_test_raft(id, 10, 1, new_test_memory_storage(&[with_peers(&[1, 2, 3])]));
    n.become_follower(1, NONE);
    n
}

/// TestLeaderTransferToUpToDateNode verifies transferring should succeed
/// if the transferee has the most up-to-date log entries when transfer starts.
#[test]
fn test_leader_transfer_to_up_to_date_node() {
    let mut nt = network_led_by_1();

    assert_eq!(1, nt.raft(1).lead);

    // Transfer leadership to 2.
    nt.send(msg(2, 1, pb::MsgTransferLeader));

    check_leader_transfer_state(nt.raft(1), StateFollower, 2);

    // After some log replication, transfer leadership back to 1.
    nt.send(empty_prop());

    nt.send(msg(1, 2, pb::MsgTransferLeader));

    check_leader_transfer_state(nt.raft(1), StateLeader, 1);
}

/// TestLeaderTransferToUpToDateNodeFromFollower verifies transferring should succeed
/// if the transferee has the most up-to-date log entries when transfer starts.
/// Not like TestLeaderTransferToUpToDateNode, where the leader transfer message
/// is sent to the leader, in this test case every leader transfer message is sent
/// to the follower.
#[test]
fn test_leader_transfer_to_up_to_date_node_from_follower() {
    let mut nt = network_led_by_1();

    assert_eq!(1, nt.raft(1).lead);

    // Transfer leadership to 2.
    nt.send(msg(2, 2, pb::MsgTransferLeader));

    check_leader_transfer_state(nt.raft(1), StateFollower, 2);

    // After some log replication, transfer leadership back to 1.
    nt.send(empty_prop());

    nt.send(msg(1, 1, pb::MsgTransferLeader));

    check_leader_transfer_state(nt.raft(1), StateLeader, 1);
}

/// TestLeaderTransferWithCheckQuorum ensures transferring leader still works
/// even the current leader is still under its leader lease
#[test]
fn test_leader_transfer_with_check_quorum() {
    let mut nt = new_network(vec![Nil, Nil, Nil]);
    for i in 1..4_u8 {
        let r = nt.raft_mut(u64::from(i));
        r.check_quorum = true;
        set_randomized_election_timeout(r, r.election_timeout + i64::from(i));
    }

    // Letting peer 2 electionElapsed reach to timeout so that it can vote for peer 1
    let f = nt.raft_mut(2);
    for _ in 0..f.election_timeout {
        f.tick();
    }

    nt.send(msg(1, 1, pb::MsgHup));

    assert_eq!(StateLeader, nt.raft(1).state);

    // Transfer leadership to 2.
    nt.send(msg(2, 1, pb::MsgTransferLeader));

    check_leader_transfer_state(nt.raft(1), StateFollower, 2);

    // After some log replication, transfer leadership back to 1.
    nt.send(empty_prop());

    nt.send(msg(1, 2, pb::MsgTransferLeader));

    check_leader_transfer_state(nt.raft(1), StateLeader, 1);
}

#[test]
fn test_leader_transfer_to_slow_follower() {
    let mut nt = network_led_by_1();

    nt.isolate(3);
    nt.send(empty_prop());

    nt.recover();
    assert_eq!(1, nt.raft(1).trk.progress[&3].match_);

    // Transfer leadership to 3 when node 3 is lack of log.
    nt.send(msg(3, 1, pb::MsgTransferLeader));

    check_leader_transfer_state(nt.raft(1), StateFollower, 3);
}

#[test]
fn test_leader_transfer_after_snapshot() {
    let mut nt = network_led_by_1();

    nt.isolate(3);

    nt.send(empty_prop());
    let storage = nt.storage[&1].clone();
    let lead = nt.raft_mut(1);
    next_ents(lead, &storage);
    let cs = pb::ConfState { voters: lead.trk.voter_nodes(), ..Default::default() };
    storage.ms().create_snapshot(lead.raft_log.applied, Some(&cs), None).unwrap();
    storage.ms().compact(lead.raft_log.applied).unwrap();

    nt.recover();
    assert_eq!(1, nt.raft(1).trk.progress[&3].match_);

    let filtered = Rc::new(RefCell::new(pb::Message::default()));
    // Snapshot needs to be applied before sending MsgAppResp
    let hook_filtered = filtered.clone();
    nt.msg_hook = Some(Box::new(move |m| {
        if m.get_type() != pb::MsgAppResp || m.get_from() != 3 || m.get_reject() {
            return true;
        }
        *hook_filtered.borrow_mut() = m.clone();
        false
    }));
    // Transfer leadership to 3 when node 3 is lack of snapshot.
    nt.send(msg(3, 1, pb::MsgTransferLeader));
    assert_eq!(StateLeader, nt.raft(1).state);
    assert_ne!(pb::Message::default(), *filtered.borrow());

    // Apply snapshot and resume progress
    let storage = nt.storage[&3].clone();
    let follower = nt.raft_mut(3);
    let snap = follower.raft_log.next_unstable_snapshot().unwrap();
    storage.ms().apply_snapshot(snap.clone()).unwrap();
    follower.applied_snap(&snap);
    nt.msg_hook = None;
    nt.send(filtered.take());

    check_leader_transfer_state(nt.raft(1), StateFollower, 3);
}

#[test]
fn test_leader_transfer_to_self() {
    let mut nt = network_led_by_1();

    // Transfer leadership to self, there will be noop.
    nt.send(msg(1, 1, pb::MsgTransferLeader));
    check_leader_transfer_state(nt.raft(1), StateLeader, 1);
}

#[test]
fn test_leader_transfer_to_non_existing_node() {
    let mut nt = network_led_by_1();

    // Transfer leadership to non-existing node, there will be noop.
    nt.send(msg(4, 1, pb::MsgTransferLeader));
    check_leader_transfer_state(nt.raft(1), StateLeader, 1);
}

#[test]
fn test_leader_transfer_timeout() {
    let mut nt = network_led_by_1();

    nt.isolate(3);

    // Transfer leadership to isolated node, wait for timeout.
    nt.send(msg(3, 1, pb::MsgTransferLeader));
    let lead = nt.raft_mut(1);
    assert_eq!(3, lead.lead_transferee);

    for _ in 0..lead.heartbeat_timeout {
        lead.tick();
    }
    assert_eq!(3, lead.lead_transferee);

    for _ in 0..lead.election_timeout - lead.heartbeat_timeout {
        lead.tick();
    }

    check_leader_transfer_state(lead, StateLeader, 1);
}

#[test]
fn test_leader_transfer_ignore_proposal() {
    let s = new_test_memory_storage(&[with_peers(&[1, 2, 3])]);
    let r = new_test_raft(1, 10, 1, s.clone());
    let mut nt = new_network(vec![r.into(), Nil, Nil]);
    nt.send(msg(1, 1, pb::MsgHup));

    nt.isolate(3);

    next_ents(nt.raft_mut(1), &s); // handle empty entry

    // Transfer leadership to isolated node to let transfer pending, then send proposal.
    nt.send(msg(3, 1, pb::MsgTransferLeader));
    assert_eq!(3, nt.raft(1).lead_transferee);

    nt.send(empty_prop());
    let lead = nt.raft_mut(1);
    assert_eq!(Err(Error::ProposalDropped), lead.step(empty_prop()));

    assert_eq!(1, lead.trk.progress[&1].match_);
}

#[test]
fn test_leader_transfer_receive_higher_term_vote() {
    let mut nt = network_led_by_1();

    nt.isolate(3);

    // Transfer leadership to isolated node to let transfer pending.
    nt.send(msg(3, 1, pb::MsgTransferLeader));
    assert_eq!(3, nt.raft(1).lead_transferee);

    nt.send(pb::Message { index: Some(1), term: Some(2), ..msg(2, 2, pb::MsgHup) });

    check_leader_transfer_state(nt.raft(1), StateFollower, 2);
}

#[test]
fn test_leader_transfer_remove_node() {
    let mut nt = network_led_by_1();

    nt.ignore(pb::MsgTimeoutNow);

    // The leadTransferee is removed when leadship transferring.
    nt.send(msg(3, 1, pb::MsgTransferLeader));
    let lead = nt.raft_mut(1);
    assert_eq!(3, lead.lead_transferee);

    let cc = pb::ConfChange { node_id: Some(3), r#type: Some(pb::ConfChangeRemoveNode), ..Default::default() };
    lead.apply_conf_change(&cc.as_v2());

    check_leader_transfer_state(lead, StateLeader, 1);
}

#[test]
fn test_leader_transfer_demote_node() {
    let mut nt = network_led_by_1();

    nt.ignore(pb::MsgTimeoutNow);

    // The leadTransferee is demoted when leadship transferring.
    nt.send(msg(3, 1, pb::MsgTransferLeader));
    let lead = nt.raft_mut(1);
    assert_eq!(3, lead.lead_transferee);

    lead.apply_conf_change(&pb::ConfChangeV2 {
        changes: vec![
            pb::ConfChangeSingle { r#type: Some(pb::ConfChangeRemoveNode), node_id: Some(3) },
            pb::ConfChangeSingle { r#type: Some(pb::ConfChangeAddLearnerNode), node_id: Some(3) },
        ],
        ..Default::default()
    });

    // Make the Raft group commit the LeaveJoint entry.
    lead.apply_conf_change(&pb::ConfChangeV2::default());
    check_leader_transfer_state(lead, StateLeader, 1);
}

/// TestLeaderTransferBack verifies leadership can transfer back to self when last transfer is pending.
#[test]
fn test_leader_transfer_back() {
    let mut nt = network_led_by_1();

    nt.isolate(3);

    nt.send(msg(3, 1, pb::MsgTransferLeader));
    assert_eq!(3, nt.raft(1).lead_transferee);

    // Transfer leadership back to self.
    nt.send(msg(1, 1, pb::MsgTransferLeader));

    check_leader_transfer_state(nt.raft(1), StateLeader, 1);
}

/// TestLeaderTransferSecondTransferToAnotherNode verifies leader can transfer to another node
/// when last transfer is pending.
#[test]
fn test_leader_transfer_second_transfer_to_another_node() {
    let mut nt = network_led_by_1();

    nt.isolate(3);

    nt.send(msg(3, 1, pb::MsgTransferLeader));
    assert_eq!(3, nt.raft(1).lead_transferee);

    // Transfer leadership to another node.
    nt.send(msg(2, 1, pb::MsgTransferLeader));

    check_leader_transfer_state(nt.raft(1), StateFollower, 2);
}

/// TestLeaderTransferSecondTransferToSameNode verifies second transfer leader request
/// to the same node should not extend the timeout while the first one is pending.
#[test]
fn test_leader_transfer_second_transfer_to_same_node() {
    let mut nt = network_led_by_1();

    nt.isolate(3);

    nt.send(msg(3, 1, pb::MsgTransferLeader));
    let lead = nt.raft_mut(1);
    assert_eq!(3, lead.lead_transferee);

    for _ in 0..lead.heartbeat_timeout {
        lead.tick();
    }
    // Second transfer leadership request to the same node.
    nt.send(msg(3, 1, pb::MsgTransferLeader));

    let lead = nt.raft_mut(1);
    for _ in 0..lead.election_timeout - lead.heartbeat_timeout {
        lead.tick();
    }

    check_leader_transfer_state(lead, StateLeader, 1);
}

#[track_caller]
fn check_leader_transfer_state(r: &TestRaft, state: StateType, lead: u64) {
    assert_eq!(state, r.state);
    assert_eq!(lead, r.lead);
    assert_eq!(NONE, r.lead_transferee);
}

/// TestTransferNonMember verifies that when a MsgTimeoutNow arrives at
/// a node that has been removed from the group, nothing happens.
/// (previously, if the node also got votes, it would panic as it
/// transitioned to StateLeader)
#[test]
fn test_transfer_non_member() {
    let mut r = new_test_raft(1, 5, 1, new_test_memory_storage(&[with_peers(&[2, 3, 4])]));
    let _ = r.step(msg(2, 1, pb::MsgTimeoutNow));

    let _ = r.step(msg(2, 1, pb::MsgVoteResp));
    let _ = r.step(msg(3, 1, pb::MsgVoteResp));
    assert_eq!(StateFollower, r.state);
}

/// TestNodeWithSmallerTermCanCompleteElection tests the scenario where a node
/// that has been partitioned away (and fallen behind) rejoins the cluster at
/// about the same time the leader node gets partitioned away.
/// Previously the cluster would come to a standstill when run with PreVote
/// enabled.
#[test]
fn test_node_with_smaller_term_can_complete_election() {
    let mut n1 = follower_of_3(1);
    let mut n2 = follower_of_3(2);
    let mut n3 = follower_of_3(3);

    n1.pre_vote = true;
    n2.pre_vote = true;
    n3.pre_vote = true;

    // cause a network partition to isolate node 3
    let mut nt = new_network(vec![n1.into(), n2.into(), n3.into()]);
    nt.cut(1, 3);
    nt.cut(2, 3);

    nt.send(msg(1, 1, pb::MsgHup));

    assert_eq!(StateLeader, nt.raft(1).state);
    assert_eq!(StateFollower, nt.raft(2).state);

    nt.send(msg(3, 3, pb::MsgHup));
    assert_eq!(StatePreCandidate, nt.raft(3).state);

    nt.send(msg(2, 2, pb::MsgHup));

    // check whether the term values are expected
    assert_eq!(3, nt.raft(1).term);
    assert_eq!(3, nt.raft(2).term);
    assert_eq!(1, nt.raft(3).term);

    // check state
    assert_eq!(StateFollower, nt.raft(1).state);
    assert_eq!(StateLeader, nt.raft(2).state);
    assert_eq!(StatePreCandidate, nt.raft(3).state);

    nt.raft(3).logger.infof(format_args!("going to bring back peer 3 and kill peer 2"));
    // recover the network then immediately isolate b which is currently
    // the leader, this is to emulate the crash of b.
    nt.recover();
    nt.cut(2, 1);
    nt.cut(2, 3);

    // call for election
    nt.send(msg(3, 3, pb::MsgHup));
    nt.send(msg(1, 1, pb::MsgHup));

    // do we have a leader?
    assert!(nt.raft(1).state == StateLeader || nt.raft(3).state == StateLeader);
}

/// TestPreVoteWithSplitVote verifies that after split vote, cluster can complete
/// election in next round.
#[test]
fn test_pre_vote_with_split_vote() {
    let mut n1 = follower_of_3(1);
    let mut n2 = follower_of_3(2);
    let mut n3 = follower_of_3(3);

    n1.pre_vote = true;
    n2.pre_vote = true;
    n3.pre_vote = true;

    let mut nt = new_network(vec![n1.into(), n2.into(), n3.into()]);
    nt.send(msg(1, 1, pb::MsgHup));

    // simulate leader down. followers start split vote.
    nt.isolate(1);
    nt.send_all(vec![msg(2, 2, pb::MsgHup), msg(3, 3, pb::MsgHup)]);

    // check whether the term values are expected
    assert_eq!(3, nt.raft(2).term);
    assert_eq!(3, nt.raft(3).term);

    // check state
    assert_eq!(StateCandidate, nt.raft(2).state);
    assert_eq!(StateCandidate, nt.raft(3).state);

    // node 2 election timeout first
    nt.send(msg(2, 2, pb::MsgHup));

    // check whether the term values are expected
    assert_eq!(4, nt.raft(2).term);
    assert_eq!(4, nt.raft(3).term);

    // check state
    assert_eq!(StateLeader, nt.raft(2).state);
    assert_eq!(StateFollower, nt.raft(3).state);
}

/// TestPreVoteWithCheckQuorum ensures that after a node become pre-candidate,
/// it will checkQuorum correctly.
#[test]
fn test_pre_vote_with_check_quorum() {
    let mut n1 = follower_of_3(1);
    let mut n2 = follower_of_3(2);
    let mut n3 = follower_of_3(3);

    n1.pre_vote = true;
    n2.pre_vote = true;
    n3.pre_vote = true;

    n1.check_quorum = true;
    n2.check_quorum = true;
    n3.check_quorum = true;

    let mut nt = new_network(vec![n1.into(), n2.into(), n3.into()]);
    nt.send(msg(1, 1, pb::MsgHup));

    // isolate node 1. node 2 and node 3 have leader info
    nt.isolate(1);

    // check state
    assert_eq!(StateLeader, nt.raft(1).state);
    assert_eq!(StateFollower, nt.raft(2).state);
    assert_eq!(StateFollower, nt.raft(3).state);

    // node 2 will ignore node 3's PreVote
    nt.send(msg(3, 3, pb::MsgHup));
    nt.send(msg(2, 2, pb::MsgHup));

    // Do we have a leader?
    assert!(nt.raft(2).state == StateLeader || nt.raft(3).state == StateFollower);
}

/// TestLearnerCampaign verifies that a learner won't campaign even if it receives
/// a MsgHup or MsgTimeoutNow.
#[test]
fn test_learner_campaign() {
    let cc = pb::ConfChange { node_id: Some(2), r#type: Some(pb::ConfChangeAddLearnerNode), ..Default::default() };
    let mut n1 = new_test_raft(1, 10, 1, new_test_memory_storage(&[with_peers(&[1])]));
    n1.apply_conf_change(&cc.as_v2());
    let mut n2 = new_test_raft(2, 10, 1, new_test_memory_storage(&[with_peers(&[1])]));
    n2.apply_conf_change(&cc.as_v2());
    let mut nt = new_network(vec![n1.into(), n2.into()]);
    nt.send(msg(2, 2, pb::MsgHup));

    assert!(nt.raft(2).is_learner);

    assert_eq!(StateFollower, nt.raft(2).state);

    nt.send(msg(1, 1, pb::MsgHup));
    assert!(nt.raft(1).state == StateLeader && nt.raft(1).lead == 1);

    // NB: TransferLeader already checks that the recipient is not a learner, but
    // the check could have happened by the time the recipient becomes a learner,
    // in which case it will receive MsgTimeoutNow as in this test case and we
    // verify that it's ignored.
    nt.send(msg(1, 2, pb::MsgTimeoutNow));
    assert_eq!(StateFollower, nt.raft(2).state);
}

/// simulate rolling update a cluster for Pre-Vote. cluster has 3 nodes [n1, n2, n3].
/// n1 is leader with term 2
/// n2 is follower with term 2
/// n3 is partitioned, with term 4 and less log, state is candidate
#[track_caller]
fn new_pre_vote_migration_cluster() -> Network {
    let mut n1 = follower_of_3(1);
    let mut n2 = follower_of_3(2);
    let n3 = follower_of_3(3);

    n1.pre_vote = true;
    n2.pre_vote = true;
    // We intentionally do not enable PreVote for n3, this is done so in order
    // to simulate a rolling restart process where it's possible to have a mixed
    // version cluster with replicas with PreVote enabled, and replicas without.

    let mut nt = new_network(vec![n1.into(), n2.into(), n3.into()]);
    nt.send(msg(1, 1, pb::MsgHup));

    // Cause a network partition to isolate n3.
    nt.isolate(3);
    nt.send(prop(1, 1, b"some data"));
    nt.send(msg(3, 3, pb::MsgHup));
    nt.send(msg(3, 3, pb::MsgHup));

    // check state
    assert_eq!(StateLeader, nt.raft(1).state);
    assert_eq!(StateFollower, nt.raft(2).state);
    assert_eq!(StateCandidate, nt.raft(3).state);

    // check term
    assert_eq!(2, nt.raft(1).term);
    assert_eq!(2, nt.raft(2).term);
    assert_eq!(4, nt.raft(3).term);

    // Enable prevote on n3, then recover the network
    nt.raft_mut(3).pre_vote = true;
    nt.recover();

    nt
}

#[test]
fn test_pre_vote_migration_can_complete_election() {
    // n1 is leader with term 2
    // n2 is follower with term 2
    // n3 is pre-candidate with term 4, and less log
    let mut nt = new_pre_vote_migration_cluster();

    // simulate leader down
    nt.isolate(1);

    // Call for elections from both n2 and n3.
    nt.send(msg(3, 3, pb::MsgHup));
    nt.send(msg(2, 2, pb::MsgHup));

    // check state
    assert_eq!(StateFollower, nt.raft(2).state);
    assert_eq!(StatePreCandidate, nt.raft(3).state);

    nt.send(msg(3, 3, pb::MsgHup));
    nt.send(msg(2, 2, pb::MsgHup));

    // Do we have a leader?
    assert!(nt.raft(2).state == StateLeader || nt.raft(3).state == StateFollower);
}

#[test]
fn test_pre_vote_migration_with_free_stuck_pre_candidate() {
    // n1 is leader with term 2
    // n2 is follower with term 2
    // n3 is pre-candidate with term 4, and less log
    let mut nt = new_pre_vote_migration_cluster();

    nt.send(msg(3, 3, pb::MsgHup));

    assert_eq!(StateLeader, nt.raft(1).state);
    assert_eq!(StateFollower, nt.raft(2).state);
    assert_eq!(StatePreCandidate, nt.raft(3).state);

    // Pre-Vote again for safety
    nt.send(msg(3, 3, pb::MsgHup));

    assert_eq!(StateLeader, nt.raft(1).state);
    assert_eq!(StateFollower, nt.raft(2).state);
    assert_eq!(StatePreCandidate, nt.raft(3).state);

    let term = nt.raft(1).term;
    nt.send(pb::Message { term: Some(term), ..msg(1, 3, pb::MsgHeartbeat) });

    // Disrupt the leader so that the stuck peer is freed
    assert_eq!(StateFollower, nt.raft(1).state);
    assert_eq!(nt.raft(1).term, nt.raft(3).term);
}

/// Go's loop `for i := 0; i < r.randomizedElectionTimeout; i++ { r.tick() }`. It
/// reads the timeout again each time round, and a campaign draws a new one.
fn tick_randomized_election_timeout(r: &mut TestRaft) {
    let mut i = 0;
    while i < r.randomized_election_timeout {
        r.tick();
        i += 1;
    }
}

fn run_conf_change_check_before_campaign(v2: bool) {
    let mut nt = network_led_by_1();
    assert_eq!(StateLeader, nt.raft(1).state);

    // Begin to remove the third node.
    let cc = pb::ConfChange { r#type: Some(pb::ConfChangeRemoveNode), node_id: Some(2), ..Default::default() };
    let (cc_data, ty) =
        if v2 { (cc.as_v2().marshal(), pb::EntryConfChangeV2) } else { (cc.marshal(), pb::EntryConfChange) };
    nt.send(pb::Message {
        entries: vec![pb::Entry { r#type: Some(ty), ..data_entry(&cc_data) }],
        ..msg(1, 1, pb::MsgProp)
    });

    // Trigger campaign in node 2
    tick_randomized_election_timeout(nt.raft_mut(2));
    // It's still follower because committed conf change is not applied.
    assert_eq!(StateFollower, nt.raft(2).state);

    // Transfer leadership to peer 2.
    nt.send(msg(2, 1, pb::MsgTransferLeader));
    assert_eq!(StateLeader, nt.raft(1).state);
    // It's still follower because committed conf change is not applied.
    assert_eq!(StateFollower, nt.raft(2).state);

    // Abort transfer leader
    let n1 = nt.raft_mut(1);
    for _ in 0..n1.election_timeout {
        n1.tick();
    }

    // Advance apply
    let storage = nt.storage[&2].clone();
    next_ents(nt.raft_mut(2), &storage);

    // Transfer leadership to peer 2 again.
    nt.send(msg(2, 1, pb::MsgTransferLeader));
    assert_eq!(StateFollower, nt.raft(1).state);
    assert_eq!(StateLeader, nt.raft(2).state);

    let storage = nt.storage[&1].clone();
    let n1 = nt.raft_mut(1);
    next_ents(n1, &storage);
    // Trigger campaign in node 2
    tick_randomized_election_timeout(n1);
    assert_eq!(StateCandidate, n1.state);
}

/// TestConfChangeCheckBeforeCampaign tests if unapplied ConfChange is checked before campaign.
#[test]
fn test_conf_change_check_before_campaign() {
    run_conf_change_check_before_campaign(false);
}

/// TestConfChangeV2CheckBeforeCampaign tests if unapplied ConfChangeV2 is checked before campaign.
#[test]
fn test_conf_change_v2_check_before_campaign() {
    run_conf_change_check_before_campaign(true);
}

#[test]
fn test_fast_log_rejection() {
    struct Test {
        leader_log: Vec<pb::Entry>,   // Logs on the leader
        follower_log: Vec<pb::Entry>, // Logs on the follower
        follower_compact: u64,        // Index at which the follower log is compacted.
        reject_hint_term: u64,        // Expected term included in rejected MsgAppResp.
        reject_hint_index: u64,       // Expected index included in rejected MsgAppResp.
        next_append_term: u64,        // Expected term when leader appends after rejected.
        next_append_index: u64,       // Expected index when leader appends after rejected.
    }
    let tests = vec![
        // This case tests that leader can find the conflict index quickly.
        // Firstly leader appends (type=MsgApp,index=7,logTerm=4, entries=...);
        // After rejected leader appends (type=MsgApp,index=3,logTerm=2).
        Test {
            leader_log: index_terms(1, &[1, 2, 2, 4, 4, 4, 4]),
            follower_log: index_terms(1, &[1, 2, 2, 3, 3, 3, 3, 3, 3, 3, 3]),
            follower_compact: 0,
            reject_hint_term: 3,
            reject_hint_index: 7,
            next_append_term: 2,
            next_append_index: 3,
        },
        // This case tests that leader can find the conflict index quickly.
        // Firstly leader appends (type=MsgApp,index=8,logTerm=5, entries=...);
        // After rejected leader appends (type=MsgApp,index=4,logTerm=3).
        Test {
            leader_log: index_terms(1, &[1, 2, 2, 3, 4, 4, 4, 5]),
            follower_log: index_terms(1, &[1, 2, 2, 3, 3, 3, 3, 3, 3, 3, 3]),
            follower_compact: 0,
            reject_hint_term: 3,
            reject_hint_index: 8,
            next_append_term: 3,
            next_append_index: 4,
        },
        // This case tests that follower can find the conflict index quickly.
        // Firstly leader appends (type=MsgApp,index=4,logTerm=1, entries=...);
        // After rejected leader appends (type=MsgApp,index=1,logTerm=1).
        Test {
            leader_log: index_terms(1, &[1, 1, 1, 1]),
            follower_log: index_terms(1, &[1, 2, 2, 4]),
            follower_compact: 0,
            reject_hint_term: 1,
            reject_hint_index: 1,
            next_append_term: 1,
            next_append_index: 1,
        },
        // This case is similar to the previous case. However, this time, the
        // leader has a longer uncommitted log tail than the follower.
        // Firstly leader appends (type=MsgApp,index=6,logTerm=1, entries=...);
        // After rejected leader appends (type=MsgApp,index=1,logTerm=1).
        Test {
            leader_log: index_terms(1, &[1, 1, 1, 1, 1, 1]),
            follower_log: index_terms(1, &[1, 2, 2, 4]),
            follower_compact: 0,
            reject_hint_term: 1,
            reject_hint_index: 1,
            next_append_term: 1,
            next_append_index: 1,
        },
        // This case is similar to the previous case. However, this time, the
        // follower has a longer uncommitted log tail than the leader.
        // Firstly leader appends (type=MsgApp,index=4,logTerm=1, entries=...);
        // After rejected leader appends (type=MsgApp,index=1,logTerm=1).
        Test {
            leader_log: index_terms(1, &[1, 1, 1, 1]),
            follower_log: index_terms(1, &[1, 2, 2, 4, 4, 4]),
            follower_compact: 0,
            reject_hint_term: 1,
            reject_hint_index: 1,
            next_append_term: 1,
            next_append_index: 1,
        },
        // An normal case that there are no log conflicts.
        // Firstly leader appends (type=MsgApp,index=5,logTerm=5, entries=...);
        // After rejected leader appends (type=MsgApp,index=4,logTerm=4).
        Test {
            leader_log: index_terms(1, &[1, 1, 1, 4, 5]),
            follower_log: index_terms(1, &[1, 1, 1, 4]),
            follower_compact: 0,
            reject_hint_term: 4,
            reject_hint_index: 4,
            next_append_term: 4,
            next_append_index: 4,
        },
        // Test case from example comment in stepLeader (on leader).
        Test {
            leader_log: index_terms(1, &[2, 5, 5, 5, 5, 5, 5, 5, 5]),
            follower_log: index_terms(1, &[2, 4, 4, 4, 4, 4]),
            follower_compact: 0,
            reject_hint_term: 4,
            reject_hint_index: 6,
            next_append_term: 2,
            next_append_index: 1,
        },
        // Test case from example comment in handleAppendEntries (on follower).
        Test {
            leader_log: index_terms(1, &[2, 2, 2, 2, 2]),
            follower_log: index_terms(1, &[2, 4, 4, 4, 4, 4, 4, 4]),
            follower_compact: 0,
            reject_hint_term: 2,
            reject_hint_index: 1,
            next_append_term: 2,
            next_append_index: 1,
        },
        // A case when a stale MsgApp from leader arrives after the corresponding
        // log index got compacted.
        // A stale (type=MsgApp,index=3,logTerm=3,entries=[(term=3,index=4)]) is
        // delivered to a follower who has already compacted beyond log index 3. The
        // MsgAppResp rejection will return same index=3, with logTerm=0. The leader
        // will rollback by one entry, and send MsgApp with index=2,logTerm=1.
        Test {
            leader_log: index_terms(1, &[1, 1, 3]),
            follower_log: index_terms(1, &[1, 1, 3, 3, 3]),
            follower_compact: 5, // entries <= index 5 are compacted
            reject_hint_term: 0,
            reject_hint_index: 3,
            next_append_term: 1,
            next_append_index: 2,
        },
    ];

    for (i, test) in tests.into_iter().enumerate() {
        let s1 = new_test_memory_storage(&[with_peers(&[1, 2, 3])]);
        s1.ms().append(&test.leader_log).unwrap();
        let last = &test.leader_log[test.leader_log.len() - 1];
        let hs =
            pb::HardState { term: Some(last.get_term() - 1), commit: Some(last.get_index()), ..Default::default() };
        s1.ms().set_hard_state(Some(hs)).unwrap();
        let mut n1 = new_test_raft(1, 10, 1, s1);
        n1.become_candidate(); // bumps Term to last.GetTerm()
        n1.become_leader();

        let s2 = new_test_memory_storage(&[with_peers(&[1, 2, 3])]);
        s2.ms().append(&test.follower_log).unwrap();
        let hs = pb::HardState { term: Some(last.get_term()), vote: Some(1), commit: Some(0) };
        s2.ms().set_hard_state(Some(hs)).unwrap();
        let mut n2 = new_test_raft(2, 10, 1, s2.clone());
        if test.follower_compact != 0 {
            s2.ms().compact(test.follower_compact).unwrap();
            // NB: the state of n2 after this compaction isn't realistic because the
            // commit index is still at 0. We do this to exercise a "doesn't happen"
            // edge case behaviour, in case it still does happen in some other way.
        }

        assert_eq!(Ok(()), n2.step(msg(1, 2, pb::MsgHeartbeat)), "#{i}");
        let mut msgs = n2.read_messages();
        assert_eq!(1, msgs.len(), "#{i}: can't read 1 message from peer 2");
        assert_eq!(pb::MsgHeartbeatResp, msgs[0].get_type(), "#{i}");

        assert_eq!(Ok(()), n1.step(msgs.remove(0)), "#{i}");
        let mut msgs = n1.read_messages();
        assert_eq!(1, msgs.len(), "#{i}: can't read 1 message from peer 1");
        assert_eq!(pb::MsgApp, msgs[0].get_type(), "#{i}");

        assert_eq!(Ok(()), n2.step(msgs.remove(0)), "#{i}: peer 2 step append fail");
        let mut msgs = n2.read_messages();
        assert_eq!(1, msgs.len(), "#{i}: can't read 1 message from peer 2");
        assert_eq!(pb::MsgAppResp, msgs[0].get_type(), "#{i}");
        assert!(msgs[0].get_reject(), "#{i}: expected rejected append response from peer 2");
        assert_eq!(test.reject_hint_term, msgs[0].get_log_term(), "#{i}: hint log term mismatch");
        assert_eq!(test.reject_hint_index, msgs[0].get_reject_hint(), "#{i}: hint log index mismatch");

        assert_eq!(Ok(()), n1.step(msgs.remove(0)), "#{i}: peer 1 step append fail");
        let msgs = n1.read_messages();
        assert_eq!(test.next_append_term, msgs[0].get_log_term(), "#{i}");
        assert_eq!(test.next_append_index, msgs[0].get_index(), "#{i}");
    }
}

#[test]
fn test_log_replication_with_reordered_message() {
    let mut r1 = new_test_raft(1, 10, 1, new_test_memory_storage(&[with_peers(&[1, 2])]));
    r1.become_candidate();
    r1.become_leader();
    r1.read_messages();
    r1.trk.progress.get_mut(&2).unwrap().become_replicate();

    let mut r2 = new_test_raft(2, 10, 1, new_test_memory_storage(&[with_peers(&[1, 2])]));

    // r1 sends 2 MsgApp messages to r2.
    must_append_entry(&mut r1, vec![data_entry(b"somedata")]);
    r1.send_append(2);
    let req1 = expect_one_message(&mut r1);
    must_append_entry(&mut r1, vec![data_entry(b"somedata")]);
    r1.send_append(2);
    let req2 = expect_one_message(&mut r1);

    // r2 receives the second MsgApp first due to reordering.
    let _ = r2.step(req2);
    let resp2 = expect_one_message(&mut r2);
    // r2 rejects req2
    assert!(resp2.get_reject());
    assert_eq!(0, resp2.get_reject_hint());
    assert_eq!(2, resp2.get_index());

    // r2 handles the first MsgApp and responses to r1.
    // And r1 updates match index accordingly.
    let _ = r2.step(req1);
    let m = expect_one_message(&mut r2);
    assert!(!m.get_reject());
    assert_eq!(2, m.get_index());
    let _ = r1.step(m);
    let _ = expect_one_message(&mut r1);
    assert_eq!(2, r1.trk.progress[&2].match_);

    // r1 observes a transient network issue to r2, hence transits to probe state.
    let _ = r1.step(msg(2, 1, pb::MsgUnreachable));
    assert_eq!(tracker::StateType::StateProbe, r1.trk.progress[&2].state);

    // now r1 receives the delayed resp2.
    let _ = r1.step(resp2);
    let m = expect_one_message(&mut r1);
    // r1 shall re-send MsgApp from match index even if resp2's reject hint is less than matching index.
    assert_eq!(r1.trk.progress[&2].match_, m.get_index());
}

// The tests of raft_snap_test.go.

fn testing_snap() -> pb::Snapshot {
    pb::Snapshot {
        metadata: Some(pb::SnapshotMetadata {
            index: Some(11), // magic number
            term: Some(11),  // magic number
            conf_state: Some(pb::ConfState { voters: vec![1, 2], ..Default::default() }),
        }),
        ..Default::default()
    }
}

/// The start of each snapshot test: node 1 restores testingSnap and leads.
fn leader_from_testing_snap(storage: SharedStorage) -> TestRaft {
    let mut sm = new_test_raft(1, 10, 1, storage);
    sm.restore(testing_snap());

    sm.become_candidate();
    sm.become_leader();
    sm
}

#[test]
fn test_sending_snapshot_set_pending_snapshot() {
    let storage = new_test_memory_storage(&[with_peers(&[1])]);
    let mut sm = leader_from_testing_snap(storage);

    // force set the next of node 2, so that
    // node 2 needs a snapshot
    let next = sm.raft_log.first_index();
    sm.trk.progress.get_mut(&2).unwrap().next = next;

    let _ = sm.step(pb::Message { index: Some(next - 1), reject: Some(true), ..msg(2, 1, pb::MsgAppResp) });
    assert_eq!(11, sm.trk.progress[&2].pending_snapshot);
}

#[test]
fn test_pending_snapshot_pause_replication() {
    let storage = new_test_memory_storage(&[with_peers(&[1, 2])]);
    let mut sm = leader_from_testing_snap(storage);

    sm.trk.progress.get_mut(&2).unwrap().become_snapshot(11);

    let _ = sm.step(prop(1, 1, b"somedata"));
    let msgs = sm.read_messages();
    assert!(msgs.is_empty());
}

#[test]
fn test_snapshot_failure() {
    let storage = new_test_memory_storage(&[with_peers(&[1, 2])]);
    let mut sm = leader_from_testing_snap(storage);

    let pr = sm.trk.progress.get_mut(&2).unwrap();
    pr.next = 1;
    pr.become_snapshot(11);

    let _ = sm.step(pb::Message { reject: Some(true), ..msg(2, 1, pb::MsgSnapStatus) });
    assert_eq!(0, sm.trk.progress[&2].pending_snapshot);
    assert_eq!(1, sm.trk.progress[&2].next);
    assert!(sm.trk.progress[&2].msg_app_flow_paused);
}

#[test]
fn test_snapshot_succeed() {
    let storage = new_test_memory_storage(&[with_peers(&[1, 2])]);
    let mut sm = leader_from_testing_snap(storage);

    let pr = sm.trk.progress.get_mut(&2).unwrap();
    pr.next = 1;
    pr.become_snapshot(11);

    let _ = sm.step(pb::Message { reject: Some(false), ..msg(2, 1, pb::MsgSnapStatus) });
    assert_eq!(0, sm.trk.progress[&2].pending_snapshot);
    assert_eq!(12, sm.trk.progress[&2].next);
    assert!(sm.trk.progress[&2].msg_app_flow_paused);
}

#[test]
fn test_snapshot_abort() {
    let storage = new_test_memory_storage(&[with_peers(&[1, 2])]);
    let mut sm = leader_from_testing_snap(storage);

    let pr = sm.trk.progress.get_mut(&2).unwrap();
    pr.next = 1;
    pr.become_snapshot(11);

    // A successful msgAppResp that has a higher/equal index than the
    // pending snapshot should abort the pending snapshot.
    let _ = sm.step(pb::Message { index: Some(11), ..msg(2, 1, pb::MsgAppResp) });
    assert_eq!(0, sm.trk.progress[&2].pending_snapshot);
    // The follower entered StateReplicate and the leader send an append
    // and optimistically updated the progress (so we see 13 instead of 12).
    // There is something to append because the leader appended an empty entry
    // to the log at index 12 when it assumed leadership.
    assert_eq!(13, sm.trk.progress[&2].next);
    assert_eq!(1, sm.trk.progress[&2].inflights.count());
}

// The tests of raft_flow_control_test.go.

/// The start of each flow control test: node 1 leads the group of 1 and 2, and
/// holds node 2 in the replicate state.
fn leader_replicating_to_2() -> TestRaft {
    let mut r = new_test_raft(1, 5, 1, new_test_memory_storage(&[with_peers(&[1, 2])]));
    r.become_candidate();
    r.become_leader();

    // force the progress to be in replicate state
    r.trk.progress.get_mut(&2).unwrap().become_replicate();
    r
}

/// TestMsgAppFlowControlFull ensures:
/// 1. msgApp can fill the sending window until full
/// 2. when the window is full, no more msgApp can be sent.
#[test]
fn test_msg_app_flow_control_full() {
    let mut r = leader_replicating_to_2();
    // fill in the inflights window
    for i in 0..r.trk.max_inflight {
        let _ = r.step(prop(1, 1, b"somedata"));
        let ms = r.read_messages();
        assert_eq!(1, ms.len(), "#{i}");
        assert_eq!(pb::MsgApp, ms[0].get_type(), "#{i}");
    }

    // ensure 1
    assert!(r.trk.progress[&2].is_paused());

    // ensure 2
    for i in 0..10 {
        let _ = r.step(prop(1, 1, b"somedata"));
        let ms = r.read_messages();
        assert!(ms.is_empty(), "#{i}");
    }
}

/// TestMsgAppFlowControlMoveForward ensures msgAppResp can move
/// forward the sending window correctly:
/// 1. valid msgAppResp.index moves the windows to pass all smaller or equal index.
/// 2. out-of-dated msgAppResp has no effect on the sliding window.
#[test]
fn test_msg_app_flow_control_move_forward() {
    let mut r = leader_replicating_to_2();
    // fill in the inflights window
    for _ in 0..r.trk.max_inflight {
        let _ = r.step(prop(1, 1, b"somedata"));
        r.read_messages();
    }

    // 1 is noop, 2 is the first proposal we just sent.
    // so we start with 2.
    for tt in 2..r.trk.max_inflight {
        // move forward the window
        let _ = r.step(pb::Message { index: Some(tt), ..msg(2, 1, pb::MsgAppResp) });
        r.read_messages();

        // fill in the inflights window again
        let _ = r.step(prop(1, 1, b"somedata"));
        let ms = r.read_messages();
        assert_eq!(1, ms.len(), "#{tt}");
        assert_eq!(pb::MsgApp, ms[0].get_type(), "#{tt}");

        // ensure 1
        assert!(r.trk.progress[&2].is_paused(), "#{tt}");

        // ensure 2
        for i in 0..tt {
            let _ = r.step(pb::Message { index: Some(i), ..msg(2, 1, pb::MsgAppResp) });
            assert!(r.trk.progress[&2].is_paused(), "#{tt}.{i}");
        }
    }
}

/// TestMsgAppFlowControlRecvHeartbeat ensures a heartbeat response
/// frees one slot if the window is full.
#[test]
fn test_msg_app_flow_control_recv_heartbeat() {
    let mut r = leader_replicating_to_2();
    // fill in the inflights window
    for _ in 0..r.trk.max_inflight {
        let _ = r.step(prop(1, 1, b"somedata"));
        r.read_messages();
    }

    for tt in 1..5 {
        // recv tt msgHeartbeatResp and expect one free slot
        for i in 0..tt {
            assert!(r.trk.progress[&2].is_paused(), "#{tt}.{i}");
            // Unpauses the progress, sends an empty MsgApp, and pauses it again.
            let _ = r.step(msg(2, 1, pb::MsgHeartbeatResp));
            let ms = r.read_messages();
            assert_eq!(1, ms.len(), "#{tt}.{i}");
            assert_eq!(pb::MsgApp, ms[0].get_type(), "#{tt}.{i}");
            assert!(ms[0].entries.is_empty(), "#{tt}.{i}");
        }

        // No more appends are sent if there are no heartbeats.
        for i in 0..10 {
            assert!(r.trk.progress[&2].is_paused(), "#{tt}.{i}");
            let _ = r.step(prop(1, 1, b"somedata"));
            let ms = r.read_messages();
            assert!(ms.is_empty(), "#{tt}.{i}");
        }

        // clear all pending messages.
        let _ = r.step(msg(2, 1, pb::MsgHeartbeatResp));
        r.read_messages();
    }
}
