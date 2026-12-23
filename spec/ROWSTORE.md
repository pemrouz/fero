# The row store on a server

This page settles on paper how a server's row store keeps its rows, before any of its code is written. It answers findings 3, 5 and 8 of the review of 2026-11-30, and finding 4's part about the store. Nothing here is built. Every part is *(reasoned)* unless it says a probe *(measured)* it, and every probe number is provisional (V5-41).

Words used here:

- A **place** is a row's fixed spot in the row store, and its **row number** is the place's index (`row-store.1`, SHAPES 10.1). It is not one of the 4,096 slots.
- A **region** is one group's share of a resource's row store (part 4).
- The **log end** is the state after every record the leader has judged, committed or not. The **applied** state is the state after every record committed and applied (`writer-judging.1`).
- The **judge's parts** of a record are what the judge keeps for its apply: the row's place, and where the record's key and value sit in its batch (`row-store.2`).
- A **take** is the main thread's call that hands it the kernel's notices (SHAPES 10.1, call 2). A **window** is the changes between two wakes (part 2).
- A **cut** is a reading of one group's rows exactly as they stood at one applied position of its log (part 3).

## 1. The log-end value

*(reasoned)* Rust's checks that read a value must read it at the log end: an op, `equals`, a field guard, the shape rule and a room write (`judged-writes.1`, `judged-writes.2`, `field-guards.1`, `shape-rule.1`, `room-write.1`). With Raft the log end runs about a commit ahead of the apply. Two `op.incr` on one row in one batch need the first one's result before the second is judged. `row-store.1` keeps a log-end version but only one value, and every probe committed at once, so the two never differed *(checked: the probes' code)*.

Two ways were weighed.

| | A pending overlay | Apply at judging, with undo |
|---|---|---|
| What a place holds | the row as applied | the row at the log end |
| The other state | a small table beside the store: each row with a judged record not yet applied, and its log-end value | a copy of the old bytes for every judged record not yet committed |
| A write to a row with nothing pending | reads the place, as the probe did | edits the place and copies its old bytes |
| Readers, cuts and the codec guard | read places as they are | must undo the judged tail to see the applied row |
| A lost leadership or a cut tail | drop the table; no row changes | roll the bytes back, newest first: a path that runs rarely |
| A leader and its followers at one applied index | hold the same bytes | hold different bytes until the tail commits |
| Its one gain | one state for every reader | nothing is left to write at the apply. With Raft the apply comes a commit after judging, when the place may have left the cache; applying at judging saves that miss |

**The pick is the overlay.** The store holds rows only as applied. That is `fold-all.2`'s rule, which already names a log-end overlay as state it touches. This part says what the overlay holds.

- A place keeps its version as applied and its version at the log end, as the probe's did *(measured: way 2 of probes/p4-perf/rust)*. The two differ only while a judged record of the row waits for its apply. So a write to a row with nothing pending never looks in the overlay.
- The overlay holds each row with a judged record not yet applied: its log-end version, whether it is there at the log end, and a way to its log-end value. That is the newest such record's bytes in its batch for a whole-row write, "absent" after a remove, or, after a field write or an op, the row's bytes at the log end, made the first time a later check needs them and then edited in place.
- A new key whose add is judged but not applied has no place yet. The judge finds it in the overlay by its key. When its first record is applied it gets a place, and the place takes the overlay's log-end version.
- The apply drops a row from the overlay when it applies the row's newest judged record.
- In slice 1 the only check is the version guard, which reads the place's log-end version. So the overlay holds only keys with no place yet, and the hot path is the probe's. From slice 4 every judged write enters its row, so the value checks can read the log-end value.

*Amended at A2 (2026-12-22; spec/SURFACE.md 5.6, "As built at A2"):* the value checks read the log-end value by SR2b's walk, not by this overlay: a judged write enters its row's kept value only when a later check reads the row (`Ends::fold`, the kernel page 2.5), not at its judging. Timed both ways on the one-writer frames A2's frame wrote before its runs, the overlay, entering every judged write at its judging, read slower than the walk on every frame on this box *(measured, provisional)*. So the walk is built, and the overlay stays behind the kernel's feature `overlay`, off in every build that ships, for the laptop's reading at A17. The rest of this part, a place's two versions and a new key with no place yet, is as built since slice 1.

**What it costs.** Memory for the judged tail only: at 3.5 million records a second and a commit of 1 ms, about 3,500 rows *(arithmetic)*. From slice 4, one insert and one removal in a small table that stays in the cache, per judged write. And, against undo, a second touch of the place at the apply, a commit later. The probes never paid it, since they committed at once. Slice 1b's run with real commits measures it. If it costs much, the first thing to try is to warm a committed batch's places before its apply, as the probe's way 5d warms a step's.

**A new leader** builds its log-end state again from its rows as applied and its log past them before it judges a write (`writer-judging.5`). Here that means: it reads each entry past its applied index from the log's bytes, as a follower parses them, into the overlay and the places' log-end versions. No check runs. The tail is short: what was in flight at the old leader.

## 2. Who owns the store, and how the main thread reads it

**In slice 1b this part has no subject** (spec/SHELL.md 2.8, pick 6; 7.4). The main thread does not read the store from its own thread: each read and each take is a kernel input, posted to the kernel thread and served there between two steps, as in slice 1a. So in slice 1 no memory of the store is shared across threads, and nothing in this part is built: no atomic words, marks or second looks. This part stays the plan for the first thread other than the kernel's that reads the store. *Pending:* slices.json still lists the mark model below ("How it is checked") for slice 1, before slice 1b's threads. Whether it moves to the slice whose threads first read the store is the owner's, [card 0017](cards/0017-addon-unsafe.md)'s question 4, due before the shell's step H6. Until it is answered, slices.json stays as it is.

*(reasoned)* **One writer.** A region has one owner: the kernel thread that owns its group (BUILD 4.2). Only that thread writes the region's places, key index, long rows, overlay, notices and saved bytes. The main thread and the readers of a cut (part 3) only read. A take writes only the main thread's own counters, and the listen call (call 7) one flag. All the memory they share is atomic words, so there is no lock, and no `unsafe` in the kernel. The probes held the store behind a read-write lock: the apply took it for eight records at a time, and reads and the take queued behind it *(checked: perf/kernel-vs-best/best/src/engine.rs, `Shared`)*. BUILD 4.2 asks for no lock on the hot path.

**Windows.** The kernel puts each apply's notices in an open window. When it wakes the main thread, it closes the open window and opens the next. It wakes only once the main thread has taken since the last wake (`main-wake.1`), so at most one closed window waits to be taken. A take takes every closed window. The main thread's reads are then as of the end of the last window it took, which is what its listeners were told (`row-store.3`).

**Saved bytes and the mark.** Each place has a mark: the newest window in which the kernel edited it. Window numbers are 64 bits, so they never wrap. Before the kernel first edits a place in the open window, it copies the place's facts and bytes into that window's saved bytes, links the copy to the place's older saved copy, if there is one, and only then sets the mark. Later edits in the same window copy nothing. The judge's write of a place's log-end version is not such an edit, since no reader reads it. This is the probe's shadow, whose copies are inside the stacked form's rate *(measured, provisional: 3,472,891 records a second at a million rows, with the shadow on)*. The mark in place of the lock is new.

**A read by the main thread**, of one place, as of its last take:

1. Look at the mark. If it names a window not yet taken, follow the saved copies back to the oldest one made since the last take, and read that.
2. Otherwise copy the place, then look at the mark again. If it changed, the kernel began an edit during the copy, so read the copy it saved first, as in step 1.

So a read never waits for the kernel, and the kernel never waits for a read. A read may need at most two saved copies of a place: one in the closed window and one in the open one. A window's saved bytes are freed once the kernel sees that window taken; by then the main thread no longer reads them. *Since the mark model ran* (models/rowstore-mark, its finding 1): a long row's buffer that was current when an open cut began is freed only once both its window has been seen taken and that cut has closed. A long row's saved copy is its old buffer itself, and a cut reader keeps no pace with the main thread's takes, so without this it can be in the middle of copying a buffer that a take has freed. It is at most one buffer a long row, so a cut still costs at most one copy of each place (part 3) *(checked: models/rowstore-mark; with this and part 3's pointer-first look every bound holds, up to 8,551,184 states; this alone fails `NoFreedTouch` in 26 states, and the design as first written in 18)*.

**The memory orders** *(reasoned: models/rowstore-mark, which is sequentially consistent, names them; not modelled)*. With Rust's atomics the plan is a sequence lock, and it holds only with these orders, a sequence lock's under the C++ model:
- The kernel writes the saved copy and the link before the mark, and stores the mark with `Release`. The mark must also be seen before any byte of the edit, and a `Release` store does not hold later stores back, so the kernel makes a `Release` fence after the mark's store and before the byte stores.
- A reader loads the mark with `Acquire`, copies the bytes as relaxed atomic loads, then makes an `Acquire` fence, then loads the mark again. Without the fence the second look may be read before the copy and miss the edit.
- A cut's bit, the same way.

The thread-sanitizer audit (below) would see a missing fence only on a machine whose order is weak, so a check of these orders, or a model of them, is owed with the first thread other than the kernel's that reads the store.

**Bounded chunks.** A read call fills the caller's buffer and no more (call 6). A full pass, such as `data`'s `each` or a listener's first state, is many calls, each going on from a place, with no take between them, so the pass is as of one take. Nothing holds the store. A slow reader costs only memory: the saved bytes of windows it has not taken, at most one copy a place each, and the notices, which part 5 bounds.

**The key index** is one per region, in many small tables chosen by the key's hash, as `data-store.1` does for a client, so none grows in one long step (NOTES 44). The kernel adds a key with one atomic write. A table that grows is built beside the old one and swapped in, and the old one is freed after the next take. A removed row keeps its key and place until part 6's rule frees them, so a read as of an older take still finds it.

**Long rows.** A row kept apart from its place is never edited where a reader may be reading. Its first edit in a window writes it to a new buffer, and the old buffer becomes the saved copy. So a long row edited in every window is copied every window; how a long row is split so that an edit copies only the part it touches is open (NOTES 44, slice 1).

**How it is checked.** The simulator runs the main thread as a step, so it cannot see these races. So:

- a model of the mark at the grain of single loads and stores, with the kernel, the main thread and one cut reader, and three planted mistakes: the mark set after the edit; a read without its second look; a window's saved bytes freed before its take. *Run in slice 2* (models/rowstore-mark; spec/HEAL.md 5.2 item 6): each mistake, and the cut's twins of the first two, turns its property red; the mutant tool caught 109 of 109 (100 %, bar 85 %); and the model found the long row's case that the hold above and part 3's pointer-first look close *(checked)*;
- the probe's threaded audit, nightly under the thread sanitizer (BUILD 4.2);
- a slice 1b pin, recorded until P7 sets PERF-08's split: the kernel step's time at the 99th percentile while the main thread reads every row in chunks, and while a cut is open; and a counted pin: the kernel thread takes no lock and never waits for a reader.

## 3. A cut at one log position

*(reasoned)* A cut gives one group's rows exactly as they stood at an applied position A. A picture for a subscriber is one (`subscribe.3`: the rows and the position they are good at). So is a local snapshot (`raft-snapshot.1`, `raft-snapshot.2`, `row-store.5`). The rows are edited in place while the cut is read, so a cut saves bytes the same way the main thread's windows do:

- The kernel opens a cut between two steps, when every committed record up to A is applied and none after it. The cut has its own mark, one bit a place, and its own saved bytes.
- While the cut is open, before the kernel first edits a place after A, it copies the place into the cut's saved bytes and then sets the place's bit.
- A reader goes through the region's places in order, in chunks, at its own pace. It reads a place whose bit is set from the saved copy. It copies any other place and looks at its bit again, as in part 2. *Since the mark model ran:* for a long row it loads the row's buffer pointer before its first look at the bit, so a clear bit at that look means no edit has begun since the cut opened, and the pointer names the buffer the cut holds (part 2) *(checked: models/rowstore-mark; with this and part 2's hold every bound holds, up to 8,551,184 states; this alone fails `NoFreedTouch` in 18 states, as the design as first written does)*.
- The group's own kernel thread reads a cut for a local snapshot, in bounded pieces a step, and hands the pieces to `io`'s snapshot thread to write (spec/HEAL.md pick 8, since its G0: in slice 2 no thread but the kernel's reads the row store, so the journal thread does not). A picture is read on the kernel thread too, in slices 1 and 2: Node walks it across steps from a held place (client/DESIGN.md 2.10, "A picture across steps"). A link's thread reading a cut for a picture is the plan for the first thread other than the kernel's that reads the store (part 2), built in neither slice; this bullet said it did until G0's review. Any number of readers share one cut, and one cut at a time is open in a region. A picture asked for while a cut is open joins it if A is at or past the position it asked from (`subscribe.2`), and then takes the records after A, which the log keeps while the cut is open. Otherwise it waits for the next cut.
- The cut closes when its last reader is done, and its saved bytes go, with the long rows' buffers it held whose windows have been seen taken (part 2). They hold at most one copy of each place, so a cut costs at most the region's size, and in practice the rows written while it is open. A cut with one reader may skip saving the places that reader has passed: that is tuning.
- The judging state a snapshot holds beside the rows (`judging-state.1`) is cut at the same step. Its bytes are SHAPES 9 field 8, drawn as slice 2's draft (spec/HEAL.md 3.5).

**Installing a picture or a snapshot** (`raft-snapshot.10`, SHAPES 10.3 kind 4) builds a new region beside the old one and swaps it in between two steps. The old region stays readable, as of the main thread's last take, until the main thread takes the "picture installed" item. Then it is freed. The new region's rows have new row numbers, so `data` drops what it was told of the old ones (NOTES 41).

## 4. The layout for slice 1's two groups

*(reasoned)* One resource has one row store behind one backing (`whole-hold.1`), split into one region per group. Slice 1 founds a resource with two groups on three servers, and every server is a copy of both (NOTES 51), so each server's store has two regions.

- **A region** holds its places in chunks of a fixed number of places, its key index, its long rows, its overlay, its windows' notices and saved bytes, and its open cut, if any.
- **A place is 128 bytes**, two cache lines, as in the probe *(measured there: 1.80 times the rate at a million rows)*. Its facts fill the first five words: the two versions, the mark and where its saved copy is, where a long row's bytes are, and the lengths and flags. So 88 bytes of key and value fit in the place, where the probe kept 87.
- **A row number** is a place's index in the resource's list of chunks: the chunk's number times the chunk's size, plus the place's index in the chunk. A region takes a whole chunk when it needs places, and the chunk stays its own until the region goes. So numbers stay small and dense across the resource. A region grows by a chunk and never copies its places, which ends the probe's growth by copying every place (NOTES 44). The shell keeps a spare chunk ready, so the kernel allocates nothing when it takes one.
- **In slice 1 one kernel thread owns both groups**, so one thread writes both regions. A wake closes both regions' open windows, and one take takes both. *Changed by the shell's page at its step HT* (spec/SHELL.md 2.15 items 1 to 3; V5-67): each group gets a kernel thread of its own, so each region has one writer, its thread. Each region has its own list of chunks, from chunk 0, and its own key index over its own place numbers, up to 2^31 − 2 as the one list holds now: no chunk is shared, so no atomic step on a shared list is needed. The row number the line carries is the region's place number p made into 2p + g, g its group: unique across the resource, its group its lowest bit (SHAPES 10.1). A take gathers each woken thread's window whole, and the line's hub merges what the threads gave in pick 16's order, a resource's two groups' notices side by side, so a take still reads as one. Under the test setting `one`, one thread writes both regions over the one list, as before. A read by key finds its region from the key's slot (`record-key.1`) and the slot table, then looks in that region's index.
- **Why one region per group.** A cut is per group, at one position of that group's log. One region has one writer, so groups can later sit on different kernel threads. A picture installed or a slot moved touches one region. And `row-store.6`'s per-slot lists, in slice 3, live inside one region. When one resource's groups sit on several kernel threads (slice 3, NOTES 47), each region keeps its one writer, a chunk is taken by one atomic step on the end of the list, and a take takes every thread's closed windows. *Since the shell's step HT* the groups sit on several kernel threads from slice 1b, each region with a list of its own (above), so the atomic step is not needed.

## 5. A kernel that runs ahead of a stalled main thread

*(reasoned)* Plain writes go on through a main-thread stall (`error-shape.4`, slice 2). Behind a stall the kernel cannot close its open window (part 2), so the window grows. Its saved bytes are bounded, at most one copy a place, but its notices are one a record and have no bound. The probes' kernel waited instead, once JavaScript was 16 batches behind *(checked: perf/kernel-vs-best/best/src/engine.rs, `IN_FLIGHT`)*.

**The rule** (`row-store.8`, slice 2). When a region's open window holds more than a set number of bytes of notices, the kernel drops them and writes no more notices for that window. The window's take then gives one **read-again** item in their place: each place the window changed, once, with the version and the bytes `data` was last told. These come from the window's saved bytes, which list exactly those places.

**What the main thread does.** `data` reads each named row again, as of this take (call 6), and tells its listeners one change per row: added, removed or changed, with the bytes before. `data` already merges two changes to one row in one take (SHAPES 10.6), so a listener sees what one long take would have shown it. The next window has its notices again. Each read-again is counted on a health row, so an operator sees a main thread too slow for the write rate; it is what `watchdog.1` reads as "its notices too far behind". Committed batches for a log reader in the process (SHAPES 10.3 kind 1) have the same bound: past it the reader is paused and goes on from its cursor, as `subscribe.34` says for a reader on a link. Asks are never dropped: `busy` bounds them (`error-shape.4`), and from slice 4 the hold's clock (`app-judging.2`).

**The bound behind a stall** is then: the notices of one closed window and at most the set size in the open one, at most two saved copies a place, an open cut's copies, and the overlay's judged tail. Each is bounded by the region's size or by the set size, never by how long the stall lasts. The set size is a dial, per region: past it, taking the notices would cost more than reading the changed rows again. Its first value comes from slice 1b's runs.

**When it goes on.** With `error-shape.4` and the watchdog in slice 2, when plain writes must go on through a stall. Until then slice 1b's kernel waits, as the probe's did, while a region's untaken notices pass the set size. That is a stand-in, under the question of NOTES slices item 2. *Changed by the shell's page* (spec/SHELL.md 2.1, 2.8, 7.3 item 5): the wait is no block. While a region's untaken notices pass the set size, the kernel thread holds that group's applies, so Raft goes on appending, voting and committing, and pauses its ask inbox. It goes on with line calls, so the main thread's takes end the wait, and with the returns, member frames and ticks. If the committed entries held above the applied index pass Raft's memory cap, it pauses member frames too, and the copy drops behind like a slow member. The wait is recorded as a pause, with its start, length and cause, and is counted as a stand-in at the slice's end. *Since V5-61 (2026-12-20, card 0019 question 3):* it is the one allowed stand-in until `row-store.8` goes on in slice 2, kept as a line of this page and of spec/SHELL.md 2.8, and it is no ledger record: no id is added and no budget moves.

## 6. A cut tail, a lost leadership, and places

*(reasoned)* Only a leader judges, and a leader never cuts its own log (`raft-log.1`). A copy cuts its tail only as a follower (`raft-log.6`), and only past its commit index. So:

| | A lost leadership | A cut tail |
|---|---|---|
| Log-end versions | each place the judged tail names goes back to its version as applied | nothing: a follower keeps none apart |
| Values | the overlay is dropped; values as applied do not change | nothing: the records cut were never applied |
| Places | nothing: a place is given when a record is applied, never when it is judged | nothing |
| The judge's parts and spans | dropped | none are held |
| Holds (slice 4) | dropped; their asks are answered as `writer-judging.3` says, and the main thread's late results are dropped (`watchdog.4`) | none are held |

The ledger holds the first column as `writer-judging.5`: a new leader builds its log-end state again from its rows as applied and its log past them, so nothing it judged in an earlier term is kept. A copy may drop that state when it loses its leadership, or when it gains one; the model checks the result, not the moment.

- **Which bytes an apply reads** (`row-store.2`, `row-store.9`). A leader applies a committed entry from its judge's parts only if it appended that entry in its current term. Every other apply reads the log's own bytes: a follower's, and a new leader's apply of earlier terms' entries, since the parts went with the old leadership. An entry the old leader judged may still commit under the new one. Every copy then applies it from the log's bytes.
- **Places** (`row-store.7`, slice 3). A place never moves, and is never given to another key, while a record judged against it waits to be applied. The probe page names this condition (its "slot", our place, must not move or be reused between judging and applying). `row-store.2`'s "only between steps" was right only while the commit was instant. In slice 1 no place is given to another key at all: a removed row keeps its place and key, and only its own key comes back to it. Once places are freed, a removed row's place goes to another key only when nothing judged against it waits to be applied, the main thread has taken the window that told `data` of the remove, and no cut opened before the remove is still being read. A row changes place only by a remove and an add: a slot move, a picture installed, a restart.
- **How it is checked**, in slice 1's lockstep model of the leader's path. The commit lags by several steps; a leader change falls inside a judged tail; a former leader cuts its tail. A monitor checks that every copy's rows, as key, version and bytes, are equal at each applied index; it can compare directly, since every store holds only applied rows. The model must catch these planted mistakes: the judge reads a row's version or value as applied, not at the log end (in slice 1 the version guard reads the version); a new leader judges before it has folded its earlier terms' tail; an earlier term's entry is applied from parts kept across a lost leadership; a place is given to another key while a judged record names it.

## 7. The text key outward

*(reasoned)* `data` keys a server's rows by row number inside its own tables (`data-backing.2`), and gives out only the text key (`data-backing.5`). A row number differs from server to server: a region takes its chunks when it needs them, the two groups' records reach each server in its own order, and a restart or a picture installed numbers rows anew. So nothing a row number decides may leave `data`:

- every order and every tie-break uses the text key, compared in UTF-16 code units (`data-merge-contract.1`), also where Rust compares the key's bytes, whose order differs for some characters;
- every page cursor names a text key (`scan.3`, `data-operators.4`);
- every key given out is the text key: a diff entry, a commit's `recs()`, a handler's lens, a picture, a snapshot, an answer. A row number never leaves the process, but in the recorder's tape (SHAPES 10.1), and never reaches user code;
- an output with no order stays marked as depending on arrival (`data-merge-contract.7`).

**The check.** In slice 1, two servers of one seed, whose groups' records reach them in different orders, give byte-equal output from every surface slice 1 has; outputs with no order are compared as sets of text key and bytes. A planted mistake that breaks one tie, or gives out one key, by row number is caught. `data` 5's own suite runs each operator over a backing that numbers the same rows in two orders; from slice 5 that covers every ordered view and page. And a type check: `data`'s row-number type appears in no public type of `data` or fero.

## What stays open

- The dials, set from slice 1b's runs: the notices' set size and the chunk's size.
- Long rows: an edit that copies only the part it touches (NOTES 44, slice 1).
- One resource's groups on several kernel threads (slice 3, NOTES 47).
- The judging state at a cut (`judging-state.1`, slice 2).
- The mark model's slice: slice 2, with the first thread other than the kernel's that reads the store (card 0017, question 4; V5-58, 2026-12-17). It has run (models/rowstore-mark): the plan holds with part 2's hold and part 3's pointer-first look; the memory orders in part 2 are still reasoned, owed a check with that first thread; and two gaps in the model's own frame (a cut closed while its reader is part way, a read's end with no read) are stated in its README, not closed.
