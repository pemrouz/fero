## The disk round against 42460e72, its base (after part 2)

Each series by `perf/pins/turns.sh`: three rounds of the base and each design's form in turn (C and C with refill as the base's dials, A as its own build, A and C as A's with C's dials), each run after the idle check, each against the base. A design is kept by the round's rule. Recorded beside each pin's own bar.

### P4's batch line

```
turns: addon:p4-real, 3 rounds of: base kept-c kept-a
turns base round 1: plain 0.2785, calls 0.9725, sum 1.3135; build: kept, commit 42460e72d09547044fe7650e7893352ed6190792, profile release; load and the TypeScript the tree's; kernel threads shared
turns base round 2: plain 0.2445, calls 0.9775, sum 1.1705; build: kept, commit 42460e72d09547044fe7650e7893352ed6190792, profile release; load and the TypeScript the tree's; kernel threads shared
turns base round 3: plain 0.2485, calls 0.905, sum 1.5665; build: kept, commit 42460e72d09547044fe7650e7893352ed6190792, profile release; load and the TypeScript the tree's; kernel threads shared
turns kept-c round 1: plain 0.159, calls 0.625, sum 1.041; build: kept, commit 42460e72d09547044fe7650e7893352ed6190792, profile release; load and the TypeScript the tree's; dials first=24; kernel threads shared
turns kept-c round 2: plain 0.1655, calls 0.613, sum 1.0715; build: kept, commit 42460e72d09547044fe7650e7893352ed6190792, profile release; load and the TypeScript the tree's; dials first=24; kernel threads shared
turns kept-c round 3: plain 0.167, calls 0.638, sum 1.059; build: kept, commit 42460e72d09547044fe7650e7893352ed6190792, profile release; load and the TypeScript the tree's; dials first=24; kernel threads shared
turns kept-a round 1: plain 0.245, calls 1.0245, sum 1.394; build: kept, commit 8f555bb8ca29735a3eaa6a09999c45c2d44d16af, profile release; load and the TypeScript the tree's; kernel threads shared
turns kept-a round 2: plain 0.252, calls 1.1285, sum 1.24; build: kept, commit 8f555bb8ca29735a3eaa6a09999c45c2d44d16af, profile release; load and the TypeScript the tree's; kernel threads shared
turns kept-a round 3: plain 0.2535, calls 0.9185, sum 1.4885; build: kept, commit 8f555bb8ca29735a3eaa6a09999c45c2d44d16af, profile release; load and the TypeScript the tree's; kernel threads shared
turns base calls: middle 0.9725 ms, p99 with the wake, of 0.9725, 0.9775, 0.905
turns base plain: middle 0.2485 ms, p99 with the wake, of 0.2785, 0.2445, 0.2485
turns base sum: middle 1.3135 ms, p99 with the wake, of 1.3135, 1.1705, 1.5665
turns kept-a calls: middle 1.0245 ms, p99 with the wake, of 1.0245, 1.1285, 0.9185
turns kept-a plain: middle 0.252 ms, p99 with the wake, of 0.245, 0.252, 0.2535
turns kept-a sum: middle 1.394 ms, p99 with the wake, of 1.394, 1.24, 1.4885
turns kept-c calls: middle 0.625 ms, p99 with the wake, of 0.625, 0.613, 0.638
turns kept-c plain: middle 0.1655 ms, p99 with the wake, of 0.159, 0.1655, 0.167
turns kept-c sum: middle 1.059 ms, p99 with the wake, of 1.041, 1.0715, 1.059
turns kept-c calls against base: middle 0.625 against the base's worst 0.9775 ms, p99 with the wake, lower is better: not worse
turns kept-c calls against base: each run beats each of the base's: yes
turns kept-c plain against base: middle 0.1655 against the base's worst 0.2785 ms, p99 with the wake, lower is better: not worse
turns kept-c plain against base: each run beats each of the base's: yes
turns kept-c plain against base, p50: middle 0.046 against the base's highest 0.0675 ms with the wake: no higher
turns kept-c sum against base: middle 1.059 against the base's worst 1.5665 ms, p99 with the wake, lower is better: not worse
turns kept-c sum against base: each run beats each of the base's: yes
turns kept-a calls against base: middle 1.0245 against the base's worst 0.9775 ms, p99 with the wake, lower is better: worse
turns kept-a calls against base: each run beats each of the base's: no
turns kept-a plain against base: middle 0.252 against the base's worst 0.2785 ms, p99 with the wake, lower is better: not worse
turns kept-a plain against base: each run beats each of the base's: no
turns kept-a plain against base, p50: middle 0.0645 against the base's highest 0.0675 ms with the wake: no higher
turns kept-a sum against base: middle 1.394 against the base's worst 1.5665 ms, p99 with the wake, lower is better: not worse
turns kept-a sum against base: each run beats each of the base's: no
turns base calls: the wake counted, pooled over 3 runs: p99 0.9470 ms, over 0.3 ms, a miss
turns base plain: the wake counted, pooled over 3 runs: p99 0.2600 ms, within 0.3 ms
turns base sum: the wake counted, pooled over 3 runs: p99 1.3605 ms, over 0.3 ms, a miss
turns kept-a calls: the wake counted, pooled over 3 runs: p99 1.0385 ms, over 0.3 ms, a miss
turns kept-a plain: the wake counted, pooled over 3 runs: p99 0.2500 ms, within 0.3 ms
turns kept-a sum: the wake counted, pooled over 3 runs: p99 1.3725 ms, over 0.3 ms, a miss
turns kept-c calls: the wake counted, pooled over 3 runs: p99 0.6255 ms, over 0.3 ms, a miss
turns kept-c plain: the wake counted, pooled over 3 runs: p99 0.1635 ms, within 0.3 ms
turns kept-c sum: the wake counted, pooled over 3 runs: p99 1.0565 ms, over 0.3 ms, a miss
```

