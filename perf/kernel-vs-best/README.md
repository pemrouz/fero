# The kernel against best

This bench times the kernel against **best**, the Rust core that probe P4-perf found fastest ([probes/p4-perf/best](../../probes/p4-perf/best/README.md)). It is the bench of [crates/kernel/DESIGN.md](../../crates/kernel/DESIGN.md) 5.6, and it holds that section's timed relative pins: PK1 (the kernel's time over best's) and PK8 (places in words over places in bytes). It sits outside the workspace, with its own `[workspace]`, and it is never shipped.

**Every timed number on this page is provisional.** They come from a shared cloud box with 4 cores, not the quiet machine (V5-41). The counted readings below are the same on every machine.

## Run it

From the repo root:

```
cargo run --release --manifest-path perf/kernel-vs-best/Cargo.toml
```

A run takes about 50 seconds after the build, the last 15 or so the reading of the whole step. It ends `ok kernel-vs-best` when every bar holds. Otherwise it ends `FAIL kernel-vs-best`, and the line above names the bar that was passed. A bar passed is a finding to look into, never a reason to loosen the bar.

Then check that the two place forms are called alike, which PK8 needs (see "Two limits" below). It reads the calls each form's timed round makes in the built bench's machine code, with `objdump` and `nm`, and ends `ok calls` or `FAIL calls`. `run.sh` below runs it on every kept run:

```
node perf/kernel-vs-best/calls.mjs
```

A look with link-time optimisation, which is not how the pins are read (see "Two limits" below):

```
CARGO_PROFILE_RELEASE_LTO=fat cargo run --release --manifest-path perf/kernel-vs-best/Cargo.toml
```

To keep a run as a file, run it through `run.sh`, which first writes the commit (and whether anything the bench builds from has changes not committed or files the commit does not hold: this folder but `results/`, the crates, best, the root `Cargo.toml` and `rust-toolchain.toml`), the toolchain, whether link-time optimisation is on, the lines of `calls.mjs`, and the time the run started. If `calls.mjs` fails, `run.sh` stops there, before the bench starts, and exits 1, so no kept run is made from forms called unlike. Each file in `results/` was made so (the files made before the check of step B3's fixes have no `calls.mjs` lines, and their check for changes not committed saw only changed files in this folder, the crates and best, not new ones):

```
sh perf/kernel-vs-best/run.sh > perf/kernel-vs-best/results/run-1.txt
```

## What the frame covers at step B3

DESIGN 5.6 says the frames grow step by step. At step B3 the kernel has only its row store, so the frame is **find and set on known keys**:

- **The rows:** 1,000,000 rows `u0` to `u999999`. Each holds best's row, `{ name: 'user', n, tags: ['a', 'b'] }`, 30 to 32 bytes, under a key of 2 to 7 bytes. Key and value fit in the place, so no row is long. The kernel's judge refuses an array until step B11, so when the judge joins the frame, at step B8 since step B6 (DESIGN 7.2), the rows' `tags` become a text, and best then works on rows a little different from its own (crates/kernel/DESIGN.md, B6's row).
- **The asks:** whole-row sets only. A step is 256 asks, and a round is 2,000 steps, so 512,000 records. Each ask goes to a row drawn as best's feeder draws one (its xorshift), with its own value (best's `put_row`, read once by `wire`'s strict read to check it is a value as SHAPES 4 writes it) and its own version. All of it is built before any clock starts.
- **A step:** the 256 keys are hashed; then their key index entries are touched, then both cache lines of their places, each pass over all 256 before the next, so the cache misses overlap. Then each key is found in the key index, compared with its place's key, and its whole value and its version are set.

Four forms run that frame on the same asks. Each round runs all four, one after another, and the form that goes first moves on by one each round:

| Form | What it is |
|---|---|
| `words` | the kernel's store parts: `Chunks`, `Share`, `Index`, `Big` and `Place`, with places in words |
| `bytes` | the same parts and the same step, with the kernel's place written as bytes (`bytes/`, the crate `place-bytes`) |
| `best` | best's `Store2` through its public pieces, `Rows::find_all` then `Rows::apply_ops`, with notices off and keys hashed first (`warm_mode` 1, best's stacked form) |
| `cold` | `words` with no warming, on a store of its own: each key hashed, found and set in turn. It has no bar; it says what the warming is worth |

Each form has its own store, so no form starts a round on places another form has just brought into the cache. (Until step B3's review, `cold` ran on `words`' store and went just before it in three rounds of four, which gave `words` a warm start the other forms did not get.) The check after the untimed round compares `cold`'s own store with the others too, so a `cold` that ran on `words`' store again would leave its own store unwritten and stop the bench there, before any round is timed; `plants.mjs` plants that and wants it so.

**PK1** is `words` over `best`, round by round; the median of the rounds is the reading. Its bar is 1.8. **PK8** is `words` minus `bytes`, in nanoseconds a record, the same way. Its bar is 48 ns. Both bars were written in DESIGN 5.6 before the first timed run.

**What the frame leaves to later steps.** Each part joins the kernel's frame at the step that builds it, and best's matching piece joins best's frame at the same time, so the frame stays like for like (DESIGN 5.6):

| Left out at B3 | Kernel's step | Best's matching piece | Pin |
|---|---|---|---|
| the fold, field writes in place, the apply from bytes | B4 | `apply_ops` on field writes | PK3, PK4 |
| the judge: the ask read, the guards, the verdict; the log end, the overlay, the streams | built at B5, joins at B8 (DESIGN 7.2) | `judge::parse`, `Judge::decide` | PK1, CP3 |
| the batch, its seal with the CRC, the tail, the commit; the leader's apply from tail rows, with the fold and the notices | built at B6, joins at B8 (DESIGN 7.2) | `Judge::encode_in_place` (its CRC off); notices on (lean) | PK1, PK5 |
| the take and saved copies | B8 | its take | both take every step |
| 10,000 rows; the apply after a lag (cold places) | B10 | | PK2, PK6 |

