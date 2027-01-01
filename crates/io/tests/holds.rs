//! The disk form's rows (spec/DISK.md 5): the rows of
//! `common/hrows.rs` and of its folder, each a test here.

mod common;

/// Runs row `name` of the table.
fn row(name: &str) {
    use common::hrows::{follow, fresh, full, give, left, lost, sweeps, takers, HOLD_ROWS};
    let more = [
        follow::FOLLOW_ROWS,
        fresh::FRESH_ROWS,
        full::FULL_ROWS,
        give::GIVE_ROWS,
        left::LEFT_ROWS,
        lost::LOST_ROWS,
        sweeps::SWEEP_ROWS,
        takers::TAKER_ROWS,
    ];
    let mut rows = HOLD_ROWS.iter().chain(more.into_iter().flatten());
    let (_, r) = rows.find(|(n, _)| *n == name).expect("a row of the table");
    if let Err(e) = r() {
        panic!("{name}: {e}");
    }
}

#[test]
fn a_start_s_room_never_written_goes_back() {
    row("a_start_s_room_never_written_goes_back");
}

#[test]
fn a_start_that_only_looks_dead_keeps_the_room_it_writes_in() {
    row("a_start_that_only_looks_dead_keeps_the_room_it_writes_in");
}

#[test]
fn a_table_founded_after_its_follower_began_is_followed() {
    row("a_table_founded_after_its_follower_began_is_followed");
}

#[test]
fn servers_of_a_folder_name_each_other_while_they_live() {
    row("servers_of_a_folder_name_each_other_while_they_live");
}

#[test]
fn followers_have_the_groups_between_them_once_the_holder_dies() {
    row("followers_have_the_groups_between_them_once_the_holder_dies");
}

#[test]
fn the_groups_of_a_server_that_goes_are_shared_out_evenly() {
    row("the_groups_of_a_server_that_goes_are_shared_out_evenly");
}

#[test]
fn a_group_moves_to_a_new_server_under_load() {
    row("a_group_moves_to_a_new_server_under_load");
}

#[test]
fn new_servers_have_their_share_and_no_more() {
    row("new_servers_have_their_share_and_no_more");
}

#[test]
fn a_group_given_comes_back_while_its_asker_hangs() {
    row("a_group_given_comes_back_while_its_asker_hangs");
}

#[test]
fn asks_wait_for_a_group_s_next_holder_and_no_longer() {
    row("asks_wait_for_a_group_s_next_holder_and_no_longer");
}

#[test]
fn asks_wait_for_a_next_holder_whose_follower_saw_its_hold_first() {
    row("asks_wait_for_a_next_holder_whose_follower_saw_its_hold_first");
}

#[test]
fn a_table_whose_id_does_not_read_is_broken_whole() {
    row("a_table_whose_id_does_not_read_is_broken_whole");
}

#[test]
fn a_group_that_does_not_read_breaks_alone() {
    row("a_group_that_does_not_read_breaks_alone");
}

#[test]
fn a_server_killed_as_a_group_moves_loses_no_answered_write() {
    row("a_server_killed_as_a_group_moves_loses_no_answered_write");
}

#[test]
fn an_open_in_the_middle_of_a_take_is_answered_once_it_is_done() {
    row("an_open_in_the_middle_of_a_take_is_answered_once_it_is_done");
}

#[test]
fn a_follower_has_each_row_and_takes_the_table_with_them() {
    row("a_follower_has_each_row_and_takes_the_table_with_them");
}

#[test]
fn a_follower_that_stopped_takes_nothing() {
    row("a_follower_that_stopped_takes_nothing");
}

#[test]
fn a_second_server_waits_and_takes_when_the_first_dies() {
    row("a_second_server_waits_and_takes_when_the_first_dies");
}

#[test]
fn a_take_killed_at_each_call_loses_no_answered_write() {
    row("a_take_killed_at_each_call_loses_no_answered_write");
}

#[test]
fn a_take_cut_by_power_at_each_call_loses_no_answered_write() {
    row("a_take_cut_by_power_at_each_call_loses_no_answered_write");
}

