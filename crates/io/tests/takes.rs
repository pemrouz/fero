//! The take's rows (spec/DISK.md 2.3): the rows of `common/trows.rs`,
//! each a test here.
#![cfg(target_os = "linux")]

mod common;

/// Runs row `name` of the table.
fn row(name: &str) {
    let (_, r) = common::trows::TAKE_ROWS.iter().find(|(n, _)| *n == name).expect("a row of the table");
    if let Err(e) = r() {
        panic!("{name}: {e}");
    }
}

#[test]
fn a_new_table_is_taken_at_hold_1_and_a_let_go_one_above_it_the_old_files_gone() {
    row("a_new_table_is_taken_at_hold_1_and_a_let_go_one_above_it_the_old_files_gone");
}

#[test]
fn a_hold_whose_line_is_torn_or_whose_start_has_no_record_is_taken_above() {
    row("a_hold_whose_line_is_torn_or_whose_start_has_no_record_is_taken_above");
}

#[test]
fn a_live_holder_makes_the_take_wait_and_says_its_address_until_it_lets_go() {
    row("a_live_holder_makes_the_take_wait_and_says_its_address_until_it_lets_go");
}

#[test]
fn a_hold_made_at_the_same_number_stands_and_the_take_waits() {
    row("a_hold_made_at_the_same_number_stands_and_the_take_waits");
}

#[test]
fn a_hold_made_above_before_the_second_list_wins_and_the_take_waits() {
    row("a_hold_made_above_before_the_second_list_wins_and_the_take_waits");
}

#[test]
fn a_start_outlives_a_power_cut_after_the_take() {
    row("a_start_outlives_a_power_cut_after_the_take");
}

#[test]
fn a_take_reads_what_the_start_names_and_a_missing_file_breaks_the_table() {
    row("a_take_reads_what_the_start_names_and_a_missing_file_breaks_the_table");
}
