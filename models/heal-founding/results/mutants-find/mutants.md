# Mutants of HealFind

Made by `models/tools/mutants.py` (decision V5-62; REQUIREMENTS DEV-03, counted by DEV-10 (c) and (d)). `mutants.json` beside this file holds every run, with its TLC line.

- Model: `models/heal-founding/HealFind.tla`
- Bounds, in the order run: `find-small` (77213 states), `find-steal` (42630 states)
- A run that passes 10 times the model's states on its bound, with nothing broken, is unbounded. Limit: 300 s a run. TLC workers: 1. TLC 2026.12.16.022133.

**ok: caught 41 of 41 (100.0 %), bar 85 %; flips and swaps 0 of 0 (-).** Rules 41, made 41, equivalent 0, frame-dead 0. A rule's own drop is caught by construction, so the bar is read on the whole, and the flips and swaps are also given apart.

| kind | made | frame-dead | equivalent | scored | caught | ill-formed | unbounded | timeout | tlc-failed | survived | caught of scored |
|---|---|---|---|---|---|---|---|---|---|---|---|
| drops (guards and updates) | 41 | 0 | 0 | 41 | 41 | 0 | 0 | 0 | 0 | 0 | 100.0 % |
| flips and swaps | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | - |
| **all** | 41 | 0 | 0 | 41 | 41 | 0 | 0 | 0 | 0 | 0 | 100.0 % |

Not the score: with ill-formed and unbounded counted as caught, 41 of 41.

## The sites and the ablation

Each guard and update dropped alone. A site is a rule only if a property then fails.

