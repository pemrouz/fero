# Question 3. Before slice 2: five things only the owner decides

**Questions 1 and 5 answered, option A on each (2026-12-20; [V5-62](../../docs/DECISIONS.md)). Questions 2 to 4 open, due as each says below; slice 2's pages and models go on meanwhile, on the recommended options.** First written at slice 1's review (2026-11-29) with questions 1 to 3. *Refreshed 2026-12-20, before slice 2's pages start:* the counts are today's ledger and budget (card 0018's line), `journal.9` joins question 1 (spec/SHELL.md 7.3, item 4), and two points due by slice 2 join as questions 4 and 5: projects per machine (spec/NOTES.md D) and how DEV-03 counts for later models (V5-45 item 6). The recommendations of questions 1 to 3 are unchanged. Each question is yours under V5-40: questions 1 and 2 move slice budgets you set, and questions 2 to 5 restate parts of bars or how a bar is read. Silence is never a yes.

1. **Five slice-1 rules with no code in slice 1.** Move them, and their budget, to slice 2?
2. **Two clauses of SC-13 (many resources) that cannot be met as written.** Restate them, and write `fero.drop`?
3. **TEST-07 across groups.** Restate it for the first build as "each group's state at the input's position"?
4. **Projects per machine.** One project per process in the first build?
5. **How DEV-03's 85 % counts for slice 2's models.** By the design record's way, fixed before each run?

When each is due, and what waits:
- Questions 1 and 2 are due before slice 2's ledger records are written. Until then slice 2 holds 137 records against 132 (138 with headroom), and the pages name new rules without adding them.
- Question 3 is due before slice 6. Nothing waits on it now.
- Question 4 is due before slice 2's page on processes and groups is fixed. The page is drafted on option A meanwhile.
- Question 5 is due before the first result of a slice-2 model. No such model runs until it is answered.

## Question 1. Five slice-1 rules with no code in slice 1

Probe P6 found Raft records with no code in the Raft port: the host around the port must carry them. Four are snapshot rules:
- `raft-snapshot.1`: cut a snapshot only at an applied index;
- `raft-snapshot.4`: write it to disk before dropping log below it;
- `raft-snapshot.5`: drop log only below it;
- `raft-snapshot.8`: use a received snapshot only once all of it is on disk.

The fifth, found at slice 1b's page, is `journal.9`: group segments and their indexes are written only from journal rows a flush covered. Slice 1 writes no group segments. All five were counted in slice 1, but their first use is slice 2's local snapshots and log trimming, and BUILD 3.4 leaves snapshots out of slice 1. Slice 1 is now built, and none of the five has code (spec/SHELL.md 7.3, item 4).

Today *(counted, 2026-12-20)*: slice 1 holds 283 records against 270, its cap with headroom 283; slice 2 holds 137 against 132, cap 138. With the five, slice 2 would hold 142.

- **A. Recommended: move the five to slice 2, and move 5 of slice 1's budget with them.** Slice 1 goes from 270 to 265 (cap 278) and holds 278; slice 2 from 132 to 137 (cap 143) and holds 142. The layers and the whole do not move (838). Costs: 0 rules, 0 bars, 0 days. Why: rules are counted where they are first used, so the budget follows them. The case against: slice 2 starts one record under its cap, so a rule its pages find needs a card.
- **B. Keep them in slice 1, and build them before slice 1 closes.** A minimal local snapshot, the trim below it and group segments. The case for it: no number you set changes, and every later slice needs them. The case against: slice 1's end waits for them, about one to two weeks *(a guess)*, while the laptop's numbers are the only thing slice 1 waits on today; and slice 2 builds snapshots again in full (repair from a peer, sending a snapshot to a copy that is behind), so the minimal form is built twice.

Budget line if A is taken:

```
budget 0003: layers L0 86 L1 218 L2 115 L3 146 L4 107 L5 110 D 56 | slices S0 0 S1 265 S2 137 S3 58 S4 141 S5 78 S6 84 S7 22 S8 54 | whole 838 | headroom 5 %
```

If question 2 is answered A as well, S4 reads 144 in this line, and the layer the three records land in rises by as many as pass its cap (below).

## Question 2. Two clauses of SC-13

SC-13 (many resources) is placed in slice 2 for creating, opening and idling a resource. Two of its clauses cannot be met as written:
1. "Dropping a resource frees its groups, journal space and object-store bytes within `settle.ms` plus one upload; a re-created name never shows old rows, and old cursors are refused." No page states `fero.drop`'s rules (NOTES 19). "One upload" needs the object-store tier, which waits until after the first build (V5-26). Once a drop removes the stored id, a re-created name gets a new resource id, and an old cursor is refused by `subscribe.35` with the code `bad-cursor` (the bar names `unknown-log`, an older name).
2. "Past the limit, a loud `too-many-resources` error names the fix." V5-2 removed that error from the API, so there is no limit to pass.

- **A. Recommended: restate the two clauses, and the builder writes `fero.drop`.**
  - For the first build, the drop clause becomes "frees its groups and journal space within `settle.ms`"; the store's bytes come with the tier.
  - The limit clause follows V5-2: no resource limit. SC-09's 80 % warning stands.
  - The builder writes `fero.drop`'s rules, about three records, in slice 4, where the API surface is built. Slice 4 holds 148 against 141, at its cap of 148 *(counted)*, so its budget goes to 144 (cap 151). The records likely land in the API layer (L4 holds 110 of 107, cap 112) or the groups layer (L1 holds 227 of 218, cap 228); a layer they would pass rises by that many, at most 3. The whole holds 863 of 838 (cap 879), so it does not move. They use refusal codes that already exist; a new name comes back to you.
  - Costs: about 3 rules and up to 3 of slice 4's budget and of one layer's; two clauses of one bar restated. Why: a project of many small resources needs a way to drop them, and the hint for a refused root write already names `fero.drop(name)`.
- **B. Restate the whole drop clause as after the first build, beside OPS-13's erase (V5-26), and the limit clause as in A.** The case for it: 0 rules, and drop and erase are designed together with the tier, so nothing is built twice. The case against: in the first build resources can be made at 100 a second but never dropped, and a hint names a call that does not exist yet.

## Question 3. TEST-07 across groups

TEST-07 asks that any recorded input can be rerun on the exact state just before it, 100 reruns within 1 s. Slice 6 meets it on one group's state, reading local history with `past()`. An input whose reads span several groups needs the state of all of them at one moment, and that is NOTES G (a cut of a whole project), which is due before forks, after the first build.

- **A. Recommended: restate TEST-07 for the first build as "on the state of each group the input touched, at that input's position in each".** The exact cross-group moment comes with G and forks, beside P-18 and TEST-06 (V5-26). Costs: 0 rules; one clause of one bar restated. Why: an input that reads one partition, the common case, is met exactly; a cross-group rerun is then close but not exact, and says so.
- **B. Bring G forward to slice 6.** The case for it: TEST-07 is met in full, and G is settled before the platform needs it. The case against: G's likely form, a hybrid clock, extends V5-4, changes `writer-time.3` and the leases on it, and needs its own model; that is new work in slice 6 for a case the first build's users rarely meet.

## Question 4. Projects per machine

How many projects must one machine host? With tens, each project runs in its own processes and nothing changes. With hundreds or more, one process must hold many projects, and L0's per-process rules change: `journal.1` (one journal stream a process), `links.1` (one link between two machines, one port a process) and `links.2` (a link names one project). Slice 1 builds the journal and the recorder as objects, not one a process, so either answer stays open in the code *(checked: spec/NOTES.md D)*.

Two bars rest on the answer. SC-11 (placed in slice 2): one process holds 1,000 sleeping projects, a quiet project costs no wire traffic, and one project at its quota raises another's p99 by at most 10 %. OPS-14 (placed in slice 7): where a process holds several projects, each project's bytes are encrypted at rest under its own key, and each has its own disk and flush budget. The deploy page the requirements cite as J promises a machine of its own per project, with no other project on it *(checked: REQUIREMENTS on the `design` branch, SC-11's source and OPS-14)*.

- **A. Recommended: one project per process in the first build.** SC-11's three project clauses and OPS-14's per-project keys and budgets are restated as after the first build, decided with the hosted platform; OPS-14's refusal of another project's peer and dir stays (`links.2`, `dir-lease.19`). The code keeps the journal and the recorder as objects, so pooling stays open. Costs: 0 rules, 0 days; two bars restated in part. Why: it is what J promises users today, and slice 2 then spends its weeks on healing, not on a shared tier no user has asked for yet. The case against: a sleeping project keeps a whole process and its memory (not measured), so a cheap hosted free tier is harder to reach (DEP-21's $2.19 a month for a free project is not checked against it); and if pooling comes later, `journal.1`, `links.1` and `links.2` change after users run on them.
- **B. Many projects in one process, from slice 2.** A process holds each project's dir, journal stream and groups as objects; links carry several projects, or one link per project pair; sleeping projects wake on use; each project gets its own disk and flush budget, and OPS-14's keys at rest move from slice 7 to the slice that pools. The case for it: SC-11 as written, and the hosted tier's cost per sleeping project falls. The case against: about 8 to 15 more L0 records and two to four more weeks in slice 2 *(a guess)*, past slice 2's budget, so a budget card follows; J's promise of a machine per project changes, which is a promise to users (REQUIREMENTS X19); and it builds a shared tier before the platform that needs it is designed.

## Question 5. How DEV-03's 85 % counts for slice 2's models

DEV-03 asks that every safety rule of the replication and placement layers is in a model that catches at least 85 % of its one-rule mutants "made as DEV-10 says". DEV-10 (c) says a guard or update is a rule only if removing it lets the checker find a counterexample; DEV-10 (d) says mutants are made by script from the model's text, never picked by hand. The models so far (P5, models/slot-move, models/founding, models/call-stream) used hand lists and counted every mutant in, and said so. models/call-stream fell short on that count (37 of 50, 74 %), and V5-45 accepted it for that model alone; item 6 sends this question here, before the next model's result. Slice 2 runs several: founding with the directory, a clean stop behind a partition, many elections at once after a crash, and the row store's window mark. Their counting must be fixed before any of them runs. Past models keep their records under every option.

- **A. Recommended: the design record's way, fixed before each run.** For each model: drop each guard and update alone to find which are rules (DEV-10 (c)); make DEV-10 (d)'s mutants of those rules by script; set aside a mutant only when a mechanical check shows it equivalent (the same reachable states and steps as the model's at the run's bounds), listed with its check; count a rule the slice's frame never reaches at the slice that makes it live, listed. A reading with these lists is written before the mutants run. The case for it: it reads "made as DEV-10 says" with all of DEV-10, it is the way E-16 and E-17 judged their models, and a script, not a hand, makes the set. The case against: about a day once for the script *(a guess)*, and the rule-finding runs add hours a model; it may score lower than a hand list; and it reads DEV-03 more closely than the four models before it, so slice 2's figures are not like for like with theirs.
- **B. The hand list, as the four models before.** Each model's page lists its mistakes by hand before the run; every one counts in, equivalent or not. The case for it: cheap, and like for like with the past. The case against: it is not DEV-10 (d)'s letter, a hand can lean toward a pass, and mistakes that can never be caught count as misses, which is how models/call-stream fell short.
- **C. DEV-10 (d)'s letter on the whole model.** A script mutates every line, the network's and the crashes' too, and every mutant counts. The case for it: DEV-03 to the letter, no judgement anywhere. The case against: it will very likely score far lower (the slot move's scripted run caught 39 % where its hand list caught 89 %, design branch E-15); swapping two parts of an action makes equivalent mutants by construction; and a surviving mutant cost 435 to 539 s of runs in models/call-stream, so 10 to 30 hours a model *(a guess)*.
