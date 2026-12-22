//! The simulation executive.
//!
//! A run is a function of its seed. The executive owns the seeded generator,
//! the clock in logical ticks, the fake network, the crashes and the trace.
//! A **world** is what each simulated server runs; it plugs in through the
//! [`exec::World`] trait.
//!
//! Five parts, kept apart:
//! - the executive: [`rng`], [`trace`], [`net`], [`exec`]. It knows nothing
//!   about Raft.
//! - the probe P2 world: [`payload`], [`p2`]. Three servers, two Raft groups,
//!   each replica the ported `raft::RawNode`. The real kernel replaces it in
//!   slice 1.
//! - the leader-path world of the model study `models/leader-path`: [`lead`]
//!   (the world, the trait a copy's path plugs into), [`lead_path`] (the
//!   model's path), [`lead_plain`] (the plain model, which shares no code
//!   with the path), [`lead_plain_shapes`] (the plain model's own codec for
//!   SHAPES's bytes, which shares no code with `wire`), [`lead_monitor`]
//!   (the monitors), [`lead_client`] (clients, and each server's own
//!   session), [`lead_script`] (the scripted scenarios). Three servers, two
//!   groups and three clients on the fake network.
//! - the kernel's side: [`lead_kernel`] (the kernel's path, which runs the
//!   `kernel` crate in the world in place of the model's path) and
//!   [`kernel_events`] (the kernel's event tables, which drive it alone).
//! - the full-stack world (server/DESIGN.md 2.1, S4): [`full`] (the world:
//!   each server's Node with its groups and `flow`, the network of links
//!   that carries Node's frames, the configurations), [`full_disk`] (its
//!   disk, under Node's Raft since H4c), [`full_journal`] (the stand-in
//!   journal, in SHAPES's bytes since R4), [`full_monitor`] (its monitors,
//!   with [`full_lapse`], `after-lapse`'s Node half), [`full_threads`] (a
//!   server of several kernel threads, since HT3), [`full_trace`]
//!   (`tape-read`, the check of a seed's tapes and journals, since R4) and
//!   [`full_client`] (the Rust driver and the scripted client, the
//!   stand-ins for `world/run.ts` and the TypeScript client). Its starts,
//!   turns and clients run outside ([`exec::Outside`]).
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

pub mod exec;
pub mod full;
pub mod full_client;
pub mod full_disk;
pub mod full_journal;
pub mod full_lapse;
pub mod full_monitor;
pub mod full_threads;
pub mod full_trace;
pub mod kernel_events;
pub mod lead;
pub mod lead_client;
pub mod lead_kernel;
pub mod lead_monitor;
pub mod lead_path;
pub mod lead_plain;
pub mod lead_plain_shapes;
pub mod lead_script;
pub mod net;
pub mod num;
pub mod p2;
pub mod payload;
pub mod replay;
pub mod replay_hub;
pub mod rng;
pub mod trace;
