//! What a tie costs (spec/SURFACE.md 5.17, "The readings"), counted on a
//! Node through its door, as `known.rs` drives one: a count, read by hand.
//!
//! Ignored in the suite. Run it alone, built as shipped, under callgrind,
//! with `TIE_COUNT` set to one case:
//!
//! ```text
//! TIE_COUNT="door 1000 4096 tied" valgrind --tool=callgrind --cache-sim=yes \
//!   --dump-before='*measured*' \
//!   <the tied test binary> --ignored --exact tieds::time::tie_count
//! ```
//!
//! The dump of `measured` holds the case alone; in it, the inclusive
//! counts of `Node::step` are the kernel's, with the harness's own work
//! (the peers' messages, the answers read) left out. Over `k` they are
//! its counts an ask, a record or a row.
//!
//! - `door <known> <k> <tied|plain>`: a Node that knows `known` sessions,
//!   1 to `known`, takes `k` whole-row sets on `k` rows of group 0 of
//!   `orders`, the sessions in turn, each tied or not, 64 a frame, each
//!   frame committed: a write's whole way, the door's look at the known
//!   set (`presence-rows.5`), the judge, the seal, the commit and the
//!   apply. It learns the sessions by following another Node's
//!   `#sessions` batches, so no lease of them is its to lapse and its
//!   lapse writer looks at none.
//! - `follower <k> <tied|plain>`: a Node follows the batches of `orders`
//!   that `door 1000 <k>` made: a follower's apply of a record from bytes.
//! - `lapse <rows>`: `rows` rows tied to one session, then its lapse,
//!   applied in `#sessions` and fed to the group, whose leader seals the
//!   removes (`presence-rows.6`) and commits them, until every row is gone.
//!   Its counts less those of `lapse 0`, over `rows`, are a row's.

use alloc::collections::BTreeMap;
use core::hint::black_box;
use std::env;

use super::known::{N, ORDERS, SESSIONS, SESSION_MS};
use crate::common::peers::{group_of, key_of, lease, Raft};
use wire::code::DONE;
use wire::slot::{slot_of, SLOT_MASK};

/// Asks a frame, each frame committed.
const STEP: usize = 64;

/// The region callgrind's dumps cut out: one dump as it starts and one as
/// [`measured_end`] starts, since a dump as a call leaves is not seen once
/// the call is cut into jumps.
#[inline(never)]
fn measured(f: impl FnOnce()) {
    f();
    measured_end();
}

#[inline(never)]
fn measured_end() {
    black_box(0u8);
}

/// `k` rows of group 0, each one step.
fn rows(k: usize) -> Vec<String> {
    (0u64..).map(|i| format!("r{i}")).filter(|r| group_of(r) == 0).take(k).collect()
}

/// Numbers each stream's writes in a slot from 1, as a client does.
#[derive(Default)]
struct Numbers(BTreeMap<(u64, u16), u64>);

impl Numbers {
    fn next(&mut self, stream: u64, row: &str) -> u64 {
        let n = self.0.entry((stream, slot_of(row.as_bytes(), SLOT_MASK))).or_insert(0);
        *n += 1;
        *n
    }
}

/// Sets `rows` in `name`, the `i`-th in stream `stream(i)`, tied or not,
/// `STEP` a frame, each frame committed in `groups` and each write `done`.
fn writes(n: &mut N, name: &str, groups: &[u16], rows: &[String], stream: impl Fn(usize) -> u64, tied: bool) {
    let mut numbers = Numbers::default();
    for (c, chunk) in rows.chunks(STEP).enumerate() {
        let w: Vec<(&str, u64, u64, bool)> = chunk
            .iter()
            .enumerate()
            .map(|(j, row)| {
                let s = stream(c * STEP + j);
                (row.as_str(), s, numbers.next(s, row), tied)
            })
            .collect();
        let asks = n.sets(name, &w);
        for &g in groups {
            n.commit(name, g);
        }
        assert!(asks.iter().all(|&a| n.said(a) == Some(DONE)), "every write done");
    }
}

/// A Node that leads `orders`'s group 0 and knows sessions 1 to `known`,
/// learnt from another Node's registers, which it follows.
fn knowing(known: u64) -> N {
    let mut r = N::new(9);
    let leases: Vec<String> = (1..=known).map(lease).collect();
    let mut groups: Vec<u16> = leases.iter().map(|l| group_of(l)).collect();
    groups.sort_unstable();
    groups.dedup();
    for &g in &groups {
        r.gain(SESSIONS, g);
    }
    writes(&mut r, SESSIONS, &groups, &leases, |i| u64::try_from(i).unwrap() + 1, false);
    let mut n = N::new(7);
    for (key, b) in &r.entries {
        n.follow(*key, b);
    }
    assert_eq!(u64::from(n.known()), known, "every register applied");
    n.gain(ORDERS, 0);
    n
}

/// `k` sets in `orders`'s group 0 on a Node that knows `known` sessions,
/// the sessions in turn.
fn door(n: &mut N, known: u64, k: usize, tied: bool) {
    let rows = rows(k);
    let known = usize::try_from(known).unwrap();
    writes(n, ORDERS, &[0], &rows, |i| u64::try_from(i % known).unwrap() + 1, tied);
}

#[test]
#[ignore = "a count, run alone under callgrind"]
fn tie_count() {
    let case = env::var("TIE_COUNT").expect("TIE_COUNT names the case");
    let words: Vec<&str> = case.split(' ').collect();
    let tied = words.last() == Some(&"tied");
    match words[..] {
        ["door", known, k, _] => {
            let (known, k) = (known.parse().unwrap(), k.parse().unwrap());
            let mut n = knowing(known);
            measured(|| door(&mut n, known, k, tied));
        }
        ["follower", k, _] => {
            let mut n = knowing(1000);
            door(&mut n, 1000, k.parse().unwrap(), tied);
            let mut m = N::new(8);
            let key = key_of(ORDERS, 0);
            let batches: Vec<&Vec<u8>> = n.entries.iter().filter(|(e, _)| *e == key).map(|(_, b)| b).collect();
            measured(|| {
                for b in batches {
                    m.follow(key, b);
                }
            });
        }
        ["lapse", rows_tied] => {
            let r: usize = rows_tied.parse().unwrap();
            let mut n = N::new(7);
            n.gain(ORDERS, 0);
            let g = group_of(&lease(1));
            n.gain(SESSIONS, g);
            n.register(1);
            writes(&mut n, ORDERS, &[0], &rows(r), |_| 1, true);
            let mut gone = 0;
            measured(|| {
                n.tick(2 + SESSION_MS + 10);
                n.ack(key_of(SESSIONS, g));
                while n.proposed(ORDERS, 0) > 0 {
                    gone += n.expiries(ORDERS, 0).len();
                    n.ack(key_of(ORDERS, 0));
                }
            });
            assert_eq!(n.known(), 0, "the lapse applied");
            assert_eq!(gone, r, "every tied row removed");
        }
        _ => panic!("TIE_COUNT: door <known> <k> <tied|plain>, follower <k> <tied|plain>, or lapse <rows>"),
    }
}
