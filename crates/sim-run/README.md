# sim-run

The native runner of the simulator. No Node, no fold: the fast loop for
kernel rules.

    cargo run -q --release -p sim-run -- seeds <start> <count>          # one line per seed: seed, events, trace hash
    cargo run -q --release -p sim-run -- fresh <start> <count>          # the same for the fresh-world scenario
    cargo run -q --release -p sim-run -- time  <start> <count> <reps>   # times the seeds, one line per repeat
    cargo run -q --release -p sim-run -- lead <config> <start> <count> --option <O> [--plant <P>] [--heal N] [--writes-only] [--path model|kernel]
    cargo run -q --release -p sim-run -- lead-plants --option <O> [--max N] [--only id,...] [--heal N] [--writes-only] [--path model|kernel]
    cargo run -q --release -p sim-run -- kernel-plant <id> <part> --option kag-c0 [--writes-only] [--max N] [--heal N]
    cargo run -q --release -p sim-run -- lead-scripts --option <O> [--writes-only] [--path model|kernel]
    cargo run -q --release -p sim-run -- lead-scripts-read --option <O> <file>
    cargo run -q --release -p sim-run -- lead-path --option <O> [--path model|kernel]
    cargo run -q --release -p sim-run -- lead-sweep --option <O> [--shard i/n] [--from S] [--count N] [--configs a,b] [--control] [--heal N] [--writes-only] [--path model|kernel]
    cargo run -q --release -p sim-run -- lead-cover --option <O> [--control] [--sweep-only] [--configs a,b] [--count N] [--writes-only] [--path model|kernel] <files...>
    cargo run -q --release -p sim-run -- lead-dial --option <O> [--from S] [--count N] [--configs a,b]
    cargo run -q --release -p sim-run -- kernel-events [--off <id>]
    cargo run -q --release -p sim-run -- full <config> <start> <count> [--plant <id>] [--readers] [--every <n|off>] [--threads <one|group>]

`lead` runs the leader-path model ([models/leader-path](../../models/leader-path/README.md)): one
line per seed (seed, events, trace hash), then `ok lead <config> <O>: <count> seeds`. A seed whose
monitor fires stops the run with `FAIL lead <config> <O> seed <s>: <the monitor's message>` and exit
code 1; replay it by its seed. `--option` names one stream option of
[models/call-stream](../../models/call-stream/README.md), such as `ka-c0`; there is no default.
The options built are K-a with C0 (`ka-c0`, the control) and with C1 (`ka-c1`), K-a-gap with C0
(`kag-c0`) and K-b-gap with C0 (`kbg-c0`); the others are refused. `--plant` switches on one
planted mistake by the page's id, such as `M1o`. On its error
stream it prints the run's counts, what the paths counted, how many times each monitor compared,
and what the `order` monitor counted: pairs whose order broke after a definite answer, after any
other answer, and pairs checked after a definite answer. Then the calls with a row that took their
last answer and how many of them were told `unknown` (of every session, then of the clients), and
the calls whose `ok` a relay passed back. Each pair is checked again at the end of
the seed, once every copy has applied every entry, since an answer may leave before any copy has
applied what it rests on. All eight configurations of the page are built. A ninth, `bytes` (V5-51), is named only by `lead` and the kernel's plant of `shape-rule.3`, and a tenth, `shapes` (V5-59, since SR2b), only by `lead` and the plant of `shape-rule.2`; no sweep runs either.

`--heal N` sets the end-of-seed heal of `lead`, `lead-sweep` and `lead-plants`: after the
configuration's ticks every link heals and every server restarts, and the seed has at most N calm
ticks to settle, or `finish` fires. The default is the page's 200. Any other value is a dial for a
recorded run, never a new default: the lines then name it (`ok lead <config> <O>: <count> seeds,
heal N`, and the same `, heal N` on the last lines of `lead-cover` and `lead-plants`). The scripted
scenarios and the `call-behind` path keep their own dials. A seed that settles within 200 calm
ticks gives the same bytes under any longer heal.

