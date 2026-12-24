//! Rows tied to a session (spec/SURFACE.md 5.17; crates/kernel/DESIGN.md
//! 2.5, "Rows tied to a session").
//!
//! - S1, seeded runs of a group's ties against a plain model, on a leader
//!   and a follower: `tieds/seeded.rs`;
//! - S2, the named cases of a group's ties and removes: `tieds/named.rs`;
//! - the known sessions (`presence-rows.5`), and a quiet group's removes,
//!   on a Node: `tieds/known.rs`;
//! - what a tie costs, a count run by hand: `tieds/time.rs`.
//!
//! Each of the step's markers, switched off in a copy of this binary, turns
//! its tests red.

extern crate alloc;

mod common;
mod tieds;

#[cfg(feature = "switch")]
#[test]
fn presence_rows_4_switched_off_bites() {
    rule::copy::bites_each(
        "presence-rows.4",
        &[
            "tieds::named::a_tied_set_ties_its_row_on_every_copy_and_layer",
            "tieds::seeded::s1_seeded_ties_against_a_plain_model",
        ],
    );
}

#[cfg(feature = "switch")]
#[test]
fn presence_rows_5_switched_off_bites() {
    rule::copy::bites(
        "presence-rows.5",
        "tieds::known::a_tied_write_of_a_session_not_known_is_retry_and_logged_nowhere",
    );
}

#[cfg(feature = "switch")]
#[test]
fn presence_rows_6_switched_off_bites() {
    rule::copy::bites_each(
        "presence-rows.6",
        &[
            "tieds::named::another_sessions_write_moves_the_tie",
            "tieds::known::a_quiet_group_seals_its_removes_once_fed",
        ],
    );
}
