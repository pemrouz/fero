# Mutants of Repair

Made by `models/tools/mutants.py` (decision V5-62; REQUIREMENTS DEV-03, counted by DEV-10 (c) and (d)). `mutants.json` beside this file holds every run, with its TLC line.

- Model: `Repair.tla`
- Bounds, in the order run: `calm` (275663 states), `small` (500464 states), `wire` (73716 states)
- A run that passes 10 times the model's states on its bound, with nothing broken, is unbounded. Limit: 1800 s a run. TLC workers: 1. TLC 2026.12.16.022133.

**ok: caught 21 of 21 (100.0 %), bar 85 %; flips and swaps 0 of 0 (-).** Rules 21, made 21, equivalent 0, frame-dead 0. A rule's own drop is caught by construction, so the bar is read on the whole, and the flips and swaps are also given apart.

| kind | made | frame-dead | equivalent | scored | caught | ill-formed | unbounded | timeout | tlc-failed | survived | caught of scored |
|---|---|---|---|---|---|---|---|---|---|---|---|
| drops (guards and updates) | 21 | 0 | 0 | 21 | 21 | 0 | 0 | 0 | 0 | 0 | 100.0 % |
| flips and swaps | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | - |
| **all** | 21 | 0 | 0 | 21 | 21 | 0 | 0 | 0 | 0 | 0 | 100.0 % |

Not the score: with ill-formed and unbounded counted as caught, 21 of 21.

## The sites and the ablation

Each guard and update dropped alone. A site is a rule only if a property then fails.

