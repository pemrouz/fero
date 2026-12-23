# The stream behind a call

A model study for slice 1a's first task ([spec/NOTES](../../spec/NOTES.md) item 49). One TLA+ model. **Run on 2026-11-30 and 2026-12-01: the pick is `ka-c1`, the runner-up `kbg-c0`** (see Results). **The owner then took `kag-c0` (V5-44), and its one-line mistakes ran on 2026-12-02** (see "After the owner's answer"). **The reading for the run V5-44 still owes, DEV-03's 85 % on `kag-c0`, is fixed before that run** (see "The owed run"). No product code. A second model, [models/leader-path](../leader-path/README.md), runs the pick under the real Raft port before it stands.

Each claim below is marked: *(counted)* from the ledger or the record, *(checked)* by reading the file named or, after the run, by the model checker on every reachable state at the stated bounds, *(measured)* a time or a state count from a run, or *(reasoned)* argued and not run. Every section before Results was written before the run and says what was run and how it is judged; the model checked nothing there. Results says what the runs found.

## Words

- An **ask** is a plain write or a call. A **stream** is one writer's asks to one slot, numbered 1, 2, 3, ... (`stream-numbers.1`).
- A **writer** is what owns a stream. Here it is one of three things: a client's session; a server's own code, through the server's session; or one run of a handler (see "run stream" below).
- The **high mark** of a stream is the highest number taken from it, read at the leader's log end (`stream-numbers.4`). A copy of an ask names its own **number** and the **number before** it (`stream-numbers.2`).
- The **take rule**: the leader takes an ask only if `before <= high mark < number`. An ask at or below the mark is a **repeat**; one whose `before` is above the mark is refused **`gap`** (`stream-numbers.4`, `.6`, `.7`).
- A **partition** is what A-10 orders: a row, or a room of rows at `depth: 2`. A **slot** is one of the 4,096 hash buckets; it holds many partitions (API 1, the word table; `record-key.1`). A stream is per slot; the order promise is per partition.
- A **call** is an ask that runs a method. Its **handler** runs in JavaScript at the leader. Each write the handler makes to a slot of its own group comes down to the kernel as a **hand-in**, judged like any write with only the guard it carries (`writer-judging.9`, SHAPES 10.2).
- A **run** is one start of a handler at one leader, in one term. A leader keeps a **table of running calls**, per term.
- The **slot leader's stream** is P5's fourth kind of stream: every record the slot's leader writes for itself, numbered by the slot sequence ([probes/p5](../../probes/p5/README.md), "The one-number form", its table of writers).
- A **run stream** is a stream of one run. Every ask a handler makes through its server's session (a nested call, or a write to a slot its run's group does not hold) goes in it, numbered from 1. Only the candidates that need it have it (below).
- A **hole** is a number the writer made that will never be in the log for sure: a write refused outside the log, a call answered `unknown` and not sent again, or a call's old number after a retry took a new one.
- **Rechain**: after a call is answered `unknown` and not sent again, the writer's next copy of any later ask names the call's own "number before". The call's number becomes a hole.
- A **definite answer** is `ok`, `threw`, or a final refusal: any refusal but `gap` and `busy`, after which the writer sends again. A refusal changes nothing. `threw` keeps the writes made before the throw and goes out after they commit (`methods.10`; SHAPES 10.2 field 4). `unknown` and `skipped` are not definite.

## The question

Since V5-42 a call goes up to JavaScript and its handler's writes come down later. A plain write that the same writer sent behind the call is judged in Rust at once. So where does the call's number sit in its writer's stream, and when does it count? What must the client do? And which choice keeps both "each ask applied at most once" and the writer's own order, A-10: **one process's writes to one partition commit in the order it made them** (API 3.6 line 404; API 7 line 2438)?

NOTES 49 names two kernel ways: (a) take the call's number when the kernel takes the call, or (b) count it only at the call's end, so later asks wait. A review of NOTES 49 added a client way: the client sends no later ask to a partition while its own call to that partition is unanswered *(reasoned)*. This page models each of them, with the rules it needs, and fixes now how the result picks one.

Three ledger records stay "partial model:" until this model and the leader-path model have run: `stream-numbers.4`, `.6` and `.7`, on the ground of NOTES 49 *(checked: their evidence)*. `stream-numbers.1` is "partial model:" too, on E-48's ground, which these models do not change *(checked)*.

## Why a new model, and why P5 cannot answer it

- **P5 has no call** *(checked: probes/p5/OneNumber.tla, OneNumberDerived.tla)*. In P5 a copy is judged and its entry appended in one step, so a number is taken and its effect lands at once. A call's number can be taken at one moment and its writes land later, maybe after a leader change.
- **P5's client model has no stall check** *(checked: its README, "What is not checked")*. Every option here can stall a writer if a hole is not skipped, so this model has one.
- **A first search, in Python and not kept, pointed at the rules below.** It reused a call's number on retry, gave each handler one write, judged order over the whole slot, and answered a repeat before its entry committed. So it is not evidence here *(reasoned)*.

This model copies P5's abstract group and its take rule, and adds calls. P5's two models are not edited. They keep passing as they are.

## What is modelled

**The group.** P5's abstract Raft group *(checked: OneNumber.tla, `Commit`, `Crash`, `Revive`)*, with one change:

- `g0` holds slot X. A group is a log and a commit index.
- A leader change keeps the committed part and any prefix of the uncommitted tail. A dropped tail may come back with a later leader, until the next commit.
- **The change from P5.** P5's `Crash` needs a tail that is not empty and drops at least one entry of it. Here a leader change of `g0` may also keep the whole tail, and may happen with an empty tail. In P5 that did not matter, since a leader held nothing outside the log; here it does, since a leader change ends the runs and empties the leader's memory *(reasoned)*. It stays bounded by `MaxCrash`.
- **`Revive` is a leader change too**, as in P5, where it spends a crash. Both steps call one `LeaderChange`, which does everything below to the leader's memory.
- A second group `g1` exists only for the script whose handler writes to another group. It never changes leader.

**The leader's memory.** What the leader of `g0` holds outside the log, and loses at every leader change *(reasoned from ROWSTORE part 6 and `writer-judging.3`, `.5`)*:

- the table of running calls, this term's;
- the answers of calls that ended in this term;
- asks held in Rust, for the forms that hold.

At a leader change every run of the old term becomes a **stale run**. A stale run's handler goes on in JavaScript, since slice 1 has no `ctx.signal` (`methods.3` is slice 4). Its hand-ins to its own group are dropped. Its asks to other groups and its nested asks go out as asks. Every call that waited on the old leader may be told `unknown` (`writer-judging.3`).

**One process**, W, with one session and one life. W makes root asks by a script (below). W's server also leads `g0`, so the handlers of W's calls run there, and their nested asks and writes to `g1` go through W's server's session: in a run stream where the candidate has one. A restart takes a new session (`client-sessions.2`), which P5 already checked; this model leaves it out. W may lose its link and so get `unknown` for a call whose handler still runs at a live leader.

**Copies follow slice 1's rules.** These are the same for every candidate:

- **A write** may be sent again, as P5 allows: up to `C` copies, and, with no refusal outside the log in the world, a copy that a relay forwards twice (`MaxDup`, P5's room for writes) *(checked: OneNumber.tla, `forward.once`)*.
- **A call** is sent again only while no leader has taken a copy of it. That stands for a server that did not take it answering `no-leader` or `retry` (`route-smart.2`). A relay forwards a call's copy once (`client-sessions.14`). A relay whose forward gets no answer in time answers `unknown`, since it cannot know whether the leader took the copy (a new clause of `route-forward.1`, the same for every candidate). So in slice 1 no copy of a taken call is sent again, unless the client resends after `unknown` (the resend runs below).
- **The need probe s17** lifts the call rule: a call may be sent again after a leader took it, as a relay that answered `retry` would cause. It is run for every candidate, and says which candidates would need the relay's `unknown` (see "Planted mistakes").
- **Numbers.** An ask takes its stream number at its first send. For C0 that is when it is made. Under C1 an ask that waits in the client takes its number only when sent, so a later ask to another partition of the slot does not wait behind its number *(reasoned)*.
- **A copy sent again after `gap` or `busy`** names its number before afresh, from the numbers made and the holes at that send (`stream-numbers.6`: "sends again, in order, from the first lost one"). The model lets it be sent again only once something at the leader has changed since the refusal: the stream's mark, the live runs, or the term. A copy sent again before that would be refused again and change nothing. So a gap loop that can never end shows as a state where no calm step can run, which `NoStuck` sees *(reasoned)*.

**Hand-ins.** A handler step is one hand-in, judged and appended at once by the leader of its run's term. A hand-in is a first send and is never resent, so the model takes every hand-in as applied: a refusal outside the log would add nothing to a stream *(reasoned)*.

**Refusals.** A plain write's first send may be refused outside the log, when the world allows it (`client-sessions.7`), as in P5. A refusal on the row takes its number like an apply, which P5 checked; here every taken write is taken as applied *(reasoned: P5's `out` field changes no stream)*. `gap` and `busy` are answered at once: they are never final, since the writer sends again. Every other refusal waits for the log end it was judged on to commit (`writer-judging.2`).

**Timeouts.** In the world `part`, an ask that waits in the client (under C1) may fail `timeout` and is never sent (API 7, "Credit"). It takes no number.

**The scripts.** Each ask is to slot X unless named. `p` and `q` are two partitions of slot X. `r` is a row in `g1`. "Through W" means through W's server's session, in the run's stream where the candidate has one.

| Script | Asks, in the order W makes them | What it is for |
|---|---|---|
| `CP` | 1: a call on `p`; its handler writes `p`, then `p` again. 2: a plain write to `p` | the main case: a write behind a call to its own partition; a handler with two writes |
| `PCP` | 1: a plain write to `p`. 2: a call on `p`, writing `p` once. 3: a plain write to `p` | rechain after an earlier write, beside a refusal outside the log |
| `CPPq` | 1: a call on `p`, writing `p` once. 2: a plain write to `p`. 3: a plain write to `q` | another partition of the same slot, behind an ask that waits: whether a wait is per slot or per partition, and a timeout |
| `CC` | 1 and 2: calls on `p`, each writing `p` once | pipelined calls |
| `Nest` | 1: a call on `p`; its handler calls 2 through W and awaits it, then writes `p`. 2: a call on `p`, writing `p` once | a nested call on the same partition through the same session |
| `NestPipe` | 1 and 2: calls on `p`, made together. 1's handler writes `p`, calls 3 on `p` through W, awaits it, and writes `p` again. 2 and 3 each write `p` once | a nested ask beside another call of the same process to the same partition |
| `NestCross` | 1: a call on `p`. 2: a call on `q`, made together. 1's handler calls 3 on `q` through W and awaits it. 2's handler calls 4 on `p` through W and awaits it. 3 and 4 each write once | nested asks that cross two partitions |
| `Chain` | 1: a call on `p`; its handler calls 2 on `q` through W, awaits it, then writes `p`. 2's handler calls 3 on `p` through W and awaits it. 3 writes `p` once | a nested chain that comes back to the first partition through the same session |
| `CO` | 1: a call on `p`; its handler writes `p`, then `r` in `g1` through W. 2: a plain write to `p` | a handler write to another group |

## What is not modelled

- **Rows, values and guards.** Only numbers, order and answers. The leader-path model has rows and guards.
- **More writers in the slot.** Another writer's records only move the slot sequence *(reasoned)*.
- **Two servers' sessions.** W's handlers all run under one server's session. Two unrelated calls whose handlers call back through two servers can make a cycle of waits under a form whose wait or hold is keyed by a server's session alone *(reasoned: X's handler at server P1 calls `v` through P1, whose handler at P2 calls `u` through P2; Y's handler at P2 calls `u` through P2, whose handler at P1 calls `v` through P1; if each server's later ask waits behind its earlier call to the same partition, the four wait in a ring)*. With run streams every one of those asks has a writer of its own, so none waits. This model cannot show it; the leader-path model runs it as the scripted scenario `cross-trees` for every option.
- **Restarts, lapses, slot moves, floors.** P5 checked them on the same take rule, and a move carries the table as it is *(checked: P5's README)*. Floors only bound memory (P5's probe x01), so every answer is kept.
- **Once names and the `#calls` claim.** Slice 3's once-names model owns them.
- **A root call.** It has no slot, so no stream (SHAPES 7.5 field 12). Nothing guards its copies in slice 1. The client sends one copy only and never resends it, so no copy can run twice *(reasoned)*. Its handler's writes are all asks, since no group's kernel took the call; the leader-path model counts runs per root call.
- **Answer stages, app rules and their hold** (slice 4), **real Raft** (the leader-path model).

## The candidates

A candidate is a kernel side, a client side and a rule for what follows an `unknown`. Each gets every rule it needs to be as strong as it can be. Lines that hold a rule in the model are marked `@rule <ledger id>`, or `@rule new:<name>` for a rule the ledger does not hold yet, as models/founding first did *(checked: its README)*.

### The kernel side

| Name | When the call's number counts | What a later ask of the same writer meets while the call runs | Its own rules |
|---|---|---|---|
| **K-a** | When the kernel takes the call. A record with no change, holding the call's stream and number, goes in that step's batch: the **take record** | the take rule as it is: taken at once | the take record (`new:call.take`) |
| **K-a-gap** (added here) | at take, as K-a | an ask to the same partition, while a run of that writer's call to it is live in this term, is refused **`busy`**: it changes nothing and the writer sends it again | `new:call.take`, `new:call.busy`, `new:run.stream` |
| **K-a-hold** (added here) | at take, as K-a | such an ask is held in Rust until that run ends, then judged. Held asks drop at a lost leadership and are answered `no-leader`, since they were never taken | `new:call.take`, `new:call.hold`, `new:hold.drop`, `new:run.stream` |
| **K-b-gap** | At the call's end. An **end record** with no change holds the number | an ask to the slot names the call's number as its number before, so it is refused `gap` (`stream-numbers.6`) until the end record is in the log end | `new:call.end`, `new:run.stream`, `new:call.cancel` |
| **K-b-hold** | at the call's end, as K-b-gap | held in Rust and judged right after the end record; held asks drop at a lost leadership, as for K-a-hold | as K-b-gap, plus `new:call.hold`, `new:hold.drop` |

- **Per partition and per slot.** K-a-gap and K-a-hold name the partition. But the stream is per slot, so a later ask to another partition of the slot names the refused or held ask's number as its number before, and is refused `gap` until that ask is taken. K-b forms wait per slot directly. Only a client wait with numbers taken at the first send waits per partition *(reasoned)*. The model shows which: the world `part`.
- **A K-b run whose end record cannot be taken.** After a rechain, the stream's mark can pass a running call's number. The run then ends with no end record, and its call has no answer to give: its caller already holds `unknown`. `new:call.cancel` ends such a run as soon as the ask that names a "before" below its number is taken, so its later hand-ins never land after that ask.
- **Why the two added forms.** K-a-hold and K-a-gap keep order on the kernel side with a logged take, in case every K-b form fails. K-a-gap is the cell the stream report's grid left empty: number at take, a later ask refused while the run is live *(reasoned)*.

### The client side

| Name | Rule | Its own rules |
|---|---|---|
| **C0** | sends each ask at once, as v4 does | none |
| **C1** | a writer sends no later ask to a partition while its own earlier call to that partition is unanswered; any answer, `unknown` included, ends the wait | `new:client.wait`; `new:run.stream`; `stream-numbers.1` reworded so that numbers rise in the order of first sends, which is the order made within a partition |

### Why run streams, and the form they replace

The form first decided for C1 let a writer's ask pass the wait only if it was made inside the waiting call's own handler. That form stalls *(reasoned)*:

- **`Chain`**: ask 3 is made inside 2's handler, not 1's, so it waits behind 1. But 1 awaits 2, and 2 awaits 3.
- **`NestPipe`**: ask 3 is made after call 2 and not inside 2's handler, so it waits behind 2. But 2 waits behind 1, and 1 awaits 3.
- **`NestCross`**: 3 waits behind 2 and 4 waits behind 1. But 1 awaits 3 and 2 awaits 4.

K-a-hold and K-a-gap stall the same way if the exemption is a field naming the call the ask was made in. A field naming the whole tree of calls would end the three stalls inside one process, but not the cycle across two servers' sessions in "What is not modelled".

So every form that waits or holds puts a run's asks in a run stream of its own. Each run is then a writer of its own: its asks never wait behind the calls of the code that called it, and they keep their own order among themselves. K-b forms need it in any case. K-a with C0 does not get it, since nothing in it waits. The first form stays in the model as the planted mistake s09, and "no exemption at all" as s13, so the run shows what each costs.

### The rules every candidate has

| Rule | In the model | Record it touches |
|---|---|---|
| **The handler's stream.** A hand-in never carries the call's number. A hand-in to a slot of the run's own group goes in the slot leader's stream, numbered by the slot sequence and built again at a gain. Any other ask a handler makes goes through its server's session: in its run stream, or in the session's own stream for K-a with C0 | `new:hand.stream` | `stream-numbers.1` names a third kind of writer |
| **A stale run's hand-ins are dropped.** A hand-in for a call that is not in this term's table is dropped | `new:hand.late` | none holds it today: `writer-judging.3` names only the answers |
| **A leader change answers `unknown`.** Every call waiting on that leader may be told `unknown` | `writer-judging.3` | none |
| **A call answers after its records commit.** `ok` goes out once the run has ended and each of its records has committed: its hand-ins, its asks to other groups, and its take or end record | `writer-judging.10` | none |
| **A copy of a running call waits** for that run's answer, through the table of running calls. Written only if shown needed (s06) | `new:call.table` | none holds it today: `stream-numbers.8` as written would answer such a copy `skipped` |
| **A repeat of a call with no kept answer.** It waits for the call's record to commit, then answers `skipped`; the caller reads `skipped` on a call as `unknown`. The reading is written only if shown needed (s18) | `stream-numbers.8` for the wait; `new:call.skip` for the reading | `stream-numbers.8` |
| **Rechain** (the default after `unknown`; see below) | `new:number.rechain` | `stream-numbers.2` |
| **A retry takes a new number**, when the world turns `Retry` on | `new:retry.number` | `methods.11` (slice 4) |
| **A relay that gets no answer answers `unknown`** | the copy rules above | `route-forward.1` |

Today's rules the model keeps as they are: `stream-numbers.4` (`take.before`, `take.above`, `read.logend`), `stream-numbers.5` (`mark.entry` for writes), `stream-numbers.7`, `slot-sequence.1` (`stamp.next`), and `client-sessions.1`, `.7` and `.14` (`recv.latest`, `first.only`, `forward.once`), as P5 holds them *(checked: P5's marked lines)*. A copy's answer changes an ask's state only if the copy's number and copy number are the ask's latest (`recv.latest`), so a late copy of a call's old number never answers its retry.

### After `unknown`: rechain or resend

`methods.11` (slice 4) says a call with neither `once` nor `retry` "answers unknown and is not sent again"; API 7 says the same for a call whose server dies (line 2497) *(checked)*. Slice 1 has no such rule. So the model runs two ways:

- **rechain** (the default): the call is not sent again; its number becomes a hole;
- **resend**: the client sends one more copy with the same number, then rechains if that copy too is answered `unknown`. This would change what `methods.11` and API 7 promise.

### The combinations run

| Candidate | Kernel | Client | Holds in Rust |
|---|---|---|---|
| `ka-c0` | K-a | C0 | no |
| `ka-c1` | K-a | C1 | no |
| `kag-c0` (added here) | K-a-gap | C0 | no |
| `kah-c0` (added here) | K-a-hold | C0 | yes |
| `kbg-c0` | K-b-gap | C0 | no |
| `kbh-c0` | K-b-hold | C0 | yes |
| `kbg-c1` | K-b-gap | C1 | no |
| `kbh-c1` (added here) | K-b-hold | C1 | yes |

