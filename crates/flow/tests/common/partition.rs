//! A partition's link (selector 2; V5-49 item 3): its runs hold its
//! records alone, one part a batch for all its subscribers, and its place
//! is its slot's.

use flow::{Piece, RingAt};
use wire::flow::BAD_CURSOR;
use wire::frame::Splice;

use super::rows::end;
use super::*;

/// Every row, by name.
pub const ROWS: Table = &[
    ("partition_gets_its_records_only", partition_gets_its_records_only),
    ("partition_batch_without_it_is_no_run", partition_batch_without_it_is_no_run),
    ("partition_part_built_once", partition_part_built_once),
    ("partition_checks_end_bad_cursor", partition_checks_end_bad_cursor),
    ("partition_picture_then_runs", partition_picture_then_runs),
    ("partition_reads_its_own_floor", partition_reads_its_own_floor),
    ("partition_dropped_batch_kept_as_its_part", partition_dropped_batch_kept_as_its_part),
    ("partition_late_joiner_makes_its_part", partition_late_joiner_makes_its_part),
    ("partition_keeps_only_parts_with_records", partition_keeps_only_parts_with_records),
    ("partition_walks_once_a_hold", partition_walks_once_a_hold),
    ("ring_counts_what_it_keeps", ring_counts_what_it_keeps),
    ("late_parts_count_from_their_walk", late_parts_count_from_their_walk),
    ("partition_miss_walks_once_and_lets_go", partition_miss_walks_once_and_lets_go),
    ("partition_held_through_overflow_and_down", partition_held_through_overflow_and_down),
    ("partition_let_go_and_held_again", partition_let_go_and_held_again),
    ("one_time_read_leaves_the_members", one_time_read_leaves_the_members),
    ("partition_late_walk_builds_only_held_parts", partition_late_walk_builds_only_held_parts),
    ("part_touched_is_its_own_slot", part_touched_is_its_own_slot),
    ("part_takes_a_row_key_of_two_steps", part_takes_a_row_key_of_two_steps),
    ("spliced_partition_frame_is_the_whole_frame", spliced_partition_frame_is_the_whole_frame),
    ("partition_run_keeps_outcomes_not_marks", partition_run_keeps_outcomes_not_marks),
    ("partition_is_its_step_tag_and_bytes", partition_is_its_step_tag_and_bytes),
];

/// `subscribe.6`, `positions.1`, a partition's link (selector 2; V5-49
/// item 3): a run holds the batch's records of its partition alone, each
/// whole and in order, and its slots touched name the partition's slot at
/// the batch's last sequence there, another partition's records in the
/// slot counted.
fn partition_gets_its_records_only() -> Result<(), String> {
    let mut l = links();
    let (a, b) = (slot("u1"), slot("u2"));
    let other = twin("u1");
    load(&mut l, &[(a, 0), (b, 0)]);
    part_sub(&mut l, L1, 1, "u1", &[(a, 0)]);
    let recs = [rec(1, "u1", 1), rec(2, &other, 2), rec(1, "u2", 3), rec(3, "u1", 4), rec(4, &other, 5)];
    apply(&mut l, &batch(&recs, T));
    let fx = seal(&mut l);
    let msgs = decode(&frame_of(&fx, L1)?)?;
    same("delta", msgs, vec![Msg::Delta { sub: 1, touched: vec![(a, 4)], runs: vec![(T, vec![1, 3])], at: vec![] }])?;
    // The run's records are the batch's own bytes, each whole.
    let mut want = rec(1, "u1", 1);
    want.extend(rec(3, "u1", 4));
    let shared: Vec<Vec<u8>> = fx
        .pieces
        .iter()
        .filter_map(|p| match p {
            Piece::Shared(r) => Some(r.bytes().to_vec()),
            Piece::Own(_) => None,
        })
        .collect();
    same("parts", shared.len(), 1)?;
    hold(shared[0].ends_with(&want), "the part ends with the run's records")
}