### PERF-08

```
turns: perf08, 3 rounds of: base kept-c kept-a
turns base round 1: 4074; build: kept, commit 42460e72d09547044fe7650e7893352ed6190792, profile release; load the tree's; kernel threads shared
turns base round 2: 1898; build: kept, commit 42460e72d09547044fe7650e7893352ed6190792, profile release; load the tree's; kernel threads shared
turns base round 3: 1916; build: kept, commit 42460e72d09547044fe7650e7893352ed6190792, profile release; load the tree's; kernel threads shared
turns kept-c round 1: 3057; build: kept, commit 42460e72d09547044fe7650e7893352ed6190792, profile release; load the tree's; dials first=24; kernel threads shared
turns kept-c round 2: 4214; build: kept, commit 42460e72d09547044fe7650e7893352ed6190792, profile release; load the tree's; dials first=24; kernel threads shared
turns kept-c round 3: 1636; build: kept, commit 42460e72d09547044fe7650e7893352ed6190792, profile release; load the tree's; dials first=24; kernel threads shared
turns kept-a round 1: 4389; build: kept, commit 8f555bb8ca29735a3eaa6a09999c45c2d44d16af, profile release; load the tree's; kernel threads shared
turns kept-a round 2: 4228; build: kept, commit 8f555bb8ca29735a3eaa6a09999c45c2d44d16af, profile release; load the tree's; kernel threads shared
turns kept-a round 3: 1985; build: kept, commit 8f555bb8ca29735a3eaa6a09999c45c2d44d16af, profile release; load the tree's; kernel threads shared
turns base: middle 1916 us, p99, of 4074, 1898, 1916
turns kept-a: middle 4228 us, p99, of 4389, 4228, 1985
turns kept-c: middle 3057 us, p99, of 3057, 4214, 1636
turns kept-c against base: middle 3057 against the base's worst 4074 us, p99, lower is better: not worse
turns kept-c against base: each run beats each of the base's: no
turns kept-c against base, p50: middle 1209 against the base's highest 1199 us: higher
turns kept-a against base: middle 4228 against the base's worst 4074 us, p99, lower is better: worse
turns kept-a against base: each run beats each of the base's: no
turns kept-a against base, p50: middle 1204 against the base's highest 1199 us: higher
```

