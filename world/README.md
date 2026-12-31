# Look at the test runs

The test world runs fero's servers and clients together in one process, under chaos: servers crash, links are cut, messages are lost or late. A **seed** is one such run. The seed number picks every draw of the chaos, so a seed always runs the same way. After the chaos comes a heal, then every check. A seed is **green** when every check held, and **red** when one failed.

Each run prints one line a seed, like this:

```
base 1 160756 5ebd0cc06a272b9f heal 1896 crashes 10 cuts 9 lost 799 gains 27
```

That is the configuration (`base`), the seed (1), the world's events, the hash of the seed's whole trace, and what the chaos drew: calm ticks the heal took, server crashes, link cuts, link messages dropped, and leader changes. [sweep/](sweep) keeps such lines for seeds 1 to 1,000 of each of 13 configurations. Four more, `grow`, `heal`, `wipe` and `dirhost`, run on machines that start late, die for good or come back with a wiped dir ([spec/HEAL.md](../spec/HEAL.md) 5.1); `heal`, `wipe` and `dirhost` stay out of a bare run and the sweep while today's Node turns them red. And five are green and stay out of the sweep until their 1,000 seeds are kept (the same section, and [spec/SURFACE.md](../spec/SURFACE.md) 5.1): `grow` grows each group from one voter as its machines come, `short` runs on disks that run short and free again, `quiet` on groups that go quiet, `directory` with the soft directory, which each server tells what it holds and in which each client finds the servers, and `pace` on client links that hold back what their clients have not read, with clients that stop reading once and a storm that cuts every client's links at one tick (with the Rust driver, its reader also grants a window of 0 to 64 KiB). `shared-root` puts the three servers on one computer and one root, where one server holds each table and the others wait for it ([spec/DISK.md](../spec/DISK.md) 5.1); it is green. `root-gone`, where the root's `data/` or a table's folder is deleted too, is the Rust driver's alone, and red at its end for the tables deleted, which nobody may found again. `log` stays out too, until its seeds are kept: its clients open `changes()` readers of `orders`' log from each start, to each end, at the root, at a row and below it, the world cuts that log once, and `log-exact` holds each reader's entries to the log's ([spec/LOG.md](../spec/LOG.md), "The world").

