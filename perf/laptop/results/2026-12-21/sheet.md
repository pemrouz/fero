## The dials, in turn (after part 2)

`perf/dials/judge.py`'s plan: each value of a dial in turn, three rounds, each run a server pin on fresh servers after the full idle check; a value replaces the code's only by the page's rule, judged here.

### The link threads

```
dial threads; the code's value 2; 3 rounds; rows perf09 perf11
perf09, writes a second at server 1:
  2 (the code's): 266905 263138 269948; median 266905
  1: 298867 299884 303680; median 299884
  4: 233464 270886 265745; median 265745
perf11, deliveries a core-second at server 2:
  2 (the code's): 747126 745025 -; median -
  1: 1302556 1190181 -; median -
  4: 780757 791510 791709; median 791510
void runs:
  threads=code perf11 round 3: not a pass: the writer under 19000 a second
  threads=1 perf11 round 3: not a pass: the writer under 19000 a second
verdict: threads stays 2: a void run voids the reading, and no run is made again
```

### The most bytes a Ready hands out

```
dial ready; the code's value 65536; 3 rounds; rows perf09
perf09, writes a second at server 1:
  65536 (the code's): 260252 266739 274169; median 266739
  16384: 265666 264115 271820; median 265666
  1048576: 274659 267667 272518; median 272518
ready=16384 does not pass
ready=1048576 does not pass
verdict: ready stays 65536
```

## PERF-09's look, on the laptop (after part 2)

PERF-09 six times, plain and with the meter on in turn, plain first; then PERF-09's per-writer half three times with the meter on; each run after the full idle check. Read as the look reads (rule 1: a thread of server 1 with work for at least 90 % of the window; rule 2 if none). Recorded beside the cloud box's reading, never judged. Each run's file holds every server's two `meter` lines; its folder beside it holds each server's output and the thread readings.

| Run | Meter | Answered a second | Sessions | Held | Blocks | Tape lost |
|---|---|---|---|---|---|---|
| perf09-plain-1 | off | 243859 | 64 of 64 | none; each session reached 256 in flight each second | 0 | 0 |
| perf09-meter-1 | on | 266496 | 64 of 64 | none; each session reached 256 in flight each second | 0 | 0 |
| perf09-plain-2 | off | 259271 | 64 of 64 | none; each session reached 256 in flight each second | 0 | 0 |
| perf09-meter-2 | on | 248582 | 64 of 64 | none; each session reached 256 in flight each second | 0 | 0 |
| perf09-plain-3 | off | 243497 | 64 of 64 | none; each session reached 256 in flight each second | 0 | 0 |
| perf09-meter-3 | on | 270982 | 64 of 64 | none; each session reached 256 in flight each second | 0 | 0 |
| perf09-writer-meter-1 | on | 260179 | 1 of 1 | none; each session reached 4096 in flight each second | 0 | 0 |
| perf09-writer-meter-2 | on | 250048 | 1 of 1 | none; each session reached 4096 in flight each second | 0 | 0 |
| perf09-writer-meter-3 | on | 259628 | 1 of 1 | none; each session reached 4096 in flight each second | 0 | 0 |

PERF-09's middle: 243859 a second plain, 266496 with the meter on.

### perf09-meter-1