| site | line | kind | text | tag | drop | caught by, or the check |
|---|---|---|---|---|---|---|
| s01 | 122 | guard | `Up(m)` | env | env: not mutated |  |
| s02 | 123 | guard | `BoxOf(m) = d` | env | env: not mutated |  |
| s03 | 124 | guard | `~DirUp(d)` | live | **rule** | find-small: Settles |
| s04 | 125 | update | `dhost' = [dhost EXCEPT ![d] = m]` | live | **rule** | find-small: Settles |
| s05 | 126 | update | `cdirty' = TRUE` | env | env: not mutated |  |
| s06 | 131 | guard | `Up(m)` | env | env: not mutated |  |
| s07 | 132 | guard | `DirUp(d)` | env | env: not mutated |  |
| s08 | 133 | guard | `d \notin dl[m]` | live | **rule** | find-small: Settles |
| s09 | 134 | update | `dl' = [dl EXCEPT ![m] = @ \cup {d}]` | live | **rule** | find-small: Settles |
| s10 | 140 | guard | `DirUp(d)` | env | env: not mutated |  |
| s11 | 141 | guard | `d \in dl[m]` | live | **rule** | find-small: Rest |
| s12 | 142 | guard | `m \in copy` | live | **rule** | find-small: Settles |
| s13 | 143 | guard | `d \notin ann[m]` | live | **rule** | find-small: Settles |
| s14 | 144 | update | `ann' = [ann EXCEPT ![m] = @ \cup {d}]` | live | **rule** | find-small: Rest |
| s15 | 145 | update | `er' = [er EXCEPT ![d] = @ \cup {m}]` | live | **rule** | find-small: Rest |
| s16 | 146 | update | `ero' = [ero EXCEPT ![d] = @ \ {m}]` | live | **rule** | find-small: Rest |
| s17 | 147 | update | `cdirty' = TRUE` | env | env: not mutated |  |
| s18 | 152 | guard | `DirUp(d)` | env | env: not mutated |  |
| s19 | 153 | guard | `d \in ann[m]` | live | **rule** | find-small: Settles |
| s20 | 154 | guard | `m \notin copy` | live | **rule** | find-small: Settles |
| s21 | 155 | update | `ann' = [ann EXCEPT ![m] = @ \ {d}]` | live | **rule** | find-small: Settles |
| s22 | 156 | update | `er' = [er EXCEPT ![d] = @ \ {m}]` | live | **rule** | find-small: Rest |
| s23 | 157 | update | `cdirty' = TRUE` | env | env: not mutated |  |
| s24 | 163 | guard | `DirUp(d)` | env | env: not mutated |  |
| s25 | 164 | guard | `m \in old[d]` | live | **rule** | find-small: Settles |
| s26 | 165 | update | `old' = [old EXCEPT ![d] = @ \ {m}]` | live | **rule** | find-small: Settles |
| s27 | 166 | update | `er' = [er EXCEPT ![d] = @ \ (ero[d] \cap {m})]` | live | **rule** | find-small: Rest |
| s28 | 167 | update | `ero' = [ero EXCEPT ![d] = @ \ {m}]` | live | survived | find-small: 77213 states, mutant 83093 |
| s29 | 168 | update | `cdirty' = TRUE` | env | env: not mutated |  |
| s30 | 176 | guard | `clink = 0` | live | **rule** | find-small: Settles |
| s31 | 177 | guard | `cnext = 0` | live | **rule** | find-steal: Settles |
| s32 | 178 | guard | `~cwait` | live | equivalent | find-small: same graph (77213 states, 365969 steps); find-steal: same graph (42630 states, 193064 steps) |
| s33 | 179 | guard | `a \in cknown` | live | survived | find-small: 77213 states, mutant 345325 |
| s34 | 180 | guard | `a \notin cfail` | live | **rule** | find-small: Settles |
| s35 | 181 | update | `cnext' = a` | live | **rule** | find-small: Settles |
| s36 | 186 | guard | `clink = 0` | live | equivalent | find-small: same graph (77213 states, 365969 steps); find-steal: same graph (42630 states, 193064 steps) |
| s37 | 187 | guard | `cnext = 0` | live | **rule** | find-small: Settles |
| s38 | 188 | guard | `~cwait` | live | **rule** | find-steal: Rest |
| s39 | 189 | guard | `cknown \subseteq cfail` | live | survived | find-small: 77213 states, mutant 101401 |
| s40 | 190 | guard | `DirUp(d)` | env | env: not mutated |  |
| s41 | 191 | guard | `a \in Listing(d)` | live | **rule** | find-steal: RightId |
| s42 | 192 | guard | `a \notin cfail` | live | **rule** | find-small: Settles |
| s43 | 193 | update | `cnext' = a` | live | **rule** | find-small: Settles |
| s44 | 199 | guard | `clink = 0` | live | equivalent | find-small: same graph (77213 states, 365969 steps); find-steal: same graph (42630 states, 193064 steps) |
| s45 | 200 | guard | `cnext = 0` | live | **rule** | find-small: Rest |
| s46 | 201 | guard | `~cwait` | live | **rule** | find-small: Settles |
| s47 | 202 | guard | `cknown \subseteq cfail` | live | survived | find-small: 77213 states, mutant 77650 |
| s48 | 203 | guard | `\A d \in Dirs : ~DirUp(d) \/ Listing(d) \subseteq cfail` | live | **rule** | find-small: Rest |
| s49 | 204 | update | `cwait' = TRUE` | live | **rule** | find-small: Settles |
| s50 | 210 | guard | `cwait` | live | survived | find-small: 77213 states, mutant 107530 |
| s51 | 211 | guard | `cdirty` | env | env: not mutated |  |
| s52 | 212 | update | `cwait' = FALSE` | live | **rule** | find-small: Rest |
| s53 | 213 | update | `cfail' = {}` | live | **rule** | find-small: Rest |
| s54 | 214 | update | `cdirty' = FALSE` | env | env: not mutated |  |
| s55 | 220 | guard | `cnext # 0` | live | ill-formed | find-small: java.lang.RuntimeException : Attempted to apply function: <<"up", "up", "up">> to argument 0, which is not in the domain of the function. |
| s56 | 221 | guard | `Answer(cnext).p = 1` | live | **rule** | find-small: RightId |
| s57 | 222 | guard | `Answer(cnext).n = 1` | live | **rule** | find-small: RightId |
| s58 | 223 | guard | `cid = 0 \/ Answer(cnext).id = cid` | live | **rule** | find-steal: RightId |
| s59 | 224 | update | `clink' = cnext` | live | **rule** | find-small: Settles |
| s60 | 225 | update | `cnext' = 0` | live | **rule** | find-small: Settles |
| s61 | 226 | update | `cid' = Answer(cnext).id` | live | survived | find-small: 77213 states each; only in the model 30229 states, 139801 steps; only in the mutant 30229 states, 139801 steps |
| s62 | 227 | update | `cknown' = Members` | live | survived | find-small: 77213 states, mutant 118745 |
| s63 | 228 | update | `cfail' = {}` | live | survived | find-small: 77213 states, mutant 84591 |
| s64 | 233 | guard | `cnext # 0` | live | ill-formed | find-small: java.lang.RuntimeException : Attempted to apply function: <<"up", "up", "up">> to argument 0, which is not in the domain of the function. |
| s65 | 234 | guard | `~Good(cnext)` | live | **rule** | find-small: Rest |
| s66 | 235 | update | `cnext' = 0` | live | **rule** | find-small: Settles |
| s67 | 236 | update | `cfail' = cfail \cup {cnext}` | live | **rule** | find-small: Settles |
| s68 | 242 | guard | `clink # 0` | live | ill-formed | find-small: java.lang.RuntimeException : Attempted to apply function: <<"up", "up", "up">> to argument 0, which is not in the domain of the function. |
| s69 | 243 | guard | `Good(clink)` | live | survived | find-small: 77213 states, mutant 84669 |
| s70 | 244 | guard | `cknown # Members` | live | **rule** | find-small: Settles |
| s71 | 245 | update | `cknown' = Members` | live | equivalent | find-small: same graph (77213 states, 365969 steps); find-steal: same graph (42630 states, 193064 steps) |

