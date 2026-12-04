# The kernel's design: the judge, the row store and the apply

This page is the design of slice 1a's kernel, written before its code. It is a design, not code. It was revised after two reviews, one on the spec and the model (findings S1 to S21) and one on speed and simplicity (findings F1 to F19); section 8 lists each finding and what it changed. Code and commits can cite this page by section, as "DESIGN 2.7".

## Where the build is (2026-12-04)

The commits of each step that has some, by subject, oldest first. This block says nothing about state: what each step left open, and what comes next, is in [STATUS](../../STATUS.md) ("Next", item 4, and the builder's lines).

- **0.1** "fix(sim): the leader-path model refuses retry behind a live call", "docs(models): the leader-path model answers retry, and which hashes moved" and "docs(models): the leader-path page says retry where the model answers it".
- **0.2** "docs(spec): writer-judging.11's evidence names the model's new answers", "fix(sim): a dropped proposal refuses its plain writes moved, naming the target", "docs(models): a dropped proposal's answers, and that no hash moved" and "spec: route-smart.1 says how a client reads a moved with no row".
- **0.3** "refactor(sim): the leader-path plants name the ledger ids they break", "docs(models): the leader-path page names plants by ledger id, with the old names mapped" and "fix(sim): plants s01, s02, s09, s13 and s17 name the ledger ids they break".
- **0.4** "spec(shapes): the kernel's first bytes, drawn on the page before any code", "spec(shapes): finish the first bytes' edit: question 4's journal half", "docs(status): the kernel's first bytes and its other calls, as builder's lines", "spec(notes): item 36 says what SHAPES section 12 now holds", "spec(shapes): field states that read too settled, and what stays owed", "spec(shapes): the ask's stream, number, floor and number before", "spec(notes): item 36 follows question 9's close and question 34's gap", "docs(status): the ask's numbers as a builder's line, and the key's split" and "spec(shapes): four state cells that read too settled".
- **0.5** "docs(models): the kernel's writes-only and stage-D readings on the leader-path page", "feat(sim): a writes-only switch for the leader-path world", "feat(sim-run): --writes-only in the lead modes, WRITES_ONLY in run.sh", "test(models): the model's writes-only baseline, run by the reading" and "docs(kernel, status): step 0.5's build line and builder's lines"; after its review, "docs(models): s10 in the writes-only reading counts if reached", "fix(sim-run): a reached s10 that no seed catches fails the writes-only plants", "test(sim): a drawn call made a write carries the guard any write would", "test(sim): the writes-only lists are checked against the leader-path page", "test(models): the stage-B plants run again by s10's changed reading", "test(sim): writes-only moves a whole seed only from its first call", "docs(sim, models): server code under writes-only draws as in the heal", "fix(sim-run): --only and lead-path refuse what the run does not hold" and "docs(kernel, status): step 0.5's review fixes, by subject".
- **A1** "feat(kernel, wire): two empty crates and the walls they keep", "docs(crates): the wire and kernel pages, and CLAUDE.md names them", "fix(kernel, wire): a test-only item no longer hides the lines below it", "fix(kernel, wire): the walls ban build-time settings and included files", "fix(sim): a test-only item no longer hides the lines below it", "fix(kernel, wire): the walls ban #[path] and code picked by the target", "docs(status): step A1's builder's lines, and the loop measured once", "fix(kernel, wire): the walls read strings and comments as the compiler does", "fix(kernel, wire): a line with an item after its attribute ends a test module's head", "fix(kernel, wire): the walls refuse a crate root outside src/", "fix(kernel, wire): a cfg in the walls reads only a feature or test", "fix(kernel, wire): the walls see a typed number and a float literal" and "docs(kernel, wire, status): the walls make a native and WASM split less likely, not impossible".
- **A2** "spec(shapes): the slot's hash gets two check values", "feat(wire): whole numbers, the strict reader and the one usize bridge", "feat(wire): bytes and text, a length then the bytes", "feat(wire): the CRC-32, slice-by-8 with tables built at compile time", "feat(wire): a version, as a position and as a 63-bit number", "feat(wire): a partition's slot, FNV-1a 64 masked", "test(sim): the world's slot is the slot SHAPES gives, checked against wire", "test(wire): random bytes are read strictly, in their one legal form" and "docs(wire, kernel, status): step A2's pages and builder's lines".
- **A3** "feat(wire): a value, written, read strictly, walked and compared", "feat(wire): set and remove a field inside a value's bytes, by data 5's laws" and "docs(wire, kernel, status): step A3's pages and builder's lines"; after its review, "fix(wire): refuse a step that names what a JavaScript value inherits", "perf(wire): equals sorts an object's keys past 16, not one by one", "feat(wire): find a value's tag at any depth, for the judge's refusal" and "docs(kernel): step A3's review fixes, by subject".
- **A4** "spec(shapes): what a key's steps may hold, and a record's one legal form", "spec(notes): item 50 says what slice 1 picked for the two applies", "feat(wire): a change, its key as two lists of steps (SHAPES 5.1)", "feat(wire): a record, written in place and read strictly (SHAPES 5.2)", "feat(wire): a batch, sealed in place under one checksum (SHAPES 5.3)", "fix(wire): two lists of steps compare by their own bytes", "feat(wire): the parts of an ask the judge reads (SHAPES 7.5)" and "docs(wire, kernel, status): step A4's pages and builder's lines"; at its finish, "test(wire): random bytes are read strictly as one write of an ask" and "docs(wire, kernel): step A4's finish, by subject"; after its review, "perf(wire): a read batch is walked by its structure, and opened once read", "fix(wire): a strict read keeps wide objects' keys in a room the caller gives", "feat(wire): the edits walk a change's path in place", "test(wire): a change's golden file carries its kind byte", "test(wire): goldens for a long record, wide numbers and a stream past 2^53", "test(wire): each golden file holds its meaning as a line of JSON", "docs(kernel, status): CP1's counting allocator gets a home outside the workspace" and "docs(kernel): step A4's review fixes, by subject".
- **A5** "spec(shapes): a group's record offsets count from 1", "feat(sim): the plain model's own SHAPES codec, read against the goldens", "feat(sim): the plain model writes SHAPES's batches, with term and offset" and "docs(sim, wire, kernel, status): step A5's pages and builder's lines"; after its review, "fix(sim): the wall reads strings, characters and comments as the compiler does", "fix(sim): the wall reads every file the crate builds", "fix(sim): no file between the two sides carries the path's code", "spec(shapes): change type 3 must be understood in a record of any kind", "fix(sim): the plain codec refuses change type 3 in a kind it may skip", "spec(shapes): a reader refuses a position past the version's split", "fix(sim): the plain codec refuses a position past the version's split", "test(sim): run the drop route in SHAPES's form" and "docs(sim, kernel, status): step A5's review fixes, by subject".
- **The check after A4, 0.5 and A5** "fix(kernel, wire, sim): a unit test module ends at the brace that closes it", "fix(sim): the wall bans written macros and reads a raw name as its name", "fix(sim): the wall sees a crate in a use group and reads the whole manifest", "docs(sim, kernel, status): what the sim wall's word scan cannot follow", "docs(wire, status): a warm room needs the keys of every wide object open at once", "test(wire): a key twice past 16 is found whatever its two values hold", "test(wire): the allocation scan leaves out only the room's type and maker", "test(wire): the seeded wide-object check sorts its keys, not a std set", "fix(wire): a batch opens only with the mark its read gave", "fix(sim): the plain codec refuses a batch shorter than an empty one as wire does", "docs(wire, sim, status): two readers may name bytes with several faults differently", "test(sim): the drop test counts compared batches from the drop, not before it", "test(sim-run): a plant reached on a seed and never caught reads as a miss, end to end", "test(sim): a stage-B plant's monitors are exactly its row in the page's plant tables", "docs(kernel, status): a number step past 2^53 where a write is issued is open, for the owner", "docs(status): three of step A4 and A5's lines name the rule they hold" and "docs(kernel): the check after A4, 0.5 and A5, by subject".
- **B1** "feat(kernel): the door, its views and the tally", "feat(sim): the kernel's path drives the kernel through its door", "feat(sim): the kernel's event tables, E12's first", "feat(sim-run): the path dial and the kernel's event tables" and "docs(kernel, sim, status): step B1's pages and builder's lines"; after its review, "fix(sim): the kernel's path sends a stale guard SHAPES cannot hold as one it can", "docs(sim-run, status): RULE_OFF switches nothing in the runner; --off does", "docs(kernel, sim): new_copy takes kag-c0 with or without calls, as built", "fix(kernel): the wall holds CP7: no static, atomic, lock or address", "fix(kernel): the door tests switch every rule on; gate 2 runs the kernel alone", "fix(sim-run): a mode run in a unit test leaves the panic hook alone", "feat(sim): the kernel's path stops on an effect its call does not hand on", "docs(kernel, status): the WASM build compiles the kernel and runs none of it", "docs(kernel, status): gate 10 cannot bite row-store.1 at step B2; an open point", "docs(kernel, status): the first-green-seeds point names step B7's seeds too", "docs(kernel, status): step B7 makes the scripts' runner generic over the path", "docs(kernel, status): the trace hashes the kernel's rows in the kernel's order", "test(sim): no test file of sim names the kernel crate", "refactor(sim): the event bench takes the world's slot count" and "docs(kernel): step B1's review fixes, by subject"; after the check of those fixes, "fix(kernel): the wall reads a pointer format as the compiler does", "test(kernel): the door's arming test bites with no shell variable", "docs(probes): P2's script writes its results into the tree it runs from", "docs(sim): the test wall's page names the event bench and its word limit", "docs(kernel, status): step B4 pins which effects each adapter call hands on", "docs(kernel): the check of step B1's fixes, by subject" and "docs(kernel): the notes left for B5, B6 and D2 go in their step rows".
- **B2** "docs(kernel, status): row-store.1's sites, and its bite at step B2", "feat(kernel): long rows kept apart, their buffers on a free list", "feat(kernel): one place in sixteen words, and row-store.1's first marker", "feat(kernel): the key index, split into 64 small tables", "feat(kernel): chunks of places, row numbers, and a region's share" and "docs(kernel, status): step B2's pages and builder's lines"; after its review, "test(kernel): a key of 88 bytes is held inline when its value is empty", "test(kernel): a find asks about the ids of the key's whole hash only", "test(kernel): a remove makes a hole found before it stale", "test(kernel): a shorter value writes only the words it covers", "perf(kernel): a row inline is read out of its words in one copy", "docs(kernel, status): the store test of row-store.1 stays after step B4", "docs(kernel, status): a same-length field write reaches write_at by wire's span", "docs(kernel): the key index's comments say what grow walks and how big a table gets", "docs(kernel): the notes of step B2's reviews go in their step rows" and "docs(kernel): step B2's review fixes, by subject"; after the check of those fixes, "test(kernel): a remove that shifts nothing makes an older hole stale too", "docs(kernel, wire, status): a same-length field write goes in place only through objects", "perf(kernel): a read of no bytes fills no buffer", "docs(kernel): a key index table holds at most 2^31 slots", "docs(kernel): B3's row gives each key shape its own count of empty tables" and "docs(kernel): the check of step B2's fixes, by subject".
- **B3** "docs(kernel, status): PK8's bar written before its first run; PK3's and PK4's open", "feat(kernel): the kernel says whether its counters are built in", "perf(kernel): the bench against best, find and set, words and bytes", "test(wire): equals against the strict read at each width from 17 keys", "fix(perf): the bench's size line reads the kernel's chunk size", "perf(kernel): step B3's readings against best, and the bench's page", "docs(perf): the bench's page reads its runs as the files hold them" and "docs(kernel, status): step B3's pages and builder's lines"; after its review, "fix(perf): the bench calls both place forms alike, for PK8", "fix(perf): the bench's cold form runs on a store of its own", "perf(perf): the bench counts how raw counters spread over the key index", "perf(perf): a kept run of the bench says what made it", "perf(kernel): step B3's readings again, every one in a kept file", "docs(kernel, status): big-endian counters crowd the key index's tables", "docs(kernel, status): the pages read step B3's runs as kept", "docs(kernel): step B5's judge warms its asks as the bench does", "docs(kernel, status): PK1's bar is loose until the frame is whole", "docs(wire): equals says what a deep row out of order costs", "docs(kernel, status): what equals costs in the judge is an open point" and "docs(kernel): step B3's review fixes, by subject"; after the check of those fixes, "fix(perf): calls.mjs reads the calls in each form's timed round", "fix(perf): run.sh checks the call shape before a kept run", "fix(perf): run.sh marks new files and root changes as not committed", "perf(perf): three kept runs of the bench with each round a function", "docs(kernel, status): gate 9 runs the bench through run.sh and its call check", "docs(kernel, status): PK1's part frame is an open point, read against a spread", "docs(kernel): the notes of the check of step B3's fixes go in their rows", "docs(kernel, status): a bound on a probe's length does not spread counters", "test(perf): a cold form run on the store of words stops the bench", "docs(status): the cold form's own store is tested by a plant" and "docs(kernel): the check of step B3's fixes, by subject".
- **B4** "feat(wire): leaf_span, where a field write's old leaf sits", "feat(kernel): the fold and the apply from bytes (step B4)", "test(sim): pin which effects each Path call of the kernel's path hands on", "feat(sim): the kernel's event tables for E7 from bytes and E11", "docs(kernel, sim, status): step B4's pages and builder's lines", "perf(kernel): step B4's three kept runs of the bench" and "docs(kernel): step B4's size, counted"; after its reviews, "spec(shapes): a whole-row set of the row's own value leaves it as it was", "fix(kernel): a whole-row set of the row's own value leaves it as it was", "fix(sim): the model's path marks a whole-row set of the row's own value the same", "fix(kernel, sim): a notice says the row is gone only after a whole remove", "test(kernel, sim): a follower's log end stays its applied state", "test(kernel, sim): each way a fold goes, with its flags and version", "refactor(kernel): the fold takes a field path and a value, not a change", "perf(kernel): a field write of another length is spliced, not walked twice", "docs(sim): Path::apply says which count each path gives the trace" and "docs(kernel, sim, status): step B4's review fixes, by subject"; after the check of those fixes, "docs(kernel, wire, status): two NaNs with other bits are an open point until B11", "docs(wire, kernel, status): a leaf of another length is spliced, as the fold does", "docs(kernel): the notes of the check of step B4's fixes go in their rows", "docs(status): two of step B4's builder's lines name the rule they hold" and "docs(kernel): the check of step B4's fixes, by subject".
- **B5** "docs(kernel): step B5's calls on the design page before the code", "perf(kernel): a key index hole stays good while other tables change", "feat(kernel): the judge, its tables and the open batch (step B5)", "feat(sim): the kernel's event tables for E2's asks and E4's judge", "test(sim): the kernel's judge gives the model's answers and records", "perf(kernel): step B5's three kept runs of the bench" and "docs(kernel, sim, status): step B5's pages and builder's lines"; after its reviews, "docs(kernel, status): the apply keeps a log end the judge moved past", "fix(kernel, sim): a partial apply keeps the log end the judge moved past", "docs(kernel, status): nothing counts as committed before step B6", "perf(kernel): the stream table's hash spreads the slot", "fix(kernel): CP3's counters rise inside the finds they count", "fix(kernel): one key index find an ask, as CP3 says", "test(kernel): CP2's test reads the open batch itself", "test(sim): the seeded judge test runs in steps and applies part", "docs(kernel): the B5 row says what B5 built, and its size", "docs(kernel, status): B6's row carries what B5 left it", "docs(kernel): 5.6 names two costs the judge adds over best", "docs(kernel, status): PK1's part frame runs until B6, with less in it", "docs(kernel, status): the first green seeds on the kernel's path come at B8", "docs(kernel): small page fixes from step B5's review notes", "docs(kernel): where the build is after step B5's review fixes", "fix(kernel): the judge's tests build without the tally again" and "docs(kernel): B5's build line names its last fix"; after the check of those fixes, "docs(kernel, status): gate 1 checks the kernel's tests with no feature on", "docs(kernel, status): CP3 counts the slots a probe reads, beside its finds", "test(kernel): CP3 sees a probe walked again from its start", "docs(kernel, status): the step's room in the key index counts each key once", "fix(kernel): the step's room in the key index counts each key once", "docs(kernel, status): CP2 counts in the open batch, and a scan sees a copy", "fix(kernel): CP2 counts in the open batch, and a scan sees a copy", "docs(kernel): B7's row tells B4's plan as history", "test(sim): steps of many asks on many keys grow the key index's tables", "docs(kernel, sim): the READMEs name the seeded run on many keys", "perf(kernel): three kept runs of the bench after the check of B5's review fixes" and "docs(kernel): B5's build line and size after the check of its review fixes".

## Before you read

What it designs: the kernel's judge, row store and apply, in Rust. No I/O, deterministic, no `unsafe`, `no_std`, with `rule!` markers. The kernel runs in the leader-path world through `trait Path`, in place of `ModelPath`, so the same seeds, configurations, scripts, monitors, minima and plants run against it. The plain model stays the oracle. The stream behind a call (`kag-c0`, `stream-numbers.12` to `.16`) is built last; its code merges only once models/call-stream meets DEV-03's 85 % (V5-44 item 3). Not in scope: threads, the journal, sockets, the addon (1b); the client, the live link, the deriver, the recorder and `data`'s fold (later in 1a). The deriver's design owns the mark checks; this design reserves their place (stage M).

**Marks.** *(counted)* counted from files. *(checked: file)* read there. *(measured)* a run gave it; the run is named. *(measured once outside the repo, provisional)* a throwaway loop or a scratch crate gave it; what it measured is named, and it is not a pin. *(reasoned)* argued, not run. *(a guess)* a guess. A size is always a guess and says so. No number is new unless a mark says where it came from. A line number in a mark is as the file stood when this design was written, before stage 0; later commits move them.

**Pages it cites.** **BUILD** is the build plan, `docs/v5-space/BUILD.md` on the `design` branch. **SHAPES** is [spec/SHAPES.md](../../spec/SHAPES.md), the bytes; **ROWSTORE** is [spec/ROWSTORE.md](../../spec/ROWSTORE.md), the row store on paper; **NOTES** is [spec/NOTES.md](../../spec/NOTES.md); **the ledger** is [spec/ledger.json](../../spec/ledger.json); V5-n are decisions ([docs/DECISIONS.md](../../docs/DECISIONS.md) from V5-25). **The page**, with no other page named, is the leader-path model's page, [models/leader-path/README.md](../../models/leader-path/README.md): its events E1 to E15, its plants, its minima, its scripts and its record. **Best** is the fastest form of the performance pass, [probes/p4-perf/best](../../probes/p4-perf/best/README.md). A file named with no folder is in `crates/sim/src` (`lead.rs`, `lead_path.rs`, `lead_plain.rs`, `lead_client.rs`, `lead_monitor.rs`), or is sim-run's `main.rs` or the `rule` crate's `lib.rs`, as the line says.

**Words.**
- **Path**: the trait in `crates/sim/src/lead.rs` the world calls on each copy, one value per server and group *(checked: lead.rs:596)*.
- **ModelPath**: the model's path, `lead_path.rs`. **The plain model**: `lead_plain.rs`, the oracle the monitors compare with.
- **KernelPath**: the new adapter in `sim` that implements `Path` by driving the kernel.
- **Group**: the kernel's state for one group on one copy (ROWSTORE's "region").
- **Chunks**: the resource's list of chunks of places, shared by its groups (ROWSTORE part 4).
- **The door**: the one way into a `Group` that changes it, `Group::step`.
- **The tail**: the records past the applied index that this copy holds facts for: those it judged in its current term, and those its gain folded.
- **Marker**: `rule!("id", { ... })` or `rule!("id", expr, off = expr)`. The **off form** is what runs when a test switches that one id off *(checked: crates/rule/src/lib.rs)*.
- **Writes-only**: a world setting with no calls and no server code, for the stage before calls exist.
- **`kag-c0`**: the form of the stream behind a call the owner chose (V5-44). **`ka-c0`**: the page's control, a form whose writer does not wait behind a call, so a writer's order can break; it shows the `order` monitor can see a break.

