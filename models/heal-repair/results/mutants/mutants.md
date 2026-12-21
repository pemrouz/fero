# Mutants of Repair

Made by `models/tools/mutants.py` (decision V5-62; REQUIREMENTS DEV-03, counted by DEV-10 (c) and (d)). `mutants.json` beside this file holds every run, with its TLC line.

- Model: `Repair.tla`
- Bounds, in the order run: `calm` (275663 states), `small` (500464 states), `wire` (73716 states)
- A run that passes 10 times the model's states on its bound, with nothing broken, is unbounded. Limit: 600 s a run. TLC workers: 1. TLC 2026.12.16.022133.

**FAIL: ablation unfinished: line 208 (timeout), line 224 (timeout), line 265 (timeout), line 297 (timeout), line 311 (timeout); run them again with more time or memory.**

**FAIL: caught 12 of 12 (100.0 %), bar 85 %; flips and swaps 0 of 0 (-).** Rules 12, made 12, equivalent 0, frame-dead 0. A rule's own drop is caught by construction, so the bar is read on the whole, and the flips and swaps are also given apart.

| kind | made | frame-dead | equivalent | scored | caught | ill-formed | unbounded | timeout | tlc-failed | survived | caught of scored |
|---|---|---|---|---|---|---|---|---|---|---|---|
| drops (guards and updates) | 12 | 0 | 0 | 12 | 12 | 0 | 0 | 0 | 0 | 0 | 100.0 % |
| flips and swaps | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | - |
| **all** | 12 | 0 | 0 | 12 | 12 | 0 | 0 | 0 | 0 | 0 | 100.0 % |

Not the score: with ill-formed and unbounded counted as caught, 12 of 12.

## The sites and the ablation

Each guard and update dropped alone. A site is a rule only if a property then fails.

