# Question 18. Slice 1b: the thread hop's miss, writes below an array, the caps' unit, four stops' names

**Answered 2026-12-19 (see Answer); open from 2026-12-18.** Four questions, yours under V5-40: a speed bar's miss (question 1), a rule moved between slices (question 2), a number users meet (question 3), and refusal names, a fixed shape (question 4). Raised by the shell's page, [spec/SHELL.md](../SHELL.md) 7.3, items 15, 16, 12 and 10, where each has its full reading.

1. **The thread hop misses its room on the cloud box.** May the addon (H8) be built now, and the hop judged on the laptop?
2. **A field write below an array.** The server and the client disagree on the row. Which way closes it?
3. **The unit of the 1 MB caps.** MiB (2^20 bytes) or MB (10^6)?
4. **Names for four disk stops.** Are the proposed names right?

When it is due, and what waits:
- Question 1 is due before H8's first timed reading. Nothing waits on it: H8 starts on option A, the recommended one, and the addon's code does not change under B to F.
- Question 2 is due before slice 1 ends. Until then the codec guard stays red below an array, and the world sends no array.
- Questions 3 and 4 are due before SHAPES is fixed at slice 1's end. Until then the page holds 2^20 and the four stops run with their names open.

Silence is never a yes.

## Question 1. The thread hop's miss

**What it is.** In slice 1 the main thread (JavaScript) calls the kernel thread for each read and hand-in, and waits for the answer. The hop is that wait. SHELL 2.8 fixed its frame before any run: the p99 of a turn's calls must fit in the 12 µs the running sum leaves (P4-perf: 0.300 ms a batch, less 0.288 ms of work). A miss on the cloud box is a provisional finding that moves the named cuts before the addon; the kill stays P4's line on the laptop.

**What was done.** The hop was split by a run, then three cuts were tried, each kept only by a rule written before its run. Two were kept: one buffer that goes whole with each call (no copy), and the kernel thread spinning a short window after it wakes the main thread. A third, a long apply stepped in pieces, missed its rule and was taken out.

**Where it stands** *(measured on the cloud box, provisional, V5-41)*. p99 against 12 µs: idle 183.5 µs, P4's pace 13.0, with calls 54.0, with the listen call on 15.5. P4's pace misses by 1 µs. What is left of each tail: at P4's pace and with the listen call, mostly time the threads spend off a core on a 4-core box shared with the load; with calls, mostly waiting behind a durable mark's step.

### A (recommended): go on to H8, and judge on the laptop

The addon is built on the hop as it stands. P4's line on the laptop (H11) says whether it fits.

The case for it: the cloud box is loaded and shared (the load runs on it too), and the tails left are mostly cores, which the laptop reads fairly. The rule already says a cloud miss is not a kill.

The case against: a miss on the laptop is found after the addon, and the cuts below come then, around built code.

Cost: nothing now.

### B: cut inside an entry's apply now

A durable mark's step applies its records a bounded count at a time, with a "go on" input on the tape between. Aimed at the calls case's wait behind marks, a third of its tail.

The case against: its gain is not known (the run found a mark's step long with about two entries in it, and did not split the apply's time from the rest), and it adds kernel code inside the apply and a draft tape kind.

Cost: about the size of the cut taken out (some 500 lines with its tests) *(a guess)*.

### C: a client frame stepped in pieces

A frame's asks judged a bounded count at a time, with a "go on" input between. Aimed at client frames' steps, about a tenth of each busy case's tail.

The case against: as B, at the route instead of the apply, and one frame's answers spread over several steps.

### D: a longer spin for the answer

The main thread spins longer before it parks for an answer (20 µs to about 100). Aimed at the calls case, where 5,818 of 9,250 tail calls parked for their answer.

The case against: the main thread holds a core while it waits behind a step, taken from the other threads where cores are short; it spares the park, not the wait behind the step.

### E: a core of its own for the kernel thread, and for the main thread

Each kept on a core no other thread of the process uses. Aimed at the time off a core, more than half the tail at P4's pace and with the listen call.

The case against: two cores held by each server; a new outside call (`sched_setaffinity`) and a dial, or an operator's step; it cannot be read fairly on the 4-core cloud box, so its reading would be the laptop's anyway.

### F: a longer wake window

The kernel thread spins longer after it wakes the main thread. Aimed at idle's last calls, which find the kernel thread parked.

