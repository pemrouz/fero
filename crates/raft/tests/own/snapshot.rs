// Licensed under the Apache License, Version 2.0.

//! Snapshots: what one says, who takes it, and that none is lost or taken
//! twice.

extern crate std;

use super::{at, disk, snap, Copy};
use crate::go_tests::common::{index_terms, msg};
use crate::logger::Logger;
use crate::node::Ready;
use crate::raftpb as pb;
use crate::storage::{Error, Storage};
use alloc::string::{String, ToString};
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::fmt;
use std::sync::Mutex;

/// Copy 1 leads in `term` and sends `s` to `to`.
fn sends(term: u64, to: u64, s: &pb::Snapshot) -> pb::Message {
    at(term, pb::Message { snapshot: Some(s.clone()), ..msg(1, to, pb::MsgSnap) })
}

/// The snapshot a host makes at index 3 of a log that goes on, when the group
/// is 1, 2 and 4 there. Its store was born with the group 1 and 2.
fn made_at_3() -> pb::Snapshot {
    let d = disk(&[1, 2], &[]);
    d.kept.ms().append(&index_terms(1, &[1, 1, 2, 3])).unwrap();
    let there = pb::ConfState { voters: [1, 2, 4].to_vec(), ..Default::default() };
    let made = d.kept.ms().create_snapshot(3, Some(&there), None).unwrap();
    assert_eq!(Ok(made.clone()), d.snapshot());
    made
}

/// `raft-snapshot.2`: a snapshot records the index and term of its last entry.
/// A copy that takes it goes on right after that entry. Without them it could
/// not take the next entry, or would take one that does not follow.
#[test]
fn a_snapshot_says_which_entry_is_its_last() {
    let mut c = Copy::new(2, disk(&[1, 2], &[]), |_| ());
    let out = c.hear(sends(3, 2, &made_at_3()));
    assert_eq!(3, out[0].get_index());
    let next = |log_term| pb::Message {
        index: Some(3),
        log_term: Some(log_term),
        entries: index_terms(4, &[3]),
        ..msg(1, 2, pb::MsgApp)
    };
    assert!(c.hear(at(3, next(1)))[0].get_reject());
    let out = c.hear(at(3, next(2)));
    assert_eq!((4, false), (out[0].get_index(), out[0].get_reject()));
}

/// `raft-snapshot.3`: a snapshot holds the configuration in force at its
/// index. A copy that took it with an older one would count its quorum over
/// the wrong copies, and two leaders could win one term.
#[test]
fn a_snapshot_says_who_is_in_the_group() {
    let mut c = Copy::new(2, disk(&[1, 2], &[]), |_| ());
    c.hear(sends(3, 2, &made_at_3()));
    assert_eq!([1, 2, 4], *c.node.raft.trk.voter_nodes());
    // It is what the copy starts from the next time, too.
    let again = Copy::new(2, c.disk, |_| ());
    assert_eq!([1, 2, 4], *again.node.raft.trk.voter_nodes());
}

/// `raft-snapshot.9`: a copy whose log holds the snapshot's last entry keeps
/// the entries after it: it may have said that it holds them, and the leader
/// may have counted it. A log that differs there goes whole.
#[test]
fn a_snapshot_drops_only_a_log_that_differs() {
    for (term, last) in [(1, 5), (2, 3)] {
        let d = disk(&[1, 2], &[]);
        d.kept.ms().append(&index_terms(1, &[1; 5])).unwrap();
        let mut c = Copy::new(2, d, |_| ());
        c.hear(sends(2, 2, &snap(3, term, &[1, 2])));
        assert_eq!((last, 3), (c.last_index(), c.node.raft.raft_log.committed), "entry 3 of term {term}");
    }
}

/// The snapshot's group takes the place of the copy's old one: who is not in it
/// is gone. A copy that kept them would wait for the votes of servers that are
/// no more.
#[test]
fn a_snapshot_s_group_replaces_the_old_one() {
    let mut c = Copy::of_three(1, |_| ());
    c.hear(at(1, pb::Message { snapshot: Some(snap(5, 1, &[1, 4, 5])), ..msg(4, 1, pb::MsgSnap) }));
    let known: Vec<u64> = c.node.raft.trk.progress.keys().copied().collect();
    assert_eq!([1, 4, 5], *known);
    assert_eq!(known, c.node.raft.trk.voter_nodes());
}

/// A copy takes no snapshot whose group it is not in. A leader can send one: it
/// made it before the copy joined. The copy keeps its log and says how far it is.
#[test]
fn a_copy_takes_no_snapshot_that_leaves_it_out() {
    let mut c = Copy::of_three(3, |_| ());
    let out = c.hear(sends(1, 3, &snap(5, 1, &[1, 2])));
    assert_eq!((pb::MsgAppResp, 0), (out[0].get_type(), out[0].get_index()));
    assert_eq!(0, c.last_index());
    assert_eq!([1, 2, 3], *c.node.raft.trk.voter_nodes());
    // Its own group may be all the snapshot names.
    assert_eq!(5, c.hear(sends(1, 3, &snap(5, 1, &[3])))[0].get_index());
}

