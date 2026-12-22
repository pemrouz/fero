# Mutants of HealFound-home

Made by `models/tools/mutants.py` (decision V5-62; REQUIREMENTS DEV-03, counted by DEV-10 (c) and (d)). `mutants.json` beside this file holds every run, with its TLC line.

- Model: `HealFound.tla`
- Bounds, in the order run: `home-hint1` (6276 states), `home-crash` (50213 states), `home-small` (73344 states), `home-join` (85728 states), `home-picks` (188988 states)
- A run that passes 10 times the model's states on its bound, with nothing broken, is unbounded. Limit: 1800 s a run. TLC workers: 1. TLC 2026.12.16.022133.

**ok: caught 81 of 82 (98.8 %), bar 85 %; flips and swaps 5 of 6 (83.3 %).** Rules 76, made 87, equivalent 0, frame-dead 5. A rule's own drop is caught by construction, so the bar is read on the whole, and the flips and swaps are also given apart.

| kind | made | frame-dead | equivalent | scored | caught | ill-formed | unbounded | timeout | tlc-failed | survived | caught of scored |
|---|---|---|---|---|---|---|---|---|---|---|---|
| drops (guards and updates) | 80 | 4 | 0 | 76 | 76 | 0 | 0 | 0 | 0 | 0 | 100.0 % |
| flips and swaps | 7 | 1 | 0 | 6 | 5 | 0 | 0 | 0 | 0 | 1 | 83.3 % |
| **all** | 87 | 5 | 0 | 82 | 81 | 0 | 0 | 0 | 0 | 1 | 98.8 % |

Not the score: with ill-formed and unbounded counted as caught, 81 of 82.

## The sites and the ablation

Each guard and update dropped alone. A site is a rule only if a property then fails.

