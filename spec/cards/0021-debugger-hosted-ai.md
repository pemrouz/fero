# Question 21. Where do the debugger, the hosted version and the agent platform go, and should a light top-down track run beside the stages?

**Answered 2026-12-20: option A on each question** (V5-65 in [DECISIONS](../../docs/DECISIONS.md)). The card below is kept as it was asked.

**Asked 2026-12-20.** Four questions, each yours under V5-40: questions 1 to 3 set direction and move budgets you set, and question 1's option A places a MUST bar. Silence is never a yes.

1. **The debugger.** Place OPS-04 in the plan, and where?
2. **The hosted version.** Give it a stage of its own after stage 8?
3. **The agent platform.** Give it a stage of its own after the hosted one?
4. **A top-down track.** Run small throwaway sketches of the debugger, the agent flow and hosting now, on today's code, to find early what the stages must change?

When each is due, and what waits:
- Question 4 is due first: nothing waits on it, but its value falls as stages 2 and 3 are built, since they hold the parts the sketches would test (snapshots, history, code identity, slot moves).
- Question 1 is due before stage 4's page, where option A puts the first half.
- Questions 2 and 3 are due before stage 7's page. Nothing in stages 2 to 6 waits on them.

## Where each stands today

*(checked: spec/README.md, spec/slices.json, spec/later.json, spec/NOTES.md D and 40; the design branch's REQUIREMENTS and DESIGN-V5 6.1 and 6.2; `node tools/grid.mjs` on 2026-12-20)*

- **The debugger.** REQUIREMENTS OPS-04, a MUST: "It opens captures and live clusters, with log positions, and replays any run." No slice names it, so it is not placed (spec/README.md, "A bar that `slices.json` does not name is not placed in a slice yet"). Its parts are placed or built: in slice 1 the recorder (OPS-11(d)), a real run replayed in the simulator byte for byte, the viewer on simulated and real runs (TEST-08), the dashboard and one method call replayed alone are built; slice 3's viewer shows a move's window; slice 7 shows each ask's attempt id and trace context "in the debugger" (OPS-11(b)).
- **The hosted version.** "fero deploy" has its own page outside this repo, and DESIGN-V5 6.1 maps its fourteen needs onto v5. In the slices: SC-11 in part (slice 2; its many projects a process waits on NOTES D, card 0003 question 4), DEP-01's roll (slice 2), OPS-08's numbers (slice 4), OPS-14 and the CLI (slice 7). The object-store tier, restore and forks are after the first build (V5-26; 37 records in `later.json`). Log replicas, sleep and wake have no record anywhere. The service itself (sign-up, billing, the control plane) is in no page.
- **The agent platform.** NOTES 40 checked its needs (forks, replay of app code, the edge to outside services, tapes, agents with roles and budgets, many projects a machine) against the layers on 2026-11-29: none forces L0 or L1 to change, and its groundwork is placed in slices 2, 4, 6 and 7. Its headline, "try each change in a fork and replay last week", waits for forks, after slice 8. "fero test"'s AI part and `fero change` (DESIGN-V5 6.2, piece 10) are in no slice.
- **Budgets today** *(counted)*: slice 4 holds 148 against 141 (cap 148, at its cap); slice 7 holds 22 against 22 (cap 23); the whole holds 863 against 838 (cap 879).

## Question 1. The debugger

- **A. Recommended: two halves. The recordings half in stage 4, the live half in stage 7.**
  - Stage 4: a tool that opens a run's folders (simulated or real), lists every write by its log position, steps through it, and replays any run or any one call. It is built from the recorder, the replay and the viewer that exist, so it needs no new rule *(reasoned)*: it reads tapes and journals, as the viewer does.
  - Stage 7: attach to a live cluster, read-only, through the door with a token, with OPS-11(b)'s trace ids. This needs rules: who may attach, what it may read, that it never changes state, and a bound on its cost to the cluster, about 4 to 8 records *(a guess)*. Slice 7's budget goes from 22 to about 30; the whole stays under its cap (871 at most against 879).
  - Costs: a tool in stage 4 (not sized), up to 8 records and 8 of budget in stage 7. Why: OPS-04 is a MUST with no home; the builders debug every later stage with the same tool, so the first half pays back early; a live attach needs the door, which is stage 7's.
- **B. All of it in stage 7.** The case for it: one place, built once, with the door and the traces beside it. The case against: the stages before it get no debugger, so each keeps reading tapes by hand, and users see none until stage 7.
- **C. Restate OPS-04 as after the first build**, beside V5-26's list. The case for it: 0 rules, 0 budget. The case against: the first build ships with a MUST unmet and no debugger, where v4 had one.

## Question 2. The hosted version

- **A. Recommended: a stage 9, "hosted", after stage 8, and a host's-needs list checked at each stage's start.**
  - Stage 9 holds the object-store tier, restore, forks, sleep and wake, log replicas, and `fero deploy` with its roll. The tier's, restore's and forks' 18 records in `later.json` move into it with a budget card at its start; log replicas and sleep and wake are written then (not counted).
  - Now: the fourteen needs of DESIGN-V5 6.1, as a one-page list in spec/, which each stage's page checks at its start, naming any need it makes harder.
  - Costs: one page now; no rule or budget until stage 9's card. Why: it puts the hosted version on the map, and the list stops stages 2 to 8 drifting away from it.
- **B. Keep it as now:** after the first build, with no stage, and only the list. The case for it: nothing is promised yet about a product whose shape is still open. The case against: it stays off the map, and no date or order is set for it.
- **C. Bring sleep and wake and the tier forward into stages 2 and 3.** The case for it: a hosted test run comes sooner. The case against: the tier's 6 records in `later.json` and the unwritten log replicas join stages that are already at their caps (slice 2 holds 142 of 143 after card 0003); stage 2's code waits on the laptop's kill line anyway; it delays healing and growth.

## Question 3. The agent platform

- **A. Recommended: a stage 10, "the agent platform", after stage 9.** It holds `fero change`, agents with roles and budgets, the edge process to outside services, and "try each change in a fork and replay last week". Its groundwork stays where NOTES 40 placed it. Costs: no rule now; its rules are unwritten (perhaps 30 to 60 *(a guess)*), carded at its start. Why: its headline needs forks, which come with the tier in stage 9.
- **B. An earlier first cut, without forks**, after stage 6: replay recorded calls (TEST-05, TEST-07) against a changed handler on a copy of the state, and show what differs. The case for it: the core of the flow, sooner. The case against: a copy is not a fork (it costs the resource's size, where TEST-06 asks under 1 KB), so part of it is built twice; it adds a stage's work before stage 7.
- **C. Keep it as now:** groundwork only, no stage. The case against: as in question 2, B.

## Question 4. A top-down track beside the stages

The stages build each layer before the one above it. A top-down track sketches how the finished things would be used, on today's code with stand-ins, to find early any change the lower layers need. Before the first public release a byte change costs a card, not a rebuild (NOTES 40); after it, a migration.

- **A. Recommended: a light track, one sketch at a time, each time-boxed.**
  - Three sketches, in this order, each about two days *(a guess)*: (1) **the debugger**: a page over the recorder and the viewer that opens the first example's kept folders and steps through its writes, with a stand-in for a live attach that follows the tapes as they grow; (2) **the agent flow**: change a method's handler, replay the recorded calls against the old and the new handler with slice 1's one-call replay, and list the answers that differ, on a copy of a simulated world standing in for a fork; (3) **hosting**: roll the first example's three servers onto new code one at a time, and stop and wake a quiet project, by hand.
  - The code is throwaway and stays out of the product's folders. Each sketch ends in a page of findings, each written as an ask of a named stage. An ask that moves a promise, a bar, a byte shape or a budget comes to you as a card; the rest go into that stage's page as the builder's.
  - Costs: about six days of building over a few weeks, beside the stages; no rule, no budget, no gate. Why: the stages now being built (2 and 3) hold what forks, replay, sleep and wake rest on; a finding there is cheap now and costly after.
  - The risks, and their guards: sketches read as promises (each is marked throwaway, and nothing it shows is a promise until a card says so); the track grows into a second build (one sketch at a time, time-boxed, and it stops if two sketches in a row find nothing); a stand-in misleads (each finding names the stand-in it rests on).
- **B. A larger track**: working prototypes kept up to date beside every stage. The case for it: more found, sooner. The case against: about as much work as a stage, all the time; prototypes drift from the real code and are built twice.
- **C. Not now**: sketch once stage 4's API is built. The case for it: the sketches use the real surface. The case against: stages 2 and 3 are built by then, and a change they need costs more.

## What the builder does meanwhile

Nothing here blocks stage 2's pages or models. Until you answer, the builder adds no stage, no record and no budget for any of the three, and runs no sketch.
