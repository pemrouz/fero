# Mutants of Steady

Made by `models/tools/mutants.py` (decision V5-62; REQUIREMENTS DEV-03, counted by DEV-10 (c) and (d)). Every run, with its TLC line, was in `mutants.json` beside this file, kept in git at fef77d86.

- Model: `Steady.tla`
- Bounds, in the order run: `s-learner` (2575 states), `s-solo` (4161 states), `s-solo0` (220 states), `s-spare0` (1639 states), `s-m-dead` (7630 states)
- A run that passes 10 times the model's states on its bound, with nothing broken, is unbounded. Limit: 3600 s a run. TLC workers: 1. TLC 2026.12.16.022133.

**ok: caught 55 of 55 (100.0 %), bar 85 %; flips and swaps 5 of 5 (100.0 %).** Rules 50, made 55, equivalent 0, frame-dead 0. A rule's own drop is caught by construction, so the bar is read on the whole, and the flips and swaps are also given apart.

| kind | made | frame-dead | equivalent | scored | caught | ill-formed | unbounded | timeout | tlc-failed | survived | caught of scored |
|---|---|---|---|---|---|---|---|---|---|---|---|
| drops (guards and updates) | 50 | 0 | 0 | 50 | 50 | 0 | 0 | 0 | 0 | 0 | 100.0 % |
| flips and swaps | 5 | 0 | 0 | 5 | 5 | 0 | 0 | 0 | 0 | 0 | 100.0 % |
| **all** | 55 | 0 | 0 | 55 | 55 | 0 | 0 | 0 | 0 | 0 | 100.0 % |

Not the score: with ill-formed and unbounded counted as caught, 55 of 55.

## The sites and the ablation

Each guard and update dropped alone. A site is a rule only if a property then fails.

