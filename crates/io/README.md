# io

The shell: everything around the kernel that touches the world (files,
sockets, clocks and threads), so the kernel itself stays pure and the same
kernel code runs in the simulator and in a real process. Its design is
[spec/SHELL.md](../../spec/SHELL.md); it is built step by step by that
page's section 6.

It runs on the standard library, on Linux only, and has no `unsafe` of its
own (`#![forbid(unsafe_code)]`). The outside crates it takes hold their own
`unsafe` and are each on the allow-list, [spec/crates.json](../../spec/crates.json),
at a pinned version with an allowed licence (V5-58). Off Linux the crate is
its start check alone, which refuses to start a server with
`no-server-here` (126).

## Built so far

| File | Step | Holds |
|---|---|---|
| `src/refuse.rs` | H1 | `Refused`: a name of SHAPES 11.7, its code and a plain sentence |
| `src/start.rs` | H1 | the start's check: Linux only, else `no-server-here` (SHELL 2.14) |
| `src/clock.rs` | H1 | the one file that reads a clock or random bytes: the steady clock and the wall clock as numbers, 16 random bytes, a file's time to and from a number (SHELL 2.10) |
| `src/disk.rs` | H1 | the `Disk` seam every disk call goes through, `/proc` reads among them, and `RealDisk`, the product's one form; `reserve` is `fallocate` through `nix`; since H2's review, `hold` (a `flock` with no wait, kept for the open file) and `file_id`, a file's device and inode (SHELL 2.3, 2.4) |
| `src/port.rs` | H1 | the `Port` type: `PortOut`, the kernel thread's end of a queue out, with `try_send`, its outbox in order and weighed against a cap, and an unpark after each send; `PortIn`, its end of a queue in, with `try_recv` (SHELL 2.1) |
| `src/lease.rs` | H2 | the dir's lock: the record, one line written whole to a side file and hard-linked onto `lock`; judging a holder (another machine's never taken; in this boot and pid namespace by its pid and start time, a zombie dead; else by its lease alone), the watch for the rest of a lease before stale (a holder judged by its lease at least two touches and a poll), the takeover under its marker, held by `flock` from before its link until it is gone, with a second look, a stale marker moved only under a hold on the very file judged, by a rename and a look, the epoch one past every name; the dials checked before any disk call; the lease thread, which touches its own record through its handle and stops the process with `dir-held` (122) on a foreign one or none, and which, if it cannot start, lets the lock go; a release that removes `lock` only under the marker and only if it names its own file (`dir-lease.1`, `.3` to `.13`; SHELL 2.4, with "H2's review fixes") |
| `src/dir.rs` | H2 | the open of a dir: the lock first (`.2`), the live folder renamed to `retired-<k>` (`.15`), the member id, the bound, `boot-<E>` written and flushed before any retired folder is handed out (`.16`); `Life`, which makes only names of its epoch (`.14`) and rolls a file by a new file and an unlink (`.18`); `Retired`, a folder read only, opening only names of its epoch, and never read past the sizes the open took once right after its renames, nor past its bound, shared in chain order over those sizes (`.17`) (SHELL 2.4, 2.5) |

## Its gates

- `cargo test --release -p io`: the unit tests and `tests/rules.rs`, the
  wall (SHELL 5.4, gate 3): no `unsafe`; only `clock.rs` names a clock or a
  random source; no file waits inside a channel's receive; the kernel
  thread's files (`src/kthread.rs`, `src/kthread/`, from H6) name no lock,
  no sleep, no wait and no channel type, so they reach their queues only
  through `Port`; no `#[path]` or `include!`; every module but `refuse` and
  `start` Linux only; the dependencies exactly those listed, each outside
  crate in the Linux table alone. Its `the_checks_can_fail` plants each
  break.
- `cargo test --release -p io` also runs the lease table, `tests/lease.rs`
  (SHELL 5.3: 52 rows in `tests/common/rows.rs`, each a dir on a real
  temporary folder and one or more processes, each a `FaultDisk` with a
  planted identity, a log of calls, pauses, crashes, a clock step and a
  power cut that loses what was not flushed, in `tests/common/fault.rs`);
  the bite, `tests/plants.rs` (SHELL 5.4, gate 2: each `dir-lease.*` id
  switched off in turn turns its named rows red, `.7` at H6;
  `IO_PLANTS_SHOW=1` prints each id's red rows); and `tests/procs.rs`,
  real processes on the real `/proc`: a child holding the dir until it is
  killed, a zombie child, two children racing for one stale lock, six
  children racing for a stale lock and a stale marker, never two holding
  at once.
- `node tools/crates-gate.mjs` must end `ok crates-gate`, and its
  `--selftest` must end ok (SHELL 5.4, gate 4).
- `cargo check -p io --target wasm32-unknown-unknown`, the build off Linux.