/// A batch with no record of a partition is no run on its link, though it
/// touched the partition's slot; the next run's slots touched move past
/// that batch's records too.
fn partition_batch_without_it_is_no_run() -> Result<(), String> {
    let mut l = links();
    let a = slot("u1");
    let other = twin("u1");
    load(&mut l, &[(a, 0)]);
    part_sub(&mut l, L1, 1, "u1", &[(a, 0)]);
    apply(&mut l, &batch(&[rec(1, &other, 1)], T));
    let fx = seal(&mut l);
    hold(frame_of(&fx, L1).is_err(), "a frame for a batch with none of its records")?;
    apply(&mut l, &batch(&[rec(2, "u1", 1), rec(3, &other, 1)], T + 5));
    same(
        "delta",
        sealed(&mut l, L1)?,
        vec![Msg::Delta { sub: 1, touched: vec![(a, 3)], runs: vec![(T + 5, vec![2])], at: vec![] }],
    )
}

/// `subscribe.32`, CL4: a partition's records of a batch are copied once,
/// whoever holds the partition, and their checksum is worked out once per
/// batch and partition: two links of `u1`, one of `u2` and a whole
/// resource's subscription share three parts of one batch.
fn partition_part_built_once() -> Result<(), String> {
    let mut l = links();
    let (a, b) = (slot("u1"), slot("u2"));
    load(&mut l, &[(a, 0), (b, 0)]);
    part_sub(&mut l, L1, 1, "u1", &[(a, 0)]);
    part_sub(&mut l, L2, 1, "u1", &[(a, 0)]);
    part_sub(&mut l, L3, 1, "u2", &[(b, 0)]);
    sub(&mut l, L3, 2, Some(0));
    apply(&mut l, &batch(&[rec(1, "u1", 1), rec(1, "u2", 2)], T));
    let fx = seal(&mut l);
    same("frames", frames(&fx).len(), 3)?;
    let shared: Vec<&flow::Records> = fx
        .pieces
        .iter()
        .filter_map(|p| match p {
            Piece::Shared(r) => Some(r),
            Piece::Own(_) => None,
        })
        .collect();
    same("shared parts", shared.len(), 4)?;
    // Two pieces share a part when their bytes are the same bytes, not a
    // copy.
    let distinct = (0..shared.len())
        .filter(|&i| !(0..i).any(|j| shared[j].bytes().as_ptr() == shared[i].bytes().as_ptr()))
        .count();
    same("distinct parts", distinct, 3)?;
    same("parts built", l.counts().parts, 3)
}

/// A partition's link whose partition is not the group's, or whose cursor
/// names a slot that is not the partition's, ends `bad-cursor` (client
/// DESIGN 2.10); its own slot is taken.
fn partition_checks_end_bad_cursor() -> Result<(), String> {
    let mut l = links();
    let (a, b) = (slot("u1"), slot("u2"));
    load(&mut l, &[(a, 0), (b, 0)]);
    let away = (0..).map(|i| format!("p{i}")).find(|k| slot(k) != a && slot(k) != b).unwrap_or_default();
    part_sub(&mut l, L1, 1, &away, &[]);
    part_sub(&mut l, L1, 2, "u1", &[(b, 0)]);
    part_sub(&mut l, L1, 3, "u1", &[(a, 0)]);
    same("ends", sealed(&mut l, L1)?, vec![end(1, BAD_CURSOR), end(2, BAD_CURSOR)])?;
    hold(l.has(L1, 3), "the partition's own slot is taken")
}

/// A partition's link from now: its picture holds its partition's rows
/// alone and names its slot alone, at the fold's sequence; then it stays
/// and gets its runs.
fn partition_picture_then_runs() -> Result<(), String> {
    let mut l = links();
    let (a, b) = (slot("u1"), slot("u2"));
    let other = twin("u1");
    load(&mut l, &[(a, 3), (b, 1)]);
    let fx = part_sub(&mut l, L1, 1, "u1", &[]);
    same("effects", kinds(&fx), vec!["picture"])?;
    picture(&mut l, L1, 1, &[("u1", 2, 1), (other.as_str(), 3, 2), ("u2", 1, 3)])?;
    let want = Msg::Snap {
        sub: 1,
        first: true,
        last: true,
        place: Some(vec![(a, 3)]),
        at: None,
        rows: vec![(key("u1"), 2, int(1))],
        piece: None,
        cut: false,
        head: None,
    };
    same("picture", sealed(&mut l, L1)?, vec![want])?;
    apply(&mut l, &batch(&[rec(4, "u1", 5), rec(2, "u2", 6)], T));
    same(
        "delta",
        sealed(&mut l, L1)?,
        vec![Msg::Delta { sub: 1, touched: vec![(a, 4)], runs: vec![(T, vec![4])], at: vec![] }],
    )
}

