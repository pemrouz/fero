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

//! Port of a second part of `raft_test.go`: TestProposalByProxy to
//! TestReadOnlyOptionLease, in Go's order. The shared helpers are in `common.rs`.

extern crate std;

use super::common::StateMachine::{Nil, NopStepper};
use super::common::{
    data_entry, diffu, index_terms, ltoa, msg, new_network, new_test_learner_raft, new_test_memory_storage,
    new_test_raft, next_ents, prop, raft_logger, set_randomized_election_timeout, with_learners, with_peers, Network,
    SharedStorage, TestRaft,
};
use crate::log::new_log;
use crate::raft::StateType::{self, StateCandidate, StateFollower, StateLeader, StatePreCandidate};
use crate::raft::{ReadOnlyOption, StepFn, NONE};
use crate::raftpb as pb;
use crate::raftpb::ConfChangeI;
use crate::util::vote_resp_msg_type;
use alloc::vec;
use alloc::vec::Vec;
use core::panic::AssertUnwindSafe;
use std::panic::catch_unwind;

/// A message that names no receiver, as many of these tests hand to a raft.
fn msg_from(from: u64, r#type: pb::MessageType) -> pb::Message {
    pb::Message { from: Some(from), r#type: Some(r#type), ..Default::default() }
}

/// A raft of the group of the voters 1, 2 and 3.
fn voter_of_3(id: u64) -> TestRaft {
    new_test_raft(id, 10, 1, new_test_memory_storage(&[with_peers(&[1, 2, 3])]))
}

/// As `voter_of_3`, with checkQuorum on.
fn voter_of_3_with_check_quorum(id: u64) -> TestRaft {
    let mut r = voter_of_3(id);
    r.check_quorum = true;
    r
}

/// Ticks `r` for one election timeout: a loop that these Go tests repeat.
fn tick_election_timeout(r: &mut TestRaft) {
    for _ in 0..r.election_timeout {
        r.tick();
    }
}

/// Gives `r` a randomized timeout just past its election timeout, and ticks
/// it up to there. It does not campaign, and its lease on a leader is over.
fn let_lease_end(r: &mut TestRaft) {
    set_randomized_election_timeout(r, r.election_timeout + 1);
    tick_election_timeout(r);
}

#[test]
fn test_proposal_by_proxy() {
    let data = b"somedata";
    let tests = vec![new_network(vec![Nil, Nil, Nil]), new_network(vec![Nil, Nil, NopStepper])];

    for (j, mut tt) in tests.into_iter().enumerate() {
        // promote 0 the leader
        tt.send(msg(1, 1, pb::MsgHup));

        // propose via follower
        tt.send(prop(2, 2, b"somedata"));

        let ents = vec![
            pb::Entry::default(),
            pb::Entry { data: None, term: Some(1), index: Some(1), ..Default::default() },
            pb::Entry { term: Some(1), index: Some(2), ..data_entry(data) },
        ];
        let want_log = new_log(SharedStorage::with_ents(ents), raft_logger());
        let base = ltoa(&want_log);
        for (i, sm) in tt.rafts() {
            let l = ltoa(&sm.raft_log);
            assert_eq!("", diffu(&base, &l), "#{j}.{i}");
        }
        let sm = tt.raft(1);
        assert_eq!(1, sm.term, "#{j}");
    }
}

#[test]
fn test_commit() {
    let tests: Vec<(&[u64], Vec<pb::Entry>, u64, u64)> = vec![
        // matches, logs, smTerm, w

        // single
        (&[1], index_terms(1, &[1]), 1, 1),
        (&[1], index_terms(1, &[1]), 2, 0),
        (&[2], index_terms(1, &[1, 2]), 2, 2),
        (&[1], index_terms(1, &[2]), 2, 1),
        // odd
        (&[2, 1, 1], index_terms(1, &[1, 2]), 1, 1),
        (&[2, 1, 1], index_terms(1, &[1, 1]), 2, 0),
        (&[2, 1, 2], index_terms(1, &[1, 2]), 2, 2),
        (&[2, 1, 2], index_terms(1, &[1, 1]), 2, 0),
        // even
        (&[2, 1, 1, 1], index_terms(1, &[1, 2]), 1, 1),
        (&[2, 1, 1, 1], index_terms(1, &[1, 1]), 2, 0),
        (&[2, 1, 1, 2], index_terms(1, &[1, 2]), 1, 1),
        (&[2, 1, 1, 2], index_terms(1, &[1, 1]), 2, 0),
        (&[2, 1, 2, 2], index_terms(1, &[1, 2]), 2, 2),
        (&[2, 1, 2, 2], index_terms(1, &[1, 1]), 2, 0),
    ];

    for (i, (matches, logs, sm_term, w)) in tests.into_iter().enumerate() {
        let storage = new_test_memory_storage(&[with_peers(&[1])]);
        // Go drops the error here too.
        let _ = storage.ms().append(&logs);
        storage.ms().hard_state = Some(pb::HardState { term: Some(sm_term), ..Default::default() });

        let mut sm = new_test_raft(1, 10, 2, storage);
        for (id, &match_) in (1_u64..).zip(matches) {
            if id > 1 {
                let cc =
                    pb::ConfChange { r#type: Some(pb::ConfChangeAddNode), node_id: Some(id), ..Default::default() };
                sm.apply_conf_change(&cc.as_v2());
            }
            let pr = sm.trk.progress.get_mut(&id).unwrap();
            (pr.match_, pr.next) = (match_, match_ + 1);
        }
        sm.maybe_commit();
        assert_eq!(w, sm.raft_log.committed, "#{i}");
    }
}

// Only the measured share is a float; no raft state is.
#[allow(clippy::float_arithmetic, clippy::float_cmp)]
#[test]
fn test_past_election_timeout() {
    let tests = [
        // elapse, wprobability, round
        (5, 0.0, false),
        (10, 0.1, true),
        (13, 0.4, true),
        (15, 0.6, true),
        (18, 0.9, true),
        (20, 1.0, false),
    ];

    for (i, (elapse, wprobability, round)) in tests.into_iter().enumerate() {
        let mut sm = new_test_raft(1, 10, 1, new_test_memory_storage(&[with_peers(&[1])]));
        sm.election_elapsed = elapse;
        let mut c = 0_u32;
        for _ in 0..10000 {
            sm.reset_randomized_election_timeout();
            if sm.past_election_timeout() {
                c += 1;
            }
        }
        let mut got = f64::from(c) / 10000.0;
        if round {
            got = (got * 10.0 + 0.5).floor() / 10.0;
        }
        assert_eq!(wprobability, got, "#{i}");
    }
}

/// TestStepIgnoreOldTermMsg to ensure that the Step function ignores the message
/// from old term and does not pass it to the actual stepX function.
///
/// Go puts a fake function in `sm.step` and sees whether it is called. Here
/// `step` is an enum, so the real `step_follower` stands there. For a MsgApp it
/// would set the elapsed ticks to zero and make an answer.
#[test]
fn test_step_ignore_old_term_msg() {
    let mut sm = new_test_raft(1, 10, 1, new_test_memory_storage(&[with_peers(&[1])]));
    assert_eq!(StepFn::Follower, sm.step);
    sm.election_elapsed = 5;
    sm.term = 2;
    let _ = sm.step(pb::Message { r#type: Some(pb::MsgApp), term: Some(sm.term - 1), ..Default::default() });
    assert_eq!(5, sm.election_elapsed);
    assert!(sm.msgs.is_empty());
    assert!(sm.msgs_after_append.is_empty());
}

/// TestHandleMsgApp ensures:
///  1. Reply false if log doesn't contain an entry at prevLogIndex whose term matches prevLogTerm.
///  2. If an existing entry conflicts with a new one (same index but different terms),
///     delete the existing entry and all that follow it; append any new entries not already in the log.
///  3. If leaderCommit > commitIndex, set commitIndex = min(leaderCommit, index of last new entry).
#[test]
fn test_handle_msg_app() {
    let app = |term: u64, log_term: u64, index: u64, commit: u64, entries: Vec<pb::Entry>| pb::Message {
        r#type: Some(pb::MsgApp),
        term: Some(term),
        log_term: Some(log_term),
        index: Some(index),
        commit: Some(commit),
        entries,
        ..Default::default()
    };
    let tests = [
        // m, wIndex, wCommit, wReject

        // Ensure 1
        (app(2, 3, 2, 3, vec![]), 2, 0, true), // previous log mismatch
        (app(2, 3, 3, 3, vec![]), 2, 0, true), // previous log non-exist
        // Ensure 2
        (app(2, 1, 1, 1, vec![]), 2, 1, false),
        (app(2, 0, 0, 1, index_terms(1, &[2])), 1, 1, false),
        (app(2, 2, 2, 3, index_terms(3, &[2, 2])), 4, 3, false),
        (app(2, 2, 2, 4, index_terms(3, &[2])), 3, 3, false),
        (app(2, 1, 1, 4, index_terms(2, &[2])), 2, 2, false),
        // Ensure 3
        (app(1, 1, 1, 3, vec![]), 2, 1, false), // match entry 1, commit up to last new entry 1
        (app(1, 1, 1, 3, index_terms(2, &[2])), 2, 2, false), // match entry 1, commit up to last new entry 2
        (app(2, 2, 2, 3, vec![]), 2, 2, false), // match entry 2, commit up to last new entry 2
        (app(2, 2, 2, 4, vec![]), 2, 2, false), // commit up to log.last()
    ];

    for (i, (m, w_index, w_commit, w_reject)) in tests.into_iter().enumerate() {
        let storage = new_test_memory_storage(&[with_peers(&[1])]);
        storage.ms().append(&index_terms(1, &[1, 2])).unwrap();
        let mut sm = new_test_raft(1, 10, 1, storage);
        sm.become_follower(2, NONE);

        sm.handle_append_entries(m);
        assert_eq!(w_index, sm.raft_log.last_index(), "#{i}");
        assert_eq!(w_commit, sm.raft_log.committed, "#{i}");
        let m = sm.read_messages();
        assert_eq!(1, m.len(), "#{i}");
        assert_eq!(w_reject, m[0].get_reject(), "#{i}");
    }
}

/// TestHandleHeartbeat ensures that the follower commits to the commit in the message.
#[test]
fn test_handle_heartbeat() {
    let commit = 2;
    let heartbeat = |commit| pb::Message { term: Some(2), commit: Some(commit), ..msg(2, 1, pb::MsgHeartbeat) };
    let tests = [
        // m, wCommit
        (heartbeat(commit + 1), commit + 1),
        (heartbeat(commit - 1), commit), // do not decrease commit
    ];

    for (i, (m, w_commit)) in tests.into_iter().enumerate() {
        let storage = new_test_memory_storage(&[with_peers(&[1, 2])]);
        storage.ms().append(&index_terms(1, &[1, 2, 3])).unwrap();
        let mut sm = new_test_raft(1, 5, 1, storage);
        sm.become_follower(2, 2);
        sm.raft_log.commit_to(commit);
        sm.handle_heartbeat(m);
        assert_eq!(w_commit, sm.raft_log.committed, "#{i}");
        let m = sm.read_messages();
        assert_eq!(1, m.len(), "#{i}");
        assert_eq!(pb::MsgHeartbeatResp, m[0].get_type(), "#{i}");
    }
}

/// TestHandleHeartbeatResp ensures that we re-send log entries when we get a heartbeat response.
#[test]
fn test_handle_heartbeat_resp() {
    let storage = new_test_memory_storage(&[with_peers(&[1, 2])]);
    storage.ms().append(&index_terms(1, &[1, 2, 3])).unwrap();
    let mut sm = new_test_raft(1, 5, 1, storage);
    sm.become_candidate();
    sm.become_leader();
    sm.raft_log.commit_to(sm.raft_log.last_index());

    // A heartbeat response from a node that is behind; re-send MsgApp
    let _ = sm.step(msg_from(2, pb::MsgHeartbeatResp));
    let msgs = sm.read_messages();
    assert_eq!(1, msgs.len());
    assert_eq!(pb::MsgApp, msgs[0].get_type());

    // A second heartbeat response generates another MsgApp re-send
    let _ = sm.step(msg_from(2, pb::MsgHeartbeatResp));
    let msgs = sm.read_messages();
    assert_eq!(1, msgs.len());
    assert_eq!(pb::MsgApp, msgs[0].get_type());

    // Once we have an MsgAppResp, heartbeats no longer send MsgApp.
    let _ = sm.step(pb::Message {
        index: Some(msgs[0].get_index() + msgs[0].entries.len() as u64),
        ..msg_from(2, pb::MsgAppResp)
    });
    // Consume the message sent in response to MsgAppResp
    sm.read_messages();

    let _ = sm.step(msg_from(2, pb::MsgHeartbeatResp));
    let msgs = sm.read_messages();
    assert!(msgs.is_empty());
}

/// TestRaftFreesReadOnlyMem ensures raft will free read requests from
/// readOnly unconfirmedReads once they are confirmed.
/// related issue: https://github.com/etcd-io/etcd/issues/7571
#[test]
fn test_raft_frees_read_only_mem() {
    let mut sm = new_test_raft(1, 5, 1, new_test_memory_storage(&[with_peers(&[1, 2])]));
    sm.become_candidate();
    sm.become_leader();
    sm.raft_log.commit_to(sm.raft_log.last_index());

    let req_ctx = b"ctx";

    // leader starts linearizable read request.
    // more info: raft dissertation 6.4, step 2.
    let _ = sm.step(pb::Message { entries: vec![data_entry(req_ctx)], ..msg_from(2, pb::MsgReadIndex) });
    let msgs = sm.read_messages();
    assert_eq!(1, msgs.len());
    assert_eq!(pb::MsgHeartbeat, msgs[0].get_type());
    assert_eq!(1, sm.read_only.unconfirmed_reads.len());

    // heartbeat responses from majority of followers (1 in this case)
    // acknowledge the authority of the leader.
    // more info: raft dissertation 6.4, step 3.
    let _ = sm.step(pb::Message { context: msgs[0].context.clone(), ..msg_from(2, pb::MsgHeartbeatResp) });
    assert!(sm.read_only.unconfirmed_reads.is_empty());
}

/// TestMsgAppRespWaitReset verifies the resume behavior of a leader
/// MsgAppResp.
#[test]
fn test_msg_app_resp_wait_reset() {
    let s = new_test_memory_storage(&[with_peers(&[1, 2, 3])]);
    let mut sm = new_test_raft(1, 5, 1, s.clone());
    sm.become_candidate();
    sm.become_leader();

    // Run n1 which includes sending a message like the below
    // one to n2, but also appending to its own log.
    next_ents(&mut sm, &s);

    // Node 2 acks the first entry, making it committed.
    let _ = sm.step(pb::Message { index: Some(1), ..msg_from(2, pb::MsgAppResp) });
    assert_eq!(1, sm.raft_log.committed);

    // Also consume the MsgApp messages that update Commit on the followers.
    sm.read_messages();

    // A new command is now proposed on node 1.
    let _ = sm.step(pb::Message { entries: vec![pb::Entry::default()], ..msg_from(1, pb::MsgProp) });

    // The command is broadcast to all nodes not in the wait state.
    // Node 2 left the wait state due to its MsgAppResp, but node 3 is still waiting.
    let msgs = sm.read_messages();
    assert_eq!(1, msgs.len());
    assert_eq!(pb::MsgApp, msgs[0].get_type());
    assert_eq!(2, msgs[0].get_to());
    assert_eq!(1, msgs[0].entries.len());
    assert_eq!(2, msgs[0].entries[0].get_index());

    // Now Node 3 acks the first entry. This releases the wait and entry 2 is sent.
    let _ = sm.step(pb::Message { index: Some(1), ..msg_from(3, pb::MsgAppResp) });
    let msgs = sm.read_messages();
    assert_eq!(1, msgs.len());
    assert_eq!(pb::MsgApp, msgs[0].get_type());
    assert_eq!(3, msgs[0].get_to());
    assert_eq!(1, msgs[0].entries.len());
    assert_eq!(2, msgs[0].entries[0].get_index());
}

#[test]
fn test_recv_msg_vote() {
    run_recv_msg_vote(pb::MsgVote);
}

#[test]
fn test_recv_msg_pre_vote() {
    run_recv_msg_vote(pb::MsgPreVote);
}

fn run_recv_msg_vote(msg_type: pb::MessageType) {
    let tests = [
        // state, index, logTerm, voteFor, wreject
        (StateFollower, 0, 0, NONE, true),
        (StateFollower, 0, 1, NONE, true),
        (StateFollower, 0, 2, NONE, true),
        (StateFollower, 0, 3, NONE, false),
        (StateFollower, 1, 0, NONE, true),
        (StateFollower, 1, 1, NONE, true),
        (StateFollower, 1, 2, NONE, true),
        (StateFollower, 1, 3, NONE, false),
        (StateFollower, 2, 0, NONE, true),
        (StateFollower, 2, 1, NONE, true),
        (StateFollower, 2, 2, NONE, false),
        (StateFollower, 2, 3, NONE, false),
        (StateFollower, 3, 0, NONE, true),
        (StateFollower, 3, 1, NONE, true),
        (StateFollower, 3, 2, NONE, false),
        (StateFollower, 3, 3, NONE, false),
        (StateFollower, 3, 2, 2, false),
        (StateFollower, 3, 2, 1, true),
        (StateLeader, 3, 3, 1, true),
        (StatePreCandidate, 3, 3, 1, true),
        (StateCandidate, 3, 3, 1, true),
    ];

    for (i, (state, index, log_term, vote_for, wreject)) in tests.into_iter().enumerate() {
        let mut sm = new_test_raft(1, 10, 1, new_test_memory_storage(&[with_peers(&[1])]));
        sm.state = state;
        sm.step = match state {
            StateFollower => StepFn::Follower,
            StateCandidate | StatePreCandidate => StepFn::Candidate,
            StateLeader => StepFn::Leader,
        };
        sm.vote = vote_for;
        sm.raft_log = new_log(SharedStorage::with_ents(index_terms(0, &[0, 2, 2])), raft_logger());

        // raft.Term is greater than or equal to raft.raftLog.lastTerm. In this
        // test we're only testing MsgVote responses when the campaigning node
        // has a different raft log compared to the recipient node.
        // Additionally we're verifying behaviour when the recipient node has
        // already given out its vote for its current term. We're not testing
        // what the recipient node does when receiving a message with a
        // different term number, so we simply initialize both term numbers to
        // be the same.
        let term = sm.raft_log.last_entry_id().term.max(log_term);
        sm.term = term;
        let _ = sm.step(pb::Message {
            term: Some(term),
            index: Some(index),
            log_term: Some(log_term),
            ..msg_from(2, msg_type)
        });

        let msgs = sm.read_messages();
        assert_eq!(1, msgs.len(), "#{i}");
        assert_eq!(vote_resp_msg_type(msg_type), msgs[0].get_type(), "#{i}");
        assert_eq!(wreject, msgs[0].get_reject(), "#{i}");
    }
}

#[test]
fn test_state_transition() {
    let tests: [(StateType, StateType, bool, u64, u64); 16] = [
        // from, to, wallow, wterm, wlead
        (StateFollower, StateFollower, true, 1, NONE),
        (StateFollower, StatePreCandidate, true, 0, NONE),
        (StateFollower, StateCandidate, true, 1, NONE),
        (StateFollower, StateLeader, false, 0, NONE),
        (StatePreCandidate, StateFollower, true, 0, NONE),
        (StatePreCandidate, StatePreCandidate, true, 0, NONE),
        (StatePreCandidate, StateCandidate, true, 1, NONE),
        (StatePreCandidate, StateLeader, true, 0, 1),
        (StateCandidate, StateFollower, true, 0, NONE),
        (StateCandidate, StatePreCandidate, true, 0, NONE),
        (StateCandidate, StateCandidate, true, 1, NONE),
        (StateCandidate, StateLeader, true, 0, 1),
        (StateLeader, StateFollower, true, 1, NONE),
        (StateLeader, StatePreCandidate, false, 0, NONE),
        (StateLeader, StateCandidate, false, 1, NONE),
        (StateLeader, StateLeader, true, 0, 1),
    ];

    for (i, (from, to, wallow, wterm, wlead)) in tests.into_iter().enumerate() {
        let mut sm = new_test_raft(1, 10, 1, new_test_memory_storage(&[with_peers(&[1])]));
        sm.state = from;

        let moved = catch_unwind(AssertUnwindSafe(|| match to {
            StateFollower => sm.become_follower(wterm, wlead),
            StatePreCandidate => sm.become_pre_candidate(),
            StateCandidate => sm.become_candidate(),
            StateLeader => sm.become_leader(),
        }));
        if moved.is_err() {
            assert!(!wallow, "#{i}");
            continue;
        }

        assert_eq!(wterm, sm.term, "#{i}");
        assert_eq!(wlead, sm.lead, "#{i}");
    }
}

#[test]
fn test_all_server_stepdown() {
    let tests = [
        // state, wstate, wterm, windex
        (StateFollower, StateFollower, 3, 0),
        (StatePreCandidate, StateFollower, 3, 0),
        (StateCandidate, StateFollower, 3, 0),
        (StateLeader, StateFollower, 3, 1),
    ];

    let tmsg_types = [pb::MsgVote, pb::MsgApp];
    let tterm = 3;

    for (i, (state, wstate, wterm, windex)) in tests.into_iter().enumerate() {
        let mut sm = voter_of_3(1);
        match state {
            StateFollower => sm.become_follower(1, NONE),
            StatePreCandidate => sm.become_pre_candidate(),
            StateCandidate => sm.become_candidate(),
            StateLeader => {
                sm.become_candidate();
                sm.become_leader();
            }
        }

        for (j, msg_type) in tmsg_types.into_iter().enumerate() {
            let _ = sm.step(pb::Message { term: Some(tterm), log_term: Some(tterm), ..msg_from(2, msg_type) });

            assert_eq!(wstate, sm.state, "#{i}.{j}");
            assert_eq!(wterm, sm.term, "#{i}.{j}");
            assert_eq!(windex, sm.raft_log.last_index(), "#{i}.{j}");
            assert_eq!(windex, sm.raft_log.all_entries().len() as u64, "#{i}.{j}");

            let wlead = if msg_type == pb::MsgVote { NONE } else { 2 };
            assert_eq!(wlead, sm.lead, "#{i}.{j}");
        }
    }
}

#[test]
fn test_candidate_reset_term_msg_heartbeat() {
    run_candidate_reset_term(pb::MsgHeartbeat);
}

#[test]
fn test_candidate_reset_term_msg_app() {
    run_candidate_reset_term(pb::MsgApp);
}

/// testCandidateResetTerm tests when a candidate receives a
/// MsgHeartbeat or MsgApp from leader, "Step" resets the term
/// with leader's and reverts back to follower.
fn run_candidate_reset_term(mt: pb::MessageType) {
    let a = voter_of_3(1);
    let b = voter_of_3(2);
    let c = voter_of_3(3);

    let mut nt = new_network(vec![a.into(), b.into(), c.into()]);

    nt.send(msg(1, 1, pb::MsgHup));

    assert_eq!(StateLeader, nt.raft(1).state);
    assert_eq!(StateFollower, nt.raft(2).state);
    assert_eq!(StateFollower, nt.raft(3).state);

    // isolate 3 and increase term in rest
    nt.isolate(3);

    nt.send(msg(2, 2, pb::MsgHup));
    nt.send(msg(1, 1, pb::MsgHup));

    assert_eq!(StateLeader, nt.raft(1).state);
    assert_eq!(StateFollower, nt.raft(2).state);

    // trigger campaign in isolated c
    let c = nt.raft_mut(3);
    c.reset_randomized_election_timeout();
    for _ in 0..c.randomized_election_timeout {
        c.tick();
    }
    c.advance_messages_after_append();

    assert_eq!(StateCandidate, c.state);

    nt.recover();

    // leader sends to isolated candidate
    // and expects candidate to revert to follower
    nt.send(pb::Message { term: Some(nt.raft(1).term), ..msg(1, 3, mt) });

    assert_eq!(StateFollower, nt.raft(3).state);
    // follower c term is reset with leader's
    assert_eq!(nt.raft(1).term, nt.raft(3).term);
}

// The following three tests exercise the behavior of a (pre-)candidate when its
// own self-vote is delivered back to itself after the peer has already learned
// that it has lost the election. The self-vote should be ignored in these cases.

#[test]
fn test_candidate_self_vote_after_lost_election() {
    run_candidate_self_vote_after_lost_election(false);
}

#[test]
fn test_candidate_self_vote_after_lost_election_pre_vote() {
    run_candidate_self_vote_after_lost_election(true);
}

fn run_candidate_self_vote_after_lost_election(pre_vote: bool) {
    let mut sm = new_test_raft(1, 5, 1, new_test_memory_storage(&[with_peers(&[1, 2, 3])]));
    sm.pre_vote = pre_vote;

    // n1 calls an election.
    let _ = sm.step(msg(1, 1, pb::MsgHup));
    let steps = sm.take_messages_after_append();

    // n1 hears that n2 already won the election before it has had a
    // change to sync its vote to disk and account for its self-vote.
    // Becomes a follower.
    let _ = sm.step(pb::Message { term: Some(sm.term), ..msg(2, 1, pb::MsgHeartbeat) });
    assert_eq!(StateFollower, sm.state);

    // n1 remains a follower even after its self-vote is delivered.
    let _ = sm.step_or_send(steps);
    assert_eq!(StateFollower, sm.state);

    // Its self-vote does not make its way to its ProgressTracker.
    let (granted, _, _) = sm.trk.tally_votes();
    assert_eq!(0, granted);
}

#[test]
fn test_candidate_delivers_pre_candidate_self_vote_after_becoming_candidate() {
    let mut sm = new_test_raft(1, 5, 1, new_test_memory_storage(&[with_peers(&[1, 2, 3])]));
    sm.pre_vote = true;

    // n1 calls an election.
    let _ = sm.step(msg(1, 1, pb::MsgHup));
    assert_eq!(StatePreCandidate, sm.state);
    let steps = sm.take_messages_after_append();

    // n1 receives pre-candidate votes from both other peers before
    // voting for itself. n1 becomes a candidate.
    // NB: pre-vote messages carry the local term + 1.
    let _ = sm.step(pb::Message { term: Some(sm.term + 1), ..msg(2, 1, pb::MsgPreVoteResp) });
    let _ = sm.step(pb::Message { term: Some(sm.term + 1), ..msg(3, 1, pb::MsgPreVoteResp) });
    assert_eq!(StateCandidate, sm.state);

    // n1 remains a candidate even after its delayed pre-vote self-vote is
    // delivered.
    let _ = sm.step_or_send(steps);
    assert_eq!(StateCandidate, sm.state);

    let steps = sm.take_messages_after_append();

    // Its pre-vote self-vote does not make its way to its ProgressTracker.
    let (granted, _, _) = sm.trk.tally_votes();
    assert_eq!(0, granted);

    // A single vote from n2 does not move n1 to the leader.
    let _ = sm.step(pb::Message { term: Some(sm.term), ..msg(2, 1, pb::MsgVoteResp) });
    assert_eq!(StateCandidate, sm.state);

    // n1 becomes the leader once its self-vote is received because now
    // quorum is reached.
    let _ = sm.step_or_send(steps);
    assert_eq!(StateLeader, sm.state);
}

#[test]
fn test_leader_msg_app_self_ack_after_term_change() {
    let mut sm = new_test_raft(1, 5, 1, new_test_memory_storage(&[with_peers(&[1, 2, 3])]));
    sm.become_candidate();
    sm.become_leader();

    // n1 proposes a write.
    let _ = sm.step(prop(1, 1, b"somedata"));
    let steps = sm.take_messages_after_append();

    // n1 hears that n2 is the new leader.
    let _ = sm.step(pb::Message { term: Some(sm.term + 1), ..msg(2, 1, pb::MsgHeartbeat) });
    assert_eq!(StateFollower, sm.state);

    // n1 advances, ignoring its earlier self-ack of its MsgApp. The
    // corresponding MsgAppResp is ignored because it carries an earlier term.
    let _ = sm.step_or_send(steps);
    assert_eq!(StateFollower, sm.state);
}

#[test]
fn test_leader_stepdown_when_quorum_active() {
    let mut sm = new_test_raft(1, 5, 1, new_test_memory_storage(&[with_peers(&[1, 2, 3])]));

    sm.check_quorum = true;

    sm.become_candidate();
    sm.become_leader();

    for _ in 0..sm.election_timeout + 1 {
        let _ = sm.step(pb::Message { term: Some(sm.term), ..msg_from(2, pb::MsgHeartbeatResp) });
        sm.tick();
    }

    assert_eq!(StateLeader, sm.state);
}

#[test]
fn test_leader_stepdown_when_quorum_lost() {
    let mut sm = new_test_raft(1, 5, 1, new_test_memory_storage(&[with_peers(&[1, 2, 3])]));

    sm.check_quorum = true;

    sm.become_candidate();
    sm.become_leader();

    for _ in 0..sm.election_timeout + 1 {
        sm.tick();
    }

    assert_eq!(StateFollower, sm.state);
}

#[test]
fn test_leader_superseding_with_check_quorum() {
    let a = voter_of_3_with_check_quorum(1);
    let b = voter_of_3_with_check_quorum(2);
    let c = voter_of_3_with_check_quorum(3);

    let mut nt = new_network(vec![a.into(), b.into(), c.into()]);
    let_lease_end(nt.raft_mut(2));
    nt.send(msg(1, 1, pb::MsgHup));

    assert_eq!(StateLeader, nt.raft(1).state);
    assert_eq!(StateFollower, nt.raft(3).state);

    nt.send(msg(3, 3, pb::MsgHup));

    // Peer b rejected c's vote since its electionElapsed had not reached to electionTimeout
    assert_eq!(StateCandidate, nt.raft(3).state);

    // Letting b's electionElapsed reach to electionTimeout
    tick_election_timeout(nt.raft_mut(2));
    nt.send(msg(3, 3, pb::MsgHup));

    assert_eq!(StateLeader, nt.raft(3).state);
}

#[test]
fn test_leader_election_with_check_quorum() {
    let a = voter_of_3_with_check_quorum(1);
    let b = voter_of_3_with_check_quorum(2);
    let c = voter_of_3_with_check_quorum(3);

    let mut nt = new_network(vec![a.into(), b.into(), c.into()]);
    let set_timeouts = |nt: &mut Network| {
        let a = nt.raft_mut(1);
        set_randomized_election_timeout(a, a.election_timeout + 1);
        let b = nt.raft_mut(2);
        set_randomized_election_timeout(b, b.election_timeout + 2);
    };
    set_timeouts(&mut nt);

    // Immediately after creation, votes are cast regardless of the
    // election timeout.
    nt.send(msg(1, 1, pb::MsgHup));

    assert_eq!(StateLeader, nt.raft(1).state);
    assert_eq!(StateFollower, nt.raft(3).state);

    // need to reset randomizedElectionTimeout larger than electionTimeout again,
    // because the value might be reset to electionTimeout since the last state changes
    set_timeouts(&mut nt);
    tick_election_timeout(nt.raft_mut(1));
    tick_election_timeout(nt.raft_mut(2));
    nt.send(msg(3, 3, pb::MsgHup));

    assert_eq!(StateFollower, nt.raft(1).state);
    assert_eq!(StateLeader, nt.raft(3).state);
}

/// TestFreeStuckCandidateWithCheckQuorum ensures that a candidate with a higher term
/// can disrupt the leader even if the leader still "officially" holds the lease, The
/// leader is expected to step down and adopt the candidate's term
#[test]
fn test_free_stuck_candidate_with_check_quorum() {
    let a = voter_of_3_with_check_quorum(1);
    let b = voter_of_3_with_check_quorum(2);
    let c = voter_of_3_with_check_quorum(3);

    let mut nt = new_network(vec![a.into(), b.into(), c.into()]);
    let_lease_end(nt.raft_mut(2));
    nt.send(msg(1, 1, pb::MsgHup));

    nt.isolate(1);
    nt.send(msg(3, 3, pb::MsgHup));

    assert_eq!(StateFollower, nt.raft(2).state);
    assert_eq!(StateCandidate, nt.raft(3).state);
    assert_eq!(nt.raft(2).term + 1, nt.raft(3).term);

    // Vote again for safety
    nt.send(msg(3, 3, pb::MsgHup));

    assert_eq!(StateFollower, nt.raft(2).state);
    assert_eq!(StateCandidate, nt.raft(3).state);
    assert_eq!(nt.raft(2).term + 2, nt.raft(3).term);

    nt.recover();
    nt.send(pb::Message { term: Some(nt.raft(1).term), ..msg(1, 3, pb::MsgHeartbeat) });

    // Disrupt the leader so that the stuck peer is freed
    assert_eq!(StateFollower, nt.raft(1).state);
    assert_eq!(nt.raft(1).term, nt.raft(3).term);

    // Vote again, should become leader this time
    nt.send(msg(3, 3, pb::MsgHup));

    assert_eq!(StateLeader, nt.raft(3).state);
}

#[test]
fn test_non_promotable_voter_with_check_quorum() {
    let mut a = new_test_raft(1, 10, 1, new_test_memory_storage(&[with_peers(&[1, 2])]));
    let mut b = new_test_raft(2, 10, 1, new_test_memory_storage(&[with_peers(&[1])]));

    a.check_quorum = true;
    b.check_quorum = true;

    let mut nt = new_network(vec![a.into(), b.into()]);
    let b = nt.raft_mut(2);
    set_randomized_election_timeout(b, b.election_timeout + 1);
    // Need to remove 2 again to make it a non-promotable node since newNetwork overwritten some internal states
    let cc = pb::ConfChange { r#type: Some(pb::ConfChangeRemoveNode), node_id: Some(2), ..Default::default() };
    b.apply_conf_change(&cc.as_v2());

    assert!(!b.promotable());

    tick_election_timeout(b);
    nt.send(msg(1, 1, pb::MsgHup));

    assert_eq!(StateLeader, nt.raft(1).state);
    assert_eq!(StateFollower, nt.raft(2).state);
    assert_eq!(1, nt.raft(2).lead);
}

/// The states of the peers 1, 2 and 3.
fn states_of_3(nt: &Network) -> [StateType; 3] {
    [1, 2, 3].map(|id| nt.raft(id).state)
}

/// The terms of the peers 1, 2 and 3.
fn terms_of_3(nt: &Network) -> [u64; 3] {
    [1, 2, 3].map(|id| nt.raft(id).term)
}

/// TestDisruptiveFollower tests isolated follower,
/// with slow network incoming from leader, election times out
/// to become a candidate with an increased term. Then, the
/// candiate's response to late leader heartbeat forces the leader
/// to step down.
#[test]
fn test_disruptive_follower() {
    let mut n1 = voter_of_3_with_check_quorum(1);
    let mut n2 = voter_of_3_with_check_quorum(2);
    let mut n3 = voter_of_3_with_check_quorum(3);

    n1.become_follower(1, NONE);
    n2.become_follower(1, NONE);
    n3.become_follower(1, NONE);

    let mut nt = new_network(vec![n1.into(), n2.into(), n3.into()]);

    nt.send(msg(1, 1, pb::MsgHup));

    // check state
    assert_eq!([StateLeader, StateFollower, StateFollower], states_of_3(&nt));

    // etcd server "advanceTicksForElection" on restart;
    // this is to expedite campaign trigger when given larger
    // election timeouts (e.g. multi-datacenter deploy)
    // Or leader messages are being delayed while ticks elapse
    let n3 = nt.raft_mut(3);
    set_randomized_election_timeout(n3, n3.election_timeout + 2);
    for _ in 0..n3.randomized_election_timeout - 1 {
        n3.tick();
    }

    // ideally, before last election tick elapses,
    // the follower n3 receives "pb.MsgApp" or "pb.MsgHeartbeat"
    // from leader n1, and then resets its "electionElapsed"
    // however, last tick may elapse before receiving any
    // messages from leader, thus triggering campaign
    n3.tick();

    // n1 is still leader yet
    // while its heartbeat to candidate n3 is being delayed

    // check state
    assert_eq!([StateLeader, StateFollower, StateCandidate], states_of_3(&nt));

    // check term
    assert_eq!([2, 2, 3], terms_of_3(&nt));

    // while outgoing vote requests are still queued in n3,
    // leader heartbeat finally arrives at candidate n3
    // however, due to delayed network from leader, leader
    // heartbeat was sent with lower term than candidate's
    nt.send(pb::Message { term: Some(nt.raft(1).term), ..msg(1, 3, pb::MsgHeartbeat) });

    // then candidate n3 responds with "pb.MsgAppResp" of higher term
    // and leader steps down from a message with higher term
    // this is to disrupt the current leader, so that candidate
    // with higher term can be freed with following election

    // check state
    assert_eq!([StateFollower, StateFollower, StateCandidate], states_of_3(&nt));

    // check term
    assert_eq!([3, 2, 3], terms_of_3(&nt));
}

/// TestDisruptiveFollowerPreVote tests isolated follower,
/// with slow network incoming from leader, election times out
/// to become a pre-candidate with less log than current leader.
/// Then pre-vote phase prevents this isolated node from forcing
/// current leader to step down, thus less disruptions.
#[test]
fn test_disruptive_follower_pre_vote() {
    let mut n1 = voter_of_3_with_check_quorum(1);
    let mut n2 = voter_of_3_with_check_quorum(2);
    let mut n3 = voter_of_3_with_check_quorum(3);

    n1.become_follower(1, NONE);
    n2.become_follower(1, NONE);
    n3.become_follower(1, NONE);

    let mut nt = new_network(vec![n1.into(), n2.into(), n3.into()]);

    nt.send(msg(1, 1, pb::MsgHup));

    // check state
    assert_eq!([StateLeader, StateFollower, StateFollower], states_of_3(&nt));

    nt.isolate(3);
    nt.send(prop(1, 1, b"somedata"));
    nt.send(prop(1, 1, b"somedata"));
    nt.send(prop(1, 1, b"somedata"));
    for id in [1, 2, 3] {
        nt.raft_mut(id).pre_vote = true;
    }
    nt.recover();
    nt.send(msg(3, 3, pb::MsgHup));

    // check state
    assert_eq!([StateLeader, StateFollower, StatePreCandidate], states_of_3(&nt));

    // check term
    assert_eq!([2, 2, 2], terms_of_3(&nt));

    // delayed leader heartbeat does not force current leader to step down
    nt.send(pb::Message { term: Some(nt.raft(1).term), ..msg(1, 3, pb::MsgHeartbeat) });
    assert_eq!(StateLeader, nt.raft(1).state);
}

/// The loop that Go's read only tests repeat. A row holds the peer that asks
/// (Go's `sm`), proposals, wri and wctx. With `leader_storage`, each proposal
/// is appended on the leader, whose storage it is.
fn check_reads(nt: &mut Network, tests: &[(u64, u64, u64, &[u8])], leader_storage: Option<&SharedStorage>) {
    for (i, &(id, proposals, wri, wctx)) in tests.iter().enumerate() {
        for _ in 0..proposals {
            nt.send(pb::Message { entries: vec![pb::Entry::default()], ..msg(1, 1, pb::MsgProp) });
            if let Some(s) = leader_storage {
                next_ents(nt.raft_mut(1), s); // append the entries on the leader
            }
        }

        nt.send(pb::Message { entries: vec![data_entry(wctx)], ..msg(id, id, pb::MsgReadIndex) });

        let r = nt.raft_mut(id);
        assert!(!r.read_states.is_empty(), "#{i}");
        let rs = &r.read_states[0];
        assert_eq!(wri, rs.index, "#{i}");
        assert_eq!(wctx, rs.request_ctx, "#{i}");
        r.read_states.clear();
    }
}

#[test]
fn test_read_only_option_safe() {
    let a = voter_of_3(1);
    let b = voter_of_3(2);
    let c = voter_of_3(3);

    let mut nt = new_network(vec![a.into(), b.into(), c.into()]);
    let_lease_end(nt.raft_mut(2));
    nt.send(msg(1, 1, pb::MsgHup));

    assert_eq!(StateLeader, nt.raft(1).state);

    let tests: [(u64, u64, u64, &[u8]); 6] = [
        (1, 10, 11, b"ctx1"),
        (2, 10, 21, b"ctx2"),
        (3, 10, 31, b"ctx3"),
        (1, 10, 41, b"ctx4"),
        (2, 10, 51, b"ctx5"),
        (3, 10, 61, b"ctx6"),
    ];
    check_reads(&mut nt, &tests, None);
}

#[test]
fn test_read_only_with_learner() {
    let s = new_test_memory_storage(&[with_peers(&[1]), with_learners(&[2])]);
    let a = new_test_learner_raft(1, 10, 1, s.clone());
    let b = new_test_learner_raft(2, 10, 1, new_test_memory_storage(&[with_peers(&[1]), with_learners(&[2])]));

    let mut nt = new_network(vec![a.into(), b.into()]);
    let_lease_end(nt.raft_mut(2));
    nt.send(msg(1, 1, pb::MsgHup));

    assert_eq!(StateLeader, nt.raft(1).state);

    let tests: [(u64, u64, u64, &[u8]); 4] =
        [(1, 10, 11, b"ctx1"), (2, 10, 21, b"ctx2"), (1, 10, 31, b"ctx3"), (2, 10, 41, b"ctx4")];
    check_reads(&mut nt, &tests, Some(&s));
}

#[test]
fn test_read_only_option_lease() {
    let mut a = voter_of_3_with_check_quorum(1);
    let mut b = voter_of_3_with_check_quorum(2);
    let mut c = voter_of_3_with_check_quorum(3);
    a.read_only.option = ReadOnlyOption::ReadOnlyLeaseBased;
    b.read_only.option = ReadOnlyOption::ReadOnlyLeaseBased;
    c.read_only.option = ReadOnlyOption::ReadOnlyLeaseBased;

    let mut nt = new_network(vec![a.into(), b.into(), c.into()]);
    let_lease_end(nt.raft_mut(2));
    nt.send(msg(1, 1, pb::MsgHup));

    assert_eq!(StateLeader, nt.raft(1).state);

    let tests: [(u64, u64, u64, &[u8]); 6] = [
        (1, 10, 11, b"ctx1"),
        (2, 10, 21, b"ctx2"),
        (3, 10, 31, b"ctx3"),
        (1, 10, 41, b"ctx4"),
        (2, 10, 51, b"ctx5"),
        (3, 10, 61, b"ctx6"),
    ];
    check_reads(&mut nt, &tests, None);
}
