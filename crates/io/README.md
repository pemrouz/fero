# io

The shell: everything around the kernel that touches the world (files,
sockets, clocks and threads), so the kernel itself stays pure and the same
kernel code runs in the simulator and in a real process. Its design is
[spec/SHELL.md](../../spec/SHELL.md); it is built step by step by that
page's section 6.

It runs on the standard library, on Linux only, and has no `unsafe` of its
own (`#![forbid(unsafe_code)]`). The outside crates it takes hold their own
`unsafe` and are each on the allow-list, [spec/crates.json](../../spec/crates.json),
at a pinned version with an allowed licence (V5-58). Off Linux the crate is
its start check alone, which refuses to start a server with
`no-server-here` (126).

## Built so far

| File | Step | Holds |
|---|---|---|
| `src/refuse.rs` | H1 | `Refused`: a name of SHAPES 11.7, its code and a plain sentence |
| `src/start.rs` | H1 | the start's check: Linux only, else `no-server-here` (SHELL 2.14) |
| `src/clock.rs` | H1 | the one file that reads a clock or random bytes: the steady clock and the wall clock as numbers, 16 random bytes, a file's time to and from a number (SHELL 2.10) |
| `src/disk.rs` | H1 | the `Disk` seam every disk call goes through, `/proc` reads among them, and `RealDisk`, the product's one form; `reserve` is `fallocate` through `nix`; since H2's review, `hold` (a `flock` with no wait, kept for the open file) and `file_id`, a file's device and inode (SHELL 2.3, 2.4) |
| `src/port.rs` | H1 | the `Port` type: `PortOut`, the kernel thread's end of a queue out, with `try_send`, its outbox in order and weighed against a cap, and an unpark after each send; `PortIn`, its end of a queue in, with `try_recv` (SHELL 2.1) |
| `src/lease.rs` | H2 | the dir's lock: the record, one line written whole to a side file and hard-linked onto `lock`; judging a holder (another machine's never taken; in this boot and pid namespace by its pid and start time, a zombie dead; else by its lease alone), the watch for the rest of a lease before stale (a holder judged by its lease at least two touches and a poll), the takeover under its marker, held by `flock` from before its link until it is gone, with a second look, a stale marker moved only under a hold on the very file judged, by a rename and a look, the epoch one past every name; the dials checked before any disk call; the lease thread, which touches its own record through its handle and stops the process with `dir-held` (122) on a foreign one or none, and which, if it cannot start, lets the lock go; a release that removes `lock` only under the marker and only if it names its own file (`dir-lease.1`, `.3` to `.13`; SHELL 2.4, with "H2's review fixes") |
| `src/dir.rs` | H2 | the open of a dir: the lock first (`.2`), the live folder renamed to `retired-<k>` (`.15`), the member id, the bound, `boot-<E>` written and flushed before any retired folder is handed out (`.16`); `Life`, which makes only names of its epoch (`.14`) and rolls a file by a new file and an unlink (`.18`); `Retired`, a folder read only, opening only names of its epoch, and never read past the sizes the open took once right after its renames, nor past its bound, shared in chain order over those sizes (`.17`) (SHELL 2.4, 2.5) |
| `src/dir.rs` | H3 | `Files`, a life's folder for another thread: it makes, renames, flushes, lists and opens only names of its epoch (`dir-lease.14`'s marker, moved here from `Life::create`); `Retired::flush`, a flush through a read-only handle (SHELL 2.5, "As built at H3") |
| `src/lease.rs` | H3 | `Look`, a look at `lock` for another thread: whether it still names this process's file, by one `stat` call |
| `src/disk.rs` | H3 | `write_at`, one positioned write that may be short |
| `src/journal.rs` | H3 | the journal thread, one stream a process: Node's rows a buffer a step, in rounds of one positioned write each, a short write written again (`journal.6`), in buffer order (`.1`), a cut row before the entries it cuts for (`.7`), the cut row's last offset kept worked out from the batches; after a round with a row asking a flush, one `sync_data`, the look at the lock, and the durable mark, the last chain number written before the flush began (`.2`); a failed write or flush condemns the dir and posts no mark (`.12`); a buffer with no rows asking a flush flushes what came before it; the dials checked before any disk call (SHELL 2.3, 2.5) |
| `src/segment.rs` | H3 | the segment maker: one spare kept, made at full size by `fallocate` and flushed with its folder (`.18`, `.11`), named `journal-<E>-<N>` only once its head is on disk, the folder flushed after the rename at a site of its own; a full disk shows only there, as `disk-full` (71); at a clean stop the spare is removed and the folder flushed |
| `src/boot.rs` | H3 | boot: the refusals (a condemned dir, another dir's file, a version it cannot read, `.17`), every segment by epoch and name, a folder ended at the next folder's first chain number and a segment at the next one's name (`.4`), the newest read to where its chain stops (`.3`), a torn end cut (`.5`), but a bad row with a whole row of a later chain number after it, found by a look past it in reach of the least row, tainted (`.16`), each batch under its own checksum, the group check through cut rows (`.8`), every group after a bad row tainted (`.16`), each segment read flushed, and the rows handed back as tape kind 6's pieces |
| `src/reader.rs` | H3 | the journal reader: a reopen's restore (`NodeOut.restores`) answered with every row up to its last chain number, read as boot reads, each batch checked, in pieces |
| `src/refuse.rs` | H5 | `config` (120), the start's refusal for a setting that does not fit |
| `src/names.rs` | H5 | the members off `hosts`: each one's name, `kernel::resource_id` over the project and its address as written, its peer id the name's first eight bytes, and who dials (the lower name); a list that does not read refused `config` (SHELL 2.7, "As built at H5") |
| `src/link.rs` | H5 | one link's bytes, with no socket and no clock: whole frames cut by their length, a length past the cap closed `too-large` before its body (`links.4`); the peer's `HELLO` checked before Node hears of the link: version 1, the project (`links.2`, `wrong-project`), a member's name against the list and against who dials (`wrong-cluster`); the rest of the first frame sealed again; each later frame read into its parts by `wire::parts` under the batch cap, the Raft bound and with an ask written again (`links.4`, `.7`, `.5`), a frame that does not read closed `bad-shape` (`links.3`); outside writes and calls in stream 0 marked `forbidden`; this server's own `HELLO`, Node's bytes |
| `src/links.rs` | H5 | the link threads, 1, 2 or 4, each in its own `mio` readiness loop with a waker: the listener on this server's own entry of `hosts`, a loopback address unless the test setting opens it (`links.6`), each link taken going to the thread with the fewest; the dials, each member's on one thread, again after `redial_ms`; this server's `HELLO` first on every link; a link's up, frames and down in order on its kind's inbox, held on the link while the inbox is full; whole frames from the kernel side written with their shared parts in place by vectored writes of up to 64 pieces, and `Sent` once a pass; the silence close at 10 x `ping_ms` (member links, and links with no `HELLO`); the kernel's close after its queue; a member link past `member_cap` closed and dialled again; each close counted by cause (SHELL 2.1, 2.7) |
| `src/port.rs` | H5 | `PortOut`'s taker: a thread to unpark, or a link thread's `mio` waker to wake |
| `src/port.rs` | H6 | `Bell`: every thread that sends to the kernel thread counts its send and then unparks it, so the kernel thread parks only when it has taken every item sent; `woken`, how far the unparks have reached, for the counted block; `PortBack`, a return to the kernel thread with no bound (SHELL 2.2, "As built at H6") |
| `src/journal.rs` | H6 | a bounded queue of 1,024 buffers in, sent to with `try_send` from the kernel thread's outbox; the marks and stops back on a `PortBack`, the bell rung after each |
| `src/reader.rs` | H6 | the reader on a thread of its own: a restore answered once the mark reaches its last chain number; each read-back (tape kind 21's form 4) answered with the top part of its range, whole entries ending at its last, at most 1 MiB of batches and at least one entry; for each closed segment, each group's lowest and highest index, built on its first read, so a read-back opens only the segments that can hold its range, and the newest; one it cannot read stops the process |
| `src/lease.rs` | H6 | `.7`'s off form: no lease thread, and a `Toucher` the kernel thread calls at its ticks |
| `src/kthread.rs` | H6 | the kernel thread's loop over Node, made on that thread (Node holds `Rc`s): each pass the returns (marks, stops, the reader's answers, `Sent`), a line call, then member frames and asks in turn with the line looked at after each, then a tick every 5 ms with the steady and wall clocks; each step's effects out through its queue's outbox (rows to the journal, frames and closes to the links, restores and read-backs to the reader); a restore past the mark sends the journal an empty buffer that asks a flush and waits for the mark; the wake at most one in 200 µs while busy, at once when idle; a spin of 50 µs, then its one park; the ask inbox paused while an outbox is past its cap, each pause counted by cause with its time; the counted block; a stop by a journal's or a reader's stop |
| `src/server.rs` | H6 | one server's threads put together in 2.5's order (the dir, boot, the journal, the reader, the links, the kernel thread, Node made with every life's copies restored at their open), its line calls, its stats, a clean stop; the stand-in main thread's turn (takes until a take ends without kind 13, one handed-in write for each call taken) and the hop's buckets, 0.5 µs each |
| `src/load.rs` | H6 | a client of one session over real sockets: writes numbered in each slot's stream, a window in flight, a rate, a share of calls, rows in one partition or each in its own (`spread`); a write told "not now" sent again after its wait, `moved` followed, every open write sent again on the next server when a link ends |
| `src/bin/bare.rs` | H6 | one server and the stand-in main thread, for `three.rs` and the hop; its lines say when it is up, when a copy starts or stops leading, its applied indexes, the hop's buckets and the counted block at its stop; test switches from the environment: the duty's plant, a slow flush, a short lease, the hop, the listen call |
| `src/bin/load.rs` | H6 | `load`'s client for a set time, printing what it was answered |
| `src/tape.rs` | H7 | the tape writer thread (SHELL 2.9, "As built at H7"): buffers of 64 KiB or more handed by the kernel thread through a bounded queue it never waits on, each written whole by one positioned write behind the file's header, files `tape-<E>-<n>` named by their first event and rolled at 64 MiB, this life's files kept to a window of 1 GiB, never flushed, the buffers handed back emptied; a failed write ends the tape and counts the bytes let go; `Made`, the `node-<E>` line of what each life's Node was made with; `Trace`, a dir read back as a trace (each life's tape files joined and checked, its `node-<E>`, each folder's journal rows in chain order, a segment read only as far as its rows go, a piece of 1 MiB at a time, since HT6); since HT4 one entry a kernel thread of a life; since HT6 a quiet thread's buffer is handed at a tick 200 ms after its last hand, once it holds an input that is no tick (`age_ns`; SHELL 2.15, "As built at HT6: the picks", 14) |
| `src/kthread.rs` | H7 | the hand-off to the tape writer after each step, its outbox a fourth cause of the ask inbox's pause; the last digest at a clean stop; Node stepped inside `catch_unwind`, and on a fault every buffer written, the faulting input last, before the halt `Fault` (`input-recorder.5`) |
| `src/server.rs` | H7 | the tape writer started with the other threads and stopped last; `node-<E>` written before the kernel thread starts; `panic_hook()`, which aborts on a panic on any thread but the kernel thread; the halt `Fault` written and aborted on; a call's wait parks 10 ms at most at a time, so a caller sees a kernel thread that ended |
| `src/bin/bare.rs` | H7 | the panic hook installed first; `FERO_BARE_FAULT=<path>`, R11's plant: once the file is there, a fresh point of a resource never opened; the stop line's fourth pause number (the tape) and `tape-lost <bytes>` |
| `src/kthread.rs` | H6's review | each pass tries every outbox and judges the pause first; while the ask inbox is paused its asks are no work, so the loop parks; the line looked at after each return as after each input; `Stats` gains the passes, the asks taken, the pause now, the restores held and the most steps a line call waited (`call_wait`) (SHELL 2.2, "H6's review fixes") |
| `src/server.rs` | H6's review | `woke` and `wait_wake`: the stand-in main thread turns only when the count of wakes has moved since its last turn, read before its park, so an unpark an answer left over is no wake |
| `src/disk.rs` | H6's review | `SlowFlush`, a test's disk whose every flush takes a set time (moved from `bin/bare.rs`) |
| `src/link.rs`, `src/links.rs` | H6's review | the cut waits for a header's 12 bytes; a link writes this server's `HELLO` whole before it reads; the `forbidden` marks counted (`Links::forbidden`), not carried to the kernel side |
| `src/bin/bare.rs` | H6's review | a turn only on a wake; its 100 ms timer prints its status and checks the fault's plant with no turn |
| `src/split.rs` | the hop's cuts | the hop's split, a test's switch (SHELL 2.8, "The hop's cuts, before H8"): each line call marked at its post, its take, its step's end and its answer, its time split into *wake*, *behind* (by the steps' inputs), *loop*, *own* and *back*, summed over all calls, the p99 tail and the calls past the room, with the ten slowest; each step's length kept by its input |
| `src/room.rs` | the hop's cuts | `Room`, the one buffer a call that fills one writes into, made once at the take room's length and never grown or moved, lent whole with each take and read and given back in the answer, Node writing from its first byte; at H8 the addon's one external `ArrayBuffer` (cut 2) |
| `src/kthread.rs` | the hop's cuts | `Call::Take` and `Call::Read` carry the room and `Answer` gives it back; the split's marks when its switch is on; the wake's window, `Loop::after_wake_ns` (500 µs): after it gives a wake the kernel thread spins to the window's end before it parks (cut 3) |
| `src/server.rs` | the hop's cuts | `turn` takes into the room; `post_at` and `answer_parked` for the split's marks; `Hop.split`, the split's sums |
| `src/bin/bare.rs` | the hop's cuts | the take room back to the main thread's 1 MiB, a reopen's notices past it told in parts (cut 5); `FERO_BARE_SPLIT=1`, the split's lines after the hop's; `FERO_BARE_WAKE_US=<µs>`, the wake's window, 0 for none |
| `src/line.rs` | H8 | the addon's safe half (SHELL 2.8, "As built at H8"): `Settings`, one SHAPES 4 object of `project`, `hosts`, `me` and `dir`, each of its type and no other key, else `config`; `Shell`, one server for a Node process, every dial the shell's; `step(kind, input, buf)`, each call read from its tape kind and its bytes by `wire`'s tape reader, whole, kind 15 (the drain) refused; the take room kept for the process, filled in place when the caller's buffer is that room, and a read room, grown to the largest size asked, through which reads, health and any other take are copied |
| `src/room.rs` | H8 | a room lent with the size the caller asked, which the tape records and Node fills at most; `Room::kept`, a room never freed, so the addon's one external buffer over it cannot outlive its memory |
| `src/kthread.rs`, `src/server.rs` | H8 | the wake a function (`Wake`) the kernel thread calls where it unparked a thread; `Call::Health`, call 4, with a room as a take and a read have |
| `src/journal.rs` | HT2 | chain numbers given here (SHELL 2.15, "As built at HT2"): each `Buffer` names its kernel thread, and its rows take the next chain numbers in the order the buffers come (`journal.1`'s second site; thread 0's own numbers must be the chain numbers, any other thread's run from 1 each life); after a flush, each thread whose rows it newly covers is told `Mark { thread, own, chain }`, its own last row written before the flush began and the stream's mark (`journal.2`) |
| `src/reader.rs` | HT2 | a restore under `group` asked by the thread's own last row and its group (its own row n is the n-th row of its group in the life), its pieces tiling chain numbers with the group's rows alone, read at least to the chain number before the life's first whatever mark it is given (HT2's review fixes); the restores queued together read in one pass, each segment once (`restores`, `passed`) |
| `src/kthread.rs` | HT2 | `Durable` stepped with the thread's own mark; a restore held until that mark reaches its last, then asked with the stream's mark; the kit gives the thread's number, its own mark and the stream's mark apart (all three as before under `one`), and a mark that names another thread is not taken (HT2's review fixes) |
| `src/tape.rs` | HT4 | a node record and tape files a kernel thread (SHELL 2.15, "As built at HT4", pick 2): `node-<E>-<k>`, head `fero-node 3`, with `held`, `thread`, `group` (`all` under `one`; the front's `none`, a group's `<32 hex resource id>:<g>`) and `threads`; `tape-<E>-<k>-<n>`; one writer for the life, an end a thread (`TapeWriter::end`), the window over all the life's files; `Trace` reads every thread's record and tapes of a life and refuses `fero-node 2` |
| `src/journal.rs`, `src/reader.rs` | HT4 | a port, a marks queue and a bell a kernel thread (`join`), told when the thread is made; a mark to its thread's queue, a stop to every thread's; each restore and read-back answered on its thread's queue (pick 13) |
| `src/port.rs` | HT4 | `Lane`, a line queue with its bell; `PortOut::another`, a second sender on one queue |
| `src/wake.rs` | HT4 | the wake hook under `group` (pick 11, `main-wake.1`'s `io` site), the atomics' own file: a thread whose Node wakes marks itself woken, and the main thread is woken only when it has taken since `io`'s last wake; the addon's wake behind a mutex only the winner of the taken flag reaches, since it is not `Sync`; the wakes counted on the front's stats |
| `src/hub.rs` | HT4 | the hub on the calling thread (pick 6): every line call recorded first on the front's line queue as kind 24 (`input-recorder.6`'s `io` site); call 8 finds or makes each group's thread, sends forms 10 and 4, writes the table to the hub's copy, each group thread and each link thread, and returns once every link thread holds it; call 9 out of every table, then form 10's close; a take gathers the woken threads (form 12), merges by `kernel::hub::merge` and takes by `hub::take`; call 1 split by group; a fresh point form 11 to both threads; calls 3 to 6 whole to the front. `Template` makes a thread (its kit, `node-<E>-<k>`, the link threads' hand-over put first on its line queue); `Halter`, the first halt's wait for every other thread to hand its tape at a fault (`input-recorder.5`'s second site) or drop its tail, counted, at any other halt; a name open already answers its number (HT4's review fixes, pick 6); `Ticks`, `dir-lease.7`'s off form |
| `src/links.rs` | HT4 | under `group` (`Links::start_routed`) each link thread routes by its copy of the table (pick 7): a frame whose messages all go to one thread whole, any other in part (kind 25), a thread that takes every message of a frame taking it whole; a `PING` to every thread, the last member `PING` kept for a late thread; `Ctl` messages for a new thread (answered with the hand-over: each link up with its `HELLO` and each member link's last `PING`), an open and a close; `links.3`'s second site, call numbers rising on a client link across every thread and on a member link for each of the peer's threads (HT4's review fixes, pick 1); each thread taking a frame in part handed the link thread's parts with it (pick 5); `Links::hold`, a test's switch that holds what the hub tells the link threads; a `SUB` number live at another thread held behind form 9 (pick 9); a client link's frames joined into one (`cluster-version.1`'s `io` site, the checksum combined), each frame's bytes to its own thread's `Sent` |
| `src/kthread.rs` | HT4 | `Lined`, a line queue's items (a line call, a hand-off, a gather, the front's record, a frame arrived, a peer's queue, a route), taken whole at the head of each pass and after each input; a step's hands sent after its other effects; the halt of every thread (pick 12); stats gain `records` and `ticks`; at a clean stop a group's thread steps its line queue once more, so the front's last records and a close's hand-offs are stepped |
| `src/kthread.rs`, `src/wake.rs`, `src/hub.rs`, `src/links.rs` | HT4's review | under `group` a thread steps one Tick before anything else, and takes its whole line queue after it takes each inbox item and before it steps it; a frame in part stepped by `Node::step_part` with the link thread's parts; the wake hook's four atomics `SeqCst`; an unnamed halt named by a journal's stop waiting on the returns; `Stats.gap`, a test's switch that holds a pass between its line read and its inbox take; under `one` no allocation each pass that HT4 added (spec/SHELL.md 2.15, HT4's review fixes) |
| `src/server.rs` | HT4 | `Opts.threads`: `one` (every group on thread 0, as before) or `group` (the front, thread 0, and a thread a group made at its open); its calls through the hub under `group`; `views()`, each kernel thread's number, group, stats and meter; kernel threads named `fero-kernel-<k>` |
| `src/meter.rs`, `src/bin/bare.rs` | HT4 | `FERO_BARE_THREADS=one\|group`, `group` when unset then, `shared` since (spec/SHARED.md pick 32) (pick 1); under `group` a `meter` line a kernel thread, `meter thread=<k> group=<g> at=<ns> ...` with its counts and `records=<n>`, the journal's counts and the applied indexes on the front's alone (pick 15); the stop line's counts summed over the threads; the listen switch's fields a count of 0 |
| `src/hub.rs`, `src/kthread.rs`, `src/server.rs` | HT4's second fix round | (SHELL 2.15, "HT4's second fix round is built") a queue found gone once the stop was asked ends the thread as a stop, no halt, and `Stats.gap` at 3 holds through a stop; an open's `Route` to its own two threads and a new thread's line queue to its resource's other thread alone (`#sessions`' threads to every one), the hub counting the line items it gives (`Hub::given`); a pass that stepped only ticks parks with no spin; a close puts `Unroute` on its threads, counted in `Stats.routes`; `records` summed with the meter on alone; the meter's `applied` from `Node::entries`; the front tells the hub its link downs with its count of line records (`Downs`), and a hand-in made while a root call is kept waits for the front to step its record, then lets go the root calls of each link the front saw end before it |
| `src/hub.rs` | HT5 | every line call by `kernel::hub`'s `Line` over a door of this file's (SHELL 2.15, "As built at HT5", picks 1, 2, 4, 5, 8 and 9): only a gather, a read, health and a local `SUB` or `END` are waited for; the caller's buffer filled on the calling thread; a call that names no open resource whole to the front; a panic inside the call a kernel fault with every tape written (`inside`, `Hub::call`; pick 6); one function, `place`, saying where a group runs |
| `src/lapse.rs` | HT5 | the `Relay`, a lapse's two phases across the threads: form 2 to every thread but the two of its resource, or but its own under `shared`, form 3 to the thread that waits once each holds it, form 7 after the apply or at a close of `#sessions`; the life's lapsed sessions; an open's form 4 read and its hand-offs queued under the same lock (pick 7) |
| `src/kthread.rs`, `src/hub.rs` | HT5 | the front's records of line calls left in one buffer the hub and the front swap (`Left`), with no unpark, an item for the front taking the records left before it along; the front steps them before its tape is handed at a fault (picks 3 and 15); forms 2, 3 and 7 by the relay |
| `src/reader.rs` | HT5 | a group's restore held 50 ms at most for its resource's other group's, so a start reads the journal once, and every other ask answered meanwhile (pick 13 and the review's fix 1; `Pairs`, `passed`) |
| `src/line.rs`, `src/server.rs`, `src/split.rs` | HT5 | the addon's server on shared threads (`Shell::start`; `start_on` a test's), its calls straight into the caller's buffer (`Server::line`); the feature `pins`' `FERO_PINS_THREADS`; the split and the report summed over the threads (pick 10); the panic hook lets a panic inside the hub's call through |
| `src/tape.rs`, `src/hub.rs`, `src/kthread.rs`, `src/server.rs`, `src/bin/bare.rs` | shared threads | (spec/SHARED.md) `Threads::Shared(T)`, what the addon runs, and `bare` when nothing is said: at most T threads that hold groups, one a processor unless `FERO_BARE_CORES` says; the hub asks `kernel::hub::Seats` which thread each group of an open runs on, under `group` too, with no limit there; a shared thread is told every other's line queue, publishes the first resource's groups alone, and gives a restore's pieces (64 KiB at most) and its other inputs turns of equal time; the node record's `threads=shared cores=<T>` and `group=opened`; `Server::seats(<number>)` and `bare`'s `seats` line; `FERO_BARE_MORE`, more resources |
| `src/links.rs`, `src/kthread.rs`, `src/journal.rs`, `src/server.rs` | the clean stop | (spec/SHELL.md 2.15, "The clean stop is built") a stop first tells the link threads to read no more (`Links::quiet`) and waits, for at most 10 x `ping_ms`, until each has handed out every frame it cut; then the kernel threads stop, each one's last pass stepping all its queues hold (`Run::last`), its journal outbox emptied before its tape closes; and the journal thread writes every row it was given before it ends. A link's end hands out the rest of a frame that waits at a `SUB`, and what waits for a thread that did not close the link |

