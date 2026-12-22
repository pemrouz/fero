# The spec

Nothing is built yet. These pages are what the build is steered by.

1. [SYSTEM.md](SYSTEM.md): what fero v5 is, on one screen. [SHAPES.md](SHAPES.md): the shapes in bytes, a draft. [ROWSTORE.md](ROWSTORE.md): how a server's row store keeps its rows, settled on paper before its code. [RECORDER.md](RECORDER.md): the recorder, its tape, one trace format for simulated and real runs, and replay, settled on paper before its code. [HOSTED.md](HOSTED.md): what a host needs from the engine, a checklist each slice's page reads at its start (V5-65). [SKETCHES.md](SKETCHES.md): what the top-down sketches found, as asks of named slices (V5-65). [SURFACE.md](SURFACE.md): slice 4, the full API, on paper before its code.
2. [ledger.json](ledger.json): every first-build rule, one record each, sorted by layer then id. [later.json](later.json): rules kept for after the first build. [retired.json](retired.json): ids that were given up and are never used again.
3. [slices.json](slices.json): the nine slices, 0 to 8, each with its rule count, its models, its pins and what the owner sees and runs.
4. [budget.json](budget.json): the most rule records each layer, each slice and the whole may hold. It was set by [cards/0001-budget.md](cards/0001-budget.md), the first question for the owner, and accepted as V5-25. [cards/0002-models.md](cards/0002-models.md) raised slice 3 to 58 (V5-36), [cards/0006-budgets.md](cards/0006-budgets.md) raised row D to 56, L2 to 110, slice 1 to 262 and the whole to 833 (V5-43), and [cards/0008-call-stream.md](cards/0008-call-stream.md) raised L2 to 115, slice 1 to 266 and the whole to 838 (V5-44), and [cards/0011-slice1a-pages.md](cards/0011-slice1a-pages.md) raised slice 1 to 268 and lowered slice 4 to 143, as three rules moved between them (V5-49), and [cards/0012-below-bytes-code.md](cards/0012-below-bytes-code.md) raised slice 1 to 269 and lowered slice 4 to 142, as the bytes part of `shape-rule.2` came into slice 1 as a rule of its own (V5-50), and [cards/0018-slice1b-four.md](cards/0018-slice1b-four.md) raised slice 1 to 270 and lowered slice 4 to 141, as all of `shape-rule.2` came into slice 1 (V5-59), and [cards/0003-slice1-review.md](cards/0003-slice1-review.md) lowered slice 1 to 265 and raised slice 2 to 137, as four snapshot rules and `journal.9` moved to their first use (V5-62), and raised slice 4 to 144 for `fero.drop`'s rules (V5-64), and [cards/0023-methods-act-alone.md](cards/0023-methods-act-alone.md) raised slice 4 to 153, L2 to 120, L4 to 110 and the whole to 846, for a method that acts alone (V5-69). The budget is on the margins only; no cell of the grid has one.
5. [NOTES.md](NOTES.md): what the ledger leaves out and why, what was settled when it was put together, and every open question.
6. [cards/](cards): the questions for the owner, one card each, asked one at a time (V5-40). A card rewritten before the owner answers keeps its earlier recommendation in view and says why it changed, or that it did not. Once answered, a card is kept as it was asked, and a later correction is a dated note at its end.
7. [crates.json](crates.json): the allow-list of outside crates (SHELL 1.1 and 5.4 gate 4, V5-58): each crate `io` and `node` reach, at its exact version, with the licence its manifest states and why it is there, and the licences allowed. `node tools/crates-gate.mjs` holds it and must end `ok crates-gate`.

## The counts

Counted by the tools from `ledger.json`; the gate fails if these lines drift.

Records by layer: L0 88, L1 228, L2 126, L3 151, L4 115, L5 110, D 57.
Records by slice: S0 0, S1 278, S2 142, S3 57, S4 160, S5 78, S6 84, S7 22, S8 54.

## The bars

The bars are the rows REQUIREMENTS marks MUST *(checked against its last column)*: P-01 to P-22; PERF-01 to PERF-08 and PERF-10 to PERF-14; SC-01 to SC-15 without SC-06 and SC-12; F-01 to F-22; DEV-01 to DEV-03 and DEV-06 to DEV-10; DEP-01 to DEP-14, DEP-16 to DEP-18, DEP-20, DEP-21; TEST-01 to TEST-10, TEST-12, TEST-13; DATA-01 to DATA-09; OPS-01 to OPS-14. SYSTEM.md names the ones the first build does not reach; V5-26 restated them as after the first build. A bar that `slices.json` does not name is not placed in a slice yet.

## Which side runs a rule

A record's `layer` names the job a rule does, not the language it runs in. On a client every rule runs in TypeScript: a client has no Rust. On a server V5-42 moves the line into L2, by one test: **Rust runs a rule that keeps the rows, or that is a check running no app code; JavaScript runs a rule that runs app code, or reads what the app declares** *(the test of [P4-rust-judge](../probes/p4-rust-judge/README.md), section 7)*. By mechanism, on a server:

- **Rust:** L0 and L1; L3's byte-moving part (the fan-out of committed bytes); and in L2, the rows (`row-store`, and the server's half of `fold-all`, `row-version` and `whole-hold`), the judge and its tables (`writer-judging`, `judging-state`, `judged-writes`, `field-guards`, `field-records`, `shape-rule`, `room-write`, `slot-sequence`, `stream-numbers`, `fence-tokens`, `writer-time`, `caller-keys.9` to `.11`, and the leader's rules of `client-sessions`, `srchi-marks` and `presence-rows`), the wake (`main-wake`), and from slice 4 the hold and the row a write with a synchronous app rule takes up (`app-judging`), and a step's reads, checks, answer and hold (`method-steps.2` to `.5` and `.8`).
- **JavaScript:** app code and what the app declares (`leader-code`, `call-path`, `access-rules` until the door, and a once name's claim and handler, `caller-keys.1` to `.8`; from slice 4, which method is a step, its line, its reruns and what it may not do, `method-steps.1`, `.6`, `.7` and `.9`); what names `data`'s build or a row's shape (`fold-version`, `shape-version`, `stream-rows`); the rest of L3; L4; L5; and row D.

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
- a record claims a proof, a code site or a test (nothing is built, and the scan that fills them does not exist yet);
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
- `sites` and `tests` are filled by tools, never typed. *Since V5-61 (question 2 of card 0019):* `sites` may hold the record's marker sites, a list of `path:line` text that `node tools/rule-scan.mjs --fill` writes from the scan, sorted; the gate checks only that form, since a line moves at every edit, and `tests` stays empty until the nightly run exists. The map (`node tools/grid.mjs`) prints the scan's own counts, the sites found and the ids with a site, and never reads the field. `proof` is `none-yet(reason)` until a scan and a nightly run exist; then `switch` or `oracle`. A rule is a `switch` when its marker can turn it off alone and the nightly pass sees which tests go red; a field a message carries counts when the marker can blank it, and so does a guard where the marker adds its own off branch (V5-32). The nightly pass is short runs on a machine with several cores; a change runs the full tests of the rules it touches (V5-32).
