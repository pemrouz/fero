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
//!
//! `a_log_readers_count` counts log readers (spec/LOG.md) the same way,
//! with `FLOW_READ` the case: `live`, 4 readers at the root from now,
//! each batch handed to each and framed at a seal; `fed`, 4 readers from
//! `'earliest'` below a ring of one batch, each batch fed to each from the
//! log, less the same with `fed0`, where none is fed; `walk`, 4 readers of
//! a row with a count back of 1 over a ring that holds every batch, each
//! one's start found at the ring's last batch, less the same with `walk0`,
//! where none opens.

extern crate alloc;

mod common;

use common::{
    apply, batch, body, frames, links, links_with, load, rec, seal, slot, step, sub, G, L1, L2, L3, L4, RES, T,
};
use flow::{Dials, Effect, Effects, Input, LinkId, Links};
use wire::change::Step;
use wire::flow::{put_log_read, At, Start, Until};

#[test]
#[ignore = "a count, run alone under callgrind"]
fn a_batchs_count() {
    let n: u64 = std::env::var("FLOW_COUNT").map_or(0, |v| v.parse().expect("FLOW_COUNT is a number"));
    let s = slot("u1");
    let mut l = links();
    load(&mut l, &[(s, 0)]);
    for link in [L1, L2, L3, L4] {
        sub(&mut l, link, 1, Some(0));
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

/// The batches of the count: 16 whole-row sets of `u1` each.
fn batches(n: u64) -> Vec<Vec<u8>> {
    (0..n)
        .map(|b| {
            let recs: Vec<Vec<u8>> = (1..=16).map(|k| rec(b * 16 + k, "u1", i64::try_from(k).unwrap())).collect();
            batch(&recs, T + b)
        })
        .collect()
}

/// A log reader's `SUB` on `link`, of the row `row` or the root.
fn reader(l: &mut Links, link: LinkId, row: Option<&str>, start: Start) -> Effects {
    let rows: Vec<Step<'_>> = row.into_iter().map(Step::Text).collect();
    let mut msg = Vec::new();
    put_log_read(&mut msg, 1, &RES, G.group, At::Slots(&[]), (&rows, &[]), start, Until::Never).unwrap();
    step(l, Input::Sub { link, group: G, sub: wire::flow::sub(msg[1], body(&msg)).unwrap() })
}

/// Seals once, the network taking each frame: how many there were.
fn sealed(l: &mut Links) -> usize {
    let fx = seal(l);
    for e in &fx.list {
        if let Effect::Frame { link, pieces } = e {
            step(l, Input::Sent { link: *link, bytes: fx.frame_len(*pieces) });
        }
    }
    frames(&fx).len()
}

#[test]
#[ignore = "a count, run alone under callgrind"]
fn a_log_readers_count() {
    let n: u64 = std::env::var("FLOW_COUNT").map_or(0, |v| v.parse().expect("FLOW_COUNT is a number"));
    let case = std::env::var("FLOW_READ").unwrap_or_default();
    let s = slot("u1");
    let all = batches(n);
    let links4 = [L1, L2, L3, L4];
    match case.as_str() {
        "live" => {
            let mut l = links();
            load(&mut l, &[(s, 0)]);
            for link in links4 {
                reader(&mut l, link, None, Start::Place);
            }
            sealed(&mut l);
            let mut framed = 0;
            for b in &all {
                apply(&mut l, b);
                framed += sealed(&mut l);
            }
            assert_eq!(framed, usize::try_from(n * 4).unwrap(), "each batch framed for each reader");
        }
        "fed" | "fed0" => {
            let mut l = links_with(Dials { ring_cap: 1, ..Dials::default() });
            load(&mut l, &[(s, 0)]);
            for (i, b) in (1..).zip(&all) {
                step(&mut l, Input::Applied { group: G, batch: b, applied: i, checked: None });
            }
            for link in links4 {
                reader(&mut l, link, None, Start::Earliest);
            }
            if case == "fed" {
                for link in links4 {
                    step(&mut l, Input::LogFrom { link, sub: 1, first: 1, slots: &[], seqs: &[] });
                }
                for (i, b) in (1..n).zip(&all) {
                    for link in links4 {
                        assert!(l.takes_log(link, 1), "a reader takes its next batch once the last is sent");
                        step(&mut l, Input::Past { link, sub: 1, batch: b, applied: i });
                    }
                    assert_eq!(sealed(&mut l), 4, "each batch framed for each reader");
                }
            }
        }
        "walk" | "walk0" => {
            let mut l = links();
            load(&mut l, &[(s, 0)]);
            for b in &all {
                apply(&mut l, b);
            }
            if case == "walk" {
                for link in links4 {
                    reader(&mut l, link, Some("u1"), Start::Back(1));
                }
                assert_eq!(sealed(&mut l), 4, "each reader's start found in the ring");
            }
        }
        _ => panic!("FLOW_READ is live, fed, fed0, walk or walk0"),
    }
}
