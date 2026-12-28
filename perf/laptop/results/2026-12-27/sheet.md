## The cut round against 5c6475fb, the commit before it (after part 2)

Each series by `perf/pins/turns.sh`: three rounds of `base`, each step kept (`kept-<commit>`) and `shared` (the tip) in turn, each run after the idle check, each against the one before it as `turns.py` reads it. A step is kept by the page's rule. Recorded beside each pin's own bar.

### P4's batch line

```
turns: addon:p4-real, 3 rounds of: base kept-8bad00de kept-2bfafbb6 shared
turns base round 1: plain 0.2085, calls 1.046, sum 1.502; build: kept, commit 5c6475fb75722fab2aeeb3b72a5b982f7fc80787, profile release; load and the TypeScript the tree's; kernel threads shared
turns base round 2: plain 0.184, calls 1.431, sum 1.6155; build: kept, commit 5c6475fb75722fab2aeeb3b72a5b982f7fc80787, profile release; load and the TypeScript the tree's; kernel threads shared
turns base round 3: plain 0.2675; build: kept, commit 5c6475fb75722fab2aeeb3b72a5b982f7fc80787, profile release; load and the TypeScript the tree's; kernel threads shared; void: status 1, FAIL
turns kept-8bad00de round 1: plain 0.2755, calls 1.084, sum 1.4665; build: kept, commit 8bad00de46dc292ce21b3ff3d2cc2deffedf3e9a, profile release; load and the TypeScript the tree's; kernel threads shared
turns kept-8bad00de round 2: plain 0.209, calls 1.7875, sum 1.174; build: kept, commit 8bad00de46dc292ce21b3ff3d2cc2deffedf3e9a, profile release; load and the TypeScript the tree's; kernel threads shared
turns kept-8bad00de round 3: plain 0.264, calls 1.195, sum 2.083; build: kept, commit 8bad00de46dc292ce21b3ff3d2cc2deffedf3e9a, profile release; load and the TypeScript the tree's; kernel threads shared
turns kept-2bfafbb6 round 1: plain 0.2555, calls 0.959, sum 1.3835; build: kept, commit 2bfafbb6b3216bfbd00e69887192f82c44daf5bd, profile release; load and the TypeScript the tree's; kernel threads shared
turns kept-2bfafbb6 round 2: plain 0.1945, calls 0.9205, sum 1.011; build: kept, commit 2bfafbb6b3216bfbd00e69887192f82c44daf5bd, profile release; load and the TypeScript the tree's; kernel threads shared
turns kept-2bfafbb6 round 3: plain 0.3125, calls 0.892, sum 1.382; build: kept, commit 2bfafbb6b3216bfbd00e69887192f82c44daf5bd, profile release; load and the TypeScript the tree's; kernel threads shared
turns shared round 1: plain 0.215, calls 1.064, sum 1.4125; build: the tree's, profile release; kernel threads shared
turns shared round 2: plain 0.322, calls 0.8915, sum 1.6855; build: the tree's, profile release; kernel threads shared
turns shared round 3: plain 0.3025, calls 0.9445, sum 1.589; build: the tree's, profile release; kernel threads shared
turns base calls: middle 1.2385 ms, p99 with the wake, of 1.046, 1.431
turns base plain: middle 0.2085 ms, p99 with the wake, of 0.2085, 0.184, 0.2675
turns base sum: middle 1.55875 ms, p99 with the wake, of 1.502, 1.6155
turns kept-2bfafbb6 calls: middle 0.9205 ms, p99 with the wake, of 0.959, 0.9205, 0.892
turns kept-2bfafbb6 plain: middle 0.2555 ms, p99 with the wake, of 0.2555, 0.1945, 0.3125
turns kept-2bfafbb6 sum: middle 1.382 ms, p99 with the wake, of 1.3835, 1.011, 1.382
turns kept-8bad00de calls: middle 1.195 ms, p99 with the wake, of 1.084, 1.7875, 1.195
turns kept-8bad00de plain: middle 0.264 ms, p99 with the wake, of 0.2755, 0.209, 0.264
turns kept-8bad00de sum: middle 1.4665 ms, p99 with the wake, of 1.4665, 1.174, 2.083
turns shared calls: middle 0.9445 ms, p99 with the wake, of 1.064, 0.8915, 0.9445
turns shared plain: middle 0.3025 ms, p99 with the wake, of 0.215, 0.322, 0.3025
turns shared sum: middle 1.589 ms, p99 with the wake, of 1.4125, 1.6855, 1.589
turns kept-8bad00de calls against base: not judged, a void run (base round 3: status 1, FAIL)
turns kept-8bad00de plain against base: not judged, a void run (base round 3: status 1, FAIL)
turns kept-8bad00de sum against base: not judged, a void run (base round 3: status 1, FAIL)
turns kept-2bfafbb6 calls against kept-8bad00de: middle 0.9205 against the base's worst 1.7875 ms, p99 with the wake, lower is better: not worse
turns kept-2bfafbb6 calls against kept-8bad00de: each run beats each of the base's: yes
turns kept-2bfafbb6 plain against kept-8bad00de: middle 0.2555 against the base's worst 0.2755 ms, p99 with the wake, lower is better: not worse
turns kept-2bfafbb6 plain against kept-8bad00de: each run beats each of the base's: no
turns kept-2bfafbb6 plain against kept-8bad00de, p50: middle 0.074 against the base's highest 0.0965 ms with the wake: no higher
turns kept-2bfafbb6 sum against kept-8bad00de: middle 1.382 against the base's worst 2.083 ms, p99 with the wake, lower is better: not worse
turns kept-2bfafbb6 sum against kept-8bad00de: each run beats each of the base's: no
turns shared calls against kept-2bfafbb6: middle 0.9445 against the base's worst 0.959 ms, p99 with the wake, lower is better: not worse
turns shared calls against kept-2bfafbb6: each run beats each of the base's: no
turns shared plain against kept-2bfafbb6: middle 0.3025 against the base's worst 0.3125 ms, p99 with the wake, lower is better: not worse
turns shared plain against kept-2bfafbb6: each run beats each of the base's: no
turns shared plain against kept-2bfafbb6, p50: middle 0.099 against the base's highest 0.099 ms with the wake: no higher
turns shared sum against kept-2bfafbb6: middle 1.589 against the base's worst 1.3835 ms, p99 with the wake, lower is better: worse
turns shared sum against kept-2bfafbb6: each run beats each of the base's: no
turns base calls: the wake counted, pooled over 2 runs: p99 1.3680 ms; not judged, a void run
turns base plain: the wake counted, pooled over 3 runs: p99 0.2145 ms; not judged, a void run
turns base sum: the wake counted, pooled over 2 runs: p99 1.5795 ms; not judged, a void run
turns kept-2bfafbb6 calls: the wake counted, pooled over 3 runs: p99 0.9160 ms, over 0.3 ms, a miss
turns kept-2bfafbb6 plain: the wake counted, pooled over 3 runs: p99 0.2540 ms, within 0.3 ms
turns kept-2bfafbb6 sum: the wake counted, pooled over 3 runs: p99 1.3125 ms, over 0.3 ms, a miss
turns kept-8bad00de calls: the wake counted, pooled over 3 runs: p99 1.4805 ms, over 0.3 ms, a miss
turns kept-8bad00de plain: the wake counted, pooled over 3 runs: p99 0.2485 ms, within 0.3 ms
turns kept-8bad00de sum: the wake counted, pooled over 3 runs: p99 1.5675 ms, over 0.3 ms, a miss
turns shared calls: the wake counted, pooled over 3 runs: p99 0.9755 ms, over 0.3 ms, a miss
turns shared plain: the wake counted, pooled over 3 runs: p99 0.2680 ms, within 0.3 ms
turns shared sum: the wake counted, pooled over 3 runs: p99 1.6055 ms, over 0.3 ms, a miss
turns base: void runs: round 3: status 1, FAIL
```