| site | line | kind | text | tag | drop | caught by, or the check |
|---|---|---|---|---|---|---|
| s01 | 172 | guard | `~up[i]` | env | env: not mutated |  |
| s02 | 173 | guard | `~gone[i]` | env | env: not mutated |  |
| s03 | 174 | guard | `i \in Back` | env | env: not mutated |  |
| s04 | 175 | guard | `~Taints(i)` | env | env: not mutated |  |
| s05 | 176 | update | `up' = [up EXCEPT ![i] = TRUE]` | env | env: not mutated |  |
| s06 | 177 | update | `log' = [log EXCEPT ![i] = SubSeq(@, 1, Kept(i))]` | env | env: not mutated |  |
| s07 | 178 | update | `db' = [db EXCEPT ![i] = {k \in @ : k <= Kept(i)}]` | env | env: not mutated |  |
| s08 | 179 | update | `dh' = [dh EXCEPT ![i] = {k \in @ : k <= Kept(i)}]` | env | env: not mutated |  |
| s09 | 180 | update | `after' = [after EXCEPT ![i] = @ /\ ~EndBad(i)]` | env | env: not mutated |  |
| s10 | 181 | update | `nb' = [nb EXCEPT ![i] = Below(i)]` | env | env: not mutated |  |
| s11 | 182 | update | `mark' = [mark EXCEPT ![i] = BootMarks(i)]` | live | **rule** | calm: ApplySame |
| s12 | 183 | update | `mf' = [mf EXCEPT ![i] = Below(i) \cup {k \in @ : k <= Kept(i)}]` | live | survived | calm: 275663 states, mutant 279161 |
| s13 | 184 | update | `uns' = [uns EXCEPT ![i] = IF "end" \in Fix /\ EndBad(i) THEN Len(log[i]) ELSE @]` | live | **rule** | small: LeaderHasAll |
| s14 | 185 | update | `ways' = IF Track /\ EndBad(i) THEN ways \cup {"cut"} \* env ELSE IF Track /\ cw[i] /\ B...` | env | env: not mutated |  |
| s15 | 195 | guard | `RB` | env | env: not mutated |  |
| s16 | 196 | guard | `up[i]` | env | env: not mutated |  |
| s17 | 197 | guard | `k \in db[i]` | env | env: not mutated |  |
| s18 | 198 | guard | `k \notin mark[i]` | env | env: not mutated |  |
| s19 | 199 | update | `nb' = [nb EXCEPT ![i] = @ \cup {k}]` | env | env: not mutated |  |
| s20 | 200 | update | `mark' = [mark EXCEPT ![i] = @ \cup {k}]` | live | **rule** | calm: NoStuck |
| s21 | 201 | update | `mf' = [mf EXCEPT ![i] = @ \cup {k}]` | live | survived | calm: 275663 states, mutant 277805 |
| s22 | 206 | guard | `"step" \in Fix` | env | env: not mutated |  |
| s23 | 207 | guard | `lead[l]` | env | env: not mutated |  |
| s24 | 208 | guard | `mark[l] # {}` | live | **unfinished: timeout** | calm: no end within 600 s |
| s25 | 209 | update | `lead' = [lead EXCEPT ![l] = FALSE]` | live | **rule** | calm: NoStuck |
| s26 | 217 | guard | `~HasLeader` | env | env: not mutated |  |
| s27 | 218 | guard | `c \in cfg` | env | env: not mutated |  |
| s28 | 219 | guard | `c \in Q` | env | env: not mutated |  |
| s29 | 220 | guard | `Q \subseteq cfg` | env | env: not mutated |  |
| s30 | 221 | guard | `Maj(Q)` | env | env: not mutated |  |
| s31 | 222 | guard | `\A q \in Q : up[q]` | env | env: not mutated |  |
| s32 | 223 | guard | `\A q \in Q : UpToDate(c, q)` | env | env: not mutated |  |
| s33 | 224 | guard | `mark[c] = {}` | live | **unfinished: timeout** | calm: no end within 600 s |
| s34 | 225 | guard | `uns[c] = 0` | live | **rule** | calm: NoStuck |
| s35 | 226 | guard | `\A q \in Q \ {c} : mark[q] = {}` | live | survived | calm: 275663 states, mutant 302593 |
| s36 | 227 | guard | `\A q \in Q \ {c} : uns[q] = 0` | live | **rule** | small: LeaderHasAll |
| s37 | 228 | update | `term' = [i \in M \|-> IF i \in Hears THEN NewTerm ELSE term[i]]` | env | env: not mutated |  |
| s38 | 229 | update | `lead' = [i \in M \|-> i = c]` | env | env: not mutated |  |
| s39 | 230 | update | `log' = [log EXCEPT ![c] = Append(@, [t \|-> NewTerm, v \|-> 0])]` | env | env: not mutated |  |
| s40 | 231 | update | `after' = [i \in M \|-> IF i = c THEN FALSE ELSE IF i \in Hears THEN TRUE ELSE after[i]]` | env | env: not mutated |  |
| s41 | 239 | guard | `lead[l]` | env | env: not mutated |  |
| s42 | 240 | guard | `up[l]` | env | env: not mutated |  |
| s43 | 241 | guard | `f \in (cfg \cup lrn) \ {l}` | env | env: not mutated |  |
| s44 | 242 | guard | `up[f]` | env | env: not mutated |  |
| s45 | 243 | guard | `term[f] <= term[l]` | env | env: not mutated |  |
| s46 | 244 | update | `log' = [log EXCEPT ![f] = NewLog(l, f)]` | env | env: not mutated |  |
| s47 | 245 | update | `cmt' = [cmt EXCEPT ![f] = NewCmt(l, f)]` | env | env: not mutated |  |
| s48 | 246 | update | `term' = [term EXCEPT ![f] = term[l]]` | env | env: not mutated |  |
| s49 | 247 | update | `after' = [after EXCEPT ![f] = IF NewCmt(l, f) # cmt[f] \/ term[l] # term[f] THEN TRUE \...` | env | env: not mutated |  |
| s50 | 249 | update | `db' = [db EXCEPT ![f] = Below0(@, Cut(l, f))]` | env | env: not mutated |  |
| s51 | 250 | update | `dh' = [dh EXCEPT ![f] = Below0(@, Cut(l, f))]` | env | env: not mutated |  |
| s52 | 251 | update | `nb' = [nb EXCEPT ![f] = Below0(@, Cut(l, f))]` | env | env: not mutated |  |
| s53 | 252 | update | `pend' = [pend EXCEPT ![f] = {p \in @ : p[1] < Cut(l, f)}]` | env | env: not mutated |  |
| s54 | 253 | update | `done' = [done EXCEPT ![f] = Below0(@, Cut(l, f))]` | env | env: not mutated |  |
| s55 | 254 | update | `mark' = [mark EXCEPT ![f] = Below0(@, Cut(l, f))]` | live | survived | calm: 275663 states, mutant 479662 |
| s56 | 255 | update | `mf' = [mf EXCEPT ![f] = Below0(@, Cut(l, f))]` | live | survived | calm: 275663 states, mutant 287400 |
| s57 | 256 | update | `uns' = [uns EXCEPT ![f] = IF Upto(l) = Len(log[l]) THEN 0 ELSE @]` | live | **rule** | calm: NoStuck |
| s58 | 264 | guard | `up[f]` | env | env: not mutated |  |
| s59 | 265 | guard | `k \in mark[f]` | live | **unfinished: timeout** | calm: no end within 600 s |
| s60 | 266 | guard | `~\E m \in net : m.ty = "Q" /\ m.fr = f /\ m.k = k` | env | env: not mutated |  |
| s61 | 267 | update | `net' = net \cup {Req(f, p, k) : p \in {q \in (cfg \cup lrn) \ {f} : ~gone[q]}}` | live | **rule** | calm: NoStuck |
| s62 | 275 | guard | `m \in net` | env | env: not mutated |  |
| s63 | 276 | guard | `m.ty = "Q"` | env | env: not mutated |  |
| s64 | 277 | guard | `m.to = p` | env | env: not mutated |  |
| s65 | 278 | guard | `up[p]` | env | env: not mutated |  |
| s66 | 279 | guard | `m.k <= Len(log[p])` | env | env: not mutated |  |
| s67 | 280 | guard | `cmt[p] >= m.k \/ ("known" \in Fix /\ log[p][m.k].t = m.b.t)` | live | survived | calm: 275663 states, mutant 324880 |
| s68 | 281 | guard | `m.k \notin mark[p]` | live | equivalent | calm: same graph (275663 states, 1056666 steps); small: same graph (500464 states, 2283538 steps); wire: same graph (73716 states, 409344 steps) |
| s69 | 282 | update | `net' = (net \ {m}) \cup {Rep(p, m.fr, m.k, Serve(p, m.k))}` | live | **rule** | calm: NoStuck |
| s70 | 290 | guard | `m \in net` | env | env: not mutated |  |
| s71 | 291 | guard | `m.ty = "A"` | env | env: not mutated |  |
| s72 | 292 | guard | `m.to = f` | env | env: not mutated |  |
| s73 | 293 | guard | `up[f]` | env | env: not mutated |  |
| s74 | 294 | guard | `m.k \in mark[f]` | live | survived | calm: 275663 states, mutant 630183 |
| s75 | 295 | guard | `m.b.ok` | live | **rule** | wire: ApplySame |
| s76 | 296 | guard | `"term" \notin Fix \/ m.b.t = TermAt(f, m.k)` | live | **rule** | calm: LogMatch |
| s77 | 297 | update | `pend' = [pend EXCEPT ![f] = @ \cup {<<m.k, m.b>>}]` | live | **unfinished: timeout** | calm: no end within 600 s |
| s78 | 298 | update | `done' = [done EXCEPT ![f] = @ \cup {m.k}]` | live | survived | calm: 275663 states, mutant 168541 |
| s79 | 299 | update | `nb' = [nb EXCEPT ![f] = IF m.b.ok THEN @ \ {m.k} ELSE @ \cup {m.k}]` | env | env: not mutated |  |
| s80 | 300 | update | `ways' = IF ~Track THEN ways \* env ELSE IF m.fr \notin cfg \/ m.fr \in lrn THEN ways \c...` | env | env: not mutated |  |
| s81 | 308 | guard | `up[f]` | env | env: not mutated |  |
| s82 | 309 | guard | `k \in mark[f]` | env | env: not mutated |  |
| s83 | 310 | guard | `k \in done[f]` | live | **rule** | calm: NoStuck |
| s84 | 311 | guard | `\A p \in pend[f] : p[1] # k` | live | **unfinished: timeout** | calm: no end within 600 s |
| s85 | 312 | update | `mark' = [mark EXCEPT ![f] = @ \ {k}]` | live | survived | calm: 275663 states, mutant 250257 |
| s86 | 313 | update | `mf' = [mf EXCEPT ![f] = @ \ {k}]` | live | survived | calm: 275663 states, mutant 299947 |
| s87 | 314 | update | `done' = [done EXCEPT ![f] = @ \ {k}]` | env | env: not mutated |  |
| s88 | 315 | update | `ways' = Note("repair")` | env | env: not mutated |  |

