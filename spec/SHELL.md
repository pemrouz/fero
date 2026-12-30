# The shell: the kernel in a real process

How it came to be: [the page before 2026-12-23](https://github.com/pemrouz/fero/blob/06104b4d/spec/SHELL.md).

This page is the design of everything around the kernel that touches the world: a server's files, sockets, clocks and threads (`crates/io`), the addon that joins them to Node.js (`crates/node`), the first example, the packed install, and the pins that time it all. Code cites it by section, as "SHELL 2.6". Its words are explained at the head of section 1.

What sits beside it has its own page:

- the kernel's judge, rows and apply: [crates/kernel/DESIGN.md](../crates/kernel/DESIGN.md); Node above the groups, and the main thread: [server/DESIGN.md](../server/DESIGN.md); the client and `flow`: [client/DESIGN.md](../client/DESIGN.md)
- the bytes: [SHAPES.md](SHAPES.md); the tape and its replay: [RECORDER.md](RECORDER.md); the row store: [ROWSTORE.md](ROWSTORE.md)
- the readings that chose the shape of the kernel threads: [perf/threads](../perf/threads/RESULTS.md)
- machines that come and go: [HEAL.md](HEAL.md); the full API: [SURFACE.md](SURFACE.md)

## 1. Where it sits

The shell is everything around the kernel that touches the world: files, sockets, clocks, threads and Node.js. The kernel stays pure, so the same kernel code runs in the simulator and in a real process.

Words this page uses. A **life** is one run of one server process. **Node** is the kernel's top object, which takes one input a step and hands out effects; **Node.js** is the JavaScript runtime, and its thread is **the main thread**. A **dir** is a server's folder on disk.

### 1.1 Crates

| Crate | `unsafe` | Depends on | What it holds |
|---|---|---|---|
| `io` (`std`, Linux only) | none of its own: `#![forbid(unsafe_code)]` | `kernel`, `wire`, `rule`; `mio` and `nix` (V5-58); `rustls` only under the feature `tls-timing` | the shell: the dir, the journal and boot, the links, the threads and queues, the clock, the tape writer, a server's start and stop |
| `node` (`std`) | Node-API's alone, all in `src/napi.rs`, each with its reason, counted by its test (V5-58) | `io` | the addon: start, line call, take room, stop, and the wake (2.8) |

Below them the `no_std` crates have no `unsafe`. Edges go one way: `node → io → kernel → {wire, rule, flow, raft}`. `io` names `sim`, the test world, only in its tests, to replay a real dir's tapes.

`io` also builds two programs that never ship: `bare`, a server with a stand-in main thread and no JavaScript, and `load`, a Rust client, so no native pin is limited by the TypeScript one.

#### Linux only

Elsewhere `io` is only its start check, `io::start::check()`, which refuses `no-server-here` (126). Everything else in `io` sits behind `cfg(target_os = "linux")`. On Windows, use WSL2.

#### Outside crates

[crates.json](crates.json) lists each outside crate `io` or `node` reaches, with its exact version, its licence and why. `tools/crates-gate.mjs` holds the list to what is reached, both ways. Allowed licences are MIT, Apache-2.0 (with or without the LLVM exception), ISC and the two BSD ones. No other crate of the workspace may reach an outside crate. A crate of the feature `tls-timing` must not be reached without it.

`nix` is there for `fallocate` alone. It goes through `libc`, as `mio` does; `rustix` would bring a second outside layer of `unsafe` over the system.

#### Refusals

A refusal is `io::Refused`: a name of SHAPES 11.7, its code, and a plain sentence. A process that stops on one writes `name (code): sentence` on its error stream and exits with status 1, whatever the name (V5-61); a status taken from the code would read as a signal to a shell from 129 up. A start that fails on the system itself (a dir that is not there, a port taken) is `config` (120) with the system's words. A bad option of `bare` or `load` (status 2) and a kernel fault (an abort, 2.9) are no named stops.

#### `io`'s wall

`crates/io/tests/rules.rs` reads the source. No file names `unsafe`, and only `clock.rs` names a clock or a random source (the boot id's path is the one exception). No file waits inside a channel's own receive or makes a queue of capacity 0. A kernel-thread file (`src/kthread.rs`, `src/kthread/`) names no lock, sleep, wait, blocking send or channel type. Every module and program is Linux only, the dependencies are exactly the listed ones, and code may not hide from the scan (`#[path]`, `include!`).

### 1.2 The kernel's wall

`crates/kernel/tests/rules.rs` holds the kernel's side. It depends on `wire`, `rule`, `flow` and `raft` alone, and only the files of `src/consensus/` may name `raft`. Its own code has no clock, random source, `static`, address, `Arc`, atomic or lock (CP7).

Raft's random source is `raft::seeded`, splitmix64 from a seed. `raft::seeded::config` gives a Raft `Config` that already holds it, so no kernel file names it. The port's hook stays `&self`, as in Go, though its state is then an atomic: the byte-for-byte tests against Go rest on it. Node makes each copy's seed from `NodeOpts.seed` (16 bytes the shell reads once a life, 2.10), the resource and the group. The seed is an input, so a replay draws the same election timeouts.

### 1.3 Processes and files

A server is one process with one dir and one port.

```
<dir>/
  lock                               the lock record (2.4)
  takeover                           the takeover marker (2.4)
  project                            the project (2.4)
  <either>.<epoch>.<pid>.<n>         its side file, hard-linked onto it, then removed
  e<epoch>/                          this life's folder
    boot-<epoch>                     the boot record
    journal-<epoch>-<chain>          journal segments, by their first row's chain number
    spare-<epoch>-<n>                the next segment, made ahead and not yet named
    node-<epoch>-<thread>            what a kernel thread's Node was made with (2.9)
    hosts-<epoch>-<n>                the hosts' disk ids (HEAL 2.1)
    tape-<epoch>-<thread>-<event>    a kernel thread's tape files, by their first event's number (2.9)
    condemned-<epoch>                an empty file, written when a write or a flush failed (2.3)
  retired-<epoch>/                   an earlier life's folder, renamed, then read only
```

Every name in a life's folder carries its epoch (`dir-lease.14`). `lock`, `takeover` and `project` have fixed names, since a claim by hard link, and a read before the lock, work only on a name every contender knows.

Nothing cuts the journal yet, so retired folders stay. Boot lists the `retired-*` folders and reads them in epoch order. It must not walk a chain of boot records instead: a life can crash after it renamed the old folder and before its own boot record is on disk, and the walk would lose the folders before it. A folder's end comes from the next folder's first chain number (2.5), as a segment's end comes from the next segment's name (`journal.4`).

## 2. How it works

### 2.1 Threads and queues

Each thread owns its things and hands work on by queues. There is no async runtime.

| Thread | Owns | Hands on |
|---|---|---|
| main | JavaScript, `data`, app code, the line's hub | line calls (2.8, 2.15) |
| front, kernel thread 0 | a Node with no group; the tape of every line call | as a kernel thread |
| kernel threads, T of them | a Node over its groups, with their Raft, `flow`, rows and tape buffer | rows to the journal; frames and closes to the link threads; tape buffers to the tape writer; restores and read-backs to the reader; hand-offs to other kernel threads; the wake |
| journal | the rows' chain numbers, writes and flushes | durable marks and stops to the kernel threads |
| segment maker | the spare segment and its rename | the next segment, named and on disk |
| journal reader | read handles on journal segments | rows for restores and read-backs |
| link threads (`threads`: 1, 2 or 4; 2) | their sockets, each link on one thread | whole frames read into parts, links up and down, bytes sent |
| lease | the touch of the lock | a lost lease, which stops the process |
| tape writer | the tape files | tape buffers back, emptied |

A link thread waits in a readiness loop with a waker, the main thread in Node.js's event loop, every other thread in a park.

The groups share T kernel threads, each group on one of them for the life, and a resource's two groups never on the same one (V5-71; 2.15). T is the processors the process may use, at least 2. Two settings stay for tests and readings: `group`, a kernel thread a group, and `one`, every group on thread 0 with no front.

#### Queues

A kernel thread never waits on a send, and nothing it is owed waits to reach it: with bounded queues both ways, two threads can each wait on the other.

- **Out of a kernel thread** every queue is bounded, and the thread only calls `try_send`: to the journal (1,024 buffers), to each link thread (1,024), to the reader (64) and to the tape writer (256). What does not fit goes to that queue's **outbox**, a list the thread keeps and always tries first, in order.
- **Into a kernel thread** the line queue has no bound, nor have the returns (the journal's marks and stops, the reader's answers, the links' `Sent`), whose number is bounded by what the thread sent. The **member inbox** and the **ask inbox** hold 1,024 items each. A link's up, its frames and its down ride the inbox of the link's kind, in that order; on the returns a frame could be stepped before its up.
- **A full inbox.** The link thread keeps the item, stops reading that socket, so TCP holds the sender back, and tries again within `retry_ms` (1 ms).

The thread's ends are the `Port` types of `port.rs`, which have only `try_send` and `try_recv`, so a blocking call does not compile there. `std`'s channel takes a lock to wake a receiver that waits inside it, and one on every call at capacity 0, which is why the wall bans both.

#### Back-pressure

When any outbox of a kernel thread passes its cap (`Loop::outbox`, 8 MiB), the thread stops reading its ask inbox until every outbox is at half its cap or under. Everything else goes on.

It never stops reading member frames for this, since a leader that hears no majority for an election timeout steps down. Raft's own windows bound them: `inflight_bytes` (8 MiB) to one follower, and `uncommitted` (16 MiB) on a leader, past which a proposal is dropped and the asker gets a dropped proposal's answer.

A link thread moves what it is handed into each link's own write buffer at once, so a slow socket never fills the queue. A client link past `flow`'s cap (`QUEUE_CAP`, 8 MiB) closes `backpressure` (`subscribe.31`). A member link past `member_cap` (64 MiB) is closed and dialled again.

#### The one wait

A kernel thread waits in one place, a park until its next tick, or, with every copy quiet, until the park's end of [HEAL.md](HEAL.md) 2.9. A sender counts its send on the thread's `Bell` and then unparks it. The thread parks only when it has taken every item counted, and a park after an unpark returns at once, so no wake is lost. A link thread unparks once, at its pass's end, so the first send of a pass may wait for that pass (at most 1 MiB read a link).

The pin "no lock, no wait" (5.5) wants 0 **blocks**. A block is an item counted while the thread parks whose wake comes 10 ms or more after its count. A pause of the ask inbox is no block: the thread goes on stepping.

#### The wake

Node asks for a wake of the main thread as an effect (`main-wake.1`). A kernel thread passes it on at most once in `wake_gap_ns` (200 µs) while it is busy, and at once when it goes idle. `wake.rs` joins the threads' wakes: the main thread gets one until it takes, however many threads wake, and a take's end looks again. Each side writes one atomic and then reads the other's, so these four accesses are `SeqCst`: with acquire and release both sides could miss, and no wake would come.

### 2.2 The kernel thread's loop

```
loop {
  1. a stop or another thread's halt: the last pass, then the end
  2. every outbox tried, and the ask inbox's pause judged
  3. the returns: marks and stops, the reader's answers, a restore's pieces, Sent; the line after each
  4. the line
  5. inputs, the member inbox and the ask inbox in turn (asks only while not paused), one taken
     ahead, the line after each; at most `inputs` (4,096) before 6
  6. one Tick, once `tick_ns` (5 ms) or, with every copy quiet, the park's end has passed, or at once while a picture's walk has more to do
  7. the wake, if Node gave one
  8. if the pass did nothing: a spin, then the park
}
```

Each input is one step of Node, and Node seals the open batches at its end, unless the loop holds the seal: with the next input in hand, it tells Node so first (tape kind 27), at most `hold` (16) steps in a row, and that step seals nothing; the next seals what both touched. So a seal never waits for an input that has not come, and each of the journal's 1,024 buffers (2.1) may carry `hold` + 1 inputs' writes.

#### The spin

With nothing to step, the loop spins `spin_ns` (50 µs; config `spin.us`) before it parks, and after a wake for `after_wake_ns` (500 µs), so the calls the wake brings find it awake. It does not spin after ticks alone, nor for asks held back by a pause. Under several kernel threads, a thread whose copies lead no group keeps no window and no spin before a park: its take is made ahead (2.15) and writes go to leaders, so only a read or a Raft message finds it parked.

#### With several kernel threads

The line queue then holds parts of line calls, hand-offs, gathers, routes and links handed over, and a look takes all of it. The thread also empties it after it takes an inbox item and before it steps it, since what the hub queued first (an open's route) must be stepped first. It steps one Tick before anything else, so Node has its clocks before the first link comes up. See 2.15.

#### How long a line call can wait

The loop looks at the line after each step, so a call waits for one step. A step's bounds:

- A client's or a member's frame is at most 4 MiB (`wire::frame::CAP`) and is one step, since the tape records whole frames.
- An apply is at most `committed_per_ready` (64 KiB) of committed entries, and at least one entry, whose batch is at most 1 MiB (`links.4`).
- A picture is walked in parts, at most `WALK_BYTES` (64 KiB) or `WALK_PLACES` (4,096) a step (V5-63). While a walk has more to do, the loop steps a Tick at once.
- A restore's piece is at most 64 KiB of rows on shared threads (1 MiB under the two other settings), or one row. A shared thread takes turns between pieces and other inputs (2.15).

#### Marks, restores and read-backs

A durable mark is stepped as `Durable` with the thread's own number of its last row the flush covers. **This is the shell's one duty**: an answer goes out only after the flush that covers its rows, so `Durable` is never stepped before it.

Boot starts no copy, so no copy votes while its resource is not open. In a life whose journal held rows at boot (`Dials::held`), every open asks a restore, which the reader answers with the journal's rows in pieces (tape kind 6). The cost is that opens read the journal from its start.

A restore goes to the reader only once every row the thread has handed out is durable. While one is not, the thread sends the journal an empty buffer that asks a flush, since the rows themselves may have asked none.

A read-back (Raft's entries below a copy's floor, 2.6) goes to the reader at once: its entries are at or under the applied index, so they are flushed. The answer is the top part of the range, at most 1 MiB of batches and at least one entry.

Not built yet: `flow`'s reads of the log for a local reader below its ring (tape kind 21's first forms, `Node::feeds`). Nothing in `io` serves them.

#### What the link thread has read already

The link thread reads each frame into its parts, and `Node::step_frame` (or `step_part`, for a frame shared between threads) takes them, so the kernel reads no frame and no ask again (`links.8`). Two reads stay on the usual path: the route reads each kept ask's fields once, and the tape reads each member's `APPEND` once more to name its rows (V5-61). `NAMED_READS` in the kernel's wall lists every such site with its reason. A frame stepped with no parts, as the world and the replay do, is read by Node itself.

With `ping_idle` on, Node pings every member link that is up, whether or not it holds a group, or two followers that share no leader would lose their link (`link-pings.1`). An outside ask in stream 0 is answered `forbidden` (21, 2.14).

#### A stop

| Cause | What happens |
|---|---|
| the journal's stop: `disk-full` (71), `dir-held` (122), `dir-condemned` (129) | the refusal's sentence, status 1 |
| a read-back of rows the table does not have: `journal-unreadable` (132) | the same; left unanswered it would hold its copy for ever |
| a thread it hands work to, or takes from, is gone | a sentence with no name, status 1 |
| a panic on a kernel thread | a kernel fault: every tape written, then an abort (2.9) |

The first kernel thread to halt halts them all. 2.15 has the order of a halt and of a clean stop, and 2.9 what each leaves on the tape.

### 2.3 The journal

One stream a process, whatever the number of groups and kernel threads (`journal.1`). [SHAPES 6](SHAPES.md) draws the rows and segments. A **row** is one record: an entry, a cut, or a hard state.

#### Chain numbers

The journal thread gives each row its chain number, one more than the row before, in the order the buffers reach its queue. A kernel thread numbers its own rows from 1 each life (thread 0 under `one` numbers by chain) and must hand them on without a hole; a gap is the caller's fault and a panic.

A cut row goes before the entries that replace what it cuts (`journal.7`), and the journal never moves rows.

#### Which rows need a flush

A row needs one when an answer waits on it: an entry, a cut, and a hard state whose term or vote changed. A hard state that moves only the commit needs none, since a lost commit is learned again from the leader (etcd's `MustSync`). Node marks a buffer "flush" when any of its rows needs one.

#### A round

1. Take the rows queued, up to `cap` (4 MiB) and at least one.
2. Write them at the segment's end with one positioned write. A short write goes on from where it stopped (`journal.6`).
3. If a row written since the last flush came in a buffer marked "flush", one `fdatasync`.
4. Look (`dir-lease.8`; [DISK](DISK.md) 2.5), for the groups with a row flushed that came in a marked buffer: once, that the segment being written still has its name, else no mark, and the stop `dir-held`; then at each such group's hold. A table whose hold is gone is lost, and every kernel thread is told before a mark. So a holder taken over never answers for rows a later one lacks.
5. Post the mark: the last row written before the flush began (`journal.2`).

A buffer also names the groups whose fresh reads wait for a look (DISK 2.5). The thread makes that look before its next write, with no flush, and tells the kernel thread its last mark again.

Rows that come during a flush go into the next round: that is group commit. A round with no marked buffer flushes nothing, and the next flush covers its rows. So one write in flight costs one flush, not two, and PERF-08's bar rests on that.

#### Segments

A segment is 64 MiB (`segment`), reserved at full size before it is named (`journal.18`) with `fallocate`: the blocks reserved and the size set, nothing written. Writing zeros instead makes every small flush beside it wait and writes every byte twice. A segment made beside a small flush adds about 50 µs to it (provisional).

The segment maker keeps one spare ahead: `spare-<epoch>-<n>`, with its header, reserved, flushed, and its folder flushed (`journal.11`). When a round leaves less than `margin` (5 MiB) in the segment, the journal thread asks for the next one, named by the next chain number, and then makes its own flush. The maker fills in the spare's head, flushes it, renames it `journal-<epoch>-<chain>`, flushes the folder and makes the next spare, beside the journal's own flush; if it is late the journal thread waits. It keeps the reserve too, for when no spare can be made (`journal.13`, `.14`; HEAL 2.11).

Before its first write into a new segment the journal thread flushes what is left in the old one. A row never crosses two segments: a round starts only with a margin left, and a margin holds the round's cap and the largest row (an entry with a batch of 1 MiB). `Dials::check` refuses dials that break this. A clean stop removes the spare and the reserve.

#### When the disk fails

- **Full,** or a quota used up. It shows only when a spare is made or named, so it tears no row; the journal opens the reserve; with neither, the process stops `disk-full` (71). Data writes are refused `disk-full` first, while space is short (`journal.15`; HEAL 2.11).
- **A failed write or flush** condemns the dir (`journal.12`), and so does a segment that cannot be made or named for another reason. The journal posts no mark and takes no more rows, writes `condemned-<epoch>` if it can, and the process stops `dir-condemned` (129). A flush is never tried again: Linux may drop the bytes and then report success. Boot refuses a dir with such a file in any retired folder, until slice 2's healing can bring its copies back as new ones.

#### The reader

Restores and read-backs go to a thread of their own, never to the journal thread, so a read holds up no flush. It reads only rows at or below the durable mark, by its own handles, and checks each batch's checksum.

- Restores asked together are read in one pass, each segment once. A group's restore waits up to 50 ms (`PAIR_NS`) for its resource's other group's, so an open reads the journal once and not twice. It holds up no other ask, so answers may come out of order (2.15).
- For each segment it has read whole and that is not the newest, it keeps each group's lowest and highest index, so a read-back opens only the segments that can hold its range, and the newest.

Group segments and their indexes (`journal.9`) are slice 2's (V5-62).

### 2.4 The dir and its lock

One process holds a dir at a time (`dir-lease.1` to `.19`). Every disk call, the reads of `/proc` and `/etc/machine-id` among them, goes through one trait, `io::disk::Disk`, so tests can make faults and power cuts on cue.

#### The lock record

The record is one line of text (SHAPES 6.1). It is written whole to a side file, flushed, and hard-linked onto `lock` (`.1`). The takeover marker has the same form. A line of any other form is never taken: the start refuses `dir-held` (122).

The touch time is the file's modified time, not a field, so a touch never writes the line. The holder sets it through the handle of the file it linked, so it can never touch another's record (`.8`).

#### Who is judged how

| The record's process | Judged by |
|---|---|
| another machine: neither its boot id nor its machine id is this one's | never taken over (`.3`) |
| this boot, this pid namespace | its pid: live while `/proc/<pid>/stat` has the same start time and it is no zombie, else stale at once (`.4`) |
| this machine, another pid namespace or an earlier boot | its lease alone (`.5`) |

Both ids are needed. The boot id changes at a reboot, and some systems have no machine id.

A holder judged by its lease is watched before it is called stale: for the rest of its lease (`.6`), and at least two touches and a poll, since a forward step of the wall clock makes a live holder's touch look old. The dials are `lease_ns` 10 s (at least 3 touches), `touch_ns` 1 s and `poll_ns` 0.5 s (at most a touch).

#### A takeover

1. Claim `takeover` as the lock is claimed (`.9`). The claimer holds its marker's file by `flock` from before the link until the marker is gone.
2. A marker there is judged at once: nothing touches it. One touched ahead of the clock is stale. A live one, or one whose file another process holds, refuses `dir-held`. A stale one is moved only by a process that has the hold on the very file it judged, while the name still names it: a rename and a look at what came (`.11`). Then claim again.
3. Under the marker look at `lock` again (`.10`). If it is not the record judged stale, or was touched since, start again, at most 8 times, then refuse `dir-held`.
4. Remove `lock`, link the own record, drop the marker.

Two things here must not be undone. **The hold**: Linux cannot remove a name only while it names one file, and a bare "rename, look, put back" leaves the name empty for a moment, in which a third process can claim it. **Only the marker's holder removes `lock`**: a release (`.12`) claims the marker too, and removes `lock` only if it still names its own file. A release that meets a live marker tries 8 times, a poll apart, and then leaves the lock for a later start.

#### The lease thread

It starts as soon as the lock is held and touches it each `touch_ns` (`.7`), so a long step cannot starve the lease. If `lock` is gone or holds another record, the process stops `dir-held` (`.8`). If the thread cannot start, the lock is let go.

#### The open, in order

1. Take the lock with a new epoch, one more than any name in the dir, the lock or the marker carries (`.13`), and start the lease thread (`.2`). If a folder of that epoch or later came since, start again.
2. Rename each `e<k>/` to `retired-<k>/` and flush the dir (`.15`).
3. Take the size of each file in the retired folders, once. Every read of them in this life stops there.
4. Read the member id (the disk incarnation, SHAPES 6.2 field 6): from the newest boot record that reads, else from the newest segment's header, else 16 random bytes, since then no row was ever written.
5. Make `e<epoch>/` and write `boot-<epoch>`: the project, the folder just renamed (0 for none), the bound (that folder's segment sizes laid end to end) and the member id. Flush it, its folder and the dir (`.16`).
6. Only then hand out the retired folders, read only, each segment of a named folder within its share of the bound in chain order (`.17`). A folder no boot record names is still bounded by the sizes of step 3.

A step that fails releases the lock, as does a later one of the start (2.5). One that fails at the links removes its empty segment.

The life's own files go through `Files`, which refuses any name that does not carry the epoch before it touches the disk (`.14`). A file rolls by a new file and an unlink, never by a cut in place (`.18`). Every file and folder `io` makes is its owner's alone (0600, 0700): they hold the rows and the server's secrets (2.9).

A dir of another project is refused `config`, naming both (`dir-lease.19`): by `project` before step 1, or by step 4's boot record in a dir with none, which step 5 writes. So is one whose boot record names another peer id, as at a new address (HEAL 2.4).

### 2.5 Boot

Boot is a server's start: from nothing to a kernel thread that steps. `server.rs` runs it in this order.

1. Take the dir: the lock, the old folder retired, this life's boot record (2.4).
2. Read the retired folders (`boot.rs`, below). A refusal ends the start here.
3. Start the journal thread at chain number C, the last good row's plus one. Before it writes a row it has this life's first segment, `journal-<epoch>-<C>`, named and on disk. That name ends the folder before it, even if this life writes no row.
4. Start the reader and the link threads, write `node-<epoch>-0` (2.9), and start the tape writer and the kernel thread. Further kernel threads are made at the first opens (2.15).

**Boot starts no copy.** It checks the journal, finds C, and lets the rows go. Each group's copy is restored from the journal when its resource is opened (2.2; 2.6, "A copy's start"). So the journal is read at boot and again at the opens, and both grow with the whole log, since nothing cuts it yet. Boot also keeps every row it reads in memory until it ends. Slice 2's local snapshots end this ([HEAL.md](HEAL.md) 2.10).

#### What boot refuses

Each stops the start with its name (V5-59). The first three are looked for in every retired folder before any row is read.

| Found | Refusal |
|---|---|
| a `condemned-*` file: a write or a flush failed in that life (`journal.12`) | `dir-condemned` (129) |
| a segment whose member id (the disk incarnation) is not this dir's: a file put here by hand | `dir-condemned` (129), naming the file |
| a segment or boot record whose header reads whole, but with another kind or version (`journal.17`) | `dir-version` (131), naming the file |
| a group whose log cannot be trusted (`journal.8`, `.16`) | `group-tainted` (130), naming the groups |

A torn boot record is not refused. It names nothing, and its folder is still bounded (2.4).

#### Where a folder and a segment end

No folder or segment says where its own rows end, since a segment is made at full size. The next name says it (`journal.4`).

- Folders are read in epoch order. One with no segment is passed over: its life crashed before it had one. A folder ends one before the first chain number of the next folder that has a segment. What lies past that is never read: torn bytes, or rows a paused holder wrote late.
- In a folder, a segment ends one before the next segment's first chain number. The trailing segments whose head does not read whole, or whose first row does not read with the chain number in the name, are passed over as empty when no whole row is in them or after them; with one, that first row is a bad row (below). The maker may name the next segment while the last round of the one before is still being flushed, so a power cut can leave a named empty segment after a torn one.
- The newest folder has no end named. Its last segment with a row is read to where its chain stops (`journal.3`).

Each row's chain number is one more than the row before. A row is whole only when its own checksum holds and, for an entry, its batch's checksum too, since a row's checksum does not cover the batch.

#### A torn end, or a bad row

In the newest folder, where the chain stops, boot looks on past the bytes that do not read: through the rest of that segment and through each later segment of the folder. It looks for a row that reads whole, with a chain number above the bad one's and no higher than rows of the least size (56 bytes) could reach there. It is a look only. No row it finds is ever used.

- **It finds none.** The end is torn, and is cut (`journal.5`). No flush covered it, so nobody was told of it. The file is not touched (`dir-lease.18`): this life's chain goes on from the last good row, so for every later boot those bytes lie past the folder's end.
- **It finds one.** The bad row is a row that cannot be read with rows after it (`journal.16`). It taints the group of every row found, and its own group when its head reads.

Do not cut in the second case. One stream writes the rows in chain order, and a flush covers every byte written before it. So if a flush covered a later row, it covered the bad row too, and the bytes were damaged since. The later rows may hold a vote no peer knows of, and a copy that dropped them could vote twice in one term. Boot cannot tell from the bytes whether a flush covered them.

The cost: a power cut that leaves a hole of zeros inside the unflushed tail, with whole rows after it, taints a copy that lost nothing it promised. It is safe and rare, and nothing mends it yet (7.2). Etcd's rule, that a bad record holding a sector of zeros is a tear, would narrow it. It is not taken, since it would also cut flushed rows on a disk that lost a write.

One hole, open (7.2): the look starts only from a segment whose first row reads. A newest folder where no segment has a readable first row is passed over with no look, even when whole rows follow the bad one.

In an older folder, a row that does not read before the folder's end was read by an earlier boot, so it is damage. It taints its own group when its head reads, and every group with a row read after it.

#### The group check

Boot runs each group's rows in chain order (`journal.8`). An entry's index is one more than the last kept. A cut from index f drops the entries from f on, and f is at most the last kept plus one. A group's first entry is index 1, since nothing cuts the start of a log yet. A group that breaks this is tainted.

Any taint stops the start, whichever group it is, until slice 2 can repair one group from a peer.

#### The flush before use

Boot flushes each segment it read, by `fdatasync` on its read-only handle, before it gives any result. Rows a crashed process left unflushed are still in the page cache and read like any other. If the machine then lost power, this life would have voted on rows that are gone.

#### Its tests

`crates/io/tests/common/jrows.rs` holds the tables, over `FaultDisk` (5.3). A power cut there loses what no flush covered, and may keep a torn part of it or leave a hole in it, since Linux promises nothing about unflushed bytes. `crash.rs` kills a real process with `SIGKILL`. The page cache survives that, so it shows a process's death and never a missing flush.

### 2.6 Raft inside Node

Each group's copy on a server is one `RawNode` of the `raft` crate, which Node drives inside the step that touches it. All that moves it (ticks, messages, marks, the seed) is an input, so a replay gives the same Raft. Only the files of `crates/kernel/src/consensus/` name the crate: `mod.rs` the drive, `log.rs` the storage, `verbs.rs` the messages, `ping.rs` the pings.

A server has a copy of every group of a resource it has open, and the voters are the servers of `hosts`. Not built yet: member changes and snapshots. A member-change entry is a panic, and the storage answers "not yet" to any ask for a snapshot. Slice 2 brings both (HEAL 2.4, 2.5, 2.10).

#### Settings

Election 10 Raft ticks, heartbeat 1, pre-vote and check-quorum on, safe read indexes, async storage writes on. An `APPEND` carries at most 1 MiB of entries, with at most 256 in flight to a follower. Proposal forwarding is off: a write Raft forwarded would be appended without the judge seeing it. A voter's Raft id is its peer id (2.7), never 0. A copy's random source comes from the life's seed, the resource and the group (1.2).

The dials are `kernel::Dials`:

| Dial | Value | What it sets |
|---|---|---|
| `tick_ms` | 50 (1 in the world) | a Raft tick's length |
| `committed_per_ready` | 64 KiB | the most committed bytes one `Ready` hands out, and so how long one step's apply is |
| `inflight_bytes` | 8 MiB | the most bytes in flight to one follower |
| `uncommitted` | 16 MiB | the most uncommitted bytes before Raft drops a proposal |
| `memory_cap` | 64 MiB | the most bytes of batches a copy keeps in memory above its floor |
| `ping_ms`, `ping_most_ms` | 100, 1,000 | "Pings", below |
| `transfer` | none | a test's transfer, below |

The shell sets the rest at each start: `held` as boot found the journal, `ping_idle` on (2.2), a session's span (`session_ms`) 10,000 ms, and a fresh point given up (`fresh_ms`) after two election timeouts.

A `Tick` gives each copy one Raft tick for each whole `tick_ms` of steady time, and at most 10 at once, so a long pause counts as one election timeout. A life's first `Tick` gives none. With several kernel threads the copies take their ticks in turns (2.15).

#### A step's end

`Node::settle` hands the copies the batches sealed and the read indexes asked, then drains each copy it touched, `Ready` by `Ready`, each word stepped into its group, which may seal again, until no copy has more to say. A group whose batch Raft dropped seals again only for asks judged since; the ends and ties the drop put back wait for its next commit, or a second, since each drop folds the uncommitted log again. Then Raft's messages leave as verbs ([SHAPES 7.4](SHAPES.md)) in this step's frame to each member, and the rows go out in `NodeOut.rows`. A message to a member with no link up is dropped: Raft sends again by its own timers.

A `Ready` is told in this order: the lead lost, the lead gained (with the log's tail past the applied index), the leader known, the messages in Raft's order, the commit index, the entries to apply, the read states. Read states come after the applies, so a fresh point already applied is reached at once. A read index's context is the first 8 bytes of the life's seed and the point's number, and an answer that names another life is dropped.

#### What waits for the disk

With async storage writes the leader sends its entries to the followers while its own flush runs, so a commit costs about one flush and one round trip (PERF-08's bar). The rules:

- **Node never calls `advance`**, which panics in this mode. It takes entries, the hard state and committed entries only from the two local messages, `MsgStorageAppend` and `MsgStorageApply`. The `Ready`'s own fields repeat them.
- **A storage append** gives its rows in order: a cut row first when its entries replace a tail (`journal.7`), one row an entry (Raft's own empty one too), then a hard-state row if it has one. The copy's log takes them in the same step. It asks a flush when `must_sync` says so.
- **Its answers wait**: the votes, the append answers and the answer to Raft itself. So do the votes a candidate asks for, which the port sends at once: asked before its new term is on disk, a crash could let it lead twice in it. They wait until the durable mark reaches the last row handed out that needs a flush. An append with no rows waits too, since the port wants every earlier append on disk first and the answers in order. Then Raft's own answer steps back in, and the rest go to their peers. So nothing leaves before the term, vote or entry it rests on is on disk (`raft-term-vote.1`, `raft-log.8`), and the leader counts its own copy only once its flush has landed (`raft-commit.4`).
- **A storage apply** runs in the step, and its answer steps back in at once: an apply need not be on disk.

A mark that falls, or that names a row not handed out, is a panic. The shell's one duty is to step `Durable` only after the flush (2.2).

A sealed batch is moved into Raft, not copied. It takes its place in the log in the same step, or Raft drops it (a transfer runs, or the uncommitted bytes are at their cap), and then the group hears `Dropped` with its tail and the transfer's target if there is one.

#### A batch is at most 1 MiB

A sealed batch is at most 2^20 bytes, its head and checksum counted (`links.4`; V5-59). Before the door judges an item it reckons the most bytes the item can add: the bytes it copies and at most 52 more a record. `Group::fit` (`kernel/src/batch.rs`) says what follows:

- **It fits what is left.** The item is judged.
- **It does not fit, and the open batch holds records.** The door takes nothing of it and says its place (`Effects::full`). Node seals the batch and proposes it at once (`seal_full`), then steps the item again into a new batch. So one step may seal several batches of a group.
- **It could never fit an empty batch.** It is refused `too-large` (11), a final refusal: a resend's is logged, with the row steps alone. A call's is never logged, nor is that of a write whose row steps alone could not fit, and each resend is refused again. The largest change a plain write can carry is 2^20 - 107 bytes.
- **The batch before has no place in the log yet.** Node's own copies never get here; only the simulator's runs beside the plain model do. An ask or a call is refused `retry`.

A hand-in larger than any batch is judged write by write. The door stops before the first write that does not fit what is left, Node seals, and hands in the rest with the same head and outcome (`writes_from`). So a run's writes may span batches, in order, and its end comes with the last. A hand-in to be taken whole is never split: past the cap it is refused `too-large`. Merges, rooms and a ttl count more bytes a write ([SURFACE.md](SURFACE.md) 5.9, 5.13).

#### A member's message

The link thread holds a member's frame to its caps and to `links.7` (2.7). `verbs.rs` then checks each Raft verb when the frame is stepped, before Raft hears of it. No term or index may be 2^62 or more (`links.7`), `from` must be the link's member and `to` this server, and each batch of an `APPEND` must read strictly: its length, checksum, head and every record. Any fault closes the link `bad-shape`. The batches must be checked here, since the frame's checksum leaves them out (SHAPES 7.1). Checked first at its apply, a bad batch would already be written, acked and counted toward a commit.

The check's mark (`wire::batch::Checked`) rides with the entry's bytes through Raft, which never reads it. The apply and `flow` open the batch by it (`Input::Opened`), so a follower runs the checksum once (`batch-checksum.1`). An entry with no mark, such as a restore's or a read-back's, is read strictly when it is applied from its bytes.

A verb for a group with no copy here is dropped, since a peer may open a resource first.

#### A copy's start

A copy starts when its resource is opened (call 8), in one of two ways.

- **On an empty log**, when the life began on an empty journal and wrote no row for the resource. Its group hears that no leader is known, at term 0, and commit 0.
- **From the journal**, in every other case. Node asks for the rows in `NodeOut.restores`, and the reader's pieces come back as inputs (tape kind 6; 2.2 and 2.3 have the shell's side). A hard state gives the term and vote, and the commit is the highest any row gave. A cut drops the entries from its index on. Each entry up to the commit known so far is applied as it comes, and only those above it are kept. At the last piece the `RawNode` is made: its hard state, applied at the last entry applied, its storage from just after it. The open is answered only after that.

Until a copy has started, a member's verb for it is dropped, so it gives no vote. A resource closed during its restore drops it, and the pieces still coming are passed over.

A reopen must go through the journal too. A copy that started empty after a close would forget its votes and the entries it acked, and two leaders could be made in one term. Copies kept running across a close were rejected: they would be voters, or a leader, with no main thread to run their calls.

#### The log in memory

Each copy's storage is Node's own type (`log.rs`), the port's memory storage in a cell the copy and Node share. It keeps the entries above a **floor**, and the term of the entry at the floor. The entries below it are on disk only. The judge reads the batches sealed and not yet applied through it ([kernel DESIGN 2.5](../crates/kernel/DESIGN.md)).

The floor is the lower of the copy's applied index and, on a leader, the lowest match index of the voters. A voter that is down keeps its last. When the bytes kept pass `memory_cap`, the floor rises past the slowest voter, but never past the applied index or a pinned voter's next index less one (below). Each tick looks again at the floors of the copies that something touched.

#### Read-backs

A voter whose next index less one is below the leader's floor needs entries the leader holds only on disk. The port would send a snapshot; the storage says "not yet", and the port waits. Meanwhile Node reads the entries back.

- **The ask.** At a tick, for each such voter that Raft counts recently active and that has no read in flight: the entries from its next index less one up to the floor (`NodeOut.backs`). Never from index 0, which no row holds.
- **The answer** (tape kind 21, form 4) is the top part of that range, whole entries ending at the floor, at most 1 MiB and one entry at least. They go in below the floor, which falls to the first of them; of that one only the term is kept, unless it is index 1. An answer that does not reach the floor, or adds nothing below it, changes nothing.
- **Asking again.** The next tick asks for what the voter still lacks below the floor: the rest of a range given in part, or more after its next index fell at a conflict.
- **The pin.** From the first ask the voter is pinned, which stops the floor from rising past its next index less one. The pin goes when its match reaches the floor it was first asked at, when the copy stops leading, or when Node has not seen the voter recently active for more than 10 Raft ticks.

The count of ticks is needed, and Raft's flag alone is not enough. Check-quorum clears `recent_active` for every follower once each election timeout, and the next answer sets it again. A pin that went at a cleared flag would let a live voter's catch-up start over for ever. So Node looks at the flag before each Raft tick while a pin stands. A voter that is down holds the floor for at most about two election timeouts, 1 s in the shell.

While a voter catches up, its whole gap can be in memory at once, past `memory_cap`.

#### A transfer

Only a test setting starts a transfer: `Dials.transfer` names a group, or all of them, and a server, and a copy that gains the group hands it there once the target votes (`FERO_BARE_LEAD`, `FERO_PINS_LEAD`). Not built yet: the hand-back and the hand-overs that start one in production (HEAL 2.6, 2.7).

While Raft's `lead_transferee` names a server, the leader refuses each write and each bare mark `moved`, naming it, and never drops or holds one (`raft-leader-transfer.2`, in `route.rs`). A method call is not refused there: its record goes into the open batch, Raft drops that batch while the transfer runs, and the call is answered `unknown` (`writer-judging.11`). A call is never sent again, so that is final for its caller (`stream-numbers.14`).

#### Writer time

A `PING` carries its sender's wall clock. Node keeps each member's last reading with its own steady time when it came, and carries it forward by its own steady clock (`writer-time.1`). A batch is stamped with the median of the leader's own wall clock and those readings, the lower of the two in the middle for an even count (`writer-time.2`), and never below the last time in the log (`writer-time.3`). `.1` and `.2` have no switch. They are in `kernel/src/time.rs`.

#### Pings

`link-pings.1`. A member link's first frame after `HELLO` is a `PING`, so the leader has a reading before the first write. After that:

- Where one Node does it all (`one`), a member gets a `PING` when nothing went to it for `ping_ms`, and at least one every `ping_most_ms` whatever else went. The second is needed: a follower answers each heartbeat, so by the first alone it would never ping its leader, and the leader would carry one old reading forward for ever.
- With several kernel threads the front alone pings, at a member link's up and every `ping_ms`, as no thread sees another's; a group's frame may go first.

The link threads close a member link silent for 10 times `ping_ms` (2.7).

#### What a batch costs

CP1's bar is one heap call a batch, the buffer Raft keeps ([kernel DESIGN 5.5](../crates/kernel/DESIGN.md)). It is missed, and not loosened (V5-63). An entry's data is a shared handle (`raft::Data`, an `Rc`), Node drains one kept `Ready` (`ready_into`, not Go's), and the drive's lists keep their room, so the port copies no batch's bytes. What is left is mostly the port's short lists: a leader makes at least fifteen heap calls a batch, a follower ten. The bytes are copied once on a leader (the row), twice on a follower (the frame and the row). The row's copy stays: a row crosses to the journal's thread, which an `Rc` cannot, and an `Arc` breaks CP7. `crates/kernel/tests/alloc.rs` lists the steady calls with their reasons (5.4).

`crates/kernel/tests/raft_door.rs` holds the raft-door table (5.3), `cap.rs` the 1 MiB cap, and `crates/io/tests/restore.rs` a restore read by the real reader.

### 2.7 Links

A server's links, to members and to clients, live on the link threads. `links.rs` holds the threads and the sockets, `link.rs` what one link's bytes mean (no socket and no clock, so a table can drive it), and `names.rs` who the members are. The bytes are [SHAPES 7](SHAPES.md).

#### Names, peer ids and who dials

- `hosts` is the member list, the same addresses in the same order on every server. Each entry is an IP address and a port; no name is looked up.
- A **member name** is `kernel::name_hash(project, address)` (SHAPES 6.1), over the address as `hosts` writes it. Every member works out every other's, so a `HELLO` (field 5) is checked with no exchange. It is not the dir's member id, the random disk incarnation (2.4).
- A **peer id**, the member's Raft id, is made from the name and the dir's disk id (SHAPES 2), so a wiped dir comes back as a new peer (`raft-config.15`). A server knows its own; another's comes with its first `HELLO` (HEAL 2.1).
- Of two members, the one with the lower name dials, so two servers never dial each other at once.

The start refuses `config` (120), naming `hosts`, for an entry that does not read, a place past the list, or two entries with one name; a dir's open refuses a peer id of 0 (2.4).

Not built yet: links to the machines a server learns of ([HEAL.md](HEAL.md) 2.1, 2.5, 2.13).

#### One port

Members and clients dial the same port, and `HELLO`'s role says which they are (`links.1`). A server listens on its own entry of `hosts`, which must be a loopback address (`links.6`). Any other address refuses the start `config`, since it waits for slice 7's door; only the links' own tests open it (`links::Opts::open`). A port already taken is `config` too, with the system's words.

#### The link threads

Thread 0 listens and gives each link to the thread with the fewest. Each member this server dials has a slot on one thread, which makes every dial. Link thread `t` of `n` numbers a link `t + 1 + k * n`, `k` the links accepted or dialed before it, so a link's thread is `(link - 1) mod n` and a newer link has the higher number (`links.1`). A number is used once a life and stays below 2^30: bit 30 marks a directory link, bit 31 a local one.

The loop is edge-triggered. So an accept that fails for any reason but `WouldBlock` (no file handles left) is tried again within `retry_ms`: no new event would come for it.

| Dial (`links::Dials`) | Value | What it sets |
|---|---|---|
| `threads` | 2 (1, 2 or 4) | the link threads; config `link.threads` ([CONFIG](CONFIG.md)) |
| `ping_ms` | 100 | one dial with Node's; a link is silent after 10 times it |
| `redial_ms` | 100 | the wait before a member is dialled again |
| `read`, `pass` | 64 KiB, 1 MiB | the most one read call takes, and one link in one pass, so a busy link does not hold up the others |

#### `HELLO`

Each side sends its `HELLO` first. The link thread writes this server's and reads nothing before it has gone whole, so a peer that is refused still learns this server's project. Its nonce is made from the life's seed and the link's number.

The peer's first frame must begin with its `HELLO`. It is checked before Node hears of the link:

| Check | Closed with |
|---|---|
| the frame and the `HELLO` read, both at version 1 | `bad-shape` (5) |
| the peer's project is this one (`links.2`) | `wrong-project` (123) |
| on a link taken, a member is on the list and has a lower name than this server; on a link dialled, it is the member dialled and no client | `wrong-cluster` (124) |

The `HELLO`'s body goes to the kernel as the link's up. Other messages in that frame go on as a frame of their own, sealed again.

A code a link thread closes with never reaches the peer, which only sees its link end. `Links::closes` counts each cause.

#### From bytes to parts

A frame's length is read as soon as its 12-byte header is there. Two caps hold (`links.4`): a frame's body is at most 4 MiB (`wire::frame::CAP`), refused before the body is read, and each batch in an `APPEND` at most 1 MiB (`BATCH_CAP`), read from the batch's own length. Past either the link closes `too-large` (11).

`wire::parts::read` then reads the whole frame, strictly, into its **parts**: each message's verb, flags and place, and for an `ASK` its kind, stream and number. The kernel takes the parts and reads no frame again (`links.8`). A replay calls the same function on the taped bytes, so it gets the same parts.

- A frame that does not read closes its link `bad-shape`, and none of it goes on (`links.3`).
- An ask with one meaning, in a form that is not the legal one, is written again in its legal form (`links.5`).
- A Raft term or index at or past 2^62 does not read (`links.7`).
- A client may send `PING`, `ASK`, `SUB`, `END` and `CREDIT`. A member may also send `ANSWER` and the Raft verbs. Any other verb is refused.
- A call's ask number must rise on its link (`links.3`; 2.15, "Routing on the link threads").
- A batch's checksum and records are read once, by Node (`batch-checksum.1`), not here.

A link thread hands on whole frames only (`input-recorder.2`), in order, on the inbox of the link's kind (2.1). Which kernel thread takes which message is 2.15's.

#### Writes

A link's queued frames go out in vectored writes of up to 64 pieces. A frame may hold shared parts in place (`Outgoing::parts`), but Node's frames are whole bytes of their own. Once a pass the link thread posts how many bytes the socket took of each kernel thread's frames, `Sent` (tape kind 20). The `HELLO` is not counted, since `Sent` counts Node's frames.

A client link's first `CREDIT` is its window; `flow`'s frames past it wait, forms 13 and 14 saying so (2.15; [SURFACE.md](SURFACE.md) 5.19 picks 2, 4).

#### When a link ends

- **Silence.** There is no TCP keepalive. A member link that has read no byte for 10 x `ping_ms` closes, and so does any link whose peer's `HELLO` has not come in that time. Node's pings keep a quiet member link up (`link-pings.1`). A client link is never closed for silence, since a client sends no `PING`.
- **A newer link from the same member wins** (`links.1`). Node closes the older with `ended` (102); the link thread passes both up like any other.
- **A close from the kernel** writes what is queued first and shuts the write side. It drops what the peer still sends until the peer ends: a socket closed with bytes unread is reset, and the last frame may be lost. What is not out within 10 x `ping_ms` is dropped. With several kernel threads the link's down goes to all of them, since only one asked for the close.
- **A close by the link thread** sends the link's down after its frames, if its up went.

A member link that ends is dialled again after `redial_ms`, with a new number.

### 2.8 The line, the addon, and how the main thread reads

The **line** is the one boundary between a server's JavaScript and its Rust ([SHAPES 10](SHAPES.md)). JavaScript reaches it through `line()` in `server/line.ts`. On a live server it is made over the addon, in the test world over the WASM build, and nothing above it changes.

#### What the addon gives

| Function | What it does |
|---|---|
| `start(settings, wake)` | starts the process's one server; `wake` is called with no arguments when the main thread has a turn to take |
| `step(kind, input, buf)` | one line call: its tape kind, its input in SHAPES 10.1's bytes, and the buffer it fills or `null`; gives a number below 2^53 |
| `room()` | one external `ArrayBuffer` over the take room, or `null` |
| `why(name)` | why a table's open waits, for the server's log and health (server/DESIGN.md 2.10), its name given as a `Uint8Array` of UTF-8: `null` when `io` knows nothing, else one text of four lines: `held`, the holder's address, its computer (the machine id) and its record's file; or `broken`, the refusal's name (SHAPES 11.7), the table's folder and the refusal's words. It reads what the take found and is no input of a kernel thread, so no tape holds it |
| `stop()` | a clean stop, then the wake let go |

`crates/node` is the boundary alone. All that can be safe Rust is in `io/src/line.rs`, tested with no Node.js.

The settings are one SHAPES 4 object of exactly `project`, `hosts`, `me` and `dir`, each of its type, else `config`. Every dial is the shell's. A refusal at the start throws an `Error` whose `code` is its SHAPES 11.7 name, and a start that fails on the system is `config` (V5-61). After the start the addon catches nothing: a halt stops the process as 2.2 says.

#### A line call

`server/calls.ts` writes the input into one buffer it keeps, and the addon copies it. `io` reads the kind and the input as one tape event, whole, with `wire`'s reader, so it reads exactly what the tape records. A plain `Error`, before the call is an input, refuses a call that does not read, a kind that is no call, and a buffer that is missing, not asked for or of another size. Kind 15, the drain, is refused too: a live tape goes to its writer thread (2.9).

The line's hub then runs the call on the calling thread. It leaves the front's record, puts each part on its kernel thread's line queue, waits where it must by a spin and then in parks of at most 1 ms, and fills the caller's buffer itself (2.15). No kernel thread ever gets a pointer to JavaScript's memory.

The two lines, the addon's and the test world's, share the writers in `calls.ts`, so both write the same bytes and refuse the same calls. A name, a key or an option that cannot be written is refused there, before the call is an input.

#### Why reads go to the kernel threads

Every line call, a read of a row too, is an input stepped between two others. So the kernel keeps its wall (no atomic, no lock; CP7), the tape holds each call in order (`input-recorder.6`), and the simulator sees every read. The price is a hop to a kernel thread and back, and a wait of up to one step.

Two other ways were weighed. Rows in shared atomic words that the main thread reads ([ROWSTORE.md](ROWSTORE.md) part 2) cost every apply a mark and a saved copy, hide races from the simulator and owe a model. A second row store on the main thread's side costs a copy of every changed row at each take. They are the options, on a card, if a round of cuts does not bring the hop under P4's batch line.

#### Keeping the hop short

The hop is judged by P4's batch line in the real server (V5-59), which misses (5.5). What keeps the hop short now:

- The line is looked at after every step, and a step is bounded (2.2).
- A kernel thread spins before it parks (2.2), and the caller spins for its answer before it parks.
- A take that leaves nothing behind says so, and the main thread makes no empty take (3.4).
- With several kernel threads a take waits for none: each makes its take as it wakes the main thread (2.15).
- A take fills the take room in place.

An apply cut into pieces between committed entries was tried and taken out: a durable mark commits about one entry a group, so there was almost nothing to cut. A cut that helps would be inside one entry, at its records.

#### The rooms

The **take room** is 1 MiB (`TAKE_ROOM`), one for the process, made at the first start and never moved, grown or freed, so a view of it never dangles. `room()` gives its view once a process: a second view, in another environment, could read it while Rust writes. After that it gives `null`, as it does when V8's memory sandbox refuses an external buffer (7.1, risk 9), and every take is then copied. `server/line.ts` keeps the view across stops and starts.

- A take into the whole view is filled in place. A buffer over part of the room is refused.
- A read or a read of health into the take room is refused: `data`'s backing reads while a take's items are still being told.
- A buffer over a `SharedArrayBuffer` is refused, since another thread could write it during the call.

#### A take that does not fit

A take holds whole items, in order (3.4). A first item that does not fit is cut when it is a resource's notices (kind 7) or rows to read again (kind 8). The take gives an item of the same kind and group with as many whole entries as fit, then kind 13, and the rest is the next item. Only a first item is cut, and all its parts come in one turn, so `data` is told them as one commit.

Any other first item that does not fit, or a first entry that does not, is the caller's fault: a panic after the record, so a kernel fault (2.9). So a row near 1 MiB in a resource's notices stops every server that listens to it. That is open, with [SHAPES](SHAPES.md) question 27.

#### The wake

The addon's wake is a Node-API threadsafe function with an unbounded queue, so no kernel thread ever waits on it. A kernel thread calls it, or the main thread itself at a take's end when a thread woke during the turn (2.1). It keeps Node.js's loop alive while the server runs, and is let go only once every kernel thread has ended.

#### One environment owns the server

The server belongs to the Node.js environment that started it, the main thread's or a worker's. `step`, `room()`, `why` and `stop()` from any other, and any second start, are refused with a plain `Error` before they touch the server. A cleanup hook stops the server and lets the wake go when that environment is torn down, or the kernel threads would call a function Node.js has freed. It is added after the wake, since Node.js runs hooks newest first.

#### `unsafe` in the addon

8. **`unsafe`, counted** (V5-58; 5.4). Only `crates/node/src/napi.rs` names it, 20 in all: 18 `unsafe` blocks and impls, each one Node-API call, one raw read, or the `Send` impl of the threadsafe function's handle, and the two `#[no_mangle]` names Node looks up (`napi_register_module_v1`, `node_api_module_get_api_version_v1`). 16 Node-API functions are declared. The wall, `crates/node/tests/rules.rs`, reads the source: no `unsafe` outside `napi.rs`; each `unsafe` with a `// SAFETY:` line just above it, each `#[no_mangle]` with its reason; the count equal to this paragraph's, which the wall reads by its words; no `extern` block outside `napi.rs`; the dependencies exactly `io`, with no build script; no `#[path]` and no `include!`.

#### The loader

Only `server/line.ts` loads native code, and `tools/pack.mjs` fails a build with a loader anywhere else. Off Linux x64 it refuses `no-server-here` (126) before any load. On it, it opens the file `FERO_ADDON` names, else the packed `native/linux-x64/fero.node`, else the repo's `target/release/libfero_node.so`.

`startLine` starts the addon and puts the line in place. It refuses under a test world, whose runner alone may call `installLine`. If `room()` throws, the start is undone: no server runs without a line.

#### The live main thread

`server/shell.ts` steps a server's `Main` ([server/DESIGN.md](../server/DESIGN.md) 2.10):

- at a wake: `begin()`, `turn()`, then `finish()` after one macrotask, so app code's reactions to the turn run first;
- every `DUE_MS` (10 ms), once `due()` has passed: a step with no turn;
- soon after a write, or a method's end, made outside a step (`poke`): a step with no turn, not left to the next wake.

One step runs at a time; what comes during one is taken by the next. A throw from a step, or one nothing catches, stops the process; at its `exit` the shell first stops the server cleanly (2.9). The start opens `#sessions` itself, a stand-in until founding through the store ([HEAL.md](HEAL.md) 2.3; V5-61).

A live `Founding` holds the hosts, each a voter. So an open with `copies` unlike their count, or `listen: false` on more than one host, is refused `config`.

An own ask has no other server to go to. One refused `retry`, `no-leader` or `moved`, or a write told `unknown`, goes again after `LINE_WAIT_MS` (50 ms), or at once when this main thread takes a change of leader (kind 3). A leader change on another server reaches it only by the wait.

#### Health

Call 4 fills whole rows, in order, until one does not fit: the journal's durable mark, each group (role, term, the leader known, commit, applied, its config's voter and learner counts), then each member link that is up. The shell reads it by `health()`: a leader is its place in `hosts` plus 1, or 0 for none known, and a row kind it does not know is passed over, since call 4 may grow (SHAPES 10.5). Health in full is slice 2's (HEAL 2.17).

#### A main thread that falls behind

Not built yet: a bound on the notices the main thread has not taken. `row-store.8` (slice 2, HEAL 2.16) drops a group's notices past a set size and gives one read-again item in their place. Until then (V5-61) they grow with no limit, and a take of more than 4 GiB of one group's is a kernel fault ([SURFACE.md](SURFACE.md) 7.2 item 30).

`crates/io/tests/line.rs`, `crates/node/tests/rules.rs` and `server/test/addon.test.ts` hold this section.

### 2.9 The recorder in the shell

[RECORDER.md](RECORDER.md) says what a tape is and how it replays. This section says how a live server writes one and how it ends. `io/src/tape.rs` is the tape writer thread, each kernel thread's end of it, and the reader of a real dir.

#### From Node to the file

Node's record of an input goes into its tape buffer before the step. After a step the kernel thread swaps a buffer of `hand` bytes or more for an empty one and sends it to the writer. A quiet thread's buffer goes at a tick, `age_ns` after the last hand, once it holds more than ticks, so a hard kill loses little of it. Buffers come back empty and ring no bell.

Each kernel thread has its own files, `tape-<epoch>-<thread>-<n>`, `n` the number of the file's first event in that thread's life. Each begins with SHAPES 6.2's header and holds whole events. A buffer is one positioned write, never flushed.

| Dial (`tape::Dials`) | Value | What it sets |
|---|---|---|
| `hand` | 64 KiB | a buffer goes once it holds this |
| `age_ns` | 200 ms | the longest a quiet thread keeps a buffer with work in it |
| `queue` | 256 buffers | the writer's queue |
| `roll` | 64 MiB | once the open file holds this, the next buffer begins a new one |
| `window` | 1 GiB | the most a life's tape files hold together after a roll |
| `keep` | 4 | empty buffers kept for the next swaps |
| `wait_ns` | 10 s | the longest a stop waits for the writer |

After a roll the life's oldest files go, over all its threads, until they fit the window; never a file still written. A file that cannot be removed is tried at the next roll. Earlier lives' tapes stay, since a retired folder is never written (`dir-lease.14`, `.17`).

A frame that carries batches is taped with pointers to the journal's rows in their place (`input-recorder.3`). A frame taken in part is taped in part (kind 25). A digest of the effects goes on the tape every 1,024 inputs (`DIGEST_EVERY`). `flow` runs in Node, not on the link threads, so each of its inputs is on the tape.

**A tape write that fails** ends the life's tape for every thread. The writer lets later buffers go, counted, and still hands them back. The server goes on: the tape serves a replay, not safety, and the journal stops the process when the disk is bad.

#### What a life's Node was made with

A replay must make the same Node, so each kernel thread's record `node-<epoch>-<thread>` is written once before its first step, with no flush: one line that begins `fero-node 6` and names the seed, the index key, the cluster, the setting, the groups it holds, the ids its id files held and every dial (SHAPES 6.1). So a dir is a trace as it stands. Each new option of Node's goes into it, or real tapes stop replaying. The seed and the key are secrets, so `Made`'s `Debug` hides them.

#### How a tape ends

| The end | What the tape holds |
|---|---|
| a clean stop, or the process's `exit` (2.8) | everything, with a last digest. The thread first empties its journal outbox, so the tape names no row the journal never got, then waits for the writer; each wait is at most `wait_ns` |
| a kernel fault | everything, the faulting input last, with no digest after it |
| any other halt | not the buffer in hand nor the outbox, since the disk may be full or the dir no longer ours. Their bytes are counted lost before the halt |
| a hard kill | not what was unwritten: the buffer in hand, the outbox and the writer's queue |

After a hard kill a torn last event is cut on read, and the tape replays `same` up to its end. The writer and the journal do not wait for each other, so such a tape may name a row of its own thread that the journal never wrote. It then ends before the first event that names one. But if it holds a durable mark past that row, or a clean stop's digest, the journal lost a row it had, and the replay fails.

A killed life has no last digest, so the digests prove nothing about it past its last spaced one.

#### A kernel fault

A panic on a kernel thread is a kernel fault (`input-recorder.5`). Node is stepped inside `catch_unwind` and never again after a fault. The thread hands over the buffer that holds the faulting input, behind every buffer before it, and waits for the writer and for every other kernel thread, which hands its tape too. Then the process writes `kernel fault: <text>` on its error stream and aborts, a status no other stop gives.

- The loop outside a step, and a line call inside the hub, are caught the same way. A panic while Node is made is a fault with no tape to hand over.
- It is a catch and not a panic hook: earlier buffers may still wait in the outbox or the writer's queue, and a hook would leave a hole.
- A panic on any other thread aborts at once, with no tape write. The binary puts that hook in (`io::server::panic_hook`, from the addon's start and `bare`), never the server, since a test's process has panics of its own.

#### A real dir replayed

`io::tape::Trace` reads a dir: each thread's files, joined and checked to follow one another, its record, and each folder's journal rows. `sim::replay::replay_made` replays it through the loop the world's tapes use, so the two cannot drift. Every life must replay `same`, a faulted one to its fault. A life whose first files the window removed (`Traced::from` above 0) cannot be replayed: the window is for reading what a life did last, and a trace to replay is copied before the window reaches it.

#### Following a write through a real run

`cargo run --release -p io --example trace -- --out <folder> <dir>...` replays real dirs and writes, for the viewer, each thread's tape and sent view and each life's line view, or why there is none. `<folder>` must be new.

`node world/view.ts --real <folder>` follows one write from its ask's arrival to the `DELTA` leaving, and `--check --real <folder>...` checks every write answered `done` ([world/README.md](../world/README.md)). Servers' ticks do not run in step, so across servers a hop is out of order only when its time is past the first Tick after the later hop. A wall clock set back during a run would break that. A write whose seal was in a killed leader's lost tape end passes by [DEBUGGER.md](DEBUGGER.md) 4's rule 1, and is counted.

`world/test/real.test.ts` holds the viewer on real dirs.

### 2.10 Time and random bytes

`io/src/clock.rs` is the only file of the shell that reads a clock or random bytes, and it gives them out as numbers. `io`'s wall holds it for `io`. `node` reads neither, but no check holds that yet.

`/dev/urandom` is read 16 bytes at a time:

- once a life for Node's seed (`NodeOpts.seed`);
- once a life for the key of its key indexes (`NodeOpts.index_key`), apart from the seed, since a peer may learn the seed's;
- once a dir for its disk incarnation (2.4).

Both life values are inputs, written in the node record (2.9), so a replay draws the same.

Time reaches the kernel only as the `Tick` input, every 5 ms (2.2): the steady clock in nanoseconds and the wall clock in milliseconds (tape kind 3). Node counts Raft's ticks from it (2.6). An election timeout is ten ticks and Raft's random spread, 500 ms to 1 s, which leaves room under F-05's 1.25 s.

### 2.11 TLS for the early number

Slice 1's links are plain TCP; TLS for users comes with slice 7's door. A test build wraps every link in TLS for one early number, PERF-08 and PERF-11 read both ways, recorded as advice and never judged (BUILD 3.4).

- **The feature.** `io`'s cargo feature `tls-timing`, off by default, brings `rustls` with the `ring` provider, TLS 1.3 alone and one suite, `TLS13_AES_128_GCM_SHA256`. Without it a `Sock` (`sock.rs`) is the socket itself. The product must never have it, since `rustls` reads the wall clock and `ring` random bytes outside `clock.rs` (2.10): `crates-gate` fails if one of its crates is reached without the feature (1.1), and `tools/pack.mjs` refuses an addon whose bytes name `rustls`.
- **The keys.** `openssl` makes a test authority, and one key and certificate for `127.0.0.1`, in each run's own folder. All three servers use that one key and only the server's side is checked: the number times the bytes, not who may join. `bare` reads the folder `FERO_BARE_TLS` names, `load` the one `--tls` names.
- **The link.** A read or a write gives `WouldBlock` only where a plain socket would: nothing more to read, or the connection full (`SEND_BUFFER`, 64 KiB) and the socket refusing a push. Each pass of a writable link pushes what the connection still holds, even with nothing queued (7.2). `Sent` still counts plaintext bytes. A failed handshake or a bad record ends the link.

`sh perf/pins/run.sh tls` runs the plain build, then the TLS build; 5.5 has the reading. It answers what TLS costs "encode once" (SHAPES question 28). `tests/links.rs` has TLS rows under the feature.

### 2.12 The examples, the entry and the live client

[examples/](../examples/README.md) is a series, one folder and one lesson each: a README, the files a user runs in terminals, and a `check.ts` that runs them by itself and ends `ok` or `FAIL <example>: <why>`. `node examples/all.ts` runs every check. `node` alone runs one server, `fero run` three; `22-by-hand` does without. Node 22.17 refuses a `.ts` file, 22.18 does not.

An example is a user's copy, so it imports only `node:` built-ins, its own folder's files and `../../server/index.ts`, which is `fero` in a user's project. Its check may also import `../lib.ts`. Wall 5 (`tools/walls.mjs`) holds that, so the packed test (2.13) points one path at the package. It runs `20-kill-a-server`.

#### The entry, and what a process shares

`server/index.ts` is the package's entry on Node. It gives `fero`, `FeroError` and `op`. `fero(name, opts)` opens a resource; on it sit **`fero.derive(source, target, fn, opts)`**, a deriver, and **`fero.spawn(file, args, opts)`**, a child process (below) (V5-95).

A process has one server and one client at most, and an app names neither. `server/shared.ts` starts each at the first open that needs it, with that open's keys ([CONFIG.md](CONFIG.md)), and later opens share it:

- **The start.** The open is checked first. A start that cannot be made rejects it, and the next open, or one that waited, tries again.
- **The last close.** Once no resource is open, a deriver's hold counted, the server or the client ends and lets the process go: its timers, links, lines and listeners. `close()` resolves after that; what is in flight ends `closed`. An open made in the same step joins, and nothing ends.
- **Both in one process** end apart. A client's open there uses a socket.
- **Ctrl-C**, or `SIGTERM`, stops a server cleanly and ends its process with 0 (`open.7`), unless the app listens for that signal itself: then the app ends the process, and the server stops as it exits.
- A start on a dir whose holder is judged by its lease holds the JavaScript thread up to a lease, about 10.5 s (2.4).

#### The live client

The client is a step object with no socket or timer ([client/DESIGN.md](../client/DESIGN.md) 2.1). `client/src/live.ts` drives the process's one:

- It drains the client once, in a microtask after each wake, dials what it asks for and sends its frames.
- It cuts each socket's bytes into frames by the length in the header. A header with a bad length goes in alone, so the client's own reader refuses it and the link closes.
- A link's `down` is said once. An `up` or a frame from a link that is gone is dropped.
- It ticks the client each `TICK_MS`, 10. Keep it from 1 to 50: a longer tick makes lease renews and call deadlines late.

`client/src/node.ts` is Node's half: `dial` (TCP, Nagle's wait off), `child` and `hold`. Only `live.ts` and `server/` import it, and it alone may name `node:net` and `node:child_process`, but for `net` in `server/folder.ts` ([cli/DESIGN.md](../cli/DESIGN.md) 2.2). A browser loads `client/` alone, so wall 6 keeps the import cone of `client/src/index.ts` free of `node:` modules and of any top-level `await`. Under a test world each of the three throws.

#### What keeps a client's process alive

The client's timers hold nothing, and a refused dial leaves no socket, so Node.js would exit while the app still waits. `live.ts` reads `Client.waits()` after each drain and tick, and keeps the process with `hold()`, a message port no one writes to, while it is true.

- **What holds:** an open not settled; a write, a call or a `set(fn)` not ended; a `done` waiting for a selection here to reach it (`subscribe.25`); a `get()` with no answer; and any `connect()` link on a resource, from the call until its `disconnect()`, its handle's `close()`, also while its server is gone (V5-63).
- **What does not:** a socket, or the client's own lease in `#sessions`, so an idle client lets its process end with nothing closed.
- **The cost, taken by the owner:** a script that forgets to end its `connect()` never exits.

A failed dial, or one not up after `DIAL_MS`, 5 s, goes to the next seed after `AGAIN_MS`, 200 ms. An open has no deadline. A write never sent ends `timeout` after `WRITE_MS`, and a call after `CALL_MS`, both 10 s.

A client that reaches a server before that server's app has opened the resource is answered `retry` after 100 ms when the dir holds its id, and `wrong-cluster` when not; the dir holds it, by HEAL 2.13's pick, when its journal held rows of it at boot and its app has not closed it since.

#### `fero.spawn`

`spawn.1`, in `server/spawn.ts`: `node <file>` as a child, for scripts and checks.

- `stop()` sends Ctrl-C and waits `GRACE`, 15 s, before `SIGKILL`. Do not shorten it: a start may wait out a lease before it reads Ctrl-C (above).
- `exited` resolves at the child's `close`, not its `exit`, so `out` is whole.
- `{ stdin: 'pipe' }` keeps the input open for `write(line)`.
- The parent's own Ctrl-C stops every live child, waits, and exits 0, unless the parent has a signal listener of its own. A parent that dies on an error kills its children; one killed by `SIGKILL` leaves them.

#### What the check proves

`20-kill-a-server`'s kills the leader of `sales/0` with `SIGKILL`, waits until it is up again, and then kills another server, so that every later write needs the first one's copy. After each kill the till must sell on within 10 s. At the end every sale answered `done` must be there, the derived total must be the number of sales kept, and all must stop on Ctrl-C. A sale that failed `unknown` or `timeout` may be there too. A failure keeps the dirs. Only last totals are compared: a wrong one in between is unseen.

### 2.13 The packed install

DEP-20: `npm install fero` runs with plain `node`, with `data` inside; a client needs no native code. Node.js does not strip types under `node_modules`, so `node tools/pack.mjs` builds the package as JavaScript and packs a private test tarball. Publishing, the version, and binaries made only in CI are the owner's (BUILD 4.4).

- **What goes in.** The import cones of the entries, stripped file for file: on Node `server/index.ts`, anywhere else `client/src/index.ts`. Only files of `server/` and `client/src/`; a cone that reaches a test, the world or a tool stops the build.
- **`data`** is the checkout `tools/data.mjs` pins, put in as a bundled dependency, so an install needs no registry.
- **The addon** goes in by `--addon <file>`, at `native/linux-x64/fero.node`. One built with the test feature `pins` or `tls-timing` is refused.
- **The gates.** Every module parses. No `.ts` specifier is left. A bare specifier is `data` or a `node:` built-in, and a dynamic import is a literal. No module loads code by another road (`require`, `import.meta.resolve`, `dlopen`), but `dlopen` in `server/line.js`, the addon's loader.
- **`--test`** installs the tarball offline in a fresh folder outside the repo and imports each entry with plain `node`, on Node 22 and on the Node 26 that `NODE26` names. With `--addon` it also starts a server through the packed loader and runs the first example's check there.

### 2.14 What slice 1 leaves out, by name

What a slice leaves out is a named refusal, never a stand-in (BUILD 3.2). The names and numbers are SHAPES 11.7's; 1.1 says how a process stops on one. A start the addon makes throws it, its name as the error's `code`.

| Left out, or refused | Where it is met | Name |
|---|---|---|
| A server off Linux, or the addon off Linux x64 | start | `no-server-here` (126) |
| Listening past loopback, without the test setting (`links.6`) | start | `config` (120), saying it is not built yet |
| A start that fails on the system: no such dir, a disk or system call that fails | start | `config` (120), `the server did not start: ` and the system's words (V5-61) |
| A full disk, the reserve too (`journal.13`, `.14`) | the next segment, or a peer's first `HELLO` (HEAL 2.1) | `disk-full` (71); the process stops |
| A failed write or flush of this server start's own (`journal.12`) | the journal thread, or a table's take | `dir-condemned` (129); the process stops |
| Another server start's mark of one, or a log file of another dir (SHAPES 6.2 field 6) | a table's take | `dir-condemned` (129); the table is broken |
| A bad row with whole rows after it (`journal.16`) | a table's take or restore | `group-tainted` (130); the table is broken |
| A log file whose kind or version cannot be read (`journal.17`) | a table's take or restore | `dir-version` (131); the table is broken |
| A file that a table's `start` names and that is gone, or that the disk cannot read | a table's take, restore or read-back | `journal-unreadable` (132); the table is broken |
| A read-back of rows a table held does not have | a kernel thread | `journal-unreadable` (132); the process stops |
| A write or a call from outside in stream 0, the slot leader's own | the link's read | `forbidden` (21), as its answer; it is about the writer, not the row |

A broken table stops alone: its open fails with the name, health lists it, and the server goes on ([DISK.md](DISK.md) 2.3).

A thread of the process that is gone is a fault, not a refusal: its sentence and status 1, with no name.

No caller can meet the rest: member changes, snapshots, learners, and a transfer outside a test setting.

Not built yet: slice 2 heals around a server stopped `dir-condemned`, and around a broken table's copy, as around a dead machine ([HEAL.md](HEAL.md) 2.5, 2.11). Both stay, unless the owner has a tainted copy heal in place (HEAL 7.3 item 10).

### 2.15 The kernel threads a server's groups share

A server's groups share a fixed number of kernel threads, T, each group on one of them for the life. Beside them runs one thread that holds no group, the **front** (thread 0). Each kernel thread has its own Node, over the groups it holds, and its own tape.

One thread for every group held the server's writes down (V5-67). A thread for each group cannot hold many groups: each idle thread wakes for its ticks, and busy ones soon outnumber the processors (V5-71; [the comparison](../perf/threads/RESULTS.md)). Both stay as settings, near the end of this section.

**The one law.** A kernel thread never reads another thread's memory. Whatever spans two groups leaves as an effect of one Node's step, is carried by `io`, and comes in as an input on the other thread's tape. So each tape alone replays its Node (`input-recorder.1`). The line's hub and the link threads are not kernel threads: they route, and what they hand a thread is that thread's input.

#### Where a group runs

- **T** is the processors the process may use (`available_parallelism`), at least 2. `bare` takes another by `FERO_BARE_CORES`. A user has no word for it.
- **`kernel::hub::Seats`** is the only place that says where a group goes. The shell, the test world and the replay all ask it. While fewer than T threads are made, a group's first open makes one. After that it takes the thread with the fewest open groups of its own kind (an app's, or a system resource's, whose name starts with `#`), then the fewest open groups, then, for a group 0, the fewest groups 0, then the lowest number.
- **A resource's two groups are never on one thread**, so a resource always has two threads' work to give. The thread of its group 0 is its **home thread**: it hands up what is said once a resource, such as the open's answer.
- **A group keeps its thread for the life.** A close frees its place in the counts, and a reopen goes back to the same thread. The group's rows are numbered by its thread, and its restore reads this life's rows by those numbers.
- `Seats` reads no clock and no load, so a replay gives the same seats. No group moves when a thread gets busy: that is the shape's weak spot ("Open points and risks", below).

**A new thread** (`hub.rs`, `Kernels::make`) must miss nothing that came before it. The link threads are told of it first. In the step that makes it count, each hands it every link that is up with its `HELLO`, and each member link's last `PING`. Those stand first in its line queue. Its `node-<E>-<k>` is written before it runs, and it steps one Tick before anything else. Each other thread that holds groups is given its line queue, and it theirs.

#### What is a thread's, and what is the process's

Each kernel thread has a Node of its own over its groups (their rows, judge, Raft, `flow` and windows), its own queues and spin, its own row numbers, tape and node file, and its own `Sent` for each link, so its own `flow` caps. All else in 2.1's table is one a process, the journal's one stream among it.

**Row numbers.** Each group keeps its own key index and chunk list, so a group holds up to 2^31 − 2 places (`index.rs`, `ID_MAX`). On the line a row's number is 2p + g, for place p of group g: unique across the resource with nothing shared between threads. So a number can pass 2^31, and JavaScript reads one with no 32-bit operator (`data-backing.2`). One number space filled by both groups was rejected: it needs a wait inside an apply, or halves the rows a group may hold.

#### Hand-offs

A hand-off is tape kind 23 ([SHAPES 10.4](SHAPES.md)), written by `handoff.rs`. From a kernel thread or the hub it goes on the receiver's line queue. Forms 9, 13 and 14 go on the inbox of their link's kind, behind that link's frames.

| Form | From, to | What it says |
|---|---|---|
| 1 | a group's thread, to its resource's other | the group's leader, for the answer that names both leaders |
| 2 | the `#sessions` group's thread, to the others | these sessions' lapses are coming: hold their attempts |
| 3 | a told thread, to the relay; then the relay, to the thread that sent form 2 | it holds; then, all hold |
| 4 | the hub, at an open, to a thread that holds no open group | the life's lapsed sessions, and those whose lapse waits |
| 5 | group 1's thread, to the home thread | its half of an open: the log folded, its leader and row count |
| 6 | group 1's thread, to the home thread | its half of a fresh point: reached or ended |
| 7 | the thread that applied, or the relay, to the threads told | the lapse is applied (1), or never will be in this life (0) |
| 8 | the home thread, to group 1's | the open's answer has gone up, so group 1 may hand up its calls |
| 9 | a link thread, to a kernel thread and back | this sub number is used again elsewhere: end it here |
| 13, 14 | a link thread, to each kernel thread with a sub on the link | frames wait past its credit; none waits |
| 10 | the hub, to both threads | an open, or a close |
| 11 | the hub, to both threads | a fresh point asked |
| 12 | a thread, to itself, or the hub, to it | a gather: hand up what you have |
| 25 | the hub, to a thread | the take it made ahead is taken |

Forms 15 on are kept for slice 2's counts (below).

- A form that names an open carries the number `io` gave that open, never used twice in a life. Where that number is not open any more, the form is dropped with nothing done.
- A reached fresh point and an open answer only what the main thread can read. A read answers as of the main thread's last take, so group 1 keeps back form 5, and a reached form 6, until the main thread has every change its group made. A group that knows no leader ends its half of a fresh point at once.

#### Routing on the link threads

Each link thread has its own copy of the routing table (`kernel::hub::Router`), told by messages, with no lock. Each message of a frame goes by itself:

| Message | Goes to |
|---|---|
| a `PING`, a link's up and its down | every thread |
| an `ASK` | the thread of its row's slot |
| a hint, a root call, an ask whose write or mark does not read | the home thread |
| an `ASK` or a `SUB` of a resource not open here | the front, which answers it (an ask `retry` or `wrong-cluster`, as 2.12 says) |
| a member's `ANSWER` | the thread its ask number names |
| a Raft verb | its group's thread; none here, the front, which drops it |
| a `SUB` | its group's thread |
| an `END` | the thread that holds the sub |

- **A forward's ask number** carries its thread: thread × 2^40, plus a count from 1 on that link (`hub::tag`). An answer whose number names no thread of the table, or that comes on a client link, goes to the front.
- **A frame in part.** A thread that takes every message of a frame gets the frame whole. Threads that share one get the same buffer with their places in it, and the parts the link thread read (`links.8`) (kind 25).
- **Order.** What waits for room in an inbox stands in one queue a link, and the link is not read while anything waits. So each thread sees a link's items in the order they came, and its down last.
- **Call numbers** must rise on a client link, over all its threads. On a member link they rise for each of the peer's threads apart, since those send side by side. The link thread checks this once, as it reads the frame (`links.3`), since no one kernel thread sees every number.
- **A sub number used again** for a group on another thread would mix two subscriptions' frames. So the `SUB`, the rest of its frame and the link wait until form 9 has gone to the old thread and come back behind the last frames it sealed. The link thread remembers a link's last 64 ended subs for this (`ENDED_KEPT`). When a link ends meanwhile, the rest of the frame goes out before the downs.
- **Joining.** Frames of several threads for one client link join into one while they fit the frame cap, since a client's cost is by the frame. The checksum is made from each frame's own (`crc::combine`), so no body byte is read again. The head carries this server's version (`cluster-version.1`). A frame already begun and a `HELLO` are not joined to. Member links never join: a peer's parts are its threads' own.

#### A session's lapse

A lapse commits in one group of `#sessions` and ends the session in every group of every other resource (`client-sessions.5`, `.9`). It takes two phases, kept by the **relay** (`lapse.rs`), one lock that is never held over a wait. A register takes one (form 24; SURFACE 5.17).

1. The `#sessions` thread that would apply the leases' removal keeps that entry, and every later one of the group, unapplied. It sends form 2 to every other kernel thread, `#sessions`' other thread and the front among them.
2. Each holds back, unjudged, every attempt of those sessions that reaches its judge, and answers form 3. An attempt on `#sessions` itself is never held.
3. At the last answer the waiting thread gets form 3, applies what it kept, and form 7 goes to the others. They judge the held attempts again, after the lapse, and a leader writes the session's end.

One phase is not enough: another thread could end the session before this server's `#sessions` had applied the lapse.

- **A held attempt whose group loses its lead** goes on as any ask of a copy that does not lead. One whose resource closes goes with no answer.
- **`#sessions` closed between the phases.** Its thread drops what it kept, and the relay sends form 7 with 0, so nobody holds for ever. A form 3 already queued applies first. If that thread was itself told of the lapse, it gets the 0 too.
- **A thread with no open group that gets one in between** gets form 4. The hub reads the relay's lists and queues the form in one hold, so no lapse falls between.

#### The line's hub

The hub is `kernel::hub::Line`, pure code over a door to the threads. `io`'s door runs it on the calling thread, and the world and the replay run the same code.

Every call is first left whole for the front to record (tape kind 24, `input-recorder.6`), before any part of it goes to a thread; a take's record names the threads it gathers from. The front records it at its next pass, with no wake, or before it hands its tape at a fault. So the front's tape is the life's whole line, in order, and a call that faults a thread is on it.

| Call | How it is split |
|---|---|
| 1 hand-in | by entry: a run's to its group's thread, an own ask by its slot, a root call's end to the thread that brought the call up, an ask of a resource not open to the front |
| 2 take | when the list is empty, the takes made ahead by the threads that woke, then the merge and form 25 to each; then as Node's take |
| 3 a local `SUB` or `END` | as a link's |
| 4 health | every thread; the groups' rows by resource and group, the links' from the front |
| 6 read | rows by slot or by number and laid back in the caller's order; a walk of the keys goes through group 0, then group 1; counts are summed |
| 7 listen | both threads |
| 8 open | a name already open gives its number and nothing else; else takes the next number, tells both threads (form 10), then gives every link thread the table and returns once they all hold it |
| 9 close | out of the table first, then form 10's close to both |
| a fresh point | form 11 to both |

- **It waits** for a read, health and a local `SUB` or `END`, with every part queued before the first wait, and it fills the caller's buffer itself, from at most 16 rooms lent to the threads at once (`ROOMS`). It waits for nothing else: a take, a hand-in, a listen, a close or a fresh point costs no round trip.
- **A take made ahead.** A thread steps a gather when it passes the wake on, and leaves its items for the hub. It makes no other until form 25 has come, and a read in between is as of the take before ([ROWSTORE](ROWSTORE.md) part 2). A thread wakes only once its take is in its slot.
- **The merge** keeps the order one Node gives its items (`hub::rank`; [server/DESIGN.md](../server/DESIGN.md) 2.5). A turn gathers at most once. A resource's two groups' notices stand side by side from whatever threads, so `data` gets one commit.
- **A read, listen, close or fresh point of a resource not open** is the caller's fault; the hub panics on it.
- **Root calls.** While one is open, a hand-in waits until the front has stepped its record, then forgets each call whose link the front saw go down first. Such a call's end goes to the front, which drops it. The replay draws the same line from the front's tape.
- **A panic in the hub** is a kernel fault: every tape is written, then the process stops.

#### Rows, marks and restores

- **A thread numbers its own rows** from 1 each life, over all its groups. The journal thread gives each row its chain number as it takes the thread's buffer (`journal.1`). One flush covers every thread's rows handed over before it.
- **A mark** (`journal::Mark`) names its thread, that thread's last row flushed and the stream's (`journal.2`). A thread steps only its own number. A mark that names another thread is passed over.
- **A restore** names its group and how many rows that group wrote in this life. The reader gives every row of earlier lives and that many of this one.
- **Restores are stepped in the order asked** (`reader::Asked`), though the reader may answer out of order (2.3). A piece names no resource, and Node gives each to the restore it asked first and passes over other groups' rows: a mix-up leaves both groups empty, with no fault. Node must go on passing them over, since a replay gives it every row between a piece's two chain numbers.
- **Restores take turns with other work.** A shared thread steps one piece of at most 64 KiB (`SHARED_PIECE`), or one row, then other inputs for as long as the piece took, one at least. With one piece a turn beside a flood, thousands of asks went between two pieces and the open took seconds. With every piece in one go, the thread's other groups stood still.

#### What a step costs

A thread may hold hundreds of quiet groups, so a step's work must follow what it touched, not what the thread holds.

- **The bar**, in counted instructions: a write to a busy group costs at most 1.1 times as much with 63 quiet groups beside it as with 1, and the same with a live subscription on each. It read 1.06 at most, with 255 too. `crates/kernel/tests/threads.rs` has the reading; it is run by hand.
- Node's work at a step's end goes over the groups the step touched, and `flow`'s over the subscriptions that may have something to send. With the feature `tally`, Node and `flow` check at every step's end that what they passed over owed nothing.
- **Raft ticks in turns** (`consensus/mod.rs`). The awake copies are dealt over 10 turns (`TURNS`), 5 ms apart, so each ticks every `tick_ms` (50 ms); a quiet one leaves its turn (HEAL 2.9). A copy that opens joins the first turn with fewer than 32 (`TURN_FILL`), else the emptiest. Without turns every copy's tick falls in one step that every other input waits for. Few copies share the first turn, so their frames still go together.
- **Expiry** has one heap of wakes a Node, so a group with no writes still expires its rows ([SURFACE.md](SURFACE.md) 5.13).

#### A fault, a halt, a clean stop

The first kernel thread to halt halts them all. At a fault every thread hands its tape before the process stops, the front first stepping the records the hub left, and the one that faulted waits for them at most 10 s (`wait_ns`; `input-recorder.5`). At any other halt each drops its tape's tail and counts it. A thread that finds a queue gone looks first for a stop the journal gave, and halts by that name; once a clean stop was asked, a queue gone is no halt.

A clean stop leaves no frame half taken and no row unwritten:

1. The link threads accept, dial and read nothing more (`Links::quiet`), and the server waits until each has handed out every frame it cut, at most 10 × `ping_ms`.
2. Each kernel thread makes a last pass: its line queue, then both inboxes until they are empty, whatever a pause says. Its journal outbox is emptied before its tape closes.
3. The links, the reader and the journal end. The journal first writes every row it was given.
4. The tape writer ends, and the lock is released.

If the wait in 1 runs out, a frame may be left in part. The viewer then says so.

#### The recorder

2.9 has the files. A thread's node file says how the life's groups sat: `threads=shared cores=<T>`, the thread, and whether it is the front.

- Each thread replays alone. What the main thread was given is the hub run again over its threads' replays (`crates/sim/src/replay_hub.rs`), from the front's records.
- A client frame for two threads is on two tapes, in part, and a line call is on the front's tape and on each thread's that took a part.
- How the viewer and the debugger read several tapes a life is in [RECORDER.md](RECORDER.md) 2.10 and [DEBUGGER.md](DEBUGGER.md) 4.

#### The two other settings

They are the same binary, for tests, readings and the world's kept seed lines (V5-71).

| | `shared` | `group` | `one` |
|---|---|---|---|
| Threads | the front and at most T | the front and one a group, made at its first open | thread 0 alone, with every group |
| Who gets form 2 | every other thread | all but `#sessions`' other thread | nobody: a lapse is one step |
| Which threads can hand off to which | all that hold groups | a resource's two | none |
| A restore | pieces of 64 KiB, turn about with other work | pieces of 1 MiB, all in one go | one for both groups, by chain number, all in one go |
| Raft's turns | 10 | 10, its one copy in the first | 1 |
| Own row numbers | from 1 a life | from 1 a life | the chain numbers |
| Row numbers on the line | 2p + g | 2p + g | the place |
| The node file | `threads=shared cores=<T>` | `threads=group`, the thread's group | `threads=one`, `group=all` |

Under `one` there is no front, hub, hand-off, frame in part or join, and each step, tape and frame is what one Node makes. A resource's groups share one place count.

- The live server runs `shared`. Only an addon built with the feature `pins` takes another, by `FERO_PINS_THREADS`.
- `bare` runs `shared` unless `FERO_BARE_THREADS` says `one` or `group`.
- The test world runs `group` unless `--threads` says `one`, `shared2`, `shared3` or `shared4`. Its kept seed lines are `group`'s (`world/sweep/`) and `one`'s (`world/sweep/one/`). Each Node is an actor of its own there, and hand-offs are deliveries in order with drawn delays (`crates/sim/src/full_threads.rs`).

`crates/io/tests/plants.rs` and `shared.rs` run the same rows on real threads and sockets, under `group` and on 2 and 4 shared threads (5.3).

#### Not built yet

- **A resource with more groups than threads** (slice 3). Its groups would then share threads, at most ⌈G/T⌉ on one. That needs row numbers of G'p + g, for a G' fixed at the open, and a Node that holds several groups of one resource.
- **Counts across a process's groups** (slice 2, [HEAL.md](HEAL.md) 2.5, 2.6, 2.8): how many snapshots load and how many groups pull back at once, and the watchdog's verdict. Each is kept on the front and handed out by forms 15 on.

#### Open points and risks

The last is the owner's, the rest the builder's.

- **Speed.** On the laptop shared threads write faster than the build before them, but a follower delivers less a core-second, the main thread waits longer, and the work does not split as planned (5.5, "What is owed").
- **A heavy neighbour.** A light resource's p99 was 45 ms while a resource of a million rows on its threads was restored, against 4.5 ms with a thread a group (cloud, provisional). A snapshot's pieces will take the same turns. Moving a group between threads in a life would mend it, and is not designed.
- **A held thread.** A thread that stands still stops every resource with a group on it. Held longer, its member inbox fills, its server stops reading its member links, and the whole server drops out of the cluster until the thread goes on. Closes with the watchdog ([HEAL.md](HEAL.md) 2.8), or with frames kept apart for each thread.
- **A lapse waits for the slowest thread.** `#sessions` applies nothing while one thread is in a long step.
- **A sub number older than the last 64 ended.** A link that ends more than 64 subs while a thread is behind, and then uses the first number again for a group on another thread, can get the old subscription's last frames under the new one. fero's client never uses a number again.
- **The world's default.** Seeds run `group`, not the shape that ships, until the kept lines are made again on shared threads. On 2 shared threads, seeds 1 to 200 of each configuration are green. On 3, `churn` seed 102 stops on the world's own guard.
- **The setting `one`.** It is a base the laptop reads against. Whether it stays is open.
- **The viewer and a killed leader** (the owner's). When a leader is killed within about 200 ms of its gain, its tape may hold no seal of that term, and the viewer's check is red on a write it sealed. Taking the leader from what another thread's tape says would mend it. It is a looser check, so it is the owner's to allow.

## 3. Bytes

The bytes are in [SHAPES](SHAPES.md). This section says what the shell rests on in them. `wire` holds each shape's writer and its one strict reader, with golden files. It decides nothing and marks no rule: a bound or a cap comes from its caller, and the rule's marker sits there.

### 3.1 The journal (SHAPES 6)

- **Every entry has a row** (6.3, kind 1), Raft's own empty entry too, with the index and term Raft gave it. So boot counts nothing.
- **A hard-state row** (6.4) is written whenever Raft gives a hard state. Only one that changes the term or the vote needs a flush (2.3): a commit index lost in a crash is learned again from the leader.
- **A cut row** (6.5) names one place twice: the offset of the last record it keeps, 0 for none, and that entry's Raft index. Boot drops the group's entries above the index (`journal.8`).
- **The boot record's "end"** (6.2) bounds what this holder reads of the retired folder (`dir-lease.16`, `.17`). It is not where the rows end: that comes from the next folder's first chain number (`journal.4`, 2.5).
- **The disk incarnation** (6.2, the header's field 6) is 16 random bytes, drawn once by the boot that finds no file in the dir, and written into every file after. A boot refuses a file that holds another (2.5).

### 3.2 The Raft verbs (SHAPES 7.4)

`wire/src/raft.rs` writes and reads the five verbs slice 1 sends between members: `VOTE`, `VOTED`, `APPEND`, `APPENDED` and `TIMEOUT-NOW`. One on a client link closes that link.

- **The bound** (`links.7`). The reader takes from its caller the largest term or index it may accept. A peer's frame is given `raft::MOST`, 2^62 - 1; past it the message does not decode (`RaftTooBig`). The link thread and Node's own read both pass it, and both hold the marker.
- **The caps** (`links.4`). A Raft batch is at most 2^20 bytes and a frame at most 2^22 (`wire::frame::CAP`). "MB" in the rule means MiB (V5-59).
- **What a frame's checksum leaves out.** Each batch in an `APPEND` has its own checksum, so the frame's does not cover it. The reader finds those batches by a loose walk of the fields; where the walk cannot go on, the checksum covers the rest of that message. So the checksum is checked before the strict read, and a byte changed on the way is named `BadCrc`, not as the fault it happens to make. The seal uses the same walk.
- **One legal form a verb.** A heartbeat and a read index are never both, and carry no entry. A context goes only with one of them or its answer, and is never empty. "Refused" goes only on a plain `APPENDED`. A flag bit nothing writes yet (`replicated`, the early report) is refused `BadFlags`. Fields a form does not use are carried as they come, so what is read writes the same bytes again.
- **A batch is not read here.** Its checksum and records have one read, the receiver's (`batch-checksum.1`, 2.6).

### 3.3 The tape (SHAPES 10.4, 11.10)

- **The durable mark** (kind 4) is the last row the flush covers, in the kernel thread's own numbers (2.15). A piece of rows read back (kind 6) is named by chain numbers. The rows stay in the journal.
- **Raft's read-back** (kind 21, form 4) names each entry's row in a rising list, not by a first number and a count, since a group's rows sit among other groups' rows and hard-state rows.
- **A member's frame** (kind 1, or kind 25's part of it) goes on the tape before its step (`input-recorder.1`, `.2`). If the step then wrote an entry row for every batch the thread took from it, in the frame's order, the event is put in its *pointer form* before the step's digest: bit 31 of the link set, a rising list that names those rows, their batches left out (`input-recorder.3`; `Tape::point`). If one batch got no row (Raft held it already, or refused the `APPEND`), the event stays as it is, so the list names only rows written. A received frame's link never has bit 31, so the bit tells the forms apart.
- **Kind 18** is retired. A tape that holds one is refused, and the number is not used again.

### 3.4 The line (SHAPES 10.1, 10.3, 10.7)

A take that leaves items behind ends with item kind 13, "more". A take without it left nothing behind. So the main thread takes until a take ends without kind 13, and an item made after that brings the next wake (`main-wake.1`).

A take puts in whole items, in order, while kind 13's 5 bytes still fit after them, or while the last item there is fits at all. So kind 13 never comes alone, and a turn always ends. 2.8 says what happens to an item too long for the room.

## 4. Rules

`node tools/rule-scan.mjs` lists every marker with its file and line. This table says which of slice 1's rules this page holds, and what bites.

| Ids | Marker | What bites |
|---|---|---|
| `dir-lease.1` to `.19` | `io/src/lease.rs`, `hold.rs`, `dir.rs`; `journal.rs` for `.8`'s look | the lease, take and journal tables; for `.7`, a long step on a kernel thread, which must keep the lease |
| `journal.1` to `.8`, `.11`, `.12`, `.16` to `.18` | `io/src/journal.rs`, `segment.rs`, `read.rs`, `hold.rs` | the journal and boot tables |
| `journal.7` at its source | `kernel/src/consensus/mod.rs`: the cut row goes before the entries that replace the tail | raft-door row D26; `io`'s own marker holds only that the journal keeps Node's order |
| `links.2` to `.7`, `cluster-version.1` | `io/src/link.rs`, `links.rs`, `links/write.rs` | the links table, and the rows of a thread a group |
| `links.4`, a batch's cap at the seal | `kernel/src/batch.rs` | D27 to D29 |
| `links.7` at Node's read | `kernel/src/consensus/verbs.rs` | D9, on the golden files at 2^62 |
| `links.8` | no switch: Node takes a frame already read into parts | the kernel's wall, D33 |
| `link-pings.1` | `kernel/src/consensus/ping.rs` | D13, D21, D32; in `io`, a quiet cluster that must lose no member link |
| `input-recorder.5`, `.6`, `main-wake.1`, `io`'s sites | `io/src/hub.rs`, `kthread/halt.rs`, `wake.rs` | a planted fault, whose input must be the last on the tape; the rows of a thread a group |
| `raft-leader-transfer.2` | no switch: Node's route | D11, D22 |
| `writer-time.1`, `.2` | no switch: `kernel/src/time.rs` | D12 |
| `spawn.1` | no switch: `server/spawn.ts` | `server/test/spawn.test.ts` |
| `learners.1`, `.2`, slice 1's other `raft-*` | the port, `crates/raft` | etcd's own tests |

- **No marker in `io` comes without its bite.** `io/tests/plants.rs` switches each id off in turn and names the row that must go red. It fails on a marked id with no row.
- **Some kernel ids no simulated table reaches**, since those tables drive groups and not Node, or never draw the case. `crates/sim-run/tests/kernel.rs` lists each by name and pins that no table turns red for it, so a new marker must be placed there on purpose.
- **The shell's one duty** has no marker: no answer leaves before the flush of the rows it rests on. The port's three host duties (`raft-term-vote.1`, `raft-log.8`, `raft-commit.4`; 2.6) rest on it. `io/tests/three.rs` plants its breach, the mark posted as the rows go out, and must see an answered write lost.

## 5. Tests

### 5.1 The simulator, rebuilt on Node with Raft

The full-stack world (`crates/sim/src/full*.rs`; [server/DESIGN](../server/DESIGN.md) 2.1) runs the kernel's Node as the shell does. Each server life's Node drives its own Raft with a Raft tick of 1 ms. The world stands in for the journal, the reader and the links. `--threads` says how a server's groups sit on kernel threads (2.15).

`sim` takes no `io`, so the world's disk is its own code. It proves the kernel over a disk that keeps the shell's contract; `io`'s tables (5.3) prove that the real journal keeps it.

#### The world's disk (`full_disk.rs`)

- Each server keeps one journal across its lives, a segment a life, in SHAPES 6's bytes. A step's rows are written at its end.
- A flush asked while one is under way starts after it. A flush covers every row written before it starts. It lands some ticks later, at the server's first tick at or past that, and Node hears the mark before its `Tick`.
- A flush takes one tick, which already gives a crash a window. The configuration `disk` draws each from E-01's 1,000 one-writer times and crashes three times as often.
- **A crash loses** the flush under way and every row past the last one that landed. The next life's chain numbers start there. The lost rows' bytes stay in the dead life's segment, ended by the next segment's first chain number (`journal.4`), so a dead life's tape still finds the rows it names.
- A restore is answered once the mark covers its last row, as by `io`'s reader; a read-back at once, from the rows written. One difference: the world checks no batch's checksum as it reads, so a batch gone bad reaches the kernel's apply.
- **A life restores its copies at each open** (2.5). One that started on an empty log could vote twice in one term.

#### Links

On a **member link**, a message the chaos loses goes again at its sender's next tick, its delay and loss drawn again. The frames behind it wait, and the link stays up, as TCP does with a lost segment. Do not let a loss end the link: a pair of servers is then linked about a third of the time and most ticks have no leader, which models nothing real. A member link ends at a cut, a close, a message the network cannot deliver, or a crash, which the peer hears 20 ticks later.

On a **client link** a lost message ends the link at once: the client's resume is tested by it.

#### The monitors

These read Node's copies (`Node::copy`) and the world's view of each log, as written and as flushed. The rest are in [server/DESIGN](../server/DESIGN.md) 5.2.

| Monitor | It fails when | Its bite |
|---|---|---|
| `raft` | copies apply different entries at one index; a copy applies an index its server's log does not hold; a term has two leaders | unit tests |
| `leader` | after a server's tick, the leader Node was last told is not the one its Raft knows | none of its own |
| `durable` | an entry any copy applied is not in the flushed log of a majority, at its apply, after any crash, or at the seed's end | the dial `early_mark`, the mark posted before the flush lands: red within 20 seeds of `disk` |
| `one-leader` | two servers' copies lead one group in one term, or two rows of one group, index and term hold different batches | unit tests on forged views |
| `journal` | a frame in its pointer form does not come back whole from the rows it names, or a log read names a wrong row | tests that damage a tape or a pointer |
| `after-lapse`, Node's half | a batch judged after its life applied a session's lapse holds more of that session than its end | rows in `full_lapse.rs` |

`after-lapse` needs the order of things inside one step. Node gives it (`Node::take_done`) only in a build with `tally`, so a server's room does not change.

#### The heal's end

A seed settles once every server is up with nothing under way (inputs, hand-offs, flushes, restores, turns), each group's copies have applied the same last index, and each group has a copy that leads and has applied every entry its log holds. The last part matters: a restarted copy knows only the commit index its last flushed hard state held. A write past it, though told `done`, applies only once a leader commits an entry of its own term.

#### The fault seed

`world/replay.ts --fault` makes one batch go bad on one server's disk: the first that a restore applies and that no earlier input handed that server. (A row an earlier life read whole would fault in that life's replay and not in its run.) The kernel must stop on that boot piece naming `batch-checksum.1`, and so must the replay of that server's last tape. Every other server replays the same.

#### The kept lines

A change that moves the world's draws or bytes moves these. The commit that makes them again gives the reason.

- Seed 1's lines, in `crates/sim/tests/full_world.rs`. The WASM compare builds both its sides from the same code, so it cannot see such a change.
- `world/sweep/`: 13 configurations, seeds 1 to 1,000, and `one/` for one kernel thread. `world/sweep.ts --kept` holds a run to them.
- `world/seeds/fault/base-1`, made again by `node world/replay.ts --fault --keep world/seeds/fault`.

#### Node's own tests

The kernel's tests of Node need no world. One harness, `crates/kernel/tests/common/peers.rs`, plays the peers by hand. Raft's tick and the pings are dialled past any row's clock, so nothing comes but by a row's own messages.

### 5.2 Real processes

On real temporary dirs and loopback sockets, no time judged:

| Test | What it holds |
|---|---|
| `io/tests/three.rs` | three `bare` servers and `load`: the leader killed by `SIGKILL` at 20 seeded moments; the group goes on, the killed server catches up, the logs are equal and hold every answered write exactly once; and the one duty's plant (4) |
| `io/tests/crash.rs` | a child writing the journal, killed at seeded moments: boot loses no row a mark covered |
| `io/tests/procs.rs`, `races.rs` | the dir's lock: a killed holder, a zombie, races for a stale lock |
| `io/tests/recorder.rs`, `lines.rs` | real tapes replay the same, after a kernel fault too (2.9) |
| `io/tests/shared.rs` | servers of different thread counts in one cluster (2.15) |
| `server/test/addon.test.ts`, `live.test.ts`; `examples/all.ts` | the addon, a live client, the examples (2.8, 2.12) |

Not built yet: a nightly job (6).

### 5.3 Event tables

`io`'s rows live in `io/tests/common/`, so `plants.rs` runs the same rows with a rule off.

| Table | Rows | What they cover |
|---|---|---|
| lease | `rows.rs` | each state a lock or a marker can be in, against what a starting process does; the open's steps after the lock |
| journal, boot | `jrows.rs` | rounds, a segment's switch, short writes, failed flushes, a full disk; torn ends, bad rows, cut rows, other versions, zombie rows; a power cut at every disk call |
| links | `lrows.rs` | one link's bytes cut anywhere, caps, checksums, `HELLO`s, asks; on sockets, dials, closes, silence, back-pressure |
| a server's threads | `srows.rs`, `grows.rs`, `calls.rs` | long steps, routing, late threads, clean stops, the line's calls, the lapse's two phases (2.15) |
| the tape writer | `io/tests/tape.rs` | files, rolling, the window, a stalled or failed writer (2.9) |
| the raft door | `kernel/tests/raft_door.rs` | Node with its own Raft, by its frames, rows and answers: what asks a flush, what waits for the mark, read-backs, restores, transfers, pings (2.6) |
| threads, the hub | `kernel/tests/threads.rs`, `hub.rs` | hand-offs between one server's Nodes, the merge of their takes (2.15) |

`io`'s rows run on `FaultDisk` (`common/fault.rs`): the real disk with planted identities, pauses, failed calls, and a power cut that drops, and may tear, what was not flushed.

### 5.4 Gates

`node tools/gates.mjs` is the list. What its table does not say:

- **`io`'s bite and both crates' walls run inside `cargo test`**: `io/tests/plants.rs`, `io/tests/rules.rs` and `node/tests/rules.rs`. The last counts the addon's `unsafe` blocks and declared functions and holds them to 2.8's list (V5-58), so a new block changes that list first.
- **CP1 over Raft in Node** is the row `alloc`: a scan that lists each heap call of `src/consensus/` with its reason, and a run with whole batches through Raft whose buffers must not grow (2.6).
- **T4's bar is 85 %** of a page's switched ids caught when off. `plants.rs` catches all of `io`'s; `node world/tally.ts` reads the kernel's, the server's, the client's, the deriver's and the recorder's.
- **By hand, not in the table:** the sweep of 1,000 seeds, the whole `world/tally.ts` (nightly runs two parts of it), the TLA+ models and the timed pins (5.5): at a slice's end, and when a change moves what they read.
- **At a slice's end** a review counts the stand-ins left in product code, which must be none, and checks that a test meets each refusal of 2.14 by name.

### 5.5 Pins and the laptop's sheet

A **pin** is a timed or counted reading in a fixed frame. Timed bars are judged only on the owner's laptop, when it is on and idle (V5-47); any reading on the cloud box is provisional (V5-41). A frame, its bar and the rule that reads it are written before the first run and never move after one. A judged miss goes to the owner as a card; nothing is loosened. A miss of PERF-08 or of PERF-09's per-process half is slice 1's kill line (BUILD 3.4). It still judges slice 1, but no longer holds the later slices' code (V5-68).

#### Where, and when the laptop counts as idle

WSL2, Ubuntu 24.04, on mains power, nothing else open. Dirs and `fio`'s files sit on WSL2's own ext4 disk, never under `/mnt/`, which reaches Windows's disk through a file share. The owner runs `sh perf/laptop/run.sh setup`, then `part1`, then `part2`, or one step by name ([README](../perf/laptop/README.md)). `CLOUD=1` is a dry run elsewhere, never read as the laptop's.

- **The full check**, before each timed run and after a `sync`: twelve samples 5 s apart, WSL2's 1-minute load under 0.5 and Windows's processor time under 10 % in each, on mains power before and after. A busy sample starts the minute again; after ten minutes the step stops. WSL2's load does not see Windows. P4's many short runs take a quicker check, since a busy laptop cannot turn P4's miss into a pass. The floors never do: a busy laptop raises C and so loosens PERF-08's bar.
- **The clock.** The steady and wall clocks are read against `CLOCK_MONOTONIC_RAW` over each check, between a series' runs and each step. Off by more than 0.1 % of the span, or 0.1 s when that is more, stops the step and nothing it wrote is read. WSL2's clock has run 10 % fast, and Windows's time service steps it back about 3.3 s about every nine hours; a step stopped so is run again.

A finished step leaves a done mark and is skipped; remove the mark to read it again.

#### Part 1: the floors and the rivals

It ends before any part 2 pin starts.
- **C**, the floor PERF-08's bar stands on: the p99 of `fdatasync` in `fio`'s `fsync-3w-4k` (three jobs, a 4 GB file each, 4 KiB writes, 60 s; three servers on one laptop share one disk) plus the p99 of a 1 KiB loopback round trip in Rust (10 s), each the median of three. On the laptop C = 8.971 ms.
- **The rivals**, recorded, never judged: Redis, NATS, Kafka and etcd, each alone, by its experiment's own scripts from the `design` branch. `sh perf/laptop/check.sh` holds each copy to its source.

**The laptop's disk has two speeds.** Under steady flushing it falls to about a third within a minute and comes back after ten idle minutes. C's p99 already sits among the slow flushes, but PERF-08 held at the fast speed. The step `disk` records this; it is no bar.

#### Part 2: the pins

What the server pins share: three `bare` servers on loopback, both groups' leaders on server 1, the recorder on, whole-row sets of 100-byte values, each row in a partition of its own over both groups. Three runs; the middle is the reading. A command with no path is a pin of `sh perf/pins/run.sh`, or for the addon's rows of `sh perf/addon/run.sh`. **PERF-08, PERF-09, PERF-11 and P4 are read on shared threads (V5-71) with the held seal (V5-82), the take made ahead (V5-85), delivery's three steps (V5-91) and 5 ms wait (V5-92), and the smaller tape (V5-98)**, at `8f555bb8`; the per-writer half and the kernel step at `3cb44d19`; every other reading is of a server with one kernel thread.

| Pin | Frame | Bar | Command | Laptop |
|---|---|---|---|---|
| **PERF-08** | One session, one write in flight; after each answer the next waits for the next 1 ms mark. 100,000 rows, all written once first, drawn at random. 5 s of warm-up, 60 s timed, from server 1's link thread reading the ask to its writing the answer | p99 within C + 0.5 ms (REQUIREMENTS) | `perf08` | p99 4.228 ms against 9.471: holds |
| Commit latency under load | PERF-08's rows and timing; 64 sessions, 782 writes a second each, up to 256 in flight | recorded | `perf08-load` | p50 6.3, p99 51.5 ms |
| **PERF-09** | 64 sessions, each keeping 256 asks in flight, at most 64 a frame. 1,000,000 rows, written once first. 15 s; answered writes of seconds 3 to 13. If the wire holds a session under 256, connections are added until 16,384 are in flight | 500,000 a second (a SHOULD, held as the stop line) | `perf09` | 445,096: misses |
| PERF-09, per writer | One session, 4,096 in flight, the same rows | 2M, recorded | `perf09-writer` | 277,002 |
| **PERF-11** | 64 links to server 2, a follower, each a state-mode `SUB` of each group. One writer to server 1 at 20,000 a second over 100,000 rows, not filled. Deliveries of seconds 3 to 13 over the CPU seconds of all server 2's threads | 3M a core-second (REQUIREMENTS) | `perf11` | 1,137,041: misses |
| **No lock, no wait** | Every run's `stopped` lines: a kernel thread's waits outside its one park (2.1), and its wakes more than 10 ms late; pauses recorded | 0 blocks | none of its own | 0 blocks, 0 pauses: holds |
| RT1 | PERF-08 with the recorder on, off, on, off | recorded, no bar (V5-63) | `rt1` | on less off: p99 −0.59 ms, so no cost seen; the disk slowed during it |
| TLS both ways | PERF-08 and PERF-11, plain and under `tls-timing` (2.11) | advice | `tls` | PERF-08 the same; PERF-11 about 5 % less |
| **P4's batch line** | The rows on the addon (below): the main thread's time a turn, the wake counted, p99; plain, 10 % method calls, a running sum | 0.3 ms (V5-42) | `p4-real` | 0.252, 1.0245, 1.394 ms; pooled, the plain case holds (0.25), the others miss |
| The kernel step at p99 | The plain case's load while the main thread passes over every row, and while pictures of a million rows go to a watcher one after another | recorded until P7 sets PERF-08's split | `kernel-step` | 0.298 and 0.368 ms |
| The line, counted | The plain case: a wake at most a step, no take after one that left nothing, and with nothing listening a notice of only flags, place and version | counted | `line` | 0.0027 turns a write; 0 and 0 |
| Reads | 100,000 drawn rows of a million, each once, nothing else running: by key, by number, through `data`, and from a plain object source | recorded | `reads` | 3.5, 3.2, 3.7 and 0.15 µs |
| **TEST-01** | `node world/run.ts --config solo --seeds 1..200`, alone; also `--every off`, `base`, and the first world as three one-seed runs | 200 seeds in 1 s, p99 5 ms a seed (V5-31) | laptop step `test01` | 11.8 s and 93.7 ms: misses |
| **E-62** | A version's text made and read, at epoch 0 and raised; the worst line | 50 ns ([client 5.5](../client/DESIGN.md)) | `client/bench/version-text.ts` | 61.4 ns: misses |
| **PK1, PK2** | The kernel's step against best's: [kernel 5.6](../crates/kernel/DESIGN.md). As built and with link-time optimisation, three runs each, both must hold | 1.8 times at 1, 8 and 64 writers (V5-47, V5-48) | `perf/kernel-vs-best/run.sh` | PK1 2.49 to 3.46, PK2 2.94 to 4.03: over |
| **PK3 to PK6** | The same script | 2.437, 4.278, 32.2 ns, 1.268 (V5-48) | the same | 2.80 and 1.39 over (PK3, PK6); 4.02 and 25.6 ns hold (PK4, PK5) |
| RT2 | Three servers for 24 h at 1,000 writes a second, and 10 minutes at 50,000: the recorder's share of a core, its bytes a day | recorded | Not built yet | |

The readings on shared threads, beside the build before them and one kernel thread, are in [2026-12-23](../perf/laptop/results/2026-12-23/README.md); [STATUS](../STATUS.md) lists the others.

#### The server pins

`sh perf/pins/run.sh <pin>` runs one pin on any box; its head lists its settings. `PINS_SHORT=1` checks the runner and is never a reading. How a run is read is stricter than its frame, never looser:
- **A run is no pass** when its tape lost a byte, since it did not time the recorder as it ships. For PERF-11, also when the writer answered under 19,000 a second, a watcher saw an `END`, a link broke, or server 2 built more parts than batches ("encoded once", from its `flow` line).
- **An ask's time** runs from cutting the frame that holds it to the socket taking the last byte of its answer's frame. Only asks read after `bare` has printed `timing`, and answered `done`, are timed; refused ones are counted apart.
- **PERF-11's watchers start before the first write**, so their pictures are empty and every row arrives in a `DELTA`. They record the deliveries' ages from second 3: their clock less each run's writer time, which lags by up to a tick.

#### The rows on the addon

`sh perf/addon/run.sh <row>`: three real servers through the package's entry, on an addon built with the cargo feature `pins`, which `tools/pack.mjs` refuses to pack. Each run fills a million rows in a first life and times in a second life on the same dirs, so server 1's report never holds the fill. The load is 60 s at 50,000 writes a second from 8 sessions, 256 in flight each.

**The window** is a step of the main thread that turns, start to end, seen through `watchSteps`. **With the wake counted** adds the event loop's busy time since the step before, less any collection pause. The reading is the p99 of three runs' windows pooled, in 0.5 µs buckets. It is no pass if the sessions answered under 95 % of their rate, a stop was not clean, a server blocked, tape bytes were lost, or no step turned. The calls run a method that sets its own row; the running sum is `data`'s own `sum`, connected before the timed part.

#### PERF-09's look

This finds where a server's time goes when a pin misses. `PINS_METER=1` on `perf09`, `perf09-writer` or `perf11` turns on `bare`'s meter (`io::meter`) and reads every thread from `/proc` at seconds 3 and 13. `PINS_KEEP=<dir>` keeps the files, and `perf/pins/look.py` reads them.
1. *A thread is the cause* when it had work for at least 90 % of the window: for a kernel thread its steps and their effects by the meter, for any other its time on a processor plus its time waiting for one.
2. *If none is,* look at the waits in turn: the journal's writes and flushes (90 %), a follower's busiest thread by rule 1, then the box (95 % busy, with the thread waiting over 10 %).
3. *Work a write* is a kernel thread's time on a processor less its spin, over the writes answered. A piece with 5 % or more of the work is a candidate for a cut.
4. *The shape is the cause* when the most every candidate could save is less than the miss, 1 − reading / bar. Then no cut is built, and the change of shape goes to the owner.

On the laptop it named server 1's one kernel thread, at 3.6 to 3.9 µs a write, and by rule 4 the shape; the answer is several kernel threads (V5-71).

**A cut at a server pin is kept only if all hold:** three runs of the cut and three of its base, in turn, with each of the cut's better than each of the base's; every other judged pin it reaches has a middle no worse than its base's worst; every gate is green and no seed line moves without its reason written; no owner's item moves (V5-40). A void run voids the reading and is not made again. A cut that fails is taken out.

#### Turns of builds and thread settings

`sh perf/pins/turns.sh <out> <pin> <form>...` runs a pin, or `addon:<row>`, in rounds, each from the next form: `base` (a build `perf/pins/keep.sh` kept, of this tree or a commit, named by `TURNS_BASE`), `kept-<c>` (another, in `TURNS_KEPT`), `one`, `group`, `shared` or `tree`, each with `+meter` if wanted, or `+own`, the measured server alone on half the processors. Only the server or its dials differ, never `load`, the TypeScript or the cargo profile (release). A build's folder may hold `dials`, one line: that form's `PINS_DIALS` (the addon's `ADDON_DIALS`). A form holds against the base of its kind (with `TURNS_CHAIN=1`, the form before it, so one sitting judges each step of a round) when its middle is no worse than the base's worst; a void run, as `turns.py` calls one, leaves its form unjudged on that row, and no run replaces it. Each pin's own bar is read too (P4's pooled). A run whose servers' `node-<E>-<k>` files name another thread setting than the one asked ends `FAIL`.

With `one+meter` and `group+meter` or `shared+meter` it also says whether the work split, on each server: (a) each of the pin's two group threads (under `shared`, those `bare`'s `seats` line names) applies 35 to 65 % of the records; (b) the busiest kernel thread's work a write is at most 60 % of `one`'s; (c) the kernel threads' summed work, empty ones too, is at most 1.3 times `one`'s. The comparison behind V5-71 is in [perf/threads](../perf/threads/RESULTS.md).

#### The dials

The dials' values stand where they act (2.1 to 2.9). Each keeps its first value, provisional. No row has reached a cap, so the caps cost no time and only bound memory or disk. The ticks, pings, redial and lease set how fast a failure is found, not speed; a shorter lease would make a paused holder's takeover likelier.

Three dials can move a row that misses, and `sh perf/dials/run.sh threads|ready|spin` reads them: the link threads (2 in the code, then 1 and 4) on PERF-09 and PERF-11; `committed_per_ready` (64 KiB, then 16 KiB and 1 MiB) on PERF-09; the kernel thread's spin and the wake's window, `spin=` and `wake=` in µs (`FERO_BARE_DIALS`, the addon's `FERO_PINS_DIALS`; 50 and 500, then 0 and 0, then 500 and 500) on P4's plain case, PERF-08 and PERF-11. Three rounds, each value once a round. **The rule:** a value replaces the code's only if, on one row, each of its runs beats each of the code's, and on the other rows its middle is no worse than the code's worst. On P4 and PERF-08 lower is better, and a value's middle p50 must be no higher than the code's highest. Of two that pass, the higher PERF-09 wins; for the spin, the lower P4. One run that is no pass voids the dial's reading; the code's value stands. None has moved: on shared threads `threads` read void, and the spin's other values lost by the rule ([2026-12-23](../perf/laptop/results/2026-12-23/README.md)). A gain on PERF-11 may be larger batches, not cheaper delivery, so the judge shows them beside it.

#### What is owed

- **PERF-09 on shared threads** (V5-79): its round's one cut (2.2) lifts it 28 %, and the smaller tape 11 % more, both kept against the rule (V5-82, V5-98). The disk its servers share is its next limit ([probes/disk](../probes/disk/README.md)).
- **PERF-11's round** (V5-63): every link gets a frame a batch, so the ratio follows the writes a batch, and socket writes, one a frame, take about 40 % of server 2's time. Two cuts at a frame's work read no better. Delivery's three steps ([client DESIGN](../client/DESIGN.md) 2.10) took PERF-11 from 611,556 to 837,694 on the laptop (V5-91), and a 5 ms wait before a delivery to 1,154,120 (V5-92; [2026-12-27](../perf/laptop/results/2026-12-27/README.md)).
- **P4's round** (V5-63): takes filled 89 % of the main thread's windows, each waiting for its threads to be scheduled. Its cut, the take made ahead (2.15), read the plain case from 0.8235 to 0.3005 ms on the laptop, each run better, but PERF-11 5 % lower at smaller batches; V5-85 keeps it against the rule ([2026-12-25](../perf/laptop/results/2026-12-25/README.md)).
- **Later** (V5-63): PK1, PK2, PK3 and PK6 by the first release; TEST-01 when its time slows the build. E-62's cut round kept nothing.

### 5.6 The codec guard

`fold-all.1` says a server's apply, in Rust and into bytes, and a client's fold, through `data`'s `lane()` and into objects, give the same row. The guard puts the same committed records through both and compares the rows after each batch. `node world/guard.ts` ends `ok codec guard: ...`. It is green, since `shape-rule.2` refuses the writes below an array, a text or a number that the two sides read differently (V5-59).

- **The Rust half**, `crates/codec-guard`, never ships. A leader judges each drawn ask and applies each batch from its tail rows; a follower applies the same batch from its bytes. So both sides see only what a judge logs.
- **The Node half**, `world/guard.ts`, reads each batch strictly with the client's codec and folds it by `client/src/fold.ts`, one `lane()` call a batch. It needs `data` linked.

#### The draw

Seeds 1 to 200, each 8 rows of one text step and 50 batches of 1 to 12 asks: whole-row sets, field writes, field removes and whole-row removes. It holds what is likeliest to split: arrays, texts at a row's root, bytes, undefined, -0, NaN, a character past U+FFFF, and paths by index, `length` and every inherited name (NOTES 50). `draw.rs` holds the weights. The draw may grow and never shrink, and nothing is left out because it splits.

Not drawn: an insert, which the judge does not take; a write's own guard (`if`), which only decides whether it is taken; and a number step, which a client never writes. Not drawn yet: slice 4's ops, merges, room writes and expiries.

#### What counts as the same

1. The leader's rows and the follower's are equal: key, version and bytes.
2. The leader's rows are a plain fold's, by `wire::edit`. A red here is the guard's bug or the kernel's.
3. Every batch and every row reads strictly with the client's codec.
4. The client holds the same keys, and each row is the same value: the same kinds, the same own keys in the same order, the same lengths, scalars the same by `Object.is`.
5. Each row's version is the same number in the kernel and in `data`'s version column.

#### A split and its class

A row is split from the batch where 4 or 5 first fails until both hold again. Its class (below an array, a prototype's name, other) comes from the records on the row in that batch. It says where to look; it never makes a split green.

`--plants` switches `fold-all.1` off in the kernel, then in the client. Each must give more reds, or more splits of class other, than the run without it.

## 6. Order of work

What this page designs is built, but for:

- **The last check of the shared kernel threads** (2.15): the 1,000-seed sweep under `one` and `group` against the kept lines, and `kernel-vs-best` on the wire and the kernel as they stand.
- **The cut rounds owed**, as 5.5's "What is owed" says. Each miss closes with its cut round and a laptop reading that holds. P4's round is next.
- **RT2**, the 24-hour run (5.5). It also reads what a long life holds of lapses ([server/DESIGN.md](../server/DESIGN.md) 7.2).
- **A nightly job** (BUILD 4.2): ASan and TSan over `io` and `node` (5.2), and a look for known faults in the versions [crates.json](crates.json) lists (V5-58).
- **P7**, the floors on three separate disks, before the first release (V5-47). It sets how PERF-08's 0.5 ms splits between Rust and the main thread ([NOTES](NOTES.md) 48).
- **`world.5`**, `ctx.now()` and `ctx.id()`: a slice-1 rule with no code. [SURFACE](SURFACE.md) 2.7 designs it and its step A9 builds it.

Two things stand in for a later slice's, by the owner's leave (V5-61):

- **`#sessions` is opened by the shell's start** (`server/shell.ts`), not by the first server that needs it (`system-resources.1`). Ends with founding ([HEAL](HEAL.md) 2.3).
- **The notices the main thread has not taken have no bound** (2.8). Ends with `row-store.8` (HEAL 2.16).

## 7. Risks, open points and owner points

### 7.1 Risks

- **1. P4's batch line.** Every line call hops to the kernel threads and back, and may wait for a step (2.8). The real server misses the line on the laptop (5.5). If the cuts do not close it, the ways left are 2.8's two (V5-58).
- **2. PERF-09 on one laptop.** Three servers and the load share one machine's cores, so the leader may not have the cores it would have alone. With several kernel threads a server, the followers' threads or the link threads may bind next.
- **3. The laptop's disk and clock.** A flush in WSL2 goes through Windows's disk layer, whose speed falls under steady flushing, and the clock is not always true (5.5). PERF-08's bar is set from floors read in the same session, which bounds the harm.
- **4. A wiped dir.** A server whose dir is wiped by hand comes back under its old peer id with an empty log, and could vote again in a term it voted in. Never wipe one server's dir alone. Ends when the dir's disk id is part of the peer id (HEAL 2.1, 2.5).
- **5. Nothing cuts the journal.** Boot's time, the retired folders and the disk used all grow with the log (1.3, 2.5). Ends with snapshots and the trim (HEAL 2.10).
- **7. A voter far behind.** While it catches up by read-backs, its whole gap can sit in the leader's memory at once, past `memory_cap` (2.6). etcd's tests have no storage that lowers its floor again, so only `raft_door.rs` and the world's `durable` monitor hold that path.
- **9. An external buffer refused.** The take room is read through an external `ArrayBuffer` over Rust's memory. A V8 built with its memory sandbox refuses one. Then `room()` gives `null` and every take is copied, which adds to its time. The sandbox is off in the Node 22 and Node 26 releases the packed install was tested on.

### 7.2 Open points (the builder's)

- **A frame's buffer is made afresh.** Each step Node starts a new buffer for each link's frame, and the kernel thread gives it to the link thread, which never hands it back. In the three-server count that is about 36 heap calls a step that no batch asks for (2.6). Closes with a cut that keeps the buffers, judged by the cut rule in 5.5, or with its reading.
- **A power cut can taint a copy that lost nothing** (2.5). A hole of zeros in the unflushed tail, with whole rows after it, reads as damage. On a machine that runs all three servers, one cut can do it to more than one copy. Repair does not mend it, since the hole is in rows no flush covered (HEAL 2.12). Closes if the owner lets a tainted copy come back as a new one (HEAL 7.3 item 10).
- **A half-open client link** stays open until a write to it fails, since a client sends no `PING` (2.7). The silence rules `link-pings.2` and `.3` are for machines. Closes with a client that pings, on the client's page.
- **A call forwarded through a server that stops ends `unknown`**, though it may have run (`route-forward.3`), and a call is never sent again (`stream-numbers.14`). A write goes again by its number, so it does not meet this. Closes with the drain (HEAL 2.7), whose kernel half Node does not call yet.
- **A row too large for the take room** (2.8). A notice whose row does not fit in 1 MiB is a kernel fault, and stops every server that listens to the resource. Closes when a take can say its room is too small ([server/DESIGN.md](../server/DESIGN.md) 7.2; [SHAPES](SHAPES.md) question 27).
- **A lie named late in the world** (5.1). With `writer-judging.10` off, a write told `done` and then lost shows as a client that never settles. A check that a `gap` answer never names a number the client was told `done` would name it where it happens. Closes with that check.
- **A fault while Node is made has no test** (2.9). It is caught and stops the server. Closes with a row in `crates/io/tests/recorder.rs`.
- **A push under TLS has no test** (2.11). In the TLS test build nothing holds the push a link makes when its socket can take bytes and nothing is queued. The shipped build has no such push. Closes with a row whose reader leaves the connection holding bytes with nothing queued, or when slice 7 builds TLS.

2.15 lists its own at its end.

### 7.3 Owner points

One is open, and 2.15 holds it: what the viewer's check takes when a killed leader's tape holds no seal of its term. Items 1 to 22 are answered (V5-47, V5-58 to V5-63, V5-67, V5-71, V5-79, V5-82).

One open owner point of [HEAL.md](HEAL.md) 7.3 changes what this page says: item 10, a tainted copy that heals in place of a broken table (2.5, 2.14).
