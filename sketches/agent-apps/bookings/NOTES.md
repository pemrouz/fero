# bookings: room bookings on fero v5

## What I built

A small booking system. 3 rooms, 8 hours each: 24 slots. People book a slot and cancel it.

- `server.ts`: one of three servers (ports 47411 to 47413). It serves `slots` (one row a slot,
  key `r1-09`, value `{ room, hour, by, was }`) and `views`, which a deriver keeps from `slots`:
  - `s:<slot>` = `{ by, v }`: who holds the slot, and the slot's version (clients guard on it);
  - `free:<room>:<hour>` = 1 or 0: a room's free count is the count of its 1s;
  - `my:<who>:<slot>` = 1 while that person holds that slot: a person's list is the rows by prefix;
  - `h:<slot>:<version>` = `{ by, was }`: every change of every slot, so the check can read the
    order the leader took.

  It has one method on `slots`, `book`, which does the guarded write on the leader. Each server
  prints its free counts, counted from its own copy of `slots`.
- `client.ts`: reads actions from a JSON-lines file (`seed`, `book`, `cancel`, `sleep`, `tick`),
  does them in order, and writes each answer (`ok`, `taken`, `not-mine`, `error:<code>`, with the
  version it rests on) to another file. `--via write` (default) books with a guarded `set` from
  the client; `--via method` books through the `book` method; `--via blind` is a planted mistake
  (no guard).
- `dump.ts`: reads every row of `slots` and `views` once the derived rows have caught up.
- `check.ts`: the whole thing, end to end (below).

**Where the read-then-write happens.** The client reads the slot and its version from the
derived row `s:<slot>`. If it is free, it writes `{ by: who }` with `if: { version }`. The
leader of the slot's group refuses the write `conflict` if anyone wrote the slot since. So the
read is on the client (from a derived copy that may lag) and the check is the version guard, on
the leader. On `conflict` the client waits for its view to move and decides again (`taken`, or
try again). After its own `ok`, it waits until the view shows its own version (read your writes),
so its next action sees it. A cancel is the same: a guarded write of `{ by: null, was: who }`.

With `--via method` the guarded write runs inside the method instead. That is all a method can do
here: it cannot read the row (not built), so the client still reads and brings the version. It
gains nothing for safety. It costs one more record a call (versions jump by 2).

**Per-person list and per-room count: a deriver, not a method.** A method cannot read, and its
writes to several rows are not one transaction: a leader killed between them leaves the list
wrong for good. A deriver runs once for each record of `slots`, restarts from its marks after a
crash, and its writes carry `{ from: e }`, so the views follow the slots exactly once. But a
deriver function sees one record at a time and cannot read, so it cannot keep a count. So the
deriver writes one small row per fact (`free:r1:09`, `my:ana:r1-09`) and the reader counts them.
The cancel names the old holder in the row (`was`), because the deriver sees only the value now
and must know whose list to take the slot from.

## How to run it

From FERO (the addon built, `data` linked):

```sh
node sketches/agent-apps/bookings/check.ts                  # ~17 s, ends ok
node sketches/agent-apps/bookings/check.ts --via method     # books through the method
node sketches/agent-apps/bookings/check.ts --no-kill        # no SIGKILL
node sketches/agent-apps/bookings/check.ts --seed 11 --keep # another draw; keep the dirs
node sketches/agent-apps/bookings/check.ts --via blind --no-kill   # planted: must FAIL P1
```

Run data goes to `/tmp/fero-sketch-bookings/check-*`; kept only on a failure or with `--keep`.
`recorded/` there holds the actions files (`c1.jsonl` ...), the answers (`c1.answers.jsonl`)
and the end state; `replay/` holds the one-file replay and its answers.

The check:
1. starts 3 servers, seeds 24 free slots, then runs 3 clients at once. Their actions come from a
   seeded draw. They act in step (every 80 ms): every 5 rounds all three race for one slot, the
   winner's person cancels it, and the other two race again with another person; between, random
   books and cancels on the 24 slots (so collisions are common).
2. a third of the way in, finds the leader of `slots/0`, kills it with SIGKILL, waits for a new
   leader, and starts it again on its dir.