| site | line | kind | text | tag | drop | caught by, or the check |
|---|---|---|---|---|---|---|
| s001 | 196 | guard | `Up(m)` | env | env: not mutated |  |
| s002 | 197 | guard | `OneBox(m)` | live | **rule** | home-crash: OneId |
| s003 | 198 | guard | `disk[m].k = "none"` | live | **rule** | home-hint1: PlacedHold |
| s004 | 199 | update | `disk' = [disk EXCEPT ![m] = [k \|-> "cand", v \|-> m]]` | live | **rule** | home-hint1: Settles |
| s005 | 204 | guard | `Up(m)` | env | env: not mutated |  |
| s006 | 205 | guard | `disk[m].k = "cand"` | live | **rule** | home-crash: OneId |
| s007 | 206 | guard | `store[Box(m)] = 0` | live | **rule** | home-hint1: OneId |
| s008 | 207 | update | `store' = [store EXCEPT ![Box(m)] = disk[m].v]` | live | **rule** | home-hint1: Settles |
| s009 | 216 | guard | `Up(m)` | env | env: not mutated |  |
| s010 | 217 | guard | `disk[m].k = "cand"` | live | **rule** | home-hint1: OneLog |
| s011 | 218 | guard | `store[Box(m)] = disk[m].v` | live | **rule** | home-hint1: OneId |
| s012 | 219 | update | `disk' = [disk EXCEPT ![m] = [k \|-> "id", v \|-> disk[m].v]]` | live | **rule** | home-hint1: PlacedHold |
| s013 | 220 | update | `voters' = [voters EXCEPT ![0] = {m}]` | live | **rule** | home-hint1: LeadVoter |
| s014 | 221 | update | `lead' = [lead EXCEPT ![0] = m]` | live | **rule** | home-hint1: HomeFirst |
| s015 | 222 | update | `place' = [place EXCEPT ![0] = <<m>>]` | live | **rule** | home-hint1: HomeFirst |
| s016 | 223 | update | `holds' = [holds EXCEPT ![m] = {0}]` | live | survived | home-hint1: 6276 states each; only in the model 6208 states, 18302 steps; only in the mutant 6208 states, 18302 steps |
| s017 | 224 | update | `table' = TRUE` | live | **rule** | home-hint1: HomeFirst |
| s018 | 225 | update | `opened' = [opened EXCEPT ![0] = ~SlotRule]` | live | **rule** | home-hint1: Rest |
| s019 | 226 | update | `rec' = [g \in Groups \|-> [fv \|-> m, p \|-> 0]]` | live | **rule** | home-hint1: HomeFirst |
| s020 | 227 | update | `made' = [made EXCEPT ![0] = @ + 1]` | env | env: not mutated |  |
| s021 | 233 | guard | `Up(m)` | env | env: not mutated |  |
| s022 | 234 | guard | `disk[m].k = "cand"` | live | survived | home-hint1: 6276 states each; only in the model 0 states, 0 steps; only in the mutant 0 states, 786 steps |
| s023 | 235 | guard | `store[Box(m)] # 0` | live | **rule** | home-hint1: OneId |
| s024 | 236 | guard | `store[Box(m)] # disk[m].v` | live | **rule** | home-hint1: Rest |
| s025 | 237 | update | `disk' = [disk EXCEPT ![m] = [k \|-> "id", v \|-> store[Box(m)]]]` | live | **rule** | home-hint1: Settles |
| s026 | 244 | guard | `Up(m)` | env | env: not mutated |  |
| s027 | 245 | guard | `~OneBox(m)` | live | equivalent | home-hint1: same graph (6276 states, 18424 steps); home-crash: same graph (50213 states, 168076 steps); home-small: same graph (73344 states, 258830 steps); home-join: same graph (85728 states, 365152 steps); home-picks: same graph (188988 states, 652056 steps) |
| s028 | 246 | guard | `disk[m].k = "none"` | live | **rule** | home-crash: Settles |
| s029 | 247 | guard | `DirUp` | env | env: not mutated |  |
| s030 | 248 | guard | `a \in Listing` | live | survived | home-hint1: same graph (6276 states, 18424 steps); home-crash: 50213 states, mutant 61457 |
| s031 | 249 | guard | `Answer(a).p = 1` | live | **rule** | home-join: OneId |
| s032 | 250 | guard | `Answer(a).n = 1` | live | **rule** | home-crash: OneId |
| s033 | 251 | update | `disk' = [disk EXCEPT ![m] = [k \|-> "id", v \|-> Answer(a).id]]` | live | **rule** | home-crash: Settles |
| s034 | 256 | guard | `Up(m)` | env | env: not mutated |  |
| s035 | 257 | guard | `g # 0` | live | equivalent | home-hint1: same graph (6276 states, 18424 steps); home-crash: same graph (50213 states, 168076 steps); home-small: same graph (73344 states, 258830 steps); home-join: same graph (85728 states, 365152 steps); home-picks: same graph (188988 states, 652056 steps) |
| s036 | 258 | guard | `rec[g].fv = m` | live | **rule** | home-small: PlacedHold |
| s037 | 259 | guard | `g \notin holds[m]` | live | **rule** | home-small: OneLog |
| s038 | 260 | update | `holds' = [holds EXCEPT ![m] = @ \cup {g}]` | live | **rule** | home-small: OneLog |
| s039 | 261 | update | `voters' = [voters EXCEPT ![g] = {m}]` | live | **rule** | home-small: LeadVoter |
| s040 | 262 | update | `lead' = [lead EXCEPT ![g] = m]` | live | **rule** | home-small: Rest |
| s041 | 263 | update | `place' = [place EXCEPT ![g] = <<m>>]` | live | survived | home-hint1: same graph (6276 states, 18424 steps); home-crash: same graph (50213 states, 168076 steps); home-small: 73344 states each; only in the model 6092 states, 22340 steps; only in the mutant 6092 states, 22340 steps |
| s042 | 264 | update | `opened' = [opened EXCEPT ![g] = ~SlotRule]` | live | **rule** | home-small: Rest |
| s043 | 265 | update | `made' = [made EXCEPT ![g] = @ + 1]` | env | env: not mutated |  |
| s044 | 274 | guard | `Works(g)` | env | env: not mutated |  |
| s045 | 275 | guard | `SlotRule` | later | later: 3; tag accepted | drop equivalent: home-hint1: same graph (6276 states, 18424 steps); home-crash: same graph (50213 states, 168076 steps); home-small: same graph (73344 states, 258830 steps); home-join: same graph (85728 states, 365152 steps); home-picks: same graph (188988 states, 652056 steps) |
| s046 | 276 | guard | `~opened[g]` | later | later: 3; tag accepted | drop equivalent: home-hint1: same graph (6276 states, 18424 steps); home-crash: same graph (50213 states, 168076 steps); home-small: same graph (73344 states, 258830 steps); home-join: same graph (85728 states, 365152 steps); home-picks: same graph (188988 states, 652056 steps) |
| s047 | 277 | guard | `Cardinality(voters[g]) >= Need(g)` | later | later: 3; tag accepted | drop equivalent: home-hint1: same graph (6276 states, 18424 steps); home-crash: same graph (50213 states, 168076 steps); home-small: same graph (73344 states, 258830 steps); home-join: same graph (85728 states, 365152 steps); home-picks: same graph (188988 states, 652056 steps) |
| s048 | 278 | update | `opened' = [opened EXCEPT ![g] = TRUE]` | later | later: 3; tag accepted | drop equivalent: home-hint1: same graph (6276 states, 18424 steps); home-crash: same graph (50213 states, 168076 steps); home-small: same graph (73344 states, 258830 steps); home-join: same graph (85728 states, 365152 steps); home-picks: same graph (188988 states, 652056 steps) |
| s049 | 287 | guard | `Works(g)` | env | env: not mutated |  |
| s050 | 288 | guard | `Len(place[g]) < 3` | live | equivalent | home-hint1: same graph (6276 states, 18424 steps); home-crash: same graph (50213 states, 168076 steps); home-small: same graph (73344 states, 258830 steps); home-join: same graph (85728 states, 365152 steps); home-picks: same graph (188988 states, 652056 steps) |
| s051 | 289 | guard | `Len(P) = Target(g)` | live | survived | home-hint1: same graph (6276 states, 18424 steps); home-crash: 50213 states, mutant 51613 |
| s052 | 290 | guard | `Len(P) > Len(place[g])` | live | **rule** | home-hint1: NoSplit |
| s053 | 291 | guard | `voters[g] \subseteq Set(P)` | live | equivalent | home-hint1: same graph (6276 states, 18424 steps); home-crash: same graph (50213 states, 168076 steps); home-small: same graph (73344 states, 258830 steps); home-join: same graph (85728 states, 365152 steps); home-picks: same graph (188988 states, 652056 steps) |
| s054 | 292 | guard | `Set(P) \subseteq Reached(g)` | live | survived | home-hint1: 6276 states, mutant 6968 |
| s055 | 293 | guard | `Ordered(P)` | live | unbounded | home-small: Progress(32) at 2026-12-22 02:07:27: 3,276,149 states generated, 733,440 distinct states found, 0 states left on queue. |
| s056 | 294 | update | `place' = [place EXCEPT ![g] = P]` | live | **rule** | home-hint1: Settles |
| s057 | 300 | guard | `PickRule # "home"` | env | env: not mutated |  |
| s058 | 301 | guard | `pref[g] = 0 \/ pref[g] \notin Set(P)` | live | equivalent | home-hint1: same graph (6276 states, 18424 steps); home-crash: same graph (50213 states, 168076 steps); home-small: same graph (73344 states, 258830 steps); home-join: same graph (85728 states, 365152 steps); home-picks: same graph (188988 states, 652056 steps) |
| s059 | 302 | update | `pref' = [pref EXCEPT ![g] = Choose(g, P)]` | live | equivalent | home-hint1: same graph (6276 states, 18424 steps); home-crash: same graph (50213 states, 168076 steps); home-small: same graph (73344 states, 258830 steps); home-join: same graph (85728 states, 365152 steps); home-picks: same graph (188988 states, 652056 steps) |
| s060 | 307 | guard | `pref[g] # 0` | live | equivalent | home-hint1: same graph (6276 states, 18424 steps); home-crash: same graph (50213 states, 168076 steps); home-small: same graph (73344 states, 258830 steps); home-join: same graph (85728 states, 365152 steps); home-picks: same graph (188988 states, 652056 steps) |
| s061 | 308 | guard | `pref[g] \in Set(P)` | live | equivalent | home-hint1: same graph (6276 states, 18424 steps); home-crash: same graph (50213 states, 168076 steps); home-small: same graph (73344 states, 258830 steps); home-join: same graph (85728 states, 365152 steps); home-picks: same graph (188988 states, 652056 steps) |
| s062 | 314 | guard | `\E g \in Groups : Works(g)` | env | env: not mutated |  |
| s063 | 315 | guard | `m \in en \cup Members` | live | **rule** | home-hint1: PlacedHold |
| s064 | 316 | guard | `m \notin rch` | live | **rule** | home-hint1: Settles |
| s065 | 317 | guard | `Up(m)` | env | env: not mutated |  |
| s066 | 318 | update | `rch' = rch \cup {m}` | live | **rule** | home-hint1: Settles |
| s067 | 319 | update | `gone' = gone \ {m}` | live | **rule** | home-crash: NoChurn |
| s068 | 324 | guard | `Works(g)` | env | env: not mutated |  |
| s069 | 325 | guard | `m \in Set(place[g])` | live | survived | home-hint1: 6276 states, mutant 9984 |
| s070 | 326 | guard | `m \notin voters[g] \cup learners[g]` | live | **rule** | home-hint1: NoChurn |
| s071 | 327 | guard | `m \in rch` | live | **rule** | home-crash: NoChurn |
| s072 | 328 | guard | `chg <= MaxChg` | env | env: not mutated |  |
| s073 | 329 | update | `learners' = [learners EXCEPT ![g] = @ \cup {m}]` | live | **rule** | home-hint1: NoChurn |
| s074 | 330 | update | `chg' = chg + 1` | env | env: not mutated |  |
| s075 | 337 | guard | `Works(g)` | env | env: not mutated |  |
| s076 | 338 | guard | `m \in learners[g]` | live | **rule** | home-hint1: NoChurn |
| s077 | 339 | guard | `m \in caught[g]` | live | **rule** | home-hint1: B2B |
| s078 | 340 | guard | `m \in Set(place[g])` | live | equivalent | home-hint1: same graph (6276 states, 18424 steps); home-crash: same graph (50213 states, 168076 steps); home-small: same graph (73344 states, 258830 steps); home-join: same graph (85728 states, 365152 steps); home-picks: same graph (188988 states, 652056 steps) |
| s079 | 341 | guard | `Cardinality(voters[g]) = 1 => Set(place[g]) \ voters[g] \subseteq caught[g]` | live | **rule** | home-hint1: B2B |
| s080 | 342 | guard | `GrowFix /\ Cardinality(voters[g]) = 1 => Len(place[g]) = 3 \/ Cardinality(Known(g)) <= 2` | live | **rule** | home-crash: NoChurn |
| s081 | 343 | guard | `chg <= MaxChg` | env | env: not mutated |  |
| s082 | 344 | update | `voters' = [voters EXCEPT ![g] = @ \cup {m}]` | live | **rule** | home-hint1: NoChurn |
| s083 | 345 | update | `learners' = [learners EXCEPT ![g] = @ \ {m}]` | live | **rule** | home-hint1: NoChurn |
| s084 | 346 | update | `chg' = chg + 1` | env | env: not mutated |  |
| s085 | 352 | guard | `Works(g)` | env | env: not mutated |  |
| s086 | 353 | guard | `Cardinality(voters[g]) = 2` | live | **rule** | home-crash: NoChurn |
| s087 | 354 | guard | `Cardinality(LiveCand(g)) < 3` | live | **rule** | home-hint1: NoChurn |
| s088 | 355 | guard | `Cardinality(Known(g)) > 2` | live | **rule** | home-hint1: NoChurn |
| s089 | 356 | guard | `m \in voters[g]` | live | **rule** | home-crash: NoChurn |
| s090 | 357 | guard | `m # lead[g]` | live | **rule** | home-crash: LeadVoter |
| s091 | 358 | guard | `chg <= MaxChg` | env | env: not mutated |  |
| s092 | 359 | update | `voters' = [voters EXCEPT ![g] = @ \ {m}]` | live | **rule** | home-crash: NoChurn |
| s093 | 360 | update | `learners' = [learners EXCEPT ![g] = @ \cup {m}]` | live | survived | home-hint1: same graph (6276 states, 18424 steps); home-crash: 50213 states, mutant 55833 |
| s094 | 361 | update | `chg' = chg + 1` | env | env: not mutated |  |
| s095 | 366 | guard | `Works(g)` | env | env: not mutated |  |
| s096 | 367 | guard | `m \in learners[g]` | live | **rule** | home-crash: NoChurn |
| s097 | 368 | guard | `m \in gone` | live | **rule** | home-hint1: NoChurn |
| s098 | 369 | guard | `chg <= MaxChg` | env | env: not mutated |  |
| s099 | 370 | update | `learners' = [learners EXCEPT ![g] = @ \ {m}]` | live | **rule** | home-crash: NoChurn |
| s100 | 371 | update | `caught' = [caught EXCEPT ![g] = @ \ {m}]` | live | equivalent | home-hint1: same graph (6276 states, 18424 steps); home-crash: same graph (50213 states, 168076 steps); home-small: same graph (73344 states, 258830 steps); home-join: same graph (85728 states, 365152 steps); home-picks: same graph (188988 states, 652056 steps) |
| s101 | 372 | update | `chg' = chg + 1` | env | env: not mutated |  |
| s102 | 377 | guard | `Works(g)` | env | env: not mutated |  |
| s103 | 378 | guard | `Works(0)` | env | env: not mutated |  |
| s104 | 379 | guard | `CountFrom = "records"` | env | env: not mutated |  |
| s105 | 380 | guard | `RecOf(g) # rec[g]` | live | equivalent | home-hint1: same graph (6276 states, 18424 steps); home-crash: same graph (50213 states, 168076 steps); home-small: same graph (73344 states, 258830 steps); home-join: same graph (85728 states, 365152 steps); home-picks: same graph (188988 states, 652056 steps) |
| s106 | 381 | update | `rec' = [rec EXCEPT ![g] = RecOf(g)]` | live | equivalent | home-hint1: same graph (6276 states, 18424 steps); home-crash: same graph (50213 states, 168076 steps); home-small: same graph (73344 states, 258830 steps); home-join: same graph (85728 states, 365152 steps); home-picks: same graph (188988 states, 652056 steps) |
| s107 | 395 | guard | `Works(g)` | env | env: not mutated |  |
| s108 | 396 | guard | `Works(0)` | env | env: not mutated |  |
| s109 | 397 | guard | `PickRule = "home"` | env | env: not mutated |  |
| s110 | 398 | guard | `hpl[g] = <<>>` | live | **rule** | home-hint1: NoSplit |
| s111 | 399 | guard | `Len(P) = Target(g)` | live | survived | home-hint1: 6276 states each; only in the model 0 states, 0 steps; only in the mutant 0 states, 96 steps |
| s112 | 400 | guard | `voters[g] \subseteq Set(P)` | live | survived | home-hint1: same graph (6276 states, 18424 steps); home-crash: 50213 states, mutant 52901 |
| s113 | 401 | guard | `Set(P) \subseteq Reached(g)` | live | **rule** | home-hint1: PlacedHold |
| s114 | 402 | guard | `Ordered(P)` | live | **rule** | home-picks: SpreadHome |
| s115 | 403 | update | `hpl' = [hpl EXCEPT ![g] = P]` | live | **rule** | home-hint1: Settles |
| s116 | 409 | guard | `rec[g].p = 0 \/ rec[g].p \notin Set(P)` | live | **rule** | home-hint1: HintKept |
| s117 | 410 | update | `rec' = [rec EXCEPT ![g].p = P[1]]` | live | **rule** | home-hint1: Rest |
| s118 | 417 | guard | `rec[g].p # 0` | live | equivalent | home-hint1: same graph (6276 states, 18424 steps); home-crash: same graph (50213 states, 168076 steps); home-small: same graph (73344 states, 258830 steps); home-join: same graph (85728 states, 365152 steps); home-picks: same graph (188988 states, 652056 steps) |
| s119 | 418 | guard | `rec[g].p \in Set(P)` | live | equivalent | home-hint1: same graph (6276 states, 18424 steps); home-crash: same graph (50213 states, 168076 steps); home-small: same graph (73344 states, 258830 steps); home-join: same graph (85728 states, 365152 steps); home-picks: same graph (188988 states, 652056 steps) |
| s120 | 428 | guard | `Works(g)` | env | env: not mutated |  |
| s121 | 429 | guard | `PickRule = "home"` | env | env: not mutated |  |
| s122 | 430 | guard | `Len(hpl[g]) > Len(place[g])` | live | **rule** | home-hint1: PrefPlaced |
| s123 | 431 | update | `place' = [place EXCEPT ![g] = hpl[g]]` | live | **rule** | home-hint1: PrefPlaced |
| s124 | 432 | update | `pref' = [pref EXCEPT ![g] = rec[g].p]` | live | survived | home-hint1: 6276 states, mutant 8596 |
| s125 | 438 | guard | `Works(g)` | env | env: not mutated |  |
| s126 | 439 | guard | `PickRule = "home"` | env | env: not mutated |  |
| s127 | 440 | guard | `hpl[g] # <<>>` | live | **rule** | home-hint1: NoSplit |
| s128 | 441 | guard | `Len(hpl[g]) <= Len(place[g])` | live | **rule** | home-hint1: PrefPlaced |
| s129 | 442 | guard | `rec[g].p # pref[g]` | live | **rule** | home-hint1: Settles |
| s130 | 443 | update | `pref' = [pref EXCEPT ![g] = rec[g].p]` | live | **rule** | home-hint1: Settles |
| s131 | 450 | guard | `Works(0)` | env | env: not mutated |  |
| s132 | 451 | guard | `Works(g)` | env | env: not mutated |  |
| s133 | 452 | guard | `Up(m)` | env | env: not mutated |  |
| s134 | 453 | guard | `hint[g] = 0` | env | env: not mutated |  |
| s135 | 454 | guard | `Cardinality({h \in Groups : hint[h] # 0}) < MaxHint` | env | env: not mutated |  |
| s136 | 455 | guard | `m \in voters[g]` | live | **rule** | home-hint1: LeadVoter |
| s137 | 456 | update | `lead' = [lead EXCEPT ![g] = m]` | live | survived | home-hint1: 6276 states, mutant 6356 |
| s138 | 457 | update | `rec' = [rec EXCEPT ![g].p = m]` | live | **rule** | home-hint1: HintKept |
| s139 | 458 | update | `hint' = [hint EXCEPT ![g] = m]` | env | env: not mutated |  |
| s140 | 466 | guard | `Up(m)` | env | env: not mutated |  |
| s141 | 467 | guard | `Box(m) = 1` | env | env: not mutated |  |
| s142 | 468 | guard | `dhost = 0` | live | **rule** | home-hint1: Settles |
| s143 | 469 | update | `dhost' = m` | live | **rule** | home-crash: Settles |
| s144 | 476 | guard | `Up(m)` | env | env: not mutated |  |
| s145 | 477 | guard | `DirUp` | env | env: not mutated |  |
| s146 | 478 | guard | `disk[m].k = "id"` | live | **rule** | home-hint1: PlacedHold |
| s147 | 479 | guard | `~dl[m]` | live | **rule** | home-hint1: Settles |
| s148 | 480 | update | `dl' = [dl EXCEPT ![m] = TRUE]` | live | **rule** | home-hint1: Settles |
| s149 | 481 | update | `en' = en \cup {m}` | live | **rule** | home-hint1: Rest |
| s150 | 482 | update | `eno' = eno \ {m}` | live | **rule** | home-crash: Rest |
| s151 | 488 | guard | `DirUp` | env | env: not mutated |  |
| s152 | 489 | guard | `m \in old` | live | **rule** | home-hint1: Settles |
| s153 | 490 | update | `old' = old \ {m}` | live | **rule** | home-crash: Settles |
| s154 | 491 | update | `en' = en \ (eno \cap {m})` | live | **rule** | home-crash: Rest |
| s155 | 492 | update | `eno' = eno \ {m}` | live | survived | home-hint1: same graph (6276 states, 18424 steps); home-crash: 50213 states, mutant 52219 |

