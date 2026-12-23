# Notes on the ledger

What the ledger leaves out, what was settled when its layers were put together, and what is still open. Counts are from `tools/grid.mjs` *(counted)*. Everything else here is *reasoned* unless marked. A question that has its answer leaves this page and keeps its number; the last section says where each answer is. The page's older words are at `git show 06104b4d:spec/NOTES.md`.

## The base: 55 mechanisms

The design's base is 55 mechanisms and 418 rules in the study's `simplicity.json` *(counted)*. LAYERS 0.2 says 416, because it counts two records one rule lower: `route-smart` as 1, not 2, and `presence-rows` as 6, not 7 *(checked: LAYERS 2.3, 3.3 and 12)*.

- **50 are in the ledger.** 49 are whole. `tier` is in part: 4 of its 10 rules. Since V5-30, `stream-numbers` holds what `issue-order` held, and part of `client-sessions` and `srchi-marks`.
- **5 are written off for the first build.** BUILD 3.5 names three of the causes: answer stages, the tier and restore. The `none` rung, forks and the slow-leader rule are **a reading of LAYERS 11**, which was written for the older one-slice build; BUILD 3.5 does not name them. The write-offs cost bars: see question A below.

| Mechanism | Base rules | Where it is | Why it waits |
|---|---|---|---|
| `ack-stages` | 12 | [later.json](later.json) | Answer stages are built second. The first build answers only after the commit |
| `none-rung` | 4 | later.json | A reading of LAYERS 11: the rung with no disk, and relays, come later. Costs P-06's second rung and PERF-03 |
| `restore-mark` | 5 | later.json | Restore comes with the tier (BUILD 3.5). Costs OPS-07 |
| `tier` | 6 of 10 | later.json | Uploads to the object store and snapshot layers come later. Local segments and their deletion stay in the first build |
| `forks` | 7 | later.json | A reading of LAYERS 11: forks need the tier. Costs P-18, TEST-06 and half of OPS-07 |
| `slow-leader-self` | 3 | later.json | A reading of LAYERS 11: never built or modelled. F-18 is a MUST that leans on it |

So 37 base rules wait, all 37 written in `later.json`, and one more is folded: the base's `presence-rows` rule 7 is `client-sessions.5`. The first build keeps 380 of the 418 *(arithmetic)*.

## Settled when the layers were put together

One rule has one home. Where two layers held the same rule, one record stays.

