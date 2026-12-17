//! The shell: everything around the kernel that touches the world (files,
//! sockets, clocks, threads), so the kernel itself stays pure
//! ([spec/SHELL.md](../../spec/SHELL.md)).
//!
//! Built so far (SHELL 6, step H1, the frame):
//! - [`Refused`]: a named refusal of SHAPES 11.7, what a caller meets when
//!   the shell says no;
//! - [`start`]: the start's check, which refuses `no-server-here` off
//!   Linux (SHELL 2.14);
//! - `clock`: the one file that reads a clock or random bytes (SHELL 2.10);
//! - `disk`: the `Disk` seam every disk call goes through, and `RealDisk`,
//!   the product's one form of it (SHELL 2.4);
//! - `port`: the `Port` type, the kernel thread's two ends of a queue, with
//!   no call that waits (SHELL 2.1).
//!
//! Linux only (SHELL 0, pick 2): off Linux the crate is [`start`] and
//! [`Refused`] alone. `tests/rules.rs` is its wall.

#![forbid(unsafe_code)]

mod refuse;
pub mod start;

pub use refuse::Refused;

#[cfg(target_os = "linux")]
pub mod clock;
#[cfg(target_os = "linux")]
pub mod disk;
#[cfg(target_os = "linux")]
pub mod port;
