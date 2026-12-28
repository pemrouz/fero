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

//! Go's unit tests, ported: one Rust test per Go test, with Go's name in
//! snake case. `src/lib.rs` compiles them into the crate, so they see its
//! `pub(crate)` items.

mod common;
mod confchange_quick;
mod confchange_restore;
mod log;
mod log_unstable;
// Not Go's: the port's own, which use the helpers of `common`.
#[path = "../own/mod.rs"]
mod own;
mod paper;
mod quorum_majority;
mod quorum_quick;
mod raft_a;
mod raft_b;
mod raft_c;
mod raft_d;
mod raftpb_confchange;
mod raftpb_confstate;
mod rawnode;
mod storage;
mod tracker_inflights;
mod tracker_progress;
mod types;
mod util;
