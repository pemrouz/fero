# Question 19. Slice 1's end: names, rule texts, what stays, bars not met, two promises

**Answered 2026-12-20 (see the end); open from 2026-12-19; one row answered first (V5-60).** Five questions, yours under V5-40: words users meet (question 1), the text of rules (question 2), what may stay past slice 1 (question 3), bars not met (question 4) and two promises (question 5). The speed bars judged on the laptop (PK1 to PK6, TEST-01, RT1, CP1's batch half and the others) are not here: they follow as a card of their own when the laptop's sheet is in. The points come from the owner points of [spec/SHELL.md](../SHELL.md) 7.3 and its section 6, [crates/kernel/DESIGN.md](../../crates/kernel/DESIGN.md) 7.3, [client/DESIGN.md](../../client/DESIGN.md) 7.3, [server/DESIGN.md](../../server/DESIGN.md) 7.3, [spec/RECORDER.md](../RECORDER.md) 7.3, [spec/NOTES.md](../NOTES.md) and STATUS's "Next" item 4 and "Open bugs". [Card 0018](0018-slice1b-four.md) held four other points of slice 1, answered as V5-59.

1. **Words users meet.** Eight small names and shapes, none fixed yet.
2. **The text of rules.** Six rules whose words and the built code differ a little. May the words follow the code?
3. **What stays past slice 1.** Three stand-ins (a stand-in is code that does less than its rule, kept until a later slice). May they stay?
4. **Bars not met.** Two bars the build reads below their number.
5. **Two promises.** The order of answers to one session, and how many calls may run at once.

When it is due, and what waits:
- Question 1 is due before SHAPES (the page that fixes the bytes and names) is fixed at slice 1's end. Until then the code uses working names.
- Questions 2, 3 and 4 are due before slice 1 ends. Until then the code stays as built and each rule keeps its old text.
- Question 5's NOTES J is overdue by its own words (due before the server answered a client's calls); the bound on calls waits with 1b's cuts. Nothing is built on either.

Silence is never a yes.

## Question 1. Words users meet

**What it is.** These are names and shapes a user or an operator reads. Each is fixed once, at the end of slice 1. Mine is a recommendation only where the page gave none, and the table says so with "(mine)".

| Point | What it asks | Recommended | Cost |
|---|---|---|---|
| A start that fails on the system (SHELL 7.3 item 17): a dir that does not exist throws with no code | Name it `config`, or give it a name of its own | `config` | One word fewer. A script cannot tell a bad setting from a bad disk. A name of its own adds a word to the refusal list (SHAPES 11.7) |
| The names a live process starts by (item 18): `startShell`, `stopShell`, `startClient`, `stopClient`, `health`, `derive` | Keep the test package's names as what an install gives, or name them yourself | Keep for now (mine) | Cheap now; hard to change after the first release. Your own names cost a rename in the example, the packed install and its checks |
| A hand-in's reason with no `ANSWER` field (server/DESIGN 7.2) | A handler's refusal reason goes down as a value, but an `ANSWER` has a reason field for four codes only. Keep as built (a text, else an empty text), or add a field | Keep as built (mine) | Keeping loses a reason on the other codes. A field changes a fixed byte shape |
| The code `LEFT_OUT` goes out as (kernel 7.3 item 6) | Keep the strict reading, or send a not-now code (70 to 89), or a new name | Keep the strict reading | Keeping leaves `slot-table.3` unmet for a resend's and a deriver-stream ask's refusal (the asker sends again until its own end). A not-now code meets the rule but the client then reads it as "try later", and only conforming clients are spared. A new name is a new word |
| A number step at or past 2^53 where a write is issued (kernel 7.3 item 13) | Word `write-surface.3` to say the bound, or keep the bound only at the server's reader | Word the rule | A rule's text changes. Keeping it leaves the client's refusal unwritten, with the server's `StepTooBig` as the only guard |
| The client's `sessionMs` option is never sent to a server (SHELL 7.2) | The span rides the client's `HELLO` or register (a byte shape), or the option is no user's | Not a user's option (mine) | Dropping loses a knob nobody could use: a span over 10 s lapses every session today. Sending it adds a byte shape and a bound the server must check |
| A stop's exit status from 129 up (SHELL 7.3 item 19) | A server that stops on a named refusal exits with the refusal's number; the four disk stops V5-59 named take 129 to 132, which a shell also shows for a process a signal ended (128 plus the signal), and `no-server-here`'s 126 meets a shell's own "found, but not run" | One status, 1, for every stop, with the name and number on the error stream (mine) | A supervisor can no longer tell the stops apart by status alone, only by the error stream. Keeping the numbers leaves `group-tainted`'s 130 reading as an interrupt to a script that looks only at the status |
| `__proto__` where a write is issued (kernel 7.2, found at SR2b) | The client refuses a step `__proto__` at issue as `invalid-key`, with an empty step and the other eleven names `Object.prototype` has; the kernel answers `bad-key` (V5-59) to a client that does not check. Keep both, or make the client say `bad-key` for `__proto__` | Keep as built (mine) | A fero client's user meets one word for the whole family and never `bad-key`; a client of another make meets `bad-key`. The other way splits one family across two words in the client |
### A (recommended): the table's answers

