//! The lease, journal, boot and links tables and the rows on servers'
//! threads (spec/SHELL.md 5.3): every row green, then each of `io`'s rule
//! markers switched off in turn (`rule::plants`; 5.4, gate 2).

mod common;

use rule::plants::Plants;

/// Each id with a switch in `io`, and a row its off form must turn red; an
/// id listed twice must turn both red.
const PLANTS: &[(&str, &str)] = &[
    ("dir-lease.1", "record_goes_whole_by_a_side_file"),
    ("dir-lease.1", "crash_while_writing_leaves_no_lock"),
    ("dir-lease.2", "live_holder_refuses_before_any_read"),
    ("dir-lease.3", "foreign_machine_refused_however_old"),
    ("dir-lease.3", "two_machines_with_no_id_are_never_one"),
    ("dir-lease.4", "pid_reused_is_stale"),
    ("dir-lease.4", "zombie_is_stale"),
    ("dir-lease.4", "dead_state_is_stale"),
    ("dir-lease.4", "dead_pid_is_taken_at_once"),
    ("dir-lease.4", "dead_by_pid_but_touched_is_taken"),
    ("dir-lease.5", "other_namespace_quiet_lease_is_taken_whatever_its_pid"),
    ("dir-lease.6", "other_namespace_touching_holder_refuses"),
    ("dir-lease.6", "forward_clock_step_still_watches_a_lease_holder"),
    ("dir-lease.7", "a_long_step_on_the_kernel_thread_keeps_the_lease"),
    ("dir-lease.8", "lease_thread_stops_on_a_foreign_record"),
    ("dir-lease.8", "lease_thread_stops_when_the_lock_is_gone"),
    ("dir-lease.8", "a_mark_needs_the_lock"),
    ("dir-lease.8", "a_live_holder_judged_dead_answers_for_no_row_after_it"),
    ("dir-lease.9", "two_heirs_one_holds"),
    ("dir-lease.10", "heir_paused_before_its_marker_gives_way"),
    ("dir-lease.10", "heir_gives_way_to_a_touch_after_its_watch"),
    ("dir-lease.11", "stale_marker_race_one_holds"),
    ("dir-lease.11", "marker_stale_is_moved_and_the_lock_taken"),
    ("dir-lease.11", "three_heirs_and_a_stale_marker_one_holds"),
    ("dir-lease.12", "release_leaves_a_record_not_its_own"),
    ("dir-lease.12", "release_during_a_takeover_leaves_the_lock"),
    ("dir-lease.13", "epoch_is_one_past_every_name"),
    ("dir-lease.13", "epoch_is_one_past_a_markers_claim"),
    ("dir-lease.13", "a_paused_start_takes_no_epoch_behind_a_life_that_ended"),
    ("dir-lease.14", "only_own_epoch_names_are_made"),
    ("dir-lease.15", "old_folder_is_renamed_before_any_read"),
    ("dir-lease.15", "rename_is_on_disk_before_the_folder_is_read"),
    ("dir-lease.16", "boot_record_is_flushed_before_the_folder_is_read"),
    ("dir-lease.17", "retired_reads_stop_at_the_bound"),
    ("dir-lease.17", "bound_is_shared_in_chain_order"),
    ("dir-lease.17", "unnamed_folder_is_bounded_at_the_open"),
    ("dir-lease.17", "two_live_folders_are_both_bounded"),
    ("dir-lease.17", "torn_boot_record_leaves_its_folder_bounded"),
    ("dir-lease.17", "zombie_extending_a_segment_moves_no_share"),
    ("dir-lease.18", "roll_leaves_a_reader_whole"),
    ("dir-lease.18", "roll_survives_a_power_cut"),
    ("dir-lease.19", "a_dir_of_another_project_is_refused_naming_both"),
    ("dir-lease.19", "a_dir_of_another_project_is_left_as_it_was"),
    ("dir-lease.19", "a_first_open_writes_the_project"),
    ("genesis-conditional-create.1", "a_taken_name_answers_the_stored_id"),
    ("input-recorder.5", "a_kernel_fault_leaves_its_input_last_on_the_tape"),
    ("journal.1", "rounds_keep_buffers_in_order"),
    ("journal.1", "two_threads_rows_take_chain_numbers_as_they_come"),
    ("journal.2", "a_mark_covers_only_rows_written_before_its_flush"),
    ("journal.2", "two_threads_marks_cover_only_what_was_flushed"),
    ("journal.3", "a_bad_row_with_rows_after_it_taints"),
    ("journal.4", "zombie_rows_change_no_size_and_no_read"),
    ("journal.4", "unnamed_folder_ends_at_the_next_folder"),
    ("journal.5", "torn_end_is_cut"),
    ("journal.5", "a_torn_prefix_is_cut"),
    ("journal.6", "short_write_is_written_again"),
    ("journal.7", "a_cut_row_comes_before_the_entries_it_cuts_for"),
    ("journal.8", "cut_rows_keep_the_group_check"),
    ("journal.11", "a_named_segment_survives_a_power_cut"),
    ("journal.11", "segment_is_named_only_at_full_size"),
    ("journal.11", "power_cut_at_every_call"),
    ("journal.11", "a_renamed_segment_survives_a_power_cut_before_the_next_spare"),
    ("journal.11", "a_clean_stop_leaves_no_spare"),
    ("journal.12", "failed_flush_condemns_and_posts_no_mark"),
    ("journal.12", "failed_flush_condemns_across_a_power_cut"),
    ("journal.13", "the_reserve_is_opened_when_no_spare_can_be_made"),
    ("journal.14", "the_reserve_is_opened_when_no_spare_can_be_made"),
    ("journal.16", "a_bad_row_taints_every_group_after_it"),
    ("journal.16", "a_bad_row_with_rows_after_it_taints"),
    ("journal.16", "a_zeroed_hole_with_rows_after_it_taints"),
    ("journal.17", "a_file_of_another_version_is_refused"),
    ("journal.18", "full_disk_shows_only_at_a_spare"),
    ("journal.18", "segment_is_named_only_at_full_size"),
    ("links.2", "a_peer_of_another_project_is_refused"),
    ("links.2", "another_projects_peer_is_closed_unheard"),
    ("links.3", "a_frame_that_does_not_read_closes_bad_shape"),
    ("links.4", "a_frame_past_the_cap_closes_before_its_body"),
    ("links.4", "a_batch_past_its_cap_closes_too_large"),
    ("links.5", "an_ask_in_a_long_form_goes_on_written_again"),
    ("links.6", "one_port_on_this_machine_alone"),
    ("links.7", "raft_numbers_past_the_bound_close_bad_shape"),
    ("ws-listener.1", "a_message_of_two_frames_closes_the_page"),
    ("ws-listener.2", "a_page_is_a_client_and_nothing_else"),
    ("ws-listener.3", "a_refused_upgrade_is_told_so_and_closed"),
    ("subscribe.33", "a_frame_past_the_window_waits_and_one_goes_at_out_0"),
    // Under `group` (spec/SHELL.md 2.15): each new `io` site, on the rows
    // of `common/grows.rs`.
    ("links.3", "a_call_number_used_again_across_groups_closes_the_link"),
    ("cluster-version.1", "a_joined_client_frame_is_read_whole"),
    ("input-recorder.5", "a_fault_on_a_group_thread_stops_with_every_tape_written"),
    ("input-recorder.6", "every_line_call_is_on_the_front_s_tape_in_order"),
    ("main-wake.1", "one_wake_until_a_take"),
    // `dir-lease.7`'s off form under `group`.
    ("dir-lease.7", "a_long_step_on_a_group_thread_keeps_the_lease"),
    // The store thread's (`common/idrows.rs`).
    ("store-calls.1", "a_create_in_flight_is_never_read_half_made"),
];

