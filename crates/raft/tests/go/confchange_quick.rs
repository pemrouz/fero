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

//! Port of `confchange/quick_test.go`. Go's `quick` package draws from a source
//! it seeds by the clock; here the seed is fixed.

extern crate std;

use super::common::rand_intn;
use crate::confchange::{describe, Changer};
use crate::gostd::Error;
use crate::raftpb as pb;
use crate::seeded::Seeded;
use crate::tracker::ProgressTracker;
use alloc::vec;
use alloc::vec::Vec;

fn run_with_joint(c: &mut Changer, ccs: &[pb::ConfChangeSingle]) -> Result<(), Error> {
    let (cfg, trk) = c.enter_joint(false /* autoLeave */, ccs)?;
    // Also do this with autoLeave on, just to check that we'd get the same
    // result.
    let (mut cfg2a, trk2a) = c.enter_joint(true /* autoLeave */, ccs)?;
    cfg2a.auto_leave = false;
    assert_eq!(cfg, cfg2a);
    assert_eq!(trk, trk2a);
    c.tracker.config = cfg.clone();
    c.tracker.progress = trk.clone();
    let (cfg2b, trk2b) = c.leave_joint()?;
    // Reset back to the main branch with autoLeave=false.
    c.tracker.config = cfg;
    c.tracker.progress = trk;
    let (cfg, trk) = c.leave_joint()?;
    assert_eq!(cfg, cfg2b);
    assert_eq!(trk, trk2b);
    c.tracker.config = cfg;
    c.tracker.progress = trk;
    Ok(())
}

fn run_with_simple(c: &mut Changer, ccs: &[pb::ConfChangeSingle]) -> Result<(), Error> {
    for cc in ccs {
        let (cfg, trk) = c.simple(core::slice::from_ref(cc))?;
        (c.tracker.config, c.tracker.progress) = (cfg, trk);
    }
    Ok(())
}

type TestFunc = fn(&mut Changer, &[pb::ConfChangeSingle]) -> Result<(), Error>;

/// Go's `wrapper`.
fn run(invoke: TestFunc, setup: &[pb::ConfChangeSingle], ccs: &[pb::ConfChangeSingle]) -> Result<Changer, Error> {
    let tr = ProgressTracker::make(10, 0);
    let mut c = Changer { tracker: tr, last_index: 10 };
    run_with_simple(&mut c, setup)?;
    invoke(&mut c, ccs)?;
    Ok(c)
}

/// TestConfChangeQuick uses quickcheck to verify that simple and joint config
/// changes arrive at the same result.
// The runner shows a test's output only when the test fails.
#[allow(clippy::print_stdout)]
#[test]
fn test_conf_change_quick() {
    const MAX_COUNT: u64 = 1000;

    // Log the first couple of runs to give some indication of things working
    // as intended.
    const INFO_COUNT: u64 = 5;

    let rand = Seeded::new(1);
    for n in 0..MAX_COUNT {
        let setup = initial_changes(&rand);
        let ccs = conf_changes(&rand);
        let what = || alloc::format!("#{n} setup: {} ccs: {}", describe(&setup), describe(&ccs));

        let c1 = run(run_with_simple, &setup, &ccs).unwrap_or_else(|err| panic!("{}: {err}", what()));
        if n < INFO_COUNT {
            std::println!("initial setup: {}", describe(&setup));
            std::println!("changes: {}", describe(&ccs));
            std::println!("{}", c1.tracker.config);
            std::println!("{}", c1.tracker.progress);
        }
        let c2 = run(run_with_joint, &setup, &ccs).unwrap_or_else(|err| panic!("{}: {err}", what()));

        assert_eq!(c1.tracker, c2.tracker, "{}", what());
        assert_eq!(c1.last_index, c2.last_index, "{}", what());
    }
}

fn gen_cc(
    num: impl Fn() -> u64,
    id: impl Fn() -> u64,
    typ: impl Fn() -> pb::ConfChangeType,
) -> Vec<pb::ConfChangeSingle> {
    let n = num();
    (0..n).map(|_| pb::ConfChangeSingle { r#type: Some(typ()), node_id: Some(id()) }).collect()
}

/// Go's `confChanges.Generate`.
fn conf_changes(rand: &Seeded) -> Vec<pb::ConfChangeSingle> {
    let types =
        [pb::ConfChangeAddNode, pb::ConfChangeRemoveNode, pb::ConfChangeUpdateNode, pb::ConfChangeAddLearnerNode];
    let num = || 1 + rand_intn(rand, 9);
    // Note that num() >= 1, so we're never returning 1 from this method,
    // meaning that we'll never touch NodeId one, which is special to avoid
    // voterless configs altogether in this test.
    let id = || 1 + num();
    let typ = || types[crate::num::ix(rand_intn(rand, crate::num::len64(&types)))];
    gen_cc(num, id, typ)
}

/// Go's `initialChanges.Generate`.
fn initial_changes(rand: &Seeded) -> Vec<pb::ConfChangeSingle> {
    let num = || 1 + rand_intn(rand, 5);
    let typ = || pb::ConfChangeAddNode;
    // NodeId one is special - it's in the initial config and will be a voter
    // always (this is to avoid uninteresting edge cases where the simple conf
    // changes can't easily make progress).
    let mut ccs = vec![pb::ConfChangeSingle { r#type: Some(pb::ConfChangeAddNode), node_id: Some(1) }];
    ccs.extend(gen_cc(num, num, typ));
    ccs
}