| site | line | kind | text | tag | drop | caught by, or the check |
|---|---|---|---|---|---|---|
| s01 | 207 | guard | `~up[i]` | env | env: not mutated |  |
| s02 | 208 | guard | `~gone[i]` | env | env: not mutated |  |
| s03 | 209 | guard | `i \in Back` | env | env: not mutated |  |
| s04 | 210 | guard | `~Taints(i)` | env | env: not mutated |  |
| s05 | 211 | guard | `~tear[i]` | env | env: not mutated |  |
| s06 | 212 | update | `up' = [up EXCEPT ![i] = TRUE]` | env | env: not mutated |  |
| s07 | 213 | update | `log' = [log EXCEPT ![i] = SubSeq(@, 1, Kept(i))]` | env | env: not mutated |  |
| s08 | 214 | update | `db' = [db EXCEPT ![i] = {k \in @ : k <= Kept(i)}]` | env | env: not mutated |  |
| s09 | 215 | update | `dh' = [dh EXCEPT ![i] = {k \in @ : k <= Kept(i)}]` | env | env: not mutated |  |
| s10 | 216 | update | `after' = [after EXCEPT ![i] = @ /\ ~EndBad(i)]` | env | env: not mutated |  |
| s11 | 217 | update | `nb' = [nb EXCEPT ![i] = Below(i)]` | env | env: not mutated |  |
| s12 | 218 | update | `mark' = [mark EXCEPT ![i] = BootMarks(i)]` | live | **rule** | calm: ApplySame |
| s13 | 219 | update | `mf' = [mf EXCEPT ![i] = Below(i) \cup {k \in @ : k <= Kept(i)}]` | live | survived | calm: 275663 states, mutant 279161 |
| s14 | 220 | update | `uns' = [uns EXCEPT ![i] = IF Unsure(i) THEN Len(log[i]) ELSE @]` | live | **rule** | small: LeaderHasAll |
| s15 | 221 | update | `fl' = [fl EXCEPT ![i] = IF Power > 0 THEN Kept(i) ELSE @]` | env | env: not mutated |  |
| s16 | 222 | update | `ways' = IF Track /\ EndBad(i) /\ ~HeadEnd(i) THEN ways \cup {"cut"} \cup (IF Len(log[i]...` | env | env: not mutated |  |
| s17 | 232 | guard | `RB` | env | env: not mutated |  |
| s18 | 233 | guard | `up[i]` | env | env: not mutated |  |
| s19 | 234 | guard | `k \in db[i]` | env | env: not mutated |  |
| s20 | 235 | guard | `k \notin mark[i]` | env | env: not mutated |  |
| s21 | 236 | update | `nb' = [nb EXCEPT ![i] = @ \cup {k}]` | env | env: not mutated |  |
| s22 | 237 | update | `mark' = [mark EXCEPT ![i] = @ \cup {k}]` | live | **rule** | calm: NoStuck |
| s23 | 238 | update | `mf' = [mf EXCEPT ![i] = @ \cup {k}]` | live | survived | calm: 275663 states, mutant 277805 |
| s24 | 243 | guard | `"step" \in Fix` | env | env: not mutated |  |
| s25 | 244 | guard | `lead[l]` | env | env: not mutated |  |
| s26 | 245 | guard | `mark[l] # {}` | live | **rule** | calm: NoStuck |
| s27 | 246 | update | `lead' = [lead EXCEPT ![l] = FALSE]` | live | **rule** | calm: NoStuck |
| s28 | 257 | guard | `~HasLeader` | env | env: not mutated |  |
| s29 | 258 | guard | `c \in cfg` | env | env: not mutated |  |
| s30 | 259 | guard | `c \in Q` | env | env: not mutated |  |
| s31 | 260 | guard | `Q \subseteq cfg` | env | env: not mutated |  |
| s32 | 261 | guard | `Maj(Q)` | env | env: not mutated |  |
| s33 | 262 | guard | `\A q \in Q : up[q]` | env | env: not mutated |  |
| s34 | 263 | guard | `\A q \in Q : UpToDate(c, q)` | env | env: not mutated |  |
| s35 | 264 | guard | `NewTerm <= MaxTerm` | env | env: not mutated |  |
| s36 | 265 | guard | `mark[c] = {}` | live | **rule** | calm: NoStuck |
| s37 | 266 | guard | `uns[c] = 0` | live | **rule** | calm: NoStuck |
| s38 | 267 | guard | `\A q \in Q \ {c} : mark[q] = {} \/ "head" \in Fix` | live | survived | calm: 275663 states, mutant 302593 |
| s39 | 268 | guard | `\A q \in Q \ {c} : uns[q] = 0 \/ Swap(c)` | live | **rule** | small: LeaderHasAll |
| s40 | 269 | update | `term' = [i \in M \|-> IF i \in Hears THEN NewTerm ELSE term[i]]` | env | env: not mutated |  |
| s41 | 270 | update | `lead' = [i \in M \|-> i = c]` | env | env: not mutated |  |
| s42 | 271 | update | `log' = [log EXCEPT ![c] = Append(@, [t \|-> NewTerm, v \|-> 0])]` | env | env: not mutated |  |
| s43 | 272 | update | `after' = [i \in M \|-> IF i = c THEN FALSE ELSE IF i \in Hears THEN TRUE ELSE after[i]]` | env | env: not mutated |  |
| s44 | 280 | guard | `lead[l]` | env | env: not mutated |  |
| s45 | 281 | guard | `up[l]` | env | env: not mutated |  |
| s46 | 282 | guard | `f \in (cfg \cup lrn) \ {l}` | env | env: not mutated |  |
| s47 | 283 | guard | `up[f]` | env | env: not mutated |  |
| s48 | 284 | guard | `term[f] <= term[l]` | env | env: not mutated |  |
| s49 | 285 | update | `log' = [log EXCEPT ![f] = NewLog(l, f)]` | env | env: not mutated |  |
| s50 | 286 | update | `cmt' = [cmt EXCEPT ![f] = NewCmt(l, f)]` | env | env: not mutated |  |
| s51 | 287 | update | `term' = [term EXCEPT ![f] = term[l]]` | env | env: not mutated |  |
| s52 | 288 | update | `after' = [after EXCEPT ![f] = IF NewCmt(l, f) # cmt[f] \/ term[l] # term[f] THEN TRUE \...` | env | env: not mutated |  |
| s53 | 290 | update | `db' = [db EXCEPT ![f] = Below0(@, Cut(l, f))]` | env | env: not mutated |  |
| s54 | 291 | update | `dh' = [dh EXCEPT ![f] = Below0(@, Cut(l, f))]` | env | env: not mutated |  |
| s55 | 292 | update | `nb' = [nb EXCEPT ![f] = Below0(@, Cut(l, f))]` | env | env: not mutated |  |
| s56 | 293 | update | `pend' = [pend EXCEPT ![f] = {p \in @ : p[1] < Cut(l, f)}]` | env | env: not mutated |  |
| s57 | 294 | update | `done' = [done EXCEPT ![f] = Below0(@, Cut(l, f))]` | env | env: not mutated |  |
| s58 | 295 | update | `mark' = [mark EXCEPT ![f] = Below0(@, Cut(l, f))]` | live | **rule** | calm: RepairEnds |
| s59 | 296 | update | `mf' = [mf EXCEPT ![f] = Below0(@, Cut(l, f))]` | live | **rule** | calm: RepairEnds |
| s60 | 297 | update | `uns' = [uns EXCEPT ![f] = IF Upto(l) = Len(log[l]) THEN 0 ELSE @]` | live | **rule** | calm: NoStuck |
| s61 | 298 | update | `fl' = [fl EXCEPT ![f] = IF Power > 0 THEN Min(@, Cut(l, f) - 1) ELSE @]` | env | env: not mutated |  |
| s62 | 307 | guard | `up[f]` | env | env: not mutated |  |
| s63 | 308 | guard | `k \in mark[f]` | live | **rule** | calm: RepairEnds |
| s64 | 309 | guard | `~\E m \in net : m.ty = "Q" /\ m.fr = f /\ m.k = k` | env | env: not mutated |  |
| s65 | 310 | guard | `Cardinality(net \cup Asks(f, k)) <= MaxNet` | env | env: not mutated |  |
| s66 | 311 | update | `net' = net \cup Asks(f, k)` | live | **rule** | calm: NoStuck |
| s67 | 319 | guard | `m \in net` | env | env: not mutated |  |
| s68 | 320 | guard | `m.ty = "Q"` | env | env: not mutated |  |
| s69 | 321 | guard | `m.to = p` | env | env: not mutated |  |
| s70 | 322 | guard | `up[p]` | env | env: not mutated |  |
| s71 | 323 | guard | `m.k <= Len(log[p])` | env | env: not mutated |  |
| s72 | 324 | guard | `cmt[p] >= m.k \/ ("known" \in Fix /\ log[p][m.k].t = m.b.t)` | live | survived | calm: 275663 states, mutant 324880 |
| s73 | 325 | guard | `m.k \notin mark[p]` | live | equivalent | calm: same graph (275663 states, 1056666 steps); small: same graph (500464 states, 2283538 steps); wire: same graph (73716 states, 409344 steps) |
| s74 | 326 | update | `net' = (net \ {m}) \cup {Rep(p, m.fr, m.k, Serve(p, m.k))}` | live | **rule** | calm: NoStuck |
| s75 | 334 | guard | `m \in net` | env | env: not mutated |  |
| s76 | 335 | guard | `m.ty = "A"` | env | env: not mutated |  |
| s77 | 336 | guard | `m.to = f` | env | env: not mutated |  |
| s78 | 337 | guard | `up[f]` | env | env: not mutated |  |
| s79 | 338 | guard | `m.k \in mark[f]` | live | survived | calm: 275663 states, mutant 630183 |
| s80 | 339 | guard | `m.b.ok` | live | **rule** | wire: ApplySame |
| s81 | 340 | guard | `"term" \notin Fix \/ m.b.t = TermAt(f, m.k)` | live | **rule** | calm: LogMatch |
| s82 | 341 | update | `pend' = [pend EXCEPT ![f] = @ \cup {<<m.k, m.b>>}]` | live | **rule** | calm: NoStuck |
| s83 | 342 | update | `done' = [done EXCEPT ![f] = @ \cup {m.k}]` | live | **rule** | calm: RepairEnds |
| s84 | 343 | update | `nb' = [nb EXCEPT ![f] = IF m.b.ok THEN @ \ {m.k} ELSE @ \cup {m.k}]` | env | env: not mutated |  |
| s85 | 344 | update | `ways' = IF ~Track THEN ways \* env ELSE IF m.fr \notin cfg \/ m.fr \in lrn THEN ways \c...` | env | env: not mutated |  |
| s86 | 352 | guard | `up[f]` | env | env: not mutated |  |
| s87 | 353 | guard | `k \in mark[f]` | env | env: not mutated |  |
| s88 | 354 | guard | `k \in done[f]` | live | **rule** | calm: NoStuck |
| s89 | 355 | guard | `\A p \in pend[f] : p[1] # k` | live | **rule** | calm: NoStuck |
| s90 | 356 | update | `mark' = [mark EXCEPT ![f] = @ \ {k}]` | live | **rule** | calm: RepairEnds |
| s91 | 357 | update | `mf' = [mf EXCEPT ![f] = @ \ {k}]` | live | survived | calm: 275663 states, mutant 299947 |
| s92 | 358 | update | `done' = [done EXCEPT ![f] = @ \ {k}]` | env | env: not mutated |  |
| s93 | 359 | update | `ways' = Note("repair")` | env | env: not mutated |  |

