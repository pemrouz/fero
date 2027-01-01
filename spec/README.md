# The spec

These pages steer the build: a change starts here, then goes to the code. [STATUS.md](../STATUS.md) says what is built.

1. The pages:
   - [SYSTEM.md](SYSTEM.md): what fero v5 is, on one screen.
   - [SHAPES.md](SHAPES.md): every shape in bytes.
   - [SURFACE.md](SURFACE.md): what an app calls, and the rules behind it (slice 4). [CONFIG.md](CONFIG.md): what a process reads beside its code, and when a number is a key. [STEPS.md](STEPS.md): a method that acts alone (V5-69). [WORLD.md](WORLD.md): a test world for an app's own tests. [RULES.md](RULES.md): the plan of an app's own check on each write. [LOG.md](LOG.md): the log over a link, A6's frame. [READS.md](READS.md): reads, A7's frame. [METHODS.md](METHODS.md): methods in full, A9's frame. [BROWSER.md](BROWSER.md): a web page as a client, A12's frame. [TYPES.md](TYPES.md): what TypeScript knows of a resource. [GROUPED.md](GROUPED.md): rows in groups, a step's frame. [PAST.md](PAST.md): a row as it was, A13's frame. [DROP.md](DROP.md): removing a table, A14's frame. [CLUSTER.md](CLUSTER.md): what an app sees of the servers, and [MEMORY.md](MEMORY.md): what a process may hold, A10's frames.
   - [SHELL.md](SHELL.md): the server's process: files, sockets, threads, the addon.
   - [ROWSTORE.md](ROWSTORE.md): how a server's row store keeps its rows.
   - [HEAL.md](HEAL.md): groups that heal, grow, stop and come back (slice 2).
   - [DISK.md](DISK.md): a server's folder: how a server takes a table there and holds it, and which bytes are fixed (slice 2; its first step is built).
   - [RECORDER.md](RECORDER.md): the record of a run, one trace format for simulated and real runs, and replay. [DEBUGGER.md](DEBUGGER.md): finding one write among many; [debug/DESIGN.md](../debug/DESIGN.md): the debugger users get.
   - [HOSTED.md](HOSTED.md): what a host needs from the engine, a checklist each slice's page reads at its start (V5-65). [SKETCHES.md](SKETCHES.md): what the top-down sketches found, as asks of named slices.
2. [ledger.json](ledger.json): every first-build rule, one record each, sorted by layer then id. [later.json](later.json): rules kept for after the first build. [retired.json](retired.json): ids that were given up and are never used again.
3. [slices.json](slices.json): the nine slices, 0 to 8, each with its rule count, its models, its pins and what the owner sees and runs.
4. [budget.json](budget.json): the most rule records each layer, each slice and the whole may hold. The owner sets it, by a card; the card that set it last is named in the file. The budget is on the margins only; no cell of the grid has one.
5. [NOTES.md](NOTES.md): what the ledger leaves out and why, what was settled when it was put together, and every open question.
6. [cards/](cards): the questions for the owner, one card each, asked one at a time (V5-40). A card rewritten before the owner answers keeps its earlier recommendation in view and says why it changed, or that it did not. Once answered, a card is kept as it was asked, and a later correction is a dated note at its end.
7. [crates.json](crates.json): the allow-list of outside crates (SHELL 1.1 and 5.4 gate 4, V5-58): each crate `io` and `node` reach, at its exact version, with the licence its manifest states and why it is there, and the licences allowed. `node tools/crates-gate.mjs` holds it and must end `ok crates-gate`.

## The counts

Counted by the tools from `ledger.json`; the gate fails if these lines drift.

Records by layer: L0 84 L1 228 L2 125 L3 151 L4 113 L5 107 D 57.
Records by slice: S0 0 S1 270 S2 142 S3 57 S4 158 S5 78 S6 84 S7 22 S8 54.

## The bars

The bars are the rows REQUIREMENTS marks MUST *(checked against its last column)*: P-01 to P-22; PERF-01 to PERF-08 and PERF-10 to PERF-14; SC-01 to SC-15 without SC-06 and SC-12; F-01 to F-22; DEV-01 to DEV-03 and DEV-06 to DEV-10; DEP-01 to DEP-14, DEP-16 to DEP-18, DEP-20, DEP-21; TEST-01 to TEST-10, TEST-12, TEST-13; DATA-01 to DATA-09; OPS-01 to OPS-14. SYSTEM.md names the ones the first build does not reach; V5-26 restated them as after the first build. A bar that `slices.json` does not name is not placed in a slice yet.

## Which side runs a rule

