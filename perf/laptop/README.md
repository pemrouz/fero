# The laptop's speed sheet

The scripts the owner runs on their laptop for slice 1b's timed checks ([spec/SHELL.md](../../spec/SHELL.md) 5.5). Timed bars are judged on the laptop, when it is on and idle (V5-47); a number from the cloud box is only provisional (V5-41).

The sheet has two parts:

- **Part 1** measures the laptop's **floors** (how fast its disk flushes and how fast a loopback round trip is, which give **C**, the floor PERF-08's bar is written against), and records the **rivals**: Redis, NATS, Kafka and etcd, each measured with its own experiment's scripts from the `design` branch. Nothing in part 1 is judged.
- **Part 2**, fero's own pins. Three need no server: **TEST-01** (how fast the test world runs a seed), **E-62** (how fast the client reads and makes a version's text) and **PK1 to PK6** (the core's step against best, the fastest form the probes found). Four more time the real server, three of them on one machine with `perf/pins/run.sh`: **PERF-08** (how long one write takes inside the server it lands on), **the commit latency under load**, and **PERF-09** with its per-writer half (how many writes a second the server commits). PERF-08 and PERF-09 are judged against their bars and the other two are recorded; a run whose recorder lost part of its tape passes nothing. **RT1** runs PERF-08 four times, with the server's recorder on, off, on and off, and records what the recorder costs. **PERF-11** times a follower serving 64 subscribers. Four rows time the real server through its add-on, as an app runs it: **P4's batch line** (judged), **the core's step at p99**, **the line, counted** and **reads**. **TLS both ways** runs PERF-08 and PERF-11 plain and then with every link under TLS, and records the two side by side. Part 2 runs only after part 1 has ended, since part 1 comes first.

## Before you start

- Windows with WSL2 and **Ubuntu 24.04** in it. If it is not there, in PowerShell: `wsl --install -d Ubuntu-24.04`.
- About 10 GB free inside WSL2, and 16 GB of memory in the laptop (Kafka's three nodes take 3 GB).
- The laptop **plugged in**, set **not to sleep** while plugged in (Settings, System, Power), and every other program closed. The script waits until the laptop is idle before each timed run. If the laptop stays busy for ten minutes, it stops and says why; start it again with the same line.

## Running it

In the Ubuntu window (WSL2):

```sh
git clone -b v5 https://github.com/pemrouz/fero ~/fero     # on WSL2's own disk, never under /mnt/c
sh ~/fero/perf/laptop/run.sh setup                          # once: 20 to 40 minutes
sh ~/fero/perf/laptop/run.sh part1                          # about 3.5 hours; leave it running
```

`setup` asks for your Ubuntu password once, to install Ubuntu's own packages (fio, Redis 7.0.15, Java 21, Go, Python, a C compiler). Everything else goes into `~/fero-laptop`: Node.js, Rust, the rivals' programs and every result. Deleting that folder takes it all away again.

Once `part1` has ended, part 2 (about three and a half hours; leave it running too):

```sh
sh ~/fero/perf/laptop/run.sh part2
```

If `part1` or `part2` stops, run the same line again: it goes on from the step that stopped. `sh ~/fero/perf/laptop/run.sh status` lists the steps done. To run a step again from the start, remove its mark first, for example `rm ~/fero-laptop/sheet/done/floors`.

If a step stops with "the clock is off", WSL2's clock is running fast or being stepped, and nothing that step timed can be read. The script reads its steady and wall clocks against the raw counter no time service adjusts, over each quiet-minute check, between two runs of a series and over each step. A step stops when either clock is more than 0.1 % (or 0.1 s) off. On the first sitting the clock ran up to 10 % fast, because Ubuntu's own time service pulled one way while WSL pulled the other. Turning it off put that right (`sudo systemctl disable --now systemd-timesyncd` inside the distribution; `enable --now` undoes it), and the second sitting ran with the clock 0.0 s off. See `systemctl is-active systemd-timesyncd`, and `env.txt`'s `clock:` line. Windows's own time service also steps the clock back a few seconds about every nine hours; the check stops a step that spans one, and starting the part again runs that step again.

## Sending the sheet back

At its end each part writes `~/fero-laptop/sheet/sheet.md` and packs the whole results folder as `~/fero-laptop/sheet-<date>.tar.gz`. To put a copy on the Windows side as well, pack it again with a folder named:

```sh
SHEET_TO=/mnt/c/Users/<your Windows name>/Desktop sh ~/fero/perf/laptop/run.sh sheet
```

## What it does, step by step

| Step | What | About |
|---|---|---|
| `env` | Records where it ran: the CPU, Windows's and WSL2's builds, Windows's power plan, memory, Node.js, Rust, Go, Java, fio, the fero commit | seconds |
| `floors` | Three rounds of: `fio` with one writer, then three writers, each 60 s of 4 KiB writes with a flush after each; then a loopback round trip of 1 KiB for 10 s (E-01's Rust code). C = the three-writer flush p99 plus the round trip's p99, each the median of three | about 30 minutes: each run first waits for a quiet minute, and a flush-heavy run leaves WSL2's load high for a while |
| `redis` | E-09a2: Redis 7.0.15 with memtier 2.5.2, three setups (as shipped, a flush on every write, and that with two replicas) | about 70 minutes |
| `nats` | E-09b: NATS 2.10.22, core and JetStream with three replicas, flush always and the default | about 20 minutes |
| `kafka` | E-09c: Kafka 4.4.0, three nodes, the default and a flush on every record | about 45 minutes |
| `etcd` | E-09e: etcd 3.5.17, three members: put, range, transactions and locks | about 40 minutes |
| `sheet` | Gathers it all into `sheet.md` | seconds |
| `test01` | Part 2: TEST-01: the test world's `solo` and `base` configurations, 200 seeds a run, three runs each with the tapes' digests as shipped and three with them off, and three single-seed runs each for the first world | about 45 minutes |
| `e62` | Part 2: E-62: the client's version-text bench, once | about 5 minutes |
| `pk` | Part 2: PK1 to PK6: `perf/kernel-vs-best/run.sh` six times, as built and with link-time optimisation in turn, each way built first | about 40 minutes |
| `perf08` | Part 2: PERF-08: three servers, both leaders on server 1, one client writing one write a millisecond for 60 s; each write's time inside server 1. Three runs | about 10 minutes |
| `perf08-load` | Part 2: The same, with 64 clients at 50,000 writes a second in all. Three runs | about 10 minutes |
| `perf09` | Part 2: PERF-09: 64 clients, each with 256 writes in flight, for 15 s, after a million rows are written once. Three runs | about 10 minutes |
| `perf09-writer` | Part 2: PERF-09's per-writer half: one client with 4,096 writes in flight. Three runs | about 10 minutes |
| `rt1` | Part 2: RT1: PERF-08's run four times, the server's recorder on, off, on, off, and the difference it makes. One run | about 10 minutes |
| `perf11` | Part 2: PERF-11: 64 subscriber links to a follower server while one client writes 20,000 writes a second to the leader; the deliveries a second over the follower's processor time. Three runs | about 5 minutes |
| `p4-real` | Part 2: P4's batch line in the real server: three servers on the add-on (a test build of it), a million rows, then 60 s at 50,000 writes a second; the time the main thread takes for each batch, plain, with 10 % method calls, and with a running sum listening. Three runs each | about 30 minutes |
| `kernel-step` | Part 2: The core's step at p99 while the main thread reads every row, and while a watcher takes pictures of every row. Two runs | about 6 minutes |
| `line` | Part 2: The line between the core and the main thread, counted: wakes, takes and notices. Three runs | about 9 minutes |
| `reads` | Part 2: Reads in the server's process: a row by key, by number, and through `data`. One run | about 2 minutes |
| `tls` | Part 2: TLS both ways: PERF-08 and PERF-11 on the plain build, then on a test build with every link under TLS, with a test key that `openssl` makes for the run. Recorded, never judged. Three runs | about 20 minutes |
| `disk` | In neither part: run it alone once part 2 has ended (`sh ~/fero/perf/laptop/run.sh disk`). The floors' three-writer flush ten times back to back, then ten minutes' rest, then once more, to see whether the disk slows under steady flushing. Recorded beside C, never a bar | about 25 minutes |
| `dials` | In neither part: run it alone once part 2 has ended (`sh ~/fero/perf/laptop/run.sh dials`). Two of the server's tuning values, each tried in turn on the server pins: the link threads (2, 1, 4) on PERF-09 and PERF-11, and the most bytes of committed entries one Raft `Ready` hands out (64 KiB, 16 KiB, 1 MiB) on PERF-09, three rounds, each run after the idle check. A value replaces the code's only by the rule on the page (spec/SHELL.md 5.5, "The dials"); the sheet prints each run and the verdict | about an hour and a half |
| `cut` | In neither part: run it alone once part 2 has ended (`sh ~/fero/perf/laptop/run.sh cut`). The server from just before this round's first cut, then each of the round's steps (`STEPS` in `run.sh`), then the tip, each built first at its commit: P4's batch line, PERF-08, PERF-09 and PERF-11, three rounds of the builds in turn, each run after the idle check, each build judged against the one before it. Judged as the page says (spec/SHELL.md 5.5, "What is owed"); a second start goes on where it stopped | about an hour a build, and 20 minutes to build them |
| `designs` | In neither part: run it alone once part 2 has ended (`sh ~/fero/perf/laptop/run.sh designs`). The disk round (probes/disk/README.md): its base and design A, each built first at its commit, and design C as dials on each: PERF-09 with all five forms, then PERF-08, PERF-11 and P4's batch line with the base, C and A, three rounds in turn, each run after the idle check, each form judged against the base; then the stand-in's reading. It wants 55 GB free (40 of them for the stand-in) and a tree whose stand-in has its `on-top` form; a second start goes on where it stopped | about 4 hours, with 20 minutes to build |
| `meter` | In neither part: run it alone once part 2 has ended (`sh ~/fero/perf/laptop/run.sh meter`). Where the leading server's time goes under PERF-09: PERF-09 six times, plain and with the server's meter on in turn, then its one-writer half three times with the meter on, each thread's share of a core read beside it; then the addon's kernel step again, now that a picture is built across steps. Recorded, never judged (spec/SHELL.md 5.5, "PERF-09's look on the laptop") | about 40 minutes |

The times are guesses. "No lock, no wait" is read from the server runs' own counts, so `no-lock` runs nothing. Each rival runs alone: the script stops if another server is already running.

## How it checks that the laptop is idle

- **The check**, before each floors run, each rival's block of runs and each timed run of part 2, once a `sync` has put the last run's writes on the disk: twelve samples five seconds apart, in each of which WSL2's 1-minute load is under 0.5 and Windows's own processor time is under 10 % (read with `typeperf.exe`), with the laptop on mains power before and after that minute. A busy sample starts the minute again. After ten minutes without a quiet minute, the step stops. If Windows holds back `typeperf.exe`'s samples and lets them out in a burst, the check cannot be read, and it stops at once and says so.
- While each step runs, Windows's processor time is logged every five seconds, and the sheet shows each step's mean and largest value.

On a Windows whose counters are not named in English, `typeperf.exe` cannot find the counter; set `WIN_COUNTER` to its local name of `\Processor(_Total)\% Processor Time`.

## Files

- `run.sh`: the one entry; `idle.py` and `idle.sh`: the idle check and the logger; `sheet.py`: the sheet.
- `floors/`: `floors.py` reads fio and the round trip as E-01 did and works out C; `rtt/` is E-01's Rust round trip, copied.
- `rivals/<name>/`: each experiment's `run.sh`, bench script and count file, copied from the `design` branch (`docs/v5-space/experiments/`) with three changes and no other: the study box's timing lock became the idle check, its build lock nothing, and results go to the sheet's folder. `rivals/tools-fetch.sh` is the design branch's download script, with a second address for Kafka. Each `design.diff` holds the whole difference.
- `check.sh`: checks that each copy is its source with only those changes, that each `design.diff` is current, and the self tests; it ends `ok laptop-check`. Run it after any change here.

For a builder: `CLOUD=1 SP=<folder> sh perf/laptop/run.sh setup`, then any step, is a dry run on a Linux box that is not the laptop. Its sheet says so at the top and under every heading, and its numbers are never the laptop's.
