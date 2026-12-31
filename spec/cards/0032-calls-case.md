# Question 32. How is P4's calls case made, now that a resource with methods takes no plain write?

**Answered 2026-12-31 (see the end); open from 2026-12-31.** Yours under V5-40: the form of a speed bar's case. V5-109 makes a server refuse a client's plain write to a resource with methods. P4's batch line (V5-42, [SHELL](../SHELL.md) 5.5) is read in three cases, and one sent 1 in 10 writes as a method call among plain writes to the same resource. That mix cannot be made now, so the case was not run.

When it was due, and what waited: before the laptop next reads P4. Nothing else waited on it.

## The question

**A (recommended): 1 in 10 writes a call, on a second resource.** Nine in ten writes stay plain, to `orders`; the calls go to a second resource, the one with the method. The case for it: the main thread runs as much app code a second as before, so the readings compare with the last ones. The case against: two resources on the server, where V5-42's app had one; about an hour to build.

**B: every write a call.** The case for it: it is what an app whose resource has methods does now. The case against: ten times the app code a second, a far harder line, and no reading before it compares.

**C: drop the case.** P4 is judged on the plain case and the running sum. The case against: a looser bar, and nothing then times app code on the main thread.

## Answer

2026-12-31: A, recorded as V5-113 (docs/DECISIONS.md), built as SHELL 5.5 says.
