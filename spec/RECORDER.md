# The recorder: every input kept, and any run played again

How it came to be: [the page before 2026-12-23](https://github.com/pemrouz/fero/blob/06104b4d/spec/RECORDER.md).

The recorder writes down everything a server's kernel is told, in order, before the kernel acts on it. With that record, any run can be played again and must do the same things: a failing seed of the test world, a real server's last hour, or one method call. This page is the design of the record, its replay, and the tools that read it. Code cites it by section, as "RECORDER 2.4".

What sits beside it has its own page:

- the bytes of a tape, a journal and a frame: [SHAPES.md](SHAPES.md) 6 and 10.4
- how a live server writes its tape and how it ends: [SHELL.md](SHELL.md) 2.9; its several kernel threads: SHELL 2.15
- the test world: [server/DESIGN.md](../server/DESIGN.md) 2.1 and 5; the clients' histories: [client/DESIGN.md](../client/DESIGN.md) 5.2
- finding one write among many: [DEBUGGER.md](DEBUGGER.md); the debugger users get: [debug/DESIGN.md](../debug/DESIGN.md)

**Words.**

- *The kernel*, on this page: everything behind `Node::step`. That is Node, its groups' rows and judges, its Raft copies and `flow`.
- *An input*: one thing the kernel is told in one step, such as a frame, a clock tick or a call from JavaScript.
- *The tape*: the record of the inputs of one kernel thread in one life. *An event* is one record on it. A *life* is one run of a server, from its start to its stop or crash.
- *The effects*: what a step hands back, such as frames to send and rows to write.
- *The digest*: a running hash of the effects, put on the tape beside the inputs.
- *A journal pointer*: the numbers of the journal rows that hold a batch, standing in for the batch's bytes.
- *A trace*: everything one run left: its tapes, its journals and what is needed to replay them.
- *The world*: the test world (`world/` over `crates/sim`), which runs whole clusters on seeded schedules.

## 1. Where it sits

| Piece | Where |
|---|---|
| The tape's bytes: writer, strict reader, running hash | `crates/wire/src/tape/` |
| Recording and the digest: `Tape` | `crates/kernel/src/tape.rs`, called first and last in `Node::step` (`node.rs`) |
| The tape's owner | the world (`crates/sim/src/full.rs`, `full_threads.rs`), or live each kernel thread and the tape writer (`crates/io/src/tape.rs`) |
| The bulk bytes tapes point to | the world's journal (`crates/sim/src/full_journal.rs`), or `io`'s |
| A trace read back and checked | `crates/sim/src/full_trace.rs`, `world/tape.ts` |
| Replay | `crates/sim/src/replay.rs` and `replay_hub.rs`; through WASM `crates/wasm/src/replay.rs`, `views.rs`; `world/replay.ts` |
| Replay of one method call | `world/calls.ts` |
| A real dir as a trace | `io::tape::Trace`, and `io`'s example `trace` |
| The clock lint, and the check that a seed runs the same twice | `tools/clock-lint.mjs`, `world/again.ts` |
| The viewer, the dashboard, the planted mistakes, the counted pins | `world/view.ts` over `trace.ts` and `follow.ts`, `dash.ts`, `plant.ts`, `pins.ts` |

Its walls:

1. `wire::tape` takes no dependency, and `kernel::tape` does no I/O, reads no clock and has no `unsafe`.
2. Recording changes nothing. A step with a tape and a step with `Tape::off()` give the same effects (`crates/kernel/tests/tape.rs`).
3. The recorder reads only the input and the step's effects, never the kernel's state.
4. Node never reads its own tape. The code that does read tape bytes in a live server reads a call's input or a hand-off between threads, which share the tape's forms.
5. No JavaScript is on the recorder's path in a live server.

## 2. How it works

### 2.1 Recording at the door

`Node::step(input, tape, out)` is the one way into the kernel, so it is the one place that records. In order:

1. **Check what a tape could not hold.** A few inputs would leave a tape no replay can read, or name rows that are not there. Each is the caller's fault and panics before anything is recorded: a frame that is not one frame by its length field, or on a link with bit 31 set; a local subscription that is not one `SUB` or `END`; a read-back whose entries or row numbers do not follow; a boot piece whose rows do not match its range; a log cut whose slots do not rise.
2. **Record the input** (`input-recorder.1`). It comes before the step, so an input that makes the kernel fault is on the tape.
3. **Run the step.**
4. **Swap a member frame's bytes for pointers** when the step wrote its batches to the journal (2.3).
5. **Fold the effects** into the digest, and put the digest on when it is due (2.4).

The tape is a parameter of the step and not a field of Node, so a panic that ruins Node leaves the tape whole in its owner's hands. The owner copies `Tape::buf` out and clears it when it likes. `Tape::stop()` puts a last digest on at a clean stop. `Tape::off()` records nothing; it is for tests and RT1 (5.4), never the product.

A frame is recorded whole, header and messages, never as the socket's pieces (`input-recorder.2`). When a thread takes only some messages of a frame, its input is those messages, and the tape holds each of them whole, under the frame's header, with their places (kind 25). The rule holds there too: the event is cut from one whole frame that read, by its messages, never where a socket's piece happened to end. One frame is one event on each tape that took any of it, two where a `SUB` made the rest of it wait ([SHELL](SHELL.md) 2.15). A frame that does not read has no messages to choose from, so it goes on whole (SHAPES 10.4, "A frame in part"). A shell that has already read a frame into its parts may hand Node those (`step_frame`, `step_part`), to save a second read; the tape is the same.

Every line call, meaning every call from JavaScript into the kernel, is an input and is recorded (`input-recorder.6`). Reads are too, though they change nothing: the world's `tape-calls` check, the replay of one call and the viewer all need them.

**What a line call gave goes on a real server's tape too** (kind 30), though it is no input of the kernel's: a take's items, a read's rows, what is said to a step, and the number of an open. They are what the app's code was told, so with them one call of a method runs again from any place in the window, with no replay of the kernel ([debug/DESIGN](../debug/DESIGN.md) 2.4). The replay of a life makes them again and holds the tape to them. Three limits keep them cheap:

- **What is on the disk already is left out**: the bytes of a log reader's batches, of notices, of rows read again and of writes to check.
- **They have a budget**: a 256th of the window at once, and as much again each second. So the fullest of them leaves the window four minutes. Past it a call's bytes are left out and the tape says so, and a run again of a call that got them says that it cannot.
- **The test world leaves them out**, since it replays every life it makes.

*(Measured on the cloud box, so provisional: a small call on a row puts 105 bytes more on the tapes beside its 280, and one on the root that reads 20 rows 520 beside 680. The main thread's time for a call stayed the same to 2 %, and the calls a second to the noise, 50,000 a second among them.)*

**A line call that does not read is refused before the step.** Node takes a call as given, so one bad call would spoil the whole tape. The caller therefore reads each call's input with the tape's own reader first, and refuses a bad one with an error that says what is wrong (`crates/io/src/line.rs`, `world/line.ts`). A refused call never reaches Node and is no input. The shell also refuses the drain, call 5, since its tape goes to a writer thread; no product code calls it.

### 2.2 What each input becomes

[SHAPES](SHAPES.md) 10.4 and 11.10 hold the kinds and their bytes. This table joins Node's inputs (`NodeIn`) to them.

| Input | Kind | What the tape keeps |
|---|---|---|
| `LinkUp`, `LinkDown` | 9, 10 | the peer's `HELLO` as it came |
| `Frame` | 1 | the frame whole, or its pointer form (2.3) |
| `Part`, `Taken` | 25 | of a frame taken in part, the messages this thread took and their places; a frame that does not read is kind 1's |
| `Sent` | 20 | bytes a link has sent, which free its queue |
| `Tick` | 3 | the steady clock and the wall clock |
| `Durable` | 4 | how far the journal is flushed |
| `Back` | 21, form 4 | entries read back from the journal, as pointers |
| `Boot` | 6 | a piece of a restore, as the range of its rows |
| `Save` | 29, form 1 | the group whose save takes one more step |
| `Load` | 29, form 2 | a run of a saved rows file, by the file's name and the run's place in it |
| `Log` | 21, forms 1 and 2 | where a log read starts, and each entry as a pointer |
| `Line` | 8, 11 to 16, 19, 22 | writes handed in, a take, a listen, a read, an open or close, a drain, a health read, a local subscription, a fresh point |
| `Hand` | 23 | what one kernel thread hands another, on the thread that takes it |
| `Called` | 24 | on the front thread: every line call, before any thread runs its part |

- **Writes handed in are kept whole**, not by pointer: no journal holds them before the step that judges them.
- **Clocks are inputs.** Nothing below the step reads a clock, so a replay needs none.
- **Row numbers.** With several kernel threads, the flush mark and the pointers of kinds 1 and 25 use the thread's own row numbers, counted from 1 in its life. Kinds 6 and 21 use the journal's chain numbers.
- Three kinds are no input: 17, the digest; 27, a seal held; and 30, what a line call gave (2.1). Kind 31, what stood at a file's start (2.13), is no event at all: it is the file's own, and a life's files joined leave it out. Kinds 2 and 7 have bytes, but nothing writes them yet. Kind 18 is retired: it is refused, and its number is not used again.

### 2.3 Bulk bytes by reference

A batch is already in the journal, in the order it arrived. The tape names its rows there and does not copy its bytes (`input-recorder.3`). There are two sites:

- **A log read's entry** (kind 21). The batch comes from the log, so its row exists. The tape takes the pointer at once.
- **A frame from another server that brings entries** (kinds 1 and 25). At the time of recording the journal does not hold them yet. So the frame goes on whole before the step, and after it that event is replaced, in place, by its pointer form. This is done only when the step wrote a row for every batch in the event: of a frame taken in part, it holds only the messages this thread took. So a pointer never names a row that was not written. A frame with a batch Raft already held stays whole (7.2 item 10).

Without this a follower's tape would grow with the size of the values, which RC1 watches (5.4).

*The world's journal* is one buffer a server that lives across crashes, in the bytes of SHAPES 6.6, one segment a life. After a crash that lost rows, the next life's segment begins at a lower number than the last row before it. A reader cuts each segment where the next begins.

Not built yet: `input-recorder.4`, which keeps every journal segment the tapes still kept point to. Nothing cuts the journal today. It comes with the trim ([HEAL](HEAL.md) 2.10).

### 2.4 The effects digest

A replay must know when it has gone wrong, and the inputs alone cannot say so. So the tape also holds a running FNV-1a 64 hash of every step's effects. The effects themselves are never stored: a replay makes them again. `Tape::seen` folds them in one fixed order:

1. the frames sent: their count, then each one's link and its 12-byte header, which holds the length and the checksum
2. the links closed, each with its code
3. the batches proposed: resource, group, length and the last 4 bytes, the checksum
4. the line call's answer, and whether the main thread is to be woken
5. the caller's buffer as far as a take or a read filled it
6. only when there are any: the read indexes asked; the rows handed to the journal, with whether a flush is needed; the read-backs asked; what is done with saved rows, sent and come; the restores asked; what a save's step handed out: the head's places, or each row's version and length, or how many entries each table has

The last group is folded only when it holds something, so that a new kind of effect leaves other steps' digests as they were. Keep to that when you add one.

A hand-off to another thread is **not** in the digest. A replay gives them in its sent view, and the viewer holds each one taken to the one sent (2.10). `NodeOut.items` and `cuts` are not in it either.

The digest goes on, as kind 17 with the count of inputs, after every `every` steps, and once more at a clean stop:

- **The world uses 1**, so a replay names the very input whose effects differ. A larger number saves a quarter to a third of the tape's bytes and no time that could be read. The runner's `--every <n|off>` sets it, and the seed line moves with it.
- **A live server uses 1,024** (`io::server::DIGEST_EVERY`). The hash is a running one, so the digest at a clean stop still covers the whole life.

The digest is no guard against a damaged file. It says the code did the same, not that the disk kept the bytes.

### 2.5 A fault

A kernel fault is a panic in the kernel's code, such as a committed batch whose checksum is wrong (`batch-checksum.1`). The faulting input is already on the tape, as its last event with no digest after it. The replay then faults at the same input with the same text. That is the tool for looking at it.

**Live**, the kernel thread catches the panic (`input-recorder.5`). It and every other kernel thread hand their tapes to the writer, and the process aborts once they are written. No wait on that road is longer than 10 s. A panic inside a line call is taken the same way. A panic on any other thread, such as a link's, aborts at once with no tape write. SHELL 2.9 says how.

**In the world's WASM build** a panic is a trap: the code stops where it stood and cannot be called again, but its memory can still be read. So each step keeps a small table there for the runner, `TRAP_THREADS` (16) rows a server, one a kernel thread. A row holds the tape's address, its length before the step under way, the end of the room kept for the record, and where the server's journal is. Three rules make it safe to read:

- Room for the whole record is kept and zeroed before the step, so the tape's buffer does not move during it. A record that outgrows its room fails the `world` monitor.
- When no step is under way the room is empty. Without that a runner would read an event twice, or lose the last digest.
- The runner reads the one more event only when there is room and its first byte is not 0.

A trap ends the whole seed, so the world cannot show the other servers living on after a fault. `crates/io/tests/recorder.rs` shows that on three real processes.

### 2.6 One trace format

A trace is the same thing from the world and from a real server:

| Part | The world | A real server |
|---|---|---|
| Each kernel thread's tape of each life | `s<k>/tape-<life>-<thread>` | `runs/<time>/tape-<thread>-<first event>` |
| The journal | `s<k>/journal-<life>-<first row>` | its segments |
| The ids of the tables the root held at each boot (`NodeOpts.ids`, [HEAL](HEAL.md) 2.3) | `s<k>/ids-<life>` | `data/<table>/0/start-<n>-<word>` |
| What Node was made with | `run.txt` | `runs/<time>/node-<thread>` (SHAPES 6.1) |
| The clients' history | `history.jsonl` | none |
| The seed's line, or its red text | `seed.txt` | none |

**A world's trace** is a folder `<config>-<seed>/`. The runner writes it for each seed under `--keep <dir>`, and for any red seed under `target/world/`. `run.txt` is one line: `config`, `seed`, `every`, `ring-cap`, `rule-off`, `rot` and `threads`, each a word and its value. `ring-cap` is the cap the run was given, else the configuration's own where that is not `flow`'s, else `none`. A replay needs the line and refuses a folder without it. If a new option changes how the world makes its Nodes, it goes in too, or kept traces stop replaying. A line with no `threads` reads as `one`.

**Several kernel threads.** A server has a front thread, 0, and threads that hold groups ([SHELL](SHELL.md) 2.15). Each has a tape a life, and each tape replays alone. A life replays the same when every one of its tapes does. The front's kind 24 records say in what order the line calls came. A thread's take made ahead (SHELL 2.15) is on its tape before the parts of the calls that came before its take, and the replay holds it for that take; one that no take took before the life ended is no part left over. The settings are the runner's `--threads one|group|shared2|shared3|shared4`; `group` is the default.

**The seed line's hash** covers the traces. It is FNV-1a 64 over the world's own trace hash, then each server's trace digest in server order. A server's digest covers its tapes, by life and then by thread, and then its journal. So two runs of a seed that give the same line had the same tapes. The clients' histories are not in it (7.2 item 9).

### 2.7 Replay of a tape, as a failing seed

A replay makes a fresh Node as the run made it, feeds it each input on the tape, and holds the bytes of its own tape to the recorded ones after each step: first the event, then the digest. A frame taken in part is stepped as the tape has it (`NodeIn::Taken`): Node walks the messages there, the same ones in the same order, and records the same bytes. It uses the same functions the world uses to make a Node, so the two cannot drift. A rule that was off in the run is off in the replay too, by its name in `run.txt`.

The answer is one line a server:

| Text | What it means |
|---|---|
| `same (<n> inputs, <l> lives)` | every tape replayed byte for byte |
| `life <l> thread <k>: differs at input <n> (event <e>, kind <k>): its record` | the input was written in another way: the tape's form moved |
| the same, ending `its effects` | the step did something else: the kernel's code moved, or something it reads is not on the tape |
| the same, ending `no digest after it on the tape, and the replay went on` | the run stopped at this input and the replay did not |
| `life <l> thread <k>: input <n> names chain <c>, which the journal does not hold` | the tape points at a row the trace lacks |
| `fault at life <l> thread <k> input <n> (event <e>, kind <k>): <text>` | the replay faulted, with the fault's own text |

Inputs count from 1 and events from 0. Thread 0 is not named. The first difference stops that server's replay.

The replay does not catch a fault itself. Before each step it writes where it is into four words its caller owns, and the caller reads them after the panic or the trap.

**In every seed.** The `replay` monitor replays every tape of every seed as it ends (5.1), so a leak of a clock, a map's order or an address into the kernel shows on the first seed that has it.

**By hand.** `node world/replay.ts [<folder>...]` replays kept traces and ends `ok replay`. With no folder it replays each one under `world/seeds/`. A folder's `want.txt` is the line it must give. Any kept trace may join them, and a change that moves its line says why in its commit.

**The kept fault seed**, `world/seeds/fault/base-2`, shows the whole road from a fault to its replay. The last byte of a batch, a byte of its checksum, is flipped on server 1's disk (the world's dial `Rot`), in the first batch a restore hands Node that no Node of that server has read. It must be a restore: a leader applies from the rows in its memory and would not meet the bad bytes there. The run must be red by `batch-checksum.1`. Then server 1's replay must fault at the boot piece that brought the batch, with the run's text, and the other servers must replay `same`.

- `node world/replay.ts --fault` makes the seed again and checks all that.
- When Node's inputs or effects move, the kept trace is out of date and the tool says so. Make it again with `node world/replay.ts --fault --keep world/seeds/fault`, and say in the commit why it moved.

**A real server's dir** replays through the same loop (`replay_made`; SHELL 2.9). It also holds the last digest of a clean stop, which the world's tapes never have. A life whose first tape files the window has removed cannot be replayed.

`world/test/replay.test.ts` and `crates/sim/src/replay.rs`'s own tests hold this section.

### 2.8 Replay of one method call

A method's handler is app code. The kernel's replay does not run it: it sees only what the handler handed down. This second replay runs a handler again, alone, and holds what it hands down to what the run handed down, byte for byte. It shows that a handler depends only on its argument, its `ctx` and the rows. A handler that keeps state between calls fails it.

It works on a world's trace of the `methods` configuration (`world/calls.ts`):

- The runner's last monitor there, `call-replay`, replays every call of every seed, nested calls and root calls too.
- `node world/replay.ts --calls <folder>...` does it for kept traces and ends `ok calls: <n> traces, <c> calls`. A trace of a run with a TypeScript rule off needs the same `RULE_OFF`.

**What it reads.** The replayed kernel gives a *line view* of each life: for each line call, its kind, its input's number, its answer, and the bytes a take or a read filled. A real server's tape has the same on it (2.1). The debugger's own code cuts each call out of those and runs it again ([debug/DESIGN](../debug/DESIGN.md) 2.4; [cut.ts](../debug/cut.ts), [play.ts](../debug/play.ts)), so what the big world holds to the run is what a person gets.

**How a call runs.** Each call gets a fresh table of handlers and the server's own code for it: a `Run` for a call on the root, with a client of its own for its own asks, set to the clock and the resend span the life's had; a `Step` for a call on a row. Each is told what its run was told, in the order its run was. A run's own asks go down in a stream of their own, whose id its note gives ([METHODS](METHODS.md) pick 13), so the asks of that stream are the call's. Two fields of one are not held, since they count what other calls did too: its number on the line and its resource check.

**What it says.** `server <s> life <l> call <ask> on link <link> (<method> on <path>): differs at input <n> (event <e>): <item>`. The item is the first thing that differs: a root call's end, a field of an own ask, the end, write `<k>` or reads of question `<n>`, or an item only one side has. A difference ends that call's replay and no other's.

Not built yet: `connect` and `changes` inside a handler, refused in the run and in the replay.

`world/test/calls.test.ts` holds this section.

### 2.9 TEST-02: the lint and the check

A seed is worth something only if it runs the same every time. Two nets hold that.

**The lint**, `tools/clock-lint.mjs`: under `client/src/` and `server/`, but for `server/test/`, only `client/src/world.ts` may read a clock, a random source or a timer. The lint fails on the names, on the modules that give them, and on ways round them: `eval`, code made from text, an escape inside a name, an import of a file it does not read. Two files have leave for something more: `client/src/node.ts` may name `net` and `child_process`, and `server/line.ts` may name the addon's own file. The lists are at the tool's head. It cannot see a name built at run time, a function's constructor handed on, or another program.

**The check**, `node world/run.ts --again` (`world/again.ts`), sees what the lint cannot. It runs the seeds in two ways, and every line and every tape and journal must be the same byte for byte (`same-bytes`):

- **Two processes.** Catches a real clock, real randomness and anything the process brings.
- **One process, seeds in the order A, B, A.** Catches state that a reset does not clear, such as a counter in a module. Two processes alike cannot: both count the same way.

When two runs differ, the seed is run once more with its trace kept, and the first difference is named by server, life and event, or by the journal's byte.

The world's time and the ids made from its seeded bytes (sessions, streams) go into asks, and so onto the tapes. That is what makes the check bite. Not built yet: `fero.now()` and `fero.id()` in app code, which would put both into rows as well.

### 2.10 The viewer

`world/view.ts` follows one write through a trace, hop by hop, from the client's call to a second client's callback (TEST-08). **It finds every hop by an identity, never by time.** Two things at the same tick are not the same thing, and time is what it checks at the end. It lays no two servers' timelines over each other: that is `timeline-merge.1` and `.2`, slice 7's.

| Command | What it does |
|---|---|
| `node world/view.ts <trace> [--write <c>:<n> \| s<k>:<n>] [--html <file>]` | shows one write: client `c`'s, or server `k`'s own. With no name it takes the first client write told done |
| `node world/view.ts --check <trace>...` | checks every write answered `done`, and ends `ok view: <n> traces, <w> writes` |
| the same with `--real <folder>` | the same for a real run, from the folder `io`'s example `trace` writes; a client's write is named `<server>/<life>/<link>:<n>`, a server's own `s<k>:<n>` |

[world/README.md](../world/README.md) shows how to try it.

**What names a write.** Its resource, stream, slot and number in the slot. The resource is part of it: two resources can share the other three. A link is named within its server and life, and an answer is joined to its ask by server, life, link and ask number, since every link counts its asks from 0. An event's place is its server, life, thread and input.

**What it reads.** The tapes give what came in. The replay gives what went out: a *sent view* of each thread, with the frames sent, the batches proposed, the leader's own entries, each rise of the commit index, the batches applied and the hand-offs to other threads. The world's history gives the clients' ends.

**The hops**, listed by cause:

1. the client's call
2. the ask at a server, each copy of it, and each forward to the leader; or a server's own write
3. judged, and sealed into a batch
4. on the leader's disk
5. committed
6. applied, on each server
7. the answer, and the client told
8. a second client's `DELTA` or picture, and its callback
9. a deriver's take of the record, its own marked write and that write's answer

A hop a trace cannot hold is a line that says why. A real run has hop 2 to the `DELTA` leaving, since its clients keep no history. Writes made by handlers and by derivers are not followed as writes of their own; the debugger lists them ([DEBUGGER.md](DEBUGGER.md)).

A callback's line in the history names no resource. So a client that follows two resources can have callbacks the viewer cannot tell apart.

#### Time

Time is the last tick on that thread's tape. In the world all servers share one clock. On a real run their ticks do not run in step, so across tapes a hop is out of order only when its time is past the first tick after the later hop.

#### A picture holds a write by its place

A subscriber may get a write inside a picture (a subscription's full state) and not in a `DELTA`. A picture's rows do not name writes, so the viewer goes by its place:

- A picture is all its parts, first to last, on one `SUB`. It stands where its last part is. With no last part it holds nothing.
- It holds a write when its place names the write's slot at or past the write's position, and its `SUB` covers the write. A partition's `SUB` covers that partition only. A sub number used again is another `SUB`.
- Then each row the write named is held to what the log has at that place. A row removed since is rightly missing, and so is every row of a resource opened with `rows: false`.

#### What the check holds

First the whole trace:

- Every life replays the same.
- No `DELTA` or picture part goes out on a link with no `SUB` for it.
- Each hand-off taken was sent by a thread of that life, in order, and none sent was dropped.
- Each message of a frame that several threads took in part is on a thread's list, and each ask on exactly one. The parts of one frame are joined by its header (SHAPES 10.4), and a thread that took the frame whole (kind 1) took them all. A message on no list is on no tape, so the check knows its place and not what it was: when a thread's tape lost its end, it passes only if that thread can have taken it.

Then each write answered `done`:

- its latest copy arrived exactly once
- its ask is in exactly one committed batch, with the same bytes on every copy
- its records are there once, one after another, as many as its ask makes; a merge or a room write names no field or row twice
- it has exactly one answer, on the link its latest copy came by, with the version of its last record; a remove that found nothing is told the row's version as it stood
- the client's history has the same version
- every `DELTA` that carries it carries it at its position, and each picture as above
- its hops are in order of time, each no earlier than what caused it

Last, the client writes followed are as many as the history has. Servers' own writes are held to the runner's own count only in `world/test/view.test.ts`, which runs the world in its process.

A real run whose server was killed may have lost the seal with the end of its tape. Such a write passes by the rule of [DEBUGGER.md](DEBUGGER.md) 4, and is counted in the last line.

`world/test/view.test.ts`, `threads.test.ts` and `real.test.ts` hold this section. The first also asserts that it met each thing the check counts, so that a check that reads nothing cannot pass. It reads a few fixed seeds, `base` 1 to 3 among them, and one row on `derive` seed 1 holds hop 9; for more, run `--check` on kept traces.

### 2.11 The dashboard

`node world/dash.ts <file or folder>... [--html <file>]` reads seed lines a sweep has written and says how it went. It runs no seed. It exits 0 when all it read is green, 1 when something is red, and 2 when it cannot read what it was given.

For each configuration it prints what the configuration does, its chaos in words, how many seeds were green and red, the lowest, middle and highest of each count, and for each red seed the two commands that keep its trace and open it in the viewer.

- **Red wins.** A seed with a green and a red line is red. A run's own red line makes its configuration red though every seed is green. Any other `FAIL` line is shown at the top.
- **Nothing is dropped in silence.** Lines it does not know are counted, and so are repeats. Seeds missing inside a run's span are named.
- **The chaos words come from a copy** of the world's `FullConfig`, held equal to `crates/sim/src/full.rs` by `world/test/dash.test.ts`. The sentences on what a configuration does (`DOES`) are held by no test: change them by hand with the configuration.
- **The page** is one file with its style, script and data inside, every text escaped, no network. The same lines give the same bytes.

[world/README.md](../world/README.md) shows how to try it.

### 2.12 Live, on real threads

[SHELL.md](SHELL.md) 2.9 holds the live recorder: its files, dials, window, stop and fault. What this page needs from it:

- **Whole frames.** The link threads cut frames by length and hand each on whole, so a socket's pieces never reach a tape. A test splits frames on a real socket and holds each to one event.
- **One order.** Every input reaches Node on its kernel thread, `flow`'s and the line calls' too, so a tape's order is the order the thread stepped.
- **A seal held.** When the loop holds a step's seal, it says so on the tape first (kind 27), so a replay seals where the life did.
- **Several threads.** The front records each line call before any thread runs its part (kind 24). What passes between threads is an input of the one that takes it (kind 23). A frame for two threads is one part on each, with the messages that thread took (kind 25).
- **A fault on one thread stops them all**, and every thread's tape is written first.

`crates/io/tests/recorder.rs` replays the lives of real processes, one of them made to fault.

### 2.13 A life longer than the window

Built in part. A replay begins at its life's start, and the window drops the oldest files first. So a server's recording stops being replayable once it has run past its window: 1 GiB held about a day of an idle server, and 3 to 20 minutes of one at 7,000 calls a second *(measured on the cloud box; [SKETCHES](SKETCHES.md) 3)*. Four steps, each of use alone:

1. **Closed files are compressed**, off the kernel threads, and the window counts what they take then. Fast zstd made them 3 times smaller on an idle server and 6 on a busy one.
2. **What the main thread was given goes on the front's tape.** *Built* (2.1). A call runs again from any place in the window. A deriver does not yet: it needs the notices, which 2.1 leaves out.
3. **Each file begins with what stood** (kind 31). *Built.* It holds who is on each link and, on the front's tape, the open resources and how often the main thread had crossed the line. So a file reads alone: a call is found from the file it came up in, not from the life's start. The tape writer makes it from the events it writes, off every kernel thread.
4. **A restart point**: now and then a kernel thread writes its Node out whole, all but the rows, which the log and the newest snapshot give ([HEAL](HEAL.md) 2.10), and a replay may begin there. Then OPS-11(d) holds for a life of any length. It waits for the healing stage's snapshots; the first three do not.

Steps 1 to 3 are enough for a user's bug, which lies in their own code. Step 4 is for a bug in fero. Each new kind and field goes to SHAPES 10.4 first.

## 3. Bytes

SHAPES holds every byte: a tape file 6.2, a journal row and a segment 6.3 and 6.6, a frame 7.1, the line calls' inputs 10.1 and 10.2, the tape's kinds 10.4 and 11.10. A change to a tape's form changes SHAPES first, then `wire::tape` and its golden files.

`crates/wire/src/tape/` cites these choices by name:

| Name | The choice |
|---|---|
| TE1 | Writes handed in are kept whole (2.2). |
| TE2 | An open or close, a drain, a health read, a local subscription and bytes sent on a link each have a kind of their own. |
| TE3 | A Raft fact had kind 18, now retired (2.2). |
| TE4 | The digest has a kind, and is no input. |
| TE5 | A pointer names only rows the journal holds, so never a batch the step did not write (2.3). |
| TE6 | A tape is one kernel thread's in one life. Its header names the life and the member; under the world, the life's number and the world's number for the server. |
| TE7 | A tape has no checksum of its own. A torn last event at a file's end is cut on read, as a torn journal row is (`journal.5`). The window is a size in bytes, a dial of the shell and no config key. |
| TE8 | A read of rows is recorded as its form and that form's input. |
| TE9 | A log read is an input, since its entries come from outside Node (kind 21). |

## 4. Rules

### 4.1 Ids held here

| Id | Where | Switched off | Held by |
|---|---|---|---|
| `input-recorder.1` | kernel `node.rs`, `step` | recorded after the step, so not at all if it panics | `crates/kernel/tests/tape.rs`; `world/replay.ts --fault --plant` |
| `input-recorder.2` | kernel `tape.rs`, a frame and a part | a frame as two events; a part with no list | the same file, `threads.rs`, `io`'s `recorder.rs`, `tape-read` |
| `input-recorder.3` | kernel `tape.rs`, a log read's entry; `node.rs`, a member frame | the bytes whole | the same file, `threads.rs`, `raft_door.rs` |
| `input-recorder.5` | `io`: `kthread/halt.rs`, the faulting thread and each other one; `hub.rs`, the wait for them all | the process stops with no tape write | `crates/io/tests/plants.rs` |
| `input-recorder.6` | kernel `node.rs`, a line call and the front's record; `io` `hub.rs` | the call is not recorded | `tape.rs`, `threads.rs`, `io`'s `plants.rs`, `tape-calls` |

No seed catches `input-recorder.3` at the member frame: a whole frame replays as well, it is only longer. The named tests and RC1 hold it.

`input-recorder.4` is slice 2's (2.3).

### 4.2 Ids leaned on, by owner

- [server/DESIGN.md](../server/DESIGN.md): `world.2`, `world.5`, `main-wake.1`, `methods.2`, `methods.10`, `writer-judging.10`, `stream-numbers.15`
- [crates/kernel/DESIGN.md](../crates/kernel/DESIGN.md): `batch-checksum.1`, `fold-all.3`, `writer-time.3`, and `row-store.3`, a read as of the last take, which is why a read replays
- [server/derive/DESIGN.md](../server/derive/DESIGN.md): `srchi-marks.9`, the mark the viewer follows
- [SHELL.md](SHELL.md): `journal.1`, one stream in order, which is why a pointer names arrival order; `journal.5`

## 5. Tests

### 5.1 Monitors over the world's seeds

At each seed's end, in this order:

| Monitor | What it holds |
|---|---|
| `tape-calls` | The line calls the runner made are the tape's call events, in order and byte for byte. With several threads they are the front's kind 24 records, on thread 0 alone, and each take that names a thread is held to that thread's gathers, but a last gather with no form 25 after it, a take made ahead that no take took. |
| `tape-read` | Each trace reads back whole (below). |
| `replay` | Every tape replays the same (2.7), and the inputs replayed are as many as the steps the Nodes took. |
| `call-replay` | On `methods`: every call replays the same, alone (2.8). |
| `same-bytes` | Under `--again`: the seed gives the same line and trace twice (2.9). Under `--plant`: a seed that stays green runs again and must give the same line. |

`tape-calls` runs first, on a loose walk of the tape. A call left off the tape also makes the digest's count wrong, and the strict read would name that and not the missing call.

**What `tape-read` holds** (`crates/sim/src/full_trace.rs`):

1. Each tape reads strictly to its last byte, with no torn end.
2. Its header names its life and its member.
3. It holds no kind 2 or 7, and under `one` none of 23 to 25.
4. The digest comes right after each input it is due at, and nowhere else.
5. The journal has one segment a life. Its rows are in order, its batches read strictly, and each names its row's group. A segment begins at most one past the last row before it.
6. Flush marks never fall, and each new one names a row that exists; the last given again says a fresh read's look was made (DISK 2.5). A restore's pieces run with no gap to the one marked last. Every pointer names entry rows of its own group, in the journal as that life saw it. Each frame in pointer form is put back whole, and reads.

With `--every off` a tape records nothing, so none of the four monitors that read one runs, and the runner says so. `--again` does not go with `--every off`, nor with `--plant`.

On the error stream the runner prints three lines a configuration, each number a mean over its seeds: `tape <config>: ...`, the line calls made and the tape's call events, its events and bytes, the journal's rows and bytes, and the pointers; `replay <config>: ...`, the replay's cost; and on `methods`, `call-replay methods: ...`, that replay's cost.

### 5.2 Event tables

`crates/kernel/tests/tape.rs` steps one input of each kind and holds the tape to `wire`'s golden file for it. It also holds the digest's order against a hash of its own, wall 2, each panic that comes before the record, and the fault table: rows that make the kernel panic, whose last event must be the input that did it.

`crates/wire/golden/` holds a file a kind, and `bad-tape-*` files the reader must refuse.

### 5.3 Planted mistakes

A check is worth something only if it goes red on the mistake it is there for. Each plant counts only on a seed that is green without it. A check may get stricter after it has run, never looser.

| Plant | The mistake | Caught by |
|---|---|---|
| RP1 to RP4 | `input-recorder.1`, `.2`, `.3` and `.6` switched off | the tests of 4.1; in the world `tape-read` for `.2`, `tape-calls` for `.6`, the fault seed's replay for `.1` |
| RP5 | `input-recorder.5` off; in the world, a runner that drops the step under way's record after a trap | `io`'s `plants.rs`; `the trace replays with no fault` |
| RP6 | a clock read in the lint's fixture | the lint's `--selftest` |
| RP7 | a clock read the lint cannot see | `same-bytes`, by two processes and by A, B, A |
| RP8 | a counter in a module | `same-bytes`, by A, B, A alone |
| RP9 | two neighbouring inputs swapped on a tape, on 100 tapes | the replay: at least 10 must differ by `its effects` with no fault |
| RP10 | the viewer joins an answer by its ask number alone | the viewer's check, `its answer` |
| RP11 | a method that counts its calls | `call-replay`, `its write 1` |
| J11 | `world.2` switched off | `same-bytes` (`world/test/main.test.ts`) |

`node world/plant.ts RP5|RP7|RP8|RP9|RP10|RP11` runs one, on a copy of the tree where it needs one, and ends `ok plant <RP>: ...`. `RULE_OFF=input-recorder.1:rust node world/replay.ts --fault --plant` runs RP1's half in the world. J11's twin for `world.5`, J12, waits for that rule's code (2.8).

### 5.4 Pins

#### The counted pins, RC1 to RC3

These count bytes and events, not time, so any machine judges them. `node world/pins.ts` runs the `still` configuration: three servers, one client, `orders` alone, no chaos, 10,000 whole-row sets over 100 rows. It runs seeds 1 to 3 at 100 bytes and at 10 KB a value, and with no listener, a listener from the start, and one that comes late. `still` is in no default list: it runs only by name.

RC1's bars hold that the tape does not grow with the values:

| Bar | Met when |
|---|---|
| B1 | The mean size of an event that holds batches by reference moves by less than 1 byte between the two sizes. |
| B2 | The tape's bytes outside ask frames, for each input, move by less than 1 byte between the two sizes, on each server. |
| B3 | The ask frames on the tapes and the journal together are at most 2 times the journal, over the three servers at each size (V5-61). |
| B4 | There are as many digests as inputs. |

#### How a run is counted

An ask frame is a frame that holds an `ASK`; its bytes are the value's own and must be there once. B3 is judged over the three servers together, because one server's tape holds each ask whole while all three journals hold it. The ratio of the whole tape to the journal is recorded and not judged: at 100 bytes a value the tape's fixed part is larger than the value.

**RC2** counts reads. If a bar met with no listener is lost with one, the cost of recording reads goes to the owner ([NOTES](NOTES.md) 52). **RC3** needs no run of its own: on every seed, the line calls made are as many as the tape's call events (`tape-calls`).

A missed bar is a reading, not a failure of the tool.

#### What they read

Under `group`:

- B1, B3 and B4 are met on every run. B1 reads 109 bytes at both sizes. B3 reads at most 1.40 at 100 bytes and 1.66 at 10 KB with no listener.
- B2 is met on every run with no listener. It is missed once in all: seed 1, server 0, with an early listener, 59.4 bytes against 61.2. By RC2's rule that goes to the owner; 7.2 item 10 says why it reads as frames left whole and not as the cost of reads.
- A set of 100 bytes costs 196 events and 6.3 KB of tape over the three servers. Most of it is ticks, digests and small frames, not the value.
- A listener's first picture costs one read for each 64 KiB, 17 for 1 MB.

Under `one`, B2 is missed on every seed, by 0.2 to 2.6 bytes, for the same cause.

#### The timed pins, RT1 and RT2

Both are in SHELL 5.5, with their readings, and neither has a bar of its own.

- **RT1**: PERF-08 with the recorder on and off, in turn. The recorder's cost is judged inside PERF-08 itself, which runs with the recorder on (V5-63).
- **RT2**: 24 hours of writes, for the recorder's share of a core and its bytes a day, beside OPS-11(d)'s 3 % of a core.

### 5.5 Gates

`node tools/gates.mjs` holds the commands, and `--list` prints them. What the table cannot say:

- Every seed of the world gates runs 5.1's monitors, so a kernel that no longer replays turns them red, and not only a line that moved.
- The kept fault seed is replayed, and made again, by `world/test/replay.test.ts`. If a change moves Node's inputs or effects, make the seed again (2.7) in the same commit.
- **No gate runs `world/plant.ts` or `world/pins.ts`.** Run a check's plant (5.3) when you change the check. Run the pins when you change what a tape holds, and mend the table in 5.4.
- A new input, or a new field of one, needs its kind in SHAPES, its golden file, a row in `crates/kernel/tests/tape.rs`, and its place in the strict read (5.1).

## 6. Order of work

What this page designs is built, but for:

- **RT2**, the 24-hour run, and an RT1 whose disk held steady (SHELL 5.5). They set the digest's spacing and the window live (7.2 item 3).
- **`input-recorder.4`** with the journal's trim, and slice 2's new tape kinds ([HEAL](HEAL.md) 2.10 and 3.6).
- **A call replayed from a real server's tape** (2.8; [SURFACE](SURFACE.md) 2.14).
- **A life longer than the window** (2.13), before the first release.

## 7. Risks, open points and owner points

### 7.1 Risks

- **1. The recorder's cost in the world.** Every input is recorded, digested, read back and replayed in every seed. The replay's line on the error stream shows its share. If seeds get too slow, `--every` is not the way out: it saves bytes, not time.
- **3. The digest on the kernel thread.** Each step's effects are hashed on the thread that judges writes. RT1 times it. The dial is what a step folds (2.4), not `every`, which only sets how often the hash is written down.
- **4. Reads on the tape.** They grow with the size of what is read, not with the writes. A pass over 1 GB of rows is about 16,000 reads.
- **6. A tape cut too far, or not at all.** A tape has no checksum (TE7). A length byte gone wrong near the end can make whole events after it read as one torn event, and they are cut. A machine that stops can also leave zeros at a file's end. A zero kind is refused and not cut, so such a tail must be cut by hand before a replay.

### 7.2 Open points (the builder's)

- **3. The digest's spacing and the window, live.** They stand at 1,024 inputs and 1 GiB, both guesses. Closes with RT1 and RT2.
- **9. The clients' histories are not in the seed line's hash.** The trace has them, and the client's monitors read them, but `same-bytes` does not compare them. Folding them in moves every line. Closes when the lines move for another cause.
- **10. B2 on real followers.** A frame that brings a batch Raft already held stays whole on the tape, so a follower's tape still grows a little with the values. The one B2 lost with a listener (5.4) is this too: over that seed's three servers the frames without an `ASK` grow by 548 KB from the small values to the big ones with the listener, and by 101 KB without it. It has not been put to the owner. A pointer form that also names the rows that already hold such a batch would end that. It is a new form of kind 1, so SHAPES comes first, and the owner if it changes the text of SHELL 3.3. Closes with that form, or with a line that says the growth is accepted.

### 7.3 Owner points (V5-40)

None open.
