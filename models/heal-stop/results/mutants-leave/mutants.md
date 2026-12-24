# Mutants of Leave

Made by `models/tools/mutants.py` (decision V5-62; REQUIREMENTS DEV-03, counted by DEV-10 (c) and (d)). Every run, with its TLC line, was in `mutants.json` beside this file, kept in git at fef77d86.

- Model: `Leave.tla`
- Bounds, in the order run: `solo` (1211 states), `dead` (1627 states), `absent` (4226 states), `spare` (2633 states)
- A run that passes 10 times the model's states on its bound, with nothing broken, is unbounded. Limit: 600 s a run. TLC workers: 1. TLC 2026.12.16.022133.

**ok: caught 50 of 51 (98.0 %), bar 85 %; flips and swaps 4 of 5 (80.0 %).** Rules 46, made 51, equivalent 0, frame-dead 0. A rule's own drop is caught by construction, so the bar is read on the whole, and the flips and swaps are also given apart.

| kind | made | frame-dead | equivalent | scored | caught | ill-formed | unbounded | timeout | tlc-failed | survived | caught of scored |
|---|---|---|---|---|---|---|---|---|---|---|---|
| drops (guards and updates) | 46 | 0 | 0 | 46 | 46 | 0 | 0 | 0 | 0 | 0 | 100.0 % |
| flips and swaps | 5 | 0 | 0 | 5 | 4 | 0 | 0 | 0 | 0 | 1 | 80.0 % |
| **all** | 51 | 0 | 0 | 51 | 50 | 0 | 0 | 0 | 0 | 1 | 98.0 % |

Not the score: with ill-formed and unbounded counted as caught, 50 of 51.

## The sites and the ablation

Each guard and update dropped alone. A site is a rule only if a property then fails.

