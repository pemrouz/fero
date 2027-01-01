# Decisions

Append-only: a later decision supersedes an earlier one by name; nothing is deleted.

V5-1 to V5-24, the design study's decisions, are on the `design` branch: [docs/DECISIONS.md](https://github.com/pemrouz/fero/blob/design/docs/DECISIONS.md). The ones that set up this branch are [V5-23](https://github.com/pemrouz/fero/blob/design/docs/DECISIONS.md#v5-23--rust-from-the-start-below-the-fold-no-move-from-v4-a-first-build-in-ordered-slices-a-quiet-machine-for-timing-and-a-short-spec-to-steer-by-2026-11-24-readymd-section-5-asked-one-at-a-time) (Rust from the start, ordered slices, a quiet machine, a short spec) and [V5-24](https://github.com/pemrouz/fero/blob/design/docs/DECISIONS.md#v5-24--how-the-build-is-steered-its-order-what-it-is-timed-on-and-where-v5-starts-2026-11-24-buildmd-section-62-asked-one-at-a-time) (steering, the order of slices, timing, this branch).

Decisions made while building start at V5-25 below.

## V5-25 — The rule budget is the ledger's own count, with 5 % of headroom on any line (2026-11-24; spec/cards/0001-budget.md, asked as one card)

Context: the first spec pages (V5-23 item 7) wrote every first-build rule as one record in `spec/ledger.json`: 826 records, 773 for fero's six layers and 53 for `data` 5. The two older guesses were smaller: LAYERS 0.2 said 500 to 592 for fero and BUILD 3.4 and 3.5 said 501 to 640, and neither counted `data`. The gap is mostly the surface's promises, never listed one by one before (L4, +71), the libraries' promises (L5, +41), and items the older sums left out (L0 to L3, +69). 37 base rules wait for after the first build, the other way. 168 records may hide more than one rule; if all split, the ledger reaches 1,012. Card 0001 asked the owner to pick the budget, the most records each layer, each slice and the whole may hold before a change comes to them.

Decision:
1. The budget is the ledger's record count today. Layers: L0 86, L1 218, L2 106, L3 146, L4 107, L5 110, D 53. Slices: S0 0, S1 257, S2 132, S3 54, S4 145, S5 78, S6 84, S7 22, S8 54. The whole: 826.
2. Any line, a layer, a slice or the whole, may hold its number plus 5 %, rounded down (the whole at most 867). Past that the ledger gate fails, and the change waits for an owner's card.
3. A new record, or a record that splits because its sentence hid two rules, is a counted change and shows in the weekly digest. The gate refuses a record of more than one sentence, so the budget cannot be met by packing rules together.
4. The budget is on the margins only. No cell of the grid, one layer in one slice, has a budget of its own.
5. `spec/budget.json` is marked accepted by card 0001; the card keeps a copy of the numbers as one line and the gate checks the two agree.

REJECTED: a budget on the high count, 1,012 with no headroom (it holds room for every unsure sentence to split, 186 rules over today, so growth reaches no card until late); holding BUILD's 640 for fero (at least 133 rules out before slice 0, most likely whole features moved past the first build, one to two weeks); leaving the budget open (no number to measure later cards against, and slice 0 would not start); a budget on the low count (after the recount, low is 0 on only 9 records, so it is no second size).

Consequences: the first build is accepted as about 21 % larger than BUILD's top guess for fero (773 against 640), and up to 46 % larger if every unsure sentence splits. BUILD's sizes in weeks were guessed from the smaller count, so they are likely low too *(reasoned)*. Slice 0 may start once the MUSTs the first build does not reach are settled (spec/NOTES.md, question A), since that pick changes bars.

## V5-26 — The MUSTs the first build does not reach are restated as after it; the recover command is built in slice 2 (2026-11-24; spec/NOTES.md question A, asked one at a time)

Context: the first spec pages left some of REQUIREMENTS' MUSTs with no slice, because the mechanism each needs waits until after the first build. P-06 requires a `none` rung of pub/sub (no disk, best effort), and PERF-03, the race against NATS core, is judged on it; the rung waits with relays. P-18 and TEST-06 need forks, and OPS-07 needs restore; both wait with the object-store tier (BUILD 3.5). F-18 needs a slow leader to give up the lead by itself; that rule was never built or modelled, and slice 2's watchdog catches only a stuck main thread *(reasoned)*. OPS-13 (erase) has no rule on any page. F-12, the operator's command after a group loses its majority, had four rules in the ledger but no slice that builds the command. A bar changes only through the owner.

Decision:
1. P-06's `none` rung with PERF-03, P-18, TEST-06, OPS-07, F-18 and OPS-13 are restated as "after the first build". Each keeps its reason on the system page and in the notes, so no bar is dropped without being said. They stay MUSTs for the release that follows.
2. F-12 is met in the first build. The operator's recover command is built in slice 2, where groups heal, and slice 2 pins F-12. Three rules hold it: it lists the writes that may be lost before it changes anything (`recover.1`), it refuses while any voter it would drop still answers (`recover.2`), and it restarts the group on the copies that answer, from the longest log any of them holds, as a new config (`recover.3`). The raised incarnation (`meta-directory.2`) and the refusal of stale cursors (`subscribe.35`) were already rules.

REJECTED: restating F-12 too (a group that loses most of its servers would stay stuck until someone edits files by hand); bringing the `none` rung and the slow-leader rule back into a slice (about 7 to 20 more rules, past the 5 % headroom on some lines, so a budget card would follow); keeping all the bars as MUSTs unchanged (the first build would end with them knowingly unmet and red on the map).

Consequences: the ledger grows by three records, to 829 (L1 221, slice 2 135), inside V5-25's headroom. How the command compares the answering copies' logs, and how it shows what may be lost, are settled at the start of slice 2. With V5-25 and V5-26 answered, slice 0 may start.

## V5-27 — Servers run on Linux first; macOS and Windows servers come in slice 7 (2026-11-24; spec/NOTES.md question 35, asked one at a time)

Context: the design record names no server platform. The Rust core touches the disk (fsync) and sockets directly, and both behave differently on Linux, macOS and Windows, so each platform adds tests and speed pins to keep green. Clients (the browser and Node) are not affected. V5-24 item 3 times the absolute bars on dedicated Linux machines from slice 1, and the owner's laptop runs slice 0's probes as provisional.

Decision:
1. fero's servers target Linux from slice 1. The tests, the pins and the absolute bars run there.
2. macOS and Windows servers come in slice 7, with the tools, the prebuilt binaries and the rival runs.
3. Slice 0's probes may still run on the owner's laptop, whatever it runs, with their times marked provisional (V5-24 item 3).

