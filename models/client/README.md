# The client model: two resources on one link

A model study for slice 1. No product code. It follows the shape of [probes/p5](../../probes/p5/README.md) and [models/founding](../founding/README.md): a TLA+ model, one `.cfg` per bound, `run.sh`, planted mistakes in `mutants.txt`, results in `results/`.

Each claim below is marked: *(counted)* from the ledger or the record, *(checked)* by the model checker on every reachable state at the stated bounds, *(measured)* a time or a state count from a run here, or *(reasoned)* argued and not run.

**In short** *(checked, measured 2026-12-14)*: the design as built holds. On every bound each safety property and `NoStuck` holds, on `main` over 71,390,919 states; each reach goal is reached; 33 of 33 planted mistakes are caught, and the 3 probes are not. So two resources can share one link in slice 1, and SHAPES question 26 can close as its draft answers it (Results).

## The question

spec/slices.json owes slice 1 a client model with three parts: a stall check, a session lapse that has not committed, and two resources on one link. This folder holds the third part, [OneLink.tla](OneLink.tla). The other two are owed by later steps (the lapse before the client's C7, the server's S5b).

Two resources on one link is SHAPES question 26: where the resource check and the method table ride. The draft's answer: on a resource's first `ASK` on a link, and on its answer (SHAPES 7.5 fields 4 and 12). In slice 1 a hint goes before a first `SUB`, and no check rides a `SUB`. A client's path already has two resources on one link (SHAPES names `orders` and the deriver's `totals`; `#sessions` shares the link too, client/DESIGN.md 2.2 step 4), so the question must close before that path is built on. The client page (client/DESIGN.md 6) makes it a gate: the model must pass before the client's C6 merges. If it fails, each resource gets its own link, and only the client's C3, C4's open and `flow`'s F1 change; the server page (3) adds that only Node's answer site could move.

## The world

- **One client, two resources** `a` and `b`, one session. Each resource has one open, `W` writes and one subscription (a `SUB` of the whole resource).
- **Two servers**, `s1` and `s2`. The client has one link at a time, first to `s1`; when it is lost, the next goes to the other server, up to `Drops` losses. A link is in order and loses nothing until it is lost; then both directions are emptied.
- **What each server holds** is picked at the start: any subset of the two resources each. A server that does not hold a resource fails its check (`wrong-cluster`); in slice 1 only a test script makes one fail *(reasoned: SHAPES 7.5 field 4)*, so the model lets every case happen.
- **Who leads** each resource's writes is picked at the start, among the servers that hold it. A write that reaches the other server is forwarded once to the leader on the member link, and its answer comes back the same way; the member link does not fail here. A write is answered when it commits, at some later step, so the answers on a link come back in any order, as Node's do. *(Amended after the review: the first model answered a write the linked server led when it read it, so answers came out of order only through relays.)*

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
3. A hint is answered at once. A write is answered when it commits: by this server when it leads, through the reply's tag, else forwarded with a relay entry; either keeps the resource and whether field 12 is owed. A relayed answer goes to the client's link if it is still up; a lost link ends its entries with no answer.
4. A `SUB` of a resource the server holds gets a picture (`SNAP`); one it does not hold, an `END`, which the model takes as a stop (`flow` answers `END retry` there, and the client goes elsewhere). No `SUB` reaches that branch here, since none goes before its check passed on its link (probe `x03`).

Lines marked `\* @rule <id>` hold the rules. An id that starts `line:` marks a line with no ledger id of its own; the slice-2 records `soft-directory.8` and `soft-directory.13` say the same of a later check, and slice 1 holds them in reading.

## The properties, fixed before the first run