Each runs with rechain on every world, and with resend on its resend runs. K-a-gap and K-a-hold are not run with C1: their kernel side already keeps the order, so C1 would only add a record and a wait *(reasoned)*.

## How new rules are counted

The first tie-break counts new ledger records. One test, the same for every rule of every candidate:

- **A rule counts 1** if a planted mistake can switch it off on its own and no record's sentence holds it as written today. **It counts 0** if a record's sentence holds it as written, or if it replaces a record's rule rather than adding one.
- No rule rides in an old record's sentence for free: V5-25 item 3 says the budget cannot be met by packing rules together *(checked: DECISIONS V5-25)*.
- **A rule not shown needed.** A rule whose planted mistake no required property catches, on any required world of the pick's way after `unknown`, is not shown needed (V5-40 item 3). It is not written, and counts 0. Two kinds of rule are written all the same, and the reading says which of them were not shown needed: a candidate's defining rules (`call.take`, `call.end`, `call.busy`, `call.hold`, `client.wait`), since switching one off makes another candidate, not a mistake; and the rules decided before this step (the handler's stream, the drop of a stale run's hand-ins, rechain, a retry's new number). The table of running calls is not among them: a copy of a call a leader took reaches a leader only when the client resends or a relay answers `retry`, which slice 1 does not do, so it is written only if shown needed.
- **The test is fixed now; the numbers are not.** After the second reader, the count is made again from the final model's `@rule new:` lines with this test, for every candidate alike.

The table, as the rules stand before the run *(reasoned)*:

| Rule | Candidates | Its planted mistake | The sentence that holds it today | Count |
|---|---|---|---|---|
| `hand.stream` | all | s04, s14 | none: `stream-numbers.1` names two kinds of writer | 1 (L2) |
| `hand.late` | all | s07 | none | 1 (L2) |
| `call.table` | all | s06 | none | 1 (L2) if shown needed |
| `call.skip` | all | s18 | none | 1 (L2) if shown needed |
| `number.rechain` | all, under rechain | s01, s02 | none: `stream-numbers.2` skips only refusals outside the log | 1 (L2) |
| `retry.number` | all | s05 | none | 1 (L4, slice 4) |
| the relay's `unknown` | all | s17 (a need probe) | none: `route-forward.1` does not say | 1 (L1) |
| the commit before a call's answer | all | s15 | `writer-judging.10`, "every entry they rest on" | 0 |
| the wait before a repeat's `skipped` | all | s10 | `stream-numbers.8`, as P5's `dup.committed` | 0 |
| `call.take` | K-a, K-a-gap, K-a-hold | s03 | `stream-numbers.4` and `.5` with a call read as an ask, as NOTES 49 reads the stream ("a call is in its writer's stream too") | 0 |
| `call.end` | K-b forms | s03 (its K-b form) | none: NOTES 49 says (a) keeps the stream table as it is, and (b) moves the mark later | 1 (L2) |
| `run.stream` | all but `ka-c0` | s13, s09 | none | 1 (L2) |
| `client.wait` | C1 | s08 | none | 1 (L4) |
| numbers by first send | C1 | none: it replaces `stream-numbers.1`'s "in the order it makes them", and keeps that order within a partition | `stream-numbers.1`, reworded | 0 |
| `call.busy` | K-a-gap | s19 | none | 1 (L2) |
| `call.hold` | K-a-hold, K-b-hold | s20 (K-a-hold; for K-b-hold, no hold is K-b-gap) | none | 1 (L2) |
| `hold.drop` | K-a-hold, K-b-hold | s12 | none: `writer-judging.3` names entries, and a held ask has none | 1 (L2) |
| `call.cancel` | K-b forms | s11 | none | 1 (L2) if shown needed |

So, before the run, each candidate's own rules come to *(counted from the table)*:

| Candidate | Its own new records | With rules not yet shown needed |
|---|---|---|
| `ka-c0` | 0 | 0 |
| `ka-c1` | 2 (`run.stream`, `client.wait`) | 2 |
| `kag-c0` | 2 (`run.stream`, `call.busy`) | 2 |
| `kah-c0` | 3 (`run.stream`, `call.hold`, `hold.drop`) | 3 |
| `kbg-c0` | 2 (`call.end`, `run.stream`) | 3 with `call.cancel` |
| `kbh-c0` | 4 | 5 |
| `kbg-c1` | 3 | 4 |
| `kbh-c1` | 5 | 6 |

The rules every candidate has add 3 to 5 records to L2 and 1 to L1 in slice 1, and 1 to L4 in slice 4, whichever is picked *(counted)*. With the leader-path model's own findings (G3 and the dropped proposal, on that page), L2 then passes its cap of 115 and slice 1 its cap of 275, for every pick *(counted: L2 holds 112 today and slice 1 holds 270)*. Slice 4 reaches its cap of 152 *(counted: it holds 151)*. So a budget card goes with any pick (see "When a card goes").

## The model's steps

One module, `CallStream.tla`, with the candidate as constants. `CallStreamLive.tla` adds the tag the stall check needs, as models/founding does *(checked: its `SettingsLive.tla`)*.

| Step | What it does |
|---|---|
| `Send(a)` | W sends a copy of ask `a`: the first send takes the next number of its writer's stream; every copy names `before` afresh from the numbers made so far minus the holes. Under C0, root asks go in script order, so numbers follow the order made (`stream-numbers.1` as written). Under C1 the wait applies, and root asks go in script order within a partition; an ask to another partition may go first, which is what makes the wait per partition. A nested ask goes only when its handler reaches it. A call is sent again only as "Copies follow slice 1's rules" allows. A copy refused `gap` or `busy` is sent again only once something at the leader has changed |
| `Deliver(m)` | the leader of `g0` judges a copy, by the candidate's kernel side: take, repeat, `gap`, `busy`, hold, or a refusal outside the log. A taken call starts a run. A delivery may keep a write's copy for one more arrival, within `MaxDup`, only when no refusal is outside the log (`forward.once`) |
| `Hand(r)` | run `r` makes its next handler step: a hand-in, an ask to `g1`, a nested ask, or the end. A stale run's hand-ins are dropped |
| `Release` | (the forms that hold) a held ask is judged once the live run it waits on has ended. Only a live run's end releases its held asks |
| `Answer(a)` | a call's answer `ok`, once its run ended and each of its records committed; a write's answer, once its entry committed (P5's `Learn`) |
| `ToldUnknown(a)` | a call that waited on a leader that changed is told `unknown` |
| `LinkLoss(a)` | W loses its link and tells itself `unknown` for a call, while the call may still run (at most `MaxLoss` times) |
| `Again(a)` | after `unknown`: under rechain the number becomes a hole; under resend, one more copy with the same number; with `Retry`, a new ask with a new number |
| `Timeout(a)` | (world `part`) an ask waiting in the client fails `timeout`; it was never sent and has no number |
| `Commit(g)`, `LeaderChange` | P5's group steps; `LeaderChange` is both `Crash(g0)` and `Revive(g0)`, and makes every run stale, drops held asks and kept answers, and lets each call that waited on the old leader be told `unknown` |
| `DeliverOther(m)` | the leader of `g1` takes an ask by the take rule |

## The properties

Safety properties are invariants on every reachable state. A failure of any of them drops the candidate.

| Name | What it says | It serves |
|---|---|---|
| `Once` | no (stream, number) is committed twice, in any stream, the slot leader's and the run streams included | `stream-numbers.7`; F-02 |
| `InOrder` | each of W's streams has rising committed numbers in log order, and the numbers it skips are holes | `stream-numbers.4`, `.6` |
| `SlotSeq` | the slot's positions are 1, 2, 3, ... with no repeat | `slot-sequence.1` |
| `OneRun` | without `Retry`, at most one run of each call has a committed record in the call's own group | `methods.11`'s "neither"; API 3.8 |
| `OneRunPerNumber` | with `Retry`, at most one run of each (call, number) has a committed record in its own group. It takes `OneRun`'s place in the worlds with `Retry` | a retry's new number |
| `OkTrue` | a call told `ok` got it from a run that made every step, each of whose records is committed in its group; a write told `ok` is committed | `writer-judging.10`; API 3.8 line 508 |
| `NoFalseSkip` | an ask told `skipped` has its number in the committed log, and no run of it is live at the leader | `stream-numbers.8` |
| `NoStuck` | a state where no calm step can run is a finished state (`~ENABLED Calm => Finished`). A finished state: every ask has its last answer, no run is live, nothing is held, every entry is committed | the client stall check P5 lacks |
| `CanFinish` | from every judged state, calm steps alone reach a finished state; under `Retry`, a retried call ends `ok`. Checked on the graph TLC writes, as models/founding's "always can finish" | `stream-numbers.6` ("sends again ... from the first lost one"); NOTES 49 |
| `NestDone` | on the scripts with nested asks, `CanFinish` holds: every nested call finishes | the nested case |

Order is recorded in its own runs, never beside the safety properties, since TLC stops at the first property that fails:

| Name | What it says | It serves |
|---|---|---|
| `O1Def` | for every writer `W`, every partition `x`, and every two asks `a1` and `a2` of `W` to `x` where `W` made `a1` first: if `a1` has a definite answer, every committed change of `a1` in `x` comes before every committed change of `a2` in `x`. **Required** | A-10 (API 3.6 line 404; API 7 line 2438) |
| `O1All` | the same, with no condition on `a1`'s answer. **Recorded, not required** | how often order breaks after `unknown` |
| `OtherOnce` | without `Retry`, a call's writes to `g1` come from at most one run. **Recorded, not required** | an `ok` call whose write to another group lands twice |

- A change of a call is a hand-in of any of its runs; a change of a write is the write itself. A take or end record changes no row and is not a change. A nested call's changes are its own, under its own writer.
- "Made first" is the order the writer made its asks, as A-10 says, not the order they were sent.
- **Reading A-10 by writer.** A-10 says "one process". Here a server's handler runs are writers of their own. So a run's asks keep their own order, but are not ordered with the asks of the code that called the handler, or with the server's other code. The reading binds every candidate alike. Read by process, with either exemption tried here, every form that waits or holds stalls (s09, s13, and the scenario `cross-trees`), and K-a with C0 breaks order in any case *(reasoned; the runs will show it)*.
- **Reading A-10 after `unknown`.** `O1Def` is required only after a definite answer; `O1All` is recorded. NOTES 49's own sentence carries no such condition *(checked)*. It is the builder's reading of A-10: after `unknown` a call may still be running, and fero does not wait for it. If another survivor keeps `O1All` on a world where the pick breaks it, a card goes ("When a card goes to the owner"); else STATUS and the weekly note say so with the pick.

## Planted mistakes

Three kinds. A catch counts only by a property that holds on the unplanted model for that candidate and world, so a candidate that already fails a property cannot catch a mistake with it.

**Named stream plants.** Each is a one-line change on a marked line. Each must be caught by a property in its row, on at least one world, for every candidate it applies to that survives stage 1 (below).

| Id | Applies to | The mistake | Must be caught by |
|---|---|---|---|
| s01 | all, under rechain | no rechain: after `unknown` the next ask names the call's number | `NoStuck` or `CanFinish` |
| s02 | all, under rechain | rechain names one number too far back | `NoFalseSkip` or `InOrder` |
| s03 | all | the number kept only in memory: the mark moves, with no take record (K-a forms) or no end record (K-b forms) | `InOrder`, `OneRun` or `NoFalseSkip` |
| s04 | all | a hand-in carries the call's stream and number, and is judged by the take rule: it is a repeat and is dropped | `OkTrue` |
| s05 | all, with `Retry` | a retry reuses the call's number | `CanFinish` (`retry-live`) or `OneRunPerNumber` |
| s07 | all | a stale run's hand-ins are judged by a later leader | `OneRun` (resend runs) |
| s08 | C1 | no client wait | `O1Def` |
| s09 | C1, K-a-gap, K-a-hold | the first form: a run's asks go in the session's own stream, and pass the wait or hold only if made inside the waiting call's own handler | `NoStuck` or `NestDone` (`Chain`, `NestPipe`, `NestCross`) |
| s10 | all | a repeat answered from an entry that has not committed | `NoFalseSkip` |
| s12 | K-a-hold, K-b-hold | held asks kept across a lost leadership: they wait on a run that is stale, which no live run's end releases | `NoStuck` |
| s13 | all but `ka-c0` | no run stream and no exemption: a run's asks go in the session's own stream | `NoStuck` or `NestDone` (`Nest`) |
| s14 | all | the slot leader's stream numbered by a counter that starts again at each term. It shows only that `Once` reads that stream: hand-ins are never resent, so a repeated number there harms no user *(reasoned)* | `Once` |
| s15 | all | a call answered at its handler's end, before its records commit | `OkTrue` |
| s19 | K-a-gap | no `busy`: a later ask is taken while the run is live | `O1Def` |
| s20 | K-a-hold | no hold: a later ask is judged while the run is live | `O1Def` |

**Need probes.** Each switches off a rule that a candidate carries only if it is needed. A probe that is caught shows the rule needed, and it counts; one that is not caught shows it is not, and it is not written ("How new rules are counted"). A need probe that is not caught does not make the model too weak.

| Id | Applies to | What it switches off | Caught by |
|---|---|---|---|
| s06 | all | the table of running calls: a copy of a running call is judged as if no run were live | any safety property, on the pick's way after `unknown` |
| s11 | K-b forms | the cancel rule | any safety property |
| s17 | all | the relay's `unknown`: a call may be sent again after a leader took it, in the world `dup` | any safety property |
| s18 | all | the caller reads `skipped` on a call as `ok` | `OkTrue` |

**One-line mistakes on every marked line**, of the study's kinds (DEV-10 d): drop a guard, flip `<` and `<=`, drop or weaken an update, read the wrong place. DEV-03 asks that 85 % be caught; each one not caught is explained, as P5 and models/slot-move do *(checked: their "Planted mistakes")*. They run on the pick and the runner-up only (stage 4).

## Bounds

**Constants.** `Kernel` (`"Ka"`, `"Kag"`, `"Kah"`, `"Kbg"`, `"Kbh"`), `Client` (`"C0"`, `"C1"`), `AfterUnknown` (`"rechain"`, `"resend"`), `Script` (the nine above), `C` (copies of one ask), `MaxCrash` (leader changes of `g0`), `MaxDup` (write copies a relay forwards twice), `MaxLoss` (link losses), `Retry`, `Door` (a first send may be refused outside the log), `Timeout` (a waiting ask may time out).

**The worlds.** Each candidate runs every world. A world's constants are the same for every candidate.

| World | Script | `C` | `MaxCrash` | `MaxDup` | `MaxLoss` | `Retry` | `Door` | `Timeout` | What it shows | Distinct states, estimated |
|---|---|---|---|---|---|---|---|---|---|---|
| `core` | `CP` | 1 | 0 | 0 | 0 | no | no | no | the plain run; O1 with no fault | under 10,000 |
| `crash` | `CP` | 1 | 2 | 0 | 0 | no | no | no | a leader change inside a call; a dropped tail that comes back; a `Revive` | 200,000 to 800,000 |
| `dup` | `CP` | 2 | 1 | 1 | 0 | no | no | no | a write's copy delivered twice; a call's copy sent again before any take | 300,000 to 1,000,000 |
| `loss` | `PCP` | 1 | 1 | 0 | 1 | no | yes | no | a lost answer while the handler runs; rechain after a write and a refusal outside the log | 100,000 to 500,000 |
| `retry` | `CP` | 1 | 1 | 0 | 1 | yes | no | no | a retry with a new number | 50,000 to 300,000 |
| `part` | `CPPq` | 1 | 1 | 0 | 1 | no | no | yes | another partition of the slot behind a waiting ask; a timeout | 100,000 to 500,000 |
| `pipe` | `CC` | 1 | 1 | 0 | 0 | no | no | no | pipelined calls | 50,000 to 300,000 |
| `nest` | `Nest` | 1 | 1 | 0 | 0 | no | no | no | a nested call through the same session | 20,000 to 200,000 |
| `nest-pipe` | `NestPipe` | 1 | 1 | 0 | 0 | no | no | no | a nested ask beside a pipelined call | 100,000 to 600,000 |
| `nest-cross` | `NestCross` | 1 | 1 | 0 | 0 | no | no | no | nested asks across two partitions | 100,000 to 600,000 |
| `chain` | `Chain` | 1 | 1 | 0 | 0 | no | no | no | a chain back to the first partition | 50,000 to 400,000 |
| `other` | `CO` | 1 | 1 | 0 | 0 | no | no | no | a handler write to another group | 50,000 to 300,000 |

In the nested worlds each call is sent once, so a run stream per run is a run stream per call there; a call runs twice only in the resend runs *(reasoned)*.

**Other runs**, all with the same constants for every candidate:

- **Resend runs**: `rs-crash` (`CP`, `C` 2, `MaxCrash` 1, `MaxLoss` 1), `rs-loss` (the world `loss` with resend) and `rs-other` (`CO`, `C` 2, `MaxCrash` 1, `MaxLoss` 1, with `OtherOnce` recorded).
- **Live runs**, which write the state graph for `CanFinish`: `live` (`CP`, `C` 1, `MaxCrash` 1, `MaxLoss` 1), `nest-live` (the world `nest`), `chain-live` (the world `chain`) and `retry-live` (the world `retry`). A live run over 300,000 states is cut as below; models/founding's largest live graph had 75,010 *(checked: its `h-live`)*.
- **Order runs**: `O1Def` on every world, `O1All` on every world with `MaxCrash` or `MaxLoss` above 0.

**How the estimates were made** *(reasoned from P5's measured counts)*. P5's `OneNumber` has the same group and take rule. With 2 or 3 writes it measured 16,849 states (`movedoor`: 2 writes, 2 copies, 1 leader change) to 595,277 (`lost`: 3 writes, 2 copies, 2 leader changes, 1 copy twice) and 7,643,766 (`big-lost`: 3 copies) *(checked: P5's table)*. Copies cost the most there: one more copy a write took `restart` from 56,952 to 12,787,024 states. So here only `dup` and the resend runs send 2 copies. A run of `CP` holds about 4 records against P5's 3, and each handler step adds one point where steps interleave. The nested scripts hold three calls, but each with one or two steps and one copy.

**How long** *(reasoned)*. P5 ran at about 14,500 distinct states a second with 2 workers on this box *(measured once to calibrate, not kept: P5's `lost`, 595,277 states in 41 s)*; P5, models/slot-move and models/founding ran at 6,700 to 48,000 *(checked: their tables)*. This model's states are larger, and `NoStuck` checks whether a calm step is enabled at every state, so take 5,000 a second. A candidate's twelve worlds then hold about 1 to 6 million states *(counted from the table)*, so stage 1 for eight candidates takes about 15 to 80 minutes with two runs side by side of 2 workers each on a 4-core box; stage 2 runs only for survivors. Time is recorded, not judged; each run must end within `LIMIT`. The real rate is measured at the first checkpoint and this estimate is made again there.

**If a world is bigger than this.** The first run records each world's real count. A world over 3,000,000 states or `LIMIT` is cut by one unit of a fault it does not exist for, in this order: copies, then leader changes, then link losses. A world is never cut below the fault named in "What it shows". `crash` keeps `Revive` and a comeback with 2 changes. A cut changes the world's constants, so it applies to every candidate alike, and it is recorded with the counts before and after. No world moves out of the required set.

**Big bounds, optional.** `big-crash` (`CP`, `C` 2, `MaxCrash` 2), `big-dup` (`CP`, `C` 2, `MaxCrash` 2, `MaxDup` 1) and `big-cpc` (asks: a call on `p` writing `p` twice, a write to `p`, a call on `p` writing `p` once; `MaxCrash` 1). A failure found there counts as a failure. A run that does not finish counts for nothing.

## Reach checks

A model that can do nothing is safe. So each property's premise must be reachable. Each check is written as "the premise is never reached"; TLC must find it violated *(the house's way: P5, models/slot-move, models/founding)*.

| Check | Premise | It shows the premise of | Applies to |
|---|---|---|---|
| `r-ok` | every ask answered `ok`, after a leader change (`crash`) | `OkTrue`, `InOrder` | all |
| `r-o1` | a call on `p` answered `ok`, and a later ask of W to `p` committed a change (`core`) | `O1Def` | all |
| `r-o1-fault` | the same, with the later ask committed after a leader change that came after the call was taken (`crash`). A leader change during the run itself makes the run stale, so its call is never answered `ok` *(reasoned)* | `O1Def` under faults | all |
| `r-unknown` | a call answered `unknown`, and W's next ask to slot X committed (`loss`) | rechain; `InOrder`'s holes | all |
| `r-revive` | a run made stale by a `Revive` (`crash`) | the leader change | all |
| `r-back` | a hand-in in a dropped tail came back and committed (`crash`) | `Once`, `OneRun` | all |
| `r-stale` | a stale run's hand-in was dropped (`crash`) | `hand.late` | all |
| `r-dup` | a write's copy was delivered twice (`dup`) | `Once` for writes | all |
| `r-second` | a second copy of a call that a leader took reached a leader after a leader change (`rs-crash`) | `OneRun`, `Once` | all |
| `r-wait` | a copy of a call reached the leader while that call ran (`rs-crash`) | the table of running calls | all |
| `r-skip` | W was told `skipped` for a call (`rs-crash`) | `NoFalseSkip` | all |
| `r-nest` | the nested call and its outer call both answered `ok` (`nest`) | `NestDone` | all |
| `r-nest-pipe` | all three calls answered `ok` (`nest-pipe`) | `NestDone` | all |
| `r-nest-cross` | all four calls answered `ok` (`nest-cross`) | `NestDone` | all |
| `r-chain` | all three calls answered `ok` (`chain`) | `NestDone` | all |
| `r-other` | the handler's write to `g1` committed and its call answered `ok` (`other`) | `OkTrue` across groups | all |
| `r-retry` | a retried call, with its new number, answered `ok` (`retry`) | `retry.number` | all |
| `r-wait-c1` | an ask waited in the client behind a call to its partition (`core`) | `client.wait` | C1 |
| `r-timeout` | a waiting ask failed `timeout`, and a later ask of W to slot X committed (`part`) | the timeout | C1 |
| `r-gap` | an ask was refused `gap` and later taken (`core`) | the gap loop | K-b-gap |
| `r-busy` | an ask was refused `busy` and later taken (`core`) | `call.busy` | K-a-gap |
| `r-hold` | an ask was held and later taken (`core`) | `call.hold` | K-a-hold, K-b-hold |
| `r-cancel` | the cancel rule ended a run (`loss`) | `call.cancel` | K-b forms, if s11 is caught |

## Reading, fixed before the run

This section was written before any run and is not changed after.

**A world passes** when TLC ends "No error has been found" after every reachable state. **It fails** when it names a property that is violated; the candidate fails that property. A run that stops for any other reason (an error in the model, the time limit, memory) is neither: the world is fixed or cut by the rule above and run again before the reading. A candidate with a required world that has not passed cannot be picked.

**The run is staged**, the same for every candidate:

1. **Stage 1**: the safety runs, without `O1Def`, for every candidate on every world, with rechain.
2. **Stage 2**, for the candidates that survive stage 1: the `O1Def` and `O1All` runs, the resend runs, the live runs and the reach checks.
3. **Stage 3**, for the survivors: the named stream plants and the need probes.
4. **Stage 4**, for the pick and the runner-up: the one-line mistakes, within 4 hours of runs; a mistake not run in that time is listed as not run.

A candidate dropped in stage 1 is still run with resend, if step 2 of the pick below needs it.

**A stall** is a failure of `NoStuck` on any world, or a live run where the "always can finish" walk finds a judged state that cannot finish. A stall drops the candidate. `NestDone` is the live runs `nest-live` and `chain-live`, and `NoStuck` on every nested world.

**A vacuous pass.** A candidate's pass of a property counts only if that property's reach check, from the table above, finds its premise. A live run counts only if its graph has at least one judged state and one finished state. A reach check that applies to a candidate and is not found makes that property vacuous for it: the model is fixed until the premise is reached, and the candidate cannot be picked before.

**Planted mistakes.** Every named stream plant must be caught by a property in its row, on some world, for every surviving candidate it applies to. A named plant that is not caught means the model is too weak: no pick is made until the model is fixed and every run is made again. A need probe decides only whether its rule counts. Of the one-line mistakes, 85 % must be caught (DEV-03), each miss explained.

**A second reader** reads the model against this page before the reading: every marked line, the candidate switches, the copy rules, and the shortest trace of each failure found. A finding of theirs that changes the model makes every run be made again.

**A candidate found after the run.** If the builder adds a candidate after seeing results, it gets every world, run, plant, need probe, reach check and the count test above, the second reader reads it, and the page marks it as found after the run.

**The pick.** In this order:

1. **Drop** every candidate that fails any safety property on any required world, or stalls. Each candidate is first judged with rechain.
2. **After `unknown`.** A candidate keeps rechain if its rechain runs pass. If they fail and its resend runs pass, all its worlds are run again with resend; if every one passes, it stays in with resend, marked as needing the owner (below).
3. **Order.** Among the survivors, keep those for which `O1Def` holds on every world. If any survive, the pick is among them; if none, the pick is among all survivors and goes to the owner.
4. **Hold.** Prefer a survivor that holds nothing in Rust (K-a, K-a-gap, K-b-gap, with C0 or C1) to one that holds (K-a-hold, K-b-hold).
5. **Ties**, in this order:
   - (a) the fewest new records, counted again after the second reader by the test in "How new rules are counted";
   - (b) the least **cost behind a call**, one number, measured on the leader-path model's scripted path `call-behind` (that page) for every candidate still tied: for each of the two plain writes there, the copies the client sent of it less 1, plus the commits on its group between its issue and its answer less 1; summed over both writes. The leader-path model builds each candidate still tied, for this path alone;
   - (c) the fewest copies sent, summed over both writes, on that path;
   - (d) the fewest ticks from issue to answer, summed over both writes, on that path;
   - (e) still tied: the second reader picks, with one line of why, and that line goes in STATUS.

The pick then stands only if the leader-path model confirms it under real Raft, by that page's reading. If that model shows a failure this model missed, the pick falls: the failure is written into this model as a world or a rule, every run is made again, and the step is recorded as a finding.

**When a card goes to the owner** (V5-40):

- the pick leaves `O1Def` broken: no survivor keeps the order after a definite answer. That restates A-10 for calls (V5-40 item 1);
- the pick needs resend: `methods.11` and API 7 (line 2497) say such a call is not sent again, so resend changes a written promise;
- the pick's new records take slice 1, a layer or the whole past its budget with headroom (spec/budget.json). By the count above, L2 passes its cap with any pick, so this card goes in any case, with the records listed;
- the pick breaks `O1All` on a world where another survivor keeps it. A-10's text sets no condition on the answer, so taking the weaker order for a lower cost is the owner's trade (V5-40 item 1). The card argues both, with the pick's shortest trace;
- the pick is a C1 form: it rewords `write-surface.13` ("writes made in one turn of the event loop leave in one frame per leader") and API 3.6's lines on one frame and on `await` in a loop as the one slow shape, since an ask behind its writer's unanswered call no longer leaves in that turn's frame. These are promises users read. The card argues the best surviving kernel form against it (V5-40 item 4);
- no candidate survives at all: the builder first looks for a candidate that does, and the card goes only if none is found inside the frame NOTES 49 sets.

**Not a card**, but in STATUS and the owner's weekly note with the pick, and named in any card that goes:

- one process's pipelined calls to one partition, and a write behind its own call there, now run one after another, unlike v4, where calls run side by side *(checked: v4's `api/methods.ts`, where `#invoke` starts each handler in `void (async () => ...)()` with no queue; reasoned that the effect is as stated)*. Every candidate that keeps `O1Def` does this, since A-10 already promises that order. Card 0007's option B was turned down partly because a long step "delays every write behind it"; here a long call delays only its own writer's later asks to its partition, or to its slot for the forms that wait per slot;
- the reading of A-10 by writer, which binds every candidate;
- the reading of A-10 after `unknown`, with the pick's `O1All` result and its shortest trace, when no survivor keeps `O1All` where the pick breaks it.

**What is written after the reading.** The results below; one line in STATUS under "Decided by the builder"; NOTES 49 closed for the stream; the "partial model:" evidence of `stream-numbers.4`, `.6` and `.7` replaced by this model and the leader-path model, if both pass; the records and rewords the pick needs, and the spec gaps both models met, each written into the spec before any code; slices.json's slice 1 models entry names this model's required runs beside P5's two models, rerun on every change to `stream-numbers`. P5's two models are run again with `sh probes/p5/run.sh`, which must end `ok p5`, since slices.json reruns them on every change to `stream-numbers` *(checked: slices.json, slice 1)*.

## How to run it

Planned, in the house's form *(checked: probes/p5/run.sh, models/slot-move/run.sh)*:

```sh
export TLA_JAR=<the tools jar>      # tla2tools.jar
./run.sh                 # stages 1 to 3 for every candidate: the worlds, then for survivors the order, resend, live and reach runs, then the plants
./run.sh big             # also the big bounds
./run.sh ka-c1           # one candidate, every stage
./run.sh mutants         # stage 4: the one-line mistakes on the pick and the runner-up; or: ./run.sh mutants s03 s08
./run.sh resume NAME     # go on with a big bound from its last checkpoint
```

It ends `ok call-stream` once every run has completed. A safety property that fails is a result for its candidate, written to `results/runs.txt`, not a failure of the runner. A reach or live run that does not reach its goal, a model error or a run past its time ends `FAILED call-stream`. `JOBS` sets how many runs go side by side (default 2), `WORKERS` the workers of each (default 2), `LIMIT` the seconds one run may take (default 900). Every run passes the same fingerprint function (`-fp 31`), so a resumed run counts states as one run would *(checked: models/slot-move's README, "Pause and resume")*.

## Files

| File | What it is |
|---|---|
| [CallStream.tla](CallStream.tla) | the model: every candidate as constants, the marked rule lines (`@rule`, `@keeps`), the plant points and the properties |
| [CallStreamLive.tla](CallStreamLive.tla) | the tag the "always can finish" walk needs, as models/founding's `SettingsLive.tla` |
| [CallStreamReach.tla](CallStreamReach.tla) | the reach checks, with a ghost variable that notes events, kept out of `CallStream.tla` so the safety runs are the page's model exactly |
| [configs.py](configs.py) | writes the `.cfg` files, one per run, and `runs.list`, neither kept in git; `run.sh` runs it first: each run's stage, candidate, module, cfg and wanted end |
| `*.cfg` | one run each, made by `configs.py` |
| [run.sh](run.sh) | the runner: stages 1 to 3, `big`, one candidate, `only`, `resend`, `trace`, `mutants` (stage 4, with `PICK` and `RESUME`) and `resume` |
| [agef.py](agef.py) | the "always can finish" walk over TLC's graph, from models/founding unchanged |
| [mutants.txt](mutants.txt), [mutate.py](mutate.py) | the named plants, the need probes and the one-line mistakes, and their runner (`stage3`, `stage4`, `--check`, `--report`) |
| [misses.txt](misses.txt) | why each one-line mistake missed on the pick's way, with its class; `mutate.py --report` puts it into `results/mutants.md` |
| [results/](results) | `runs.txt` (every run of stages 1 and 2), `base.json` (the unplanted model where a stage 2 run stopped at its first failure), `counts.md` (the new records, counted again), `mutants.json` and `mutants.md` (stages 3 and 4), and `traces/` (43 shortest traces) |

## Results

Run on 2026-11-30 and 2026-12-01, on one box with 4 cores that the leader-path runs shared. TLC ran one model at a time with 2 workers (`JOBS=1 WORKERS=2`), and every run passed `-fp 31` *(checked: run.sh)*. The record is in [results/](results): [runs.txt](results/runs.txt) has one line per run of stages 1 and 2; [counts.md](results/counts.md) counts the new records; [mutants.md](results/mutants.md) and [mutants.json](https://github.com/pemrouz/fero/blob/06104b4d/models/call-stream/results/mutants.json) hold stages 3 and 4; [base.json](https://github.com/pemrouz/fero/blob/06104b4d/models/call-stream/results/base.json) holds the unplanted model run again where a stage 2 run stopped at its first failing property; [traces/](results/traces) holds the shortest trace of every failing order, `OtherOnce` and resend run (one worker, so each is a shortest one); [misses.txt](misses.txt) says why each one-line mistake was missed. A check called *scratch* below was run on a copy of the model, outside the record.

The ids in brackets name the run's notes: D1 to D17 and E13 are decisions taken on findings during the run; F, the early check's E1 to E7, L, P, R, A2, A5, AF, C1, S4 and S4C are findings of the builder and of the second reader, by the step that found them.

### In short

- **The pick is `ka-c1`**: K-a (a take record logs the call's number when the kernel takes it) with the client wait C1, and rechain after `unknown`. **The runner-up is `kbg-c0`**: K-b-gap with C0. The leader-path model confirms the pick under real Raft, by that page's reading *(checked: models/leader-path, "Results")*.
- All eight candidates pass every safety property on all 13 worlds, none stalls, and all keep rechain. Seven keep `O1Def` on every world. `ka-c0` breaks it on 10 of 13 *(checked: results/runs.txt)*.
- Four of the seven hold nothing in Rust. Three of those tie on 2 new records each. The cost behind a call breaks the tie: `ka-c1` 3, `kbg-c0` 10, `kag-c0` 12 *(measured: models/leader-path)*.
- The pick gives up the order after `unknown` (`O1All`) on 4 worlds where six other survivors keep it, and it is a C1 form. With the budget, which any pick passes, three of the page's card conditions are met.
- Every named stream plant that applies is caught: 90 of 90. Of the 107 pairs of a one-line mistake and the pick or the runner-up, 60 are caught on the pick's way after `unknown` (56.1 %) and 72 on any run (67.3 %). DEV-03's 85 % is not met. Each miss is explained below *(checked: results/mutants.md)*.

### What ran

| Stage | What | TLC runs | Distinct states, summed | Seconds of runs, summed |
|---|---|---|---|---|
| 1 | every safety property, 8 candidates on 13 worlds, rechain | 104 | 2,376,378 | 274 |
| 2 | `O1Def`, `O1All`, `O1Await`, `OtherOnce`, the resend runs, the live runs, the reach checks | 481 | 16,773,422 | 1,618 |
| 3 | 15 named plants and 6 need probes, on all 8 (136 pairs) | 820, and 12 of the unplanted model | | 2,241 |
| 4 | the one-line mistakes on `ka-c1` and `kbg-c0` (107 pairs) | 2,065 | | 7,937 |

*(measured: results/runs.txt for stages 1 and 2, results/mutants.md for stage 4, the run's output for stage 3)*

- **The worlds.** The page's twelve and one more, `revive` (D5, below). The real counts are far under the page's estimates: `crash` has 875 to 7,783 states against 200,000 to 800,000. Two reasons *(reasoned)*: `CP` with one copy has few interleavings, and the K-b and C1 forms make the asks go one at a time. No world came near 3,000,000 states or `LIMIT` (900 s), so none was cut *(measured)*. The largest complete run is `ka-c1-nest-cross`, 512,650 states in 29 s; the longest run is `ka-c1-r-nest-cross`, a reach check, 145 s *(measured)*.
- **The leader change.** The page lets a leader change keep the whole tail, or happen with an empty tail. On `ka-c0-crash` that gives 7,783 states, against 4,004 with P5's `Crash` *(measured on the first model, scratch)*.
- **The second reader** read the model twice. The first round's R1 changed the model, so every run was made again; then the decisions below changed it once more (a new world, new marks, a recorded property), and every run of stages 1 to 3 was made again. The record above is that last run, and it ended `ok call-stream` with no `WRONG` line *(checked: the run's output)*.
- **Big bounds** are not in the record. In scratch runs they pass with no mistake planted, for `ka-c1` (`big-dup` 10,121 states, `big-crash` 6,571, `big-cpc` 1,464) and `kbg-c0` (87,939, 25,669, 7,375) *(measured, scratch)*.

**Stage 1, distinct states per world** (every run passes):

| World | The page's estimate | ka-c0 | ka-c1 | kag-c0 | kah-c0 | kbg-c0 | kbh-c0 | kbg-c1 | kbh-c1 |
|---|---|---|---|---|---|---|---|---|---|
| `core` | under 10,000 | 124 | 20 | 83 | 97 | 68 | 79 | 17 | 17 |
| `crash` | 200,000 to 800,000 | 7,783 | 1,239 | 4,138 | 4,104 | 2,847 | 2,820 | 875 | 875 |
| `dup` | 300,000 to 1,000,000 | 65,112 | 1,570 | 32,766 | 42,306 | 23,722 | 33,198 | 1,204 | 1,204 |
| `loss` | 100,000 to 500,000 | 13,698 | 5,603 | 10,325 | 10,167 | 9,115 | 9,035 | 4,501 | 4,501 |
| `revive` (added) | | 51,247 | 20,866 | 39,394 | 37,860 | 32,160 | 31,489 | 16,219 | 16,219 |
| `retry` | 50,000 to 300,000 | 80,295 | 61,939 | 15,423 | 15,735 | 20,975 | 20,993 | 15,856 | 15,856 |
| `part` | 100,000 to 500,000 | 14,057 | 17,432 | 6,650 | 6,749 | 6,675 | 6,769 | 12,007 | 12,066 |
| `pipe` | 50,000 to 300,000 | 2,652 | 270 | 1,021 | 1,039 | 695 | 709 | 188 | 188 |
| `nest` | 20,000 to 200,000 | 564 | 555 | 555 | 555 | 247 | 247 | 247 | 247 |
| `nest-pipe` | 100,000 to 600,000 | 90,923 | 4,318 | 14,217 | 13,528 | 5,516 | 5,187 | 2,282 | 2,282 |
| `nest-cross` | 100,000 to 600,000 | 282,882 | 512,650 | 256,326 | 256,326 | 4,036 | 3,909 | 8,070 | 7,816 |
| `chain` | 50,000 to 400,000 | 4,043 | 3,679 | 3,679 | 3,679 | 905 | 905 | 905 | 905 |
| `other` | 50,000 to 300,000 | 2,673 | 384 | 1,564 | 1,594 | 1,238 | 1,258 | 288 | 288 |
| all 13 | 1 to 6 million (twelve worlds) | 616,053 | 630,525 | 386,141 | 393,739 | 108,199 | 116,598 | 62,659 | 62,464 |

*(measured: results/runs.txt; the last row summed from it)*

### The pick, step by step

1. **Drop.** All 104 safety runs pass (`Once`, `InOrder`, `SlotSeq`, `OneRun` or `OneRunPerNumber`, `OkTrue`, `NoFalseSkip`, `NoStuck`). No candidate stalls: `NoStuck` holds on every world, and every live run has 0 judged states that cannot finish. So none is dropped *(checked: results/runs.txt)*.
2. **After `unknown`.** Every rechain run passes, so all eight keep rechain, and no world is run again with resend. The resend runs are recorded only: the four K-a forms pass all three; the four K-b forms fail `OneRun` on all three *(checked)*.
3. **Order.** `O1Def` holds on all 13 worlds for seven candidates. `ka-c0` fails it on `core`, `crash`, `dup`, `loss`, `revive`, `retry`, `part`, `pipe`, `nest-pipe` and `other`; it holds only on `nest`, `nest-cross` and `chain`, where `O1Def` judges no pair (below) *(checked)*. Seven remain.
4. **Hold.** `kah-c0`, `kbh-c0` and `kbh-c1` hold asks in Rust. Left: `ka-c1`, `kag-c0`, `kbg-c0`, `kbg-c1`.
5. **Ties.**
   - (a) Own new records: `ka-c1` 2, `kag-c0` 2, `kbg-c0` 2, `kbg-c1` 3 *(counted: results/counts.md)*. Three tie at 2.
   - (b) The cost behind a call, on the leader-path model's path `call-behind`: `ka-c1` 3, `kbg-c0` 10, `kag-c0` 12 *(measured: models/leader-path, results/path.txt; `kag-c0`'s line was measured before that model's record and checked again by hand with the record's runner)*. So **`ka-c1` is the pick**.
   - (c) to (e) are not needed.

**The runner-up** is the next in the same order. Without `ka-c1`, `kbg-c0` (cost 10) comes before `kag-c0` (12) at (b). So **`kbg-c0` is the runner-up**.

**The pick stands** under real Raft: the leader-path model meets all six of its conditions for `ka-c1` *(checked: models/leader-path, "Results")*.

### Each candidate's verdicts

| Candidate | Safety, 13 worlds | Stall | `O1Def` (required) | `O1All` (recorded, 12 worlds with a fault) | Resend runs (recorded) | Holds in Rust | Own new records | Cost behind a call |
|---|---|---|---|---|---|---|---|---|
| `ka-c0` | pass | none | fails on 10 of 13 | fails on 9: `crash` `dup` `loss` `revive` `retry` `part` `pipe` `nest-pipe` `other` | pass | no | 0 | 0 (the control) |
| **`ka-c1`** | pass | none | pass | fails on 4: `loss` `revive` `retry` `part` | pass | no | 2 | 3 |
| `kag-c0` | pass | none | pass | pass | pass | no | 2 | 12 |
| `kah-c0` | pass | none | pass | pass | pass | yes | 3 | not run |
| **`kbg-c0`** | pass | none | pass | pass | `OneRun` fails on all 3 | no | 2 | 10 |
| `kbh-c0` | pass | none | pass | pass | `OneRun` fails on all 3 | yes | 4 | not run |
| `kbg-c1` | pass | none | pass | pass | `OneRun` fails on all 3 | no | 3 | not run |
| `kbh-c1` | pass | none | pass | pass | `OneRun` fails on all 3 | yes | 5 | not run |

*(checked: results/runs.txt, results/counts.md; costs measured on models/leader-path)*. `OtherOnce` (recorded) fails on `rs-other` for all eight.

**Order, and what it does not judge.** Read by writer, `nest`, `nest-cross` and `chain` have no two asks of one writer to one partition. So `O1Def` judges no pair there, and those three worlds are not evidence of order by writer (D15). The recorded property `O1Await` covers what a user reads across an awaited call. It passes on `nest`, `nest-pipe`, `nest-cross` and `chain` for all seven that keep `O1Def` (28 of 28; for the pick 555, 4,318, 512,650 and 3,679 states), and its premise is found on `nest`, `nest-pipe` and `chain` for all seven (21 of 21) *(checked)*. On `nest-cross` no handler changes a row after an await, so `O1Await` judges nothing there either (AF-3).

**The resend runs** *(checked: results/runs.txt, results/base.json; the three counts of the unplanted model from the run's output)*. `ka-c1` passes `rs-crash` (11,708 states), `rs-loss` (21,622) and `rs-other` (26,096). `kbg-c0` fails `OneRun` on all three. Every other safety property holds there for it with no mistake planted (136,486, 82,757 and 362,040 states).

**The live runs.** Every one has 0 judged states that cannot finish *(checked)*. States, then finished states:

| Run | ka-c0 | ka-c1 | kag-c0 | kah-c0 | kbg-c0 | kbh-c0 | kbg-c1 | kbh-c1 |
|---|---|---|---|---|---|---|---|---|
| `live` | 4,753, 111 | 1,417, 50 | 2,527, 34 | 2,543, 34 | 2,141, 50 | 2,179, 50 | 863, 42 | 863, 42 |
| `nest-live` | 592, 17 | 583, 16 | 583, 16 | 583, 16 | 257, 16 | 257, 16 | 257, 16 | 257, 16 |
| `chain-live` | 4,094, 27 | 3,730, 23 | 3,730, 23 | 3,730, 23 | 919, 20 | 919, 20 | 919, 20 | 919, 20 |
| `retry-live` | 91,709, 184 | 67,791, 134 | 18,458, 38 | 18,659, 38 | 23,718, 62 | 23,738, 62 | 17,419, 56 | 17,419, 56 |

In `live`, `nest-live` and `chain-live` every state is judged. In `retry-live` the judged states are 19,844, 6,369, 6,850, 7,335, 6,039, 6,125, 2,837 and 2,837. `retry-live` is the world `retry` uncut: every graph is under the page's 300,000 *(measured)*.

**The reach checks.** All 189 are found: no pass is vacuous *(checked: results/runs.txt)*. Two rows moved by reading: `r-revive` runs on `revive` (D5), and `r-gap` for `kbg-c1` and `r-hold` for `kbh-c1` run on `part`, as `x-gap-c1` (457 states) and `x-hold-c1` (740) (D6). `r-cancel` is found for the four K-b forms, but it counts for nothing, since s11 is not caught. Three kinds of check were added: `t-again` (a call's copy sent again before any take, whose later copy's run answers `ok`; all eight), `x-revive` (all eight) and `x-await` (21). For the pick and the runner-up, distinct states, then depth:

| Check | ka-c1 | kbg-c0 |
|---|---|---|
| `r-ok` | 3,202, 16 | 7,442, 16 |
| `r-o1` | 19, 13 | 74, 14 |
| `r-o1-fault` | 2,637, 14 | 5,988, 14 |
| `r-unknown` | 770, 9 | 1,311, 9 |
| `r-revive` (on `revive`) | 1,274, 9 | 4,549, 10 |
| `r-back` | 479, 9 | 255, 8 |
| `r-stale` | 36, 6 | 43, 6 |
| `r-dup` | 519, 9 | 65, 6 |
| `r-second` | 241, 8 | 605, 8 |
| `r-wait` | 153, 7 | 214, 7 |
| `r-skip` | 440, 8 | 32,346, 14 |
| `r-nest` | 878, 18 | 304, 18 |
| `r-nest-pipe` | 9,668, 27 | 11,843, 27 |
| `r-nest-cross` | 2,250,697, 29 | 8,276, 30 |
| `r-chain` | 6,588, 25 | 1,120, 25 |
| `r-other` | 329, 12 | 1,079, 12 |
| `r-retry` | 42,658, 15 | 32,302, 16 |
| `r-wait-c1` | 2, 2 | |
| `r-timeout` | 203, 6 | |
| `r-gap` | | 56, 11 |
| `r-cancel` | | 459, 8 |
| `t-again` | 1,097, 11 | 8,364, 11 |
| `x-revive` | 569, 10 | 1,354, 11 |
| `x-await` on `nest`, `nest-pipe`, `chain` | 822, 4,640, 6,370 | 219, 5,044, 1,063 |

A reach check stops at its first trace, so its count is only how far it got, as on models/founding.

### The shortest trace of each kind of failure

Each is in [results/traces/](results/traces), one worker *(checked: the trace files)*.

- **`O1Def`, `ka-c0` on `core` (13 states).** Call 1 is taken, and its take record goes in the log. The write behind it is taken next. Then the handler's two hand-ins land. All of it commits, and the call is told `ok`. So the call's changes come after the write's, though W made the call first and its answer is definite. K-a with C0 orders nothing. Its other `O1Def` traces are 11 states (`part`) to 24 (`nest-pipe`).
- **`O1All`, `ka-c1` on `part` (10 states), the pick's shortest.** Call 1 is taken. A link loss tells W `unknown`. That ends the C1 wait, while the call's run still runs at the live leader: slice 1 has no `ctx.signal`. The write behind the call is sent and taken. Then the run's hand-in lands after it. The same happens on `retry` (10 states: the retry is not even sent yet), `loss` and `revive` (13 states each).
- **`O1All`, `ka-c0`**: 9 states on `crash`, `dup`, `part`, `retry` and `other`, for the same reason as its `O1Def` traces.
- **`OneRun` on the resend runs, the four K-b forms (`rs-crash`, 11 states).** The call is told `unknown` at a leader change and sent again with the same number. A K-b take moves no mark, so the new leader takes it again, and both runs' hand-ins commit. `rs-loss` takes 14 states, `rs-other` 11.
- **`OtherOnce` on `rs-other`, all eight (15 states).** The first run's ask to `g1` commits. A leader change drops the run's records in `g0`. The call, told `unknown`, is sent again, and the new leader takes it again. The second run's ask to `g1` commits too.

### Planted mistakes

**Named stream plants: 90 of 90 caught**, with 2 more pairs not applying (s08 on `kbg-c1` and `kbh-c1`, D8) *(checked: results/mutants.md)*. The first catch per candidate, the property and the run:

| Id | ka-c0 | ka-c1 | kag-c0 | kah-c0 | kbg-c0 | kbh-c0 | kbg-c1 | kbh-c1 |
|---|---|---|---|---|---|---|---|---|
| s01 | NoStuck, `nest` | NoStuck, `pipe` | NoStuck, `pipe` | NoStuck, `pipe` | NoStuck, `pipe` | NoStuck, `pipe` | NoStuck, `pipe` | NoStuck, `pipe` |
| s02 | NoFalseSkip, `loss` | NoFalseSkip, `loss` | NoFalseSkip, `loss` | NoFalseSkip, `loss` | NoFalseSkip, `loss` | NoFalseSkip, `loss` | NoFalseSkip, `loss` | NoFalseSkip, `loss` |
| s03 | InOrder, `core` | InOrder, `core` | InOrder, `core` | InOrder, `core` | InOrder, `core` | InOrder, `core` | InOrder, `core` | InOrder, `core` |
| s04 | OkTrue, `core` | OkTrue, `core` | OkTrue, `core` | OkTrue, `core` | OkTrue, `rs-crash` | OkTrue, `rs-crash` | OkTrue, `rs-crash` | OkTrue, `rs-crash` |
| s05 | CanFinish, `retry-live` | CanFinish, `retry-live` | CanFinish, `retry-live` | CanFinish, `retry-live` | OneRunPerNumber, `retry` | OneRunPerNumber, `retry` | OneRunPerNumber, `retry` | OneRunPerNumber, `retry` |
| s07 | OneRun, `rs-crash` | O1Def, `loss` | O1Def, `loss` | O1Def, `loss` | O1Def, `loss` | O1Def, `loss` | O1Def, `loss` | O1Def, `loss` |
| s08 |  | O1Def, `core` |  |  |  |  | n/a | n/a |
| s09 |  | NoStuck, `nest-cross` | NoStuck, `nest-pipe` | NoStuck, `nest-pipe` |  |  | NoStuck, `nest` | NoStuck, `nest` |
| s10 | NoFalseSkip, `rs-crash` | NoFalseSkip, `rs-crash` | NoFalseSkip, `rs-crash` | NoFalseSkip, `rs-crash` | NoFalseSkip, `rs-crash` | NoFalseSkip, `rs-crash` | NoFalseSkip, `rs-crash` | NoFalseSkip, `rs-crash` |
| s12 |  |  |  | NoStuck, `pipe` |  | NoStuck, `pipe` |  | NoStuck, `part` |
| s13 |  | NoStuck, `nest` | NoStuck, `nest` | NoStuck, `nest` | NoStuck, `nest` | NoStuck, `nest` | NoStuck, `nest` | NoStuck, `nest` |
| s14 | Once, `pipe` | Once, `pipe` | Once, `pipe` | Once, `pipe` | Once, `pipe` | Once, `pipe` | Once, `pipe` | Once, `pipe` |
| s15 | OkTrue, `core` | OkTrue, `core` | OkTrue, `core` | OkTrue, `core` | OkTrue, `core` | OkTrue, `core` | OkTrue, `core` | OkTrue, `core` |
| s19 |  |  | O1Def, `core` |  |  |  |  |  |
| s20 |  |  |  | O1Def, `core` |  |  |  |  |

Three kinds of catch sit on a resend run only: s04 for the K-b forms, s07 for `ka-c0` and s10 for all eight. A named plant's catch counts on any run (D10). Under K-b, s04's hand-in takes the call's own number, so on the rechain worlds the run ends with no end record and no answer; `OkTrue` sees the harm only once the call is sent again *(reasoned, L3)*.

**Need probes: 20 of 44 pairs caught on the rechain way** *(checked: results/mutants.md)*.

- s06 (the table of running calls), s11 (the cancel rule) and s18 (the reading of `skipped`), each alone, are caught for no candidate. So `call.table`, `call.cancel` and `call.skip` are not shown needed and are not written. With the `O1Def` runs added, the verdicts are the same (D16).
- s17 (the relay's `unknown`) is caught for the four K-b forms (`OneRun` on `dup`), not for the K-a forms, where the logged take makes the second copy a repeat.
- With two rules off at once, s17s06 and s17s18 are caught for all eight (`NoFalseSkip` or `OkTrue` on `dup` for the K-a forms, `OneRun` for the K-b forms). So a K-a form needs the relay's `unknown`, or both the table and the reading. The smaller, the relay's `unknown`, is written for all eight (D12).
- For the record, on the resend runs: s06 is caught for the K-a forms (`NoFalseSkip` on `rs-crash`), s18 for all eight (`OkTrue` on `rs-crash`), and s11 for none.

**One-line mistakes (stage 4), on `ka-c1` and `kbg-c0`.** `mutants.txt` holds 68 one-line mistakes on the model's 80 marked lines. Seven are live on neither candidate (m27, m28, m29, m33, m40, m47, m63), so 61 run, as 107 pairs: 53 on `ka-c1` and 54 on `kbg-c0`. Each is tried first on the pick's way after `unknown` (rechain: the 13 worlds, their `O1Def` runs and the 4 live runs); one not caught there is tried on the resend runs too (D17). All 107 ran inside the page's 4 hours: 7,937 s of runs *(measured)*.

| | ka-c1 | kbg-c0 | both |
|---|---|---|---|
| pairs | 53 | 54 | 107 |
| caught on the pick's way | 31 (58.5 %) | 29 (53.7 %) | 60 (56.1 %) |
| caught on any run | 37 (69.8 %) | 35 (64.8 %) | 72 (67.3 %) |

*(checked: results/mutants.md)*. **DEV-03's 85 % is not met, either way.**

On the pick's way, the 60 first catches are by `NoStuck` 20, `Once` 10, `NoFalseSkip` 10, `O1Def` 7, `OkTrue` 4, `OneRun` 3, `SlotSeq` 2, `CanFinish` 2 and `InOrder` 2 *(counted: results/mutants.json)*. Caught on the pick's way: for `ka-c1` m01, m02, m05 to m10, m12, m15 to m20, m22 to m25, m31, m35 to m37, m41, m48, m50 to m52, m55, m64, m65; for `kbg-c0` m02, m05 to m10, m15 to m17, m21, m23 to m25, m31, m35, m37 to m39, m41, m42, m48 to m52, m55, m56, m64.

**The 47 pairs not caught on the pick's way.** 12 are caught on a resend run; 35 on no run. Each class is as P5 and models/slot-move use them, with one more: *equivalent* (no behaviour a property can see differs); *dead on these worlds* (the line acts only in a state no world reaches); *bound* (a world has the parts, but a constant is too small); *the property does not look* (the harm is real, but no required property reads it); *model gap, open* (the model cannot show the harm, and the page does not let it); *covered by a rule not written* (only a rule that the count leaves unwritten hides it). Each row's evidence is in [misses.txt](misses.txt) *(checked: each of the 35 run again in a scratch copy, 1,155 runs, every one as recorded; each class tried again by reading the model step by step, S4C-5, S4C-7)*.

| Class | Pairs | Id, candidate, and why |
|---|---|---|
| caught on a resend run | 12 | m11 both (`NoStuck`; a copy at the mark refused `gap` harms only a call sent again after `unknown`); m30 both (`OkTrue`; a kept answer is given only to a second copy of a call); m34 both (`NoStuck`; the table is reached only by a second copy of a running call); m54 both (`NoStuck`; on the pick's way a stale run in the live set harms nothing); m60 `ka-c1` (`OkTrue`; a repeat after a leader change needs a second copy); m62 both (`OkTrue`; a repeat of a call needs a resend); m67 `kbg-c0` (`NoStuck`; a stale run's end record harms only a call sent again). On the rechain worlds a call reaches a leader once: `r-wait` and `r-second` are found only on `rs-crash` |
| equivalent | 11 | m12 `kbg-c0` (the end record is the run's last record in `g0`, and a log commits in order); m13 both and m14 both (line 182 already asks every record of the run, in every group, to be committed); m26 both (an older copy of an ask gets an answer its newest copy could get then); m53 `ka-c1` (a retry counts as made last, so nothing waits on it); m57 `kbg-c0` (every reader of a run's cancelled mark also asks for this term); m58 `kbg-c0` (under K-b the mark reaches a live run's number only by that run's own end record); m68 `kbg-c0` (on the page's worlds the canceller is a write with a higher number, so the end record is never allowed) |
| the property does not look | 12 | m03 `kbg-c0` (a cancelled run's hand-ins land after a later ask: the order after `unknown`, which `O1All` sees on `loss`, `part`, `retry` and `revive`); m43, m44, m46 both (a write told `door` though it is written); m56 `ka-c1` (a write takes a retried call's old number and is told `skipped` though never written); m61 both (a call that ran and committed is told `skipped`: an `ok` lost); m66 both (a retry is told `ok` from its old number's run) |
| dead on these worlds | 4 | m04 both (a run's ask to `g1` goes in W's stream, which no script has W use itself; a script where W also writes to `g1` would reach it); m32 both (a repeat with no record never happens, since the model keeps every record: no floors) |
| bound | 1 | m59 `kbg-c0` (`pipe`, `nest-pipe` and `nest-cross` have two calls in W's stream but no link loss; with a link loss, `NoStuck` fails on scratch `pipe` and `nest-pipe`) |
| model gap, open | 4 | m45 both (the model's door reads no row, so a refusal on a dropped log end looks fresh); m60 `kbg-c0` and m65 `kbg-c0` (every `ok` they add is true; the model's answer is not a message from the leader that ran the call, so it cannot show that a leader which lost its term or its memory cannot answer) |
| covered by a rule not written | 3 | m38, m39, m42 `ka-c1` (a call's copy runs or arrives twice; in the model the take record and the table of running calls cover it, but the table and the reading of `skipped` are not written. With both off, as the pick is written, each fails `OkTrue` on `dup` in 6, 6 and 5 states: the newer copy meets the committed take record while the run is live, is told `skipped`, read as `ok`, so the call is told `ok` before its run made any step) |

*(the "why" of each row: reasoned, with the scratch runs misses.txt names)*

Four properties the page lacks would see the harms in the class "the property does not look" *(checked, scratch)*. Each holds with no mistake planted, for `ka-c1` and `kbg-c0`, wherever it was run:

- `DoorTrue`: a write told `door` has no committed entry. m44 fails it on `revive` (9 states); m43 fails it once `MaxDup` 1 sits beside the door (13 states on `loss`, 8 on `revive`), and m46 once `C` 2 does (7 states).
- `NoFalseSkipOwn`: a skip is backed by the ask's own record, not only its number. m56 fails it on `retry` (7 states).
- `OkOwnNumber`: an `ok` comes from a run of the call's current number. m66 fails it on `retry` (12 and 11 states).
- `NoLostOk`: a call that ran and committed in this term is not told `skipped`. m61 fails it on `rs-crash` and `rs-loss` (12 and 13 states).

The page fixes its properties before the run, so they stay out of the model.

**Other ways to read the rate, for the record only.** None reaches 85 %.

- Leaving out the 11 equivalent pairs: 72 of 96 on any run (75.0 %).
- With the four properties above required: 79 of 107 (73.8 %); with the bigger bounds beside the door and `pipe` with a link loss as well: 84 of 107 (78.5 %) *(counted from the scratch runs)*.
- **The pick as written.** The model as run keeps three rules that the count leaves unwritten: the table of running calls, the reading of `skipped`, and for K-b the cancel rule. With them off, the model passes every safety property on all 13 worlds for both *(checked, scratch)*. Read so, 61 of 107 pairs are caught on the pick's way (57.0 %): `ka-c1` 33 of 53, `kbg-c0` 28 of 54. m38, m39 and m42 are then caught, and m64 changes nothing, since both its lines are the table's. Nine pairs sit on lines of the unwritten rules (m34 and m64 both; m03, m57, m58, m59 and m68 on `kbg-c0`); without them it is 61 of 98 (62.2 %). On the resend runs the pick as written fails `OkTrue` with no mistake planted (`rs-crash`, 7 states), so a resend catch by `OkTrue` would not count there (E13) *(checked, scratch)*.

### Time

Stages 1 to 4 took 12,070 s of TLC runs, summed: 274, 1,618, 2,241 and 7,937 s *(measured)*. The page planned 15 to 80 minutes for stage 1 and 4 hours for stage 4. Its rate of 5,000 states a second was low: the large runs went at 15,000 to 18,000 a second on the first model *(measured, for the record only: the box was shared)*.

### Readings taken where the page was silent or wrong

Each line: the reading, then why. The page above is not changed.

**Decisions on the findings**

- **D1 (F1).** A copy refused `gap` or `busy` may also go again once the "number before" it would name has changed. Why: the page's "something at the leader has changed" stalls `ka-c0` on `crash`, because rechain changes only the writer's own number before (`NoStuck` failed, 2,233 states into the run).
- **D2.** Taken as built:
  - F2: a refusal at the door waits for the log end it was judged on to commit (`writer-judging.2`), as "Refusals" says; P5 answered at once.
  - F4: `r-ok` asks that every ask is answered `ok` and each call by a run that started after a leader change; read literally, it is met with a leader change after every answer, which shows nothing.
  - F6: a write that a leader change may have dropped, and an ask held in Rust when leadership is lost, is sent again with the same number; else `NoStuck` flags every write a leader change loses.
  - F7: "made first" is each script's order, which is the order W makes its asks.
  - F8: `Again` is folded into the step that tells `unknown`; the same behaviours, with fewer states.
  - R9: `Finished` also asks that stale runs ended; no result depends on it.
  - R10: `Definite` counts `timeout`; a timed-out ask has no change, so nothing moves.
  - R11: under C0 a nested ask takes its number at its first send; no result changes.
  - R12: a call told `skipped`, read as `unknown`, makes its number a hole though it is committed; harmless, since the next number before is still at or below the mark.
  - A2-4: as first built, lines 244 and 245 had no one-line mistake of their own, since s05 turns both at once; D14 then gave them one each.
  - A2-6: no handler throws, so `threw` is `ok` with a shorter handler.
- **D3 (F3, R13).** `CallStreamReach.tla`, a third module the page did not list, holds the reach checks. Why: the event premises need a ghost variable, and keeping it out of `CallStream.tla` keeps the safety runs the page's model exactly.
- **D4 (R1, L1, A5-1 to A5-3, A5-5).** A retry is a new ask, made when its call is told `unknown`, numbered at its first send: the page's own words ("a new ask with a new number"; "takes its stream number at its first send"). Read first as the same ask at its script place, `O1Def` failed on `retry` for all eight; read so, it holds for the seven. Under this reading the kernel tells a copy of the running call by its number (A5-1), `O1All` puts a retried call before its own retry (A5-2), and there is at most one retry, since only `CP` has `Retry` (A5-3). No world has both `Timeout` and `Retry` (A5-5). The same-ask failure is a note for slice 4, on `methods.11`.
- **D5 (F5, R3, A2-2).** `r-revive` cannot be reached on `crash` as the page fixes it: a `Revive` needs a dropped tail, nothing of `CP` enters the log before the call's take, so every run is in term 0 and the first change already makes it stale. A world `revive` is added: `loss`'s constants with `MaxCrash` 2, under rechain. It is required like the others, and runs every safety property, `O1Def`, `O1All` and `r-revive`, found for all eight. Two stricter forms of the premise are found too: a `Revive` while a run of that term is live (1,192 to 4,846 states), and that run then has a hand-in dropped (2,738 to 10,081) (C1-0). `x-revive` (`crash`'s constants with resend) is kept as a recorded extra.
- **D6 (F11, R4, C1-4).** `r-gap` (`kbg-c1`) and `r-hold` (`kbh-c1`) cannot be reached on `core`: under C1 the write waits until the call is answered, so it is never refused `gap` or held. They run on `part` instead, as `x-gap-c1` and `x-hold-c1`. The page's two rows are not run on `core`.
- **D7 (P1, R6, A2-1).** s07's row is read with `O1Def` as well as `OneRun`, for all eight. Why: under rechain a call runs once, so `OneRun` can never see a stale run's hand-in, and on the resend runs the K-b forms fail `OneRun` with no plant. The harm s07 does is an earlier write told `ok` after a stale run's hand-in lands, which is `O1Def`. **This is the one row widened after the run.** It shows `hand.late` needed for the seven, on `loss` (12-state traces).
- **D8 (P2, R6, A2-8).** s08 does not apply to `kbg-c1` and `kbh-c1`. With s08 they equal their C0 twins state for state on ten worlds, so their client wait changes nothing: switching it off makes another candidate, not a mistake.
- **D9 (P3, R5).** The `retry-live` cut is moot: under D4 it runs uncut, under 300,000 states.
- **D10 (P4).** A named plant's catch counts on any run, the resend runs included; a need probe's only on the rechain way, as the count test says.
- **D11 (R7).** s10 is caught by its row on `rs-crash`. It is also caught by `OkTrue` on `dup`, outside its row, recorded only: `ka-c0` 200, `kag-c0` 617, `kbg-c0` 924 states (C1-2).
- **D12 (R2, P7, A5-4).** Rules that cover for each other. One at a time, the count writes none of the relay's `unknown`, the table of running calls and the reading of `skipped` for the K-a forms. But the relay's `unknown` off with either of the other two breaks a safety property. So one side must be written; the smaller is the relay's `unknown` (1 record, in layer L1), written for all eight. Own records: `ka-c0` 0, `ka-c1` 2, `kag-c0` 2, `kah-c0` 3, `kbg-c0` 2, `kbh-c0` 4, `kbg-c1` 3, `kbh-c1` 5. The final model agrees.
- **D13 (R8, L5, C1-1, S4-4).** Under K-b a copy whose number is now a hole can still start a run, since a K-b take moves no mark and the cancel rule ends only the runs that exist when a later ask is taken. The line "a K-b kernel refuses a copy below a running call's number" is not shown needed on the final model (`kbg-c0` keeps `O1Def` and `O1All` on every world without it), so it is not written, counts 0, and `kbg-c0` stays at 2. The gap stays recorded for slice 4 (retry). Stage 4 ran without the line; m59's catch with a link loss uses exactly such a copy.
- **D14 (A2-3, A2-4, AF-4).** Ten unmarked lines that held a rule were marked before stage 4 (174, 290, 291, 303, 311, 318, 333, 335, 463, 564), with one-line mistakes m54 to m68. s05's two lines got one mistake each (m55, m56). Line 333 was not in the reader's list (AF-4).
- **D15 (A2-5, AF-1 to AF-3).** `O1Def` judges no pair on `nest`, `nest-cross` and `chain`, so they are not evidence of order by writer. The recorded `O1Await` was added: a change a run makes after its nested call answered `ok` comes after every change of that call's run in that partition. AF-1: it also counts the runs that answered the calls that run awaited in turn; without that, `chain` judges no pair, and every pair of the plain form is still judged. AF-2: it still passes with s15 planted, since the order across an await comes from the one log and the await itself; so its pass shows the order a user reads, not that the commit rule is needed. AF-3: on `nest-cross` it judges nothing.
- **D16 (A2-7, C1-2).** The need probes judged with `O1Def` too give the same verdicts, `revive` included (s11 with `O1Def` on `revive` passes for the four K-b forms).
- **D17.** A one-line mistake's catch counts on any run, the resend runs included, as D10 says for named plants. The rate is given both ways.
- **E13.** A catch counts only on a run that is green without the mistake. Here that was already the rule: a catch counts only by a property that holds on the unplanted model for that candidate and run (S4-5).

**The builder's other readings and fixes**

- **Before any recorded run (A1).** Four model slips found by the first runs were fixed: a late copy of a retried call's old number set the call taken; "in flight" now means the latest copy; the table keeps the highest copy number; a held copy that is not the latest may just go.
- **F9, L3.** s04 under K-b is seen by `NoStuck` on `core` when every safety property is checked together, and by `OkTrue` only on `rs-crash`. So a plant is judged by the properties of its row alone, those that hold unplanted. F10 (K-b forms failing `OneRun` on `dup`) was withdrawn: it was a model reason, fixed by the early check's E1 (L8).
- **The early check's E1.** When a call is sent again, the earlier copy is gone: it stands for a server that did not take it and answered `no-leader` or `retry` (`route-smart.2`), as the page's copy rules say. Without it, the K-b forms failed `OneRun` on `dup` for that model reason.
- **E2, E3.** The reach module follows E1, and `r-skip` now reaches the very state `NoFalseSkip` judges.
- **E4, E6.** Lines that held a rule and had no mark got one (comments only).
- **E5.** A call's new copy also takes the ask out of the set a leader change lost, so a taken call's copy is not sent once more. Robustness only.
- **E7.** `t-again` was added beside the reach table: it shows that E1 keeps what `dup` is for.
- **L2.** `NoFalseSkip` judges a skip only while it stands as the answer; under resend or `Retry` a skip turns into a resend in the same step. Harmless here *(reasoned)*.
- **L4.** The K-b forms fail `OneRun` on the resend runs: a candidate result, recorded.
- **L6.** Under C1 with resend, the `unknown` and the resend are one step, so no later ask goes between them; only the resend runs see it.
- **L7.** Under rechain no copy of a running call reaches a leader, so s06 can be caught only on the resend runs.
- **L9.** `r-cancel` is made for every K-b form; it would count only if s11 were caught.
- **P5.** s09 for K-b with C1 is caught on `nest`, beside the three worlds its row names, by `NoStuck`, which is in its row.
- **P6.** The need probes as recorded above.
- **P8.** s14's first planted line did not parse; `mutate.py --check` now parses every planted model, and ends "every mistake plants on one marked line (89 lines); 0 do not parse".
- **AF-5, AF-6.** s07 is tried on the worlds before the resend runs, so the record shows its rechain-way catch; `revive` is a required world for plants and probes too.
- **C1-3.** Lines 185, 218, 278, 283, 284, 502 and 503 hold parts of rules and carry no mark. None changes a number the pick reads; they were not marked.
- **S4-1.** The page says 85 % must be caught, each miss explained. It does not say what follows a rate under the bar. **Not the builder's (D19, as corrected after a check):** the page fixed the bar with no fallback, so by V5-40 item 3 whether the pick may stand below it goes to the owner, as card 0008's question 3. The builder's recommendation: the pick stands, and the bar is owed before the stream's code is merged. The page's rule that stops a pick is the named plants', and all 90 are caught. Every miss is explained. The four properties of S4-2 see 11 of the 12 misses that no required property looks at, and each holds on `ka-c1` and `kbg-c0` with no mistake planted, so none of those 11 hides a failure of the pick; the 4 pairs marked model gap, open are harms this model cannot show (misses.txt). The four properties and worlds that reach the misses marked dead or bound bring the rate to at most 88 of 107 (82.2 %); with the four model gaps closed too, 92 of 107 (86.0 %). The card says the rate plainly, as card 0002 did for models/slot-move's 82 %.
- **S4-2.** The four properties above (`DoorTrue`, `NoFalseSkipOwn`, `OkOwnNumber`, `NoLostOk`) would see real harms. Neither the page nor the decisions allow adding a property after the run, so they stay out of the model.
- **S4-3, S4C-4.** m64 is a two-line mistake: it changes the test (line 335) and the pick (line 337) of the table's one lookup. Changed in the test alone, TLC stopped with an error, not a verdict, so by the page's rule for errors it was changed and run again. Line 337 got the mark `@rule new:call.table`, a comment; the state counts are unchanged. The page asks for one-line mistakes, and no decision covers the two-line form.
- **The stopped run.** A restart stopped stage 4 after 95 pairs. Those were read back from their TLC outputs where the planted model and cfg were byte for byte the same (live runs made again), and 12 pairs were run new.
- **S4C-1.** m38, m39 and m42 on `ka-c1` were first classed equivalent. They are equivalent only in the model as run; on the pick as written they are caught (above). New class, "covered by a rule not written".
- **S4C-2.** m59's reason first said only `pipe` has two such calls; `nest-pipe` and `nest-cross` have them too. All three have no link loss, so the class "bound" stands.
- **S4C-3.** Stage 4 read the model as run, with the table, the reading of `skipped` and, for K-b, the cancel rule. The figures for the pick as written are above. **Decided after the run (D18):** the headline rate reads the model as run, since that is what stage 4's runner plants into; the pick as written (57.0 % on the pick's way) is given beside it. Neither reaches 85 %, so no step turns on the choice.
- **S4C-6.** The big bounds add no catch: none of the 47 pairs missed on the pick's way is caught on them (163 scratch runs).
- **S4C-8.** m60 and m65 on `kbg-c0` could as well be classed harmless; `kbg-c0`'s five misses that touch the cancel rule (m03, m57, m58, m59, m68) test a rule the count leaves unwritten (D16).

### When a card goes to the owner

By the page's list:

- **The pick leaves `O1Def` broken: not met.** `ka-c1` keeps `O1Def` on all 13 worlds *(checked)*.
- **The pick needs resend: not met.** All eight keep rechain *(checked)*.
- **The budget: met, as the page said it would be with any pick.** `ka-c1` needs 7 new records: its own `run.stream` (L2) and `client.wait` (L4), and the shared `hand.stream`, `hand.late`, `number.rechain` (L2), the relay's `unknown` (a clause of `route-forward.1`, L1) and `retry.number` (L4, slice 4). By layer: L1 1, L2 4, L4 2 *(counted: results/counts.md)*. Before the run the page counted L2 at 112 of its cap of 115. The card lists the records.
- **The pick breaks `O1All` where another survivor keeps it: met.** `ka-c1` breaks `O1All` on `loss`, `revive`, `retry` and `part`; `kag-c0`, `kah-c0` and the four K-b forms keep it on every world, the K-b forms only with the cancel rule (`call.cancel`) the count leaves unwritten: with it off, `kbg-c0` breaks `O1All` on the same four worlds, in 9 to 12 states, and under the real Raft port it then broke the order after `unknown` 2,814 times in `links`, 160 in `base` and 13 in `tail` on seeds 1 to 200, against `ka-c1`'s 1,680, 117 and 13 *(checked and measured, scratch, after the run)* *(checked)*. The card argues both, with the pick's shortest trace (`part`, 10 states, above): a link loss ends the client's wait while the call still runs, so the write behind it can land before the call's own change. The cost of the other side: the next form in the order, `kbg-c0`, costs 10 behind a call against `ka-c1`'s 3, and in the leader-path model it is red at the page's heal on `calls` by slow drain *(measured: models/leader-path)*.
- **The pick is a C1 form: met.** It rewords `write-surface.13` and API 3.6's line on one frame, since an ask behind its writer's unanswered call to its partition no longer leaves in that turn's frame. API 3.6's line on `await` in a loop changes under every form that keeps `O1Def`. The card argues the best surviving kernel form against it: by the order, `kbg-c0` (own records 2, cost 10, `O1All` kept everywhere only with `call.cancel`, a third record the count leaves unwritten; its resend runs fail `OneRun`, and it drains slowly under load), with `kag-c0`, which keeps `O1All` with its 2 records.
- **No candidate survives: not met.**

Three conditions are met, so a card goes, naming all three.

**Not a card, but in STATUS and the owner's weekly note with the pick, and named in the card:**

- One process's pipelined calls to one partition, and a write behind its own call there, now run one after another. Under `ka-c1` the client holds a later ask to the partition until the call answers: on `call-behind` the write to `p` waits 14 ticks and 4 commits, the write to `q` 4 ticks and 1 commit *(measured: models/leader-path)*.
- The reading of A-10 by writer, which binds every candidate. It also means `nest`, `nest-cross` and `chain` say nothing about order by writer (D15).
- The reading of A-10 after `unknown`. Here another survivor keeps `O1All` where the pick breaks it, so it is in the card, with the trace above.

### After the owner's answer (2026-12-02)

Card 0008 asked the owner to choose. The owner chose `kag-c0`, the form where the server refuses a later ask while the call runs (V5-44), not this page's pick `ka-c1`: the ranking fixed before the run recorded the order after `unknown` but did not require it, and `kag-c0` keeps that order with as many new records. Owed on this page, before the stream's code is merged: the one-line mistakes run on `kag-c0`, and DEV-03's 85 % (V5-44 item 3).

**What ran.** Stages 1 to 3 had already run on `kag-c0` (above): it passes every safety property, does not stall, keeps `O1Def` on all 13 worlds and `O1All` on the 12 with a fault, and every named plant that applies to it is caught. Stage 4 was left. It ran on `kag-c0` alone, with the same model, mistakes, worlds and runner: `PICK="kag-c0" JOBS=1 WORKERS=2 ./run.sh mutants`. Of the 68 one-line mistakes, 18 are not live on `kag-c0` by `mutants.txt`'s own column (m01, m03, m18 to m20, m22, m28, m29, m33, m40, m47, m49, m53, m57 to m59, m67, m68), so 50 pairs ran: 952 TLC runs, 2,908 s summed, inside the page's 4 hours. No run stopped with an error or past `LIMIT` *(measured; checked: results/mutants.md, the part on `kag-c0`)*. A second check ran every miss and 10 catches again on a copy of the model: all 33 pairs gave the same result, run by run (880 runs) *(checked, scratch)*.

**What changed in the model: nothing.** Only the report changed: `mutate.py` writes one stage 4 part of `results/mutants.md` per group of candidates run together, and from the old record it gives the old `mutants.md` byte for byte *(checked)*.

| | `kag-c0` |
|---|---|
| pairs | 50 |
| caught on the pick's way | 27 (54.0 %) |
| caught on any run | 33 (66.0 %) |
| as `kag-c0` would be built: on the pick's way, on any run | 30 (60.0 %), 32 (64.0 %) |

**DEV-03's 85 % is not met by `kag-c0` either** *(checked: results/mutants.md)*. On the pick's way the 27 first catches are by `NoStuck` 8, `Once` 5, `NoFalseSkip` 5, `OkTrue` 3, `O1Def` 3, and `SlotSeq`, `CanFinish` and `InOrder` 1 each *(counted: results/mutants.json)*. "As built" is the model with the two rules the count leaves unwritten switched off: the table of running calls and the reading of `skipped` (s06 and s18). With them off, `kag-c0` passes every safety property and `O1Def` on all 13 worlds with the same counts, and the 4 live runs hold. On the three resend runs it fails `OkTrue` with no mistake planted, as `ka-c1` did (S4C-3), so a catch by `OkTrue` does not count there (E13) *(checked, scratch)*.

**The 23 pairs not caught on the pick's way**, in the page's classes. Each one's evidence is in [misses.txt](misses.txt).

| Class | Pairs | Id, and why |
|---|---|---|
| caught on a resend run | 6 | m11, m30, m34, m54, m60, m62, the same six as for `ka-c1`: each harm needs a call sent again after `unknown`. m54's catch goes through the table, so as built it is caught on no run |
| equivalent | 4 | m13, m14, m26, as for `ka-c1`; m63 (under K-a a copy at the mark with another number never meets a live run of its own partition) |
| the property does not look | 5 | m43, m44, m46, m61, m66, as for `ka-c1` |
| dead on these worlds | 3 | m04, m32, as for `ka-c1`; m27 (below) |
| covered by a rule not written | 3 | m38, m39, m42, as for `ka-c1`: as built, `OkTrue` fails on `dup` in 6, 6 and 5 states |
| model gap, open | 1 | m45, as for `ka-c1` |
| bound | 1 | m64: on `retry` every copy is copy 1. With `C` 2 there, `NoStuck` fails in 15 states, and that world holds unplanted (367,290 states) |

*(checked: results/mutants.md, misses.txt; the scratch runs misses.txt names)*. Against `ka-c1`: m56 is caught here (`NoStuck` on `retry`, as for `kbg-c0`); m64 is not; m27 and m63 sit on the `busy` lines, which only `kag-c0` has.

**m27 is a real harm the page's worlds cannot show.** It drops the busy check's test of the writer, so a live run refuses an ask of any writer to its partition. A nested ask is then refused `busy` behind the run that waits for it: a stall. The test that is left compares the run's number with the ask's, numbers of two streams. In every script each nested ask holds 1, as does the run that would wait for it, so the test hides the stall. In two scratch scripts where W first writes `p`, so the outer calls hold other numbers (`Nest` and `NestCross` after that write), `NoStuck` fails in 11 and 17 states, and both scripts hold with no mistake planted *(checked, scratch)*. So the built check must test the writer, as `stream-numbers.16` says ("a later ask of that writer"). The leader-path model's check does *(checked: crates/sim/src/lead_path.rs, lead_plain.rs)*.

**Other ways to read the rate, for the record only.** None reaches 85 %. Each stays on one model: a catch found only with the table off is not added to one found only with it on.

- Leaving out the 4 equivalent pairs: 33 of 46 on any run (71.7 %).
- The model as run, with the four properties of S4-2 required: 36 of 50 on any run (72.0 %); with the bigger bounds beside the door, the two scratch scripts and `retry` with `C` 2 as well: 40 of 50 (80.0 %) *(counted from the scratch runs)*.
- As built, with the same: at most 38 of 50 (76.0 %) *(counted, not run)*. As built, leaving out the 2 pairs on the table's lines (m34, m64): 30 of 48 (62.5 %) on the pick's way, 32 of 48 (66.7 %) on any run.

**Still owed, before the stream's code is merged** (V5-44 item 3): DEV-03's 85 %. The owed run adds the four properties of S4-2, worlds that reach the misses marked dead or bound (for `kag-c0` also a script where an outer call and its nested ask hold different numbers, for m27, and `retry` with `C` 2, for m64), and closes the model gaps. If it falls short, the stream's code is not merged, and the bar goes back to the owner. The ledger's evidence of `stream-numbers.4`, `.6` and `.7` now names both models, and by V5-44 it stays "partial model:" until this run passes too. The other owed run, models/leader-path's, has passed: `kag-c0` meets all six of its conditions under real Raft *(checked: models/leader-path, "After the owner's answer")*.

### What goes in STATUS and the owner's weekly note

Written for the record before V5-44; what came after is in "After the owner's answer".

- **STATUS, under "Decided by the builder", one line:** the stream pick is `ka-c1` (K-a with the client wait C1, rechain after `unknown`), by the fixed order: all eight survive, seven keep `O1Def`, four hold nothing in Rust, three tie at 2 records, and the cost behind a call is 3 against 10 and 12; the runner-up is `kbg-c0`; the leader-path model confirms the pick.
- **Also in STATUS:** the stage 4 rate is under DEV-03's 85 % (56.1 % on the pick's way, 67.3 % on any run), with the misses explained here, the reading taken after the run that the headline rate reads the model as run (D18), and the question whether the pick may stand below the bar, which is the owner's (D19, card 0008 question 3). And: on the resend runs the pick as written fails `OkTrue` with no mistake planted, so a resend after `unknown` would need the table of running calls and the reading of `skipped` back *(checked, scratch)*. And the four properties the page lacks (S4-2), for the next model that judges answers.
- **The weekly note:** the pick and the runner-up; the card, with its three conditions; the reading of A-10 by writer; that calls and writes behind a call to one partition now run one after another; the stage 4 rate; the slice 4 notes (the same-ask retry failure, D4; K-b's gap, D13).

By the page's "What is written after the reading", these come next and are not done here: NOTES 49 closed for the stream; the "partial model:" evidence of `stream-numbers.4`, `.6` and `.7` replaced by both models; the records and rewords the pick needs, and the spec gaps both models met, each written into the spec before any code; slices.json's slice 1 models entry; and P5's two models run again with `sh probes/p5/run.sh`.

## The owed run (V5-44 item 3): the reading, fixed before it runs

This section was written on 2026-12-02, before the owed run, and it is not changed after it. Where the run shows it wrong, the result says so in its own lines, as "Readings taken where the page was silent or wrong" did. The end of this section lists what was known when it was written. Most numbers below come from scratch runs on copies of the model with this section's text, made before the reading was fixed; each is marked, and none is the owed run.

V5-44 item 3 owes DEV-03's bar before the stream's code is merged. The owed run adds the four properties the page lacked (S4-2), worlds that reach the misses marked dead or bound, and closes the model gaps; it runs the one-line mistakes on `kag-c0`. If it falls short, the stream's code is not merged, and the bar goes back to the owner.

### 1. What is judged

**The candidate: `kag-c0` alone.** It is the form taken (V5-44 item 1), and the bar guards the code that is merged. `ka-c1` and `kbg-c0` are not run again; their stage 4 records stay as they are, on the old model. So two of the four model gaps V5-44 counts are not run on the forms they were found on (section 4). This is listed for the owner (section 7).

**Two frames, both run, both fixed now.**

- **As built** (the judged frame). `kag-c0` with the rules slice 1 writes, and with the two rules the count leaves unwritten switched off: no table of running calls (`TableOn` false) and a call's `skipped` read as `ok` (`SkipRead` "ok"). That is exactly what the need probes s06 and s18 switch off.
- **As run** (the record frame). The same model with both rules on, as stage 4 of the record ran it.
- Both frames carry the changes of sections 2 to 4. So the record frame is not card 0008's model: the new line in `AnswerWrite` removes behaviour, and the new ghost variable splits states (section 4).
- The runner knows the two frames as two names, `kag-c0b` (as built) and `kag-c0r` (as run). Both are `kag-c0`; the name only picks the frame, so their results never mix with each other or with the record.

**Why the headline is as built.** It is the code slice 1 merges. Each reason below was on the record before any number in this section:

- Slice 1 writes neither the table of running calls nor the reading of `skipped`. NOTES 49 ("For slice 4") keeps them for a resend, and D12 wrote the relay's `unknown` (`route-forward.3`) in their place.
- Slice 1 never sends a call again after `unknown`: `stream-numbers.14` says the call is not sent again.
- S4C-3 already gave the forms "as written" beside the record's headline, and this page's "After the owner's answer" gave `kag-c0` "as built" beside it.

The choice is not argued as the stricter one, because it is not. On the pick's way, as built scores higher than as run for this candidate: in the record (30 of 48 against 27 of 50) and in the forecast (section 6). On any run, as run scores higher. So the frame moves the figure. That is why every frame's pass line is fixed below, before the run, and why the frame is listed for the owner (section 7). D18 read the record's headline as run, after its run; for the owed run, this section fixes the frame before it.

**Which runs count as built (the judged runs).**

- The 13 worlds of the record and the 8 new worlds of section 3, all with rechain (the pick's way after `unknown`). Each runs every safety property and the five properties of section 2.
- The `O1Def` run of each of those 21 worlds.
- The 4 live runs (`live`, `nest-live`, `chain-live`, `retry-live`).

These are the page's required runs, with the owed worlds added.

**The resend runs are not judged as built.**

- They model a step slice 1 does not make (`stream-numbers.14`), and the page ran them for the record, as the pick's step 2.
- As built, `kag-c0` fails `OkTrue` on all three with nothing planted *(measured, scratch)*. TLC stops at the first property that fails, so the others were not checked there.
- The as-built runner does not run them in stage 3 or stage 4.
- **What this costs, as built: no catch is known to be lost** *(reasoned, not run)*:
  - m11 is now caught on a judged run (section 4).
  - m30, m60 and m62 were caught on `rs-crash` by `OkTrue`. As built, `OkTrue` fails there unplanted, so by E13 those catches would not count.
  - m34 does not apply as built (below).
  - m54's catch went through the table (misses.txt).
  - m61's property, `NoLostOk`, cannot fire as built (below).
  - Not run: whether another property would catch m30, m60 or m62 on a resend run as built.
- In the record frame the resend runs count, as D17 read the record.

**The pairs.** One rule, stated now: a one-line mistake applies to a frame when its line is part of that frame's text as judged. Lines that carry a rule the frame switches off are not part of it.

- As built, that takes out m34 and m64. Their lines carry `new:call.table`, and every one of those lines is the table's switch or sits behind it (the branch that starts `ELSE IF TableOn`). As D8 read s08, planting them as built makes another form, not a mistake of this one. *(checked: CallStream.tla, mutants.txt)*
- No other pair live on `kag-c0` sits on such a line *(checked: mutants.txt)*.
- m69 and m70, the two mistakes of the new line in `AnswerWrite` (section 4), count in every figure, as D14 counted the mistakes of lines marked before stage 4.
- **As built: 50 pairs** (the record's 50, less m34 and m64, plus m69 and m70). **As run: 52 pairs.**

**Equivalent mistakes stay in.**

- DEV-03 asks for 85 % of the one-rule mutants made as DEV-10 says, and the spike figures it names (16 of 18 and 19 of 22) counted equivalent mutants in *(checked: the design record, REQUIREMENTS DEV-03; E17 part 1)*.
- E14b read the bar as met only when equivalent mutants are left out, which means it was not met as written; only E17b's "in the sense part 1 used" is loose *(checked: the design record)*.
- P5, models/slot-move and this page's record all counted them in *(checked: probes/p5/README.md, models/slot-move/README.md, results/mutants.md)*.
- Leaving them out would restate a MUST bar. That is the owner's (section 7). Figures with them out are given beside the headline, never in its place.

**What "equivalent" means here.** A pair is classed equivalent only when both hold:

1. A reason says no reachable state, at any bound, tells it apart from the unplanted model.
2. On every judged run of its frame it gives the same distinct states and the same depth as the unplanted model of that frame (the new model, not the record's counts, section 4).

E17's runner also compared a digest of the state graph. This runner keeps no graph, so (2) is support, not proof; the reason in (1) carries the class. Some lines act only in a state that no judged run of the frame reaches, though a run outside the frame shows them acting (m30, m60, m61, m62 as built). Those pairs are classed "dead in slice 1's frame", never equivalent.

**The pass lines, fixed now for every frame.** A frame passes at 85 % of its pairs, rounded up.

| Frame | Runs | Pairs | Pass line |
|---|---|---|---|
| **As built: the headline** | the judged runs | 50 | 43 |
| As run, the pick's way | the 21 worlds with rechain, their `O1Def` runs, the 4 live runs | 52 | 45 |
| As run, any run | the same, and the 3 resend runs | 52 | 45 |

Given beside, as figures only: each frame with its equivalent pairs left out (the pass line is then 85 % of the pairs left, rounded up), and the headline without its one catch by a direct check (below).

**The verdict.** It is the headline's: 43 or more of 50 caught is a pass, 42 or fewer is a fall-short. If a frame of the table gives the other verdict, the builder reports both, and the owner decides (V5-40 item 1). The stream's code is not merged before then.

**The catch rule is the record's** (E13, S4-5). A pair is caught when a property of its row fails on a run of its frame where that property holds with nothing planted. Every one-line row reads "safety O1Def", and "safety" now also holds the five properties of section 2.

**A catch by a direct check is marked.** `DoorRests` (section 4) checks the purpose of one guard almost directly. Its catch of m45 counts, as models/slot-move counted its direct check `Whole`, but it is marked "by a direct check", and the figure without it is given beside.

**Properties that cannot fire as built.**

- No judged run tells any ask `skipped` with nothing planted: `NotSkipped` holds on all 21 worlds *(measured, scratch)*. So, unplanted, `NoFalseSkip`, `NoFalseSkipOwn` and `NoLostOk` pass with no premise reached on every judged run. Those passes are vacuous, and they are recorded as such, not as evidence.
- Their catches still count, by E13: such a property holds unplanted there, and a mistake that makes a false skip makes a harm it sees. As built, `NoFalseSkip` catches s02, m31 and m37, and `NoFalseSkipOwn` catches m56 *(measured, scratch)*.
- **`NoLostOk` can never fire as built.** A call is told `skipped` only in `SkipTell`, when `SkipRead` is "unknown". Those lines carry no mark, so no one-line mistake brings that path back *(checked: CallStream.tla, mutants.txt)*. So one of the four owed properties adds nothing to the bar as built.
- **The page's vacuity rule, as built.** The page says a premise that is not reached makes the model fixed until it is. Here the reach check of `NoFalseSkip` (`r-skip`, a call told `skipped`) is not reached as built *(measured, scratch)*. That is the frame, not a weak model: as built, a call's `skipped` reads as `ok`. The harm `NoFalseSkip` guards on a call then shows as a false `ok`, which `OkTrue` reads, and `OkTrue`'s premise is reached (`r-ok`). So as built, `r-skip` and a `NotSkipped` check on each judged world must find their premise *unreached*. The model is not changed to reach them. This reading is listed for the owner (section 7).

**Stages 2 and 3 as built must show exactly this** (anything else stops the run before stage 4, and is reported; the model is not changed to fit):

- Every judged run passes with nothing planted, and the 4 live runs can finish *(measured, scratch: all 46)*. A failure here is a finding against the pick: it goes to the owner as a card (section 7).
- The 3 resend runs fail `OkTrue` with nothing planted. This is recorded.
- `r-skip` and the 21 `NotSkipped` checks are not reached (above).
- Every other reach check of `kag-c0` is reached:
  - the 17 other `r-` checks;
  - `t-again`, `x-revive` and the three `x-await` checks;
  - the three new door checks of section 2.
  
  All 25 were reached in scratch *(measured, scratch)*.
- The 12 named plants that apply to `kag-c0` are each caught by their row. **The rows of s05 and s10 are read with `OkTrue` added, as built only, marked as widened rows.**
  - The rows were written for the model as run. As built, both plants are seen only by `OkTrue`: s05 on `retry` (8-state trace), s10 on `dup` (7-state trace). Their rows' own properties do not fail on any judged run *(measured, scratch)*.
  - D11 already recorded s10's `OkTrue` catch on `dup`, outside its row, in the record.
  - This is the builder's call by V5-40 item 3, but it was known from scratch before it was fixed, so it is listed (section 7).
  - The other 10 are caught by their rows as built *(measured, scratch)*.
- The need probes:
  - s06, s18, s17s06 and s17s18 do not apply as built: each switches off what the frame already switches off.
  - s17 must be caught. As built, `OkTrue` fails on `dup` (7-state trace) *(measured, scratch)*, so the relay's `unknown` (`route-forward.3`) is shown needed in the built frame too.
  - s11 does not apply to `kag-c0` (its column).

**Stages 2 and 3 in the record frame** keep the record's rules. Every required run and every resend run passes with nothing planted; every reach check is reached; every named plant is caught by its row, unwidened. In scratch, all of these held: the 23 reach checks *(measured, scratch)*; s05 stuck on `retry-live`; s10 caught by `NoFalseSkip` on `rs-crash`; the other 10 named plants caught by their rows *(measured, scratch)*. A different outcome here is reported with the result. It does not change the judged frame's verdict.

### 2. The five properties

The four of S4-2, and `DoorRests`, which closes gap 1 (section 4). They go into `CallStream.tla` with what they need. None reads an operator whose line carries a mistake live on `kag-c0`: `CL`, `Marked`, `IsCall`, `Ended` and `StreamOf` carry no live mark *(checked: CallStream.tla, mutants.txt)*. `NoLostOk` is written out, not through `RunCommitted`, whose lines carry m12 to m14, since a property a mistake changes could "catch" that mistake falsely. `OkOwnNumber` reads only calls a run answered (`answeredBy[a] # 0`), so it never stops TLC with an error (S4-2's first text went through `RunById`, which does when `answeredBy` is 0); a call told `ok` with no run is `OkTrue`'s to see.

```tla
\* DOOR TRUE: a write told door (refused outside the log) has no committed entry.
DoorTrue == \A a \in Asks : status[a] = "door" =>
    ~\E i \in DOMAIN CL("g0") : CL("g0")[i].t = "w" /\ CL("g0")[i].a = a

\* NO FALSE SKIP, OWN RECORD: an ask told skipped has a committed record of its
\* own, not only its number.
NoFalseSkipOwn == \A a \in Asks : status[a] = "skipped" =>
    \E i \in DOMAIN CL("g0") : /\ CL("g0")[i].sid = StreamOf(a) /\ CL("g0")[i].n = num[a]
                               /\ Marked(CL("g0")[i]) /\ CL("g0")[i].a = a

\* OK FROM ITS OWN NUMBER: a call told ok got it from a run of its current number.
OkOwnNumber == \A a \in Asks : (IsCall(a) /\ status[a] = "ok" /\ answeredBy[a] # 0) =>
    \E r \in runs : r.id = answeredBy[a] /\ r.n = num[a]

\* NO LOST OK: a call is not told skipped while a run of its number ended in
\* this term with every record committed (its kept answer would be ok).
\* Written out, not through RunCommitted, whose lines carry mistakes.
NoLostOk == \A a \in Asks : (IsCall(a) /\ status[a] = "skipped") =>
    ~\E r \in runs : /\ r.a = a /\ r.n = num[a] /\ r.t = term /\ ~r.cancelled /\ Ended(r)
                    /\ \A g \in G : \A i \in DOMAIN log[g] : log[g][i].run = r.id => i <= ci[g]
                    /\ ~\E m \in msgs : m.g = "g1" /\ m.run = r.id

\* DOOR RESTS (gap 1): the log a write's door refusal was judged on is still
\* the start of g0's log: every later leader holds what the refusal read.
DoorRests == \A a \in Asks : status[a] = "door" =>
    /\ Len(doorBasis[a]) <= Len(log["g0"])
    /\ SubSeq(log["g0"], 1, Len(doorBasis[a])) = doorBasis[a]
```

**The one new variable, `doorBasis`, is a ghost.** No step reads it. The full change:

```tla
VARIABLES ...,
          roughAfterRetry,  \* ghost for the live run: a fault after a retry began
          doorBasis         \* ghost: doorBasis[a], the log a refusal of write a told door was judged on

vars == <<grp, cli, ldr, oth, roughAfterRetry, doorBasis>>

\* in DoorRefuse: the refusal keeps the log it was judged on
    /\ refusing' = refusing \cup {[a |-> m.a, n |-> m.n, c |-> m.c, at |-> Len(log["g0"]),
                                   basis |-> log["g0"]]}

\* in Init
        /\ doorBasis = [a \in Asks |-> <<>>]

\* when a write is told door, the ghost keeps the basis of the refusal answered
DoorGhost == doorBasis' = [a \in Asks |->
    IF status[a] # "door" /\ status'[a] = "door"
    THEN (CHOOSE x \in refusing \ refusing' : x.a = a).basis
    ELSE doorBasis[a]]
Calm == CalmStep /\ UNCHANGED roughAfterRetry /\ DoorGhost
Rough == RoughStep /\ RoughMark /\ UNCHANGED doorBasis
```

The `CHOOSE` never runs over an empty set. `DoorAnswer` is the only step that sets `door`, and it takes out of `refusing` exactly the one refusal it answers, whose `a` is the write told `door` *(checked: CallStream.tla)*. A `CHOOSE` over an empty set would stop TLC with an error, not a verdict.

**The reach checks** go into `CallStreamReach.tla` beside the others. As there, each says "the premise is never reached".

```tla
NotDoor     == ~\E a \in Asks : status[a] = "door"
NotDoorBack == ~\E a \in Asks : status[a] = "door" /\ Len(doorBasis[a]) > 0
\* a refusal at the door judged on a log end that has not committed yet (what m45 answers early)
NotDoorTail == ~\E x \in refusing : x.at > ci["g0"]
NotSkipped  == ~\E a \in Asks : status[a] = "skipped"
```

**With nothing planted, they hold on every judged run, in both frames** *(measured, scratch)*.

- Every safety property, the five and `O1Def` pass on all 21 worlds.
- Both frames give the same count on every world.
- The 4 live runs can finish in both frames:
  - `live`: 2,519 states, 27 goals;
  - `nest-live`: 583 states, 16 goals;
  - `chain-live`: 3,730 states, 23 goals;
  - `retry-live`: 18,181 states, 6,783 judged, 31 goals;
  - 0 cannot finish in each.
- The resend runs:
  - as built, `OkTrue` fails on all three (after 737, 3,598 and 490 states);
  - as run, all three pass (95,594, 74,413 and 225,134 states).

| World | Distinct states, both frames *(measured, scratch)* | The record's count (old model) |
|---|---|---|
| `core` | 83 | 83 |
| `nest` | 555 | 555 |
| `pipe` | 1,021 | 1,021 |
| `other` | 1,554 | 1,564 |
| `chain` | 3,679 | 3,679 |
| `crash` | 4,096 | 4,138 |
| `loss` | 9,442 | 10,325 |
| `part` | 6,513 | 6,650 |
| `revive` | 35,245 | 39,394 |
| `dup` | 31,468 | 32,766 |
| `nest-pipe` | 14,217 | 14,217 |
| `retry` | 15,175 | 15,423 |
| `nest-cross` | 256,326 | 256,326 |
| `wnest` | 70 | new |
| `wnx` | 2,717 | new |
| `wnest-crash` | 3,088 | new |
| `loss-dup` | 9,442 | new |
| `revive-dup` | 35,245 | new |
| `loss-c2` | 327,733 | new |
| `retry-c2` | 341,206 | new |
| `wnx-crash` | 1,044,408 | new |

*(The record's counts: checked, results/runs.txt.)*

**Their premises are reached, unless the frame rules them out** *(measured, scratch)*:

- `DoorTrue`: a write told `door` (`NotDoor`), on all five worlds with the door, in 26 to 63 states.
- `DoorRests`:
  - a write told `door` on a log that was not empty (`NotDoorBack`), on all five, in 1,149 to 4,337 states;
  - a refusal judged on a log end that had not committed (`NotDoorTail`), on all five, in 287 to 749 states.
- `OkOwnNumber`: a call told `ok` by a run, as `r-ok` and `r-retry` reach as built (20,350 and 41,063 states).
- `NoFalseSkipOwn` and `NoLostOk`:
  - as built, not reached (section 1);
  - as run, `r-skip` reaches a call told `skipped` on `rs-crash`.

### 3. A world for each miss marked dead or bound

Each new world runs every safety property, the five and `O1Def`, as the 13 do, in both frames. Its constants follow the order of `configs.py`: Script, C, MaxCrash, MaxDup, MaxLoss, Retry, Door; Timeout is off in each.

| Miss | Its class in the record | World | Constants | What the planted mistake does there, as built *(measured, scratch)* |
|---|---|---|---|---|
| m27 | dead on these worlds | `wnest` | `WNest`, 1, 0, 0, 0, no, no | `NoStuck` fails, 11-state trace |
| m27 | | `wnx` | `WNestCross`, 1, 0, 0, 0, no, no | `NoStuck` fails, 17-state trace |
| m27 | | `wnest-crash` | `WNest`, 1, 1, 0, 0, no, no | `NoStuck` fails, 11-state trace |
| m27 | | `wnx-crash` | `WNestCross`, 1, 1, 0, 0, no, no | (caught on `wnest` first) |
| m43 | the property does not look | `loss-dup` | `PCP`, 1, 1, 1, 1, no, yes | `DoorTrue` fails, 13-state trace |
| m43 | | `revive-dup` | `PCP`, 1, 2, 1, 1, no, yes | `DoorTrue` fails, 8-state trace |
| m46 | the property does not look | `loss-c2` | `PCP`, 2, 1, 0, 1, no, yes | `DoorTrue` fails, 8-state trace |
| m64 | bound | `retry-c2` | `CP`, 2, 1, 0, 1, yes, no | as built m64 does not apply (section 1); as run, `NoStuck` failed there in 15 states on the old model *(checked, scratch: misses.txt)* |

The two new scripts, beside the others:

```tla
[] Script = "WNest" -> << WriteTo("p"), CallOn("p", 0, <<Ask(3), Wr("p")>>), CallOn("p", 2, <<Wr("p")>>) >>
[] Script = "WNestCross" -> << WriteTo("p"), CallOn("p", 0, <<Ask(4)>>), CallOn("q", 0, <<Ask(5)>>),
                              CallOn("q", 2, <<Wr("q")>>), CallOn("p", 3, <<Wr("p")>>) >>
```

They are `Nest` and `NestCross` after one write to `p`, so each outer call holds another number than its nested ask. In every old script each nested ask holds 1, and so does the run that would wait for it, so m27's stall stayed hidden (misses.txt).

Notes on the worlds:

- **`loss-dup` and `revive-dup`.** With nothing planted they have exactly `loss`'s and `revive`'s states. Beside the door, a relay never forwards a write twice (`~Door` in `DeliverKeep`). Only m43, which drops that guard, makes the second forward. That is the point of these worlds.
- **m44 and m66 need no new world.** `DoorTrue` fails for m44 on `revive` (9-state trace). `OkOwnNumber` fails for m66 on `retry` (11-state trace) *(measured, scratch)*.
- **`retry-c2` stays in the judged set as built,** though the pair it was made for does not apply there. The page says no world moves out of the required set, and dropping a world because a forecast says it catches nothing would be choosing runs by the forecast. It costs about 45 s for each pair run in full *(measured, scratch)*.
- **m04 and m32 get no world.** Each needs the model to grow past the page's scope. They stay misses, and this is listed for the owner (section 7): V5-44 promised worlds for the misses marked dead.
  - **m04** puts a run's ask to another group in W's session stream. Its harm needs W's own asks to reach `g1`, so that they collide there. A script alone cannot do that, whatever misses.txt's note says. In this model a root ask always goes to `g0` (`Copy` sets `g` to "g0"), and the page keeps `g1` only for the script whose handler writes to another group ("What is modelled"). A stream's numbers, its holes and the "number before" are kept by stream alone, not by group (`NextNum`, `Before`, `holes`). Asks of W to `g1` need all of these by group: about ten lines, six of them marked, so the mistakes on those lines change too *(checked: CallStream.tla, "What is modelled"; the line count reasoned)*.
  - **m32** answers `ok` to a repeat with no record. It needs floors, the oldest number a server still keeps, and the page leaves floors out ("every answer is kept") *(checked: misses.txt, "What is not modelled")*.
- **No big bounds are added.** None of the 47 pairs missed on the pick's way was caught on them for `ka-c1` and `kbg-c0` (S4C-6).

### 4. The model gaps, and a fix to how a write is answered

V5-44 counts four model gaps. They are the four pairs card 0008 classed "model gap, open": m45 on `ka-c1` and on `kbg-c0`, and m60 and m65 on `kbg-c0`. On `kag-c0` the record has one: m45 *(checked: misses.txt)*. Two gaps lie behind them.

**Gap 1: the door reads nothing (m45). Closed, by a direct check.**

- m45 lets a refusal at the door be answered before the log end it was judged on commits. In the model the door is a free choice, so a refusal judged on a log that a new leader then drops looks like any other refusal. Nothing failed, and `DoorTrue` held.
- The ghost and `DoorRests` close it. A refusal now carries the log it read. `DoorRests` asks that this log is still the start of `g0`'s log while the write stands told `door`.
- Why it holds unplanted *(reasoned; measured, scratch)*:
  - a refusal is answered only once its log end has committed (`ci["g0"] >= x.at`);
  - a leader change empties the refusals, so within one term the log only grows;
  - committed entries are never dropped.
- With m45 planted, a leader change drops part of the log the refusal read, while the write stays told `door`. As built, `DoorRests` fails on `loss`, `revive` and `loss-c2` (after 1,488, 2,164 and 4,612 states, 9-state traces) *(measured, scratch)*. `DoorTrue` does not see it: the write told `door` has no entry *(reasoned; the record's scratch runs agree, S4-1)*.
- **Honest limits.**
  - `DoorRests` is close to the guard it checks. It reads the rule's purpose ("the log end it was judged on has committed", `writer-judging.2`) as a state every later leader must keep, not the user's harm.
  - It was chosen after a scratch run had shown it sees m45. So its catch is marked "by a direct check", and the figure without it is given beside.
  - The other way to close gap 1, a door that reads rows, would show the harm in users' words, but needs rows in the model.

**Gap 2: an answer is not a message from the leader (m60, m65 under K-b). Not closed.**

- The model reads every answer from shared state, limited by term, not from a message the leader sent.
- For `kag-c0`:
  - m65 is caught: `OkTrue` on `nest` *(measured, record and scratch)*;
  - m60 lives only in the answer to a repeat of a call, and as built no copy of a call that a leader took reaches a leader again (L7). So closing this gap changes no `kag-c0` pair *(reasoned)*.
- The K-b pairs (m60 and m65 on `kbg-c0`) stay open, since `kbg-c0` is not run. This is listed for the owner (section 7).

**A fix to the model: a write's `ok` is the answer to its latest copy.**

- The record's model gives a write `ok` from its committed entry ("P5's Learn"), even while its latest copy is still on its way or was refused. Every other answer in the model takes only the answer to the latest copy (`Latest`), as `client-sessions.1` says (slice 1): a client accepts only the answer to the latest copy it sent.
- The fix is one line in `AnswerWrite`:

```tla
\* A write's answer: once its entry committed (P5's Learn), and only as the
\* answer to its latest copy (client-sessions.1).
AnswerWrite(a) ==
    /\ ~IsCall(a) /\ status[a] = "none" /\ num[a] # 0
    /\ ~InFlight(a) /\ gapped[a] = <<>>                             \* @keeps client-sessions.1
    /\ \E i \in 1..ci["g0"] : ...   (unchanged)
```

- **When it was found.** While reading m11's miss after the record. It was tried in scratch, with m11 planted, before this reading was fixed. It is the builder's model fix, disclosed here because it moves a pair.
- **What it takes away.** A write told `ok` before the answer to its latest copy. With the ghost of section 2, distinct states drop on 13 of the 21 worlds:
  - `loss` 10,356 to 9,442;
  - `revive` 39,547 to 35,245;
  - `dup` 32,766 to 31,468;
  - `loss-c2` 391,615 to 327,733;
  - `wnx-crash` 1,156,284 to 1,044,408;
  - the goal states of `live` 34 to 27, and of `retry-live` 38 to 31.
  
  *(measured, scratch)*
- **The ghost changes counts too.** It splits states though no step reads it: for example `loss` 10,325 in the record to 10,356, `revive` 39,394 to 39,547 *(checked: results/runs.txt; measured, scratch)*. So no record count can stand in for the new model's, and the test for an equivalent pair uses the new counts (section 1).
- **What it shows.** With m11 planted, a write's copy at the mark is refused `gap` for ever; its answer can no longer come from the log, so it waits for ever. As built, `NoStuck` fails on `loss` and `dup` (12- and 13-state traces), and on five more of the old worlds *(measured, scratch)*. In the record, m11 was caught only on a resend run.
- **No other catch is lost with it.** Each of the 30 catches the record gives as built (the 27 of the pick's way, and m38, m39, m42) is still caught on its record place with the line in *(measured, scratch)*. In the judged model, four are now caught first by another property of their row: m07, m23 and m25 by `OkTrue`, not `NoFalseSkip`, and m56 by `NoFalseSkipOwn`.
- **Its two mistakes count.** By DEV-10 (d), each guard gets one:
  - m69 drops `~InFlight(a)`;
  - m70 drops `gapped[a] = <<>>`.
  
  Both are forecast misses. Each passes every safety property and the five on all 21 worlds as built; their `O1Def` and live runs were not run *(measured, scratch)*. The ghost and the properties get no mistakes, as properties never did.

### 5. The run

**Before it, in the repo, each as its own commit:**

- `CallStream.tla`:
  - the constant `Frame` ("run" or "built"), with `TableOn` and `SkipRead` read from it;
  - the two scripts;
  - the ghost;
  - the five properties;
  - the `AnswerWrite` line with its mark.
- `CallStreamReach.tla`: the four reach checks.
- `configs.py`:
  - the two runner names and their frame;
  - the eight worlds, for those two names only;
  - the five properties in their safety runs;
  - the door reach checks;
  - `r-skip` and `NotSkipped` as "must not be reached" as built.
- `run.sh`: the want "unreached".
- `mutants.txt`:
  - m69 and m70;
  - the four rows whose old text sits on the frame's two lines (s06, s18, s17s06, s17s18).
- `mutate.py`:
  - the two names (frame, applies, n/a, widened rows, judged runs only as built);
  - the eight worlds;
  - the five properties;
  - a report part for each frame.
- A second reader reads the changes against this section before the run (the page's rule). A finding of theirs that changes the model makes every run be made again.
- The model changes for every candidate, so the other candidates' records stay tied to the commit before these changes; they are not run again.

**Commands**, after the changes:

```sh
export TLA_JAR=<the tools jar>
python3 mutate.py --check                           # 91 lines, each plants and parses
JOBS=2 WORKERS=2 ./run.sh kag-c0b                   # stages 1 to 3, as built (judged)
JOBS=2 WORKERS=2 ./run.sh kag-c0r                   # stages 1 to 3, as run (the record frame)
JOBS=2 WORKERS=2 PICK=kag-c0b ./run.sh mutants      # stage 4, as built (judged)
JOBS=2 WORKERS=2 PICK=kag-c0r ./run.sh mutants      # stage 4, as run (the record frame)
```

**Order and rules.**

1. Stages 1 to 3 as built. They must show what section 1 lists. If not, the run stops there.
2. Stages 1 to 3 in the record frame. Recorded, as section 1 says.
3. Stage 4 as built: the 50 pairs, on the judged runs only.
4. Stage 4 in the record frame: the 52 pairs, the resend runs included, as the record ran.

**A run past `LIMIT`** (900 s).

- An unplanted run past `LIMIT` in stages 1 or 2 follows the page's rule: the world is cut in the page's order, for both frames alike, and every run is made again before stage 4.
- A planted run past `LIMIT` in stage 4 counts as not catching on that run. The pair's other runs go on, and the run is listed with its world and time.
- No world is cut after stage 4 has started.
- The risk is low. The slowest run with nothing planted, `wnx-crash`'s `O1Def` run, took 102 s, and no planted run took more than 87 s *(measured, scratch, two runs side by side)*.

**Time.**

- Each frame's stage 4 gets the page's 4 hours of runs, summed (`BUDGET` 14,400 s). A pair not run in that time is listed "not run" and counts as not caught.
- One pass of the 46 judged runs with nothing planted took 398 s summed *(measured, scratch, two runs side by side)*.
- Stage 4 as built runs about 13 pairs in full (the forecast misses), and the catches stop early: about 1.5 to 2 hours summed *(reasoned)*.
- In the record frame, about 17 pairs run in full, and the resend runs too: about 2.5 hours summed *(reasoned)*.
- With stages 1 to 3, both frames take about 2.5 hours of wall time with 2 jobs *(reasoned)*.
- DEV-03 also asks the model to finish within an hour on this box at its stated bounds *(checked: the design record, REQUIREMENTS DEV-03)*. The largest single run takes under 2 minutes *(measured, scratch)*.

**What is recorded where.**

- `results/runs.txt`: stages 1 and 2, one line per run, under each runner name.
- `results/mutants.json`: every result, under its runner name.
- `results/mutants.md`:
  - a part "The owed run, as built (judged)", with the headline and the pairs that do not apply, with why;
  - a part "The owed run, as run (the record frame)".
  - The record's parts stay byte for byte.
- `misses.txt`: one row per miss and frame, with its class and reason. The classes are the record's, with two more:
  - "dead in slice 1's frame";
  - "acts, no harm seen" (the line changes the states, and no required property fails).
- This page: a Results part "The owed run", with every figure of the pass-line table, the figures beside, and the time.

**What follows.**

- **A pass** (43 or more of 50, and no frame of the table giving the other verdict):
  - this bar no longer holds the stream's code back;
  - the "partial model:" evidence of `stream-numbers.4`, `.6` and `.7` names both models;
  - NOTES 49 closes for the stream;
  - STATUS gets one line under "Decided by the builder";
  - slices.json's slice 1 entry names the required runs.
- **A fall-short** (42 or fewer):
  - the stream's code is not merged, and the bar goes back to the owner (V5-44 item 3) as a card, with the headline, the figures beside it, and each miss explained;
  - slice 1a goes on meanwhile;
  - the builder does not read the bar again, and adds no world or property after the run to reach it. Anything added after the run is marked "found after the run" and reported apart.
- **The frames disagree:** the card goes to the owner, as above, with both verdicts.

### 6. Forecast (a forecast, not a result)

From the record and the scratch runs listed at the end; not from a run of the owed stage 4.

**As built, the headline: 37 of 50 (74.0 %), six short of the 43 needed.**

- **The 37 catches.** Each was caught in scratch on a judged run where its property holds unplanted *(measured, scratch)*:
  - The 30 the record gives as built:
    - m02, m05, m06, m07, m08, m09, m10, m12, m15, m16, m17, m21, m23, m24, m25, m31;
    - m35, m36, m37, m38, m39, m41, m42, m48, m50, m51, m52, m55, m56, m65.
  - m27: `NoStuck` on `wnest`.
  - m43: `DoorTrue` on `loss-dup`.
  - m44: `DoorTrue` on `revive`.
  - m46: `DoorTrue` on `loss-c2`.
  - m66: `OkOwnNumber` on `retry`.
  - m11: `NoStuck` on `loss`.
  - m45: `DoorRests` on `loss`, by a direct check.
- **The 13 misses**, with their forecast class:
  - **m13, m14, m63: equivalent.**
    - Record. They keep the unplanted counts on the three biggest new worlds *(measured, scratch)*.
  - **m26: acts, no harm seen.**
    - Equivalent in the record.
    - Not equivalent by section 1's test: it changes the counts on `loss-c2` and `retry-c2` *(measured, scratch)*.
  - **m54: acts, no harm seen.**
    - It only makes an ask wait longer behind a stale run (misses.txt).
  - **m30, m60, m61, m62: dead in slice 1's frame.**
    - Their lines act only in the answer to a repeat of a call (L7), or on a call told `skipped` (m61) *(reasoned)*.
  - **m32 and m04: dead on these worlds** (section 3).
  - **m69, m70: acts, no harm seen** (section 4).
  - What was run for the misses:
    - All 11 old misses: the three biggest new worlds *(measured, scratch)*.
    - m69 and m70: every safety property on the 21 worlds *(measured, scratch)*.
    - Their other runs: not run.

**Beside it** *(forecast; each figure with its own pass line)*:

| Frame | Caught | Pass line | Verdict |
|---|---|---|---|
| **As built, the headline** | **37 of 50 (74.0 %)** | 43 | short by 6 |
| As built, without the catch by a direct check (m45) | 36 of 50 (72.0 %) | 43 | short by 7 |
| As built, the strict equivalents out (m13, m14, m63) | 37 of 47 (78.7 %) | 40 | short by 3 |
| As built, the record's four equivalents out (m13, m14, m26, m63) | 37 of 46 (80.4 %) | 40 | short by 3 |
| As run, the pick's way | 35 of 52 (67.3 %) | 45 | short by 10 |
| As run, any run | 41 of 52 (78.8 %) | 45 | short by 4 |
| As run, any run, the strict equivalents out | 41 of 49 (83.7 %) | 42 | short by 1 |
| As run, any run, the record's four equivalents out | 41 of 48 (85.4 %) | 41 | a pass, by no margin |

- As run, the pick's way is the record's 27, plus m11, m27, m43, m44, m45, m46, m64 and m66 *(reasoned from scratch runs on the model before the line)*.
- As run, any run adds the record's resend catches m30, m34, m54, m60 and m62, and m61 by `NoLostOk` on `rs-crash` *(the record; scratch on the model before the line)*.
- As run, the misses would be:
  - m04 and m32;
  - m38, m39 and m42 (the rules the frame keeps cover for them);
  - the four the record calls equivalent;
  - m69 and m70.

**So the headline is forecast to fall short**, and so is every frame that counts equivalent mistakes in. One frame passes, with nothing to spare: the record frame, on any run, with the record's four equivalents left out. That frame needs two choices that are the owner's: a frame with two rules slice 1 does not write and a resend it never makes, and DEV-03 restated. It also counts m26 out, which section 1's test would keep in.

What moves the rate most:

- the frame: as run on any run adds 4 catches and 2 pairs;
- equivalent pairs in or out: 3 or 4 pairs;
- the two pairs of the new line: without them, 37 of 48 (77.1 %), still four short of 41;
- the direct check: 1 catch.

Without the `AnswerWrite` line (no m11 catch, no m69 or m70), the headline would be 36 of 48 (75.0 %), five short of 41 *(reasoned)*. So the fix does not move the rate toward a pass.

### 7. Choices that may be the owner's (V5-40)

By V5-40 item 1, the owner holds promises: a bar added, dropped or restated. By item 3, the builder fixes how a test is read (which runs, which count) before it runs. Each choice below is fixed here, before the run. Each is listed because it could be read as restating DEV-03 or V5-44, or because it was made knowing a scratch result.

1. **The frame and the runs: as built, on the judged runs.**
   - Why the owner's: card 0008's 86 % was projected as run, on any run, and the owner chose with that figure in view.
   - The card did not make this question the owner's under the option taken: the line on "which runs the bar counts" is in another option's case against. V5-40 item 3 gives it to the builder.
   - It is listed because the frames give different figures. Every frame's pass line is fixed above. If the frames' verdicts differ, the owner decides. The owner may also set the frame before the run.
2. **Equivalent pairs count in.**
   - Why the owner's: leaving them out would restate a MUST bar, and every frame that counts them in is forecast to fall short.
   - Recommended: in, as DEV-03 is written and as the house counted; the other figures beside.
3. **Only `kag-c0` is judged.**
   - Why the owner's: card 0008's figures counted `ka-c1` and `kbg-c0` together, and V5-44 asks to close "the four model gaps", two of which are `kbg-c0`'s.
   - Recommended: `kag-c0` alone, since it is the code merged.
4. **Gap 2 is not closed.**
   - Why the owner's: V5-44 promised the gaps closed.
   - Closing it needs answers as messages from the leader. It changes no `kag-c0` pair *(reasoned)*.
5. **No world for m04 or m32.**
   - Why the owner's: V5-44 promised worlds for the misses marked dead.
   - Each needs the model to grow past the page's scope: W's asks to `g1` with numbers by group ("What is modelled" keeps `g1` for a handler's write), or floors ("What is not modelled"). They count as misses.
6. **The mistakes are the page's hand-listed 68, and the 2 of the new line; not DEV-10 (d)'s mechanical set.**
   - Why the owner's: DEV-10 (d) says mutants are made mechanically from the model text, never hand-picked.
   - The list has no "swap two updates" kind, and has a "read the wrong place" kind that DEV-10 (d) lacks. P5 and models/slot-move listed theirs by hand too, and said so.
7. **m34 and m64 do not apply as built**, by the rule of section 1. The builder's, listed because it moves the denominator.
8. **The rows of s05 and s10 are widened with `OkTrue` as built.**
   - The builder's (V5-40 item 3, as D7 widened s07's row).
   - Listed because the page's test of model strength passes in the judged frame only through them, and that was known from scratch.
9. **The vacuity rule, as built.**
   - `r-skip` and `NotSkipped` must stay unreached, rather than the model being fixed until they are reached.
   - `NoLostOk` cannot fire as built, so one of V5-44's four owed properties adds nothing to the bar there.
   - `NoFalseSkip` and `NoFalseSkipOwn` still catch planted mistakes.
10. **The `AnswerWrite` line**, a model fix found after the record and tried in scratch before this reading. The builder's, disclosed. Without it, the forecast is 36 of 48 (75.0 %).
11. **`DoorRests`**, a direct check chosen after a scratch run showed it sees m45. The builder's, disclosed; the figure without it is given.
12. **A failure of `kag-c0` with nothing planted** on the changed model would be a finding against V5-44's pick. It goes to the owner as a card; the model is not tuned to pass. None was seen in scratch.

What follows a fall-short is already fixed by V5-44 item 3: no merge, and the bar goes back to the owner.

### What was known when this was written

- **The record** *(checked: results/mutants.md, misses.txt)*:
  - `kag-c0`: 50 live pairs; 27 caught on the pick's way (54.0 %), 33 on any run (66.0 %).
  - As built: 30 of 48 on the pick's way (62.5 %), 32 of 48 on any run (66.7 %).
  - Card 0008: 60 of 107 and 72 of 107 for `ka-c1` with `kbg-c0`.
- **Earlier scratch numbers, on the model before the line**, in misses.txt and in "After the owner's answer":
  - m27 fails `NoStuck` on the two scripts (11 and 17 states);
  - m64 fails `NoStuck` on `retry` with C 2 (15 states);
  - m43 fails `DoorTrue` beside the door with `MaxDup` 1;
  - m46 fails `DoorTrue` with C 2;
  - m44 fails `DoorTrue` on `revive`;
  - m66 fails `OkOwnNumber` on `retry`;
  - m61 fails `NoLostOk` on `rs-crash` and `rs-loss`;
  - as built, m38, m39 and m42 fail `OkTrue` on `dup`.
- **Scratch runs made for this reading, on copies of the model with this section's text**, with the page's settings (2 workers, `-fp 31`, two runs side by side). Nothing in the repo was changed. *(measured, scratch)*
  - **With nothing planted, both frames:**
    - every judged run;
    - the resend runs;
    - every reach check of `kag-c0`, and the four new ones;
    - `NotSkipped` on the 21 worlds as built.
  - **Planted:**
    - the 30 as-built catches, each on its record place;
    - the 7 new catches;
    - the 12 named plants and s17, in both frames;
    - the 11 old forecast misses, on the three biggest new worlds;
    - m69 and m70 on the 21 worlds.
  - No other planted mistake was run. So the 13 misses are forecast on every other run, and the record frame's catches are forecast.

## The owed run: the result (2026-12-03)

Run on 2026-12-03, from 00:47 to 03:39, on the model as the section above left it. Nothing in the model, the runner or the reading changed during the run *(checked: git log)*. The section above, fixed before the run, is the reading; it is not changed here.

### In short

**A fall-short.** As built, the headline is **37 of 50 (74.0 %)**. The pass line was 43, so it falls short by 6. Both figures of the record frame fall short too. So, as V5-44 item 3 and section 5 fixed:

- the stream's code is not merged;
- the bar goes back to the owner as a card, with the headline, the figures beside it, and each miss explained;
- slice 1a goes on meanwhile;
- nothing is added after the run to reach the bar.

**The run gave exactly the forecast of section 6** *(checked: results/mutants.md against section 6)*:

- as built, the same 37 catches and the same 13 misses, each in its forecast class;
- as run, 35 on the pick's way and 41 on any run, with the same 11 pairs caught on no run and the same 6 caught only on a resend run.

### The pass-line table

| Frame | Runs | Pairs | Caught | Pass line | Verdict |
|---|---|---|---|---|---|
| **As built: the headline** | the judged runs (46) | 50 | **37 (74.0 %)** | 43 | **short by 6** |
| As run, the pick's way | the 21 worlds with rechain, their `O1Def` runs, the 4 live runs (46) | 52 | 35 (67.3 %) | 45 | short by 10 |
| As run, any run | the same, and the 3 resend runs (49) | 52 | 41 (78.8 %) | 45 | short by 4 |

The frames agree: each falls short *(checked: results/mutants.md)*.

### The figures beside

Figures only, each with its own pass line (85 % of its pairs, rounded up). "The equivalent pairs" are the three this run classed equivalent (m13, m14, m63). "The record's four" adds m26, which the record called equivalent and section 1's test does not (as built it acts on 6 of the judged runs).

| Frame | Caught | Pass line | Verdict |
|---|---|---|---|
| As built, without the catch by a direct check (m45, `DoorRests`) | 36 of 50 (72.0 %) | 43 | short by 7 |
| As built, the equivalent pairs out | 37 of 47 (78.7 %) | 40 | short by 3 |
| As built, the record's four out | 37 of 46 (80.4 %) | 40 | short by 3 |
| As run, the pick's way, without the direct check | 34 of 52 (65.4 %) | 45 | short by 11 |
| As run, any run, without the direct check | 40 of 52 (76.9 %) | 45 | short by 5 |
| As run, the pick's way, the equivalent pairs out | 35 of 49 (71.4 %) | 42 | short by 7 |
| As run, any run, the equivalent pairs out | 41 of 49 (83.7 %) | 42 | short by 1 |
| As run, the pick's way, the record's four out | 35 of 48 (72.9 %) | 41 | short by 6 |
| As run, any run, the record's four out | 41 of 48 (85.4 %) | 41 | reaches its line, by no margin |

Read strictly, without reruns made after the run, m63 as built is not equivalent, and the second row is 37 of 48, short by 4 (see "Found after the run").

One figure beside reaches its line, as section 6 forecast. It needs three readings at once: the record frame, with two rules slice 1 does not write and a resend it never makes; equivalent pairs left out, which restates DEV-03; and m26 counted as equivalent, which section 1's test does not allow.

### What ran

**Stages 1 to 3 showed exactly what section 1 asked, in both frames** *(checked: results/runs.txt, results/mutants.md)*.

- As built:
  - all 21 worlds pass every safety property and the five new ones, and keep `O1Def`; the 4 live runs can always finish;
  - the 3 resend runs fail `OkTrue` with nothing planted, as expected;
  - `r-skip` and the 21 `NotSkipped` checks are not reached; the other 25 reach checks are reached;
  - the 12 named plants are caught, s05 and s10 by their widened rows; s17 is caught by `OkTrue` on `dup`;
  - s06, s18, s17s06 and s17s18 do not apply.
- As run: every required and resend run passes with nothing planted; every reach check is reached, `r-skip` included; every named plant is caught by its own row; the need probes end as they did for `kag-c0` in the record.

So the judged frame met its gate, and stage 4 ran: 50 pairs as built (m34 and m64 do not apply), 52 as run.

**Where the catches came from.** As built, the 37 first catches are by `OkTrue` 9, `NoStuck` 9, `Once` 5, `O1Def` 3, `DoorTrue` 3, `NoFalseSkip` 2, and `SlotSeq`, `CanFinish`, `InOrder`, `DoorRests`, `NoFalseSkipOwn` and `OkOwnNumber` 1 each *(counted: results/mutants.json)*. Against the record as built (30 of 48), the 7 new catches each come from something the owed run added:

- m27, by `NoStuck` on the new world `wnest`;
- m43 on the new world `loss-dup`, m46 on the new world `loss-c2`, and m44 on `revive`, each by the new property `DoorTrue`;
- m66, by the new property `OkOwnNumber` on `retry`;
- m45, by `DoorRests` on `loss`, a direct check;
- m11, by `NoStuck` on `other`, through the new line in `AnswerWrite` (section 4). Its first catch is on `other`, where section 6 named `loss`; the runner stops at the first catch, and `other` runs before `loss`.

As run, the record frame adds m64 (`NoStuck` on the new world `retry-c2`) to the same new catches.

### Each miss

Every miss has a row in [misses.txt](misses.txt), with its class and the counts behind it; [results/mutants.md](results/mutants.md) shows them by frame.

**As built, the 13 misses**, in the classes section 6 forecast, pair for pair:

| Class | Pairs | Why, in short |
|---|---|---|
| equivalent | m13, m14, m63 | a reason says no reachable state tells them apart *(reasoned)*; they give the same distinct states on every judged run, and the same depth on every one but one run of m63 (`O1Def` `part`, 19 for 17; see "Found after the run") |
| acts, no harm seen | m26, m54, m69, m70 | m26: an older copy may be refused gap while its newest copy would be taken (a copy names its number before when it is sent), which costs one more send. m54: a stale run only makes a later ask wait longer. m69, m70: a write is told a true `ok` from its committed entry, and no property reads which copy an answer answers |
| dead in slice 1's frame | m30, m60, m61, m62 | each needs a second copy of a call to reach a leader, which under rechain never happens (L7). The record frame's resend run `rs-crash` shows each one acting, and catches it |
| dead on these worlds | m04, m32 | m04 needs W's own asks to `g1`, and m32 needs floors: both past the page's scope (section 3) |

**As run, the 17 not caught on the pick's way:**

- 6 caught on a resend run, all on `rs-crash`: m30, m34, m54, m60, m61 and m62. m61's catch is by `NoLostOk`, one of the five new properties; the record missed it.
- 3 equivalent: m13, m14 and m63, with the same counts and depth on all 49 runs.
- 3 act with no harm seen: m26, m69 and m70.
- 3 covered by a rule not written: m38, m39 and m42. Here the table of running calls covers for them; as built, `OkTrue` catches each on `dup`.
- 2 dead on these worlds: m04 and m32. m04 acts on `rs-other` (225,134 to 227,454 states), and nothing fails, as in the record.

### Found after the run

Marked as section 5 asks. Neither changes a verdict. The first touches one figure beside, as its bullet says.

- **TLC's reported depth can differ between runs of the same model.** On two missed pairs as built, one run reported a depth two above the unplanted one, with the same states found: m62 on `O1Def` `nest-pipe` (29 for 27) and m63 on `O1Def` `part` (19 for 17). Three reruns of each, with one and with two workers, gave the unplanted depth *(measured, scratch)*. So the depth half of the "equivalent" test can be off by noise when TLC runs with 2 workers. For m63 the class is kept on its reason (section 1: the reason carries the class) and on reruns made after the run, whose outputs were not kept. Read strictly from the record, m63 as built fails the depth half on that one run; then "As built, the equivalent pairs out" is 37 of 48 (77.1 %), pass line 41, short by 4, not 37 of 47. It falls short either way.
- **The longest single runs took close to 3 minutes**, where section 5 said under 2, from its trial runs before the real run. 8 planted runs took over 120 s, the longest 174 s (m38 as run, on `retry-c2`); the longest unplanted run took 128 s (`O1Def` on `wnx-crash`, as built) *(checked: results/mutants.json, results/runs.txt)*. DEV-03's hour is met by a wide margin.

### Time

| | Runs of TLC | Seconds summed | Wall clock |
|---|---|---|---|
| Stages 1 to 3, as built | 113 + 39 | 888 + 48 | 9 min |
| Stages 1 to 3, as run | 92 + 110 | 741 + 863 | 16 min |
| Stage 4, as built | 1,042 | 7,552 | 64 min |
| Stage 4, as run | 1,245 | 9,711 | 81 min |
| **In all** | **2,641** | **19,803 (5 h 30 min)** | **2 h 51 min** |

- In the rows for stages 1 to 3, the first number is stages 1 and 2 (the runs with nothing planted, in results/runs.txt), and the second is stage 3 (the named plants and the need probes, in results/mutants.md). This holds for the runs and the seconds *(checked: results/runs.txt, results/mutants.md)*.
- Each stage 4 is inside the 14,400 s that section 5 allows (`BUDGET`, the page's 4 hours). No pair was left unrun.
- Two TLC runs side by side, 2 workers each (`JOBS=2 WORKERS=2`), every run with `-fp 31`, on one box with 4 cores. The box was not kept quiet, so the times are a rough guide.

### After the owner's answer (2026-12-06)

[Card 0009](../../spec/cards/0009-stream-bar.md) is answered with its option A (V5-45 in [DECISIONS](../../docs/DECISIONS.md)). The owner left the choice to the builder's judgement, and the builder took the option the card recommends. Nothing on this page is run again or counted again for it.

- **The rate stands, and is accepted for this model alone**: 37 of 50 (74.0 %) as built, against a pass line of 43. The record reads "DEV-03 not met, accepted". The 13 misses stay listed by class in [misses.txt](misses.txt). DEV-03 keeps its words and its count for every other model.
- **The stream's code may merge** at step D4 of the kernel's build ([crates/kernel/DESIGN.md](../../crates/kernel/DESIGN.md) 6), once its own gates pass there: the leader-path record with the kernel, and at least 28 of the kernel's 32 switchable rules caught.
- **The code is built as this run judged it**, the frame `kag-c0b`: no table of running calls (`TableOn` false), and a call's `skipped` read as `ok` (`SkipRead` "ok"). Both rules wait for the slice that first sends a call again with its old number, and the record frame's resend runs are owed there.
- **The ledger.** `stream-numbers.4`, `.6` and `.7` leave "partial model:". Their evidence names this rate and its acceptance, not a plain pass. NOTES 49 is closed for the stream.
- **What stays as the reading left it** (its section 7, the card's calls 3 to 5): only `kag-c0` is judged; model gap 2 stays open; m04 and m32 get no world for the bar. A world for either may still be built as coverage, and it would be reported apart from the bar.
- **Still required on every change to a `stream-numbers` site**: this model's required runs for `kag-c0`, every safety property and `O1Def` on its 13 worlds, and P5's two models (slices.json, slice 1). The stream's code is such a change.
- **Owed next**: a card on how DEV-03 counts for later models, before the next model's result (the card's call 15).

### Files, for the owed run

- `configs.py` now writes 950 `.cfg` files: the 713 the Files table names, and 237 for the two frames (`kag-c0b-*.cfg`, `kag-c0r-*.cfg`), the 8 new worlds included. `runs.list` has a row for each.
- `results/runs.txt`, `results/mutants.json` and `results/mutants.md` hold the run under the names `kag-c0b` and `kag-c0r`. The record's parts of `mutants.md` are unchanged, byte for byte *(checked)*.
- `misses.txt` holds one row per miss and frame, after the record's rows.
