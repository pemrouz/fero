//! What the kernel's test files share. A test file takes it with
//! `mod common;`.
//!
//! Tests run on threads that share the one rule switch, so no test switches
//! a rule off itself: `rule::plants` and `rule::copy` do, in a process of its
//! own. There `group` switches the rule off before it makes the group, and a
//! test that reaches a marker with no group calls `arm` first.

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
pub mod saved;
pub mod saves;
pub mod writer;

/// Call 8's options for rows in groups, `{ rows: 'grouped' }`: what a test
/// whose row keys have two steps opens with.
pub const IN_GROUPS: &[u8] = b"\x08\x01\x04rows\x07\x07grouped";

/// What a test opens `name` with: rows in groups, but for `#sessions`, whose
/// rows are plain.
pub fn options_of(name: &str) -> &'static [u8] {
    if name.starts_with('#') {
        &[8, 0]
    } else {
        IN_GROUPS
    }
}

/// The same for a stream, `{ rows: false }`.
pub const NO_ROWS: &[u8] = b"\x08\x01\x04rows\x03";

/// The names `raft_door.rs` and `threads.rs` open, each founded in an
/// earlier life, so each opens at once (spec/HEAL.md 2.3, "Wired in Node
/// and `io`").
pub const KNOWN: &[kernel::Known<'static>] = &[
    kept("#sessions"),
    kept("orders"),
    kept("totals"),
    kept("items"),
    kept("carts"),
    kept("late"),
    kept("later"),
    kept("a"),
    kept("b"),
    kept("c"),
    kept("d"),
];

/// The id file of `name`, kept, its id the name's hash.
pub const fn kept(name: &'static str) -> kernel::Known<'static> {
    kernel::Known::kept(name, kernel::name_hash("shop", name))
}

/// A new group. In a copy run with a rule off, that rule goes off first.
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
