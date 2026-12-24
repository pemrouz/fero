# The leader path: how a leader judges ahead of its commits

How it came to be: [the page with the world it ran in](https://github.com/pemrouz/fero/blob/f266ec3c/models/leader-path/README.md), and [the study's own page](https://github.com/pemrouz/fero/blob/06104b4d/models/leader-path/README.md).

## The question and the verdict

**The question.** A leader judges writes against a log that runs ahead of its commits, while leaders change, links drop and app code runs calls. Does each copy still follow the rules, over the real Raft port? And how is a writer's order kept behind its own call, at what cost?

**The verdict.** A simulated world of three servers, two groups and three clients ran four forms of the stream. The ranking fixed before the runs picked `ka-c1`. The owner took `kag-c0` (V5-44): while a writer's call runs, the leader refuses that writer's later asks to the same partition `retry` (`stream-numbers.16`). It costs more: such an ask is sent again until the call ends, and behind it the writer's asks to the slot's other partitions wait too, refused `gap`. But it keeps the order even after an answer of `unknown`.

The kernel builds `kag-c0`. In the last whole record, with the kernel in that world, all 36,000 seeds were green, all 30 plants that could run were caught, and the pick never broke the order, not even after `unknown`. That is seeded, not exhaustive. V5-44, V5-45, V5-47, V5-51 and V5-52 rest on it.

**The world is gone** (V5-78). What it held is held by three things that go further, each on its own height:

| What | Where |
|---|---|
| the judge, the streams, calls, gains, losses, drops, restarts, the apply and the take, against a plain model | [crates/sim/src/beside.rs](../../crates/sim/src/beside.rs); the kernel's [DESIGN](../../crates/kernel/DESIGN.md) 5.3 |
| each event below but E1, by hand, and each rule switched off | the [event tables](../../crates/sim/src/kernel_events.rs); DESIGN 5.2 |
| relays, clients, handlers and a writer's order behind a call, over real Raft with the product's own code | the full-stack world, [server DESIGN](../../server/DESIGN.md) 5 |

## Words

- A **copy** is one server's replica of one group. An **ask** is a plain write or a call. A **writer** owns a stream of asks, numbered per slot.
- The **log end** is the state with every record in the copy's log applied. The **applied** state is behind it by the **tail**. The **overlay** holds log-end facts of keys with no place in the row store yet. The judge's **parts** are the tail's records in memory, so the apply need not read bytes.
- A **hand-in** is the writes of one handler turn, sent down to the leader.
- A **root call** names no row, so it has no slot and no stream.
- A **hole** is a number its writer gave up. To **rechain** is to name, from then on, the number before the hole. A **run stream** is the stream of one run of a handler (`stream-numbers.15`).

## The events

Code cites them by these ids. DESIGN 2.4 gives the kernel's input for each.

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
| E13 the main thread's turn | It takes, reads as of its last take, listens and runs handlers. |

## The planted mistakes

The ledger's evidence cites them by these names. Each was one mistake switched on, to show that a check saw it.

- **The judge reads the wrong state.** M1: the applied version. M1o: no overlay. M1p: the applied presence, for a remove. M1s: the applied slot sequence. M1m: the applied mark. G1: no presence at the log end.
- **A leadership change.** M2: a gain skips the fold. M2r: a gain skips the reset. M2c and M2t: a gain folds in part. X3: a loss keeps the log end. M3: an apply from parts kept across a lost leadership. D1: a dropped batch keeps its log end.
- **Rows.** X1: a new place takes its first record's version. X2: a key gets a second place. X7: an apply skips field writes. M4: a place goes to another key too soon. M6: a read gives the row as applied now. M7: a notice is dropped.
- **Writes and answers.** G2: a remove of nothing logs nothing. G3: a field write to a missing row is taken. X5: an answer before the commit. X6: a deposed leader answers done. s10: a repeat answered from an entry not committed.
- **Calls.** M5: a hand-in's guard is not checked. X4: a late hand-in is judged. s03: no record of the take. s04: a hand-in carries the call's stream and number. s14: the slot leader's counter is forgotten. s15: a call answered at its handler's end. s19: no `retry` behind a live call.
- **The client and the relay.** s01: no rechain after `unknown`. s02: the rechain names one number too far back. s09 and s13: a run's asks go in the call's or the session's own stream. s17: a relay answers `retry`, not `unknown`, so a taken call is sent again.

## What it found that still binds

- **Five facts are rules now.** A row's presence is a log-end fact (`writer-judging.1`). A remove of nothing logs a record, or its writer's numbers break (`judged-writes.4`). A field write to a missing row is refused (`judged-writes.6`). A batch Raft drops leaves a wrong log end, so it is built again (`writer-judging.11`). A handler's asks need a stream of their own, or it waits behind the call that runs it (`stream-numbers.15`).
- **Rejected: `ka-c1`**, where the client waits. After `unknown`, a later write can land before the call's own change.
- **Rejected: `kbg-c0`**, which logs nothing when a call is taken. It needs one more rule to keep the order after `unknown`.
- **An ask has one deadline**, counted from when it was made (`error-shape.3`). With one a copy, a long call held back its writer's asks to the whole slot for too long.
- **The cost of `kag-c0`.** In one turn a client makes a call that writes `p` twice, then writes to `p` and to `q`, another partition of the slot. Over both writes, the extra copies sent plus the extra commits waited for come to 12.

## Still owed

Each goes to the plain model of [beside.rs](../../crates/sim/src/beside.rs), before or with the code it judges:

- With `row-store.7` (slice 3): the free list. The runs must see a place given to another key, and one held back because a judged record named it.
- With slice 4's code ([SURFACE](../../spec/SURFACE.md) 2.2, 5.2): the hold, with its six planted mistakes, and the step, with its ten.
- With `shape-rule.1` (SURFACE 7.2 item 13): `absent-path`.
- Before a leader answers any code from 70 to 89: a resend refused outside the log and told `unknown` while an earlier copy is in flight ([server DESIGN](../../server/DESIGN.md) 7.2).
- If SHAPES question 34 gives a key's depth to its resource, the runs' keys change.
