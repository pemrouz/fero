//! What flow's step costs a batch (spec/SURFACE.md 5.19, "The lines"), a
//! count read by hand under callgrind: a link with no credit must cost
//! what it did before pacing.
//!
//! Ignored in the suite. Run it alone, built as tested, under callgrind,
//! with `FLOW_COUNT` the batches (0 for the frame alone):
//!
//! ```text
//! FLOW_COUNT=2000 valgrind --tool=callgrind <the count test binary> --ignored --exact a_batchs_count
//! callgrind_annotate --inclusive=yes <its out file> | grep 'flow::Links::s'
//! ```
//!
//! `flow::Links::step` and `flow::Links::seal`, inclusive, less the same
//! with `FLOW_COUNT=0`, over the batches, are a batch's: applied, handed
//! to 4 live subscriptions of 4 links, framed at a seal and taken by the
//! network. Each batch holds 16 whole-row sets of one partition.

extern crate alloc;

mod common;

use common::{apply, batch, frames, links, load, rec, seal, slot, step, sub, L1, L2, L3, L4, T};
use flow::{Effect, Input};

#[test]
#[ignore = "a count, run alone under callgrind"]
fn a_batchs_count() {
    let n: u64 = std::env::var("FLOW_COUNT").map_or(0, |v| v.parse().expect("FLOW_COUNT is a number"));
    let s = slot("u1");
    let mut l = links();
    load(&mut l, &[(s, 0)]);
    for link in [L1, L2, L3, L4] {
        sub(&mut l, link, 1, &[(s, 0)]);
    }
    let batches: Vec<Vec<u8>> = (0..n)
        .map(|b| {
            let recs: Vec<Vec<u8>> = (1..=16).map(|k| rec(b * 16 + k, "u1", i64::try_from(k).unwrap())).collect();
            batch(&recs, T + b)
        })
        .collect();
    let mut delivered = 0;
    for b in &batches {
        apply(&mut l, b);
        let fx = seal(&mut l);
        for e in &fx.list {
            if let Effect::Frame { link, pieces } = e {
                step(&mut l, Input::Sent { link: *link, bytes: fx.frame_len(*pieces) });
            }
        }
        delivered += frames(&fx).len();
    }
    assert_eq!(delivered, usize::try_from(n * 4).unwrap(), "each batch framed for each link");
}
