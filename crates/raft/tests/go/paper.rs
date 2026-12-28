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

//! Port of `raft_paper_test.go`, in Go's order. `commitNoopEntry` and
//! `acceptAndReply` are in `common.rs`.
//!
//! This file contains tests which verify that the scenarios described
//! in the raft paper (https://raft.github.io/raft.pdf) are
//! handled by the raft implementation correctly. Each test focuses on
//! several sentences written in the paper. This could help us to prevent
//! most implementation bugs.
//!
//! Each test is composed of three parts: init, test and check.
//! Init part uses simple and understandable way to simulate the init state.
//! Test part uses Step function to generate the scenario. Check part checks
//! outgoing messages and state.
//!
//! Go sets the global logger to `discardLogger` in some tests. There is no
//! global logger here, and a test's config drops every line already.

use super::common::StateMachine::NopStepper;
use super::common::{
    accept_and_reply, assert_equal_messages, commit_noop_entry, data_entry, diffu, ids_by_size, index_terms, ltoa, msg,
    must_append_entry, new_network, new_test_memory_storage, new_test_raft, prop, require_equal_entries, with_peers,
    TestRaft,
};
use crate::num::len64;
use crate::raft::StateType::{self, StateCandidate, StateFollower, StateLeader, StatePreCandidate};
use crate::raft::NONE;
use crate::raftpb as pb;
use alloc::collections::BTreeSet;
use alloc::vec;
use alloc::vec::Vec;

/// Go's `sort.Sort(messageSlice(msgs))`.
fn sort_messages(msgs: &mut [pb::Message]) {
    msgs.sort_by_key(|m| (m.get_to(), m.get_type(), m.get_from()));
}

/// Go's `pb.Entry{Index: index, Term: term, Data: data}`.
fn entry(index: u64, term: u64, data: &[u8]) -> pb::Entry {
    pb::Entry { index: Some(index), term: Some(term), ..data_entry(data) }
}

/// A raft of three peers, as most tests here start with.
fn raft_of_three() -> TestRaft {
    new_test_raft(1, 10, 1, new_test_memory_storage(&[with_peers(&[1, 2, 3])]))
}

#[test]
fn test_follower_update_term_from_message() {
    check_update_term_from_message(StateFollower);
}
#[test]
fn test_candidate_update_term_from_message() {
    check_update_term_from_message(StateCandidate);
}
#[test]
fn test_leader_update_term_from_message() {
    check_update_term_from_message(StateLeader);
}

