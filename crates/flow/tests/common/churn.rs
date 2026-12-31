//! Rows on subscriptions that come and go: the parts late walks build, and
//! what pictures on one link hold together.

use flow::RingAt;

use super::held::{rows_of, walk_across, Rows};
use super::rows::ends_in;
use super::*;

/// Every row, by name.
pub const ROWS: Table = &[
    ("partition_late_walks_keep_each_part_once", partition_late_walks_keep_each_part_once),
    ("pictures_in_turn_hold_no_more_than_the_cap", pictures_in_turn_hold_no_more_than_the_cap),
    ("a_picture_moves_past_one_not_walked", a_picture_moves_past_one_not_walked),
    ("seeded_clients_hold_the_servers_rows", model::seeded_clients_hold_the_servers_rows),
    (
        "clients_that_lose_what_waits_at_a_close_hold_the_servers_rows",
        model::clients_that_lose_what_waits_at_a_close_hold_the_servers_rows,
    ),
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

/// `subscribe.31`: Node walks a link's pictures in turns, each a little a
/// step, so many parts are being written at once. The rows a link's
/// pictures took and did not send count together against its cap: eight
/// pictures that each fit it and pass it together take turns, and all are
/// served whole.
fn pictures_in_turn_hold_no_more_than_the_cap() -> Result<(), String> {
    let cap = 1000;
    let mut l = links_with(Dials { queue_cap: cap, ..Dials::default() });
    let a = slot("u1");
    load(&mut l, &[(a, 1)]);
    let rows = rows_of(80);
    let mut left: Vec<(u64, Rows)> = Vec::new();
    let mut taken = 0;
    for n in 1..=8 {
        sub(&mut l, L1, n, None);
        let mut p = l.picture(L1, n).ok_or("no picture waits")?;
        let mut next = 0;
        for (k, seq, v) in &rows[..60] {
            if p.row(k, Version::new(0, *seq).unwrap(), v) != Took::Row {
                break;
            }
            next += 1;
        }
        taken += p.spent();
        p.pause();
        left.push((n, rows[next..].to_vec()));
    }
    hold(taken <= cap, &format!("the link's pictures hold {taken} bytes of rows, its cap is {cap}"))?;
    let pics: Vec<(u64, &Rows)> = left.iter().map(|(n, rows)| (*n, rows)).collect();
    let (msgs, _) = walk_across(&mut l, L1, &pics, &mut |_, _| {})?;
    same("ends", ends_in(&msgs), vec![])?;
    for n in 1..=8 {
        same("a picture", joined(&msgs, n)?, (rows.clone(), Some(vec![(a, 1)])))?;
    }
    hold(l.counts().peak <= cap, &format!("peak {} past the cap {cap}", l.counts().peak))
}

/// The part a picture is writing goes when it alone holds a link's room
/// and another picture needs it, so one Node walks no more, as after its
/// resource closed, stops no other. An `END` lets its room go at once.
fn a_picture_moves_past_one_not_walked() -> Result<(), String> {
    for ends in [false, true] {
        let mut l = links_with(Dials { queue_cap: 800, ..Dials::default() });
        let a = slot("u1");
        load(&mut l, &[(a, 1)]);
        sub(&mut l, L1, 1, None);
        let rows = rows_of(80);
        let mut p = l.picture(L1, 1).ok_or("no picture waits")?;
        let took = |(k, seq, v): &(Vec<u8>, u64, Vec<u8>)| p.row(k, Version::new(0, *seq).unwrap(), v);
        // Its rows leave little of a picture's half of the cap, and none of them has gone.
        hold(rows[..30].iter().map(took).all(|t| t == Took::Row), "the first picture takes its rows")?;
        p.pause();
        same("nothing on its way", l.waiting(L1), 0)?;
        sub(&mut l, L1, 2, None);
        if ends {
            step(&mut l, Input::End { link: L1, sub: 1 });
        }
        let (msgs, _) = walk_across(&mut l, L1, &[(2, &rows)], &mut |_, _| {})?;
        same("ends", ends_in(&msgs), vec![])?;
        same("the second picture", joined(&msgs, 2)?, (rows, Some(vec![(a, 1)])))?;
        let first = msgs.iter().any(|m| matches!(m, Msg::Snap { sub: 1, .. }));
        same("the first one's part went", first, !ends)?;
    }
    Ok(())
}
