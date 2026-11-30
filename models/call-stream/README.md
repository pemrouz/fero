# The stream behind a call

A model study for slice 1a's first task ([spec/NOTES](../../spec/NOTES.md) item 49). One TLA+ model. **Not run yet.** No product code. A second model, [models/leader-path](../leader-path/README.md), runs the pick under the real Raft port before it stands.

Each claim below is marked: *(counted)* from the ledger or the record, *(checked)* by reading the file named or, after the run, by the model checker on every reachable state at the stated bounds, *(measured)* a time or a state count from a run, or *(reasoned)* argued and not run. Until the run, nothing on this page is checked by the model; it says what will be run and how it will be judged.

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

Planned: `CallStream.tla`, `CallStreamLive.tla`, one `.cfg` per run (made by `configs.py` and kept in git), `run.sh`, `agef.py` (from models/founding), `mutants.txt` and `mutate.py`, and `results/` with `runs.txt`, `mutants.md` and the traces of the failures found.

## Results

Not run yet.
