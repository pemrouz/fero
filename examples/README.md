# Examples

A series to follow from the first write to small real apps. Each example is one folder and teaches
one thing. Its README says what to run in which terminal, and what to look at.

You need Linux on x64, Node.js 22.18 or later, Rust, and two commands at the repo's top, once:

```sh
node tools/data.mjs --get          # gets `data`, the library that holds a client's rows, beside this repo
cargo build --release -p node      # builds fero's core
```

Example 16 needs one more: `sh crates/wasm/solo.sh`.

And in each terminal, from the repo's top, a short name for [the command line](../cli/DESIGN.md):

```sh
alias fero="node $PWD/cli/index.ts"
```

Then start with [01](01-first-write/README.md). Run each command from the example's folder.

An example's servers keep its rows in `.fero/` in its folder (22's are in `data/`). While a server
runs it holds about 200 MB of the disk ready there, and gives back what it did not write once it
stops. To start from nothing, stop them and delete `.fero/`.

## One server

| | Example | The one lesson |
|---|---|---|
| 01 | [first-write](01-first-write/README.md) | a server keeps rows on disk; a client writes one and reads it back |
| 02 | [live](02-live/README.md) | every client sees every change, as it happens |
| 03 | [rows](03-rows/README.md) | write a whole row, some fields or one, at any depth |
| 04 | [guards](04-guards/README.md) | a write lands only if the row is as its writer thinks |
| 05 | [counters](05-counters/README.md) | many clients count at once and no count is lost |
| 06 | [batch](06-batch/README.md) | several changes happen together, or none does |
| 07 | [methods](07-methods/README.md) | your code on the server, called by a client, and alone on its row |
| 08 | [expiry](08-expiry/README.md) | a row with an end goes by itself |
| 09 | [presence](09-presence/README.md) | a row goes when the process that wrote it does |
| 10 | [totals](10-totals/README.md) | the server keeps totals, each sale counted once |
| 11 | [streams](11-streams/README.md) | events pass through and are counted, not kept |
| 12 | [changes](12-changes/README.md) | a client reads every change since it last looked |
| 13 | [wait](13-wait/README.md) | a client waits until a row is as it wants it |
| 14 | [rules](14-rules/README.md) | the server says what a row may be, and every write is held to it |
| 15 | [page](15-page/README.md) | a web page reads and writes live, with the same calls |
| 16 | [test-world](16-test-world/README.md) | your tests run your servers and clients with no process to start, and move the time |
| 17 | [rooms](17-rooms/README.md) | rows that belong together are read, watched and emptied together |
| 18 | [past](18-past/README.md) | a row is read as it was: a wrong write put right, and the day's changes |
| 19 | [cluster](19-cluster/README.md) | which servers an app has, a link it forgot, and how a write ended that timed out |

## Several servers

| | Example | The one lesson |
|---|---|---|
| 20 | [kill-a-server](20-kill-a-server/README.md) | with three servers any one can die: clients carry on, and nothing is lost |
| 22 | [by-hand](22-by-hand/README.md) | what `fero run` does for you: addresses, places and folders |

## Small apps

| | Example | The one lesson |
|---|---|---|
| 40 | [chat](40-chat/README.md) | each kind of fact gets the life it needs: messages stay, "here" goes with a process, "typing" ends by itself |
| 41 | [board](41-board/README.md) | several people edit one card at once, and everyone keeps their edits |
| 42 | [wallets](42-wallets/README.md) | money moves whole or not at all, and a send tried again happens once |
| 43 | [seats](43-seats/README.md) | seats are held for a while and paid together, and none is sold twice |
| 44 | [jobs](44-jobs/README.md) | workers share a list of jobs, and each is done once, whoever dies |
| 45 | [meter](45-meter/README.md) | thousands of small readings a second become sums, each counted once |
| 46 | [auction](46-auction/README.md) | a row's end closes a lot, and the winner is decided once |

## Every call

[The tour](tour/README.md) has each call of the API on one page, and holds each line to what it gives.

## Not here yet

Each waits for a part of fero that is still being built.

| Example | Waits for |
|---|---|
| sorted, filtered and summed views in a client | operators on a client's rows (2.5) |
| locks, queues, and a retry that cannot land twice | the libraries |
| 21, a server lost for good, and the group heals | healing ([HEAL](../spec/HEAL.md) 2.18) |
| a run step by step | the debugger (2.14) |

## The checks

Every example has a `check.ts` that does what its README says, by itself, and ends with `ok`.

```sh
node 02-live/check.ts      # one
node all.ts                # every one, in about a minute
```

A check starts servers of its own beside yours, with rows of their own. Only 22 has fixed addresses, so
stop your servers of that one first.

In your own project, import from `fero` where these files import `../../server/index.ts`, and type
`npx fero` for `fero`. `npx fero init` writes a first project for you.
