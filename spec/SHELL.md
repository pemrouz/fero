# The shell: slice 1b on paper

Shape state: **draft**. Written 2026-12-16, before any of slice 1b's code. The bytes it changes go into [SHAPES.md](SHAPES.md) first, as draft edits (step H0), and the code follows this page step by step (section 6).

Slice 1b is the second half of slice 1, "1b, real" (BUILD 3.4). Slice 1a ran one write through every layer inside the simulator. Slice 1b runs the same thing as real programs on one machine: three server processes and a client, a journal on disk, sockets, threads, the Node addon, a hard kill of the leader, the first example, and slice 1's timed pins on the owner's laptop.

## Before you read

**What the shell is.** Everything around the kernel that touches the world: files, sockets, clocks, threads and Node. The kernel stays pure: it never reads a clock, a file or a socket, and the same kernel code runs in the simulator and in a real process. BUILD 2.1 names two crates for the shell: `io`, for disk flushes, sockets, timers and threads, and `node`, the addon, the only crate that crosses into JavaScript *(checked: BUILD 2.1)*.

**Words used here.** Others are explained where they first come up.
- **A life**: one run of one server process, from its start to its end (spec/RECORDER.md).
- **Node** (capital N): the kernel's top object, above the groups. It takes one input a step and hands out effects (crates/kernel/DESIGN.md 2.10). Not to be mixed up with Node.js, which this page calls **Node.js** or **the main thread**.
- **The kernel thread**: the one thread that runs `Node::step`.
- **The journal**: the one stream of files a process writes every group's Raft log and votes into (SHAPES 6). A **row** is one record in it. Each row has a **chain number**, one more than the row before.
- **Group commit**: one flush to disk (`fdatasync`) covers every row written before it began.
- **A dir**: a server's folder on disk (the API's `dir`).
- **A member link**: a TCP connection between two servers. **A client link**: one between a client and a server.
- **The line**: the calls the main thread makes into the kernel (SHAPES 10.1; `server/line.ts`).
- **The wake**: one call from the kernel thread into Node.js's event loop, telling the main thread to take (SHAPES 10.7).
- **The laptop**: the owner's laptop, Windows with WSL2 (Linux inside Windows). Timed bars are judged there when it is on and idle (V5-47).

**How claims are marked**, as on the other pages: *(checked: where)*, read in a named source; *(reasoned)*; *(measured)*, which on the cloud box is provisional (V5-41); *(a guess)*.

**What is whose.** Every pick here is the builder's under V5-40, logged in STATUS.md's "Decided by the builder", unless it says "the owner's". [Card 0017](cards/0017-addon-unsafe.md) asks the four questions needed before code: where `unsafe` lives for the addon, whether `io` may use outside crates with `unsafe` inside them, whether 1b's untimed steps may start before the laptop's first sheet, and where the row store's mark model goes. Section 7.3 lists the rest of the owner's points.

**Read with it:** BUILD 2.1, 3.2, 3.4, 4.2 to 4.4; crates/kernel/DESIGN.md 1.1 and 2.10; server/DESIGN.md 2.10, 2.11 and 7.2; client/DESIGN.md 1; spec/RECORDER.md 2.5, 2.12 and 6; crates/raft/src/rawnode.rs and raft.rs (async storage writes); spec/ROWSTORE.md parts 2 to 5; SHAPES 6, 7, 10 and 11; probes/README.md, P4.

## 0. The picks, one line each

