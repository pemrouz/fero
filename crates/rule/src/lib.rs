// Licensed under the Apache License, Version 2.0.

//! The rule marker.
//!
//! A **rule** is one record of the ledger (`spec/ledger.json`). The code that
//! holds a rule is wrapped in `rule!` with the rule's id, so a scan can list
//! where each rule lives and a test run can switch one rule off.
//!
//! Two forms:
//!
//! ```ignore
//! // A block that returns nothing. Switched off, the block does not run.
//! rule!("raft-term-vote.5", {
//!     self.vote = self.id;
//! });
//!
//! // An expression with a value. Switched off, the `off` expression is the
//! // value and the first expression is not run.
//! if rule!("raft-log.5", !self.match_term(prev), off = false) {
//!     return None;
//! }
//! let commit = rule!("raft-commit.7", min(matched, committed), off = committed);
//! ```
//!
//! So "switched off" always means the same thing: the marked code is not run,
//! and the stated `off` value stands in for it. A block has no value, so its
//! `off` is nothing. A guard's `off` is the answer that lets everything through.
//! A value's `off` is the plain value the rule was shaping.
//!
//! **Cost.** Without the `switch` feature the macro IS its first expression:
//! the id and the `off` expression are dropped while the macro expands, before
//! the compiler sees them. With `switch` each marker is one load and one
//! compare of a 64-bit number.
//!
//! **Switching.** The id is hashed while compiling (FNV-1a, 64 bits). One
//! atomic holds the hash of the rule that is off; 0 means none.
//! `rule::switch_off("id")` sets it, and nothing else does: no marker reads
//! the shell's environment.
//!
//! `tools/rule-scan.mjs` checks that no two ledger ids share a hash.

#![cfg_attr(not(feature = "plants"), no_std)]

#[cfg(feature = "plants")]
pub mod copy;
#[cfg(feature = "plants")]
pub mod plants;

/// FNV-1a over the id's bytes, 64 bits. Runs while compiling.
#[must_use]
pub const fn hash(id: &str) -> u64 {
    let b = id.as_bytes();
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut i = 0;
    while i < b.len() {
        h ^= b[i] as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
        i += 1;
    }
    // 0 means "no rule is off".
    if h == 0 {
        1
    } else {
        h
    }
}

#[cfg(feature = "switch")]
mod switch {
    use core::sync::atomic::{AtomicU64, Ordering};

    /// The hash of the rule that is off. 0: none, which no id hashes to.
    static OFF: AtomicU64 = AtomicU64::new(0);

    /// Switches one rule off, by id. It stays off until `switch_all_on`.
    pub fn switch_off(id: &str) {
        OFF.store(super::hash(id), Ordering::Relaxed);
    }

    /// Switches every rule back on.
    pub fn switch_all_on() {
        OFF.store(0, Ordering::Relaxed);
    }

    /// True when the rule with this hash should run. The macro calls it.
    #[doc(hidden)]
    #[inline]
    #[must_use]
    pub fn on(h: u64) -> bool {
        OFF.load(Ordering::Relaxed) != h
    }
}

#[cfg(feature = "switch")]
pub use switch::{on, switch_all_on, switch_off};

/// Wraps the code that holds one ledger rule. See the crate's page.
#[cfg(not(feature = "switch"))]
#[macro_export]
macro_rules! rule {
    ($id:literal, $body:block) => {
        $body
    };
    ($id:literal, $body:expr, off = $off:expr) => {
        $body
    };
}

/// Wraps the code that holds one ledger rule. See the crate's page.
#[cfg(feature = "switch")]
#[macro_export]
macro_rules! rule {
    ($id:literal, $body:block) => {{
        const RULE_HASH: u64 = $crate::hash($id);
        if $crate::on(RULE_HASH) $body
    }};
    ($id:literal, $body:expr, off = $off:expr) => {{
        const RULE_HASH: u64 = $crate::hash($id);
        if $crate::on(RULE_HASH) {
            $body
        } else {
            $off
        }
    }};
}