### PERF-09

```
turns: perf09, 3 rounds of: base kept-c kept-refill kept-a kept-ac
turns base round 1: 324148; build: kept, commit 42460e72d09547044fe7650e7893352ed6190792, profile release; load the tree's; kernel threads shared
turns base round 2: 401046; build: kept, commit 42460e72d09547044fe7650e7893352ed6190792, profile release; load the tree's; kernel threads shared
turns base round 3: 409685; build: kept, commit 42460e72d09547044fe7650e7893352ed6190792, profile release; load the tree's; kernel threads shared
turns kept-c round 1: 409359; build: kept, commit 42460e72d09547044fe7650e7893352ed6190792, profile release; load the tree's; dials first=24; kernel threads shared
turns kept-c round 2: 420291; build: kept, commit 42460e72d09547044fe7650e7893352ed6190792, profile release; load the tree's; dials first=24; kernel threads shared
turns kept-c round 3: 414147; build: kept, commit 42460e72d09547044fe7650e7893352ed6190792, profile release; load the tree's; dials first=24; kernel threads shared
turns kept-refill round 1: 413166; build: kept, commit 42460e72d09547044fe7650e7893352ed6190792, profile release; load the tree's; dials written=4,first=4; kernel threads shared
turns kept-refill round 2: 400934; build: kept, commit 42460e72d09547044fe7650e7893352ed6190792, profile release; load the tree's; dials written=4,first=4; kernel threads shared
turns kept-refill round 3: 399235; build: kept, commit 42460e72d09547044fe7650e7893352ed6190792, profile release; load the tree's; dials written=4,first=4; kernel threads shared
turns kept-a round 1: 445096; build: kept, commit 8f555bb8ca29735a3eaa6a09999c45c2d44d16af, profile release; load the tree's; kernel threads shared
turns kept-a round 2: 453647; build: kept, commit 8f555bb8ca29735a3eaa6a09999c45c2d44d16af, profile release; load the tree's; kernel threads shared
turns kept-a round 3: 443996; build: kept, commit 8f555bb8ca29735a3eaa6a09999c45c2d44d16af, profile release; load the tree's; kernel threads shared
turns kept-ac round 1: 332333; build: kept, commit 8f555bb8ca29735a3eaa6a09999c45c2d44d16af, profile release; load the tree's; dials first=24; kernel threads shared
turns kept-ac round 2: 450681; build: kept, commit 8f555bb8ca29735a3eaa6a09999c45c2d44d16af, profile release; load the tree's; dials first=24; kernel threads shared
turns kept-ac round 3: 443888; build: kept, commit 8f555bb8ca29735a3eaa6a09999c45c2d44d16af, profile release; load the tree's; dials first=24; kernel threads shared
turns base: middle 401046 writes a second, of 324148, 401046, 409685
turns kept-a: middle 445096 writes a second, of 445096, 453647, 443996
turns kept-ac: middle 443888 writes a second, of 332333, 450681, 443888
turns kept-c: middle 414147 writes a second, of 409359, 420291, 414147
turns kept-refill: middle 400934 writes a second, of 413166, 400934, 399235
turns kept-c against base: middle 414147 against the base's worst 324148 writes a second, higher is better: not worse
turns kept-c against base: each run beats each of the base's: no
turns kept-refill against base: middle 400934 against the base's worst 324148 writes a second, higher is better: not worse
turns kept-refill against base: each run beats each of the base's: no
turns kept-a against base: middle 445096 against the base's worst 324148 writes a second, higher is better: not worse
turns kept-a against base: each run beats each of the base's: yes
turns kept-ac against base: middle 443888 against the base's worst 324148 writes a second, higher is better: not worse
turns kept-ac against base: each run beats each of the base's: no
```

