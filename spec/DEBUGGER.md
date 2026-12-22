# The debugger, its recordings half: the picks, before its code

OPS-04 asks for a debugger that "opens captures and live clusters, with log positions, and replays any run". V5-65 met it in two halves. This page is the first half, slice 4's: a tool that opens a run's folders, simulated or real, lists every write by its log position, steps through it, and replays any run or any one call. It is built early, beside slice 2's pages, from parts slice 1 built: the recorder's tapes ([RECORDER.md](RECORDER.md) 2.6), the replay of a tape (2.7) and of one call (2.8), and the viewer (2.10, and on real dirs [SHELL.md](SHELL.md) 2.9). The live half, an attach to a running cluster, is slice 7's.

It adds no rule, no byte shape, no budget and no product code. It reads tapes and journals, as the viewer does, and changes nothing in them. Each line below is a builder's pick (V5-40), fixed before the first run; what the first runs change is marked *(changed in the build)*, and a check may only get stricter after a run. It also takes the first sketch's asks 2, 4 and 5 ([SKETCHES.md](SKETCHES.md) 1).

## 1. What it opens

`node world/debug.ts <folder> [<command>]` opens one run:
- **a world's kept trace**: a folder the runner's `--keep` writes (`run.txt`, tapes, journals, history). Each life is replayed by the WASM build, as the viewer does.
- **a real run's trace**: a folder `io`'s example `trace` writes: a folder a server, `s<k>`; in it, for each life by its epoch `E` and each of its kernel threads `k`, `<E>-<k>.tape` and `<E>-<k>.sent`, or `<E>-<k>.gap` with why there is no sent view; and for the life, `<E>.lines`, or `<E>.gap` with why there is none, `<E>.end` with why it ends early, and `<E>.threads`, how its groups sat on its threads: `one`, `group`, or `shared` and the most threads that share *(changed at slice 1b's HT6: a tape a kernel thread; [SHELL.md](SHELL.md) 2.15)*.
- **a real run's dirs**, with `--dirs <dir>... [--out <folder>]`: it runs `io`'s example `trace` on the dirs first, into `--out`, a new folder, or a fresh one of the system's temporary folder, then opens that. This needs the Rust toolchain; the other two need only Node.

The tool lives in `world/`, beside the viewer, as test code that builders use now. Slice 4's own page places its shipped form (in the package, with a real dir's lives replayed by the WASM build, and calls replayed as a tree); this first cut's parts move there. The command's name, and any words a user sees in it, are settled with the owner then.

## 2. The log: every write by its log position

`list [<word>...]` prints the log of each group, one line a record, from the batches some copy applied. Order: resources by name, then group, then index, then the record's place in its batch. Each line:

```
#<n>  <resource>/<group> <index>.<k>  <slot>:<seq>  v<version>  <what> <key>  <who>  <outcome>
```

