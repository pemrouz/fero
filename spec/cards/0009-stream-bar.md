# Question 9. The stream model fell short of DEV-03's 85 %: may the stream's code merge, and on what terms?

**Answered 2026-12-06: A, accept 37 of 50 for this model, written down as "DEV-03 not met, accepted"** (V5-45 in [DECISIONS](../../docs/DECISIONS.md)). The owner did not pick among the options: they left the choice to the builder's judgement, and the builder took the option this card recommends. A's two conditions hold: the merged code is the judged frame (call 1), and how DEV-03 counts for later models comes as its own card (call 15). None of the builder's calls below was pulled up, so calls 3 to 5 stay as they are. Until step D4 merges the stream's code, the owner may still change the answer. The card below is kept as it was asked.

**Open from 2026-12-03 until 2026-12-06.** One question, yours under V5-40 item 1, which gives you promises: a bar added, dropped or restated.
1. The owed run of [models/call-stream](../../models/call-stream/README.md) caught **37 of its 50 one-line mistakes (74.0 %)**. DEV-03 asks 85 %, which is 43. So, as V5-44 item 3 fixed, the stream's code is not merged, and the bar comes back to you. What now? Most answers restate DEV-03, V5-44 item 3, or how the bar is measured, for this one model.

Below the question are 15 calls the builder has made or will make. You can pull any of them up as a card. The first one decides which figure is true of the code that merges.

When it is due, and what waits:
- Question 1 is due before step D4 merges the stream's code (crates/kernel/DESIGN.md 6). Stage D is the kernel plan's last: D1 to D3 go on a branch once B6 lands, and D4 merges them. No date is set; the build has finished step A3.
- If it waits, the stream's code is not merged. A4 to B11, stage M, and D1 to D3 on their branch go on. Slice 1a cannot end, though it also waits on stage M, B11 and the quiet machine.
- The builder's call 1 is settled before D1, since D1 would build the table of running calls.

Silence is never a yes.

## Background

**The bar.** DEV-03 is a requirement marked MUST. A model must catch "≥ 85% of one-rule mutants made as DEV-10 says". DEV-10 (d) says mutants are "made mechanically from the model text, never hand-picked" *(checked: design branch, REQUIREMENTS)*. V5-44 item 3 owes this bar for models/call-stream before the stream's code merges: "If it falls short, the stream's code is not merged, and the bar comes back to the owner."

Some words first:
- A **one-line mistake** (a mutant) is one line of the model changed on purpose. The page lists them by hand: 68, and 2 for a line added for this run. A **pair** is one mistake in one frame. A pair is **caught** when a property fails on a run where that property holds with nothing planted.
- **`kag-c0`** is the form you took in V5-44: while a run of a writer's call to a partition is live, the leader refuses that writer's later ask to that partition. **`unknown`** is the answer when fero cannot tell whether a call ran.
- A **world** is one small situation the checker (TLC) explores in every order. Each world also has an `O1Def` run, which checks a writer's order.
- The **table of running calls** makes a second copy of a running call wait at the leader for that run's answer. **`skipped`** is the answer to a repeat whose answer is no longer kept.
- A **frame** says which of these two is on. **As built**, the judged frame, has no table, and the client reads a call's `skipped` as `ok`. The reading fixed this as the code slice 1 merges. **As run**, the record frame, has both on (the client reads a call's `skipped` as `unknown`), as card 0008's record ran.
- **Rechain**: after `unknown`, the call is not sent again, and the writer's next write names the number before the call's (`stream-numbers.14`). So no copy of a call a leader took reaches a leader again (the page calls this L7).
- The **judged runs** are 21 worlds, their `O1Def` runs and 4 live runs: 46 in all. The 3 **resend runs** send a call again after `unknown`. Slice 1 never does, so they count only in the record frame, "on any run". "The pick's way" means without them.
- A **direct check** is a property that checks a guard's own purpose, not a harm a user would see.
- A **floor** is a writer's lowest unanswered number. The leader keeps answers until the floor passes them (`stream-numbers.9`).
- **Stage D** is the kernel's code for calls and the stream. **D4** is its merge.

### The result

