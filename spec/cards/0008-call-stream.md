# Question 8. Who keeps a writer's order behind a call: the client or the server?

**Answered 2026-12-02: question 1 C, `kag-c0`, the server refuses; question 2 A; question 3 A; question 4 A** (V5-44 in [DECISIONS](../../docs/DECISIONS.md)). Before the answer the owner asked when a call ends `unknown` and why A was recommended. On weighing the checks again, the builder changed its recommendation on question 1 from A to C: A's saving is small and narrow, while C keeps a write told `ok` from being overwritten by an earlier call after a failure, and keeps every promise word for word. The card below is kept as it was asked, with A recommended.

**Open from 2026-12-01 until 2026-12-02.** Four questions, all the owner's under V5-40 item 1, which gives the owner promises and budgets.
1. Which form keeps the order behind a call. Every answer restates two lines users read: A-10, read per writer, and API 3.6's line on the slow shape. The recommended one also rewords the frame promise and puts a condition on A-10.
2. The rule budget. Any answer passes L2's and slice 1's budgets beyond their headroom.
3. Whether the pick may stand while the model catches fewer planted mistakes than DEV-03's bar. The bar was missed, and no fallback was written for it.
4. Which version a remove that finds nothing answers. Users read that version.

When each is due, and what waits:
- Questions 1 to 3 are due before slice 1a builds the order behind a call. Slice 1a builds that last, after the row store and the plain write path. If they wait, the row store and the plain write path go on, since every answer shares them, but slice 1a cannot end. Until then, the stream's new rules stay in the two model pages, not in the ledger.
- Question 4 is due before the plain write path judges removes. If it waits, the plain write path goes on, but a remove that finds nothing cannot be answered.

Silence is never a yes.

## Background

A-10 promises: "One process's writes to one partition commit in the order it made them" (API 2, API 3.6 and API 7). Since V5-42, a method call goes up to JavaScript, and its handler's writes come back down later. What the same code sends next is judged in Rust at once. So the later change can commit before the call's own writes, though the call was made first:

```ts
shop.data.widgets.sell(1)       // a call, not awaited: its handler's write comes back down later
shop.data.widgets.restock(5)    // a second call to the same row: its write can commit first
```

A client of a resource with methods changes data only by calls (V4-5), so on a client the later change is a second call. A server's own code may also write plainly, as in `shop.data.widgets.stock.set(10)`. spec/NOTES item 49 asked for a pick, made by a model before any code.

Two models made it, each with its reading fixed before it ran:
- [models/call-stream](../../models/call-stream/README.md), in TLA+, checks every state of eight forms on 13 small worlds: seven ways to keep the order, and the form with no change.
- [models/leader-path](../../models/leader-path/README.md) runs the pick and the runner-up as a seeded simulation over the real Raft port. Its runs include leader changes, a commit that lags, and a former leader dropping writes it had not committed.

Some words first:
- A **partition** is what the order promise is about: a row, or a room of rows at `depth: 2` (API 3.2).
- A **slot** is one of the 4,096 buckets a key falls into. A slot holds many partitions. An app never names a slot.
- A **writer** is one source of ordered writes: a client's session, a server's own code, or one run of a handler. A **stream** is one writer's numbered writes to one slot.
- The **kernel** is the Rust core at a group's leader. It **takes** a write or call when it accepts it into its log. Each write carries its number and the number before it. A leader refuses a write whose number before it has not been taken (`gap`), and the client sends it again. A **repeat** is a copy of something the leader has already taken. It is answered from what was logged, or told `skipped`.
- **`unknown`** is the answer a caller gets when the link or the leader is lost and fero cannot tell whether the call ran. A **definite** answer is `ok`, `threw` or a final refusal.
- A **world** is one small situation the TLA+ model checks in every order. A **setting** is one mix of load and faults in the simulation: `calls` is the busiest, and `links` loses the most links. A **seed** is one simulated run. It ends with up to 200 **calm ticks**: time with no faults, in which every write must get its answer.
- The **cost behind a call** counts extra work on one scripted path with no faults. The path is a call, then a write to the same partition `p`, then a write to `q`, another partition in the same slot. For each write, count the copies the client sent beyond the first. Then count the commits on its group from when the code made it to its answer, beyond the first. Add the four numbers. It counts messages and commits waited through, not time; the time is given in ticks beside it.
- A **planted mistake** is a bug put into a model on purpose, to show its checks catch it. A named one switches off one rule. A one-line one changes one line.
- A **layer** (L0 to L5, and D for `data`) and a **slice** (0 to 8) are the two ways the rule ledger is split. L2 is the leader's judging and folding of writes, and slice 1 is the first build step. Each has a budget, and its **cap** is the budget plus 5 % of headroom.

