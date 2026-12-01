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