```
meter: on, read at session 1's seconds 3 and 13
meter server 0: window 10.00 s; the kernel thread busy 67.6 % (steps 67.0 %, effects 0.6 %), spin 2.8 %, 361 parks a second
meter server 0: by input, client frames 0.0 %, marks 1.2 %, member frames 65.1 %, the rest 1.4 %
meter server 0: 0 asks a second in 0 client frames; 8326 entries applied a second, no asks or no entry; 50.9 entries an applying step
meter server 0: the journal 202 rounds and 151 flushes a second, 3159 us a flush, its writes and flushes 51.7 % of the window
meter server 1: window 10.00 s; the kernel thread busy 99.0 % (steps 83.8 %, effects 15.2 %), spin 0.0 %, 0 parks a second
meter server 1: by input, client frames 63.3 %, marks 23.2 %, member frames 10.7 %, the rest 1.8 %
meter server 1: 266550 asks a second in 4165 client frames; 8326 entries applied a second, 32.0 asks and 4365 bytes an entry; 35.1 entries an applying step
meter server 1: the journal 247 rounds and 239 flushes a second, 2774 us a flush, its writes and flushes 70.6 % of the window
meter server 1: 3.72 us of the kernel thread's busy time a write answered (2664960 answered)
meter server 1: 3.72 us on a processor less the spin a write answered
meter server 2: window 10.00 s; the kernel thread busy 67.4 % (steps 66.8 %, effects 0.6 %), spin 2.6 %, 347 parks a second
meter server 2: by input, client frames 0.0 %, marks 1.2 %, member frames 64.9 %, the rest 1.4 %
meter server 2: 0 asks a second in 0 client frames; 8329 entries applied a second, no asks or no entry; 51.5 entries an applying step
meter server 2: the journal 200 rounds and 150 flushes a second, 3239 us a flush, its writes and flushes 52.4 % of the window
threads: window 9.99 s; the box 36.1 % busy, 12 processors
threads 0: the process 0.87 cores
threads 0 fero-kernel: a core 70.7 %, on a processor 70.7 %, waiting 0.7 %
threads 0 link-0: a core 10.0 %, on a processor 10.0 %, waiting 4.2 %
threads 0 fero-journal: a core 5.9 %, on a processor 5.9 %, waiting 1.8 %
threads 1: the process 1.67 cores
threads 1 fero-kernel: a core 99.3 %, on a processor 99.2 %, waiting 0.8 %
threads 1 link-1: a core 27.4 %, on a processor 27.5 %, waiting 6.0 %
threads 1 link-0: a core 27.3 %, on a processor 27.2 %, waiting 5.8 %
threads 1 fero-journal: a core 7.4 %, on a processor 7.3 %, waiting 2.1 %
threads 1 fero-tape: a core 5.8 %, on a processor 5.8 %, waiting 2.0 %
threads 2: the process 0.87 cores
threads 2 fero-kernel: a core 70.1 %, on a processor 70.2 %, waiting 0.8 %
threads 2 link-1: a core 10.0 %, on a processor 10.0 %, waiting 3.9 %
threads 2 fero-journal: a core 5.9 %, on a processor 5.9 %, waiting 1.7 %
threads loads: 0.77 cores
```

### perf09-meter-2

```
meter: on, read at session 1's seconds 3 and 13
meter server 0: window 10.00 s; the kernel thread busy 60.3 % (steps 59.9 %, effects 0.4 %), spin 4.4 %, 594 parks a second
meter server 0: by input, client frames 0.0 %, marks 2.5 %, member frames 56.6 %, the rest 1.2 %
meter server 0: 0 asks a second in 0 client frames; 7728 entries applied a second, no asks or no entry; 102.4 entries an applying step
meter server 0: the journal 79 rounds and 55 flushes a second, 11036 us a flush, its writes and flushes 63.6 % of the window
meter server 1: window 10.00 s; the kernel thread busy 89.9 % (steps 74.8 %, effects 15.2 %), spin 0.6 %, 58 parks a second
meter server 1: by input, client frames 53.9 %, marks 11.7 %, member frames 22.7 %, the rest 1.6 %
meter server 1: 247962 asks a second in 3874 client frames; 7772 entries applied a second, 32.0 asks and 4365 bytes an entry; 104.4 entries an applying step
meter server 1: the journal 108 rounds and 90 flushes a second, 9426 us a flush, its writes and flushes 88.0 % of the window
meter server 1: 3.62 us of the kernel thread's busy time a write answered (2485824 answered)
meter server 1: 3.65 us on a processor less the spin a write answered
meter server 2: window 10.00 s; the kernel thread busy 60.3 % (steps 59.9 %, effects 0.4 %), spin 4.6 %, 641 parks a second
meter server 2: by input, client frames 0.0 %, marks 2.1 %, member frames 57.0 %, the rest 1.2 %
meter server 2: 0 asks a second in 0 client frames; 7728 entries applied a second, no asks or no entry; 99.8 entries an applying step
meter server 2: the journal 83 rounds and 56 flushes a second, 10866 us a flush, its writes and flushes 63.8 % of the window
threads: window 9.99 s; the box 32.3 % busy, 12 processors
threads 0: the process 0.79 cores
threads 0 fero-kernel: a core 65.2 %, on a processor 65.2 %, waiting 1.0 %
threads 0 link-0: a core 9.1 %, on a processor 9.1 %, waiting 2.7 %
threads 0 fero-journal: a core 4.3 %, on a processor 4.3 %, waiting 0.5 %
threads 1: the process 1.51 cores
threads 1 fero-kernel: a core 91.4 %, on a processor 91.3 %, waiting 0.3 %
threads 1 link-0: a core 24.6 %, on a processor 24.7 %, waiting 5.2 %
threads 1 link-1: a core 24.6 %, on a processor 24.7 %, waiting 5.1 %
threads 1 fero-tape: a core 5.2 %, on a processor 5.2 %, waiting 1.3 %
threads 1 fero-journal: a core 5.1 %, on a processor 5.1 %, waiting 1.5 %
threads 2: the process 0.79 cores
threads 2 fero-kernel: a core 65.4 %, on a processor 65.4 %, waiting 0.9 %
threads 2 link-1: a core 9.3 %, on a processor 9.3 %, waiting 2.9 %
threads 2 fero-journal: a core 4.3 %, on a processor 4.3 %, waiting 0.5 %
threads loads: 0.70 cores
```

