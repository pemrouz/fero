# A method acts alone (V5-69)

This page is the design of a method that acts alone, step A9e of slice 4 ([SURFACE.md](SURFACE.md) section 6; [METHODS.md](METHODS.md) has the rest of a handler).

**It is built but for the hold** (section 4): the kernel's half is line call 10 (SHAPES 10.1 and 10.2), the server's is `server/handler/`. A method called on a row or a partition is a **step** (`method-steps.1`; the owner's pick, V5-69): it reads and writes as if nothing else ran there. A method called on the root stays the ordinary handler that runs today, whose writes each land on their own. The numbers of a throwaway of both forms are in [SKETCHES.md](SKETCHES.md) 2.

```ts
// Called as rooms.data.r12.book({ id, from, to }) at depth 2: r12 is a room, each row in it a booking.
book: { at: 'partition', async run({ id, from, to }, ctx) {
  const all = await ctx.at.get()
  if (bookings(all).some((b) => b.from < to && from < b.to)) throw new Error('taken')
  ctx.at[id].set({ from, to })
} }
```

## 1. How it runs

**One idea carries it: the kernel tries a step's writes, reads, and puts everything back.** The main thread keeps no picture of what a step wrote and works out no op. It hands down all the step's writes so far with each question, and the kernel judges them at the log end with the code that judges every write, answers, and undoes them, as it does for a batch with a refused item (SURFACE 5.8). At the step's end it judges them once more and keeps them.

**A look** is one such question. It holds the step's writes so far and the reads the handler waits for. Its answer is one of:
- *stands*: each write's result, then the rows as they are at the log end with those writes on them (`method-steps.2`);
- *refused*: which write, and why. The handler hears it as that write's refusal; if it goes on, the write, or the whole `ctx.batch` it came in, is out of the step, and the next look leaves it out;
- *clash*: another write changed the partition since the step's first look;
- *skipped*: it was asked behind another step's end, which did not stand;
- *late*: this copy leads no more, or the call has gone;
- *short*: its rows do not fit the caller's buffer; it says how many bytes they take.

Where the open batch has no room for a question's writes, Node seals it and asks the question again before it answers, so the main thread never hears of it.

**The end** is the last question: the writes, and the value returned or the refusal thrown. It has the same answers, but *stands* means kept. A refusal of a write that no one awaited comes here, and one that a look brought and the handler never read counts the same: the call then ends by its code, in one more question, which is checked as any other. Its writes and its call's answer land as one entry (`method-steps.3`), and a step that throws hands down no write.

**The watch.** The kernel notes on the running call that it looked. From then on, each record that joins the log end in the call's slot marks the call *moved*, whoever wrote it: an app, a root method, a deriver, or fero itself. So does a batch that is dropped, for each call that looked, since the rows it took back were at the log end (`writer-judging.11`). A look or an end of a call that has moved is a clash (`method-steps.4`). A step that never looked read nothing, so its end has nothing to check. A refusal is an answer too, so a question that was refused is a look.
- So a row put in the partition is seen, and no number crosses the line for a check. A row removed and made again, or a version given out twice after a drop, cannot pass for an unchanged one.
- It is stricter than the rule asks where a step read one row by its key: a write to another row of its partition is a clash too. So is one to another partition of the slot, 1 in 4,096. Each costs a second run and no wrong answer.

**A clash.** The handler runs again from its start, first in its line (`method-steps.6`). After 8 tries the call is refused `conflict`. The try before is let go: its promises never settle, so nothing of it goes on.

**The line.** Steps called on one partition, or on any row of it, run one after another, in the order their calls were taken (`method-steps.7`). The main thread keeps the lines. So a writer may have many calls to one row under way: a call behind its own writer's call is taken, and only a write there is told `retry` (`stream-numbers.16`; V5-112).

**The answer** goes to the caller once the log end the step was judged on has committed (`method-steps.5`), also when the step wrote nothing: what it read may not have committed yet.

**One call of the line for many steps.** The handlers of a turn run together, each in its own partition. What they ask in one turn of the microtask queue goes down as one line call for each group, entries in order, ends first. So a thousand steps on a thousand partitions share a few calls. In one busy partition the end of a step and the first question of the next share one: the next handler is called before the verdict is known, and its question says that it goes *behind* that end. The kernel skips it when that end did not stand, and its try starts over. So a run of steps that only write goes down as one call.
- *Not* a look alone behind an end, with no word to the kernel: the first question of a step that reads nothing is its end, and would be kept though the step before it had to run again. The model found it.
- *Not* rounds, with a check that names an earlier step of the round. The kernel's log end already holds what an earlier step left, so a second step has nothing to name.

## 2. What a handler has in a step

- **Reads.** `ctx.at.get()`, and `ctx.data...get()` at or below the partition, are answered by looks, so each shows the step's own writes. A read of a field brings that field alone, however big its row. `fresh` asks for what it already is. `when` is refused `bad-arg`: no one else can write while the step waits.
- **Writes.** Every write a handler has: `set`, `remove`, ops, guards, `ttl`, `touch`, `set(fn)`, a room write, and `ctx.batch`. A write that is awaited is judged by a look, so its refusal is caught where it is awaited, as in a root method. One that is not awaited is judged at the end, and its refusal ends the call with its code.
- **An ack's `version` is `undefined`**, and so is the version of a row the step wrote and reads again: the number is not given until the step is taken. The caller's answer holds its place (METHODS pick 20).
- **`ctx.id()`** gives the same ids, in their order, on each try. **`ctx.now()`** gives the new try's time.
- **A write awaited alone costs a look, and each look judges the writes before it again.** A handler with many writes makes them and awaits them together, or not at all.

**What a step may not do** (`method-steps.9`). Each is refused where it is written, and the refusal says where that work goes:
- *Reach past what it was called on*, by a read or a write: `cross-partition`. A method over several partitions is a root method that calls steps.
- *Wait for anything outside*: a fetch, a timer, another method. A call of a method and `connect()` are refused where they are made. A step that has asked for nothing and not returned when a round of questions goes down has until the next step of the main thread; then it is refused `rule-timeout`. The request itself may have left; only its answer is not waited for. Outside work goes through the outbox.

**Outside work: the outbox.** The step writes what is to be done in the row it changes (`charge: 'due'`), so the intent lands with the change or not at all. A deriver makes a row of an outbox resource from it, by a key of its own. A worker reads the outbox, calls out with that key, and brings the result back with a method call on the row. So no order is lost, but one is done exactly once only if the outside service checks the key.

**Another resource** read in a step, by the handle its `fero()` gave, is this server's copy as it stands. Nothing checks it.

## 3. A lost leader, and a replay

A look or an end that comes in a term the copy no longer leads in is *late* (`stream-numbers.13`): the try is let go, and the caller hears `unknown`, as for any call. The step wrote all or nothing.

A replay (RECORDER 2.8) runs each try again: the tape holds each step call's input and its answer, in order, so a look gets the answer it got.

## 4. The hold

**Not built, by the reading below.** A step that reads a big partition under many other writers can clash every time: `method-steps.8` would give it the slot from its fourth try, with every other write to it waiting behind. Without it such a call is refused `conflict` after its 8 tries, and the error says how the other writes can wait their turn: made by methods on the rows, they stand in the same line.

It was to borrow the hold of app rules, which are built with no hold ([RULES.md](RULES.md) 2). So it would need all of that machine for itself: held rows, writes that wait in order, a clock, all dropped at a lost leadership. And fewer can clash with a step now: a client cannot write to a resource that has methods (V5-109), so the other writers are the server's own code, its root methods, derivers and expiries. Whether it is worth that was weighed by a reading of its own.

**The reading, written before the run.** One server, one client, on the cloud box. A method of a room reads the whole room and writes one row, called one after another for 3 seconds: in rooms of 100, 1,000 and 10,000 rows, while 0, 50, 500 and 2,000 other writes a second go to rows of that room. The others are written once by a root method, which waits in no line, and once by a method on the row, which does. Each case gives the calls made, the calls refused `conflict`, the tries a call took, and its time.

The hold is worth its machine if, with 1,000 rows and 500 writes a second by the root method, more than 1 call in 100 is refused; or if any call is refused while the others write by a method on the row. Else it stays unbuilt, and a refusal says that a writer whose writes are methods on the rows waits its turn.

**As read:** no call was refused, and none was ever tried twice, up to 10,000 rows and 2,000 writes a second. The run could not have shown one. A root method on the server that leads the room runs on the thread the step's handler runs on, so nothing it writes comes between the step's read and its answer. What can is a write from another server.

**So a second reading, written before its run.** As the first, but three servers, and the other writes come from a second client, by a root method that runs on a server that does not lead the room. The line past which the hold is built is the same.

**As read** (tries a call, and calls refused of those made):

| Rows | Others by | 50 a second | 500 | 2,000 |
|---|---|---|---|---|
| 100 | the root method | 1.01, none | 1.06, none | 1.13, none |
| 1,000 | the root method | 1.05, none | **1.99, none of 948** | 4.33, 107 of 476 |
| 10,000 | the root method | 2.20, none | 8, all 32 | 8, all 31 |
| each size | a method on the row | 1, none | 1, none | 1, none |

So the hold stays unbuilt: at the line no call was refused, and with the others in the line none was even tried twice. A room of 10,000 rows, read whole by a method while 500 other writes a second come from elsewhere, is where it ends. A call took 1.8 ms at 1,000 rows and 12 ms at 10,000, nearly all of it reading and walking the rows.

## 5. What it takes away

A handler with a group is always a step, so the form it replaced is gone: its writes handed in at each await and judged one by one, their answers on kind 9 items, and a read's wait for its own write's place in this server's copy. Call 1 keeps a server's own asks, the notes and a root call's end.

## 6. The model, before the kernel's code

The plain model the kernel runs beside ([beside.rs](../crates/sim/src/beside.rs)) gains the look, the end and the watch, with the commit lagging, drops, and changes of leader as it has them. A stand-in for the main thread runs drawn programs on it: each reads its row or its partition, works out its writes from what it read, now and then throws, awaits some writes and not others.

**The reading, written before the run.** The step is right when it acted alone: at each step kept, the run takes the rows just before the step's entry in the log, runs the same program there with nothing else, and must get the same writes, the same rows and the same answer. For a refusal, and for a step that wrote nothing, the rows are those of the log end it was judged on, and that log end must have committed when the answer leaves. Two steps on one partition must be kept in the order their calls were taken.

**It must catch each of ten planted mistakes:**
1. a call that has moved is not a clash;
2. a new row in the partition marks no call;
3. a refusal is taken without the check;
4. an answer leaves before the log end it was judged on has committed;
5. a question behind an end that did not stand is answered all the same;
6. a look's writes are not put back;
7. a question of an earlier term is taken;
8. a dropped batch marks no call;
9. a try's first look does not clear the mark of the try before, so a call can never land *(caught as a call refused `conflict` with no other writer)*;
10. a read shows the log end without the step's own writes.

Of the list SURFACE 5.2 had, the two about the hold wait with it.

## 7. Speed

A method that reads its row and writes it, three servers on the cloud box, the handler as it ran before this step against the step, in turn, before, after, after, before. Calls a second:

| Load | Before | A step |
|---|---|---|
| one row, 1 client with 64 calls at once | 937, 976 | 8,463, 8,116 |
| one row, 4 clients with 8 each | 2,376, 2,210 | 6,217, 6,231 |
| one row, 4 clients with 64 each | 2,312, 2,137 | 6,784, 7,097 |
| 1,000 rows, 1 client with 256 | 23,312, 24,020 | 29,948, 30,193 |
| 1,000 rows, 4 clients with 64 each | 15,827, 15,649 | 23,109, 22,814 |

The bars were set before it ran: at least half of the old speed on the one row and 0.8 of it on the 1,000. The median call took a tenth to a third of its old time on the one row, and four fifths to two thirds on the 1,000. A plain write's instruction count may not move past the noise of its reading, since the watch is one test on its path: 5,200 before and 5,182 after, on the page's bench at 1 writer and at 64, with the same cache misses.

**On a big row.** A method that reads two fields of its row and writes three, on one server, the row holding a list that grows. Milliseconds a call, before a read brought its own field alone (SHAPES 10.2, form 2) and a write found its place in one walk, and after, in turn, one run of each kept here:

| Entries in the row | 1 call at once, before | after | 100 at once, before | after |
|---|---|---|---|---|
| 960 | 1.06 | 0.71 | 1.69 | 0.25 |
| 1,920 | 3.91 | 0.90 | 4.38 | 0.30 |
| 2,880 | 6.45 | 0.68 | 7.04 | 0.39 |
| 3,840 | 9.90 | 0.75 | 10.12 | 0.51 |

What is left of the row's size is the core's walk past the fields before the one it reads or writes, and the copy a write makes.

## 8. Decided

- *Slot, not partition, in the watch.* A slot is a number the judge already has. The name of the partition would cost a compare of bytes at each write while a step runs.
- *Taken whole, with any write.* A room write is refused in a batch, and a merge, because a batch may not be split and they grow. A step is never split either, but its question can be asked again whole when the batch has room.
- *A read that does not fit the caller's buffer* gives the size it needs, and the main thread asks again with a buffer of that size. A read in parts could miss a row that moves between them as an entry is applied.
- *A step whose writes pass one batch*, 1 MiB, is refused `too-large`, with no second run.
- *A step still in line when its caller's deadline has passed* runs, as an ordinary handler does once its call is taken.
- *A method declared for any place* is a step where it is called on a row or a partition, and an ordinary handler on the root. A lens on a field counts as its row.
- *At most 64 rounds of questions between two steps of the main thread*, so app code and other work have their turn: what is asked after that waits for the next one. A dial, not a rule. Nothing bounds how many handlers run at once: a take starts what it brought.
