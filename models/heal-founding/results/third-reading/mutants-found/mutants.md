# Mutants of HealFound

Made by `models/tools/mutants.py` (decision V5-62; REQUIREMENTS DEV-03, counted by DEV-10 (c) and (d)). `mutants.json` beside this file holds every run, with its TLC line.

- Model: `models/heal-founding/HealFound.tla`
- Bounds, in the order run: `small` (62404 states), `join` (70480 states), `grow-crash` (41165 states)
- A run that passes 10 times the model's states on its bound, with nothing broken, is unbounded. Limit: 600 s a run. TLC workers: 1. TLC 2026.12.16.022133.

**ok: caught 67 of 68 (98.5 %), bar 85 %; flips and swaps 3 of 4 (75.0 %).** Rules 64, made 73, equivalent 0, frame-dead 5. A rule's own drop is caught by construction, so the bar is read on the whole, and the flips and swaps are also given apart.

| kind | made | frame-dead | equivalent | scored | caught | ill-formed | unbounded | timeout | tlc-failed | survived | caught of scored |
|---|---|---|---|---|---|---|---|---|---|---|---|
| drops (guards and updates) | 68 | 4 | 0 | 64 | 64 | 0 | 0 | 0 | 0 | 0 | 100.0 % |
| flips and swaps | 5 | 1 | 0 | 4 | 3 | 0 | 0 | 0 | 0 | 1 | 75.0 % |
| **all** | 73 | 5 | 0 | 68 | 67 | 0 | 0 | 0 | 0 | 1 | 98.5 % |

Not the score: with ill-formed and unbounded counted as caught, 67 of 68.

## The sites and the ablation

Each guard and update dropped alone. A site is a rule only if a property then fails.

