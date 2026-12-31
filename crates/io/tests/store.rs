//! The store thread's work (spec/HEAL.md 2.3, "Wired in Node and `io`"):
//! the rows of `common/idrows.rs`, each a test here.

mod common;

/// Runs row `name` of the table.
fn row(name: &str) {
    let (_, r) = common::idrows::ID_ROWS.iter().find(|(n, _)| *n == name).expect("a row of the table");
    if let Err(e) = r() {
        panic!("{name}: {e}");
    }
}

#[test]
fn a_candidate_is_read_back_by_the_next_life() {
    row("a_candidate_is_read_back_by_the_next_life");
}

#[test]
fn a_kept_id_replaces_the_candidate() {
    row("a_kept_id_replaces_the_candidate");
}

#[test]
fn a_kept_id_answers_kept_with_no_create() {
    row("a_kept_id_answers_kept_with_no_create");
}

#[test]
fn a_cut_before_the_rename_leaves_the_candidate() {
    row("a_cut_before_the_rename_leaves_the_candidate");
}

#[test]
fn a_cut_after_the_rename_reads_whole() {
    row("a_cut_after_the_rename_reads_whole");
}

#[test]
fn a_free_name_stores_the_candidate() {
    row("a_free_name_stores_the_candidate");
}

#[test]
fn a_taken_name_answers_the_stored_id() {
    row("a_taken_name_answers_the_stored_id");
}

#[test]
fn a_create_in_flight_is_never_read_half_made() {
    row("a_create_in_flight_is_never_read_half_made");
}

#[test]
fn a_crash_after_the_link_keeps_the_object() {
    row("a_crash_after_the_link_keeps_the_object");
}

#[test]
fn a_cut_before_the_link_leaves_the_name_free() {
    row("a_cut_before_the_link_leaves_the_name_free");
}

#[test]
fn a_store_s_folder_found_there_stands_a_cut() {
    row("a_store_s_folder_found_there_stands_a_cut");
}

#[test]
fn another_project_s_object_is_refused() {
    row("another_project_s_object_is_refused");
}

#[test]
fn a_create_looks_at_group_0_s_hold_first() {
    row("a_create_looks_at_group_0_s_hold_first");
}

#[test]
fn the_thread_answers_each_ask_to_the_thread_that_asked() {
    row("the_thread_answers_each_ask_to_the_thread_that_asked");
}

#[test]
fn an_open_of_a_lost_table_is_answered_under_threads() {
    row("an_open_of_a_lost_table_is_answered_under_threads");
}

#[test]
fn an_ask_made_again_takes_the_place_of_the_one_that_waits() {
    row("an_ask_made_again_takes_the_place_of_the_one_that_waits");
}

#[test]
fn a_founding_stopped_at_any_call_goes_on_and_none_is_made_twice() {
    row("a_founding_stopped_at_any_call_goes_on_and_none_is_made_twice");
}

#[test]
fn a_failed_ask_stops_the_thread() {
    row("a_failed_ask_stops_the_thread");
}

#[test]
fn a_slow_disk_call_holds_up_no_look_at_rest() {
    row("a_slow_disk_call_holds_up_no_look_at_rest");
}
