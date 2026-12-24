# A method acts alone (V5-69)

This page is the design of a method that acts alone, step A9 of slice 4. It was section 2.17 of [SURFACE.md](SURFACE.md), the full API's page, which keeps the rest of the step; its longer text is at `git show cb7cfd4d:spec/SURFACE.md`, section 2.17.

**Not built yet** (step A9 of [SURFACE.md](SURFACE.md) section 6). A method called on a row or a partition is a **step** (`method-steps.1`; SURFACE pick 16, the owner's): it reads and writes as if nothing else ran there. A method called on the root stays the ordinary handler that runs today, whose writes each land on their own. The numbers here are from a throwaway of both forms ([SKETCHES.md](SKETCHES.md) 2).

```ts
// Called as f.data.r12.book({ id, from, to }) at depth 2: r12 is a room, each row in it a booking.
async book({ id, from, to }, ctx) {
  const all = await ctx.at.get()
  if (bookings(all).some((b) => b.from < to && from < b.to)) throw new Error('taken')
  ctx.at[id].set({ from, to })
}
```

**One step, from its take to its answer.**
1. *The call* is taken, its number is logged as any call's is (`stream-numbers.12` to `.16`), and it goes up to the leader's main thread.
2. *A line by partition* (`method-steps.7`). Steps called on one partition, or on any row of it, run one after another, in the order their calls were taken. The server's TypeScript keeps the lines. Without them one busy room answered about a fifth as many calls a second *(measured)*.
3. *A read* gives the rows at the log end (`method-steps.2`), by SURFACE 2.1's walk. On them are the step's own writes so far, and those of the steps before it in the same round. Reads asked in one turn share one line call. With committed rows instead, 4 calls in 10 on a busy room gave up *(measured)*.
4. *Its writes are kept back* (`method-steps.3`). When the handler returns, they go down with its answer as one hand-in, with a check for each thing it read (SURFACE section 3 item 11). A handler that throws hands down its refusal and its checks, and no write.
5. *The check* (`method-steps.4`). The judge takes the hand-in, a refusal too, only if every check holds at the log end. A check names one of:
   - a row, and the version it was read at;
   - a row, as an earlier step of the round left it;
   - the partition and its last change, when the step read it in any way but a row by its key, a filter among them. So a new row there is seen.
6. *The answer* goes out once the log end it was judged on has committed (`method-steps.5`), also when the step wrote nothing: what it read may not have committed yet.
7. *A clash.* If a check fails, nothing of the hand-in is written, and the handler runs again from the start, first in its line (`method-steps.6`). After 8 tries the call is refused `conflict`. A step refused for its writes (`bad-shape`, `too-large`) ends with that refusal.

**A partition's last change** is kept for its slot, in a number of its own. The slot's sequence will not do: it moves when a call is taken, so a step whose partition got another call would fail each time. A write to another partition of the slot is then a needless clash, but a slot is 1 in 4,096. **After a dropped batch** (`writer-judging.11`) the leader's sequences start again from what is left, so a row can come to an old version with a new value. A step that read before the drop is a clash, whatever its numbers say.

**Rounds.** Steps that can run in one turn share a line call, each judged alone and in order; a line call for each was far slower. A step that clashed goes in a smaller round. The throwaway gathered at most 48 steps and 2 ms; no rule holds these sizes.

**The hold** (`method-steps.8`). A step that reads a big partition under many other writers can clash every time. So from its fourth try it holds its partition's slot, since the last change it is checked on is the slot's. Every other write to the slot waits behind it, in order, by the hold of SURFACE 2.2, with its clock and its drop at a loss of leadership. Two things differ from an app rule's hold:
- *A write from app code waits too*, and so do an expiry and a remove that fero makes. A step waits for nothing but its own reads and writes, so nothing can wait in a ring through it.
- *A step's end is judged at once*, even on a row an app rule holds. The rule's write then comes back to a row that moved, and is refused `conflict` (`app-judging.3`).

The model comes before the code here too: SURFACE 5.2 has the step's planted mistakes.

**What a step may not do** (`method-steps.9`). Each is refused where it is written, and the refusal says where that work goes:
- *Reach past what it was called on.* A method over several partitions is a root method that calls steps. All rows of one partition live in one group, so one kernel thread judges a step whole.
- *Wait for anything outside*: a fetch, a timer, another method. A step still running one macrotask after it began, with no read of its own open, is refused. The request itself may have left; only its answer is not waited for. Outside work goes through the outbox.
- *Open a link.* `connect()` has no meaning in a step.

A handler that must do one of these becomes a root method with a step under it: at least 5 of the 25 that [card 0007](cards/0007-methods.md) counted.

**Outside work: the outbox.** Three moves and no new rule. The step writes what is to be done in the row it changes (`charge: 'due'`), so the intent lands with the change or not at all. A deriver makes a row of an outbox resource from it, by a key of its own. A worker reads the outbox, calls out with that key, and brings the result back with a method call on the row. So no order is lost, but one is done exactly once only if the outside service checks the key. A helper for the worker is asked of slice 6's libraries, and the ladder (SURFACE 2.16) shows the pattern before that.

**A lost leader.** A hand-in of a term the copy no longer leads in is taken by nobody (`stream-numbers.13`), and its caller hears `unknown`, as for any call. The step has written all or nothing, so `retry: true` is safe for more methods, though it still may run one twice.

**A replay** (RECORDER 2.8) reruns each try from its recorded reads. The tries of one call share its link and ask number, so the tape's hand-ins tell them apart by their order.

**To settle before its code.** Each is the builder's, but where it says:
- (a) *Ops, `set(fn)`, guards and `ctx.batch` in a step.* The lean: an op and `set(fn)` are worked out at once on the row as the step reads it, a guard is judged there too, and `ctx.batch` writes its list. So code moves between the two kinds of method unchanged.
- (b) *What a step's write gives back.* It has no version before the step is judged. The lean: its ack's `version` is `undefined`, and the caller's answer carries the last one.
- (c) *App rules on a step's writes.* The lean: they run on the rows as the step read them, in the same turn, and the step's checks stand in for the write's hold.
- (d) *`ctx.id()` and `ctx.now()` on a second try.* The lean: the same ids, and the new try's time.
- (e) *How a running step is told from a waiting one* in the test world, where the main thread's turns are the seed's.
- (f) *A method declared for any place.* The lean: a step where it is called on a row or a partition, an ordinary handler on the root. A lens on a field counts as its row.
- (g) *An index from a partition to its rows*, so that a read of one does not walk its group (SURFACE 7.2 item 18). Its cost is read against the kernel's timed frames.
- (h) *The words of each refusal.* Users read them, so the owner sees them before the step is done.
- (i) *How a step's verdict comes back.* Call 1 returns a count today (SHAPES 10.1), and a hand-in is split among the kernel threads (SHELL 2.15). The lean: an item of a take, by link and ask number: taken, a clash, or too late.
- (j) *The bytes of a read at the log end, and of the ask to hold*: new forms of call 6, on the tape as its other forms are.
- (k) *A step whose writes pass one batch*, 1 MiB. The lean: `too-large`, and no second run.
- (l) *A step still in line when its caller's deadline has passed.* The lean: it runs, as an ordinary handler does once its call is taken.
