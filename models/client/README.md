# The client model: two resources on one link

A model study for slice 1. No product code. It follows the shape of [probes/p5](../../probes/p5/README.md) and [models/founding](../founding/README.md): a TLA+ model, one `.cfg` per bound, `run.sh`, planted mistakes in `mutants.txt`, results in `results/`.

Each claim below is marked: *(counted)* from the ledger or the record, *(checked)* by the model checker on every reachable state at the stated bounds, *(measured)* a time or a state count from a run here, or *(reasoned)* argued and not run.

## The question

spec/slices.json owes slice 1 a client model with three parts: a stall check, a session lapse that has not committed, and two resources on one link. This folder holds the third part, [OneLink.tla](OneLink.tla). The other two are owed by later steps (the lapse before the client's C7, the server's S5b).

Two resources on one link is SHAPES question 26: where the resource check and the method table ride. The draft's answer: on a resource's first `ASK` on a link, and on its answer (SHAPES 7.5 fields 4 and 12). In slice 1 a hint goes before a first `SUB`, and no check rides a `SUB`. A client's path already has two resources on one link (`orders` and `#sessions`, or the deriver's `totals`), so the question must close before that path is built on. The client page (client/DESIGN.md 6) makes it a gate: the model must pass before the client's C6 merges. If it fails, each resource gets its own link, and only the client's C3, C4's open and `flow`'s F1 change; the server page (3) adds that only Node's answer site could move.

## The world

- **One client, two resources** `a` and `b`, one session. Each resource has one open, `W` writes and one subscription (a `SUB` of the whole resource).
- **Two servers**, `s1` and `s2`. The client has one link at a time, first to `s1`; when it is lost, the next goes to the other server, up to `Drops` losses. A link is in order and loses nothing until it is lost; then both directions are emptied.
- **What each server holds** is picked at the start: any subset of the two resources each. A server that does not hold a resource fails its check (`wrong-cluster`); in slice 1 only a test script makes one fail *(reasoned: SHAPES 7.5 field 4)*, so the model lets every case happen.
- **Who leads** each resource's writes is picked at the start, among the servers that hold it. A write that reaches the other server is forwarded once to the leader on the member link, and its answer comes back the same way; the member link does not fail here.

## The rules, as built

**The client** (client/src/client.ts, link.ts and select.ts, as C4 and C5 built them; client/DESIGN.md 2.2):

1. An open sends one hint with the resource's check. Its `done` brings field 12: the client takes the resource's id from it and marks the resource answered on that link. A refused check fails that open alone.
2. A write waits until its resource is open. Its copy carries the check if no check of its resource has ridden an `ASK` on this link yet (`link.checked`, per resource), else field 3, the id. Its answer may bring field 12, which the client takes as at the open.
3. A subscription waits until its resource is open. It sends its `SUB` only on a link where its resource's check was answered (`link.known`, per resource). Else it sends that link's own hint for its resource, once, and waits for its answer. A refused hint stops that subscription alone.
4. A lost link: the next link starts with no resource checked or answered; every ask out goes again, a subscription goes again, a link's own hint is dropped.
5. Answers are matched to asks by ask number, a `SNAP` or `END` to its subscription by number; both numbers count on the link, across the resources.

**The servers** (server/DESIGN.md 2.x, an ask's steps 1 to 7; `flow`'s `SUB`):

1. An `ASK` with a check: it fails, `wrong-cluster` with no field 12, when the server does not hold the resource named; else the ask goes on, and its answer carries field 12 for that resource, relayed or not.
2. An `ASK` without a check names the resource by field 3; one the server does not hold is `wrong-cluster`.
3. A hint is answered at once. A write is answered at once when this server leads, else forwarded with a relay entry that keeps the resource and whether field 12 is owed. A relayed answer goes to the client's link if it is still up; a lost link ends its entries with no answer.
4. A `SUB` of a resource the server holds gets a picture (`SNAP`); one it does not hold, an `END`.

