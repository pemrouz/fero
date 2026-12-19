# The leader's path in V5-42's form

A model study for slice 1a, made before its row store and write path are coded ([spec/NOTES](../../spec/NOTES.md) items 49 and 54; slices.json, slice 1, the models entry). It is a seeded simulation in [crates/sim](../../crates/sim/README.md) over the real Raft port, not a TLA+ model. **Run on 2026-11-30 and 2026-12-01: the pick `ka-c1` stands under real Raft** (see Results). **The owner then took `kag-c0` (V5-44); run again on 2026-12-02 with the call timeout counted per call, `kag-c0` stands too** (see "After the owner's answer"). No product code: the path here is a model. In slice 1a the kernel's own store runs the same seeds, schedules and monitors through the same trait. Its two readings, writes-only and with calls, are fixed at the end of this page before their runs.

Each claim below is marked: *(counted)* from the ledger or the record, *(checked)* by reading the file named, *(measured)* a time or a count from a run, or *(reasoned)* argued and not run. Every section before Results was written before the run and says what was run and how it is judged; nothing there is measured. Results says what the runs found.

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
- A **writer**, a **run stream** and a **definite answer** are as on [models/call-stream](../call-stream/README.md), "Words": a writer is a client's session, a server's own code, or one handler run; a definite answer is `ok`, `threw` or a final refusal. Here a final refusal is any but `gap`, `retry`, `no-leader` and `moved`, after which the writer sends again; `unknown`, `timeout` and `skipped` are not definite either (`definite()` in crates/sim/src/lead.rs). models/call-stream's `busy` is `retry` here.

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
| E1 an ask comes from a link | a copy that does not lead relays it once to the leader it knows, or answers `no-leader` if it knows none; a relay whose forward gets no answer in time answers `unknown`; the leader judges it (E4) in arrival order | `links.8`, `client-sessions.14`, `route-forward.1`, `.3` |
| E2 the leader takes a call | its number goes through E4's stream check; then the stream option's rule (K-a forms: the take record goes in the open batch; K-b forms: no record yet); it goes up with no row. A root call goes up at the server the client reached, with no stream check | NOTES 49; SHAPES 10.3 kind 2; `methods.1` |
| E3 a hand-in comes | dropped if the copy does not lead or its call is not in this term's R12; else each write goes to E4 with only its own guard, in the slot leader's stream; the call answers once all its writes commit | `writer-judging.9`, `.10`; `stream-numbers.12`, `.13` |
| E4 the judge, one write | at the log end only, in `writer-judging.7`'s order: the stream, and by option `retry` behind a live call or the hold; the shape check: *since V5-51*, on a row there, a field write whose path steps below bytes by a name that is not an index or `length` at the log end, refused `bad-shape` (`shape-rule.3`), *since V5-59* `bad-key` for a step `__proto__` read from the path just before that, and after it `shape-rule.2`'s walk of the row's log-end value, `bad-shape` and `sparse-hole`, then `absent-row` for a field write to a row not there (G3); the version guard against the place's or the overlay's log-end version, else (0, 0); a remove of a row not there, which logs a record with no change (G2); then the take: the next slot sequence, the log-end facts, the mark, the record into R10 with its parts, the answer waiting on this entry. `gap` and `retry` are answered at once; every other refusal waits for the log end it was judged on to commit | `stream-numbers.4` to `.7`, `.16`; `judged-writes.1`, `.4`, `.6`; `slot-sequence.1`; `row-store.2`; `writer-judging.2` |
| E5 the append | R10 becomes one batch, stamped with writer time and proposed; the entry's index comes from `Ready.entries`. A proposal Raft drops makes its answers `unknown`, its log-end changes are built again as at a gain, and the calls it took leave R12, so their later hand-ins are dropped | `writer-time.2`, `.3`; `writer-judging.3`, `.11` |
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
| a value | SHAPES 4's tags 1 null, 2 undefined, 3 false, 4 true, 5 int, 7 text, 8 object with keys in the order written, and *since V5-51* 10 bytes (a length, then the bytes), in the `bytes` configuration only; *since V5-59* 9 array (a count, then the items), in the `shapes` configuration only. No float in the mix |

A record with no change still carries its key, so its slot is known; SHAPES 5.2 leaves that out today, a finding for the spec. The epoch is 0 throughout slice 1, so a version is (0, sequence).

Both applies follow `data` 5's laws (NOTES 50): a field write of `undefined` to a field the row lacks writes nothing; a remove of a field that holds `undefined` removes nothing; a parent that is not an object becomes a clean `{}`; a new key goes after the others; the version moves even when the value does not *(checked for the last: the `data-5` branch's `kernel/node.ts`, "the version still moves")*. NOTES 50's two other cases, below an array and below bytes, stay out of the mix, since the model holds no arrays and the world steps below bytes only by a name, which the judge refuses (E4). *Since V5-51* bytes are never the same value as other bytes, as an object is never the same; and since no index or `length` is ever written below bytes, neither apply spreads bytes into keys: each stops on such a write. *Since V5-59 (SR2b)* both judges refuse what `shape-rule.2` names (the kernel's design 2.5): a step `__proto__` `bad-key` from the path alone, before the shape checks; on a row there at the log end, after `shape-rule.3`'s check, a field write below a text, a number or null, or on an array by a name, `length` or an index past its end, `bad-shape`; a remove whose last step is an array's own item or its `length`, `sparse-hole`. Each walks the row's log-end value its own way. So no apply meets those cases, and both applies follow `data` 5 where a judged write can reach: an index inside an array sets the item and keeps the array, an index equal to its length appends, and a remove through an array keeps it.

## The plain model