| Name | What it says |
|---|---|
| `CheckFirst` | on each link, the first message of each resource that a server reads is an `ASK` carrying that resource's check (client/DESIGN.md 2.2: "The first frame for a resource on a new link carries the check, always in an `ASK`") |
| `SubAfterAnswer` | a server reads a resource's `SUB` on a link only after it sent, on that link, an answer that passed that resource's check (2.2: "the `SUB` held until its `ANSWER`") |
| `TrueCheck` | a check passes only on a server that holds the resource |
| `OwnId` | the id the client holds for a resource is that resource's, and every `ASK` and `SUB` names its own resource in field 3 (`soft-directory.13`'s reading). *Amended after the review:* the second half is checked on each message the server reads; at first only the id held was, so a message that named the other resource's id passed |
| `OwnAnswer` | an answer is taken by the ask it answers, of its own resource |
| `OwnPicture` | a subscription is live only by a `SNAP` answering its own `SUB` |
| `OwnFault` | a refusal, a failed open or a stopped subscription comes only from a server that does not hold that resource, and ends only what waited on that resource (2.2: "the open, ask or selection waiting on it ends with it") |
| `Matched` | no answer or picture reaches the client naming nothing out on its link |
| `NoStuck` | the stall check: a state where no step of the design can run (no step but a lost link) is settled: each open answered or failed; each write of an answered open answered; each subscription of an answered open live on the present link or stopped; nothing of a failed open ever sent; nothing in flight |

Variables and fields marked as the model's own (the resource a message is truly about; the resources whose check the linked server read, or passed and answered, on the link; the resources the client took a refusal for; the names of the properties a step broke and of the reach goals it met) are read only by these properties, never by a client or server step. A property about a message, an answer or a picture is checked by the step that takes it, which adds the property's name to `broke` when it breaks it, so TLC does not keep every order of past messages as a state of its own. *(Amended after the review: the refusals taken and the resource each picture answered were kept as sets and maps at first, which held states apart that differ only in their past; checked at the step, the same mistakes are caught, and `small` shrank from 177,737 states to 61,079.)* The safety bounds check under a `VIEW` without the reach goals, which no step and no safety property reads.

**Reach checks.** Each says "the goal is never reached", and TLC must find it violated, so a model that does nothing cannot pass:

