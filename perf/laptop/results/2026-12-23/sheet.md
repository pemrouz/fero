## Shared kernel threads against the base (after part 2)

Each series by `perf/pins/turns.sh`: three rounds of `base` (the build before the kernel threads), `one` and `shared` in turn, each run after the idle check, each form against the base of its kind as `turns.py` reads it. Then the link threads and the spin as dials, by the page's rule. Where shared read worse than the base on PERF-11 or P4, both again on half the processors alone; then the time inside takes. Recorded beside each pin's own bar.

### PERF-08

```
turns: perf08, 3 rounds of: base one shared
turns base round 1: 3344; build: kept, commit 8c257c76d35614a367da7c62011d6e6378b5532d, profile release; load the tree's; kernel threads one (its node files name none)
turns base round 2: 3266; build: kept, commit 8c257c76d35614a367da7c62011d6e6378b5532d, profile release; load the tree's; kernel threads one (its node files name none)
turns base round 3: 3358; build: kept, commit 8c257c76d35614a367da7c62011d6e6378b5532d, profile release; load the tree's; kernel threads one (its node files name none)
turns one round 1: 3288; build: the tree's, profile release; kernel threads one
turns one round 2: 3223; build: the tree's, profile release; kernel threads one
turns one round 3: 3258; build: the tree's, profile release; kernel threads one
turns shared round 1: 2186; build: the tree's, profile release; kernel threads shared
turns shared round 2: 2316; build: the tree's, profile release; kernel threads shared
turns shared round 3: 3332; build: the tree's, profile release; kernel threads shared
turns base: middle 3344 us, p99, of 3344, 3266, 3358
turns one: middle 3258 us, p99, of 3288, 3223, 3258
turns shared: middle 2316 us, p99, of 2186, 2316, 3332
turns one against base: middle 3258 against the base's worst 3358 us, p99, lower is better: not worse
turns shared against base: middle 2316 against the base's worst 3358 us, p99, lower is better: not worse
```

### PERF-09

```
turns: perf09, 3 rounds of: base one shared
turns base round 1: 267001; build: kept, commit 8c257c76d35614a367da7c62011d6e6378b5532d, profile release; load the tree's; kernel threads one (its node files name none)
turns base round 2: 265248; build: kept, commit 8c257c76d35614a367da7c62011d6e6378b5532d, profile release; load the tree's; kernel threads one (its node files name none)
turns base round 3: 268563; build: kept, commit 8c257c76d35614a367da7c62011d6e6378b5532d, profile release; load the tree's; kernel threads one (its node files name none)
turns one round 1: 265523; build: the tree's, profile release; kernel threads one
turns one round 2: 264224; build: the tree's, profile release; kernel threads one
turns one round 3: 257772; build: the tree's, profile release; kernel threads one
turns shared round 1: 317036; build: the tree's, profile release; kernel threads shared
turns shared round 2: 313302; build: the tree's, profile release; kernel threads shared
turns shared round 3: 292025; build: the tree's, profile release; kernel threads shared
turns base: middle 267001 writes a second, of 267001, 265248, 268563
turns one: middle 264224 writes a second, of 265523, 264224, 257772
turns shared: middle 313302 writes a second, of 317036, 313302, 292025
turns one against base: middle 264224 against the base's worst 265248 writes a second, higher is better: worse
turns shared against base: middle 313302 against the base's worst 265248 writes a second, higher is better: not worse
```

### PERF-09 metered, and the work split

