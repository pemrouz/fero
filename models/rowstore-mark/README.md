# The row store's window mark

The model [spec/HEAL.md](../../spec/HEAL.md) 5.2 item 6 owes, which V5-58 item 4 moved to slice 2: the mark of [spec/ROWSTORE.md](../../spec/ROWSTORE.md) part 2 at the grain of single loads and stores, with the kernel, the main thread and one cut reader, and three planted mistakes (ROWSTORE part 2, "How it is checked"). No product code. One TLA+ spec, [RowMark.tla](RowMark.tla), one `.cfg` a bound, [run.sh](run.sh), results in `results/`.

`results/` keeps a line for each run and a row for each mutant. The other files this page names there (traces, each run's JSON, the tools' last lines) are in git: `git show f266ec3c:models/rowstore-mark/results/`.

Each claim is marked: *(checked)* by TLC on every reachable state of the stated bound, *(measured)* a count or a time from a run here, *(reasoned)* argued and not run.

## The question

A **place** is a row's fixed spot in the row store. One kernel thread owns a region of places and is the only thread that writes them. Other threads read the same memory with no lock. ROWSTORE part 2 says how:

- A **window** is the changes between two wakes of the main thread. The kernel closes the open window at a wake, and wakes only once the main thread has taken since the last wake (`main-wake.1`). A **take** takes every closed window.
- Each place has a **mark**: the newest window in which the kernel edited it. Before the kernel first edits a place in the open window, it copies the place's facts and bytes into that window's **saved bytes**, links the copy to the place's older copy, and only then sets the mark. Later edits in the same window copy nothing.
- The **main thread** reads a place as of its last take (`row-store.3`). It looks at the mark. If the mark names a window not yet taken, it follows the saved copies back to the oldest made since the take. Otherwise it copies the place and looks at the mark again; if the mark changed, it reads the saved copy instead.
- A window's saved bytes are freed once the kernel sees that window taken.
- A **long row**, too big for its place, is kept in a buffer of its own. Its first edit in a window writes a new buffer, and the old buffer becomes the saved copy.

ROWSTORE part 3 adds a **cut**: a reading of the rows as they stood at one log position. The cut has one bit a place and its own saved bytes. Before the kernel first edits a place after the cut's position, it copies the place into the cut's saved bytes and then sets the place's bit. A cut reader reads a place whose bit is set from the saved copy; any other it copies and then looks at the bit again. The cut's saved bytes go when the cut closes, after its last reader is done (`row-store.5`: a snapshot is such a cut).

So: does every read by the main thread give the value as of its last take? Does every cut read give the value at the cut's position? Does any read touch freed bytes? Does the kernel ever wait for a reader, or a read for the kernel? Does a read need more than two saved copies of a place? Is memory bounded?

HEAL's pick 8 keeps every read of the row store on the kernel thread in slice 2, so this model gates no slice-2 code. It checks the plan for the first thread other than the kernel's that reads the store.

## In short

As ROWSTORE writes it, the mark holds for the main thread, with short rows and long ones: every read gives the value as of the last take, no read touches freed bytes, a read needs at most two saved copies, memory stays bounded, and the kernel never waits for a reader nor a read for the kernel *(checked)*. It holds for the cut reader on short rows too. It fails once a cut meets a long row: a cut reader can be in the middle of copying a long row's old buffer when that buffer, now a window's saved copy, is freed at the window's take (finding 1; `asis-long`, 18 states). Two changes close it, each needed: the cut holds each long row's buffer as it was when the cut opened until the cut closes, and the cut reader loads a long row's buffer pointer before its first look at the bit. With both, every bound holds, up to 8,551,184 states. Each of the three planted mistakes turns the property the reading named red, and so do the cut's twins. HEAL's pick 8 keeps every read on the kernel thread in slice 2, so this gates no slice-2 code; it is the plan for the first other thread, and the plan needs the two changes and the memory orders below. The mutant tool, on the fixed variant, caught 109 of 109 (100 %, bar 85 %), the ten flips among them; two drops it counts as not rules are gaps in this model's frame, said under the mutants.

## The world