- `#<n>` numbers the lines from 1, so a line can be named again.
- `<version>` is the version a user reads (`versionText` of the record's epoch and sequence; every epoch is 0 in slice 1). It is per partition, so many lines share it (sketch ask 5).
- `<what>` is `write` for a change record, `mark` for a deriver's bare mark, `refused <code>` for an outcome record, `skipped` for a record the reader steps over.
- `<key>` is the resource's name and the row's key, then its field path, as `orders/o12` or `totals/p4.sum`.
- `<who>` is who asked: in a world, `client <c>` (the history ties its stream to its endpoint) or `server <k>` for an own write; in a real run, `server <k> life <E> link <n>` (the link its first copy came on) or `server <k>`. A deriver's marked write reads `deriver on server <k>`.
- `<outcome>` is the answer to the write's latest copy: `done`, another code by name, `no answer`, or `answer lost with a tape's end` (section 4). *(changed in the build)* With no answer on any tape but a history line, the history's end, as `done (its history)`; and a write whose seal a tape's end lost (section 4) but whose answer is found reads `done; its seal lost with a tape's end`, so the log shows where to look.

After the log, a second part, **not in the log**: each write whose copies arrived but that no copy applied, with its latest answer. So every write the trace holds is listed once, in the log or after it.

**Search.** Each word given to `list` keeps a line when the word is part of its key, or is its version (`v11` or `11`), its position (`<slot>:<seq>`), its attempt (`<slot>/<number>`), or its log place (`<resource>/<group>:<index>`). Several words must all match. *(changed in the build)* A word may also be part of its outcome, so `list lost` finds section 4's writes.

## 3. One write, hop by hop

`show <ref>` prints one write's hops. `<ref>` is a line's `#<n>`, a log place `<resource>/<group>:<index>[.<k>]` (with no `.<k>`, the place's first write), or a position `<slot>:<seq>`, written `<resource>@<slot>:<seq>` when two resources share it.

The hops are the viewer's (RECORDER 2.10), in a new order (sketch ask 4): **by identity and cause, never by time across servers**.
1. Each direct copy of the ask (on a client's link, or a hand-in), by copy number; after each, its forwards. Within one server life, by input number. *(changed in the build)* A forward's direct copy is the one of its copy number on the server at the other end of its link, named by that link's `HELLO` (its member id: server k's is the id every other server's `HELLO`s name and k's never do), in the life of that server that ran at the forward's time (a server's lives never overlap). Copy number alone is not enough: several writers can share one identity (the first example runs a deriver on each server under one name, and each writes the same records), and a server started again writes some again. A forward whose sender is not found stands alone, after the direct copies, with no cause. *(made stricter at HT6)* Where the servers run a kernel thread a group, the direct copy is also the one on the thread that a forward's ask number carries (SHELL 2.15 item 10), which is the thread that sent it.
2. The batch sealed, on the sealing life.
3. The leader's own entry (its disk).
4. Each copy's commit and fold: the sealing server first, then the others by server number; a later life's apply again is counted, not printed.
5. The answer to each forward, then the answer to the latest copy, then the history's line (a world's).
6. Each other client's `DELTA` or picture and its callback; the deriver's hops (a world's).

Each hop shows its time on its own server's clock, as its tape last told it. Where a hop's time reads earlier than its cause's on another server, the line says so: `(this clock reads <d> ms before its cause's on server <k>)`. A hop's cause, for this note: a forward's is the direct copy it forwards (same copy number); a copy's commit and fold on a server but the sealing one, the seal; the answer to a copy that was forwarded, the leader's answer to that forward. In a world every server reads one clock, a tick at a time, so the note should not show there *(reasoned)*; on a real run each process reads its own.

## 4. Hops lost with a tape's end

A server killed by `SIGKILL` loses the last buffer of each kernel thread's tape, under 64 KiB and, since HT6, at most what the thread's last 210 ms gave where its ticks come on time, by design (SHELL 2.9, "A hard kill"; 2.15, HT6's picks, 14). So a write the killed leader sealed last can have no seal, no disk entry and no answer on any tape, though the other copies hold its commit and apply (sketch ask 2). The debugger goes on, and since the fix below, so does the viewer's check.

Where a server runs several kernel threads *(HT6)*, each thread's tape loses its own last buffer, so everything below is read on the tape of the group's own thread, and the words name the thread when it is not thread 0: `lost with the end of server <k> life <l> thread <t>'s tape`. The front's tape holds the record of every line call. When a kill cut it, or cut a thread's tape that a call needed, the life's line view ends early and says where; an own ask whose answer lies past that end has none.

When no tape holds a write's seal but some copy applied its record, the seal's line reads `lost with the end of server <k> life <l>'s tape`, naming the **candidate life**, found by identity:
1. **The term's leader.** The applied batch's head names its group and term. Raft has one leader a term, and only a leader seals, so a life whose tape holds a seal of another batch of that group in that term led it. Its tape ends before this seal. *(made stricter with the check's fix)* Only when that life is the one such life, and its tape holds no seal of that group whose batch was committed at a later index: a leader seals in index order, so a later seal on its tape means this seal's input is on it too, and its loss is not a tape's end. *(made stricter again at slice 1b's HT6, after its review)* And, on a real run, only when that tape lost its end: a clean stop ends each tape with a digest ([RECORDER.md](RECORDER.md) 2.4), so a tape that has one there lost nothing.
2. Else, **the lives that took a copy and never answered it**: each server life that took a copy of the write (direct or forwarded) and whose tape ends with no answer to that copy, on a real run only when that tape lost its end.

