# What the change-flow sketch found

**Throwaway sketch, 2026-12-20, on v5 at `87e3ecb9`.** The flow: someone (a person or an agent) changes a method's code; every recorded call is run again against the old code and the new; the calls whose answers or writes differ are listed. How it runs, and its stand-ins, are in [README.md](README.md). Every timed number here is from the cloud box and provisional. Each finding ends in one ask of a named stage. None changes a rule, a budget, a bar or a byte shape: an ask that would goes to the owner as a card first.

## What it did

*In the test world* (`diff.ts`, `methods` seeds 1 to 20, *measured*): 995 recorded calls of seven methods. With the old code, all 995 replay the same, byte for byte, in about 7 s (7 ms a call). Then six changes, each replayed on the record alone and then with the stand-ins:

| Change | What it does | Calls that differ: record alone | with the stand-ins |
|---|---|---|---|
| `same-refactor` | `twice` written another way | 0 | 0 |
| `twice-plus-two` | `twice` steps by 2 | 94, a write's value; answers the same | 94 |
| `stamp-refuses-odd` | `stamp` refuses an odd value | 160 `stamp` | 317: also 61 `relay`, 59 `chain`, 37 `fan` |
| `twice-audit-row` | `twice` also writes an audit row and waits | 95: 93 never end | 95: 91 end as before, on an assumed `done` |
| `stamp-reads-row` | `stamp` reads its row first | 321: every `stamp` refused `bad-arg` | 614 |
| `stamp-uses-clock` | `stamp` answers with the time | 321 | 614, and never settles |

*On a real run* (`real/run.ts`, *measured*): three servers on loopback and a client that calls a `place` method on `orders` 60 times. All 60 replay the same with the old code; with a new `place` that refuses an amount past 7, 48 are the same and 12 turn from a value into a refusal, each named with its old and new answer and writes. Again with server 1 killed and started again mid-run (four lives, 80 calls): 80 of 80 the same with the old code, 62 of 80 with the new.

## Findings

1. **The base works today, on a real run too.** *(measured)* The recorder's tapes and slice 1's replay of one call (RECORDER 2.8) already replay a real run's calls against new code, across a killed server, through `io`'s example `trace`. The old code's byte-for-byte match is a sound check, and a pure rewrite shows nothing. RECORDER 2.8 says a live tape's call waits for slice 4's ids; that holds only for calls that read the clock or ids, which these did not. *No ask: keep the replay of one call green as the stages move it.*

2. **A callee's change is hidden from its callers.** *(measured; rests on the callee's-new-end stand-in)* Each call is replayed alone, so a caller is fed its callee's recorded answer. When `stamp` refuses odd values, 160 `stamp` calls differ, but the 157 `relay`, `chain` and `fan` calls that waited on them look the same. The stand-in finds them: it keys a nested call by its stream, number and call id from the recorded ask, feeds its new end to its caller, and runs again until nothing moves (4 passes). *Ask of the debugger's recordings half (card 0021, question 1; slice 4): replay a call tree, not one call, each callee's new end fed to its caller.*

3. **A call's own asks are matched to it by a guess.** *(measured)* The replay finds which recorded stream is a call's own by the shape of its first asks. Once code changes, it guessed wrong once in 995 calls: on seed 12, a `twice` with a new audit write took a `spread`'s recorded stream, and the `spread` then looked stuck. *Ask of the recorder, before slice 4's half above: record which call opened each run stream (the hand-in could name it), so the replay never guesses.*

4. **A new write needs a judge.** *(measured; rests on the assumed-`done` stand-in)* A change that writes more waits forever on the record alone: 93 of 95 changed calls never end. Answered `done` by assumption, 91 end as before. The true answer (done, refused by a rule, a conflict) needs a judge on the rows as they were: a fork. *Ask of the hosted stage (card 0021, question 2), which brings forks: a fork that judges the new code's asks. And of slice 4, which brings app rules (`app-judging.1` to `.4`), a cheaper first step to weigh: the replayed kernel judges one extra ask on its rows at that step without applying it (reasoned, not tried).*