```
turns: perf09, 3 rounds of: base+meter one+meter shared+meter
turns base+meter round 1: 254681; build: kept, commit 8c257c76d35614a367da7c62011d6e6378b5532d, profile release; load the tree's; kernel threads one (its node files name none)
turns base+meter round 2: 261952; build: kept, commit 8c257c76d35614a367da7c62011d6e6378b5532d, profile release; load the tree's; kernel threads one (its node files name none)
turns base+meter round 3: 265593; build: kept, commit 8c257c76d35614a367da7c62011d6e6378b5532d, profile release; load the tree's; kernel threads one (its node files name none)
turns one+meter round 1: 260576; build: the tree's, profile release; kernel threads one
turns one+meter round 2: 265619; build: the tree's, profile release; kernel threads one
turns one+meter round 3: 251232; build: the tree's, profile release; kernel threads one
turns shared+meter round 1: 319622; build: the tree's, profile release; kernel threads shared
turns shared+meter round 2: 313843; build: the tree's, profile release; kernel threads shared
turns shared+meter round 3: 290636; build: the tree's, profile release; kernel threads shared
turns base+meter: middle 261952 writes a second, of 254681, 261952, 265593
turns one+meter: middle 260576 writes a second, of 260576, 265619, 251232
turns shared+meter: middle 313843 writes a second, of 319622, 313843, 290636
turns one+meter against base+meter: middle 260576 against the base's worst 254681 writes a second, higher is better: not worse
turns shared+meter against base+meter: middle 313843 against the base's worst 254681 writes a second, higher is better: not worse
split: 3 runs of one, 3 of shared
split server 0: one's kernel thread 2.58 us a write (middle of 2.58, 2.58, 2.62)
split server 0: (a) holds: thread 1 answers 50.0 % (middle of 49.9, 50.1, 50.0); thread 2 answers 50.0 % (middle of 50.1, 49.9, 50.0), within 35 to 65 %
split server 0: (b) misses: the busiest kernel thread 1.71 us a write, 66.3 % of one's, at most 60 % (middle of 1.71, 1.62, 1.79)
split server 0: (c) misses: the kernel threads summed 3.42 us a write, 1.33 times one's, at most 1.3 (middle of 3.42, 3.26, 3.59)
split server 1: one's kernel thread 3.80 us a write (middle of 3.80, 3.75, 3.95)
split server 1: (a) holds: thread 1 answers 50.2 % (middle of 49.7, 50.2, 50.3); thread 2 answers 49.8 % (middle of 50.3, 49.8, 49.7), within 35 to 65 %
split server 1: (b) misses: the busiest kernel thread 2.80 us a write, 73.6 % of one's, at most 60 % (middle of 2.80, 2.69, 3.05)
split server 1: (c) misses: the kernel threads summed 5.60 us a write, 1.47 times one's, at most 1.3 (middle of 5.60, 5.31, 6.02)
split server 2: one's kernel thread 2.58 us a write (middle of 2.58, 2.58, 2.60)
split server 2: (a) holds: thread 1 answers 49.9 % (middle of 49.9, 50.1, 49.9); thread 2 answers 50.1 % (middle of 50.1, 49.9, 50.1), within 35 to 65 %
split server 2: (b) misses: the busiest kernel thread 1.72 us a write, 66.5 % of one's, at most 60 % (middle of 1.72, 1.63, 1.79)
split server 2: (c) misses: the kernel threads summed 3.42 us a write, 1.33 times one's, at most 1.3 (middle of 3.42, 3.26, 3.59)
split beside, one: the box 36.2 % busy (middle of 3)
split beside, one: server 0 fero-journal: a core 5.8 %, on a processor 5.8 %, waiting 1.7 % (middle of 3)
split beside, one: server 0 fero-kernel-0: a core 69.3 %, on a processor 69.4 %, waiting 0.8 % (middle of 3)
split beside, one: server 0 link-0: a core 10.1 %, on a processor 10.1 %, waiting 3.9 % (middle of 3)
split beside, one: server 1 fero-journal: a core 7.4 %, on a processor 7.4 %, waiting 1.8 % (middle of 3)
split beside, one: server 1 fero-kernel-0: a core 99.5 %, on a processor 99.5 %, waiting 0.6 % (middle of 3)
split beside, one: server 1 fero-tape: a core 5.7 %, on a processor 5.7 %, waiting 1.8 % (middle of 3)
split beside, one: server 1 link-0: a core 28.1 %, on a processor 28.0 %, waiting 5.5 % (middle of 3)
split beside, one: server 1 link-1: a core 28.5 %, on a processor 28.5 %, waiting 5.6 % (middle of 3)
split beside, one: server 2 fero-journal: a core 5.8 %, on a processor 5.8 %, waiting 1.9 % (middle of 3)
split beside, one: server 2 fero-kernel-0: a core 69.4 %, on a processor 69.4 %, waiting 0.9 % (middle of 3)
split beside, one: server 2 link-1: a core 10.1 %, on a processor 10.0 %, waiting 3.9 % (middle of 3)
split beside, shared: the box 62.3 % busy (middle of 3)
split beside, shared: server 0 bare: a core 1.1 %, on a processor 1.1 %, waiting 1.4 % (middle of 3)
split beside, shared: server 0 fero-journal: a core 10.0 %, on a processor 10.0 %, waiting 6.1 % (middle of 3)
split beside, shared: server 0 fero-kernel-0: a core 0.7 %, on a processor 0.7 %, waiting 1.5 % (middle of 3)
split beside, shared: server 0 fero-kernel-1: a core 56.8 %, on a processor 56.9 %, waiting 3.9 % (middle of 3)
split beside, shared: server 0 fero-kernel-2: a core 55.2 %, on a processor 55.2 %, waiting 4.0 % (middle of 3)
split beside, shared: server 0 link-0: a core 13.1 %, on a processor 13.1 %, waiting 6.2 % (middle of 3)
split beside, shared: server 1 bare: a core 0.4 %, on a processor 0.4 %, waiting 1.1 % (middle of 3)
split beside, shared: server 1 fero-journal: a core 11.6 %, on a processor 11.6 %, waiting 6.5 % (middle of 3)
split beside, shared: server 1 fero-kernel-0: a core 0.7 %, on a processor 0.7 %, waiting 1.6 % (middle of 3)
split beside, shared: server 1 fero-kernel-1: a core 86.8 %, on a processor 86.8 %, waiting 1.8 % (middle of 3)
split beside, shared: server 1 fero-kernel-2: a core 89.1 %, on a processor 89.1 %, waiting 2.1 % (middle of 3)
split beside, shared: server 1 fero-tape: a core 13.9 %, on a processor 13.9 %, waiting 6.6 % (middle of 3)
split beside, shared: server 1 link-0: a core 54.6 %, on a processor 54.7 %, waiting 10.5 % (middle of 3)
split beside, shared: server 1 link-1: a core 54.1 %, on a processor 54.2 %, waiting 11.2 % (middle of 3)
split beside, shared: server 2 bare: a core 1.0 %, on a processor 1.1 %, waiting 1.4 % (middle of 3)
split beside, shared: server 2 fero-journal: a core 10.1 %, on a processor 10.1 %, waiting 5.9 % (middle of 3)
split beside, shared: server 2 fero-kernel-0: a core 0.7 %, on a processor 0.7 %, waiting 1.6 % (middle of 3)
split beside, shared: server 2 fero-kernel-1: a core 56.6 %, on a processor 56.6 %, waiting 3.7 % (middle of 3)
split beside, shared: server 2 fero-kernel-2: a core 55.6 %, on a processor 55.6 %, waiting 3.6 % (middle of 3)
split beside, shared: server 2 link-1: a core 13.1 %, on a processor 13.1 %, waiting 6.4 % (middle of 3)
```