The reading was fixed on 2026-12-02, before the run (the page's section "The owed run (V5-44 item 3): the reading, fixed before it runs"). The run was on 2026-12-03, from 00:47 to 03:39. It matched the forecast pair for pair *(checked: the page, "The owed run: the result")*. A frame's **pass line** is 85 % of its pairs, rounded up, fixed before the run.

| Frame | Runs | Caught | Pass line | Verdict |
|---|---|---|---|---|
| **As built: the headline** | the 46 judged runs | **37 of 50 (74.0 %)** | 43 | **short by 6** |
| As run, the pick's way | the same 46 | 35 of 52 (67.3 %) | 45 | short by 10 |
| As run, any run | the 46 and the 3 resend runs | 41 of 52 (78.8 %) | 45 | short by 4 |

The frames agree: each falls short. As built has 2 pairs fewer: m34 and m64 sit on the table's lines, so they do not apply there.

The figures beside it, each with its own pass line (85 % of its pairs, rounded up) *(checked: the page; the three rows on frame-dead pairs by arithmetic)*:

| Figure | Caught | Line | Verdict |
|---|---|---|---|
| As built, without the direct check's catch (m45) | 36 of 50 (72.0 %) | 43 | short by 7 |
| As built, without the `AnswerWrite` line (call 10) *(reasoned, not run)* | 36 of 48 (75.0 %) | 41 | short by 5 |
| As built, the 3 equivalent pairs out | 37 of 47 (78.7 %) | 40 | short by 3 |
| As built, the 4 pairs dead in slice 1's frame out | 37 of 46 (80.4 %) | 40 | short by 3 |
| As built, both out (option B) | 37 of 43 (86.0 %) | 37 | reaches it, by no margin |
| As built, both out, without the direct check | 36 of 43 (83.7 %) | 37 | short by 1 |
| As run, any run, the 3 equivalent pairs out | 41 of 49 (83.7 %) | 42 | short by 1 |
| As run, any run, the record's 4 equivalents out (m26 too) | 41 of 48 (85.4 %) | 41 | reaches it, by no margin |

The last row needs three readings at once: a frame with two rules slice 1 does not write and a resend it never makes; equivalent pairs left out; and m26 counted equivalent, which the reading's test does not allow.

One class rests partly on evidence made after the run. The test for "equivalent", fixed before the run, asks for a reason and for the same distinct states and depth on every judged run. On one run of m63 as built, TLC reported a depth two above the unplanted model's, with the same states; three reruns gave the unplanted depth, so it is the checker's noise *(measured, after the run)*. Read strictly from the record, m63 as built is not equivalent. Then the row "the 3 equivalent pairs out" is 37 of 48 (77.1 %, line 41, short by 4), and the count of option B is 37 of 44 (84.1 %, line 38, short by 1).

**What the owed run found.** It caught 7 mistakes the record did not catch on these runs, each through something it added (the record caught m11 only on a resend run, `rs-loss`) *(checked: results/mutants.md)*:
- m27: a call stalls behind another writer's call (`NoStuck`, on a new world);
- m43, m44 and m46: a write is told `door` (refused before the log) though it was written (the new property `DoorTrue`);
- m66: a retried call is told `ok` from the run of its old number (the new property `OkOwnNumber`);
- m11: a write's copy is refused `gap` for ever, so it never gets an answer (through the `AnswerWrite` fix);
- m45: a refusal is answered before the log it was judged on has committed (`DoorRests`, a direct check).

**What it did not do.** V5-44 item 3 also asked for a world for each miss marked dead, and the four model gaps closed. m04 and m32 got no world. Gap 2 is still open. The two gaps found on `kbg-c0` were not run, since only `kag-c0` was judged (calls 3 to 5). The reading fixed this before the run and listed it for you.

### Each miss

As built, 13 pairs are missed, in four classes fixed before the run. Each has a row in [misses.txt](../../models/call-stream/misses.txt), after the line "# The owed run", with the counts behind it.

| Miss | Class | Why, in short |
|---|---|---|
| m13 | equivalent | A call answers once its record is appended, not committed. A line above already asks every record of the run to be committed. |
| m14 | equivalent | The same, for its record in the other group. The same line covers every group. |
| m63 | equivalent | The refusal while a call runs also takes a copy at the mark. Such a copy is a repeat of an ask taken while the run was live, so it went to another partition, and the refusal never fires on it. Its class is kept on this reason and on reruns made after the run (see below the figures). |
| m26 | acts, no harm seen | An older copy of a write may be answered. A copy names its number before when it is sent, so an older copy can be refused `gap` while its newest copy would be taken. That costs one more send. It changes the states on 6 judged runs, and nothing fails. |
| m54 | acts, no harm seen | The leader's live runs keep a run of an earlier term. A later ask to its partition only waits longer, until that run's handler ends. |
| m69 | acts, no harm seen | A write is told `ok` from its committed entry while its latest copy is still on its way. The `ok` is true. No property reads which copy an answer answers. |
| m70 | acts, no harm seen | The same, after its latest copy was refused `gap`. |
| m30 | dead in slice 1's frame | A kept answer is given before the run's records commit. Only a second copy of a call gets a kept answer, and under rechain none reaches a leader. |
| m60 | dead in slice 1's frame | A call's answer is kept across a leader change. It too needs a second copy of the call. |
| m61 | dead in slice 1's frame | The kept answer is dropped, so a repeat is answered from its record. It needs a second copy. |
| m62 | dead in slice 1's frame | A repeat of a call is answered `ok`, as a write's is. It needs a repeat of a call. |
| m04 | dead on these worlds | A run's ask to the other group goes in its caller's stream. The harm needs the caller's own asks to reach that group. This model sends them only to the first group, and keeps numbers by stream, not by group. |
| m32 | dead on these worlds | A repeat with no record is answered `ok`. The model keeps every record, since it has no floors. |

As run, the 4 pairs dead in slice 1's frame are each caught on the resend run `rs-crash`, m61 by the new property `NoLostOk`. So are m34 and m54. Three more pairs, m38, m39 and m42, miss as run: the table covers for them. As built, `OkTrue` (every `ok` is true) catches each on `dup`.

### What the page's scope allows

As built, no property and no judged run can catch 7 of the 13 misses: the 3 equivalent pairs and the 4 dead in slice 1's frame. Two more, m04 and m32, need the model to grow past the page's scope ("What is modelled", "What is not modelled"). So even if new properties caught all 4 that act with no harm seen, the most is 41 of 50 (82.0 %), short of 43 *(reasoned from misses.txt's classes)*. With both growths the most is 43 of 50, exactly the line. Then all six must be caught, and every new pair the growth adds, or nearly every one.

### What changed since card 0008

Card 0008 showed at most 92 of 107 (86.0 %), and you chose with that figure in view. It counted catches on any run, over `ka-c1` and `kbg-c0`, with every model gap closed and a world for every dead miss. It did not hold:
- two of those worlds, m04's and m32's, need the model to grow past its scope;
- closing gap 2 (an answer as a message from the leader) moves no `kag-c0` pair *(reasoned)*;
- the judged frame has no resend runs, where 6 pairs are caught;
- four pairs act with no harm any property sees.

Its caveat was close: about 73 % on the runs that do not send a call again. The run gave 67.3 % there as run, and 74.0 % as built.

## 1. What now for the bar and the stream's code

What every answer shares:
- It binds models/call-stream alone. How DEV-03 counts for later models comes as its own card (call 15).
- The stream's code still merges only once its own gates pass at D4: the leader-path record with the kernel, and at least 28 of the kernel's 32 switchable rules caught when switched off (DESIGN 4.2).
- Whatever the figure, it must be the figure of the code that merges (call 1).

### A (recommended): accept 37 of 50 for this model, written down as "DEV-03 not met, accepted"

You restate DEV-03 for models/call-stream alone. The model stands at 37 of 50 (74.0 %) as built, with each miss explained. The stream's code may merge at D4. The record says "DEV-03 not met, accepted", with the 13 misses by class. `stream-numbers.4`, `.6` and `.7` leave "partial model:", and their evidence names the rate and the acceptance, not a plain pass. NOTES 49, the open question on a writer's order behind a call, closes for the stream.

It restates DEV-03, for one model; V5-44 item 3's "not merged"; V5-44's line that `stream-numbers.4`, `.6` and `.7` stay "partial model:" until this run passes; and, for slice 1's end, BUILD 3.2's "a slice is done when its models pass". It reverses V5-44's rejection of card 0008's question 3 C.

The case for it:
- Every miss is explained, in classes fixed before the run, and the run matched its forecast pair for pair. So the reading was not tuned toward a result.
- Within the page's scope the judged frame cannot reach the line (above).
- The owed run caught 7 pairs the record did not catch on these runs: 6 by a harm a user would see, and m45 by a direct check. In the judged frame, 11 of the 13 misses hide no harm the model can show: 7 cannot act there, and the 4 that act give true answers or a longer wait. The other 2, m04 and m32, are harms slice 1's code could meet that this model is too small to show.
- `kag-c0` stands on more than this model. Under real Raft, models/leader-path ran it on 8,000 seeds and 20,000 deep seeds, all green, met all six of its conditions, and caught 35 of 35 plants *(checked: models/leader-path)*. It is seeded, not exhaustive. It ran the record frame: the table of running calls on, and a call's `skipped` read as `unknown` (call 1). The kernel's own switched-off rules are judged at D4 too.
- "Not met, accepted" says the plain thing. It keeps DEV-03's meaning, and its count, for every other model. No recount turns 74 % into a pass.
- It costs hours.

The case against:
- V5-44 rejected this on 2026-12-02, the day before the run: "it restates a MUST bar for one model". What differs now is only that the 86 % in view then did not hold.
- A MUST that gives way when it is missed invites the next miss to ask the same. V5-40 was written after four kill lines were read toward a pass.
- It is uneven with the slot move's members model, owed at 85 % from 62 % since card 0002.
- m04 and m32 stay unchecked by this model. Some cover exists: the leader-path model has 33,868 handler writes to the other group in `calls` *(checked: models/leader-path/results/cover.txt)*, where a kernel with m04's mistake would likely part from the plain model *(reasoned, not run)*; and P5 models floors for writes (`stream-numbers.9`).
- No property reads the four mistakes that act with no harm seen.
- 74.0 % is the merged code's figure only if the code is built as judged (call 1). Otherwise it is 67.3 %.

Cost: hours, for DECISIONS, STATUS, the ledger's evidence and the page. Nothing then waits on this bar.

### B: count only the pairs that can act in slice 1's code, and merge (37 of 43)

You restate how this model's rate is counted. The 3 equivalent pairs (m13, m14, m63) leave the count, and so do the 4 dead in slice 1's frame (m30, m60, m61, m62). That gives 37 of 43 (86.0 %), against a line of 37: reached, by no margin. To match the count, slice 1 builds no table and no answer to a repeat of a call; a repeat of a call is refused by an internal code with a unit test, as DESIGN 2.5 already does for asks the world never sends. The 4 dead pairs stay owed, in the record frame with its resend runs, at the slice that first sends a call again with its old number (once names, `caller-keys.10`, slice 6), if that ever happens.

It restates DEV-03's count, for one model; the reading's "Equivalent mistakes stay in" and its rule that frame-dead pairs are "never equivalent"; and part of V5-44 item 3, moved to a later slice (V5-40 item 5, gate 8).

The case for it:
- It counts what the bar is for: mistakes in code that can act. No model can catch an equivalent mutant, and the usual mutation score leaves them out. The design record leaned that way more than once: E-14b gave "85% of those not equivalent", E-14c 92 % of them, and each moved rows up on DEV-03; E-17b wrote "DEV-03's 85% holds in the sense part 1 used" *(checked: design branch)*.
- The dead lines act only on a resend, and there the record frame catches all four (`rs-crash`).
- It applies the reading's own rule to four more lines. m34 and m64 left the count because their lines carry a rule the built code does not have. Under B, slice 1 builds no answer to a repeat of a call, so the lines of m30, m60, m61 and m62 are not in its code either.
- Slice 1 then holds no line its tests cannot reach, and a thing left out is a named refusal (BUILD 3.2).
- The rule is objective, so it could be fixed for later models before they run.

The case against:
- It is a recount after the result, toward a pass. The reading refused both halves before the run. That is the move V5-40 was written to stop.
- It passes by no margin, and only with the direct check: without m45 it is 36 of 43 (83.7 %).
- It also needs m63 counted equivalent, which on one judged run rests on reruns made after the run. Read strictly from the record, it is 37 of 44 (84.1 %), short by 1.
- DEV-03's own example figures (16 of 18, 19 of 22) counted equivalents in, and so did P5, models/slot-move and this page's record. E-17b also wrote "Counted as DEV-03 counts (equivalents included)", and E-14b that the bar "is met only when the equivalent mutants are left out of the count".
- A refused repeat of a call that did run must not read as "changed nothing". It must read as `unknown`, which is a reading of `skipped` by another name.
- m04 and m32 stay unchecked, as in A. If a later change sent a call again, the four dead lines would act unchecked until their owed run.

Cost: hours, and a change to DESIGN's D1. Nothing in slice 1 waits; the four pairs wait on the once-names model and slice 6.

### C: B's count, and a short owed run for m04 and m32 before the merge

As B, plus one run before D4. The model grows for the two misses that are slice 1 code in situations slice 1 has. For m04: the caller's own asks reach the other group, with a stream's numbers, holes and number before kept by group. For m32: floors, with kept answers dropped below them. A new reading is fixed before the run, with a second reader. It passes if each is caught on a judged run, every run with nothing planted passes, and the new pairs pass by B's count. If both are caught, before counting the pairs the growth adds: 39 of 43 (90.7 %) by B's count, 39 of 50 (78.0 %) by DEV-03 as written *(forecast, not run)*. If it falls short, the card comes back.

It restates what B restates. It also lifts, for this one run, the reading's choice of no world for m04 and m32, and its rule that nothing is added after the run to reach the bar.

The case for it:
- It spends model work where the risk is. m04 and m32 are the only misses whose harm slice 1 could meet but this model cannot show: two groups, and floors (`stream-numbers.12`, `.9`, `.8`, all slice 1) *(reasoned)*.
- It keeps something owed, after you turned down owing nothing.
- It likely costs no calendar time. Stage D starts only once B6 lands, and A4 to B6 are about 4,800 lines by DESIGN's guesses; A3 alone came to 2,176 against a guess of 550 *(checked: DESIGN 6)*. The same holds for D, G and H, if their work runs beside stage B rather than in its place.
- Its test is fixed before it runs.

The case against:
- It carries B's recount, with the same objection, and as DEV-03 is written it is still short.
- The growth is past the page's scope. m04's alone touches about ten lines, six of them marked, so the mistakes on them change too. Floors add states; the biggest world already has 1,044,408, and runs may pass the 900 s limit *(reasoned; the longest run so far took 174 s)*.
- It may fall short again, and then the card comes back a second time.
- Part of what it closes has some cover already (A's case against).

Cost: 1 to 2 days of builder work *(a guess)*, and about 3 hours of runs; the last took 2 h 51 min *(measured)*. D4 waits for it, if stage D is ready first.

### D: keep the bar as written, and make a second owed run

Nothing is restated. You allow a second owed run, with a new reading fixed before it and a second reader. It does C's growth and closes gap 2. If you allow properties chosen after seeing the misses, it also adds one for each mistake that acts with no harm seen: an answer a client accepts answers its latest copy (m26, m69, m70), and a live run that refuses an ask is of this term (m54). Both frames run again. A fall-short brings another card.

It restates nothing in DEV-03 or V5-44. It lifts the reading's rule that nothing is added after the run, for a new run.

The case for it:
- DEV-03 and V5-44 keep every word. A pass would meet the bar as written.
- It finishes V5-44 item 3's list, which the run left open: gap 2, and worlds for m04 and m32.
- The growth adds real coverage: a run's ask to another group, and floors.
- Its direct checks read rules slice 1 already holds: `client-sessions.1` (a client takes only the answer to its latest copy) for m26, m69 and m70, and `writer-judging.5` for m54. The house counts such catches, marked: models/slot-move's `Whole`, and `DoorRests` in this run.

The case against:
- The odds are low. With both growths the most is exactly the line (above). All six of m04, m32, m26, m54, m69 and m70 must be caught, and with k new pairs, at most about 0.15 k + 0.5 of them may be missed *(arithmetic)*.
- Four of the six give no wrong answer in this model, so only direct checks of their guards would catch them. A pass would then rest mostly on checks chosen knowing the misses, each marked, as `DoorRests` is now. Without direct checks the forecast is about 39 of 50.
- Closing gap 2 moves no `kag-c0` pair *(reasoned)*, so it adds nothing to the count.
- A third card is the likely end *(reasoned)*.

Cost: 2 to 6 days of builder work *(guesses)*, and 3 to 4 hours of runs. D4 and slice 1a's end wait for it only if stage D is ready first.

### E: merge now, and owe DEV-03 to a later point you name

The stream's code merges at D4 with no bar from this model now. `stream-numbers.4`, `.6` and `.7` stay "partial model:", and the map shows them as unproven, with the 13 misses as the reason. The 85 % stays owed, to a point you name: slice 1's end, where BUILD 3.2 asks that a slice's models pass; or the slice that first sends a call again with its old number, where the table and the reading of `skipped` would be built and the four dead lines act; and in any case before the first public release.

It restates V5-44 item 3: "before the stream's code is merged" becomes "before" the point you name. So a promise moves to a later point (V5-40 item 5, gate 8). If that point is past slice 1's end, it also restates BUILD 3.2's "a slice is done when its models pass" for slice 1. DEV-03's words stay.

The case for it:
- DEV-03's words stay; only the merge gate moves.
- At the resend slice the bar is judged on code that has the resend, where the record frame catches all four dead lines.
- More than this model guards the code: the leader-path model, and the kernel's own switched-off rules.
- The map shows each rule's true state, so nothing is hidden. It is the shape you took in V5-44.
- Tied to the first release, the debt cannot reach users.
- The house has owed a model's 85 % before: card 0002 owed the slot move's members model, at 62 %, and the slot move went on.
- No figure must match the code now. So slice 1 can keep the table of running calls as DESIGN builds it (call 1), and a second copy of a call waits instead of getting a false `ok`.

The case against:
- It owes a second time a debt the run showed cannot be paid within the page's scope as built.
- At the resend slice, today's nearest figure is 41 of 52, short by 4. It would still need m04's and m32's worlds (43 of 52, short by 2) and direct checks for m26, m69 and m70 (46 of 52, a pass by 1) *(forecast, not run)*.
- Owing twice teaches that "owed" can mean "never". The slot move's members model has been owed since card 0002 (answered 2026-11-27); it waits on the quiet machine.
- The resend may never come; then only the release carries the bar.
- Code merged before its bar weakens later evidence: the model would then judge code the slice already holds.

Cost: hours. The bar waits, to the point you name.

### F: keep the bar, and the stream waits or leaves slice 1

Nothing about the bar is restated. The stream's code does not merge until a model meets 85 % as written. It has three forms:
1. Slice 1a goes on but does not end.
2. Slice 1 ends without the stream but with methods. Then A-10 (one writer's writes to a partition commit in the order made) does not hold behind a call, since a plain write behind a call can commit first (V5-42).
3. Slice 1 ends without the stream or methods. A call is refused by name until the slice that brings the stream (BUILD 3.2), and `stream-numbers.12` to `.16` and `route-forward.3` move with it.

It restates: (1) nothing; (2) A-10, behind a call; (3) slices.json's "one method run in JavaScript" for slice 1, V5-43 item 3's "Slice 1's shared form is the method's whole form", and the slice of six rules. Slice 1's end and the slices' order are yours too (V5-40 item 1, direction).

The case for it:
- (1) and (3) keep every word of DEV-03 and V5-44. No code rests on a model under its bar.
- (3) lets slice 1a end, and moves a date rather than a bar. It buys time for a better model with no new reading of the bar.

The case against:
- (1) waits until a model past the page's scope is built and passes: within the page's scope the judged frame cannot reach the line. No date can be given.
- (2) breaks a promise users read.
- (3) only puts the question off: the card comes back in the later slice unless the model is rebuilt. Clients of a resource with methods change data only by calls (V4-5), so slice 1 would show no method. Moving rules needs room, and slice 4 holds 152 of 152 *(counted: V5-44)*.
- The leader-path model already passed `kag-c0` in full, so holding the code adds no safety the models give.

Cost: (1) time unknown; (3) about a day to replan slices.json and the ledger *(a guess)*, and a budget card if a slice passes its cap.

### G: measure again, with mutants made by script (DEV-10 (d))

A script makes every mutant DEV-10 (d) names from the model's text, on marked and unmarked lines alike: drop each guard, flip each < and ≤, drop each update, swap each pair of updates in one action. They run as built, with a reading fixed before. The hand list stops being the measure.

It restates the reading's choice of the hand list (call 6). DEV-03 is then met or missed in its own words.

The case for it:
- It is DEV-03 to the letter.
- A script makes the set, so no reading can lean toward a pass.
- The design record judged the slot move this way: on E-15's scripted 39 %, it kept DEV-03's mutant clause open *(checked: design branch, EVIDENCE Q-15)*.

The case against:
- It will very likely score lower. On the slot move's text, E-15's script caught 35 of the 90 mutants that changed anything (39 %; 56 % counting those that crashed the model or blew up its states), against 16 of 18 made by hand (89 %), the figure DEV-03 itself names *(checked: design branch, E-15)*.
- In TLA+, swapping two parts of an action changes nothing, so that kind makes equivalent mutants by construction, and they count in *(reasoned)*. The lines that model the network and crashes would be mutated too.
- P5, models/slot-move and models/founding used hand lists, and said so. Using the letter here alone is uneven; using it everywhere reopens bars they met.
- It does not touch why the misses are missed, which is the model's scope.
- It was open before the run, and the reading chose the hand list (call 6).

Cost: about a day for the script and its reading *(a guess)*. Several hundred mutants *(a guess; E-15 made 154)*. A mutant that survives costs 435 to 539 s of runs, summed *(measured: this run's misses)*, so 10 to 30 hours summed *(a guess)*, past the page's 4-hour budget. D4 waits for it only if stage D is ready first.

### H: measure again the design record's way, with the smallest model's mutants

As E-16 and E-17 did. Drop each guard and update alone to find which are rules: DEV-10 (c) says one "counts only if removing it lets the checker find a counterexample". Shrink the model to those rules, make DEV-10 (d)'s mutants of it by script, and set aside the equivalent ones. A reading is fixed before a fresh run.

It restates how DEV-03 is measured here (the hand list, equivalents in). It arguably keeps DEV-03's words, read with all of DEV-10.

The case for it:
- It reads "made as DEV-10 says" with all of DEV-10: (c) says what a rule is, and (d) how a mutant is made.
- It is the method E-16 and E-17 used to judge their models against DEV-03 *(checked: design branch, E-16, E-17b)*.
- A guard whose removal finds no counterexample, such as the two in `AnswerWrite` behind m69 and m70, is then not a rule, so its mutant is not a one-rule mutant.
- A script makes the set.

The case against:
- Read loosely it is circular: every dropped guard that is not caught stops being a rule, so the figure says less.
- The design record also holds E-15's reading of the text as written (39 %). Choosing the friendlier precedent after a fall-short looks like choosing a result.
- It was open before the run, and was not chosen.
- The ablation is a large run, and its result is not known.

Cost: perhaps 100 to 200 guards and updates, each dropped alone over up to 46 runs: 12 to 25 hours summed. About 3 to 5 days in all *(a guess)*. D4 waits for it only if stage D is ready first.

### Why A

- Within the page's scope the judged frame cannot reach the line. A pass needs the model grown, and direct checks for four mistakes that harm no user here. So D, and E's later run, most likely bring this card back.
- B and C pass only by a count the reading refused before the run, read after it. A restates as plainly as it can: "not met, accepted". It leaves DEV-03's count as it is for every other model.
- Every miss is explained. 11 hide no harm the model can show. m04 and m32 are harms slice 1 could meet that this model is too small to show. `kag-c0` also stands on the leader-path model under real Raft, run in the record frame.
- What changed since V5-44 turned this down: the 86 % in view then did not hold, for the reasons above.

Two conditions come with it:
- The merged code is the judged frame (call 1). If it is not, the figure you accept is 67.3 %, and the record says so.
- How DEV-03 counts for later models comes as its own card, before the next model's result (call 15).

The work C buys for m04 and m32 can still be done under A, as coverage reported apart (call 5). If you weigh DEV-03's letter above the method's place in slice 1, F's third form keeps every word, and puts the same question off to a later slice. If you want model work before the merge, C is the most useful, but it reaches a pass only by a recount.

### Set aside

- **A different frame.** No frame passes: as built 37 of 50, as run 35 and 41 of 52. Choosing one after the result changes which figure is true, not the verdict.
- **A different form.** In card 0008's record the forms scored alike on the pick's way (`ka-c1` 58.5 %, `kbg-c0` 53.7 %), and the misses come from the model's scope, not the form.
- **The leader-path model in this model's place.** It is seeded, not exhaustive, and its plants are named rules switched off, not one-line mistakes. It is support, not a substitute.

## The builder's calls you may pull up

The reading listed items 1 to 12 as maybe yours (its section 7). Each is the builder's call by V5-40 item 3 unless you pull it up, except calls 3 to 5. They leave part of V5-44 item 3 undone. That is a promise restated, so your answer settles them; silence does not. C does call 5, and D does calls 4 and 5. Under every other answer, and for call 3 under every answer, they stay as they are.

1. **The frame and its runs: as built, on the 46 judged runs. But the kernel's design builds the other frame.** crates/kernel/DESIGN.md builds the table of running calls (2.5 step 1, D1, and `stream-numbers.8`'s second site in 4.2). The leader-path client, which the kernel is built against, reads a call's `skipped` as `unknown` *(checked: crates/sim/src/lead_client.rs)*. That is the record frame, whose figure on the judged runs is 35 of 52 (67.3 %). The design was committed after the reading was fixed (2026-12-03 01:50, against 2026-12-02 23:05) *(checked: git log)*. **Default: slice 1 builds as judged.** It builds no table, so DESIGN 2.5 step 1 and D1's "a copy of a live call waiting" wait for the slice that sends a call again, and its client reads a call's `skipped` as `ok`. This is logged in STATUS with its cost. The cost: a bug that sends a call twice then gets a false `ok` (m38, m39 and m42 show it on `dup`), where the table would make the copy wait. So the safer build scores lower. In the leader-path model's earlier record, the table never acted on 900 clean seeds of the three options run then *(checked: models/leader-path, D12 and D16)*. A mixed frame, with the table but `skipped` read as `ok`, was never run; m34 and m64 would apply in it. Under E no figure must match the code now, so the table could stay. If you see a promise in this cost, pull it up.
2. **Equivalent pairs count in**, as DEV-03 is written; figures with them out are given beside. B and C take them out for this model.
3. **Only `kag-c0` is judged.** It is the code merged. `ka-c1` and `kbg-c0` keep their old records. So two of the four model gaps V5-44 item 3 asked closed, both on `kbg-c0`, are not run again.
4. **Gap 2 stays open**, though V5-44 item 3 asked the four model gaps closed. The model reads every answer from shared state, not from a message the leader sent. It covers m60 and m65 on `kbg-c0` only, and changes no `kag-c0` pair *(reasoned)*. D would close it.
5. **No world for m04 or m32**, though V5-44 promised worlds for the misses marked dead. Both need the model to grow past the page's scope. C and D are how you ask for them for the bar. Growing the model anyway, for coverage, is a builder's call after your answer, reported apart.
6. **The hand list, not DEV-10 (d)'s scripted set**: the page's 68 mistakes and the 2 of the new line, as P5, models/slot-move and models/founding used. This reads DEV-03's "made as DEV-10 says" other than its words, as those models did. G is how you ask for the letter.
7. **m34 and m64 do not apply as built**, since their lines carry the table. If call 1 keeps the table, both apply.
8. **The rows of the named plants s05 and s10 are widened with `OkTrue`, as built.** As built, only `OkTrue` sees them, and this was known from scratch runs before the reading was fixed. They stay widened.
9. **The vacuity rule, as built.** The checks that a call is ever told `skipped` (`r-skip`, `NotSkipped`) must stay unreached, rather than the model being changed to reach them. So `NoLostOk` cannot fire as built, and one of V5-44's four owed properties adds nothing to the bar there.
10. **The `AnswerWrite` fix**: one line that makes a write's `ok` the answer to its latest copy, as `client-sessions.1` says. It was found after the record and tried before the reading. It brings m11's catch and the pairs m69 and m70; without it, 36 of 48 (75.0 %) *(reasoned, not run)*. By DEV-10 (c), neither of its two guards is a rule here; using that now would be a reading after the result, so it is listed, not applied.
11. **`DoorRests`, a direct check**, chosen after a scratch run showed it sees m45. Its catch counts, marked; without it, 36 of 50 (72.0 %).
12. **A failure with nothing planted** would come to you as a finding against the pick. None was seen.
13. **No second, independent check** (V5-40 item 3, for a grey zone). The result is 6 short, and it matched its forecast pair for pair.
14. **This answer does not bind the slot move's members model**, owed at 85 % from 62 % since card 0002. Most of its misses change nothing its worlds can see, and three need a fuller form of Raft *(checked: models/slot-move)*; it waits for the quiet machine.
15. **How DEV-03 counts for later models**, its own card, before the next model's result (the once-names model, or the slot move's members model): equivalent pairs, frame-dead pairs, the hand list against DEV-10 (d), and the smallest model.