`lead-plants` runs each built planted mistake that applies to the option on its configuration
from seed 1 until a seed is red with the plant and green without it (at most `--max` seeds, 200 by
default), then each scripted scenario that names it. A seed red both with the plant and without it
is skipped and the next seed tried; it is no catch and does not count toward `--max` (decision
E13). The line names the seeds skipped, `(skipped, red without the plant: seed <s>, ...)`. Since
the fix round of step D4's reviews a hunt has an end: it skips at most `--max` seeds too, and then
ends with nothing caught, so a hunt that meets only such seeds runs at most `--max` of them, each
twice, and its plant reads as not caught (E13's dated line; before, such a hunt never ended). A line
`caught <id> <rule> caught by <monitor> at seed <s> of <config>; scenario <name>: caught by
<monitor>` each, then `ok lead plants <O>: N of N planted mistakes seen`. A plant not caught, or
first caught by a monitor outside its row on the page, is a `FAIL plant` line. `--only id,...`
runs only the plants named; an id that names no plant the run holds (an unknown id, or with
`--writes-only` one that is not a stage-B plant, such as s09) is refused, and the mode exits 2
having run nothing.

`lead-scripts` runs each scripted scenario with no plant, which must pass, then with each built
plant that applies to the option and names it, which must be caught by a monitor in its row. It
ends `ok lead scripts <O>: N of N`.

`lead-path` runs the scripted path `call-behind` with the page's dials and prints `path <O>
write-p copies <c> commits <m> ticks <t>; write-q copies <c> commits <m> ticks <t>; cost <n>`, then
`ok lead path`. models/call-stream's second tie-break reads the cost. The cost behind a call is
read only with calls, so `--writes-only` is refused here (exit 2).

`lead-sweep` runs the seeds of each configuration (by default seeds 1 to 1,000 of all eight). With
`--shard i/n` it runs only the seeds whose distance from the first is `i` modulo `n`, so `n`
processes run disjoint seeds. One line per seed (configuration, seed, events, trace hash, the calm
ticks its heal took). A red
seed prints `FAIL lead sweep <O> <config> seed <s>: <message>` and stops that configuration; the
others still run. After each configuration it prints the lines `lead-cover` sums: `cover` (one
counter of the page's coverage minima), `seen` (what each monitor compared), `order` (breaks after
a definite answer and after another answer, pairs checked, and the earliest break as
`seed@tick`), `heal` (the longest heal, the heal dial, and the seeds whose heal took more than the
page's 200 calm ticks), `calls` (decision E9's counts) and `digest` (a sum over the seeds, the same
whatever the sharding). It ends `ok lead sweep <O>: <seeds> seeds, 0 red`. `--control` goes with
`ka-c0` alone.

`lead-cover` sums the shard files: one `sweep` line a configuration (seeds, red seeds, the digest,
`longest heal <t> of <dial>, over 200: <seeds>`) and one `order` line (the earliest
break is the seed and tick at which a break could first be seen), then a check that the seeds add
up: each configuration asked for (`--configs`, by default the page's eight) is there with all its
`--count` seeds (by default 1,000) unless a red seed stopped it, and no other is there, so a shard
that died part way or a configuration left out fails the sweep (`FAIL lead sweep <O>: lag was not
run`). Then the merged `ok lead sweep` line,
then each minimum of the page in its configuration (`met` or `MISSED`; the rows "under test" are
skipped for the control, and the control's own `order` count after a definite answer in `calls`
must be above 0), a check that every monitor compared something in every configuration its row
names (`mirror` only in `listen`), and `ok lead cover <O>: N of N minima met`. Counters of asks
count asks made, not copies sent. The minimum on `transfer-drop` runs that scenario.
`--sweep-only` prints the sums alone (the deep sweep). It reads only lines that name one of the
page's eight configurations in their place, so no `FAIL` line, such as a shard's last line `FAIL
lead sweep <O>: <seeds> seeds, <red> red`, is ever read as a configuration.

`--writes-only` runs the page's writes-only reading (models/leader-path, "The kernel's readings",
Stage B) in `lead`, `lead-sweep`, `lead-cover`, `lead-scripts` and `lead-plants`. Each call a
configuration draws is made a whole-row set on the key the call was aimed at, with a guard drawn as
for any write, and server code makes no asks. A client still makes every draw, and server code
draws as it does in the heal (it skips the draws of the asks it no longer makes, which feed nothing
else), so a seed changes only where it drew a call (and in `calls` where server code ran): a seed
that draws no call gives the same trace hash with and without the flag. The last lines end
`, writes-only`. `lead-sweep` also prints
`world <config> writes-only` after each configuration, and `lead-cover` fails a sweep whose shards
were run the other way (`FAIL lead sweep <O>: tail has 1 of its 4 shards run with calls`), so the
two readings' files are never summed as one. With the flag `lead-cover` reads the reading's 19
minima, and asks every monitor to compare something but `calls`, `reads` and `mirror` in every
configuration, and `reads` and `mirror` in `listen`. `lead-scripts` runs the 10 scenarios with no
call and no free list, each with the stage-B plants that name it. `lead-plants` runs the 21
stage-B plants on their configurations, writes-only, then their scenarios of that reading. s10 is
counted only if reached (the kernel's design, 4.1). On the model's path a seed reaches it when,
with the plant on, a repeat's kept answer waits on an entry not yet committed (`Plant::reached`).
Caught, it counts. Reached on a seed tried and never caught, it fails (`NOT caught in 200 seeds of
tail, though N of them reached it`). Reached on no seed tried, its line is `unproven s10 ...: not
reached in N seeds of tail` and it counts neither way, and the last line says `, 1 unproven: not
reached`. The control `ka-c0` is
read only with calls, so the flag refuses it. Without the flag nothing changes.

`--path model|kernel` names the path each copy runs (the kernel's
[design](../kernel/DESIGN.md), 5.3): `model`, the model's own and the default, or `kernel`, the
[kernel](../kernel/README.md) driven through its door by `sim`'s `KernelPath`. Without the flag, or
with `--path model`, nothing changes. `lead`, `lead-sweep`, `lead-cover`, `lead-scripts` and
`lead-plants` take the kernel's path, and their last lines end `, kernel path`. `lead-sweep` also prints `path <config>
kernel` after each configuration, and `lead-cover` fails a sweep whose shards ran on the other path
(`FAIL lead sweep <O>: base has 1 of its 2 shards run on the model's path`), so the two paths' files
are never summed as one. On the kernel's path `lead-scripts` runs each scenario with no plant only,
since the kernel's plants run their scripts in `lead-plants` (since step B9), and `lead-cover` reads the minimum on `transfer-drop`
from that script run on the kernel's path (since step B7). Since step D4 `lead-path` takes the kernel's path too, for `kag-c0` and for
the control: it prints the path's line and ends `ok lead path, kernel path`. Since the fix round of step D4's reviews a run the runner
names the kernel's must put steps through the kernel's door: `lead-path --path kernel` and each of the client's and the world's plants in
`lead-plants --path kernel` read the count of steps the adapter put through `Group::step` (`sim::lead_kernel::door_steps`) before and
after, and a run that moved none fails with `no step went through the kernel's door, so the run was not the kernel's`
(`FAIL lead path <O>: ...`, exit 1; a plant's line, and its run `FAILED`). Those two print the same lines on both paths,
so before this only the label said "kernel". Since step B8 every input a writes-only seed gives is built, the take, the
listen and the reads among them, so a writes-only seed runs whole: `lead base 1 2 --option kag-c0
--writes-only --path kernel` ends `ok lead base kag-c0: 2 seeds, writes-only, kernel path`, and
`lead-scripts --option kag-c0 --writes-only --path kernel` ends `ok lead scripts kag-c0: 10 of 10,
writes-only, kernel path`. With calls, `lead-scripts --option kag-c0 --path kernel` ends `FAILED
lead scripts kag-c0: 20 of 21, kernel path`, and exits 1. Since step D1 the kernel takes a call,
since step D2 a hand-in, and since step D3 it refuses an ask behind a live call `retry`, as the
plain model does, so `call-behind` and `nest-pipe` pass too. Only `remove-add-write` fails, since
the free list it needs is the model's alone (slice 3). A whole seed with calls runs to its end:
`lead calls 1 2 --option kag-c0 --path kernel` ends `ok lead calls kag-c0: 2 seeds, kernel path`.
On the kernel's path `lead-cover` needs `--path kernel` too, or it fails the sweep's files as run on
the other path. `kag-c0` is built for the kernel, and since step D3 the kernel's path runs the
control `ka-c0` too, as `kag-c0` with `stream-numbers.16` switched off for the whole run; any other
option is refused by name. On the kernel's path a model's plant is refused by name, and so is a
kernel plant under the control, since the switch holds one rule id.

`lead-plants --path kernel` (since step B9; the design, 4.5 and B9's row) runs the kernel's plants,
one row for each rule id the kernel can switch off, on `kag-c0`: with `--writes-only` `sim`'s
`KERNEL_PLANTS`, stage B's 29 rows, and since step D4, with calls, `KERNEL_PLANTS_CALLS`, the 33 rows
of the page's record (the design, 4.2; below). `--only` names rule ids. Each part of a row, a configuration's
seeds or a script, runs in a process of its own, `sim-run kernel-plant <id> <part>`, with the id
switched off and `RULE_HIT_FILE` naming a fresh file, which the `rule` crate makes the first time the
id's marker is reached with the id off. So a part counts as caught only if its own process reached the
marker: that is the hit proof. A configuration's part runs as a model plant does, seeds from 1 until
one is red with the id off and green with every rule on, at most `--max`, a seed red both ways skipped
(E13); a script runs once. A part is caught when its first panic is a monitor of its row, or a kernel
fault whose panic names an id its row names; `row-store.2`'s part, whose row names the `from-parts`
minimum, runs every seed both ways and is caught when no seed is red, the counter is under the page's
number scaled to the seeds tried with the id off, and meets it with every rule on. A part that reached
the marker and caught nothing, or was first caught outside its row, is a miss, and the line names what
caught it (`reached, caught by judge at seed 1, outside its row: ...`); one that never reached the
marker is `not reached`, and a catch in a process that never reached it fails the hit proof. A row is
`caught` when every part is; `stream-numbers.8` and, since the kernel's B11c fixes, `shape-rule.3`, counted only if reached, are `unproven` when no part
reached them (`shape-rule.3`'s marker is reached by every field write; since V5-51 its row runs on `bytes`, a ninth configuration whose seeds write bytes and then a field write below them, so it is caught; the design's 4.1; since SR2b `shape-rule.2`'s row runs on `shapes`, a tenth, whose seeds write arrays, texts, numbers and null and then field writes and removes below them). Without `--only` the run then prints the stage-B count (`stage B: N of 17 ids with page plants
caught`) and the T4 line (`T4: N of 30 switchable ids caught, M of them by a monitor in every part;
the bar is 26: met` or `NOT met`; the bar is 85 % of the rows, rounded up, worked out from their count). It ends `ok lead plants kag-c0: N of N rule ids caught, writes-only,
kernel path` only when every row run is caught, and otherwise `FAILED`, with exit 1. At step B9 it ended `FAILED`, T4 at 23 of 28 (the design's 7.2, "T4 under its bar at stage B").
Since the owner's answer on that point (V5-47), with four rows widened after the run, it ended `ok`, 28 of 28;
with `shape-rule.3`'s row (V5-50), it ended `ok`, 29 of 29; since SR2b `shape-rule.2`'s row makes 30, whose full run is not read yet. Every
run is read by its last line and exit code, as the design's 5.4 gate 10 says. A part's process ends with one line, `part
caught <by> ...` (exit 0) or `part missed ...` (exit 1).

**With calls (since step D4; the design, 4.2 and 5.3;
[models/leader-path](../../models/leader-path/README.md), "The frame of the kernel's record with
calls").** Without `--writes-only`, `lead-plants --path kernel --option kag-c0` reads the 33 rows
with calls, each part in a process of its own as above, with calls and server code: stage B's 29,
three of them joined with the row of the page plant they gain (`stream-numbers.5` with s03,
`stream-numbers.8` with s10's own script and counted whether reached or not, `writer-judging.10`
with s15), then `stream-numbers.12`, `stream-numbers.13`, `writer-judging.9` and
`stream-numbers.16`. `kernel-plant <id> <part>` takes a part of the table the run reads: a row with
calls without `--writes-only`, a stage-B row with it. Then it runs the page's plants that switch
nothing in the kernel, the client's s01 and s02 and the world's s13, on the kernel's path with every
rule on, in its own process, each by its row on the page as a plant runs on the model's path, with
the model's line (`caught s13 stream-numbers.15 caught by finish at seed 1 of calls; scenario
nested: caught by finish`); `--only` takes those three ids too. Without `--only` it prints the count
of the page's plants (`the page's plants: 30 of 30 caught: 27 of 27 on kernel switches, 3 of 3 of
the client's and the world's`; a plant on a switch is caught when every row that carries it is),
then T4 of the 34 rows (33 until SR2b), whose bar is 29. It ends `ok lead plants kag-c0: 34 of 34 rule ids caught,
3 of 3 of the client's and the world's plants caught, kernel path`, or `FAILED` with exit 1 when a
row is missed or one of the three is not caught by a monitor of its row. For the control,
`lead-plants --path kernel --option ka-c0` runs s01 and s02 alone (s13 does not apply to it) and no
kernel plant, since the control's one switch is in use, and ends `ok lead plants ka-c0: 2 of 2 of
the client's and the world's plants caught, no kernel plant under the control, kernel path`;
`kernel-plant` refuses the control.

On the kernel's path with calls, `lead-sweep` also prints `repeats <config> asks <N> seeds <K>
first <S> taken <M> taken-seeds <J> taken-first <T>` after each configuration. The first three
are the call asks a leader's copy judged a repeat in the shard's seeds, the seeds with one, and
the first such seed or `none` (the stage-D reading's point 3: no call may be judged a repeat).
The last three are the second count, since the fix round of step D4's reviews (the leader-path
page's frame, (m)): of those asks, the copies of a call a leader took, read at each seed's end,
"took" at its widest (any judge, any server, any term, before the copy or after it). `lead` and
`lead-sweep` read a seed's two counts in one place (`count_seed`). `lead-cover --path kernel`
sums them: a line `repeats <config> <O>: call asks judged a repeat N, in K of S seeds; the first
such seed: ...; of them copies of a call a leader took M, in J seeds; the first such seed: ...`
after each configuration's `order` line, and after the sweep's last line `ok lead repeats <O>: 0
call asks judged a repeat in <S> seeds, 0 of them copies of a call a leader took, kernel path`.
A shard with no count (a line of the older form, with no second count, is no count) gives a
`FAIL lead repeats ...` line and fails the cover, with `--sweep-only` too. A second count above 0
fails the cover by a line of its own: `FAIL lead repeats-taken <O>: <M> copies of a call a leader
took judged a repeat in <J> of <S> seeds, kernel path; the first of each configuration: ...`.
A first count above 0 does not fail the cover, since the owner's answer to card 0013 (V5-52; the
frame's (p)): it is printed in the count's last line, which holds both counts, `ok lead repeats
<O>: <A> call asks judged a repeat in <K> of <S> seeds, 0 of them copies of a call a leader took,
kernel path; the first of each configuration: ...`, and which begins `FAIL` only when the second
count or a shard's missing count has failed. `lead` prints both counts of its seeds on
its error stream, on the kernel's path only (`call asks judged a repeat: <N>, of them copies of a
call a leader took: <M>`). The model's path prints none of these lines.

Since the same fix round `lead-cover` also reads which option each shard ran, from the shard's
own last line (`ok lead sweep <O>: ...` or `FAIL lead sweep <O>: ...`), on both paths: a shard of
another option fails the sweep (`FAIL lead sweep <O>: the shard <file> ran <other>, not <O>`),
and so does a file that does not end with a sweep's last line. And for an option under test it
fails the sweep on an `order` count after a definite answer above 0 (`FAIL lead sweep <O>:
<config> has <N> pairs broken after a definite answer, and <O> is under test`); the control is
not held to it, since its count must be above 0. Before, a cover of the control's shards under
the pick's name read `ok lead sweep` (the frame's (n)). On the kernel's path with calls
`lead-cover` reads 31 minima, the page's 33 less the free list's two (`places-given`,
`places-held`), which wait for slice 3; for the control, those less the one under test, with the
control's own check.

`lead-scripts-read --option <O> <file>` reads the lines of a `lead-scripts --option <O> --path
kernel` run with calls, kept in a file, as the kernel's record reads them. That run ends `FAILED
lead scripts <O>: 20 of 21, kernel path` with exit 1, since `remove-add-write` needs the free list.
The read passes only on exactly that: each of the page's other 20 scripts passes, the one `FAIL`
line is `remove-add-write`'s, holding the removed place back, and the last line is that one. Then
it ends `ok lead scripts-read <O>: 20 of 21 pass, and remove-add-write fails for the free list
alone, kernel path`; anything else ends `FAILED lead scripts-read <O>: ...` with what it found, and
exit 1.

`lead-dial` is the check of the model's table dial (the kernel's design, 5.3;
[models/leader-path](../../models/leader-path/README.md), the stage-D reading's point 4). The dial,
`Config::call_table` in `sim`, is on in every configuration: a copy of a call whose run is live
waits for that run's answer. The kernel builds no such table in slice 1, so a world on the kernel's
path runs its model with the dial off, and no flag of this runner turns it on there. `lead-dial`
shows that the dial moves nothing on the model's own path. Each seed of each configuration, seeds 1
to 100 of all eight unless `--from`, `--count` and `--configs` say otherwise, runs with the dial on,
then with it off, and the two runs must give the same events and the same trace hash. It prints one
line a configuration (`dial base kag-c0: 100 seeds, 0 differ, digest <16 hex digits>`; the digest
is that of the seeds' lines with the dial on, as `lead-sweep` sums it), one `differs` line for each
seed whose two runs are apart or that is red, and ends `ok lead dial <O>: <seeds> seeds, 0 differ`,
or `FAIL lead dial ...` and exit code 1. It runs the model's path, with calls, and refuses `--path`
and `--writes-only` (exit 2).

`kernel-events` runs the kernel's event tables (the design, 5.2; `sim`'s `kernel_events.rs`) with
every rule on, one line a table (`table new-copy (E12): green`), and ends `ok kernel-events: N of N
tables green`. `kernel-events --off <id>` runs each table with every rule on, then again with that
rule switched off, in this one process. It ends `ok kernel-events --off <id>: it bites: K of N
tables red` only if every table is green with every rule on and some table goes red with the rule
off; else `FAIL kernel-events --off <id>: no table goes red, of N`. So a rule is seen to bite before
the world can run it (the design's gate 10). A test never switches a rule off in its own threads,
since the switch is one for the whole process: `tests/kernel.rs` runs the modes as processes of
their own. The crate turns on the `rule` crate's `switch-env`, so with `--off <id>` a file named
by `RULE_HIT_FILE` is made the first time that rule's marker is reached. `RULE_OFF`, which
`switch-env` also reads, switches nothing in any mode: the kernel's path and the tables set the
switch themselves before each call into the kernel, and a switch once set is never read from the
environment. A rule is switched off only by `--off`.

`full` runs seeds of the full-stack world (server/DESIGN.md 2.1, as built at S4a: each server's
Node with its groups and `flow`, a Raft drive, links that carry Node's frames) under the Rust
driver and its scripted clients, the stand-ins for `world/run.ts` and the TypeScript client. The
configurations are `base` and `solo`, writes only. One line a seed, `<config> <seed> <events>
<hash> heal <n> crashes <n> cuts <n> lost <n> gains <n>`, then `ok full <config>: <count> seeds`,
with `, <id> off` and `, readers` when those dials are given. `lost` counts the link messages the
world dropped, lost by the chaos or not deliverable, and `gains` the leads gained. A red seed stops
the run with `FAIL full <config> seed <s> tick <t>: <the monitor's message>` and exit code 1.
`--plant <id>` switches one rule off before each Node step. `--readers` gives each life local
readers (call 3) and a ring capped at one byte, which keeps one batch, so they are fed the log
below it. `--every <n>` puts a digest on each tape after every `n` inputs, 1 unless given, and
`--every off` gives tapes that record nothing (spec/RECORDER.md 5.1, as built at R4); the seed
lines stay the same for every `n`, and move only with `off`, since the trace folds the tapes'
digest. `--threads group`, the default, runs a kernel thread a group in each server, and `--threads
one` one thread for every group (spec/SHELL.md 2.15, HT3); each has its own lines. On its error
stream it prints a seed's outside steps, Node steps, events and native time, and the `every` it ran
with: the Rust half's share of the drain, provisional on this box. Then `refused <config>: <code>
<n>, ...`, the answers of each refusal code, and `handoffs <config>: 1 <n>, ..., 12 <n>`, each form of
kind 23 a Node stepped.

[models/leader-path/run.sh](../../models/leader-path/run.sh) runs all of it and ends `ok leader-path`.
`HEAL=N` runs its sweeps and plants at that heal and writes the run to `results/heal-N/`, never to
`results/`. `WRITES_ONLY=1` runs the writes-only reading instead: the scripts, the sweep, the cover
and the plants with `--writes-only`, no `call-behind` path and no deep sweep, into
`results/writes-only-model/`, never `results/`, with `scripts.txt`, every line of the scripts' run.
`CORE=kernel` (since step B10) adds `--path kernel` to each mode the script runs, and its record
never goes to the model's files. With `WRITES_ONLY=1` it runs only `OPTIONS=kag-c0` and writes the
kernel's writes-only record to `results/writes-only-kernel/`. Since step D4, with calls, it runs
`kag-c0` and the control `ka-c0` alone and writes the kernel's record to `results/kernel/`: there
the scripts' runs, 20 of 21, are judged by `lead-scripts-read` and kept whole in `scripts.txt`, the
`repeats` lines go to `runs.txt`, and `lead-path` and the deep sweep's cover run on the kernel's
path too.

The lines of `seeds` are what probe P2's byte check compares with the WASM
build's: [probes/p2](../../probes/p2/README.md). Since step B10 the seed lines of `lead-sweep
--option kag-c0 --path kernel --writes-only` are compared the same way, with the kernel inside:
[crates/wasm/compare.sh](../wasm/README.md) runs a shard of each configuration native and as WASM
and wants every line the same (the kernel's design, 5.4 gate 4).

It is a crate of its own so that the `sim` library stays free of `std`.

`cargo test --release -p sim-run` runs its own tests: how `lead-cover` reads a shard file and
checks that its seeds add up and that its shards ran one reading, the monitors the writes-only
reading asks for, decision E13's rule for a plant's catch, that a plant counted only if reached
fails when a seed reached it and none caught it, that `lead-plants --only` and `lead-path`
refuse what the run does not hold, the path dial, that `lead-path` takes the kernel's path and every mode refuses a path that is not one,
what the kernel's plants refuse with calls, writes-only and under the control, how the page's plants are counted by every row that carries them,
how a scripts run reads as the record only when the free list's script alone fails, how the counts of call asks judged a repeat are summed and must be none,
that a copy of a call a leader took judged a repeat fails the count by itself, that a seed's two counts are read from its world each by itself
(on real seeds where the second is above 0: the page's plant s17 under the pick, on the model's path, since the kernel's refuses that plant by name),
how a cover reads which option each shard ran and holds an option under test to its `order` count, that a run named the kernel's is held to steps
through the kernel's door, that a plant's hunt which meets only red seeds ends with nothing caught, that a plant of the world's caught outside its row is not caught,
how a kernel plant's part reads with and without its hit file, a row read from its parts, and what
catches a part (a monitor of its row, a kernel fault naming an id the row names, or nothing),
that the two paths' files are never summed as one, when `kernel-events --off` says a rule
bites, and that a mode run inside a test leaves the test binary's panic hook as it was (the runner
quiets it, so a seed's panic is reported on one line; in a test that would hide every later
failure's message), and that `full` refuses a configuration it does not hold. `tests/kernel.rs` runs the runner as a process: a writes-only seed runs whole on
the kernel's path, a `listen` seed's among them (since step B8; until then each stopped at the
take), the model's path prints the same with and without `--path model`, a sweep on the kernel's
path says so and goes green, the writes-only scripts pass on the kernel's path with no plant,
`read-between` and `listen-window` among them, the scripts with calls read under the control
`ka-c0` as they must with `stream-numbers.16` off (20 of 21 too, with `call-behind` at one copy of
each write and no cost, where `kag-c0` reads four copies and a cost of 12, and every other script
the same under both), the event tables are green while a rule no marker
holds does not bite,
and each rule step B4 marks (`fold-all.1`, `row-version.1`, `row-store.1`) turns the
apply's three tables red (from bytes, from tail rows and the follower's), and each step B6 marks turns its own table red: `writer-time.3` and
`batch-checksum.1` the seal's (E5), `writer-judging.2` and `.10` the commit's (E6), and
`row-store.2`, `row-store.9` and `stream-numbers.5` the apply's from tail rows (E7); and each
step B7 marks turns its own tables red: `writer-judging.3` the loss's (E9), `writer-judging.5` the
drop's (E5), the gain's (E8) and the loss's, `writer-judging.11` the drop's, and `row-store.9`, with
a site in the loss since B7, the gain's, the loss's and the cut's (E10) besides E7's. The loss's and
the cut's go red only through the site in the loss, so this test is where that site's marker bites.
Each rule step B8 marks turns its own table red, and only it: `row-store.3` the reads' (E13) and
`row-store.4` the listener's (E13). Since step B9 it also runs `kernel-plant` and `lead-plants --path
kernel` as processes: a part proves its hit file, a whole row passes, and an id caught only outside
its row fails the run.
Since step D4 it runs the record's modes with calls the same way: each part of the seven
rows that change or are new is caught by a monitor of its row in a process that reached the marker,
with its first catch pinned; a row of stage D is no row writes-only, and the control takes no
kernel plant; `lead-plants` with calls runs a row and one of the world's plants and counts both,
and fails when a part is not caught in the seeds tried; the control runs s01 and s02 alone;
`lead-path --path kernel` reads a cost of 12 under `kag-c0` and none under the control;
`lead-scripts-read` passes on each option's own run and fails on the other's, on a run with a
second script failing and on the model's; a sweep with calls on the kernel's path prints its
`repeats` lines, the model's path and a writes-only sweep print none, and the cover fails on a
shard with none and, since V5-52, on a second count above 0 and not on a first (before it, on
any count above 0); the cover with calls reads 31 minima on the kernel's path
and 33 on the model's; and `lead` prints the count on its error stream on the kernel's path alone.
Since the fix round of step D4's reviews: the two counts of a seed of the record are pinned (`lag`
seed 18 reads 1 and 0, seed 19 reads 0 and 0) and start again with each seed, in `lead` and in a
sweep's line; a planted line with a second count above 0 fails the cover by its own line, with a
first count of 0 too; a cover fails on a shard of another option, on a shard cut short, and on an
order break of an option under test, and not of the control; a plant of the client's or the
world's that is not caught fails the plants' run, under the pick and under the control; and
`lead-sweep` and `lead-cover` each refuse `--control` with the pick, and the control with no
`--control`, on both paths.