## Its gates

- `cargo test --release -p io`: the unit tests and `tests/rules.rs`, the
  wall (SHELL 5.4, gate 3): no `unsafe`; only `clock.rs` names a clock or a
  random source; no file waits inside a channel's receive; the kernel
  thread's files (`src/kthread.rs`, `src/kthread/`, from H6) name no lock,
  no sleep, no wait and no channel type, so they reach their queues only
  through `Port`; no `#[path]` or `include!`; no queue of capacity 0
  (std's zero kind takes a lock on every call; since H6); every module but
  `refuse` and `start` Linux only, and each binary's code in its module
  `linux` (since H6); the dependencies exactly those listed, each outside
  crate in the Linux table alone. Its `the_checks_can_fail` plants each
  break.
- `cargo test --release -p io` also runs the lease table, `tests/lease.rs`
  (SHELL 5.3: 52 rows in `tests/common/rows.rs`, each a dir on a real
  temporary folder and one or more processes, each a `FaultDisk` with a
  planted identity, a log of calls, pauses, crashes, a clock step and a
  power cut that loses what was not flushed, in `tests/common/fault.rs`);
  the bite, `tests/plants.rs` (SHELL 5.4, gate 2: each `dir-lease.*` id
  switched off in turn turns its named rows red, `.7` since H6;
  `IO_PLANTS_SHOW=1` prints each id's red rows); and `tests/procs.rs`,
  real processes on the real `/proc`: a child holding the dir until it is
  killed, a zombie child, two children racing for one stale lock, six
  children racing for a stale lock and a stale marker, never two holding
  at once.
- Since H3, `cargo test --release -p io` also runs the journal table,
  `tests/journal.rs`, and the boot table, `tests/boot.rs` (SHELL 5.3: 18
  and 11 rows in `tests/common/jrows.rs`, each a machine of `FaultDisk`
  processes, its lives sharing what was flushed, in `tests/common/jr.rs`,
  with a failed flush, a short write, a disk with so much room and a power
  cut across lives that stops every process of the machine and may keep a
  torn prefix or leave a zeroed hole of what was not flushed); the
  power-cut sweep, `power_cut_at_every_call`, a heavy row of the journal
  table that cuts the power before and after each disk call of one
  scenario (about 680 runs, about 13 s on the cloud box,
  `IO_SWEEP_SHOW=1` prints its counts); the bite with each `journal.*` id,
  the sweep only for the ids that name it; `tests/restore.rs`,
  an `Inside` Node over the journal thread whose reopen's restore the
  journal reader answers; and `tests/crash.rs`, a child process writing the
  journal on the real disk, killed by `SIGKILL` at a drawn mark, then
  booted, 20 seeds. `tests/flush_time.rs` is the timed reading of a small
  flush beside a segment being made, ignored in the suite: run it alone
  under the box's timing lock with `-- --ignored --nocapture`; its numbers
  are provisional (V5-41).
- Since H5, `cargo test --release -p io` also runs the links table,
  `tests/links.rs` (SHELL 5.3; 2.7, "As built at H5": 25 rows in
  `tests/common/lrows.rs`): 10 rows that drive one link's reader with byte
  streams, cut at every place and at seeded places, and 15 on real
  loopback sockets, with a fake kernel side, a test thread that reads the
  queues and sends frames, whose peers are raw sockets, another server's
  link threads or, for the newer member link, a real Node; and the bite
  with each of `links.2` to `.7`, the socket rows only for the ids that
  name them. The socket rows take about 2 s a run.
- Since H6, `cargo test --release -p io` also runs `tests/server.rs`, one
  server's threads on loopback (writes and a call answered, a second life
  that boots and restores; a send whose wake is planted late counted a
  block; and `.7`'s bite, a long restore step on the kernel thread while a
  starter from another pid namespace is refused `dir-held`), and
  `tests/three.rs` (SHELL 5.2): three `bare` processes on loopback through
  20 rounds that each kill group 0's leader by `SIGKILL`, then each dir
  booted and checked, and the shell's one duty, held and planted
  (`IO_THREE_SEED` picks the seed; about a minute). `tests/flush_time.rs`
  also holds H6's reading of the look at the lock beside the lease thread,
  ignored in the suite. The thread hop's timed run is
  [perf/hop/run.sh](../../perf/hop/run.sh) (SHELL 2.8): run it alone under
  the box's timing lock; its numbers are provisional (V5-41).
- Since H7, `cargo test --release -p io` also runs `tests/tape.rs`, the
  tape writer's table (7 rows on `FaultDisk`), the tape checks of
  `tests/server.rs`'s two lives, R11's row (`input-recorder.5`'s bite in
  `tests/plants.rs`), and `tests/recorder.rs` (SHELL 2.9, "As built at
  H7"; about 10 s): a server of one's lives replayed through `sim`'s loop
  (`sim` is a test dependency only), pick 16's wait, the split-socket test
  (red with `input-recorder.2` off), and three `bare` processes with group
  0's leader faulted, every life replayed. Its tests run one at a time: a
  replay sets the rule switches for the whole process.
- Since H6's review (SHELL 2.2, "H6's review fixes are built"),
  `tests/server.rs` also holds the stand-in's wait, the paused ask inbox
  with real queues, a line call's wait behind inputs, a reopen's held
  restore, an idle wake given at once, and a read-back past a mebibyte
  (ignored until Node's pin bug is fixed, STATUS's open bugs);
  `tests/common/srows.rs` the quiet cluster, `link-pings.1`'s bite in
  `tests/plants.rs` (listed apart: its marker is the kernel's); the links
  table 31 rows (11 on bytes, 20 on sockets); `port.rs` a flush's wake.
- Since the hop's cuts (SHELL 2.8, "The hop's cuts, before H8"),
  `tests/server.rs` also holds the room's row
  (`one_room_goes_through_takes_and_a_read`: one room through a turn's
  takes, more takes and a read, its place and length the same, each
  answer from its first byte), and `room.rs` its unit test. The split's
  run is `HOP_SPLIT=1 HOP_RUNS=1 sh perf/hop/run.sh`, under the box's
  timing lock; its times are not the hop's reading.
- Since H8, `cargo test --release -p io` also runs `tests/line.rs`
  (SHELL 2.8, "As built at H8"): the settings, each malformed form refused
  `config`; and one real server driven as the addon drives it (an open,
  takes in place and copied, call 4 until both groups lead, a read, each
  refusal before an input, the wake called, a stop that frees the dir for
  a second life). The addon itself is [crates/node](../node/README.md).
- Since HT2 (SHELL 2.15, "HT2 is built"), the journal table holds a row
  with two threads' buffers queued behind a held flush
  (`two_threads_rows_take_chain_numbers_as_they_come`, `journal.1`'s
  second site in `tests/plants.rs`), and `tests/restore.rs` row 13's
  reader part (`a_resource_s_two_restores_read_the_journal_once`) and its
  part with Node: two threads of a resource, each a Node under `group`
  over one journal, closed and opened again, their restores read in one
  pass and each tape replayed `same` through `sim`'s map
  (`two_threads_restore_by_own_numbers_and_replay_through_the_map`).
- `tests/shared.rs` holds shared threads (spec/SHARED.md, R1 to R9): every
  row of `tests/groups.rs` on 2 and on 4 shared threads with two more
  resources beside `orders`, opens, closes and reopens whose groups cross
  on the threads, a large open beside a flood, tapes that replay, three
  `bare` processes of different T through leader kills, and `bare`'s
  switches and meter.
- Since HT4 (SHELL 2.15, "HT4 is built"), `tests/groups.rs` runs item
  7's rows under `group` on real queues and sockets (`tests/common/grows.rs`:
  rows 3 to 7, 15 to 18 and 20; `IO_GROUP_ROW=<name>` runs one,
  `IO_GROUP_OFF=<id>` with that rule off), the five new `io` sites bite
  in `tests/plants.rs`, `tests/recorder.rs` runs under `group` (each
  thread's tape replayed on its own, the fault on a group's thread) with
  a row for `bare`'s listen, and `tests/three.rs` holds
  `FERO_BARE_THREADS`, its node records and its meter lines. Since HT4's
  second fix round `tests/opens.rs` holds two timed readings under
  `group`, ignored in the suite (`opens_answer_in_time`, 1,000 opens and
  a write on each group; `idle_cpu`, a server's time on a processor with
  nothing sent): run each alone under the box's timing lock with
  `-- --ignored --nocapture`; their numbers are provisional (V5-41).
- Since HT5 (SHELL 2.15, "HT5 is built"), `tests/groups.rs` also runs the
  line's calls and the lapse's two phases (`tests/common/calls.rs`, 15
  rows: 8 to 13, 19, the picks' three and the review's three, each red on
  its wrong build),
  which hold a thread between its line read and its inbox take by the
  test's gap; `tests/line.rs` drives the server under `group` and then
  under `one`; `tests/recorder.rs` holds a real process whose main thread
  panics inside a call (`FERO_BARE_FAULT_HUB`), every thread's tape
  written and each replaying the same; `tests/plants.rs` runs, for an id,
  the one table of the five heavy ones that names its row.
- Since HT6 (SHELL 2.15, "As built at HT6: the picks"), the example
  `trace` (`cargo run --release -p io --example trace -- --out <folder>
  <dir>...`, SHELL 2.9) reads a life of several kernel threads: each
  thread replayed once for its views, a life's threads at once on the
  box's processors, and the life's line view made from them. Its folder is a
  new one: it refuses to write beside an earlier run's files. It ends `ok
  trace: <s> servers, <l> lives, <t> threads, <g> gaps`. `tests/lines.rs`
  holds that line view to what the calling thread was given on a real
  server, every take's bytes and every read's, on one thread, a thread a
  group and two shared ones, a closed resource's answer in its place among
  them; then ends it early on a cut tape and refuses one that ends early
  for no reason; holds a shared thread's record to its tape; and reads a
  dir of several journal segments. `tests/tape.rs` holds the age a quiet
  thread's buffer is handed at (and that a steady run of such hands makes
  no new buffer), and `tests/recorder.rs` copies a quiet server's dir while
  it runs: each thread's tape there lacks only ticks.
- Since "The clean stop is built" (SHELL 2.15), `tests/common/grows.rs`,
  under `group` and on shared threads, holds a clean stop to it: every
  part of a frame is on its thread's tape though a thread is held through
  the stop, its inbox is full, or a frame waits at a `SUB`, and so it is
  when a link ends or one thread closes it; `tests/recorder.rs` holds that
  every write on a stopped server's tapes is in its journal, that no pause
  holds an ask in the last pass, and that a halt there waits for no thread
  that ended; and the journal table that a stop writes every row given.
- `node tools/crates-gate.mjs` must end `ok crates-gate`, and its
  `--selftest` must end ok (SHELL 5.4, gate 4).
- `cargo check -p io --target wasm32-unknown-unknown`, the build off Linux.
