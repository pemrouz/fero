# Look at the test runs

The test world runs fero's servers and clients together in one process, under chaos: servers crash, links are cut, messages are lost or late. A **seed** is one such run. The seed number picks every draw of the chaos, so a seed always runs the same way. After the chaos comes a heal, then every check. A seed is **green** when every check held, and **red** when one failed.

Each run prints one line a seed, like this:

```
base 1 66860 2fb2e2e2cc2b7276 heal 1969 crashes 7 cuts 7 lost 45 gains 31
```

That is the configuration (`base`), the seed (1), the world's events, the hash of the seed's whole trace, and what the chaos drew: calm ticks the heal took, server crashes, link cuts, link messages dropped, and leader changes. [sweep/](sweep) keeps such lines for seeds 1 to 1,000 of each of 13 configurations.

Each server of the world runs its kernel in one of two ways, and `--threads` picks which. `--threads group`, the default, gives each group of a resource a kernel thread of its own, and one more, the front, holds no group (slice 1b's step HT3, [spec/SHELL.md](../spec/SHELL.md) 2.15). `--threads one` gives a server one kernel thread for every group, as before. A seed is another run under each, so its line is another line. `sweep/` holds the first way's lines, and `sweep/one/` the second's.

## Step 1: the dashboard

```
node world/dash.ts world/sweep --html target/world/dash.html
```

Then open `target/world/dash.html` in a browser (`target/` is never committed). It needs only Node 22.18 or later, and the page needs nothing but itself: no network.

For each configuration it shows the seeds run, green and red; what the configuration does; its chaos in words; the lowest, middle and highest of each count; and each red seed with two commands: one keeps its trace, the other replays every input its servers took. The box near the top takes a configuration and a seed number and shows that seed: its line, each count in words, its chaos, and its two commands. Without `--html` the same comes as text.

## Step 2: one seed, up close

To see what the servers and clients did in one seed, keep its trace, then open it in the viewer. From the repo's root:

```
node world/run.ts --threads one --config base --seeds 1..1 --keep target/world/keep
node world/view.ts target/world/keep/base-1
```

The viewer and the debugger of step 3 read a trace of one kernel thread a server, so the command names `--threads one`; they refuse the other kind by name until slice 1b's step HT6 teaches them its tapes.

The first runs the seed again and writes its trace to `target/world/keep/base-1`: each server's tapes (every input its kernel took, in order), its journal, and the clients' history. It prints the seed's line, which is the same as in `world/sweep/one/base.txt`. It needs:

- the Rust toolchain, to build the world as a WASM module the first time (the version in `rust-toolchain.toml`, with its `wasm32-unknown-unknown` target);
- Go, for the Porcupine check at each seed's end (built once into `target/porcupine/`);
- `data` linked: a clean checkout of `data` next to this repo (or named by `DATA_DIR`) at the commit `tools/data.mjs` pins, then `node tools/data.mjs`, which ends `ok data`.

The second follows one write through the trace, hop by hop: the client's call, its ask arriving at a server, the batch that sealed it, the leader's disk, each copy committing and folding it, the answer, then the other client's update and the deriver's write where there are any. Each line gives the world time, the time since the call, who did it, what happened, and the write's place (`slot:sequence`). With no `--write` it follows the first write that was told `done`; `--write <client>:<n>` picks another, and `--html <file>` writes the same as a page.

For `base` seed 1 it prints:

```
view target/world/keep/base-1: config base seed 1
the write: client 3's write 2, write totals/p5 = 738, attempt 5bdd9937dd60b2ba slot 1006 number 1
    15 ms    +0 ms  client 3          the call (its invoke line)  -
    15 ms    +0 ms  server 0 life 1   the ask arrives on link 2 (a client's): ask 5, copy 0, input 105  -
    15 ms    +0 ms  server 0 life 1   judged and sealed in a batch of group 0, committed at index 2  1006:1
    15 ms    +0 ms  server 0 life 1   on the leader's disk: appended at index 2  1006:1
    22 ms    +7 ms  server 0 life 1   committed: a commit fact at index 2  1006:1
    22 ms    +7 ms  server 0 life 1   folded: applied at index 2 (and 2 more times in later lives)  1006:1
    23 ms    +8 ms  server 2 life 1   committed: a commit fact at index 2  1006:1
    23 ms    +8 ms  server 2 life 1   folded: applied at index 2 (and 2 more times in later lives)  1006:1
    24 ms    +9 ms  server 1 life 1   committed: a commit fact at index 3  1006:1
    24 ms    +9 ms  server 1 life 1   folded: applied at index 2 (and 3 more times in later lives)  1006:1
    22 ms    +7 ms  server 0 life 1   the answer: an ANSWER on link 2 to ask 5, code 0  1006:1
    24 ms    +9 ms  client 3          told ok (its history line)  1006:1
     - ms     - ms  -                 the second client: no client but the writer has a SUB of the resource on the slot  -
     - ms     - ms  -                 no deriver: base runs none  -
```

So client 3 wrote 738 to row `p5` of `totals`. Server 0 led that row's group: it took the ask, sealed it and wrote it to its disk at once. The three copies committed and applied it 7 to 9 ms later, and client 3 was told `ok` at 24 ms, at place `1006:1`. Each server applied it again in its later lives, after its crashes. No other client follows that row, and `base` runs no deriver, so the last two hops are empty.

A red seed on the dashboard comes with its own two commands filled in: the first keeps its trace the same way, and `node world/replay.ts` on that trace gives each server's kernel its inputs again and names the first that differs. A run that is red writes its trace by itself, too.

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

It also reads a real run. `--dirs` takes the server dirs a run left (the first example's, say) and makes their trace first, which needs the Rust toolchain:

```
node world/debug.ts --dirs examples/01/data/1 examples/01/data/2 examples/01/data/3 list lost
```

A server killed hard loses the last part of its tape. The debugger marks a write whose hops were in that part as lost with that server's tape, and names it, instead of stopping there.