The case for it: no byte changes; each pick is the cheaper way.

The case against: four picks are mine, and two keep a name only "good enough".

Cost: small edits to SHAPES, the client's docs and comments, and the stop's exit in `io`.

### B: answer row by row, in words

The case for it: the rows are independent.

The case against: slice 1 cannot end while any row is open.

## Question 2. The text of rules

**What it is.** A rule's text is yours. In each row below the text and the code differ a little, or the text says nothing about a case the code meets. The recommendation changes the text to say what is built.

| Point | What it asks | Recommended | Cost |
|---|---|---|---|
| `links.8`: "never parses one itself" (SHELL 7.3 item 13) | As built, the route reads each kept ask's fields once, and the tape re-reads each `APPEND` frame to name its rows. Does that meet the rule? | Say so in the rule: one read for the route and one for the tape (mine) | Keeping the code is free. The other way is a cut: the link thread's parts carry each ask's field places and each `APPEND` entry's group, index, term and batch place. A `wire` change, no byte, size not read |
| `dir-lease.16` and `.17`: "end offset" (item 9) | Segments are made at full size, so no end can be named before the folder is read. Take the page's proposed text (a bound at the rename, never past the next folder's first chain number) | Take the proposed text | None: both rules already hold as read so |
| `subscribe.14` and `.16` on a partition's link (client 7.3 item 7) | A partition's link skips sequences, so the client moves its cursor to the listed one. The text has no such case | Restate both for a whole link, with the partition's reading beside them | A rule's text. Keeping the text means the code breaks it as written |
| `fold-all.6` and the fold's identity checks (item 8) | The fold compares a row's object before and after, and a field link keeps its last value by identity. The text forbids both | Restate for a client: identity within one fold, and a link's last value, are allowed | The other way (entries by version) makes a write of an unchanged value an entry and a call, and calls a field link at every commit of its row |
| The paused holder (SHELL 7.3 item 14) | A holder judged by its lease that pauses can write up to one touch period into a folder already retired. It posts no mark, so no write is answered on those rows | Take it as it is | A woken holder's rows go where no life reads them, for up to one touch period. A shorter period (new, not argued by the page) would cut that and cost more lease writes |
| The map's last lines (SHELL 6, "The map") | `tools/grid.mjs` prints "nothing is built, proven 0 of 863", while `rule-scan` finds 227 sites. `ledger-lib` forbids a filled `sites` field | Let the map print the scan's counts and let the ledger hold them | It changes what a ledger field may hold (`spec/README.md`). Otherwise the map you read at slice 1's end says nothing is built |

### A (recommended): the table's answers

The case for it: rules say what the code does; no code changes.

The case against: five texts change at once; the paused holder stays a known gap.

Cost: edits to the ledger and the map's tool; none to speed.

### B: keep every text, and change code to meet it

The case for it: a rule you wrote stays as you wrote it.

