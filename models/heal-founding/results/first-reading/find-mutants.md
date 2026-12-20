# Mutants of HealFind

Made by `models/tools/mutants.py` (decision V5-62; REQUIREMENTS DEV-03, counted by DEV-10 (c) and (d)). `mutants.json` beside this file holds every run, with its TLC line.

- Model: `models/heal-founding/HealFind.tla`
- Bounds, in the order run: `find-small` (77213 states), `find-steal` (42630 states)
- A run that passes 10 times the model's states on its bound, with nothing broken, is unbounded. Limit: 300 s a run. TLC workers: 1. TLC 2026.12.16.022133.

**ok: caught 16 of 16 (100.0 %), bar 85 %; flips and swaps 0 of 0 (-).** Rules 16, made 16, equivalent 0, frame-dead 0. A rule's own drop is caught by construction, so the bar is read on the whole, and the flips and swaps are also given apart.

| kind | made | frame-dead | equivalent | scored | caught | ill-formed | unbounded | timeout | tlc-failed | survived | caught of scored |
|---|---|---|---|---|---|---|---|---|---|---|---|
| drops (guards and updates) | 16 | 0 | 0 | 16 | 16 | 0 | 0 | 0 | 0 | 0 | 100.0 % |
| flips and swaps | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | - |
| **all** | 16 | 0 | 0 | 16 | 16 | 0 | 0 | 0 | 0 | 0 | 100.0 % |

Not the score: with ill-formed and unbounded counted as caught, 16 of 16.

## The sites and the ablation

Each guard and update dropped alone. A site is a rule only if a property then fails.

