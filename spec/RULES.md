# A check of the app's own on each write (A4)

This page is the plan of step A4 of slice 4 ([SURFACE.md](SURFACE.md) section 6): a resource says, in a function, which writes it takes. **Built so far: the model, the kernel's and Node's parts, and the server's** (section 5). Section 1's words are the owner's to pick (section 8).

## 1. What a user writes

```ts
const stock = await fero('stock', {
  server: true,
  check: (next, now) => next.left >= 0 || `only ${now.left} left`,
})

// on a client
await stock.data.tea.left.set(op.incr(-5))   // throws: code 'rule', reason 'only 3 left'
```

- **`next` is the row as this write would leave it**, whole, whatever the write was: a set, a field, an op, a merge. **`now` is the row it lands on.** A remove has no `next`, a new row no `now`.
- `true` takes the write. A text refuses it, code `rule`, and is the reason the writer reads; `false` refuses it with no reason.
- Anything else is a mistake in the check: a throw, a promise, a forgotten `return`. The write is refused `rule-threw`, and the server prints one line that says so. A check with a mistake lets nothing by.
- Both rows are frozen, so a check can't change what it looks at.
- It runs on the leader alone, on the main thread. It is not awaited, and it reads nothing but what it is given.
- What fero removes by itself, a row whose `ttl` ran out or whose session ended, is not checked.

## 2. The idea: tried, checked, then judged

SURFACE 2.2 planned a **hold**: the write goes up to the main thread once every write ahead of it on its row has committed, and the row is held until it is back, or until a clock runs out. That was drawn before methods acted alone. A method's step ([STEPS.md](STEPS.md)) does the same work with nothing held: it looks at the log end, and lands only if nothing has moved since. A checked write does so too:

- The leader **tries** the write at the log end, by the code that judges every write, notes the row before and after, and puts it back.
- The main thread runs **the check** on the two rows.
- Its word comes down, and the write is **judged** as one that came now, if nothing has joined its slot since the try. Else it is tried again.

What that gives, beside the hold:

| | The hold | Tried, checked, judged |
|---|---|---|
| Writes to one row | one a commit: each waits for the one ahead to be on two disks | all that wait, tried and judged together, each on what the one before left |
| What the kernel gains | held rows, asks that wait in order, a clock, all dropped at a lost leadership | one read of the log end, which puts back all it tried |
| A row that moved | refused `conflict`, though the writer set no condition | checked again on the row as it is |
| A slow main thread | the clock runs out, and the held writes go on without their check's answer | nothing waits in the judge, and nothing goes on without its check |
| Where an op's result is worked out | in Rust, as for every write | the same |

## 3. How it runs

1. **The ask waits.** On the leader, Node routes an ask to write as ever. If its resource has a check, the ask is not judged: Node keeps it, whole, at the end of a line. Each slot has one line. Nothing of it is logged yet. A call stands in the line only behind an ask of its own stream, so no number is judged before the one ahead of it.
2. **The look.** At the end of its step, Node looks at each line that has asks and no look out. It tries them in order, each on what the one before left: its number first, then whether a call of its own writer still runs there (`stream-numbers.16`), then its own condition, then the change. The look ends at the first that would change nothing. All of it is put back, and the rows go up with the main thread's next take: for each write, each row it changes, as it was and as it left it.
3. **One that would change nothing** at the head of its line, a repeat, a gap, a condition that fails, a touch, needs no check. It is judged at once, and never goes up.
4. **The check runs** on each write of the look, in order, up to the first it refuses. The word goes down: how many it took, and the reason if it refused one. The main thread keeps nothing.
5. **The end.** If the slot's log end is the one the look read, each write taken is judged as an ask that came now, by the same code, every test made again. The one refused is answered by its code and reason, and is logged where any refusal is. Those behind it stay in line, and the next look tries them on the row that it did not change.
6. **A clash.** If a record has joined the slot since, or a batch was dropped, the word counts for nothing, and the next look tries them again.

So a write crosses up once and down once, and a busy row costs one look and one word for all the writes that came meanwhile.

**Nobody else moves the row between.** Each write to a slot of such a resource stands in the slot's one line, so two checked writes never clash. What can come between is what fero removes by itself, a method's step, and a new leader.

