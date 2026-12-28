# Top-down sketches: what they found

The top-down track (V5-65, question 4): small throwaway sketches of how finished parts would be used, on today's code, each ending in asks of named slices. Sketch code stays out of this repo. An ask that moves a promise, a bar, a byte shape or a budget is a card; the rest go into the named slice's page as the builder's. The track stops if two sketches in a row find nothing.

## 1. The debugger over the first example's recordings (2026-12-20)

**What ran.** The first example's check, at `87e3ecb9`, with its servers' dirs kept: three servers, one client, 296 orders, the leader of `orders/0` killed at order 64 and started again. Then `io`'s example `trace` on the three dirs (`ok trace: 3 servers, 4 lives, 0 gaps`: every life replays the same), and `world/view.ts --real` on its output, for the first write, for a write the killed leader sealed, and for one after the restart *(checked)*. Each step took under a second. The viewer counts servers from 0 and the check from 1; this page uses the viewer's numbers. The sketch's question: is what the recorder keeps enough for a debugger that lists every write by its log position, steps through it, and replays it (OPS-04's recordings half, slice 4)?

**What held.** One write's hops line up by identity across three servers and two lives of one server: each copy of the ask, the forward to the leader, the seal, each copy's commit and apply, the answer, and the restarted server's catch-up. A write is named by its slot and number (the client's first write: slot 2885, number 1), the same on every copy *(checked)*.