The case against: a core held for the window after each wake (cheap at idle's one wake a second); it does not reach the busy cases. H11 sets this dial anyway.

## Question 2. A field write below an array

**What it is.** `fold-all.1`: a server applies a record in Rust, into bytes; a client folds it through `data`'s lane, into objects. They must give the same row. Below an array they do not: the kernel makes a clean `{}` (SHAPES 4 has no bytes for an array with a named field), while `data` 5 keeps the array and sets the field on it (NOTES 50). The codec guard (SHELL 5.6) shows it on its whole draw: 1,041 rows split below an array, for example a write of `["c"] = 7` on an empty array gives `{"c": 7}` on the server and an array with a field `c` on the client. It also shows two smaller classes, both closed by `shape-rule.2` in slice 4: a write through a prototype's name (15) and half of a character past U+FFFF (103).

`shape-rule.2` refuses these writes from slice 4 (a field write whose parent is an array by a name, a text, a number or null). The question is what slices 1 to 3 do.

### A+ (recommended): turn on all of `shape-rule.2` in slice 1

A field write whose parent is a text, a number or null, a name or `length` on an array, or an index past an array's end, is refused `bad-shape`; a key `__proto__` anywhere on the path is refused `bad-key`; a remove of an array's item is refused `sparse-hole`. An index inside an array is taken and the array kept, as `data` does. An index equal to the length (an append, which leaves no hole) is taken too: that reading is yours, and the recommended one.

The case for it: the server and the client agree from slice 1, and the guard goes green as slice 1's plan says. Users meet one rule from the start, the one slice 4 promises, rather than a change at slice 4. The odd spreads copied from `data` (a text's characters spread into keys) are no longer reached. It also ends a cost the guard found on the client: a `length` write of 2^31 gives an array that long, nearly all holes, which `data` copies at each later write to the row, about a minute each *(measured, provisional)*.

The case against: a rule moves from slice 4 to slice 1, with its `bad-key` and `sparse-hole` refusals. The judge must know the kind of each parent on a write's path at the log end, so PK1 and PK2, already over their bar, are read again *(reasoned)*.

### A: turn on only the array half now

As A+ for arrays only.

The case for it: a smaller move, and it ends the largest class.

The case against: the guard stays red on the two smaller classes until slice 4, so slice 1's plan for the guard is not met; users meet the rest of the rule at slice 4. The judge still widens its look to arrays.

### B: `data` 5 makes a clean `{}` below an array

The case against: it throws array items away for every `data` user, and an index write still cannot follow; it moves the split into the other library more than it closes it. A `data` SCHEDULE change and version bump.

### C: SHAPES gains bytes for an array with named fields

The case against: a fixed byte shape changes, hard to take back once SHAPES is fixed; holes still have no bytes, so `length` and an index past the end still split.

### D: leave it until slice 4

The case against: `fold-all.1` stays knowingly broken below an array through slices 1 to 3, and the guard stays red.

## Question 3. The unit of the 1 MB caps

**What it is.** SHAPES 1 caps a record and a batch at "1 MB". The page reads it as 1 MiB, 2^20 bytes, and the leader's seal holds a batch to it. That sets the largest write a user can make: a change of at most 2^20 − 107 bytes (1,048,469); one byte more is refused `too-large`. The record and row caps (SHAPES 1, the API page's 8) take the same unit.

### A (recommended): MiB, 2^20 bytes

The case for it: a power of two matches the buffers and the frame cap (4 MiB) already in SHAPES; it is what is built and tested.

Cost: SHAPES and the API page say "MiB" where they say "MB".

### B: MB, 10^6 bytes

The case for it: the round number users may expect.

Cost: the largest batch and write are 48,576 bytes smaller; the seal, its tests and the docs change.

## Question 4. Names for four disk stops

**What it is.** Four stops of slice 1b end the server with a sentence and a status, and each needs a name in SHAPES 11.7's list of refusals, which users and operators read. Built with their names open:
- a dir marked condemned after a failed flush, or one holding a file of another dir: proposed `dir-condemned`;
- a group whose journal has a row that cannot be read, with rows after it: proposed `group-tainted`;
- a file whose version boot cannot read: proposed `dir-version`;
- the journal reader unable to read a restore or a read-back it was asked for: proposed `journal-unreadable`.

### A (recommended): the four as proposed

Each names what an operator must look at.

### B: one name for all four, `dir-broken`, with the sentence saying which

Fewer names; less for a script to tell apart.

### C: names of your own

Answer in words.

## Answer

**The recommended option on each**, the owner's choice, 2026-12-19 ([V5-59](../../docs/DECISIONS.md)). Question 1 was not asked again: H8 was built on option A and the laptop's sheet reads the hop. Question 2, A+: all of `shape-rule.2` is in slice 1, with an index equal to an array's length taken; the rule's move raises slice 1's budget to 270 and lowers slice 4's to 141. Question 3, A: the caps are in MiB. Question 4, A: `dir-condemned`, `group-tainted`, `dir-version` and `journal-unreadable`.

*Added with the answer, 2026-12-19, not part of the question as asked:* question 2's option A+ moves one rule record from slice 4 to slice 1. Slice 1 held 282 records against a ceiling of 282 (its budget of 269 with 5 % of headroom), so the move needs the budget line below, which the ledger gate reads:

```
budget 0018: layers L0 86 L1 218 L2 115 L3 146 L4 107 L5 110 D 56 | slices S0 0 S1 270 S2 132 S3 58 S4 141 S5 78 S6 84 S7 22 S8 54 | whole 838 | headroom 5 %
```
