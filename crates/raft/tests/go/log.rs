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

//! Port of `log_test.go`. Its helpers are here too: `index(i).terms(...)` is
//! [`index_terms`], `index(i).termRange(...)` is [`index_term_range`], and
//! `mustTerm(...)` is `unwrap()`.

// Go's index helpers count by hand; so do these.
#![allow(clippy::explicit_counter_loop)]
// A table's row type is written once, where the table is.
#![allow(clippy::type_complexity)]

extern crate std;

use super::common::SharedStorage;
use crate::log::{new_log, new_log_with_size, RaftLog};
use crate::logger::{DiscardLogger, LoggerRef};
use crate::raft::noLimit;
use crate::raftpb as pb;
use crate::storage::{Error, MemoryStorage};
use crate::types::{pb_entry_id, EntryID, LogSlice};
use crate::util::{ents_size, EntryEncodingSize};
use alloc::sync::Arc;
use alloc::vec::Vec;
use core::panic::AssertUnwindSafe;
use std::panic::catch_unwind;

pub(crate) fn raft_logger() -> LoggerRef {
    Arc::new(DiscardLogger)
}

/// index is a helper type for generating slices of pb.Entry. The value of index
/// is the first entry index in the generated slices.
pub(crate) fn index_terms(i: u64, terms: &[u64]) -> Vec<pb::Entry> {
    let mut index = i;
    let mut entries = Vec::new();
    for &term in terms {
        entries.push(pb::Entry { term: Some(term), index: Some(index), ..Default::default() });
        index += 1;
    }
    entries
}