PK3's and PK4's bars are open (DESIGN 7.2): the rule 5.6 gives does not yield a number. Step B4 built the fold and the notices, but a copy reaches them then only through a follower's apply from the log's bytes, PK4's frame; the leader's step PK1 times calls them from tail rows, at B6. So PK1's frame is as B3 left it through B4, and the fold and the notices join it at B6 (DESIGN 5.6). Step B5 built the judge, with its warming, but the frame stays as B3 left it through B5 too: nothing empties the open batch, the waiting answers or the kept answers before step B6's seal and commit, so a round of 512,000 asks through the judge would grow them while the clock runs. The judge, best's judging pieces and the end of the bench's own warming were to join the frame together at B6 (DESIGN 5.6). They did not, so the frame is still step B3's: see "Readings at step B6" below, and the open point in DESIGN 7.2.

## Like for like

DESIGN 5.6 lists what keeps the two sides like for like. Here is how the bench holds each:

- **The release profile** is the workspace's: opt-level 3, overflow checks on, no link-time optimisation, no debug info. `Cargo.toml` copies it.
- **Best runs with huge pages off.** Best asks for huge pages only through `os::advise_huge`, which the bench never calls. The box's setting is `madvise`, and each run reports 0 kB of huge pages for the whole process.
- **Both build their asks before the clock starts**: keys, values, versions, and best's `Op` records with everything but the slot, which best's `find_all` gives inside the frame.
- **Best is driven through its public pieces**, `find_all` and `apply_ops`.
- **Both take every step**: neither side has a take in the find and set frame. The kernel's take, built at step B8, is timed in the reading of the whole step below.
- **CP6**: the bench does not build if the kernel's switch or tally is on (`kernel::SWITCHED`, `kernel::TALLIED`, checked at compile time).
- **The same work**: before the timed rounds, one round of each form runs, and every row's value and version is compared across the four stores.

**The place in bytes** (`bytes/`) is written line for line after the kernel's `place.rs` and `chunks.rs`: the same layout, the same `Index` and `Big`, the same chunk size. Only the key compare and the value's copy work on bytes where the kernel packs words. It is a crate of its own, so both place forms are called across a crate line, and they are called alike: where the compiler inlines a small function of the kernel's into the bench by itself, the byte form's twin is marked `#[inline]` (`calls.mjs` checks it).

### Two limits

1. **Calls across a crate line.** For PK1 this leans against the kernel, so PK1 holding here holds with room. With no link-time optimisation, most of the bench's calls into the kernel are real calls: the hash, `KeyWords::pack`, `Chunks::place`, `Place::key_is` and `set_value`, several a record. Best does its whole step inside two calls. The compiler still inlines a few small functions across the line by itself: `Place::word`, `here_applied` and `set_applied`. For PK8 the two place forms must pay the same calls, so the byte form's twins of those three, and the helpers they call, are marked `#[inline]`. Before that fix the byte form paid about three calls a record the kernel's did not, and PK8 read too low.

   `calls.mjs` checks it in the built bench. Each form's round is a function of its own that is never inlined (`words_round`, `bytes_round`), so each form's timed loop is one piece of machine code; every form pays that one call a round of 512,000 records. From each round it counts each call into the bench's own code, which it follows (its steps and closures, and the kernel's generic code made for them, such as `Index::find` with the closure that compares a key), into the twin types (`Place`, `Chunks`, `Share` and their byte twins) and into the store parts both forms share (`Index`, `index::hash`, `Big`). The two rounds must make the same calls, each as many times, twin for twin, but `KeyWords::pack`, which only words need. Today each round's code holds 7 such calls: `Chunks::place` 3 (two in the warming, one in the key compare), and `place_mut`, `key_is`, `set_value` and the hash one each; the words round also holds `KeyWords::pack`. A call through an address it cannot trace back to a function fails it, never passes. Until the check of step B3's fixes it read only which methods had a function of their own anywhere in the bench, so a twin left a call in the timed loop passed it whenever the kernel's twin was made a function somewhere else. `plants.mjs` plants four such mistakes, one at a time, in a copy of the bench (and a fifth of another kind, on `cold`'s store: see "What the frame covers"), and wants `calls.mjs` to catch each and to pass the bench with no plant, and `run.sh` to stop before the bench on the fourth, the kernel's `Place::word` kept a call, and to stamp that run `with changes not committed` for a file the commit does not hold. The second plant is that blind spot: the byte form's `set_applied` left a call, and the kernel's taken as a function pointer outside the timed loop. The old `calls.mjs` passed it. Built once with link-time optimisation, PK1 read 1.224 against 1.351 to 1.429 without, while PK8 read 20.3 ns, about as without (below): the crate line now leans only on PK1. The kernel's own judge (B5) will call these inside its crate.
2. **The warming is the bench's.** It may lean either way. DESIGN 0, pick 3, puts hash-first warming inside the judge's `Input::Asks`, which step B5 built; the bench does not reach the judge yet (above). Until then the bench builds it from the kernel's public pieces: `Index::find` with a test that takes the first entry of the hash, then `Place::word` of words 4 and 15. Best's warming touches the same things (`warm_split`, then `warm_slots`).

At step B3 a first try warmed only the first cache line of each place, where best warms both, and it read PK1 past the bar. It was fixed before any run was kept, and it is not kept as a file, so no number of it is given here.

## Readings at step B3 (provisional, V5-41)

Eight runs on 2026-12-04, from 05:46 to 05:55 UTC, at commit `3cd718c`, with the box's load under 1 (on 4 cores). Between them ran the dial tries below, and after the first five one look with link-time optimisation. Each run is 21 rounds with the forms in turn; each number is the median of the rounds, in nanoseconds a record. Each run's whole output, stamped by `run.sh`, is in `results/`.

These replace the readings step B3 first recorded, whose files git's history keeps. Those runs called the byte form with about three calls a record more than the kernel's, so PK8 read too low (12.4 to 14.7 ns in its kept runs), and they ran `cold` on `words`' store just before `words` (see "Like for like").

