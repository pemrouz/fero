//! A full disk (spec/HEAL.md 2.11): every row green, then each marker of
//! `full.rs` switched off in turn (`rule::plants`). The rows are in
//! `fulls/`: the levels and the refusals (`rows.rs`), the full follower on
//! healing's worlds (`follow.rs`), the short leader's hand-away
//! (`away.rs`) and two drawn checks (`props.rs`). `journal.15` is marked
//! six times: for the space's level, which writes are data, a call's take
//! once low, a short leader's hand-away (which `Space::keeps_awake` reads
//! too), a ping that says full, and full past `evict.after`; off, all six
//! are, so no level is ever entered.
//!
//! Node feeds `full.rs` from `space.rs`, and the `short` world (HEAL 5.1)
//! reaches the level's and the door's markers; no table of `sim-run
//! kernel-events --off` turns red for any of them, so these rows are their
//! bites.
//!
//! Plants made by hand, each in a temporary edit, and the rows they
//! turned red:
//! - short at the threshold in place of the threshold plus the small
//!   room: `space_below_the_small_room_is_short`, every row of the short
//!   line, `a_sessions_group_is_set_low_alone` and the drawn refusal;
//! - a call refused at short too: `a_call_is_taken_while_short`,
//!   `a_call_refused_once_low_is_taken_again_once_freed`, the drawn
//!   refusal;
//! - a call never refused: `a_call_is_refused_once_low` and the two other
//!   call rows of low, the drawn refusal;
//! - `#sessions` given short while short: `a_sessions_group_is_set_low_alone`;
//! - a short leader's hand-away to a voter whose pings say full:
//!   `a_short_leader_never_hands_to_a_voter_whose_pings_say_full`,
//!   `a_short_leader_with_no_target_leads_on_and_waits`, the drawn
//!   healing check;
//! - a short leader's hand-away counted in the watchdog's `handed`:
//!   `a_short_leader_s_hand_away_is_not_the_watchdog_s`;
//! - a short leader's hand-away before a stopping leader's hand-over:
//!   `a_stopping_short_leader_hands_over_once_its_calls_end`;
//! - a call's end dropped while low: `a_call_s_end_and_its_removes_are_taken_while_low`;
//!   dropped while short or low: that row and `a_call_s_end_is_taken_while_short`;
//! - a short leader's transfer while a change is in flight:
//!   `a_change_in_flight_holds_a_short_leader_s_hand_away`;
//! - `Heal::short` that leaves a heal at rest:
//!   `a_heal_at_rest_told_short_hands_away_at_the_next_tick`;
//! - a gain that forgets the short word: `a_gain_keeps_a_short_leader_s_level`
//!   and `a_heal_told_short_before_its_first_step_hands_away`;
//! - a call's low check before the cap's:
//!   `a_call_at_the_cap_gets_the_cap_s_answer_while_low`; a data write's
//!   level check before the cap's, in `judge.rs`:
//!   `a_data_write_at_the_cap_gets_the_cap_s_answer_at_both_levels`;
//! - `route.rs`'s `said` with no retry-after: `tests/node.rs`'s
//!   `n_call_a_root_call_refused_disk_full_names_a_wait_of_a_second`.

extern crate alloc;

mod common;
mod fulls;
// `heals` loads the draws file itself, for the files that take no
// `common`; this one takes both.
#[allow(clippy::duplicate_mod)]
mod heals;

use rule::plants::Plants;

