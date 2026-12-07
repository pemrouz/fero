//! The rows of the F-flow event table. Each names the rule it holds.

use flow::{Dials, Effect, Effects, Input, Piece, RingAt};
use wire::flow::{BAD_CURSOR, EXPIRED, LOG, RETRY};
use wire::frame::Splice;
use wire::value::Keys;
use wire::Version;

use super::*;

/// Every row, by name.
pub const ROWS: &[(&str, Row)] = &[
    ("state_sub_before_loaded_retries", state_sub_before_loaded_retries),
    ("log_sub_before_loaded_retries", log_sub_before_loaded_retries),
    ("state_cursor_past_fold_retries", state_cursor_past_fold_retries),
    ("log_cursor_past_fold_retries", log_cursor_past_fold_retries),
    ("bad_cursors_end_bad_cursor", bad_cursors_end_bad_cursor),
    ("empty_cursor_gets_picture_then_deltas", empty_cursor_gets_picture_then_deltas),
    ("delta_of_two_runs_is_golden", delta_of_two_runs_is_golden),
    ("delta_of_step_zero_is_golden", delta_of_step_zero_is_golden),
    ("one_time_read_is_golden", one_time_read_is_golden),
    ("cursor_joins_the_ring", cursor_joins_the_ring),
    ("cursor_below_floor_gets_picture", cursor_below_floor_gets_picture),
    ("log_from_now", log_from_now),
    ("log_cursor_gets_batches_whole_in_order", log_cursor_gets_batches_whole_in_order),
    ("log_below_floor_expires", log_below_floor_expires),
    ("batches_before_loaded_join_the_ring", batches_before_loaded_join_the_ring),
    ("end_drops_the_subscription", end_drops_the_subscription),
    ("every_subscriber_gets_each_batch", every_subscriber_gets_each_batch),
    ("records_part_built_once", records_part_built_once),
    ("time_steps_from_the_last_sent", time_steps_from_the_last_sent),
    ("slots_touched_from_the_records", slots_touched_from_the_records),
    ("full_queue_ends_backpressure_and_closes", full_queue_ends_backpressure_and_closes),
    ("sent_frees_the_queue", sent_frees_the_queue),
    ("down_drops_the_link", down_drops_the_link),
    ("frame_budget_splits_a_round", frame_budget_splits_a_round),
    ("empty_entry_is_skipped", empty_entry_is_skipped),
    ("bad_batch_ends_the_group", bad_batch_ends_the_group),
    ("gap_raises_the_floor", gap_raises_the_floor),
    ("loaded_past_seen_raises_the_floor", loaded_past_seen_raises_the_floor),
    ("ring_cap_drops_the_oldest", ring_cap_drops_the_oldest),
    ("spliced_frame_is_the_whole_frame", spliced_frame_is_the_whole_frame),
    ("sub_number_used_again_replaces", sub_number_used_again_replaces),
    ("big_picture_goes_in_parts", big_picture_goes_in_parts),
];

/// An end on the local link: sub, code, and the earliest place's slots and
/// sequences.
type Ended = (u64, u8, Option<Vec<(u16, u64)>>);

/// The local link's ends of a step.
fn ended(fx: &Effects) -> Vec<Ended> {
    fx.list
        .iter()
        .filter_map(|e| match e {
            Effect::Ended { sub, code, earliest, .. } => {
                Some((*sub, *code, earliest.map(|s| fx.places(s).iter().map(|&(s, v)| (s, v.seq())).collect())))
            }
            _ => None,
        })
        .collect()
}

/// The local link's batches of a step.
fn batches(fx: &Effects) -> Vec<RingAt> {
    fx.list
        .iter()
        .filter_map(|e| match e {
            Effect::Batch { at, .. } => Some(*at),
            _ => None,
        })
        .collect()
}

fn end(sub: u64, code: u8) -> Msg {
    Msg::End { sub, code, earliest: None }
}

fn u1(seq: u64, time: u64) -> Vec<u8> {
    batch(&[rec(seq, "u1", 1)], time)
}