/// The storage append in `rd`, a `Ready` of a copy with async storage writes.
fn append_of(rd: Ready) -> pb::Message {
    rd.messages.into_iter().find(|m| m.get_type() == pb::MsgStorageAppend).unwrap()
}

/// With async storage writes the append carries the snapshot to the disk, and
/// a late answer for an older snapshot does not count for a newer one. In
/// both, the copy would go on as if a snapshot were kept that is on no disk.
#[test]
fn each_snapshot_reaches_the_disk() {
    let (first, second) = (snap(5, 1, &[1, 2]), snap(9, 1, &[1, 2]));
    let mut c = Copy::new(2, disk(&[1, 2], &[]), |c| c.async_storage_writes = true);
    c.node.step(sends(1, 2, &first)).unwrap();
    let append = append_of(c.node.ready());
    assert_eq!(Some(first), append.snapshot);
    c.node.step(sends(1, 2, &second)).unwrap();
    for answer in append.responses.into_iter().filter(|m| m.get_to() == 2) {
        c.node.step(answer).unwrap();
    }
    assert_eq!(Some(second), append_of(c.node.ready()).snapshot);
}

/// A `Ready` the host keeps for `ready_into` (spec/SHELL.md 2.6) does not hand
/// out its last snapshot again. The host would put it over newer entries.
#[test]
fn a_kept_ready_gives_a_snapshot_once() {
    let mut c = Copy::new(2, disk(&[1, 2], &[]), |_| ());
    let mut kept = Ready::default();
    let s = snap(5, 1, &[1, 2]);
    for (heard, want) in [(sends(1, 2, &s), Some(s)), (at(1, msg(1, 2, pb::MsgHeartbeat)), None)] {
        c.node.step(heard).unwrap();
        c.node.ready_into(&mut kept);
        assert_eq!(want, kept.snapshot);
        if let Some(s) = want {
            c.disk.kept.ms().apply_snapshot(s).unwrap();
        }
        c.node.advance(Ready::default());
    }
}

/// Keeps every line of the log.
#[derive(Default)]
struct Lines(Mutex<Vec<String>>);

impl Logger for Lines {
    fn debugf(&self, args: fmt::Arguments<'_>) {
        self.0.lock().unwrap().push(args.to_string());
    }
    fn errorf(&self, args: fmt::Arguments<'_>) {
        self.debugf(args);
    }
    fn infof(&self, args: fmt::Arguments<'_>) {
        self.debugf(args);
    }
    fn warningf(&self, args: fmt::Arguments<'_>) {
        self.debugf(args);
    }
}

/// The disk's answer for a snapshot alone, late by a term, is taken, and the
/// log does not say that entries were left out: there were none.
#[test]
fn a_late_answer_for_a_snapshot_is_not_logged_as_lost_entries() {
    let lines = Arc::new(Lines::default());
    let mut c = Copy::new(2, disk(&[1, 2], &[]), |c| {
        c.async_storage_writes = true;
        c.logger = Some(lines.clone());
    });
    c.node.step(sends(1, 2, &snap(5, 1, &[1, 2]))).unwrap();
    let append = append_of(c.node.ready());
    c.node.step(at(2, msg(1, 2, pb::MsgHeartbeat))).unwrap();
    for answer in append.responses.into_iter().filter(|m| m.get_to() == 2) {
        c.node.step(answer).unwrap();
    }
    assert_eq!(5, c.node.raft.raft_log.applied);
    let lines = lines.0.lock().unwrap();
    assert!(!lines.is_empty());
    assert!(!lines.iter().any(|l| l.contains("ignored entry appends")), "{lines:?}");
}

/// The store refuses a snapshot no newer than its own. To take it again would
/// drop the entries that were kept after it, some of them committed.
#[test]
fn a_store_takes_a_snapshot_once() {
    let d = disk(&[1, 2], &[]);
    let mut ms = d.kept.ms();
    ms.apply_snapshot(snap(5, 1, &[1, 2])).unwrap();
    ms.append(&index_terms(6, &[1, 1])).unwrap();
    assert_eq!(Err(Error::SnapOutOfDate), ms.apply_snapshot(snap(5, 1, &[1, 2])));
    assert_eq!(Ok(7), ms.last_index());
    // Nor does it make one twice, with other bytes for the same index.
    let made = ms.create_snapshot(6, None, Some(b"a".to_vec())).unwrap();
    assert_eq!(Err(Error::SnapOutOfDate), ms.create_snapshot(6, None, Some(b"b".to_vec())));
    assert_eq!(Ok(made), ms.snapshot());
}
