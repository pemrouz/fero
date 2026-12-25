## The cut round against de6849f6, the commit before it (after part 2)

Each series by `perf/pins/turns.sh`: three rounds of `base` and `shared` in turn, each run after the idle check, against the base as `turns.py` reads it. A cut is kept by the page's rule. Recorded beside each pin's own bar.

### P4's batch line

```
turns: addon:p4-real, 3 rounds of: base shared
turns base round 1: plain 0.821, calls 1.2605, sum 1.7635; build: kept, commit de6849f6ef57205c59c83d0050a547f328a391be, profile release; load and the TypeScript the tree's; kernel threads shared
turns base round 2: plain 0.968, calls 1.175, sum 1.8555; build: kept, commit de6849f6ef57205c59c83d0050a547f328a391be, profile release; load and the TypeScript the tree's; kernel threads shared
turns base round 3: plain 0.8235, calls 1.295, sum 1.827; build: kept, commit de6849f6ef57205c59c83d0050a547f328a391be, profile release; load and the TypeScript the tree's; kernel threads shared
turns shared round 1: plain 0.3005, calls 0.913, sum 1.0325; build: the tree's, profile release; kernel threads shared
turns shared round 2: plain 0.3295, calls 0.8535, sum 1.029; build: the tree's, profile release; kernel threads shared
turns shared round 3: plain 0.2215, calls 0.8725, sum 1.4855; build: the tree's, profile release; kernel threads shared
turns base calls: middle 1.2605 ms, p99 with the wake, of 1.2605, 1.175, 1.295
turns base plain: middle 0.8235 ms, p99 with the wake, of 0.821, 0.968, 0.8235
turns base sum: middle 1.827 ms, p99 with the wake, of 1.7635, 1.8555, 1.827
turns shared calls: middle 0.8725 ms, p99 with the wake, of 0.913, 0.8535, 0.8725
turns shared plain: middle 0.3005 ms, p99 with the wake, of 0.3005, 0.3295, 0.2215
turns shared sum: middle 1.0325 ms, p99 with the wake, of 1.0325, 1.029, 1.4855
turns shared calls against base: middle 0.8725 against the base's worst 1.295 ms, p99 with the wake, lower is better: not worse
turns shared calls against base: each run beats each of the base's: yes
turns shared plain against base: middle 0.3005 against the base's worst 0.968 ms, p99 with the wake, lower is better: not worse
turns shared plain against base: each run beats each of the base's: yes
turns shared plain against base, p50: middle 0.094 against the base's highest 0.158 ms with the wake: no higher
turns shared sum against base: middle 1.0325 against the base's worst 1.8555 ms, p99 with the wake, lower is better: not worse
turns shared sum against base: each run beats each of the base's: yes
turns base calls: the wake counted, pooled over 3 runs: p99 1.2320 ms, over 0.3 ms, a miss
turns base plain: the wake counted, pooled over 3 runs: p99 0.8435 ms, over 0.3 ms, a miss
turns base sum: the wake counted, pooled over 3 runs: p99 1.7995 ms, over 0.3 ms, a miss
turns shared calls: the wake counted, pooled over 3 runs: p99 0.8800 ms, over 0.3 ms, a miss
turns shared plain: the wake counted, pooled over 3 runs: p99 0.2810 ms, within 0.3 ms
turns shared sum: the wake counted, pooled over 3 runs: p99 1.2630 ms, over 0.3 ms, a miss
```

### PERF-08

```
turns: perf08, 3 rounds of: base shared
turns base round 1: 4207; build: kept, commit de6849f6ef57205c59c83d0050a547f328a391be, profile release; load the tree's; kernel threads shared
turns base round 2: 1933; build: kept, commit de6849f6ef57205c59c83d0050a547f328a391be, profile release; load the tree's; kernel threads shared
turns base round 3: 2875; build: kept, commit de6849f6ef57205c59c83d0050a547f328a391be, profile release; load the tree's; kernel threads shared
turns shared round 1: 1947; build: the tree's, profile release; kernel threads shared
turns shared round 2: 2865; build: the tree's, profile release; kernel threads shared
turns shared round 3: 1916; build: the tree's, profile release; kernel threads shared
turns base: middle 2875 us, p99, of 4207, 1933, 2875
turns shared: middle 1947 us, p99, of 1947, 2865, 1916
turns shared against base: middle 1947 against the base's worst 4207 us, p99, lower is better: not worse
turns shared against base: each run beats each of the base's: no
turns shared against base, p50: middle 1222 against the base's highest 1235 us: no higher
```

### PERF-09

```
turns: perf09, 3 rounds of: base shared
turns base round 1: 353103; build: kept, commit de6849f6ef57205c59c83d0050a547f328a391be, profile release; load the tree's; kernel threads shared
turns base round 2: 410411; build: kept, commit de6849f6ef57205c59c83d0050a547f328a391be, profile release; load the tree's; kernel threads shared
turns base round 3: 235635; build: kept, commit de6849f6ef57205c59c83d0050a547f328a391be, profile release; load the tree's; kernel threads shared; void: a block
turns shared round 1: 419036; build: the tree's, profile release; kernel threads shared
turns shared round 2: 338051; build: the tree's, profile release; kernel threads shared; void: a block
turns shared round 3: 359672; build: the tree's, profile release; kernel threads shared
turns base: middle 353103 writes a second, of 353103, 410411, 235635
turns shared: middle 359672 writes a second, of 419036, 338051, 359672
turns shared against base: not judged, a void run (shared round 2: a block; base round 3: a block)
turns base: void runs: round 3: a block
turns shared: void runs: round 2: a block
```

### PERF-11

```
turns: perf11, 3 rounds of: base shared
turns base round 1: 648763 (beside: 24.93); build: kept, commit de6849f6ef57205c59c83d0050a547f328a391be, profile release; load the tree's; kernel threads shared
turns base round 2: 671302 (beside: 36.01); build: kept, commit de6849f6ef57205c59c83d0050a547f328a391be, profile release; load the tree's; kernel threads shared
turns base round 3: 640022 (beside: 24.56); build: kept, commit de6849f6ef57205c59c83d0050a547f328a391be, profile release; load the tree's; kernel threads shared
turns shared round 1: 616524 (beside: 23.76); build: the tree's, profile release; kernel threads shared
turns shared round 2: 611276 (beside: 23.64); build: the tree's, profile release; kernel threads shared
turns shared round 3: 614795 (beside: 23.80); build: the tree's, profile release; kernel threads shared
turns base: middle 648763 a core-second, of 648763, 671302, 640022
turns shared: middle 614795 a core-second, of 616524, 611276, 614795
turns shared against base: middle 614795 against the base's worst 640022 a core-second, higher is better: worse
turns shared against base: each run beats each of the base's: no
```