**The viewer's check takes rule 1** *(the check's fix, written before its code; asked after the agent apps' runs, where `view --check --real` was red on some kill runs of three of the four apps, each time on a write the killed leader sealed just before its kill)*. On a real run, a write answered `done` whose committed batch no tape holds passes the seal's part of TEST-08's check only when rule 1 names its life; then it must also have no leader's disk entry on any tape, and no apply on that life (each follows the seal on the same tape), and every other part of the check holds as before: its latest copy once, one record at one position the same on every copy that applied it and in every `DELTA`, one answer whose version is that position, and the order of the hops that are on a tape. Rule 2 does not pass the check. *(Known, and kept at HT6.)* So a write a leader sealed in the first moments of its term, its first seal there in the lost end with it, stays red: no tape holds another seal of that term, and rule 1 names no life. A world's check is unchanged: a world's tapes lose nothing. The check counts such writes, and its line names them when there are any: `ok view: <n> traces, <w> writes, <k> sealed on a lost tape end`. Its rows: the real run's test cuts the leader's tape file in its dir partway, as a kill does, and the check must be `ok` with one such write or more, each naming the leader's life; the same run whole must count none; and a seal taken out of the middle of the whole run's trace must stay red, since the leader's tape holds later seals of that group.

The leader's disk line reads the same, and so does the answer when none is found (`answer lost with a tape's end` in the log). Everything the other copies saw is shown as usual. When no life is a candidate, the line reads `none on any tape`, as the viewer's does. A tape tells that its end is lost, not why (a kill, a crash of the machine, a full disk), so the line names the evidence, not the cause: `(it led group <g> in term <t>; a hard kill loses a tape's last buffer)`.

## 5. Stepping

`step [<ref>]` reads commands from its input, one a line, so a person or a pipe drives it the same way. It starts at `<ref>`, or at the log's first line, and prints that write's hops. Then:
- `n` and `p`: the next or previous line of the log, and its hops;
- `/<word>...`: the next line that matches, searching on from where it is, then from the top;
- `#<n>` or any `<ref>`: go there;
- `l [<word>...]`: the log, as `list`;
- `r`: the replay of the run (section 6);
- `q`, or the input's end: stop.

## 6. Replay

- `replay`: each server's lives replayed, one line a life, `server <k> life <l>: same (<n> inputs)`, or `same (<n> inputs on <t> threads)` where the life ran several *(HT6; it is the same when every thread's tape is and its line view can be made)*, or where it differs or faults, in the replay's own words, the first thread that differs named. A world's trace is replayed by the WASM build (RECORDER 2.7). A real run's lives were replayed by `io`'s example when the folder was made; the line reads its result, `same` or the life's gap. It ends `ok debug replay: <l> lives same`, or `FAIL debug replay: <d> of <l> lives differ`.
- `calls`: each method call on a world's trace, one a line, `<server>/<life>/<link>:<ask>  <method> on <path>`.
- `call <server>/<life>/<link>:<ask>`: that call's handler run again alone, fed by the replayed kernel (RECORDER 2.8, as built at R9). The life's calls are replayed side by side, as R9 does, since a call's own asks are told apart from its neighbours'; the line names this one's result: `same (<h> hand-ins, <a> own asks)` or its first difference.
- On a real run, `calls` and `call` say why not: a real life's main thread steps in turns no tape shows (a deriver's pause, a reader's due), and a call's `ctx` ids are not built (server/DESIGN.md J12, `world.5`). Both come with slice 4's API.

## 7. The page

`list --html <file>` also writes one page: the log as a table, a search box that hides the lines that do not match (a small script inside the page), and each write's hops folded under its line. One file, its style, script and data inside it, no network, every text escaped, as the dashboard's page (RECORDER 2.11, picks 9 and 11). The same run gives the same bytes.

## 8. Tests, fixed before the first run