### PERF-09's per-writer half

```
turns: perf09-writer, 3 rounds of: base one shared
turns base round 1: 258828; build: kept, commit 8c257c76d35614a367da7c62011d6e6378b5532d, profile release; load the tree's; kernel threads one (its node files name none)
turns base round 2: 261344; build: kept, commit 8c257c76d35614a367da7c62011d6e6378b5532d, profile release; load the tree's; kernel threads one (its node files name none)
turns base round 3: 259392; build: kept, commit 8c257c76d35614a367da7c62011d6e6378b5532d, profile release; load the tree's; kernel threads one (its node files name none)
turns one round 1: 260710; build: the tree's, profile release; kernel threads one
turns one round 2: 260659; build: the tree's, profile release; kernel threads one
turns one round 3: 260704; build: the tree's, profile release; kernel threads one
turns shared round 1: 277002; build: the tree's, profile release; kernel threads shared
turns shared round 2: 232776; build: the tree's, profile release; kernel threads shared
turns shared round 3: 286455; build: the tree's, profile release; kernel threads shared
turns base: middle 259392 writes a second, of 258828, 261344, 259392
turns one: middle 260704 writes a second, of 260710, 260659, 260704
turns shared: middle 277002 writes a second, of 277002, 232776, 286455
turns one against base: middle 260704 against the base's worst 258828 writes a second, higher is better: not worse
turns shared against base: middle 277002 against the base's worst 258828 writes a second, higher is better: not worse
```

### PERF-11