**Asks.**
1. **Slice 1, the client (the builder's).** The client's first write, its lease in `#sessions`, reached the three servers as 1,247 copies in the 342 ms before group 1 had a leader to seal it; later writes' copies came about 200 ms apart *(checked: the viewer's lines)*. The cause, *(reasoned from the code, not run)*: off the line, a copy refused `retry` or `no-leader` goes again after the answer's `retryAfter`, or at once when it carries none (`client/src/attempts.ts`, `#again`), and the kernel's refusal carries none; on the line it waits 50 ms (spec/SHELL.md 2.8, pick 13). Give a real link's copy a wait too, and pin it with a row. *Done 2026-12-20* (client/DESIGN.md 2.4, "The wait after not now" and its "as built"; `de044d97` to `1e5d243e`): off the line, such a copy now waits 50 ms, or goes at once when the client learns a new leader of its group, and a row over a real socket pins it. Counted by attempt on each real link, the first write went out 801 and 1,999 times before *(two runs)* and 11 and 7 times after.
2. **Slice 4, the recordings half (the builder's).** A server killed by `SIGKILL` loses its tape's last buffer, under 64 KiB, by design (spec/SHELL.md 2.9). Here that hid the seal and the disk write of the last writes the killed leader sealed (link 2's write 27 among them), so `view.ts --check --real` fails on the run (`its ask: no batch proposed holds it`), though the other copies hold their commit and apply *(checked)*. The debugger marks such hops "lost with the crash", fills in what the other copies saw, and goes on. *Taken by* [DEBUGGER.md](DEBUGGER.md) 4.
3. **Slice 7, the live half (the builder's).** A live attach cannot simply follow the tapes: the kernel thread hands its buffer to the tape writer only once it holds 64 KiB (spec/SHELL.md 2.9, R10), so a live view lags by as long as 64 KiB of input takes, about a second at this example's load and far longer on a quiet server *(a guess)*. Two ways: hand the buffer on a time bound as well (say every 100 ms), which also bounds what a crash loses (ask 2); or give the live view its own feed through the door. Settle it on slice 7's page, or earlier if ask 2 wants the bound.
4. **Slice 4 (the builder's).** Hop times come from each server's own clock, so across servers a cause can show after its effect: server 0 shows the first write committed at 607 ms, 1 ms before server 1, the leader, sealed it at 608 ms *(checked)*. The debugger orders hops by identity and cause, as the viewer does, and shows each time against its own server's clock; it never sorts two servers' hops by time alone. *Taken by* [DEBUGGER.md](DEBUGGER.md) 3.
5. **Slice 4 (the builder's).** The version a user sees is per partition, and each order here is its own partition, so most orders read version `11`. "Every write by its log position" lists by group and index, or by slot and number as the viewer does, with the user's key and version beside each, and a search by them. *Taken by* [DEBUGGER.md](DEBUGGER.md) 2.

## 2. Two ways a method could work (2026-12-21)

**What ran.** A throwaway of both forms of a method on the real core at `bd680dfb`: three servers, the kernel, journal, links and client, on one 4-core cloud box, so only the ratio between the forms is read. *The step*: a method called on a partition reads the log end, and its writes land with its answer only if nothing it read has changed, else it runs again. *The plan* (V5-43 item 3): each write lands on its own, and the author uses ops, guards, `set(fn)` and a batch. Six small apps in each form (stock, a claimed job, room bookings, an order with its lines, a slow lookup, a charge at an outside service), the bars and counts fixed on a page before any code. The code is kept outside this branch.

**The four bars, for the step.** Safe: held, no rule broken in 75 timed runs, 50 leader kills and 40 methods written by coding agents. Fast enough: held, 0.90 to 3.36 of the plan's calls a second on one busy partition (bar 0.5), 0.89 to 1.21 on 1,000 (bar 0.8), a p99 of 0.52 to 0.95 of the plan's at 500 calls a second (bar 1.5) *(measured, provisional)*. No caller left waiting: held. Harder to get wrong: **missed**, since it asked that the plan's authors break at least 1 method in 10, and they broke 0 of 40. So the bars named no winner.

**What else held** *(each measured, provisional)*.
- The plan's careful code is as safe in the same runs. It gave up, after 8 tries, on 13 % of calls on a busy room and 5 % of claims beside 500 other writes a second.
- A writer that does not know the row the plan's rule rests on: in 300 aimed tries it let 267 overlapping bookings in, and the step let in none. Those tries never met the step's own gap, since the other booking was always stored before the step read. A harder set of 1,600, run on 2026-12-22, did: 628 for the plan, none for the step with 285 clashes caught, and 198 for the step with its check off.
- The step's check is needed. With its steps one after another and no check, one run lost 532 restocks. Its line is needed for speed: without it a busy room answered about a fifth as many calls a second. So are reads at the log end: with committed reads 4 calls in 10 gave up.
- A step that read 5,000 rows beside 500 other writes a second gave up on 29 of 109 calls, and on none of 130 once it held its partition's slot from its fourth try. The plan's gave up on 44 of 93.
- The outbox lost no charge in 1,000 orders over five crash points. It charged twice only where the outside service checks no keys. A charge made inside the method went wrong in both forms: the plan's charged twice, and the step was refused after its request had left.
- The agents' five methods took 104 lines in the step's form and 142 in the plan's, on average.

**Asks.**
1. **The owner's: which form.** *Answered 2026-12-22:* the step, for a method on a row or a partition (V5-69, [card 0023](cards/0023-methods-act-alone.md)).
2. **Slice 4 (the builder's).** What made the step fast enough: steps that share one line call, reads asked in one turn sharing one, a line by partition, and a smaller round after a clash. *Taken by* [SURFACE.md](SURFACE.md) 2.17.
3. **Slice 4 (the builder's).** A partition's last change needs a number of its own: a call's take moves its slot's sequence, so a check on that sequence fails every step whose partition gets another call. *Taken by* SURFACE 2.17 and its section 3 item 11.
4. **Slice 6 (the builder's).** A helper for the outbox's worker belongs with the libraries. *Told on* SURFACE 2.17.
5. **Not tried:** a call sent again after its leader is lost, the laptop, and a model of the step. The model comes before the step's code (SURFACE 5.2).

## 3. The debugger over running servers (2026-12-28)

**What ran.** Three real servers at `535f6b32` on one 4-core cloud box, four shared kernel threads each beside the front's, and the throwaway of methods that act alone (section 2) for its steps. The question: what must the core or the recording give a debugger that it does not? Every number is *(measured, provisional)*. The code is kept outside this branch.

**Calls run again.**
- Held to its own order of events, a real call replays: 500 of 550 in one run, and 970 of 1,066 in another whose leader was killed and started again. The 146 others are all of one method, which writes `Date.now()`. Held to the main thread's turns, as `world/calls.ts` does, 342 of the 550 did.
- Each of the 1,470, saved as a file of its own and run in a new process with no recording, does the same. A file is about 0.8 KB, 5.5 KB at most, and a run takes 2.5 ms. With one line of the handlers changed, 292 of them differ, and are named.
- Methods that act alone: all 52,457 tries of two runs replay, each try alone, their checks byte for byte, 8,912 of them tries after a clash. One planted `<=` for `<` in a handler shows as 805 tries that differ.

**A running server read from outside.**
- Its folder read every 50 ms from another process, at 22,000 calls a second over the three: 22,017 calls a second with it and 22,384 without, inside the run's own swing, and the same p99; 3 to 6 % of a core for all three; a tick seen 23 ms late at the median and 181 ms at most.
- The list of writes made from the journals' rows alone, with no replay, equals the early tool's: 3,670 lines of 3,670, and 8,624 of 8,624 with the kill. It took a record held by two copies as committed. A million records took 3 s.
- `io`'s example `trace` run on the folders of running servers replays 13 threads of 15. The other two name a journal row not yet whole *(reasoned)*, which it takes for damage.

**What a recording holds.**
- An idle server writes 11 to 14 KiB a second, so 1 GiB is about a day. At 7,000 calls a second a server it writes 0.9 to 6 MB a second, so 3 to 20 minutes.
- Fast zstd makes it 3 times smaller idle and 6 times busy, at about 450 MB a second.
- What the main thread was given, kept too, would add 1 to 41 % to a server's tapes, about 18 % on most.
- A call that throws where nothing catches it is not on the tape its server leaves, if it throws within the last 200 ms. With the server stopped on the process's `exit`, it was there in both runs tried.
- Every user of the machine could read a server's folder, which holds all rows, the seed and the index key.

**Asks.**
1. **Slice 4 (the builder's).** Calls need nothing new on the tape. *Taken by* [SURFACE.md](SURFACE.md) 2.14, [debug/DESIGN.md](../debug/DESIGN.md) 2.4.
2. **Slice 4 (the builder's).** Hand the tape over when the process exits on an error nothing catches: *done 2026-12-28* ([SHELL.md](SHELL.md) 2.8). Whether such an error should end the server is the owner's ([SURFACE.md](SURFACE.md) 7.3 item 30).
3. **Slice 4 (the builder's), a bug.** A handler that waits for something outside fero on a quiet server is answered only at the main thread's next wake: a 20 ms wait took 1,063 to 1,835 ms. *(Reasoned:)* a run's write or its end made outside a turn asks for no turn. *Done 2026-12-28* ([SHELL.md](SHELL.md) 2.8).
4. **Slice 7 (the builder's).** No feed for a live attach, which ask 3 of section 1 left open: the files are enough, now that a quiet thread hands its tape on by time. *Taken by* debug/DESIGN 2.6 and 2.7.
5. **Before the first release (the builder's).** A server that has run past its window cannot be replayed. *Taken by* [RECORDER.md](RECORDER.md) 2.13.
6. **The builder's.** The folder is its owner's alone: *done 2026-12-28* ([SHELL.md](SHELL.md) 2.4). Each life names the code it ran: *told* to slice 2's step ([HEAL.md](HEAL.md) 2.14).
