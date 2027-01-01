//! A follower's reads of its holder's log (spec/DISK.md 2.13): the rows of
//! `common/frows.rs`, each a test here.

mod common;

fn row(name: &str) {
    let (_, r) = common::frows::FOLLOWER_ROWS.iter().find(|(n, _)| *n == name).expect("a row of the table");
    if let Err(e) = r() {
        panic!("{name}: {e}");
    }
}

#[test]
fn a_follower_gives_each_line_once_as_the_log_grows() {
    row("a_follower_gives_each_line_once_as_the_log_grows");
}

#[test]
fn groups_that_begin_at_different_lines_of_a_log_get_each_once() {
    row("groups_that_begin_at_different_lines_of_a_log_get_each_once");
}

#[test]
fn a_group_with_no_line_yet_takes_a_later_save() {
    row("a_group_with_no_line_yet_takes_a_later_save");
}

#[test]
fn a_line_not_whole_is_not_there_yet() {
    row("a_line_not_whole_is_not_there_yet");
}

#[test]
fn lines_read_under_a_hold_that_fell_are_not_given() {
    row("lines_read_under_a_hold_that_fell_are_not_given");
}

#[test]
fn a_take_ends_the_restore_with_the_lines_not_yet_given() {
    row("a_take_ends_the_restore_with_the_lines_not_yet_given");
}

#[test]
fn a_take_goes_on_from_its_followers_line() {
    row("a_take_goes_on_from_its_followers_line");
}

#[test]
fn a_log_file_that_opens_no_more_breaks_its_table_alone() {
    row("a_log_file_that_opens_no_more_breaks_its_table_alone");
}

#[test]
fn lines_that_do_not_read_are_left_to_the_take() {
    row("lines_that_do_not_read_are_left_to_the_take");
}

#[test]
fn a_restore_asked_again_ends_the_one_before() {
    row("a_restore_asked_again_ends_the_one_before");
}

#[test]
fn a_restore_followed_ends_before_the_next_whoever_has_the_table() {
    row("a_restore_followed_ends_before_the_next_whoever_has_the_table");
}

#[test]
fn a_restore_followed_ends_as_its_table_closes() {
    row("a_restore_followed_ends_as_its_table_closes");
}

#[test]
fn a_start_deleted_while_it_is_read_is_not_a_loss() {
    row("a_start_deleted_while_it_is_read_is_not_a_loss");
}

#[test]
fn a_run_asked_under_a_hold_that_fell_waits_for_no_take() {
    row("a_run_asked_under_a_hold_that_fell_waits_for_no_take");
}

#[test]
fn a_hold_with_no_start_yet_is_not_followed() {
    row("a_hold_with_no_start_yet_is_not_followed");
}

#[test]
fn a_follower_goes_to_the_next_holder_with_no_line_to_read() {
    row("a_follower_goes_to_the_next_holder_with_no_line_to_read");
}

#[test]
fn lines_whose_look_fails_are_not_given() {
    row("lines_whose_look_fails_are_not_given");
}

#[test]
fn another_table_in_the_folder_ends_the_restore() {
    row("another_table_in_the_folder_ends_the_restore");
}