| Name | The goal |
|---|---|
| `ReachBoth` | after a lost link, both subscriptions are live on the next link |
| `ReachRelayed` | the client takes field 12 from a relayed answer to a write *(amended after the review: at first, the server's relay entry owed it, which a mistake that dropped field 12 still reached)* |
| `ReachWriteCheck` | on a later link, a resource's check rides a write, not a hint |
| `ReachOneFails` | one resource's open fails while the other's subscription is live |
| `ReachWriteKnown` | on a later link, a write's answer is the first to tell the client its resource's check passed there, so its `SUB` needs no hint *(added after the review: nothing else showed what field 12 on a write's answer is for)* |

The state graph has no cycle: every step but a lost link takes a message or moves a state forward, and lost links are bounded *(reasoned)*. So `NoStuck` on every state means every run ends settled, and no fairness check is needed.

## Bounds

| Bound | `W` | `Drops` | Kind |
|---|---|---|---|
| `small` | 1 | 1 | safety and `NoStuck` |
| `deep` | 1 | 2 | safety and `NoStuck` *(added after the first runs)* |
| `mid` | 2 | 1 | safety and `NoStuck` *(added after the first runs)* |
| `main` | 2 | 2 | safety and `NoStuck` |
| `reach` | 1 | 1 | the reach checks, each must be violated |

*Added after the first runs:* `deep` and `mid` lie inside `main`'s world (a run of either is a run of `main` that makes fewer writes or loses its link fewer times), so they add no state `main` lacks. They let a planted mistake that `small` misses be caught in minutes, where `main` takes a quarter of an hour on four threads. No bound was dropped or narrowed.

The two resources are alike in the world and in every property, so TLC checks one state of each pair that differ only by swapping them (`SYMMETRY`). A planted mistake that treats the two unlike would make that unsound, so each such mistake picks "the other resource", which stays alike.

## Planted mistakes

`mutants.txt` plants one-line mistakes on the marked lines, each in a copy of the model, run on `small`, then `deep`, `mid` and `main` until one catches it. A mistake is caught when a safety property or `NoStuck` fails, or when a reach goal can no longer be reached. An id that starts with `x` is a probe: a change the design says is harmless, which should not be caught; its note says why. The bar is DEV-03's: at least 85 % of the mistakes that are not probes caught. *(Amended after the first runs: a probe runs on `small` and `deep` only, since one that is not caught must explore each whole bound, and `mid` and `main` take minutes to an hour; probes are not counted in the bar.)*

## What would fail the gate

A safety property or `NoStuck` failing on the design as built, at either bound. Then the finding goes back before any code changes (client/DESIGN.md 6: a link per resource; only C3, C4's open and F1 change).

## Results

*(measured, 2026-12-14, on the cloud box, 4 cores, TLC 1.8.0; the lines are in [results/runs.txt](results/runs.txt).)*

| Bound | Result | Distinct states | Depth | Time |
|---|---|---|---|---|
| `small` | pass | 61,079 | 26 | 3 s |
| `deep` | pass | 144,928 | 27 | 4 s |
| `mid` | pass | 26,812,251 | 34 | 4 min 52 s, 4 threads |
| `main` | pass | 71,390,919 | 35 | 14 min 41 s, 4 threads |
| the five reach checks | each goal reached | 1,032 to 15,652 | 7 to 14 | 1 s or less each |

Planted mistakes: 33 of 33 caught, against DEV-03's 85 %, and the 3 probes not caught ([results/mutants.md](results/mutants.md)). 29 are caught on `small`, `m23` on `deep`, `m31` on `mid`, and `m28` and `m29` because the goal of `reach-relayed` can no longer be reached; none needed `main`.

*Before the review:* the first model passed `main` at 69,642,042 states, depth 43. The review found two holes in what it checked: field 3 of an ask was never compared with the resource it names, and no goal reached field 12 on a write's answer. Each was closed (`OwnId` and `ReachRelayed` amended, `ReachWriteKnown` added, mistakes `m28` to `m33`), writes were answered at commit, and every bound was run again; the table is that model's.

**What it means.** Nothing in the design changes: one link to a server carries every resource, each resource's check is kept on the link (`link.checked`, `link.known`), and asks and `SUB`s are numbered per link, as the client builds them. SHAPES question 26 can close for slice 1 with its draft answer; that edit is SHAPES's own. The model's other two parts, the stall check and the lapse, are still owed (The question).

## What the model leaves out

- The session lapse, this folder's next part. `#sessions`' own rule, that its failed check fails every open not yet told (client.ts `#hintAnswer`): `OwnFault` as worded would not hold for it, but no handle, so no write and no `SUB`, exists before an open is told (index.ts), so nothing of the other resource is ended *(reasoned)*.
- Field 12 on an answer of any code but `wrong-cluster` (`moved`, `no-leader`, `unknown`; route.rs, relay.rs), which the client takes on any code: here only `done` carries it. A call, which carries the check like a write but which Node drops with no answer until the server's S7.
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

---

# The lapse part: a session lapse that has not committed

The model's second part, owed before the client's C7 (client/DESIGN.md 6): [Lapse.tla](Lapse.tla). Everything in this section down to "Results of the lapse part" was written before the model's code and before its first run.

## The question

The client page (2.7) says: a `conflict` on a renew means the leader wrote the lapse; each open ask of the old session is then told `unknown`, the client takes a new session, and "no leader takes a lapsed session's attempt, so none lands late". The server page (2.12) writes the lapse as an entry of `#sessions`, and feeds each other group the lapse only when its server's copy of `#sessions` applies that entry. The kernel's page (2.6) has an answer that rests on an uncommitted batch wait for its commit, and answers it `unknown` when the leader loses. Three things can go wrong between them, and the model holds each:

- **A lapse that has not committed.** A leader of `#sessions` writes a lapse, then loses before it commits. Does anyone act on it: a client that drops a live session, or a group that answers `unknown` for it?
- **A lapse applied late.** A copy of `#sessions` that lags, or that restarted and has not yet replayed the lapse, feeds its groups late (the server page's 7.1 risk 5). Can a group led there take an attempt of a session whose lapse has committed, or one the client was already told was `unknown`?
- **The same, across leader changes** of `#sessions` and of the group, with copies of an ask in flight while the client moves on.

If the design fails here, the server page names the change: a group's leader waits for `#sessions`' commit before it takes a session's attempt (2.12, "Gates"; a kernel change). The client page says the same: "if not, the server page's step changes, not the client's".

## The world

- **One client** with up to `Lives` sessions, one after another. Each session's first ask to `#sessions` is its register (a plain write of its lease row), then up to `R` renews, one out at a time. The client makes `W` writes to one data group `G`, each in the session live when it is made. The register need not be answered before a write goes: the page does not say a write waits for it.
- **Servers** `Srv`. Each holds a copy of `#sessions` and of `G`. Raft is abstract: each group has one leader, a log and a commit point. A leader change (at most `Changes` in all) keeps the committed entries and any prefix of the rest; every answer that waited at the old leader is answered `unknown` (`writer-judging.3`).
- **Each server's copy of `#sessions`** has applied a prefix of the committed log, and applies one more entry a step, at any pace. A server restart (at most `Restarts` in all) sets its applied point to any value not above where it was: it replays from its journal, which may know less of the commit. What the copy has applied is what it has fed its groups: a session whose lapse lies in a server's applied prefix is lapsed for that server's copy of `G`.
- **Messages.** Each copy of an ask is in flight until the leader of its group, whoever that is when it arrives, reads it (the linked server's forward is not modelled), or until it is lost. Answers come back in any order and may be lost. The client may send a copy of any open ask again at any time, with at most `Copies` copies of one ask in flight: its timers and a lost link are not modelled apart.
- **Time is not modelled.** The lapse writer may lapse a session whose row it holds at any step: it stands for every timing that lets it, a client paused, a renew delayed, clocks off. A session of the last life never lapses, which bounds the lives. A failure found here is read for whether its trace needs a timing the timed design rules out; a copy of `#sessions` that lags, or an ask in flight, for as long as a lease is possible in a real network, so neither is ruled out by the lease's times.

## The rules, as designed

**The client** (client/DESIGN.md 2.4 and 2.7; C7 is not built, so these are the page's):

1. At a session's start it sends its register; when the register or a renew is answered `done`, it sends the next renew, up to `R`.
2. A renew answered `unknown` goes again with the same number. A write answered `unknown` goes again with the same number. A write answered `done` is done.
3. A renew answered `conflict`: each open write of the session is told `unknown`, final; the client takes the next session and sends its register. The old session's asks are never sent again; an answer to one is dropped.

**`#sessions`** (server/DESIGN.md 2.12; the kernel's DESIGN 2.6 and 2.7):

1. The leader judges each copy on its log end. A copy of an ask already in the log end is a repeat, answered `done` once its entry commits. A register is written. A renew is written while the session's row is at the log end (it was registered and not lapsed), else refused `conflict`, an answer that rests on the log end as it stood and is given once that has committed.
2. The lapse writer, on the leader: a lapse of a session whose row is at the log end, written as an entry.
3. Each answer waits for the commit it rests on, and goes out from the leader that judged it, if it still leads; at a leader change each is answered `unknown`.

**The group `G`** (server/DESIGN.md 2.12 item 5; the kernel's DESIGN, "A lapse committed in `#sessions`"):

1. The leader takes a copy of a write unless it is a repeat (in its log end: answered `done` once its entry commits) or its session is lapsed for its server's copy (answered `unknown` at once).
2. When a server's copy applies a session's lapse while that server leads `G`, each answer of that session's writes waiting there is answered `unknown`. The entries stay in the log.
3. A taken write is answered `done` once its entry commits, by the leader that took it, if it still leads.

Lines marked `\* @rule <id>` hold the rules, as in the first part.

## The properties, fixed before the first run

Each is checked at the step that could break it, as in the first part; the step adds its name to `broke`.

| Name | What it says | Where it comes from |
|---|---|---|
| `ConflictCommitted` | the client takes a renew's `conflict` only when that session's lapse has committed in `#sessions` | client/DESIGN.md 2.7; `client-sessions.9` on `#sessions` |
| `UnknownCommitted` | `G` answers a write `unknown` for its session's lapse only when that lapse has committed | `client-sessions.9` |
| `NoTakeAfterLapse` | once a session's lapse has committed, `G` takes none of its writes | `client-sessions.5`, as the kernel's page reads it ("takes none of its later ones") |
| `NoTakeAfterTold` | `G` takes no write after the client told it `unknown` at its session's lapse | client/DESIGN.md 2.7: "none lands late" |
| `NoCommitAfterLapse` | no write of a session commits in `G` after that session's lapse has committed | `client-sessions.5` as its text reads ("applies ... only while its session has not lapsed", "no write ... outlives its session"); the server page's monitor `after-lapse` ("no attempt commits after its session's lapse") |
| `OnceEach` | no write is in `G`'s committed log twice | `stream-numbers` (a check that the model's repeats work) |

"After" is the world's order of steps. `NoCommitAfterLapse` is the ledger's text read as written, so it is the strictest; the other two of the three read it at the take.

No stall check here: the client's timers make the state graph cyclic, and the stall check is the model's own part, owed by the server's S5b (spec/slices.json).

**Reach checks**, each "the goal is never reached", which TLC must find violated:

| Name | The goal |
|---|---|
| `ReachLapseLost` | a lapse was written and lost at a leader change, and a later renew of that session is `done` |
| `ReachNewLife` | the client took a `conflict`, and a write of its next session is `done` |
| `ReachFedUnknown` | `G` answered a write `unknown` because its server's copy had applied the lapse |
| `ReachReplay` | a server's copy restarted below a lapse it had applied |
| `ReachRenewUnknown` | a renew answered `unknown` at a leader change was later `done` |

## Bounds

| Bound | `Srv` | `W` | `R` | `Lives` | `Changes` | `Restarts` | `Copies` |
|---|---|---|---|---|---|---|---|
| `lapse-small` | 2 | 1 | 1 | 2 | 1 | 1 | 1 |
| `lapse-main` | 2 | 2 | 2 | 2 | 2 | 1 | 2 |
| `lapse-reach` | 2 | 1 | 1 | 2 | 1 | 1 | 1 |

A third server adds no case here: with Raft abstract, two servers already give a leader of `G` whose copy of `#sessions` lags. If `lapse-main` takes more than an hour on four threads, it is cut by `Copies` first and the cut is said beside the result.

## Planted mistakes, and the bar

`lapse-mutants.txt` plants one-line mistakes of DEV-10 (d)'s kinds on the marked lines, run on `lapse-small`, then `lapse-main`, then the reach checks. The bar is V5-46's: the hand list, equivalent pairs counted in, caught at 85 % of all pairs, rounded up; a pair is caught only when a property that holds with nothing planted fails, or a goal can no longer be reached. B's figure is shown beside it: a pair not caught is set aside as equivalent only when TLC's state graph of it, dumped on both bounds, is the same as the unplanted model's. No fallback is named (E1): a miss goes to the owner as a card.

A property that fails on the model as designed catches nothing, since a pair counts only by a property that holds unplanted; if one fails, the plants are counted over the others, and the failure comes first.

## What a failure means

A safety property that fails on the model as designed is a finding about the design, not the model. Its shortest trace is read and written here. The change goes on the server page (2.12) before any code, as the client page says, and the model is run again whole with the same properties. If the change touches what a user is told about a write after a lapse, or a rule's text, it goes to the owner as a card first.

## After the first run: the change the pages named, and a fix to try

*Written after the first runs of the design as built (below, "Results of the lapse part") and before any run of what this section adds.*

The first runs found `NoTakeAfterLapse`, `NoTakeAfterTold` and `NoCommitAfterLapse` false on the design. So, as the pages say, the model runs the server page's named change, and then a fix, each as a value of a new constant `Fence`:

- `"none"`: the design as written.
- `"read"`: the change the server page names (2.12, "Gates"): `G`'s leader holds a session's write, reads `#sessions`' commit point, and judges the write once its server's copy has applied that far.
- `"group"`: a fix to try. Each group writes a session's lapse into its own log, as an entry, the first time its leader reads a write of that session once its server's copy has applied the lapse. From that entry on, every leader of the group refuses the session's writes by its own log, `lapsed`, once the entry has committed. A repeat is judged before the lapse, as any repeat. At a `conflict`, the client tells no write `unknown`: each open write of the old session stays open, goes again, and ends at its group's own answer, `done` or `lapsed`. The next session starts at once, as before. This changes what a user is told after a lapse, a `lapsed` refusal where the pages say `unknown`, so it is the owner's (V5-40), and it goes to the owner as a card whatever it gives.

For `"group"`, one property more, fixed now: `ToldNeverLands`, a write told `lapsed` is never in `G`'s committed log, before or after it was told; and one reach goal, `ReachRefused`, a write told `lapsed`. Its `told` is the writes told `lapsed`; for the other two values it is the writes told `unknown` at a lapse, as before. `NoCommitAfterLapse` and `NoTakeAfterLapse` are still checked for `"group"`, as written.

To keep the state space within reach, an answer its client can only drop is not sent: one to an ask the client has moved past, and an `unknown` to a write, which leaves the write open to go again as its timer does. This was changed after the first run of `lapse-small`, which passed two million states in its first minute; it changes no step of a client or a server, nor what any property reads.

## Results of the lapse part

*(checked and measured, 2026-12-14, on the cloud box, 4 cores, TLC 1.8.0; `lapse-small`, each property run alone so that one that fails does not hide the others.)*

**In short: the design as written fails, and the fix the server page named does not mend it.** A lapse that has not committed is safe. A lapse applied late is not: a group can take a write of a session whose lapse has committed, even one its client was already told was `unknown`. The fix to try holds on the smallest bound. Which way to go is the owner's: [card 0015](../../spec/cards/0015-session-lapse-writes.md). The client's C7 and the server's S5b wait on it.

| Property | `"none"`, as written | `"read"`, the page's change | `"group"`, the fix to try |
|---|---|---|---|
| `TypeOK` | holds | | holds |
| `ConflictCommitted` | holds | | holds |
| `UnknownCommitted` | holds | | holds |
| `OnceEach` | holds | | holds |
| `NoTakeAfterLapse` | **fails**, 9 states | **fails**, 10 states | fails, as it may (below) |
| `NoTakeAfterTold` | **fails**, 13 states | **fails**, 14 states | holds |
| `NoCommitAfterLapse` | **fails**, 10 states | **fails**, 11 states | fails, as it may (below) |
| `ToldNeverLands` | | | holds |
| states, depth | 926,968, 39 | | 16,290,816, 50 (14 min, 4 threads) |

Each reach goal is reached in each value it applies to (1 to 18 steps): `ReachLapseLost`, `ReachNewLife`, `ReachFedUnknown`, `ReachReplay` and `ReachRenewUnknown` in all three, `ReachRefused` in `"group"`. The `"read"` column ran only the three properties that fail; the fix was framed from what they show.

**The trace of `NoTakeAfterTold`, as written** (13 states). The client makes a write, and a copy goes towards `G`, whose leader is the other server. The register commits; the lapse writer lapses the session, and that commits. The client's renew meets `conflict`; the client tells the write `unknown` and takes its next session. Then `G`'s leader, whose copy of `#sessions` has applied nothing yet, reads the copy that was in flight all along, and takes it. The write lands after its client was told it might not.

**With the page's change** (14 states), `G`'s leader reads `#sessions`' commit point when the copy comes, before the lapse has committed. The lapse commits, the client is told, and once `G`'s server has applied up to the point it read, it takes the write. The wait only narrows the window.

**What the fix holds, and what it does not.** In `"group"`, a group whose copy has not applied the lapse still takes the session's writes (`NoTakeAfterLapse` fails), and such a write may commit after the lapse (`NoCommitAfterLapse` fails). That is the point of the fix: the client is told each such write `done`, and a write told `lapsed` never lands. `client-sessions.5`'s text, read at the commit, holds in none of the three; the card says what would keep it and why it is not offered.

**Not run yet:** `lapse-main` and the planted mistakes. Both run on the model of the option the owner picks, since that model differs from these; the bar stays as written above.

## Before `lapse-main` and the planted mistakes

*Written after the owner chose `"group"` ([V5-54](../../docs/DECISIONS.md)), and before any run this section names.*

- **`"group"` no longer waits for a read of `#sessions`.** The fence line held each copy of a write for a read of `#sessions`' commit point under every value but `"none"`, so the runs of `"group"` above also had the server page's change. V5-54 does not have it: the group's own log decides what a client is told. From here `"group"` judges a copy at once, and only `"read"` holds it. `lapse-small` runs again on it; the figure above stays as what it measured. The wait comes back as the probe `x01`, which must not be caught.
- **Two properties more**, each checked at its step as the others are. They were added on reading the planted list: every other property reads `G`, so a mistake on `#sessions`' side or in the client's renews could only be caught by a reach goal.

  | Name | What it says | Where it comes from |
  |---|---|---|
  | `RenewCommitted` | the client counts its register or a renew done only when that ask's entry has committed in `#sessions` | `writer-judging` (an answer rests on its commit); server/DESIGN.md 2.12 |
  | `SessOnce` | no entry is in `#sessions`' committed log twice: no ask written twice, no session lapsed twice | `stream-numbers`, as `OnceEach` for `G`; `presence-rows.2` (a lapse needs the row) |

- **What the safety bounds check** is the properties that hold on `"group"`: `TypeOK`, `ConflictCommitted`, `UnknownCommitted`, `NoTakeAfterTold`, `OnceEach`, `ToldNeverLands`, `RenewCommitted` and `SessOnce`. `NoTakeAfterLapse` and `NoCommitAfterLapse` fail on it, as they may (above); `lapse-may-group.cfg` checks that they still do, and they catch no plant.
- **The reach checks run on `"group"`.** Their configurations were written with `"none"`; `run.sh` and `mutate.py` set `"group"` as they copy them.
- **The planted list** is `lapse-mutants.txt`: 20 mistakes and 1 probe. Its head says how they were made and which marked lines have none. The bar stays as written: 85 % of 20, rounded up, is 17.
- **The order of runs**, for cost: each mistake runs on `lapse-small`, then the reach checks, then `lapse-main`, and stops at the first catch. The written order put `lapse-main` before the reach checks; a mistake is caught or not the same in either order, and the reach checks take seconds where `lapse-main` may take an hour. A probe skips `lapse-main`.
- **Equivalent pairs, for B's figure**: a pair not caught has its state graph dumped on `lapse-small`, and on `lapse-main` if that bound ends within its hour, and compared with the unplanted model's.
- **`lapse-main`'s cut, and the plants' cap** (*written after `lapse-main` passed its hour at `Copies` 2, and before the plants run*). As the bounds say, `lapse-main` is cut by `Copies`, to 1, and the cut is said beside its result. If it does not end within its hour at `Copies` 1 either, its result is said as the states it searched with no fault, not as a pass. In the plants' runs `lapse-main` runs at `Copies` 1 with a cap of 20 minutes a plant (`LIMIT` 1200), so that a plant no bound catches does not hold the box for an hour: a plant it does not catch within the cap is not caught. A shorter cap can only lower the count.

## Results on V5-54's design

*(checked and measured, 2026-12-15, on the cloud box, 4 cores, TLC 1.8.0, `"group"` as V5-54 chose it, with no read of `#sessions`.)*

**In short: every property that holds on `"group"` holds on each bound run, and each goal is reached. The planted mistakes miss their bar: 16 of 20 caught, against 17** ([card 0016](../../spec/cards/0016-lapse-plants-bar.md)).

| Run | Result |
|---|---|
| `lapse-small-group` | the eight properties hold; 99,630 states, depth 41, 32 s |
| `lapse-may-group` | `NoTakeAfterLapse` fails, as it may, in 9 steps |
| the reach checks | each goal reached: `ReachRenewUnknown` in 9 steps, `ReachReplay` 10, `ReachFedUnknown` 11, `ReachLapseLost` 12, `ReachRefused` 13, `ReachNewLife` 16 |
| `lapse-reach-nomajority` | `ReachNoMajority` reached in 6 steps: a write told `done` while `#sessions` has committed nothing (`LapseMajority.tla`, the `#sessions` majority question; it runs with `run.sh lapse`) |
| `lapse-main-group`, `Copies` 2 | no fault in its hour: 101,150,137 states, 37,349,978 still to search |
| `lapse-main-group`, `Copies` 1 (the cut) | no fault in 109,961,976 states, when the box restarted about 35 minutes in; said as states searched, not as a pass |

**The planted mistakes** (`results/lapse-mutants.md`). 16 of 20 caught, 80 %, against the bar of 17; the probe `x01`, the wait for a read of `#sessions`, is not caught, as it must not be. Not caught: `m04` and `m05`, a renew's answer matched to the wrong ask (an older session's, an older renew's); `m13`, every waiting answer of `#sessions` sent at a commit; and `m06`, the last renew sent again after its answer.

**B's figure**: 16 of 17, 94 %. `m04`, `m05` and `m13` give the same state graph as the model on `lapse-small`, and `lapse-main` does not end within its hour, so they are set aside as equivalent there. The graphs were not dumped and compared, as written: at 100,000 states a dump is large, so each was checked in a way that shows the same thing, one run of the unplanted model with an invariant that, in every state it reaches, the planted line gives what the line as written gives (`LapseSame.tla`: `E04`, `E05` and `E13` each hold). For `m06` that invariant, `E06`, fails in 8 states, so its graph differs. Each of the three needs two answers in flight at once, two copies of an ask or two asks waiting in `#sessions`, which `lapse-small` cannot hold.

**The second reading, at two copies** ([card 0016](../../spec/cards/0016-lapse-plants-bar.md), option A, [V5-56](../../docs/DECISIONS.md); *checked, 2026-12-15, on the cloud box, 4 cores, TLC 1.8.0*). The four not caught ran again with `lapse-main-group` as the bound was first written, `Copies` 2, each up to an hour (`LIMIT` 3600). The model, the list and `mutate.py` are those above; only the bound's `Copies` and the cap differ. **16 of 20 again: none of the four is caught.**

| id | `lapse-small-group` | the reach checks | `lapse-main-group`, `Copies` 2 |
|---|---|---|---|
| `m04` | the properties hold, 34 s | each goal reached | no fault in its hour (3,606 s) |
| `m05` | the properties hold, 34 s | each goal reached | no fault in its hour (3,606 s) |
| `m06` | the properties hold, 33 s | each goal reached | no fault in its hour (3,606 s) |
| `m13` | the properties hold, 46 s | each goal reached | no fault in its hour (3,607 s) |

The run was made the same day, before the owner's answer, as option A wrote it, and it is the one recorded: it was not run a second time. `results/lapse-mutants-copies2.json` holds its runs; `results/lapse-mutants.*` stay the first reading. The bar is not met on the second reading either, so the card's question stands again.

**Accepted for slice 1a** ([V5-57](../../docs/DECISIONS.md), card 0016's option B). The owner accepted 16 of 20 for slice 1a: the bar of 17 stays missed, with the four and why each was not caught as above, and B's figure, 16 of 17, beside it. A later step that widens the model owes the reading again.
