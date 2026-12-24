//! What the kernel's test files share. A test file takes it with
//! `mod common;`.
//!
//! A run of the whole workspace builds the kernel with `switch`, and the
//! `rule` crate with the runner's `switch-env`, since Cargo unifies
//! features over one build. Then the first marker a test reaches reads
//! `RULE_OFF` from the shell, and a stray variable could turn a test red.
//! So every test makes its group through `group`, which first switches every
//! rule on, and `tests/rules.rs` fails a test file that calls `Group::new`
//! itself. A test that reaches a marker with no group calls `arm` first.
//! Tests run on threads that share the one switch, so no test switches a rule
//! off itself: `rule::plants` and `rule::copy` do, in a process of its own.

// A test file uses the part it needs.
#![allow(dead_code)]

use core::panic::AssertUnwindSafe;
use std::panic::catch_unwind;

use kernel::{Group, GroupOpts};
pub use rule::copy::arm;

pub mod ask;
pub mod bench;
pub mod draw;
pub mod fold;
pub mod golden;
pub mod notices;
pub mod peers;
pub mod writer;

/// A new group, once every rule is on.
pub fn group(o: &GroupOpts) -> Group {
    arm();
    Group::new(o)
}

/// The message a closure panicked with, or none if it returned.
pub fn panic_text(f: impl FnOnce()) -> Option<String> {
    let err = catch_unwind(AssertUnwindSafe(f)).err()?;
    if let Some(s) = err.downcast_ref::<String>() {
        return Some(s.clone());
    }
    Some(err.downcast_ref::<&str>().map_or_else(String::new, |s| (*s).to_string()))
}