#[test]
fn a_taker_held_up_between_list_and_make_gives_way() {
    row("a_taker_held_up_between_list_and_make_gives_way");
}

#[test]
fn a_table_lost_and_taken_again_by_one_server_reads_no_old_line() {
    row("a_table_lost_and_taken_again_by_one_server_reads_no_old_line");
}

#[test]
fn a_hung_holder_that_wakes_answers_nothing_more() {
    row("a_hung_holder_that_wakes_answers_nothing_more");
}

#[test]
fn a_beaten_holder_at_rest_loses_its_table() {
    row("a_beaten_holder_at_rest_loses_its_table");
}

#[test]
fn two_places_of_one_hosts_list_on_one_root_are_refused_by_name() {
    row("two_places_of_one_hosts_list_on_one_root_are_refused_by_name");
}

#[test]
fn data_deleted_under_a_live_server_stops_it() {
    row("data_deleted_under_a_live_server_stops_it");
}

#[test]
fn data_moved_aside_under_a_live_server_stops_it() {
    row("data_moved_aside_under_a_live_server_stops_it");
}

#[test]
fn rm_rf_data_log_first_under_two_servers_leaves_no_answer() {
    row("rm_rf_data_log_first_under_two_servers_leaves_no_answer");
}

#[test]
fn rm_rf_data_tables_first_under_two_servers_leaves_no_answer() {
    row("rm_rf_data_tables_first_under_two_servers_leaves_no_answer");
}

#[test]
fn one_table_s_folder_deleted_loses_that_table_alone() {
    row("one_table_s_folder_deleted_loses_that_table_alone");
}

#[test]
fn each_order_of_the_look_and_the_deletes_gives_way() {
    row("each_order_of_the_look_and_the_deletes_gives_way");
}

#[test]
fn a_fresh_point_of_a_beaten_holder_is_not_reached() {
    row("a_fresh_point_of_a_beaten_holder_is_not_reached");
}

#[test]
fn a_client_s_fresh_read_of_a_beaten_holder_is_sent_on() {
    row("a_client_s_fresh_read_of_a_beaten_holder_is_sent_on");
}

#[test]
fn a_fresh_point_a_beaten_leader_is_asked_for_is_not_reached() {
    row("a_fresh_point_a_beaten_leader_is_asked_for_is_not_reached");
}

#[test]
fn a_beaten_holder_answers_no_follower_s_point() {
    row("a_beaten_holder_answers_no_follower_s_point");
}

#[test]
fn a_beaten_follower_s_voice_reaches_no_fresh_point() {
    row("a_beaten_follower_s_voice_reaches_no_fresh_point");
}

#[test]
fn a_create_whose_look_fails_takes_the_table_again() {
    row("a_create_whose_look_fails_takes_the_table_again");
}

#[test]
#[ignore = "waits for saves and the delete rule (spec/DISK.md 2.7, 2.8)"]
fn an_idle_group_beside_a_busy_one_keeps_the_log_bounded() {
    row("an_idle_group_beside_a_busy_one_keeps_the_log_bounded");
}

#[test]
fn a_missing_file_found_once_gives_way() {
    row("a_missing_file_found_once_gives_way");
}

#[test]
fn a_missing_file_found_twice_stops_the_table_broken() {
    row("a_missing_file_found_twice_stops_the_table_broken");
}

#[test]
fn a_first_start_killed_at_each_call_then_a_power_cut_loses_no_answered_write() {
    row("a_first_start_killed_at_each_call_then_a_power_cut_loses_no_answered_write");
}

#[test]
fn a_dead_holder_s_log_gone_or_damaged_is_never_read_as_empty() {
    row("a_dead_holder_s_log_gone_or_damaged_is_never_read_as_empty");
}

#[test]
fn a_start_file_waits_for_the_first_log_file_s_name() {
    row("a_start_file_waits_for_the_first_log_file_s_name");
}

#[test]
fn two_takers_never_each_keep_one_group() {
    row("two_takers_never_each_keep_one_group");
}

