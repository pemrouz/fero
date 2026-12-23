# sim

The simulation executive. It runs servers that are not real, on a schedule a
seed fixes. The same seed gives the same run, byte for byte, on every machine.

It is built twice from one source. Built native, it runs with no Node: see
[sim-run](../sim-run). Built as WASM, it runs under Node with one hook into
JavaScript: see [wasm](../wasm). Probe P2 checks that the two builds give the
same bytes: [probes/p2](../../probes/p2/README.md).

## Five parts

| Part | Files | What it holds |
|---|---|---|
| The executive | `rng.rs`, `exec.rs`, `net.rs`, `trace.rs`, `num.rs` | The seeded generator, the clock in ticks, the order of steps, crashes, the fake network, the trace hash. It knows nothing about Raft. |
| The probe P2 world | `p2.rs`, `payload.rs` | Three servers, two Raft groups, each replica the ported `raft::RawNode` on a memory disk; the monitors; the probe's payload bytes. |
| The leader-path world | `lead.rs`, `lead_path.rs`, `lead_plain.rs`, `lead_plain_shapes.rs`, `lead_monitor.rs`, `lead_client.rs`, `lead_script.rs` | The model study [models/leader-path](../../models/leader-path/README.md). Three servers, two groups and three clients on the fake network, with Raft's proposal forwarding off. Each copy runs a **path** through one trait, so the kernel's own store can take the model's place: places, an overlay, log-end layers, the judge's parts. A **plain model** decides the same things another way and shares no code with the path: for each judgement it builds the judging copy's log end from that copy's own log. Monitors compare the two at each judgement, append, gain, answer and apply. A path says which bytes it writes in the log, `Path::BYTES`: the model's own form (`Bytes::Model`, the default, which the model's path writes) or SHAPES's (`Bytes::Shapes`, for the kernel's path). The world builds its plain model with the same, so the `append` monitor compares each batch byte for byte. In SHAPES's form the plain model writes through its own SHAPES codec, `lead_plain_shapes.rs`, which shares no code with the `wire` crate: a batch's whole head, with the term the copy leads in and the offset of its first record (a group's offsets count from 1), then its CRC; a row's key shows as SHAPES's row-key list. The codec is a test oracle, never shipped. Planted mistakes are runtime switches named by the page's ids. A **stand-in main thread** on each server does what JavaScript does there: it takes, reads rows as of its last take, listens, and runs the nine handlers, whose writes to their own group come down later as hand-ins. A server's own session sends an ask to a group its server leads straight to that kernel, with no deadline; any other ask goes over the network with a client's deadlines. A client's ask has one deadline, its timeout counted from when it was made (`error-shape.3`); a copy sent again never moves it, so a call refused `gap` or `retry` again and again is told `unknown` at that deadline (a server's own session counts from its first copy sent over the network). A write once sent is sent again in the background until it has a definite answer. A relay waits for a call's answer for a call timeout of the configuration, drawn from the same range as a client's, counted from the copy it holds. A copy of a call whose run is live waits for that run's answer (the table of running calls). Built: all eight configurations, the 21 scripted scenarios (`lead_script.rs`, which runs on either path, `P: Path + Plantable`, since step B7 of the kernel's build), and 37 plants (the page's, but for those of the forms that hold, and s11, which applies to no option since models/call-stream did not show the cancel rule needed; s03 and s04 have their K-b forms too); the stream options K-a with C0 and with C1, K-a-gap with C0, and K-b-gap with C0, for every run (K-b-gap's take logs no record, and the call's end record holds its number). Counters of the page's coverage minima count asks made, not copies sent. A seed ends with a heal: every link heals, every server restarts, and the seed has at most `heal_ticks` calm ticks (the page's 200) to settle before the `finish` monitor fires; sim-run's `--heal` sets that dial for a recorded run. A configuration's `writes_only` switch runs the page's writes-only reading: each call a client draws is made a whole-row set on the key it was aimed at, and server code makes no asks; a client still makes every draw, and server code draws as it does in the heal, so a seed changes only where it drew a call. |
| The kernel's side | `lead_kernel.rs`, `kernel_events.rs` | The [kernel](../kernel/README.md) run in the leader-path world, and alone. `KernelPath` is the kernel's path: it drives one `kernel::Group` through its door, `Group::step` (since SR2b `Group::step_held`, with the batches it holds sealed and not yet applied, so the judge's walk reads them), and reads its views, so the same seeds, configurations, monitors and plain model run against the kernel (`--path kernel` in [sim-run](../sim-run/README.md)'s lead modes). Its own work is only to turn the world's types into the kernel's and back: an ask's write into SHAPES 7.5's bytes, read back strictly with `wire`; a reply token from the world's names for where the answer goes; the kernel's answers, judgements, notices and view items into the world's. It writes SHAPES's bytes (`Bytes::Shapes`), and arms the rule switch before each call. After each step it checks that the kernel filled only the parts of the effects that call hands on to the world (answers only where the call has an `out`, a batch only at a seal, notices and calls only at a take, a count of notices only at an apply, which answers are handed-in writes' only at a hand-in, a commit, a loss and a drop, and which are calls' at their end only at a hand-in and a commit), and stops the run by name otherwise, so nothing is dropped unseen. The event tables drive a group alone, with no Raft and no world: one table per event of the page, inputs and the facts expected after each. Built (step B1 of the kernel's build): the adapter, for `kag-c0` only. One function gives each input's mask of the effects, and a test pins every call's. Since step B4 the kernel applies committed entries from their own bytes, checking the batch's checksum itself, so the adapter checks none. Since step B5 it judges asks too: the adapter hands on the answers that go at once, and `KernelPath::open` and `KernelPath::waiting` show the open batch and the answers that wait on it. Since step B6 it seals, appends and commits through the door, and the kernel applies its own batches from its tail rows: the adapter takes each sealed batch out by swap and leaves a buffer there for the next seal, as the kernel's design says (2.4), and a first leader gains its term on a new copy. Since step B7 a gain folds the log's tail past the applied state into the log end, a loss lets every answer waiting go `unknown` and puts the log end back to the applied state, a drop answers `moved` or `no-leader` and builds the log end again without the batch dropped, and a cut changes nothing in the kernel. Since step B8 the stand-in main thread's take hands the world each window's notices, with their rows' bytes while something listens, and its reads between takes show the rows as the last take left them, so a writes-only seed runs whole on the kernel's path. Since step D1 it judges a call too, by the kernel's own input for one: a step's asks go in as runs of writes with each call between them, in arrival order, and a take hands the world each call the kernel hands up, with the ask the adapter kept for it by its reply token. Since step D2 a hand-in goes down too, as SHAPES 10.2's bytes written with `wire`'s writers. A call's token holds a link of the adapter's own, since the kernel finds a hand-in's call by its token's link and ask number and the world's endpoint and count are not one ask's alone; the adapter keeps, under the model's name for a call, the token of the call the kernel took last, and a hand-in for a name it never took goes down with a token no call has. A number in a run is the model's count and one, and the model's throw goes down as outcome 2 with `threw` and a reason of undefined. The kernel names each answer to a handed-in write with its number, and the adapter sends it to the stand-in on its server, in the stand-in's session, under the model's count; it names each call's answer at its end with its value, which the adapter reads back with `wire` for a call that is done. The world's resource id (`lead::RESOURCE`) is not all zero from this step: the zero id with group 0 is group "none", which takes no hand-in; the plain model writes the same id on its own. A seed or a script with a call now runs past its hand-ins and stops at the `judge` monitor on an ask behind a live call, which the plain model refuses `retry` and the kernel takes until step D3. Since step D3 the kernel refuses it `retry` too (`stream-numbers.16`), so a seed and a script with calls run whole on the kernel's path. `new_copy` takes the control `ka-c0` beside `kag-c0` from that step: a copy under it switches `stream-numbers.16` off (`CONTROL_OFF`) at each call it makes, stays so with no plant, and refuses a kernel plant by name, since the switch holds one rule id. Since step B9 the kernel's plants run: `KERNEL_PLANTS`, in `lead.rs` beside `PLANTS`, holds one row for each rule id the kernel can switch off at stage B (the kernel's design, 4.1; 28 then, 29 since `shape-rule.3`), with the page's plants it carries, its configurations and scripts, its monitors, and the other catches the design's table names, a kernel fault whose panic names an id and `row-store.2`'s minimum. The world carries the id as a plant, `Plant::RuleOff(id)`: the world, the clients and the plain model read it as no plant, `KernelPath` switches the id off at each call it makes into the kernel, and each path refuses the other's plants by name, so no run passes with a plant its path never planted. sim-run's `lead-plants --path kernel` runs the rows. Since step D4 a second table, `KERNEL_PLANTS_CALLS`, holds the 33 rows of the page's record with calls (the design's 4.2): stage B's 29, three of them joined with the row of the page plant they gain with calls (`stream-numbers.5` with s03, `stream-numbers.8` with s10's own script, `writer-judging.10` with s15), then stage D's four ids (`stream-numbers.12`, `.13`, `writer-judging.9`, `stream-numbers.16`); `KERNEL_PLANTS` stays the writes-only reading's. Three of the page's plants switch nothing in the kernel, the client's s01 and s02 and the world's s13 (`KERNEL_WORLD_PLANTS`): since step D4 `KernelPath` takes those three as no switch, with every rule on, or under the control with the control's rule still off, and still refuses every other plant of the page by name. The world counts, in each seed, the call asks a leader's copy judged a repeat (`LeadWorld::call_repeats`), which the kernel's record must read as 0; it is no field of the counters, whose print is one of the model's lines. Thirty-seven event tables so far: E2's asks and E4's judge (step B5); E5's seal, E6's commit and E7's apply from the judge's tail rows (step B6); E7's apply from the log's bytes and E11's follower (step B4), whose batches the tables write by hand with `wire`; and E12's, a restart's new copy, which holds no row, only a sequence of 0 for each slot and a writer time of 0. Since stage M's M2 and M3, seven more hold the deriver's design's kernel rows (server/derive/DESIGN.md 5.4), named KM1 to KM7 so they do not clash with the leader-path page's M1 to M7; KM3, a marked write's refusal on its first send, came with `srchi-marks.6`. E2's checks that asks given in one step are judged as if given one at a time, with one key index probe and one stream table probe for each ask, a new key judged again after its take in the same step too (CP3). E4's runs the judge's order through: a take, a repeat, a gap, a stale guard first sent and resent, a field write to a row not there, a remove of nothing and a floor that drops a kept answer, then seals, appends and commits the open batch and applies it from its tail rows (by hand until step B6): each new key moves to its place, each number is noted, and the judge then reads the log end, not the applied state. Then it applies part of what it judged: a place keeps a log end past its record, and a key leaving the overlay takes the overlay's facts. E7's and E11's check the notices made, the rows and their versions, refused edits, a long row, a removed row's place and its version, and that each place's log end stays its applied state. The adapter's notice says the row is removed only after a whole remove, never a field remove. E5's checks the sealed bytes against `wire`'s writers, writer time and the checksum; E6's the answers sent in the order judged at each commit, with rests on the open batch, on the newest batch not committed, or at once; E7's from tail rows that the rows, tables and notices are those the apply from bytes makes, an entry of another term applied from its bytes. Step B7 adds four: E5's drop, whose answers go `moved` with the server a transfer names or `no-leader`, and whose rebuilt log end is the one a gain with the same tail builds, so the judge takes the resent writes again and the leader's own batches still apply from tail rows; E8's gain with a tail to fold, which must give the old leader's log end, judgements and first batch, and keeps the log end through an apply; E9's loss, whose answers all go `unknown` in the order judged, whose log end goes back to the applied state with each place it writes counted against the tail rows (PK7), and after which another leader's entry applies from its bytes; and E10's cut. Step B8 adds E13's three: the take with nothing listening, which reads each notice's flags, row and version exactly, with no bytes and the arena empty (CP5), and a take of an empty window, which hands on nothing; the listener, which comes and goes at the next take, each notice then carrying its row's bytes, a long row's among them, unless the record left the row as it was or took it out; and the reads between takes, by key, by row number and in a pass, which show each row as the last take left it, a row changed twice in the window, taken out or made in it among them, and a row taken out in one window and made again in the next, which reads as not there until the take. Step D1 adds five for a call: E2's take, whose record must be `wire`'s bytes, with its judgement, its mark at the log end and after the apply, no answer and no notice, and which the next take hands up once; a copy of a taken call, a repeat that logs nothing and is told `skipped` once the take record has committed and not before; a call that meets `gap`, refused at once with nothing logged, kept or handed up; E5's drop, where the call whose take record the batch held, a waiting copy of it and a call taken in the open batch behind it each answer `unknown` and leave, while a write of that batch is refused `moved` and a call appended before stays; and E9's loss, where each running call answers `unknown` in the order taken, after the answers that waited, and a gain after it folds the take record and makes no running call. Step D2 adds six for a hand-in, each written as SHAPES 10.2's bytes with `wire`'s writers: E3's hand-in that goes on and one that ends, whose handed-in writes are judged with only the guard they carry, logged in the slot leader's own stream as `wire`'s bytes and answered at their commit with the call's token and their numbers in the run, and whose call is answered after its newest record commits, with its return value; the end alone, answered at once when the take record has committed, and else at the commit that reaches it, two calls in the order taken; a throw, whose earlier writes stay and whose code and reason come back as given; the late hand-ins, of no running call, of a call answered, and of a call of an earlier term, each change `unknown` at once and nothing logged; E5's drop, where a handed-in write in the batch dropped or behind it is `unknown` and never `moved`, its call `unknown` after it, while a call whose write was appended before keeps waiting for its commit; and E9's loss, where each handed-in write that waited is `unknown`, then each running call, an ended one with no value, and the next gain folds the own stream's record. Step D3 adds four for `retry` behind a live call: the rule (E2, E3), where a writer's write and call behind its own live call are refused at once, to their own tokens, a copy is refused again, another writer's write and a nested ask of the run are taken, the refusal holds through the take record's commit and through a hand-in that goes on, and stops at the handler's end, before the call's answer leaves; the partitions (E2), where a write to another partition of the call's slot and one to another slot are taken, two runs of one writer hold two partitions of one slot, a text step and a number step of the same byte are two names, and an end frees its own partition alone; E5's drop, where the run whose take record the batch held is gone, so its writer's write, sent again past the hole the call left, is taken, while a run appended before still refuses; and E9's loss, where the gain folds the take record and makes no run, so the write sent again is taken, and the rule holds for a call taken in the new term. Since the server's S6, its kernel half, E13's listener table also holds a row's bytes before and the rows a take gives to read again (SHAPES 10.6 field 5, 10.3 kind 8), in that table, so the tables stay 37; the adapter hands both on and checks them read, and the world's `mirror` holds each notice's bytes before to its own copy of the row and reads a take with rows to read again by a full pass. |

| The full-stack world | `full.rs`, `full_threads.rs`, `full_disk.rs`, `full_journal.rs`, `full_monitor.rs`, `full_lapse.rs`, `full_client.rs`, `full_trace.rs`, `replay.rs`, `replay_hub.rs` | The server's design's world ([server/DESIGN.md](../../server/DESIGN.md) 2.1, as built at S4a). Each server runs the kernel's `Node`, with its groups and `flow` (until H4c's step 4 on a Raft drive copied from `lead.rs`, `full_drive.rs`, which handed Node Raft's facts; now on Node's own Raft, below). The network carries Node's frames on links: a dial is place 0 of its dialer's direction, so an end sent before the dial lands waits behind it; the server dialed sends its `HELLO` first; frames reach their end in the order sent; a step's frames go before its closes; a crashed server's member links stay half open at the peer for 20 ticks. A server's `Tick`, its `Sent`s and the log feed from `Node::feeds()` are the world's; a life's start, a server's turn and the clients run outside (`Outside::Start`, `Turn`, `Deliver`, `ClientTick`), taken natively by the Rust driver and its scripted clients (`full_client.rs`), and under WASM by `world/run.ts` (since S4b), which runs the TypeScript client or, with `--clients rust`, these scripted clients as its stand-ins. The driver also takes writes a client outside it was told are `done` (`Driver::add_acked_bytes`) and the readers a runner outside it made (`Driver::set_reader_due`), for `finish`, and the world its heal's calm ticks (`FullWorld::set_heal_ticks`). The line's calls come in as their tape events' bytes. Each life has its own seed, Node and tape; the trap table names each tape and the room kept for the step under way; a crash leaves its row on the last life's tape with an empty room, and a restart points it at the new life's tape at once. A take or a read fills one buffer that only grows, and only the bytes filled are copied out. The monitors (`full_monitor.rs`): `frames` (one member hop, and a copy forwarded once), `world` (another project's `HELLO`, each `Sent` the bytes handed out, the log feed paced, each wake given its turn, a turn counted only by the first take after phase 8 gave it), `node-asks`, `leader` (Node's leader known against its Raft after each tick), the model's `raft`, `flow`, and since the server's S5b review `after-lapse`'s Node half (`full_lapse.rs`: no batch a server proposes holds a record of a session judged after its life applied the session's lapse, but its end, and every end names a session whose lapse the life applied), with the world's own `journal` (each pointer in the input Node takes names its batch's row) and its watch of local readers in log mode; `finish` at the end, which with readers on also holds the readers each server made, and fails a server whose readers fell due and were never made though a wake was owed a turn at or after that tick. Since the recorder's step R4 ([spec/RECORDER.md](../../spec/RECORDER.md) 5.1), the stand-in journal holds SHAPES 6.3's bytes, one segment a life (6.6's header, file kind 2) and one batch row a batch, and the trap table a fourth word a server, the address of the journal's cell (its bytes' address and length, set at every write); `FullWorld::set_every` sets the tapes' digest spacing, or tapes that record nothing; and `full_trace.rs` reads a server's tapes and journal whole and strictly with `wire` (`tape-read`: no tape torn, each life's header, a digest owed after each `every` inputs, no kind a tape never holds, each batch pointer naming a row of its group from that life or before, each log read's pointers the same, an `END` only on a subscription a `SUB` opened; each segment's epoch, member and first chain, each row's chain the next, its batch read by `wire` and of its row's group). Configurations `base` and `solo`, writes only; `sim-run full` runs them. Since slice 1b's step H4c ([spec/SHELL.md](../../spec/SHELL.md) 5.1, "H4c's steps 1 to 3 are built"), every configuration runs Raft inside Node (`Inside`): each life's Node drives its own Raft copies, their messages ride the member links as frames, and the world's disk (`full_disk.rs`) takes Node's journal rows into one segment a life, lands each flush some ticks later (on `disk`, a time drawn from E-01), posts the durable mark, loses what no flush covered at a crash, and answers restores and read-backs; a later life restores its copies at each open. The monitors read Node's copies (`Node::copy`) and the world's log views, with two more, `durable` and `one-leader`; a follower's member frames go on its tape in their pointer form (R12). H4c's step 4 took the Raft drive (`full_drive.rs`) and `Outside` out, with tape kind 18: the tests of their form moved onto `Inside` or were retired (spec/SHELL.md 5.1, "Step 4, how `Outside` goes" and "H4c's step 4 is built"); the world's half first, then the kernel's `NodeIn::Raft` and `Consensus::Outside` and `wire`'s kind 18, so the tape check (`full_trace.rs`) and the kind of an input (`full.rs`) no longer name a fact. Since slice 1b's step HT3 ([spec/SHELL.md](../../spec/SHELL.md) 2.15) a server is a list of kernel threads, each with its Node, its tape, its inputs waiting and its own row numbers, and the world runs in one of two settings, `Setting::One` (thread 0 holds every group; every line as before) and `Setting::Group` (a thread a group, thread 0 the front, which holds none), set by `FullWorld::set_threads` before the start. `full_threads.rs` is what the shell does between the threads: the routing of each frame, the hand-offs as deliveries with a drawn delay, the line's calls through `kernel::hub::Line`, the wake, a late thread's hand-over, and the checks of those; `Setting::lay` is the one place that says where a group runs. Which thread steps next, and each hand-off's delay, are drawn from a stream of the server's own, so `One`'s draws do not move. `replay.rs` replays each thread's tape alone, and `replay_hub.rs` the line's calls of a life over them; since HT6 `replay_views` gives a thread's sent view and its line parts from one replay, and `line_view` a life's line view from its threads' parts, a real life's as a world's, ending early, by name, where a kill cut a tape. |

A **world** is what each server runs. It plugs into the executive through the
`exec::World` trait. The P2 world is a stand-in: the real kernel takes its
place in slice 1.

## One tick

1. maybe crash one server for a while;
2. maybe cut one server's links for a while;
3. restart each server whose time down has ended;
4. hand over each message that is due, in the order it was sent;
5. maybe one client write;
6. tick each live server;
7. tick each client, in a world that has clients.

A crashed server keeps only what it saved. A restarted replica applies its
committed entries again from the first one.

A world may have **clients**: endpoints of the fake network after the
servers. Chaos never crashes or cuts a client, and a message to or from a
client is lost by a chance of its own. Each step is told the tick, `now`.

A scripted run, or a world's own trigger, can act between ticks: crash,
restart or cut one server at once, or cut only its links to other servers so
clients still reach it, or heal everything. None of these draws from the
seed. A world with no clients and no script, such as P2's, runs byte for
byte as before *(measured: `sim-run seeds 1 1000` and `fresh 1 1000` gave the
same lines before and after these were added)*.

## Steps run outside

A world may run some steps outside Rust, in JavaScript, which Rust cannot
wait on inside a WASM call. `Exec::step` runs the seed until the next such
step and returns it (`Outside`); the caller runs it, acting on the world
through `Exec::act`, and calls again. The end is looked for only between
ticks: `End` comes when the tick about to run has reached the chaos's
`ticks`, and a restart or a new chaos with a later `ticks` lets the run go
on, which is how a caller acts between ticks. `run` steps to the end, and
`run_seed` is `begin`, `run`, `end`; `tick` runs one tick through the same
code. All three refuse a world whose starts run outside, or whose clients
do. The kinds of step: a life's start (`Outside::Start`), in a world whose
`starts_outside` says so; and, since the server's step S4a, a server's turn
(`Turn`, in an eighth phase, for each server up whose step woke its main
thread, `World::woken`) and, in a world whose `clients_outside` says so, a
client's delivery (`Deliver`, after each message phase 4 hands it) and its
tick (`ClientTick`, after each in phase 7). Two hooks, no-ops unless a world
says otherwise, tell a world of a message lost (`World::dropped`) and of a
cut (`World::cut`); since slice 1b's H4c a third, `World::lost`, tells a
world of a message the chaos lost as it was sent, apart from one the
network could not deliver, and goes to `World::dropped` unless the world
takes it. Each server starts after `begin`; in
phase 3, each restart stops the run for its start before the next server's
restart and the tick's messages; a restart made between steps gives its
start at the next step, and a crash between steps takes back a start not yet
given for that server. A start puts its own tag and server into the trace
when it is given. P2's world and
the model's say no, so they run as before *(measured at step S2 of the
server's design: `sim-run seeds` and `fresh` 1 to 1,000 and the model's
fixed seed block gave the same lines as the build before)*, and a test in
`p2.rs` pins P2's first three seed lines. A toy world in `exec.rs`'s tests
holds each order. The server's design, 2.1, says why.

## Rules the crate keeps

- `#![no_std]`, with `alloc`. No outside crates. It depends on `raft`,
  `kernel` (with its `switch` and `tally` features), `wire` and `rule`
  (with its `switch`); two tests also use `wire`, one to check that the
  world's slot is the one SHAPES gives (`tests/slot.rs`), one to hold a
  hand-in's two readers to each other (`tests/hand_readers.rs`). The
  manifest holds
  nothing more: no dev, build or target dependency, no crate under another
  name, no build script, and no `path` in `[lib]`, so the crate's root is
  `src/lib.rs`.
- No `unsafe`.
- No `HashMap` or `HashSet`.
- No floats. A chance is a whole number of parts per 1,000.
- No `usize` or `isize` outside `num.rs`. The WASM build is 32-bit and the
  native build is 64-bit.
- No file takes code or bytes from a file the scans do not read: no
  `#[path]`, no `include!`, `include_str!` or `include_bytes!`, and no
  module declared with no body (`mod name;`) but in `lib.rs`. The scans
  read every file under `src/`, folders too.
- No file names the `wire` or `kernel` crate but those that drive the
  kernel: `lead_kernel.rs` and `kernel_events.rs`, and the full-stack
  world's files that drive or read a Node (`tests/rules.rs`'s list): not in a path, an
  `extern crate` or anywhere in a `use`, a group such as
  `use {core::cmp::max, wire as w};` included. No `#[macro_use]` or `#[macro_export]`, which would
  take a macro across modules with no module named.
- No file writes a macro (`macro_rules!`). A macro builds code from its
  input where a scan of words cannot see it: `#[$a = "..."]` is a
  `#[path]`, `mod $m;` a module with no body, `$v use` a public `use`. And
  one written in `lib.rs` reaches every module after it, with no module
  named. A raw name, such as `r#helpers`, is read as the name it is.
- The leader-path model's plain model (`lead_plain.rs`) takes from `lead.rs`
  only the shared input and output types, and it and the path side (the
  model's path `lead_path.rs`, and the kernel's two files) never name each
  other. The plain model names no module but `lead`, `num` and its own
  codec; the codec (`lead_plain_shapes.rs`) names no module but `num`; a
  path-side file names no module but `lead` and `num`; none renames what
  it takes. `lead.rs` and `num.rs` make no `use`
  public, `num.rs` names no other module, and `lead.rs` names no module of
  the path side in its shipped code. So no code reaches one side from the
  other through a third file by a `use` or a module named. A scan of words
  has a limit: it cannot follow a call through a method of a type `lead.rs`
  defines, nor through a module `lead.rs` names that itself names the path
  (`lead.rs` names `lead_script`, which named `lead_path` until step B7;
  now only its test module does). A plain-side
  call could reach the path's code in two such hops; only a reader of
  types would see it. Neither the plain model nor its codec names
  the `wire` or `kernel` crate, and no path-side file names the plain
  model or its codec.
- Of the tests, only `tests/slot.rs` and `tests/hand_readers.rs` take from
  `wire`, and the second takes only a hand-in's reader and the room for
  keys it reads into. `tests/kernel_path.rs`
  runs the kernel's path in the world and names no `wire` or `kernel` item:
  since step B8 a writes-only seed runs whole on it, three of `base` and
  one of each other configuration, with the same count of events and the
  same counters as on the model's path, but for two counters in `free`,
  whose free list the model's path alone has (`row-store.7`, slice 3); a
  `listen` seed takes notices and reads between takes; the stream
  options not built for the kernel stop with the panic that names their
  step; and each path refuses the other's plants by name (since step B9). `tests/kernel_asks.rs` runs the
  world on the model's path and hands each write to a kernel's path
  beside it: every write must come back judged, with no stop, so the
  adapter can write each write the world makes and the judge takes it,
  a stale guard on a key never known among them (until step B5 it wanted
  the door's panic for `Input::Asks`). `tests/kernel_judge.rs` gives
  seeded writes to the model's path and the kernel's, ask by ask, and
  wants the same judgements, answers, log end and counts, then the
  model's batch byte for byte as the kernel's open batch, with every
  refusal the model knows coming at least once. Its second run gives the
  kernel several asks a step (`KernelPath::judge_all`, one
  `Input::Asks`), while the model judges them one at a time, and now and
  then applies the oldest batch the model sealed on both, while later asks
  are judged past it: after each step and each apply the two must agree on
  the log end, the applied rows and tables and the counts, with nothing
  left out since step B6: both gain the term, seal, append, commit and
  apply, each seal's batch must be the plain codec's batch of the model's
  records byte for byte, each commit must let go the same answers in the
  same order, and the kernel applies from its tail rows. Each seal's
  clock is drawn from the seed and now and then goes back below the last
  writer time, so the batch's writer time must be the larger of the two
  (`writer-time.3`; a constant clock until step B6's review). It
  draws no text whole row there, as the world makes none. A third run
  does the same with up to 64 asks a step on 1,200 keys, so that a
  step's new keys grow the key index's tables, which nine keys never
  did. It reads
  SHAPES's records through the plain codec and names no `wire` or
  `kernel` item. `tests/kernel_lead.rs` runs seeded steps on two copies
  of one group, each on the model's path and the kernel's, with a log
  kept as Raft keeps it: the leader judges, seals and appends or has its
  batch dropped (for a transfer or for no leader), now and then judging
  a few more writes between the seal and the append or the drop, which
  the world never does; the follower takes the
  leader's log, cut where it differs; what both hold commits, every copy
  is told the commit index, and each applies part of it; and the lead
  moves by a loss and a gain in the next term. After each step both paths
  of a copy must give the same answers, applied rows, tables and counts,
  and the leader's two paths the same log end. It fails if a gain with
  records to fold, a regain, a loss with answers waiting, a drop of each
  kind, an ask judged between a seal and its append or its drop, a cut
  of the copy's own entries, or a leader's apply from bytes and from tail
  rows never came. It found that a drop's rebuild applied the leader's
  own batches from their bytes (fixed at step B7). Judging between a
  seal and its append or drop came at step B7's review, which found the
  model's path resting those answers on the sealed batch and keeping the
  open batch's records at a drop (fixed then). Since step D1 each of the
  two has a run with calls, against the model's path with its table dial
  off: under `ka-c0` until step D3, while the kernel took an ask behind
  a live call as that control does, and under `kag-c0` since (below).
  The judge's makes one ask in five a
  call and resends taken calls, and wants the same judgements, answers,
  records and calls handed up. The lead's draws calls, copies of them,
  takes, losses and drops; where the running calls answer `unknown` it
  compares them as a set, since the kernel gives them in the order taken
  and the model's path by session and ask number. It fails if a call
  lost, a call dropped, a copy dropped or a call that stays past a drop
  never came. Since step D2 each of the two has a third run, with
  hand-ins of the calls handed up: the test stands in for the main
  thread and hands in turns of up to three writes that go on, end with a
  value or throw, now and then for a call that was answered or never
  taken, and in the lead's test at a copy that leads no more. Both
  paths must judge each handed-in write alike, drop the same hand-ins
  as late, give the same answers at once in the same order, and at a
  commit let go the same answers, the calls' own at their end as a set,
  each with its return value; the judge's test wants each handed-in
  write's record in the batch byte for byte. They fail if a kind never
  came: a refusal at once and one that waits, a late hand-in of each
  sort, a call answered in its last hand-in's step and one at a later
  commit, a throw, two calls answered by one commit, a hand-in after
  the handler's end; and in the lead's, a handed-in write `unknown` at
  a loss and at a drop, and an ended call lost, dropped, and waiting
  through a drop. Each run of the lead's starts each seed's draws at a
  stream of its own. Until step D3 its first two started at the seed
  times the draw's own step, so two seeds next to each other drew one
  stream, one draw apart. Since step D3 the runs with calls and with
  hand-ins compare the kernel under `kag-c0` with the model's path under
  `kag-c0`, and the lead's with the plain model's `retry` on. Each test
  reckons for itself which asks come behind a live call, from the calls
  it saw taken, ended and gone, and holds every judgement to that: such
  an ask is refused `retry` unless it is a repeat or meets `gap`, and no
  other ask is. Under `kag-c0` each such run fails if a write refused
  `retry`, a call refused `retry` or a copy refused `retry` again never
  came, and, where a run can end or leave, a refused ask taken when sent
  again. Each such run is made a second time as the control: both paths
  under `ka-c0` and the plain model's `retry` off, where no judgement
  may be `Retry` and every older kind must still come. The rule switch
  is one for a process, so the control runs in a copy of the test's
  binary, alone on one thread. Since a review of step D2 the lead's run
  with calls and its run with hand-ins are each made a second time with
  the plain model (`lead_plain.rs`) beside both paths, its table dial
  off, each seed at a stream of its own: the kernel must give the plain
  model's judgement for each ask and each handed-in write, its batch at
  each seal byte for byte, and its answers at once, at a commit, at a
  drop and at a loss, as sets. Those two runs judge nothing between a
  seal and its append or drop, where the plain model cannot judge. The
  judge's test stays on the model's path alone. And a unit test of the
  adapter (`lead_kernel.rs`) holds a call taken again under one name in
  a term, after a drop took its first take record: its hand-ins go down
  under the token taken last.

`tests/rules.rs` reads the source and fails if a rule is broken. It reads a
file as the compiler does: a word in a string, a character or a comment is
not code, and a file whose string or block comment never closes is
reported. It leaves out only a file's unit test module, so a test-only
item, such as a method under `#[cfg(test)]`, never hides the shipped lines
below it. It also reads the test files: none but the slot test and the
test of a hand-in's two readers names the `wire` crate, and none names
the `kernel` crate (since step B1's review),
so a test reaches the kernel only through `sim`'s own code: the world's
path, or the event tables' public `kernel_events::Bench`, which holds a
kernel group. It is a scan of words, as the `wire` check is: outside a
`use`, a path with blanks around its `::` (`let c = kernel :: Chunks::new();`)
gets round both.
`tests/plant_ids.rs` reads spec/ledger.json and fails if a leader-path plant
row names an id the ledger does not hold, or not the id whose evidence names
that plant. `tests/writes_only_page.rs` reads models/leader-path's page and
fails if the writes-only reading's lists in `sim` (its minima, scripts and
stage-B plants) are not the ones the page writes out, or if a stage-B
plant's monitors are not exactly its row in the page's plant tables.
`tests/kernel_plants_page.rs` (since step B9) reads the kernel's design's
table of switchable ids (4.1) and the leader-path page's two tables of the
kernel's ids, and fails if `KERNEL_PLANTS` is not the same row by row, or a
row is not the union of its page plants' own rows; a second test changes
one row at a time and wants the check to fail. Since step D4 it holds
`KERNEL_PLANTS_CALLS` the same way: to the rows the design's 4.2 ("At D4")
and the page's frame change or add, over stage B's, and each row to the
union of its stage-B row and the rows of the page's plants it carries; it
checks that the rows carry 27 of the 30 plants that can run on the kernel
and that s01, s02 and s13 are the other three, and a test changes one row
at a time and wants that check to fail too. None calls into the
kernel, so no rule is switched in a test run.
`tests/kernel_streams.rs` (since step D4) holds that every stream stage D
makes keeps bit 63 clear, which marks a deriver reader's stream: it runs 20
seeds of `calls` on the kernel's path under `kag-c0`, reads every record of
every copy's log (`LeadWorld::log_of`) with the plain codec's strict
reader, and wants bit 63 clear in each record's stream and no record
marked, with a take record, a record in the slot leader's own stream and a
record in a run's stream each seen.

Two tests check the plain model's SHAPES form. `tests/plain_shapes.rs`
reads every golden file of [wire](../wire/README.md) (`crates/wire/golden`)
with a JSON reader and a hex reader of its own: the plain codec must write
each case's meaning as its bytes, read the bytes back as the meaning, and
refuse each bad case by its name. A bad case holds one fault. The codec
checks in its own order, so bytes with more than one fault may get
another name from it than from `wire`; the two must refuse the same
bytes *(measured once outside the repo, by the review of step A5's fixes:
no input of more than 9 million was taken by one reader and refused by
the other)*. For a hand-in the two are held to it on every run:
`tests/hand_readers.rs` makes 1.2 million seeded hand-ins, each legal or
bent past one or more of the page's laws on purpose, writes each with the
plain writer, changes, cuts or adds a byte in one of four, and reads the
bytes with both readers. They must take the same bytes and refuse the
same bytes, and a hand-in bent past no law must be taken. One bent past a
single law must be refused by both by that law's own name. The changes
carry ttls and ops, one hand-in in six is taken whole, and a touch and a
room write, which no hand-in holds, are two of the laws bent. A refusal's
code is drawn from the whole byte. `tests/shapes_world.rs` runs the world
with `Bytes::Shapes` before the kernel's path exists, on a test-only path
that runs the model's path and speaks SHAPES at its edge: it turns each
batch into SHAPES's form, finding the next offset from the log's bytes at a
gain and a drop, as the kernel will, and turns each entry back before the
model applies it. Two seeds of every configuration, with calls and
writes-only, for `kag-c0`, end green. The seeds rarely drop a batch, so the
test also runs the scenario `transfer-drop` on that path: Raft drops a
write's batch during a leader transfer, the write is refused `moved`
naming the target and lands later, and the batches after the drop are
compared. Three slips of that path (an offset or a term one too high, and
a next offset kept past a drop) are caught by the `append` monitor. A unit
test of the plain model drops a batch in SHAPES's form too.

## The table dial

`Config::call_table` is the leader-path model's table of running calls (its
`new:call.table`, read under `stream-numbers.8`). On, a copy of a call whose
run is live waits for that run's answer, in the path and in the plain model
alike. Off, that one check is skipped in both and nothing else changes: the
take record has put the call's number at the mark, so the copy is a repeat,
told `skipped` once that record has committed. It is on in every named
configuration, so the model's own runs and their trace hashes are as they
were, and the trace does not hold it.

The kernel builds no such table in slice 1 (its
[design](../kernel/DESIGN.md), 2.5 and 5.3). A path says so by a constant,
`Path::CALL_TABLE`, false for `KernelPath`, and the world runs the dial as
its configuration's value and that constant together
(`LeadWorld::call_table`), at every reset, start and restart. So no world on
the kernel's path has the dial on, whatever its configuration says
(`tests/kernel_path.rs`). A test that holds a `ModelPath` with no world
switches it by `Plantable::set_call_table`.

Unit tests judge a copy of a live call with the dial on and off: on the
model's path alone, where the `skipped` goes at the take record's commit
and never before, and in a scripted world, where the path and the plain
model are held in lockstep. `sim-run lead-dial` runs the dial's check on
the page's seeds.

## The record's two counts, and the door's count

The kernel's record with calls reads two counts of each seed from the
world (the leader-path page's stage-D reading, point 3, and its frame's
(m)). Both are the world's own, the same code on both paths.

`LeadWorld::call_repeats` (since step D4) is the call asks a leader's
judge gave the verdict `Repeat` or `Waits` in the seed.
`LeadWorld::call_repeats_taken()` (since the fix round of step D4's
reviews) is how many of those are copies of a call a leader took. The
world notes each call a judge gives the verdict `Call`, and each call an
end record is logged for, on any server in any term; the count is read at
the seed's end, so a take after the repeat counts too. That is "took" at
its widest, so the count is at its strictest. Both start again with each
seed. No seed of the record sends such a copy, so the tests make them by
hand: a scripted run on the kernel's path under `kag-c0` holds a call
while a second copy of its ask is sent, and reads both counts as 1
(`lead_script.rs`); the model's two scripted copies read (1, 1) for a
call that ended and (1, 0) then (1, 1) for one that waits, since under
`kbg-c0` the take is known only at the end record; and a test on
hand-made facts holds a take after the repeat, and the reset
(`lead.rs`).

`lead_kernel::door_steps()` (since the same round) is how many steps the
adapter put through `Group::step` in this process. Only a run on the
kernel's path moves it, and nothing the world decides with reads it. The
runner reads it before and after a run it names the kernel's
(`sim-run`'s `lead-path` and the client's and the world's plants), since
those print the same lines on both paths.

The full-stack world's tests (since the server's step S4a):
`tests/full_world.rs` runs 30 seeds of `base` and of `solo` green under the
Rust driver, with the chaos and the scripted frames reached (frames refused,
asks taken in their one legal form, another project's `HELLO` refused) and
each monitor's checks counted, a seed the same twice and in a world used
before, local readers below a ring of one batch fed the log, and the whole
lines of seed 1 of `base`, `solo` and `base` with readers, pinned.
`tests/full_plants.rs` switches off each rule the server page's 4.2 plants
in `base` and S4a can reach (`slot-table.3`, `cluster-version.1`,
`links.1`, `links.2`, `links.3`, `links.5`, `route-forward.1`,
`client-sessions.14`), the kernel's `writer-judging.10`, and `subscribe.6`
with readers on, and wants each caught by its row's monitor, with a piece of
that check's text, within 20 seeds; it is one test, since the switch is one
for the whole process. Unit tests in `full.rs` read each life's tape whole
and the trap table, a crash's and a restart's trap row, the `journal` and
`leader` checks on an input stepped into Node, a client's events in the WASM
export's form, a link's items in the order sent, a close that outruns its
dial, a first frame's messages after its `HELLO`, the keepalive on a quiet
member link, a step's frames before its closes, a local reader's end, a cut
of a server's peers, and the log feed's pacing. Unit tests in
`full_monitor.rs` feed the monitors forged steps each must fail: two
entries at one index, an apply past the next, two leaders in a term, an
answer to an ask not open, a forwarded ask open at its deadline, a copy
forwarded twice, and a turn given with no take; and they hold a turn paid
by its first take and a wake owed until then. The journal's unit tests have
a pointer whose row has other bytes, and, since R4, a segment a life whose
bytes the cell follows. `full_trace.rs`'s unit tests read every tape and
journal of eight seeds of `base`, `solo` and `base` with readers whole and
strictly, run seeds with `every` above 1 to the same lines with tapes that
read too, and make `tape-read` red on each kind of damage: a header byte, a
frame split in two, a Raft event with bytes left over, a digest taken out, a
journal row of another group, and a life too many.

## The feature `trap-width`

Off in every normal build. It hashes a machine-sized number into the trace,
so the two builds must differ. Probe P2 uses it to prove its byte check can
fail.

## Run the tests

    cargo test --release -p sim