**The same log end** is two numbers: the slot's last sequence, and how many batches this copy has had dropped. A look costs a plain write nothing: a resource with no check has no line, and Node's test of that is one flag it holds.

**The writes of a word go in one batch.** Were they in two and Raft dropped the first, the second would land on a row its check never saw. So a look takes no more than one batch holds, and Node seals the open batch first when they do not fit what is left of it.

**Any record that joined the slot is a clash**, also one that changes no row, unlike a step's watch (`method-steps.4`): a refusal in the log moves its writer's mark, and with it what a look said of a number.

**A lost leader.** Each ask in line goes as one that comes then: on to the new leader, or refused `no-leader`. So does each ask of a line that holds one of a session whose lapse is coming, which a server holds back until the lapse has applied ([SHELL.md](SHELL.md) 2.15). A word for a look that is gone is dropped.

**A refusal is an answer**, so it leaves once the log end it was judged on has committed (`method-steps.5`): a check may have read a row that a lost batch takes back. Its reason waits with Node. A resend's refusal is logged by its code, as every refusal is, so a third copy is told the code and no reason.

**A copy that asks twice.** An ask not logged leaves no trace, so a writer that lost its leader sends it to the next one, as it does any write. If it comes twice to one leader, the second stands behind the first, and is a repeat once the first has landed.

**A batch is one change**: it lands whole or not at all, and no one ever sees it half done. So each row it changes is checked once, as it was before the batch and as the batch leaves it, however many of its items change it. A check that holds two fields together, such as `next.left + next.sold === now.left + now.sold`, takes a batch that writes one after the other.

**A method's own writes** are one change too, and are checked as it ends: its step asks for each row it wrote as it was and as its writes leave it, and `check` runs on each that changed. One refused ends the call with that code and reason, and nothing it wrote lands. In between, the method may leave a row any way it likes. The rows checked are those its writes then land on, or it runs again ([STEPS.md](STEPS.md)).

**A deriver's writes** into a resource are not checked, and never wait in a line: a refusal would stop the deriver.

**A server's own writes** are checked as a client's are.

**A check that takes long** holds the main thread, not the kernel: plain resources go on, and other checks and methods of that server wait. It has no limit of its own. No clock can stop code that never waits, and to refuse a write whose check has said yes, because it was slow, would only throw a good answer away.

**An earlier form** kept each line on the main thread, which asked for its looks by a call of its own, as a method's step does. It crossed twice each way for a write, and the line, its clashes and a lost leader were written again in TypeScript. It was set aside before any of it was built.

## 4. What it changes in the rules

- `app-judging.1` to `.4` were the hold's four. Two take their place: a checked write lands only on the row its check saw, and is else checked again (`.1`); and nothing of it is judged, logged or answered before its check, but what would change nothing (`.2`).
- `leader-code.1` and `.2` keep their sense, in the words of section 1.
- `method-steps.8`, a step's hold from its fourth try, loses the machine it was to borrow ([STEPS.md](STEPS.md) 4).

## 5. The model, before the code

The plain model the kernel runs beside ([beside.rs](../crates/sim/src/beside.rs)) gains checked writes beside its plain ones and its steps, with the commit lagging, dropped batches and changes of leader as it has them. The stand-in for the main thread runs drawn checks: on `next` alone, on both rows, one that refuses often, one that throws.

**The reading, written before the run.** For each checked write in the log, take the row just before its record and run the check there with nothing else: it must say yes, and the record must be what the write makes there. For each refusal, the same on the log end it was judged on, which must have committed when the answer leaves. A write has one record at most, whatever was sent twice. The writes of one writer to one partition land in the order it made them.

**It must catch each of six planted mistakes:**
1. a write lands though its row moved after its check saw it;
2. a write behind a refused one on its row is judged by what its check said of the row the refused one would have left;
3. an ask sent twice, the second while the first one's check runs, lands twice;
4. an end that comes to a copy that leads no more, or leads in a later term, is taken;
5. the check is given the row as applied, not as it is at the log end;
6. a refusal leaves before the row it was judged on has committed.

The first, third, fourth and fifth stand for four of the six that SURFACE 2.2 named for the hold. The other two, a write let in after its clock ran out and app code left waiting behind a hold, have nothing left to go wrong.

