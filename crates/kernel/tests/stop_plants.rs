//! Each marker of the clean stop bites (spec/HEAL.md 2.7 and 4; the
//! kernel's DESIGN 5.4 gate 10, for sites no door input reaches yet): with
//! the rule switched off, the rows named for it fail a check, and with
//! every rule on every row is green. The rows are `stops/rows.rs`; the
//! leader's run on healing's worlds (`heals/`), and one runs the drawn
//! world (`stops/world.rs`). Every marker sits in `stop.rs`; `heal.rs`
//! calls its sites and marks none.
//!
//! Node does not call `stop.rs` until step HT ends (HEAL 6), so no world
//! reaches these sites, and `sim-run kernel-events --off` turns no table
//! red for them: these rows are their bites. The switch is one number for
//! the whole process, so this binary has one test, which switches each
//! rule off in turn. Run with `--features switch`.
//!
//! By hand, each planted in a copy of the code, the rows run, then taken
//! out:
//! - a mistake of the builder's own: a thread's report added to the sum
//!   without its last one taken away
//!   (`the_waits_sum_each_threads_last_report`,
//!   `drained_once_no_thread_has_an_ask_out_or_a_call`,
//!   `the_stop_exits_clean_once_every_thread_is_done`);
//! - one that G10's review planted and no row caught then: a leaving
//!   leader that hands over with calls running
//!   (`a_leaving_leader_waits_for_its_calls_to_end`);
//! - the clean-stop model's fixes left out: `goindex`, any yes ends the
//!   group (`a_yes_below_its_log_end_is_dropped_and_it_asks_again`,
//!   `a_done_group_whose_log_grows_past_the_yes_asks_again`, the world);
//!   `deadask`, a dead voter removed after the yes too
//!   (`no_dead_voter_is_removed_once_the_leave_has_its_yes`,
//!   `a_yes_is_given_once_an_ask`); `keepmajority`, a draining follower
//!   that waits only for a leader it heard say draining
//!   (`a_follower_waits_for_a_leader_not_heard_draining_when_the_rest_drain`);
//!   `majhold`, "hold every entry" read over every voter left, as
//!   `clean-stop.2` was first written, not over those that answer
//!   (HEAL 2.7, "One reading"; `a_dead_voter_left_behind_holds_no_yes`,
//!   `a_dead_new_voter_behind_holds_no_leave`, the world).
//!
//! As first built, the drawn world found one more: a dead voter removed
//! for a leave while the leaver itself had stopped as a crash, which left
//! the group one live voter of two. The removal now waits for the leaver
//! to answer too (`no_voter_is_removed_for_a_leaver_that_does_not_answer`,
//! and the world).

#![cfg(feature = "switch")]

extern crate alloc;

mod heals;
mod stops;

use alloc::collections::BTreeSet;
use core::panic::AssertUnwindSafe;
use std::panic::catch_unwind;

/// Each id with a marker in `stop.rs`, and a row its off form must turn
/// red by a failed check, not a panic; an id listed twice must turn both
/// red. HEAL 4's `clean-stop` tests, the kernel's half: `.1`, a retiring
/// voter with no spare removed; `.2`, a yes past the voters left, and a
/// yes kept past the leaver's own log; `.3`, a leave that stops as a crash
/// while every group it holds keeps it; `.4`, the only voter's promotion and the
/// removal from two; `.5`, the dead voter kept; `.6`, a write taken after
/// a leader's own removal; `.7`, the drain's hand-over and its follower's
/// wait; `meta-members.1`, the threads' parts started before the ping.
const PLANTS: &[(&str, &str)] = &[
    ("clean-stop.1", "a_leave_with_no_spare_gets_its_yes_and_stays_a_voter"),
    ("clean-stop.1", "drawn_runs_keep_the_pages_stop_properties"),
    ("clean-stop.2", "a_yes_below_its_log_end_is_dropped_and_it_asks_again"),
    ("clean-stop.2", "no_yes_while_a_voter_left_lacks_the_commit"),
    ("clean-stop.2", "drawn_runs_keep_the_pages_stop_properties"),
    ("clean-stop.3", "a_leave_waits_past_its_due_time_while_every_group_keeps_it"),
    ("clean-stop.3", "a_leave_kept_by_a_group_it_is_no_voter_of_waits_past_its_due_time"),
    ("clean-stop.4", "a_leaving_only_voter_promotes_a_caught_up_learner"),
    ("clean-stop.4", "the_leader_removes_a_retiring_leaver_from_two_voters"),
    ("clean-stop.5", "a_dead_voter_is_removed_for_a_leave_past_leave_ms"),
    ("clean-stop.5", "a_dead_voter_of_five_is_removed_for_a_leave_past_leave_ms"),
    ("clean-stop.6", "a_leader_that_appended_its_own_removal_takes_no_write"),
    ("clean-stop.6", "a_leader_made_a_learner_takes_no_write"),
    ("clean-stop.7", "a_draining_follower_goes_when_the_voters_that_stay_are_a_majority"),
    ("clean-stop.7", "a_stopping_leader_hands_the_group_to_a_caught_up_voter"),
    ("clean-stop.7", "a_leaving_leader_waits_for_its_calls_to_end"),
    ("clean-stop.7", "drawn_runs_keep_the_pages_stop_properties"),
    ("meta-members.1", "a_leave_goes_only_once_a_ping_said_retiring"),
    ("meta-members.1", "a_drain_goes_only_once_a_ping_said_draining"),
];

/// The rows that are red now: those that failed a check, and those that
/// panicked, apart.
fn red() -> (Vec<&'static str>, Vec<&'static str>) {
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let (mut failed, mut panicked) = (Vec::new(), Vec::new());
    for &(name, row) in stops::rows::ROWS {
        match catch_unwind(AssertUnwindSafe(row)) {
            Ok(Ok(())) => {}
            Ok(Err(_)) => failed.push(name),
            Err(_) => panicked.push(name),
        }
    }
    std::panic::set_hook(hook);
    (failed, panicked)
}

/// Every id marked in `stop.rs`.
fn marked() -> BTreeSet<String> {
    let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/stop.rs")).unwrap();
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
    assert_eq!(marked(), ids, "the ids stop.rs marks, and the ids with a plant");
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
            stops::rows::ROWS.len(),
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