| site | line | kind | text | tag | drop | caught by, or the check |
|---|---|---|---|---|---|---|
| s001 | 126 | guard | `Maj(Hear(g) \cup {Lv}, LOwn(g))` | live | equivalent | solo: same graph (1211 states, 2856 steps); dead: same graph (1627 states, 3924 steps); absent: same graph (4226 states, 11697 steps); spare: same graph (2633 states, 9609 steps) |
| s002 | 127 | guard | `\E v \in Hear(g) : ~Ret(Lv, v)` | live | survived | solo: 1211 states, mutant 1181 |
| s003 | 144 | guard | `l = ldr[g]` | live | survived | solo: same graph (1211 states, 2856 steps); dead: same graph (1627 states, 3924 steps); absent: same graph (4226 states, 11697 steps); spare: 2633 states, mutant 4233 |
| s004 | 145 | guard | `~Pending(g)` | live | **rule** | spare: OneChange |
| s005 | 146 | guard | `r \in Plc(g)` | live | equivalent | solo: same graph (1211 states, 2856 steps); dead: same graph (1627 states, 3924 steps); absent: same graph (4226 states, 11697 steps); spare: same graph (2633 states, 9609 steps) |
| s006 | 147 | guard | `Ret(l, r) \/ ph[r] = "out"` | live | unbounded | spare: Progress(13) at 2026-12-21 00:44:59: 149,628 states generated, 26,330 distinct states found, 0 states left on queue. |
| s007 | 148 | guard | `s \notin Plc(g)` | live | **rule** | spare: NoStuck |
| s008 | 149 | guard | `~Ret(l, s)` | live | equivalent | solo: same graph (1211 states, 2856 steps); dead: same graph (1627 states, 3924 steps); absent: same graph (4226 states, 11697 steps); spare: same graph (2633 states, 9609 steps) |
| s009 | 150 | guard | `Ans(l, s)` | live | equivalent | solo: same graph (1211 states, 2856 steps); dead: same graph (1627 states, 3924 steps); absent: same graph (4226 states, 11697 steps); spare: same graph (2633 states, 9609 steps) |
| s010 | 151 | update | `log' = Add(g, P((Plc(g) \ {r}) \cup {s}))` | live | **rule** | spare: Settles |
| s011 | 156 | guard | `l = ldr[g]` | live | **rule** | dead: NoPickRetiring |
| s012 | 157 | guard | `~Pending(g)` | live | **rule** | absent: OneChange |
| s013 | 158 | guard | `s \in Plc(g)` | live | **rule** | spare: HealSteps |
| s014 | 159 | guard | `s \notin Vot(g) \cup Lrn(g)` | live | unbounded | solo: Progress(12) at 2026-12-21 00:48:14: 43,124 states generated, 12,110 distinct states found, 0 states left on queue. |
| s015 | 160 | guard | `~Ret(l, s)` | live | **rule** | solo: NoPickRetiring |
| s016 | 161 | guard | `Ans(l, s)` | live | **rule** | dead: HealSteps |
| s017 | 162 | update | `log' = Add(g, C(Vot(g), Lrn(g) \cup {s}))` | live | **rule** | absent: Settles |
| s018 | 168 | guard | `l = ldr[g]` | live | equivalent | solo: same graph (1211 states, 2856 steps); dead: same graph (1627 states, 3924 steps); absent: same graph (4226 states, 11697 steps); spare: same graph (2633 states, 9609 steps) |
| s019 | 169 | guard | `~Pending(g)` | live | **rule** | spare: OneChange |
| s020 | 170 | guard | `s \in Lrn(g)` | live | unbounded | dead: Progress(13) at 2026-12-21 00:51:59: 76,735 states generated, 16,270 distinct states found, 0 states left on queue. |
| s021 | 171 | guard | `Cardinality(Vot(g)) = 3` | live | **rule** | absent: HealSteps |
| s022 | 172 | guard | `s \in Plc(g)` | live | equivalent | solo: same graph (1211 states, 2856 steps); dead: same graph (1627 states, 3924 steps); absent: same graph (4226 states, 11697 steps); spare: same graph (2633 states, 9609 steps) |
| s023 | 173 | guard | `~Ret(l, s)` | live | equivalent | solo: same graph (1211 states, 2856 steps); dead: same graph (1627 states, 3924 steps); absent: same graph (4226 states, 11697 steps); spare: same graph (2633 states, 9609 steps) |
| s024 | 174 | guard | `Ans(l, s)` | live | equivalent | solo: same graph (1211 states, 2856 steps); dead: same graph (1627 states, 3924 steps); absent: same graph (4226 states, 11697 steps); spare: same graph (2633 states, 9609 steps) |
| s025 | 175 | guard | `Hold(g, s) >= cmt[g]` | live | **rule** | spare: HealSteps |
| s026 | 176 | update | `log' = Add(g, C(Vot(g) \cup {s}, Lrn(g) \ {s}))` | live | **rule** | spare: Settles |
| s027 | 182 | guard | `l = ldr[g]` | live | equivalent | solo: same graph (1211 states, 2856 steps); dead: same graph (1627 states, 3924 steps); absent: same graph (4226 states, 11697 steps); spare: same graph (2633 states, 9609 steps) |
| s028 | 183 | guard | `~Pending(g)` | live | **rule** | spare: OneChange |
| s029 | 184 | guard | `Cardinality(Vot(g)) = 4` | live | **rule** | spare: NoShrink |
| s030 | 185 | guard | `r \in Vot(g)` | live | equivalent | solo: same graph (1211 states, 2856 steps); dead: same graph (1627 states, 3924 steps); absent: same graph (4226 states, 11697 steps); spare: same graph (2633 states, 9609 steps) |
| s031 | 186 | guard | `r \notin Plc(g)` | live | unbounded | spare: Progress(30) at 2026-12-21 00:59:50: 125,744 states generated, 26,330 distinct states found, 0 states left on queue. |
| s032 | 187 | guard | `\A v \in Vot(g) \ {r} : Ans(l, v)` | live | equivalent | solo: same graph (1211 states, 2856 steps); dead: same graph (1627 states, 3924 steps); absent: same graph (4226 states, 11697 steps); spare: same graph (2633 states, 9609 steps) |
| s033 | 188 | guard | `\A v \in Vot(g) \ {r} : Hold(g, v) >= cmt[g]` | live | survived | solo: same graph (1211 states, 2856 steps); dead: same graph (1627 states, 3924 steps); absent: same graph (4226 states, 11697 steps); spare: 2633 states, mutant 3017 |
| s034 | 189 | update | `log' = Add(g, C(Vot(g) \ {r}, Lrn(g)))` | live | **rule** | spare: Settles |
| s035 | 195 | guard | `l = ldr[g]` | live | equivalent | solo: same graph (1211 states, 2856 steps); dead: same graph (1627 states, 3924 steps); absent: same graph (4226 states, 11697 steps); spare: same graph (2633 states, 9609 steps) |
| s036 | 196 | guard | `~Pending(g)` | live | **rule** | dead: OneChange |
| s037 | 197 | guard | `lms` | live | survived | solo: same graph (1211 states, 2856 steps); dead: 1627 states, mutant 2084 |
| s038 | 198 | guard | `Ret(l, Lv)` | live | survived | solo: same graph (1211 states, 2856 steps); dead: 1627 states, mutant 1726 |
| s039 | 199 | guard | `"deadask" \in Fix => \E x \in msgs : x.t = "ask" /\ x.g = g /\ x.d = l` | live | **rule** | dead: ExitSafe |
| s040 | 200 | guard | `Lv \in Vot(g)` | live | equivalent | solo: same graph (1211 states, 2856 steps); dead: same graph (1627 states, 3924 steps); absent: same graph (4226 states, 11697 steps); spare: same graph (2633 states, 9609 steps) |
| s041 | 201 | guard | `d \in Vot(g) \ {Lv, l}` | live | unbounded | dead: Progress(64) at 2026-12-21 01:04:30: 21,312 states generated, 16,270 distinct states found, 0 states left on queue. |
| s042 | 202 | guard | `~Ans(l, d)` | live | equivalent | solo: same graph (1211 states, 2856 steps); dead: same graph (1627 states, 3924 steps); absent: same graph (4226 states, 11697 steps); spare: same graph (2633 states, 9609 steps) |
| s043 | 203 | guard | `~Maj({v \in Vot(g) \ {Lv} : Ans(l, v)}, Vot(g))` | live | equivalent | solo: same graph (1211 states, 2856 steps); dead: same graph (1627 states, 3924 steps); absent: same graph (4226 states, 11697 steps); spare: same graph (2633 states, 9609 steps) |
| s044 | 204 | update | `log' = Add(g, C(Vot(g) \ {d}, Lrn(g)))` | live | **rule** | dead: Settles |
| s045 | 210 | guard | `l = ldr[g]` | live | equivalent | solo: same graph (1211 states, 2856 steps); dead: same graph (1627 states, 3924 steps); absent: same graph (4226 states, 11697 steps); spare: same graph (2633 states, 9609 steps) |
| s046 | 211 | guard | `~Pending(g)` | live | **rule** | solo: OneChange |
| s047 | 212 | guard | `ph[l] = "stop"` | live | survived | solo: 1211 states, mutant 1636 |
| s048 | 213 | guard | `Vot(g) = {l}` | live | equivalent | solo: same graph (1211 states, 2856 steps); dead: same graph (1627 states, 3924 steps); absent: same graph (4226 states, 11697 steps); spare: same graph (2633 states, 9609 steps) |
| s049 | 214 | guard | `s \in Lrn(g)` | live | equivalent | solo: same graph (1211 states, 2856 steps); dead: same graph (1627 states, 3924 steps); absent: same graph (4226 states, 11697 steps); spare: same graph (2633 states, 9609 steps) |
| s050 | 215 | guard | `~Ret(l, s)` | live | equivalent | solo: same graph (1211 states, 2856 steps); dead: same graph (1627 states, 3924 steps); absent: same graph (4226 states, 11697 steps); spare: same graph (2633 states, 9609 steps) |
| s051 | 216 | guard | `Ans(l, s)` | live | **rule** | solo: HealSteps |
| s052 | 217 | guard | `Hold(g, s) >= cmt[g]` | live | **rule** | solo: HealSteps |
| s053 | 218 | update | `log' = Add(g, C({l, s}, Lrn(g) \ {s}))` | live | survived | solo: 1211 states, mutant 105 |
| s054 | 224 | guard | `l = ldr[g]` | live | survived | solo: 1211 states, mutant 1631 |
| s055 | 225 | guard | `~Pending(g)` | live | **rule** | solo: OneChange |
| s056 | 226 | guard | `Cardinality(Vot(g)) = 2` | live | **rule** | dead: NoShrink |
| s057 | 227 | guard | `Lv \in Vot(g)` | live | equivalent | solo: same graph (1211 states, 2856 steps); dead: same graph (1627 states, 3924 steps); absent: same graph (4226 states, 11697 steps); spare: same graph (2633 states, 9609 steps) |
| s058 | 228 | guard | `l # Lv` | live | survived | solo: 1211 states, mutant 2709 |
| s059 | 229 | guard | `Ret(l, Lv)` | live | survived | solo: 1211 states, mutant 2997 |
| s060 | 230 | update | `log' = Add(g, C(Vot(g) \ {Lv}, Lrn(g)))` | live | **rule** | solo: Settles |
| s061 | 236 | guard | `l = ldr[g]` | live | **rule** | absent: Settles |
| s062 | 237 | guard | `l = Lv` | live | equivalent | solo: same graph (1211 states, 2856 steps); dead: same graph (1627 states, 3924 steps); absent: same graph (4226 states, 11697 steps); spare: same graph (2633 states, 9609 steps) |
| s063 | 238 | guard | `ph[l] = "stop"` | live | survived | solo: same graph (1211 states, 2856 steps); dead: 1627 states, mutant 1638 |
| s064 | 239 | guard | `xfer[g] = 0` | live | equivalent | solo: same graph (1211 states, 2856 steps); dead: same graph (1627 states, 3924 steps); absent: same graph (4226 states, 11697 steps); spare: same graph (2633 states, 9609 steps) |
| s065 | 240 | guard | `t \in Vot(g) \ {l}` | live | survived | solo: 1211 states, mutant 1511 |
| s066 | 241 | guard | `~Ret(l, t)` | live | equivalent | solo: same graph (1211 states, 2856 steps); dead: same graph (1627 states, 3924 steps); absent: same graph (4226 states, 11697 steps); spare: same graph (2633 states, 9609 steps) |
| s067 | 242 | guard | `Ans(l, t)` | live | **rule** | dead: Settles |
| s068 | 243 | update | `xfer' = [xfer EXCEPT ![g] = t]` | live | **rule** | solo: Settles |
| s069 | 250 | guard | `nw < MaxW` | env | env: not mutated |  |
| s070 | 251 | guard | `l = ldr[g]` | env | env: not mutated |  |
| s071 | 252 | guard | `ph[l] # "stop"` | live | survived | solo: 1211 states, mutant 1527 |
| s072 | 253 | guard | `xfer[g] = 0` | live | equivalent | solo: same graph (1211 states, 2856 steps); dead: same graph (1627 states, 3924 steps); absent: same graph (4226 states, 11697 steps); spare: same graph (2633 states, 9609 steps) |
| s073 | 254 | guard | `l \in LVot(g)` | live | equivalent | solo: same graph (1211 states, 2856 steps); dead: same graph (1627 states, 3924 steps); absent: same graph (4226 states, 11697 steps); spare: same graph (2633 states, 9609 steps) |
| s074 | 255 | update | `log' = Add(g, W)` | env | env: not mutated |  |
| s075 | 256 | update | `nw' = nw + 1` | env | env: not mutated |  |
| s076 | 262 | guard | `ph[Lv] = "stop"` | live | **rule** | solo: Settles |
| s077 | 263 | guard | `g \in Mine` | live | equivalent | solo: same graph (1211 states, 2856 steps); dead: same graph (1627 states, 3924 steps); absent: same graph (4226 states, 11697 steps); spare: same graph (2633 states, 9609 steps) |
| s078 | 264 | guard | `gok[g] = 0` | live | **rule** | dead: ExitSafe |
| s079 | 265 | guard | `l = ldr[g]` | live | **rule** | dead: Settles |
| s080 | 266 | guard | `l # Lv` | live | survived | solo: 1211 states, mutant 2153 |
| s081 | 267 | guard | `Lk(Lv, l)` | env | env: not mutated |  |
| s082 | 268 | guard | `~\E x \in msgs : x.g = g` | live | **rule** | solo: Settles |
| s083 | 269 | update | `msgs' = msgs \cup {[t \|-> "ask", g \|-> g, s \|-> Lv, d \|-> l, i \|-> 0]}` | live | **rule** | solo: Settles |
| s084 | 276 | guard | `x.t = "ask"` | live | equivalent | solo: same graph (1211 states, 2856 steps); dead: same graph (1627 states, 3924 steps); absent: same graph (4226 states, 11697 steps); spare: same graph (2633 states, 9609 steps) |
| s085 | 277 | guard | `x.d = ldr[x.g]` | live | equivalent | solo: same graph (1211 states, 2856 steps); dead: same graph (1627 states, 3924 steps); absent: same graph (4226 states, 11697 steps); spare: same graph (2633 states, 9609 steps) |
| s086 | 278 | guard | `Lk(x.d, Lv)` | env | env: not mutated |  |
| s087 | 279 | guard | `Lv \in saw[x.d]` | env | env: not mutated |  |
| s088 | 280 | guard | `~Pending(x.g)` | live | **rule** | absent: ExitSafe |
| s089 | 281 | guard | `Maj({v \in Vot(x.g) \ {Lv} : Ans(x.d, v)}, Vot(x.g))` | live | **rule** | solo: ExitSafe |
| s090 | 282 | guard | `\A v \in Left(x.g, x.d) : Hold(x.g, v) >= cmt[x.g]` | live | survived | solo: same graph (1211 states, 2856 steps); dead: 1627 states each; only in the model 0 states, 0 steps; only in the mutant 0 states, 4 steps |
| s091 | 283 | guard | `Lv \notin Vot(x.g) \/ ~Heals(x.g, x.d)` | live | survived | solo: same graph (1211 states, 2856 steps); dead: same graph (1627 states, 3924 steps); absent: same graph (4226 states, 11697 steps); spare: 2633 states, mutant 7417 |
| s092 | 284 | update | `msgs' = (msgs \ {x}) \cup {[t \|-> "ok", g \|-> x.g, s \|-> x.d, d \|-> Lv, i \|-> LeftHold(...` | live | **rule** | solo: Settles |
| s093 | 289 | guard | `x.t = "ok"` | live | **rule** | solo: Settles |
| s094 | 290 | guard | `ph[Lv] = "stop"` | live | equivalent | solo: same graph (1211 states, 2856 steps); dead: same graph (1627 states, 3924 steps); absent: same graph (4226 states, 11697 steps); spare: same graph (2633 states, 9609 steps) |
| s095 | 291 | update | `gok' = [gok EXCEPT ![x.g] = x.i]` | live | **rule** | solo: Settles |
| s096 | 292 | update | `msgs' = msgs \ {x}` | live | **rule** | dead: Settles |
| s097 | 298 | guard | `"goindex" \in Fix` | env | env: not mutated |  |
| s098 | 299 | guard | `ph[Lv] = "stop"` | live | equivalent | solo: same graph (1211 states, 2856 steps); dead: same graph (1627 states, 3924 steps); absent: same graph (4226 states, 11697 steps); spare: same graph (2633 states, 9609 steps) |
| s099 | 300 | guard | `gok[g] > 0` | live | **rule** | solo: Settles |
| s100 | 301 | guard | `Hold(g, Lv) > gok[g]` | live | **rule** | solo: Settles |
| s101 | 302 | update | `gok' = [gok EXCEPT ![g] = 0]` | live | **rule** | dead: Settles |
| s102 | 308 | guard | `ph[Lv] = "stop"` | live | **rule** | solo: Settles |
| s103 | 309 | guard | `\A g \in Mine : gok[g] > 0` | live | equivalent | solo: same graph (1211 states, 2856 steps); dead: same graph (1627 states, 3924 steps); absent: same graph (4226 states, 11697 steps); spare: same graph (2633 states, 9609 steps) |
| s104 | 310 | guard | `"goindex" \in Fix => \A g \in Mine : Hold(g, Lv) <= gok[g]` | live | **rule** | dead: NoLoss |
| s105 | 311 | guard | `\A g \in Grp : ldr[g] # Lv` | live | **rule** | dead: ExitSafe |
| s106 | 318 | guard | `ph[Lv] = "stop"` | live | **rule** | solo: Settles |
| s107 | 319 | guard | `lms` | live | survived | solo: 1211 states, mutant 1349 |
| s108 | 320 | guard | `g \in Mine` | live | equivalent | solo: same graph (1211 states, 2856 steps); dead: same graph (1627 states, 3924 steps); absent: same graph (4226 states, 11697 steps); spare: same graph (2633 states, 9609 steps) |
| s109 | 321 | guard | `Lv \in LOwn(g)` | live | survived | solo: 1211 states, mutant 1251 |
| s110 | 322 | guard | `~Carry(g)` | live | survived | solo: 1211 states, mutant 1292 |

