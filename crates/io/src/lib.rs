//! The shell: everything around the kernel that touches the world (files,
//! sockets, clocks, threads), so the kernel itself stays pure
//! ([spec/SHELL.md](../../spec/SHELL.md)).
//!
//! Built so far (SHELL 6). Step H1, the frame:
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
//! Step H2, the dir and its lease (SHELL 2.4, "As built at H2"):
//! - `lease`: the dir's lock, its takeover and the lease thread that
//!   touches it (`dir-lease.1` and `.3` to `.13`);
//! - `dir`: the open of a dir, this life's own files and the retired
//!   folders, each read only and never past its bound (`dir-lease.2`, `.14`
//!   to `.18`).
//!
//! Step H3, the journal (SHELL 2.3 and 2.5, "As built at H3"):
//! - `journal`: the journal thread, one stream a process, its rounds,
//!   flushes and marks (`journal.1`, `.2`, `.6`, `.7`, `.12`);
//! - `segment`: the segment maker, each segment made at full size before
//!   it is named (`journal.11`, `.18`);
//! - `boot`: boot's read of the retired folders, the rows handed to Node
//!   in tape kind 6's pieces (`journal.3`, `.4`, `.5`, `.8`, `.16`, `.17`);
//! - `reader`: the journal reader, which answers a reopen's restore.
//!
//! Step H5, the links (SHELL 2.7, "As built at H5"):
//! - `names`: the members' names off the `hosts` list, and who dials;
//! - `link`: one link's reads, cut into whole frames, its `HELLO` checked
//!   and each frame read into its parts (`links.2` to `.5`, `.7`);
//! - `links`: the link threads, their readiness loops, the one port, the
//!   dials, the writes and `Sent` (`links.6`).
//!
//! Step H6, the threads wired (SHELL 2.2, "As built at H6"):
//! - `kthread`: the kernel thread's loop over Node, its one park, the
//!   wake, the pauses and the counted block;
//! - `server`: one server's threads put together, its line calls and the
//!   stand-in main thread's turn;
//! - `load`: a client of one session over real sockets, for the tests,
//!   the hop and `bin/load.rs`;
//! - `reader` on a thread of its own, with read-backs and each segment's
//!   index; `port`'s `Bell`; the journal's bounded queue;
//! - `bin/bare.rs`, one server with a stand-in main thread, and
//!   `bin/load.rs`.
//!
//! Step H7, the recorder in the shell (SHELL 2.9, "As built at H7"):
//! - `tape`: the tape writer thread, its files, roll and window, what each
//!   life's Node was made with (`node-<E>`), and a dir read back as a
//!   trace;
//! - `kthread`'s hand-off to the writer and its catch of a kernel fault
//!   (`input-recorder.5`); `server`'s panic hook.
//!
//! Before H8, the hop's cuts (SHELL 2.8, "The hop's cuts, before H8"):
//! - `split`: where a line call's time goes, a test's switch of `bare`.
//!
//! Step H8, the addon (SHELL 2.8, "As built at H8"):
//! - `line`: the addon's safe half: one server for a Node process, its
//!   settings, each line call's input read into a call, and the take room
//!   kept for the process beside a read room; `room`'s asked length and
//!   kept memory; the wake a function (`kthread::Wake`).
//!
//! At H11, `tls-timing` (SHELL 2.11, "`tls-timing`: the picks"):
//! - `sock`: a link's socket, plain or, under the test feature
//!   `tls-timing` alone, wrapped in `rustls`.
//!
//! For PERF-09's look (SHELL 5.5, "PERF-09's look"):
//! - `meter`: where a server's time goes, counted on the kernel thread and
//!   the journal thread; a test's switch of `bare`.
//!
//! Steps HT4 and HT5, a kernel thread a group (SHELL 2.15):
//! - `hub`: every line call run by `kernel::hub`'s `Line` on the calling
//!   thread, over the kernel threads' line queues; what makes a group's
//!   thread; the halt the threads share, a fault in the hub's own call
//!   among them;
//! - `lapse`: a session's lapse across the threads, its two phases;
//! - `wake`: the main thread's one wake until a take;
//! - `port`'s `Lane`, a thread's line queue with its bell.
//!
//! Linux only (SHELL 0, pick 2): off Linux the crate is [`start`] and
//! [`Refused`] alone, and each binary refuses `no-server-here`.
//! `tests/rules.rs` is its wall.

#![forbid(unsafe_code)]

mod refuse;
pub mod start;

pub use refuse::Refused;

#[cfg(target_os = "linux")]
pub mod boot;
#[cfg(target_os = "linux")]
pub mod clock;
#[cfg(target_os = "linux")]
pub mod dir;
#[cfg(target_os = "linux")]
pub mod disk;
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
pub mod meter;
#[cfg(target_os = "linux")]
pub mod names;
#[cfg(target_os = "linux")]
pub mod port;
#[cfg(target_os = "linux")]
pub mod reader;
#[cfg(target_os = "linux")]
pub mod room;
#[cfg(target_os = "linux")]
pub mod segment;
#[cfg(target_os = "linux")]
pub mod server;
#[cfg(target_os = "linux")]
pub mod sock;
#[cfg(target_os = "linux")]
pub mod split;
#[cfg(target_os = "linux")]
pub mod tape;
#[cfg(target_os = "linux")]
pub mod timing;
#[cfg(target_os = "linux")]
pub mod wake;
