# wasm

The simulator built as a WASM module, for Node. This is the boundary with
JavaScript on the simulator's side.

- No outside crates. The ABI is plain numbers and one view of bytes; a 64-bit
  number crosses as two 32-bit halves.
- One instance is made once and used for every seed. The world resets inside
  it.
- One import, `fero.batch`: called once per batch of committed entries of one
  replica. It returns nothing.
- `unsafe` appears only where an export or the import is named, each with its
  reason. The import is declared `safe`.

The exports, the import and the shape of a batch are in
[src/lib.rs](src/lib.rs) and in [probes/p2](../../probes/p2/README.md).

The module holds the simulator, the probe P2 world and, since step B10 of
the kernel's design, the leader-path world on the kernel's path, so the
kernel and `wire` run inside it. BUILD 2.1 gives this crate the flow crates
too, as they arrive.

## The leader-path entry, and the native and WASM compare

Four more exports run the leader-path world's writes-only reading of
`kag-c0` on the kernel's path, one seed a call: `lead_seed(config, seed_lo,
seed_hi) -> events`, `lead_hash_lo()`, `lead_hash_hi()` and `lead_heal()`.
`config` indexes the page's eight configurations, `base` to `listen`. The
world of one configuration is made once and reset for each seed, as the
native runner does. A monitor that fails traps the call; `p2_panic_ptr()`
and `p2_panic_len()` give its message, and the instance is spent after it.
No new kind of `unsafe` comes with them: each export names its symbol, as
P2's do, with the same reason.

[lead.mjs](lead.mjs) prints the seed lines of a shard through the module,
`<config> <seed> <events> <hash> <heal>`, the lines `sim-run lead-sweep`
prints. [compare.sh](compare.sh) builds both, runs a writes-only shard of
each configuration native and as WASM, and wants every line the same and no
seed red. It is the second half of gate 4 (the kernel's design, 5.4), from
step B10:

    sh crates/wasm/compare.sh

It ends `ok wasm compare: 800 seeds, shard 0/10 of each of 8
configurations, native and WASM lines equal, writes-only, kernel path`.
`SHARD` picks another shard. A red seed on either side fails it, with each
side's count and every red line shown; so does a side that exits other than
0 with no red line, and lines that differ. `sh crates/wasm/compare.sh
selftest` checks that verdict alone, with no build, on eight cases made up
for it, and that a run given no `WORK` removes the temporary folder it
made, and ends `ok wasm compare selftest: 9 cases`. The seed lines go to
`WORK`, or to a temporary folder of the script's own, removed at the end,
even when the run fails. The walls' scans cannot see a machine-sized
number the compiler infers, so this compare is their backstop (the design's
7.1, risk 10). It can fail: `sh crates/wasm/compare.sh trap` builds both
with `sim`'s `trap-width` feature, which hashes a length as a machine-sized
number into the trace, and wants the lines to differ, with every seed run
on both sides. Its build goes to `trap/` inside the target folder.

## Build it

    cargo build --release -p wasm --target wasm32-unknown-unknown

The module is `target/wasm32-unknown-unknown/release/fero_sim.wasm`.
