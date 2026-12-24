//! The directory's table (spec/HEAL.md 5.1, "the crate's table"): every
//! row green, then each of its rule markers switched off in turn
//! (`rule::plants`; HEAL 4 and 5.4). The rows are in `common/rows.rs`.

extern crate alloc;

mod common;

use rule::plants::Plants;

/// Each id with a switch in the directory, and a row its off form must
/// turn red; an id listed twice must turn both red. HEAL 4's tests:
/// `.4`, "an entry kept past its link or 20 silent beats"; `.6`, the
/// world's `dirhost`; `.11`, "an old announcer's link drops the new
/// entry"; `.12`, "a clean leave leaves a dead address". Each of a rule's sites has a row of its own: `.4`'s end
/// of a link (`down_...`) and its beat (`silent_...`, and `any_message_is_heard`,
/// which goes red through the beat's switch alone) and its cap (`link_holds_...`,
/// `full_link_...`); `.6`'s waits (`takeover_tries_...`); `.11`'s take-over
/// (`later_...`) and its withdrawal (`withdraw_takes_...`, where no entry
/// is taken over).
const PLANTS: &[(&str, &str)] = &[
    ("soft-directory.4", "down_drops_every_entry_of_the_link"),
    ("soft-directory.4", "silent_link_is_dropped_after_20_beats"),
    ("soft-directory.4", "any_message_is_heard"),
    ("soft-directory.4", "link_holds_at_most_4096_entries"),
    ("soft-directory.4", "full_link_takes_over_nothing_but_keeps_its_own"),
    ("soft-directory.6", "takeover_tries_again_after_each_failure"),
    ("soft-directory.11", "later_announcement_takes_the_entry_over"),
    ("soft-directory.11", "silent_old_link_does_not_drop_the_new_entry"),
    ("soft-directory.11", "withdraw_takes_the_entry_out"),
    ("soft-directory.12", "clean_leave_leaves_no_dead_address"),
    ("soft-directory.12", "leave_in_the_beat_of_its_announcement"),
];

#[test]
fn every_row_is_green_and_each_marker_bites() {
    let plants = Plants {
        src: concat!(env!("CARGO_MANIFEST_DIR"), "/src"),
        plants: PLANTS,
        tables: &[common::rows::ROWS],
        ..Plants::NONE
    };
    plants.check();
}
