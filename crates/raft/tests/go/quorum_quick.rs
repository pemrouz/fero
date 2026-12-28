// Copyright 2019 The etcd Authors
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

//! Port of `quorum/quick_test.go`. Go's `quick` package draws from a source it
//! seeds by the clock; here the seed is fixed.

use super::common::{rand_intn, rand_perm};
use crate::num::{ix, len64};
use crate::quorum::{AckedIndexer, Index, MajorityConfig, MapAckIndexer};
use crate::seeded::Seeded;
use alloc::collections::BTreeMap;
use alloc::vec::Vec;

/// TestQuick uses quickcheck to heuristically assert that the main
/// implementation of (MajorityConfig).CommittedIndex agrees with a "dumb"
/// alternative version.
#[test]
fn test_quick() {
    const MAX_COUNT: u64 = 50000;
    let rand = Seeded::new(1);

    // Go's subtest majority_commit.
    for i in 0..MAX_COUNT {
        // Go's memberMap keeps only the ids of its random map.
        let c: MajorityConfig = small_rand_idx_map(&rand).into_keys().collect();
        let l = small_rand_idx_map(&rand);
        assert_eq!(
            alternative_majority_committed_index(&c, &l),
            c.committed_index(&l),
            "#{i}: voters {c}, acked {l:?}"
        );
    }
}

/// smallRandIdxMap returns a reasonably sized map of ids to commit indexes.
fn small_rand_idx_map(rand: &Seeded) -> MapAckIndexer {
    // Hard-code a reasonably small size here (quick will hard-code 50, which
    // is not useful here).
    let size = 10;

    let n = rand_intn(rand, size);
    let mut ids = rand_perm(rand, 2 * n);
    ids.truncate(ix(n));
    let idxs: Vec<u64> = ids.iter().map(|_| rand_intn(rand, n)).collect();

    ids.into_iter().zip(idxs.into_iter().map(Index)).collect()
}

/// This is an alternative implementation of (MajorityConfig).CommittedIndex(l).
fn alternative_majority_committed_index(c: &MajorityConfig, l: &dyn AckedIndexer) -> Index {
    if c.is_empty() {
        return Index(u64::MAX);
    }

    let mut id_to_idx: BTreeMap<u64, Index> = BTreeMap::new();
    for &id in c.iter() {
        if let Some(idx) = l.acked_index(id) {
            id_to_idx.insert(id, idx);
        }
    }

    // Build a map from index to voters who have acked that or any higher index.
    let mut idx_to_votes: BTreeMap<Index, u64> = BTreeMap::new();
    for &idx in id_to_idx.values() {
        idx_to_votes.insert(idx, 0);
    }

    for &idx in id_to_idx.values() {
        for (&idy, votes) in &mut idx_to_votes {
            if idy > idx {
                continue;
            }
            *votes += 1;
        }
    }

    // Find the maximum index that has achieved quorum.
    let q = len64(&c.slice()) / 2 + 1;
    let mut max_quorum_idx = Index(0);
    for (&idx, &n) in &idx_to_votes {
        if n >= q && idx > max_quorum_idx {
            max_quorum_idx = idx;
        }
    }

    max_quorum_idx
}
