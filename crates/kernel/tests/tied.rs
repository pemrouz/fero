//! Rows tied to a session (spec/SURFACE.md 5.17; crates/kernel/DESIGN.md
//! 2.5, "Rows tied to a session").
//!
//! - The known sessions (`presence-rows.5`), on a Node: `tieds/known.rs`.
//!
//! Each of the step's markers, switched off in a copy of this binary, turns
//! its tests red.

extern crate alloc;

mod common;
mod tieds;

#[cfg(feature = "switch")]
#[test]
fn presence_rows_5_switched_off_bites() {
    rule::copy::bites(
        "presence-rows.5",
        "tieds::known::a_tied_write_of_a_session_not_known_is_retry_and_logged_nowhere",
    );
}
