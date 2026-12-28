# Slice 0: the probe sheet

How it came to be: [the page before 2026-12-23](https://github.com/pemrouz/fero/blob/06104b4d/probes/README.md).

Slice 0 built no rule. It asked seven questions that could have stopped the plan, each to be answered by a small build of its own, a **probe**. Each probe had a **kill line**, fixed before it ran: a result that sends the plan to a named fallback. The seven and their kill lines come from [BUILD.md 3.3](https://github.com/pemrouz/fero/blob/design/docs/v5-space/BUILD.md) on the `design` branch.

Five probes passed. P4 was killed, and v5 is built on what its fallback found. P7 has not run.

| Probe | Question | Verdict | Owed today |
|---|---|---|---|
| **P1** the Rust Raft, [below](#p1-the-rust-raft) | Does etcd's Raft, ported to Rust, behave exactly as the Go original? | Passed (V5-28, V5-29) | A test for each rule that has none, and longer edge runs |
| **P2** [the simulator](p2/README.md) | Is one simulator, built native and as WASM, fast enough, and do both builds give the same bytes? | Passed on a stand-in world (V5-31) | TEST-01 misses on the real world |
| **P3** [the time to change](p3/README.md) | How long from a one-line edit of a rule to 200 seeds run again? | Passed: 16.49 s on the laptop against 30 s (read as V5-41 says) | The same loop on the kernel's own path |
| **P4** [judge, cross and fold](p4/README.md), and [below](#p4-judge-cross-and-fold-on-one-thread) | Can one JavaScript thread judge writes, hand them to Rust and fold what comes back? | Killed on both lines; rows moved into Rust (V5-42) | The batch line in a real server |
| **P5** [one number per stream](p5/README.md) | Can one number per stream replace five separate marks? | Passed: 7 fewer rules (V5-30) | A model of once names |
| **P6** [the markers](p6/README.md) | Can each rule be switched off, one at a time, every night? | Passed: 21 to 28 minutes against 30, and 85.4 % of rules against 80 % (V5-32) | The nightly pass that fills the ledger |
| **P7** the commit path on real disks | Is a commit fast on three separate disks, with no JavaScript in the path? | Not run | All of it, [below](#p7-the-commit-path-on-real-disks) |

After slice 0: [the disk round](disk/README.md) asks which of four designs lets the journal write most. Its rules are written; nothing is read yet.

The decisions cite this sheet by question number. Questions 1 and 2 are P1's (V5-28, V5-29), 3 and 4 are P5's (V5-30), 5 is P2's (V5-31), 6 and 7 are P6's (V5-32).

**Which machine counts.** Speed bars are judged on the owner's laptop alone (V5-41, V5-47). A number from the cloud box is advice, but a kill there was taken as real. Only P3 and P4 were read again on the laptop. The disk's floor and the rival databases' numbers, which slice 0 also asked for, are in [the laptop's sheet](../perf/laptop/results/2026-12-20/sheet.md).

## P1: the Rust Raft

**Raft** is the protocol that keeps the copies of a log in agreement, and etcd's, written in Go, is the reference. The kill line: any of etcd's own 41 test files or of 4,000 random scripts gives other bytes than Go after 10 working days, or the port's tests catch a smaller share of planted mistakes than an earlier TypeScript port's did.

**The verdict.** All 41 files and all 4,000 scripts match Go byte for byte. 836 mistakes were planted. Of those that can change behaviour, the files catch about 72.7 % (70.8 to 75.0), and the files and scripts together about 86.6 % (84.4 to 89.4). The TypeScript port read about 74 % and 89 %. The gap is inside the error of the two estimates, so P1 passed (V5-28).

What still binds:

- **A term or an index at or above 2^62 from a peer is refused at the wire** (`links.7`). The port keeps Rust's overflow checks on, so a sum that overflows stops the server loudly, where Go wraps in silence (V5-29). Wrapping every sum as Go does was rejected: it hides the fault.
- **`raft-commit.6` and `raft-snapshot.7` rest on one test.** The first says that a leader counts only entries of its own term, the second that a follower ignores a snapshot at or below its commit index. Neither etcd's files nor the random scripts go red without them. Only the edge value check does (`crates/raft-harness/tests/edge_values.rs`), so keep that test.
- **Raft's safety rests on P1, not on the simulator.** P2's world cannot see some Raft mistakes ([its page](p2/README.md)).

Still owed, both in [STATUS](../STATUS.md)'s open bugs: the edge value check covers one node and four messages, and about 100 mistakes still live. `raft-snapshot.2`, `raft-snapshot.3` and `raft-term-vote.3` have no test that fails without them, and `raft-snapshot.9` has one only for the kernel's half. Each closes with a test of its own, or with Go's unit tests ported.

The code is in use. Its pages: [crates/raft](../crates/raft/README.md), [the harness](../crates/raft-harness/README.md), [the comparison with Go](../crates/raft-harness/diff/README.md), [the planted mistakes](../crates/raft-harness/mutate/RESULTS.md). `node tools/gates.mjs --only raft` runs the 41 files again.

## P4: judge, cross and fold on one thread

To **judge** is to check a write before the leader takes it. A **crossing** is one call from JavaScript into Rust. To **fold** is to apply committed records to the rows. The first plan did all three on the JavaScript main thread, with the rows in `data`. [P4's page](p4/README.md) tells what each form cost.

**The verdict: killed on both lines**, at a million rows on the cloud box.

| | Read | Line |
|---|---:|---:|
| Records a second, flat out | 310,602 | 500,000 or more |
| Main-thread time a batch at the 99th percentile, at 50,000 writes a second | 1.46 ms | 0.3 ms or less |

The kill does not hang on the probe's code: `data`'s fold alone took 0.74 ms a batch, and the crossings only 12 to 17 ns a record.

**The way out.** The fallback tried other forms against the same lines: smaller batches, the fold on a worker thread, rows found by a number, and rows as bytes in Rust with JavaScript still the judge. Each missed at least one line. One form met both: rows as bytes in Rust, with the built-in checks run there too, at 896,088 records a second and 0.156 ms. The owner chose it (V5-42, [card 0004](../spec/cards/0004-p4.md)), so on a server JavaScript now judges only what runs app code. With every cut stacked, that form reached 3,472,891 a second, in memory and with nothing listening.

**P4 again, in V5-42's form.** V5-42 asked for the two lines once more, on the chosen form. A batch's own work on the main thread could no longer show a miss for a plain write, since judging had left that thread. So the reading that stands counts more:

- At a million rows, 500,000 records a second or more, for plain writes and with 10 % method calls.
- At 50,000 writes a second, 0.3 ms or less of main-thread time a batch at the 99th percentile, **with the wake counted**: the batch's own work plus the event loop's busy time since the batch before. Three cases: plain writes, 10 % method calls, and a running sum listening.
- If killed: P4 reopens, and V5-42 with it (V5-58 item 3).
- A pass within 10 % of a line stands only once a second, independent run passes too (V5-40 item 3).

How many runs, and what spread makes a pass, is in [slices.json](../spec/slices.json), slice 0.

Where it stands on the laptop:

| Batch with the wake, p99 | Plain | 10 % calls | A running sum | Line |
|---|---:|---:|---:|---:|
| The probe's stacked form, no server | 0.167 ms | 0.270 ms | 0.677 and 0.716 ms | 0.3 ms |
| The real server | 0.329 ms | 1.395 ms | 1.325 ms | 0.3 ms |

The probe's first sum is kept by a small listener of its own, the second by `data`'s `sum`. Its calls held their row while they ran, which a method does not do today, so only the real server reads calls as they are. The probe's rates passed, at 3,646,310 a second plain and 2,898,031 with calls.

The batch line misses. The owner took the miss as owed, so V5-42 stands. It gets a round of cuts after PERF-11's (V5-63 item 2). [SHELL 5.5](../spec/SHELL.md) holds what is tried next, and 7.1 the ways left if the cuts fail. `sh perf/addon/run.sh p4-real` reads it in the real server.

The reading also asks for some numbers beside the lines, not judged: rows of 256 bytes, 100 % method calls, a follower applying, 4 and 8 million rows, skewed keys, and the longest pause a waiting call sees ([NOTES 45](../spec/NOTES.md)). No run in the tree reads the row sizes, the row counts, the skew or calls alone.

The first probe's code is in git [at 06104b4d](https://github.com/pemrouz/fero/tree/06104b4d/probes/p4).

## P7: the commit path on real disks

Not run. The kill line: a commit at the 99th percentile takes longer than the disk's own floor, plus a network round trip, plus 0.5 ms. It needs three separate disks, so the laptop cannot run it, and it is due before the first release (V5-47). It also sets how PERF-08's 0.5 ms splits between Rust and the main thread ([NOTES 48](../spec/NOTES.md)), and whether 64 MiB is the right size for a journal's segment ([SHAPES](../spec/SHAPES.md) question 15). Until then the kernel step's time is recorded and not judged ([SHELL 5.5 and 6](../spec/SHELL.md)). On the laptop's one disk PERF-08 holds, but that is not P7.