## The mutants of the rules

| mutant | kind | line | change | class | caught by, or the check |
|---|---|---|---|---|---|
| s12.drop | drop-update | 218 | drop: mark' = [mark EXCEPT ![i] = BootMarks(i)] | caught | calm: ApplySame |
| s14.drop | drop-update | 220 | drop: uns' = [uns EXCEPT ![i] = IF Unsure(i) THEN Len(log[i]) ELSE @] | caught | small: LeaderHasAll |
| s22.drop | drop-update | 237 | drop: mark' = [mark EXCEPT ![i] = @ \cup {k}] | caught | calm: NoStuck |
| s26.drop | drop-guard | 245 | drop: mark[l] # {} | caught | calm: NoStuck |
| s27.drop | drop-update | 246 | drop: lead' = [lead EXCEPT ![l] = FALSE] | caught | calm: NoStuck |
| s36.drop | drop-guard | 265 | drop: mark[c] = {} | caught | calm: NoStuck |
| s37.drop | drop-guard | 266 | drop: uns[c] = 0 | caught | calm: NoStuck |
| s39.drop | drop-guard | 268 | drop: \A q \in Q \ {c} : uns[q] = 0 \/ Swap(c) | caught | small: LeaderHasAll |
| s58.drop | drop-update | 295 | drop: mark' = [mark EXCEPT ![f] = Below0(@, Cut(l, f))] | caught | calm: RepairEnds |
| s59.drop | drop-update | 296 | drop: mf' = [mf EXCEPT ![f] = Below0(@, Cut(l, f))] | caught | calm: RepairEnds |
| s60.drop | drop-update | 297 | drop: uns' = [uns EXCEPT ![f] = IF Upto(l) = Len(log[l]) THEN 0 ELSE @] | caught | calm: NoStuck |
| s63.drop | drop-guard | 308 | drop: k \in mark[f] | caught | calm: RepairEnds |
| s66.drop | drop-update | 311 | drop: net' = net \cup Asks(f, k) | caught | calm: NoStuck |
| s74.drop | drop-update | 326 | drop: net' = (net \ {m}) \cup {Rep(p, m.fr, m.k, Serve(p, m.k))} | caught | calm: NoStuck |
| s80.drop | drop-guard | 339 | drop: m.b.ok | caught | wire: ApplySame |
| s81.drop | drop-guard | 340 | drop: "term" \notin Fix \/ m.b.t = TermAt(f, m.k) | caught | calm: LogMatch |
| s82.drop | drop-update | 341 | drop: pend' = [pend EXCEPT ![f] = @ \cup {<<m.k, m.b>>}] | caught | calm: NoStuck |
| s83.drop | drop-update | 342 | drop: done' = [done EXCEPT ![f] = @ \cup {m.k}] | caught | calm: RepairEnds |
| s88.drop | drop-guard | 354 | drop: k \in done[f] | caught | calm: NoStuck |
| s89.drop | drop-guard | 355 | drop: \A p \in pend[f] : p[1] # k | caught | calm: NoStuck |
| s90.drop | drop-update | 356 | drop: mark' = [mark EXCEPT ![f] = @ \ {k}] | caught | calm: RepairEnds |