A record's `layer` names the job a rule does, not the language it runs in. On a client every rule runs in TypeScript: a client has no Rust. On a server V5-42 moves the line into L2, by one test: **Rust runs a rule that keeps the rows, or that is a check running no app code; JavaScript runs a rule that runs app code, or reads what the app declares** *(the test of [probe P4](../probes/p4/README.md), "The judge in Rust")*. By mechanism, on a server:

- **Rust:** L0 and L1; L3's byte-moving part (the fan-out of committed bytes); and in L2, the rows (`row-store`, and the server's half of `fold-all`, `row-version` and `whole-hold`), the judge and its tables (`writer-judging`, `judging-state`, `judged-writes`, `field-guards`, `field-records`, `shape-rule`, `room-write`, `slot-sequence`, `stream-numbers`, `fence-tokens`, `writer-time`, `caller-keys.9` to `.11`, and the leader's rules of `client-sessions`, `srchi-marks` and `presence-rows`; `stream-rows.1`), the wake (`main-wake`), and from slice 4 the look at a write the app checks, and what its check's word may land (`app-judging`), and a step's reads, checks, answer and hold (`method-steps.2` to `.5` and `.8`).
- **JavaScript:** app code and what the app declares (`leader-code`, `call-path`, `access-rules` until the door, and a once name's claim and handler, `caller-keys.1` to `.8`; from slice 4, which method is a step, its line, its reruns and what it may not do, `method-steps.1`, `.6`, `.7` and `.9`); what names `data`'s build or a row's shape (`fold-version`, `shape-version`, `stream-rows.2`); the rest of L3; L4; L5; and row D.

A writer's own rules inside these mechanisms (numbering its writes, keeping its session) run where the writer runs, most often a client. `record-key`, the shape of a record's key, is read on both sides. No field of a record names its side: the test decides it, and this list moves with the ledger.

## The tools

They need only Node 22 and nothing installed. Run them from the repo's root.

```sh
node tools/ledger-gate.mjs     # checks the ledger, the budget, the slices and the pages; ends "ok ledger-gate" or lists what is wrong
node tools/grid.mjs            # prints the map: layers by slices, with counts and budgets
node tools/gate-selftest.mjs   # breaks a copy of the spec in each way the gate must catch, and checks that it does
```

The gate fails when:

- a record is malformed, its text holds more than one sentence, an id repeats, or a retired id comes back;
- a record known by `model`, `seeds` or `measured` names no experiment or file, or a record at low 0 names no record it may fold into;
- `budget.json` or `slices.json` is missing; the budget names no card, differs from the line its card holds, or has more than 10 % of headroom; a layer, a slice or the whole passes its budget;
- `slices.json`, `SYSTEM.md`, this page or the open budget card states a count the ledger does not have;
- a page names a rule id, written in backticks like `slot-move.4`, that is not in the ledger.

The grid ends with "gate: FAILED" when the ledger's form is wrong.

## One record

- `id` is the mechanism and a number. It is never reused: a rule that is dropped leaves its id in `retired.json`.
- `layer` is L0 to L5, or D for `data` 5. It is a field, not part of the id.
- `text` is the rule: one plain sentence that stands alone.
- `known` says how the rule is known:
  - `model`: a model checker ran it over every state within its bounds. If the model was of a smaller or an older form of the rule, the evidence starts with "partial model:".
  - `seeds`: seeded random runs of a prototype passed, and a planted bug failed.
  - `spec`: it is read from Raft's own spec or etcd's code, and the port is proved again in slice 0.
  - `code`: v4's TypeScript does it today. V5 keeps none of that code, so the rule is known but must be built again.
  - `measured`: an experiment timed or counted the rule itself, not only the need for it.
  - `reasoned`: argued from the design pages; nothing ran.
- `evidence` names the experiment, model or source that knows it. It is not history.
- `touches` names the state the rule reads or writes.
- `decision` is the rule's why in DECISIONS, or null for the base design's own. The order of the slices is not a why.
- `slice` is the slice that turns the rule on. A rule the Raft port's code carries goes on in slice 1, with the port; a rule fero adds on top, or a Raft rule the port leaves to the host's code, goes on at first use.
- `low` and `high` bound the count. **Low is 0 only when a named other record may already hold this rule**; the evidence then says "may fold into" and the id. **High is over 1 when the one sentence may hide more than one rule.**

Where a rule sits in the code, and what turns red without it, is no field: the tools read both from the code. `node tools/rule-scan.mjs --list` prints each marker's file, line and id. A rule is held by a **switch** when its marker can turn it off alone and a test then goes red; a field a message carries counts when the marker can blank it, and so does a guard whose off branch the marker adds (V5-32). `tools/bite.mjs`, the kernel's plants and the test world's sweep, summed up in [tally.txt](../world/sweep/tally.txt), are the runs that turn rules off.
