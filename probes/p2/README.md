# Probe P2: the kernel in the simulator

How it came to be: [the page before 2026-12-23](https://github.com/pemrouz/fero/blob/06104b4d/probes/p2/README.md).

## The question and the verdict

fero tests itself in a **simulator**: whole servers run in one process, with a fake network and fake crashes, all drawn from one number, the **seed**. The same seed must give the same run every time. The plan was to write it in Rust and build it twice: native, for speed, and as WASM, so that the product's JavaScript can run inside it under Node. Is that fast enough, and do both builds give the same bytes?

**Passed** ([V5-31](../../docs/DECISIONS.md)), on a stand-in world with no kernel in it:

| The kill line | Read on the cloud box |
|---|---|
| 200 seeds, JavaScript included, take over 1 s | 0.29 s |
| A fresh world with one scenario takes over 5 ms | 0.21 ms, at the 99th percentile of warm worlds |
| The two builds differ on any of 1,000 seeds | 0 differ, and 0 of 1,000 other seeds |

So the simulator's scheduler stays in Rust, and the fallback, a scheduler in TypeScript, was not needed.

**How "a fresh world" is read.** The bar is the 99th percentile of warm worlds in one process. The largest world and the first world of a new process are written down and not judged. About 1 world in 10,000 went over 5 ms, when JavaScript collected garbage, and the first world of a process took 6 to 10 ms.

## What was built

Three servers held two groups. Each copy was the ported Raft on a disk kept in memory. In a seed of 130 ticks, servers crashed, links were cut and 5 % of messages were lost. JavaScript folded each committed batch into `data`. Two checks ran in Rust: every copy applies the same entry at the same place, and a term has one leader. At the end JavaScript checked that copies at the same place held the same rows.

## What it found that still binds

- **Make one instance of the module and reset it.** A new instance for each world took 4.8 to 5.6 ms at the 99th percentile, which is at the 5 ms line by itself.
- **Messages between simulated servers stay in Rust.** A seed sent 1,376 messages and called JavaScript 112 times, once for each committed batch. This is what makes it fast.
- **JavaScript may change a run only through what it hands in between two steps.** In the probe, the call that handed a batch up gave nothing back. Today's module imports nothing, so no JavaScript runs inside a step.
- **A byte check must be able to fail.** A number of machine size has 64 bits in the native build and 32 in WASM, so one of them in a run splits the builds. With one planted on purpose, 1,000 of 1,000 seeds differed.
- **WASM took about 1.3 times as long as native.**
- **It checks speed and sameness, not Raft's safety.** With a vote not saved across a crash, 0 of 2,000 seeds failed. With a leader that commits an old term's entry by counting copies, 0 of 31,000 did. It did catch coarse mistakes: one copy being enough to commit (191 of 1,000 seeds), and a server that restarts with an empty disk (776 of 1,000). Raft's safety rests on [P1](../README.md#p1-the-rust-raft).

## What it does not cover

- **The real world is slower.** The probe's world had no kernel, wire format, journal, snapshot or change of members. The same bar, TEST-01, is now read on the test world's `solo` configuration, and it misses on the laptop: 11.8 s for 200 seeds, and 93.7 ms for a fresh world. The miss is owed a round of cuts when that time slows the build (V5-63; [server DESIGN](../../server/DESIGN.md) 5.4).
- **Browsers.** Only Node runs it, then and now.
- **A crash in the middle of a save.** A save was whole in the probe. In the test world a flush takes time, so a crash can fall inside it ([SHELL](../../spec/SHELL.md) 5.1).

## Where it lives now

The probe's world and scripts left the tree (V5-74). They are in git [at c7b5efa2](https://github.com/pemrouz/fero/tree/c7b5efa2/probes/p2), with the world itself in [crates/sim/src/p2.rs](https://github.com/pemrouz/fero/blob/c7b5efa2/crates/sim/src/p2.rs). What it proved is still checked, with the kernel inside:

| Command | What it holds the builds to |
|---|---|
| `sh crates/wasm/compare.sh` | the leader-path world, 100 seeds of each configuration: every line the same, native and WASM |
| `sh crates/wasm/compare.sh trap` | the same check with a machine-sized number planted: the lines must differ |
| `sh crates/wasm/full-compare.sh` | the full test world, run four ways: the same lines from each |

The first and the third are the gates `wasm` and `wasm-full`. The module's contract with JavaScript is in [crates/wasm](../../crates/wasm/README.md).
