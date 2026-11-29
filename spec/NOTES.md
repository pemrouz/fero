# Notes on the ledger

What the ledger leaves out, what was settled when its layers were put together, and what is still open. Counts are from `tools/grid.mjs` *(counted)*. Everything else here is *reasoned* unless marked.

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
- **A partial model is marked.** 26 records are known by a model of a smaller or an older form of the rule; their evidence starts with "partial model:".
- **27 ids are retired** ([retired.json](retired.json)): five dropped as repeats when the layers were put together, 18 replaced by `stream-numbers.1` to `.11` (V5-30), slot-move.21, replaced by `slot-move.23` (V5-34), raft-config.6, folded into `raft-config.5` by slice 1's review (P6 found the two are one guard in the port), and two that V5-42's form moved into the kernel: fold-all.5 into `row-store.2` (the leader applies the bytes its judge wrote) and data-snapshot.1 into `row-store.5` (a server's rows, and so their snapshot, are the kernel's).
- **Records that sit in a layer other than their mechanism's:** `srchi-marks.1` is L5, `srchi-marks.15` is L4 and `scan.17` is L4. The layer is a field, not part of the id.

## Open questions

Each needs a pick before its slice. None blocks the budget card.

**For the owner** (the budget card was answered as V5-25)

A. **Answered: V5-26.** The MUSTs the first build does not reach are restated as after the first build, each with its reason: P-06's `none` rung and PERF-03; P-18 and TEST-06 (forks); OPS-07 (restore); F-18 (the slow-leader rule; the watchdog of slice 2 covers a stuck main thread only, *reasoned*); OPS-13 (erase, no rule yet). F-12's recover command is built in slice 2: `recover.1` to `recover.3` hold the command, beside `meta-directory.2`, `meta-directory.3`, `meta-directory.7` and `slot-table.7` (slice 3, with slot epochs).

