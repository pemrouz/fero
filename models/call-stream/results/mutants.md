# Planted mistakes

Made by `mutate.py` from `mutants.txt`. A mistake is caught by a property of its row, on a run where that property holds on the unplanted model for that candidate (README, "Planted mistakes"). "Holds unplanted" is read from `runs.txt`, or found again and kept in `base.json`. Each cell names the first catch; runs stop there.

## Stage 3 at a glance

The first catch of each named plant and need probe per candidate: the property and the run. "-" means it does not apply; "n/a" that it does not apply by a reading taken after the run (below). A catch on a resend run is outside the pick's way after `unknown`.

| id | kind | ka-c0 | ka-c1 | kag-c0 | kah-c0 | kbg-c0 | kbh-c0 | kbg-c1 | kbh-c1 |
|---|---|---|---|---|---|---|---|---|---|
| s01 | plant | NoStuck, nest | NoStuck, pipe | NoStuck, pipe | NoStuck, pipe | NoStuck, pipe | NoStuck, pipe | NoStuck, pipe | NoStuck, pipe |
| s02 | plant | NoFalseSkip, loss | NoFalseSkip, loss | NoFalseSkip, loss | NoFalseSkip, loss | NoFalseSkip, loss | NoFalseSkip, loss | NoFalseSkip, loss | NoFalseSkip, loss |
| s03 | plant | InOrder, core | InOrder, core | InOrder, core | InOrder, core | InOrder, core | InOrder, core | InOrder, core | InOrder, core |
| s04 | plant | OkTrue, core | OkTrue, core | OkTrue, core | OkTrue, core | OkTrue, rs-crash | OkTrue, rs-crash | OkTrue, rs-crash | OkTrue, rs-crash |
| s05 | plant | CanFinish, retry-live | CanFinish, retry-live | CanFinish, retry-live | CanFinish, retry-live | OneRunPerNumber, retry | OneRunPerNumber, retry | OneRunPerNumber, retry | OneRunPerNumber, retry |
| s06 | need | not caught | not caught | not caught | not caught | not caught | not caught | not caught | not caught |
| s07 | plant | OneRun, rs-crash | O1Def, loss | O1Def, loss | O1Def, loss | O1Def, loss | O1Def, loss | O1Def, loss | O1Def, loss |
| s08 | plant | - | O1Def, core | - | - | - | - | n/a | n/a |
| s09 | plant | - | NoStuck, nest-cross | NoStuck, nest-pipe | NoStuck, nest-pipe | - | - | NoStuck, nest | NoStuck, nest |
| s10 | plant | NoFalseSkip, rs-crash | NoFalseSkip, rs-crash | NoFalseSkip, rs-crash | NoFalseSkip, rs-crash | NoFalseSkip, rs-crash | NoFalseSkip, rs-crash | NoFalseSkip, rs-crash | NoFalseSkip, rs-crash |
| s11 | need | - | - | - | - | not caught | not caught | not caught | not caught |
| s12 | plant | - | - | - | NoStuck, pipe | - | NoStuck, pipe | - | NoStuck, part |
| s13 | plant | - | NoStuck, nest | NoStuck, nest | NoStuck, nest | NoStuck, nest | NoStuck, nest | NoStuck, nest | NoStuck, nest |
| s14 | plant | Once, pipe | Once, pipe | Once, pipe | Once, pipe | Once, pipe | Once, pipe | Once, pipe | Once, pipe |
| s15 | plant | OkTrue, core | OkTrue, core | OkTrue, core | OkTrue, core | OkTrue, core | OkTrue, core | OkTrue, core | OkTrue, core |
| s17 | need | not caught | not caught | not caught | not caught | OneRun, dup | OneRun, dup | OneRun, dup | OneRun, dup |
| s17s06 | need | NoFalseSkip, dup | NoFalseSkip, dup | NoFalseSkip, dup | NoFalseSkip, dup | OneRun, dup | OneRun, dup | OneRun, dup | OneRun, dup |
| s17s18 | need | OkTrue, dup | OkTrue, dup | OkTrue, dup | OkTrue, dup | OneRun, dup | OneRun, dup | OneRun, dup | OneRun, dup |
| s18 | need | not caught | not caught | not caught | not caught | not caught | not caught | not caught | not caught |
| s19 | plant | - | - | O1Def, core | - | - | - | - | - |
| s20 | plant | - | - | - | O1Def, core | - | - | - | - |

## Named stream plants (stage 3): 90 of 90 caught (2 more n/a)

Each must be caught for every surviving candidate it applies to. One not caught means the model is too weak (the reading).

| id | candidate | rule | the mistake | its row | caught by | runs |
|---|---|---|---|---|---|---|
| s01 | ka-c0 | `new:number.rechain` | no rechain: after unknown the call's number is not a hole, so the next ask names it | NoStuck CanFinish | NoStuck on nest (167 distinct states, trace of 8 states) | 2, 2 s |
| s01 | ka-c1 | `new:number.rechain` | no rechain: after unknown the call's number is not a hole, so the next ask names it | NoStuck CanFinish | NoStuck on pipe (116 distinct states, trace of 9 states) | 3, 3 s |
| s01 | kag-c0 | `new:number.rechain` | no rechain: after unknown the call's number is not a hole, so the next ask names it | NoStuck CanFinish | NoStuck on pipe (344 distinct states, trace of 9 states) | 3, 3 s |
| s01 | kah-c0 | `new:number.rechain` | no rechain: after unknown the call's number is not a hole, so the next ask names it | NoStuck CanFinish | NoStuck on pipe (343 distinct states, trace of 9 states) | 3, 3 s |
| s01 | kbg-c0 | `new:number.rechain` | no rechain: after unknown the call's number is not a hole, so the next ask names it | NoStuck CanFinish | NoStuck on pipe (237 distinct states, trace of 9 states) | 3, 3 s |
| s01 | kbg-c1 | `new:number.rechain` | no rechain: after unknown the call's number is not a hole, so the next ask names it | NoStuck CanFinish | NoStuck on pipe (73 distinct states, trace of 9 states) | 3, 3 s |
| s01 | kbh-c0 | `new:number.rechain` | no rechain: after unknown the call's number is not a hole, so the next ask names it | NoStuck CanFinish | NoStuck on pipe (230 distinct states, trace of 9 states) | 3, 3 s |
| s01 | kbh-c1 | `new:number.rechain` | no rechain: after unknown the call's number is not a hole, so the next ask names it | NoStuck CanFinish | NoStuck on pipe (71 distinct states, trace of 9 states) | 3, 3 s |
| s02 | ka-c0 | `new:number.rechain` | rechain names one number too far back: the number before the call becomes a hole too | NoFalseSkip InOrder | NoFalseSkip on loss (429 distinct states, trace of 8 states) | 7, 12 s |
| s02 | ka-c1 | `new:number.rechain` | rechain names one number too far back: the number before the call becomes a hole too | NoFalseSkip InOrder | NoFalseSkip on loss (372 distinct states, trace of 7 states) | 7, 8 s |
| s02 | kag-c0 | `new:number.rechain` | rechain names one number too far back: the number before the call becomes a hole too | NoFalseSkip InOrder | NoFalseSkip on loss (429 distinct states, trace of 7 states) | 7, 8 s |
| s02 | kah-c0 | `new:number.rechain` | rechain names one number too far back: the number before the call becomes a hole too | NoFalseSkip InOrder | NoFalseSkip on loss (484 distinct states, trace of 7 states) | 7, 7 s |
| s02 | kbg-c0 | `new:number.rechain` | rechain names one number too far back: the number before the call becomes a hole too | NoFalseSkip InOrder | NoFalseSkip on loss (351 distinct states, trace of 7 states) | 7, 7 s |
| s02 | kbg-c1 | `new:number.rechain` | rechain names one number too far back: the number before the call becomes a hole too | NoFalseSkip InOrder | NoFalseSkip on loss (308 distinct states, trace of 7 states) | 7, 7 s |
| s02 | kbh-c0 | `new:number.rechain` | rechain names one number too far back: the number before the call becomes a hole too | NoFalseSkip InOrder | NoFalseSkip on loss (345 distinct states, trace of 7 states) | 7, 7 s |
| s02 | kbh-c1 | `new:number.rechain` | rechain names one number too far back: the number before the call becomes a hole too | NoFalseSkip InOrder | NoFalseSkip on loss (269 distinct states, trace of 7 states) | 7, 7 s |
| s03 | ka-c0 | `new:call.take` | the number kept only in memory: the mark moves with no take record (K-a forms) or no end record (K-b forms, new:call.end on the same line) | InOrder OneRun NoFalseSkip | InOrder on core (31 distinct states, trace of 6 states) | 1, 1 s |
| s03 | ka-c1 | `new:call.take` | the number kept only in memory: the mark moves with no take record (K-a forms) or no end record (K-b forms, new:call.end on the same line) | InOrder OneRun NoFalseSkip | InOrder on core (15 distinct states, trace of 12 states) | 1, 1 s |
| s03 | kag-c0 | `new:call.take` | the number kept only in memory: the mark moves with no take record (K-a forms) or no end record (K-b forms, new:call.end on the same line) | InOrder OneRun NoFalseSkip | InOrder on core (60 distinct states, trace of 12 states) | 1, 1 s |
| s03 | kah-c0 | `new:call.take` | the number kept only in memory: the mark moves with no take record (K-a forms) or no end record (K-b forms, new:call.end on the same line) | InOrder OneRun NoFalseSkip | InOrder on core (69 distinct states, trace of 11 states) | 1, 1 s |
| s03 | kbg-c0 | `new:call.take` | the number kept only in memory: the mark moves with no take record (K-a forms) or no end record (K-b forms, new:call.end on the same line) | InOrder OneRun NoFalseSkip | InOrder on core (60 distinct states, trace of 11 states) | 1, 1 s |
| s03 | kbg-c1 | `new:call.take` | the number kept only in memory: the mark moves with no take record (K-a forms) or no end record (K-b forms, new:call.end on the same line) | InOrder OneRun NoFalseSkip | InOrder on core (15 distinct states, trace of 12 states) | 1, 1 s |
| s03 | kbh-c0 | `new:call.take` | the number kept only in memory: the mark moves with no take record (K-a forms) or no end record (K-b forms, new:call.end on the same line) | InOrder OneRun NoFalseSkip | InOrder on core (67 distinct states, trace of 11 states) | 1, 1 s |
| s03 | kbh-c1 | `new:call.take` | the number kept only in memory: the mark moves with no take record (K-a forms) or no end record (K-b forms, new:call.end on the same line) | InOrder OneRun NoFalseSkip | InOrder on core (15 distinct states, trace of 12 states) | 1, 1 s |
| s04 | ka-c0 | `new:hand.stream` | a hand-in carries the call's stream and number and is judged by the take rule: a repeat, dropped | OkTrue | OkTrue on core (47 distinct states, trace of 8 states) | 1, 1 s |
| s04 | ka-c1 | `new:hand.stream` | a hand-in carries the call's stream and number and is judged by the take rule: a repeat, dropped | OkTrue | OkTrue on core (11 distinct states, trace of 8 states) | 1, 1 s |
| s04 | kag-c0 | `new:hand.stream` | a hand-in carries the call's stream and number and is judged by the take rule: a repeat, dropped | OkTrue | OkTrue on core (44 distinct states, trace of 9 states) | 1, 1 s |
| s04 | kah-c0 | `new:hand.stream` | a hand-in carries the call's stream and number and is judged by the take rule: a repeat, dropped | OkTrue | OkTrue on core (47 distinct states, trace of 8 states) | 1, 1 s |
| s04 | kbg-c0 | `new:hand.stream` | a hand-in carries the call's stream and number and is judged by the take rule: a repeat, dropped | OkTrue | OkTrue on rs-crash (2199 distinct states, trace of 9 states) | 14, 18 s |
| s04 | kbg-c1 | `new:hand.stream` | a hand-in carries the call's stream and number and is judged by the take rule: a repeat, dropped | OkTrue | OkTrue on rs-crash (341 distinct states, trace of 9 states) | 14, 16 s |
| s04 | kbh-c0 | `new:hand.stream` | a hand-in carries the call's stream and number and is judged by the take rule: a repeat, dropped | OkTrue | OkTrue on rs-crash (2008 distinct states, trace of 9 states) | 14, 18 s |
| s04 | kbh-c1 | `new:hand.stream` | a hand-in carries the call's stream and number and is judged by the take rule: a repeat, dropped | OkTrue | OkTrue on rs-crash (330 distinct states, trace of 9 states) | 14, 15 s |
| s05 | ka-c0 | `new:retry.number` | a retry reuses the call's number: its first send takes the call's old number, which is not made a hole | CanFinish OneRunPerNumber | CanFinish on retry-live (5432 of 9942 judged states cannot finish) | 2, 7 s |
| s05 | ka-c1 | `new:retry.number` | a retry reuses the call's number: its first send takes the call's old number, which is not made a hole | CanFinish OneRunPerNumber | CanFinish on retry-live (705 of 3179 judged states cannot finish) | 2, 6 s |
| s05 | kag-c0 | `new:retry.number` | a retry reuses the call's number: its first send takes the call's old number, which is not made a hole | CanFinish OneRunPerNumber | CanFinish on retry-live (2258 of 4975 judged states cannot finish) | 2, 5 s |
| s05 | kah-c0 | `new:retry.number` | a retry reuses the call's number: its first send takes the call's old number, which is not made a hole | CanFinish OneRunPerNumber | CanFinish on retry-live (2210 of 5277 judged states cannot finish) | 2, 5 s |
| s05 | kbg-c0 | `new:retry.number` | a retry reuses the call's number: its first send takes the call's old number, which is not made a hole | CanFinish OneRunPerNumber | OneRunPerNumber on retry (4048 distinct states, trace of 12 states) | 1, 2 s |
| s05 | kbg-c1 | `new:retry.number` | a retry reuses the call's number: its first send takes the call's old number, which is not made a hole | CanFinish OneRunPerNumber | OneRunPerNumber on retry (2922 distinct states, trace of 12 states) | 1, 2 s |
| s05 | kbh-c0 | `new:retry.number` | a retry reuses the call's number: its first send takes the call's old number, which is not made a hole | CanFinish OneRunPerNumber | OneRunPerNumber on retry (4550 distinct states, trace of 12 states) | 1, 2 s |
| s05 | kbh-c1 | `new:retry.number` | a retry reuses the call's number: its first send takes the call's old number, which is not made a hole | CanFinish OneRunPerNumber | OneRunPerNumber on retry (2966 distinct states, trace of 12 states) | 1, 2 s |
| s07 | ka-c0 | `new:hand.late` | a stale run's hand-ins are judged by a later leader | OneRun O1Def | OneRun on rs-crash (10142 distinct states, trace of 10 states) | 17, 81 s |
| s07 | ka-c1 | `new:hand.late` | a stale run's hand-ins are judged by a later leader | OneRun O1Def | O1Def on loss (2839 distinct states, trace of 12 states) | 13, 16 s |
| s07 | kag-c0 | `new:hand.late` | a stale run's hand-ins are judged by a later leader | OneRun O1Def | O1Def on loss (6114 distinct states, trace of 12 states) | 13, 18 s |
| s07 | kah-c0 | `new:hand.late` | a stale run's hand-ins are judged by a later leader | OneRun O1Def | O1Def on loss (6538 distinct states, trace of 12 states) | 13, 17 s |
| s07 | kbg-c0 | `new:hand.late` | a stale run's hand-ins are judged by a later leader | OneRun O1Def | O1Def on loss (5446 distinct states, trace of 12 states) | 13, 16 s |
| s07 | kbg-c1 | `new:hand.late` | a stale run's hand-ins are judged by a later leader | OneRun O1Def | O1Def on loss (2869 distinct states, trace of 12 states) | 13, 13 s |
| s07 | kbh-c0 | `new:hand.late` | a stale run's hand-ins are judged by a later leader | OneRun O1Def | O1Def on loss (5030 distinct states, trace of 12 states) | 13, 14 s |
| s07 | kbh-c1 | `new:hand.late` | a stale run's hand-ins are judged by a later leader | OneRun O1Def | O1Def on loss (2417 distinct states, trace of 12 states) | 13, 13 s |
| s08 | ka-c1 | `new:client.wait` | no client wait | O1Def | O1Def on core (117 distinct states, trace of 13 states) | 1, 1 s |
| s09 | ka-c1 | `new:run.stream` | the first form: a run's asks go in the session's stream and pass a wait or hold only if made inside the waiting call's own handler | NoStuck NestDone | NoStuck on nest-cross (578 distinct states, trace of 9 states) | 3, 4 s |
| s09 | kag-c0 | `new:run.stream` | the first form: a run's asks go in the session's stream and pass a wait or hold only if made inside the waiting call's own handler | NoStuck NestDone | NoStuck on nest-pipe (998 distinct states, trace of 11 states) | 2, 2 s |
| s09 | kah-c0 | `new:run.stream` | the first form: a run's asks go in the session's stream and pass a wait or hold only if made inside the waiting call's own handler | NoStuck NestDone | NoStuck on nest-pipe (1043 distinct states, trace of 11 states) | 2, 2 s |
| s09 | kbg-c1 | `new:run.stream` | the first form: a run's asks go in the session's stream and pass a wait or hold only if made inside the waiting call's own handler | NoStuck NestDone | NoStuck on nest (17 distinct states, trace of 7 states) | 1, 1 s |
| s09 | kbh-c1 | `new:run.stream` | the first form: a run's asks go in the session's stream and pass a wait or hold only if made inside the waiting call's own handler | NoStuck NestDone | NoStuck on nest (20 distinct states, trace of 6 states) | 1, 1 s |
| s10 | ka-c0 | `stream-numbers.8` | a repeat answered from an entry that has not committed | NoFalseSkip | NoFalseSkip on rs-crash (616 distinct states, trace of 7 states) | 14, 41 s |
| s10 | ka-c1 | `stream-numbers.8` | a repeat answered from an entry that has not committed | NoFalseSkip | NoFalseSkip on rs-crash (224 distinct states, trace of 7 states) | 14, 38 s |
| s10 | kag-c0 | `stream-numbers.8` | a repeat answered from an entry that has not committed | NoFalseSkip | NoFalseSkip on rs-crash (606 distinct states, trace of 7 states) | 14, 34 s |
| s10 | kah-c0 | `stream-numbers.8` | a repeat answered from an entry that has not committed | NoFalseSkip | NoFalseSkip on rs-crash (762 distinct states, trace of 8 states) | 14, 33 s |
| s10 | kbg-c0 | `stream-numbers.8` | a repeat answered from an entry that has not committed | NoFalseSkip | NoFalseSkip on rs-crash (4560 distinct states, trace of 10 states) | 14, 21 s |
| s10 | kbg-c1 | `stream-numbers.8` | a repeat answered from an entry that has not committed | NoFalseSkip | NoFalseSkip on rs-crash (791 distinct states, trace of 10 states) | 14, 18 s |
| s10 | kbh-c0 | `stream-numbers.8` | a repeat answered from an entry that has not committed | NoFalseSkip | NoFalseSkip on rs-crash (5778 distinct states, trace of 11 states) | 14, 21 s |
| s10 | kbh-c1 | `stream-numbers.8` | a repeat answered from an entry that has not committed | NoFalseSkip | NoFalseSkip on rs-crash (811 distinct states, trace of 10 states) | 14, 18 s |
| s12 | kah-c0 | `new:hold.drop` | held asks kept across a lost leadership: they wait on a stale run, which no live run's end releases | NoStuck | NoStuck on pipe (293 distinct states, trace of 9 states) | 3, 3 s |
| s12 | kbh-c0 | `new:hold.drop` | held asks kept across a lost leadership: they wait on a stale run, which no live run's end releases | NoStuck | NoStuck on pipe (231 distinct states, trace of 9 states) | 3, 3 s |
| s12 | kbh-c1 | `new:hold.drop` | held asks kept across a lost leadership: they wait on a stale run, which no live run's end releases | NoStuck | NoStuck on part (2319 distinct states, trace of 10 states) | 8, 9 s |
| s13 | ka-c1 | `new:run.stream` | no run stream and no exemption: a run's asks go in the session's stream | NoStuck NestDone | NoStuck on nest (19 distinct states, trace of 5 states) | 1, 1 s |
| s13 | kag-c0 | `new:run.stream` | no run stream and no exemption: a run's asks go in the session's stream | NoStuck NestDone | NoStuck on nest (43 distinct states, trace of 7 states) | 1, 1 s |
| s13 | kah-c0 | `new:run.stream` | no run stream and no exemption: a run's asks go in the session's stream | NoStuck NestDone | NoStuck on nest (48 distinct states, trace of 7 states) | 1, 1 s |
| s13 | kbg-c0 | `new:run.stream` | no run stream and no exemption: a run's asks go in the session's stream | NoStuck NestDone | NoStuck on nest (17 distinct states, trace of 6 states) | 1, 1 s |
| s13 | kbg-c1 | `new:run.stream` | no run stream and no exemption: a run's asks go in the session's stream | NoStuck NestDone | NoStuck on nest (8 distinct states, trace of 4 states) | 1, 1 s |
| s13 | kbh-c0 | `new:run.stream` | no run stream and no exemption: a run's asks go in the session's stream | NoStuck NestDone | NoStuck on nest (18 distinct states, trace of 6 states) | 1, 1 s |
| s13 | kbh-c1 | `new:run.stream` | no run stream and no exemption: a run's asks go in the session's stream | NoStuck NestDone | NoStuck on nest (8 distinct states, trace of 4 states) | 1, 1 s |
| s14 | ka-c0 | `new:hand.stream` | the slot leader's stream numbered by a counter that starts again at each term | Once | Once on pipe (2381 distinct states, trace of 12 states) | 3, 3 s |
| s14 | ka-c1 | `new:hand.stream` | the slot leader's stream numbered by a counter that starts again at each term | Once | Once on pipe (240 distinct states, trace of 13 states) | 3, 3 s |
| s14 | kag-c0 | `new:hand.stream` | the slot leader's stream numbered by a counter that starts again at each term | Once | Once on pipe (901 distinct states, trace of 12 states) | 3, 3 s |
| s14 | kah-c0 | `new:hand.stream` | the slot leader's stream numbered by a counter that starts again at each term | Once | Once on pipe (932 distinct states, trace of 12 states) | 3, 3 s |
| s14 | kbg-c0 | `new:hand.stream` | the slot leader's stream numbered by a counter that starts again at each term | Once | Once on pipe (548 distinct states, trace of 11 states) | 3, 3 s |
| s14 | kbg-c1 | `new:hand.stream` | the slot leader's stream numbered by a counter that starts again at each term | Once | Once on pipe (132 distinct states, trace of 11 states) | 3, 3 s |
| s14 | kbh-c0 | `new:hand.stream` | the slot leader's stream numbered by a counter that starts again at each term | Once | Once on pipe (577 distinct states, trace of 11 states) | 3, 3 s |
| s14 | kbh-c1 | `new:hand.stream` | the slot leader's stream numbered by a counter that starts again at each term | Once | Once on pipe (130 distinct states, trace of 11 states) | 3, 3 s |
| s15 | ka-c0 | `writer-judging.10` | a call answered at its handler's end, before its records commit | OkTrue | OkTrue on core (51 distinct states, trace of 7 states) | 1, 1 s |
| s15 | ka-c1 | `writer-judging.10` | a call answered at its handler's end, before its records commit | OkTrue | OkTrue on core (14 distinct states, trace of 7 states) | 1, 1 s |
| s15 | kag-c0 | `writer-judging.10` | a call answered at its handler's end, before its records commit | OkTrue | OkTrue on core (40 distinct states, trace of 7 states) | 1, 1 s |
| s15 | kah-c0 | `writer-judging.10` | a call answered at its handler's end, before its records commit | OkTrue | OkTrue on core (41 distinct states, trace of 7 states) | 1, 1 s |
| s15 | kbg-c0 | `writer-judging.10` | a call answered at its handler's end, before its records commit | OkTrue | OkTrue on core (36 distinct states, trace of 7 states) | 1, 1 s |
| s15 | kbg-c1 | `writer-judging.10` | a call answered at its handler's end, before its records commit | OkTrue | OkTrue on core (12 distinct states, trace of 7 states) | 1, 1 s |
| s15 | kbh-c0 | `writer-judging.10` | a call answered at its handler's end, before its records commit | OkTrue | OkTrue on core (36 distinct states, trace of 7 states) | 1, 1 s |
| s15 | kbh-c1 | `writer-judging.10` | a call answered at its handler's end, before its records commit | OkTrue | OkTrue on core (12 distinct states, trace of 7 states) | 1, 1 s |
| s19 | kag-c0 | `new:call.busy` | no busy: a later ask is taken while the run is live | O1Def | O1Def on core (119 distinct states, trace of 13 states) | 1, 1 s |
| s20 | kah-c0 | `new:call.hold` | no hold (K-a-hold): a later ask is judged while the run is live | O1Def | O1Def on core (120 distinct states, trace of 13 states) | 1, 1 s |