/// `subscribe.1`, `subscribe.7`: a picture comes only from a loaded fold;
/// a server that cannot serve answers `retry` (`msg-end-retry`).
fn state_sub_before_loaded_retries() -> Result<(), String> {
    let mut l = links();
    let fx = sub(&mut l, L1, 1, &[]);
    same("effects", kinds(&fx), vec![])?;
    let fx = seal(&mut l);
    same("frame", frame_of(&fx, L1)?, golden("msg-end-retry"))?;
    hold(!l.has(L1, 1), "the subscription is gone")
}

/// `subscribe.4`, `subscribe.7`: records come only from a loaded fold.
fn log_sub_before_loaded_retries() -> Result<(), String> {
    let mut l = links();
    apply(&mut l, &u1(1, T));
    let fx = log_sub(&mut l, 1, &[]);
    same("ended", ended(&fx), vec![(1, RETRY, None)])?;
    same("batches", batches(&fx), vec![])
}

/// `subscribe.2`, `subscribe.7`: a picture only once the fold reached the
/// cursor.
fn state_cursor_past_fold_retries() -> Result<(), String> {
    let mut l = links();
    load(&mut l, &[(slot("u1"), 4)]);
    sub(&mut l, L1, 1, &[(slot("u1"), 5)]);
    same("messages", sealed(&mut l, L1)?, vec![end(1, RETRY)])?;
    // At the fold, it joins.
    let fx = sub(&mut l, L1, 2, &[(slot("u1"), 4)]);
    same("effects", kinds(&fx), vec![])?;
    hold(l.has(L1, 2), "joined at the fold")
}

/// `subscribe.5`, `subscribe.7`: records only up to the fold.
fn log_cursor_past_fold_retries() -> Result<(), String> {
    let mut l = links();
    load(&mut l, &[(slot("u1"), 4)]);
    let fx = log_sub(&mut l, 1, &[(slot("u1"), 5)]);
    same("ended", ended(&fx), vec![(1, RETRY, None)])?;
    let fx = log_sub(&mut l, 2, &[(slot("u1"), 4)]);
    same("ended at the fold", ended(&fx), vec![])
}

/// A `SUB` this server cannot read as its own ends `bad-cursor`.
fn bad_cursors_end_bad_cursor() -> Result<(), String> {
    let mut l = links();
    let (a, b) = (slot("u1"), slot("u2"));
    load(&mut l, &[(a, 3)]);
    // Another resource.
    sub_with(&mut l, L1, SubArgs { sub: 1, resource: [8; 16], ..SubArgs::default() });
    // A slot not the group's.
    sub(&mut l, L1, 2, &[(b, 0)]);
    // Another epoch.
    let v = Version::new(1, 0).unwrap();
    sub_versions(&mut l, L1, SubArgs { sub: 3, ..SubArgs::default() }, &[(a, v)]);
    // Log mode on a remote link.
    sub_with(&mut l, L1, SubArgs { sub: 4, mode: LOG, ..SubArgs::default() });
    // A one-time read of a partition not the group's.
    read_one(&mut l, L1, 5, "u2", &[]);
    let want: Vec<Msg> = (1..=5).map(|s| end(s, BAD_CURSOR)).collect();
    same("remote", sealed(&mut l, L1)?, want)?;
    // State mode on the local link.
    let fx = sub(&mut l, LOCAL, 6, &[]);
    same("local", ended(&fx), vec![(6, BAD_CURSOR, None)])
}