## The mutants of the rules

| mutant | kind | line | change | class | caught by, or the check |
|---|---|---|---|---|---|
| s11.drop | drop-update | 182 | drop: mark' = [mark EXCEPT ![i] = BootMarks(i)] | caught | calm: ApplySame |
| s13.drop | drop-update | 184 | drop: uns' = [uns EXCEPT ![i] = IF "end" \in Fix /\ EndBad(i) THEN Len(log[i]) ELSE @] | caught | small: LeaderHasAll |
| s20.drop | drop-update | 200 | drop: mark' = [mark EXCEPT ![i] = @ \cup {k}] | caught | calm: NoStuck |
| s25.drop | drop-update | 209 | drop: lead' = [lead EXCEPT ![l] = FALSE] | caught | calm: NoStuck |
| s34.drop | drop-guard | 225 | drop: uns[c] = 0 | caught | calm: NoStuck |
| s36.drop | drop-guard | 227 | drop: \A q \in Q \ {c} : uns[q] = 0 | caught | small: LeaderHasAll |
| s57.drop | drop-update | 256 | drop: uns' = [uns EXCEPT ![f] = IF Upto(l) = Len(log[l]) THEN 0 ELSE @] | caught | calm: NoStuck |
| s61.drop | drop-update | 267 | drop: net' = net \cup {Req(f, p, k) : p \in {q \in (cfg \cup lrn) \ {f} : ~gone[q]}} | caught | calm: NoStuck |
| s69.drop | drop-update | 282 | drop: net' = (net \ {m}) \cup {Rep(p, m.fr, m.k, Serve(p, m.k))} | caught | calm: NoStuck |
| s75.drop | drop-guard | 295 | drop: m.b.ok | caught | wire: ApplySame |
| s76.drop | drop-guard | 296 | drop: "term" \notin Fix \/ m.b.t = TermAt(f, m.k) | caught | calm: LogMatch |
| s83.drop | drop-guard | 310 | drop: k \in done[f] | caught | calm: NoStuck |
