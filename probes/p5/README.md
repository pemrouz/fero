# Probe P5: one number for "a write applied once, in order"

How it came to be: [the page before 2026-12-23](https://github.com/pemrouz/fero/blob/06104b4d/probes/p5/README.md).

## The question and the verdict

A **stream** is one writer's writes to one slot. Its **high mark** is the highest number a copy of the slot has taken from it. To apply each write once and in order, the first design had five mechanisms, each with a mark of its own. Can one number per stream replace them? The probe would fail if that saved fewer than 3 rules, or if a model of it broke.

**Passed** ([V5-30](../../docs/DECISIONS.md)). No model broke, and 46 ledger rules became 39: 18 went, and `stream-numbers.1` to `.11` came. The two TLA+ models here still guard those rules: they run again on every change at a `stream-numbers` marker.

## The one-number form

| Writer | Its stream to a slot | Its numbers |
|---|---|---|
| a client session | the session's writes to the slot | 1, 2, 3, ... |
| a deriver | one reader's outputs from one source slot | the source record's sequence, then the write's place in the record; so there are holes |
| a once name | the writes made under the name | 1, 2, 3, ... the same on every run |
| the slot's leader | every record of the slot | the slot sequence |

A write carries its stream, its number, the number **before** it (the last one its writer made for that slot that was not refused outside the log), and its **floor** (the writer's lowest unanswered number). The leader reads the mark at its log end and takes the write only if `before <= high mark < number`. A repeat fails the right half. A write that follows a lost one fails the left half and is refused `gap`.

## The models

- **[OneNumber.tla](OneNumber.tla)**: a client's stream and the slot sequence. Copies are sent again, forwarded twice, late or lost. Leaders change, and a dropped log tail may come back. The slot moves, the client restarts, its session lapses, a write is refused outside the log.
- **[OneNumberDerived.tla](OneNumberDerived.tla)**: a deriver's stream, with holes, to two slots, one of which moves in beside the other. Its check `CanFinish` fails on a stall.

A `.cfg` file is one **bound**: how many writes, copies, lives and leader changes a run may have. A comment marks each line that holds a rule: `@rule` for the new form, `@keeps` for a rule that stayed.

All 22 safety bounds pass, and the three reach bounds reach their goal. They go up to 3 writes, 3 copies, 2 leader changes, and 2 client or 3 deriver lives, never all at once, and to 25 million states. Of the [planted mistakes](results/mutants.md), 27 of 28 on the form's rules are caught, 9 of 9 on the kept rules, and 8 of 9 on other lines. The bar was 85 %.

## What it found that still binds

- **Read the mark at the log end, not from committed entries.** Otherwise a write lands twice (mistake m05).
- **Keep a mark for each slot, not for each group.** Otherwise a slot that moves in beside another stalls or loses an output (d06).
- **A new life names 0 before its first write** (`stream-numbers.3`). Naming the old life's last number can stall it for ever (d11).
- **A slot move carries the marks and the kept answers.** The floors only bound memory (x01).
- **"Send in order" is not a safety rule.** It only saves a refused round trip (m18, the one not caught).
- **`client-sessions.1`, `.7` and `.14` are all needed** while some refusals stay outside the log (k01 to k03). Logging every refusal would remove them, but then a flood of forbidden writes fills the log, so that was rejected.

## What is not checked

- **A stalled client.** Only the deriver's model has a stall check, so a repeat that never gets its answer is not caught (c02). [models/call-stream](../../models/call-stream/README.md) has a stall check on the same take rule, and calls (`stream-numbers.12` to `.16`).
- **Once names.** The model is still owed, on slice 3's track. Until it runs, `caller-keys.10` and `.11` stay.
- **A lapse not yet committed, or applied late.** [models/client](../../models/client/README.md) has it.
- **Two lives of a deriver at once, its joins and the log's cut.** [models/derive](../../models/derive/README.md) has them.
- **The one-commit slot move.** Here a move is a fence, then an open. [models/slot-move](../../models/slot-move/README.md) has the other.
- **Real Raft, epochs and unclean recovery.** A group here is a log, a commit point and a tail.
- **The biggest mix.** `deep-all.cfg` did not finish in an hour, so `run.sh` leaves it out.

## How to run it, and how to read it

This is half of gate 11 ([kernel DESIGN](../../crates/kernel/DESIGN.md) 5.4), run by hand: `tools/gates.mjs` has no row for it. The other half is models/call-stream's required runs. It needs Java, and Python 3 for [mutate.py](mutate.py), which plants the mistakes of [mutants.txt](mutants.txt). Give the jar's full path. From this folder:

    TLA_JAR=/path/tla2tools.jar ./run.sh                # 18 bounds, about 35 minutes
    TLA_JAR=/path/tla2tools.jar ./run.sh big            # all 25, about two hours
    TLA_JAR=/path/tla2tools.jar ./run.sh big d-lives    # only the bounds named
    TLA_JAR=/path/tla2tools.jar ./run.sh mutants [id]   # plant the mistakes; rewrites results/mutants.*

Each bound prints one line, `ok` or `WRONG`, with what it got and what it should get. A safety bound must say `pass`. A reach bound (`reach`, `reachdoor`, `d-reach`) must say `violated`: it claims that the goal is never reached. The last line is `ok p5`, or `FAILED p5` with exit 1.

- **Compare the counts by eye.** A safety bound's distinct states should equal its line in [results/runs.txt](results/runs.txt), unless the model changed. A reach bound's count varies.
- **A name it does not know runs nothing and still prints `ok p5`.** So does a big bound named without `big`. Look for the bound's own line.
- **With a wrong jar, `mutants` calls every mistake caught** and writes that over the kept results. A path that is not full does the same. "The model stops with an error" beside a mistake is this, not a catch.