The case against: it needs the `links.8` cut, a tighter `fold-all.6` fold and a shorter lease period, none of them costed, and it moves speed pins already over their bars.

## Question 3. What stays past slice 1

**What it is.** BUILD 3.2 wants no stand-in at a slice's end. These three stay unless you leave them. The count at slice 1's end is then three: the first by a page's own words, the other two by reading the code against the rules.

| Point | What it asks | Recommended | Cost |
|---|---|---|---|
| The kernel's wait past the set size of notices (SHELL 7.3 item 5; ROWSTORE 5; NOTES 55) | The kernel holds a group's applies and pauses the ask inbox past a set number of notices, until `row-store.8` in slice 2. Is that the one allowed stand-in? Is it a ledger record? | Allow it, and keep it as a page line, not a record (mine) | Slice 1 sits at its ceiling (283 records, the budget 270 plus 5 % headroom, since V5-59), so a record is a new id and a card. The other ways (all of `row-store.8` now, or refuse a late listener) move a rule or add a limit users meet, and the pages did not take them |
| `#sessions` is opened by the shell's start | `system-resources.1` says the first server that needs it founds it. The shell opens it in each life, as the world's runner does | Allow it until the founding slice | The rule is unmet until then. Founding it by the rule is code in slice 1 (not sized). Rewording the rule would write the shell into it |
| The stream table's `start` is unkeyed (kernel 7.2; SHAPES question 5) | A client that picks its own session id can crowd the table's probe into one place. Three ways: key the start, let the server make session ids, or bound a probe | Key the start (mine) | A keyed hash per stream find in the leader's step, which PK1 and PK2 must read, and they are already over their bars. A server-made id changes who makes it (SHAPES question 5, still open) and was not costed. A probe bound would refuse a session by a name users read |

### A (recommended): the table's answers

The case for it: no rule moves and no budget is spent.

The case against: slice 1 ends with three open stand-ins; the first two have no page that says they end.

Cost: three lines in STATUS; the keyed start's cost on the laptop.

### B: close all three before slice 1 ends

The case for it: slice 1 ends clean.

The case against: three slice-2 jobs taken early, with PK1 and PK2 read again.

## Question 4. Bars not met

**What it is.** Two bars that were written to be met.