### perf09-meter-3

```
meter: on, read at session 1's seconds 3 and 13
meter server 0: window 10.01 s; the kernel thread busy 69.2 % (steps 68.6 %, effects 0.6 %), spin 2.5 %, 349 parks a second
meter server 0: by input, client frames 0.0 %, marks 1.2 %, member frames 66.6 %, the rest 1.4 %
meter server 0: 0 asks a second in 0 client frames; 8461 entries applied a second, no asks or no entry; 54.6 entries an applying step
meter server 0: the journal 193 rounds and 139 flushes a second, 3246 us a flush, its writes and flushes 49.0 % of the window
meter server 1: window 10.01 s; the kernel thread busy 99.0 % (steps 83.4 %, effects 15.6 %), spin 0.0 %, 0 parks a second
meter server 1: by input, client frames 62.5 %, marks 22.7 %, member frames 12.2 %, the rest 1.5 %
meter server 1: 271128 asks a second in 4236 client frames; 8417 entries applied a second, 32.0 asks and 4366 bytes an entry; 35.9 entries an applying step
meter server 1: the journal 267 rounds and 246 flushes a second, 2712 us a flush, its writes and flushes 71.0 % of the window
meter server 1: 3.66 us of the kernel thread's busy time a write answered (2709824 answered)
meter server 1: 3.67 us on a processor less the spin a write answered
meter server 2: window 10.01 s; the kernel thread busy 68.1 % (steps 67.6 %, effects 0.6 %), spin 2.7 %, 379 parks a second
meter server 2: by input, client frames 0.0 %, marks 1.2 %, member frames 65.5 %, the rest 1.4 %
meter server 2: 0 asks a second in 0 client frames; 8461 entries applied a second, no asks or no entry; 56.0 entries an applying step
meter server 2: the journal 188 rounds and 138 flushes a second, 3273 us a flush, its writes and flushes 48.9 % of the window
threads: window 10.01 s; the box 36.1 % busy, 12 processors
threads 0: the process 0.89 cores
threads 0 fero-kernel: a core 71.8 %, on a processor 71.9 %, waiting 0.9 %
threads 0 link-0: a core 10.4 %, on a processor 10.4 %, waiting 4.6 %
threads 0 fero-journal: a core 5.9 %, on a processor 5.9 %, waiting 1.7 %
threads 1: the process 1.68 cores
threads 1 fero-kernel: a core 99.4 %, on a processor 99.5 %, waiting 0.5 %
threads 1 link-0: a core 27.6 %, on a processor 27.6 %, waiting 5.8 %
threads 1 link-1: a core 27.5 %, on a processor 27.5 %, waiting 6.5 %
threads 1 fero-journal: a core 7.4 %, on a processor 7.3 %, waiting 2.0 %
threads 1 fero-tape: a core 5.9 %, on a processor 5.9 %, waiting 1.9 %
threads 2: the process 0.87 cores
threads 2 fero-kernel: a core 70.8 %, on a processor 70.9 %, waiting 1.1 %
threads 2 link-1: a core 10.1 %, on a processor 10.1 %, waiting 4.6 %
threads 2 fero-journal: a core 5.8 %, on a processor 5.8 %, waiting 1.9 %
threads loads: 0.78 cores
```

