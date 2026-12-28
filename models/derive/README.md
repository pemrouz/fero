# The deriver's model

The model behind the deriver's page ([server/derive/DESIGN.md](../../server/derive/DESIGN.md) 5.5). No product code. It is a TLA+ model, [Derive.tla](Derive.tla), with one `.cfg` for each bound, `run.sh`, planted mistakes in `mutants.txt`, and results in `results/`.

Each claim below is marked: *(checked)* by the model checker on every reachable state of the stated bound, *(measured)* a count or a time from a run here, or *(reasoned)* argued and not run.

**In short** *(checked)*: the design holds. On every exhaustive bound each property below holds, the largest over 4,217,752 states. The two seeded runs find no fault. Every reach goal is reached, and each variant that must break does.

It is the second design. The first kept a list of the slots a name had written and took a life's start from the lowest mark over them; its model and results are in git history. The done marks alone say as much, with one stream to read, no list to keep and no read that must wait for another. `d-twice` was 38,191,728 states with the first and is 1,118 with this *(measured)*, though the worlds are not quite the same.

## What it holds

A deriver reads one source slot's records 1 to `R` and writes outputs to two slots, P in group `b0` and Q in `b1`. Each output is a number on the reader's stream at its slot: `q × K + w` for record `q`'s `w`-th write there. The done stream, `D`, is in `b0`, and holds bare marks alone: `d × K + (K − 1)` says that all of record `d`, and of the records before it, is done. `K` stands for the 256 of the bytes. It is 4, and 2 in `d-full`, where a record's last write to a slot takes the number a done mark would have. One to three processes run under the one name, on the same streams, each with lives.

- **A life's start** (the page's 2.4): the marks, read from the process's own copies. The cursor is the record `D`'s mark names, or 0.
- **Records** in order, `fn` in one step. The numbers of a life at a slot are chained: each names the life's last number there as the one before, 0 at its first.
- **A done mark** (2.5) names the latest record that has run with every write of it, and of the life's records before it, answered.
- **The leader** of a slot reads its log to the end. It takes a copy above the high mark whose number before is at or below it. A write whose condition on the row is false is logged as a refusal, on its first send too (2.6). A copy at or below the high mark is answered once the high mark's entry has committed: the kept answer when an entry has its number, else `skipped`. A copy whose number before is past the high mark is not taken (a gap). The issuer learns a take when its entry commits.
- **Copies and failures**: a write is sent again while it has no answer, up to `C` copies. One not taken with its copies spent ends the life (`derive-loop.9`), as a crash of the process may at any time. A new life starts while lives are left.
- **Groups**: a log, a commit point, and an uncommitted tail that a leader change may drop in part and bring back.
- **The cut** (2.7): the floor rises. A life whose next record is below it reads the marks again. If the new cursor is at or past the floor less one it starts a new life (`derive-loop.7`), else it stops `expired` for good (`.8`).

Lines marked `\* @rule <name>` hold the design's rules; `mutate.py` plants its mistakes on them.

### Reductions

Each is said where the model makes it *(reasoned)*, and the first is also checked:

1. A due done mark is sent and appended before any other step (`Eager`). It names only what is answered, so sending it later, or never, only lowers a cursor. `d-lazy`, `d-tail-lazy` and `d-twice-lazy` send it at any time or never, and hold *(checked)*.
2. A number is sent in the step that makes it, chained, all of a record's at once. A write not sent before a crash is the same as a copy lost.
3. One life's copies to one slot arrive in number order: one ordered link to each leader.
4. In a group whose leader cannot change in the bound, an entry commits as it is appended.
5. A copy is sent again only while its number has no entry in the leader's log.
6. Where the bound has no lag (`Lag` off), the marks are read at the commit point. A copy that lags gives lower marks, which only move the cursor back. NoStop does need the lag, so `d-lag`, `d-lazy`, `d-twice-lazy`, `d-twice-gap` and the seeded runs have it. A lagging copy's applied point is taken at the read, anywhere from the process's last read (0 after a crash) to the commit point, and kept.

## The properties