Not applied, by a reading taken after the run:

- s08 on kbg-c1: switching the client wait off gives this candidate's C0 twin, state for state on ten worlds; its kernel side keeps the order, so here the wait is a defining rule, not a mistake (kbg-c0).
- s08 on kbh-c1: switching the client wait off gives this candidate's C0 twin, state for state on ten worlds; its kernel side keeps the order, so here the wait is a defining rule, not a mistake (kbh-c0).

## Need probes (stage 3): 20 of 44 caught

A catch on the pick's way after `unknown` (rechain: the thirteen worlds and the live runs) shows the rule needed, so it counts; no catch there shows it is not needed, so it is not written. Runs outside that way are for the record only.

| id | candidate | rule | the mistake | its row | caught by | runs |
|---|---|---|---|---|---|---|
| s06 | ka-c0 | `new:call.table` | the table of running calls: a copy of a running call is judged as if no run were live | safety | **not caught**; for the record, outside the pick's way: NoFalseSkip on rs-crash (720 distinct states) | 18, 69 s |
| s06 | ka-c1 | `new:call.table` | the table of running calls: a copy of a running call is judged as if no run were live | safety | **not caught**; for the record, outside the pick's way: NoFalseSkip on rs-crash (278 distinct states) | 18, 65 s |
| s06 | kag-c0 | `new:call.table` | the table of running calls: a copy of a running call is judged as if no run were live | safety | **not caught**; for the record, outside the pick's way: NoFalseSkip on rs-crash (524 distinct states) | 18, 47 s |
| s06 | kah-c0 | `new:call.table` | the table of running calls: a copy of a running call is judged as if no run were live | safety | **not caught**; for the record, outside the pick's way: NoFalseSkip on rs-crash (749 distinct states) | 18, 49 s |
| s06 | kbg-c0 | `new:call.table` | the table of running calls: a copy of a running call is judged as if no run were live | safety | **not caught** | 20, 204 s |
| s06 | kbg-c1 | `new:call.table` | the table of running calls: a copy of a running call is judged as if no run were live | safety | **not caught** | 20, 48 s |
| s06 | kbh-c0 | `new:call.table` | the table of running calls: a copy of a running call is judged as if no run were live | safety | **not caught** | 20, 238 s |
| s06 | kbh-c1 | `new:call.table` | the table of running calls: a copy of a running call is judged as if no run were live | safety | **not caught** | 20, 48 s |
| s11 | kbg-c0 | `new:call.cancel` | the cancel rule | safety | **not caught** | 20, 68 s |
| s11 | kbg-c1 | `new:call.cancel` | the cancel rule | safety | **not caught** | 20, 40 s |
| s11 | kbh-c0 | `new:call.cancel` | the cancel rule | safety | **not caught** | 20, 90 s |
| s11 | kbh-c1 | `new:call.cancel` | the cancel rule | safety | **not caught** | 20, 40 s |
| s17 | ka-c0 | `route-forward.1` | the relay's unknown: a call may be sent again after a leader took it, as a relay that answered retry would cause (world dup) | safety | **not caught** | 3, 124 s |
| s17 | ka-c1 | `route-forward.1` | the relay's unknown: a call may be sent again after a leader took it, as a relay that answered retry would cause (world dup) | safety | **not caught** | 3, 12 s |
| s17 | kag-c0 | `route-forward.1` | the relay's unknown: a call may be sent again after a leader took it, as a relay that answered retry would cause (world dup) | safety | **not caught** | 3, 69 s |
| s17 | kah-c0 | `route-forward.1` | the relay's unknown: a call may be sent again after a leader took it, as a relay that answered retry would cause (world dup) | safety | **not caught** | 3, 114 s |
| s17 | kbg-c0 | `route-forward.1` | the relay's unknown: a call may be sent again after a leader took it, as a relay that answered retry would cause (world dup) | safety | OneRun on dup (5705 distinct states, trace of 10 states) | 1, 2 s |
| s17 | kbg-c1 | `route-forward.1` | the relay's unknown: a call may be sent again after a leader took it, as a relay that answered retry would cause (world dup) | safety | OneRun on dup (811 distinct states, trace of 10 states) | 1, 1 s |
| s17 | kbh-c0 | `route-forward.1` | the relay's unknown: a call may be sent again after a leader took it, as a relay that answered retry would cause (world dup) | safety | OneRun on dup (7760 distinct states, trace of 10 states) | 1, 2 s |
| s17 | kbh-c1 | `route-forward.1` | the relay's unknown: a call may be sent again after a leader took it, as a relay that answered retry would cause (world dup) | safety | OneRun on dup (708 distinct states, trace of 10 states) | 1, 1 s |
| s17s06 | ka-c0 | `route-forward.1 && new:call.table` | the relay's unknown and the table of running calls, both off (world dup) | safety | NoFalseSkip on dup (344 distinct states, trace of 6 states) | 1, 1 s |
| s17s06 | ka-c1 | `route-forward.1 && new:call.table` | the relay's unknown and the table of running calls, both off (world dup) | safety | NoFalseSkip on dup (75 distinct states, trace of 7 states) | 1, 1 s |
| s17s06 | kag-c0 | `route-forward.1 && new:call.table` | the relay's unknown and the table of running calls, both off (world dup) | safety | NoFalseSkip on dup (240 distinct states, trace of 6 states) | 1, 1 s |
| s17s06 | kah-c0 | `route-forward.1 && new:call.table` | the relay's unknown and the table of running calls, both off (world dup) | safety | NoFalseSkip on dup (277 distinct states, trace of 6 states) | 1, 1 s |
| s17s06 | kbg-c0 | `route-forward.1 && new:call.table` | the relay's unknown and the table of running calls, both off (world dup) | safety | OneRun on dup (2052 distinct states, trace of 9 states) | 1, 1 s |
| s17s06 | kbg-c1 | `route-forward.1 && new:call.table` | the relay's unknown and the table of running calls, both off (world dup) | safety | OneRun on dup (541 distinct states, trace of 9 states) | 1, 1 s |
| s17s06 | kbh-c0 | `route-forward.1 && new:call.table` | the relay's unknown and the table of running calls, both off (world dup) | safety | OneRun on dup (4048 distinct states, trace of 9 states) | 1, 2 s |
| s17s06 | kbh-c1 | `route-forward.1 && new:call.table` | the relay's unknown and the table of running calls, both off (world dup) | safety | OneRun on dup (692 distinct states, trace of 9 states) | 1, 1 s |
| s17s18 | ka-c0 | `route-forward.1 && new:call.skip` | the relay's unknown off, and skipped on a call read as ok (world dup) | safety | OkTrue on dup (644 distinct states, trace of 7 states) | 1, 1 s |
| s17s18 | ka-c1 | `route-forward.1 && new:call.skip` | the relay's unknown off, and skipped on a call read as ok (world dup) | safety | OkTrue on dup (137 distinct states, trace of 7 states) | 1, 1 s |
| s17s18 | kag-c0 | `route-forward.1 && new:call.skip` | the relay's unknown off, and skipped on a call read as ok (world dup) | safety | OkTrue on dup (646 distinct states, trace of 7 states) | 1, 1 s |
| s17s18 | kah-c0 | `route-forward.1 && new:call.skip` | the relay's unknown off, and skipped on a call read as ok (world dup) | safety | OkTrue on dup (600 distinct states, trace of 7 states) | 1, 1 s |
| s17s18 | kbg-c0 | `route-forward.1 && new:call.skip` | the relay's unknown off, and skipped on a call read as ok (world dup) | safety | OneRun on dup (6837 distinct states, trace of 10 states) | 1, 2 s |
| s17s18 | kbg-c1 | `route-forward.1 && new:call.skip` | the relay's unknown off, and skipped on a call read as ok (world dup) | safety | OneRun on dup (842 distinct states, trace of 10 states) | 1, 1 s |
| s17s18 | kbh-c0 | `route-forward.1 && new:call.skip` | the relay's unknown off, and skipped on a call read as ok (world dup) | safety | OneRun on dup (8421 distinct states, trace of 10 states) | 1, 2 s |
| s17s18 | kbh-c1 | `route-forward.1 && new:call.skip` | the relay's unknown off, and skipped on a call read as ok (world dup) | safety | OneRun on dup (719 distinct states, trace of 10 states) | 1, 1 s |
| s18 | ka-c0 | `new:call.skip` | the caller reads skipped on a call as ok | OkTrue | **not caught**; for the record, outside the pick's way: OkTrue on rs-crash (2337 distinct states) | 14, 38 s |
| s18 | ka-c1 | `new:call.skip` | the caller reads skipped on a call as ok | OkTrue | **not caught**; for the record, outside the pick's way: OkTrue on rs-crash (409 distinct states) | 14, 39 s |
| s18 | kag-c0 | `new:call.skip` | the caller reads skipped on a call as ok | OkTrue | **not caught**; for the record, outside the pick's way: OkTrue on rs-crash (1422 distinct states) | 14, 33 s |
| s18 | kah-c0 | `new:call.skip` | the caller reads skipped on a call as ok | OkTrue | **not caught**; for the record, outside the pick's way: OkTrue on rs-crash (1783 distinct states) | 14, 31 s |
| s18 | kbg-c0 | `new:call.skip` | the caller reads skipped on a call as ok | OkTrue | **not caught**; for the record, outside the pick's way: OkTrue on rs-crash (25924 distinct states) | 14, 20 s |
| s18 | kbg-c1 | `new:call.skip` | the caller reads skipped on a call as ok | OkTrue | **not caught**; for the record, outside the pick's way: OkTrue on rs-crash (3052 distinct states) | 14, 18 s |
| s18 | kbh-c0 | `new:call.skip` | the caller reads skipped on a call as ok | OkTrue | **not caught**; for the record, outside the pick's way: OkTrue on rs-crash (31342 distinct states) | 14, 20 s |
| s18 | kbh-c1 | `new:call.skip` | the caller reads skipped on a call as ok | OkTrue | **not caught**; for the record, outside the pick's way: OkTrue on rs-crash (3062 distinct states) | 14, 17 s |

## One-line mistakes (stage 4): 60 of 107 caught on the pick's way, 72 of 107 on any run

On the pick and the runner-up. 85 % must be caught (DEV-03), each miss explained. A catch counts on any run of the model, the resend runs included. Each mistake is run first on the pick's way after `unknown` (rechain: the thirteen worlds and the live runs); one not caught there is run on the resend runs too. So the rate is given both ways.

| | ka-c1 | kbg-c0 | both |
|---|---|---|---|
| pairs run | 53 | 54 | 107 |
| caught on the pick's way | 31 (58.5 %) | 29 (53.7 %) | 60 (56.1 %) |
| caught on any run | 37 (69.8 %) | 35 (64.8 %) | 72 (67.3 %) |

The bar is 85 % (DEV-03). On the pick's way: 56.1 %; on any run: 67.3 %.

2065 runs of TLC, 7937 s of runs summed (the page allows 14400 s); 0 pairs not run in that time. m27, m28, m29, m33, m40, m47, m63 are live on neither ka-c1 nor kbg-c0, so they are not run here.

### Stage 4 at a glance

The first catch per candidate: the property and the run. "-" means the line is not live for that candidate.