B. **From V5-39.** A leader counts only the machines it can see. So in a founding race on three machines, the home group can open and take a write with one copy before the other two have taken up the id *(checked: founding, on `fd-small`'s world)*. A machine that holds the id and is down, and that no placement names yet, is not counted either. Should a resource founded for several machines wait for them, and how would a leader know?

C. **Moved to the builder by V5-40.** A group record written before the other machines are listed names the founder's machine, which stays the preferred member of that group (probe fd-spread). Where leaders land is judged by a test, not by taste: slice 3's move policy must spread the preferred members once the machines are listed, with fd-spread as the check.

D. **Projects per machine** (by slice 2). How many projects must one machine host? With tens, one process each and nothing changes. With hundreds, L0's per-process rules change later (`journal.1`, `links.1`, `links.2`). Slice 1 builds the journal and recorder as objects, not one per process, so either answer stays open. Two bars rest on the answer: SC-11's thousand sleeping projects in one process and its quota clause (placed in slice 2), and OPS-14's keys and budgets per project (placed in slice 7). With one process per project, SC-11's first clause cannot hold, and restating it is the owner's.

E. **How app methods are written** (by slice 4). A short synchronous step at the path's leader, whose writes commit as one entry and replay exactly; or today's awaited handler, where each write is its own commit (`methods.10`). It shapes every app on fero, and touches V5-16 item 3. Input: how many of the 22 patterns and the examples await a remote read or an outside answer inside a handler.

F. **Access tokens** (by slice 7). A token-signing key apart from the door secret, and revocations that act within seconds. It supersedes part of V5-18 item 13.

G. **A cut of a whole project** (before forks). A hybrid clock, which extends V5-4's consequence and needs its own model; cuts per group only; or a cut inside a quiet gap wider than the clock bound. TEST-07's rerun on the state across groups rests on it (placed in slice 6, on one group's state until then).

H. **The licence** (before the first public release). The repo root has no licence file; the crates say Apache-2.0; v4 is MIT.

I. **The read promise on a server** (before slice 1's backing is built). API 3.9 promises that two reads of an unchanged row give the same object (`===`) for `data`'s object rows (`data-store.5`, V5-21 item 4), and says a compact source makes a row on read, compared by `version`, chosen only by an explicit setting (V5-21 item 7). V5-42 makes every server's rows a compact source, with no setting. So on a server, `get()`, a handle's `value` and a handler's reads would no longer keep `===`, unless `data` keeps each row it hands out until the row changes, a cost no probe measured. It changes what users see, so it is the owner's: [card 0005](cards/0005-reads-values.md), question 1. `data-store.5` stays as written until then, and binds clients either way.

**Slices**

1. The Raft port's rules for snapshots, learners, leader transfer, the read index and membership changes are counted in slice 1 with the port, but are first used in slice 2, and BUILD 3.4 lists snapshots and learners as left out of slice 1. If a slice means first use, 32 records move from slice 1 to slice 2 (225 and 164). The budget card names this. Five Raft records with no code in the port follow first use (see Settled). **Picked 2026-11-29:** slice 1's one conditional write is the `version` guard of `judged-writes.1`; the other five conditions are refused by name until slice 4, and ops come in slice 4 (`judged-writes.2`).
2. `links.6` (a server listens only on its own machine until the door) is a refusal that slice 7 removes. Is such a stand-in a ledger record?
3. `migrate.1` is in slice 8 because it needs `scan()`, but the 22 patterns run in slice 6.
4. `lock-rows.2` and `lock-rows.3` are in slice 5, since the view form of `derive` needs them; the plan lists locks in slice 6.
5. `timeline-merge` is in slice 7, but slice 1's viewer may already merge logs by writer time.
6. `open.6` is in slice 1; its last clause leans on the clean stop of slice 2.
7. The byte-rate cap is in slice 2, though slice 1 already has a catch-up. Whether a move's fenced part skips the cap is not decided.

**Homes and repeats still to judge**

8. Does a server that holds several groups keep one store per resource, or one per group? Since V5-42 a server's store is the kernel's row store, one per resource behind one backing (`whole-hold.1`); how it is laid out by group inside is the row store's design (item 44). `hold.1`, `row-store.6` and `data-partials.1` lean on it.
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

19. `fero.drop` and `fero.erase`: no page states their rules, so OPS-13 has no record; V5-26 restated it as after the first build. SC-13's drop clause needs `fero.drop`'s rules too, and its timing names the tier's upload; slice 1's review sends that clause to the owner.
20. A root write from an untyped or hostile client: refused at the client (`write-surface.5`); nothing makes the leader refuse it.
21. **Settled by V5-26.** Operator recovery is the recover command of slice 2 (`recover.1` to `recover.3`), so F-12 is placed. Which copies' logs it compares, and how it lists what may be lost, are slice 2's to settle.
22. Peer clock readings on Raft's messages, which `writer-time.1` needs.
23. The two rules of the line (bytes cross in batches through a fixed list of calls; kernel code touches no file, socket, clock or thread) are held as budgets and pins, not as records. Since V5-42's pass, the wake that carries the first is a record (`main-wake.1`), and so is the kernel's taking asks already read (`links.8`).
24. Health: every wait shows its reason. Read as an interface, not a rule.
25. Keeping leader hints fresh; a data upgrade that switches per group; the wire form of a bump addressed to a group (`derive-view.9` holds the rule, SHAPES has no frame for it).
26. The code a deriver or a fold ends with past its bucket limit (`derive-view.12`, `emit-fold.6`): no page names it, and `too-many-keys` is taken by once names. Also `old-fold`, `rows.max` per group, when a fence table entry may go, and the guard for when most clocks are wrong.
27. `healing-self.18`'s refusal has no name; `busy` is taken.
28. `fero.revoke` ends access within one ping, but the revoked list is said to come from config. `cluster-credentials.8`, `cluster-credentials.11` and `cluster-credentials.14` lean on the answer.
29. If restore stays later, a move made before it never puts its epoch in the restore mark. Either the move writes the mark from slice 3, or restore seeds it from the home log.

**Evidence that is owed**

30. The owner decided card 0002 (V5-33 to V5-39), and the records carry the models' evidence. Still owed, or open:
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
34. The "seeds" and "measured" records of L3 to L5 and D rest on prototypes beside `data` 4, in one process, not on v5 code. The records V5-42's pass added (`row-store`, `main-wake`, `app-judging`, `links.8`, `data-backing`) rest on probe P4-perf: one row shape, one built-in check (the version guard), an instant commit, `data` 4 with sinks standing in for `data` 5's operators, timed on the shared cloud box.

**The pages**

35. **Settled by V5-27.** Servers run on Linux from slice 1; macOS and Windows servers come in slice 7.
36. [SHAPES.md](SHAPES.md) section 12 lists 33 questions on bytes; 9, 21 and 24 are closed, and since 2026-11-29 questions 7, 17 and 26 each name a closing slice (17's privacy half stays open past slice 3, with its reason). Question 33, what an old client that stops on such an item tells the app, is a name users read, so the owner's. SHAPES marks `SNAPSHOT` and `TIMEOUT-NOW` as first sent in slice 2, though their Raft rules are on from slice 1 (question 1). Two are conflicts in the record: whether a batch or a record is one Raft entry, and the two meanings of `busy`. Two need a card: how a value comes back (the order of an object's keys, and a field set to `undefined`; the encoding itself is settled, tagged binary, by probe P4-perf), and one shared log against a journal plus segments.
37. The budget: see [cards/0001-budget.md](cards/0001-budget.md), and [cards/0002-models.md](cards/0002-models.md) for slice 3 at 58 (V5-36).

**Decision fields**

38. `growth.2` to `growth.4`, `clean-stop.4` and `clean-stop.5` keep a null decision. They are E-59's own rules; V5-20's items 22 and 23 and its consequences name only the leaver that stays, the exit and growth's first rule.
39. `ws-listener.1` to `ws-listener.3` and `links.6` name V5-24 item 2, the accepted plan, as their why: the plan is where the listener and the trusted-network stand-in are set.

**The path to the agent platform**

40. A review on 2026-11-29 checked each need of the planned agent platform (forks, replay of app code, the edge to outside services, tapes, agents with roles and budgets, many projects per machine) against the six layers. No need forces L0 or L1 to work differently: the platform sits on L4 and L5 as libraries, tools and one edge process. The real point of no return is the first public release; before it, a byte change costs a card, not a rebuild. What it adds, by when:
    - **Slice 1. Done 2026-11-29.** Growth rules for the bytes clients read: SHAPES 11.11, with `subscribe.42`. A reader skips what follows the fields it knows by the record's length; every record kind, change type, system body code and value tag has a class, "may skip" or "must understand", read from its number; an old client that meets a must-understand item stops and subscribes again, once, never skips it; a value tag past the base set carries its own length, and 11 to 13 are kept by name (a sealed value, a blob reference, a typed number array). A writer time on DELTA: SHAPES 7.6, records in runs of one batch with a time step each, 2 to 5 bytes a batch, with `subscribe.41`.
    - **Slice 1, gaps in its own spec. Done 2026-11-29.** Kind-4 system records in every group's log: SHAPES section 8 and 11.3. Guard codes 5 (`lock`) and 6 (`expired`): SHAPES 7.5, with slice 1's one conditional write the `version` guard (`judged-writes.1`). The lock token and the once name: on SHAPES section 0's list of open fields, behind more-flags bits 2 and 3 (5.2 fields 13 and 14). Questions 7, 17, 21 and 26: closing slices in SHAPES section 12. The nonce: in `HELLO`, as `cluster-credentials.1` says (SHAPES 7.3).
    - **Slice 1, bars no slice names. Placed 2026-11-29** in [slices.json](slices.json): TEST-02, TEST-08 and OPS-11(d) in slice 1; DEP-01, SC-11 and SC-13 in slice 2, as far as it reaches; TEST-04, TEST-09 and OPS-08 in slice 4; TEST-03, TEST-05 and TEST-07 in slice 6; OPS-11(a) to (c) and OPS-14 in slice 7. One record was added and one widened, inside the headroom: `world.4` (binding) and `world.2` (`ctx.now()` and `ctx.id()`). SC-11 and OPS-14 rest on D; TEST-07's state across groups on G; SC-13's drop and limit clauses go to the owner.
    - **Slice 2.** A code identity that hashes the whole bundle (the app's modules, the lockfile, Node's major version, `data`'s build), not the text alone; a snapshot kept at the start of the history window, with a row digest (`past-reader.1` starts from one); history split into a hard part and a soft part (replay, forks, the recorder), the soft part dropped first when the disk is low, with an alarm.
    - **Slice 3.** The restore mark (item 29).
    - **Slice 4.** A method's time, ids and randomness come from the world, and its ids from the recorded input (under a test world, `ctx.now()` and `ctx.id()` already do from slice 1, by `world.5`, for TEST-02); a time budget per handler; each simulated server loads its own copy of the handlers (TEST-09); bind rules (`world.4`, added 2026-11-29 for TEST-04), with a fork world that refuses live; browser session renewals priced.
    - **Slices 6 and 7.** A call that keeps failing is parked, with an alarm; the edge runs as its own process, the only holder of outside keys, with one tenant's code per process kept off the network by the operating system, since judging stays in the app's own process (V5-6, V5-20); a revoke stops running handlers.
    - **To model or probe before relying on it:** a format raise with a copy down (slice 2); the once-names model owed since V5-30 (moved to slice 3's model track); replay of one method call from the recorder (slice 1).
    - The platform's headline, "try each change in a fork and replay last week", waits for forks and the tier, after slice 8.

**V5-42's form: the open designs**

V5-42 put a server's rows and its built-in checks in Rust, and probe P4-perf stacked the wins that became rules (`row-store`, `main-wake`, `app-judging`, `links.8`, `data-backing`). Each design below is open. Each names the slice it must close by, and none blocks slice 1a from starting.

41. **Row numbers across restarts, snapshots and slot moves** (`data-backing.2`). A row number lives only in one process: no frame, record or snapshot carries it, only the recorder's tape for a replay of that run (SHAPES 10.1). Inside a process a place moves or is reused only between steps (`row-store.2`), and `data` hears of a remove before the add that reuses its place, in one take, in order. A restart builds every table again, from nothing. A picture installed replaces a group's rows, so `data` must drop what it was told of them and rebuild its tables for them (SHAPES 10.3, kind 4); a slot move adds the slot's rows at the target and drops them at the source. What user code reads stays the text key, as on a client: a diff entry, a commit's `recs()` and a handler's lens show it, made from the backing when read (`data-backing.2`); the number is `data`'s own key inside. **Closes by** slice 1 for what user code reads (a server app's `connect()` is a listener there), slice 2 for restarts and installed pictures, slice 3 for slot moves.
42. **How `data` learns that listeners come and go** (`data-backing.3`, `row-store.4`). The probes chose lean or full notices once, at setup. `data` must tell the backing at once when its first listener of a source attaches and when its last one leaves, a mid-batch attach included (`data`'s clause 7 defers it to the commit), and a listener's first state comes from reads, which show the last take (`row-store.3`), so the switch at the next take loses nothing *(reasoned)*. **Closes by** slice 1: a server app's `connect()` is a listener there.
43. **How followers apply** (`row-store.2`). A follower parses each record from the log's bytes and finds its row: more work a record than the leader's apply from its judge's parts, and not timed. A follower must keep up with its leader at PERF-09's rate. **Closes by** slice 1b, with a pin beside PERF-09; slice 1a builds it.
44. **The row store's growth and big rows** (`row-store.1`). The probe's store grows by copying every place, which is the long stall `data-store.1` was made to cure in `data` (E-66: 631 to 688 ms at 8.4 million keys), now in Rust; it must grow in small steps, so no growth breaks F-06's "no false failover in 1 s". A row longer than a place (87 bytes of value in the probe) moves to a buffer of its own: tested, not timed, and a row may be 64 MB. How it is laid out by group is open too: one kernel thread owns a set of groups (BUILD 4.2), and one resource's groups may sit on more than one. **Closes by** slice 1 for big rows (records of up to 1 MB come in slice 1, SHAPES question 27), slice 2 for growth (the failover clock and the watchdog), slice 3 for the layout by group, where a process holds many groups (item 47).
45. **Garbage collection between windows.** The stacked form collects 25 to 38 ms in each 10 s flat out, and none with the wake's dial; paced, no pause fell inside a window *(measured, provisional)*. But a pause still delays the work waiting behind it: in P4 a full collection took 38 to 54 ms, and without the dial the longest pause was 13 to 29 ms. Plain writes no longer wait on it; calls, app rules and the fold do. The watchdog's wait must sit above the longest pause. **Closes by** slice 2 (the watchdog), with the pauses measured again on the quiet machine in slice 1b.
46. **Views that keep a table per row, over the batch line.** At a million rows a running sum passes P4's batch line (0.226 ms), but a filter that keeps keys (0.322), a top 10 with a reserve (0.397) and `data` 4's own `sum` (0.371) do not *(measured, provisional)*. Each updates a `Map` or `Set` keyed by row number for every changed row. They were sinks standing in for `data` 5's operators (`data-views.7`, `data-views.4`). **Closes by** slice 5, served views.
47. **The one main thread is the next limit.** With the Rust side's ways, two groups fill one main thread; with a served view, one group does (1.5 to 2.8 million records a second) *(measured, provisional)*. Slice 3 grows a resource to 16 groups in a process. **Closes by** slice 3: measure several groups per process there, and choose then between more processes and a second thread for views; `data` itself stays on one thread.
48. **The wake's dial, and PERF-08's split.** A busy kernel wakes the main thread at most once in 200 µs in the probe, which delays the fold and the calls by up to that much (SHAPES 10.7). The dial belongs to the latency budget: PERF-08's 0.5 ms above the disk's floor and a round trip, split between the Rust side and the main thread. Judging now sits on the Rust side of that split, in each write's wait before the commit: 0.11 to 0.14 ms a batch in P4-rust-judge *(arithmetic on the measured)*. The builder sets the split from P7's floors, by a reading written before P7 runs; a split that would loosen P4's 0.3 ms batch line restates a speed promise, which is the owner's. **Closes by** slice 1b.
49. **A hold under a real commit, and the stream behind a call** (`app-judging.1`, `app-judging.2`). The probes commit at once. With Raft, a call waits for the writes ahead of it on its row to commit, and then holds the row for its round trip to JavaScript, so plain writes to that row wait at least a commit. The hold's clock was 64 steps in the probe; it needs a time, tied to the watchdog's wait. The probes also had no streams. A writer's writes to one slot are one stream, taken in order (`stream-numbers.4`); a call is in its writer's stream too. Before V5-42 every write went up in order. Now a plain write from the same writer, sent behind a call, is not held by the call's row: if the stream's high mark moves only when the call's write is judged, the plain write names a number above the mark and is refused gap (`stream-numbers.6`) until then; if the kernel holds the stream as it holds the row, it waits instead. **Closes by** slice 1a for the stream, with the leader's lockstep model, and slice 1b for the hold's time, timed with real commits.
50. **The two applies agree** (`fold-all.1`). A server applies a record in Rust, into bytes; a client folds it through `data`'s lane, into objects. They must give the same row: the same fields, values and key order. From slice 4 the shape rule refuses the paths where `data`'s clause 10 would make a parent up, so a logged record never needs one; until then, field writes below a row reach the apply unchecked, and the kernel's apply must follow clause 10's law itself (a parent that is not an object becomes a clean `{}`) *(reasoned)*. The codec guard between the kernel and the client (V5-23 item 3) checks it. **Closes by** slice 1.
51. **A server's rows of groups it is not a copy of** (`whole-hold.1`, `hold.1`). One backing means the row store holds them too, applied from a subscription's frames, not from a log the server keeps. In slice 1 every server is a copy of both groups. **Closes by** slice 2, when a fourth machine joins.
52. **What the recorder keeps of reads** (SHAPES 10.4). `input-recorder.6` records every crossing, so every read of a row by key is a tape event, though a read changes nothing in the kernel. **Closes by** slice 1, with the recorder's two pins: either a read is recorded at its cost, or the rule is narrowed to crossings that change kernel state.
53. **The split key index's slice** (`data-store.1`). It now serves only a store that holds its rows, a client's, past 16,777,216 rows; on a server the row store keeps the index. **Closes by** slice 3, where it is placed today.