| site | line | kind | text | tag | drop | caught by, or the check |
|---|---|---|---|---|---|---|
| s001 | 141 | guard | `Maj(Hear(g) \cup {Lv}, LOwn(g))` | live | equivalent | s-learner: same graph (2575 states, 4951 steps); s-solo: same graph (4161 states, 7769 steps); s-solo0: same graph (220 states, 399 steps); s-spare0: same graph (1639 states, 4732 steps); s-m-dead: same graph (7630 states, 15021 steps) |
| s002 | 142 | guard | `\E v \in Hear(g) : ~Ret(Lv, v)` | live | survived | s-learner: same graph (2575 states, 4951 steps); s-solo: 4161 states, mutant 4113 |
| s003 | 154 | guard | `f # Lv \/ ~held[g]` | live | **rule** | s-learner: LeaveEnds |
| s004 | 160 | guard | `l = ldr[g]` | live | survived | s-learner: same graph (2575 states, 4951 steps); s-solo: same graph (4161 states, 7769 steps); s-solo0: same graph (220 states, 399 steps); s-spare0: 1639 states, mutant 2543 |
| s005 | 161 | guard | `~Pending(g)` | live | **rule** | s-spare0: OneChange |
| s006 | 162 | guard | `r \in Plc(g)` | live | equivalent | s-learner: same graph (2575 states, 4951 steps); s-solo: same graph (4161 states, 7769 steps); s-solo0: same graph (220 states, 399 steps); s-spare0: same graph (1639 states, 4732 steps); s-m-dead: same graph (7630 states, 15021 steps) |
| s007 | 163 | guard | `Ret(l, r) \/ ph[r] = "out"` | live | unbounded | s-spare0: Progress(15) at 2026-12-23 05:45:23: 72,989 states generated, 16,390 distinct states found, 0 states left on queue. |
| s008 | 164 | guard | `s \notin Plc(g)` | live | **rule** | s-spare0: NoStuck |
| s009 | 165 | guard | `~Ret(l, s)` | live | equivalent | s-learner: same graph (2575 states, 4951 steps); s-solo: same graph (4161 states, 7769 steps); s-solo0: same graph (220 states, 399 steps); s-spare0: same graph (1639 states, 4732 steps); s-m-dead: same graph (7630 states, 15021 steps) |
| s010 | 166 | guard | `Ans(l, s)` | live | equivalent | s-learner: same graph (2575 states, 4951 steps); s-solo: same graph (4161 states, 7769 steps); s-solo0: same graph (220 states, 399 steps); s-spare0: same graph (1639 states, 4732 steps); s-m-dead: same graph (7630 states, 15021 steps) |
| s011 | 167 | update | `log' = Add(g, P((Plc(g) \ {r}) \cup {s}))` | live | **rule** | s-spare0: LeaveEnds |
| s012 | 172 | guard | `l = ldr[g]` | live | **rule** | s-m-dead: NoPickRetiring |
| s013 | 173 | guard | `~Pending(g)` | live | **rule** | s-spare0: OneChange |
| s014 | 174 | guard | `s \in Plc(g)` | live | **rule** | s-spare0: HealSteps |
| s015 | 175 | guard | `s \notin Vot(g) \cup Lrn(g)` | live | unbounded | s-learner: Progress(17) at 2026-12-23 05:52:04: 72,255 states generated, 25,750 distinct states found, 0 states left on queue. |
| s016 | 176 | guard | `~Ret(l, s)` | live | **rule** | s-solo: NoPickRetiring |
| s017 | 177 | guard | `Ans(l, s)` | live | **rule** | s-m-dead: HealSteps |
| s018 | 178 | update | `log' = Add(g, C(Vot(g), Lrn(g) \cup {s}))` | live | **rule** | s-spare0: LeaveEnds |
| s019 | 184 | guard | `l = ldr[g]` | live | equivalent | s-learner: same graph (2575 states, 4951 steps); s-solo: same graph (4161 states, 7769 steps); s-solo0: same graph (220 states, 399 steps); s-spare0: same graph (1639 states, 4732 steps); s-m-dead: same graph (7630 states, 15021 steps) |
| s020 | 185 | guard | `~Pending(g)` | live | **rule** | s-spare0: OneChange |
| s021 | 186 | guard | `s \in Lrn(g)` | live | unbounded | s-spare0: Progress(24) at 2026-12-23 05:59:55: 74,188 states generated, 16,390 distinct states found, 0 states left on queue. |
| s022 | 187 | guard | `Cardinality(Vot(g)) = 3` | live | survived | s-learner: 2575 states, mutant 6400 |
| s023 | 188 | guard | `s \in Plc(g)` | live | equivalent | s-learner: same graph (2575 states, 4951 steps); s-solo: same graph (4161 states, 7769 steps); s-solo0: same graph (220 states, 399 steps); s-spare0: same graph (1639 states, 4732 steps); s-m-dead: same graph (7630 states, 15021 steps) |
| s024 | 189 | guard | `~Ret(l, s)` | live | equivalent | s-learner: same graph (2575 states, 4951 steps); s-solo: same graph (4161 states, 7769 steps); s-solo0: same graph (220 states, 399 steps); s-spare0: same graph (1639 states, 4732 steps); s-m-dead: same graph (7630 states, 15021 steps) |
| s025 | 190 | guard | `Ans(l, s)` | live | equivalent | s-learner: same graph (2575 states, 4951 steps); s-solo: same graph (4161 states, 7769 steps); s-solo0: same graph (220 states, 399 steps); s-spare0: same graph (1639 states, 4732 steps); s-m-dead: same graph (7630 states, 15021 steps) |
| s026 | 191 | guard | `Hold(g, s) >= cmt[g]` | live | **rule** | s-spare0: HealSteps |
| s027 | 192 | update | `log' = Add(g, C(Vot(g) \cup {s}, Lrn(g) \ {s}))` | live | **rule** | s-spare0: LeaveEnds |
| s028 | 198 | guard | `l = ldr[g]` | live | equivalent | s-learner: same graph (2575 states, 4951 steps); s-solo: same graph (4161 states, 7769 steps); s-solo0: same graph (220 states, 399 steps); s-spare0: same graph (1639 states, 4732 steps); s-m-dead: same graph (7630 states, 15021 steps) |
| s029 | 199 | guard | `~Pending(g)` | live | **rule** | s-spare0: OneChange |
| s030 | 200 | guard | `Cardinality(Vot(g)) = 4` | live | **rule** | s-spare0: NoShrink |
| s031 | 201 | guard | `r \in Vot(g)` | live | equivalent | s-learner: same graph (2575 states, 4951 steps); s-solo: same graph (4161 states, 7769 steps); s-solo0: same graph (220 states, 399 steps); s-spare0: same graph (1639 states, 4732 steps); s-m-dead: same graph (7630 states, 15021 steps) |
| s032 | 202 | guard | `r \notin Plc(g)` | live | **rule** | s-spare0: CalmLead |
| s033 | 203 | guard | `\A v \in Vot(g) \ {r} : Ans(l, v)` | live | equivalent | s-learner: same graph (2575 states, 4951 steps); s-solo: same graph (4161 states, 7769 steps); s-solo0: same graph (220 states, 399 steps); s-spare0: same graph (1639 states, 4732 steps); s-m-dead: same graph (7630 states, 15021 steps) |
| s034 | 204 | guard | `\A v \in Vot(g) \ {r} : Hold(g, v) >= cmt[g]` | live | survived | s-learner: same graph (2575 states, 4951 steps); s-solo: same graph (4161 states, 7769 steps); s-solo0: same graph (220 states, 399 steps); s-spare0: 1639 states, mutant 1805 |
| s035 | 205 | update | `log' = Add(g, C(Vot(g) \ {r}, Lrn(g)))` | live | survived | s-learner: same graph (2575 states, 4951 steps); s-solo: same graph (4161 states, 7769 steps); s-solo0: same graph (220 states, 399 steps); s-spare0: 1639 states, mutant 665 |
| s036 | 211 | guard | `l = ldr[g]` | live | equivalent | s-learner: same graph (2575 states, 4951 steps); s-solo: same graph (4161 states, 7769 steps); s-solo0: same graph (220 states, 399 steps); s-spare0: same graph (1639 states, 4732 steps); s-m-dead: same graph (7630 states, 15021 steps) |
| s037 | 212 | guard | `~Pending(g)` | live | **rule** | s-m-dead: OneChange |
| s038 | 213 | guard | `lms` | live | **rule** | s-m-dead: RemovedLate |
| s039 | 214 | guard | `Ret(l, Lv)` | live | equivalent | s-learner: same graph (2575 states, 4951 steps); s-solo: same graph (4161 states, 7769 steps); s-solo0: same graph (220 states, 399 steps); s-spare0: same graph (1639 states, 4732 steps); s-m-dead: same graph (7630 states, 15021 steps) |
| s040 | 215 | guard | `"deadask" \in Fix => \E x \in msgs : x.t = "ask" /\ x.g = g /\ x.d = l` | live | **rule** | s-m-dead: ExitSafe |
| s041 | 216 | guard | `Lv \in Vot(g)` | live | equivalent | s-learner: same graph (2575 states, 4951 steps); s-solo: same graph (4161 states, 7769 steps); s-solo0: same graph (220 states, 399 steps); s-spare0: same graph (1639 states, 4732 steps); s-m-dead: same graph (7630 states, 15021 steps) |
| s042 | 217 | guard | `d \in Vot(g) \ {Lv, l}` | live | unbounded | s-m-dead: Progress(183) at 2026-12-23 14:19:10: 113,778 states generated, 76,300 distinct states found, 0 states left on queue. |
| s043 | 218 | guard | `~Ans(l, d)` | live | equivalent | s-learner: same graph (2575 states, 4951 steps); s-solo: same graph (4161 states, 7769 steps); s-solo0: same graph (220 states, 399 steps); s-spare0: same graph (1639 states, 4732 steps); s-m-dead: same graph (7630 states, 15021 steps) |
| s044 | 219 | guard | `~Maj({v \in Vot(g) \ {Lv} : Ans(l, v)}, Vot(g))` | live | equivalent | s-learner: same graph (2575 states, 4951 steps); s-solo: same graph (4161 states, 7769 steps); s-solo0: same graph (220 states, 399 steps); s-spare0: same graph (1639 states, 4732 steps); s-m-dead: same graph (7630 states, 15021 steps) |
| s045 | 220 | update | `log' = Add(g, C(Vot(g) \ {d}, Lrn(g)))` | live | **rule** | s-m-dead: LeaveEnds |
| s046 | 226 | guard | `l = ldr[g]` | live | equivalent | s-learner: same graph (2575 states, 4951 steps); s-solo: same graph (4161 states, 7769 steps); s-solo0: same graph (220 states, 399 steps); s-spare0: same graph (1639 states, 4732 steps); s-m-dead: same graph (7630 states, 15021 steps) |
| s047 | 227 | guard | `~Pending(g)` | live | **rule** | s-solo: OneChange |
| s048 | 228 | guard | `ph[l] = "stop"` | live | survived | s-learner: 2575 states, mutant 6400 |
| s049 | 229 | guard | `Vot(g) = {l}` | live | equivalent | s-learner: same graph (2575 states, 4951 steps); s-solo: same graph (4161 states, 7769 steps); s-solo0: same graph (220 states, 399 steps); s-spare0: same graph (1639 states, 4732 steps); s-m-dead: same graph (7630 states, 15021 steps) |
| s050 | 230 | guard | `s \in Lrn(g)` | live | equivalent | s-learner: same graph (2575 states, 4951 steps); s-solo: same graph (4161 states, 7769 steps); s-solo0: same graph (220 states, 399 steps); s-spare0: same graph (1639 states, 4732 steps); s-m-dead: same graph (7630 states, 15021 steps) |
| s051 | 231 | guard | `~Ret(l, s)` | live | equivalent | s-learner: same graph (2575 states, 4951 steps); s-solo: same graph (4161 states, 7769 steps); s-solo0: same graph (220 states, 399 steps); s-spare0: same graph (1639 states, 4732 steps); s-m-dead: same graph (7630 states, 15021 steps) |
| s052 | 232 | guard | `Ans(l, s)` | live | **rule** | s-solo: HealSteps |
| s053 | 233 | guard | `Hold(g, s) >= cmt[g]` | live | **rule** | s-solo: HealSteps |
| s054 | 234 | update | `log' = Add(g, C({l, s}, Lrn(g) \ {s}))` | live | **rule** | s-solo: CalmExit |
| s055 | 240 | guard | `l = ldr[g]` | live | **rule** | s-solo: CalmLead |
| s056 | 241 | guard | `~Pending(g)` | live | **rule** | s-solo: OneChange |
| s057 | 242 | guard | `Cardinality(Vot(g)) = 2` | live | **rule** | s-spare0: NoShrink |
| s058 | 243 | guard | `Lv \in Vot(g)` | live | equivalent | s-learner: same graph (2575 states, 4951 steps); s-solo: same graph (4161 states, 7769 steps); s-solo0: same graph (220 states, 399 steps); s-spare0: same graph (1639 states, 4732 steps); s-m-dead: same graph (7630 states, 15021 steps) |
| s059 | 244 | guard | `l # Lv` | live | **rule** | s-solo: CalmLead |
| s060 | 245 | guard | `Ret(l, Lv)` | live | survived | s-learner: same graph (2575 states, 4951 steps); s-solo: 4161 states, mutant 10414 |
| s061 | 246 | update | `log' = Add(g, C(Vot(g) \ {Lv}, Lrn(g)))` | live | **rule** | s-solo: LeaveEnds |
| s062 | 252 | guard | `l = ldr[g]` | live | ill-formed | s-solo: Error: Evaluating invariant NoXferToRetiring failed. Attempted to apply function: <<{}, {}>> to argument 0, which is not in the domain of the function. |
| s063 | 253 | guard | `l = Lv` | live | equivalent | s-learner: same graph (2575 states, 4951 steps); s-solo: same graph (4161 states, 7769 steps); s-solo0: same graph (220 states, 399 steps); s-spare0: same graph (1639 states, 4732 steps); s-m-dead: same graph (7630 states, 15021 steps) |
| s064 | 254 | guard | `ph[l] = "stop"` | live | survived | s-learner: same graph (2575 states, 4951 steps); s-solo: same graph (4161 states, 7769 steps); s-solo0: same graph (220 states, 399 steps); s-spare0: same graph (1639 states, 4732 steps); s-m-dead: 7630 states, mutant 7659 |
| s065 | 255 | guard | `xfer[g] = 0` | live | equivalent | s-learner: same graph (2575 states, 4951 steps); s-solo: same graph (4161 states, 7769 steps); s-solo0: same graph (220 states, 399 steps); s-spare0: same graph (1639 states, 4732 steps); s-m-dead: same graph (7630 states, 15021 steps) |
| s066 | 256 | guard | `t \in Vot(g) \ {l}` | live | survived | s-learner: same graph (2575 states, 4951 steps); s-solo: 4161 states, mutant 4823 |
| s067 | 257 | guard | `~Ret(l, t)` | live | equivalent | s-learner: same graph (2575 states, 4951 steps); s-solo: same graph (4161 states, 7769 steps); s-solo0: same graph (220 states, 399 steps); s-spare0: same graph (1639 states, 4732 steps); s-m-dead: same graph (7630 states, 15021 steps) |
| s068 | 258 | guard | `Ans(l, t)` | live | **rule** | s-m-dead: LeaveEnds |
| s069 | 259 | update | `xfer' = [xfer EXCEPT ![g] = t]` | live | **rule** | s-solo: LeaveEnds |
| s070 | 266 | guard | `Writes` | env | env: not mutated |  |
| s071 | 267 | guard | `l = ldr[g]` | env | env: not mutated |  |
| s072 | 268 | guard | `Window = 0 \/ Len(log[g]) < cmt[g] + Window` | env | env: not mutated |  |
| s073 | 269 | guard | `ph[l] # "stop"` | live | survived | s-learner: same graph (2575 states, 4951 steps); s-solo: 4161 states, mutant 5036 |
| s074 | 270 | guard | `xfer[g] = 0` | live | equivalent | s-learner: same graph (2575 states, 4951 steps); s-solo: same graph (4161 states, 7769 steps); s-solo0: same graph (220 states, 399 steps); s-spare0: same graph (1639 states, 4732 steps); s-m-dead: same graph (7630 states, 15021 steps) |
| s075 | 271 | guard | `l \in LVot(g)` | live | equivalent | s-learner: same graph (2575 states, 4951 steps); s-solo: same graph (4161 states, 7769 steps); s-solo0: same graph (220 states, 399 steps); s-spare0: same graph (1639 states, 4732 steps); s-m-dead: same graph (7630 states, 15021 steps) |
| s076 | 272 | update | `log' = Add(g, W)` | env | env: not mutated |  |
| s077 | 278 | guard | `ph[Lv] = "stop"` | live | survived | s-learner: 2575 states, mutant 2637 |
| s078 | 279 | guard | `g \in Mine` | live | equivalent | s-learner: same graph (2575 states, 4951 steps); s-solo: same graph (4161 states, 7769 steps); s-solo0: same graph (220 states, 399 steps); s-spare0: same graph (1639 states, 4732 steps); s-m-dead: same graph (7630 states, 15021 steps) |
| s079 | 280 | guard | `gok[g] = 0` | live | **rule** | s-learner: LeaveEnds |
| s080 | 281 | guard | `l = ldr[g]` | live | **rule** | s-spare0: LeaveEnds |
| s081 | 282 | guard | `l # Lv` | live | survived | s-learner: same graph (2575 states, 4951 steps); s-solo: 4161 states, mutant 6227 |
| s082 | 283 | guard | `Lk(Lv, l)` | env | env: not mutated |  |
| s083 | 284 | guard | `~\E x \in msgs : x.g = g` | live | **rule** | s-m-dead: ExitSafe |
| s084 | 285 | update | `msgs' = msgs \cup {[t \|-> "ask", g \|-> g, s \|-> Lv, d \|-> l, i \|-> 0]}` | live | **rule** | s-learner: LeaveEnds |
| s085 | 292 | guard | `x.t = "ask"` | live | equivalent | s-learner: same graph (2575 states, 4951 steps); s-solo: same graph (4161 states, 7769 steps); s-solo0: same graph (220 states, 399 steps); s-spare0: same graph (1639 states, 4732 steps); s-m-dead: same graph (7630 states, 15021 steps) |
| s086 | 293 | guard | `x.d = ldr[x.g]` | live | equivalent | s-learner: same graph (2575 states, 4951 steps); s-solo: same graph (4161 states, 7769 steps); s-solo0: same graph (220 states, 399 steps); s-spare0: same graph (1639 states, 4732 steps); s-m-dead: same graph (7630 states, 15021 steps) |
| s087 | 294 | guard | `Lk(x.d, Lv)` | env | env: not mutated |  |
| s088 | 295 | guard | `Lv \in saw[x.d]` | env | env: not mutated |  |
| s089 | 296 | guard | `~Pending(x.g)` | live | survived | s-learner: same graph (2575 states, 4951 steps); s-solo: same graph (4161 states, 7769 steps); s-solo0: same graph (220 states, 399 steps); s-spare0: 1639 states, mutant 1790 |
| s090 | 297 | guard | `Maj({v \in Vot(x.g) \ {Lv} : Ans(x.d, v)}, Vot(x.g))` | live | **rule** | s-solo: ExitSafe |
| s091 | 298 | guard | `"nohold" \notin Fix => \A v \in Left(x.g, x.d) : Hold(x.g, v) >= cmt[x.g]` | live | survived | s-learner: same graph (2575 states, 4951 steps); s-solo: same graph (4161 states, 7769 steps); s-solo0: same graph (220 states, 399 steps); s-spare0: 1639 states, mutant 2449 |
| s092 | 299 | guard | `Lv \notin Vot(x.g) \/ ~Heals(x.g, x.d)` | live | **rule** | s-spare0: CalmThree |
| s093 | 300 | update | `msgs' = (msgs \ {x}) \cup {[t \|-> "ok", g \|-> x.g, s \|-> x.d, d \|-> Lv, i \|-> LeftHold(...` | live | **rule** | s-learner: LeaveEnds |
| s094 | 305 | guard | `x.t = "ok"` | live | **rule** | s-m-dead: LeaveEnds |
| s095 | 306 | guard | `ph[Lv] = "stop"` | live | equivalent | s-learner: same graph (2575 states, 4951 steps); s-solo: same graph (4161 states, 7769 steps); s-solo0: same graph (220 states, 399 steps); s-spare0: same graph (1639 states, 4732 steps); s-m-dead: same graph (7630 states, 15021 steps) |
| s096 | 307 | update | `gok' = [gok EXCEPT ![x.g] = x.i]` | live | **rule** | s-learner: LeaveEnds |
| s097 | 308 | update | `msgs' = msgs \ {x}` | live | **rule** | s-learner: LeaveEnds |
| s098 | 315 | guard | `"goindex" \in Fix` | env | env: not mutated |  |
| s099 | 316 | guard | `ph[Lv] = "stop"` | live | equivalent | s-learner: same graph (2575 states, 4951 steps); s-solo: same graph (4161 states, 7769 steps); s-solo0: same graph (220 states, 399 steps); s-spare0: same graph (1639 states, 4732 steps); s-m-dead: same graph (7630 states, 15021 steps) |
| s100 | 317 | guard | `gok[g] > 0` | live | **rule** | s-m-dead: LeaveEnds |
| s101 | 318 | guard | `Hold(g, Lv) > gok[g]` | live | **rule** | s-learner: LeaveEnds |
| s102 | 319 | update | `gok' = [gok EXCEPT ![g] = 0]` | live | **rule** | s-learner: LeaveEnds |
| s103 | 320 | update | `held' = [held EXCEPT ![g] = "lean" \in Fix]` | live | **rule** | s-learner: LeaveEnds |
| s104 | 326 | guard | `"again" \in Fix` | env | env: not mutated |  |
| s105 | 327 | guard | `held[g]` | live | equivalent | s-learner: same graph (2575 states, 4951 steps); s-solo: same graph (4161 states, 7769 steps); s-solo0: same graph (220 states, 399 steps); s-spare0: same graph (1639 states, 4732 steps); s-m-dead: same graph (7630 states, 15021 steps) |
| s106 | 328 | guard | `Timed => Stalled(g)` | env | env: not mutated |  |
| s107 | 329 | update | `held' = [held EXCEPT ![g] = FALSE]` | live | **rule** | s-m-dead: LeaveEnds |
| s108 | 335 | guard | `ph[Lv] = "stop"` | live | survived | s-learner: same graph (2575 states, 4951 steps); s-solo: 4161 states each; only in the model 0 states, 0 steps; only in the mutant 0 states, 48 steps |
| s109 | 336 | guard | `\A g \in Mine : gok[g] > 0` | live | equivalent | s-learner: same graph (2575 states, 4951 steps); s-solo: same graph (4161 states, 7769 steps); s-solo0: same graph (220 states, 399 steps); s-spare0: same graph (1639 states, 4732 steps); s-m-dead: same graph (7630 states, 15021 steps) |
| s110 | 337 | guard | `"goindex" \in Fix => \A g \in Mine : Hold(g, Lv) <= gok[g]` | live | **rule** | s-m-dead: NoLoss |
| s111 | 338 | guard | `\A g \in Grp : ldr[g] # Lv` | live | **rule** | s-m-dead: ExitSafe |
| s112 | 345 | guard | `ph[Lv] = "stop"` | live | survived | s-learner: same graph (2575 states, 4951 steps); s-solo: 4161 states each; only in the model 0 states, 0 steps; only in the mutant 0 states, 24 steps |
| s113 | 346 | guard | `lms` | live | **rule** | s-solo: CalmExit |
| s114 | 347 | guard | `g \in Mine` | live | equivalent | s-learner: same graph (2575 states, 4951 steps); s-solo: same graph (4161 states, 7769 steps); s-solo0: same graph (220 states, 399 steps); s-spare0: same graph (1639 states, 4732 steps); s-m-dead: same graph (7630 states, 15021 steps) |
| s115 | 348 | guard | `Lv \in LOwn(g)` | live | survived | s-learner: 2575 states, mutant 2725 |
| s116 | 349 | guard | `~Carry(g)` | live | **rule** | s-solo: CalmExit |