| id | rule | ka-c1 | kbg-c0 |
|---|---|---|---|
| m01 | `new:run.stream` | NoStuck, nest | - |
| m02 | `new:hand.stream` | Once, core | Once, core |
| m03 | `new:hand.late` | - | **not caught** |
| m04 | `new:hand.stream` | **not caught** | **not caught** |
| m05 | `slot-sequence.1` | SlotSeq, core | SlotSeq, core |
| m06 | `stream-numbers.4` | Once, other | Once, other |
| m07 | `stream-numbers.4` | NoFalseSkip, loss | NoFalseSkip, core |
| m08 | `stream-numbers.4` | NoStuck, core | NoStuck, core |
| m09 | `stream-numbers.4` | Once, other | Once, other |
| m10 | `stream-numbers.4` | Once, other | Once, other |
| m11 | `stream-numbers.7` | NoStuck, rs-crash (resend) | NoStuck, rs-loss (resend) |
| m12 | `writer-judging.10` | OkTrue, core | **not caught** |
| m13 | `writer-judging.10` | **not caught** | **not caught** |
| m14 | `writer-judging.10` | **not caught** | **not caught** |
| m15 | `stream-numbers.2` | NoStuck, pipe | NoStuck, pipe |
| m16 | `stream-numbers.2` | NoStuck, core | NoStuck, core |
| m17 | `stream-numbers.1` | NoStuck, nest | NoStuck, nest |
| m18 | `new:client.wait` | O1Def, core | - |
| m19 | `new:run.stream` | NoStuck, nest | - |
| m20 | `new:client.wait` | NoStuck, pipe | - |
| m21 | `stream-numbers.1` | - | O1Def, core |
| m22 | `stream-numbers.1` | O1Def, core | - |
| m23 | `stream-numbers.2` | NoFalseSkip, loss | NoFalseSkip, core |
| m24 | `stream-numbers.2` | CanFinish, live | CanFinish, live |
| m25 | `client-sessions.1` | NoFalseSkip, retry | NoFalseSkip, retry |
| m26 | `client-sessions.1` | **not caught** | **not caught** |
| m30 | `stream-numbers.8` | OkTrue, rs-crash (resend) | OkTrue, rs-crash (resend) |
| m31 | `stream-numbers.8` | NoFalseSkip, other | NoFalseSkip, other |
| m32 | `stream-numbers.8` | **not caught** | **not caught** |
| m34 | `new:call.table` | NoStuck, rs-crash (resend) | NoStuck, rs-crash (resend) |
| m35 | `stream-numbers.5` | Once, core | Once, core |
| m36 | `new:call.take` | InOrder, core | - |
| m37 | `stream-numbers.6` | NoFalseSkip, loss | NoFalseSkip, core |
| m38 | `route-smart.2` | **not caught** | OneRun, dup |
| m39 | `route-forward.1` | **not caught** | OneRun, dup |
| m41 | `writer-judging.3` | NoStuck, pipe | NoStuck, pipe |
| m42 | `client-sessions.14` | **not caught** | OneRun, dup |
| m43 | `client-sessions.14` | **not caught** | **not caught** |
| m44 | `client-sessions.7` | **not caught** | **not caught** |
| m45 | `writer-judging.2` | **not caught** | **not caught** |
| m46 | `client-sessions.1` | **not caught** | **not caught** |
| m48 | `new:hand.stream` | OkTrue, core | OkTrue, core |
| m49 | `new:call.end` | - | InOrder, core |
| m50 | `writer-judging.3` | NoStuck, nest | NoStuck, nest |
| m51 | `writer-judging.3` | NoStuck, nest | NoStuck, nest |
| m52 | `new:retry.number` | O1Def, retry | O1Def, retry |
| m53 | `new:client.wait` | **not caught** | - |
| m54 | `writer-judging.5` | NoStuck, rs-crash (resend) | NoStuck, rs-crash (resend) |
| m55 | `new:retry.number` | O1Def, retry | O1Def, retry |
| m56 | `new:retry.number` | **not caught** | NoStuck, retry |
| m57 | `new:call.cancel` | - | **not caught** |
| m58 | `new:call.cancel` | - | **not caught** |
| m59 | `new:call.cancel` | - | **not caught** |
| m60 | `stream-numbers.8` | OkTrue, rs-crash (resend) | **not caught** |
| m61 | `stream-numbers.8` | **not caught** | **not caught** |
| m62 | `stream-numbers.8` | OkTrue, rs-crash (resend) | OkTrue, rs-crash (resend) |
| m64 | `new:call.table && new:call.table` | NoStuck, retry | NoStuck, retry |
| m65 | `writer-judging.10` | OkTrue, nest | **not caught** |
| m66 | `writer-judging.10` | **not caught** | **not caught** |
| m67 | `new:call.end` | - | NoStuck, rs-crash (resend) |
| m68 | `new:call.end` | - | **not caught** |

### Each mistake not caught on the pick's way, explained

Classes, as P5 and models/slot-move explain theirs: *equivalent* (no behaviour a property can see differs), *dead on these worlds* (the line acts only in a state no world reaches; the world that would reach it is named), *bound* (a world has the ingredients, but a constant is too small), *the property does not look* (the harm is real, but no required property reads it), *model gap* (fixed, or open), *covered by a rule not written* (only a rule that counts.md leaves unwritten hides it; with that rule off, as the pick is written, a required property catches it). A mistake caught on a resend run counts as caught on any run; its row still says why the pick's way does not see it.

