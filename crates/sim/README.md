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
| The kernel's side | `lead_kernel.rs`, `kernel_events.rs` | The [kernel](../kernel/README.md) run in the leader-path world, and alone. `KernelPath` is the kernel's path: it drives one `kernel::Group` through its door, `Group::step`, and reads its views, so the same seeds, configurations, monitors and plain model run against the kernel (`--path kernel` in [sim-run](../sim-run/README.md)'s lead modes). Its own work is only to turn the world's types into the kernel's and back: an ask's write into SHAPES 7.5's bytes, read back strictly with `wire`; a reply token from the world's names for where the answer goes; the kernel's answers, judgements, notices and view items into the world's. It writes SHAPES's bytes (`Bytes::Shapes`), and arms the rule switch before each call. After each step it checks that the kernel filled only the parts of the effects that call hands on to the world (answers only where the call has an `out`, a batch only at a seal, notices and calls only at a take, a count of notices only at an apply), and stops the run by name otherwise, so nothing is dropped unseen. The event tables drive a group alone, with no Raft and no world: one table per event of the page, inputs and the facts expected after each. Built (step B1 of the kernel's build): the adapter, for `kag-c0` only; a call and a hand-in's bytes are each a named panic until their step (D1, D2). One function gives each input's mask of the effects, and a test pins every call's. Since step B4 the kernel applies committed entries from their own bytes, checking the batch's checksum itself, so the adapter checks none. Since step B5 it judges asks too: the adapter hands on the answers that go at once, and `KernelPath::open` and `KernelPath::waiting` show the open batch and the answers that wait on it. Since step B6 it seals, appends and commits through the door, and the kernel applies its own batches from its tail rows: the adapter takes each sealed batch out by swap and leaves a buffer there for the next seal, as the kernel's design says (2.4), and a first leader gains its term on a new copy. Since step B7 a gain folds the log's tail past the applied state into the log end, a loss lets every answer waiting go `unknown` and puts the log end back to the applied state, a drop answers `moved` or `no-leader` and builds the log end again without the batch dropped, and a cut changes nothing in the kernel. Since step B8 the stand-in main thread's take hands the world each window's notices, with their rows' bytes while something listens, and its reads between takes show the rows as the last take left them, so a writes-only seed runs whole on the kernel's path. A seed or a script with a call still stops at its first call (step D1). Since step B9 the kernel's plants run: `KERNEL_PLANTS`, in `lead.rs` beside `PLANTS`, holds one row for each of the 28 rule ids the kernel can switch off (the kernel's design, 4.1), with the page's plants it carries, its configurations and scripts, its monitors, and the other catches the design's table names, a kernel fault whose panic names an id and `row-store.2`'s minimum. The world carries the id as a plant, `Plant::RuleOff(id)`: the world, the clients and the plain model read it as no plant, `KernelPath` switches the id off at each call it makes into the kernel, and each path refuses the other's plants by name, so no run passes with a plant its path never planted. sim-run's `lead-plants --path kernel` runs the rows. Twenty-two event tables so far: E2's asks and E4's judge (step B5); E5's seal, E6's commit and E7's apply from the judge's tail rows (step B6); E7's apply from the log's bytes and E11's follower (step B4), whose batches the tables write by hand with `wire`; and E12's, a restart's new copy, which holds no row, only a sequence of 0 for each slot and a writer time of 0. Since stage M's M2 and M3, seven more hold the deriver's design's kernel rows (server/derive/DESIGN.md 5.4), named KM1 to KM7 so they do not clash with the leader-path page's M1 to M7; KM3, a marked write's refusal on its first send, came with `srchi-marks.6`. E2's checks that asks given in one step are judged as if given one at a time, with one key index probe and one stream table probe for each ask, a new key judged again after its take in the same step too (CP3). E4's runs the judge's order through: a take, a repeat, a gap, a stale guard first sent and resent, a field write to a row not there, a remove of nothing and a floor that drops a kept answer, then seals, appends and commits the open batch and applies it from its tail rows (by hand until step B6): each new key moves to its place, each number is noted, and the judge then reads the log end, not the applied state. Then it applies part of what it judged: a place keeps a log end past its record, and a key leaving the overlay takes the overlay's facts. E7's and E11's check the notices made, the rows and their versions, refused edits, a long row, a removed row's place and its version, and that each place's log end stays its applied state. The adapter's notice says the row is removed only after a whole remove, never a field remove. E5's checks the sealed bytes against `wire`'s writers, writer time and the checksum; E6's the answers sent in the order judged at each commit, with rests on the open batch, on the newest batch not committed, or at once; E7's from tail rows that the rows, tables and notices are those the apply from bytes makes, an entry of another term applied from its bytes. Step B7 adds four: E5's drop, whose answers go `moved` with the server a transfer names or `no-leader`, and whose rebuilt log end is the one a gain with the same tail builds, so the judge takes the resent writes again and the leader's own batches still apply from tail rows; E8's gain with a tail to fold, which must give the old leader's log end, judgements and first batch, and keeps the log end through an apply; E9's loss, whose answers all go `unknown` in the order judged, whose log end goes back to the applied state with each place it writes counted against the tail rows (PK7), and after which another leader's entry applies from its bytes; and E10's cut. Step B8 adds E13's three: the take with nothing listening, which reads each notice's flags, row and version exactly, with no bytes and the arena empty (CP5), and a take of an empty window, which hands on nothing; the listener, which comes and goes at the next take, each notice then carrying its row's bytes, a long row's among them, unless the record left the row as it was or took it out; and the reads between takes, by key, by row number and in a pass, which show each row as the last take left it, a row changed twice in the window, taken out or made in it among them, and a row taken out in one window and made again in the next, which reads as not there until the take. |