| Run | words | bytes | best | cold | PK1 (bar 1.8) | PK8 (bar 48 ns) | cold over words |
|---|---|---|---|---|---|---|---|
| [1](results/run-1.txt) | 144.6 | 117.1 | 103.5 | 283.3 | 1.381 | 23.8 ns | 1.856 |
| [2](results/run-2.txt) | 129.8 | 109.0 | 94.1 | 245.8 | 1.357 | 20.7 ns | 1.818 |
| [3](results/run-3.txt) | 137.8 | 116.9 | 102.8 | 284.2 | 1.351 | 24.1 ns | 2.039 |
| [4](results/run-4.txt) | 142.4 | 127.2 | 100.9 | 279.0 | 1.414 | 22.4 ns | 1.894 |
| [5](results/run-5.txt) | 136.7 | 111.4 | 98.9 | 265.9 | 1.401 | 25.3 ns | 1.821 |
| [6](results/run-6.txt) | 139.0 | 111.5 | 97.3 | 245.3 | 1.429 | 25.8 ns | 1.752 |
| [7](results/run-7.txt) | 131.6 | 107.9 | 95.9 | 235.2 | 1.379 | 22.7 ns | 1.803 |
| [8](results/run-8.txt) | 134.5 | 111.7 | 96.9 | 246.4 | 1.363 | 22.1 ns | 1.846 |
| [with link-time optimisation](results/lto-look.txt), not a pin | 122.9 | 100.7 | 99.1 | 242.7 | 1.224 | 20.3 ns | 1.957 |

- **PK1 holds**: the kernel's find and set takes 1.35 to 1.43 times best's. Inside one run a form's rounds spread widely (`words` from 129.5 to 210.4 ns in run 6), which is why the reading is a median of ratios taken round by round. It reads a little higher than step B3's first kept runs (1.329 to 1.333), as the review's note on `cold`'s store foretold; one form's runs drift on this box, so how much of that is the store and how much the box is not known.
- **PK8 holds**: places in words cost 21 to 26 ns a record more than places in bytes, 1.19 to 1.23 times, inside the 10 to 48 ns of DESIGN 2.3's scratch loop. With link-time optimisation, where both forms are inlined, it reads 20.3 ns, about the same.
- **Warming is worth 1.75 to 2.04 times** at a million rows: without it, each record waits for its index entry and its place in turn. The judge must keep hash-first warming when it is built (B5).
- Best's 94 to 104 ns here is find and set only. Best's README gives 242 ns a record for its kernel thread's whole step, which does much more.

**Three runs after the check of step B3's fixes**, on 2026-12-04 from 07:05 to 07:07 UTC at commit `9cf3378`, with the box's load under 1. There each form's round became a function of its own (see "Two limits"), which adds one call a round of 512,000 records to every form, and `run.sh` ran `calls.mjs` first, so each file holds its call counts:

| Run | words | bytes | best | cold | PK1 (bar 1.8) | PK8 (bar 48 ns) | cold over words |
|---|---|---|---|---|---|---|---|
| [9](results/run-9.txt) | 135.6 | 116.2 | 102.2 | 267.8 | 1.327 | 19.1 ns | 1.957 |
| [10](results/run-10.txt) | 138.5 | 112.9 | 98.7 | 274.8 | 1.402 | 25.8 ns | 1.944 |
| [11](results/run-11.txt) | 135.0 | 113.8 | 96.2 | 261.9 | 1.396 | 19.8 ns | 1.903 |

They read inside the eight runs' spread but for PK1's 1.327 and PK8's 19.1 and 19.8 ns, which read a little under it, so the change moved no reading past this box's noise. The pages' ranges stay the eight runs'; the eleven kept runs together read PK1 1.327 to 1.429 and PK8 19.1 to 25.8 ns. Until step B6 a review reads PK1's part frame against the eleven: the middle of three new kept runs above 1.429 is a rise to look into, not a failed pin (DESIGN 5.6).

## Readings at step B4 (provisional, V5-41)

Step B4 built the fold and the apply from bytes, which this frame does not reach (above), so the frame is as step B3 left it. No file the timed rounds run changed: `place.rs`, `chunks.rs`, `index.rs` and `big.rs` are as at `9cf3378`, and `calls.mjs` counts the same 7 calls. Three runs on 2026-12-04 from 08:17 to 08:19 UTC at commit `be1889d`, the step's last before them. The box's load was 1.1 to 1.5 at their starts, the tail of the step's long simulator runs, which had just ended; step B3's runs started under 1.

| Run | words | bytes | best | cold | PK1 (bar 1.8) | PK8 (bar 48 ns) | cold over words |
|---|---|---|---|---|---|---|---|
| [12](results/run-12.txt) | 138.4 | 116.1 | 102.0 | 304.3 | 1.356 | 24.4 ns | 2.079 |
| [13](results/run-13.txt) | 172.7 | 140.7 | 108.8 | 345.6 | 1.396 | 28.0 ns | 2.112 |
| [14](results/run-14.txt) | 146.2 | 116.7 | 104.2 | 307.2 | 1.396 | 30.8 ns | 2.143 |

- **No rise in PK1's part frame**: the middle of the three reads 1.396, under 1.429, the highest of the eleven runs kept at step B3 (DESIGN 5.6).
- **PK8 holds**, at 24.4 to 30.8 ns under its bar of 48, but two runs read above the eleven runs' 19.1 to 25.8 ns, and `cold` over `words` reads 2.08 to 2.14, above 1.75 to 2.04. Run 13 is slower in every form.
- A fourth run at the same commit, made just after, with the load at 0.5, read PK1 1.443 and PK8 34.4 ns ([15](results/run-15.txt): `words` 163.5, `bytes` 112.0, `best` 104.8, `cold` 328.4, `cold` over `words` 2.030). The reading above takes the first three, as DESIGN 5.6 says; the fourth is kept and given since it was made.
- To tell the code from the box, the two commits then ran in turn, from copies of the tree: `9cf3378`, step B3's last kept runs, then `be1889d`, three times each. There they read alike: PK1 1.357 to 1.383 at step B3 and 1.360 to 1.397 at step B4, PK8 22.4 to 25.9 ns and 20.9 to 25.4 ns ([`in-turn-*.txt`](results)). PK1 read a little higher at step B4 in each of the three pairs, by 0.003 to 0.024, inside both spreads, and step B4 always ran second; a gap that small this box cannot tell from noise. So the higher readings above read as the box's, not step B4's code's *(measured, provisional: six runs, three of each, in turn)*.