It shares no code with the path: its own decoder, encoder and value tree, and no places, overlay, parts or second layer *(as P4-perf's `Model` did; checked: probes/p4-perf/best/bm.mjs)*.

- **What it holds**, per group: a sorted map of key to (version, there or not, value as a tree), the slot sequences, the stream table, the last writer time, and the runs of calls it has seen start.
- **How it judges.** For each write the path judges, it builds the judging copy's log end from scratch. It takes its own plain state at index k, the lower of the highest index any copy has applied and the judging copy's own commit index: its nearest full copy of rows (one is kept every 32nd index) at or below k, folded up to k. Then it folds the judging copy's own disk from k+1 to its last index, then the records that copy accepted earlier in the same step. By Raft's log matching, a copy's log up to its own commit index is the committed log, so this is that copy's whole log. That holds even while a deposed leader that has not yet stepped down still judges, whose tail can differ from entries a new leader has already committed *(reasoned)*. Then it applies E4's rules in their plain form, the stream option's included. *Since V5-51*, once any ask it judged held bytes, a field write on a row there also has its key's value at that log end folded the same way, from its own rows at k, to see whether the path steps below bytes; *since V5-59 (SR2b)* every field write and field remove on a row there has it folded so, for `shape-rule.2`'s walk. This is P5's idea run over real Raft: OneNumber.tla reads the log end as the whole log *(checked: `ReadEnd(g) == log[g]`)*.
- **How it applies.** One fold of the committed entries per group, in index order. At each index it keeps a digest of its rows by key, and every 32nd index a full copy of its rows.
- **How it answers.** From its own verdicts, the commit indexes and the leadership events, with E6's order within one `Ready`.

A test in crates/sim reads the source and fails if the plain model's file names the path's file or anything from it, or the path's file names the plain model's.

## The world

- **Servers and groups.** Three servers and two groups, each copy the ported `raft::RawNode` on a memory disk, as in the P2 world *(checked: crates/sim/src/p2.rs)*. Election tick 10, heartbeat tick 1, pre-vote and check-quorum on, as P2. **Raft's own proposal forwarding is off**, or a write a follower forwards would be appended without the judge seeing it *(checked: the port's `disable_proposal_forwarding`; P2 has it on)*.
- **Keys.** Per group, 8 rows at depth 1 and 2 rooms of 2 rows at depth 2: 12 keys in 10 partitions over 2 slots, so a slot holds several partitions. New keys come from a reserve no seed has written.
- **Clients.** Three client processes, each with one session, on endpoints of the fake network that chaos never crashes or cuts. A client sends each ask to the server it thinks leads; follows `moved` and `no-leader` (`route-smart.1`, `.2`); takes only the answer to its latest copy (`client-sessions.1`); sends a write with no answer again in the background after a timeout (API 7, "Answers"); sends a copy refused `gap` or `retry` again after one tick; tells itself `unknown` for a call with no answer after a timeout, and does not send it again; and follows the stream option's client rule.
- **Relays.** In every configuration, as in slice 1, a server that does not lead relays an ask once to the leader it knows (`client-sessions.14`). If the forward gets no answer in time, it answers `unknown`, since it cannot know whether the leader took the copy (`route-forward.3`, a new clause of `route-forward.1` when this was written). So no copy of a call a leader took is sent again *(reasoned)*.
- **Server sessions.** Each server life has a session of its own. Server code writes through it. A handler's other asks (nested calls, and writes to the other group) go through it too: in a run stream for the options that have one, else in the session's own stream. It reaches its own server's kernel directly and others over the network.
- **The mix.** Of the asks: 60 % whole-row sets, 10 % field writes, 10 % removes, 10 % new keys, 10 % calls. *Since V5-51* a ninth configuration, `bytes`, not among the page's eight and run only by the kernel's plant of `shape-rule.3` and by hand: `base`, but a field write of one step draws a bytes value of 1 to 3 bytes one time in two, from bits its value draw already holds. *Since V5-59 (SR2b; written before its first run)* a tenth, `shapes`, not among the eight either and run only by the kernel's plant of `shape-rule.2` and by hand: `base`, but a field write of one step draws an array one time in two, by its value draw's top bit, of 0 to 2 items drawn as a value one level down is (null, undefined, a boolean, an int or a text); and a path of two steps, for a field write or a remove, draws its second step from `u`, `v`, `0`, `1`, `2`, `length` and `__proto__`, by the byte that picks `u` or `v` in `base`. `base`'s one-step field writes already draw texts, numbers and null, so writes and removes below each kind come from both draws. Half the writes carry the version guard from the client's last answer for that key; one write in 50 carries a stale guard on purpose, as P4-perf did *(checked: bm.mjs, `stale = 50`)*.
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
| `answers` | each answer sent | code, version, `current`, `skipped` against the plain answers; never before its entry commits, or for a refusal other than `gap` and `retry` before its judged log end commits; `unknown` on every deposal | X5, X6, s10, s15 |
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
| X4 | `stream-numbers.13` | E3 judges a hand-in from an earlier leadership | `calls`; scripted `late-hand-in` | `judge`, `calls`, `streams`, `answers` |
| X5 | `writer-judging.2`, `.10` | an answer, or a refusal, goes out before what it rests on commits | `base`; scripted `answer-timing` | `answers` |
| X6 | `writer-judging.3` | a deposed leader answers done or refused, not `unknown` | `tail`; `answer-timing` | `answers` |
| X7 | `fold-all.1` | the apply from bytes drops every 97th field write (P4-perf's), so the monitor is shown to see followers | `base`; scripted `field-97` | `rows` |
| G1 | `writer-judging.1` (presence at the log end) | the place keeps no log-end presence bit | `base`; `remove-tail` | `judge` |
| G2 | `judged-writes.4` | a remove of nothing appends nothing | `base`; `remove-tail` | `judge`, `append`, `streams`, `finish` |
| G3 | `judged-writes.6` | a field write to a row not there is taken | `base`; `remove-tail` | `judge` |
| D1 | `writer-judging.11` | a proposal Raft drops keeps its log-end changes | scripted `transfer-drop`: a leader transfer starts, then a write is proposed | `judge`, `gain` |

**The stream plants that apply here.** Those of models/call-stream that a seeded run can show. Each applies to the stream options named; the run picks them by the option under test.

| Id | Breaks | The mistake | Applies to | Schedule | Must be caught by |
|---|---|---|---|---|---|
| s01 | `stream-numbers.14` | no rechain after `unknown` | all | `links`; scripted `call-unknown` | `finish` |
| s02 | `stream-numbers.14` | rechain names one number too far back | all | `links`; `call-unknown` | `calls`, `streams` |
| s03 | `stream-numbers.5`; `new:call.end` under K-b | the number kept only in memory, with no take or end record | all | `tail`; scripted `late-hand-in` | `judge`, `append`, `calls`, `streams`, `finish` |
| s04 | `stream-numbers.12` | a hand-in carries the call's stream and number | all | `calls` | `judge`, `calls`, `streams` |
| s08 | `new:client.wait` | the C1 client does not wait | C1 | `calls`; scripted `call-behind` | `order` |
| s09 | `stream-numbers.15` | the first form: a run's asks go in the session's own stream, and pass the wait or hold only if made inside the waiting call's own handler | C1, K-a-gap, K-a-hold | `calls`; scripted `chain`, `nest-pipe`, `nest-cross` | `finish` |
| s10 | `stream-numbers.8`, under which the model's `new:call.table` is read too | a repeat answered from an entry not committed | all | `tail`; `call-unknown` | `answers`, `calls` |
| s11 | `new:call.cancel` | no cancel rule; only if models/call-stream shows cancel needed | K-b forms | `links` | `streams`, `finish` |
| s12 | `new:hold.drop` | held asks kept across a lost leadership | forms that hold | `tail` | `finish` |
| s13 | `stream-numbers.15` | no run stream and no exemption | all but K-a with C0 | `calls`; scripted `nested` | `finish` |
| s14 | `stream-numbers.12` | the slot leader's stream counter not built again at a gain | all | `tail`; scripted `leader-stream` | `judge`, `gain`, `streams` |
| s15 | `writer-judging.10` | a call answered at its handler's end, before its writes commit | all | `calls` | `calls`, `answers` |
| s17 | `route-forward.3` | a relay answers `retry`, not `unknown`, when its forward gets no answer, so a call a leader took is sent again | K-b forms | `links` | `calls` |
| s19 | `stream-numbers.16` | no `retry`: a later ask is taken while the run is live | K-a-gap | `calls`; `call-behind` | `order` |
| s20 | `new:call.hold` | no hold: a later ask is judged while the run is live | K-a-hold | `calls`; `call-behind` | `order` |

Not here: s05 (a retry is slice 4, and this world has none); s06 and s18 (slice 1 sends no copy of a call a leader took, so no copy of a running call arrives and no call is answered `skipped`; models/call-stream's resend runs show them); s07 (it is X4 here).

*(2026-12-13: the words "no call is answered `skipped`" in the line above are not true; reading E11's dated paragraph says what the record shows. A call no leader took is answered `skipped` when a late copy of it comes at or below the mark. What holds, and what keeps s06 and s18 out, is the first half: no copy of a call a leader took is sent, so no copy of a running call arrives.)*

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

**`call-behind`**, the stream pick's tie-break path, written now: a client calls `two` on partition `p` (write `p`, await its commit, write `p` again), then sends a plain write to `p`, then one to `q`, another partition of the same slot, all made in one turn. The dials are fixed now: seed 1, no fault, no loss, 1 tick of delay each way, heartbeat 1, the stand-in takes every tick and runs one handler step a take, a copy refused `gap` or `retry` sent again after 1 tick, client timeouts off. For each of the two plain writes it records the copies the client sent, the commits on its group between its issue and its answer, and the ticks between them. Its **cost** is the copies less 1 plus the commits less 1, summed over both writes. models/call-stream's second tie-break reads it.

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

| File | What it is |
|---|---|
| [crates/sim/src/lead.rs](../../crates/sim/src/lead.rs) | the world, the trait a copy's path plugs into, the configurations, the plants and the counters |
| [crates/sim/src/lead_path.rs](../../crates/sim/src/lead_path.rs) | the model's path |
| [crates/sim/src/lead_plain.rs](../../crates/sim/src/lead_plain.rs) | the plain model, which shares no code with the path |
| [crates/sim/src/lead_monitor.rs](../../crates/sim/src/lead_monitor.rs) | the monitors |
| [crates/sim/src/lead_client.rs](../../crates/sim/src/lead_client.rs) | clients, relays and each server's own session |
| [crates/sim/src/lead_script.rs](../../crates/sim/src/lead_script.rs) | the handlers, the stand-in main thread and the 21 scripted scenarios |
| [crates/sim/src/exec.rs](../../crates/sim/src/exec.rs), [net.rs](../../crates/sim/src/net.rs) | the executive's additions: client endpoints, their own loss chance, `crash_now`, `cut_now`, `restart_now`, a cut of a server's links to other servers only, and the tick |
| [crates/sim/tests/rules.rs](../../crates/sim/tests/rules.rs) | the test that the plain model shares no code with the path, and its self-test |
| [crates/sim/tests/writes_only_page.rs](../../crates/sim/tests/writes_only_page.rs) | the test that the simulator's writes-only lists (minima, scripts, stage-B plants) are the ones this page writes out, and its self-test |
| [crates/sim/tests/kernel_plants_page.rs](../../crates/sim/tests/kernel_plants_page.rs) | the test that the kernel's plant rows, writes-only and with calls, are the ones this page and the kernel's design write out, and its self-test |
| [crates/sim-run/src/main.rs](../../crates/sim-run/src/main.rs) | the runner's modes: `lead`, `lead-sweep`, `lead-cover`, `lead-plants`, `lead-scripts`, `lead-path`; and for the kernel's record with calls `lead-scripts-read`, which reads a scripts' run as that record reads it |
| [run.sh](run.sh) | runs it all for the options named: scripts, the sharded sweep, coverage, plants, the path, the pick's deep sweep; `HEAL` writes a run at another heal to `results/heal-<N>/`; `WRITES_ONLY=1` runs the writes-only reading on the model's path into `results/writes-only-model/`, and with `CORE=kernel` on the kernel's path into `results/writes-only-kernel/`; `CORE=kernel` with calls, for `kag-c0` and `ka-c0` alone, runs the kernel's record into `results/kernel/` |
| [results/](results) | `runs.txt`, `plants.txt`, `cover.txt`, `path.txt`, and `heal-400/` with the same four for the runner-up at a heal of 400; `writes-only-model/`, the model's writes-only baseline (2026-12-03), with `runs.txt`, `plants.txt`, `cover.txt`, `scripts.txt` (every line of its scripts' run) and a README that names its commands and its times; `writes-only-kernel/`, the kernel's writes-only record, with the same files; `kernel/`, the kernel's record with calls (2026-12-07), with `runs.txt`, `cover.txt`, `plants.txt`, `path.txt`, `scripts.txt`, a README that names its commands, its time and what it gave, and `table-dial-1000.txt`, the table dial's check run again on the model's path over seeds 1 to 1,000 of each configuration for each option (the 16,000 seeds of the two options' sweeps, not the deep sweep's 20,000), which judges nothing; `table-dial.txt`, the table dial's check for the stage-D reading (2026-12-07) |

## Results

Run on 2026-11-30 and 2026-12-01, on one box with 4 cores that the call-stream runs shared. The stream options are the ones models/call-stream's reading names: the pick **`ka-c1`** (K-a with the client wait C1), the runner-up **`kbg-c0`** (K-b-gap with C0), and the control `ka-c0` *(checked: models/call-stream, "Results")*. The record is in [results/](results): [runs.txt](results/runs.txt) (the scripts' last lines, every red seed, and per option and configuration its sweep and `order` lines), [plants.txt](results/plants.txt), [cover.txt](results/cover.txt) and [path.txt](results/path.txt). A second recorded run, for the runner-up alone at a longer heal, is in [results/heal-400/](results/heal-400), with the same four files. A check called *scratch* below was run outside the record.

The ids in brackets name the run's notes: E1 to E15 and D12, D13, D16 are decisions taken on findings during the run; B2 to B6 and B-fix, B-check, B6C are findings of the builder and of the checks that read each step.

### In short

- **The pick `ka-c1` stands.** It is green on all 8,000 seeds and on the deep sweep's 20,000. Its `order` count after a definite answer is 0 everywhere. Every plant that applies is caught (35 of 35), and every minimum is met (33 of 33) *(checked: results/)*.
- **The runner-up `kbg-c0` is red at the page's heal, on `calls` only, by a slow drain.** At the page's 200 calm ticks, 169 of the 1,000 `calls` seeds do not settle; the longest needs 388 *(measured)*. Nothing is stuck and no monitor fires. At a heal of 400 it is green on all 8,000 seeds, with 34 of 34 plants and 33 of 33 minima *(checked: results/heal-400/)*.
- **The control `ka-c0`** is green on all 8,000 seeds. Its `order` monitor counts breaks after a definite answer in every configuration (90,992 in `calls`), so the monitor can see a break *(checked)*.
- **The cost behind a call** on `call-behind`: `ka-c0` 0, `ka-c1` 3, `kbg-c0` 10, `kag-c0` 12 *(measured)*.
- The path, as built, needs facts the spec does not state yet: G1 to G4, the dropped proposal, and a key on every record with no change (below).

### What ran

`OPTIONS="ka-c1 kbg-c0 ka-c0" JOBS=2 sh models/leader-path/run.sh`, at the page's heal of 200 calm ticks, took 4,154 s and ended `FAILED leader-path`, only from `kbg-c0`'s slow seeds, kept as found. `OPTIONS=kbg-c0 DEEP=0 HEAL=400 JOBS=2 sh models/leader-path/run.sh` took 927 s and ended `ok leader-path` *(measured)*. Both used the same runner, byte for byte *(checked: the runner's hash)*.

| | `ka-c1` (the pick) | `kbg-c0` (the runner-up) | `ka-c0` (the control) |
|---|---|---|---|
| scripted scenarios, with no plant and with each plant that names one | 54 of 54 | 50 of 50 | 49 of 49 |
| seeds 1 to 1,000 of the 8 configurations | 8,000, 0 red | 7,009, 2 red: `calls` stopped at seeds 5 and 16 | 8,000, 0 red |
| the same at a heal of 400 | | 8,000, 0 red | |
| the deep sweep: seeds 1,001 to 11,000 of `tail` and `links` | 20,000, 0 red | | |
| planted mistakes that apply | 35 of 35 | 34 of 34 (the same at 400) | 32 of 32 |
| every monitor compared where its row says | yes | yes | yes |
| coverage minima | 33 of 33 | 24 of 33 (`calls` stopped); 33 of 33 at 400 | 33 of 33 |
| `call-behind` cost | 3 | 10 | 0 |

*(checked: results/runs.txt, plants.txt, cover.txt, path.txt and heal-400/)*. Each red seed stops only its configuration's shard. The record ran each configuration in two shards, so `calls` shows the first red seed of each: 5 and 16. Run whole, 169 of the 1,000 `calls` seeds are red at the page's heal, all by `finish` (B6C-2) *(measured, scratch)*.

The 21 scripted scenarios pass with no plant for all three options, `cross-trees` included: with run streams, or with nothing that waits, no ring of waits forms *(checked: the scripts' lines)*.

P2's runs give the same bytes as before the model was added: `sim-run seeds 1 1000` and `fresh 1 1000` match the files kept from before, byte for byte *(checked)*. The plain model shares no code with the path, and the test that says so is shown to bite *(checked: crates/sim/tests/rules.rs)*.

**Per configuration**, seeds 1 to 1,000 (the deep sweep: 1,001 to 11,000). "Heal" is the longest heal in calm ticks. An `order` break is counted as a pair of one writer's asks to one partition whose changes landed out of the order made; the first count is after a definite answer, the second after an answer that is not definite. The earliest break is given as (seed, tick).

| Configuration | `ka-c1` heal | `ka-c1` `order` | `kbg-c0` heal | `kbg-c0` `order` | `ka-c0` heal | `ka-c0` `order` (counted only) |
|---|---|---|---|---|---|---|
| `base` | 111 | 0; 792 (115, 93) | 167 | 0; 0 | 103 | 39,987 (107, 25); 7,696 |
| `lag` | 111 | 0; 697 (484, 109) | 190 | 0; 0 | 107 | 38,218 (35, 33); 9,803 |
| `tail` | 109 | 0; 64 (98, 111) | 148 | 0; 0 | 107 | 4,208 (20, 28); 1,544 |
| `cut` | 109 | 0; 222 (646, 115) | 166 | 0; 0 | 104 | 17,817 (92, 26); 4,784 |
| `links` | 47 | 0; 8,343 (914, 32) | 60 | 0; 0 | 48 | 105 (147, 28); 24,406 |
| `calls` | 153 | 0; 662 (870, 93) | red at 200; 388 at 400 | 0; 0 (at 400) | 117 | 90,992 (105, 22); 20,534 |
| `free` | 113 | 0; 945 (212, 93) | 162 | 0; 0 | 109 | 40,716 (20, 24); 7,872 |
| `listen` | 109 | 0; 976 (476, 91) | 177 | 0; 0 | 102 | 41,800 (512, 24); 7,551 |
| deep `links`, 10,000 seeds | 61 | 0; 84,016 (3772, 30) | | | | |
| deep `tail`, 10,000 seeds | 114 | 0; 540 (10599, 94) | | | | |

*(measured: results/runs.txt, results/heal-400/runs.txt)*. `ka-c1`'s monitor checked 13 to 24 million pairs a configuration, and 239 and 212 million in the deep sweep. At the page's heal, `kbg-c0`'s seven green configurations give the same digests as at a heal of 400 or 1,000: a longer heal changes no seed that settles within 200 *(checked)*.

### The pick, by the page's six conditions

1. **Green on all its seeds, the deep sweep included: met.** 8,000 seeds, 0 red; deep 20,000 seeds, 0 red *(checked: results/runs.txt)*.
2. **`order` after a definite answer 0 in every seed: met.** 0 in all eight configurations and in both deep sweeps *(checked)*.
3. **The count after `unknown` recorded, a number a thousand seeds with the shortest seed: recorded.** From 64 (`tail`) to 8,343 (`links`) a thousand seeds; the earliest breaks are in the table above *(measured)*. `links` is highest because its 6 to 10 tick client timeouts tell most calls `unknown` while their runs go on *(reasoned)*.
4. **Every stream plant that applies is caught as the page says: met.** s01, s02, s03, s04, s08, s09, s10, s13, s14 and s15 are each first caught at seed 1 by a monitor of their row, and every scenario that names one fails at once *(checked: results/plants.txt)*.
5. **The call counters' minima are met: met.** 33 of 33 *(checked: results/cover.txt)*.
6. **The `call-behind` counts recorded for each option run on it: met** for the three options of the record. `kag-c0`'s line was measured before the record and checked again by hand with the record's runner; it is not in `results/path.txt` *(measured)*.

So the pick stands. models/call-stream passed it too, so no failure goes back into the TLA+ model.

### `call-behind`

The page's dials: seed 1, no fault, 1 tick of delay each way, the stand-in takes every tick, a copy refused `gap` or `retry` (named `busy` in this record) goes again after 1 tick, client timeouts off *(checked: the script against the page)*.

| Option | write to `p`: copies, commits, ticks | write to `q`: copies, commits, ticks | cost |
|---|---|---|---|
| `ka-c0` | 1, 1, 4 | 1, 1, 4 | 0 |
| `ka-c1` | 1, 4, 14 | 1, 1, 4 | 3 |
| `kbg-c0` | 4, 3, 13 | 4, 3, 13 | 10 |
| `kag-c0` | 4, 4, 13 | 4, 4, 13 | 12 |

*(measured: results/path.txt; `kag-c0` from the earlier runs, checked again)*. Why, tick by tick *(checked: a scratch timeline of all four)*: under `ka-c1` the write to `q` goes at once and is answered at tick 28, while the write to `p` waits in the client until the call answers at 34, goes at 35 and is answered at 38. Under `kbg-c0` the call is taken at 25 with no record; both writes are refused `gap` at 25, 28 and 31, taken at 34 and answered at 37. `kag-c0` waits the same way (`busy`, then `gap`), but its take record costs one more commit per write. In the step at 31 both forms judge the writes' copies before the hand-in that ends the run, so neither is favoured.

### Planted mistakes

**Every plant that applies is caught, first by a monitor of its row**, on its configuration and from seed 1: `ka-c1` 35 of 35, `kbg-c0` 34 of 34, `ka-c0` 32 of 32 *(checked: results/plants.txt)*. A catch counts only on a seed that is green without the plant (E13); no plant of any option needed a seed skipped. At a heal of 400, `kbg-c0`'s 34 lines are the same *(checked: results/heal-400/plants.txt)*. Each cell is the first monitor and the seed.

| Id | Breaks | Configuration | `ka-c1` | `kbg-c0` | `ka-c0` | Scenarios, and the monitor that fails each |
|---|---|---|---|---|---|---|
| M1 | `writer-judging.1` | `base` | judge, 1 | judge, 1 | judge, 1 | `lag-two-writes`: judge |
| M1o | `fold-all.2` | `base` | judge, 1 | judge, 1 | judge, 1 | `new-key-tail`: judge |
| M1p | `judged-writes.4` | `base` | judge, 1 | judge, 1 | judge, 1 | `remove-tail`: judge |
| M1s | `slot-sequence.1` | `base` | judge, 1 | judge, 1 | judge, 1 |  |
| M1m | `stream-numbers.4` | `links` | judge, 1 | judge, 1 | judge, 1 |  |
| M2 | `writer-judging.5` | `tail` | gain, 1 | gain, 1 | gain, 1 | `gain-fold`: gain |
| M2c | `writer-judging.5` | `tail` | gain, 1 | gain, 1 | gain, 1 | `gain-fold`: gain |
| M2t | `writer-judging.5` | `tail` | gain, 1 | gain, 1 | gain, 1 | `gain-fold`: gain |
| M2r | `writer-judging.5` | `cut` | gain, 1 | gain, 1 | gain, 1 | `cut-and-replace`: gain |
| M3 | `row-store.9` | `cut` | rows, 1 | rows, 1 | rows, 1 | `cut-and-replace`: rows |
| M4 | `row-store.7` | `free` | rows, 1 | rows, 1 | rows, 1 | `remove-add-write`: rows |
| M5 | `writer-judging.9` | `calls` | judge, 1 | judge, 1 | judge, 1 | `sell-race`: judge |
| M6 | `row-store.3` | `listen` | reads, 1 | reads, 1 | reads, 1 | `read-between`: reads |
| M7 | `row-store.4` | `listen` | mirror, 1 | mirror, 1 | mirror, 1 | `listen-window`: mirror |
| X1 | `row-store.1` | `base` | judge, 1 | judge, 1 | judge, 1 | `new-key-tail`: judge |
| X2 | `row-store.1` | `base` | rows, 1 | rows, 1 | rows, 1 | `new-key-tail`: rows |
| X3 | `writer-judging.5` | `cut` | gain, 5 | gain, 1 | gain, 3 | `cut-and-replace`: gain |
| X4 | `new:hand.late` | `calls` | judge, 3 | judge, 1 | judge, 1 | `late-hand-in`: judge |
| X5 | `writer-judging.2` | `base` | answers, 1 | answers, 1 | answers, 1 | `answer-timing`: answers |
| X6 | `writer-judging.3` | `tail` | answers, 1 | answers, 1 | answers, 1 | `answer-timing`: answers |
| X7 | `fold-all.1` | `base` | rows, 1 | rows, 1 | rows, 1 | `field-97`: rows |
| G1 | `writer-judging.1` | `base` | judge, 1 | judge, 1 | judge, 1 | `remove-tail`: judge |
| G2 | `judged-writes.4` | `base` | judge, 1 | judge, 1 | judge, 1 | `remove-tail`: judge |
| G3 | `judged-writes.3` | `base` | judge, 1 | judge, 1 | judge, 1 | `remove-tail`: judge |
| D1 | `new:proposal.drop` | scripted only | scenario | scenario | scenario | `transfer-drop`: gain |
| s01 | `new:number.rechain` | `links` | finish, 1 | finish, 1 | finish, 1 | `call-unknown`: finish |
| s02 | `new:number.rechain` | `links` | streams, 1 | streams, 1 | streams, 1 | `call-unknown`: streams |
| s03 | `new:call.take`; `new:call.end` for kbg-c0 | `tail` | judge, 1 | judge, 1 | judge, 1 | `late-hand-in`: judge |
| s04 | `new:hand.stream` | `calls` | judge, 1 | judge, 1 | judge, 1 |  |
| s08 | `new:client.wait` | `calls` | order, 1 |  |  | `call-behind`: order |
| s09 | `new:run.stream` | `calls` | finish, 1 |  |  | `chain`, `nest-pipe`, `nest-cross`: finish |
| s10 | `stream-numbers.8` | `tail` | answers, 1 | answers, 1 | answers, 1 | `call-unknown`: answers |
| s13 | `new:run.stream` | `calls` | finish, 1 | finish, 2 |  | `nested`: finish |
| s14 | `new:hand.stream` | `tail` | judge, 1 | judge, 1 | judge, 1 | `leader-stream`: judge |
| s15 | `writer-judging.10` | `calls` | answers, 1 | answers, 1 | answers, 1 |  |
| s17 | `route-forward.1` | `tail` |  | calls, 37 |  |  |

Which plants apply, by the page's "Applies to" *(checked: counted by hand against the page)*: the 25 path plants (M1 to M7 with their letters, X1 to X7, G1 to G3, D1) to all three; s01, s02, s03, s04, s10, s14 and s15 to all three; s08 and s09 to `ka-c1` (C1); s13 to the two that are not K-a with C0; s17 to `kbg-c0` (a K-b form). s11 applies to none: its row says "only if models/call-stream shows cancel needed", and it did not. s12, s19 and s20 belong to options not run here. s05, s06, s07 and s18 are not here, as the page says.

Notes on the catches:

- **s03 and s04 have K-b forms.** Under `kbg-c0`, s03 moves the mark at the run's end in memory, with no end record, and s04 takes the first hand-in under the call's own number, as `CallStream.tla`'s s04 does. s04's K-a form does nothing under K-b, since the call's number is not in the log until its end record. That was found only by E13: before it, s04's one catch under `kbg-c0` was at seed 5 of `calls`, a seed red with no plant (below).
- **s17 runs on `tail`, not the page's `links`.** On `links` it was first caught by `answers`, outside its row; that was a slip in the monitor, fixed with a test. After the fix, `links` did not catch it in 200 seeds: its 6 to 10 tick call timeouts end a call before a leader change can come between, and only at a new leader does a second copy start a second run, since the table of running calls makes it wait at the same leader. On `tail` it is caught by `calls` at seed 37 (two runs, at servers 2 and 1, in terms 2 and 3). A schedule fix under the page's rule; the row's monitor is unchanged *(checked: the plant runs, and a scratch count of the table's waits, B6C-4)*.
- **s09 and s13** are caught by `finish` on seeded `calls` once a server session's ask to its own server goes in with no deadline (E5): at seed 1, but s13 under `kbg-c0` at seed 2. Each is a real stall: under `ka-c1` and `kag-c0`, seed 1 still does not settle with a 1,000-tick heal *(measured, scratch, on the build before the record)*.
- **The scenarios.** Each plant that names a scenario fails it at once, with a monitor of its row *(checked: results/plants.txt)*.

### Coverage

Every minimum is met for the pick and the control, and for the runner-up at a heal of 400 *(checked: results/cover.txt, results/heal-400/cover.txt)*. Counters count asks made, not copies sent.

| Counter | Configuration | Minimum | `ka-c1` | `kbg-c0` | `ka-c0` |
|---|---|---|---|---|---|
| gains whose fold was not empty | `tail` | 300 | 11,437 | 11,049 | 11,153 |
| tails cut by a former leader | `cut` | 100 | 1,987 | 1,901 | 1,970 |
| leaderships won again by a copy that cut its tail | `cut` | 30 | 461 | 493 | 490 |
| earlier-term entries applied from bytes on a leader | `tail` | 300 | 21,938 | 19,661 | 21,053 |
| judgements where a key's log-end version differs from its applied one | `base` | 1,000 | 502,095 | 571,936 | 582,549 |
| judgements of keys found only in the overlay | `base` | 200 | 107,277 | 125,247 | 118,405 |
| removes of nothing | `base` | 100 | 11,477 | 12,001 | 11,987 |
| field writes to a row not there, refused | `base` | 50 | 17,638 | 19,485 | 19,014 |
| guards on a key never written | `base` | 50 | 94,596 | 99,928 | 100,173 |
| stale-guard conflicts | `base` | 100 | 29,212 | 32,028 | 32,024 |
| repeats waiting on tail entries | `links` | 50 | 446,240 | 482,774 | 469,101 |
| gap refusals | `links` | 50 | 1,238,231 | 1,374,607 | 1,277,350 |
| applies from parts on a leader | `base` | 10,000 | 376,900 | 298,537 | 355,333 |
| late copies answered as repeats | `links` | 100 | 1,226,742 | 1,303,264 | 1,271,078 |
| relayed asks whose forward got no answer, answered unknown | `links` | 10 | 116,290 | 129,435 | 120,364 |
| calls answered unknown while their handler still ran | `links` | 20 | 53,791 | 52,918 | 56,122 |
| call copies answered no-leader, then taken by another server | `links` | 10 | 3,984 | 4,071 | 4,078 |
| rechains | `links` | 50 | 153,849 | 165,550 | 159,162 |
| calls | `calls` | 5,000 | 778,899 | missed; 755,277 at a heal of 400 | 787,978 |
| late hand-ins dropped | `calls` | 20 | 2,479 | missed; 2,356 at a heal of 400 | 3,341 |
| nested calls finished | `calls` | 100 | 81,338 | missed; 60,541 at a heal of 400 | 84,318 |
| nested chains through the other group finished | `calls` | 50 | 23,277 | missed; 17,197 at a heal of 400 | 24,239 |
| root calls | `calls` | 200 | 61,503 | missed; 61,410 at a heal of 400 | 61,426 |
| handler writes to the other group | `calls` | 200 | 39,554 | missed; 29,115 at a heal of 400 | 41,612 |
| asks made behind an unanswered call of the same writer to the same partition | `calls` | 200 | 1,274,297 | missed; 1,321,105 at a heal of 400 | 1,214,501 |
| asks made behind an unanswered call of the same writer to another partition of the same slot | `calls` | 200 | 589,445 | missed; 551,110 at a heal of 400 | 631,213 |
| calls answered ok, then a later ask of the same writer to their partition committed after a leader change in that group | `calls` | 10 | 60,097 | missed; 33,764 at a heal of 400 | not required (under test) |
| places given to another key | `free` | 100 | 270,195 | 277,569 | 288,512 |
| places held back because a judged record named them | `free` | 10 | 26,542 | 27,094 | 32,034 |
| reads between takes | `listen` | 10,000 | 1,578,959 | 1,442,598 | 1,473,369 |
| notices taken with a listener | `listen` | 10,000 | 2,854,470 | 2,986,281 | 3,095,349 |
| windows with two records on one row | `listen` | 100 | 237,963 | 207,139 | 210,630 |
| proposals Raft dropped | `transfer-drop` | 1 | 1 | 1 | 1 |
| the control's order count after a definite answer | `calls` | 1 | | | 90,992 |

The control also meets its own check against a vacuous pass: its `order` count after a definite answer in `calls` is 90,992, not 0 *(checked)*. Every monitor compared something in every configuration its row names, for all three; this check leaves out `raft` (I5) and `finish`, which runs on every seed by its build (B6C-6) *(checked: the "monitors" lines)*.

### Each kind of failure, told in words

The record's only red seeds are `kbg-c0`'s on `calls`. Each was replayed by its seed, as the page says.

- **`finish`, `kbg-c0`, `calls` seed 5: "not settled after 200 calm ticks: client 5 ask 578 has no last answer".** Ask 578 is a `chain` call, number 141, made at tick 367. From tick 500 on it is refused `gap` every 3 ticks: its number before, 140, is above the leader's mark for its stream in that slot. The mark climbs one call at a time (118, 120, 121, 124, 125, 129, 130, 131, 138, 139), each step a call's end record or the writes behind it. The ask is taken at tick 594, and its end record goes in at 611; it is answered `ok` a few ticks later. At tick 600, where the page's heal ends, 15 asks of that slot are still open; the last answers at about tick 650. With a heal of 600 or 1,000 the seed settles after 251 calm ticks, with the same events and trace hash at both heals and every monitor on *(checked: the replay, scratch)*. Seed 16 is the same story (ask 558, a `nest` call, refused `gap` 70 times; it settles after 262 calm ticks).
- **The pick's `order` breaks after an answer that is not definite.** Recorded, as the page says, and judged nothing. The earliest in seeds 1 to 1,000 is at tick 32 of `links` seed 914; in the deep sweep, at tick 30 of `links` seed 3772 *(measured)*. They are the order after `unknown`, which models/call-stream's `O1All` shows for `ka-c1`: a link loss ends the client's wait while the call's run still runs, so a write behind the call can land before the call's own change *(reasoned, from that page's trace)*.
- **The control's `order` breaks after a definite answer**, from tick 22 of `calls` seed 105 *(measured)*. K-a with C0 takes a write behind a call while the call's run is live, as models/call-stream's `ka-c0` trace on `core` shows *(reasoned)*.
- **The first record's false catch.** In the first record, before E13, s04 under `kbg-c0` was "caught" by `finish` at seed 5 of `calls`, outside its row; seed 5 is red with no plant. E13 refused that catch, which showed that s04's K-b form was not built; it was built, with a test that fails on the path without it, and every run was made again *(checked)*.

### The runner-up's slow drain, and what it shows

**What happens** *(measured, scratch, with a heal of 1,000)*:

- Over seeds 1 to 1,000, all 8,000 seeds of `kbg-c0` are green at a heal of 1,000. Only `calls` needs more than 200 calm ticks: in 169 seeds, with a median of 143, a 90th of 226, a 99th of 293 and a longest of 388 (seed 667). The other seven configurations stay at or under 190 (`lag`).
- For the same `calls` seeds, `ka-c1` has 0 seeds over 200 (longest 153) and `kag-c0` has 5 (longest 267).
- At the heal's start in seed 5, client 5 has 205 asks open over its 4 slots, with 11 to 22 calls in one slot. Of those 205, 197 end with a definite answer and 8 `unknown`.
- A call holds its slot from take to answer: `sell` and `empty` 6 to 7 ticks, `other` 10 to 12, `two` 12, `nest` and `nest2` 14 to 16, `chain` 21 to 22; about 11 ticks a call by the `calls` mix. In seed 5, client 5 asked slot 2 for a call every 8 ticks.

**Why** *(reasoned from the rules, and checked by the replay)*. Under K-b-gap the take logs no number. So every later ask of the writer to the slot (5 partitions) names a number above the running call's and is refused `gap` until the call's end record is in the log end. A writer's calls to one slot run one at a time, and a slot asked for more call time than it has builds a queue in 400 ticks that takes longer than 200 to drain. `kag-c0` logs the call's number at once, so asks to the slot's other partitions go on until the writer's first later ask to the call's own partition is refused `busy`; then the slot waits too. `ka-c1` holds only same-partition asks, in the client and unnumbered, and those fail `timeout` at the call timeout. On seeds 1 to 200, the busiest slot at the heal's start holds about the same backlog under all three (66, 62 and 47 open asks; 17.5, 16.5 and 14.5 open calls, for `kbg-c0`, `kag-c0`, `ka-c1`), but drains at about 8.9, 6.8 and 6.5 calm ticks an open call *(measured, scratch)*.

**What it shows.**

- It is not a stall: given more calm ticks, every ask gets its last answer and every monitor stays quiet.
- It is not a mistake of the path, the plain model or the spec: every refusal is what the take rule says, and K-b-gap's rule is that a call's number counts only at its end.
- It matters only if `kbg-c0` becomes the pick. Then the page's 200 calm ticks, or the load the `calls` configuration puts on one slot, would need a decision.
- It is a real cost of K-b-gap under load: a long call holds back every later ask of its writer to the whole slot, not only to its partition. models/call-stream's card names it for the runner-up.
- How a call's timeout is counted moves it. The model's C0 client starts a call's timeout again at each copy, so a call refused `gap` again and again never times out (ask 578 waited 227 ticks against a 60 to 80 tick timeout). With the deadline counted from when the call was made (`error-shape.3`: "a call with no definite answer within its timeout"), `calls` is green at a heal of 200 for `kbg-c0` (longest 139), `kag-c0` (113) and `ka-c1` (110), but many more client calls end `unknown`: `kbg-c0` 897 a thousand, `kag-c0` 844, `ka-c1` 691, and 55 more of `ka-c1`'s fail `timeout` unsent *(measured, scratch)*. With the model's client, which restarts a call's timeout at each copy, the same counts are 789, 760 and 351 *(measured, scratch)*. The model's C1 client already counts a held ask's timeout from when it was made. **Decided after the run (E14):** the spec stays as `error-shape.3` writes it, a timeout per call, and slice 4, which builds that rule, tests it so. The model is not changed: the change moves every option's runs, and it moves no step of the pick (`ka-c1` is green either way). Read both ways, the kernel forms pay for running a writer's calls to a slot one at a time: per copy as a slow drain, per call as more calls told `unknown`.

### Time

The record took 4,154 s with two processes, and the run at a heal of 400 took 927 s *(measured)*. The page guessed 10 to 25 minutes for the 24,000 seeds on 4 cores. The record held more: the 20,000 deep seeds, the plants and the scripts, on half the cores, on a shared box. For scale: `ka-c1`'s `calls` and `tail`, 2,000 seeds, took 420 s in one process *(measured, scratch)*.

### Readings taken where the page was silent or wrong

Each line: the reading, then why. The page above is not changed.

**Decisions on the findings**

- **E1 (B2).** A field remove of a row not there is read as G2, a remove of nothing. A fourth spec gap, **G4**. Why: the page names only a field write (G3) and a whole-row remove (G2); `data` 5's field remove of a key that is not live does nothing.
- **E2 (B3).** At a lost leadership (E9) the copy drops the overlay, the parts, the open batch and the log-end stream table; at a gain (E8) it resets the places' log-end facts, the sequences, the marks and the time. Why: ROWSTORE part 6 allows either moment, and with both resets M2r and X3 each hide the other and cannot be seen.
- **E3.** Taken as built:
  - B3: X7's count runs on across a copy's restarts (one life applies fewer than 97 field writes from bytes); the judge compares the position stamped on every record, a number with no change included; the gain view holds the stream table's answers; `cut-and-replace` loses every client message while A is cut, writes B's records as server code, and makes A lead again by a leader transfer, which M2r and X3 need and the page's text does not say; asks made in one turn leave in one frame per server (`write-surface.13`), and after `gap` every lower waiting number goes again (`stream-numbers.6`, "from the first lost one"); each server's clock is the tick plus 0 to 30 by the seed, so a new leader's clock can be behind; a first send's refusal stays out of the log and its number becomes a hole, a resend's refusal is a logged number with no change, both answered once their judged log end commits; the plain judge keeps its own log end while the commit point, last index and term stay the same, which by log matching equals a fold from scratch.
  - The B3 check: `tail`'s trigger reads "some follower has A below its last index" as the follower's own last index, the only reading that adds a condition; the heal stays at the page's 200, since the long heals came from a client slip, not a short heal.
  - B5: under C1 an ask waiting in the client past its deadline fails `timeout`, unsent and unnumbered, as models/call-stream's world `part` has it; else queues on a hot room never drain. A refused hand-in its handler did not await does not change the call's answer: `ok` once the run's logged records commit. The dials the page leaves open: call timeouts 60 to 80 ticks (`links` 6 to 10), reads on the tick before each take, hand-ins in order, `call-behind`'s hand-in 1 tick late, root calls run `sell`, `two`, `other`, `empty` or `throw`. `two` writes `p` twice in `call-behind`, as its text says, and another row of the same slot elsewhere, as the handler list says. s19's row reads `judge` (E8).
  - The B5 check's fixes: the `order` monitor checks every definite answer again at the end of the seed (in `lag` the early check alone missed 13.5 % of the control's breaks); a waiting ask's deadline is the call timeout for writes and calls alike; the `calls` monitor follows a run's writes to the other group; `OtherOnce` is counted (0 here: no call runs twice); a hand-in carries its call's writer and partition.