Lines marked `\* @rule <id>` hold the rules. An id that starts `line:` marks a line with no ledger id of its own; the slice-2 records `soft-directory.8` and `soft-directory.13` say the same of a later check, and slice 1 holds them in reading.

## The properties, fixed before the first run

| Name | What it says |
|---|---|
| `CheckFirst` | on each link, the first message of each resource that a server reads is an `ASK` carrying that resource's check (client/DESIGN.md 2.2: "The first frame for a resource on a new link carries the check, always in an `ASK`") |
| `SubAfterAnswer` | a server reads a resource's `SUB` on a link only after it sent, on that link, an answer that passed that resource's check (2.2: "the `SUB` held until its `ANSWER`") |
| `TrueCheck` | a check passes only on a server that holds the resource |
| `OwnId` | the id the client holds for a resource is that resource's, so every `ASK` and `SUB` names its own resource in field 3 (`soft-directory.13`'s reading) |
| `OwnAnswer` | an answer is taken by the ask it answers, of its own resource |
| `OwnPicture` | a subscription is live only by a `SNAP` answering its own `SUB` |
| `OwnFault` | a refusal, a failed open or a stopped subscription comes only from a server that does not hold that resource, and ends only what waited on that resource (2.2: "the open, ask or selection waiting on it ends with it") |
| `Matched` | no answer or picture reaches the client naming nothing out on its link |
| `NoStuck` | the stall check: a state where no step of the design can run (no step but a lost link) is settled: each open answered or failed; each write of an answered open answered; each subscription of an answered open live on the present link or stopped; nothing of a failed open ever sent; nothing in flight |

Lines and fields marked as the model's own (the resource a message is truly about, the history of what the server read) are read only by these properties, never by a client or server step.

**Reach checks.** Each says "the goal is never reached", and TLC must find it violated, so a model that does nothing cannot pass:

| Name | The goal |
|---|---|
| `ReachBoth` | after a lost link, both subscriptions are live on the next link |
| `ReachRelayed` | a relayed answer brings field 12 |
| `ReachWriteCheck` | on a later link, a resource's check rides a write, not a hint |
| `ReachOneFails` | one resource's open fails while the other's subscription is live |

The state graph has no cycle: every step but a lost link takes a message or moves a state forward, and lost links are bounded *(reasoned)*. So `NoStuck` on every state means every run ends settled, and no fairness check is needed.

## Bounds

| Bound | `W` | `Drops` | Kind |
|---|---|---|---|
| `small` | 1 | 1 | safety and `NoStuck` |
| `main` | 2 | 2 | safety and `NoStuck` |
| `reach` | 1 | 1 | the reach checks, each must be violated |

## Planted mistakes

`mutants.txt` plants one-line mistakes on the marked lines, each in a copy of the model, run on `small` and `main`. A mistake is caught when a safety property or `NoStuck` fails, or when a reach goal can no longer be reached. An id that starts with `x` is a probe: a change the design says is harmless, which should not be caught; its note says why. The bar is DEV-03's: at least 85 % of the mistakes that are not probes caught.

## What would fail the gate

A safety property or `NoStuck` failing on the design as built, at either bound. Then the finding goes back before any code changes (client/DESIGN.md 6: a link per resource; only C3, C4's open and F1 change).

## What the model leaves out

- The session lapse and `#sessions`' own rule that its failed check fails every open waiting on it (client.ts `#hintAnswer`): the lapse is this folder's next part.
- Retry, `no-leader` and `moved`: they send a copy again and do not touch the check *(reasoned: client.ts `#answer`)*. Deadlines and resend timers.
- A frame's bytes, its cap and a link closed by a bad frame: SHAPES question 27 and `links.3`.
- More than one subscription a resource, a partition's selector, `DELTA`s and `END`s for a gap.
- The member link failing, and the leader changing.

## Running it

```sh
export TLA_JAR=<the tools jar>      # tla2tools.jar
sh models/client/run.sh             # the bounds; ends "ok client model"
sh models/client/run.sh mutants     # the planted mistakes; writes results/mutants.md
```