### PERF-08

```
turns: perf08, 3 rounds of: base kept-8bad00de kept-2bfafbb6 shared
turns base round 1: 9456; build: kept, commit 5c6475fb75722fab2aeeb3b72a5b982f7fc80787, profile release; load the tree's; kernel threads shared
turns base round 2: 2823; build: kept, commit 5c6475fb75722fab2aeeb3b72a5b982f7fc80787, profile release; load the tree's; kernel threads shared
turns base round 3: 2658; build: kept, commit 5c6475fb75722fab2aeeb3b72a5b982f7fc80787, profile release; load the tree's; kernel threads shared
turns kept-8bad00de round 1: 6590; build: kept, commit 8bad00de46dc292ce21b3ff3d2cc2deffedf3e9a, profile release; load the tree's; kernel threads shared
turns kept-8bad00de round 2: 2229; build: kept, commit 8bad00de46dc292ce21b3ff3d2cc2deffedf3e9a, profile release; load the tree's; kernel threads shared
turns kept-8bad00de round 3: 1881; build: kept, commit 8bad00de46dc292ce21b3ff3d2cc2deffedf3e9a, profile release; load the tree's; kernel threads shared
turns kept-2bfafbb6 round 1: 2808; build: kept, commit 2bfafbb6b3216bfbd00e69887192f82c44daf5bd, profile release; load the tree's; kernel threads shared
turns kept-2bfafbb6 round 2: 2696; build: kept, commit 2bfafbb6b3216bfbd00e69887192f82c44daf5bd, profile release; load the tree's; kernel threads shared
turns kept-2bfafbb6 round 3: 2821; build: kept, commit 2bfafbb6b3216bfbd00e69887192f82c44daf5bd, profile release; load the tree's; kernel threads shared
turns shared round 1: 2799; build: the tree's, profile release; kernel threads shared
turns shared round 2: 1909; build: the tree's, profile release; kernel threads shared
turns shared round 3: 2820; build: the tree's, profile release; kernel threads shared
turns base: middle 2823 us, p99, of 9456, 2823, 2658
turns kept-2bfafbb6: middle 2808 us, p99, of 2808, 2696, 2821
turns kept-8bad00de: middle 2229 us, p99, of 6590, 2229, 1881
turns shared: middle 2799 us, p99, of 2799, 1909, 2820
turns kept-8bad00de against base: middle 2229 against the base's worst 9456 us, p99, lower is better: not worse
turns kept-8bad00de against base: each run beats each of the base's: no
turns kept-8bad00de against base, p50: middle 1210 against the base's highest 4207 us: no higher
turns kept-2bfafbb6 against kept-8bad00de: middle 2808 against the base's worst 6590 us, p99, lower is better: not worse
turns kept-2bfafbb6 against kept-8bad00de: each run beats each of the base's: no
turns kept-2bfafbb6 against kept-8bad00de, p50: middle 1198 against the base's highest 4202 us: no higher
turns shared against kept-2bfafbb6: middle 2799 against the base's worst 2821 us, p99, lower is better: not worse
turns shared against kept-2bfafbb6: each run beats each of the base's: no
turns shared against kept-2bfafbb6, p50: middle 1200 against the base's highest 1212 us: no higher
```

