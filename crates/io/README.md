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
| `src/dir.rs` | H3 | `Files`, a life's folder for another thread: it makes, renames, flushes, lists and opens only names of its epoch (`dir-lease.14`'s marker, moved here from `Life::create`); `Retired::flush`, a flush through a read-only handle (SHELL 2.5, "As built at H3") |
| `src/lease.rs` | H3 | `Look`, a look at `lock` for another thread: whether it still names this process's file, by one `stat` call |
| `src/disk.rs` | H3 | `write_at`, one positioned write that may be short |
| `src/journal.rs` | H3 | the journal thread, one stream a process: Node's rows a buffer a step, in rounds of one positioned write each, a short write written again (`journal.6`), in buffer order (`.1`), a cut row before the entries it cuts for (`.7`), the cut row's last offset kept worked out from the batches; after a round with a row asking a flush, one `sync_data`, the look at the lock, and the durable mark, the last chain number written before the flush began (`.2`); a failed write or flush condemns the dir and posts no mark (`.12`); a buffer with no rows asking a flush flushes what came before it; the dials checked before any disk call (SHELL 2.3, 2.5) |
| `src/segment.rs` | H3 | the segment maker: one spare kept, made at full size by `fallocate` and flushed with its folder (`.18`, `.11`), named `journal-<E>-<N>` only once its head is on disk, the folder flushed after the rename at a site of its own; a full disk shows only there, as `disk-full` (71); at a clean stop the spare is removed and the folder flushed |
| `src/boot.rs` | H3 | boot: the refusals (a condemned dir, another dir's file, a version it cannot read, `.17`), every segment by epoch and name, a folder ended at the next folder's first chain number and a segment at the next one's name (`.4`), the newest read to where its chain stops (`.3`), a torn end cut (`.5`), but a bad row with a whole row of a later chain number after it, found by a look past it in reach of the least row, tainted (`.16`), each batch under its own checksum, the group check through cut rows (`.8`), every group after a bad row tainted (`.16`), each segment read flushed, and the rows handed back as tape kind 6's pieces |
| `src/reader.rs` | H3 | the journal reader: a reopen's restore (`NodeOut.restores`) answered with every row up to its last chain number, read as boot reads, each batch checked, in pieces |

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
- Since H3, `cargo test --release -p io` also runs the journal table,
  `tests/journal.rs`, and the boot table, `tests/boot.rs` (SHELL 5.3: 18
  and 11 rows in `tests/common/jrows.rs`, each a machine of `FaultDisk`
  processes, its lives sharing what was flushed, in `tests/common/jr.rs`,
  with a failed flush, a short write, a disk with so much room and a power
  cut across lives that stops every process of the machine and may keep a
  torn prefix or leave a zeroed hole of what was not flushed); the
  power-cut sweep, `power_cut_at_every_call`, a heavy row of the journal
  table that cuts the power before and after each disk call of one
  scenario (about 680 runs, about 13 s on the cloud box,
  `IO_SWEEP_SHOW=1` prints its counts); the bite with each `journal.*` id,
  the sweep only for the ids that name it; `tests/restore.rs`,
  an `Inside` Node over the journal thread whose reopen's restore the
  journal reader answers; and `tests/crash.rs`, a child process writing the
  journal on the real disk, killed by `SIGKILL` at a drawn mark, then
  booted, 20 seeds. `tests/flush_time.rs` is the timed reading of a small
  flush beside a segment being made, ignored in the suite: run it alone
  under the box's timing lock with `-- --ignored --nocapture`; its numbers
  are provisional (V5-41).
- `node tools/crates-gate.mjs` must end `ok crates-gate`, and its
  `--selftest` must end ok (SHELL 5.4, gate 4).
- `cargo check -p io --target wasm32-unknown-unknown`, the build off Linux.