`world/test/debug.test.ts`, in process, on `base` seeds 1, 2 and 3 (TEST-08's seeds) and `methods` seed 1:
1. **Every write once.** Each write the viewer counts `done` on a seed is in the log exactly once, with outcome `done`, at the position the viewer found; each other write the trace holds is listed once, in the log or after it. Every log line's batch is one some copy applied.
2. **The order.** For each write `done` on seed 1, its hops come in section 3's order: no hop of a later step before one of an earlier step, and within a step on one server life, by input number.
3. **A tape's end, planted.** On `base` seed 1, one leader life's tape is cut after a digest (a hard kill's loss): the life that sealed the most batches, cut after the digest that comes before its tenth-last seal. That life must still replay `same`. The cut trace must list the same log as the whole trace, line for line but the outcomes; at least one write must read `lost with the end of server <k> life <l>'s tape`, naming the cut life as its term's leader; none may read `none on any tape`. The whole trace has no `lost` line.
4. **Search.** A key, a version, a position, an attempt and a log place each find the line they name, and a word that matches nothing finds none.
5. **Stepping.** `n`, `n`, `p`, `/<key>` and `q` on a pipe print the log's lines 1, 2, 3, 2 and the key's first line after line 2, in that order.
6. **Replay.** `replay` on seed 1 ends ok, every life `same`; on the cut trace too.
7. **Calls.** On `methods` seed 1, `calls` lists at least one call, and `call` on the first is `same`. A row: on a real run's folder, `calls` says why not.
8. **The page.** It holds no `http` and no `src=`, and the same trace gives the same bytes twice.

In `world/test/real.test.ts`, one more row on its real run: the log lists each write the check followed `done` once, outcome `done`.

**The first example, by hand** (not a test): its check run with the dirs kept, the dirs opened with `--dirs`, and the write the sketch found lost read with `show`. The reading goes here, under "First runs".

## 9. Size

About 600 lines for `debug.ts` and its test *(a guess)*, and a few lines in `world/calls.ts` so one call's result can be read.

## First runs

*(measured, provisional: the cloud box)* What the build changed from the picks is marked above; each change shows more, none checks less.

- **The tests**: section 8's rows green, and two more (below), 10 tests in about 12 s; `real.test.ts`'s log row green on its real run. On `base` seeds 1 to 3, every write the viewer counts `done` is in the log once, at its position, `done`, and no clock note shows in a world, as reasoned. The cut tape: the life that sealed the most batches on `base` seed 1 is server 1's first; cut before its tenth-last seal, it still replays `same`, the log is the same line for line, and 10 writes read lost with that life's tape as their term's leader; none reads `none on any tape`.
- **The review** (one reviewer, reading the answers and the fit with this page) found no wrong answer, and twelve rows that did not bite. Each was made stricter after the review, as allowed: forwards after their copy and the sealing server's copy first, the version against the placed record's and the answer's, the log's order, every arrival listed, the outcome exactly `done`, each search form naming only its own lines, `/` wrapping from the last line, a changed digest making one life differ and the command end 1, `calls` on a real folder ending 2, the page escaping a name with markup, and the clock note by rows. Nine of the review's plants were run again on the stricter rows, and each is now red.
- **Two bugs found after the review**, each fixed with a row that is red on the old code. The first example's run showed 999 forwards with a clock note of seconds (median 3.9 s): a forward was paired with the first copy of its copy number, and there every server runs a deriver under one name, so several servers hold a copy 0 of the same write. Step 1 now names the sender by its link (above); the new row runs `two` seeds 1 and 3, where the old pairing put 113 of 288 forwards (seed 1) under the wrong copy. And the calls replay left its own world installed, so a world made after it in one process failed.
- **The first example, by hand.** Its check ends `ok` with the dirs kept: 297 orders, server 1 of 3 (the debugger's server 0) killed at order 64 and started again. `--dirs` on its three dirs: `ok trace: 3 servers, 4 lives, 0 gaps`, then 2,924 log lines in about 5 s, all of them in the log. The viewer's check was red on the run, as in the sketch (`its ask: no batch proposed holds it`); since the check's fix (section 4) it ends `ok view: 1 traces, 1701 writes, 5 sealed on a lost tape end` (the other two of the 7 below lost their answer too, so they are not followed `done`). `list lost` names the 7 writes whose seal the killed life's tape lost: the order the viewer stops on, and six of the derivers' own writes in their home resource, which no open names (shown by its id). For each, `show` names server 0 life 1 as the term's leader, gives every other copy's commit and fold, and the answer where one was given. The clock note shows 3,651 times, every one 5 ms or less: commits and folds on a follower (1,894, median 1 ms), forwards (1,165, median 2 ms) and answers (592, median 2 ms). That is sketch 1's ask 4: on one machine the processes' clocks differ by a few ms. The page with every write's hops is 12 MB and opens from disk; its search box finds the 7.
- **Calls**: `methods` seed 1, 43 calls, each `same`.
- **Size**: 701 lines for `debug.ts` and 338 for its test, about 1,040 against the guess of 600, and 47 lines in `calls.ts`, `view.ts` and `real.test.ts`.
- **Left**: a write whose ask the client's strict reader refuses (a scripted bad frame, which the server reads in its one legal form) has no arrival, so it reads who `-` and `no answer` though it is committed. A forward whose sender's copy only a lost buffer held stands alone (5 on the first example). The shipped form, call trees and a real run's calls are the full API stage's (section 1).
