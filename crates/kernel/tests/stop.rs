//! A clean stop, a drain and a leave (spec/HEAL.md 2.7): every row
//! green, then each marker of `stop.rs` switched off in turn
//! (`rule::plants`). The rows are in `stops/rows.rs`: the leader's run
//! on healing's worlds (`heals/`), and one runs the drawn world
//! (`stops/world.rs`).
//!
//! Node does not call `stop.rs` yet (HEAL 6), so no world reaches its
//! markers and `sim-run kernel-events --off` turns no table red for
//! them: these rows are their bites.

extern crate alloc;

mod heals;
mod stops;

use rule::plants::Plants;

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

#[test]
fn every_row_is_green_and_each_marker_bites() {
    let plants = Plants {
        src: concat!(env!("CARGO_MANIFEST_DIR"), "/src/stop.rs"),
        plants: PLANTS,
        tables: &[stops::rows::ROWS],
        ..Plants::NONE
    };
    plants.check();
}
