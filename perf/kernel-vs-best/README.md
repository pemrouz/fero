# The kernel against best

This bench times the kernel ([crates/kernel](../../crates/kernel/README.md)) against **best**, the fastest Rust core the probes found ([probe P4](../../probes/p4/README.md), the stacked form), whose code is in [best/](best). Both sides do the same work, in turn, on one box, so a reading is a ratio, and most of the box's speed cancels out. It holds the kernel's timed relative pins, PK1 to PK6 and PK8 (PK7 is a count, in the kernel's tests), and the bar on `wire`'s `equals`. It is a tool, never shipped, outside the workspace. What the kernel pays over best, the rule that keeps a cut and the cuts tried are in [crates/kernel/DESIGN.md](../../crates/kernel/DESIGN.md) 5.6.

| File | What it holds |
|---|---|
| `run.sh` | one stamped run: commit, toolchain, way of building, `calls.mjs`, start time, builds on the box, then the bench |
| `src/main.rs` | the store frame (PK8), `equals`, the counted lines, the bars, `count`'s arguments |
| `src/step.rs` | the frames of PK1 to PK6: each side's step and client, the checks, the clock check |
| `src/step/count.rs` | `count`: one side alone, the rowless ones among them |
| `src/equals_cases.rs` | `equals`' nine cases, a copy of the makers in `crates/wire/tests/equals_common/shared.rs` |
| `bytes/` | the crate `place-bytes`: the kernel's place written as bytes, line for line after `place.rs` and `chunks.rs`, for PK8 only |
| `best/` | best's Rust core. Its code does not change: a change there moves every bar |
| `calls.mjs`, `plants.mjs` | the checks of the bench itself (last section) |
| `results/` | six kept cloud runs, `b11-*` as built and `b11-lto-*` with link-time optimisation; `perf/laptop/check.sh` needs them |

## Run it

```
sh perf/kernel-vs-best/run.sh                                  # as built
CARGO_PROFILE_RELEASE_LTO=fat sh perf/kernel-vs-best/run.sh    # with link-time optimisation
node perf/kernel-vs-best/plants.mjs                            # the bench's checks catch their mistakes
node perf/kernel-vs-best/plants.mjs selftest                   # only how a run is judged, no build
```

A run takes a few minutes after the build and needs Linux on x86-64, Node, `objdump` and `nm`. A run worth keeping is made alone, at a commit with nothing uncommitted, at a load under 1 with no build running (`builds at start: 0`). On the laptop, `sh perf/laptop/run.sh pk` makes the series.

**Counts**, for a change too small to time. `count <side> <writers> <steps> [rows] [names]` runs one side untimed: its store made, one round, then the steps given (at most 2,000). Rows are PK1's million unless given; `10000` counts PK2's shape. With `names`, a kernel side's writes each carry a lock in place of their version guard (spec/SURFACE.md 5.16): row `r`'s `l{r % names}`, all at one token, so after the round every write meets its fence and passes. The run says how many fences the leader's table then holds.

```
CARGO_PROFILE_RELEASE_DEBUG=line-tables-only cargo build --release --manifest-path perf/kernel-vs-best/Cargo.toml
valgrind --tool=cachegrind --cache-sim=yes --LL=2097152,16,64 perf/kernel-vs-best/target/release/kernel-vs-best count kernel 64 200
```

A side's count a record is its run with 200 steps less its run with 0, over 51,200 records, less the same for its client (`kernel-client`, `best-client`). The lock side is read the same way, each run with `names`, and its last-level misses from cachegrind's `DLmr`, `DLmw` and `ILmr`. On the kernel's side half of `wire::crc::update` is the CRC timed again outside the step; take it out. `follower` less `follower-leader`, both at 1 writer and 200 steps, is PK4's kernel side alone. `rowless`, `rowless-follower` and `rowless-follower-leader` are `kernel`, `follower` and `follower-leader` on groups that keep no rows (spec/SURFACE.md 5.18), each ask a whole-row set with no guard, and are read the same way. The last cache level is set to 2 MiB, one core's own.

## What every frame holds alike

A bar or a frame never changes after a reading; a bar may only tighten. A run that breaks one of these lines is a new frame and says so.

- **The build** is the workspace's release profile, copied: opt-level 3, overflow checks on, no link-time optimisation, no debug info. With the kernel's `switch` or `tally` on, the bench does not build. Huge pages are off.
- **The rounds.** A step is 256 asks, a round 2,000 steps, 512,000 asks. One round of each form goes untimed, then 21 are timed, the forms in turn, the first moving on by one each round. A reading is the median, over the rounds, of the ratio (or the difference) inside one round.
- **The stores.** Each form has its own, so none starts on places another has just warmed.
- **The rows** are `u0` to `u999999`, each `{ name: 'user', n, tags }` with `tags` one text on both sides. The judge takes arrays now, but the text stays, so all readings share a frame. Only the store frame uses best's own row, whose `tags` is an array. The asks go to rows drawn by best's feeder's draw.
- **A client on each side**, outside the clock, makes a step's asks before the step and hears its answers after it. Each ask carries as its version guard the version the client last heard for that row.
- **Both sides take every step.**
- **Each side warms only as its own code does.** The bench's own warming is in the store frame alone.
- **The check** stops the bench after the untimed round, before any round is timed, unless both sides hold the same rows and took the same asks. Guards may refuse at most 10 asks in 10,000, and in PK2's frame 200.
- **The clock check**, on the frames of PK1 to PK3. What is left of a round once the step's parts, the client and the CRC timed alone are taken out must be from 0 to 15 ns a record, and the CRC alone at most the seal's part and 15 ns, both after the untimed round and as the median of the rounds. So a part outside its clock, or counted twice, shows, unless it costs under 15 ns (the take, best's close, `Appended`).

## The pins

- **PK1: at most 1.8 times best's time a record, at each of 1, 8 and 64 writers.** The kernel's whole leader step through its one door, each part timed alone: the ask read, `Asks`, `Seal` with its CRC, `Appended`, `Committed`, `Apply` of the batch just sealed from the tail rows, `Take`. Best's side is the pieces its own step calls: `judge::parse`; `Rows::find_all`; for each ask `Rows::logend`, `Judge::decide`, `Rows::set_logend` and `Judge::encode_in_place`; `Batcher::close`; `Rows::apply_ops`, its notices on, lean; `Rows::take`. Whole-row sets on known keys, one stream a writer, over a group of 4,096 slots. Best has no streams, so one best form stands beside the three kernel forms.
- **PK2: 1.8 times at each count, as PK1.** PK1's whole frame as it stands, at 10,000 rows (`u0` to `u9999`), the asks drawn by PK1's draw over those rows. A second ask of one row in one step is refused by its guard on both sides alike, about 1.3 % of the asks.
- **PK3: at most 2.437 times.** PK1's whole frame at a million rows and one writer, each row of two fields, `{ name: 'user', n }`, and each ask a field write of `n` to a whole number, guarded by the row's version. Best's ask has a path of two text steps, so its judge encodes a field write and its `apply_ops` writes the field.
- **PK4: at most 4.278 times.** A follower's apply from bytes: a kernel group that never leads, fed each step `Input::Apply` of the batch a leading group sealed from that step's asks, then `Input::Take`. Best's follower runs `begin_batch`, `Store::spans` and `apply_spans` over its own leader's batches of the same step, `end_batch` and `take`, its notices on, lean. PK1's whole-row sets, one writer, a million rows. Each side's leader judges and seals the step outside the clock. The check wants both followers' rows the same, and every record their leaders took applied.
- **PK5: at most 32.2 ns a record.** `wire::crc` alone over PK1's sealed batches at one writer, timed outside the step's clock.
- **PK6: at most 1.268 times.** The kernel against itself, one writer, a million rows, with the commit 4 batches late: four steps each judged, sealed and appended, then one `Committed` for all four, the four batches applied from their tail rows at once, then one take. The reading is the apply's time a record over its time in PK1's step. The late side refuses a second ask of a row within its four steps, so the two sides' rows part a little, and the check compares no rows. It wants every ask answered, a notice for each ask taken, at least 99.9 % of the asks taken, and fewer taken on the late side, which shows that the lag is there.
- **PK8: at most 48 ns a record more.** Find and set on known keys, the kernel's places in words less the same store with places in bytes, from the same run. A step's 256 keys are hashed, then their index entries touched, then both cache lines of their places, each pass over all 256 before the next. Then each key is found, compared with its place's key, and its whole value and version are set. Two forms with no bar run beside them: best's, and `cold`, words with no warming.
- **`equals`: at most 5 times the strict read of the same value, on every line** (V5-70). Flat objects of 17, 64, 300 and 10,000 keys, rows nested 2, 8, 30 and 60 deep with four keys a level, and one 8 deep with 64, the second value with every object's keys in reverse order. Each is read with an equal and an unequal pair, whose difference is reached last, and with no room and a kept `Keys`: 36 lines. The compare and the read run in turn, `max(20, 2,000,000 / k)` calls a block for a value of `k` keys, and the reading is the median of 15 rounds' ratios.

**Not alike, and not adjusted for:**

- Best writes a checksum of 0 and its follower checks none. PK1's bar was derived so.
- Best's own step also takes locks, reads the clock and applies in chunks of 8. The bench leaves these out, which leans against the kernel.
- Best's `apply_ops` warms its places a second time. The kernel's apply does not warm.
- As built, best pays four calls an ask into its crate that its own step does not, which leans toward the kernel. So PK1 and PK2 are read both ways.
- Only the kernel reads each ask strictly and has streams, kept answers, a tail, a commit and refusals given as records. The bar covers them.
- The kernel's asks get their stream, number and floor from the caller, not from bytes, and the floor is the number less 8.

## How a verdict is read

- A reading at its bar is `ok`. The run ends `FAIL kernel-vs-best` while any line is over, so it is read line by line. Every line but PK1's to PK6's must read `ok`.
- PK1 and PK2 hold only at every writer count, both as built and with link-time optimisation. The other pins are read as built.
- A bar is judged on the owner's laptop, on and idle (V5-47): six runs, the two ways in turn, the middle of three each way. A cloud box's reading is provisional. There a line of PK3 to PK6 over its bar is written down with its numbers, never a reason to loosen the bar or to run again until it passes (V5-48).
- While PK1 or PK2 is over, the middle of three new runs above the highest kept one is a rise, and is looked into. PK1's highest in `results/` is 2.361, 2.901 and 3.763 as built, and 2.325, 3.108 and 3.971 with link-time optimisation. PK2's is in the kernel page's 5.6.

## Current readings

The laptop is an i7-10750H under WSL2, read on 2026-12-20, the middle of three, as built / with link-time optimisation ([its page](../laptop/results/2026-12-20/README.md)). The cloud box is one run as built on 2026-12-23, provisional. Three numbers are 1, 8 and 64 writers.

| Pin | Laptop, judged | Cloud box | Verdict |
|---|---|---|---|
| PK1 | 2.492, 2.827, 3.319 / 2.543, 2.905, 3.456 | 2.59, 3.13, 4.02 | over at each count, both ways; accepted for slice 1a (V5-47), owed by the first release (V5-63) |
| PK2 | 2.943, 3.225, 3.571 / 3.196, 3.429, 4.027 | 3.11, 3.83, 4.66 | over at each count, both ways; accepted for slice 1a (V5-48), owed by the first release (V5-63) |
| PK3 | 2.801 / 2.870 | 2.91 | over; owed by the first release (V5-63) |
| PK4 | 4.023 / 4.093 | 4.36 | met; the cloud's is a provisional finding (V5-48) |
| PK5 | 25.6 / 25.5 ns | 38.3 ns | met; the cloud's is a provisional finding (V5-48) |
| PK6 | 1.390 / 1.436 | 1.40 | over; owed by the first release (V5-63) |
| PK8 | 19.8 / 16.9 ns | 23.4 ns (2026-12-18) | met |
| `equals` | not read on all these cases | 1.20 to 2.21 | met on the cloud box, not judged yet (V5-70) |

## What moves a reading when no work changed

- **How the build is cut into units.** A new module in `wire` alone moved the kernel's step by 68 instructions a record as built, 1.4 %: `fold`, `Window::save` and `Window::notice` became calls in the apply. So counts are read as built, with link-time optimisation, and with one unit (`CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1`), which compares the code itself.
- **Where the code sits.** It moved a count by up to 18 instructions a record. Build both sides in one folder in turn, and run them from one path with arguments of one length.
- **Best moves too.** Its step read 16 ns slower beside a cut that did not touch it. So read the nanoseconds beside the ratio.
- **The machine.** The same code read up to 8 % higher on another cloud box. Compare only runs made in turn on one box.
- **PK6** divides two of the kernel's own times, so a cut that speeds the apply at once more than the late one raises it.

## Tried and not kept

- Best's whole `Kernel::step` as the other side: its feeder makes asks inside the step, half of them field writes.
- `cold` on the store of `words`: it warms that store's places just before `words` runs.
- Warming only the first cache line of each place: best warms both.
- The byte form without its `#[inline]` marks: it pays calls the kernel's does not, and PK8 reads about 10 ns too low.
- Chunks of 256 or 4,096 places, and 16 or 256 index tables: the store frame does not tell them apart.

## What checks the bench

- `calls.mjs` reads the built machine code. PK8's two place forms must make the same calls in their timed rounds, but for `KeyWords::pack`, which only words need; a call it cannot trace fails. `run.sh` stops before the bench when it fails.
- `plants.mjs` plants mistakes in a copy, one at a time: the forms called unlike, the wrong store, a guard or a take left out, a part outside its clock or counted twice, and PK3's, PK4's and PK6's own. Each must be stopped by its own check. Run it after a change to `calls.mjs`, `run.sh`, a place form, a frame or its check, or the toolchain.
- The walls are in `Cargo.toml`, and the compiler holds them: no `unsafe` in the bench or in `bytes/`, the workspace's strict lints, and no dependency but `kernel`, `wire`, `best` and `place-bytes`. There is no `cargo test` here.
