# The kernel's record with calls

The kernel's path, KernelPath, run by the page's stage D reading ([the page](../../README.md), "Stage D: the page's record with the kernel"), for the pick `kag-c0` and the control `ka-c0`, with calls, as step D4 of the kernel's build ([crates/kernel/DESIGN.md](../../../../crates/kernel/DESIGN.md) 5.3 and 6). The dial, this folder and each line this run prints were named on the page before the run ("The frame of the kernel's record with calls", commit `8a1514e`), and built in the commits up to `6679c2b`. This folder is not the model's record: that is `results/`'s own files, and this run never stands for them.

**In short: the run does not pass the reading as it is written.** One line fails. The reading's point 3 wants the count of call asks judged a repeat to be 0 in every seed, and it is not 0. Every other condition reads as the reading wants. Nothing was changed after the run to turn that line: the reading, the count and these files are as they came. What the count is made of is below ("Point 3"). Whether the record can be taken with it is not the builder's call.

**Run again after two reviews (2026-12-14).** The first run was on 2026-12-07, at commit `9f1adfa`. Two reviews of it found tests missing and claims too wide, and the page's frame got three additions, each written before its code ([the page](../../README.md), the frame's (m), (n) and (o)): a second count beside the first, of the copies of a call a leader took; two checks more in `lead-cover`; and reading E11 as the record reads it. The record was then run again whole, and these files take the place of the first run's. Every line the first run wrote came again, byte for byte, but the 18 `repeats` lines and the three `repeats` verdicts, which now hold the second count *(checked: a diff of each file with the first run's)*. The second count is 0 in every seed. The verdict is the same: point 3 is not met as it is written.

**When.** From 2026-12-13, 23:35:29, to 2026-12-14, 00:15:36 UTC: 2,407 seconds, at commit `0f45c32c`, in a clean copy of that commit's tree. One box with 4 cores, shared with other work (the gates of the same code ran beside it for its first part); the load average was 2.80 at the start and 2.92 at the end. Rust 1.97.0, x86_64. 3 sweep processes. The first run: 2026-12-07, from 23:06:02 to 23:34:53 UTC, 1,731 seconds, at commit `9f1adfa`.

**The command.**

```sh
CORE=kernel OPTIONS="kag-c0 ka-c0" JOBS=3 sh models/leader-path/run.sh
```

