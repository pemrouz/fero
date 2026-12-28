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

//! Port of `rawnode_test.go`, in Go's order.
//!
//! What differs from Go, and why:
//! - `rawNodeAdapter` is left out: it checks that RawNode has the methods of
//!   the goroutine `Node`, which is not ported.
//! - The benchmarks are left out.
//! - `IgnoreSizeHintMemStorage` is Go's type of `node_test.go`.

extern crate std;

use super::common::{
    msg, new_test_config, new_test_memory_storage, new_test_raw_node, require_equal_entries, require_equal_ready,
    with_peers, SharedStorage,
};
use crate::node::{is_empty_hard_state, Ready, SoftState};
use crate::num::len64;
use crate::quorum::{JointConfig, MajorityConfig};
use crate::raft::noLimit;
use crate::raft::StateType::StateLeader;
use crate::raftpb as pb;
use crate::raftpb::ConfChangeI;
use crate::rawnode::RawNode;
use crate::read_only::ReadState;
use crate::storage::{Error, Storage};
use crate::tracker;
use crate::util::{describe_ready, is_local_msg, payload_size};
use alloc::boxed::Box;
use alloc::vec;
use alloc::vec::Vec;

fn conf_change(r#type: pb::ConfChangeType, node_id: u64) -> pb::ConfChange {
    pb::ConfChange { r#type: Some(r#type), node_id: Some(node_id), ..Default::default() }
}

fn conf_change_v2(
    changes: &[(pb::ConfChangeType, u64)],
    transition: Option<pb::ConfChangeTransition>,
) -> pb::ConfChangeV2 {
    let changes = changes.iter().map(|&(t, id)| pb::ConfChangeSingle { r#type: Some(t), node_id: Some(id) }).collect();
    pb::ConfChangeV2 { transition, changes, ..Default::default() }
}

/// The conf change that a committed entry holds, if it holds one.
fn conf_change_of(ent: &pb::Entry) -> Option<Box<dyn ConfChangeI>> {
    match ent.get_type() {
        pb::EntryConfChange => Some(Box::new(pb::ConfChange::unmarshal(ent.get_data()).unwrap())),
        pb::EntryConfChangeV2 => Some(Box::new(pb::ConfChangeV2::unmarshal(ent.get_data()).unwrap())),
        _ => None,
    }
}

/// TestRawNodeStep ensures that RawNode.Step ignore local message.
#[test]
fn test_raw_node_step() {
    // Go walks `pb.MessageType_name`: every type that has a name.
    let types: Vec<_> = (0..).map(pb::MessageType).take_while(|t| t.name().is_some()).collect();
    assert_eq!(Some(&pb::MsgForgetLeader), types.last());
    for msgt in types {
        let s = SharedStorage::new();
        s.ms().set_hard_state(Some(pb::HardState { term: Some(1), commit: Some(1), ..Default::default() })).unwrap();
        s.ms().append(&[pb::Entry { term: Some(1), index: Some(1), ..Default::default() }]).unwrap();
        let snap = pb::Snapshot {
            metadata: Some(pb::SnapshotMetadata {
                conf_state: Some(pb::ConfState { voters: vec![1], ..Default::default() }),
                index: Some(1),
                term: Some(1),
            }),
            ..Default::default()
        };
        assert_eq!(Ok(()), s.ms().apply_snapshot(snap), "#{msgt}");
        // Append an empty entry to make sure the non-local messages (like
        // vote requests) are ignored and don't trigger assertions.
        let mut raw_node = RawNode::new(new_test_config(1, 10, 1, s)).unwrap();
        let err = raw_node.step(pb::Message { r#type: Some(msgt), ..Default::default() });
        // LocalMsg should be ignored.
        if is_local_msg(msgt) {
            assert_eq!(Err(Error::StepLocalMsg), err, "#{msgt}");
        }
    }
}

// TestNodeStepUnblock from node_test.go has no equivalent in rawNode because there is
// no goroutine in RawNode.

/// TestRawNodeProposeAndConfChange tests the configuration change mechanism. Each
/// test case sends a configuration change which is either simple or joint, verifies
/// that it applies and that the resulting ConfState matches expectations, and for
/// joint configurations makes sure that they are exited successfully.
#[test]
#[allow(clippy::too_many_lines)]
fn test_raw_node_propose_and_conf_change() {
    use pb::{ConfChangeAddLearnerNode as AddLearner, ConfChangeAddNode as AddNode};

    type Case = (Box<dyn ConfChangeI>, pb::ConfState, Option<pb::ConfState>);
    let test_cases: Vec<Case> = vec![
        // V1 config change.
        (Box::new(conf_change(AddNode, 2)), pb::ConfState { voters: vec![1, 2], ..Default::default() }, None),
        // Proposing the same as a V2 change works just the same, without entering
        // a joint config.
        (
            Box::new(conf_change_v2(&[(AddNode, 2)], None)),
            pb::ConfState { voters: vec![1, 2], ..Default::default() },
            None,
        ),
        // Ditto if we add it as a learner instead.
        (
            Box::new(conf_change_v2(&[(AddLearner, 2)], None)),
            pb::ConfState { voters: vec![1], learners: vec![2], ..Default::default() },
            None,
        ),
        // We can ask explicitly for joint consensus if we want it.
        (
            Box::new(conf_change_v2(&[(AddLearner, 2)], Some(pb::ConfChangeTransitionJointExplicit))),
            pb::ConfState { voters: vec![1], voters_outgoing: vec![1], learners: vec![2], ..Default::default() },
            Some(pb::ConfState { voters: vec![1], learners: vec![2], ..Default::default() }),
        ),
        // Ditto, but with implicit transition (the harness checks this).
        (
            Box::new(conf_change_v2(&[(AddLearner, 2)], Some(pb::ConfChangeTransitionJointImplicit))),
            pb::ConfState {
                voters: vec![1],
                voters_outgoing: vec![1],
                learners: vec![2],
                auto_leave: Some(true),
                ..Default::default()
            },
            Some(pb::ConfState { voters: vec![1], learners: vec![2], ..Default::default() }),
        ),
        // Add a new node and demote n1. This exercises the interesting case in
        // which we really need joint config changes and also need LearnersNext.
        (
            Box::new(conf_change_v2(&[(AddNode, 2), (AddLearner, 1), (AddLearner, 3)], None)),
            pb::ConfState {
                voters: vec![2],
                voters_outgoing: vec![1],
                learners: vec![3],
                learners_next: vec![1],
                auto_leave: Some(true),
            },
            Some(pb::ConfState { voters: vec![2], learners: vec![1, 3], ..Default::default() }),
        ),
        // Ditto explicit.
        (
            Box::new(conf_change_v2(
                &[(AddNode, 2), (AddLearner, 1), (AddLearner, 3)],
                Some(pb::ConfChangeTransitionJointExplicit),
            )),
            pb::ConfState {
                voters: vec![2],
                voters_outgoing: vec![1],
                learners: vec![3],
                learners_next: vec![1],
                ..Default::default()
            },
            Some(pb::ConfState { voters: vec![2], learners: vec![1, 3], ..Default::default() }),
        ),
        // Ditto implicit.
        (
            Box::new(conf_change_v2(
                &[(AddNode, 2), (AddLearner, 1), (AddLearner, 3)],
                Some(pb::ConfChangeTransitionJointImplicit),
            )),
            pb::ConfState {
                voters: vec![2],
                voters_outgoing: vec![1],
                learners: vec![3],
                learners_next: vec![1],
                auto_leave: Some(true),
            },
            Some(pb::ConfState { voters: vec![2], learners: vec![1, 3], ..Default::default() }),
        ),
    ];

    for (i, (tc_cc, exp, mut exp2)) in test_cases.into_iter().enumerate() {
        let mut exp = Some(exp);
        pb::ensure_conf_state(&mut exp);
        if exp2.is_some() {
            pb::ensure_conf_state(&mut exp2);
        }
        let s = new_test_memory_storage(&[with_peers(&[1])]);
        let mut raw_node = RawNode::new(new_test_config(1, 10, 1, s.clone())).unwrap();

        let _ = raw_node.campaign();
        let mut proposed = false;
        let mut ccdata = Vec::new();
        // Propose the ConfChange, wait until it applies, save the resulting
        // ConfState.
        let mut cs = None;
        while cs.is_none() {
            let rd = raw_node.ready();
            s.ms().append(&rd.entries).unwrap();
            for ent in &rd.committed_entries {
                if let Some(cc) = conf_change_of(ent) {
                    cs = Some(raw_node.apply_conf_change(cc.as_ref()));
                }
            }
            let soft_state = rd.soft_state;
            raw_node.advance(rd);
            // Once we are the leader, propose a command and a ConfChange.
            if !proposed && soft_state.unwrap().lead == raw_node.raft.id {
                assert_eq!(Ok(()), raw_node.propose(Some(b"somedata".to_vec())), "#{i}");
                if let Some(ccv1) = tc_cc.as_v1() {
                    ccdata = ccv1.marshal();
                    let _ = raw_node.propose_conf_change(ccv1);
                } else {
                    let ccv2 = tc_cc.as_v2();
                    ccdata = ccv2.marshal();
                    let _ = raw_node.propose_conf_change(&ccv2);
                }
                proposed = true;
            }
        }

        // Check that the last index is exactly the conf change we put in,
        // down to the bits. Note that this comes from the Storage, which
        // will not reflect any unstable entries that we'll only be presented
        // with in the next Ready.
        let last_index = s.last_index().unwrap();

        let entries = s.entries(last_index - 1, last_index + 1, noLimit).unwrap();
        assert_eq!(2, entries.len(), "#{i}");
        assert_eq!(b"somedata", entries[0].get_data(), "#{i}");

        let typ = if tc_cc.as_v1().is_some() { pb::EntryConfChange } else { pb::EntryConfChangeV2 };
        assert_eq!(typ, entries[1].get_type(), "#{i}");
        assert_eq!(ccdata, entries[1].get_data(), "#{i}");

        assert_eq!(exp, cs, "#{i}");

        let mut maybe_plus_one = 0;
        if let (true, true) = tc_cc.as_v2().enter_joint() {
            // If this is an auto-leaving joint conf change, it will have
            // appended the entry that auto-leaves, so add one to the last
            // index that forms the basis of our expectations on
            // pendingConfIndex. (Recall that lastIndex was taken from stable
            // storage, but this auto-leaving entry isn't on stable storage
            // yet).
            maybe_plus_one = 1;
        }
        assert_eq!(last_index + maybe_plus_one, raw_node.raft.pending_conf_index, "#{i}");

        // Move the RawNode along. If the ConfChange was simple, nothing else
        // should happen. Otherwise, we're in a joint state, which is either
        // left automatically or not. If not, we add the proposal that leaves
        // it manually.
        let mut rd = raw_node.ready();
        let mut context = None;
        if !exp.unwrap().get_auto_leave() {
            assert!(rd.entries.is_empty(), "#{i}");
            raw_node.advance(rd);
            if exp2.is_none() {
                continue;
            }
            context = Some(b"manual".to_vec());
            // Leaving joint state manually.
            let leave = pb::ConfChangeV2 { context: context.clone(), ..Default::default() };
            assert_eq!(Ok(()), raw_node.propose_conf_change(&leave), "#{i}");
            rd = raw_node.ready();
        }

        // Check that the right ConfChange comes out.
        assert_eq!(1, rd.entries.len(), "#{i}");
        assert_eq!(pb::EntryConfChangeV2, rd.entries[0].get_type(), "#{i}");
        let cc = pb::ConfChangeV2::unmarshal(rd.entries[0].get_data()).unwrap();
        assert_eq!(pb::ConfChangeV2 { context, ..Default::default() }, cc, "#{i}");

        // Lie and pretend the ConfChange applied. It won't do so because now
        // we require the joint quorum and we're only running one node.
        let cs = raw_node.apply_conf_change(&cc);
        assert_eq!(exp2, Some(cs), "#{i}");

        raw_node.advance(rd);
    }
}

/// TestRawNodeJointAutoLeave tests the configuration change auto leave even leader
/// lost leadership.
#[test]
// The runner shows a test's output only when the test fails.
#[allow(clippy::print_stdout)]
fn test_raw_node_joint_auto_leave() {
    let test_cc = conf_change_v2(&[(pb::ConfChangeAddLearnerNode, 2)], Some(pb::ConfChangeTransitionJointImplicit));
    let exp_cs = pb::ConfState {
        voters: vec![1],
        voters_outgoing: vec![1],
        learners: vec![2],
        auto_leave: Some(true),
        ..Default::default()
    };
    let exp2_cs = pb::ConfState { voters: vec![1], learners: vec![2], auto_leave: Some(false), ..Default::default() };

    let s = new_test_memory_storage(&[with_peers(&[1])]);
    let mut raw_node = RawNode::new(new_test_config(1, 10, 1, s.clone())).unwrap();

    let _ = raw_node.campaign();
    let mut proposed = false;
    let mut ccdata = Vec::new();
    // Propose the ConfChange, wait until it applies, save the resulting
    // ConfState.
    let mut cs = None;
    while cs.is_none() {
        let rd = raw_node.ready();
        s.ms().append(&rd.entries).unwrap();
        for ent in &rd.committed_entries {
            if ent.get_type() == pb::EntryConfChangeV2 {
                let cc = pb::ConfChangeV2::unmarshal(ent.get_data()).unwrap();
                // Force it step down.
                let _ = raw_node.step(pb::Message {
                    r#type: Some(pb::MsgHeartbeatResp),
                    from: Some(1),
                    term: Some(raw_node.raft.term + 1),
                    ..Default::default()
                });
                cs = Some(raw_node.apply_conf_change(&cc));
            }
        }
        let soft_state = rd.soft_state;
        raw_node.advance(rd);
        // Once we are the leader, propose a command and a ConfChange.
        if !proposed && soft_state.unwrap().lead == raw_node.raft.id {
            assert_eq!(Ok(()), raw_node.propose(Some(b"somedata".to_vec())));
            ccdata = test_cc.marshal();
            let _ = raw_node.propose_conf_change(&test_cc);
            proposed = true;
        }
    }

    // Check that the last index is exactly the conf change we put in,
    // down to the bits. Note that this comes from the Storage, which
    // will not reflect any unstable entries that we'll only be presented
    // with in the next Ready.
    let last_index = s.last_index().unwrap();

    let entries = s.entries(last_index - 1, last_index + 1, noLimit).unwrap();
    assert_eq!(2, entries.len());
    assert_eq!(b"somedata", entries[0].get_data());
    assert_eq!(pb::EntryConfChangeV2, entries[1].get_type());
    assert_eq!(ccdata, entries[1].get_data());

    assert_eq!(Some(exp_cs), cs);

    assert_eq!(0, raw_node.raft.pending_conf_index);

    // Move the RawNode along. It should not leave joint because it's follower.
    let rd = raw_node.ready_without_accept();
    // Check that the right ConfChange comes out.
    assert!(rd.entries.is_empty());

    // Make it leader again. It should leave joint automatically after moving apply index.
    let _ = raw_node.campaign();
    for _ in 0..3 {
        let rd = raw_node.ready();
        std::println!("{}", describe_ready(&rd, None));
        s.ms().append(&rd.entries).unwrap();
        raw_node.advance(rd);
    }
    let rd = raw_node.ready();
    std::println!("{}", describe_ready(&rd, None));
    s.ms().append(&rd.entries).unwrap();
    // Check that the right ConfChange comes out.
    assert_eq!(1, rd.entries.len());
    assert_eq!(pb::EntryConfChangeV2, rd.entries[0].get_type());
    let cc = pb::ConfChangeV2::unmarshal(rd.entries[0].get_data()).unwrap();
    assert_eq!(pb::ConfChangeV2::default(), cc);
    // Lie and pretend the ConfChange applied. It won't do so because now
    // we require the joint quorum and we're only running one node.
    let cs = raw_node.apply_conf_change(&cc);
    assert_eq!(exp2_cs, cs);
}

/// TestRawNodeProposeAddDuplicateNode ensures that two proposes to add the same node should
/// not affect the later propose to add new node.
#[test]
fn test_raw_node_propose_add_duplicate_node() {
    let s = new_test_memory_storage(&[with_peers(&[1])]);
    let mut raw_node = RawNode::new(new_test_config(1, 10, 1, s.clone())).unwrap();

    let rd = raw_node.ready();
    s.ms().append(&rd.entries).unwrap();
    raw_node.advance(rd);

    let _ = raw_node.campaign();
    loop {
        let rd = raw_node.ready();
        s.ms().append(&rd.entries).unwrap();
        let lead = rd.soft_state.unwrap().lead;
        raw_node.advance(rd);
        if lead == raw_node.raft.id {
            break;
        }
    }

    let mut propose_conf_change_and_apply = |cc: &pb::ConfChange| {
        let _ = raw_node.propose_conf_change(cc);
        let rd = raw_node.ready();
        s.ms().append(&rd.entries).unwrap();
        for entry in &rd.committed_entries {
            if entry.get_type() == pb::EntryConfChange {
                let cc = pb::ConfChange::unmarshal(entry.get_data()).unwrap();
                raw_node.apply_conf_change(&cc);
            }
        }
        raw_node.advance(rd);
    };

    let cc1 = conf_change(pb::ConfChangeAddNode, 1);
    let ccdata1 = cc1.marshal();
    propose_conf_change_and_apply(&cc1);

    // try to add the same node again
    propose_conf_change_and_apply(&cc1);

    // the new node join should be ok
    let cc2 = conf_change(pb::ConfChangeAddNode, 2);
    let ccdata2 = cc2.marshal();
    propose_conf_change_and_apply(&cc2);

    let last_index = s.last_index().unwrap();

    // the last three entries should be: ConfChange cc1, cc1, cc2
    let entries = s.entries(last_index - 2, last_index + 1, noLimit).unwrap();
    assert_eq!(3, entries.len());
    assert_eq!(ccdata1, entries[0].get_data());
    assert_eq!(ccdata2, entries[2].get_data());
}

/// TestRawNodeReadIndex ensures that Rawnode.ReadIndex sends the MsgReadIndex message
/// to the underlying raft. It also ensures that ReadState can be read out.
#[test]
fn test_raw_node_read_index() {
    let wrs = vec![ReadState { index: 1, request_ctx: b"somedata".to_vec() }];

    let s = new_test_memory_storage(&[with_peers(&[1])]);
    let c = new_test_config(1, 10, 1, s.clone());
    let mut raw_node = RawNode::new(c).unwrap();

    raw_node.raft.read_states = wrs.clone();
    // ensure the ReadStates can be read out
    assert!(raw_node.has_ready());
    let rd = raw_node.ready();
    assert_eq!(wrs, rd.read_states);
    s.ms().append(&rd.entries).unwrap();
    raw_node.advance(rd);
    // ensure raft.readStates is reset after advance
    assert!(raw_node.raft.read_states.is_empty());

    let wrequest_ctx = b"somedata2".to_vec();
    let _ = raw_node.campaign();
    loop {
        let rd = raw_node.ready();
        s.ms().append(&rd.entries).unwrap();

        let lead = rd.soft_state.unwrap().lead;
        raw_node.advance(rd);
        if lead == raw_node.raft.id {
            // Once we are the leader, issue a ReadIndex request
            //
            // Go swaps `raft.step` for a function that keeps the message. The
            // step here is an enum and cannot be swapped. A leader keeps the
            // message as it came when no entry of its term is committed, so
            // the test moves the term on.
            raw_node.raft.term += 1;
            raw_node.read_index(Some(wrequest_ctx.clone()));
            break;
        }
    }
    // ensure that MsgReadIndex message is sent to the underlying raft
    let msgs = &raw_node.raft.pending_read_index_messages;
    assert_eq!(1, msgs.len());
    assert_eq!(pb::MsgReadIndex, msgs[0].get_type());
    assert_eq!(wrequest_ctx, msgs[0].get_entries()[0].get_data());
}

// TestBlockProposal from node_test.go has no equivalent in rawNode because there is
// no leader check in RawNode.

// TestNodeTick from node_test.go has no equivalent in rawNode because
// it reaches into the raft object which is not exposed.

// TestNodeStop from node_test.go has no equivalent in rawNode because there is
// no goroutine in RawNode.

/// TestRawNodeStart ensures that a node can be started correctly. Note that RawNode
/// requires the application to bootstrap the state, i.e. it does not accept peers
/// and will not create faux configuration change entries.
#[test]
fn test_raw_node_start() {
    let entries = vec![
        pb::Entry { term: Some(1), index: Some(2), data: None, ..Default::default() }, // empty entry
        pb::Entry { term: Some(1), index: Some(3), data: Some(b"foo".to_vec().into()), ..Default::default() }, // non-empty entry
    ];
    let mut want = Ready {
        soft_state: Some(SoftState { lead: 1, raft_state: StateLeader }),
        hard_state: Some(pb::HardState { term: Some(1), commit: Some(3), vote: Some(1) }),
        entries: Vec::new(), // emitted & checked in intermediate Ready cycle
        committed_entries: entries.clone(),
        must_sync: false, // since we're only applying, not appending
        ..Default::default()
    };

    let storage = SharedStorage::new();
    storage.ms().ents[0].index = Some(1);

    // TODO(tbg): this is a first prototype of what bootstrapping could look
    // like (without the annoying faux ConfChanges). We want to persist a
    // ConfState at some index and make sure that this index can't be reached
    // from log position 1, so that followers are forced to pick up the
    // ConfState in order to move away from log position 1 (unless they got
    // bootstrapped in the same way already). Failing to do so would mean that
    // followers diverge from the bootstrapped nodes and don't learn about the
    // initial config.
    //
    // NB: this is exactly what CockroachDB does. The Raft log really begins at
    // index 10, so empty followers (at index 1) always need a snapshot first.
    let bootstrap = |storage: &SharedStorage, cs: pb::ConfState| -> Result<(), Error> {
        assert!(!cs.voters.is_empty(), "no voters specified");
        let fi = storage.first_index().unwrap();
        assert!(fi >= 2, "FirstIndex >= 2 is prerequisite for bootstrap");

        // TODO(tbg): match exact error
        assert!(storage.entries(fi, fi, u64::MAX).is_err(), "should not have been able to load first index");

        let li = storage.last_index().unwrap();

        assert!(storage.entries(li, li, u64::MAX).is_err(), "should not have been able to load last index");

        let (hs, ics) = storage.initial_state().unwrap();
        assert!(is_empty_hard_state(hs.as_ref()));
        assert!(ics.voters.is_empty());

        let snap = pb::Snapshot {
            metadata: Some(pb::SnapshotMetadata { index: Some(1), term: Some(0), conf_state: Some(cs) }),
            ..Default::default()
        };
        storage.ms().apply_snapshot(snap)
    };

    assert_eq!(Ok(()), bootstrap(&storage, pb::ConfState { voters: vec![1], ..Default::default() }));

    let mut raw_node = RawNode::new(new_test_config(1, 10, 1, storage.clone())).unwrap();
    assert!(!raw_node.has_ready());

    let _ = raw_node.campaign();
    let rd = raw_node.ready();
    storage.ms().append(&rd.entries).unwrap();
    raw_node.advance(rd);
    let _ = raw_node.propose(Some(b"foo".to_vec()));
    assert!(raw_node.has_ready());

    let rd = raw_node.ready();
    require_equal_entries(&entries, &rd.entries);
    storage.ms().append(&rd.entries).unwrap();
    raw_node.advance(rd);

    assert!(raw_node.has_ready());
    let mut rd = raw_node.ready();
    assert!(rd.entries.is_empty());
    assert!(!rd.must_sync);
    raw_node.advance(rd.clone());

    rd.soft_state = None;
    want.soft_state = None;

    require_equal_ready(&want, &rd);
    assert!(!raw_node.has_ready());
}

#[test]
fn test_raw_node_restart() {
    let entries = vec![
        pb::Entry { term: Some(1), index: Some(1), ..Default::default() },
        pb::Entry { term: Some(1), index: Some(2), data: Some(b"foo".to_vec().into()), ..Default::default() },
    ];
    let st = pb::HardState { term: Some(1), commit: Some(1), ..Default::default() };

    let want = Ready {
        hard_state: None,
        // commit up to commit index in st
        committed_entries: entries[..1].to_vec(),
        must_sync: false,
        ..Default::default()
    };

    let storage = new_test_memory_storage(&[with_peers(&[1])]);
    storage.ms().set_hard_state(Some(st)).unwrap();
    storage.ms().append(&entries).unwrap();
    let mut raw_node = RawNode::new(new_test_config(1, 10, 1, storage)).unwrap();
    let rd = raw_node.ready();
    assert_eq!(want, rd);
    raw_node.advance(rd);
    assert!(!raw_node.has_ready());
}

#[test]
fn test_raw_node_restart_from_snapshot() {
    let snap = pb::Snapshot {
        metadata: Some(pb::SnapshotMetadata {
            conf_state: Some(pb::ConfState { voters: vec![1, 2], ..Default::default() }),
            index: Some(2),
            term: Some(1),
        }),
        ..Default::default()
    };
    let entries =
        vec![pb::Entry { term: Some(1), index: Some(3), data: Some(b"foo".to_vec().into()), ..Default::default() }];
    let st = pb::HardState { term: Some(1), commit: Some(3), ..Default::default() };

    let want = Ready {
        hard_state: None,
        // commit up to commit index in st
        committed_entries: entries.clone(),
        must_sync: false,
        ..Default::default()
    };

    let s = SharedStorage::new();
    s.ms().set_hard_state(Some(st)).unwrap();
    s.ms().apply_snapshot(snap).unwrap();
    s.ms().append(&entries).unwrap();
    let mut raw_node = RawNode::new(new_test_config(1, 10, 1, s)).unwrap();
    let rd = raw_node.ready();
    assert_eq!(want, rd);
    raw_node.advance(rd);
    assert!(!raw_node.has_ready());
}

// TestNodeAdvance from node_test.go has no equivalent in rawNode because there is
// no dependency check between Ready() and Advance()

#[test]
fn test_raw_node_status() {
    let s = new_test_memory_storage(&[with_peers(&[1])]);
    let mut rn = RawNode::new(new_test_config(1, 10, 1, s.clone())).unwrap();
    assert!(rn.status().progress.is_empty());
    assert_eq!(Ok(()), rn.campaign());

    let rd = rn.ready();
    s.ms().append(&rd.entries).unwrap();
    rn.advance(rd);
    let status = rn.status();
    assert_eq!(1, status.basic.soft_state.lead);
    assert_eq!(StateLeader, status.basic.soft_state.raft_state);
    assert_eq!(rn.raft.trk.progress[&1], status.progress[&1]);

    let exp_cfg = tracker::Config {
        voters: JointConfig([MajorityConfig([1].into()), MajorityConfig::default()]),
        ..Default::default()
    };
    assert_eq!(exp_cfg, status.config);
}

/// Go's `ignoreSizeHintMemStorage`: a storage that takes no notice of the
/// size limit that Raft gives it.
struct IgnoreSizeHintMemStorage(SharedStorage);

impl Storage for IgnoreSizeHintMemStorage {
    fn initial_state(&self) -> Result<(Option<pb::HardState>, pb::ConfState), Error> {
        self.0.initial_state()
    }

    fn entries(&self, lo: u64, hi: u64, _max_size: u64) -> Result<Vec<pb::Entry>, Error> {
        self.0.entries(lo, hi, u64::MAX)
    }

    fn term(&self, i: u64) -> Result<u64, Error> {
        self.0.term(i)
    }

    fn last_index(&self) -> Result<u64, Error> {
        self.0.last_index()
    }

    fn first_index(&self) -> Result<u64, Error> {
        self.0.first_index()
    }

    fn snapshot(&self) -> Result<pb::Snapshot, Error> {
        self.0.snapshot()
    }
}

/// TestRawNodeCommitPaginationAfterRestart is the RawNode version of
/// TestNodeCommitPaginationAfterRestart. The anomaly here was even worse as the
/// Raft group would forget to apply entries:
///
///   - node learns that index 11 is committed
///   - nextCommittedEnts returns index 1..10 in CommittedEntries (but index 10
///     already exceeds maxBytes), which isn't noticed internally by Raft
///   - Commit index gets bumped to 10
///   - the node persists the HardState, but crashes before applying the entries
///   - upon restart, the storage returns the same entries, but `slice` takes a
///     different code path and removes the last entry.
///   - Raft does not emit a HardState, but when the app calls Advance(), it bumps
///     its internal applied index cursor to 10 (when it should be 9)
///   - the next Ready asks the app to apply index 11 (omitting index 10), losing a
///     write.
#[test]
fn test_raw_node_commit_pagination_after_restart() {
    let s = new_test_memory_storage(&[with_peers(&[1])]);
    let persisted_hard_state = pb::HardState { term: Some(1), vote: Some(1), commit: Some(10) };
    let entry = |index: u64, data: &[u8]| pb::Entry {
        term: Some(1),
        index: Some(index),
        r#type: Some(pb::EntryNormal),
        data: Some(data.to_vec().into()),
    };

    s.ms().hard_state = Some(persisted_hard_state);
    let mut ents: Vec<_> = (1..=10).map(|i| entry(i, b"a")).collect();
    let size: u64 = ents.iter().map(pb::Entry::size).sum();

    let mut cfg = new_test_config(1, 10, 1, IgnoreSizeHintMemStorage(s.clone()));
    // Set a MaxSizePerMsg that would suggest to Raft that the last committed entry should
    // not be included in the initial rd.CommittedEntries. However, our storage will ignore
    // this and *will* return it (which is how the Commit index ended up being 10 initially).
    cfg.max_size_per_msg = size - ents[ents.len() - 1].size() - 1;

    ents.push(entry(11, b"boom"));
    s.ms().ents = ents;

    let mut raw_node = RawNode::new(cfg).unwrap();

    let mut highest_applied = 0;
    while highest_applied != 11 {
        let rd = raw_node.ready();
        let n = rd.committed_entries.len();
        assert_ne!(0, n, "stopped applying entries at index {highest_applied}");
        let next = rd.committed_entries[0].get_index();
        assert!(
            highest_applied == 0 || highest_applied + 1 == next,
            "attempting to apply index {next} after index {highest_applied}, leaving a gap"
        );

        highest_applied = rd.committed_entries[n - 1].get_index();
        raw_node.advance(rd);
        let _ = raw_node.step(pb::Message {
            // From 2 is illegal, but we get away with it.
            term: Some(1),
            commit: Some(11),
            ..msg(2, 1, pb::MsgHeartbeat)
        });
    }
}

/// TestRawNodeBoundedLogGrowthWithPartition tests a scenario where a leader is
/// partitioned from a quorum of nodes. It verifies that the leader's log is
/// protected from unbounded growth even as new entries continue to be proposed.
/// This protection is provided by the MaxUncommittedEntriesSize configuration.
#[test]
fn test_raw_node_bounded_log_growth_with_partition() {
    const MAX_ENTRIES: u64 = 16;
    let data = b"testdata".to_vec();
    let test_entry = pb::Entry { data: Some(data.clone().into()), ..Default::default() };
    let max_entry_size = MAX_ENTRIES * payload_size(&test_entry);

    let s = new_test_memory_storage(&[with_peers(&[1])]);
    let mut cfg = new_test_config(1, 10, 1, s.clone());
    cfg.max_uncommitted_entries_size = max_entry_size;
    let mut raw_node = RawNode::new(cfg).unwrap();

    // Become the leader and apply empty entry.
    let _ = raw_node.campaign();
    loop {
        let rd = raw_node.ready();
        s.ms().append(&rd.entries).unwrap();
        let committed = rd.committed_entries.len();
        raw_node.advance(rd);
        if committed > 0 {
            break;
        }
    }

    // Simulate a network partition while we make our proposals by never
    // committing anything. These proposals should not cause the leader's
    // log to grow indefinitely.
    for _ in 0..1024 {
        let _ = raw_node.propose(Some(data.clone()));
    }

    // Check the size of leader's uncommitted log tail. It should not exceed the
    // MaxUncommittedEntriesSize limit.
    assert_eq!(max_entry_size, raw_node.raft.uncommitted_size);

    // Recover from the partition. The uncommitted tail of the Raft log should
    // disappear as entries are committed.
    let rd = raw_node.ready();
    assert_eq!(MAX_ENTRIES, len64(&rd.entries));
    s.ms().append(&rd.entries).unwrap();
    raw_node.advance(rd);

    // Entries are appended, but not applied.
    assert_eq!(max_entry_size, raw_node.raft.uncommitted_size);

    let rd = raw_node.ready();
    assert!(rd.entries.is_empty());
    assert_eq!(MAX_ENTRIES, len64(&rd.committed_entries));
    raw_node.advance(rd);

    assert_eq!(0, raw_node.raft.uncommitted_size);
}

#[test]
fn test_raw_node_consume_ready() {
    // Check that readyWithoutAccept() does not call acceptReady (which resets
    // the messages) but Ready() does.
    let s = new_test_memory_storage(&[with_peers(&[1])]);
    let mut rn = new_test_raw_node(1, 3, 1, s);
    let m1 = pb::Message { context: Some(b"foo".to_vec()), ..Default::default() };
    let m2 = pb::Message { context: Some(b"bar".to_vec()), ..Default::default() };

    // Inject first message, make sure it's visible via readyWithoutAccept.
    rn.raft.msgs.push(m1.clone());
    let rd = rn.ready_without_accept();
    assert_eq!(vec![m1.clone()], rd.messages);
    assert_eq!(vec![m1.clone()], rn.raft.msgs);

    // Now call Ready() which should move the message into the Ready (as opposed
    // to leaving it in both places).
    let rd = rn.ready();
    assert!(rn.raft.msgs.is_empty());
    assert_eq!(vec![m1], rd.messages);

    // Add a message to raft to make sure that Advance() doesn't drop it.
    rn.raft.msgs.push(m2.clone());
    rn.advance(rd);
    assert_eq!(vec![m2], rn.raft.msgs);
}