| In turn | words | bytes | best | cold | PK1 | PK8 | cold over words |
|---|---|---|---|---|---|---|---|
| `9cf3378`, 1 | 146.3 | 119.5 | 105.2 | 293.1 | 1.365 | 25.9 ns | 2.003 |
| `be1889d`, 1 | 139.2 | 113.0 | 99.9 | 271.2 | 1.389 | 22.5 ns | 1.980 |
| `9cf3378`, 2 | 147.9 | 118.5 | 103.8 | 298.9 | 1.383 | 23.8 ns | 1.981 |
| `be1889d`, 2 | 138.1 | 114.7 | 101.8 | 305.8 | 1.397 | 25.4 ns | 2.111 |
| `9cf3378`, 3 | 135.8 | 113.7 | 99.6 | 259.0 | 1.357 | 22.4 ns | 1.927 |
| `be1889d`, 3 | 135.5 | 115.7 | 101.5 | 289.4 | 1.360 | 20.9 ns | 2.039 |

The pages' ranges stay the eight runs' of step B3. The fifteen runs kept on this frame at a commit, runs 1 to 15, read PK1 1.327 to 1.443; the four at step B4's commit read 1.356 to 1.443. Step B5 was to grow the frame (the judge, with its warming) and start its own kept runs; it did not grow it (below), so its runs read against these fifteen.

## Readings at step B5 (provisional, V5-41)

Step B5 built the judge, its tables and the open batch, but the frame is as step B3 left it (above, and DESIGN 5.6), with the bench's own warming. One file the timed rounds run changed: `index.rs`, where each of the 64 tables now counts its own changes, so a hole the judge's warming found stays good while other tables change (commit `613e7ed`). A find on a known key, which is all the frame does, reads no count, and each table's record grew by one word. `calls.mjs` counts the same 7 calls. Three runs on 2026-12-04 from 12:01 to 12:03 UTC at commit `00988e5`, the step's last before them, with no other build running. The box's load was 0.2 to 0.8 at their starts.

| Run | words | bytes | best | cold | PK1 (bar 1.8) | PK8 (bar 48 ns) | cold over words |
|---|---|---|---|---|---|---|---|
| [16](results/run-16.txt) | 139.3 | 117.2 | 101.1 | 292.7 | 1.375 | 23.5 ns | 2.068 |
| [17](results/run-17.txt) | 133.1 | 108.6 | 96.3 | 259.5 | 1.381 | 23.3 ns | 1.985 |
| [18](results/run-18.txt) | 133.0 | 109.9 | 97.8 | 259.3 | 1.357 | 22.8 ns | 1.942 |

- **No rise in PK1's part frame**: the middle of the three reads 1.375, under 1.443, the highest of the fifteen runs kept on this frame, and under 1.429, the highest of step B3's eleven (DESIGN 5.6).
- **PK8 holds**, at 22.8 to 23.5 ns under its bar of 48, inside step B3's eleven runs' 19.1 to 25.8 ns. `cold` over `words` reads 1.94 to 2.07, about B3's 1.75 to 2.04.
- **PK1 does not yet read the judge.** The step asked that the judge's warming replace the bench's, so PK1 would read the judge's. It was not done at B5 (above): these runs check only that the change to `index.rs` moved nothing. It is an open point until B6 (DESIGN 7.2).

The eighteen runs kept on this frame at a commit, runs 1 to 18, read PK1 1.327 to 1.443.

## Readings at the check of step B5's review fixes (provisional, V5-41)

The check of step B5's review fixes changed the judge, the open batch and the key index. The frame reaches only the index. In `index.rs` the walk of a probe became the index's own function, so it can count the slots it reads when the tally is built; the bench builds the kernel without the tally, so a find runs the same code as before. `reserve` now counts each key of a step once, and the frame does not call it. `calls.mjs` counts the same 7 calls. Three runs on 2026-12-04 from 16:59 to 17:01 UTC at commit `52b8b3e`, the last before them, with no other build running. The box's load was 1.05 to 1.19 at their starts, the tail of the check's other gates, which had ended.

| Run | words | bytes | best | cold | PK1 (bar 1.8) | PK8 (bar 48 ns) | cold over words |
|---|---|---|---|---|---|---|---|
| [19](results/run-19.txt) | 139.2 | 115.0 | 100.7 | 279.1 | 1.385 | 25.0 ns | 2.011 |
| [20](results/run-20.txt) | 141.8 | 114.0 | 101.4 | 266.9 | 1.410 | 26.0 ns | 1.907 |
| [21](results/run-21.txt) | 133.3 | 109.9 | 96.8 | 251.4 | 1.367 | 23.3 ns | 1.875 |

- **No rise in PK1's part frame**: the middle of the three reads 1.385, under 1.429, the highest of step B3's eleven, and under 1.443, the highest of the eighteen kept runs (DESIGN 5.6). All three read inside the eighteen runs' 1.327 to 1.443.
- **PK8 holds**, at 23.3 to 26.0 ns under its bar of 48. Run 20's 26.0 ns reads just above step B3's eleven runs' 19.1 to 25.8 ns and inside the eighteen runs' 19.1 to 34.4 ns. `cold` over `words` reads 1.88 to 2.01, inside the eighteen runs' 1.75 to 2.14.
- **PK1 still does not read the judge**, as at step B5 (above): these runs check only that the change to `index.rs` moved nothing.

The twenty-one runs kept on this frame at a commit, runs 1 to 21, read PK1 1.327 to 1.443.

## Readings at step B6 (provisional, V5-41)

