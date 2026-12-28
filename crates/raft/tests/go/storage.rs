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

//! Port of `storage_test.go`. Go's `&MemoryStorage{ents: ents}` is
//! `SharedStorage::with_ents`.

// A table's row type is written once, where the table is.
#![allow(clippy::type_complexity)]

use super::common::{index_terms, require_equal_entries, SharedStorage};
use crate::raftpb as pb;
use crate::storage::{Error, MemoryStorage, Storage};
use alloc::vec;
use alloc::vec::Vec;

/// A snapshot with `data` as its bytes and the voters 1, 2 and 3.
fn data_snap(index: Option<u64>, term: Option<u64>) -> pb::Snapshot {
    let cs = pb::ConfState { voters: vec![1, 2, 3], ..Default::default() };
    pb::Snapshot {
        data: Some(b"data".to_vec()),
        metadata: Some(pb::SnapshotMetadata { conf_state: Some(cs), index, term }),
    }
}

#[test]
fn test_storage_term() {
    let ents = index_terms(3, &[3, 4, 5]);
    // (i, wterm or werr). Go's wpanic is false in every row.
    let tests = [(2, Err(Error::Compacted)), (3, Ok(3)), (4, Ok(4)), (5, Ok(5)), (6, Err(Error::Unavailable))];

    for (i, want) in tests {
        let s = SharedStorage::with_ents(ents.clone());
        assert_eq!(want, s.term(i), "term({i})");
    }
}

#[test]
fn test_storage_entries() {
    let ents = index_terms(3, &[3, 4, 5, 6]);
    let sizes: Vec<u64> = ents.iter().map(pb::Entry::size).collect();
    // (lo, hi, maxsize, wentries or werr)
    let tests: Vec<(u64, u64, u64, Result<Vec<pb::Entry>, Error>)> = vec![
        (2, 6, u64::MAX, Err(Error::Compacted)),
        (3, 4, u64::MAX, Err(Error::Compacted)),
        (4, 5, u64::MAX, Ok(index_terms(4, &[4]))),
        (4, 6, u64::MAX, Ok(index_terms(4, &[4, 5]))),
        (4, 7, u64::MAX, Ok(index_terms(4, &[4, 5, 6]))),
        // even if maxsize is zero, the first entry should be returned
        (4, 7, 0, Ok(index_terms(4, &[4]))),
        // limit to 2
        (4, 7, sizes[1] + sizes[2], Ok(index_terms(4, &[4, 5]))),
        // limit to 2
        (4, 7, sizes[1] + sizes[2] + sizes[3] / 2, Ok(index_terms(4, &[4, 5]))),
        (4, 7, sizes[1] + sizes[2] + sizes[3] - 1, Ok(index_terms(4, &[4, 5]))),
        // all
        (4, 7, sizes[1] + sizes[2] + sizes[3], Ok(index_terms(4, &[4, 5, 6]))),
    ];

    for (i, (lo, hi, maxsize, want)) in tests.into_iter().enumerate() {
        let s = SharedStorage::with_ents(ents.clone());
        assert_eq!(want, s.entries(lo, hi, maxsize), "#{i}");
    }
}

#[test]
fn test_storage_last_index() {
    let s = SharedStorage::with_ents(index_terms(3, &[3, 4, 5]));

    assert_eq!(Ok(5), s.last_index());

    s.ms().append(&index_terms(6, &[5])).unwrap();
    assert_eq!(Ok(6), s.last_index());
}

#[test]
fn test_storage_first_index() {
    let s = SharedStorage::with_ents(index_terms(3, &[3, 4, 5]));

    assert_eq!(Ok(4), s.first_index());

    s.ms().compact(4).unwrap();
    assert_eq!(Ok(5), s.first_index());
}

#[test]
fn test_storage_compact() {
    let ents = index_terms(3, &[3, 4, 5]);
    // (i, werr, windex, wterm, wlen)
    let tests = [
        (2, Err(Error::Compacted), 3, 3, 3),
        (3, Err(Error::Compacted), 3, 3, 3),
        (4, Ok(()), 4, 4, 2),
        (5, Ok(()), 5, 5, 1),
    ];

    for (i, werr, windex, wterm, wlen) in tests {
        let s = SharedStorage::with_ents(ents.clone());
        assert_eq!(werr, s.ms().compact(i), "compact({i})");
        assert_eq!(windex, s.ms().ents[0].get_index(), "compact({i})");
        assert_eq!(wterm, s.ms().ents[0].get_term(), "compact({i})");
        assert_eq!(wlen, s.ms().ents.len(), "compact({i})");
    }
}

#[test]
fn test_storage_create_snapshot() {
    let ents = index_terms(3, &[3, 4, 5]);
    let cs = pb::ConfState { voters: vec![1, 2, 3], ..Default::default() };
    let data = b"data".to_vec();

    // (i, wsnap or werr)
    let tests = [(4, Ok(data_snap(Some(4), Some(4)))), (5, Ok(data_snap(Some(5), Some(5))))];

    for (i, want) in tests {
        let s = SharedStorage::with_ents(ents.clone());
        assert_eq!(want, s.ms().create_snapshot(i, Some(&cs), Some(data.clone())), "create_snapshot({i})");
    }
}

#[test]
fn test_storage_append() {
    let ents = index_terms(3, &[3, 4, 5]);
    // (entries, wentries). Go's werr is nil in every row.
    let tests: Vec<(Vec<pb::Entry>, Vec<pb::Entry>)> = vec![
        (index_terms(1, &[1, 2]), index_terms(3, &[3, 4, 5])),
        (index_terms(3, &[3, 4, 5]), index_terms(3, &[3, 4, 5])),
        (index_terms(3, &[3, 6, 6]), index_terms(3, &[3, 6, 6])),
        (index_terms(3, &[3, 4, 5, 5]), index_terms(3, &[3, 4, 5, 5])),
        // Truncate incoming entries, truncate the existing entries and append.
        (index_terms(2, &[3, 3, 5]), index_terms(3, &[3, 5])),
        // Truncate the existing entries and append.
        (index_terms(4, &[5]), index_terms(3, &[3, 5])),
        // Direct append.
        (index_terms(6, &[5]), index_terms(3, &[3, 4, 5, 5])),
    ];

    for (i, (entries, wentries)) in tests.into_iter().enumerate() {
        let s = SharedStorage::with_ents(ents.clone());
        assert_eq!(Ok(()), s.ms().append(&entries), "#{i}");
        require_equal_entries(&wentries, &s.ms().ents);
    }
}

#[test]
fn test_storage_apply_snapshot() {
    // (name, snapshots, expected)
    let test_cases = [
        ("normal case", vec![data_snap(Some(4), Some(4))], Ok(())),
        (
            "snapshot out of date",
            vec![data_snap(Some(4), Some(4)), data_snap(Some(3), Some(3))],
            Err(Error::SnapOutOfDate),
        ),
        ("bootstrap with confState", vec![data_snap(None, None)], Ok(())),
    ];

    for (name, snapshots, expected) in test_cases {
        let mut s = MemoryStorage::new();
        let mut err = Ok(());
        for sn in snapshots {
            err = s.apply_snapshot(sn);
        }
        assert_eq!(expected, err, "{name}");
    }
}
