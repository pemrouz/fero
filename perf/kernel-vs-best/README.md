# The kernel against best

This bench times the kernel against **best**, the Rust core that probe P4-perf found fastest ([probes/p4-perf/best](../../probes/p4-perf/best/README.md)). It is the bench of [crates/kernel/DESIGN.md](../../crates/kernel/DESIGN.md) 5.6, and it holds that section's timed relative pins: PK1 (the kernel's time over best's) and PK8 (places in words over places in bytes). It sits outside the workspace, with its own `[workspace]`, and it is never shipped.

**Every timed number on this page is provisional.** They come from a shared cloud box with 4 cores, not the quiet machine (V5-41). The counted readings below are the same on every machine.

## Run it

From the repo root:

```
cargo run --release --manifest-path perf/kernel-vs-best/Cargo.toml
```

A run takes about 35 seconds after the build. It ends `ok kernel-vs-best` when every bar holds. Otherwise it ends `FAIL kernel-vs-best`, and the line above names the bar that was passed. A bar passed is a finding to look into, never a reason to loosen the bar.

Then check that the two place forms are called alike, which PK8 needs (see "Two limits" below). It reads the built bench's symbols with `nm`, and ends `ok calls` or `FAIL calls`:

```
node perf/kernel-vs-best/calls.mjs
```

A look with link-time optimisation, which is not how the pins are read (see "Two limits" below):

```
CARGO_PROFILE_RELEASE_LTO=fat cargo run --release --manifest-path perf/kernel-vs-best/Cargo.toml
```

To keep a run as a file, run it through `run.sh`, which first writes the commit (and whether the tree had changes not committed), the toolchain, whether link-time optimisation is on, and the time the run started. Each file in `results/` was made so:

```
sh perf/kernel-vs-best/run.sh > perf/kernel-vs-best/results/run-1.txt
```

## What the frame covers at step B3

DESIGN 5.6 says the frames grow step by step. At step B3 the kernel has only its row store, so the frame is **find and set on known keys**:

- **The rows:** 1,000,000 rows `u0` to `u999999`. Each holds best's row, `{ name: 'user', n, tags: ['a', 'b'] }`, 30 to 32 bytes, under a key of 2 to 7 bytes. Key and value fit in the place, so no row is long.
- **The asks:** whole-row sets only. A step is 256 asks, and a round is 2,000 steps, so 512,000 records. Each ask goes to a row drawn as best's feeder draws one (its xorshift), with its own value (best's `put_row`, read once by `wire`'s strict read to check it is a value as SHAPES 4 writes it) and its own version. All of it is built before any clock starts.
- **A step:** the 256 keys are hashed; then their key index entries are touched, then both cache lines of their places, each pass over all 256 before the next, so the cache misses overlap. Then each key is found in the key index, compared with its place's key, and its whole value and its version are set.

Four forms run that frame on the same asks. Each round runs all four, one after another, and the form that goes first moves on by one each round:

| Form | What it is |
|---|---|
| `words` | the kernel's store parts: `Chunks`, `Share`, `Index`, `Big` and `Place`, with places in words |
| `bytes` | the same parts and the same step, with the kernel's place written as bytes (`bytes/`, the crate `place-bytes`) |
| `best` | best's `Store2` through its public pieces, `Rows::find_all` then `Rows::apply_ops`, with notices off and keys hashed first (`warm_mode` 1, best's stacked form) |
| `cold` | `words` with no warming, on a store of its own: each key hashed, found and set in turn. It has no bar; it says what the warming is worth |

Each form has its own store, so no form starts a round on places another form has just brought into the cache. (Until step B3's review, `cold` ran on `words`' store and went just before it in three rounds of four, which gave `words` a warm start the other forms did not get.)

**PK1** is `words` over `best`, round by round; the median of the rounds is the reading. Its bar is 1.8. **PK8** is `words` minus `bytes`, in nanoseconds a record, the same way. Its bar is 48 ns. Both bars were written in DESIGN 5.6 before the first timed run.

**What the frame leaves to later steps.** Each part joins the kernel's frame at the step that builds it, and best's matching piece joins best's frame at the same time, so the frame stays like for like (DESIGN 5.6):