| site | line | kind | text | tag | drop | caught by, or the check |
|---|---|---|---|---|---|---|
| s001 | 170 | guard | `Up(m)` | env | env: not mutated |  |
| s002 | 171 | guard | `OneBox(m)` | live | **rule** | join: OneId |
| s003 | 172 | guard | `disk[m].k = "none"` | live | **rule** | small: PlacedHold |
| s004 | 173 | update | `disk' = [disk EXCEPT ![m] = [k \|-> "cand", v \|-> m]]` | live | **rule** | small: Settles |
| s005 | 178 | guard | `Up(m)` | env | env: not mutated |  |
| s006 | 179 | guard | `disk[m].k = "cand"` | live | **rule** | join: OneId |
| s007 | 180 | guard | `store[Box(m)] = 0` | live | **rule** | small: OneId |
| s008 | 181 | update | `store' = [store EXCEPT ![Box(m)] = disk[m].v]` | live | **rule** | small: Settles |
| s009 | 190 | guard | `Up(m)` | env | env: not mutated |  |
| s010 | 191 | guard | `disk[m].k = "cand"` | live | **rule** | small: OneLog |
| s011 | 192 | guard | `store[Box(m)] = disk[m].v` | live | **rule** | small: OneId |
| s012 | 193 | update | `disk' = [disk EXCEPT ![m] = [k \|-> "id", v \|-> disk[m].v]]` | live | **rule** | small: PlacedHold |
| s013 | 194 | update | `voters' = [voters EXCEPT ![0] = {m}]` | live | **rule** | small: LeadVoter |
| s014 | 195 | update | `lead' = [lead EXCEPT ![0] = m]` | live | **rule** | small: HomeFirst |
| s015 | 196 | update | `place' = [place EXCEPT ![0] = <<m>>]` | live | **rule** | small: HomeFirst |
| s016 | 197 | update | `holds' = [holds EXCEPT ![m] = {0}]` | live | survived | small: 62404 states each; only in the model 62336 states, 220904 steps; only in the mutant 62336 states, 220904 steps |
| s017 | 198 | update | `table' = TRUE` | live | **rule** | small: HomeFirst |
| s018 | 199 | update | `opened' = [opened EXCEPT ![0] = ~SlotRule]` | live | **rule** | small: Rest |
| s019 | 200 | update | `rec' = [g \in Groups \|-> [fv \|-> m, p \|-> 0]]` | live | **rule** | small: HomeFirst |
| s020 | 201 | update | `made' = [made EXCEPT ![0] = @ + 1]` | env | env: not mutated |  |
| s021 | 207 | guard | `Up(m)` | env | env: not mutated |  |
| s022 | 208 | guard | `disk[m].k = "cand"` | live | survived | small: 62404 states each; only in the model 0 states, 0 steps; only in the mutant 0 states, 1946 steps |
| s023 | 209 | guard | `store[Box(m)] # 0` | live | **rule** | small: OneId |
| s024 | 210 | guard | `store[Box(m)] # disk[m].v` | live | **rule** | small: Rest |
| s025 | 211 | update | `disk' = [disk EXCEPT ![m] = [k \|-> "id", v \|-> store[Box(m)]]]` | live | **rule** | small: Settles |
| s026 | 218 | guard | `Up(m)` | env | env: not mutated |  |
| s027 | 219 | guard | `~OneBox(m)` | live | equivalent | small: same graph (62404 states, 221026 steps); join: same graph (70480 states, 303048 steps); grow-crash: same graph (41165 states, 138392 steps) |
| s028 | 220 | guard | `disk[m].k = "none"` | live | **rule** | join: Settles |
| s029 | 221 | guard | `DirUp` | env | env: not mutated |  |
| s030 | 222 | guard | `a \in Listing` | live | survived | small: same graph (62404 states, 221026 steps); join: 70480 states, mutant 105840 |
| s031 | 223 | guard | `Answer(a).p = 1` | live | **rule** | join: OneId |
| s032 | 224 | guard | `Answer(a).n = 1` | live | **rule** | join: OneId |
| s033 | 225 | update | `disk' = [disk EXCEPT ![m] = [k \|-> "id", v \|-> Answer(a).id]]` | live | **rule** | join: Settles |
| s034 | 230 | guard | `Up(m)` | env | env: not mutated |  |
| s035 | 231 | guard | `g # 0` | live | equivalent | small: same graph (62404 states, 221026 steps); join: same graph (70480 states, 303048 steps); grow-crash: same graph (41165 states, 138392 steps) |
| s036 | 232 | guard | `rec[g].fv = m` | live | **rule** | small: PlacedHold |
| s037 | 233 | guard | `g \notin holds[m]` | live | **rule** | small: OneLog |
| s038 | 234 | update | `holds' = [holds EXCEPT ![m] = @ \cup {g}]` | live | **rule** | small: OneLog |
| s039 | 235 | update | `voters' = [voters EXCEPT ![g] = {m}]` | live | **rule** | small: LeadVoter |
| s040 | 236 | update | `lead' = [lead EXCEPT ![g] = m]` | live | **rule** | small: Rest |
| s041 | 237 | update | `place' = [place EXCEPT ![g] = <<m>>]` | live | survived | small: 62404 states each; only in the model 1564 states, 6720 steps; only in the mutant 1564 states, 6720 steps |
| s042 | 238 | update | `opened' = [opened EXCEPT ![g] = ~SlotRule]` | live | **rule** | small: Rest |
| s043 | 239 | update | `made' = [made EXCEPT ![g] = @ + 1]` | env | env: not mutated |  |
| s044 | 248 | guard | `Works(g)` | env | env: not mutated |  |
| s045 | 249 | guard | `SlotRule` | later | later: 3; tag accepted | drop equivalent: small: same graph (62404 states, 221026 steps); join: same graph (70480 states, 303048 steps); grow-crash: same graph (41165 states, 138392 steps) |
| s046 | 250 | guard | `~opened[g]` | later | later: 3; tag accepted | drop equivalent: small: same graph (62404 states, 221026 steps); join: same graph (70480 states, 303048 steps); grow-crash: same graph (41165 states, 138392 steps) |
| s047 | 251 | guard | `Cardinality(voters[g]) >= Need(g)` | later | later: 3; tag accepted | drop equivalent: small: same graph (62404 states, 221026 steps); join: same graph (70480 states, 303048 steps); grow-crash: same graph (41165 states, 138392 steps) |
| s048 | 252 | update | `opened' = [opened EXCEPT ![g] = TRUE]` | later | later: 3; tag accepted | drop equivalent: small: same graph (62404 states, 221026 steps); join: same graph (70480 states, 303048 steps); grow-crash: same graph (41165 states, 138392 steps) |
| s049 | 261 | guard | `Works(g)` | env | env: not mutated |  |
| s050 | 262 | guard | `Len(place[g]) < 3` | live | equivalent | small: same graph (62404 states, 221026 steps); join: same graph (70480 states, 303048 steps); grow-crash: same graph (41165 states, 138392 steps) |
| s051 | 263 | guard | `Len(P) = Target(g)` | live | survived | small: 62404 states, mutant 99076 |
| s052 | 264 | guard | `Len(P) > Len(place[g])` | live | **rule** | small: Settles |
| s053 | 265 | guard | `voters[g] \subseteq Set(P)` | live | survived | small: same graph (62404 states, 221026 steps); join: same graph (70480 states, 303048 steps); grow-crash: 41165 states, mutant 43027 |
| s054 | 266 | guard | `Set(P) \subseteq Reached(g)` | live | **rule** | small: PlacedHold |
| s055 | 267 | guard | `Ordered(P)` | live | unbounded | small: Progress(24) at 2026-12-20 18:52:46: 3,508,689 states generated, 624,040 distinct states found, 0 states left on queue. |
| s056 | 268 | update | `place' = [place EXCEPT ![g] = P]` | live | **rule** | small: PrefPlaced |
| s057 | 274 | guard | `pref[g] = 0 \/ pref[g] \notin Set(P)` | live | survived | small: 62404 states, mutant 183308 |
| s058 | 275 | update | `pref' = [pref EXCEPT ![g] = Choose(g, P)]` | live | **rule** | small: Rest |
| s059 | 280 | guard | `pref[g] # 0` | live | equivalent | small: same graph (62404 states, 221026 steps); join: same graph (70480 states, 303048 steps); grow-crash: same graph (41165 states, 138392 steps) |
| s060 | 281 | guard | `pref[g] \in Set(P)` | live | equivalent | small: same graph (62404 states, 221026 steps); join: same graph (70480 states, 303048 steps); grow-crash: same graph (41165 states, 138392 steps) |
| s061 | 287 | guard | `\E g \in Groups : Works(g)` | env | env: not mutated |  |
| s062 | 288 | guard | `m \in en \cup Members` | live | **rule** | small: PlacedHold |
| s063 | 289 | guard | `m \notin rch` | live | **rule** | small: Settles |
| s064 | 290 | guard | `Up(m)` | env | env: not mutated |  |
| s065 | 291 | update | `rch' = rch \cup {m}` | live | **rule** | small: Settles |
| s066 | 292 | update | `gone' = gone \ {m}` | live | **rule** | grow-crash: NoChurn |
| s067 | 297 | guard | `Works(g)` | env | env: not mutated |  |
| s068 | 298 | guard | `m \in Set(place[g])` | live | survived | small: 62404 states, mutant 133084 |
| s069 | 299 | guard | `m \notin voters[g] \cup learners[g]` | live | **rule** | small: NoChurn |
| s070 | 300 | guard | `m \in rch` | live | **rule** | grow-crash: NoChurn |
| s071 | 301 | guard | `chg <= MaxChg` | env | env: not mutated |  |
| s072 | 302 | update | `learners' = [learners EXCEPT ![g] = @ \cup {m}]` | live | **rule** | small: NoChurn |
| s073 | 303 | update | `chg' = chg + 1` | env | env: not mutated |  |
| s074 | 310 | guard | `Works(g)` | env | env: not mutated |  |
| s075 | 311 | guard | `m \in learners[g]` | live | **rule** | small: NoChurn |
| s076 | 312 | guard | `m \in caught[g]` | live | **rule** | small: B2B |
| s077 | 313 | guard | `m \in Set(place[g])` | live | equivalent | small: same graph (62404 states, 221026 steps); join: same graph (70480 states, 303048 steps); grow-crash: same graph (41165 states, 138392 steps) |
| s078 | 314 | guard | `Cardinality(voters[g]) = 1 => Set(place[g]) \ voters[g] \subseteq caught[g]` | live | **rule** | small: B2B |
| s079 | 315 | guard | `GrowFix /\ Cardinality(voters[g]) = 1 => Len(place[g]) = 3 \/ Cardinality(Known(g)) <= 2` | live | **rule** | grow-crash: NoChurn |
| s080 | 316 | guard | `chg <= MaxChg` | env | env: not mutated |  |
| s081 | 317 | update | `voters' = [voters EXCEPT ![g] = @ \cup {m}]` | live | **rule** | small: NoChurn |
| s082 | 318 | update | `learners' = [learners EXCEPT ![g] = @ \ {m}]` | live | **rule** | small: NoChurn |
| s083 | 319 | update | `chg' = chg + 1` | env | env: not mutated |  |
| s084 | 325 | guard | `Works(g)` | env | env: not mutated |  |
| s085 | 326 | guard | `Cardinality(voters[g]) = 2` | live | **rule** | grow-crash: NoChurn |
| s086 | 327 | guard | `Cardinality(LiveCand(g)) < 3` | live | **rule** | small: NoChurn |
| s087 | 328 | guard | `Cardinality(Known(g)) > 2` | live | **rule** | small: NoChurn |
| s088 | 329 | guard | `m \in voters[g]` | live | **rule** | grow-crash: NoChurn |
| s089 | 330 | guard | `m # lead[g]` | live | **rule** | grow-crash: LeadVoter |
| s090 | 331 | guard | `chg <= MaxChg` | env | env: not mutated |  |
| s091 | 332 | update | `voters' = [voters EXCEPT ![g] = @ \ {m}]` | live | **rule** | grow-crash: NoChurn |
| s092 | 333 | update | `learners' = [learners EXCEPT ![g] = @ \cup {m}]` | live | survived | small: same graph (62404 states, 221026 steps); join: same graph (70480 states, 303048 steps); grow-crash: 41165 states, mutant 46305 |
| s093 | 334 | update | `chg' = chg + 1` | env | env: not mutated |  |
| s094 | 339 | guard | `Works(g)` | env | env: not mutated |  |
| s095 | 340 | guard | `m \in learners[g]` | live | **rule** | grow-crash: NoChurn |
| s096 | 341 | guard | `m \in gone` | live | **rule** | small: NoChurn |
| s097 | 342 | guard | `chg <= MaxChg` | env | env: not mutated |  |
| s098 | 343 | update | `learners' = [learners EXCEPT ![g] = @ \ {m}]` | live | **rule** | grow-crash: NoChurn |
| s099 | 344 | update | `caught' = [caught EXCEPT ![g] = @ \ {m}]` | live | equivalent | small: same graph (62404 states, 221026 steps); join: same graph (70480 states, 303048 steps); grow-crash: same graph (41165 states, 138392 steps) |
| s100 | 345 | update | `chg' = chg + 1` | env | env: not mutated |  |
| s101 | 350 | guard | `Works(g)` | env | env: not mutated |  |
| s102 | 351 | guard | `Works(0)` | env | env: not mutated |  |
| s103 | 352 | guard | `CountFrom = "records"` | env | env: not mutated |  |
| s104 | 353 | guard | `RecOf(g) # rec[g]` | live | equivalent | small: same graph (62404 states, 221026 steps); join: same graph (70480 states, 303048 steps); grow-crash: same graph (41165 states, 138392 steps) |
| s105 | 354 | update | `rec' = [rec EXCEPT ![g] = RecOf(g)]` | live | equivalent | small: same graph (62404 states, 221026 steps); join: same graph (70480 states, 303048 steps); grow-crash: same graph (41165 states, 138392 steps) |
| s106 | 362 | guard | `Up(m)` | env | env: not mutated |  |
| s107 | 363 | guard | `Box(m) = 1` | env | env: not mutated |  |
| s108 | 364 | guard | `dhost = 0` | live | **rule** | small: Settles |
| s109 | 365 | update | `dhost' = m` | live | **rule** | grow-crash: Settles |
| s110 | 372 | guard | `Up(m)` | env | env: not mutated |  |
| s111 | 373 | guard | `DirUp` | env | env: not mutated |  |
| s112 | 374 | guard | `disk[m].k = "id"` | live | **rule** | small: PlacedHold |
| s113 | 375 | guard | `~dl[m]` | live | **rule** | small: Settles |
| s114 | 376 | update | `dl' = [dl EXCEPT ![m] = TRUE]` | live | **rule** | small: Settles |
| s115 | 377 | update | `en' = en \cup {m}` | live | **rule** | small: Rest |
| s116 | 378 | update | `eno' = eno \ {m}` | live | **rule** | grow-crash: Rest |
| s117 | 384 | guard | `DirUp` | env | env: not mutated |  |
| s118 | 385 | guard | `m \in old` | live | **rule** | small: Settles |
| s119 | 386 | update | `old' = old \ {m}` | live | **rule** | grow-crash: Settles |
| s120 | 387 | update | `en' = en \ (eno \cap {m})` | live | **rule** | grow-crash: Rest |
| s121 | 388 | update | `eno' = eno \ {m}` | live | survived | small: same graph (62404 states, 221026 steps); join: same graph (70480 states, 303048 steps); grow-crash: 41165 states, mutant 42924 |

