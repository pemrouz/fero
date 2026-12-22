# Mutants of RowMark

Made by `models/tools/mutants.py` (decision V5-62; REQUIREMENTS DEV-03, counted by DEV-10 (c) and (d)). `mutants.json` beside this file holds every run, with its TLC line.

- Model: `RowMark.tla`
- Bounds, in the order run: `main` (102203 states), `cut` (138889 states), `long-main` (92318 states), `long-cut` (120086 states), `long` (482395 states)
- A run that passes 10 times the model's states on its bound, with nothing broken, is unbounded. Limit: 300 s a run. TLC workers: 1. TLC 2026.12.16.022133.

**ok: caught 109 of 109 (100.0 %), bar 85 %; flips and swaps 10 of 10 (100.0 %).** Rules 99, made 109, equivalent 0, frame-dead 0. A rule's own drop is caught by construction, so the bar is read on the whole, and the flips and swaps are also given apart.

| kind | made | frame-dead | equivalent | scored | caught | ill-formed | unbounded | timeout | tlc-failed | survived | caught of scored |
|---|---|---|---|---|---|---|---|---|---|---|---|
| drops (guards and updates) | 99 | 0 | 0 | 99 | 99 | 0 | 0 | 0 | 0 | 0 | 100.0 % |
| flips and swaps | 10 | 0 | 0 | 10 | 10 | 0 | 0 | 0 | 0 | 0 | 100.0 % |
| **all** | 109 | 0 | 0 | 109 | 109 | 0 | 0 | 0 | 0 | 0 | 100.0 % |

Not the score: with ill-formed and unbounded counted as caught, 109 of 109.

## The sites and the ablation

Each guard and update dropped alone. A site is a rule only if a property then fails.

