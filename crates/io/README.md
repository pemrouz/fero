# io

The shell: everything around the kernel that touches the world (files, sockets, clocks, threads), so the same pure kernel runs in the simulator and in a real process. `io` decides nothing about a write: it hands [the kernel](../kernel/README.md) inputs and carries out the effects it gives back. Its one duty: an answer goes out only after the flush that covers its rows. The product reaches it through [the addon](../node/README.md) alone. Off Linux the crate is its start check alone, which refuses `no-server-here`.

Its design is [spec/SHELL.md](../../spec/SHELL.md); a number in brackets below is a section there. What a server keeps in its folder, and who may use it, is [spec/DISK.md](../../spec/DISK.md): which bytes are fixed, and what is done with a folder of an older form, is its section 3.

## Files

| `src/` | What it holds (each file's head says how it works) |
|---|---|
| **The seams** | |
| `start.rs`, `refuse.rs` | the start's check; `Refused`, a refusal with its name, code and sentence |
| `clock.rs` | the one file that reads a clock or random bytes |
| `disk.rs` | `Disk`, the seam every disk and `/proc` call goes through |
| `port.rs` | a kernel thread's ends of its queues, with no call that waits; `Bell`, which wakes it |
| **The root and the journal** | |
| `lease.rs` | a server start's record in `data/#log/`, and the lease thread that touches it ([DISK](../../spec/DISK.md) 2.2) |
| `hold.rs` | taking a table ([DISK](../../spec/DISK.md) 2.3): the holds, the read of what the newest `start` names, the new `start`, the let-go line; and the same read with no server (2.11) |
| `look.rs` | the look at a table's holds before its folder's voice is used, and a table lost ([DISK](../../spec/DISK.md) 2.5, 2.6) |
| `dir.rs` | the open of a root for one server start: its checks, its word and record, its own files |
| `journal.rs`, `segment.rs` | the journal thread, which posts each kernel thread the disk's free space; the thread that makes each segment and the reserve ahead |
| `read.rs` | a log file read in rows, as a take reads each range |
| `tables.rs` | the tables this start took, each on a thread of its own, group 0 first, and taken again once lost; one refused stays broken, and why an open waits ([DISK](../../spec/DISK.md) 2.3, 2.10) |
| `offsets.rs` | what the journal thread keeps of each group as its rows go by: its offsets, and when its rows are next to be saved |
| `saver.rs`, `saves.rs` | a group's saved rows ([DISK](../../spec/DISK.md) 2.7): the thread that writes them, and the file as a take and a restore read it |
| `fill.rs` | saved rows sent to a server far behind, and taken there (DISK 2.15), on the saver's thread: chunks behind a link's other frames, no faster than `links.bulk` |
| `reader.rs` | the reader thread: a group's restore, Raft's read-backs, and each read of the log a log reader asks ([LOG](../../spec/LOG.md) pick 5), from the tables taken; of a table not held here, every kernel thread told it is lost |
| `parts.rs` | a part of a group's log read from its files, for a read-back or a log reader: each file looked over once, with places to read on from |
| `root.rs` | the root's tree: `data/`, `data/#log/`, the root's id, a start's `runs/` folder, and `read`, the root read with no server ([DISK](../../spec/DISK.md) 2.11) |
| `store.rs` | the store thread's work: each ask answered from the table's `start` ([DISK](../../spec/DISK.md) 2.9); the store's exclusive create ([HEAL](../../spec/HEAL.md) 2.3); the store thread, which does each kernel thread's asks and answers them as tape kind 5 |
| `tape.rs`, `stood.rs` | the tape writer thread, and what a later file begins with; `Made`, what a Node was made with; `Trace`, a root read back |
| **The links** | |
| `names.rs` | the members off `hosts`, their peer ids, and which of two dials |
| `hosts.rs` | each other host's disk id, kept in the root from its first `HELLO` and read back at the start ([DISK](../../spec/DISK.md) 2.2) |
| `link.rs` | one link's bytes, with no socket: frames cut and read, the `HELLO` checked |
| `links.rs`, `links/` | the link threads: the port, the dials, the reads; a link's writes, the routing to kernel threads; a client link's credit, its frames held past the window and forms 13 and 14 (`credit.rs`, [SURFACE](../../spec/SURFACE.md) 5.19) |
| `dirhost.rs` | the directory host: the box's soft directory at its `rendezvous` address, on a thread of its own, and the take-over when its host stops ([HEAL](../../spec/HEAL.md) 2.13) |
| `sock.rs` | a link's socket, plain or (a test build) under TLS |
| `ws.rs` | a web page's link: the upgrade, which pages are let in, and a WebSocket's messages, each one frame ([BROWSER](../../spec/BROWSER.md)) |
| **The kernel threads** | |
| `kthread.rs`, `kthread/` | a thread's loop over its Node; the calls that cross the line to it, how it ends, what it counts |
| `hub.rs` | a line call over all the threads; how a thread is made; the halt they share |
| `lapse.rs` | a session's lapse, carried across the threads |
| `wake.rs` | the main thread's one wake until a take |
| **A server** | |
| `server.rs`, `server/standin.rs` | one server's threads, started and stopped; the stand-in main thread |
| `line.rs`, `room.rs` | the addon's safe half: the settings, each line call read; the buffer a call fills |
| **Tests' tools** | |
| `load.rs`, `load/` | a client of one session; subscribers that count deliveries (`watch.rs`), as a page's too (`page.rs`) |
| `meter.rs`, `steps.rs`, `timing.rs` | where the time goes: a server's, a kernel step's, an ask's |
| `dials.rs` | the dials' test switch, read by `bare` and the addon's test build |
| `bin/bare.rs`, `bin/load.rs` | the two programs below |

Four cargo features, none in a build that ships: `switch` (rule markers can go off), `pins` (the addon reads `line.rs`'s `FERO_PINS_` switches), `tls-timing` (`rustls` under the links, 2.11) and `peaks` (the most a credited link held, and `flow`'s, for `tests/e2e_credit.rs`; the tests turn it on through a dev-dependency).

## Run a server and a client by hand

`bare` is one server with a stand-in main thread and no JavaScript. `load` is a client of its default project `shop` and resource `orders`.

```
cargo build --release -p io --bins
mkdir -p target/s0
target/release/bare target/s0 127.0.0.1:47391 0               # Ctrl-D stops it cleanly
target/release/load 127.0.0.1:47391 10 8 1000 0 0 1 --every   # in another terminal
```

`bare <dir> <hosts> <me> [<project> [<resource>]]`: the dir must exist; `hosts` is each server's loopback IP and port, commas between; `me` is this one's place, from 0. For a cluster, start one a place, each with its own dir. `bin/bare.rs`'s head explains each line it prints.

Its switches come from the environment. One shown with `=1` is on at any value, `0` too. A wrong `THREADS`, `CORES`, `DIALS`, `TAPE` or `TLS` stops it with status 2; a wrong number in the others is passed over in silence.

| `FERO_BARE_...` | What it does |
|---|---|
| `THREADS=shared\|group\|one` | where the groups run, `shared` when unset (2.15) |
| `CORES=<T>` | the most threads that groups share, 2 or more; one a processor when unset |
| `MORE=<name>,...` | more resources to open |
| `LEAD=<k>` | hands every group a copy gains to server `k` |
| `DIALS=threads=<n>,ready=<bytes>` | the link threads (1, 2 or 4); the most committed bytes one Raft `Ready` hands out |
| `FLUSH_MS=<ms>` | a disk whose every flush takes that long |
| `TAPE=off` | the tape records nothing |
| `TLS=<dir>` | links under TLS by its `ca.pem`, `server.pem` and `server.key`; needs `tls-timing` |
| `METER=1` | a line `meter` on the input prints each kernel thread's counts so far |
| `ASKS=1` | after a line `time` on the input, each client ask is timed; printed at the stop |
| `LISTEN=1` | the listen call on for the first resource |
| `EARLY=1` | a planted fault: answers go out before their flush |
| `FAULT=<path>`, `FAULT_HUB=<path>` | once that file is there, a kernel fault: in Node, or in the hub |
| `PANIC=<path>`, `PANIC_KERNEL=<path>` | the same, a panic: on another thread, or on a kernel thread outside a step |

`load <hosts> <seconds> [<window> [<rows> [<calls> [<rate> [<spread>]]]]]`: `window` asks in flight (8), over `rows` rows (0, one row), `calls` of each 100 asks method calls (0), at most `rate` asks a second (0, no limit). `spread` 1 puts each row in a partition of its own, so both groups are written (0).

| Flag | What it does |
|---|---|
| `--fill` | writes each row once first, then prints `filled`; the seconds count from there |
| `--bytes <n>`, `--number` | each value a text of `n` bytes; or the write's number, an int |
| `--one` | each row's key is one text step, the only kind a server's `data` reads; it spreads the rows |
| `--draw <seed>` | each timed write's row is drawn, not in turn |
| `--marks` | each write after an answer waits for the next 1 ms mark |
| `--frame <n>` | at most `n` asks a frame |
| `--every` | prints a line each second |
| `--watch <n>` | no writes: `n` subscribers of the whole resource on the first host; the seconds count from the first delivery |
| `--cpu <pid>` | with `--watch --every`, that process's CPU ticks on each line |
| `--credit` | with `--watch`, each link sends a window of 2 MiB and frees what it reads, as a client does; without, it sends none |
| `--ws` | with `--watch`, each link is a web page's, a WebSocket |
| `--tls <dir>` | links under TLS, checked against `ca.pem`; needs `tls-timing` |

A stopped server's dir, or a copy of a running one's, is a trace: `cargo run --release -p io --example trace -- --out <new folder> <dir>...` readies it for [the viewer](../../world/README.md) (2.9). `--example reroll -- <bytes> <a start's folder> <empty dir>` writes a recording again in files that small, as the debugger's test wants it. The timed runs are in `perf/` (5.5).

## Tests

`cargo test --release -p io` runs them; `--features tls-timing` adds the links' rows under TLS (`openssl` needed). The tables' rows are in `tests/common/`. Those of the dir and the journal run on `FaultDisk` (`fault.rs`), the real disk with planted failures and power cuts.

| `tests/` | What it holds |
|---|---|
| `rules.rs` | the walls below |
| `disk.rs` | each call of the disk seam on the real file system |
| `plants.rs` | the tables: the root and a start's record, the take, the journal with a power cut at every disk call, the boot, the links on bytes and on real sockets, one server's threads, a kernel thread a group. Each row is green, and each rule marker, switched off, turns its named rows red ([rule](../rule/src/plants.rs); `PLANTS_SHOW=<id>` prints every row one id turns red) |
| `procs.rs`, `races.rs` | a table's take between real processes; four starters at a time racing for one, against a plain model |
| `restore.rs`, `reads.rs` | restores and read-backs; each read of the log against a plain model, drawn from seeds |
| `crash.rs` | a journal writer killed at drawn moments loses no row a mark covered |
| `links.rs` | the links' rows under TLS, and out of handles |
| `ws.rs` | a web page's upgrade and messages on bytes: what is let in, what closes the link, any bytes at all |
| `log.rs` | L5: each read of the log across segments, in pieces of at most 1 MiB; a sub's `CREDIT` passed on, a link's stopped |
| `credit.rs` | P2: a client link's window and count, forms 13 and 14 under `one`, `group` and `shared`, the close's `END`s, a link with no `CREDIT` cut at 8 MiB, a credited watcher |
| `e2e_credit.rs` | P2 end to end: a slow reader of a real server under `one`, `group` and `shared`, paced, skipping, its rows a fresh picture's, the memory held for it bounded |
| `dirhost.rs` | a server hosts the directory and announces to it; another takes the host's place; a lookup's round trip, timed and ignored |
| `takes.rs` | the take as a library ([DISK](../../spec/DISK.md) 2.3): holds made, judged, beaten and let go, a `start` through a power cut, the read of what a `start` names and a missing file |
| `holds.rs` | the disk form's rows ([DISK](../../spec/DISK.md) 5): servers sharing a root, the take killed and held up at each call, `data/` deleted under them, each order of the look and the deletes; and sweeps: a server's life stopped at its disk calls, each file harmed, a delete or a copy in any order |
| `fill.rs` | a server far behind given its leader's saved rows (DISK 2.15): each way the send or its take is cut, late or refused |
| `store.rs` | the store's rows: an id file and a create, with a power cut, a crash or a pause at each step; the thread's answers, each to the thread that asked |
| `server.rs`, `line.rs` | one server's threads in this process; the same driven as the addon drives it |
| `shared.rs` | the rows of several kernel threads again, on shared ones (`IO_GROUP_ROW=<name>` runs one) |
| `three.rs`, `watch.rs` | three `bare` processes: leaders killed (`IO_THREE_SEED` is the seed); subscribers served by a follower |
| `tape.rs`, `recorder.rs`, `lines.rs` | the tape writer; real tapes replay the same, after a fault too; a life's line view is what its main thread got |
| `count.rs` | ignored: a frame's instructions on a link thread, run alone under callgrind (its head says how) |
| `flush_time.rs`, `look_time.rs`, `fill_time.rs`, `opens.rs` | timed readings, ignored: run each alone, with `-- --ignored --nocapture`; and in `opens.rs`, the bar of a thread of quiet groups' park (PERF-12's reading is the addon's, `crates/node/tests/idle.rs`) |

## Walls

`tests/rules.rs` reads the source and the manifest, and holds that:

- there is no `unsafe`, and only `clock.rs` names a clock or a random source;
- no thread waits inside a channel's receive, no queue has room for 0, and `kthread.rs` and `kthread/` name no lock, sleep, wait or channel;
- everything but `start` and `refuse` is Linux only, and nothing hides code from the scan;
- the dependencies are `kernel`, `wire`, `rule`, `directory`, `mio` and `nix`, and `rustls` for `tls-timing` alone. A new one goes in the test's `DEPS`, an outside crate in [crates.json](../../spec/crates.json) too, which `node tools/crates-gate.mjs` holds.

`sim` is a dependency of the tests alone. `cargo check -p io --target wasm32-unknown-unknown` is the build off Linux.

## The why

[SHELL](../../spec/SHELL.md): the crate 1.1, threads and queues 2.1, the loop 2.2, the journal 2.3, the root and a start's record 2.4, boot 2.5, links 2.7, the line 2.8, the recorder 2.9, time 2.10, several kernel threads 2.15, tests 5.2 to 5.4, pins 5.5.
