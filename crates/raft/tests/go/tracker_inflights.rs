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

//! Port of `tracker/inflights_test.go`.

extern crate std;

use crate::tracker::inflights::{Inflight, Inflights};
use alloc::vec;
use alloc::vec::Vec;
use core::panic::AssertUnwindSafe;
use std::panic::catch_unwind;

/// Go's `&Inflights{start: start, size: 10, buffer: make([]inflight, 10)}`.
fn preallocated(start: u64) -> Inflights {
    Inflights { start, count: 0, bytes: 0, size: 10, max_bytes: 0, buffer: vec![Inflight::default(); 10] }
}

#[test]
fn test_inflights_add() {
    // no rotating case
    let mut ins = preallocated(0);

    for i in 0..5 {
        ins.add(i, 100 + i);
    }

    let want_in = Inflights {
        start: 0,
        count: 5,
        bytes: 510,
        size: 10,
        buffer: inflights_buffer(
            //       ↓------------
            &[0, 1, 2, 3, 4, 0, 0, 0, 0, 0],
            &[100, 101, 102, 103, 104, 0, 0, 0, 0, 0],
        ),
        max_bytes: 0,
    };
    assert_eq!(want_in, ins);

    for i in 5..10 {
        ins.add(i, 100 + i);
    }

    let want_in2 = Inflights {
        start: 0,
        count: 10,
        bytes: 1045,
        size: 10,
        buffer: inflights_buffer(
            //       ↓---------------------------
            &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9],
            &[100, 101, 102, 103, 104, 105, 106, 107, 108, 109],
        ),
        max_bytes: 0,
    };
    assert_eq!(want_in2, ins);

    // rotating case
    let mut in2 = preallocated(5);

    for i in 0..5 {
        in2.add(i, 100 + i);
    }

    let want_in21 = Inflights {
        start: 5,
        count: 5,
        bytes: 510,
        size: 10,
        buffer: inflights_buffer(
            //                      ↓------------
            &[0, 0, 0, 0, 0, 0, 1, 2, 3, 4],
            &[0, 0, 0, 0, 0, 100, 101, 102, 103, 104],
        ),
        max_bytes: 0,
    };
    assert_eq!(want_in21, in2);

    for i in 5..10 {
        in2.add(i, 100 + i);
    }

    let want_in22 = Inflights {
        start: 5,
        count: 10,
        bytes: 1045,
        size: 10,
        buffer: inflights_buffer(
            //       -------------- ↓------------
            &[5, 6, 7, 8, 9, 0, 1, 2, 3, 4],
            &[105, 106, 107, 108, 109, 100, 101, 102, 103, 104],
        ),
        max_bytes: 0,
    };
    assert_eq!(want_in22, in2);
}

#[test]
fn test_inflight_free_to() {
    // no rotating case
    let mut ins = Inflights::new(10, 0);
    for i in 0..10 {
        ins.add(i, 100 + i);
    }

    ins.free_le(0);

    let want_in0 = Inflights {
        start: 1,
        count: 9,
        bytes: 945,
        size: 10,
        buffer: inflights_buffer(
            //          ↓------------------------
            &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9],
            &[100, 101, 102, 103, 104, 105, 106, 107, 108, 109],
        ),
        max_bytes: 0,
    };
    assert_eq!(want_in0, ins);

    ins.free_le(4);

    let want_in = Inflights {
        start: 5,
        count: 5,
        bytes: 535,
        size: 10,
        buffer: inflights_buffer(
            //                      ↓------------
            &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9],
            &[100, 101, 102, 103, 104, 105, 106, 107, 108, 109],
        ),
        max_bytes: 0,
    };
    assert_eq!(want_in, ins);

    ins.free_le(8);

    let want_in2 = Inflights {
        start: 9,
        count: 1,
        bytes: 109,
        size: 10,
        buffer: inflights_buffer(
            //                                  ↓
            &[0, 1, 2, 3, 4, 5, 6, 7, 8, 9],
            &[100, 101, 102, 103, 104, 105, 106, 107, 108, 109],
        ),
        max_bytes: 0,
    };
    assert_eq!(want_in2, ins);

    // rotating case
    for i in 10..15 {
        ins.add(i, 100 + i);
    }

    ins.free_le(12);

    let want_in3 = Inflights {
        start: 3,
        count: 2,
        bytes: 227,
        size: 10,
        buffer: inflights_buffer(
            //                   ↓-----
            &[10, 11, 12, 13, 14, 5, 6, 7, 8, 9],
            &[110, 111, 112, 113, 114, 105, 106, 107, 108, 109],
        ),
        max_bytes: 0,
    };
    assert_eq!(want_in3, ins);

    ins.free_le(14);

    let want_in4 = Inflights {
        start: 0,
        count: 0,
        size: 10,
        buffer: inflights_buffer(
            //       ↓
            &[10, 11, 12, 13, 14, 5, 6, 7, 8, 9],
            &[110, 111, 112, 113, 114, 105, 106, 107, 108, 109],
        ),
        bytes: 0,
        max_bytes: 0,
    };
    assert_eq!(want_in4, ins);
}

#[test]
fn test_inflights_full() {
    // (name, size, max_bytes, full_at, free_le, again_at)
    let tests = [
        ("always-full", 0, 0, 0, 0, 0),
        ("single-entry", 1, 0, 1, 1, 2),
        ("single-entry-overflow", 1, 10, 1, 1, 2),
        ("multi-entry", 15, 0, 15, 6, 22),
        ("slight-overflow", 8, 400, 4, 2, 7),
        ("exact-max-bytes", 8, 406, 4, 3, 8),
        ("larger-overflow", 15, 408, 5, 1, 6),
    ];
    for (name, size, max_bytes, full_at, free_le, again_at) in tests {
        let mut ins = Inflights::new(size, max_bytes);

        let add_until_full = |ins: &mut Inflights, begin: u64, end: u64| {
            for i in begin..end {
                assert!(!ins.full(), "{name}: full at {i}, want {end}");
                ins.add(i, 100 + i);
            }
            assert!(ins.full(), "{name}: not full at {end}");
        };

        add_until_full(&mut ins, 0, full_at);
        ins.free_le(free_le);
        add_until_full(&mut ins, full_at, again_at);

        let res = catch_unwind(AssertUnwindSafe(|| ins.add(100, 1024)));
        assert!(res.is_err(), "{name}: add() did not panic");
    }
}

#[test]
fn test_inflights_reset() {
    let mut ins = Inflights::new(10, 1000);
    // Imitate a semi-realistic flow during which the inflight tracker is
    // periodically reset to empty. Byte usage must not "leak" across resets.
    let mut index: u64 = 0;
    for _epoch in 0..100 {
        ins.reset();
        // Add 5 messages. They should not max out the limit yet.
        for _ in 0..5 {
            assert!(!ins.full());
            index += 1;
            ins.add(index, 16);
        }
        // Ack all but last 2 indices.
        ins.free_le(index - 2);
        assert!(!ins.full());
        assert_eq!(2, ins.count());
    }
    ins.free_le(index);
    assert_eq!(0, ins.count());
}

fn inflights_buffer(indices: &[u64], sizes: &[u64]) -> Vec<Inflight> {
    assert_eq!(indices.len(), sizes.len(), "len(indices) != len(sizes)");
    indices.iter().zip(sizes).map(|(&index, &bytes)| Inflight { index, bytes }).collect()
}