## The mutants of the rules

| mutant | kind | line | change | class | caught by, or the check |
|---|---|---|---|---|---|
| s03.drop | drop-guard | 124 | drop: ~DirUp(d) | caught | find-small: Settles |
| s04.drop | drop-update | 125 | drop: dhost' = [dhost EXCEPT ![d] = m] | caught | find-small: Settles |
| s08.drop | drop-guard | 133 | drop: d \notin dl[m] | caught | find-small: Settles |
| s09.drop | drop-update | 134 | drop: dl' = [dl EXCEPT ![m] = @ \cup {d}] | caught | find-small: Settles |
| s11.drop | drop-guard | 141 | drop: d \in dl[m] | caught | find-small: Rest |
| s12.drop | drop-guard | 142 | drop: m \in copy | caught | find-small: Settles |
| s13.drop | drop-guard | 143 | drop: d \notin ann[m] | caught | find-small: Settles |
| s14.drop | drop-update | 144 | drop: ann' = [ann EXCEPT ![m] = @ \cup {d}] | caught | find-small: Rest |
| s15.drop | drop-update | 145 | drop: er' = [er EXCEPT ![d] = @ \cup {m}] | caught | find-small: Rest |
| s16.drop | drop-update | 146 | drop: ero' = [ero EXCEPT ![d] = @ \ {m}] | caught | find-small: Rest |
| s19.drop | drop-guard | 153 | drop: d \in ann[m] | caught | find-small: Settles |
| s20.drop | drop-guard | 154 | drop: m \notin copy | caught | find-small: Settles |
| s21.drop | drop-update | 155 | drop: ann' = [ann EXCEPT ![m] = @ \ {d}] | caught | find-small: Settles |
| s22.drop | drop-update | 156 | drop: er' = [er EXCEPT ![d] = @ \ {m}] | caught | find-small: Rest |
| s25.drop | drop-guard | 164 | drop: m \in old[d] | caught | find-small: Settles |
| s26.drop | drop-update | 165 | drop: old' = [old EXCEPT ![d] = @ \ {m}] | caught | find-small: Settles |
| s27.drop | drop-update | 166 | drop: er' = [er EXCEPT ![d] = @ \ (ero[d] \cap {m})] | caught | find-small: Rest |
| s30.drop | drop-guard | 176 | drop: clink = 0 | caught | find-small: Settles |
| s31.drop | drop-guard | 177 | drop: cnext = 0 | caught | find-steal: Settles |
| s34.drop | drop-guard | 180 | drop: a \notin cfail | caught | find-small: Settles |
| s35.drop | drop-update | 181 | drop: cnext' = a | caught | find-small: Settles |
| s37.drop | drop-guard | 187 | drop: cnext = 0 | caught | find-small: Settles |
| s38.drop | drop-guard | 188 | drop: ~cwait | caught | find-steal: Rest |
| s41.drop | drop-guard | 191 | drop: a \in Listing(d) | caught | find-steal: RightId |
| s42.drop | drop-guard | 192 | drop: a \notin cfail | caught | find-small: Settles |
| s43.drop | drop-update | 193 | drop: cnext' = a | caught | find-small: Settles |
| s45.drop | drop-guard | 200 | drop: cnext = 0 | caught | find-small: Rest |
| s46.drop | drop-guard | 201 | drop: ~cwait | caught | find-small: Settles |
| s48.drop | drop-guard | 203 | drop: \A d \in Dirs : ~DirUp(d) \/ Listing(d) \subseteq cfail | caught | find-small: Rest |
| s49.drop | drop-update | 204 | drop: cwait' = TRUE | caught | find-small: Settles |
| s52.drop | drop-update | 212 | drop: cwait' = FALSE | caught | find-small: Rest |
| s53.drop | drop-update | 213 | drop: cfail' = {} | caught | find-small: Rest |
| s56.drop | drop-guard | 221 | drop: Answer(cnext).p = 1 | caught | find-small: RightId |
| s57.drop | drop-guard | 222 | drop: Answer(cnext).n = 1 | caught | find-small: RightId |
| s58.drop | drop-guard | 223 | drop: cid = 0 \/ Answer(cnext).id = cid | caught | find-steal: RightId |
| s59.drop | drop-update | 224 | drop: clink' = cnext | caught | find-small: Settles |
| s60.drop | drop-update | 225 | drop: cnext' = 0 | caught | find-small: Settles |
| s65.drop | drop-guard | 234 | drop: ~Good(cnext) | caught | find-small: Rest |
| s66.drop | drop-update | 235 | drop: cnext' = 0 | caught | find-small: Settles |
| s67.drop | drop-update | 236 | drop: cfail' = cfail \cup {cnext} | caught | find-small: Settles |
| s70.drop | drop-guard | 244 | drop: cknown # Members | caught | find-small: Settles |
