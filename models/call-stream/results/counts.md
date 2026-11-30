# New records, counted again from the model

The page's count table ("How new rules are counted"), made again from the rules the model marks, by the page's test, with the results of stage 3 ([mutants.md](mutants.md)). The page says the count is made again after the second reader. This is that count after the second reader's first round, on the model as its finding R1 changed it (a retry is a new ask, made when its call is told `unknown` and numbered at its first send), with every run made again. Stage 3 found each plant and need probe caught, or not, by the same property on the same run as before the change, so the count is the same as before it. *(counted from CallStream.tla's marks and mutants.md)*

## The test, as the page fixes it

- A rule counts 1 if a planted mistake can switch it off on its own and no record's sentence holds it as written today. It counts 0 if a record's sentence holds it as written, or if it replaces a record's rule.
- A rule whose planted mistake no required property catches, on any required world of the pick's way after `unknown`, is not shown needed. It is not written and counts 0. Two kinds are written all the same, and the list below says which of them were not shown needed: a candidate's defining rules (`call.take`, `call.end`, `call.busy`, `call.hold`, `client.wait`), and the rules decided before this step (`hand.stream`, `hand.late`, `number.rechain`, `retry.number`).
- **The pick's way after `unknown` is rechain for every candidate**: every candidate's rechain runs pass (stage 2), so step 2 of the pick keeps rechain for all eight. Its required worlds are the twelve worlds and the live runs, with rechain. The resend runs are not on that way; a catch there is listed for the record only.

## The rules the model marks