One region, `NP` places, each with two words of bytes. A place in `LongP` is a long row: its bytes are in a buffer the place names. Every other place holds its bytes itself.

- **Each step is one atomic load or one atomic store of one word**, or a write into memory no other thread can reach yet (a fresh saved copy, a long row's new buffer). Memory is sequentially consistent: every thread sees the stores in one order (see "What it leaves out").
- **Values.** Each edit writes a new value, the edit's number, into both words of the place. So a copy made while an edit is under way can be **torn**: one word old, one new.
- **The kernel thread** makes `MaxEdit` edits, each to a place of its pick, and between two edits (never inside one) may wake the main thread (closing the open window, up to window `MaxWin`), see a take and free what it may, open a cut, or close a cut whose reader is done. An edit's steps, in ROWSTORE's order: the saved copy (one step: no one can reach it yet), the place's link to it (`head`), the mark; then, while a cut is open and the place's bit is clear, the cut's copy and the bit; then the bytes, word by word, or for a long row's first edit in a window a new buffer and the place's pointer to it.
- **The main thread** takes when woken, and makes `MaxRead` reads, each of a place of its pick, at its own pace. A copy loads the long row's buffer pointer first, then each word.
- **The cut reader** starts when a cut opens (`MaxCut` cuts in all) and reads every place in order, at its own pace. When it is done, the kernel may close the cut.
- **Memory.** An allocator hands out buffers and saved copies and never reuses one, so a load from freed memory is seen as such. The allocator's books and the counters of the bounds are the world's (`\* env`).

**The plants** (`Plant`, each a config of its own; none in the scored bounds):

- `markafter`: the mark set after the edit (ROWSTORE's first planted mistake).
- `nolook`: a main-thread read without its second look (the second).
- `freeearly`: a window's saved bytes freed at its close, before its take (the third).
- `bitafter` and `cutnolook`: the cut's twins of the first two (the bit set after the edit; a cut read without its second look).

**The fixes** (`Fix`): ROWSTORE as written has none. Two changes, each to how a cut meets a long row, can be turned on (see "What the model found"):

- `hold`: the cut holds each long row's buffer as it was when the cut opened, and that buffer is freed only once both its window has been seen taken and the cut has closed.
- `ptrfirst`: the cut reader loads a long row's buffer pointer before its first look at the place's bit.

Neither changes anything for a short row.

## The rules

Each rule line in the spec ends `\* @rule <id>` with the ledger's id, or `line:<name>` for a line that is part of how a rule is carried out and has no id of its own.

| Action | What it does | Ids |
|---|---|---|
| `FirstShort`, `FirstLong` | the first edit of a place in the open window: its facts and bytes (a long row: its buffer) into the window's saved bytes, linked to the older copy | `line:first-in-window`, `line:save-bytes`, `line:save-facts`, `line:link-older`, `line:old-buffer-saved`, `line:edit-place` |
| `Again` | a later edit in the same window copies nothing | `line:again-in-window`, `line:again-copies-nothing` |
| `Link`, `Mark` | the place names its newest copy; only then the mark | `line:link-place`, `line:mark-after-save` |
| `CutSave`, `CutSkip`, `Bit` | while a cut is open, the first edit after its position copies the place into the cut's saved bytes, then sets the bit; later edits copy nothing | `line:cut-save`, `line:cut-save-once`, `line:bit-after-save` |
| `W1`, `W2`, `Swap` | the bytes, word by word, after the marks; a long row's first edit in a window writes a new buffer | `line:edit-after-marks`, `line:edit-bytes`, `line:long-new-buffer` |
| `Wake` | the open window closes only once the main thread has taken since the last wake | `main-wake.1`, `line:close-window` |
| `See` | the kernel loads the take and frees every taken window's saved bytes (with `hold`, not a buffer the cut holds) | `line:see-take`, `line:free-taken`, `line:hold` |
| `COpen`, `CClose` | a cut opens between two kernel steps, one at a time; it closes when its reader is done, and its saved bytes and bits go | `line:cut-open`, `line:one-cut`, `line:hold`, `line:cut-close`, `line:cut-free` |
| `Take` | the main thread waits for its wake and takes every closed window | `main-wake.1`, `line:take-all` |
| `ReadOld`, `ReadNew`, `MPtr`, `MC1`, `MC2` | the first look at the mark; a copy, word by word | `row-store.3` (look, copy), `line:read-place` |
| `MSame`, `MChanged` | the second look | `line:second-look` |
| `MHead`, `MBack`, `MHit` | follow the saved copies back to the oldest made since the take, and read it | `line:follow-saved`, `line:oldest-since-take`, `line:read-saved` |
| `CPtr`, `CLookSet`, `CLookClear`, `CC1`, `CC2`, `CSame`, `CSetNow`, `CSaved`, `CNext`, `CEnd` | the cut reader: the bit, a copy, the second look, the saved copy, the next place | `row-store.5` (look, copy, saved), `line:cut-second-look`, `line:cut-in-order` |

`line:between-steps` marks "between two kernel steps" in each kernel step that needs it, and `line:reader-between-reads` the main thread's.

## The properties

Each holds on every state of every bound:

- `MainReadRight` (`row-store.3`): every read by the main thread returns the place's value as of the end of the last window it took. So a pass of many reads with no take between them is as of one take ("Bounded chunks").
- `CutReadRight` (`row-store.5`, ROWSTORE part 3): every cut read returns the place's value at the cut's position.
- `NoFreedTouch`: no read touches freed bytes. In every state, no reader's next load is from a buffer or a saved copy that has been freed, and every place's current bytes are allocated.
- `KernelGoes`, `MainGoes`, `CutGoes`: the kernel never waits for a reader, and a read never waits for the kernel, as a property of enabledness. In every state, a thread in the middle of an edit or a read can take its next step, whatever the others are doing; a kernel between edits can begin an edit of any place while it has edits left; a main thread between reads can begin a read of any place while it has reads left. From the actions, too *(reasoned)*: no step of an edit or of a read has a guard on another thread's words. Two steps do, and neither is a wait: the kernel's wake reads the take (`main-wake.1`), and the kernel goes on editing meanwhile; the main thread's take waits for a wake (`main-wake.1`), and a take is not a read. The kernel's close of a cut waits for its reader to be done, and the kernel goes on editing meanwhile.
- `TwoCopies` (ROWSTORE: "a read may need at most two saved copies of a place"): at most two saved copies of a place were made since the main thread's take, and a read loads only such copies.
- `MemBound`: memory is bounded. At most one closed window waits to be seen taken; the saved copies left are of windows not yet seen taken, so at most that closed one and the open one, one copy a place each; the cut's saved bytes, at most one copy a place, and the long-row buffers it holds, at most one a long row; no other bytes are allocated; and none of the cut's are left once it closes.
- `CutWhole`: the cut reader reads each place once, in order, and is done only when it has read them all.
- `TypeOK`, the variables' ranges.

`NoStuck`, at rest (no step of any thread can run): every thread is idle and no cut is open; every bound is spent; every edit and every read that began has ended, each read with a result; every closed window has been taken and seen; and the only saved bytes left are the open window's. There are no machines here, so "every machine up" is every state.

### Reach checks

Each says a goal is never reached; TLC must find it violated. Each runs `Spec` with its one property.

| cfg | Goal |
|---|---|
| `reach-closed` | a main read that needed the closed window's saved copy |
| `reach-open` | a main read that needed the open window's saved copy, by its second look |
| `reach-torn` | a torn copy, which the second look then throws away |
| `reach-two` | a place with two saved copies made since the take |
| `reach-walk` | a main read that walked past the open window's copy to the closed one's |
| `reach-freed` | a window's saved bytes freed |
| `reach-cutedit` | a cut read of a place edited after the cut opened |
| `reach-longfreed` | a long row's old buffer freed with its window |
| `reach-held` | the cut reader copies a long row's buffer that only the cut keeps (the `hold` fix at work) |

## The reading

Written and committed before any planted mistake, reach check or mutant run (V5-62). It may get stricter after a run, never looser.

**The frame was sized before this reading** *(measured)*: the scored bounds and the big bounds were run on the model, and the design as written was run with a long row and a cut (`asis-long`), with each fix alone (`hold`, `ptrfirst`) and with both. The first form had every edit step, the readers' pointer loads for short rows and the kernel's words between edits as steps or values of their own; it took 3.2 million states unfinished on a bound of two reads, three edits and a cut. The kernel's saved copy was then merged with the edit's first step (no other thread can reach it yet), a short row's copy loads no pointer (it has none), and the kernel's and readers' own words go back to their start between edits and reads. `kfin`, `nfin` and `cn` were added so that an edit or a read that never ends, or a cut reader that loops, is caught. With these the bounds below end in seconds.

**The bounds.** One TLC worker, `-Xmx2g`. Each runs `Spec`, safety only, with every property above; there is no liveness check, since every bound's counters end every run (each step moves a counter, a thread's place in its work, or a pointer along a finite chain), so a run that cannot end is caught by `NoStuck` or by an enabledness property. Every bound runs the fixed variant, `Fix = {"hold", "ptrfirst"}`; on a bound with no long row (`LongP = {}`) the fixes change nothing, so `main`, `cut` and `both` are the design as ROWSTORE writes it.

| cfg | The world | Why |
|---|---|---|
| `main` | 2 places, short rows; 3 edits; windows 1 to 3; 2 reads; no cut | the kernel and the main thread: the mark, the second look, the walk back, the wake and the free (a mutant bound) |
| `cut` | 2 places, short rows; 3 edits; windows 1 to 3; no reads (the main thread takes); 1 cut | the kernel and the cut reader (a mutant bound) |
| `long-main` | `main` with place 2 a long row | the new buffer, the old one saved, the pointer load (a mutant bound) |
| `long-cut` | `cut` with place 2 a long row | the finding's world: a cut and a long row's buffers (a mutant bound) |
| `long` | all three threads; place 2 long; 2 edits; 1 read; 1 cut | the three at once (a mutant bound) |
| `both` | `long` with short rows only | the three at once, the design as written |
| `big-main` | 2 places, place 2 long; 4 edits; windows 1 to 4; 2 reads; no cut | more windows and edits |
| `big` | all three threads; place 2 long; 3 edits; windows 1 to 3; 1 read; 1 cut | the three at once, wider |
| `big-cut` | 3 places, place 3 long; 4 edits; windows 1 to 4; 1 cut; no reads | the cut reader across three places and four windows |

A bound with all three threads, two reads and windows 1 to 4 passed 4 million states in 3 minutes with its queue still growing, so it was stopped; `big`, `big-main` and `big-cut` split it.

**The variants** run beside them, each with the answer it must give: `asis-long` (the design as written on `long-cut`'s world: violated, `NoFreedTouch`), `hold` (the hold alone: violated, `NoFreedTouch`), `ptrfirst` (the pointer first alone: violated, `NoFreedTouch`).

**The planted mistakes**, each a config of its own, each with the one property it must turn red, named here before its first run:

| cfg | The mistake | World | Must turn red |
|---|---|---|---|
| `plant-markafter` | the mark set after the edit | `main` | `MainReadRight`: a read looks at the old mark, copies the new bytes, looks again and sees the old mark, and returns the new value |
| `plant-nolook` | a read without its second look | `main` | `MainReadRight`: a copy made across an edit, torn or new, is returned |
| `plant-freeearly` | a window's saved bytes freed at its close, before its take | `main` | `NoFreedTouch`: a read as of the last take follows the mark to the closed window's copy, which is freed |
| `plant-bitafter` | the cut's bit set after the edit | `cut` | `CutReadRight` |
| `plant-cutnolook` | a cut read without its second look | `cut` | `CutReadRight` |

**The scored model** is the fixed variant. The mutant tool runs it on `main`, `cut`, `long-main`, `long-cut` and `long`, in that order.

**The tool's settings.** Cap: the tool's factor 10, per bound. Per-run limit: `--limit 300`. One worker (`--workers 1`), `JAVA_MEM=-Xmx2g`. The bar: 85 % on the whole score, strict as the tool counts it (V5-62, DEV-03, DEV-10 (c) and (d)).

**The tool's twelve choices** are as [models/tools/README.md](../tools/README.md) "Choices where V5-62 says nothing" gives them, with no change here: (1) a site whose drop is ill-formed or unbounded is not a rule; (2) a drop that ends tlc-failed or timeout is unfinished, and the line starts `FAIL`; (3) Java's and TLC's own failures are tlc-failed; (4) a rule's flip or swap that is ill-formed, unbounded, timed out or tlc-failed stays in the denominator, not caught; (5) a rule's own drop is one of its mutants, and the bar is read on the whole; (6) a `later` tag is accepted only if its drop is equivalent on every bound; (7) a mutant runs on each bound until one catches it; (8) equivalence compares first states, states and steps, stuttering left out; (9) swaps only inside one update's ordered list; (10) every kind of property failure counts as caught, but a temporal one in a run that hit the cap is unbounded; (11) a tag covers the sites that start on its line, and text no site covers is a note; (12) the cap is per bound, with one worker.

**The sites** (`mutants.py sites`, before any run): 138 to drop (61 guards, 77 updates), 67 `env`, no `later`, no notes. Twelve comparisons are in sites (`s004`, `s018`, `s028`, `s081`, `s087`, `s113`, `s118`, `s126`, `s151`, `s154`, `s194`, `s201`), so at most twelve flips; no update holds an ordered list, so no swaps.

**Lines tagged `env`, and why.** The bounds' counters and their guards (`nedit < MaxEdit`, `nread < MaxRead`, `ncut < MaxCut`, `wo < MaxWin`, and their updates). The allocator's books (`lb`, `le`, `nb`, `ne` where a step allocates): which memory is free is the world's, and `NoFreedTouch` reads it. Which places are long (`p \in LongP`, `p \notin LongP`). The plants' frees in `Wake` (`Early`, empty when no plant is on). `COpen`'s "the reader is idle" and the reader's start (one reader, started by the cut). The ghosts only the properties read (`val`, `cval`, `tkval`, `cutval`, `msrc`, `mlook`, `kfin`, `nfin`, `cn`). And the threads' own words set back to their start when an edit or a read ends (`kp`, `kf`, `mp`, `m1`, `mo`, `ms`, `mw`, `co`, `cw`), which keeps equal states equal. No line is tagged `later`: nothing here waits for another slice.

**What is not mutated, and why.** The order of the kernel's stores and the readers' steps is in definitions outside the region (`AfterHead`, `AfterMark`, `AfterCSave`, `AfterBit`, `AfterEdit`, `EditStep`, `AfterCopy`, `AfterCCopy`, `CutAt`, `AfterCPtr`, `CopyFrom`, `CopyAt`, `CoAt`, `HeldAt`, `KDone`, `KEnd`), each a switch for a plant or a fix around ROWSTORE's order. The tool does not swap bullets, so the order is checked by the plants instead: `markafter` and `bitafter` move a store, `nolook` and `cutnolook` drop a step, `freeearly` moves a free. `Gone`, `GoneB`, `Early`, `EarlyB` and `Dead` are parts of the frees' updates. `Init` and the properties are outside the region.

**Sites that may not be rules here, said before the run.**

- `s013` (`FirstShort`'s `kf' = TRUE`): a short row is edited in place either way.
- `s031` (`Again`'s `kf' = FALSE`): `kf` is already false between edits.
- `s086` (`See`'s "between two kernel steps"): a free in the middle of an edit frees only windows the main thread has taken, which no edit touches.
- `s087` (`See`'s `ks < tk`): a look at a take already seen changes nothing.
- `s092` (`COpen`'s "no cut open") and `s103` (`CClose`'s "a cut is open"): the reader is idle exactly when no cut is open, and done only while one is, so each is implied by a reader guard.
- `s113` (`Take`'s "a window closed since the last take", `main-wake.1`'s "waits for its wake"): a take with nothing new changes nothing here. The rule's other half, the kernel's wake (`s081`), is the one that bounds the windows.
- The drops that let a step run with a thread's place or pointer at its start value 0 (`kp' = p`, `mp' = p`, `mo' = p`, and many "where it is in its work" guards: a step taken from idle) may make TLC index out of range: ill-formed, so not a rule (choice 1).

The other sites should be caught, and every flip of a rule. Each is listed after the run with its class.

*A correction to the ids, made while the mutants ran and before their result.* The ids above first came from a listing made before the three ghost counters (`kfin`, `nfin`, `cn`) were added; their `env` lines moved the later ids. The first reading gave `s077`, `s082`, `s083`, `s088`, `s098`, `s108`, `s113`, `s121`, `s146`, `s149`, `s188` and `s194` for the sites now numbered `s081`, `s086`, `s087`, `s092`, `s103`, `s113`, `s118`, `s126`, `s151`, `s154`, `s194` and `s201`. Each was named by its text too, and no site, prediction or setting changed.

## The runs

`results/runs.txt` (`./run.sh big`), one TLC worker, `-Xmx2g`, on the 4-core cloud box, shared with other runs. Every line *(checked)*; the times *(measured)*, wall-clock.

| cfg | Result | Distinct states | Depth | Time |
|---|---|---|---|---|
| `main` | pass | 102,203 | 35 | 7 s |
| `cut` | pass | 138,889 | 37 | 8 s |
| `long-main` | pass | 92,318 | 35 | 6 s |
| `long-cut` | pass | 120,086 | 38 | 7 s |
| `long` | pass | 482,395 | 38 | 25 s |
| `both` | pass | 549,330 | 37 | 25 s |
| `big-main` | pass | 731,430 | 44 | 30 s |
| `big` | pass | 3,498,373 | 44 | 160 s |
| `big-cut` | pass | 8,551,184 | 52 | 391 s |
| `asis-long` | `NoFreedTouch` violated, 18 states | 9,855 | | 3 s |
| `hold` | `NoFreedTouch` violated, 26 states | 73,621 | | 6 s |
| `ptrfirst` | `NoFreedTouch` violated, 18 states | 9,836 | | 2 s |

**The planted mistakes.** Each turned red the property the reading named, and only the reading's property was checked on each *(checked)*:

| cfg | Red | Trace |
|---|---|---|
| `plant-markafter` | `MainReadRight` | 9 states: the kernel saves place 1 and links it, writes word 1 before the mark; the main thread looks at the mark (still 0), copies the half-written place, looks again (still 0) and returns it |
| `plant-nolook` | `MainReadRight` | 9 states: the read looks at the mark (0), the kernel sets the mark and writes word 1, the read copies a torn place and returns it |
| `plant-freeearly` | `NoFreedTouch` | 10 states: an edit in window 1, a wake that frees window 1's saved bytes at its close; the main thread, which has not taken window 1, follows the mark to window 1's copy |
| `plant-bitafter` | `CutReadRight` | 11 states |
| `plant-cutnolook` | `CutReadRight` | 11 states |

**The reach checks** are each reached *(checked)*: `reach-closed` in 11 states, `reach-open` 10, `reach-torn` 9, `reach-two` 9, `reach-walk` 12, `reach-freed` 10, `reach-cutedit` 11, `reach-longfreed` 9, `reach-held` 18. The traces of every failing run are in `results/traces/`.

## The mutants

`./run.sh mutants`, on `main`, `cut`, `long-main`, `long-cut` and `long`, with the settings of the reading; about one hour *(measured)*. `results/mutants/mutants.md` gives every site and mutant, `mutants.json` every run with its TLC line, and `results/mutants-last-line.txt` the tool's last line:

`ok mutants RowMark: rules 99, made 109, equivalent 0, frame-dead 0, caught 109 of 109 (100.0 %), bar 85 %; flips and swaps 10 of 10 (100.0 %)`

- **The ablation.** 138 sites: 99 rules, each drop caught. By bound: 50 on `main`, 34 on `cut`, 10 on `long-main`, 5 on `long-cut`, none left for `long`. By property: `MemBound` 25, `MainReadRight` 14, `NoFreedTouch` 13, `CutReadRight` 9, `NoStuck` 8, `MainGoes` 8, `CutGoes` 8, `KernelGoes` 5, `CutWhole` 5, `TwoCopies` 3, `TypeOK` 1. The 15 caught only on a long-row bound are the long row's own steps (its first save, the new buffer and the pointer swap, the readers' pointer loads) and the fix's hold and pointer-first steps.
- **The flips.** 10 made, one for each comparison in a rule (the other two comparisons, `s087` and `s113`, are in sites whose drop is equivalent, so not rules). Each caught: the save's `mark[p] < wo` to `<=`, in short and long rows, by `MemBound` (a second save in one window); `Again`'s `>=` to `>` by `KernelGoes`; the wake's `ks >= wo - 1` to `>` by `NoStuck`; the read's `mark[p] <= tk` to `<` and `ent[ms].om <= tk` to `<` by `MainGoes` (a read with no way on); its `mark[p] > tk` to `>=` and `ent[ms].om > tk` to `>=` by `NoFreedTouch` (the walk back goes one copy too far, to a freed one); the cut reader's `ci < NP` to `<=` by `TypeOK` and `ci >= NP` to `>` by `CutGoes`.
- **Swaps**: none made; no update here has an ordered list.
- **Notes**: the tool printed none (`sites`: 0 notes).

**The 39 sites that are not rules, against the reading.**

- *Equivalent, as the reading said*: `s031`, `s087`, `s092`, `s103`, `s113` (same graph on all five bounds).
- *Survived, as the reading said*: `s013` (a short row is edited in place either way) and `s086` (a free in the middle of an edit adds steps but no state).
- *Ill-formed, 30*: the five `kp' = p` and `mp' = p` drops and 23 "where it is in its work" guards, as the reading said. Two more the reading did not name: `s065` (`W2`'s `kpc' = AfterEdit`) and `s159` (`MDone`'s `mpc' = "idle"`). Each leaves the thread's step where it was while its place goes back to 0, and the next look indexes place 0.
- *Survived, not said*: `s104`, `CClose`'s `cpc = "done"`. With it dropped a cut can close while its reader is part way through. In this model the close also sets the reader back to its start in the same step, so the reader just stops; it never reads the freed cut bytes, and no property asks that a cut's reader read every place. In a real build an early close would free bytes under a reader. This is a gap in the frame, not a pass of the design: the close must keep the reader's words, or `CutWhole` must say that every cut's reader reached the last place.
- *Unbounded, not said*: `s158`, `MDone`'s `mpc = "got"`. With it dropped the read's end can run with no read, and only the ghost count `nfin` notices, growing without end. No property says `nfin <= nread`; one in `TypeOK` would catch it.

The two gaps are stated, not closed: the reading is not made looser, and the score stands as the tool gave it.

## What the model found

**Finding 1: a cut reader can copy a long row's buffer after it is freed** (ROWSTORE part 2, "Saved bytes and the mark" and "Long rows", with part 3; `row-store.5`, the cut a snapshot or a picture reads, and `row-store.1`, a long row's bytes kept apart). Part 2 frees a window's saved bytes "once the kernel sees that window taken; by then the main thread no longer reads them". That is true of the main thread, which takes. But a long row's saved copy is its old buffer itself, and a cut reader may be in the middle of copying that buffer: it read the buffer's place before the edit, and nothing ties its pace to the main thread's takes. The trace (`asis-long`, 18 states, `results/traces/asis-long.txt`) *(checked)*:

1. A cut opens. The cut reader reads place 1 and comes to place 2, a long row. It looks at place 2's bit: clear.
2. The kernel's first edit of place 2 in window 1: buffer 2 becomes window 1's saved copy, the mark is set, the cut's copy is made and the bit is set.
3. The cut reader loads place 2's buffer pointer: still buffer 2.
4. The kernel writes the new buffer 4 and points place 2 at it. It wakes the main thread; the main thread takes window 1; the kernel sees the take and frees window 1's saved bytes, buffer 2 among them.
5. The cut reader's next load is from buffer 2, which is freed.

Its second look would then find the bit set and throw the copy away, but the load has happened. In code that is a read of freed memory. In Rust with no `unsafe` in the kernel the free could not be written that way at all: the buffer would need a count of its readers, or another way to learn that no reader holds it, which is the cost the mark was meant to avoid *(reasoned)*. A short row cannot meet this: its bytes live in its place, and a place is never freed while its region lives.

*The fix: two changes, each needed* (the `hold` and `ptrfirst` switches):

- **The cut holds the buffer each long row has when the cut opens.** That buffer is freed only once both its window has been seen taken and the cut has closed. It is at most one buffer a long row, so the cut still costs at most one copy of each place (part 3).
- **The cut reader loads a long row's buffer pointer before it first looks at the bit.** Then a clear bit at that look means no edit has begun since the cut opened, so the pointer named the buffer the cut holds.

With both, every bound holds, up to 8,551,184 states *(checked)*, and `reach-held` shows the hold at work: the reader copies a buffer that only the cut still keeps. The hold alone fails (`hold`, 26 states): the reader looks at the bit while it is clear, the kernel's first edit after the cut writes a new buffer, the reader then loads the pointer and gets that new buffer, which the cut does not hold; the next window's first edit makes it a saved copy, and its take frees it while the reader copies it. The pointer first alone fails as the design does (`ptrfirst`, 18 states): nothing holds the buffer the reader loaded.

What ROWSTORE would say: in part 2, after "A window's saved bytes are freed once the kernel sees that window taken", that a long row's buffer that was current when an open cut began is freed only after that cut closes too; in part 3, that for a long row the reader loads the row's buffer before it looks at the bit. Neither changes a rule's text: `row-store.5` is kept by them. A simpler fix, the cut copying every long row's bytes when it opens, would cost the whole region's long rows at each cut.

This gates no slice-2 code: HEAL's pick 8 cuts snapshots on the kernel thread, in bounded pieces a step, so no cut reader runs beside the kernel's edits in slice 2. It is the plan for the first thread other than the kernel's that reads a cut.

**What holds as ROWSTORE writes it** *(checked, on every bound)*. For short rows the mark, the two looks, the walk back, the wake rule and the free hold for the main thread and for the cut reader: every main read gives the value as of its last take, every cut read the value at the cut's position, and no read touches freed bytes. With long rows and no cut, the same holds. A read needs at most two saved copies of a place, one in the closed window and one in the open one, and `reach-walk` shows a read that needed the older of two. Memory stays within the closed window's and the open window's saved bytes, one copy a place each, and the cut's. The kernel never waits for a reader and a read never waits for the kernel: on every state of every bound, a thread in the middle of its work can take its next step. Each of the three planted mistakes is caught, and so are the cut's twins.

**Seen while building, not modelled: the memory orders the plan needs** *(reasoned)*. The model is sequentially consistent. With Rust's atomics the plan is a sequence lock, and it holds only with these orders (the same as a sequence lock's under the C++ model):

- The kernel writes the saved copy and the link before the mark, and stores the mark with `Release`. The mark must also be seen before any byte of the edit: a `Release` store does not hold later stores back, so the kernel needs a `Release` fence after the mark's store and before the byte stores.
- A reader loads the mark with `Acquire`, copies the bytes as relaxed atomic loads, then makes an `Acquire` fence, then loads the mark again. Without the fence the second look may be read before the copy and miss the edit.
- The cut's bit, the same way.

The plan's thread-sanitizer audit (BUILD 4.2) would see a missing fence only on a machine whose order is weak; a check on such orders, or a model of them, is owed with that first thread.

## What it leaves out

- **Memory order.** Every thread sees every store in one order (above, "the memory orders the plan needs").
- **One region and one kernel thread.** Adds and removes are not here: every place exists from the start and only its value changes. So the key index (its tables swapped and the old one freed after the next take), a place given to another key (`row-store.7`, slice 3) and a removed row are left out.
- **A picture installed** (part 3), whose old region is freed at the main thread's take: an open cut on the old region would meet finding 1's question too *(reasoned)*.
- **The notices and the read-again item** (part 5, `row-store.8`), and the judge's log-end versions, which no reader reads.
- **One cut and one reader.** `MaxCut` is 1, so a second cut after the first, and any number of readers sharing a cut, are not run. "A cut with one reader may skip saving the places that reader has passed" (part 3) is tuning, not modelled.
- **A place's facts** (its versions and lengths) ride with its bytes; the place's words here are the mark, the link, the buffer pointer and two words of bytes.
- **A long row split into parts** (open, NOTES 44): a long row is one buffer.
- **Sizes**: two places (three in `big-cut`), up to four edits and windows 1 to 4, two reads and one cut.
