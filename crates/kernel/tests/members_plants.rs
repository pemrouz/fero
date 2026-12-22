//! Each marker of the table of machines bites (spec/HEAL.md 4; the
//! kernel's DESIGN 5.4 gate 10, for sites no door input reaches yet): with
//! the rule switched off, the rows named for it go red, and with every
//! rule on every row is green.
//!
//! Node does not call `members.rs` until step HT ends (HEAL 6), so no
//! world reaches these sites, and `sim-run kernel-events --off` turns no
//! table red for them: these rows are their bites. The switch is one
//! number for the whole process, so this binary has one test, which
//! switches each rule off in turn. Run with `--features switch`.

#![cfg(feature = "switch")]

extern crate alloc;

mod machines;

use alloc::collections::BTreeSet;
use core::panic::AssertUnwindSafe;
use std::panic::catch_unwind;

/// Each id with a marker in `members.rs`, and a row its off form must turn
/// red; an id listed twice must turn both red. HEAL 4's tests, the
/// kernel's half: `link-pings.2`, "a peer that sends appends but no ping is gone", and a
/// `HELLO` is a frame; `.3`, a dead voter never gone, so never replaced;
/// `.4`, a link cut and healed that stays gone, at a `PING`, at any frame
/// and at a heal past `evict.after`; and `links.1`'s slice-2 site, two
/// links that meet (HEAL 7.2 item 7), both ways round, the higher number
/// of one side's two, and two tables fed one side's two in two orders.
///
/// `raft-config.15`'s plant, "its plant at G4", has no marker to switch
/// yet: the kernel's wall lets no file but Node's Raft drive name the
/// port's word, a marker's id too (STATUS). Its rows are
/// `a_wiped_dir_is_a_new_peer` and
/// `a_hello_with_another_disk_than_the_record_is_a_new_peer`, a wiped dir
/// read as its old peer by a `HELLO` alone and against the members record.
const PLANTS: &[(&str, &str)] = &[
    ("link-pings.2", "any_frame_is_a_sign_of_life"),
    ("link-pings.2", "a_hello_is_a_sign_of_life"),
    ("link-pings.3", "a_peer_silent_past_evict_after_is_gone"),
    ("link-pings.3", "a_machine_never_heard_is_gone_from_when_it_was_known"),
    ("link-pings.4", "the_gone_mark_clears_when_it_answers"),
    ("link-pings.4", "any_frame_clears_the_gone_mark"),
    ("link-pings.4", "a_long_cut_link_is_gone_once_and_back_once"),
    ("links.1", "two_links_that_meet_keep_the_one_the_lower_name_dialled"),
    ("links.1", "two_links_that_meet_the_other_way_round"),
    ("links.1", "of_two_links_one_side_dialled_the_higher_number_stays"),
    ("links.1", "two_tables_fed_two_orders_close_the_same_link"),
];

/// The rows that are red now, a panic counted as red.
fn red() -> Vec<&'static str> {
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let red = machines::rows::ROWS
        .iter()
        .filter(|(_, row)| !matches!(catch_unwind(AssertUnwindSafe(row)), Ok(Ok(()))))
        .map(|(name, _)| *name)
        .collect();
    std::panic::set_hook(hook);
    red
}

/// Every id marked in `members.rs`, in the order first marked.
fn marked() -> BTreeSet<String> {
    let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/members.rs")).unwrap();
    text.split("rule!(")
        .skip(1)
        .map(|part| part.trim_start().strip_prefix('"').unwrap().split('"').next().unwrap().to_string())
        .collect()
}

/// Each id off in turn: its rows red, and every row green with all on.
/// Prints, for each id, the rows its off form turns red. Every id the file
/// marks is in the list, and each listed id is marked, so a marker added
/// without a plant fails here.
#[test]
#[allow(clippy::print_stdout)]
fn each_marker_bites() {
    let ids: BTreeSet<String> = PLANTS.iter().map(|(id, _)| (*id).to_string()).collect();
    assert_eq!(marked(), ids, "the ids members.rs marks, and the ids with a plant");
    rule::switch_all_on();
    assert_eq!(red(), Vec::<&str>::new(), "red with every rule on");
    let mut missed = Vec::new();
    for id in &ids {
        rule::switch_off(id);
        let red = red();
        rule::switch_all_on();
        println!("{id} off: {} of {} rows red: {}", red.len(), machines::rows::ROWS.len(), red.join(", "));
        for &(_, row) in PLANTS.iter().filter(|(i, _)| i == id) {
            if !red.contains(&row) {
                missed.push(format!("{id}: {row} stayed green (red: {red:?})"));
            }
        }
    }
    assert!(missed.is_empty(), "plants not caught:\n{}", missed.join("\n"));
}