## The mutants of the rules

| mutant | kind | line | change | class | caught by, or the check |
|---|---|---|---|---|---|
| s002.drop | drop-guard | 171 | drop: OneBox(m) | caught | join: OneId |
| s003.drop | drop-guard | 172 | drop: disk[m].k = "none" | caught | small: PlacedHold |
| s004.drop | drop-update | 173 | drop: disk' = [disk EXCEPT ![m] = [k \|-> "cand", v \|-> m]] | caught | small: Settles |
| s006.drop | drop-guard | 179 | drop: disk[m].k = "cand" | caught | join: OneId |
| s007.drop | drop-guard | 180 | drop: store[Box(m)] = 0 | caught | small: OneId |
| s008.drop | drop-update | 181 | drop: store' = [store EXCEPT ![Box(m)] = disk[m].v] | caught | small: Settles |
| s010.drop | drop-guard | 191 | drop: disk[m].k = "cand" | caught | small: OneLog |
| s011.drop | drop-guard | 192 | drop: store[Box(m)] = disk[m].v | caught | small: OneId |
| s012.drop | drop-update | 193 | drop: disk' = [disk EXCEPT ![m] = [k \|-> "id", v \|-> disk[m].v]] | caught | small: PlacedHold |
| s013.drop | drop-update | 194 | drop: voters' = [voters EXCEPT ![0] = {m}] | caught | small: LeadVoter |
| s014.drop | drop-update | 195 | drop: lead' = [lead EXCEPT ![0] = m] | caught | small: HomeFirst |
| s015.drop | drop-update | 196 | drop: place' = [place EXCEPT ![0] = <<m>>] | caught | small: HomeFirst |
| s017.drop | drop-update | 198 | drop: table' = TRUE | caught | small: HomeFirst |
| s018.drop | drop-update | 199 | drop: opened' = [opened EXCEPT ![0] = ~SlotRule] | caught | small: Rest |
| s019.drop | drop-update | 200 | drop: rec' = [g \in Groups \|-> [fv \|-> m, p \|-> 0]] | caught | small: HomeFirst |
| s023.drop | drop-guard | 209 | drop: store[Box(m)] # 0 | caught | small: OneId |
| s024.drop | drop-guard | 210 | drop: store[Box(m)] # disk[m].v | caught | small: Rest |
| s025.drop | drop-update | 211 | drop: disk' = [disk EXCEPT ![m] = [k \|-> "id", v \|-> store[Box(m)]]] | caught | small: Settles |
| s028.drop | drop-guard | 220 | drop: disk[m].k = "none" | caught | join: Settles |
| s031.drop | drop-guard | 223 | drop: Answer(a).p = 1 | caught | join: OneId |
| s032.drop | drop-guard | 224 | drop: Answer(a).n = 1 | caught | join: OneId |
| s033.drop | drop-update | 225 | drop: disk' = [disk EXCEPT ![m] = [k \|-> "id", v \|-> Answer(a).id]] | caught | join: Settles |
| s036.drop | drop-guard | 232 | drop: rec[g].fv = m | caught | small: PlacedHold |
| s037.drop | drop-guard | 233 | drop: g \notin holds[m] | caught | small: OneLog |
| s038.drop | drop-update | 234 | drop: holds' = [holds EXCEPT ![m] = @ \cup {g}] | caught | small: OneLog |
| s039.drop | drop-update | 235 | drop: voters' = [voters EXCEPT ![g] = {m}] | caught | small: LeadVoter |
| s040.drop | drop-update | 236 | drop: lead' = [lead EXCEPT ![g] = m] | caught | small: Rest |
| s042.drop | drop-update | 238 | drop: opened' = [opened EXCEPT ![g] = ~SlotRule] | caught | small: Rest |
| s045.drop | drop-guard | 249 | drop: SlotRule | frame-dead | counted at 3 |
| s046.drop | drop-guard | 250 | drop: ~opened[g] | frame-dead | counted at 3 |
| s047.drop | drop-guard | 251 | drop: Cardinality(voters[g]) >= Need(g) | frame-dead | counted at 3 |
| s047.flip1 | flip | 251 | >= to > in: /\ Cardinality(voters[g]) >= Need(g) | frame-dead | counted at 3 |
| s048.drop | drop-update | 252 | drop: opened' = [opened EXCEPT ![g] = TRUE] | frame-dead | counted at 3 |
| s052.drop | drop-guard | 264 | drop: Len(P) > Len(place[g]) | caught | small: Settles |
| s052.flip1 | flip | 264 | > to >= in: /\ Len(P) > Len(place[g]) | caught | small: Settles |
| s054.drop | drop-guard | 266 | drop: Set(P) \subseteq Reached(g) | caught | small: PlacedHold |
| s056.drop | drop-update | 268 | drop: place' = [place EXCEPT ![g] = P] | caught | small: PrefPlaced |
| s058.drop | drop-update | 275 | drop: pref' = [pref EXCEPT ![g] = Choose(g, P)] | caught | small: Rest |
| s062.drop | drop-guard | 288 | drop: m \in en \cup Members | caught | small: PlacedHold |
| s063.drop | drop-guard | 289 | drop: m \notin rch | caught | small: Settles |
| s065.drop | drop-update | 291 | drop: rch' = rch \cup {m} | caught | small: Settles |
| s066.drop | drop-update | 292 | drop: gone' = gone \ {m} | caught | grow-crash: NoChurn |
| s069.drop | drop-guard | 299 | drop: m \notin voters[g] \cup learners[g] | caught | small: NoChurn |
| s070.drop | drop-guard | 300 | drop: m \in rch | caught | grow-crash: NoChurn |
| s072.drop | drop-update | 302 | drop: learners' = [learners EXCEPT ![g] = @ \cup {m}] | caught | small: NoChurn |
| s075.drop | drop-guard | 311 | drop: m \in learners[g] | caught | small: NoChurn |
| s076.drop | drop-guard | 312 | drop: m \in caught[g] | caught | small: B2B |
| s078.drop | drop-guard | 314 | drop: Cardinality(voters[g]) = 1 => Set(place[g]) \ voters[g] \subseteq caught[g] | caught | small: B2B |
| s079.drop | drop-guard | 315 | drop: GrowFix /\ Cardinality(voters[g]) = 1 => Len(place[g]) = 3 \/ Cardinality(Known(g)) <= 2 | caught | grow-crash: NoChurn |
| s079.flip1 | flip | 315 | <= to < in: /\ GrowFix /\ Cardinality(voters[g]) = 1 => Len(place[g]) = 3 \/ Ca... | survived | small: 62404 states, mutant 42772 |
| s081.drop | drop-update | 317 | drop: voters' = [voters EXCEPT ![g] = @ \cup {m}] | caught | small: NoChurn |
| s082.drop | drop-update | 318 | drop: learners' = [learners EXCEPT ![g] = @ \ {m}] | caught | small: NoChurn |
| s085.drop | drop-guard | 326 | drop: Cardinality(voters[g]) = 2 | caught | grow-crash: NoChurn |
| s086.drop | drop-guard | 327 | drop: Cardinality(LiveCand(g)) < 3 | caught | small: NoChurn |
| s086.flip1 | flip | 327 | < to <= in: /\ Cardinality(LiveCand(g)) < 3 | caught | small: NoChurn |
| s087.drop | drop-guard | 328 | drop: Cardinality(Known(g)) > 2 | caught | small: NoChurn |
| s087.flip1 | flip | 328 | > to >= in: /\ Cardinality(Known(g)) > 2 | caught | small: NoChurn |
| s088.drop | drop-guard | 329 | drop: m \in voters[g] | caught | grow-crash: NoChurn |
| s089.drop | drop-guard | 330 | drop: m # lead[g] | caught | grow-crash: LeadVoter |
| s091.drop | drop-update | 332 | drop: voters' = [voters EXCEPT ![g] = @ \ {m}] | caught | grow-crash: NoChurn |
| s095.drop | drop-guard | 340 | drop: m \in learners[g] | caught | grow-crash: NoChurn |
| s096.drop | drop-guard | 341 | drop: m \in gone | caught | small: NoChurn |
| s098.drop | drop-update | 343 | drop: learners' = [learners EXCEPT ![g] = @ \ {m}] | caught | grow-crash: NoChurn |
| s108.drop | drop-guard | 364 | drop: dhost = 0 | caught | small: Settles |
| s109.drop | drop-update | 365 | drop: dhost' = m | caught | grow-crash: Settles |
| s112.drop | drop-guard | 374 | drop: disk[m].k = "id" | caught | small: PlacedHold |
| s113.drop | drop-guard | 375 | drop: ~dl[m] | caught | small: Settles |
| s114.drop | drop-update | 376 | drop: dl' = [dl EXCEPT ![m] = TRUE] | caught | small: Settles |
| s115.drop | drop-update | 377 | drop: en' = en \cup {m} | caught | small: Rest |
| s116.drop | drop-update | 378 | drop: eno' = eno \ {m} | caught | grow-crash: Rest |
| s118.drop | drop-guard | 385 | drop: m \in old | caught | small: Settles |
| s119.drop | drop-update | 386 | drop: old' = old \ {m} | caught | grow-crash: Settles |
| s120.drop | drop-update | 387 | drop: en' = en \ (eno \cap {m}) | caught | grow-crash: Rest |