/// `subscribe.3`: an empty cursor gets a picture, its rows and the place
/// they are good at; then each later batch.
fn empty_cursor_gets_picture_then_deltas() -> Result<(), String> {
    let mut l = links();
    let (a, b) = (slot("u1"), slot("u2"));
    load(&mut l, &[(a, 7), (b, 3)]);
    let fx = sub(&mut l, L1, 1, &[]);
    same("effects", kinds(&fx), vec!["picture"])?;
    hold(
        matches!(fx.list[0], Effect::NeedPicture { link: L1, sub: 1, group: G }),
        "the picture names its link, sub and group",
    )?;
    picture(&mut l, L1, 1, &[("u1", 7, 1), ("u2", 3, 2)])?;
    let want = Msg::Snap {
        sub: 1,
        first: true,
        last: true,
        place: Some(vec![(a, 7), (b, 3)]),
        rows: vec![(key("u1"), 7, int(1)), (key("u2"), 3, int(2))],
    };
    same("picture", sealed(&mut l, L1)?, vec![want])?;
    apply(&mut l, &u1(8, T));
    let want = Msg::Delta { sub: 1, touched: vec![(a, 8)], runs: vec![(T, vec![8])] };
    same("delta", sealed(&mut l, L1)?, vec![want])
}

/// The runs of golden file `name`: each one's records' bytes and count.
fn golden_runs(name: &str) -> Vec<(Vec<u8>, u32)> {
    let msg = golden(name);
    let mut keys = Keys::new();
    let d = wire::flow::delta(body(&msg), &mut keys).unwrap();
    d.runs.map(|r| (r.bytes.to_vec(), u32::try_from(r.count).unwrap())).collect()
}

/// `subscribe.41`, `positions.1`, `subscribe.32`: two batches in a round
/// make one `DELTA` of two runs, byte for byte `msg-delta`: the slots both
/// touched, each at its last sequence, the first step the writer time and
/// the second the twelve milliseconds since.
fn delta_of_two_runs_is_golden() -> Result<(), String> {
    let mut l = links();
    load(&mut l, &[(9, 6), (slot("u1"), 4)]);
    sub(&mut l, L1, 1, &[(9, 6), (slot("u1"), 4)]);
    for ((records, count), time) in golden_runs("msg-delta").into_iter().zip([T, T + 12]) {
        apply(&mut l, &batch_of(&records, count, time));
    }
    let fx = seal(&mut l);
    same("frame", frame_of(&fx, L1)?, golden("msg-delta"))
}

/// `subscribe.41`: a run written at the same time as the last one sent on
/// the subscription has a step of 0 (`msg-delta-one`).
fn delta_of_step_zero_is_golden() -> Result<(), String> {
    let mut l = links();
    load(&mut l, &[(slot("l"), 6)]);
    sub(&mut l, L1, 2, &[(slot("l"), 6)]);
    apply(&mut l, &batch(&[rec(7, "l", 1)], T));
    seal(&mut l);
    for (records, count) in golden_runs("msg-delta-one") {
        apply(&mut l, &batch_of(&records, count, T));
    }
    let fx = seal(&mut l);
    same("frame", frame_of(&fx, L1)?, golden("msg-delta-one"))
}

/// `subscribe.28`, `subscribe.3`: a one-time read gets its partition's
/// rows, the place of its slot, then `END end` (`msg-snap-whole`,
/// `msg-end`), and is gone.
fn one_time_read_is_golden() -> Result<(), String> {
    let mut l = links();
    load(&mut l, &[(slot("u1"), 7), (slot("u2"), 3)]);
    let fx = read_one(&mut l, L1, 1, "u1", &[(slot("u1"), 7)]);
    same("effects", kinds(&fx), vec!["picture"])?;
    let snap = golden("msg-snap-whole");
    let mut keys = Keys::new();
    let s = wire::flow::snap(snap[1], body(&snap), &mut keys).unwrap();
    let row = s.rows.clone().next().unwrap();
    let mut p = l.picture(L1, 1).ok_or("no picture waits")?;
    p.row(&key("u2"), Version::new(0, 3).unwrap(), &int(2));
    p.row(row.key.bytes(), row.version, row.value);
    p.end();
    let fx = seal(&mut l);
    let mut want = snap.clone();
    want.extend_from_slice(&golden("msg-end"));
    same("frame", frame_of(&fx, L1)?, want)?;
    hold(!l.has(L1, 1), "the read is gone")?;
    apply(&mut l, &u1(8, T));
    same("after", frames(&seal(&mut l)), vec![])
}