What the models show *(checked: both pages' Results)*:
- All eight forms pass every safety property on all 13 worlds. A call never runs twice, nothing told `ok` is lost, nothing gets stuck, and none needs to send a call again after `unknown`.
- Seven of the eight keep the order whenever the earlier call got a definite answer. The eighth is the form with no change, and it does not.
- Four of those seven keep no write waiting in Rust, which the ranking fixed before the run prefers. Three of them tie at 2 new rules each. The cost behind a call ranks them: **`ka-c1` (A below) 3, `kbg-c0` (B) 10, `kag-c0` (C) 12** *(measured: models/leader-path/results/path.txt; C's line before the record, checked again by hand)*.
- Under real Raft, `ka-c1` meets all six of the leader-path page's conditions. One of them only records its breaks of the order after `unknown` (below). All 28,000 of its seeds are green, its order after a definite answer broke 0 times, and the model caught all 35 planted mistakes that apply to it *(measured)*.
- Under real Raft, `kbg-c0` broke the order 0 times, after `unknown` too, but only with `call.cancel`, a rule the count leaves out (see B). At the page's 200 calm ticks it is red in one setting, `calls`, by a slow drain. At 400 calm ticks it is green on all 8,000 seeds, with 34 of 34 planted mistakes caught *(measured)*. `kag-c0` ran only the cost path.

## 1. Which form keeps the order

What all three share:
- One writer's calls and later writes to one partition run one after another, unlike v4, where calls run side by side. A long call delays only its own writer's later writes.
- A-10 is read per writer, not per process. A handler's writes are a writer of their own, so they never wait behind the code that called them. Read per process, every form that keeps the order stalls on nested calls (the models' plants s09 and s13) *(checked)*. So under all three, A-10 says "one writer's writes" where it says "one process's writes", and names the three kinds of writer. This narrows the promise only on a server, which runs its own code and its handlers. No option avoids it, but it is a promise restated, so answering question 1 accepts it.
- API 3.6 says "`await` in a loop is the one slow shape". Under all three, a write or call behind your own unanswered call to the same partition is slow too: it waits for that call. Under A, that line becomes: "`await` in a loop is the slow shape, and so is a write or call made behind your own unanswered call to the same partition: it waits for that call's answer." Under B, and under C once a write to the call's partition has been refused, the wait also reaches other partitions that happen to share the call's slot. Then the line must say so in words an app has never needed.

For the two lines in the background: under A, `restock` waits in this client until `sell` answers. Under B, it is sent at once and refused until `sell` ends, and so is any later write to a row in `widgets`' slot. Under C, it is refused until `sell` ends.

### A (recommended): the client waits (`ka-c1`)

Costs: 2 rules; the frame promise reworded, and a condition on A-10; cost 3 behind a call; the order after `unknown`.

The kernel logs the call's number when it takes the call. The client sends no later write or call to a partition while its own call to that partition is unanswered. Any answer ends the wait, `unknown` included.

What users would read differently, beyond what all three share:
1. `write-surface.13`, API 2 and API 3.6 say writes made in one turn of the event loop leave in one frame per leader. They gain: "except a write or call behind the same writer's unanswered call to the same partition, which waits in the client for the call's answer".
2. A-10, in API 2, API 3.6 and API 7, gains: "after the call's definite answer (`ok`, `threw` or a refusal); after `unknown`, the call's change may still land after a later write and overwrite it".

The case for it:
- It sends no write twice. Its cost of 3 is commits it waits through. The write to `q` goes at once and is answered in 4 ticks. Only the write to `p` waits for the call: 14 ticks, 1 copy *(measured: results/path.txt)*.
- Nothing is refused at the server and sent again.
- From slice 4, a write with a synchronous app rule waits in Rust while the rule runs, and its number is used up when it is taken (NOTES 49). Under A, as under C, a call's number is used up the same way, so one rule says when any copy is a repeat *(reasoned)*. For a call this matters only if a call is ever sent again with its number (below).
- In the busiest setting, `calls`, it drains well. With the model's client, which restarts a call's timeout at each copy, no seed needed more than 153 calm ticks, against 388 for B and 267 for C *(measured; C's, scratch)*. With the timeout counted per call, as `error-shape.3` says, the three are close: A 110, C 113, B 139 *(measured, scratch)*. Part of A's lead is that a write waiting in its client fails `timeout` there (below).

The case against:
- After `unknown`, the order can break. A link loss ends the client's wait while the call still runs at the leader. The write behind it goes and lands first, and is told `ok`. The call's own change then lands after it and can overwrite it. In slice 1 nothing stops a running call (there is no `ctx.signal`), so the writer has no step that makes its next write land after the call. A handler whose own writes carry a version guard is refused `conflict` instead *(reasoned)*. The shortest trace has 10 states, on the world `part` *(checked: models/call-stream/results/traces/)*.
- In the TLA+ model this breaks on 4 of the 12 worlds with a fault (`loss`, `revive`, `retry`, `part`), where C keeps the order. Under real Raft it happened 64 to 8,343 times in each setting's 1,000 seeds, the most in `links` *(measured: models/leader-path/results/runs.txt)*. These are counts, not rates: the model did not count the pairs after `unknown`. For scale, in `links` 53,791 calls were answered `unknown` while their handler still ran *(measured: results/cover.txt)*.
- A write or call waiting in the client fails `timeout` there, unsent, if the call is not answered in time. B and C fail none this way, since their client holds nothing. But the model gives their writes no deadline at all, so this is not measured on equal terms. In `calls`, with each call's timeout counted from when the call was made, 54 writes and 55 calls of every 1,000 the clients made failed this way. With the model's own client, it was 346 writes and about 357 calls *(measured, scratch; one busy setting of the model, not a real-world rate)*.
- The order rests on every client as well as on the server. A client that does not wait breaks the order even after a definite answer (plant s08, caught by both models), and no server can see it.
- It is the only form that changes the words of the frame promise and puts a condition on A-10.

### B: the server keeps the order at the call's end (`kbg-c0`)

Costs: 2 rules, or 3 to keep the order after `unknown`, all in L2; cost 10 behind a call; a writer's later writes to the whole slot wait; under load, a slower drain or more calls told `unknown`.

The kernel counts the call's number only when the call ends, with an end record in the log. A later write from the same writer to the same slot names that number as the one before it. Until the end record is in the log, the write is refused `gap` and sent again.

What users would read differently, beyond what all three share: no promise's words change, but only if a third rule, `call.cancel`, is written. Under it, when the leader takes the writer's next write after the call was told `unknown`, the call's run is ended, and its later writes are dropped.
- The count of rules left `call.cancel` out, since no required property needs it.
- Without it, B breaks the order after `unknown` on the same four worlds as A, with shortest traces of 9 to 12 states *(checked, scratch)*.
- Without it, under real Raft on seeds 1 to 200, B broke that order 2,814 times in `links`, 160 in `base` and 13 in `tail`. A broke it 1,680, 117 and 13 times on the same seeds *(measured, scratch)*.
- Every run behind B's numbers elsewhere in this card had the rule on.

The case for it:
- With `call.cancel`, the order holds on every world, after `unknown` too, and under real Raft it never broke *(measured)*.
- The order rests on the server alone. No client logic is added, so no client can break it.
- On the call's own partition, its write to `p` is answered a tick sooner than under A (13 against 14 ticks), and waits through 2 commits against A's 3. On `p` alone its cost is 5, all but 2 of it from resent copies *(arithmetic on results/path.txt)*.

The case against:
- Each write behind the call is refused and sent again: 4 copies in the model, which resends every tick. The write to `q` waits too, because the whole slot waits, not just the partition. On the cost path, that is 10.
- In `calls`, a writer's calls to one slot run one at a time. With the model's client, at 200 calm ticks 169 of 1,000 seeds had not settled, and the longest needed 388 *(measured)*.
- With each call's timeout counted per call, as `error-shape.3` says, B settles too (139 calm ticks), but more of its calls end `unknown`. Of every 1,000 calls the clients made, 897 ended `unknown` under B, 844 under C and 691 under A. A also had 55 calls in 1,000 fail `timeout` unsent *(measured, scratch; one busy setting)*.
- A call's number is used up only at its end (`call.end`, counted above), while slice 4's waiting writes use theirs when taken. If a call is ever sent again with its number, B runs it twice unless a new rule stops it (below) *(reasoned)*.
- If B is taken, the leader-path page's heal of 200 calm ticks, or the load of its `calls` setting, needs a decision (models/leader-path, "The runner-up's slow drain").

### C: the server refuses a later write while the call runs (`kag-c0`)

Costs: 2 rules, both in L2; a refusal while a call runs; cost 12 behind a call.

The kernel logs the call's number when it takes the call, as in A. It refuses a later write to the partition while the call runs, and the client sends it again.

What users would read differently, beyond what all three share: no promise's words change. The refusal is new. The models call it `busy`, but API 8 already gives `busy` to users, meaning "every server tried has a stalled main thread". An answer fero already has inside, `retry` ("wait, then send the same attempt again", `route-smart.2`), may serve; the models did not try it *(reasoned)*. If it cannot, the refusal needs a name of its own. That name joins API 8's codes inside fero, which an app sees as a `timeout`'s `cause`, so it is a word users can read.

The case for it:
- The order holds after `unknown` too, with its 2 rules and nothing more *(checked)*. Of the three, it is the one that keeps A-10's words and the frame promise with 2 rules.
- The order rests on the server alone. No client logic is added, so no client can break it.
- A call's number is used up when it is taken, as in A *(reasoned)*.
- In `calls` it drains faster than B: with the model's client, 5 of 1,000 seeds needed more than 200 calm ticks, the longest 267 *(measured, scratch)*. Its write to `p` is answered at 13 ticks, as B's is. On `p` alone its cost is 6: 3 resent copies and 3 commits waited through, as many commits as A *(arithmetic on results/path.txt)*.

The case against:
- It is the costliest on the cost path, at 12: it waits as B does, and its take record adds a commit to each wait. Writes to the slot's other partitions wait only once a later write to the call's own partition has been refused. After that, each later write to the slot waits behind that one. On the cost path, the write to `q` waits too, because it was made after the refused write to `p`.
- With each call's timeout counted per call, 844 of every 1,000 calls the clients made end `unknown`, against 897 for B, and 691 for A plus A's 55 that fail `timeout` unsent *(measured, scratch; one busy setting)*.
- If C is taken, the one-line planted mistakes of question 3 must run on C. The leader-path model must run C in full too: only its cost path ran, and in scratch runs of `calls`, 5 seeds needed more than the page's 200 calm ticks.

### The cost path is the worst case

`q` shares `p`'s slot on purpose, the case where B and C cost most. A write to a partition in another slot does not wait under any form. With 4,096 slots, another partition shares the call's slot about once in 4,096, when partitions spread evenly *(reasoned)*. On `p` alone the cost is A 3, B 5, C 6. The model's world has only 2 slots a group, so its slot waits, and B's slow drain, come far more often than in an app with many partitions *(reasoned from models/leader-path, "The world")*.

### Why A

`ka-c1` is the pick by the ranking fixed before the run. That ranking records the order after `unknown` but does not require it. Among the forms that keep it, C comes first: 2 rules against B's 3.

A is recommended for three reasons:
- A sends no write twice. Under B and C, each write behind the call is refused and sent again: 4 copies in the model, which resends every tick.
- A later write to another partition in the call's slot waits under B and C (13 ticks) but not under A (4 ticks). On the call's own partition A answers a tick later than they do (14 ticks against 13).
- In `calls`, fewer of A's calls fail.

By the cost fixed before the run, which adds resent copies to commits waited through, that is A 3, against B 5 and C 6 on the call's partition, and 10 and 12 when the slot is shared.

What A gives up, said plainly. A caller holding `unknown` knows the call may yet land, but not that it may land after a later write of its own that was told `ok`, and overwrite it. A is also the only form that changes the frame promise and puts a condition on A-10. And it rests the order on every client. C keeps all of these as written, with the same number of rules. The price is resends, a refusal while a call runs, and more calls told `unknown` under load. If you weigh the order after `unknown` above the resends, C is the answer, not B.

## 2. The rule budget

Any answer to question 1 adds 7 rules, or 8 for B with `call.cancel`, and they do not fit. L2 would hold 118 to 120 against its cap of 115, and slice 1 278 or 279 against 275. So: raise those budgets, or make room inside them?

The 5 rules every form needs *(counted: models/call-stream/results/counts.md)*:
- `hand.stream` (L2, slice 1): a handler's writes go in a stream of their own and never carry the call's number;
- `hand.late` (L2, slice 1): a handler's write that reaches a leader after its run has gone is dropped;
- `number.rechain` (L2, slice 1): after a call is told `unknown`, the writer's next write names the number before the call's, so nothing waits for the call's number;
- the relay's `unknown` (L1, slice 1): a server that forwards an ask and hears nothing back answers `unknown`;
- `retry.number` (L4, slice 4): a retry takes a new number.

Each form's own rules, all in slice 1:
- A: `run.stream` (L2: each run of a handler is a writer of its own) and `client.wait` (L4: the client's wait);
- B: `run.stream` and `call.end` (L2: the end record), and `call.cancel` (L2) to keep the order after `unknown`;
- C: `run.stream` and `call.busy` (L2: the refusal while a call runs).

The leader-path model also found facts the spec did not state. They are the builder's, since they keep every promise users read, and they are written in now, within the headroom (STATUS, 2026-12-01). Two of them are new rules, `judged-writes.6` and `writer-judging.11`, and the table counts them as held now. The version of question 4 is left out of them.

| Line | Holds now | Budget | Cap | With question 1's A | With its C | With its B and `call.cancel` |
|---|---|---|---|---|---|---|
| L2 | 114 | 110 | 115 | 118 | 119 | 120 |
| slice 1 | 272 | 262 | 275 | 278 | 278 | 279 |
| slice 4 | 151 | 145 | 152 | 152 | 152 | 152 |
| L1 | 226 | 218 | 228 | 227 | 227 | 227 |
| L4 | 109 | 107 | 112 | 111 | 110 | 110 |
| the whole | 855 | 833 | 874 | 862 | 862 | 863 |

- **A (recommended): raise L2 to 115, slice 1 to 266 and the whole to 838, so the whole stays the sum of the layers (V5-43 item 2).** That covers whichever form question 1 takes.
  - The case for it: these are the rules the models showed are needed. Each one switched off, alone or with the rule it stands in for, breaks a property *(checked)*. A budget that forces them into one sentence hides the cost rather than capping it (V5-25 item 3).
  - The case against: L2 and slice 1 grow again a day after card 0006 set them, and slice 4 stays at its cap. With A it leaves 2 places in L2 and 1 in slice 1. Open designs still close inside slice 1 (NOTES 41, 42, 44, 50, 52, 56), and the next rule there may need another card.
- **B: keep the budget.** L2 must lose 3 rules with question 1's A, 4 with its C or its B as counted, and 5 with B and `call.cancel`. Slice 1 must lose 3, or 4 with B and `call.cancel`. L2 has 55 rules in slice 1, so folds among them cut both lines at once.
  - The case for it: no number you set changes a day after you set it, and a cap that holds keeps slice 1 thin, as the plan asks.
  - The case against: none of the folds is found yet. Each fold puts two rules in one sentence, the shape card 0006's answer split apart for three rules.
- **C: raise them with room for the open designs, as card 0006 did.** L2 to 117, slice 1 to 271 and the whole to 840, so the caps are 122, 284 and 882. With any form, that leaves at least 2 places in L2 and 5 in slice 1: card 0006's estimate for the designs still open there.
  - The case for it: the next rule an open design needs does not bring another card.
  - The case against: it makes room for rules no model has shown are needed, and the open designs may need none.

Budget line if question 2's A is taken, with card 0003 unanswered:

```
budget 0008: layers L0 86 L1 218 L2 115 L3 146 L4 107 L5 110 D 56 | slices S0 0 S1 266 S2 132 S3 58 S4 145 S5 78 S6 84 S7 22 S8 54 | whole 838 | headroom 5 %
```

With card 0003:
- If card 0003's question 1 is answered A first, slice 1 holds at most 275 here, and the line reads S1 262 and S2 136.
- If card 0003's question 2 is answered A, with or without its question 1, its three new rules take slice 4 to 155. Its budget would have to be 148, whose cap is 155, so the line reads S4 148.
- Card 0003 names no layer for those three rules, and after this card only L5 has room for all three. If they are surface rules, in L4, L4 would hold 114 with question 1's A here, past its cap of 112. Then the line would also read L4 109 and the whole 840.
- If this card is answered first, card 0003's own line starts from this card's: L2 115, the whole 838, and slice 1 266 less the 4 its question 1 moves (262). Its question 2's A then needs S4 148, not 147, since this card's `retry.number` puts slice 4 at 152. It also needs L4 109 and the whole 840 if its rules are in L4.

## 3. The planted-mistake bar

DEV-03, a bar the requirements mark MUST, asks a model to catch 85 % of its one-line mistakes. models/call-stream's page fixed that bar before the run, with no fallback. The one-line mistakes ran on A and B: 107 tries of 61 mistakes. 60 were caught on the runs where a call told `unknown` is not sent again (56.1 %), and 72 on any run (67.3 %). On A alone, it was 31 and 37 of 53. With the rules the count leaves unwritten switched off, as the forms would be built, the first figure is 57.0 % *(checked: models/call-stream/results/mutants.md)*.

Each miss is explained by its kind *(checked: models/call-stream/misses.txt)*:
- 11 change nothing a property can see.
- 12 harm things no required property reads. Four properties the page lacks see 11 of them: 7 at the run's bounds, the rest with bigger ones. Those four hold on both A and B with no mistake planted *(checked, scratch)*.
- 4 are harms this model cannot show.
- 3, all on A, are hidden by two rules the model keeps but A will not have: the table of running calls, and reading a repeat's `skipped` as `unknown`. With those off, as A would be built, each is caught.
- 5 act only on worlds or bounds the runs did not reach, and 12 are caught only on runs that send a call again.

- **A (recommended): the pick stands now, and the bar is owed before the stream's code is merged.**
  - What is owed: the four properties and worlds that reach the misses take the rate to at most 88 of 107 (82.2 %). The four harms the model cannot show must be closed too. That brings it to at most 92 of 107 (86.0 %), one try over the 91 that 85 % needs.
  - These figures count catches on any run, the resend runs included. On the runs where a call told `unknown` is not sent again, the same work reaches at most about 78 of 107 (73 %) *(reasoned from misses.txt)*.
  - If the owed run falls short, the stream's code is not merged, and the bar comes back to you. Slice 1a goes on meanwhile.
  - The case for it: the rule fixed before the run that stops a pick is the named plants' rule, and all 90 are caught. The misses favour neither form: on the runs that do not send a call again, A 58.5 % and B 53.7 %. Card 0002 reported an 82 % and listed the 85 % as owed, as here. A owes the same model work as B, done after the pick is built on.
  - The case against: the bar was read after the result, toward a pass, which V5-40 was written to stop. And the rate is far lower than card 0002's. Three of the four models it reported were over the bar, and models/slot-move's three caught 82 % together.
- **B: the pick waits until the model reaches 85 %.** The same work, done first.
  - The case for it: the bar is met before anything rests on the model.
  - The case against: the stream waits for that run, about a day of model work and its runs *(reasoned)*. Since slice 1a builds the stream last, the wait costs time only if the run ends after the row store and the plain write path. The pick is unlikely to move: the four properties already hold on A and B. And on the runs where a call is not sent again, 85 % may be out of reach (above), so you must say which runs the bar counts.
- **C: accept the model at its rate, and owe nothing.**
  - The case for it: 11 of the misses can never be caught by any property. Without them the rate is 72 of 96 (75.0 %).
  - The case against: it restates a MUST bar for one model.

## 4. The version a remove that finds nothing answers

A remove that finds nothing must still log a record with no change, so that its writer's numbers do not break. That is the leader-path model's finding G2, and `judged-writes.4` says so now. V5-17 item 19 says such a remove answers as done. But every committed answer carries a `version`, and the spec reads it two ways. SHAPES 7.5 says "the row's version at this write". `writer-judging.10` and V5-13 pick 4 say an answer names its record's version, a commit's id. For a record that changes no row, the two differ.

- **A (recommended): the row's version as it stands, or (0, 0), the version before any write, for a key never written.**
  - The case for it: a guard written with that version still holds, since the row did not change. models/leader-path ran this reading. It matches SHAPES 7.5.
  - The case against: here, alone, `ack.version` is not where this write sits in the log, so `changes({ from: ack.version })` starts earlier than the write. And `writer-judging.10`, which says an answer names its record's version, needs an exception for this one case.
- **B: its own record's place in the log, a commit's id.**
  - The case for it: `ack.version` always says where the write sits, as V5-13 pick 4 reads it, and `writer-judging.10` stays as written.
  - The case against: a later guard written with it fails `conflict`, since the row's version did not move. SHAPES 7.5 needs a reword.

## Not questions, for the record

- The builder settled these and logged them in STATUS:
  - the stage 4 rate is given for the model as run, with the forms as they would be built beside it (D18);
  - a call's timeout runs per call, as `error-shape.3` says (E14);
  - the facts the leader-path model found are written into the spec, all but question 4's version. One is written in another form than the model ran. A dropped batch's plain writes are refused with the target's name, as `raft-leader-transfer.2` promises, where the model answered them `unknown` (`writer-judging.11`, reasoned).
  Each is listed in the two pages' Results.
- If a call that reached `unknown` were ever sent again with the same number, B would run the call twice *(checked: the resend runs)*. A and C pass those runs only with the two rules A will not have. Without them, both can tell a call `ok` before it ran *(checked, scratch)*. But `methods.11` says a call with neither `retry` nor a once name is not sent again, and a retry takes a new number (`retry.number`). So none of this applies until once names come (`caller-keys.10`, slice 6). The once-names model, owed before then, decides whether a once-named call is ever sent again with its old number (STATUS, "Models owed"). If it is, B would need a new rule, and A and C the two rules above *(reasoned)*.