3. reads the end state and checks P1 to P5 (the promises; see `check.ts`'s head).
4. replay: puts every recorded book and cancel in one file, ordered per slot by the version each
   answer rests on, runs it with one client against a fresh cluster, and compares every answer and
   the end state (slots, lists, counts).

Trace and view, after a `--keep` run (servers stopped):

```sh
R=/tmp/fero-sketch-bookings/check-XXXX
./target/release/examples/trace --out $R/trace $R/data/1 $R/data/2 $R/data/3
node world/view.ts --check --real $R/trace
```

## Results

The check (`--via write`, the default, with the kill):

```
killed server 1 (leader of slots/0) with SIGKILL mid-run; server 2 leads it 550 ms later
P1 ok: 24 slots, 65 changes in their history, no held-to-held
P2 ok: 48 books ok, 71 taken, 0 learned by reading after an unknown answer, 31 answers after a lost guard (conflict) or an unknown, end state agrees
P3 ok: 22 cancels ok, each freed its slot; 20 freed slots booked again by another
P4 ok: lists and counts agree, free r1=1 r2=2 r3=0 held 21
P5 ok: P1 to P4 hold after server 1 was killed and started again; it agrees
replay ok: 180 actions in one file on a fresh cluster, every answer and the end state (slots, lists, counts) the same
via write; 17.2 s; dirs kept in /tmp/fero-sketch-bookings/check-4uF4PX
ok
```

Also `ok` with `--via method` (new leader 975 ms after the kill), with `--seed 11`, and with
`--no-kill` (10.8 s). The planted `--via blind --no-kill` fails as it must:
`FAIL P1: r1-09 went from cat to eve at version 13 with no cancel between: a double booking`.

At the kill all three clients stalled about 3.4 s (one answer each), then went on. No write was
answered `unknown` or `timeout` in any run, so the "read again after unknown" path never ran.

**Replay:** `ok` on every run: 180 actions, every answer and the end state the same. It is a
backtest of the app's logic, not of fero's timing: the racing run is made serial by the slots'
versions, so a replay is deterministic.

**Trace:** `ok trace: 3 servers, 4 lives, 0 gaps` (with the kill; 3 lives without), under 1 s.

**View:**
- no kill: `ok view: 1 traces, 609 writes` (517 own: the deriver's writes and the method's).
- kill, `--via write`: `ok view: 1 traces, 498 writes`.
- kill, `--via method`: **FAIL** `server 1's own write 123, to d8cf...: its ask: no batch
  proposed holds it`. Followed with `--write s1:123`: the write was handed down on server 1,
  committed at index 163, applied on all three servers (and on the killed one's second life), and
  answered `done`; only "judged and sealed" and "on the leader's disk" are `none`. The leader
  that sealed it was the server I killed a moment later. My reading: the tape is never flushed,
  so a SIGKILL loses the last inputs of the dead life's tape, and the viewer then cannot find the
  seal. The write itself is fine. `trace` still said `0 gaps`. So `view --check` on a run with a
  SIGKILL can fail on a write sealed just before the kill; it depends on timing (the write-mode
  kill run passed).

## Stuck

- About 3 minutes: my first deriver wrote fields (`views.set(['room:r1', '09'], 1)`), as the
  guide's "missing objects on the way are made" suggests. Every such write was refused
  `absent-row` (printed by the deriver on the server's stderr; the loop goes on). The row must
  exist first, and a deriver cannot read whether it does. Out: one whole row per fact.
- About 2 minutes: my second check could not start servers: `Address already in use`. My
  probe's servers were still running (my `pkill -f` pattern did not match the relative path I
  started them with). My mistake, not fero's; but a server that cannot bind dies with a long
  stack, and the check only saw "not ready within 30 s".
- About 4 minutes on the view FAIL above, reading `world/view.ts` to see what it checks.

## Wrong first

- Field writes into rows that do not exist (above). The guide led me there.
- Without read-your-writes, a client's own cancel was not yet in its derived view, so its next
  book of the same slot was answered `taken`. A derived view lags its source; the guide does not
  say how much or how to wait for it. I wait for my own ack's version to show in the view.
- I first thought of field writes for the slot itself. Then the deriver's `e.value` would be
  undefined (it is only set for whole-row writes, which I learned from the source). Every slot
  write is a whole-row write for that reason.

## Missing API

- **Read inside a method.** The natural booking method is "if the slot is free, take it". It
  cannot read, so the client reads (from a lagging copy) and brings a version. Ask: `ctx.at.get()`
  with the version, so the read-then-write happens on the leader in one step.
- **"Only if absent" / "only if field equals".** I had to seed every slot as a free row before
  anyone could book, because a guard needs a version. A seed is a blind write: run late, it would
  wipe bookings. Ask: `if: { absent: true }` and `if: { field: value }` (book only if `by` is null:
  no version, no derived copy, no retry loop).
- **Reading a row's version.** You learn a version only from your own ack or a deriver's entry.
  So every slot's version had to be copied into a derived row (`s:<slot>`) just so clients could
  guard. Ask: `get()` / `connect()` that give the version with the value.
- **Aggregates in a deriver.** A per-room count cannot be one derived row: the deriver sees one
  record and cannot read. Workaround: one row per fact, counted by the reader (and by the server
  from its own copy with `data`). Ask: a counter write (add n), or a deriver that may read its
  target, or client-side operators (`filter(...).length()`), which the guide says are refused on
  a client today.
- **Operators on a client** (`filter` by prefix): I read the whole `views` resource and filter in
  my code. Fine at 24 slots; the `h:` history rows grow without end.
- **The old value in a deriver's entry.** To take a slot out of the old holder's list, the deriver
  needs who held it before. Workaround: the writer puts `was` in the row. Ask: `e.before`.
- **Multi-row transactions.** Not needed with the deriver design, but a method that writes the
  slot and the person's list would need one.

## Source reads

1. `server/derive/derive.ts` (the `Entry` type): what `e.value` is (only a whole-row write's value;
   undefined for field writes and removes), and how a deriver restarts (from its marks, so no
   in-memory state in `fn` survives a crash, and `fn` must be a pure function of `e`).
2. `client/src/codec/version.ts`: whether version texts compare with `<` (they do: a length digit,
   then base-32 digits). I need that to order a slot's history and the replay.
3. `client/src/write.ts` (grep): that `if: { version }` is the only condition.
4. `server/spawn.ts`: that `exited` resolves to the exit code and that output is echoed.
5. `world/view.ts` (around `check`): what "its ask: no batch proposed holds it" means.
6. `examples/01/*` (the guide points there): the leader-finding and kill pattern, copied.

## Guide fixes

- Section 3: "one field (missing objects on the way are made)" is true only inside a row that
  exists. A field write to a missing row is refused `absent-row`. Say so, and add `absent-row` to
  the error table in section 8.
- Section 5: say that `e.value` is set only for a whole-row write (undefined for a field write and
  a remove), so an app that derives should write its source rows whole. Say that `fn` must depend
  only on `e` (a deriver restarts from marks; memory is lost), and that it cannot read.
- Section 5: say that a deriver's refused write is printed on the server's stderr and the loop
  goes on (it is easy to miss when a check echoes everything).
- Section 3: say that `e.version` from a deriver and an ack's `version` are the same text, that
  `if: { version }` takes it, and that versions of one row compare with `<` on the text.
- Section 3: say that a derived resource lags its source, so a client that reads a derived row
  after its own write may not see it yet; show the wait for the ack's version.
- Section 4: say a method call itself takes a version (versions jump by 2 per call that writes).
- Section 6: `view --check --real` can fail on a run with a SIGKILL, on a write the killed leader
  sealed just before it died (its tape's tail is lost). Say what to expect, or make the check
  allow it.
- Section 6: a tip: start servers by an absolute path (or keep their pids), so a script can stop
  them; a server that cannot bind its port dies with a stack trace, and a check sees only "not
  ready".
- Section 7: add "a write's version cannot be read; only an ack or a deriver gives it", and "no
  counter or add write".
