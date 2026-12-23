//! Each marker of growth, healing and the hand-back bites (spec/HEAL.md 4;
//! the kernel's DESIGN 5.4 gate 10, for sites no door input reaches yet):
//! with the rule switched off, the rows named for it fail a check, and
//! with every rule on every row is green. The rows are growth's and
//! healing's (`heals/rows.rs`) and the hand-back's (`heals/backs.rs`). A
//! row that panics is counted apart: with `meta-directory.1` off,
//! `home.rs`'s site is off too, and most rows panic in the test's world
//! builder, whose home table then does not hold the world's record, not in
//! the step.
//!
//! Node does not call `heal.rs` until step HT ends (HEAL 6), so no world
//! reaches these sites, and `sim-run kernel-events --off` turns no table
//! red for them: these rows are their bites. The switch is one number for
//! the whole process, so this binary has one test, which switches each
//! rule off in turn. Run with `--features switch`.

#![cfg(feature = "switch")]

extern crate alloc;

mod heals;

use alloc::collections::BTreeSet;
use core::panic::AssertUnwindSafe;
use std::panic::catch_unwind;

/// Each id with a marker in `heal.rs`, and a row its off form must turn
/// red by a failed check, not a panic; an id listed twice must turn both
/// red. HEAL 4's tests, the kernel's half: G8's pick table
/// (`healing-self.19`: a pick among machines with one copy and five takes
/// the one with one), and for each other id the row where its absence
/// makes the change `voters`, `one-change` or `promote-now` would catch in
/// the world (a voter that joins unheld, an add before its placement, a
/// live voter removed, a removal from three voters, a standby kept, a
/// stale hint taken); for seven of them also the row that holds the
/// page's safety properties on drawn runs (`heals/props.rs`), red by a
/// property, not by its reach. The page's model row is red for every id
/// but `meta-directory.1`, whose off form panics in the world builder
/// first; its one row red through the step is a walk that ends at the
/// record's update.
const PLANTS: &[(&str, &str)] = &[
    ("growth.1", "growth_sends_a_first_placement_of_three"),
    ("growth.1", "two_voters_grow_again_when_a_machine_comes"),
    ("growth.1", "the_step_follows_the_pages_model"),
    ("growth.2", "one_voter_waits_for_both_learners"),
    ("growth.2", "a_third_machine_known_keeps_one_voter"),
    ("growth.2", "the_step_follows_the_pages_model"),
    ("growth.3", "two_voters_step_back_while_a_gone_machine_is_listed"),
    ("growth.3", "the_leader_is_never_made_a_learner"),
    ("growth.3", "the_step_follows_the_pages_model"),
    ("growth.4", "a_gone_learner_is_dropped"),
    ("growth.4", "the_step_follows_the_pages_model"),
    ("learners.3", "a_learner_behind_the_commit_waits"),
    ("learners.3", "one_voter_waits_for_both_learners"),
    ("learners.3", "the_step_follows_the_pages_model"),
    ("learners.3", "the_pages_safety_properties_hold_on_drawn_runs"),
    ("healing-self.1", "a_healthy_group_rests"),
    ("healing-self.1", "the_step_follows_the_pages_model"),
    ("healing-self.2", "the_placed_machine_is_added_as_a_learner"),
    ("healing-self.2", "growth_adds_each_placed_machine_as_a_learner"),
    ("healing-self.2", "the_step_follows_the_pages_model"),
    ("healing-self.3", "a_healthy_group_rests"),
    ("healing-self.3", "the_step_follows_the_pages_model"),
    ("healing-self.4", "four_voters_promote_no_learner"),
    ("healing-self.4", "the_step_follows_the_pages_model"),
    ("healing-self.6", "a_gone_voter_goes_before_a_gone_learner"),
    ("healing-self.6", "the_step_follows_the_pages_model"),
    ("healing-self.7", "a_surplus_removal_waits_for_the_others"),
    ("healing-self.7", "four_voters_remove_the_gone_one"),
    ("healing-self.7", "the_step_follows_the_pages_model"),
    ("healing-self.8", "with_no_spare_three_voters_rest"),
    ("healing-self.8", "a_learner_behind_the_commit_waits"),
    ("healing-self.8", "the_step_follows_the_pages_model"),
    ("healing-self.8", "the_pages_safety_properties_hold_on_drawn_runs"),
    ("healing-self.10", "three_voters_keep_a_voter_the_placement_leaves_out"),
    ("healing-self.10", "the_step_follows_the_pages_model"),
    ("healing-self.11", "four_voters_remove_the_one_the_placement_leaves_out"),
    ("healing-self.11", "the_step_follows_the_pages_model"),
    ("healing-self.12", "a_surplus_removal_waits_for_the_others"),
    ("healing-self.12", "the_step_follows_the_pages_model"),
    ("healing-self.14", "a_learner_that_answered_long_ago_waits"),
    ("healing-self.14", "a_full_learner_does_not_answer_now"),
    ("healing-self.14", "the_step_follows_the_pages_model"),
    ("healing-self.14", "the_pages_safety_properties_hold_on_drawn_runs"),
    ("healing-self.15", "a_gone_voters_place_goes_to_a_pick"),
    ("healing-self.15", "a_retiring_machines_place_goes_to_a_pick"),
    ("healing-self.15", "the_step_follows_the_pages_model"),
    ("healing-self.15", "the_pages_safety_properties_hold_on_drawn_runs"),
    ("healing-self.16", "a_pick_passes_over_a_machine_not_reached"),
    ("healing-self.16", "a_placed_machine_not_reached_is_dialled_before_its_add"),
    ("healing-self.16", "the_step_follows_the_pages_model"),
    ("healing-self.17", "a_spare_known_only_by_the_directory_is_dialled"),
    ("healing-self.17", "a_placed_machine_not_reached_is_dialled_before_its_add"),
    ("healing-self.17", "the_step_follows_the_pages_model"),
    ("healing-self.19", "a_pick_among_one_copy_and_five_takes_the_one_with_one"),
    ("healing-self.19", "a_pick_of_equal_copies_takes_the_most_room"),
    ("healing-self.19", "a_pick_takes_a_listed_machine_before_one_never_listed"),
    ("healing-self.19", "the_step_follows_the_pages_model"),
    ("healing-self.20", "two_groups_keep_no_standby"),
    ("healing-self.20", "one_group_keeps_no_standby"),
    ("healing-self.20", "the_step_follows_the_pages_model"),
    ("meta-members.2", "a_pick_passes_over_a_retiring_machine"),
    ("meta-members.2", "a_retiring_learner_is_not_promoted"),
    ("meta-members.2", "growth_places_picks_before_a_retiring_voter"),
    ("meta-members.2", "the_step_follows_the_pages_model"),
    ("meta-members.2", "the_pages_safety_properties_hold_on_drawn_runs"),
    ("meta-catalog.3", "a_pick_passes_over_a_machine_with_no_allowed_hash"),
    ("meta-catalog.3", "a_placed_machine_with_no_allowed_hash_gives_its_place"),
    ("meta-catalog.3", "the_step_follows_the_pages_model"),
    ("meta-catalog.3", "the_pages_safety_properties_hold_on_drawn_runs"),
    ("planner-hints.1", "a_gone_hint_for_a_machine_linked_is_passed_over"),
    ("planner-hints.1", "a_gone_hint_stays_stale_after_its_link_came"),
    ("planner-hints.1", "the_step_follows_the_pages_model"),
    ("planner-hints.1", "the_pages_safety_properties_hold_on_drawn_runs"),
    ("planner-hints.2", "a_gone_hint_heals_at_once"),
    ("planner-hints.2", "the_step_follows_the_pages_model"),
    ("planner-hints.5", "a_place_hint_is_written"),
    ("planner-hints.5", "the_step_follows_the_pages_model"),
    ("meta-directory.1", "growth_walks_from_one_voter_to_three"),
    // The hand-back and the lead hints (HEAL 2.6, G9): for each id a row
    // at each of its sites (the leader's step, the preferred member's ask,
    // the taker's check, the front's count), and the drawn rows red by a
    // property: the leader's model and safety properties, and one member's
    // threads and front (`heals/pulls.rs`).
    ("handback.1", "an_ask_from_a_machine_not_preferred_is_dropped"),
    ("handback.1", "the_preferred_member_asks_after_settle_ms"),
    ("handback.1", "after_a_return_the_copy_settles_again_before_it_asks"),
    ("handback.1", "the_caps_properties_hold_on_drawn_runs_of_a_members_threads"),
    ("handback.1", "the_step_with_asks_and_hints_follows_the_pages_model"),
    ("handback.1", "the_hand_backs_safety_properties_hold_on_drawn_runs"),
    ("handback.2", "an_ask_from_a_learner_is_dropped"),
    ("handback.2", "a_learner_never_asks"),
    ("handback.2", "the_caps_properties_hold_on_drawn_runs_of_a_members_threads"),
    ("handback.2", "the_step_with_asks_and_hints_follows_the_pages_model"),
    ("handback.2", "the_hand_backs_safety_properties_hold_on_drawn_runs"),
    ("handback.3", "a_preferred_members_ask_is_handed_the_leadership"),
    ("handback.3", "a_hand_backs_timeout_now_needs_a_place"),
    ("handback.3", "the_front_grants_at_most_four"),
    ("handback.3", "the_busiest_ask_is_granted_first"),
    ("handback.3", "an_old_busy_ask_ranks_below_a_new_one_once_its_count_is_less"),
    ("handback.3", "ten_groups_are_handed_back_four_at_a_time_busiest_first"),
    ("handback.3", "the_caps_properties_hold_on_drawn_runs_of_a_members_threads"),
    ("handback.3", "the_step_with_asks_and_hints_follows_the_pages_model"),
    ("handback.3", "the_hand_backs_safety_properties_hold_on_drawn_runs"),
    ("handback.4", "a_place_not_won_within_won_is_returned"),
    ("handback.4", "after_a_return_the_copy_settles_again_before_it_asks"),
    ("handback.4", "the_caps_properties_hold_on_drawn_runs_of_a_members_threads"),
    ("planner-hints.3", "a_lead_hint_sends_its_record_first"),
    ("planner-hints.3", "a_lead_hints_transfer_waits_for_its_record"),
    ("planner-hints.3", "while_a_lead_hint_is_kept_an_ask_from_another_is_dropped"),
    ("planner-hints.3", "the_step_with_asks_and_hints_follows_the_pages_model"),
    ("planner-hints.3", "the_hand_backs_safety_properties_hold_on_drawn_runs"),
    ("planner-hints.4", "a_lead_hint_moves_the_leadership_at_once_once_recorded"),
    ("planner-hints.4", "the_step_with_asks_and_hints_follows_the_pages_model"),
    ("planner-hints.4", "the_hand_backs_safety_properties_hold_on_drawn_runs"),
    ("planner-hints.6", "an_ask_from_a_draining_machine_is_dropped"),
    ("planner-hints.6", "an_ask_from_a_retiring_machine_is_dropped"),
    ("planner-hints.6", "a_lead_hint_to_a_draining_machine_waits"),
    ("planner-hints.6", "a_draining_or_retiring_copy_never_asks"),
    ("planner-hints.6", "a_leaving_copy_drops_every_timeout_now"),
    ("planner-hints.6", "the_caps_properties_hold_on_drawn_runs_of_a_members_threads"),
    ("planner-hints.6", "the_step_with_asks_and_hints_follows_the_pages_model"),
    ("planner-hints.6", "the_hand_backs_safety_properties_hold_on_drawn_runs"),
    ("watchdog.2", "an_ask_from_a_stalled_machine_is_dropped"),
    ("watchdog.2", "a_lead_hint_to_a_stalled_machine_waits"),
    ("watchdog.2", "a_stalled_copy_never_asks"),
    ("watchdog.2", "a_stalled_copy_drops_every_timeout_now"),
    ("watchdog.2", "the_caps_properties_hold_on_drawn_runs_of_a_members_threads"),
    ("watchdog.2", "the_step_with_asks_and_hints_follows_the_pages_model"),
    ("watchdog.2", "the_hand_backs_safety_properties_hold_on_drawn_runs"),
];

/// The rows that are red now: those whose checks failed, and apart from
/// them those that panicked, which with a rule off is mostly the test's
/// world builder (`home.rs` shares `meta-directory.1`), not the step.
fn red() -> (Vec<&'static str>, Vec<&'static str>) {
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let (mut failed, mut panicked) = (Vec::new(), Vec::new());
    for &(name, row) in heals::rows::ROWS.iter().chain(heals::backs::ROWS) {
        match catch_unwind(AssertUnwindSafe(row)) {
            Ok(Ok(())) => {}
            Ok(Err(_)) => failed.push(name),
            Err(_) => panicked.push(name),
        }
    }
    std::panic::set_hook(hook);
    (failed, panicked)
}

/// Every id marked in `heal.rs`.
fn marked() -> BTreeSet<String> {
    let text = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/heal.rs")).unwrap();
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
    assert_eq!(marked(), ids, "the ids heal.rs marks, and the ids with a plant");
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
            heals::rows::ROWS.len() + heals::backs::ROWS.len(),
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
