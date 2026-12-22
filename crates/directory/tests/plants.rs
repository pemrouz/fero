//! Each of the directory's rule markers bites (spec/HEAL.md 4 and 5.4; the
//! kernel's DESIGN 5.4 gate 10 in flow's form): with the rule switched
//! off, the table's rows that HEAL 4 names for it go red, and with every
//! rule on they are green.
//!
//! The switch is one number for the whole process, so this binary has one
//! test, which switches each rule off in turn.

extern crate alloc;

mod common;

use alloc::collections::BTreeSet;
use core::panic::AssertUnwindSafe;
use std::panic::catch_unwind;

/// Each id with a switch in the directory, and a row its off form must
/// turn red; an id listed twice must turn both red. HEAL 4's tests:
/// `.4`, "an entry kept past its link or 20 silent beats"; `.11`, "an old
/// announcer's link drops the new entry"; `.12`, "a clean leave leaves a
/// dead address". Each of a rule's sites has a row of its own: `.4`'s end
/// of a link (`down_...`) and its beat (`silent_...`, and `any_message_is_heard`,
/// which goes red through the beat's switch alone); `.11`'s take-over
/// (`later_...`) and its withdrawal (`withdraw_takes_...`, where no entry
/// is taken over).
const PLANTS: &[(&str, &str)] = &[
    ("soft-directory.4", "down_drops_every_entry_of_the_link"),
    ("soft-directory.4", "silent_link_is_dropped_after_20_beats"),
    ("soft-directory.4", "any_message_is_heard"),
    ("soft-directory.11", "later_announcement_takes_the_entry_over"),
    ("soft-directory.11", "silent_old_link_does_not_drop_the_new_entry"),
    ("soft-directory.11", "withdraw_takes_the_entry_out"),
    ("soft-directory.12", "clean_leave_leaves_no_dead_address"),
    ("soft-directory.12", "leave_in_the_beat_of_its_announcement"),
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

/// Prints, for each id, the rows its off form turns red.
#[test]
#[allow(clippy::print_stdout)]
fn each_marker_bites() {
    rule::switch_all_on();
    assert_eq!(red(), Vec::<&str>::new(), "red with every rule on");
    let mut missed = Vec::new();
    let ids: BTreeSet<&str> = PLANTS.iter().map(|(id, _)| *id).collect();
    for id in ids {
        rule::switch_off(id);
        let red = red();
        rule::switch_all_on();
        println!("{id} off: {} rows red: {}", red.len(), red.join(", "));
        for &(_, row) in PLANTS.iter().filter(|(i, _)| *i == id) {
            if !red.contains(&row) {
                missed.push(format!("{id}: {row} stayed green (red: {red:?})"));
            }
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