- **`link-pings`** lives in L0 only.
- **The protocol version** is `cluster-version.1`: every frame carries it. `links.2` no longer repeats it.
- **The carried set of a slot move.** `slot-move.15` holds the list and the rule that the target opens only with every part. Each part's own carry rule stays with its mechanism (`stream-numbers.10` and `stream-numbers.11`, which took over the session, mark and issue-number carries in V5-30, `slot-sequence.2`, `writer-time.7`, `caller-keys.11`, `subscribe.23`). So `slot-move.15` counts as 1.
- **A diff entry's version.** `data-sink.4` holds it; `row-version.1` holds where the version comes from. L3's copy is dropped.
- **The version column** is `data-store.2`, for a store that holds its rows: a client's. It is in slice 1 since V5-42, and built on `data`'s `data-5` branch. On a server the version sits in the row store (`row-store.1`). `row-version.1` says where the version comes from, not how it is kept.
- **Ready when every group's picture has come** is `selection.1`. `open.3` is the open's promise on top, at low 0.
- **One store per resource** is `whole-hold.1`. `data`'s copy is dropped.
- **Dropped as repeats**, in the layers' own checks: a local snapshot rule (it is `raft-snapshot.4`, `raft-snapshot.8` and `journal.11`), two surface rules (they are `subscribe.25` and `types.1` with `log-reader.2`), and one `data` rule (it is `data-merge-contract.6`).
- **The decision field of a base rule is null.** Raft's rules are the base design's own. That they run in Rust is V5-23 item 1, which is not a rule's why.
- **A rule the Raft port's code carries is in slice 1.** Slice 0 proves the port and builds no rule; slice 1 turns the port on, so its 71 records go on together (58 read from Raft's spec, 13 model-checked). Eight Raft records have no code in the port and go on at first use. Three are fero's own on top of it, in slice 2: `raft-config.15`, `learners.3`, `raft-prevote-checkquorum.7`. Five are the host's duty, found by probe P6 (slice 1's review, 2026-11-29): `raft-readindex.4`, the fold's, in slice 4 with the first fresh read; and `raft-snapshot.1`, `raft-snapshot.4`, `raft-snapshot.5` and `raft-snapshot.8`, the journal's and the link's, whose first use is slice 2's local snapshots. Those four stay in slice 1 until the owner answers, because moving them passes slice 2's budget. The gate holds the port's 71 in slice 1.
- **Every budget is in one file.** BUILD 1.1 puts a slice's budget in `slices.json`. Here the slices' and the layers' budgets are both in `budget.json`, so one card sets one file. The budget is on the margins only: no cell of the grid has one.
- **Three rules are the operator's** (`cluster-credentials.10` to `cluster-credentials.12`). No code can carry their id; their `proof` says so.
- **Four rules had no home and were added:** `access-rules.1`, `stream-rows.2`, `healing-self.20`, `shape-version.1`.
- **Four more were added from the decisions:** `derive-view.12` and `emit-fold.6` (the bucket limit, V5-20 item 10), `scan.17` (the verb on the surface, V5-20 item 4), `write-surface.15` (no bare mark and no claim for a client of a resource with methods, V5-17 item 13). `derive-view.9` now also holds the bump addressed to a group (GROUPS V6).
- **Low has one meaning.** Low is 0 only where a named other record may already hold the rule. 9 records were so then, and 12 are now: V5-35 and V5-36 add `slot-move.1` and `slot-move.8`, and slice 1's review adds `raft-snapshot.4`, which one guard may hold with `raft-snapshot.5`. 158 others that were at low 0 to match the study pages' ranges went to 1. Which 9 is this page's reading.
- **High is over 1 where one sentence may hide more than one rule.** 34 records that join two rules in one sentence were raised; `methods.10` holds three. The pick of those 34 is a reading.
- **A partial model is marked.** A record known by a model of a smaller or an older form of its rule has evidence that starts with "partial model:". `route-smart.1` is one: no model has a client that holds rows and meets a `moved` with no row.
- **28 ids are retired** ([retired.json](retired.json)): five dropped as repeats when the layers were put together, 18 replaced by `stream-numbers.1` to `.11` (V5-30), slot-move.21, replaced by `slot-move.23` (V5-34), raft-config.6, folded into `raft-config.5` by slice 1's review (P6 found the two are one guard in the port), and three that V5-42's form moved into the kernel: fold-all.5 into `row-store.2` (the leader applies the bytes its judge wrote), data-snapshot.1 into `row-store.5` (a server's rows, and so their snapshot, are the kernel's) and data-store.4 into `row-store.6` (a slot's rows listed, cut and dropped on a server).
- **Records that sit in a layer other than their mechanism's:** `srchi-marks.1` is L5, `srchi-marks.15` is L4 and `scan.17` is L4. The layer is a field, not part of the id.

## Open questions

Each needs a pick before its slice.

**For the owner**

B. **From V5-39.** A leader counts only the machines it can see. So in a founding race on three machines, the home group can open and take a write with one copy before the other two have taken up the id *(checked: founding, on `fd-small`'s world)*. A machine that holds the id and is down, and that no placement names yet, is not counted either. Should a resource founded for several machines wait for them, and how would a leader know?

F. **Access tokens** (by slice 7). A token-signing key apart from the door secret, and revocations that act within seconds. It supersedes part of V5-18 item 13.

G. **A cut of a whole project** (before forks). A hybrid clock, which extends V5-4's consequence and needs its own model; cuts per group only; or a cut inside a quiet gap wider than the clock bound. TEST-07's rerun on the state across groups rests on it: in the first build it is each group's state at the input's position in each (V5-64).

H. **The licence** (before the first public release). The repo root has no licence file; the crates say Apache-2.0; v4 is MIT.

**Slices**

C. A group record written before the other machines are listed names the founder's machine, which stays the preferred member of that group (probe fd-spread). Slice 3's move policy must spread the preferred members once the machines are listed, with fd-spread as the check (V5-40).
2. `links.6` (a server listens only on its own machine until the door) is a refusal that slice 7 removes. Is such a stand-in a ledger record?
3. `migrate.1` is in slice 8 because it needs `scan()`, but the 22 patterns run in slice 6.
4. `lock-rows.2` and `lock-rows.3` are in slice 5, since the view form of `derive` needs them; the plan lists locks in slice 6.
5. `timeline-merge` is in slice 7, but slice 1's viewer may already merge logs by writer time.
6. `open.6` is in slice 1; its last clause leans on the clean stop of slice 2.
7. The byte-rate cap is in slice 2, though slice 1 already has a catch-up. Whether a move's fenced part skips the cap is not decided.

**Homes and repeats still to judge**

9. The answer after the commit has a side in three layers: `slot-table.2`, `subscribe.24` to `subscribe.26`, `writer-judging.10`. Kept as three; `slot-table.2` is at low 0.
10. A full client queue has three records: `admission-credits.4` (the bound), `write-surface.12` (how it shows), `srchi-marks.13` (a marked write waits).
11. `commit-object.1` and `data-sink.1` both say one commit object, by reference.
12. Write numbering (`stream-numbers`, `slot-sequence`) is in L2; the plan lists it under L1.
13. `record-key.1` (the first key's hash picks the slot) is in L2; it may be L1's.
14. `derive-view.6` is in L5, though the check runs at the leader.
15. The four fences at the saga's intent rows (`saga-intents.20`, `saga-intents.21`, `saga-intents.28`, `saga-intents.29`) may be cases of `fence-tokens.1`.
16. Does a write that changes nothing raise the fence table? If not, `consumer-groups.5` goes.
17. `small-project-timers.1` may be a config default, not a rule. `world.1` to `world.3` may be the simulator's.
18. `data-lane.3` and `data-partials.4` may be a shape and a pin, not rules. `data-store.9` rests on one sentence.

**Rules with no record yet**

19. `fero.erase`: no page states its rules, so OPS-13 has no record (after the first build, V5-26).
20. A root write from an untyped or hostile client: refused at the client (`write-surface.5`); nothing makes the leader refuse it.
22. Peer clock readings on Raft's messages, which `writer-time.1` needs.
23. The two rules of the line (bytes cross in batches through a fixed list of calls; kernel code touches no file, socket, clock or thread) are held as budgets and pins. Two of their parts are records: the wake that carries the first (`main-wake.1`), and the kernel's taking asks already read (`links.8`).
24. Health: every wait shows its reason. Read as an interface, not a rule.
25. Keeping leader hints fresh; a data upgrade that switches per group; the wire form of a bump addressed to a group (`derive-view.9` holds the rule, SHAPES has no frame for it).
26. The code a deriver or a fold ends with past its bucket limit (`derive-view.12`, `emit-fold.6`): no page names it, and `too-many-keys` is taken by once names. Also `old-fold`, `rows.max` per group, when a fence table entry may go, and the guard for when most clocks are wrong.
27. `healing-self.18`'s refusal has no name; `busy` is taken.
28. `fero.revoke` ends access within one ping, but the revoked list is said to come from config. `cluster-credentials.8`, `cluster-credentials.11` and `cluster-credentials.14` lean on the answer.
29. If restore stays later, a move made before it never puts its epoch in the restore mark. Either the move writes the mark from slice 3, or restore seeds it from the home log.

**Evidence that is owed**

30. From card 0002's models (V5-33 to V5-39), still owed or open:
    - The slot move's third model, one group with its members, catches 62 % of its planted mistakes, against a bar of 85 %; a voter added while a member is down did not finish within an hour. Both need a bigger machine.
    - `slot-move.2`, and the source's check that its own fence has committed before it reopens (mistake m15), hold in every model, but no planted mistake on them is caught. Do they count as rules? Slice 3's review.
    - The source's wait for the target's ready report is a speed choice, not a rule (V5-33). It is the knob for SC-08(b)'s 10 ms window.
    - Which row version a moved answer carries, so that a client that keeps only the newest row (`slot-table.6`) takes it, also from a target that gave a move up (`slot-move.23`, whose answer names an older owner). Neither model has versioned routes together with a give-up. SHAPES question 31.
    - The recovery rules (`slot-table.8` to `.11`) were run on data groups only: the home group's own recovery, and a slot that moved on to a third group, are not modelled.
    - A recovery lands in slice 2 (`recover.3`), but `slot-table.7`, `.9` and `.10` apply from slice 3. What a slice 2 recovery does to a slot's epoch is not said.
    - A move with the home group down, and a move in two steps, in the founding model's row 2.
    - V5-37's gap: a client that learns a new settings version before the alter is answered may write under it to a group that is behind.
    - Founding's selection model keeps one store per client, so "no row shown twice" is assumed there, not checked.
    - `growth.3`'s two-machine case, and how a leader knows other groups' placements (through the home records' members), are reasoned (V5-39).
31. The merger's rules (`merger.6` to `merger.11`) were run on the three-step move.
32. The saga's fences were modelled with locks and sagas in one group.
33. `ws-listener.1` to `ws-listener.3` are readings; no source words them.
34. The "seeds" and "measured" records of L3 to L5 and D rest on prototypes beside `data` 4, in one process, not on v5 code. The records of `row-store`, `main-wake`, `app-judging`, `links.8` and `data-backing` rest on probe P4's stacked form: one row shape, one built-in check (the version guard), an instant commit, and `data` 4 with sinks standing in for `data` 5's operators.

**Decision fields**

38. `growth.2` to `growth.4`, `clean-stop.4` and `clean-stop.5` keep a null decision. They are E-59's own rules; V5-20's items 22 and 23 and its consequences name only the leaver that stays, the exit and growth's first rule.
39. `ws-listener.1` to `ws-listener.3` and `links.6` name V5-24 item 2, the accepted plan, as their why: the plan is where the listener and the trusted-network stand-in are set.

**The path to the agent platform**

40. No need of the planned agent platform (forks, replay of app code, the edge to outside services, tapes, agents with roles and budgets, many projects per machine) forces L0 or L1 to work differently: it sits on L4 and L5 as libraries, tools and one edge process. The hosted version is slice 9 and the platform slice 10 (V5-65). The point of no return is the first public release: before it, a byte change costs a card, not a rebuild. SHAPES 11.11's rules for growth are its part of slice 1. What is still to come:
    - **Slice 2.** A code identity that hashes the whole bundle (the app's modules, the lockfile, Node's major version, `data`'s build), not the text alone; a snapshot kept at the start of the history window, with a row digest (`past-reader.1` starts from one); history split into a hard part and a soft part (replay, forks, the recorder), the soft part dropped first when the disk is low, with an alarm; a format raise with a copy down (modelled: [heal-format](../models/heal-format/README.md)).
    - **Slice 3.** The restore mark (item 29); the once-names model owed since V5-30.
    - **Slice 4.** A method's time, ids and randomness come from the world, and its ids from the recorded input (`world.5`); a time budget per handler; each simulated server loads its own copy of the handlers (TEST-09); bind rules (`world.4`, for TEST-04), with a fork world that refuses live; browser session renewals priced.
    - **Slices 6 and 7.** A call that keeps failing is parked, with an alarm; the edge runs as its own process, the only holder of outside keys, with one tenant's code per process kept off the network by the operating system, since judging stays in the app's own process (V5-6, V5-20); a revoke stops running handlers.
    - The platform's headline, "try each change in a fork and replay last week", waits for forks and the tier, after slice 8.

**The row store and the main thread**

These come from V5-42, which put a server's rows and its built-in checks in Rust. Each names the slice it closes by.

41. **Row numbers across installed pictures and slot moves** (`data-backing.2`; [ROWSTORE.md](ROWSTORE.md) parts 3, 4 and 7). A row number lives only in one process: no frame, record or snapshot carries it, only the recorder's tape. A picture installed replaces a group's rows, so `data` must drop what it was told of them and build its tables for them again (SHAPES 10.3, kind 4). A slot move adds the slot's rows at the target and drops them at the source. A place goes to another key only under `row-store.7`'s conditions. **Closes by** slice 2 for pictures, slice 3 for moves.
43. **Whether a follower keeps up** (`row-store.9`). It parses each record from the log's bytes and finds its row, which is more work a record than the leader's apply from its judge's parts. It must keep up with its leader at PERF-09's rate, which the laptop's run records. **Closes by** slice 1b, with a pin beside PERF-09.
44. **The row store's growth and big rows** (`row-store.1`; ROWSTORE part 4). Open: the key index's growth, in small tables each built beside the old one and swapped in, so no growth breaks F-06's "no false failover in 1 s" (slice 2, with the watchdog); a long row's edit that copies only the part it touches, since a row may be 64 MB; and one resource's groups on more than one kernel thread (slice 3, item 47).
45. **Garbage collection between windows.** Plain writes do not wait on it; calls, app rules and the fold do. In probe P4 a full collection took 29 to 54 ms, and the longest pause flat out was 13 to 29 ms, on a heap of about 42 MB *(measured, provisional)*. The watchdog's wait must sit above the longest pause. **Closes by** slice 2.
46. **Views that keep a table per row, at the batch line.** At a million rows on the cloud box a running sum reads 0.226 ms at the 99th percentile, a filter that keeps keys 0.322, `data` 4's own `sum` 0.371 and a top 10 with a reserve 0.397, against a line of 0.3 *(measured, provisional)*. **Closes by** slice 5, served views.
47. **The one main thread is the next limit.** With the Rust side's ways, two groups fill one main thread; with a served view, one group does (1.5 to 2.8 million records a second) *(measured, provisional)*. **Closes by** slice 3, which grows a resource to 16 groups in a process: measure several groups there, and choose then between more processes and a second thread for views; `data` itself stays on one thread.
48. **The wake's dial, and PERF-08's split.** A busy kernel wakes the main thread at most once in 200 µs, which delays the fold and the calls by up to that much (SHAPES 10.7). The dial belongs to PERF-08's 0.5 ms above the disk's floor and a round trip, split between the Rust side and the main thread. The builder sets the split from P7's floors, by a reading written before P7 runs; a split that would loosen P4's 0.3 ms batch line restates a speed promise, which is the owner's. **Closes** with P7, before the first release (V5-47).
49. **A row held for a synchronous app rule, and a method that acts alone** (`app-judging.1` to `app-judging.4`; slice 4). [SURFACE.md](SURFACE.md) 2.17 has the form (V5-69, card 0023). Before any hold is coded, the lockstep model checks each of these with a planted mistake:
    - A write from app code never waits behind an app rule's hold, so two holds that each write the other's row cannot stall. Behind a step's hold it does wait, as every write does (`method-steps.8`): a step waits for nothing outside.
    - A held ask's stream number is taken when the kernel takes the ask, so a resend that comes while its rule runs is a repeat (`stream-numbers.7`).
    - Every hold drops at a loss of leadership, so a late hand-in to a former leader is dropped and its ask answered as `writer-judging.3` says.
    - The hold's clock is a time, tied to the watchdog's wait and timed with real commits (`app-judging.4`): with Raft a held write first waits for the writes ahead of it on its row to commit.

    Two more hold beside them:
    - A retry (`methods.11`) is a new ask with a new number (`retry.number`); read as the same ask sent again, it broke a safety property. If a call is ever sent again with the same number after `unknown`, two more rules are needed: a copy of a running call waits for that run's answer, and a repeat's `skipped` reads as `unknown` on a call.
    - The next model that judges answers takes the four properties the stream model lacked ([models/call-stream](../models/call-stream/README.md), "What it found that still binds").
51. **A server's rows of groups it is not a copy of** (`whole-hold.1`, `hold.1`). One backing means the row store holds them too, applied from a subscription's frames, not from a log the server keeps. In slice 1 every server is a copy of both groups. **Closes by** slice 2, when a fourth machine joins.
53. **The split key index's slice** (`data-store.1`). It serves only a store that holds its rows, a client's, past 16,777,216 rows. **Closes by** slice 3, where it is placed today.
55. **A kernel that runs ahead of the main thread** (`row-store.8`, ROWSTORE part 5). Until its read-again item in slice 2, nothing bounds the notices the main thread has not taken. A wait was allowed as a stand-in (V5-61) and was not built (SHELL 2.8).

## Answered

| Question | Its answer |
|---|---|
| A, the MUSTs the first build does not reach | V5-26 |
| D, projects per machine | One project per process in the first build (V5-64, [card 0003](cards/0003-slice1-review.md) question 4) |
| E, a method's form; I, a read's value on a server | V5-43 ([card 0007](cards/0007-methods.md), [card 0005](cards/0005-reads-values.md)); from slice 4 a method on a row or a partition acts alone (V5-69) |
| J, the order of several answers of one step | No promise (V5-61); [client DESIGN](../client/DESIGN.md) 2.4 |
| 1, when the Raft port's rules count | In slice 1, with the port (above) |
| 8, one store per resource, one region per group; 54, the log-end value; 56, the text key outward | [ROWSTORE.md](ROWSTORE.md) parts 4, 1 and 7; the checks on a value, SURFACE 2.1 |
| 19, `fero.drop` | `resource-drop.1` to `.3` ([SURFACE.md](SURFACE.md) 2.13) |
| 21, operator recovery | `recover.1` to `.3` (V5-26) |
| 35, where servers run | Linux from slice 1; macOS and Windows in slice 7 (V5-27) |
| 36, questions on bytes; 37, the budgets | [SHAPES.md](SHAPES.md) 12; [budget.json](budget.json) and its cards |
| 42, how `data` learns that listeners come and go | It tells the backing at the first attach and the last leave (`data-backing.3`; `listen` in server/backing.ts) |
| 49's first half, the stream behind a call | `kag-c0` (V5-44, V5-45): `stream-numbers.12` to `.16` |
| 50, the two applies agree | [kernel DESIGN](../crates/kernel/DESIGN.md) 3.6 and 2.5: `wire`'s edits follow `data` 5's lane, and the judge refuses the paths the two read apart (`shape-rule.2`, V5-59). The codec guard checks it |
| 52, what the recorder keeps of reads | Each one, by row or by pass ([RECORDER.md](RECORDER.md) 5.4; one reading left, its 7.2 item 10) |
