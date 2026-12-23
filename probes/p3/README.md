# Probe P3: the time to change

**Finished; this page is its record.** Its code and raw runs left the tree: they are in git [at 06104b4d](https://github.com/pemrouz/fero/tree/06104b4d/probes/p3).

How long does it take from a one-line edit of a Raft rule to 200 seeds run again? This page says how the harness works. The result and how it was checked are in [the probe sheet](../README.md), section P3. The reading was fixed before the run, in the sheet's section "P3 and P4: readings fixed before the run" (V5-41).

**All times here are provisional.** They were taken on a shared cloud box with 4 cores, not on the quiet machine.

## One run

1. **The edit.** One line of [crates/raft](../../crates/raft) changes, the same line each time.
2. **The native build.** `cargo build --release -p sim-run`: the simulator's runner with no Node.
3. **The WASM build.** `cargo build --release -p wasm --target wasm32-unknown-unknown`: the module P2 runs under Node.
4. **200 seeds.** A new Node process loads `data`, compiles the module and runs seeds 1 to 200 with `data` folding each committed batch, as P2's byte check ran them ([lines.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p2/lines.mjs)).
5. **The undo.** The line goes back.

Steps 2, 3 and 4 are timed one by one. After the undo the clean code is built again, not timed by the reading, so that the next run starts from a clean build, as a real edit does.

A **series** is one warm-up run, not counted, then five counted runs. If any timed step spreads by more than 20 % of its median (largest less smallest), five more run.

## The edit

Rule `raft-term-vote.2` says a follower or a candidate stands for election when its election timer runs out. The edit makes the timer run out one tick later:

    -        self.election_elapsed >= self.randomized_election_timeout
    +        self.election_elapsed > self.randomized_election_timeout

It is in `crates/raft/src/raft.rs`, the largest file of the port. Raft stays safe with it *(reasoned)*, so every seed runs to its end. The seeds' hashes change: 413,043 events in 200 seeds, against 412,276 without it *(counted)*. That is how the harness knows the edit was in the build that ran.

## Where the edit is made

In a copy of the workspace under `WORK`, never in this tree. Other work in the tree never sees the edit. The edit is undone at the end of each run, when a step fails, and on Ctrl-C. `prepare` makes the copy again from the tree each time.

## The checks the harness makes

- **Before:** the clean build's 200 seed lines equal the first 200 lines of P2's kept list ([seeds-1-1000.txt](https://github.com/pemrouz/fero/blob/06104b4d/probes/p2/results/seeds-1-1000.txt)).
- **In each run:** the edited seeds give the same list in every run, and it differs from the kept list.
- **After:** the edited file is byte for byte what it was before the series, and the clean seeds equal the kept list again.

If one fails, the series is not kept.

## The files

| File | What |
|---|---|
| [run.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p3/run.mjs) | The harness: `prepare` (the copy, both builds, the seed check) and `series` (the runs) |
| [judge.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/p3/judge.mjs) | Reads the series and prints the verdict by the fixed reading |
| [run.sh](https://github.com/pemrouz/fero/blob/06104b4d/probes/p3/run.sh) | Runs it all, with the lock wrappers of a shared machine |
| [results/release.jsonl](https://github.com/pemrouz/fero/blob/06104b4d/probes/p3/results/release.jsonl) | The series: one line for the series, one per run, one for the end checks |
| [results/verdict.md](https://github.com/pemrouz/fero/blob/06104b4d/probes/p3/results/verdict.md) | What `judge.mjs` printed |

The lines of the crates each build compiles again are counted by [count-lines.mjs](https://github.com/pemrouz/fero/blob/06104b4d/probes/count-lines.mjs), in its `crates` mode: the crate's `src/` tree, without unit tests.

## How to run it again

From the repo root. It needs Rust with the pinned toolchain, Node 22.18 or later, and a checkout of `data` at commit `63fea66`: set `DATA_DIR`, or put it in `data` next to this repo.

    DATA_DIR=<data checkout> sh probes/p3/run.sh        # prepare, the timed series, the verdict; ends `ok p3`
    sh probes/p3/run.sh judge                          # the verdict again, from results/
    node probes/count-lines.mjs crates raft sim sim-run wasm

`WORK=<scratch dir>` puts the copy and the builds elsewhere (default `target/p3`). `PROFILE=<name>` builds with another cargo profile, for a light profile if one is ever needed; a series on it is the one judged. On a shared machine `HEAVY=<a lock wrapper>` wraps the preparing builds and `TIMING=<a lock wrapper>` the whole timed series. `QUICK=1 node probes/p3/run.mjs series release`, after `prepare`, makes one counted run and keeps nothing: a try, not a reading.

## The clock

On 2026-11-29, in the cloud *(measured by time stamps)*: the run kept here took 83 seconds, from 01:26:09 to 01:27:32 UTC. The timed series held the box alone for about 75 of them; the rest was the preparing builds.
