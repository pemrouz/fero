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

//! Port of `util_test.go`.

use super::common::index_terms;
use crate::raftpb as pb;
use crate::util::{describe_entry, ents_size, is_local_msg, is_response_msg, limit_size, payload_size};
use alloc::string::String;

fn test_formatter(data: &[u8]) -> String {
    String::from_utf8(data.to_ascii_uppercase()).unwrap()
}

#[test]
fn test_describe_entry() {
    let entry = pb::Entry {
        term: Some(1),
        index: Some(2),
        r#type: Some(pb::EntryNormal),
        data: Some(b"hello\x00world".to_vec().into()),
    };
    assert_eq!(r#"1/2 EntryNormal "hello\x00world""#, describe_entry(&entry, None));
    assert_eq!("1/2 EntryNormal HELLO\x00WORLD", describe_entry(&entry, Some(&test_formatter)));
}

#[test]
fn test_limit_size() {
    let ents = index_terms(4, &[4, 5, 6]);
    let size = |i: usize| ents[i].size();
    // (max_size, want)
    let tests = [
        (u64::MAX, &ents[..]), // all entries are returned
        // Even if maxSize is zero, the first entry should be returned.
        (0, &ents[..1]),
        // Limit to 2.
        (size(0) + size(1), &ents[..2]),
        (size(0) + size(1) + size(2) / 2, &ents[..2]),
        (size(0) + size(1) + size(2) - 1, &ents[..2]),
        // All.
        (size(0) + size(1) + size(2), &ents[..3]),
    ];
    for (i, (max_size, want)) in tests.into_iter().enumerate() {
        let got = limit_size(&ents, max_size);
        assert_eq!(want, got, "#{i}");
        let size = ents_size(got);
        assert!(got.len() == 1 || size <= max_size, "#{i}");
    }
}

#[test]
fn test_is_local_msg() {
    // (msgt, is_local)
    let tests = [
        (pb::MsgHup, true),
        (pb::MsgBeat, true),
        (pb::MsgUnreachable, true),
        (pb::MsgSnapStatus, true),
        (pb::MsgCheckQuorum, true),
        (pb::MsgTransferLeader, false),
        (pb::MsgProp, false),
        (pb::MsgApp, false),
        (pb::MsgAppResp, false),
        (pb::MsgVote, false),
        (pb::MsgVoteResp, false),
        (pb::MsgSnap, false),
        (pb::MsgHeartbeat, false),
        (pb::MsgHeartbeatResp, false),
        (pb::MsgTimeoutNow, false),
        (pb::MsgReadIndex, false),
        (pb::MsgReadIndexResp, false),
        (pb::MsgPreVote, false),
        (pb::MsgPreVoteResp, false),
        (pb::MsgStorageAppend, true),
        (pb::MsgStorageAppendResp, true),
        (pb::MsgStorageApply, true),
        (pb::MsgStorageApplyResp, true),
    ];

    for (msgt, is_local) in tests {
        assert_eq!(is_local, is_local_msg(msgt), "{msgt}");
    }
}

#[test]
fn test_is_response_msg() {
    // (msgt, is_response)
    let tests = [
        (pb::MsgHup, false),
        (pb::MsgBeat, false),
        (pb::MsgUnreachable, true),
        (pb::MsgSnapStatus, false),
        (pb::MsgCheckQuorum, false),
        (pb::MsgTransferLeader, false),
        (pb::MsgProp, false),
        (pb::MsgApp, false),
        (pb::MsgAppResp, true),
        (pb::MsgVote, false),
        (pb::MsgVoteResp, true),
        (pb::MsgSnap, false),
        (pb::MsgHeartbeat, false),
        (pb::MsgHeartbeatResp, true),
        (pb::MsgTimeoutNow, false),
        (pb::MsgReadIndex, false),
        (pb::MsgReadIndexResp, true),
        (pb::MsgPreVote, false),
        (pb::MsgPreVoteResp, true),
        (pb::MsgStorageAppend, false),
        (pb::MsgStorageAppendResp, true),
        (pb::MsgStorageApply, false),
        (pb::MsgStorageApplyResp, true),
    ];

    for (i, (msgt, is_response)) in tests.into_iter().enumerate() {
        assert_eq!(is_response, is_response_msg(msgt), "#{i}");
    }
}

/// TestPayloadSizeOfEmptyEntry ensures that payloadSize of empty entry is always zero.
/// This property is important because new leaders append an empty entry to their log,
/// and we don't want this to count towards the uncommitted log quota.
#[test]
fn test_payload_size_of_empty_entry() {
    let e = pb::Entry { data: None, ..Default::default() };
    assert_eq!(0, payload_size(&e));
}