---

## 0. The picks, one line each

| # | Question | Pick | Why |
|---|---|---|---|
| 1 | New crates | `wire` (no deps) and `kernel` (`wire`, `rule`); `sim → kernel → wire` | The world still drives `raft::RawNode` in 1a *(checked: lead.rs `drain`)*; the kernel takes Raft's facts as numbers and bytes |
| 2 | Where markers live | in `kernel` only | `wire` has no deps, and `rule!` needs the `rule` crate |
| 3 | The kernel's API | the door, `step(&mut Chunks, Input, &mut Effects)`, plus `&self` views | One place to arm switches; a fixed surface for 1b's `Node`; `Input::Asks` takes a slice, so hash-first warming lives inside |
| 4 | Bytes | SHAPES from the first write, after stage 0 edits SHAPES | BUILD 3.2: final shapes from the first write; the spec steers (spec/README: the pages the build is steered by) |
| 5 | The plain model's bytes | its own SHAPES encoder and decoder in `sim`, a test oracle, never shipped | Keeps `append` an exact byte compare *(checked: lead_monitor.rs)* |
| 6 | Where the row key ends | a count of row-key steps, the steps, a count of field-path steps, the steps; written into SHAPES 5.1 at stage 0 | The world mixes depths in one resource *(checked: lead_client.rs `fixed_keys`)*, a departure from `record-key.1` and `call-path.1` ("the resource's depth"). Named, logged, and an open point before SHAPES is fixed for the build (7.2) |
| 7 | Record fields 5 to 7 | stream `u64`, number `varint`, floor `varint` | Every copy prunes kept answers at the floor (`stream-numbers.9`) |
| 8 | Batch field 4, the index | left out | The bytes are made before Raft gives the index *(reasoned)* |
| 9 | A record with no change | kind 1, the key, an outcome `u8` (1 a resend refused, then its code; 2 a remove of nothing; 3 a call taken) | As the model writes *(checked: lead_path.rs header)* |
| 10 | A place | 128 bytes as `[u64; 16]`: five words of facts, 88 bytes of key and value, packed lean (2.3) | ROWSTORE part 2 needs atomic words in 1b with no lock and no `unsafe`; holding bytes in 1a would hide that cost from 1a's pins. The cost is a named line with its own pin (PK8) |
| 11 | The key index | split: 64 small open-addressing tables picked by the hash's top bits, `u64` entries, an overlay tag bit, backward-shift delete | ROWSTORE part 2 and NOTES 44: no table grows in one long step *(checked)*. 64 is a dial |
| 12 | Row numbers | from `Chunks`, owned outside the `Group` and passed into `step` | ROWSTORE part 4: a row number is an index in the resource's chunk list *(checked)*. In 1a each KernelPath owns one; in 1b both groups share one, with no shared state between steps |
| 13 | The tail | one FIFO of tail rows (2.6): it holds each record's apply facts and its reply; a small side list holds answers with no record of their own | One structure replaces the dirty list, the parts pool and the waits. A reset costs the tail, not every place |
| 14 | When the log-end facts reset | at a loss and at a drop, over the tail rows only | ROWSTORE part 6 asks only that the judged tail's places go back *(checked)*. The world calls `lost` before `gained` *(checked: lead.rs ~2266 to 2306)* |
| 15 | Batch numbers | a local batch number stamped at seal; `appended` writes one row | ModelPath walks every wait and kept answer at each append *(checked: lead_path.rs `appended`)* |
| 16 | The stream table | a slab with its own index; kept answers in a `VecDeque` per stream, from a pool | Simpler than an inline ring; keeps capacity |
| 17 | The CRC | one slice-by-8 pass over the sealed batch, at seal | The head comes first and is known only at seal, so a running CRC needs a combine step *(reasoned)* |
| 18 | The slot | FNV-1a 64 over the partition step's payload, masked by a power-of-two slot count | Equals the world's `slot_of` with 2 slots *(checked: lead.rs:681)*; no division a record |
| 19 | The edit laws | byte functions in `wire::edit`, called from `kernel::fold`, which holds the markers | Pure code in `wire`; rule sites in the kernel |
| 20 | A field write below a non-object | copy `data` 5 where SHAPES has bytes (a text or bytes root spread into keys `0`, `1`, ...); below an array, a clean `{}`, a named split from `data` 5 (7.2) | Refusing by name needs the log-end value, which slice 1's judge does not keep (ROWSTORE part 1), and would turn on part of `shape-rule.2` (slice 4) early |
| 21 | The judge's order | ModelPath's, with `client-sessions.7` (2.5) | *(checked: lead_path.rs `judge`, `rules`, `refuse`)* |
| 22 | A dropped proposal's answers | one table by class (2.7): plain writes refused `moved` naming the target (or `no-leader` when Raft names none); calls `unknown` | `writer-judging.11`; `moved` already carries a server (SHAPES 7.5 ANSWER field 7) and the client sends to it (`route-smart.1`) *(checked: lead_client.rs:528)* |
| 23 | Plants | by rule id, one switch per id, table `KERNEL_PLANTS`, one process per id | The switch holds one id at a time; the hit flag is one per process *(checked: rule lib.rs)* |
| 24 | M1p's id | `judged-writes.4`, joined with G2 | The ledger's evidence names it there *(checked: ledger; lead.rs PLANTS row)* |
| 25 | Not plantable on the kernel | M4, M2c, M2t, s14, s09 | 4.4 says why for each |
| 26 | The twin and the input log | dropped | The world already compares every judgement, batch and apply in lockstep with the plain model *(checked: lead.rs ~2521, ~2849, ~3565 to 3600)* |
| 27 | Event tables | in `sim` (`kernel_events.rs`), run by `cargo test` and by `sim-run kernel-events --off <id>` | They prove a marker bites before the world can run, with no switch inside `cargo test` |
| 28 | The `ka-c0` control | the kernel with `stream-numbers.16` off for the whole run; it takes no kernel plants | No product flag for a test control |
| 29 | Stage 0 | the model meets the spec, and SHAPES is edited, before any kernel byte | The branch's rule: a change to behaviour changes the spec first |

---

## 1. Crate shape

### 1.1 What is added and changed