/// A partition's link reads its own slot's floor alone: another slot's
/// floor past the cursor sends it no picture; its own slot's does.
fn partition_reads_its_own_floor() -> Result<(), String> {
    let mut l = links();
    let (a, b) = (slot("u1"), slot("u2"));
    load(&mut l, &[(a, 0), (b, 5)]);
    let fx = part_sub(&mut l, L1, 1, "u1", &[(a, 0)]);
    same("its own slot kept", kinds(&fx), Vec::<&str>::new())?;
    load(&mut l, &[(a, 3), (b, 5)]);
    let fx = part_sub(&mut l, L1, 2, "u1", &[(a, 1)]);
    same("its own slot below its floor", kinds(&fx), vec!["picture"])
}

/// A batch the ring drops while a partition's link is owed it waits in its
/// queue as its part, and counts the part's bytes, not the batch's.
fn partition_dropped_batch_kept_as_its_part() -> Result<(), String> {
    let (a, b) = (slot("u1"), slot("u2"));
    let mut recs = vec![rec(1, "u1", 1)];
    recs.extend((1..=20).map(|q| rec(q, "u2", 2)));
    let first = batch(&recs, T);
    let mut l = links_with(Dials { ring_cap: wire::num::len64(&first), ..Dials::default() });
    load(&mut l, &[(a, 0), (b, 0)]);
    part_sub(&mut l, L1, 1, "u1", &[(a, 0)]);
    apply(&mut l, &first);
    apply(&mut l, &batch(&[rec(2, "u1", 2)], T + 1));
    // A run in the queue costs its records and the most its time step and
    // count take, 16 bytes.
    same("held", l.waiting(L1), wire::num::len64(&rec(1, "u1", 1)) + 16)?;
    let want = Msg::Delta { sub: 1, touched: vec![(a, 2)], runs: vec![(T, vec![1]), (1, vec![2])], at: vec![] };
    same("delta", sealed(&mut l, L1)?, vec![want])
}

/// A partition's link that joins after its batches were applied has their
/// parts made when it first needs them, once for every subscriber of the
/// partition.
fn partition_late_joiner_makes_its_part() -> Result<(), String> {
    let mut l = links();
    let a = slot("u1");
    load(&mut l, &[(a, 0)]);
    apply(&mut l, &batch(&[rec(1, "u1", 1), rec(2, &twin("u1"), 2)], T));
    part_sub(&mut l, L1, 1, "u1", &[(a, 0)]);
    part_sub(&mut l, L2, 1, "u1", &[(a, 0)]);
    let fx = seal(&mut l);
    for link in [L1, L2] {
        let want = Msg::Delta { sub: 1, touched: vec![(a, 2)], runs: vec![(T, vec![1])], at: vec![] };
        same("delta", decode(&frame_of(&fx, link)?)?, vec![want])?;
    }
    same("parts built", l.counts().parts, 1)
}

