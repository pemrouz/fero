# kernel

The kernel of one group on one copy: the row store, the judge and the apply.
A **group** is one Raft group's share of a resource. The kernel judges the
asks that reach the group's leader, writes the taken ones as records into
batches, and applies committed batches to the rows.

It has no I/O and no clock of its own. Raft is driven from outside: the
kernel takes Raft's facts (an index, a term, a commit) as plain numbers and
the log's entries as bytes, from the [wire](../wire) crate. So the same
inputs give the same bytes, and the [simulator](../sim) can run it on seeded
schedules. The simulator runs it natively. The kernel also compiles for
wasm32, inside the simulator's WASM build, but nothing in that module calls
it yet: the module's byte ABI reaches only probe P2's world, so the linker
drops the kernel's code (DESIGN 7.2).

Its parts come in slice 1a, one file at a time, each rule in its code
wrapped in a `rule!` marker with the rule's id. Their design, and the order
they come in, is [DESIGN.md](DESIGN.md); code cites it by section, as
"DESIGN 2.7".

## The door

Built so far: the door, step B1 of DESIGN 6.

- `Group::step(chunks, input, effects)` is the one way in that changes a
  group. It clears the `Effects` it is given (keeping their room), matches
  the `Input` and calls one function. There are twelve inputs, one for each
  event of the leader-path page from E2 to E13: `Asks`, `HandIn`, `Seal`,
  `Appended`, `Dropped`, `Committed`, `Apply`, `Gained`, `Lost`, `Cut`,
  `Take` and `Listen`.
- No input's function is built yet. Each one panics with
  `kernel: Input::<name> is not built yet; step <step> builds it (DESIGN 6)`,
  so a run that reaches it stops there and says which step comes next.
- The read views (`rows`, `table`, `log_end`, `read`, `read_pass`,
  `key_at`, and `tally` with that feature) take `&self` and show nothing
  until a step builds the state they read.
- `Chunks`, the resource's list of chunks of places, is passed into each
  step and view. It is empty until step B2.

`tests/door.rs` holds the door: each input's panic names it and its step,
a step clears the effects first, a group's slots are a power of two from 1
to 65,536, and a new group shows nothing.

## Rules the crate keeps

- `#![no_std]`, with `alloc`. It depends on `wire` and `rule` only, with no
  build script. Its root is `src/lib.rs`: the manifest names no other path
  for it, nor any other target.
- No `unsafe`.
- No `HashMap` or `HashSet`.
- No floats, not even a float literal such as `1.5`.
- No `usize` or `isize` in any file. A slice position comes from `wire`'s
  number bridge, so the kernel names no machine-sized type.
- No file names the simulator, Raft, a clock, a random source, a
  build-time setting or a file read while building (`include!`,
  `include_bytes!`, `include_str!`). A clock reading comes in as a
  number. This holds `fold-all.3` and the structural part of
  `writer-judging.4`.
- No state outside the group, no lock and no address (CP7 of DESIGN 5.5):
  no `static` (a `'static` lifetime is fine), nothing from `core::sync`, no
  atomic or its orderings, no lock or once-cell type, and no way to a
  pointer's address (`ptr`, `addr`, a raw pointer, `as_ptr`, `into_raw`,
  `UnsafeCell`, a `{:p}` format). A `{:p}` is seen with any width or
  precision (`{:w$p}`, `{:1$p}`) and through a string's escapes
  (`"{:\x70}"`). No `concat!` or `stringify!`, which build a format from
  pieces, and no `*` in a `use`, which brings in names the check never
  reads. A static keeps state from seed to seed in one process, and an
  address differs from run to run and between the two builds. A scan of
  words cannot see a function pointer's address: a function cast to a
  number, or printed with `{:?}`.
- No `#[path = ...]` on a module: like `include!`, it brings in a file the
  check never reads.
- No code picked by the target or the build: a `cfg` reads only a feature
  or `test`. So no `cfg` on `target_pointer_width`, `target_arch`, the
  target's other settings, `unix`, `windows`, `panic` (it differs between
  the two builds) or `debug_assertions`, and no `cfg_select!`. The native
  build is 64-bit and the WASM build 32-bit, and the two must run the same
  code.

These scans make a split between the two builds less likely, not
impossible: a scan of words cannot see a `usize` the compiler infers, such
as `v.len()`. The backstop is a compare of the two builds with the kernel
inside, which can run once the simulator runs the kernel; it is not a gate
yet ([DESIGN.md](DESIGN.md) 7.1, risk 10).

`tests/rules.rs` reads the source and the manifest and fails if a rule is
broken. It also plants a bad line of each kind and checks that the scan
sees it.

## The features

- `switch` turns on the `rule` crate's `switch`: one rule marker can be
  switched off while a test runs. Only the simulator turns it on, once it
  takes the kernel. `kernel::SWITCHED` is true only with it.
- `tally`: the counters the simulator's coverage minima read. Off, they
  compile to nothing.

None is on by default. A build that ships must not have `switch`. A test in
this crate cannot check that: Cargo builds one copy of the kernel for every
crate in one build, with each feature any of them asks for, so a
workspace-wide `cargo test` gets the simulator's `switch` too. So
`node tools/kernel-switch.mjs` reads the kernel's own graph instead and must
end `ok kernel-switch`.

The same unification gives a workspace-wide test run the runner's
`switch-env` too, and then the first marker reached reads `RULE_OFF` from
the shell. So every test here makes its group through `tests/common`'s
`group`, which switches every rule on first, and a stray `RULE_OFF` cannot
turn a test red. `tests/rules.rs` fails a test file that calls `Group::new`
itself. `tests/door.rs` runs a copy of its own binary with `RULE_OFF` set,
and fails if a group so made has a rule off; it needs no shell variable. A
test that reaches a marker with no group must call `common::arm` first. No
wall holds that, and no test does it yet: step B2's store tests are the
first that might. A workspace run never builds the kernel without the
switch, so the gates run `cargo test --release -p kernel` alone as well
(DESIGN 5.4, gate 2).

## Run the tests

    cargo test --release -p kernel
    cargo test --release -p kernel --features switch,tally
    node tools/kernel-switch.mjs