| Crate | In 1a | std | Depends on | Holds | Unsafe |
|---|---|---|---|---|---|
| `wire` | new | `no_std` + `alloc` | nothing | byte forms only: SHAPES 1, 2, 3.2, 4, 5.1 to 5.3, the CRC, `AskParts`; the edit laws on value bytes | none |
| `kernel` | new | `no_std` + `alloc` | `wire`, `rule` | `Chunks` and the group machine: row store, judge, batcher, tail, apply, leadership events, take, reads; calls and the stream last | none |
| `rule` | as is | `no_std` (std only under `switch-env`) | nothing | the marker | none |
| `raft` | as is | `no_std` | nothing | etcd's Raft, ported | none |
| `sim` | changed | `no_std` | `raft`, `kernel`, `wire`, `rule` | adds `lead_kernel.rs` (KernelPath), `lead_plain_shapes.rs` (the plain model's SHAPES codec, a test oracle) and `kernel_events.rs` (the event tables) | none |
| `sim-run` | changed | std | `sim`, `rule` (`switch-env`) | `--path model\|kernel`, `--writes-only`, `kernel-events`, `lead-plants --only <id>` | none |
| `wasm` | compiles the kernel for wasm32 inside `sim`; no entry of its byte ABI reaches it yet (7.2) | | | no change of its own | as today |

BUILD 2.1 gives the kernel the deps `wire` and `raft` *(checked: BUILD 2.1)*. In 1a the world drives Raft, so the kernel gains the `raft` edge in 1b *(reasoned)*. `flow`, `io` and `node` are not in 1a.

### 1.2 The walls, as tests

Edges: `sim → kernel → wire`, `kernel → rule`, `sim → raft`. The kernel never names a `sim` type, so there is no cycle *(reasoned)*.

| Test | Checks |
|---|---|
| `crates/wire/tests/rules.rs` | no `std`, no hashed std containers, no floats, no `unsafe`, no `usize`/`isize` outside `src/num.rs`, no dependency |
| `crates/kernel/tests/rules.rs` | the same; deps exactly `wire` and `rule`; no file names `sim`, `raft`, a clock or a random source (holds `fold-all.3` and part of `writer-judging.4`); no `static`, atomic, lock or address (CP7, since B1's review) |
| `crates/sim/tests/rules.rs` | deps `raft`, `kernel`, `wire`, `rule`; `lead_plain.rs` and `lead_plain_shapes.rs` name none of `kernel`, `wire`, `lead_path`, `lead_kernel`; `lead_path.rs` and `lead_kernel.rs` name neither `lead_plain` nor `lead_plain_shapes`; no other file but `lead_kernel.rs` and `kernel_events.rs` names `kernel` or `wire`; `lead.rs` and `num.rs` make no `use` public and name no module of the path side. Today it keeps the plain model and the path apart *(checked: sim's rules.rs `shared_code`, `bridges` and `broken_in`)* |

The kernel's and wire's walls hold more than this table: build-time settings, included files, `#[path]`, a crate root outside `src/lib.rs`, typed and float literals, and any `cfg` that reads more than a feature or `test` *(checked: each crate's `tests/rules.rs`; STATUS's walls line)*.

Both new crates take `[lints] workspace = true` *(checked: Cargo.toml)*. The WASM build is 32-bit and the native one 64-bit, so no machine-sized number may sit in state. The scans make that likely, not certain: a word scan cannot see a `usize` the compiler infers (risk 10) *(reasoned)*.

### 1.3 Features, and the switch that must not leak

- `kernel/switch = ["rule/switch"]`: test builds only. `kernel::SWITCHED` is `true` only with it.
- `kernel/tally`: the counters the minima read, and `Effects.judged` for the `judge` monitor. Off, both compile to nothing *(reasoned)*.
- `sim` turns on `switch` and `tally`. `sim-run` turns on `rule/switch-env`.

Cargo unifies features over one build, so a workspace-wide `cargo build` or `cargo test` switches the kernel's markers on too *(measured once outside the repo, provisional: Cargo's feature unification, seen in a scratch two-crate workspace; checked: rule lib.rs)*. So a test inside `kernel` cannot assert `!SWITCHED`: a workspace-wide run would fail it *(reasoned)*. The guards:
- the bench lives outside the workspace and asserts `!kernel::SWITCHED` and no `tally` (CP6);
- a gate, `node tools/kernel-switch.mjs`, runs `cargo tree -p kernel -e normal,features -f '{p} [{f}]'`, which prints each package with the features on for it, and fails if any package in the kernel's own graph has `switch` or `switch-env` on, or any `feature "switch"` edge shows *(reasoned: `-p kernel` unifies only the kernel's own graph)*. It reads each package's own features, not only the edges: the root's features are not drawn as edges, so `default = ["switch"]` in the kernel's manifest, or a default feature under another name that turns on `rule/switch`, shows no `rule feature "switch"` line *(measured once outside the repo, provisional: both planted in a scratch copy of the workspace after A1; the tool caught both, while the count of `feature "switch"` edges was 0 in each and `rule` showed `[switch]`)*. It runs again with `--features switch` and must see the switch there, so it can fail;
- the WASM crate is built alone (`cargo build -p wasm --target wasm32-unknown-unknown --release`), since `switch-env` makes `rule` use std *(checked: rule lib.rs)*.

---

## 2. Modules and types

### 2.1 `wire`

| File | SHAPES | Holds |
|---|---|---|
| `num.rs` | 1 | the one `usize` bridge; varint (shortest form only), zigzag, fixed little-endian ints; `#[inline]` on hot helpers, since no LTO is set *(checked: Cargo.toml)* |
| `text.rs` | 1 | length, then UTF-8 |
| `version.rs` | 3.1, 3.2 | `Version { epoch, seq }` and its 63-bit pack; the 16/47 split as one constant (question 7, the owner's) |
| `slot.rs` | 2 | `slot_of(payload, mask) -> u16`: FNV-1a 64, `& mask` |
| `crc.rs` | 5.3 | CRC-32/IEEE, slice-by-8, tables at compile time |
| `value.rs` | 4 | write, walk, skip, find a field, equals. Tags 1 to 5, 7, 8 on the path to green, and 9, 10 since A3, since the edits' edges need them; 6 refused by name until its own commit (B11). A strict read finds a key twice in the caller's room for keys (`Keys`), kept from read to read, so a warm read makes no heap call; a walk by structure skips that check for bytes already read |
| `edit.rs` | 4 | `set_at` and `remove_at` on value bytes, each giving `Changed` or `Same` (3.6); the path is a `FieldPath`, a slice of steps or a change's own steps where they sit in its bytes, so an apply copies no path; from B4, the span of a leaf's bytes in the value, given only where every step walks an object that holds the field and after `set_at`'s own checks, so a same-length field write there stays in place, and one of another length is spliced in with no second walk (2.3; the splice since B4's review) |
| `change.rs` | 5.1 | the key in its two lists (3.3), `at`, the value |
| `record.rs` | 5.2 | a writer into an open batch buffer; a strict reader in place; mark fields (bit 6) read strictly; an unknown tail skipped (11.11) |
| `batch.rs` | 5.3 | head reserved, records appended in place, length and count filled at seal, then one CRC pass; a strict reader that refuses by name and never panics, and gives a mark (`Checked`) that `open` takes to open the same bytes again with only the length and the head checked; a read batch's records walked by their structure |
| `ask.rs` | 7.5 | `AskParts<'a>` only: the fields the judge reads, the copy number (field 8) among them, and the change's bytes as a slice. The frame reader is 1b's. In `wire` so 1b's link thread and the kernel share it (`links.8`) |
| `hand.rs` | 10.2 | stage D |

### 2.2 `kernel`

| File | Holds | Rule ids at its sites | Built in |
|---|---|---|---|
| `input.rs`, `effect.rs`, `view.rs` | the door and the read views (2.4) | | B1 |
| `group.rs` | `Group`: owns the rest; `step` matches `Input` and calls one function | | B1 |
| `chunks.rs` | `Chunks`: the resource's list of chunks; `take()` gives a chunk number; row number = chunk × size + index; size a power of two; grows by a chunk, never copies *(checked: ROWSTORE part 4)* | | B2 |
| `place.rs` | one place, `[u64; 16]` (2.3) | `row-store.1` (a new place's log-end facts) | B2 |
| `index.rs` | key to row number: 64 tables picked by the hash's top 6 bits; each open addressing, linear probing, entries `hash << 32 \| (id + 1)`, 0 empty, a tag bit for overlay ids, backward-shift delete, grows alone; no answer hangs on a walk of it. A find can go on from where an earlier one stopped while its table has neither grown nor had a remove, and the judge first gives each table room for a step's keys, so each ask finds once (CP3; B5's review) | | B2 |
| `big.rs` | a longer row's bytes kept apart, buffers reused through a free list | | B2 |
| `fold.rs` | calls `wire::edit`; the version moves even when the value does not | `fold-all.1`, `row-version.1` | B4 |
| `apply.rs` | apply from tail rows or from bytes; followers hash a batch's keys first, then apply in order; a key in the overlay moved to its place (B5) | `row-store.1` (the key index looked at before a new place), `row-store.2`, `.9`, `stream-numbers.5` (the applied mark), `record-key.1` (the slot a record is noted in, B5) | B4, B5, B6 |
| `overlay.rs` | keys judged with no place yet: key bytes in a ring arena whose head moves at apply; per entry `ve`, here-at-log-end, the key's 32-bit hash. A key leaves at its first record applied, as the model's does, so no count of pending records is kept *(decided at B5; this row first named one)* | (`fold-all.2` sits where the judge reads it, `end.rs`) | B5 |
| `end.rs` | the log-end facts of a key: place, overlay, or (0, 0) not there | `writer-judging.1`, `judged-writes.4` (presence for a remove), `fold-all.2` | B5 |
| `streams.rs` | `(slot, stream)` to a slab id through its own index; per stream the mark applied and at the log end, and the kept answers (number, code, version, current, and what holds the record: the index of its entry, or a local batch number with the top bit set until that batch commits, one unit on both layers, 2.6) in a `VecDeque` per stream and layer; the pool is a dial (7.2) | `stream-numbers.4`, `.8`, `.9` (`.6` and `.7` sit in the judge's order, `judge.rs`) | B5 |
| `seq.rs`, `time.rs` | slot sequences and writer time, applied and at the log end; the next record offset | (`slot-sequence.1` sits where the record writer reads the sequence, `batch.rs`; `writer-time.3` at the seal, B6) | B5 |
| `judge.rs` | the stage list (2.5), each ask warmed first, its key index find made then and gone on from when judged (CP3) | `judged-writes.1`, `.4`, `.6`; `client-sessions.7`; `record-key.1`; `stream-numbers.6`, `.7` | B5 |
| `batch.rs` | the open batch and the record writer (B5); the seal, with writer time and the CRC (B6) | `slot-sequence.1`, `stream-numbers.5` (the record's number), at B5; `writer-time.3`, `batch-checksum.1`, at B6 | B5, B6 |
| `tail.rs` | the tail FIFO, batch rows, the side list of rests (2.6) | `writer-judging.2`, `.10` (`row-store.9` sits where the apply picks its way, `apply.rs`) | B6 |
| `lead.rs` | gained, lost, dropped, cut | `writer-judging.3`, `.5`, `.11` | B7 |
| `window.rs` | take, notices, listen, saved copies, reads as of the last take | `row-store.3`, `.4` | B8 |
| `tally.rs` | counters (feature `tally`) | | B1 |
| `calls.rs` | the take record, the running calls, a copy of a live call waiting, calls handed up, call answers | `stream-numbers.5` (call site), `.8` (second site), `writer-judging.10` (call site) | D1 |
| `hand.rs` | hand-ins: own guard only, the slot leader's stream, late ones dropped | `writer-judging.9`, `stream-numbers.12`, `.13` | D2 |
| `run_stream.rs` | `retry` while a run of the writer's call to the partition is live | `stream-numbers.16` | D3 |
| (stage M) | marks: a marked write's take, a refusal that raises a mark, a bare mark's entry | `srchi-marks.6`, `.9`, `.10`, `.12`; `.11` and `.14` are reads (`marks(name)`) | with the deriver's design |

One `Group` per `Path` value, since `Path` is one per copy per group. `Chunks` is passed into `step` and the views, never held, so two groups can share one with no shared state between steps *(reasoned)*.

### 2.3 The place

128 bytes, two cache lines, as in the probe *(checked: ROWSTORE part 4, measured there at 1.80 times the rate at a million rows)*. The first five words are the facts:

| Word | Holds |
|---|---|
| 0 | `va`: the version as applied |
| 1 | `ve`: the version at the log end |
| 2 | the take mark and where the saved copy is |
| 3 | where a long row's bytes are (`big`) |
| 4 | key length, value length, flags: here applied (`pa`), here at the log end (`pe`), inline |

Words 5 to 15 hold 88 bytes of key and value. The judge reads word 1 and `pe` only. A place is given at a key's first apply and never to another key in slice 1 (`row-store.7` is slice 3).

**Lean words.** Safe Rust reads a `u64` as bytes only by packing. So `place.rs` is written to pack little:
- the judge packs the ask's key into words once per ask, into a scratch `[u64; 11]`, and compares word for word;
- the apply writes only the words the new value covers;
- a same-length field write stays in place, but only where `wire::edit::set_at` would splice the new leaf into the old bytes: where every step of the path walks into an object that holds the field. There `wire` hands back where the old leaf's bytes sit in the value, their start and length, as it walks the path, and the fold writes the new leaf's bytes there with `Place::write_at`. First it makes `set_at`'s own checks, in `set_at`'s order: a step by an inherited name is refused, a leaf that `Leaf::is` the new value gives `Same` (never a compare of the bytes: an object written over an equal one is a change), and a write that would nest past 60 is refused (`TooDeep`), whatever the judge did before. A leaf of another length found the same way is spliced in: the bytes before it, the new leaf and the bytes after it are set as the whole value, with no second walk of the path, since there `set_at`'s row is that splice at any length *(since B4's review)*. A test sees which way a write went only by the way the fold names: a splice sent back through `set_at` gives the same row, so only its cost would show it, in PK3's frame, whose bar is open (7.2) *(found at the check of B4's fixes)*. A step that walks an array is never written in place, even at the same length, since `set_at` makes a clean `{}` there (3.6). That write, and every other the span does not find, unpacks the value, runs `set_at` and sets the whole value. So the row, the answer and each refusal are `set_at`'s, and this way of writing decides nothing of the open point below an array (7.2). `crates/wire/tests/edit.rs` pins what it leans on. The kernel cannot find the span itself, since its wall bars an address (B4) *(since B2's review; only where every step walks an object, and with the depth check, since the check of its fixes)*.

The cost is named (5.6, line "place in words") and pinned (PK8). A loop with a key compare and a 32-byte value set at a million random places gave lean words 1.28 to 2.11 times a byte form's time a step *(measured once outside the repo, provisional: a scratch loop timing places in words against places in bytes, one run of 3 rounds on a shared 4-core box; a loop, not the kernel)*.

### 2.4 The door

```rust
// kernel/src/input.rs
pub struct GroupOpts { pub resource: [u8; 16], pub group: u16, pub slots: u32 /* power of two */ }
pub struct Entry<'a> { pub index: u64, pub term: u64, pub data: &'a [u8] }
pub struct Ask<'a> { pub reply: Reply, pub parts: wire::ask::AskParts<'a> } // B1: each ask with its token
pub enum Input<'a> {
    Asks(&'a [Ask<'a>]),                                    // E2, E4: keys hashed, entries and places warmed, then judged in order
    HandIn(&'a [u8]),                                       // E3: SHAPES 10.2 bytes (stage D)
    Seal { clock: u64 },                                    // E5
    Appended { index: u64, term: u64 },                     // E5
    Dropped { target: Option<u32>, tail: &'a [Entry<'a>] }, // E5 drop (writer-judging.11)
    Committed { index: u64 },                               // E6
    Apply(Entry<'a>),                                       // E7, E11
    Gained { term: u64, tail: &'a [Entry<'a>] },            // E8
    Lost,                                                   // E9
    Cut { from: u64 },                                      // E10
    Take,                                                   // E13
    Listen(bool),
}
// kernel/src/effect.rs
pub struct Reply { pub link: u32, pub tag: u32, pub ask: u64, pub session: u64 } // carried and echoed, never read
pub struct Answer { pub reply: Reply, pub copy: u64, pub code: u8, pub version: Option<Version>,
                    pub current: Option<Version>, pub skipped: bool, pub server: Option<u32> }
pub struct Effects {
    pub answers: Vec<Answer>, pub batch: Vec<u8>, pub notices: Vec<Notice>,
    pub arena: Vec<u8>, pub calls: Vec<CallUp>, pub listened: bool, pub made: u32,
    #[cfg(feature = "tally")] pub judged: Vec<Judged>,
}
impl Group {
    pub fn new(o: &GroupOpts) -> Group;   // panics if slots is not a power of two
    pub fn step(&mut self, c: &mut Chunks, i: Input<'_>, fx: &mut Effects);
}
```

- `step` clears `fx` and keeps its capacity, so buffers stop growing in steady state *(reasoned)*.
- `Seal` fills the open batch's head, writer time and CRC, then swaps the sealed bytes into `fx.batch`. The open batch takes the buffer the caller left in `fx.batch`, which `step` cleared with its room kept, so the free list is the caller's: it takes the batch out by swap, never by copy, and leaves a free buffer there before the next seal. In 1a that is one allocation a batch, since Raft keeps the entry; in the bench and in 1b, buffers come back after apply *(reasoned; the free list moved to the caller at B6, since only the caller sees when an entry's buffer is let go)*. A seal of no record gives no batch. A seal panics on a copy that leads in no term, since the head names one, and while the batch sealed before it has no index, since `Appended` writes the newest batch row's index: each seal is appended, or dropped (2.7), before the next *(decided at B6)*.
- The kernel reads the ask's copy number (SHAPES 7.5 field 8) from `AskParts`, for `client-sessions.7`. `Reply` is an opaque token it echoes. `AskParts` holds no link or tag, so each ask comes with its `Reply` (`Ask`), and an answer's `copy` is the ask's, a `u64` as the field reads; the simulator's adapter narrows it to the world's `u32` *(built: B1)*.
- `Verdict` is the model's less the forms `kag-c0` does not use: `Taken`, `Nothing`, `Conflict`, `Refused`, `Gap`, `Retry`, `Repeat`, `NoLeader`, `Call`, `Dropped`, `Waits` *(checked: lead.rs `enum Verdict`; `Busy` becomes `Retry` at stage 0.1)*.
- A kernel fault panics with the rule id in its text; `overflow-checks` stays on in release *(checked: Cargo.toml)*.

### 2.5 The judge's order

ModelPath's order, held under `writer-judging.7` *(checked: lead_path.rs `judge`, `rules`, `refuse`)*:

1. a copy of a call whose run is live in this term waits for that run's answer (stage D; `stream-numbers.8`'s second site);
2. at or below the stream's log-end mark: a repeat, answered from its kept answer once that has committed, or `skipped` once not kept (`stream-numbers.4`, `.7`, `.8`);
3. `before` above the mark: `gap`, at once (`stream-numbers.6`);
4. a live run of this writer's call to this partition: `retry`, at once (`stream-numbers.16`, stage D, last);
5. a call: the take (stage D);
6. the shape check: a field write to a row not there at the log end is refused `absent-row` (`judged-writes.6`);
7. the version guard against the log-end version, else (0, 0) (`judged-writes.1`);
8. a remove of nothing: a record with no change, answered done with the row's version as it stands (`judged-writes.4`);
9. the take: the slot's next sequence from the log end, the record into the open batch, the log-end facts set (place, or the overlay for a new key), a tail row pushed, the mark raised, the answer kept.

**A final refusal** (a stale guard's `conflict`, `absent-row`) is placed by `client-sessions.7` *(checked: ledger; lead_path.rs `refuse`, ~880)*:
- **a first send** (copy 0): no record. Its answer rests on the log end it was judged on: the open batch if that holds records, else the newest batch not yet committed, else it goes at once;
- **a resend** (copy 1 or more): logged as a record with no change and outcome 1, and answered once that record commits (`writer-judging.2`).

A `skipped` answer rests on the log end the same way. Until stage D, steps 1, 4 and 5 are absent, and a call is refused with an internal code the writes-only world never meets. Through B5 a call never reaches the judge: the adapter in `sim` panics on one, naming D1 (`lead_kernel.rs`, `not_built`), and no world that sends one runs on the kernel's path before D *(checked at B5's review)*. Until stage M, a marked ask is refused the same way; nothing sends one before the deriver. The kernel has no free list, so ModelPath's `gone` map has no twin *(checked: lead_path.rs `facts`)*.

**Asks the world never sends**, each refused by name with a unit test: the five guard kinds past `version` (SHAPES 7.5 field 15 says slice 1 refuses them by name); writes to two partitions in one ask, `cross-partition` (13); an ask with more than one write, until the slice page says how one is judged; a field path that names one of `Object.prototype`'s twelve names, which `wire`'s edits refuse (`wire::edit::names_inherited`, 3.6); value tags 6, 9, 10 until B11, at any depth of a value and not only at its top, since an array or bytes can sit inside an object (`wire` reads 9 and 10 from A3, and its strict read refuses 6 at every depth; the judge finds 9 and 10 with `wire::value::find_tag`, so no row holds an array or bytes before then); an insert (change type 3) and a change that carries `at`, since the judge takes no insert in slice 1, so the apply's stop on one stays a fault *(decided at B5)*; a write that would nest past 60, which `set_at` refuses (`TooDeep`). Each is refused at once after the stream check, with no record and no change to the log end, as `gap` is. Where SHAPES 11.7 has no name yet, the names are owed to the slice page (SHAPES 11.7's last line), and the kernel uses one internal code that never ships, 255 (`judge::LEFT_OUT`) (7.3 item 6).

### 2.6 The tail

One structure, in `tail.rs`, holds what the commit lag needs:

- **A tail row**, one a record: its batch number; its place's row number or overlay id; kind and outcome; code; the record's version (or the row's for a remove of nothing, or `current` for a refusal); the value's span and the field path's span in the batch; and, for a record this copy judged, its `Reply` and copy. About 80 bytes *(reasoned)*. A gain's fold pushes rows with no reply.
- **A batch row**, one a batch: its local batch number, its Raft index (0 until appended), its term, whether this copy judged it in this term.
- **Rests**, a small list: answers with no record of their own (a first send's refusal, a `skipped`, a repeat waiting on a kept answer), each with the batch number it rests on.

What each event does:
- **judge**: pushes a tail row for a record; or a rest.
- **seal**: pushes a batch row; the next batch number is one more. Numbers are `u64` and never wrap.
- **appended(index, term)**: writes the newest batch row's index. One write, not a walk.
- **committed(c)**: moves a cursor over batch rows whose index is at or below `c`, emits their tail rows' answers, and emits the rests whose batch is now committed. Kept answers name what holds their record in one unit on both layers: an entry's index, or the local number of its batch with the top bit set (`BATCH`), which no index reaches. The judge writes the batch number on the log end; the commit's walk writes the entry's index there for each record of each batch it walks, and the apply writes it on the applied layer. So both layers hold an entry's index for every committed record, and B7's loss copies one unit *(built: B6)*. Answers go in the order judged: each tail row's answer, and each rest due, in the order the judge made them *(built: B6)*.
- **apply(e)**: if the oldest batch row has `e`'s index and term and was judged in the current term (`row-store.9`), the apply reads its tail rows: place, version, kind and spans, with no parse and no hash (`row-store.2`). Else it reads the entry's own bytes. Either way it pops the rows of entries at or below `e.index`. A key in the overlay moves to its place at its first whole-row set applied, the take that put it there, and from then on the place holds the key's log-end facts, as the model's path does; the overlay row's hash moves the index entry with no new hash *(decided at B5: the model keeps no count of a key's pending records, and a count would split the kernel's log end from the model's while a key's later records wait)*. So the new place takes the overlay's log-end facts, not its record's, and the apply leaves a place's log-end facts as they are when their version is past the record's: a copy that judged past what it applied keeps its log end through the apply. On a copy that never judged, the log end is never past the record, so the apply writes both versions there as before *(decided at B5's review: with the record's own facts, a copy that judged two records of a key and applied the first refused a guard of the second's version)*.
- **lost**: every tail row's place goes back (`ve = va`, `pe = pa`); the overlay is dropped, and its ids leave the key index; each stream's log-end layer, the slots' sequences and the writer time go back to their applied layers, here or at the next gain's start, where ModelPath's `reset_end` does it (B7 picks); every waiting answer is `unknown` (`writer-judging.3`); the tail and the rests are cleared *(the overlay's ids and the stream, sequence and time layers named at B5's review)*.
- **dropped**: 2.7.
- **gained(term, tail)**: folds the tail from the log's bytes into the places' `ve` and the overlay, the stream table, sequences, time and next offset (`writer-judging.5`), pushing tail rows with no reply. B6 builds only a gain with nothing to fold: a copy with no record applied, no tail and an empty tail given, which takes the term; every other gain panics naming B7, which builds the fold *(decided at B6: the seal needs a term, and the event tables' first leader gains on a new copy)*.

So a reset costs the tail, never a walk of every place (PK7). The leader's apply writes `va` only; a follower's writes both versions *(reasoned)*.

### 2.7 A dropped proposal

When Raft drops the batch just sealed (a transfer, say), each answer that rests on it is answered at once, by class *(checked: ledger `writer-judging.11`; lead_path.rs `dropped`, ~1634; lead.rs ~2849)*:

| Class | Answer |
|---|---|
| a taken plain write in the batch | `moved` with `where` = the target, or `no-leader` when Raft names no target |
| a resend's logged refusal in the batch | as above |
| a remove of nothing in the batch | as above |
| a first send's refusal or a `skipped` resting on the batch | as above: its judgement rested on a log end that will never be |
| a repeat waiting on a kept answer in the batch | as above |
| a call whose take record is in the batch | `unknown` |
| a call whose hand-in the batch held (stage D) | `unknown` |

Answers resting on batches already appended keep waiting for their commit. Then the log end is built again as at a gain: the tail rows' places go back, the overlay is dropped, every remaining batch row loses its parts (it applies from bytes), and the tail is folded. A drop is rare, so the simple form wins over keeping overlay ids alive *(reasoned)*. The last four rows of the table are a reading of `writer-judging.11` ("each plain write in it"), logged at stage 0.2. Before the trait gains it, `raft-leader-transfer.2` (a write refused on arrival during a transfer) belongs to whoever drives Raft: the world in 1a, the kernel in 1b. In 1a a write that arrives during a transfer is judged, dropped and refused through this table, with the same answer *(reasoned)*.

### 2.8 Path method to kernel function

| `Path` method | Kernel | The adapter's own work (sim only) |
|---|---|---|
| `new_copy(server, group, opt)` | `Chunks::new`, `Group::new` | accepts only the built options, `kag-c0` in stage B and `ka-c0` too in stage D, else panics "not built for the kernel". It is given no configuration, so it cannot refuse calls: in stage B a call stops its seed at `judge` with a panic naming D1, and stage B's runs are writes-only because the run asks for it *(built: B1)* |
| `judge(ask, out) -> Judged` | `step(Asks(&[parts]))`; `fx.judged[0]`, `fx.answers` | encodes the world's key, path, value and guard into a reused buffer with `wire`; a guard whose sequence is past SHAPES 3's 47 bits (the world's stale draw on a key never known) goes as the largest sequence a version holds, which also matches none *(built: B1's review)*; keeps calls' `Ask` in a map by reply |
| `batch(clock)` | `step(Seal { clock })`; `fx.batch` by swap | |
| `appended(index, term)` | `step(Appended { .. })` | |
| `dropped(target, tail, out)` | `step(Dropped { .. })` | builds `Entry` views over `&[LogEntry]`; the trait gains `target` at stage 0.2 |
| `committed(c, out)` | `step(Committed { index: c })` | |
| `apply(e) -> u32` | `step(Apply(e))`; `fx.made` | none: the kernel's apply reads the entry's bytes with `wire::batch::read`, which checks the CRC, standing in for 1b's receiver (`batch-checksum.1`), so the adapter checks none *(built: B4)*. In 1b, where a link thread has checked a batch, the apply may open it with `Checked` and skip the second pass |
| `gained(term, tail)` | `step(Gained { .. })` | as `dropped` |
| `lost(out)` | `step(Lost)` | |
| `cut(from)` | `step(Cut { from })`: no row changes *(checked: ROWSTORE part 6)* | |
| `hand_in(h, out)` | `step(HandIn(bytes))` (stage D) | encodes 10.2 bytes with `wire::hand` |
| `take() -> Taken` | `step(Take)` | maps call replies back to the world's `Ask` |
| `listen(on)` | `step(Listen(on))`; it switches at the next take | |
| `applied()`, `taken()` | `view::applied`, `view::taken` | |
| `rows`, `table`, `log_end` | `view::rows`, `view::table`, `view::log_end` (cold code) | converts items; sorts none: each monitor sorts both sides before it compares, and the rows go into a sum that no order changes *(checked at B1: lead_monitor.rs `sorted`, `Digest`)*. The trace's end-of-seed dump hashes the rows in the path's own order, so the same rows give the kernel's path a different trace hash than the model's; that is fine while no gate compares the two paths' trace hashes (gate 6 reads ModelPath's alone) *(checked at B1's review: lead.rs, the dump of `c.path.rows`)* |
| `tally()` | `view::tally` | to `PathTally` |
| `read`, `read_pass`, `key_at` | `view::read`, `view::read_pass`, `view::key_at`, as of the last take (`row-store.3`) | encodes the key; copies to a `Vec` |
| `Plantable::set_plant(p)` | none | looks the plant up in `KERNEL_PLANTS` and keeps the rule id |
| `carry_from`, `set_free_list` | none | the trait's no-ops *(checked: lead.rs `Plantable` comment)* |

### 2.9 The adapter

```rust
pub struct KernelPath { chunks: kernel::Chunks, g: kernel::Group, fx: kernel::Effects,
                        scratch: Vec<u8>, calls: BTreeMap<u64, Ask>, off: Option<&'static str> }
```

At the start of every `Path` call it arms the switch: `rule::switch_off(id)` if this copy is planted, else `rule::switch_all_on()`. The plant runner runs a planted world and a clean world one after the other on one thread *(checked: sim-run main.rs; no thread is spawned)*, so arming per call keeps both right *(reasoned)*. Under `ka-c0` it arms `stream-numbers.16` off for the whole run. Plain answers are rebuilt from `Reply`; only calls need the map. After each step it checks that the kernel filled only the parts of `Effects` that `Path` call hands on (answers where the call has an `out`, judgements at an ask or a hand-in, the batch at a seal, notices, their bytes, calls and the listener's flag at a take, `made` at an apply), and stops the run by name otherwise, so an effect put out at the wrong input is never dropped unseen *(built: B1's review)*. One function gives each input's mask and every call steps through it, so a test pins every call's mask *(built: B4)*.

---

## 3. Bytes

### 3.1 SHAPES from the first write, after SHAPES is edited

The kernel writes SHAPES bytes from its first commit (BUILD 3.2). Stage 0.4 first edits the drafts the kernel needs, so the goldens are cut from SHAPES, not from this page. Each edit is a draft change, which SHAPES 0 allows with no card; none is a shape a user reads; each is one logged builder's line (V5-40 item 5) *(checked: SHAPES 0; V5-40)*. ModelPath keeps the model's bytes, so its record does not move.

### 3.2 Field by field

| Thing | Model's form *(checked: lead_path.rs header)* | SHAPES before stage 0.4 *(checked: SHAPES.md)* | Stage 0.4 writes, and the kernel follows |
|---|---|---|---|
| value | tags 1 to 5, 7, 8 | 4: tags 1 to 10 | as SHAPES |
| key | a count (1 or 2), partition and row as text; the field path apart | 5.1 field 2: one step list | 5.1 field 2 as two lists (3.3); 7.5 fields 12 and 14 follow, since they are "as 5.1" |
| record fields 1, 2, 4 | length, kind, sequence | the same | as SHAPES; kind bits 5 to 7 never set in slice 1 |
| field 3, more flags | none | only with bit 7 | never written |
| fields 5 to 7 | stream `u64`, number, floor | O, question 9 | stream `u64`, number `varint`, floor `varint`: question 9 answered for slice 1 |
| fields 8 to 10, mark | none | with bit 6 | read strictly; written from stage M. 5.2's "how a bare mark shows its slot is not drafted yet" stays owed, by stage M |
| field 11 | path, value | 5.1; "for an outcome, its key alone" | for an outcome: the key, then the outcome `u8` (pick 9) |
| batch field 1 | none | `u32` | as SHAPES |
| field 2, group | none | 18 bytes | as SHAPES; the sim's resource id is zero |
| field 3, term | none | `u64` | the copy's term, known from `Gained` |
| field 4, index | none | `u64`, question 4 | left out: question 4 answered |
| field 5, base offset | none | `u64` | the log end's next record offset, rebuilt at a gain; a group's first record has offset 1 (SHAPES 5.3, drawn at step A5) |
| fields 6 to 9 | time, count, records | time, entry kind, count, records | as SHAPES; kind 0 |
| field 10, CRC | none | over fields 1 to 9 | as SHAPES |
| section 2, slot | FNV-1a 64, low bit | "from its hash", unnamed | FNV-1a 64 over the partition step's payload (the text's UTF-8, or the number's varint), the low 12 bits for 4,096 slots. The TypeScript client must route the same way, so it is written on the page |

### 3.3 The key's split

`record-key.1`: a record's key is the row then its fields at depth 1, and the partition, the row, then its fields at depth 2 *(checked: ledger)*. `call-path.1` names "the resource's depth" *(checked: ledger)*. The world breaks that: one resource holds 8 rows at depth 1 and 2 rooms of 2 rows at depth 2 *(checked: lead_client.rs `fixed_keys`)*, and its `Key` type carries a row per key *(checked: lead.rs `Key`)*. So a reader of the world's records cannot learn the depth from the resource.

The pick for 1a: `varint` count of the row key's steps, those steps, `varint` count of the field path's steps, those steps; each step SHAPES 5.1's tag then payload.
- It is the model's own split with SHAPES's step tags *(checked: lead_path.rs ~303)*.
- It costs one byte a record over one list *(counted)*.
- The ask carries the same form (7.5 field 14 is "as 5.1"), so the change is copied once from ask to record (CP2).
- It does not touch `data-lane.3`: `data`'s lane takes objects, and a client's decoder joins the two lists *(checked: data 5 `seam/index.ts`)*.

The other way keeps SHAPES's one list and takes the depth from the resource. It needs the world brought to one depth per resource: a change to `Key`, `fixed_keys` and the partition digests, and a re-run of ModelPath's record (42 min 17 s last time) *(checked: models/leader-path README)*. That choice is an open point, settled before SHAPES is fixed for the build at slice 1's end (7.2).

### 3.4 The plain model reads SHAPES too

- `lead_plain_shapes.rs`: the plain model's own SHAPES encoder and decoder, written from the SHAPES tables, sharing no code with `wire` (1.2). It is a test oracle in `sim`, never shipped. BUILD 4.3's "the only second codec is the TypeScript client's" speaks of shipped code *(checked: BUILD 4.3)*.
- `Path` gains `const BYTES: Bytes`: `Model` by default, `Shapes` for KernelPath. `LeadWorld<P>` builds its plain model with `P::BYTES`, so ModelPath's traces and record stay byte for byte.
- The world passes the copy's term to `plain.batch`, and the plain model tracks the next record offset, so it writes the whole head and its own CRC, and `append` stays an exact compare *(checked: lead.rs, `self.plain.batch(group, server, term, clock)`)*.
- As built at step A5: the plain model counts the records it folds, so a batch's base offset is 1 plus the records in the copy's log, past the ones the batch holds. Under `Bytes::Shapes` it shows a row's key as SHAPES's row-key list, the bytes a record holds, so KernelPath's `rows`, `log_end`, `read_pass` and `key_at` give each key in the form a record holds it, not the model's (2.8). A K-b call's end record, which has no SHAPES form, stops the plain model under `Shapes`; the kernel builds `kag-c0` only. Before KernelPath exists, `crates/sim/tests/shapes_world.rs` runs the world with `Bytes::Shapes` on a test-only path: the model's path with SHAPES at its edge, which finds the next offset from the log's bytes at a gain and a drop, as the kernel will. Two seeds of every configuration, with calls and writes-only, end green on it for `kag-c0`. The seeds rarely drop a batch (none in 846,319 at step A5's review), so the scenario `transfer-drop` runs on it too: Raft drops a write's batch during a leader transfer, and the batches after the drop are compared. An offset or a term one too high, and a next offset kept past a drop, are caught by `append` *(measured: `cargo test --release -p sim --test shapes_world`)*. The plain model's own drop in SHAPES's form has a unit test *(checked: `lead_plain.rs`)*.

### 3.5 Goldens and fuzz

- `crates/wire/golden/*.txt`: one case a file: a first line of `= ` and the case's meaning as JSON, then each line hex bytes, then `#` and the SHAPES field. The bytes are made by hand from the edited SHAPES tables, never by an encoder; `crates/wire/README.md` gives the meaning's form.
- `wire`'s tests encode each case's meaning and compare bytes, and decode bytes and compare meaning. The plain codec's tests read the same files with a parser of their own. Later the TypeScript client's codec guard reads them too.
- The CRC's check value: CRC-32/IEEE of ASCII `123456789` is `0xCBF43926` *(measured once outside the repo, provisional: a scratch crate's CRC over those nine bytes; it is also CRC-32's published check value)*.
- `wire/tests/fuzz.rs` (B11): a seeded loop of random and mutated batches; a strict reader never panics, never reads past the end, and refuses by name.

### 3.6 The edit laws and `data` 5's edges

`wire::edit` holds NOTES 50's laws as `data` 5's lane applies them: a field write of `undefined` to a field the row lacks writes nothing; a remove of a field that holds `undefined` removes nothing; an intermediate that is not an object becomes a clean `{}`; a new key goes after the others. In `kernel::fold`, the version moves even when the value does not *(checked: NOTES 50; lead_path.rs header)*.

`data` 5 goes further in three places *(checked: NOTES 50)*:
- a field write on a row whose whole value is a text spreads its characters: `pathCopy('ab', ['x'], 1)` gives `{"0":"a","1":"b","x":1}`. The kernel copies it, since `fold-all.1` asks for the same row on both sides. A unit test pins it;
- below bytes, `data` 5 spreads the bytes into keys `0`, `1`, ... with their numbers, then the field. The kernel copies it. A unit test pins it;
- below an array, `data` 5 keeps the array and sets a named field on it. SHAPES 4 has no bytes for that *(checked: SHAPES 4, tag 9)*. The kernel makes a clean `{}`: a named split from `data` 5, an open point (7.2).

The names a value inherits are refused, not copied (`Inherited`, since the review of A2 and A3). `data` 5 reads a step as a property, so a prototype's name reads a function or a number a getter gives, and the two sides split both ways: a write of undefined to `toString` changes the row there, and a write of 0 to `toString.length`, or of 3 to three bytes' `byteLength`, does not *(checked: data 5's `leafAt`, `pathCopy` and `pathDelete` run on each case)*. `wire` refuses `Object.prototype`'s twelve names at any step of a write or a remove (`wire::edit::names_inherited`, from the path alone), and in a write a step below bytes that is not an index or `length`, since every other name reads a `Uint8Array`'s prototype, which differs between engines (7.2).

The world makes no text whole row and no array *(checked: lead_client.rs `value`; lead.rs `enum Val`)*. Refusing these writes by name was weighed and rejected: the judge would need the log-end value, which slice 1 does not keep (ROWSTORE part 1), and it would turn on part of `shape-rule.2` (slice 4, `bad-shape`) three slices early *(checked: ledger)*.

### 3.7 The CRC

`batch-checksum.1`: one CRC-32/IEEE per batch over fields 1 to 9, made where the batch is made and checked once by each receiver *(checked: ledger)*. Slice-by-8 in safe Rust, tables at compile time, one pass over the sealed batch. Slice-by-8 took 31 ns for a 60-byte record, against 123 ns byte at a time *(measured once outside the repo, provisional: a scratch crate timing both forms over a 60-byte record, best of 9)*: about 13 % of the probe's 242 ns *(arithmetic)*. A faster CRC needs SIMD, so `unsafe` or an outside crate; the kernel takes neither. The marker sits in the kernel's seal. Best ran with the checksum off *(checked: best's README)*, so the CRC is a named line of the ratio.

---

## 4. Rules and plants

### 4.1 Stage B: 28 switchable ids

Each id exists in the ledger, slice 1 *(checked: spec/ledger.json)*, and has at most three sites. Forms: a block (off: skipped), a guard (off: lets all through), a value (off: the plain input). An `off` expression reads only values the marked code reads too, since without `switch` the macro drops it *(checked: rule lib.rs; Cargo.toml `unused_variables = "deny"`)*. Each marker lands in the commit that writes its site.

| Id | Site | Off form | Page plants | Monitors expected |
|---|---|---|---|---|
| `writer-judging.1` | `end.rs` | value: `va` and `pa` for every read | M1, G1 | judge, guard, current |
| `judged-writes.4` | `judge.rs` (the record), `end.rs` (presence for a remove) | block: a remove of nothing logs nothing; and a remove reads `pa` | G2, M1p | judge, append, streams, finish, answers |
| `fold-all.2` | `end.rs` | guard: the overlay not looked at | M1o | judge, guard |
| `slot-sequence.1` | `batch.rs` | value: the applied sequence | M1s | judge, positions |
| `stream-numbers.4` | `streams.rs` | value: the applied mark | M1m | judge, streams |
| `stream-numbers.5` | `batch.rs` (the record's number), `apply.rs` (the applied mark) | value: the number written as 0; the mark not raised at apply | none | append, streams |
| `stream-numbers.6` | `judge.rs` | guard: no gap check | none | streams, order |
| `stream-numbers.7` | `judge.rs` | guard: a repeat judged again | none | judge, streams |
| `stream-numbers.8` | `streams.rs` | value: a kept answer taken as committed | s10 | answers, calls |
| `stream-numbers.9` | `streams.rs` prune | value: prune everything | none | answers |
| `client-sessions.7` | `judge.rs` | value: every refusal logged | none | judge, append |
| `judged-writes.1` | `judge.rs` | guard: every guard passes | none | guard, judge |
| `judged-writes.6` | `judge.rs` | guard: the field write is taken | G3 | judge |
| `record-key.1` | `judge.rs`, `apply.rs` | value: the slot from the whole row key | none | positions, append |
| `writer-time.3` | `batch.rs` | value: the clock as given | none | time |
| `batch-checksum.1` | `batch.rs` | value: CRC 0 | none | append; the apply's read, a kernel fault that names the id (since B4) |
| `writer-judging.2` | `tail.rs`, a resend's refusal | value: answered at once | X5 | answers |
| `writer-judging.10` | `tail.rs`, a taken answer | value: answered at once | X5 | answers |
| `writer-judging.3` | `lead.rs` lost | block: no `unknown` | X6 | answers |
| `writer-judging.5` | `lead.rs`: the reset, the tail fold, the overlay drop | block | M2, M2r, X3 | judge, gain, guard |
| `writer-judging.11` | `lead.rs` dropped | block: the dropped batch's log end kept | D1 | judge, gain |
| `row-store.1` | `place.rs` (B2), `apply.rs` (B4) | value and guard: the new place takes the record's version; the index skipped | X1, X2 | judge, guard, rows |
| `row-store.2` | `apply.rs` | value: always from bytes | none | the `from-parts` minimum; CP4 |
| `row-store.9` | `apply.rs`, `lead.rs` | guard: tail rows matched by index alone, kept across a loss | M3 | rows; a kernel fault naming `row-store.2` (a span outside its entry) |
| `fold-all.1` | `fold.rs` | block: field writes and field removes skipped, the version still moved | X7 | rows |
| `row-version.1` | `fold.rs` | value: a field write or a field remove leaves the version | none | rows |
| `row-store.3` | `window.rs` | value: read as applied now | M6 | reads |
| `row-store.4` | `window.rs` | block: no notice while listened | M7 | mirror |

28 ids *(counted)*. 17 carry 21 of the page's plants (X5 sits on two); 11 have no page plant and get the off form above, fixed before their first run, since T4 counts them. Off forms that differ from the model's (M3, M7, X7) may be caught by another monitor; each row lists the union, written before the run *(reasoned)*. s10's switch is here; its page reading (`call-unknown`) runs in stage D. In stage B it runs on `tail` writes-only seeds and counts only if reached.

### 4.2 Stage D: 4 more ids, 3 more sites

| Id | Site | Off form | Page plants |
|---|---|---|---|
| `stream-numbers.12` | `hand.rs` | value: the call's stream and number | s04 |
| `stream-numbers.13` | `hand.rs` | guard: a late hand-in judged | X4 |
| `writer-judging.9` | `hand.rs` | guard: no guard check on a hand-in | M5 |
| `stream-numbers.16` | `run_stream.rs` | guard: taken | s19; also the `ka-c0` control |
| `stream-numbers.5` (third site) | `calls.rs` | no take record | s03 (joined with the stage-B form) |
| `writer-judging.10` (second site) | `calls.rs` | a call answered at its handler's end | s15 (joined with X5's half) |
| `stream-numbers.8` (second site) | `calls.rs` | a copy of a live call judged as new | (joins s10) |

At the end: 32 switchable ids *(counted: 28 + 4)*. T4's 85 % (BUILD 2.5) means at least 24 of 28 at stage B's merge and 28 of 32 at stage D's *(arithmetic: 23.8 and 27.2, rounded up)*.

### 4.3 Ids held without a switch

- `writer-judging.7`, the order: one stage list in `judge.rs`, and the `judge` monitor, since the plain model judges in the same order. A swapped-order off form is an option if T4 needs it.
- `fold-all.3` and `writer-judging.4`: by structure, held by `kernel/tests/rules.rs`.
- `slot-table.1`: every slot is open in slice 1; a unit test only.
- `writer-time.1`, `.2`: 1b; `Path::batch` gives one clock *(checked: lead.rs)*.
- `raft-leader-transfer.2`: 1b, where the kernel drives Raft and reads `lead_transferee` *(checked: crates/raft/src/status.rs:56)*; in 1a, 2.7 gives the same answer.

### 4.4 The page's plants on `kag-c0`

The page builds 37 plants; 35 apply to `kag-c0` *(checked: lead.rs `Plant::BUILT`, `Plant::applies`)*. They split 27 + 5 + 3 *(counted)*:

| Kind | Plants | Count |
|---|---|---|
| On a kernel switch | stage B: M1, G1, M1p, G2, M1o, M1s, M1m, M2, M2r, X3, M3, M6, M7, X1, X2, X5, X6, X7, G3, D1, s10; stage D: M5, X4, s03, s04, s15, s19 | 27 |
| Not plantable on the kernel | M4 (`row-store.7`, slice 3); M2c and M2t (partial forms of `writer-judging.5`, which need code of their own); s14 (the slot leader's counter is the slot sequence, rebuilt by `writer-judging.5`'s fold, so there is no separate counter to forget); s09 (below) | 5 |
| The client's or the world's | s01, s02 (`stream-numbers.14`), s13 (`stream-numbers.15`) | 3 |

**s09.** Its planted form lives in three places: the client's exemption, the path's busy check skipped for an ask inside the live call, and the plain model's `first_form` *(checked: lead_client.rs ~294; lead_path.rs:947; lead.rs:3683)*. The kernel cannot tell an ask made inside a run's own handler once s09 has turned the run stream off *(checked: lead.rs:3154)*, so the plain model would pass the ask and the kernel would refuse it: `judge` fires, not `finish` *(reasoned)*. So s09 is not run with the kernel path, and the plain model's `first_form` stays off for kernel runs. This is written on the page before the first run.

So 30 of the 35 can run with the kernel path, 85.7 % *(arithmetic)*. One miss puts the page's plants under 85 % (7.3 item 2). Joined plants cannot be shown apart: M1 and G1; M1p and G2; M2, M2r and X3; X1 and X2; X5 and s15; s10 with `new:call.table`'s form. Splitting them needs new ids; slice 1 has one spare.

### 4.5 The runner

- `sim` gains `KERNEL_PLANTS`: one row per kernel rule id, with the page plants it stands for, the union of their configurations and scenarios, and the union of their monitors. A row with no page plant names its configuration and monitors from 4.1.
- `sim-run lead-plants --path kernel [--only <id>]` runs it. Each id runs in its own process with `RULE_HIT_FILE` set *(checked: rule lib.rs `HIT`, one a process)*. A row whose site was never reached is "unproven: not reached", never "caught".
- `sim-run kernel-events --off <id>` runs the event tables (5.2) with one id off, in its own process; at least one table must fail. This proves a marker bites before the world can run it.
- No `cargo test` switches a rule: it runs on threads and the switch is one atomic *(reasoned)*.
- The ledger's `sites` and `tests` stay empty: the gate requires it until the scan that fills them exists *(checked: tools/ledger-lib.mjs ~78 to 80)*. The markers do not touch the ledger, so they do not break the gate.

### 4.6 Model names to ledger ids (stage 0.3)

`PLANTS` rows move to ledger ids: G3 `judged-writes.3` to `.6` *(checked: lead.rs PLANTS; STATUS 2026-12-01)*; D1 `new:proposal.drop` to `writer-judging.11` (0.2); X4 `new:hand.late` to `stream-numbers.13`; s03 `new:call.take` to `.5`; s04 and s14 `new:hand.stream` to `.12`; s19 `new:call.busy` to `.16` (0.1). M1p stays `judged-writes.4`, as the ledger's evidence says. `new:call.table` is read under `stream-numbers.8`.

---

## 5. Tests and gates

### 5.1 By tier (BUILD 2.5)

| Tier | In 1a |
|---|---|
| T0 | lints; `tests/rules.rs` in `wire`, `kernel` and `sim` (1.2); the `cargo tree` check (1.3) |
| T1 | goldens; round trips; varint edges (0, 1, 127, 128, the largest `u64`, the smallest `i32`); every value tag; the edit laws and the text and bytes spreads; a seeded generator that `set_at` then reading the leaf gives the value set; place layout (`size_of` 128, `align_of`); index insert, find, delete, growth of one table alone; the tail's events; "judging asks one by one equals judging them as one slice" |
| T2 | the leader-path world with `--path kernel` (5.3) |
| T4 | 4.1 to 4.5 |
| T6 | not yet; the golden files are ready for the codec guard |
| T7 | the fuzz loop in `wire` (B11) |

### 5.2 Event tables

`crates/sim/src/kernel_events.rs` holds one table per page event, E2 to E13: a list of `Input`s and the `Effects` facts expected after each, written by hand from the page *(checked: models/leader-path README, E1 to E13)*. For example: a write at the mark is a repeat, above it with a gap is `gap` at once; a first send's stale guard is answered `conflict` with no record once its log end commits, a resend's is logged; a field write to a row not there is `absent-row`; an entry appended in the current term applies from tail rows, the same bytes under an older term from bytes, with the same rows; a loss resets only the tail's places; a gain folds the whole tail; a cut changes no row; a dropped batch's plain writes are refused `moved` with the target and its calls answer `unknown`; a read between takes shows the as-of-take bytes; a notice has no bytes while nothing listens. They run in milliseconds with no Raft. `cargo test -p sim` runs them all on; `sim-run kernel-events --off <id>` runs them with one id off. 1b's `Node` is tested against them when it takes over the drain order *(reasoned)*.

### 5.3 The leader-path record with the kernel

The runner's modes gain `--path model|kernel` (default `model`) and are made generic over `P: Path + Plantable` *(checked: they build `LeadWorld::<ModelPath>` today)*:
- `lead <config> <seed> <count> --option O` replays a seed *(checked: main.rs:96)*;
- `lead-sweep --option O [--configs ..] [--from --count --shard]` runs seeds *(checked: main.rs:228)*;
- `lead-cover` reads the sweeps' counts against the minima *(checked: main.rs:473)*;
- `lead-scripts`, `lead-plants`;
- `lead-path` stays what it is: the cost behind a call, `call_behind(opt)` *(checked: main.rs:825)*. It runs at stage D only.

`models/leader-path/run.sh` gains `CORE=model|kernel` (`PATHS` is taken) *(checked: run.sh)*.

**Stage B, writes-only.** `--writes-only` maps each configuration's call share to whole-row sets and turns server code off; the draws stay the same, so a seed changes only where it drew a call *(checked: lead_client.rs draws a kind against the shares)*. Before its first run, the page gets its reading (stage 0.5): the configurations, the minima (19 of 33: not the 9 read on `calls`, the 2 free-list ones, or the 3 `links` ones only a call drives, `unknown-running`, `no-leader-then-taken` and `rechains` *(counted from lead.rs `MINIMA` and where each counter rises, lead.rs and lead_client.rs)*; the list is fixed on the page), the stage-B plants and their monitors, and the not-plantable list. ModelPath runs it first as the baseline. The gate: `lead-sweep --option kag-c0 --path kernel --writes-only` green on 1,000 seeds of each of the 8 configurations *(checked: `Config::ALL`)*; `lead-cover` meets the writes-only minima; the scripts with no calls green; the stage-B plants of 4.1 caught by a monitor of their row; T4 at least 24 of 28. This reading never stands for the page's record.

**Stage D, the page's record.** `CORE=kernel OPTIONS="kag-c0 ka-c0"`, judged by the page's six conditions: 8,000 seeds and the deep sweep green; 31 of 33 minima (the free-list two wait for slice 3); the 30 runnable plants of 4.4; `lead-path`'s cost behind a call; the scripts with calls. The kernel's reading is written on the page before the first run: the control `ka-c0` takes no kernel plant (its one switch is in use), so on the control only the client's and the world's plants run; ModelPath's control ran 32 of 32 *(checked: models/leader-path README, Results)*.

### 5.4 Gates on every change

1. `cargo fmt --check`; `cargo clippy --workspace --all-targets -- -D warnings`; `cargo clippy -p kernel` with and without `--features switch`; and `cargo clippy -p kernel --all-targets` with no feature; each kernel line with `-- -D warnings`. The last one checks the kernel's own tests as gate 2's kernel-alone half builds them: a workspace build turns `tally` on, so a test that builds only with it is checked without it by no other line here, and gate 1 is the gate every commit runs *(since the check of B5's review fixes, which found the kernel's tests not building without `tally` for nine of those commits, an import only the tally's tests used, while each commit passed this gate as it stood)*.
2. `cargo test --release`; and `cargo test --release -p kernel` alone, since a workspace run builds the kernel with `switch` on (1.3) and so never tests it without *(since B1's review)*.
3. `cargo run -q --release -p raft-harness --bin raft-datadriven` ends `ok raft: 41 of 41 etcd files` *(checked: crates/raft-harness/README.md)*.
4. The WASM build of `sim`, alone. Since B1 it compiles the kernel for wasm32, but the module's byte ABI reaches only P2's world, so the linker drops the kernel's code: the gate shows the kernel builds for the target, not that it runs there *(checked at B1's review: none of the kernel's or the adapter's panic texts is in `fero_sim.wasm`)*. Running it there is 7.2's compare.
5. P2's bytes unchanged: `sh probes/p2/run.sh` ends `ok p2` with the same trace hashes; its world does not use the kernel *(reasoned)*.
6. ModelPath's trace hashes on a fixed seed block unchanged on every commit that touches `sim`, except a commit that says which hashes move and why (stage 0's do).
7. `node tools/rule-scan.mjs` ends `ok rule-scan`; `node tools/ledger-gate.mjs` ends `ok ledger-gate` on any spec change.
8. From B8 *(moved from B6 at B5's review: no seed goes green on the kernel's path before B8's take, `crates/sim/tests/kernel_path.rs`)*: a writes-only shard of `lead-sweep --path kernel` on the configurations built so far, inside the 30-second loop *(checked: BUILD, "The loop is itself a pin, fixed at 30 s")*. Full sweeps and all plants nightly.
9. From B3, on every change to `wire` or `kernel`: the relative pins (5.6), A B A B, the median of several rounds. They run through `perf/kernel-vs-best/run.sh`, which first runs the bench's `calls.mjs` and stops before the bench, exiting 1, if the two place forms are not called alike in their timed rounds, so PK8 is never read off forms called unlike; a run ends `ok kernel-vs-best`. After a change to `calls.mjs`, to `run.sh`, to either place form or to the toolchain, `node perf/kernel-vs-best/plants.mjs` ends `ok plants` too *(since the check of B3's fixes)*. Outside the 30-second loop.
10. Touched rules: for each id whose marker the diff adds or moves (from `rule-scan --list` on both sides of the diff), switch it off and see it bite: `sim-run kernel-events --off <id>` from the marker's commit, and `lead-plants --path kernel --only <id>` from B9 *(BUILD T4; V5-32 item 1)*. A site that no door input reaches yet bites in a named kernel test instead: the test runs a copy of its own test binary with the id switched off there and wants it red, as `tests/door.rs` runs a copy of its binary; the `kernel-events` run for that id starts with the step whose input first reaches one of its sites. So far one site is so: `row-store.1`'s in `place.rs` (`tests/store.rs`) *(since B2)*. That test stays its witness after B4: gate 10 runs it beside `kernel-events --off row-store.1`, and from B9 beside `lead-plants`. The id's two sites switch off together. Until the overlay gave a new place log-end facts past its record's, the site in `place.rs` changed nothing; since B5's review the apply hands it the overlay's facts, so it matters on a copy that judged past what it applied. Still no table can show it apart: with the id off, the site in `apply.rs` sends a whole-row set past the key index, so the set never reaches the overlay's key, and a red table or plant run comes from that site alone and would hide a site in `place.rs` that no longer bites (X1 and X2 cannot be shown apart, 4.4). So the store test stays that site's witness *(reasoned; since B2's review, and B5's review for the overlay's facts)*.
11. A commit that touches a `stream-numbers` site runs P5's two models and models/call-stream's required runs before it merges, as slices.json asks *(checked: spec/slices.json, slice 1 models)*.
12. CP1's allocation test (`perf/alloc/`, run by its own manifest, 5.5) and `node tools/kernel-switch.mjs`, which ends `ok kernel-switch` (1.3).

### 5.5 Counted pins (BUILD 2.3, no noise)

- **CP1**: no heap allocation a record in steady state, and at most one a batch (the buffer Raft keeps); none in the bench, where buffers come back. Its test is `perf/alloc/`, a crate outside the workspace with its own `[workspace]`, a path dependency on `kernel` and `wire`, and a counting global allocator, never shipped: warm a group, then judge, seal, append, commit and apply N sets, field writes, and removes and re-adds of known keys in steady streams, with records of wide rows (17 keys and more) among them. New keys and new streams are not steady state *(reasoned)*. It cannot be `kernel/tests/alloc.rs`: the workspace sets `unsafe_code = "forbid"`, which holds for test targets too, and a counting allocator needs one `unsafe impl GlobalAlloc` *(checked: a test planted in a scratch copy gave E0453, by the review of step A4; a crate outside the workspace built and counted)*. That one block is a second exception to CLAUDE.md's rule that `unsafe` sits only at the boundary with Node, so it waits on the owner (7.3 item 12). Until the owner says yes, CP1 is checked as `wire`'s reads and writers are: a scan of the files a record runs through for words that make a heap block, and the place and capacity of each buffer and room the caller gives (`crates/wire/tests/alloc.rs`). The scan cannot see a heap call made through a type it does not name.
- **CP2**: each record's bytes are written into the batch once; the change is copied from the ask once. Its test reads the open batch's own counters, counted inside `Open::put` as it writes: the records, their bytes, and the bytes of each change at the one call that copies it, `wire`'s record writer. No counter can see a copy into a buffer of its own made before that call, so a scan of the take's files, `judge.rs` and `batch.rs`, finds each word that copies bytes or makes a buffer (`to_vec`, `extend_from_slice`, `push`, `Vec`, `wire`'s writers and the like) only at the sites it names, each with how many times and why it makes no second copy (`tests/rules.rs`). The scan cannot see a copy made through a call it does not name *(the counters in the open batch and the scan since the check of B5's review fixes, which found the change's bytes counted by the judge from the change's length, so a copy made first into a buffer of its own passed)*.
- **CP3**: a judged record makes one key-index probe and one stream-table probe. Its test counts each table's finds, and the slots the key index's finds read, each inside the find or its walk, whoever makes it: so a probe walked again from its start shows as slots read, though going on from the warming counts no find *(the slots since the check of B5's review fixes, which found a walk again from the start passing every test)*.
- **CP4**: the leader's apply of its own entry hashes no key and parses no record.
- **CP5**: while nothing listens a notice is flags, place and version (`row-store.4`; a slice 1 pin) *(checked: slices.json)*.
- **CP6**: the bench has `kernel::SWITCHED == false` and no `tally`; `node tools/kernel-switch.mjs` finds no package with `switch` or `switch-env` on in the kernel's own graph, reading each package's features, not only the edges (1.3).
- **CP7**: the kernel takes no lock and builds without `std`.
- **CP8**: a plain write is never handed up: `Taken.calls` holds only calls (`writer-judging.9`) *(checked: slices.json)*.
- **CP9**: per judged and applied record in steady state, from `tally` counters: the distinct tables touched, and the bytes written outside the batch. Each bar is written from section 2 before B6's first run. It bites the same on any machine. *Written at B6, before its first run:* steady state is a whole-row set, or a field write of a leaf of its own length, on a key that has a place, in a stream already noted, its row inline (2.3), judged, sealed, appended, committed and applied from its tail rows. Section 2 names what such a record touches: at the judge, the key index's one find, the place's log-end facts (word 1 and `pe`, 2.3), the stream table's one find with the mark and a kept answer, and the slot's next sequence (2.5, step 9), and a tail row pushed (2.6); at the commit, the tail row's answer (2.6); at the apply, the tail row read and popped, the place's applied facts and the words the value covers (2.3), the slot's sequence and the stream's mark and kept answer on the applied layer (2.2, `apply.rs` and `streams.rs`), and one notice (2.2, `window.rs`; CP5). So the bars are: **tables: at most 6 a record**, the key index, the places, the stream table, the slot sequences, the tail rows and the window of notices, and 2 more a batch, the batch rows and writer time (2.6); none of the overlay, the long rows or the rests, which only a new key, a long row or an answer with no record of its own reach. **Bytes outside the batch: the value's bytes once, at the apply into its place (2.3), and beside them only the fixed items section 2 names**: a tail row (2.6), a kept answer and a mark on each of the stream's two layers (2.2), the slot's sequence on each layer, the place's facts at the judge and at the apply, and one notice; a batch adds its batch row, its index and writer time. So a record's bytes are its value's length plus a part that grows with nothing: not the key, the value, the rows held or the streams. Section 2 gives that part no number (the tail row's 80 bytes is reasoned, 2.6), so its number is a reading of the test, not a bar (7.2). The counts are `tally`'s `touched`, one at each site that reads or writes a table for a record or a batch, with the bytes the site writes; a touch at a site with no count does not show, as CP2's counters cannot see a copy they do not make, so `tally.rs` names what each table's count covers.
- **PK7** (counted): places reset at a loss or a drop, over tail rows: at most 1.

### 5.6 Timed relative pins, and what best never paid

Absolute bars wait for the quiet machine *(checked: V5-41 item 3)*. Relative pins run A B A B in one run, several rounds, the median taken; a bar only tightens *(checked: BUILD, "A pin never loosens")*. One form's runs spread by up to about 10 % on this box *(checked: best's README)*, so a timed pin sees only larger moves; the counted pins carry the rest.

**The reference** is best's Rust core, `p4-perf-best-addon` with its `node` feature off *(checked: probes/p4-perf/best/Cargo.toml)*. Best's kernel thread did 242 ns of work a record at a million rows, against the baseline's 947 *(checked: best's README; measured there, provisional)*. The bench is `perf/kernel-vs-best/`, outside the workspace, with its own `[workspace]`. To be like for like:
- its `[profile.release]` copies the workspace's: opt-level 3, overflow checks on, no LTO, no debug *(checked: both Cargo.toml files hold the same)*;
- best runs with huge pages off *(checked: best's README way 5a)*;
- both build their asks before the clock starts;
- best is driven through its public pieces: `judge::parse`, `Rows::find_all`, `Judge::decide`, `Judge::encode_in_place`, `Rows::apply_ops` *(checked: pub in best's judge.rs and rows.rs)*;
- both take every step, so saved copies stay bounded.

| Pin | Measures | Against | Bar, written before its first run |
|---|---|---|---|
| PK1 | judge, seal (CRC on), apply at once: whole-row sets on known keys, 1,000,000 rows | best, same records (its CRC off) | at most 1.8 times best's time a record *(guess-derived: a guess of 290 to 380 ns made while designing, plus 10 to 48 ns for words from the scratch loop of 2.3, over 242: 1.24 to 1.77, arithmetic)* |
| PK2 | the same at 10,000 rows | best | 1.8 times, as PK1 |
| PK3 | field writes on 2-field rows | best's field write | open since B3 (7.2): the rule, best's frame plus the named lines, gives no number, since three of the lines a field write pays carry no time a record |
| PK4 | a follower's apply from bytes | best's apply of a record | open since B3, as PK3 (7.2) |
| PK5 | `wire::crc` alone over the same sealed batches, ns a record | itself | its first green run; only tightens |
| PK6 | the apply after a lag of 4 batches over at once (cold places) | the kernel itself | its first green run; only tightens |
| PK8 | the frame with places in words over places in bytes | the kernel's own byte form | at most 48 ns a record more than the byte form's time, both from the same run *(derived at B3: the top of the line "places in words" below, 10 to 48 ns, which PK8 holds and PK1's bar already counts)*; above it, a finding against ROWSTORE part 2's form, looked into, not a silent switch |

**Read at B3**, the frame find and set at a million rows: PK1 1.35 to 1.43 times best, PK8 21 to 26 ns a record *(measured, provisional: eight runs made with B3's review fixes, each kept whole in perf/kernel-vs-best/results/)*. These are readings, not bars; the bars above were written before the first run and stand as written. B3's first runs read PK8 at 12.4 to 14.7 ns: the byte form then paid calls the kernel's did not, and B3's review had it called alike. perf/kernel-vs-best's `calls.mjs` checks it in the calls each form's timed round makes, and `run.sh` runs it before every kept run (gate 9) *(since the check of B3's fixes; before, it read only which methods had a function of their own anywhere in the bench)*.

**The frames grow step by step.** At B3 the kernel has only the store, so PK1's and PK8's frames are find and set on known keys: the key hashed, found in the key index and compared with its place's key, then the whole value and its version set. Best's frame is the same work through its own pieces, `Rows::find_all` and `Rows::apply_ops`, with its notices off. The judge, the seal with its CRC, the tail and the notices join the kernel's frame at the steps that build them (B4 to B6), and best's `judge::parse`, `Judge::decide` and `Judge::encode_in_place` and its notices join best's at the same time, so each frame stays like for like. At B4 the fold and the notices are reached only through a follower's apply from the log's bytes, which is PK4's frame, not the leader's step PK1 times; the leader's apply from tail rows that calls them comes at B6. So they join PK1's frame at B6, with best's notices, and the frame is as B3 left it through B4 *(decided at B4)*. PK1's bar holds its frame at every step *(since B3)*. From B3 until B6 the frame is only part of the step the bar was derived for, so there the bar is loose: at B3 the kernel reads 1.35 to 1.43, a fifth to a quarter under it *(measured, provisional)*, and a slip that costs less than that passes PK1. No bar for the part frame is written, since this page derives none and a bar read off a run pins nothing; whether PK1 needs one before B6 is the owner's, an open point (7.2). Until B6 a review reads the part frame against the spread of the runs kept on that frame: it keeps three runs made through `run.sh` at its commit, and if the middle of their three PK1 readings is above the highest PK1 of the frame's kept runs, that is a rise, looked into and written in STATUS before the step closes, with its cause found or the runs made again. It is a reading, not a bar: nothing fails on it, and the 1.8 stands. It takes the middle of three because one run alone moves across most of that spread: at B3 the frame's eleven kept runs read 1.327 to 1.429 with no change to the timed loop but one call a round *(measured, provisional: perf/kernel-vs-best's `run-1.txt` to `run-11.txt`)*. A step that grows the frame starts its own kept runs, and later reviews of that step read against them. From B6 the frame is the whole step and PK1 is read as derived *(found at B3's review; the reading made exact at the check of B3's fixes, which found that "a rise shows" named no line a run must cross)*. Until the judge's `Input::Asks` warms as pick 3 says (B5), the bench warms the kernel's frame itself with the store's public pieces, as best's `find_all` warms: the step's keys hashed first, then their index entries touched, then both cache lines of their places. Without it the frame took 1.75 to 2.04 times as long at a million rows, so the judge keeps that warming *(measured, provisional: perf/kernel-vs-best's `cold` form, on a store of its own, eight runs; since B3)*. At B5 the judge warms its asks so, and CP3 counts its probes, but the bench's frame stays B3's through B5, with the bench's own warming. The reason B5 gave, that nothing empties the open batch, the waiting answers or the kept answers before B6's seal and commit, so a round through the judge would grow them inside the clock, is weak: B5's review emptied them between rounds in a scratch frame and read no heap call a round once keys and streams were known *(measured once outside the repo, provisional)*. What that frame found holds the judge out until B6 does its part: best's rows hold an array, which the judge refuses until B11, and the judge alone read near 3 to 4 times what PK1's bar leaves it (B6's row) *(found at B5's review)*. The judge, best's `judge::parse`, `Judge::decide` and `Judge::encode_in_place`, and the end of the bench's own warming join PK1's frame together at B6; PK8 stays on the store frame, since only the place's form differs there *(decided at B5; an open point until B6, 7.2)*.

**What the kernel adds over best**, one line a cost, each with the pin that holds it:

| What | Why | Cost a record | Held by |
|---|---|---|---|
| the CRC | `batch-checksum.1` | 31 ns at 60 bytes *(measured once outside the repo, provisional; 3.7)*; followers pay it again | PK5, PK1 |
| places in words | ROWSTORE part 2 | 10 to 48 ns in a scratch loop *(arithmetic from the loop measured once outside the repo, 2.3)*; 21 to 26 ns in B3's find and set *(measured, provisional: PK8, eight runs)* | PK8 |
| the tail row | `row-store.2`, `writer-judging.10` | a push at judging, a pop at apply; about 80 bytes *(reasoned)* | CP1, CP9 |
| the apply comes later | Raft commits after a round trip | a place may be cold again: 0 to 80 ns *(a guess)* | PK6 |
| the stream table's probe | `stream-numbers.4` | one probe of its own index; the warming does not touch its entry, so with many writers it misses the cache: about 200 ns a record more at 64 writers of 4,096 slots than at one writer *(measured once outside the repo, provisional: B5's review, the judge alone at 496 ns against 290)* | CP3; PK1 from B6 |
| the walk of a value for left-out tags | 2.5: slice 1 refuses arrays and bytes at any depth, and inherited names and depth on a field write | `find_tag` walks every value the judge takes: about 65 to 70 ns a record on best's rows *(measured once outside the repo, provisional: B5's review)*, two thirds of best's whole step | PK1 from B6 |
| kept answers | `stream-numbers.8`, `.9`; on every copy | an insert and a prune at each apply | CP1, CP9 |
| the overlay | new keys before their place | only on an index miss | CP3 |
| the step's room in the key index | CP3's one find an ask, a step's new keys put after its warming | a count of each ask's table, one pass a step. Only when that count would grow a table are the step's hashes sorted, so each key counts once, however many asks name it: a hot key grows no table, and a table grows at most one doubling before its puts need it, since a known key counts as a new one would *(reasoned; B5's review, and the sort since the check of its fixes, which found one known key asked 4,096 times in a step growing its table from 8 slots to 16,384)* | CP3, PK1 |
| the head's term and base offset | SHAPES 5.3 | a batch, not a record | |
| `Judged` for the monitor | the world's `judge` | none in the bench: behind `tally` | CP6 |

The guess made while designing, for the kernel thread at a million rows, was 290 to 380 ns a record before words *(a guess)*. A large ratio is a finding to look into, not a reason to loosen. The time to change (one kernel rule edited, native and WASM rebuilt, 200 seeds run, bar 30 s) is judged on the quiet machine *(checked: BUILD 2.4)*.

---

## 6. Order of work

Small commits, each green on 5.4. Sizes are lines of Rust with tests and goldens; every size is a guess. For scale: `lead_path.rs` is 2,007 lines, `lead_plain.rs` 1,463 *(counted: wc, before stage 0; 2,192 and 1,605 after it)*; best's `store2.rs` 955, `judge.rs` 606, `kernel.rs` 331, `value.rs` 241 *(counted: wc)*.

**Stage 0. The model and the spec first** (no kernel code)

| # | Commit | Turns green | Size (guess) |
|---|---|---|---|
| 0.1 | `busy` becomes `retry` (`stream-numbers.16`, V5-44 item 1) in ModelPath, the plain model, the monitors, the world and `definite()`; s19's id | `kag-c0`'s plants and scripts; the record re-run | 60 |
| 0.2 | `Path::dropped` gains the target; ModelPath and the plain model answer by 2.7's table; the world's drop check follows the table; D1's id; the ledger's evidence for `writer-judging.11` | `transfer-drop`; D1 caught; the record re-run | 150 |
| 0.3 | the other `PLANTS` ids to ledger ids (4.6) | `lead-plants` catches unchanged | 30 |
| 0.4 | SHAPES 2, 5.1, 5.2, 5.3, 7.5 edited (3.2); questions 4 and 9 answered for slice 1; STATUS builder's lines (7.4) | `ledger-gate` | text |
| 0.5 | `--writes-only`; the writes-only and the kernel readings written on the page; ModelPath's writes-only baseline | the baseline recorded | 120 |

0.1 and 0.2 change answers, so each says which trace hashes move and why, and the record re-runs once after both (42 min 17 s last time) *(checked: leader-path README)*. It re-ran on 2026-12-03: 33 min 1 s with 3 jobs, `ok leader-path`, and only `kag-c0`'s digests and the plant rows' ids moved *(checked: leader-path README)*.

**Stage A. Walls and bytes** (A1 may start beside stage 0; A2 waits for 0.4)

| # | Commit | Turns green | Size (guess) |
|---|---|---|---|
| A1 | empty `wire` and `kernel`, lints, the three walls, the `cargo tree` check, the loop time measured | T0 | 150 |
| A2 | `wire`: `num`, `text`, `crc`, `version`, `slot` | goldens; the CRC check value | 350 |
| A3 | `wire`: `value` (tags 1 to 5, 7 to 10; the float refused by name), `edit` with the spreads | goldens; the edit laws | 550 *(built: 2,176 lines in its two files and their tests, counted: wc)* |
| A4 | `wire`: `change`, `record`, `batch`, `ask` | goldens; strict reads | 600 *(built: 2,651 lines in its four files, their tests and the allocation test, with 49 golden files; 2,939 after its review, with 53, counted: wc)* |
| A5 | `sim`: `lead_plain_shapes.rs`, `Path::BYTES`, term and offset to `plain.batch` | the goldens through the plain codec; ModelPath's hashes unchanged | 550 *(built: 2,369 lines added, most of them tests: the codec 937, its golden test 588, the world test 382, the plain model 257, the walls 176, `lead.rs` 23, `lib.rs` 6; counted: git's line counts. After its review, 797 more and 116 taken out: the walls 578 and 108, the world test 121 and 7, the codec 55 and 1, the plain model 29, three golden files 11 and their cases 3; counted the same way)* |

**Stage B. The plain path**

| # | Commit | Turns green | Size (guess) |
|---|---|---|---|
| B1 | the door, the views, `tally`; `KernelPath` with every input not built a named panic; `--path` in the lead modes; `kernel_events.rs` and `sim-run kernel-events` | a door test; `--path kernel` starts and stops on its first panic | 500 |
| B2 | `chunks`, `place` (lean words), `index` (split), `big`; `row-store.1`'s marker in `place.rs`, whose bite a named store test shows, since no door input reaches a place before B4 (5.4 gate 10). Its store tests make their groups through `tests/common`, and one that reaches a marker with no group calls `common::arm` first, so a stray `RULE_OFF` cannot turn it red (1.3) *(added at the check of B1's fixes)* | store tests | 750 *(built: 1,893 lines added and 16 taken out, the code 981 and the tests 912, counted: git's line counts. After its review, 134 more and 15 taken out: the tests 118 and 4, the code 16 and 11, counted the same way. After the check of those fixes, 177 more and 9 taken out: the tests 164 and 1, of them 119 and 1 in `wire`'s, the code 13 and 8, counted the same way)* |
| B3 | the bench against best: find and set only, words and bytes; PK1 and PK8 bars written, then run; `wire::value::equals` on a wide row out of order against its strict read, whose loose form (under 50 times) runs in `wire`'s tests. Two inputs for the dials, from B2's review: short keys that count up spread unevenly over the 64 tables at 10,000 rows, with 8 of them empty for `u{i}` and 12 for `user:{i}`, while uuid-like keys and 8-byte counters written little-endian spread evenly *(first measured once outside the repo, and the counts for `u{i}` and `user:{i}` checked again at the check of B2's fixes with a scratch script of the index's hash; counted: the bench, all four, since B3's review)*. The same counters written big-endian, as keys kept in order often are, crowd into a few tables: 62 of the 64 are empty at 10,000 rows *(counted: the bench, since B3's review)*; and the memory a region keeps after a burst of long rows, since a long row's buffer keeps its room and no table shrinks, which no page names yet *(added at B2's review)* | PK1's and PK8's frames recorded; gate 9 starts | 250 *(built: the bench's code 967 lines at B3, `src/main.rs` 648 and the byte form 319, with 107 in its two manifests; 1,025 since the check of B3's fixes, 693 and 332, beside its three scripts of 535 lines, `calls.mjs` 291, `plants.mjs` 203 and `run.sh` 41; `wire`'s test 27 added and 15 taken out; the kernel 12, `TALLIED` and its test; counted: git's line counts. The bench also counts `{i:08}`, eight digits as text: it spreads as unevenly as `u{i}`, 8 tables empty at 10,000 rows, while uuid-like text spreads evenly. Since B3's review it also counts raw counters, 8 bytes big-endian and little-endian and 4 bytes big-endian: big-endian, 62 and 63 tables are empty at 10,000 rows and one table holds six to eight times its share at a million, while little-endian spreads evenly)* |
| B4 | `fold`, with a same-length field write in place through `wire`'s leaf span where every step walks an object (2.3); apply from bytes; notices made; markers `fold-all.1`, `row-version.1`, and `row-store.1`'s second, in `apply.rs`; `kernel-events --off row-store.1` runs from here, beside the store test of `place.rs`'s site, which stays (5.4 gate 10) | edit laws through the store, among them a same-length write through an array index and one of a leaf that would nest past 60 at the same length, each giving `set_at`'s row or refusal, and `wire`'s span checked against `set_at` on seeded edits, as `crates/wire/tests/edit.rs` checks a leaf written over today (2.3) *(added at the check of B2's fixes)*; E7 from bytes, E11; a test that pins which parts of `Effects` each `Path` call of the adapter hands on, so a mask too wide at one call cannot drop an effect unseen *(added at the check of B1's fixes: no test reaches those masks yet)* | 600 *(built: 1,597 lines added and 59 taken out: `kernel`'s and `wire`'s code 532 and 21, the simulator's adapter and event tables 237 and 29, each file's unit tests inside these counts, and the test files 828 and 9; counted: git's line counts, without the pages. After its reviews, 473 more and 64 taken out, most of them tests: a whole-row set of the row's own value made the same, a notice's removed row only after a whole remove, a field write of another length spliced, the fold given a path and a value, and the tests that pin the log end, each way a fold goes and each notice's flags; and `Path::apply`'s doc in `lead.rs`, 4 and 1; counted the same way, and corrected at the check of B4's fixes, which found `lead.rs` left out)* |
| B5 | `end`, `overlay`, `streams`, `seq`, `time`, `judge`; their markers; CP2, CP3. `Input::Asks` warms as the bench has since B3 (5.6): the asks' keys hashed first, then their key index entries touched, then both cache lines of their places, each pass over all the asks before the next, as best's `find_all` warms. The plan was that the bench's own warming went at B5 with the judge in PK1's frame, so the frame never warmed twice and PK1 read the judge's warming, not the bench's; B5 put both off to B6 (*Done at B5*, below), so through B5 the bench warms its frame and the judge is outside it, and nothing warms twice *(this sentence made plain at B5's review, which found the row saying both)*. Without the warming the frame took 1.75 to 2.04 times as long at B3 *(measured, provisional: perf/kernel-vs-best's `cold` form, eight runs)*. Both cache lines, since best's warming touches both, so the frame stays like for like; a first try at B3 that warmed only the first line read past PK1's bar, but it was not kept as a file, so nothing here rests on it *(added at B3's review; its footing made plain at the check of B3's fixes)*. The door test `a_new_group_shows_nothing` wants no view items at all, while E12's table allows the `Seq` 0 and `Time` 0 items that ModelPath shows for a new copy: when B5 fills the views, one of the two changes *(added at the check of B1's fixes)*. The apply's find panics on an overlay id in the key index, naming step B5, since no overlay exists before it: B5's overlay puts such ids there, so that panic goes, and the apply moves a key from the overlay to its place as 2.6 says *(added at B4's review)*. *Done at B5:* the door test changed, not E12, since ModelPath is the reference and its new copy shows a `Seq` 0 for each slot and `Time` 0, which the kernel's views now show too; the panic went, and a key moves at its first whole-row set applied, the take that put it in the overlay (2.6); the judge takes no insert (2.5), so the insert point of 7.2 closed; the bench's frame stays B3's until B6, with the judge outside it (5.6; the reviews of B5 found the reason given weak, and B6's row carries what that leaves) | E2, E4 tables | 900 *(built: 2,792 lines added and 116 taken out, the test files 1,107 of the added; its review fixes added 936 more and took out 195, the test files 564 of those added; the check of those fixes added 624 more and took out 91, the test files 440 of those added; counted: git's line counts of the Rust, without the pages)* |
| B6 | `batch` with the CRC, `tail`; `appended`, `committed`, apply from tail rows; their markers; CP1, CP4, CP9. The adapter hands the batch on with `mem::take`, which leaves `fx.batch` with no room, while 2.4 says the caller swaps and the kernel takes a fresh buffer from a free list: B6 makes the adapter swap, as 2.4 says. It is harmless in the world, and CP1 is measured in the bench, where the adapter does not run *(added at the check of B1's fixes)*. CP1's test runs a stream of sets whose values cross the 88-byte line, or names its warm-up: buffers of mixed room go round the free list, so such a stream's heap calls fall off slowly, 227 in its first 200,000 steps, then 78, 43 and 19 *(measured once outside the repo, provisional: the count of B2's review; added there)*. The fold takes a field path and a value since B4's review, not a change, so the apply from tail rows feeds it a path read over the tail row's field-path span, checked once (CP4), and the value's span. The apply from bytes hashes every key of a batch before its first fold, and that pass warms nothing yet: B6 weighs touching the key index entries there, as B5's judge warms its asks, with the apply from tail rows, which needs no hash *(added at B4's review)*. B5 leaves B6 five things *(added at B5's review)*. First, the judge joins PK1's frame, with best's `judge::parse`, `Judge::decide` and `Judge::encode_in_place`, and the bench's own warming ends, so the frame warms once (5.6). Its records change before that: best's rows hold an array (`tags: ['a', 'b']`, value tag 9), which the judge refuses with its internal code until B11, so a frame on them would time refusals; B6 writes `tags` as a text and says on the bench's page that best then works on rows a little different from its own. A scratch frame made at B5's review read the judge alone at about 290 ns a record with one writer and 496 with 64 writers at a million rows, where best's whole step reads about 98, so PK1 with the judge in would read near 3 to 4 times best, past its bar of 1.8 *(measured once outside the repo, provisional; with the stream table's hash as fixed at B5's review)*. So before its first kept run B6 finds where the judge's time goes and cuts it: the walk of each value for left-out tags, and the stream table's probe, which the warming does not touch (5.6's table); the ways named so far are touching the stream entry in the warming beside the key index entry, and skipping the value walk when no left-out tag can occur. B6 may first time the judge alone in a form of its own, a fresh group each round built outside the clock, so its cost reads apart from the seal's, the CRC's and the tail's. The bar stays as written; whether the forecast changes B6's plan is the owner's to say (7.3 item 8). Second, `Kept.at`: the applied layer holds an entry index since B5 and the log end holds `OPEN`; B6 gives the log end's a value, a batch number as 2.6 says or the entry index the applied layer holds, one unit for both layers, since B7's loss copies one layer into the other. Third, the tail's rows and rests replace the judge's `waits` and `rest()`. Fourth, 2.5's middle case: a first send's refusal or a `skipped` rests on the open batch if it holds records, else on the newest batch not yet committed, else goes at once; B5's `rest()` checks only the open batch, which is right while nothing is sealed, so B6's seal brings the middle case, with a test. Fifth, the apply from tail rows moves a key out of the overlay as the apply from bytes does since B5's review, the place taking the overlay's log-end facts, with a test that judges a later field write of the key before its first whole set is applied | E5, E6, E7 tables *(the writes-only `base` seeds moved to B8 at B5's review: every seed stops first at the take, which B8 builds)* | 650 |
| B7 | `lead`: gained, lost, dropped, cut; markers; PK7; `lead_script.rs` made generic over `P: Path + Plantable`, as 5.3 asks, so `lead-scripts --path kernel` runs *(added at B1's review: it builds `LeadWorld<ModelPath>` only)*. At B4 every copy was a follower, so the apply wrote each found place's log-end facts (`ve`, `pe`) after its fold, and a new place took its record's facts as its log end; ModelPath writes them only while the copy does not lead. The plan then was that B7 makes both writes follower-only, since a leader's log end runs ahead of what it applied (2.6), with a test that pins a leader's log end through an apply *(added at B4's review; put as history at the check of B5's review fixes)*. Since B5's review the apply already keeps a place's log end when its version is past the record's, and a key leaving the overlay takes the overlay's facts, since B5's judge runs on any copy and the door reached a wrong `conflict` after a partial apply (2.6). That gives the model's answers on a follower and on a copy that judged, with no flag for leading. B7 keeps it, or makes the writes follower-only if the gain needs it, and its test of a leader's log end through an apply stays *(changed at B5's review)*. The loss needs pieces B5 left out: the overlay has no `clear()`, and its ids must leave the key index too; and the judge finds or makes an ask's stream before its gap and left-out checks, so a refused ask makes a stream too, and no stream is ever taken out. The loss walks every stream to put its log end back, and PK7 counts the tail, not that walk, so B7 either finds the stream after the refusals or counts the walk in PK7's frame *(added at B5's review)* | E8, E9, E10 tables; `transfer-drop` runs on the kernel's path, and is green by B8 at the latest, since a script's ticks run the stand-in's turns as a seed's do *(reasoned)*; the `tail`, `lag` and `cut` seeds moved to B8 at B5's review | 400 |
| B8 | `window`: take, listen, reads; markers; CP5. A saved copy, a digest and the trace hash read a row through `Place::key` and `Place::value`, never `Place::word`, since the bytes past a row's key and value depend on its history; and word 2 cannot hold both a 64-bit take mark and where the saved copy is, while word 3's high 32 bits are free *(added at B2's review)*. The window grows with each notice until B8's take empties it, and a notice is 40 bytes in memory, so B8 also says how many a window may hold before the read-again item (`row-store.8`, slice 2), counted in memory or as SHAPES 10.6's bytes; and how a notice says its row is gone, the next point (7.2) *(added at B4's review)*. B8 first hands notices to the world, so it adds a check of each notice's flags and `gone` to an event table or a monitor: E7's and E11's tables read neither, and the trace hashes a count from each apply, not the notices' bits, so a fold that set bit 3 or `gone` wrongly turns only unit tests red today, the kernel's and the adapter's *(added at the check of B4's fixes)* | E13 tables; `listen` seeds; the first green seeds on the kernel's path, writes-only `base` first, then `tail`, `lag` and `cut` *(moved here from B6 and B7 at B5's review)* | 450 |
| B9 | `KERNEL_PLANTS`, `lead-plants --path kernel`, the hit proof | stage-B plants; T4 at least 24 of 28 | 250 |
| B10 | the writes-only reading's full run; PK2 to PK6 set; STATUS lines | 5.3's stage-B gate. **The plain path merges here** | runs |
| B11 | value tag 6 (9 and 10 came at A3); the judge takes 6, 9, 10; the fuzz loop. With the float, `wire::value::by_value` and `Leaf::is` read it as `Object.is` does, so a NaN written over a NaN with other bits leaves the leaf, or the whole row, as it was, and -0 is not 0; or the strict read takes a NaN in one form of bits only, by a draft edit of SHAPES 4 first: the open point of 7.2 *(added at the check of B4's fixes)* | goldens; fuzz; two NaNs with other bits, at a leaf and as a whole row: the same, or the second refused at the read | 250 |

B11 is off the path to green and lands before 1a ends: BUILD 3.2 allows no stand-in at a slice's end *(checked)*.

**Stage M. Marks**, with the deriver's design (later in 1a). `srchi-marks.6`, `.9`, `.10`, `.12` at the judge and the apply; `.11`, `.14` at reads. Its sites, event tables and plants come from E-61 with that design. It closes SHAPES 5.2's bare-mark slot first. Size: not guessed here.

**Stage D. Calls and the stream, on a branch, last**

| # | Commit | Turns green | Size (guess) |
|---|---|---|---|
| D1 | `calls.rs`: the take record, running calls, a copy of a live call waiting, calls up at take, call answers | call event tables | 400 |
| D2 | `wire::hand`, `hand.rs`. The adapter's `new_copy` drops the server id today; a hand-in's answers go to the server, as in ModelPath, so `KernelPath` keeps the id from D2 on *(added at the check of B1's fixes)* | hand-in tables | 450 |
| D3 | `run_stream.rs` | its table; s19 | 150 |
| D4 | the page's record for `kag-c0` with `ka-c0` | 5.3's stage-D gate. **Merges only once models/call-stream meets DEV-03's 85 %, or the owner answers card 0009** (the owed run gave 74.0 % as built on 2026-12-03, short of the bar) *(checked: STATUS 2026-12-03)* | runs |

In all about 8,600 lines *(guess: 360 in stage 0, 2,200 in A, 5,000 in B, 1,000 in D; stage M not counted)*. The D branch can start once B6 lands, rebased as B moves; the 85 % is the only thing its merge waits on.

---

## 7. Risks, open points and owner points

### 7.1 Risks

1. **The page's record with calls comes last.** Until D4 the kernel is held by the writes-only reading, which is weaker. If DEV-03's 85 % is late, 1a's end is late.
2. **Joined plants and different off forms.** 11 page plants ride 5 shared switches and cannot be shown caught apart; M3, M7 and X7's kernel forms differ from the model's. Each row lists the union of monitors, written before the run.
3. **Two codecs by one hand.** The plain codec may copy a mistake of `wire`'s. Mitigation: hand-made goldens from the page first, a different structure, the import walls. Since step A5 the golden files have a second reader: `crates/sim/tests/plain_shapes.rs` reads all of them with a JSON and hex reader of its own, and the plain codec writes and reads every case and refuses every bad one by name. The codec is built another way (trees that own their bytes, a body written then its length put in front, a CRC a bit at a time with no table), and `crates/sim/tests/rules.rs` keeps it and the plain model off `wire` and `kernel`, with only the slot test taking from `wire`, and since B1's review no test file of `sim` naming `kernel`. Since step A5's review, no file of `sim` but the kernel's two names `wire` or `kernel`, no file brings in code from a file the scans do not read, and `lead.rs` and `num.rs` carry nothing across by a public `use` or a module of the path side. Since the check after A5, the wall also bans a written macro, reads a raw name and a `use` group whole, and reads the whole manifest. A scan of words has a limit, though: it cannot follow a call through a method of a type `lead.rs` defines, nor through a module `lead.rs` may name that itself names the path (`lead.rs` names `lead_script`, which names `lead_path`), so the plain side could reach the path's code in two hops through code that reads as the world's. Only a reader of types would close that; the reviews read for it by hand. What is left: a mistake in a golden file itself, shared by both readers, which only the page's tables and a third reader (the TypeScript client's guard) can find.
4. **The switch leaks into a build that must not have it.** Mitigation: 1.3's guards.
5. **Steady-state allocation.** If CP1 is not met, the first suspects are the kept answers' deques and the overlay's ring *(reasoned)*.
6. **The CRC on the kernel thread** costs about 13 % of the probe's record *(from 3.7's measure, made once outside the repo, provisional)*. If PERF-09 is missed on the quiet machine, the way out moves it to the journal's thread, which rewords `batch-checksum.1` (7.3 item 5).
7. **Places in words** may cost more than the scratch loop's 1.28 to 2.11 times on the frame. PK8 shows it at B3, before any rule.
8. **Cold places after the commit lag** at a million rows. PK6 measures it; warming a committed batch's places from its tail rows is the first thing to try *(checked: ROWSTORE part 1 names it)*.
9. **M3's off form can fault** where the model's gave wrong rows: old tail rows read against another term's bytes may point outside the entry. The row lists the fault as a catch, written before the run.
10. **Native and WASM may split on the kernel**, and P2 does not run the kernel. Mitigation now, by scan in `kernel` and `wire`: no `usize` named (wire's bridge aside), no float, and no code picked by the target or the build (a `cfg` reads only a feature or `test`). The scans make a split less likely, not impossible: a word scan cannot see a `usize` the compiler infers (`v.len()`, `size_of::<&u8>() as u32`, or a type `wire` names), nor an attribute a macro builds from its input *(reasoned)*. The backstop is a compare of the two builds with the kernel inside, as P2 compares them today without it; it can run once KernelPath does (stage B), and is not a gate yet.
11. **Stage 0 moves recorded evidence.** `retry` and the drop table change ModelPath's answers, so its record runs again.

### 7.2 Open points (the builder's, one line each in STATUS)

- **The key's split** (3.3): keep it, or bring the world to one depth per resource and keep SHAPES's one list. Settled before SHAPES is fixed for the build at slice 1's end.
- **Below an array** (3.6): the kernel's clean `{}` is a split from `data` 5. It must close before slice 1's codec guard runs arrays, or the guard fails there. `wire` makes it for an index inside the array too, which `data` 5 keeps and SHAPES 4 could hold, and `shape-rule.2` lets that write through from slice 4, so that part closes by then at the latest. The same-length write in place (2.3) decides none of it: it writes over a leaf only where every step walks an object, so it gives `set_at`'s row whichever way this closes.
- **Inherited names** (3.6): `data` 5 reads a step as a property, and the split goes both ways, so `wire`'s edits refuse such a step (`Inherited`). The judge refuses a path with one of `Object.prototype`'s names before it is logged (2.5), from the path alone. A write below bytes by a name that is not an index or `length` needs the log-end value to refuse; no row holds bytes before B11, so it closes by B11. Below a number or a text, the names their own prototypes add (`toFixed`, `charAt`) still split on a write of undefined; `shape-rule.2` refuses such a parent from slice 4. Users see the refusal from slice 4, so its rule is the owner's (7.3).
- **A number step at or past 2^53**: the reader's side closed at A4. SHAPES 5.1 bounds a number step below 2^53, in either list and in `at`, and `wire`'s change reader refuses a larger one by name (`StepTooBig`). The side where a write is issued is open: SHAPES 5.1 says a client never sends one, by `write-surface.3`, but that rule's text names no bound at 2^53 and has no site and no test, and nothing yet shows that `data` 5's fold cannot take such a step. Whether `write-surface.3` says so is the owner's (7.3 item 13); it closes in slice 1, before a client built on that rule sends the kernel a write.
- **A row key's number step and text step with the same digits** (`5` and `"5"`): two byte forms and two slots on a server. The edits read a field path's `Number(5)` and `Text("5")` as one step, as JavaScript does; a row key is not checked against `data` 5's fold, which keeps `1` and `'1'` apart in its keyed map but not in an adopted object *(checked: data `kernel/store.ts`)*. Settled with question 34, before SHAPES is fixed at slice 1's end.
- **An ask with a count of 0** (SHAPES 7.5 field 13): `AskParts` holds one write and its `count`. The frame reader (1b) refuses a count of 0. Since B5 the judge refuses any count but 1, 0 among them, with its internal code (2.5) *(made exact at B5's review)*.
- **A kind-4 record** (a system record): a body code of 128 or more may be skipped (SHAPES 11.11), but `wire`'s reader refuses every kind 4 by name (`MustUnderstand`), since it reads no body code yet (SHAPES question 13). Closes when the first system record is built.
- **How a notice says its row is gone** (found at B4's review). A field remove has the change type of a whole remove, so the kernel's notice carries `gone` beside its flags, and only a whole remove sets it. SHAPES 10.6 has no field for it: a reader can tell a whole remove only as a remove with bit 3 clear and no bytes, which holds only while something listens, since bytes come only then. The simulator's mirror reads the kernel's `gone`, not the bytes. Closes at B8, when the take hands notices out: SHAPES 10.6 says that reading, or gains a bit for it, as a draft edit by SHAPES 0, or by a card if SHAPES 0 does not allow it.
- **Two NaNs with other bits, when the float comes** (found at the check of B4's fixes). SHAPES 10.6 says a write leaves a leaf, or a whole row, as it was when the value there is the value written, by `Object.is`, which reads any two NaNs as the same, whatever bits they carry, and -0 as not 0. SHAPES 4 keeps a float's 8 bytes as sent. `wire`'s `Leaf::is` compares a value by its bytes, so once B11 adds tag 6 to `by_value`, a NaN written over a NaN with other bits would be a change on a server and no change on a client, where `data` 5 compares with `Object.is` *(checked: data 5's `kernel/node.ts`, `write`, at `92b96c9`)*: notice bit 3 would split from the client again. -0 is safe with bytes, since it is never an int (SHAPES 4 tag 5) and so never matches 0; a compare of the two numbers would get both wrong, and neither `wire` nor the kernel holds a float. Closes at B11, with the float, by one of two ways, pinned by a test of two NaNs with other bits: `Leaf::is` reads any two NaNs as the same; or the strict read takes a NaN in one form of bits only, so the compare of bytes holds, which changes what SHAPES 4 lets a client send, so SHAPES says it first, by a draft edit (SHAPES 0). The model's path and the plain model hold no float either; they follow if the world ever writes one.
- `writer-judging.7`'s swapped-order off form: added only if T4 needs it.
- The dials: chunk size, the index's 64 tables, the kept-answer pool: first values from B3's bench, settled by 1b's runs *(checked: ROWSTORE "What stays open")*. B3's bench read its frame at the first values, and in turn with those runs against scratch copies of the kernel with 256 or 4,096 places a chunk and 16 or 256 tables. None read faster: 256 places and 16 tables read PK1 inside the spread of the runs as built, and 4,096 places and 256 tables read a little above it on a first try and inside it on a second, so the frame does not tell the values apart past this box's noise, and the first values stand *(measured, provisional: perf/kernel-vs-best's `dial-*` files)*. What tells them apart is outside that frame and is 1b's to measure: the room a small region holds unused (a chunk), the pause of one table's doubling (the table count), and the spread of keys that count up, which at 10,000 rows leaves 8 of 64 tables empty for `u{i}` and 12 for `user:{i}` and makes the index 20 MiB at a million rows *(counted: the bench)* where best's one table is 16 MiB *(checked: best's `Store2::with_capacity`, 2^21 slots of 8 bytes)*. Counters written as big-endian bytes crowd far worse: 62 of 64 tables empty at 10,000 rows, and at a million one table of six to eight times its share, so it alone grows in long doublings; the next point's hash must mix a key's last bytes into the bits that pick its table *(counted: the bench, since B3's review)*. A further input, found at B2's review: a burst of 10,000 long rows leaves their 10,000 buffers on `Big`'s free list with about 2 MB of room no row uses, and no table shrinks; nothing gives that room back yet *(counted: the bench)*.
- **PK3's and PK4's bars** (found at B3). 5.6 says B3 writes them from best's frame plus the named lines. Of the lines a field write or a follower's apply pays, two carry a time a record, the CRC's 31 ns (a follower pays it again) and the words' 10 to 48, but the others carry only a count: the tail row (a field write's), the stream table's probe and the kept answers (both). PK1's bar covered those with a guess made for whole-row sets (290 to 380 ns before words, against best's 242), and no guess was made for a field write or a follower's apply. Best's frames for those two are not timed anywhere yet either: best's README says its follower's apply was never timed. So the rule gives no number without a new guess, and a bar only tightens. A speed bar the design does not derive is the owner's (V5-40), though 7.3 item 8 calls the relative bars the builder's tools, so whose call it is may go to the owner too. Closes before PK3's and PK4's first run (B10, which sets PK2 to PK6): the owner gives the bars, or says how the three lines are counted.
- **The judge in PK1's frame** (found at B5). The judge warms its asks inside `Input::Asks`, but PK1 and PK8 read B3's store frame with the bench's own warming through B5 (5.6). B5's review found what holds the judge out: best's rows hold an array, which the judge refuses until B11, so the records change first; and the judge alone read about 290 to 496 ns a record in a scratch frame, so PK1 with it would read near 3 to 4 times best, past the 1.8 *(measured once outside the repo, provisional)*. B6's row says what B6 does first. Closes at B6, when the judge, best's judging pieces and the end of the bench's warming join PK1's frame together; whether the forecast changes B6's plan is the owner's (7.3 item 8).
- **PK1's part frame** (found at B3's review). From B3 until B6 PK1's frame is only part of the step its bar of 1.8 was derived for, and at B5 a smaller part than planned, since the judge stays out until B6 (found at B5's review), so there the bar is loose: the kernel reads 1.33 to 1.43 at B3 *(measured, provisional: eleven kept runs)*, and a slip smaller than about a fifth passes PK1. Until B6 a review reads the part frame against its kept runs' spread (5.6), a reading with no bar. Whether PK1 gets a bar of its own for the part frame is the owner's: this page derives none, and a speed bar the design does not derive is the owner's (V5-40; 7.3 item 8). Closes at B6, when the frame is the whole step and PK1 is read as derived, or before, if the owner gives a bar for the part frame.
- **Keys picked to collide in the key index** (found at B2). The index hashes a key with FNV-1a 64 folded to 32 bits, a hash with no secret, so a client that picks its keys can make many share one table and one start, and each probe then walks all of them: a judged write would cost a walk of the keys so made, not one probe (CP3). Keys need not be picked to crowd: counters written as big-endian bytes, an ordinary shape, leave 62 of the 64 tables empty at 10,000 rows, since FNV-1a lets a key's last bytes move few of the top bits that pick a table *(counted: the bench's spread lines; found at B3's review)*. So the hash that closes this point must also mix a key's last bytes into those bits, and the bench's spread lines show whether it does. The simulator's keys are not picked so, and a client outside it first sends keys in slice 1b. Closes before the shell takes a client's frames (1b), with two things. A hash that mixes a key's last bytes into the bits that pick its table, which the bench's spread lines show. And a guard against keys picked to collide: the hash keyed, its key drawn by the shell per region and handed in with the group's options, so a replay gets the same key as an input; or a bound on a probe's length that a test pins. A bound alone leaves counters as crowded as today, so it closes this point only beside a hash that mixes *(found at the check of B3's fixes)*. Whether a write is refused at that bound is a word users see, so that way may be the owner's (7.3).
- **What `equals` costs in the judge** (found at B3's review). The `equals` guard compares a field's value deeply (`field-guards.1`, slice 4) with `wire::value::equals`. Two parts are open. Its bar: `wire`'s loose test holds it under 50 times the strict read on flat objects of 17 to 10,000 keys, and B3's bench reads 1.9 to 5.6 times *(measured, provisional)*, but no rule of this page derives a tighter bar, and a bar the design does not derive is the owner's (V5-40). And a deep row: with its keys out of step at every level, a row nested `d` deep costs on the order of `17 * d` walks of its bytes where a strict read makes one, `d` at most 60, and nothing bounds that *(reasoned: `equals`' comment in crates/wire/src/value.rs)*. Closes before slice 4 runs the guard in the judge: a bound on the walks a deep row costs, pinned by a test on a deep row out of order, and a bar for the guard derived from best's frame plus a named line, or a card to the owner if no rule derives one.
- Whether `stale-attempt` (145) stays a code: no rule makes it since V5-30 *(checked: SHAPES 11.7)*. 1a never writes it.
- The ledger's `sites` and `proof`: stay "none-yet" until a tools change fills them from `rule-scan`; not needed for 1a's code.
- **CP9's byte number** (found at B6, as its bars were written). Section 2 names each item a steady-state record writes outside the batch, so CP9 bars that list and the value's bytes once (5.5), but it gives the fixed part no number: the tail row's 80 bytes is reasoned (2.6). A number would be a bar the design does not derive, so it is the owner's (7.3 item 8); until then the test reads the fixed part and wants it the same for every record and every value length. Open until the owner writes a number or says the list is enough.
- **CP1's home** (5.5): `perf/alloc/`, outside the workspace, with its one `unsafe impl GlobalAlloc` waiting on the owner (7.3 item 12); the scan and buffer checks stand in until then. Closes at B6, when CP1's test is first written.
- The native and WASM compare with the kernel inside (risk 10): the walls cannot see an inferred `usize`, so this compare is the backstop. It needs work no row names yet: a WASM entry for the leader-path world on KernelPath, since `crates/wasm`'s byte ABI reaches only P2's world today and the linker drops the kernel (5.4 gate 4) *(checked at B1's review)*. Whether the compare becomes a gate, and which step builds that entry, is decided at stage B, when a seed first runs through on KernelPath (B8 at the earliest, since every seed stops first at the take B8 builds: `crates/sim/tests/kernel_path.rs`).
- SHAPES section 2's `call id` and `attempt id` rows have no field left: the ask names a write by its slot, stream and number (7.5 fields 5 and 6, `stream-numbers.1`), and no frame carries a call id. Questions 17 and 29 and `caller-keys.5` still speak of them. Drop or redraw the two rows before SHAPES is fixed at slice 1's end; 1a builds neither. An attempt id's text is something users read (question 29), so that text may be the owner's (7.3).

### 7.3 Owner points under V5-40

V5-40 gives the owner promises, money, what is public or hard to undo, taste and direction *(checked: DECISIONS V5-40 item 1)*. Item 5 makes a shape no user reads a logged line before the first public release, and SHAPES 0 lets a draft change with no card *(checked)*. So the draft byte edits of 3.2, the key's split and the partition hash are the builder's lines. The owner may pull any line up (V5-40 item 2). What is the owner's, or may become so:

1. **The version's text split** (SHAPES question 7). Users read a version's text: taste. 1a holds it as one constant and changes nothing; slice 1's timed pin decides whether the 16/47 draft stands.
2. **Slice 1's 85 % of planted mistakes** (BUILD 3.2), a promise. With the kernel path 30 of the page's 35 plants can run, 85.7 % *(arithmetic)*; one miss puts it under the bar. The fallback, new ids to split joined plants, needs rule budget past slice 1's one spare (278 of 279) *(checked: STATUS 2026-12-02)*. If it comes to that, it is a card.
3. **DEV-03's 85 % for models/call-stream** (V5-44 item 3). If it is not met, the stream's code is not merged and the bar comes back to the owner; whether slice 1a ends without the stream is direction.
4. **The rule budget.** This design asks for no new id. Any split of joined plants, or a new id for the swapped-order off form, would.
5. **`batch-checksum.1`'s text**, only if the CRC must leave the kernel thread to meet PERF-09: a requirement restated.
6. **Refusal names for what slice 1 leaves out** (2.5): the other guard kinds, a multi-write ask, the value tags until B11. SHAPES 11.7 says their names are owed to the slice's page. Names users read are taste: if the list adds a word not in 11.7, it is a card.
7. **The below-array edge** (7.2): if closing it means turning on part of `shape-rule.2` in slice 1, that moves a rule between slices against slice 1's budget (one spare): the owner's.
8. **The relative pins' bars** (5.6) are the builder's tools, not PERF bars; PERF-08 and PERF-09 are unchanged. If the owner reads them as speed bars, they become a card. So may a bar for PK1's part frame from B3 until B6, which this page does not derive (7.2). At B5 that frame holds less than planned, since the judge stays out of it until B6 (B6's row); and B6's row forecasts PK1 near 3 to 4 times best once the judge joins *(measured once outside the repo, provisional)*, so whether that changes B6's plan, or the judge's design, before B6's first kept run may come to the owner too. The bar stays as written.
9. **Hard to undo later, not now:** the partition hash and the key's split are fixed for the build at slice 1's end and for users at the first public release, since a cursor carries slot numbers *(checked: SHAPES 3.3)*. Both are on the page from stage 0.4, so the owner sees them before then.
10. **The quiet machine** (money) is still owed for the absolute bars; this design runs only relative and counted pins until it comes *(checked: STATUS "Next")*.
11. **The refusal of inherited names, as users see it** (7.2). `shape-rule.2`'s `bad-key` names only `__proto__` *(checked: ledger)*. Widening it to `Object.prototype`'s twelve names, and saying what a write below bytes by such a name does, changes a rule's text users read: a card before slice 4. Until then the world never sends such a path *(checked: lead_client.rs `FIELDS`)*, and the kernel's refusal uses the internal code of 2.5.
12. **CP1's counting allocator** (5.5). Its home is `perf/alloc/`, a crate outside the workspace that is never shipped, since the workspace forbids `unsafe` in tests too. Its one `unsafe impl GlobalAlloc` is a second exception to CLAUDE.md's rule that `unsafe` sits only at the boundary with Node, and the rule is the owner's. If the answer is no, CP1 stays a scan and buffer checks.
13. **A number step at or past 2^53, where a write is issued** (7.2). Step A4's SHAPES edit says a client never sends one, since `write-surface.3` refuses a key the fold cannot take where it is issued. That rule's text names no 2^53 bound, and a refusal at issue is a word users see, so wording `write-surface.3` to say it, or keeping the bound only at the server's reader, is the owner's. Until then the kernel's reader refuses the step by name (`StepTooBig`), so no copy applies it.

Nothing here adds a promise or a word users see: `retry` while a call runs, `absent-row`, and a remove of nothing answering the row's version are decided (V5-44); `moved` and `no-leader` are inside-fero codes the client acts on alone *(checked: SHAPES 11.7)*.

### 7.4 The builder's lines to log in stage 0

The key's split and why (the world's mixed depths); record fields 5 to 7; the outcome byte and its codes; batch field 4 left out; mark fields read, written from stage M; the partition hash; `writer-judging.11`'s answers by class, `moved` with the target; `retry` for `stream-numbers.16`; `new:call.table` under `stream-numbers.8`; `--writes-only` as stage B's merge reading; `tally` as a feature; copying `data` 5's text and bytes spreads; the clean `{}` below an array as a named split; s09 not run on the kernel path.

---

## 8. Changes after review

Two reviews read an earlier draft: one on the spec and the model (S1 to S21), one on speed and simplicity (F1 to F19). Each finding was checked against the files named before it was acted on. One line a finding: what it said, and what changed.

### On the spec and the model

- **S1** A first send's refusal must stay out of the log (`client-sessions.7`) *(checked: lead_path.rs ~880; ledger)*: 2.5 places it; `client-sessions.7` is a stage-B id (4.1); the kernel reads the copy number from `AskParts`.
- **S2** The marks had no stage *(checked: BUILD 3.4 L2; ledger)*: stage M, owned by the deriver's design, with its ids and sites (2.2, 6); mark fields read strictly; the bare-mark gap named (3.2).
- **S3** s09 cannot be planted on the kernel *(checked: lead_path.rs:947; lead.rs:3154, :3683, :813)*: s09 is not plantable on the kernel, and the plain model's `first_form` stays off for kernel runs, written on the page before the run (4.4).
- **S4** A dropped proposal's answers go by class *(checked: lead_path.rs `dropped`; lead.rs:2849)*: 2.7's table; the world's check changes with it in 0.2.
- **S5** `no-leader` with a hint has no SHAPES form *(checked: SHAPES 7.5 ANSWER field 7)*: done another way, `moved` with `where` = the target, which SHAPES and the client already carry *(checked: lead_client.rs:528)*; `no-leader` with no hint when Raft names none; no SHAPES edit.
- **S6** No step edited SHAPES before new bytes *(checked: the branch's rule, the spec steers)*: stage 0.4 edits SHAPES 2, 5.1, 5.2, 5.3 and 7.5, and goldens are cut from the page.
- **S7** The key's split comes from a world that breaks `record-key.1` *(checked: `fixed_keys`; `call-path.1` names the resource's depth)*: the departure is named (3.3), the split stays for 1a and goes into SHAPES, and the other way is an open point with a deadline (7.2).
- **S8** Row numbers per group clash with one chunk list per resource *(checked: ROWSTORE part 4)*: `Chunks` sits outside the `Group` and is passed into `step` (2.2, 2.4).
- **S9** `stream-numbers.5` covers plain writes too *(checked: lead_path.rs `note`, ~403)*: stage-B sites in the record writer and the apply (4.1); the call site is the third.
- **S10** The per-change gates missed the pins, touched rules and P5 *(checked: BUILD T4; V5-32; slices.json)*: gates 9, 10 and 11 (5.4); touched rules run through `kernel-events` before the world can run.
- **S11** The wrong run modes were named *(checked: main.rs `lead_path` runs `call_behind` only)*: `lead-sweep`, `lead-cover`, and `lead` for replays; `lead-path` only at stage D (5.3).
- **S12** M1p's id *(checked: the ledger's evidence; lead.rs PLANTS; lead_path.rs `facts`)*: `judged-writes.4`, joined with G2, with a second site in `end.rs`.
- **S13** Gate 6 contradicted stage 0: gate 6 allows a commit that says which hashes move and why.
- **S14** NOTES 50's edges should be refused by name: partly taken. The below-bytes test is added and the array split named (3.6); refusing is rejected, since it needs the log-end value slice 1 does not keep and turns on part of `shape-rule.2` early.
- **S15** The import wall must bar the path from the plain codec *(checked: sim's rules.rs)*: 1.2.
- **S16** Refusals and asks the world never sends *(checked: SHAPES 7.5 fields 13, 15)*: 2.5 lists them, each with a unit test; their names are owed to the slice page (7.3 item 6).
- **S17** s10 needs calls *(checked: lead.rs:814; scenario `call-unknown`)*: the switch stays in B, its page reading runs in D, and in B it counts only if writes-only `tail` seeds reach it (4.1).
- **S18** The kernel control's reading: written before the first run (5.3); the control takes no kernel plant.
- **S19** The ledger gate assumes nothing is built: rejected, since `tools/ledger-lib.mjs` reads only the ledger, never code *(checked)*, so markers break nothing; the stale `proof` text is an open point (7.2).
- **S20** `raft-leader-transfer.2` had no place *(checked: no site in sim; raft status.rs:56)*: 1b's, where the kernel drives Raft; in 1a, 2.7 gives the same answer (4.3).
- **S21** Owner points: the hash goes on the page, and a T4 shortfall is a promise: the hash goes into SHAPES 2 at 0.4; 7.3 items 2, 3 and 9.

### On speed and simplicity

- **F1** PK1 and PK5 cannot switch the CRC off *(checked: rule lib.rs: without `switch` the macro is its body)*: PK1 runs with the CRC on; PK5 times `wire::crc` alone.
- **F2** That draft's dirty list grew without bound, so PK7 could not bite *(reasoned; ROWSTORE part 6 checked)*: no dirty list; the tail FIFO names the places to reset, at a loss and a drop (2.6); PK7 counts places over tail rows.
- **F3** The CRC cannot be folded a record at a time *(checked: SHAPES 5.3, head first)*: one pass at seal (3.7).
- **F4** Places in words cost on every compare and copy *(measured once outside the repo, provisional: 1.28 to 2.11 times in the scratch loop of 2.3)*: partly taken. Words stay, since 1b needs them and bytes would hide the cost; `place.rs` is lean (2.3); the cost is named and pinned (PK8 at B3).
- **F5** `appended` walked every kept answer *(checked: lead_path.rs `appended`)*: local batch numbers; `appended` writes one row (2.6).
- **F6** The leader's apply read the record again *(checked: best's kernel.rs `Op`)*: a tail row carries version, kind and spans; CP4 says "parses no record".
- **F7** Parts kept a second copy of each batch *(checked: `Path::apply(&LogEntry)`)*: the apply reads the entry's own bytes; seal hands its buffer over by swap; CP1 allows one allocation a batch (the buffer Raft keeps); M3's fault risk named (7.1 item 9).
- **F8** Waits repeated what the parts held: one FIFO holds apply facts and replies; a side list holds answers with no record, widened from repeats only to first sends' refusals and `skipped` (S1).
- **F9** The added costs were not listed: 5.6's table; CP3 names both probes; `Judged` behind `tally`.
- **F10** Timed pins did not bite on day one: bars written before their first run, guesses marked (5.6); gate 9 from B3; CP9 counts tables and bytes.
- **F11** The world came late, and markers and counted pins last: the adapter at B1; writes-only seeds from B6; each marker in its site's commit; CP2 to CP4 at B5 and B6; tags 6, 9, 10 and fuzz moved to B11.
- **F12** The twin and the input log were over-built *(checked: lead.rs compares each judgement, batch and apply in lockstep)*: both dropped; the event tables run per id instead.
- **F13** The bench was not like for like *(checked: best's huge pages, its own profile)*: 5.6's five conditions.
- **F14** One key index where ROWSTORE asks for many *(checked: ROWSTORE part 2)*: 64 tables by the hash's top bits (2.2).
- **F15** The overlay's arena never gave bytes back *(reasoned)*: a ring arena; the overlay row keeps the key's hash (2.2).
- **F16** The slot might cost a division *(checked: best's kernel.rs `slot_of` masks)*: a power-of-two count, checked in `Group::new`, and a mask.
- **F17** The split must ride the ask too *(checked: SHAPES 7.5 field 14 is "as 5.1")*: the split is 5.1's, so the ask carries it (3.3).
- **F18** A second Rust SHAPES codec: partly taken. Kept as an encoder and decoder so `append` stays an exact compare, and said plainly to be a test oracle, never shipped (3.4).
- **F19** Small things: a pooled `VecDeque` per stream; the adapter's map only for calls.

### Found while checking

- A test inside `kernel` cannot assert `!SWITCHED`: a workspace-wide `cargo test` unifies features and turns the switch on *(reasoned from Cargo's feature unification, seen once outside the repo in a scratch workspace, 1.3)*. Replaced by a `cargo tree` check and the bench's assert (1.3).
- After A1 (2026-12-03): 1.3's switch check named only the `rule feature "switch"` edge, which misses the switch turned on by the kernel's own default features. 1.3, CP6 and gate 12 now name the tool's method, which reads each package's features *(checked: tools/kernel-switch.mjs)*.
- `definite()` lists `busy` but not `retry` *(checked: lead.rs:1932)*, and the world and monitors test `busy` by name in two more places *(checked: lead.rs:2531; lead_monitor.rs:461)*. Stage 0.1 covers all four.

---

## Sources

The design was read against these files, as they stood before stage 0: `crates/sim/src/lead.rs` (`Path`, `Plantable`, `slot_of`, `PLANTS`, `MINIMA`, `Config::ALL`, `definite`, `Answer`, the loss and gain block ~2255 to 2310, the drop block ~2830 to 2860, the lockstep checks ~2510 and ~3560 to 3600), `lead_path.rs` (`note`, `facts`, `refuse`, `rest`, `rules`, `live_call`, `appended`, `dropped`, `committed`, `apply`, `gained`, `lost`), `lead_client.rs` (`fixed_keys`, the answer match), `lead_plain.rs` (`first_form`, `refuse_busy`), `lead_monitor.rs` (`all_unknown`), `crates/sim/tests/rules.rs`, `crates/rule/src/lib.rs` and its `Cargo.toml`, `crates/sim-run/src/main.rs` (the modes), the workspace and crate `Cargo.toml` files, `crates/raft/src/status.rs`, `spec/SHAPES.md` (0 to 5.3, 7.5, 11.7), `spec/ROWSTORE.md` (all), `spec/ledger.json` (the ids named), `spec/NOTES.md` 49 to 56, `spec/slices.json` (slice 1), `docs/DECISIONS.md` V5-40 and V5-44, `STATUS.md`, BUILD 3.2 and 3.4, `tools/ledger-lib.mjs`, `models/leader-path/README.md` and `run.sh`, and `probes/p4-perf/best` (`Cargo.toml`, README, `kernel.rs`).