| Left out at B3 | Kernel's step | Best's matching piece | Pin |
|---|---|---|---|
| the fold, field writes in place, the apply from bytes, notices | B4 | `apply_ops` on field writes; notices on (lean) | PK1, PK3, PK4 |
| the judge: the ask read, the guards, the verdict; the log end, the overlay, the streams | B5 | `judge::parse`, `Judge::decide` | PK1, CP3 |
| the batch, its seal with the CRC, the tail, the commit | B6 | `Judge::encode_in_place` (its CRC off) | PK1, PK5 |
| the take and saved copies | B8 | its take | both take every step |
| 10,000 rows; the apply after a lag (cold places) | B10 | | PK2, PK6 |

PK3's and PK4's bars are open (DESIGN 7.2): the rule 5.6 gives does not yield a number.

## Like for like

DESIGN 5.6 lists what keeps the two sides like for like. Here is how the bench holds each:

- **The release profile** is the workspace's: opt-level 3, overflow checks on, no link-time optimisation, no debug info. `Cargo.toml` copies it.
- **Best runs with huge pages off.** Best asks for huge pages only through `os::advise_huge`, which the bench never calls. The box's setting is `madvise`, and each run reports 0 kB of huge pages for the whole process.
- **Both build their asks before the clock starts**: keys, values, versions, and best's `Op` records with everything but the slot, which best's `find_all` gives inside the frame.
- **Best is driven through its public pieces**, `find_all` and `apply_ops`.
- **Both take every step**: neither side has a take at B3; it comes with step B8.
- **CP6**: the bench does not build if the kernel's switch or tally is on (`kernel::SWITCHED`, `kernel::TALLIED`, checked at compile time).
- **The same work**: before the timed rounds, one round of each form runs, and every row's value and version is compared across the four stores.

**The place in bytes** (`bytes/`) is written line for line after the kernel's `place.rs` and `chunks.rs`: the same layout, the same `Index` and `Big`, the same chunk size. Only the key compare and the value's copy work on bytes where the kernel packs words. It is a crate of its own, so both place forms are called across a crate line, and they are called alike: where the compiler inlines a small function of the kernel's into the bench by itself, the byte form's twin is marked `#[inline]` (`calls.mjs` checks it).

### Two limits

1. **Calls across a crate line.** For PK1 this leans against the kernel, so PK1 holding here holds with room. With no link-time optimisation, most of the bench's calls into the kernel are real calls: the hash, `KeyWords::pack`, `Chunks::place`, `Place::key_is` and `set_value`, several a record. Best does its whole step inside two calls. The compiler still inlines a few small functions across the line by itself: `Place::word`, `here_applied` and `set_applied`. For PK8 the two place forms must pay the same calls, so the byte form's twins of those three, and the helpers they call, are marked `#[inline]`, and `calls.mjs` fails if a method of one form is a call where its twin is inlined. Before that fix the byte form paid about three calls a record the kernel's did not, and PK8 read too low. Built once with link-time optimisation, PK1 read 1.227 against 1.329 to 1.333 without (below). The kernel's own judge (B5) will call these inside its crate.
2. **The warming is the bench's.** It may lean either way. DESIGN 0, pick 3, puts hash-first warming inside the judge's `Input::Asks` (B5). Until then the bench builds it from the kernel's public pieces: `Index::find` with a test that takes the first entry of the hash, then `Place::word` of words 4 and 15. Best's warming touches the same things (`warm_split`, then `warm_slots`).

A first try warmed only the first cache line of each place, where best warms both. It read PK1 at 1.936, past the bar. With both lines warmed, as best does, it reads 1.33 to 1.39. That try was fixed before the runs recorded here, so it is not one of them.

## Readings at step B3 (provisional, V5-41)

Three runs on 2026-12-04, one after another, with the box's load under 1 (on 4 cores). Each is 21 rounds with the forms in turn; each number is the median of the rounds, in nanoseconds a record. The whole output of each run is in `results/`.

