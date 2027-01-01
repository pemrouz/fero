//! The shell: everything around the kernel that touches the world (files,
//! sockets, clocks, threads), so the kernel itself stays pure
//! ([spec/SHELL.md](../../spec/SHELL.md)).
//!
//! [README.md](../README.md) lists each file and what it holds; each file's
//! head says how it works.
//!
//! Linux only (SHELL 1.1): off Linux the crate is [`start`] and
//! [`Refused`] alone, and each binary refuses `no-server-here`.
//! `tests/rules.rs` is its wall.

#![forbid(unsafe_code)]

mod refuse;
pub mod start;

pub use refuse::Refused;

#[cfg(target_os = "linux")]
pub mod clock;
#[cfg(target_os = "linux")]
pub mod dials;
#[cfg(target_os = "linux")]
pub mod dir;
#[cfg(target_os = "linux")]
pub mod dirhost;
#[cfg(target_os = "linux")]
pub mod disk;
#[cfg(target_os = "linux")]
mod follow;
#[cfg(target_os = "linux")]
mod gone;
#[cfg(target_os = "linux")]
pub mod hold;
#[cfg(target_os = "linux")]
pub mod hosts;
#[cfg(target_os = "linux")]
pub mod hub;
#[cfg(target_os = "linux")]
pub mod journal;
#[cfg(target_os = "linux")]
pub mod kthread;
#[cfg(target_os = "linux")]
pub mod lapse;
#[cfg(target_os = "linux")]
pub mod lease;
#[cfg(target_os = "linux")]
pub mod line;
#[cfg(target_os = "linux")]
pub mod link;
#[cfg(target_os = "linux")]
pub mod links;
#[cfg(target_os = "linux")]
pub mod load;
#[cfg(target_os = "linux")]
pub mod look;
#[cfg(target_os = "linux")]
pub mod meter;
#[cfg(target_os = "linux")]
pub mod names;
#[cfg(target_os = "linux")]
pub mod naps;
#[cfg(target_os = "linux")]
pub mod offsets;
#[cfg(target_os = "linux")]
pub mod parts;
#[cfg(target_os = "linux")]
pub mod port;
#[cfg(target_os = "linux")]
mod ranges;
#[cfg(target_os = "linux")]
pub mod read;
#[cfg(target_os = "linux")]
pub mod reader;
#[cfg(target_os = "linux")]
pub mod room;
#[cfg(target_os = "linux")]
pub mod root;
#[cfg(target_os = "linux")]
pub mod saver;
#[cfg(target_os = "linux")]
pub mod saves;
#[cfg(target_os = "linux")]
pub mod seen;
#[cfg(target_os = "linux")]
pub mod segment;
#[cfg(target_os = "linux")]
pub mod server;
#[cfg(target_os = "linux")]
pub mod share;
#[cfg(target_os = "linux")]
pub mod sock;
#[cfg(target_os = "linux")]
pub mod steps;
#[cfg(target_os = "linux")]
mod stood;
#[cfg(target_os = "linux")]
pub mod store;
#[cfg(target_os = "linux")]
pub mod tables;
#[cfg(target_os = "linux")]
pub mod tape;
#[cfg(target_os = "linux")]
pub mod timing;
#[cfg(target_os = "linux")]
pub mod wake;
#[cfg(target_os = "linux")]
pub mod ws;
