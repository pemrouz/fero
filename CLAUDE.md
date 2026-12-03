# CLAUDE.md

Guide for coding sessions working on this branch. Read it before making changes.

## What this is

**fero v5, being built.** A Rust native core (the journal, Raft, the links, replication, the wire and the fan-out of committed bytes; on servers also the rows, held as bytes in one row store, and the built-in checks, the ones that run no app code) under TypeScript layers (app code: methods and validation rules; `data`, which runs the views and reads a server's rows through one backing; the lens, served views and the libraries) and TypeScript clients, the browser included, where `data` still holds the rows as objects. The line is V5-23 item 1 as V5-42 moved it on servers: JavaScript runs once per decision, never once per delivery; bytes cross the line in batches; Rust never makes a JavaScript row, runs a view or runs app code. [spec/README.md](spec/README.md) says which side runs each rule.

This branch holds only v5's spec and code. The design record (decisions V5-1 to V5-24, the study pages, the experiments, [READY.md](https://github.com/pemrouz/fero/blob/design/docs/v5-space/READY.md) and the build plan [BUILD.md](https://github.com/pemrouz/fero/blob/design/docs/v5-space/BUILD.md)) is on the `design` branch. v4 is on `main`. [STATUS.md](STATUS.md) is the one ledger: where things stand, what is next, the open bugs.

## Rules

- **The spec steers.** A change to behaviour changes the spec first: the system page, the layer page and the rule ledger, then the code. Every rule has an id; the code that holds it carries the id. A rule budget, a speed bar, a fixed byte shape or anything a user sees changes only through the owner's gate (BUILD 1.3). Everything else is decided here and logged in one line.
- **Performance is a hard requirement.** A change is done when its tests AND its pins are green. Never loosen a pin to make it pass; investigate. Absolute bars are judged only on the quiet machine (V5-23 item 6, V5-24 item 3); relative pins run on every change.
- **The kernel has no I/O.** Everything below the shell is deterministic and replayable; the simulator runs the same kernel code on seeded schedules. No `unsafe` in the kernel; `unsafe` only at the boundary with Node, each block with its reason.
- **Never push or open a PR without the owner's explicit instruction.**
- **This repo is public.** Never copy the owner's messages into it, not even a phrase: say what was asked in your own words. Keep out how the assistant's sessions run (permissions, scheduling, tooling), AI product names, personal data and scratch paths.
- **Speak in simple English.** Short sentences, everyday words, one idea at a time. Say the plain thing first, then the detail. Explain a fero term the first time you use it.
- **Commit granularly**: one logical change per commit, a Conventional-Commits-ish subject, the WHY in the body. Present each change in chat before committing, then commit and keep moving.
- **Commits name no tool.** No co-author or session trailers in a message. Sessions commit as `fero-bot <2184177+pemrouz@users.noreply.github.com>`.
- **A bug fix ships with the regression test that catches it.**
- **Other sessions share this tree.** Commit path-scoped; never reset or stash another session's edits.
- **Keep STATUS.md in sync with the code.** A fixed bug leaves it; a new bug enters it with its evidence. A decision gets one line in STATUS.md and its full record in [docs/DECISIONS.md](docs/DECISIONS.md) (append-only, from V5-25: supersede, never delete).
- **Copy nothing from v4 up front** (V5-24 item 5). A small TypeScript piece (the config layer, the clean Ctrl-C stop, `fero.spawn`, the example-check harness) is copied from `main` only when a slice needs it, with its tests.

## Layout

Slice 0 is under way: the probes are being run. The code's shape follows BUILD 2.1 as each slice starts.

| Dir | What lives there |
|---|---|
| [spec/](spec/README.md) | The spec (V5-23 item 7): [SYSTEM.md](spec/SYSTEM.md), the whole system on one screen; [ledger.json](spec/ledger.json), every first-build rule; [slices.json](spec/slices.json); [budget.json](spec/budget.json); [SHAPES.md](spec/SHAPES.md), the bytes (a draft); [NOTES.md](spec/NOTES.md), the open questions; `cards/`, the owner's questions. |
| [tools/](tools) | `ledger-gate.mjs` (run it on every spec change; it must end `ok ledger-gate`), `grid.mjs` (the map), `gate-selftest.mjs`. `rule-scan.mjs` lists every marker site and fails on an id the ledger does not hold; it must end `ok rule-scan`. `kernel-switch.mjs` reads the kernel's own graph with `cargo tree` and fails if the test switch is on there; it must end `ok kernel-switch`. Plain Node, nothing installed. |
| [crates/](crates) | The Rust workspace (Rust 1.97, pinned). [raft](crates/raft/README.md): etcd's Raft at `c51f010`, ported to Rust (probe P1), `no_std`, no `unsafe`, no outside crates; Apache-2.0, see its NOTICE. [raft-harness](crates/raft-harness/README.md): its test tooling, never shipped. `cargo run -q --release -p raft-harness --bin raft-datadriven` must end `ok raft: 41 of 41 etcd files`; `cargo test --release` runs the rest. [sim](crates/sim/README.md): the simulation executive (seeded scheduler, fake network, crashes, trace), `no_std`; [wasm](crates/wasm/README.md): the same executive, built as WASM behind a byte ABI, the one crate with `unsafe` (each block with its reason); [sim-run](crates/sim-run/README.md): its native runner. [rule](crates/rule/src/lib.rs): the rule marker, `rule!("id", { ... })`, free in a release build. [wire](crates/wire/README.md): the bytes of SHAPES, `no_std`, no dependencies; so far numbers, text, the CRC, the version and the slot, with golden files made by hand. [kernel](crates/kernel/README.md): one group's row store, judge and apply, `no_std`, no I/O, on `wire` and `rule` only (empty so far); its design, and the order of its build, is [DESIGN.md](crates/kernel/DESIGN.md). |
| [probes/](probes/README.md) | Slice 0's probes: the sheet (each probe, its kill line, its number), and one folder per probe for what is not a crate: [p2/](probes/p2/README.md) the simulator under Node with `data` folding (`DATA_DIR` names the data checkout; `sh probes/p2/run.sh` ends `ok p2`), [p3/](probes/p3/README.md) the time to change (`sh probes/p3/run.sh`), [p4/](probes/p4/) judging, the crossing and the fold on one thread, with a small addon of its own (`sh probes/p4/run.sh`), and P4's follow-ups beside it ([p4-bytes/](probes/p4-bytes/README.md) rows held as bytes in Rust, [p4-ways/](probes/p4-ways/README.md) the other ways out, [p4-ids/](probes/p4-ids/README.md) rows found by number id, [p4-rust-judge/](probes/p4-rust-judge/README.md) the built-in checks in Rust, [p4-perf/](probes/p4-perf/README.md) the speed found in that form), [p5/](probes/p5/README.md) the TLA+ models, [p6/](probes/p6/README.md) the markers and the switch-off pass. |
| [models/](models) | TLA+ models the design owes, one folder each, with `run.sh` (it needs `TLA_JAR`; big bounds checkpoint and resume), planted mistakes and results: [slot-move/](models/slot-move/README.md) the one-commit slot move, [founding/](models/founding/README.md) founding with several groups. |