| Run | words | bytes | best | cold | PK1 (bar 1.8) | PK8 (bar 48 ns) | cold over words |
|---|---|---|---|---|---|---|---|
| [1](results/run-1.txt) | 124.3 | 110.3 | 92.7 | 255.6 | 1.329 | 14.7 ns | 2.002 |
| [2](results/run-2.txt) | 125.6 | 111.7 | 95.2 | 238.1 | 1.333 | 12.4 ns | 1.891 |
| [3](results/run-3.txt) | 122.4 | 109.6 | 91.7 | 228.0 | 1.330 | 12.7 ns | 1.839 |
| [with link-time optimisation](results/lto-look.txt), not a pin | 114.8 | 91.1 | 93.2 | 212.6 | 1.227 | 22.0 ns | 1.860 |

Three runs half an hour earlier, from the commit before the last fix to the bench's size line (the same frame), read PK1 at 1.365, 1.391 and 1.374 and PK8 at 15.6, 11.4 and 13.9 ns. They are not kept as files.

- **PK1 holds**: the kernel's find and set takes 1.33 to 1.39 times best's. Inside one run a form's rounds spread widely (`words` from 118 to 186 ns in run 2), which is why the reading is a median of ratios taken round by round.
- **PK8 holds**: places in words cost 11 to 16 ns a record more than places in bytes, at the bottom of the 10 to 48 ns that DESIGN 2.3's scratch loop gave.
- **Warming is worth 1.8 to 2.0 times** at a million rows: without it, each record waits for its index entry and its place in turn. The judge must keep hash-first warming when it is built (B5).
- Best's 92 to 97 ns here is find and set only. Best's README gives 242 ns a record for its kernel thread's whole step, which does much more.

## `equals` on wide rows

`wire::value::equals` on an object of `n` keys against the same keys in reverse order, timed against the strict read of the reversed one, with a warm room for its keys. Many calls are timed in each block, the two in turn, 15 rounds; the reading is the median of the rounds' ratios.

| Keys | equals | strict read | equals over read |
|---|---|---|---|
| 17 | 1.28 to 1.32 µs | 0.68 to 0.72 µs | 1.86 to 1.96 |
| 64 | 6.1 to 6.3 µs | 2.2 to 2.3 µs | 2.79 to 2.94 |
| 300 | 41 to 43 µs | 10.3 to 10.5 µs | 3.98 to 4.18 |
| 10,000 | 2.44 to 2.48 ms | 0.44 to 0.45 ms | 5.47 to 5.60 |

17 keys is the first width `equals` looks up sorted. Its cost grows as `n log n` and the read's as `n`, so the ratio grows slowly with the width. Every width is far under the bar of 50 that `wire`'s test holds (`crates/wire/tests/value.rs`, now at the same four widths). DESIGN gives no rule for a tighter bar, so none is set here.

## Counted readings

These are counts, the same on every machine.

**How keys spread over the key index's 64 tables.** The index picks a table by the top 6 bits of the key's hash:

| Keys | Shape | Tables empty | Fewest a table | Most a table | Even |
|---|---|---|---|---|---|
| 10,000 | `u{i}` | 8 | 0 | 580 | 156 |
| 10,000 | `user:{i}` | 12 | 0 | 500 | 156 |
| 10,000 | `{i:08}` (8 digits) | 8 | 0 | 670 | 156 |
| 10,000 | uuid-like (random hex) | 0 | 136 | 187 | 156 |
| 1,000,000 | `u{i}` | 0 | 12,720 | 18,950 | 15,625 |
| 1,000,000 | `user:{i}` | 0 | 12,506 | 19,200 | 15,625 |
| 1,000,000 | `{i:08}` (8 digits) | 0 | 13,090 | 18,350 | 15,625 |
| 1,000,000 | uuid-like (random hex) | 0 | 15,355 | 15,871 | 15,625 |
| 10,000 | `u64 be`: a counter as 8 raw bytes, big-endian | 62 | 0 | 6,984 | 156 |
| 10,000 | `u64 le`: the same, little-endian | 0 | 137 | 171 | 156 |
| 10,000 | `u32 be`: a counter as 4 raw bytes, big-endian | 63 | 0 | 10,000 | 156 |
| 1,000,000 | `u64 be` | 37 | 0 | 95,399 | 15,625 |
| 1,000,000 | `u64 le` | 0 | 15,550 | 15,717 | 15,625 |
| 1,000,000 | `u32 be` | 43 | 0 | 120,372 | 15,625 |

