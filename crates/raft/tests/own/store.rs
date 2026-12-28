// Licensed under the Apache License, Version 2.0.

//! What a copy starts from, what its store may do to it, and the room it
//! takes.

extern crate std;

use super::{disk, disk_from, snap, Copy};
use crate::go_tests::common::index_terms;
use crate::raft::Config;
use crate::raftpb as pb;
use crate::storage::{Error, Storage};
use crate::tracker::Inflights;
use alloc::string::String;
use core::panic::AssertUnwindSafe;
use std::panic::catch_unwind;

/// What `f` panics with.
#[track_caller]
fn panic_of<X>(f: impl FnOnce() -> X) -> String {
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(_) => panic!("it went on"),
        Err(e) => e.downcast_ref::<String>().cloned().unwrap_or_default(),
    }
}

/// An error that a store does not explain stops the copy. Taken for "no such
/// entry" or "no snapshot yet", it would hide a broken disk, and the copy
/// would go on over a log it can not read.
#[test]
fn a_store_that_can_not_be_read_stops_the_copy() {
    let leader = || {
        let d = disk(&[1, 2, 3], &[]);
        d.kept.ms().append(&index_terms(1, &[1, 1, 1])).unwrap();
        d.kept.ms().create_snapshot(2, None, None).unwrap();
        let mut c = Copy::new(1, d, |_| ());
        c.win();
        c
    };
    let broken = || Some(Error::Other("bad sector".into()));

    let mut c = leader();
    *c.disk.term_fails.borrow_mut() = broken();
    assert_eq!("bad sector", panic_of(|| c.refuse(2, 3, 1)));

    let mut c = leader();
    c.disk.kept.ms().compact(2).unwrap();
    *c.disk.snapshot_fails.borrow_mut() = broken();
    assert_eq!("bad sector", panic_of(|| c.refuse(2, 3, 0)));
}

/// The store takes no entries that leave a hole before them: it would hold a
/// log whose entries stand at the wrong index.
#[test]
fn a_store_takes_no_entries_past_a_hole() {
    let d = disk(&[1], &[]);
    d.kept.ms().append(&index_terms(1, &[1, 1])).unwrap();
    let said = panic_of(|| d.kept.ms().append(&index_terms(4, &[1])));
    assert_eq!("missing log entry [last: 2, append at: 4]", said);
    assert_eq!(Ok(2), d.last_index());
}

/// A copy that starts from a snapshot and has seen no term yet may find a hard
/// state that is there and empty. It starts, at the snapshot's index.
#[test]
fn a_copy_starts_from_a_snapshot_with_an_empty_hard_state() {
    let d = disk_from(snap(5, 1, &[1, 2, 3]));
    d.kept.ms().set_hard_state(Some(pb::HardState::default())).unwrap();
    let c = Copy::new(1, d, |_| ());
    assert_eq!((0, 5), (c.term(), c.node.raft.raft_log.committed));
}

/// Settings with which a group could never work are refused at the start: no
/// time between heartbeats, a timeout that no heartbeat can beat, no message
/// on its way.
#[test]
fn settings_that_can_not_work_are_refused() {
    type Set = fn(&mut Config<super::Disk>);
    let rows: [(Set, &str); 3] = [
        (|c| c.heartbeat_tick = 0, "heartbeat tick must be greater than 0"),
        (|c| c.election_tick = c.heartbeat_tick, "election tick must be greater than heartbeat tick"),
        (|c| c.max_inflight_msgs = 0, "max inflight messages must be greater than 0"),
    ];
    for (set, says) in rows {
        assert_eq!(says, panic_of(|| Copy::of_three(1, set)));
    }
}

/// With nothing to apply a copy does not look at its size limits, so one whose
/// limits are all 0 still gives a `Ready`.
#[test]
fn a_copy_with_nothing_to_apply_gives_a_ready() {
    let mut c = Copy::of_three(1, |c| c.max_size_per_msg = 0);
    assert!(c.node.ready().committed_entries.is_empty());
}

/// A window takes room only for the messages on their way at one time. A
/// process may hold thousands of groups, each with a window for each peer.
#[test]
fn a_window_takes_no_more_room_than_it_uses() {
    let mut w = Inflights::new(256, 0);
    for i in 1..100 {
        w.add(i, 1);
        w.free_le(i);
    }
    assert_eq!(1, w.buffer.len());

    let mut w = Inflights::new(256, 0);
    w.add(1, 1);
    w.add(2, 1);
    w.free_le(1);
    w.reset();
    w.add(3, 1);
    w.add(4, 1);
    assert_eq!(2, w.buffer.len());
}