/// A cursor at or above the floor joins the ring at its first batch with a
/// record past the cursor, and gets every batch from there.
fn cursor_joins_the_ring() -> Result<(), String> {
    let mut l = links();
    let a = slot("u1");
    load(&mut l, &[(a, 0)]);
    for (seq, time) in [(1, T), (2, T + 5), (3, T + 9)] {
        apply(&mut l, &u1(seq, time));
    }
    let fx = sub(&mut l, L1, 1, &[(a, 1)]);
    same("effects", kinds(&fx), vec![])?;
    let want = Msg::Delta { sub: 1, touched: vec![(a, 3)], runs: vec![(T + 5, vec![2]), (4, vec![3])] };
    same("catch-up", sealed(&mut l, L1)?, vec![want])
}

/// A cursor below the ring's floor needs a picture.
fn cursor_below_floor_gets_picture() -> Result<(), String> {
    let mut l = links_with(Dials { ring_cap: 1, ..Dials::default() });
    let a = slot("u1");
    load(&mut l, &[(a, 0)]);
    for seq in 1..=3 {
        apply(&mut l, &u1(seq, T));
    }
    same("floors", l.floors(G), vec![(a, 2)])?;
    let fx = sub(&mut l, L1, 1, &[(a, 1)]);
    same("below", kinds(&fx), vec!["picture"])?;
    let fx = sub(&mut l, L1, 2, &[(a, 2)]);
    same("at the floor", kinds(&fx), vec![])?;
    let want = Msg::Delta { sub: 2, touched: vec![(a, 3)], runs: vec![(T, vec![3])] };
    same("joined", sealed(&mut l, L1)?, vec![want])
}

/// Log mode with an empty cursor: from now.
fn log_from_now() -> Result<(), String> {
    let mut l = links();
    load(&mut l, &[(slot("u1"), 0)]);
    apply(&mut l, &u1(1, T));
    let fx = log_sub(&mut l, 1, &[]);
    same("at the sub", kinds(&fx), vec![])?;
    let b = u1(2, T);
    let fx = apply(&mut l, &b);
    let at = batches(&fx);
    same("batches", at.clone(), vec![RingAt { group: G, n: 1 }])?;
    same("bytes", l.batch(at[0]).map(<[u8]>::to_vec), Some(b))
}

/// `subscribe.4` to `.6`: log mode from a cursor gets each later batch
/// whole, in offset order.
fn log_cursor_gets_batches_whole_in_order() -> Result<(), String> {
    let mut l = links();
    load(&mut l, &[(slot("u1"), 0)]);
    let bs: Vec<Vec<u8>> = (1..=3).map(|s| u1(s, T)).collect();
    for b in &bs {
        apply(&mut l, b);
    }
    let fx = log_sub(&mut l, 1, &[(slot("u1"), 1)]);
    let got: Vec<Vec<u8>> = batches(&fx).into_iter().filter_map(|at| l.batch(at).map(<[u8]>::to_vec)).collect();
    same("caught up", got, bs[1..].to_vec())?;
    let b4 = u1(4, T);
    let fx = apply(&mut l, &b4);
    same("later", batches(&fx), vec![RingAt { group: G, n: 3 }])
}

/// Log mode below the floor ends `expired`, the earliest place the ring's
/// floors.
fn log_below_floor_expires() -> Result<(), String> {
    let mut l = links_with(Dials { ring_cap: 1, ..Dials::default() });
    let (a, b) = (slot("u1"), slot("u2"));
    load(&mut l, &[(a, 0), (b, 0)]);
    for seq in 1..=3 {
        apply(&mut l, &u1(seq, T));
    }
    let fx = log_sub(&mut l, 1, &[(a, 1), (b, 0)]);
    same("ended", ended(&fx), vec![(1, EXPIRED, Some(vec![(a, 2), (b, 0)]))])?;
    let fx = log_sub(&mut l, 2, &[(a, 2), (b, 0)]);
    same("at the floor", batches(&fx), vec![RingAt { group: G, n: 2 }])
}

