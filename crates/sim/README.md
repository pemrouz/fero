# sim

The simulator: a library that runs fero's groups and servers with no real disk, network, clock or thread, on a schedule a seed fixes. The same seed gives the same run, byte for byte, in the native build and in the WASM one. It is test code and never ships. It holds no rule of the product: its model names a rule in a comment (`@rule <id>`), never with the marker. It has no binary. [sim-run](../sim-run/README.md) drives it natively, [wasm](../wasm/README.md) builds it for Node, where [world/](../../world/README.md) runs the TypeScript layers as steps of a seed, and `io`'s tests and its example `trace` replay real tapes through its loop.

An **executive** owns the seed's draws, the clock in ticks, the fake network, the crashes and the trace. A **world** is what each simulated server runs; it plugs in through `exec::World`. Three things test the kernel, each at its own height:

| Part | What runs | Reach for it when you change |
|---|---|---|
| The event tables | one `kernel::Group` alone, no Raft and no world: inputs in, the facts wanted after each, written by hand | one rule of a group, and to see its marker bite, in milliseconds |
| The runs beside a plain model (`beside.rs`) | two copies of one group, no Raft and no world. A seed draws each step, and a **plain model** of each copy, which decides the same things another way, must agree after it | anything inside one group: the judge, the streams, calls, gains, losses, drops, restarts, the apply, the take |
| The full-stack world | each server's real `kernel::Node`, with its groups, its Raft and `flow`, on one kernel thread or several; the network carries Node's own frames; app code and clients run outside the world | anything above one group: links, routing, relays, hand-offs, restores, the line, the tape and its replay |

## Files

| File | What it holds |
|---|---|
| **The executive** | |
| `exec.rs` | the tick's eight phases, the chaos, the `World` trait, and `Exec::step`, which stops at each step that runs outside Rust |
| `rng.rs`, `net.rs`, `trace.rs` | the seeded generator; late messages and cut links; the trace hash |
| `num.rs` | the one bridge between fixed-width numbers and `usize` |
| `words.rs` | the types both sides of a run speak: an ask, a change, a value, a row, an answer |
| **The runs beside the plain model** | |
| `beside.rs`, `beside/` | the four kinds of run and what they count; then the draws, one copy kept by both, and the run itself |
| `beside/kernel_copy.rs` | `KernelCopy`: the kernel's group, driven through its door |
| `beside/plain.rs`, `state.rs`, `record.rs`, `tree.rs`, `shapes.rs`, `codes.rs` | the plain model of one copy: what it judges, a log folded, a record, a value, and a codec of its own for SHAPES's bytes |
| **The event tables** | |
| `kernel_events.rs`, `kernel_events/` | their list, then a file for writes, takes, calls, steps, `retry` and marks, and what they share |
| **The full-stack world** | |
| `full.rs` | the world: servers, lives, links, Node's inputs, the configurations |
| `full_threads.rs`, `full_ahead.rs` | a server of several kernel threads: which thread a group runs on, the routing of frames, the hand-offs, the wake; each thread's take made ahead |
| `full_disk.rs`, `full_journal.rs` | the disk under Node's Raft, with late flushes and what a crash loses, and on `short` (spec/HEAL.md 5.1) its spans run short, the free space posted to each kernel thread as `io` posts it, and the `disk-full` monitor; the journal in SHAPES's bytes, and the fault seed's bad row |
| `full_client.rs` | the Rust driver and its scripted clients, the stand-ins for `world/run.ts` and the TypeScript client, and the seed line's hash; on `pace` its reader's window, frees, stop and fold |
| `full_credit.rs` | a client link's credit as `io`'s link thread keeps it, a sub's own `CREDIT` passed on (spec/LOG.md pick 8), with forms 13 and 14 ([SURFACE](../../spec/SURFACE.md) 5.19); on `pace` a socket that holds back what its client has not read (`slow`), the storm that cuts every client's links, and the reader's draws; the monitors `credit` and `skip` |
| `full_monitor.rs`, `full_raft.rs`, `full_lapse.rs` | the monitors; Raft's own among them; the one for writes of a session after its lapse |
| `full_machines.rs` | machines as a set that changes (spec/HEAL.md 5.1): the late starts, kills and wiped dirs a seed plans, the name each machine runs under and the disk id its dir is made with, `grow`, `heal`, `wipe` and `quiet` (`base` with `ping.ms` 2, so Node runs quiet copies), the two forms a Node is given its hosts in (the world's, and `io`'s, [HEAL](../../spec/HEAL.md) 2.1), and the `new-peer` monitor |
| `full_voters.rs` | the config monitors (spec/HEAL.md 5.1), read from each copy's config as its Node applied it: `voters`, `one-change`, `promote-now` and `durable`'s voters |
| `full_directory.rs` | the soft directory in the world (spec/HEAL.md 5.1): the host, run by the `directory` crate, on the machine whose take-over try binds first; each server's link there and its `extra`; `directory`'s stale entries at `s9`, whose checks are refused; `directory` and `dirhost`, and the `directory` monitor's clause (3) |
| `full_found.rs` | the store in the world (spec/HEAL.md 2.3, 5.1): one folder, each machine's id files, which a crash keeps and a wipe loses; the `one-id` monitor |
| `full_fresh.rs` | the `fresh` monitor: a fresh point and a client's fresh read hold all that was committed as they were asked ([DISK](../../spec/DISK.md) 5.1, clause (3)) |
| `full_feed.rs` | the log a kernel thread's Node feeds on, as `io`'s kernel thread reads it for `flow`'s log readers (spec/LOG.md pick 5): a top part or the entries from an index, in pieces of at most 1 MiB, asked only while `flow` takes the feed's log |
| `full_far.rs` | `far` ([DISK](../../spec/DISK.md) 5.2): servers each on a disk of its own that save their groups, and the world's stand-in for `io`'s sending of saved rows to a copy far behind |
| `full_root.rs` | a root several servers share ([DISK](../../spec/DISK.md) 5.1): `shared-root` and `root-gone`, the world's stand-in for `io`'s takes, looks and let go, its faults, and the `root` monitor |
| `full_trace.rs` | `tape-read`: a server's tapes and journal read whole and strictly, a log reader over a link known by the `SUB`s of the frames its thread took |
| `replay.rs`, `replay_hub.rs` | a thread's tape fed to a fresh Node and its effects compared; the line's calls run again over several threads' replays |

