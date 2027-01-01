//! The F-flow event table (client DESIGN 5.3): every row green, then each
//! of flow's rule markers switched off in turn (`rule::plants`; client
//! DESIGN 4.2 and 5.4). The rows are in `common/rows.rs` and the tables
//! beside it.

extern crate alloc;

mod common;

use rule::plants::Plants;

/// Each id with a switch in flow, and a row its off form must turn red; an
/// id listed twice must turn both red.
const PLANTS: &[(&str, &str)] = &[
    ("subscribe.1", "state_sub_before_loaded_retries"),
    ("subscribe.2", "state_cursor_past_fold_retries"),
    ("subscribe.2", "a_whole_link_returns_at_each_entry"),
    ("subscribe.4", "log_sub_before_loaded_retries"),
    ("subscribe.5", "log_cursor_past_fold_retries"),
    ("subscribe.7", "state_sub_before_loaded_retries"),
    ("subscribe.7", "log_feed_out_of_order_retries"),
    ("subscribe.27", "end_drops_the_subscription"),
    ("subscribe.31", "full_queue_ends_backpressure_and_closes"),
    ("subscribe.31", "picture_past_the_cap_is_served_whole"),
    ("subscribe.32", "records_part_built_once"),
    ("subscribe.32", "partition_part_built_once"),
    ("subscribe.37", "big_picture_goes_in_parts"),
    ("subscribe.37", "big_row_is_cut_across_parts"),
    ("subscribe.41", "time_steps_from_the_last_sent"),
    ("subscribe.6", "every_subscriber_gets_each_batch"),
    ("subscribe.6", "last_subscriber_behind_gets_each_batch"),
    ("subscribe.6", "partition_gets_its_records_only"),
    ("subscribe.6", "log_feed_skips_up_to_the_cursor"),
    ("positions.1", "slots_touched_from_the_records"),
    ("positions.1", "partition_gets_its_records_only"),
    ("subscribe.33", "a_paused_link_frames_nothing"),
    ("subscribe.34", "a_drop_while_paused_skips_and_frees_the_owed_runs"),
    ("subscribe.34", "a_reader_on_a_paused_link_reads_what_the_ring_dropped"),
    ("log-reader.1", "a_reader_starts_where_each_start_lies"),
    ("log-reader.3", "a_reader_past_the_log_or_of_another_partition"),
    ("log-reader.4", "a_reader_starts_where_each_start_lies"),
    ("log-reader.5", "a_reader_ends_at_each_end"),
    ("log-reader.5", "an_end_no_write_passes_ends_at_once"),
    ("log-reader.5", "a_whole_ends_at_each_entry"),
    ("log-reader.6", "a_reader_starts_where_each_start_lies"),
    ("log-reader.7", "a_first_snap_below_a_row_holds_its_row"),
    ("log-reader.7", "a_feed_below_a_row_begins_at_its_whole_value"),
    ("log-reader.8", "a_count_back_on_a_field_counts_its_changes"),
    ("past-reader.1", "a_past_begins_at_its_whole_value_and_ends_at_its_start"),
    ("positions.5", "a_reader_starts_where_each_start_lies"),
    ("positions.7", "a_reader_past_the_log_or_of_another_partition"),
];

#[test]
fn every_row_is_green_and_each_marker_bites() {
    let plants = Plants {
        src: concat!(env!("CARGO_MANIFEST_DIR"), "/src"),
        plants: PLANTS,
        tables: &[
            common::rows::ROWS,
            common::churn::ROWS,
            common::partition::ROWS,
            common::pause::ROWS,
            common::log::ROWS,
            common::found::ROWS,
            common::place::ROWS,
            common::past::ROWS,
            common::word::ROWS,
        ],
        ..Plants::NONE
    };
    plants.check();
}
