# New records, counted again from the model

The page's count table ("How new rules are counted"), made again from the rules the model marks, by the page's test, with the results of stage 3 ([mutants.md](mutants.md)). The page says the count is made again after the second reader. This is that count, after both rounds of the second reader and the readings taken on their findings (listed below), on the final model, with every run of stages 1 to 3 made again. *(counted from CallStream.tla's marks and mutants.md)*

## The test, as the page fixes it

- A rule counts 1 if a planted mistake can switch it off on its own and no record's sentence holds it as written today. It counts 0 if a record's sentence holds it as written, or if it replaces a record's rule.
- A rule whose planted mistake no required property catches, on any required world of the pick's way after `unknown`, is not shown needed. It is not written and counts 0. Two kinds are written all the same, and the list below says which of them were not shown needed: a candidate's defining rules (`call.take`, `call.end`, `call.busy`, `call.hold`, `client.wait`), and the rules decided before this step (`hand.stream`, `hand.late`, `number.rechain`, `retry.number`).
- **The pick's way after `unknown` is rechain for every candidate**: every candidate's rechain runs pass (stages 1 and 2), so step 2 of the pick keeps rechain for all eight. Its required worlds are the page's twelve worlds, the world `revive` (added after the run, below) and the live runs, with rechain. A need probe counts only by a catch there; a catch on a resend run is listed for the record only.

## Readings taken after the run

The page's rows and its count test are read so; the page is not edited.

- **`revive`, a thirteenth world.** The page fixes `r-revive` on `crash`, where it cannot be reached. `revive` is `loss`'s constants with two leader changes, under rechain; it runs every safety property, `O1Def`, `O1All` and `r-revive`, for all eight, and it is a required world like the others.
- **s07's row is read with `O1Def` as well as `OneRun`**, for all eight. Under rechain a call runs once, so `OneRun` can never see a stale run's hand-in, and on the resend runs the K-b forms fail `OneRun` without the plant. The harm s07 does is an earlier write told `ok` after a stale run's hand-in lands, which is what `O1Def` sees. This is the one row widened after the run.
- **s08 does not apply to `kbg-c1` and `kbh-c1`.** With s08 they equal their C0 twins (`kbg-c0`, `kbh-c0`) state for state on ten worlds, so there their client wait changes nothing: it is a defining rule, not a mistake. They stay in the pick's order as they are, below their twins on records. mutate.py marks those two pairs n/a.
- **A named plant's catch counts on any run of the model**, resend runs included. A need probe's catch counts only on the rechain way.
- **Rules that cover for each other.** The one-at-a-time test writes none of the relay's `unknown`, the table of running calls and the reading of `skipped` for the K-a forms. But switching off the relay's `unknown` together with either of the other two breaks a safety property (the probes s17s06 and s17s18). So one of {the relay's `unknown`} or {the table, the reading} must be written. The smaller is the relay's `unknown`: 1 record, in L1. It is written for all eight, so it is a shared rule, as the page's table had it before the run.

## The rules the model marks

Each `@rule new:<name>` of CallStream.tla, the ledger ids marked `@rule` whose sentence holds the rule today (`writer-judging.10`, `stream-numbers.8`, and `stream-numbers.1` reworded), and the one ledger-id mark that adds a clause (`route-forward.1`, the relay's `unknown`). The lines, here and below, are those of CallStream.tla at commit 716fea9, the text this count read. The owed run's changes after that commit (README, "The owed run") moved them. They change no count: the two marked lines they rewrite (`TableOn`, `SkipRead`, now read from `Frame`) keep their marks, and the one line they add, in `AnswerWrite`, is marked `@keeps client-sessions.1`. Lines marked `@keeps` hold today's rules unchanged and count 0; line 174 (`Live`: the leader keeps only this term's runs) is now one of them, marked `@keeps writer-judging.5`.

| Rule | Lines | Candidates | Its mistake, and where it is caught | The sentence that holds it today | Count |
|---|---|---|---|---|---|
| `hand.stream` | 121, 122, 147, 551 | all | s14: `Once` on `pipe`, all eight. s04: `OkTrue` on `core` for the K-a forms; for the K-b forms on `rs-crash`, a resend run (a named plant's catch counts on any run) | none: `stream-numbers.1` names two kinds of writer | 1 (L2) |
| `hand.late` | 123, 548 | all | s07, read with `O1Def`: **shown needed** on the rechain way for the seven candidates that keep `O1Def` (`ka-c1`, `kag-c0`, `kah-c0` and the four K-b forms), by `O1Def` on `loss`. A crash drops an earlier write; before it is taken again, the stale run's hand-in lands; the write is then told `ok` after it. `ka-c0`, which keeps `O1Def` only on `nest`, `nest-cross` and `chain`, is caught by `OneRun` on `rs-crash`. Decided before this step, so written in any case | none | 1 (L2) |
| `number.rechain` | 233 | all | s01: `NoStuck` on `pipe` (`nest` for `ka-c0`); s02: `NoFalseSkip` on `loss`. All eight | none: `stream-numbers.2` skips only refusals outside the log | 1 (L2) |
| `retry.number` | 124, 199, 244, 245 | all | s05 (the retry's first send takes the call's old number): `CanFinish` on `retry-live` for the K-a forms; `OneRunPerNumber` on `retry` for the K-b forms. Lines 244 and 245 also get a one-line mistake each for stage 4 (m55, m56), since s05 turns both at once | none | 1 (L4, slice 4) |
| `call.table` | 126, 335, 337, 338 | all | need probe s06 alone: **not caught** on the rechain way, for any candidate. With the relay's `unknown` off too (s17s06): `NoFalseSkip` on `dup` for the four K-a forms. For the record, with resend s06 alone is caught for the K-a forms (`NoFalseSkip` on `rs-crash`) | none | **0: not written**; the relay's `unknown` covers for it (below) |
| `call.skip` | 132 | all | need probe s18 alone: **not caught** on the rechain way, for any candidate. With the relay's `unknown` off too (s17s18): `OkTrue` on `dup` for the four K-a forms. For the record, with resend s18 alone is caught for all eight (`OkTrue` on `rs-crash`) | none | **0: not written**; the relay's `unknown` covers for it (below) |
| the relay's `unknown` (a clause of `route-forward.1`) | 131, 396 | all | need probe s17, world `dup`: `OneRun` for the four K-b forms (a copy sent again after the take starts a second run, since a K-b take moves no mark); not caught alone for the four K-a forms (the logged take makes the copy a repeat). With the table or the reading of `skipped` off too (s17s06, s17s18): caught for all eight. So a K-a form needs the relay's `unknown` (1 record) or both the table and the reading (2); the smaller is written | none: `route-forward.1` does not say | 1 (L1), for all eight |
| the commit before a call's answer (`writer-judging.10`) | 127, 182 to 184, 463, 464 | all | s15: `OkTrue` on `core`, all eight | `writer-judging.10`, "every entry they rest on" | 0 |
| the kept answer, the first answer, and the wait before a repeat's `skipped` (`stream-numbers.8`) | 128, 303, 311, 314, 318, 322, 323 | all | s10: `NoFalseSkip` on `rs-crash`, all eight (a resend run) | `stream-numbers.8` | 0 |
| `call.take` | 120, 353 | K-a, K-a-gap, K-a-hold | s03: `InOrder` on `core` | `stream-numbers.4` and `.5`, with a call read as an ask | 0 |
| `call.end` | 120, 564, 567 | K-b forms | s03: `InOrder` on `core` | none | 1 (L2) |
| `run.stream` | 118, 119, 206 | all but `ka-c0` | s13: `NoStuck` on `nest`, all seven. s09: `NoStuck` on `nest` (K-b with C1), `nest-pipe` (K-a-gap, K-a-hold) or `nest-cross` (K-a with C1) | none | 1 (L2) |
| `client.wait` | 125, 205, 207 | C1 | s08: `O1Def` on `core` for `ka-c1`. **n/a** for `kbg-c1` and `kbh-c1`: switching the wait off there gives their C0 twins, state for state on ten worlds, so it is a defining rule, not a mistake. Written for all three | none | 1 (L4) |
| numbers by first send (`stream-numbers.1` reworded) | 219 | C1 | no mistake of its own: it replaces a sentence | `stream-numbers.1`, reworded | 0 |
| `call.busy` | 133, 277, 333, 334 | `kag-c0` | s19: `O1Def` on `core` | none | 1 (L2) |
| `call.hold` | 134, 277, 280, 281, 330, 526 | `kah-c0`, K-b-hold | s20: `O1Def` on `core` for `kah-c0`. K-b-hold has no plant: with no hold it is K-b-gap. A defining rule, so written | none | 1 (L2) |
| `hold.drop` | 129, 628 | `kah-c0`, K-b-hold | s12: `NoStuck` on `pipe` (`kah-c0`, `kbh-c0`) or `part` (`kbh-c1`) | none: `writer-judging.3` names entries, and a held ask has none | 1 (L2) |
| `call.cancel` | 130, 290, 291, 292 | K-b forms | need probe s11: **not caught** on the rechain way, for any K-b form (nor, for the record, with resend). A K-b run whose end record cannot be taken ends with no answer; its later hand-ins harm only the order after `unknown` | none | **0: not written** |

The lines newly marked since the second reader (174, 290, 291, 303, 311, 318, 333, 335, 463, 564) change no count: they hold parts of rules already in the table. Each now has one or two one-line mistakes for stage 4 (m54, m57 to m68), and lines 244 and 245 have one each (m55, m56). Line 337, the pick of the running call's run in the table, was marked in stage 4: m64's lookup by call alone must change it with the test on line 335. It changes no count either.

## Per candidate

The rules every candidate has: `hand.stream`, `hand.late`, `number.rechain` (3 in L2), the relay's `unknown` (1 in L1) and `retry.number` (1 in L4, slice 4). The table of running calls, the reading of `skipped` and the cancel rule are not written for any candidate.

| Candidate | Its own new records | With the shared ones | By layer |
|---|---|---|---|
| `ka-c0` | 0 | 5 | L1 1, L2 3, L4 1 |
| `ka-c1` | 2 (`run.stream`, `client.wait`) | 7 | L1 1, L2 4, L4 2 |
| `kag-c0` | 2 (`run.stream`, `call.busy`) | 7 | L1 1, L2 5, L4 1 |
| `kah-c0` | 3 (`run.stream`, `call.hold`, `hold.drop`) | 8 | L1 1, L2 6, L4 1 |
| `kbg-c0` | 2 (`call.end`, `run.stream`) | 7 | L1 1, L2 5, L4 1 |
| `kbh-c0` | 4 (`call.end`, `run.stream`, `call.hold`, `hold.drop`) | 9 | L1 1, L2 7, L4 1 |
| `kbg-c1` | 3 (`call.end`, `run.stream`, `client.wait`) | 8 | L1 1, L2 5, L4 2 |
| `kbh-c1` | 5 (`call.end`, `run.stream`, `call.hold`, `hold.drop`, `client.wait`) | 10 | L1 1, L2 7, L4 2 |

What changed against the page's table before the run *(counted)*:

- `call.table`, `call.skip` and `call.cancel` are not written, so the page's "with rules not yet shown needed" column falls back to its first column for every candidate. The own records are the page's first column exactly.
- The relay's `unknown` stays a shared rule (1 in L1), as the page's table had it: one at a time its probe is caught only for the K-b forms, but for the K-a forms it covers for the table and the reading of `skipped`, and it is the smaller set.
- So the rules every candidate has add 3 to L2 (the page: 3 to 5) and 1 to L1 in slice 1, and 1 to L4 in slice 4.
- Not shown needed but written all the same: `client.wait` for `kbg-c1` and `kbh-c1` (s08 does not apply there), `call.hold` for K-b-hold (no plant can switch it off without making K-b-gap), and `hand.late` for `ka-c0` (its catch is on a resend run only). `hand.late` is shown needed for the other seven.
- `kbg-c0` ties `ka-c1` and `kag-c0` at tie-break (a), with 2.