## Run it

    cargo test --release -p sim
    cargo run -q --release -p sim-run -- full base 1 10        # the full-stack world, Rust clients
    cargo run -q --release -p sim-run -- beside steps 1 100    # the runs beside the plain model
    cargo run -q --release -p sim-run -- kernel-events         # the event tables
    node world/run.ts --config base --seeds 1..10              # the full-stack world, the product's TypeScript

The last one needs `data` linked and Go ([world/README.md](../../world/README.md)). A red seed's line names it; the same command with its number runs it again.

**A change that moves a draw or a trace byte moves every seed's line.** Seed 1's full-stack lines are pinned in `tests/full_world.rs` and `tests/full_threads.rs`, and [world/sweep/](../../world/sweep) keeps the lines of the TypeScript runs (`node world/sweep.ts --kept` compares). A run beside the plain model prints a hash of all it did: compare a block of seeds with the build before. Move lines only on purpose, and say in the commit which moved and why.

The feature `trap-width` hashes a machine-sized length into the trace, so that `sh crates/wasm/compare.sh trap` can show its compare sees such a mistake. It is on nowhere else.

## Tests

Unit tests sit beside the code they test: the order of the executive's steps, the event tables with every rule on, [spec/SHELL.md](../../spec/SHELL.md) 2.15's rows for several threads (`full_threads/tests.rs`), `tape-read` on each kind of damage, and the replays. The rest, under `tests/`:

| Test | What it holds |
|---|---|
| `full_world.rs`, `full_threads.rs` | `base` and `solo` seeds green on one thread and on a thread a group, a seed the same twice, the chaos and the hand-offs reached, seed 1's lines |
| `full_plants.rs` | each rule `base` and `pace` can plant, switched off in turn, is caught by the monitor its row names |
| `full_short.rs` | `short`'s seeds 1 to 20 green under both settings, with writes refused `disk-full` among them |
| `full_pace.rs` | `pace`'s seeds 1 to 30 green under three settings, with frames held and cut, sockets full, the storm, forms 13 and 14, and skips; `skip` and `credit` red on their plants |
| `full_far.rs` | `far`'s seeds 1 to 20 green under both settings, each case reached; each plant red by name |
| `full_root.rs` | `shared-root`'s seeds 1 to 40 green under both settings, each case reached; each plant red by name; `root-gone` red at its end for a table whose folder went, or for the driver's clients where `data/` went whole, and by no other monitor |
| `kernel_beside/` | seeded steps given to the kernel and to a plain model of each copy: judgements, answers, rows, log ends and batches alike, through gains, losses, drops, cuts and restarts, and between a seal and its append; what a take tells, and each row as a read then shows it. `switches.rs` holds which of the kernel's rules, switched off, turn the runs red |
| `plain_shapes.rs`, `step_readers.rs`, `slot.rs` | the plain codec against `wire`'s golden files; it and `wire` take and refuse the same questions of a step; `sim`'s slot is SHAPES's |
| `rules.rs` | the walls below |

No test switches a rule off on a thread that other tests share: the switch is one for the whole process. `full_plants.rs` and `full_root.rs` are each one test, alone in its binary, and `kernel_beside` runs each rule switched off in a copy of its own binary.

## Walls

`tests/rules.rs` reads the source and the manifest, and its head says how it reads them and what a scan of words cannot see.

- `no_std` with `alloc`, no `unsafe`, no float, no hashed container, and no `usize` or `isize` outside `num.rs`: the WASM build is 32-bit, the native one 64-bit. `crates/wasm/compare.sh` is the backstop.
- It depends on `raft`, `kernel` (features `switch` and `tally`), `wire` and `rule` (`switch`) alone, and its tests on `rule` (`plants`) and `scan`. No build or target dependency, no build script.
- Only the files in `DRIVES_THE_KERNEL` name `kernel` or `wire`: `beside/kernel_copy.rs`, the event tables, the `full*` files and the `replay*` files. Of the tests, two name `wire` and none names `kernel`.
- The plain model and its codec share no code with the kernel's side. Two programs that agree must have got there by different roads.
- No macro is written and no file is included, since either would hide code from the scan.

`node tools/kernel-switch.mjs` holds that the rule switch `sim` turns on never reaches the kernel's own build.

## Why it is so

- The full-stack world, its outside steps, monitors and plants: [server/DESIGN.md](../../server/DESIGN.md) 2.1, 4.2, 5.2. Its disk and Raft: [spec/SHELL.md](../../spec/SHELL.md) 5.1. Its threads: SHELL 2.15.
- The tape, its strict read and the replays: [spec/RECORDER.md](../../spec/RECORDER.md) 2.7 to 2.10 and 5.1.
- The runs beside the plain model, the event tables, the kernel's gates, and why the kernel builds no table of running calls: [crates/kernel/DESIGN.md](../kernel/DESIGN.md) 2.5, 3.4, 4 and 5. The study behind the kernel's shape: [models/leader-path](../../models/leader-path/README.md).