| id | candidate | the mistake | caught on a resend run | class | why |
|---|---|---|---|---|---|
| m03 | kbg-c0 | drop the guard: a cancelled run's hand-ins land | no | property does not look | A cancelled run's later hand-ins land. A run is cancelled only after its call was told unknown and a later ask named a number before below it, so its changes land after a later ask's: the order after unknown. That is O1All, recorded and not required. O1All fails with the mistake on loss, part, retry and revive (traces of 9 to 12 states) and holds unplanted on all four (9,115, 6,675, 20,975 and 32,160 distinct states). No required property fails on the 33 runs. |
| m04 | ka-c1 | read the wrong place: a run's ask to another group goes in the session's stream | no | dead on these worlds | A run's ask to g1 goes in W's session stream, not the run's. No script has W's session write to g1 itself, so the stream in g1 is used by that run alone and its name changes nothing: same counts on 32 runs. On rs-other the two runs of the call share W's stream with the mistake (26,096 to 27,088 states), and each ask still lands once, in order. A script where W also writes a row of g1 beside the call (CO with a root write to r) would reach it: the run's ask would then take numbers W's own asks use. |
| m04 | kbg-c0 | read the wrong place: a run's ask to another group goes in the session's stream | no | dead on these worlds | As for ka-c1: same counts on 32 runs; on rs-other the two runs share W's stream (362,040 to 348,868 states) and nothing fails. A script where W also writes to g1 would reach it. |
| m11 | ka-c1 | flip <= to <: a copy at the mark is refused gap, not answered as a repeat | NoStuck on rs-crash (1494 distinct states) | caught on a resend run | Caught by NoStuck on rs-crash. On the pick's way the line acts (a write's copy at the mark is refused gap, not answered as a repeat), but the client learns a write's answer from its committed entry, so the gap only costs one more send. The harm, a call's copy sent again after unknown that meets its own take or end record and is refused gap for ever, needs a resend. |
| m11 | kbg-c0 | flip <= to <: a copy at the mark is refused gap, not answered as a repeat | NoStuck on rs-loss (78283 distinct states) | caught on a resend run | Caught by NoStuck on rs-loss. As for ka-c1: on the pick's way only a write's copy meets the mark, and its answer comes from its committed entry. |
| m12 | kbg-c0 | read the wrong place: a call answers without waiting for its records in its own group | no | equivalent | A call answers without its g0 records committed. Under K-b the end record is the run's last record in g0, appended after every hand-in, and a log commits in order. So the next line (the end record committed) already means every g0 record of the run is committed. Same counts on all 33 runs. For ka-c1 the take record comes first, and the mistake is caught (OkTrue on core). |
| m13 | ka-c1 | a call answers once its take or end record is appended, not committed | no | equivalent | The take or end record need only be appended. The line above already asks every record of the run to be committed, and the take or end record carries the run's id. Same counts on all 33 runs. |
| m13 | kbg-c0 | a call answers once its take or end record is appended, not committed | no | equivalent | As for ka-c1: the line above covers the end record. Same counts on all 33 runs. |
| m14 | ka-c1 | a call answers once its record in the other group is appended, not committed | no | equivalent | The record in g1 need only be appended. The same line above covers every group, g1 included. Same counts on all 33 runs. |
| m14 | kbg-c0 | a call answers once its record in the other group is appended, not committed | no | equivalent | As for ka-c1. Same counts on all 33 runs. |
| m26 | ka-c1 | drop the copy number from recv.latest | no | equivalent | An older copy of an ask may be answered. The copies of one ask carry one number, and a leader judges a copy by its number and its number before, so an older copy gets an answer its newest copy could get then: ok from the committed entry, a repeat's answer, or gap and send again. The line acts on dup, rs-crash and rs-other (dup 1,570 to 1,572 states), and nothing fails. |
| m26 | kbg-c0 | drop the copy number from recv.latest | no | equivalent | As for ka-c1. It acts on dup, rs-crash and rs-other (dup 23,722 to 28,338 states), and nothing fails. |
| m30 | ka-c1 | a kept answer given before the run's records commit | OkTrue on rs-crash (792 distinct states) | caught on a resend run | Caught by OkTrue on rs-crash. A kept answer is given only to a second copy of a call that ended in this term. Under rechain a call reaches a leader once (the reach checks r-wait and r-second are found only on rs-crash), so the line never acts on the pick's way: same counts on all 30 of its runs. |
| m30 | kbg-c0 | a kept answer given before the run's records commit | OkTrue on rs-crash (1976 distinct states) | caught on a resend run | Caught by OkTrue on rs-crash. As for ka-c1. |
| m32 | ka-c1 | a repeat with no record answered ok | no | dead on these worlds | A repeat with no record at all is answered ok. The model keeps every record (floors are not modelled, the page says so), so a number at or below the mark has its record unless it is a hole, and a hole's ask is never its writer's latest copy again: it already has its last answer. Same counts on all 33 runs. A world with floors, where a leader no longer holds the records below a floor, would reach it. |
| m32 | kbg-c0 | a repeat with no record answered ok | no | dead on these worlds | As for ka-c1. Same counts on all 33 runs. |
| m34 | ka-c1 | drop the update: the table does not note the copy that waits | NoStuck on rs-crash (1286 distinct states) | caught on a resend run | Caught by NoStuck on rs-crash. The table of running calls is reached only by a second copy of a running call, which only a resend makes (r-wait is found only on rs-crash). Same counts on the 30 runs of the pick's way. |
| m34 | kbg-c0 | drop the update: the table does not note the copy that waits | NoStuck on rs-crash (10727 distinct states) | caught on a resend run | Caught by NoStuck on rs-crash. As for ka-c1. |
| m38 | ka-c1 | a call's earlier copy stays in flight when it is sent again | no | covered by a rule not written | A call's earlier copy stays in flight when it is sent again. In the model the take record and the table of running calls cover for it: the other copy is a repeat or waits in the table, the call runs once, and nothing fails (dup 1,570 to 5,035 states; it also acts on the big bounds and on dup with 2 leader changes and a link loss, and nothing fails there). But counts.md leaves the table and the reading of skipped unwritten (D12: the relay's unknown is written in their place). With both off, as the pick is written, OkTrue fails on dup (6 states): the older copy is taken, its take record commits, and the newer copy then meets that record while the run is still live; it is told skipped, read as ok, so the call is told ok before its run made any step. (With the table off alone, NoFalseSkip fails the same way.) So this is a real mistake in the pick as written, which the model as run hides. For kbg-c0 it is caught (OneRun on dup). |
| m39 | ka-c1 | drop the guard: a call is sent again after a leader took it | no | covered by a rule not written | A call is sent again after a leader took it: the one-line form of the need probe s17, on the relay's unknown, the rule written in place of the table and the reading of skipped (D12). As for m38, in the model the take record and the table cover for it (dup 1,570 to 5,211 states, nothing fails). With the table and the reading of skipped off, as the pick is written, OkTrue fails on dup (6 states). |
| m42 | ka-c1 | drop the guard: a relay forwards a call's copy twice | no | covered by a rule not written | A relay forwards a call's copy twice. As for m38: in the model nothing fails (dup 1,570 to 6,328 states); with the table and the reading of skipped off, as the pick is written, OkTrue fails on dup (5 states). |
| m43 | ka-c1 | drop the guard: a write's copy forwarded twice where a first send may be refused outside the log | no | property does not look | A relay forwards a write's copy twice where the door may refuse it. Only loss and revive have the door, and both have MaxDup 0, so the line never acts: same counts on all 33 runs (a bound). With MaxDup 1 beside the door (loss and revive, scratch), every required property still holds (19,534 and 74,918 states), while DoorTrue fails (traces of 13 and 8 states): the kept copy is refused at the door after the first was taken, and the write is told door though it is written. No required property says a write told door is not written. |
| m43 | kbg-c0 | drop the guard: a write's copy forwarded twice where a first send may be refused outside the log | no | property does not look | As for ka-c1: never acts on the 33 runs; with MaxDup 1 beside the door the required properties hold (43,770 and 160,128 states) and DoorTrue fails (13 and 8 states). |
| m44 | ka-c1 | weaken first.only: a copy sent again may be refused outside the log | no | property does not look | A copy sent again may be refused at the door. A write whose entry a leader change left in the tail is sent again, refused at the door, and told door; a Revive then brings its entry back and it commits. DoorTrue fails on revive (9 states, 1,384 distinct) and holds unplanted there. It acts on loss, revive and rs-loss, and no required property fails. |
| m44 | kbg-c0 | weaken first.only: a copy sent again may be refused outside the log | no | property does not look | As for ka-c1: DoorTrue fails on revive (9 states, 2,165 distinct); no required property fails. |
| m45 | ka-c1 | a refusal outside the log answered before its log end commits | no | model gap, open | A refusal at the door is answered before the log end it was judged on commits. In the model the door reads nothing (any first send of a write may be refused), so a refusal judged on a log end that a new leader drops looks just like a fresh one. It acts on loss, revive and rs-loss, nothing fails, and DoorTrue still holds. A model whose door reads rows (refuse when a row is missing) would show a refusal based on a write the new leader no longer has. The page models no rows and makes the door a free choice, so this cannot be fixed inside the page. |
| m45 | kbg-c0 | a refusal outside the log answered before its log end commits | no | model gap, open | As for ka-c1. |
| m46 | ka-c1 | drop recv.latest from the refusal's answer | no | property does not look | The answer to a refusal at the door does not check that it is the ask's latest copy. In loss and revive a write has one copy and no forward twice, and a leader change clears the refusals, so the line never acts: same counts on all 33 runs (a bound). With C 2 beside the door (loss, scratch), every required property still holds (206,017 states) and DoorTrue fails (7 states): an old copy's refusal answers a write whose newer copy was taken. |
| m46 | kbg-c0 | drop recv.latest from the refusal's answer | no | property does not look | As for ka-c1: never acts on the 33 runs; with C 2 beside the door the required properties hold (435,283 states) and DoorTrue fails (7 states). |
| m53 | ka-c1 | drop the guard: a retried call still holds the wait, now on its retry | no | equivalent | A retried call still holds the client wait. A retry is sent only after every other ask of its writer and partition went (it counts as made last), and from the unknown to the retry's first send its number is 0. So no ask that could wait on it is still unsent, and the guard never decides. Same counts on all 33 runs. |
| m54 | ka-c1 | drop the guard: the leader's live runs (the table, busy, hold) keep the runs of an earlier term | NoStuck on rs-crash (1046 distinct states) | caught on a resend run | Caught by NoStuck on rs-crash. On the pick's way the leader's live runs are read only by the table (reached only with a resend) and by what a gap waits for, where a stale run's end is one more change to send again after. So it acts, but harms nothing there. |
| m54 | kbg-c0 | drop the guard: the leader's live runs (the table, busy, hold) keep the runs of an earlier term | NoStuck on rs-crash (9530 distinct states) | caught on a resend run | Caught by NoStuck on rs-crash. As for ka-c1. |
| m56 | ka-c1 | the retry takes a new number, but the call's old number is not made a hole | no | property does not look | The retry takes a new number, but the call's old number is not made a hole. Under C1 the write behind the call is sent after the unknown and takes that same old number. It meets the call's take record and is told skipped: a write that was never written is told it was. NoFalseSkip asks only that the number is committed, and it is, by the call. NoFalseSkipOwn fails on retry (7 states) and holds unplanted (61,939 states). For kbg-c0, under C0, the write takes its number at once, before the unknown, and the mistake is caught (NoStuck on retry). |
| m57 | kbg-c0 | drop the guard: the cancel rule also ends runs of an earlier term | no | equivalent | The cancel rule also marks runs of an earlier term. Every reader of a run's cancelled mark also asks that the run be of this term, so the mark on a stale run is never read. It acts on 25 of the 33 runs and on pipe-loss, and nothing fails. |
| m58 | kbg-c0 | flip < to <=: an ask that names a run's own number as its number before ends that run | no | equivalent | An ask whose number before is a run's own number ends that run. Under K-b a stream's mark reaches a running call's number only by that run's own end record, which is written at its end; so an ask taken with that number before never meets the run live. Same counts on all 33 runs, and on pipe-loss (2,856 states). |
| m59 | kbg-c0 | drop the guard: an ask also ends a run whose number is above its own | no | bound | An ask also ends a run whose number is above its own. That needs two calls in one stream of one writer and a late copy of a call told unknown, taken after a later call started. pipe, nest-pipe and nest-cross have two root calls in W's stream, and all three have no link loss (MaxLoss 0); the worlds with a link loss have one call. Same counts on all 33 runs. With a link loss added (scratch: pipe, and nest-pipe), NoStuck fails (traces of 12 to 23 states), and every required property holds unplanted there (2,856 and 83,513 states). |
| m60 | ka-c1 | drop the guard: a call's answer is kept across a leader change | OkTrue on rs-crash (1775 distinct states) | caught on a resend run | Caught by OkTrue on rs-crash. A repeat of a call after a leader change needs a second copy, which only a resend makes; same counts on the 30 runs of the pick's way. |
| m60 | kbg-c0 | drop the guard: a call's answer is kept across a leader change | no | model gap, open | A call's kept answer is kept across a leader change. It acts on the resend runs only, and every ok it adds is true: under K-b only a run whose end record committed can answer, and a run writes its end record only after its last step in its own term, so it made every step and each of its records committed (OkTrue holds). The rule is about what a new leader holds: a leader loses its kept answers at a leader change. The model reads every leader's answers from one set of runs, limited by term, so it cannot show a leader answering from memory it no longer has. The page fixes the group as P5's, a log and a commit index, so this cannot be fixed inside the page. |
| m61 | ka-c1 | drop the kept answer: a repeat of a call that ended in this term is answered from its record | no | property does not look | The kept answer is dropped: a repeat of a call that ended in this term is answered from its record, so skipped, read as unknown. The call ran and committed, and is told unknown: an ok lost, not a wrong answer. It acts on the resend runs only. No required property asks for that ok. NoLostOk fails on rs-crash and rs-loss (12 and 13 states) and holds unplanted. |
| m61 | kbg-c0 | drop the kept answer: a repeat of a call that ended in this term is answered from its record | no | property does not look | As for ka-c1: NoLostOk fails on rs-crash and rs-loss (12 and 13 states). |
| m62 | ka-c1 | read the wrong place: a repeat whose record is a take or end record is answered ok, as a write's is | OkTrue on rs-crash (537 distinct states) | caught on a resend run | Caught by OkTrue on rs-crash. A repeat of a call reaches a leader only with a resend; same counts on the 30 runs of the pick's way. |
| m62 | kbg-c0 | read the wrong place: a repeat whose record is a take or end record is answered ok, as a write's is | OkTrue on rs-crash (25928 distinct states) | caught on a resend run | Caught by OkTrue on rs-crash. As for ka-c1. |
| m65 | kbg-c0 | drop the guard: a call answers ok from a run of an earlier term | no | model gap, open | A call answers ok from a run of an earlier term. Under K-b such a run can answer only if its end record committed, so it made every step in its own term and each of its records committed: every ok it adds is true (OkTrue holds; it acts on 31 of the 33 runs). The rule is that a leader that lost its term cannot answer; the model's answer is not a message from the leader that ran the call, so it cannot show that, as for m60. For ka-c1 the mistake is caught (OkTrue on nest: a stale run with a dropped hand-in answers ok). |
| m66 | ka-c1 | drop the guard: a retried call answers ok from the run of its old number | no | property does not look | A retried call answers ok from the run of its old number. That run did every step and committed, so OkTrue holds; but the ok answers the retry, a new ask whose own number never ran. OkOwnNumber fails on retry (12 states) and holds unplanted. It acts on retry and retry-live only. |
| m66 | kbg-c0 | drop the guard: a retried call answers ok from the run of its old number | no | property does not look | As for ka-c1: OkOwnNumber fails on retry (11 states). |
| m67 | kbg-c0 | drop the guard: a run of an earlier term writes its end record | NoStuck on rs-crash (190941 distinct states) | caught on a resend run | Caught by NoStuck on rs-crash. On the pick's way a stale run's end record lands, but its call was told unknown and its number is a hole, so counting it changes no answer and no later take. The harm, the call sent again after the unknown and meeting that end record, needs a resend. |
| m68 | kbg-c0 | drop the guard: a cancelled run writes its end record | no | equivalent | A cancelled run writes its end record. In the page's worlds the ask that cancels is a write with a higher number, which moves the mark past the run's number, so the end record is never allowed: same counts on all 33 runs. On pipe-loss, where a call cancels a call, the end record lands (2,856 to 3,208 states) and nothing fails: the cancelled call was told unknown and its number is a hole, so counting it changes no answer and no later take. |

47 pairs are not caught on the pick's way; 12 of them are caught on a resend run, and 35 on no run. By class: property does not look 12; caught on a resend run 12; equivalent 11; dead on these worlds 4; model gap, open 4; covered by a rule not written 3; bound 1.

For the record only (the bar counts every pair): leaving out the 11 equivalent ones, which no property can tell apart in the model as run, 72 of 96 are caught on any run (75.0 %).

### Every pair

| id | candidate | rule | the mistake | caught by | runs |
|---|---|---|---|---|---|
| m01 | ka-c1 | `new:run.stream` | read the wrong place: run streams by the kernel only, so K-a with C1 loses them | NoStuck on nest (22 distinct states, trace of 5 states) | 4, 4 s |
| m02 | ka-c1 | `new:hand.stream` | a hand-in numbered from the commit index, not the log end | Once on core (28 distinct states, trace of 8 states) | 2, 2 s |
| m02 | kbg-c0 | `new:hand.stream` | a hand-in numbered from the commit index, not the log end | Once on core (45 distinct states, trace of 7 states) | 2, 2 s |
| m03 | kbg-c0 | `new:hand.late` | drop the guard: a cancelled run's hand-ins land | **not caught** | 33, 134 s |
| m04 | ka-c1 | `new:hand.stream` | read the wrong place: a run's ask to another group goes in the session's stream | **not caught** | 33, 143 s |
| m04 | kbg-c0 | `new:hand.stream` | read the wrong place: a run's ask to another group goes in the session's stream | **not caught** | 33, 141 s |
| m05 | ka-c1 | `slot-sequence.1` | a record stamped one slot position short | SlotSeq on core (7 distinct states, trace of 4 states) | 2, 2 s |
| m05 | kbg-c0 | `slot-sequence.1` | a record stamped one slot position short | SlotSeq on core (15 distinct states, trace of 5 states) | 2, 2 s |
| m06 | ka-c1 | `stream-numbers.4` | the mark read from committed entries only, not the log end | Once on other (389 distinct states, trace of 18 states) | 8, 8 s |
| m06 | kbg-c0 | `stream-numbers.4` | the mark read from committed entries only, not the log end | Once on other (1089 distinct states, trace of 15 states) | 8, 8 s |
| m07 | ka-c1 | `stream-numbers.4` | drop the guard "the number before is at or below the mark" | NoFalseSkip on loss (49 distinct states, trace of 5 states) | 14, 17 s |
| m07 | kbg-c0 | `stream-numbers.4` | drop the guard "the number before is at or below the mark" | NoFalseSkip on core (14 distinct states, trace of 5 states) | 2, 2 s |
| m08 | ka-c1 | `stream-numbers.4` | flip <= to < | NoStuck on core (3 distinct states, trace of 3 states) | 2, 2 s |
| m08 | kbg-c0 | `stream-numbers.4` | flip <= to < | NoStuck on core (7 distinct states, trace of 5 states) | 2, 2 s |
| m09 | ka-c1 | `stream-numbers.4` | drop the guard "the number is above the mark" | Once on other (389 distinct states, trace of 18 states) | 8, 8 s |
| m09 | kbg-c0 | `stream-numbers.4` | drop the guard "the number is above the mark" | Once on other (1262 distinct states, trace of 15 states) | 8, 8 s |
| m10 | ka-c1 | `stream-numbers.4` | flip < to <= | Once on other (389 distinct states, trace of 18 states) | 8, 8 s |
| m10 | kbg-c0 | `stream-numbers.4` | flip < to <= | Once on other (1263 distinct states, trace of 15 states) | 8, 9 s |
| m11 | ka-c1 | `stream-numbers.7` | flip <= to <: a copy at the mark is refused gap, not answered as a repeat | not on the pick's way; on a resend run: NoStuck on rs-crash (1494 distinct states) | 31, 142 s |
| m11 | kbg-c0 | `stream-numbers.7` | flip <= to <: a copy at the mark is refused gap, not answered as a repeat | not on the pick's way; on a resend run: NoStuck on rs-loss (78283 distinct states) | 32, 95 s |
| m12 | ka-c1 | `writer-judging.10` | read the wrong place: a call answers without waiting for its records in its own group | OkTrue on core (16 distinct states, trace of 8 states) | 2, 2 s |
| m12 | kbg-c0 | `writer-judging.10` | read the wrong place: a call answers without waiting for its records in its own group | **not caught** | 33, 131 s |
| m13 | ka-c1 | `writer-judging.10` | a call answers once its take or end record is appended, not committed | **not caught** | 33, 148 s |
| m13 | kbg-c0 | `writer-judging.10` | a call answers once its take or end record is appended, not committed | **not caught** | 33, 136 s |
| m14 | ka-c1 | `writer-judging.10` | a call answers once its record in the other group is appended, not committed | **not caught** | 33, 152 s |
| m14 | kbg-c0 | `writer-judging.10` | a call answers once its record in the other group is appended, not committed | **not caught** | 33, 135 s |
| m15 | ka-c1 | `stream-numbers.2` | drop the guard: a copy names a hole as its number before | NoStuck on pipe (111 distinct states, trace of 9 states) | 6, 6 s |
| m15 | kbg-c0 | `stream-numbers.2` | drop the guard: a copy names a hole as its number before | NoStuck on pipe (226 distinct states, trace of 9 states) | 6, 6 s |
| m16 | ka-c1 | `stream-numbers.2` | the number before may be the ask's own number | NoStuck on core (3 distinct states, trace of 3 states) | 2, 2 s |
| m16 | kbg-c0 | `stream-numbers.2` | the number before may be the ask's own number | NoStuck on core (7 distinct states, trace of 5 states) | 2, 2 s |
| m17 | ka-c1 | `stream-numbers.1` | read the wrong place: the next number counted over every stream | NoStuck on nest (35 distinct states, trace of 7 states) | 4, 4 s |
| m17 | kbg-c0 | `stream-numbers.1` | read the wrong place: the next number counted over every stream | NoStuck on nest (19 distinct states, trace of 6 states) | 4, 4 s |
| m18 | ka-c1 | `new:client.wait` | read the wrong place: the wait looks at the asks made later | O1Def on core (118 distinct states, trace of 13 states) | 1, 1 s |
| m19 | ka-c1 | `new:run.stream` | drop the guard: an ask waits behind another writer's call | NoStuck on nest (19 distinct states, trace of 5 states) | 4, 4 s |
| m20 | ka-c1 | `new:client.wait` | weaken: unknown does not end the wait | NoStuck on pipe (52 distinct states, trace of 7 states) | 6, 6 s |
| m21 | kbg-c0 | `stream-numbers.1` | drop the guard: C0 sends root asks out of the order made | O1Def on core (109 distinct states, trace of 13 states) | 1, 1 s |
| m22 | ka-c1 | `stream-numbers.1` | drop the guard: C1 sends the asks to one partition out of the order made | O1Def on core (66 distinct states, trace of 13 states) | 1, 1 s |
| m23 | ka-c1 | `stream-numbers.2` | a copy names nothing before it | NoFalseSkip on loss (59 distinct states, trace of 5 states) | 14, 18 s |
| m23 | kbg-c0 | `stream-numbers.2` | a copy names nothing before it | NoFalseSkip on core (14 distinct states, trace of 5 states) | 2, 2 s |
| m24 | ka-c1 | `stream-numbers.2` | a copy names the number just below its own, even a hole | CanFinish on live (157 of 1558 judged states cannot finish) | 27, 100 s |
| m24 | kbg-c0 | `stream-numbers.2` | a copy names the number just below its own, even a hole | CanFinish on live (824 of 1480 judged states cannot finish) | 27, 53 s |
| m25 | ka-c1 | `client-sessions.1` | drop the number from recv.latest: a late copy of an old number answers the ask | NoFalseSkip on retry (439 distinct states, trace of 7 states) | 24, 39 s |
| m25 | kbg-c0 | `client-sessions.1` | drop the number from recv.latest: a late copy of an old number answers the ask | NoFalseSkip on retry (491 distinct states, trace of 7 states) | 24, 42 s |
| m26 | ka-c1 | `client-sessions.1` | drop the copy number from recv.latest | **not caught** | 33, 147 s |
| m26 | kbg-c0 | `client-sessions.1` | drop the copy number from recv.latest | **not caught** | 33, 141 s |
| m30 | ka-c1 | `stream-numbers.8` | a kept answer given before the run's records commit | not on the pick's way; on a resend run: OkTrue on rs-crash (792 distinct states) | 31, 127 s |
| m30 | kbg-c0 | `stream-numbers.8` | a kept answer given before the run's records commit | not on the pick's way; on a resend run: OkTrue on rs-crash (1976 distinct states) | 31, 70 s |
| m31 | ka-c1 | `stream-numbers.8` | a repeat whose record is only in the tail is answered at once | NoFalseSkip on other (385 distinct states, trace of 16 states) | 8, 8 s |
| m31 | kbg-c0 | `stream-numbers.8` | a repeat whose record is only in the tail is answered at once | NoFalseSkip on other (772 distinct states, trace of 11 states) | 8, 8 s |
| m32 | ka-c1 | `stream-numbers.8` | a repeat with no record answered ok | **not caught** | 33, 154 s |
| m32 | kbg-c0 | `stream-numbers.8` | a repeat with no record answered ok | **not caught** | 33, 144 s |
| m34 | ka-c1 | `new:call.table` | drop the update: the table does not note the copy that waits | not on the pick's way; on a resend run: NoStuck on rs-crash (1286 distinct states) | 31, 146 s |
| m34 | kbg-c0 | `new:call.table` | drop the update: the table does not note the copy that waits | not on the pick's way; on a resend run: NoStuck on rs-crash (10727 distinct states) | 31, 78 s |
| m35 | ka-c1 | `stream-numbers.5` | a write's entry does not raise the mark to its number | Once on core (19 distinct states, trace of 13 states) | 2, 2 s |
| m35 | kbg-c0 | `stream-numbers.5` | a write's entry does not raise the mark to its number | Once on core (66 distinct states, trace of 12 states) | 2, 2 s |
| m36 | ka-c1 | `new:call.take` | the take record does not raise the mark to the call's number | InOrder on core (7 distinct states, trace of 5 states) | 2, 2 s |
| m37 | ka-c1 | `stream-numbers.6` | read the wrong place: a copy past a gap is answered as a repeat | NoFalseSkip on loss (14 distinct states, trace of 4 states) | 14, 18 s |
| m37 | kbg-c0 | `stream-numbers.6` | read the wrong place: a copy past a gap is answered as a repeat | NoFalseSkip on core (11 distinct states, trace of 6 states) | 2, 2 s |
| m38 | ka-c1 | `route-smart.2` | a call's earlier copy stays in flight when it is sent again | **not caught** | 33, 168 s |
| m38 | kbg-c0 | `route-smart.2` | a call's earlier copy stays in flight when it is sent again | OneRun on dup (5505 distinct states, trace of 10 states) | 20, 47 s |
| m39 | ka-c1 | `route-forward.1` | drop the guard: a call is sent again after a leader took it | **not caught** | 33, 158 s |
| m39 | kbg-c0 | `route-forward.1` | drop the guard: a call is sent again after a leader took it | OneRun on dup (4651 distinct states, trace of 10 states) | 20, 45 s |
| m41 | ka-c1 | `writer-judging.3` | drop the update: told unknown, with no rechain, resend or retry after it | NoStuck on pipe (101 distinct states, trace of 9 states) | 6, 6 s |
| m41 | kbg-c0 | `writer-judging.3` | drop the update: told unknown, with no rechain, resend or retry after it | NoStuck on pipe (240 distinct states, trace of 9 states) | 6, 6 s |
| m42 | ka-c1 | `client-sessions.14` | drop the guard: a relay forwards a call's copy twice | **not caught** | 33, 160 s |
| m42 | kbg-c0 | `client-sessions.14` | drop the guard: a relay forwards a call's copy twice | OneRun on dup (4570 distinct states, trace of 9 states) | 20, 44 s |
| m43 | ka-c1 | `client-sessions.14` | drop the guard: a write's copy forwarded twice where a first send may be refused outside the log | **not caught** | 33, 154 s |
| m43 | kbg-c0 | `client-sessions.14` | drop the guard: a write's copy forwarded twice where a first send may be refused outside the log | **not caught** | 33, 129 s |
| m44 | ka-c1 | `client-sessions.7` | weaken first.only: a copy sent again may be refused outside the log | **not caught** | 33, 161 s |
| m44 | kbg-c0 | `client-sessions.7` | weaken first.only: a copy sent again may be refused outside the log | **not caught** | 33, 130 s |
| m45 | ka-c1 | `writer-judging.2` | a refusal outside the log answered before its log end commits | **not caught** | 33, 155 s |
| m45 | kbg-c0 | `writer-judging.2` | a refusal outside the log answered before its log end commits | **not caught** | 33, 133 s |
| m46 | ka-c1 | `client-sessions.1` | drop recv.latest from the refusal's answer | **not caught** | 33, 161 s |
| m46 | kbg-c0 | `client-sessions.1` | drop recv.latest from the refusal's answer | **not caught** | 33, 139 s |
| m48 | ka-c1 | `new:hand.stream` | read the wrong place: a hand-in's record names no run | OkTrue on core (16 distinct states, trace of 8 states) | 2, 2 s |
| m48 | kbg-c0 | `new:hand.stream` | read the wrong place: a hand-in's record names no run | OkTrue on core (60 distinct states, trace of 11 states) | 2, 2 s |
| m49 | kbg-c0 | `new:call.end` | the end record does not raise the mark to the call's number | InOrder on core (51 distinct states, trace of 10 states) | 2, 2 s |
| m50 | ka-c1 | `writer-judging.3` | flip: the calls that wait are not the ones a leader change tells unknown | NoStuck on nest (61 distinct states, trace of 9 states) | 4, 4 s |
| m50 | kbg-c0 | `writer-judging.3` | flip: the calls that wait are not the ones a leader change tells unknown | NoStuck on nest (34 distinct states, trace of 9 states) | 4, 4 s |
| m51 | ka-c1 | `writer-judging.3` | drop the update: a leader change tells no call unknown | NoStuck on nest (69 distinct states, trace of 9 states) | 4, 4 s |
| m51 | kbg-c0 | `writer-judging.3` | drop the update: a leader change tells no call unknown | NoStuck on nest (31 distinct states, trace of 9 states) | 4, 4 s |
| m52 | ka-c1 | `new:retry.number` | read the wrong place: a retry counts as made at its call's place, so it may go before the asks made after the call | O1Def on retry (14918 distinct states, trace of 12 states) | 23, 46 s |
| m52 | kbg-c0 | `new:retry.number` | read the wrong place: a retry counts as made at its call's place, so it may go before the asks made after the call | O1Def on retry (24059 distinct states, trace of 13 states) | 23, 49 s |
| m53 | ka-c1 | `new:client.wait` | drop the guard: a retried call still holds the wait, now on its retry | **not caught** | 33, 155 s |
| m54 | ka-c1 | `writer-judging.5` | drop the guard: the leader's live runs (the table, busy, hold) keep the runs of an earlier term | not on the pick's way; on a resend run: NoStuck on rs-crash (1046 distinct states) | 31, 143 s |
| m54 | kbg-c0 | `writer-judging.5` | drop the guard: the leader's live runs (the table, busy, hold) keep the runs of an earlier term | not on the pick's way; on a resend run: NoStuck on rs-crash (9530 distinct states) | 31, 80 s |
| m55 | ka-c1 | `new:retry.number` | the retry keeps the call's old number, which is made a hole all the same | O1Def on retry (3664 distinct states, trace of 11 states) | 23, 46 s |
| m55 | kbg-c0 | `new:retry.number` | the retry keeps the call's old number, which is made a hole all the same | O1Def on retry (2728 distinct states, trace of 10 states) | 23, 48 s |
| m56 | ka-c1 | `new:retry.number` | the retry takes a new number, but the call's old number is not made a hole | **not caught** | 33, 146 s |
| m56 | kbg-c0 | `new:retry.number` | the retry takes a new number, but the call's old number is not made a hole | NoStuck on retry (4710 distinct states, trace of 12 states) | 24, 52 s |
| m57 | kbg-c0 | `new:call.cancel` | drop the guard: the cancel rule also ends runs of an earlier term | **not caught** | 33, 142 s |
| m58 | kbg-c0 | `new:call.cancel` | flip < to <=: an ask that names a run's own number as its number before ends that run | **not caught** | 33, 140 s |
| m59 | kbg-c0 | `new:call.cancel` | drop the guard: an ask also ends a run whose number is above its own | **not caught** | 33, 139 s |
| m60 | ka-c1 | `stream-numbers.8` | drop the guard: a call's answer is kept across a leader change | not on the pick's way; on a resend run: OkTrue on rs-crash (1775 distinct states) | 31, 145 s |
| m60 | kbg-c0 | `stream-numbers.8` | drop the guard: a call's answer is kept across a leader change | **not caught** | 33, 135 s |
| m61 | ka-c1 | `stream-numbers.8` | drop the kept answer: a repeat of a call that ended in this term is answered from its record | **not caught** | 33, 210 s |
| m61 | kbg-c0 | `stream-numbers.8` | drop the kept answer: a repeat of a call that ended in this term is answered from its record | **not caught** | 33, 183 s |
| m62 | ka-c1 | `stream-numbers.8` | read the wrong place: a repeat whose record is a take or end record is answered ok, as a write's is | not on the pick's way; on a resend run: OkTrue on rs-crash (537 distinct states) | 31, 228 s |
| m62 | kbg-c0 | `stream-numbers.8` | read the wrong place: a repeat whose record is a take or end record is answered ok, as a write's is | not on the pick's way; on a resend run: OkTrue on rs-crash (25928 distinct states) | 31, 125 s |
| m64 | ka-c1 | `new:call.table && new:call.table` | drop the guard: a copy of the call with another number waits on the run | NoStuck on retry (7803 distinct states, trace of 14 states) | 24, 85 s |
| m64 | kbg-c0 | `new:call.table && new:call.table` | drop the guard: a copy of the call with another number waits on the run | NoStuck on retry (8687 distinct states, trace of 13 states) | 24, 87 s |
| m65 | ka-c1 | `writer-judging.10` | drop the guard: a call answers ok from a run of an earlier term | OkTrue on nest (316 distinct states, trace of 12 states) | 4, 7 s |
| m65 | kbg-c0 | `writer-judging.10` | drop the guard: a call answers ok from a run of an earlier term | **not caught** | 33, 177 s |
| m66 | ka-c1 | `writer-judging.10` | drop the guard: a retried call answers ok from the run of its old number | **not caught** | 33, 249 s |
| m66 | kbg-c0 | `writer-judging.10` | drop the guard: a retried call answers ok from the run of its old number | **not caught** | 33, 183 s |
| m67 | kbg-c0 | `new:call.end` | drop the guard: a run of an earlier term writes its end record | not on the pick's way; on a resend run: NoStuck on rs-crash (190941 distinct states) | 31, 153 s |
| m68 | kbg-c0 | `new:call.end` | drop the guard: a cancelled run writes its end record | **not caught** | 33, 183 s |

## One-line mistakes (stage 4) on kag-c0: 27 of 50 caught on the pick's way, 33 of 50 on any run

On `kag-c0`, the form the owner took after the run (V5-44), run on its own after the pick and the runner-up. 85 % must be caught (DEV-03), each miss explained. A catch counts on any run of the model, the resend runs included. Each mistake is run first on the pick's way after `unknown` (rechain: the thirteen worlds and the live runs); one not caught there is run on the resend runs too. So the rate is given both ways.

| | kag-c0 |
|---|---|
| pairs run | 50 |
| caught on the pick's way | 27 (54.0 %) |
| caught on any run | 33 (66.0 %) |

The bar is 85 % (DEV-03). On the pick's way: 54.0 %; on any run: 66.0 %.

952 runs of TLC, 2908 s of runs summed (the page allows 14400 s); 0 pairs not run in that time. m01, m03, m18, m19, m20, m22, m28, m29, m33, m40, m47, m49, m53, m57, m58, m59, m67, m68 are not live on kag-c0, so they are not run here.

### Stage 4 at a glance: kag-c0

The first catch per candidate: the property and the run. "-" means the line is not live for that candidate.

| id | rule | kag-c0 |
|---|---|---|
| m02 | `new:hand.stream` | Once, core |
| m04 | `new:hand.stream` | **not caught** |
| m05 | `slot-sequence.1` | SlotSeq, core |
| m06 | `stream-numbers.4` | Once, other |
| m07 | `stream-numbers.4` | NoFalseSkip, core |
| m08 | `stream-numbers.4` | NoStuck, core |
| m09 | `stream-numbers.4` | Once, other |
| m10 | `stream-numbers.4` | Once, other |
| m11 | `stream-numbers.7` | NoStuck, rs-loss (resend) |
| m12 | `writer-judging.10` | OkTrue, core |
| m13 | `writer-judging.10` | **not caught** |
| m14 | `writer-judging.10` | **not caught** |
| m15 | `stream-numbers.2` | NoStuck, pipe |
| m16 | `stream-numbers.2` | NoStuck, core |
| m17 | `stream-numbers.1` | NoStuck, nest |
| m21 | `stream-numbers.1` | O1Def, core |
| m23 | `stream-numbers.2` | NoFalseSkip, core |
| m24 | `stream-numbers.2` | CanFinish, live |
| m25 | `client-sessions.1` | NoFalseSkip, retry |
| m26 | `client-sessions.1` | **not caught** |
| m27 | `new:call.busy` | **not caught** |
| m30 | `stream-numbers.8` | OkTrue, rs-crash (resend) |
| m31 | `stream-numbers.8` | NoFalseSkip, other |
| m32 | `stream-numbers.8` | **not caught** |
| m34 | `new:call.table` | NoStuck, rs-crash (resend) |
| m35 | `stream-numbers.5` | Once, core |
| m36 | `new:call.take` | InOrder, core |
| m37 | `stream-numbers.6` | NoFalseSkip, core |
| m38 | `route-smart.2` | **not caught** |
| m39 | `route-forward.1` | **not caught** |
| m41 | `writer-judging.3` | NoStuck, pipe |
| m42 | `client-sessions.14` | **not caught** |
| m43 | `client-sessions.14` | **not caught** |
| m44 | `client-sessions.7` | **not caught** |
| m45 | `writer-judging.2` | **not caught** |
| m46 | `client-sessions.1` | **not caught** |
| m48 | `new:hand.stream` | OkTrue, core |
| m50 | `writer-judging.3` | NoStuck, nest |
| m51 | `writer-judging.3` | NoStuck, nest |
| m52 | `new:retry.number` | O1Def, retry |
| m54 | `writer-judging.5` | NoStuck, rs-crash (resend) |
| m55 | `new:retry.number` | O1Def, retry |
| m56 | `new:retry.number` | NoStuck, retry |
| m60 | `stream-numbers.8` | OkTrue, rs-crash (resend) |
| m61 | `stream-numbers.8` | **not caught** |
| m62 | `stream-numbers.8` | OkTrue, rs-crash (resend) |
| m63 | `new:call.busy` | **not caught** |
| m64 | `new:call.table && new:call.table` | **not caught** |
| m65 | `writer-judging.10` | OkTrue, nest |
| m66 | `writer-judging.10` | **not caught** |

### Each mistake not caught on the pick's way, explained: kag-c0

Classes, as P5 and models/slot-move explain theirs: *equivalent* (no behaviour a property can see differs), *dead on these worlds* (the line acts only in a state no world reaches; the world that would reach it is named), *bound* (a world has the ingredients, but a constant is too small), *the property does not look* (the harm is real, but no required property reads it), *model gap* (fixed, or open), *covered by a rule not written* (only a rule that counts.md leaves unwritten hides it; with that rule off, as kag-c0 would be built, a required property catches it). A mistake caught on a resend run counts as caught on any run; its row still says why the pick's way does not see it.

| id | candidate | the mistake | caught on a resend run | class | why |
|---|---|---|---|---|---|
| m04 | kag-c0 | read the wrong place: a run's ask to another group goes in the session's stream | no | dead on these worlds | As for ka-c1: same counts on 32 runs; on rs-other the two runs share W's stream (231,404 to 233,892 states) and nothing fails. A script where W also writes to g1 would reach it. |
| m11 | kag-c0 | flip <= to <: a copy at the mark is refused gap, not answered as a repeat | NoStuck on rs-loss (66768 distinct states) | caught on a resend run | Caught by NoStuck on rs-loss. As for ka-c1: on the pick's way the line acts on 16 of the 30 runs, but only a write's copy meets the mark there, and its answer comes from its committed entry. |
| m13 | kag-c0 | a call answers once its take or end record is appended, not committed | no | equivalent | As for ka-c1: the line above covers the take record. Same counts on all 33 runs. |
| m14 | kag-c0 | a call answers once its record in the other group is appended, not committed | no | equivalent | As for ka-c1. Same counts on all 33 runs. |
| m26 | kag-c0 | drop the copy number from recv.latest | no | equivalent | As for ka-c1: an older copy gets an answer its newest copy could get then, busy included (sent again, like gap). It acts on dup, rs-crash and rs-other (dup 32,766 to 35,412 states), and nothing fails. |
| m27 | kag-c0 | drop the guard: busy or hold behind another writer's call | no | dead on these worlds | A live run makes busy refuse an ask of any writer to its partition, not only of its own writer. It acts on nest-pipe and nest-cross (14,217 to 12,333 and 256,326 to 43,373 states), where a nested ask waits behind a run that does not wait for it, and nothing fails. The harm is a stall: a nested ask refused busy behind a run that waits for it, directly or through other runs. The guard that is left compares the run's number with the ask's, numbers of two streams. In every script each nested ask holds 1, and so does the run on its partition that would wait for it: the run of W's first call (Nest's ask 2, NestPipe's ask 3, Chain's ask 3, NestCross's ask 4). So the number test hides the stall. A script where W makes an ask before the outer call reaches it (scratch WNest): NoStuck fails (11 states, with no fault and with one leader change), while every required property and O1Def hold unplanted there (70 and 3,448 states). The same in scratch WNestCross: the two outer calls each wait for a nested ask that is refused busy behind the other; NoStuck fails (17 states, with no fault and with one leader change), while every required property and O1Def hold unplanted (2,717 and 1,156,284 states). |
| m30 | kag-c0 | a kept answer given before the run's records commit | OkTrue on rs-crash (3430 distinct states) | caught on a resend run | Caught by OkTrue on rs-crash. As for ka-c1: same counts on all 30 runs of the pick's way. |
| m32 | kag-c0 | a repeat with no record answered ok | no | dead on these worlds | As for ka-c1. Same counts on all 33 runs. |
| m34 | kag-c0 | drop the update: the table does not note the copy that waits | NoStuck on rs-crash (16375 distinct states) | caught on a resend run | Caught by NoStuck on rs-crash. As for ka-c1: same counts on the 30 runs of the pick's way. |
| m38 | kag-c0 | a call's earlier copy stays in flight when it is sent again | no | covered by a rule not written | As for ka-c1. In the model the take record and the table of running calls cover for it, and nothing fails (dup 32,766 to 92,813 states; it also acts on rs-crash and rs-other). As kag-c0 would be built (the table and the reading of skipped off), OkTrue fails on dup (6 states): the newer copy meets the committed take record while the run is live, is told skipped, read as ok, and the call is told ok before its run made any step. |
| m39 | kag-c0 | drop the guard: a call is sent again after a leader took it | no | covered by a rule not written | As for ka-c1: in the model nothing fails (dup 32,766 to 95,235 states); as kag-c0 would be built, OkTrue fails on dup (6 states). |
| m42 | kag-c0 | drop the guard: a relay forwards a call's copy twice | no | covered by a rule not written | As for ka-c1: in the model nothing fails (dup 32,766 to 57,672 states); as kag-c0 would be built, OkTrue fails on dup (5 states). |
| m43 | kag-c0 | drop the guard: a write's copy forwarded twice where a first send may be refused outside the log | no | property does not look | As for ka-c1: never acts on the 33 runs; with MaxDup 1 beside the door the required properties hold (49,420 and 197,701 states) and DoorTrue fails (13 and 8 states). |
| m44 | kag-c0 | weaken first.only: a copy sent again may be refused outside the log | no | property does not look | As for ka-c1: DoorTrue fails on revive (9 states, 4,260 distinct) and holds unplanted there (39,394); it acts on loss, revive and rs-loss, and no required property fails. |
| m45 | kag-c0 | a refusal outside the log answered before its log end commits | no | model gap, open | As for ka-c1. It acts on loss, revive and rs-loss (loss 10,325 to 10,622 states), nothing fails, and DoorTrue still holds on all three. |
| m46 | kag-c0 | drop recv.latest from the refusal's answer | no | property does not look | As for ka-c1: never acts on the 33 runs; with C 2 beside the door the required properties hold (459,509 states) and DoorTrue fails (7 states). |
| m54 | kag-c0 | drop the guard: the leader's live runs (the table, busy, hold) keep the runs of an earlier term | NoStuck on rs-crash (14665 distinct states) | caught on a resend run | Caught by NoStuck on rs-crash. On the pick's way it acts on 22 of the 30 runs: a stale run in the leader's live runs also makes busy refuse a later ask to its partition. But a stale run's handler goes on and ends, and the ask is sent again then, so it only waits longer. Its resend catch goes through the table: the resent copy waits there on the stale run, which never answers. So as kag-c0 would be built (no table) it is caught on no run. |
| m60 | kag-c0 | drop the guard: a call's answer is kept across a leader change | OkTrue on rs-crash (14094 distinct states) | caught on a resend run | Caught by OkTrue on rs-crash. As for ka-c1: same counts on the 30 runs of the pick's way. |
| m61 | kag-c0 | drop the kept answer: a repeat of a call that ended in this term is answered from its record | no | property does not look | As for ka-c1: NoLostOk fails on rs-crash and rs-loss (12 and 13 states) and holds unplanted (98,016 and 81,890 states). |
| m62 | kag-c0 | read the wrong place: a repeat whose record is a take or end record is answered ok, as a write's is | OkTrue on rs-crash (1520 distinct states) | caught on a resend run | Caught by OkTrue on rs-crash. As for ka-c1: same counts on the 30 runs of the pick's way. |
| m63 | kag-c0 | flip > to >=: a repeat at the mark is refused busy while a run is live | no | equivalent | A copy at the mark is refused busy while a run of its writer to its partition is live. Never acts: same counts on all 33 runs. Under K-a a run's take record puts its stream's mark at or above the run's number, and a stream's asks are taken in number order. So a copy at the mark with another number is a repeat of an ask taken while that run was live, which busy allows only to another partition; it never meets a live run of its own partition. |
| m64 | kag-c0 | drop the guard: a copy of the call with another number waits on the run | no | bound | The table's lookup by call alone. Under kag-c0 busy is tested first: a retry's copy, which has a new number, is refused busy while the call's old run is live, so it does not reach the lookup. What still reaches it is a late copy of the call's old number while the retry runs. The mistake matches it to the retry's run and notes its copy number there. In retry (C 1) every copy is copy 1, so the note does not change: it acts on retry and retry-live (15,423 to 16,191 states) and nothing fails. With C 2 the note changes (scratch: retry with C 2, where every required property and O1Def hold unplanted, 367,290 states): the old number's copy 2 lands while the retry, its copy 1, runs; the run now notes copy 2, so the next leader change does not tell the call unknown, and the call may not be sent again: NoStuck fails (15 states). With busy off too (s19), NoStuck fails on retry itself (14 states), while s19 alone passes there (80,295). For ka-c1 the mistake is caught (NoStuck on retry). |
| m66 | kag-c0 | drop the guard: a retried call answers ok from the run of its old number | no | property does not look | As for ka-c1: OkOwnNumber fails on retry (11 states) and holds unplanted (15,423). |

23 pairs are not caught on the pick's way; 6 of them are caught on a resend run, and 17 on no run. By class: caught on a resend run 6; property does not look 5; equivalent 4; dead on these worlds 3; covered by a rule not written 3; model gap, open 1; bound 1.

For the record only (the bar counts every pair): leaving out the 4 equivalent ones, which no property can tell apart in the model as run, 33 of 46 are caught on any run (71.7 %).

### Every pair: kag-c0

| id | candidate | rule | the mistake | caught by | runs |
|---|---|---|---|---|---|
| m02 | kag-c0 | `new:hand.stream` | a hand-in numbered from the commit index, not the log end | Once on core (78 distinct states, trace of 8 states) | 2, 3 s |
| m04 | kag-c0 | `new:hand.stream` | read the wrong place: a run's ask to another group goes in the session's stream | **not caught** | 33, 94 s |
| m05 | kag-c0 | `slot-sequence.1` | a record stamped one slot position short | SlotSeq on core (11 distinct states, trace of 4 states) | 2, 2 s |
| m06 | kag-c0 | `stream-numbers.4` | the mark read from committed entries only, not the log end | Once on other (1640 distinct states, trace of 15 states) | 8, 8 s |
| m07 | kag-c0 | `stream-numbers.4` | drop the guard "the number before is at or below the mark" | NoFalseSkip on core (34 distinct states, trace of 5 states) | 2, 2 s |
| m08 | kag-c0 | `stream-numbers.4` | flip <= to < | NoStuck on core (7 distinct states, trace of 5 states) | 2, 2 s |
| m09 | kag-c0 | `stream-numbers.4` | drop the guard "the number is above the mark" | Once on other (1588 distinct states, trace of 15 states) | 8, 8 s |
| m10 | kag-c0 | `stream-numbers.4` | flip < to <= | Once on other (1588 distinct states, trace of 15 states) | 8, 8 s |
| m11 | kag-c0 | `stream-numbers.7` | flip <= to <: a copy at the mark is refused gap, not answered as a repeat | not on the pick's way; on a resend run: NoStuck on rs-loss (66768 distinct states) | 32, 79 s |
| m12 | kag-c0 | `writer-judging.10` | read the wrong place: a call answers without waiting for its records in its own group | OkTrue on core (54 distinct states, trace of 8 states) | 2, 2 s |
| m13 | kag-c0 | `writer-judging.10` | a call answers once its take or end record is appended, not committed | **not caught** | 33, 99 s |
| m14 | kag-c0 | `writer-judging.10` | a call answers once its record in the other group is appended, not committed | **not caught** | 33, 115 s |
| m15 | kag-c0 | `stream-numbers.2` | drop the guard: a copy names a hole as its number before | NoStuck on pipe (360 distinct states, trace of 9 states) | 6, 6 s |
| m16 | kag-c0 | `stream-numbers.2` | the number before may be the ask's own number | NoStuck on core (7 distinct states, trace of 5 states) | 2, 2 s |
| m17 | kag-c0 | `stream-numbers.1` | read the wrong place: the next number counted over every stream | NoStuck on nest (41 distinct states, trace of 7 states) | 4, 4 s |
| m21 | kag-c0 | `stream-numbers.1` | drop the guard: C0 sends root asks out of the order made | O1Def on core (130 distinct states, trace of 13 states) | 1, 1 s |
| m23 | kag-c0 | `stream-numbers.2` | a copy names nothing before it | NoFalseSkip on core (70 distinct states, trace of 5 states) | 2, 2 s |
| m24 | kag-c0 | `stream-numbers.2` | a copy names the number just below its own, even a hole | CanFinish on live (229 of 2054 judged states cannot finish) | 27, 64 s |
| m25 | kag-c0 | `client-sessions.1` | drop the number from recv.latest: a late copy of an old number answers the ask | NoFalseSkip on retry (666 distinct states, trace of 7 states) | 24, 42 s |
| m26 | kag-c0 | `client-sessions.1` | drop the copy number from recv.latest | **not caught** | 33, 110 s |
| m27 | kag-c0 | `new:call.busy` | drop the guard: busy or hold behind another writer's call | **not caught** | 33, 82 s |
| m30 | kag-c0 | `stream-numbers.8` | a kept answer given before the run's records commit | not on the pick's way; on a resend run: OkTrue on rs-crash (3430 distinct states) | 31, 93 s |
| m31 | kag-c0 | `stream-numbers.8` | a repeat whose record is only in the tail is answered at once | NoFalseSkip on other (1024 distinct states, trace of 11 states) | 8, 8 s |
| m32 | kag-c0 | `stream-numbers.8` | a repeat with no record answered ok | **not caught** | 33, 127 s |
| m34 | kag-c0 | `new:call.table` | drop the update: the table does not note the copy that waits | not on the pick's way; on a resend run: NoStuck on rs-crash (16375 distinct states) | 31, 92 s |
| m35 | kag-c0 | `stream-numbers.5` | a write's entry does not raise the mark to its number | Once on core (81 distinct states, trace of 12 states) | 2, 2 s |
| m36 | kag-c0 | `new:call.take` | the take record does not raise the mark to the call's number | InOrder on core (11 distinct states, trace of 5 states) | 2, 2 s |
| m37 | kag-c0 | `stream-numbers.6` | read the wrong place: a copy past a gap is answered as a repeat | NoFalseSkip on core (24 distinct states, trace of 4 states) | 2, 2 s |
| m38 | kag-c0 | `route-smart.2` | a call's earlier copy stays in flight when it is sent again | **not caught** | 33, 156 s |
| m39 | kag-c0 | `route-forward.1` | drop the guard: a call is sent again after a leader took it | **not caught** | 33, 144 s |
| m41 | kag-c0 | `writer-judging.3` | drop the update: told unknown, with no rechain, resend or retry after it | NoStuck on pipe (352 distinct states, trace of 9 states) | 6, 6 s |
| m42 | kag-c0 | `client-sessions.14` | drop the guard: a relay forwards a call's copy twice | **not caught** | 33, 125 s |
| m43 | kag-c0 | `client-sessions.14` | drop the guard: a write's copy forwarded twice where a first send may be refused outside the log | **not caught** | 33, 117 s |
| m44 | kag-c0 | `client-sessions.7` | weaken first.only: a copy sent again may be refused outside the log | **not caught** | 33, 124 s |
| m45 | kag-c0 | `writer-judging.2` | a refusal outside the log answered before its log end commits | **not caught** | 33, 116 s |
| m46 | kag-c0 | `client-sessions.1` | drop recv.latest from the refusal's answer | **not caught** | 33, 121 s |
| m48 | kag-c0 | `new:hand.stream` | read the wrong place: a hand-in's record names no run | OkTrue on core (48 distinct states, trace of 8 states) | 2, 2 s |
| m50 | kag-c0 | `writer-judging.3` | flip: the calls that wait are not the ones a leader change tells unknown | NoStuck on nest (73 distinct states, trace of 9 states) | 4, 4 s |
| m51 | kag-c0 | `writer-judging.3` | drop the update: a leader change tells no call unknown | NoStuck on nest (61 distinct states, trace of 9 states) | 4, 4 s |
| m52 | kag-c0 | `new:retry.number` | read the wrong place: a retry counts as made at its call's place, so it may go before the asks made after the call | O1Def on retry (17304 distinct states, trace of 13 states) | 23, 51 s |
| m54 | kag-c0 | `writer-judging.5` | drop the guard: the leader's live runs (the table, busy, hold) keep the runs of an earlier term | not on the pick's way; on a resend run: NoStuck on rs-crash (14665 distinct states) | 31, 96 s |
| m55 | kag-c0 | `new:retry.number` | the retry keeps the call's old number, which is made a hole all the same | O1Def on retry (7298 distinct states, trace of 12 states) | 23, 55 s |
| m56 | kag-c0 | `new:retry.number` | the retry takes a new number, but the call's old number is not made a hole | NoStuck on retry (5227 distinct states, trace of 12 states) | 24, 55 s |
| m60 | kag-c0 | `stream-numbers.8` | drop the guard: a call's answer is kept across a leader change | not on the pick's way; on a resend run: OkTrue on rs-crash (14094 distinct states) | 31, 96 s |
| m61 | kag-c0 | `stream-numbers.8` | drop the kept answer: a repeat of a call that ended in this term is answered from its record | **not caught** | 33, 116 s |
| m62 | kag-c0 | `stream-numbers.8` | read the wrong place: a repeat whose record is a take or end record is answered ok, as a write's is | not on the pick's way; on a resend run: OkTrue on rs-crash (1520 distinct states) | 31, 93 s |
| m63 | kag-c0 | `new:call.busy` | flip > to >=: a repeat at the mark is refused busy while a run is live | **not caught** | 33, 123 s |
| m64 | kag-c0 | `new:call.table && new:call.table` | drop the guard: a copy of the call with another number waits on the run | **not caught** | 33, 119 s |
| m65 | kag-c0 | `writer-judging.10` | drop the guard: a call answers ok from a run of an earlier term | OkTrue on nest (304 distinct states, trace of 12 states) | 4, 4 s |
| m66 | kag-c0 | `writer-judging.10` | drop the guard: a retried call answers ok from the run of its old number | **not caught** | 33, 120 s |

## Found again on the unplanted model

Where a run of stage 2 stopped at its first failing property, the others were run again without it.

| candidate and run | holds unplanted | how |
|---|---|---|
| kbg-c0 rs-crash | Once InOrder SlotSeq OkTrue NoFalseSkip NoStuck | run again; fails: OneRun |
| kbg-c0 rs-loss | Once InOrder SlotSeq OkTrue NoFalseSkip NoStuck | run again; fails: OneRun |
| kbg-c0 rs-other | Once InOrder SlotSeq OkTrue NoFalseSkip NoStuck | run again; fails: OneRun |
| kbg-c1 rs-crash | Once InOrder SlotSeq OkTrue NoFalseSkip NoStuck | run again; fails: OneRun |
| kbg-c1 rs-loss | Once InOrder SlotSeq OkTrue NoFalseSkip NoStuck | run again; fails: OneRun |
| kbg-c1 rs-other | Once InOrder SlotSeq OkTrue NoFalseSkip NoStuck | run again; fails: OneRun |
| kbh-c0 rs-crash | Once InOrder SlotSeq OkTrue NoFalseSkip NoStuck | run again; fails: OneRun |
| kbh-c0 rs-loss | Once InOrder SlotSeq OkTrue NoFalseSkip NoStuck | run again; fails: OneRun |
| kbh-c0 rs-other | Once InOrder SlotSeq OkTrue NoFalseSkip NoStuck | run again; fails: OneRun |
| kbh-c1 rs-crash | Once InOrder SlotSeq OkTrue NoFalseSkip NoStuck | run again; fails: OneRun |
| kbh-c1 rs-loss | Once InOrder SlotSeq OkTrue NoFalseSkip NoStuck | run again; fails: OneRun |
| kbh-c1 rs-other | Once InOrder SlotSeq OkTrue NoFalseSkip NoStuck | run again; fails: OneRun |

## Stage 3 at a glance on kag-c0b, kag-c0r

The owed run (README, "The owed run"), on the changed model: `kag-c0b` is `kag-c0` as built, `kag-c0r` as run. The first catch of each named plant and need probe per frame: the property and the run. "-" means it does not apply; "n/a" that it does not apply in that frame, by the reading fixed before the run (below). A catch on a resend run is outside the pick's way after `unknown`; as built no resend run is run.

| id | kind | kag-c0b | kag-c0r |
|---|---|---|---|
| s01 | plant | NoStuck, pipe | NoStuck, pipe |
| s02 | plant | NoFalseSkip, loss | NoFalseSkip, loss |
| s03 | plant | InOrder, core | InOrder, core |
| s04 | plant | OkTrue, core | OkTrue, core |
| s05 | plant | OkTrue, retry (widened row) | CanFinish, retry-live |
| s06 | need | n/a | not caught |
| s07 | plant | O1Def, loss | O1Def, loss |
| s09 | plant | NoStuck, nest-pipe | NoStuck, nest-pipe |
| s10 | plant | OkTrue, other (widened row) | NoFalseSkip, rs-crash |
| s13 | plant | NoStuck, nest | NoStuck, nest |
| s14 | plant | Once, pipe | Once, pipe |
| s15 | plant | OkTrue, core | OkTrue, core |
| s17 | need | OkTrue, dup | not caught |
| s17s06 | need | n/a | NoFalseSkip, dup |
| s17s18 | need | n/a | OkTrue, dup |
| s18 | need | n/a | not caught |
| s19 | plant | O1Def, core | O1Def, core |

## Named stream plants (stage 3) on kag-c0b, kag-c0r: 24 of 24 caught

As built (`kag-c0b`), each named plant that applies must be caught by its row on a judged run; the rows of s05 and s10 are read with `OkTrue` added, as built only (marked widened). As run (`kag-c0r`), the record's rules hold, unwidened. One not caught means the model is too weak (the reading).

| id | candidate | rule | the mistake | its row | caught by | runs |
|---|---|---|---|---|---|---|
| s01 | kag-c0b | `new:number.rechain` | no rechain: after unknown the call's number is not a hole, so the next ask names it | NoStuck CanFinish | NoStuck on pipe (333 distinct states, trace of 9 states) | 3, 3 s |
| s01 | kag-c0r | `new:number.rechain` | no rechain: after unknown the call's number is not a hole, so the next ask names it | NoStuck CanFinish | NoStuck on pipe (344 distinct states, trace of 9 states) | 3, 6 s |
| s02 | kag-c0b | `new:number.rechain` | rechain names one number too far back: the number before the call becomes a hole too | NoFalseSkip InOrder | NoFalseSkip on loss (545 distinct states, trace of 7 states) | 7, 9 s |
| s02 | kag-c0r | `new:number.rechain` | rechain names one number too far back: the number before the call becomes a hole too | NoFalseSkip InOrder | NoFalseSkip on loss (360 distinct states, trace of 7 states) | 7, 17 s |
| s03 | kag-c0b | `new:call.take` | the number kept only in memory: the mark moves with no take record (K-a forms) or no end record (K-b forms, new:call.end on the same line) | InOrder OneRun NoFalseSkip | InOrder on core (60 distinct states, trace of 12 states) | 1, 1 s |
| s03 | kag-c0r | `new:call.take` | the number kept only in memory: the mark moves with no take record (K-a forms) or no end record (K-b forms, new:call.end on the same line) | InOrder OneRun NoFalseSkip | InOrder on core (57 distinct states, trace of 11 states) | 1, 2 s |
| s04 | kag-c0b | `new:hand.stream` | a hand-in carries the call's stream and number and is judged by the take rule: a repeat, dropped | OkTrue | OkTrue on core (47 distinct states, trace of 9 states) | 1, 1 s |
| s04 | kag-c0r | `new:hand.stream` | a hand-in carries the call's stream and number and is judged by the take rule: a repeat, dropped | OkTrue | OkTrue on core (45 distinct states, trace of 8 states) | 1, 2 s |
| s05 | kag-c0b | `new:retry.number` | a retry reuses the call's number: its first send takes the call's old number, which is not made a hole | CanFinish OneRunPerNumber (widened as built: OkTrue) | OkTrue on retry (680 distinct states, trace of 8 states) | 1, 1 s |
| s05 | kag-c0r | `new:retry.number` | a retry reuses the call's number: its first send takes the call's old number, which is not made a hole | CanFinish OneRunPerNumber | CanFinish on retry-live (2248 of 4960 judged states cannot finish) | 2, 11 s |
| s07 | kag-c0b | `new:hand.late` | a stale run's hand-ins are judged by a later leader | OneRun O1Def | O1Def on loss (6412 distinct states, trace of 12 states) | 13, 19 s |
| s07 | kag-c0r | `new:hand.late` | a stale run's hand-ins are judged by a later leader | OneRun O1Def | O1Def on loss (6540 distinct states, trace of 12 states) | 13, 32 s |
| s09 | kag-c0b | `new:run.stream` | the first form: a run's asks go in the session's stream and pass a wait or hold only if made inside the waiting call's own handler | NoStuck NestDone | NoStuck on nest-pipe (943 distinct states, trace of 11 states) | 2, 2 s |
| s09 | kag-c0r | `new:run.stream` | the first form: a run's asks go in the session's stream and pass a wait or hold only if made inside the waiting call's own handler | NoStuck NestDone | NoStuck on nest-pipe (481 distinct states, trace of 12 states) | 2, 4 s |
| s10 | kag-c0b | `stream-numbers.8` | a repeat answered from an entry that has not committed | NoFalseSkip (widened as built: OkTrue) | OkTrue on other (1078 distinct states, trace of 11 states) | 4, 4 s |
| s10 | kag-c0r | `stream-numbers.8` | a repeat answered from an entry that has not committed | NoFalseSkip | NoFalseSkip on rs-crash (515 distinct states, trace of 7 states) | 22, 222 s |
| s13 | kag-c0b | `new:run.stream` | no run stream and no exemption: a run's asks go in the session's stream | NoStuck NestDone | NoStuck on nest (66 distinct states, trace of 7 states) | 1, 1 s |
| s13 | kag-c0r | `new:run.stream` | no run stream and no exemption: a run's asks go in the session's stream | NoStuck NestDone | NoStuck on nest (62 distinct states, trace of 7 states) | 1, 1 s |
| s14 | kag-c0b | `new:hand.stream` | the slot leader's stream numbered by a counter that starts again at each term | Once | Once on pipe (917 distinct states, trace of 12 states) | 3, 4 s |
| s14 | kag-c0r | `new:hand.stream` | the slot leader's stream numbered by a counter that starts again at each term | Once | Once on pipe (913 distinct states, trace of 12 states) | 3, 4 s |
| s15 | kag-c0b | `writer-judging.10` | a call answered at its handler's end, before its records commit | OkTrue | OkTrue on core (45 distinct states, trace of 8 states) | 1, 1 s |
| s15 | kag-c0r | `writer-judging.10` | a call answered at its handler's end, before its records commit | OkTrue | OkTrue on core (42 distinct states, trace of 7 states) | 1, 1 s |
| s19 | kag-c0b | `new:call.busy` | no busy: a later ask is taken while the run is live | O1Def | O1Def on core (118 distinct states, trace of 13 states) | 1, 1 s |
| s19 | kag-c0r | `new:call.busy` | no busy: a later ask is taken while the run is live | O1Def | O1Def on core (118 distinct states, trace of 13 states) | 1, 2 s |

## Need probes (stage 3) on kag-c0b, kag-c0r: 3 of 6 caught (4 more n/a)

As built, s17 must be caught, and s06, s18, s17s06 and s17s18 do not apply: the frame already switches their rules off. As run, as in the record: a catch on the pick's way after `unknown` (the 21 worlds with rechain and the live runs) counts; runs outside that way are for the record only.

| id | candidate | rule | the mistake | its row | caught by | runs |
|---|---|---|---|---|---|---|
| s06 | kag-c0r | `new:call.table` | the table of running calls: a copy of a running call is judged as if no run were live | safety | **not caught**; for the record, outside the pick's way: NoFalseSkip on rs-crash (636 distinct states) | 26, 306 s |
| s17 | kag-c0b | `route-forward.1` | the relay's unknown: a call may be sent again after a leader took it, as a relay that answered retry would cause (world dup) | safety | OkTrue on dup (225 distinct states, trace of 6 states) | 1, 1 s |
| s17 | kag-c0r | `route-forward.1` | the relay's unknown: a call may be sent again after a leader took it, as a relay that answered retry would cause (world dup) | safety | **not caught** | 3, 115 s |
| s17s06 | kag-c0r | `route-forward.1 && new:call.table` | the relay's unknown and the table of running calls, both off (world dup) | safety | NoFalseSkip on dup (256 distinct states, trace of 6 states) | 1, 1 s |
| s17s18 | kag-c0r | `route-forward.1 && new:call.skip` | the relay's unknown off, and skipped on a call read as ok (world dup) | safety | OkTrue on dup (596 distinct states, trace of 7 states) | 1, 1 s |
| s18 | kag-c0r | `new:call.skip` | the caller reads skipped on a call as ok | OkTrue | **not caught**; for the record, outside the pick's way: OkTrue on rs-crash (1542 distinct states) | 22, 136 s |

Not applied, by the reading fixed before the run (README, "The owed run", section 1):

- s06 on kag-c0b: the frame as built already switches this rule off.
- s17s06 on kag-c0b: the frame as built already switches this rule off.
- s17s18 on kag-c0b: the frame as built already switches this rule off.
- s18 on kag-c0b: the frame as built already switches this rule off.

## One-line mistakes (stage 4) on kag-c0b: 37 of 50 caught on the pick's way, 37 of 50 on any run

The owed run, as built (judged): `kag-c0` with the rules slice 1 writes, the table of running calls off and a call's `skipped` read as `ok` (README, "The owed run", section 1). The judged runs: the 13 worlds and the 8 new worlds with rechain (the pick's way after `unknown`), each with every safety property and the five; their `O1Def` runs; and the 4 live runs. The resend runs are not run. A pair is caught when a property of its row fails on a judged run where it holds unplanted (E13). The pairs that do not apply in this frame are listed below, with why. Equivalent pairs count in.