### PERF-11

```
turns: perf11, 3 rounds of: base kept-c kept-a
turns base round 1: 1124084 (beside: 22.18); build: kept, commit 42460e72d09547044fe7650e7893352ed6190792, profile release; load the tree's; kernel threads shared
turns base round 2: 1132720 (beside: 21.57); build: kept, commit 42460e72d09547044fe7650e7893352ed6190792, profile release; load the tree's; kernel threads shared
turns base round 3: 1140656 (beside: 21.82); build: kept, commit 42460e72d09547044fe7650e7893352ed6190792, profile release; load the tree's; kernel threads shared
turns kept-c round 1: 726005 (beside: 7.79); build: kept, commit 42460e72d09547044fe7650e7893352ed6190792, profile release; load the tree's; dials first=24; kernel threads shared
turns kept-c round 2: 715566 (beside: 7.76); build: kept, commit 42460e72d09547044fe7650e7893352ed6190792, profile release; load the tree's; dials first=24; kernel threads shared
turns kept-c round 3: 730675 (beside: 7.89); build: kept, commit 42460e72d09547044fe7650e7893352ed6190792, profile release; load the tree's; dials first=24; kernel threads shared
turns kept-a round 1: 1138122 (beside: 21.47); build: kept, commit 8f555bb8ca29735a3eaa6a09999c45c2d44d16af, profile release; load the tree's; kernel threads shared
turns kept-a round 2: 1126727 (beside: 21.40); build: kept, commit 8f555bb8ca29735a3eaa6a09999c45c2d44d16af, profile release; load the tree's; kernel threads shared
turns kept-a round 3: 1137041 (beside: 21.50); build: kept, commit 8f555bb8ca29735a3eaa6a09999c45c2d44d16af, profile release; load the tree's; kernel threads shared
turns base: middle 1132720 a core-second, of 1124084, 1132720, 1140656
turns kept-a: middle 1137041 a core-second, of 1138122, 1126727, 1137041
turns kept-c: middle 726005 a core-second, of 726005, 715566, 730675
turns kept-c against base: middle 726005 against the base's worst 1124084 a core-second, higher is better: worse
turns kept-c against base: each run beats each of the base's: no
turns kept-a against base: middle 1137041 against the base's worst 1124084 a core-second, higher is better: not worse
turns kept-a against base: each run beats each of the base's: no
```

### The stand-in

| Form | Tape MB/s | Journal MB/s, each round | Flush p50 ms | Flush p99 ms | Tape written MB/s | Segments trimmed |
|---|---|---|---|---|---|---|
| written | 70 | 69.5, 62.3, 55.0 | 5.37, 5.57, 7.19 | 27.06, 8.50, 11.65 | 70, 70, 70 | 0, 0, 0 |
| written | 140 | 63.0, 51.1, 57.0 | 3.77, 6.97, 5.35 | 58.27, 85.49, 76.38 | 140, 140, 140 | 0, 0, 0 |
| both | 70 | 68.5, 67.4, 78.3 | 10.48, 10.71, 7.87 | 43.80, 32.98, 17.62 | 70, 70, 70 | 0, 0, 0 |
| both | 140 | 59.9, 62.3, 67.8 | 10.50, 10.33, 7.68 | 144.41, 129.18, 114.42 | 140, 140, 140 | 0, 0, 0 |
| through | 70 | 63.2, 76.6, 70.3 | 11.25, 10.75, 10.97 | 55.50, 31.30, 51.03 | 70, 70, 70 | 0, 0, 0 |
| through | 140 | 62.3, 61.6, 74.5 | 8.14, 10.67, 7.69 | 139.96, 128.72, 99.30 | 140, 140, 140 | 0, 0, 0 |

D on top of C, both: fail (against written, both at 70)
D on top of C, both: fail (against written, both at 140)
D on top of C, through: fail (against written, both at 70)
D on top of C, through: fail (against written, both at 140)

