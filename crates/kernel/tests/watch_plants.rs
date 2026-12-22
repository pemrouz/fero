//! Each marker of the watchdog bites (spec/HEAL.md 2.8 and 4; the
//! kernel's DESIGN 5.4 gate 10, for sites no door input reaches yet): with
//! the rule switched off, the rows named for it fail a check, and with
//! every rule on every row is green. The rows are `watches/rows.rs`; the
//! hand-away's run on healing's worlds (`heals/`), and seven run the
//! drawn world (`watches/world.rs`). `watchdog.2` is marked in `heal.rs`
//! too (`Pull`'s sites), so its off form turns those off with
//! `Told::stands`.
//!
//! Node does not call `watch.rs` until step HT ends (HEAL 6), so no world
//! reaches these sites, and `sim-run kernel-events --off` turns no table
//! red for them: these rows are their bites. The switch is one number for
//! the whole process, so this binary has one test, which switches each
//! rule off in turn. Run with `--features switch`.
//!
//! By hand, each planted in a copy of the code, the rows run, then taken
//! out, the rows caught two mistakes of the builder's own:
//! 1. each wait starts W again, not only the first since a take, so a main
//!    thread kept busy by calls it never takes is never stalled:
//!    `the_first_wait_since_a_take_starts_w`, and the drawn
//!    `the_judge_follows_its_plain_model` (the judge says healthy where
//!    the model says stalled), with five drawn rows red by their reach
//!    (no run stalls long enough to hand anything away);
//! 2. a hand-away that does not mark the transfer as moving, so the next
//!    step hands the group away again before the first lands:
//!    `one_hand_away_at_a_time`.
//!
//! Three more, planted in the step's review, passed every row then, and
//! each now turns one row red: the preferred member taken while it does
//! not hold the commit or answer now
//! (`a_preferred_member_behind_the_commit_is_passed_over`); a tie given
//! to the follower that answered first, not the lower peer id
//! (`a_tie_goes_to_the_lower_peer_id_whatever_the_answer_order`); and a
//! healthy leader's transfer counted as handed away
//! (`a_healthy_leaders_transfer_is_not_handed_away`).
//!
//! The model's gap (HEAL 2.8; 7.2 item 11), a thread not told yet stands
//! and wins, then hands the group away at once: the scripted world row
//! `a_thread_not_told_stands_and_wins_then_hands_the_group_away`, red with
//! `watchdog.1` off (the group is never handed away once told).

#![cfg(feature = "switch")]

extern crate alloc;

mod heals;
mod watches;

use alloc::collections::BTreeSet;
use core::panic::AssertUnwindSafe;
use std::panic::catch_unwind;

/// Each id with a marker in `watch.rs`, and a row its off form must turn
/// red by a failed check, not a panic; an id listed twice must turn both
/// red. HEAL 4's `watchdog` tests, the kernel's half: `.1`, a stalled
/// leader that leads on, in a row, at rest in drawn runs while a healthy
/// follower holds every entry, and in the gap's script, its group let go
/// quiet before it is handed away, and a kept hint's record never followed
/// by the hand-away; `.2`, a copy that
/// stands, or takes a transfer, while told stalled, in a row and in drawn
/// runs, where a stalled server is then handed a group; `.3`, an answer
/// that says healthy, so a drawn leader hands its group to a stalled
/// follower and a stalled leader keeps a group at rest;
/// `error-shape.4`, a call handed up to wait while told stalled, in a row
/// and in drawn runs.
const PLANTS: &[(&str, &str)] = &[
    ("error-shape.4", "a_thread_told_stalled_answers_a_call_busy"),
    ("error-shape.4", "a_call_is_answered_busy_exactly_while_told_stalled"),
    ("watchdog.1", "a_thread_told_stalled_hands_its_groups_away"),
    ("watchdog.1", "a_stalled_leader_hands_its_group_away"),
    ("watchdog.1", "at_rest_no_stalled_server_leads_a_group_a_healthy_follower_could_lead"),
    ("watchdog.1", "a_thread_not_told_stands_and_wins_then_hands_the_group_away"),
    ("watchdog.1", "a_stalled_leaders_group_stays_awake_until_handed_away"),
    ("watchdog.1", "a_kept_hints_record_goes_before_the_hand_away"),
    ("watchdog.2", "a_thread_told_stalled_stands_for_nothing"),
    ("watchdog.2", "a_stalled_thread_takes_no_transfer_and_asks_no_hand_back"),
    ("watchdog.2", "no_copy_stands_while_its_thread_is_told_stalled"),
    ("watchdog.2", "no_transfer_goes_to_a_follower_whose_answer_said_stalled"),
    ("watchdog.3", "a_thread_told_stalled_says_so_in_its_answers"),
    ("watchdog.3", "at_rest_no_stalled_server_leads_a_group_a_healthy_follower_could_lead"),
    ("watchdog.3", "no_transfer_goes_to_a_follower_whose_answer_said_stalled"),
];

/// The rows that are red now: those that failed a check, and those that
/// panicked, apart.
fn red() -> (Vec<&'static str>, Vec<&'static str>) {
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let (mut failed, mut panicked) = (Vec::new(), Vec::new());
    for &(name, row) in watches::rows::ROWS {
        match catch_unwind(AssertUnwindSafe(row)) {
            Ok(Ok(())) => {}
            Ok(Err(_)) => failed.push(name),
            Err(_) => panicked.push(name),
        }
    }
    std::panic::set_hook(hook);
    (failed, panicked)
}

/// Every id marked in `watch.rs`.
fn marked() -> BTreeSet<String> {
    let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/watch.rs")).unwrap();
    text.split("rule!(")
        .skip(1)
        .map(|part| part.trim_start().strip_prefix('"').unwrap().split('"').next().unwrap().to_string())
        .collect()
}

/// Each id off in turn: its rows red by a failed check, not a panic, and
/// every row green with all on. Prints, for each id, the rows its off form
/// turns red, the panics apart. Every id the file marks is in the list,
/// and each listed id is marked, so a marker added without a plant fails
/// here.
#[test]
#[allow(clippy::print_stdout)]
fn each_marker_bites() {
    let ids: BTreeSet<String> = PLANTS.iter().map(|(id, _)| (*id).to_string()).collect();
    assert_eq!(marked(), ids, "the ids watch.rs marks, and the ids with a plant");
    rule::switch_all_on();
    assert_eq!(red(), (Vec::new(), Vec::new()), "red with every rule on");
    let mut missed = Vec::new();
    for id in &ids {
        rule::switch_off(id);
        let (failed, panicked) = red();
        rule::switch_all_on();
        println!(
            "{id} off: {} of {} rows failed a check: {}; {} panicked{}{}",
            failed.len(),
            watches::rows::ROWS.len(),
            failed.join(", "),
            panicked.len(),
            if panicked.is_empty() { "" } else { ": " },
            panicked.join(", ")
        );
        for &(_, row) in PLANTS.iter().filter(|(i, _)| i == id) {
            if !failed.contains(&row) {
                let how = if panicked.contains(&row) { "panicked" } else { "stayed green" };
                missed.push(format!("{id}: {row} {how} (failed: {failed:?})"));
            }
        }
    }
    assert!(missed.is_empty(), "plants not caught:\n{}", missed.join("\n"));
}
