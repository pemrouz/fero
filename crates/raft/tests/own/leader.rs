// Licensed under the Apache License, Version 2.0.

//! What a leader sends, whom it hands over to, and how much it takes on.

use super::{add_learner, at, disk, disk_from, sent_to, snap, Copy};
use crate::go_tests::common::{data_entry, msg};
use crate::raft::StateType::StateLeader;
use crate::raftpb as pb;
use crate::rawnode::ProgressType::{ProgressTypeLearner, ProgressTypePeer};
use crate::storage::{Error, Storage};
use crate::tracker::StateType::StateSnapshot;
use alloc::vec;
use alloc::vec::Vec;

/// Heartbeats keep to their interval, from the tick a leader wins, each time
/// it wins. More of them would load every link of every group.
#[test]
fn a_leader_beats_once_an_interval() {
    let beats = |c: &mut Copy| -> Vec<u64> {
        (1..=9).filter(|_| c.tick(1).iter().any(|m| m.get_type() == pb::MsgHeartbeat)).collect()
    };
    let mut c = Copy::of_three(1, |c| c.heartbeat_tick = 3);
    c.win();
    assert_eq!([3, 6, 9], *beats(&mut c));
    c.tick(2);
    c.step_down();
    c.win();
    assert_eq!([3, 6, 9], *beats(&mut c));
}

/// A leader that is asked to hand over waits a whole timeout for the other to
/// catch up, however old its own count is, and a change of the group that
/// leaves the other in does not end the wait.
#[test]
fn a_hand_over_waits_for_a_slow_copy() {
    let changes: [fn(&mut Copy); 2] = [
        |c| {
            c.tick(9);
        },
        |c| {
            c.node.apply_conf_change(&add_learner(4));
        },
    ];
    for (i, meanwhile) in changes.into_iter().enumerate() {
        let mut c = Copy::of_three(1, |_| ());
        c.win();
        c.tick(9);
        c.node.transfer_leader(3);
        c.run();
        meanwhile(&mut c);
        let out = c.ack(3, c.last_index());
        assert!(out.iter().any(|m| (m.get_to(), m.get_type()) == (3, pb::MsgTimeoutNow)), "#{i}: {out:?}");
    }
}

/// A read that a follower forwards carries no term, as a write does not. With
/// one, a leader elected again since would drop it, and the read would hang.
#[test]
fn a_forwarded_read_outlives_an_election() {
    let mut follower = Copy::of_three(2, |_| ());
    follower.hear(at(1, msg(1, 2, pb::MsgHeartbeat)));
    follower.node.read_index(Some(b"r".to_vec()));
    let read = follower.run().remove(0);
    assert_eq!((pb::MsgReadIndex, None), (read.get_type(), read.term));

    let mut c = Copy::of_three(1, |_| ());
    c.win();
    c.step_down();
    c.win();
    c.ack(2, c.last_index());
    let beat = c.hear(read).remove(0);
    let out = c.beat_back(2, beat.context);
    assert_eq!(pb::MsgReadIndexResp, sent_to(2, &out)[0].get_type());
}

/// A read that waits when its leader steps down is not answered when that copy
/// leads again. Others may have led and written in between, so its index may
/// be from before a write that the reader already saw.
#[test]
fn a_read_of_an_older_reign_is_never_answered() {
    let mut c = Copy::of_three(1, |_| ());
    c.win();
    c.ack(2, 1);
    c.node.read_index(Some(b"old".to_vec()));
    c.run();
    c.step_down();
    c.win();
    c.ack(2, c.last_index());
    c.node.read_index(Some(b"new".to_vec()));
    let beat = c.run().remove(0);
    c.beat_back(2, beat.context);
    let answered: Vec<&[u8]> = c.reads.iter().map(|r| &r.request_ctx[..]).collect();
    assert_eq!([b"new"], *answered);
}

/// The one message to 2 in `out`, which must bring it the commit index.
#[track_caller]
fn assert_tells_2_the_commit_index(commit: u64, out: &[pb::Message]) {
    let got: Vec<_> = sent_to(2, out).iter().map(|m| (m.get_type(), m.get_commit())).collect();
    assert_eq!([(pb::MsgApp, commit)], *got);
}

