# Question 10. How DEV-03's 85 % is counted for the models built from now on

**Answered 2026-12-06: question 1 A, with B's figure shown beside every result and never used to pass; question 2 E2** (V5-46 in [DECISIONS](../../docs/DECISIONS.md)). The owner did not pick among the options: they left the choice to the builder's judgement, and the builder took the pick this card gives. The card below is kept as it was asked.

1. DEV-03 asks each model to catch 85 % of its one-rule mistakes, "made as DEV-10 says". The house has counted that one way, and the design record two others. Which count binds the models built from now on?
2. Beside it: may each new bar carry a fallback, written before its run, so that a miss does not always become a card?

When it is due, and what waits:
- Card 0009 promised this card (its call 15) before the next model's result. The next results are four slice 1 models being built now: the window mark of the row store, the sessions majority, the client model, and E-61's marks.
- Each of their readings fixes two figures before its run, and neither is picked after it: A's count below, judged until you answer, and B's count beside it.
- Your answer binds the readings fixed after it. A result already in keeps A's verdict. C or D would each need a fresh run, with its own reading.
- If it waits, nothing stops. The next models are judged by A, as every model so far was, and a miss comes as a card.

Silence is never a yes.

## Background

Some words first:
- A **one-line mistake** is one line of a model changed on purpose. A **pair** is one mistake in one **frame** (the rules as a slice builds them). A pair is **caught** when a property fails on a run where that property holds with nothing planted.
- A **world** is one small situation the checker (TLC) explores in every order.
- An **equivalent** mistake changes nothing any world can reach, so no property can catch it.
- The **pass line** is 85 % of the pairs, rounded up.

What binds *(checked: design branch, REQUIREMENTS)*:
- DEV-03 asks for a model that "catches ≥ 85% of one-rule mutants made as DEV-10 says". It names the spikes' 16 of 18 and 19 of 22.
- DEV-10 (c): a rule is one guard or one update, and it counts only if dropping it lets the checker find a counterexample. DEV-10 (d): mutants are made by script from the model text, never picked by hand: drop each guard, flip each < and ≤, drop each update, swap each pair of updates in one action.

How it has been counted *(checked: each page)*:
- **The house** (probe P5, models/slot-move, models/founding, models/call-stream): a hand list of one-line mistakes of DEV-10 (d)'s kinds on every marked rule line, with equivalent ones counted in. Card 0009's call 6 says this reads DEV-03 other than its words. Only call-stream's owed run fixed its pass line and a test for "equivalent" before it ran. The slot move counted three stops as catches (u17, n18, n19); call-stream did not.
- **The design record.** E-15 made the slot move's mutants by script: 35 of 154 caught, 39 % of the 90 that change anything. A hand list on the same model caught 16 of 18, DEV-03's own first figure. E-14c, E-16 and E-17 set equivalent mutants aside. E-16 and E-17 first shrank each model to its needed rules (DEV-10 (c)), and found the equivalent mutants by comparing state sets. E-17's models caught every mutant that was not equivalent, and 73 % to 78 % with equivalents in. Each of its equivalent mutants swaps two updates, which in TLA+ never matters.

So the words pull two ways. Mutants made by script include swaps no model can catch. Counted all in, a model that catches every mistake it can see stays under 85 %. The house got round that with hand lists. The design record got round it by setting equivalents aside.

## The options

What every answer shares:
- Past bars are not reopened. Card 0009 decides the stream's bar. The slot move's members model, owed since card 0002, keeps its count.
- Each count is fixed in a reading before the run. A stop, a parse error or a timeout is not a catch. A rule may get stricter after a run, never looser.
- Each miss is classed as call-stream's misses.txt classes them, and a figure under the line is reported plainly.

### A: DEV-03 as the house has read it (the status quo)

The hand list, equivalent pairs in, and a pass line at 85 % of all pairs, rounded up. It restates "made as DEV-10 says" as a hand list for every later model, as call 6 did for one.

The case for it:
- No count changes in the week a model fell short. Every past figure keeps its meaning.
- A line no world reaches counts as a miss. So small worlds cost the model, as they should.

The case against:
- The modeller picks the list, against DEV-10 (d)'s words.
- A model with spare lines falls short for lines no property could see. As built, no judged run could catch 7 of the stream's 13 misses (card 0009). So more misses become cards.

Cost: hours a model, as now.

### B: the same list, with equivalent pairs set aside by a mechanical test only

A pair leaves the count only if, on every world of the judged frame, the planted model reaches the same states by the same steps as the unplanted one. The checker writes out both state graphs with their step names, and a script compares them. No judgment. A's all-in figure is given beside. It restates DEV-03's count, and the house's rule that equivalent pairs stay in.

The case for it:
- No property can catch a mistake that changes nothing. Mutation testing usually leaves those out, and the design record did.
- A script decides, so no reading can lean on it.

The case against:
- It is the loosest of the four. The modeller still picks the list, and what the model cannot see leaves the count.
- No such test can tell a line that can never act from a line these worlds are too small to reach. Both leave. So smaller worlds give a higher figure.
- On the stream as built, 9 misses had the unplanted model's state counts on all 46 judged runs *(counted: misses.txt)*: the 3 equivalent; the 4 that act only when a call is sent again, which slice 1 never does; and m04 and m32, harms slice 1 could meet that the model is too small to show. Only those could leave: at most 37 of 41. Most likely 37 of 42 (88.1 %, line 36), a pass *(reasoned: m04 puts an ask in another stream, so its states differ though their number does not)*. So B is, in effect, the count under which the stream would have passed. Taken this week, it reads as a recount.

