# Probe P3: the time to change

Made by `judge.mjs` from the series in `results/`. **Provisional:** timed on a shared cloud box (V5-41), not on the quiet machine.

## The `release` profile (judged)

- The usual fixes: none made.
- The edit: rule `raft-term-vote.2`, one line in `crates/raft/src/raft.rs`.
- 5 counted runs after one warm-up. rustc 1.97.0 (2d8144b78 2026-07-07); Node v22.23.5; 4 cores (Intel(R) Xeon(R) Processor @ 2.10GHz).
- The one-minute load average before each counted run: 1.88, 1.68, 2.04, 2.03, 2.08.

| Step | Median s | Smallest | Largest | Spread | Code lines rebuilt | s per 1,000 lines | At 10,000 lines, s |
|---|---:|---:|---:|---:|---:|---:|---:|
| the native build | 3.15 | 3.10 | 3.32 | 7.0 % | 6,248 | 0.50 | 5.05 |
| the WASM build | 2.72 | 2.65 | 2.78 | 4.8 % | 6,297 | 0.43 | 4.32 |
| 200 seeds, a new Node process | 0.58 | 0.56 | 0.64 | 14.7 % | - | - | 0.58 (as measured) |
| **in all** | **6.53** (median of the runs' totals) | | | | | | **9.95** |

Crates rebuilt: native raft 5,225, sim 975, sim-run 48; WASM raft 5,225, sim 975, wasm 97.
Spread of the first five: native 7.0 %, wasm 4.8 %, seeds 14.7 %.
Not judged: building the undo again, both builds, took 5.96 s (median).

verdict: pass. Projected to a kernel of 10,000 lines, a one-line change to 200 seeds run again takes 9.95 s, against the line of 30 s (the `release` profile, no fixes needed).