/// A batch keeps only the parts that hold a record,
/// of the partitions the group's members hold; none for a partition held
/// that it has no record of, and none at all while no partition is held.
fn partition_keeps_only_parts_with_records() -> Result<(), String> {
    let mut l = links();
    let (a, b) = (slot("u1"), slot("u2"));
    load(&mut l, &[(a, 0), (b, 0)]);
    apply(&mut l, &batch(&[rec(1, "u1", 1)], T));
    same("none held", l.parts(RingAt { group: G, n: 0 }), (0, 0))?;
    part_sub(&mut l, L1, 1, "u1", &[(a, 1)]);
    part_sub(&mut l, L1, 2, "u1", &[(a, 1)]);
    for k in 0..20 {
        let key = format!("p{k}");
        let ks = slot(&key);
        load(&mut l, &[(a, 1), (b, 0), (ks, 0)]);
        part_sub(&mut l, L2, 10 + k, &key, &[(ks, 0)]);
    }
    load(&mut l, &[(a, 1), (b, 0)]);
    let r = rec(2, "u1", 1);
    apply(&mut l, &batch(&[r.clone(), rec(1, "u2", 1)], T));
    same("one part", l.parts(RingAt { group: G, n: 1 }), (1, part_cost("u1", &[&r])))?;
    apply(&mut l, &batch(&[rec(2, "u2", 1)], T));
    same("no part held has a record", l.parts(RingAt { group: G, n: 2 }), (0, 0))
}

/// The walk that reads a batch builds the parts of the
/// partitions held; a later need, of a batch last walked before its
/// partition's hold began, walks it once more and builds the part of every
/// partition held then. Subscribers that join in one step share that walk,
/// one of a partition held since needs none, and one of a partition held
/// later walks the batch again.
fn partition_walks_once_a_hold() -> Result<(), String> {
    let mut l = links();
    let (a, b, c, d) = (slot("u1"), slot("u2"), slot("u3"), slot("u4"));
    load(&mut l, &[(a, 0), (b, 0), (c, 0), (d, 0)]);
    part_sub(&mut l, L1, 1, "u1", &[(a, 0)]);
    for seq in 1..=3 {
        apply(&mut l, &batch(&[rec(seq, "u1", 1), rec(seq, "u2", 1), rec(seq, "u3", 1), rec(seq, "u4", 1)], T));
    }
    seal(&mut l);
    same("held from the start", l.counts().walks, 0)?;
    part_sub(&mut l, L2, 1, "u2", &[(b, 0)]);
    part_sub(&mut l, L3, 1, "u3", &[(c, 0)]);
    let fx = seal(&mut l);
    let want = |sub: u64, s: u16| Msg::Delta {
        sub,
        touched: vec![(s, 3)],
        runs: vec![(T, vec![1]), (0, vec![2]), (0, vec![3])],
        at: vec![],
    };
    same("late, u2", decode(&frame_of(&fx, L2)?)?, vec![want(1, b)])?;
    same("late, u3", decode(&frame_of(&fx, L3)?)?, vec![want(1, c)])?;
    same("one walk of each batch for both", l.counts().walks, 3)?;
    same("u1's, u2's and u3's parts", l.parts(RingAt { group: G, n: 0 }).0, 3)?;
    part_sub(&mut l, L4, 1, "u2", &[(b, 0)]);
    same("held since", sealed(&mut l, L4)?, vec![want(1, b)])?;
    same("no walk for a partition held since", l.counts().walks, 3)?;
    part_sub(&mut l, L4, 2, "u4", &[(d, 0)]);
    let got = sealed(&mut l, L4)?;
    same("held later", got, vec![want(2, d)])?;
    same("a walk of each batch for it", l.counts().walks, 6)
}

/// The ring's cap counts what the ring keeps, not only its
/// batches' bytes: each batch's bytes, 16 for each slot it touched and its
/// entry, and each part's records, its partition's step and the part. So
/// a ring of small batches, or of batches whose partitions are held, drops
/// its oldest sooner than its bytes alone would say.
fn ring_counts_what_it_keeps() -> Result<(), String> {
    let mut l = links();
    let (a, b) = (slot("u1"), slot("u2"));
    hold(a != b, "two slots")?;
    load(&mut l, &[(a, 0), (b, 0)]);
    let first = batch(&[rec(1, "u1", 1), rec(1, "u2", 1)], T);
    apply(&mut l, &first);
    let plain = |b: &[u8]| wire::num::len64(b) + flow::ENTRY_COST + 2 * flow::TOUCHED_COST;
    same("a batch of two slots", l.ring(G), (1, plain(&first)))?;
    part_sub(&mut l, L1, 1, "u1", &[(a, 1)]);
    part_sub(&mut l, L2, 1, "u2", &[(b, 1)]);
    let (r1, r2) = (rec(2, "u1", 1), rec(2, "u2", 1));
    let second = batch(&[r1.clone(), r2.clone()], T);
    apply(&mut l, &second);
    let parts = part_cost("u1", &[&r1]) + part_cost("u2", &[&r2]);
    same("its parts", l.parts(RingAt { group: G, n: 1 }), (2, parts))?;
    same("the ring", l.ring(G), (2, plain(&first) + plain(&second) + parts))
}

