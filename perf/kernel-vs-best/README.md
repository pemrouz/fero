# The kernel against best

This bench times the kernel against **best**, the Rust core that probe P4-perf found fastest ([probes/p4-perf/best](../../probes/p4-perf/best/README.md)). It is the bench of [crates/kernel/DESIGN.md](../../crates/kernel/DESIGN.md) 5.6, and it holds that section's timed relative pins: PK1 (the kernel's time over best's) and PK8 (places in words over places in bytes). It sits outside the workspace, with its own `[workspace]`, and it is never shipped.

**Every timed number on this page is provisional.** They come from a shared cloud box with 4 cores (V5-41). No quiet machine is bought: timed bars are judged on the owner's own laptop when it is on and idle, and readings here stay provisional (V5-47). The counted readings below are the same on every machine.

**The owner's answers on PK1, PK3 and PK4 (2026-12-06, V5-47).** PK1's bar stays 1.8, read at 1, 8 and 64 writers. One bounded round of cuts is made, and what still misses the bar after it is accepted for slice 1a and owed by the end of slice 1b. PK3's and PK4's bars are pinned from their first green reading at step B10, as PK5's and PK6's are, and may only get tighter.

## Run it

From the repo root:

```
cargo run --release --manifest-path perf/kernel-vs-best/Cargo.toml
```

A run takes about 90 seconds after the build, the last 40 or so PK1's frame, the whole step (before step B10's frames; see below). It ends `ok kernel-vs-best` when every bar holds. Otherwise it ends `FAIL kernel-vs-best`, and the lines above name the readings that went over their bars. A reading over its bar is a finding to look into, never a reason to loosen the bar. Since step B9a every run ends `FAIL kernel-vs-best` on PK1's three lines alone: the kernel's whole step is over PK1's bar at each writer count until the cuts (see "Readings at step B9a"). That is a finding and an open point (DESIGN 7.2), not a broken bench, and every other line must still read `ok`. Since step B10 PK2's three lines fail too: PK1's frame at 10,000 rows is past the same bar at each count (see "PK2 to PK6's frames since step B10"), a finding and an open point of its own, which the owner accepted for slice 1a as PK1's on 2026-12-07 (V5-48), owed by the end of slice 1b. A line of PK3 to PK6 over its bar on this cloud box is a provisional finding, written down with its numbers and judged on the owner's laptop (V5-48); it is never a reason to run again until it passes. Every other line must read `ok`, and a run takes about two and a half minutes after the build. PK1's and PK2's failing lines are still read for a rise: the middle of three new runs at each count, both ways, against the highest of their frame's kept runs, PK2's B10's (DESIGN 5.4 gate 9).

Then check that the two place forms are called alike, which PK8 needs (see "Two limits" below). It reads the calls each form's timed round makes in the built bench's machine code, with `objdump` and `nm`, and ends `ok calls` or `FAIL calls`. `run.sh` below runs it on every kept run:

```
node perf/kernel-vs-best/calls.mjs
```

With link-time optimisation, the second way PK1 is read since step B9a's review: a kept series of PK1's frame is runs as built and as many with link-time optimisation, in turn, and PK1 holds only when it holds both ways (see "What is not like for like", item 4). PK8 and the store frame are read as built. Until the check of that review's fixes this line said link-time optimisation was not how the pins are read:

```
CARGO_PROFILE_RELEASE_LTO=fat cargo run --release --manifest-path perf/kernel-vs-best/Cargo.toml
```

One side of PK1's frame alone, untimed, for cachegrind's counts (see "Where the time goes at step B9a"):

```
cargo run --release --manifest-path perf/kernel-vs-best/Cargo.toml -- count kernel 64 200
```

`count <side> <writers> <steps>` makes that side's store, runs one untimed round of 2,000 steps, then the given steps more, and says how many asks it took. The sides are `kernel` and `best`, and `kernel-client` and `best-client`, which run the same round and then only the client's part of each step, so a count can take the client out. Since stage M's review two more sides count PK4's frame, a follower's apply from bytes and its take, at one writer (give `1` for the writers): `follower` runs a leader and its follower through one untimed round, then the given steps, the follower applying each step's batch from its bytes and taking; `follower-leader` runs the same, but after the round the follower applies nothing, so only the leader runs. So `follower`'s count less `follower-leader`'s, both at 200 steps, is the follower's alone, over 51,200 records. They are here so that a count of the follower, which stage M's builder first made in a scratch copy of the bench, can be made again from the repo; a tree before them gets the same lines as a patch, which reads like for like (the kernel's DESIGN 6, stage M's review). The count mode runs outside every timed round.

To keep a run as a file, run it through `run.sh`, which first writes the commit (and whether anything the bench builds from has changes not committed or files the commit does not hold: this folder but `results/`, the crates, best, the root `Cargo.toml` and `rust-toolchain.toml`), the toolchain, whether link-time optimisation is on, the lines of `calls.mjs`, the time the run started and, since step B9a's review, how many cargo, rustc and valgrind processes were running on the box then, whoever started them (`builds at start`). If `calls.mjs` fails, `run.sh` stops there, before the bench starts, and exits 1, so no kept run is made from forms called unlike. Each file in `results/` was made so (the files made before the check of step B3's fixes have no `calls.mjs` lines, and their check for changes not committed saw only changed files in this folder, the crates and best, not new ones):

```
sh perf/kernel-vs-best/run.sh > perf/kernel-vs-best/results/run-1.txt
```

## What the frame covers at step B3

DESIGN 5.6 says the frames grow step by step. At step B3 the kernel has only its row store, so the frame is **find and set on known keys**:

- **The rows:** 1,000,000 rows `u0` to `u999999`. Each holds best's row, `{ name: 'user', n, tags: ['a', 'b'] }`, 30 to 32 bytes, under a key of 2 to 7 bytes. Key and value fit in the place, so no row is long. The kernel's judge refuses an array until step B11, so when the judge joins the frame, at step B8 since step B6 (DESIGN 7.2), the rows' `tags` become a text, and best then works on rows a little different from its own (crates/kernel/DESIGN.md, B6's row). The judge takes an array since step B11, but the text stays: every kept reading of PK1 and PK2 since the judge joined, and the owner's one round of cuts that reads them (V5-47), is on this frame, and a frame that moves inside that round would leave its readings with nothing to compare against. Going back to best's own rows is weighed when the round ends (crates/kernel/DESIGN.md, B11's row; a builder's line in STATUS).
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

**PK1** was `words` over `best`, round by round, the median of the rounds the reading, until step B9a. Since then that ratio is printed as the store frame's reading, with no bar, and PK1 reads the whole step (see "PK1's frame since step B9a"). Its bar is 1.8. **PK8** is `words` minus `bytes`, in nanoseconds a record, the same way. Its bar is 48 ns. Both bars were written in DESIGN 5.6 before the first timed run.

**What the frame leaves to later steps.** Each part joins the kernel's frame at the step that builds it, and best's matching piece joins best's frame at the same time, so the frame stays like for like (DESIGN 5.6):

| Left out at B3 | Kernel's step | Best's matching piece | Pin |
|---|---|---|---|
| the fold, field writes in place, the apply from bytes | B4 | `apply_ops` on field writes | PK3, PK4 |
| the judge: the ask read, the guards, the verdict; the log end, the overlay, the streams | built at B5, joins at B8 (DESIGN 7.2) | `judge::parse`, `Judge::decide` | PK1, CP3 |
| the batch, its seal with the CRC, the tail, the commit; the leader's apply from tail rows, with the fold and the notices | built at B6, joins at B8 (DESIGN 7.2) | `Judge::encode_in_place` (its CRC off); notices on (lean) | PK1, PK5 |
| the take and saved copies | B8 | its take | both take every step |
| 10,000 rows; the apply after a lag (cold places) | B10 | | PK2, PK6 |

PK3's and PK4's bars were open until the owner's answer (V5-47): the rule 5.6 gives does not yield a number, so each is pinned from its first green reading at step B10 and only tightens. Step B4 built the fold and the notices, but a copy reaches them then only through a follower's apply from the log's bytes, PK4's frame; the leader's step PK1 times calls them from tail rows, at B6. So PK1's frame is as B3 left it through B4, and the fold and the notices join it at B6 (DESIGN 5.6). Step B5 built the judge, with its warming, but the frame stays as B3 left it through B5 too: nothing empties the open batch, the waiting answers or the kept answers before step B6's seal and commit, so a round of 512,000 asks through the judge would grow them while the clock runs. The judge, best's judging pieces and the end of the bench's own warming were to join the frame together at B6 (DESIGN 5.6). They did not, so the frame stayed step B3's through step B8: see "Readings at step B6" below. Since step B9a PK1 reads the whole step (see "PK1's frame since step B9a"), and this frame stays for PK8 and `cold`.

## Like for like

DESIGN 5.6 lists what keeps the two sides like for like. Here is how the bench holds each:

- **The release profile** is the workspace's: opt-level 3, overflow checks on, no link-time optimisation, no debug info. `Cargo.toml` copies it.
- **Best runs with huge pages off.** Best asks for huge pages only through `os::advise_huge`, which the bench never calls. The box's setting is `madvise`, and each run reports 0 kB of huge pages for the whole process.
- **Both build their asks before the clock starts**: keys, values, versions, and best's `Op` records with everything but the slot, which best's `find_all` gives inside the frame.
- **Best is driven through its public pieces**, `find_all` and `apply_ops`; in PK1's frame since step B9a, the pieces its own step calls (see "PK1's frame since step B9a").
- **Both take every step**: neither side has a take in the find and set frame. The kernel's take, built at step B8, is timed in the reading of the whole step below, and since step B9a both sides take each step in PK1's frame.
- **CP6**: the bench does not build if the kernel's switch or tally is on (`kernel::SWITCHED`, `kernel::TALLIED`, checked at compile time).
- **The same work**: before the timed rounds, one round of each form runs, and every row's value and version is compared across the four stores.

**The place in bytes** (`bytes/`) is written line for line after the kernel's `place.rs` and `chunks.rs`: the same layout, the same `Index` and `Big`, the same chunk size. Only the key compare and the value's copy work on bytes where the kernel packs words. It is a crate of its own, so both place forms are called across a crate line, and they are called alike: where the compiler inlines a small function of the kernel's into the bench by itself, the byte form's twin is marked `#[inline]` (`calls.mjs` checks it).

### Two limits

1. **Calls across a crate line.** On the store frame, PK1's until step B9a and PK8's still, this leans against the kernel, so a reading there that holds, holds with room. On PK1's whole frame since step B9a it leans the other way, toward the kernel, so PK1 is read both ways (the end of this item). With no link-time optimisation, most of the bench's calls into the kernel are real calls: the hash, `KeyWords::pack`, `Chunks::place`, `Place::key_is` and `set_value`, several a record. Best does its whole step inside two calls. The compiler still inlines a few small functions across the line by itself: `Place::word`, `here_applied` and `set_applied`. For PK8 the two place forms must pay the same calls, so the byte form's twins of those three, and the helpers they call, are marked `#[inline]`. Before that fix the byte form paid about three calls a record the kernel's did not, and PK8 read too low.

   `calls.mjs` checks it in the built bench. Each form's round is a function of its own that is never inlined (`words_round`, `bytes_round`), so each form's timed loop is one piece of machine code; every form pays that one call a round of 512,000 records. From each round it counts each call into the bench's own code, which it follows (its steps and closures, and the kernel's generic code made for them, such as `Index::find` with the closure that compares a key), into the twin types (`Place`, `Chunks`, `Share` and their byte twins) and into the store parts both forms share (`Index`, `index::hash`, `Big`). The two rounds must make the same calls, each as many times, twin for twin, but `KeyWords::pack`, which only words need. Today each round's code holds 7 such calls: `Chunks::place` 3 (two in the warming, one in the key compare), and `place_mut`, `key_is`, `set_value` and the hash one each; the words round also holds `KeyWords::pack`. A call through an address it cannot trace back to a function fails it, never passes. Until the check of step B3's fixes it read only which methods had a function of their own anywhere in the bench, so a twin left a call in the timed loop passed it whenever the kernel's twin was made a function somewhere else. `plants.mjs` plants four such mistakes, one at a time, in a copy of the bench (and a fifth of another kind, on `cold`'s store: see "What the frame covers"), and wants `calls.mjs` to catch each and to pass the bench with no plant, and `run.sh` to stop before the bench on the fourth, the kernel's `Place::word` kept a call, and to stamp that run `with changes not committed` for a file the commit does not hold. The second plant is that blind spot: the byte form's `set_applied` left a call, and the kernel's taken as a function pointer outside the timed loop. The old `calls.mjs` passed it. Built once with link-time optimisation, PK1 read 1.224 against 1.351 to 1.429 without, while PK8 read 20.3 ns, about as without (below): the crate line now leans only on PK1. The kernel's own judge (B5) will call these inside its crate. On PK1's frame since step B9a best's side pays calls into its crate that its own step does not, so since B9a's review PK1 is read both ways (see "What is not like for like").
2. **The warming is the bench's.** It may lean either way. DESIGN 0, pick 3, puts hash-first warming inside the judge's `Input::Asks`, which step B5 built; the bench does not reach the judge yet (above). Until then the bench builds it from the kernel's public pieces: `Index::find` with a test that takes the first entry of the hash, then `Place::word` of words 4 and 15. Best's warming touches the same things (`warm_split`, then `warm_slots`). Since step B9a this limit holds for the store frame only, PK8's and `cold`'s. PK1's frame has no warming of the bench's own: each side warms only in its own code, the kernel inside the judge's `Input::Asks`, and best inside `find_all` and again inside `apply_ops` (`warm_slots`), which the kernel's apply does not match (item 3 of "What is not like for like"). Until the check of step B9a's review fixes this line named only the judge's warming and `find_all`.

At step B3 a first try warmed only the first cache line of each place, where best warms both, and it read PK1 past the bar. It was fixed before any run was kept, and it is not kept as a file, so no number of it is given here.

## Readings at step B3 (provisional, V5-41)

Eight runs on 2026-12-04, from 05:46 to 05:55 UTC, at commit `3cd718c`, with the box's load under 1 (on 4 cores). Between them ran the dial tries below, and after the first five one look with link-time optimisation. Each run is 21 rounds with the forms in turn; each number is the median of the rounds, in nanoseconds a record. Each run's whole output, stamped by `run.sh`, is in `results/`.

These replace the readings step B3 first recorded, whose files git's history keeps. Those runs called the byte form with about three calls a record more than the kernel's, so PK8 read too low (12.4 to 14.7 ns in its kept runs), and they ran `cold` on `words`' store just before `words` (see "Like for like").

