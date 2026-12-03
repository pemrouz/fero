//! The bytes of SHAPES (`spec/SHAPES.md`), and nothing else.
//!
//! This crate writes and reads the byte forms the page fixes: numbers and
//! text (SHAPES 1), a partition's slot (2), a version (3.1, 3.2), a value
//! (4), a change, a record and a batch (5.1 to 5.3) with its checksum, and
//! the parts of an ask the judge reads (7.5). It also holds the edit laws on
//! value bytes: setting or removing a field inside a value.
//!
//! It holds no state, makes no decision and knows no rule: the kernel decides
//! and calls this crate for bytes. So the rule markers live in the kernel,
//! and this crate needs no dependency at all.
//!
//! It is empty today. The forms come in the order of the kernel's design
//! (`crates/kernel/DESIGN.md`, section 6, stage A): numbers, text, the
//! checksum, the version and the slot first; then values and the edits; then
//! changes, records, batches and the ask's parts.
//!
//! Rules this crate keeps: no `std`, no `unsafe`, no dependency, no hashed
//! containers, no floats, no build-time setting or file read while building,
//! no `#[path]`, no code picked by the target, and no `usize` or `isize`
//! outside `num.rs`, the one bridge to slice positions. The WASM build is
//! 32-bit and the native build is 64-bit; both must give the same bytes. `tests/rules.rs` reads the source and fails if a
//! rule is broken.

#![no_std]

extern crate alloc;
