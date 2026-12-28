# The row store on a server

How a server's row store keeps its rows, and why. The code is in `crates/kernel`, and [its page](../crates/kernel/DESIGN.md) 2.2 to 2.6 says how each piece is laid out. A part with no code yet is marked **not built**. A claim is *(reasoned)* unless it is marked; probe numbers are provisional (V5-41). The page as it was before the code: `git show 06104b4d:spec/ROWSTORE.md`.

Words used here:

- A **place** is a row's fixed spot in the row store, and its **row number** names the place (`row-store.1`, SHAPES 10.1). It is not one of the 4,096 slots.
- A **region** is one group's share of a resource's row store (part 4). One kernel thread owns a group, so one thread writes a region.
- The **log end** is the state after every record the leader has judged, committed or not. The **applied** state is the state after every record committed and applied (`writer-judging.1`).
- The **judge's parts** of a record are what the judge keeps for its apply: the row's place, and where the record's key and value sit in its batch (`row-store.2`).
- A **take** is the main thread's call that hands it the kernel's notices (SHAPES 10.1, call 2). A **window** is the changes between two takes (part 2).
- A **cut** is a reading of one group's rows exactly as they stood at one applied position of its log (part 3).

## 1. The log-end value

A check that reads a value must read it at the log end: an op, `equals`, a field guard, the shape rules and a room write (`judged-writes.1`, `judged-writes.2`, `field-guards.1`, `shape-rule.1`, `shape-rule.2`, `room-write.1`). With Raft the log end runs about a commit ahead of the apply. Two `op.incr` on one row in one batch need the first one's result before the second is judged.

**The store holds rows only as applied** (`fold-all.2`). Applying at judging, with undo, was turned down: readers, cuts and the codec guard would have to undo the judged tail to see the applied row, a lost leadership would roll bytes back, and a leader and its followers would hold different bytes at one applied index.

So the log end is kept beside the rows:

- **A place** keeps its version as applied and its version at the log end. The two differ only while a judged record of the row waits for its apply, so a write to a row with nothing pending looks nowhere else.
- **The overlay** holds each key whose add is judged and not applied, since it has no place yet: its key, its log-end version and whether it is there. Its first record applied gives it a place, and the place takes those facts.
- **A value at the log end** is not kept. A check that needs one folds the key's records in the tail over the applied row, once, when it reads (kernel DESIGN 2.5, "The log-end read"). Entering every judged write in its row's kept value at its judging timed slower on every frame *(measured)*; it stays behind the feature `overlay`, for timing only.

**A new leader** builds its log-end state again from its rows as applied and its log past them before it judges a write (`writer-judging.5`): it reads each entry past its applied index from the log's bytes, as a follower parses them. No check runs. The tail is short: what was in flight at the old leader.

## 2. Who owns the store, and how it is read between takes

**One writer, one reader.** A region has one owner, the kernel thread that owns its group. Today that thread is also the only one that reads it: each read and each take of the main thread is a kernel input, served between two steps (SHELL 2.8). So no memory of the store is shared across threads, and there is no lock.

**Reads as of the last take** (`row-store.3`). The main thread's reads must agree with what its listeners were last told. Each place has a mark: the newest window in which the kernel edited it. Before the kernel first edits a place in the open window, it copies the place's applied facts and bytes aside, then sets the mark. Later edits in the same window copy nothing. A read whose place has the open window's mark reads the copy. The judge's write of a log-end version is no such edit. A take closes the window, and its copies are freed once the main thread has its items, below.

**A full pass**, such as `data`'s `each` or a listener's first state, is many calls, each filling the caller's buffer and going on from a place, with no take between them. So it is as of one take, and holds nothing.

**The key index** is 64 small tables a region, picked by the key's hash, so none grows in one long step.

**Long rows.** A row that does not fit its place has a buffer of its own, edited in place.

### A take made ahead

With several kernel threads, each thread makes its take when it passes on the main thread's wake, and the hub hands it on with no wait for the thread ([SHELL](SHELL.md) 2.15). The main thread may read in between, so the closed window waits until the hub tells the thread that its take is taken (a hand-off, kind 23 form 25):

- **Two windows.** A thread takes again only after form 25, so at most one closed window waits, and a place has at most two saved copies: the closed window's and the open one's.
- **A read** whose place has the closed window's mark reads that window's copy, or no row for a place made there. One with the open window's mark reads the open window's copy, unless the closed window edited or made the place too: then it reads as the closed window would. The open window's first edit of such a place notes the closed window's copy, so no read walks.
- **Form 25** frees the closed window's copies, and the count of rows moves on to its take.
- **A listener that comes** while a lean take waits for form 25 (call 7, after the thread made the take but before the main thread has its items) frees them at once, as form 25 would, so the reads that build the listener's first state are as of that take. The main thread passes that take over, since it tells `data` nothing ([server](../server/DESIGN.md), "Telling `data`"), and the take that turns listening on reads again only its own window's rows. Read as of the take before, the first state would miss the lean take's rows for good. Until the take's items come, forms 1 to 4 may show a row ahead of them; only the backing reads them, for `data`, which is told nothing of that take.
- **Under `one`** the take is the main thread's own call, so its window's copies go in the same step.

