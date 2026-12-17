# The laptop's speed sheet

The scripts the owner runs on their laptop for slice 1b's timed checks ([spec/SHELL.md](../../spec/SHELL.md) 5.5). Timed bars are judged on the laptop, when it is on and idle (V5-47); a number from the cloud box is only provisional (V5-41).

The sheet has two parts:

- **Part 1**, built now, needs nothing from slice 1b's code. It measures the laptop's **floors** (how fast its disk flushes and how fast a loopback round trip is, which give **C**, the floor PERF-08's bar is written against), runs the **P4** probe again on the laptop, and records the **rivals**: Redis, NATS, Kafka and etcd, each measured with its own experiment's scripts from the `design` branch. Nothing in part 1 is judged by the script; P4's verdict is read as its probe sheet wrote it.
- **Part 2**, fero's own pins, comes with the rest of step H11, once there is a real server to time.

## Before you start

- Windows with WSL2 and **Ubuntu 24.04** in it. If it is not there, in PowerShell: `wsl --install -d Ubuntu-24.04`.
- About 10 GB free inside WSL2, and 16 GB of memory in the laptop (Kafka's three nodes take 3 GB).
- The laptop **plugged in**, set **not to sleep** while plugged in (Settings, System, Power), and every other program closed. The script waits until the laptop is idle before each timed run. If the laptop stays busy for ten minutes, it stops and says why; start it again with the same line.

## Running it

In the Ubuntu window (WSL2):

```sh
git clone -b v5 https://github.com/pemrouz/fero ~/fero     # on WSL2's own disk, never under /mnt/c
sh ~/fero/perf/laptop/run.sh setup                          # once: 20 to 40 minutes
sh ~/fero/perf/laptop/run.sh part1                          # about 6 hours; leave it running
```

`setup` asks for your Ubuntu password once, to install Ubuntu's own packages (fio, Redis 7.0.15, Java 21, Go, Python, a C compiler). Everything else goes into `~/fero-laptop`: Node.js, Rust, the rivals' programs and every result. Deleting that folder takes it all away again.

If `part1` stops, run the same line again: it goes on from the step that stopped. `sh ~/fero/perf/laptop/run.sh status` lists the steps done. To run a step again from the start, remove its mark first, for example `rm ~/fero-laptop/sheet/done/floors`.

## Sending the sheet back

At its end `part1` writes `~/fero-laptop/sheet/sheet.md` and packs the whole results folder as `~/fero-laptop/sheet-<date>.tar.gz`. To put a copy on the Windows side as well, pack it again with a folder named:

```sh
SHEET_TO=/mnt/c/Users/<your Windows name>/Desktop sh ~/fero/perf/laptop/run.sh sheet
```

## What it does, step by step

| Step | What | About |
|---|---|---|
| `env` | Records where it ran: the CPU, Windows's and WSL2's builds, Windows's power plan, memory, Node.js, Rust, Go, Java, fio, the fero commit | seconds |
| `floors` | Three rounds of: `fio` with one writer, then three writers, each 60 s of 4 KiB writes with a flush after each; then a loopback round trip of 1 KiB for 10 s (E-01's Rust code). C = the three-writer flush p99 plus the round trip's p99, each the median of three | about 30 minutes: each run first waits for a quiet minute, and a flush-heavy run leaves WSL2's load high for a while |
| `p4` | P4 again: `probes/p4-perf/best/run.sh`'s build, check, lines, reads, memory and judge, unchanged | about 2.5 hours |
| `redis` | E-09a2: Redis 7.0.15 with memtier 2.5.2, three setups (as shipped, a flush on every write, and that with two replicas) | about 70 minutes |
| `nats` | E-09b: NATS 2.10.22, core and JetStream with three replicas, flush always and the default | about 20 minutes |
| `kafka` | E-09c: Kafka 4.4.0, three nodes, the default and a flush on every record | about 45 minutes |
| `etcd` | E-09e: etcd 3.5.17, three members: put, range, transactions and locks | about 40 minutes |
| `sheet` | Gathers it all into `sheet.md` | seconds |

The times are guesses. Each rival runs alone: the script stops if another server is already running.

## How it checks that the laptop is idle

- **The full check**, before each floors run, each rival's block of runs and each of P4's timed steps: twelve samples five seconds apart, in each of which WSL2's 1-minute load is under 0.5 and Windows's own processor time is under 10 % (read with `typeperf.exe`), with the laptop on mains power before and after that minute. A busy sample starts the minute again. After ten minutes without a quiet minute, the step stops. If Windows holds back `typeperf.exe`'s samples and lets them out in a burst, the check cannot be read, and it stops at once and says so.
- **The quick check**, before each of P4's many short runs: Windows's last two samples under 10 %, beside the probe's own check that WSL2 is quiet.
- While each step runs, Windows's processor time is logged every five seconds, and the sheet shows each step's mean and largest value.

On a Windows whose counters are not named in English, `typeperf.exe` cannot find the counter; set `WIN_COUNTER` to its local name of `\Processor(_Total)\% Processor Time`.

## Files

- `run.sh`: the one entry; `idle.py` and `idle.sh`: the idle check and the logger; `sheet.py`: the sheet.
- `floors/`: `floors.py` reads fio and the round trip as E-01 did and works out C; `rtt/` is E-01's Rust round trip, copied.
- `rivals/<name>/`: each experiment's `run.sh`, bench script and count file, copied from the `design` branch (`docs/v5-space/experiments/`) with three changes and no other: the study box's timing lock became the idle check, its build lock nothing, and results go to the sheet's folder. `rivals/tools-fetch.sh` is the design branch's download script, with a second address for Kafka. Each `design.diff` holds the whole difference.
- `check.sh`: checks that each copy is its source with only those changes, that each `design.diff` is current, and the self tests; it ends `ok laptop-check`. Run it after any change here.

For a builder: `CLOUD=1 SP=<folder> sh perf/laptop/run.sh setup`, then any step, is a dry run on a Linux box that is not the laptop. Its sheet says so at the top and under every heading, and its numbers are never the laptop's.
