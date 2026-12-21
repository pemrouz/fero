# Two ways a method could work: what is measured, fixed before anything is built

**A throwaway experiment.** Nothing here is product code, a promise or a gate. V5-43 (a method is
an awaited handler, not a transaction) stands until its owner changes it. Written 2026-12-21, on
v5 `bd680dfb`, before any code of the experiment. A number below may get stricter after a run,
never looser. A bug found in the prototype is fixed and every run it touched is run again, and
the results page says so.

## The question

Should a method called on a row (or on a partition, the rows under one first key) act as if it
ran alone there?

- **B, as planned (V5-43).** The handler reads committed rows and writes through the planned
  tools: an op with a bound, a guard (`version`, `equals`, `absent`, `present`), `set(fn)` with 8
  tries, and a batch in one partition, all or none. Each write or batch commits on its own.
- **A, a step.** The handler reads the newest judged state of its own partition and its own
  writes. Its writes are kept back until it returns. Then they go to the leader's judge as one
  list, with the versions of all it read. If one of those has changed, nothing is written and the
  handler runs again. If the handler throws, nothing is written. A step writes only in its own
  partition, and may not wait for anything outside.

A has two dials, tried where they matter: **line** (calls to one partition run one after the
other at the leader) or **free** (they run side by side and clash); and what a read gives,
**newest** (judged, maybe not yet committed) or **committed** rows.

A third way is run as a control: **line only**, calls one after the other with no check at all.

## Built on the real core

Three real servers, the real kernel, journal, links and client, on one 4-core cloud box. The
kernel's judge, the line and the server's run code are changed on this branch. What the full API
plans and v5 does not have yet is stubbed in the shape its page gives (spec/SURFACE.md 2.1, 2.5,
2.6). Numbers from the box are provisional; only the ratio between the two forms, run in turn on
the same binary, is read.

## The apps

Each app has one version for A and, for B, a **careful** one (the best use of the planned tools
we can write) and a **plain** one (read, decide, write, as a newcomer would).

| app | the rule | what B has for it |
|---|---|---|
| stock | never sell below zero; the sum of answers equals what left the stock | an op with a bound |
| claim | a job has one owner at a time; a field and a counter change together | `set(fn)` on the row |
| rooms | bookings of any length never overlap; each booking is its own row | a guard row every booking changes, in a batch |
| order | an order's head, its lines and the day's total land together or not at all; a bad line refuses the whole | a batch |
| slow | a price lookup outside takes 20 ms, then stock is taken | the lookup, then an op |
| pay | an order is charged once at an outside service | the outbox, in both forms |

## What is measured

1. **Broken rules.** After each run every row is read back and compared with every answer the
   callers got. Counted: overlaps, oversold, two owners, half-written orders, an answer `ok` whose
   write is missing, a refusal that no state in the log explains.
2. **Speed.** Calls answered a second, 64 callers each waiting for its answer, on one hot
   partition, on 20 and on 1,000; the time a call takes at a fixed 500 calls a second (p50, p99);
   runs of the handler a call; calls given up.
3. **Other writers.** The same with 500 plain writes a second to the same partition.
4. **A slow handler** on a hot row, in both forms.
5. **A big partition**: a method that reads 5,000 rows while they change.
6. **Crashes.** The leader killed under load, 10 times an app. For `pay`: the leader, or the
   worker, stopped at each step (before the change is saved; before the outbox row; before the
   outside call; after it and before its result is saved; after that), 10 times each, with a fake
   service that checks keys and one that does not. Counted: charges made twice, charges lost.
7. **How easily an author gets it wrong.** Eight coding agents a form each get the same task and
   a guide of the same length for their form only, and write the first five apps' methods. They are told
   the rules, and that many callers call at once. They are not told what the hidden check does.
   Counted: methods that break a rule in the race runs, and lines written.
8. **Cost.** Lines added by each form past what both need; rules it would add to the ledger; what
   changes in the pages.

## How it is read

- **Safe**: a form with its right code breaks no rule in any run. One break that comes from the
  form, not from a bug of the prototype, and the form is out.
- **Fast enough**: A answers at least half of B's calls a second on the hot partition, at least
  0.8 of them on 1,000 partitions, and its p99 at 500 a second is at most 1.5 times B's; each read
  against B's careful version, the middle of three runs, on stock, claim, rooms and order.
- **Harder to get wrong**: B's authors break a rule in at least 1 method in 10, and A's in at most
  half of that share.
- **No caller left hanging**: with slow handlers, a big partition and other writers, every call
  ends with an answer or a refusal that says what to do.

A is recommended if all four hold for it. If A is safe and leaves no caller hanging but misses
one of the other two, both numbers go to the owner with no recommendation hidden in the words. If
A is not safe, or leaves callers hanging, B stays.

## Added before the first author ran (nothing above changed)

- The authors are eight agents a form, the same middle-size model for both, each on its own with
  `authors/task.md` and its form's guide (`authors/guide-step.md`, 668 words; `authors/guide-plain.md`,
  679 words). They write one file and cannot try it on a database; they are asked to read it through
  once more against the rules.
- The guide for B tells its reader outright how to keep a rule over many rows (a shared row, changed
  by every such write in the same batch, on its version). That is the best B can be told.
- One **method** in the count is one app of one author, 40 a form. It **breaks a rule** when the
  check of any of its runs finds one: 64 callers on one partition for 3 seconds with 500 other
  writes a second, and the same with the leader killed. A method that does not work (it answers
  calls it should take with errors, or never) is counted apart and shown beside.

## Added while the authors' races ran, with 33 of 80 done and none broken

This one is asked after a look at results, so it is **not part of the decision above** and is shown
apart. The plain guide tells its authors outright how to keep a rule over many rows. Eight more
authors, the same model, get the same guide without that one paragraph
(`authors/guide-plain-short.md`) and the `rooms` part of the task alone. Counted as before: how many
of the eight let bookings overlap. It asks how much of the plain form's safety rests on its reader
having been told.