/// Each id with a marker in `full.rs`, and a row its off form must turn
/// red by a failed check, not a panic; an id listed twice must turn both
/// red. HEAL 4's `journal.15` tests, the kernel's half: the two lines and
/// their band, a data write of each kind refused at both levels and taken
/// once freed, a call's take refused once low, `#sessions` set low alone,
/// a hand-in's change and a whole hand-in refused, a full learner not
/// promoted and a full voter not counted as holding the commit nor as
/// answering for a leave, a machine full past `evict.after` gone to
/// healing, told once by the table, and a short leader handing its group
/// to a voter with room, its group kept awake until then.
const PLANTS: &[(&str, &str)] = &[
    ("journal.15", "space_below_the_threshold_is_low"),
    ("journal.15", "space_exactly_at_the_threshold_is_short_not_low"),
    ("journal.15", "space_below_the_small_room_is_short"),
    ("journal.15", "space_low_goes_only_past_the_band"),
    ("journal.15", "space_short_goes_only_past_the_band"),
    ("journal.15", "space_falls_short_before_low_and_rises_low_before_short"),
    ("journal.15", "space_counts_each_row_handed_between_two_posts"),
    ("journal.15", "the_rows_taken_between_two_posts_stop_at_the_short_line"),
    ("journal.15", "each_data_write_is_refused_at_both_levels"),
    ("journal.15", "a_write_is_taken_again_once_freed"),
    ("journal.15", "a_call_is_refused_once_low"),
    ("journal.15", "a_call_refused_once_low_is_taken_again_once_freed"),
    ("journal.15", "a_call_resent_while_low_is_refused_then_answered_as_a_repeat"),
    ("journal.15", "a_sessions_group_is_set_low_alone"),
    ("journal.15", "short_and_freed_within_one_batch"),
    ("journal.15", "a_batch_with_one_set_is_refused_whole"),
    ("journal.15", "a_hand_in_s_sets_are_refused_and_its_removes_taken"),
    ("journal.15", "a_whole_hand_in_with_a_set_is_refused_whole"),
    ("journal.15", "a_full_learner_caught_up_is_not_promoted"),
    ("journal.15", "a_full_voter_caught_up_holds_back_a_surplus_removal"),
    ("journal.15", "a_full_voter_does_not_answer_for_a_leave"),
    ("journal.15", "a_full_voter_past_evict_after_is_gone"),
    ("journal.15", "a_full_learner_past_evict_after_is_dropped"),
    ("journal.15", "the_table_tells_full_past_evict_after_once"),
    ("journal.15", "a_heal_at_rest_beside_a_full_voter_wakes_at_the_table_s_word"),
    ("journal.15", "no_data_write_is_taken_while_short"),
    ("journal.15", "healing_never_promotes_a_full_follower"),
    ("journal.15", "a_short_leader_hands_its_group_to_a_voter_with_room"),
    ("journal.15", "a_short_leader_hands_to_the_preferred_member_first"),
    ("journal.15", "a_short_leader_never_hands_to_a_voter_whose_pings_say_full"),
    ("journal.15", "a_short_leader_with_no_target_leads_on_and_waits"),
    ("journal.15", "a_short_leader_hands_one_group_away_at_a_time"),
    ("journal.15", "a_kept_hint_s_record_goes_before_a_short_leader_s_hand_away"),
    ("journal.15", "a_short_leader_s_hand_away_is_not_the_watchdog_s"),
    ("journal.15", "a_gain_keeps_a_short_leader_s_level"),
    ("journal.15", "a_call_s_end_and_its_removes_are_taken_while_low"),
    ("journal.15", "a_heal_told_short_before_its_first_step_hands_away"),
    ("journal.15", "a_heal_at_rest_told_short_hands_away_at_the_next_tick"),
    ("journal.15", "a_change_in_flight_holds_a_short_leader_s_hand_away"),
    ("journal.15", "a_short_leader_s_group_stays_awake_until_handed_away"),
];

#[test]
fn every_row_is_green_and_each_marker_bites() {
    let plants = Plants {
        src: concat!(env!("CARGO_MANIFEST_DIR"), "/src/full.rs"),
        plants: PLANTS,
        tables: &[fulls::rows::ROWS, fulls::follow::ROWS, fulls::away::ROWS, fulls::props::ROWS],
        ..Plants::NONE
    };
    plants.check();
}
