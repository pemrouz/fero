//! The rows of the F-flow event table. Each names the rule it holds.

use alloc::collections::BTreeMap;

use flow::{Dials, Effect, Effects, Input, LinkId, Links, Piece, RingAt};
use wire::flow::{BAD_CURSOR, LOG, RETRY};
use wire::frame::Splice;
use wire::value::Keys;
use wire::Version;

use super::*;

/// Every row, by name.
pub const ROWS: Table = &[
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
    ("batches_before_loaded_join_the_ring", batches_before_loaded_join_the_ring),
    ("end_drops_the_subscription", end_drops_the_subscription),
    ("every_subscriber_gets_each_batch", every_subscriber_gets_each_batch),
    ("records_part_built_once", records_part_built_once),
    ("place_delta_goes_only_where_it_all_fits", place_delta_goes_only_where_it_all_fits),
    ("time_steps_from_the_last_sent", time_steps_from_the_last_sent),
    ("slots_touched_from_the_records", slots_touched_from_the_records),
    ("full_queue_ends_backpressure_and_closes", full_queue_ends_backpressure_and_closes),
    ("cut_link_with_no_subscription_left_closes", cut_link_with_no_subscription_left_closes),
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
    ("three_catch_ups_fit_one_link", three_catch_ups_fit_one_link),
    ("queue_never_passes_its_cap_on_real_bytes", queue_never_passes_its_cap_on_real_bytes),
    ("skippable_only_batch_makes_no_delta", skippable_only_batch_makes_no_delta),
    ("system_only_batch_reaches_no_reader", system_only_batch_reaches_no_reader),
    ("a_busy_sub_does_not_starve_another", a_busy_sub_does_not_starve_another),
    ("gap_of_one_raises_the_floor", gap_of_one_raises_the_floor),
    ("loaded_one_past_raises_the_floor", loaded_one_past_raises_the_floor),
    ("message_past_the_budget_goes_alone", message_past_the_budget_goes_alone),
    ("sent_in_part_leaves_the_rest", sent_in_part_leaves_the_rest),
    ("replaced_sub_leaves_nothing_waiting", replaced_sub_leaves_nothing_waiting),
    ("close_waits_for_every_end", close_waits_for_every_end),
    ("picture_place_is_the_fold_not_the_floor", picture_place_is_the_fold_not_the_floor),
    ("picture_place_names_unwritten_slots", picture_place_names_unwritten_slots),
    ("overflow_ends_every_sub_of_the_link", overflow_ends_every_sub_of_the_link),
    ("overflow_at_a_seal_ends_quiet_subs_in_that_seal", overflow_at_a_seal_ends_quiet_subs_in_that_seal),
    ("ring_drop_raises_every_touched_slot", ring_drop_raises_every_touched_slot),
    ("one_time_read_keeps_its_partition_only", one_time_read_keeps_its_partition_only),
    ("local_batches_right_after_drops", local_batches_right_after_drops),
    ("applied_entry_again_is_skipped", applied_entry_again_is_skipped),
    ("picture_left_unended_ends_itself", picture_left_unended_ends_itself),
    ("picture_row_says_when_to_wait", held::picture_row_says_when_to_wait),
    ("applied_with_the_mark_is_opened", applied_with_the_mark_is_opened),
    ("group_of_bad_slots_is_refused", group_of_bad_slots_is_refused),
    ("members_count_the_group_s_subscriptions", members_count_the_group_s_subscriptions),
    ("cap_is_judged_on_the_delta_bytes", cap_is_judged_on_the_delta_bytes),
    ("dropped_batch_still_owed_is_kept", dropped_batch_still_owed_is_kept),
    ("a_held_back_sub_does_not_stop_another", a_held_back_sub_does_not_stop_another),
    ("peak_is_the_most_held", peak_is_the_most_held),
    ("ended_sub_frees_its_queued_parts", ended_sub_frees_its_queued_parts),
    ("several_dropped_in_one_push_are_all_kept", several_dropped_in_one_push_are_all_kept),
    ("kept_runs_leave_the_count_when_framed", kept_runs_leave_the_count_when_framed),
    ("kept_run_is_not_counted_twice", kept_run_is_not_counted_twice),
    ("delta_length_is_exact", delta_length_is_exact),
    ("budgets_and_caps_take_their_bound", budgets_and_caps_take_their_bound),
    ("bad_batch_frees_what_waited", bad_batch_frees_what_waited),
    ("sub_on_a_closing_link_is_not_taken", sub_on_a_closing_link_is_not_taken),
    ("seeded_runs_keep_every_record", seeded_runs_keep_every_record),
    ("last_subscriber_behind_gets_each_batch", last_subscriber_behind_gets_each_batch),
    ("partition_gets_its_records_only", partition_gets_its_records_only),
    ("partition_batch_without_it_is_no_run", partition_batch_without_it_is_no_run),
    ("partition_part_built_once", partition_part_built_once),
    ("partition_checks_end_bad_cursor", partition_checks_end_bad_cursor),
    ("partition_picture_then_runs", partition_picture_then_runs),
    ("partition_reads_its_own_floor", partition_reads_its_own_floor),
    ("partition_dropped_batch_kept_as_its_part", partition_dropped_batch_kept_as_its_part),
    ("partition_late_joiner_makes_its_part", partition_late_joiner_makes_its_part),
    ("partition_run_keeps_outcomes_not_marks", partition_run_keeps_outcomes_not_marks),
    ("partition_is_its_step_tag_and_bytes", partition_is_its_step_tag_and_bytes),
    ("partition_keeps_only_parts_with_records", partition_keeps_only_parts_with_records),
    ("partition_walks_once_a_hold", partition_walks_once_a_hold),
    ("partition_late_walk_builds_only_held_parts", partition_late_walk_builds_only_held_parts),
    ("partition_miss_walks_once_and_lets_go", partition_miss_walks_once_and_lets_go),
    ("partition_held_through_overflow_and_down", partition_held_through_overflow_and_down),
    ("partition_let_go_and_held_again", partition_let_go_and_held_again),
    ("one_time_read_leaves_the_members", one_time_read_leaves_the_members),
    ("ring_counts_what_it_keeps", ring_counts_what_it_keeps),
    ("late_parts_count_from_their_walk", late_parts_count_from_their_walk),
    ("part_touched_is_its_own_slot", part_touched_is_its_own_slot),
    ("part_takes_a_row_key_of_two_steps", part_takes_a_row_key_of_two_steps),
    ("spliced_partition_frame_is_the_whole_frame", spliced_partition_frame_is_the_whole_frame),
    ("log_below_floor_needs_the_log", log::log_below_floor_needs_the_log),
    ("log_feed_then_joins_the_ring", log::log_feed_then_joins_the_ring),
    ("log_feed_skips_up_to_the_cursor", log::log_feed_skips_up_to_the_cursor),
    ("log_feed_with_nothing_past_joins_past_the_cursor", log::log_feed_with_nothing_past_joins_past_the_cursor),
    ("log_cut_past_the_cursor_expires", log::log_cut_past_the_cursor_expires),
    ("log_first_past_to_expires", log::log_first_past_to_expires),
    ("log_first_at_to_joins_at_once", log::log_first_at_to_joins_at_once),
    ("log_drop_during_the_feed_moves_to", log::log_drop_during_the_feed_moves_to),
    ("log_drop_before_log_from_moves_to", log::log_drop_before_log_from_moves_to),
    ("log_feed_out_of_order_retries", log::log_feed_out_of_order_retries),
    ("log_feed_replay_is_passed_over", log::log_feed_replay_is_passed_over),
    ("log_feed_bad_batch_retries_and_faults", log::log_feed_bad_batch_retries_and_faults),
    ("log_feed_empty_entry_goes_nowhere", log::log_feed_empty_entry_goes_nowhere),
    ("log_feed_system_only_batch_goes_nowhere", log::log_feed_system_only_batch_goes_nowhere),
    ("log_to_when_the_ring_is_empty", log::log_to_when_the_ring_is_empty),
    ("log_from_again_after_a_cut", log::log_from_again_after_a_cut),
    ("log_feed_for_a_reader_not_reading_is_passed_over", log::log_feed_for_a_reader_not_reading_is_passed_over),
    ("past_cap_is_a_dial", log::past_cap_is_a_dial),
    ("big_row_is_cut_across_parts", cut::big_row_is_cut_across_parts),
    ("cut_rows_join_whatever_the_cap", cut::cut_rows_join_whatever_the_cap),
    ("row_past_a_frame_goes_in_frames", cut::row_past_a_frame_goes_in_frames),
    ("dials_are_lowered_to_the_message_cap", cut::dials_are_lowered_to_the_message_cap),
    ("batch_past_a_message_faults_the_group", cut::batch_past_a_message_faults_the_group),
    ("log_from_that_does_not_read_retries", log::log_from_that_does_not_read_retries),
    ("log_started_reader_joins_at_to", log::log_started_reader_joins_at_to),
    ("applied_past_the_next_index_is_a_fault", log::applied_past_the_next_index_is_a_fault),
    ("seeded_log_reads_keep_every_record", log::seeded_log_reads_keep_every_record),
    ("picture_past_the_cap_is_served_whole", held::picture_past_the_cap_is_served_whole),
    ("two_pictures_past_the_cap_together_are_both_served", held::two_pictures_past_the_cap_together_are_both_served),
    ("writes_while_a_picture_waits_come_after_it_once", held::writes_while_a_picture_waits_come_after_it_once),
    (
        "batches_dropped_while_a_picture_waits_are_kept_for_it",
        held::batches_dropped_while_a_picture_waits_are_kept_for_it,
    ),
    ("cut_row_waits_between_its_parts", held::cut_row_waits_between_its_parts),
    ("writer_budget_stops_a_cut_row_between_its_parts", held::writer_budget_stops_a_cut_row_between_its_parts),
    ("a_picture_owed_kept_runs_still_moves", held::a_picture_owed_kept_runs_still_moves),
    ("a_last_part_that_waits_goes_at_a_later_seal", held::a_last_part_that_waits_goes_at_a_later_seal),
    ("a_one_time_read_keeps_no_runs", held::a_one_time_read_keeps_no_runs),
    ("an_end_lets_a_waiting_picture_s_kept_runs_go", held::an_end_lets_a_waiting_picture_s_kept_runs_go),
];

