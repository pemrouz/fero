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
fn a_free_group_waits_until_the_id_is_kept_and_is_then_taken_alone() {
    row("a_free_group_waits_until_the_id_is_kept_and_is_then_taken_alone");
}

#[test]
fn a_dead_start_s_side_files_go_with_the_old_holds() {
    row("a_dead_start_s_side_files_go_with_the_old_holds");
}

#[test]
fn old_holds_and_starts_go_lowest_number_first() {
    row("old_holds_and_starts_go_lowest_number_first");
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
fn a_hold_made_above_at_group_1_before_its_second_list_leaves_no_start_below() {
    row("a_hold_made_above_at_group_1_before_its_second_list_leaves_no_start_below");
}

#[test]
fn a_hold_made_above_as_a_start_is_written_beats_the_take() {
    row("a_hold_made_above_as_a_start_is_written_beats_the_take");
}

#[test]
fn a_take_puts_nothing_in_a_folder_made_again_at_its_path() {
    row("a_take_puts_nothing_in_a_folder_made_again_at_its_path");
}

#[test]
fn a_take_whose_folder_goes_begins_again() {
    row("a_take_whose_folder_goes_begins_again");
}

#[test]
fn a_table_whose_folder_was_deleted_is_refused_and_none_made() {
    row("a_table_whose_folder_was_deleted_is_refused_and_none_made");
}

#[test]
fn a_kept_table_whose_folder_goes_is_never_begun_anew() {
    row("a_kept_table_whose_folder_goes_is_never_begun_anew");
}

#[test]
fn a_hold_or_a_record_that_does_not_read_breaks_its_table_alone() {
    row("a_hold_or_a_record_that_does_not_read_breaks_its_table_alone");
}

#[test]
fn a_start_outlives_a_power_cut_after_the_take() {
    row("a_start_outlives_a_power_cut_after_the_take");
}

#[test]
fn a_take_reads_what_the_start_names_and_a_missing_file_breaks_the_table() {
    row("a_take_reads_what_the_start_names_and_a_missing_file_breaks_the_table");
}

#[test]
fn a_range_that_stops_short_of_its_end_is_missing_its_next_file() {
    row("a_range_that_stops_short_of_its_end_is_missing_its_next_file");
}

#[test]
fn a_condemned_start_s_lines_are_refused_whoever_held_after_it() {
    row("a_condemned_start_s_lines_are_refused_whoever_held_after_it");
}

#[test]
fn a_take_that_reads_its_candidate_s_first_entry_keeps_the_id() {
    row("a_take_that_reads_its_candidate_s_first_entry_keeps_the_id");
}

#[test]
fn a_value_of_zeros_as_long_as_a_read_is_read_whole() {
    row("a_value_of_zeros_as_long_as_a_read_is_read_whole");
}

#[test]
fn a_folder_two_names_share_is_refused_config_naming_both() {
    row("a_folder_two_names_share_is_refused_config_naming_both");
}

#[test]
fn a_folder_deleted_since_leaves_its_id_to_another_table() {
    row("a_folder_deleted_since_leaves_its_id_to_another_table");
}

#[test]
fn a_name_has_its_folder_and_two_names_never_share_one() {
    row("a_name_has_its_folder_and_two_names_never_share_one");
}

#[test]
fn a_long_name_keeps_its_first_180_bytes_and_its_hash() {
    row("a_long_name_keeps_its_first_180_bytes_and_its_hash");
}

/// Timed, so not in the quick set: `cargo test -p io --release --test
/// takes -- --ignored --nocapture` under the perf lock.
#[test]
#[ignore = "timed"]
fn a_take_of_64_mib_of_log_timed() {
    let (mut take, mut read) = common::trows::timed_take_of_64_mib(11);
    take.sort_unstable();
    read.sort_unstable();
    let ms = |us: u64| format!("{}.{}", us / 1000, us % 1000 / 100);
    let line = |t: &[u64]| format!("median {} ms ({} to {})", ms(t[t.len() / 2]), ms(t[0]), ms(t[t.len() - 1]));
    let said = format!("take of 64 MiB: {}; read with no server: {}\n", line(&take), line(&read));
    let _ = std::io::Write::write_all(&mut std::io::stderr(), said.as_bytes());
}

#[test]
fn a_take_notes_a_kept_table_before_its_start_says_so() {
    row("a_take_notes_a_kept_table_before_its_start_says_so");
}

#[test]
fn a_mark_writes_nothing_beside_another_start_s_hold() {
    row("a_mark_writes_nothing_beside_another_start_s_hold");
}

#[test]
fn a_start_names_saved_rows_of_its_own_hold_and_the_lines_they_stand_for() {
    row("a_start_names_saved_rows_of_its_own_hold_and_the_lines_they_stand_for");
}