| site | line | kind | text | tag | drop | caught by, or the check |
|---|---|---|---|---|---|---|
| s01 | 122 | guard | `Up(m)` | env | env: not mutated |  |
| s02 | 123 | guard | `BoxOf(m) = d` | env | env: not mutated |  |
| s03 | 124 | guard | `~DirUp(d)` | live | survived | find-small: 77213 states, mutant 272681 |
| s04 | 125 | update | `dhost' = [dhost EXCEPT ![d] = m]` | live | survived | find-small: 77213 states, mutant 69937 |
| s05 | 126 | update | `cdirty' = TRUE` | env | env: not mutated |  |
| s06 | 131 | guard | `Up(m)` | env | env: not mutated |  |
| s07 | 132 | guard | `DirUp(d)` | env | env: not mutated |  |
| s08 | 133 | guard | `d \notin dl[m]` | live | equivalent | find-small: same graph (77213 states, 365969 steps); find-steal: same graph (42630 states, 193064 steps) |
| s09 | 134 | update | `dl' = [dl EXCEPT ![m] = @ \cup {d}]` | live | survived | find-small: 77213 states, mutant 963 |
| s10 | 140 | guard | `DirUp(d)` | env | env: not mutated |  |
| s11 | 141 | guard | `d \in dl[m]` | live | **rule** | find-small: Rest |
| s12 | 142 | guard | `m \in copy` | live | survived | find-small: 77213 states, mutant 331897 |
| s13 | 143 | guard | `d \notin ann[m]` | live | survived | find-small: 77213 states, mutant 77221 |
| s14 | 144 | update | `ann' = [ann EXCEPT ![m] = @ \cup {d}]` | live | **rule** | find-small: Rest |
| s15 | 145 | update | `er' = [er EXCEPT ![d] = @ \cup {m}]` | live | **rule** | find-small: Rest |
| s16 | 146 | update | `ero' = [ero EXCEPT ![d] = @ \ {m}]` | live | **rule** | find-small: Rest |
| s17 | 147 | update | `cdirty' = TRUE` | env | env: not mutated |  |
| s18 | 152 | guard | `DirUp(d)` | env | env: not mutated |  |
| s19 | 153 | guard | `d \in ann[m]` | live | survived | find-small: 77213 states, mutant 77717 |
| s20 | 154 | guard | `m \notin copy` | live | survived | find-small: 77213 states, mutant 88105 |
| s21 | 155 | update | `ann' = [ann EXCEPT ![m] = @ \ {d}]` | live | survived | find-small: 77213 states, mutant 87937 |
| s22 | 156 | update | `er' = [er EXCEPT ![d] = @ \ {m}]` | live | **rule** | find-small: Rest |
| s23 | 157 | update | `cdirty' = TRUE` | env | env: not mutated |  |
| s24 | 163 | guard | `DirUp(d)` | env | env: not mutated |  |
| s25 | 164 | guard | `m \in old[d]` | live | survived | find-small: 77213 states, mutant 77717 |
| s26 | 165 | update | `old' = [old EXCEPT ![d] = @ \ {m}]` | live | survived | find-small: 77213 states, mutant 75029 |
| s27 | 166 | update | `er' = [er EXCEPT ![d] = @ \ (ero[d] \cap {m})]` | live | **rule** | find-small: Rest |
| s28 | 167 | update | `ero' = [ero EXCEPT ![d] = @ \ {m}]` | live | survived | find-small: 77213 states, mutant 83093 |
| s29 | 168 | update | `cdirty' = TRUE` | env | env: not mutated |  |
| s30 | 176 | guard | `clink = 0` | live | survived | find-small: 77213 states, mutant 82512 |
| s31 | 177 | guard | `cnext = 0` | live | survived | find-small: same graph (77213 states, 365969 steps); find-steal: 42630 states each; only in the model 0 states, 0 steps; only in the mutant 0 states, 5768 steps |
| s32 | 178 | guard | `~cwait` | live | equivalent | find-small: same graph (77213 states, 365969 steps); find-steal: same graph (42630 states, 193064 steps) |
| s33 | 179 | guard | `a \in cknown` | live | survived | find-small: 77213 states, mutant 345325 |
| s34 | 180 | guard | `a \notin cfail` | live | survived | find-small: 77213 states, mutant 85619 |
| s35 | 181 | update | `cnext' = a` | live | survived | find-small: 77213 states, mutant 74851 |
| s36 | 186 | guard | `clink = 0` | live | equivalent | find-small: same graph (77213 states, 365969 steps); find-steal: same graph (42630 states, 193064 steps) |
| s37 | 187 | guard | `cnext = 0` | live | survived | find-small: 77213 states each; only in the model 0 states, 0 steps; only in the mutant 0 states, 23096 steps |
| s38 | 188 | guard | `~cwait` | live | **rule** | find-steal: Rest |
| s39 | 189 | guard | `cknown \subseteq cfail` | live | survived | find-small: 77213 states, mutant 101401 |
| s40 | 190 | guard | `DirUp(d)` | env | env: not mutated |  |
| s41 | 191 | guard | `a \in Listing(d)` | live | **rule** | find-steal: RightId |
| s42 | 192 | guard | `a \notin cfail` | live | survived | find-small: 77213 states, mutant 115361 |
| s43 | 193 | update | `cnext' = a` | live | survived | find-small: 77213 states, mutant 2496 |
| s44 | 199 | guard | `clink = 0` | live | equivalent | find-small: same graph (77213 states, 365969 steps); find-steal: same graph (42630 states, 193064 steps) |
| s45 | 200 | guard | `cnext = 0` | live | **rule** | find-small: Rest |
| s46 | 201 | guard | `~cwait` | live | equivalent | find-small: same graph (77213 states, 365969 steps); find-steal: same graph (42630 states, 193064 steps) |
| s47 | 202 | guard | `cknown \subseteq cfail` | live | survived | find-small: 77213 states, mutant 77650 |
| s48 | 203 | guard | `\A d \in Dirs : ~DirUp(d) \/ Listing(d) \subseteq cfail` | live | **rule** | find-small: Rest |
| s49 | 204 | update | `cwait' = TRUE` | live | survived | find-small: 77213 states, mutant 52348 |
| s50 | 210 | guard | `cwait` | live | survived | find-small: 77213 states, mutant 107530 |
| s51 | 211 | guard | `cdirty` | env | env: not mutated |  |
| s52 | 212 | update | `cwait' = FALSE` | live | **rule** | find-small: Rest |
| s53 | 213 | update | `cfail' = {}` | live | **rule** | find-small: Rest |
| s54 | 214 | update | `cdirty' = FALSE` | env | env: not mutated |  |
| s55 | 220 | guard | `cnext # 0` | live | ill-formed | find-small: java.lang.RuntimeException : Attempted to apply function: <<"up", "up", "up">> to argument 0, which is not in the domain of the function. |
| s56 | 221 | guard | `Answer(cnext).p = 1` | live | **rule** | find-small: RightId |
| s57 | 222 | guard | `Answer(cnext).n = 1` | live | **rule** | find-small: RightId |
| s58 | 223 | guard | `cid = 0 \/ Answer(cnext).id = cid` | live | **rule** | find-steal: RightId |
| s59 | 224 | update | `clink' = cnext` | live | survived | find-small: 77213 states, mutant 76734 |
| s60 | 225 | update | `cnext' = 0` | live | survived | find-small: 77213 states, mutant 80417 |
| s61 | 226 | update | `cid' = Answer(cnext).id` | live | survived | find-small: 77213 states each; only in the model 30229 states, 139801 steps; only in the mutant 30229 states, 139801 steps |
| s62 | 227 | update | `cknown' = Members` | live | survived | find-small: 77213 states, mutant 118745 |
| s63 | 228 | update | `cfail' = {}` | live | survived | find-small: 77213 states, mutant 84591 |
| s64 | 233 | guard | `cnext # 0` | live | ill-formed | find-small: java.lang.RuntimeException : Attempted to apply function: <<"up", "up", "up">> to argument 0, which is not in the domain of the function. |
| s65 | 234 | guard | `~Good(cnext)` | live | **rule** | find-small: Rest |
| s66 | 235 | update | `cnext' = 0` | live | survived | find-small: 77213 states, mutant 25113 |
| s67 | 236 | update | `cfail' = cfail \cup {cnext}` | live | survived | find-small: 77213 states, mutant 16911 |
| s68 | 242 | guard | `clink # 0` | live | ill-formed | find-small: java.lang.RuntimeException : Attempted to apply function: <<"up", "up", "up">> to argument 0, which is not in the domain of the function. |
| s69 | 243 | guard | `Good(clink)` | live | survived | find-small: 77213 states, mutant 84669 |
| s70 | 244 | guard | `cknown # Members` | live | equivalent | find-small: same graph (77213 states, 365969 steps); find-steal: same graph (42630 states, 193064 steps) |
| s71 | 245 | update | `cknown' = Members` | live | equivalent | find-small: same graph (77213 states, 365969 steps); find-steal: same graph (42630 states, 193064 steps) |