## The mutants of the rules

| mutant | kind | line | change | class | caught by, or the check |
|---|---|---|---|---|---|
| s004.drop | drop-guard | 145 | drop: ~Pending(g) | caught | spare: OneChange |
| s007.drop | drop-guard | 148 | drop: s \notin Plc(g) | caught | spare: NoStuck |
| s010.drop | drop-update | 151 | drop: log' = Add(g, P((Plc(g) \ {r}) \cup {s})) | caught | spare: Settles |
| s011.drop | drop-guard | 156 | drop: l = ldr[g] | caught | dead: NoPickRetiring |
| s012.drop | drop-guard | 157 | drop: ~Pending(g) | caught | absent: OneChange |
| s013.drop | drop-guard | 158 | drop: s \in Plc(g) | caught | spare: HealSteps |
| s015.drop | drop-guard | 160 | drop: ~Ret(l, s) | caught | solo: NoPickRetiring |
| s016.drop | drop-guard | 161 | drop: Ans(l, s) | caught | dead: HealSteps |
| s017.drop | drop-update | 162 | drop: log' = Add(g, C(Vot(g), Lrn(g) \cup {s})) | caught | absent: Settles |
| s019.drop | drop-guard | 169 | drop: ~Pending(g) | caught | spare: OneChange |
| s021.drop | drop-guard | 171 | drop: Cardinality(Vot(g)) = 3 | caught | absent: HealSteps |
| s025.drop | drop-guard | 175 | drop: Hold(g, s) >= cmt[g] | caught | spare: HealSteps |
| s025.flip1 | flip | 175 | >= to > in: /\ Hold(g, s) >= cmt[g] | caught | spare: NoStuck |
| s026.drop | drop-update | 176 | drop: log' = Add(g, C(Vot(g) \cup {s}, Lrn(g) \ {s})) | caught | spare: Settles |
| s028.drop | drop-guard | 183 | drop: ~Pending(g) | caught | spare: OneChange |
| s029.drop | drop-guard | 184 | drop: Cardinality(Vot(g)) = 4 | caught | spare: NoShrink |
| s034.drop | drop-update | 189 | drop: log' = Add(g, C(Vot(g) \ {r}, Lrn(g))) | caught | spare: Settles |
| s036.drop | drop-guard | 196 | drop: ~Pending(g) | caught | dead: OneChange |
| s039.drop | drop-guard | 199 | drop: "deadask" \in Fix => \E x \in msgs : x.t = "ask" /\ x.g = g /\ x.d = l | caught | dead: ExitSafe |
| s044.drop | drop-update | 204 | drop: log' = Add(g, C(Vot(g) \ {d}, Lrn(g))) | caught | dead: Settles |
| s046.drop | drop-guard | 211 | drop: ~Pending(g) | caught | solo: OneChange |
| s051.drop | drop-guard | 216 | drop: Ans(l, s) | caught | solo: HealSteps |
| s052.drop | drop-guard | 217 | drop: Hold(g, s) >= cmt[g] | caught | solo: HealSteps |
| s052.flip1 | flip | 217 | >= to > in: /\ Hold(g, s) >= cmt[g] | survived | solo: 1211 states, mutant 379 |
| s055.drop | drop-guard | 225 | drop: ~Pending(g) | caught | solo: OneChange |
| s056.drop | drop-guard | 226 | drop: Cardinality(Vot(g)) = 2 | caught | dead: NoShrink |
| s060.drop | drop-update | 230 | drop: log' = Add(g, C(Vot(g) \ {Lv}, Lrn(g))) | caught | solo: Settles |
| s061.drop | drop-guard | 236 | drop: l = ldr[g] | caught | absent: Settles |
| s067.drop | drop-guard | 242 | drop: Ans(l, t) | caught | dead: Settles |
| s068.drop | drop-update | 243 | drop: xfer' = [xfer EXCEPT ![g] = t] | caught | solo: Settles |
| s076.drop | drop-guard | 262 | drop: ph[Lv] = "stop" | caught | solo: Settles |
| s078.drop | drop-guard | 264 | drop: gok[g] = 0 | caught | dead: ExitSafe |
| s079.drop | drop-guard | 265 | drop: l = ldr[g] | caught | dead: Settles |
| s082.drop | drop-guard | 268 | drop: ~\E x \in msgs : x.g = g | caught | solo: Settles |
| s083.drop | drop-update | 269 | drop: msgs' = msgs \cup {[t \|-> "ask", g \|-> g, s \|-> Lv, d \|-> l, i \|-> 0]} | caught | solo: Settles |
| s088.drop | drop-guard | 280 | drop: ~Pending(x.g) | caught | absent: ExitSafe |
| s089.drop | drop-guard | 281 | drop: Maj({v \in Vot(x.g) \ {Lv} : Ans(x.d, v)}, Vot(x.g)) | caught | solo: ExitSafe |
| s092.drop | drop-update | 284 | drop: msgs' = (msgs \ {x}) \cup {[t \|-> "ok", g \|-> x.g, s \|-> x.d, d \|-> Lv, i \|-> LeftHold(... | caught | solo: Settles |
| s093.drop | drop-guard | 289 | drop: x.t = "ok" | caught | solo: Settles |
| s095.drop | drop-update | 291 | drop: gok' = [gok EXCEPT ![x.g] = x.i] | caught | solo: Settles |
| s096.drop | drop-update | 292 | drop: msgs' = msgs \ {x} | caught | dead: Settles |
| s099.drop | drop-guard | 300 | drop: gok[g] > 0 | caught | solo: Settles |
| s099.flip1 | flip | 300 | > to >= in: /\ gok[g] > 0 | caught | solo: Settles |
| s100.drop | drop-guard | 301 | drop: Hold(g, Lv) > gok[g] | caught | solo: Settles |
| s100.flip1 | flip | 301 | > to >= in: /\ Hold(g, Lv) > gok[g] | caught | solo: Settles |
| s101.drop | drop-update | 302 | drop: gok' = [gok EXCEPT ![g] = 0] | caught | dead: Settles |
| s102.drop | drop-guard | 308 | drop: ph[Lv] = "stop" | caught | solo: Settles |
| s104.drop | drop-guard | 310 | drop: "goindex" \in Fix => \A g \in Mine : Hold(g, Lv) <= gok[g] | caught | dead: NoLoss |
| s104.flip1 | flip | 310 | <= to < in: /\ "goindex" \in Fix => \A g \in Mine : Hold(g, Lv) <= gok[g] | caught | solo: NoStuck |
| s105.drop | drop-guard | 311 | drop: \A g \in Grp : ldr[g] # Lv | caught | dead: ExitSafe |
| s106.drop | drop-guard | 318 | drop: ph[Lv] = "stop" | caught | solo: Settles |

## Text the tool did not read as a site

- line 312: GoDown is an action defined outside the marked regions, so nothing in it is mutated: /\ GoDown(Lv, "out")
- line 323: GoDown is an action defined outside the marked regions, so nothing in it is mutated: /\ GoDown(Lv, "down")