### perf09-writer-meter-1

```
meter: on, read at session 1's seconds 3 and 13
meter server 0: window 10.01 s; the kernel thread busy 62.1 % (steps 61.1 %, effects 1.0 %), spin 16.3 %, 1467 parks a second
meter server 0: by input, client frames 0.0 %, marks 2.0 %, member frames 58.7 %, the rest 1.3 %
meter server 0: 0 asks a second in 0 client frames; 8122 entries applied a second, no asks or no entry; 18.7 entries an applying step
meter server 0: the journal 395 rounds and 325 flushes a second, 2538 us a flush, its writes and flushes 87.0 % of the window
meter server 1: window 10.01 s; the kernel thread busy 97.2 % (steps 79.8 %, effects 17.5 %), spin 0.3 %, 21 parks a second
meter server 1: by input, client frames 55.6 %, marks 18.9 %, member frames 21.1 %, the rest 1.6 %
meter server 1: 260155 asks a second in 4065 client frames; 8119 entries applied a second, 32.0 asks and 4403 bytes an entry; 18.9 entries an applying step
meter server 1: the journal 399 rounds and 345 flushes a second, 2491 us a flush, its writes and flushes 90.5 % of the window
meter server 1: 3.74 us of the kernel thread's busy time a write answered (2601792 answered)
meter server 1: 3.78 us on a processor less the spin a write answered
meter server 2: window 10.01 s; the kernel thread busy 63.1 % (steps 62.0 %, effects 1.1 %), spin 15.8 %, 1410 parks a second
meter server 2: by input, client frames 0.0 %, marks 2.2 %, member frames 59.5 %, the rest 1.4 %
meter server 2: 0 asks a second in 0 client frames; 8121 entries applied a second, no asks or no entry; 18.7 entries an applying step
meter server 2: the journal 393 rounds and 324 flushes a second, 2538 us a flush, its writes and flushes 86.7 % of the window
threads: window 10.00 s; the box 41.1 % busy, 12 processors
threads 0: the process 1.03 cores
threads 0 fero-kernel: a core 80.6 %, on a processor 80.6 %, waiting 0.1 %
threads 0 link-0: a core 13.7 %, on a processor 13.8 %, waiting 0.2 %
threads 0 fero-journal: a core 7.7 %, on a processor 7.7 %, waiting 0.1 %
threads 1: the process 1.61 cores
threads 1 fero-kernel: a core 98.6 %, on a processor 98.6 %, waiting 0.2 %
threads 1 link-0: a core 28.9 %, on a processor 28.8 %, waiting 0.2 %
threads 1 link-1: a core 19.9 %, on a processor 19.9 %, waiting 0.2 %
threads 1 fero-journal: a core 7.7 %, on a processor 7.7 %, waiting 0.1 %
threads 1 fero-tape: a core 5.6 %, on a processor 5.6 %, waiting 0.0 %
threads 2: the process 1.03 cores
threads 2 fero-kernel: a core 81.0 %, on a processor 81.0 %, waiting 0.1 %
threads 2 link-1: a core 13.1 %, on a processor 13.1 %, waiting 0.2 %
threads 2 fero-journal: a core 7.6 %, on a processor 7.6 %, waiting 0.1 %
threads loads: 0.54 cores
```

### perf09-writer-meter-2

