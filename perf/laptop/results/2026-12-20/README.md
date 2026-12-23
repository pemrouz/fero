# The laptop's sheet, second sitting (2026-12-20)

`sheet.md` is the sheet `sh perf/laptop/run.sh sheet` made on the laptop at the end of this sitting (spec/SHELL.md 5.5). It is copied as it was made, but for one change: its five `SP:` lines named the scratch folder's path, and now say only where it sits (under the Linux home, on the WSL2 disk). The raw results stay on the laptop.

## How to read it

- **Commits.** Part 1 and part 2 ran at `e498dd59`. The disk look (`run.sh disk`) and the kernel step's run again ran later, at `a6fbc74c`. The sheet's "Where it ran" names only `e498dd59`, since then a step started alone did not record where it ran; it does now.
- **Two lines that say "cloud box".** The P4 table ends with "(provisional timing, cloud box, V5-41)", and the time to change says "Provisional: timed on a shared cloud box". Both are the probes' own fixed wording. Both tables were timed on the laptop. The sheet says so itself from now on.
- **The kernel step.** Its first run in this sitting hung: our own test watcher waited for ever after an `END` cut its picture. That run is set aside, not judged. The table holds the run again, with the watcher fixed.
- **The clock.** The first sitting (2026-12-19) was not read: WSL2's clock ran up to 10 % fast. Turning off Ubuntu's own time service (`systemd-timesyncd`) inside WSL2 put that right. In this sitting the clock check stopped three steps, each where Windows's own time service stepped the clock back about 3.3 s (it does so about every 9.1 hours). Each of those steps was run again. Every step read here ran with its clock 0.0 s off.

## What it says

Judged rows, the middle run against its bar:

| Row | Reading | Bar | |
|---|---|---|---|
| PERF-08, a write's p99 inside server 1 | 2.822 ms | 9.471 ms (C + 0.5 ms) | within |
| No lock, no wait | 0 blocks, 0 tape bytes lost | 0 | holds |
| PK4, as built / with LTO | 4.023 / 4.093 | 4.278 | holds |
| PK5, as built / with LTO | 25.6 / 25.5 ns | 32.2 ns | holds |
| PK3, as built / with LTO | 2.801 / 2.870 | 2.437 | over |
| PK6, as built / with LTO | 1.390 / 1.436 | 1.268 | over |
| TEST-01 on `solo`, 200 seeds | 11,837 ms | 1,000 ms | misses |
| TEST-01 on `solo`, p99 a seed | 93.7 ms | 5 ms | misses |
| E-62, the worst line | 61.4 ns | 50 ns | misses |
| PERF-09 | 269,992 writes a second | 500,000 | misses |
| PERF-11 | 746,288 deliveries a core-second | 3,000,000 | misses |
| P4's batch line in the real server, p99 with the wake: plain, calls, sum | 0.3285, 1.3945, 1.3250 ms | 0.3 ms | misses |

P4 again, on its own (no server): the stacked form passes both of P4's lines for plain writes and with calls; with a running sum listening it misses the batch line (0.677 ms against 0.3) (3,646,310 records a second; a batch's p99 0.034 ms, 0.167 ms with the wake). PK1 and PK2 stay over 1.8, as accepted for slice 1a (V5-47, V5-48). The time to change passes (16.49 s projected against 30 s).

## Findings

1. **A picture larger than a link's queue cap is never served.** Node walks a group's whole picture in one step into the link's queue, and the queue's cap is 8 MiB (`flow::QUEUE_CAP`). At a million rows each group's picture is larger, so every try ended `END backpressure`: 0 whole and 2,001 cut in the minute. On the cloud box the same million rows at a tenth of the write rate gave 0 whole and 331 cut in 10 s, so it is the size, not the rate (provisional box). This is the wider form of the open bug on two pictures that pass the cap together (STATUS).
2. **That walk is one kernel step of 10 ms or more.** While pictures were asked, the kernel step's p99 was 10 ms or more (the top bucket), against 0.28 ms while the main thread passed over every row.
3. **The disk has two speeds.** Under steady flushing it slowed to about a third within a minute (1,012 writes a second, then 359 to 364) and came back after ten idle minutes (1,225). C's p50 is the fast speed, but its p99 already sits among the slow flushes; with the disk slow throughout, the same p99 reads 10.2 to 10.8 ms. PERF-08 passed at the fast speed. RT1's later runs, at the slow speed, read p99 9.0 and 9.6 ms. Redis with replicas and NATS's sync publisher show the same halving. The cause is not tested.
4. **Under TLS** PERF-08 reads the same as plain (p99 2.82 to 2.84 ms), and PERF-11 about 5 % less (708,000 to 718,000 against 746,000 to 755,000).