| | kag-c0b |
|---|---|
| pairs run | 50 |
| caught on the pick's way | 37 (74.0 %) |
| caught on any run | 37 (74.0 %) |

The bar is 85 % (DEV-03). On the pick's way: 74.0 %; on any run: 74.0 %.

The pass line, fixed before the run (README, "The owed run", section 1): 43 of 50 pairs caught on the judged runs. A pair not run in the time counts as not caught. Here: 37 (short by 6).

Caught by a direct check (DoorRests; README, "The owed run", section 1), marked so below: m45. Without those catches: 36 of 50 on the pick's way (72.0 %), 36 of 50 on any run (72.0 %).

1042 runs of TLC, 7552 s of runs summed (the page allows 14400 s); 0 pairs not run in that time. m01, m03, m18, m19, m20, m22, m28, m29, m33, m40, m47, m49, m53, m57, m58, m59, m67, m68 are not live on kag-c0b, so they are not run here.

Not applied in this frame, by the reading fixed before the run (README, "The owed run", section 1); they are not run and not counted:

- m34 on kag-c0b: its line is a table line (new:call.table), which the frame as built switches off: not part of kag-c0 as slice 1 builds it (README, The owed run, section 1).
- m64 on kag-c0b: its line is a table line (new:call.table), which the frame as built switches off: not part of kag-c0 as slice 1 builds it (README, The owed run, section 1).

