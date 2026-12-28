// Copyright 2026 The etcd Authors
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

//! Port of `raftpb/confchange_test.go`.

use crate::raftpb as pb;
use alloc::vec;

#[test]
fn test_leave_joint() {
    // Verify that ConfChangeV2 has exactly the expected fields.
    // This ensures that if new fields are added to ConfChangeV2, this test will fail.
    // Go counts the fields by reflection; here a pattern that names them all stops compiling.
    let pb::ConfChangeV2 { transition: _, changes: _, context: _ } = pb::ConfChangeV2::default();

    // (name, cc, expected)
    let tests = [
        (
            "empty conf change (all zero values)",
            pb::ConfChangeV2 { transition: None, changes: vec![], context: None },
            true,
        ),
        (
            "empty conf change with auto transition explicitly set",
            pb::ConfChangeV2 { transition: Some(pb::ConfChangeTransitionAuto), changes: vec![], context: None },
            true,
        ),
        (
            "empty changes with context (context should be ignored)",
            pb::ConfChangeV2 {
                transition: Some(pb::ConfChangeTransitionAuto),
                changes: vec![],
                context: Some(b"some context".to_vec()),
            },
            true,
        ),
        (
            "empty changes slice with auto transition",
            pb::ConfChangeV2 { transition: Some(pb::ConfChangeTransitionAuto), changes: vec![], context: None },
            true,
        ),
        (
            "non-empty changes",
            pb::ConfChangeV2 {
                transition: Some(pb::ConfChangeTransitionAuto),
                changes: vec![pb::ConfChangeSingle { r#type: Some(pb::ConfChangeAddNode), node_id: Some(0) }],
                context: None,
            },
            false,
        ),
        (
            "joint implicit transition with empty changes",
            pb::ConfChangeV2 {
                transition: Some(pb::ConfChangeTransitionJointImplicit),
                changes: vec![],
                context: None,
            },
            false,
        ),
        (
            "joint explicit transition with empty changes",
            pb::ConfChangeV2 {
                transition: Some(pb::ConfChangeTransitionJointExplicit),
                changes: vec![],
                context: None,
            },
            false,
        ),
        (
            "auto transition with multiple changes",
            pb::ConfChangeV2 {
                transition: Some(pb::ConfChangeTransitionAuto),
                changes: vec![
                    pb::ConfChangeSingle { r#type: Some(pb::ConfChangeAddNode), node_id: Some(0) },
                    pb::ConfChangeSingle { r#type: Some(pb::ConfChangeRemoveNode), node_id: Some(0) },
                ],
                context: None,
            },
            false,
        ),
    ];

    for (name, cc, expected) in tests {
        assert_eq!(expected, cc.leave_joint(), "{name}");
    }
}
