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

//! Port of `log_unstable_test.go`.

// A table's row type is written once, where the table is.
#![allow(clippy::type_complexity)]

use super::common::{index_terms, raft_logger};
use super::log::snap;
use crate::log_unstable::Unstable;
use crate::raftpb as pb;
use crate::types::EntryID;
use alloc::vec;
use alloc::vec::Vec;

/// Go's `unstable{logger: raftLogger}`: every other field is its zero value.
fn unstable() -> Unstable {
    Unstable {
        snapshot: None,
        entries: Vec::new(),
        offset: 0,
        snapshot_in_progress: false,
        offset_in_progress: 0,
        logger: raft_logger(),
    }
}

#[test]
fn test_unstable_maybe_first_index() {
    // (entries, offset, snap, windex)
    let tests: Vec<(Vec<pb::Entry>, u64, Option<pb::Snapshot>, Option<u64>)> = vec![
        // no snapshot
        (index_terms(5, &[1]), 5, None, None),
        (Vec::new(), 0, None, None),
        // has snapshot
        (index_terms(5, &[1]), 5, Some(snap(4, 1)), Some(5)),
        (Vec::new(), 5, Some(snap(4, 1)), Some(5)),
    ];

    for (i, (entries, offset, snapshot, windex)) in tests.into_iter().enumerate() {
        let u = Unstable { entries, offset, snapshot, ..unstable() };
        assert_eq!(windex, u.maybe_first_index(), "#{i}");
    }
}

#[test]
fn test_maybe_last_index() {
    // (entries, offset, snap, windex)
    let tests: Vec<(Vec<pb::Entry>, u64, Option<pb::Snapshot>, Option<u64>)> = vec![
        // last in entries
        (index_terms(5, &[1]), 5, None, Some(5)),
        (index_terms(5, &[1]), 5, Some(snap(4, 1)), Some(5)),
        // last in snapshot
        (Vec::new(), 5, Some(snap(4, 1)), Some(4)),
        // empty unstable
        (Vec::new(), 0, None, None),
    ];

    for (i, (entries, offset, snapshot, windex)) in tests.into_iter().enumerate() {
        let u = Unstable { entries, offset, snapshot, ..unstable() };
        assert_eq!(windex, u.maybe_last_index(), "#{i}");
    }
}

#[test]
fn test_unstable_maybe_term() {
    // (entries, offset, snap, index, wterm)
    let tests: Vec<(Vec<pb::Entry>, u64, Option<pb::Snapshot>, u64, Option<u64>)> = vec![
        // term from entries
        (index_terms(5, &[1]), 5, None, 5, Some(1)),
        (index_terms(5, &[1]), 5, None, 6, None),
        (index_terms(5, &[1]), 5, None, 4, None),
        (index_terms(5, &[1]), 5, Some(snap(4, 1)), 5, Some(1)),
        (index_terms(5, &[1]), 5, Some(snap(4, 1)), 6, None),
        // term from snapshot
        (index_terms(5, &[1]), 5, Some(snap(4, 1)), 4, Some(1)),
        (index_terms(5, &[1]), 5, Some(snap(4, 1)), 3, None),
        (Vec::new(), 5, Some(snap(4, 1)), 5, None),
        (Vec::new(), 5, Some(snap(4, 1)), 4, Some(1)),
        (Vec::new(), 0, None, 5, None),
    ];

    for (i, (entries, offset, snapshot, index, wterm)) in tests.into_iter().enumerate() {
        let u = Unstable { entries, offset, snapshot, ..unstable() };
        assert_eq!(wterm, u.maybe_term(index), "#{i}");
    }
}

#[test]
fn test_unstable_restore() {
    let mut u = Unstable {
        entries: index_terms(5, &[1]),
        offset: 5,
        offset_in_progress: 6,
        snapshot: Some(snap(4, 1)),
        snapshot_in_progress: true,
        logger: raft_logger(),
    };
    let s = snap(6, 2);
    u.restore(&s);

    assert_eq!(s.get_metadata_index() + 1, u.offset);
    assert_eq!(s.get_metadata_index() + 1, u.offset_in_progress);
    assert_eq!(0, u.entries.len());
    assert_eq!(Some(s), u.snapshot);
    assert!(!u.snapshot_in_progress);
}

#[test]
fn test_unstable_next_entries() {
    // (entries, offset, offset_in_progress, wentries)
    let tests: Vec<(Vec<pb::Entry>, u64, u64, Vec<pb::Entry>)> = vec![
        // nothing in progress
        (index_terms(5, &[1, 1]), 5, 5, index_terms(5, &[1, 1])),
        // partially in progress
        (index_terms(5, &[1, 1]), 5, 6, index_terms(6, &[1])),
        // everything in progress
        (
            index_terms(5, &[1, 1]),
            5,
            7,
            Vec::new(), // Vec::new(), not empty slice
        ),
    ];

    for (i, (entries, offset, offset_in_progress, wentries)) in tests.into_iter().enumerate() {
        let u = Unstable { entries, offset, offset_in_progress, ..unstable() };
        assert_eq!(wentries, u.next_entries(), "#{i}");
    }
}