Cost: one more run of each judged world for each miss, with its graph written out. An hour or two of runs a model, and large files for the biggest worlds *(a guess)*.

### C: DEV-10 (d) to the letter

A script makes every mutant DEV-10 (d) names, from the whole model text. Equivalent ones count in, as DEV-03 is written. It restates nothing, and the hand list goes.

The case for it:
- It is DEV-03's own words, and no one picks the set.

The case against:
- It will very likely fail sound models. In E-15 a script's mutants were caught at 39 % of those that changed anything, on a model whose hand list caught 16 of 18.
- In TLA+ a swap changes nothing, so swaps are equivalent by design, and they count in. Lines for the network and crashes are not rules, and they are mutated too.
- A pass after that would need a recount.

Cost: about a day for the script, several hundred mutants a model, and 10 to 30 hours of runs summed a model *(guesses, from card 0009's G)*.

### D: the design record's way (E-16, E-17)

Drop each guard and update alone to find which are rules (DEV-10 (c)). Shrink the model to those rules. Make DEV-10 (d)'s mutants of it by script, and set the equivalent ones aside by comparing state sets. It restates how DEV-03 is measured. Read with all of DEV-10, it arguably keeps DEV-03's words.

The case for it:
- No one picks the set, and the design record judged its models this way. E-17's models caught every mutant that was not equivalent, and E-16's `self` caught 16 of 17.
- The drop step also shows which marked lines are rules, which the ledger wants.

The case against:
- Read loosely it is circular: a guard whose drop no property sees is not a rule, so it is never mutated.
- It does not always pass: E-16's `cent-co` caught 12 of 21, with 9 undecided at the state limit.
- No house model has run it, and the tools are new for TLA+ (E-17 used its own explorer).

Cost: the most of the four. 100 to 200 drops, each over every judged run: 12 to 25 hours summed, and 3 to 5 days a model *(guesses, from card 0009's H)*.

### Beside any of them: a fallback written before the run

V5-40 item 3 says a tripped line takes the fallback written beside it, and only a line with none reaches you.
- **E1, no fallback.** Every miss is a card, as card 0008's question 3 and card 0009 were.
- **E2, more work only.** Before the run, the reading names what follows a miss: bounds or worlds held back for their cost. The same list is then counted again the same way, and a second miss is a card. It lowers nothing, so it is the builder's under V5-40 item 3. With it, card 0008's question 3 would most likely have been a logged line, and card 0009 would still have come *(reasoned)*.
- **E3, an acceptance you approve once.** If A's figure misses but B's reaches the line, the result reads "DEV-03 not met as counted, accepted". It is logged with both figures and each miss classed, and no card comes. It restates DEV-03 ahead of time, so it is yours, and it carries B's faults. Under it the stream would most likely have needed no card 0009 *(reasoned)*.

## What each count gives the past models

The pass lines of the first five rows are 85 % rounded up, worked out now *(arithmetic)*; those pages fixed none. The older records keep no state graph, so B's figures there are reasoned from each page's own reasons.

| Model | A, as recorded *(counted)* | B |
|---|---|---|
| P5 | 27 of 28 (96 %), line 24 | The same. Its one miss, m18, sends a write early and is refused, so it acts *(reasoned)* |
| Slot move, first model | 42 of 46 (91 %), line 40 | The same or a little higher *(reasoned)* |
| Slot move, second model | 48 of 56 (85.7 %), line 48. Without its catch by a stop, 47: short by 1 | The same or higher: some misses the page calls spare (u18, u47, u50) may leave *(reasoned)* |
| Slot move, members model | 18 of 29 (62 %), line 25. Without its two stops, 16 | At best 18 of 27 (66.7 %), still short: 9 of its 11 misses act *(reasoned)* |
| Founding | 79 of 87 (90.8 %), line 74 | The same. Each of its 8 misses acts: a trip more, time lost, or a field no property reads *(reasoned)* |
| The stream, as built | 37 of 50 (74.0 %), line 43 | At most 37 of 41; most likely 37 of 42, line 36 *(above)* |

C and D were run on no house model. C would very likely give less (E-15). What D would give is not known.

## The builder's pick: A, with B beside it, and E2

Keep A as the count that binds, written down once as the standing reading. Give B's figure beside every result, both fixed in the reading before the run. Let each reading write an E2 fallback. Leave E3, C and D for now.

Why:
- A changes no count in the week a model fell short. B is, in effect, the count the stream would have passed under. Whatever its merits, taken now it reads as a recount, and it rewards small worlds.
- C and D read DEV-10 closer to its words. But C would very likely fail models that catch every mistake they can see (E-15), and D is untried here and costs days a model.
- B beside A shows, with no judgment, how much of a miss no property could ever see. With each miss classed, a card on a miss can be answered in a line, as card 0009's can.
- E2 spends model work before it spends your time, and it lowers nothing.

What it costs, said plainly:
- A still reads "made as DEV-10 says" other than its words, and the modeller still picks the list.
- A sound model with spare lines may still fall short, and that miss is still a card.
- By the rule on stops, the slot move's second model is one short of its line. This card does not reopen it.

If you want fewer cards and accept B's faults, take E3 with A. If you want DEV-03's words, take D over C, with A beside it and a fresh run for each model.