/// `subscribe.4`: batches applied before `Loaded` join the ring and are
/// served once it comes.
fn batches_before_loaded_join_the_ring() -> Result<(), String> {
    let mut l = links();
    let a = slot("u1");
    apply(&mut l, &u1(1, T));
    apply(&mut l, &u1(2, T));
    let fx = log_sub(&mut l, 1, &[(a, 0)]);
    same("before", ended(&fx), vec![(1, RETRY, None)])?;
    load(&mut l, &[(a, 2)]);
    let fx = log_sub(&mut l, 2, &[(a, 0)]);
    same("after", batches(&fx), vec![RingAt { group: G, n: 0 }, RingAt { group: G, n: 1 }])
}

/// `subscribe.27`: a subscriber's `END` drops the subscription: nothing
/// more goes on it, and nothing waiting.
fn end_drops_the_subscription() -> Result<(), String> {
    let mut l = links();
    let a = slot("u1");
    load(&mut l, &[(a, 0)]);
    sub(&mut l, L1, 1, &[(a, 0)]);
    apply(&mut l, &u1(1, T));
    step(&mut l, Input::End { link: L1, sub: 1 });
    apply(&mut l, &u1(2, T));
    hold(!l.has(L1, 1), "the subscription is gone")?;
    same("frames", frames(&seal(&mut l)), vec![])?;
    same("waiting", l.waiting(L1), 0)
}

/// `subscribe.6`: each batch goes to every subscriber of its group.
fn every_subscriber_gets_each_batch() -> Result<(), String> {
    let mut l = links();
    let a = slot("u1");
    load(&mut l, &[(a, 0)]);
    sub(&mut l, L1, 1, &[(a, 0)]);
    sub(&mut l, L2, 1, &[(a, 0)]);
    sub(&mut l, L3, 7, &[(a, 0)]);
    log_sub(&mut l, 1, &[(a, 0)]);
    let fx = apply(&mut l, &u1(1, T));
    same("local", batches(&fx), vec![RingAt { group: G, n: 0 }])?;
    let fx = seal(&mut l);
    for (link, s) in [(L1, 1), (L2, 1), (L3, 7)] {
        let want = Msg::Delta { sub: s, touched: vec![(a, 1)], runs: vec![(T, vec![1])] };
        same("delta", decode(&frame_of(&fx, link)?)?, vec![want])?;
    }
    Ok(())
}

/// `subscribe.32`, CL4: a batch's records part is built once whatever the
/// subscribers, and shared by each frame.
fn records_part_built_once() -> Result<(), String> {
    let mut l = links();
    let a = slot("u1");
    load(&mut l, &[(a, 0)]);
    for link in [L1, L2, L3] {
        sub(&mut l, link, 1, &[(a, 0)]);
    }
    apply(&mut l, &u1(1, T));
    apply(&mut l, &u1(2, T));
    let fx = seal(&mut l);
    let all = frames(&fx);
    same("frames", all.len(), 3)?;
    hold(all.iter().all(|(_, b)| *b == all[0].1), "the frames are byte for byte the same")?;
    let shared = fx.pieces.iter().filter(|p| matches!(p, Piece::Shared(_))).count();
    same("shared parts", shared, 6)?;
    same("parts built", l.counts().parts, 2)
}

/// `subscribe.41`: each run's step is its writer time less the last sent
/// on the subscription; the first is the writer time.
fn time_steps_from_the_last_sent() -> Result<(), String> {
    let mut l = links();
    let a = slot("u1");
    load(&mut l, &[(a, 0)]);
    sub(&mut l, L1, 1, &[(a, 0)]);
    apply(&mut l, &u1(1, T));
    let want = Msg::Delta { sub: 1, touched: vec![(a, 1)], runs: vec![(T, vec![1])] };
    same("first", sealed(&mut l, L1)?, vec![want])?;
    apply(&mut l, &u1(2, T + 5));
    apply(&mut l, &u1(3, T + 7));
    let want = Msg::Delta { sub: 1, touched: vec![(a, 3)], runs: vec![(5, vec![2]), (2, vec![3])] };
    same("later", sealed(&mut l, L1)?, vec![want])
}