/// A commit index that was sent and lost is sent again with the next news of
/// the peer. Else its rows stay old until a heartbeat.
#[test]
fn a_lost_commit_index_is_sent_again() {
    let mut c = Copy::of_three(1, |_| ());
    c.win();
    c.ack(2, 1);
    c.ack(3, 1);
    c.propose(b"a").unwrap();
    // This message is lost, and the link says so. Copy 2's answer to the
    // entry comes after.
    assert_tells_2_the_commit_index(2, &c.ack(3, 2));
    c.node.report_unreachable(2);
    assert_tells_2_the_commit_index(2, &c.ack(2, 2));
}

/// As above, when what puts the peer back is a late refusal, and the leader
/// has no snapshot at hand.
#[test]
fn a_lost_commit_index_is_sent_again_after_a_late_refusal() {
    let d = disk_from(snap(11, 1, &[1, 2, 3]));
    *d.snapshot_fails.borrow_mut() = Some(Error::SnapshotTemporarilyUnavailable);
    let mut c = Copy::new(1, d, |_| ());
    // Copy 2 refuses entry 12: it waits for a snapshot. It gets one, takes
    // the entry when it is sent again, and the commit index is then lost.
    // Both of its answers are slow.
    c.win();
    c.beat_back(2, None);
    c.ack(3, 12);
    assert_tells_2_the_commit_index(12, &c.beat_back(2, None));
    assert!(c.refuse(2, 11, 0).is_empty());
    assert_tells_2_the_commit_index(12, &c.ack(2, 12));
}

/// A peer whose window is full gets no message that only repeats what it can
/// not use: a commit index past every entry it was sent.
#[test]
fn a_full_window_gets_no_message_for_a_commit_index_alone() {
    let mut c = Copy::of_three(1, |c| {
        c.max_size_per_msg = 100;
        c.max_inflight_bytes = 100;
    });
    c.win();
    c.ack(2, 1);
    c.ack(3, 1);
    c.propose(&[0; 10]).unwrap();
    c.propose(&[0; 100]).unwrap();
    c.ack(3, 3);
    assert_tells_2_the_commit_index(3, &c.beat_back(2, None));
    c.propose(b"a").unwrap();
    c.ack(3, 4);
    // Copy 2 answers the small entry. The large one still fills the window.
    assert!(sent_to(2, &c.ack(2, 2)).is_empty());
}

/// A leader whose copy 2 needs a snapshot, and what it sent copy 2.
fn sending_a_snapshot() -> (Copy, Vec<pb::Message>) {
    let mut c = Copy::new(1, disk_from(snap(11, 1, &[1, 2, 3])), |_| ());
    c.win();
    let out = c.refuse(2, 11, 0);
    (c, out)
}

/// One lost message does not make a leader give up on the snapshot it sends:
/// it would go on past it, to entries the peer can not take yet.
#[test]
fn an_unreachable_peer_still_waits_for_its_snapshot() {
    let (mut c, out) = sending_a_snapshot();
    assert_eq!(pb::MsgSnap, out[0].get_type());
    c.node.report_unreachable(2);
    assert_eq!(StateSnapshot, c.node.raft.trk.progress[&2].state);
    assert!(sent_to(2, &c.propose(b"a").unwrap()).is_empty());
}

/// A snapshot that the host says failed is sent again; after one that arrived
/// the leader goes on with the entries. The other way round, a new copy would
/// never catch up.
#[test]
fn a_failed_snapshot_is_sent_again() {
    use crate::node::SnapshotStatus::{SnapshotFailure, SnapshotFinish};
    for (status, next) in [(SnapshotFailure, pb::MsgSnap), (SnapshotFinish, pb::MsgApp)] {
        let (mut c, _) = sending_a_snapshot();
        c.node.report_snapshot(2, status);
        assert_eq!(next, sent_to(2, &c.beat_back(2, None))[0].get_type(), "{status:?}");
    }
}

/// A host may need time to make a snapshot. The leader goes on, and sends it
/// once it is there.
#[test]
fn a_leader_waits_for_a_snapshot_that_is_not_made_yet() {
    let d = disk_from(snap(11, 1, &[1, 2, 3]));
    *d.snapshot_fails.borrow_mut() = Some(Error::SnapshotTemporarilyUnavailable);
    let mut c = Copy::new(1, d, |_| ());
    c.win();
    assert!(c.refuse(2, 11, 0).is_empty());
    assert_eq!(StateLeader, c.state());
    *c.disk.snapshot_fails.borrow_mut() = None;
    assert_eq!(pb::MsgSnap, sent_to(2, &c.beat_back(2, None))[0].get_type());
}