Keys that count up spread unevenly: at 10,000 rows 8 to 12 tables hold none, and one holds 3 to 4 times its share. The counts for `u{i}` and `user:{i}` are the ones step B2's review found. At a million rows no table is empty, but the fullest holds about a fifth more than its share, so some tables double before others.

Counters held as raw big-endian bytes, as keys kept in order often are, crowd into a few tables (the rows `u64 be` and `u32 be`, added after step B3's review). Such keys differ only in their last bytes, and FNV-1a lets the last bytes change few of the top bits that pick a table. At 10,000 rows 62 of the 64 tables are empty for 8-byte counters, and all 10,000 4-byte counters fall in one table; at a million rows one table holds six to eight times its share. The same counters little-endian spread evenly. These are an ordinary shape of key, not keys picked to collide, and they undo what the split into 64 tables is for: one table then grows alone, in long doublings. So the hash that picks a table must mix a key's last bytes into its top bits (DESIGN 7.2).

**The store's size at a million rows:** 977 chunks of 1,024 places (122 MiB), and a key index of 2,621,440 slots (20 MiB), each table 32,768 or 65,536 slots. Best's one table holds 2,097,152 slots (16 MiB) for the same rows.

**What a burst of long rows leaves.** 10,000 rows set to 200-byte values, then back to 30 bytes: 10,000 buffers made, none held, 10,000 on the free list, which keep 2,048,890 bytes of room that no row uses. `Big` keeps a buffer's room when it goes back (CP1), and nothing gives that room back yet. No page names this cost yet; it is an input for the dials (DESIGN 7.2).

## The dials

The row store's dials are the chunk size (1,024 places), the key index's 64 tables, and the pool of kept answers (DESIGN 7.2). They are the kernel's constants, so this bench reads them as they are. Their first values stand from step B3: the frame above is the first measured reading at those values. Slice 1b's runs settle them.

To see whether the frame tells the dials apart, the bench ran once against scratch copies of the kernel, each with one constant changed, between the two sets of runs above. The copies are not kept, so these are one run each:

| Kernel | words | best | PK1 | PK8 | What it holds at a million rows |
|---|---|---|---|---|---|
| 256 places a chunk | 130.7 | 93.8 | 1.388 | 13.1 ns | 3,907 chunks |
| 1,024 places a chunk, 64 tables (as built) | 122.4 to 134.2 | 91.7 to 97.2 | 1.329 to 1.391 | 11.4 to 15.6 ns | 977 chunks; 2,621,440 index slots (20 MiB), 32,768 to 65,536 a table |
| 4,096 places a chunk | 125.7 | 92.6 | 1.355 | 13.7 ns | 245 chunks |
| 16 tables | 134.4 | 98.3 | 1.381 | 15.9 ns | 2,228,224 index slots (17 MiB), 131,072 to 262,144 a table |
| 256 tables | 131.9 | 97.0 | 1.361 | 14.7 ns | 2,863,104 index slots (21 MiB), 4,096 to 16,384 a table |

Every try's PK1 falls inside the six runs' spread as built (1.329 to 1.391), and its PK8 within 0.3 ns of theirs. So find and set on known keys does not tell these values apart, and the first values stand. What does tell them apart is not in this frame: a chunk's size is the room a small region holds and does not use (128 KiB at 1,024 places), and a table's size is how much one doubling copies, a pause on the writer's thread (at a million rows a doubling makes a table of up to 512 KiB with 64 tables, 2 MiB with 16). Slice 1b's runs, with real regions and real growth, settle them. The pool of kept answers does not exist before step B5.

## Files

- `Cargo.toml`: the bench, its own workspace, the workspace's release profile.
- `src/main.rs`: the four forms, the check that they agree, the rounds, and the readings.
- `bytes/`: the kernel's place written as bytes, for PK8 only.
- `calls.mjs`: the check that the two place forms are called alike.
- `run.sh`: one run, stamped with its commit, toolchain and start, for `results/`.
- `results/run-1.txt` to `run-3.txt`: the three recorded runs, whole.
- `results/lto-look.txt`: one run built with link-time optimisation, not a pin.
