//! Each of flow's rule markers bites (client DESIGN 4.2 and 5.4; the
//! kernel's gate 10 in flow's form): with the rule switched off, the rows of
//! the F-flow event table that name it go red, and with every rule on they
//! are green.
//!
//! The switch is one number for the whole process, so this binary has one
//! test, which switches each rule off in turn.

extern crate alloc;

mod common;

use alloc::collections::BTreeSet;
use core::panic::AssertUnwindSafe;
use std::panic::catch_unwind;

/// Each id with a switch in flow, and a row its off form must turn red; an
/// id listed twice must turn both red.
const PLANTS: &[(&str, &str)] = &[
    ("subscribe.1", "state_sub_before_loaded_retries"),
    ("subscribe.2", "state_cursor_past_fold_retries"),
    ("subscribe.4", "log_sub_before_loaded_retries"),
    ("subscribe.5", "log_cursor_past_fold_retries"),
    ("subscribe.7", "state_sub_before_loaded_retries"),
    ("subscribe.7", "log_feed_out_of_order_retries"),
    ("subscribe.27", "end_drops_the_subscription"),
    ("subscribe.31", "full_queue_ends_backpressure_and_closes"),
    ("subscribe.31", "picture_past_the_cap_is_served_whole"),
    ("subscribe.32", "records_part_built_once"),
    ("subscribe.32", "partition_part_built_once"),
    ("subscribe.37", "big_picture_goes_in_parts"),
    ("subscribe.37", "big_row_is_cut_across_parts"),
    ("subscribe.41", "time_steps_from_the_last_sent"),
    ("subscribe.6", "every_subscriber_gets_each_batch"),
    ("subscribe.6", "last_subscriber_behind_gets_each_batch"),
    ("subscribe.6", "partition_gets_its_records_only"),
    ("subscribe.6", "log_feed_skips_up_to_the_cursor"),
    ("positions.1", "slots_touched_from_the_records"),
    ("positions.1", "partition_gets_its_records_only"),
];

/// The rows that are red now, a panic counted as red.
fn red() -> Vec<&'static str> {
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let red = common::rows::ROWS
        .iter()
        .filter(|(_, row)| !matches!(catch_unwind(AssertUnwindSafe(row)), Ok(Ok(()))))
        .map(|(name, _)| *name)
        .collect();
    std::panic::set_hook(hook);
    red
}

#[test]
fn each_marker_bites() {
    rule::switch_all_on();
    assert_eq!(red(), Vec::<&str>::new(), "red with every rule on");
    let mut missed = Vec::new();
    for &(id, row) in PLANTS {
        rule::switch_off(id);
        let red = red();
        rule::switch_all_on();
        if !red.contains(&row) {
            missed.push(format!("{id}: {row} stayed green (red: {red:?})"));
        }
    }
    assert!(missed.is_empty(), "plants not caught:\n{}", missed.join("\n"));
}

/// Every id the source marks is in the list above, and each listed id is
/// marked: a marker added without a plant fails here.
#[test]
fn every_marker_has_a_plant() {
    let src = concat!(env!("CARGO_MANIFEST_DIR"), "/src");
    let mut ids = BTreeSet::new();
    for f in std::fs::read_dir(src).unwrap() {
        let text = std::fs::read_to_string(f.unwrap().path()).unwrap();
        for part in text.split("rule!(").skip(1) {
            let part = part.trim_start().strip_prefix('"').unwrap();
            ids.insert(part.split('"').next().unwrap().to_string());
        }
    }
    let planted: BTreeSet<String> = PLANTS.iter().map(|(id, _)| id.to_string()).collect();
    assert_eq!(ids, planted);
}
