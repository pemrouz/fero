# Question 3. Slice 1's review: three things only the owner decides

**Open. Due before slice 2 starts; slice 1's code waits on none of them.** *Its counts were brought up to date on 2026-11-30, and again the same day against card 0006's budget (V5-43); the recommendations are unchanged. That second update found that question 2's option A needs 2 more of slice 4's budget, said below.* Under V5-40 each is the owner's because it is a promise: question 1 changes slice budgets the owner set, and questions 2 and 3 restate parts of bars. If they wait: four snapshot rules stay counted in slice 1, where no code carries them; SC-13 stays half placed; TEST-07 stays met on one group's state only. Silence is never a yes.

## Question 1. Slice 2's budget and four snapshot rules

Probe P6 found five Raft records with no code in the Raft port: the code around the port, the host, must carry them. One, `raft-readindex.4`, moved to slice 4 inside the headroom. The other four are snapshot rules:
- `raft-snapshot.1`: cut a snapshot only at an applied index;
- `raft-snapshot.4`: write it to disk before dropping log below it;
- `raft-snapshot.5`: drop log only below it;
- `raft-snapshot.8`: use a received snapshot only once all of it is on disk.

Card 0001 counted a rule the Raft port carries in slice 1; spec/README counts every other rule at its first use. These four were counted in slice 1 because they were thought to be the port's. Their first use is slice 2's local snapshots and log trimming, and BUILD 3.4 leaves snapshots out of slice 1. Slice 2 holds 137 records against a budget of 132, which is 138 with headroom. With the four it would hold 141 *(counted on 2026-11-30; the counts were 136 and 140 when the card was first written, and the review's changes added `row-store.8` to slice 2)*.

- **A. Recommended: move the four to slice 2, and move 4 of slice 1's budget with them.** Slice 1's budget goes from 262 to 258, which is 270 with headroom, and it would hold 266. Slice 2's goes from 132 to 136, and it would hold 141, under its 142 with headroom. The whole stays 833. Costs: 0 rules, 0 bars, 0 days. Why: rules are counted where they are first used, so the budget follows these records.
- **B. Keep them in slice 1, as rules slice 1's host carries.** The case for it: no number the owner set changes, and the four are small; slice 1 could build a minimal snapshot and trim, which every later slice needs anyway, and so prove the four early. The case against: BUILD 3.4 leaves snapshots out of slice 1 to keep the thin path thin, so this widens slice 1; or the four stay "on" with no code, and the nightly pass cannot prove them until slice 2.
- **C. Keep the budgets and pack rules together until slice 2 fits.** Card 0001 says the budget is not met by packing rules together. `raft-snapshot.4` is already marked "may fold into" `raft-snapshot.5` (low 0), and that is as far as the evidence goes.

Budget line if A is taken:

```
budget 0003: layers L0 86 L1 218 L2 110 L3 146 L4 107 L5 110 D 56 | slices S0 0 S1 258 S2 136 S3 58 S4 145 S5 78 S6 84 S7 22 S8 54 | whole 833 | headroom 5 %
```

If question 2 is answered A as well, S4 reads 147 in this line.

## Question 2. Two clauses of SC-13

SC-13 (many resources) is placed in slice 2 for creating, opening and idling a resource. Two of its clauses cannot be met as written:
1. "Dropping a resource frees its groups, journal space and object-store bytes within `settle.ms` plus one upload; a re-created name never shows old rows, and old cursors are refused." No page states `fero.drop`'s rules (NOTES 19). "One upload" needs the object-store tier, which waits until after the first build (V5-26). Once a drop removes the stored id, a re-created name gets a new resource id, and an old cursor is refused by `subscribe.35`, with the code `bad-cursor` (the bar names `unknown-log`, an older name).
2. "Past the limit, a loud `too-many-resources` error names the fix." V5-2 removed that error from the API, so there is no limit to pass.

- **A. Recommended: restate the two clauses, and the builder writes `fero.drop`.**
  - For the first build, the drop clause becomes "frees its groups and journal space within `settle.ms`"; the store's bytes come with the tier.
  - The limit clause follows V5-2: no resource limit. SC-09's 80 % warning stands.
  - The builder then writes `fero.drop`'s rules, about three records, in slice 4, since slice 2 has no room. Slice 4 holds 151 against a budget of 145, which is 152 with headroom, so the three would take it to 154: slice 4's budget would go from 145 to 147, which is 154 with headroom *(counted on 2026-11-30; when the card was first written the three fitted, at 147 of 152)*. They use refusal codes that already exist; a new name comes back to the owner.
  - Costs: about 3 rules and 2 of slice 4's budget; two clauses of one bar restated. Why: a project of many small resources needs a way to drop them, and the hint for a refused root write already names `fero.drop(name)`.
- **B. Restate the whole drop clause as after the first build, beside OPS-13's erase (V5-26).** The case for it: 0 rules, and drop and erase are designed together, with the tier, so nothing is built twice. The case against: in the first build, resources can be made at 100 a second but never dropped, and a hint names a call that does not exist yet.

## Question 3. TEST-07 across groups

TEST-07 asks that any recorded input can be rerun on the exact state just before it, 100 reruns within 1 s. Slice 6 meets it on one group's state, reading local history with `past()`. An input whose reads span several groups needs the state of all of them at one moment, and that is NOTES G (a cut of a whole project), which is due before forks, after the first build.

- **A. Recommended: restate TEST-07 for the first build as "on the state of each group the input touched, at that input's position in each".** The exact cross-group moment comes with G and forks, beside P-18 and TEST-06 (V5-26). Costs: 0 rules; one clause of one bar restated. Why: an input that reads one partition, the common case, is met exactly; a cross-group rerun is then close but not exact, and says so.
- **B. Bring G forward to slice 6.** The case for it: TEST-07 is met in full, and G is settled before the platform needs it. The case against: G's likely form, a hybrid clock, extends V5-4, changes `writer-time.3` and the leases on it, and needs its own model; that is new work in slice 6 for a case the first build's users rarely meet.
