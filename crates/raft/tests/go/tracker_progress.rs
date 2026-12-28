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

//! Port of `tracker/progress_test.go`.

use crate::tracker::StateType::{StateProbe, StateReplicate, StateSnapshot};
use crate::tracker::{Inflights, Progress};
use alloc::string::ToString;

#[test]
fn test_progress_string() {
    let mut ins = Inflights::new(1, 0);
    ins.add(123, 1);
    let pr = Progress {
        match_: 1,
        next: 2,
        state: StateSnapshot,
        pending_snapshot: 123,
        recent_active: false,
        msg_app_flow_paused: true,
        is_learner: true,
        inflights: ins,
        ..Default::default()
    };
    let exp = "StateSnapshot match=1 next=2 learner paused pendingSnap=123 inactive inflight=1[full]";
    assert_eq!(exp, pr.to_string());
}

#[test]
fn test_progress_is_paused() {
    // (state, paused, w)
    let tests = [
        (StateProbe, false, false),
        (StateProbe, true, true),
        (StateReplicate, false, false),
        (StateReplicate, true, true),
        (StateSnapshot, false, true),
        (StateSnapshot, true, true),
    ];
    for (i, (state, paused, w)) in tests.into_iter().enumerate() {
        let p =
            Progress { state, msg_app_flow_paused: paused, inflights: Inflights::new(256, 0), ..Default::default() };
        assert_eq!(w, p.is_paused(), "#{i}");
    }
}

/// TestProgressResume ensures that MaybeUpdate and MaybeDecrTo will reset
/// MsgAppFlowPaused.
#[test]
fn test_progress_resume() {
    let mut p = Progress { next: 2, msg_app_flow_paused: true, ..Default::default() };
    p.maybe_decr_to(1, 1);
    assert!(!p.msg_app_flow_paused);
    p.msg_app_flow_paused = true;
    p.maybe_update(2);
    assert!(!p.msg_app_flow_paused);
}

#[test]
fn test_progress_become_probe() {
    let match_: u64 = 1;
    let inflights = || Inflights::new(256, 0);
    // (p, wnext)
    let tests = [
        (Progress { state: StateReplicate, match_, next: 5, inflights: inflights(), ..Default::default() }, 2),
        (
            // snapshot finish
            Progress {
                state: StateSnapshot,
                match_,
                next: 5,
                pending_snapshot: 10,
                inflights: inflights(),
                ..Default::default()
            },
            11,
        ),
        (
            // snapshot failure
            Progress {
                state: StateSnapshot,
                match_,
                next: 5,
                pending_snapshot: 0,
                inflights: inflights(),
                ..Default::default()
            },
            2,
        ),
    ];
    for (i, (mut p, wnext)) in tests.into_iter().enumerate() {
        p.become_probe();
        assert_eq!(StateProbe, p.state, "#{i}");
        assert_eq!(match_, p.match_, "#{i}");
        assert_eq!(wnext, p.next, "#{i}");
    }
}

#[test]
fn test_progress_become_replicate() {
    let mut p =
        Progress { state: StateProbe, match_: 1, next: 5, inflights: Inflights::new(256, 0), ..Default::default() };
    p.become_replicate();
    assert_eq!(StateReplicate, p.state);
    assert_eq!(1, p.match_);
    assert_eq!(p.match_ + 1, p.next);
}

#[test]
fn test_progress_become_snapshot() {
    let mut p =
        Progress { state: StateProbe, match_: 1, next: 5, inflights: Inflights::new(256, 0), ..Default::default() };
    p.become_snapshot(10);
    assert_eq!(StateSnapshot, p.state);
    assert_eq!(1, p.match_);
    assert_eq!(10, p.pending_snapshot);
}

#[test]
fn test_progress_update() {
    let (prev_m, prev_n): (u64, u64) = (3, 5);
    // (update, wm, wn, wok)
    let tests = [
        (prev_m - 1, prev_m, prev_n, false),        // do not decrease match, next
        (prev_m, prev_m, prev_n, false),            // do not decrease next
        (prev_m + 1, prev_m + 1, prev_n, true),     // increase match, do not decrease next
        (prev_m + 2, prev_m + 2, prev_n + 1, true), // increase match, next
    ];
    for (i, (update, wm, wn, wok)) in tests.into_iter().enumerate() {
        let mut p = Progress { match_: prev_m, next: prev_n, ..Default::default() };
        assert_eq!(wok, p.maybe_update(update), "#{i}");
        assert_eq!(wm, p.match_, "#{i}");
        assert_eq!(wn, p.next, "#{i}");
    }
}

#[test]
fn test_progress_maybe_decr() {
    // (state, m, n, rejected, last, w, wn)
    let tests = [
        // state replicate and rejected is not greater than match
        (StateReplicate, 5, 10, 5, 5, false, 10),
        // state replicate and rejected is not greater than match
        (StateReplicate, 5, 10, 4, 4, false, 10),
        // state replicate and rejected is greater than match
        // directly decrease to match+1
        (StateReplicate, 5, 10, 9, 9, true, 6),
        // next-1 != rejected is always false
        (StateProbe, 0, 0, 0, 0, false, 0),
        // next-1 != rejected is always false
        (StateProbe, 0, 10, 5, 5, false, 10),
        // next>1 = decremented by 1
        (StateProbe, 0, 10, 9, 9, true, 9),
        // next>1 = decremented by 1
        (StateProbe, 0, 2, 1, 1, true, 1),
        // next<=1 = reset to 1
        (StateProbe, 0, 1, 0, 0, true, 1),
        // decrease to min(rejected, last+1)
        (StateProbe, 0, 10, 9, 2, true, 3),
        // rejected < 1, reset to 1
        (StateProbe, 0, 10, 9, 0, true, 1),
    ];
    for (i, (state, m, n, rejected, last, w, wn)) in tests.into_iter().enumerate() {
        let mut p = Progress { state, match_: m, next: n, ..Default::default() };
        assert_eq!(w, p.maybe_decr_to(rejected, last), "#{i}");
        assert_eq!(m, p.match_, "#{i}");
        assert_eq!(wn, p.next, "#{i}");
    }
}
