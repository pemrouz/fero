//! Each of `io`'s rule markers bites (spec/SHELL.md 5.4, gate 2): with the
//! rule switched off, the rows of the lease, journal, boot and links tables
//! that name it go red, and with every rule on they are green.
//!
//! The switch is one number for the whole process, so this binary has one
//! test, which switches each rule off in turn. With `IO_PLANTS_SHOW` set it
//! prints the rows each id turns red, `LATER`'s ids too. The heavy rows,
//! the power-cut sweep, run once with every rule on, then only for the ids
//! that name them (SHELL 2.5, "H3's review fixes"); so do the links
//! table's rows on sockets (SHELL 2.7, "As built at H5") and the rows on
//! one server's threads (2.2, "As built at H6"), each table alone for an
//! id that names a row of it. Since H6's review the
//! kernel's `link-pings.1` bites here too, on three servers' threads.

mod common;

use std::collections::BTreeSet;
use std::io::Write;
use std::panic::{catch_unwind, AssertUnwindSafe};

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
    ("dir-lease.5", "other_namespace_quiet_lease_is_taken_whatever_its_pid"),
    ("dir-lease.6", "dead_by_pid_but_touched_gives_way"),
    ("dir-lease.6", "other_namespace_touching_holder_refuses"),
    ("dir-lease.6", "forward_clock_step_still_watches_a_lease_holder"),
    ("dir-lease.7", "a_long_step_on_the_kernel_thread_keeps_the_lease"),
    ("dir-lease.8", "lease_thread_stops_on_a_foreign_record"),
    ("dir-lease.8", "lease_thread_stops_when_the_lock_is_gone"),
    ("dir-lease.9", "two_heirs_one_holds"),
    ("dir-lease.10", "heir_paused_before_its_marker_gives_way"),
    ("dir-lease.11", "stale_marker_race_one_holds"),
    ("dir-lease.11", "marker_stale_is_moved_and_the_lock_taken"),
    ("dir-lease.11", "three_heirs_and_a_stale_marker_one_holds"),
    ("dir-lease.12", "release_leaves_a_record_not_its_own"),
    ("dir-lease.12", "release_during_a_takeover_leaves_the_lock"),
    ("dir-lease.13", "epoch_is_one_past_every_name"),
    ("dir-lease.13", "epoch_is_one_past_a_markers_claim"),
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
    // Under `group` (spec/SHELL.md 2.15, as built at HT4): each new `io`
    // site, on the rows of `common/grows.rs`.
    ("links.3", "a_call_number_used_again_across_groups_closes_the_link"),
    ("cluster-version.1", "a_joined_client_frame_is_read_whole"),
    ("input-recorder.5", "a_fault_on_a_group_thread_stops_with_every_tape_written"),
    ("input-recorder.6", "every_line_call_is_on_the_front_s_tape_in_order"),
    ("main-wake.1", "one_wake_until_a_take"),
    // HT4's review fixes, pick 7: `dir-lease.7`'s off form under `group`.
    ("dir-lease.7", "a_long_step_on_a_group_thread_keeps_the_lease"),
];

/// Ids with a marker whose bite comes at a later step, with that step;
/// none since H6 gave `dir-lease.7` its kernel thread to touch from.
const LATER: &[(&str, &str)] = &[];

/// Ids whose marker is the kernel's, and whose bite needs `io`'s threads:
/// the switch is one number for the process, so it reaches the kernel's
/// markers here too (SHELL 2.2, "H6's review fixes"). Kept apart, since
/// `every_marker_has_a_plant` lists `io`'s own markers.
const KERNEL_PLANTS: &[(&str, &str)] = &[("link-pings.1", "a_quiet_cluster_loses_no_member_link")];

/// A table of rows.
type Rows = &'static [(&'static str, common::Row)];

/// The heavy tables: the power-cut sweep, the links table's rows on
/// sockets, and the rows on servers' threads.
const HEAVY: [Rows; 5] = [
    common::jrows::HEAVY_ROWS,
    common::lrows::SOCKET_ROWS,
    common::srows::SERVER_ROWS,
    common::grows::GROUP_ROWS,
    common::calls::CALL_ROWS,
];

/// The rows that are red now, a panic counted as red: the light tables'
/// and those of the `heavy` ones given.
fn red(heavy: &[Rows]) -> Vec<&'static str> {
    let hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let red = common::rows::ROWS
        .iter()
        .chain(common::jrows::JOURNAL_ROWS)
        .chain(common::jrows::BOOT_ROWS)
        .chain(common::lrows::LINK_ROWS)
        .chain(heavy.iter().copied().flatten())
        .filter(|(_, row)| !matches!(catch_unwind(AssertUnwindSafe(row)), Ok(Ok(()))))
        .map(|(name, _)| *name)
        .collect();
    std::panic::set_hook(hook);
    red
}

#[test]
fn each_marker_bites() {
    rule::switch_all_on();
    assert_eq!(red(&HEAVY), Vec::<&str>::new(), "red with every rule on");
    let show = std::env::var_os("IO_PLANTS_SHOW").is_some();
    let mut missed = Vec::new();
    for &(id, row) in PLANTS.iter().chain(KERNEL_PLANTS).chain(if show { LATER } else { &[] }) {
        rule::switch_off(id);
        // A heavy table runs only for the id that names a row of it, or
        // each, to show what goes red.
        let heavy: Vec<Rows> = HEAVY
            .into_iter()
            .filter(|t| t.iter().any(|(name, _)| *name == row) || (show && row_is_heavy(row)))
            .collect();
        let red = red(&heavy);
        rule::switch_all_on();
        if show {
            // Shown on request: which rows each id's off form turns red.
            let _ = writeln!(std::io::stderr(), "{id} off: {red:?}");
        }
        if LATER.iter().any(|(l, _)| *l == id) {
            continue;
        }
        if !red.contains(&row) {
            missed.push(format!("{id}: {row} stayed green (red: {red:?})"));
        }
    }
    assert!(missed.is_empty(), "plants not caught:\n{}", missed.join("\n"));
}

/// Whether a heavy table holds `row`.
fn row_is_heavy(row: &str) -> bool {
    HEAVY.iter().any(|t| t.iter().any(|(name, _)| *name == row))
}

/// Every id the source marks is in the lists above, and each listed id is
/// marked: a marker added without a plant fails here.
#[test]
fn every_marker_has_a_plant() {
    fn walk(dir: &std::path::Path, ids: &mut BTreeSet<String>) {
        for f in std::fs::read_dir(dir).unwrap() {
            let path = f.unwrap().path();
            if path.is_dir() {
                walk(&path, ids);
                continue;
            }
            let text = std::fs::read_to_string(path).unwrap();
            for part in text.split("rule!(").skip(1) {
                let part = part.trim_start().strip_prefix('"').unwrap();
                ids.insert(part.split('"').next().unwrap().to_string());
            }
        }
    }
    let mut ids = BTreeSet::new();
    walk(std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/src")), &mut ids);
    let listed: BTreeSet<String> = PLANTS.iter().chain(LATER).map(|(id, _)| id.to_string()).collect();
    assert_eq!(ids, listed);
}
