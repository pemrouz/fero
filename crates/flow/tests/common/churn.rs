//! Rows on subscriptions that come and go: the parts late walks build.

use flow::RingAt;

use super::*;

/// Every row, by name.
pub const ROWS: Table = &[
    ("partition_late_walks_keep_each_part_once", partition_late_walks_keep_each_part_once),
];

/// A batch keeps one part a partition, whatever the order its partitions
/// come to be held in: a late walk adds the parts the batch lacks, and none
/// it has, so its parts' records are at most its own and the ring's cap
/// counts each part once.
fn partition_late_walks_keep_each_part_once() -> Result<(), String> {
    let mut l = links();
    let keys = ["u5", "u4", "u3", "u2", "u1"];
    load(&mut l, &keys.map(|k| (slot(k), 0)));
    let recs = keys.map(|k| rec(1, k, 1));
    let b = batch(&recs, T);
    apply(&mut l, &b);
    let mut cost = 0;
    for ((k, r), n) in keys.iter().zip(&recs).zip(1u64..) {
        part_sub(&mut l, L1, n, k, &[(slot(k), 0)]);
        seal(&mut l);
        cost += part_cost(k, &[r]);
        same(&format!("parts with {n} partitions held"), l.parts(RingAt { group: G, n: 0 }), (n, cost))?;
    }
    same("the ring", l.ring(G), (1, held(&b) + cost))
}
