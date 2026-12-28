//! The recover command, the kernel's half (spec/HEAL.md 2.15): every row
//! green, then each marker of `recover.rs` switched off in turn
//! (`rule::plants`). The rows are in `recovers/rows.rs`; the drawn pasts in
//! `recovers/world.rs`.
//!
//! Node does not call `recover.rs` yet (HEAL 6), so no world reaches its
//! markers and `sim-run kernel-events --off` turns no table red for them:
//! these rows are their bites.
//!
//! Plants made by hand, each in a temporary edit, and the rows they
//! turned red:
//! - the model's first change left out, `Push::rose` naming no link:
//!   `a_link_is_checked_again_once_the_home_incarnation_rises`,
//!   `a_link_down_is_named_no_more`;
//! - the model's second change left out, a failed check naming the
//!   asker's incarnation, not the server's:
//!   `a_wrong_cluster_answer_names_the_servers_home_incarnation`,
//!   `a_check_from_a_newer_incarnation_restarts_the_home_copy`;
//! - the known order left out, every log in Raft's order:
//!   `rafts_order_loses_a_known_committed_write_on_five_voters`,
//!   `with_list_it_lists_and_restarts_nothing` and the drawn check that no
//!   known-committed entry is lost (on five voters, two answering);
//! - the listing's trim not started again at each term, so a term's spans
//!   lose the indices an earlier term named:
//!   `each_lost_entry_is_named_once_by_term_then_index` and the drawn
//!   listing;
//! - a voter heard exactly `election.ms` ago taken as still answering:
//!   `a_voter_unheard_for_election_ms_is_dropped`;
//! - where terms differ at the picked snapshot's index, a copy agreeing
//!   up to the index below it, not its commit:
//!   `where_terms_differ_at_the_picked_snapshot_a_copy_agrees_up_to_its_commit`;
//! - a copy's first span not cut at its agreement:
//!   `a_copys_first_span_starts_past_its_agreement` and the drawn listing.

extern crate alloc;

mod recovers;

use rule::plants::Plants;

/// Each id with a marker in `recover.rs`, and a row its off form must turn
/// red; an id listed twice must turn both red. `recover.1`, the listing
/// left empty, so the write the pick drops goes unnamed; `.2`, the refusal
/// never given while a dropped voter still answers; `.3`, the known order's
/// test left out, the order by length alone, which takes the staler log on
/// four voters, the first term the pick's own, the learners not asked, and
/// no hold from a copy's answer to the outcome; `meta-directory.2`, the
/// incarnation not raised and a lower frame kept; `.3`, a higher frame,
/// home table or check that restarts nothing; `.7`, the model's two
/// changes: no link sent the check, new or when the home incarnation
/// rises, and a `wrong-cluster` answer that names 0, as does a server with
/// no home copy.
const PLANTS: &[(&str, &str)] = &[
    ("recover.1", "the_longest_log_can_be_the_staler_one_on_four_voters"),
    ("recover.1", "five_voters_with_three_dead_list_the_other_write_and_the_past"),
    ("recover.1", "each_lost_entry_is_named_once_by_term_then_index"),
    ("recover.1", "below_the_picked_snapshot_a_copy_agrees_up_to_its_commit"),
    ("recover.1", "where_terms_differ_at_the_picked_snapshot_a_copy_agrees_up_to_its_commit"),
    ("recover.1", "a_copys_first_span_starts_past_its_agreement"),
    ("recover.1", "each_drawn_listing_names_exactly_the_writes_the_pick_lacks"),
    ("recover.2", "a_dropped_voter_that_still_answers_refuses"),
    ("recover.2", "the_refusal_names_the_first_in_the_configs_order"),
    ("recover.2", "the_refusal_comes_with_list_too"),
    ("recover.2", "a_voter_with_no_ping_time_given_still_answers"),
    ("recover.3", "the_longest_log_can_be_the_staler_one_on_four_voters"),
    ("recover.3", "rafts_order_loses_a_known_committed_write_on_five_voters"),
    ("recover.3", "the_first_term_is_the_highest_an_answering_copy_holds"),
    ("recover.3", "no_drawn_recovery_loses_an_entry_an_answering_copy_knows_is_committed"),
    ("recover.3", "drawn_recoveries_pick_rafts_order_where_the_answers_meet_every_majority"),
    ("recover.3", "an_append_to_an_answered_copy_before_the_outcome_changes_nothing"),
    ("recover.3", "the_outcome_ends_the_hold"),
    ("recover.3", "a_learners_answer_keeps_the_writes_it_holds_committed"),
    ("recover.3", "the_outcome_waits_for_each_learner_too"),
    ("meta-directory.2", "the_restart_raises_the_incarnation_by_one"),
    ("meta-directory.2", "a_frame_of_a_lower_incarnation_is_dropped"),
    ("meta-directory.2", "a_kept_copy_drops_old_frames_from_its_restart"),
    ("meta-directory.2", "each_drawn_restart_holds_its_config_agreements_and_term"),
    ("meta-directory.3", "a_frame_of_a_higher_incarnation_restarts_the_copy"),
    ("meta-directory.3", "a_higher_incarnation_in_the_home_table_restarts_the_copy"),
    ("meta-directory.3", "a_check_from_a_newer_incarnation_restarts_the_home_copy"),
    ("meta-directory.7", "a_wrong_cluster_answer_names_the_servers_home_incarnation"),
    ("meta-directory.7", "a_link_is_checked_again_once_the_home_incarnation_rises"),
    ("meta-directory.7", "a_new_link_is_sent_the_check_at_once"),
    ("meta-directory.7", "a_server_with_no_home_copy_names_its_tables_incarnation"),
];

#[test]
fn every_row_is_green_and_each_marker_bites() {
    let plants = Plants {
        src: concat!(env!("CARGO_MANIFEST_DIR"), "/src/recover.rs"),
        plants: PLANTS,
        tables: &[recovers::rows::ROWS],
        ..Plants::NONE
    };
    plants.check();
}