/// A part a late walk builds counts from then, while the ring
/// holds its batch, and the ring drops its oldest batches to fit at the
/// next batch it takes.
fn late_parts_count_from_their_walk() -> Result<(), String> {
    let (a, b) = (slot("u1"), slot("u2"));
    let one = |seq| batch(&[rec(seq, "u1", 1), rec(seq, "u2", 1)], T);
    let mut l = links_with(Dials { ring_cap: 3 * held(&one(1)), ..Dials::default() });
    load(&mut l, &[(a, 0), (b, 0)]);
    apply(&mut l, &one(1));
    apply(&mut l, &one(2));
    part_sub(&mut l, L1, 1, "u1", &[(a, 0)]);
    seal(&mut l);
    let part = part_cost("u1", &[&rec(1, "u1", 1)]);
    same("counted from the walk", l.ring(G), (2, 2 * held(&one(1)) + 2 * part))?;
    apply(&mut l, &one(3));
    same("fit at the next batch", l.ring(G), (2, 2 * held(&one(1)) + 2 * part))
}

/// A need of a partition held since before a batch walks
/// nothing more; a need of one held later walks the batch once, however
/// many subscribers of it join in the step; and the last subscriber's
/// `END` lets the partition go, so the next batch keeps no part of it.
fn partition_miss_walks_once_and_lets_go() -> Result<(), String> {
    let mut l = links();
    let a = slot("u1");
    let w = twin("u1");
    load(&mut l, &[(a, 0)]);
    part_sub(&mut l, L1, 1, "u1", &[(a, 0)]);
    apply(&mut l, &batch(&[rec(1, &w, 1)], T));
    seal(&mut l);
    same("a held partition's miss", l.counts().walks, 0)?;
    apply(&mut l, &batch(&[rec(2, "u1", 1)], T));
    part_sub(&mut l, L2, 1, &w, &[(a, 1)]);
    part_sub(&mut l, L3, 1, &w, &[(a, 1)]);
    seal(&mut l);
    same("one more walk for both", l.counts().walks, 1)?;
    step(&mut l, Input::End { link: L1, sub: 1 });
    apply(&mut l, &batch(&[rec(3, "u1", 1)], T));
    same("let go", l.parts(RingAt { group: G, n: 2 }), (0, 0))
}

/// A partition's link cut for its queue leaves its group at once, and a
/// `Down` after does not leave again: the other link of the partition
/// still holds it, so its next batch's part is built in the apply's walk,
/// with no walk after.
fn partition_held_through_overflow_and_down() -> Result<(), String> {
    let a = slot("u1");
    let b0 = batch(&[rec(1, "u1", 1)], T);
    let mut l = links_with(Dials { ring_cap: wire::num::len64(&b0), queue_cap: 70, ..Dials::default() });
    load(&mut l, &[(a, 0)]);
    part_sub(&mut l, L1, 1, "u1", &[(a, 0)]);
    part_sub(&mut l, L2, 1, "u1", &[(a, 0)]);
    apply(&mut l, &b0);
    seal(&mut l);
    let w2 = l.waiting(L2);
    step(&mut l, Input::Sent { link: L2, bytes: w2 });
    apply(&mut l, &batch(&[rec(2, "u1", 1)], T));
    seal(&mut l);
    let w2 = l.waiting(L2);
    step(&mut l, Input::Sent { link: L2, bytes: w2 });
    apply(&mut l, &batch(&[rec(3, "u1", 1)], T));
    same("L1 cut, L2 stays", l.members(G), 1)?;
    step(&mut l, Input::Down { link: L1 });
    same("members after the down", l.members(G), 1)?;
    apply(&mut l, &batch(&[rec(4, "u1", 1)], T));
    let msgs = sealed(&mut l, L2)?;
    same("runs", msgs.len(), 1)?;
    same("no walk after", l.counts().walks, 0)
}

