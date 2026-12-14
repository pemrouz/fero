# Question 15. After a session lapses, what is its client told about its writes in flight?

**Open from 2026-12-14.** One question, yours under V5-40: each way out changes what a user is told about a write after a lapse, or a rule's text, or rests on a new assumption about clocks. Raised by the client model's lapse part ([models/client](../../models/client/README.md), "The lapse part"), which must pass before the client's step C7.

When it is due, and what waits:
- The client's lease (C7), the lapse in the test world (C9), and the server's `#sessions` leader half (S5b) wait on it. Nothing on `v5` waits.
- The client's other steps, the deriver and the server's other steps go on.

Silence is never a yes.

## Background

A **session** is a client's identity for its writes. It lives while the client renews its **lease**, a row in the `#sessions` group. If the client stops renewing for 10 s, the leader of `#sessions` writes the **lapse**, which removes the row. The client page (2.7) then says: the client's next renew is refused, each of its writes still open is told `unknown`, it takes a new session, and "no leader takes a lapsed session's attempt, so none lands late". The ledger says the same (`client-sessions.5`: a group takes a session's write only while its session has not lapsed by a committed entry of `#sessions`, so no write outlives its session).

As designed, each other group learns of a lapse when its own server's copy of `#sessions` applies it (the server page, 2.12).

**What the model found** *(checked: TLA+, every state of the smallest bound)*.
1. **A lapse that has not committed is safe.** No client drops a live session and no group refuses a write because of a lapse a leader wrote and then lost.
2. **A lapse applied late is not.** A server's copy of `#sessions` can lag behind its group's commit: the server is slow, cut off from the group's leader, or has just restarted and not yet replayed the lapse. A group led there takes a write of a session whose lapse has committed. In a trace 13 states long it takes a write after the client was already told `unknown` for it: the write lands late.
3. **The change the server page named for this case does not close it.** There, a group's leader reads `#sessions`' commit point and waits until its copy has applied that far before it takes a session's write. A write read just before the lapse commits is still taken just after, and after its client was told (a trace 14 states long).
4. **The ledger's text cannot hold as written in any option below.** A write taken just before a lapse commits may commit in its group just after. Only a lapse that waits for every group to close the session first would keep it; it is not among the options, since one group out of reach would then stop every lapse.

## Options

### A: each group closes the session in its own log, and the client waits for each write's own answer (recommended)
When a group first meets a write of a session whose lapse its server has applied, it writes the lapse into its own log. From there every leader of that group refuses the session's writes, by its own log. At a lapse the client tells no write `unknown`: each open write is sent again and ends at its group's answer, `done` if it landed, or a new refusal, `lapsed`, if it never will.
- Gain: no write lands after its client was told it did not. A user gets a definite answer for each write, where today they get `unknown`. No clock is trusted. Each group gets a point in its own log where the session ends, which the cleanup of a session's rows needs later.
- Cost: a new refusal code users see (`lapsed`); the old session's writes stay open until their groups answer; `client-sessions.5`'s text changes to say each group ends the session at an entry of its own log; a kernel step (the entry and the judge's check), Node's part, and the client's C7 change. About 2 to 3 days.
- Checked: on the model's smallest bound no write lands after its client was told it did not, on every one of 16,290,816 states ([models/client](../../models/client/README.md), "Results of the lapse part"). Its larger bound and its planted mistakes run once it is chosen.

### B: each group checks the lease's end by its own clock
A group's leader refuses a session's write once its own clock passes the lease's end as its copy of `#sessions` knows it. A copy that lags knows an older end, so it refuses sooner. The lapse writer waits a margin past the end.
- Gain: a user is told `unknown` at a lapse, as the pages say now. A check in the judge, no new entries.
- Cost: it holds only while servers' clocks agree within the margin, a new assumption to write down and to check in a model with time, which this model has not. A write taken just before the lapse may still land just after its client was told `unknown`. About 1 to 2 days, and the timed model.

### C: keep the design, and say what it does
The pages and `client-sessions.5` say that a write told `unknown` at a lapse may still land later.
- Gain: no work.
- Cost: `unknown` after a lapse means "may land at any later time", which app code must handle. Reading the rule this loosely is yours.

## Answer

**A**, the owner's choice, 2026-12-14 ([V5-54](../../docs/DECISIONS.md)). Each group closes a lapsed session in its own log, and at a lapse the client sends each open write again and waits for its group's answer: `done`, or the new refusal `lapsed`. The model's larger bound and its planted mistakes run on this design before C7's code.