/// Ids whose marker is the kernel's, and whose bite needs `io`'s threads:
/// the switch is one number for the process, so it reaches the kernel's
/// markers here too (SHELL 2.2).
const KERNEL_PLANTS: &[(&str, &str)] = &[
    ("link-pings.1", "a_quiet_cluster_loses_no_member_link"),
    ("link-pings.2", "appends_with_no_ping_keep_a_member_heard_with_a_real_node"),
    ("soft-directory.1", "a_server_hosts_the_directory_and_announces_what_it_opens"),
    ("soft-directory.3", "another_server_takes_the_host_s_place"),
    ("soft-directory.5", "a_closed_copy_is_withdrawn_under_one"),
    ("soft-directory.5", "a_closed_copy_is_withdrawn_under_group"),
    ("soft-directory.5", "a_closed_copy_is_withdrawn_under_shared"),
    ("soft-directory.6", "another_server_takes_the_host_s_place"),
];

#[test]
fn every_row_is_green_and_each_marker_bites() {
    let plants = Plants {
        src: concat!(env!("CARGO_MANIFEST_DIR"), "/src"),
        plants: PLANTS,
        elsewhere: KERNEL_PLANTS,
        tables: &[
            common::rows::ROWS,
            common::jrows::JOURNAL_ROWS,
            common::jrows::BOOT_ROWS,
            common::damage::DAMAGE_ROWS,
            common::jspace::SPACE_ROWS,
            common::lrows::LINK_ROWS,
            common::lrows::SOCKET_ROWS,
            common::lrows::turns::TURN_ROWS,
            common::lrows::credit::CREDIT_ROWS,
            common::lrows::web::WEB_ROWS,
            common::srows::SERVER_ROWS,
            common::grows::GROUP_ROWS,
            common::calls::CALL_ROWS,
            common::drows::DIR_ROWS,
            common::idrows::ID_ROWS,
        ],
        ..Plants::NONE
    };
    plants.check();
}