```
meter: on, read at session 1's seconds 3 and 13
meter server 0: window 9.98 s; the kernel thread busy 63.5 % (steps 62.3 %, effects 1.1 %), spin 15.4 %, 1359 parks a second
meter server 0: by input, client frames 0.0 %, marks 2.2 %, member frames 59.9 %, the rest 1.4 %
meter server 0: 0 asks a second in 0 client frames; 7810 entries applied a second, no asks or no entry; 18.4 entries an applying step
meter server 0: the journal 386 rounds and 314 flushes a second, 2603 us a flush, its writes and flushes 86.0 % of the window
meter server 1: window 9.98 s; the kernel thread busy 97.4 % (steps 80.2 %, effects 17.2 %), spin 0.4 %, 20 parks a second
meter server 1: by input, client frames 55.7 %, marks 18.9 %, member frames 21.2 %, the rest 1.6 %
meter server 1: 250031 asks a second in 3907 client frames; 7812 entries applied a second, 32.0 asks and 4402 bytes an entry; 18.7 entries an applying step
meter server 1: the journal 391 rounds and 338 flushes a second, 2546 us a flush, its writes and flushes 90.4 % of the window
meter server 1: 3.89 us of the kernel thread's busy time a write answered (2500480 answered)
meter server 1: 3.93 us on a processor less the spin a write answered
meter server 2: window 9.98 s; the kernel thread busy 63.0 % (steps 61.9 %, effects 1.1 %), spin 15.6 %, 1386 parks a second
meter server 2: by input, client frames 0.0 %, marks 2.0 %, member frames 59.6 %, the rest 1.4 %
meter server 2: 0 asks a second in 0 client frames; 7810 entries applied a second, no asks or no entry; 18.4 entries an applying step
meter server 2: the journal 388 rounds and 314 flushes a second, 2600 us a flush, its writes and flushes 86.0 % of the window
threads: window 9.98 s; the box 40.7 % busy, 12 processors
threads 0: the process 1.03 cores
threads 0 fero-kernel: a core 81.0 %, on a processor 81.1 %, waiting 0.1 %
threads 0 link-0: a core 13.0 %, on a processor 12.9 %, waiting 0.1 %
threads 0 fero-journal: a core 7.5 %, on a processor 7.6 %, waiting 0.1 %
threads 0 bare: a core 1.1 %, on a processor 1.1 %, waiting 0.0 %
threads 1: the process 1.61 cores
threads 1 fero-kernel: a core 98.9 %, on a processor 98.8 %, waiting 0.2 %
threads 1 link-0: a core 28.6 %, on a processor 28.5 %, waiting 0.1 %
threads 1 link-1: a core 19.6 %, on a processor 19.8 %, waiting 0.2 %
threads 1 fero-journal: a core 8.0 %, on a processor 7.9 %, waiting 0.1 %
threads 1 fero-tape: a core 5.7 %, on a processor 5.6 %, waiting 0.0 %
threads 2: the process 1.03 cores
threads 2 fero-kernel: a core 80.8 %, on a processor 80.8 %, waiting 0.1 %
threads 2 link-1: a core 13.5 %, on a processor 13.5 %, waiting 0.2 %
threads 2 fero-journal: a core 7.7 %, on a processor 7.7 %, waiting 0.1 %
threads 2 bare: a core 1.1 %, on a processor 1.1 %, waiting 0.0 %
threads loads: 0.53 cores
```

### perf09-writer-meter-3

