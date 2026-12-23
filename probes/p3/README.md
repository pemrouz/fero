# Probe P3: the time to change

How it came to be: [the page before 2026-12-23](https://github.com/pemrouz/fero/blob/06104b4d/probes/p3/README.md).

## The question and the verdict

You change one line of a Raft rule. How long until 200 seeds of the simulator have run again on the new code? The kill line was 30 s, projected to a kernel of 10,000 lines. The fallback was to split the kernel into several crates, one for each mechanism, so that an edit rebuilds less.

**Passed.** The laptop judges, and it read **16.49 s**. The cloud box read 9.95 s. The kernel was not split. The way to read the number was fixed before the run, as [V5-41](../../docs/DECISIONS.md) asks.

The projection is not the time you wait. As run on the laptop, the whole loop took 41 s, because each build already compiled more than 25,000 lines.

## What was timed

One run is one edit, the native build of the simulator, its WASM build, and 200 seeds in a new Node process. Then the edit is undone. The edit was one character in `raft-term-vote.2` (in `crates/raft/src/raft.rs`): an election timer runs out one tick later. Raft stays safe with it, so every seed runs to its end, but the seeds' hashes change, which shows that the edit was in the build.

One warm-up run was not counted. The number is the median of five runs, or of ten if five spread by more than 20 %, as they did on the laptop. Each build's time was divided by the lines it compiled and scaled to 10,000 lines. The seeds' time was added as it was.

| Step, on the laptop | As run | At 10,000 lines |
|---|---:|---:|
| The native build | 23.24 s | 8.94 s |
| The WASM build | 17.66 s | 7.07 s |
| 200 seeds | 0.48 s | 0.48 s |
| In all | 41.36 s | 16.49 s |

## What it found that still binds

- **The builds are the cost, not the seeds.** Cargo compiles again only the crates an edit reaches, but the release profile compiles each of those whole. Raft sits under everything, so an edit there rebuilds it all.
- **No fix was needed.** The builds used the plain release profile, which tests and tools keep; only what ships is built with the slower link-time optimisation (V5-73). If the loop gets too slow, a lighter profile for the simulator is the first thing to try, and the crate split the second.
- **Keep crates that generate code out.** The kernel and the simulator have no build script, no procedural macro and no outside crate, and `node tools/crates-gate.mjs` holds the last of these.

## What it does not cover

- **The kernel's own path.** The probe edited Raft, and its seeds were P2's stand-in world, with no kernel in them. The real check is still owed: one kernel rule edited, both builds, then gate 8's 104 seeds, in 30 s. On the cloud box the seeds took 17 s and the builds 46 s. It closes with one laptop reading ([kernel DESIGN](../../crates/kernel/DESIGN.md) 7.2, "The 30-second loop"). If it does not fit, the shard gets smaller or runs nightly.
- **The kernel's size today.** It is far past 10,000 lines, so a pass at 10,000 says less than it did.
- **The kernel's lines were not counted.** `sim` depends on `kernel`, so on the laptop each build compiled it too, but the harness divided by the lines of the other crates only. That makes a line look dearer than it is, so the true projection is lower than 16.49 s.
- **Other edits.** Only one place was edited. The straight line from today's size to 10,000 is an assumption.
- **The tests.** `cargo test`, etcd's files and the marker runs are not in the loop.

## The code

It left the tree. The harness is in git [at 06104b4d](https://github.com/pemrouz/fero/tree/06104b4d/probes/p3), with [the line counter](https://github.com/pemrouz/fero/blob/06104b4d/probes/count-lines.mjs) it used. The laptop's reading is kept in [its sheet](../../perf/laptop/results/2026-12-20/sheet.md), under "The time to change".