1. **Two new crates.** `io`, the shell, on the standard library, with no `unsafe` of its own; `node`, the addon, the one place with Node-API's `unsafe` (its form waits on card 0017, question 1).
2. **Linux only for servers.** `io` builds and starts only on Linux; elsewhere a server refuses to start with `no-server-here` (126), naming Linux (2.14). The laptop runs servers in WSL2.
3. **Threads.** The main thread (JavaScript); one kernel thread (Node, Raft, `flow`, both groups); one journal thread, one segment maker and one journal reader; link threads (1, 2 or 4, a dial); one lease thread; one tape writer thread. No async runtime.
4. **Queues between threads, and no send that waits.** The kernel thread only tries to send: a send that finds its queue full goes to that queue's outbox, in order. Past an outbox's cap it stops reading the asks of client links, never member frames or the answers coming back. Every answer back into the kernel goes on a queue with no bound, so a thread handing one back never waits. The kernel thread waits in one place, a park until its next tick (2.1).
5. **Raft moves into Node.** The kernel gains the `raft` edge, one `RawNode` a group, in etcd's mode where the disk write runs beside the sends (async storage writes). The kernel's wall changes in one named way: `raft` is a dep, named only in `src/consensus/`. The kernel's own code still holds no `Arc` and no atomic: the logger stays the port's own, and a seeded random source joins the `raft` crate (1.2). CP1's batch half needs cuts in the port's steady path (2.6).
6. **The main thread's reads stay kernel inputs** (option a of 2.8). The kernel thread serves each line call between two steps, as 1a does. No row memory is shared across threads in slice 1. Four cuts are built from the start: the line queue checked after every step, Raft's committed entries capped a `Ready`, a short spin after a wake, and a take that says when nothing follows it. A timed check of the thread hop comes at H6, before the addon (2.8).
7. **`flow` stays inside `Node::step`, on the kernel thread**, as in 1a. Link threads cut, check, read and write frames.
8. **One journal stream a process, one writer thread.** Group commit: a round flushes only when an answer waits on one of its rows (a term or vote changed, an entry, a cut), as etcd's `MustSync`. Segments reserved at full size by `fallocate`, one ahead, by a thread of their own, and named off the write path. Reads on a reader thread of their own. Node gives each row its chain number.
9. **A journal row of kind 1 carries its entry's index and term** (a SHAPES draft edit, 3.1). It closes the journal's half of SHAPES question 4.
10. **Boot** lists the retired folders by epoch, ends each at the next folder's first chain number, reads them on the reader thread, leaves a torn tail behind, runs the cut rows, and streams rows to Node, which applies the committed entries as they come and keeps only the tail above them in Raft's storage. Nothing rests on a boot record that may not have reached the disk.
11. **Raft's log in memory has a floor.** An entry every voter holds, and this copy has applied, leaves memory; past a memory cap, so does one the slowest voter lacks. A voter that lags below the floor gets its entries read back from the journal, as `flow`'s log reads are, and they stay pinned in memory until it has them.
12. **Tape kind 18 retires.** Raft's messages ride member frames (`VOTE`, `VOTED`, `APPEND`, `APPENDED`, and `TIMEOUT-NOW` moved into slice 1) and are taped as frames, their batches named by their rows' chain numbers (3.3; RECORDER's R12).
13. **The dir and its lock**: `dir-lease.1` to `.18` in `io`, with the standard library only (a hard link, `/proc`).
14. **Member names come from the founding settings**: a hash of the project and each address in `hosts`, carried in `HELLO`; the lower name dials; a member's `HELLO` is checked against the list. A member's Raft peer id is half of its name. The disk incarnation, SHAPES 6.2's member id, is a separate random value (2.5, 2.7).
15. **Links**: a readiness loop on each link thread (`mio`, waiting on card 0017, question 2); frames cut by their length; each ask read into its parts on the link thread (`links.8`); listen on 127.0.0.1 unless a test setting says otherwise (`links.6`).
16. **Time**: one clock file in `io` (`clock.rs`), the only file that reads a clock or random bytes. Node gets ticks. A Raft tick is 50 ms in the shell and 1 ms in the world (a `NodeOpts` dial); an election 10 ticks; a heartbeat 1.
17. **The addon gives one call function and a wake**: `LineStep`, the same function the world's WASM line gives (`world/line.ts`). A call's result is copied into the caller's buffer.
18. **The recorder in the shell**: Node fills the tape as in 1a; the tape writer thread writes it to rolled files with no flush; a kernel fault writes the last inputs, then stops the process (`input-recorder.5`).
19. **TLS only for the early number**: `rustls` behind a timing feature, for PERF-08 and PERF-11 read both ways. Never in the packed addon.
20. **Outside crates on an allow-list**, with licences, checked by a gate: `io` takes `mio` (and `libc` under it) and `rustix` for `fallocate` (card 0017, question 2); the timing build takes `rustls` and `ring`; `node` takes none.
21. **The first example**: `examples/01`, three servers and one client, four terminals; `node examples/01/check.ts` ends `ok` after a hard kill of the leader.
22. **The packed install**: a build step strips the TypeScript to JavaScript, puts `data` inside, adds the Linux x64 addon; the tarball runs with plain `node` on Node 22 and 26 (DEP-20).
23. **The pins**: PERF-08, PERF-09, PERF-11, P4's batch line, TEST-01, E-62 and PK1 to PK6 judged on the laptop; the rest recorded; every frame fixed in 5.5 before any run; the rivals recorded with E-09's own commands.

## 1. Where it sits

### 1.1 Crates

| Crate | New or changed | `std` | `unsafe` | Depends on | What it holds |
|---|---|---|---|---|---|
| `io` | new | yes, Linux only | none of its own: `#![forbid(unsafe_code)]` | `kernel`, `wire`, `rule`; `mio` and `rustix` (card 0017, question 2); `rustls` and `ring` only under the feature `tls-timing` | the dir, its lock and lease; the journal and boot; the links; the threads and queues; the one clock file; the tape writer; a process's start and stop |
| `node` | new | yes | Node-API's, each block with its reason, counted (card 0017, question 1) | `io` | the addon: `LineStep`, the wake, start and stop |
| `kernel` | changed | `no_std` | none | `wire`, `rule`, `flow`, and now `raft` | Node drives Raft (2.6) |
| `raft` | changed | `no_std` | none | none | a seeded random source, `seeded.rs` (1.2); entry data shared and `Ready`'s copies cut for CP1 (2.6) |
| `wire` | changed | `no_std` | none | none | the Raft verbs' bytes (SHAPES 7.4, with `links.7`), the entry row (6.3), the new tape bodies |
| `sim` | changed | `no_std` | none | `raft`, `kernel`, `wire`, `rule` | the full-stack world on Node with Raft inside; `full_drive.rs` retired (2.6) |
| `sim-run`, `wasm` | follow `sim` | | as now | | |

Edges: `node → io → kernel → {wire, rule, flow, raft}`. The kernel never names `io`, and `io` never names `sim` *(reasoned: the same rule as `sim → kernel` today)*.

`io` also builds two programs that are never shipped: `bare`, a server with no JavaScript (Raft, the journal, the links and a fixed resource, whose take is drained and dropped), so H3 to H7 run as real processes before the addon exists; and `load`, a Rust client that speaks the wire, for the three-process tests and PERF-09 and PERF-11's load *(reasoned: the TypeScript client must not be the bottleneck of a native pin)*.

### 1.2 The kernel's wall

`crates/kernel/tests/rules.rs` says today that no file names `sim`, `raft`, a clock or a random source, and that the deps are exactly `wire`, `rule` and `flow`; its comment says this changes in 1b, with the design *(checked: rules.rs lines 20 and 96)*. The change, in one commit with its self-test, is one edge and one place:
- the deps become exactly `wire`, `rule`, `flow` and `raft`;
- only the files of `src/consensus/` (Node's Raft drive, 2.6) may name `raft`, its seeded generator among it (below); any other file that does fails, and a planted line in another file shows it;
- nothing else moves: no `Arc`, no atomic, no lock in the kernel's own code, and no random source it reads. The port's two hooks need none there *(checked against crates/raft's code)*. Its logger is left `None`, as 1a's world drive leaves it, and the port then makes its own `DiscardLogger` (crates/raft/src/raft.rs, `Config::logger` and `validate`). Its random source comes from a new file in the `raft` crate, `seeded.rs`, beside its two files that are not Go's (`num.rs`, `gostd.rs`): a seeded generator, splitmix64 as the world's `Jitter` is, and a function that gives it as the port's `RandRef`. Because the port's `Rand` is `Send + Sync` and `intn` takes `&self`, its state is an `AtomicU64`, inside the `raft` crate, touched by the kernel thread alone *(checked: raft.rs, `Rand` and `RandRef`; crates/sim/src/full_drive.rs, `Jitter(AtomicU64)`)*. Node calls it with a seed made from `NodeOpts.seed` (the 16 bytes the shell reads once a life, 2.10) and the group, and hands the result into Raft's settings without naming its type. The seed is an input, so a replay draws the same election timeouts, and the wall's ban on a random source holds: the generator reads nothing from outside *(reasoned)*. The `raft` crate's rules test (crates/raft-harness/tests/rules.rs) and its README's list of files that are not Go's take the new file; the port's Go-matching tests do not touch it;
- changing the port's hook to `&mut self` was weighed and not taken: the port follows Go's interface, and P1's byte-for-byte tests ride on it;
- the rest stands: no clock, no `static`, no address. CP7 stays whole: the kernel's own code takes no lock and holds no atomic *(reasoned)*.

### 1.3 Processes and files

A server is one process with one dir. In tests and in the example, three run on one machine, each with its own dir and port.

```
<dir>/
  lock                          the lock record, one line of text (SHAPES 6.1, 6.2, question 16)
  lock.<epoch>.<pid>.<n>        a side file, hard-linked onto lock, then removed (dir-lease.1)
  takeover                      the takeover marker (dir-lease.9)
  takeover.<epoch>.<pid>.<n>    its side file, the same way
  e<epoch>/                     this life's folder: only files of its own epoch (dir-lease.14)
    boot-<epoch>                the boot record (SHAPES 6.2)
    journal-<epoch>-<chain>     journal segments, 64 MiB, named by their first row's chain number (SHAPES 6.6)
    spare-<epoch>-<n>           the next segment, made ahead and not yet named (2.3)
    tape-<epoch>-<event>        the recorder's files, named by their first event's number (SHAPES 10.4)
    condemned-<epoch>           written when a flush failed (2.3, `journal.12`)
  retired-<epoch>/              an earlier life's folder, renamed, then read only (dir-lease.15, .17)
```

Every name under a life's folder carries its epoch, as SHAPES 6.1 has them. `lock` and `takeover` keep fixed names, as SHAPES 6.1 already does for `lock`: a claim by hard link works only onto a name every contender knows. Their side files carry the epoch being claimed. The live folder `e<epoch>/`, the spare segment, the condemned file and the side files are not in SHAPES 6.1 yet: section 3.1 adds them as draft edits.

Slice 1 never cuts the journal (SHAPES question 3), so retired folders stay. **Boot does not walk a chain of boot records.** A life can crash after it renamed the old folder and before its own boot record is on disk; the next life then finds a retired folder that no boot record names, and a walk by boot records would lose every folder before it. So boot lists the `retired-*` folders and reads them in epoch order, and each folder's end comes from the next folder's first chain number (2.5) *(a builder's pick; `journal.4`'s rule, a segment's end from the next segment's name, carried across folders)*.

## 2. How it works

### 2.1 Threads and queues

| Thread | Owns | Waits on | Hands on |
|---|---|---|---|
| main | JavaScript, `data`, app code | Node.js's event loop | line calls to the kernel thread (2.8) |
| kernel | Node: the groups, Raft, `flow`, the row store, the tape buffer | nothing while it has work; then a short spin, then a park until its next tick (2.2) | rows to the journal; frames to the link threads; full tape buffers to the tape writer; the wake; log reads and read-backs to the reader |
| journal | the journal's rows | a park, until something is put on its queue | durable marks to the kernel; each closed segment's index to the reader |
| segment maker | the spare segment, and its rename | a park, until asked | a spare made; a segment named and on disk |
| journal reader | read handles on flushed segments | a park, until something is put on its queue | rows read for `flow`, read-backs and boot rows to the kernel |
| link (1, 2 or 4) | its sockets; each link on one thread | its readiness loop, and a waker | whole frames, asks already read into parts, link up and down, and bytes sent, to the kernel |
| lease | the lock | a sleep of a part of the lease | a foreign lock record stops the process (`dir-lease.8`) |
| tape writer | the tape files | a park, until something is put on its queue | tape buffers back to the kernel, emptied |

**Queues.** One rule: the kernel thread never waits on a send, and nothing it is owed waits to reach it *(a builder's pick, fixing the first draft: bounded queues both ways between two threads can each wait on the other, so under PERF-09's load the kernel waited on a full journal queue while the journal thread waited to hand back its durable mark)*.
- **Out of the kernel thread** (rows to the journal, frames to each link thread, tape buffers to the tape writer, reads to the journal's reader, 2.3): each is a bounded `std::sync::mpsc::sync_channel`, and the kernel thread only ever calls `try_send` on it. A send that finds its queue full goes to that queue's **outbox**, a list the kernel thread keeps. On each pass of the loop an outbox is tried first, in order, before anything newer goes that way, so nothing is dropped or reordered.
- **Into the kernel thread** come four queues. The **line queue** holds the main thread's calls; the main thread waits for each answer, so at most one is in it. The **returns** hold durable marks, emptied tape buffers, rows read back, boot rows, `Sent` counts and links up and down: each answers something the kernel sent or a link it holds, so their number is bounded by what the kernel sent. Both are `mpsc::channel`, with no bound, so a thread that hands something back never waits. The **member inbox** holds frames from member links and the **ask inbox** frames from client links. Both are bounded. A link thread only tries to put a frame in: when its inbox is full it keeps the frame, stops reading that socket (so TCP holds the sender back), goes on writing, and tries again on its next pass, at most 1 ms later (a dial).
- **Back-pressure.** When any outbox passes its cap (a dial in bytes, first value 8 MiB a queue *(a guess)*), the kernel thread stops reading the ask inbox until every outbox is under half its cap. It goes on with the line queue, the returns, the member inbox and its ticks. It never stops reading member frames: a leader that hears no majority for an election timeout steps down (check-quorum), and Raft's own windows already bound them. A follower's rows not yet on disk are bounded by the leader's bytes in flight to it (`max_inflight_bytes`, a dial, first value 8 MiB). A leader's writes forwarded by its peers are bounded by its uncommitted cap (`max_uncommitted_entries_size`, a dial, first value 16 MiB); past it Raft drops the proposal and the asker gets a dropped proposal's answer (crates/kernel/DESIGN.md 2.7) *(checked: crates/raft/src/raft.rs, `Config` and `validate`)*.
- **A link's write buffer.** A link thread moves its queue into each link's own write buffer at once, so a slow socket never fills the queue. A client link's buffer is bounded by `flow`'s cap on that link, which closes the link `backpressure` past it, as in 1a (`subscribe.31`). A member link's is bounded by Raft's bytes in flight to that peer plus small frames, and by a cap (a dial, 64 MiB) past which the link is closed and dialled again.

**A wait.** The kernel thread waits in one place. With nothing to step, it spins a short while (a dial, first value 50 µs) watching its queues, and then parks (`std::thread::park_timeout`) until its next tick is due. Every thread that hands it something unparks it after the send, and a park after an unpark returns at once, so no wake is lost. No other call on the kernel thread can block. Its queues are held in a `Port` type whose only methods are `try_send` and `try_recv`, so a blocking send or receive does not compile there, and `io`'s wall fails a kernel-thread file that names a lock type, a blocking receive or a sleep (5.4, gate 3). No thread waits inside a channel's own receive: every thread parks or waits in its readiness loop instead. So std's channel never takes the short internal lock it uses to wake a receiver waiting in it *(reasoned: std's channel is crossbeam's design, whose sender takes that lock only when a receiver waits inside the channel; read in std's source at H6, and if it is taken anyway, the queues become `crossbeam-queue`'s ring with `park`, an allow-list crate, 7.2)*.

**How the counted pin counts it** ("no lock, no wait", 5.5). The pin is 0 blocks on the kernel thread outside its one park. The `Port` type and the wall hold it by construction; a counter in `io` around the park shows it on a run, counting a park begun while an input already waited, which wants 0. A paused ask inbox (back-pressure above, or the notices' wait in 2.8) is not a block, since the kernel thread keeps stepping. Each pause is recorded with its start, its length and its cause, and the pin's sheet shows their count and their total time beside the 0.

**The wake** is Node's effect, as in 1a (`main-wake.1`): at most one a step, and only once the main thread has taken since the last. The shell delivers it through the addon (2.8). While the kernel thread is busy it delivers at most one wake in 200 µs; when it goes idle it delivers at once (SHAPES 10.7's dial; P4-perf's `+cw` way *(checked: probes/p4-perf/best/README.md)*). After a wake, with nothing else to step, it spins before it parks (above), so the take the wake brings finds it awake (2.8).

### 2.2 The kernel thread's loop

```
loop {
  1. the returns: every durable mark, emptied buffer, row read back, Sent and link change waiting
  2. a line call, if one waits: one step
  3. one input, the member inbox and the ask inbox taken in turn (the ask inbox only when it
     is not paused, 2.1): one step; then back to 2, so a line call waits at most one step;
     after 4,096 inputs (a dial) the loop goes on to 4 even if more wait
  4. if 5 ms of steady time have passed since the last tick (a dial): one Tick step
  5. after each step, its effects, each a try_send with its outbox tried first: rows to the
     journal, frames to their link threads, a full tape buffer to the tape writer, the wake
     if Node gave one
  6. with nothing to step: spin up to 50 µs (a dial) watching the queues, then park until
     the next tick or an unpark (2.1)
}
```

Each input is one `Node::step`, which seals the open batch at its end, as in 1a *(checked: crates/kernel/src/node.rs, `step`)*. A frame of many asks is one step and one batch. **One input, one seal** stays in slice 1 *(a builder's pick, closing the first draft's open point "several inputs before one seal")*: PERF-09's frame sends up to 64 asks a frame (5.5), so a seal already covers many asks, and a seal over several inputs would make a line call wait for more than one step. If PERF-09 misses, a seal over several inputs is the named next cut; it changes no byte.

**How long a line call can wait** is one step, and a step is bounded so:
- a client frame is at most 4 MiB (`wire::frame::CAP`) and is one step; at P4's pace a frame holds a few asks;
- an apply: Raft hands at most `max_committed_size_per_ready` of committed entries a `Ready` (a dial, first value 64 KiB), and always at least one entry; Node seals a batch at 1 MiB at most (`links.4`, 2.7), so one step applies at most 1 MiB. 1a's world drive set 0 there, which the port reads as `max_size_per_msg`, 1 MiB, not as no cap *(checked: crates/raft/src/raft.rs, `validate`; crates/sim/src/full_drive.rs)*;
- a member frame is at most 4 MiB, a catch-up `APPEND`, and is one step, since the tape records whole frames (`input-recorder.2`);
- a picture of a million rows is one step (7.1, risk 6);
- a send never holds a step, since nothing on the kernel thread waits (2.1).

At P4's pace each of these is small. Flat out, one big apply or frame costs a waiting line call its whole length *(a guess: about 3 ms for 1 MiB of 100-byte records at P4-perf's apply rate)*. P4's frame does not run flat out (5.5). The named next cut, if H6's hop check (2.8) or P4's line shows it: a long apply or a long frame stepped in pieces, with a "go on" input on the tape between pieces, as P4-perf's apply took its lock 8 records at a time. It is a draft tape kind and kernel code, no new rule.

### 2.3 The journal

**One writer.** The journal thread is the only writer of the journal's rows, so rows land in the order Node gave them (`journal.1`). Node gives each row its chain number, counted on from boot, so a pointer to a row exists before the row is on disk (2.9, R12).

**Which rows need a flush.** A row needs one when an answer will wait on it: an entry row, a cut row, and a hard-state row whose term or vote changed. A hard-state row that only moves the commit needs none: a commit lost in a crash is learned again from the leader. This is the port's `must_sync`, as etcd's log flushes only when it says so *(checked: crates/raft/src/rawnode.rs, `must_sync`; crates/raft/src/raft.rs, the note on async storage writes: "if the MsgStorageAppend carries no response messages, durability is not required")*. Node marks each buffer it hands the journal "flush" when any of its rows needs one (2.6).

**A round.** Take every buffer queued, up to a round's cap (a dial, first value 4 MiB); write their bytes at the segment's end with one positioned write (`write_all_at`, which writes again after a short write: `journal.6`); then, only if a buffer in the round is marked "flush", one `sync_data` (`fdatasync`), and post `FsyncDone` with the chain number of the last row it covers. A flush covers every row written before it began, so a round with no marked buffer posts nothing and the next flush covers its rows. Rows queued while a flush runs go into the next round (`journal.2`). One flush a round is group commit: at PERF-09's rate a flush covers thousands of rows *(reasoned)*. In PERF-08's frame, one write in flight, a write costs one flush, its entry row's; the commit-only row after it rides the next write's flush. The first draft flushed every round, which put a second flush on the leader for each write, against a bar of one flush, one round trip and 0.5 ms *(reasoned from E-01's three-writer p50 of 289 µs and p99 of 676 µs)*. A round that writes into a new segment first flushes the old one if it holds rows not yet flushed, since one durable mark names one place in one stream.

**Segments.** 64 MiB each (SHAPES 6.6's guess), made at full size before use (`journal.18`), by `fallocate` (mode 0: the blocks reserved and the size set, nothing written) *(a builder's pick, weighed)*:

| | `fallocate` (picked) | 64 MiB of zeros written | Zeros written a little at a time |
|---|---|---|---|
| Against the floor | the layout C itself is measured on: `fio` lays out its files with `fallocate` by default (`fallocate=native`) | E-01's slowest with three writers: 868 µs at p99, against 610 for a file grown as written and 676 for `fio`'s own layout | as zeros |
| Bulk writes | none | 64 MiB written and flushed every segment, about once a second at PERF-09's rate; E-01 saw one bulk writer make each small flush wait 0.25 to 0.9 s | spread out, but every byte written twice |
| Needs | a safe call to `fallocate` from an outside crate; `std` has none | `std` only | `std` only |

*(checked: E-01's README, the probe layouts and the bulk writer; E-02, where segments made ahead raised the ceiling 1.3 to 1.9 times with big batches.)* The first write into a reserved block costs a little metadata at its flush; `fio` pays it too, so it is inside C *(reasoned)*. H3 records on the cloud box a small flush's p99 with a segment being made beside it and without, so the pick is read and not only reasoned.

`io` forbids `unsafe`, so the call goes through `rustix::fs::fallocate`, a safe function over the system call (or `nix`'s; picked at H1 by the allow-list's licence and size). That crate joins card 0017 question 2's list under option A. Under option B, `fallocate` is one more function in `io`'s counted set; under option C, segments are made by zeros written a little at a time (64 KiB every 1 ms, a dial), and E-01's three-writer cost is read at H11.

**The segment maker**, a thread of its own, keeps one spare ahead: `spare-<epoch>-<n>`, reserved, its header written, flushed, and the folder flushed (`journal.11`). When a round's write leaves less than a margin free in the current segment (a dial, at least one round's cap), the journal thread picks the next segment's first chain number N, the last row written plus one, and tells the maker, then flushes its round as usual. The maker renames the spare to `journal-<epoch>-<N>` and flushes the folder while that flush runs, then makes the next spare. The next round starts in the new segment once the maker says the rename is on disk, so the rename and its folder flush are off the write path; if the maker is late, the journal thread waits for it, and the wait is recorded. A row never crosses two segments, and a segment ends where the next one's name says (`journal.4`).

**A full disk** shows only when a spare is made (`journal.18`), one segment ahead. Slice 1 has no reserve (`journal.13` to `.15` are slice 2's), so the process stops loudly with `disk-full` (71) on its error stream and in its health row *(a builder's pick: a named refusal for what slice 1 leaves out, BUILD 3.2; the name is in SHAPES 11.7)*.

**A failed flush condemns the dir** (`journal.12`). The journal thread posts it; the process stops acknowledging at once, the tape writer writes what it holds, and the process stops loudly. It writes `condemned-<epoch>` if it can, and a boot that finds one in any retired folder refuses the dir, naming slice 2's healing, since the copies come back as new copies only then. SHAPES 11.7 has no name for this refusal, nor for a tainted group (2.5): both are owner points (7.3).

**Reads go to a reader thread of their own**, the journal reader, never to the journal thread, so a read never holds up a flush round. It reads only rows below the durable mark, through its own read handles, so it never meets a torn row. It serves `flow`'s log reads for a reader below its ring (tape kind 21, as in 1a), Raft's read-backs for a voter below the memory floor (pick 11, kind 21's new form 4, 2.6 and 3.3), and boot (2.5). For each segment it keeps each group's first and last index: built at boot for the segments read then, and handed to it by the journal thread for each segment it closes, so a read opens one segment and scans it *(reasoned: a map of every entry would grow by about 16 bytes an entry)*.

**`journal.9`** (group segments and their indexes) has no code in slice 1: slice 1 writes no group segments. It stays a slice-1 rule with no site until slice 2 (7.3).

### 2.4 The dir and its lock

`io` holds `dir-lease.1` to `.18` with the standard library only *(reasoned: `std::fs::hard_link`, `rename`, `File::sync_all` on a folder, and reading `/proc/<pid>/stat` and `/proc/self/ns/pid`)*:
- the lock record (one line: pid, the process's start time from `/proc`, the machine's boot id, the pid namespace, the epoch, a touch time) is written whole to a side file, then hard-linked onto `lock` (`dir-lease.1`); the lock comes before the boot record is read (`.2`);
- a record from another machine is never taken over (`.3`); in the same pid namespace the holder lives while its pid lives with that start time (`.4`); in another, only a lease untouched for a whole lease is stale (`.5`), and the taker waits for the next touch first (`.6`);
- the lease thread touches the lock (`.7`) and stops the process if the record is no longer its own (`.8`);
- a takeover runs under a marker claimed the same atomic way (`.9`), looks at the lock again under it (`.10`), and a stale marker is moved by a rename and a look, never a plain unlink (`.11`); a release removes only its own record (`.12`);
- a new holder takes a higher epoch (`.13`), writes only files of its epoch (`.14`), renames the old folder to `retired-<epoch>` (`.15`), writes and flushes a boot record naming it and a bound on what it reads there (`.16`, 2.5), reads it never past that bound and never writes there (`.17`); files roll by a new file and an unlink, never by cutting a file in place (`.18`).

v4 held these rules in TypeScript *(checked: server/DESIGN.md; v4's shell)*. Nothing is copied: CLAUDE.md lets small TypeScript pieces come from v4, and these are Rust, written from the ledger's texts.

Every disk call goes through one seam, `io::disk::Disk`, so tests swap in `FaultDisk`: it fails a flush, writes short, loses what was not flushed at a planted crash, or fills the disk, on cue. The product has one form of it, `RealDisk` *(a builder's pick: the faults `journal.6`, `.11`, `.12` and `.18` need cannot be made on a real disk in a test)*.

### 2.5 Boot

1. **Take the dir.** Take the lock and a new epoch E (2.4). If a live folder `e<k>/` is there, rename it to `retired-<k>` and flush the dir's folder (`dir-lease.15`, `journal.11`). Make `e<E>/`; write and flush `boot-<E>`, naming the retired folder's epoch (0 for none) and, in field 3, a bound named before the folder is read: the sizes of its journal segments laid end to end in chain order, as they stand at the rename (`dir-lease.16`). With segments made at full size this is a bound, not where the rows end. Flush `e<E>/` and the dir's folder.
2. **Refuse what slice 1 cannot read.** A `condemned-*` file in any retired folder refuses the dir (2.3). A file whose version boot cannot read refuses it, naming the file (`journal.17`). A file whose member id (SHAPES 6.2 field 6, the disk incarnation) is not the dir's refuses it as a condemned dir is refused (2.14), naming the file, since a file of another dir was put here by hand.
3. **Read the folders in epoch order.** The journal reader lists the `retired-*` folders by epoch and passes over any with no journal segment (a life that crashed before its first segment). Each folder is read in chain order up to the first chain number of the next folder that has a segment, less one: a folder's end is the next folder's first chain number, as a segment's end is the next segment's name (`journal.4`). The newest is read to where its chain stops (`journal.3`), and a torn last row there is cut (`journal.5`): not in place, since the folder is read only and files are never cut short (`dir-lease.18`), but by starting this life's chain on from the last good row, so the rows after it are never read again. No folder is read past its own boot record's bound, where one names it (`dir-lease.17`). A folder whose chain stops before the next folder's first chain number has lost rows that a boot before read: a row that cannot be read (`journal.16`). Rows past that number in an older folder, rows a crashed life wrote that the next life never read, are never read. Each segment file read is flushed (`sync_data` on its read-only handle) before Node acts on its rows *(found while fixing the end: rows a crashed process left unflushed are still in the page cache and read like any other row; if the machine then lost power, this life would have voted on rows that are gone; reasoned, and Linux allows a flush through a read-only handle, checked at H3)*. Boot runs the cut rows in order (`journal.8`): a cut row drops its group's entries above the index it keeps. A row that cannot be read before the end taints every group with a row after it (`journal.16`). A tainted group cannot be repaired in slice 1 (repair from a peer is slice 2's), so boot stops loudly, naming the groups (its refusal name is an owner point, 7.3).
4. **Fix this folder's start.** Before Node steps any input, the journal thread makes this life's first segment, `journal-<E>-<C>` with C the last good row's chain number plus one, and flushes `e<E>/`. So this folder's first chain number, which ends the folder before it, is on disk even if this life writes no row.
5. **Hand the rows to Node.** The rows go to the kernel thread as boot inputs (tape kind 6, in pieces, 3.3). Node sets each group's term and vote from its hard-state rows, and its commit as the highest commit any row read so far gave. It applies each entry up to that commit as it comes, so the row store fills; the entries above go into Raft's storage as the tail. Then it makes each group's `RawNode` with `applied` at the last entry applied, and storage starting just after it, holding the term of the entry at its floor (2.6) *(reasoned: entries up to a commit on disk are committed, and applying them is what Raft would hand out next; the tail above may still change)*.
6. Then the links open and ticks start.

Boot time grows with the whole log, since slice 1 never cuts it. At an apply of about 1 µs a record, ten million records take about 10 s *(a guess)*. Slice 2's local snapshots end this (7.1).

**`dir-lease.16` and `.17`'s text** says "end offset". With segments made at full size, no end can be named before the folder is read; the page writes a bound there and takes the end from the next folder's first chain number. Both rules hold as written with "end offset" read as that bound, and H2 and H3 build them so. Whether their text should say so is the owner's (7.3); no step waits on it.

### 2.6 Raft inside Node

**One `RawNode` a group**, two a resource. The three voters come from a `ConfState` made at founding; slice 1 writes no member-change entry *(checked: BUILD 3.4's L1 leaves growth, healing and learners out)*. Each voter's Raft id is its peer id (2.7).

**Its settings**, as 1a's world drive set them: election 10 ticks, heartbeat 1, pre-vote on, check-quorum on, proposals not forwarded (Node forwards writes itself), the logger left `None` *(checked: crates/sim/src/full_drive.rs)*. Then, for the shell: async storage writes on; `max_size_per_msg` 1 MiB, as 1a; a batch sealed at 1 MiB at most (`links.4`, 2.7); `max_committed_size_per_ready` 64 KiB, `max_inflight_bytes` 8 MiB and `max_uncommitted_entries_size` 16 MiB, each a dial (2.1, 2.2). **A Raft tick's length is a `NodeOpts` dial**: the world keeps 1 ms, so no seed line moves for it, and the shell sets 50 ms (2.10).

**Async storage writes** (etcd's mode, which the port carries *(checked: the port's `async_storage_writes` and its tests)*). The leader sends its entries to followers at once, while its own disk write runs, so a commit costs about one flush and one round trip, not two flushes *(reasoned: PERF-08's bar is the flush plus the round trip plus 0.5 ms)*. In this mode a `Ready` is handled as the port says, not as 1a's world drive did *(checked: crates/raft/src/raft.rs, the note on `async_storage_writes`; crates/raft/src/rawnode.rs, `advance`, which panics in this mode, and `new_storage_append_msg`)*:
- **Node never calls `advance`.** From a `Ready` it reads the soft state (gained, lost, the leader known), the read states, and the messages. It takes entries, hard state and committed entries only from the two local messages among them, never from the `Ready`'s own `entries`, `hard_state` and `committed_entries`, which repeat them and would be written twice.
- **A message to a peer** becomes a frame at once.
- **A `MsgStorageAppend`** (to the local append thread): in the same step, its entries and hard state enter Node's storage type, and its rows go to the journal: a cut row first if the entries replace a tail (`journal.7`), then one row an entry (an empty entry too, 3.1), then a hard-state row if it carries one. The buffer is marked "flush" when the port's `must_sync` says so (2.3). Its answers (votes, append answers, and the answer to itself) are kept until the durable mark reaches the last row needing a flush that Node has handed out so far, this message's or an earlier one's. A message with no rows of its own, such as an answer about entries Raft already holds, waits so too: the port asks that answers to one local thread keep their order, and that every earlier append's writes be on disk before them. Then an answer to itself steps back into the `RawNode`, and each answer to a peer becomes a frame. So nothing that depends on a term, a vote or an entry leaves before it is on disk (`raft-term-vote.1`, `raft-log.8`), and the leader counts its own copy only once its flush has landed (`raft-commit.4`). These ids are the port's; the shell's one duty is to hand `FsyncDone` only after the flush, which a crash test plants (5.4).
- **A `MsgStorageApply`** (to the local apply thread): the kernel's apply (the row store, the notices, `flow`'s feed) runs in the step, then its answer steps back into the `RawNode` at once, since an apply need not be on disk first. A held apply (2.8, the notices' wait) keeps its message and steps it later.

The code that turns `Ready` into facts moves from `full_drive.rs` into `kernel/src/consensus/`. The door's facts (appended, committed, an entry to apply, gained, lost, dropped, cut, the leader known, a read index) stay inside Node as calls, so the groups' code does not change. `NodeIn::Raft` and tape kind 18 go at H4c *(reasoned: kind 18 was 1a's stand-in, SHAPES 11.10)*. The leader-path worlds keep driving `kernel::Group` with facts, as they test the judge and the apply, not Node.

**The log in memory** (pick 11). Each group's Raft storage is Node's own type. It keeps entries from a floor up, and the term of the entry at its floor, as etcd's memory storage keeps one entry before its first, so Raft can name the entry before the first it sends. The floor is the lowest of: this copy's applied index, and on a leader each voter's match index (a voter that is down keeps its last one). A dial caps the bytes kept (first value 64 MiB); past it the floor rises above the slowest voter's match, but never above the applied index. An entry below the floor leaves memory; it stays on disk. Without a floor the log would grow in memory with every write: at 1,000 writes a second, about 13 GB a day a process *(a guess: about 150 bytes a record)*.

**Read-backs.** When the leader must send a voter entries below the floor, its storage answers "compacted"; the port then asks for a snapshot, which the storage answers "not yet", so the port waits and sends none *(checked: etcd's `maybeSendAppend` at c51f010, which the port follows)*. Node learns which voters wait so from the port's progress view (`RawNode::with_progress`), read at each tick: a voter whose next index less one is below the floor. For each, it asks the journal reader (2.3) for the entries from that voter's next index less one up to the floor, at most 1 MiB a read, and keeps of the first only its term. The rows come back as an input (tape kind 21, form 4, 3.3) and go into storage below the floor, **pinned**: the memory cap does not raise the floor over them until that voter's match passes them, so they stay until they are sent and taken. The port sends them on its next try. At most one read-back is in flight a voter *(reasoned; H4b's test: a voter down past the floor comes back and catches up, with the memory cap set low)*.

**CP1 with Raft in Node** (crates/kernel/DESIGN.md 5.5; BUILD 4.2's "the steady state allocates nothing", a counted pin). CP1's record half does not change: no heap call a record in steady state. Its batch half, at most one heap call a batch (the buffer Raft keeps), does not hold for the port as it stands *(checked: crates/raft/src/rawnode.rs, `ready_without_accept` and `new_storage_append_msg`; crates/raft/README.md, "Known costs")*. On a leader each batch's bytes are copied about ten times: into the `Ready`'s entries, the storage message's entries, each follower's `MsgApp`, the clone of the messages in each `Ready`, the committed entries, and the apply message and its answer; and each `Ready` makes fresh vectors. So H4b cuts the port's steady path, with its Go-matching tests kept green: an entry's data becomes a shared handle with no copy on a clone (the README's "left to slice 1"; its form, a reference-counted slice or `wire`'s own, picked at H4b, holds no atomic); a `Ready`'s messages are taken, not cloned; and its vectors are reused. A batch enters Raft as one entry whose data is the sealed buffer, moved in, not copied. `src/consensus/` joins CP1's scan (`tests/alloc.rs`), and the `tally` check feeds whole batches through Raft. The bar is not loosened: one heap call a batch at most, the entry's handle. If the owner allows the counting allocator (kernel 7.3 item 12), it reads the whole path; until then the scan lists each of the port's calls left on the steady path, with its reason. A miss goes to the owner, never into a looser bar.

**A transfer.** Slice 1 starts a leadership transfer only from a test setting (the hand-overs and hand-back that start one in production are slice 2's). So `TIMEOUT-NOW` moves into slice 1 (3.2). While one runs, Node reads the port's `lead_transferee` and refuses a write that arrives with the target's name (`raft-leader-transfer.2`, its site moving from 1a's world to the kernel, with no switch, as server/DESIGN.md 4.4 counts it).

**Writer time** (`writer-time.1`, `.2`, no switch, server/DESIGN.md 4.4). A `PING` carries its sender's wall clock (SHAPES 7.3). Node keeps, for each peer, the last reading and its own steady clock when it came, and carries the reading forward by its own steady clock (`.1`). A leader's writer time is the median of its own clock and those carried forward (`.2`). In 1a the world gave writer time (`writer-time.3`'s site stays). A link's first frame after `HELLO` is a `PING`, so a reading exists before the first write *(reasoned)*.

**Pings** (`link-pings.1`). Node sends a member it shares a group with a `PING` every `ping.ms` (100 ms, a dial) when no other frame went that way, which it knows from its own frames out. A follower answers every heartbeat, so by that rule alone it would send its leader no `PING` while heartbeats flow, and the leader would carry one old reading forward for ever. So Node also sends each member a `PING` at least once a second (a dial), whatever else went, and every reading stays at most a second old *(a builder's pick; found at the page's review)*.

*As built at H4b* (2026-12-17; the builder's picks, written before the code):
- **The mode.** `NodeOpts.consensus` is `Outside` (1a's door: the world drives Raft and steps facts in as kind 18) or `Inside` with its dials. The world and every test written before H4b give `Outside`, so no seed line moves. Under `Inside`, a kind 18 fact is the caller's fault (a panic after its record, as the door's are); under `Outside`, so are the new inputs below.
- **Where the code lives.** `kernel/src/consensus/`, the only files that name `raft` (1.2): `mod.rs`, one copy a group (its `RawNode`, the `Ready` drain, and the same door inputs `Outside`'s facts give); `log.rs`, Node's storage type; `verbs.rs`, Raft's messages to and from SHAPES 7.4's verbs, with `links.7`'s marker; `ping.rs`, the pings. Writer time is `kernel/src/time.rs` and the transfer's refusal is in `route.rs`, as section 4 says; neither names `raft`. The storage is shared by the `RawNode` and Node as etcd's memory storage is, by a reference-counted cell (`Rc<RefCell<_>>`): no atomic and no lock.
- **Settings.** Each voter's Raft id is its peer id (the cluster's list gives them). A copy's random source is `raft::seeded`, seeded by FNV-1a 64 over `NodeOpts.seed`, the resource id and the group, so a replay draws the same timeouts. `seeded.rs` also gives a `Config` with that source in it, which the kernel fills field by field, so no kernel file names the source (the wall's ban on `rand` holds). The dials and their first values: the Raft tick's length (`tick_ms`, 50; a test gives 1), `max_committed_size_per_ready` 64 KiB, `max_inflight_bytes` 8 MiB, `max_uncommitted_entries_size` 16 MiB, the memory cap 64 MiB, `ping_ms` 100 and the longest gap between pings 1,000 ms. A `Tick` gives each copy one Raft tick for each whole `tick_ms` of steady time since the last, at most one election timeout's worth (10) at once; the life's first `Tick` gives none.
- **A copy starts** when Node opens a resource (call 8): both groups, each on an empty log whose voters are the cluster's servers (slice 1: every server holds every group, as 1a), applied 0. Node then steps its group as `Outside`'s start does: the leader known (term 0, none), then `Committed` at 0. A start from the journal is boot's (2.5, H6).
- **The drain.** After each step that touched a copy (a tick, a Raft message, a proposal, a read index, an answer stepped back), Node drains it in the same step, `Ready` by `Ready`, never calling `advance`, in `Outside`'s order of facts: lost or gained (the tail from the log as it stood before this `Ready`), the leader known, then each message in the `Ready`'s order, the commit index when it rose, the applies (from `MsgStorageApply` only), then the read states (one whose context names another life is dropped). A message to a peer becomes a verb in this step's frame to that peer's newest member link, and is dropped if none is up: Raft sends again by its own timers. A read index's context is the first 8 bytes of `NodeOpts.seed`, which name the life, then the point.
- **Rows.** A `MsgStorageAppend` puts its hard state and entries into the log, and hands rows out in a new `NodeOut` field, in order: a cut row first if its entries replace a tail, one row an entry (an empty one too), then a hard-state row if it carries one. A row is not bytes yet: it is its chain number, its group and what it holds (an entry's index, term and batch; a hard state; a cut's first index), since the entry row's bytes are H3's. `NodeOut` says "flush" when any row of the step needs one (`must_sync`). Chain numbers count on from `NodeOpts`' first chain number (1 for a new dir; boot gives it at H6).
- **The durable mark** comes in as an input, tape kind 4 with its new body (the chain number). The answers a `MsgStorageAppend` carries wait, in order, until the mark reaches the last row needing a flush that Node had handed out when it came; then an answer to Raft itself steps back in, and each answer to a peer becomes a frame. A mark that falls, or names a row not handed out, is the caller's fault.
- **Reading a member's Raft verb.** On a member link, under `Inside`, `link.rs` hands each Raft verb to `consensus/verbs.rs`, which reads it under `links.7`'s bound (`rule!`, on: 2^62 - 1; off: the largest `u64`); a refusal closes the link `bad-shape`, as any bad message does. A message whose `from` is not the link's member, or whose `to` is not this server, closes the link the same way. One for a resource not open here, or a group past 1, is dropped: a peer may open a resource first. Under `Outside`, and on a client link always, a Raft verb closes the link, as in 1a.
- **The floor and read-backs** as above, with two picks: the floor is worked out at each tick, and a read-back is asked as a new `NodeOut` field (the group, the voter, the first index and the last), answered by tape kind 21's form 4, whose link and sub number are both 0 (SHAPES 10.4). The read-back's entries carry their bytes in the input, as `Outside`'s applies do.
- **The transfer** is started by a test dial, `transfer`: a group and a server, and a copy that gains that group transfers it to that server at once. While the copy's `lead_transferee` names a server, `route.rs` refuses each write that arrives for the group `moved`, naming the target (`raft-leader-transfer.2`, no switch). A proposal Raft drops anyway gives `Outside`'s `Dropped` with that target.
- **Writer time** (`kernel/src/time.rs`): a member's `PING` gives its clock; Node keeps, a server, the last reading and its own steady time then, and carries it forward by the steady time since (`writer-time.1`). A leader's writer time at a seal is the median of its own wall clock and each reading carried forward; with an even count, the lower of the two in the middle (`writer-time.2`). The batch's clock never goes back, as before (`writer-time.3`, 1a's site).
- **Pings** (`consensus/ping.rs`, `link-pings.1`, a switch; off, none): at each tick, a member with a link up gets a `PING` when nothing went on that link for `ping_ms`, or no `PING` for the longest gap. Its bite at H4b is a Node test; the quiet cluster's comes at H6 (section 4).
- **The raft-door table** is `crates/kernel/tests/raft_door.rs`, its rows as 5.3 lists them, each a short run of inputs to one `Inside` Node with its peers' messages written by hand, and the frames, rows and answers wanted. `links.7`'s bite reads the golden files `bad-raft-*-2-62` through Node's read.
- **CP1's cuts** (above): an entry's data becomes a reference-counted buffer with no atomic, which a proposal moves the sealed batch into (one heap call); a `Ready`'s messages are taken from Raft, not cloned; the `Ready`'s vectors are reused. The port's Go-matching tests and `raft-datadriven` are the proof that nothing else moved.

**H4b is built** (2026-12-17; commits `95970aa4` the picks, `c23c19e6` the tape's bodies, `b27a0d87` `seeded.rs`, `9106903d` the wall's `raft` edge and the verbs, `68cc7c08` `Inside` and the raft-door table, `1829c6a8` the transfer, writer time and pings, `489806f0` the floor and the read-backs, `d7028886` the port's cut, `2a04d672` CP1's scan, `7fd4c547` a stale read-back's pin, `f5c9001c` the bench's lock file, `77f50ccd` the marker test's walk of `consensus/`). `kernel/src/consensus/`: `mod.rs`, 783 lines (the copies, the drain, the rows, the durable mark, the floor and the read-backs), `log.rs` 170, `verbs.rs` 302 (with `links.7`'s marker), `ping.rs` 50 (`link-pings.1`); writer time in `time.rs`, the transfer's refusal in `route.rs`; `wire`'s tape bodies of kinds 4, 6 and 21's form 4; `raft`'s `seeded.rs`. Node takes two new inputs, the durable mark (kind 4) and a read-back's answer (kind 21's form 4, with the entries' bytes and chain numbers), and hands out two new fields, the rows (with "flush") and the read-backs asked. Tests: `tests/raft_door.rs`, 1,061 lines, 17 rows and two bites: a vote's hard state held for the mark, an append with only answers behind earlier rows, a commit-only hard state with no flush, marks before and after and the caller's faults, a leader that counts its own vote and entry only once flushed, where a member's verb is read, `links.7` through Node's read of the golden files at 2^62, three `Inside` Nodes that elect a leader by their own timers and answer a client's write once a majority holds it, the transfer's refusal, writer time, the pings, the tick's length, and a read-back asked, pinned, asked again after a short answer, sent and let go *(counted: `git show --numstat`; 3,445 lines added against the row's guess of 2,200; the door table and the tape's goldens are most of the difference)*. What turns green: the raft-door table, Node's tests, the wall's test with the `raft` edge, P1's tests, `raft-datadriven` (`ok raft: 41 of 41 etcd files`) and the differential fuzz on etcd's Go code (300 base scripts, and 300 with read indexes and restarts), CP1's scan over `consensus/`; every gate of 1a as before, as the world stays on `Outside`. Gate 10 does not reach Node's markers (`kernel-events` and `lead-plants` drive groups, not Node), so `links.7` and `link-pings.1` bite in the door table, as Node's other markers bite in Node's tests. Two parts are not met, each an open point (7.2): CP1's batch half, and the leader's seal at 1 MiB (`links.4`'s batch half).

### 2.7 Links

**Member names and peer ids.** Each member has a **member name**, worked out from the founding settings: two FNV-1a 64 hashes over the project and the member's address in `hosts`, as a resource's id is made from its project and its name *(checked: crates/kernel/src/node.rs, `resource_id`)*. Every member can work out every other's name from `hosts`, so a `HELLO` is checked with no exchange *(a builder's pick)*. In slice 1 a member's `HELLO` carries its member name in field 5, which SHAPES 7.3 calls "member id" (a draft edit in words, 3.2). It is not the disk incarnation that SHAPES 6.2's field 6 calls the member id: that one is random, drawn once a dir (2.5, 3.1), and in slice 1 nothing checks it against a peer; slice 2's `disk-incarnation.*` ties the two. **A member's peer id**, its Raft id (`u64`, the boot record's field 4), is the first of its name's two hashes. A peer id of 0, or two members of `hosts` with one peer id, refuses the start with `config` (120), naming `hosts` *(a builder's pick for slice 1; SHAPES question 5 stays open, for the disk incarnation and for sessions, and its draft of random ids waits for the founding model)*.

**Who dials.** The lower member name dials the higher, so two servers never dial each other at once (closes server/DESIGN.md 7.2, "who dials a member link"). A member's `HELLO` is checked against the list before Node hears of the link (closes 7.2, "a member link's `HELLO` is not checked"); a peer of another project is refused (`links.2`, code `wrong-project`, 123).

**One port** (`links.1`): members and clients both dial it, and `HELLO`'s role says which. It listens on 127.0.0.1 only, unless a test setting opens it (`links.6`); asked to listen elsewhere without that setting, the server refuses to start with code `config` (120), naming slice 7's door.

**A link thread** runs one readiness loop over its sockets (Linux epoll, through `mio`). Each new link goes to the thread with the fewest. On a readable socket it reads into the link's buffer and cuts whole frames by their length: a header that fails its checksum, a frame past the cap, or a Raft batch past its cap closes the link with a code, and nothing reaches the kernel (`links.3`). `links.4`'s two caps, read at the link thread: every frame, a catch-up `APPEND` among them, is at most 4 MiB (2^22 bytes, `wire::frame::CAP`), read from its length before its body; and each batch inside an `APPEND` is at most 1 MiB (2^20 bytes), read from the batch's own length as `wire`'s Raft reader walks the entries. SHAPES 1's "1 MB" and "4 MB" are read as MiB, as `wire::frame::CAP` already is (a draft edit in words, 3.2) *(a builder's pick)*. For a client's `ASK` it reads the ask into its parts with `wire`'s reader, and hands the kernel the frame and its parts together; the kernel takes parts and never parses an ask itself (`links.8`). A replay reads the frame's bytes from the tape and calls the same pure reader, so the parts are the same *(reasoned: the reader is `wire`'s, `no_std` and pure)*. A Raft verb with a term or an index at or past 2^62 does not decode (`links.7`, in `wire`'s Raft reader).

On a writable socket it writes the frames queued for that link with one vectored write, the shared parts of a fan-out frame in place (`flow` seals a frame over parts several frames share, `wire::frame::seal`). It counts the bytes the socket took and posts them to the kernel (`Sent`, tape kind 20).

**A dead link.** No TCP keepalive: a link that has heard nothing for 10 × `ping.ms` (a dial) is closed by the link thread, and Node hears `LinkDown` (closes 7.2, "a half-open member link"). A restarted server dials again, and the newer link wins (`links.1`).

**`HELLO`'s member list.** In slice 1 the list is `hosts` (the API's "members by hand, when the directory is off") *(checked: the API page's `ProcessOptions`)*; the three servers start with the same three addresses. No new option a user reads.

### 2.8 The line, the addon, and how the main thread reads

**What the addon gives.** The world's WASM line already takes every call through one function, `LineStep(kind, input, buf) → number`: the call's tape kind, its input in SHAPES 10.1's bytes, and the caller's buffer to fill *(checked: world/line.ts)*. The addon gives the same function, so `server/line.ts` installs a line made over it outside a world, as `world/line.ts` makes one over WASM (closes S5's refusal "the addon comes in slice 1b", and server/DESIGN.md 7.2's "open outside a world"). It also gives `start(settings)`, `stop()` and the wake: a JavaScript function the kernel thread calls through a Node-API threadsafe function. That is about 14 Node-API functions *(reasoned: P4's addon declared 7, and the threadsafe function, the reference to the wake and the module's entry add the rest)*.

**A call.** The main thread's call posts the call (kind and input, copied) to the kernel thread's line queue, unparks it, and waits for its answer, spinning for a short while (a dial, 20 µs) and then parking. The kernel thread steps it after the step in progress, before any other input (2.2) and puts the result, and any bytes, into the answer. The main thread copies the bytes into its buffer and returns. No pointer to JavaScript's memory crosses to the kernel thread *(a builder's pick: one copy of a take, small at P4's pace, for no shared buffer; a zero-copy buffer is the named next cut if P4's line misses)*.

**Why reads go to the kernel thread** (pick 6). ROWSTORE part 2 planned main-thread reads with no lock: atomic words, marks, saved copies, a second look. Its own text notes the probes held the store behind a read-write lock instead *(checked: ROWSTORE part 2)*. The kernel crate allows no atomic and no lock (CP7), so part 2's plan changes the kernel's wall. Weighed:

| | (a) Reads are kernel inputs, served between steps (picked) | (b) Atomic words in the kernel, read by the main thread | (c) A copy for the main thread, handed at each take |
|---|---|---|---|
| How | Every line call is posted to the kernel thread and stepped there, as in 1a | ROWSTORE part 2 as written: places, key tables and long rows in shared atomic words; marks and a second look | The addon keeps a second row store on the main thread's side, fed the changed rows at each take |
| The kernel's wall | unchanged | changed: atomics and shared ownership (`Arc`) in the kernel, safe Rust only | unchanged |
| PK1 to PK6 | unchanged | every edit sets a mark and saves a copy with atomic stores: a cost on every apply *(a guess: some per cent; to time)* | the kernel thread copies each changed row out at each take: PK1 is already past its bar |
| P4's batch line | a call waits at most one step, and pays a hop to the kernel thread and back; both are new against P4's measured form (below) | no wait | no wait; an apply of each change on the main thread |
| `data`'s reads in sync | one round trip a call; a pass of a million rows is many calls, each a step | free of the kernel thread | free |
| The tape (`input-recorder.6`) | holds as written: each call is an input, in order | reads happen between steps, so each read needs a number to place it, and a replay must give the same bytes | holds for the copy's feed; reads are the copy's |
| Code moved | none | the row store's layout, the key index's growth and long rows rewritten for shared memory | a store in the addon, a feed in the kernel |
| Simulator checks | as 1a's | cannot see the races: the mark model, ThreadSanitizer nightly | the feed is a kernel effect; the copy is a second store to hold equal |
| Model owed | none in 1b | the mark model (slices.json), with three plants | a model of the copy's equality, or a monitor |

(a) is picked: it keeps the kernel's wall, the tape and the simulator's checks as they stand. It is not the form P4 measured. P4-perf's apply took the store's write lock 8 records at a time and gave way to readers between, its take never waited (it told nothing rather than wait for the lock), and its take crossed no thread *(checked: probes/p4-perf/best/src/engine.rs, `apply_chunked` and `try_whole`; ROWSTORE part 2)*. Under (a) every line call is a hop to the kernel thread and back, and can wait for a step in progress (2.2). Two hops cost about what E-01's loopback round trip does, two thread wakes: 31 µs at p50 and 58 µs at p99 on a cloud box where an idle core takes about 25 µs to wake, and WSL2 is a virtual machine too *(checked: E-01's README)*. A turn makes at least a take and a hand-in.

**The case most at risk is the running sum**, not the method calls: P4-perf read it at 0.226 ms, and 0.288 ms with the wake counted, against the 0.3 ms line, so it has 12 µs of room at a million rows (and none at 10,000 rows, 0.304) *(checked: probes/p4-perf/best/README.md, finding 5; probes/README.md, P4 again)*. The method-call case read lower in P4-perf and has more room.

**The cuts, built from the start** *(a builder's pick, each inside pick 6)*:
1. **The line queue is checked after every step**, not once a loop (2.2), so a call waits at most one step, and a step is bounded (2.2).
2. **Raft's committed entries are capped a `Ready`**: `max_committed_size_per_ready` is a dial, first value 64 KiB (2.2).
3. **A short spin after a wake.** With nothing else to step, the kernel thread spins up to 50 µs (a dial) before it parks, so the take the wake brings finds it awake and pays no thread wake; the main thread spins up to 20 µs (a dial) for each answer before it parks. Neither spins while it has other work.
4. **A take says when nothing follows it.** A take's items end with a new item, kind 13, "more", only when the take stopped because the next item did not fit the buffer. A take without it left nothing behind, so the main thread stops taking there, with no empty take after it (a draft edit to SHAPES 10.1 call 2, 10.3 and 10.7, 3.4). The counted pin's text, "after a wake the main thread stops taking at the first take that finds nothing" (slices.json), is read more strictly: no take after one that left nothing behind. Built at H4c with the world's line, so seed lines move once.

So the usual turn is one wake, one take that finds the kernel thread spinning, and one hand-in.

**The thread hop, timed at H6, before the addon (H8)** *(its frame fixed now, before any run)*. In `bare` (1.1), a stand-in main thread in Rust makes the line calls a turn makes, after each wake: the take, then a hand-in of one write for each ask to run that the take brought up. It times each call from its post to its answer, in 0.5 µs buckets. Four cases, as P4's three and one more: idle (one write a second); P4's pace, 50,000 plain writes a second from `load` over a million rows; the same with 10 % of the asks calls; and the same with a running sum's notices (the listen call on, whole rows). Each 60 s, three runs, the p99 over the three pooled. The p99 of a turn's calls is read against the room the running sum leaves, 0.300 − 0.288 = 0.012 ms, derived from P4-perf's reading. A cloud reading is provisional (V5-41); a miss there is a provisional finding that moves the next cuts (2.2's pieces; the zero-copy buffer named under "A call" above) to before H8. It is not a kill: the kill stays P4's line, judged on the laptop (5.5).

If P4's line misses in 1b, that is a kill of this pick: a card, with (b) and (c) as the options *(the owner's)*. Under (a) the mark model has nothing to model in 1b: card 0017, question 4.

**The notices' wait** (ROWSTORE part 5's stand-in, until `row-store.8` in slice 2). While a region's untaken notices pass the set size, the kernel thread does not block. It holds that group's applies (Raft goes on appending, voting and committing, and the committed entries wait in its memory above the applied index) and pauses the ask inbox (2.1). It goes on with line calls, so the main thread's takes end the wait; and with the returns, the member inbox and ticks. If the entries held past the applied index pass the memory cap (2.6), it pauses the member inbox too, and the copy drops behind like a slow member: a follower falls behind and catches up after, a leader steps down by check-quorum after an election timeout, and pre-vote keeps the paused copy from unseating anyone. The wait is recorded as a pause (2.1), and counted as a stand-in at H12 (BUILD 3.2; 7.3 item 5).

**What stays the same.** The take, the windows, the notices and every line call's bytes are 1a's. `data`'s backing reads through call 6 as in 1a (server/DESIGN.md 2.8).

**Call 4** (read health, SHAPES 10.1, built in 1b with its tape kind 16): the role of each group on this copy, its term, commit and applied, the link count, and the journal's durable mark, as SHAPES 10.1 draws it. The example's check reads it to find the leader.

**The rest of 7.2's points that close here:**
- *A close outside a turn* (server/DESIGN.md 7.2): `destroy()` may call `close` from a promise reaction. In 1b every line call is a queued input, so a close at any moment is simply the next input *(reasoned)*; the point closes with a test of a close made between turns.
- *The line's resend wait*: a real shell would spin after `no-leader`. The resend waits for the next tick that changes the leader known, or 50 ms, whichever comes first (a dial) *(a builder's pick)*.
- *Pick 16's wait*: a call that waits in Node for its resource's kind 10 at replay is met by H7's replay test.
- *A hand-in's reason with no `ANSWER` field*: stays open, and is the owner's (7.3).

### 2.9 The recorder in the shell

RECORDER 2.12 and its steps R10 to R14 hold the detail; this page says where each sits.
- **R10**: Node fills its tape buffer as in 1a. At each step's end a full buffer goes to the tape writer thread, which appends it to the current tape file, with no flush, rolls files at a size (a dial), and keeps a window in bytes. Link threads hand only whole frames (`input-recorder.2`).
- **R11**: a kernel fault (a panic inside `Node::step`, caught at the kernel thread's top; the release profile unwinds, RECORDER 2.5) hands the tape writer the buffer with the faulting input already on it, after any buffer the tape's outbox still holds, waits until every one is written, then stops the whole process loudly (`input-recorder.5`). RECORDER 2.5 planned a panic hook that writes the buffer itself and aborts. The catch is kept instead *(a builder's pick)*: the tape writer may still hold earlier buffers, in its queue or in the kernel's outbox (2.1), and a hook that wrote only the last one and aborted would leave a hole in the tape before the faulting input. A panic on any other thread is not a kernel fault: the process stops loudly with no tape write. RECORDER 2.5 changes to say so (7.4). Plant: a fault planted in a step; the test reads the last event on the tape and wants the faulting input. Three processes and a hard kill; RP5.
- **R12**: a frame that carries batches is taped with its batches left out and a journal pointer standing in. Node gives chain numbers, so the pointer for a batch the step appends is known in the step (2.3). RECORDER 7.2 item 1 (a follower's batch the step does not write) is R12's.
- **R13**: RT1 and RT2, in 5.5's frames.
- **R14**: TEST-08 on real dirs; a real tape replayed, `same`; the split-socket test (one frame read in many socket chunks gives one tape event); RECORDER 7.2 item 2 (inputs from other threads through one queue): in this design every input reaches Node through the kernel thread's inbox or its line queue, and both are read by one thread, so the tape's order is the order the kernel stepped *(reasoned)*.

The recorder's page says `flow` would run on the link threads in 1b (RECORDER 2.12; client/DESIGN.md 1). Pick 7 keeps it in Node, so every `flow` input stays on the tape as in 1a. This changes those two pages (7.4). The next cut if PERF-11 misses is not named yet: an open point (7.2, found at H0b).

### 2.10 Time and random bytes

`io/src/clock.rs` is the only file in `io` and `node` that reads a clock or random bytes: `Instant`, `SystemTime`, and 16 bytes from `/dev/urandom` once a life for `NodeOpts.seed`, and 16 more for the disk incarnation, once, when boot finds no file in the dir (2.5). A wall test like the kernel's holds it (BUILD 2.4's lint). Each `Tick` input carries the steady clock in nanoseconds and the wall clock in milliseconds (tape kind 3). Node counts a Raft tick each 50 ms of steady time (the `NodeOpts` dial; the world sets 1 ms, 2.6), so the election timeout is 500 ms to 1 s with Raft's random spread *(reasoned: it leaves room under F-05's 1.25 s, a later slice's bar)*.

### 2.11 TLS for the early number

BUILD 3.4 asks for one early number: the links wrapped in the chosen TLS crate with a fixed test key, PERF-08 and PERF-11 read both ways, as advice *(checked: BUILD 3.4)*. Under the feature `tls-timing`, each link thread wraps its sockets in `rustls` (its `ring` provider, TLS 1.3, `TLS13_AES_128_GCM_SHA256`), with a test key and certificate made at run time by the timing script. Never in the packed addon. SHAPES question 28 (what TLS does to "encode once") is answered by PERF-11's two readings.

### 2.12 The first example

`examples/01/`:
- `server.ts <n>`: one of three servers, `n` 1 to 3, each with its own dir and port, the same `project` and `hosts`; it serves `orders`. Run with the deriver of `totals` from slice 1a's world as its app, so a derived write is in the example *(reasoned: the slice's promise names a deriver)*.
- `client.ts`: writes orders at a steady pace, and prints the live total of their amounts over both groups through `connect`.
- `check.ts`: starts the three servers and the client as child processes with `fero.spawn` (`spawn.1`, copied from v4's `main` with its tests, as CLAUDE.md allows), waits until the total counts, finds the leader of each group by call 4, kills one leader with `SIGKILL`, and checks: the total keeps counting within 10 s; every write the client saw answered is in the total exactly once; the killed server, started again, catches up and its total agrees. Then it stops all four with Ctrl-C and prints `ok`.
- `README.md`: the four terminals by hand, and the check.

`node examples/01/check.ts` needs a Node.js that strips types by default, 22.18 or later *(a guess, checked at step H9)*. A dir wiped by hand must not rejoin in slice 1: a member with an empty log could vote again (7.1).

### 2.13 The packed install

DEP-20: `npm install fero` runs with plain `node`, `data` inside the package; the tarball test runs on Node 22 and 26 *(checked: REQUIREMENTS)*. Node.js refuses to strip types under `node_modules` *(checked: the `data` repo's build notes)*, so a build step (`tools/pack.mjs`) strips `server/`, `client/` and the example's imports to JavaScript, file for file, puts `data` 5's built package inside (`bundleDependencies`), and puts the addon at `native/linux-x64/fero.node`. The test packs, installs the tarball into a fresh folder, and runs the example's check there with plain `node`, on Node 22 and on 26 where both are present. On any platform but Linux x64 a server refuses to start with `no-server-here` (126) and a plain message naming Linux x64 (2.14); a client needs no native code (client/DESIGN.md's wall). Binaries for publishing come only from CI, and publishing is the owner's (BUILD 4.4).

### 2.14 What slice 1 leaves out, by name

BUILD 3.2 asks that a thing a slice leaves out be a named refusal, with no stand-in at the slice's end, and SHAPES 11.7 says the names slice 1 leaves out are owed to the slice's page *(checked: BUILD 3.2; SHAPES 11.7, and 5.2 field 5 for stream 0)*. Each is met by a test at its step and counted at H12.

| Left out, or refused | Where a caller meets it | Name | Step |
|---|---|---|---|
| A server on any platform but Linux (pick 2), and the packed install's server off Linux x64 (2.13) | start | `no-server-here` (126), naming Linux: its meaning, no server runs here, fits *(a builder's pick from 11.7's names)* | H1, H10 |
| Listening past 127.0.0.1 without the test setting (`links.6`) | start | `config` (120), naming slice 7's door (2.7) | H5 |
| A full disk, with no reserve until slice 2 (`journal.13` to `.15`) | a spare segment made | `disk-full` (71); the process stops (2.3) | H3 |
| A condemned dir (`journal.12`), healed only in slice 2 | boot | none in 11.7: an owner point (7.3), proposed `dir-condemned` | H3 builds the stop; its name waits |
| A file of another dir (SHAPES 6.2 field 6) | boot | the same as a condemned dir: the dir cannot be read as one dir until slice 2 *(a builder's pick, under the same owner point)* | H3, likewise |
| A tainted group (`journal.16`), repaired only in slice 2 | boot | none in 11.7: an owner point (7.3), proposed `group-tainted` | H3, likewise |
| An ask from outside that names stream 0, the slot leader's own stream | the link's read | `forbidden` (21): it is about the writer, not the row, as API 8 reads `forbidden` *(a builder's pick from 11.7's names; until now the kernel left such an ask out with no record, crates/kernel/DESIGN.md 2.5)* | H5 |

The rest that slice 1 leaves out cannot be met by a caller in 1b: no member change, no snapshot, no transfer outside a test setting, no learner. The two names not in 11.7 are the owner's; until they are answered the stops are built and the slice cannot end (5.4, gate 8).

## 3. Bytes

All draft edits (SHAPES 0 allows them with no card), made in SHAPES first, at step H0, with `wire`'s golden files after. *As made at H0* (2026-12-16): one commit a group of fields (3.1, 3.2, 3.3, 3.4), pages only; `wire`'s golden files come with the step that first writes each shape (6), and SHAPES says, at each edit a test holds to the code, which step the code follows at.

### 3.1 The journal (SHAPES 6)

- **6.3, row kind 1 becomes "an entry"**: after the head, the entry's index `u64`, its term `u64` and its type `u8` (0: Raft's own empty entry; 1: a batch), then, for type 1, the batch whole as 5.3. The head's CRC covers these 17 bytes too, as it covers kinds 2 and 3's fixed bodies. Closes the journal's half of question 4 (how boot finds each batch's index) and lets the world's stand-in journal drop the index it keeps beside the bytes *(checked: full_journal.rs's header)*.
- **6.4, the hard-state row**: written whenever Raft gives a hard state (its term, vote or commit changed); only a change of term or vote needs a flush (2.3). No byte changes.
- **6.5, the cut row's field 1, "last offset kept"**, gets its meaning: the offset (5.3's numbering, field 5) of the last record in the group's log that the cut keeps, 0 when it keeps none. Field 2 stays the same place as a Raft index. No byte changes.
- **6.1, the dir's files**: the live folder `e<epoch>/`, which holds this holder's boot record, segments and tapes under 6.1's names, and which the next holder renames to `retired-<epoch>/`; the spare segment `spare-<epoch>-<n>`; `condemned-<epoch>`; the takeover marker `takeover`, kept at a fixed name as `lock` is; and the side files `lock.<epoch>.<pid>.<n>` and `takeover.<epoch>.<pid>.<n>` (1.3).
- **6.2, the boot record's field 3, "end"**, in words: the bytes of the retired folder's journal segments laid end to end in chain order, as they stood at the rename, a bound this holder never reads past. Where the rows end comes from the next folder's first chain number (`journal.4`, 2.5). No byte changes. Whether `dir-lease.16`'s text says so is the owner's (7.3).
- **6.2, the header's field 6, the disk incarnation**: 16 random bytes (`clock.rs`), drawn once, by the boot that finds no file in the dir, and written into every file after; every later boot reads it from the files and refuses a file with another (2.5). Nothing checks it against a peer until slice 2 (`disk-incarnation.*`). No byte changes.

### 3.2 The Raft verbs (SHAPES 7.4)

- **`APPEND`**: after the common four, the previous term, the previous index and the commit as now; then a `varint` count of entries, each its term `u64` and its type `u8` (0 or 1, as 6.3), and for type 1 its batch as 5.3. An entry's index is the previous index plus its place. The batches' bytes stay outside the frame's checksum, as now.
- **Heartbeats and read index**: flag bit 3 on `APPEND` asks for a read index (etcd's `MsgReadIndex`, no entries); flag bit 3 on `APPENDED` gives one (the index in its index field). Flag bit 4, on either verb, says a context follows the verb's fields: a `varint` length, then its bytes (a heartbeat's and its answer's, and a read index's).
- **7.3, `HELLO`'s field 5** ("member id", N, question 5), in words: in slice 1 a member's `HELLO` carries its member name, two FNV-1a 64 hashes over the project and its address in `hosts` (2.7); a client's stays zero. No byte changes.
- **`TIMEOUT-NOW`** moves from slice 2 to slice 1, with no fields after the common four, for 2.6's transfer.
- These close SHAPES question 11's flags for `APPEND` and `APPENDED`; "etcd's own member change" stays out of slice 1.
- **SHAPES 1's caps**, in words: a Raft batch is at most 1 MiB (2^20 bytes) and a frame, a catch-up frame among them, at most 4 MiB (2^22, `wire::frame::CAP`); "MB" there means MiB (2.7). No byte changes.

*As built at H4a* (2026-12-17; the builder's picks, written before the code):
- **Where `links.7` lives.** `wire` holds the check and no marker: the crate depends on nothing and makes no decision, and every rule marker lives in its callers (crates/kernel/DESIGN.md 1.1, call 2; crates/wire/README.md). So the Raft reader takes its bound from its caller, as the frame's reader takes its cap: every term and index (a message's term; `VOTE`'s last term and index; `APPEND`'s previous term and index, its commit, and each entry's term and index; `APPENDED`'s index and its two hints) must be at most the bound, and a peer's frame is given 2^62 - 1. Past it the message does not decode, by a new name of `wire`'s, `RaftTooBig`; an entry's index past 2^64 is refused so whatever the bound. The marker sits where Node reads a member's Raft verb, in `kernel/src/consensus/`, which H4b makes; its off form gives the reader no bound (the largest `u64`). So section 4's row named the wrong place (`wire/src/raft.rs`, with a switch, though `wire` cannot hold one), and `links.7`'s marker and bite move to H4b. H4a gives the golden files at 2^62 that the bite reads. The link thread (H5) runs the same reader with the same bound.
- **Which bytes the frame's checksum leaves out.** SHAPES 7.1 field 5 leaves out each batch an `APPEND` carries. A frame's reader finds them by walking each `APPEND`'s fields: past the fixed fields, the count, then each entry's term and type, and a type 1 entry's batch by the batch's own first field, its length. The walk that finds them is loose: where an `APPEND` cannot be walked so (its bytes end, a batch's length is below 4 or runs past the message), the checksum covers the rest of that message. So the checksum is still checked before the strict walk of the messages, and a byte changed on the way is still named `BadCrc` (a changed length moves what is covered). The writer's seal leaves out the same batches by the same walk. A frame with parts spliced in (`flow`'s, to clients) carries no Raft message, and its seal works as before.
- **One legal form a verb.** `VOTE`'s and `VOTED`'s two flags go in any of their four ways. `APPEND`: a heartbeat (bit 0) and a read index (bit 3) are never both, and either carries no entry (`BadCount`); a context (bit 4) goes only with one of them, and holds at least one byte, since no context is bit 4 clear (`BadFlags`). `APPENDED`: an answer to a heartbeat (bit 1) and a read index (bit 3) are never both; refused (bit 0) goes only on a plain answer; a context as on `APPEND`. An entry's type is 0 or 1 (`BadCode`); a type 1 entry's batch is at least an empty batch's 55 bytes by its length (`BadLength`). The batch itself is not read here: its checksum and records are read once by the receiver (`batch-checksum.1`). Fields a form does not use (a heartbeat's previous term and index, an answer's hints) are carried as they come, so what a read gives writes the same bytes again, and Raft reads what it needs. `TIMEOUT-NOW` has no flag and no field past the common four. Bit 1 of `APPEND` (`replicated`) and bit 2 of `APPENDED` (an early report) are built second and are not named yet (`BadFlags`). `SNAPSHOT`, `QUIET`, `REPAIR` and `REPAIRED` stay `VerbNotYet`.
- **The golden files.** Made by a script outside the repo from SHAPES 7.4's table, its checksums with a common library's CRC-32, as the link messages' were: `raft-*` for one whole Raft message (form `raft`) and `raft-frame-*` for frames that carry them (form `raft-frame`), each also after `bad-`, read by `wire`'s `tests/golden_link.rs`. A client never reads a Raft verb (SHAPES 7.2: on a client link it ends the link), so the client's codec keeps refusing the family as `VerbNotYet`, and these files take a name and forms its tests leave alone. The one file of a Raft verb in the `frame` form, `bad-frame-verb-raft`, holds `SNAPSHOT` in place of `VOTE`, so it is refused `VerbNotYet` by both readers still.

**H4a is built** (2026-12-17; commits `b594311b` the picks, `63186cb5` the verbs and the checksum, `551f1625` the golden files). `crates/wire/src/raft.rs`, 566 lines: the five verbs' writers, `read` with its bound, the walk of an `APPEND`'s entries, each with its index, and the loose walk that finds its batches; `frame.rs` reads the five verbs, and seals and checks the checksum without the batches (`body_crc`), the bytes between two batches in one run; one new `Refused` name, `RaftTooBig`. Tests: `tests/raft.rs`, 258 lines (each field at 2^62 and at the bound, each refusal by name, the entries' walk); the Raft verbs in `tests/messages.rs`'s corpus and in `tests/frame.rs`'s model, with three new checksum cases; `tests/alloc.rs` over `raft.rs`. 49 golden files, 20 good and 29 bad, 15 of the bad with a term or an index at 2^62, read by `tests/golden_link.rs` *(counted: `git show --numstat`; about 2,390 lines, 860 of them golden files, against the row's guess of 600; the tests and the files are most of the difference)*. What turns green: `cargo test --release -p wire`, with every other reader of the golden files as before (the client's codec, the simulator's plain codec, the kernel's frame tests). The kernel changed only a comment: a Raft verb still closes a link until H4b.

### 3.3 The tape (SHAPES 10.4, 11.10)

- **Kind 4, fsync done**: its body becomes the durable mark only, the chain number `u64` of the last row the flush covers (the byte offset goes: one stream gives the order).
- **Kind 6, boot replay**: the first and last chain numbers `u64` of a piece of rows read, and a `u8`, 1 on the boot's last piece. The rows are in the journal.
- **Kind 21, a log read**: a form 4, Raft's read-back (2.6): the group (18 bytes), the first index `varint`, a count of entries `varint`, then each entry's row by its chain number, as a rising list: the first a `u64`, then each next as a `varint` step up from the one before. One group's rows sit among the other group's and among hard-state rows, so the journal pointer's form (a first chain number and a count) can name only rows side by side, and cannot name these. Form 2 keeps a count of 0 for an empty entry, as now, though empty entries now have rows (3.1).
- **Kind 1, a frame received**: a member frame's batches are left out, and in place of 10.4's one journal pointer, a rising list as form 4's names each left-out batch's row, one for each entry of type 1, in the frame's order. Every entry, an empty one too, now has a row (3.1), so a count of rows is not a count of batches; the list names batches only. A follower's batch the step does not write stays RECORDER 7.2 item 1, R12's.
- **Kind 18** is retired; its number is not used again.

### 3.4 The line (SHAPES 10.1, 10.3, 10.7)

- **10.3, a new item, kind 13, "more"**, with no body: the last item of a take that stopped because the next item did not fit the caller's buffer. A take with no kind 13 left nothing behind (2.8, cut 4).
- **10.1, call 2's output**: "Items filled in (10.3), and how many bytes; the last item is kind 13 when items were left behind."
- **10.7, the turn**: "Woken, it takes (call 2) until a take ends without kind 13", in place of "until nothing is left". `main-wake.1` is unchanged: an item made after that take brings the next wake.

## 4. Rules

No new rule id. Slice 1's L0 and L1 ids with no site today *(checked: `node tools/rule-scan.mjs --json` against the ledger, 2026-12-16)*, and the step that holds each:

| Ids | Step | Site | Switch and off form | Test that bites |
|---|---|---|---|---|
| `dir-lease.1` to `.18` (18) | H2 | `io/src/dir.rs`, `io/src/lease.rs` | each a switch; the off form is the plain mistake its text forbids: the record written in place (`.1`), the boot record read first (`.2`), a foreign machine's lock taken (`.3`), liveness by pid alone (`.4`), pid judged across namespaces (`.5`), stale at once (`.6`), touches from the kernel thread (`.7`), a foreign record touched (`.8`), a takeover with no marker (`.9`), no second look (`.10`), a marker unlinked (`.11`), any record released (`.12`), the epoch reused (`.13`), another epoch's file written (`.14`), the old folder read in place (`.15`), the boot record unflushed or late (`.16`), read past its bound (`.17`), a file cut in place (`.18`) | H2's lease table (5.3): two processes and a planted zombie on real temporary dirs, with `FaultDisk`. `.7`'s bite comes at H6, the first step with a kernel thread to touch from: a long replay on the kernel thread with `.7` off loses the lease |
| `journal.1` to `.8`, `.11`, `.12`, `.16` to `.18` (13) | H3 | `io/src/journal.rs`, `io/src/segment.rs`, `io/src/boot.rs` | each a switch: two rounds swapped (`.1`), a mark that covers rows written during the flush (`.2`), a bad row skipped (`.3`), a segment's or a folder's end from its bytes (`.4`), a torn tail kept (`.5`), a short write left torn (`.6`), the cut row after the batches (`.7`), cut rows ignored at boot (`.8`), no folder flush (`.11`), a failed flush retried (`.12`), only its own group tainted (`.16`), an unknown version read (`.17`), segments grown as written (`.18`) | H3's journal table: write, crash at each planted point (`FaultDisk` loses what was not flushed), boot, compare |
| `journal.9` | none in slice 1 | | | no group segments in slice 1 (7.3) |
| `links.4`, `.6`, `.8` | H5 | `io/src/link.rs` | `.4` no cap, for frames and for batches; `.6` bound to every address; `.8` is structure (the kernel's frame input carries parts), held by a wall line, no switch | a frame of 2^22 + 1 bytes, and an `APPEND` holding a batch of 2^20 + 1 bytes in a frame under the cap; the bound address read back; the kernel's wall |
| `links.7` | H4b (its reader at H4a) | the check in `wire/src/raft.rs`, given its bound by its caller; the marker in `kernel/src/consensus/`, where Node reads a member's Raft verb (3.2, as built at H4a) | a switch: the reader given no bound | golden files of each verb with a term and an index at 2^62, refused through Node's read |
| `link-pings.1` | H4b | `kernel/src/consensus/` | a switch: no pings | a quiet cluster with both groups' leaders moved onto one server first, so the two followers share no leader's heartbeats and only pings keep their link: it loses no link to the silence timer (H6); and the world's `links` monitor |
| `input-recorder.5` | H7 (R11) | the kernel thread's top in `io` | a switch: stop with no write | R11's planted fault: the faulting input is the tape's last event |
| `raft-leader-transfer.2` | H4b | Node's route | no switch (server/DESIGN.md 4.4) | a transfer table row: a write during a transfer is refused naming the target |
| `writer-time.1`, `.2` | H4b | `kernel/src/time.rs` | no switch (4.4) | Node's time table: readings carried forward and the median |
| `spawn.1` | H9 | `server/spawn.ts` | as v4's, with its tests | the example's check |
| `cluster-version.4` | as now | server/DESIGN.md 4.4: one format | | |
| `learners.1`, `.2` and every slice-1 `raft-*` but `raft-leader-transfer.2` (74) | the port | crates/raft | etcd's tests | `raft-datadriven` and the port's suite |

That is the 37 ids server/DESIGN.md 4.4 counts as "slice 1b's page, its own", with `journal.9` among them and no code, plus the five ids that page gives 1b from other pages *(checked: server/DESIGN.md 4.4)*. Every switch is held by `io`'s bite (`cargo test -p io --features switch` with each id off in turn, as `client/test/bite.ts` does), and T4 counts them (5.4).

The port's three host duties (`raft-term-vote.1`, `raft-log.8`, `raft-commit.4`, 2.6) are not new sites. H6's crash test plants the shell's one duty (an answer sent before its flush) and must catch it.

## 5. Tests

### 5.1 The simulator, rebuilt on Node with Raft

**H4b builds Raft inside Node behind a `NodeOpts` mode**, with both forms live: `Outside`, 1a's door, where the world drives Raft in `full_drive.rs` and steps its facts in as tape kind 18; and `Inside`, Node's own `RawNode`s (2.6). The world stays on `Outside` through H4b, so every gate stays green (5.4, gate 1). Node's own tests and the raft-door table run `Inside`.

**H4c moves the full-stack world onto `Inside`**, in this order, each commit green:
1. **The world's `Inside` path, beside the old one.** The world carries member frames as it carries client frames; its disk takes Node's journal rows, holds them unflushed for a drawn time, hands `FsyncDone`, and loses what was not flushed at a crash. A configuration's setting picks the path, and every configuration stays on `Outside`.
2. **The readers of kind 18 learn `Inside` beside it.** The `leader` monitor reads fact 8 and `Committed` at a copy's start *(checked: crates/sim/src/full_monitor.rs, about lines 344 to 357)*; the replay turns kind 18 into facts *(checked: crates/sim/src/replay.rs, about lines 304 to 324)*; and `full_journal.rs`, `full_trace.rs`, `world/replay.ts`, `world/view.ts` and `world/pins.ts` read kind 18 too. Each takes the `Inside` form (member frames on the tape, kind 21's form 4), checked on both paths while both live.
3. **The switch**, in one series of commits: every configuration moves to `Inside`, with the take's kind 13 (2.8) in the same move, and new baselines are kept, each with its reason in its commit: the sweep's lines (`world/sweep/`), the pinned seed 1 of `crates/sim/tests/full_world.rs`, the kept trace `world/seeds/fault/base-1` made again with `--fault --keep world/seeds/fault`, and RC1 in `world/pins/r6.txt`, read again at R12. Every configuration that ends `ok world` today must end `ok world` on 200 seeds, twice with the same lines, and the sweep's 11 configurations on 1,000 seeds.
4. **Then `Outside` goes**: `full_drive.rs`, `NodeIn::Raft`, tape kind 18, and each reader's `Outside` form.

Seed lines move once, at 3: Raft's messages now take the world's frame path *(reasoned)*. One new configuration, `disk`: flushes drawn from E-01's one-writer distribution and crashes three times as likely, so answers before flushes would show.

The monitors that read kind 18 move (step 2); the rest hold as they are. Two are added: `durable` (an answer the client saw is in every later majority's log, across every crash) and `one-leader` (no two leaders in one term of one group), both fed by the world's view of the logs.

### 5.2 Real processes

All on real temporary dirs and loopback sockets, on the cloud box, untimed:
- `io`'s unit tests and its event tables (5.3);
- `io/tests/three.rs`: three `bare` servers and the `load` client: a write is answered only after a majority flushed; the leader killed with `SIGKILL` at each of 20 seeded moments; the group goes on; every answered write is there once; the killed server comes back and catches up; its rows equal the others' at the same applied index;
- `io/tests/crash.rs`: a child process writes the journal and is killed at seeded points; boot reads it back, cuts the tail, and loses no row a `FsyncDone` named;
- the addon's tests (H8) and the example's check (H9), with the TypeScript servers;
- ASan and TSan nightly over `io` and `node` (BUILD 4.2).

### 5.3 Event tables

Each a file of rows, as the kernel's are: an input or a sequence, the effect wanted, byte for byte.
- **lease**: lock states (none, live, stale by pid, stale by lease, foreign machine, marker held, marker stale) against what a starting process does;
- **journal**: rounds of rows, with and without a row that needs a flush, a round across a segment's switch, a crash point, a fault, and what boot reads back;
- **boot**: segments with torn tails, cut rows, an unknown version, a bad row mid-stream; a crash after the rename and before the boot record, and before the first segment; an older folder with rows past the next folder's first chain number; and the rows Node is handed;
- **raft door**: `Ready`s in, effects out as 2.6 handles them: a storage append with rows and one with none but answers, each answer held until the durable mark reaches the last row needing a flush; a commit-only hard state, which marks no flush; `FsyncDone` arriving before and after; a read-back asked from the progress view, pinned, sent, and let go once taken;
- **links**: byte streams cut anywhere, over the cap, bad checksums, asks with bad parts; what reaches the kernel.

### 5.4 Gates

1. Every existing gate stays green: the kernel's, `flow`'s, the client's, the server's, the world's sweep, `raft-datadriven`, the WASM compares.
2. `io`'s bite: each switched id of section 4 off in turn turns its named test red.
3. The kernel's wall, the new form (1.2); the `raft` crate's rules with `seeded.rs`; `io`'s wall: no `unsafe`, `clock.rs` alone reads a clock or random bytes, and a kernel-thread file names no lock type, no blocking receive and no sleep, and reaches its queues only through the `Port` type (2.1).
4. The allow-list gate (`tools/crates-gate.mjs`): every outside crate in `Cargo.lock` reachable from `io` or `node` is on the list with an allowed licence; the timing feature's crates only under it. It must end `ok crates-gate`, with a `--selftest`.
5. The `unsafe` count gate for `node`: each block has its reason, and the count equals the page's list (as card 0017's answer says).
6. T4 for 1b: the switched ids of section 4, at 85 %.
7. `node examples/01/check.ts` ends `ok`; the packed-install test ends `ok`.
8. At the slice's end: no stand-in left in product code (BUILD 3.2), counted; each refusal of 2.14 met by a test that names it.
9. CP1 over `src/consensus/` (2.6): the scan, and the `tally` check with whole batches through Raft.

### 5.5 Pins and the laptop's sheet

**Where.** Timed bars are judged on the laptop when it is on and idle (V5-47). A run there: WSL2 (Ubuntu 24.04, whose package gives the rivals' Redis 7.0.15) on the laptop, on mains power, nothing else open. Every dir and `fio`'s files sit on WSL2's own disk (its ext4 virtual disk, under the Linux home), never under `/mnt/c`, which reaches Windows's disk through a file share. Before each run, for 60 s, WSL2's 1-minute load is under 0.5 and, since WSL2's load does not see Windows, Windows's own processor time is under 10 %, read through WSL2's interop (`typeperf.exe "\Processor(_Total)\% Processor Time"`); the script waits up to ten minutes and records both *(a builder's pick; that `typeperf.exe` runs from WSL2 is checked at H11)*. The floors are measured in the same session; three runs each, the median and the range. Each run records the laptop's CPU, Windows and WSL2 builds, Node.js, the Rust toolchain and the commit. Every reading on the cloud box stays provisional. The owner runs one script, `perf/laptop/run.sh`, in two parts.

**Part 1, before any timed pin of 1b** (V5-41 item 3 and V5-42 item 4, as V5-47 left them; card 0017, question 3):
1. **The floors**, by E-01's method *(checked: E-01's README)*: `fio` (Ubuntu's package) `--rw=write --ioengine=sync --bs=4k --size=4G --time_based --fdatasync=1 --runtime=60`, one job (`fsync-1w-4k`) and three jobs with a file each and `--group_reporting` (`fsync-3w-4k`), on WSL2's own disk, in the folder where the dirs live; and E-01's Rust loopback round trip, 1 KiB, one message in flight, Nagle off, 10 s after 1 s of warm-up. **C** = the fsync-3w-4k p99 plus the round trip's p99, medians of three. Three servers on one laptop share one disk, which is E-01's three-writer case.
2. **P4 again, in V5-42's form**: `sh probes/p4-perf/best/run.sh` with `build`, then `check`, `lines`, `reads`, `memory` and `judge`, one at a time, read as the probe sheet wrote it before its runs (the batch line 0.3 ms with the wake counted, plain, with 10 % method calls and with a running sum; 500,000 records a second) *(checked: probes/README.md)*.
3. **The rivals' numbers**, recorded, not judged, each with its experiment's own scripts from the `design` branch copied into `perf/laptop/rivals/<name>/` with only paths changed and the box's timing lock swapped for the idle check, the diff kept beside it:
   - Redis 7.0.15 with memtier_benchmark 2.5.2, E-09a2's three setups (`default`; `aof`: `appendonly yes`, `appendfsync always`; `aof-r3`: the same and two replicas): `--threads=4 --clients=50 --data-size=100 --key-pattern=R:R --distinct-client-seed --test-time=20`, `--pipeline=1` and `16`, SET (`--ratio=1:0`), GET (`--ratio=0:1`), INCR (`--command="incr __key__"`), MIX (`--ratio=1:10`), after a fill of all 100,000 keys;
   - NATS 2.10.22 with the nats CLI 0.5.1, E-09b's runs: core `nats bench` one publisher to 1 and to 16 subscribers, 16 B and 1 KiB; `nats latency` at 10,000 messages a second; JetStream with three replicas on file storage, `sync_interval: always` (matched) and the default, one and 16 synchronous publishers, one asynchronous publisher at 100 B and 1 KiB, a pull consumer with batch 500;
   - Kafka 4.4.0, three KRaft nodes in combined mode, 1 GB heaps, OpenJDK 21, E-09c's runs: 16 partitions, replication 3, `min.insync.replicas=2`, 1 KiB records, `acks=all`, the default and `flush.messages=1`; `kafka-producer-perf-test` with OMB's settings (1 MiB batches, `linger.ms` 1) and with the producer's defaults; `kafka-e2e-latency`; E-09c's one-record probe;
   - etcd 3.5.17, three members on defaults, E-09e's runs: `benchmark --precise` `put` with 8-byte keys over 100,000 and 256-byte values, 1 client on 1 connection and 1,000 clients on 100 connections, `--target-leader`; `range` linearizable and serializable; `txn-put`.
   Each rival runs alone, with no fero process running.

**Part 2, 1b's pins**, each with the recorder on, as it ships:

| Pin | Frame, fixed before any run | Judged or recorded |
|---|---|---|
| PERF-08 | Three servers on the laptop, both groups' leaders on server 1 at the start (the transfer's test setting, 2.6), so every write is judged where it lands. One `load` connection to server 1 with one write in flight: it sends a write, waits for its answer, then waits for the next 1 ms mark, so at most 1,000 writes a second. Whole-row sets of 100-byte values, keys at random over 100,000 rows, all written once first. 60 s after 5 s of warm-up. The time from server 1's link thread reading the ask to its link thread writing the answer, in 1 µs buckets; p99 against C + 0.5 ms (REQUIREMENTS, native) | judged |
| Commit latency under load | PERF-08's frame but 64 connections, each its own session, sending open loop at 50,000 writes a second in all; the same time read, p50 and p99 | recorded |
| PERF-09 | Three servers on the laptop, both groups' leaders on server 1 at the start (2.6). 64 `load` connections to server 1, each its own session, each keeping 256 asks in flight (16,384 in all), sent in frames of at most 64 asks; if the wire holds a session to fewer in flight, the connections grow until 16,384 are in flight in all, written now, before any run. Whole-row sets of 100-byte values over 1,000,000 rows, all written once first. 15 s, the middle 10 s read; committed appends a second at server 1 against 500,000. The per-writer half recorded: one connection with 4,096 asks in flight, against 2M | judged (a SHOULD, held as the stop line); per writer recorded |
| PERF-11 | Three servers on the laptop, both groups' leaders on server 1 (2.6), so server 2, a follower, relays. 64 subscriber links from `load` to server 2, each a `SUB` in state mode to the whole resource. One writer, a `load` connection to server 1, at 20,000 whole-row sets a second of 100-byte values over 100,000 keys, so 1.28M deliveries a second. 15 s, the middle 10 s read: deliveries a second at server 2 over the CPU seconds of all server 2's threads (`/proc/<pid>/stat`, user and system), against 3M a core-second; "encoded once" counted by `flow`'s encodes against records | judged; with TLS recorded |
| P4's batch line, V5-42's form | The probe sheet's reading in the real server with the addon: a million rows, paced at 50,000 writes a second for 60 s, three runs, p99 from 0.5 µs buckets, with the wake counted; plain, 10 % method calls, a running sum listening; against 0.3 ms | judged; the window and the kernel step's p99 recorded |
| The kernel step at p99 | While the main thread reads every row in chunks (call 6, form 3, 64 KiB buffers), and while a picture of a million rows is written (slice 1's stand-in for an open cut, ROWSTORE part 3) | recorded until P7 sets PERF-08's split |
| No lock, no wait | The kernel thread's blocks outside its one park (2.1), counted; each pause of an inbox recorded with its cause and length | counted: 0 blocks; pauses recorded |
| The line, counted | A plain write makes no crossing and runs no JavaScript; at most one wake a step; after a wake the main thread takes no more after a take that left nothing behind (2.8, cut 4); with nothing listening, a notice holds only flags, place and version | counted |
| Reads | A first read by key against `data`'s own read of an object row; making a changed row from bytes for a listener | recorded |
| TEST-01 | S8 pick 7's frame (server/DESIGN.md 6, S8), on the laptop: `node world/run.ts --config solo --seeds 1..200`, and `base` beside, each alone, three runs, the middle run's drain line: the time of 200 seeds against 1 s, and the p99 a seed against 5 ms (V5-31); with `--every off` beside; the largest and the first world recorded. **A known miss**: at S8, on the cloud box, 15.4 s and a p99 of 140 ms (server/DESIGN.md 7.3); an owner point (7.3) | judged |
| E-62 | `node --experimental-strip-types client/bench/version-text.ts` against 50 ns | judged |
| RT1 | PERF-08's frame with the recorder on and off, A B A B | recorded (its bar is RECORDER 7.3's owner point) |
| RT2 | Three servers for 24 h at 1,000 writes a second, the recorder's share of a core on against off, its bytes a day, the journal's growth stated; 10 minutes at 50,000 a second for the share at E-42's rate | recorded, on the cloud box or the laptop |
| TLS both ways | PERF-08's and PERF-11's frames, plain and under `tls-timing` | recorded, advice (BUILD 3.4) |
| The time to change | P3's loop, one kernel rule edited, 200 seeds | recorded (DEV-03 a reading) |
| PK1, PK2 | `sh perf/kernel-vs-best/run.sh` on the laptop, crates/kernel/DESIGN.md 5.6's frame and bars as written (1.8 at 1, 8 and 64 writers, as built and with link-time optimisation), after HK's cuts | judged: owed by 1b's end (V5-47, V5-48) |
| PK3 to PK6 | the same script, their frames and bars as pinned at B10 (crates/kernel/DESIGN.md 5.6) | judged on the laptop (V5-48) |
| The thread hop | 2.8's frame, at H6, on the cloud box | recorded, provisional; a miss moves the next cuts before H8 (2.8) |

A miss of PERF-08, or of PERF-09's per-process half, with the whole path in place is BUILD 3.4's kill line: no later slice starts, and it goes to the owner as a card. Any other judged miss goes to the owner as a card too. No frame above moves after a run.

## 6. Order of work

| Step | What | What turns green | Size *(a guess, lines with tests)* | Waits on |
|---|---|---|---|---|
| H0 | SHAPES's draft edits (section 3); the kernel's wall change written | `ledger-gate`; `rule-scan`; `wire`'s and the kernel's tests still green on the pages. Pages only: `wire`'s goldens for 3.1 to 3.4 come with the steps that first write each shape (H3, H4a, H4b, H4c), and the wall's test with the `raft` edge (H4b) | pages | nothing |
| H0b | 7.4's edits to the other pages, each with its reason, and each server/DESIGN.md 7.2 point this page closes marked with its step (7.5) | `ledger-gate`; `rule-scan` | pages | nothing; made with H0 |
| H1 | `io`'s frame: the crate, `clock.rs`, the `Disk` seam, the `Port` type, its wall, the allow-list gate; the start's refusal off Linux | `io`'s wall; `ok crates-gate` | 500 | card 0017 q3 |
| H2 | The dir, the lock and the lease | the lease table; the `dir-lease.*` bites but `.7`'s (H6) | 1,000 | H1 |
| H3 | The journal thread, the segment maker, the journal reader, and boot (2.3, 2.5); `wire`'s entry row (3.1) and its goldens, with the world's stand-in journal moved to it | the journal and boot tables; `journal.*` bites; `crash.rs`; a small flush's p99 beside a segment being made, recorded | 2,000 | H2, H0; card 0017 q2 for `RealDisk`'s one call that makes a segment, and nothing else (the rest runs on `FaultDisk` first) |
| H4a | `wire`'s Raft verbs | goldens, the files at 2^62 among them (`links.7`'s marker and bite come at H4b, 3.2) | 600 | H0 |
| H4b | Raft inside Node behind `NodeOpts`' mode, both forms live (5.1): `consensus/`, async storage writes, the floor and read-backs, the transfer, writer time, pings, the tick's dial; `seeded.rs` in `raft`; CP1's cuts in the port (2.6); the kernel's wall test with the `raft` edge (1.2); the tape's new bodies in `wire` (3.3: kinds 4, 6 and 21's form 4), with their goldens; `links.7`'s marker | the raft-door table; `links.7`'s bite; Node's tests; P1's tests and `raft-datadriven` still green; CP1's scan over `consensus/` | 2,200 | H4a |
| H4c | The full-stack world moved onto `Inside` in 5.1's order; `full_drive.rs`, kind 18 and `Outside` retired; the take's kind 13; the `disk` configuration; R12's pointers (kind 1's list, 3.3) | every configuration green, twice; the sweep; `durable` and `one-leader` | 1,600 | H4b |
| HK | The kernel's cuts for PK1 and PK2, by crates/kernel/DESIGN.md 5.6's frame and its keep rule (a) to (d), as written; kernel 7.3 item 17 (the bound on calls at once) asked with them | each cut kept by (a) to (d), or dropped; PK1 and PK2 read on the cloud box, provisional | 800 *(a guess: B9a's round)* | card 0017 q3 |
| HC | The codec guard (slices.json, slice 1): the same records through the kernel's apply and through `data`'s lane, rows compared (`fold-all.1`), arrays in its draw | the guard green on its whole draw | 400 | card 0017 q3; NOTES 50's array split closed first (STATUS, Next item 4), since the guard draws arrays and never leaves them out to pass |
| H5 | Links: the readiness loops, frames, `HELLO`, asks in parts, pings' timer, `Sent` | the links table; `links.*` bites | 1,500 | H1, H4a, card 0017 q2 |
| H6 | The threads wired: the kernel thread's loop, the queues and outboxes, ticks, boot into Node; the `bare` server and `load`; three processes and a hard kill; the thread hop timed (2.8); `dir-lease.7`'s bite | `three.rs`; the counted block pin; the hop's reading, provisional | 1,500 | H3, H4c, H5, card 0017 q4 |
| H7 | The recorder in the shell: R10, R11, R14 (R12 came with H4c) | R11's plant; a real tape replayed `same`; the split-socket test | 900 | H6 |
| H8 | The addon: `LineStep`, the wake, call 4; `server/line.ts` outside a world | the addon's tests; the server's tests on the addon | 900 Rust, 300 TypeScript | H6 and its hop reading (2.8), card 0017 q1 |
| H9 | The first example and `fero.spawn` | `node examples/01/check.ts` ends `ok` | 600 | H8, H7 |
| H10 | The packed install | the tarball test on Node 22 and 26 | 400 | H9 |
| H11 | The pin harness and the laptop's script; `tls-timing` | every pin runs on the cloud box, provisional | 1,200 | H9; part 1 of the script needs none |
| H12 | The slice's end: stand-ins at 0, T4, the map, a review; each of slices.json's slice-1 models checked by name, as run green or moved by an owner's answer; each refusal of 2.14 met by its test; the laptop's sheet read | 5.4's gates; the owner's sheet | pages | all, and the laptop's runs |

About 16,500 lines in all *(a guess)*. H4a to H4c need no thread and can run beside H1 to H3; HK and HC need no step of this page and can run beside any of them. The laptop's part 1 needs no step of this page and can run whenever the laptop is free.

## 7. Risks, open points and owner points

### 7.1 Risks

1. **P4's line under pick 6.** Every line call hops to the kernel thread and back and may wait for a step. The running sum is most at risk: 12 µs of room in P4-perf (2.8). The cuts are built from the start, and H6 times the hop before the addon. If the line misses on the laptop, it is a card (2.8).
2. **PERF-09 on one laptop.** Three servers and the load share one machine's cores, so the leader's process may not have the cores it would have alone. The sheet records the cores; a miss still goes to the owner.
3. **WSL2's disk.** A flush in WSL2 passes through Windows's own disk layer, so the floor may be slow or noisy. PERF-08's bar is relative to C, measured in the same session, which bounds the harm *(reasoned)*.
4. **A lost dir in slice 1.** A server whose dir is wiped by hand starts with an empty log and could vote for a stale leader. Slice 2's disk incarnation (`disk-incarnation.*`) ends it; until then the example and the docs say never to wipe one dir alone *(reasoned)*.
5. **Boot grows with the log** (2.5), and so do the retired folders and the journal on disk: slice 1 never cuts.
6. **A picture of a million rows is one step** on the kernel thread, as in 1a. Every write waits behind it. The step pin records it; ROWSTORE part 3's cut is the planned end.
7. **The port's storage answers "compacted" and then "not yet"** for a voter below the floor (2.6). That path has no test in etcd's suite for a storage that lowers its floor again *(reasoned)*. H4b tests it, and a fault there is caught by `durable`.
8. **CP1's batch half and the port** (2.6). The cuts touch the port's steady path, which P1's byte-for-byte tests guard; a cut that cannot keep them green is not kept, and what is left goes to the owner as a miss of CP1.

### 7.2 Open points (the builder's; each says when it closes)

- **Whether std's channel takes its lock** on the kernel thread when no thread waits inside a receive (2.1). Closes at H6, read in std's source; if it does, the queues become `crossbeam-queue`'s ring.
- **The dials**: the step cap, the tick, `ping.ms`, the silence close, the line's spin and the kernel thread's spin, the outbox caps, the link's write-buffer cap, the inbox retry, `max_committed_size_per_ready`, `max_inflight_bytes`, `max_uncommitted_entries_size`, the tape's roll size and window, the memory floor's cap, link threads 1, 2 or 4. Set from H11's runs, provisional until the laptop.
- **The kernel page's points that 1b closes** (crates/kernel/DESIGN.md 7.2): the frame reader refuses an ask with a count of 0 (H5, at the link thread's read); keys picked to collide in the key index, closed before the shell takes client frames (H5), by a key drawn by the shell per region as a group option (so `clock.rs`'s random bytes feed it) or by a bound on a probe's length, whose refusal at the bound would be the owner's; the row store's dials (chunk size, the 64 tables), set by H11's runs; how hand-ins and own asks share call 1's buffer (H8).
- **The server page's points that 1b closes** (server/DESIGN.md 7.2): each, with its step, in 7.5.
- **Found at the page's review** (each written on the page before its code):
  - `rustix` or `nix` for `fallocate` (2.3): closes at H1, by the allow-list's licence and size.
  - A flush through a read-only handle (2.5): Linux allows it *(reasoned)*; closes at H3 with a test that reads it back after a planted crash.
  - Whether reserved segments cost a small flush more than C allows (2.3): H3's recorded reading on the cloud box, then the laptop's PERF-08.
  - Whether the wire holds a session to fewer than 256 asks in flight (PERF-09's frame, 5.5): closes at H11; the frame already says what follows.
  - Whether `typeperf.exe` runs from WSL2 for the idle check (5.5): closes at H11, when the laptop's script is written.
  - The thread hop's reading (2.8): H6, provisional; a miss moves the next cuts before H8.
- **Found at H0 and H0b** (2026-12-16; each written on the page before its code):
  - A take whose first item does not fit the caller's buffer (2.8, cut 4; SHAPES 10.3, kind 13). It gives kind 13 alone, so a turn that takes until a take ends without kind 13 would take for ever, where 1a's Node calls such an item the caller's fault; and kind 13's own five bytes need room in the buffer. Closes at H4c, with kind 13, by a rule written before its code. It meets the server page's open point on a take room too small for its next item (server/DESIGN.md 7.2).
  - The next cut if PERF-11 misses. 7.4 asks client/DESIGN.md 1 and RECORDER 2.12 to name it, and this page names none. Moving `flow` back onto the link threads would not by itself help, since PERF-11 counts the processor time of all of a server's threads *(reasoned)*. Closes before PERF-11's first run (H11), named on this page.
- **Found at H4b** (2026-12-17; each written here before more code):
  - CP1's batch half with Raft in Node (2.6). H4b made one cut, a `Ready` takes its messages, and lists in CP1's scan (`tests/alloc.rs`) each copy left on the steady path with its reason: each entry's bytes are still copied in the port (the `Ready`'s entries, the storage messages, each follower's `APPEND`, the memory storage, the committed entries) and where Node hands rows and applies out, and a follower copies each batch out of its frame. So the bar, one heap call a batch at most, is missed; it is not loosened. Closes before H4c's switch (5.1, step 3), by the shared entry data and the reused vectors, read by the `tally` check with whole batches through Raft; until then a miss for the owner.
  - The leader's seal at 1 MiB (`links.4`'s batch half; 7.5's row on one `flow` message past the frame's cap). Not built at H4b: a step's asks may fill an open batch past 1 MiB, and a seal in the middle of a step needs the door to hold or refuse what follows while the batch before waits for its place in the log. Closes before H4c's switch, with question 27, by a rule written here before its code.

### 7.3 Owner points

Card 0017's four questions, before code (2026-12-16), *answered 2026-12-17: A on all four (V5-58)*. And, each kept out until answered:
1. **A hand-in's reason with no `ANSWER` field** (server/DESIGN.md 7.2): a shape a user reads, settled before SHAPES is fixed at slice 1's end.
2. **RT1's bar** (RECORDER 7.3): A, no bar of its own (the recorder's lean), or B.
3. **PK1 and PK2**, accepted for 1a and owed by 1b's end (V5-47, V5-48). Step HK makes their cuts; a miss at H12 goes to the owner.
4. **`journal.9` and `raft-snapshot.1`, `.4`, `.5`, `.8`** are slice-1 rules with no code in slice 1 (no group segments, no snapshots). Card 0003's question on moving the snapshot ids is due before slice 2; `journal.9` joins it.
5. **The kernel pauses past the set size of notices** until `row-store.8` (slice 2): it holds the group's applies and pauses the ask inbox, with no block (2.8), a stand-in by NOTES 55. BUILD 3.2 wants none at a slice's end, and NOTES's open question 2 asks whether such a stand-in is a ledger record.
6. **The bound on calls at once** (crates/kernel/DESIGN.md 7.3 item 17), asked with 1b's round of cuts, at step HK.
7. **P7 on three separate disks** stays owed before release (V5-47); NOTES 48's "closes by 1b" (the wake's dial and PERF-08's split) moves with it.
8. **A key's refusal at a probe bound**, if 7.2's collision point closes that way.
9. **`dir-lease.16` and `.17`'s text** (2.5; found at the page's review). Both say "end offset", and with segments made at full size no end can be named before the folder is read. The page writes a bound there (the folder's segments laid end to end at the rename) and takes the end from the next folder's first chain number, so both rules hold as written, read so. A proposed text, if the owner wants the rule to say it: `.16`, "... names the retired folder and a bound on what it reads there, before it reads the folder"; `.17`, "... never past that bound, and never past the first chain number of the next folder". Until answered, H2 and H3 hold both as written; no step waits.
10. **Two refusal names not in SHAPES 11.7** (2.14): a condemned dir, and a dir holding a file of another dir, proposed `dir-condemned`; a tainted group, proposed `group-tainted`. H3 builds both stops with their names open, and slice 1 cannot end until they are named. The page's uses of names already in 11.7 (`no-server-here`, `config`, `disk-full`, `forbidden`, 2.14) are the builder's, listed there so the owner sees them.
11. **TEST-01's known miss** (5.5; server/DESIGN.md 6, S8, and 7.3; STATUS, Next item 5). At S8, on the cloud box, 200 `solo` seeds took 15.4 s against V5-31's 1 s, and a seed's p99 was 140 ms against 5 ms. The bar is the owner's and is not changed here. 1b reads it again on the laptop in S8's frame, and a miss there goes to the owner as a card.

### 7.4 Found by this page, changing earlier pages

*Made at H0 and H0b (2026-12-16):* each page below now says what moved and points here, but for three items. `journal.9` needed no edit: it is the owner's point (7.3 item 4). The `raft` crate's README and its rules test take `seeded.rs` in the commit that adds the file, at H4b: the README's list of files that are not Go's should name only files that are there. slices.json's mark model is kept as it is, since card 0017's question 4 is not answered; ROWSTORE part 2 says it waits on that answer.

- **client/DESIGN.md 1 and RECORDER 2.12** say `flow` runs on the link threads in 1b. Pick 7 keeps it in Node on the kernel thread. Those pages change to say so, with the reason (every `flow` input stays on the tape) and the named next cut if PERF-11 misses.
- **RECORDER 2.12's "Other threads"** says a take and a read run on the main thread (ROWSTORE part 2). Under pick 6 both are kernel inputs, stepped on the kernel thread (2.8). **RECORDER 7.2 item 2** (the order of inputs from other threads) closes at R14 with no mark model: every input reaches Node through the kernel thread's queues, read by that one thread, so the tape's order is the order it stepped (2.9). Both change to say so.
- **RECORDER 2.5's 1b line** says the panic hook writes the buffer itself. R11 catches the fault at the kernel thread's top and hands every buffer to the tape writer in order (2.9). RECORDER 2.5 changes to say so, with the reason.
- **client/DESIGN.md's item 19** says 1b's Raft installs snapshots. BUILD 3.4 leaves snapshots out of slice 1's L0. Slice 1b sends none and installs none (2.6).
- **ROWSTORE part 2** and slices.json's mark model: under pick 6 neither has a subject in 1b (card 0017, question 4). ROWSTORE part 2 stays the plan for the first thread that reads the store.
- **ROWSTORE part 5** says slice 1b's kernel waits while a region's untaken notices pass the set size. It does not block: 2.8's notices' wait holds the group's applies and pauses the ask inbox, the line goes on, and the wait is recorded as a pause (2.1). Part 5 changes to say so.
- **NOTES 48** says it closes by 1b; it rests on P7, which V5-47 moved to before release.
- **SHAPES** takes section 3's draft edits at H0, exactly these: 1 (the caps in MiB, in words), 6.1 (the dir's files), 6.2 (the boot record's field 3 in words; the header's field 6 as the disk incarnation), 6.3 (row kind 1 an entry), 6.4 (which hard-state rows need a flush, in words), 6.5 (the cut row's field 1), 7.3 (`HELLO`'s field 5 as the member name in slice 1, in words), 7.4 (`APPEND`, `APPENDED`, `TIMEOUT-NOW` into slice 1), 10.1 (call 2's output), 10.3 (kind 13), 10.4 (kinds 1, 4, 6 and 21's form 4), 10.7 (the turn), and 11.10 (kind 18 retired).
- **`journal.9`** has no code in slice 1 (7.3 item 4).
- **crates/kernel/DESIGN.md 1.1, its wall and CP1**: the wall gains the `raft` edge, named only in `src/consensus/`, and nothing else; CP7 stays whole (1.2). CP1's scan takes `src/consensus/`, and its batch half is met by cuts in the port (2.6). The wall's text and the kernel page change with H0. *As made at H0:* the wall's test (`tests/rules.rs`) takes the text, with its self-test, in the commit that adds the `raft` edge at H4b, since a test that asks for that dep fails until the dep is there.
- **crates/raft/README.md and crates/raft-harness/tests/rules.rs**: a third file that is not Go's, `seeded.rs` (1.2); the README's "Known costs" item on copied entries closes at H4b (2.6).

### 7.5 The server page's open points, and the step that closes each

server/DESIGN.md 7.2 lists these as 1b's. H0b marks each there with its step; each closes there when its step is built. *Marked at H0b (2026-12-16):* each point there says "Closes at <step> (spec/SHELL.md 7.5)", and a hand-in's reason says it is not closed here.

| Point (server/DESIGN.md 7.2) | Closes at | How |
|---|---|---|
| Who dials a member link in 1b | H5 | the lower member name dials (2.7) |
| A member link's `HELLO` is not checked | H5 | checked against `hosts` before Node hears of the link (2.7) |
| A half-open member link | H5 | the link thread's silence close (2.7) |
| Call 8's options in 1a | H6 | the open reads `hosts` and `listen` from the founding the shell gives |
| Pick 16's order | H7 | H7's replay test of a call that waits for its resource's kind 10 (2.8) |
| A server's open outside a world | H8 | the addon's line (2.8) |
| When a close may reach the line | H8 | a close is the next input; a test of a close made between turns (2.8) |
| The line's resend wait | H8 | the next tick that changes the leader known, or 50 ms (2.8) |
| `#sessions` closed and opened again in one life | H8 | the lapse writer's numbers kept across a close, with a test that closes and opens `#sessions` in one life |
| Whether a backed source broke | before H8 | `data`'s answer |
| One `flow` message past the frame's cap, the batch's half | H4c, before its switch (not built at H4b; 7.2) | the leader seals a batch at 1 MiB at most (2.6, `links.4`), with question 27 |
| What form 2 costs | H11 | the reads pin times it (5.5) |
| What a long life holds of lapses | H11 | RT2's 24-hour run reads its cost (5.5) |
| A hand-in's reason | not here | the owner's (7.3 item 1) |

## Sources

- BUILD.md on the `design` branch: 2.1 (crates), 2.4 (outside crates, `unsafe`), 3.2 (guards), 3.4 (slice 1b's line, the kill line, the early number), 4.2 to 4.4 (threads, crashes, binaries).
- REQUIREMENTS on the `design` branch: PERF-01 to PERF-11, TEST-01, DEP-20, F-05.
- docs/DECISIONS.md: V5-40, V5-41, V5-42 and its note, V5-47, V5-48.
- The design branch's experiments: E-01 (floors), E-03 (crossings), E-04 (WASM), E-09a2, E-09b, E-09c, E-09e (rivals), E-12 (journal), E-42 (recorder).
- spec/ledger.json, spec/slices.json, spec/SHAPES.md, spec/ROWSTORE.md, spec/RECORDER.md, spec/NOTES.md.
- crates/kernel/DESIGN.md, server/DESIGN.md, client/DESIGN.md; crates/kernel/tests/rules.rs; crates/sim/src/full_drive.rs and full_journal.rs; world/line.ts; server/line.ts.
- probes/README.md; probes/p4 (the hand-declared addon); probes/p4-perf/best (the measured form).

## Changed after review

An adversarial review read the first draft (2026-12-16). Each finding was checked against the files it named before it was acted on. One line a finding: what it said, and what changed.

### Design errors

- **A1** The queues could deadlock, and the page said both that a full queue holds the kernel and that the kernel never blocks: the kernel only tries to send, keeps an outbox, and pauses the ask inbox past an outbox's cap; returns go on queues with no bound; the kernel waits only in a park, and the counted pin counts that, with pauses recorded beside it (2.1, 2.2).
- **A2** Boot's end could not be named before reading a folder of full-size segments, and a crash before the boot record was flushed broke the chain of boot records: boot lists the retired folders by epoch and ends each at the next folder's first chain number; a life puts its own first segment on disk before any input; each file read is flushed first; `dir-lease.16` and `.17` hold with "end offset" read as a bound, and their text is an owner point (1.3, 2.5, 3.1, 7.3 item 9).
- **A3** Every round flushed, even one with only a commit-only row, which put two flushes on each write: a round flushes only when an answer waits on one of its rows, as etcd's `MustSync`; a round that switches segments first flushes the old one (2.3).

### Gaps

- **B4** Pick 6's claim about P4's lock was wrong, the loop served line calls only once a pass, and a step had no bound: the claim is corrected; the line queue is checked after every step; the committed size a `Ready` is capped (and 1a's 0 meant 1 MiB, not no cap); a spin after a wake; a take that says nothing follows (kind 13); the running sum named as most at risk; the hop timed at H6 in a frame fixed now (2.2, 2.8, 3.4).
- **B5** PERF-08, PERF-09, PERF-11 and TEST-01 had frames that were not fixed: each is written in full; PERF-08 has one write in flight only, with commit latency under load a separate recorded row; TEST-01 takes S8 pick 7's frame, with its known miss an owner point (5.5, 7.3 item 11).
- **B6** The `Ready` order was 1a's synchronous one, ending in `advance`, which panics in async mode: Node never calls `advance`, takes entries and hard state only from the storage messages, holds answers to the durable mark of the last row needing a flush handed out so far, puts entries into storage in the same step, and keeps the term at its floor (2.6).
- **B7** Read-backs could be dropped again before they were sent, the range a voter needs was not said, and one journal pointer cannot name rows that are not side by side: read-backs are pinned until taken; Node reads the progress view at each tick; kind 21's form 4 and kind 1 name rows by a rising list (2.6, 3.3).
- **B8** Zero-filled segments are E-01's slowest with three writers and stall small flushes; the rename sat on the write path; reads shared the writer's thread: `fallocate` through a safe call in an allow-listed crate (card 0017 question 2), a segment maker that renames off the write path, and a reader thread for flushed rows (2.3).
- **B9** H4b would have left the world red until H4c, and 5.1 said the monitors hold as they are: both drives live behind a mode until H4c, whose order moves the readers of kind 18 first, then switches with new baselines named, then retires the old form (5.1, 6).
- **B10** The page was silent on CP1 with Raft in Node: the port's copies are counted, H4b cuts them (shared entry data, messages taken, vectors reused), `consensus/` joins CP1's scan, and the bar holds (2.6, 5.4 gate 9).
- **B11** The wall's exception was wider than needed: the logger stays the port's own and a seeded random source moves into the `raft` crate, so the kernel's own code holds no `Arc` or atomic and CP7 stays whole (1.2).
- **B12** Missing steps: HK (PK1 and PK2's cuts, in the kernel page's frame), HC (the codec guard, after NOTES 50), H0b (7.4's edits), H12's check of the models by name, and the named refusals of what slice 1 leaves out (2.14, 6).

### Owner points

- **C** `dir-lease.16`'s text, TEST-01's known miss and two refusal names are owner points (7.3 items 9 to 11). Card 0017's question 3 now says plainly that a P4 miss on the laptop kills P4 and reopens V5-42, not only the addon, and the card says what changed after review; no question was added.

### Page mismatches

- **D, SHAPES 6.1**: the page uses 6.1's names inside the live folder, and 3.1 adds the live folder, the spare segment, the condemned file and the side files as draft edits (1.3, 3.1).
- **D, SHAPES 6.2**: "member id" on this page became the member name, carried in `HELLO`; the peer id is half of it; the disk incarnation is drawn once a dir (2.5, 2.7, 3.1, 3.2).
- **D, SHAPES 6.5**: the cut row's "last offset kept" is defined (3.1).
- **D, RECORDER 2.5**: the catch at the kernel thread's top is kept, with the reason, and RECORDER 2.5 is listed to change (2.9, 7.4).
- **D, RECORDER 2.12 and its 7.2 item 2**: both listed in 7.4.
- **D, ROWSTORE part 5**: its wait is a pause of the ask inbox with the applies held, not a block, recorded beside the pin (2.8, 7.4).
- **D, server/DESIGN.md 7.2**: a table of each point this page closes and its step, for H0b to mark there (7.5).

### Small points

- **E** The laptop's dirs and `fio` sit on WSL2's own disk, and Windows's own idle is checked (5.5); H5 waits on H4a (6); `dir-lease.7`'s bite comes at H6 (4); `links.4`'s two caps are read at the link thread, in MiB (2.7, 3.2); a `PING` goes at least once a second whatever else went (2.6); PK3 to PK6 are judged on the laptop (5.5); `link-pings.1`'s test moves both leaders onto one server first (4); the Raft tick is a `NodeOpts` dial, 1 ms in the world (2.6).
