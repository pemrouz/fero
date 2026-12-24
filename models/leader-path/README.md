# The leader path: the kernel's group beside a plain model, under real Raft

How it came to be: [the page before 2026-12-23](https://github.com/pemrouz/fero/blob/06104b4d/models/leader-path/README.md).

## The question and the verdict

**The question.** A leader judges writes against a log that runs ahead of its commits, while leaders change, links drop and app code runs calls. Does each copy still follow the rules, over the real Raft port? And how is a writer's order kept behind its own call, at what cost?

**The verdict.** This world ran four forms of the stream ("options"). The ranking fixed before the runs picked `ka-c1`. The owner took `kag-c0` (V5-44): while a writer's call runs, the leader refuses that writer's later asks to the same partition `retry` (`stream-numbers.16`). It costs more: such an ask is sent again until the call ends, and behind it the writer's asks to the slot's other partitions wait too, refused `gap`. But it keeps the order even after an answer of `unknown`.

The kernel builds `kag-c0`, and its group is now the one path this world runs. In the last whole record all 36,000 seeds were green, every minimum was met, all 30 plants that can run were caught, and the pick never broke the order, not even after `unknown`. That is seeded, not exhaustive. V5-44, V5-45, V5-47, V5-51 and V5-52 rest on this world.

**The world is alive**: it judges every change to the kernel. The kernel's [DESIGN](../../crates/kernel/DESIGN.md) has the judge's order (2.5), the plants' off forms (4.1, 4.2) and the runner (4.5).

## Words

- A **copy** is one server's replica of one group. An **ask** is a plain write or a call. A **writer** owns a stream of asks, numbered per slot.
- The **log end** is the state with every record in the copy's log applied. The **applied** state is behind it by the **tail**. The **overlay** holds log-end facts of keys with no place in the row store yet. The judge's **parts** are the tail's records in memory, so the apply need not read bytes.
- The **stand-in** plays the main thread: it takes, reads, listens and runs handlers. A **hand-in** is the writes of one handler turn, sent down to the leader.
- A **root call** names no row, so it has no slot and no stream.
- A **hole** is a number its writer gave up. To **rechain** is to name, from then on, the number before the hole. A **run stream** is the stream of one run of a handler (`stream-numbers.15`).
- A **definite** answer is any but `timeout`, `unknown`, `gap`, `retry`, `no-leader`, `moved` and a call's `skipped`.
- The **pick** is `kag-c0`. The **control** is `ka-c0`: the kernel with `stream-numbers.16` off, which breaks the order on purpose, to show the monitor can see it.

## The events

Code cites them by these ids. DESIGN 2.4 gives the kernel's input for each, and the [event tables](../../crates/sim/src/kernel_events.rs) hold E2 to E13 with no Raft.

| Event | What happens |
|---|---|
| E1 an ask comes | A copy that does not lead relays it once to the leader it knows, or answers `no-leader`. One relayed already is `moved`. A forward with no answer in time is `unknown` (`route-forward.3`). |
| E2 a call is taken | The stream check, a record of the take in the open batch, then the call goes up. A root call goes up at the server it reached. |
| E3 a hand-in comes | Dropped if the copy does not lead, or did not take the call in this term. Else E4 judges each write, by its own guard and in the slot leader's stream. The call is answered once all its writes commit. |
| E4 a write is judged | At the log end, in the order of DESIGN 2.5. `gap` and `retry` go back at once; any other refusal waits until the log end it was judged on commits. |
| E5 the append | The open batch gets the writer time and is proposed. For one Raft drops: DESIGN 2.7. |
| E6 the commit moves | Waiting answers go. Within one `Ready`, a change of leader comes before the answers of the entries it commits. |
| E7 an entry is applied | From parts if this copy appended it in this term, else from bytes. |
| E8 leadership gained | Before any judgement: start from the applied state and fold the tail from bytes. |
| E9 leadership lost | Waiting answers become `unknown`. The overlay, the parts, the open batch, the log-end marks and the running calls go. |
| E10 a former leader's tail is cut | No row changes. |
| E11 a follower applies | E7, always from bytes. |
| E12 a restart | Memory goes. The copy is built again from its log, with new sessions. |
| E13 the stand-in's turn | It takes, reads as of its last take, listens and runs handlers. Their writes come down one to three ticks late. |

**Decisions the code names.** Their numbers are apart from the events'.

- **E1.** A field remove of a row not there is a remove of nothing (`judged-writes.4`).
- **E5.** A server's own ask to a group it leads goes straight to that kernel, with no deadline. With one, a ring of waiting handlers would end in `unknown`, and `finish` could not see it (s13).
- **E6.** A dropped batch also answers `unknown` each call whose take or hand-in it held (`writer-judging.11`).
- **E9.** A relay waits 10 ticks for a write's answer, and for a call's as long as a client's call may take.
- **E11.** No copy of a call a leader took is sent again. A call no leader took can still be told `skipped`, when its late copy comes after its writer has passed the hole.
- **E12.** The mix makes no row that is a bare text: a field write in `data` 5 spreads its characters into fields.
- **E13.** A catch counts only on a seed that is green without the plant.
- **E15.** An ask has one deadline, counted from when it was made. No later copy moves it (`error-shape.3`).

## The world

- **Servers.** Three servers and two groups, each copy the ported `raft::RawNode` on a memory disk: election tick 10, heartbeat 1, pre-vote and check-quorum on. Raft's own forwarding of proposals is off, or a write would be logged with no judge. Each server's clock runs up to 30 ticks ahead.
- **Keys.** A group has 12 fixed keys in 10 partitions over 2 slots: 8 rows at depth 1, and 2 rooms of 2 rows at depth 2. New keys come beside them.
- **Clients.** Three, on endpoints chaos never crashes or cuts. Only the answer to an ask's latest copy counts. A write is sent again, with the same number, until a definite answer. A call past its deadline is told `unknown` by its own client, which rechains and never sends it again.
- **The mix.** 60 % whole-row sets, 10 % each of field writes, removes, new keys and calls. Half the writes carry the version the client last saw as a guard; one write in 50 carries a stale one.
- **Handlers.** Nine (`Method` in lead.rs), nested calls and a chain that comes back through the other group among them. One call in ten is a root call.

## The plain model

`lead_plain.rs` decides the same things another way, in lockstep. It shares no code with the kernel, `wire` or the adapter; [a test](../../crates/sim/tests/rules.rs) holds that.

It keeps rows as trees in a sorted map, with no places, overlay or parts. For each write it builds the judging copy's log end from scratch: the committed state, the copy's own log, then what the copy took earlier in its turn. It has its own codec for SHAPES's bytes.

## The monitors

Each panics with `monitor: <name>:` and has a test that shows it can fail.

| Monitor | What it holds |
|---|---|
| `judge` | each judgement equals the plain judge's: taken or refused, the code, the version, `current`, the mark |
| `append` | each batch's bytes equal the plain encoder's |
| `rows` | a copy's rows and tables equal the plain fold at each index: a digest each time, the whole store every 32nd |
| `gain` | the log end equals the plain fold of the copy's log, at a gain and after a dropped batch |
| `answers` | each answer equals the plain one, and none leaves before what it rests on commits. One step's answers are compared as a set, since their order is no promise (V5-61) |
| `guard` (I1) | a taken guard equals the row's committed version just before the write |
| `positions` (I2) | slot sequences rise |
| `streams` (I3) | each number is logged at most once, in order, and only holes are skipped |
| `time` (I4) | writer time never goes back |
| `raft` (I5) | one entry at each index, one leader a term |
| `current` (I6) | a conflict's `current` is the committed version it was judged on |
| `calls` | at most one run of a call has committed records, and a call answers only once all its writes commit |
| `order` | of two asks of a writer to one partition, every change of the first commits before any of the second. After a definite answer to the first, a break panics for the pick and counts for the control. After any other answer it only counts |
| `reads` | a read gives the row as of the last take |
| `mirror` | a listener's mirror, built from notices, equals the rows at the take |
| `finish` | at the seed's end every ask has its last answer, every handler has ended, and every copy equals the plain rows |

`rows` alone cannot see a judge's mistake: all copies apply one log, so they are wrong together.

## Schedules and chaos

A seed is 400 ticks, then a heal: every link up, every server up, and at most 200 calm ticks to settle.

| Configuration | What it is |
|---|---|
| `base` | Each tick: 2 % crash (3 to 12 ticks), 2 % cut (5 to 14). Loss of 5 % between servers, 2 % on client links; delays of 1 to 3 ticks; bursts of 1 to 4 asks. The rest are `base` with a change. |
| `lag` | Delays of 1 to 6 ticks, and committed entries held 0 to 3 steps before the apply. |
| `tail` | A leader with 3 or more entries not yet committed, while a follower is behind in applying, is crashed or cut for 25 to 40 ticks, at most once in 50. |
| `cut` | More and longer cuts. Once a seed the leader loses the other servers for 25 to 40 ticks while clients still reach it. |
| `links` | 10 % loss on client links, and timeouts of 6 to 10 ticks. |
| `calls` | 30 % calls, and bursts from server code, some of them two calls to one partition. |
| `free` | 20 % removes and 20 % new keys. |
| `listen` | A listener on each server, and 8 reads by key a take. |

Only plants run two more: `bytes` (`shape-rule.3`, V5-51) and `shapes` (`shape-rule.2`, V5-59). There a one-step field write draws bytes, or an array, half the time.

**Scripted scenarios.** Twenty calm runs in `SCENARIOS`, each made to reach one point. Ten make no call; Stage B lists them.

**The cost behind a call** is read on `call-behind`: in one turn a client makes a call that writes `p` twice, then writes to `p` and to `q`, another partition of the slot. The cost is the extra copies sent plus the extra commits waited for, over both writes. `kag-c0` reads 12, the control 0.

## The planted mistakes

A **plant** is one mistake switched on, to show a monitor sees it. Most are a kernel rule switched off by its id. The kernel's comments cite them by these names:

- **The judge reads the wrong state.** M1: the applied version. M1o: no overlay. M1p: the applied presence, for a remove. M1s: the applied slot sequence. M1m: the applied mark. G1: no presence at the log end.
- **A leadership change.** M2: a gain skips the fold. M2r: a gain skips the reset. X3: a loss keeps the log end. M3: an apply from parts kept across a lost leadership. D1: a dropped batch keeps its log end.
- **Rows.** X1: a new place takes its first record's version. X2: a key gets a second place. X7: an apply skips field writes. M6: a read gives the row as applied now. M7: a notice is dropped.
- **Writes and answers.** G2: a remove of nothing logs nothing. G3: a field write to a missing row is taken. X5: an answer before the commit. X6: a deposed leader answers done. s10: a repeat answered from an entry not committed.
- **Calls.** M5: a hand-in's guard is not checked. X4: a late hand-in is judged. s03: no record of the take. s04: a hand-in carries the call's stream and number. s15: a call answered at its handler's end. s19: no `retry` behind a live call.

Four switch nothing in the kernel. The client or the world makes them.

| Id | Breaks | The mistake | Runs on | Caught by |
|---|---|---|---|---|
| s01 | `stream-numbers.14` | no rechain after `unknown` | `links`; `call-unknown` | `finish` |
| s02 | `stream-numbers.14` | the rechain names one number too far back | `links`; `call-unknown` | `calls`, `streams` |
| s13 | `stream-numbers.15` | a run's asks go in the session's own stream | `calls`; `nested` | `finish` |
| s17 | `route-forward.3` | a relay answers `retry`, not `unknown`, so a taken call is sent again | `tail` | `calls` |

**Applies to.** s01 and s02 run on the pick and the control, s13 on the pick alone. Under the pick no monitor catches s17, so `lead-plants` does not run it, and `route-forward.3` rests on [call-stream](../call-stream/README.md). It is kept for the repeats count ((m) below), which it alone moves.

A row's configurations, scripts and monitors are written before its first run. Only the owner widens one after a run (V5-47).

## Coverage minima

A sweep must reach the hard states, or its green says little. `MINIMA` holds 31 floors, each over one configuration's 1,000 seeds, but one, which a script meets. A counter of asks counts asks made, not copies sent. Stage B lists the 19 that need no call. The other 12:

- `links`: calls answered `unknown` while their handler still ran (20); copies of a call answered `no-leader`, then taken by another server (10); rechains (50).
- `calls`: calls (5,000); late hand-ins dropped (20); nested calls finished (100); chains through the other group finished (50); root calls (200); handler writes to the other group (200); asks behind an unanswered call of their writer, to the same partition (200) and to another of the slot (200); a call answered `ok`, then a later ask to its partition committed after a leader change (10; the pick only).

## How a run is judged

Code cites the two readings by these names.

### Stage B: writes-only

The quick reading, for the pick alone. Each call a client draws becomes a whole-row set, and server code makes no asks. It asks for green on all eight configurations, the minima and scripts below, and T4's bar, 85 % of the ids caught, over the two tables of plants. The `calls` monitor compares nothing here, and `reads` only in `listen`.

**The minima: 19 of the 31.**

- `tail`: gains whose fold was not empty (300); earlier-term entries applied from bytes on a leader (300).
- `cut`: tails cut by a former leader (100); leaderships won again by a copy that cut its tail (30).
- `base`: judgements where a key's log-end version differs from its applied one (1,000); judgements of keys found only in the overlay (200); removes of nothing (100); field writes to a row not there, refused (50); guards on a key never written (50); stale-guard conflicts (100); applies from parts on a leader (10,000).
- `links`: repeats waiting on tail entries (50); `gap` refusals (50); late copies answered as repeats (100); relayed asks whose forward got no answer, answered `unknown` (10).
- `listen`: reads between takes (10,000); notices taken with a listener (10,000); windows with two records on one row (100).
- the scripted `transfer-drop`: proposals Raft dropped (1).

**The scripts: 10 of the 20**, those with no call and no free list: `lag-two-writes`, `new-key-tail`, `remove-tail`, `gain-fold`, `cut-and-replace`, `read-between`, `listen-window`, `answer-timing`, `field-97` and `transfer-drop`. Each must pass with no plant.

**The stage-B plants: 30 ids**, each switched off alone: the 17 that carry a plant above, then the 13 that carry none.

| Ledger id | The page's plants | Configuration | Scripts | Monitors |
|---|---|---|---|---|
| `writer-judging.1` | M1, G1 | `base` | `lag-two-writes`, `remove-tail` | judge, guard, current |
| `judged-writes.4` | M1p, G2 | `base` | `remove-tail` | judge, append, streams, finish, answers |
| `fold-all.2` | M1o | `base` | `new-key-tail` | judge, guard |
| `slot-sequence.1` | M1s | `base` | | judge, positions |
| `stream-numbers.4` | M1m | `links` | | judge, streams |
| `stream-numbers.8` | s10 | `tail`, counted only if reached | | answers, calls |
| `judged-writes.6` | G3 | `base` | `remove-tail` | judge |
| `writer-judging.2`, `.10` | X5 | `base` | `answer-timing` | answers |
| `writer-judging.3` | X6 | `tail` | `answer-timing` | answers |
| `writer-judging.5` | M2; M2r, X3 | `tail`; `cut` | `gain-fold`; `cut-and-replace` | judge, gain, guard |
| `writer-judging.11` | D1 | scripted only | `transfer-drop` | judge, gain |
| `row-store.1` | X1, X2 | `base` | `new-key-tail` | judge, guard, rows |
| `row-store.9` | M3 | `cut` | `cut-and-replace` | rows; a kernel fault naming `row-store.2` |
| `fold-all.1` | X7 | `base` | `field-97` | rows |
| `row-store.3` | M6 | `listen` | `read-between` | reads |
| `row-store.4` | M7 | `listen` | `listen-window` | mirror |

| Ledger id | Configuration | Monitors |
|---|---|---|
| `stream-numbers.5` | `base` | append, streams |
| `stream-numbers.6` | `links` | streams, order, judge |
| `stream-numbers.7` | `links` | judge, streams |
| `stream-numbers.9` | `links` | answers, rows |
| `client-sessions.7` | `base` | judge, append |
| `judged-writes.1` | `base` | guard, judge |
| `record-key.1` | `base` | positions, append, judge |
| `writer-time.3` | `base` | time, append |
| `batch-checksum.1` | `base` | append; a kernel fault naming `batch-checksum.1` |
| `row-store.2` | `base` | the `from-parts` minimum; CP4 |
| `row-version.1` | `base` | rows |
| `shape-rule.3` | `bytes`, counted only if reached | judge |
| `shape-rule.2` | `shapes` | judge |

**Not plantable on the kernel**: M2c, M2t, M4, s09 and s14. DESIGN 4.4 says why.

### Stage D: the page's record with the kernel

The whole record, with calls: the pick and its control. **Six conditions**:

1. Every seed is green: 1 to 1,000 of each configuration for each option, and for the pick 1,001 to 11,000 of `tail` and of `links`.
2. The pick's `order` count after a definite answer is 0.
3. Its count after any other answer is printed and judges nothing.
4. Every plant that can run is caught: 27 on kernel ids, and s01, s02 and s13.
5. All 31 minima are met.
6. The cost behind a call is recorded.

Beside them the 20 scripts are green, and T4's bar is met (DESIGN 4.2).

**Point 3: no copy of a call a leader took may be judged a repeat** (V5-52; (m) and (p) below).

**A vacuous pass is no pass.** A run fails when a minimum is missed, when a monitor compared nothing where it should, or when the control's `order` count in `calls` is 0. `mirror` is asked for only in `listen`. `raft` and `finish` keep no count.

**A catch** (DESIGN 4.5). Each configuration and each script of a row is a part. A part is caught when its first panic is a monitor of the row, or a kernel fault the row names; a row, when every part is. `row-store.2` is caught by its minimum: missed with the rule off, met with it on.

**A red seed** stops its shard of that configuration, and the run fails. Replay it by its number. The spec says who is wrong: the kernel, the plain model or the spec itself. The fix comes with a script of that schedule, and the whole record is run again.

**The frame of the kernel's record with calls**, by the letters code cites:

(b) **The rows with calls.** The record runs 34 ids: the 30 above, then four more. Seven rows change or are new:

| Ledger id | The page's plants | Configuration | Scripts | Monitors with calls |
|---|---|---|---|---|
| `stream-numbers.5` | s03 | `base`; `tail` | `late-hand-in` | judge, append, calls, streams, finish |
| `stream-numbers.8` | s10 | `tail` | `call-unknown` | answers, calls |
| `writer-judging.10` | X5, s15 | `base`; `calls` | `answer-timing` | answers, calls |
| `stream-numbers.12` | s04 | `calls` | | judge, calls, streams |
| `stream-numbers.13` | X4 | `calls` | `late-hand-in` | judge, calls, streams, answers |
| `writer-judging.9` | M5 | `calls` | `sell-race` | judge, guard |
| `stream-numbers.16` | s19 | `calls` | `call-behind` | order, judge |

(c) **The client's and the world's plants.** s01, s02 and s13 run by their rows above, with every kernel rule on.

(g) **The first count.** `lead-sweep` prints, for each configuration, the call asks judged a repeat; `lead-cover` sums them. It judges nothing, since the rules ask for some (decision E11), but a shard with no count fails.

(m) **The second count**: of those, the copies of a call a leader took. "Took" is read at its widest: any leader's judge, on any server, in any term, at any time in the seed, whether or not the take committed. So it is read at the seed's end.

(n) **What a cover refuses**: a shard file that does not end with the last line of a sweep of the option asked for, and a pick whose `order` count after a definite answer is above 0.

(p) **The second count judges.** Above 0 in any seed, it fails the cover: `FAIL lead repeats-taken`.

## What it found that still binds

- **Five facts are rules now.** A row's presence is a log-end fact (G1, `writer-judging.1`). A remove of nothing logs a record, or its writer's numbers break (G2, and G4 for a field: `judged-writes.4`). A field write to a missing row is refused (G3, `judged-writes.6`). A batch Raft drops leaves a wrong log end, so it is built again (`writer-judging.11`). A handler's asks need a stream of their own, or it waits behind the call that runs it (`stream-numbers.15`).
- **Rejected: `ka-c1`**, where the client waits. After `unknown`, a later write can land before the call's own change.
- **Rejected: `kbg-c0`**, which logs nothing when a call is taken. It needs one more rule to keep the order after `unknown`. **The runner-up's slow drain**: a long call holds back its writer's asks to the whole slot. Busy seeds settled in 200 calm ticks only once a call had one deadline (E15), and then more calls ended `unknown`.

## What it does not cover

- **Threads.** M6 and M7 have races this world cannot show. [rowstore-mark](../rowstore-mark/README.md) models M6's, and leaves the notices out.
- **A dropped batch in a seed.** Only `transfer-drop` drops one, and no call is in it. The rest of `writer-judging.11` rests on `crates/sim/tests/kernel_beside/`, whose seeds drop batches that hold calls and hand-ins, and on unit tests (the kernel's `calls.rs` and `hand.rs`).
- **Most of the write surface**: ops, batches, ttls, guards other than the version, marks, lapses, membership, and Node (links, routing, transfers).
- **What `crates/sim/tests/kernel_beside/` holds instead**: a judgement between a batch's seal and its place in the log; a listener that stops; a read of the whole table and its count; paths through arrays, bytes and inherited names.
- **`skipped` as fero's client reads it.** Here a call's `skipped` reads as `unknown`, there as `ok` (V5-45). The `calls` monitor has no clause on it.

**Still owed:**

- With `row-store.7` (slice 3): the free list, plant M4, the script `remove-add-write`, and two minima on `free`: places given to another key (100), and places held back because a judged record named them (10).
- With slice 4's code ([SURFACE](../../spec/SURFACE.md) 2.2, 5.1, 5.2, 7.2): the hold with its six planted mistakes and the step with its ten, each before its code; the guards of the `judge` configuration; and `absent-path` (`shape-rule.1`), which the plain model learns in the kernel's own change.
- Before a leader answers any code from 70 to 89: a resend refused outside the log and told `unknown` while an earlier copy is in flight ([server DESIGN](../../server/DESIGN.md) 7.2).
- A whole record. None has run since `shape-rule.2` got its row, only the plants (all caught) and short sweeps (all green).
- A record again if SHAPES question 34 gives a key's depth to its resource, since this world's keys change.

## How to run it

```sh
sh models/leader-path/run.sh                  # the whole record, into results/kernel/
WRITES_ONLY=1 sh models/leader-path/run.sh    # Stage B's reading, into results/writes-only-kernel/
cargo run -q --release -p sim-run -- lead tail 1 1000 --option kag-c0
```

[run.sh](run.sh) ends `ok leader-path` or `FAILED leader-path`. A record is one run at one commit, on a clean tree. [sim-run](../../crates/sim-run/README.md) lists the other modes.

## Files

| File | What it is |
|---|---|
| `lead*.rs` in [crates/sim](../../crates/sim/README.md) | the world; that page lists the files |
| [writes_only_page.rs](../../crates/sim/tests/writes_only_page.rs), [kernel_plants_page.rs](../../crates/sim/tests/kernel_plants_page.rs) | hold this page's minima, scripts and tables of plants to the code's |

In git at `06104b4d`: the study's own path (`crates/sim/src/lead_path.rs`; it left by V5-74) and the last records (`models/leader-path/results/`).
