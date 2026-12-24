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
//!   seed's steps), [`lead`] (the types both sides of a run speak),
//!   [`lead_plain`] (the plain model, which shares no code with the kernel),
//!   [`lead_plain_shapes`] (its own codec for SHAPES's bytes, which shares
//!   none with `wire`) and [`lead_kernel`] (the kernel's group, driven
//!   through its door).
//! - the kernel's event tables, which drive one group alone:
//!   [`kernel_events`].
//! - the full-stack world (server/DESIGN.md 2.1): [`full`] (the world: each
//!   server's Node with its groups and `flow`, the network of links that
//!   carries Node's frames, the configurations), [`full_disk`] (the disk
//!   under Node's Raft), [`full_journal`] (the journal's stand-in, in
//!   SHAPES's bytes), [`full_monitor`] (its monitors, with [`full_raft`],
//!   Raft's own, and [`full_lapse`], `after-lapse`'s Node half),
//!   [`full_machines`] (machines that start late, die for good or come back
//!   wiped, and the monitors that read them), [`full_threads`] (a server of several
//!   kernel threads), [`full_trace`] (`tape-read`, the check of a seed's
//!   tapes and journals) and [`full_client`] (the Rust driver and the
//!   scripted client, the stand-ins for `world/run.ts` and the TypeScript
//!   client). Its starts, turns and clients run outside ([`exec::Outside`]).
//!
//! `lead_kernel`, `kernel_events`, `replay*` and the `full*` files are the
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
pub mod full_client;
pub mod full_disk;
pub mod full_journal;
pub mod full_lapse;
pub mod full_machines;
pub mod full_monitor;
pub mod full_raft;
pub mod full_threads;
pub mod full_trace;
pub mod kernel_events;
pub mod lead;
pub mod lead_kernel;
pub mod lead_plain;
pub mod lead_plain_shapes;
pub mod net;
pub mod num;
pub mod replay;
pub mod replay_hub;
pub mod rng;
pub mod trace;
