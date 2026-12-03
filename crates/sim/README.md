# sim

The simulation executive. It runs servers that are not real, on a schedule a
seed fixes. The same seed gives the same run, byte for byte, on every machine.

It is built twice from one source. Built native, it runs with no Node: see
[sim-run](../sim-run). Built as WASM, it runs under Node with one hook into
JavaScript: see [wasm](../wasm). Probe P2 checks that the two builds give the
same bytes: [probes/p2](../../probes/p2/README.md).

## Three parts

| Part | Files | What it holds |
|---|---|---|
| The executive | `rng.rs`, `exec.rs`, `net.rs`, `trace.rs`, `num.rs` | The seeded generator, the clock in ticks, the order of steps, crashes, the fake network, the trace hash. It knows nothing about Raft. |
| The probe P2 world | `p2.rs`, `payload.rs` | Three servers, two Raft groups, each replica the ported `raft::RawNode` on a memory disk; the monitors; the probe's payload bytes. |
| The leader-path world | `lead.rs`, `lead_path.rs`, `lead_plain.rs`, `lead_monitor.rs`, `lead_client.rs`, `lead_script.rs` | The model study [models/leader-path](../../models/leader-path/README.md). Three servers, two groups and three clients on the fake network, with Raft's proposal forwarding off. Each copy runs a **path** through one trait, so the kernel's own store can take the model's place: places, an overlay, log-end layers, the judge's parts. A **plain model** decides the same things another way and shares no code with the path: for each judgement it builds the judging copy's log end from that copy's own log. Monitors compare the two at each judgement, append, gain, answer and apply. Planted mistakes are runtime switches named by the page's ids. A **stand-in main thread** on each server does what JavaScript does there: it takes, reads rows as of its last take, listens, and runs the nine handlers, whose writes to their own group come down later as hand-ins. A server's own session sends an ask to a group its server leads straight to that kernel, with no deadline; any other ask goes over the network with a client's deadlines. A client's ask has one deadline, its timeout counted from when it was made (`error-shape.3`); a copy sent again never moves it, so a call refused `gap` or `retry` again and again is told `unknown` at that deadline (a server's own session counts from its first copy sent over the network). A write once sent is sent again in the background until it has a definite answer. A relay waits for a call's answer for a call timeout of the configuration, drawn from the same range as a client's, counted from the copy it holds. A copy of a call whose run is live waits for that run's answer (the table of running calls). Built: all eight configurations, the 21 scripted scenarios, and 37 plants (the page's, but for those of the forms that hold, and s11, which applies to no option since models/call-stream did not show the cancel rule needed; s03 and s04 have their K-b forms too); the stream options K-a with C0 and with C1, K-a-gap with C0, and K-b-gap with C0, for every run (K-b-gap's take logs no record, and the call's end record holds its number). Counters of the page's coverage minima count asks made, not copies sent. A seed ends with a heal: every link heals, every server restarts, and the seed has at most `heal_ticks` calm ticks (the page's 200) to settle before the `finish` monitor fires; sim-run's `--heal` sets that dial for a recorded run. A configuration's `writes_only` switch runs the page's writes-only reading: each call a client draws is made a whole-row set on the key it was aimed at, and server code makes no asks; a client still makes every draw, and server code draws as it does in the heal, so a seed changes only where it drew a call. |

A **world** is what each server runs. It plugs into the executive through the
`exec::World` trait. The P2 world is a stand-in: the real kernel takes its
place in slice 1.

## One tick

1. maybe crash one server for a while;
2. maybe cut one server's links for a while;
3. restart each server whose time down has ended;
4. hand over each message that is due, in the order it was sent;
5. maybe one client write;
6. tick each live server;
7. tick each client, in a world that has clients.

A crashed server keeps only what it saved. A restarted replica applies its
committed entries again from the first one.

A world may have **clients**: endpoints of the fake network after the
servers. Chaos never crashes or cuts a client, and a message to or from a
client is lost by a chance of its own. Each step is told the tick, `now`.

A scripted run, or a world's own trigger, can act between ticks: crash,
restart or cut one server at once, or cut only its links to other servers so
clients still reach it, or heal everything. None of these draws from the
seed. A world with no clients and no script, such as P2's, runs byte for
byte as before *(measured: `sim-run seeds 1 1000` and `fresh 1 1000` gave the
same lines before and after these were added)*.

## Rules the crate keeps

- `#![no_std]`, with `alloc`. No outside crates; it depends on `raft` only.
  Its tests also use `wire`, to check that the world's slot is the one
  SHAPES gives (`tests/slot.rs`).
- No `unsafe`.
- No `HashMap` or `HashSet`.
- No floats. A chance is a whole number of parts per 1,000.
- No `usize` or `isize` outside `num.rs`. The WASM build is 32-bit and the
  native build is 64-bit.
- The leader-path model's plain model (`lead_plain.rs`) takes from `lead.rs`
  only the shared input and output types, and it and the path
  (`lead_path.rs`) never name each other. Each of the two names no module
  but `lead` and `num` and renames nothing it takes, so no code reaches
  one from the other through a third file.

`tests/rules.rs` reads the source and fails if a rule is broken. It leaves
out only a file's unit test module, so a test-only item, such as a method
under `#[cfg(test)]`, never hides the shipped lines below it.
`tests/plant_ids.rs` reads spec/ledger.json and fails if a leader-path plant
row names an id the ledger does not hold, or not the id whose evidence names
that plant. `tests/writes_only_page.rs` reads models/leader-path's page and
fails if the writes-only reading's lists in `sim` (its minima, scripts and
stage-B plants) are not the ones the page writes out.

## The feature `trap-width`

Off in every normal build. It hashes a machine-sized number into the trace,
so the two builds must differ. Probe P2 uses it to prove its byte check can
fail.

## Run the tests

    cargo test --release -p sim