/// An end on the local link: sub, code, and the earliest place's slots and
/// sequences.
pub(super) type Ended = (u64, u8, Option<Vec<(u16, u64)>>);

/// The local link's ends of a step.
pub(super) fn ended(fx: &Effects) -> Vec<Ended> {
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
pub(super) fn batches(fx: &Effects) -> Vec<RingAt> {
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

pub(super) fn u1(seq: u64, time: u64) -> Vec<u8> {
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
        piece: None,
        cut: false,
        head: None,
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
/// subscribers, and the place's `DELTA` once, shared by each frame (client
/// DESIGN 2.10, "One `DELTA` for a place").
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
    let shared: Vec<&[u8]> = fx
        .pieces
        .iter()
        .filter_map(|p| match p {
            Piece::Shared(r) => Some(r.bytes()),
            Piece::Own(_) => None,
        })
        .collect();
    same("shared parts", shared.len(), 3)?;
    hold(shared.iter().all(|b| b.as_ptr() == shared[0].as_ptr()), "the frames share one part")?;
    same("parts built", l.counts().parts, 2)
}

/// Client DESIGN 2.10, "One `DELTA` for a place": a link takes its place's
/// `DELTA` only when all of it fits under its cap. L2 still holds the first
/// round's bytes, so it plans its own, which holds its run back.
fn place_delta_goes_only_where_it_all_fits() -> Result<(), String> {
    let a = slot("u1");
    // A round's frames, then a `Sent` for L1's alone.
    let round = |l: &mut Links, seq: u64| -> Vec<(LinkId, Vec<u8>)> {
        apply(l, &u1(seq, T + seq));
        let all = frames(&seal(l));
        for (_, f) in all.iter().filter(|(link, _)| *link == L1) {
            l.step(Input::Sent { link: L1, bytes: wire::num::len64(f) }, &mut Effects::new());
        }
        all
    };
    let two = |queue_cap: u64| {
        let mut l = links_with(Dials { queue_cap, ..Dials::default() });
        load(&mut l, &[(a, 0)]);
        sub(&mut l, L1, 1, &[(a, 0)]);
        sub(&mut l, L2, 1, &[(a, 0)]);
        (round(&mut l, 1), round(&mut l, 2))
    };
    let (first, second) = two(u64::MAX);
    same("frames", (first.len(), second.len()), (2, 2))?;
    let (first, second) = two(wire::num::len64(&first[1].1) + wire::num::len64(&second[1].1) - 1);
    same("first round", first.len(), 2)?;
    same("second round", second.iter().map(|(link, _)| *link).collect::<Vec<_>>(), vec![L1])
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

/// `subscribe.31`, CL5: a link's queue never passes its cap. A reader
/// that takes nothing falls behind: its runs wait in the ring while its
/// link holds what it was sent; once the ring drops a batch it was owed,
/// the batch counts in its link's queue, and past the cap each of the
/// link's subscriptions gets `END backpressure` (`msg-end-backpressure`),
/// then the link closes. A link whose reader takes its bytes goes on.
fn full_queue_ends_backpressure_and_closes() -> Result<(), String> {
    let cap = 60;
    let one = wire::num::len64(&u1(1, T));
    let mut l = links_with(Dials { queue_cap: cap, ring_cap: one, ..Dials::default() });
    let a = slot("u1");
    load(&mut l, &[(a, 0)]);
    sub(&mut l, L1, 4, &[(a, 0)]);
    sub(&mut l, L2, 1, &[(a, 0)]);
    apply(&mut l, &u1(1, T));
    let fx = seal(&mut l);
    let taken = fx.frame_len(pieces_of(&fx, L2).ok_or("no frame for link 2")?);
    step(&mut l, Input::Sent { link: L2, bytes: taken });
    hold(l.waiting(L1) > 0, "the first batch is in flight")?;
    apply(&mut l, &u1(2, T));
    let fx = seal(&mut l);
    hold(pieces_of(&fx, L1).is_none(), "the cap holds the second run back")?;
    let taken = fx.frame_len(pieces_of(&fx, L2).ok_or("no second frame for link 2")?);
    step(&mut l, Input::Sent { link: L2, bytes: taken });
    apply(&mut l, &u1(3, T));
    hold(l.counts().peak <= cap, "the queue never passed its cap")?;
    let fx = seal(&mut l);
    same("frame", frame_of(&fx, L1)?, golden("msg-end-backpressure"))?;
    let close = fx.list.iter().position(|e| *e == Effect::Close { link: L1 });
    let frame = fx.list.iter().position(|e| matches!(e, Effect::Frame { link: L1, .. }));
    hold(close.is_some() && frame < close, "the link closes after its frame")?;
    hold(!l.has(L1, 4), "the subscription is gone")?;
    same("other link", seqs_of(&decode(&frame_of(&fx, L2)?)?, 1), vec![3])?;
    apply(&mut l, &u1(4, T));
    same("after", frames(&seal(&mut l)).into_iter().filter(|(k, _)| *k == L1).count(), 0)
}

/// `subscribe.31`: a link past its cap closes at the next seal though the
/// client ended its every subscription in between, and one that ended and
/// began again on another link gets its batches there.
fn cut_link_with_no_subscription_left_closes() -> Result<(), String> {
    let mut l = links_with(Dials { queue_cap: 200, part_cap: 1000, ..Dials::default() });
    let a = slot("u1");
    load(&mut l, &[(a, 0)]);
    sub(&mut l, L1, 1, &[(a, 0)]);
    sub(&mut l, L1, 4, &[]);
    too_big(&mut l, 4)?;
    for s in [1, 4] {
        step(&mut l, Input::End { link: L1, sub: s });
    }
    sub(&mut l, L2, 1, &[(a, 0)]);
    apply(&mut l, &u1(1, T));
    let fx = seal(&mut l);
    hold(pieces_of(&fx, L1).is_none(), "no subscription, so no frame")?;
    hold(fx.list.contains(&Effect::Close { link: L1 }), "the link closes")?;
    same("other link", seqs_of(&decode(&frame_of(&fx, L2)?)?, 1), vec![1])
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
    seal(&mut l);
    step(&mut l, Input::Down { link: L1 });
    hold(!l.has(L1, 1), "gone")?;
    same("its count", l.waiting(L1), 0)?;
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
/// records between, so a log reader below it needs the log.
fn gap_raises_the_floor() -> Result<(), String> {
    let mut l = links();
    let a = slot("u1");
    load(&mut l, &[(a, 0)]);
    apply(&mut l, &u1(3, T));
    same("floors", l.floors(G), vec![(a, 2)])?;
    let fx = log_sub(&mut l, 1, &[(a, 1)]);
    same("below", kinds(&fx), vec!["need-log"])?;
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
    let one = held(&u1(1, T));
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
/// whole, and reads. The first batch has left the ring for the queue, so
/// the `DELTA` is no place's, and each run's records are a part.
fn spliced_frame_is_the_whole_frame() -> Result<(), String> {
    let mut l = links_with(Dials { ring_cap: 1, ..Dials::default() });
    let a = slot("u1");
    load(&mut l, &[(a, 0)]);
    sub(&mut l, L1, 1, &[(a, 0)]);
    apply(&mut l, &u1(1, T));
    apply(&mut l, &u1(2, T + 1));
    let fx = seal(&mut l);
    let pieces = pieces_of(&fx, L1).ok_or("no frame")?;
    let ping = wire::link::Ping::at(5);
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

/// Sends every frame of a seal, as the network taking it all: each link's
/// messages, and `Sent` for their bytes.
fn drain(l: &mut Links) -> Vec<(LinkId, Vec<Msg>)> {
    let fx = seal(l);
    let mut out = Vec::new();
    for e in &fx.list {
        if let Effect::Frame { link, pieces } = e {
            let mut b = Vec::new();
            fx.messages(*pieces, &mut b);
            out.push((*link, decode(&b).unwrap_or_default()));
            let mut fx2 = Effects::new();
            l.step(Input::Sent { link: *link, bytes: fx.frame_len(*pieces) }, &mut fx2);
        }
    }
    out
}

/// Each record's sequence a link got, by sub, over the messages.
pub(super) fn seqs_of(msgs: &[Msg], sub: u64) -> Vec<u64> {
    msgs.iter()
        .filter_map(|m| match m {
            Msg::Delta { sub: s, runs, .. } if *s == sub => {
                Some(runs.iter().flat_map(|(_, r)| r.clone()).collect::<Vec<_>>())
            }
            _ => None,
        })
        .flatten()
        .collect()
}

/// Each `END` among the messages: its sub number and its code.
pub(super) fn ends_in(msgs: &[Msg]) -> Vec<(u64, u8)> {
    msgs.iter()
        .filter_map(|m| match m {
            Msg::End { sub, code, .. } => Some((*sub, *code)),
            _ => None,
        })
        .collect()
}

/// `subscribe.31`: several subscriptions of one link that join the ring at
/// its floor each get their runs as the network takes them, with no cut,
/// though their runs together pass the queue's cap.
fn three_catch_ups_fit_one_link() -> Result<(), String> {
    let one = wire::num::len64(&u1(1, T));
    let mut l = links_with(Dials {
        ring_cap: 6 * held(&u1(1, T)),
        queue_cap: 4 * one,
        frame_budget: 2 * one,
        ..Dials::default()
    });
    let a = slot("u1");
    load(&mut l, &[(a, 0)]);
    for seq in 1..=20 {
        apply(&mut l, &u1(seq, T));
    }
    let floor = l.floors(G)[0].1;
    for sub_no in 1..=3 {
        sub(&mut l, L1, sub_no, &[(a, floor)]);
    }
    let mut all = Vec::new();
    for _ in 0..40 {
        for (link, msgs) in drain(&mut l) {
            if link == L1 {
                all.extend(msgs);
            }
        }
    }
    same("ends", ends_in(&all), vec![])?;
    let want: Vec<u64> = (floor + 1..=20).collect();
    for sub_no in 1..=3 {
        same("records", seqs_of(&all, sub_no), want.clone())?;
    }
    Ok(())
}

/// CL5 on the bytes framed: a `DELTA` whose head is large (many slots
/// touched) never takes the link past its cap.
fn queue_never_passes_its_cap_on_real_bytes() -> Result<(), String> {
    let keys: Vec<String> = (0..100).map(|i| format!("k{i}")).collect();
    let slots: Vec<(u16, u64)> = keys.iter().map(|k| (slot(k), 0)).collect();
    let recs: Vec<Vec<u8>> = keys.iter().map(|k| rec(1, k, 1)).collect();
    let b = batch(&recs, T);
    let records = wire::num::len64(&b) - 55;
    let cap = records + 16;
    let mut l = links_with(Dials { queue_cap: cap, ..Dials::default() });
    load(&mut l, &slots);
    sub(&mut l, L1, 1, &[(slots[0].0, 0)]);
    apply(&mut l, &b);
    let fx = seal(&mut l);
    hold(l.waiting(L1) <= cap, &format!("held {} past the cap {cap}", l.waiting(L1)))?;
    hold(l.counts().peak <= cap, &format!("peak {} past the cap {cap}", l.counts().peak))?;
    // It can never fit, and nothing is in flight to make room: the link is
    // cut.
    same("cut", decode(&frame_of(&fx, L1)?)?, vec![end(1, wire::flow::BACKPRESSURE)])?;
    hold(fx.list.contains(&Effect::Close { link: L1 }), "closed")
}

/// A batch of records a reader may skip touches no slot slice 1 reads: no
/// state subscriber gets an empty `DELTA`, and a log reader still gets the
/// batch whole.
fn skippable_only_batch_makes_no_delta() -> Result<(), String> {
    let mut l = links();
    let a = slot("u1");
    load(&mut l, &[(a, 0)]);
    sub(&mut l, L1, 1, &[(a, 0)]);
    log_sub(&mut l, 1, &[]);
    let fx = apply(&mut l, &batch_of(&[2, 5 << 2, 1], 1, T));
    same("local", batches(&fx).len(), 1)?;
    let fx = seal(&mut l);
    for (_, b) in frames(&fx) {
        decode(&b)?;
    }
    apply(&mut l, &u1(1, T));
    let msgs = sealed(&mut l, L1)?;
    same("next", seqs_of(&msgs, 1), vec![1])
}

/// A batch of system records alone, as the home group's first entry, is
/// Node's (spec/HEAL.md 2.3, "Wired in Node and `io`"): flow keeps it out
/// of its ring, as an empty entry, so no local reader gets it and no
/// state subscriber a `DELTA`.
fn system_only_batch_reaches_no_reader() -> Result<(), String> {
    let mut l = links();
    let a = slot("u1");
    load(&mut l, &[(a, 0)]);
    sub(&mut l, L1, 1, &[(a, 0)]);
    log_sub(&mut l, 1, &[]);
    let fx = apply(&mut l, &system_batch());
    same("local", batches(&fx).len(), 0)?;
    same("ring", l.ring(G).0, 0)?;
    apply(&mut l, &u1(1, T));
    let msgs = sealed(&mut l, L1)?;
    same("next", seqs_of(&msgs, 1), vec![1])
}

/// A subscription whose backlog fills every frame does not starve another
/// on its link.
fn a_busy_sub_does_not_starve_another() -> Result<(), String> {
    let one = wire::num::len64(&u1(1, T));
    let mut l = links_with(Dials { frame_budget: one + 10, ..Dials::default() });
    let (a, b) = (slot("u1"), slot("u2"));
    load(&mut l, &[(a, 0)]);
    load_in(&mut l, G2, &[(b, 0)]);
    sub(&mut l, L1, 1, &[(a, 0)]);
    sub_in(&mut l, L1, G2, 2, &[(b, 0)]);
    for seq in 1..=3 {
        apply(&mut l, &u1(seq, T));
    }
    apply_in(&mut l, G2, &batch(&[rec(1, "u2", 1)], T));
    for round in 0..20 {
        // Three batches a round: more than a frame takes.
        for k in 0..3 {
            apply(&mut l, &u1(4 + 3 * round + k, T));
        }
        for (_, msgs) in drain(&mut l) {
            if !seqs_of(&msgs, 2).is_empty() {
                return Ok(());
            }
        }
    }
    Err("sub 2 never served in 20 rounds".into())
}

/// A gap of one sequence raises the floor.
fn gap_of_one_raises_the_floor() -> Result<(), String> {
    let mut l = links();
    let a = slot("u1");
    load(&mut l, &[(a, 0)]);
    apply(&mut l, &u1(2, T));
    same("floors", l.floors(G), vec![(a, 1)])?;
    let fx = log_sub(&mut l, 1, &[(a, 0)]);
    same("below", kinds(&fx), vec!["need-log"])
}

/// A `Loaded` one past what flow saw raises the floor.
fn loaded_one_past_raises_the_floor() -> Result<(), String> {
    let mut l = links();
    let a = slot("u1");
    apply(&mut l, &u1(1, T));
    load(&mut l, &[(a, 2)]);
    same("floors", l.floors(G), vec![(a, 2)])
}

/// A message larger than the frame budget still goes, alone.
fn message_past_the_budget_goes_alone() -> Result<(), String> {
    let mut l = links_with(Dials { frame_budget: 10, ..Dials::default() });
    let a = slot("u1");
    load(&mut l, &[(a, 0)]);
    sub(&mut l, L1, 1, &[(a, 0)]);
    for seq in 1..=3 {
        apply(&mut l, &u1(seq, T));
    }
    for want in 1..=3 {
        same("one run a frame", seqs_of(&sealed(&mut l, L1)?, 1), vec![want])?;
    }
    Ok(())
}

/// `Sent` for part of a frame leaves the rest counted.
fn sent_in_part_leaves_the_rest() -> Result<(), String> {
    let mut l = links();
    let a = slot("u1");
    load(&mut l, &[(a, 0)]);
    sub(&mut l, L1, 1, &[(a, 0)]);
    apply(&mut l, &u1(1, T));
    let fx = seal(&mut l);
    let n = fx.frame_len(pieces_of(&fx, L1).ok_or("no frame")?);
    step(&mut l, Input::Sent { link: L1, bytes: n / 2 });
    same("held", l.waiting(L1), n - n / 2)
}

/// A subscription replaced by a `SUB` of its number leaves nothing of
/// its own waiting.
fn replaced_sub_leaves_nothing_waiting() -> Result<(), String> {
    let mut l = links();
    let a = slot("u1");
    load(&mut l, &[(a, 0)]);
    sub(&mut l, L1, 1, &[(a, 0)]);
    apply(&mut l, &u1(1, T));
    sub(&mut l, L1, 1, &[]);
    picture(&mut l, L1, 1, &[("u1", 1, 1)])?;
    drain(&mut l);
    same("held", l.waiting(L1), 0)
}

/// A link past its cap closes only once every subscription's `END` has
/// gone.
fn close_waits_for_every_end() -> Result<(), String> {
    let mut l = links_with(Dials { frame_budget: 4, queue_cap: 200, part_cap: 1000, ..Dials::default() });
    let a = slot("u1");
    load(&mut l, &[(a, 0)]);
    for s in 1..=3 {
        sub(&mut l, L1, s, &[(a, 0)]);
    }
    sub(&mut l, L1, 4, &[]);
    too_big(&mut l, 4)?;
    let mut ends = Vec::new();
    for _ in 0..10 {
        let fx = seal(&mut l);
        let closed = fx.list.contains(&Effect::Close { link: L1 });
        if let Some(p) = pieces_of(&fx, L1) {
            let mut b = Vec::new();
            fx.messages(p, &mut b);
            ends.extend(ends_in(&decode(&b)?));
            step(&mut l, Input::Sent { link: L1, bytes: fx.frame_len(p) });
        }
        if closed {
            same("ends", ends, (1..=4).map(|s| (s, wire::flow::BACKPRESSURE)).collect())?;
            return Ok(());
        }
    }
    Err(format!("no close; ends {ends:?}"))
}

/// `subscribe.3`: a picture's place is each slot at the fold's sequence,
/// not the ring's floor.
fn picture_place_is_the_fold_not_the_floor() -> Result<(), String> {
    let mut l = links_with(Dials { ring_cap: 1, ..Dials::default() });
    let a = slot("u1");
    load(&mut l, &[(a, 0)]);
    for seq in 1..=3 {
        apply(&mut l, &u1(seq, T));
    }
    sub(&mut l, L1, 1, &[]);
    picture(&mut l, L1, 1, &[("u1", 3, 1)])?;
    let got = sealed(&mut l, L1)?;
    hold(matches!(&got[..], [Msg::Snap { place: Some(p), .. }] if *p == vec![(a, 3)]), "the place is the fold's")
}

/// `subscribe.3`: a picture's place names every slot of the group, a slot
/// never written at sequence 0.
fn picture_place_names_unwritten_slots() -> Result<(), String> {
    let mut l = links();
    let (a, b) = (slot("u1"), slot("u2"));
    load(&mut l, &[(a, 2), (b, 0)]);
    sub(&mut l, L1, 1, &[]);
    picture(&mut l, L1, 1, &[("u1", 2, 1)])?;
    let got = sealed(&mut l, L1)?;
    hold(matches!(&got[..], [Msg::Snap { place: Some(p), .. }] if *p == vec![(a, 2), (b, 0)]), "every slot")
}

/// `subscribe.31`: past the cap, every subscription of the link ends
/// `backpressure`, whatever its group: here a picture of one part larger
/// than the cap, which no room can take.
fn overflow_ends_every_sub_of_the_link() -> Result<(), String> {
    let mut l = links_with(Dials { queue_cap: 100, part_cap: 1000, ..Dials::default() });
    let (a, b) = (slot("u1"), slot("u2"));
    load(&mut l, &[(a, 0)]);
    load_in(&mut l, G2, &[(b, 0)]);
    sub(&mut l, L1, 1, &[(a, 0)]);
    sub_in(&mut l, L1, G2, 2, &[(b, 0)]);
    sub(&mut l, L1, 3, &[]);
    too_big(&mut l, 3)?;
    let fx = seal(&mut l);
    let got = decode(&frame_of(&fx, L1)?)?;
    same("ends", ends_in(&got), (1..=3).map(|s| (s, wire::flow::BACKPRESSURE)).collect())?;
    same("only the ends", got.len(), 3)?;
    hold(fx.list.contains(&Effect::Close { link: L1 }), "closed")
}

/// A dropped batch raises the floor of every slot it touched.
fn ring_drop_raises_every_touched_slot() -> Result<(), String> {
    let mut l = links_with(Dials { ring_cap: 1, ..Dials::default() });
    let (a, b) = (slot("u1"), slot("u2"));
    load(&mut l, &[(a, 0), (b, 0)]);
    apply(&mut l, &batch(&[rec(1, "u1", 1), rec(1, "u2", 1)], T));
    apply(&mut l, &u1(2, T));
    same("floors", l.floors(G), vec![(a, 1), (b, 1)])
}

/// `subscribe.28`: a one-time read keeps its partition's rows, not every
/// row of its slot.
fn one_time_read_keeps_its_partition_only() -> Result<(), String> {
    let mut l = links();
    let other = twin("u1");
    load(&mut l, &[(slot("u1"), 2)]);
    read_one(&mut l, L1, 1, "u1", &[]);
    picture(&mut l, L1, 1, &[("u1", 1, 1), (other.as_str(), 2, 2)])?;
    let got = sealed(&mut l, L1)?;
    hold(matches!(&got[0], Msg::Snap { rows, .. } if rows.len() == 1 && rows[0].0 == key("u1")), "only u1")
}

/// The local link's batches are the right bytes after the ring drops
/// some.
fn local_batches_right_after_drops() -> Result<(), String> {
    let one = held(&u1(1, T));
    let mut l = links_with(Dials { ring_cap: 2 * one, ..Dials::default() });
    load(&mut l, &[(slot("u1"), 0)]);
    log_sub(&mut l, 1, &[]);
    for seq in 1..=5 {
        let b = u1(seq, T + seq);
        let fx = apply(&mut l, &b);
        let at = batches(&fx);
        same("bytes", at.first().and_then(|&at| l.batch(at)).map(<[u8]>::to_vec), Some(b))?;
    }
    Ok(())
}

/// An entry applied again (an index at or below the last) is not served
/// twice.
fn applied_entry_again_is_skipped() -> Result<(), String> {
    let mut l = links();
    let a = slot("u1");
    load(&mut l, &[(a, 0)]);
    sub(&mut l, L1, 1, &[(a, 0)]);
    let b = u1(1, T);
    apply_at(&mut l, &b, 7);
    apply_at(&mut l, &b, 7);
    same("records", seqs_of(&sealed(&mut l, L1)?, 1), vec![1])
}

/// A picture Node lets go without ending it ends all the same.
fn picture_left_unended_ends_itself() -> Result<(), String> {
    let mut l = links();
    let a = slot("u1");
    load(&mut l, &[(a, 1)]);
    sub(&mut l, L1, 1, &[]);
    {
        let mut p = l.picture(L1, 1).ok_or("no picture waits")?;
        p.row(&key("u1"), Version::new(0, 1).unwrap(), &int(1));
    }
    hold(l.picture(L1, 1).is_none(), "no second picture")?;
    let got = sealed(&mut l, L1)?;
    hold(matches!(&got[..], [Msg::Snap { first: true, last: true, .. }]), "one whole picture")
}

/// With the kernel's mark a batch is opened, not read again, and the same
/// run goes; a mark of other bytes is refused, as a batch that does not
/// read is.
fn applied_with_the_mark_is_opened() -> Result<(), String> {
    let mut l = links();
    let a = slot("u1");
    load(&mut l, &[(a, 0)]);
    sub(&mut l, L1, 1, &[(a, 0)]);
    let (b1, b2) = (u1(1, T), u1(2, T));
    let mark = wire::batch::read(&b1, &mut Keys::new()).map_err(|e| format!("{e:?}"))?.checked();
    let fx = step(&mut l, Input::Applied { group: G, batch: &b1, applied: 1, checked: Some(mark) });
    same("effects", kinds(&fx), vec![])?;
    same("records", seqs_of(&sealed(&mut l, L1)?, 1), vec![1])?;
    let fx = step(&mut l, Input::Applied { group: G, batch: &b2, applied: 2, checked: Some(mark) });
    same("other bytes", kinds(&fx), vec!["fault"])
}

/// A group's slots are a power of two from 1 to 4,096: a slot on the
/// wire is below 4,096.
fn group_of_bad_slots_is_refused() -> Result<(), String> {
    let mut l = links();
    for (k, slots) in (10u16..).zip([0, 3, 4095, 8192, 1 << 16, 1 << 17]) {
        let got = l.group(GroupNo { res: 1, group: k }, GroupOpts { resource: RES, slots });
        same("refused", got, Err(wire::Refused::BadSlot))?;
    }
    for (k, slots) in (20u16..).zip([1, 2, 4096]) {
        same("taken", l.group(GroupNo { res: 1, group: k }, GroupOpts { resource: RES, slots }), Ok(()))?;
    }
    Ok(())
}

/// A group's count of subscriptions: the live ones and those waiting for
/// a picture; an ended one leaves it.
fn members_count_the_group_s_subscriptions() -> Result<(), String> {
    let mut l = links();
    let a = slot("u1");
    load(&mut l, &[(a, 0)]);
    sub(&mut l, L1, 1, &[(a, 0)]);
    sub(&mut l, L1, 2, &[]);
    log_sub(&mut l, 3, &[]);
    same("members", l.members(G), 3)?;
    step(&mut l, Input::End { link: L1, sub: 1 });
    same("after an end", l.members(G), 2)
}

/// `subscribe.31`, CL5: the cap is judged on the bytes a `DELTA` takes, its
/// head with them. At a cap of exactly those bytes both runs go; one byte
/// less, the second waits until the network takes the first.
fn cap_is_judged_on_the_delta_bytes() -> Result<(), String> {
    let (a, b) = (slot("u1"), slot("u2"));
    let ready = |cap: u64| {
        let mut l = links_with(Dials { queue_cap: cap, ..Dials::default() });
        load(&mut l, &[(a, 0), (b, 0)]);
        sub(&mut l, L1, 1, &[(a, 0), (b, 0)]);
        apply(&mut l, &u1(1, T));
        apply(&mut l, &batch(&[rec(1, "u2", 1)], T + 300));
        l
    };
    let fx = seal(&mut ready(1 << 20));
    let len = fx.frame_len(pieces_of(&fx, L1).ok_or("no frame")?);
    same("both", seqs_of(&decode(&frame_of(&fx, L1)?)?, 1), vec![1, 1])?;
    same("at the cap", seqs_of(&sealed(&mut ready(len), L1)?, 1), vec![1, 1])?;
    let mut l = ready(len - 1);
    let fx = seal(&mut l);
    same("one byte less", seqs_of(&decode(&frame_of(&fx, L1)?)?, 1), vec![1])?;
    hold(l.counts().peak < len, "the link stayed within its cap")?;
    hold(pieces_of(&seal(&mut l), L1).is_none(), "the second waits")?;
    step(&mut l, Input::Sent { link: L1, bytes: fx.frame_len(pieces_of(&fx, L1).ok_or("no frame")?) });
    same("then", seqs_of(&sealed(&mut l, L1)?, 1), vec![1])
}

/// A batch the ring drops before a remote subscription got it is kept in
/// its queue: the subscription gets every batch, in order.
fn dropped_batch_still_owed_is_kept() -> Result<(), String> {
    let one = wire::num::len64(&u1(1, T));
    let mut l = links_with(Dials { ring_cap: one, ..Dials::default() });
    let a = slot("u1");
    load(&mut l, &[(a, 0)]);
    sub(&mut l, L1, 1, &[(a, 0)]);
    for seq in 1..=3 {
        apply(&mut l, &u1(seq, T));
    }
    same("ring", l.ring(G).0, 1)?;
    hold(l.waiting(L1) > 0, "the dropped batches count in the link")?;
    let msgs = sealed(&mut l, L1)?;
    same("one DELTA a round", msgs.len(), 1)?;
    same("records", seqs_of(&msgs, 1), vec![1, 2, 3])
}

/// `subscribe.31`: the cap holding one subscription's runs back does not
/// stop another's on the same link, and a link that can still move is not
/// cut. Sub 2 holds a batch the ring dropped; sub 1's run would pass the
/// cap, sub 2's do not, and sub 1's go once the network takes them.
fn a_held_back_sub_does_not_stop_another() -> Result<(), String> {
    let a = slot("u1");
    let one = wire::num::len64(&u1(1, T));
    let records = one - u64::from(wire::batch::EMPTY);
    let mut l = links();
    load(&mut l, &[(a, 0)]);
    sub(&mut l, L1, 1, &[(a, 0)]);
    apply(&mut l, &u1(1, T));
    let fx = seal(&mut l);
    let len1 = fx.frame_len(pieces_of(&fx, L1).ok_or("no frame")?);
    let cap = records + 16 + len1 - 1;
    let mut l = links_with(Dials { ring_cap: one, queue_cap: cap, ..Dials::default() });
    load(&mut l, &[(a, 0)]);
    apply(&mut l, &u1(1, T));
    sub(&mut l, L1, 2, &[(a, 0)]);
    sub(&mut l, L1, 1, &[(a, 1)]);
    apply(&mut l, &u1(2, T));
    let fx = seal(&mut l);
    hold(!fx.list.contains(&Effect::Close { link: L1 }), "the link was cut")?;
    let msgs = decode(&frame_of(&fx, L1)?)?;
    same("sub 2", seqs_of(&msgs, 2), vec![1, 2])?;
    same("sub 1 waits", seqs_of(&msgs, 1), vec![])?;
    step(&mut l, Input::Sent { link: L1, bytes: fx.frame_len(pieces_of(&fx, L1).ok_or("no frame")?) });
    same("then sub 1", seqs_of(&sealed(&mut l, L1)?, 1), vec![2])
}

/// CL5's count moves: after a frame, or parts queued, the peak is what
/// its link held.
fn peak_is_the_most_held() -> Result<(), String> {
    let mut l = links();
    let a = slot("u1");
    load(&mut l, &[(a, 0)]);
    sub(&mut l, L1, 1, &[(a, 0)]);
    apply(&mut l, &u1(1, T));
    same("before", l.counts().peak, 0)?;
    let fx = seal(&mut l);
    same("peak", l.counts().peak, fx.frame_len(pieces_of(&fx, L1).ok_or("no frame")?))?;
    // A picture's parts, queued: the peak is what waits.
    let mut l = links_with(Dials { part_cap: 16, ..Dials::default() });
    load(&mut l, &[(a, 0)]);
    sub(&mut l, L1, 1, &[]);
    picture(&mut l, L1, 1, &named_rows(10))?;
    hold(l.waiting(L1) > 0, "the parts wait")?;
    same("queued", l.counts().peak, l.waiting(L1))
}

/// `subscribe.27`: an ended subscription's waiting parts leave its link's
/// count.
fn ended_sub_frees_its_queued_parts() -> Result<(), String> {
    let mut l = links_with(Dials { part_cap: 16, ..Dials::default() });
    load(&mut l, &[(slot("u1"), 0)]);
    sub(&mut l, L1, 1, &[]);
    picture(&mut l, L1, 1, &named_rows(10))?;
    hold(l.waiting(L1) > 0, "the parts wait")?;
    step(&mut l, Input::End { link: L1, sub: 1 });
    same("after the end", l.waiting(L1), 0)
}

/// A picture on `L1` of one row whose part is larger than the link's cap,
/// under a larger part cap: the link holds nothing, so the row is taken,
/// and its part takes the link past its cap.
fn too_big(l: &mut Links, sub: u64) -> Result<(), String> {
    let mut p = l.picture(L1, sub).ok_or("no picture waits")?;
    same("the row", p.row(&key("big"), Version::new(0, 1).unwrap(), &bytes_value(250, 3)), Took::Row)?;
    p.end();
    Ok(())
}

/// Rows `r0`, `r1`, ... at sequence 0, each its number.
fn named_rows(n: i64) -> Vec<(&'static str, u64, i64)> {
    (0..n).map(|i| (&*format!("r{i}").leak(), 0, i)).collect()
}

/// The ring drops several batches in one push: a subscription owed them
/// keeps every one, in order.
fn several_dropped_in_one_push_are_all_kept() -> Result<(), String> {
    let a = slot("u1");
    let one = held(&u1(1, T));
    let mut l = links_with(Dials { ring_cap: 3 * one, ..Dials::default() });
    load(&mut l, &[(a, 0)]);
    sub(&mut l, L1, 1, &[(a, 0)]);
    for seq in 1..=3 {
        apply(&mut l, &u1(seq, T));
    }
    let recs: Vec<Vec<u8>> = (4..=40).map(|s| rec(s, "u1", 1)).collect();
    apply(&mut l, &batch(&recs, T));
    same("ring", l.ring(G).0, 1)?;
    same("records", seqs_of(&sealed(&mut l, L1)?, 1), (1..=40).collect())
}

/// Kept runs leave their link's count once framed: after a seal the link
/// holds its frame's bytes, and nothing once the network takes them.
fn kept_runs_leave_the_count_when_framed() -> Result<(), String> {
    let a = slot("u1");
    let one = wire::num::len64(&u1(1, T));
    let mut l = links_with(Dials { ring_cap: one, ..Dials::default() });
    load(&mut l, &[(a, 0)]);
    sub(&mut l, L1, 1, &[(a, 0)]);
    for seq in 1..=3 {
        apply(&mut l, &u1(seq, T));
    }
    let fx = seal(&mut l);
    let n = fx.frame_len(pieces_of(&fx, L1).ok_or("no frame")?);
    same("held", l.waiting(L1), n)?;
    step(&mut l, Input::Sent { link: L1, bytes: n });
    same("taken", l.waiting(L1), 0)
}

/// `subscribe.31`: a kept run's cost in its queue is taken out as it is
/// framed, not counted again beside its `DELTA`'s bytes: at a cap of the
/// `DELTA`'s bytes, a kept run and a ring run go together.
fn kept_run_is_not_counted_twice() -> Result<(), String> {
    let a = slot("u1");
    let one = wire::num::len64(&u1(1, T));
    let ready = |cap: u64| {
        let mut l = links_with(Dials { ring_cap: one, queue_cap: cap, ..Dials::default() });
        load(&mut l, &[(a, 0)]);
        sub(&mut l, L1, 1, &[(a, 0)]);
        apply(&mut l, &u1(1, T));
        apply(&mut l, &u1(2, T));
        l
    };
    let fx = seal(&mut ready(1 << 20));
    let len = fx.frame_len(pieces_of(&fx, L1).ok_or("no frame")?);
    same("both", seqs_of(&sealed(&mut ready(len), L1)?, 1), vec![1, 2])
}

/// CL5: a link holds exactly its frames' bytes, so a `DELTA`'s length is
/// known byte for byte: sub numbers of one, two and three bytes, over a
/// hundred slots merged, a merged slot's sequence crossing 127 to 128, run
/// counts past 127 and time steps from 0 to past 2^21.
fn delta_length_is_exact() -> Result<(), String> {
    let keys: Vec<String> = (0..150).map(|i| format!("p{i}")).collect();
    let mut seqs: BTreeMap<u16, u64> = keys.iter().map(|k| (slot(k), 125)).collect();
    let mut l = links();
    let at: Vec<(u16, u64)> = seqs.iter().map(|(&s, &q)| (s, q)).collect();
    load(&mut l, &at);
    for (link, no) in [(L1, 1), (L2, 127), (L3, 128), (L1, 16_384)] {
        sub(&mut l, link, no, &at);
    }
    let mut r = Seeds(0x1234_5678_9abc_def1);
    let mut time = T;
    for count in [3, 140, 1, 200, 17, 129] {
        for _ in 0..count {
            let mut recs = Vec::new();
            for _ in 0..=r.below(2) {
                let k = &keys[wire::num::ix64(r.below(150))];
                let q = seqs.entry(slot(k)).or_default();
                *q += 1;
                recs.push(rec(*q, k, 1));
            }
            time += [0, 1, 127, 128, 20_000, 3_000_000][wire::num::ix64(r.below(6))];
            apply(&mut l, &batch(&recs, time));
        }
        let fx = seal(&mut l);
        for link in [L1, L2, L3] {
            let n = fx.frame_len(pieces_of(&fx, link).ok_or("no frame")?);
            same("held", l.waiting(link), n)?;
            step(&mut l, Input::Sent { link, bytes: n });
        }
    }
    Ok(())
}

/// The frame budget and the queue cap each take a message of exactly their
/// bytes; one byte less, and it does not fit.
fn budgets_and_caps_take_their_bound() -> Result<(), String> {
    let a = slot("u1");
    let runs = |budget: u64| {
        let mut l = links_with(Dials { frame_budget: budget, ..Dials::default() });
        load(&mut l, &[(a, 0)]);
        sub(&mut l, L1, 1, &[(a, 0)]);
        apply(&mut l, &u1(1, T));
        apply(&mut l, &u1(2, T));
        l
    };
    let fx = seal(&mut runs(1 << 20));
    let len = fx.frame_len(pieces_of(&fx, L1).ok_or("no frame")?);
    same("runs at the budget", seqs_of(&sealed(&mut runs(len), L1)?, 1), vec![1, 2])?;
    same("one byte less", seqs_of(&sealed(&mut runs(len - 1), L1)?, 1), vec![1])?;
    // Two subscriptions refused before `Loaded`: an `END` each.
    let ends = |dials: Dials| {
        let mut l = links_with(dials);
        sub(&mut l, L1, 1, &[]);
        sub(&mut l, L1, 2, &[]);
        l
    };
    let fx = seal(&mut ends(Dials::default()));
    let two = fx.frame_len(pieces_of(&fx, L1).ok_or("no frame")?);
    let at = Dials { frame_budget: two, ..Dials::default() };
    same("ends at the budget", sealed(&mut ends(at), L1)?.len(), 2)?;
    let less = Dials { frame_budget: two - 1, ..Dials::default() };
    same("one byte less", sealed(&mut ends(less), L1)?.len(), 1)?;
    let one_end = |cap: u64| {
        let mut l = links_with(Dials { queue_cap: cap, ..Dials::default() });
        sub(&mut l, L1, 1, &[]);
        l
    };
    same("an end at the cap", sealed(&mut one_end(two / 2), L1)?, vec![end(1, RETRY)])?;
    same("one byte less", sealed(&mut one_end(two / 2 - 1), L1)?, vec![end(1, wire::flow::BACKPRESSURE)])
}

/// A batch that does not read ends its group's subscriptions `retry`, and
/// what waited on them leaves their link's count.
fn bad_batch_frees_what_waited() -> Result<(), String> {
    let mut l = links_with(Dials { part_cap: 16, ..Dials::default() });
    let a = slot("u1");
    load(&mut l, &[(a, 1)]);
    sub(&mut l, L1, 1, &[]);
    picture(&mut l, L1, 1, &named_rows(10))?;
    hold(l.waiting(L1) > 0, "the parts wait")?;
    let mut b = u1(2, T);
    let last = b.len() - 1;
    b[last] ^= 1;
    apply(&mut l, &b);
    let fx = seal(&mut l);
    same("ended", decode(&frame_of(&fx, L1)?)?, vec![end(1, RETRY)])?;
    step(&mut l, Input::Sent { link: L1, bytes: fx.frame_len(pieces_of(&fx, L1).ok_or("no frame")?) });
    same("its count", l.waiting(L1), 0)
}

/// `subscribe.31`: a batch no empty link has room for cuts the link at the
/// seal that finds it, and that seal ends the link's subscriptions of a
/// quiet group as well, in order, and closes the link.
fn overflow_at_a_seal_ends_quiet_subs_in_that_seal() -> Result<(), String> {
    let (a, b) = (slot("u1"), slot("u2"));
    let mut l = links_with(Dials { queue_cap: 40, ..Dials::default() });
    load(&mut l, &[(a, 0)]);
    load_in(&mut l, G2, &[(b, 0)]);
    sub_in(&mut l, L1, G2, 1, &[(b, 0)]);
    sub(&mut l, L1, 2, &[(a, 0)]);
    sub_in(&mut l, L1, G2, 3, &[(b, 0)]);
    hold(pieces_of(&seal(&mut l), L1).is_none(), "nothing yet")?;
    apply(&mut l, &u1(1, T));
    let fx = seal(&mut l);
    let want: Vec<_> = (1..=3).map(|s| end(s, wire::flow::BACKPRESSURE)).collect();
    same("ends", decode(&frame_of(&fx, L1)?)?, want)?;
    hold(fx.list.contains(&Effect::Close { link: L1 }), "closed")
}

/// `subscribe.31`: a link past its cap takes no new subscription, and a
/// `SUB` that names one of its numbers leaves that number's `END
/// backpressure` to go.
fn sub_on_a_closing_link_is_not_taken() -> Result<(), String> {
    let mut l = links_with(Dials { queue_cap: 100, part_cap: 1000, ..Dials::default() });
    let a = slot("u1");
    load(&mut l, &[(a, 0)]);
    sub(&mut l, L1, 1, &[(a, 0)]);
    sub(&mut l, L1, 2, &[]);
    too_big(&mut l, 2)?;
    sub(&mut l, L1, 1, &[(a, 0)]);
    sub(&mut l, L1, 9, &[(a, 0)]);
    hold(!l.has(L1, 9), "no new subscription")?;
    let fx = seal(&mut l);
    let want = vec![end(1, wire::flow::BACKPRESSURE), end(2, wire::flow::BACKPRESSURE)];
    same("ends", decode(&frame_of(&fx, L1)?)?, want)?;
    hold(fx.list.contains(&Effect::Close { link: L1 }), "closed")
}

/// A small seeded number source, for the seeded rows.
pub(super) struct Seeds(pub(super) u64);

impl Seeds {
    pub(super) fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n
    }
}

/// What one subscription got in a seeded run: the first batch it is owed,
/// the records' sequences it got, whether it ended, and, for a partition's
/// link, the partition's number among the run's keys.
struct Got {
    from: usize,
    seqs: Vec<u64>,
    ended: bool,
    key: Option<usize>,
}

/// Seeded runs on three links with small dials, a seal each round: batches,
/// subscriptions of the whole resource or of one partition, two of the
/// partitions in one slot, joining at the floor or at the fold, the network
/// taking all, half or none of a link's bytes. Every frame reads strictly
/// and, holding more than one message, keeps to its budget; no link holds
/// past its cap; and in the end each subscription still live got every
/// record of its selection from where it joined, once and in order, and one
/// that was cut got a first part of them.
fn seeded_runs_keep_every_record() -> Result<(), String> {
    for seed in 1..=120u64 {
        let mut r = Seeds(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1);
        let dials = Dials {
            ring_cap: 300 + r.below(3000),
            queue_cap: 1500 + r.below(20_000),
            part_cap: 64,
            frame_budget: 60 + r.below(1500),
            past_cap: flow::PAST_CAP,
        };
        seeded(&mut r, dials).map_err(|e| format!("seed {seed}, {dials:?}: {e}"))?;
    }
    Ok(())
}

fn seeded(r: &mut Seeds, dials: Dials) -> Result<(), String> {
    let remote = |no: u64| LinkId { no: u32::try_from(no).unwrap_or(0), local: false };
    let keys: Vec<String> = (0..11).map(|i| format!("s{i}")).chain([twin("s0")]).collect();
    let mut seqs: BTreeMap<u16, u64> = keys.iter().map(|k| (slot(k), 0)).collect();
    let mut l = links_with(dials);
    load(&mut l, &seqs.iter().map(|(&s, &q)| (s, q)).collect::<Vec<_>>());
    let mut committed: Vec<Vec<(u16, u64, usize)>> = Vec::new();
    let mut got: BTreeMap<(u32, u64), Got> = BTreeMap::new();
    let mut owed: BTreeMap<u32, u64> = BTreeMap::new();
    let (mut next_sub, mut time) = (1, T);
    for _ in 0..300 {
        match r.below(10) {
            0..=4 => {
                let n = if r.below(15) == 0 { 30 } else { 1 + r.below(4) };
                let (mut recs, mut kept) = (Vec::new(), Vec::new());
                for _ in 0..n {
                    let ki = wire::num::ix64(r.below(12));
                    let k = &keys[ki];
                    let q = seqs.entry(slot(k)).or_default();
                    *q += 1;
                    recs.push(rec(*q, k, 1));
                    kept.push((slot(k), *q, ki));
                }
                time += r.below(300);
                apply(&mut l, &batch(&recs, time));
                committed.push(kept);
            }
            5 if got.len() < 8 => {
                let link = remote(1 + r.below(3));
                let mut cursor =
                    if r.below(2) == 0 { l.floors(G) } else { seqs.iter().map(|(&s, &q)| (s, q)).collect() };
                // Half are a partition's link, whose cursor names its slot.
                let key = (r.below(2) == 0).then(|| wire::num::ix64(r.below(12)));
                if let Some(ki) = key {
                    cursor.retain(|&(s, _)| s == slot(&keys[ki]));
                }
                let fx = match key {
                    Some(ki) => part_sub(&mut l, link, next_sub, &keys[ki], &cursor),
                    None => sub(&mut l, link, next_sub, &cursor),
                };
                hold(fx.list.is_empty(), "a SUB at a kept place joins with no effect")?;
                let at: BTreeMap<u16, u64> = cursor.into_iter().collect();
                let from = committed
                    .iter()
                    .position(|b| {
                        b.iter().any(|&(s, q, _)| match key {
                            Some(ki) => s == slot(&keys[ki]) && at.get(&s).is_none_or(|&c| q > c),
                            None => at.get(&s).is_none_or(|&c| q > c),
                        })
                    })
                    .unwrap_or(committed.len());
                let ended = !l.has(link, next_sub);
                got.insert((link.no, next_sub), Got { from, seqs: Vec::new(), ended, key });
                next_sub += 1;
            }
            5..=7 => {
                let link = 1 + r.below(3);
                let o = owed.entry(u32::try_from(link).unwrap_or(0)).or_default();
                let take = [*o, *o / 2, 0][wire::num::ix64(r.below(3))];
                *o -= take;
                step(&mut l, Input::Sent { link: remote(link), bytes: take });
            }
            _ => {}
        }
        let fx = seal(&mut l);
        take_frames(&mut l, &fx, dials, &mut got, &mut owed)?;
        for no in 1..=3 {
            hold(l.waiting(remote(no)) <= dials.queue_cap, "a link held past its cap")?;
        }
        hold(l.counts().peak <= dials.queue_cap, "the peak passed the cap")?;
    }
    // The network takes everything, until nothing more goes.
    for _ in 0..10_000 {
        for no in 1..=3 {
            let o = owed.insert(u32::try_from(no).unwrap_or(0), 0).unwrap_or(0);
            step(&mut l, Input::Sent { link: remote(no), bytes: o });
        }
        let fx = seal(&mut l);
        if fx.list.is_empty() {
            break;
        }
        take_frames(&mut l, &fx, dials, &mut got, &mut owed)?;
    }
    for (k, g) in &got {
        let want: Vec<u64> = committed
            .get(g.from..)
            .unwrap_or(&[])
            .iter()
            .flatten()
            .filter(|&&(_, _, ki)| g.key.is_none_or(|p| p == ki))
            .map(|&(_, q, _)| q)
            .collect();
        if g.ended {
            hold(want.starts_with(&g.seqs), &format!("sub {k:?}: a cut subscription got other records"))?;
        } else {
            same(&format!("sub {k:?}"), &g.seqs, &want)?;
        }
    }
    Ok(())
}

/// Reads a seal's frames as each link's reader does, and counts what each
/// link owes the network; a link closed goes down.
fn take_frames(
    l: &mut Links,
    fx: &Effects,
    dials: Dials,
    got: &mut BTreeMap<(u32, u64), Got>,
    owed: &mut BTreeMap<u32, u64>,
) -> Result<(), String> {
    for e in &fx.list {
        match e {
            Effect::Frame { link, pieces } => {
                let mut b = Vec::new();
                fx.messages(*pieces, &mut b);
                let msgs = decode(&b)?;
                let n = fx.frame_len(*pieces);
                hold(msgs.len() == 1 || n <= dials.frame_budget, "a frame past its budget")?;
                *owed.entry(link.no).or_default() += n;
                for m in msgs {
                    match m {
                        Msg::Delta { sub, runs, .. } => {
                            let g = got.get_mut(&(link.no, sub)).ok_or("a DELTA for no subscription")?;
                            hold(!g.ended, "a DELTA after its END")?;
                            g.seqs.extend(runs.into_iter().flat_map(|(_, q)| q));
                        }
                        Msg::End { sub, .. } => {
                            if let Some(g) = got.get_mut(&(link.no, sub)) {
                                g.ended = true;
                            }
                        }
                        Msg::Snap { .. } => return Err("a picture no subscription asked for".into()),
                    }
                }
            }
            Effect::Close { link } => {
                step(l, Input::Down { link: *link });
                owed.insert(link.no, 0);
                for (k, g) in got.iter_mut() {
                    if k.0 == link.no {
                        g.ended = true;
                    }
                }
            }
            _ => {}
        }
    }
    Ok(())
}

/// `subscribe.6`: the group's last subscriber gets each batch though it is
/// behind the others, its backlog still waiting in the ring.
fn last_subscriber_behind_gets_each_batch() -> Result<(), String> {
    let mut l = links();
    let a = slot("u1");
    load(&mut l, &[(a, 0)]);
    sub(&mut l, L1, 1, &[(a, 0)]);
    apply(&mut l, &u1(1, T));
    seal(&mut l);
    sub(&mut l, L3, 7, &[(a, 0)]);
    apply(&mut l, &u1(2, T));
    let fx = seal(&mut l);
    same("caught up", seqs_of(&decode(&frame_of(&fx, L1)?)?, 1), vec![2])?;
    same("behind", seqs_of(&decode(&frame_of(&fx, L3)?)?, 7), vec![1, 2])
}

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
    same("delta", msgs, vec![Msg::Delta { sub: 1, touched: vec![(a, 4)], runs: vec![(T, vec![1, 3])] }])?;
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
    same("delta", sealed(&mut l, L1)?, vec![Msg::Delta { sub: 1, touched: vec![(a, 3)], runs: vec![(T + 5, vec![2])] }])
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
    sub(&mut l, L3, 2, &[(a, 0), (b, 0)]);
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
        rows: vec![(key("u1"), 2, int(1))],
        piece: None,
        cut: false,
        head: None,
    };
    same("picture", sealed(&mut l, L1)?, vec![want])?;
    apply(&mut l, &batch(&[rec(4, "u1", 5), rec(2, "u2", 6)], T));
    same("delta", sealed(&mut l, L1)?, vec![Msg::Delta { sub: 1, touched: vec![(a, 4)], runs: vec![(T, vec![4])] }])
}

/// A partition's link reads its own slot's floor alone: another slot's
/// floor past the cursor, which sends a whole resource's subscription a
/// picture, does not; its own slot's does.
fn partition_reads_its_own_floor() -> Result<(), String> {
    let mut l = links();
    let (a, b) = (slot("u1"), slot("u2"));
    load(&mut l, &[(a, 0), (b, 5)]);
    let fx = part_sub(&mut l, L1, 1, "u1", &[(a, 0)]);
    same("its own slot kept", kinds(&fx), Vec::<&str>::new())?;
    let fx = sub(&mut l, L2, 1, &[(a, 0)]);
    same("the whole resource, below another slot's floor", kinds(&fx), vec!["picture"])?;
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
    let want = Msg::Delta { sub: 1, touched: vec![(a, 2)], runs: vec![(T, vec![1]), (1, vec![2])] };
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
        let want = Msg::Delta { sub: 1, touched: vec![(a, 2)], runs: vec![(T, vec![1])] };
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
    same("delta", sealed(&mut l, L2)?, vec![Msg::Delta { sub: 1, touched: vec![(a, 2)], runs: vec![(T, vec![2])] }])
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
    same("delta", sealed(&mut l, L1)?, vec![Msg::Delta { sub: 1, touched: vec![(b, 1)], runs: vec![(T, vec![1])] }])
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
    same("delta", sealed(&mut l, L1)?, vec![Msg::Delta { sub: 1, touched: vec![(a, 1)], runs: vec![(T, vec![1])] }])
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
    same("delta", sealed(&mut l, L1)?, vec![Msg::Delta { sub: 1, touched: vec![(a, 3)], runs: vec![(T, vec![1, 2])] }])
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
    same("delta", sealed(&mut l, L1)?, vec![Msg::Delta { sub: 1, touched: vec![(a, 2)], runs: vec![(T, vec![1])] }])
}
