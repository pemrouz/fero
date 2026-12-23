//! The watchdog (spec/HEAL.md 2.8): every row green, then each marker
//! of `watch.rs` switched off in turn (`rule::plants`). The rows are in
//! `watches/rows.rs`: the hand-away's run on healing's worlds
//! (`heals/`), and seven run the drawn world (`watches/world.rs`).
//!
//! Node does not call `watch.rs` yet (HEAL 6), so no world reaches its
//! markers and `sim-run kernel-events --off` turns no table red for
//! them: these rows are their bites.
//!
//! `watchdog.2` is marked in `heal.rs` too (`Pull`'s sites), so its off
//! form turns those off with `Told::stands`.

extern crate alloc;

mod heals;
mod watches;

use rule::plants::Plants;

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

#[test]
fn every_row_is_green_and_each_marker_bites() {
    let plants = Plants {
        src: concat!(env!("CARGO_MANIFEST_DIR"), "/src/watch.rs"),
        plants: PLANTS,
        tables: &[watches::rows::ROWS],
        ..Plants::NONE
    };
    plants.check();
}
