# sim-run

The native runner of the simulator: seeds in, a line a seed out. It is a command line tool over [sim](../sim/README.md), kept a crate of its own so that `sim` stays free of `std`. It needs no Node and runs no TypeScript, so it is the fast loop for a rule of the kernel. It decides nothing about a seed: the worlds, the monitors, the planted mistakes and the event tables are `sim`'s. This crate picks which to run, catches a red seed's panic and prints it on one line, and sums what many runs saw. It never ships.

## Files

| File | What it holds |
|---|---|
| `src/main.rs` | the list of modes with their arguments, and the flags several of them take |
| `src/args.rs` | how those flags are read, which path a run is on, and how a panic is reported |
| `src/sweep.rs`, `cover.rs` | `lead` and `lead-sweep`; `lead-cover`, which reads a sweep's files back |
| `src/plants.rs`, `kernel_plants.rs` | `lead-plants` on the model's path; on the kernel's, with `kernel-plant` |
| `src/scripts.rs`, `checks.rs`, `full.rs` | the scripts; `lead-path`, `lead-dial` and `kernel-events`; `full` |
| `tests/kernel.rs` | the modes run as processes |

## Modes

`cargo run -q --release -p sim-run -- <mode> ...`

| Mode | What it does |
|---|---|
| `lead <config> <start> <count> --option <O>` | seeds of the leader-path world, a line each |
| `lead-sweep --option <O>` | seeds 1 to 1,000 of all eight configurations, or one shard of them (`--shard i/n`), then each configuration's sums |
| `lead-cover --option <O> <files...>` | sums a sweep's shard files: every seed there, every coverage minimum met, every monitor compared something |
| `lead-plants --option <O>` | each planted mistake must be caught by a monitor of its row; `--only <id>,...` runs those named |
| `kernel-plant <id> <part> --option kag-c0` | one part of a kernel plant's row. `lead-plants --path kernel` starts each part in a process of its own |
| `lead-scripts`, `lead-scripts-read` | the scripted scenarios; and the strict read of such a run on the kernel's path with calls |
| `lead-path`, `lead-dial` | what a write behind a call costs; the check that the model's table of running calls moves no seed |
| `kernel-events [--off <id>]` | the kernel's event tables; with `--off`, some table must go red with that rule off |
| `full <config> <start> <count>` | seeds of the full-stack world, under `sim`'s Rust driver and scripted clients |

Flags of the `lead*` modes:
- `--option` names a stream option of [models/call-stream](../../models/call-stream/README.md) and has no default. The one the kernel builds is `kag-c0`; `ka-c0` is the control, which breaks an order on purpose.
- `--path model|kernel` picks what each copy runs, the model's own path unless given. The kernel's path takes `kag-c0` and `ka-c0` only.
- `--writes-only` makes every call a plain write; `--heal N` allows N calm ticks at a seed's end in place of 200; `lead --plant <P>` plants one of the model page's mistakes.

Flags of `full`:
- `--threads one|group|shared2|shared3|shared4`: how a server's groups sit on its kernel threads, `group` unless given.
- `--plant <id>` switches one rule off, and `--readers` adds local readers below a tiny ring.
- `--every <n|off>` is how many inputs lie between two digests on a tape, 1 unless given. The seed's hash folds the tapes, so its line moves with this.
- Every configuration of `FullConfig::ALL` runs, but for those whose point is their app code (`derive`, `two`, `methods`) use `node world/run.ts`.

## Reading a run

A run ends with an `ok ...` line and exit 0, or with `FAIL ...` or `FAILED ...` and exit 1. A command it refuses exits 2 with a word on the error stream. Judge a run by its last line and its exit code together. A red seed prints `FAIL ... seed <s>` and the first monitor's text, or the fault's; `lead <config> <s> 1` or `full <config> <s> 1` with the same flags runs it again.

A rule is switched off only by a flag: `RULE_OFF` does nothing here.

With calls on the kernel's path, `lead-scripts` ends `FAILED ... 20 of 21`, and that is right: `remove-add-write` needs the model's free list, which the kernel does not build. `lead-scripts-read` passes on exactly that run.

## The runs you want

    # after a change to a rule of one group: its marker bites, in the tables and in the world
    cargo run -q --release -p sim-run -- kernel-events --off <id>
    cargo run -q --release -p sim-run -- lead-plants --option kag-c0 --path kernel --only <id>
    # a short sweep of all eight configurations on the kernel's path (the gate `lead-sweep` of tools/gates.mjs)
    cargo run -q --release -p sim-run -- lead-sweep --option kag-c0 --path kernel --writes-only --shard 0/80
    # the full-stack world
    cargo run -q --release -p sim-run -- full base 1 100

The whole record, shards and all, is [models/leader-path/run.sh](../../models/leader-path/run.sh) with `OPTIONS` set; its head names the other settings. The lines of `lead-sweep` and `full` are also what [wasm](../wasm/README.md)'s compares hold the WASM build to, byte for byte.

## Tests

`cargo test --release -p sim-run`

- Unit tests at the end of each file: how shard files are read and summed, and what makes a cover fail; what counts as a catch, a miss and "not reached"; which plants, paths and options each mode refuses.
- `tests/kernel.rs`: each mode in a process of its own, since the rule switch is one for a whole process. It pins the event tables each kernel rule turns red, so a new marker with no list there is red, and that a plant's part counts as caught only when its own process reached the marker.

## Walls

No `unsafe` and no outside crate; `Cargo.toml` holds the first, `node tools/crates-gate.mjs` the second. It may use `std`, print and read the clock, for its own timing only. It turns on `rule`'s `switch-env`, which no build that ships may have: `node tools/kernel-switch.mjs` holds that the kernel's own graph never does.

## Why it is so

- The runner's plants, the hit proof and the gates: [crates/kernel/DESIGN.md](../kernel/DESIGN.md) 4.5, 5.3 and 5.4.
- What a sweep, a minimum and a catch mean: [models/leader-path](../../models/leader-path/README.md).
- The full-stack world and its seed line: [server/DESIGN.md](../../server/DESIGN.md) 2.1.