/// A partition let go and held again is held from the second hold on: a
/// batch applied while no one held it has its part made when a later
/// subscriber needs it.
fn partition_let_go_and_held_again() -> Result<(), String> {
    let mut l = links();
    let a = slot("u1");
    load(&mut l, &[(a, 0)]);
    part_sub(&mut l, L1, 1, "u1", &[(a, 0)]);
    apply(&mut l, &batch(&[rec(1, "u1", 1)], T));
    seal(&mut l);
    step(&mut l, Input::End { link: L1, sub: 1 });
    apply(&mut l, &batch(&[rec(2, "u1", 2)], T));
    part_sub(&mut l, L2, 1, "u1", &[(a, 1)]);
    same(
        "delta",
        sealed(&mut l, L2)?,
        vec![Msg::Delta { sub: 1, touched: vec![(a, 2)], runs: vec![(T, vec![2])], at: vec![] }],
    )
}

/// `subscribe.28`: a one-time read is a member of its group only until its
/// picture ends.
fn one_time_read_leaves_the_members() -> Result<(), String> {
    let mut l = links();
    load(&mut l, &[(slot("u1"), 2)]);
    read_one(&mut l, L1, 1, "u1", &[]);
    same("while its picture waits", l.members(G), 1)?;
    picture(&mut l, L1, 1, &[("u1", 1, 1)])?;
    seal(&mut l);
    same("after", l.members(G), 0)
}

/// A late walk builds the parts of the partitions held, and
/// none of a partition no member holds: a subscriber of a partition with
/// no record in the ring walks it and leaves no part behind.
fn partition_late_walk_builds_only_held_parts() -> Result<(), String> {
    let mut l = links();
    let a = slot("u1");
    let w = twin("u1");
    load(&mut l, &[(a, 0)]);
    for seq in 1..=3 {
        apply(&mut l, &batch(&[rec(seq, "u1", 1)], T));
    }
    part_sub(&mut l, L1, 1, &w, &[(a, 0)]);
    same("nothing to send", kinds(&seal(&mut l)), Vec::<&str>::new())?;
    same("a walk of each batch", l.counts().walks, 3)?;
    for n in 0..3 {
        same("no part of a partition no one holds", l.parts(RingAt { group: G, n }), (0, 0))?;
    }
    Ok(())
}

/// F2's pick (partition) 1: a part's slots touched is its partition's
/// slot alone, at the batch's last sequence there, whichever slot of the
/// batch is lower.
fn part_touched_is_its_own_slot() -> Result<(), String> {
    let mut l = links();
    let (a, b) = (slot("u1"), slot("u2"));
    hold(a < b, "u1's slot is below u2's")?;
    load(&mut l, &[(a, 0), (b, 0)]);
    part_sub(&mut l, L1, 1, "u2", &[(b, 0)]);
    apply(&mut l, &batch(&[rec(1, "u1", 1), rec(2, "u1", 1), rec(3, "u1", 1), rec(1, "u2", 7)], T));
    same(
        "delta",
        sealed(&mut l, L1)?,
        vec![Msg::Delta { sub: 1, touched: vec![(b, 1)], runs: vec![(T, vec![1])], at: vec![] }],
    )
}

/// A record whose row key has two steps (a system resource's, held at
/// depth 2) is its first step's partition's.
fn part_takes_a_row_key_of_two_steps() -> Result<(), String> {
    let mut l = links();
    let a = slot("u1");
    load(&mut l, &[(a, 0)]);
    part_sub(&mut l, L1, 1, "u1", &[(a, 0)]);
    let mut rest = vec![0u8];
    put_varint(&mut rest, 1);
    put_u64(&mut rest, 9);
    put_varint(&mut rest, 1);
    put_varint(&mut rest, 1);
    put_steps(&mut rest, &[Step::Text("u1"), Step::Text("x")]);
    put_steps(&mut rest, &[]);
    rest.push(5);
    put_int(&mut rest, 3);
    let mut deep = Vec::new();
    put_varint(&mut deep, wire::num::len64(&rest));
    deep.extend_from_slice(&rest);
    apply(&mut l, &batch(&[deep], T));
    same(
        "delta",
        sealed(&mut l, L1)?,
        vec![Msg::Delta { sub: 1, touched: vec![(a, 1)], runs: vec![(T, vec![1])], at: vec![] }],
    )
}

