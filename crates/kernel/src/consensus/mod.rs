//! Node's Raft drive (spec/SHELL.md 2.6, as built at H4b): the only files
//! of the kernel that name the `raft` crate (1.2).
//!
//! So far `verbs.rs`: Raft's messages to and from SHAPES 7.4's verbs, and
//! the read of a member's verb under `links.7`'s bound.

// Node reads and writes the verbs from the next commit of step H4b on,
// when it drives its own copies; until then only the unit tests do.
#[allow(dead_code)]
pub(crate) mod verbs;
