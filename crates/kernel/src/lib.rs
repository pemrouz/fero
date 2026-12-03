//! The kernel of one group on one copy: the row store, the judge and the
//! apply.
//!
//! A **group** is one Raft group's share of a resource. On each copy the
//! kernel judges the asks that reach the group's leader, writes the taken
//! ones as records into batches, and applies committed batches to the rows.
//! Raft itself is driven from outside: the kernel takes Raft's facts (an
//! index, a term, a commit) as plain numbers and the log's entries as bytes.
//!
//! What will live here, one file at a time: the door (`Group::step`, the
//! one way in that changes a group) and its read views; the resource's list
//! of chunks of places, the places, the key index and long rows; the fold
//! and the apply; the log end's facts, the overlay of keys with no place
//! yet, the streams, the slot sequences and writer time; the judge; the open
//! batch and the tail of records not yet applied; a gain, a loss, a drop
//! and a cut of leadership; the take and its reads; and, last, calls and
//! their stream. Bytes come from the `wire` crate. Each rule's code is
//! wrapped in a `rule!` marker with the rule's id.
//!
//! It is empty today.
//!
//! Rules this crate keeps: no `std`, no `unsafe`, no I/O; it depends on
//! `wire` and `rule` only; no hashed containers, no floats, and no `usize`
//! or `isize` in any file: a slice position comes from `wire`'s number
//! bridge, so the kernel names no machine-sized type. No file names the
//! simulator, Raft, a clock, a random source, a build-time setting or a file
//! read while building, and no `#[path]` or `cfg` on the target picks its
//! code: the kernel reads only its inputs, so that a seed replays it byte
//! for byte, native and as WASM. A scan cannot see a `usize` the compiler
//! infers, so this is likely, not certain (DESIGN.md, risk 10).
//! `tests/rules.rs` reads the source and fails if a rule is broken.

#![no_std]

extern crate alloc;

/// True when the kernel is built with its `switch` feature: a test build in
/// which one rule marker can be switched off. A build that ships has it
/// false.
pub const SWITCHED: bool = cfg!(feature = "switch");