### Another thread that reads the store: not built

This is the plan for the first thread other than the kernel's that reads the store. Its marks and orders are modelled in [models/rowstore-mark](../models/rowstore-mark/README.md) *(checked)*. All shared memory is atomic words, so there is no lock and no `unsafe` in the kernel.

- **Two windows**, as a take made ahead keeps them (above).
- **A read** looks at the mark. If it names a window not yet taken, it reads as a take made ahead does. Otherwise it copies the place and looks at the mark again: if it changed, the kernel began an edit during the copy, so the read takes the saved copy. No read waits for the kernel, and the kernel waits for no read.
- **The memory orders** are a sequence lock's. The kernel writes the copy and its link, stores the mark with `Release`, then makes a `Release` fence before the bytes of the edit. A reader loads the mark with `Acquire`, copies the bytes as relaxed loads, makes an `Acquire` fence, then loads the mark again. A cut's bit goes the same way. The model is sequentially consistent, so a check of these orders is owed with that thread.
- **Long rows** are never edited where a reader may be reading: the first edit in a window writes a new buffer, and the old one becomes the saved copy. A buffer that was current when an open cut began is freed only once its window has been seen taken and that cut has closed.
- **The index** grows by a table built beside the old one and swapped in; the old one is freed after the next take.
- **Also owed with it**: the probe's threaded audit, nightly under the thread sanitizer (BUILD 4.2), and pins on the kernel's step while the main thread reads every row and while a cut is open.

## 3. A cut at one log position

A cut gives one group's rows exactly as they stood at an applied position A. A local snapshot is one (`raft-snapshot.1`, `raft-snapshot.2`, `row-store.5`; [HEAL](HEAL.md), `snap.rs`). So is a picture for a subscriber (`subscribe.3`; client DESIGN 2.10, "A picture across steps"). The group's kernel thread reads both, a bounded piece a step, while it goes on applying:

- The cut opens between two steps, when every committed record up to A is applied and none after it.
- While it is open, before the kernel first edits a place after A that the cut has not passed, it copies the place aside and notes it.
- The cut reads a noted place from its copy, and any other from the store.
- It closes when its last reader is done, and its copies go. A cut costs at most one copy a place, and in practice the rows written while it is open.
- The judging state a snapshot holds beside the rows (`judging-state.1`) is cut at the same step.

**A cut read by another thread: not built.** Then a cut has one bit a place, set after the copy and looked at twice, as part 2's mark. For a long row the reader loads the buffer's pointer before its first look, so a clear bit means the pointer names the buffer the cut holds *(checked: models/rowstore-mark)*. Any number of readers share one cut, and one is open in a region at a time.

