# The leader's path in V5-42's form

A model study for slice 1a, made before its row store and write path are coded ([spec/NOTES](../../spec/NOTES.md) items 49 and 54; slices.json, slice 1, the models entry). It is a seeded simulation in [crates/sim](../../crates/sim/README.md) over the real Raft port, not a TLA+ model. **Not run yet.** No product code: the path here is a model. In slice 1a the kernel's own store runs the same seeds, schedules and monitors through the same trait.

Each claim below is marked: *(counted)* from the ledger or the record, *(checked)* by reading the file named, *(measured)* a time or a count from a run, or *(reasoned)* argued and not run. Until the run, nothing here is measured; the page says what will be run and how it will be judged.

## Words

- A **copy** is one server's replica of one group. A **place** is a row's fixed spot in a server's row store; its **row number** is the place's index (ROWSTORE, "Words"). A **region** is one group's share of the store.
- The **log end** is the state after every record the leader has judged, committed or not. **Applied** is the state after every committed record applied (`writer-judging.1`).
- The **tail** is the log past a copy's applied index. The **overlay** is a small table beside the store: the log-end facts of rows that have a judged record not yet applied and no place yet (ROWSTORE part 1).
- The **judge's parts** are what the judge keeps for the apply: the place, and where the record's key and value sit in its batch (`row-store.2`).
- **LT** is the term a copy leads in, or none. A **step** is one turn of a copy's kernel: take the asks that came, judge them, append one batch, handle Raft's `Ready`.
- The **stand-in main thread** is a step of the seed that does what JavaScript does on a server: it takes, reads rows, listens and runs handlers (SHAPES 10.7: in the simulator the main thread's turn is a step).
- A **hand-in** is a write a handler made to a slot of its own group, coming down to the kernel (SHAPES 10.2).
- The **plain model** is a second, simple program that decides the same things another way and shares no code with the path.
- A **partition** is a row, or a room of rows at `depth: 2`; A-10 orders writes per partition (API 1, the word table).
- A **writer**, a **run stream** and a **definite answer** are as on [models/call-stream](../call-stream/README.md), "Words": a writer is a client's session, a server's own code, or one handler run; a definite answer is `ok`, `threw` or a final refusal (any but `gap` and `busy`).

## The question

Does the leader's path in V5-42's form keep every copy's rows equal at each applied index, and decide every write as the plain model decides it, when:

- the commit lags the judge by several steps;
- a leader changes inside a judged tail;
- a former leader cuts its tail;
- clients reach the servers over the fake network, so asks are in flight, answers are lost and late copies arrive;
- calls run in a stand-in main thread and their writes come down later;

and does each planted mistake get caught? And does the stream behind a call, as models/call-stream picks it, hold under real Raft?

No probe tested this. Every probe committed at once, so the applied state equalled the log end at every step; P4-perf had one leader in term 1, no follower, no remove, no new key, no real stream, and answers given at once *(checked: probes/p4-perf/best/src, `Commit::hand_in` commits at once, the batch is stamped term 1, one `SESSION`)*.

## The path, as a state machine

What a copy holds, per group *(the rule ids are the ledger's)*:

| # | State | Rules |
|---|---|---|
| R1 | Raft's hard state and log, on its disk | `raft-log.1` to `.10` |
| R2 | the commit index C | `raft-commit.5`, `.6` |
| R3 | the applied index A ≤ C, and the committed entries waiting to apply | `fold-all.1` |
| R4 | the row store: per place its key, its version applied and at the log end, whether it is there applied and at the log end, its bytes applied; a key index | `row-store.1`, `row-version.1`; ROWSTORE parts 1, 4, 6 |
| R5 | the overlay (leader only): per key with no place, its log-end version and whether it is there | `fold-all.2`; ROWSTORE part 1 |
| R6 | the slot sequences, applied and at the log end | `slot-sequence.1` |
| R7 | the stream table: per (slot, stream) the high mark and kept answers, applied; on the leader also at the log end, with a pending answer for each number in the tail | `stream-numbers.4` to `.9` |
| R8 | writer time, applied and at the log end | `writer-time.2`, `.3` |
| R9 | the judge's parts, for entries appended in term LT and not yet applied | `row-store.2`, `.9` |
| R10 | the open batch | SHAPES 5.3 |
| R11 | waiting answers, and per call its writes not yet committed and its result | `writer-judging.2`, `.3`, `.10` |
| R12 | calls handed up to the main thread, the table of running calls of this term, and, for the options that hold, the held asks. A root call is in no group's table | SHAPES 10.3 kind 2; `writer-judging.9` |
| R13 | the stand-in's side: each region's A at the last take, the open window of notices, a listener's mirror | `row-store.3`, `.4`; `main-wake.1` |

The events. Each names the point a planted mistake below is put at.

| Event | What happens | Rules |
|---|---|---|
| E1 an ask comes from a link | a copy that does not lead relays it once to the leader it knows, or answers `no-leader` if it knows none; a relay whose forward gets no answer in time answers `unknown`; the leader judges it (E4) in arrival order | `links.8`, `client-sessions.14`, `route-forward.1` and its new clause |
| E2 the leader takes a call | its number goes through E4's stream check; then the stream option's rule (K-a forms: the take record goes in the open batch; K-b forms: no record yet); it goes up with no row. A root call goes up at the server the client reached, with no stream check | NOTES 49; SHAPES 10.3 kind 2; `methods.1` |
| E3 a hand-in comes | dropped if the copy does not lead or its call is not in this term's R12; else each write goes to E4 with only its own guard, in the slot leader's stream; the call answers once all its writes commit | `writer-judging.9`, `.10`; `new:hand.late`, `new:hand.stream` |
| E4 the judge, one write | at the log end only, in `writer-judging.7`'s order: the stream, and by option `busy` or the hold; the shape check, `absent-row` for a field write to a row not there (G3); the version guard against the place's or the overlay's log-end version, else (0, 0); a remove of a row not there, which logs a record with no change (G2); then the take: the next slot sequence, the log-end facts, the mark, the record into R10 with its parts, the answer waiting on this entry. `gap` and `busy` are answered at once; every other refusal waits for the log end it was judged on to commit | `stream-numbers.4` to `.7`; `judged-writes.1`, `.3`, `.4`; `slot-sequence.1`; `row-store.2`; `writer-judging.2` |
| E5 the append | R10 becomes one batch, stamped with writer time and proposed; the entry's index comes from `Ready.entries`. A proposal Raft drops makes its answers `unknown`, its log-end changes are built again as at a gain, and the calls it took leave R12, so their later hand-ins are dropped | `writer-time.2`, `.3`; `writer-judging.3`; `new:proposal.drop` |
| E6 the commit index moves | answers waiting on entries at or below C may go. Within one `Ready`, a change of leadership is handled before the answers of the entries that `Ready` commits, in the path and in the plain model alike | `writer-judging.2`, `.10`; `stream-numbers.8` |
| E7 apply entry A+1 | from the parts if this copy appended it in term LT, else from the log's bytes; a new key takes a place whose log-end version comes from the overlay; the version moves even when the value does not; notices for the window | `row-store.2`, `.9`; `fold-all.1`; ROWSTORE part 1 |
| E8 leadership gained | before any judgement: start from the applied state, fold A+1..last from the log's bytes into the log-end layers (rows, overlay, sequences, marks with pending answers, time), then set LT | `writer-judging.5`; `row-store.9` |
| E9 leadership lost (the role or the term moves) | waiting answers become `unknown`; held asks drop and are answered `no-leader`; drop the overlay, R9, R10, the log-end marks and pending answers, R12; places the tail named go back to their applied facts | `writer-judging.3`, `.5`; `new:hold.drop`; ROWSTORE part 6 |
| E10 a former leader's tail is cut | no row changes; no parts and no overlay remain | `raft-log.6`, `journal.7`; ROWSTORE part 6 |
| E11 a follower applies | E7 from the log's bytes | `row-store.9` |
| E12 a restart | memory goes; the store and tables are built again by applying 1..C from bytes; new row numbers; new sessions | `row-store.9`; `client-sessions.2` |
| E13 the stand-in main thread | takes, reads rows as of the last take, listens, runs handler steps and hands their writes in one to three steps late | `row-store.3`, `.4`; `main-wake.1` |

The path implements these through one trait in crates/sim, so the kernel's code can later take its place. The stream option is a switch on E2, E3, E4, E9 and the client: the kernel side and the client side of models/call-stream's candidates ("The candidates").

Facts the spec does not yet state, which the model takes as written here and records as findings for the spec *(reasoned)*:

- **G1.** Each place holds whether the row is there at the log end, set and reset with its log-end version. `judged-writes.4` needs it for a placed row whose remove is judged and not applied.
- **G2.** A remove of nothing logs a record with no change that holds its stream and number, as a resend's refusal does, so the writer's chain of numbers does not break. The record takes a slot sequence, as every record does (SHAPES 5.2 field 4), but changes no row, so the row's version does not move. The answer is done, with the row's version as it stands at the log end: the earlier remove's, or (0, 0) for a key never written, the value the guard uses. Users see that version; it is SHAPES 7.5 `ANSWER` field 4, "the row's version at this write", read for a write that changes nothing.
- **G3.** A field write to a row not there at the log end is refused `absent-row` in slice 1, since `data` 5's lane throws there *(checked: the `data` repo's `data-5` branch, `kernel/node.ts`, `writeAdd` throws "key ... is not live")*. It is a shape check, so it comes before the version guard (`writer-judging.7`; API 7, "At the leader, in this order").
- A key never written has version (0, 0); a removed row keeps the remove's version for the guard; a proposal Raft drops is handled as in E5.
- A root call's handler writes only asks, through its server's session: no group's kernel took the call, so nothing drops them at a leader change.

## The model's bytes

The real codec comes with slice 1's `wire` crate. The model uses a cut-down form of SHAPES 5.2, 5.3 and 4, written twice: once in the path, once in the plain model.

| Part | Fields |
|---|---|
| an entry's data (a batch) | writer time `u64`; record count `u32`; the records |
| a record | length `varint`; kind `u8` (bits 0 to 1: the change type; bits 2 to 4: 0 a data change, 1 a number with no change); slot sequence `varint`; stream `u64` (a session, a run stream, or 0 for the slot leader's stream); number `varint`; floor `varint`; the key of the record's partition and row, as a count and text steps; then by kind: a change's field path, type and value, or an outcome `u8` (a resend refused, with its code; a remove of nothing; a call taken; a call ended) |
| a value | SHAPES 4's tags 1 null, 2 undefined, 3 false, 4 true, 5 int, 7 text, 8 object with keys in the order written. No float, array or bytes in the mix |

A record with no change still carries its key, so its slot is known; SHAPES 5.2 leaves that out today, a finding for the spec. The epoch is 0 throughout slice 1, so a version is (0, sequence).

Both applies follow `data` 5's laws (NOTES 50): a field write of `undefined` to a field the row lacks writes nothing; a remove of a field that holds `undefined` removes nothing; a parent that is not an object becomes a clean `{}`; a new key goes after the others; the version moves even when the value does not *(checked for the last: the `data-5` branch's `kernel/node.ts`, "the version still moves")*. NOTES 50's two other cases, below an array and below bytes, stay out of the mix, since the model holds no arrays or bytes.

## The plain model

It shares no code with the path: its own decoder, encoder and value tree, and no places, overlay, parts or second layer *(as P4-perf's `Model` did; checked: probes/p4-perf/best/bm.mjs)*.

- **What it holds**, per group: a sorted map of key to (version, there or not, value as a tree), the slot sequences, the stream table, the last writer time, and the runs of calls it has seen start.
- **How it judges.** For each write the path judges, it builds the judging copy's log end from scratch. It takes its own plain state at index k, the lower of the highest index any copy has applied and the judging copy's own commit index: its nearest full copy of rows (one is kept every 32nd index) at or below k, folded up to k. Then it folds the judging copy's own disk from k+1 to its last index, then the records that copy accepted earlier in the same step. By Raft's log matching, a copy's log up to its own commit index is the committed log, so this is that copy's whole log. That holds even while a deposed leader that has not yet stepped down still judges, whose tail can differ from entries a new leader has already committed *(reasoned)*. Then it applies E4's rules in their plain form, the stream option's included. This is P5's idea run over real Raft: OneNumber.tla reads the log end as the whole log *(checked: `ReadEnd(g) == log[g]`)*.
- **How it applies.** One fold of the committed entries per group, in index order. At each index it keeps a digest of its rows by key, and every 32nd index a full copy of its rows.
- **How it answers.** From its own verdicts, the commit indexes and the leadership events, with E6's order within one `Ready`.

A test in crates/sim reads the source and fails if the plain model's file names the path's file or anything from it, or the path's file names the plain model's.

## The world

- **Servers and groups.** Three servers and two groups, each copy the ported `raft::RawNode` on a memory disk, as in the P2 world *(checked: crates/sim/src/p2.rs)*. Election tick 10, heartbeat tick 1, pre-vote and check-quorum on, as P2. **Raft's own proposal forwarding is off**, or a write a follower forwards would be appended without the judge seeing it *(checked: the port's `disable_proposal_forwarding`; P2 has it on)*.
- **Keys.** Per group, 8 rows at depth 1 and 2 rooms of 2 rows at depth 2: 12 keys in 10 partitions over 2 slots, so a slot holds several partitions. New keys come from a reserve no seed has written.
- **Clients.** Three client processes, each with one session, on endpoints of the fake network that chaos never crashes or cuts. A client sends each ask to the server it thinks leads; follows `moved` and `no-leader` (`route-smart.1`, `.2`); takes only the answer to its latest copy (`client-sessions.1`); sends a write with no answer again in the background after a timeout (API 7, "Answers"); sends a copy refused `gap` or `busy` again after one tick; tells itself `unknown` for a call with no answer after a timeout, and does not send it again; and follows the stream option's client rule.
- **Relays.** In every configuration, as in slice 1, a server that does not lead relays an ask once to the leader it knows (`client-sessions.14`). If the forward gets no answer in time, it answers `unknown`, since it cannot know whether the leader took the copy (a new clause of `route-forward.1`). So no copy of a call a leader took is sent again *(reasoned)*.
- **Server sessions.** Each server life has a session of its own. Server code writes through it. A handler's other asks (nested calls, and writes to the other group) go through it too: in a run stream for the options that have one, else in the session's own stream. It reaches its own server's kernel directly and others over the network.
- **The mix.** Of the asks: 60 % whole-row sets, 10 % field writes, 10 % removes, 10 % new keys, 10 % calls. Half the writes carry the version guard from the client's last answer for that key; one write in 50 carries a stale guard on purpose, as P4-perf did *(checked: bm.mjs, `stale = 50`)*.
- **Handlers**, run by the stand-in: `sell` (read a row as of the last take, write it with that version as its guard, return a field); `two` (write a row, await its commit, write another row of the same slot); `other` (write a row, then a row of the other group through the server session); `nest` (call `sell` on the same partition through the server session, await it, then write); `nest2` (the same, on another partition of the same slot); `chain` (call `back` on a row of the other group through the server session, await it, then write its own row); `back` (by the seed, call `sell` on, or write, the row `chain` was called on, through its own server's session); `empty` (return at once); `throw` (write a row, then throw). One call in ten is a root call, which has no slot and no stream; it runs at the server the client reached.
- **The executive** gains: client endpoints on the fake network, ticked like servers so their timers run; a loss chance of their own for client links, drawn only in a world that has clients; `crash_now`, `cut_now` and `restart_now`, to crash, cut or restart one server at once for scripted schedules, chaos triggers and the heal; a cut of a server's links to other servers only, so clients still reach it; and the tick, `now`, given to the world. P2's runs must give the same bytes as before *(reasoned: P2 has no clients and no scripts, and none of these draws from the seed or enters the trace without them)*.

## The monitors

Each panics with a `monitor:` message naming itself, and each has a test that shows it can fail, as P2's monitors do *(checked: p2.rs)*.

| Monitor | When | What must be equal or true | It sees first |
|---|---|---|---|
| `judge` | each judgement, of an ask or a hand-in | taken or refused; the refusal code; the version stamped; `current` in a conflict; the stream mark after; all against the plain judge | M1, M1o, M1p, M1s, M1m, M2, M4, M5, X1, X3, X4, G1 to G3, D1, s03, s04, s14 |
| `append` | each append | the batch's record bytes against the plain encoder's bytes | encoding slips; G2, s03 |
| `rows` | each apply of index i on any copy | the copy's rows by key, as (key, version, bytes): a digest against the plain digest at i each apply; the whole store against the plain rows every 32nd index and at the end; the applied stream table and slot sequences | M3, M4, X2, X7 |
| `gain` | each gain, before its first judgement | the copy's log-end view (each key's log-end version and presence, the overlay, the sequences, the marks, the last time) against the plain fold of that copy's log | M2, M2c, M2t, M2r, X3, D1, s14 |
| `answers` | each answer sent | code, version, `current`, `skipped` against the plain answers; never before its entry commits, or for a refusal other than `gap` and `busy` before its judged log end commits; `unknown` on every deposal | X5, X6, s10, s15 |
| `guard` (I1) | each plain apply of a guarded write | the guard equals the key's committed version just before it | M1, M2, M5, X1 |
| `positions` (I2) | each plain apply | positions unique and rising per slot | M1s, M2 |
| `streams` (I3) | each plain apply | each (stream, number) at most once; each writer's numbers rise and skip only its holes | M1m, s02, s03, s04, s14 |
| `time` (I4) | each plain apply | writer time never goes back | M2t |
| `raft` (I5) | each apply; each gain | every copy applies the same entry at each index; one leader a term (P2's two monitors) | Raft plumbing |
| `current` (I6) | each conflict answer | its `current` is the key's committed version at the log end it was judged on | M1 |
| `calls` | each answer to a call; each commit | without retry, at most one run of a call has a committed record in its own group; `ok` only once every write of that run committed; `skipped` only for a number in the committed log and no live run; a root call runs at most once per copy sent, and its writes are judged as asks. It also counts an `ok` call whose writes to the other group came from two runs (models/call-stream's `OtherOnce`) | s03, s04, s10, s15, s17, X4 |
| `order` | each commit | models/call-stream's `O1Def`: per writer and partition `x`, two asks to `x` where the writer made the first earlier, every change in `x` of the first before every change in `x` of the second. After a definite answer it **must be 0**, and it panics, for the options under test; for the control it only counts. After `unknown` it is counted for every option | s08, s19, s20 |
| `reads` | each read by the stand-in | the row as of its last take, against the plain fold at that take's applied index | M6 |
| `mirror` | each take with a listener | the mirror built from notices against the rows at the take | M7 |
| `finish` | end of each seed | after healing every link, restarting every server and at most 200 calm ticks: every ask has its last answer, every handler has ended, every copy applied the same last index, and the plain rows equal every copy's | s01, s09, s12, s13 |

The rows monitor alone cannot see a judge's mistake: every copy applies one committed log, so a judge that reads the applied state leaves all copies equal to each other but wrong *(reasoned)*. So `judge` and `guard` are there for those.

## The planted mistakes

Each is one value of a runtime switch in the model, named by the ledger id it breaks, or by its `new:` name where the ledger does not hold the rule yet. One build runs them all, as P4-perf's nine were switched *(checked: probes/p4-perf/best/src/judge.rs, `plant`)*. The model's own lines carry `@rule <id>` comments, not `rule!` markers, so the rule scan does not list a model as where a rule lives.

Each row's monitors are fixed now, before any run, and include `judge`, `append` or `gain` wherever the plain model holds the rule the plant breaks, since those compare at once. A row is never widened after a run.

**slices.json's seven, in their slice-1 forms**

| Id | Breaks | The exact point | Schedule that shows it | Must be caught by |
|---|---|---|---|---|
| M1 | `writer-judging.1` | E4 reads the place's applied version, not its log-end version | `base`; scripted `lag-two-writes`: two writes with the same guard while the first waits to apply | `judge`, `guard`, `current` |
| M1o | `fold-all.2` | E4 ignores the overlay, so a new key in the tail looks never written | `base`; scripted `new-key-tail` | `judge`, `guard` |
| M1p | `judged-writes.4` | E4 reads the applied presence for a remove | `base`; scripted `remove-tail` | `judge`, `answers` |
| M1s | `slot-sequence.1` | E4 stamps from the applied sequence | `base` | `judge`, `positions` |
| M1m | `stream-numbers.4` | E4 reads the applied mark (P5's m05) | `links` | `judge`, `streams` |
| M2 | `writer-judging.5` | E8 skips the fold | `tail`; scripted `gain-fold`: the leader dies with three batches a follower holds unapplied, then a write with the old guard | `judge`, `gain`, `guard` |
| M2c | `writer-judging.5` | E8 folds only up to C | `tail`; `gain-fold` | `judge`, `gain` |
| M2t | `writer-judging.5` | E8 folds rows but not sequences, marks or time | `tail`; `gain-fold` | `gain`, `judge`, `positions`, `streams`, `time` |
| M2r | `writer-judging.5` | E8 skips the reset to the applied state, so a cut tail's log-end versions stay | `cut`; scripted `cut-and-replace` | `judge`, `gain` |
| M3 | `row-store.9` | E7 applies from parts kept across a lost leadership, held in a first-in-first-out list or by index | `cut`; scripted `cut-and-replace`: A leads and appends two batches, A's links to other servers are cut 30 ticks while clients still write to A, B leads and writes as many, the links heal, A's tail is cut and B's entries commit | `rows` |
| M4 | `row-store.7` | E7 frees a removed row's place while a judged record names it, and a new key takes it. Only with the free list switched on, which exists in the model only: slice 1 gives no place to another key | `free`; scripted `remove-add-write`: remove x, add y, write x, all judged before the remove applies | `judge`, `rows` |
| M5 | `writer-judging.9` | E3 takes a hand-in without its guard check | `calls`; scripted `sell-race`: the handler reads a hot row as of the last take, a plain write to it is taken meanwhile, the hand-in comes two steps late | `judge`, `guard` |
| M6 | `row-store.3` | E13 reads the row as applied now, not as of the last take (its single-thread form) | `listen`; scripted `read-between` | `reads` |
| M7 | `row-store.4` | E7 drops one notice a window while something listens (its single-thread form) | `listen`; scripted `listen-window` | `mirror` |

M6 and M7 have race forms that only the window-mark model and slice 1b's threads can show (ROWSTORE part 2). This model holds their value forms only.

**More plants on the path**

| Id | Breaks | The exact point | Schedule | Must be caught by |
|---|---|---|---|---|
| X1 | `row-store.1` (the place's log-end version) | E7 gives a new key's place its first record's version, not the overlay's | `base`; `new-key-tail` | `judge`, `guard` |
| X2 | `row-store.1` (one place a row) | E7 skips the key index for a new key's second record, so it makes a second place | `base`; `new-key-tail` | `rows`, `judge` |
| X3 | `writer-judging.5` | E9 keeps the log-end versions or the overlay, and the copy leads again | `cut`; `cut-and-replace` | `judge`, `gain` |
| X4 | `new:hand.late` | E3 judges a hand-in from an earlier leadership | `calls`; scripted `late-hand-in` | `judge`, `calls`, `streams`, `answers` |
| X5 | `writer-judging.2`, `.10` | an answer, or a refusal, goes out before what it rests on commits | `base`; scripted `answer-timing` | `answers` |
| X6 | `writer-judging.3` | a deposed leader answers done or refused, not `unknown` | `tail`; `answer-timing` | `answers` |
| X7 | `fold-all.1` | the apply from bytes drops every 97th field write (P4-perf's), so the monitor is shown to see followers | `base`; scripted `field-97` | `rows` |
| G1 | `writer-judging.1` (presence at the log end) | the place keeps no log-end presence bit | `base`; `remove-tail` | `judge` |
| G2 | `judged-writes.4` | a remove of nothing appends nothing | `base`; `remove-tail` | `judge`, `append`, `streams`, `finish` |
| G3 | `judged-writes.3` | a field write to a row not there is taken | `base`; `remove-tail` | `judge` |
| D1 | `new:proposal.drop` | a proposal Raft drops keeps its log-end changes | scripted `transfer-drop`: a leader transfer starts, then a write is proposed | `judge`, `gain` |

**The stream plants that apply here.** Those of models/call-stream that a seeded run can show. Each applies to the stream options named; the run picks them by the option under test.

| Id | Breaks | The mistake | Applies to | Schedule | Must be caught by |
|---|---|---|---|---|---|
| s01 | `new:number.rechain` | no rechain after `unknown` | all | `links`; scripted `call-unknown` | `finish` |
| s02 | `new:number.rechain` | rechain names one number too far back | all | `links`; `call-unknown` | `calls`, `streams` |
| s03 | `new:call.take`, `new:call.end` | the number kept only in memory, with no take or end record | all | `tail`; scripted `late-hand-in` | `judge`, `append`, `calls`, `streams`, `finish` |
| s04 | `new:hand.stream` | a hand-in carries the call's stream and number | all | `calls` | `judge`, `calls`, `streams` |
| s08 | `new:client.wait` | the C1 client does not wait | C1 | `calls`; scripted `call-behind` | `order` |
| s09 | `new:run.stream` | the first form: a run's asks go in the session's own stream, and pass the wait or hold only if made inside the waiting call's own handler | C1, K-a-gap, K-a-hold | `calls`; scripted `chain`, `nest-pipe`, `nest-cross` | `finish` |
| s10 | `stream-numbers.8` | a repeat answered from an entry not committed | all | `tail`; `call-unknown` | `answers`, `calls` |
| s11 | `new:call.cancel` | no cancel rule; only if models/call-stream shows cancel needed | K-b forms | `links` | `streams`, `finish` |
| s12 | `new:hold.drop` | held asks kept across a lost leadership | forms that hold | `tail` | `finish` |
| s13 | `new:run.stream` | no run stream and no exemption | all but K-a with C0 | `calls`; scripted `nested` | `finish` |
| s14 | `new:hand.stream` | the slot leader's stream counter not built again at a gain | all | `tail`; scripted `leader-stream` | `judge`, `gain`, `streams` |
| s15 | `writer-judging.10` | a call answered at its handler's end, before its writes commit | all | `calls` | `calls`, `answers` |
| s17 | `route-forward.1` (its new clause) | a relay answers `retry`, not `unknown`, when its forward gets no answer, so a call a leader took is sent again | K-b forms | `links` | `calls` |
| s19 | `new:call.busy` | no `busy`: a later ask is taken while the run is live | K-a-gap | `calls`; `call-behind` | `order` |
| s20 | `new:call.hold` | no hold: a later ask is judged while the run is live | K-a-hold | `calls`; `call-behind` | `order` |

Not here: s05 (a retry is slice 4, and this world has none); s06 and s18 (slice 1 sends no copy of a call a leader took, so no copy of a running call arrives and no call is answered `skipped`; models/call-stream's resend runs show them); s07 (it is X4 here).

## Schedules and chaos

**The configurations.** Each runs 400 ticks, then the end-of-seed heal of at most 200 calm ticks. Relays are on in every one.

| Configuration | Chaos | What it is for |
|---|---|---|
| `base` | P2's shape: 2 % a tick to crash a server for 3 to 12 ticks; 2 % to cut a server's links for 5 to 14 ticks; 5 % loss between servers, 2 % on client links; 1 to 3 ticks of delay; each client sends a burst of 1 to 4 asks in 60 % of ticks; the stand-in takes every 2 to 4 ticks | the mix, with P2's faults |
| `lag` | `base`, with 1 to 6 ticks of delay and each copy holding committed entries 0 to 3 steps before applying | a commit far behind the judge |
| `tail` | `base`, plus a trigger: when a leader's uncommitted tail holds 3 entries or more and some follower has A below its last index, crash the leader or cut its links (one or the other, by the seed) for 25 to 40 ticks, at most once in 50 ticks | a leader change inside a judged tail |
| `cut` | `base`, with cuts at 4 % a tick for 8 to 27 ticks, and once a seed the leader's links to other servers alone cut for 25 to 40 ticks while clients still reach it | a former leader cutting its tail |
| `links` | `base`, with 10 % loss on client links and client timeouts of 6 to 10 ticks | asks in flight, lost answers, late copies |
| `calls` | `base`, with 30 % calls (of them: 20 % `sell`, 15 % `two`, 10 % `nest`, 10 % `nest2`, 10 % `chain`, 10 % `other`, 10 % `empty`, 5 % `throw`, 10 % root calls) and server code sending a burst of 1 to 3 asks every 10 ticks, with two calls to one partition in a third of the bursts | calls, hand-ins, nested calls, pipelined calls |
| `free` | `base`, with the free list on, 20 % removes and 20 % new keys | M4 |
| `listen` | `base`, with a listener on every server's stand-in and 8 reads by key a take | M6, M7 |

**Why these numbers** *(measured in a throwaway world with one group on the real port and the sim executive, not kept; reasoned beyond that)*. With P2's chaos alone, over 1,000 seeds of 130 ticks, a leader's uncommitted tail averaged 3 entries and reached 28; a leader stepped down with uncommitted writes in 178 seeds; a new leader held earlier-term writes in 468; a former leader cut its tail in 139. Bursts of 1 to 8 asks took the tail to 14 entries on average. Cuts of 8 to 27 ticks at 4 % gave tail cuts in 99 of 100 seeds of 1,000 ticks. So P2's chaos already makes all three situations; the triggers and the longer cuts make more of them. The delay dial needs the ring of the fake network made longer and `delay_span` raised with it *(checked: crates/sim/src/net.rs `MAX_DELAY`, exec.rs `delay_span`)*.

**Scripted scenarios.** Deterministic runs built with `crash_now`, `cut_now`, `restart_now` and the executive's `act`, in the style of P2's `fresh` *(checked: p2.rs)*: `lag-two-writes`, `new-key-tail`, `remove-tail`, `gain-fold`, `cut-and-replace`, `remove-add-write`, `sell-race`, `read-between`, `listen-window`, `late-hand-in`, `answer-timing`, `field-97`, `transfer-drop`, `call-unknown`, `call-behind`, `nested`, `nest-pipe`, `nest-cross`, `chain`, `cross-trees`, `leader-stream`. Each passes with no plant and fails at once with each plant that names it.

- **`nest-pipe`, `nest-cross`, `chain`**: models/call-stream's scripts `NestPipe`, `NestCross` and `Chain`, by server code on one server whose server leads both groups' partitions in use.
- **`cross-trees`**: two clients' calls, X on a row led by server 1 and Y on a row led by server 2. X's handler calls a row of server 2's group through server 1's session, and that handler calls a row of server 1's group through server 2's session. Y's handler does the same the other way round. Under a wait or hold keyed by a server's session alone, the four asks wait in a ring; with run streams none waits *(reasoned)*.

**`call-behind`**, the stream pick's tie-break path, written now: a client calls `two` on partition `p` (write `p`, await its commit, write `p` again), then sends a plain write to `p`, then one to `q`, another partition of the same slot, all made in one turn. The dials are fixed now: seed 1, no fault, no loss, 1 tick of delay each way, heartbeat 1, the stand-in takes every tick and runs one handler step a take, a copy refused `gap` or `busy` sent again after 1 tick, client timeouts off. For each of the two plain writes it records the copies the client sent, the commits on its group between its issue and its answer, and the ticks between them. Its **cost** is the copies less 1 plus the commits less 1, summed over both writes. models/call-stream's second tie-break reads it.

## Coverage minima

Over the 1,000 seeds of the named configuration. Where a count was measured in the throwaway world, the minimum is about half of it, so that a pass is not luck; the others are fixed now as reasoned guesses. P4-perf's guard is the same idea *(checked: bm.mjs, `n.staleMade > 0`)*. Counters count asks made, not asks sent, so each means the same under every option. A counter marked "under test" is required of the options under test, not of the control.

| Counter | Configuration | Minimum |
|---|---|---|
| gains whose fold was not empty | `tail` | 300 |
| tails cut by a former leader | `cut` | 100 |
| leaderships won again by a copy that cut its tail | `cut` | 30 |
| earlier-term entries applied from bytes on a leader | `tail` | 300 |
| judgements where a key's log-end version differs from its applied one | `base` | 1,000 |
| judgements of keys found only in the overlay | `base` | 200 |
| removes of nothing | `base` | 100 |
| field writes to a row not there, refused | `base` | 50 |
| guards on a key never written | `base` | 50 |
| stale-guard conflicts | `base` | 100 |
| repeats waiting on tail entries | `links` | 50 |
| `gap` refusals | `links` | 50 |
| applies from parts on a leader | `base` | 10,000 |
| late copies answered as repeats | `links` | 100 |
| relayed asks whose forward got no answer, answered `unknown` | `links` | 10 |
| calls answered `unknown` while their handler still ran | `links` | 20 |
| call copies answered `no-leader`, then taken by another server | `links` | 10 |
| rechains | `links` | 50 |
| calls | `calls` | 5,000 |
| late hand-ins dropped | `calls` | 20 |
| nested calls finished | `calls` | 100 |
| nested chains through the other group finished | `calls` | 50 |
| root calls | `calls` | 200 |
| handler writes to the other group | `calls` | 200 |
| asks made behind an unanswered call of the same writer to the same partition | `calls` | 200 |
| asks made behind an unanswered call of the same writer to another partition of the same slot | `calls` | 200 |
| calls answered `ok`, then a later ask of the same writer to their partition committed after a leader change in that group (under test) | `calls` | 10 |
| places given to another key | `free` | 100 |
| places held back because a judged record named them | `free` | 10 |
| reads between takes | `listen` | 10,000 |
| notices taken with a listener | `listen` | 10,000 |
| windows with two records on one row | `listen` | 100 |
| proposals Raft dropped | scripted `transfer-drop` | 1 |

## The stream options under real Raft

The run takes three stream options: the pick of models/call-stream; the next survivor in that page's order; and K-a with C0, as a control. Each runs every configuration, every scripted scenario and the stream plants that apply to it. Every candidate still tied after that page's first tie-break also runs `call-behind`, and nothing else, for the second. Before the call-stream reading only the control runs; the other options' code may be built, but no sweep of them runs.

## Reading, fixed before the run

This section was written before any run and is not changed after.

- **Seeds.** Each option runs 1,000 seeds (1 to 1,000) of each of the 8 configurations: 8,000 seeds an option, 24,000 for the three. Every seed must be green: no monitor fires, and `finish` holds. For the control, the `order` monitor counts and does not fire.
- **A deep sweep**, for the pick only: seeds 1,001 to 11,000 of `tail` and of `links`, all green.
- **Scripted scenarios.** Each passes with no plant.
- **Planted mistakes.** Each plant that applies to the option runs on its configuration from seed 1. It must be caught within 200 seeds, and the first monitor that fires must be one in its row. Its scripted scenario must fail at once, with a monitor in its row. Every plant must be caught: a plant that is not, or that is first caught by a monitor outside its row, means the model or the schedule is wrong. That is recorded as a finding, and no reading is made until it is fixed and every run is made again. A row is never widened to make a plant pass.
- **Coverage.** Every minimum in the table is met in its configuration, for each option it applies to.
- **A vacuous pass** is any of: a minimum missed; a monitor that compared nothing in a configuration where its row says it should; the control's `order` count after a definite answer staying at 0 in `calls`, which would mean the order monitor cannot see a break. A vacuous pass is not a pass. The named dial is raised, the change recorded, and the configuration run again.
- **What the stream options must show for the call-stream pick to stand:**
  1. the pick is green on all its seeds, the deep sweep included;
  2. the pick's `order` count after a definite answer is 0 in every seed;
  3. its count after `unknown` is recorded, a number a thousand seeds with the shortest seed, and judges nothing here;
  4. every stream plant that applies to the pick is caught as above;
  5. the call counters' minima are met;
  6. the `call-behind` counts are recorded for each option run on it.

  If the pick fails any of these while models/call-stream passed it, the pick does not stand. The failure is written into the TLA+ model, that page's runs are made again, and the step is recorded as a finding of both pages.
- **A red seed** stops the run. It is replayed by its seed. The spec decides who is wrong: the path, the plain model, or the spec itself. The fix comes with a scripted scenario of that schedule, and every run is made again. A wrong path is a finding for slice 1a's code; a gap in the spec goes to the spec, by V5-40's rule: the owner's only if it changes what a user sees or a budget.
- **Time** is recorded, not judged *(reasoned estimate: about 0.1 s a seed, from the throwaway world's measured 35 to 63 ms for a 1,000-tick seed of one group with three stores and a full row hash at each applied index, scaled to two groups, 400 ticks and the plain model; so about 10 to 25 minutes for the 24,000 seeds on 4 cores, run as 4 processes on disjoint seeds)*.

## How to run it

Planned:

```sh
OPTIONS="<pick> <runner-up> ka-c0" sh models/leader-path/run.sh   # all of it: scripts, the sweep, plants, coverage, the path counts
cargo run -q --release -p sim-run -- lead tail 1 1000 --option ka-c0       # one configuration
cargo run -q --release -p sim-run -- lead-plants --option ka-c0           # every plant that applies
cargo run -q --release -p sim-run -- lead-path --option kag-c0            # the call-behind path alone, for one option
```

`run.sh` has no default option: it stops if `OPTIONS` is not set. The runner's lines end `ok lead sweep <option>: 8000 seeds, 0 red`, `ok lead plants <option>: N of N planted mistakes seen`, `ok lead cover <option>: N of N minima met`, `ok lead scripts: N of N`, and `ok lead path`. `run.sh` writes `results/` and ends `ok leader-path`.

## Files

Planned: in crates/sim/src, `lead.rs` (the world, the trait, the plants), `lead_path.rs` (the model's path), `lead_plain.rs` (the plain model), `lead_monitor.rs` (the monitors), `lead_client.rs` (clients, relays and server sessions), `lead_script.rs` (handlers and scripted scenarios). Here: `run.sh` and `results/` (`runs.txt`, `plants.txt`, `cover.txt`, `path.txt`).

## Results

Not run yet.