Step B6 built the seal with its checksum, the tail, the commit and the apply from tail rows. It was to grow PK1's frame to the whole step: the judge with its warming, best's `judge::parse`, `Judge::decide` and `Judge::encode_in_place`, the rows' `tags` written as a text, and the end of the bench's own warming (DESIGN 5.6, B6's row). It did not, so the frame is still step B3's, and these runs check only that step B6 moved nothing in it. Two things held it back:

- **The window of notices.** The apply from tail rows makes one notice a record, and each goes into the group's window, which only step B8's take empties. A round of 512,000 records through the whole step would grow the window inside the clock, a cost best does not pay, and 21 rounds would leave about 10.7 million notices in it.
- **The work before the first kept run.** Best's whole step has to be built in the bench beside the kernel's, and DESIGN's B6 row asks first for the two cuts it names: the walk of each value for left-out tags, and the stream table's probe, which the warming does not touch. Each is a change on the kernel's hot path with runs of its own. Neither was made at B6.

So the judge in PK1's frame is still open (DESIGN 7.2). It now closes at step B8, whose take empties the window, so a round can run the whole step through the kernel's door and take every step as best does.

No file the timed rounds run changed in a way the bench builds: B6's only lines in `chunks.rs`, `index.rs` and `big.rs` are each one's room, built only with the tally, which the bench refuses (CP6). `calls.mjs` counts the same 7 calls. Three runs on 2026-12-04 from 18:20 to 18:23 UTC at commit `c0fc179`, the step's last before them, with no other build running. The box's load was 0.1 to 0.5 at their starts.

| Run | words | bytes | best | cold | PK1 (bar 1.8) | PK8 (bar 48 ns) | cold over words |
|---|---|---|---|---|---|---|---|
| [22](results/run-22.txt) | 195.9 | 159.6 | 132.3 | 391.6 | 1.446 | 28.2 ns | 2.010 |
| [23](results/run-23.txt) | 165.0 | 150.6 | 129.3 | 330.0 | 1.421 | 25.5 ns | 2.009 |
| [24](results/run-24.txt) | 145.6 | 115.6 | 101.6 | 281.2 | 1.413 | 28.5 ns | 1.936 |

- **No rise in PK1's part frame**: the middle of the three reads 1.421, under 1.443, the highest of the twenty-one runs kept on this frame before them (DESIGN 5.6). Run 22 alone reads 1.446, just above it. Its rounds spread wide, and so did run 23's: `best` reads 132.3 and 129.3 ns at the median, where the twenty-one runs read 94.1 to 108.8, and 95.6 and 97.3 at their lows. Every form's median read slower in those two runs, by a fifth to a half, and the ratio moved far less.
- **PK8 holds**, at 25.5 to 28.5 ns under its bar of 48. Runs 22 and 24 read above step B3's eleven runs' 19.1 to 25.8 ns and inside the twenty-one runs' 19.1 to 34.4 ns. `cold` over `words` reads 1.94 to 2.01, inside the twenty-one runs' 1.75 to 2.14.
- **PK1 still does not read the judge**, nor the seal, the tail or the apply from tail rows.
- **PK5 and PK6 have no frame yet**, so neither has its first green run. PK5 times `wire::crc` alone over the same sealed batches, and the bench seals none until the judge and the seal join it; PK6 times the apply after a lag, which joins at B10 (the table in "What the frame covers").

The twenty-four runs kept on this frame at a commit, runs 1 to 24, read PK1 1.327 to 1.446.

## The whole step, a reading (since step B6's review)

Step B6's review found that no timed number covered what steps B5 and B6 built, and that the window held back only a whole step in PK1's frame, not a reading of the step's parts. So after the counted readings the bench times the kernel's whole leader step through its one door, part by part (`src/step.rs`). It is a reading, not a pin: it has no bar, it never fails a run, and PK1 stays as it is until step B8 (DESIGN 7.2).

- **The kernel's step**, at a million rows `u0` to `u999999`, made through the door before any clock starts, in a group of 4,096 slots. Each step of 256 whole-row sets on known keys (the pins' keys and draw, the rows' `tags` a text) runs: the **ask read**, each ask's bytes read by `wire` as SHAPES 7.5 writes them, as the shell will read them, with the caller's count of its writer's numbers; the **judge** (`Input::Asks`, with its warming); the **seal** (`Input::Seal`, the head and the CRC); **appended** and **committed**, which let the step's answers go; the **apply** of the batch just sealed, from the tail rows; and, since step B8, the **take** (`Input::Take`), which hands the step's notices on, with no listener, so with no bytes. Each part is timed on its own. The step checks that every ask is taken, its answer let go at the commit, and that the take hands on one notice a record.
- **Writers**: 1, 8 or 64, each one stream, the asks dealt to them in turn. A writer's stream has an entry in each slot it writes, with its kept answers, so the stream table holds about 4,096 entries a writer.
- **Best's whole step** is its own kernel thread's step (`engine::Kernel::step`), with its stacked ways but the link thread and huge pages (`O_INPLACE`, `O_SLOTS`, `O_WARM2`, `O_LEAN`), on its own rows. Its feeder makes its asks inside the step, so that part is taken out. Its asks carry a version guard, so the second ask of a row in one step is refused, a few in 10,000; the kernel's carry none. Its parts are its own counters.
- **What is inside the clock on both sides**: since step B8 the kernel takes each step, so its window of notices empties each step. Best's list of notices still grows by one a record through the rounds, as in its own runs; until step B8 the kernel's window grew too. So the reading runs 5 timed rounds after one untimed, not the pins' 21, and the four forms (three writer counts and best) run in turn, the first moving on by one each round.

The ratio is the kernel's whole step over best's, round by round, the median taken. Best's 242 ns a record in its own README is the same step on its own harness. PK1's bar of 1.8 was derived for "judge, seal (CRC on), apply" against that step, and names no writer count; which count it holds at is the owner's (DESIGN 7.3 item 8).

## Readings after step B6's review (provisional, V5-41)

Three runs on 2026-12-04 from 21:30 to 21:32 UTC at commit `5c075b9`, the commit that added the reading of the whole step, with no other build running. The box's load was 0.2 to 0.8 at their starts. `calls.mjs` counts the same 7 calls.

The part frame, PK1's and PK8's, as before:

| Run | words | bytes | best | cold | PK1 (bar 1.8) | PK8 (bar 48 ns) | cold over words |
|---|---|---|---|---|---|---|---|
| [25](results/run-25.txt) | 134.8 | 109.3 | 94.5 | 260.9 | 1.425 | 26.0 ns | 1.951 |
| [26](results/run-26.txt) | 135.5 | 110.0 | 96.9 | 272.2 | 1.402 | 25.0 ns | 2.065 |
| [27](results/run-27.txt) | 134.5 | 111.2 | 96.9 | 266.8 | 1.402 | 25.9 ns | 1.946 |

The whole step, ns a record, and its ratio to best's whole step:

| Run | best | 1 writer | 8 writers | 64 writers |
|---|---|---|---|---|
| [25](results/run-25.txt) | 255.9 | 600.7, 2.347 | 1,088.6, 4.253 | 1,204.1, 4.733 |
| [26](results/run-26.txt) | 248.6 | 600.4, 2.436 | 1,019.1, 4.092 | 1,262.7, 4.836 |
| [27](results/run-27.txt) | 258.9 | 626.1, 2.352 | 1,080.6, 4.116 | 1,163.8, 4.658 |

Its parts, the middle of the three runs for each, ns a record:

| Part | 1 writer | 8 writers | 64 writers | best's part |
|---|---|---|---|---|
| ask read | 148.4 | 157.2 | 150.7 | inside its judge |
| judge | 269.0 | 507.2 | 578.0 | judge 183.4, its parse inside |
| seal | 40.5 | 39.0 | 39.2 | close 0.5, its CRC off |
| appended | 0.2 | 0.2 | 0.2 | |
| committed | 15.3 | 16.6 | 17.0 | answer 3.2 |
| apply | 129.1 | 361.9 | 418.7 | apply 65.1 |

- **No rise in PK1's part frame**: the middle of the three reads 1.402, under 1.446, the highest of the twenty-four runs kept on this frame before them. PK8 reads 25.0 to 26.0 ns, and `cold` over `words` 1.95 to 2.07, both inside the twenty-four runs' spread (19.1 to 34.4 ns, 1.75 to 2.14).
- **The whole step reads 2.35 times best's at one writer, 4.12 at 8 and 4.73 at 64** (the middle of three). PK1's bar of 1.8 leaves the kernel about 460 ns a record against best's 256 here; at one writer it takes about 600. The kernel's ask read and judge together take about 417 ns where best's judge, its parse inside, takes 183, and its apply 129 where best's takes 65; the seal's 40, most of it the CRC, is in what the bar was derived for. The reading has no bar, and this is a forecast for the owner, not a failed pin (DESIGN 7.3 item 8).
- **More writers cost the judge and the apply, not the rest.** From 1 writer to 64 the judge grows by about 310 ns a record and the apply by about 290, while the ask read, the seal and the commit stay flat. Each writer has a stream in each of the 4,096 slots it writes, each with two layers of kept answers, each layer a block of its own on the heap: at 64 writers that is 262,144 streams. In a scratch copy of the kernel, outside the repo, touching both layers' first kept answer in the judge's warming cut the apply at 64 writers from about 419 to about 250 ns, and touching the stream table's entry in the warming cut nothing; so the apply's cost from writers is the kept answers' blocks, and the judge's is not yet found *(measured once outside the repo, provisional)*. The same copy skipped the walk of each value for left-out tags and read the judge 20 to 40 ns lower at one writer, inside its runs' spread.

The twenty-seven runs kept on this frame at a commit, runs 1 to 27, read PK1 1.327 to 1.446.

## Readings after the check of step B6's review fixes (provisional, V5-41)

Three runs on 2026-12-04 from 23:06 to 23:08 UTC at commit `d01fce1`, the last fix after that check, with no other build running. The box's load was 1.05 to 1.26 at their starts; the first started just after a test build ended. `calls.mjs` counts the same 7 calls.

The part frame, PK1's and PK8's:

| Run | words | bytes | best | cold | PK1 (bar 1.8) | PK8 (bar 48 ns) | cold over words |
|---|---|---|---|---|---|---|---|
| [28](results/run-28.txt) | 141.3 | 114.7 | 101.2 | 308.4 | 1.378 | 25.1 ns | 1.993 |
| [29](results/run-29.txt) | 135.5 | 111.0 | 96.6 | 264.8 | 1.412 | 24.5 ns | 1.963 |
| [30](results/run-30.txt) | 137.5 | 113.7 | 101.0 | 276.8 | 1.382 | 24.5 ns | 1.949 |

The whole step, ns a record, and its ratio to best's whole step:

| Run | best | 1 writer | 8 writers | 64 writers |
|---|---|---|---|---|
| [28](results/run-28.txt) | 260.3 | 594.1, 2.329 | 1,021.1, 4.030 | 1,168.3, 4.590 |
| [29](results/run-29.txt) | 259.9 | 603.6, 2.358 | 984.5, 3.847 | 1,269.5, 4.528 |
| [30](results/run-30.txt) | 277.9 | 602.6, 2.168 | 1,080.0, 3.833 | 1,465.8, 4.394 |

Its parts, the middle of the three runs for each, ns a record:

| Part | 1 writer | 8 writers | 64 writers | best's part |
|---|---|---|---|---|
| ask read | 142.1 | 142.6 | 152.0 | inside its judge |
| judge | 274.3 | 471.0 | 610.3 | judge 186.5, its parse inside |
| seal | 41.1 | 39.4 | 40.3 | close 0.6, its CRC off |
| appended | 0.2 | 0.2 | 0.2 | |
| committed | 15.4 | 15.9 | 20.0 | answer 3.3 |
| apply | 130.9 | 350.5 | 431.2 | apply 67.1 |

- **No rise in PK1's part frame**: the middle of the three reads 1.382, under 1.446, the highest of the twenty-seven runs kept on this frame before them. PK8 reads 24.5 to 25.1 ns, and `cold` over `words` 1.95 to 1.99, both inside the twenty-seven runs' spread (19.1 to 34.4 ns, 1.75 to 2.14).
- **The whole step over six kept runs**, runs 25 to 30: 2.17 to 2.44 times best's at one writer, 3.83 to 4.25 at 8 and 4.39 to 4.84 at 64. The check of step B6's review fixes made three more runs from a copy of the tree, not kept here (`run.sh` stamped them `commit none`), which read 2.15 to 2.20, 3.32 to 3.60 and 4.30 to 4.48 *(measured outside the repo, provisional)*.
- **The 8-writer reading is soft.** Over those nine runs it moves by about a quarter, from 3.32 to 4.25, where the other two move by about an eighth. At 8 writers the judge and the apply are what move, from 388 to 512 ns and from 265 to 369 ns a record: the two parts that more writers cost (the readings after step B6's review). Why 8 writers move more than 64 is not found. So the forecast to the owner gives each count's spread over the kept runs, not the middle of three (DESIGN 7.3 item 8).

The thirty runs kept on this frame at a commit, runs 1 to 30, read PK1 1.327 to 1.446.

## Readings at step B7 (provisional, V5-41)

Three runs on 2026-12-05 from 00:57 to 01:00 UTC at commit `f3d980e`, step B7's last, with no other build running. The box's load was 0.75 to 1.11 at their starts. `calls.mjs` counts the same 7 calls. Step B7 changed the apply a leader runs from its tail rows (after a dropped proposal it applies its own batches from rows), which is inside the whole step's reading, not the part frame.

The part frame, PK1's and PK8's:

| Run | words | bytes | best | cold | PK1 (bar 1.8) | PK8 (bar 48 ns) | cold over words |
|---|---|---|---|---|---|---|---|
| [31](results/run-31.txt) | 119.0 | 98.6 | 87.5 | 225.7 | 1.364 | 21.8 ns | 1.866 |
| [32](results/run-32.txt) | 121.5 | 101.1 | 89.5 | 240.2 | 1.364 | 21.1 ns | 1.980 |
| [33](results/run-33.txt) | 124.4 | 102.3 | 91.4 | 236.6 | 1.359 | 22.3 ns | 1.887 |

The whole step, ns a record, and its ratio to best's whole step:

| Run | best | 1 writer | 8 writers | 64 writers |
|---|---|---|---|---|
| [31](results/run-31.txt) | 239.5 | 545.5, 2.277 | 867.3, 3.620 | 1,117.1, 4.663 |
| [32](results/run-32.txt) | 239.1 | 559.4, 2.302 | 859.1, 3.563 | 1,096.4, 4.588 |
| [33](results/run-33.txt) | 237.7 | 544.8, 2.375 | 812.1, 3.373 | 1,119.3, 4.708 |

Its parts, the middle of the three runs for each, ns a record:

| Part | 1 writer | 8 writers | 64 writers | best's part |
|---|---|---|---|---|
| ask read | 133.2 | 136.9 | 137.6 | inside its judge |
| judge | 245.8 | 397.6 | 529.0 | judge 170.3, its parse inside |
| seal | 38.2 | 37.5 | 37.3 | close 0.5, its CRC off |
| appended | 0.2 | 0.2 | 0.2 | |
| committed | 14.2 | 14.9 | 15.7 | answer 2.9 |
| apply | 115.6 | 259.7 | 393.4 | apply 63.5 |

- **No rise in PK1's part frame**: the middle of the three reads 1.364, under 1.446, the highest of the thirty runs kept on this frame before them. PK8 reads 21.1 to 22.3 ns, and `cold` over `words` 1.87 to 1.98, both inside the thirty runs' spread (19.1 to 34.4 ns, 1.75 to 2.14).
- **The whole step reads inside the six kept runs before it, or under.** 2.28 to 2.38 times best's at one writer (runs 25 to 30: 2.17 to 2.44), 3.37 to 3.62 at 8 (3.83 to 4.25 there; the three runs not kept at the check of step B6's fixes read 3.32 to 3.60) and 4.59 to 4.71 at 64 (4.39 to 4.84). The box read faster in these runs than in runs 25 to 30, best's whole step 238 to 240 ns where it was 249 to 278, so the ratios are what to compare, not the nanoseconds.

The thirty-three runs kept on this frame at a commit, runs 1 to 33, read PK1 1.327 to 1.446.

## Readings at step B8 (provisional, V5-41)

Three runs on 2026-12-05 from 06:05 to 06:07 UTC at commit `2346796`, the bench's change for step B8, with no other build running. The box's load was 0.18 to 0.80 at their starts. `calls.mjs` counts the same 7 calls. Step B8 built the take, the listen and the reads as of the last take. The part frame does not reach them. The whole step's reading now ends each step with the take, timed as a part of its own, so the kernel's window of notices no longer grows inside the clock.

The part frame, PK1's and PK8's:

| Run | words | bytes | best | cold | PK1 (bar 1.8) | PK8 (bar 48 ns) | cold over words |
|---|---|---|---|---|---|---|---|
| [34](results/run-34.txt) | 124.0 | 104.5 | 91.9 | 237.2 | 1.371 | 20.6 ns | 1.894 |
| [35](results/run-35.txt) | 126.5 | 103.7 | 92.3 | 234.6 | 1.380 | 24.7 ns | 1.830 |
| [36](results/run-36.txt) | 132.5 | 109.2 | 95.4 | 260.3 | 1.392 | 23.2 ns | 1.939 |

The whole step, ns a record, and its ratio to best's whole step:

| Run | best | 1 writer | 8 writers | 64 writers |
|---|---|---|---|---|
| [34](results/run-34.txt) | 255.3 | 608.8, 2.298 | 870.7, 3.572 | 1,187.7, 4.741 |
| [35](results/run-35.txt) | 245.3 | 559.1, 2.261 | 951.6, 3.780 | 1,166.9, 4.756 |
| [36](results/run-36.txt) | 278.6 | 650.9, 2.049 | 986.2, 3.472 | 1,180.8, 4.232 |

Its parts, the middle of the three runs for each, ns a record:

| Part | 1 writer | 8 writers | 64 writers | best's part |
|---|---|---|---|---|
| ask read | 145.1 | 143.6 | 147.6 | inside its judge |
| judge | 275.0 | 441.2 | 568.9 | judge 178.9, its parse inside |
| seal | 38.3 | 38.2 | 38.3 | close 0.5, its CRC off |
| appended | 0.2 | 0.2 | 0.2 | |
| committed | 15.9 | 16.3 | 17.3 | answer 3.1 |
| apply | 123.9 | 312.7 | 404.2 | apply 73.3 |
| take | 0.2 | 0.2 | 0.3 | none: its list grows |

- **No rise in PK1's part frame**: the middle of the three reads 1.380, under 1.446, the highest of the thirty-three runs kept on this frame before them. PK8 reads 20.6 to 24.7 ns, and `cold` over `words` 1.83 to 1.94, both inside the earlier runs' spread (19.1 to 34.4 ns, 1.75 to 2.14).
- **The take costs about 0.2 ns a record.** With no listener it hands on the notices without their bytes, and swaps two buffers.
- **The whole step reads inside the nine kept runs before it, or under.** 2.05 to 2.30 times best's at one writer (runs 25 to 33: 2.17 to 2.44), 3.47 to 3.78 at 8 (3.37 to 4.25) and 4.23 to 4.76 at 64 (4.39 to 4.84). The box read slower than in step B7's runs, best's whole step 245 to 279 ns where it was 238 to 240, so the ratios are what to compare, not the nanoseconds. The whole step is still over PK1's bar of 1.8 at every writer count by this reading: a forecast, not a failed pin (DESIGN 7.2 and 7.3 item 8).

The thirty-six runs kept on this frame at a commit, runs 1 to 36, read PK1 1.327 to 1.446.

## `equals` on wide rows

`wire::value::equals` on an object of `n` keys against the same keys in reverse order, timed against the strict read of the reversed one, with a warm room for its keys. Many calls are timed in each block, the two in turn, 15 rounds; the reading is the median of the rounds' ratios.

| Keys | equals | strict read | equals over read |
|---|---|---|---|
| 17 | 1.36 to 1.67 µs | 0.71 to 0.79 µs | 1.88 to 2.04 |
| 64 | 6.3 to 8.1 µs | 2.2 to 2.8 µs | 2.78 to 3.01 |
| 300 | 43 to 47 µs | 10.7 to 11.4 µs | 3.92 to 4.30 |
| 10,000 | 2.45 to 2.78 ms | 0.45 to 0.50 ms | 5.35 to 5.62 |

The ranges are over the eight runs above. 17 keys is the first width `equals` looks up sorted. Inside one object its cost grows as `n log n` and the read's as `n`, so the ratio grows slowly with the width. Every width is far under the bar of 50 that `wire`'s test holds (`crates/wire/tests/value.rs`, at the same four widths). DESIGN gives no rule for a tighter bar, so none is set here; a tighter one is the owner's, an open point (DESIGN 7.2). This reads flat objects only: a deep row, its keys out of step at every level, costs more, and nothing bounds it yet (`equals`' comment in `crates/wire/src/value.rs`; DESIGN 7.2).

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

