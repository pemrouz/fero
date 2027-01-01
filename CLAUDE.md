# CLAUDE.md

Guide for coding sessions on this branch. It is loaded into every session, so it stays short (`tools/tidy.mjs` caps it).

## What this is

**fero v5, being built.** A Rust core (the journal, Raft, the links, replication, the wire, the fan-out, and on servers the rows and the built-in checks) under TypeScript layers (app code, `data`'s views, the lens, the libraries) and TypeScript clients, the browser included. One rule guards the line between them: JavaScript runs once per decision, never once per delivery; bytes cross in batches; Rust never makes a JavaScript row, runs a view or runs app code. [spec/README.md](spec/README.md) says which side runs each rule.

This branch holds only v5's spec and code. The design record (V5-1 to V5-24, the study pages, BUILD.md) is on the `design` branch; v4 is on `main`.

## Where to look

1. [STATUS.md](STATUS.md): where things stand, what is next, the open bugs, what waits on the owner. One screen.
2. [spec/SYSTEM.md](spec/SYSTEM.md): the whole system on one screen. [spec/ledger.json](spec/ledger.json): every rule, one sentence each, by id.
3. The design page of the part you change (the table below), and only the section you need. A page says what is true now. Open points are in its section 7: 7.2 the builder's, 7.3 the owner's.
4. [docs/DECISIONS.md](docs/DECISIONS.md): the owner's decisions from V5-25, append-only.
5. How it came to be so is in git. `git log --grep=^Decided:` lists what the builder decided. Before 2026-12-23 the pages told each step's story, and older comments still cite it by a block's title or a pick's number: `git show 06104b4d:<page>` has it, under the same section.

## Rules

- **The spec steers.** A change to behaviour changes the spec first: the page, the ledger, then the code. Every rule has an id; the code that holds it carries the id. A rule budget, a speed bar, a fixed byte shape or anything a user sees changes only through the owner (a card in `spec/cards/`). Everything else is decided here, by a test fixed before its result, and logged in the commit.
- **Speed is a hard requirement.** A change is done when its tests AND its pins are green. Never loosen a pin to make it pass; investigate. Absolute bars are judged on the owner's quiet machine; relative pins run on every change to `wire` or `kernel`.
- **The kernel has no I/O**, no `unsafe`, no clock: deterministic and replayable. `unsafe` lives only in `crates/wasm` and `crates/node/src/napi.rs`, each block with its reason.
- **Never push or open a PR without the owner's explicit instruction.**
- **This repo is public.** Never copy the owner's messages into it, not even a phrase. Keep out how the assistant's sessions run, AI product names, personal data and scratch paths.
- **Simple English.** Short sentences, everyday words. Say the plain thing first. Explain a fero term the first time you use it.
- **Commit granularly**: one logical change per commit, a Conventional-Commits-ish subject, the WHY in the body. Commits name no tool: no co-author or session trailers. Sessions commit as `fero-bot <2184177+pemrouz@users.noreply.github.com>`.
- **A bug fix ships with the regression test that catches it.**
- **Other sessions share this tree.** Commit path-scoped; never reset or stash another session's edits.
- **Copy nothing from v4 up front.** A small piece is copied from `main` only when a slice needs it, with its tests.

## Clean as you go

Every change leaves the part it touches simpler than it found it. This is part of the work, not a step after it.

- **Pages tell what is true now.** Change the sentence; do not add "as built at", "amended" or "since step X" beside it. How it came to be goes in the commit's body. A call the builder made is a line there that starts `Decided:`.
- **One home for each fact.** A fact on a second page is a link. Never tell a step's story in STATUS, the design page, the README and here.
- **Comments say why the code is so**, in a sentence or two, with the rule's id or the page's section. They do not tell the code's history.
- **Look before you write.** Search for a helper, a reader or a test world that does it already. The second copy is a warning, the third is a bug, unless a checker is kept apart on purpose; then say so in its first line.
- **Delete what a change makes dead**, in the same step: the old path, its options, its tests, its page. Git keeps it.
- **An experiment ends.** Its verdict goes on a page; its raw readings stay in git history, not in the tree.
- **Caps fail a check.** [tools/tidy.json](tools/tidy.json) holds the most a page, a source file and a part of the code may hold; `tools/tidy.mjs` reads it. At a cap, split or cut. Raising one is the last way out, in a commit of its own that says why.

## The gates

`node tools/gates.mjs` runs the quick set, before every commit. `--full` runs all but the timed ones, before a tip is named for merging. `--only <ids>` runs some, `--list` shows the table. It wants Rust as pinned, Node 22.18 or later, `tsc` with Node's types (`FERO_TYPES`), and `data` at its pin beside this repo (`DATA_DIR`, linked by `node tools/data.mjs`).
- A change to `wire` or `kernel` also runs `--only kernel-vs-best` on a quiet box.
- A rule whose marker you add or move must bite when it is switched off: `sim-run kernel-events --off <id>`, `sim-run beside steps 1 20 --off <id>`, `RULE_OFF=<id>` for TypeScript.
- A change at a `stream-numbers` marker runs the required runs of `models/call-stream` and `probes/p5` (they need `TLA_JAR`).
- Trace hashes and the world's kept lines move only in a commit that says which and why.

## Layout

| Folder | What lives there | Its page |
|---|---|---|
| [spec/](spec/README.md) | the rules, the bytes ([SHAPES](spec/SHAPES.md)), the pages of parts that span crates, the owner's cards | [README](spec/README.md) |
| crates/wire | the bytes of SHAPES and nothing else | [README](crates/wire/README.md) |
| crates/kernel | the judge, the rows, the apply; Node, its groups and its Raft; a resource's founding and growth from one voter, the healing steps and the recover command's half | [DESIGN](crates/kernel/DESIGN.md), [HEAL](spec/HEAL.md) |
| crates/flow | the server's half of the live link: fan-out to subscriptions | [client DESIGN](client/DESIGN.md) 2.10 |
| crates/directory | who holds which resource | [HEAL](spec/HEAL.md) 2.13 |
| crates/raft, raft-harness | etcd's Raft, ported (Apache-2.0, see NOTICE), and its tests | [README](crates/raft/README.md) |
| crates/io | the shell: a server's folder and the groups it takes, follows or hands over there, journal, store, links, kernel threads, the directory host, recorder | [SHELL](spec/SHELL.md), [DISK](spec/DISK.md) |
| crates/node | the addon Node loads | [SHELL](spec/SHELL.md) 2.8 |
| crates/rule | the rule marker, the runner of a crate's plants, a test run again with a rule off | [README](spec/README.md) |
| crates/scan | Rust source read for each crate's `tests/rules.rs` | its head |
| crates/sim, sim-run | the simulator: its worlds, its runner | [server DESIGN](server/DESIGN.md) 2.1 |
| crates/solo, server/test-world/ | `fero.world()`, a test world for an app's own tests: one server in memory, and the time a test moves | [WORLD](spec/WORLD.md) |
| crates/wasm | the simulator built for Node; and, the one that ships, `solo`'s | [README](crates/wasm/README.md) |
| crates/codec-guard | the same records through Rust and through the client, rows compared | [SHELL](spec/SHELL.md) 5.6 |
| server/ | the server's TypeScript: the line, the main thread, methods, config | [DESIGN](server/DESIGN.md), [SURFACE](spec/SURFACE.md) |
| server/derive/ | the deriver | [DESIGN](server/derive/DESIGN.md) |
| cli/ | `fero`, the command a person types | [DESIGN](cli/DESIGN.md) |
| client/ | the client: lens, writes, reads, session, finding, its own codec; `src/web.ts`, the same in a web page | [DESIGN](client/DESIGN.md), [SURFACE](spec/SURFACE.md), [BROWSER](spec/BROWSER.md) |
| world/ | the test world: whole servers and clients under seeded chaos; the viewer, the debugger | [README](world/README.md), [RECORDER](spec/RECORDER.md) |
| debug/ | the debugger users get: the library under `fero debug`, which reads servers' folders and runs a recorded call again | [DESIGN](debug/DESIGN.md) |
| examples/ | runnable examples, one lesson each, and their checks | [README](examples/README.md) |
| perf/ | timed pins, the laptop's sheet | [SHELL](spec/SHELL.md) 5.5, kernel [DESIGN](crates/kernel/DESIGN.md) 5.6 |
| models/ | TLA+ models, one folder each | each README |
| probes/ | slice 0's experiments and their verdicts | [README](probes/README.md) |
| types/ | the lines that TypeScript must take, and must refuse | [TYPES](spec/TYPES.md) |
| tools/ | the gates | `node tools/gates.mjs --list` |