```
turns: perf11, 3 rounds of: base one shared
turns base round 1: 779244 (beside: 28.76); build: kept, commit 8c257c76d35614a367da7c62011d6e6378b5532d, profile release; load the tree's; kernel threads one (its node files name none)
turns base round 2: 744096 (beside: 25.47); build: kept, commit 8c257c76d35614a367da7c62011d6e6378b5532d, profile release; load the tree's; kernel threads one (its node files name none)
turns base round 3: 744887 (beside: 25.66); build: kept, commit 8c257c76d35614a367da7c62011d6e6378b5532d, profile release; load the tree's; kernel threads one (its node files name none)
turns one round 1: 920108 (beside: 26.13); build: the tree's, profile release; kernel threads one
turns one round 2: 938738 (beside: 26.10); build: the tree's, profile release; kernel threads one
turns one round 3: 923590 (beside: 25.71); build: the tree's, profile release; kernel threads one
turns shared round 1: 636840 (beside: 24.03); build: the tree's, profile release; kernel threads shared
turns shared round 2: 636724 (beside: 24.33); build: the tree's, profile release; kernel threads shared
turns shared round 3: 642570 (beside: 23.48); build: the tree's, profile release; kernel threads shared
turns base: middle 744887 a core-second, of 779244, 744096, 744887
turns one: middle 923590 a core-second, of 920108, 938738, 923590
turns shared: middle 636840 a core-second, of 636840, 636724, 642570
turns one against base: middle 923590 against the base's worst 744096 a core-second, higher is better: not worse
turns shared against base: middle 636840 against the base's worst 744096 a core-second, higher is better: worse
```

### P4's batch line

```
turns: addon:p4-real, 3 rounds of: base one shared
turns base round 1: plain 0.2225, calls 1.395, sum 1.2845; build: kept, commit 8c257c76d35614a367da7c62011d6e6378b5532d, profile release; load and the TypeScript the tree's; kernel threads one (its node files name none)
turns base round 2: plain 0.2185, calls 1.461, sum 1.0365; build: kept, commit 8c257c76d35614a367da7c62011d6e6378b5532d, profile release; load and the TypeScript the tree's; kernel threads one (its node files name none)
turns base round 3: plain 0.436, calls 1.4395, sum 1.019; build: kept, commit 8c257c76d35614a367da7c62011d6e6378b5532d, profile release; load and the TypeScript the tree's; kernel threads one (its node files name none)
turns one round 1: plain 0.1985, calls 1.4475, sum 1.2175; build: the tree's, profile release; kernel threads one
turns one round 2: plain 0.198, calls 1.377, sum 1.022; build: the tree's, profile release; kernel threads one
turns one round 3: plain 0.195, calls 1.4395, sum 1.002; build: the tree's, profile release; kernel threads one
turns shared round 1: plain 0.8675, calls 1.3205, sum 1.5545; build: the tree's, profile release; kernel threads shared
turns shared round 2: plain 0.654, calls 1.299, sum 1.3745; build: the tree's, profile release; kernel threads shared
turns shared round 3: plain 0.7185, calls 1.282, sum 1.6615; build: the tree's, profile release; kernel threads shared
turns base calls: middle 1.4395 ms, p99 with the wake, of 1.395, 1.461, 1.4395
turns base plain: middle 0.2225 ms, p99 with the wake, of 0.2225, 0.2185, 0.436
turns base sum: middle 1.0365 ms, p99 with the wake, of 1.2845, 1.0365, 1.019
turns one calls: middle 1.4395 ms, p99 with the wake, of 1.4475, 1.377, 1.4395
turns one plain: middle 0.198 ms, p99 with the wake, of 0.1985, 0.198, 0.195
turns one sum: middle 1.022 ms, p99 with the wake, of 1.2175, 1.022, 1.002
turns shared calls: middle 1.299 ms, p99 with the wake, of 1.3205, 1.299, 1.282
turns shared plain: middle 0.7185 ms, p99 with the wake, of 0.8675, 0.654, 0.7185
turns shared sum: middle 1.5545 ms, p99 with the wake, of 1.5545, 1.3745, 1.6615
turns one calls against base: middle 1.4395 against the base's worst 1.461 ms, p99 with the wake, lower is better: not worse
turns one plain against base: middle 0.198 against the base's worst 0.436 ms, p99 with the wake, lower is better: not worse
turns one sum against base: middle 1.022 against the base's worst 1.2845 ms, p99 with the wake, lower is better: not worse
turns shared calls against base: middle 1.299 against the base's worst 1.461 ms, p99 with the wake, lower is better: not worse
turns shared plain against base: middle 0.7185 against the base's worst 0.436 ms, p99 with the wake, lower is better: worse
turns shared sum against base: middle 1.5545 against the base's worst 1.2845 ms, p99 with the wake, lower is better: worse
turns base calls: the wake counted, pooled over 3 runs: p99 1.4355 ms, over 0.3 ms, a miss
turns base plain: the wake counted, pooled over 3 runs: p99 0.2670 ms, within 0.3 ms
turns base sum: the wake counted, pooled over 3 runs: p99 1.1370 ms, over 0.3 ms, a miss
turns one calls: the wake counted, pooled over 3 runs: p99 1.4150 ms, over 0.3 ms, a miss
turns one plain: the wake counted, pooled over 3 runs: p99 0.1970 ms, within 0.3 ms
turns one sum: the wake counted, pooled over 3 runs: p99 1.0955 ms, over 0.3 ms, a miss
turns shared calls: the wake counted, pooled over 3 runs: p99 1.3015 ms, over 0.3 ms, a miss
turns shared plain: the wake counted, pooled over 3 runs: p99 0.7385 ms, over 0.3 ms, a miss
turns shared sum: the wake counted, pooled over 3 runs: p99 1.5385 ms, over 0.3 ms, a miss
```

