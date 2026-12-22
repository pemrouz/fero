//! Each marker of quiet groups bites (spec/HEAL.md 4; the kernel's DESIGN
//! 5.4 gate 10, for sites no door input reaches yet): with the rule
//! switched off, the rows named for it go red, and with every rule on
//! every row is green.
//!
//! Node does not call `quiet.rs` until step HT ends (HEAL 6), so no world
//! reaches these sites, and `sim-run kernel-events --off` turns no table
//! red for them: these rows are their bites. The switch is one number for
//! the whole process, so this binary has one test, which switches each
//! rule off in turn. Run with `--features switch`.

#![cfg(feature = "switch")]

extern crate alloc;

mod quiets;

use alloc::collections::BTreeSet;
use core::panic::AssertUnwindSafe;
use std::panic::catch_unwind;

/// Each id with a marker in `quiet.rs`, and a row its off form must turn
/// red; an id listed twice must turn both red. HEAL 4's `quiet` tests, the
/// kernel's half: `.1`, a leader that goes quiet with a tick to go, with
/// something in flight or its log not committed, and a write or a wake
/// that leaves its idle ticks as they were (fix 2); `.2`, a heard voter
/// below the commit and no heard majority (fix 3), at two to five
/// voters, and so a cut-off leader past `3E - 1` ticks (`NoDeafLeader`);
/// `.3`, no "quiet at" sent, and a quiet copy whose Raft sends (fix 5), so
/// a group never settles (`NoStuck`); `.4`, a follower below i that holds,
/// no made-up heartbeat (fix 4), and a wake the leader does not take, so a
/// cut link moves the leader; `.5`, a write that leaves a quiet copy quiet;
/// `.6`, a silent leader and a vote asked (fix 1, and the leader's wake
/// sent with it), so a crashed quiet leader is never replaced; `.7`, no log
/// end sent or one left unread; and `raft-prevote-checkquorum.7`'s plant,
/// every voter heard, live or dead (HEAL 7.1 item 3), so a cut-off quiet
/// leader leads on (`NoDeafLeader`), a follower whose leader is not heard
/// goes quiet with no look due, and a leader whose voters grew stays quiet
/// on too few.
const PLANTS: &[(&str, &str)] = &[
    ("quiet-groups.1", "a_leader_goes_quiet_after_two_idle_ticks"),
    ("quiet-groups.1", "something_in_flight_keeps_the_leader_awake"),
    ("quiet-groups.1", "a_log_not_all_committed_keeps_the_leader_awake"),
    ("quiet-groups.1", "a_write_starts_the_idle_ticks_again"),
    ("quiet-groups.1", "a_wake_starts_the_two_idle_ticks_again"),
    ("quiet-groups.2", "a_heard_voter_below_the_commit_keeps_the_leader_awake"),
    ("quiet-groups.2", "a_leader_that_hears_no_majority_stays_awake"),
    ("quiet-groups.2", "five_voters_go_quiet_only_with_two_heard"),
    ("quiet-groups.2", "two_voters_go_quiet_only_with_the_other_heard"),
    ("quiet-groups.2", "four_voters_go_quiet_only_with_two_others_heard"),
    ("quiet-groups.2", "no_drawn_seed_leaves_a_leader_deaf"),
    ("quiet-groups.3", "a_leader_goes_quiet_after_two_idle_ticks"),
    ("quiet-groups.3", "a_quiet_copy_whose_raft_sends_wakes"),
    ("quiet-groups.3", "three_voters_go_quiet_and_send_nothing"),
    ("quiet-groups.3", "no_drawn_seed_leaves_the_group_stuck"),
    ("quiet-groups.4", "a_follower_going_quiet_hears_its_leader_once_more"),
    ("quiet-groups.4", "a_follower_below_i_asks_the_leader_to_wake"),
    ("quiet-groups.4", "a_quiet_leader_asked_to_wake_wakes"),
    ("quiet-groups.4", "a_cut_link_moves_no_leader_and_leaves_none_stale"),
    ("quiet-groups.5", "a_write_wakes_a_quiet_leader"),
    ("quiet-groups.5", "a_write_wakes_a_quiet_follower"),
    ("quiet-groups.6", "a_follower_whose_leader_is_silent_wakes_and_asks_a_wake"),
    ("quiet-groups.6", "a_quiet_copy_asked_for_a_vote_wakes"),
    ("quiet-groups.6", "a_quiet_follower_asked_for_a_vote_asks_its_leader_to_wake"),
    ("quiet-groups.6", "a_follower_whose_leader_is_unheard_looks_at_once"),
    ("quiet-groups.6", "a_crashed_quiet_leader_is_replaced"),
    ("quiet-groups.6", "no_drawn_seed_leaves_the_group_stuck"),
    ("quiet-groups.7", "a_link_back_sends_the_log_end"),
    ("quiet-groups.7", "a_leader_told_another_log_end_wakes"),
    ("raft-prevote-checkquorum.7", "a_voter_never_reached_is_not_heard"),
    ("raft-prevote-checkquorum.7", "a_woken_leader_answers_for_each_voter_heard_alone"),
    ("raft-prevote-checkquorum.7", "a_quiet_leader_that_hears_no_majority_wakes"),
    ("raft-prevote-checkquorum.7", "a_quiet_leader_cut_off_steps_down_in_time"),
    ("raft-prevote-checkquorum.7", "two_voters_go_quiet_only_with_the_other_heard"),
    ("raft-prevote-checkquorum.7", "four_voters_go_quiet_only_with_two_others_heard"),
    ("raft-prevote-checkquorum.7", "a_follower_whose_leader_is_unheard_looks_at_once"),
    ("raft-prevote-checkquorum.7", "a_quiet_leader_whose_voters_change_counts_again"),
    ("raft-prevote-checkquorum.7", "no_drawn_seed_leaves_a_leader_deaf"),
];

/// The rows that are red now, a panic counted as red.
fn red() -> Vec<&'static str> {
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let red = quiets::rows::ROWS
        .iter()
        .filter(|(_, row)| !matches!(catch_unwind(AssertUnwindSafe(row)), Ok(Ok(()))))
        .map(|(name, _)| *name)
        .collect();
    std::panic::set_hook(hook);
    red
}

/// Every id marked in `quiet.rs`.
fn marked() -> BTreeSet<String> {
    let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/quiet.rs")).unwrap();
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
    assert_eq!(marked(), ids, "the ids quiet.rs marks, and the ids with a plant");
    rule::switch_all_on();
    assert_eq!(red(), Vec::<&str>::new(), "red with every rule on");
    let mut missed = Vec::new();
    for id in &ids {
        rule::switch_off(id);
        let red = red();
        rule::switch_all_on();
        println!("{id} off: {} of {} rows red: {}", red.len(), quiets::rows::ROWS.len(), red.join(", "));
        for &(_, row) in PLANTS.iter().filter(|(i, _)| i == id) {
            if !red.contains(&row) {
                missed.push(format!("{id}: {row} stayed green (red: {red:?})"));
            }
        }
    }
    assert!(missed.is_empty(), "plants not caught:\n{}", missed.join("\n"));
}
