# The stream behind a call

How it came to be: [the page before 2026-12-23](https://github.com/pemrouz/fero/blob/06104b4d/models/call-stream/README.md).

## The question

A method call goes up to JavaScript, and its handler's writes come down later. A plain write that the same writer sent behind the call is judged in Rust at once. So when does the call's number count in its writer's stream, and what keeps the writer's own order (A-10) with each ask applied at most once?

**The verdict: `kag-c0`** ([V5-44](../../docs/DECISIONS.md)). The kernel logs the call's number when it takes the call. While a run of that call is live, the leader refuses a later ask of the same writer to the same partition with `retry`, and the writer sends it again. The rules are `stream-numbers.12` to `.16`, `route-forward.3` and `methods.13`. Since V5-112 only a write is refused so, and a call behind a call is taken: [Calls that act alone](#calls-that-act-alone).

How sure it is:

- TLC walked every state of 21 small worlds: one process, and at most five asks, two copies of an ask, two leader changes and one lost link. `kag-c0` keeps every required property there. On the first 13 a writer's order also holds after an `unknown`.
- [models/leader-path](../leader-path/README.md) ran the same form, with the kernel's own code, over the real Raft port, on seeds.
- The model catches 37 of its 50 one-line mistakes (74 %). DEV-03 asks 85 %. V5-45 accepts that for this model alone: "DEV-03 not met, accepted".

**A change at a `stream-numbers` marker** runs the 30 [required runs](#the-required-runs) below, and the two models of [probes/p5](../../probes/p5/README.md). That is gate 11 ([kernel DESIGN](../../crates/kernel/DESIGN.md) 5.4).

## Words

- An **ask** is a plain write or a call. A **writer** is a client's session, a server's own code, or one run of a handler. A **stream** is one writer's asks to one slot, numbered 1, 2, 3. A **partition** is a row or a room. A slot holds many.
- The **high mark** is the highest number taken from a stream, read at the leader's log end. Each copy of an ask names its own number and the **number before** it. The leader takes it only if `before <= high mark < number`. Else it is a **repeat** or it is refused `gap`.
- A **run** is one start of a call's handler, in one leader's term. It is **live** until its handler ends, and **stale** once the leader changed. A **hand-in** is a write the handler makes to a slot of its own group. A **run stream** holds the other asks a run makes.
- A **hole** is a number that will never be in the log. **Rechain**: after a call is told `unknown`, its number is a hole, and the writer's next ask names the number before it. A **resend run** instead sends the call once more with its old number, which the product never does.
- A **definite answer** is `ok`, `threw` or a final refusal, so not `gap` or `retry`. `unknown` and `skipped` are not definite.
- `busy` in the model's text is the kernel's `retry`.
- `W` is the model's one process. `p` and `q` are two partitions of one slot. `g0` is that slot's group, and `g1` is another.

## What is modelled

One group with a log and leader changes, and `g1`, which takes only handlers' writes and never changes leader. A change keeps any prefix of the uncommitted tail, and a dropped tail may come back. The leader's memory (live runs, kept answers) is lost at each change. A stale run's handler goes on, since nothing stops it.

The first 13 worlds. Their constants are in [configs.py](configs.py).

| World | `W`'s asks, in order (script) | Faults (a change is of the leader) |
|---|---|---|
| `core` | a call on `p` that writes `p` twice; a write to `p` (`CP`) | none |
| `crash` | `CP` | 2 changes |
| `dup` | `CP`, each ask in up to two copies | 1 change; a write forwarded twice |
| `loss` | a write, a call and a write, all on `p` (`PCP`) | 1 change; a lost link; refusals outside the log |
| `revive` | `PCP` | as `loss`, with 2 changes |
| `retry` | `CP`; a call told `unknown` is made again as a new ask | 1 change; a lost link |
| `part` | a call on `p`, a write to `p`, a write to `q` (`CPPq`) | 1 change; a lost link |
| `pipe` | two calls on `p`, made together (`CC`) | 1 change |
| `nest` | a call on `p` whose handler awaits a call on `p` (`Nest`) | 1 change |
| `nest-pipe` | the same beside another call on `p` (`NestPipe`) | 1 change |
| `nest-cross` | calls on `p` and `q`, each awaiting a call on the other's partition (`NestCross`) | 1 change |
| `chain` | a call on `p` awaits one on `q`, which awaits one on `p` (`Chain`) | 1 change |
| `other` | a call that writes `p` and a row of `g1`; a write to `p` (`CO`) | 1 change |

The rows above `O1Def` are the **safety set**: a break of any drops a form.

| Property | What it says |
|---|---|
| `Once`, `InOrder`, `SlotSeq` | no number of a stream commits twice; numbers rise in log order and skip only holes; the slot's positions are 1, 2, 3 |
| `OneRun`, `OneRunPerNumber` | one run at most of a call, or of each number of a retried call, has a committed record in its group |
| `OkTrue` | an `ok` rests on committed records: the write's own, or every one of a run that made every step |
| `NoFalseSkip` | an ask told `skipped` has its number in the committed log, and no live run |
| `NoStuck`, `CanFinish` | a state where nothing can move is a finished one; from every judged state, steps with no fault can finish (the live runs) |
| `DoorTrue`, `DoorRests` | a write refused outside the log is not in it; the log that refusal was judged on still stands |
| `NoFalseSkipOwn`, `OkOwnNumber`, `NoLostOk` | a skip has the ask's own record behind it; an `ok` comes from a run of the call's current number; a call whose run ended and committed is not told `skipped` |
| `O1Def` (required) | per writer and partition: if the first of two asks has a definite answer, all its changes come before the second's |
| `O1All` (recorded) | the same whatever the answer, so after `unknown` too |
| `O1Await` (recorded) | what a handler writes after an awaited call comes after that call's changes |
| `OtherOnce` (recorded) | a call's writes to another group come from one run |

## The candidates

A form's name is its kernel side and its client side. `C0` sends each ask at once. `C1` holds a later ask in the client until the writer's earlier call to that partition is answered. Every form passed the safety set with rechain. Cost: the extra copies and commits of two writes behind a call ([models/leader-path](../leader-path/README.md), "What it found that still binds").

| Form | The call's number counts | A later ask of its writer meanwhile | Own rules | Cost | Why it lost |
|---|---|---|---|---|---|
| **`kag-c0`** | when taken | refused `retry` for that partition; asks numbered after it are then refused `gap` | 2 | 12 | **taken** |
| `ka-c1` | when taken | waits in the client | 2 | 3 | First by the ranking fixed before the run. After `unknown` the order breaks (`O1All`, 4 worlds): a lost link ends the client's wait while the run goes on, so a later write told `ok` can be overwritten. The order would rest on every client, and the frame promise (`write-surface.13`) would change |
| `kbg-c0` | at the call's end | refused `gap`, for the whole slot | 2, or 3 | 10 | Keeps the order after `unknown` only with a third rule, which ends a run once a later ask has passed it. Holds back the whole slot, and drains slowly under load |
| `kah-c0` | when taken | held in Rust | 3 | | The order of `kag-c0`, plus asks held in memory and a rule to drop them at a lost leadership |
| `kbh-c0` | at the end | held in Rust | 4 | | `kbg-c0` and holding |
| `kbg-c1`, `kbh-c1` | at the end | waits in the client | 3 and 5 | | The kernel side already keeps the order |
| `ka-c0` | when taken | nothing | 0 | 0 | Breaks `O1Def` on 10 of 13 worlds: the write behind the call lands before the call's own writes. |

All four forms that count the number at the end (`kb...`) also run a call twice if it is ever sent again with its number.

**Two rules were not shown needed, so they are not written** (D12): the table of running calls (a second copy of a running call waits for its answer) and the reading of a call's `skipped` as `unknown`. `route-forward.3` stands in their place. **As built** means both are off, as in the kernel and the client. **As run** means both are on.

## What it found that still binds

- **The refusal must test the writer, not only the partition** (`stream-numbers.16`). With the partition alone, a call a handler awaits is refused behind the run that waits for it, for ever (mistake m27).
- **A run's asks need a stream of their own** (`stream-numbers.15`). In the session's stream they stall behind the calls of the code that called them (s13). Letting through the asks made inside the waiting call's own handler still stalls beside a second call (s09).
- **So order is by writer.** A run's asks keep their own order. They are not ordered with its caller's, but an awaited call's changes do come first. So `O1Def` judges no pair on `nest`, `nest-cross` and `chain`.
- **A retry is a new ask, made when its call is told `unknown`, with a new number** (`methods.13`). Read as the same ask sent again, it broke `O1Def` in every form.
- **A call told `unknown` is never sent again with its old number** (`stream-numbers.14`). As built, such a copy gets a false `ok`: `OkTrue` fails on all three resend runs. With the two rules above on, `kag-c0` passes them. Even then the call's write to another group can land twice (`OtherOnce`, every form).
- **A relay that hears nothing answers `unknown`, never `retry`** (`route-forward.3`). As built, a `retry` there ends in a false `ok` too (s17).
- **A copy refused `gap` or `retry` names its number before afresh.** It must be free to go again once that number has changed, even when nothing at the leader has, or the writer stalls.
- **A model that judges answers wants `DoorTrue`, `NoFalseSkipOwn`, `OkOwnNumber` and `NoLostOk`.** Without them real harms went unseen.

## What is not modelled

- Rows, guards and real Raft: the runs beside a plain model and the full-stack world have them (kernel DESIGN 5.3, [server DESIGN](../../server/DESIGN.md) 5). Here every taken write applies, and no handler throws.
- Two servers' sessions: the full-stack world has them.
- Restarts, session lapses, slot moves and floors: probes/p5 checks them on the same take rule. Every answer is kept here.
- Once names, and a root call, which has no slot and so no stream.
- That a call which acts alone may run again, and what it reads: the plain model the kernel runs beside has both ([STEPS](../../spec/STEPS.md) 6).
- An answer as a message. The model reads answers from shared state, so it cannot show a deposed leader still answering (left open by V5-45).

**Owed, by the step that first sends a call again with its old number:** the two unwritten rules (V5-45 item 3), and with them the resend runs `kag-c0r-rs-crash`, `-rs-loss` and `-rs-other` passing. Code with both rules on is the frame as run, so its accepted rate is 67.3 % (35 of 52), and the record must say so. Nothing else is owed here.

## Calls that act alone

A method called on a row acts alone there (V5-69): its writes land together, with its end, and the calls of a partition run one after another, in the order they were taken. **The question** (V5-112): may a call then be taken while an earlier one of its writer to its partition is live?

The form is `kags-c0b`: `kag-c0b`, but `Alone` lands all a call's writes in one step, once no earlier call to its partition is live, and `Busy` refuses only a write. It runs on the worlds whose calls write their own partition alone, 12 of the 21, and on four more:

| World | `W`'s asks, in order | Faults |
|---|---|---|
| `ccp` | two calls and a write, all on `p` (`CCP`) | 1 change |
| `ccp-loss` | `CCP` | 1 change; a lost link; refusals outside the log |
| `ccc` | three calls on `p`, the first writing it twice (`CCC`) | 1 change |
| `ccc-crash` | `CCC` | 2 changes |

**The reading, written before the run.** The rule may change only if each of the 16 worlds passes every safety property and `O1Def`, its three live runs end `live`, and `r-turns` is reached: a call taken while an earlier one of its writer to its partition is live. And two mistakes must each break `O1Def`: `Turns` false on `ccp` (the calls of a partition run in any order), and `Busy` false on `core` (a write is taken behind a live call).

**What came out: the rule changed.** All 32 runs `pass`, the three live runs end `live`, and `r-turns` is reached ([results/runs.txt](results/runs.txt), its last lines; the largest world is `loss-c2`, 235,681 states). Each mistake, planted by hand in a copy of the model, breaks `O1Def`, on `ccp` and on `core`, and no safety property there. `kag-c0b`'s 30 required runs hold the counts they had before the change.

## Planted mistakes

[mutants.txt](mutants.txt) holds each mistake, listed by hand, as a change of one marked line. A mark is `@rule` or `@keeps` with a ledger id, or `new:<name>` for a rule the ledger did not hold then. A mistake counts as caught only by a property that holds in that run with nothing planted (E13).

The named plants, which must all be caught, and s17, a probe that shows its rule is needed:

| Id | The mistake | Rule, and its mark | Caught as built by |
|---|---|---|---|
| s01 | after `unknown` the call's number is not a hole | `stream-numbers.14`, `new:number.rechain` | `NoStuck`, `pipe` |
| s02 | the number before is one too far back | the same | `NoFalseSkip`, `loss` |
| s03 | the call's number is in memory only, with no take record | `stream-numbers.5`, `new:call.take` | `InOrder`, `core` |
| s04 | a hand-in carries its call's number | `stream-numbers.12`, `new:hand.stream` | `OkTrue`, `core` |
| s05 | a retry reuses the call's number | `methods.13`, `new:retry.number` | `OkTrue`, `retry`; as run, `CanFinish`, `retry-live` |
| s07 | a later leader judges a stale run's hand-ins | `stream-numbers.13`, `new:hand.late` | `O1Def`, `loss` |
| s09 | no run stream, but asks made in the waiting call's handler pass | `stream-numbers.15`, `new:run.stream` | `NoStuck`, `nest-pipe` |
| s10 | a repeat is answered before its record commits | `stream-numbers.8` | `OkTrue`, `other`; as run, `NoFalseSkip`, `rs-crash` |
| s13 | no run stream at all | `stream-numbers.15`, `new:run.stream` | `NoStuck`, `nest` |
| s14 | the slot leader's numbers start again each term | `stream-numbers.12`, `new:hand.stream` | `Once`, `pipe` |
| s15 | a call answers before its records commit | `writer-judging.10` | `OkTrue`, `core` |
| s17 | a relay lets a taken call be sent again | `route-forward.3`, marked `route-forward.1` | `OkTrue`, `dup` |
| s19 | no refusal while the call runs | `stream-numbers.16`, `new:call.busy` | `O1Def`, `core` |

s06 and s18 switch off the two unwritten rules. s08, s11, s12 and s20 are for forms not taken.

## The owed run

The run of the one-line mistakes (m01 to m70) on `kag-c0`, which V5-44 asked for. The scripts cite its five parts as sections 1 to 5.

### 1. What is judged

`kag-c0` runs under two names. **`kag-c0b`, as built, is the judged one**: 21 worlds with rechain, an `O1Def` run of each, and 4 live runs. `kag-c0r`, as run, adds the 3 resend runs. The pass lines are 43 of 50 and 45 of 52. Plain `kag-c0` is the older name: as run, on the first 13 worlds alone.

- A mistake on a line the frame switches off does not apply: m34 and m64 as built. Equivalent mistakes count in.
- As built the rows of s05 and s10 also accept `OkTrue`, and no ask may be told `skipped`: `r-skip` and the `n-skipped` checks must stay unreached.
- m45 is caught by a direct check: `DoorRests` reads almost the guard itself.

### 2. The five properties

`DoorTrue`, `NoFalseSkipOwn`, `OkOwnNumber`, `NoLostOk` and `DoorRests` run in every safety run of both names. `NoLostOk` cannot fire as built.

### 3. The eight new worlds

- `wnest`, `wnx`, `wnest-crash` and `wnx-crash`: `Nest` and `NestCross` after a write to `p`, so that a call and the call it awaits hold different numbers. Equal numbers hid m27's stall.
- `loss-dup`, `revive-dup`, `loss-c2` and `retry-c2`: `loss`, `revive` and `retry` with a write forwarded twice or with two copies.

### 4. The answer to a write

A write's `ok` answers its latest copy only (`client-sessions.1`, in `AnswerWrite`). m69 and m70 drop its two guards.

### 5. The result

A pair not run in the time counts as not caught; all ran. As built 37 of 50 are caught; as run 35 of 52, or 41 with the resend runs. The 13 misses as built, each explained in [misses.txt](misses.txt) under `kag-c0b`:

| Class | Mistakes | What it means for the code |
|---|---|---|
| equivalent | m13, m14, m63 | no state tells them apart |
| acts, no harm seen | m26, m54, m69, m70 | one more send, a longer wait, or a true `ok` for an older copy |
| dead in slice 1's frame | m30, m60, m61, m62 | they need a second copy of a taken call at a leader, which never comes under rechain (L7). A step that resends wakes them |
| dead on these worlds | m04, m32 | **harms this model cannot show**: a run's ask to another group in the session's stream, and a repeat with no record answered `ok`. They need `W`'s own asks to `g1`, and floors |

## How to run it again

It needs Java, Python 3 and `tla2tools.jar` (1.8.0 works).

### The required runs

For `kag-c0` as built (`kag-c0b`): every safety property on the first 13 worlds, `O1Def` on the same 13, and the 4 live runs. About 3 minutes on 4 cores.

```sh
cd models/call-stream
export TLA_JAR=<the full path of tla2tools.jar>
WORLDS="core crash dup loss revive retry part pipe nest nest-pipe nest-cross chain other"
./run.sh only $(for w in $WORLDS; do echo kag-c0b-$w kag-c0b-o1def-$w; done) \
  kag-c0b-live kag-c0b-nest-live kag-c0b-chain-live kag-c0b-retry-live |
  tee /dev/stderr | grep -cE ': (pass|live) \('      # must print 30
```

**Read the word after the name, not the `ok`.** 26 lines must say `pass` and 4 must say `live`. A line's `ok`, the last line `ok call-stream` and exit status 0 do not say that a property held: a broken order prints `ok CallStream kag-c0b-o1def-core: violated (want record); ... O1Def fails`. The script skips a name it does not know, in silence. A break is a finding against the rule: never change the property to pass. TLC's trace is in `target/work/<name>/out.txt`.

**The model does not read the Rust.** So first change the line of `CallStream.tla` that carries the rule's mark, then run. The code itself is held by `sim-run` (kernel DESIGN 5.3, 5.4).

### The rest

| Command | What it does |
|---|---|
| `./run.sh kag-c0b` | All but the one-line mistakes: run it when the model changes. The 8 new worlds must pass too, and no line may start `WRONG`: a plant not caught does. The 3 resend runs fail `OkTrue`, and `rs-other-once` fails `OtherOnce`: that is right |
| `./run.sh kag-c0r` | The same as run. Here the 3 resend runs must pass |
| `PICK=kag-c0b ./run.sh mutants [id...]` | The one-line mistakes, about an hour, or the ones named. It reads what holds with nothing planted from `results/runs.txt`, and from `results/base.json` first if that is there. So after a change to the model delete `base.json` and run `./run.sh kag-c0b` |
| `python3 mutate.py --check` | Each mistake still plants and parses. Run it when a marked line changes |

[run.sh](run.sh)'s head lists the rest: `trace`, the big bounds, `JOBS`, `WORKERS`, `LIMIT` and `WORK`. A bare `./run.sh` runs all eight forms. Every run adds a line to `results/runs.txt` and writes `*.cfg` and `runs.list` here. None of it needs committing.

## Files

| File | What it is |
|---|---|
| [CallStream.tla](CallStream.tla) | the model and its properties; the forms are constants |
| [CallStreamLive.tla](CallStreamLive.tla), [agef.py](agef.py) | the live runs |
| [CallStreamReach.tla](CallStreamReach.tla) | the reach checks: each property's premise does occur |
| [configs.py](configs.py) | the forms, the worlds and each run's wanted end |
| [run.sh](run.sh), [mutate.py](mutate.py) | the runners: the worlds, the planted mistakes |
| [mutants.txt](mutants.txt), [misses.txt](misses.txt) | the mistakes, and why each uncaught one was missed |
| [results/runs.txt](results/runs.txt) | a line for each run, which mutate.py reads |

The other results are in git: `git show 06104b4d:models/call-stream/results/`.