/// `positions.1`: a `DELTA`'s slots touched are read from its records.
fn slots_touched_from_the_records() -> Result<(), String> {
    let mut l = links();
    let (a, b) = (slot("u1"), slot("u2"));
    load(&mut l, &[(a, 0), (b, 0)]);
    sub(&mut l, L1, 1, &[(a, 0), (b, 0)]);
    apply(&mut l, &u1(1, T));
    seal(&mut l);
    apply(&mut l, &batch(&[rec(1, "u2", 1), rec(2, "u2", 2)], T));
    let want = Msg::Delta { sub: 1, touched: vec![(b, 2)], runs: vec![(0, vec![1, 2])] };
    same("second", sealed(&mut l, L1)?, vec![want])?;
    // A bare mark's slot is its field 11.
    apply(&mut l, &batch(&[mark(1, 9), rec(2, "u1", 3)], T));
    let want = Msg::Delta { sub: 1, touched: vec![(9, 1), (a, 2)], runs: vec![(0, vec![1, 2])] };
    same("mark", sealed(&mut l, L1)?, vec![want])
}

/// `subscribe.31`, CL5: a link's queue never passes its cap; past it, `END
/// backpressure` on each subscription (`msg-end-backpressure`), then the
/// link closes.
fn full_queue_ends_backpressure_and_closes() -> Result<(), String> {
    let cap = 60;
    let mut l = links_with(Dials { queue_cap: cap, ..Dials::default() });
    let a = slot("u1");
    load(&mut l, &[(a, 0)]);
    sub(&mut l, L1, 4, &[(a, 0)]);
    sub(&mut l, L2, 1, &[(a, 0)]);
    apply(&mut l, &u1(1, T));
    hold(l.waiting(L1) > 0, "the first batch waits")?;
    apply(&mut l, &u1(2, T));
    hold(l.counts().peak <= cap, "the queue never passed its cap")?;
    let fx = seal(&mut l);
    same("frame", frame_of(&fx, L1)?, golden("msg-end-backpressure"))?;
    let close = fx.list.iter().position(|e| *e == Effect::Close { link: L1 });
    let frame = fx.list.iter().position(|e| matches!(e, Effect::Frame { link: L1, .. }));
    hold(close.is_some() && frame < close, "the link closes after its frame")?;
    hold(!l.has(L1, 4), "the subscription is gone")?;
    same("other link", decode(&frame_of(&fx, L2)?)?.len(), 1)?;
    apply(&mut l, &u1(3, T));
    same("after", frames(&seal(&mut l)).into_iter().filter(|(k, _)| *k == L1).count(), 0)
}

/// Bytes the network took leave the link's count.
fn sent_frees_the_queue() -> Result<(), String> {
    let mut l = links_with(Dials { queue_cap: 100, ..Dials::default() });
    let a = slot("u1");
    load(&mut l, &[(a, 0)]);
    sub(&mut l, L1, 1, &[(a, 0)]);
    apply(&mut l, &u1(1, T));
    apply(&mut l, &u1(2, T));
    let fx = seal(&mut l);
    let sent = fx.frame_len(pieces_of(&fx, L1).ok_or("no frame")?);
    same("held", l.waiting(L1), sent)?;
    step(&mut l, Input::Sent { link: L1, bytes: sent });
    same("taken", l.waiting(L1), 0)?;
    apply(&mut l, &u1(3, T));
    apply(&mut l, &u1(4, T));
    hold(l.has(L1, 1), "still subscribed")?;
    same("runs", sealed(&mut l, L1)?.len(), 1)
}