| Run | words | bytes | best | cold | PK1 (bar 1.8) | PK8 (bar 48 ns) | cold over words |
|---|---|---|---|---|---|---|---|
| [1](https://github.com/pemrouz/fero/blob/06104b4d/perf/kernel-vs-best/results/run-1.txt) | 144.6 | 117.1 | 103.5 | 283.3 | 1.381 | 23.8 ns | 1.856 |
| [2](https://github.com/pemrouz/fero/blob/06104b4d/perf/kernel-vs-best/results/run-2.txt) | 129.8 | 109.0 | 94.1 | 245.8 | 1.357 | 20.7 ns | 1.818 |
| [3](https://github.com/pemrouz/fero/blob/06104b4d/perf/kernel-vs-best/results/run-3.txt) | 137.8 | 116.9 | 102.8 | 284.2 | 1.351 | 24.1 ns | 2.039 |
| [4](https://github.com/pemrouz/fero/blob/06104b4d/perf/kernel-vs-best/results/run-4.txt) | 142.4 | 127.2 | 100.9 | 279.0 | 1.414 | 22.4 ns | 1.894 |
| [5](https://github.com/pemrouz/fero/blob/06104b4d/perf/kernel-vs-best/results/run-5.txt) | 136.7 | 111.4 | 98.9 | 265.9 | 1.401 | 25.3 ns | 1.821 |
| [6](https://github.com/pemrouz/fero/blob/06104b4d/perf/kernel-vs-best/results/run-6.txt) | 139.0 | 111.5 | 97.3 | 245.3 | 1.429 | 25.8 ns | 1.752 |
| [7](https://github.com/pemrouz/fero/blob/06104b4d/perf/kernel-vs-best/results/run-7.txt) | 131.6 | 107.9 | 95.9 | 235.2 | 1.379 | 22.7 ns | 1.803 |
| [8](https://github.com/pemrouz/fero/blob/06104b4d/perf/kernel-vs-best/results/run-8.txt) | 134.5 | 111.7 | 96.9 | 246.4 | 1.363 | 22.1 ns | 1.846 |
| [with link-time optimisation](https://github.com/pemrouz/fero/blob/06104b4d/perf/kernel-vs-best/results/lto-look.txt), not a pin | 122.9 | 100.7 | 99.1 | 242.7 | 1.224 | 20.3 ns | 1.957 |

- **PK1 holds**: the kernel's find and set takes 1.35 to 1.43 times best's. Inside one run a form's rounds spread widely (`words` from 129.5 to 210.4 ns in run 6), which is why the reading is a median of ratios taken round by round. It reads a little higher than step B3's first kept runs (1.329 to 1.333), as the review's note on `cold`'s store foretold; one form's runs drift on this box, so how much of that is the store and how much the box is not known.
- **PK8 holds**: places in words cost 21 to 26 ns a record more than places in bytes, 1.19 to 1.23 times, inside the 10 to 48 ns of DESIGN 2.3's scratch loop. With link-time optimisation, where both forms are inlined, it reads 20.3 ns, about the same.
- **Warming is worth 1.75 to 2.04 times** at a million rows: without it, each record waits for its index entry and its place in turn. The judge must keep hash-first warming when it is built (B5).
- Best's 94 to 104 ns here is find and set only. Best's README gives 242 ns a record for its kernel thread's whole step, which does much more.

**Three runs after the check of step B3's fixes**, on 2026-12-04 from 07:05 to 07:07 UTC at commit `9cf3378`, with the box's load under 1. There each form's round became a function of its own (see "Two limits"), which adds one call a round of 512,000 records to every form, and `run.sh` ran `calls.mjs` first, so each file holds its call counts:

| Run | words | bytes | best | cold | PK1 (bar 1.8) | PK8 (bar 48 ns) | cold over words |
|---|---|---|---|---|---|---|---|
| [9](https://github.com/pemrouz/fero/blob/06104b4d/perf/kernel-vs-best/results/run-9.txt) | 135.6 | 116.2 | 102.2 | 267.8 | 1.327 | 19.1 ns | 1.957 |
| [10](https://github.com/pemrouz/fero/blob/06104b4d/perf/kernel-vs-best/results/run-10.txt) | 138.5 | 112.9 | 98.7 | 274.8 | 1.402 | 25.8 ns | 1.944 |
| [11](https://github.com/pemrouz/fero/blob/06104b4d/perf/kernel-vs-best/results/run-11.txt) | 135.0 | 113.8 | 96.2 | 261.9 | 1.396 | 19.8 ns | 1.903 |

They read inside the eight runs' spread but for PK1's 1.327 and PK8's 19.1 and 19.8 ns, which read a little under it, so the change moved no reading past this box's noise. The pages' ranges stay the eight runs'; the eleven kept runs together read PK1 1.327 to 1.429 and PK8 19.1 to 25.8 ns. Until step B6 a review reads PK1's part frame against the eleven: the middle of three new kept runs above 1.429 is a rise to look into, not a failed pin (DESIGN 5.6).

## Readings at step B4 (provisional, V5-41)

Step B4 built the fold and the apply from bytes, which this frame does not reach (above), so the frame is as step B3 left it. No file the timed rounds run changed: `place.rs`, `chunks.rs`, `index.rs` and `big.rs` are as at `9cf3378`, and `calls.mjs` counts the same 7 calls. Three runs on 2026-12-04 from 08:17 to 08:19 UTC at commit `be1889d`, the step's last before them. The box's load was 1.1 to 1.5 at their starts, the tail of the step's long simulator runs, which had just ended; step B3's runs started under 1.

| Run | words | bytes | best | cold | PK1 (bar 1.8) | PK8 (bar 48 ns) | cold over words |
|---|---|---|---|---|---|---|---|
| [12](https://github.com/pemrouz/fero/blob/06104b4d/perf/kernel-vs-best/results/run-12.txt) | 138.4 | 116.1 | 102.0 | 304.3 | 1.356 | 24.4 ns | 2.079 |
| [13](https://github.com/pemrouz/fero/blob/06104b4d/perf/kernel-vs-best/results/run-13.txt) | 172.7 | 140.7 | 108.8 | 345.6 | 1.396 | 28.0 ns | 2.112 |
| [14](https://github.com/pemrouz/fero/blob/06104b4d/perf/kernel-vs-best/results/run-14.txt) | 146.2 | 116.7 | 104.2 | 307.2 | 1.396 | 30.8 ns | 2.143 |

- **No rise in PK1's part frame**: the middle of the three reads 1.396, under 1.429, the highest of the eleven runs kept at step B3 (DESIGN 5.6).
- **PK8 holds**, at 24.4 to 30.8 ns under its bar of 48, but two runs read above the eleven runs' 19.1 to 25.8 ns, and `cold` over `words` reads 2.08 to 2.14, above 1.75 to 2.04. Run 13 is slower in every form.
- A fourth run at the same commit, made just after, with the load at 0.5, read PK1 1.443 and PK8 34.4 ns ([15](https://github.com/pemrouz/fero/blob/06104b4d/perf/kernel-vs-best/results/run-15.txt): `words` 163.5, `bytes` 112.0, `best` 104.8, `cold` 328.4, `cold` over `words` 2.030). The reading above takes the first three, as DESIGN 5.6 says; the fourth is kept and given since it was made.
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
| [16](https://github.com/pemrouz/fero/blob/06104b4d/perf/kernel-vs-best/results/run-16.txt) | 139.3 | 117.2 | 101.1 | 292.7 | 1.375 | 23.5 ns | 2.068 |
| [17](https://github.com/pemrouz/fero/blob/06104b4d/perf/kernel-vs-best/results/run-17.txt) | 133.1 | 108.6 | 96.3 | 259.5 | 1.381 | 23.3 ns | 1.985 |
| [18](https://github.com/pemrouz/fero/blob/06104b4d/perf/kernel-vs-best/results/run-18.txt) | 133.0 | 109.9 | 97.8 | 259.3 | 1.357 | 22.8 ns | 1.942 |

- **No rise in PK1's part frame**: the middle of the three reads 1.375, under 1.443, the highest of the fifteen runs kept on this frame, and under 1.429, the highest of step B3's eleven (DESIGN 5.6).
- **PK8 holds**, at 22.8 to 23.5 ns under its bar of 48, inside step B3's eleven runs' 19.1 to 25.8 ns. `cold` over `words` reads 1.94 to 2.07, about B3's 1.75 to 2.04.
- **PK1 does not yet read the judge.** The step asked that the judge's warming replace the bench's, so PK1 would read the judge's. It was not done at B5 (above): these runs check only that the change to `index.rs` moved nothing. It is an open point until B6 (DESIGN 7.2).

The eighteen runs kept on this frame at a commit, runs 1 to 18, read PK1 1.327 to 1.443.

## Readings at the check of step B5's review fixes (provisional, V5-41)

The check of step B5's review fixes changed the judge, the open batch and the key index. The frame reaches only the index. In `index.rs` the walk of a probe became the index's own function, so it can count the slots it reads when the tally is built; the bench builds the kernel without the tally, so a find runs the same code as before. `reserve` now counts each key of a step once, and the frame does not call it. `calls.mjs` counts the same 7 calls. Three runs on 2026-12-04 from 16:59 to 17:01 UTC at commit `52b8b3e`, the last before them, with no other build running. The box's load was 1.05 to 1.19 at their starts, the tail of the check's other gates, which had ended.

| Run | words | bytes | best | cold | PK1 (bar 1.8) | PK8 (bar 48 ns) | cold over words |
|---|---|---|---|---|---|---|---|
| [19](https://github.com/pemrouz/fero/blob/06104b4d/perf/kernel-vs-best/results/run-19.txt) | 139.2 | 115.0 | 100.7 | 279.1 | 1.385 | 25.0 ns | 2.011 |
| [20](https://github.com/pemrouz/fero/blob/06104b4d/perf/kernel-vs-best/results/run-20.txt) | 141.8 | 114.0 | 101.4 | 266.9 | 1.410 | 26.0 ns | 1.907 |
| [21](https://github.com/pemrouz/fero/blob/06104b4d/perf/kernel-vs-best/results/run-21.txt) | 133.3 | 109.9 | 96.8 | 251.4 | 1.367 | 23.3 ns | 1.875 |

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
| [22](https://github.com/pemrouz/fero/blob/06104b4d/perf/kernel-vs-best/results/run-22.txt) | 195.9 | 159.6 | 132.3 | 391.6 | 1.446 | 28.2 ns | 2.010 |
| [23](https://github.com/pemrouz/fero/blob/06104b4d/perf/kernel-vs-best/results/run-23.txt) | 165.0 | 150.6 | 129.3 | 330.0 | 1.421 | 25.5 ns | 2.009 |
| [24](https://github.com/pemrouz/fero/blob/06104b4d/perf/kernel-vs-best/results/run-24.txt) | 145.6 | 115.6 | 101.6 | 281.2 | 1.413 | 28.5 ns | 1.936 |

- **No rise in PK1's part frame**: the middle of the three reads 1.421, under 1.443, the highest of the twenty-one runs kept on this frame before them (DESIGN 5.6). Run 22 alone reads 1.446, just above it. Its rounds spread wide, and so did run 23's: `best` reads 132.3 and 129.3 ns at the median, where the twenty-one runs read 94.1 to 108.8, and 95.6 and 97.3 at their lows. Every form's median read slower in those two runs, by a fifth to a half, and the ratio moved far less.
- **PK8 holds**, at 25.5 to 28.5 ns under its bar of 48. Runs 22 and 24 read above step B3's eleven runs' 19.1 to 25.8 ns and inside the twenty-one runs' 19.1 to 34.4 ns. `cold` over `words` reads 1.94 to 2.01, inside the twenty-one runs' 1.75 to 2.14.
- **PK1 still does not read the judge**, nor the seal, the tail or the apply from tail rows.
- **PK5 and PK6 have no frame yet**, so neither has its first green run. PK5 times `wire::crc` alone over the same sealed batches, and the bench seals none until the judge and the seal join it; PK6 times the apply after a lag, which joins at B10 (the table in "What the frame covers").

The twenty-four runs kept on this frame at a commit, runs 1 to 24, read PK1 1.327 to 1.446.

## The whole step, a reading (from step B6's review to step B8)

This is how the whole step was read before step B9a. Since then the same timer, changed so the two sides do the same work, is PK1's frame: see "PK1's frame since step B9a".

Step B6's review found that no timed number covered what steps B5 and B6 built, and that the window held back only a whole step in PK1's frame, not a reading of the step's parts. So after the counted readings the bench times the kernel's whole leader step through its one door, part by part (`src/step.rs`). It is a reading, not a pin: it has no bar, it never fails a run, and PK1 stays as it is until step B8 (DESIGN 7.2).

- **The kernel's step**, at a million rows `u0` to `u999999`, made through the door before any clock starts, in a group of 4,096 slots. Each step of 256 whole-row sets on known keys (the pins' keys and draw, the rows' `tags` a text) runs: the **ask read**, each ask's bytes read by `wire` as SHAPES 7.5 writes them, as the shell will read them, with the caller's count of its writer's numbers; the **judge** (`Input::Asks`, with its warming); the **seal** (`Input::Seal`, the head and the CRC); **appended** and **committed**, which let the step's answers go; the **apply** of the batch just sealed, from the tail rows; and, since step B8, the **take** (`Input::Take`), which hands the step's notices on, with no listener, so with no bytes. Each part is timed on its own. The step checks that every ask is taken, its answer let go at the commit, and that the take hands on one notice a record.
- **Writers**: 1, 8 or 64, each one stream, the asks dealt to them in turn. A writer's stream has an entry in each slot it writes, with its kept answers, so the stream table holds about 4,096 entries a writer.
- **Best's whole step** is its own kernel thread's step (`engine::Kernel::step`), with its stacked ways but the link thread and huge pages (`O_INPLACE`, `O_SLOTS`, `O_WARM2`, `O_LEAN`), on its own rows. Its feeder makes its asks inside the step, so that part is taken out. Its asks carry a version guard, so the second ask of a row in one step is refused, a few in 10,000; the kernel's carry none. Its parts are its own counters.
- **What is inside the clock on both sides**: since step B8 the kernel takes each step, so its window of notices empties each step. Best's list of notices still grows by one a record through the rounds, as in its own runs; until step B8 the kernel's window grew too. So the reading runs 5 timed rounds after one untimed, not the pins' 21, and the four forms (three writer counts and best) run in turn, the first moving on by one each round.

The ratio is the kernel's whole step over best's, round by round, the median taken. Best's 242 ns a record in its own README is the same step on its own harness. PK1's bar of 1.8 was derived for "judge, seal (CRC on), apply" against that step, and names no writer count; which count it holds at was the owner's (DESIGN 7.3 item 8), and the owner's answer is all three, 1, 8 and 64 writers (V5-47).

## Readings after step B6's review (provisional, V5-41)

Three runs on 2026-12-04 from 21:30 to 21:32 UTC at commit `5c075b9`, the commit that added the reading of the whole step, with no other build running. The box's load was 0.2 to 0.8 at their starts. `calls.mjs` counts the same 7 calls.

The part frame, PK1's and PK8's, as before:

| Run | words | bytes | best | cold | PK1 (bar 1.8) | PK8 (bar 48 ns) | cold over words |
|---|---|---|---|---|---|---|---|
| [25](https://github.com/pemrouz/fero/blob/06104b4d/perf/kernel-vs-best/results/run-25.txt) | 134.8 | 109.3 | 94.5 | 260.9 | 1.425 | 26.0 ns | 1.951 |
| [26](https://github.com/pemrouz/fero/blob/06104b4d/perf/kernel-vs-best/results/run-26.txt) | 135.5 | 110.0 | 96.9 | 272.2 | 1.402 | 25.0 ns | 2.065 |
| [27](https://github.com/pemrouz/fero/blob/06104b4d/perf/kernel-vs-best/results/run-27.txt) | 134.5 | 111.2 | 96.9 | 266.8 | 1.402 | 25.9 ns | 1.946 |

The whole step, ns a record, and its ratio to best's whole step:

| Run | best | 1 writer | 8 writers | 64 writers |
|---|---|---|---|---|
| [25](https://github.com/pemrouz/fero/blob/06104b4d/perf/kernel-vs-best/results/run-25.txt) | 255.9 | 600.7, 2.347 | 1,088.6, 4.253 | 1,204.1, 4.733 |
| [26](https://github.com/pemrouz/fero/blob/06104b4d/perf/kernel-vs-best/results/run-26.txt) | 248.6 | 600.4, 2.436 | 1,019.1, 4.092 | 1,262.7, 4.836 |
| [27](https://github.com/pemrouz/fero/blob/06104b4d/perf/kernel-vs-best/results/run-27.txt) | 258.9 | 626.1, 2.352 | 1,080.6, 4.116 | 1,163.8, 4.658 |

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
| [28](https://github.com/pemrouz/fero/blob/06104b4d/perf/kernel-vs-best/results/run-28.txt) | 141.3 | 114.7 | 101.2 | 308.4 | 1.378 | 25.1 ns | 1.993 |
| [29](https://github.com/pemrouz/fero/blob/06104b4d/perf/kernel-vs-best/results/run-29.txt) | 135.5 | 111.0 | 96.6 | 264.8 | 1.412 | 24.5 ns | 1.963 |
| [30](https://github.com/pemrouz/fero/blob/06104b4d/perf/kernel-vs-best/results/run-30.txt) | 137.5 | 113.7 | 101.0 | 276.8 | 1.382 | 24.5 ns | 1.949 |

The whole step, ns a record, and its ratio to best's whole step:

| Run | best | 1 writer | 8 writers | 64 writers |
|---|---|---|---|---|
| [28](https://github.com/pemrouz/fero/blob/06104b4d/perf/kernel-vs-best/results/run-28.txt) | 260.3 | 594.1, 2.329 | 1,021.1, 4.030 | 1,168.3, 4.590 |
| [29](https://github.com/pemrouz/fero/blob/06104b4d/perf/kernel-vs-best/results/run-29.txt) | 259.9 | 603.6, 2.358 | 984.5, 3.847 | 1,269.5, 4.528 |
| [30](https://github.com/pemrouz/fero/blob/06104b4d/perf/kernel-vs-best/results/run-30.txt) | 277.9 | 602.6, 2.168 | 1,080.0, 3.833 | 1,465.8, 4.394 |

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
| [31](https://github.com/pemrouz/fero/blob/06104b4d/perf/kernel-vs-best/results/run-31.txt) | 119.0 | 98.6 | 87.5 | 225.7 | 1.364 | 21.8 ns | 1.866 |
| [32](https://github.com/pemrouz/fero/blob/06104b4d/perf/kernel-vs-best/results/run-32.txt) | 121.5 | 101.1 | 89.5 | 240.2 | 1.364 | 21.1 ns | 1.980 |
| [33](https://github.com/pemrouz/fero/blob/06104b4d/perf/kernel-vs-best/results/run-33.txt) | 124.4 | 102.3 | 91.4 | 236.6 | 1.359 | 22.3 ns | 1.887 |

The whole step, ns a record, and its ratio to best's whole step:

| Run | best | 1 writer | 8 writers | 64 writers |
|---|---|---|---|---|
| [31](https://github.com/pemrouz/fero/blob/06104b4d/perf/kernel-vs-best/results/run-31.txt) | 239.5 | 545.5, 2.277 | 867.3, 3.620 | 1,117.1, 4.663 |
| [32](https://github.com/pemrouz/fero/blob/06104b4d/perf/kernel-vs-best/results/run-32.txt) | 239.1 | 559.4, 2.302 | 859.1, 3.563 | 1,096.4, 4.588 |
| [33](https://github.com/pemrouz/fero/blob/06104b4d/perf/kernel-vs-best/results/run-33.txt) | 237.7 | 544.8, 2.375 | 812.1, 3.373 | 1,119.3, 4.708 |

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
| [34](https://github.com/pemrouz/fero/blob/06104b4d/perf/kernel-vs-best/results/run-34.txt) | 124.0 | 104.5 | 91.9 | 237.2 | 1.371 | 20.6 ns | 1.894 |
| [35](https://github.com/pemrouz/fero/blob/06104b4d/perf/kernel-vs-best/results/run-35.txt) | 126.5 | 103.7 | 92.3 | 234.6 | 1.380 | 24.7 ns | 1.830 |
| [36](https://github.com/pemrouz/fero/blob/06104b4d/perf/kernel-vs-best/results/run-36.txt) | 132.5 | 109.2 | 95.4 | 260.3 | 1.392 | 23.2 ns | 1.939 |

The whole step, ns a record, and its ratio to best's whole step:

| Run | best | 1 writer | 8 writers | 64 writers |
|---|---|---|---|---|
| [34](https://github.com/pemrouz/fero/blob/06104b4d/perf/kernel-vs-best/results/run-34.txt) | 255.3 | 608.8, 2.298 | 870.7, 3.572 | 1,187.7, 4.741 |
| [35](https://github.com/pemrouz/fero/blob/06104b4d/perf/kernel-vs-best/results/run-35.txt) | 245.3 | 559.1, 2.261 | 951.6, 3.780 | 1,166.9, 4.756 |
| [36](https://github.com/pemrouz/fero/blob/06104b4d/perf/kernel-vs-best/results/run-36.txt) | 278.6 | 650.9, 2.049 | 986.2, 3.472 | 1,180.8, 4.232 |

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

## PK1's frame since step B9a

Step B9a put the kernel's whole leader step in PK1's frame, before any cut (DESIGN 5.6 and B9a's row). The timer is the one the whole step's reading has used since step B6's review (`src/step.rs`), changed so the two sides do the same work:

- **The kernel's side** goes through its one door, each part timed alone: the **ask read** (each ask's bytes read by `wire` as SHAPES 7.5 writes them, as the shell will read them, with the caller's count of its writer's numbers), the **judge** (`Input::Asks`, with its warming), the **seal** (`Input::Seal`, the batch's head and its CRC), **appended** and **committed**, the **apply** of the batch just sealed, from the tail rows, and the **take**, each step.
- **Best's side** goes through the public pieces its own `engine::Kernel::step` calls, each part timed alone: the **ask read** (`judge::parse`), the **judge** (`Rows::find_all`, its warming and finds, then for each ask `Rows::logend`, `Judge::decide`, `Rows::set_logend` and `Judge::encode_in_place`), the **close** (`Batcher::close`, its checksum left 0), the **apply** (`Rows::apply_ops`, its notices on, lean) and the **take** (`Rows::take`), each step. Before step B9a the reading ran best's whole `Kernel::step`, whose feeder made its asks inside the step, half of them field writes, and best never took.
- **A client on each side**, outside the clock, makes a step's asks before the step, each a whole-row set carrying as a version guard the version the client last heard for that row, and hears the step's answers after it, as best's feeder does. Before step B9a the kernel's asks carried no guard while best's did. Now both sides judge a guard, and a second ask of a row in one step is refused on both alike: each form takes 511,923 of a round's 512,000 asks.
- **The rows** are the pins' million, `tags` a text on both sides. A check after the untimed round wants every row's value the same in all four forms' stores, kernel and best, and the same asks taken.
- **The writers** are 1, 8 and 64, one stream each, over a group of 4,096 slots. Best has no streams, so one best form runs beside the three kernel forms, the four in turn, the first moving on by one each round.
- **The warming** is each side's own: the judge's, inside `Input::Asks`, and best's, inside `find_all` and again inside `apply_ops` (see item 3 below). The bench's own warming stays only in the store frame, for PK8 and `cold`.
- **Rounds:** both sides take each step, so nothing grows from round to round, and the frame runs the pins' 21 timed rounds after one untimed, not 5.

**PK1** at a writer count is the median, over the rounds, of the kernel's whole step at that count over best's whole step in the same round. Its bar of 1.8 holds at each of 1, 8 and 64 writers (DESIGN 5.6, a builder's line). Outside the step's clock the CRC is timed again alone over each sealed batch, to say what of the seal it is (the line "of the seal, the CRC alone"). The store frame's `words` over `best` is printed as a reading with no bar, so a later run can say what the store alone moved.

**The clock check**, since step B9a's review. Each round is timed whole too, and so is each side's client, its asks made and its answers heard. What is left of the round once the step's parts, the client and the CRC timed alone are taken out is the bench's own glue: the caller hearing its answers between the commit and the apply, the step's checks, the loop and the clock reads. It must stay under 15 ns a record and at or above 0, and the CRC timed alone under the seal's time plus 15 ns. The check runs after the untimed round, where a miss stops the bench before any round is timed (the line `clock check: after the untimed round`), and on the median of the timed rounds, where a miss fails its line (`ok clock check, the median of the rounds`). So a part of the step run outside its clock, but inside the round, shows: its time lands in the glue, or in the CRC timed alone. A part that costs less than 15 ns does not show: the take, best's close and `Appended`. And a part counted twice shows too, its time taken out of the round twice: the parts are clocked over stretches of the round that do not overlap, off one clock that never goes back, in whole nanoseconds, so the glue goes below 0 only if a stretch is counted twice. The floor has no room for that reason, and a stretch counted twice that costs less than the glue beside it does not show. `plants.mjs` plants each side's ask read counted twice, its judge clocked from the ask read's start, and wants the clock check to stop the bench by name; until the check of step B9a's review fixes the glue had no floor, and the bench passed both plants, with the glue at -141 to -150 ns a record on the kernel's side and -61 to -66 ns on best's *(measured once, through `plants.mjs` on the step before the fix, provisional)*. The six kept runs of B9a's review read the glue at 5.3 to 10.7 ns a record on the kernel's side after the untimed round and 5.8 to 7.4 as the median of the rounds, and best's at 0.9 to 2.1 and 1.0 to 1.2 *(measured, provisional)*, so the bar leaves about 4 ns of room after the untimed round. Until those fixes this line read 5 to 6 ns and 1 ns. Before the check, B9a's review moved the kernel's apply out of its clock without changing what runs: both checks passed, and PK1 fell below every kept run at every writer count. In that run the judge's part read 70 to 300 ns a record higher, though only the clock moved: the split between parts may be less steady than one run's table shows *(measured once outside the repo, provisional)*.

### What is not like for like

DESIGN 5.6 names each piece that cannot be like for like, and how the reading is adjusted, or why not. None is adjusted:

1. **The CRC.** The kernel's seal runs its CRC: 38.8 to 40.7 ns a record when timed again alone. Best closes its batch with its checksum 0, as in its own runs. PK1's bar was derived for the kernel's seal with its CRC on against best's step with its CRC off, so the CRC stays on the kernel's side. PK5, the CRC alone as a pin, gets its frame and its first green run at step B10.
2. **Best's lock, clock and chunked apply.** Best's own `Kernel::step` takes its store's read lock to judge, reads the clock each step, and applies in chunks of 8 under its write lock, letting readers in between. The bench calls the pieces without them, since the kernel takes no lock and gets its clock as an input. So best's side reads 208 to 219 ns a record here, where its whole `Kernel::step` read 245 to 279 in step B8's runs. This leans against the kernel, and a bar only tightens.
3. **Best's warming in its apply.** Best's `Rows::apply_ops` touches each op's slot (`warm_slots`, in best's `store2.rs`) before it applies anything: here over a step's 256 ops, in best's own step in chunks of 8. The kernel's apply has no warming pass. It is best's own code, so it stays. Since `find_all` touched the same slots in the same step, best's apply misses the last level 0.03 times a record (`results/cachegrind-b9a.txt`). A warming pass in the kernel's apply, from the tail rows, is a form of the fifth cut below. (Until B9a's review this page said the judge's warming and best's `find_all` were the only ones.)
4. **Calls across a crate line.** Best's own `Kernel::step` calls its pieces inside best's crate, where they can be inlined. The bench calls them from its own crate, so as the workspace builds, with no link-time optimisation, best's side pays calls its own step never pays, four an ask (`logend`, `decide`, `set_logend`, `encode_in_place`). The kernel's calls into `wire` are its own as the workspace builds. So as built the crate line leans toward the kernel, and since step B9a's review PK1 is read both ways, in turn, and holds only when it holds both ways (DESIGN 5.6; "Readings at step B9a's review, both ways", below). Until that review this item read the line as leaning a little against best, and kept the pins read as built.
5. **Work best never does.** The stream table, the kept answers on two layers, the tail rows, the commit's walk and refusals given as records are the kernel's alone. They are what DESIGN 5.6's table "What the kernel adds over best" names, and the bar covers them.
6. **The strict read.** The kernel's ask read checks that each text is UTF-8 and that no key comes twice (SHAPES 4), as the shell will read a client's bytes. Best's `judge::parse` steps over a value by its structure only. The checks are the rule's; DESIGN 5.6's table has a row for them since step B9a.
7. **The ask's other fields.** The kernel's ask read reads each write's change and guard (SHAPES 7.5 fields 14 and 15), as the shell will read them; "as the shell will read them" above is true of that part only. The stream, the number and the floor come from the caller's count, and the floor is the number less 8, where field 7 makes it the writer's lowest number not yet answered, which the client now knows. Best's `judge::parse` also reads a kind byte, a tag and a call id. In each slot's stream a writer's numbers jump by about the slot count from one ask to the next, so either floor drops every older kept answer, and the made-up floor changes little *(reasoned; named at B9a's review)*.
8. **The notices.** The kernel's notice is a 40-byte record in its window, handed on by a swap at the take. Best's lean notice is a few bytes, copied out at its take. Each side keeps its own form.
9. **One best form.** Best has no streams, so the same best form is the base at every writer count.

Alike on both sides: the rows and their values; the keys and their draw; the version guard; the 77 refusals a round; a take each step; the asks built before the clock.

## Readings at step B9a (provisional, V5-41)

Three runs on 2026-12-05 from 10:56 to 10:59 UTC at commit `adfc6a5`, the bench's change for step B9a, with no other build running. The box's load was 0.80 to 0.99 at their starts. `calls.mjs` counts the same 7 calls. The commit after them, `4007a14`, added only the count mode, outside the timed code.

The store frame, PK8's, and its `words` over `best`, which has no bar since step B9a:

| Run | words | bytes | best | cold | words over best | PK8 (bar 48 ns) | cold over words |
|---|---|---|---|---|---|---|---|
| [37](https://github.com/pemrouz/fero/blob/06104b4d/perf/kernel-vs-best/results/run-37.txt) | 141.4 | 123.2 | 102.2 | 281.8 | 1.412 | 24.0 ns | 1.942 |
| [38](https://github.com/pemrouz/fero/blob/06104b4d/perf/kernel-vs-best/results/run-38.txt) | 144.0 | 121.4 | 104.5 | 284.9 | 1.403 | 26.1 ns | 1.915 |
| [39](https://github.com/pemrouz/fero/blob/06104b4d/perf/kernel-vs-best/results/run-39.txt) | 139.9 | 111.9 | 99.2 | 271.0 | 1.406 | 25.5 ns | 1.902 |

PK1: each side's whole step, ns a record, the median of 21 rounds, and PK1, the median of the rounds' ratios (bar 1.8 at each count):

| Run | best | 1 writer | 8 writers | 64 writers |
|---|---|---|---|---|
| [37](https://github.com/pemrouz/fero/blob/06104b4d/perf/kernel-vs-best/results/run-37.txt) | 218.8 | 720.0, **3.101** | 1,140.9, **5.087** | 1,352.0, **6.107** |
| [38](https://github.com/pemrouz/fero/blob/06104b4d/perf/kernel-vs-best/results/run-38.txt) | 213.2 | 643.4, **2.990** | 1,086.9, **4.943** | 1,228.9, **5.693** |
| [39](https://github.com/pemrouz/fero/blob/06104b4d/perf/kernel-vs-best/results/run-39.txt) | 208.3 | 649.7, **2.990** | 1,084.8, **5.116** | 1,251.2, **5.862** |
| the middle of three | 213.2 | 649.7, **2.990** | 1,086.9, **5.087** | 1,251.2, **5.862** |

The parts, the middle of the three runs for each, ns a record, and what the kernel's part takes over best's:

| Part | best | 1 writer | 8 writers | 64 writers | over best at 1 | at 8 | at 64 |
|---|---|---|---|---|---|---|---|
| ask read | 57.3 | 151.7 | 155.3 | 151.2 | +94.4 | +98.0 | +93.9 |
| judge | 121.0 | 299.3 | 515.4 | 614.7 | +178.3 | +394.4 | +493.7 |
| seal (best's close) | 0.3 | 41.4 | 40.0 | 39.9 | +41.1 | +39.7 | +39.6 |
| of the seal, the CRC alone | | 40.5 | 39.1 | 39.0 | | | |
| appended | | 0.2 | 0.2 | 0.2 | +0.2 | +0.2 | +0.2 |
| committed | | 15.9 | 17.0 | 17.3 | +15.9 | +17.0 | +17.3 |
| apply | 33.8 | 145.7 | 362.9 | 423.1 | +111.9 | +329.1 | +389.3 |
| take | 0.4 | 0.2 | 0.3 | 0.3 | -0.2 | -0.1 | -0.1 |

Each part's middle is the middle of its own three, so the parts do not add up to the whole exactly.

- **PK1 is over its bar at every writer count**: the kernel's whole step takes 2.99 times best's at one writer, 5.09 at 8 and 5.86 at 64, the middle of three, against a bar of 1.8. Over the three runs' rounds it spreads from 2.01 to 4.49 at one writer, 2.97 to 7.44 at 8 and 3.33 to 7.59 at 64. So each run ends `FAIL kernel-vs-best` on PK1's three lines alone. It is a reading on the like-for-like frame now, not a forecast: a finding and an open point (DESIGN 7.2). The bar stays.
- **What the bar leaves the kernel**: 1.8 times best's 213 ns is about 384 ns a record. The kernel takes about 650 at one writer, 1,087 at 8 and 1,251 at 64, so the cuts must take off about 266, 703 and 867 ns a record.
- **It reads higher than the whole step's reading at step B8** (2.05 to 2.30 at one writer, 3.47 to 3.78 at 8, 4.23 to 4.76 at 64), since the frame is now like for like. Best's side lost its lock, its clock, its chunked apply and its feeder's work inside the step, and reads 208 to 219 ns where its whole step read 245 to 279. The kernel's side reads a little higher too, 643 to 720 ns at one writer where step B8's runs read 559 to 651, with its asks now carrying a version guard; how much of that is the guard and how much the box is not split.
- **PK8 holds**, at 24.0 to 26.1 ns under its bar of 48. The store frame's `words` over `best` reads 1.403 to 1.412, inside the thirty-six runs kept on it before (1.327 to 1.446), so the store moved nothing. `cold` over `words` reads 1.90 to 1.94, inside 1.75 to 2.14.

The thirty-nine runs kept at a commit, runs 1 to 39, read the store frame's `words` over `best` at 1.327 to 1.446. Runs 37 to 39 are the first kept runs of PK1's whole frame: a later review reads PK1 at each count against them (DESIGN 5.6).

## Where the time goes at step B9a

**By part** (timed, the table above). At one writer the kernel's whole step takes about 437 ns a record more than best's: the judge 178 of it, the apply 112, the ask read 94, the seal 41 (its CRC) and the commit 16. From 1 writer to 64 the judge grows by about 315 ns and the apply by about 277, and no other part grows.

**Cachegrind's counts** (counted, the same on every machine; the whole record is [`results/cachegrind-b9a.txt`](https://github.com/pemrouz/fero/blob/06104b4d/perf/kernel-vs-best/results/cachegrind-b9a.txt)). The bench's count mode (see "Run it") runs each side alone, untimed: one round of 2,000 steps, then 200 steps more. Each count is the run with 200 steps less the run with none, so 51,200 records, less the same for that side's client alone, so what is left is the step alone. The kernel's second pass of the CRC, outside the step's clock, is taken out too. The cache model's last level is set to 2 MiB, one core's own L2 on this box: left to itself it takes the box's shared L3 of 260 MiB, which holds both stores whole and would count no miss past it. The bench is built with its line tables, so each count names its line.

| Side | instructions a record | first-level misses | last-level misses (reads, writes) |
|---|---|---|---|
| best | 2,018.5 | 22.71 | 3.55 (3.55, 0.00) |
| kernel, 1 writer | 5,066.7 | 50.61 | 7.79 (5.05, 2.74) |
| kernel, 8 writers | 5,072.4 | 50.54 | 11.01 (7.82, 3.19) |
| kernel, 64 writers | 5,070.4 | 50.60 | 11.63 (8.39, 3.24) |

- **Instructions**: the kernel's step makes about 5,070 a record at every count, 2.5 times best's 2,019. More writers add none.
- **Last-level misses**: 7.8, 11.0 and 11.6 a record at 1, 8 and 64 writers, against best's 3.55. The warming misses alike on both sides: the judge's touches of the key index entry and of the place's two lines miss 3.03 times a record, best's `find_all` 2.95. The rest of the kernel's misses are its streams': the kept answers (`Layer::note`) 4.27 at one writer, 5.97 at 8 and 6.20 at 64, about half of them writes of the new answer into a block not in the cache; the stream table's find 0.40, 1.78 and 2.15; and the stream's two marks 0.13 to 0.25. Best has none of these.
- **Where the instructions go**, a record, by function (the record file lists them):
  - the ask's strict read, about 1,400: `wire::value::walk` 451 less the 219 of it the second walk runs (next line), `from_utf8` 386, `wire::value::fields` (the check that no key comes twice) 295, and the reader's `varint_long`, `change_as`, `key`, `ask_write` and `guard` 489. Best's `judge::parse`, with `value::skip`, `value::varint` and `path`, takes about 714;
  - the second walk of each value for left-out tags, about 580: `wire::value::find` 335, and the `walk` it calls for each leaf, 219 by call site; the judge's `left_out` with all it calls, 672 ([`results/callgrind-b9a.txt`](https://github.com/pemrouz/fero/blob/06104b4d/perf/kernel-vs-best/results/callgrind-b9a.txt)). Best has none. Until B9a's review this line gave `find`'s own 335 alone, and the strict read's count held the 219;
  - the CRC, 164. Best runs none;
  - the open batch: `put_varint` 143, `put_head` 92 and `Open::put` 89, and the copies `put_varint` calls, against best's `Batcher::push` 217 and `encode_in_place` 116. By call site, the judge's call of `Open::put` and all it calls take 425 a record, and best's call of `encode_in_place` 345, so the kernel's writes take about 80 more ([`results/callgrind-b9a.txt`](https://github.com/pemrouz/fero/blob/06104b4d/perf/kernel-vs-best/results/callgrind-b9a.txt)). Best's `put_text`, 84, writes its notices (`Store2::note`), not its batch. Until B9a's review this line set it on the encoding's side and read no gap here;
  - the apply: `Rows::change` 203, `place::put` 152 and `place::get` 106, against best's `apply_ops` 62, `set_row_at` 55 and `set_value` 34;
  - the commit: `Tail::committed` 114;
  - `Group::step` 630, the judge's and the apply's own lines built into the door, against best's `decide` 163, `find_all` 144 and `Store2::note` 138.
- **What it says** *(reasoned from the counts and the parts)*: at one writer the gap is mostly instructions, about 3,050 more a record, with about 4.2 more misses, 2.7 of them writes. At 64 writers about 8 more misses a record come on chains where each read waits on the one before (the stream's slot entry, its record, its block's header, its front kept answer), and no pass warms them, so each costs a whole trip to the shared cache or memory. That is the judge's and the apply's growth with writers.

### Candidate cuts, ranked

Ranked by what each could save. Each saving is a guess until the cut is made and measured by DESIGN 5.6's rule, made stricter at step B9a's review: its aimed count and saving named first; five kept runs and five of its base, in turn, each way; at the aimed count every cut run below every base run, each way, and at the others its median not above the base's highest; cachegrind's fall in instructions and misses large enough to explain the time saved; and no owner's item. Cuts too small for five runs to see are stacked and judged together; since the review of step B9a's cuts the stack keeps the count rule as a whole too, beside each part showing in its own counts.

*At step B9a's cuts* ("Readings at step B9a's cuts", below): cut 1 is kept, in the form of the answers in the stream's own record, two cache lines. The small cuts, parts of 3, 4, 5, 6, 7 and 8, were stacked and judged together, and are not kept: rule (c) does not hold on the whole stack, a reading the rule's words left open and the builder took after their runs; read on each part alone it holds ("Readings at step B9a's cuts", below). Cuts 2 and 9, and the rest of 5, were not made. *At the cut round* cut 2 was made and is not kept, and the small cuts were stacked again on step B11's code, eight parts without the CRC, and are not kept either ("Readings at the cut round", below).

1. **Kept answers in the stream's own record.** The kernel's cost over best's: `Layer::note` misses the last level 4.27 times a record at one writer and 6.20 at 64, where best's notices miss none. The apply's growth from 1 writer to 64, about 277 ns, is mostly theirs; the judge's, about 315, mostly is not (cut 2). The code: `crates/kernel/src/streams.rs`, `Layer::note`, lines 71 to 89 (line 79 reads the front kept answer); the judge's `end.note` in `judge.rs`, line 242, and the apply's `note` in `apply.rs`, line 489. Why: each of a stream's two layers keeps its answers in a `VecDeque` of its own, a heap block apart from the stream's record. A slot comes back only every 16 steps or so at a million rows, so the block is cold at every writer count, and reading its front and header and writing the new answer each miss. At 64 writers 262,144 streams hold 524,288 such blocks. A `Kept` is 72 bytes (a `Version` 16, an `Option<Version>` 24), so each kept answer spans two cache lines, and a block's first room holds four, 288 bytes *(read with `size_of` on a copy of the layout at B9a's review)*. The cut: one or two kept answers inline in the stream's record, spilling past that to a block or a pool (the dial of DESIGN 7.2), or the blocks warmed in the judge's warming pass; with either, a `Kept` of 32 bytes, or of at most 64 on a line's edge, so each answer touches one line. Two inline as they are would add 144 bytes to each 112-byte `Stream`. What it can save, timed at B9a's review in scratch copies, two runs of each in turn with four of the base *(measured outside the repo, provisional)*: with the kept answers taken out (each `note` and `settle` back at once, the marks kept) the whole step at one writer read 514 and 511 ns where the base read 663 to 707, about 184 ns, and at 64 writers about 466 ns less, so up to about 184 and 466 ns, the most a cut could save; with their blocks warmed with the asks, PK1 at 64 writers read 5.00 and 5.04 where the base read 6.02 to 7.27, at 8 writers 4.64 and 4.59 against 5.22 to 5.91, and at one writer no lower, the apply at 64 writers 233 and 231 ns against about 442. Until that review this cut guessed 50 to 150 ns at one writer and 150 to 350 at 64 (step B6's scratch copy, which touched both layers' first kept answer in the warming, read the apply at 64 writers about 250 ns where it read 419).
2. **The stream table's find and marks in fewer misses.** The cost: `Streams::find` misses 0.40 times a record at one writer, 1.78 at 8 and 2.15 at 64. Best has no stream table. With the kept answers taken out (cut 1), the judge still read 235 and 231 ns at one writer and 501 and 479 at 64, so about 255 of its growth with writers stays, and cachegrind of that copy at 64 writers counts 6.04 last-level misses a record, of them, beside the warming's, `Streams::find` 2.10 and `Group::step` 2.98, the stream record's marks *(measured and counted at B9a's review in scratch copies, outside the repo, provisional)*: what more writers cost the judge is mostly the stream table. The code: `streams.rs`, `find`, from line 194: line 202 reads the slot's entry in `slots`, line 206 compares the stream's record in `list`. Why: two reads, the second waiting on the first, and neither warmed: the judge's warming touches the key index and the place, not the stream. The cut: the stream's id kept beside its entry in `slots`, so a probe reads one line, or the entry and the record read in separate passes, so their misses overlap. One warming pass that ran the find and the mark ahead for each ask saved nothing (the judge at 64 writers 718 and 671 ns where the base read 641 and 661), as step B6's scratch copy, which touched the stream entry in the warming, found: a pass that waits on each miss in turn overlaps none. The two forms that overlap are not tried. Could save up to about 255 ns at 64 writers, the growth that stays, and none at one *(the bound measured at B9a's review; until it this cut guessed up to 150)*.
3. **The left-out tags found by the strict read, not by a second walk.** The cost: about 580 instructions a record, `wire::value::find` 335 and the `walk` it calls for each leaf with `Check::Structure` (value.rs line 441), 219; `left_out` with all it calls, 672 (`results/callgrind-b9a.txt`). Best has none. The code: `crates/kernel/src/judge.rs`, `left_out` (line 407), which calls `find_tag(value, &[ARRAY, BYTES])` at line 417; `wire::value::find_tag`, value.rs line 422. Why: the ask read has just walked the value and seen each tag; the judge walks it again for an array or bytes, which slice 1 leaves out until step B11 (DESIGN 2.5). The cut: the strict read says which tags it saw. Could save 50 to 60 ns a record at every writer count: at B9a's review a scratch copy whose `left_out` skipped `find_tag` read the judge 257 and 267 ns at one writer where four base runs read 307 to 360, 485 and 514 at 8 against 541 to 690, and 581 and 601 at 64 against 634 to 904 *(measured outside the repo, two runs in turn with the base's, provisional)*. Until that review this cut counted `find`'s own 335 instructions alone and guessed 20 to 40 ns, from step B6's scratch copy, which read the judge 20 to 40 ns lower at one writer, inside its runs' spread; so it ranked below the strict read.
4. **The strict read's texts and keys made cheaper, the rule unchanged.** The cost: the ask read takes 151 to 155 ns a record where best's parse takes 56 to 58, and about 1,400 instructions where best's takes 714 (1,620 until B9a's review, which found 219 of them the second walk's, cut 3). The code: `crates/wire/src/text.rs`, line 53, `core::str::from_utf8`, a call for each text (about five a record, 386 instructions); `crates/wire/src/value.rs`, `walk` (line 266) and `fields` (line 309). Why: SHAPES 4 asks each text be UTF-8 and no key come twice; best checks neither. The checks stay. The cut: a test that a short text is all ASCII, a word at a time, before `from_utf8`, and the key check of a small object done without a call for each compare. Could save about 15 to 35 ns a record: at B9a's review a scratch copy with both checks taken out read the ask read 110 to 118 ns where the base read about 150 to 165, so 39 to 55 ns is the most, and a cut that keeps both checks saves less *(measured outside the repo, provisional; until that review this cut guessed 30 to 60 ns)*.
5. **The apply's own work.** The cost: at one writer the apply takes 146 ns where best's takes 34; besides its kept answer (cut 1), about 460 instructions in `Rows::change`, `place::put` and `place::get`, against best's 151. The code: `crates/kernel/src/apply.rs`, `apply_rows` (line 294) and `Rows::change`; `crates/kernel/src/place.rs`, `put` and `get`. Why: the apply reads the row's old bytes out of its words to save them for the take, packs the new value into words, and reads the change's steps again from the tail row; best copies bytes into its slot. Places in words cost 24 to 26 ns a record in the store frame (PK8), part of this. The cut: less of that work, or the step's places and kept answers warmed from the tail rows before the apply, as best's `apply_ops` warms its slots (item 3 of "What is not like for like"). Could save 20 to 50 ns a record *(a guess, before a split by line)*.
6. **The ask's large parts moved by value.** The cost: five calls of `memcpy` a record, about 30 instructions each, about 150 in all, as many as the CRC's 164 (`results/callgrind-b9a.txt`). The code: `crates/kernel/src/judge.rs` line 150, `let ch = p.write.change;`, which copies the whole change where a reference would do, a one-line cut; `crates/wire/src/ask.rs` line 204, `Ok(Write { change, guard, mark })`, and the `?` on the change read at line 200; and the bench's own `.expect("an ask reads")` and `asks.push(Ask { .. })` in the kernel's ask read (`src/step.rs`, inside the ask read's clock, as best's side pushes its parsed asks inside its own). Why: a `Write` and its `AskParts` are large, and each move of one by value is a call. The cut: the judge's copy made a reference, and a smaller `Write`, or the read made straight into its place. Could save 10 to 20 ns a record *(a guess; named at B9a's review)*.
7. **The CRC.** The cost: 38.8 to 40.7 ns and 164 instructions a record, slice-by-8; best runs its CRC off, and the bar counts the kernel's. The code: `crates/wire/src/crc.rs`, `update`, called from `crates/kernel/src/batch.rs` line 180. The cut: wider tables, slice-by-16, in safe Rust. Could save 5 to 15 ns *(a guess)*. A faster CRC needs `unsafe` or a target feature: a second `unsafe` block is an owner's item (DESIGN 5.6 (d)).
8. **The open batch's varints written straight in.** The cost: the judge's call of `Open::put` and all it calls take 425 instructions a record, best's call of `encode_in_place` 345 (`results/callgrind-b9a.txt`). Most of the 80 more is `put_varint`'s: a number of two bytes or more is written to a stack buffer, then copied in with a call of `memcpy`, three times a record, 54 instructions (`put_head`'s calls at record.rs lines 196, 198 and 199). The code: `crates/wire/src/num.rs`, `put_varint`, line 93, `out.extend_from_slice(&buf[..=n])` at line 107. Why: best's `put_varint` pushes each byte as it goes. The cut: the same, or the record's head written in one reserve. Could save 55 to 80 instructions, 5 to 10 ns a record *(a guess)*. Until B9a's review this page said the open batch's copy was no cut, its writes counting fewer instructions than best's encoding; that sum put best's `put_text`, which writes its notices, on the encoding's side.
9. **The commit.** The cost: 15.9 to 17.3 ns and `Tail::committed` 114 instructions a record; best answers inside `decide`, with no commit walk. The code: `crates/kernel/src/tail.rs`, `committed` (line 274): for each tail row a pass, a search of its stream's kept answers (`settle`, line 301) and its answer pushed. No cut is found yet; a few ns at most *(a guess)*.

**Together**, on bounds that B9a's review measured by taking work out outright, not by real cuts, and guesses where nothing was measured. The review measured each bound in scratch copies, two runs with the work taken out, in turn with four runs of the unchanged code, all as built *(measured outside the repo, provisional)*. Those four runs read the kernel's step at about 696, 1,151 and 1,312 ns a record at 1, 8 and 64 writers, and best's at 213. That is the kernel's step slower than at runs 37 to 39 (650, 1,087 and 1,251), with best's the same. So each bound below is the median of the four less the median of the two, and the sum is read as a share of that same base, since the box's speed moves the nanoseconds and not the shares. In ns a record:

| Writers | kept answers | stream table | left-out walk | strict read | CRC, varints and moves | sum | share of the step | needed as built | needed with link-time optimisation |
|---|---|---|---|---|---|---|---|---|---|
| 1 | 184 | none | 58 | 40 | 20 to 45 | 302 to 327 | 43 to 47 % | 44 % | 44 % |
| 8 | 483 | 116 | 52 | 40 | 20 to 45 | 711 to 736 | 62 to 64 % | 63 % | 68 % |
| 64 | 466 | 257 | 59 | 44 | 20 to 45 | 846 to 871 | 64 to 66 % | 67 % | 70 % |

- The stream table's bound is how much the judge still grows from one writer with the kept answers taken out (cut 2). The CRC (5 to 15), the varints and the moves (15 to 30) are guesses.
- The need is one less 1.8 over PK1, on the middles of the review's kept series each way, runs 40 to 42 and `lto-1` to `lto-3` (below). On the base's own four runs, as built, it is 43 %, 66 % and 70 %.
- If each cut took the same share of the step both ways, PK1 with every cut at its bound would read about 1.71 to 1.83 at one writer, both ways; 1.76 to 1.87 at 8 writers as built, and 2.01 to 2.14 with link-time optimisation; and 1.81 to 1.91 at 64 writers as built, and 2.03 to 2.15 with link-time optimisation *(arithmetic on bounds, not on cuts)*.
- PK1 holds only when it holds both ways. So on these bounds the cuts bring PK1 to 1.8 at one writer only near the top of their bounds, and at 8 and 64 writers not at all.
- The apply's own work (cut 5, 20 to 50 ns, a guess) and the commit (a few ns) are not counted. With cut 5 at the top of its guess, and every other cut at the top of its bound, the share is about 68 % at 8 writers and 70 % at 64: PK1 with link-time optimisation about 1.77 and 1.80, on the bar with no room.

Until the check of B9a's review fixes, this paragraph divided the bounds by the step of runs 37 to 39, not by the base they were measured on, so it gave 46 % at one writer and 68 % at 64. It left 8 writers out, and said PK1 at 64 writers reaches 1.8 if every cut lands at its bound, which held as built only. Until the review it summed the guesses, about 320 ns at one writer and 670 at 64, and read PK1 as maybe under 1.8 at one writer. The cuts come next in step B9a, each measured on this frame.

### A look with link-time optimisation

One run at commit `4007a14` with link-time optimisation, on 2026-12-05 at 11:13 UTC, the box's load 1.6 after its own build ([`lto-look-b9a.txt`](https://github.com/pemrouz/fero/blob/06104b4d/perf/kernel-vs-best/results/lto-look-b9a.txt)). It was not a pin, and it was not made in turn with the kept runs. Since step B9a's review PK1 is read both ways, in turn (below).

- Best's side: 186.3 ns a record, 13 % under the kept runs' middle (ask read 50.4, judge 109.4, close 0.3, apply 26.5, take 0.3).
- The kernel's side: 663.5, 1,115.4 and 1,236.5 ns at 1, 8 and 64 writers, about as without.
- So PK1 read higher: 3.318, 5.706 and 6.318. On this frame the crate line costs best's side, so as built it leans toward the kernel, the other way from the store frame (see "Two limits"). This page first read it as leaning against best; B9a's review corrected that.
- The store frame: `words` over `best` 1.241, PK8 22.8 ns.

## Readings at step B9a's review, both ways (provisional, V5-41)

Six runs on 2026-12-05 from 12:42 to 12:52 UTC at commit `cb367af`, the frame with its clock check, three as the workspace builds and three with link-time optimisation (`CARGO_PROFILE_RELEASE_LTO=fat`), in turn: 40, `lto-1`, 41, `lto-2`, 42, `lto-3`. Each was built before the lock was taken, and `run.sh` stamped 0 builds running at each start; the box's load was 0.45 to 1.14. `calls.mjs` counts the same 7 calls as built and the same 1 with link-time optimisation. Every run passes both checks and its clock check, and ends `FAIL kernel-vs-best` on PK1's three lines alone.

| Run | way | best | 1 writer | 8 writers | 64 writers |
|---|---|---|---|---|---|
| [40](https://github.com/pemrouz/fero/blob/06104b4d/perf/kernel-vs-best/results/run-40.txt) | as built | 250.5 | 774.2, **3.112** | 1,145.7, **4.989** | 1,334.1, **5.390** |
| [lto-1](https://github.com/pemrouz/fero/blob/06104b4d/perf/kernel-vs-best/results/lto-1.txt) | link-time | 204.6 | 658.6, **3.136** | 1,142.3, **5.585** | 1,302.4, **6.151** |
| [41](https://github.com/pemrouz/fero/blob/06104b4d/perf/kernel-vs-best/results/run-41.txt) | as built | 261.4 | 875.5, **3.248** | 1,363.6, **4.780** | 1,386.7, **5.190** |
| [lto-2](https://github.com/pemrouz/fero/blob/06104b4d/perf/kernel-vs-best/results/lto-2.txt) | link-time | 234.3 | 760.7, **3.279** | 1,271.1, **5.690** | 1,485.2, **6.036** |
| [42](https://github.com/pemrouz/fero/blob/06104b4d/perf/kernel-vs-best/results/run-42.txt) | as built | 240.9 | 907.7, **3.224** | 1,173.2, **4.881** | 1,438.9, **5.651** |
| [lto-3](https://github.com/pemrouz/fero/blob/06104b4d/perf/kernel-vs-best/results/lto-3.txt) | link-time | 237.8 | 754.0, **3.220** | 1,130.3, **4.977** | 1,402.6, **6.051** |
| the middle, as built | | 250.5 | 875.5, **3.224** | 1,173.2, **4.881** | 1,386.7, **5.390** |
| the middle, link-time | | 234.3 | 754.0, **3.220** | 1,142.3, **5.585** | 1,402.6, **6.051** |

- **PK1 is over its bar both ways.** The middle of three as built: 3.22, 4.88 and 5.39 at 1, 8 and 64 writers. With link-time optimisation: 3.22, 5.59 and 6.05. Both ways at one writer; higher with link-time optimisation at 8 and 64, by 14 % and 12 %.
- **Link-time optimisation makes both sides faster in this series**: best's side 1 to 18 % against the as-built run before it, and the kernel's 13 to 17 % at one writer, about as much as best's, but from 7 % slower to 7 % faster at 8 and 64 writers. The one look before (above) read the kernel no faster at any count; it was one run, not in turn.
- **What the cuts must take off**, the share of the kernel's step that brings PK1 to 1.8 (one less 1.8 over PK1, on the middles): as built 44 %, 63 % and 67 % at 1, 8 and 64 writers; with link-time optimisation 44 %, 68 % and 70 %. On runs 37 to 39 it was 40 %, 65 % and 69 %. In nanoseconds the box read slower here than at runs 37 to 39 (best's side 241 to 261 ns as built, where it read 208 to 219), so the shares are what to compare.
- **The rise rule** (DESIGN 5.4 gate 9): as built, the middle at one writer, 3.224, is above the highest of runs 37 to 39, 3.101, so it reads as a rise there; at 8 and 64 writers the middles, 4.881 and 5.390, are below the lowest of runs 37 to 39. Looked into: the clock check adds clock reads outside the step's parts, not inside them, and the runs of B9a's two reviews, at `3c6622b` before the clock check, read 3.070 to 3.260 at one writer, as high. The box read slower and its rounds spread from 1.99 to 4.83 at one writer, so this reads as the box's noise, not the change *(reasoned)*. The same rule read the reviews' runs of unchanged code as a rise too, which is why the cut rule (DESIGN 5.6) asks more than it does.
- **The clock check**: the glue reads 5.8 to 7.4 ns a record on the kernel's side and 1.0 to 1.2 ns on best's, the median of each run's rounds, and up to 10.7 ns after one untimed round (run 41, at 8 writers), under the bar of 15 ns; until the check of B9a's review fixes this line read up to 9.7 ns. The CRC timed alone reads 40.0 to 42.1 ns a record.
- **The store frame**: PK8 reads 25.2, 33.6 and 30.0 ns as built, under its bar of 48; `words` over `best` 1.413, 1.433 and 1.434 as built, inside the thirty-nine runs kept before (1.327 to 1.446), and 1.214 to 1.268 with link-time optimisation.

The forty-two runs kept as built at a commit, runs 1 to 42, read the store frame's `words` over `best` at 1.327 to 1.446. Runs 40 to 42 and `lto-1` to `lto-3` are the first kept series of PK1's whole frame both ways: a later review reads PK1 against them, each way against its own.

## Readings at step B9a's cuts (provisional, V5-41)

Step B9a's cuts were judged by DESIGN 5.6's rule, one at a time, strongest first, each on top of the ones kept before it. A judgement is five kept runs of the cut and five of its base, the commit before it, in turn, each way: as the workspace builds and with link-time optimisation. Odd rounds ran the base first, even rounds the cut. Each run was built before the lock was taken, and `run.sh` stamped 0 builds running at each start. Series k, cut 1 on its base, ran on 2026-12-05 from 22:52 to 23:18 UTC, the box's load 1.00 to 1.36. Series s, the stack of small cuts on cut 1, ran from 23:31 to 2026-12-06 00:01 UTC, load 1.03 to 2.69. `calls.mjs` counts the same 7 calls as built and the same 1 with link-time optimisation. Every run passes both checks and its clock check (the glue 0.8 to 5.9 ns a record), and ends `FAIL kernel-vs-best` on PK1's three lines alone.

In each cell: PK1 over the five runs, lowest to highest, and its **median**; then the kernel's whole step in ns a record, lowest to highest, and its median. The best column is best's whole step.

| Commit | way | best | 1 writer | 8 writers | 64 writers |
|---|---|---|---|---|---|
| `783d5a9`, cut 1's base | as built | 196.4 to 205.3 (200.4) | 2.848 to 2.904, **2.874**; 567.2 to 591.5 (575.2) | 4.698 to 4.923, **4.815**; 935.3 to 1,014.3 (954.1) | 5.749 to 5.834, **5.803**; 1,145.0 to 1,196.6 (1,156.8) |
| `783d5a9`, cut 1's base | link-time | 178.4 to 191.6 (187.4) | 2.920 to 3.092, **2.999**; 535.3 to 567.1 (562.8) | 4.932 to 5.167, **5.110**; 896.5 to 981.9 (962.3) | 6.001 to 6.321, **6.130**; 1,096.5 to 1,210.7 (1,149.9) |
| `32cb05b`, cut 1 | as built | 195.4 to 210.5 (200.7) | 2.368 to 2.486, **2.435**; 473.4 to 532.5 (488.5) | 2.802 to 2.852, **2.829**; 556.2 to 597.5 (585.3) | 3.589 to 3.763, **3.709**; 724.8 to 775.6 (760.0) |
| `32cb05b`, cut 1 | link-time | 181.5 to 186.9 (184.5) | 2.456 to 2.519, **2.486**; 454.0 to 470.6 (462.8) | 2.875 to 2.983, **2.921**; 523.8 to 560.8 (539.3) | 3.751 to 3.833, **3.816**; 687.0 to 728.7 (697.6) |
| `a9d4211`, cut 1's code, the stack's base | as built | 201.8 to 213.6 (212.8) | 2.434 to 2.491, **2.443**; 493.9 to 543.7 (524.7) | 2.881 to 3.071, **2.947**; 587.4 to 678.7 (654.6) | 3.639 to 3.759, **3.749**; 749.6 to 832.5 (803.6) |
| `a9d4211`, cut 1's code, the stack's base | link-time | 179.6 to 193.7 (192.1) | 2.487 to 2.520, **2.510**; 450.6 to 503.9 (475.7) | 2.907 to 3.024, **2.963**; 531.1 to 575.7 (560.6) | 3.751 to 3.854, **3.775**; 687.3 to 740.1 (729.4) |
| `316f4bc`, the stack, not kept | as built | 202.6 to 211.9 (209.0) | 1.957 to 1.997, **1.987**; 404.5 to 418.1 (415.9) | 2.441 to 2.552, **2.539**; 509.2 to 533.7 (518.3) | 3.323 to 3.402, **3.357**; 686.5 to 710.8 (696.7) |
| `316f4bc`, the stack, not kept | link-time | 181.5 to 186.8 (185.3) | 2.143 to 2.202, **2.189**; 398.5 to 427.6 (409.6) | 2.590 to 2.730, **2.665**; 485.2 to 520.5 (506.1) | 3.564 to 3.669, **3.627**; 659.3 to 704.4 (678.7) |

- **Cut 1 is kept: a stream's kept answers in its own record** (`32cb05b` on `783d5a9`, whose code is `0d03905`'s; DESIGN 2.2). Its aim, written before its runs: 64 writers, 350 to 500 ns a record.
  - (b) holds both ways. At 64 writers every cut run reads below every base run: 3.589 to 3.763 against 5.749 to 5.834 as built, and 3.751 to 3.833 against 6.001 to 6.321 with link-time optimisation. At 1 and 8 writers the cut's medians are below the base's lowest run.
  - (c) holds. At 64 writers cachegrind counts the base's step at 5,072.6 instructions and 11.73 last-level misses a record, and the cut's at 5,068.0 and 6.18. At the base's 1,156.8 ns that is 0.2280 ns an instruction and 98.61 ns a miss, so the counts bear at most 1.1 + 547.1 = 548.1 ns. The median saved as built is 396.8 ns, and 452.3 with link-time optimisation *(counted: `cachegrind-b9a-cuts.txt`)*.
  - The parts it moved, as built: at 64 writers the apply from 400.8 to 98.6 ns a record and the judge from 560.0 to 469.1; at one writer the apply from 119.3 to 72.6 and the judge from 261.4 to 218.8.
- **The stack of small cuts is not kept** (`316f4bc`, six commits on `a9d4211`, which holds cut 1's code; the six are not on the branch, DESIGN 5.6 names each). Its aim, written before its runs: one writer, 50 to 100 ns a record.
  - (b) holds both ways at every count. At one writer: 1.957 to 1.997 against 2.434 to 2.491 as built, and 2.143 to 2.202 against 2.487 to 2.520 with link-time optimisation.
  - (c), read on the whole stack, does not hold. At one writer cachegrind counts the base's step at 5,064.3 instructions and 3.771 last-level misses a record, and the stack's at 4,066.7 and 3.780: 997.6 instructions fewer and 0.009 misses more. At the base's 524.7 ns that is 0.1036 ns an instruction and 139.15 ns a miss, so the counts bear at most 103.4 less 1.2 = 102.1 ns. The median saved as built is 108.8 ns, 6.7 ns past what the counts bear (and past its aim's top, 100).
  - That reading, (c) on the whole stack, was taken after these runs, not written before them. The rule as written before them left it open. A cut is kept "only if all four" tests hold, and small cuts are "stacked into one cut": that reads as (c) on the stack too. The stack is "judged together by (b)" and "each keeps its own (c)": that reads as (c) on each part alone, which each part holds (the next line), so read that way the stack would have been kept. The builder took the first reading, and it dropped the stack. It only tightens, so the stack stays out by a builder's line the owner may pull up (STATUS, Next item 4); DESIGN 5.6 names the reading in the rule since the review of step B9a's cuts, before the next stack. *(Both readings since the check of that review's fixes, which found this line giving only the second, as what the rule asked.)*
  - Each part's own counts at one writer, against the commit before it: the judge's change by reference −34.0 instructions, the varints −84.0, the left-out tags from the strict read −556.3, the ASCII test −204.4, the CRC −26.8, a place's words by one load with the ask read inlined −92.1. No part moves the misses by more than 0.007.
  - Where the time past the counts comes from *(reasoned from the parts and the counts)*: the CRC. Slice-by-16 reads its tables in fewer steps that each wait on the one before, so it saves time with few instructions. The seal read 41.2 ns a record at one writer at the base and 30.9 with the stack, and the CRC timed alone 37.6 to 40.9 and 28.4 to 30.6, where the CRC's counts bear about 2 ns. (c) prices each instruction at the step's mean, so it cannot credit a cut that shortens a chain of waits. Without the seal's 10.3 ns the stack saved about 98.5 ns, under the 100.2 its other parts' counts bear: arithmetic, not a judgement, since the stack without the CRC was not judged on runs of its own.
  - The base's five runs at one writer spread from 493.9 to 543.7 ns as built, and the same code read a median of 488.5 in series k's cut runs against 524.7 here. So a median saved moves by tens of ns with the box, and (c) on a cut of about 100 ns sits inside that noise. On `0d03905`, in scratch copies, a like stack (its ASCII test in an earlier form) passed (b) and (c), saving 61.0 ns at one writer as built and 86.2 with link-time optimisation *(measured outside the repo, provisional)*.
- **PK1 at the code that lands**, `a9d4211` (cut 1's code), from series s's base runs: **2.443, 2.947 and 3.749** at 1, 8 and 64 writers as built, and **2.510, 2.963 and 3.775** with link-time optimisation. Series k's cut runs, the same code in the series before, read 2.435, 2.829 and 3.709 as built, and 2.486, 2.921 and 3.816 with link-time optimisation.
  - **PK1 is past its bar of 1.8 both ways at every count**: as built by 36 %, 64 % and 108 %, and with link-time optimisation by 39 %, 65 % and 110 %. Nothing is loosened or moved.
  - To bring it to 1.8 the cuts must still take off 26 %, 39 % and 52 % of the kernel's step as built, about 142, 272 and 421 ns a record at best's 212.8, and 28 %, 39 % and 52 % with link-time optimisation *(arithmetic: one less 1.8 over PK1)*. At step B9a's review the need was 44 %, 63 % and 67 % as built.
  - The rise rule (gate 9): every median here is below the lowest of the whole frame's kept runs before, both ways, so no rise.
- **The store frame**: PK8 reads 19.7 to 34.7 ns as built at `a9d4211` and 22.6 to 25.7 with link-time optimisation, under its bar of 48. `words` over `best`, a reading with no bar since B9a, reads 1.365 to 1.502 as built in series s. Two of those runs are above the highest of the 42 kept as built before, 1.446; the same code in series k read 1.367 to 1.424, and series s's first run started at load 2.69.

### Where the time goes after cut 1

By part, as built, the medians of series s's five base runs (`a9d4211`), ns a record:

| Part | best | kernel, 1 writer | 8 writers | 64 writers |
|---|---|---|---|---|
| ask read | 56.8 | 148.6 | 155.7 | 148.0 |
| judge | 121.1 | 240.3 | 332.5 | 483.4 |
| seal (the CRC); best's close | 0.3 | 41.2 | 39.8 | 39.4 |
| committed | none | 14.3 | 15.2 | 14.8 |
| apply | 33.5 | 79.1 | 95.5 | 100.9 |
| take | 0.4 | 0.2 | 0.2 | 0.2 |
| whole step | 212.8 | 524.7 | 654.6 | 803.6 |

- **At one writer** the kernel takes about 312 ns a record more than best: the judge 119 of it, the ask read 92, the apply 46, the seal 41 and the commit 14. Cachegrind counts the step at 5,064 instructions a record, 2.5 times best's, and 3.77 last-level misses, against best's 3.55 *(counted: `cachegrind-b9a-cuts.txt`, `cachegrind-b9a.txt`)*. So at one writer the gap is instructions: the strict read's walks and text checks (`wire::value::walk` 451, `from_utf8` 386, `wire::value::find` 335 for the left-out tags, `fields` 295), the moves by `memcpy` (301), the apply's places, and the CRC (164).
- **With more writers** the judge grows by 243 ns from 1 writer to 64, and the apply by 22. With the kept answers in the stream's record, what is left of the growth is the stream table. Cachegrind counts 6.18 last-level misses a record at 64 writers where one writer counts 3.77: `Streams::find` from 0.36 to 2.10, where the judge reads the stream's first line with its name and marks, and `Streams::note` from 0.35 to 1.00, while `Group::step`'s 2.00 and `Index::first`'s 1.03 stay as at one writer *(counted)*. That is cut 2, not made.
- With link-time optimisation the parts move alike: the kernel's step 475.7, 560.6 and 729.4 ns, the judge 219.2, 298.6 and 465.0, best's step 192.1.

### What was not tried at step B9a's cuts

- Cut 2, the stream table's find and marks in fewer misses: the forms screened before (the table read in two overlapping passes, and its kin) read no lower at 64 writers on the code before cut 1, and none was judged on cut 1.
- The stack without the CRC, or the left-out tags from the strict read alone (its largest part), judged on runs of their own with an aim written first.
- The apply's own work past the stack's part of cut 5, and the commit (cut 9).
- A CRC by SIMD or a target feature: it needs `unsafe`, an owner's item (DESIGN 5.6 (d)), so it was not made.

## Readings at the cut round (provisional, V5-41)

The owner's answer allows one bounded round of cuts (V5-47; DESIGN 7.2). Its first cut judged is cut 2: the stream table's finds made in the judge's warming, in a pass of their own, so that their cache misses overlap (DESIGN 5.6, candidate 2). It was judged by DESIGN 5.6's rule as written: five kept runs of the cut and five of its base, in turn, each way, as the workspace builds and with link-time optimisation. The base is `39af5909` and the cut `273634c1`; both commits change pages only, over the kernel code of `094eadf` (cut 1's code) and of `59de103` (cut 2's). Odd rounds ran the base first, even rounds the cut. `run.sh` stamped 0 builds running at each start. The runs were made on 2026-12-07 from 04:15 to 04:40 UTC, the box's load 0.79 to 1.33. `calls.mjs` counts the same 7 calls as built and the same 1 with link-time optimisation. Every run passes both checks and its clock check (the glue 1.0 to 8.8 ns a record), and ends `FAIL kernel-vs-best` on PK1's three lines alone.

In each cell: PK1 over the five runs, lowest to highest, and its **median**; then the kernel's whole step in ns a record, lowest to highest, and its median. The best column is best's whole step.

| Commit | way | best | 1 writer | 8 writers | 64 writers |
|---|---|---|---|---|---|
| `39af5909`, cut 1's code, cut 2's base | as built | 221.0 to 233.4 (227.7) | 2.354 to 2.457, **2.425**; 540.7 to 576.8 (545.2) | 2.897 to 3.007, **3.000**; 668.5 to 739.6 (689.9) | 3.684 to 3.845, **3.693**; 826.3 to 880.5 (864.5) |
| `39af5909`, cut 1's code, cut 2's base | link-time | 205.9 to 220.1 (212.9) | 2.429 to 2.502, **2.470**; 498.4 to 579.2 (526.7) | 2.935 to 3.175, **3.055**; 619.1 to 685.3 (659.2) | 3.653 to 3.792, **3.757**; 778.7 to 837.4 (789.0) |
| `273634c1`, cut 2, not kept | as built | 226.1 to 233.4 (226.7) | 2.435 to 2.569, **2.474**; 557.7 to 583.6 (567.6) | 2.673 to 2.788, **2.716**; 617.7 to 631.1 (624.4) | 2.806 to 2.900, **2.841**; 642.2 to 704.0 (654.5) |
| `273634c1`, cut 2, not kept | link-time | 204.6 to 221.2 (208.8) | 2.471 to 2.502, **2.479**; 517.9 to 547.1 (524.3) | 2.693 to 2.749, **2.742**; 569.9 to 592.0 (590.0) | 2.859 to 2.986, **2.892**; 597.7 to 688.3 (608.3) |

- **Cut 2 is not kept** (`273634c1` on `39af5909`; its code is taken out of the tree again). Its aim, written before its code and its runs: 64 writers, 150 to 230 ns a record as built, and nothing at one writer.
  - (b) fails at one writer as built. At a count the cut does not aim at, the rule asks that the median of the cut's runs is not above the highest of its base's. The cut's median is 2.474 and the base's highest run is 2.457. A cut that fails one test is not kept, whatever it saves, so this alone decides it.
  - The rest of (b) holds. At 64 writers every cut run reads below every base run, both ways: 2.806 to 2.900 against 3.684 to 3.845 as built, and 2.859 to 2.986 against 3.653 to 3.792 with link-time optimisation. At 8 writers too, both ways. With link-time optimisation at one writer the cut's median, 2.479, is not above the base's highest, 2.502.
  - (c) as written does not hold at 64 writers. Cachegrind counts the base's step at 5,067.0 instructions and 6.182 last-level misses a record, and the cut's at 5,091.1 and 6.186: both rise, so the counts bear no saving. The median saved is 210.0 ns as built and 180.7 with link-time optimisation *(counted: `cachegrind-cut2.txt`)*. A cut that makes misses overlap takes none out of the counts, so (c) cannot credit it: the open point of DESIGN 7.2. A test proposed for such a cut (DESIGN 5.6) was never in force and is withdrawn, since with (b) failed it would change nothing here.
  - (d) It makes no owner's item.
  - The one-writer reading, as the runs hold it. As built the step read 545.2 ns a record at the base and 567.6 with the cut, 22.4 more; with link-time optimisation 526.7 and 524.3. As built, parts the cut does not touch read higher too: the ask read 154.1 to 164.4 and the apply 83.2 to 89.4. The cut's counts rise by 24.1 instructions a record there, about 2.6 ns at the base's time an instruction. The rule reads the runs as they are, and by them the cut is not kept.
  - The parts it moved, as built: the judge at 64 writers from 531.0 to 316.6 ns a record, at 8 writers from 375.9 to 292.9, and at one writer from 249.6 to 255.4.
- **PK1 at the code that lands**, at cut 2's judgement, cut 1's code, from the base's runs (`39af5909`): **2.425, 3.000 and 3.693** at 1, 8 and 64 writers as built, and **2.470, 3.055 and 3.757** with link-time optimisation.
  - **PK1 is past its bar of 1.8 both ways at every count**: as built by 35 %, 67 % and 105 %, and with link-time optimisation by 37 %, 70 % and 109 %. Nothing is loosened or moved.
  - To bring it to 1.8 the cuts must still take off 26 %, 40 % and 51 % of the kernel's step as built, and 27 %, 41 % and 52 % with link-time optimisation *(arithmetic: one less 1.8 over PK1)*.
  - The rise rule (gate 9): no median here is above the highest of the whole frame's kept runs before, either way, so no rise.
- **For slice 1b**, the form stays a candidate (DESIGN 5.6). With the cut PK1 read 2.474, 2.716 and 2.841 as built and 2.479, 2.742 and 2.892 with link-time optimisation. These are readings of this box in this series, to be read only against their base beside them; made again, the cut is judged afresh, its aim written first.
- **The store frame**: PK8 reads 23.1 to 32.0 ns over the twenty runs, under its bar of 48. `words` over `best`, a reading with no bar since B9a, reads 1.392 to 1.461 as built, inside the kept runs before.

### The stack of small cuts

The round's second judgement is the stack of small cuts at one writer: eight parts on step B11's merged code, judged as one cut by the same rule. DESIGN 5.6, "The small cuts again at the cut round", names the parts, the two left out and the aim, all written before the runs. The base is `3ef5afc2`, the stack's aim over the code of `e9a6f666`; the stack is `0f3a2365`, the eight parts on it. The stack's run files name `0e1b554c`, a commit of the same tree that is not on the branch. Five kept runs of each were made in turn, each way; odd rounds ran the base first. `run.sh` stamped 0 builds running at each start. The runs were made on 2026-12-07 from 09:53 to 10:51 UTC, the box's load 0.79 to 1.06, after restarts of the machine since cut 2's runs, so the two series are read only within themselves. No run was cut short. `calls.mjs` counts the same 7 calls as built and the same 1 with link-time optimisation. Every run passes both checks and its clock checks (the glue 0.5 to 8.6 ns a record). Every run ends `FAIL kernel-vs-best`: on PK1's and PK2's three lines and on PK5 in all twenty, PK5 reading the CRC at about 38 ns on this box where its bar is 32.2; on PK4 in 14 runs (5 of the base's, 9 of the stack's), on PK6 in 14 (4 and 10) and on PK3 in 2 (both the base's).

| Commit | way | best | 1 writer | 8 writers | 64 writers |
|---|---|---|---|---|---|
| `3ef5afc2`, step B11's code, the stack's base | as built | 210.5 to 225.0 (216.6) | 2.356 to 2.481, **2.401**; 498.4 to 581.8 (536.9) | 3.000 to 3.226, **3.135**; 664.9 to 781.8 (697.2) | 3.715 to 4.111, **4.047**; 885.2 to 922.4 (915.5) |
| `3ef5afc2`, step B11's code, the stack's base | link-time | 199.9 to 232.8 (211.6) | 2.286 to 2.450, **2.348**; 468.3 to 567.9 (511.1) | 3.003 to 3.462, **3.128**; 640.7 to 744.5 (649.9) | 4.056 to 4.161, **4.130**; 844.3 to 978.2 (913.4) |
| `0f3a2365` (run as `0e1b554c`), the stack, not kept | as built | 209.0 to 221.8 (218.1) | 1.932 to 2.162, **2.071**; 420.1 to 473.5 (453.1) | 2.825 to 3.063, **2.881**; 603.2 to 666.4 (617.1) | 3.441 to 3.909, **3.857**; 783.8 to 888.7 (854.0) |
| `0f3a2365` (run as `0e1b554c`), the stack, not kept | link-time | 191.2 to 230.3 (210.7) | 2.018 to 2.321, **2.222**; 437.5 to 506.6 (472.6) | 2.935 to 3.180, **3.052**; 588.6 to 685.9 (642.4) | 3.781 to 3.944, **3.894**; 784.7 to 885.7 (830.8) |

- **The stack is not kept** (`0f3a2365` on `3ef5afc2`; its code comes out again in `f43a3097`). Its aim, written before its runs: one writer, 40 to 70 ns a record as built. It saved 83.8 ns there as built, more than its aim's top; the rule does not test the aim's range, only (b) and (c).
  - (b) fails at one writer with link-time optimisation. At the count a cut aims at, every run of the cut must read below every run of its base, each way. Two of the stack's runs, 2.318 and 2.321, read above two of the base's, 2.286 and 2.310. A cut that fails one test is not kept, so this alone decides it.
  - The rest of (b) holds. As built at one writer every stack run reads below every base run, 1.932 to 2.162 against 2.356 to 2.481. At 8 and 64 writers, both ways, the stack's median is not above the base's highest.
  - (c) fails on the whole stack as built. The counts fall 636.2 instructions a record and rise 0.005 last-level misses, which at the base's 536.9 ns bear up to 75.2 less 0.7, so 74.4 ns. The stack saved 83.8 ns (536.9 to 453.1), 9.4 more *(counted: `cachegrind-stack.txt`)*. Each part's own counts fall, by 32.0 to 193.5 instructions a record, so each part shows in its counts. Read on each part alone, (c) would hold; but (b) fails either way, so the open question of how a stack reads (c) (DESIGN 7.2) decides nothing here.
  - (a) The gates were green on the stack's code: fmt and the lints, every test, raft's 41 files, the WASM build and the native and WASM compare (800 seeds), P2, gate 6's trace lines the same as the base's, gate 8's shard, the rule scan and the ledger, the allocation test and the switch check. Gate 10 ran for `stream-numbers.9`, whose marker stayed in place inside a changed function: it bites as at the base, the same lines. Gate 11 was not completed on the stack: 15 of P5's 18 models ran green again before restarts of the machine cut the rest, and none of models/call-stream's 26 required runs ran. Step B11's review ran gate 11 in full when a `stream-numbers` site only moved, so a stack kept would have owed the full run before it landed; this one is not kept and its code is out. (d) It makes no owner's item.
  - Where it saved, as built at one writer: the ask read 142.8 to 122.0 ns a record, the judge 250.6 to 212.6 and the apply 82.5 to 67.6. With link-time optimisation the step saved 38.5 ns (511.1 to 472.6).
  - PK6 went over its bar of 1.268 in all ten of the stack's runs, and in four of the base's. As built the stack's apply with the commit at once fell from 86.5 to 69.5 ns a record, by the medians, and the apply four batches late less, from 102.5 to 95.5, so PK6, the one over the other, rose from 1.189 to 1.385: a cut that makes the apply at once faster than the late one raises this pin. With link-time optimisation the apply at once did not move (72.7 and 72.6) and the late one rose (96.1 to 105.8), PK6 from 1.271 to 1.332; the base's own median there is over the bar, so that way the box's noise is in it too. PK3, field writes, fell from 2.353 to 2.135 as built and from 2.317 to 2.175 with link-time optimisation. PK4 read 4.334 and 4.362 as built and 4.250 and 4.362 with link-time optimisation, over its bar of 4.278 in 4 of the stack's 5 runs that way and in 1 of the base's; the stack does not touch the follower's apply from bytes, and these are not looked into further.
- **The round is over.** It judged two cuts, cut 2 and the stack of small cuts, and kept neither: each failed (b). By the owner's answer (V5-47) what still misses the bar after this round is accepted for slice 1a and owed by the end of slice 1b.
- **PK1 at the code that lands**, step B11's merged code, from the stack's base runs (`3ef5afc2`): **2.401, 3.135 and 4.047** at 1, 8 and 64 writers as built, and **2.348, 3.128 and 4.130** with link-time optimisation.
  - **PK1 is past its bar of 1.8 both ways at every count**: as built by 33 %, 74 % and 125 %, and with link-time optimisation by 30 %, 74 % and 129 %. Nothing is loosened or moved.
  - To bring it to 1.8 the cuts must still take off 25 %, 43 % and 56 % of the kernel's step as built, and 23 %, 42 % and 56 % with link-time optimisation *(arithmetic: one less 1.8 over PK1)*.
  - The rise rule (gate 9): each median here is above the highest of step B11's kept runs (`b11-1.txt` to `-3.txt`: 2.361, 2.901 and 3.763 as built at their highest; `b11-lto-*`: 2.325, 3.108 and 3.971), which another lane made on its own cloud machine. The code is the same, so the rise is not the code's; it is read as the machine's, as at step B10, and was not looked into further.

## Readings at HK's start (provisional, V5-41)

Step HK (spec/SHELL.md 6) reads where the time goes before it cuts anything, on the code it starts from, `2e009b4c`. Six kept runs through `run.sh`, as built and with link-time optimisation in turn, three each (`hk-start-1.txt` to `-3.txt` as built, `hk-start-lto-1.txt` to `-3.txt`), on 2026-12-18 from 11:57 to 12:14 UTC, the box's load 0.60 to 0.99, `run.sh` stamping 0 builds running at each start. Every run passes `calls.mjs`, both checks and its clock checks, and ends `FAIL kernel-vs-best`: on PK1's and PK2's lines, on PK5 in all six (the CRC alone 37.0 to 38.0 ns a record against 32.2), on PK4 in four (4.289 to 4.447 against 4.278) and on PK6 in four (1.275 to 1.551 against 1.268), provisional findings for the owner's laptop as before.

| way | best | 1 writer | 8 writers | 64 writers |
|---|---|---|---|---|
| as built, PK1 | 201.8 to 211.0 (208.0) | 2.297 to 2.314, **2.304**; 484.2 to 488.3 (486.8) | 3.180 to 3.474, **3.370**; 677.5 to 707.1 (695.6) | 4.052 to 4.154, **4.124**; 848.3 to 871.2 (849.2) |
| link-time, PK1 | 189.2 to 195.5 (193.5) | 2.322 to 2.323, **2.322**; 445.5 to 455.3 (447.5) | 3.166 to 3.271, **3.198**; 608.5 to 628.5 (616.0) | 4.134 to 4.162, **4.156**; 793.6 to 807.6 (805.9) |
| as built, PK2 | 134.0 to 138.2 (134.1) | 2.891 to 3.189, **2.902** | 3.783 to 3.856, **3.838** | 5.255 to 5.380, **5.326** |
| link-time, PK2 | 119.5 to 120.8 (120.7) | 2.952 to 2.976, **2.970** | 3.920 to 3.987, **3.944** | 5.320 to 5.376, **5.348** |

The counts are callgrind's, each part of each side's step at 1, 8 and 64 writers, 200 steps less 0 (`callgrind-hk-start.txt`, which says how they are made). The parts' times beside them are the medians of the three runs above, as built:

| Part | best: ns, Ir, LL | kernel 1 writer | 8 writers | 64 writers |
|---|---|---|---|---|
| the ask read | 50.7, 720, 0.00 | 125.9, 1,716, 0.00 | 126.1, 1,716, 0.00 | 126.1, 1,716, 0.00 |
| the judge | 127.5, 809, 3.45 | 226.0, 1,694, 3.38 | 408.2, 1,700, 4.61 | 565.8, 1,698, 5.14 |
| the seal (best's close) | 0.3, 0, 0.00 | 38.6, 171, 0.00 | 37.3, 171, 0.00 | 37.7, 171, 0.00 |
| `Committed` | | 13.1, 142, 0.00 | 13.3, 142, 0.00 | 13.8, 142, 0.00 |
| the apply | 29.0, 415, 0.03 | 80.6, 972, 0.36 | 107.7, 972, 0.91 | 106.6, 972, 1.00 |
| the whole step | 208.0, 1,946, 3.48 | 486.8, 4,696, 3.74 | 695.6, 4,702, 5.52 | 849.2, 4,700, 6.14 |

- At one writer the gap is instructions, 2.4 times best's, with the misses near even; the judge, the ask read and the apply carry most of it (DESIGN 5.6, "Read at HK's start").
- With writers the judge grows by about 340 ns a record from 1 to 64 with no instruction more, by the stream table's misses: `Streams::find` 0.36 to 2.11 a record, `Streams::note` at the apply 0.35 to 1.00.
- To bring PK1 to 1.8 the step must lose 22 %, 47 % and 56 % as built at 1, 8 and 64 writers, and 22 %, 44 % and 57 % with link-time optimisation *(arithmetic)*. Nothing is loosened or moved.

## The keyed hash's cost at HK (provisional, V5-41)

Step HK's guard against keys picked to collide (DESIGN 7.2's point, closed at HK; DESIGN 2.2, "The key index's hash, keyed") hashes a row key with SipHash-1-3 under the group's key, where FNV-1a hashed it before. It is read by counts and by PK1 and PK2, its cost written plainly, not judged by DESIGN 5.6's (b).

**Counted** (`callgrind-hk-guard.txt`, against `callgrind-hk-start.txt`): the whole step counts 87.0 instructions a record more at 1, 8 and 64 writers (4,696.4 to 4,783.4, 4,702.0 to 4,788.9, 4,700.1 to 4,787.0), 80.9 of them in the judge's warming, where each ask's key is hashed once, and 6.0 in the apply, which on the leader's path hashes nothing (CP4: it takes the hash from its tail rows); the last-level misses move by 0.010 a record or less. `sip13` is a call of its own, 116 instructions a record; FNV-1a was inlined into `Group::asks`, which counts 53 fewer.

**Timed**, three kept runs of each side, each way, in turn (`hk-guard-base-1.txt` to `-3.txt` and `hk-guard-keyed-1.txt` to `-3.txt` as built, the same with `-lto-` with link-time optimisation), 2026-12-18 13:26 to 14:01 UTC, the base `51ec862e` (the code of `2e009b4c`), the guard `40182af3`. PK1, low to high and **the median**, then the kernel's whole step, the median in ns a record:

| way | side | 1 writer | 8 writers | 64 writers |
|---|---|---|---|---|
| as built | base | 2.317 to 2.410, **2.329**; 505.9 | 3.233 to 3.336, **3.304**; 731.8 | 4.039 to 4.235, **4.093**; 893.9 |
| as built | keyed | 2.395 to 2.411, **2.401**; 520.0 | 3.309 to 3.372, **3.328**; 724.2 | 4.115 to 4.174, **4.117**; 889.4 |
| link-time | base | 2.288 to 2.356, **2.327**; 465.2 | 3.219 to 3.284, **3.246**; 646.0 | 4.127 to 4.234, **4.213**; 833.8 |
| link-time | keyed | 2.357 to 2.592, **2.502**; 512.5 | 3.323 to 3.428, **3.335**; 705.8 | 4.216 to 4.436, **4.351**; 896.9 |

PK2's medians: as built 2.898, 3.905 and 5.296 at the base against 3.043, 3.901 and 5.543 keyed; with link-time optimisation 2.957, 3.887 and 5.373 against 3.061, 4.017 and 5.520.

- **As built** the guard costs about 14 ns a record at one writer, where the two sides' runs overlap (478.2 to 512.9 ns at the base, 492.0 to 523.4 keyed), and nothing that reads at 8 and 64 writers, where the keyed side's median is the lower: about what its 87 instructions cost at the step's mean rate, 9 ns *(arithmetic)*.
- **With link-time optimisation** it costs 47, 60 and 63 ns a record at 1, 8 and 64 writers, and PK2 33, 35 and 53: past the base's spread at each count (at one writer 459.4 to 468.2 ns), and five to seven times what its counts bear. By the parts at one writer the judge reads 33 ns more, and the ask read and the apply, which the guard does not touch, 8 each, so part of it is the box or where the code sits. Counted with link-time optimisation, after the runs, the step at one writer costs 73.9 instructions a record more (4,629.7 to 4,703.6, callgrind's totals of the bench's 200 steps less none, less the client's) and 0.007 more last-level misses: about 7 ns of the 47. A finding, provisional (DESIGN 7.2, "The keyed hash with link-time optimisation"); nothing is loosened.
- **PK3 and PK4 read it too**, since a field write's judge and a follower's apply from bytes each hash a key once a record: PK3 2.289 to 2.407 at the base, both ways, against 2.380 to 2.516 keyed, over its bar of 2.437 in three of six keyed runs and none of the base's; PK4 4.240 to 4.430 against 4.292 to 4.452, over its bar of 4.278 in six of six keyed runs and two of six at the base. Findings for the owner's laptop, as PK4's and PK6's misses are (V5-48); nothing is loosened.
- **The spread lines are even for every shape** (below, "Counted readings"): no table is empty for any shape at 10,000 or a million keys, the big-endian counters among them, and the fullest table holds at most 1.26 times its share at 10,000 keys and 1.03 at a million.

## The cuts at HK (provisional, V5-41)

DESIGN 5.6, "The cuts at HK" names two cuts, both stacks of small parts aimed at one writer, each judged by 5.6's rule, (a) to (d), on five kept runs of the cut and five of its base, in turn, each way. Its verdicts are in 5.6, "Read at HK's cuts". PK1 low to high and **the median**, then the kernel's whole step, the median in ns a record:

**Cut H1** (fewer instructions on the read and the notes; the base `202944c0`, whose code is `40182af3`'s, the cut `3d7d531e`; 2026-12-18 14:01 to 15:05 UTC; `hk-h1-base-1.txt` to `-5.txt`, `hk-h1-cut-1.txt` to `-5.txt`, and the same with `-lto-`). Not kept: (b) failed at one writer, both ways.

| way | side | 1 writer | 8 writers | 64 writers |
|---|---|---|---|---|
| as built | base | 2.361 to 2.563, **2.453**; 541.1 | 3.367 to 3.445, **3.412**; 760.9 | 4.048 to 4.415, **4.206**; 953.9 |
| as built | cut | 2.212 to 2.397, **2.341**; 581.1 | 3.152 to 3.293, **3.235**; 788.1 | 3.822 to 4.114, **3.977**; 884.7 |
| link-time | base | 2.398 to 2.504, **2.425**; 486.6 | 3.320 to 3.707, **3.378**; 684.8 | 4.145 to 4.466, **4.252**; 875.4 |
| link-time | cut | 2.318 to 2.499, **2.385**; 500.1 | 3.160 to 3.645, **3.437**; 735.2 | 3.777 to 4.544, **4.269**; 899.3 |

PK2's medians: as built 3.007, 4.049 and 5.435 at the base against 2.861, 3.864 and 4.985 with the cut; with link-time optimisation 3.071, 4.157 and 5.477 against 3.074, 4.022 and 5.380. Counted at one writer as built, the cut's step is 4,309.0 instructions a record against the base's 4,783.4, the last-level misses the same (3.754). Best's own step read slower in the cut's runs as built (median 228.4 ns against 221.3), so PK1 fell where the kernel's step in ns did not.

**Cut H2** (the apply's places; the base `6e9be60f`, whose code is `40182af3`'s, the cut `d1e93fbd`; 2026-12-18 15:31 to 16:36 UTC; `hk-h2-base-1.txt` to `-5.txt`, `hk-h2-cut-1.txt` to `-5.txt`, and the same with `-lto-`). Not kept: (b) held at one writer with link-time optimisation and failed as built.

| way | side | 1 writer | 8 writers | 64 writers |
|---|---|---|---|---|
| as built | base | 2.353 to 2.538, **2.440**; 524.1 | 3.299 to 3.702, **3.427**; 772.6 | 3.869 to 4.391, **4.170**; 926.4 |
| as built | cut | 2.239 to 2.378, **2.273**; 519.9 | 3.202 to 3.304, **3.266**; 743.3 | 3.870 to 4.171, **3.951**; 940.8 |
| link-time | base | 2.440 to 2.599, **2.496**; 523.7 | 3.445 to 3.573, **3.507**; 731.4 | 4.260 to 4.550, **4.348**; 899.9 |
| link-time | cut | 2.326 to 2.383, **2.369**; 526.1 | 3.192 to 3.495, **3.417**; 725.1 | 3.874 to 4.314, **4.187**; 905.0 |

PK2's medians: as built 2.977, 3.983 and 5.444 at the base against 2.839, 3.918 and 5.251 with the cut; with link-time optimisation 3.088, 4.201 and 5.662 against 3.013, 4.225 and 5.227. Counted at one writer as built, the cut's step is 4,560.3 instructions a record against the base's 4,783.4, the last-level misses 3.753 against 3.754. Best's own step again read slower in the cut's runs (median 228.4 ns against 212.8 as built, 210.1 against 202.4 with link-time optimisation), though its code is the same in both builds.

Over their bars in these 20 runs, as findings for the laptop (V5-48), nothing loosened: PK5 in all 20; PK4 in 18; PK3 in 9; PK6 in 15.

**Gate 9 at HK's end** (`hk-end-1.txt`: `1aec3f6d`, whose code is the keyed hash's, `40182af3`; as built, one run, 2026-12-18 16:56 UTC, the load 0.72, no build running): PK1 2.465, 3.594 and 4.201 and PK2 2.932, 3.890 and 5.282 at 1, 8 and 64 writers, the accepted, owed misses; over their bars, provisional findings: PK3 2.449 (bar 2.437), PK5 38.4 ns (32.2) and PK6 1.519 (1.268); PK4 4.211 and PK8 23.4 ns `ok`, as is every other line. The run ends `FAIL kernel-vs-best` on those lines, as gate 9 reads it (DESIGN 5.4). A first try was set aside unread, since its bench started at a load of 1.08 raised by its own build. PK2 read for a rise against B10's kept runs: as built at 8 and 64 writers the middle of the new runs is above B10's highest (3.826 and 4.900), on HK's start code (3.838 and 5.326) as on the code that lands (3.983 and 5.444, `hk-h2-base-*.txt`), so not HK's; read as the machine's (DESIGN 5.6, "What HK's cuts leave").

## PK2 to PK6's frames since step B10

Step B10 sets the rest of DESIGN 5.6's timed pins, each frame run after PK1's, its stores dropped before the next is made. How each is read, and how PK3 to PK6 are pinned, was written in DESIGN 5.6 before any of these frames ran.

- **PK5**, the CRC alone: PK1's frame already times `wire::crc` alone over each batch the seal made, outside the step's clock. PK5 is that time at one writer, ns a record, the median of the rounds (the line `PK5 the CRC alone over PK1's sealed batches at 1 writer`).
- **PK2**, PK1's frame at 10,000 rows: the same code (`step::whole`), the same three writer counts and best's same pieces, on rows `u0` to `u9999`, the asks drawn by PK1's draw over those rows. Its bar is PK1's, 1.8 at each count, read both ways as PK1 is. Its lines start `PK2`. At 10,000 rows a second ask of one row in one step is refused by its guard on both sides alike, so each form takes about 98.7 % of the asks, where PK1's take 99.98 %, and the check allows that.
- **PK3**, field writes on rows of two fields: the same frame at a million rows and one writer, each row `{ name: 'user', n }`, each ask a field write of `n` to a whole number, guarded by the row's version. Best's asks carry a path of two text steps, so its judge encodes a field write and its `apply_ops` writes the field (`set_field_at`). The reading is the kernel's whole step over best's.
- **PK4**, a follower's apply from bytes (`step::follower_frame`): each side's leader, PK1's at one writer, judges and seals the step outside the clock; then inside it the kernel's follower, a group that never leads, takes `Input::Apply` of the leader's sealed batch and `Input::Take`, and best's follower, a store made as the leader's is, takes `Store::spans` over each of the leader's batches, `apply_spans` between `begin_batch` and `end_batch`, then its `take`: its apply of a record from the bytes, as its own apply thread runs it. A check after the untimed round wants both followers' rows the same and each to have applied every record its leader took. The kernel's apply reads each batch's CRC and best's does not: not adjusted, as in PK1.
- **PK6**, the apply after a lag (`step::lag_frame`): two kernel groups at one writer, a million rows. One runs PK1's step, the commit at once. The other judges, seals and appends four steps, then one `Committed` for all four, applies the four batches from their tail rows at once, and takes once. The two run in turn, round after round, and the reading is the second's apply time a record over the first's. With the lag a second ask of one row within the four steps is refused by its guard where a step at once takes it, so the two groups' rows part a little, and the check reads only that each answered every ask and handed on a notice for each it took.

Until their bars were written, PK3 to PK6 printed a `read` line with no verdict. Since their bars (DESIGN 5.6's table, below) each prints `ok` or `FAIL` against its bar, as PK8 does.

## Readings at step B10

Six kept runs at `089ac47`, through `run.sh`, nothing uncommitted, no build running at the start of any: three as built (`b10-1.txt` to `b10-3.txt`), the first green reading of PK3 to PK6 (the third to fifth runs of their frames: two trial runs at code not yet committed came first, below), and three with link-time optimisation (`b10-lto-1.txt` to `b10-lto-3.txt`) for PK1 and PK2, which are read both ways. Each run is green by DESIGN 5.6's rule: `calls.mjs` passes, every check holds, and only PK1's and PK2's lines fail. All numbers here are from the shared cloud box and are provisional (V5-41, V5-47 item 4).

| Pin | As built, three runs | With link-time optimisation | Bar |
|---|---|---|---|
| PK1, 1 / 8 / 64 writers | 2.381, 2.381, 2.370 / 2.963, 3.004, 2.964 / 3.878, 4.236, 3.852 | 2.364, 2.295, 2.375 / 2.971, 2.938, 3.162 / 4.054, 4.054, 4.296 | 1.8 at each |
| PK2, 1 / 8 / 64 writers | 3.025, 3.041, 3.022 / 3.777, 3.801, 3.826 / 4.866, 4.729, 4.900 | 3.150, 3.172, 3.223 / 3.727, 4.039, 4.228 / 5.150, 5.106, 5.963 | 1.8 at each |
| PK3 | 2.341, 2.331, 2.437 | 2.313, 2.429, 2.281 | 2.437, pinned from the first column |
| PK4 | 4.234, 4.278, 4.270 | 4.140, 4.183, 4.122 | 4.278 |
| PK5, ns a record | 31.9, 32.1, 31.8 | 32.0, 31.9, 32.0 | 32.2 |
| PK6 | 1.268, 1.192, 1.160 | 1.265, 1.190, 1.219 | 1.268 |

- **PK2 is past its bar at every count, both ways**, by more than PK1 is. At 10,000 rows best's whole step falls from about 180 ns a record to about 113, since its rows and its one table sit in the cache, while the kernel's falls only from about 425 to 342 at one writer. Most of what the kernel pays over best does not shrink with fewer rows: the strict ask read (about 105 ns against best's 40), the CRC (about 30 ns, best's checksum is 0), the commit (12 ns) and the judge's streams and kept answers, which best does not have (the judge 140 ns against best's 49). So PK2's ratio is higher than PK1's, a finding: it joins PK1's open point (DESIGN 7.2), and the cuts ranked for PK1 are its cuts too.
- **PK3**, field writes on two-field rows, reads about as PK1 does at one writer. The kernel's apply of a field write costs about twice its whole-row set (120 to 130 ns against 60), where best's grows from 25 to 46.
- **PK4**, a follower's apply from bytes and its take, reads about 4.2 times best's: about 800 ns a record against best's 190. It reads the batch strictly and checks its CRC, hashes each key in a pass of its own, finds each row and its stream, keeps each answer and makes each notice, where best's `apply_spans` writes spans into slots it already knows *(reasoned from the code; not counted)*. Its bar is pinned at that reading; where the time goes is not split yet (DESIGN 7.2).
- **PK5** is the CRC alone, about 32 ns a record at about 60 bytes a record.
- **PK6**, the apply four batches late over the apply at once, reads 1.16 to 1.27 as built, and its rounds spread from about 1.0 to 1.9 in a run. Its bar is the highest of the three runs, as the rule says, so it sits at the top of what three runs showed, and a later run on this box with nothing changed may read above it. Such a run fails, and is looked into as any reading over its bar; the bar is not loosened.

**After the bars, at B10's code** (`a7ad6c9`, six scratch runs through `run.sh`, not kept, three of B10's code and three with the warming below, in turn; provisional):
- **The box's noise alone goes over PK3 to PK6's bars** (counted in full at step B10's review, which found this line naming only PK5's failure). With nothing changed, eleven runs at B10's bench code went over a bar six times: PK3 once (2.532 against 2.437), PK4 twice (4.315 and 4.280 against 4.278), PK5 twice (32.3 and 32.2 against 32.2) and PK6 once (1.317 against 1.268). The eleven: three runs with the bars written but not yet committed, at `56f5e7c` just before the pin's commit (PK6 1.317 in one, PK5 32.3 in another); the three of B10's code here (PK5 32.2 in one); the run with no plant of `plants.mjs` at `11cef29` (PK4 4.315, below) and again at `a551d0e` (PK4 4.280); and three of B10's review at `a551d0e` (PK3 2.532 in one). Only five read all four `ok`, and a twelfth run, the other review's, read PK5 32.3 again. None is kept. Before the kept reading came two trial runs of the frames at code not yet committed, with no bars: PK3 2.349 and 2.326, PK4 4.031 and 4.267, PK5 31.6 and 31.8, PK6 1.185 in the second; in the first, PK6's check stopped the bench (DESIGN 5.6 says how that check changed). They are not part of the reading by DESIGN 5.6's rule, and they sit inside its spread. Nothing is loosened and no run is made again to pass; how PK2 to PK6 are read went to the owner, as two questions (does V5-47 cover PK2, and how PK3 to PK6 are read on the cloud box) with three options and each option's cost, and was answered on 2026-12-07 by option A (V5-48): PK2's miss is accepted for slice 1a as PK1's is, PK3 to PK6 keep these bars, and a cloud reading over one is a provisional finding judged on the owner's laptop (DESIGN 5.4 gate 9, 7.2 and 7.3 item 8). The worst misses here, PK3's and PK6's, are each 3.9 % over the bar, PK4's 0.9 % and PK5's 0.3 %.
- **The apply from bytes' warming, weighed** (DESIGN B6's row): a pass after the hash pass that makes each record's key index find and reads two words of its place, as the judge's warming does, took the kernel's follower from 818 to 840 ns a record to 519 to 522, PK4 from 4.14 to 4.24 to 2.64 to 2.70; nothing else moved past its spread. It is not kept: as tried it makes each find twice. The built form, the apply taking the warming's find on as the judge does, is an open point (DESIGN 7.2).
- **`plants.mjs` at B10's pages** (`11cef29`) ended `FAIL plants`: every plant was caught, but its run with no plant read PK4 at 4.315 against its bar of 4.278, with nothing changed, so that run failed. It is one of the six counted above; the bar is not loosened and the run is not made again to pass (DESIGN 7.2).
- **PK1 at 64 writers** reads 3.86 to 3.96 in these runs and 3.85 to 4.24 in the kept B10 runs, above the 3.64 to 3.76 that B9a's cuts' five kept runs read at `a9d4211`; three runs at `a9d4211` on the same day read 3.93 to 3.98, so the rise is the box's, not the code's.

## `equals` on wide and deep rows

`wire::value::equals` timed against the strict read of the same value, on the nine cases of `crates/wire/tests/equals_common/mod.rs` (the bench keeps a copy of their makers in `src/equals_cases.rs`, since a crate cannot reach another's test module). F is a flat object of that many keys; D a row nested that many deep, four keys a level; W8 a row nested 8 deep, 64 keys a level. In every case `b` holds `a`'s keys in reverse order in every object, so the two are out of step at every level. The equal pair is `a` and `b`; the unequal one is `a` and `b` with the last number at the innermost level one less, so the difference is reached last. Each pair is read two ways: `equals(a, b)`, which brings a room of its own ("no room"), and `equals_in(a, b, &mut room)`, with a `Keys` kept across the calls ("warm room"). Each is timed in turn with the strict read of `b` in its own warm room, `max(20, 2,000,000 / k)` calls a block, `k` the keys in all of the value's objects, 15 rounds; the reading is the median of the rounds' ratios, so one case gives four lines.

The bar is 5 (V5-70): `equals` at most 5 times the strict read of the same value, on every line, a line at the bar holding. The same cases are read by `crates/wire/tests/equals_time.rs`.

One run, as built, at commit `23d7a124` *(measured, provisional (V5-41): this box)*:

| Case | Keys | Pair | No room: equals, strict read, times | Warm room: equals, strict read, times |
|---|---|---|---|---|
| F17 | 17 | equal | 1.02 µs, 730 ns, 1.38 | 1.42 µs, 1.12 µs, 1.27 |
| F17 | 17 | unequal | 1.03 µs, 793 ns, 1.29 | 1.26 µs, 1.05 µs, 1.20 |
| F64 | 64 | equal | 5.18 µs, 3.65 µs, 1.41 | 4.89 µs, 3.59 µs, 1.35 |
| F64 | 64 | unequal | 4.36 µs, 2.99 µs, 1.46 | 3.26 µs, 2.54 µs, 1.30 |
| F300 | 300 | equal | 24.1 µs, 15.5 µs, 1.50 | 19.9 µs, 12.1 µs, 1.56 |
| F300 | 300 | unequal | 23.9 µs, 16.3 µs, 1.52 | 26.9 µs, 15.1 µs, 1.74 |
| F10000 | 10,000 | equal | 1.57 ms, 812 µs, 1.93 | 1.15 ms, 523 µs, 2.15 |
| F10000 | 10,000 | unequal | 1.46 ms, 717 µs, 2.03 | 1.45 ms, 501 µs, 2.21 |
| D2 | 8 | equal | 448 ns, 217 ns, 2.17 | 259 ns, 148 ns, 1.75 |
| D2 | 8 | unequal | 467 ns, 203 ns, 2.19 | 396 ns, 239 ns, 1.66 |
| D8 | 32 | equal | 1.60 µs, 864 ns, 1.94 | 1.16 µs, 719 ns, 1.61 |
| D8 | 32 | unequal | 1.25 µs, 614 ns, 1.95 | 1.42 µs, 870 ns, 1.61 |
| D30 | 120 | equal | 5.79 µs, 3.24 µs, 1.78 | 5.33 µs, 3.33 µs, 1.60 |
| D30 | 120 | unequal | 5.75 µs, 3.27 µs, 1.75 | 5.20 µs, 3.23 µs, 1.61 |
| D60 | 240 | equal | 11.3 µs, 6.73 µs, 1.71 | 10.5 µs, 6.61 µs, 1.60 |
| D60 | 240 | unequal | 11.3 µs, 6.59 µs, 1.70 | 10.6 µs, 6.77 µs, 1.56 |
| W8 | 512 | equal | 39.0 µs, 27.5 µs, 1.41 | 36.2 µs, 27.2 µs, 1.33 |
| W8 | 512 | unequal | 39.6 µs, 27.7 µs, 1.45 | 33.2 µs, 23.8 µs, 1.36 |

Every line holds the bar, the highest 2.21 times, on the widest flat row. `equals_in` reads the bytes of the two values at most twice over (`wire`'s E3, a unit test that counts the bytes every reader steps over), so a deep row costs what a strict read of it does, a few times over, never a walk a level: D60's lines read as D8's do. A compare keeps a member of 16 bytes for each key of an object out of step, and none for an array's items.

## Counted readings

These are counts, the same on every machine.

**How keys spread over the key index's 64 tables.** The index picks a table by the top 6 bits of the key's hash:

| Keys | Shape | FNV-1a, to HK: tables empty, fewest, most a table | Keyed, since HK: tables empty, fewest, most a table | Even |
|---|---|---|---|---|
| 10,000 | `u{i}` | 8, 0, 580 | 0, 117, 188 | 156 |
| 10,000 | `user:{i}` | 12, 0, 500 | 0, 128, 183 | 156 |
| 10,000 | `{i:08}` (8 digits) | 8, 0, 670 | 0, 120, 197 | 156 |
| 10,000 | uuid-like (random hex) | 0, 136, 187 | 0, 133, 180 | 156 |
| 1,000,000 | `u{i}` | 0, 12,720, 18,950 | 0, 15,403, 15,798 | 15,625 |
| 1,000,000 | `user:{i}` | 0, 12,506, 19,200 | 0, 15,364, 15,975 | 15,625 |
| 1,000,000 | `{i:08}` (8 digits) | 0, 13,090, 18,350 | 0, 15,429, 15,998 | 15,625 |
| 1,000,000 | uuid-like (random hex) | 0, 15,355, 15,871 | 0, 15,335, 16,042 | 15,625 |
| 10,000 | `u64 be`: a counter as 8 raw bytes, big-endian | 62, 0, 6,984 | 0, 129, 189 | 156 |
| 10,000 | `u64 le`: the same, little-endian | 0, 137, 171 | 0, 133, 192 | 156 |
| 10,000 | `u32 be`: a counter as 4 raw bytes, big-endian | 63, 0, 10,000 | 0, 136, 182 | 156 |
| 1,000,000 | `u64 be` | 37, 0, 95,399 | 0, 15,258, 15,968 | 15,625 |
| 1,000,000 | `u64 le` | 0, 15,550, 15,717 | 0, 15,328, 16,031 | 15,625 |
| 1,000,000 | `u32 be` | 43, 0, 120,372 | 0, 15,292, 15,889 | 15,625 |

*Since HK* the bench hashes under the fixed key the world and the tests hand in (`Key::FIXED`); a server's key is drawn once a life, and any key spreads alike *(the keyed column: the spread lines of `hk-guard-keyed-1.txt`, the same in every run)*. The lines below the table are FNV-1a's, as found; the keyed hash leaves no shape crowded.

Keys that count up spread unevenly: at 10,000 rows 8 to 12 tables hold none, and one holds 3 to 4 times its share. The counts for `u{i}` and `user:{i}` are the ones step B2's review found. At a million rows no table is empty, but the fullest holds about a fifth more than its share, so some tables double before others.

Counters held as raw big-endian bytes, as keys kept in order often are, crowd into a few tables (the rows `u64 be` and `u32 be`, added after step B3's review). Such keys differ only in their last bytes, and FNV-1a lets the last bytes change few of the top bits that pick a table. At 10,000 rows 62 of the 64 tables are empty for 8-byte counters, and all 10,000 4-byte counters fall in one table; at a million rows one table holds six to eight times its share. The same counters little-endian spread evenly. These are an ordinary shape of key, not keys picked to collide, and they undo what the split into 64 tables is for: one table then grows alone, in long doublings. So the hash that picks a table must mix a key's last bytes into its top bits (DESIGN 7.2).

**The store's size at a million rows:** 977 chunks of 1,024 places (122 MiB), and a key index of 2,621,440 slots (20 MiB), each table 32,768 or 65,536 slots. Best's one table holds 2,097,152 slots (16 MiB) for the same rows.

**What a burst of long rows leaves.** 10,000 rows set to 200-byte values, then back to 30 bytes: 10,000 buffers made, none held, 10,000 on the free list, which keep 2,048,890 bytes of room that no row uses. `Big` keeps a buffer's room when it goes back (CP1), and nothing gives that room back yet. No page names this cost yet; it is an input for the dials (DESIGN 7.2).

## The dials

The row store's dials are the chunk size (1,024 places), the key index's 64 tables, and the pool of kept answers (DESIGN 7.2). They are the kernel's constants, so this bench reads them as they are. Their first values stand from step B3: the frame above is the first measured reading at those values. Slice 1b's runs settle them.

To see whether the frame tells the dials apart, the bench ran against copies of the kernel, each with one constant changed, made from commit `3cd718c` and not kept. The four tries ran one each between runs 1 and 5 above, in turn with them. The two that read above the runs as built ran again between runs 6 and 8. Each try's whole output is in `results/`, its first line naming the constant changed:

| Kernel | Run | words | best | PK1 | PK8 | What it holds at a million rows |
|---|---|---|---|---|---|---|
| 256 places a chunk | [1](https://github.com/pemrouz/fero/blob/06104b4d/perf/kernel-vs-best/results/dial-chunk-256.txt) | 134.5 | 95.4 | 1.413 | 22.6 ns | 3,907 chunks |
| 1,024 places a chunk, 64 tables (as built) | runs 1 to 8 | 129.8 to 144.6 | 94.1 to 103.5 | 1.351 to 1.429 | 20.7 to 25.8 ns | 977 chunks; 2,621,440 index slots (20 MiB), 32,768 to 65,536 a table |
| 4,096 places a chunk | [1](https://github.com/pemrouz/fero/blob/06104b4d/perf/kernel-vs-best/results/dial-chunk-4096.txt), [2](https://github.com/pemrouz/fero/blob/06104b4d/perf/kernel-vs-best/results/dial-chunk-4096-2.txt) | 153.3, 133.0 | 101.5, 97.0 | 1.467, 1.379 | 26.8, 24.2 ns | 245 chunks |
| 16 tables | [1](https://github.com/pemrouz/fero/blob/06104b4d/perf/kernel-vs-best/results/dial-tables-16.txt) | 150.0 | 104.3 | 1.398 | 22.5 ns | 2,228,224 index slots (17 MiB), 131,072 to 262,144 a table |
| 256 tables | [1](https://github.com/pemrouz/fero/blob/06104b4d/perf/kernel-vs-best/results/dial-tables-256.txt), [2](https://github.com/pemrouz/fero/blob/06104b4d/perf/kernel-vs-best/results/dial-tables-256-2.txt) | 154.5, 138.1 | 105.8, 97.6 | 1.451, 1.413 | 26.5, 25.4 ns | 2,863,104 index slots (21 MiB), 4,096 to 16,384 a table |

Every try's PK1 falls inside the eight runs' spread as built (1.351 to 1.429) but two first tries, 4,096 places a chunk (1.467) and 256 tables (1.451), and those two read inside it when run again (1.379 and 1.413). Every try's PK8 is within about 1 ns of the runs as built (20.7 to 25.8 ns). So find and set on known keys does not tell these values apart past the box's noise, no value read faster, and the first values stand. What does tell them apart is not in this frame: a chunk's size is the room a small region holds and does not use (128 KiB at 1,024 places), and a table's size is how much one doubling copies, a pause on the writer's thread (at a million rows a doubling makes a table of up to 512 KiB with 64 tables, 2 MiB with 16). Slice 1b's runs, with real regions and real growth, settle them. The pool of kept answers does not exist before step B5.

## Files

- `Cargo.toml`: the bench, its own workspace, the workspace's release profile.
- `src/main.rs`: the four forms of the store frame, the check that they agree, the rounds, and the readings; `equals`' lines; and the count mode.
- `src/equals_cases.rs`: the nine cases `equals`' lines read, a copy of the makers of `crates/wire/tests/equals_common/mod.rs`; keep the two alike.
- `src/step.rs`: PK1's frame since step B9a, the whole step, the kernel's through its door at 1, 8 and 64 writers and best's through its pieces, each side with its client outside the clock; since step B10 the same frame for PK2 and PK3, PK4's follower frame and PK6's lag frame; and each side's count for cachegrind.
- `bytes/`: the kernel's place written as bytes, for PK8 only.
- `calls.mjs`: the check that the two place forms are called alike in their timed rounds.
- `plants.mjs`: the mistakes `calls.mjs`, `run.sh` and the bench's checks must catch, each planted in a copy of the bench; run it after a change to `calls.mjs`, to `run.sh`, to the bench's forms or either place form, or to the toolchain. Since step B9a it plants mistakes in PK1's frame too (the kernel's asks with no guard, best's take left out, the kernel's take left out, and since B9a's review each side's apply run outside its clock and, since the check of that review's fixes, each side's ask read counted twice), each caught by PK1's checks before any round is timed, a clock plant by the clock check by name, and until the check of step B10's fix round it passed the bench with no plant when the run ended `FAIL kernel-vs-best` on PK1's lines alone, and from step B10 on PK1's and PK2's. Since step B10's review it plants one mistake in each of PK3's, PK4's and PK6's frames (PK3's field write aimed at a field best does not write, PK4's kernel follower applying nothing, PK6's late batches never applied), each stopped by its own frame's check, by that check's words, before any round of that frame is timed; PK2's frame is PK1's code and check, and PK5 is read in PK1's frame, so PK1's plants stand for them. Since the check of step B10's fix round its run with no plant is judged on the bench's checks alone: every frame's check holds and prints its line, the clock checks read `ok`, every pin prints its verdict, the exit matches the last line, and no line fails but a timed verdict. A timed line over its bar, any pin's alike, is said as information, and gate 9 reads it (DESIGN 5.4); before, the tool forgave PK2's lines and failed on PK3 to PK6's noise. `node perf/kernel-vs-best/plants.mjs selftest` checks that judgement on made-up runs, with no build, and ends `ok plants selftest: 13 cases`. Since the same check a second plant sits in PK6's frame: its lag taken away, a lag of one batch, which PK6's check stops by `the lag is not there`.
- `run.sh`: one run, stamped with its commit, toolchain, the call check, its start and the builds running then, for `results/`; it stops before the bench if `calls.mjs` fails.
- `results/run-1.txt` to `run-8.txt`: the eight recorded runs at `3cd718c`, whole; `run-9.txt` to `run-11.txt`: the three at `9cf3378`, after each form's round became a function of its own; `run-12.txt` to `run-15.txt`: the four at `be1889d`, step B4's; `run-16.txt` to `run-18.txt`: the three at `00988e5`, step B5's; `run-19.txt` to `run-21.txt`: the three at `52b8b3e`, after the check of step B5's review fixes; `run-22.txt` to `run-24.txt`: the three at `c0fc179`, step B6's; `run-25.txt` to `run-27.txt`: the three at `5c075b9`, with the first reading of the whole step; `run-28.txt` to `run-30.txt`: the three at `d01fce1`, after the check of step B6's review fixes; `run-31.txt` to `run-33.txt`: the three at `f3d980e`, step B7's; `run-34.txt` to `run-36.txt`: the three at `2346796`, step B8's; `run-37.txt` to `run-39.txt`: the three at `adfc6a5`, the first of PK1's whole frame, step B9a's; `run-40.txt` to `run-42.txt`: the three as built at `cb367af`, after step B9a's review, made in turn with `lto-1.txt` to `lto-3.txt`, the same commit with link-time optimisation.
- `results/in-turn-*.txt`: step B3's commit `9cf3378` and step B4's `be1889d`, three runs of each in turn, from copies of the tree, so `run.sh` stamped `commit none`; each file's first line names the commit copied and its place in the turn. Since step B9a's cuts, `in-turn-<commit>-1.txt` to `-5.txt` and `in-turn-<commit>-lto-1.txt` to `-lto-5.txt` are the kept runs that judged a cut, made from a worktree at that commit, so `run.sh` stamped it: `783d5a9` (cut 1's base, the code of `0d03905`) in turn with `32cb05b` (cut 1), and `a9d4211` (cut 1's code) in turn with `316f4bc` (the stack of small cuts, not kept, so not on the branch); and at the cut round `39af5909` (cut 1's code, cut 2's base) in turn with `273634c1` (cut 2, not kept, its code taken out again), and `3ef5afc2` (step B11's code, the small cuts' base) in turn with `0e1b554c` (the stack of small cuts, not kept; on the branch the same tree is `0f3a2365`, its code taken out again). Odd rounds ran the base first, even rounds the cut. At step B11b, gate 9's reading of a change that is not a cut, `in-turn-3ffbb6b1-1.txt` to `-3.txt` and `-lto-1.txt` to `-lto-3.txt` (step B11 merged) ran in turn with `in-turn-840d3f2c-*` (the exact below-bytes refusal), three each way, the base first in odd rounds.
- `results/lto-look.txt`: one run built with link-time optimisation at step B3, not a pin; `results/lto-look-b9a.txt`: the same on PK1's whole frame at step B9a; `results/lto-1.txt` to `lto-3.txt`: since step B9a's review a kept reading, with link-time optimisation, in turn with runs 40 to 42.
- `results/cachegrind-b9a.txt`: cachegrind's counts of PK1's frame at step B9a, each side's step alone, a record, by function and by line.
- `results/cachegrind-b9a-cuts.txt`: cachegrind's counts of the kernel's step at step B9a's cuts, a record: each commit judged, each part of the stack against the one before it, rule (c)'s sums, and the functions with the most instructions and misses.
- `results/cachegrind-b11b.txt`: cachegrind's counts of the kernel's step at step B11b, a record, the exact below-bytes refusal against step B11 merged, at 1, 8 and 64 writers.
- `results/cachegrind-pk4-b11b.txt`: cachegrind's counts of PK4's frame, a follower's apply from bytes and its take, a record, at step B11b and its fixes against step B11 merged, from a count mode added outside the repo for it: under half a percent more instructions, and no more misses.
- `results/cachegrind-cut2.txt`: cachegrind's counts of the kernel's step at the cut round, a record: cut 2 and its base at 1, 8 and 64 writers, the functions its aim named or weighed, and rule (c)'s sum.
- `results/cachegrind-stack.txt`: cachegrind's counts of the kernel's step at the cut round's stack of small cuts, a record at one writer: the base and each part against the commit before it, the functions that moved most, and rule (c)'s sum on the whole stack.
- `results/callgrind-b9a.txt`: callgrind's counts of the same frame by call site, at step B9a's review: each call's instructions a record with all it calls, for the open batch's writes, every `memcpy`, the judge's walk for left-out tags and the strict read's text checks, kernel and best.
- `results/hk-start-1.txt` to `-3.txt` and `hk-start-lto-1.txt` to `-3.txt`: step HK's start reading at `2e009b4c`, as built and with link-time optimisation, in turn.
- `results/callgrind-hk-start.txt`: callgrind's counts at step HK's start, each part of each side's step by the calls between its clock reads, at 1, 8 and 64 writers, and the functions with the most instructions.
- `results/hk-guard-base-1.txt` to `-3.txt`, `hk-guard-keyed-1.txt` to `-3.txt`, and the same with `-lto-`: the keyed hash's cost at HK, its base `51ec862e` and the guard `40182af3` in turn, as built and with link-time optimisation.
- `results/callgrind-hk-guard.txt`: callgrind's counts of the step with the keyed hash, made as `callgrind-hk-start.txt`'s.
- `results/hk-h1-base-1.txt` to `-5.txt`, `hk-h1-cut-1.txt` to `-5.txt`, and the same with `-lto-`: cut H1's kept runs and its base's, in turn, as built and with link-time optimisation.
- `results/hk-h2-base-1.txt` to `-5.txt`, `hk-h2-cut-1.txt` to `-5.txt`, and the same with `-lto-`: cut H2's kept runs and its base's, in turn, as built and with link-time optimisation.
- `results/hk-end-1.txt`: gate 9 at HK's end, on the code that lands, as built.
- `results/dial-*.txt`: the dial tries, each against a copy of the kernel with one constant changed. The copy was not a git checkout, so `run.sh` stamped `commit none`; each file's first line names the commit copied and the constant changed.