## The mutants of the rules

| mutant | kind | line | change | class | caught by, or the check |
|---|---|---|---|---|---|
| s002.drop | drop-guard | 197 | drop: OneBox(m) | caught | home-crash: OneId |
| s003.drop | drop-guard | 198 | drop: disk[m].k = "none" | caught | home-hint1: PlacedHold |
| s004.drop | drop-update | 199 | drop: disk' = [disk EXCEPT ![m] = [k \|-> "cand", v \|-> m]] | caught | home-hint1: Settles |
| s006.drop | drop-guard | 205 | drop: disk[m].k = "cand" | caught | home-crash: OneId |
| s007.drop | drop-guard | 206 | drop: store[Box(m)] = 0 | caught | home-hint1: OneId |
| s008.drop | drop-update | 207 | drop: store' = [store EXCEPT ![Box(m)] = disk[m].v] | caught | home-hint1: Settles |
| s010.drop | drop-guard | 217 | drop: disk[m].k = "cand" | caught | home-hint1: OneLog |
| s011.drop | drop-guard | 218 | drop: store[Box(m)] = disk[m].v | caught | home-hint1: OneId |
| s012.drop | drop-update | 219 | drop: disk' = [disk EXCEPT ![m] = [k \|-> "id", v \|-> disk[m].v]] | caught | home-hint1: PlacedHold |
| s013.drop | drop-update | 220 | drop: voters' = [voters EXCEPT ![0] = {m}] | caught | home-hint1: LeadVoter |
| s014.drop | drop-update | 221 | drop: lead' = [lead EXCEPT ![0] = m] | caught | home-hint1: HomeFirst |
| s015.drop | drop-update | 222 | drop: place' = [place EXCEPT ![0] = <<m>>] | caught | home-hint1: HomeFirst |
| s017.drop | drop-update | 224 | drop: table' = TRUE | caught | home-hint1: HomeFirst |
| s018.drop | drop-update | 225 | drop: opened' = [opened EXCEPT ![0] = ~SlotRule] | caught | home-hint1: Rest |
| s019.drop | drop-update | 226 | drop: rec' = [g \in Groups \|-> [fv \|-> m, p \|-> 0]] | caught | home-hint1: HomeFirst |
| s023.drop | drop-guard | 235 | drop: store[Box(m)] # 0 | caught | home-hint1: OneId |
| s024.drop | drop-guard | 236 | drop: store[Box(m)] # disk[m].v | caught | home-hint1: Rest |
| s025.drop | drop-update | 237 | drop: disk' = [disk EXCEPT ![m] = [k \|-> "id", v \|-> store[Box(m)]]] | caught | home-hint1: Settles |
| s028.drop | drop-guard | 246 | drop: disk[m].k = "none" | caught | home-crash: Settles |
| s031.drop | drop-guard | 249 | drop: Answer(a).p = 1 | caught | home-join: OneId |
| s032.drop | drop-guard | 250 | drop: Answer(a).n = 1 | caught | home-crash: OneId |
| s033.drop | drop-update | 251 | drop: disk' = [disk EXCEPT ![m] = [k \|-> "id", v \|-> Answer(a).id]] | caught | home-crash: Settles |
| s036.drop | drop-guard | 258 | drop: rec[g].fv = m | caught | home-small: PlacedHold |
| s037.drop | drop-guard | 259 | drop: g \notin holds[m] | caught | home-small: OneLog |
| s038.drop | drop-update | 260 | drop: holds' = [holds EXCEPT ![m] = @ \cup {g}] | caught | home-small: OneLog |
| s039.drop | drop-update | 261 | drop: voters' = [voters EXCEPT ![g] = {m}] | caught | home-small: LeadVoter |
| s040.drop | drop-update | 262 | drop: lead' = [lead EXCEPT ![g] = m] | caught | home-small: Rest |
| s042.drop | drop-update | 264 | drop: opened' = [opened EXCEPT ![g] = ~SlotRule] | caught | home-small: Rest |
| s045.drop | drop-guard | 275 | drop: SlotRule | frame-dead | counted at 3 |
| s046.drop | drop-guard | 276 | drop: ~opened[g] | frame-dead | counted at 3 |
| s047.drop | drop-guard | 277 | drop: Cardinality(voters[g]) >= Need(g) | frame-dead | counted at 3 |
| s047.flip1 | flip | 277 | >= to > in: /\ Cardinality(voters[g]) >= Need(g) | frame-dead | counted at 3 |
| s048.drop | drop-update | 278 | drop: opened' = [opened EXCEPT ![g] = TRUE] | frame-dead | counted at 3 |
| s052.drop | drop-guard | 290 | drop: Len(P) > Len(place[g]) | caught | home-hint1: NoSplit |
| s052.flip1 | flip | 290 | > to >= in: /\ Len(P) > Len(place[g]) | caught | home-hint1: NoSplit |
| s056.drop | drop-update | 294 | drop: place' = [place EXCEPT ![g] = P] | caught | home-hint1: Settles |
| s063.drop | drop-guard | 315 | drop: m \in en \cup Members | caught | home-hint1: PlacedHold |
| s064.drop | drop-guard | 316 | drop: m \notin rch | caught | home-hint1: Settles |
| s066.drop | drop-update | 318 | drop: rch' = rch \cup {m} | caught | home-hint1: Settles |
| s067.drop | drop-update | 319 | drop: gone' = gone \ {m} | caught | home-crash: NoChurn |
| s070.drop | drop-guard | 326 | drop: m \notin voters[g] \cup learners[g] | caught | home-hint1: NoChurn |
| s071.drop | drop-guard | 327 | drop: m \in rch | caught | home-crash: NoChurn |
| s073.drop | drop-update | 329 | drop: learners' = [learners EXCEPT ![g] = @ \cup {m}] | caught | home-hint1: NoChurn |
| s076.drop | drop-guard | 338 | drop: m \in learners[g] | caught | home-hint1: NoChurn |
| s077.drop | drop-guard | 339 | drop: m \in caught[g] | caught | home-hint1: B2B |
| s079.drop | drop-guard | 341 | drop: Cardinality(voters[g]) = 1 => Set(place[g]) \ voters[g] \subseteq caught[g] | caught | home-hint1: B2B |
| s080.drop | drop-guard | 342 | drop: GrowFix /\ Cardinality(voters[g]) = 1 => Len(place[g]) = 3 \/ Cardinality(Known(g)) <= 2 | caught | home-crash: NoChurn |
| s080.flip1 | flip | 342 | <= to < in: /\ GrowFix /\ Cardinality(voters[g]) = 1 => Len(place[g]) = 3 \/ Ca... | survived | home-hint1: 6276 states, mutant 4716 |
| s082.drop | drop-update | 344 | drop: voters' = [voters EXCEPT ![g] = @ \cup {m}] | caught | home-hint1: NoChurn |
| s083.drop | drop-update | 345 | drop: learners' = [learners EXCEPT ![g] = @ \ {m}] | caught | home-hint1: NoChurn |
| s086.drop | drop-guard | 353 | drop: Cardinality(voters[g]) = 2 | caught | home-crash: NoChurn |
| s087.drop | drop-guard | 354 | drop: Cardinality(LiveCand(g)) < 3 | caught | home-hint1: NoChurn |
| s087.flip1 | flip | 354 | < to <= in: /\ Cardinality(LiveCand(g)) < 3 | caught | home-hint1: NoChurn |
| s088.drop | drop-guard | 355 | drop: Cardinality(Known(g)) > 2 | caught | home-hint1: NoChurn |
| s088.flip1 | flip | 355 | > to >= in: /\ Cardinality(Known(g)) > 2 | caught | home-hint1: NoChurn |
| s089.drop | drop-guard | 356 | drop: m \in voters[g] | caught | home-crash: NoChurn |
| s090.drop | drop-guard | 357 | drop: m # lead[g] | caught | home-crash: LeadVoter |
| s092.drop | drop-update | 359 | drop: voters' = [voters EXCEPT ![g] = @ \ {m}] | caught | home-crash: NoChurn |
| s096.drop | drop-guard | 367 | drop: m \in learners[g] | caught | home-crash: NoChurn |
| s097.drop | drop-guard | 368 | drop: m \in gone | caught | home-hint1: NoChurn |
| s099.drop | drop-update | 370 | drop: learners' = [learners EXCEPT ![g] = @ \ {m}] | caught | home-crash: NoChurn |
| s110.drop | drop-guard | 398 | drop: hpl[g] = <<>> | caught | home-hint1: NoSplit |
| s113.drop | drop-guard | 401 | drop: Set(P) \subseteq Reached(g) | caught | home-hint1: PlacedHold |
| s114.drop | drop-guard | 402 | drop: Ordered(P) | caught | home-picks: SpreadHome |
| s115.drop | drop-update | 403 | drop: hpl' = [hpl EXCEPT ![g] = P] | caught | home-hint1: Settles |
| s116.drop | drop-guard | 409 | drop: rec[g].p = 0 \/ rec[g].p \notin Set(P) | caught | home-hint1: HintKept |
| s117.drop | drop-update | 410 | drop: rec' = [rec EXCEPT ![g].p = P[1]] | caught | home-hint1: Rest |
| s122.drop | drop-guard | 430 | drop: Len(hpl[g]) > Len(place[g]) | caught | home-hint1: PrefPlaced |
| s122.flip1 | flip | 430 | > to >= in: /\ Len(hpl[g]) > Len(place[g]) | caught | home-hint1: Settles |
| s123.drop | drop-update | 431 | drop: place' = [place EXCEPT ![g] = hpl[g]] | caught | home-hint1: PrefPlaced |
| s127.drop | drop-guard | 440 | drop: hpl[g] # <<>> | caught | home-hint1: NoSplit |
| s128.drop | drop-guard | 441 | drop: Len(hpl[g]) <= Len(place[g]) | caught | home-hint1: PrefPlaced |
| s128.flip1 | flip | 441 | <= to < in: /\ Len(hpl[g]) <= Len(place[g]) | caught | home-hint1: Rest |
| s129.drop | drop-guard | 442 | drop: rec[g].p # pref[g] | caught | home-hint1: Settles |
| s130.drop | drop-update | 443 | drop: pref' = [pref EXCEPT ![g] = rec[g].p] | caught | home-hint1: Settles |
| s136.drop | drop-guard | 455 | drop: m \in voters[g] | caught | home-hint1: LeadVoter |
| s138.drop | drop-update | 457 | drop: rec' = [rec EXCEPT ![g].p = m] | caught | home-hint1: HintKept |
| s142.drop | drop-guard | 468 | drop: dhost = 0 | caught | home-hint1: Settles |
| s143.drop | drop-update | 469 | drop: dhost' = m | caught | home-crash: Settles |
| s146.drop | drop-guard | 478 | drop: disk[m].k = "id" | caught | home-hint1: PlacedHold |
| s147.drop | drop-guard | 479 | drop: ~dl[m] | caught | home-hint1: Settles |
| s148.drop | drop-update | 480 | drop: dl' = [dl EXCEPT ![m] = TRUE] | caught | home-hint1: Settles |
| s149.drop | drop-update | 481 | drop: en' = en \cup {m} | caught | home-hint1: Rest |
| s150.drop | drop-update | 482 | drop: eno' = eno \ {m} | caught | home-crash: Rest |
| s152.drop | drop-guard | 489 | drop: m \in old | caught | home-hint1: Settles |
| s153.drop | drop-update | 490 | drop: old' = old \ {m} | caught | home-crash: Settles |
| s154.drop | drop-update | 491 | drop: en' = en \ (eno \cap {m}) | caught | home-crash: Rest |
