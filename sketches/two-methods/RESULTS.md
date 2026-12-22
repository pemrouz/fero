# Two ways a method could work: what came out

Read [FRAME.md](FRAME.md) first: it was fixed before any code. **A** is a step, which acts as if it
ran alone on its row or partition. **B** is the plan of V5-43, an awaited handler with ops, guards,
`set(fn)` and a one-partition batch. Three real servers on one 4-core cloud box, so only ratios
count. The rows are in `results/`; `node table.ts results/speed.jsonl` prints the speed table.

## The four bars

| bar | A |
|---|---|
| Safe | holds: 0 broken rules in 75 timed runs, 50 leader kills and 40 authors' methods |
| Fast enough | holds: 0.90 to 3.36 of B on a hot partition (bar 0.5), 0.89 to 1.21 on 1,000 (bar 0.8), p99 0.52 to 0.95 of B's at 500 a second (bar 1.5) |
| Harder to get wrong | **missed**: B's authors had to break at least 1 method in 10 and broke 0 of 40; A's broke 0 of 40 |
| No caller left hanging | holds: every call ended; A gave up on none in the timed, kill and author runs |

By the frame, both go to the owner and no winner is read from the bars.

## The rest of what was measured

- **B's careful code is as safe**: 0 broken rules in its own 75 timed runs and 50 kills. It gave up
  on 13 % of calls on a hot room and 5 % of claims with 500 other writes a second (8 tries).
- **A newcomer's read, decide, write** breaks under B: stock oversold, half-written orders.
- **A's check is needed.** With the line alone and no check (the control), 500 op writes a second to
  the same row lost 344 restocks.
- **A big partition**, 5,000 rows read by each call with 500 other writes a second: A 35 calls a
  second and none given up, once a step holds its partition from its fourth try (without the hold,
  36 of 124 given up); B 15 a second and 38 of 94 given up.
- **The outbox**: 0 charges lost in 1,000 orders over five crash points. With a service that checks
  keys, each charged once. Without, a worker's crash charges some twice (`pay.jsonl`). A charge made
  inside the method is wrong in both: B charges twice; A refuses the wait, but the request has left.
- **Lines an author wrote** for the five apps: 104 in A, 142 in B, on average.

## Asked after the first results (no part of the bars)

- **B's guide without its one paragraph on rules over many rows**: 8 more authors, 0 of 8 broken.
  Each found the shared row alone.
- **The authors' code on a quiet box**, calls a second on one partition with 500 other writes, the
  middle of 8: rooms 7,636 in A and 955 in B; claim 12,219 and 5,157.
- **A writer that does not know the shared row** (`outsider.ts`): in 300 tries aimed at the gap, B's
  method stored a booking over one already there in 267, and A's in none.
- **A resource in one log** (`bank.ts`, the `wide` dial): one step moves money between two rows of a
  group. The sum stayed over 42,000 moves and a leader kill. Steps on different rows are not in one
  line, so a call ran about twice and 0.3 % gave up.

## What was wrong on the way, and run again

- A client's calls shared one stream, so one ran at a time: each call has its own here.
- A's first form made two line calls a call and gave 0.38 of B; steps now go down in rounds.
- Reads asked in one moment now share a line call, in both forms; every timed run is after that.
- A gave up under other writers until rounds shrank after a clash and the hold came in.
- `slow` in B wrote its batch from the root as two writes. It is one now, and `slow` was timed again
  (`results/speed-slow.jsonl`). It is no part of a bar.

## Cost of A past the plan

About 700 lines here: `server/step.ts`, and in the kernel the checks, the rounds, the hold and the
reads at the log end. B's tools are built in any case, since clients write with them. Rules, by a
first count *(reasoned)*: about 9 new (reads at the log end; writes kept back; the check of all it
read; the rerun and its bound; the round; the hold; the line; only its own rows; no outside wait)
and about 5 changed (`methods.10`, `writer-judging.9`, `call-path.1`, `app-judging.2`,
`stream-numbers.12`). Slice 4 is at its cap, so A needs a card for room.

Both forms can share one hand-in: a list of checks, then the writes, all or none. An empty list is
B's batch.

## Not tried

A call sent again after its leader is lost: both answer `unknown`. The laptop. A model of the hold.

## Asked at the review of the decision (2026-12-22)

Some numbers above had no kept row, so they were run again (`dials.sh`, `results/dials.txt`), one dial
changed at a time:

- **No line**: a busy room answered 1,415 to 1,527 calls a second, where the form as built answered
  7,027 to 7,379, at 2.4 runs a call.
- **Committed reads** in place of the log end: 5.3 runs a call, and 4 calls in 10 given up.
- **No check** (the control): 532 restocks lost in one run.
- **A big partition**: as built 0 of 130 calls given up, without the hold 29 of 109, B 44 of 93.

**The outsider test was too easy on A.** Its other booking was always stored before a step read, so a
step's gap was never met: with A's check switched off it broke nothing either. With the other booking
sent at a random time in the 6 ms after the callers, 1,600 rooms (`results/outsider.jsonl`): A 0
broken and 285 clashes caught; A with its check off 198; B 628.