/// termRange generates a slice of to-from entries, at consecutive indices
/// starting from i, and consecutive terms in [from, to).
pub(crate) fn index_term_range(i: u64, from: u64, to: u64) -> Vec<pb::Entry> {
    let mut index = i;
    let mut entries = Vec::new();
    for term in from..to {
        entries.push(pb::Entry { term: Some(term), index: Some(index), r#type: Some(pb::EntryNormal), data: None });
        index += 1;
    }
    entries
}

/// Go's `&pb.Snapshot{Metadata: &pb.SnapshotMetadata{Index: index, Term: term}}`.
pub(crate) fn snap(index: u64, term: u64) -> pb::Snapshot {
    pb::Snapshot {
        metadata: Some(pb::SnapshotMetadata { index: Some(index), term: Some(term), ..Default::default() }),
        ..Default::default()
    }
}

fn log_with(previous_ents: &[pb::Entry]) -> RaftLog<MemoryStorage> {
    let mut raft_log = new_log(MemoryStorage::new(), raft_logger());
    raft_log.append(previous_ents);
    raft_log
}

#[test]
fn test_find_conflict() {
    let previous_ents = index_terms(1, &[1, 2, 3]);
    let tests: Vec<(Vec<pb::Entry>, u64)> = alloc::vec![
        (Vec::new(), 0),
        (index_terms(1, &[1, 2, 3]), 0),
        (index_terms(2, &[2, 3]), 0),
        (index_terms(3, &[3]), 0),
        (index_terms(1, &[1, 2, 3, 4, 4]), 4),
        (index_terms(2, &[2, 3, 4, 5]), 4),
        (index_terms(3, &[3, 4, 4]), 4),
        (index_terms(4, &[4, 4]), 4),
        (index_terms(1, &[4, 4]), 1),
        (index_terms(2, &[1, 4, 4]), 2),
        (index_terms(3, &[1, 2, 4, 4]), 3),
    ];

    for (i, (ents, wconflict)) in tests.iter().enumerate() {
        let raft_log = log_with(&previous_ents);
        assert_eq!(*wconflict, raft_log.find_conflict(ents), "#{i}");
    }
}

#[test]
fn test_find_conflict_by_term() {
    // Log starts from index 1.
    let a = index_terms(0, &[0, 2, 2, 5, 5, 5]);
    // Log with compacted entries.
    let b = index_terms(10, &[3, 3, 3, 4, 4, 4]);
    // (ents, index, term, want); ents[0] contains the (index, term) of the snapshot
    let tests: Vec<(&[pb::Entry], u64, u64, u64)> = alloc::vec![
        (&a, 100, 2, 100), // ErrUnavailable
        (&a, 5, 6, 5),
        (&a, 5, 5, 5),
        (&a, 5, 4, 2),
        (&a, 5, 2, 2),
        (&a, 5, 1, 0),
        (&a, 1, 2, 1),
        (&a, 1, 1, 0),
        (&a, 0, 0, 0),
        (&b, 30, 3, 30), // ErrUnavailable
        (&b, 14, 9, 14),
        (&b, 14, 4, 14),
        (&b, 14, 3, 12),
        (&b, 14, 2, 9),
        (&b, 11, 5, 11),
        (&b, 10, 5, 10),
        (&b, 10, 3, 10),
        (&b, 10, 2, 9),
        (&b, 9, 2, 9), // ErrCompacted
        (&b, 4, 2, 4), // ErrCompacted
        (&b, 0, 0, 0), // ErrCompacted
    ];

    for (i, (ents, index, term, want)) in tests.into_iter().enumerate() {
        let mut st = MemoryStorage::new();
        st.apply_snapshot(snap(ents[0].get_index(), ents[0].get_term())).unwrap();
        let mut l = new_log(st, raft_logger());
        l.append(&ents[1..]);

        let (index, term) = l.find_conflict_by_term(index, term);
        assert_eq!(want, index, "#{i}");
        let want_term = l.zero_term_on_out_of_bounds(l.term(index));
        assert_eq!(want_term, term, "#{i}");
    }
}

#[test]
fn test_is_up_to_date() {
    let previous_ents = index_terms(1, &[1, 2, 3]);
    let raft_log = log_with(&previous_ents);
    let li = raft_log.last_index();
    let tests = [
        // greater term, ignore lastIndex
        (li - 1, 4, true),
        (li, 4, true),
        (li + 1, 4, true),
        // smaller term, ignore lastIndex
        (li - 1, 2, false),
        (li, 2, false),
        (li + 1, 2, false),
        // equal term, equal or lager lastIndex wins
        (li - 1, 3, false),
        (li, 3, true),
        (li + 1, 3, true),
    ];

    for (i, (last_index, term, w_up_to_date)) in tests.iter().enumerate() {
        assert_eq!(*w_up_to_date, raft_log.is_up_to_date(EntryID { term: *term, index: *last_index }), "#{i}");
    }
}

#[test]
fn test_append() {
    let previous_ents = index_terms(1, &[1, 2]);
    let tests: Vec<(Vec<pb::Entry>, u64, Vec<pb::Entry>, u64)> = alloc::vec![
        (Vec::new(), 2, index_terms(1, &[1, 2]), 3),
        (index_terms(3, &[2]), 3, index_terms(1, &[1, 2, 2]), 3),
        // conflicts with index 1
        (index_terms(1, &[2]), 1, index_terms(1, &[2]), 1),
        // conflicts with index 2
        (index_terms(2, &[3, 3]), 3, index_terms(1, &[1, 3, 3]), 2),
    ];

    for (i, (ents, windex, wents, wunstable)) in tests.iter().enumerate() {
        let mut storage = MemoryStorage::new();
        storage.append(&previous_ents).unwrap();
        let mut raft_log = new_log(storage, raft_logger());
        assert_eq!(*windex, raft_log.append(ents), "#{i}");
        let g = raft_log.entries(1, noLimit).unwrap();
        assert_eq!(wents, &g, "#{i}");
        assert_eq!(*wunstable, raft_log.unstable.offset, "#{i}");
    }
}

/// TestLogMaybeAppend ensures:
/// If the given (index, term) matches with the existing log:
///  1. If an existing entry conflicts with a new one (same index
///     but different terms), delete the existing entry and all that
///     follow it
///     2.Append any new entries not already in the log
///
/// If the given (index, term) does not match with the existing log:
///
///     return false
#[test]
fn test_log_maybe_append() {
    let previous_ents = index_terms(1, &[1, 2, 3]);
    let lastindex: u64 = 3;
    let lastterm: u64 = 3;
    let commit: u64 = 1;
    let id = |term: u64, index: u64| EntryID { term, index };

    // (prev, committed, ents, wlasti, wappend, wcommit, wpanic)
    type Case = (EntryID, u64, Vec<pb::Entry>, u64, bool, u64, bool);
    let tests: Vec<Case> = alloc::vec![
        // not match: term is different
        (id(lastterm - 1, lastindex), lastindex, index_terms(lastindex + 1, &[4]), 0, false, commit, false),
        // not match: index out of bound
        (id(lastterm, lastindex + 1), lastindex, index_terms(lastindex + 2, &[4]), 0, false, commit, false),
        // match with the last existing entry
        (id(lastterm, lastindex), lastindex, Vec::new(), lastindex, true, lastindex, false),
        // do not increase commit higher than lastnewi
        (id(lastterm, lastindex), lastindex + 1, Vec::new(), lastindex, true, lastindex, false),
        // commit up to the commit in the message
        (id(lastterm, lastindex), lastindex - 1, Vec::new(), lastindex, true, lastindex - 1, false),
        // commit do not decrease
        (id(lastterm, lastindex), 0, Vec::new(), lastindex, true, commit, false),
        // commit do not decrease
        (id(0, 0), lastindex, Vec::new(), 0, true, commit, false),
        (id(lastterm, lastindex), lastindex, index_terms(lastindex + 1, &[4]), lastindex + 1, true, lastindex, false),
        (
            id(lastterm, lastindex),
            lastindex + 1,
            index_terms(lastindex + 1, &[4]),
            lastindex + 1,
            true,
            lastindex + 1,
            false
        ),
        // do not increase commit higher than lastnewi
        (
            id(lastterm, lastindex),
            lastindex + 2,
            index_terms(lastindex + 1, &[4]),
            lastindex + 1,
            true,
            lastindex + 1,
            false
        ),
        (
            id(lastterm, lastindex),
            lastindex + 2,
            index_terms(lastindex + 1, &[4, 4]),
            lastindex + 2,
            true,
            lastindex + 2,
            false
        ),
        // match with the entry in the middle
        (id(lastterm - 1, lastindex - 1), lastindex, index_terms(lastindex, &[4]), lastindex, true, lastindex, false),
        (
            id(lastterm - 2, lastindex - 2),
            lastindex,
            index_terms(lastindex - 1, &[4]),
            lastindex - 1,
            true,
            lastindex - 1,
            false
        ),
        // conflict with existing committed entry
        (
            id(lastterm - 3, lastindex - 3),
            lastindex,
            index_terms(lastindex - 2, &[4]),
            lastindex - 2,
            true,
            lastindex - 2,
            true
        ),
        (
            id(lastterm - 2, lastindex - 2),
            lastindex,
            index_terms(lastindex - 1, &[4, 4]),
            lastindex,
            true,
            lastindex,
            false
        ),
    ];

    for (i, (prev, committed, ents, wlasti, wappend, wcommit, wpanic)) in tests.iter().enumerate() {
        let app = LogSlice { term: 100, prev: *prev, entries: ents.clone() };
        assert_eq!(app.valid(), Ok(()), "#{i}");

        let mut raft_log = log_with(&previous_ents);
        raft_log.committed = commit;

        let res = catch_unwind(AssertUnwindSafe(|| {
            let got = raft_log.maybe_append(&app, *committed);
            assert_eq!((got.unwrap_or(0), got.is_some()), (*wlasti, *wappend), "#{i}");
            assert_eq!(*wcommit, raft_log.committed, "#{i}");
            if got.is_some() && !ents.is_empty() {
                let n = crate::num::len64(ents);
                let gents = raft_log.slice(raft_log.last_index() - n + 1, raft_log.last_index() + 1, noLimit).unwrap();
                assert_eq!(ents, &gents, "#{i}");
            }
        }));
        assert_eq!(res.is_err(), *wpanic, "#{i}");
    }
}

/// TestCompactionSideEffects ensures that all the log related functionality works correctly after
/// a compaction.
#[test]
fn test_compaction_side_effects() {
    // Populate the log with 1000 entries; 750 in stable storage and 250 in unstable.
    let last_index: u64 = 1000;
    let unstable_index: u64 = 750;
    let storage = SharedStorage::new();
    storage.ms().append(&index_term_range(1, 1, unstable_index + 1)).unwrap();
    let mut raft_log = new_log(storage.clone(), raft_logger());
    raft_log.append(&index_term_range(unstable_index + 1, unstable_index + 1, last_index + 1));

    assert!(raft_log.maybe_commit(raft_log.last_entry_id()));
    raft_log.applied_to(raft_log.committed, 0 /* size */);

    let offset: u64 = 500;
    storage.ms().compact(offset).unwrap();
    assert_eq!(last_index, raft_log.last_index());

    for j in offset..=raft_log.last_index() {
        assert_eq!(j, raft_log.term(j).unwrap());
    }

    for j in offset..=raft_log.last_index() {
        assert!(raft_log.match_term(EntryID { term: j, index: j }));
    }

    let unstable_ents = raft_log.next_unstable_ents();
    assert_eq!(250, unstable_ents.len());
    assert_eq!(751, unstable_ents[0].get_index());

    let prev = raft_log.last_index();
    raft_log.append(&index_terms(prev + 1, &[prev + 1]));
    assert_eq!(prev + 1, raft_log.last_index());

    let ents = raft_log.entries(raft_log.last_index(), noLimit).unwrap();
    assert_eq!(1, ents.len());
}

/// The log that four tests below start from: a snapshot at index 3, the entries
/// 4 to 6 with the first of them stable, and 5 committed.
fn log_committed_to_5(ents: &[pb::Entry], max_size: EntryEncodingSize) -> RaftLog<MemoryStorage> {
    let mut storage = MemoryStorage::new();
    storage.apply_snapshot(snap(3, 1)).unwrap();
    storage.append(&ents[..1]).unwrap();

    let mut raft_log = new_log_with_size(storage, raft_logger(), max_size);
    raft_log.append(ents);
    raft_log.stable_to(EntryID { term: 1, index: 4 });
    raft_log.maybe_commit(EntryID { term: 1, index: 5 });
    raft_log
}

#[test]
fn test_has_next_committed_ents() {
    let ents = index_terms(4, &[1, 1, 1]);
    // (applied, applying, allow_unstable, paused, snap, whas_next)
    let tests = [
        (3, 3, true, false, false, true),
        (3, 4, true, false, false, true),
        (3, 5, true, false, false, false),
        (4, 4, true, false, false, true),
        (4, 5, true, false, false, false),
        (5, 5, true, false, false, false),
        // Don't allow unstable entries.
        (3, 3, false, false, false, true),
        (3, 4, false, false, false, false),
        (3, 5, false, false, false, false),
        (4, 4, false, false, false, false),
        (4, 5, false, false, false, false),
        (5, 5, false, false, false, false),
        // Paused.
        (3, 3, true, true, false, false),
        // With snapshot.
        (3, 3, true, false, true, false),
    ];
    for (i, (applied, applying, allow_unstable, paused, with_snap, whas_next)) in tests.into_iter().enumerate() {
        let mut raft_log = log_committed_to_5(&ents, noLimit);
        raft_log.applied_to(applied, 0 /* size */);
        raft_log.accept_applying(applying, 0 /* size */, allow_unstable);
        raft_log.applying_ents_paused = paused;
        if with_snap {
            raft_log.restore(&snap(4, 1));
        }
        assert_eq!(whas_next, raft_log.has_next_committed_ents(allow_unstable), "#{i}");
    }
}

#[test]
fn test_next_committed_ents() {
    let ents = index_terms(4, &[1, 1, 1]);
    // (applied, applying, allow_unstable, paused, snap, wents)
    let tests: Vec<(u64, u64, bool, bool, bool, &[pb::Entry])> = alloc::vec![
        (3, 3, true, false, false, &ents[..2]),
        (3, 4, true, false, false, &ents[1..2]),
        (3, 5, true, false, false, &[]),
        (4, 4, true, false, false, &ents[1..2]),
        (4, 5, true, false, false, &[]),
        (5, 5, true, false, false, &[]),
        // Don't allow unstable entries.
        (3, 3, false, false, false, &ents[..1]),
        (3, 4, false, false, false, &[]),
        (3, 5, false, false, false, &[]),
        (4, 4, false, false, false, &[]),
        (4, 5, false, false, false, &[]),
        (5, 5, false, false, false, &[]),
        // Paused.
        (3, 3, true, true, false, &[]),
        // With snapshot.
        (3, 3, true, false, true, &[]),
    ];
    for (i, (applied, applying, allow_unstable, paused, with_snap, wents)) in tests.into_iter().enumerate() {
        let mut raft_log = log_committed_to_5(&ents, noLimit);
        raft_log.applied_to(applied, 0 /* size */);
        raft_log.accept_applying(applying, 0 /* size */, allow_unstable);
        raft_log.applying_ents_paused = paused;
        if with_snap {
            raft_log.restore(&snap(4, 1));
        }
        assert_eq!(wents, raft_log.next_committed_ents(allow_unstable), "#{i}");
    }
}

#[test]
fn test_accept_applying() {
    let max_size: EntryEncodingSize = 100;
    let ents = index_terms(4, &[1, 1, 1]);
    // (index, allow_unstable, size, wpaused)
    let tests = [
        (3, true, max_size - 1, true),
        (3, true, max_size, true),
        (3, true, max_size + 1, true),
        (4, true, max_size - 1, true),
        (4, true, max_size, true),
        (4, true, max_size + 1, true),
        (5, true, max_size - 1, false),
        (5, true, max_size, true),
        (5, true, max_size + 1, true),
        // Don't allow unstable entries.
        (3, false, max_size - 1, true),
        (3, false, max_size, true),
        (3, false, max_size + 1, true),
        (4, false, max_size - 1, false),
        (4, false, max_size, true),
        (4, false, max_size + 1, true),
        (5, false, max_size - 1, false),
        (5, false, max_size, true),
        (5, false, max_size + 1, true),
    ];
    for (i, (index, allow_unstable, size, wpaused)) in tests.into_iter().enumerate() {
        let mut raft_log = log_committed_to_5(&ents, max_size);
        raft_log.applied_to(3, 0 /* size */);

        raft_log.accept_applying(index, size, allow_unstable);
        assert_eq!(wpaused, raft_log.applying_ents_paused, "#{i}");
    }
}

#[test]
fn test_applied_to() {
    let max_size: EntryEncodingSize = 100;
    let overshoot: EntryEncodingSize = 5;
    let ents = index_terms(4, &[1, 1, 1]);
    // (index, size, wapplying_size, wpaused)
    let tests = [
        // Apply some of in-progress entries (applying = 5 below).
        (4, overshoot - 1, max_size + 1, true),
        (4, overshoot, max_size, true),
        (4, overshoot + 1, max_size - 1, false),
        // Apply all of in-progress entries.
        (5, overshoot - 1, max_size + 1, true),
        (5, overshoot, max_size, true),
        (5, overshoot + 1, max_size - 1, false),
        // Apply all of outstanding bytes.
        (4, max_size + overshoot, 0, false),
        // Apply more than outstanding bytes.
        // Incorrect accounting doesn't underflow applyingSize.
        (4, max_size + overshoot + 1, 0, false),
    ];
    for (i, (index, size, wapplying_size, wpaused)) in tests.into_iter().enumerate() {
        let mut raft_log = log_committed_to_5(&ents, max_size);
        raft_log.applied_to(3, 0 /* size */);
        raft_log.accept_applying(5, max_size + overshoot, false /* allowUnstable */);

        raft_log.applied_to(index, size);
        assert_eq!(index, raft_log.applied, "#{i}");
        assert_eq!(5, raft_log.applying, "#{i}");
        assert_eq!(wapplying_size, raft_log.applying_ents_size, "#{i}");
        assert_eq!(wpaused, raft_log.applying_ents_paused, "#{i}");
    }
}

/// TestNextUnstableEnts ensures unstableEntries returns the unstable part of the
/// entries correctly.
#[test]
fn test_next_unstable_ents() {
    let previous_ents = index_terms(1, &[1, 2]);
    // (unstable: the position in previous_ents where the unstable part starts, wents)
    let tests: [(usize, &[pb::Entry]); 2] = [(3, &[]), (1, &previous_ents)];

    for (i, (unstable, wents)) in tests.into_iter().enumerate() {
        // append stable entries to storage
        let mut storage = MemoryStorage::new();
        storage.append(&previous_ents[..unstable - 1]).unwrap();

        // append unstable entries to raftlog
        let mut raft_log = new_log(storage, raft_logger());
        raft_log.append(&previous_ents[unstable - 1..]);

        let ents = raft_log.next_unstable_ents().to_vec();
        if let Some(last) = ents.last() {
            raft_log.stable_to(pb_entry_id(last));
        }
        assert_eq!(wents, ents, "#{i}");
        assert_eq!(previous_ents[previous_ents.len() - 1].get_index() + 1, raft_log.unstable.offset, "#{i}");
    }
}

#[test]
fn test_commit_to() {
    let previous_ents = index_terms(1, &[1, 2, 3]);
    let commit: u64 = 2;
    // (commit, wcommit, wpanic)
    let tests = [
        (3, 3, false),
        (1, 2, false), // never decrease
        (4, 0, true),  // commit out of range -> panic
    ];
    for (i, (to, wcommit, wpanic)) in tests.into_iter().enumerate() {
        let mut raft_log = log_with(&previous_ents);
        raft_log.committed = commit;
        let res = catch_unwind(AssertUnwindSafe(|| raft_log.commit_to(to)));
        assert_eq!(wpanic, res.is_err(), "#{i}");
        if !wpanic {
            assert_eq!(wcommit, raft_log.committed, "#{i}");
        }
    }
}

#[test]
fn test_stable_to() {
    // (stablei, stablet, wunstable)
    let tests = [
        (1, 1, 2),
        (2, 2, 3),
        (2, 1, 1), // bad term
        (3, 1, 1), // bad index
    ];
    for (i, (stablei, stablet, wunstable)) in tests.into_iter().enumerate() {
        let mut raft_log = log_with(&index_terms(1, &[1, 2]));
        raft_log.stable_to(EntryID { term: stablet, index: stablei });
        assert_eq!(wunstable, raft_log.unstable.offset, "#{i}");
    }
}

#[test]
fn test_stable_to_with_snap() {
    let (snapi, snapt): (u64, u64) = (5, 2);
    let nil = Vec::new;
    // (stablei, stablet, new_ents, wunstable)
    let tests: Vec<(u64, u64, Vec<pb::Entry>, u64)> = alloc::vec![
        (snapi + 1, snapt, nil(), snapi + 1),
        (snapi, snapt, nil(), snapi + 1),
        (snapi - 1, snapt, nil(), snapi + 1),
        //
        (snapi + 1, snapt + 1, nil(), snapi + 1),
        (snapi, snapt + 1, nil(), snapi + 1),
        (snapi - 1, snapt + 1, nil(), snapi + 1),
        //
        (snapi + 1, snapt, index_terms(snapi + 1, &[snapt]), snapi + 2),
        (snapi, snapt, index_terms(snapi + 1, &[snapt]), snapi + 1),
        (snapi - 1, snapt, index_terms(snapi + 1, &[snapt]), snapi + 1),
        //
        (snapi + 1, snapt + 1, index_terms(snapi + 1, &[snapt]), snapi + 1),
        (snapi, snapt + 1, index_terms(snapi + 1, &[snapt]), snapi + 1),
        (snapi - 1, snapt + 1, index_terms(snapi + 1, &[snapt]), snapi + 1),
    ];
    for (i, (stablei, stablet, new_ents, wunstable)) in tests.into_iter().enumerate() {
        let mut s = MemoryStorage::new();
        s.apply_snapshot(snap(snapi, snapt)).unwrap();
        let mut raft_log = new_log(s, raft_logger());
        raft_log.append(&new_ents);
        raft_log.stable_to(EntryID { term: stablet, index: stablei });
        assert_eq!(wunstable, raft_log.unstable.offset, "#{i}");
    }
}

/// TestCompaction ensures that the number of log entries is correct after compactions.
#[test]
fn test_compaction() {
    // (last_index, compact, wleft, wallow); Go writes -1 for a wleft that is
    // never read, which is None here.
    type Case = (u64, Vec<u64>, Vec<Option<usize>>, bool);
    let tests: Vec<Case> = alloc::vec![
        // out of upper bound
        (1000, alloc::vec![1001], alloc::vec![None], false),
        (1000, alloc::vec![300, 500, 800, 900], alloc::vec![Some(700), Some(500), Some(200), Some(100)], true),
        // out of lower bound
        (1000, alloc::vec![300, 299], alloc::vec![Some(700), None], false),
    ];

    for (i, (last_index, compact, wleft, wallow)) in tests.into_iter().enumerate() {
        let storage = SharedStorage::new();
        storage.ms().append(&index_term_range(1, 1, last_index + 1)).unwrap();
        let mut raft_log = new_log(storage.clone(), raft_logger());
        raft_log.maybe_commit(EntryID { term: 0, index: last_index }); // TODO(pav-kv): this is a no-op

        raft_log.applied_to(raft_log.committed, 0 /* size */);
        for (j, (&c, wleft)) in compact.iter().zip(&wleft).enumerate() {
            match catch_unwind(AssertUnwindSafe(|| storage.ms().compact(c))) {
                // A panic ends the row, as in Go.
                Err(_) => {
                    assert!(!wallow, "#{i}.{j}");
                    break;
                }
                Ok(Err(_)) => assert!(!wallow, "#{i}.{j}"),
                Ok(Ok(())) => assert_eq!(*wleft, Some(raft_log.all_entries().len()), "#{i}.{j}"),
            }
        }
    }
}

#[test]
fn test_log_restore() {
    let index: u64 = 1000;
    let term: u64 = 1000;
    let mut storage = MemoryStorage::new();
    storage.apply_snapshot(snap(index, term)).unwrap();
    let raft_log = new_log(storage, raft_logger());

    assert_eq!(0, raft_log.all_entries().len());
    assert_eq!(index + 1, raft_log.first_index());
    assert_eq!(index, raft_log.committed);
    assert_eq!(index + 1, raft_log.unstable.offset);
    assert_eq!(term, raft_log.term(index).unwrap());
}

#[test]
fn test_is_out_of_bounds() {
    let offset: u64 = 100;
    let num: u64 = 100;
    let mut storage = MemoryStorage::new();
    storage
        .apply_snapshot(pb::Snapshot {
            metadata: Some(pb::SnapshotMetadata { index: Some(offset), ..Default::default() }),
            ..Default::default()
        })
        .unwrap();
    let mut l = new_log(storage, raft_logger());
    l.append(&index_term_range(offset + 1, offset + 1, offset + num + 1));

    let first = offset + 1;
    // (lo, hi, wpanic, w_err_compacted)
    let tests = [
        (first - 2, first + 1, false, true),
        (first - 1, first + 1, false, true),
        (first, first, false, false),
        (first + num / 2, first + num / 2, false, false),
        (first + num - 1, first + num - 1, false, false),
        (first + num, first + num, false, false),
        (first + num, first + num + 1, true, false),
        (first + num + 1, first + num + 1, true, false),
    ];

    for (i, (lo, hi, wpanic, w_err_compacted)) in tests.into_iter().enumerate() {
        let res = catch_unwind(AssertUnwindSafe(|| l.must_check_out_of_bounds(lo, hi)));
        assert_eq!(wpanic, res.is_err(), "#{i}");
        if let Ok(err) = res {
            assert_eq!(if w_err_compacted { Err(Error::Compacted) } else { Ok(()) }, err, "#{i}");
        }
    }
}

#[test]
fn test_term() {
    let offset: u64 = 100;
    let num: u64 = 100;

    let mut storage = MemoryStorage::new();
    storage.apply_snapshot(snap(offset, 1)).unwrap();
    let mut l = new_log(storage, raft_logger());
    l.append(&index_term_range(offset + 1, 1, num));

    // (idx, term or err)
    let tests = [
        (offset - 1, Err(Error::Compacted)),
        (offset, Ok(1)),
        (offset + num / 2, Ok(num / 2)),
        (offset + num - 1, Ok(num - 1)),
        (offset + num, Err(Error::Unavailable)),
    ];
    for (i, (idx, want)) in tests.into_iter().enumerate() {
        assert_eq!(want, l.term(idx), "#{i}");
    }
}

#[test]
fn test_term_with_unstable_snapshot() {
    let storagesnapi: u64 = 100;
    let unstablesnapi = storagesnapi + 5;

    let mut storage = MemoryStorage::new();
    storage.apply_snapshot(snap(storagesnapi, 1)).unwrap();
    let mut l = new_log(storage, raft_logger());
    l.restore(&snap(unstablesnapi, 1));

    // (idx, term or err)
    let tests = [
        // cannot get term from storage
        (storagesnapi, Err(Error::Compacted)),
        // cannot get term from the gap between storage ents and unstable snapshot
        (storagesnapi + 1, Err(Error::Compacted)),
        (unstablesnapi - 1, Err(Error::Compacted)),
        // get term from unstable snapshot index
        (unstablesnapi, Ok(1)),
        // the log beyond the unstable snapshot is empty
        (unstablesnapi + 1, Err(Error::Unavailable)),
    ];
    for (i, (idx, want)) in tests.into_iter().enumerate() {
        assert_eq!(want, l.term(idx), "#{i}");
    }
}

#[test]
fn test_slice() {
    let offset: u64 = 100;
    let num: u64 = 100;
    let last = offset + num;
    let half = offset + num / 2;
    let halfe = pb::Entry { index: Some(half), term: Some(half), r#type: Some(pb::EntryNormal), data: None };
    let sz = halfe.size();

    let entries = |from: u64, to: u64| -> Vec<pb::Entry> { index_term_range(from, from, to) };

    let mut storage = MemoryStorage::new();
    storage
        .apply_snapshot(pb::Snapshot {
            metadata: Some(pb::SnapshotMetadata { index: Some(offset), ..Default::default() }),
            ..Default::default()
        })
        .unwrap();
    storage.append(&entries(offset + 1, half)).unwrap();
    let mut l = new_log(storage, raft_logger());
    l.append(&entries(half, last));

    let nil = Vec::new;
    // (lo, hi, lim, w, wpanic)
    let tests: Vec<(u64, u64, u64, Vec<pb::Entry>, bool)> = alloc::vec![
        // ErrCompacted.
        (offset - 1, offset + 1, noLimit, nil(), false),
        (offset, offset + 1, noLimit, nil(), false),
        // panics
        (half, half - 1, noLimit, nil(), true), // lo and hi inversion
        (last, last + 1, noLimit, nil(), true), // hi is out of bounds
        // No limit.
        (offset + 1, offset + 1, noLimit, nil(), false),
        (offset + 1, half - 1, noLimit, entries(offset + 1, half - 1), false),
        (offset + 1, half, noLimit, entries(offset + 1, half), false),
        (offset + 1, half + 1, noLimit, entries(offset + 1, half + 1), false),
        (offset + 1, last, noLimit, entries(offset + 1, last), false),
        (half - 1, half, noLimit, entries(half - 1, half), false),
        (half - 1, half + 1, noLimit, entries(half - 1, half + 1), false),
        (half - 1, last, noLimit, entries(half - 1, last), false),
        (half, half + 1, noLimit, entries(half, half + 1), false),
        (half, last, noLimit, entries(half, last), false),
        (last - 1, last, noLimit, entries(last - 1, last), false),
        // At least one entry is always returned.
        (offset + 1, last, 0, entries(offset + 1, offset + 2), false),
        (half - 1, half + 1, 0, entries(half - 1, half), false),
        (half, last, 0, entries(half, half + 1), false),
        (half + 1, last, 0, entries(half + 1, half + 2), false),
        // Low limit.
        (offset + 1, last, sz - 1, entries(offset + 1, offset + 2), false),
        (half - 1, half + 1, sz - 1, entries(half - 1, half), false),
        (half, last, sz - 1, entries(half, half + 1), false),
        // Just enough for one limit.
        (offset + 1, last, sz, entries(offset + 1, offset + 2), false),
        (half - 1, half + 1, sz, entries(half - 1, half), false),
        (half, last, sz, entries(half, half + 1), false),
        // Not enough for two limit.
        (offset + 1, last, sz + 1, entries(offset + 1, offset + 2), false),
        (half - 1, half + 1, sz + 1, entries(half - 1, half), false),
        (half, last, sz + 1, entries(half, half + 1), false),
        // Enough for two limit.
        (offset + 1, last, sz * 2, entries(offset + 1, offset + 3), false),
        (half - 2, half + 1, sz * 2, entries(half - 2, half), false),
        (half - 1, half + 1, sz * 2, entries(half - 1, half + 1), false),
        (half, last, sz * 2, entries(half, half + 2), false),
        // Not enough for three.
        (half - 2, half + 1, sz * 3 - 1, entries(half - 2, half), false),
        // Enough for three.
        (half - 1, half + 2, sz * 3, entries(half - 1, half + 2), false),
    ];

    for (i, (lo, hi, lim, w, wpanic)) in tests.iter().enumerate() {
        let res = catch_unwind(AssertUnwindSafe(|| {
            let g = l.slice(*lo, *hi, *lim);
            assert!(!(*lo <= offset && g != Err(Error::Compacted)), "#{i}");
            assert!(!(*lo > offset && g.is_err()), "#{i}");
            assert_eq!(w, &g.unwrap_or_default(), "#{i}");
        }));
        assert_eq!(res.is_err(), *wpanic, "#{i}");
    }
}

#[test]
fn test_scan() {
    let offset: u64 = 47;
    let num: u64 = 20;
    let last = offset + num;
    let half = offset + num / 2;
    let entries = |from: u64, to: u64| -> Vec<pb::Entry> { index_term_range(from, from, to) };
    let entry_size = ents_size(&entries(half, half + 1));

    let mut storage = MemoryStorage::new();
    storage
        .apply_snapshot(pb::Snapshot {
            metadata: Some(pb::SnapshotMetadata { index: Some(offset), ..Default::default() }),
            ..Default::default()
        })
        .unwrap();
    storage.append(&entries(offset + 1, half)).unwrap();
    let mut l = new_log(storage, raft_logger());
    l.append(&entries(half, last));

    // Test that scan() returns the same entries as slice(), on all inputs.
    for page_size in [0, 1, 10, 100, entry_size, entry_size + 1] {
        for lo in offset + 1..last {
            for hi in lo..=last {
                let mut got: Vec<pb::Entry> = Vec::new();
                l.scan(lo, hi, page_size, |e| {
                    got.extend_from_slice(e);
                    assert!(e.len() == 1 || ents_size(e) <= page_size);
                    Ok(())
                })
                .unwrap();
                let want = l.slice(lo, hi, noLimit).unwrap();
                assert_eq!(want, got, "scan() and slice() mismatch on [{lo}, {hi}) @ {page_size}");
            }
        }
    }

    // Test that the callback error is propagated to the caller.
    let mut iters = 0;
    let err = l.scan(offset + 1, half, 0, |_| {
        iters += 1;
        if iters == 2 {
            return Err(Error::Break);
        }
        Ok(())
    });
    assert_eq!(Err(Error::Break), err);
    assert_eq!(2, iters);

    // Test that we max out the limit, and not just always return a single entry.
    // NB: this test works only because the requested range length is even.
    l.scan(offset + 1, offset + 11, entry_size * 2, |ents| {
        assert_eq!(2, ents.len());
        assert_eq!(entry_size * 2, ents_size(ents));
        Ok(())
    })
    .unwrap();
}