- **E4 (B3 check).** `current` (I6) is not widened to conflicts answered later from a kept answer. Why: `rows` and the plain comparison cover them.
- **E5 (B5).** A server session's ask to a partition its own server leads goes straight to that kernel, with no deadline: it cannot be lost, and it ends with its server. The deadline starts only if the ask goes over the network. Clients are unchanged. Why: every session's call timeout turned a wait cycle into `unknown`, so `finish` could not see s09 or s13 on seeded `calls`. Read so (B-fix): "no deadline" also covers a direct write's background resend timer; a server session's ask waiting under C1 never fails `timeout`; a root call, which has no partition, keeps its deadline. After it, s09 and s13 are caught by `finish` on seeded `calls`, at seed 1 (s13 under `kbg-c0` at seed 2).
- **E6 (B5).** A dropped proposal also drops the calls whose hand-in it held: they answer `unknown`. Added to the dropped-proposal gap.
- **E7 (B5).** The model's free list keeps a freed key's remove version for the guard. The free list exists in the model only.
- **E8 (B5).** s19 and s20 are first caught by `judge`. The page's own rule says a row includes `judge` wherever the plain model holds the rule the plant breaks, and the plain model holds `call.busy` and `call.hold`. So the two rows as written broke that rule; reading them with `judge` applies it and is not a widening. A slip of the page. (s19 was caught so for `kag-c0` before the record; neither applies to the options of the record.)
- **E9 (B5 check).** A relay waits for a call copy as long as a client's call timeout of the configuration, not the 10 ticks it waits for a write, so a relayed call can end `ok`. Recorded, on the build before the reading below: relayed calls answered `ok`: control `base` 1,378, `calls` 5,334, `links` 406; `ka-c1` `calls` 12,188. Calls with a row told `unknown`, a thousand that ended (all sessions; clients only): `base` 447, 522; `calls` 536, 657; `links` 827, 946; `ka-c1` `calls` 304, 351; on 100 control seeds `tail` 908, 929, `cut` 742, 794, `lag` 532, 604 *(measured)*. Calls lost to a server that is down stay lost: slice 1 has no resend. Before E9, about two thirds of the control's client calls in `calls` ended `unknown`, nearly all at their timeout (B5 check).
- **E9 as read in the record (B6C-3).** The relay draws its wait from the configuration's call timeouts, once per copy, as a client draws its own; the build before waited the longest. It changes every option's runs, all made again in the record, and it is what lets s17 be seen.
- **E10 (B5 check).** s09 for `kag-c0` gets its faithful form: a field naming the call an ask was made in, read by both the path's and the plain model's busy check. (Not in this record: `kag-c0` ran only `call-behind`.)
- **E11 (B5 check).** No call is ever answered `skipped` in this world, and the `calls` clause on `skipped` is not built: no copy of a taken call is sent again here. models/call-stream's `Definite` counts `timeout`; no result moves.
- **E11 as the kernel's record reads it (2026-12-13).** The first sentence above is not true, and it was not true of the model's own path either. A call is answered `skipped` in this world when a late copy of it comes at or below its stream's mark and no judge ever took the call: the client told itself `unknown` at the call's deadline, the number became a hole (`stream-numbers.14`), a later write passed the hole, and the late copy is then a repeat with no answer kept (`stream-numbers.8`). The kernel's record holds 357 such answers ("Results: the kernel's record with calls, as run"). The model's path gives them too *(counted with a print added outside the repo, the table on, seeds 1 to 1,000: under `kag-c0`, 55 in `lag`, 28 in `links`, 1 in `calls` and 0 in `base`; under `ka-c0`, 33, 24, 2 and 1)*. What holds is the second half: no copy of a call a leader took is sent again here. The `calls` clause on `skipped` stays not built, but not for the reason first given. As its row words it, "only for a number in the committed log and no live run", it would refuse those answers, whose numbers are holes that no record in a log holds, and the rules ask for exactly those answers. What the clause was for, a copy of a taken call answered `skipped`, is counted by the kernel's record: the second count of the frame's (m).
- **E12 (B2).** `data` 5's field write on a row whose whole value is a text spreads the text's characters into the row (`pathCopy('ab', ['x'], 1)` gives `{"0":"a","1":"b","x":1}`). It is the root form of NOTES 50's case and goes there. Both sides of the model keep a clean `{}`; the mix never makes a text row.
- **E13.** A plant's catch counts only on a seed that is green without the plant; a seed red without it is skipped and the next tried. Built into the plant runner, with a test that fails on the runner without it. No plant of any option needed a skipped seed. It found s04's missing K-b form (above).
- **E13's hunt has an end (2026-12-13, written before its code).** A skipped seed did not count toward the seeds tried, so a hunt that met only seeds red with the plant and red without it never ended *(seen at a review of the kernel's record with calls: with a mistake planted in the control's kernel every seed was red, and `lead-plants` ran for 17 minutes until it was stopped)*. Now a hunt skips at most as many seeds as it may try, 200 unless `--max` says otherwise. When it has skipped that many it ends, and its plant is not caught. This is stricter: a hunt that would have found its catch after more skipped seeds now fails. No recorded run skipped a seed, so no recorded line moves.
- **D12, D16.** models/call-stream writes neither the table of running calls nor the cancel rule. So s11 applies to no option here. The path and the plain model still hold both, as `CallStream.tla`'s lines switch them on (B6C-4). On clean seeds the table never acts: 0 waits on 900 seeds (seeds 1 to 100 of `calls`, `links` and `tail`, each option) *(measured, scratch)*. No record depends on it, but s17 does: with s17, 30 waits on 40 `links` seeds.
- **D13.** Neither model holds "a K-b kernel refuses a copy below a running call's number". Nothing in this world sends such a copy.
- **E15 (after the owner's answer).** A call's timeout runs per call: one draw per ask, its deadline counted from when the ask was made (for a server's own session, from its first copy over the network), never moved by a copy sent again. It supersedes E14's "the model is not changed". Why: V5-44 owes `kag-c0` run with the call timeout counted per call, as `error-shape.3` says.

**The builder's other readings and fixes**

- **B2.** The client's dials the page leaves open: a write's resend after 12 to 20 ticks (`links` 6 to 10), `no-leader` and a write's `unknown` sent again after 2 ticks, `moved`, `gap` and `retry` after 1. In `base` a relay's forward often goes unanswered (28 % of relays, mostly while followers still name a crashed leader; measured on the first skeleton of the world), so the `links` minimum for it is met many times over.
- **The B3 check's fixes.** The no-shared-code test had holes (a renamed import, code from a third file); it now refuses any module but `lead` and `num`, and any renamed import, in either file, and its self-test plants ten lines. The stale guard was one write in 100, not 50. The `answers` monitor checks its two timing clauses directly, not only through the plain model. `guard` also reads a guarded remove of nothing. After `gap` the client left the first lost number behind, against `stream-numbers.6`; fixed, which cut the longest heal from 166 to 38 calm ticks in `tail` and changed every run.
- **B-fix 1.** `kag-c0` was red on `calls` at the page's heal too, by the same kind of slow drain (5 of 1,000 seeds over 200 calm ticks, longest 267); it is not in the record.
- **B-check.** Once `kbg-c0` was the runner-up, it had to be built for every run, with its plants: done before the record. E5 and E9 change every configuration, so all eight were swept again in the record.
- **B6.** Built for the record: `kbg-c0` for every run; the table of running calls for every kernel; s03's and s04's K-b forms; s17 (a relay answers `retry`, and the client sends the same attempt again); counters per ask made; the earliest break of the `order` monitor; the sharded sweep and `lead-cover`; `run.sh`. The `answers` monitor's at-once check now leaves every repeat to the plain model's comparison, since a call's take or end record keeps `skipped` and a repeat's answer rests on that record; a test pins it. `late-hand-in` gained one step at its end, so the late call ends at a leader under K-b too; every option passes it clean.
- **B6: the shard reader.** The first record's `lead-cover` read a shard's last line, "FAIL lead sweep kbg-c0: 3502 seeds, 1 red", as a configuration; it now reads only the page's eight names, with a test that fails on both earlier readers.
- **B6: the heal dial.** `HEAL` sets the end-of-seed heal for a recorded run, written to `results/heal-<N>/`, never to `results/`, and never a new default. 400 is the longest heal at 1,000 (388), rounded up to a hundred.
- **B6C-1.** `lead-cover` never checked that the seeds add up: with a configuration left out or a shard cut short it still printed "ok". It now checks that each configuration asked for has all its seeds, unless a red seed stopped it, and that no other is there; `run.sh` passes the deep sweep's configurations and count. On the first record's shard files the fixed reader gives `results/cover.txt` line for line, so the record is unchanged.
- **B6C-2.** At the page's heal 169 of the 1,000 `calls` seeds are red for `kbg-c0`, not 2; the record names 2 because each shard stops at its first red seed. Seed 15 is red too (client 3, ask 568).
- **B6C-5.** A copy of a call whose run already ended in this term is a repeat. The path and the plain model answer it `skipped` from the stream table; `CallStream.tla`'s `Repeat` answers it `ok` from the run. Only s17 sends such a copy, and no plant's row reads that answer.
- **After the run (a check of card 0008).** `kbg-c0` ran with the cancel rule (`call.cancel`) on, as CallStream.tla switches it on, though the count leaves it unwritten. So its 0 breaks of the order after `unknown` are with that rule. With it off in both the path and the plain model, seeds 1 to 200 at a heal of 400 stay green, with 0 breaks after a definite answer, but the order after `unknown` breaks 2,814 times in `links`, 160 in `base` and 13 in `tail`, against `ka-c1`'s 1,680, 117 and 13 on the same seeds *(measured, scratch)*.
- **A red seed that is no one's mistake.** The page says the spec decides who is wrong: the path, the plain model or the spec. For `kbg-c0`'s seeds none is: it is a slow drain of a rule as written. So no fix and no new scenario were made; the seeds are kept as found, the drain is measured at a longer heal, and the record ends `FAILED leader-path` for them.

### After the owner's answer (2026-12-02)

Card 0008 asked the owner to choose. The owner chose `kag-c0`, the form where the server refuses a later ask while the call runs (V5-44), not this page's pick `ka-c1`: the ranking fixed before the run recorded the order after `unknown` but did not require it, and `kag-c0` keeps that order with as many new records. Owed on this page, before the stream is built: `kag-c0` run in full as the pick, by this page's reading, with the client's call timeout counted per call as `error-shape.3` says. With the timeout restarted at each copy, as the record ran, 5 of 1,000 `calls` seeds of `kag-c0` need more than 200 calm ticks *(measured, scratch)*.

**Run on 2026-12-02: the pick `kag-c0` stands under real Raft.** It meets all six conditions *(checked: results/)*. `OPTIONS="kag-c0 ka-c1 ka-c0" PATHS=kbg-c0 JOBS=2 sh models/leader-path/run.sh` took 42 min 17 s and ended `ok leader-path` *(measured)*. `ka-c1` is the second option: with `kag-c0` the pick, it is the first of the others in models/call-stream's order (cost 3, against `kbg-c0`'s 10) *(reasoned)*. `PATHS=kbg-c0` adds only `kbg-c0`'s `call-behind` line. This record replaces the earlier one in results/, and the run of `kbg-c0` below replaces results/heal-400/. So the tables and counts above, from "In short" to "Time", are the record before E15; its files are in the repo's history.

**What changed in the model (E15, in the readings above).** A call's timeout now runs per call, as `error-shape.3` says and V5-44 asks *(checked: crates/sim/src/lead_client.rs)*:

- Each ask draws one timeout, once. Its deadline counts from when it was made; for a server's own session, from its first copy sent over the network, which keeps E5.
- A call past its deadline is told `unknown`, both while its copy is out and while it waits to go again after `gap`, `retry`, `no-leader` or `moved`. Before, the deadline started again at each copy, and a call waiting to go again was never timed.
- An ask not yet sent at its deadline fails `timeout`. Under C0 none does, since a client sends an ask in the tick it is made *(reasoned, and checked by a scratch count)*.
- Not changed: a write, once sent, is sent again in the background until it has a definite answer; the relay's wait (E9) counts from the copy it holds; the path, the plain model and the monitors read no client deadline.

Three new tests fail on the code before E15 and pass now. P2's runs give the same bytes as before *(checked)*.

**The six conditions, for `kag-c0`:**

1. **Green on all its seeds, the deep sweep included: met.** 8,000 seeds, 0 red; the deep sweep's 20,000, 0 red.
2. **`order` after a definite answer 0 in every seed: met**, in all 8 configurations and both deep sweeps. 20 to 26 million pairs were checked a configuration, and about 250 million in each deep sweep.
3. **The count after `unknown`: recorded, 0** in every configuration and in the deep sweep; no earliest break.
4. **Every stream plant that applies is caught: met.** s01, s02, s03, s04, s09, s10, s13, s14, s15 and s19 are each first caught by a monitor of their row, all at seed 1 but s09 (seed 3); s19 by `judge` (E8). Every scenario that names one fails at once. With the path plants, 35 of 35.
5. **The minima are met: met.** 33 of 33.
6. **`call-behind` recorded for each option: met.** `kag-c0` 12, `ka-c1` 3, `ka-c0` 0, `kbg-c0` 10, as before, since that path runs with its timeouts off.

*(checked: results/runs.txt, plants.txt, cover.txt, path.txt)*. The pass is not vacuous: the control's `order` count after a definite answer in `calls` is 58,258, and every option's monitors line is `ok`. The other two options are green too: all 8,000 seeds each, scripts 54 of 54 and 49 of 49, plants 35 of 35 and 32 of 32, minima 33 of 33 *(checked)*.

Per configuration, seeds 1 to 1,000: the longest heal; `order` breaks after a definite answer; breaks after another answer. The earliest break is given as (seed, tick).

| Configuration | `kag-c0` | `ka-c1` | `ka-c0` (counted only) |
|---|---|---|---|
| `base` | 102; 0; 0 | 90; 0; 4,649 (755, 77) | 93; 31,206 (107, 25); 14,174 |
| `lag` | 94; 0; 0 | 97; 0; 5,032 (364, 83) | 102; 22,698 (35, 33); 18,806 |
| `tail` | 98; 0; 0 | 111; 0; 928 (309, 106) | 104; 3,452 (20, 28); 2,486 |
| `cut` | 96; 0; 0 | 99; 0; 2,204 (755, 75) | 103; 14,282 (92, 26); 8,478 |
| `links` | 52; 0; 0 | 57; 0; 10,287 (135, 33) | 47; 16 (941, 98); 16,581 |
| `calls` | 102; 0; 0 | 141; 0; 10,844 (297, 74) | 99; 58,258 (105, 22); 50,573 |
| `free` | 104; 0; 0 | 102; 0; 4,862 (690, 74) | 96; 32,049 (20, 24); 14,916 |
| `listen` | 103; 0; 0 | 95; 0; 4,724 (16, 84) | 97; 31,200 (512, 24); 14,221 |
| deep `links`, 10,000 seeds | 47; 0; 0 | | |
| deep `tail`, 10,000 seeds | 104; 0; 0 | | |

*(measured: results/runs.txt)*. No seed of the three options needs more than 141 calm ticks. Before E15, 5 of `kag-c0`'s `calls` seeds needed more than 200 (longest 267) *(measured, scratch)*.

**What E15 moved for the others.**

- `ka-c1`'s breaks after `unknown` rose, from 64 to 8,343 a thousand seeds before to 928 to 10,844 now. More calls end `unknown` while their runs go on, and C1's wait ends at `unknown`, so more writes land ahead of a call's change *(reasoned)*.
- The control's breaks after a definite answer fell (`calls` 90,992 to 58,258, `links` 105 to 16), since fewer calls end with a definite answer *(measured)*.
- More calls end with no definite answer. Client calls in `calls`, per 1,000 that ended: `kag-c0` 835, `ka-c1` 751 (30,409 of its calls fail `timeout` unsent, the rest are told `unknown`), `ka-c0` 695, and `kbg-c0` 895 at a heal of 400 *(measured: the record's shard files; `ka-c1`'s `timeout` from a scratch count)*. These are close to the scratch figures in "The runner-up's slow drain". The reading judges nothing on them, but they are a real cost.
- One minimum's margin shrank: call copies answered `no-leader`, then taken by another server (`links`, minimum 10), 205, 173 and 197, against 3,984 to 4,078 before *(checked: results/cover.txt)*.

**`kbg-c0` at a heal of 400, again: the slow drain is gone, and s17 is not seen.** `OPTIONS=kbg-c0 DEEP=0 HEAL=400 JOBS=2 sh models/leader-path/run.sh` took 9 min 7 s *(measured)*. All 8,000 seeds are green, the longest heal is 148 (no seed over 200), `order` is 0 and 0 everywhere, 33 of 33 minima, cost 10. But it ends `FAILED leader-path`, since s17 is not caught in 200 seeds of `tail`: 33 of 34 plants *(checked: results/heal-400/)*. By hand, `tail` seeds 1 to 1,000 do not catch it; `calls` does, first at seed 196; before E15, `tail` caught it at seed 37 *(measured, scratch)*. Why *(reasoned)*: E15 took away the fresh deadline of the copy sent after a relay's `retry`. That copy now has only what is left of one timeout. A leader change seldom falls inside it, and a K-b copy starts a second run only at a new leader. s17 applies only to the K-b forms. Under K-a the take record logs the call's number, so a copy sent again waits on the table or is a repeat; by hand, s17 is not seen for `kag-c0` on `tail` or `links` seeds 1 to 200 *(measured, scratch)*.

**`busy` and `retry`.** The model's `busy` behaves as V5-44's `retry` (`route-smart.2`, `stream-numbers.16`). The leader answers it at once; it logs nothing, moves no mark and makes no hole; it is given only while a run of the same writer's call to the same partition is in this term's table; and the client sends the same attempt again after 1 tick, never as a final answer *(checked: lead_path.rs, lead_plain.rs, lead_client.rs)*. One thing both do that the spec does not say: they are answered at once, while `writer-judging.2` makes a refusal wait for the log end it was judged on to commit.

**The model answers `retry` now (2026-12-02).** Where the leader refused `busy` (75), the path and the plain model now refuse `retry` (142), as `stream-numbers.16` says and SHAPES 11.7 numbers it. The rest was already so: the client sends a copy refused `retry` again after 1 tick, as it did after `busy`, and the `answers` monitor lets `retry` go at once. `definite()` no longer counts `retry` as final; no run changes by it, since `retry` is never a last answer. s19's row names `stream-numbers.16`, not `new:call.busy`. Nothing in the model answers `busy` now *(checked: crates/sim/src/)*. The page's words, events, world, monitors, plants and dials above say `retry` since 2026-12-03. Where `busy` still stands above, it is in a record of a run or a reading made before 2026-12-02, or a name of models/call-stream's.

Which hashes moved, on seeds 1 to 50 of every configuration: every `kag-c0` seed's, 400 of 400, and nothing else. The events, the counts, the minima and `order` are the same, and with `retry` numbered 75 the hashes are the old ones, so only the answer's code moved. `ka-c1` and `ka-c0` never refuse so, and none of their hashes moved. Scripts and plants are as before for all three options; s19 is still first caught by `judge` at seed 1 of `calls` *(measured, scratch)*. results/ still holds the record from before; it runs again once, after the dropped proposal's answers change too.

**A dropped proposal answers by kind now (2026-12-02).** When Raft drops a batch, as it does during a leader transfer, the path and the plain model answer each plain write in it as `writer-judging.11` says: refused `moved` (141), naming the transfer's target as its where, or `no-leader` (140), naming no server, when Raft names no target. Each of these rests on the dropped batch too, so each is answered the same way: a resend's logged refusal, a remove of nothing, a first send's refusal or `skipped`, and a repeat whose kept answer was in the batch. A call the batch took, or whose hand-in it held, answers `unknown` as before (E6), and so does the handed-in write. Answers that rest on entries already appended wait for their commit. The log end is built again, as before. The world's monitor now checks each answer by its kind, and D1's row names `writer-judging.11`, not `new:proposal.drop`. A client reads that `moved` as `route-smart.1` says for a `moved` with no row: it takes the server named as the leader of the slot's group (2026-12-03). The model's client takes the server any answer names, since no answer here carries a row. This replaces "its answers `unknown`" in the event E5 above and in the gap list below *(checked: crates/sim/src/; unit tests in lead_path.rs, lead_plain.rs and lead_monitor.rs)*.

Which hashes moved, on seeds 1 to 50 of every configuration of `kag-c0`, `ka-c1` and `ka-c0`: none. No seeded run drops a proposal (`proposals-dropped` is 0 on every one), so the sweeps are the same to the byte. Only the `transfer-drop` script changes: its write is now refused `moved`, naming server 0, and then lands as before; D1 is still caught there by `gain` *(measured, scratch)*. results/ then still held the record from before both changes; it ran again on 2026-12-03 (below).

**The plant rows name ledger ids (2026-12-02, and five more on 2026-12-03).** Twelve plant rows named the model's own name for the rule their plant breaks, or a ledger id that has since split. The spec now holds each of those rules, so each row names its ledger id: in `PLANTS`, and so in what `lead-plants` prints, in the plant tables and the events above, and in the model's `@rule` comments *(checked: crates/sim/src/lead.rs, lead_path.rs, lead_client.rs)*. Seven moved on 2026-12-02. The rows of s01, s02, s09, s13 and s17 were missed then, though the ledger's evidence names those very plants, and moved on 2026-12-03. A test now holds every row to the ledger: an id a row names is a ledger record, and a plant that a record's evidence names under this page is in a row of that record's id *(checked: crates/sim/tests/plant_ids.rs, which fails on the rows before 2026-12-03)*. Where the old names map:

| Plant | The name before | The ledger id now |
|---|---|---|
| G3 | `judged-writes.3` | `judged-writes.6`, the field-write half that left `.3` for slice 1 (`.3` keeps its op half, in slice 4) |
| D1 | `new:proposal.drop` | `writer-judging.11` |
| X4 | `new:hand.late` | `stream-numbers.13` |
| s03 | `new:call.take` | `stream-numbers.5` |
| s04, s14 | `new:hand.stream` | `stream-numbers.12` |
| s19 | `new:call.busy` | `stream-numbers.16` |
| s01, s02 | `new:number.rechain` | `stream-numbers.14` |
| s09, s13 | `new:run.stream` | `stream-numbers.15` |
| s17 | `route-forward.1` (its new clause) | `route-forward.3`, which holds that clause on its own |

M1p keeps `judged-writes.4`, as that record's evidence says. Four rows keep the model's names, since each breaks a rule of a form V5-44 did not take, which no ledger record holds: s08 (`new:client.wait`, C1's wait in the client), s11 (`new:call.cancel`, K-b's cancel), and s12 (`new:hold.drop`) and s20 (`new:call.hold`), the forms that hold. Two halves of the K-b forms keep the model's names for the same reason: s03's end record (`new:call.end`), and a cancelled run's hand-in, dropped as a late one is (`new:hand.late`). The model's `new:call.table` has no plant of its own: a copy of a call whose run is live in this term waits for that run's answer. It is read under `stream-numbers.8`, s10's id. Under K-a the take record has put the call's number at or below the mark, so the copy is a repeat whose first answer is not made yet. s10 plants only the repeat's kept answer, not the table.

results/heal-400/plants.txt and the plant table under "Results" above are records of runs made before, so they keep the old names; results/plants.txt names the ledger ids since the record's run of 2026-12-03 (below). Nothing else moved. On seeds 1 to 50 of every configuration of `kag-c0`, `ka-c1` and `ka-c0`, `lead-sweep`'s lines and digests are the same to the byte. `lead-plants` catches the same plants for all three options (35 of 35, 35 of 35, 32 of 32), each by the same monitor at the same seed, and the scripts pass as before *(measured, scratch)*. The five rows of 2026-12-03 changed names and comments only, and were measured the same way, with the same result: with the old names mapped to the new, `lead-plants`' lines are the same; s17 applies only to the K-b forms, and its line for `kbg-c0`, run on three seeds, changes only in its id *(measured, scratch)*.

**The record's one run after both changes (2026-12-03).** `OPTIONS="kag-c0 ka-c1 ka-c0" PATHS=kbg-c0 JOBS=3 sh models/leader-path/run.sh` took 33 min 1 s and ended `ok leader-path` *(measured)*. It replaces the record in results/. What moved is what the checks on seeds 1 to 50 said *(checked: git diff of results/)*:

- `kag-c0`'s digests, in all 8 configurations and both deep sweeps, since its refusal's code is now `retry`. Each line's seeds, reds, longest heal and count over 200 are the same, and so is every `order` line.
- The plant rows name the ledger ids, as the table above maps them. Every plant is caught by the same monitor at the same seed: 35 of 35, 35 of 35 and 32 of 32.
- Nothing else: `ka-c1`'s and `ka-c0`'s lines, the scripts, the minima (33 of 33 each) and the `call-behind` costs (12, 3, 0 and 10) are the same to the byte.

So the six conditions above hold on this record too. 3 jobs ran where the last record ran 2; the jobs split the seeds and do not change a run.

**Open, and not the pick's.** results/heal-400/ now holds a failed run, since s17 is not caught there, and `route-forward.3`'s evidence ("plant s17 caught on tail, for kbg-c0") did not hold on this record; the ledger now says so, and the rule keeps its models/call-stream evidence. It stays a failed run on purpose: s17 applies only to the K-b forms, which V5-44 did not take, so nothing is built to show it again. E15 also supersedes the E14 line under "In STATUS" below: the model's client is now changed.

**Still owed.** Nothing more on this page for the pick. Before the stream's code is merged: models/call-stream's DEV-03 85 % (V5-44 item 3). Its owed run fell short on 2026-12-03 (that page, "The owed run: the result"), so the bar went to the owner as [card 0009](../../spec/cards/0009-stream-bar.md). Until it was answered, the ledger's evidence of `stream-numbers.4`, `.6` and `.7`, which names this page's run, stayed "partial model:". *Answered 2026-12-06 (V5-45):* that model's 74.0 % is accepted for it alone, written as "DEV-03 not met, accepted"; the three records leave "partial model:" and name the rate and the acceptance; and the stream's code may merge once the kernel's stage-D reading below passes.

### When the pick falls, and what goes to the owner

This page has no card list of its own. By its reading, the pick does not stand if it fails one of the six conditions while models/call-stream passed it; it fails none, so nothing goes back to that model *(checked, above)*. A gap in the spec goes to the spec, and to the owner only if it changes what a user sees or a budget (V5-40).

The facts the spec does not yet state, which the path needs, each with what the run shows:

- **G1**, a place holds whether the row is there at the log end: its plant is caught at seed 1 of `base` by `judge`.
- **G2**, a remove of nothing logs a record with no change and answers the row's version as it stands: caught at seed 1 by `judge`; 11,477 to 12,001 removes of nothing in `base`. The answer's version is one users see (SHAPES 7.5 `ANSWER` field 4).
- **G3**, a field write to a row not there is refused `absent-row`: caught at seed 1 by `judge`; 17,638 to 19,485 such refusals in `base`. A refusal code is one users see *(reasoned)*.
- **G4** (E1), a field remove of a row not there is a remove of nothing.
- **The dropped proposal**, its answers `unknown` (the spec refuses its plain writes with the target's name instead, as `raft-leader-transfer.2` promises: `writer-judging.11`), its log-end changes built again, the calls it took and the calls whose hand-in it held out of the table (E5, E6): D1 is caught by `gain` on `transfer-drop`.
- **A record with no change carries its key**, so its slot is known; SHAPES 5.2 leaves that out.

*(checked: results/plants.txt, results/cover.txt)*. G2 and G3 name things users see, so by V5-40 they go to the owner unless the spec already promises them. Whether each gap needs a new record, and so counts toward the budget card that models/call-stream sends with any pick, is for the step that writes them into the spec *(reasoned)*.

**In STATUS** (written for the record before V5-44; what came after is in "After the owner's answer"):

- The leader-path model confirms the stream pick `ka-c1` under real Raft: all six conditions met (8,000 seeds and 20,000 deep seeds green, `order` after a definite answer 0, 35 of 35 plants, 33 of 33 minima, `call-behind` recorded).
- The runner-up `kbg-c0` drains slowly on `calls`: red at the page's heal of 200, green at 400. It matters only if `kbg-c0` becomes the pick.
- The spec gaps above, to be written into the spec before any code.
- Decided after the run (E14): a call's timeout runs per call, as `error-shape.3` says; the model's C0 client, which restarts it per copy, is not changed. (Superseded by E15: the model's client now counts it per call.)
- To NOTES 50: `data` 5's field write on a text row spreads its characters (E12).

**In the owner's weekly note:** the pick stands under real Raft; the runner-up's slow drain and what it costs (a long call holds its writer's whole slot); the spec gaps found, G2 and G3 among them, which users would see; the open point on a call's timeout.

### The writes-only baseline (2026-12-03)

The model's path ran the writes-only reading below (Stage B, gate items 1 to 4, for `kag-c0`), with the reading in git first. It meets its gate: all 8,000 seeds green, 19 of 19 minima met, every monitor compared where the reading says, the 10 scripts green and their 18 plant runs caught (28 of 28), and the 21 stage-B plants caught by a monitor of their row, s10 reached and caught by `answers` at seed 1 of `tail` *(measured: [results/writes-only-model/](results/writes-only-model/README.md), which holds the commands and the time)*. It never stands for the page's record. After s10's reading was changed to the design's (below, "s10's reading, changed"), the stage-B plants ran again by it and gave the same lines *(measured: plants.txt, the same file)*.

### The kernel's writes-only record (2026-12-07)

The kernel's path ran the same writes-only reading whole, as step B10 of the kernel's build, with `CORE=kernel WRITES_ONLY=1 OPTIONS=kag-c0` and the dial and its folder named below before the run. It meets the reading's gate: all 8,000 seeds green, 19 of 19 minima met, every monitor compared where the reading says, the 10 scripts green with no plant, the 21 stage-B plants caught (17 of 17 ids with page plants), s10 reached and caught by `answers` at seed 1 of `tail`, and T4 29 of 29, 27 of them by a monitor in every part, against a bar of 25 *(measured: [results/writes-only-kernel/](results/writes-only-kernel/README.md), which holds the commands and the time)*. These are the numbers of its second run, at step D4 (commit `6679c2b`): the first run's digests were of an older commit, and `shape-rule.3`'s row, the 29th, came after it (the first run read 28 of 28, 26 of them, against a bar of 24). Every line of its `runs.txt` and `cover.txt` is the model's baseline's but for the four things named below before the run (the digests, the words `, kernel path`, the scripts' line and `plants.txt`); no other line differs and no seed is red *(checked: a diff of both files with those taken out)*. A shard of each configuration, 800 seeds, gives the same seed lines native and as WASM (the kernel's design, 5.4 gate 4). It never stands for the page's record.

### The kernel's record with calls (2026-12-07)

The kernel's path ran the page's record with calls, for the pick `kag-c0` and the control `ka-c0`, as step D4 of the kernel's build, by the stage D reading below and the frame written under it before the run. **It does not pass that reading as written.** One line fails: the reading's point 3 wants no call ask judged a repeat, and the run counts 90 for the pick, 62 for the control and 205 in the deep sweep, each one a late copy of a call no leader ever took, which the stream's rules have judged a repeat and never run. Every other condition is met: all seeds green, the pick's `order` count 0, the 30 plants caught, 31 of 31 minima, the cost behind a call 12, the scripts 20 of 21, T4 33 of 33, and the control's count above 0 *(measured: [results/kernel/](results/kernel/README.md); the numbers one by one are below, "Results: the kernel's record with calls, as run")*. Whether the record is taken so is open, and not the builder's call: it is the owner's ([card 0013](../../spec/cards/0013-stage-d-repeat-count.md)). *Since 2026-12-14: the owner answered (V5-52, the card's option A), point 3 is written again for a copy of a call a leader took, and the record, run again whole by it, passes ("Results: the kernel's record with calls, by point 3 as written again", below).*

## The kernel's readings, fixed before their runs (2026-12-03)

Slice 1a's kernel takes the model's path's place through the same trait, as [crates/kernel/DESIGN.md](../../crates/kernel/DESIGN.md) plans it ("the design" below). This page judges it twice: first by a **writes-only** reading, while calls are not yet built (the design's stage B), then by the page's own reading with calls (stage D). Both readings are written here before any run of them, and are not changed after a run. A change of reading needs a new dated paragraph that says why, and a fresh run. The model's path, ModelPath, runs the writes-only reading first, as its baseline.

### Stage B: writes-only

**What writes-only is.** A world with no calls and no server code. Each configuration keeps its chaos, its triggers and its dials. Its share of calls becomes whole-row sets: where a seed draws a call, the client makes a whole-row set on the key the call was aimed at, with a guard drawn as for any write. Server code makes no asks; only `calls` has server code, so only `calls` changes by it. Every draw is still made, so a seed changes only where it drew a call, and in `calls` also where server code ran *(checked: crates/sim/src/lead_client.rs, `Maker::make` draws every number before it picks the kind; `ServerSession::code` draws its burst whether or not it makes one)*. With no calls there are no handlers, runs or hand-ins. The stand-in main thread still takes, and in `listen` reads and listens. The scripts make their own asks with no draws, so writes-only changes none of them *(checked: lead_script.rs, `script_config` has no burst)*.

*Words corrected (2026-12-03, after the step's review):* "every draw is still made" holds for the clients. Server code draws its burst as it does in the heal and makes no ask, so it skips the draws each of its asks would have made. Those come from server code's own generator, so no other draw moves, and a seed still changes only where it drew a call, and in `calls` where server code ran *(checked: lead_client.rs, `ServerSession::code`)*. The reading does not change.

**The configurations.** All 8 of the page, seeds 1 to 1,000 of each, at the page's heal of 200 calm ticks *(checked: lead.rs `Config::ALL`)*. Their asks become:

| Configuration | Whole-row sets | Field writes | Removes | New keys |
|---|---|---|---|---|
| `base`, `lag`, `tail`, `cut`, `links`, `listen` | 70 % | 10 % | 10 % | 10 % |
| `calls` | 76.6 % | 7.8 % | 7.8 % | 7.8 % |
| `free` | 50 % | 10 % | 20 % | 20 % |

*(arithmetic, from lead.rs `Config`)*. So `calls` is `base`'s chaos with a mix of its own. `free` keeps its free list on ModelPath, which has it in the model only; the kernel has none until slice 3, so for the kernel `free` is more removes and new keys.

**The minima: 19 of the 33**, at the page's numbers. Each counter below rises with no call in the world *(counted: lead.rs `MINIMA` and `cover_value`, and where each counter rises in lead.rs and lead_client.rs)*:

- `tail`: gains whose fold was not empty (300); earlier-term entries applied from bytes on a leader (300).
- `cut`: tails cut by a former leader (100); leaderships won again by a copy that cut its tail (30).
- `base`: judgements where a key's log-end version differs from its applied one (1,000); judgements of keys found only in the overlay (200); removes of nothing (100); field writes to a row not there, refused (50); guards on a key never written (50); stale-guard conflicts (100); applies from parts on a leader (10,000).
- `links`: repeats waiting on tail entries (50); `gap` refusals (50); late copies answered as repeats (100); relayed asks whose forward got no answer, answered `unknown` (10).
- `listen`: reads between takes (10,000); notices taken with a listener (10,000); windows with two records on one row (100).
- the scripted `transfer-drop`: proposals Raft dropped (1).

Left out, 14. The 9 read on `calls`, each a count of calls or of what a handler did: calls; late hand-ins dropped; nested calls finished; nested chains through the other group finished; root calls; handler writes to the other group; the two counts of asks made behind an unanswered call; and calls answered `ok`, then a later ask committed after a leader change. The 2 of the free list (places given to another key, places held back), which the kernel lacks until slice 3. And 3 read on `links` that only a call drives: calls answered `unknown` while their handler still ran; call copies answered `no-leader`, then taken by another server; and rechains, which a client makes only for a call told `unknown` *(checked: lead_client.rs `done`)*.

**The monitors.** All of the page's, as built. With no calls, two compare less. `calls` compares nothing: it reads only calls and their runs. `reads` compares only in `listen`: elsewhere only handlers read *(checked: lead.rs `read_checked`, `check_call_answers`; lead_monitor.rs `call_record`)*. So the check against a vacuous pass asks every monitor but `calls`, `reads` and `mirror` to compare something in every configuration, and `reads` and `mirror` in `listen`.

**The scripts: 10 of the 21**, those with no call and no free list: `lag-two-writes`, `new-key-tail`, `remove-tail`, `gain-fold`, `cut-and-replace`, `read-between`, `listen-window`, `answer-timing`, `field-97` and `transfer-drop`. Each must pass with no plant, and fail at once with each stage-B plant that names it, first caught by a monitor of that plant's row. In `cut-and-replace` server B's writes go through its own session; they are the script's own asks, not a configuration's server code. `remove-add-write` makes no call but needs the free list, so it is left out with M4. The other ten make calls *(checked: lead_script.rs)*.

**The stage-B plants: 21 of the page's plants, on 17 ledger ids** (the design's 4.1). Each runs on its configuration, writes-only, from seed 1 until a seed is red with it and green without it, at most 200 seeds tried (E13), then on its scripts above. The first monitor that fires must be one of its row. On ModelPath the row is the page's, in the plant tables above, never widened. On the kernel the row is its id's in the design's 4.1, the union of the rows of the page's plants it carries, so it holds each of them *(checked)*. There each id runs in its own process, and a row whose code was never reached is "unproven: not reached", never "caught".

| Ledger id | The page's plants | Configuration | Scripts | Monitors of the id's row (the design's 4.1) |
|---|---|---|---|---|
| `writer-judging.1` | M1, G1 | `base` | `lag-two-writes`, `remove-tail` | judge, guard, current |
| `judged-writes.4` | M1p, G2 | `base` | `remove-tail` | judge, append, streams, finish, answers |
| `fold-all.2` | M1o | `base` | `new-key-tail` | judge, guard |
| `slot-sequence.1` | M1s | `base` | | judge, positions |
| `stream-numbers.4` | M1m | `links` | | judge, streams |
| `stream-numbers.8` | s10 | `tail`, counted only if reached | | answers, calls |
| `judged-writes.6` | G3 | `base` | `remove-tail` | judge |
| `writer-judging.2`, `.10` | X5 | `base` | `answer-timing` | answers |
| `writer-judging.3` | X6 | `tail` | `answer-timing` | answers |
| `writer-judging.5` | M2; M2r, X3 | `tail`; `cut` | `gain-fold`; `cut-and-replace` | judge, gain, guard |
| `writer-judging.11` | D1 | scripted only | `transfer-drop` | judge, gain |
| `row-store.1` | X1, X2 | `base` | `new-key-tail` | judge, guard, rows |
| `row-store.9` | M3 | `cut` | `cut-and-replace` | rows; a kernel fault naming `row-store.2` |
| `fold-all.1` | X7 | `base` | `field-97` | rows |
| `row-store.3` | M6 | `listen` | `read-between` | reads |
| `row-store.4` | M7 | `listen` | `listen-window` | mirror |

s10's own script, `call-unknown`, makes calls, so it runs in stage D. Here s10 runs on `tail` writes-only seeds, where writes are sent again and answered as repeats too, and it counts only if a seed reaches and catches it. If none of 200 does, its line says so and the gate stands without it.

**s10's reading, changed (2026-12-03, before the kernel's first run).** The paragraph above lets s10 pass when a seed reaches it and no monitor catches it, so s10 could never fail here. The design's 4.1 says s10 counts only if reached, and that is the reading from now on. On ModelPath, a seed reaches s10 when, with the plant on, a repeat's kept answer waits on an entry not yet committed (the counter behind `repeats-tail`). Only there does the planted form act otherwise: a kept answer whose entry has committed goes at once, with the plant or without it *(checked: lead_path.rs, a repeat's branch, and `send`)*. So s10 still runs on `tail` writes-only seeds, and its line reads three ways. Caught by a monitor of its row: caught. Reached on a seed tried and never caught: a FAIL. Reached on no seed tried: "unproven: not reached", counted neither way. On the kernel, reach is its site's, as for every id (the design's 4.5). Nothing else in this reading changes. The model's stage-B plants run again by it before it stands, into results/writes-only-model/.

The other 13 ids of the design's 4.1 have no page plant (11, `shape-rule.3` since the fixes of the kernel's step B11c, and `shape-rule.2` since SR2b, below). On the kernel each gets the off form 4.1 fixes, with its monitors there and a configuration fixed now. ModelPath has no switch for them, so they run on the kernel only (step B9):

| Ledger id | Configuration | Monitors (the design's 4.1) |
|---|---|---|
| `stream-numbers.5` | `base` | append, streams |
| `stream-numbers.6` | `links` | streams, order, judge |
| `stream-numbers.7` | `links` | judge, streams |
| `stream-numbers.9` | `links` | answers, rows |
| `client-sessions.7` | `base` | judge, append |
| `judged-writes.1` | `base` | guard, judge |
| `record-key.1` | `base` | positions, append, judge |
| `writer-time.3` | `base` | time, append |
| `batch-checksum.1` | `base` | append; a kernel fault naming `batch-checksum.1` (changed before the first run, below) |
| `row-store.2` | `base` | the `from-parts` minimum; CP4 |
| `row-version.1` | `base` | rows |
| `shape-rule.3` | `bytes`, counted only if reached | judge |
| `shape-rule.2` | `shapes` | judge |

`links` is where gaps, repeats and late copies are read; the rest go to `base`, the page's mix with its faults.

**`shape-rule.3`, added at the fixes of the kernel's step B11c (2026-12-07, before any run of it).** The owner's answer V5-50 gave the kernel a 29th switch, the refusal of a field write below bytes by a name. Its row runs on `base` and counts only if reached, as s10's does, with monitor `judge`, written before its run. This world's clients send no bytes, so it was written as never reached. *Read at its first run:* the marker is a guard that every field write to a row there reaches, so the row reads `missed: reached, not caught in 200 seeds`, since with no bytes its off form changes nothing. That is an open point for the owner (the design's 7.2). *Since V5-51 (the kernel's step B11d), written before its first run on bytes:* the row runs on `bytes`, the ninth configuration ("The world"), whose seeds write bytes at a field and then a field write below them by a name; the plain model refuses that write `bad-shape`, so `judge` sees the kernel take it with the id off. Its monitor and off form are unchanged (the design's 4.1). *Read at its first run on bytes:* `caught shape-rule.3: bytes: by judge at seed 3`, and the full kernel plants run `ok`, 29 of 29 *(measured)*.

**`shape-rule.2`, added at SR2b (2026-12-19, before any run of it).** The owner's answer V5-59 put all of `shape-rule.2` in slice 1, and the kernel built it with a 30th switch (the design's 2.5 and 4.1). Its row runs on `shapes` ("The world"), whose seeds write arrays, texts, numbers and null at a field and then writes and removes below them, `__proto__` among the steps; counted whether reached or not; monitor `judge`, which sees the kernel take, with the id off, a write the plain model refuses. Its off form is the design's: a guard, the write or the remove taken. With calls it keeps its row, so the record with calls has 34 rows, stage D's four after it, and (a)'s bar becomes 29 of 34 by (a)'s own rule; (d)'s last line reads `34 of 34`, and (j)'s writes-only reading 30 rows, its bar 26 of 30. What the run must read: `lead-plants --path kernel --only shape-rule.2`, writes-only and with calls, each ends `ok`, its row `caught` by `judge`. Any other reading is a finding. *Read at its first run (2026-12-19), as written:* each ends `ok`, `caught shape-rule.2: shapes: by judge at seed 1`; `shapes` with every rule on is green on seeds 1 to 100 on both paths (the kernel's design 4.1). The eight configurations' traces moved with the judges, every seed green (that design's 2.5, "`shape-rule.2` as built at SR2b").

**Four rows widened after the kernel's first run (2026-12-06).** These came after step B9's run and were made by the owner's answer on T4, not by the builder (V5-47; the design's 4.1 and 7.2). Each of the four rows gained only the one monitor that caught it first in that run, and kept the monitors it named: `stream-numbers.6` and `record-key.1` gained `judge`, which compares each judgement as it is made; `stream-numbers.9` gained `rows`, which compares the stream table at each apply; and `writer-time.3` gained `append`, which compares each batch's bytes. No other row of either table changed.

**The kernel's plants, read part by part (2026-12-06, before their first run).** Two things are settled here before the kernel runs its first plant (the design's B9 row). First, `batch-checksum.1`'s row: its second catch is the apply's own read of a batch, a kernel fault whose panic names the id, as the design's 4.1 has said since step B4. The row named the adapter's check of the CRC, which step B4 took out of the plan, since the kernel's apply reads every batch with its checksum. `append` stays the row's first catch. Second, how an id's row is read when it has several parts. Each configuration's seeds and each script is a part, and each part runs in a process of its own with the id off. The id is caught only when every part is caught, each by a monitor of its row, or by what else its row names (a kernel fault naming the id it names, or `row-store.2`'s minimum), and each in a process that reached the id's marker. A part's seeds run as the model's plants run (E13). A part whose process never reached the marker is "not reached"; one that reached it and caught nothing is a miss. `row-store.2`'s minimum is read on the seeds tried, at the page's number scaled to them: with the id off its counter must fall under that floor, and with every rule on meet it. T4 counts the ids caught. Nothing else in this reading changes.

**Not plantable on the kernel** (the design's 4.4), so not run in this reading: M4 (`row-store.7`, the free list, slice 3); M2c and M2t (partial forms of `writer-judging.5`, which would need code of their own); s14 (the slot leader's counter is the slot sequence, which `writer-judging.5`'s fold builds again, so there is no separate counter to forget); and s09 (once s09 turns the run stream off, the kernel cannot tell an ask made inside a run's own handler, so the plain model would pass the ask and the kernel refuse it). The client's and the world's plants, s01, s02 and s13, need calls, so they wait for stage D.

**The gate** (the design's 5.3), all for `kag-c0`, at the page's heal:

1. `lead-sweep --option kag-c0 --path kernel --writes-only`: all 8,000 seeds green, 1,000 of each configuration.
2. `lead-cover --writes-only` over those files: the seeds add up, the 19 minima are met, and every monitor compared where this reading says.
3. `lead-scripts --writes-only`: the 10 scripts green, and each stage-B plant that names one caught there by a monitor of its row.
4. `lead-plants --writes-only`: the stage-B plants caught by a monitor of their row, s10 only if reached.

*On the kernel's path, since step B9 (written 2026-12-06, at step B9's review).* Two of these items read otherwise there. Item 3: `lead-scripts --path kernel` runs each script with no plant, so it shows only that the 10 scripts are green; a stage-B plant's catch on a script is read in `lead-plants`, where each script of an id's row runs as a part of its own (the design's B9 row). Item 4: `lead-plants` prints `stage B: N of 17 ids with page plants caught`, and it counts `stream-numbers.8` (s10's id) as not caught when no part reached it, where this page counts s10 neither way then. Its own line then reads `unproven: not reached`, and this page reads it by s10's reading above, so N plus that one is the count. At step B9 s10 is reached and caught, so the two agree. How a run with known misses was read until the owner answered T4, and how every run is read since (all 28 caught), is in the design's 5.4 gate 10.
5. T4: at least 24 of the 28 switchable ids of the design's 4.1 caught with the kernel's path (step B9).

**The model's baseline.** ModelPath runs items 1 to 4 first, with today's runner, whose one path is the model's. T4 is the kernel's alone. The baseline is recorded in a folder of its own, results/writes-only-model/, never in results/'s own files, which hold the page's record. If it misses this gate, that is a finding about this reading or the model: it is recorded as found, and the reading is not changed after the run.

**The kernel's full run: its dial and its folder (2026-12-07, before that run).** The kernel's path runs this reading whole with `CORE=kernel WRITES_ONLY=1 OPTIONS=kag-c0 sh models/leader-path/run.sh` (the design's 5.3 and its B10 row). `CORE` is `model` or `kernel`, `model` when not set; `CORE=kernel` adds `--path kernel` to each mode the script runs: the scripts, the sweep, the cover and the plants. Until stage D builds calls, `CORE=kernel` runs only with `WRITES_ONLY=1` and `OPTIONS=kag-c0`, the one option the kernel builds, and the script stops at once with any other. Its record lands in a folder of its own, `results/writes-only-kernel/`, never in `results/`'s own files and never in `results/writes-only-model/`; it holds the same files as the model's baseline, `runs.txt`, `cover.txt`, `plants.txt` and `scripts.txt` (every line of the scripts' run), and a README that names the commands, the commit and the time. It is judged by the gate below, items 1 to 5, as written, with items 3 and 4 read as the paragraph "On the kernel's path, since step B9" says and the plants by the design's 5.4 gate 10: a run that ends `FAILED` fails. Beside the gate, every line of its `runs.txt` and `cover.txt` is compared with the model's baseline's, and must be the same but for four things known now: each configuration's digest, which hashes the kernel's own trace; the words `, kernel path` that end a kernel run's last lines; the scripts' line, since on the kernel's path the scripts run with no plant (10 of 10, where the baseline ran 28 with its plants); and `plants.txt`, which on the kernel's path is a line a rule id (28 of them) where the baseline's is a line a page plant. Any other line that differs is a finding, written in the folder's README with its first difference, and a red seed is replayed on both paths and written there with the first line where they part. Neither changes this reading.

**What it never stands for.** This reading never stands for the page's record. It has no call, no stream behind a call, no hand-in and no server code, so it shows nothing about them. Until stage D, the kernel is held only by this weaker reading (the design's 7.1, risk 1).

### Stage D: the page's record with the kernel

**What runs.** `CORE=kernel OPTIONS="kag-c0 ka-c0" sh models/leader-path/run.sh` (the design's 5.3): the pick and the control, on the kernel's path, with calls, the stream behind a call and server code, as the record ran on the model. No other option has a kernel form, so no other runs. It runs once models/call-stream meets DEV-03's 85 % or the owner answers [card 0009](../../spec/cards/0009-stream-bar.md), since the stream's code merges only then. If that answer changes what the kernel builds, this reading gets a dated paragraph before its first run.

**Since the answer to card 0009 (2026-12-06, V5-45), written before stage D's code and before the first run.** The answer lets the stream's code merge once this reading passes. It also changes what the kernel builds, so the reading changes with it, in five points. Each makes the reading stricter or says what the kernel is compared with; none takes a condition away.

1. **The kernel builds no table of running calls.** The path's first check makes a copy of a call whose run is live wait for that run's answer (the model's `new:call.table`, read under `stream-numbers.8`). The kernel has no such check, as models/call-stream's owed run judged it (`TableOn` false). There the take record has already put the call's number at or below the mark, so a copy of a taken call is a repeat: it is told `skipped` once the take record commits.
2. **The oracle follows the kernel.** The model gains a dial for that check. It is on by default, so the model's own runs are the record's, and their trace hashes do not move. It is off for every kernel run: the plain model judges a copy of a taken call as the kernel does, and so does ModelPath where a test compares the kernel's judge with it.
3. **No call may be judged a repeat.** This world sends no copy of a call a leader took (reading E11), so the two frames give the same seeds. The kernel's record must show it: the count of call asks judged a repeat is 0 in every seed of both options, and the runner prints it. A seed where it is above 0 is a finding, read before any other result: the frames part only there, and how a client reads a call's `skipped` (as `unknown` in this world's client, as `ok` in slice 1's) is not something this record judges.
   *Written again on 2026-12-13, by the owner's answer to [card 0013](../../spec/cards/0013-stage-d-repeat-count.md) (V5-52), after the record's first two runs:* **No copy of a call a leader took may be judged a repeat.** The count that must be 0, in every seed of both options and of the deep sweep, is the frame's second count ((m) below): of the call asks judged a repeat, the copies of a call a leader took, with "took" read at its widest. The count of every call ask judged a repeat is still printed in every run, and it judges nothing. The sentences above stay as they were written, and they no longer judge: the first of them was not true of this world (reading E11's dated paragraph). This is a looser reading of a written condition, made after its run, and so it was the owner's to make and not the builder's. The record is run again whole by it ((p) below), and the first runs' counts stay on this page.
4. **The dial is shown to move nothing, before the kernel's first run with calls.** On the model's path, seeds 1 to 100 of each of the eight configurations, for `kag-c0` and for `ka-c0`, run with the dial off, and every seed's trace hash must equal its hash with the dial on. If one differs, a copy of a live call reaches a leader in this world, and this reading comes back before the kernel runs.
5. **The plants are the same 30, and T4 is still at least 28 of 32.** The table was never a plant of its own: s10 plants only the repeat's kept answer, and its row keeps its stage-B form. The design's 4.2 no longer gives `stream-numbers.8` a second site, and the count of switchable ids does not move.

**The dial's check (point 4), run on 2026-12-07, before the kernel's code for calls:** with the dial off, all 1,600 seeds, 1 to 100 of each of the eight configurations for `kag-c0` and for `ka-c0`, gave the events and the trace hash they give with the dial on, so no copy of a live call reaches a leader in them *(measured: `sim-run lead-dial`, [results/table-dial.txt](results/table-dial.txt))*.

**How it is judged: the page's six conditions**, read for the kernel:

1. Green on all its seeds: 8,000 seeds of each option, and for `kag-c0` the deep sweep, seeds 1,001 to 11,000 of `tail` and of `links`.
2. `kag-c0`'s `order` count after a definite answer is 0 in every seed.
3. Its count after `unknown` is recorded, and judges nothing.
4. Every plant that applies to `kag-c0` and can run on the kernel is caught: the 30 of the design's 4.4. 27 ride kernel switches: the 21 of stage B, and M5, X4, s03, s04, s15 and s19 (the design's 4.2). Each is judged by its id's row, one process an id, and "not reached" is never a catch. The other 3, s01, s02 and s13, are the client's or the world's, judged by their rows on this page. The 5 that are not plantable are not run.
5. The minima: 31 of the 33. The free list's two wait for slice 3.
6. `lead-path`'s cost behind a call is recorded for `kag-c0` on the kernel. The model's was 12.

Beside the six: the scripts, all but `remove-add-write` (20 of 21), pass with no plant, and fail at once with each runnable plant that names them; `chain`, `nest-pipe` and `nest-cross` run with no plant only, since s09 is not run. And T4: at least 28 of the 32 switchable ids caught (the design's 4.2).

**s09 and the plain model.** s09 is not run with the kernel's path, and the plain model's first form, s09's form there, stays off for every kernel run (the design's 4.4).

**The control `ka-c0` on the kernel** is the kernel with `stream-numbers.16` switched off for the whole run, so a writer's later ask is taken while its call runs. A process switches one id at a time, so the control takes no kernel plant. Only the client's and the world's plants that apply to it run: s01 and s02 (s13 does not apply to the control). ModelPath's control ran 32 of 32 *(checked: Results)*; the kernel's control runs 2. Its `order` count after a definite answer in `calls` must be above 0, as the model's control's was, or the pass is vacuous.

**A red seed, a missed minimum or a plant not caught** is read as the page's reading says: replayed by its seed, the spec decides who is wrong (the kernel, the plain model or the spec), and every run is made again after a fix.

**The frame of the kernel's record with calls (2026-12-07, step D4 of the kernel's build; written before D4's code and before any run of it).** The reading above stands as written. Each point below settles something it left open, or says what is built to run it. None takes a condition away, and none changes after a run. Where a point reads two ways, the stricter way is taken.

(a) **T4 is at least 29 of 33.** Point 5 above and "Beside the six" say 28 of 32. Since `shape-rule.3` joined the kernel's ids (V5-50), the switchable ids are 33: stage B's 29 and stage D's 4. The rule is the design's 4.2, 85 % of the switchable ids rounded up, so the bar is 29 of 33 *(arithmetic: 28.05, rounded up)*. It is the stricter count, and the runner works it out from the rows it runs. `shape-rule.3` is counted only if reached, as at stage B, and its part runs on `bytes`.

(b) **The rows with calls.** The record's plants run with calls: every part of every row, a configuration's seeds or a script, runs with calls and server code, `bytes` too. Of stage B's 29 rows, 26 run as the two tables under "Stage B: writes-only" write them. Three change, by the rule fixed there (a row is the union of the rows of the page's plants it carries), and four are new, each the row of its page plant in "The planted mistakes":

| Ledger id | The page's plants | Configuration | Scripts | Monitors of the id's row with calls |
|---|---|---|---|---|
| `stream-numbers.5` | s03 | `base`; `tail` | `late-hand-in` | judge, append, calls, streams, finish |
| `stream-numbers.8` | s10 | `tail` | `call-unknown` | answers, calls |
| `writer-judging.10` | X5, s15 | `base`; `calls` | `answer-timing` | answers, calls |
| `stream-numbers.12` | s04 | `calls` | | judge, calls, streams |
| `stream-numbers.13` | X4 | `calls` | `late-hand-in` | judge, calls, streams, answers |
| `writer-judging.9` | M5 | `calls` | `sell-race` | judge, guard |
| `stream-numbers.16` | s19 | `calls` | `call-behind` | order, judge |

`stream-numbers.5` keeps `base`, its stage-B part, and gains s03's `tail` and s03's script; its monitors are s03's, which hold its own two. `stream-numbers.8` gains s10's own script, and with calls it is counted whether reached or not: s10 must be caught, as each of the 30. `writer-judging.10` gains s15's `calls` and s15's monitor `calls`. s19's row reads `order` and `judge` (E8). The four new rows come after stage B's 29, in the order of the design's 4.2. A part is read as at stage B ("The kernel's plants, read part by part"): in a process of its own with the id off, caught by a monitor of its row or by what else its row names, and only if that process reached the id's marker. A part that reached the marker and caught nothing is a miss, and so is a part caught by a monitor outside its row. No monitor is added to a row after a run.

(c) **The client's and the world's plants.** s01, s02 and s13 switch no kernel rule. Each runs on the kernel's path with every rule on, by its own row in "The planted mistakes", as the model's plants run: on its configuration, with calls, from seed 1 until a seed is red with it and green without it, at most 200 seeds tried (E13), first caught by a monitor of its row; then its script, which must fail by a monitor of its row. The kernel's path takes these three as no switch. Every other plant of the page it still refuses by name.

(d) **What the plants' run prints.** `lead-plants --option kag-c0 --path kernel`, with calls: one line a rule id, 33 of them, in the stage-B form; one line each for s01, s02 and s13, in the model's form; then the count of the page's plants caught, of 30, where a plant on a switch is caught when every row that carries it is; then T4's line; then `ok lead plants kag-c0: 33 of 33 rule ids caught, 3 of 3 of the client's and the world's plants caught, kernel path`. A run with a row missed, or with one of the three not caught, ends `FAILED` and fails condition 4. `--only` takes rule ids, and with calls those three ids too.

(e) **The minima.** With calls on the kernel's path `lead-cover` reads 31 minima for `kag-c0`: the page's 33 less the free list's two, `places-given` and `places-held`. For the control it reads 31 too: those 31 less the one under test, and the control's own check, its `order` count after a definite answer in `calls` above 0. Every monitor must compare where the page's rows say, as on the model.

(f) **The scripts.** On the kernel's path `lead-scripts` runs each of the 21 scripts with no plant, under each option; a plant's script runs in `lead-plants`, as (b) and (c) say. `remove-add-write` needs the free list (slice 3), so it fails, and the runner's last line is `FAILED lead scripts <option>: 20 of 21, kernel path`, with exit 1. The record reads that run as good only when it is exactly this: 20 lines `scenario <name>: passes: ...`, one a script; one line `FAIL scenario remove-add-write: remove-add-write: the leader held the removed place back`; and that last line. Anything else is bad: another script failing, `remove-add-write` failing in another way, a line missing. `sim-run lead-scripts-read --option <O> <file>` makes that reading of the run's lines, and `run.sh` runs it: it ends `ok lead scripts-read <option>: 20 of 21 pass, and remove-add-write fails for the free list alone, kernel path`, or `FAILED lead scripts-read <option>: ...` with what it found, which fails the record. Every line of both options' runs is kept in `scripts.txt`.

(g) **No call judged a repeat (point 3 above): where it is printed.** The world counts, in each seed, each call ask a leader's copy judges at or below its stream's mark: the verdict `Repeat`, and `Waits` on a path that builds the table. On the kernel's path with calls `lead-sweep` prints, for each configuration, the count over its seeds, the number of seeds where it is above 0, and the first such seed. `lead-cover` sums them: a line `repeats <config> <option>: ...` after each configuration's `order` line, and after the sweep's last line `ok lead repeats <option>: 0 call asks judged a repeat in <N> seeds, kernel path`. A count above 0, or a shard with no count, makes it `FAIL lead repeats ...` and fails the cover. The plants' runs and the scripts are not counted: a plant is a broken kernel or client, and point 3 reads the seeds. The deep sweep prints the same. These lines are in `runs.txt`. The model's path prints none of them, so no line of the model's runs moves.

(h) **The control.** `ka-c0` runs in processes of its own: its scripts, its sweep, its cover, its plants and its path. Its copies run with `stream-numbers.16` off from their first call, so it takes no kernel plant and `kernel-plant` refuses it. `lead-plants --option ka-c0 --path kernel` runs s01 and s02 only, as (c) says, and ends `ok lead plants ka-c0: 2 of 2 of the client's and the world's plants caught, no kernel plant under the control, kernel path`. Its `order` monitor counts and does not fire.

(i) **The dial and the folder.** `CORE=kernel OPTIONS="kag-c0 ka-c0" sh models/leader-path/run.sh` runs the record. `run.sh` changes so: `CORE=kernel` no longer needs `WRITES_ONLY=1`; with `CORE=kernel` each word of `OPTIONS` and of `PATHS` must be `kag-c0` or `ka-c0`, the pick and its control, and any other stops the script at once; with `WRITES_ONLY=1` it is `kag-c0` alone, as before. With calls the kernel's record lands in a folder of its own, `results/kernel/`, never in `results/`'s own files, which hold the model's record, and never in a writes-only folder. `lead-path` runs with `--path kernel` too, and so does the deep sweep's cover. The folder holds `runs.txt`, `cover.txt`, `plants.txt` and `path.txt` as the model's record does, `scripts.txt`, and a README that names the commands, the commit and the time. The record is one run of one commit, on a clean tree.

(j) **The writes-only reading keeps its rows.** With `--writes-only` the kernel's plants are stage B's 29 rows as written under "Stage B: writes-only", and nothing of (b) or (c): a writes-only world makes no call, so the four new rows would never be reached, as the model's writes-only reading runs its stage-B plants alone. Its T4 line keeps its count and its bar, 25 of 29.

(k) **The kernel's writes-only record is run again.** Its files are of an older commit: every digest of the kernel's path moved when the world's resource id went into each batch's head (the design's 7.2), and `shape-rule.3`'s row came after it. `CORE=kernel WRITES_ONLY=1 OPTIONS=kag-c0` runs again at D4's commit, by the stage-B reading as written, and the fresh files replace the old ones, with the commit named.

(l) **Beside the reading: the model's record, line by line.** As the writes-only record did, each line of the kernel's `runs.txt` and `cover.txt` is compared with the model's record's line for the same option. This judges nothing. Known now to differ: each digest; the words `, kernel path`; the scripts' lines; the `repeats` lines of (g); the free list's two minima and the count of minima; and `plants.txt`, a line a rule id. Any other line that differs is written in the folder's README with its first difference.

**Added to the frame (2026-12-13), after the record's first run and after two reviews of it; written before the code of each point.** The run of 2026-12-07 ("Results", below) was by (a) to (l) alone. The reading above and (a) to (l) stand as written, and the reading's point 3 still judges as written: a record that counts one call ask judged a repeat still fails on that line. Each point below is stricter than what stands above or judges nothing; none takes a condition away. The record is run again whole with them, on one commit.

(m) **A second count beside the first: the copies of a call a leader took.** Of the call asks judged a repeat, which (g) counts, the world also counts those whose call a leader took. "Took" is read at its widest, so the count is at its strictest. A call counts as taken when the judge of any copy that leads, on any server, in any term, at any time in the seed, before the repeat or after it, gave any copy of the call the verdict `Call` and put its take record in its open batch, whether that record later committed, was cut or was dropped; a call whose end record a leader logged counts too. A call is named as its copies are, by its session and its link ask. The count is read at the seed's end, when every take of the seed is known. It is printed beside the first count:

- `lead-sweep`, a line a configuration: `repeats <config> asks <N> seeds <K> first <S> taken <M> taken-seeds <J> taken-first <T>`. `<M>` is the second count over the configuration's seeds, `<J>` the number of seeds where it is above 0, and `<T>` the first such seed, or `none`.
- `lead-cover`, a line a configuration: `repeats <config> <option>: call asks judged a repeat <N>, in <K> of <seeds> seeds; the first such seed: <seed S, or none>; of them copies of a call a leader took <M>, in <J> seeds; the first such seed: <seed T, or none>`.
- `lead-cover`, the count's last line: `ok lead repeats <option>: 0 call asks judged a repeat in <N> seeds, 0 of them copies of a call a leader took, kernel path`, or `FAIL lead repeats <option>: <A> call asks judged a repeat in <K> of <N> seeds, <M> of them copies of a call a leader took, kernel path; the first of each configuration: ...`.
- `lead-cover`, when the second count is above 0, a line of its own before that one: `FAIL lead repeats-taken <option>: <M> copies of a call a leader took judged a repeat in <J> of <N> seeds, kernel path; the first of each configuration: <config> seed <T>, ...`.
- `lead`, on its error stream: `call asks judged a repeat: <N>, of them copies of a call a leader took: <M>`.

It judges one thing. Above 0, in the seeds or in the deep sweep, it fails the cover by itself, whatever the first count reads: one such ask is what point 3 was written to find, a copy of a taken call, which the kernel answers `skipped` where the model's table makes a copy of a live call wait. At 0 it judges nothing, and the first count still judges as written. A shard whose `repeats` line lacks the second count gave no count, and fails the cover as (g) says. The model's path still prints none of these lines. Which of the two counts point 3 is to mean is with the owner ([card 0013](../../spec/cards/0013-stage-d-repeat-count.md)); nothing here decides it.

(n) **`lead-cover` reads which option a shard ran, and holds an option under test to its `order` count.** A cover summed whatever shard files it was given: over the control's shards, with `--option kag-c0`, it printed the control's `order` counts and still ended its sweep's line `ok` *(seen at a review)*. Two checks are added, on both paths and in both readings. First, each shard file must end with `lead-sweep`'s own last line for the option the cover is asked for, `ok lead sweep <option>: ...` or `FAIL lead sweep <option>: ...`. A shard that ends with another option's line, or with no such line, fails the cover by name: `FAIL lead sweep <option>: the shard <file> ran <other>, not <option>`, or `FAIL lead sweep <option>: the shard <file> does not end with a sweep's last line`. Second, for an option under test, which is every option but the control, a configuration whose `order` count after a definite answer is above 0 fails the cover: `FAIL lead sweep <option>: <config> has <N> pairs broken after a definite answer, and <option> is under test`. The `order` monitor already stops such a seed; this holds the cover's own line to condition 2. With either, the sweep's last line reads `FAIL lead sweep ...`, with `--sweep-only` too. A cover that passes prints no new line, so no line of a good run moves.

(o) **Reading E11, as the record reads it.** E11's first sentence, "No call is ever answered `skipped` in this world", is not true. Its dated paragraph, under "Readings taken where the page was silent or wrong", says what holds: no copy of a call a leader took is sent again. The `calls` monitor's clause on `skipped` stays not built. As its row words it, "only for a number in the committed log and no live run", it would refuse the record's 357 answers, which the rules ask for (`stream-numbers.8`, `.14`). What the clause was for is what (m) counts.

(p) **Point 3 as written again: what judges, and what the lines read** *(written on 2026-12-14, by the owner's answer of 2026-12-13, V5-52, before its code and before the run made by it)*. The second count of (m) judges point 3: above 0 it fails the cover, by its own line `FAIL lead repeats-taken ...` and by the count's last line, as (m) says. The first count judges nothing. One line changes its first word and no line changes its numbers. `lead-cover`'s last line of the count, when the first count is above 0, the second is 0 and every shard gave its counts, reads `ok lead repeats <option>: <A> call asks judged a repeat in <K> of <N> seeds, 0 of them copies of a call a leader took, kernel path; the first of each configuration: ...`, where it read `FAIL lead repeats ...` with the same words after it. It still begins `FAIL` when the second count is above 0 or a shard gave no count. With no call ask judged a repeat it reads as before. `lead-sweep`'s line, the cover's line a configuration and `lead`'s line do not change. Nothing else of the frame changes: not a row, a monitor, a bar, a minimum, a seed or a count's rule. The record is run again whole, at one commit, after this is in the code, and it passes when `run.sh` ends `ok leader-path`. The writes-only record prints no count, so it is not run again for this.

**Results: the kernel's record with calls, as run (2026-12-07).** One run of one commit, `9f1adfa`, by the frame above: `CORE=kernel OPTIONS="kag-c0 ka-c0" JOBS=3 sh models/leader-path/run.sh`, 1,731 seconds *(measured: [results/kernel/](results/kernel/README.md), which holds the commands, the time, each number's file and the replays)*. **It does not pass this reading as written: point 3 is not met.** Every other condition is met. Nothing was changed after the run: no row, no monitor, no bar, no seed count and no count's form.

Point 3 first, as the reading says:

- **No call may be judged a repeat: not met.** The count of call asks judged a repeat is 90 in 87 of `kag-c0`'s 8,000 seeds (`calls` 2, `lag` 60, `links` 28), 62 in 62 of `ka-c0`'s 8,000, and 205 in 202 of the deep sweep's 20,000, all in `links` *(measured: runs.txt, the `repeats` lines)*. Replayed, and read one by one: each of the 357 is a late copy of a call that no leader ever took *(read outside the repo, with prints added to a copy of the world)*. Its client came to the call's deadline with a copy still on its way and told itself `unknown` (`error-shape.3`). That made the call's number a hole (`stream-numbers.14`), the client's next write passed the hole, and a leader took that write. Then the late copy came, at or below the mark with no answer kept, and the leader judged it a repeat and answered it `skipped`, never applied (`stream-numbers.8`). None is a copy of a call a leader took, so reading E11 holds. The two frames do not part at any of them: the model with its table on judges such a copy as the kernel does, since a call never taken has no run to wait for; and the dial's check of point 4, run again over the record's whole block, 1,000 seeds of each configuration for each option, differs in no seed of the 16,000 *(measured: [results/kernel/table-dial-1000.txt](results/kernel/table-dial-1000.txt); it judges nothing)*. By the spec the kernel and the plain model are right, and they agree in every seed. The sentence that is wrong is this reading's own: it took E11 to mean that no call ask is ever judged a repeat. **Open, and not the builder's call:** whether this record is taken with point 3 read so, or point 3 is written again for what parts the two frames, a copy of a call a leader took, and the record is run again by it ([card 0013](../../spec/cards/0013-stage-d-repeat-count.md)).

The six conditions:

1. Green on all its seeds: **met.** `kag-c0`: 8,000 seeds and the deep sweep's 20,000, 0 red. `ka-c0`: 8,000 seeds, 0 red. The longest heal took 104 of 200.
2. `kag-c0`'s `order` count after a definite answer: **0** in every configuration and in the deep sweep. Met.
3. Its count after `unknown`: **0**. Recorded.
4. The plants: **30 of 30 caught**, 27 of 27 on kernel switches, each part reached, and s01, s02 and s13 by their rows. Met.
5. The minima: **31 of 31 read, all met.** Met.
6. `lead-path`'s cost behind a call for `kag-c0` on the kernel: **12**, as on the model. Recorded.

Beside the six. The scripts: **20 of 21** under each option, `remove-add-write` alone failing, for the free list. T4: **33 of 33** switchable ids caught, 31 of them by a monitor in every part, against the bar of 29. The control: its `order` count after a definite answer in `calls` is **58,763**, above 0, and its **2 of 2** plants are caught.

Beside the reading, as (l) said. With calls the kernel's lines are not the model's count for count, as they were writes-only. Of the 39 lines of `runs.txt` that could be the model's, 20 differ: every `order` line's count of pairs, with the control's counts of breaks, and the longest heal in `calls`. The first difference read: one commit's answers leave in another order on the two paths. They are the same answers, to different sessions; the monitors compare a step's answers as a set, and the simulator's network draws each message's delay in the order sent, so the seed goes another way from there. No rule fixes that order *(read outside the repo; the folder's README)*.

**What two reviews of this record corrected (2026-12-13).** The results above stand as they were written on 2026-12-07. Where a sentence above and this block differ, this block is right. No number of the record moves, and the verdict stays: point 3 is not met as written, and how the record is read is with the owner.

- **"A call that no leader ever took", made exact.** For each of the 357: no judge on any server, in any term, ever gave any copy of the call the verdict `Call`, before the late copy or after it, on the kernel or in the plain model; and no call was taken under another id with the same stream, slot and number. That is what "took" means here. It does not mean that no judge ever saw the call. Each late copy is a second or later copy of its call, and earlier copies of most of them were refused with a code that leaves no record and no run. For the two options' 152, the pick's 90 and the control's 62: `gap` to an earlier copy of 74 and of 50, `no-leader` of 47 and of 41, `retry` of 4 and of 0. One call can be in more than one of the three, and none of the 152 is a first copy *(read outside the repo, by two readings made apart: the builder's prints, and a review's own prints of every answer sent)*.
- **"Reading E11 holds" is too wide.** Only E11's second half holds: no copy of a call a leader took is sent again. Its first sentence, "No call is ever answered `skipped` in this world", is not true. Each of the 357 is answered `skipped`, and the model's own path gives such answers too (reading E11's dated paragraph above, and the frame's (o)). So "the sentence that is wrong is this reading's own" is too narrow as well. Two sentences are wrong: E11's first, and the reading's point 3, which rests on it. The kernel and the plain model are right by the rules, as said above.
- **"The record's whole block" is too wide.** The dial's check that was run again covers seeds 1 to 1,000 of each configuration for each option: the 16,000 seeds of the two options' sweeps. It does not cover the deep sweep's 20,000 seeds, where 205 of the 357 are. And it runs on the model's path, whose seeds with calls follow another course than the kernel's (the folder's README, "Against the model's record"), so it reads the model's seeds of those numbers, not the kernel's runs of them. What it shows is this much: in those 16,000 seeds on the model's path, the model with its table and the model without it never part. That the two frames do not part at any of the 357 does not rest on the dial. It rests on the reading of each one: no judge ever took the call, so no run of it was ever live.
- **"The same answers, to different sessions" is true only of the eight seeds read.** A review read more seeds. Where one commit or one loss answers several calls, the kernel's answers leave in the order the calls were taken (the kernel's design, 2.5), and the model's path's by session and ask number. So two answers to one session on one link change places too. Under the pick, in seeds 1 to 150 of each configuration, 577 of the 1,200 seeds have a step where the kernel's answers to one session are not in the plain model's order: first at a commit in 470 of them and at a loss in 107. The answers that changed places were a call's `ok` 937 times, `threw` 66 times and `unknown` at a loss 258 times. Under the control, 3,939 of the 8,000 seeds have such a step *(read outside the repo, by a review's own prints)*. The `answers` monitor compares a step's answers as a set (`crates/sim/src/lead_monitor.rs`), so it is green on both orders. No rule in the ledger and no line of SHAPES names an order among the answers one step sends; the kernel's design fixes the kernel's own. Whether the order of several answers of one commit to one session is a promise to a client is open, and it is not decided here ([spec/NOTES.md](../../spec/NOTES.md), question J).

**Results: the kernel's record with calls, as run again (2026-12-14).** One run of one commit, `0f45c32c`, in a clean copy of its tree, by the frame above with its three additions, (m), (n) and (o). [results/kernel/](results/kernel/README.md) holds it; its files take the place of the first run's.

- **Every line of the first run came again, byte for byte**, but the 18 `repeats` lines and the three `repeats` verdicts, which now hold the second count: each `sweep` line with its digest, each `order` line, and every line of `cover.txt`, `plants.txt`, `path.txt` and `scripts.txt` *(checked: a diff of each file with the first run's)*. So the six conditions, and the points beside them, read as in the results above, number for number.
- **Point 3, the first count: not met as written, as before.** 90 in 87 of `kag-c0`'s 8,000 seeds, 62 in 62 of `ka-c0`'s, and 205 in 202 of the deep sweep's 20,000 *(measured: runs.txt, the `repeats` lines)*.
- **The second count is 0.** Of the 357 call asks judged a repeat, none is a copy of a call a leader took: 0 in every configuration, under both options and in the deep sweep, in all 36,000 seeds *(measured: runs.txt, the `repeats` lines)*. "Took" is read at its widest, as (m) says. So the record now holds, as a count of its own, what was first read outside the repo: no copy of a call a leader took is judged a repeat, in any of these seeds.
- **The run still ends `FAILED leader-path`**, by the three `FAIL lead repeats` lines alone, since point 3 judges as it is written. No `FAIL lead repeats-taken` line is printed. Nothing was changed after the run.
- **Open, and with the owner** ([card 0013](../../spec/cards/0013-stage-d-repeat-count.md)): how the record is read at its point 3. The builder changes neither the reading nor a count. *(Answered on 2026-12-13, V5-52: the results below.)*

**Results: the kernel's record with calls, by point 3 as written again (2026-12-14): it passes.** One run of one commit, `c5c7b627`, the merge of `v5` at `c7cd0745` into the branch, in a clean copy of its tree, by the frame above with (m) to (p), after the owner's answer to card 0013 (V5-52). (The same run was made first at `c9f58823`, one merge of `v5` earlier, and gave the same bytes in every file.) [results/kernel/](results/kernel/README.md) holds it; its files take the place of the second run's. `run.sh` ended `ok leader-path`, in 2,373 seconds.

- **Every line of the second run came again, byte for byte**, but five: the three `repeats` verdicts of `runs.txt`, which hold the same numbers and now begin `ok`, and each option's last line of `cover.txt`, which reads `ok lead cover` where it read `FAILED lead cover`. The same bytes: each `sweep` line with its digest, each `order` line, each `repeats` line of a configuration, the minima of `cover.txt`, and every line of `plants.txt`, `path.txt` and `scripts.txt` *(checked: a diff of each file with the second run's)*. So the six conditions, and the points beside them, read as in the results above, number for number.
- **Point 3, as written again: met.** No copy of a call a leader took is judged a repeat: the second count is 0 in every configuration, under both options and in the deep sweep, in all 36,000 seeds *(measured: runs.txt, the `repeats` lines)*.
- **The first count, which judges nothing:** 90 in 87 of `kag-c0`'s 8,000 seeds, 62 in 62 of `ka-c0`'s, and 205 in 202 of the deep sweep's 20,000, as in both runs before *(measured: runs.txt)*. Each is a late copy of a call no judge ever took, as read above.
- **So the record passes the stage D reading**: its six conditions, and point 3 as the owner's answer wrote it. By V5-45 stage D's code may merge. Nothing was changed after the run.
- **The writes-only record**, run again at the same commit as a check, though (p) asks for none: `ok leader-path`, and its four files came byte for byte *(checked: a diff)*.