| The full-stack world | `full.rs`, `full_drive.rs`, `full_journal.rs`, `full_monitor.rs`, `full_client.rs`, `full_trace.rs` | The server's design's world ([server/DESIGN.md](../../server/DESIGN.md) 2.1, as built at S4a). Each server runs the kernel's `Node`, with its groups and `flow`, on a Raft drive copied from `lead.rs` (`full_drive.rs`: one `raft::RawNode` a group a life, on a memory disk kept across crashes, handing Node its facts with journal chain numbers and fact 8). The network carries Node's frames on links: a dial is place 0 of its dialer's direction, so an end sent before the dial lands waits behind it; the server dialed sends its `HELLO` first; frames reach their end in the order sent; a step's frames go before its closes; a crashed server's member links stay half open at the peer for 20 ticks. A server's `Tick`, its `Sent`s and the log feed from `Node::feeds()` are the world's; a life's start, a server's turn and the clients run outside (`Outside::Start`, `Turn`, `Deliver`, `ClientTick`), taken natively by the Rust driver and its scripted clients (`full_client.rs`), and under WASM by `world/run.ts` (since S4b), which runs the TypeScript client or, with `--clients rust`, these scripted clients as its stand-ins. The driver also takes writes a client outside it was told are `done` (`Driver::add_acked_bytes`) and the readers a runner outside it made (`Driver::set_reader_due`), for `finish`, and the world its heal's calm ticks (`FullWorld::set_heal_ticks`). The line's calls come in as their tape events' bytes. Each life has its own seed, Node and tape; the trap table names each tape and the room kept for the step under way; a crash leaves its row on the last life's tape with an empty room, and a restart points it at the new life's tape at once. A take or a read fills one buffer that only grows, and only the bytes filled are copied out. The monitors (`full_monitor.rs`): `frames` (one member hop, and a copy forwarded once), `world` (another project's `HELLO`, each `Sent` the bytes handed out, the log feed paced, each wake given its turn, a turn counted only by the first take after phase 8 gave it), `node-asks`, `leader` (a copy's first facts, and Node's leader known against its Raft after each tick, read on the facts Node takes), the model's `raft`, and `flow`, with the world's own `journal` (each pointer in the input Node takes names its batch's row) and its watch of local readers in log mode; `finish` at the end, which with readers on also holds the readers each server made, and fails a server whose readers fell due and were never made though a wake was owed a turn at or after that tick. Since the recorder's step R4 ([spec/RECORDER.md](../../spec/RECORDER.md) 5.1), the stand-in journal holds SHAPES 6.3's bytes, one segment a life (6.6's header, file kind 2) and one batch row a batch, and the trap table a fourth word a server, the address of the journal's cell (its bytes' address and length, set at every write); `FullWorld::set_every` sets the tapes' digest spacing, or tapes that record nothing; and `full_trace.rs` reads a server's tapes and journal whole and strictly with `wire` (`tape-read`: no tape torn, each life's header, a digest owed after each `every` inputs, no kind a tape never holds, each batch pointer naming a row of its group from that life or before, each log read's pointers the same, an `END` only on a subscription a `SUB` opened; each segment's epoch, member and first chain, each row's chain the next, its batch read by `wire` and of its row's group). Configurations `base` and `solo`, writes only; `sim-run full` runs them. |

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
cut (`World::cut`). Each server starts after `begin`; in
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
  world's `full.rs`, `full_monitor.rs` and `full_client.rs`: not in a path, an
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
  open batch's records at a drop (fixed then).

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
one row at a time and wants the check to fail. Neither calls into the
kernel, so no rule is switched in a test run.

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
same bytes, and a hand-in bent past no law must be taken. A refusal's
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