## The mutants of the rules

| mutant | kind | line | change | class | caught by, or the check |
|---|---|---|---|---|---|
| s11.drop | drop-guard | 141 | drop: d \in dl[m] | caught | find-small: Rest |
| s14.drop | drop-update | 144 | drop: ann' = [ann EXCEPT ![m] = @ \cup {d}] | caught | find-small: Rest |
| s15.drop | drop-update | 145 | drop: er' = [er EXCEPT ![d] = @ \cup {m}] | caught | find-small: Rest |
| s16.drop | drop-update | 146 | drop: ero' = [ero EXCEPT ![d] = @ \ {m}] | caught | find-small: Rest |
| s22.drop | drop-update | 156 | drop: er' = [er EXCEPT ![d] = @ \ {m}] | caught | find-small: Rest |
| s27.drop | drop-update | 166 | drop: er' = [er EXCEPT ![d] = @ \ (ero[d] \cap {m})] | caught | find-small: Rest |
| s38.drop | drop-guard | 188 | drop: ~cwait | caught | find-steal: Rest |
| s41.drop | drop-guard | 191 | drop: a \in Listing(d) | caught | find-steal: RightId |
| s45.drop | drop-guard | 200 | drop: cnext = 0 | caught | find-small: Rest |
| s48.drop | drop-guard | 203 | drop: \A d \in Dirs : ~DirUp(d) \/ Listing(d) \subseteq cfail | caught | find-small: Rest |
| s52.drop | drop-update | 212 | drop: cwait' = FALSE | caught | find-small: Rest |
| s53.drop | drop-update | 213 | drop: cfail' = {} | caught | find-small: Rest |
| s56.drop | drop-guard | 221 | drop: Answer(cnext).p = 1 | caught | find-small: RightId |
| s57.drop | drop-guard | 222 | drop: Answer(cnext).n = 1 | caught | find-small: RightId |
| s58.drop | drop-guard | 223 | drop: cid = 0 \/ Answer(cnext).id = cid | caught | find-steal: RightId |
| s65.drop | drop-guard | 234 | drop: ~Good(cnext) | caught | find-small: Rest |