### The kernel step

```
turns: addon:kernel-step, 3 rounds of: base one shared
turns base round 1: pass 0.275, pictures 0.503; build: kept, commit 8c257c76d35614a367da7c62011d6e6378b5532d, profile release; load and the TypeScript the tree's; kernel threads one (its node files name none)
turns base round 2: pass 0.273, pictures 0.5055; build: kept, commit 8c257c76d35614a367da7c62011d6e6378b5532d, profile release; load and the TypeScript the tree's; kernel threads one (its node files name none)
turns base round 3: pass 0.2765, pictures 0.5085; build: kept, commit 8c257c76d35614a367da7c62011d6e6378b5532d, profile release; load and the TypeScript the tree's; kernel threads one (its node files name none)
turns one round 1: pass 0.3895, pictures 0.4975; build: the tree's, profile release; kernel threads one
turns one round 2: pass 0.2755, pictures 0.5565; build: the tree's, profile release; kernel threads one
turns one round 3: pass 0.2735, pictures 0.514; build: the tree's, profile release; kernel threads one
turns shared round 1: pass 0.297, pictures 0.3655; build: the tree's, profile release; kernel threads shared
turns shared round 2: pass 0.298, pictures 0.3745; build: the tree's, profile release; kernel threads shared
turns shared round 3: pass 0.298, pictures 0.3675; build: the tree's, profile release; kernel threads shared
turns base pass: middle 0.275 ms, the kernel step's p99, of 0.275, 0.273, 0.2765
turns base pictures: middle 0.5055 ms, the kernel step's p99, of 0.503, 0.5055, 0.5085
turns one pass: middle 0.2755 ms, the kernel step's p99, of 0.3895, 0.2755, 0.2735
turns one pictures: middle 0.514 ms, the kernel step's p99, of 0.4975, 0.5565, 0.514
turns shared pass: middle 0.298 ms, the kernel step's p99, of 0.297, 0.298, 0.298
turns shared pictures: middle 0.3675 ms, the kernel step's p99, of 0.3655, 0.3745, 0.3675
turns one pass against base: middle 0.2755 against the base's worst 0.2765 ms, the kernel step's p99, lower is better: not worse
turns one pictures against base: middle 0.514 against the base's worst 0.5085 ms, the kernel step's p99, lower is better: worse
turns shared pass against base: middle 0.298 against the base's worst 0.2765 ms, the kernel step's p99, lower is better: worse
turns shared pictures against base: middle 0.3675 against the base's worst 0.5085 ms, the kernel step's p99, lower is better: not worse
```

### PERF-11, the measured server on half the processors alone