### PERF-09

```
turns: perf09, 3 rounds of: base kept-8bad00de kept-2bfafbb6 shared
turns base round 1: 392016; build: kept, commit 5c6475fb75722fab2aeeb3b72a5b982f7fc80787, profile release; load the tree's; kernel threads shared
turns base round 2: 420920; build: kept, commit 5c6475fb75722fab2aeeb3b72a5b982f7fc80787, profile release; load the tree's; kernel threads shared
turns base round 3: 403091; build: kept, commit 5c6475fb75722fab2aeeb3b72a5b982f7fc80787, profile release; load the tree's; kernel threads shared
turns kept-8bad00de round 1: 416408; build: kept, commit 8bad00de46dc292ce21b3ff3d2cc2deffedf3e9a, profile release; load the tree's; kernel threads shared
turns kept-8bad00de round 2: 410424; build: kept, commit 8bad00de46dc292ce21b3ff3d2cc2deffedf3e9a, profile release; load the tree's; kernel threads shared
turns kept-8bad00de round 3: 418844; build: kept, commit 8bad00de46dc292ce21b3ff3d2cc2deffedf3e9a, profile release; load the tree's; kernel threads shared
turns kept-2bfafbb6 round 1: 417513; build: kept, commit 2bfafbb6b3216bfbd00e69887192f82c44daf5bd, profile release; load the tree's; kernel threads shared
turns kept-2bfafbb6 round 2: 420633; build: kept, commit 2bfafbb6b3216bfbd00e69887192f82c44daf5bd, profile release; load the tree's; kernel threads shared
turns kept-2bfafbb6 round 3: 413351; build: kept, commit 2bfafbb6b3216bfbd00e69887192f82c44daf5bd, profile release; load the tree's; kernel threads shared
turns shared round 1: 412189; build: the tree's, profile release; kernel threads shared
turns shared round 2: 408190; build: the tree's, profile release; kernel threads shared
turns shared round 3: 421173; build: the tree's, profile release; kernel threads shared
turns base: middle 403091 writes a second, of 392016, 420920, 403091
turns kept-2bfafbb6: middle 417513 writes a second, of 417513, 420633, 413351
turns kept-8bad00de: middle 416408 writes a second, of 416408, 410424, 418844
turns shared: middle 412189 writes a second, of 412189, 408190, 421173
turns kept-8bad00de against base: middle 416408 against the base's worst 392016 writes a second, higher is better: not worse
turns kept-8bad00de against base: each run beats each of the base's: no
turns kept-2bfafbb6 against kept-8bad00de: middle 417513 against the base's worst 410424 writes a second, higher is better: not worse
turns kept-2bfafbb6 against kept-8bad00de: each run beats each of the base's: no
turns shared against kept-2bfafbb6: middle 412189 against the base's worst 413351 writes a second, higher is better: worse
turns shared against kept-2bfafbb6: each run beats each of the base's: no
```

### PERF-11