Each server of the world runs its kernel in one of two ways, and `--threads` picks which. `--threads group`, the default, gives each group of a resource a kernel thread of its own, and one more, the front, holds no group (slice 1b's step HT3, [spec/SHELL.md](../spec/SHELL.md) 2.15). `--threads one` gives a server one kernel thread for every group, as before. A seed is another run under each, so its line is another line. `sweep/` holds the first way's lines, and `sweep/one/` the second's.

## Step 1: the dashboard

```
node world/dash.ts world/sweep --html target/world/dash.html
```

Then open `target/world/dash.html` in a browser (`target/` is never committed). It needs only Node 22.18 or later, and the page needs nothing but itself: no network.

For each configuration it shows the seeds run, green and red; what the configuration does; its chaos in words; the lowest, middle and highest of each count; and each red seed with two commands: one keeps its trace, the other opens it in the viewer. The box near the top takes a configuration and a seed number and shows that seed: its line, each count in words, its chaos, and its two commands. Without `--html` the same comes as text.

## Step 2: one seed, up close

To see what the servers and clients did in one seed, keep its trace, then open it in the viewer. From the repo's root:

```
node world/run.ts --config base --seeds 1..1 --keep target/world/keep
node world/view.ts target/world/keep/base-1
```

The first runs the seed again and writes its trace to `target/world/keep/base-1`: each server's tapes (every input its kernel took, in order), its journal, and the clients' history. It prints the seed's line, which is the same as in `world/sweep/base.txt`. It needs:

- the Rust toolchain, to build the world as a WASM module the first time (the version in `rust-toolchain.toml`, with its `wasm32-unknown-unknown` target);
- Go, for the Porcupine check at each seed's end (built once into `target/porcupine/`);
- `data` linked: a clean checkout of `data` next to this repo (or named by `DATA_DIR`) at the commit `tools/data.mjs` pins, then `node tools/data.mjs`, which ends `ok data`.

The second follows one write through the trace, hop by hop: the client's call, its ask arriving at a server, the batch that sealed it, the leader's disk, each copy committing and folding it, the answer, then the other client's update and the deriver's write where there are any. Each line gives the world time, the time since the call, who did it (a server's lines name its life and its kernel thread), what happened, and the write's place (`slot:sequence`). With no `--write` it follows the first write that was told `done`; `--write <client>:<n>` picks another, and `--html <file>` writes the same as a page.

For `base` seed 1 it prints:

```
view target/world/keep/base-1: config base seed 1
the write: client 4's write 2, write orders/p0 = 14, attempt 1c2791e946dddb22 slot 3181 number 1
    19 ms    +0 ms  client 4                  the call (its invoke line)  -
    21 ms    +2 ms  server 0 life 1 thread 2  the ask arrives on link 3 (a client's): ask 3, copy 0, input 66  -
    23 ms    +4 ms  server 2 life 1 thread 2  the ask forwarded on link 1 (a member's): ask 2199023255553, copy 0, input 80  -
    23 ms    +4 ms  server 2 life 1 thread 2  judged and sealed in a batch of group 1, committed at index 2  3181:1
    23 ms    +4 ms  server 2 life 1 thread 2  on the leader's disk: appended at index 2  3181:1
    30 ms   +11 ms  server 2 life 1 thread 2  committed: a commit fact at index 2  3181:1
    30 ms   +11 ms  server 2 life 1 thread 2  folded: applied at index 2 (and 1 more times in later lives)  3181:1
    32 ms   +13 ms  server 0 life 1 thread 2  committed: a commit fact at index 2  3181:1
    32 ms   +13 ms  server 0 life 1 thread 2  folded: applied at index 2 (and 5 more times in later lives)  3181:1
    33 ms   +14 ms  server 1 life 1 thread 2  committed: a commit fact at index 2  3181:1
    33 ms   +14 ms  server 1 life 1 thread 2  folded: applied at index 2 (and 4 more times in later lives)  3181:1
    30 ms   +11 ms  server 2 life 1 thread 2  the leader answers the forward on link 1: code 0  3181:1
    32 ms   +13 ms  server 0 life 1 thread 2  the answer: an ANSWER on link 3 to ask 3, code 0  3181:1
    36 ms   +17 ms  client 4                  told ok (its history line)  3181:1
    32 ms   +13 ms  server 0 life 1 thread 2  a DELTA to client 3 on link 2, sub 1  3181:1
    35 ms   +16 ms  client 3                  its callback (a commit line)  3181:1
     - ms     - ms  -                         no deriver: base runs none  -
```

So client 4 wrote 14 to row `p0` of `orders`. Each server runs seven kernel threads here, one for each of the two groups of its three resources and the front, and `thread 2` holds that row's group. Client 4's link was to server 0, which does not lead the group, so it sent the ask on to the leader, server 2. Server 2 sealed the write at 23 ms and wrote it to its disk. The three copies committed and applied it 11 to 14 ms after the call. The leader's answer went back to server 0, and client 4 was told `ok` at 36 ms, at place `3181:1`. Each server applied it again in its later lives, after its crashes. Client 3 also follows that row, so its update shows at the end. `base` runs no deriver, so the last hop is empty.

The hops are listed by cause, not by clock. On a trace made with `--threads one` the lines name no thread, since every group is on the one there.

A red seed on the dashboard comes with its own two commands filled in: the first keeps its trace the same way, and the second opens it in the viewer. `node world/replay.ts` on that trace gives each server's kernel its inputs again and names the first that differs. A run that is red writes its trace by itself, too.

## Step 3: the debugger

The debugger reads the same kept trace, but lists every write by its place in the log, so you can find one without knowing its client ([spec/DEBUGGER.md](../spec/DEBUGGER.md)). From the repo's root:

```
node world/debug.ts target/world/keep/base-1 list
node world/debug.ts target/world/keep/base-1 list p5
node world/debug.ts target/world/keep/base-1 show '#1'
node world/debug.ts target/world/keep/base-1 step
node world/debug.ts target/world/keep/base-1 replay
```

`list` prints a line a write: its number, its group and index in the log, its place (`slot:sequence`), its version, its key, who asked and how it ended. Words after `list` keep only the lines they match: part of a key, a version, a place, or an outcome (`list lost`). `list --html <file>` writes every write and its hops as one page with a search box. `show` takes a line's `#<n>` (or a place) and prints that write's hops, in order of cause rather than by clock. `step` walks the log a line at a time from your input: `n` and `p` for the next and last, `/<word>` to search, `q` to stop. `replay` runs every server life's tape again and says each is `same`. On a `methods` seed, `calls` replays each method call alone.

It also reads a real run. `--dirs` takes the server dirs a run left (an example's, say) and makes their trace first, which needs the Rust toolchain:

```
node world/debug.ts --dirs examples/20-kill-a-server/data/* list lost
```

A server killed hard loses the last part of its tape. The debugger marks a write whose hops were in that part as lost with that server's tape, and names it, instead of stopping there.
