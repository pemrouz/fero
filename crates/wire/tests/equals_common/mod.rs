//! The cases `equals`' bar is read on (spec/SURFACE.md 5.11, the speed
//! work's frame, item 2), which the timed reading (`tests/equals_time.rs`),
//! the tests of `equals` (`tests/value.rs`) and E3, the count of the bytes
//! it reads (`wire`'s own unit test, in `src/value.rs`), share; and the
//! seeded deep pairs E1, E3 and E4 draw. The items are in `shared.rs`,
//! which E3 takes too.
//!
//! Each case is a value `a` and the same value `b` with every object's
//! keys in reverse order, so they are out of step at every level; and
//! `changed`, `b` with the last field `a` lists at the innermost level
//! holding a number one less, so the difference is reached last when `a`
//! is walked in its order, and the two keep the same length.

#![allow(dead_code)]

use wire::value::{put_value, Value, DEPTH_MAX};

include!("shared.rs");