```
turns: perf11, 3 rounds of: base+own shared+own
turns base+own round 1: 816673 (beside: 23.16); build: kept, commit 8c257c76d35614a367da7c62011d6e6378b5532d, profile release; load the tree's; kernel threads one (its node files name none); processors server 0 6-11, server 1 6-11, server 2 0-5
turns base+own round 2: 807574 (beside: 23.18); build: kept, commit 8c257c76d35614a367da7c62011d6e6378b5532d, profile release; load the tree's; kernel threads one (its node files name none); processors server 0 6-11, server 1 6-11, server 2 0-5
turns base+own round 3: 811791 (beside: 23.27); build: kept, commit 8c257c76d35614a367da7c62011d6e6378b5532d, profile release; load the tree's; kernel threads one (its node files name none); processors server 0 6-11, server 1 6-11, server 2 0-5
turns shared+own round 1: 695703 (beside: 21.80); build: the tree's, profile release; kernel threads shared; processors server 0 6-11, server 1 6-11, server 2 0-5
turns shared+own round 2: 674914 (beside: 22.40); build: the tree's, profile release; kernel threads shared; processors server 0 6-11, server 1 6-11, server 2 0-5
turns shared+own round 3: 670565 (beside: 22.51); build: the tree's, profile release; kernel threads shared; processors server 0 6-11, server 1 6-11, server 2 0-5
turns base+own: middle 811791 a core-second, of 816673, 807574, 811791
turns shared+own: middle 674914 a core-second, of 695703, 674914, 670565
turns shared+own against base+own: middle 674914 against the base's worst 807574 a core-second, higher is better: worse
```

### P4's batch line, server 1 on half the processors alone

```
turns: addon:p4-real, 3 rounds of: base+own shared+own
turns base+own round 1: plain 0.2195, calls 1.432, sum 1.255; build: kept, commit 8c257c76d35614a367da7c62011d6e6378b5532d, profile release; load and the TypeScript the tree's; kernel threads one (its node files name none); processors server 1 0-5
turns base+own round 2: plain 0.2285, calls 1.241, sum 1.8695; build: kept, commit 8c257c76d35614a367da7c62011d6e6378b5532d, profile release; load and the TypeScript the tree's; kernel threads one (its node files name none); processors server 1 0-5
turns base+own round 3: plain 0.273, calls 1.3815, sum 1.103; build: kept, commit 8c257c76d35614a367da7c62011d6e6378b5532d, profile release; load and the TypeScript the tree's; kernel threads one (its node files name none); processors server 1 0-5
turns shared+own round 1: plain 0.3825, calls 1.117, sum 1.3855; build: the tree's, profile release; kernel threads shared; processors server 1 0-5
turns shared+own round 2: plain 0.2325, calls 1.0045, sum 1.4615; build: the tree's, profile release; kernel threads shared; processors server 1 0-5
turns shared+own round 3: plain 0.3275, calls 1.091, sum 1.445; build: the tree's, profile release; kernel threads shared; processors server 1 0-5
turns base+own calls: middle 1.3815 ms, p99 with the wake, of 1.432, 1.241, 1.3815
turns base+own plain: middle 0.2285 ms, p99 with the wake, of 0.2195, 0.2285, 0.273
turns base+own sum: middle 1.255 ms, p99 with the wake, of 1.255, 1.8695, 1.103
turns shared+own calls: middle 1.091 ms, p99 with the wake, of 1.117, 1.0045, 1.091
turns shared+own plain: middle 0.3275 ms, p99 with the wake, of 0.3825, 0.2325, 0.3275
turns shared+own sum: middle 1.445 ms, p99 with the wake, of 1.3855, 1.4615, 1.445
turns shared+own calls against base+own: middle 1.091 against the base's worst 1.432 ms, p99 with the wake, lower is better: not worse
turns shared+own plain against base+own: middle 0.3275 against the base's worst 0.273 ms, p99 with the wake, lower is better: worse
turns shared+own sum against base+own: middle 1.445 against the base's worst 1.8695 ms, p99 with the wake, lower is better: not worse
turns base+own calls: the wake counted, pooled over 3 runs: p99 1.3455 ms, over 0.3 ms, a miss
turns base+own plain: the wake counted, pooled over 3 runs: p99 0.2390 ms, within 0.3 ms
turns base+own sum: the wake counted, pooled over 3 runs: p99 1.3020 ms, over 0.3 ms, a miss
turns shared+own calls: the wake counted, pooled over 3 runs: p99 1.0770 ms, over 0.3 ms, a miss
turns shared+own plain: the wake counted, pooled over 3 runs: p99 0.3170 ms, over 0.3 ms, a miss
turns shared+own sum: the wake counted, pooled over 3 runs: p99 1.4295 ms, over 0.3 ms, a miss
```

### The time inside takes