REJECTED: Linux and macOS servers from slice 1 (about twice the disk and socket test matrix from the start, and macOS's fsync differs, so its pins could be relative only); Linux only, for good (a developer could not run a native server on a Mac or Windows laptop).

Consequences: until slice 7, a developer on macOS or Windows runs a server in a Linux container or virtual machine. The shell's disk and socket code may use Linux's calls first, behind one seam, so the other platforms add an implementation and not a rewrite *(reasoned)*.

## V5-28 — P1 passes: the Rust port's mutant score is inside the error of the TypeScript port's (2026-11-25; probes/README.md question 1, asked one at a time)

Context: probe P1's kill line (BUILD 3.3) asks for 41 of 41 etcd test files and 4,000 random scripts byte for byte against etcd's Go code within 10 working days, and a mutant score not below the TypeScript port's (about 74 % by the files, about 89 % with the scripts, both estimated from a hand-read sample). The Rust port met the files, the scripts and the clock (48 minutes). Its score is about 72.7 % by the files (70.8 to 75.0) and about 86.6 % with the scripts (84.4 to 89.4): 1 to 3 points under, inside the error of both estimates *(measured counts; the shares are estimated)*. About 100 live mutants survive in each port; the tests are the same, so the holes are the same, and Rust makes fewer mutants in all (836 against 1,147), so the same 100 are a bigger share *(reasoned from the counts)*.

Decision:
1. P1 passes. The gap is read as noise of two sampled estimates, not as a weaker oracle.
2. The holes the mutants found stay listed as an open issue in STATUS.md (Go's unit tests, not ported, would close most). They do not block slice 1.

REJECTED: pass, but port Go's unit tests for the core (about 8,600 Go lines) and rerun the mutants before slice 1 (a few days for a gap the estimates cannot tell from zero); a fail on the literal reading (it would send P1 to a card with no ready fallback, over a difference inside the error).

Consequences: the Raft port is the base for slice 1. Its proof stays etcd's 41 files, the 4,000 scripts against Go, the edge value check and the mutant run. Since the mutant run, the rule "a leader counts only its own term's entries" (raft-commit.6) is caught by the edge value check (P6's pass), so one known hole is closed *(measured)*.

## V5-29 — Absurd Raft numbers are refused at the wire; the port keeps its overflow checks (2026-11-25; probes/README.md question 2, asked one at a time)

Context: etcd's Go code wraps its `uint64` sums at the top of the range. The Rust port keeps overflow checks on, so a peer's message with a term or index near 2^64 could stop the port where Go goes on. P1's edge value check found such sites one node and four messages deep and fixed them by wrapping as Go does; longer paths are not checked *(reasoned)*. No honest peer sends such a number: a peer proves it holds the secret before it is admitted (the door, slice 7), and until then a server listens only on its own machine (`links.6`). So the number means a bug or damage, not a normal input.

Decision:
1. `links.7` (L0, slice 1): a peer's frame that carries any Raft term or log index at or above 2^62 does not decode: a message's term, log term, index, commit and reject hint, each entry's term and index, and a snapshot's last index and term. It closes its link as `links.3` says and never reaches Raft. The bound, 2^62, is this branch's pick.
2. The Raft crate keeps overflow checks on. A sum that still overflows is a loud stop and a bug to fix, not a value to carry on with. The wraps already made stay; they match Go.
3. The decoder's fuzz test (BUILD 2.5 T7) sends such values.

REJECTED: wrap every sum in the Raft crate, as Go does (closest to etcd byte for byte, but an overflow would then corrupt state silently, as in Go); both (the most code to change and the hardest port to read, for a value no honest peer can send).

Consequences: the ledger gains one record and holds 830. 2^62 is far past any real log: at a million writes a second it is about 146,000 years of writes *(reasoned)*. A sum of a few wire terms or indexes under 2^62 cannot overflow, so those sums are safe behind the wire *(reasoned; not checked site by site)*. Sums with a local size limit (the port uses the top `u64` as "no limit") and plain subtractions are not covered by this rule; the overflow checks stay on for them.

## V5-30 — P5 passes: one number per stream replaces the marks, counted as the ledger counts rules (2026-11-25; probes/README.md questions 3 and 4, asked one at a time)

Context: probe P5 asked whether one number per stream can do the work of the five mechanisms that keep a write applied once and in order: issue order, the slot sequence, client sessions, caller keys and the source high marks (32 rules on the study's count, 46 in the ledger). A **stream** is one writer's writes to one slot. In the new form, a write carries its number and the number before it, and the leader takes it only if before <= the stream's high mark < number. Kill line: no saving of 3 rules or more, or a model fails. Two TLA+ models pass 25 complete bounds; planted mistakes are caught: 27 of 28 on the new form's rules, 9 of 9 on today's rules that stay, and 8 of 9 on lines with no mark *(checked)*. The saving is 7 to 13 ledger rules, or 2 to 5 on the study's finer count, one guard or update per rule *(counted)*. One early run failed: a relay forwarded a copy twice, which `client-sessions.14` forbids today; the failing trace uses no part of the form, and with that rule in the model every bound passes *(checked; two readers agree)*.

Decision:
1. The kill line is read in the ledger's count, the one the budget and the map use. P5 passes.
2. The early failure was a mistake in the model's setup, not in the form. It shows `client-sessions.14` is needed, and that rule stays.
3. Follow-through, decided here: the ledger takes the form on the second reader's stricter count, the one that retires fewest rules. Retired (18): `issue-order.1` to `.4`; `client-sessions.3`, `.4`, `.6`, `.8`, `.10` to `.13`; `srchi-marks.2` to `.5`, `.7`, `.8`. Added (11): `stream-numbers.1` to `.11` (L2; `.1` to `.9` in slice 1, `.10` and `.11` with the slot move in slice 3). Kept: `slot-sequence.2` (the slot's own number has no number before; the leader stamps it), and `caller-keys.10` and `.11` until `once` names are modelled (a `once` name is a caller's key that makes a call apply one time). So 46 records become 39, a saving of 7, the low end of the range.

REJECTED: the study's count (2 to 5, at the line; it would keep five mechanisms where one number does the work and every model passes); pass on the ledger's count but have a second person recount the study's count first (the record already carries both counts and both readers' cuts).

Consequences: the ledger holds 823 records (L2 99; slice 1 256, slice 3 49). With the retired records go: the floor as a guard on taking a write (it now only says which answers are kept, `stream-numbers.9`), the carried floors of a slot move (P5's probe x01: not carrying them breaks nothing), and the `stale` answer (a copy below the floor answers `skipped`). A writer's numbers are now per slot, where `issue-order` numbered them per partition; many partitions share a slot, so a gap holds back the writer's other partitions in that slot *(reasoned)*. The pages that named the old parts (`slot-move.15`, `judging-state.1`, `writer-judging.7`, SHAPES) say the stream table now. The budget is not changed; the saving shows as headroom. A write's wire form carries its stream, its number, the number before it and the floor (the writer's lowest number not yet answered), where the draft had a session's attempt id and an issue number; SHAPES question 9's first half is settled and its fields stay a draft for slice 1's codec. Still owed: a model of once names, the one-commit slot move (READY M6; `stream-numbers.10` and `.11` are a partial model), a session lapse that has not committed, and a stall check in the client model. P5's two models run again on every change to `stream-numbers` (slice 1's model list).

## V5-31 — P2 passes: TEST-01's fresh world is read at p99 of warm worlds (2026-11-25; probes/README.md question 5, asked one at a time)

Context: probe P2 runs the Rust simulator natively and as WASM under Node, with `data` 4 folding every committed batch. Its kill line is TEST-01's: 200 full-stack seeds over 1 s, or a fresh world over 5 ms, or the two builds giving different bytes on any of 1,000 seeds. Measured, provisional (a shared machine; the second reader's run, where the builder's gave 303 ms and 0.25 ms): 200 seeds in 287 ms; a fresh world in 0.21 ms at p99; 0 of 1,000 seeds different, and 0 of 1,000 fresh ones *(measured; the byte check checked)*. But single worlds do go over 5 ms: about 1 warm world in 10,000 (the largest 8.9 ms, a garbage collection of the fold's objects), and the first world of every new process (6 to 10 ms, while the code warms) *(measured)*. E-04, where the bar's numbers come from, measured the 99th percentile of warm worlds.

Decision:
1. "A fresh world over 5 ms" is read at the 99th percentile of warm worlds in one process. P2 passes on all three lines.
2. The largest world and the first world of a process are recorded beside the pin, not judged.
3. The simulator's executive stays in Rust, built native and as WASM (BUILD 2.1). P2's fallback, the TypeScript executive, is not needed.

REJECTED: p99, with the first world of a cold process also under 5 ms (today 6 to 10 ms; it would need a warm-up step or a snapshot before slice 1, for a cost a developer pays once per run); a hard top on every world (P2 would fail today on rare pauses that a test run does not feel).

Consequences: slice 1's TEST-01 pin measures warm worlds at p99, as E-04 did, and records the largest and the cold first world as advisory numbers. The absolute numbers are judged on the quiet machine; today's are provisional. The simulator is a speed and identity harness, not a safety checker: Raft's safety rests on P1.

## V5-32 — P6 passes: the nightly pass is short runs on several cores, and a field the marker can blank is a switch (2026-11-25; probes/README.md questions 6 and 7, asked one at a time)

Context: a rule is a **switch** when a test build can turn it off alone. Probe P6 built the rule marker (`crates/rule`), its scan (`tools/rule-scan.mjs`) and the switch-off pass, which turns each rule off in turn and records which tests go red. It sorted the ledger's 80 Raft rules and ten L2 rules, and marked 62 of the first in a throwaway copy of the port and 9 of the second in E-22's TypeScript prototype; eight Raft rules have no code in the port, so the base is 82. Kill lines: more than 30 minutes projected for 640 rules, or fewer than 80 % of the rules can be a switch. Time, provisional: with short runs per rule (a seeded subset of each layer's tests), 28 minutes with 1 worker and 21 with 4 on a 4-core box; 46 minutes held to one real core; 6.5 hours with each layer's full suite *(measured per rule, then projected)*. Share: BUILD 2.6 lists a field carried in a message as held by an oracle, which gives 75.6 % (62 of 82); the marker's value form could blank such fields, and tests went red for 6 of 9, which gives 86.6 % *(counted)*. A second reader found that `raft-config.5` and `.6` share one expression (85.4 % with them as one), and that for 6 Raft rules the marker wraps a plain `true` and adds its own off branch; they still switch one rule off alone (64 of 82, 78.0 %, without them) *(counted)*. The marker costs nothing in a release build: the same functions, sizes and instruction counts as the port with no marker crate *(checked)*.

Decision:
1. The nightly pass is short runs on a machine with several cores, as BUILD 2.5 T4 words it ("about 500 short runs"). A change still runs the full tests of the rules it touches. P6's time line holds: 21 to 28 minutes.
2. A rule is a switch when its marker can turn it off alone and the pass can run with it off. A field a message carries counts when the marker can blank it; so does a guard where the marker adds its own off branch. BUILD 2.6's list is amended to this.
3. P6 passes at 85.4 % (70 of 82). The markers stay the link between the ledger and the code; no rule id is typed on a test. The real Raft port stays unmarked (BUILD 2.6).

REJECTED: short runs judged on one core (46 minutes, over the line); full suites every night (6.5 hours); fields as switches but not the marker's own off branches (78.0 %, a kill); BUILD's list as written (75.6 %, a kill, and the fallback of rule ids typed on tests, which go stale by hand).

Consequences: `proof` in spec/README.md is `switch` by this test. The quiet machine runs the nightly pass on several cores. The projection rests mostly on nine TypeScript rules of a study prototype; one of them nearly loops when it is off and doubles the mean. It is measured again on `server/` once it exists. On that sample the pass proved 5 of 9 TypeScript rules, under T4's gate of 85 % *(measured)*. A kernel crate that uses `rule` needs its "no outside crates" test to allow the workspace's own `rule` crate. P6 also found five Raft records that the port does not hold because they are the host's duty (`raft-readindex.4`, `raft-snapshot.1`, `.4`, `.5`, `.8`); STATUS lists them for slice 1.

## V5-33 — The models' text fixes that add no rule are taken (2026-11-27; card 0002 question 1, asked one at a time)

Context: slice 0 ran two models the design owed: the slot move in one commit ([models/slot-move](../models/slot-move/README.md)) and founding with several groups ([models/founding](../models/founding/README.md)). A second reader checked each. The card's eleven rows change twelve records, so that each says what the models needed for a property to hold. Most fixes have a planted mistake that fails without them *(checked)*. `slot-move.3` names what every bound already used, and `slot-move.12`, `.16` and `.17` drop what no property needs. None adds a record.

Decision: the texts change as card 0002 lists them.
1. `meta-catalog.5`: a group takes up a settings version only once the home log has committed it, and an alter counts only take-ups that have committed (mistakes s01 to s05).
2. `slot-table.6`: the table, every copy and every client keep only the newest row of a slot; a row's version is its number in the home log, then its step (u51, h03, h12, h13). `route-smart.1` says the same for a client on `moved`: it takes the new owner only from a newer row (h13).
3. `genesis-conditional-create.4` and `.8`: the founding entry holds the slot table for every group and applies no seed row of another group's slots; each group opens only its own share and applies its own seed rows (f10 to f12). The home group may apply its own share in the first entry (bound f-homefirst holds).
4. `growth.5`: the group record is written once, and only the machine it names makes the group (f06, f07, f21). Who it names is V5-38.
5. `selection.1`: a whole selection is ready only once a picture covers every slot (probe c-asread, c12).
6. `slot-move.3`: a move is named by the number of its row in the slot table.
7. `slot-move.12`: the target reports where its copy reached (u42). That the source waits for the report is a speed choice, not a rule: every property holds without it.
8. `slot-move.13`: the fence names where the delta starts, and the target takes the final copy only if its early copy stands there (u28, u29).
9. `slot-move.17` and `.16`: only the target gives a move up, and it may do so before the fence too (m23); `.16` keeps only "a target that gave a move up drops its unseen copy".
10. `slot-move.22`: voters are counted in the newest membership in the leader's log, committed or not (n09). V5-39 adds to it.

REJECTED: going through each fix alone (each is what a model needed, and none changes a count); holding them until slices 2 and 3.

Consequences: the records' evidence names the models. `growth.5` moves from slice 3 to slice 2: founding with several groups in slice 2 makes its groups by these records, and a rule fero adds goes on at first use ([spec/README](../spec/README.md)). Slice 2 then holds 136 records, inside its 5 % headroom of 138.

## V5-34 — The slot table row comes before the fence, and the source reopens first (2026-11-27; card 0002 questions 2 and 3, asked one at a time)

Context: `slot-table.4` said the target writes the slot's row "before it serves the slot", which allows the row before the fence or inside the window. The model ran only "before the fence": the home group writes the move's row when it starts the move, and the fence needs that row committed (`RowFirst` holds on every bound; mistake t01 fails it in 3 steps) *(checked)*. Inside the window, the home group's commit would sit in the window too *(reasoned)*. With the row first, slot-move.21's case, a target that has not written the row, never meets a fence. And `slot-table.5` made the source wait for the home group before it reopens a slot whose move was given up. With the home group down, 998 of 6,688 states are stuck (bound s-strict). With the reopen first, 0 of 8,000 are (s-lazy), and every safety property holds (lazy, big-lazy, msg-rec-lazy) *(checked)*.

Decision:
1. `slot-table.4`: the source fences a slot only for a move whose row, naming the target, has committed in the home log's slot table.
2. `slot-table.5`: once the target's abort has committed, the row goes back to the source when the home group answers, and the source's reopen does not wait for it, unless the give-up was marked lost (V5-36).
3. slot-move.21 is retired. In its place, `slot-move.23`: a target that gave a move up answers writes with moved and names the source, so a writer still finds the slot while the table names that target (mistake m21, caught by the stall check).

REJECTED: keeping `slot-table.4` open (the other reading would need its own model, and it puts the home group in the window); keeping `slot-table.5` as written (the table is exact whenever a slot is served, but a slot can wait for the home group for a whole outage).

Consequences: V5-18 pick 6's give-up without the home group now comes from the reopen going first, not from a target that never wrote the row. For a while the table may name a target that gave up. This decision retires one record and adds one, so the count does not change. Open: under `slot-table.6` a client keeps only the newest row. The moved answer of `slot-move.23` names the source, whose row is older than the one naming the target. So that answer must carry a row the client takes; which version it carries is not decided, and neither model has versioned routes together with a give-up *(reasoned)*. It is on [NOTES](../spec/NOTES.md) and [SHAPES](../spec/SHAPES.md) question 31.

## V5-35 — The window holds one commit (2026-11-27; card 0002 question 4, asked one at a time)

Context: the move is called one commit, and the 10 ms bar rests on one commit in the window: E-13 timed one commit at 4.56 ms and two at 12.77 ms at p99 *(measured there)*. As written the window held two: the fence commits, then the final copy commits, and only then did the target take a write. The model's mistake k01 moves the write guard from the committed log to the log end. It is caught on no bound: every property holds with it, the reach goals stay reachable and the stall checks find nothing *(checked)*. With a recovery it holds too (extra mistake f15). Once decided, the three models ran the change as a switch, `OneCommit`, on 70 bounds: 53 safety bounds pass, the largest of 11,658,335 states; 15 reach goals are reached; and the 2 stall checks find no stuck state, with the home group down too *(checked)*.

Decision:
1. `slot-move.7`: the target takes writes to the slot behind its final copy as soon as the copy is in its log; reads of the slot wait for the copy's commit. A writer's answer waits for its own write's commit, as `slot-table.2` says.
2. `slot-table.1`: a group takes a write only for a slot its log holds open, committed or not. Otherwise it answers retry while it is the target of a move it has not given up, and moved in every other case.
3. Two records follow from the same guard: `slot-move.9` (a target that has not given the move up answers retry until the final copy is in its log) and `slot-move.20` (the source takes writes again as soon as its reopen is in its log).
4. `slot-move.1` (the source takes no write once its fence is in its log) is now the same line in the models as `slot-table.1`, so it may fold into it (low 0).

REJECTED: keeping two commits and looking at the 10 ms bar again.

Consequences: reads from an uncommitted tail are not modelled, so reads keep waiting for commits, and `slot-move.7`'s evidence says partial model. A write behind an uncommitted final copy can be lost with it if the leader changes. Its writer then gets no answer and sends it again, as for any write *(reasoned)*. `slot-move.2`, and the check that the source's own fence has committed before it reopens (m15), hold in every model, but no planted mistake on them is caught. Whether each still counts as a rule is a question for slice 3's review.

## V5-36 — A recovery in a move gets its rules, five more records are added, and slice 3's budget is 58 (2026-11-27; card 0002 questions 5 and 6, asked one at a time)

Context: the ledger had one rule for a recovery that meets a move (`slot-table.7`). The second slot-move model has an unclean recovery with a moving epoch, and it needs nine; with any one taken away a property fails in 2 to 24 steps *(checked)*. Question 6 adds five more records the models need: `move-policy.7`, `slot-move.24` and `subscribe.38` to `.40`. A smaller way, where a slot caught in a move by a recovery waits for the operator, would drop three rules, but it is reasoned only.

Decision:
1. Four records beside `slot-table.7`:
   - `slot-table.8`: a move's row holds its target's incarnation, and the target takes the final copy only from a fence that names it in that incarnation.
   - `slot-table.9`: a recovered group serves a slot it held only once the home log holds a recovery row for it that names the group in its new life, and it reopens in that row's epoch.
   - `slot-table.10`: the home group writes that row only if the table names the group and, if a move went into it, its copy holds the last final copy.
   - `slot-table.11`: a give-up in another incarnation is marked lost; the home group writes the row back above every other at a new epoch, and the source reopens only after it.
2. `slot-move.24`: a group fences a slot only for a move newer than every move its log names, and takes a final copy only for a move newer than every fence, final copy and reopen in its log; a group that holds a slot open takes no final copy for it. `slot-move.8` may fold into it (low 0). The card's shorter words, "older than the newest", let a source fence its newest move twice. Planted that way, `NoBack` fails in 21 steps (mistake d06 of the decided form) *(checked)*. So the record takes the models' words.
3. `move-policy.7`: the next move of a slot starts only once the last one's final copy has committed or its row was written back.
4. `subscribe.38` to `.40`: a subscriber takes a picture's part only at or past its cursor; a picture names the slots its group handed off and where; a group asked for a slot it handed off answers END, with code moved, and names where it went.
5. Slice 3's budget goes from 54 to 58. The whole stays at 826; at 832 records it is inside its 5 % headroom, and so is every layer.

REJECTED: the smaller way for a recovery (reasoned only; a model would come first); leaving the recovery until slice 3 starts; accepting the five records but looking for cuts first; not taking them now.

Consequences: slice 3 holds 57 records, 55 to 79 at low and high, once `growth.5` has moved to slice 2 (V5-33). L1 holds 227 records against a cap of 228 with headroom, so its next record needs a card. `slot-table.8` also holds two lines a second reader found are rules (the slot-move model's extra mistakes f11, f12), which show only with a recovery. A move whose target has had a new life needs no rule of its own "has not ended": `slot-table.11` covers it (u08 not caught). The recovery rules were shaped on data groups only: the home group's own recovery, and a slot that moved on to a third group, are not modelled, and their evidence says partial model. A recovery lands in slice 2 (`recover.3`) but the epoch rules in slice 3; what a slice 2 recovery does to the epoch is on [NOTES](../spec/NOTES.md). [SHAPES](../spec/SHAPES.md) now says the epoch rises at a recovery that may have lost records, not at a move (`slot-sequence.2`), and question 32 asks how a picture lists the slots it handed off.

## V5-37 — A write does not name its settings version (2026-11-27; card 0002 question 7, asked one at a time)

Context: the founding brief asked that a write sent under settings a group has not taken up be refused. No ledger rule does that, and the model can hold it only with a new field on every write, the settings version its sender holds (mistake s09) *(checked)*.

Decision: the property is dropped. An alter is answered only once every group has taken it up (`meta-catalog.5`), so a client that waits for the answer never writes ahead of a group.

REJECTED: a new field on every write and a rule to send a write back from a group that is behind (+1 record in slice 2).

Consequences: a client that learns a new settings version some other way, before the alter is answered, may write under it to a group that is behind; that group judges the write under the settings it has *(reasoned)*. No ledger change.

## V5-38 — A new group's first voter is the machine that leads the fewest groups (2026-11-27; card 0002 question 8, asked one at a time)

Context: as written, `growth.5`, `handback.5` and `handback.6` make the founder's machine the preferred member of every group, against `move-policy.6` (probe f-aswritten) *(checked)*. Way A, an exception in `handback.5`, fails with four groups on four machines (probe f-many) *(checked)*. Way B, naming another machine as first voter, held up to three groups *(checked)*; its four-group run had run out of memory on the shared machine. The owner chose way B once it held with four groups. It does: on four machines with four groups every property holds, `SpreadEven` too, on 6,328,888 states (bound f-quiet-many, with more memory) *(checked)*.

Decision: way B. `growth.5`'s record names as first voter the listed machine that is first voter or preferred member of the fewest groups. `handback.5` and `.6` keep their text. `move-policy.6` keeps only "a new group's placement is picked by load and memory": its clause about the busy group's leader's machine would contradict `growth.5` when that machine leads the fewest groups, and way B now picks the first voter.

REJECTED: way A amended so the placement also looks at who leads what (not modelled); deciding after more runs.

Consequences: no record makes the group record wait for machines to come. Waiting for `Copies` machines stalls one machine (V5-39), and no property needs a shorter wait. So if the records are written before the other machines are listed, the usual start, they name the founder's machine, and it stays the preferred member of those groups: the outcome V5-38 was chosen to avoid (probe fd-spread) *(checked)*. When every machine is there first, the leaders are spread *(checked)*. Spreading them after the founding race is left to the move policy, and is on [NOTES](../spec/NOTES.md). With V5-39's count the same world holds with one slot (fd-many1); with four slots the run did not finish in an hour, and no property had failed *(measured)*.

## V5-39 — With fewer machines than copies, a group opens anyway (2026-11-27; card 0002 question 9, asked one at a time)

Context: `slot-move.22` said no slot opens in a group with fewer voters than the copies setting. On one machine with copies 3 no slot ever opens (probe f-onebox) *(checked)*, against `open.8` (a solo node is the only voter of its groups) and `genesis-conditional-create.7` (a one-box id is a real founding).

Decision:
1. `slot-move.22` counts voters against the copies setting, or against the resource's machines when it has fewer. The resource's machines are every machine the leader may place a copy on, and every machine that any group's stored placement names, up or down, so a group that loses a voter does not open early. Each part is needed: with it taken out, a property fails in 6 to 17 steps (founding mistakes d01 to d05, d10) *(checked)*.
2. The growth rules follow, or a group on two machines keeps one voter and never opens (probe fd-two-three) *(checked)*. `growth.1`: a placement names every listed machine while fewer than three are listed, and is written again as machines come (d07). `growth.2`: healing rests a group at two voters while the resource has two machines, and grows it again when a machine comes (d08). `growth.3` keeps two voters on two machines *(reasoned)*.

One, two and three machines, a machine that comes later, and a group that shrinks all hold (bounds fd-onebox, fd-twobox, fd-late, fd-shrink and 9 more) *(checked)*.

REJECTED: limiting the rule to a new group of a growing resource (it would leave a group that shrinks below copies on a big resource unchecked by this rule) *(reasoned)*.

Consequences: a leader counts only the machines it can see. So in a founding race on three machines, the home group can open and take a write with one copy before the other two have taken up the id (founding's second reader, on fd-small's world) *(checked)*. Under the old reading this could not happen. A machine that holds the id and is down, and that no placement names yet, is not counted either. Both are on [NOTES](../spec/NOTES.md) for the owner. A leader knows other groups' placements through the home records' members, which the model reads directly *(reasoned)*.

## V5-40 — The owner decides five kinds of thing; the builder settles the rest by tests set in advance, and raises what needs the owner on its own (2026-11-29; asked by the owner after card 0002)

Context: slice 0 sent the owner 16 questions in 3 days: the probe sheet's seven and card 0002's nine *(counted)*. BUILD 1.4 guessed one to three cards a slice, and says more than three means the gates are set wrong. The owner took the recommended option on all nine of card 0002's questions. Four probe kill lines were read after their results, each time toward a pass (V5-28, V5-30, V5-31, V5-32). The owner said most of these questions did not need them, and asked that decisions be settled by objective tests, with the builder raising, unasked, what does need them.

Decision:
1. The owner decides five kinds of thing:
   - promises: a bar or a requirement added, dropped or restated, and a rule budget passed beyond its headroom;
   - money: anything that costs money, such as machines and services;
   - anything public or hard to undo: a release, a package, the licence, the site;
   - taste: names and words users read, and the shape of the public calls;
   - direction: what is built next, the order of the slices, whether a line of work starts or stops, and a slice's end.
2. Everything else the builder decides, and logs as one line in STATUS: what, which ids, one sentence of why. The owner can pull any line up, and it then becomes a card.
3. A decision is settled by a test fixed before the result:
   - a probe's kill line, and how it is read (which percentile, which count, which runs), is written in the probe sheet before the probe runs, and a script judges the run;
   - a tripped kill line takes the fallback written beside it; only a line with no fallback reaches the owner;
   - a result in a grey zone goes to a second, independent check, not to the owner;
   - a model's finding is taken when a planted mistake shows it is needed;
   - a budget change inside its headroom is a logged line.
4. The builder comes to the owner:
   - a weekly note: what moved, what was decided and why, what is next, and what waits on the owner;
   - an interrupt only for the five kinds, or for something only the owner can do (a machine, access, a laptop), saying why it is the owner's, by when, and what happens if it waits;
   - a card, still one at a time, argues the option it does not recommend as hard as the one it does.
5. BUILD 1.3's nine gates are read through this:
   - still cards: gate 1 beyond the headroom; gate 2; gate 3 for anything a user sees; gate 5; gate 6 where no fallback is written; gate 8 when a promise moves to a later slice; gate 9;
   - now logged lines: gate 3 for a shape no user reads, before the first public release; gate 4, judged by its own test (fewer rules, no pin worse, the models run again); gate 6 where a fallback is written; gate 7, which makes the builder re-plan and say so in the weekly note; gate 8 when evidence gets weaker.

REJECTED: keeping the gates as they were (16 questions in 3 days, most settled by the recommendation); the builder deciding everything (promises, money and what is public stay the owner's); a default taken on silence for the five kinds (BUILD 1.4 stands: silence is never a yes).

Consequences: of card 0002's nine questions, two would have reached the owner under this rule: question 6 (slice 3 past its budget) and question 9 (how many copies a write may rest on, a promise) *(reasoned)*. Of the open questions in [NOTES](../spec/NOTES.md), B (a write on one copy in a founding race) stays the owner's, and C (where leaders land after one) moves to the builder, judged at slice 3 by the probe fd-spread. This amends BUILD 1.3 and 1.4 on the design branch without editing them, as V5-32 did for BUILD 2.6. The weekly note starts with the coming week.

## V5-41 — Slice 0 goes on without the laptop or the quiet machine: P3 and P4 are timed here, provisionally, and slice 1's simulated half may start (2026-11-29; asked by the owner)

Context: P3, P4 and P7, the quiet machine's floors, its timed lane and the rivals' numbers waited on the owner's laptop (V5-24 item 3) and on a machine not yet bought. The owner asked the builder to find a way on without them. P2 and P6 already ran on the cloud box, with their timing marked provisional (V5-31, V5-32).

Decision:
1. P3 and P4 run now on the cloud box (4 cores, 15 GB of memory). How each is read is written in the [probe sheet](../probes/README.md) before it runs, and a script judges the run. Timed runs take the box alone, one at a time. This replaces V5-24 item 3 for P3 and P4.
2. A provisional result counts so: a kill is taken as real, and the fallback written beside it follows, since the cloud box is slower and noisier than the quiet machine *(reasoned)*; a pass lets the work go on and is timed again on the quiet machine when it exists, and a fail there reopens the probe.
3. P7, the floors, the timed lane and the rivals' numbers wait for the quiet machine, and must be done before slice 1b, the real half of slice 1. Until then every timed bar is "not judged" on the map.
4. Slice 0 stays open until then. Slice 1a, the simulated half, may start once P3 and P4 pass here: P7's kill line restates a bar (PERF-08) and changes nothing slice 1a builds *(read: BUILD 3.3)*.
5. `data` 5 starts now, on its own branch of the `data` repo: first slice 1's pieces (the version argument on a write and on the lane, `data-lane.1` and `data-lane.2`), then D1 and D2. `data`'s main branch, and fero v4 which follows it, are untouched until v4 is pinned to a `data` 4 commit (BUILD 3.7).

REJECTED: waiting for the hardware (slice 0 would stand still); timing everything here, P7 included (a cloud disk's flush says little about real, separate disks *(reasoned)*); starting slice 1a before P3 and P4 (a P3 kill splits the kernel crate, and a P4 kill could reopen V5-21).

Consequences: the probe sheet holds P3's and P4's readings before they run. The laptop is no longer needed for slice 0. The quiet machine is still needed, before slice 1b.

## V5-42 — Servers hold rows as bytes in Rust, and Rust runs the built-in checks; app code stays in JavaScript (2026-11-29; card 0004, asked one at a time)

Context: probe P4 asked whether one JavaScript thread can check each write, hand it to Rust and fold the committed records fast enough. It was killed on the cloud box at a million rows: 310,602 records a second against 500,000, and 1.46 ms a batch against 0.3 ms *(measured, provisional, V5-41)*. Its written fallback and five more forms were measured against the same two lines, each checked by a second reader ([the probe sheet](../probes/README.md), section P4). Only one met both: rows held as bytes in Rust, with Rust running the checks that run no app code: 896,088 records a second and 0.156 ms a batch, and 792,229 and 0.245 ms with 10 % method calls checked in JavaScript *(measured, provisional)*. It also cut garbage collection from about 3 s to 0.08 s in each 10 s, and memory from about 700 MB to 330 MB.

Decision:
1. On servers, a resource's rows are held by Rust as key, version and value bytes. `data` reads them through one backing; V5-21 item 3's compact backing becomes a server's store from slice 1. Clients still hold rows as `data`'s objects.
2. Rust's kernel runs the built-in checks as a write arrives: the version guard, exists or absent, a lock token, expiry, a resend by stream number, and the checks that read a row's value but run no app code (an op, `equals`, field guards, the shape rule, room writes).
3. JavaScript judges only writes that run app code (methods, validation rules), on the main thread, beside `data`. Rust tests each such write again at the log end, so two writes can never both pass one version. A fairness rule keeps method calls on hot rows from starving.
4. P4's two lines keep their reading, and are judged again on the quiet machine, in this form, before slice 1b.
5. Before slice 1a starts: a performance pass in this form, the redesign of `data` 5's plan and slice 1's, and an independent review of the whole.

REJECTED: keeping V5-21 and BUILD 4.1 with rows found by number id (460,307 a second and 1.06 ms: the batch line restated to fit, and the rate unsure); rows as objects with Rust's checks (581,029 a second, but the fold alone fails the batch line at 0.77 ms); lowering PERF-09 to about 310,000; rows as bytes with JavaScript's checks (784,649 a second and 0.81 ms: the form chosen beats it on every line at the same cost).

Consequences: V5-21 items 1 and 3 are superseded for servers: rows stay `data`'s objects on clients, and on servers `data` reads Rust's bytes. BUILD 4.1's "never judges a write" and "never builds a row" are amended: Rust judges the built-in checks and holds rows as bytes, but never makes a JavaScript row, runs a view or runs app code. V5-20 item 14 splits: built-in judging is in the kernel, app judging on the main thread, and the watchdog's question becomes whether the main thread is needed and not answering. V5-23 item 1's line moves with it; JavaScript still runs once per decision, never once per delivery. V5-14's "no Rust for `data`" stands for `data` itself, which stays TypeScript. About 36 of the 99 L2 rules move from TypeScript into Rust, and 8 more that read a row's value; `writer-judging.9` reverses, `writer-judging.7` holds by sending a write with an app rule up whole, and `leader-code.2` is reworded. A server's first read of a row by key costs about three times `data`'s own, and a served view pays to make each changed row from bytes. These land in the redesign, before slice 1a.

## A note to V5-42 — what it superseded, and what card 0004 did not show (2026-11-30; an independent review of P4, V5-40 to V5-42 and the redesign, finding 7)

V5-42 stands; this note does not change it. The review found that V5-42 under-states what it reversed and what the owner was shown, and asked that it be said here, since this record is never edited. The owner reads it with card 0005 and says whether anything changes.

1. **What V5-42 superseded, in full.** It named V5-21 items 1 and 3. On servers it also supersedes:
   - V5-21 item 4: `===` for `data`'s object rows and a frozen value compared by `version` on a compact source. Every server's rows are now a compact source, so on a server reads no longer give `===` unless the owner says otherwise ([card 0005](../spec/cards/0005-reads-values.md) question 1).
   - V5-21 item 6: the compact backing "is not needed for the first build". It is now every server's store from slice 1, and it is the kernel's row store, not `data`'s.
   - V5-21 item 7: a resource turns compact "only by an explicit setting chosen by its author". Every server's rows are compact, with no setting.
   - V5-23 item 2: "V5-21 stands", with rows as bytes in Rust "weighed only on a numbered experiment". That experiment ran, and the form was taken for servers.
2. **The batch line was an unset guess.** Its 0.3 ms was a share of PERF-08's 0.5 ms that slice 0 was to set from P7's floors on the quiet machine, which has not run.
3. **PERF-09 is a SHOULD** (REQUIREMENTS gives it priority S). Card 0004 did not say so.
4. **Option A's miss was inside the box's drift.** A did 460,307 records a second against 500,000, 8 % short. Sessions on the shared box drift by more: 18 % in P4-perf's own runs, and 14 to 30 % in a reviewer's reruns. D's gains are a factor, not a margin, so the choice does not hang on this.
5. **The first draft of card 0004 recommended A** (commit 7bbe3a6), and its case named the read promise: A "keeps reads, views and `===` simple". The card the owner answered (commit 22a3926) dropped `===` and argued A only as "no decision reversed; the smallest change".
6. **The context's figures for garbage collection and memory were form A-R's, not P4's.** "About 3 s" of collection in each 10 s and "about 700 MB" are A-R's 3.08 to 3.58 s and 697 MB; P4's own were 1.90 to 1.98 s and 807 to 924 MB.
7. **Item 3's "two writes can never both pass one version"** was checked only for the version guard, with the commit at once. Its fairness rule is carried from slice 4 for writes with a synchronous app rule (`app-judging.2`); whether method calls get it too waits on the owner's question E, how methods are written ([spec/NOTES](../spec/NOTES.md) items E and 49).
8. **Item 4's "P4's two lines keep their reading"** did not hold. The reading written after the results judged only the window, which in this form holds little but a take. It was rewritten before the quiet machine's run, stricter: the batch with the wake counted is judged, plain, with calls and with a listener, and the kernel thread's step is recorded ([the probe sheet](../probes/README.md)).
9. **V5-41 item 2's reason, that the cloud box is slower than the quiet machine, was never measured.** The box is noisier; slower is not shown. A kill on it is still taken as real.

From now on, a card rewritten before the owner answers keeps its earlier recommendation in view and says why it changed ([spec/README.md](../spec/README.md)).

## V5-43 — On a server a read gives a frozen value; slice 1, L2 and row D get room; a method is an awaited handler (2026-11-30; cards 0005, 0006 and 0007, asked together)

Context: V5-42 put a server's rows in Rust, as bytes. The independent review of 2026-11-30 left four questions for the owner, on three cards sent together with the note after V5-42.
- **Reads.** API 3.9 promises that two reads of an unchanged row give the same object (`===`). REQUIREMENTS PERF-10, a MUST, asks for a held-row read under 100 ns. On a server every read now makes the row from bytes: 984 ns for a first read by key at a million rows, 496 by row number, against 333 for `data`'s own object row *(measured, provisional: [P4-perf](../probes/p4-perf/best/README.md))*. A memo that would keep `===` failed the reading fixed before its run, for a batch and for a first read *(measured, provisional: [P4-perf memo](../probes/p4-perf/memo/README.md))*. That is [card 0005](../spec/cards/0005-reads-values.md) question 1.
- **How a value comes back.** Whether an object's keys come back in JavaScript's order, and whether a field set to `undefined` comes back: card 0005 question 2.
- **Budgets.** V5-42's form needs rules that row D, L2 and slice 1 had no room for. Row D held 55 of 55 with headroom, L2 110 of 111 and slice 1 267 of 269, and three records each held two rules in one sentence *(counted)*: [card 0006](../spec/cards/0006-budgets.md).
- **Methods.** How a method is written (spec/NOTES E) decides whether V5-42 item 3's fairness rule can reach method calls. Of the 25 handlers in API.md and v4's example servers, 24 fit an awaited handler as written, and 1 awaits an answer from outside *(counted)*: [card 0007](../spec/cards/0007-methods.md).

Decision:
1. **On a server, a read of a row gives a frozen value, made from the row store's bytes at that read, and code compares two reads by `version`** (card 0005 question 1, option A). V5-21 item 4 already said this of a compact source. On a client, two reads of an unchanged row still give the same object. API 3.9 adds "on a client". PERF-10's held-row read under 100 ns now binds clients only.
2. **The budgets of row D, L2 and slice 1 rise** (card 0006, option A). Row D goes from 53 to 56, L2 from 106 to 110, slice 1 from 257 to 262, and the whole from 826 to 833, so the whole stays the sum of the layers (V5-25). The headroom stays 5 %. The line is card 0006's: `budget 0006: layers L0 86 L1 218 L2 110 L3 146 L4 107 L5 110 D 56 | slices S0 0 S1 262 S2 132 S3 58 S4 145 S5 78 S6 84 S7 22 S8 54 | whole 833 | headroom 5 %`.
3. **A method is an awaited handler, as API 3.8 and v4 write it, and a method is not a transaction** (card 0007, option A). A handler may `await` anything. Each write it makes commits on its own, and a handler that awaits its write gets that write's result. Slice 1's shared form is the method's whole form, so slice 4 adds nothing for methods. The row brought up and the hold (`app-judging.1` to `.4`, slice 4) serve only synchronous app rules: validation, schema and write rules. V5-42 item 3's promise for method calls becomes this: a call whose writes are ops or plain sets never starves, since no guard can fail; a call that reads and then writes with a version guard can be refused `conflict`, as any guarded write can, and its caller sees that.
4. **How a value comes back goes to the builder** (card 0005 question 2). The owner picked neither option and handed the choice to measurement. So under V5-40 it is settled by a test fixed before the result: the probe [probes/p4-perf/values/](../probes/p4-perf/values/README.md), whose reading is written before it runs. Until it reports, the draft picks stand: keys in JavaScript's order, and a field set to `undefined` kept. It reported the same day, as the builder's call: no clear winner on either part, so the draft picks stand, with `data` 5's two laws for `undefined` (SHAPES section 4; STATUS, "Decided by the builder").

REJECTED:
- Card 0005 question 1, B: keep `===` on servers with a memo of the rows handed out. It failed its own reading fixed before the run, for a batch and for a first read; its memory has no bound unless rows are held weakly, and then a first read costs 2.2 to 2.8 times as much; and it misses PERF-10 on a server all the same, at 542 ns for a read again at a million rows *(measured, provisional)*. V5-21 had rejected `===` on compact sources too.
- Card 0005 question 1, C: keep `===` only while a live handle holds the row. It is a harder promise to state, and it was not measured.
- Card 0006, B: keep the budgets and make room by moving rules. A rule would sit where it fits, not where it runs, and three records would keep two rules in one sentence, which the gate cannot see.
- Card 0006, C: raise row D only. L2 and slice 1 would come back as a card inside the slice, once an open design needs its rule.
- Card 0007, B: a synchronous step at the path's leader, atomic, holding its row, with one commit per call. Every page that shows `async` handlers would change; the one handler that awaits an outside answer would split into a job and a second method; a long step holds its row and delays every write behind it; and slice 4 grows by about 2 rules *(reasoned)*.
- Card 0007, C: both, a synchronous step by default and `async` as an opt-out. Two kinds of method to explain and test, about 3 rules more in slice 4 *(reasoned)*, and a user must know which kind they wrote to know what it promises.
- Card 0005 question 2 rejects nothing here: the owner left it to the probe, and the builder's line in STATUS says what the probe did not take (sorted keys, dropping `undefined`) and why.

Consequences:
- **Promises restated** (V5-40 item 1; BUILD 1.3 gate 8). API 3.9's `===` holds on a client (`data-store.5`). On a server a read gives a frozen value compared by version (`data-backing.6`, new, slice 1); the probes froze no row, so a freeze at each read is not timed yet *(checked: P4-perf memo's page)*. PERF-10's held-row read under 100 ns is judged on clients. On a server, a read's cost from bytes is a recorded pin, no worse than its last run, and is not judged against 100 ns (slices.json, slice 4). V5-42 item 3's fairness reaches method calls only as item 3 says; for a write with a synchronous app rule it stands as written (`app-judging.2`).
- **The budget.** budget.json holds card 0006's line. With the records below, row D holds 57 of 58 with headroom, L2 112 of 115, slice 1 270 of 275, slice 4 151 of 152 and the whole 853 of 874 *(counted)*.
- **The splits card 0006 made room for**, each a record of one rule, low 1 and high 1 *(counted)*: `data-backing.2` keys rows by row number inside `data`'s tables, and `data-backing.5` gives out the text key for every order, tie, page cursor and key; `app-judging.2` makes later asks for a held row wait behind it, in order, and `app-judging.4` says how long a hold lasts; `row-store.2` is a leader's apply from its judge's bytes, and `row-store.9` is every other apply, from the log's own bytes.
- **Method calls follow item 3.** `app-judging.1` to `.4` name synchronous app rules only; `fold-all.6` reads a row the kernel sent up only for such a write; `writer-judging.9` and `methods.10` name this record. Slice 4's model of the hold covers synchronous app rules only.
- **What this supersedes.** On servers, V5-21 item 4's `===`, which the note after V5-42 named; it is now the owner's choice, not a side effect of V5-42. V5-42 item 3's fairness rule for method calls, restated as item 3 says. API 3.9 and PERF-10 are restated on the design branch through this record, without editing them, as V5-40 did for BUILD 1.3.
- **What still waits on the owner.** Card 0003, before slice 2; its counts now follow this budget. The quiet machine, which is money. The note after V5-42 went with these cards, to read with card 0005; no other change to V5-42 was asked, so V5-42 stands but for item 3's promise for method calls, restated above.

## V5-44 — The server keeps a writer's order behind a call; slice 1 and L2 get room; the stream model's bar is owed; a remove of nothing answers the row's version (2026-12-02; card 0008, asked together)

Context: since V5-42 a method call goes up to JavaScript while a plain write sent after it is judged in Rust at once, so the write can commit before the call's own writes, against A-10. Two models, each with its reading fixed before it ran, picked a form: [models/call-stream](../models/call-stream/README.md) in TLA+ over eight forms, and [models/leader-path](../models/leader-path/README.md) over the real Raft port. By the ranking fixed before the run the pick was `ka-c1`, where the client waits. That ranking records the order after `unknown` but does not require it. The page sent the pick to the owner, and checks of the card found two more questions that are the owner's under V5-40: the model's planted-mistake bar, missed with no fallback, and the version a remove of nothing answers. [Card 0008](../spec/cards/0008-call-stream.md) asked all four. Before the answer, the owner asked when a call ends `unknown` and why the card recommended the client form; on weighing the checks again, the builder changed its recommendation on question 1 to `kag-c0`, the form where the server refuses.

Decision:
1. **The server keeps a writer's order behind a call: `kag-c0`** (card 0008 question 1, C). The kernel logs a call's number when it takes the call. While a run of a writer's call to a partition is live, the leader refuses a later ask of that writer to that partition, and the writer sends it again; the refusal is fero's inside answer `retry` (`route-smart.2`), so no new word reaches users unless that answer cannot serve. Each run of a handler is a writer of its own. The order holds after `unknown` too. A-10 and the frame promise (`write-surface.13`) keep their words, but for two restatements every form needed: A-10 reads "one writer's writes" (a client's session, a server's own code, or one run of a handler) where it says "one process's writes"; and API 3.6's line on `await` in a loop as the one slow shape gains that a write or call behind your own unanswered call to the same partition waits for that call, and, once one such write has been refused, so do later writes to other partitions that share its slot.
2. **L2, slice 1 and the whole get room** (question 2, A). L2 goes from 110 to 115, slice 1 from 262 to 266, and the whole from 833 to 838, so the whole stays the sum of the layers (V5-25). The headroom stays 5 %. The line is card 0008's: `budget 0008: layers L0 86 L1 218 L2 115 L3 146 L4 107 L5 110 D 56 | slices S0 0 S1 266 S2 132 S3 58 S4 145 S5 78 S6 84 S7 22 S8 54 | whole 838 | headroom 5 %`.
3. **The pick stands, and DEV-03's 85 % is owed by models/call-stream before the stream's code is merged** (question 3, A). The model caught 56.1 % of its one-line mistakes on the runs that do not send a call again, and 67.3 % on any run. The owed run adds the four properties the page lacked, worlds that reach the misses marked dead or bound, and closes the four model gaps; it also runs the one-line mistakes on `kag-c0`. If it falls short, the stream's code is not merged, and the bar comes back to the owner.
4. **A remove that finds nothing answers the row's version as it stands, (0, 0) for a key never written** (question 4, A). It logs a record with no change, so its writer's numbers do not break (`judged-writes.4`), and it still answers as done (V5-17 item 19). `writer-judging.10`, which says an answer names its record's version, gains this one exception.

REJECTED:
- Question 1, A, `ka-c1`, the client waits: the least work, but after `unknown` a later write told `ok` can be overwritten by the earlier call, it rewords the frame promise and puts a condition on A-10, and the order rests on every client.
- Question 1, B, `kbg-c0`, the call's number counts at its end: it keeps the order after `unknown` only with a third rule, holds back the writer's writes to the whole slot, and drains slowly under load.
- Question 2, B, keep the budget by folding rules: two rules in one sentence hide the cost. Question 2, C, room for the open designs as well: it makes room for rules no model has shown are needed.
- Question 3, B, the pick waits for 85 %: the same work, with the stream waiting on it. Question 3, C, accept the rate and owe nothing: it restates a MUST bar for one model.
- Question 4, B, the record's own place in the log: a later guard written with it fails `conflict`, since the row's version does not move.

Consequences:
- **Promises restated** (V5-40 item 1): A-10 per writer, and API 3.6's line on the slow shape, as item 1 says. API 2, 3.6 and 7 are restated on the design branch through this record, without editing them, as V5-43 did. The frame promise stands as written.
- **The rules written** (`decision` V5-44): `stream-numbers.12` (a hand-in's stream), `.13` (a stale run's hand-ins dropped), `.14` (rechain after `unknown`), `.15` (a run of a handler is a writer of its own), `.16` (the refusal while a call runs), all L2, slice 1; `route-forward.3`, a relay that hears nothing back answers `unknown` (L1, slice 1); `methods.13`, a retry takes a new number (L4, slice 4). `stream-numbers.1` names the new kinds of writer, `stream-numbers.5` the call's take, and `judged-writes.4` and `writer-judging.10` take item 4. With them L2 holds 119 of 120, slice 1 278 of 279, slice 4 152 of 152 and the whole 862 of 879 *(counted)*.
- **What is owed before the stream is built**, by the pages' own readings: models/leader-path runs `kag-c0` in full as the pick, with its client's call timeout counted per call as `error-shape.3` says (in the busiest setting some seeds need more than the page's 200 calm ticks with the timeout restarted per copy); and item 3's run of models/call-stream. Until both pass, `stream-numbers.4`, `.6` and `.7` stay "partial model:".
- **What still waits on the owner.** Card 0003, before slice 2; if it is answered after this card, its line starts from this one's, and its question 2's A needs slice 4 at 148. The quiet machine, which is money.

## V5-45 — The stream model's 74 % is accepted for this one model, written as "DEV-03 not met, accepted"; the stream's code may merge at D4, built as the run judged it (2026-12-06; card 0009)

Context: V5-44 item 3 owed DEV-03's 85 % by [models/call-stream](../models/call-stream/README.md) before the stream's code is merged, and said that if the run fell short the bar comes back to the owner. The owed run, on 2026-12-03, by a reading fixed the day before, caught 37 of the model's 50 one-line mistakes as built (74.0 %), against a pass line of 43. With the two rules slice 1 does not write switched on, it caught 35 of 52 on the pick's way and 41 of 52 on any run, against 45. The run matched its forecast pair for pair, and each of the 13 misses is explained, in classes fixed before the run. [Card 0009](../spec/cards/0009-stream-bar.md) asked what now, with eight options, each with its case for and against, and recommended A. The owner did not pick among them: on 2026-12-06 they left the choice to the builder's judgement. The builder took the option the card recommends.

Decision:
1. **The 74 % is accepted, for models/call-stream alone, and the record says "DEV-03 not met, accepted"** (card 0009 question 1, A). The model stands at 37 of 50 (74.0 %) as built. Its 13 misses stay listed by class in [misses.txt](../models/call-stream/misses.txt): 3 equivalent (m13, m14, m63), 4 that act with no harm seen (m26, m54, m69, m70), 4 dead in slice 1's frame (m30, m60, m61, m62) and 2 dead on these worlds (m04, m32). Nothing is recounted: DEV-03 keeps its words and its count for every other model.
2. **The stream's code may merge at step D4**, once its own gates pass there: the leader-path record with the kernel, and at least 28 of the kernel's 32 switchable rules caught when switched off (crates/kernel/DESIGN.md 4.2 and 5.3).
3. **The code that merges is the frame the run judged** (the card's call 1). Slice 1 builds no table of running calls: a second copy of a call whose run is live does not wait at the leader for that run's answer. Slice 1's client reads a call's `skipped` as `ok`. Both rules wait for the slice that first sends a call again with its old number. If the code is built otherwise, the figure accepted is 67.3 %, and the record must say so.
4. **`stream-numbers.4`, `.6` and `.7` leave "partial model:"**. Their evidence names the rate and this acceptance, not a plain pass. NOTES 49 closes for the stream.
5. **The builder's calls on the card stand as listed**; none was pulled up. Calls 3 to 5 leave part of V5-44 item 3 undone, and this answer settles them as they are: only `kag-c0` is judged, model gap 2 stays open, and m04 and m32 get no world for the bar. A world for m04 or m32 may still be built as coverage, reported apart from the bar.
6. **How DEV-03 counts for later models comes as its own card**, before the next model's result (the card's call 15): equivalent pairs, pairs dead in a slice's frame, the hand list against DEV-10 (d)'s scripted set, and the smallest model.

REJECTED:
- B, count only the pairs that can act in slice 1's code (37 of 43): a recount after the result, toward a pass; it passes by no margin, and only with the direct check and with m63 read as equivalent on reruns made after the run.
- C, B's count and a short owed run for m04 and m32: it carries B's recount, grows the model past the page's scope, and may fall short again.
- D, keep the bar and make a second owed run: with both growths the most is exactly the line, and a pass would rest mostly on checks chosen knowing the misses.
- E, merge now and owe the 85 % to a later point: it owes a second time a debt the run showed cannot be paid within the page's scope as built.
- F, keep the bar, and the stream waits or leaves slice 1: no date can be given for the wait; leaving the stream out breaks A-10 behind a call, or shows no method in slice 1.
- G, measure again with mutants made by script: it does not touch why the misses are missed, very likely scores lower, and is uneven with the models that used hand lists.
- H, measure again with the smallest model's mutants: read loosely it is circular, and choosing the friendlier precedent after a fall-short looks like choosing a result.

Consequences:
- **Promises restated** (V5-40 item 1), each for models/call-stream alone: DEV-03's 85 %; V5-44 item 3's "the stream's code is not merged"; V5-44's line that `stream-numbers.4`, `.6` and `.7` stay "partial model:" until the owed run passes; and, at slice 1's end, BUILD 3.2's "a slice is done when its models pass". It reverses V5-44's rejection of card 0008's question 3 C. What changed since: the 86 % in view then did not hold.
- **The cost of item 3**, as the card's call 1 states it: a bug that sends a call twice gets a false `ok`, where the table would make the copy wait (the model's m38, m39 and m42 show it on `dup`). The safer build scores lower on this model. Slice 1 sends no copy of a call a leader took (`stream-numbers.14`).
- **What the code still stands on**: models/leader-path ran `kag-c0` under real Raft on 8,000 seeds and 20,000 deep seeds, all green, with 35 of 35 plants caught; it is seeded, not exhaustive, and it ran the record frame, with the table on. The kernel's own switched-off rules are judged at D4.
- **What stays unchecked by this model**: m04 and m32, harms slice 1's code could meet that the model is too small to show; and the four mistakes that act with no harm any property reads.
- **Not bound by this**: the slot move's members model, owed at 85 % from 62 % since card 0002 (the card's call 14).
- **Until D4 merges the stream's code, the owner may change this answer** with no code lost: stage D is built on a branch of its own. After the merge a change is a new decision.
- **What still waits on the owner.** The card of item 6, before the next model's result. Card 0003, before slice 2. The other owner points are in STATUS ("Next", item 1).

## V5-47 — Step B9's T4: the apply lets the tail go at an empty entry and four kernel rows gain their first catch, both after the run; PK1 gets one bounded round of cuts; PK3's and PK4's bars come from their first green reading; no quiet machine is bought (2026-12-06; asked after step B9's run)

Context: T4 (BUILD 2.5) asks that the kernel's planted mistakes be caught at 85 %: at stage B, at least 24 of the 28 rule ids the kernel can switch off (crates/kernel/DESIGN.md 4.2). Step B9's run caught 23 of 28 by what the rows named before the run, and 22 of 28 by the world's monitors alone, since `row-store.2` is caught only by a minimum counted on the very branch its switch turns off. Four ids were caught, but first by a monitor their rows did not name: `stream-numbers.6` and `record-key.1` by `judge`, `stream-numbers.9` by `rows`, `writer-time.3` by `append`. The fifth, `row-store.9` (the page's plant M3), passed the script `cut-and-replace`, because the kernel's apply returned at a new leader's empty entry before it let go the tail rows at or below it. With every rule on that return changes nothing, since a loss and a gain each clear the tail. Kept so, stage D's T4 (28 of 32) could not be met either. A rule of the build is that rows, monitors and off forms do not change after a run, so the builder changed none and the shortfall went to the owner with three options: (A) the apply's change and the four rows widened, both after the run; (B) the apply's change only; (C) keep 23 of 28. On the same day the owner also answered three points the pages kept for the owner: PK1's bar and the cuts, PK3's and PK4's bars, and the quiet machine.

Decision:
1. **Option A, on conditions.** (a) The kernel's apply lets the tail go at an empty entry, as at any other, before it returns; the change ships with a regression test that fails on the old code, and with every rule on it must change nothing a seed, a table or a trace shows. (b) Exactly four rows of the kernel's plants are widened, each by the one monitor that caught it first in step B9's kept run, and nothing broader, keeping the monitors they named: `stream-numbers.6` and `record-key.1` gain `judge`, `stream-numbers.9` gains `rows`, `writer-time.3` gains `append`. (c) The pages say plainly that both changes came after the run and were made by this answer, not by the builder. (d) T4 is run again and both counts are written, by the rows and by the world's own monitors; `row-store.2`'s catch through its minimum is not counted as a catch by the world. If any count is still under a bar, the pages say so and nothing more changes. (e) Gate 10's reading of a run with known misses is written again to match.
2. **PK1.** The bar stays 1.8, read at 1, 8 and 64 writers. One bounded round of cuts is made. What still misses the bar after that round is accepted for slice 1a and owed by the end of slice 1b.
3. **PK3 and PK4.** Their bars are pinned from their first green reading at step B10, as PK5's and PK6's are, and may only get tighter.
4. **No quiet machine is bought.** Timed bars are judged on the owner's own laptop when it is on and idle. Readings on the cloud box stay provisional. What needs three separate disks (P7) is owed before release. This replaces V5-41 item 3 as to where timed bars are judged and when P7 is owed.

REJECTED:
- Option B, the apply's change only (24 of 28 by the rows, 22 by the world's monitors), and option C, keep 23 of 28: not taken. The answer gave no reasons beyond the choice of A.

Consequences:
- crates/kernel/DESIGN.md 4.1 and the leader-path page list the four rows widened, each with a line saying the widening came after the run by this answer. DESIGN 7.2's point "T4 under its bar at stage B" closes with the new run's two counts; 7.3 item 2, B9's row, 5.4 gate 10 and STATUS say the same.
- PK1's open point (DESIGN 7.2) now ends for slice 1a after one bounded round of cuts and stays owed until slice 1b ends. The cut rule's (c), which cannot credit a cut that shortens a chain of waits, and the builder's line that keeps the small cuts out, were not part of this answer and stay with the owner.
- DESIGN 5.6's table gives PK3 and PK4 the bar "the first green run, at B10; only tightens", and the open point on their bars closes.
- The quiet machine leaves the owner's list. Timed numbers on the cloud box are still marked provisional.

## V5-48 — PK2 is read as PK1 is, PK3 to PK6 keep their bars with a cloud reading over one only a provisional finding, and the judge refuses a field write below bytes only where the log end does (2026-12-07; the kernel's DESIGN 7.3 items 8 and 14; the owner's answer, by deferral)

Context: the kernel's build had two points waiting on the owner, each sent up with options and a recommendation. One came from step B10. PK2 runs PK1's whole frame at 10,000 rows against PK1's bar of 1.8 and misses it at 1, 8 and 64 writers, by more than PK1 does. V5-47 accepted for slice 1a what PK1 still misses after one bounded round of cuts, but did not say whether that also covers PK2. And with nothing changed, the cloud box's noise went over the bars of PK3 to PK6, set at B10 from their first green run, in six of eleven runs, so on that box gate 9 could not tell noise from a real slip. The options were: (A) read PK2 as PK1 under V5-47, keep PK3 to PK6's bars, and log a cloud reading over one as a provisional finding to be judged on the owner's laptop; (B) set PK3 to PK6's bars again from the first kept green run; (C) set them with a margin for the noise. The other point came from step B11. `wire`'s edits refuse a field write that steps below bytes by a name that is not an index or `length`, and `data` 5 takes it, so the judge has to leave such a write out before it is logged. B11's judge kept no log-end value, so while a judged record of a key, not yet applied, might hold bytes, it left out every field write of that key, a legal write next to the bytes too. Users could meet that refusal in slice 1; it was the first left-out answer that turns on state, and two copies of one ask could get different answers. The options were: (A) refuse just what the log end refuses; (B) keep B11's cautious form for slice 1a and owe the exact form by slice 4. The owner left both choices to be made for them, asking that the sound fix be preferred to a quick one that would cost more later. The answers below were given by that deferral.

Decision:
1. **PK2 to PK6: option A.** (a) PK2's miss of its 1.8 bar is accepted for slice 1a in the same way as PK1's under V5-47 item 2, and owed by the end of slice 1b. (b) PK3 to PK6 keep the bars committed at B10; none of them moves. (c) A cloud-box reading over one of those bars is written down, with its numbers, as a provisional finding, and judged on the owner's laptop when it is on and idle (V5-47 item 4). (d) Nothing is loosened: no bar, no pin, no rule for reading a pin and no cut rule changes. (e) Gate 9's reading on the cloud box says so: PK1's and PK2's failing lines are the accepted, owed misses; a line of PK3 to PK6 over its bar is a provisional finding, never a reason to run again until it passes; every other line must read `ok`.
2. **A field write below bytes: option A, the exact refusal, now.** The judge refuses a field write only when, at the log end (the applied value, then every judged record not yet applied, in order), the write's path really does step below bytes by a name that is not an index or `length`. A legal write beside bytes is always taken. This replaces B11's cautious refusal. The design is written before the code; the kernel stays `no_std`, with no I/O, no float and no `unsafe`; and the code comes with tests: the seeded log-end test holding the judge to the log end in both directions, a test that a write beside bytes is now taken where B11 refused it, and the earlier planted mistakes still caught.

REJECTED:
- For PK2 to PK6, option B, which pins from one run so the box goes over the bars more often, and option C, which needs a margin of at least 3.9 %, hides any slip smaller than that on every box, and fixes a bar's value. For the refusal, option B: it would keep for slice 1a a refusal users can meet and that can differ between copies of one ask, and leave the fix for later, the kind of quick fix the deferral asked to avoid.

Consequences:
- crates/kernel/DESIGN.md 5.4 gate 9, 5.6, 7.2 (PK2's point and the noise point) and 7.3 item 8, STATUS Next items 1 and 4, CLAUDE.md and perf/kernel-vs-best's README read gate 9 as above. Gate 9 still ends `FAIL kernel-vs-best` on PK1's and PK2's lines until they hold. PK2's point stays open and owed until slice 1b ends, like PK1's; the noise point closes.
- On the cloud box, gate 9 can no longer catch a real slip of a few percent in PK3 to PK6; only a run on the laptop can. That is the cost option A named.
- The judge's below-bytes check changes as the kernel's DESIGN 2.5 says, and 7.3 item 14 and its 7.2 point close. The extra work falls only on a key whose row, or whose judged records not yet applied, may hold bytes.
- Left open: the refusal still writes no record, so once the row changes a later copy of an ask can be refused while an earlier copy is taken, and a client that treated the refusal as final would report a committed write as refused. Which SHAPES 11.7 code Node answers for the refusal, and so whether the client can say `unknown` there, is a name users read; this answer does not give it.

## V5-49 — Card 0011's answers: a call past its deadline answers `timeout` now; every attempt carries a call id; a partition's link and the deriver's read of the log come into slice 1; `client-sessions.7` reads as a limit; only a call's `unknown` leaves a hole; slice 1's budget grows by 2 (2026-12-07; card 0011)

Context: [card 0011](../spec/cards/0011-slice1a-pages.md) asked six questions from slice 1a's four design pages (server, client, deriver, recorder), each with a pick (A). Question 2 was restated before any answer, with both options' costs, and question 6 joined it, both found at the client's step C4, which built questions 1 and 2's answers behind one seam each. Questions 1 and 3 each move rules from slice 4 into slice 1, past slice 1's ceiling, so question 7 asked for the room. The owner answered questions 1 to 4, and left 5 to 7 to the builder, who took each pick.

Decision:
1. **A method call past its deadline answers `timeout` in slice 1** (question 1, B). Its outcome is `refused` if no copy left the client and `unknown` once one did, and its `cause` is the code of the call's last answer, or `unknown` when none came (`error-shape.3`, which moves from slice 4 to slice 1). Its number is a hole either way (`stream-numbers.14`).
2. **Every attempt carries a call id** (question 2, B). The `ASK` gains field 19, the call id: the writer's count of its attempts under field 5's id in its life, from 1, the same on every copy, and 0 on a hint. An attempt's text in a `FeroError` is that id in hex, a dash, then the call id, for every attempt, a call on a whole resource included. A change to a fixed byte shape, made by this answer. SHAPES question 29 closes for the attempt's text.
3. **A partition's link comes into slice 1** (question 3, B): selector kind 2, and `connect` below a resource's root keeps the lens's partition live, as `connect.1` reads. `selection.4` and `.5` move from slice 4 to slice 1.
4. **The deriver reads the log from a place in slice 1** (question 4, B). A log reader in the server's own process whose place is below the ring's floor is served from the group's log, not ended `expired`: in 1a from the world's Raft log, in 1b from the journal. No rule moves. `expired` is left for a place the log itself no longer holds.
5. **`client-sessions.7` reads as a limit, not an order** (question 5, A). A refusal may be left out of the log only on an attempt's first send; a deriver's marked write refused on the row is logged even then (`srchi-marks.6`). Both rules keep their words, and SHAPES 7.5 field 10's note names the case.
6. **Only a call answered `unknown` leaves a hole** (question 6, A). A write answered `unknown` goes again with the same number until a definite answer, as both models and the client do. `stream-numbers.14`'s text narrows to the call, still one sentence; no count moves.
7. **Slice 1's budget grows by 2 and slice 4's shrinks by 2** (question 7, A): slice 1 from 266 to 268, slice 4 from 145 to 143, the layers and the whole unchanged, so the three rules of items 1 and 3 move.

REJECTED:
- Question 1, A, `unknown` now and `timeout` from slice 4: a code users see would change at slice 4.
- Question 2, A, the session, the slot and the number: no byte change, but a call on a whole resource would be named by its session alone.
- Question 3, A, the whole resource only until slice 4: `connect.1`'s partition would wait three slices.
- Question 4, A, the ring's floor: a deriver down past the ring would stop, and its target be rebuilt by hand.
- Question 5, B, "always left out on a first send", with the deriver's case written into the rule as an exception.
- Question 6, B, the text as written: a write told `unknown` would end there with its number a hole, the client and both models would change, and app code would meet an `unknown` that sending again settles.
- Question 7, B, keep the budget: the partition's link would come without `selection.4` and `.5`, so a partition inside a whole-resource link would open a link of its own.

Consequences:
- **Rules moved** (V5-40 item 1, budgets): `error-shape.3`, `selection.4` and `.5` to slice 1, which holds 281 against 281 with headroom; slice 4 holds 149 against 150; the whole 862 against 879 *(counted)*. budget.json and card 0011 hold the new line; slices.json follows the ledger.
- **Bytes** (V5-40 item 1, fixed byte shapes): SHAPES 7.5 gains field 19 (item 2); 7.6 and 11.8 bring selector 2 into slice 1 (item 3), and 7.6's mode 2 reads below the ring for a reader in the server's own process (item 4). `wire`, the client's codec and their golden files follow.
- **Ledger text**: `stream-numbers.14` (item 6). No other rule's text changes.
- **Work** *(the card's guesses)*: the partition's link about 400 lines, across the client's C5 and `flow`; the log read about 400 lines in 1a, across Node, `flow` and the deriver, and 600 more in 1b. The pages' step tables carry them.
- **What still waits on the owner**: the points under STATUS "Next".

## V5-50 — A field write below bytes is refused `bad-shape`, by a new slice-1 rule beside `shape-rule.2`, and logged on a resend; slice 1's budget grows by 1 (2026-12-07; card 0012)

Context: since V5-48 the judge refuses a field write only when, at the log end, its path steps below bytes by a name that is not an index or `length`; `data` 5 would spread the bytes into keys, and `wire`'s edits refuse the step (`Inherited`). The kernel answered that refusal with its internal code, 255 (`judge::LEFT_OUT`), which never ships, so no code of SHAPES 11.7 named it, and since that code cannot go in a record, the refusal was left out of the log on every copy. The refusal turns on the row the server holds, not on the ask alone, so two copies of one ask could get different answers: a later copy refused, and an earlier copy, still on its way, taken once the row had changed. A client that read the refusal as final would tell app code `refused` for a write that then committed. [Card 0012](../spec/cards/0012-below-bytes-code.md) (the kernel's DESIGN 7.3 item 15, raised by the client's lane) asked which code Node answers, with three options: (A) `bad-shape` (5), with `shape-rule.2` widened to bytes and that part brought into slice 1, the refusal logged on a resend by `client-sessions.7`; (B) a new name in 11.7's first block; (C) no code for now, the client reading the internal code's answer as `unknown`. The card recommended A. The owner answered with the recommended option. The card had put how the rule splits to the owner with it; the owner left that to the builder, who settled it under this answer (item 2).

Decision:
1. **The refusal is `bad-shape` (5)**, a name already in SHAPES 11.7's "fix the call" block. The judge answers it with that code, not its internal one.
2. **The rule splits in two ids.** `shape-rule.2` keeps its text, its layer (L2) and its slice (4). A new id, `shape-rule.3`, in slice 1 and layer L2, holds the bytes part: a field write whose path steps below bytes by a name that is not an index or `length` is refused `bad-shape`, as `shape-rule.2` refuses a parent that is a string, a number or null. No other rule's text changes. The builder took two ids over moving the whole of `shape-rule.2` into slice 1, which would bring its other parts, slice 4's, in early.
3. **The refusal is logged on a resend, by `client-sessions.7`'s rule**, as the other final refusals are: a first send's leaves no record, and a resend's is logged as a record with no change and outcome 1 with code 5, answered once that record commits (`writer-judging.2`). So a late earlier copy meets the kept refusal at the stream's mark and gets the same answer.
4. **Slice 1's budget grows by 1 and slice 4's shrinks by 1**: slice 1 from 268 to 269, slice 4 from 143 to 142, the layers and the whole unchanged, as V5-49 item 7 moved room between them.

REJECTED:
- Option B, a new name: users would learn a name for ever, and once slice 4 lands there would be two names for "the row's shape rules this path out", beside `bad-shape`, which already turns on the row in the same way.
- Option C, no code for now: app code would be told `unknown` for a write that was refused and will never commit, the refusal would stay outside `client-sessions.7`, so the copies could still split, and slice 4 would owe the same question again where `bad-shape` meets it.
- Moving all of `shape-rule.2` into slice 1 (the other way to take option A): its parts on strings, numbers, null and arrays would come four slices early, with their sites and tests.

Consequences:
- **Ledger and budget** (V5-40 item 1, budgets and a rule's text): `shape-rule.3` is added, slice 1, L2. Slice 1 holds 282 records against a ceiling of 282 (269 and 5 %), slice 4 149 against 149 (142 and 5 %), L2 120 against 120 (115 and 5 %), the whole 863 against 879 *(counted: the ledger gate)*. budget.json and card 0012 hold the new line; slices.json and spec/README.md follow the ledger. Slice 1 and L2 have no room left for another record without a card.
- **Bytes**: none change. SHAPES 11.7's list of codes slice 1 can meet on a wire gains `bad-shape`, and 7.5 field 10's note names this refusal among those logged on a resend.
- **Code**: the kernel's judge answers code 5 at the below-bytes refusal, under a `shape-rule.3` marker, and logs it on a resend; `judge::LEFT_OUT` stays for what slice 1 still leaves out. The client reads `bad-shape` as it reads `conflict` and `absent-row`: a hole on a first send only, and `refused` on any copy. The kernel's DESIGN 2.5 and 7.3 items 6 and 15, its 7.2, and the client's DESIGN 2.4, 2.11 and 7.2 item 9 follow.
- **Left open**: a first send's refusal still writes no record, as for every final refusal under `client-sessions.7`; the kernel's DESIGN 7.2 says what that leaves.
- **What still waits on the owner**: the points under STATUS "Next".

## V5-51 — `shape-rule.3`'s planted mistake is caught by a leader-path world that writes bytes; Node keeps its strict reading for the kernel's `LEFT_OUT` until slice 1's end (2026-12-07; the kernel's DESIGN 7.2 and 7.3 items 2 and 6; the owner's answer, by deferral)

Context: two points of the kernel's build were with the owner, both found at step B11c and its review. First, `shape-rule.3`'s row in the kernel's plants (the refusal of a field write below bytes by a name, V5-50). Its marker is reached by every field write to a row, but the leader-path world's clients never write bytes, so with the rule switched off nothing changes and no monitor can catch it. Its row reads "reached, not caught", and a full `lead-plants --path kernel` run ends `FAILED`, 28 of 29, where the kernel's DESIGN 5.4 gate 10 wants `ok`. The ways put to the owner were: accept the failing line until the full-stack world writes bytes, read as a known miss; teach the leader-path world to write bytes so the row can be caught; or leave the row out of the kernel's plants. Second, the code Node answers for the kernel's `LEFT_OUT`, the internal code for what slice 1 still leaves out (the kernel's DESIGN 7.3 item 6). Since V5-50 the client reads `bad-shape` as logged on a resend, but `LEFT_OUT` is never logged, so its code must be one the client reads as never logged: a not-now code (70 to 89) or a new name, both the owner's. Until an answer, Node took the strictest reading (server/DESIGN.md 2.5): `bad-shape` on a session's first send only, and no answer to a resend's or a deriver-stream ask's, which leaves `slot-table.3` unmet for them. The owner gave both answers by deferral to the project's lead.

Decision:
1. **`shape-rule.3`'s plant is caught in the leader-path world.** The world learns to write bytes now: some writes-only seeds write a bytes value (SHAPES 4's tag 10) at a field and later a field write below it by a name that is not an index or `length`. The plain model and the model's path refuse that write `bad-shape` as the kernel does, so a monitor that compares the kernel's path with them catches the rule switched off, and a full `lead-plants --path kernel` run can end `ok`, 29 of 29. Which seeds, which monitor and the off form are written on the kernel's design page before the first run that writes bytes, and are not changed after it. Until this lands, a full run's 28 of 29 is read as a known failure.
2. **Node keeps today's strict reading for `LEFT_OUT`**: `bad-shape` on a session's first send only, no answer to a resend's or a deriver-stream ask's, and `slot-table.3` unmet for those. No new public name is added. The point is looked at again at slice 1's end.

REJECTED:
- For `shape-rule.3`: counting the row as a known miss until the full-stack world writes bytes, which leaves a planted mistake no world catches and a gate that fails; and leaving the row out of the kernel's plants, which takes an id out of T4's count without a catch.
- For `LEFT_OUT`: a new error name, which users would learn for ever for a case no conforming client meets now; and a try-later code, which would tell a client to send again a write that will be refused again.

Consequences:
- The kernel's DESIGN 4.1, 5.4 gate 10 and 7.2 point on `shape-rule.3`'s row, the leader-path page's row, and STATUS Next item 4 follow item 1; the point closes when a full run ends `ok`, 29 of 29.
- The kernel's DESIGN 7.3 item 6 and STATUS Next item 4 follow item 2. The point stays open, due at slice 1's end; the strict reading, and `slot-table.3` unmet for a resend's and a deriver-stream ask's `LEFT_OUT`, are known until then.
- No rule's text, no budget and no byte changes.

## V5-52 — Stage D's record is read at its point 3 for what the point guards: no copy of a call a leader took is judged a repeat (2026-12-13; card 0013; the kernel's DESIGN 7.3 item 16; the owner's answer, option A)

Context: stage D's record with calls ran on the kernel's path at step D4. Every line of its reading was met but point 3, which wanted the count of call asks judged a repeat to be 0 in every seed. The record counted 90 for the pick, 62 for the control and 205 in the deep sweep. Each of the 357 is a late copy of a call to which no judge ever gave the verdict that takes a call: its client had given the call up at its deadline, the number had become a hole, and the late copy was judged a repeat and told `skipped`, as the stream's rules ask. The kernel and the plain model agree on each. Point 3 was written to guard another case, the one where the kernel with no table of running calls (V5-45) and the model with one part: a copy of a call a leader took. A second count, added after two reviews and before this answer, reads that case by itself, and it is 0 in all 36,000 seeds. To read the point for what it guards is a looser reading of a condition written before its run, so the builder did not make it. Card 0013 put three ways to the owner: write the point again and run the record again (A), take the record as it ran (B), or keep the point and change the test world (C).

Decision:
1. **Point 3 is written again**: no copy of a call a leader took may be judged a repeat. "Took" is read at its widest: any judge, on any server, in any term, at any time in the seed, gave any copy of the call the verdict `Call`, whether or not its take later committed.
2. **The runner counts both numbers in every seed.** The copies of a call a leader took must be 0 in every seed of both options and of the deep sweep. The count of every call ask judged a repeat is printed and judges nothing.
3. **The record is run again whole by it**, at one commit. Stage D merges when that run passes (V5-45).
4. **Reading E11 on the model's page is read the same way** (the card's added point 3). Its first sentence, that no call is ever answered `skipped` in this world, is not held; what holds is that no copy of a taken call is sent again. The `calls` monitor's clause on `skipped` stays not built, and the second count is its check in this record.

REJECTED:
- B, the record taken as it ran: it leaves a failed line in the record for good, on a sentence that was never true of this world.
- C, the point kept and the test world changed so that no late copy of a call the client gave up reaches a leader: the late copy is real behaviour that the rules name and the kernel must handle, and a world without it tests less.

Consequences:
- The leader-path page gets a dated paragraph under point 3 and a paragraph (p) in the frame; the old sentences stay as written. `lead-cover`'s last line of the count begins `ok` when the second count is 0. The record's first two runs and their failed line stay on the pages and in the history.
- The kernel's DESIGN 7.3 item 16 and STATUS's open point close when the run made by this passes.
- A written condition changed after its run, by this answer only. Both counts stay printed in every run.
- No rule's text, no budget and no byte changes. No line of the kernel changes.

## V5-53 — A deriver's restart past a cut of its source's log is kept as a known bug now, and its restart rule is fixed in the deriver's last step, with its model checks (2026-12-14; card 0014; server/derive/DESIGN.md 6.4, R4c's amendment 2; the owner's answer, option A)

Context: step R4c's world found that a deriver restarted after a cut of its source's log stops for good once the cut passes an idle slot's last record. A life runs again the record its lowest mark names, so a slot's cursor sits one below its last record even when every write of that record has landed. A cut past that record leaves every reader's cursor below the cut, so each `END expired` finds its marks below the cut and stops; a jump needs a later record some life has run. In the world, `cut` stopped on 229 restarts in 200 seeds and never jumped, so gate 28's `cut` count of jumps reads 0. From slice 1b on, when the journal is cut, a deriver restarted past an idle slot would stop for good. Card 0014 put three ways to the owner: keep it as a known bug and fix the restart rule in R5 with the deriver's model checks (A), fix it in R4c (B), or accept it as how slice 1 works (C).

Decision:
1. **The bug stays on STATUS's open list**, and gate 28's `cut` count is read as owed until R5. R4c merged with that line marked owed.
2. **R5 fixes the restart rule**: a record counts as done once a mark says that all of its writes have landed, so a restart can pass a cut record. The rule is checked by the deriver's model before the code relies on it, and is built once. Gate 28's `cut` count must then be met.

REJECTED:
- B, the fix in R4c: the rule would be built before the model that checks it, and R5 might change it again.
- C, the stop accepted: from slice 1b on, the journal's cuts would stop derivers that had done all their work, and one started again under a new name reads its source from the start.

Consequences:
- The deriver page's R5 row gains the restart rule's fix and gate 28's `cut` count; its 6.4 note on R4c's amendment 2 points here.
- No rule's text, no budget and no byte changes by this answer.

## V5-54 — After a session lapses, each group closes the session in its own log, and the client waits for each write's own answer (2026-12-14; card 0015; models/client, "The lapse part"; the owner's answer, option A)

Context: the client model's lapse part checked a session's lease in `#sessions`, its lapse and its writes to one group, with copies of `#sessions` that apply its log at their own pace. A lapse that never commits is safe. A lapse applied late is not: each group learned of a lapse when its own server's copy of `#sessions` applied it, and a copy that lags, is cut off or has just restarted can let a group take a lapsed session's write after its client was told `unknown` for it, so the write lands late (a trace of 13 states). The server page's named change, a leader that waits until its copy of `#sessions` has applied that group's commit point, does not close it (a trace of 14 states). And `client-sessions.5` as written, that no write outlives its session, holds in no option: a write taken just before a lapse commits may commit in its group just after. Card 0015 put three ways to the owner: each group closes the session in its own log and the client waits for each write's own answer (A), each group checks the lease's end by its own clock (B), or keep the design and say what it does (C).

Decision:
1. **Each group closes the session in its own log.** When a group first meets a write of a session whose lapse its server has applied, it writes the lapse into its own log. From that entry every leader of the group refuses the session's writes, by its own log.
2. **At a lapse the client tells no write `unknown`.** Each open write of the session is sent again and ends at its group's answer: `done` if it landed, or a new refusal, `lapsed`, if it never will.
3. **`client-sessions.5` is written again** to say that each group ends a session at an entry of its own log, so no write lands after its client was told it did not.
4. **The model runs first.** The lapse part's larger bound and its planted mistakes run on this design's model before C7's code; it held on the smallest bound, 16,290,816 states.

REJECTED:
- B, a check of the lease's end by each group's clock: it holds only while servers' clocks agree within a margin, a new assumption no model here checks, and a write taken just before a lapse may still land after its client was told `unknown`.
- C, the design as it is: `unknown` after a lapse would mean "may land at any later time", which app code must then handle.

Consequences:
- A new refusal name users see, `lapsed`, with its code in SHAPES's draft. The refusal is held by `client-sessions.5` as written again: no new rule id, so no budget line changes.
- The client page's 2.7, the server page's 2.12 and its step S5b, the kernel's step for the lapse entry and the judge's check, and the client's C7 and C9b follow, pages and the ledger's text first, then the code.
- A lapsed session's writes stay open until their groups answer; a group's lapse entry is the point where the session ends in its log, which the cleanup of a session's rows needs later.

## V5-55 — A handler that lets an `unknown` through ends its call `threw` (2026-12-14; the server page's 7.3 point found at S7a; the owner's answer, option A)

Context: a method's handler that awaits a write, or a nested call, and does not catch its `unknown` used to end its call `unknown`, since a FeroError a handler throws ends the call with its own code (`methods.10`). A client reads a call's `unknown` as "it may never have left": the call's number becomes a hole (`stream-numbers.14`). But the call did run, and the writes it handed in before may stand. The point went to the owner with three ways: end the call `threw`; keep `unknown`; or a new answer code.

Decision:
1. **A FeroError of code `unknown` that a handler lets through ends its call `threw`**, its message the reason, with the writes made before it kept, as any other throw. It holds for a write's `unknown` and for a nested call's, since the run cannot tell them apart and the call ran in both.
2. **`methods.10`'s text says so**: a FeroError from a write inside reaches the caller as itself, but `unknown`, which answers `threw`, since the call ran.
3. Every other code a handler lets through still ends the call as itself.

REJECTED:
- B, keep `unknown`: the caller cannot tell a call that ran from one that never left, and its number is a hole though the call was taken.
- C, a new answer code: the most exact, but a new code in the fixed byte shapes and one more answer every client must handle.

Consequences:
- The server page's 2.9 (as built at S7, main thread item 8), its `call-ends` line and its 7.3 point follow; `server/run.ts` ends such a run `threw`, held by a J-run row.
- The `methods` world's `call-ends` takes a `chain`, a `fan` or a `twice` told `threw` only with an `unknown` error's message as its reason. A `methods` seed whose nested call was answered `unknown` hands down `threw` where it handed down `unknown`, so its line may move.
- One rule's text changes. No budget, no byte shape and no code number changes.

## V5-56 — The lapse model's four missed mistakes run again on the main bound as first written (2026-12-15; card 0016; the owner's answer, option A)

Context: the client model's lapse part, on V5-54's design, caught 16 of its 20 planted mistakes, against a bar of 17 written before the run ([models/client](../models/client/README.md), "Results on V5-54's design"). In that run the main bound was cut to one copy of an ask in flight, and each mistake had 20 minutes on it. Three of the four missed need two answers in flight at once, which only the main bound reaches. Card 0016 put three ways to the owner: run the four again on the main bound as first written and count both readings (A); accept 16 of 20 for slice 1a (B); or add properties that catch the four (C).

Decision:
1. **The four run again** on `lapse-main-group` with `Copies` 2, the bound as first written, each up to an hour; each mistake's other runs as before.
2. **Both readings go on the page, the first first.** If the second reaches 17, the bar is met on the second reading; if not, card 0016's question stands again, with that result.

Result *(checked, 2026-12-15)*: 16 of 20 again. Each of the four passes `lapse-small-group`, leaves each goal reachable, and ends its hour on `lapse-main-group` with no fault. The run was made the same day, before the answer, as A wrote it, and it is the one recorded; it was not run a second time.

Not taken now: B and C. The bar is not met on the second reading, so card 0016's question stands again between them.

Consequences:
- models/client's README gains the second reading after the first; `results/lapse-mutants-copies2.json` holds its runs.
- The open bug on the lapse part's planted mistakes stays, and card 0016 is open again. No rule, budget, bar or byte shape changes.

## V5-57 — The lapse model's planted mistakes: 16 of 20 is accepted for slice 1a (2026-12-15; card 0016; the owner's second answer, option B)

Context: V5-56 ran the lapse part's four missed mistakes again on the main bound as first written. The second reading was 16 of 20 too, so card 0016's question stood again between B, accept 16 of 20 for slice 1a, and C, add properties that catch the four and run them again.

Decision:
1. **16 of 20 is accepted for slice 1a.** The bar of 17 is recorded as missed, not met.
2. **The page keeps the four and why each was not caught**: `m04`, `m05` and `m13` change nothing in any state the small bound reaches (`LapseSame.tla`), and need two answers in flight at once, which only the main bound reaches, and it does not end within its hour at either `Copies`; `m06`, the last renew sent again, changes the steps but no property. B's figure, 16 of 17 (94 %), stands beside the count.
3. **A later step that widens the model owes the reading again.** Until then the miss stays in STATUS's open bugs.

REJECTED:
- C, add properties after seeing the misses: it would likely catch only `m06`, and a property written to fit the mistakes it must catch says less than one written before the run.

Consequences:
- models/client's README and card 0016 say the miss is accepted. No rule, budget, bar or byte shape changes.

## V5-58 — Slice 1b's shell: where `unsafe` lives, its outside crates, when its code starts, and the mark model's slice (2026-12-17; card 0017; the owner's answer, option A on all four)

Context: the shell's design page (spec/SHELL.md), written before its code and fixed after its review, raised four questions that are the owner's under V5-40: a second place with `unsafe` (questions 1 and 2), an answer of the owner's that names "before slice 1b" (question 3), and a model slices.json owed "before slice 1b's threads" (question 4).

Decision:
1. **The addon is a crate of our own, `node`, that declares Node-API by hand.** It is the one crate with Node-API's `unsafe`: about 14 functions, each `unsafe` block with its reason, counted by a gate against the page's list, with no outside crate, as probe P4's addon was.
2. **The shell's outside crates may hold `unsafe` in their own code.** `io` takes `mio` (with `libc` under it) for the readiness loops and `rustix` (or `nix`, picked at H1 by licence and size) for `fallocate`, each on an allow-list with its licence, checked by a gate; `io`'s own code stays under `forbid(unsafe_code)`. `rustls` is used only in the timing build.
3. **Slice 1b's untimed steps start now.** V5-41 item 3 and V5-42 item 4, as V5-47 left them, now read "before slice 1b's timed pins": the laptop's first sheet (the floors, P4's lines again in V5-42's form, the rivals' numbers) runs before any timed pin of 1b is read. A P4 miss on the laptop still kills P4 and reopens V5-42.
4. **The row store's mark model moves to slice 2**, the slice whose threads first read the store (a cut read by the journal thread, ROWSTORE part 3), with its three planted mistakes. In slice 1b every read is a kernel input on the kernel thread (SHELL pick 6). If pick 6 fails P4's line in 1b and the store is read off the kernel thread, the model comes back into 1b.

REJECTED:
- Question 1: B, napi-rs (about 20 crates, `unsafe` written by its macros into our build, 85 ns more a call); C, a process beside Node (33 µs a synchronous call); D, the kernel in WASM with the I/O in JavaScript (1.4 times slower, PERF-08, -09 and -11 likely missed).
- Question 2: B, `io` declares the epoll calls itself (a second counted place); C, one blocking thread a socket.
- Question 3: B, wait for the laptop.
- Question 4: B, build the model in 1b for code 1b does not build.

Consequences:
- spec/SHELL.md's steps H1 to H12 may start; no step waits on the card. slices.json moves the mark model from slice 1's models to slice 2's. No rule, budget, bar or byte shape changes.

## V5-59 — Slice 1b's four: the hop judged on the laptop, all of `shape-rule.2` in slice 1, the caps in MiB, four stops' names (2026-12-19; card 0018; the owner's answer, the recommended option on each)

Context: the shell's page (spec/SHELL.md 7.3, items 15, 16, 12 and 10) raised four questions that are the owner's under V5-40: a speed bar's miss, a rule moved between slices, a number users meet, and refusal names, a fixed shape. The owner took the recommended option on questions 2, 3 and 4. Question 1 was not asked again: H8 was built on its option A, and the laptop's sheet reads the hop, as option A says.

Decision:
1. **The thread hop is judged on the laptop** (question 1, option A). Its misses on the cloud box stay provisional findings; P4's line read on the laptop is the kill (SHELL 2.8, 5.5).
2. **All of `shape-rule.2` is in slice 1** (question 2, option A+). A field write whose parent, or the row, is a text, a number or null, a step on an array that is a name or `length`, or an index past an array's end, is refused `bad-shape`; a key `__proto__` at any step is refused `bad-key`; a remove of an array's own item is refused `sparse-hole`. An index inside an array is taken and the array kept, as `data` does, and so is an index equal to the array's length (an append, which leaves no hole).
3. **The caps are in MiB** (question 3, option A). A record and a batch are at most 2^20 bytes, as built; SHAPES and the API page say MiB where they say MB.
4. **The four disk stops are named** (question 4, option A): `dir-condemned` (a dir marked condemned, or one holding a file of another dir), `group-tainted` (a group whose journal has an unreadable row with rows after it), `dir-version` (a file whose version boot cannot read) and `journal-unreadable` (a restore or read-back the journal reader cannot read). They join SHAPES 11.7.

REJECTED:
- Question 1: B, cut inside an entry's apply now; C, a client frame stepped in pieces; D, a longer spin for the answer; E, a core of its own for each thread; F, a longer wake window.
- Question 2: A, the array half only (the guard stays red on two classes until slice 4); B, `data` 5 makes a clean `{}` below an array; C, SHAPES bytes for an array with named fields; D, leave it until slice 4.
- Question 3: B, MB as 10^6 bytes.
- Question 4: B, one name, `dir-broken`, for all four; C, other names.

Consequences:
- `shape-rule.2` moves from slice 4 to slice 1 in the ledger. Slice 1 already held 282 records, its budget of 269 with its 5 % of headroom, so the move raises slice 1's budget to 270 and lowers slice 4's to 141; layer L2 and the whole (838) do not change.
- The kernel's judge reads the kind of each parent on a write's path at the log end. PK1 and PK2, already over their bar, are read again after it. The codec guard is to go green on its whole draw in slice 1 (SHELL 6), so gate 10's codec line can turn green.
- Each of the four stops ends the process with its name, as `disk-full` and `dir-held` do.

## V5-60 — The names a live process starts by: one object style (2026-12-19; card 0019, question 1, the row on SHELL 7.3 item 18; the owner's answer)

Context: the first example and the package's entry on Node start a server and a client by the test package's names, `startShell`, `stopShell`, `health`, `startClient`, `stopClient` and `derive`, which no one chose and which an install gives (SHELL 7.3 item 18). Card 0019's question 1 asked whether to keep them or name them; the owner asked for options and chose a style of objects.

Decision:
1. A server is started by `fero.server(settings)`, which resolves to a handle; the handle's `stop()` stops it and its `health()` reads its health.
2. A client process is linked by `fero.connect(...)`, which resolves to a handle; the handle's `close()` ends the link.
3. The deriver is `fero.derive(...)`.
4. The six old names leave the package's entry. Their arguments and what they do stay as built; only the names and the handle shape change.

REJECTED: keeping the test package's names, and the other naming styles offered with this one.

Consequences:
- server/index.ts, the first example, `tools/pack.mjs`'s list of names an install must give, the tests that start a live process, and the pages that name them (SHELL 2.12, 7.3 item 18; CLAUDE.md; STATUS) change to the new names. No byte, rule, budget or bar changes. The other rows of card 0019 stay open.

## V5-61 — Slice 1's end: names, rule texts, what stays, bars not met, two promises (2026-12-20; card 0019; the owner's answer, the recommended option on each question)

Context: card 0019 put five groups of points that are the owner's under V5-40 and due before slice 1 ends. One row, the names a live process starts by, was answered first as V5-60 and is built; the owner then took the recommended answers on the card. V5-60 stands for its row.

Decision:
1. **Words users meet** (question 1, A):
   - A start that fails on the system (a dir that does not exist) is refused `config` (SHELL 7.3 item 17).
   - A hand-in's reason with no `ANSWER` field stays as built: a text, else an empty text (server/DESIGN 7.2).
   - `LEFT_OUT` keeps the strict reading (kernel 7.3 item 6; V5-50 and V5-51's revisit at slice 1's end is closed by it): `slot-table.3` stays unmet for a resend's and a deriver-stream ask's refusal.
   - `write-surface.3`'s text says the bound on a number step, 2^53, refused where a write is issued (kernel 7.3 item 13).
   - The client's `sessionMs` option is no user's: it leaves the client's options (SHELL 7.2).
   - A server that stops on a named refusal exits with status 1, and its name and number go on the error stream (SHELL 7.3 item 19).
   - `__proto__` where a write is issued stays as built: the client refuses it `invalid-key` with the other inherited names; the kernel's `bad-key` is what a client that does not check meets (kernel 7.2).
2. **Rule texts follow the code** (question 2, A): `links.8` says the route reads each kept ask's fields once and the tape reads each `APPEND` frame again to name its rows (SHELL 7.3 item 13); `dir-lease.16` and `.17` take the page's proposed text (item 9); `subscribe.14` and `.16` are restated for a whole link, with a partition's reading beside them (client 7.3 item 7); `fold-all.6` allows identity within one fold and a field link's last value (client 7.3 item 8); the paused holder is taken as it is, a known gap of up to one touch period (SHELL 7.3 item 14); the map prints the scan's counts and a ledger record may hold its sites (SHELL 6, "The map"; spec/README).
3. **What stays past slice 1** (question 3, A): the kernel's wait past the set number of notices is the one allowed stand-in, kept as a page line, not a ledger record, until `row-store.8` in slice 2; `#sessions` opened by the shell's start is allowed until the founding slice (`system-resources.1`); the stream table's `start` is keyed, as the key index already is (kernel 7.2; SHAPES question 5).
4. **Bars not met** (question 4, A): the client sites' bar stays 39, closed by a seeded catch inside its frame, and T4's gate waits for it; RC1's third bar becomes a bar on the bytes that grow with values, with the ratio recorded (RECORDER 7.3 item 2, option B).
5. **Two promises** (question 5): NOTES J is no promise: the client page says a client reads nothing into the order of several answers to one session in one step. Calls at once: no bound; option D now (read a partition's name only when the ask's stream runs a call) and option B (a counted pin on what the running calls' list costs) (kernel 7.3 item 17).

REJECTED: question 1, B (row by row); question 2, B (keep every text and change the code); question 3, B (close all three before slice 1 ends); question 4, B (accept the first as a known miss, RC1's option A); question 5, a promise of answer order, and options A (a bound on calls), C (find running calls by their stream) and E (leave it).

Consequences:
- Rule texts change in the ledger for `links.8`, `dir-lease.16`, `dir-lease.17`, `subscribe.14`, `subscribe.16`, `fold-all.6` and `write-surface.3`, each written on its page first. No budget moves: no record is added.
- Code: `config` for a start that fails on the system; exit status 1 for named stops; `sessionMs` out of the client; the stream table's start keyed (PK1 and PK2 read again); the call list's cut and its counted pin; the map's counts.
- Bars: the client sites' 39 stays and is owed; RC1's third bar's text changes, no number loosens.

## V5-62 — Before slice 2: five rules move to slice 2 with their budget, and DEV-03 counts the design record's way (2026-12-20; card 0003, questions 1 and 5; the owner's answer, option A on each)

Context: card 0003 was refreshed on 2026-12-20 with five questions due before slice 2. Question 1: four snapshot rules (`raft-snapshot.1`, `.4`, `.5`, `.8`) and `journal.9` are counted in slice 1, have no code there, and are first used by slice 2's local snapshots and log trimming. Question 5: how DEV-03's 85 % counts for slice 2's models, which V5-45 item 6 sent to its own card before the next model's result. The owner answered these two; questions 2 to 4 (SC-13's two clauses, TEST-07 across groups, projects per machine) stay open on the card.

Decision:
1. **The five rules move to slice 2, and 5 of slice 1's budget with them** (question 1, A). Slice 1's budget goes from 270 to 265 and slice 2's from 132 to 137. The layers and the whole do not move (838). Slice 1 holds 278 of its cap of 278, and slice 2 142 of its cap of 143.
2. **DEV-03 counts the design record's way for slice 2's models, fixed before each run** (question 5, A). For each model: each guard and update is dropped alone, and it is a rule only if the checker then finds a counterexample (DEV-10 (c)); the mutants of those rules are made by a script from the model's text (DEV-10 (d)); a mutant is set aside only when a mechanical check shows it equivalent, the same reachable states and steps as the model's at the run's bounds, and is listed with its check; a rule the slice's frame never reaches is counted at the slice that makes it live, and listed. A reading with these lists is written before the mutants run. The models before slice 2 keep their record.

REJECTED: question 1, B (build a minimal local snapshot, the trim and group segments before slice 1 closes); question 5, B (the hand list, as the models before) and C (DEV-10 (d)'s letter on the whole model, every line mutated and every mutant counted).

Consequences:
- budget.json: slice 1 265, slice 2 137, accepted by card 0003. The five ledger records move to slice 2, their decision V5-62; slices.json's counts follow (slice 1 278, slice 2 142).
- Slice 2 starts one record under its cap: a rule its page finds it needs from a later slice, or a new one, is a card (spec/HEAL.md 7.3).
- The mutant script, with a self test, is built once before the first slice-2 model's result; each model's page carries its reading before its run. V5-45 item 6 is answered.
- Questions 2 to 4 of card 0003 are recorded when the owner answers them.

## V5-64 — Before slice 2: SC-13's two clauses restated with `fero.drop` written, TEST-07 per group, one project per process (2026-12-20; card 0003, questions 2 to 4; the owner's answer, option A on each)

Context: the rest of card 0003 (V5-62 took questions 1 and 5). Question 2: SC-13's drop clause names the object store's upload, which comes after the first build, and no page states `fero.drop`'s rules; its limit clause names a `too-many-resources` error V5-2 removed. Question 3: TEST-07 reruns a recorded input on the exact state before it, but an input whose reads span several groups needs a cut across them (NOTES G), which comes with forks. Question 4: how many projects one process holds (NOTES D), on which SC-11's project clauses and OPS-14's per-project keys and budgets rest. The owner took the recommended option on each.

Decision:
1. **SC-13's two clauses are restated, and the builder writes `fero.drop`** (question 2, A). For the first build the drop clause reads "dropping a resource frees its groups and journal space within `settle.ms`; a re-created name never shows old rows, and old cursors are refused `bad-cursor`"; the store's bytes come with the tier. The limit clause follows V5-2: there is no resource limit, and SC-09's 80 % disk warning stands. `fero.drop`'s rules, about three records, are written by the builder in slice 4, where the API surface is built, using refusal codes that exist; a new name goes back to the owner. Slice 4's budget goes from 141 to 144; a layer those records would pass rises by that many, at most 3, when they are written.
2. **TEST-07 is restated for the first build** (question 3, A): a recorded input reruns on the state of each group it touched, at its position in each. The exact moment across groups comes with NOTES G and forks, beside P-18 and TEST-06 (V5-26).
3. **One project per process in the first build** (question 4, A; NOTES D). SC-11's three project clauses (1,000 sleeping projects in one process, no traffic per project, one project at its quota raising another's p99 by at most 10 %) and OPS-14's keys at rest and disk and flush budgets per project are restated as after the first build, decided with the hosted platform. OPS-14's refusal of another project's peer and dir stays (`links.2`, `dir-lease.19`). The code keeps the journal and the recorder as objects, so pooling stays open.

REJECTED: question 2, B (the whole drop clause after the first build, beside OPS-13's erase); question 3, B (bring NOTES G forward to slice 6); question 4, B (many projects in one process from slice 2).

Consequences:
- budget.json: slice 4 144. The whole does not move (838).
- slices.json's bar texts for SC-11, SC-13 (slice 2), TEST-07 (slice 6) and OPS-14 (slice 7) are restated; NOTES D is answered and NOTES 19 points here.
- `fero.drop`'s rules are owed by slice 4's page, with their records then.
- Slice 2 builds healing for one project a process (spec/HEAL.md 1.3, card 0003's option A, as drafted).

## V5-65 — The debugger in two halves, the hosted version as slice 9, the agent platform as slice 10, and a light top-down track (2026-12-20; card 0021; the owner's answer, option A on each question)

Context: three things the owner expects of v5 had no slice. OPS-04, the debugger, is a MUST that `slices.json` did not name, so it was not placed; its parts were (the recorder, replay, the viewer and the dashboard are built in slice 1; slice 7 shows trace ids "in the debugger"). The hosted version, "fero deploy", has its own page outside this repo, and DESIGN-V5 6.1 maps its fourteen needs onto v5; the slices place only engine parts (SC-11 in part, DEP-01, OPS-08, OPS-14), and the tier, restore and forks are after the first build (V5-26). The agent platform's needs were checked against the layers in NOTES 40, and its groundwork placed in slices 2, 4, 6 and 7; its headline waits for forks. Card 0021 asked where each goes, and whether a light top-down track should run beside the slices.

Decision:
1. **The debugger is met in two halves** (question 1, A). Slice 4: a tool that opens a run's folders, simulated or real, lists every write by its log position, steps through it, and replays any run or any one call, built from the recorder, the replay and the viewer, with no new rule. Slice 7: a read-only attach to a live cluster through the door, with a token and OPS-11(b)'s trace context. Its rules, about 4 to 8, are written at slice 7's page, and slice 7's budget rises then by as many, to at most 30.
2. **The hosted version is slice 9, after slice 8** (question 2, A): the object-store tier, restore, forks, sleep and wake, log replicas, and `fero deploy` with its roll. The tier's, restore's and forks' 18 records in `later.json` move into it with a budget card at its start; log replicas and sleep and wake are written then. Until then [spec/HOSTED.md](../spec/HOSTED.md) lists DESIGN-V5 6.1's needs with where each is met, and each slice's page checks it at its start; a need a slice makes harder is a card.
3. **The agent platform is slice 10, after slice 9** (question 3, A): `fero change`, agents with roles and budgets, the edge process to outside services, and trying each change in a fork with last week's recorded calls replayed. Its groundwork stays where NOTES 40 placed it. Its rules are written and carded at its start.
4. **A light top-down track runs beside the slices** (question 4, A). One sketch at a time, each time-boxed to about two days: first the debugger over the first example's recordings, then the agent flow (a handler changed, the recorded calls replayed against both, the answers that differ listed, on a copy of a simulated world standing in for a fork), then hosting (a roll of the three servers onto new code, and a quiet project stopped and woken). Sketch code is throwaway and stays out of the product's folders. Each sketch ends in findings written as asks of named slices; an ask that moves a promise, a bar, a byte shape or a budget is a card, the rest go into that slice's page as the builder's. The track stops if two sketches in a row find nothing.

REJECTED: question 1, B (all of the debugger in slice 7) and C (OPS-04 after the first build); question 2, B (no slice, the list only) and C (sleep and wake and the tier in slices 2 and 3); question 3, B (a first cut without forks after slice 6) and C (no slice); question 4, B (working prototypes kept beside every slice) and C (sketches only once slice 4 is built).

Consequences:
- `slices.json`: OPS-04's two halves are pins of slices 4 and 7. No record is added and no budget moves now: slice 7's rises when its rules are written.
- spec/SYSTEM.md names slices 9 and 10 after the first build; spec/HOSTED.md is the host's checklist; NOTES 40 says where the platform now sits.
- Slices 9 and 10 join `slices.json` with their budget cards. The first build is still slices 0 to 8.

## V5-66 — Slice 4's steps that need only slice 1 may run beside slice 2 (2026-12-20; spec/SURFACE.md 7.3 item 1; the owner's answer, the recommended option)

Context: slice 4's page, written early ([spec/SURFACE.md](../spec/SURFACE.md) 1.3), found that about three quarters of its steps read only slice 1's code. The plan's order puts slice 4 after slices 2 and 3, and BUILD 3.7 says a slice does not start until its `data` items are released. The page asked whether the steps that need only slice 1 may run beside slice 2.

Decision:
1. **Once the laptop's reading is green** (PERF-08 and PERF-09's per-process half, BUILD 3.4), slice 4's steps that need only slice 1 (spec/SURFACE.md 1.3 and 6) may be built beside slice 2. A step that needs slice 2 or slice 3 still waits for it.
2. **Before `data` 5's pre-release**, a step that needs none of its items may start. A step that needs one (A7 and A13, and the diff entry's half of AV) still waits for it. BUILD 3.7's wait is set aside for the other steps only.
3. The steps that touch the kernel least go first, as the page leaned: AD, AV, A1, A5 and A12, then A2.

REJECTED: B, the plan's order kept (slice 4's code after slices 2 and 3).

Consequences:
- Two streams of work touch the kernel at once, slice 2's Node and consensus and slice 4's judge; each lane names its tip before a merge into `v5`, and merges are written by hand.
- Slice 4 still closes at its last step, A17, after slices 2 and 3, with every earlier pin run again. No rule, budget, bar or byte shape moves.
- BUILD 3.4's kill line still holds: a laptop miss of PERF-08 or PERF-09 per process stops both.

## V5-63 — Slice 1's speed, read on the laptop: the kill line's way on, the other misses owed, a picture across steps (2026-12-20; card 0020; the owner's answer, the recommended option on each question)

Context: the laptop's second sitting ([perf/laptop/results/2026-12-20](../perf/laptop/results/2026-12-20/README.md)) judged slice 1's speed bars with its clock right. PERF-08 passes (p99 2.822 ms against 9.471 ms) and no lock and no wait holds, but PERF-09's per-process half reads 269,992 writes a second against 500,000, which BUILD 3.4 made slice 1's kill line: no later slice starts until the owner chooses a way on. Six other bars miss, a picture larger than a link's queue cap is never served, and six small points were owed at slice 1's end. [Card 0020](../spec/cards/0020-laptop-speed.md) asked four questions.

Decision:
1. **PERF-09 first** (question 1, A). Where server 1's time goes under PERF-09 is measured, each thread's share of a core and a profile of the busiest, with the frame written before the run; then one round of cuts at that cause, each kept only by the kept rule (crates/kernel/DESIGN.md 5.6); then PERF-09 is read again on the laptop. If it still misses, the cause, the design change it needs and its cost go to the owner as a card. Slice 2's code and slice 4's slice-1 steps (V5-66) wait until then; their pages go on.
2. **The other misses are owed, in order** (question 2, A): PERF-11, then P4's batch line in the real server (the hop), each a cut round after question 1's look; PK1 and PK2, and PK3 and PK6, owed by the first release with question 1's cuts; E-62 a small cut round now, the version's 16-bit epoch split kept; TEST-01 owed, a cut round on the test world when its time slows the build. Slice 1 closes with each listed as owed.
3. **A picture is built across steps** (question 3, A): Node keeps its place in a group's rows and walks the next part only when the link has room, so a resource of any size can be watched whole and no step holds the kernel thread long. No byte changes.
4. **The six small points** (question 4, the table's answers): RT1 has no bar of its own (PERF-08 is judged with the recorder on; RT1 stays recorded); the version's text split stays 16 bits of epoch and 47 of sequence; the keyed hash's guard stays, its cost read again in question 1's look; CP1's batch half keeps its bar and its scan, each heap call listed with its reason; `batch-checksum.1`'s text stays unless question 1's look finds the checksum on the kernel thread is the cause; an open `connect()` holds its process until `close()`.

REJECTED: question 1, B (slices 2 and 4 start code now with PERF-09 owed) and C (PERF-09's per-process half read as a target with no stop); question 2, B (slice 1 open until each row is met) and C (a bar moved or dropped); question 3, B (a larger cap) and C (left to slice 4's `CREDIT`).

Consequences:
- BUILD 3.4's kill line stands until PERF-09 is read again on the laptop after the cut round. No bar, budget or byte shape moves.
- The open bug on a picture larger than a link's queue cap closes with its build and rows; the client's hold (spec/SHELL.md 2.12) widens to an open `connect()`.

## V5-67 — A kernel thread for each group, built next; the link-thread dial read again (2026-12-21; card 0022; the owner's answer, the recommended option on each question)

Context: V5-63 sent PERF-09's miss (BUILD 3.4's kill line) to a look at where one server's time goes, with the cause and the change it needs to come to the owner if no cut round could reach the bar. The look found one kernel thread doing all of a process's groups' work, and that the most every cut could take leaves it 43.5 % lighter where 46 % is needed (spec/SHELL.md 5.5, "PERF-09's look: what it found", and 7.3 item 20). The laptop's third sitting ([perf/laptop/results/2026-12-21](../perf/laptop/results/2026-12-21/README.md)) confirmed it: server 1's kernel thread had work 90 to 99 % of the window and waited for a processor under 1 %, at 3.6 to 3.9 µs a write, the cloud box's split; PERF-09 read 243,859 plain and 266,496 metered against 500,000. The same sitting read the link-thread dial: one thread read above two on every valid run, but two void PERF-11 runs kept the code's two by the page's rule.

Decision:
1. **A kernel thread for each group, built next** (question 1, A). Each group of a process gets its own kernel thread, with its own Node over its groups and its own tape; the link threads hand each ask and each member's Raft message to its group's thread, and the journal thread takes rows from each. What spans groups today gets a home or a hand-off, written on the shell's page before its code. It is built as a step of its own before slice 2's code and slice 4's slice-1 steps, then PERF-09 is read again on the laptop.
2. **The link-thread dial is read again** (question 2, A), at the laptop's next sitting: the two void PERF-11 runs are looked into first, then the dial runs again under the same rule. If one thread passes, it becomes the default.

REJECTED: question 1, B (the same change built beside slice 2's code) and C (one thread kept with the smaller cuts, about 490,000 at best, and PERF-09's bar lowered or read for a machine with more processes); question 2, B (two kept with the gain unread).

Consequences:
- BUILD 3.4's kill line stands until PERF-09 is read again on the laptop after the change. Slice 2's code and slice 4's slice-1 steps wait; their pages and models go on. No bar, budget or byte shape moves.
- The change is about the size of the step that put Raft into the kernel *(a guess)*: `io`, the kernel's Node, `sim`'s full-stack world and the recorder's pages move. The world's server becomes several Nodes, so seed lines and golden files may move, each move said in its commit.
- The healing page's cross-group parts (spec/HEAL.md 7.1, item 7) are looked at again against the new shape before slice 2's code.

## V5-68 — Slice 2's code and slice 4's first code steps start before PERF-09 is read again (2026-12-21; the owner's answer on a decision card)

Context: V5-63 and V5-66 kept slice 2's code and slice 4's slice-1 steps waiting on PERF-09's reading on the laptop (BUILD 3.4's kill line). V5-67 put a kernel thread for each group first, as a step of its own, with PERF-09 read again after it. That step (HT, spec/SHELL.md 2.15) is being built, and the laptop's reading follows its end.

Decision: slice 2's code and slice 4's slice-1 code steps start now, beside step HT, accepting the rework if the reading after HT misses again or the server's shape moves again. A part that depends on step HT (the kernel threads in `io`, Node's pieces that span groups, the tapes, the line's hub) waits for the HT sub-step that builds it, and each lane keeps clear of the files HT owns until then.

REJECTED: waiting for PERF-09's laptop reading after HT before either slice's code starts.

Consequences:
- BUILD 3.4's kill line no longer holds slice 2's or slice 4's code. PERF-09's laptop reading after HT is still owed and still judges slice 1; a miss there goes to the owner again.
- Three streams of code touch the kernel at once (step HT, slice 2, slice 4). Each lane names its tip before a merge into `v5`, and merges are written by hand. No rule, budget, bar or byte shape moves.

## V5-69 — A method called on a row or a partition acts as if it ran alone there (2026-12-22; card 0023; the owner's answer on a decision card, the recommended option)

Context: V5-43 item 3 made every method an awaited handler whose writes each land on their own; an author keeps a rule with ops, guards, `set(fn)` and a batch. A review of the core (2026-12-21) named a form card 0007 had not weighed: a handler written with `await`, its reads checked at the end, run again on a clash. The owner asked for both forms to be tried. Both were built as a throwaway on the real core and measured by a page fixed before any code ([spec/SKETCHES.md](../spec/SKETCHES.md) 2). Right code broke no rule in either: 150 timed runs, 100 leader kills, 80 methods written by coding agents. The new form met three of the page's four bars; the fourth asked that the planned form's authors break at least 1 method in 10, and they broke none, so the bars named no winner. The forms part where a writer does not know of the row a rule rests on: in 1,600 tries aimed at that gap the planned form let 628 overlaps in and the new one none.

Decision:
1. **A method called on a row or a partition is a step.** It reads the rows at the log end, its writes are kept back until it returns, and they land with its answer as one entry only if nothing it read has changed. If something has, it runs again; after 8 tries it is refused `conflict`. It reads and writes only what it was called on, and waits for nothing outside.
2. **A method called on the root stays as V5-43 item 3 has it**: an awaited handler, each write on its own, free to wait and to reach any row.
3. **Outside work goes through an outbox**: the step writes what is to be done in its row, a deriver makes a row of an outbox resource from it, and a worker calls out with that row's key and brings the result back by a method call. It is done exactly once only if the outside service checks the key.
4. **Nine rules**, `method-steps.1` to `.9`, in slice 4; `methods.10`, `writer-judging.9` and `fold-all.6` are reworded to name the step. The budget rises: L2 from 115 to 120, L4 from 107 to 110, slice 4 from 144 to 153, the whole from 838 to 846.

REJECTED: the plan kept for every method (V5-43 item 3 unchanged). It costs no rule and no code, and it is as safe in right code; but its rule over many rows holds only among writers that know the shared row.

Consequences:
- Changes V5-43 item 3 in part. Slice 1's form of a method stands until slice 4's step A9 builds the step ([spec/SURFACE.md](../spec/SURFACE.md) 2.17); an app written before then may see a method on a row run more than once after it.
- The step goes into the lockstep model, with its planted mistakes, before its code (SURFACE 5.2). The hold of a partition is the app rules' hold, widened.
- A hand-in gains a form taken whole or not at all, with its list of checks; a batch to one partition uses it with an empty list. Its bytes are drawn in SHAPES at steps A2 and A9. No byte slice 1 fixed moves.
- Slice 4 grows by about 2,500 lines *(a guess)*. No bar moves.

## V5-70 — The `equals` guard costs at most 5 times a strict read of the same value (2026-12-22; the owner's answer on a decision card, the tighter option)

Context: the `equals` guard (`field-guards.1`, slice 4) compares a field's log-end value deeply with `wire::value::equals`. Its bar was open since step B3's review (crates/kernel/DESIGN.md 7.2): `wire`'s loose test held it under 50 times the strict read on flat objects, the bench read 1.9 to 5.6 times on objects of 17 to 10,000 keys out of order *(measured, provisional)*, and a deep row with its keys out of step at every level was bounded by nothing. No rule of the design derives a bar, so it was the owner's (V5-40). A2 left the guard out of the judge until it was set (spec/SURFACE.md 5.6, hold 1; 7.3 item 9). The card offered 10 times (recommended), 5 times, or no bar.

Decision:
1. **The bar is 5.** `equals` on two values takes at most 5 times the strict read of one of them: on flat objects of 17 to 10,000 keys in reverse order, and on a row nested deep with its keys out of step at every level, up to the 60 levels a value may have. The reading is the median of the rounds' ratios, the two timed in turn, as the bench reads it today. Provisional on the cloud box (V5-41); judged on the quiet machine.
2. **Speed work comes first.** The widest flat row and the deep rows miss 5 today, so the guard's step makes `equals` faster before the guard runs in the judge, and a test pins the walks a deep row costs.
3. **Speed is part of every step.** Each later step of slice 4 times or counts what it builds against its base, looks for speed in it, and records the before and after readings, as part of the step and not after it. No bar moves by this item.

REJECTED: 10 times, which today's readings meet and which would have let the guard run at once; and no bar, which would report a slow case and never stop a build. The owner chose the tighter bar and asked for the speed work.

Consequences:
- Closes the kernel page's open point on what `equals` costs (crates/kernel/DESIGN.md 7.2) and spec/SURFACE.md 7.3 item 9. The guard is built at slice 4's step A2, its last part, with the bar written into its frame before its first timed run.
- `wire`'s loose test (under 50 times) stays as a test that runs on every box; the bar of 5 is a timed reading, read where the bench reads `equals` today.
- No rule, budget or byte moves.

## V5-71 — Groups share a fixed number of kernel threads (2026-12-22; the owner's answer on a decision card, after a measured comparison)

Context: V5-67 gave each group its own kernel thread, built as step HT (spec/SHELL.md 2.15) through HT4. A review of the core named a second shape: a fixed number of kernel threads, T, which a process's groups share, each group pinned to one for the life. The owner asked for both to be built and compared. The second was built beside the first on the same code ([spec/SHARED.md](https://github.com/pemrouz/fero/blob/06104b4d/spec/SHARED.md)), and the two were read side by side on the cloud box by rows and a rule fixed before the first run ([perf/threads/FRAME.md](../perf/threads/FRAME.md), [RESULTS.md](../perf/threads/RESULTS.md); provisional, V5-41). The rule gave no winner: of the rows read, shared won 5 and a thread a group 4, where a lead of 2 was asked. A thread a group could not open SC-10's 2,000 groups in a process in 120 s on any try, since each idle thread's tick costs about 0.33 % of a processor; shared threads read 30 % more writes at 16 busy resources, with a worst p99 of 15 ms against 277 ms. Shared threads lose where one resource is heavy: a light resource's p99 went from 4.5 to 45 ms beside a restore of a million rows, and a thread held still for 2 s stopped 8 resources of 16, against 1.

Decision:
1. **Shared kernel threads are the server's shape.** A server runs T kernel threads that hold groups, T the processors the process may use (at least 2, a dial may set another), and a front thread; a group is pinned to a thread for the life, and a resource's two groups are never on one thread (SHARED.md 2). Everything else of V5-67's design stands: the front thread, the routing table, the hub, the hand-offs (tape kind 23), a tape a thread, the journal thread's chain numbers.
2. **A thread a group and one thread stay as settings** of the same binary (`FERO_BARE_THREADS=group|one`), for tests, readings and the world's kept lines.
3. V5-67's second answer, the link-thread dial read again at the laptop's next sitting, stands.

REJECTED: a thread a group as the default (V5-67 item 1 as built). It keeps one heavy resource from slowing its neighbours, but it needs quiet groups to park before a process can hold many groups, and it falls behind with many busy resources.

Consequences:
- Replaces V5-67 item 1's shape; step HT's remaining sub-steps (the live server and the addon, the recorder's tools, the end) run on shared threads by default. PERF-09 is read again on the laptop after them, as V5-67 asked.
- HEAL 7.3 item 17 (many groups in one process) closes with this. Shared threads' open points are written in SHARED.md 8 (a light resource beside a heavy restore; one held thread stopping a whole server, which slice 2's watchdog closes) and in RESULTS.md: slots that move, snapshot and repair pieces taking turns, whether a group may ever move between threads, and many projects in one process.
- No rule, budget, bar or byte shape moves. `bare` runs shared threads when nothing is said; the test world keeps `group` until its kept lines are made again in a step of its own.

## V5-72 — A take hands up one notice a row (2026-12-23; the owner's answer to spec/SURFACE.md 7.3 item 28, the recommended way)

Context: a take hands up one notice for each record applied (SHAPES 10.3 kind 7, 10.6), and while something listens each notice carries the whole row as its record left it. A merge of n keys on a row of n keys so hands up n copies of the row: one merge of 8,192 keys makes a take of 1,744,551,813 bytes on every copy that listens, from a log entry of 401,275 bytes *(counted: spec/SURFACE.md 5.14's readings)*, and past about 12,850 keys of that shape the take passes 4 GiB and the kernel thread panics on every copy that listens (7.2 item 30). `data`'s backed source keeps, for each row of a take, only the row before from its first notice, the bytes of its last and its flags, and reads no notice's version, so the notices inside a take reach no listener. Item 28 offered (a) a notice a record, as built; (b) one notice a row a take, for every row; (c) one notice a run, inside one entry only.

Decision:
1. **One notice a row a take.** A take hands up one notice for each row its records reached since the last take, in every case and not only a merge's run: the row's version after the last of those records, the flags the row's records leave together, and, while something listens, the row as the take leaves it, beside what `row-store.4` asks of a row's first notice in the window. Every listener of `data` sees the rows and versions it sees today.
2. **`data`'s contract follows.** "One notice per record applied" becomes one notice per row per take, in `data`'s backing interface and its reference backing, and `data`'s checks run a take told that way.
3. **The apply folds a run in one pass while something listens too** (5.14 pick 4's second way), since no notice inside the run is kept.

REJECTED: (a), which keeps the take's square in a merge's keys and the crash past 4 GiB; (c), which bounds a merge's take but keeps two forms of notice, one a record outside a run.

Consequences:
- Closes spec/SURFACE.md 7.3 item 28. One merge's listened take is bounded by its row's bytes, which ends 7.2 item 30's merge case; a take of many big rows stays bounded by nothing until `row-store.8` (slice 2) or a wider item, and item 30 stays open for it.
- What a take holds moves: SHAPES 10.3 kind 7's count and 10.6, the take's bytes on the tape and in the debugger's line view, the simulator's tables that pin each notice (`take` and `listen`), `world/items.ts`'s reading of kind 7, and the evidence text of `row-store.8`'s ledger record. No rule, budget or bar moves.
- Built as a step of its own, its frame written on spec/SURFACE.md before its code, its speed read before and after (V5-70 item 3).

## V5-73 — What ships is built with link-time optimisation (2026-12-23; the owner's answer to spec/SURFACE.md 7.3 item 27, the recommended way)

Context: V5-70's line holds a plain write within 5 instructions of its base. Slice 4's ttl step missed it: against the base, `Group::step` reads 171.33 more instructions an ask as built, 23.82 with one codegen unit and 7.51 with link-time optimisation, and a record at one writer 46.03 more, 4.10 more and 9.93 fewer *(counted: spec/SURFACE.md 5.13)*. Most of the as-built gap is how the compiler lays out code the step did not change. Item 27 offered: accept the counts as built; keep cutting by hand; or build with link-time optimisation, which makes builds slower.

Decision:
1. **What ships is built with fat link-time optimisation**: the addon a package carries. The speed bench (`perf/kernel-vs-best`) reads PK1 and PK2 that way already, beside the build as it was (crates/kernel/DESIGN.md 5.6), and a step's counts against V5-70's line are read that way.
2. **The ttl step stands at the counts on that build**: 7.51 more an ask on `Group::step`, past the line of 5, and 9.93 fewer a record.
3. **The line of 5 stays** for every later step, read on that build.

REJECTED: accepting the step at its as-built counts, 171.33 more an ask; more cuts by hand, which the review's five tries showed give little while the layout keeps moving.

Consequences:
- Closes spec/SURFACE.md 7.3 item 27. Built as a cargo profile of its own, `ship`, the release profile with link-time optimisation; tests and tools keep the release profile as it was (the builder's call: with it, the workspace's test build after a change to the kernel takes 821 s in place of 222 s on the cloud box, and nothing a test checks moves with it; the addon takes 47 s in place of 20 s) *(measured, provisional)*.
- Gate 9 reads both ways as before. The cloud box's numbers stay provisional (V5-41).

## V5-74 — Two checks of old study code go (2026-12-23; the owner's answer on a decision card)

Context: two of the gates run on every change tested code that no part of fero uses. Gate 5 was probe P2's world, a toy of slice 0 that showed one binary can run the same native and as WASM. Gate 6 held the trace hashes of the leader-path study's own write path, a model made before the kernel was coded, which the kernel has since replaced in the same world. Every change to the simulator had to keep both working.

Decision:
1. **Both stand-ins leave the tree**, with their gates: probe P2's world and scripts, and the simulator's ModelPath with the three stream options only it built. Git keeps them (`git show 06104b4d:crates/sim/src/lead_path.rs`, `git show c7b5efa2:probes/p2/run.sh`). Their pages keep the verdicts.
2. **What they checked stays checked on the kernel**: `compare.sh` and `full-compare.sh` hold the native and the WASM builds of the kernel's worlds to the same lines, and gate 6 now asks that the leader-path world's lines, with the kernel in it, do not move on a commit that touches the simulator alone.

REJECTED: keeping either.

Consequences:
- Five of the leader-path page's planted mistakes can no longer run, since the kernel has no switch for them (crates/kernel/DESIGN.md 4.4). The free list's script and its two minima come back with slice 3's `row-store.7`.
- No rule, budget, bar or byte shape moves.

## V5-75 — Eight points of healing, settled (2026-12-23; the owner's answers to spec/HEAL.md 7.3 items 2, 9, 13, 14, 21, 22 and 23, each the page's lean)

Context: slice 2's kernel halves left eight points open for the owner, each written out with a lean in spec/HEAL.md 7.3, each before the step that needs it. Five were asked together and three after, once a model of the recover command with terms (models/heal-recover-terms) and the stop model's second reading had run.

Decision:
1. **Which log a recovery restarts from** (item 2): the known order. Of the answering copies' logs that hold every entry any of them knows is committed, the one whose last entry has the highest term, and of those the longest (HEAL 2.15, "Which log"). The listing says plainly that any write acknowledged past the highest commit an answering copy knows may be lost: on a group of five that lost three, no order keeps or names every acknowledged write. `recover.1` and `.3` say so. The command's surface stays open (item 2).
2. **No standbys for a resource of one group** in slice 2 (item 9): a `standbys` setting above 0 there is refused, and healing removes a learner the placement leaves out at any number of groups. The refusal's name stays among item 9's names.
3. **A small or sleeping project's `election.ms` is never below 200 ms** (item 9): near 100 ms a ping's jitter wakes quiet groups for nothing, and up to about 200 ms one lost ping does (HEAL 2.9).
4. **PERF-12's 1 % counts the whole idle process** (item 13), ticks and timers included, since that is what a host pays.
5. **`clean-stop.2`'s words** (item 14): a leaver goes once the voters left that answer the leader, a majority of the new config, have it and hold every entry the leaver holds. The model checked this reading; as first written a leave could lose a write or wait for ever. `Dials::by_answer`, the seam that held both readings, goes.
6. **A stuck kernel thread** (item 21): gone still reads the pings alone. The front judges each kernel thread as it judges the main thread, names a stuck one in health, and its groups go to other servers (HEAL 2.8).
7. **A term row's term is written twice** (item 22), so one bad row at the journal's end cannot take it, and boot starts Raft at or above the lost term (HEAL 7.2 item 14). Users see nothing of it.
8. **A founding's seed is kept on disk** (item 23) beside the candidate until every opening is held, and a later life reads it from there, not from its own open (HEAL 2.3).

REJECTED: for 1, the longest log (V5-26's words), which can lose an acknowledged write on four voters, and Raft's own order, which can on five; for 2, standbys built for one group now; for 3, any floor below 200 ms; for 4, the groups' own work alone; for 5, the words as first written; for 6, reading Raft's own signs beside the pings, which changes what `healing-self.15`'s "gone to the leader" means; for 7, an unsure copy that refuses its old term, which stops a group whose majority needs that copy and still loses when the lost term is two or more above; for 8, an open that must hand the same seed again, which users would see as an open error.

Consequences:
- Closes HEAL 7.3 items 13, 14, 21, 22 and 23, and the parts of items 2 and 9 above. The ledger texts of `recover.1`, `recover.3` and `clean-stop.2` change; no budget, bar or byte shape moves. Item 8's file is new in SHAPES 6, drawn before `io`'s founding.
- Code: the kernel drops `by_answer` (5) and the one-group exception in healing's learners (2), and a founding of one group refuses `standbys` above 0 (2). The floor of 200 ms (3) holds where `small-project-timers.1` is built; the stuck thread's judge (6), the term written twice (7) and the kept seed (8) are built with Node and `io` after HT.

## V5-76 — Errors name what is not built, and a rule record holds no empty fields (2026-12-23; the owner's answer on a decision card)

Context: sixteen error texts told a developer which stage of our build would bring a thing, such as "slice 1a takes no data seed". And each of the ledger's 912 records carried three fields, `sites`, `tests` and `proof`, kept for a nightly run that was never built: all of them were empty, so the map said "proven: 0 of 875" while the tests that switch a rule off go red for more than a hundred rules.

Decision:
1. **An error says what fero does not do yet, never which stage brings it.** Names and codes stay as they were; only the sentences change. `tools/tidy.mjs` fails on a string of shipped code that names a stage.
2. **`sites`, `tests` and `proof` leave the ledger**, with the tool that could fill `sites` (V5-61, question 2 of card 0019, allowed that field; it was never filled). Where a rule sits is read from its markers (`node tools/rule-scan.mjs --list`), and what turns red without it from the runs that switch rules off (spec/README.md, "One record"). V5-32's test for a rule held by a switch stays.

REJECTED: filling the fields from the bites and the sweep, which would move hundreds of records at every edit of the code for what a command prints; keeping them empty.

Consequences:
- No rule's text, budget, bar or byte shape moves.

## V5-77 — A full disk: calls, sessions, a full leader and the wait (2026-12-23; the owner's answers to spec/HEAL.md 2.11's open points, each the page's lean)

Context: the full disk's kernel half (HEAL 2.11) refuses a data write `disk-full` while a thread's free space is short, and left four points open, each one users see: the calls a methods-only resource needs to free space, the session renews every client sends, a full leader whose followers have room, and how long a client waits before it tries again.

Decision:
1. **Calls run while the disk is short, up to a cap.** A call's take is taken while data is refused, since a resource written only through methods needs calls to remove rows and free space; their takes are held to a small room kept for them, and once it is spent a new call is refused `disk-full`. A call taken before runs on and ends. The room's size is the builder's (HEAL 2.11 picks 1 MiB a thread's share).
2. **Session renews and new sessions go through while the disk is short**, from the same small room, so clients keep their sessions while data is refused. Below the reserve plus the snapshot room every data write is refused, renews too, as `journal.15` says.
3. **A full leader hands its groups to a copy with room**, by the watchdog's hand-away (HEAL 2.8), so writes go on where there is space; with no such copy it leads on and refuses its data writes.
4. **A client waits 1 s before it tries again after `disk-full`**: the answer's retry-after is 1,000 ms, where the wait after a not-now answer is otherwise 50 ms, about 20 tries a second a writer.

REJECTED: for 1, refusing calls at once, which leaves a methods-only resource no way to free space by itself, and calls with no cap, which fill the disk as data does; for 2, renews refused while short, so every session ends `session.ms` after the disk fills; for 3, a full leader that leads on while its followers have room; for 4, the 50 ms every other not-now answer waits.

Consequences:
- Closes the open points of HEAL 2.11. No ledger text, budget, bar or byte shape moves: `journal.15` still refuses every data write below the reserve plus the snapshot room, and the small room lies above that line.
- Code: the kernel's `Space` gains a second line, so a thread is short (data refused) above the threshold and low (calls' takes and `#sessions`' writes refused too) below it; each group holds its level in one byte; a call's take is refused once low; `Heal::short` hands a short leader's groups away; and Node writes `disk-full` with a retry-after of 1,000 ms. The rest of Node's and `io`'s half (HEAL 2.11) comes when Node calls `full.rs`.

## V5-78 — The leader-path world goes (2026-12-24; the owner's answer on a decision card)

Context: three simulated worlds tested one group of the kernel: the event tables with the seeded runs beside a plain model, the leader-path world, and the full-stack world. The leader-path world was a study's, from before the kernel (V5-44); the kernel later took the place of the study's own path. What it checked had since been built again below it, on the kernel's own door, and above it, on whole servers. To see what it alone still held, 100 one-line mistakes were put into the kernel one at a time, by a rule fixed before the run. The event tables and the runs beside the plain model caught 73, the kernel's own tests 18 more, and 9 change nothing a caller can see. None was caught by the leader-path world alone.

Decision: **the leader-path world leaves the tree**, with its runner's modes, its record's script and the gate `lead-sweep`. V5-44, -45, -47, -51 and -52 stand: they rest on records in git, not on the world.

REJECTED: keeping a small part of it, since no mistake needed any; keeping all of it, which every change to the kernel's door paid for twice.

Consequences:
- The runs beside the plain model take its place (`crates/sim/src/beside.rs`; the kernel's DESIGN 5.3). They draw what it drew of one group, and restarts, odd paths, many asks at once and a judgement before an append besides. A rule whose marker is added or moved must turn both them and the event tables red, but for the exceptions gate 10 names.
- The native and the WASM build are compared on those runs (`crates/wasm/compare.sh`), and gate 6 reads their lines.
- V5-52's point is held by the full-stack world, whose monitor `call-ends` wants each call's own value: a call told `skipped` has none.
- What the study still owed goes to the plain model (models/leader-path, "Still owed").
- No rule, budget, bar or byte shape moves.

## V5-79 — PERF-09 on shared kernel threads: one cut round at the split first (2026-12-24; the owner's answer to card 0024)

Context: V5-68 sent PERF-09's laptop reading after the kernel threads back to the owner if it missed. The laptop's fourth sitting ([perf/laptop/results/2026-12-23](../perf/laptop/results/2026-12-23/README.md)) read 313,302 writes a second on shared kernel threads, against 500,000 and against 267,001 for the build before them. The work did not split as spec/SHELL.md 2.15 planned: the leader's two group threads together did 1.47 times one thread's work a write, where the plan allowed 1.3, and the busiest 74 % of it, where the plan allowed 60 %. Each took frame parts of about 13 asks where one thread takes whole frames of about 64, and member frames took twice their share. The group threads had work for 83 to 90 % of the window, and the journal's writes and flushes 81 to 87 %. [Card 0024](../spec/cards/0024-shared-speed.md) asked what next.

Decision: **one cut round at the work shared kernel threads add** (A). It aims at the plan's own bounds, the busiest thread at most 60 % of one thread's work a write and the sum at most 1.3 times. The journal is looked at beside it: why its flushes slowed, and its share of the window. Each cut is kept only by the kept rule (spec/SHELL.md 5.5). Then PERF-09 is read again on the laptop. If it still misses, the cause and the change it needs go to the owner.

REJECTED: B, accepting the miss for slice 1 and going on to PERF-11's and P4's rounds, which leaves the split's extra work until a round happens to cut it.

Consequences:
- Slice 1 stays open on PERF-09. No later slice's code waits on it (V5-68).
- The round's frame is written on spec/SHELL.md 5.5 before its first run. PERF-11's and P4's rounds come after it.
- No bar, budget or byte shape moves.

## V5-80 — The test world's machines: their speed miss is accepted (2026-12-24; the owner's answer, after the run)

Context: spec/HEAL.md 5.1 fixed G1's speed bar before its run: the seeds a second of `base` seeds 1 to 300 under each thread setting, three runs before G1's code and three after, the median after at most 2 % below the median before. G1 makes the test world's machines start late, die for good and come back wiped. Under `--threads one` the median after read 4.6 % below the median before. The method's own spread between rounds on the cloud box is about 3.5 %, and callgrind counts 0.66 % more instructions after than before.

Decision: **the miss is accepted**, after the run, with both readings written down: 4.6 % by time, 0.66 % by instruction count. The bar stays as 5.1 wrote it. Later readings of the test world's speed count instructions too, the steadier of the two on a shared box; each such reading's bar is fixed before its run.

REJECTED: holding G1 until the time reading passed, when its spread between rounds is near the bar itself.

Consequences:
- G1 stands as built; nothing in it changes.
- No other bar, budget or byte shape moves.

## V5-81 — `touch()` with no ttl: a record that sets an end keeps its length (2026-12-24; the owner's answer to card 0025)

Context: API.md has `touch()` keep a row's value and reset its ttl. A record holds a row's end as a time (SHAPES 5.2 field 12), not the length it came from, so no copy knows the length, and `touch()` with no ttl was refused `bad-arg` (spec/SURFACE.md 5.13 pick 7, 7.3 item 26). Card 0025 weighed three ways.

Decision: **a record that sets an end also carries the length it came from** (A): a new field after field 12, only when field 12 is there. The leader keeps each row's length beside its end. `touch()` with no ttl resets the end to writer time now plus that length. On a row with no end it stays `bad-arg`, until the rows rule gives one.

REJECTED: B, the rows rule's ttl, which would touch a row given its own ttl to the rule's; C, taking the no-ttl form out of API.md.

Consequences:
- A byte shape moves: SHAPES 5.2 gains the field, the format's version rises and the golden byte files are made again. About 4 bytes more on each record with a ttl and about 16 bytes of memory for each row with an end; rows with no ttl pay nothing.
- It is built after rows tied to a session (spec/SURFACE.md section 6, A3), framed on SURFACE first. When the byte change lands is agreed with whoever merges v5.
- No rule, budget or bar moves.

## V5-82 — The held seal is kept, though P4's plain case reads worse (2026-12-24; the owner's answer to card 0026, after the run)

Context: V5-79 asked for one cut round at the work shared kernel threads add, each cut kept only by the dials' rule against the commit before it (spec/SHELL.md 5.5). The round's one cut holds a step's seal while the next input is in hand, at most `hold` (16) steps in a row (2.2). The laptop's fifth sitting ([perf/laptop/results/2026-12-24](../perf/laptop/results/2026-12-24/README.md)) read PERF-09 at 409,354 writes a second against 319,589, every run of the cut beating every run of the base. PERF-08 and PERF-11 did not move. P4's plain case read worse at its p99, 0.9595 ms against the base's worst 0.8225, so the rule did not keep the cut. Card 0026 weighed four ways.

Decision: **keep the cut, with `hold` at 16, and go on to the owed rounds** (A): PERF-11's, then P4's batch line, which takes up the plain case's miss. This is a looser reading than the rule fixed before the run, chosen by the owner after it.

REJECTED: B, a round at the journal before the owed rounds; C, dropping the cut; D, one more sitting to try smaller holds.

Consequences:
- PERF-09 still misses, at 82 % of its bar. The journal is the leader's nearest limit now: its writes and flushes take 92 to 94 % of the window. It waits for a round of its own after the owed rounds.
- P4's plain case starts its round from 0.96 ms, not 0.74.
- No bar, budget or byte shape moves.

## V5-83 — The directory's port, its projects and a cap on each link (2026-12-24; the owner's answers to spec/HEAL.md 7.3 items 7, 19 and 20, each the page's lean)

Context: the soft directory (HEAL 2.13) runs on one server a machine and tells the processes on that machine where each project's servers are. Three points were the owner's before its host is built. `links.1` said a process listens on one port, but the directory is found at a fixed `rendezvous` address. `links.2` refuses a peer of another project, and a directory serves every project on its machine. And the directory took any number of entries from a link, of any size, from any process on the machine.

Decision:
1. **The hosting server listens on the `rendezvous` address beside its member port.** `links.1`'s text allows that second address while the process hosts the directory. It is what v4 did, and users see nothing new.
2. **Directory links name no project and are not refused `wrong-project`.** `links.2` is a rule of member and client links.
3. **One link holds at most 4,096 entries**, each name and address within SHAPES's own text bounds, and an announcement past that is refused. The cap is held in `soft-directory.4`'s words, beside the rule that an entry lives only while its link does, so it adds no record: a record of its own would put layer L1 past its budget even with headroom.

REJECTED: the directory as a small process of its own, which adds a process users see; the directory on each server's member port, which changes the API's `rendezvous` setting; a `rendezvous` address a project, which changes how a resource is found; no cap, which lets one runaway process grow the host's memory without bound.

Consequences:
- `links.1`'s and `soft-directory.4`'s texts in spec/ledger.json say so; no record is added, and slice 2's last free place in its budget stays free.
- G7's host is built on these three; HEAL 7.3 loses items 7, 19 and 20.
- No bar or byte shape moves.

## V5-84 — An open that comes too early waits (2026-12-25; the owner's answer to spec/HEAL.md 7.3 item 11, the page's lean)

Context: a server's links are up before its app has opened its resources, and a resource check that names one it has not opened yet is answered `wrong-cluster`, which ends a slice-1 client's open for good (client/DESIGN.md 2.2). Through the directory this is not met, since a server announces only the resources it holds (`soft-directory.1`). Through `hosts` it is: a client started beside its servers can lose its open, and so can one that meets a server in a roll.

Decision:
1. **A server whose dir holds an id for the name, but whose app has not opened it yet, answers `retry`** (142), which a client acts on by itself. `wrong-cluster` stays for a name its dir does not hold.
2. **A client treats a `wrong-cluster` from a `hosts` address as `soft-directory.8` treats any other**: it drops that address and tries the next.

REJECTED: a server that takes no client link until its app's first opens are done, which makes every client wait for the app's start, though a server cannot know every name its app will open; slice 1's answer, `wrong-cluster` at once, which makes a client start only after its servers have opened, and lets a roll end an open.

Consequences:
- An open waits while a server that holds the name has not opened it yet. The costs: through the directory a name typed wrong waits for ever, and through `hosts` a name no dir holds yet, a new resource's first open among them, is still refused.
- It is built with the client's finding (HEAL 2.13, G7), and SHELL 7.2's item on it closes then. HEAL 7.3 loses item 11.
- No bar or byte shape moves: `retry` and its retry-after field (SHAPES 7.5, `ANSWER` field 6) are there already.

## V5-85 — The take made ahead is kept, though PERF-11 reads lower, and follower delivery gets a design round first (2026-12-25; the owner's answer to card 0027, after the run)

Context: V5-63 owed a round at PERF-11 and one at P4's batch line, each cut kept only by the rule against the commit before it (spec/SHELL.md 5.5). PERF-11's look found its shape the cause of its miss: every link gets a frame for every batch, so its ratio follows the writes a batch. P4's cut, a take made ahead, lets each kernel thread step its gather as it passes the wake on, so the main thread's take waits for no thread. The laptop's sixth sitting ([perf/laptop/results/2026-12-25](../perf/laptop/results/2026-12-25/README.md)) read P4's plain case at 0.3005 ms against 0.8235, every run of the cut beating every run of the base, pooled 0.281 ms within the bar. PERF-08 was not worse and PERF-09 was void. PERF-11 read 614,795 deliveries a core-second against the base's worst 640,022, at batches about 5 % smaller, so the rule did not keep the cut. Card 0027 weighed three ways for each.

Decision:
1. **Keep the take made ahead** (A). This is a looser reading than the rule fixed before the run, chosen by the owner after it.
2. **A design round on delivery comes first** (A): what a frame could carry, what each delivery costs, and what each part could gain, written before any code. What users would see, such as a wait before a delivery, comes back to the owner. The journal's round, PERF-09's next limit, comes after.

REJECTED: for 1, dropping the cut, and a version that keeps batches as large with one more sitting; for 2, the journal first with PERF-11 recorded as a miss of slice 1, and a change to how PERF-11 is read.

Consequences:
- P4's plain case meets its bar on shared threads; with calls and the running sum it still misses (0.87 and 1.03 ms).
- PERF-11 starts its design round from about 615,000 a core-second, against 3,000,000.
- No bar, budget or byte shape moves. Hand-off form 25 is the cut's own, drawn under several kernel threads only.

## V5-86 — data's lens: the eleven choices its design left open (2026-12-25; the owner took every pick of data's STATUS, "the lens, decided before the code", item 6)

Context: step AD's second piece makes data's handle the lens of V5-12 and V5-13 (`data-lens.1`, `.2`), with data's half of `data-views.1`. That design was made for fero's client. For data alone, with no network and no log, it left eleven choices open. data's STATUS frames them as L1 to L11, each with its options, their costs and a pick.

Decision: every pick.
1. `get()` gives the value now, not a promise.
2. data's other reads stay on the lens as they are on the handle (`[value]`, `snapshot`, `each`, `rowCount`, `first`, `last`, `mirror`, `dispose`, `rowOf`, `versionOf`, `handleFor`). A lens lists no rows through `in`, `Object.keys`, spread or `for…of`.
3. One spelling a write: `set(v)`, `remove()` and `raf()` at a path; `insert`, `patch`, `ingest` and `promote` on a source's root. `set(k, v)` and `update(v)` go; assignment and `delete` still throw.
4. `connect(fn)` makes its first call at once, as data's sinks do, so no clause changes. V5-13's microtask may come with `data-contract.2`'s one raise.
5. At a path or on a scalar view, `c` holds `first`, `origin`, one `diff` entry read at the path, and `recs()` and `text()` relative to the lens.
6. `connect()` gives `{ value, disconnect }` and is a loop for `for await`. A link ends at `disconnect()`, `{ signal }`, `break` or its scope's end. data has no `ready`, `closed` or `until`.
7. `connect(records)` and `connect(obj, prop)` stay, and `connect(anchor, fn)` goes. The object form stays `sink(obj)` until part 1's open point on it is answered.
8. data gains one call that runs a function in a new scope and gives back its end, and fero runs each handler's call in one. Its name is kept as built until the owner names it.
9. `changes()` and `past()` are not on data's lens: a call throws, saying data keeps no log. `data-lens.2` names them only where a log is.
10. A page binding on a path runs only in a commit that changes the value there (data's rule), not in every commit of its source.
11. A key named `__proto__` passes like any key, as today.

REJECTED: a promise from `get()` (a turn a read, and nothing to wait for in data); `set(k, v)` beside `set(v)` (two spellings, and `set`'s second argument could never take options); assignment as a write (it cannot be typed); a first call a microtask late now (a clause change before `data-contract.2`); `ready`, `closed` and `until` in data (its state is always here); a view that ends with its last link (a new rule for how long a view lives); a log in data (memory a write, which V5-12 pick 8 kept out); refusing `__proto__` (a write that works today would throw).

Consequences:
- data's lens is breaking, inside data 5's one major version (V5-14 pick 6). SCHEDULE_VERSION stays 6.
- `data-lens.2`'s text says `changes` and `past` are there only where a log is.
- render's promise changes for bindings on a path (pick 10). 10,000 such bindings cost about 1,950 times a bare write before.
- fero's client and server files that call data change when fero's pin moves after AD (`sink` becomes `connect`, `get(k)` becomes `at(k)`).

## V5-87 — A follower's wait before a delivery is a setting, off until the laptop reads it (2026-12-27; the owner's answer to card 0028, the card's lean)

Context: delivery's design round ([client DESIGN](../client/DESIGN.md) 2.10, "What a delivery costs") found about 36 % of a follower's time is paid once a frame, and a frame carries one batch, since a follower applies about one batch a step. Only a wait lets a frame carry more: about 1 + 0.31 T batches a frame at a wait of T ms, by the cloud box's numbers. A wait is something users see, so card 0028 asked.

Decision: **A.** The wait is built as a setting, off by default. The laptop reads PERF-11 and the time to a delivery at 0, 2 and 5 ms, and the default is chosen on those numbers.

REJECTED: B, a wait of 2 ms on by default; C, no wait.

Consequences:
- A user sees no change until the default is chosen.
- PERF-11's reading on the laptop includes the setting's three values once it is built; the two cuts no user sees are judged without it.

## V5-88 — Rows in two levels: made with `rows: 'grouped'`, two levels and no more, and data's choices for them (2026-12-27; the owner took every pick of data's STATUS, "sources in two levels, decided before the code", item 5, and of the lens's last points, with the option renamed)

Context: step AD's third piece builds V5-12 pick 4's two levels in data (`data-store.6`, `.7`). The record names the option `depth: 1 | 2`. data's frame left seven choices open (P1 to P7), and the lens five more points. Before answering, the owner asked whether two levels are worth keeping, and whether any depth should be allowed.

Decision:
1. Two levels stay, and no deeper form comes. The first key picks a log, the second a row in it, and a row's own value nests as deep as it likes.
2. The option is named for what a log builds: `rows: 'grouped'` on fero's open, on data's `$()` and on `backed()`, beside fero's `rows: false` (a stream). Where API.md and V5-12 write `depth: 2`, the option reads `rows: 'grouped'`. "Depth 2" stays the design's name for the shape.
3. data's P2 to P7: a pair goes out as the row's key with its partition beside it (`partition` on every diff entry; the argument after the key in a user function); the native record forms over pairs throw at depth 2 until `data-contract.2`; `rowOf(target, ...keys)` and `versionOf` take the keys that reach a row; a partition takes `patch(pairs)` and `raf()`, `insert` is refused, and the root takes only `ingest`, the lane and `promote`; the backing's three interfaces gain members for a pair; SCHEDULE clause 11 gains one sentence on pair keys at `data-contract.2`'s raise.
4. The lens's last points: m7's bars stay, and m7 joins data's speed gate only once every line passes; a ratio over a plain write that got faster is judged by its own time, with the ratio recorded; `scope(fn)` keeps its name; data's texts stay as built and are read in one pass before 5.0.0; the bytes step's write line is read again on the laptop.

REJECTED: any depth (every key, view and page would handle keys of any length, for nicer addressing alone); `depth: 2` as the name (it reads as nesting in general); a call of its own, such as `$.two`; the depth read from the value (it cannot be told from one level of object rows); a pair given out as one array, or data's joined key given out; the partition in the wire records now (a contract change before `data-contract.2`).

Consequences:
- A resource has rows (the default), `rows: false` (a stream) or `rows: 'grouped'`. Which step builds the open's form, and where a browser learns it, stays SURFACE 7.3 item 22.
- A view's function at two levels takes `(row, key, partition)`.

## V5-89 — A small command line joins the first preview; each later stage adds its own commands (2026-12-28; the owner's yes)

Context: the command line was slice 7's whole, after healing, the full API and the libraries (V5-65). A first preview for one machine has nothing to type before then: a user writes ports, folders and a stop by hand, and cannot see from outside which server leads or falls behind.

Decision:
1. The commands for one machine come with the first preview: start a project, run it as one or more servers, see how it is, read and write rows. It holds no AI and no hosting.
2. The whole command line is designed now, for every stage, in [cli/DESIGN.md](../cli/DESIGN.md), so that no early command changes when the later ones come.
3. What reaches other machines (addresses, tokens) stays slice 7's, `deploy` and its words the hosted stage's, `change` and its words the agent platform's.

Consequences:
- It adds no rule to the ledger and moves no slice's budget. `cli.1`, on placement hints, stays slice 7's.
- It adds no message to the wire. The run that starts the servers asks each for its health, until a client can hear it (SURFACE 2.8).
- The words a user types are the owner's, asked with cli/DESIGN.md 7.3.

## V5-90 — A project is its folder, and a folder has any number of runs (2026-10-22, and again 2026-12-28; the owner's yes)

Context: API.md 9 (on the `design` branch) gave `project` the name in the nearest `package.json` for its default. Two checkouts of one repo have the same name there, so on one computer a client of the one could reach the servers of the other. The owner had answered this in October, for v4's local cluster, and it was not carried over.

Decision:
1. A project named nowhere is the folder of the nearest `package.json`: the folder's name and 8 characters of its path. A person sees and types the short name.
2. A folder that moves keeps the project its rows were made under. A copy is a project of its own.
3. A second start in one folder is a run beside the first, with rows of its own, and is shown as one (`shop@2`). It is not refused, and never shares the first one's rows.
4. A program joins a run by its name, given to whoever starts it.

Consequences:
- It replaces API.md 9's default for `project`. The names are built in [server/config.ts](../server/config.ts) and [cli/](../cli/DESIGN.md) (cli/DESIGN.md 2.2), before a release, since a later change would leave a user's rows under a name nothing asks for.
- A run for each worker of a test runner follows the same rule, and comes with testing.

## V5-91 — Delivery's three steps are all kept, though the rule kept one (2026-12-28; the owner's answer to card 0029, the card's lean)

Context: the laptop judged delivery's three steps, each against the build before it, by SHELL 5.5's rule fixed before the run ([2026-12-27](../perf/laptop/results/2026-12-27/README.md)). PERF-11 rose at every step, with every run better than every run before, from 611,556 to 837,694 deliveries a core-second. The rule kept the second step alone. The first has no P4 result, since one base run was void and a void run is not made again. The third read worse on PERF-09, by 0.3 %, and on P4's running sum, two rows where its code does no work.

Decision: **A.** All three are kept: no wake's window and no spin before a park on a kernel thread that leads no group, and one `DELTA` for a place. This is a looser reading than the rule, taken knowingly.

REJECTED: B, keep the first two only; C, read the first and third again in another sitting.

Consequences:
- The third step's code comes back as it was built.
- SHELL 5.5's rule is unchanged. This answer is one looser reading, owned by the owner; it sets no example a builder may follow.

## V5-92 — A busy follower waits 5 ms before a delivery, by default (2026-12-28; the owner's answer to card 0030, the card's lean)

Context: V5-87 built the wait as a setting, off, and asked the laptop to read it before a default is chosen. At 0, 2 and 5 ms it read 842,098, 975,749 and 1,154,120 deliveries a core-second, with the middle age 7, 8 and 10 ms and 99 in 100 within 12, 13 and 16 ms ([card 0030](../spec/cards/0030-delivery-wait-default.md)).

Decision: **A.** The wait is 5 ms by default. It is not a key of the server's config: one is added when an app needs another value.

REJECTED: B, 2 ms; C, off.

Consequences:
- A busy subscriber sees each change up to 5 ms later. A delivery after a quiet spell, an answer and a picture go at once.
- PERF-11 is read with the wait from now on. A test row that times deliveries sets its own wait.
- The laptop's wait step has done its work and goes.

## V5-93 — Numbers that tune a server are config keys: the delivery wait, the link threads and the spin (2026-12-28; the owner's ask, then the owner's yes to the list)

Context: V5-92 made the wait 5 ms, with no config key until an app needs another value. The owner asked instead that settings like it be config that power users and agents can change, and then took the builder's list of built-in numbers worth a key, with today's defaults.

Decision:
1. Three keys, each this process's, from every layer, with no name rung: `deliver.wait.ms` (whole ms, 0 to 1000; 5), `link.threads` (1, 2 or 4; 2) and `spin.us` (whole µs, 0 to 1000; 50; 0 ends the wake's window too). This replaces V5-92's "no key".
2. From now on each number fero is built with is weighed for a key when it is built, by the rule in [CONFIG.md](../spec/CONFIG.md), "When a number is a key".
3. A key's name is a word users read, so the owner names these three; the builder's names stand until then.
4. The member ping waits for healing, bounded there by the election timer.

Consequences:
- The config reader reads keys of several words: dotted in a flag or a file, `_` in a variable, objects in a file or a call. A key's first word is no name's rung.
- Config has a page of its own, spec/CONFIG.md, which was SURFACE 5.7, with its picks under the same numbers.

## V5-94 — The three tuning keys keep their names (2026-12-28; the owner's yes)

Context: V5-93 point 3 left the names of its three keys to the owner, with the builder's standing until then.

Decision: `deliver.wait.ms`, `link.threads` and `spin.us` are the keys' names.

Consequences: none in the code; V5-93's open point is closed.

## V5-95 — An app opens resources and closes them; the server and the link are never its to start (2026-12-28; the owner's ask, and the owner's pick of the name `close`)

Context: V5-60 gave an app two calls to make before its first open: `fero.server(settings)`, then `fero(name, { server: true })`, and in a client `fero.connect(...)`, then `fero(name)`. Each call named a thing the resources of a process share, which an app has no use for.

Decision:
1. `fero(name, { server: true })` and `fero(name)` are all an app calls. The first open that needs it starts the process's one server or its one client; later opens share it.
2. Closing is a choice. When the last resource is closed, what the process shared is stopped and cleaned up, and the process ends by itself if nothing else holds it. A client that waits for nothing never holds it, closed or not.
3. What a server or a client is started with (`project`, `hosts`, `me`, `dir` and the rest) is given in the open's options, or by a flag, a variable or a file.
4. A handle ends by `close()`, which was `destroy()`. What it cuts off ends with the code `closed`, which was `destroyed`.
5. This replaces V5-60's points 1 and 2. `fero.derive` and `fero.spawn` stay, as do its points 3 and 4 for the older names.

REJECTED: keeping `destroy()`, which reads as if it lost the rows.

Consequences:
- The package's entry loses `fero.server` and `fero.connect`, and a server's `health()` with them: `fero ls` shows it, and `f.cluster` will (SURFACE 2.8).
- `open.6`'s text says what the last close of a process does. No byte, budget or bar changes.

## V5-96 — `node server.ts` alone is a whole server (2026-12-28; the owner's ask)

Context: a server file with no settings ran only under `fero run`, which gives a server its address, its place and its folder. Started by `node`, it was refused for want of them, so the first example already needed the command.

Decision:
1. A server that nothing gives `hosts`, `me` or `dir` serves its folder: one server, rows in `.fero/`, a port of its own picking, found by a client of the folder with nothing set.
2. It is a run like any other (V5-90): the same rows whether `node` or `fero run` starts it, and a second start beside it is a run of its own.
3. `fero run` is for what it adds: starting again on a save or after a crash, several copies, and a log.

Consequences:
- The examples with one server are started by `node server.ts`. `fero run` comes in with the first one that needs it.
- A server with some of the three set and not all is refused, never completed by a guess ([CONFIG.md](../spec/CONFIG.md) pick 18).

## V5-97 — A dead pid in this boot and pid namespace is stale at once, and the page says what the open's bound holds (2026-12-28; the owner's pick, after the risk row)

Context: a start after a hard kill waited out the rest of the dead holder's lease, about 10 s with the shell's dials (`dir-lease.6`; HEAL 7.3 item 12), even when the holder was in this boot and this pid namespace and its pid was seen dead (`dir-lease.4`). Before the pick, a row was asked for what a wrong judgment costs: a live holder judged dead and taken over at once. It answers for nothing after the takeover, since its journal looks at the lock after each flush and posts no mark once the lock is not its own (SHELL 2.3, "A round"; `dir-lease.8`). But the new life read the round the old life flushed after the open: a segment is reserved whole (`journal.18`), so the size taken at the open cannot stop a write inside it, and SHELL 2.4's "no life reads them" was not true.

Decision:
1. A holder in this boot and this pid namespace whose pid is seen dead is stale at once, with no watch for the rest of its lease. A holder judged by its lease keeps the watch of `dir-lease.6`.
2. The page says what the row showed: a new life may read a round the old life flushed after the open but never answered, as after a crash between a flush and its answer. No answered write is lost, since the old life looks at the lock after each flush and posts no mark once the lock is not its own.

REJECTED: keeping the watch (about 10 s a crash); bounding the newest segment at its last whole row at the open (it narrows the gap and does not close it).

Consequences: a restart after a hard kill on the same box takes the dir at once. HEAL 7.3 item 12 is answered. The test switch that gave `bare` a short lease goes, since no restart waits on it.

## V5-98 — The smaller tape is kept, though PERF-08 read worse (2026-12-28; the owner's answer to card 0031, the card's lean)

Context: the disk round built designs side by side, each kept only by a rule fixed before the run: each run on PERF-09 better than each of the base's, and PERF-08, PERF-11 and P4's plain case no worse than the base's worst ([probes/disk](../probes/disk/README.md), "The pins"). In one of them each kernel thread's tape keeps only the messages it took of a frame that several threads share, where each kept the whole frame. The laptop's eighth sitting ([2026-12-28](../perf/laptop/results/2026-12-28/README.md)) read it at 445,096 writes a second on PERF-09 against 401,046, every run better. **It missed one row:** PERF-08's p99 read 4.23 ms, and the base's worst run 4.07 (its middle 1.92). So the rule did not keep it.

Decision: **A.** The smaller tape goes in. This is the owner's exception to the rule fixed before the run, made after it, with the miss known.

REJECTED: B, read PERF-08 once more, nine runs each, and let the rule decide; C, leave it out.

Consequences:
- PERF-08 is inside its bar (9.47 ms). The design changes nothing about its writes, by counts made on a cloud box; that its slow runs come from the disk is likely and not proved.
- Two readings outside the rule were a little worse too: PERF-08's p50, 5 µs above the base's highest, and P4 with calls, 1.02 ms against a worst of 0.98.
- PERF-09 still misses its bar of 500,000.
- The tape's format version is 3, and a reader refuses an older tape. The shape is a draft one (SHAPES 10.4).
- SHELL 5.5's rule is unchanged. This is the fourth looser reading of it (V5-82, V5-85, V5-91), each the owner's; none is an example a builder may follow.

## V5-99 — A write's answer carries the group's grant (2026-12-28; the owner's answer to SURFACE 7.3 item 32, the lean)

Context: `admission-credits.3` has the server hand each client its grant for writes and shrink it under load. `ANSWER` had no field for it (SHAPES 7.5), and a field is a fixed byte shape. The ways were: a `varint` on each answer to a write; the grant once, in the resource check's answer, which can never shrink under load; or no byte, a fixed grant on the client, with the rule changed by a card.

Decision:
1. Each answer to a write carries its group's grant, a `varint` after the answer's last field, behind the next free flag bit: about 2 bytes an answer.
2. A group's leader sets it from its own state, as SURFACE 5.19 pick 11 says: its most while the group's uncommitted bytes are at most a quarter of Raft's cap, then down in a line to 1 at the cap, and back as the commit catches up. No clock and no tape byte.
3. Its most is a server key, `write.grant`: 256 by default, 1 to 512.

Consequences:
- The client keeps at most the last grant it was handed outstanding to a group, and 256 until a server hands one (5.19 picks 7 and 8).
- The plain write's speed line holds with the field, counted as 5.13 counts (`Group::step`): within 5 instructions of the base (5.19, "The lines"). At Node's door the field costs 44.2 instructions a write (`tieds/time.rs`).

## V5-100 — Growth goes from one voter to three by one joint change (2026-12-29; the owner's answer to HEAL 7.3 item 25, the lean)

Context: a group founded on one server adds the other two placed machines as learners, then promoted them back to back (HEAL 2.4), so for a moment it had two voters. A voter killed for good in that moment left the group no majority, for good: `wipe` in `io`'s form showed it on 6 of 400 seeds. A simple change moves one voter at a time, so every path of simple changes from one voter to three passes through two.

Decision: both promotions are one joint change, Raft's (etcd's second config change type, with two changes), which the leader's Raft leaves by itself once it applies. The joint config commits only by the one voter and two of the three, so a new voter killed for good inside the change still leaves a majority.

REJECTED: the two simple promotions, the risk named on the page.

Consequences:
- An `APPEND` entry and a journal row of type 3, a joint change: a count, 2 or 0, then the changes as type 2's; 0 is the leave (SHAPES 6.3, 7.4).
- A copy's config keeps the voters a joint config leaves, beside its own; healing proposes nothing while a config is joint (HEAL 2.5, "Never two at once").
- A snapshot's members draw no joint config yet: owed before G6 sends a snapshot (SHAPES 9).
- HEAL pick 4 keeps simple changes for everything else; `growth.2` says the two go at once.
- A resource of two machines still promotes its one learner alone, and rests at two voters (`growth.3`).

## V5-101 — The 512 counts every unanswered write (2026-12-29; the owner's answer to SURFACE 7.3 item 33, the lean)

Context: API.md has a client hold up to 512 writes waiting "on top of" its grant. As built (SURFACE 5.19 pick 9), the client counts 512 app writes unanswered, those already sent among them, with 64 MiB beside it, so it refuses sooner than API.md reads. The ways were: count every unanswered write, as built; or count only the writes not yet sent, so the bound grows with the grant.

Decision: the 512 counts every write of the client that has no answer yet, sent or waiting for a grant, as built.

Consequences:
- One bound holds a client's memory for writes, whatever the grants: at most 512 writes and 64 MiB unanswered.
- With a grant of 256 to each of two groups, a client can have every one of its 512 out at once and none waiting; a full queue is refused `backpressure` as it is today.
- API.md's "on top of" reads as this record says; no code changes.

## V5-102 — `credit` reads 1 MB as 1,048,576 bytes (2026-12-29; the owner's answer to SURFACE 7.3 item 36, the lean)

Context: API.md has `changes()` take `credit`, a `Size`, "1 MB by default", the bytes a log reader may have unread before the server pauses it (spec/LOG.md pick 8). A size's units were not fixed for it. The ways were: binary units, as the client's 64 MB queue already reads (SURFACE 5.19 pick 9); decimal units, 1 MB as 1,000,000 bytes; or binary units and a plain number of bytes too.

Decision: `credit` reads its units as binary, 1 KB as 1,024 bytes and 1 MB as 1,048,576. Unset, it is 1 MiB; it may be 64 KiB to 64 MiB, and any other value is `bad-arg` at the call. A plain number is not taken.

Consequences:
- Every size fero takes reads one way, so `'64 MB'` means the same in the queue and in a reader's credit.
- The range is a first guess; a later step that measures readers may widen it, by the owner's call.

## V5-103 — `c.recs()` on a commit made from rows gives them as sets and removes (2026-12-29; the owner's answer to SURFACE 7.3 item 37, the lean)

Context: a commit's `c.recs()` maps the records that made it to API.md's `Rec` (spec/LOG.md pick 11). A first commit, and the fresh picture a paused state link gets after it skips (5.19), are made from rows, not from records. The ways were: each row there as a whole-row set and each row gone as a remove, as `data` 5's first call gives them; an empty list; or a throw that names the picture.

Decision: where no record made the commit, `c.recs()` gives each row there as a whole-row set and each row gone as a remove, made once and frozen, as for any commit; `c.text()` is their JSON.

Consequences:
- An app that replays records needs no case for a first commit or a skip: replaying them gives the rows the commit holds.

## V5-104 — `changes()` holds this process's writes only where a reader starts or ends at now (2026-12-30; the owner's answer to SURFACE 7.3 item 38's first point, the lean)

Context: API.md had every open `changes()` hold this process's later writes to its selection until the server answered it (`changes.1`), so the reader sees them. A start at a cursor, `'earliest'`, a version or a time is a place fixed at the call: the reader reads on from it to the log's end and sees those writes anyway, while a long search for its start held them toward their deadline. "Now" is fixed only when the `SUB` reaches the server, and a write sent after the call can reach its group's leader first by another link. The ways were: hold for every reader, as API.md had it; hold only where a group's part starts or ends at now; or hold none and let the reader read back from before each of this process's writes that landed first.

Decision: a write waits only for the first `SNAP` of a reader's part in the write's group that starts at now (`'latest'`, a count back, a cursor naming none of the group's slots) or ends at now (`'latest'`, a cursor naming none); a reader whose promise of a cursor is not in yet holds every write to its selection.

Consequences:
- A reader from a fixed place, and a write to another group than the part not yet open, wait for nothing.
- Holding none was not taken: a write whose answer never comes (it ends `unknown` after a link fault) may have committed before the reader's now, and nothing would tell the reader where, so it would miss it without an error.

## V5-105 — The seven choices left in `changes()` (2026-12-30; the owner's answer to SURFACE 7.3 items 35 and 38 to 42, the leans)

Context: seven points of the log over a link (spec/LOG.md) were built one way and left to the owner. Three of them kept runs of the `log` world red: a reader ended `expired`, the safe end, where the world's check, `log-exact`, judged it by its start alone.

Decision:
1. **A time's start just past a cut** (item 39) ends `expired`, as built, and `log-exact` takes that end. When slice 2's trim lands, `LogFrom` also names the writer time of the last batch the cut took, so such a reader goes on where nothing it asked for was lost.
2. **A version a server's fold has not reached** (item 40) is answered `retry`, as built; so is one no commit gave.
3. **A reader the cut passes** (item 41) ends `expired`, as V5-49 item 4 says, and `log-exact` takes that end where the cut took a batch past the place the reader had read.
4. **`e.rec`** (item 38) is one frozen object for the readers of one `SUB`; two readers with a `SUB` each have one each.
5. **The names users see** stay: `e.earliest` on an `expired`, the config key `write.grant`, and the hints of `changes()`'s refusals (item 35).
6. **Two readers on one link** are framed each alone, as built. Looked at again when a real app has many readers on one link.
7. **A reader below a row sent again after a lost link** (item 42) ends `expired` where the cut took the lens's whole value it looks back for, as built, and `log-exact` takes that end.

Consequences:
- `log-exact` takes `expired` in three more cases, each named in LOG.md and each only after a cut of the group's log; every other `expired` stays red.
- The `log` world's lines are kept, as the other worlds' are.
- Item 1's byte shape is slice 2's to build (SURFACE 7.2 item 42).

## V5-106 — The four choices left in methods (2026-12-30; the owner's answer to SURFACE 7.3 items 6, 8, 52 and 53, the leans)

Context: four points of methods in full (spec/METHODS.md) were the owner's: what `ctx.now()` reads, what an id looks like, how a caller reads what its own method wrote, and whether a handler has a time budget.

Decision:
1. **`ctx.now()`** (item 8) is the wall clock, read once a turn of the handler and written on the tape, so a replay gives it again. The other way was the last tick's time, up to 5 ms behind.
2. **`ctx.id()` and `fero.id()`** (item 52) give 26 letters and digits, the time first and then 80 random bits (the ULID form), so keys sort by when they were made. The other ways were a UUID, or random alone, which tells nobody the time.
3. **A read after one's own method call** (item 53): a `done` to a call carries the place of each slot its run wrote, up to 16, and past that none. So the caller's next read is never older than what its method wrote. The other way was a fresh read after each call, at one heartbeat round.
4. **No time budget a handler** (item 6), beyond the caller's `timeout`: a handler past its caller's deadline runs on, and its later writes land. Looked at again when runs show that a handler outliving its callers matters.

Consequences:
- Item 3 is some 10 bytes a slot on a call's answer, and none on any other. Its bytes and build are METHODS pick 20's.
- A call whose run wrote more than 16 slots says nothing of them, so a read made next may still be older. Such a caller asks for a fresh read.

## V5-107 — A fresh read is asked by one bit of the `SUB` that asks it (2026-12-30; the owner's answer to SURFACE 7.3 item 43, the lean)

Context: `get()` with no live link is answered by any copy, which may be a moment behind. `get({ fresh: true })` is for a reader that was told of a change by another way than fero, a queue or a redirect, and must not read a copy the change has not reached. A client had no way to say so in its message (spec/READS.md pick 1). The ways were: a flag of `SUB`; a selector of its own; every remote read fresh, at a trip between servers each; or, weighed again with the owner, a write that waits until every copy has it.

Decision: `SUB` flag bit 0, *fresh*, legal beside a one-time read alone. A plain `get()` stays as it is, from here where a live link holds the row, else from any copy, and costs nothing more.

Consequences:
- The wait is the reader's, and only of the read that asks. A write that waits for every copy was not taken: one slow or dead server would hold it, and until its wait ends one reader sees the new value while the next sees the old.
- A read that names the version it must reach, handed over with the message, would need no trip to the leader. It is an idea for later, not planned.

## V5-108 — The seven choices left in a client's reads (2026-12-30; the owner's answer to SURFACE 7.3 items 44 to 50)

Context: seven points of a client's reads (spec/READS.md) were built one way and left to the owner. Six stand as built. The first changes: `get({ version: true })` on a whole resource was refused, since each row has its own version and the resource none.

Decision:
1. **A whole resource has a version: its place** (item 44). `get({ version: true })` on it answers with the text `c.cursor` gives and `changes({ from })` takes, so a version and a saved place are one thing. That text gets much shorter: today it names all 4,096 slots, 21,878 characters, though the resource has two rows (item 54). What it is made of, and its bytes, are a card of their own ([LOG](../spec/LOG.md), "A whole resource's place").
2. **A forgotten link is told on a server** unless `NODE_ENV` is `production` (item 45): one line that names its path. A browser says nothing until A12 says how a page asks.
3. **The keys** (item 46): `linger.ms` 1 s, from 0 to 60 s; `connect.wait` 10 s, from 100 ms to 10 minutes; `hold` off, else `'all'` or a size from 1 MB.
4. **A link ended before its first picture** (item 47): `ready` rejects `aborted` at any end by the app. `closed` rejects `ended` where a stop has no code of its own.
5. **No function runs left of `connect()`** (item 49), on any process: code cannot travel, and one rule holds wherever the code runs.
6. **A loop's cost** (item 50): API.md takes the measured one, 0.35 to 0.40 µs a commit over a callback, recorded, not a bar.
7. **The words of a client's reads** (item 48) are gone through before the first release, with the other hints.

Consequences:
- Equal versions of a resource say equal rows. Unequal ones may too: a write refused in the log moves the place and no row.
- A version of a whole project, over its resources, is not built now. A short place a resource is what would make one cheap.
- Whether a client may filter a whole resource with no view made for it on a server is still open. It is asked with the next stage.

## V5-109 — An app holds no list of a resource's methods; a method opens no live link and ties no row to its caller (2026-12-31; the owner's answers to SURFACE 7.3 items 55 and 56)

Context: the design sent each client the table of a server's methods, so that a call by a wrong name was refused in the client, with no trip (`methods.6` to `.8`; V5-13 pick 6, V5-18 item 14). The question was that table's bytes. The owner asked what it is for.

Decision: there is none. An app sends the call, and the server that gets it runs the method or says that there is no such one. A refusal `no-such-method`, and one `methods-only`, name the methods there are, so the app's error still lists them.

Consequences:
- `methods.6`, `.7` and `.8` leave the ledger, and `write-surface.14` keeps its server's half alone.
- `ANSWER` loses its field 11, a byte of every answer, and the list's part of field 12.
- A wrong name costs one trip. In a roll the server that has the code says what it takes, and no client holds an old list.

The second answer, on what a handler does not get: `connect()`, `changes()` and `while: 'session'` stay refused in one, for now. A handler runs for a moment, and `get()` and `get({ when })` do a link's work in it. Presence is a resource of its own, which its clients write. Each could be added later with nothing taken back; a row a method ties to its caller is the likelier, for a server that checks who may join.

## V5-110 — A whole resource's version is its place in the log (2026-12-31; the owner's answer to SURFACE 7.3 item 54, the lean)

Context: V5-108 item 1 gave a whole resource a version, the text `c.cursor` gives. That text named each of the 4,096 slots: 21,878 characters, though the resource had two rows, and some 16 KB in each frame that carried it. The ways were: its place in each group's log, an entry's index; or only the slots in use, with no new byte in a frame, short for a small resource and as long as before for a full old one.

Decision: the place in each group's log ([LOG](../spec/LOG.md), "A whole resource's place"). The text is some 35 characters with one group, whatever the resource holds.

Consequences:
- The text's bytes are kept by apps, so format 2 stands from the first release. No text of the old form was ever released, and none is read.
- A whole reader that comes back below what a server holds in memory is sent the log from its place, not from the first entry kept.
- An empty resource's picture goes from 16 KB to some 20 bytes, and a small one's to its rows'.
- A row's version stays its slot's position. A whole's place starts a row's log read too; a row's version never starts a whole's.

## V5-111 — A clean end ends the session at once (2026-12-31; the owner's yes)

Context: a row written `while: 'session'` goes when its writer's session ends, and a session ended only by its lease running out, 10 s after the last renew. So a person who closed the app on purpose stayed on the others' screens for 10 s, and an app that wanted better removed its own row first.

Decision: a client's last `close()`, or its process's `exit`, removes the session's lease row. So its tied rows go at once: a program that ran out, a `process.exit()`, an error nothing catches, Ctrl-C and `SIGTERM` all end that way ([client DESIGN](../client/DESIGN.md) 2.7). A server's stop ends the session of its own writes too.

Consequences:
- One copy goes and no answer is waited for, so an end takes no longer than before. A copy that does not land leaves the 10 s, as does a hard kill, a lost network or a machine that stops.
- A process with a client now has a listener for each of the two signals. It ends by the signal still, as Node.js has it, and an app's own listener keeps the end to itself.
- What an app left in flight at its end is told `closed`, as before, and may now meet the session's end at its group: it then never lands.

## V5-112 — A call behind a call of its own writer is taken (2026-12-31; the builder's)

Context: since V5-44 a later ask of a writer to a partition is refused `retry` while a run of its call there is live, since the run's writes came down one by one and a later ask could land between them. So calls that one program makes to one row went one a round trip and a commit: about 230 a second on three servers, however many it made at once. Since V5-69 a call on a row acts alone. Its writes land together, with its end, and the steps of a partition run in the order their calls were taken (`method-steps.7`). Nothing can land between them.

Decision: a call is taken behind a live call of its own writer to the same partition, and runs after it. A write there is refused `retry`, as before, since a write waits in no line. `stream-numbers.16` says so.

Consequences:
- The writer's own order (A-10) stays: a call told `ok` has all its changes in the log before any change of a later one. The model of calls and streams holds it in a form of its own, `kags-c0b` ([models/call-stream](../models/call-stream/README.md), "Calls that act alone").
- Many calls of one writer run at once in a line of the main thread, not in its client. A lost leadership answers all of them `unknown`, where before only the first was, and the others went to the next leader.

## V5-113 — P4's calls case sends its calls to a second resource (2026-12-31; the owner's answer to card 0032, the card's lean)

Context: V5-109 makes a server refuse a client's plain write to a resource with methods (`methods-only`). P4's batch line (V5-42) is read in three cases: plain, 1 in 10 writes a method call, and a running sum. The calls case sent its calls among plain writes to one resource, so it could not be made, and it was not run ([card 0032](../spec/cards/0032-calls-case.md)).

Decision: **A.** In the calls case 1 in 10 writes is a call of a method that sets its row, on a second resource, `calls`, whose million rows are filled by calls first. The rest stay plain writes to `orders`. Eight sessions write plainly at 5,625 a second each, and a ninth calls at 5,000 a second ([SHELL](../spec/SHELL.md) 5.5).

REJECTED: B, every write a call; C, drop the case from P4.

Consequences:
- The main thread runs app code as often a second as in V5-42's form, so a reading compares with those before it. The bar stays 0.3 ms.
- The last reading of the calls case, 1.0245 ms on the laptop, is of V5-42's form. The next sitting reads the new one, on a build where a method on a row acts alone (V5-69).
- `load --resource <name>` writes to a resource other than `orders`.

## V5-114 — The bytes of a folder's files, and an older folder refused (2026-12-30; the owner's answer)

Context: the disk form (spec/DISK.md) gives a server's folder new files: a hold and a `start` for each group, a record for each server start, and the log's files in one place. A folder made by the builds before it has another tree, and its log another format.

Decision: the bytes are those of DISK 3: a hold's text line and the line that lets it go, the fields of `start`, and the journal's format 3. A folder in the older format is refused by name (`dir-version`), and nothing in it is read, changed or deleted.

Consequences:
- A person can read a hold with any text tool.
- A folder of the older format is not carried over: to go on, a server starts in a new folder. A converter would serve only folders made before the first release.
- A change to these bytes is a decision of its own.

## V5-115 — One function says which writes a resource takes: `check(next, now)` (2026-12-31; the owner's pick)

Context: the design record had three keys for it, `validation(rec)`, `schema` and `rules.write(who, rec, current)`, each with a code of its own, `invalid`, `schema` and `rule`. The ways put to the owner were one function that sees both rows, or the three.

Decision: one function in the options of a server's open, `check: (next, now) => …`. `next` is the row as the write would leave it, whole, whatever the write was; `now` is the row it lands on. `true` takes the write, a text refuses it and is the reason its writer reads, `false` refuses it with none. Anything else is a mistake in the check and lets nothing by ([RULES](../spec/RULES.md)).

Consequences:
- The codes are `rule` and `rule-threw`. `schema` and `invalid` keep their numbers on the wire (18 and 19), and nothing gives them.
- `validation`, `schema` and `rules` are no options, and are refused as any other unknown one is.
- A write is held nowhere while its check runs: it is tried, checked, then judged if nothing has joined its slot since (`app-judging.1`, `.2`). The hold SURFACE 2.2 planned is not built.
- The row's key, a schema object given as the `check`, and who writes can each be added later with nothing taken back.

## V5-116 — Nine small choices of the full API (2026-12-31; the owner's answers to spec/SURFACE.md 7.3 items 11, 12, 13, 15, 16, 17, 29, 30, 51 and 58, the page's picks)

Context: each was built one way as its step landed, with its other ways written down, to be asked before the API is called whole.

Decision, four that change:
1. **A write that was sent again is told all the first answer said**: an op's result, each item's version in a batch, and the row at a refused `fenced` (items 12, 16 and 29). A plain write gets no slower for it.
2. **A refused batch names its item by the error's `key`** on a client, as it does in a handler (item 15).
3. **A server's own `connect(fn)` on a whole resource, or on a view of one, hands `fn` the rows**, as a client's does, made when a function reads them (item 58).
4. **A `get()` beside a new link on kept rows waits for the server's first word** on them, one trip. The link itself still shows the kept rows at once (item 51).

Four that stay as built: a throw nothing catches in app code ends the process (item 30); a merge's answer has its version and no row (item 17); an op on a value that is not a number is `conflict` (item 11); a `fero.opt.ts` is read and never run (item 13).

And one that moves: a big table's served views, named by the server, go into the next stage's plan.

Consequences:
- 3 is built with this record, over an option of `data`'s `Runtime` (`linked`). An app's function moves from one side to the other unchanged. After its link's end a client's rows throw `ended` and a server's stay live, since a server holds them anyway.
- 1 is read back from the log entry that holds the write, so no server keeps more for it. Once the log has let go of that entry, a write sent again is told its code and one version, as before.
- 2 and 4 are byte shapes, drawn in SHAPES before their code.

## V5-117 — In a test world, app code's own clocks follow the test's (2027-01-01; the owner's pick)

Context: an app's tests run in a world of its own, on a clock the test moves (`fero.world()`, [spec/WORLD.md](../spec/WORLD.md)). App code may read a clock that fero does not hand it: `Date`, a timer, a random number. Three ways were put side by side: those follow the world; a method that reads one fails, and the error names `ctx.now()`; or they stay real.

Decision: **they follow the world**, for the whole process, from `fero.world()` to `close()`, as it was built. A timer the app sets fires as the test moves the clock, and a seed runs the same each time.

Consequences:
- Nothing changes in the code. What a module keeps of its own, such as `node:timers/promises` or `process.hrtime`, stays real, and the page's section 3 says which.

## V5-120 — `fero run server.ts --servers 3`: a run's servers share one folder (2027-01-01; the owner's pick)

Context: `fero run` started three servers with `--copies 3`, each on a folder of its own, as if each were a computer. On one computer the three copies sit on one disk and are lost together, so the flag named a promise that it could not keep, and every write was written three times.

Decision: **the flag is `--servers`, and the servers of a run share the run's folder** ([spec/DISK.md](../spec/DISK.md) 2.1, 2.14), which holds the rows once.

Consequences:
- Any number from 1 to 9, and another one at each start. One server left of three goes on with every table alone, where a majority of three copies could not.
- A server that is frozen, by a debugger or a stop signal, keeps the groups it holds, and writes to them wait until it goes on or ends (DISK 2.2). Three copies went on without it.
- Copies on several computers come with the stage that starts servers on them, under a word of its own.
- A run made with `--copies` is refused by name and nothing in its folder is touched: its rows stay in the old form.

## V5-118 — A server waits as it opens a table it knows nothing about (2027-01-01; the owner's pick)

Context: a server's folder may lack a table's first entry while another server has the table. Opened at once, the table shows no rows though it has some, and a write to it times out until another server opens it. And where every other server has closed the table, there is nobody to ask.

Decision: **the open waits until another server answers**, however long that is, and comes back with the real rows. A table that is founded anew waits for nobody.

Consequences:
- The simulated world's `directory` runs no longer ask that such an open ends, where no live machine has the table ([HEAL](../spec/HEAL.md) 5.1). Every other open must end as before.

## V5-119 — Seven test rules ask for less than they did (2027-01-01; the owner's pick)

Context: seven rules of the tests were red on runs where the code had done what its page says. In five the rule misread the run; one world setting was a case that no server can have; and one count held only where two servers came at the same moment. Each was changed after its red run, which the owner alone may allow.

Decision: **the seven stay as they now are.**

Consequences, each with what it still catches:
- `M-move`, its cursor: a picture behind what the client had already been handed is no place it held, if its link was lost in that tick. Any picture that the client took is.
- `M-move`, its record of the servers left: it starts again for a partition that the whole had covered (`selection.5`).
- `CL3`: a partition's `SUB` is judged by whether it was sent after the whole's picture came, not by its tick.
- `run-writes`: a handler's write sent less than one wait ago is under way. One that never ends is red.
- `churn`, a thread a group: a link's queue holds 256 bytes, not 128, so the largest batch of a seed fits it.
- The recorder's row: a tick or a note of free space may stand between a call and its record.
- Two servers that come to one with six groups: four moves or five, where it was four.

## V5-121 — A log read from a time can save its place at every change (2027-01-01; the owner's pick)

Context: a loop over `changes({ from: { time } })` saves `cursor` and goes on from it later. Each group of a table has its own log, and the first change after the time may come to one group long before it comes to another. Two ways were put side by side: the cursor is there at each change from the first, and a read that goes on from it may give a change stamped at or before the time again, since a cursor carries no time; or it is exact to the time, and there only once every group has a change after it.

Decision: **the cursor is there at every change**, as it was built ([LOG](../spec/LOG.md), `log-reader.4`).

Consequences:
- The loop that began at the time still gives no change stamped at or before it. Only a read that goes on from a cursor saved early may.
- A loop on a table whose other group is quiet can save its place, and loses nothing when it starts again.

## V5-122 — One row of a big room is read alone (2027-01-01; the owner's pick)

Context: in a table with rows in groups, `get()` of one row named its room, and the server sent the room: 718 KB and 16 ms for one row of 10,000. A read that names the row needs a second step in a read's key, a byte shape, which is the owner's (V5-40).

Decision: **the row alone is sent** ([GROUPED](../spec/GROUPED.md) pick 9; [SHAPES](../spec/SHAPES.md) 7.6, field 7).

Consequences:
- The same read is 108 bytes and 0.11 ms, whatever the room holds, and `set(fn)`, which reads first, gains the same.
- A `connect()` still names a whole room, as every link does (V5-12 pick 2).