/// testUpdateTermFromMessage tests that if one server’s current term is
/// smaller than the other’s, then it updates its current term to the larger
/// value. If a candidate or leader discovers that its term is out of date,
/// it immediately reverts to follower state.
/// Reference: section 5.1
fn check_update_term_from_message(state: StateType) {
    let mut r = raft_of_three();
    match state {
        StateFollower => r.become_follower(1, 2),
        StateCandidate => r.become_candidate(),
        StateLeader => {
            r.become_candidate();
            r.become_leader();
        }
        StatePreCandidate => {}
    }

    let _ = r.step(pb::Message { r#type: Some(pb::MsgApp), term: Some(2), ..Default::default() });

    assert_eq!(2, r.term);
    assert_eq!(StateFollower, r.state);
}

/// TestRejectStaleTermMessage tests that if a server receives a request with
/// a stale term number, it rejects the request.
/// Our implementation ignores the request instead.
/// Reference: section 5.1
#[test]
fn test_reject_stale_term_message() {
    let mut r = raft_of_three();
    r.load_state(&pb::HardState { term: Some(2), ..Default::default() });
    // Go swaps `r.step` for a function that notes the call. The step here is
    // an enum and cannot be swapped. A follower's step takes the sender of a
    // MsgApp as its leader, starts its election clock again and answers, so
    // the test looks for these marks.
    r.lead = 3;
    r.election_elapsed = 5;

    let _ = r.step(pb::Message { r#type: Some(pb::MsgApp), term: Some(r.term - 1), ..Default::default() });

    assert_eq!((3, 5), (r.lead, r.election_elapsed));
    assert!(r.msgs.is_empty() && r.msgs_after_append.is_empty());
}

/// TestStartAsFollower tests that when servers start up, they begin as followers.
/// Reference: section 5.2
#[test]
fn test_start_as_follower() {
    let r = raft_of_three();
    assert_eq!(StateFollower, r.state);
}

/// TestLeaderBcastBeat tests that if the leader receives a heartbeat tick,
/// it will send a MsgHeartbeat with m.Index = 0, m.LogTerm=0 and empty entries
/// as heartbeat to all followers.
/// Reference: section 5.2
#[test]
fn test_leader_bcast_beat() {
    // heartbeat interval
    let hi = 1;
    let mut r = new_test_raft(1, 10, hi, new_test_memory_storage(&[with_peers(&[1, 2, 3])]));
    r.become_candidate();
    r.become_leader();
    for i in 0..10 {
        must_append_entry(&mut r, vec![pb::Entry { index: Some(i + 1), ..Default::default() }]);
    }

    for _ in 0..hi {
        r.tick();
    }

    let mut msgs = r.read_messages();
    sort_messages(&mut msgs);
    let beat = |to| pb::Message { term: Some(1), commit: Some(0), ..msg(1, to, pb::MsgHeartbeat) };
    assert_eq!(vec![beat(2), beat(3)], msgs);
}

#[test]
fn test_follower_start_election() {
    check_nonleader_start_election(StateFollower);
}
#[test]
fn test_candidate_start_new_election() {
    check_nonleader_start_election(StateCandidate);
}

/// testNonleaderStartElection tests that if a follower receives no communication
/// over election timeout, it begins an election to choose a new leader. It
/// increments its current term and transitions to candidate state. It then
/// votes for itself and issues RequestVote RPCs in parallel to each of the
/// other servers in the cluster.
/// Reference: section 5.2
/// Also if a candidate fails to obtain a majority, it will time out and
/// start a new election by incrementing its term and initiating another
/// round of RequestVote RPCs.
/// Reference: section 5.2
fn check_nonleader_start_election(state: StateType) {
    // election timeout
    let et = 10;
    let mut r = new_test_raft(1, et, 1, new_test_memory_storage(&[with_peers(&[1, 2, 3])]));
    match state {
        StateFollower => r.become_follower(1, 2),
        StateCandidate => r.become_candidate(),
        StateLeader | StatePreCandidate => {}
    }

    for _ in 1..2 * et {
        r.tick();
    }
    r.advance_messages_after_append();

    assert_eq!(2, r.term);
    assert_eq!(StateCandidate, r.state);
    assert_eq!(Some(&true), r.trk.votes.get(&r.id));

    let mut msgs = r.read_messages();
    sort_messages(&mut msgs);
    let vote = |to| pb::Message { term: Some(2), index: Some(0), log_term: Some(0), ..msg(1, to, pb::MsgVote) };
    assert_eq!(vec![vote(2), vote(3)], msgs);
}

/// TestLeaderElectionInOneRoundRPC tests all cases that may happen in
/// leader election during one round of RequestVote RPC:
/// a) it wins the election
/// b) it loses the election
/// c) it is unclear about the result
/// Reference: section 5.2
#[test]
fn test_leader_election_in_one_round_rpc() {
    // size, votes, state
    type Case = (u64, &'static [(u64, bool)], StateType);
    let tests: Vec<Case> = vec![
        // win the election when receiving votes from a majority of the servers
        (1, &[], StateLeader),
        (3, &[(2, true), (3, true)], StateLeader),
        (3, &[(2, true)], StateLeader),
        (5, &[(2, true), (3, true), (4, true), (5, true)], StateLeader),
        (5, &[(2, true), (3, true), (4, true)], StateLeader),
        (5, &[(2, true), (3, true)], StateLeader),
        // return to follower state if it receives vote denial from a majority
        (3, &[(2, false), (3, false)], StateFollower),
        (5, &[(2, false), (3, false), (4, false), (5, false)], StateFollower),
        (5, &[(2, true), (3, false), (4, false), (5, false)], StateFollower),
        // stay in candidate if it does not obtain the majority
        (3, &[], StateCandidate),
        (5, &[(2, true)], StateCandidate),
        (5, &[(2, false), (3, false)], StateCandidate),
        (5, &[], StateCandidate),
    ];
    for (i, (size, votes, state)) in tests.into_iter().enumerate() {
        let mut r = new_test_raft(1, 10, 1, new_test_memory_storage(&[with_peers(&ids_by_size(size))]));

        let _ = r.step(msg(1, 1, pb::MsgHup));
        r.advance_messages_after_append();
        for &(id, vote) in votes {
            let _ = r.step(pb::Message { term: Some(r.term), reject: Some(!vote), ..msg(id, 1, pb::MsgVoteResp) });
        }

        assert_eq!(state, r.state, "#{i}");
        assert_eq!(1, r.term, "#{i}");
    }
}

/// TestFollowerVote tests that each follower will vote for at most one
/// candidate in a given term, on a first-come-first-served basis.
/// Reference: section 5.2
#[test]
fn test_follower_vote() {
    let tests = [
        // vote, nvote, wreject
        (NONE, 2, false),
        (NONE, 3, false),
        (2, 2, false),
        (3, 3, false),
        (2, 3, true),
        (3, 2, true),
    ];
    for (i, (vote, nvote, wreject)) in tests.into_iter().enumerate() {
        let mut r = raft_of_three();
        r.load_state(&pb::HardState { term: Some(1), vote: Some(vote), ..Default::default() });

        let _ = r.step(pb::Message { term: Some(1), ..msg(nvote, 1, pb::MsgVote) });

        let mut expected = pb::Message { term: Some(1), ..msg(1, nvote, pb::MsgVoteResp) };
        if wreject {
            expected.reject = Some(true);
        }
        assert_eq!(vec![expected], r.msgs_after_append, "#{i}");
    }
}

/// TestCandidateFallback tests that while waiting for votes,
/// if a candidate receives an AppendEntries RPC from another server claiming
/// to be leader whose term is at least as large as the candidate's current term,
/// it recognizes the leader as legitimate and returns to follower state.
/// Reference: section 5.2
#[test]
fn test_candidate_fallback() {
    let tests = [
        pb::Message { term: Some(1), ..msg(2, 1, pb::MsgApp) },
        pb::Message { term: Some(2), ..msg(2, 1, pb::MsgApp) },
    ];
    for (i, tt) in tests.into_iter().enumerate() {
        let mut r = raft_of_three();
        let _ = r.step(msg(1, 1, pb::MsgHup));
        assert_eq!(StateCandidate, r.state, "#{i}");

        let term = tt.get_term();
        let _ = r.step(tt);

        assert_eq!(StateFollower, r.state, "#{i}");
        assert_eq!(term, r.term, "#{i}");
    }
}

#[test]
fn test_follower_election_timeout_randomized() {
    check_nonleader_election_timeout_randomized(StateFollower);
}
#[test]
fn test_candidate_election_timeout_randomized() {
    check_nonleader_election_timeout_randomized(StateCandidate);
}

/// testNonleaderElectionTimeoutRandomized tests that election timeout for
/// follower or candidate is randomized.
/// Reference: section 5.2
fn check_nonleader_election_timeout_randomized(state: StateType) {
    let et = 10;
    let mut r = new_test_raft(1, et, 1, new_test_memory_storage(&[with_peers(&[1, 2, 3])]));
    let mut timeouts = BTreeSet::new();
    for _ in 0..50 * et {
        match state {
            StateFollower => r.become_follower(r.term + 1, 2),
            StateCandidate => r.become_candidate(),
            StateLeader | StatePreCandidate => {}
        }

        let mut time = 0;
        while r.read_messages().is_empty() {
            r.tick();
            time += 1;
        }
        timeouts.insert(time);
    }

    for d in et..2 * et {
        assert!(timeouts.contains(&d), "timeout in {d} ticks should happen");
    }
}

#[test]
fn test_followers_election_timeout_nonconflict() {
    check_nonleaders_election_timeout_nonconflict(StateFollower);
}
#[test]
fn test_candidates_election_timeout_nonconflict() {
    check_nonleaders_election_timeout_nonconflict(StateCandidate);
}

/// testNonleadersElectionTimeoutNonconflict tests that in most cases only a
/// single server(follower or candidate) will time out, which reduces the
/// likelihood of split vote in the new election.
/// Reference: section 5.2
fn check_nonleaders_election_timeout_nonconflict(state: StateType) {
    let et = 10;
    let ids = ids_by_size(5);
    let mut rs: Vec<_> =
        ids.iter().map(|&id| new_test_raft(id, et, 1, new_test_memory_storage(&[with_peers(&ids)]))).collect();
    let mut conflicts = 0;
    for _ in 0..1000 {
        for r in &mut rs {
            match state {
                StateFollower => r.become_follower(r.term + 1, NONE),
                StateCandidate => r.become_candidate(),
                StateLeader | StatePreCandidate => {}
            }
        }

        let mut timeout_num = 0;
        while timeout_num == 0 {
            for r in &mut rs {
                r.tick();
                if !r.read_messages().is_empty() {
                    timeout_num += 1;
                }
            }
        }
        // several rafts time out at the same tick
        if timeout_num > 1 {
            conflicts += 1;
        }
    }

    // Go: at most 0.3 of the 1000 rounds.
    assert!(conflicts <= 300, "{conflicts} conflicts in 1000 rounds");
}

/// TestLeaderStartReplication tests that when receiving client proposals,
/// the leader appends the proposal to its log as a new entry, then issues
/// AppendEntries RPCs in parallel to each of the other servers to replicate
/// the entry. Also, when sending an AppendEntries RPC, the leader includes
/// the index and term of the entry in its log that immediately precedes
/// the new entries.
/// Also, it writes the new entry into stable storage.
/// Reference: section 5.3
#[test]
fn test_leader_start_replication() {
    let s = new_test_memory_storage(&[with_peers(&[1, 2, 3])]);
    let mut r = new_test_raft(1, 10, 1, s.clone());
    r.become_candidate();
    r.become_leader();
    commit_noop_entry(&mut r, &s);
    let li = r.raft_log.last_index();

    let _ = r.step(prop(1, 1, b"some data"));

    assert_eq!(li + 1, r.raft_log.last_index());
    assert_eq!(li, r.raft_log.committed);
    let mut msgs = r.read_messages();
    sort_messages(&mut msgs);
    let wents = vec![entry(li + 1, 1, b"some data")];
    let app = |to| pb::Message {
        term: Some(1),
        index: Some(li),
        log_term: Some(1),
        entries: wents.clone(),
        commit: Some(li),
        ..msg(1, to, pb::MsgApp)
    };
    assert_equal_messages(&[app(2), app(3)], &msgs);
    require_equal_entries(&wents, r.raft_log.next_unstable_ents());
}

/// TestLeaderCommitEntry tests that when the entry has been safely replicated,
/// the leader gives out the applied entries, which can be applied to its state
/// machine.
/// Also, the leader keeps track of the highest index it knows to be committed,
/// and it includes that index in future AppendEntries RPCs so that the other
/// servers eventually find out.
/// Reference: section 5.3
#[test]
fn test_leader_commit_entry() {
    let s = new_test_memory_storage(&[with_peers(&[1, 2, 3])]);
    let mut r = new_test_raft(1, 10, 1, s.clone());
    r.become_candidate();
    r.become_leader();
    commit_noop_entry(&mut r, &s);
    let li = r.raft_log.last_index();
    let _ = r.step(prop(1, 1, b"some data"));

    for m in r.read_messages() {
        let _ = r.step(accept_and_reply(&m));
    }

    assert_eq!(li + 1, r.raft_log.committed);
    require_equal_entries(&[entry(li + 1, 1, b"some data")], &r.raft_log.next_committed_ents(true));
    let mut msgs = r.read_messages();
    sort_messages(&mut msgs);
    for (to, m) in (2..).zip(&msgs) {
        assert_eq!(to, m.get_to());
        assert_eq!(pb::MsgApp, m.get_type());
        assert_eq!(li + 1, m.get_commit());
    }
}

/// TestLeaderAcknowledgeCommit tests that a log entry is committed once the
/// leader that created the entry has replicated it on a majority of the servers.
/// Reference: section 5.3
#[test]
fn test_leader_acknowledge_commit() {
    // size, nonLeaderAcceptors, wack
    let tests: Vec<(u64, &[u64], bool)> = vec![
        (1, &[], true),
        (3, &[], false),
        (3, &[2], true),
        (3, &[2, 3], true),
        (5, &[], false),
        (5, &[2], false),
        (5, &[2, 3], true),
        (5, &[2, 3, 4], true),
        (5, &[2, 3, 4, 5], true),
    ];
    for (i, (size, non_leader_acceptors, wack)) in tests.into_iter().enumerate() {
        let s = new_test_memory_storage(&[with_peers(&ids_by_size(size))]);
        let mut r = new_test_raft(1, 10, 1, s.clone());
        r.become_candidate();
        r.become_leader();
        commit_noop_entry(&mut r, &s);
        let li = r.raft_log.last_index();
        let _ = r.step(prop(1, 1, b"some data"));
        r.advance_messages_after_append();
        for m in r.msgs.clone() {
            if non_leader_acceptors.contains(&m.get_to()) {
                let _ = r.step(accept_and_reply(&m));
            }
        }

        assert_eq!(wack, r.raft_log.committed > li, "#{i}");
    }
}

/// TestLeaderCommitPrecedingEntries tests that when leader commits a log entry,
/// it also commits all preceding entries in the leader’s log, including
/// entries created by previous leaders.
/// Also, it applies the entry to its local state machine (in log order).
/// Reference: section 5.3
#[test]
fn test_leader_commit_preceding_entries() {
    let tests = [vec![], index_terms(1, &[2]), index_terms(1, &[1, 2]), index_terms(1, &[1])];
    for (i, tt) in tests.into_iter().enumerate() {
        let storage = new_test_memory_storage(&[with_peers(&[1, 2, 3])]);
        storage.ms().append(&tt).unwrap();
        let mut r = new_test_raft(1, 10, 1, storage);
        r.load_state(&pb::HardState { term: Some(2), ..Default::default() });
        r.become_candidate();
        r.become_leader();
        let _ = r.step(prop(1, 1, b"some data"));

        for m in r.read_messages() {
            let _ = r.step(accept_and_reply(&m));
        }

        let li = len64(&tt);
        let mut wents = tt;
        wents.extend(index_terms(li + 1, &[3]));
        wents.push(entry(li + 2, 3, b"some data"));
        assert_eq!(wents, r.raft_log.next_committed_ents(true), "#{i}");
    }
}

/// TestFollowerCommitEntry tests that once a follower learns that a log entry
/// is committed, it applies the entry to its local state machine (in log order).
/// Reference: section 5.3
#[test]
fn test_follower_commit_entry() {
    let tests = [
        // ents, commit
        (vec![entry(1, 1, b"some data")], 1),
        (vec![entry(1, 1, b"some data"), entry(2, 1, b"some data2")], 2),
        (vec![entry(1, 1, b"some data2"), entry(2, 1, b"some data")], 2),
        (vec![entry(1, 1, b"some data"), entry(2, 1, b"some data2")], 1),
    ];
    for (i, (ents, commit)) in tests.into_iter().enumerate() {
        let mut r = raft_of_three();
        r.become_follower(1, 2);

        let _ =
            r.step(pb::Message { term: Some(1), entries: ents.clone(), commit: Some(commit), ..msg(2, 1, pb::MsgApp) });

        assert_eq!(commit, r.raft_log.committed, "#{i}");
        let wents: Vec<_> = ents.into_iter().filter(|e| e.get_index() <= commit).collect();
        assert_eq!(wents, r.raft_log.next_committed_ents(true), "#{i}");
    }
}

/// TestFollowerCheckMsgApp tests that if the follower does not find an
/// entry in its log with the same index and term as the one in AppendEntries RPC,
/// then it refuses the new entries. Otherwise it replies that it accepts the
/// append entries.
/// Reference: section 5.3
#[test]
fn test_follower_check_msg_app() {
    let ents = index_terms(1, &[1, 2]);
    let (term0, index0) = (ents[0].get_term(), ents[0].get_index());
    let (term1, index1) = (ents[1].get_term(), ents[1].get_index());
    let tests = [
        // term, index, windex, wreject, wrejectHint, wlogterm

        // match with committed entries
        (0, 0, 1, false, 0, 0),
        (term0, index0, 1, false, 0, 0),
        // match with uncommitted entries
        (term1, index1, 2, false, 0, 0),
        // unmatch with existing entry
        (term0, index1, index1, true, 1, 1),
        // unexisting entry
        (term1 + 1, index1 + 1, index1 + 1, true, 2, 2),
    ];
    for (i, (term, index, windex, wreject, wreject_hint, wlogterm)) in tests.into_iter().enumerate() {
        let storage = new_test_memory_storage(&[with_peers(&[1, 2, 3])]);
        storage.ms().append(&ents).unwrap();
        let mut r = new_test_raft(1, 10, 1, storage);
        r.load_state(&pb::HardState { commit: Some(1), ..Default::default() });
        r.become_follower(2, 2);

        let _ =
            r.step(pb::Message { term: Some(2), log_term: Some(term), index: Some(index), ..msg(2, 1, pb::MsgApp) });

        let mut expected = pb::Message { term: Some(2), index: Some(windex), ..msg(1, 2, pb::MsgAppResp) };
        if wreject {
            expected.reject = Some(true);
            expected.reject_hint = Some(wreject_hint);
            expected.log_term = Some(wlogterm);
        }
        assert_eq!(vec![expected], r.read_messages(), "#{i}");
    }
}

/// TestFollowerAppendEntries tests that when AppendEntries RPC is valid,
/// the follower will delete the existing conflict entry and all that follow it,
/// and append any new entries not already in the log.
/// Also, it writes the new entry into stable storage.
/// Reference: section 5.3
#[test]
fn test_follower_append_entries() {
    let tests = [
        // index, term, ents, wents, wunstable
        (2, 2, index_terms(3, &[3]), index_terms(1, &[1, 2, 3]), index_terms(3, &[3])),
        (1, 1, index_terms(2, &[3, 4]), index_terms(1, &[1, 3, 4]), index_terms(2, &[3, 4])),
        (0, 0, index_terms(1, &[1]), index_terms(1, &[1, 2]), vec![]),
        (0, 0, index_terms(1, &[3]), index_terms(1, &[3]), index_terms(1, &[3])),
    ];
    for (i, (index, term, ents, wents, wunstable)) in tests.into_iter().enumerate() {
        let storage = new_test_memory_storage(&[with_peers(&[1, 2, 3])]);
        storage.ms().append(&index_terms(1, &[1, 2])).unwrap();
        let mut r = new_test_raft(1, 10, 1, storage);
        r.become_follower(2, 2);

        let _ = r.step(pb::Message {
            term: Some(2),
            log_term: Some(term),
            index: Some(index),
            entries: ents,
            ..msg(2, 1, pb::MsgApp)
        });

        assert_eq!(wents, r.raft_log.all_entries(), "#{i}");
        assert_eq!(wunstable, r.raft_log.next_unstable_ents(), "#{i}");
    }
}

/// TestLeaderSyncFollowerLog tests that the leader could bring a follower's log
/// into consistency with its own.
/// Reference: section 5.3, figure 7
#[test]
fn test_leader_sync_follower_log() {
    let ents = index_terms(0, &[0, 1, 1, 1, 4, 4, 5, 5, 6, 6, 6]);
    let term = 8;
    let tests = [
        index_terms(0, &[0, 1, 1, 1, 4, 4, 5, 5, 6, 6]),
        index_terms(0, &[0, 1, 1, 1, 4, 4]),
        index_terms(0, &[0, 1, 1, 1, 4, 4, 5, 5, 6, 6, 6, 6]),
        index_terms(0, &[0, 1, 1, 1, 4, 4, 5, 5, 6, 6, 6, 7, 7]),
        index_terms(0, &[0, 1, 1, 1, 4, 4, 4, 4]),
        index_terms(0, &[0, 1, 1, 1, 2, 2, 2, 3, 3, 3, 3, 3]),
    ];
    for (i, tt) in tests.into_iter().enumerate() {
        let lead_storage = new_test_memory_storage(&[with_peers(&[1, 2, 3])]);
        lead_storage.ms().append(&ents).unwrap();
        let mut lead = new_test_raft(1, 10, 1, lead_storage);
        let last_index = lead.raft_log.last_index();
        lead.load_state(&pb::HardState { commit: Some(last_index), term: Some(term), ..Default::default() });
        let follower_storage = new_test_memory_storage(&[with_peers(&[1, 2, 3])]);
        follower_storage.ms().append(&tt).unwrap();
        let mut follower = new_test_raft(2, 10, 1, follower_storage);
        follower.load_state(&pb::HardState { term: Some(term - 1), ..Default::default() });
        // It is necessary to have a three-node cluster.
        // The second may have more up-to-date log than the first one, so the
        // first node needs the vote from the third node to become the leader.
        let mut n = new_network(vec![lead.into(), follower.into(), NopStepper]);
        n.send(msg(1, 1, pb::MsgHup));
        // The election occurs in the term after the one we loaded with
        // lead.loadState above.
        n.send(pb::Message { term: Some(term + 1), ..msg(3, 1, pb::MsgVoteResp) });

        n.send(pb::Message { entries: vec![pb::Entry::default()], ..msg(1, 1, pb::MsgProp) });

        assert_eq!("", diffu(&ltoa(&n.raft(1).raft_log), &ltoa(&n.raft(2).raft_log)), "#{i}");
    }
}

/// TestVoteRequest tests that the vote request includes information about the candidate’s log
/// and are sent to all of the other nodes.
/// Reference: section 5.4.1
#[test]
fn test_vote_request() {
    let tests = [
        // ents, wterm
        (index_terms(1, &[1]), 2),
        (index_terms(1, &[1, 2]), 3),
    ];
    for (j, (ents, wterm)) in tests.into_iter().enumerate() {
        let mut r = raft_of_three();
        let _ = r.step(pb::Message {
            term: Some(wterm - 1),
            log_term: Some(0),
            index: Some(0),
            entries: ents.clone(),
            ..msg(2, 1, pb::MsgApp)
        });
        r.read_messages();

        for _ in 1..r.election_timeout * 2 {
            r.tick_election();
        }

        let mut msgs = r.read_messages();
        sort_messages(&mut msgs);
        assert_eq!(2, msgs.len(), "#{j}");
        let last = &ents[ents.len() - 1];
        for (to, m) in (2..).zip(&msgs) {
            assert_eq!(pb::MsgVote, m.get_type(), "#{j}, to {to}");
            assert_eq!(to, m.get_to(), "#{j}, to {to}");
            assert_eq!(wterm, m.get_term(), "#{j}, to {to}");

            assert_eq!(last.get_index(), m.get_index(), "#{j}, to {to}");
            assert_eq!(last.get_term(), m.get_log_term(), "#{j}, to {to}");
        }
    }
}

/// TestVoter tests the voter denies its vote if its own log is more up-to-date
/// than that of the candidate.
/// Reference: section 5.4.1
#[test]
fn test_voter() {
    let tests = [
        // ents, logterm, index, wreject

        // same logterm
        (index_terms(1, &[1]), 1, 1, false),
        (index_terms(1, &[1]), 1, 2, false),
        (index_terms(1, &[1, 1]), 1, 1, true),
        // candidate higher logterm
        (index_terms(1, &[1]), 2, 1, false),
        (index_terms(1, &[1]), 2, 2, false),
        (index_terms(1, &[1, 1]), 2, 1, false),
        // voter higher logterm
        (index_terms(1, &[2]), 1, 1, true),
        (index_terms(1, &[2]), 1, 2, true),
        (index_terms(1, &[2, 2]), 1, 1, true),
        (index_terms(1, &[1, 1]), 1, 1, true),
    ];
    for (i, (ents, logterm, index, wreject)) in tests.into_iter().enumerate() {
        let storage = new_test_memory_storage(&[with_peers(&[1, 2])]);
        storage.ms().append(&ents).unwrap();
        let mut r = new_test_raft(1, 10, 1, storage);

        let _ = r.step(pb::Message {
            term: Some(3),
            log_term: Some(logterm),
            index: Some(index),
            ..msg(2, 1, pb::MsgVote)
        });

        let msgs = r.read_messages();
        assert_eq!(1, msgs.len(), "#{i}");
        assert_eq!(pb::MsgVoteResp, msgs[0].get_type(), "#{i}");
        assert_eq!(wreject, msgs[0].get_reject(), "#{i}");
    }
}

/// TestLeaderOnlyCommitsLogFromCurrentTerm tests that only log entries from the leader’s
/// current term are committed by counting replicas.
/// Reference: section 5.4.2
#[test]
fn test_leader_only_commits_log_from_current_term() {
    let ents = index_terms(1, &[1, 2]);
    let tests = [
        // index, wcommit

        // do not commit log entries in previous terms
        (1, 0),
        (2, 0),
        // commit log in current term
        (3, 3),
    ];
    for (i, (index, wcommit)) in tests.into_iter().enumerate() {
        let storage = new_test_memory_storage(&[with_peers(&[1, 2])]);
        storage.ms().append(&ents).unwrap();
        let mut r = new_test_raft(1, 10, 1, storage);
        r.load_state(&pb::HardState { term: Some(2), ..Default::default() });
        // become leader at term 3
        r.become_candidate();
        r.become_leader();
        r.read_messages();
        // propose a entry to current term
        let _ = r.step(pb::Message { entries: vec![pb::Entry::default()], ..msg(1, 1, pb::MsgProp) });

        let _ = r.step(pb::Message { term: Some(r.term), index: Some(index), ..msg(2, 1, pb::MsgAppResp) });
        r.advance_messages_after_append();
        assert_eq!(wcommit, r.raft_log.committed, "#{i}");
    }
}
