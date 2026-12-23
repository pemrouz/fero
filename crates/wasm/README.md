# wasm

The simulator ([sim](../sim/README.md)) built as a WASM module for Node: the byte boundary between JavaScript and the simulated worlds. It holds no world and no check of its own. Two things use it: [world/](../../world/README.md), whose runner drives the full-stack world through it one outside step at a time, so the product's TypeScript runs inside a seed; and the two compares below, which hold the WASM build to the native one. It is test code and never ships. The product's own boundary with Node is [node](../node/README.md).

## Files

| File | What it holds |
|---|---|
| `src/lib.rs` | the leader-path world, one seed a call (`lead_*`), probe P2's world (`p2_*`), and a panic's message (`p2_panic_ptr`, `p2_panic_len`) |
| `src/full.rs` | the full-stack world (`full_*`, and `rule_off`): begin a seed, step, make a line call, act as a client, heal, finish, read the tapes, the journal and the counts, set the dials |
| `src/replay.rs` | a server's tapes replayed, and the fault seed's dial |
| `src/calls.rs`, `src/sent.rs` | a replayed life's line view and its sent view |
| `lead.mjs`, `full.mjs` | print the seed lines of each world through the module |
| `compare.sh`, `full-compare.sh` | the two compares |

Each file's head lists its exports and their bytes. `world/wasm.ts` is the typed side of them.

## The contract

- Numbers go in and out. A 64-bit number crosses as two 32-bit halves, low half first. Bytes go through two buffers in the module's memory: JavaScript writes the one `full_in(len)` gives, and reads the one at `full_out_ptr()`, `full_out_len()` long.
- The module imports nothing, so nothing JavaScript does inside a call can change a run.
- Make one instance and use it for every seed. A world is kept for each configuration and reset in place. Set a dial before a seed begins: it holds in every world of the instance until it is set again.
- A red monitor panics and the call traps. Then read the message at `p2_panic_ptr()`. The trap table (`full_tapes`) and `full_replay_at`'s words sit at fixed addresses, asked for before the trap, so the tapes and the place of a fault can be read with no call. The instance is spent: make a new one.

## Build and check

    cargo build --release -p wasm --target wasm32-unknown-unknown   # target/wasm32-unknown-unknown/release/fero_sim.wasm
    sh crates/wasm/compare.sh           # ends "ok wasm compare"
    sh crates/wasm/full-compare.sh      # ends "ok wasm full compare"

The crate has no unit tests; the compares and the world's runs are its tests.

- `compare.sh` runs a writes-only shard of the leader-path world's eight configurations on the kernel's path, native and as WASM, and wants every line the same and none red. It is the backstop for a machine-sized number the source scans cannot see. `compare.sh trap` plants such a number and wants the lines to differ; `compare.sh selftest` checks the verdict alone.
- `full-compare.sh` runs `base` and `solo` native, whole in the module, step by step from JavaScript, and through `world/run.ts` with the Rust clients, with a kernel thread a group and with one, and wants the same lines from all. It also checks the client calls and the exports only a run by steps reaches.

## Walls

- `sim` is the only crate it calls (`flow` is named only to turn on its `tally`), and no outside crate: `node tools/crates-gate.mjs`.
- `unsafe` stands only at an export's fixed name. The manifest denies it, so each export allows it by name and gives its reason.

## Why it is so

- The compare as a gate: [crates/kernel/DESIGN.md](../kernel/DESIGN.md) 5.4 and 7.1.
- The outside steps and the runner: [server/DESIGN.md](../../server/DESIGN.md) 2.1.
- The tapes, the fault and the views: [spec/RECORDER.md](../../spec/RECORDER.md) 2.5, 2.7, 2.8 and 2.10.
