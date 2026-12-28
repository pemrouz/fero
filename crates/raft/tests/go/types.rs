// Copyright 2024 The etcd Authors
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

//! Port of `types_test.go`.

use crate::raftpb as pb;
use crate::types::{pb_entry_id, EntryID, LogSlice};
use alloc::vec;
use alloc::vec::Vec;

#[test]
fn test_entry_id() {
    // Some obvious checks first.
    assert_eq!(EntryID { term: 5, index: 10 }, EntryID { term: 5, index: 10 });
    assert_ne!(EntryID { term: 4, index: 10 }, EntryID { term: 5, index: 10 });
    assert_ne!(EntryID { term: 5, index: 9 }, EntryID { term: 5, index: 10 });

    let tests = [
        (pb::Entry::default(), EntryID { term: 0, index: 0 }),
        (
            pb::Entry { term: Some(1), index: Some(2), data: Some(b"data".to_vec().into()), ..Default::default() },
            EntryID { term: 1, index: 2 },
        ),
        (pb::Entry { term: Some(10), index: Some(123), ..Default::default() }, EntryID { term: 10, index: 123 }),
    ];
    for (entry, want) in tests {
        assert_eq!(want, pb_entry_id(&entry));
    }
}

#[test]
fn test_log_slice() {
    let id = |index: u64, term: u64| EntryID { term, index };
    let e = |index: u64, term: u64| pb::Entry { term: Some(term), index: Some(index), ..Default::default() };
    // (term, prev, entries, last), where a last of None is Go's notOk
    let tests: Vec<(u64, EntryID, Vec<pb::Entry>, Option<EntryID>)> = vec![
        // Empty "dummy" slice, starting at (0, 0) origin of the log.
        (0, EntryID::default(), vec![], Some(id(0, 0))),
        // Empty slice with a given prev ID. Valid only if term >= prev.term.
        (0, id(123, 10), vec![], None),
        (9, id(123, 10), vec![], None),
        (10, id(123, 10), vec![], Some(id(123, 10))),
        (11, id(123, 10), vec![], Some(id(123, 10))),
        // A single entry.
        (0, EntryID::default(), vec![e(1, 1)], None),
        (1, EntryID::default(), vec![e(1, 1)], Some(id(1, 1))),
        (2, EntryID::default(), vec![e(1, 1)], Some(id(1, 1))),
        // Multiple entries.
        (2, EntryID::default(), vec![e(2, 1), e(3, 1), e(4, 2)], None),
        (1, id(1, 1), vec![e(2, 1), e(3, 1), e(4, 2)], None),
        (2, id(1, 1), vec![e(2, 1), e(3, 1), e(4, 2)], Some(id(4, 2))),
        // First entry inconsistent with prev.
        (10, id(123, 5), vec![e(111, 5)], None),
        (10, id(123, 5), vec![e(124, 4)], None),
        (10, id(123, 5), vec![e(234, 6)], None),
        (10, id(123, 5), vec![e(124, 6)], Some(id(124, 6))),
        // Inconsistent entries.
        (10, id(12, 2), vec![e(13, 2), e(12, 2)], None),
        (10, id(12, 2), vec![e(13, 2), e(15, 2)], None),
        (10, id(12, 2), vec![e(13, 2), e(14, 1)], None),
        (10, id(12, 2), vec![e(13, 2), e(14, 3)], Some(id(14, 3))),
    ];
    for (i, (term, prev, entries, want)) in tests.into_iter().enumerate() {
        let s = LogSlice { term, prev, entries };
        assert_eq!(want.is_none(), s.valid().is_err(), "#{i}");
        if let Some(want) = want {
            let last = s.last_entry_id();
            assert_eq!(want, last, "#{i}");
            assert_eq!(last.index, s.last_index(), "#{i}");
        }
    }
}