To see whether the frame tells the dials apart, the bench ran against copies of the kernel, each with one constant changed, made from commit `3cd718c` and not kept. The four tries ran one each between runs 1 and 5 above, in turn with them. The two that read above the runs as built ran again between runs 6 and 8. Each try's whole output is in `results/`, its first line naming the constant changed:

| Kernel | Run | words | best | PK1 | PK8 | What it holds at a million rows |
|---|---|---|---|---|---|---|
| 256 places a chunk | [1](results/dial-chunk-256.txt) | 134.5 | 95.4 | 1.413 | 22.6 ns | 3,907 chunks |
| 1,024 places a chunk, 64 tables (as built) | runs 1 to 8 | 129.8 to 144.6 | 94.1 to 103.5 | 1.351 to 1.429 | 20.7 to 25.8 ns | 977 chunks; 2,621,440 index slots (20 MiB), 32,768 to 65,536 a table |
| 4,096 places a chunk | [1](results/dial-chunk-4096.txt), [2](results/dial-chunk-4096-2.txt) | 153.3, 133.0 | 101.5, 97.0 | 1.467, 1.379 | 26.8, 24.2 ns | 245 chunks |
| 16 tables | [1](results/dial-tables-16.txt) | 150.0 | 104.3 | 1.398 | 22.5 ns | 2,228,224 index slots (17 MiB), 131,072 to 262,144 a table |
| 256 tables | [1](results/dial-tables-256.txt), [2](results/dial-tables-256-2.txt) | 154.5, 138.1 | 105.8, 97.6 | 1.451, 1.413 | 26.5, 25.4 ns | 2,863,104 index slots (21 MiB), 4,096 to 16,384 a table |

