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

//! Port of `confchange/restore_test.go`. Go's `quick` package draws from a
//! source it seeds by the clock; here the seed is fixed.

use super::common::{rand_intn, rand_perm};
use crate::confchange::{restore, Changer};
use crate::num::ix;
use crate::raftpb as pb;
use crate::seeded::Seeded;
use crate::tracker::ProgressTracker;
use alloc::vec;
use alloc::vec::Vec;

/// Go's `rndConfChange.Generate`: creates a random (valid) ConfState.
fn rnd_conf_change(rand: &Seeded) -> pb::ConfState {
    let mut cs = pb::ConfState::default();
    // NB: never generate the empty ConfState, that one should be unit tested.
    let n_voters = 1 + rand_intn(rand, 5);

    let n_learners = rand_intn(rand, 5);
    // The number of voters that are in the outgoing config but not in the
    // incoming one. (We'll additionally retain a random number of the
    // incoming voters below).
    let n_removed_voters = rand_intn(rand, 3);

    // Voters, learners, and removed voters must not overlap. A "removed voter"
    // is one that we have in the outgoing config but not the incoming one.
    //
    // We want IDs but the permutation is zero-indexed, so add one to each.
    let ids: Vec<u64> =
        rand_perm(rand, 2 * (n_voters + n_learners + n_removed_voters)).into_iter().map(|id| id + 1).collect();

    let (voters, ids) = ids.split_at(ix(n_voters));
    cs.voters = voters.to_vec();

    let (learners, ids) = ids.split_at(ix(n_learners));
    cs.learners = learners.to_vec();

    // Roll the dice on how many of the incoming voters we decide were also
    // previously voters.
    let n_outgoing_retained_voters = rand_intn(rand, n_voters + 1);
    cs.voters_outgoing = cs.voters[..ix(n_outgoing_retained_voters)].to_vec();
    cs.voters_outgoing.extend_from_slice(&ids[..ix(n_removed_voters)]);
    // Only outgoing voters that are not also incoming voters can be in
    // LearnersNext (they represent demotions).
    if n_removed_voters > 0 {
        cs.learners_next = ids[..ix(rand_intn(rand, n_removed_voters + 1))].to_vec();
    }

    cs.auto_leave = Some(!cs.voters_outgoing.is_empty() && rand_intn(rand, 2) == 1);
    cs
}

/// Restores `cs` into an empty tracker and reads it back.
fn check(mut cs: pb::ConfState) {
    let mut chg = Changer { tracker: ProgressTracker::make(20, 0), last_index: 10 };
    let (cfg, trk) = restore(chg.clone(), &cs).unwrap_or_else(|err| panic!("{cs:?}: {err}"));
    chg.tracker.config = cfg;
    chg.tracker.progress = trk;

    for sl in [&mut cs.voters, &mut cs.learners, &mut cs.voters_outgoing, &mut cs.learners_next] {
        sl.sort_unstable();
    }

    let cs2 = chg.tracker.conf_state();
    // NB: cs.Equivalent does the same "sorting" dance internally, but let's
    // test it a bit here instead of relying on it.
    assert_eq!(cs, cs2);
    assert_eq!(Ok(()), cs.equivalent(&cs2));
    assert_eq!(Ok(()), cs2.equivalent(&cs));
}

#[test]
fn test_restore() {
    const MAX_COUNT: u64 = 1000;

    // Unit tests.
    for cs in [
        pb::ConfState::default(),
        pb::ConfState { voters: vec![1, 2, 3], ..Default::default() },
        pb::ConfState { voters: vec![1, 2, 3], learners: vec![4, 5, 6], ..Default::default() },
        pb::ConfState {
            voters: vec![1, 2, 3],
            learners: vec![5],
            voters_outgoing: vec![1, 2, 4, 6],
            learners_next: vec![4],
            auto_leave: None,
        },
    ] {
        check(pb::ensure_conf_state(&mut Some(cs)).clone());
    }

    let rand = Seeded::new(1);
    for _ in 0..MAX_COUNT {
        check(rnd_conf_change(&rand));
    }
}