```
turns: addon:line, 3 rounds of: base one shared
turns base round 1: plain 33.7 (beside: p50 13.5 us p99 102.5 us); build: kept, commit 8c257c76d35614a367da7c62011d6e6378b5532d, profile release; load and the TypeScript the tree's; kernel threads one (its node files name none)
turns base round 2: plain 34.1 (beside: p50 13.5 us p99 110.0 us); build: kept, commit 8c257c76d35614a367da7c62011d6e6378b5532d, profile release; load and the TypeScript the tree's; kernel threads one (its node files name none)
turns base round 3: plain 33 (beside: p50 13.5 us p99 98.0 us); build: kept, commit 8c257c76d35614a367da7c62011d6e6378b5532d, profile release; load and the TypeScript the tree's; kernel threads one (its node files name none)
turns one round 1: plain 33.6 (beside: p50 14.5 us p99 90.0 us); build: the tree's, profile release; kernel threads one
turns one round 2: plain 34.2 (beside: p50 14.0 us p99 116.0 us); build: the tree's, profile release; kernel threads one
turns one round 3: plain 32.4 (beside: p50 13.5 us p99 96.5 us); build: the tree's, profile release; kernel threads one
turns shared round 1: plain 57.2 (beside: p50 29.5 us p99 659.5 us); build: the tree's, profile release; kernel threads shared
turns shared round 2: plain 59.6 (beside: p50 38.5 us p99 751.0 us); build: the tree's, profile release; kernel threads shared
turns shared round 3: plain 57.5 (beside: p50 30.0 us p99 570.5 us); build: the tree's, profile release; kernel threads shared
turns base plain: middle 33.7 % of the windows inside takes, of 33.7, 34.1, 33
turns one plain: middle 33.6 % of the windows inside takes, of 33.6, 34.2, 32.4
turns shared plain: middle 57.5 % of the windows inside takes, of 57.2, 59.6, 57.5
turns one plain against base: middle 33.6 against the base's worst 34.1 % of the windows inside takes, lower is better: not worse
turns shared plain against base: middle 57.5 against the base's worst 34.1 % of the windows inside takes, lower is better: worse
```

### The link threads, as a dial

```
dial threads; the code's value 2; 3 rounds; rows perf09 perf11
perf09, writes a second at server 1, higher is better:
  2 (the code's): 300425 321095 320625; median 320625
  1: - - 340177; median -
  4: 275818 297459 259685; median 275818
perf11, deliveries a core-second at server 2, higher is better:
  2 (the code's): 1172450 - 682442; median -; writes a batch 40.89 - 28.26 (recorded)
  1: 1084436 805895 1037457; median 1037457; writes a batch 26.97 19.59 24.77 (recorded)
  4: 1308135 - 812884; median -; writes a batch 43.82 - 28.94 (recorded)
void runs:
  threads=1 perf09 round 1: a block
  threads=code perf11 round 2: not a pass: the writer under 19000 a second
  threads=1 perf09 round 2: a block
  threads=4 perf11 round 2: not a pass: the writer under 19000 a second
verdict: threads stays 2: a void run voids the reading, and no run is made again
```

### The kernel thread's spin and the wake's window, as a dial

```
dial spin; the code's value spin 50 wake 500; 3 rounds; rows p4-real perf08 perf11
p4-real, ms, the p99 of a window with the wake at server 1, lower is better:
  spin 50 wake 500 (the code's): 0.755 0.6985 0.754; median 0.754; p50 0.088 0.0865 0.087, median 0.087
  none (spin 0 wake 0): 0.643 0.596 0.5705; median 0.596; p50 0.153 0.158 0.1545, median 0.1545
  long (spin 500 wake 500): 0.6025 0.599 0.4535; median 0.599; p50 0.093 0.092 0.092, median 0.092
perf08, us, the p99 of a write at server 1, lower is better:
  spin 50 wake 500 (the code's): 2858 4046 4253; median 4046; p50 1216 1224 1227, median 1224
  none (spin 0 wake 0): 2842 5044 2853; median 2853; p50 1211 1220 1213, median 1213
  long (spin 500 wake 500): 3086 4303 3118; median 3118; p50 1217 1216 1211, median 1216
perf11, deliveries a core-second at server 2, higher is better:
  spin 50 wake 500 (the code's): 635449 626889 638763; median 635449; writes a batch 23.62 24.16 24.02 (recorded)
  none (spin 0 wake 0): 787235 1065519 789629; median 789629; writes a batch 21.98 31.07 22.70 (recorded)
  long (spin 500 wake 500): 524625 517743 527703; median 524625; writes a batch 24.96 25.20 24.49 (recorded)
spin=none does not pass: its median p50 is above the code's highest on p4-real
spin=long does not pass
verdict: spin stays spin 50 wake 500
```