5. **Reads in a handler are not built, and the replay cannot serve a new one.** *(measured, then reasoned)* A `stamp` that reads its row is refused `bad-arg` on every call (a handler's `get` is not built), so no change that reads can be tried today. Once built, the replay must answer a read the old code never made. The line view it walks holds only what the old code was given; the replayed kernel holds the rows. *Ask of slice 4 (the read verbs): a handler's reads go through one seam the replay can answer from the replayed rows at that step (`row-store.3`), with the replay stepping the kernel as it walks, not reading a view made before.*

6. **Time and randomness make every call differ.** *(measured)* A `stamp` that reads the process clock differs on all 321 calls, and the stand-in's passes never settle (6, its cap). The diff cannot tell a real change from noise. Slice 4 already plans `ctx.now()` and `ctx.id()` from the recorded input (NOTES, slice 4). *Ask of slice 4: also catch a handler that reads the process clock or a random source (app code is outside the clock lint), and refuse it or name it in the diff.*

7. **A nested call's reason is lost one level up.** *(measured in the replay; the answer's bytes rest on the callee's-new-end stand-in, the path through `server/run.ts` is the product's)* `stamp` throws `odd`; `relay`, which awaits it, ends `threw` with the text `fero: threw (refused)`, and so does `chain` above it. A run's end takes the error's message, and the error a caller gets carries the callee's reason apart from its message. For a code that carries no reason on the wire, such as `bad-arg`, the caller gets none. *Ask of slice 4 (methods on a path and at the root): a nested call's refusal keeps its callee's reason as its cause, so a diff, and a user, can see why.*

8. **The record does not say which code ran.** *(reasoned)* The sketch knows the old code only because it was given it, and the byte-for-byte match proves it after the fact. *Ask of slice 2 (code hashes for rolls, HEAL 2.14): each life records the code hash it ran, in its `node-<E>` or its tape, so a change is always tried against the code that made the record.*

9. **Last week does not fit, and is the wrong shape.** *(measured; provisional)* A real server's tape grew about 21 KiB a second with a call every 100 ms, and about 190 KiB a second with one every 20 ms; peer frames are 77 to 96 % of it. The 1 GiB window (SHELL 2.9) holds about 14 hours at the slower pace and 1.5 hours at the faster. Worse, a call's replay needs its life's tape from the life's start, since the line view comes from replaying Node from its first input; a server up a month needs a month *(reasoned)*. What the call replay reads, the line view, was 1 to 4 % of the tape (2 to 12 KB against 130 to 320 KB). *Ask of slice 6 (TEST-05: a 14-day window of inputs and answers): keep what the main thread took, by time, apart from the tape. And of slice 2 (a snapshot at the start of the history window): make it a point a replay can start a life from.*

10. **Names a person can use, from the package.** *(measured)* The diff names a call as a server, life, link and ask number (`server 2 life 1 link 2 call 3138`), and a real run replays only through `io`'s example `trace`, which is test code that needs cargo. *Ask of slice 7 (OPS-11(b), attempt ids and trace context): put them on the tape, so a diff names the caller's own call. And of the debugger's recordings half (slice 4): ship the real run's replay with the package.*

11. **Cost.** *(measured; provisional)* Each pass replays every call: 7 s for 995. The stand-ins take up to 4 passes (30 s), 6 for the clock. A change to `twice` needs only `twice`'s calls and the calls above them, 106 of 995. *Ask of the agent platform's stage (card 0021, question 3): replay only the changed methods and their callers, each life apart and in parallel, with a speed bar for "replay last week".*

## What did not move

The kernel's replay itself, R5's and R9's checks, every rule and every byte shape: the sketch only reads what they give. The one gap it met in the product is finding 7's lost reason.