Each `@rule new:<name>` of CallStream.tla, and the one ledger-id mark that adds a clause (`route-forward.1`, the relay's `unknown`). The lines are those of CallStream.tla as it stands.

| Rule | Lines | Candidates | Its mistake, and where it is caught on the rechain way | The sentence that holds it today | Count |
|---|---|---|---|---|---|
| `hand.stream` | 121, 122, 147, 551 | all | s14: `Once` on `pipe`, all eight. s04: `OkTrue` on `core` for the K-a forms; for the K-b forms only on `rs-crash` (resend) | none: `stream-numbers.1` names two kinds of writer | 1 (L2) |
| `hand.late` | 123, 548 | all | s07: **not shown needed** on the rechain way for any candidate. Under rechain a call runs once, so a stale run's hand-ins harm only the order after `unknown`: `O1All`, which is recorded and not required, catches s07 on `crash` for the four K-b forms *(checked once, outside the record)*. With resend, `OneRun` catches it on `rs-crash` for the K-a forms; the K-b forms already fail `OneRun` there. Decided before this step, so written | none | 1 (L2) |
| `number.rechain` | 233 | all | s01: `NoStuck` on `pipe` or `nest`; s02: `NoFalseSkip` on `loss`. All eight | none: `stream-numbers.2` skips only refusals outside the log | 1 (L2) |
| `retry.number` | 124, 199, 244, 245 | all | s05 (the retry's first send takes the call's old number): `OneRunPerNumber` on `retry` for the K-b forms; `CanFinish` on `retry-live` for the K-a forms. `retry-live` is the world `retry`, not cut | none | 1 (L4, slice 4) |
| `call.table` | 126, 338 | all | need probe s06: **not caught** on the rechain way, for any candidate. For the record, with resend it is needed by the K-a forms (`NoFalseSkip` on `rs-crash`); the K-b forms already fail `OneRun` there | none | **0: not written** |
| `call.skip` | 132 | all | need probe s18: **not caught** on the rechain way, for any candidate. For the record, with resend `OkTrue` catches it on `rs-crash` for all eight | none | **0: not written** |
| the relay's `unknown` (a clause of `route-forward.1`) | 131, 396 | all | need probe s17, world `dup`: caught by `OneRun` for the four K-b forms (a copy sent again after the take starts a second run, since a K-b take moves no mark); **not caught** for the four K-a forms (the logged take makes the copy a repeat), nor, for the record, on `rs-crash` and `rs-other` | none: `route-forward.1` does not say | 1 (L1) for the K-b forms; **0 for the K-a forms** |
| the commit before a call's answer (`writer-judging.10`) | 127, 182 to 184, 464 | all | s15: `OkTrue` on `core`, all eight | `writer-judging.10`, "every entry they rest on" | 0 |
| the wait before a repeat's `skipped` (`stream-numbers.8`) | 128, 314, 322, 323 | all | s10: only on `rs-crash` (`NoFalseSkip`), all eight | `stream-numbers.8` | 0 |
| `call.take` | 120, 353 | K-a, K-a-gap, K-a-hold | s03: `InOrder` on `core` | `stream-numbers.4` and `.5`, with a call read as an ask | 0 |
| `call.end` | 120, 567 | K-b forms | s03: `InOrder` on `core` | none | 1 (L2) |
| `run.stream` | 118, 119, 206 | all but `ka-c0` | s13: `NoStuck` on `nest`, all seven. s09: `NoStuck` on `nest` (K-b with C1), `nest-pipe` (K-a-gap, K-a-hold) or `nest-cross` (K-a with C1) | none | 1 (L2) |
| `client.wait` | 125, 205, 207 | C1 | s08: `O1Def` on `core` for `ka-c1`. **Not shown needed** for `kbg-c1` and `kbh-c1`: their kernel side keeps the order without it. A defining rule, so written | none | 1 (L4) |
| numbers by first send (`stream-numbers.1` reworded) | 219 | C1 | no mistake of its own: it replaces a sentence | `stream-numbers.1`, reworded | 0 |
| `call.busy` | 133, 277, 334 | `kag-c0` | s19: `O1Def` on `core` | none | 1 (L2) |
| `call.hold` | 134, 277, 280, 281, 330, 526 | `kah-c0`, K-b-hold | s20: `O1Def` on `core` for `kah-c0`. K-b-hold has no plant: with no hold it is K-b-gap. A defining rule, so written | none | 1 (L2) |
| `hold.drop` | 129, 628 | `kah-c0`, K-b-hold | s12: `NoStuck` on `pipe` (`kah-c0`, `kbh-c0`) or `part` (`kbh-c1`) | none: `writer-judging.3` names entries, and a held ask has none | 1 (L2) |
| `call.cancel` | 130, 292 | K-b forms | need probe s11: **not caught** on the rechain way, for any K-b form (nor, for the record, with resend). A K-b run whose end record cannot be taken ends with no answer; its later hand-ins harm only the order after `unknown` | none | **0: not written** |

## Per candidate

The rules every candidate has, as now counted: `hand.stream`, `hand.late`, `number.rechain` (3 in L2) and `retry.number` (1 in L4, slice 4). The table of running calls and the reading of `skipped` are not written for any candidate. The relay's `unknown` is now a rule of the K-b forms only (1 in L1).

| Candidate | Its own new records | With the shared ones | By layer |
|---|---|---|---|
| `ka-c0` | 0 | 4 | L2 3, L4 1 |
| `ka-c1` | 2 (`run.stream`, `client.wait`) | 6 | L2 4, L4 2 |
| `kag-c0` | 2 (`run.stream`, `call.busy`) | 6 | L2 5, L4 1 |
| `kah-c0` | 3 (`run.stream`, `call.hold`, `hold.drop`) | 7 | L2 6, L4 1 |
| `kbg-c0` | 3 (`call.end`, `run.stream`, the relay's `unknown`) | 7 | L1 1, L2 5, L4 1 |
| `kbh-c0` | 5 (`call.end`, `run.stream`, `call.hold`, `hold.drop`, the relay's `unknown`) | 9 | L1 1, L2 7, L4 1 |
| `kbg-c1` | 4 (`call.end`, `run.stream`, `client.wait`, the relay's `unknown`) | 8 | L1 1, L2 5, L4 2 |
| `kbh-c1` | 6 (`call.end`, `run.stream`, `call.hold`, `hold.drop`, `client.wait`, the relay's `unknown`) | 10 | L1 1, L2 7, L4 2 |

What changed against the page's table before the run *(counted)*:

- `call.table`, `call.skip` and `call.cancel` are not shown needed on the rechain way, so none is written. The page's "with rules not yet shown needed" column falls back to its first column for every candidate.
- The relay's `unknown` was shared by all ("1 (L1)" for all). Its need probe s17 is caught only for the K-b forms, so it counts for them alone: each K-b form gains 1 on the page's first column, and the K-a forms lose the shared L1 record.
- So the rules every candidate has add 3 to L2 (the page: 3 to 5) and 1 to L4 in slice 4; L1 gains 1 only with a K-b pick.

Not shown needed but written all the same: `hand.late` (every candidate), `client.wait` (`kbg-c1`, `kbh-c1`), and `call.hold` for K-b-hold (no plant can switch it off without making K-b-gap).

## Open for the lead: rules that cover for each other

The page's test judges each rule by its own planted mistake, one at a time, and the count above does the same. The second reader found that three rules of the K-a forms cover for each other on `dup` (rechain, the pick's way): the relay's `unknown` (s17), the table of running calls (s06) and the reading of `skipped` (s18). Each probe alone is not caught there. With s17 and s06 together, `NoFalseSkip` fails for `ka-c0`, `ka-c1`, `kag-c0` and `kah-c0`; with s17 and s18 together, `OkTrue` fails for the same four *(checked by the second reader on the model before R1, and again on this model, outside the record: `NoFalseSkip` fails at 268, 125, 301 and 268 distinct states, `OkTrue` at 716, 173, 610 and 668)*. So a K-a form needs the relay's `unknown` (1 record, L1) or both the table and the reading (2, L2). The page's test does not say what to do with rules that cover for each other. If the lead counts the smallest set that is needed, the relay's `unknown` counts 1 (L1) for all eight, and the own records become `ka-c0` 0, `ka-c1` 2, `kag-c0` 2, `kah-c0` 3, `kbg-c0` 2, `kbh-c0` 4, `kbg-c1` 3, `kbh-c1` 5 (the page's first column before the run). Then `kbg-c0` ties `ka-c1` and `kag-c0` at tie-break (a). Not applied here: the lead decides.