/// The limit on what waits to be committed starts anew with each reign. Else
/// writes that another leader has since settled would count for ever, and the
/// copy would refuse writes with nothing waiting.
#[test]
fn a_leader_that_leads_again_has_all_its_room() {
    let mut c = Copy::of_three(1, |c| c.max_uncommitted_entries_size = 100);
    c.win();
    c.propose(&[0; 100]).unwrap();
    assert_eq!(Err(Error::ProposalDropped), c.propose(&[0; 1]));
    c.step_down();
    c.win();
    assert!(c.propose(&[0; 100]).is_ok());
}

/// Room comes back for the entries that were applied and for no others, or
/// the limit would hold nothing back.
#[test]
fn room_comes_back_only_for_what_was_applied() {
    let mut c = Copy::new(1, disk(&[1], &[]), |c| {
        c.max_uncommitted_entries_size = 100;
        c.max_committed_size_per_ready = 1; // One entry each time.
    });
    c.win();
    c.node.propose(Some(vec![0; 60])).unwrap();
    c.node.propose(Some(vec![0; 30])).unwrap();
    while c.node.raft.raft_log.applied < 2 {
        let rd = c.node.ready();
        c.disk.kept.ms().append(&rd.entries).unwrap();
        c.node.advance(rd);
    }
    assert_eq!(Err(Error::ProposalDropped), c.propose(&[0; 80]));
    c.run();
    assert!(c.propose(&[0; 80]).is_ok());
}

/// A new leader also applies entries of older terms, which it never counted.
/// They leave the count at zero, not where it was.
#[test]
fn entries_of_an_older_term_leave_no_room_taken() {
    let d = disk(&[1, 2, 3], &[]);
    let old = pb::Entry { term: Some(1), index: Some(1), ..data_entry(&[0; 90]) };
    d.kept.ms().append(&[old]).unwrap();
    let mut c = Copy::new(1, d, |c| c.max_uncommitted_entries_size = 100);
    c.win();
    c.propose(&[0; 50]).unwrap();
    c.ack(2, c.last_index());
    assert_eq!(c.last_index(), c.node.raft.raft_log.applied);
    assert!(c.propose(&[0; 60]).is_ok());
}

/// A new leader that finds its group halfway through a change ends the change
/// once, when it has applied all it had not when it won. Asking at each entry
/// before would fill the log, or end a change that is over.
#[test]
fn a_new_leader_ends_a_joint_configuration_once() {
    for unchecked in [false, true] {
        let mut start = snap(5, 1, &[1]);
        let conf = start.metadata.as_mut().unwrap().conf_state.as_mut().unwrap();
        (conf.voters_outgoing, conf.learners, conf.auto_leave) = (vec![1], vec![2], Some(true));
        let d = disk_from(start);
        d.kept.ms().append(&crate::go_tests::common::index_terms(6, &[1, 1])).unwrap();
        let mut c = Copy::new(1, d, |c| {
            c.max_committed_size_per_ready = 1; // One entry each time.
            c.disable_conf_change_validation = unchecked;
        });
        c.win();
        let log = c.disk.entries(6, c.last_index() + 1, u64::MAX).unwrap();
        let types: Vec<_> = log.iter().map(pb::Entry::get_type).collect();
        assert_eq!([pb::EntryNormal, pb::EntryNormal, pb::EntryNormal, pb::EntryConfChangeV2], *types);
        assert!(c.node.raft.trk.config.voters.0[1].is_empty());
    }
}

/// `with_progress` tells a learner from a voter, and keeps the window to
/// itself. A host that took a learner for a voter would count it in a quorum.
#[test]
fn with_progress_tells_learners_from_voters() {
    let mut c = Copy::new(1, disk(&[1, 2], &[3]), |_| ());
    c.win();
    c.ack(2, 1);
    c.propose(b"a").unwrap();
    assert_eq!(1, c.node.raft.trk.progress[&2].inflights.count());
    let mut seen = Vec::new();
    c.node.with_progress(|id, kind, pr| seen.push((id, kind, pr.inflights.count())));
    assert_eq!([(1, ProgressTypePeer, 0), (2, ProgressTypePeer, 0), (3, ProgressTypeLearner, 0)], *seen);
}
