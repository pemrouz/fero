//! The simulation executive.
//!
//! A run is a function of its seed. The executive owns the seeded generator,
//! the clock in logical ticks, the fake network, the crashes and the trace.
//! A **world** is what each simulated server runs; it plugs in through the
//! [`exec::World`] trait.
//!
//! Four parts, kept apart:
//! - the executive: [`rng`], [`trace`], [`net`], [`exec`]. It knows nothing
//!   about Raft.
//! - the runs beside a plain model: [`beside`] (two copies of one group, a
//!   seed's steps, the kernel's group driven through its door, and the plain
//!   model, which shares no code with the kernel) and [`words`] (the types
//!   both sides of a run speak).
//! - the kernel's event tables, which drive one group alone:
//!   [`kernel_events`].
//! - the full-stack world (server/DESIGN.md 2.1): [`full`] (the world: each
//!   server's Node with its groups and `flow`, the network of links that
//!   carries Node's frames, the configurations), [`full_disk`] (the disk
//!   under Node's Raft, and on `short` its free space and `disk-full`),
//!   [`full_journal`] (the journal's stand-in, in SHAPES's bytes),
//!   [`full_monitor`] (its monitors, with [`full_raft`], Raft's own, and
//!   [`full_lapse`], `after-lapse`'s Node half), [`full_directory`] (the
//!   directory host and each server's link there), [`full_machines`]
//!   (machines that start late, die for good or come back wiped, and the
//!   monitors that read them), [`full_root`] (a root shared by several
//!   servers), [`full_threads`] (a server of several kernel
//!   threads), [`full_credit`] (a client link's credit and socket, and
//!   `pace`), [`full_trace`] (`tape-read`, the check of a seed's tapes and
//!   journals) and [`full_client`] (the Rust driver and the scripted client,
//!   the stand-ins for `world/run.ts` and the TypeScript client). Its
//!   starts, turns and clients run outside ([`exec::Outside`]).
//!
//! `beside::kernel_copy`, `kernel_events`, `replay*` and the `full*` files are the
//! only ones that name the `kernel` and `wire` crates.
//!
//! Rules this crate keeps: no `std`, no `unsafe`, no outside crates, no hashed
//! containers, no floats, and no machine-sized integer outside [`num`]. The
//! WASM build is 32-bit and the native build is 64-bit; both must give the
//! same bytes.

#![no_std]

extern crate alloc;

pub mod beside;
pub mod exec;
pub mod full;
pub mod full_ahead;
pub mod full_client;
pub mod full_credit;
pub mod full_directory;
pub mod full_disk;
pub mod full_far;
pub mod full_feed;
pub mod full_follow;
pub mod full_found;
pub mod full_fresh;
pub mod full_journal;
pub mod full_lapse;
pub mod full_machines;
pub mod full_monitor;
pub mod full_raft;
pub mod full_root;
pub mod full_saves;
pub mod full_share;
pub mod full_threads;
pub mod full_trace;
pub mod full_voters;
pub mod kernel_events;
pub mod net;
pub mod num;
pub mod replay;
pub mod replay_hub;
pub mod rng;
pub mod trace;
pub mod words;