| site | line | kind | text | tag | drop | caught by, or the check |
|---|---|---|---|---|---|---|
| s001 | 193 | guard | `kpc = "idle"` | live | **rule** | main: MemBound |
| s002 | 194 | guard | `nedit < MaxEdit` | env | env: not mutated |  |
| s003 | 195 | guard | `p \notin LongP` | env | env: not mutated |  |
| s004 | 196 | guard | `mark[p] < wo` | live | **rule** | main: MemBound |
| s005 | 197 | update | `buf' = [buf EXCEPT ![nb + 1] = buf[ptr[p]]]` | live | **rule** | main: MainReadRight |
| s006 | 198 | update | `ent' = [ent EXCEPT ![ne + 1] = [pl \|-> p, w \|-> wo, om \|-> mark[p], nx \|-> head[p], b \|...` | live | **rule** | main: MemBound |
| s007 | 199 | update | `lb' = lb \cup {nb + 1}` | env | env: not mutated |  |
| s008 | 200 | update | `le' = le \cup {ne + 1}` | env | env: not mutated |  |
| s009 | 201 | update | `nb' = nb + 1` | env | env: not mutated |  |
| s010 | 202 | update | `ne' = ne + 1` | env | env: not mutated |  |
| s011 | 203 | update | `kpc' = "head"` | live | **rule** | main: MemBound |
| s012 | 204 | update | `kp' = p` | live | ill-formed | main: Error: Evaluating invariant KernelGoes failed. Attempted to apply function: <<1, 2>> to argument 0, which is not in the domain of the function. |
| s013 | 205 | update | `kf' = TRUE` | live | survived | main: 102203 states each; only in the model 51442 states, 113340 steps; only in the mutant 51442 states, 113340 steps |
| s014 | 206 | update | `nedit' = nedit + 1` | env | env: not mutated |  |
| s015 | 212 | guard | `kpc = "idle"` | live | **rule** | long-main: MemBound |
| s016 | 213 | guard | `nedit < MaxEdit` | env | env: not mutated |  |
| s017 | 214 | guard | `p \in LongP` | env | env: not mutated |  |
| s018 | 215 | guard | `mark[p] < wo` | live | **rule** | long-main: MemBound |
| s019 | 216 | update | `ent' = [ent EXCEPT ![ne + 1] = [pl \|-> p, w \|-> wo, om \|-> mark[p], nx \|-> head[p], b \|...` | live | **rule** | long-main: MemBound |
| s020 | 217 | update | `le' = le \cup {ne + 1}` | env | env: not mutated |  |
| s021 | 218 | update | `ne' = ne + 1` | env | env: not mutated |  |
| s022 | 219 | update | `kpc' = "head"` | live | **rule** | long-main: MemBound |
| s023 | 220 | update | `kp' = p` | live | ill-formed | long-main: Error: Evaluating invariant KernelGoes failed. Attempted to apply function: <<1, 2>> to argument 0, which is not in the domain of the function. |
| s024 | 221 | update | `kf' = TRUE` | live | **rule** | long-main: MainReadRight |
| s025 | 222 | update | `nedit' = nedit + 1` | env | env: not mutated |  |
| s026 | 227 | guard | `kpc = "idle"` | live | **rule** | main: MainReadRight |
| s027 | 228 | guard | `nedit < MaxEdit` | env | env: not mutated |  |
| s028 | 229 | guard | `mark[p] >= wo` | live | **rule** | main: MainReadRight |
| s029 | 230 | update | `kpc' = "cut"` | live | **rule** | main: NoStuck |
| s030 | 231 | update | `kp' = p` | live | ill-formed | main: Error: Evaluating invariant KernelGoes failed. Attempted to apply function: <<1, 2>> to argument 0, which is not in the domain of the function. |
| s031 | 232 | update | `kf' = FALSE` | live | equivalent | main: same graph (102203 states, 203612 steps); cut: same graph (138889 states, 299104 steps); long-main: same graph (92318 states, 184373 steps); long-cut: same graph (120086 states, 257805 steps); long: same graph (482395 states, 1325688 steps) |
| s032 | 233 | update | `nedit' = nedit + 1` | env | env: not mutated |  |
| s033 | 238 | guard | `kpc = "head"` | live | ill-formed | main: java.lang.RuntimeException : Attempted to apply function: <<FALSE, FALSE>> to argument 0, which is not in the domain of the function. |
| s034 | 239 | update | `head' = [head EXCEPT ![kp] = ne]` | live | **rule** | main: NoFreedTouch |
| s035 | 240 | update | `kpc' = AfterHead` | live | **rule** | main: KernelGoes |
| s036 | 245 | guard | `kpc = "mark"` | live | ill-formed | main: java.lang.RuntimeException : Attempted to apply function: <<FALSE, FALSE>> to argument 0, which is not in the domain of the function. |
| s037 | 246 | update | `mark' = [mark EXCEPT ![kp] = wo]` | live | **rule** | main: MemBound |
| s038 | 247 | update | `kpc' = AfterMark` | live | **rule** | main: KernelGoes |
| s039 | 248 | update | `kp' = KDone(kp, 0, AfterMark)` | env | env: not mutated |  |
| s040 | 249 | update | `kf' = KDone(kf, FALSE, AfterMark)` | env | env: not mutated |  |
| s041 | 250 | update | `kfin' = kfin + KEnd(AfterMark)` | env | env: not mutated |  |
| s042 | 256 | guard | `kpc = "cut"` | live | ill-formed | cut: java.lang.RuntimeException : Attempted to apply function: <<FALSE, FALSE>> to argument 0, which is not in the domain of the function. |
| s043 | 257 | guard | `cut = "open"` | live | **rule** | main: MemBound |
| s044 | 258 | guard | `~bit[kp]` | live | **rule** | cut: MemBound |
| s045 | 259 | update | `buf' = [buf EXCEPT ![nb + 1] = buf[ptr[kp]]]` | live | **rule** | cut: CutReadRight |
| s046 | 260 | update | `csav' = [csav EXCEPT ![kp] = nb + 1]` | live | **rule** | cut: MemBound |
| s047 | 261 | update | `lb' = lb \cup {nb + 1}` | env | env: not mutated |  |
| s048 | 262 | update | `nb' = nb + 1` | env | env: not mutated |  |
| s049 | 263 | update | `kpc' = AfterCSave` | live | **rule** | cut: MemBound |
| s050 | 267 | guard | `kpc = "cut"` | live | ill-formed | main: Error: Evaluating invariant KernelGoes failed. Attempted to apply function: <<FALSE, FALSE>> to argument 0, which is not in the domain of the function. |
| s051 | 268 | guard | `cut = "closed" \/ bit[kp]` | live | **rule** | cut: CutReadRight |
| s052 | 269 | update | `kpc' = EditStep` | live | **rule** | main: KernelGoes |
| s053 | 274 | guard | `kpc = "bit"` | live | ill-formed | main: Error: Evaluating invariant KernelGoes failed. Attempted to apply function: <<1, 2>> to argument 0, which is not in the domain of the function. |
| s054 | 275 | update | `bit' = [bit EXCEPT ![kp] = TRUE]` | live | **rule** | cut: MemBound |
| s055 | 276 | update | `kpc' = AfterBit` | live | **rule** | cut: KernelGoes |
| s056 | 277 | update | `kp' = KDone(kp, 0, AfterBit)` | env | env: not mutated |  |
| s057 | 278 | update | `kf' = KDone(kf, FALSE, AfterBit)` | env | env: not mutated |  |
| s058 | 279 | update | `kfin' = kfin + KEnd(AfterBit)` | env | env: not mutated |  |
| s059 | 284 | guard | `kpc = "w1"` | live | ill-formed | main: java.lang.RuntimeException : Attempted to apply function: <<1, 2>> to argument 0, which is not in the domain of the function. |
| s060 | 285 | update | `buf' = [buf EXCEPT ![ptr[kp]][1] = nedit]` | live | **rule** | main: MainReadRight |
| s061 | 286 | update | `kpc' = "w2"` | live | **rule** | main: KernelGoes |
| s062 | 290 | guard | `kpc = "w2"` | live | ill-formed | main: java.lang.RuntimeException : Attempted to apply function: <<1, 2>> to argument 0, which is not in the domain of the function. |
| s063 | 291 | update | `buf' = [buf EXCEPT ![ptr[kp]][2] = nedit]` | live | **rule** | main: MainReadRight |
| s064 | 292 | update | `val' = [val EXCEPT ![kp] = nedit]` | env | env: not mutated |  |
| s065 | 293 | update | `kpc' = AfterEdit` | live | ill-formed | main: Error: Evaluating invariant KernelGoes failed. Attempted to apply function: <<1, 2>> to argument 0, which is not in the domain of the function. |
| s066 | 294 | update | `kp' = KDone(kp, 0, AfterEdit)` | env | env: not mutated |  |
| s067 | 295 | update | `kf' = KDone(kf, FALSE, AfterEdit)` | env | env: not mutated |  |
| s068 | 296 | update | `kfin' = kfin + KEnd(AfterEdit)` | env | env: not mutated |  |
| s069 | 302 | guard | `kpc = "swap"` | live | **rule** | main: MemBound |
| s070 | 303 | update | `buf' = [buf EXCEPT ![nb + 1] = <<nedit, nedit>>]` | live | **rule** | long-main: MainReadRight |
| s071 | 304 | update | `ptr' = [ptr EXCEPT ![kp] = nb + 1]` | live | **rule** | long-main: MemBound |
| s072 | 305 | update | `lb' = lb \cup {nb + 1}` | env | env: not mutated |  |
| s073 | 306 | update | `nb' = nb + 1` | env | env: not mutated |  |
| s074 | 307 | update | `val' = [val EXCEPT ![kp] = nedit]` | env | env: not mutated |  |
| s075 | 308 | update | `kpc' = AfterEdit` | live | **rule** | long-main: MemBound |
| s076 | 309 | update | `kp' = KDone(kp, 0, AfterEdit)` | env | env: not mutated |  |
| s077 | 310 | update | `kf' = KDone(kf, FALSE, AfterEdit)` | env | env: not mutated |  |
| s078 | 311 | update | `kfin' = kfin + KEnd(AfterEdit)` | env | env: not mutated |  |
| s079 | 317 | guard | `kpc = "idle"` | live | **rule** | main: TwoCopies |
| s080 | 318 | guard | `wo < MaxWin` | env | env: not mutated |  |
| s081 | 319 | guard | `ks >= wo - 1` | live | **rule** | main: MemBound |
| s082 | 320 | update | `wo' = wo + 1` | live | **rule** | main: NoStuck |
| s083 | 321 | update | `cval' = val` | env | env: not mutated |  |
| s084 | 322 | update | `le' = le \ Early` | env | env: not mutated |  |
| s085 | 323 | update | `lb' = lb \ EarlyB` | env | env: not mutated |  |
| s086 | 330 | guard | `kpc = "idle"` | live | survived | main: 102203 states each; only in the model 0 states, 0 steps; only in the mutant 0 states, 18760 steps |
| s087 | 331 | guard | `ks < tk` | live | equivalent | main: same graph (102203 states, 203612 steps); cut: same graph (138889 states, 299104 steps); long-main: same graph (92318 states, 184373 steps); long-cut: same graph (120086 states, 257805 steps); long: same graph (482395 states, 1325688 steps) |
| s088 | 332 | update | `ks' = tk` | live | **rule** | main: NoStuck |
| s089 | 333 | update | `le' = le \ Gone` | live | **rule** | main: MemBound |
| s090 | 334 | update | `lb' = lb \ (GoneB \ held)` | live | **rule** | main: MemBound |
| s091 | 340 | guard | `kpc = "idle"` | live | **rule** | cut: CutReadRight |
| s092 | 341 | guard | `cut = "closed"` | live | equivalent | main: same graph (102203 states, 203612 steps); cut: same graph (138889 states, 299104 steps); long-main: same graph (92318 states, 184373 steps); long-cut: same graph (120086 states, 257805 steps); long: same graph (482395 states, 1325688 steps) |
| s093 | 342 | guard | `ncut < MaxCut` | env | env: not mutated |  |
| s094 | 343 | guard | `cpc = "idle"` | env | env: not mutated |  |
| s095 | 344 | update | `cut' = "open"` | live | **rule** | cut: CutReadRight |
| s096 | 345 | update | `held' = HeldAt` | live | **rule** | long-cut: NoFreedTouch |
| s097 | 346 | update | `cpc' = CutAt(1)` | env | env: not mutated |  |
| s098 | 347 | update | `ci' = 1` | env | env: not mutated |  |
| s099 | 348 | update | `ncut' = ncut + 1` | env | env: not mutated |  |
| s100 | 349 | update | `cutval' = val` | env | env: not mutated |  |
| s101 | 350 | update | `cn' = 0` | env | env: not mutated |  |
| s102 | 356 | guard | `kpc = "idle"` | live | **rule** | cut: MemBound |
| s103 | 357 | guard | `cut = "open"` | live | equivalent | main: same graph (102203 states, 203612 steps); cut: same graph (138889 states, 299104 steps); long-main: same graph (92318 states, 184373 steps); long-cut: same graph (120086 states, 257805 steps); long: same graph (482395 states, 1325688 steps) |
| s104 | 358 | guard | `cpc = "done"` | live | survived | main: same graph (102203 states, 203612 steps); cut: 138889 states, mutant 216035 |
| s105 | 359 | update | `cut' = "closed"` | live | **rule** | cut: NoStuck |
| s106 | 360 | update | `bit' = [p \in P \|-> FALSE]` | live | **rule** | cut: MemBound |
| s107 | 361 | update | `csav' = [p \in P \|-> 0]` | live | **rule** | cut: MemBound |
| s108 | 362 | update | `lb' = lb \ ({csav[p] : p \in P} \cup Dead(held))` | live | **rule** | cut: MemBound |
| s109 | 363 | update | `held' = {}` | live | **rule** | long-cut: MemBound |
| s110 | 364 | update | `cpc' = "idle"` | env | env: not mutated |  |
| s111 | 365 | update | `ci' = 0` | env | env: not mutated |  |
| s112 | 377 | guard | `mpc = "idle"` | live | **rule** | main: TwoCopies |
| s113 | 378 | guard | `tk < wo - 1` | live | equivalent | main: same graph (102203 states, 203612 steps); cut: same graph (138889 states, 299104 steps); long-main: same graph (92318 states, 184373 steps); long-cut: same graph (120086 states, 257805 steps); long: same graph (482395 states, 1325688 steps) |
| s114 | 379 | update | `tk' = wo - 1` | live | **rule** | main: MainReadRight |
| s115 | 380 | update | `tkval' = cval` | env | env: not mutated |  |
| s116 | 384 | guard | `mpc = "idle"` | live | **rule** | main: NoStuck |
| s117 | 385 | guard | `nread < MaxRead` | env | env: not mutated |  |
| s118 | 386 | guard | `mark[p] <= tk` | live | **rule** | main: MainReadRight |
| s119 | 387 | update | `mpc' = CopyAt(p)` | live | **rule** | main: NoStuck |
| s120 | 388 | update | `mp' = p` | live | ill-formed | main: Error: Evaluating invariant MainGoes failed. Attempted to apply function: <<0, 0>> to argument 0, which is not in the domain of the function. |
| s121 | 389 | update | `m1' = mark[p]` | live | **rule** | main: TwoCopies |
| s122 | 390 | update | `mo' = p` | live | **rule** | main: NoFreedTouch |
| s123 | 391 | update | `nread' = nread + 1` | env | env: not mutated |  |
| s124 | 395 | guard | `mpc = "idle"` | live | **rule** | main: NoStuck |
| s125 | 396 | guard | `nread < MaxRead` | env | env: not mutated |  |
| s126 | 397 | guard | `mark[p] > tk` | live | **rule** | main: NoFreedTouch |
| s127 | 398 | update | `mpc' = "head"` | live | **rule** | main: NoStuck |
| s128 | 399 | update | `mp' = p` | live | ill-formed | main: Error: Evaluating invariant MainGoes failed. Attempted to apply function: <<1, 0>> to argument 0, which is not in the domain of the function. |
| s129 | 400 | update | `nread' = nread + 1` | env | env: not mutated |  |
| s130 | 405 | guard | `mpc = "c0"` | live | ill-formed | main: java.lang.RuntimeException : Attempted to apply function: <<1, 2>> to argument 0, which is not in the domain of the function. |
| s131 | 406 | update | `mo' = ptr[mp]` | live | **rule** | long-main: NoFreedTouch |
| s132 | 407 | update | `mpc' = "c1"` | live | **rule** | long-main: MainGoes |
| s133 | 411 | guard | `mpc = "c1"` | live | ill-formed | main: java.lang.RuntimeException : Attempted to apply function: << <<0, 0>>, <<0, 0>>, <<0, 0>>, <<0, 0>>, <<0, 0>>, <<0, 0>>, <<0, 0>>, <<0, 0>> >> to argument 0, which is not in the domain of the funct... |
| s134 | 412 | update | `mw' = [mw EXCEPT ![1] = buf[mo][1]]` | live | **rule** | main: MainReadRight |
| s135 | 413 | update | `mpc' = "c2"` | live | **rule** | main: MainGoes |
| s136 | 417 | guard | `mpc = "c2"` | live | ill-formed | main: java.lang.RuntimeException : Attempted to apply function: << <<0, 0>>, <<0, 0>>, <<0, 0>>, <<0, 0>>, <<0, 0>>, <<0, 0>>, <<0, 0>>, <<0, 0>> >> to argument 0, which is not in the domain of the funct... |
| s137 | 418 | update | `mw' = [mw EXCEPT ![2] = buf[mo][2]]` | live | **rule** | main: MainReadRight |
| s138 | 419 | update | `mpc' = AfterCopy` | live | **rule** | main: MainGoes |
| s139 | 420 | update | `msrc' = "place"` | env | env: not mutated |  |
| s140 | 425 | guard | `mpc = "look2"` | live | ill-formed | main: java.lang.RuntimeException : Attempted to apply function: <<0, 0>> to argument 0, which is not in the domain of the function. |
| s141 | 426 | guard | `mark[mp] = m1` | live | **rule** | main: MainReadRight |
| s142 | 427 | update | `mpc' = "got"` | live | **rule** | main: MainGoes |
| s143 | 432 | guard | `mpc = "look2"` | live | ill-formed | main: java.lang.RuntimeException : Attempted to apply function: <<0, 0>> to argument 0, which is not in the domain of the function. |
| s144 | 433 | guard | `mark[mp] # m1` | live | **rule** | main: NoFreedTouch |
| s145 | 434 | update | `mpc' = "head"` | live | **rule** | main: MainGoes |
| s146 | 435 | update | `mlook' = TRUE` | env | env: not mutated |  |
| s147 | 440 | guard | `mpc = "head"` | live | ill-formed | main: java.lang.RuntimeException : Attempted to apply function: <<0, 0>> to argument 0, which is not in the domain of the function. |
| s148 | 441 | update | `ms' = head[mp]` | live | **rule** | main: NoFreedTouch |
| s149 | 442 | update | `mpc' = "entry"` | live | **rule** | main: MainGoes |
| s150 | 447 | guard | `mpc = "entry"` | live | ill-formed | main: java.lang.RuntimeException : Attempted to apply function: << [pl \|-> 0, w \|-> 0, om \|-> 0, nx \|-> 0, b \|-> 0], [pl \|-> 0, w \|-> 0, om \|-> 0, nx \|-> 0, b \|-> 0], [pl \|-> 0, w \|-> 0, om \|-> 0, nx \|->... |
| s151 | 448 | guard | `ent[ms].om > tk` | live | **rule** | main: NoFreedTouch |
| s152 | 449 | update | `ms' = ent[ms].nx` | live | **rule** | main: MainGoes |
| s153 | 454 | guard | `mpc = "entry"` | live | ill-formed | main: java.lang.RuntimeException : Attempted to apply function: << [pl \|-> 0, w \|-> 0, om \|-> 0, nx \|-> 0, b \|-> 0], [pl \|-> 0, w \|-> 0, om \|-> 0, nx \|-> 0, b \|-> 0], [pl \|-> 0, w \|-> 0, om \|-> 0, nx \|->... |
| s154 | 455 | guard | `ent[ms].om <= tk` | live | **rule** | main: MainReadRight |
| s155 | 456 | update | `mw' = buf[ent[ms].b]` | live | **rule** | main: MainReadRight |
| s156 | 457 | update | `mpc' = "got"` | live | **rule** | main: MainGoes |
| s157 | 458 | update | `msrc' = IF ent[ms].w < wo THEN "closed" ELSE "open"` | env | env: not mutated |  |
| s158 | 463 | guard | `mpc = "got"` | live | unbounded | main: 3012217 states generated, 1022030 distinct states found, 0 states left on queue. |
| s159 | 464 | update | `mpc' = "idle"` | live | ill-formed | main: Error: Evaluating invariant MainReadRight failed. Attempted to apply function: <<0, 0>> to argument 0, which is not in the domain of the function. |
| s160 | 465 | update | `mp' = 0` | env | env: not mutated |  |
| s161 | 466 | update | `m1' = 0` | env | env: not mutated |  |
| s162 | 467 | update | `mo' = 0` | env | env: not mutated |  |
| s163 | 468 | update | `ms' = 0` | env | env: not mutated |  |
| s164 | 469 | update | `mw' = <<0, 0>>` | env | env: not mutated |  |
| s165 | 470 | update | `msrc' = "none"` | env | env: not mutated |  |
| s166 | 471 | update | `mlook' = FALSE` | env | env: not mutated |  |
| s167 | 472 | update | `nfin' = nfin + 1` | env | env: not mutated |  |
| s168 | 481 | guard | `cpc = "c0"` | live | ill-formed | main: java.lang.RuntimeException : Attempted to apply function: <<1, 2>> to argument 0, which is not in the domain of the function. |
| s169 | 482 | update | `co' = ptr[ci]` | live | **rule** | long-cut: NoFreedTouch |
| s170 | 483 | update | `cpc' = AfterCPtr` | live | **rule** | long-cut: CutGoes |
| s171 | 487 | guard | `cpc = "look"` | live | ill-formed | main: java.lang.RuntimeException : Attempted to apply function: <<FALSE, FALSE>> to argument 0, which is not in the domain of the function. |
| s172 | 488 | guard | `bit[ci]` | live | **rule** | cut: NoFreedTouch |
| s173 | 489 | update | `cpc' = "saved"` | live | **rule** | cut: CutGoes |
| s174 | 493 | guard | `cpc = "look"` | live | ill-formed | main: java.lang.RuntimeException : Attempted to apply function: <<FALSE, FALSE>> to argument 0, which is not in the domain of the function. |
| s175 | 494 | guard | `~bit[ci]` | live | **rule** | long-cut: NoFreedTouch |
| s176 | 495 | update | `cpc' = CopyFrom(ci)` | live | **rule** | cut: CutGoes |
| s177 | 496 | update | `co' = CoAt` | live | **rule** | cut: NoFreedTouch |
| s178 | 500 | guard | `cpc = "c1"` | live | ill-formed | main: java.lang.RuntimeException : Attempted to apply function: << <<0, 0>>, <<0, 0>>, <<0, 0>>, <<0, 0>>, <<0, 0>>, <<0, 0>>, <<0, 0>>, <<0, 0>> >> to argument 0, which is not in the domain of the funct... |
| s179 | 501 | update | `cw' = [cw EXCEPT ![1] = buf[co][1]]` | live | **rule** | cut: CutReadRight |
| s180 | 502 | update | `cpc' = "c2"` | live | **rule** | cut: CutGoes |
| s181 | 506 | guard | `cpc = "c2"` | live | ill-formed | main: java.lang.RuntimeException : Attempted to apply function: << <<0, 0>>, <<0, 0>>, <<0, 0>>, <<0, 0>>, <<0, 0>>, <<0, 0>>, <<0, 0>>, <<0, 0>> >> to argument 0, which is not in the domain of the funct... |
| s182 | 507 | update | `cw' = [cw EXCEPT ![2] = buf[co][2]]` | live | **rule** | cut: CutReadRight |
| s183 | 508 | update | `cpc' = AfterCCopy` | live | **rule** | cut: CutGoes |
| s184 | 512 | guard | `cpc = "look2"` | live | ill-formed | main: java.lang.RuntimeException : Attempted to apply function: <<FALSE, FALSE>> to argument 0, which is not in the domain of the function. |
| s185 | 513 | guard | `~bit[ci]` | live | **rule** | cut: CutReadRight |
| s186 | 514 | update | `cpc' = "got"` | live | **rule** | cut: CutGoes |
| s187 | 518 | guard | `cpc = "look2"` | live | ill-formed | main: java.lang.RuntimeException : Attempted to apply function: <<FALSE, FALSE>> to argument 0, which is not in the domain of the function. |
| s188 | 519 | guard | `bit[ci]` | live | **rule** | cut: NoFreedTouch |
| s189 | 520 | update | `cpc' = "saved"` | live | **rule** | cut: CutGoes |
| s190 | 524 | guard | `cpc = "saved"` | live | ill-formed | main: java.lang.RuntimeException : Attempted to apply function: <<0, 0>> to argument 0, which is not in the domain of the function. |
| s191 | 525 | update | `cw' = buf[csav[ci]]` | live | **rule** | cut: CutReadRight |
| s192 | 526 | update | `cpc' = "got"` | live | **rule** | cut: CutGoes |
| s193 | 530 | guard | `cpc = "got"` | live | **rule** | main: CutWhole |
| s194 | 531 | guard | `ci < NP` | live | **rule** | cut: TypeOK |
| s195 | 532 | update | `ci' = ci + 1` | live | **rule** | cut: CutWhole |
| s196 | 533 | update | `cpc' = CutAt(ci + 1)` | live | **rule** | cut: CutReadRight |
| s197 | 534 | update | `co' = 0` | env | env: not mutated |  |
| s198 | 535 | update | `cw' = <<0, 0>>` | env | env: not mutated |  |
| s199 | 536 | update | `cn' = cn + 1` | env | env: not mutated |  |
| s200 | 540 | guard | `cpc = "got"` | live | **rule** | cut: CutWhole |
| s201 | 541 | guard | `ci >= NP` | live | **rule** | cut: CutWhole |
| s202 | 542 | update | `cpc' = "done"` | live | **rule** | cut: CutWhole |
| s203 | 543 | update | `co' = 0` | env | env: not mutated |  |
| s204 | 544 | update | `cw' = <<0, 0>>` | env | env: not mutated |  |
| s205 | 545 | update | `cn' = cn + 1` | env | env: not mutated |  |

## The mutants of the rules

| mutant | kind | line | change | class | caught by, or the check |
|---|---|---|---|---|---|
| s001.drop | drop-guard | 193 | drop: kpc = "idle" | caught | main: MemBound |
| s004.drop | drop-guard | 196 | drop: mark[p] < wo | caught | main: MemBound |
| s004.flip1 | flip | 196 | < to <= in: /\ mark[p] < wo | caught | main: MemBound |
| s005.drop | drop-update | 197 | drop: buf' = [buf EXCEPT ![nb + 1] = buf[ptr[p]]] | caught | main: MainReadRight |
| s006.drop | drop-update | 198 | drop: ent' = [ent EXCEPT ![ne + 1] = [pl \|-> p, w \|-> wo, om \|-> mark[p], nx \|-> head[p], b \|... | caught | main: MemBound |
| s011.drop | drop-update | 203 | drop: kpc' = "head" | caught | main: MemBound |
| s015.drop | drop-guard | 212 | drop: kpc = "idle" | caught | long-main: MemBound |
| s018.drop | drop-guard | 215 | drop: mark[p] < wo | caught | long-main: MemBound |
| s018.flip1 | flip | 215 | < to <= in: /\ mark[p] < wo | caught | long-main: MemBound |
| s019.drop | drop-update | 216 | drop: ent' = [ent EXCEPT ![ne + 1] = [pl \|-> p, w \|-> wo, om \|-> mark[p], nx \|-> head[p], b \|... | caught | long-main: MemBound |
| s022.drop | drop-update | 219 | drop: kpc' = "head" | caught | long-main: MemBound |
| s024.drop | drop-update | 221 | drop: kf' = TRUE | caught | long-main: MainReadRight |
| s026.drop | drop-guard | 227 | drop: kpc = "idle" | caught | main: MainReadRight |
| s028.drop | drop-guard | 229 | drop: mark[p] >= wo | caught | main: MainReadRight |
| s028.flip1 | flip | 229 | >= to > in: /\ mark[p] >= wo | caught | main: KernelGoes |
| s029.drop | drop-update | 230 | drop: kpc' = "cut" | caught | main: NoStuck |
| s034.drop | drop-update | 239 | drop: head' = [head EXCEPT ![kp] = ne] | caught | main: NoFreedTouch |
| s035.drop | drop-update | 240 | drop: kpc' = AfterHead | caught | main: KernelGoes |
| s037.drop | drop-update | 246 | drop: mark' = [mark EXCEPT ![kp] = wo] | caught | main: MemBound |
| s038.drop | drop-update | 247 | drop: kpc' = AfterMark | caught | main: KernelGoes |
| s043.drop | drop-guard | 257 | drop: cut = "open" | caught | main: MemBound |
| s044.drop | drop-guard | 258 | drop: ~bit[kp] | caught | cut: MemBound |
| s045.drop | drop-update | 259 | drop: buf' = [buf EXCEPT ![nb + 1] = buf[ptr[kp]]] | caught | cut: CutReadRight |
| s046.drop | drop-update | 260 | drop: csav' = [csav EXCEPT ![kp] = nb + 1] | caught | cut: MemBound |
| s049.drop | drop-update | 263 | drop: kpc' = AfterCSave | caught | cut: MemBound |
| s051.drop | drop-guard | 268 | drop: cut = "closed" \/ bit[kp] | caught | cut: CutReadRight |
| s052.drop | drop-update | 269 | drop: kpc' = EditStep | caught | main: KernelGoes |
| s054.drop | drop-update | 275 | drop: bit' = [bit EXCEPT ![kp] = TRUE] | caught | cut: MemBound |
| s055.drop | drop-update | 276 | drop: kpc' = AfterBit | caught | cut: KernelGoes |
| s060.drop | drop-update | 285 | drop: buf' = [buf EXCEPT ![ptr[kp]][1] = nedit] | caught | main: MainReadRight |
| s061.drop | drop-update | 286 | drop: kpc' = "w2" | caught | main: KernelGoes |
| s063.drop | drop-update | 291 | drop: buf' = [buf EXCEPT ![ptr[kp]][2] = nedit] | caught | main: MainReadRight |
| s069.drop | drop-guard | 302 | drop: kpc = "swap" | caught | main: MemBound |
| s070.drop | drop-update | 303 | drop: buf' = [buf EXCEPT ![nb + 1] = <<nedit, nedit>>] | caught | long-main: MainReadRight |
| s071.drop | drop-update | 304 | drop: ptr' = [ptr EXCEPT ![kp] = nb + 1] | caught | long-main: MemBound |
| s075.drop | drop-update | 308 | drop: kpc' = AfterEdit | caught | long-main: MemBound |
| s079.drop | drop-guard | 317 | drop: kpc = "idle" | caught | main: TwoCopies |
| s081.drop | drop-guard | 319 | drop: ks >= wo - 1 | caught | main: MemBound |
| s081.flip1 | flip | 319 | >= to > in: /\ ks >= wo - 1 | caught | main: NoStuck |
| s082.drop | drop-update | 320 | drop: wo' = wo + 1 | caught | main: NoStuck |
| s088.drop | drop-update | 332 | drop: ks' = tk | caught | main: NoStuck |
| s089.drop | drop-update | 333 | drop: le' = le \ Gone | caught | main: MemBound |
| s090.drop | drop-update | 334 | drop: lb' = lb \ (GoneB \ held) | caught | main: MemBound |
| s091.drop | drop-guard | 340 | drop: kpc = "idle" | caught | cut: CutReadRight |
| s095.drop | drop-update | 344 | drop: cut' = "open" | caught | cut: CutReadRight |
| s096.drop | drop-update | 345 | drop: held' = HeldAt | caught | long-cut: NoFreedTouch |
| s102.drop | drop-guard | 356 | drop: kpc = "idle" | caught | cut: MemBound |
| s105.drop | drop-update | 359 | drop: cut' = "closed" | caught | cut: NoStuck |
| s106.drop | drop-update | 360 | drop: bit' = [p \in P \|-> FALSE] | caught | cut: MemBound |
| s107.drop | drop-update | 361 | drop: csav' = [p \in P \|-> 0] | caught | cut: MemBound |
| s108.drop | drop-update | 362 | drop: lb' = lb \ ({csav[p] : p \in P} \cup Dead(held)) | caught | cut: MemBound |
| s109.drop | drop-update | 363 | drop: held' = {} | caught | long-cut: MemBound |
| s112.drop | drop-guard | 377 | drop: mpc = "idle" | caught | main: TwoCopies |
| s114.drop | drop-update | 379 | drop: tk' = wo - 1 | caught | main: MainReadRight |
| s116.drop | drop-guard | 384 | drop: mpc = "idle" | caught | main: NoStuck |
| s118.drop | drop-guard | 386 | drop: mark[p] <= tk | caught | main: MainReadRight |
| s118.flip1 | flip | 386 | <= to < in: /\ mark[p] <= tk | caught | main: MainGoes |
| s119.drop | drop-update | 387 | drop: mpc' = CopyAt(p) | caught | main: NoStuck |
| s121.drop | drop-update | 389 | drop: m1' = mark[p] | caught | main: TwoCopies |
| s122.drop | drop-update | 390 | drop: mo' = p | caught | main: NoFreedTouch |
| s124.drop | drop-guard | 395 | drop: mpc = "idle" | caught | main: NoStuck |
| s126.drop | drop-guard | 397 | drop: mark[p] > tk | caught | main: NoFreedTouch |
| s126.flip1 | flip | 397 | > to >= in: /\ mark[p] > tk | caught | main: NoFreedTouch |
| s127.drop | drop-update | 398 | drop: mpc' = "head" | caught | main: NoStuck |
| s131.drop | drop-update | 406 | drop: mo' = ptr[mp] | caught | long-main: NoFreedTouch |
| s132.drop | drop-update | 407 | drop: mpc' = "c1" | caught | long-main: MainGoes |
| s134.drop | drop-update | 412 | drop: mw' = [mw EXCEPT ![1] = buf[mo][1]] | caught | main: MainReadRight |
| s135.drop | drop-update | 413 | drop: mpc' = "c2" | caught | main: MainGoes |
| s137.drop | drop-update | 418 | drop: mw' = [mw EXCEPT ![2] = buf[mo][2]] | caught | main: MainReadRight |
| s138.drop | drop-update | 419 | drop: mpc' = AfterCopy | caught | main: MainGoes |
| s141.drop | drop-guard | 426 | drop: mark[mp] = m1 | caught | main: MainReadRight |
| s142.drop | drop-update | 427 | drop: mpc' = "got" | caught | main: MainGoes |
| s144.drop | drop-guard | 433 | drop: mark[mp] # m1 | caught | main: NoFreedTouch |
| s145.drop | drop-update | 434 | drop: mpc' = "head" | caught | main: MainGoes |
| s148.drop | drop-update | 441 | drop: ms' = head[mp] | caught | main: NoFreedTouch |
| s149.drop | drop-update | 442 | drop: mpc' = "entry" | caught | main: MainGoes |
| s151.drop | drop-guard | 448 | drop: ent[ms].om > tk | caught | main: NoFreedTouch |
| s151.flip1 | flip | 448 | > to >= in: /\ ent[ms].om > tk | caught | main: NoFreedTouch |
| s152.drop | drop-update | 449 | drop: ms' = ent[ms].nx | caught | main: MainGoes |
| s154.drop | drop-guard | 455 | drop: ent[ms].om <= tk | caught | main: MainReadRight |
| s154.flip1 | flip | 455 | <= to < in: /\ ent[ms].om <= tk | caught | main: MainGoes |
| s155.drop | drop-update | 456 | drop: mw' = buf[ent[ms].b] | caught | main: MainReadRight |
| s156.drop | drop-update | 457 | drop: mpc' = "got" | caught | main: MainGoes |
| s169.drop | drop-update | 482 | drop: co' = ptr[ci] | caught | long-cut: NoFreedTouch |
| s170.drop | drop-update | 483 | drop: cpc' = AfterCPtr | caught | long-cut: CutGoes |
| s172.drop | drop-guard | 488 | drop: bit[ci] | caught | cut: NoFreedTouch |
| s173.drop | drop-update | 489 | drop: cpc' = "saved" | caught | cut: CutGoes |
| s175.drop | drop-guard | 494 | drop: ~bit[ci] | caught | long-cut: NoFreedTouch |
| s176.drop | drop-update | 495 | drop: cpc' = CopyFrom(ci) | caught | cut: CutGoes |
| s177.drop | drop-update | 496 | drop: co' = CoAt | caught | cut: NoFreedTouch |
| s179.drop | drop-update | 501 | drop: cw' = [cw EXCEPT ![1] = buf[co][1]] | caught | cut: CutReadRight |
| s180.drop | drop-update | 502 | drop: cpc' = "c2" | caught | cut: CutGoes |
| s182.drop | drop-update | 507 | drop: cw' = [cw EXCEPT ![2] = buf[co][2]] | caught | cut: CutReadRight |
| s183.drop | drop-update | 508 | drop: cpc' = AfterCCopy | caught | cut: CutGoes |
| s185.drop | drop-guard | 513 | drop: ~bit[ci] | caught | cut: CutReadRight |
| s186.drop | drop-update | 514 | drop: cpc' = "got" | caught | cut: CutGoes |
| s188.drop | drop-guard | 519 | drop: bit[ci] | caught | cut: NoFreedTouch |
| s189.drop | drop-update | 520 | drop: cpc' = "saved" | caught | cut: CutGoes |
| s191.drop | drop-update | 525 | drop: cw' = buf[csav[ci]] | caught | cut: CutReadRight |
| s192.drop | drop-update | 526 | drop: cpc' = "got" | caught | cut: CutGoes |
| s193.drop | drop-guard | 530 | drop: cpc = "got" | caught | main: CutWhole |
| s194.drop | drop-guard | 531 | drop: ci < NP | caught | cut: TypeOK |
| s194.flip1 | flip | 531 | < to <= in: /\ ci < NP | caught | cut: TypeOK |
| s195.drop | drop-update | 532 | drop: ci' = ci + 1 | caught | cut: CutWhole |
| s196.drop | drop-update | 533 | drop: cpc' = CutAt(ci + 1) | caught | cut: CutReadRight |
| s200.drop | drop-guard | 540 | drop: cpc = "got" | caught | cut: CutWhole |
| s201.drop | drop-guard | 541 | drop: ci >= NP | caught | cut: CutWhole |
| s201.flip1 | flip | 541 | >= to > in: /\ ci >= NP | caught | cut: CutGoes |
| s202.drop | drop-update | 542 | drop: cpc' = "done" | caught | cut: CutWhole |