It ran, for `kag-c0` and then for `ka-c0` (the control's sweep and cover with `--control`), in this order:

```sh
sim-run lead-scripts --option O --path kernel                        # exits 1 at 20 of 21; every line is kept
sim-run lead-scripts-read --option O <those lines>                   # passes only when remove-add-write alone fails
sim-run lead-sweep --option O --shard 0/3 --heal 200 --path kernel   # and --shard 1/3 and 2/3, at the same time
sim-run lead-cover --option O --path kernel <the three shard files>
sim-run lead-plants --option O --heal 200 --path kernel
sim-run lead-path --option O --path kernel
```

and then the pick's deep sweep:

```sh
sim-run lead-sweep --option kag-c0 --shard 0/3 --heal 200 --path kernel --configs tail,links --from 1001 --count 10000   # and the two other shards
sim-run lead-cover --option kag-c0 --path kernel --sweep-only --configs tail,links --count 10000 <the three shard files>
```

It ended `FAILED leader-path`, exit 1. `lead-cover` failed three times, each time by its `FAIL lead repeats` line alone; no other step failed.

**The files.**

| File | What it holds |
|---|---|
| [runs.txt](runs.txt) | per option: the scripts' failing line, their last line and the line that reads them; per configuration its `sweep`, `order` and `repeats` lines, the last with both counts; the sweep's `ok` line and the `repeats` verdict; then the deep sweep's, each line with `deep:` before it |
| [cover.txt](cover.txt) | per option: the 31 minima, the monitors' line and the cover's last line |
| [plants.txt](plants.txt) | for the pick, one line per rule id the kernel switches off (33) with each part of its row, one line for each of s01, s02 and s13, the count of the page's plants, T4 and the plants' `ok` line; for the control, s01, s02 and its `ok` line |
| [path.txt](path.txt) | the cost behind a call, per option |
| [scripts.txt](scripts.txt) | every line of the scripts' run, per option, each script with no plant |
| [table-dial-1000.txt](table-dial-1000.txt) | beside the record, judging nothing: the table dial's check on the model's path over seeds 1 to 1,000 of each configuration for each option, the 16,000 seeds of the two options' sweeps and not the deep sweep's 20,000, run after the record ("Point 3", below, and the last section) |

## What it gave, by the reading

The six conditions, each as the page writes it for the kernel.

1. **Green on all its seeds.** `kag-c0`: 8,000 seeds, 1,000 of each configuration, 0 red; the deep sweep, seeds 1,001 to 11,000 of `tail` and of `links`, 20,000 seeds, 0 red. `ka-c0`: 8,000 seeds, 0 red. The longest heal took 104 of the 200 calm ticks (`free` for the pick, `tail` for the control and in the deep sweep); no seed went over 200 *(measured: runs.txt)*. **Met.**
2. **`kag-c0`'s `order` count after a definite answer is 0 in every seed.** 0 in each of the 8 configurations and in both deep sweeps *(measured: runs.txt, the `order` lines)*. **Met.**
3. **Its count after `unknown` is recorded, and judges nothing.** 0 after another answer, in each of the 8 configurations and in both deep sweeps *(measured: runs.txt, the `order` lines)*. Recorded.
4. **Every plant that applies to `kag-c0` and can run on the kernel is caught.** 30 of 30: 27 of 27 on kernel switches, each by its id's row, each part in a process of its own and each part reached; and s01, s02 and s13, by their rows on the page. The seven rows step D4 wrote or widened: `stream-numbers.5` (s03) by `append` in `base`, `tail` and `late-hand-in`; `stream-numbers.8` (s10) by `answers` in `tail` and `call-unknown`; `writer-judging.10` (X5, s15) by `answers` in `base`, `calls` and `answer-timing`; `stream-numbers.12` (s04) by `judge` in `calls`; `stream-numbers.13` (X4) by `judge` in `calls` and `late-hand-in`; `writer-judging.9` (M5) by `judge` in `calls` and `sell-race`; `stream-numbers.16` (s19) by `judge` in `calls` and `call-behind`. s01 by `finish`, s02 by `streams`, each at seed 1 of `links` and in `call-unknown`; s13 by `finish` at seed 1 of `calls` and in `nested` *(measured: plants.txt)*. **Met.**
5. **The minima: 31 of the 33.** 31 of 31 read, all met; the free list's two are not read *(measured: cover.txt)*. **Met.** The cover's last line still says `FAILED`: that is point 3's count, which the frame made a failure of the cover.
6. **`lead-path`'s cost behind a call is recorded for `kag-c0` on the kernel.** 12: each of the two writes behind the call took 4 copies, 4 commits and 13 ticks. The model's was 12 *(measured: path.txt)*. Recorded. The control's is 0, one copy and 4 ticks each.

Beside the six:

- **The scripts.** 20 of 21 pass with no plant under each option, and `remove-add-write` alone fails, for the free list: `ok lead scripts-read` for both *(measured: runs.txt, scripts.txt)*. Each script a row names fails with that row's id off *(measured: plants.txt, the script parts)*. **As the reading wants.**
- **T4.** 33 of 33 switchable ids caught, 31 of them by a monitor in every part, against a bar of 29. The two not caught by a monitor in every part: `row-store.2`, by the minimum (`from-parts` 0 with the id off, 68,906 with every rule on, the floor 2,000 over 200 seeds), and `row-store.9`, by `rows` in `cut` and by a kernel fault that names `row-store.2` in `cut-and-replace`. `shape-rule.3` is reached, and caught by `judge` at seed 5 of `bytes` *(measured: plants.txt)*. **Met.**
- **The control.** Its `order` count after a definite answer in `calls` is 58,763, above 0, so the pick's 0 is not vacuous; over the 8 configurations it is 193,781. Its 2 plants, s01 and s02, are caught, and it takes no kernel plant *(measured: runs.txt, cover.txt's `control-order` line, plants.txt)*. **As the reading wants.**
- **No call judged a repeat (the reading's point 3).** **Not met**, below.

## Point 3: the count of call asks judged a repeat

The reading says: this world sends no copy of a call a leader took, so the count of call asks judged a repeat is 0 in every seed of both options; a seed where it is above 0 is a finding, read before any other result.

**The count** *(measured: runs.txt, the `repeats` lines)*:

| Run | Call asks judged a repeat | In seeds | By configuration (the first such seed) | Of them copies of a call a leader took |
|---|---|---|---|---|
| `kag-c0`, 8,000 seeds | 90 | 87 | `calls` 2 (628), `lag` 60 (18), `links` 28 (33) | 0 |
| `ka-c0`, 8,000 seeds | 62 | 62 | `base` 1 (406), `calls` 1 (974), `cut` 1 (589), `lag` 34 (31), `links` 24 (80), `listen` 1 (279) | 0 |
| `kag-c0`, the deep sweep, 20,000 seeds | 205 | 202 | `links` 205 (1150), `tail` 0 | 0 |

**The second count** *(measured: runs.txt, the `repeats` lines; since the second run)*. The last column is the frame's (m): of the call asks judged a repeat, the copies of a call a leader took, "took" read at its widest (some judge, on any server, in any term, before the copy or after it, gave a copy of the call the verdict `Call`, or logged its end record), read at each seed's end. It is 0 in every configuration of the three runs, 36,000 seeds. Above 0 it would fail the cover by a line of its own, `FAIL lead repeats-taken`; no such line is printed. The first count still fails the cover, as point 3 is written. `sim-run lead lag 18 1 --option kag-c0 --path kernel` now prints `call asks judged a repeat: 1, of them copies of a call a leader took: 0`.

**A seed replayed: `lag`, seed 18, `kag-c0`** *(replayed: `sim-run lead lag 18 1 --option kag-c0 --path kernel`, which is green and prints `call asks judged a repeat: 1`; the steps below were read outside the repo, with prints added to a copy of the world)*. A client's call, number 49 of its stream, is refused `gap` eight times, each time by the leader of its group, since an earlier number of the stream has not come yet. No leader ever takes it. At tick 195 the client sends its ninth copy. At tick 196 the call's one deadline comes, 77 ticks after it was made: the client tells itself `unknown` and does not send the call again (`error-shape.3`), and the call's number becomes a hole (`stream-numbers.14`). At tick 198 the client's next write, number 50, goes again and names 47 as the number before it, so it passes the hole; the leader takes it, and the stream's mark is 50. At tick 200 the ninth copy of the call, still on its way, reaches the leader. Its number, 49, is at or below the mark and no answer is kept for it, so the leader judges it a repeat and, once the log end it was judged on commits, at tick 210, answers it `skipped`, never applied (`stream-numbers.8`). The client has the call's last answer already and drops that one.

**Every one of them is of that kind, as far as it was read** *(read outside the repo: the same prints, every seed of the three runs above on the kernel's path)*. Each of the 357 call asks judged a repeat is a late copy of a call that no leader had taken, in any term, on any server, at any time in its seed: 90 of 90 for the pick, 62 of 62 for the control, 205 of 205 in the deep sweep. None is a copy of a call a leader took, and no run of any of these calls was live. In each, the client had already told itself `unknown` when the copy was judged, and the kernel and the plain model both judged the copy a repeat. 175 of them came through a relay and 182 straight from their client.

**Who is wrong, by the spec.** Not the kernel and not the plain model: they judged each of these copies alike, in every seed, and by the rules. `error-shape.3` has a call with no definite answer by its timeout told `unknown` once a copy has left the client. `stream-numbers.14` makes that call's number a hole, which the writer's next write passes. `stream-numbers.8` answers an ask at or below its stream's mark `skipped`, never applied, once no answer is kept for it. So a copy of the call that is still on its way must be judged a repeat and never run, and that is what the hole is for. The line that is wrong is the reading's own: it takes "no copy of a taken call is sent again" (reading E11, which holds here) to mean that no call ask is ever judged a repeat. A late copy of a call that was never taken is one, on the model's path as on the kernel's: on the model's path with its table of running calls on, seed 18 of `lag` judges the same copy a repeat at the same tick *(replayed outside the repo)*.

**Do the two frames part there?** The reading counts these asks because the kernel builds no table of running calls, and the model's record ran with one: the two part only at a copy of a call whose run is live. None of the 357 is such a copy, since none of their calls was ever taken. Run again beside this record *(measured: [table-dial-1000.txt](table-dial-1000.txt); it judges nothing)*: the table dial's check of the reading's point 4, with the committed runner, over this record's whole block of seeds on the model's path, each seed with the model's table on and then off (`sim-run lead-dial --option O --count 1000`). All 8,000 seeds of `kag-c0` and all 8,000 of `ka-c0` give the same events and the same trace hash both ways. So in these seeds the model with its table and the model without it never part, and the table's check makes no copy wait.

**What is open.** The reading's point 3 is not met as written, so the record does not pass, and stage D's merge waits on it. The builder changes neither the reading nor the count. Two ways on are the owner's: take this record with point 3 read as above, or write point 3 again for what parts the two frames, a copy of a call a leader took, and run the record again by it ([card 0013](../../../../spec/cards/0013-stage-d-repeat-count.md)).

## Against the model's record, line by line

As the frame said before the run, each line of `runs.txt` and `cover.txt` was compared with the model's record's line for the same option ([results/](../), `runs.txt` and `cover.txt`). This judges nothing.

The lines the frame named differ: each digest, the words `, kernel path`, the scripts' lines, the `repeats` lines, the free list's two minima and the count of minima, and `plants.txt`.

Other lines differ too, which the frame did not name. With calls, the kernel's path does not give the model's path's seeds count for count, as it does writes-only. Of the 39 other lines of `runs.txt`, 19 are the model's and 20 are not: every `order` line's count of pairs checked (the pick's `base`: 25,941,472 here, 25,943,561 on the model), with the control's two counts of breaks (`calls`: 58,763 and 50,021 here, 58,258 and 50,573 on the model), and the longest heal in `calls` (103 here and 102 on the model for the pick; 102 and 99 for the control). Each configuration's seeds, its red count, the earliest breaking seeds and their ticks, and every other longest heal are the model's. In `cover.txt` nearly every minimum's count differs by a little, and every one is met on both.

**The first difference** *(read outside the repo: `base`, seed 22, `kag-c0`, with prints added to a copy of the world, on both paths)*. Up to tick 57 the two paths give the same judgements and the same answers, one for one. At tick 57 one commit on a leader releases four answers on both paths, the same four, the `ok` of a call that ended among them. The model's path hands the call's `ok` on third and the kernel's hands it on last. The `answers` monitor compares a step's answers as a set, so both pass. But the world's network draws each message's delay in the order the messages are sent, so the call's `ok` reaches its client at tick 58 on the model's path and at tick 59 on the kernel's, and the seed goes another way from there. Seven more seeds were read the same way. In `base` 94 and 99, `calls` 1 and 2 and `links` 3 the first difference is again one commit's answers, the same set in another order. In `base` 34 and 93 it is two answers that reach their clients in another order at one tick, an `unknown` among them; the step that released them was not printed. `tail` seed 5 gives the same lines on both paths.

In the seeds read, the answers that change places go to different sessions, each on a link of its own, and no rule fixes an order between them. So this is the simulator's network reading an order the spec leaves free, not a difference in what the kernel answers. It is written here because the reading says the two frames give the same seeds, and count for count they do not.

## What two reviews of this record corrected (2026-12-13)

The text above stands as it was written. Where a sentence above and this section differ, this section is right. No number of the record moves, and the verdict stays: point 3 is not met as written, and how the record is read is with the owner.

- **"A call that no leader ever took", made exact.** For each of the 357: no judge on any server, in any term, ever gave any copy of the call the verdict `Call`, before the late copy or after it, on the kernel or in the plain model; and no call was taken under another id with the same stream, slot and number. That is what "took" means here. It does not mean that no judge ever saw the call. Each late copy is a second or later copy of its call, and earlier copies of most of them were refused with a code that leaves no record and no run. For the two options' 152, the pick's 90 and the control's 62: `gap` to an earlier copy of 74 and of 50, `no-leader` of 47 and of 41, `retry` of 4 and of 0. One call can be in more than one of the three, and none of the 152 is a first copy *(read outside the repo, by two readings made apart: the builder's prints, and a review's own prints of every answer sent)*.
- **"Reading E11 holds" is too wide.** Only E11's second half holds: no copy of a call a leader took is sent again. Its first sentence, "No call is ever answered `skipped` in this world", is not true. Each of the 357 is answered `skipped`, and the model's own path gives such answers too ([the page](../../README.md), reading E11's dated paragraph, and the frame's (o)). So "the sentence that is wrong is this reading's own" is too narrow as well. Two sentences are wrong: E11's first, and the reading's point 3, which rests on it. The kernel and the plain model are right by the rules, as said above.
- **"The record's whole block" is too wide.** The dial's check that was run again covers seeds 1 to 1,000 of each configuration for each option: the 16,000 seeds of the two options' sweeps. It does not cover the deep sweep's 20,000 seeds, where 205 of the 357 are. And it runs on the model's path, whose seeds with calls follow another course than the kernel's ("Against the model's record", above), so it reads the model's seeds of those numbers, not the kernel's runs of them. What it shows is this much: in those 16,000 seeds on the model's path, the model with its table and the model without it never part. That the two frames do not part at any of the 357 does not rest on the dial. It rests on the reading of each one: no judge ever took the call, so no run of it was ever live.
- **"The same answers, to different sessions" is true only of the eight seeds read.** A review read more seeds. Where one commit or one loss answers several calls, the kernel's answers leave in the order the calls were taken (the kernel's design, 2.5), and the model's path's by session and ask number. So two answers to one session on one link change places too. Under the pick, in seeds 1 to 150 of each configuration, 577 of the 1,200 seeds have a step where the kernel's answers to one session are not in the plain model's order: first at a commit in 470 of them and at a loss in 107. The answers that changed places were a call's `ok` 937 times, `threw` 66 times and `unknown` at a loss 258 times. Under the control, 3,939 of the 8,000 seeds have such a step *(read outside the repo, by a review's own prints)*. The `answers` monitor compares a step's answers as a set (`crates/sim/src/lead_monitor.rs`), so it is green on both orders. No rule in the ledger and no line of SHAPES names an order among the answers one step sends; the kernel's design fixes the kernel's own. Whether the order of several answers of one commit to one session is a promise to a client is open, and it is not decided here ([spec/NOTES.md](../../../../spec/NOTES.md), question J).
