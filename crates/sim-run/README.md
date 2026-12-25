# sim-run

The native runner of the simulator: seeds in, a line a seed out. It is a command line tool over [sim](../sim/README.md), kept a crate of its own so that `sim` stays free of `std`. It needs no Node and runs no TypeScript, so it is the fast loop for a rule of the kernel. It decides nothing about a seed: the worlds, the monitors, the plain model and the event tables are `sim`'s. This crate picks which to run, and catches a red seed's panic and prints it on one line. It never ships.

## Files

| File | What it holds |
|---|---|
| `src/main.rs` | the list of modes with their arguments |
| `src/args.rs` | how a flag is read, and how a panic is reported |
| `src/beside.rs`, `events.rs`, `full.rs` | a mode each |
| `tests/kernel.rs` | `kernel-events` run as a process |

## Modes

`cargo run -q --release -p sim-run -- <mode> ...`

| Mode | What it does |
|---|---|
| `beside <kind> <start> <count> [--off <id>]` | seeds of the kernel held to a plain model of the same group, step by step; the kinds are `writes`, `calls`, `hands` and `many` |
| `kernel-events [--off <id>]` | the kernel's event tables; with `--off`, some table must go red with that rule off |
| `full <config> <start> <count>` | seeds of the full-stack world, under `sim`'s Rust driver and scripted clients |

Flags of `full`:
- `--threads one|group|shared2|shared3|shared4`: how a server's groups sit on its kernel threads, `group` unless given.
- `--plant <id>` switches one rule off, and `--readers` adds local readers below a tiny ring.
- `--form world|io`: how a Node is given its hosts, `world` unless given: the world's form gives each founder's peer id and disk id; `io`'s gives this server's own and each other host's its dir keeps, as `io` does ([HEAL](../../spec/HEAL.md) 2.1).
- `--may-fail <monitor>`: a seed red by that monitor is counted, not printed, and the run goes on; its count is on the error stream (`may fail ...`).
- `--every <n|off>` is how many inputs lie between two digests on a tape, 1 unless given. The seed's hash folds the tapes, so its line moves with this.
- Every configuration of `FullConfig::ALL` runs, but for those whose point is their app code (`derive`, `two`, `methods`) use `node world/run.ts`.

## Reading a run

A run ends with an `ok ...` line and exit 0, or with `FAIL ...` and exit 1. A command it refuses exits 2 with a word on the error stream. Judge a run by its last line and its exit code together. A red seed prints `FAIL ... seed <s>` and what differs, or the first monitor's text; the same mode with `<s> 1` and the same flags runs it again.

A rule is switched off only by a flag: `RULE_OFF` does nothing here.

## The runs you want

    # after a change to a rule of one group: its marker bites, in the tables and beside the plain model
    cargo run -q --release -p sim-run -- kernel-events --off <id>
    cargo run -q --release -p sim-run -- beside hands 1 100 --off <id>
    # the kernel beside the plain model, every rule on
    cargo run -q --release -p sim-run -- beside writes 1 1000
    # the full-stack world
    cargo run -q --release -p sim-run -- full base 1 100

The lines of `beside` and `full` are also what [wasm](../wasm/README.md)'s compares hold the WASM build to, byte for byte.

## Tests

`cargo test --release -p sim-run`

- Unit tests at the end of each file: what each mode refuses, and when a rule switched off counts as biting.
- `tests/kernel.rs`: each run in a process of its own, since the rule switch is one for a whole process. It pins the event tables each kernel rule turns red, so a new marker with no list there is red.

## Walls

No `unsafe` and no outside crate; `Cargo.toml` holds the first, `node tools/crates-gate.mjs` the second. It may use `std`, print and read the clock, for its own timing only.

## Why it is so

- The event tables, the runs beside the plain model and the gates: [crates/kernel/DESIGN.md](../kernel/DESIGN.md) 4 and 5.
- The full-stack world and its seed line: [server/DESIGN.md](../../server/DESIGN.md) 2.1.