```
meter: on, read at session 1's seconds 3 and 13
meter server 0: window 10.01 s; the kernel thread busy 62.5 % (steps 61.5 %, effects 1.1 %), spin 16.2 %, 1469 parks a second
meter server 0: by input, client frames 0.0 %, marks 2.1 %, member frames 59.1 %, the rest 1.3 %
meter server 0: 0 asks a second in 0 client frames; 8094 entries applied a second, no asks or no entry; 18.9 entries an applying step
meter server 0: the journal 390 rounds and 315 flushes a second, 2583 us a flush, its writes and flushes 85.8 % of the window
meter server 1: window 10.01 s; the kernel thread busy 95.5 % (steps 78.1 %, effects 17.4 %), spin 0.7 %, 41 parks a second
meter server 1: by input, client frames 54.6 %, marks 18.4 %, member frames 21.0 %, the rest 1.5 %
meter server 1: 259033 asks a second in 4047 client frames; 8094 entries applied a second, 32.0 asks and 4403 bytes an entry; 19.1 entries an applying step
meter server 1: the journal 391 rounds and 340 flushes a second, 2529 us a flush, its writes and flushes 90.5 % of the window
meter server 1: 3.68 us of the kernel thread's busy time a write answered (2596288 answered)
meter server 1: 3.72 us on a processor less the spin a write answered
meter server 2: window 10.01 s; the kernel thread busy 62.9 % (steps 61.9 %, effects 1.1 %), spin 16.0 %, 1447 parks a second
meter server 2: by input, client frames 0.0 %, marks 2.2 %, member frames 59.4 %, the rest 1.4 %
meter server 2: 0 asks a second in 0 client frames; 8094 entries applied a second, no asks or no entry; 18.9 entries an applying step
meter server 2: the journal 388 rounds and 313 flushes a second, 2591 us a flush, its writes and flushes 85.5 % of the window
threads: window 10.01 s; the box 40.7 % busy, 12 processors
threads 0: the process 1.03 cores
threads 0 fero-kernel: a core 80.7 %, on a processor 80.8 %, waiting 0.1 %
threads 0 link-0: a core 13.5 %, on a processor 13.5 %, waiting 0.1 %
threads 0 fero-journal: a core 7.5 %, on a processor 7.5 %, waiting 0.1 %
threads 0 bare: a core 1.1 %, on a processor 1.1 %, waiting 0.0 %
threads 1: the process 1.59 cores
threads 1 fero-kernel: a core 97.3 %, on a processor 97.2 %, waiting 0.1 %
threads 1 link-0: a core 28.4 %, on a processor 28.3 %, waiting 0.1 %
threads 1 link-1: a core 19.7 %, on a processor 19.7 %, waiting 0.2 %
threads 1 fero-journal: a core 7.6 %, on a processor 7.6 %, waiting 0.1 %
threads 1 fero-tape: a core 5.5 %, on a processor 5.6 %, waiting 0.0 %
threads 2: the process 1.03 cores
threads 2 fero-kernel: a core 81.0 %, on a processor 81.0 %, waiting 0.1 %
threads 2 link-1: a core 12.9 %, on a processor 12.9 %, waiting 0.1 %
threads 2 fero-journal: a core 7.4 %, on a processor 7.4 %, waiting 0.1 %
threads 2 bare: a core 1.2 %, on a processor 1.1 %, waiting 0.0 %
threads loads: 0.53 cores
```

### The kernel step again

The rows on the addon's `kernel-step` again, since a picture is built across steps: the pictures that came whole, and the kernel step's p99 while they go. Recorded.

```
commit 5ccff511
toolchain rustc 1.97.0 (2d8144b78 2026-07-07); node v22.24.0
fill: 1000000 rows in 20 s; answered 1000000 again 0 links 1; stop: yes
kernel-step pass run 1: answered 2999917 in 60 s, 49998 a second; held its rate: yes
kernel-step pass run 1: pass 115 115000000
kernel-step pass run 1: stop: yes
kernel-step pass: the window, pooled over its runs: p50 10.0005 p99 10.0005 max 10.0005 ms, 114 windows
kernel-step pass: with the wake counted, pooled: p50 10.0005 p99 10.0005 max 10.0005 ms
kernel-step pass: the kernel step, pooled: p50 0.0010 p99 0.3300 max 10.0005 ms, 586373 steps
fill: 1000000 rows in 15 s; answered 1000000 again 0 links 1; stop: yes
kernel-step pictures run 1: answered 2999945 in 60 s, 49999 a second; held its rate: yes
kernel-step pictures run 1: pictures whole 55, cut 0
kernel-step pictures run 1: stop: yes
kernel-step pictures: the window, pooled over its runs: p50 0.0555 p99 0.3775 max 4.6315 ms, 16099 windows
kernel-step pictures: with the wake counted, pooled: p50 0.0825 p99 0.5520 max 7.8510 ms
kernel-step pictures: the kernel step, pooled: p50 0.0010 p99 0.3940 max 10.0005 ms, 636453 steps
```