#[test]
fn test_unstable_next_snapshot() {
    let s = snap(4, 1);
    // (snapshot, snapshot_in_progress, wsnapshot)
    let tests = [
        // snapshot not unstable
        (None, false, None),
        // snapshot not in progress
        (Some(s.clone()), false, Some(s.clone())),
        // snapshot in progress
        (Some(s), true, None),
    ];

    for (i, (snapshot, snapshot_in_progress, wsnapshot)) in tests.into_iter().enumerate() {
        let u = Unstable { snapshot, snapshot_in_progress, ..unstable() };
        assert_eq!(wsnapshot, u.next_snapshot(), "#{i}");
        // Not Go's: the port asks this without the copy.
        assert_eq!(wsnapshot.is_some(), u.has_next_snapshot(), "#{i}");
    }
}

#[test]
fn test_unstable_accept_in_progress() {
    // (entries, snapshot, offset_in_progress, snapshot_in_progress,
    //  woffset_in_progress, wsnapshot_in_progress)
    let tests: Vec<(Vec<pb::Entry>, Option<pb::Snapshot>, u64, bool, u64, bool)> = vec![
        (
            Vec::new(),
            None,
            5,     // no entries
            false, // snapshot not already in progress
            5,
            false,
        ),
        (
            index_terms(5, &[1]),
            None,
            5,     // entries not in progress
            false, // snapshot not already in progress
            6,
            false,
        ),
        (
            index_terms(5, &[1, 1]),
            None,
            5,     // entries not in progress
            false, // snapshot not already in progress
            7,
            false,
        ),
        (
            index_terms(5, &[1, 1]),
            None,
            6,     // in-progress to the first entry
            false, // snapshot not already in progress
            7,
            false,
        ),
        (
            index_terms(5, &[1, 1]),
            None,
            7,     // in-progress to the second entry
            false, // snapshot not already in progress
            7,
            false,
        ),
        // with snapshot
        (
            Vec::new(),
            Some(snap(4, 1)),
            5,     // no entries
            false, // snapshot not already in progress
            5,
            true,
        ),
        (
            index_terms(5, &[1]),
            Some(snap(4, 1)),
            5,     // entries not in progress
            false, // snapshot not already in progress
            6,
            true,
        ),
        (
            index_terms(5, &[1, 1]),
            Some(snap(4, 1)),
            5,     // entries not in progress
            false, // snapshot not already in progress
            7,
            true,
        ),
        (
            index_terms(5, &[1, 1]),
            Some(snap(4, 1)),
            6,     // in-progress to the first entry
            false, // snapshot not already in progress
            7,
            true,
        ),
        (
            index_terms(5, &[1, 1]),
            Some(snap(4, 1)),
            7,     // in-progress to the second entry
            false, // snapshot not already in progress
            7,
            true,
        ),
        (
            Vec::new(),
            Some(snap(4, 1)),
            5,    // entries not in progress
            true, // snapshot already in progress
            5,
            true,
        ),
        (
            index_terms(5, &[1]),
            Some(snap(4, 1)),
            5,    // entries not in progress
            true, // snapshot already in progress
            6,
            true,
        ),
        (
            index_terms(5, &[1, 1]),
            Some(snap(4, 1)),
            5,    // entries not in progress
            true, // snapshot already in progress
            7,
            true,
        ),
        (
            index_terms(5, &[1, 1]),
            Some(snap(4, 1)),
            6,    // in-progress to the first entry
            true, // snapshot already in progress
            7,
            true,
        ),
        (
            index_terms(5, &[1, 1]),
            Some(snap(4, 1)),
            7,    // in-progress to the second entry
            true, // snapshot already in progress
            7,
            true,
        ),
    ];

    for (
        i,
        (entries, snapshot, offset_in_progress, snapshot_in_progress, woffset_in_progress, wsnapshot_in_progress),
    ) in tests.into_iter().enumerate()
    {
        let mut u = Unstable { entries, snapshot, offset_in_progress, snapshot_in_progress, ..unstable() };
        u.accept_in_progress();
        assert_eq!(woffset_in_progress, u.offset_in_progress, "#{i}");
        assert_eq!(wsnapshot_in_progress, u.snapshot_in_progress, "#{i}");
    }
}