Every try's PK1 falls inside the eight runs' spread as built (1.351 to 1.429) but two first tries, 4,096 places a chunk (1.467) and 256 tables (1.451), and those two read inside it when run again (1.379 and 1.413). Every try's PK8 is within about 1 ns of the runs as built (20.7 to 25.8 ns). So find and set on known keys does not tell these values apart past the box's noise, no value read faster, and the first values stand. What does tell them apart is not in this frame: a chunk's size is the room a small region holds and does not use (128 KiB at 1,024 places), and a table's size is how much one doubling copies, a pause on the writer's thread (at a million rows a doubling makes a table of up to 512 KiB with 64 tables, 2 MiB with 16). Slice 1b's runs, with real regions and real growth, settle them. The pool of kept answers does not exist before step B5.

## Files

- `Cargo.toml`: the bench, its own workspace, the workspace's release profile.
- `src/main.rs`: the four forms, the check that they agree, the rounds, and the readings.
- `src/step.rs`: the reading of the whole step, the kernel's through its door at 1, 8 and 64 writers and best's.
- `bytes/`: the kernel's place written as bytes, for PK8 only.
- `calls.mjs`: the check that the two place forms are called alike in their timed rounds.
- `plants.mjs`: the mistakes `calls.mjs`, `run.sh` and the bench's check must catch, each planted in a copy of the bench; run it after a change to `calls.mjs`, to `run.sh`, to the bench's forms or either place form, or to the toolchain.
- `run.sh`: one run, stamped with its commit, toolchain, the call check and start, for `results/`; it stops before the bench if `calls.mjs` fails.
- `results/run-1.txt` to `run-8.txt`: the eight recorded runs at `3cd718c`, whole; `run-9.txt` to `run-11.txt`: the three at `9cf3378`, after each form's round became a function of its own; `run-12.txt` to `run-15.txt`: the four at `be1889d`, step B4's; `run-16.txt` to `run-18.txt`: the three at `00988e5`, step B5's; `run-19.txt` to `run-21.txt`: the three at `52b8b3e`, after the check of step B5's review fixes; `run-22.txt` to `run-24.txt`: the three at `c0fc179`, step B6's; `run-25.txt` to `run-27.txt`: the three at `5c075b9`, with the first reading of the whole step; `run-28.txt` to `run-30.txt`: the three at `d01fce1`, after the check of step B6's review fixes; `run-31.txt` to `run-33.txt`: the three at `f3d980e`, step B7's; `run-34.txt` to `run-36.txt`: the three at `2346796`, step B8's.
- `results/in-turn-*.txt`: step B3's commit `9cf3378` and step B4's `be1889d`, three runs of each in turn, from copies of the tree, so `run.sh` stamped `commit none`; each file's first line names the commit copied and its place in the turn.
- `results/lto-look.txt`: one run built with link-time optimisation, not a pin.
- `results/dial-*.txt`: the dial tries, each against a copy of the kernel with one constant changed. The copy was not a git checkout, so `run.sh` stamped `commit none`; each file's first line names the commit copied and the constant changed.