## The mutants of the rules

| mutant | kind | line | change | class | caught by, or the check |
|---|---|---|---|---|---|
| s003.drop | drop-guard | 154 | drop: f # Lv \/ ~held[g] | caught | s-learner: LeaveEnds |
| s005.drop | drop-guard | 161 | drop: ~Pending(g) | caught | s-spare0: OneChange |
| s008.drop | drop-guard | 164 | drop: s \notin Plc(g) | caught | s-spare0: NoStuck |
| s011.drop | drop-update | 167 | drop: log' = Add(g, P((Plc(g) \ {r}) \cup {s})) | caught | s-spare0: LeaveEnds |
| s012.drop | drop-guard | 172 | drop: l = ldr[g] | caught | s-m-dead: NoPickRetiring |
| s013.drop | drop-guard | 173 | drop: ~Pending(g) | caught | s-spare0: OneChange |
| s014.drop | drop-guard | 174 | drop: s \in Plc(g) | caught | s-spare0: HealSteps |
| s016.drop | drop-guard | 176 | drop: ~Ret(l, s) | caught | s-solo: NoPickRetiring |
| s017.drop | drop-guard | 177 | drop: Ans(l, s) | caught | s-m-dead: HealSteps |
| s018.drop | drop-update | 178 | drop: log' = Add(g, C(Vot(g), Lrn(g) \cup {s})) | caught | s-spare0: LeaveEnds |
| s020.drop | drop-guard | 185 | drop: ~Pending(g) | caught | s-spare0: OneChange |
| s026.drop | drop-guard | 191 | drop: Hold(g, s) >= cmt[g] | caught | s-spare0: HealSteps |
| s026.flip1 | flip | 191 | >= to > in: /\ Hold(g, s) >= cmt[g] | caught | s-spare0: NoStuck |
| s027.drop | drop-update | 192 | drop: log' = Add(g, C(Vot(g) \cup {s}, Lrn(g) \ {s})) | caught | s-spare0: LeaveEnds |
| s029.drop | drop-guard | 199 | drop: ~Pending(g) | caught | s-spare0: OneChange |
| s030.drop | drop-guard | 200 | drop: Cardinality(Vot(g)) = 4 | caught | s-spare0: NoShrink |
| s032.drop | drop-guard | 202 | drop: r \notin Plc(g) | caught | s-spare0: CalmLead |
| s037.drop | drop-guard | 212 | drop: ~Pending(g) | caught | s-m-dead: OneChange |
| s038.drop | drop-guard | 213 | drop: lms | caught | s-m-dead: RemovedLate |
| s040.drop | drop-guard | 215 | drop: "deadask" \in Fix => \E x \in msgs : x.t = "ask" /\ x.g = g /\ x.d = l | caught | s-m-dead: ExitSafe |
| s045.drop | drop-update | 220 | drop: log' = Add(g, C(Vot(g) \ {d}, Lrn(g))) | caught | s-m-dead: LeaveEnds |
| s047.drop | drop-guard | 227 | drop: ~Pending(g) | caught | s-solo: OneChange |
| s052.drop | drop-guard | 232 | drop: Ans(l, s) | caught | s-solo: HealSteps |
| s053.drop | drop-guard | 233 | drop: Hold(g, s) >= cmt[g] | caught | s-solo: HealSteps |
| s053.flip1 | flip | 233 | >= to > in: /\ Hold(g, s) >= cmt[g] | caught | s-solo: CalmExit |
| s054.drop | drop-update | 234 | drop: log' = Add(g, C({l, s}, Lrn(g) \ {s})) | caught | s-solo: CalmExit |
| s055.drop | drop-guard | 240 | drop: l = ldr[g] | caught | s-solo: CalmLead |
| s056.drop | drop-guard | 241 | drop: ~Pending(g) | caught | s-solo: OneChange |
| s057.drop | drop-guard | 242 | drop: Cardinality(Vot(g)) = 2 | caught | s-spare0: NoShrink |
| s059.drop | drop-guard | 244 | drop: l # Lv | caught | s-solo: CalmLead |
| s061.drop | drop-update | 246 | drop: log' = Add(g, C(Vot(g) \ {Lv}, Lrn(g))) | caught | s-solo: LeaveEnds |
| s068.drop | drop-guard | 258 | drop: Ans(l, t) | caught | s-m-dead: LeaveEnds |
| s069.drop | drop-update | 259 | drop: xfer' = [xfer EXCEPT ![g] = t] | caught | s-solo: LeaveEnds |
| s079.drop | drop-guard | 280 | drop: gok[g] = 0 | caught | s-learner: LeaveEnds |
| s080.drop | drop-guard | 281 | drop: l = ldr[g] | caught | s-spare0: LeaveEnds |
| s083.drop | drop-guard | 284 | drop: ~\E x \in msgs : x.g = g | caught | s-m-dead: ExitSafe |
| s084.drop | drop-update | 285 | drop: msgs' = msgs \cup {[t \|-> "ask", g \|-> g, s \|-> Lv, d \|-> l, i \|-> 0]} | caught | s-learner: LeaveEnds |
| s090.drop | drop-guard | 297 | drop: Maj({v \in Vot(x.g) \ {Lv} : Ans(x.d, v)}, Vot(x.g)) | caught | s-solo: ExitSafe |
| s092.drop | drop-guard | 299 | drop: Lv \notin Vot(x.g) \/ ~Heals(x.g, x.d) | caught | s-spare0: CalmThree |
| s093.drop | drop-update | 300 | drop: msgs' = (msgs \ {x}) \cup {[t \|-> "ok", g \|-> x.g, s \|-> x.d, d \|-> Lv, i \|-> LeftHold(... | caught | s-learner: LeaveEnds |
| s094.drop | drop-guard | 305 | drop: x.t = "ok" | caught | s-m-dead: LeaveEnds |
| s096.drop | drop-update | 307 | drop: gok' = [gok EXCEPT ![x.g] = x.i] | caught | s-learner: LeaveEnds |
| s097.drop | drop-update | 308 | drop: msgs' = msgs \ {x} | caught | s-learner: LeaveEnds |
| s100.drop | drop-guard | 317 | drop: gok[g] > 0 | caught | s-m-dead: LeaveEnds |
| s100.flip1 | flip | 317 | > to >= in: /\ gok[g] > 0 | caught | s-m-dead: LeaveEnds |
| s101.drop | drop-guard | 318 | drop: Hold(g, Lv) > gok[g] | caught | s-learner: LeaveEnds |
| s101.flip1 | flip | 318 | > to >= in: /\ Hold(g, Lv) > gok[g] | caught | s-solo0: LeaveEnds |
| s102.drop | drop-update | 319 | drop: gok' = [gok EXCEPT ![g] = 0] | caught | s-learner: LeaveEnds |
| s103.drop | drop-update | 320 | drop: held' = [held EXCEPT ![g] = "lean" \in Fix] | caught | s-learner: LeaveEnds |
| s107.drop | drop-update | 329 | drop: held' = [held EXCEPT ![g] = FALSE] | caught | s-m-dead: LeaveEnds |
| s110.drop | drop-guard | 337 | drop: "goindex" \in Fix => \A g \in Mine : Hold(g, Lv) <= gok[g] | caught | s-m-dead: NoLoss |
| s110.flip1 | flip | 337 | <= to < in: /\ "goindex" \in Fix => \A g \in Mine : Hold(g, Lv) <= gok[g] | caught | s-learner: NoStuck |
| s111.drop | drop-guard | 338 | drop: \A g \in Grp : ldr[g] # Lv | caught | s-m-dead: ExitSafe |
| s113.drop | drop-guard | 346 | drop: lms | caught | s-solo: CalmExit |
| s116.drop | drop-guard | 349 | drop: ~Carry(g) | caught | s-solo: CalmExit |

## Text the tool did not read as a site

- line 339: GoDown is an action defined outside the marked regions, so nothing in it is mutated: /\ GoDown(Lv, "out")
- line 350: GoDown is an action defined outside the marked regions, so nothing in it is mutated: /\ GoDown(Lv, "down")