| Point | What it asks | Recommended | Cost |
|---|---|---|---|
| The client's sites caught by a seed: 38 of 62 against a bar of 39 (STATUS, "Open bugs"; SHELL 7.2) | `subscribe.11`'s plant is red on `churn` seed 3 and green on seeds 1 to 20 but red on seed 45. Keep the bar, and close it by a seeded catch inside the frame, or by a rule written first | Keep the bar (the page's lean); close it by a seeded catch | T4's gate is not met until then. Lowering the bar to 38 is yours and the builder does not propose it. Accepting the miss as a known one at slice 1's end is a third way |
| RC1's third bar at 100 B (RECORDER 7.3 item 2): tape plus journal at most 2 times the journal reads 2.35 to 2.54, since the tape's fixed part is more than a 100-byte value | (A) Keep the bar as written (holds from about 1 KB). (B) A bar on the bytes that grow with values, with the ratio recorded. (C) Keep the ratio and name the value size | B (the page's lean) | B changes the bar's text and no number. A leaves small values reading as a miss. C adds a number |

(The lapse part's plants, 16 of 20 against 17, were answered in V5-56 and V5-57 and are not asked again.)

### A (recommended): the table's answers

The case for it: no bar loosens.

The case against: the first stays open, and T4's gate waits.

Cost: a seed hunt, and one bar's wording.

### B: accept the first as a known miss and take RC1's option A

The case for it: slice 1 can end now.

The case against: the build's rule is never to loosen a bar to pass.

## Question 5. Two promises

**What it is.** Both are promises a user may rely on.

| Point | What it asks | Recommended | Cost |
|---|---|---|---|
| NOTES J: the order of several answers of one step to one session | Where one commit answers several calls, answers leave in the order calls were taken, and in the record two answers to one session can leave in either order (577 of 1,200 seeds read). Is that order a promise to a client? | No promise: the client page says a client reads nothing into it (mine) | A promise needs a rule (slice 1 is at its ceiling, so a card), one order in the model and the kernel, and a monitor that compares in order. No promise costs a line on the client page |
| The bound on calls running at once (kernel 7.3 item 17) | While calls run, every outside ask reads its partition's name and walks the list. The walk grows with the number of calls (counts below). A bound is a promise, a pin is a bar | D now (a small cut, the builder's), plus B (a pin on what the list costs) | See the five ways below |

The counts, in instructions more than with no call running *(counted: kernel 7.3 item 17)*:

| Calls running | 1 | 8 | 64 | 256 |
|---|---|---|---|---|
| an ask from a stream with no running call | 298 | 233 | 487 | 1,458 |
| an ask from the running calls' own stream | 253 | 442 | 1,606 | 7,255 |
| a leave, the others staying | 375 | 1,273 | 7,129 | 24,738 |

### A: a bound on calls a copy runs at once

The case for it: the growth stops at a number you set; at 64, an ask pays at most about 490 more (1,600 from the stream that runs them all), a leave about 7,100.

The case against: it is a promise, with a number, and a call past it is refused by a name (`retry` would do).

Cost: one compare a take.

### B (recommended, with D): a pin on what the list costs

The case for it: no refusal users see; the pin says how far the growth may go before a cut must come.

The case against: it is a bar, so yours; the growth stays.

Cost: a counted test of the walk's compares and the names moved.

### C: find the running calls by their stream

The case for it: an ask on a stream with no running call walks nothing.

The case against: worth its code only if many calls of one stream run at once; one stream's own calls still walk.

Cost: a small table in the kernel and its room (CP1); no rule changes.

### D: read the name only when the ask's stream runs a call

The case for it: an ask from any other stream pays about 4 to 5 instructions a running call and no name.

The case against: the walk stays linear.

Cost: a small change in `run_stream.rs` and its test; no rule; the builder's cut by 5.6's rule.

### E: leave it

The case for it: nothing to build.

The case against: the costs grow with the calls a copy runs, with nothing watching.

Cost: none now.

## Left out

- Card 0018's four points, answered as V5-59.
- The speed bars read on the laptop: a card of their own when the sheet is in. The judge's walk under apply lag (kernel 7.2: counted, no timed frame yet) goes there too.
- The keyed hash's probe-bound refusal (SHELL 7.3 item 8): closed by HK's keyed hash, read as closed.
- The lapse plants: answered in V5-56 and V5-57.
- What a stopped link tells the app, and `f.data.get()` with no whole held (client 7.3 items 5 and 6): meant for slices 4 and 8, not due at slice 1's end.
- The push on a link's writable pass with nothing queued (SHELL 2.11): no owner's word needed; the builder holds it by a test.
- What the pages mark as the builder's and the points answered or due later (card 0003, P7, the licence, the founding race, the 1 MB caps' pins).

## Answered so far

- **The names a live process starts by** (question 1, second row), 2026-12-19 ([V5-60](../../docs/DECISIONS.md)): the owner chose a style of objects. `fero.server(settings)` resolves to a handle with `stop()` and `health()`; `fero.connect(...)` resolves to a handle with `close()`; the deriver is `fero.derive(...)`. The six old names leave the package's entry.
- **The rest of the card**, 2026-12-20 ([V5-61](../../docs/DECISIONS.md)): the recommended option on each question, with V5-60 standing for its row.
- **The kernel's two rows, built**, 2026-12-20 ([crates/kernel/DESIGN.md](../../crates/kernel/DESIGN.md) 2.2 and 2.5). Question 3's third row is closed: the stream table's start is keyed under the group's own key (`2272b2d7`). Question 5's second row: B's pin is built (CP11, `f9ea7879`); D is built (`baa9c08f`) and taken out again (`a39178fe`), since the kernel's 5.6 as written keeps no cut that PK1's frame never reaches, and PK1's frame runs no call. D's commit and its counts are on the kernel page, for the owner to take or leave.