| Name | What it says |
|---|---|
| `Once` | no number is committed twice at a slot |
| `Stand` | no output is both taken and refused |
| `Lost` | no life computes a cursor past a record with an output neither taken nor refused in a committed entry |
| `Handled` | no write is told `skipped`, the answer of a number with no entry |
| `Answer` | a repeat's kept answer is a committed entry |
| `NoStop` | where cuts go at most to the committed restart point, no process stops `expired` |
| `Ends` | a process starts at most `Lives + 1 + R` lives: its lives, one more in calm, and a jump for each cut. A loop of lives that never ends breaks it |
| DONE | TLC's deadlock check. A switch to calm may come in any state. After it nothing is lost, no group or process crashes and nothing is cut, and each process may start one more life. A calm state with no step left must have each output taken or refused, or, where cuts go anywhere, every process stopped |

**Reach checks.** Each says "the goal is never reached", and TLC must find it violated, so a model that does nothing cannot pass: `reach-jump` (a life jumps after `expired`), `reach-stop` (a life stops `expired`), `reach-fail` (a life ends with its copies spent), `reach-drop` (a leader change drops a taken write), `reach-both` (both processes run records at once), `reach-goal` (every output is done).

**Variants that must break:**

| Variant | The change | What breaks |
|---|---|---|
| `v-early`, `v-early-tail` | a done mark waits for no answer | `Lost`: with a copy lost, and with a leader change |
| `v-no-chain` | a copy names no number before it | `Handled`: a lost write's number is passed over, and the write made again is told `skipped` |
| `v-refuse-unlogged` | a first send's refusal on the row is not logged | `Stand` |
| `v-lag-stale` | at `expired`, the marks are read again from a copy that may lag | `NoStop` |

`v-no-chain` is what the product did in one case until the client's stream was mended: a write refused off its row left its number out of the chain of the next.

## Results

`sh run.sh` ends `ok derive model`; [results/run.txt](results/run.txt) has each line *(measured, 2026-12-28)*. The worlds:

| Bound | The world | Distinct states |
|---|---|---|
| `d-short` | one process, record 1 writes P and Q, record 2 P, one crash of the process | 1,130 |
| `d-apart` | record 1 writes P, record 2 Q | 508 |
| `d-two`, `d-full` | record 1 writes P twice, record 2 Q; `K` 4 and 2 | 826 each |
| `d-gap` | three records, the second with no write | 2,378 |
| `d-refuse` | record 2's write has a condition on the row, which flips once | 1,314 |
| `d-drop` | one copy lost | 550 |
| `d-cut` | cuts anywhere, so a life may stop | 982 |
| `d-tail` | a leader change in `b0` | 1,534 |
| `d-gap-tail` | `d-gap` with a leader change and a crash of the process | 30,195 |
| `d-lag`, `d-lazy` | `d-short` with copies that lag; done marks at any time | 3,486 each |
| `d-tail-lazy` | `d-tail`, done marks at any time | 1,664 |
| `d-twice`, `d-twice-lazy` | two processes; with done marks at any time and copies that lag | 1,118 and 2,784 |
| `d-twice-tail` | two processes and a leader change in `b0` | 54,981 |
| `d-twice-gap` | two processes, two lives each, three records, a crash, copies that lag | 4,217,752 |
| `d-three` | three processes | 33,720 |
| `w-derive` | two processes, three records, two leader changes anywhere, a loss, a flip, a crash, copies that lag | seeded, 4,210,776 checked |
| `w-derive-cut` | `w-derive` with cuts anywhere | seeded, 3,318,570 checked |

A seeded run is TLC's random simulation: 20,000 traces of at most 120 steps, each property checked on every state. It says nothing of the states it did not draw.

**Planted mistakes.** `sh run.sh mutants` plants each line of `mutants.txt` in a copy and looks for a bound that breaks, or a reach goal no longer reached. [results/mutants.md](results/mutants.md) has the list: 21 of 22 are caught, against a bar of 85 % (V5-46). The one missed, m27, tells every repeat the kept answer, also where its number has no entry. `Handled` says there is no such number here, so it changes nothing a bound can see *(reasoned)*.

## What it leaves out

- A second source slot. Each has its own streams and its own done mark, and nothing joins them *(reasoned)*.
- More than three records, three processes, or two leader changes.
- The real 256: `K` is small.
- Two names with one name part (the page's 2.3).
