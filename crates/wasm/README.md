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

The module holds the simulator, the probe P2 world, since step B10 of
the kernel's design the leader-path world on the kernel's path, so the
kernel and `wire` run inside it, and since the server's step S4a the
full-stack world, with Node and `flow`. BUILD 2.1 gives this crate the flow crates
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

## The full-stack world's exports

Since the server's step S4a ([server/DESIGN.md](../../server/DESIGN.md) 2.1), the module also
holds the full-stack world: each server's Node with its groups and `flow`, a Raft drive, and
links that carry Node's frames. Its exports start with `full_` and are listed in
[src/full.rs](src/full.rs). They are what `world/run.ts` (S4b) drives the world through: the
next outside step (`full_step`), a line call given as its tape event's kind and body
(`full_line`), a client's events and its dial, send and close, the heal, `finish`, the tapes and
the trap table (a row of four `u64` a kernel thread, 16 rows a server since the shell's step HT3,
all zeros for a thread not made; since R4 the fourth is the address of the server's journal
cell; at one address for the instance, read after a trap with no call). Since the recorder's step
R4 ([spec/RECORDER.md](../../spec/RECORDER.md) 5.1) it also gives a server's stand-in journal in
SHAPES 6.3's bytes (`full_journal`), reads a server's tapes and journal whole and strictly
(`full_trace`: the input holds each life's count of tapes, one a kernel thread, and each tape's
length and bytes, then the journal; it answers 0 with
the digest, the rows and the pointers, or the length of the text that says why not), and sets the
tapes' digest spacing for the seeds begun after (`full_every`, 0 for tapes that record nothing). `full_stand_in` runs the Rust driver on the last outside step, which `world/run.ts
--clients rust` uses, and `full_seed` runs a seed whole with it. Since S4b the module also takes
the dials the runner sets, each for every world of the instance: `rule_off(len)` switches one rule
off in the Rust half (`rule_off(0)` every rule on), `full_readers`, `full_ring_cap` and
`full_heal_ticks` for the seeds begun after; and, for the seed under way, `full_reader_due`
(what the runner did with a life's local readers), `full_acked` (the writes its clients were
told are `done`, for `finish`) and `full_open_asks` (the asks Node has not answered). World time
(`full_now_lo/hi`) is the executive's tick. Plain numbers and two buffers in the module's memory,
one JavaScript writes and one it reads. No new kind of `unsafe` comes with them: each export
names its symbol, with the same reason as the others.

Since the shell's step HT3 ([spec/SHELL.md](../../spec/SHELL.md) 2.15) a server's groups may each
sit on a kernel thread of their own: `full_threads(setting)` says how, for the seeds begun after
(0 `one`, one Node a server; 1 `group`, a Node a group and the front, the module's own setting).
A life's tape is then one a kernel thread (`full_life_threads`, and `full_tape`'s third number),
and `full_refused` and `full_hand` count the last seed's refusals by code and its hand-offs
between kernel threads by form. The replays below take the setting too.

Since the recorder's step R9 ([spec/RECORDER.md](../../spec/RECORDER.md) 2.8), beside R5's
replay of one server's tapes (`full_replay`, in [src/replay.rs](src/replay.rs)),
[src/calls.rs](src/calls.rs) gives `full_replay_lines`: one life replayed the same way, and for
each line call what the main thread was given, a take's bytes among them (of a life of several
kernel threads, by the line's hub run again over the front's records). `world/calls.ts` reads
it to replay each method call of that life alone. Since R7 ([spec/RECORDER.md](../../spec/RECORDER.md)
2.10), [src/sent.rs](src/sent.rs) gives `full_replay_sent`: one kernel thread of a life replayed the same way, and
for each input the frames Node handed out and the batches it proposed. `world/view.ts` reads it
to follow a write through its seal, its `ANSWER` and its `DELTA`s, which no trace stores.
Since slice 1b's HT6 ([spec/SHELL.md](../../spec/SHELL.md) 2.15) the same file gives
`full_replay_views`: every kernel thread's sent view of a life and the life's line view, from
one replay of each thread, where the two exports above replay the life once a call.

[full.mjs](full.mjs) prints the seed lines of `base` and `solo` through the module, the lines
`sim-run full` prints: with the Rust driver inside (`seed`), or driven from JavaScript one
outside step at a time (`steps`: the opens and the takes through `full_line`, the clients by
the stand-in, then the heal), checking that the trap table stays at one address across seeds and
configurations, that each life's tape comes out whole, that world time reads back as the world's
and that each life's seed is the one the world draws. In `steps` with `solo` it also checks the
client exports on a `solo` seed of its own: a dial, the up and the server's `HELLO` read through
`full_next`, a first frame of a `HELLO` and a `PING` that keeps the link up, a close and a dial
again on the same link number, and a take on a server down, which gives -1; it prints `ok client
calls`. With `base` and `solo` both, it checks S4b's exports too, each on a seed of its own:
`rule_off`, `full_heal_ticks` and `full_acked` each turn a seed red by the monitor it reaches;
readers set due from the world time read at each life's start give the Rust driver's own lines;
and asks are open at some step and none after `finish`. It prints `ok exports`. A red seed prints `FAIL full <config> seed <s>: <text>`. With the Rust driver inside it
names no tick: a trap stops the module in the middle of a call, and the world is not read after
it, since its exports borrow it and the trap leaves it borrowed. By steps it prints `after tick
<t>` before the text: the tick of the last outside step, whose world time the runner read, since
the seed failed then or in the next tick, before its next outside step. [full-compare.sh](full-compare.sh) builds both, runs seeds 1 to
`COUNT` (100) of each configuration native, as WASM, as WASM by steps and by `world/run.ts` with
the Rust stand-in clients, and wants every line the same four times; and with readers, native and
the runner the same too; and all of it twice, with a kernel thread a group and with one. No seed
may be red, and the client calls and the exports must be checked. It ends `ok wasm full compare:
200 seeds, base and solo 1 to 100, a kernel thread a group and one kernel thread each: native,
WASM, WASM by steps and the world's runner lines equal, and with readers native and runner; ok
client calls: solo seed <n>`.

    sh crates/wasm/full-compare.sh

## Build it

    cargo build --release -p wasm --target wasm32-unknown-unknown

The module is `target/wasm32-unknown-unknown/release/fero_sim.wasm`.
