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

//! Port of `raftpb/confstate_test.go`.

use crate::raftpb as pb;
use alloc::vec;
use alloc::vec::Vec;

#[test]
fn test_conf_state_equivalent() {
    let voters = |voters: Vec<u64>| pb::ConfState { voters, ..Default::default() };
    // (cs, cs2, ok)
    let test_cases = [
        // Reordered voters and learners.
        (
            pb::ConfState {
                voters: vec![1, 2, 3],
                learners: vec![5, 4, 6],
                voters_outgoing: vec![9, 8, 7],
                learners_next: vec![10, 20, 15],
                auto_leave: None,
            },
            pb::ConfState {
                voters: vec![1, 2, 3],
                learners: vec![4, 5, 6],
                voters_outgoing: vec![7, 9, 8],
                learners_next: vec![20, 10, 15],
                auto_leave: None,
            },
            true,
        ),
        // Not sensitive to nil vs empty slice. (Both are the empty list here.)
        (voters(vec![]), voters(vec![]), true),
        // Non-equivalent voters.
        (voters(vec![1, 2, 3, 4]), voters(vec![2, 1, 3]), false),
        (voters(vec![1, 4, 3]), voters(vec![2, 1, 3]), false),
        // Non-equivalent learners.
        (voters(vec![1, 2, 3, 4]), voters(vec![2, 1, 3]), false),
        // Sensitive to AutoLeave flag.
        (pb::ConfState { auto_leave: Some(true), ..Default::default() }, pb::ConfState::default(), false),
    ];

    for (i, (cs, cs2, ok)) in test_cases.into_iter().enumerate() {
        let (mut cs, mut cs2) = (Some(cs), Some(cs2));
        let (cs, cs2) = (pb::ensure_conf_state(&mut cs), pb::ensure_conf_state(&mut cs2));
        assert_eq!(ok, cs.equivalent(cs2).is_ok(), "#{i}");
    }
}
