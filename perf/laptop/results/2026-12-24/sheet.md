## The cut round against the commit before it (after part 2)

Each series by `perf/pins/turns.sh`: three rounds of `base` (the commit before the round's first cut) and `shared` in turn, PERF-09 metered also under `one`, each run after the idle check, each form against the base of its kind as `turns.py` reads it. A cut is kept by the page's rule. Recorded beside each pin's own bar.

### PERF-09

```
turns: perf09, 3 rounds of: base shared
turns base round 1: 285099; build: kept, commit 8a28a223ff36bf0a0219f7d0a9a5ccc4dce6b61b, profile release; load the tree's; kernel threads shared
turns base round 2: 319589; build: kept, commit 8a28a223ff36bf0a0219f7d0a9a5ccc4dce6b61b, profile release; load the tree's; kernel threads shared
turns base round 3: 321220; build: kept, commit 8a28a223ff36bf0a0219f7d0a9a5ccc4dce6b61b, profile release; load the tree's; kernel threads shared
turns shared round 1: 414975; build: the tree's, profile release; kernel threads shared
turns shared round 2: 408738; build: the tree's, profile release; kernel threads shared
turns shared round 3: 409354; build: the tree's, profile release; kernel threads shared
turns base: middle 319589 writes a second, of 285099, 319589, 321220
turns shared: middle 409354 writes a second, of 414975, 408738, 409354
turns shared against base: middle 409354 against the base's worst 285099 writes a second, higher is better: not worse
turns shared against base: each run beats each of the base's: yes
```

### PERF-08

```
turns: perf08, 3 rounds of: base shared
turns base round 1: 2853; build: kept, commit 8a28a223ff36bf0a0219f7d0a9a5ccc4dce6b61b, profile release; load the tree's; kernel threads shared
turns base round 2: 9005; build: kept, commit 8a28a223ff36bf0a0219f7d0a9a5ccc4dce6b61b, profile release; load the tree's; kernel threads shared
turns base round 3: 1902; build: kept, commit 8a28a223ff36bf0a0219f7d0a9a5ccc4dce6b61b, profile release; load the tree's; kernel threads shared
turns shared round 1: 1923; build: the tree's, profile release; kernel threads shared
turns shared round 2: 3875; build: the tree's, profile release; kernel threads shared
turns shared round 3: 2861; build: the tree's, profile release; kernel threads shared
turns base: middle 2853 us, p99, of 2853, 9005, 1902
turns shared: middle 2861 us, p99, of 1923, 3875, 2861
turns shared against base: middle 2861 against the base's worst 9005 us, p99, lower is better: not worse
turns shared against base: each run beats each of the base's: no
turns shared against base, p50: middle 1220 against the base's highest 4055 us: no higher
```

### PERF-11

```
turns: perf11, 3 rounds of: base shared
turns base round 1: 634581 (beside: 23.39); build: kept, commit 8a28a223ff36bf0a0219f7d0a9a5ccc4dce6b61b, profile release; load the tree's; kernel threads shared
turns base round 2: 646843 (beside: 24.32); build: kept, commit 8a28a223ff36bf0a0219f7d0a9a5ccc4dce6b61b, profile release; load the tree's; kernel threads shared
turns base round 3: 640131 (beside: 24.35); build: kept, commit 8a28a223ff36bf0a0219f7d0a9a5ccc4dce6b61b, profile release; load the tree's; kernel threads shared
turns shared round 1: 638329 (beside: 24.08); build: the tree's, profile release; kernel threads shared
turns shared round 2: 640039 (beside: 24.11); build: the tree's, profile release; kernel threads shared
turns shared round 3: 646109 (beside: 24.66); build: the tree's, profile release; kernel threads shared
turns base: middle 640131 a core-second, of 634581, 646843, 640131
turns shared: middle 640039 a core-second, of 638329, 640039, 646109
turns shared against base: middle 640039 against the base's worst 634581 a core-second, higher is better: not worse
turns shared against base: each run beats each of the base's: no
```

### P4's batch line

```
turns: addon:p4-real, 3 rounds of: base shared
turns base round 1: plain 0.718, calls 1.2115, sum 1.6545; build: kept, commit 8a28a223ff36bf0a0219f7d0a9a5ccc4dce6b61b, profile release; load and the TypeScript the tree's; kernel threads shared
turns base round 2: plain 0.8225, calls 1.2015, sum 1.6915; build: kept, commit 8a28a223ff36bf0a0219f7d0a9a5ccc4dce6b61b, profile release; load and the TypeScript the tree's; kernel threads shared
turns base round 3: plain 0.74, calls 1.2895, sum 1.747; build: kept, commit 8a28a223ff36bf0a0219f7d0a9a5ccc4dce6b61b, profile release; load and the TypeScript the tree's; kernel threads shared
turns shared round 1: plain 0.9605, calls 1.3145, sum 1.702; build: the tree's, profile release; kernel threads shared
turns shared round 2: plain 0.9595, calls 1.2575, sum 1.7815; build: the tree's, profile release; kernel threads shared
turns shared round 3: plain 0.7835, calls 1.155, sum 1.6475; build: the tree's, profile release; kernel threads shared
turns base calls: middle 1.2115 ms, p99 with the wake, of 1.2115, 1.2015, 1.2895
turns base plain: middle 0.74 ms, p99 with the wake, of 0.718, 0.8225, 0.74
turns base sum: middle 1.6915 ms, p99 with the wake, of 1.6545, 1.6915, 1.747
turns shared calls: middle 1.2575 ms, p99 with the wake, of 1.3145, 1.2575, 1.155
turns shared plain: middle 0.9595 ms, p99 with the wake, of 0.9605, 0.9595, 0.7835
turns shared sum: middle 1.702 ms, p99 with the wake, of 1.702, 1.7815, 1.6475
turns shared calls against base: middle 1.2575 against the base's worst 1.2895 ms, p99 with the wake, lower is better: not worse
turns shared calls against base: each run beats each of the base's: no
turns shared plain against base: middle 0.9595 against the base's worst 0.8225 ms, p99 with the wake, lower is better: worse
turns shared plain against base: each run beats each of the base's: no
turns shared plain against base, p50: middle 0.12 against the base's highest 0.12 ms with the wake: no higher
turns shared sum against base: middle 1.702 against the base's worst 1.747 ms, p99 with the wake, lower is better: not worse
turns shared sum against base: each run beats each of the base's: no
turns base calls: the wake counted, pooled over 3 runs: p99 1.2290 ms, over 0.3 ms, a miss
turns base plain: the wake counted, pooled over 3 runs: p99 0.7480 ms, over 0.3 ms, a miss
turns base sum: the wake counted, pooled over 3 runs: p99 1.6865 ms, over 0.3 ms, a miss
turns shared calls: the wake counted, pooled over 3 runs: p99 1.2325 ms, over 0.3 ms, a miss
turns shared plain: the wake counted, pooled over 3 runs: p99 0.8645 ms, over 0.3 ms, a miss
turns shared sum: the wake counted, pooled over 3 runs: p99 1.7045 ms, over 0.3 ms, a miss
```

### PERF-09 metered: the work split, the journal and the tape

```
turns: perf09, 3 rounds of: base+meter one+meter shared+meter
turns base+meter round 1: 311491; build: kept, commit 8a28a223ff36bf0a0219f7d0a9a5ccc4dce6b61b, profile release; load the tree's; kernel threads shared
turns base+meter round 2: 315643; build: kept, commit 8a28a223ff36bf0a0219f7d0a9a5ccc4dce6b61b, profile release; load the tree's; kernel threads shared
turns base+meter round 3: 327278; build: kept, commit 8a28a223ff36bf0a0219f7d0a9a5ccc4dce6b61b, profile release; load the tree's; kernel threads shared
turns one+meter round 1: 331321; build: the tree's, profile release; kernel threads one
turns one+meter round 2: 336718; build: the tree's, profile release; kernel threads one
turns one+meter round 3: 335738; build: the tree's, profile release; kernel threads one
turns shared+meter round 1: 393111; build: the tree's, profile release; kernel threads shared
turns shared+meter round 2: 399709; build: the tree's, profile release; kernel threads shared
turns shared+meter round 3: 413969; build: the tree's, profile release; kernel threads shared
turns base+meter: middle 315643 writes a second, of 311491, 315643, 327278
turns one+meter: middle 335738 writes a second, of 331321, 336718, 335738
turns shared+meter: middle 399709 writes a second, of 393111, 399709, 413969
turns one+meter against base+meter: middle 335738 against the base's worst 311491 writes a second, higher is better: not worse
turns one+meter against base+meter: each run beats each of the base's: yes
turns shared+meter against base+meter: middle 399709 against the base's worst 311491 writes a second, higher is better: not worse
turns shared+meter against base+meter: each run beats each of the base's: yes
split: 3 runs of one, 3 of shared
split server 0: one's kernel thread 2.23 us a write (middle of 2.23, 2.23, 2.22)
split server 0: (a) holds: thread 1 answers 50.0 % (middle of 50.0, 50.0, 50.0); thread 2 answers 50.0 % (middle of 50.0, 50.0, 50.0), within 35 to 65 %
split server 0: (b) holds: the busiest kernel thread 1.30 us a write, 58.2 % of one's, at most 60 % (middle of 1.30, 1.28, 1.32)
split server 0: (c) holds: the kernel threads summed 2.61 us a write, 1.17 times one's, at most 1.3 (middle of 2.61, 2.57, 2.63)
split server 1: one's kernel thread 2.89 us a write (middle of 2.91, 2.89, 2.89)
split server 1: (a) holds: thread 1 answers 50.0 % (middle of 50.1, 50.0, 49.8); thread 2 answers 50.0 % (middle of 49.9, 50.0, 50.2), within 35 to 65 %
split server 1: (b) misses: the busiest kernel thread 1.96 us a write, 67.8 % of one's, at most 60 % (middle of 1.96, 1.90, 1.97)
split server 1: (c) misses: the kernel threads summed 3.93 us a write, 1.36 times one's, at most 1.3 (middle of 3.93, 3.81, 3.95)
split server 2: one's kernel thread 2.22 us a write (middle of 2.21, 2.22, 2.23)
split server 2: (a) holds: thread 1 answers 50.0 % (middle of 50.1, 50.0, 50.0); thread 2 answers 50.0 % (middle of 49.9, 50.0, 50.0), within 35 to 65 %
split server 2: (b) holds: the busiest kernel thread 1.32 us a write, 59.3 % of one's, at most 60 % (middle of 1.32, 1.28, 1.32)
split server 2: (c) holds: the kernel threads summed 2.64 us a write, 1.19 times one's, at most 1.3 (middle of 2.64, 2.57, 2.65)
split beside, one: the box 35.2 % busy (middle of 3)
split beside, one: server 0 fero-journal: a core 5.1 %, on a processor 5.1 %, waiting 0.6 % (middle of 3)
split beside, one: server 0 fero-kernel-0: a core 76.8 %, on a processor 76.9 %, waiting 1.1 % (middle of 3)
split beside, one: server 0 link-0: a core 3.6 %, on a processor 3.6 %, waiting 2.3 % (middle of 3)
split beside, one: server 1 fero-journal: a core 7.0 %, on a processor 6.9 %, waiting 2.0 % (middle of 3)
split beside, one: server 1 fero-kernel-0: a core 97.7 %, on a processor 97.7 %, waiting 0.3 % (middle of 3)
split beside, one: server 1 fero-tape: a core 6.7 %, on a processor 6.7 %, waiting 1.8 % (middle of 3)
split beside, one: server 1 link-0: a core 15.0 %, on a processor 15.0 %, waiting 4.8 % (middle of 3)
split beside, one: server 1 link-1: a core 14.5 %, on a processor 14.5 %, waiting 5.0 % (middle of 3)
split beside, one: server 2 fero-journal: a core 5.1 %, on a processor 5.1 %, waiting 0.6 % (middle of 3)
split beside, one: server 2 fero-kernel-0: a core 77.0 %, on a processor 77.1 %, waiting 1.4 % (middle of 3)
split beside, one: server 2 link-1: a core 3.6 %, on a processor 3.6 %, waiting 2.3 % (middle of 3)
split beside, shared: the box 55.9 % busy (middle of 3)
split beside, shared: server 0 bare: a core 1.0 %, on a processor 1.0 %, waiting 1.3 % (middle of 3)
split beside, shared: server 0 fero-journal: a core 7.3 %, on a processor 7.3 %, waiting 3.8 % (middle of 3)
split beside, shared: server 0 fero-kernel-0: a core 1.5 %, on a processor 1.5 %, waiting 3.1 % (middle of 3)
split beside, shared: server 0 fero-kernel-1: a core 55.1 %, on a processor 55.1 %, waiting 4.1 % (middle of 3)
split beside, shared: server 0 fero-kernel-2: a core 54.3 %, on a processor 54.3 %, waiting 4.2 % (middle of 3)
split beside, shared: server 0 link-0: a core 6.2 %, on a processor 6.1 %, waiting 6.0 % (middle of 3)
split beside, shared: server 1 bare: a core 0.8 %, on a processor 0.8 %, waiting 2.1 % (middle of 3)
split beside, shared: server 1 fero-journal: a core 7.5 %, on a processor 7.5 %, waiting 4.8 % (middle of 3)
split beside, shared: server 1 fero-kernel-0: a core 1.5 %, on a processor 1.6 %, waiting 3.0 % (middle of 3)
split beside, shared: server 1 fero-kernel-1: a core 78.0 %, on a processor 78.1 %, waiting 3.4 % (middle of 3)
split beside, shared: server 1 fero-kernel-2: a core 77.6 %, on a processor 77.7 %, waiting 3.0 % (middle of 3)
split beside, shared: server 1 fero-tape: a core 16.0 %, on a processor 16.0 %, waiting 7.9 % (middle of 3)
split beside, shared: server 1 link-0: a core 39.5 %, on a processor 39.4 %, waiting 12.4 % (middle of 3)
split beside, shared: server 1 link-1: a core 39.4 %, on a processor 39.4 %, waiting 11.4 % (middle of 3)
split beside, shared: server 2 bare: a core 1.0 %, on a processor 1.0 %, waiting 1.1 % (middle of 3)
split beside, shared: server 2 fero-journal: a core 7.2 %, on a processor 7.1 %, waiting 3.6 % (middle of 3)
split beside, shared: server 2 fero-kernel-0: a core 1.4 %, on a processor 1.4 %, waiting 3.3 % (middle of 3)
split beside, shared: server 2 fero-kernel-1: a core 55.5 %, on a processor 55.5 %, waiting 4.0 % (middle of 3)
split beside, shared: server 2 fero-kernel-2: a core 54.3 %, on a processor 54.2 %, waiting 4.0 % (middle of 3)
split beside, shared: server 2 link-1: a core 6.1 %, on a processor 6.0 %, waiting 6.5 % (middle of 3)
```