### Stage 4 at a glance: kag-c0b

The first catch per candidate: the property and the run. "-" means the line is not live for that candidate.

| id | rule | kag-c0b |
|---|---|---|
| m02 | `new:hand.stream` | Once, core |
| m04 | `new:hand.stream` | **not caught** |
| m05 | `slot-sequence.1` | SlotSeq, core |
| m06 | `stream-numbers.4` | Once, other |
| m07 | `stream-numbers.4` | OkTrue, core |
| m08 | `stream-numbers.4` | NoStuck, core |
| m09 | `stream-numbers.4` | Once, other |
| m10 | `stream-numbers.4` | Once, other |
| m11 | `stream-numbers.7` | NoStuck, other |
| m12 | `writer-judging.10` | OkTrue, core |
| m13 | `writer-judging.10` | **not caught** |
| m14 | `writer-judging.10` | **not caught** |
| m15 | `stream-numbers.2` | NoStuck, pipe |
| m16 | `stream-numbers.2` | NoStuck, core |
| m17 | `stream-numbers.1` | NoStuck, nest |
| m21 | `stream-numbers.1` | O1Def, core |
| m23 | `stream-numbers.2` | OkTrue, core |
| m24 | `stream-numbers.2` | CanFinish, live |
| m25 | `client-sessions.1` | OkTrue, retry |
| m26 | `client-sessions.1` | **not caught** |
| m27 | `new:call.busy` | NoStuck, wnest |
| m30 | `stream-numbers.8` | **not caught** |
| m31 | `stream-numbers.8` | NoFalseSkip, other |
| m32 | `stream-numbers.8` | **not caught** |
| m35 | `stream-numbers.5` | Once, core |
| m36 | `new:call.take` | InOrder, core |
| m37 | `stream-numbers.6` | NoFalseSkip, core |
| m38 | `route-smart.2` | OkTrue, dup |
| m39 | `route-forward.1` | OkTrue, dup |
| m41 | `writer-judging.3` | NoStuck, pipe |
| m42 | `client-sessions.14` | OkTrue, dup |
| m43 | `client-sessions.14` | DoorTrue, loss-dup |
| m44 | `client-sessions.7` | DoorTrue, revive |
| m45 | `writer-judging.2` | DoorRests, loss (by a direct check) |
| m46 | `client-sessions.1` | DoorTrue, loss-c2 |
| m48 | `new:hand.stream` | OkTrue, core |
| m50 | `writer-judging.3` | NoStuck, nest |
| m51 | `writer-judging.3` | NoStuck, nest |
| m52 | `new:retry.number` | O1Def, retry |
| m54 | `writer-judging.5` | **not caught** |
| m55 | `new:retry.number` | O1Def, retry |
| m56 | `new:retry.number` | NoFalseSkipOwn, retry |
| m60 | `stream-numbers.8` | **not caught** |
| m61 | `stream-numbers.8` | **not caught** |
| m62 | `stream-numbers.8` | **not caught** |
| m63 | `new:call.busy` | **not caught** |
| m65 | `writer-judging.10` | OkTrue, nest |
| m66 | `writer-judging.10` | OkOwnNumber, retry |
| m69 | `client-sessions.1` | **not caught** |
| m70 | `client-sessions.1` | **not caught** |

