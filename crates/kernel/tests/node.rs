//! Node's rows (server/DESIGN.md 5.3), one input a row, with no world: a
//! Node of a cluster of three whose Raft facts a row hands in. Each table is
//! a file of `nodes/`: N-link and N-frame (`link`), N-route and N-refuse
//! (`route`), N-relay (`relay`), N-wake (`wake`), N-flow (`subs`), N-held
//! (`held`), N-own (`own`), N-call (`call`), N-fresh (`fresh`), and three
//! Nodes linked whose groups go quiet (`quiet`, spec/HEAL.md 2.9).
//!
//! Each of N1 to N11, N17 and N18 is switched off in a copy of this test
//! binary, which must fail (the kernel's DESIGN 5.4, gate 10); N1 and N5
//! also on an own-ask row.

extern crate alloc;

mod common;
mod nodes;
