//! A table dropped (spec/DROP.md 7), or closed alone (spec/DISK.md 2.6): the
//! rows of `common/gonerows.rs`, each a test here.

mod common;

/// Runs row `name` of the table.
fn row(name: &str) {
    let (_, r) = common::gonerows::GONE_ROWS.iter().find(|(n, _)| *n == name).expect("a row of the table");
    if let Err(e) = r() {
        panic!("{name}: {e}");
    }
}

#[test]
fn a_name_dropped_is_founded_again_with_a_new_id() {
    row("a_name_dropped_is_founded_again_with_a_new_id");
}

#[test]
fn a_root_alone_brings_its_marks_to_those_that_join_it() {
    row("a_root_alone_brings_its_marks_to_those_that_join_it");
}

#[test]
fn asks_about_two_ids_at_once_are_each_answered() {
    row("asks_about_two_ids_at_once_are_each_answered");
}

#[test]
fn a_start_that_founds_a_table_takes_both_its_groups() {
    row("a_start_that_founds_a_table_takes_both_its_groups");
}

#[test]
fn a_server_stopped_as_its_id_lost_the_name_starts_again() {
    row("a_server_stopped_as_its_id_lost_the_name_starts_again");
}

#[test]
fn an_ask_of_a_dropped_table_is_told_it_is_gone() {
    row("an_ask_of_a_dropped_table_is_told_it_is_gone");
}

#[test]
fn an_open_that_comes_before_the_free_founds_the_name() {
    row("an_open_that_comes_before_the_free_founds_the_name");
}

#[test]
fn a_drop_stopped_at_any_call_leaves_the_whole_table_or_none() {
    row("a_drop_stopped_at_any_call_leaves_the_whole_table_or_none");
}

#[test]
fn a_start_that_hung_in_a_drop_moves_no_newer_table() {
    row("a_start_that_hung_in_a_drop_moves_no_newer_table");
}

#[test]
fn a_take_that_a_drop_overtakes_at_any_call_founds_the_name_anew() {
    row("a_take_that_a_drop_overtakes_at_any_call_founds_the_name_anew");
}

#[test]
fn the_last_start_to_hold_a_group_frees_the_table() {
    row("the_last_start_to_hold_a_group_frees_the_table");
}

#[test]
fn a_server_that_was_away_frees_its_copy_at_its_start() {
    row("a_server_that_was_away_frees_its_copy_at_its_start");
}

#[test]
fn a_table_closed_alone_is_let_go() {
    row("a_table_closed_alone_is_let_go");
}

#[test]
fn a_table_closed_says_each_groups_own_last_line() {
    row("a_table_closed_says_each_groups_own_last_line");
}

#[test]
fn a_take_that_waits_ends_at_the_close() {
    row("a_take_that_waits_ends_at_the_close");
}

#[test]
fn a_table_closed_and_opened_again_is_held_by_the_later_open() {
    row("a_table_closed_and_opened_again_is_held_by_the_later_open");
}

#[test]
fn a_table_opened_again_waits_its_turn_from_its_close() {
    row("a_table_opened_again_waits_its_turn_from_its_close");
}