```
turns: perf11, 3 rounds of: base kept-8bad00de kept-2bfafbb6 shared
turns base round 1: 620691 (beside: 25.72); build: kept, commit 5c6475fb75722fab2aeeb3b72a5b982f7fc80787, profile release; load the tree's; kernel threads shared
turns base round 2: 611556 (beside: 23.40); build: kept, commit 5c6475fb75722fab2aeeb3b72a5b982f7fc80787, profile release; load the tree's; kernel threads shared
turns base round 3: 610380 (beside: 23.09); build: kept, commit 5c6475fb75722fab2aeeb3b72a5b982f7fc80787, profile release; load the tree's; kernel threads shared
turns kept-8bad00de round 1: 701351 (beside: 22.72); build: kept, commit 8bad00de46dc292ce21b3ff3d2cc2deffedf3e9a, profile release; load the tree's; kernel threads shared
turns kept-8bad00de round 2: 695677 (beside: 22.55); build: kept, commit 8bad00de46dc292ce21b3ff3d2cc2deffedf3e9a, profile release; load the tree's; kernel threads shared
turns kept-8bad00de round 3: 695149 (beside: 22.71); build: kept, commit 8bad00de46dc292ce21b3ff3d2cc2deffedf3e9a, profile release; load the tree's; kernel threads shared
turns kept-2bfafbb6 round 1: 758380 (beside: 22.88); build: kept, commit 2bfafbb6b3216bfbd00e69887192f82c44daf5bd, profile release; load the tree's; kernel threads shared
turns kept-2bfafbb6 round 2: 758176 (beside: 22.76); build: kept, commit 2bfafbb6b3216bfbd00e69887192f82c44daf5bd, profile release; load the tree's; kernel threads shared
turns kept-2bfafbb6 round 3: 762188 (beside: 22.67); build: kept, commit 2bfafbb6b3216bfbd00e69887192f82c44daf5bd, profile release; load the tree's; kernel threads shared
turns shared round 1: 837694 (beside: 23.08); build: the tree's, profile release; kernel threads shared
turns shared round 2: 825934 (beside: 22.04); build: the tree's, profile release; kernel threads shared
turns shared round 3: 843209 (beside: 22.80); build: the tree's, profile release; kernel threads shared
turns base: middle 611556 a core-second, of 620691, 611556, 610380
turns kept-2bfafbb6: middle 758380 a core-second, of 758380, 758176, 762188
turns kept-8bad00de: middle 695677 a core-second, of 701351, 695677, 695149
turns shared: middle 837694 a core-second, of 837694, 825934, 843209
turns kept-8bad00de against base: middle 695677 against the base's worst 610380 a core-second, higher is better: not worse
turns kept-8bad00de against base: each run beats each of the base's: yes
turns kept-2bfafbb6 against kept-8bad00de: middle 758380 against the base's worst 695149 a core-second, higher is better: not worse
turns kept-2bfafbb6 against kept-8bad00de: each run beats each of the base's: yes
turns shared against kept-2bfafbb6: middle 837694 against the base's worst 758176 a core-second, higher is better: not worse
turns shared against kept-2bfafbb6: each run beats each of the base's: yes
```

## The wait before a delivery (after part 2)

PERF-11 with server 2's link threads holding a client link's deliveries up to a wait after its last write (`wait=` in µs), each wait in turn, three rounds, each run after the idle check. A delivery's age is the watcher's clock less its writer time, from second 3 on, so up to a tick (5 ms) over the real one at every wait. Recorded for the owner's pick of a default, never judged.

| Run | Wait | A core-second | Writes a batch | Age p50 | p99 | most | Says |
|---|---|---|---|---|---|---|---|
| 1 | 0 µs | 838394 | 23.15 | 7 | 12 | 18 | under its bar |
| 2 | 0 µs | 842098 | 22.68 | 7 | 12 | 17 | under its bar |
| 3 | 0 µs | 843073 | 23.07 | 8 | 13 | 23 | under its bar |
| 1 | 2000 µs | 974989 | 22.24 | 9 | 14 | 19 | under its bar |
| 2 | 2000 µs | 975749 | 22.28 | 8 | 13 | 19 | under its bar |
| 3 | 2000 µs | 984613 | 22.18 | 8 | 13 | 19 | under its bar |
| 1 | 5000 µs | 1158368 | 21.83 | 10 | 16 | 22 | under its bar |
| 2 | 5000 µs | 1154120 | 20.87 | 10 | 16 | 22 | under its bar |
| 3 | 5000 µs | 1140869 | 21.72 | 10 | 16 | 23 | under its bar |

- 0 µs: middle 842098 a core-second; age p50 7 ms, p99 12 ms (each the middle of three)
- 2000 µs: middle 975749 a core-second; age p50 8 ms, p99 13 ms (each the middle of three)
- 5000 µs: middle 1154120 a core-second; age p50 10 ms, p99 16 ms (each the middle of three)