### Each mistake not caught on the pick's way, explained: kag-c0b

Classes, as P5 and models/slot-move explain theirs: *equivalent* (no behaviour a property can see differs), *dead on these worlds* (the line acts only in a state no world reaches; the world that would reach it is named), *dead in slice 1's frame* (the line acts only in a state that no judged run of the frame reaches, though a run outside the frame shows it acting), *acts, no harm seen* (the line changes the states, and no required property fails), *bound* (a world has the ingredients, but a constant is too small), *the property does not look* (the harm is real, but no required property reads it), *model gap* (fixed, or open), *covered by a rule not written* (only a rule that counts.md leaves unwritten hides it; with that rule off, as built (`kag-c0b`), a required property catches it). No resend run is run in this frame.

| id | candidate | the mistake | caught on a resend run | class | why |
|---|---|---|---|---|---|
| m04 | kag-c0b | read the wrong place: a run's ask to another group goes in the session's stream | no | dead on these worlds | A run's ask to g1 goes in W's session stream, not the run's. Same counts and depth on all 46 runs of the frame. The record's note above is corrected here: a script alone cannot reach it. Its harm needs W's own asks to reach g1, so that they collide there with the run's. In this model a root ask always goes to g0 (Copy sets g to "g0"), and a stream's numbers, its holes and the number before are kept by stream alone, not by group (NextNum, Before, holes). A world that reaches it needs W's asks to g1 with all of these kept by group: a model past the page's scope ("What is modelled" keeps g1 for a handler's write). |
| m13 | kag-c0b | a call answers once its take or end record is appended, not committed | no | equivalent | As for ka-c1: the line above already asks every record of the run to be committed, and the take or end record carries the run's id. Same counts and depth on all 46 runs of the frame. |
| m14 | kag-c0b | a call answers once its record in the other group is appended, not committed | no | equivalent | As for ka-c1: the same line above covers every group, g1 included. Same counts and depth on all 46 runs of the frame. |
| m26 | kag-c0b | drop the copy number from recv.latest | no | acts, no harm seen | The record calls it equivalent. An older copy of a write may now be answered. Often it gets the answer its newest copy could get then. But a copy names its number before when it is sent (Copy), so an older copy sent before a hole was made can be refused gap while its newest copy would be taken (dup: a trace of 8 states, in both frames). That costs one more send: GapResend can fire at once, as the number before has changed. The record's sentence for this pair (kag-c0, from ka-c1) is corrected here. It acts on dup, loss-c2 and retry-c2 and their O1Def runs (dup 31,468 to 34,046, loss-c2 327,733 to 491,350, retry-c2 341,206 to 403,144 states), and nothing fails. So it is not equivalent by the owed run's test (same counts and depth on every judged run). |
| m30 | kag-c0b | a kept answer given before the run's records commit | no | dead in slice 1's frame | A kept answer is given only to a second copy of a call that ended in this term. Under rechain no copy of a running call reaches a leader again (L7). The reach checks for a second copy of a call (r-second, r-wait) are set on rs-crash, a resend run, and found there. Same counts and depth on all 46 runs of the frame. Outside it, the record frame's resend run rs-crash shows it acting: OkTrue catches it there (kag-c0r, 3,313 distinct states). |
| m32 | kag-c0b | a repeat with no record answered ok | no | dead on these worlds | As for ka-c1: a repeat with no record at all is answered ok, and the model keeps every record (floors are not modelled). Same counts and depth on all 46 runs of the frame. A world that reaches it needs floors, past the page's scope ("What is not modelled"). |
| m54 | kag-c0b | drop the guard: the leader's live runs (the table, busy, hold) keep the runs of an earlier term | no | acts, no harm seen | A stale run in the leader's live runs also makes busy refuse a later ask to its partition. It acts on 32 of the 42 safety and O1Def runs and on live and retry-live (pipe 1,021 to 922, dup 31,468 to 33,824, retry-c2 341,206 to 304,374 states), and nothing fails. A stale run's handler goes on and ends, and the ask is sent again then, so it only waits longer. The record caught it on a resend run through the table of running calls, which this frame switches off. |
| m60 | kag-c0b | drop the guard: a call's answer is kept across a leader change | no | dead in slice 1's frame | A repeat of a call after a leader change needs a second copy of the call, which under rechain never reaches a leader (L7). Same counts and depth on all 46 runs of the frame. Outside it, the record frame's resend run rs-crash shows it acting: OkTrue catches it there (kag-c0r, 13,069 distinct states). |
| m61 | kag-c0b | drop the kept answer: a repeat of a call that ended in this term is answered from its record | no | dead in slice 1's frame | The kept answer is dropped, so a repeat of a call that ended in this term is answered from its record. Like m30 it needs a second copy of the call (L7). Same counts and depth on all 46 runs of the frame. Outside it, the record frame's resend run rs-crash shows it acting: NoLostOk catches it there (kag-c0r, 23,437 distinct states). |
| m62 | kag-c0b | read the wrong place: a repeat whose record is a take or end record is answered ok, as a write's is | no | dead in slice 1's frame | A repeat whose record is a take or end record is answered ok, as a write's is. It needs a repeat of a call, which under rechain never reaches a leader (L7). Same counts on all 46 runs of the frame, and the same depth on 45: on O1Def nest-pipe the run reported depth 29 for the unplanted 27, with the same 42,749 states generated, and three reruns (one and two workers) gave 27. Outside it, the record frame's resend run rs-crash shows it acting: OkTrue catches it there (kag-c0r, 1,413 distinct states). |
| m63 | kag-c0b | flip > to >=: a repeat at the mark is refused busy while a run is live | no | equivalent | As for kag-c0: a copy at the mark is refused busy while a run of its writer to its partition is live, and under K-a such a copy is a repeat of an ask taken while that run was live, which busy allows only to another partition. Same counts on all 46 runs of the frame, and the same depth on 45: on O1Def part the run reported depth 19 for the unplanted 17, with the same 20,432 states generated, and three reruns (one and two workers) gave 17. By the record alone it fails the depth half of the test on that run; it is kept equivalent on its reason and on reruns made after the run. |
| m69 | kag-c0b | drop the guard: a write is told ok from its committed entry while its latest copy is still on its way | no | acts, no harm seen | A write is told ok from its committed entry while its latest copy is still on its way, as the record's model did. The ok is true, as its entry has committed. Only the answer to its latest copy is lost, and no required property reads which copy an answer answers. It acts on 13 of the 21 worlds, their O1Def runs, live and retry-live (loss 9,442 to 10,356, wnx-crash 1,044,408 to 1,156,284 states), and nothing fails. |
| m70 | kag-c0b | drop the guard: a write is told ok from its committed entry after its latest copy was refused gap | no | acts, no harm seen | A write is told ok from its committed entry after its latest copy was refused gap. As for m69, the ok is true and no required property reads which copy it answers. It acts on crash, revive, dup, revive-dup, loss-c2 and retry-c2 and their O1Def runs (crash 4,096 to 4,098, retry-c2 341,206 to 348,888 states), and nothing fails. |

13 pairs are not caught on the pick's way; 0 of them are caught on a resend run, and 13 on no run. By class: acts, no harm seen 4; dead in slice 1's frame 4; equivalent 3; dead on these worlds 2.

For the record only (the bar counts every pair): leaving out the 3 equivalent ones, which no property can tell apart in this frame, 37 of 47 are caught (78.7 %); 85 % of 47, rounded up, is 40.

### Every pair: kag-c0b

| id | candidate | rule | the mistake | caught by | runs |
|---|---|---|---|---|---|
| m02 | kag-c0b | `new:hand.stream` | a hand-in numbered from the commit index, not the log end | Once on core (89 distinct states, trace of 8 states) | 2, 2 s |
| m04 | kag-c0b | `new:hand.stream` | read the wrong place: a run's ask to another group goes in the session's stream | **not caught** | 46, 475 s |
| m05 | kag-c0b | `slot-sequence.1` | a record stamped one slot position short | SlotSeq on core (11 distinct states, trace of 4 states) | 2, 2 s |
| m06 | kag-c0b | `stream-numbers.4` | the mark read from committed entries only, not the log end | Once on other (1633 distinct states, trace of 16 states) | 8, 12 s |
| m07 | kag-c0b | `stream-numbers.4` | drop the guard "the number before is at or below the mark" | OkTrue on core (21 distinct states, trace of 5 states) | 2, 2 s |
| m08 | kag-c0b | `stream-numbers.4` | flip <= to < | NoStuck on core (7 distinct states, trace of 5 states) | 2, 2 s |
| m09 | kag-c0b | `stream-numbers.4` | drop the guard "the number is above the mark" | Once on other (1581 distinct states, trace of 15 states) | 8, 14 s |
| m10 | kag-c0b | `stream-numbers.4` | flip < to <= | Once on other (1574 distinct states, trace of 15 states) | 8, 13 s |
| m11 | kag-c0b | `stream-numbers.7` | flip <= to <: a copy at the mark is refused gap, not answered as a repeat | NoStuck on other (1591 distinct states, trace of 17 states) | 8, 13 s |
| m12 | kag-c0b | `writer-judging.10` | read the wrong place: a call answers without waiting for its records in its own group | OkTrue on core (53 distinct states, trace of 8 states) | 2, 3 s |
| m13 | kag-c0b | `writer-judging.10` | a call answers once its take or end record is appended, not committed | **not caught** | 46, 478 s |
| m14 | kag-c0b | `writer-judging.10` | a call answers once its record in the other group is appended, not committed | **not caught** | 46, 463 s |
| m15 | kag-c0b | `stream-numbers.2` | drop the guard: a copy names a hole as its number before | NoStuck on pipe (336 distinct states, trace of 9 states) | 6, 10 s |
| m16 | kag-c0b | `stream-numbers.2` | the number before may be the ask's own number | NoStuck on core (7 distinct states, trace of 5 states) | 2, 4 s |
| m17 | kag-c0b | `stream-numbers.1` | read the wrong place: the next number counted over every stream | NoStuck on nest (39 distinct states, trace of 7 states) | 4, 8 s |
| m21 | kag-c0b | `stream-numbers.1` | drop the guard: C0 sends root asks out of the order made | O1Def on core (126 distinct states, trace of 13 states) | 1, 2 s |
| m23 | kag-c0b | `stream-numbers.2` | a copy names nothing before it | OkTrue on core (22 distinct states, trace of 5 states) | 2, 4 s |
| m24 | kag-c0b | `stream-numbers.2` | a copy names the number just below its own, even a hole | CanFinish on live (229 of 2049 judged states cannot finish) | 43, 386 s |
| m25 | kag-c0b | `client-sessions.1` | drop the number from recv.latest: a late copy of an old number answers the ask | OkTrue on retry (804 distinct states, trace of 7 states) | 24, 72 s |
| m26 | kag-c0b | `client-sessions.1` | drop the copy number from recv.latest | **not caught** | 46, 509 s |
| m27 | kag-c0b | `new:call.busy` | drop the guard: busy or hold behind another writer's call | NoStuck on wnest (36 distinct states, trace of 11 states) | 28, 81 s |
| m30 | kag-c0b | `stream-numbers.8` | a kept answer given before the run's records commit | **not caught** | 46, 496 s |
| m31 | kag-c0b | `stream-numbers.8` | a repeat whose record is only in the tail is answered at once | NoFalseSkip on other (1019 distinct states, trace of 11 states) | 8, 20 s |
| m32 | kag-c0b | `stream-numbers.8` | a repeat with no record answered ok | **not caught** | 46, 495 s |
| m35 | kag-c0b | `stream-numbers.5` | a write's entry does not raise the mark to its number | Once on core (81 distinct states, trace of 12 states) | 2, 3 s |
| m36 | kag-c0b | `new:call.take` | the take record does not raise the mark to the call's number | InOrder on core (11 distinct states, trace of 5 states) | 2, 2 s |
| m37 | kag-c0b | `stream-numbers.6` | read the wrong place: a copy past a gap is answered as a repeat | NoFalseSkip on core (24 distinct states, trace of 4 states) | 2, 2 s |
| m38 | kag-c0b | `route-smart.2` | a call's earlier copy stays in flight when it is sent again | OkTrue on dup (366 distinct states, trace of 6 states) | 20, 50 s |
| m39 | kag-c0b | `route-forward.1` | drop the guard: a call is sent again after a leader took it | OkTrue on dup (244 distinct states, trace of 6 states) | 20, 47 s |
| m41 | kag-c0b | `writer-judging.3` | drop the update: told unknown, with no rechain, resend or retry after it | NoStuck on pipe (335 distinct states, trace of 9 states) | 6, 6 s |
| m42 | kag-c0b | `client-sessions.14` | drop the guard: a relay forwards a call's copy twice | OkTrue on dup (142 distinct states, trace of 6 states) | 20, 50 s |
| m43 | kag-c0b | `client-sessions.14` | drop the guard: a write's copy forwarded twice where a first send may be refused outside the log | DoorTrue on loss-dup (26160 distinct states, trace of 13 states) | 34, 130 s |
| m44 | kag-c0b | `client-sessions.7` | weaken first.only: a copy sent again may be refused outside the log | DoorTrue on revive (2483 distinct states, trace of 9 states) | 18, 41 s |
| m45 | kag-c0b | `writer-judging.2` | a refusal outside the log answered before its log end commits | DoorRests on loss (1383 distinct states, trace of 9 states) (by a direct check) | 14, 27 s |
| m46 | kag-c0b | `client-sessions.1` | drop recv.latest from the refusal's answer | DoorTrue on loss-c2 (995 distinct states, trace of 8 states) | 38, 165 s |
| m48 | kag-c0b | `new:hand.stream` | read the wrong place: a hand-in's record names no run | OkTrue on core (46 distinct states, trace of 8 states) | 2, 3 s |
| m50 | kag-c0b | `writer-judging.3` | flip: the calls that wait are not the ones a leader change tells unknown | NoStuck on nest (68 distinct states, trace of 9 states) | 4, 4 s |
| m51 | kag-c0b | `writer-judging.3` | drop the update: a leader change tells no call unknown | NoStuck on nest (66 distinct states, trace of 9 states) | 4, 4 s |
| m52 | kag-c0b | `new:retry.number` | read the wrong place: a retry counts as made at its call's place, so it may go before the asks made after the call | O1Def on retry (14991 distinct states, trace of 13 states) | 23, 60 s |
| m54 | kag-c0b | `writer-judging.5` | drop the guard: the leader's live runs (the table, busy, hold) keep the runs of an earlier term | **not caught** | 46, 439 s |
| m55 | kag-c0b | `new:retry.number` | the retry keeps the call's old number, which is made a hole all the same | O1Def on retry (7410 distinct states, trace of 12 states) | 23, 57 s |
| m56 | kag-c0b | `new:retry.number` | the retry takes a new number, but the call's old number is not made a hole | NoFalseSkipOwn on retry (553 distinct states, trace of 7 states) | 24, 60 s |
| m60 | kag-c0b | `stream-numbers.8` | drop the guard: a call's answer is kept across a leader change | **not caught** | 46, 443 s |
| m61 | kag-c0b | `stream-numbers.8` | drop the kept answer: a repeat of a call that ended in this term is answered from its record | **not caught** | 46, 435 s |
| m62 | kag-c0b | `stream-numbers.8` | read the wrong place: a repeat whose record is a take or end record is answered ok, as a write's is | **not caught** | 46, 437 s |
| m63 | kag-c0b | `new:call.busy` | flip > to >=: a repeat at the mark is refused busy while a run is live | **not caught** | 46, 460 s |
| m65 | kag-c0b | `writer-judging.10` | drop the guard: a call answers ok from a run of an earlier term | OkTrue on nest (299 distinct states, trace of 12 states) | 4, 5 s |
| m66 | kag-c0b | `writer-judging.10` | drop the guard: a retried call answers ok from the run of its old number | OkOwnNumber on retry (3491 distinct states, trace of 12 states) | 24, 58 s |
| m69 | kag-c0b | `client-sessions.1` | drop the guard: a write is told ok from its committed entry while its latest copy is still on its way | **not caught** | 46, 539 s |
| m70 | kag-c0b | `client-sessions.1` | drop the guard: a write is told ok from its committed entry after its latest copy was refused gap | **not caught** | 46, 459 s |

## One-line mistakes (stage 4) on kag-c0r: 35 of 52 caught on the pick's way, 41 of 52 on any run

The owed run, as run (the record frame), not judged: the same model with the table of running calls and the reading of `skipped` on, as stage 4 of the record ran it (README, "The owed run", section 1). Each mistake runs first on the pick's way (the 21 worlds with rechain, their `O1Def` runs and the 4 live runs); one not caught there runs on the 3 resend runs too. So the rate is given both ways. Equivalent pairs count in.

| | kag-c0r |
|---|---|
| pairs run | 52 |
| caught on the pick's way | 35 (67.3 %) |
| caught on any run | 41 (78.8 %) |

The bar is 85 % (DEV-03). On the pick's way: 67.3 %; on any run: 78.8 %.

The pass line, fixed before the run (README, "The owed run", section 1): 45 of 52 pairs caught, on the pick's way and on any run alike. A pair not run in the time counts as not caught. Here: 35 on the pick's way (short by 10), 41 on any run (short by 4).

Caught by a direct check (DoorRests; README, "The owed run", section 1), marked so below: m45. Without those catches: 34 of 52 on the pick's way (65.4 %), 40 of 52 on any run (76.9 %).

1245 runs of TLC, 9711 s of runs summed (the page allows 14400 s); 0 pairs not run in that time. m01, m03, m18, m19, m20, m22, m28, m29, m33, m40, m47, m49, m53, m57, m58, m59, m67, m68 are not live on kag-c0r, so they are not run here.

### Stage 4 at a glance: kag-c0r

The first catch per candidate: the property and the run. "-" means the line is not live for that candidate.