#[test]
fn test_unstable_stable_to() {
    // (entries, offset, offset_in_progress, snap, index, term,
    //  woffset, woffset_in_progress, wlen)
    type Case = (Vec<pb::Entry>, u64, u64, Option<pb::Snapshot>, u64, u64, u64, u64, usize);
    let tests: Vec<Case> = vec![
        (Vec::new(), 0, 0, None, 5, 1, 0, 0, 0),
        (
            index_terms(5, &[1]),
            5,
            6,
            None,
            5,
            1, // stable to the first entry
            6,
            6,
            0,
        ),
        (
            index_terms(5, &[1, 1]),
            5,
            6,
            None,
            5,
            1, // stable to the first entry
            6,
            6,
            1,
        ),
        (
            index_terms(5, &[1, 1]),
            5,
            7,
            None,
            5,
            1, // stable to the first entry and in-progress ahead
            6,
            7,
            1,
        ),
        (
            index_terms(6, &[2]),
            6,
            7,
            None,
            6,
            1, // stable to the first entry and term mismatch
            6,
            7,
            1,
        ),
        (
            index_terms(5, &[1]),
            5,
            6,
            None,
            4,
            1, // stable to old entry
            5,
            6,
            1,
        ),
        (
            index_terms(5, &[1]),
            5,
            6,
            None,
            4,
            2, // stable to old entry
            5,
            6,
            1,
        ),
        // with snapshot
        (
            index_terms(5, &[1]),
            5,
            6,
            Some(snap(4, 1)),
            5,
            1, // stable to the first entry
            6,
            6,
            0,
        ),
        (
            index_terms(5, &[1, 1]),
            5,
            6,
            Some(snap(4, 1)),
            5,
            1, // stable to the first entry
            6,
            6,
            1,
        ),
        (
            index_terms(5, &[1, 1]),
            5,
            7,
            Some(snap(4, 1)),
            5,
            1, // stable to the first entry and in-progress ahead
            6,
            7,
            1,
        ),
        (
            index_terms(6, &[2]),
            6,
            7,
            Some(snap(5, 1)),
            6,
            1, // stable to the first entry and term mismatch
            6,
            7,
            1,
        ),
        (
            index_terms(5, &[1]),
            5,
            6,
            Some(snap(4, 1)),
            4,
            1, // stable to snapshot
            5,
            6,
            1,
        ),
        (
            index_terms(5, &[2]),
            5,
            6,
            Some(snap(4, 2)),
            4,
            1, // stable to old entry
            5,
            6,
            1,
        ),
    ];

    for (i, (entries, offset, offset_in_progress, snapshot, index, term, woffset, woffset_in_progress, wlen)) in
        tests.into_iter().enumerate()
    {
        let mut u = Unstable { entries, offset, offset_in_progress, snapshot, ..unstable() };
        u.stable_to(EntryID { term, index });
        assert_eq!(woffset, u.offset, "#{i}");
        assert_eq!(woffset_in_progress, u.offset_in_progress, "#{i}");
        assert_eq!(wlen, u.entries.len(), "#{i}");
    }
}

#[test]
fn test_unstable_truncate_and_append() {
    // (entries, offset, offset_in_progress, snap, toappend,
    //  woffset, woffset_in_progress, wentries)
    type Case = (Vec<pb::Entry>, u64, u64, Option<pb::Snapshot>, Vec<pb::Entry>, u64, u64, Vec<pb::Entry>);
    let tests: Vec<Case> = vec![
        // append to the end
        (index_terms(5, &[1]), 5, 5, None, index_terms(6, &[1, 1]), 5, 5, index_terms(5, &[1, 1, 1])),
        (index_terms(5, &[1]), 5, 6, None, index_terms(6, &[1, 1]), 5, 6, index_terms(5, &[1, 1, 1])),
        // replace the unstable entries
        (index_terms(5, &[1]), 5, 5, None, index_terms(5, &[2, 2]), 5, 5, index_terms(5, &[2, 2])),
        (index_terms(5, &[1]), 5, 5, None, index_terms(4, &[2, 2, 2]), 4, 4, index_terms(4, &[2, 2, 2])),
        (index_terms(5, &[1]), 5, 6, None, index_terms(5, &[2, 2]), 5, 5, index_terms(5, &[2, 2])),
        // truncate the existing entries and append
        (index_terms(5, &[1, 1, 1]), 5, 5, None, index_terms(6, &[2]), 5, 5, index_terms(5, &[1, 2])),
        (index_terms(5, &[1, 1, 1]), 5, 5, None, index_terms(7, &[2, 2]), 5, 5, index_terms(5, &[1, 1, 2, 2])),
        (index_terms(5, &[1, 1, 1]), 5, 6, None, index_terms(6, &[2]), 5, 6, index_terms(5, &[1, 2])),
        (index_terms(5, &[1, 1, 1]), 5, 7, None, index_terms(6, &[2]), 5, 6, index_terms(5, &[1, 2])),
    ];

    for (i, (entries, offset, offset_in_progress, snapshot, toappend, woffset, woffset_in_progress, wentries)) in
        tests.into_iter().enumerate()
    {
        let mut u = Unstable { entries, offset, offset_in_progress, snapshot, ..unstable() };
        u.truncate_and_append(&toappend);
        assert_eq!(woffset, u.offset, "#{i}");
        assert_eq!(woffset_in_progress, u.offset_in_progress, "#{i}");
        assert_eq!(wentries, u.entries, "#{i}");
    }
}