**Installing a picture or a snapshot** (`raft-snapshot.10`, SHAPES 10.3 kind 4; the kernel's half is built, HEAL 2.10) builds a new region beside the old one and swaps it in between two steps. The old region stays readable, as of the main thread's last take, until the main thread takes the "picture installed" item. The new region's rows have new row numbers, so `data` drops what it was told of the old ones (NOTES 41).

## 4. The layout

One resource has one row store behind one backing (`whole-hold.1`), split into one region a group. In slice 1 every server is a copy of both groups (NOTES 51), so each store has two regions.

- **A region** holds its places, its key index, its long rows, its overlay, its window's notices and saved copies, and its open cut, if any.
- **A place is 128 bytes**, two cache lines *(measured in the probe: 1.80 times the rate at a million rows)*. Five words are facts, and 88 bytes of key and value fit beside them.
- **Places come in chunks** of 1,024. A region takes a whole chunk when it needs places and never copies one to grow. Each region has a list of chunks of its own, so no step on a shared list is needed.
- **A row number** is the region's place number p made into 2p + g, g its group (SHELL 2.15): unique across the resource, small and dense, its group its lowest bit (SHAPES 10.1). A read by key finds its region from the key's slot (`record-key.1`) and the slot table, then looks in that region's index. Under the test setting `one`, one thread writes both regions over one list of chunks.
- **Why one region per group.** A cut is per group, at one position of that group's log. A region has one writer, so groups sit on different kernel threads. A picture installed or a slot moved touches one region. `row-store.6`'s lists of a slot's rows, in slice 3, live inside one.

## 5. A kernel that runs ahead of a stalled main thread: not built

Plain writes go on through a main-thread stall (`error-shape.4`, slice 2). Behind a stall the window grows. Its saved copies are bounded, at most one a place, but its notices are one a record and have no bound. Today nothing bounds them (SHELL 2.8).

**The rule** (`row-store.8`, slice 2; [HEAL](HEAL.md) 2.16). When a region's open window holds more than a set number of bytes of notices, the kernel drops them and writes no more notices for that window. The window's take then gives one **read-again** item in their place: each place the window changed, once, with the version and the bytes `data` was last told. These come from the window's saved copies, which list exactly those places. The kernel gives this item already when a listener comes back (`window.rs`, "Read again").

**What the main thread does.** `data` reads each named row again, as of this take (call 6), and tells its listeners one change per row: added, removed or changed, with the bytes before. It already merges two changes to one row in one take (SHAPES 10.6), so a listener sees what one long take would have shown it. The next window has its notices again. Each read-again is counted on a health row; it is what `watchdog.1` reads as "its notices too far behind".

**Other queues behind a stall.** A log reader in the process (SHAPES 10.3 kind 1) has the same bound: past it the reader is paused and goes on from its cursor, as `subscribe.34` says for a reader on a link. Asks are never dropped: `busy` bounds them (`error-shape.4`), and from slice 4 the hold's clock (`app-judging.2`).

**The dial.** The set size is per region: past it, taking the notices would cost more than reading the changed rows again. Then what waits behind a stall is bounded by the region's size or by the set size, never by how long the stall lasts.

## 6. A cut tail, a lost leadership, and places

Only a leader judges, and a leader never cuts its own log (`raft-log.1`). A copy cuts its tail only as a follower (`raft-log.6`), and only past its commit index. So:

| | A lost leadership | A cut tail |
|---|---|---|
| Log-end versions | each place the judged tail names goes back to its version as applied | nothing: a follower keeps none apart |
| Values | the overlay is dropped; values as applied do not change | nothing: the records cut were never applied |
| Places | nothing: a place is given when a record is applied, never when it is judged | nothing |
| The judge's parts | dropped | none are held |
| Holds (slice 4) | dropped; their asks are answered as `writer-judging.3` says, and the main thread's late results are dropped (`watchdog.4`) | none are held |

- **Which bytes an apply reads** (`row-store.2`, `row-store.9`). A leader applies a committed entry from its judge's parts only if it appended that entry in its current term. Every other apply reads the log's own bytes: a follower's, and a new leader's apply of earlier terms' entries, since the parts went with the old leadership. An entry the old leader judged may still commit under the new one.
- **Places.** A place never moves. Today it belongs to one key for good: a removed row keeps its place and its key. **Not built** (`row-store.7`, slice 3): its place goes to another key once nothing judged against it waits to be applied, the main thread has taken the window that told `data` of the remove, and no cut opened before the remove is still being read. A row changes place only by a remove and an add: a slot move, a picture installed, a restart.
- **How it is checked.** Seeded runs hold the kernel to a plain model step by step, with the commit lagging, leader changes inside a judged tail, cut tails and restarts, and compare every copy's rows after each apply (kernel DESIGN 5.3).

## 7. The text key outward

`data` keys a server's rows by row number inside its own tables (`data-backing.2`), and gives out only the text key (`data-backing.5`). A row number differs from server to server: the groups' records reach each server in its own order, and a restart or a picture installed numbers rows anew. So nothing a row number decides may leave `data`:

- every order and every tie-break uses the text key, compared in UTF-16 code units (`data-merge-contract.1`), also where Rust compares the key's bytes, whose order differs for some characters;
- every page cursor names a text key (`scan.3`, `data-operators.4`);
- every key given out is the text key: a diff entry, a commit's `recs()`, a handler's lens, a picture, a snapshot, an answer. A row number never leaves the process, but in the recorder's tape (SHAPES 10.1), and never reaches user code;
- an output with no order stays marked as depending on arrival (`data-merge-contract.7`).

**The check.** Two servers of one seed, whose groups' records reach them in different orders, give byte-equal output from every view the test world builds, those with no order too, since `data` gives every output over a backing one order (world/outputs.ts). `data` 5's own suite runs each operator over a backing that numbers the same rows in two orders. `data`'s row-number type stands only in the types a backing is written with (`RowRead`, `RowBacking`, `Teller`), so app code meets none.

## What stays open

- An edit of a long row that copies only the part it touches (NOTES 44).
- The dial of part 5, and the chunk's size (kernel DESIGN 7.2).
- The memory orders of part 2, checked with the first other thread that reads the store.