| id | rule | kag-c0r |
|---|---|---|
| m02 | `new:hand.stream` | Once, core |
| m04 | `new:hand.stream` | **not caught** |
| m05 | `slot-sequence.1` | SlotSeq, core |
| m06 | `stream-numbers.4` | Once, other |
| m07 | `stream-numbers.4` | NoFalseSkip, core |
| m08 | `stream-numbers.4` | NoStuck, core |
| m09 | `stream-numbers.4` | Once, other |
| m10 | `stream-numbers.4` | Once, other |
| m11 | `stream-numbers.7` | NoStuck, other |
| m12 | `writer-judging.10` | OkTrue, core |
| m13 | `writer-judging.10` | **not caught** |
| m14 | `writer-judging.10` | **not caught** |
| m15 | `stream-numbers.2` | NoStuck, pipe |
| m16 | `stream-numbers.2` | NoStuck, core |
| m17 | `stream-numbers.1` | NoStuck, nest |
| m21 | `stream-numbers.1` | O1Def, core |
| m23 | `stream-numbers.2` | NoFalseSkip, core |
| m24 | `stream-numbers.2` | CanFinish, live |
| m25 | `client-sessions.1` | NoFalseSkip, retry |
| m26 | `client-sessions.1` | **not caught** |
| m27 | `new:call.busy` | NoStuck, wnest |
| m30 | `stream-numbers.8` | OkTrue, rs-crash (resend) |
| m31 | `stream-numbers.8` | NoFalseSkip, other |
| m32 | `stream-numbers.8` | **not caught** |
| m34 | `new:call.table` | NoStuck, rs-crash (resend) |
| m35 | `stream-numbers.5` | Once, core |
| m36 | `new:call.take` | InOrder, core |
| m37 | `stream-numbers.6` | NoFalseSkip, core |
| m38 | `route-smart.2` | **not caught** |
| m39 | `route-forward.1` | **not caught** |
| m41 | `writer-judging.3` | NoStuck, pipe |
| m42 | `client-sessions.14` | **not caught** |
| m43 | `client-sessions.14` | DoorTrue, loss-dup |
| m44 | `client-sessions.7` | DoorTrue, revive |
| m45 | `writer-judging.2` | DoorRests, loss (by a direct check) |
| m46 | `client-sessions.1` | DoorTrue, loss-c2 |
| m48 | `new:hand.stream` | OkTrue, core |
| m50 | `writer-judging.3` | NoStuck, nest |
| m51 | `writer-judging.3` | NoStuck, nest |
| m52 | `new:retry.number` | O1Def, retry |
| m54 | `writer-judging.5` | NoStuck, rs-crash (resend) |
| m55 | `new:retry.number` | O1Def, retry |
| m56 | `new:retry.number` | NoFalseSkipOwn, retry |
| m60 | `stream-numbers.8` | OkTrue, rs-crash (resend) |
| m61 | `stream-numbers.8` | NoLostOk, rs-crash (resend) |
| m62 | `stream-numbers.8` | OkTrue, rs-crash (resend) |
| m63 | `new:call.busy` | **not caught** |
| m64 | `new:call.table && new:call.table` | NoStuck, retry-c2 |
| m65 | `writer-judging.10` | OkTrue, nest |
| m66 | `writer-judging.10` | OkOwnNumber, retry |
| m69 | `client-sessions.1` | **not caught** |
| m70 | `client-sessions.1` | **not caught** |

### Each mistake not caught on the pick's way, explained: kag-c0r

Classes, as P5 and models/slot-move explain theirs: *equivalent* (no behaviour a property can see differs), *dead on these worlds* (the line acts only in a state no world reaches; the world that would reach it is named), *dead in slice 1's frame* (the line acts only in a state that no judged run of the frame reaches, though a run outside the frame shows it acting), *acts, no harm seen* (the line changes the states, and no required property fails), *bound* (a world has the ingredients, but a constant is too small), *the property does not look* (the harm is real, but no required property reads it), *model gap* (fixed, or open), *covered by a rule not written* (only a rule that counts.md leaves unwritten hides it; with that rule off, as built (`kag-c0b`), a required property catches it). A mistake caught on a resend run counts as caught on any run; its row still says why the pick's way does not see it.

| id | candidate | the mistake | caught on a resend run | class | why |
|---|---|---|---|---|---|
| m04 | kag-c0r | read the wrong place: a run's ask to another group goes in the session's stream | no | dead on these worlds | As for kag-c0b: same counts and depth on all 46 runs of the pick's way, and on rs-crash and rs-loss. On rs-other the two runs of the call share W's stream (225,134 to 227,454 states), and nothing fails. A world that reaches it needs W's own asks to g1, past the page's scope (see the kag-c0b row). |
| m13 | kag-c0r | a call answers once its take or end record is appended, not committed | no | equivalent | As for kag-c0b. Same counts and depth on all 49 runs of the frame (the 46 of the pick's way and the 3 resend runs). |
| m14 | kag-c0r | a call answers once its record in the other group is appended, not committed | no | equivalent | As for kag-c0b. Same counts and depth on all 49 runs of the frame. |
| m26 | kag-c0r | drop the copy number from recv.latest | no | acts, no harm seen | As for kag-c0b: an older copy may be refused gap while its newest copy would be taken, which costs one more send. It acts on dup, loss-c2 and retry-c2, their O1Def runs, rs-crash and rs-other (dup 31,468 to 34,046, rs-other 225,134 to 288,564 states), and nothing fails. |
| m30 | kag-c0r | a kept answer given before the run's records commit | OkTrue on rs-crash (3313 distinct states) | caught on a resend run | Caught by OkTrue on rs-crash (3,313 distinct states). A kept answer is given only to a second copy of a call that ended in this term, and under rechain no copy of a running call reaches a leader again (L7). Same counts and depth on all 46 runs of the pick's way. |
| m32 | kag-c0r | a repeat with no record answered ok | no | dead on these worlds | As for kag-c0b: floors are not modelled. Same counts and depth on all 49 runs of the frame. |
| m34 | kag-c0r | drop the update: the table does not note the copy that waits | NoStuck on rs-crash (16639 distinct states) | caught on a resend run | Caught by NoStuck on rs-crash (16,639 distinct states). As for kag-c0: the table of running calls is reached only by a second copy of a running call, which only a resend makes (L7). Same counts and depth on all 46 runs of the pick's way. As built it does not apply (README, "The owed run", section 1). |
| m38 | kag-c0r | a call's earlier copy stays in flight when it is sent again | no | covered by a rule not written | As for kag-c0: in this frame the take record and the table of running calls cover for it, and nothing fails (dup 31,468 to 89,577 states; it also acts on loss-c2, retry-c2, their O1Def runs, rs-crash and rs-other). As built (kag-c0b), OkTrue catches it on dup (366 distinct states, trace of 6 states). |
| m39 | kag-c0r | drop the guard: a call is sent again after a leader took it | no | covered by a rule not written | As for m38: in this frame nothing fails (dup 31,468 to 91,826 states). As built (kag-c0b), OkTrue catches it on dup (244 distinct states, trace of 6 states). |
| m42 | kag-c0r | drop the guard: a relay forwards a call's copy twice | no | covered by a rule not written | As for m38: in this frame nothing fails (dup 31,468 to 55,848 states; it acts on dup and its O1Def run only). As built (kag-c0b), OkTrue catches it on dup (142 distinct states, trace of 6 states). |
| m54 | kag-c0r | drop the guard: the leader's live runs (the table, busy, hold) keep the runs of an earlier term | NoStuck on rs-crash (15706 distinct states) | caught on a resend run | Caught by NoStuck on rs-crash (15,706 distinct states). On the pick's way it acts, as for kag-c0b, on 32 of the 42 safety and O1Def runs and on live and retry-live, and nothing fails: a stale run in the leader's live runs only makes a later ask to its partition wait longer. Its resend catch goes through the table: the resent copy waits there on the stale run, which never answers. |
| m60 | kag-c0r | drop the guard: a call's answer is kept across a leader change | OkTrue on rs-crash (13069 distinct states) | caught on a resend run | Caught by OkTrue on rs-crash (13,069 distinct states). A repeat of a call after a leader change needs a second copy of the call, which only a resend makes (L7). Same counts and depth on all 46 runs of the pick's way. |
| m61 | kag-c0r | drop the kept answer: a repeat of a call that ended in this term is answered from its record | NoLostOk on rs-crash (23437 distinct states) | caught on a resend run | Caught by NoLostOk on rs-crash (23,437 distinct states), one of the five properties the owed run adds. The kept answer is dropped, so a repeat of a call that ended in this term is answered from its record: skipped, read as unknown, and the ok is lost. Like m60 it needs a second copy of the call (L7). Same counts and depth on all 46 runs of the pick's way. |
| m62 | kag-c0r | read the wrong place: a repeat whose record is a take or end record is answered ok, as a write's is | OkTrue on rs-crash (1413 distinct states) | caught on a resend run | Caught by OkTrue on rs-crash (1,413 distinct states). A repeat of a call reaches a leader only with a resend (L7). Same counts and depth on all 46 runs of the pick's way. |
| m63 | kag-c0r | flip > to >=: a repeat at the mark is refused busy while a run is live | no | equivalent | As for kag-c0b. Same counts and depth on all 49 runs of the frame. |
| m69 | kag-c0r | drop the guard: a write is told ok from its committed entry while its latest copy is still on its way | no | acts, no harm seen | As for kag-c0b: the ok is true, as the write's entry has committed, and no required property reads which copy an answer answers. It acts on 31 of the 49 runs (loss 9,442 to 10,356, rs-loss 74,413 to 81,953 states), and nothing fails. |
| m70 | kag-c0r | drop the guard: a write is told ok from its committed entry after its latest copy was refused gap | no | acts, no harm seen | As for kag-c0b: the ok is true, and no required property reads which copy it answers. It acts on 14 of the 49 runs (crash 4,096 to 4,098, rs-other 225,134 to 228,090 states), and nothing fails. |

17 pairs are not caught on the pick's way; 6 of them are caught on a resend run, and 11 on no run. By class: caught on a resend run 6; equivalent 3; acts, no harm seen 3; covered by a rule not written 3; dead on these worlds 2.

For the record only (the bar counts every pair): leaving out the 3 equivalent ones, which no property can tell apart in this frame, 35 of 49 are caught on the pick's way (71.4 %) and 41 of 49 on any run (83.7 %); 85 % of 49, rounded up, is 42.

### Every pair: kag-c0r

| id | candidate | rule | the mistake | caught by | runs |
|---|---|---|---|---|---|
| m02 | kag-c0r | `new:hand.stream` | a hand-in numbered from the commit index, not the log end | Once on core (104 distinct states, trace of 9 states) | 2, 2 s |
| m04 | kag-c0r | `new:hand.stream` | read the wrong place: a run's ask to another group goes in the session's stream | **not caught** | 49, 483 s |
| m05 | kag-c0r | `slot-sequence.1` | a record stamped one slot position short | SlotSeq on core (11 distinct states, trace of 4 states) | 2, 2 s |
| m06 | kag-c0r | `stream-numbers.4` | the mark read from committed entries only, not the log end | Once on other (1632 distinct states, trace of 15 states) | 8, 12 s |
| m07 | kag-c0r | `stream-numbers.4` | drop the guard "the number before is at or below the mark" | NoFalseSkip on core (25 distinct states, trace of 5 states) | 2, 2 s |
| m08 | kag-c0r | `stream-numbers.4` | flip <= to < | NoStuck on core (7 distinct states, trace of 5 states) | 2, 2 s |
| m09 | kag-c0r | `stream-numbers.4` | drop the guard "the number is above the mark" | Once on other (1581 distinct states, trace of 15 states) | 8, 15 s |
| m10 | kag-c0r | `stream-numbers.4` | flip < to <= | Once on other (1580 distinct states, trace of 15 states) | 8, 13 s |
| m11 | kag-c0r | `stream-numbers.7` | flip <= to <: a copy at the mark is refused gap, not answered as a repeat | NoStuck on other (1591 distinct states, trace of 17 states) | 8, 10 s |
| m12 | kag-c0r | `writer-judging.10` | read the wrong place: a call answers without waiting for its records in its own group | OkTrue on core (53 distinct states, trace of 8 states) | 2, 3 s |
| m13 | kag-c0r | `writer-judging.10` | a call answers once its take or end record is appended, not committed | **not caught** | 49, 485 s |
| m14 | kag-c0r | `writer-judging.10` | a call answers once its record in the other group is appended, not committed | **not caught** | 49, 463 s |
| m15 | kag-c0r | `stream-numbers.2` | drop the guard: a copy names a hole as its number before | NoStuck on pipe (329 distinct states, trace of 9 states) | 6, 6 s |
| m16 | kag-c0r | `stream-numbers.2` | the number before may be the ask's own number | NoStuck on core (7 distinct states, trace of 5 states) | 2, 2 s |
| m17 | kag-c0r | `stream-numbers.1` | read the wrong place: the next number counted over every stream | NoStuck on nest (41 distinct states, trace of 7 states) | 4, 4 s |
| m21 | kag-c0r | `stream-numbers.1` | drop the guard: C0 sends root asks out of the order made | O1Def on core (129 distinct states, trace of 13 states) | 1, 1 s |
| m23 | kag-c0r | `stream-numbers.2` | a copy names nothing before it | NoFalseSkip on core (23 distinct states, trace of 5 states) | 2, 2 s |
| m24 | kag-c0r | `stream-numbers.2` | a copy names the number just below its own, even a hole | CanFinish on live (229 of 2049 judged states cannot finish) | 43, 366 s |
| m25 | kag-c0r | `client-sessions.1` | drop the number from recv.latest: a late copy of an old number answers the ask | NoFalseSkip on retry (385 distinct states, trace of 7 states) | 24, 61 s |
| m26 | kag-c0r | `client-sessions.1` | drop the copy number from recv.latest | **not caught** | 49, 504 s |
| m27 | kag-c0r | `new:call.busy` | drop the guard: busy or hold behind another writer's call | NoStuck on wnest (36 distinct states, trace of 11 states) | 28, 77 s |
| m30 | kag-c0r | `stream-numbers.8` | a kept answer given before the run's records commit | not on the pick's way; on a resend run: OkTrue on rs-crash (3313 distinct states) | 47, 426 s |
| m31 | kag-c0r | `stream-numbers.8` | a repeat whose record is only in the tail is answered at once | NoFalseSkip on other (1062 distinct states, trace of 11 states) | 8, 8 s |
| m32 | kag-c0r | `stream-numbers.8` | a repeat with no record answered ok | **not caught** | 49, 464 s |
| m34 | kag-c0r | `new:call.table` | drop the update: the table does not note the copy that waits | not on the pick's way; on a resend run: NoStuck on rs-crash (16639 distinct states) | 47, 431 s |
| m35 | kag-c0r | `stream-numbers.5` | a write's entry does not raise the mark to its number | Once on core (80 distinct states, trace of 12 states) | 2, 2 s |
| m36 | kag-c0r | `new:call.take` | the take record does not raise the mark to the call's number | InOrder on core (12 distinct states, trace of 5 states) | 2, 2 s |
| m37 | kag-c0r | `stream-numbers.6` | read the wrong place: a copy past a gap is answered as a repeat | NoFalseSkip on core (26 distinct states, trace of 4 states) | 2, 2 s |
| m38 | kag-c0r | `route-smart.2` | a call's earlier copy stays in flight when it is sent again | **not caught** | 49, 917 s |
| m39 | kag-c0r | `route-forward.1` | drop the guard: a call is sent again after a leader took it | **not caught** | 49, 647 s |
| m41 | kag-c0r | `writer-judging.3` | drop the update: told unknown, with no rechain, resend or retry after it | NoStuck on pipe (330 distinct states, trace of 9 states) | 6, 9 s |
| m42 | kag-c0r | `client-sessions.14` | drop the guard: a relay forwards a call's copy twice | **not caught** | 49, 470 s |
| m43 | kag-c0r | `client-sessions.14` | drop the guard: a write's copy forwarded twice where a first send may be refused outside the log | DoorTrue on loss-dup (26260 distinct states, trace of 13 states) | 34, 131 s |
| m44 | kag-c0r | `client-sessions.7` | weaken first.only: a copy sent again may be refused outside the log | DoorTrue on revive (3967 distinct states, trace of 9 states) | 18, 39 s |
| m45 | kag-c0r | `writer-judging.2` | a refusal outside the log answered before its log end commits | DoorRests on loss (1291 distinct states, trace of 9 states) (by a direct check) | 14, 25 s |
| m46 | kag-c0r | `client-sessions.1` | drop recv.latest from the refusal's answer | DoorTrue on loss-c2 (1313 distinct states, trace of 7 states) | 38, 156 s |
| m48 | kag-c0r | `new:hand.stream` | read the wrong place: a hand-in's record names no run | OkTrue on core (54 distinct states, trace of 8 states) | 2, 2 s |
| m50 | kag-c0r | `writer-judging.3` | flip: the calls that wait are not the ones a leader change tells unknown | NoStuck on nest (69 distinct states, trace of 9 states) | 4, 4 s |
| m51 | kag-c0r | `writer-judging.3` | drop the update: a leader change tells no call unknown | NoStuck on nest (68 distinct states, trace of 9 states) | 4, 4 s |
| m52 | kag-c0r | `new:retry.number` | read the wrong place: a retry counts as made at its call's place, so it may go before the asks made after the call | O1Def on retry (15989 distinct states, trace of 13 states) | 23, 58 s |
| m54 | kag-c0r | `writer-judging.5` | drop the guard: the leader's live runs (the table, busy, hold) keep the runs of an earlier term | not on the pick's way; on a resend run: NoStuck on rs-crash (15706 distinct states) | 47, 418 s |
| m55 | kag-c0r | `new:retry.number` | the retry keeps the call's old number, which is made a hole all the same | O1Def on retry (7930 distinct states, trace of 12 states) | 23, 60 s |
| m56 | kag-c0r | `new:retry.number` | the retry takes a new number, but the call's old number is not made a hole | NoFalseSkipOwn on retry (404 distinct states, trace of 8 states) | 24, 59 s |
| m60 | kag-c0r | `stream-numbers.8` | drop the guard: a call's answer is kept across a leader change | not on the pick's way; on a resend run: OkTrue on rs-crash (13069 distinct states) | 47, 406 s |
| m61 | kag-c0r | `stream-numbers.8` | drop the kept answer: a repeat of a call that ended in this term is answered from its record | not on the pick's way; on a resend run: NoLostOk on rs-crash (23437 distinct states) | 47, 410 s |
| m62 | kag-c0r | `stream-numbers.8` | read the wrong place: a repeat whose record is a take or end record is answered ok, as a write's is | not on the pick's way; on a resend run: OkTrue on rs-crash (1413 distinct states) | 47, 404 s |
| m63 | kag-c0r | `new:call.busy` | flip > to >=: a repeat at the mark is refused busy while a run is live | **not caught** | 49, 445 s |
| m64 | kag-c0r | `new:call.table && new:call.table` | drop the guard: a copy of the call with another number waits on the run | NoStuck on retry-c2 (144211 distinct states, trace of 15 states) | 40, 211 s |
| m65 | kag-c0r | `writer-judging.10` | drop the guard: a call answers ok from a run of an earlier term | OkTrue on nest (305 distinct states, trace of 12 states) | 4, 4 s |
| m66 | kag-c0r | `writer-judging.10` | drop the guard: a retried call answers ok from the run of its old number | OkOwnNumber on retry (4818 distinct states, trace of 12 states) | 24, 63 s |
| m69 | kag-c0r | `client-sessions.1` | drop the guard: a write is told ok from its committed entry while its latest copy is still on its way | **not caught** | 49, 476 s |
| m70 | kag-c0r | `client-sessions.1` | drop the guard: a write is told ok from its committed entry after its latest copy was refused gap | **not caught** | 49, 443 s |