/// `subscribe.32` for a part: a partition's frame, spliced with each part
/// in its gap and sealed over the parts' checksums, is the whole frame
/// byte for byte, and reads.
fn spliced_partition_frame_is_the_whole_frame() -> Result<(), String> {
    let mut l = links();
    let (a, b) = (slot("u1"), slot("u2"));
    load(&mut l, &[(a, 0), (b, 0)]);
    part_sub(&mut l, L1, 1, "u1", &[(a, 0)]);
    apply(&mut l, &batch(&[rec(1, "u1", 1), rec(1, "u2", 2)], T));
    apply(&mut l, &batch(&[rec(1, "u2", 3), rec(2, "u1", 4)], T + 1));
    let fx = seal(&mut l);
    let pieces = pieces_of(&fx, L1).ok_or("no frame")?;
    let (mut out, mut splices) = (Vec::new(), Vec::<Splice>::new());
    wire::frame::begin(&mut out);
    fx.put_frame(pieces, &mut out, &mut splices);
    wire::frame::seal(&mut out, 1, &splices).map_err(|e| format!("{e:?}"))?;
    let parts: Vec<Vec<u8>> = fx
        .frame(pieces)
        .iter()
        .filter_map(|p| match p {
            Piece::Shared(r) => Some(r.bytes().to_vec()),
            Piece::Own(_) => None,
        })
        .collect();
    same("parts", parts.len(), 1)?;
    let mut sent = Vec::new();
    let mut from = 0;
    for (s, part) in splices.iter().zip(&parts) {
        sent.extend_from_slice(&out[from..wire::num::ix64(s.at)]);
        sent.extend_from_slice(part);
        from = wire::num::ix64(s.at);
    }
    sent.extend_from_slice(&out[from..]);
    let mut whole = Vec::new();
    fx.whole_frame(pieces, 1, &mut whole).map_err(|e| format!("{e:?}"))?;
    same("bytes", sent.clone(), whole)?;
    wire::frame::read(&sent, wire::frame::CAP).map_err(|e| format!("{e:?}"))?;
    Ok(())
}

/// A bare mark names an output slot and no partition, so it is in no
/// partition's run but counts in its slot's last sequence; an outcome
/// (kind 1) on the partition's row is the partition's.
fn partition_run_keeps_outcomes_not_marks() -> Result<(), String> {
    let mut l = links();
    let a = slot("u1");
    load(&mut l, &[(a, 0)]);
    part_sub(&mut l, L1, 1, "u1", &[(a, 0)]);
    apply(&mut l, &batch(&[rec(1, "u1", 1), outcome(2, "u1"), mark(3, a)], T));
    same(
        "delta",
        sealed(&mut l, L1)?,
        vec![Msg::Delta { sub: 1, touched: vec![(a, 3)], runs: vec![(T, vec![1, 2])], at: vec![] }],
    )
}

/// The text "5" and the number 53 share a slot, their payload one byte,
/// 0x35, but are two partitions: a partition is its first step's tag and
/// bytes both.
fn partition_is_its_step_tag_and_bytes() -> Result<(), String> {
    let mut l = links();
    let a = slot("5");
    same("one slot", wire::slot::slot_of(&[0x35], wire::slot::SLOT_MASK), a)?;
    load(&mut l, &[(a, 0)]);
    part_sub(&mut l, L1, 1, "5", &[(a, 0)]);
    apply(&mut l, &batch(&[rec(1, "5", 1), rec_number(2, 53, 2)], T));
    same(
        "delta",
        sealed(&mut l, L1)?,
        vec![Msg::Delta { sub: 1, touched: vec![(a, 2)], runs: vec![(T, vec![1])], at: vec![] }],
    )
}
