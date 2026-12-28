// Copyright 2025 The etcd Authors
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

//! Port of `quorum/majority_test.go`.

use crate::quorum::{Index, MajorityConfig, MapAckIndexer};

#[test]
fn test_describe() {
    let c = MajorityConfig::from_iter([1, 2, 3]);
    let indexer = |acked: &[(u64, u64)]| -> MapAckIndexer { acked.iter().map(|&(id, idx)| (id, Index(idx))).collect() };
    // (name, indexer, expected_result). Go's c is the same in every row.
    let test_cases = [
        (
            "different commit index for each voter",
            indexer(&[(1, 101), (2, 102), (3, 103)]),
            "       idx
>      101    (id=1)
x>     102    (id=2)
xx>    103    (id=3)
",
        ),
        (
            "same commit index for all voters",
            indexer(&[(1, 100), (2, 100), (3, 100)]),
            "       idx
>      100    (id=1)
>      100    (id=2)
>      100    (id=3)
",
        ),
        (
            "same commit index for part of the voters",
            indexer(&[(1, 100), (2, 102), (3, 102)]),
            "       idx
>      100    (id=1)
x>     102    (id=2)
x>     102    (id=3)
",
        ),
        (
            "missing some commit indexes",
            indexer(&[(1, 101), (3, 103)]),
            "       idx
x>     101    (id=1)
?        0    (id=2)
xx>    103    (id=3)
",
        ),
    ];

    for (name, indexer, expected_result) in test_cases {
        assert_eq!(expected_result, c.describe(&indexer), "{name}");
    }
}