/// A link down drops its subscriptions and its queue.
fn down_drops_the_link() -> Result<(), String> {
    let mut l = links();
    let a = slot("u1");
    load(&mut l, &[(a, 0)]);
    sub(&mut l, L1, 1, &[(a, 0)]);
    apply(&mut l, &u1(1, T));
    step(&mut l, Input::Down { link: L1 });
    hold(!l.has(L1, 1), "gone")?;
    apply(&mut l, &u1(2, T));
    same("frames", frames(&seal(&mut l)), vec![])
}

/// A frame takes flow's messages up to the budget, at least one; the rest
/// go next round, in order.
fn frame_budget_splits_a_round() -> Result<(), String> {
    let mut l = links_with(Dials { frame_budget: 40, ..Dials::default() });
    let a = slot("u1");
    load(&mut l, &[(a, 0)]);
    sub(&mut l, L1, 1, &[(a, 0)]);
    for seq in 1..=3 {
        apply(&mut l, &u1(seq, T));
    }
    let mut seqs = Vec::new();
    for _ in 0..3 {
        for m in sealed(&mut l, L1)? {
            if let Msg::Delta { runs, .. } = m {
                for (_, r) in runs {
                    seqs.extend(r);
                }
            }
        }
    }
    same("in order", seqs, vec![1, 2, 3])?;
    same("drained", frames(&seal(&mut l)), vec![])
}

/// Raft's own entry at a new term holds no batch.
fn empty_entry_is_skipped() -> Result<(), String> {
    let mut l = links();
    load(&mut l, &[(slot("u1"), 0)]);
    log_sub(&mut l, 1, &[]);
    let fx = apply(&mut l, &[]);
    same("effects", kinds(&fx), vec![])?;
    same("ring", l.ring(G), (0, 0))
}

/// A committed batch that does not read ends the group's subscriptions
/// `retry`, and the group serves no more.
fn bad_batch_ends_the_group() -> Result<(), String> {
    let mut l = links();
    let a = slot("u1");
    load(&mut l, &[(a, 0)]);
    sub(&mut l, L1, 1, &[(a, 0)]);
    let mut b = u1(1, T);
    let last = b.len() - 1;
    b[last] ^= 1;
    let fx = apply(&mut l, &b);
    same("effects", kinds(&fx), vec!["fault"])?;
    same("ended", sealed(&mut l, L1)?, vec![end(1, RETRY)])?;
    sub(&mut l, L1, 2, &[(a, 0)]);
    same("later", sealed(&mut l, L1)?, vec![end(2, RETRY)])
}

/// A slot's sequences that skip raise its floor: the ring never held the
/// records between.
fn gap_raises_the_floor() -> Result<(), String> {
    let mut l = links();
    let a = slot("u1");
    load(&mut l, &[(a, 0)]);
    apply(&mut l, &u1(3, T));
    same("floors", l.floors(G), vec![(a, 2)])?;
    let fx = log_sub(&mut l, 1, &[(a, 1)]);
    same("below", ended(&fx), vec![(1, EXPIRED, Some(vec![(a, 2)]))])?;
    let fx = log_sub(&mut l, 2, &[(a, 2)]);
    same("at", batches(&fx), vec![RingAt { group: G, n: 0 }])
}

/// A `Loaded` past what flow saw raises the floor to it.
fn loaded_past_seen_raises_the_floor() -> Result<(), String> {
    let mut l = links();
    let (a, b) = (slot("u1"), slot("u2"));
    apply(&mut l, &u1(1, T));
    load(&mut l, &[(a, 5), (b, 0)]);
    same("floors", l.floors(G), vec![(a, 5), (b, 0)])
}

/// The ring keeps its last batches under its cap, the newest always.
fn ring_cap_drops_the_oldest() -> Result<(), String> {
    let one = wire::num::len64(&u1(1, T));
    let mut l = links_with(Dials { ring_cap: 2 * one, ..Dials::default() });
    let a = slot("u1");
    load(&mut l, &[(a, 0)]);
    for seq in 1..=5 {
        apply(&mut l, &u1(seq, T));
    }
    same("ring", l.ring(G), (2, 2 * one))?;
    same("floors", l.floors(G), vec![(a, 3)])
}

