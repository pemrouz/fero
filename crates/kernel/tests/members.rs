//! The table of machines (spec/HEAL.md 2.1): every row green, then each
//! marker of `members.rs` switched off in turn (`rule::plants`). The
//! rows are in `machines/rows.rs`.
//!
//! Node keeps a table of `members.rs` (`machines.rs`), but no world
//! reaches most of its markers, so these rows are their bites.
//! `tests/nodes/machines.rs` has Node's rows.

extern crate alloc;

mod machines;

use rule::plants::Plants;

/// Each id with a marker in `members.rs`, and a row its off form must turn
/// red; an id listed twice must turn both red. HEAL 4's tests, the
/// kernel's half: `link-pings.2`, "a peer that sends appends but no ping is gone", and a
/// `HELLO` is a frame; `.3`, a dead voter never gone, so never replaced;
/// `.4`, a link cut and healed that stays gone, at a `PING`, at any frame
/// and at a heal past `evict.after`; `links.1`'s slice-2 site, the higher
/// number of two links to one machine, and two tables fed the two in two
/// orders;
/// `raft-config.15`'s plant at G4, a wiped dir read as its old peer by its
/// member name, by a `HELLO` alone and against the members record (the
/// kernel's wall reads the port's word outside strings);
/// `disk-incarnation.2`'s, a root at a new address read as two machines.
const PLANTS: &[(&str, &str)] = &[
    ("link-pings.2", "any_frame_is_a_sign_of_life"),
    ("link-pings.2", "a_hello_is_a_sign_of_life"),
    ("link-pings.3", "a_peer_silent_past_evict_after_is_gone"),
    ("link-pings.3", "a_machine_never_heard_is_gone_from_when_it_was_known"),
    ("link-pings.3", "a_host_with_no_row_is_gone_past_evict_after_from_the_first_tick"),
    ("link-pings.4", "the_gone_mark_clears_when_it_answers"),
    ("link-pings.4", "any_frame_clears_the_gone_mark"),
    ("link-pings.4", "a_long_cut_link_is_gone_once_and_back_once"),
    ("raft-config.15", "a_wiped_dir_is_a_new_peer"),
    ("raft-config.15", "a_hello_with_another_disk_than_the_record_is_a_new_peer"),
    ("raft-config.15", "a_wiped_dir_under_a_numbered_hosts_name_is_a_new_peer"),
    ("links.1", "of_two_links_one_side_dialled_the_higher_number_stays"),
    ("links.1", "two_tables_fed_two_orders_close_the_same_link"),
    ("disk-incarnation.2", "a_root_at_a_new_address_is_the_same_peer"),
];

#[test]
fn every_row_is_green_and_each_marker_bites() {
    let plants = Plants {
        src: concat!(env!("CARGO_MANIFEST_DIR"), "/src/members.rs"),
        plants: PLANTS,
        tables: &[machines::rows::ROWS],
        ..Plants::NONE
    };
    plants.check();
}
