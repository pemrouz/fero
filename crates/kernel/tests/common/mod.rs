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
//! off itself: `rule::plants` does, each rule in a process of its own.

use kernel::{Group, GroupOpts};

#[allow(dead_code)]
pub mod fold;
#[allow(dead_code)]
pub mod inside;

/// Switches every rule on, when the switch is built in: once for the
/// process, so a rule that `rule::plants` switches off later stays off.
pub fn arm() {
    #[cfg(feature = "switch")]
    {
        static ARMED: std::sync::Once = std::sync::Once::new();
        ARMED.call_once(rule::switch_all_on);
    }
}

/// A new group, once every rule is on.
pub fn group(o: &GroupOpts) -> Group {
    arm();
    Group::new(o)
}