/// A frame Node writes with its own message and splices flow's shared
/// parts into is, once the parts are in their gaps, the frame written
/// whole, and reads.
fn spliced_frame_is_the_whole_frame() -> Result<(), String> {
    let mut l = links();
    let a = slot("u1");
    load(&mut l, &[(a, 0)]);
    sub(&mut l, L1, 1, &[(a, 0)]);
    apply(&mut l, &u1(1, T));
    apply(&mut l, &u1(2, T + 1));
    let fx = seal(&mut l);
    let pieces = pieces_of(&fx, L1).ok_or("no frame")?;
    let ping = wire::link::Ping { clock: 5, draining: false, retiring: false };
    let (mut out, mut splices) = (Vec::new(), Vec::<Splice>::new());
    wire::frame::begin(&mut out);
    wire::link::put_ping(&mut out, ping).map_err(|e| format!("{e:?}"))?;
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
    same("parts", parts.len(), 2)?;
    let mut sent = Vec::new();
    let mut from = 0;
    for (s, part) in splices.iter().zip(&parts) {
        sent.extend_from_slice(&out[from..wire::num::ix64(s.at)]);
        sent.extend_from_slice(part);
        from = wire::num::ix64(s.at);
    }
    sent.extend_from_slice(&out[from..]);
    let mut whole = Vec::new();
    wire::frame::begin(&mut whole);
    wire::link::put_ping(&mut whole, ping).map_err(|e| format!("{e:?}"))?;
    fx.messages(pieces, &mut whole);
    wire::frame::seal(&mut whole, 1, &[]).map_err(|e| format!("{e:?}"))?;
    same("bytes", sent.clone(), whole)?;
    wire::frame::read(&sent, wire::frame::CAP).map_err(|e| format!("{e:?}"))?;
    let mut alone = Vec::new();
    fx.whole_frame(pieces, 1, &mut alone).map_err(|e| format!("{e:?}"))?;
    wire::frame::read(&alone, wire::frame::CAP).map(|_| ()).map_err(|e| format!("{e:?}"))
}

/// A sub number live on its link names a new subscription; the old one is
/// dropped.
fn sub_number_used_again_replaces() -> Result<(), String> {
    let mut l = links();
    let a = slot("u1");
    load(&mut l, &[(a, 0)]);
    sub(&mut l, L1, 1, &[(a, 0)]);
    apply(&mut l, &u1(1, T));
    let fx = sub(&mut l, L1, 1, &[]);
    same("effects", kinds(&fx), vec!["picture"])?;
    picture(&mut l, L1, 1, &[("u1", 1, 1)])?;
    let got = sealed(&mut l, L1)?;
    same("one picture, no delta", got.len(), 1)?;
    hold(matches!(got[0], Msg::Snap { .. }), "a picture")
}

/// `subscribe.37`: a picture too big for one part goes in parts, the place
/// with the last, and a client takes it whole.
fn big_picture_goes_in_parts() -> Result<(), String> {
    let mut l = links_with(Dials { part_cap: 10, ..Dials::default() });
    let (a, b) = (slot("u1"), slot("u2"));
    load(&mut l, &[(a, 1), (b, 1)]);
    sub(&mut l, L1, 1, &[]);
    picture(&mut l, L1, 1, &[("u1", 1, 1), ("u2", 1, 2)])?;
    let got = sealed(&mut l, L1)?;
    let flags: Vec<(bool, bool, usize)> = got
        .iter()
        .map(|m| match m {
            Msg::Snap { first, last, rows, .. } => (*first, *last, rows.len()),
            _ => (false, false, 99),
        })
        .collect();
    same("parts", flags, vec![(true, false, 1), (false, false, 1), (false, true, 0)])?;
    let last = got.last().cloned();
    hold(
        matches!(last, Some(Msg::Snap { place: Some(ref p), .. }) if *p == vec![(a, 1), (b, 1)]),
        "the last part names the place",
    )
}
