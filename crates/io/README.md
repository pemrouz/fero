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
| `src/disk.rs` | H1 | the `Disk` seam every disk call goes through, `/proc` reads among them, and `RealDisk`, the product's one form; `reserve` is `fallocate` through `nix` (SHELL 2.3, 2.4) |
| `src/port.rs` | H1 | the `Port` type: `PortOut`, the kernel thread's end of a queue out, with `try_send`, its outbox in order and weighed against a cap, and an unpark after each send; `PortIn`, its end of a queue in, with `try_recv` (SHELL 2.1) |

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
- `node tools/crates-gate.mjs` must end `ok crates-gate`, and its
  `--selftest` must end ok (SHELL 5.4, gate 4).
- `cargo check -p io --target wasm32-unknown-unknown`, the build off Linux.