#[test]
fn a_holder_of_group_0_waits_for_no_live_start_at_group_1() {
    row("a_holder_of_group_0_waits_for_no_live_start_at_group_1");
}

#[test]
fn a_take_beaten_at_group_0_leaves_group_1_alone() {
    row("a_take_beaten_at_group_0_leaves_group_1_alone");
}

#[test]
fn a_taker_hung_before_its_read_is_beaten_not_broken() {
    row("a_taker_hung_before_its_read_is_beaten_not_broken");
}

#[test]
fn a_folder_deleted_under_a_waiting_take_is_made_again() {
    row("a_folder_deleted_under_a_waiting_take_is_made_again");
}

#[test]
fn a_hold_half_made_is_never_judged_free() {
    row("a_hold_half_made_is_never_judged_free");
}

#[test]
fn starts_at_one_moment_on_an_empty_root_all_open_it() {
    row("starts_at_one_moment_on_an_empty_root_all_open_it");
}

#[test]
fn a_condemned_start_s_mark_refuses_its_tables_alone() {
    row("a_condemned_start_s_mark_refuses_its_tables_alone");
}

#[test]
fn a_read_back_asked_before_a_loss_stops_no_server() {
    row("a_read_back_asked_before_a_loss_stops_no_server");
}

#[test]
fn a_table_lost_while_closed_is_taken_again_before_it_answers() {
    row("a_table_lost_while_closed_is_taken_again_before_it_answers");
}

#[test]
fn an_id_s_write_into_a_deleted_folder_stops_no_server() {
    row("an_id_s_write_into_a_deleted_folder_stops_no_server");
}

#[test]
fn a_table_another_start_holds_is_known_and_waits_alone() {
    row("a_table_another_start_holds_is_known_and_waits_alone");
}

#[test]
fn a_slow_create_of_one_table_loses_no_other() {
    row("a_slow_create_of_one_table_loses_no_other");
}

#[test]
fn a_table_opened_on_a_full_disk_waits_for_room_alone() {
    row("a_table_opened_on_a_full_disk_waits_for_room_alone");
}

#[test]
fn a_start_on_a_full_disk_is_refused_by_that_name() {
    row("a_start_on_a_full_disk_is_refused_by_that_name");
}

#[test]
fn a_side_file_a_crash_left_goes_at_a_later_start() {
    row("a_side_file_a_crash_left_goes_at_a_later_start");
}

#[test]
fn a_server_stopped_at_any_call_of_its_life_loses_no_answered_write() {
    row("a_server_stopped_at_any_call_of_its_life_loses_no_answered_write");
}

#[test]
fn a_beaten_holder_stopped_at_any_call_of_its_next_take_loses_no_answered_write() {
    row("a_beaten_holder_stopped_at_any_call_of_its_next_take_loses_no_answered_write");
}

#[test]
fn of_two_takers_one_stopped_at_any_call_leaves_the_table_to_the_other() {
    row("of_two_takers_one_stopped_at_any_call_leaves_the_table_to_the_other");
}

#[test]
fn a_harmed_file_costs_no_answered_write_unsaid() {
    row("a_harmed_file_costs_no_answered_write_unsaid");
}

#[test]
fn a_delete_in_any_order_leaves_no_answer_after_it() {
    row("a_delete_in_any_order_leaves_no_answer_after_it");
}

#[test]
fn a_copy_made_under_a_live_server_is_whole_or_says_why_not() {
    row("a_copy_made_under_a_live_server_is_whole_or_says_why_not");
}

#[test]
fn a_broken_table_slows_no_other_and_no_clean_stop() {
    row("a_broken_table_slows_no_other_and_no_clean_stop");
}

#[test]
fn a_voter_whose_note_and_folder_went_forgets_nothing() {
    row("a_voter_whose_note_and_folder_went_forgets_nothing");
}

#[test]
fn a_table_begun_by_a_server_alone_is_not_begun_again() {
    row("a_table_begun_by_a_server_alone_is_not_begun_again");
}