**Built, and it holds** ([checked.rs](../crates/sim/src/beside/checked.rs)): 6,000 seeds green, each mistake red within 100. A method's steps run beside the checked writes, and writes that go up to no check stand for what fero removes by itself. It found three holes in what this page first said:
- The look tried each write by its condition alone. One that was a repeat, or stood behind a gap, was then counted as landed, and the check of the next one saw a row that never was. Now its number is tried first, and a look ends at the first write that would change nothing.
- The watch was a step's, which a refusal in the log does not mark. A write held up by a gap, so never checked, landed once the refusal before it had filled the gap. Now any record is a clash, and a write that needs no check is judged on the very log end that says so.
- The look left out the test for a writer's own live call. The judge refused such a write `retry`, and the check of the next one had seen a row that never was.

**The kernel's look and refusal are built** ([check.rs](../crates/kernel/src/check.rs)), and run beside the model in the same seeds. A second plain model holds each kind of write a look can try, an op, a merge, a batch, a room write, a ttl, a lock, a tie ([mix.rs](../crates/kernel/tests/mix.rs)): what is tried leaves no trace, says the rows before and after, and stops where nothing would change.

**Node's lines are built** ([checks.rs](../crates/kernel/src/checks.rs)), with what goes up and the word that comes down ([SHAPES.md](SHAPES.md) 10.2, 10.3). A planted mistake in the rows showed one of its own: the room for a word's writes was counted larger than the look had found it, so writes that just filled a batch were looked at again without end. The look now says what they need.

**The server's part is built** ([check.ts](../server/check.ts), [step.ts](../server/handler/step.ts)): the check at the open, the word on each look, and a method's writes at its end. A test on a real server holds the answers a client, the server itself, a batch and a method read.

**The test world runs it** ([checked.ts](../world/checked.ts)): on `checked` whole servers and clients write, remove and call methods under the chaos of `base`, on resources whose check turns down one change in five by both rows, now and then by a throw. At a seed's end each change in the log is put to the check again, alone, on the row right before it. Each refusal an app read must be the check's own word on a row the log held then. `leader-code.1` or `leader-code.2` switched off goes red on seed 1.

It found two faults. One was the simulator's: a kernel thread ran ahead of a turn's next take before the turn had read the answer to its last line call. The other was the server's: a handler's read that had ended left its 200 ms timer, which later woke the main thread for nothing.

## 6. Order of work

1. The model, its reading and its six mistakes.
2. The kernel: the look and the refusal, beside the model.
3. Node: the lines, the item that goes up and the word that comes down.
4. The server: `check` at the open, a method's writes, `rule` and `rule-threw`.
5. The test world: a resource with a check, and a monitor that runs each check again on the log.
6. An example, and the speed.

Each step stops on a red check.

## 7. Speed

Read before and after on one box, in turn, and recorded:
- checked writes a second against plain ones, on one busy row and on 1,000 rows;
- the median write, one at a time;
- a plain write's instruction count on a resource with no check, which may not move past the noise of its reading: the test is one flag of the resource's facts.

**The line each must pass, written before the first run.** On one busy row, more than one write a commit, or the step has no case over the hold. On 1,000 rows, at least a quarter of the plain rate of the same harness.

**Read** (a cloud box, 4 cores, one server, the app's own function in Node; provisional; three runs each):

| Writes a second | Plain | Checked | Share |
|---|---|---|---|
| One busy row, 64 in flight | 39,444, 41,056, 32,986 | 31,450, 34,083, 30,299 | 80 to 92% |
| 1,000 rows, 256 in flight | 81,823, 73,922, 81,721 | 53,922, 46,408, 52,178 | 63 to 66% |
| One at a time, the median | 0.16 to 0.37 ms | 0.19 to 0.46 ms | |

Both lines pass: one row takes over 30,000 writes a second where one at a time takes at most about 5,000, so many share a commit. The instruction count of a plain write is read with gate 9, before this step joins the main line.

## 8. Open

1. **The words of section 1** are the owner's. The design record has three keys in place of one: `validation(rec)`, `schema`, and `rules.write(who, rec, current)`, with three codes, `invalid`, `schema` and `rule`. One function that sees both rows does the work of all three. A schema of the common form (an object with `~standard`) can be given as the `check` itself.
2. **Who is writing.** `rules.write` was to be told who. Nothing says who a client is before the door is built (the `design` branch). `check` can take it as a third argument then.
