# fero v5: the system

What is built so far: [STATUS.md](../STATUS.md). Rules: [ledger.json](ledger.json). Slices: [slices.json](slices.json). Budget: [budget.json](budget.json), accepted (V5-25; raised by V5-36, V5-43 and V5-69). Bytes: [SHAPES.md](SHAPES.md). Files, counts, the list of bars, which side runs a rule: [README.md](README.md). Why: [DECISIONS](https://github.com/pemrouz/fero/blob/design/docs/DECISIONS.md), [BUILD](https://github.com/pemrouz/fero/blob/design/docs/v5-space/BUILD.md), [LAYERS](https://github.com/pemrouz/fero/blob/design/docs/v5-space/LAYERS.md), [REQUIREMENTS](https://github.com/pemrouz/fero/blob/design/docs/v5-space/REQUIREMENTS.md).

## What fero is

fero is shared, live data for apps. An app names a resource, `fero('orders')`, and every server and client that opens it sees the same rows, kept in step. A resource's rows hash into 4,096 fixed **slots**. A **group** is a few servers that agree on one log (Raft) and holds some slots. Each server in a group is a **copy**: it stores every change and **folds** it, that is, applies it to its rows. A write is acknowledged only when a majority of its group has it on disk. <sub>V5-2, V5-18</sub>

## The layers

- **L0, storage and I/O.** The journal, the links, the handshake, disk checks.
- **L1, the log.** Raft per group; founding, healing; slots, their moves, routing.
- **L2, fold and ops.** Judges each write once, at the leader; applies committed records to the rows.
- **L3, flow.** Subscriptions, pacing, positions, served views, the merger, scans.
- **L4, the surface.** `fero()`, addresses into the data, reads, writes, methods, config.
- **L5, libraries.** Locks, queues, sagas, `derive`, the past, gateways, the CLI.
- **`data` 5, beside them.** The sibling engine, in TypeScript. It runs every view. On a client it holds the rows; on a server it reads them from Rust through one backing. Its rules are the ledger's row D. <sub>V5-14, V5-21, V5-42</sub>

The ledger holds 875 rule records (863 to 1,095 at their low and high counts) *(counted)*.

## Rust and JavaScript

The line is V5-23 item 1, moved on servers by V5-42. A layer names a job, not a language.

- **On a server, Rust holds** L0, L1, the byte-moving part of L3, and two parts of L2: the rows, as key, version and value bytes in one **row store**, and the **built-in checks**, the ones that run no app code (the version guard, exists or absent, `equals`, a lock token, expiry, a resend, an op, a field guard, the shape rule, a room write).
- **On a server, JavaScript holds** app code (methods; validation, schema and write rules) on the main thread, the rest of L2 to L5, and `data`, which reads the rows through one backing and runs the views.
- **Clients are unchanged:** TypeScript, the browser included, with rows as `data`'s objects.

One rule still guards the line: **JavaScript runs once per decision, never once per delivery, and bytes cross in batches.** A crossing with 256 records costs 52 ns a record; one per record costs 3.8 µs *(measured, E-03)*. Rust never makes a JavaScript row, runs a view or runs app code. It judges every write app code made again at the log end, so two writes never both pass one version *(checked only for the version guard, with the commit at once)*. In this form, at a million rows with nothing listening, a leader judged and applied 3.5 million records a second in memory, with 0.02 ms of main-thread time a batch at the 99th percentile, 0.06 with the wake counted *(measured, provisional: probe P4, the stacked form)*. That run had no journal, no Raft and no socket, the commit at once, the checksum off, the asks read ahead on a second core and rows of 38 bytes, so it is no reading of PERF-09, which counts persisted appends. <sub>V5-23.1, V5-42</sub>

## Server platforms

Servers run on Linux from slice 1, where speed is judged. macOS and Windows servers come in slice 7. Clients run anywhere. Slice 0's probes run on a shared cloud box, timed as provisional. <sub>V5-24.3, V5-27, V5-41</sub>

## The bars

A **bar** is a requirement with an id; the bars are the rows REQUIREMENTS marks MUST. A **pin** is a test that holds a bar's number. The speed bars are judged on dedicated machines only: PERF-08, commit p99 within the disk's floor plus a round trip plus 0.5 ms; PERF-11, 3 million deliveries a core-second; PERF-09, 500,000 writes a second per process (a SHOULD, held as slice 1's stop line). <sub>V5-23.3, .4</sub>

**MUSTs the first build does not reach** are restated as after the first build, each with its reason: P-06's `none` rung and PERF-03, judged on it (relays come later); P-18 and TEST-06 (forks need the tier); OPS-07 (restore comes with the tier); F-18 (the slow-leader rule waits; slice 2 catches only a stuck leader); OPS-13 (erase has no rule yet). F-12's recover command is built in slice 2. OPS-04, the debugger, is met in two halves: its recordings half in slice 4 and its live half in slice 7 (V5-65). PERF-04 is a stated miss; DEP-19 is dropped; TEST-10 loses its twin clause. Most other MUSTs are not pinned to a slice yet. <sub>V5-23.6, V5-26</sub>

## The slices, in order

**0** ground: seven probes with kill lines. **1** one write through every layer. **2** groups that heal ([HEAL.md](HEAL.md), the slice's page). **3** the slot move. **4** the read surface and the examples. **5** served views. **6** the libraries. **7** the door, the tools, the rival runs. **8** work past one process's memory. Until slice 7, v5 runs only on a trusted network. After the first build: **9** the hosted version, and **10** the agent platform, each given its rules and budget by a card at its start; until slice 9, each slice's page checks the host's needs in [HOSTED.md](HOSTED.md). <sub>V5-24.1, .2; V5-65</sub>

Slice 0 builds no rule. It proves the Raft port, which carries 71 of the ledger's 79 Raft records (58 from Raft's spec, 13 model-checked); slice 1 turns them on *(counted)*. The other 8 have no code in the port: three are fero's own rules on top of it, and five are the host's duty, the fold's, the journal's or the link's (probe P6). They go on at first use; four of them, the snapshot's, moved to slice 2 with their budget (V5-62), where the local snapshot first uses them.

## One write

1. **L4, client.** `orders.data.x.set(row)` becomes one record with its stream and number. It does not show yet.
2. **L3, client.** A credit lets it out (from slice 4).
3. **L1, client.** The key hashes to a slot; the write goes to that slot's leader.
4. **L0, leader.** A link thread reads the ask into its parts and hands it to the kernel.
5. **L2, leader, in Rust.** The kernel judges the built-in checks at the log end and stamps the slot's next number and the writer time. A call goes up to JavaScript, where its handler runs; each write the handler makes comes back as an ordinary write, judged with only the guard it carries, and the call answers once those writes have committed. From slice 4 a method called on a row or a partition comes back whole instead: its writes and its answer are one entry, taken only if nothing it read has changed (V5-69). And a write with a synchronous app rule goes up with its row and holds it until it comes back.
6. **L1 and L0, every voter.** The leader sends the batch on and writes its own journal beside the sends.
7. **L1.** A majority holds it on disk: it is committed.
8. **L2, every server.** The kernel applies it to its row store, which holds rows only as applied; the leader applies entries of its own term at the places its judge kept, and every other apply reads the log's bytes. It wakes JavaScript once, which tells `data` only if something listens.
9. **L3.** Rust sends the committed bytes to every link that reads the row.
10. **Client.** `data` folds it; the write resolves with the row's version.

*(Reasoned from LAYERS 8.1 and V5-42; steps 4, 5 and 8 on the leader were timed in probe P4, with an instant commit.)*

## Not in the first build

In [later.json](later.json): answer stages, the `none` rung, the object store's segments and snapshot layers, restore, forks, the slow-leader rule. Also later: views in Rust; the `memory` rung; writes across regions; app-written combines; a standby merger; a folded resume. No move from v4: it has no users. <sub>V5-5, V5-20.21, V5-22.4, V5-23.2</sub>
