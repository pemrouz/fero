# Mutants of HealElect

Made by `models/tools/mutants.py` (decision V5-62; REQUIREMENTS DEV-03, counted by DEV-10 (c) and (d)). `mutants.json` beside this file holds every run, with its TLC line.

- Model: `HealElect.tla`
- Bounds, in the order run: `crash` (427 states), `down` (17056 states), `drain` (9128 states), `stall` (20094 states), `wire` (28475 states), `vote` (29923 states), `hint` (34337 states), `both` (50236 states)
- A run that passes 10 times the model's states on its bound, with nothing broken, is unbounded. Limit: 600 s a run. TLC workers: 1. TLC 2026.12.16.022133.

**ok: caught 62 of 62 (100.0 %), bar 85 %; flips and swaps 5 of 5 (100.0 %).** Rules 57, made 63, equivalent 1, frame-dead 0. A rule's own drop is caught by construction, so the bar is read on the whole, and the flips and swaps are also given apart.

| kind | made | frame-dead | equivalent | scored | caught | ill-formed | unbounded | timeout | tlc-failed | survived | caught of scored |
|---|---|---|---|---|---|---|---|---|---|---|---|
| drops (guards and updates) | 57 | 0 | 0 | 57 | 57 | 0 | 0 | 0 | 0 | 0 | 100.0 % |
| flips and swaps | 6 | 0 | 1 | 5 | 5 | 0 | 0 | 0 | 0 | 0 | 100.0 % |
| **all** | 63 | 0 | 1 | 62 | 62 | 0 | 0 | 0 | 0 | 0 | 100.0 % |

Not the score: with ill-formed and unbounded counted as caught, 62 of 62.

## The sites and the ablation

Each guard and update dropped alone. A site is a rule only if a property then fails.

| site | line | kind | text | tag | drop | caught by, or the check |
|---|---|---|---|---|---|---|
| s001 | 115 | guard | `up[v]` | env | env: not mutated |  |
| s002 | 116 | guard | `term[g][v] < t` | live | **rule** | down: OneLeader |
| s003 | 120 | guard | `Cardinality({v \in M : Votes(g, v, t)} \cup {c}) * 2 > N` | live | **rule** | down: OneLeader |
| s004 | 129 | update | `term' = [term EXCEPT ![g] = [v \in M \|-> IF v = c \/ Votes(g, v, t) THEN t ELSE term[g]...` | live | **rule** | crash: OneLeader |
| s005 | 130 | update | `ldr' = [ldr EXCEPT ![g] = c]` | live | **rule** | crash: TermRoom |
| s006 | 131 | update | `cu' = [cu EXCEPT ![g] = [v \in M \|-> "no"]]` | live | survived | crash: 427 states, mutant 497 |
| s007 | 132 | update | `xfer' = [xfer EXCEPT ![g] = NoX]` | live | **rule** | hint: NoStuck |
| s008 | 133 | update | `ts' = [ts EXCEPT ![g][c] = IF @ = "held" THEN "idle" ELSE @]` | live | **rule** | crash: CountRight |
| s009 | 134 | update | `rr' = [rr EXCEPT ![c] = IF ts[g][c] = "held" THEN @ + 1 ELSE @]` | live | **rule** | crash: CountRight |
| s010 | 141 | guard | `up[c]` | env | env: not mutated |  |
| s011 | 142 | guard | `ldr[g] = 0` | live | **rule** | crash: NoDisrupt |
| s012 | 143 | guard | `thr[g][c]` | live | **rule** | vote: NoBadWin |
| s013 | 144 | guard | `term[g][c] < MaxTerm` | env | env: not mutated |  |
| s014 | 145 | guard | `Wins(g, c, term[g][c] + 1)` | live | **rule** | down: OneLeader |
| s015 | 154 | guard | `ldr[g] # 0` | env | env: not mutated |  |
| s016 | 155 | update | `term' = [term EXCEPT ![g] = [v \in M \|-> IF up[v] THEN term[g][ldr[g]] ELSE term[g][v]]]` | live | **rule** | crash: Settles |
| s017 | 156 | update | `cu' = [cu EXCEPT ![g] = [v \in M \|-> IF v = ldr[g] \/ ~up[v] THEN cu[g][v] ELSE IF thr[...` | live | **rule** | crash: NoStuck |
| s018 | 163 | guard | `up[m]` | env | env: not mutated |  |
| s019 | 164 | guard | `~main[m]` | live | **rule** | crash: Settles |
| s020 | 165 | update | `judged' = [judged EXCEPT ![m] = FALSE]` | live | **rule** | stall: StallLeadsNone |
| s021 | 169 | guard | `up[m]` | env | env: not mutated |  |
| s022 | 170 | guard | `main[m]` | live | **rule** | stall: Settles |
| s023 | 171 | update | `judged' = [judged EXCEPT ![m] = TRUE]` | live | **rule** | stall: NoStuck |
| s024 | 177 | guard | `up[m]` | env | env: not mutated |  |
| s025 | 178 | update | `thr' = [thr EXCEPT ![g][m] = judged[m]]` | live | **rule** | stall: StallLeadsNone |
| s026 | 187 | guard | `ldr[g] # 0` | env | env: not mutated |  |
| s027 | 188 | guard | `~thr[g][ldr[g]] \/ leaving[ldr[g]]` | live | **rule** | stall: TermRoom |
| s028 | 189 | guard | `xfer[g].t = 0` | live | survived | crash: same graph (427 states, 870 steps); down: same graph (17056 states, 47855 steps); drain: 9128 states, mutant 21530 |
| s029 | 190 | guard | `t # ldr[g]` | env | env: not mutated |  |
| s030 | 191 | guard | `cu[g][t] = "ok"` | live | **rule** | drain: TransferSound |
| s031 | 192 | guard | `~leaving[t]` | live | equivalent | crash: same graph (427 states, 870 steps); down: same graph (17056 states, 47855 steps); drain: same graph (9128 states, 26962 steps); stall: same graph (20094 states, 67603 steps); wire: same graph (28475 states, 113078 steps); vote: same graph (29923 states, 114510 steps); hint: same graph (34337 states, 107909 steps); both: same graph (50236 states, 178191 steps) |
| s032 | 193 | update | `xfer' = [xfer EXCEPT ![g] = X(t, "away", TRUE)]` | live | survived | crash: same graph (427 states, 870 steps); down: same graph (17056 states, 47855 steps); drain: 9128 states, mutant 19522 |
| s033 | 194 | update | `msgs' = msgs \cup {TN(g, t, "away")}` | live | **rule** | drain: Settles |
| s034 | 203 | guard | `up[m]` | env | env: not mutated |  |
| s035 | 204 | guard | `ts[g][m] = "idle"` | live | **rule** | crash: CountRight |
| s036 | 205 | guard | `pref[g] = m` | live | **rule** | crash: Settles |
| s037 | 206 | guard | `ldr[g] # m` | live | equivalent | crash: same graph (427 states, 870 steps); down: same graph (17056 states, 47855 steps); drain: same graph (9128 states, 26962 steps); stall: same graph (20094 states, 67603 steps); wire: same graph (28475 states, 113078 steps); vote: same graph (29923 states, 114510 steps); hint: same graph (34337 states, 107909 steps); both: same graph (50236 states, 178191 steps) |
| s038 | 207 | guard | `cu[g][m] # "no"` | live | survived | crash: 427 states, mutant 1370 |
| s039 | 208 | guard | `thr[g][m]` | live | **rule** | stall: Settles |
| s040 | 209 | guard | `~leaving[m]` | live | **rule** | drain: Settles |
| s041 | 210 | update | `ts' = [ts EXCEPT ![g][m] = "wait"]` | live | survived | crash: 427 states each; only in the model 80 states, 212 steps; only in the mutant 80 states, 212 steps |
| s042 | 211 | update | `wq' = [wq EXCEPT ![m] = @ \cup {g}]` | live | **rule** | crash: NoStuck |
| s043 | 220 | guard | `up[m]` | env | env: not mutated |  |
| s044 | 221 | guard | `g \in wq[m]` | live | survived | crash: 427 states each; only in the model 0 states, 0 steps; only in the mutant 0 states, 56 steps |
| s045 | 222 | guard | `cnt[m] < Cap` | live | **rule** | crash: TypeOK |
| s046 | 223 | guard | `\A h \in wq[m] : Busy[h] <= Busy[g]` | live | **rule** | crash: BusiestFirst |
| s047 | 224 | guard | `pref[g] = m` | live | survived | crash: same graph (427 states, 870 steps); down: same graph (17056 states, 47855 steps); drain: same graph (9128 states, 26962 steps); stall: same graph (20094 states, 67603 steps); wire: same graph (28475 states, 113078 steps); vote: same graph (29923 states, 114510 steps); hint: 34337 states, mutant 34637 |
| s048 | 225 | guard | `ldr[g] \notin {0, m}` | live | equivalent | crash: same graph (427 states, 870 steps); down: same graph (17056 states, 47855 steps); drain: same graph (9128 states, 26962 steps); stall: same graph (20094 states, 67603 steps); wire: same graph (28475 states, 113078 steps); vote: same graph (29923 states, 114510 steps); hint: same graph (34337 states, 107909 steps); both: same graph (50236 states, 178191 steps) |
| s049 | 226 | guard | `cu[g][m] # "no"` | live | survived | crash: same graph (427 states, 870 steps); down: 17056 states, mutant 17477 |
| s050 | 227 | guard | `thr[g][m]` | live | survived | crash: same graph (427 states, 870 steps); down: same graph (17056 states, 47855 steps); drain: same graph (9128 states, 26962 steps); stall: same graph (20094 states, 67603 steps); wire: same graph (28475 states, 113078 steps); vote: same graph (29923 states, 114510 steps); hint: same graph (34337 states, 107909 steps); both: 50236 states, mutant 50308 |
| s051 | 228 | guard | `~leaving[m]` | live | survived | crash: same graph (427 states, 870 steps); down: same graph (17056 states, 47855 steps); drain: 9128 states, mutant 9144 |
| s052 | 229 | update | `cnt' = [cnt EXCEPT ![m] = @ + 1]` | live | **rule** | crash: CountRight |
| s053 | 230 | update | `wq' = [wq EXCEPT ![m] = @ \ {g}]` | live | survived | crash: 427 states, mutant 563 |
| s054 | 231 | update | `ts' = [ts EXCEPT ![g][m] = "held"]` | live | **rule** | crash: CountRight |
| s055 | 232 | update | `msgs' = msgs \cup {Ask(g, m)}` | live | **rule** | crash: Settles |
| s056 | 237 | guard | `up[m]` | env | env: not mutated |  |
| s057 | 238 | guard | `g \in wq[m]` | live | **rule** | crash: Settles |
| s058 | 239 | guard | `cnt[m] < Cap` | live | **rule** | down: TypeOK |
| s059 | 240 | guard | `\A h \in wq[m] : Busy[h] <= Busy[g]` | live | **rule** | down: BusiestFirst |
| s060 | 241 | guard | `~(pref[g] = m /\ ldr[g] \notin {0, m} /\ cu[g][m] # "no" /\ thr[g][m] /\ ~leaving[m])` | live | **rule** | crash: Settles |
| s061 | 242 | update | `cnt' = [cnt EXCEPT ![m] = @ + 1]` | live | **rule** | down: CountRight |
| s062 | 243 | update | `wq' = [wq EXCEPT ![m] = @ \ {g}]` | live | **rule** | down: Settles |
| s063 | 244 | update | `ts' = [ts EXCEPT ![g][m] = "idle"]` | live | **rule** | down: NoStuck |
| s064 | 245 | update | `rr' = [rr EXCEPT ![m] = @ + 1]` | live | **rule** | down: CountRight |
| s065 | 256 | guard | `x.k = "ask"` | env | env: not mutated |  |
| s066 | 257 | guard | `ldr[x.g] = x.d` | env | env: not mutated |  |
| s067 | 258 | guard | `x.f = pref[x.g]` | live | survived | crash: same graph (427 states, 870 steps); down: same graph (17056 states, 47855 steps); drain: same graph (9128 states, 26962 steps); stall: same graph (20094 states, 67603 steps); wire: same graph (28475 states, 113078 steps); vote: same graph (29923 states, 114510 steps); hint: 34337 states each; only in the model 0 states, 0 steps; only in the mutant 0 states, 60 steps |
| s068 | 259 | guard | `xfer[x.g].t = 0` | live | survived | crash: same graph (427 states, 870 steps); down: 17056 states each; only in the model 0 states, 0 steps; only in the mutant 0 states, 172 steps |
| s069 | 260 | guard | `~leaving[x.f]` | live | **rule** | drain: TransferSound |
| s070 | 261 | guard | `cu[x.g][x.f] # "sick"` | live | **rule** | stall: TransferSound |
| s071 | 262 | guard | `cu[x.g][x.f] # "no"` | live | **rule** | down: TransferSound |
| s072 | 263 | update | `xfer' = [xfer EXCEPT ![x.g] = X(x.f, "hb", TRUE)]` | live | survived | crash: 427 states each; only in the model 60 states, 172 steps; only in the mutant 60 states, 172 steps |
| s073 | 264 | update | `msgs' = (msgs \ {x}) \cup {TN(x.g, x.f, "hb")}` | live | **rule** | crash: Settles |
| s074 | 270 | guard | `ldr[g] # 0` | env | env: not mutated |  |
| s075 | 271 | guard | `xfer[g].t # 0` | env | env: not mutated |  |
| s076 | 272 | guard | `~xfer[g].s` | live | **rule** | down: Settles |
| s077 | 273 | guard | `cu[g][xfer[g].t] # "no"` | live | **rule** | hint: TransferSound |
| s078 | 274 | update | `xfer' = [xfer EXCEPT ![g].s = TRUE]` | live | survived | crash: same graph (427 states, 870 steps); down: same graph (17056 states, 47855 steps); drain: same graph (9128 states, 26962 steps); stall: same graph (20094 states, 67603 steps); wire: same graph (28475 states, 113078 steps); vote: same graph (29923 states, 114510 steps); hint: 34337 states each; only in the model 3260 states, 13900 steps; only in the mutant 3260 states, 13900 steps |
| s079 | 275 | update | `msgs' = msgs \cup {TN(g, xfer[g].t, xfer[g].k)}` | live | survived | crash: same graph (427 states, 870 steps); down: same graph (17056 states, 47855 steps); drain: same graph (9128 states, 26962 steps); stall: same graph (20094 states, 67603 steps); wire: same graph (28475 states, 113078 steps); vote: same graph (29923 states, 114510 steps); hint: 34337 states, mutant 28037 |
| s080 | 284 | guard | `x.k = "tn"` | env | env: not mutated |  |
| s081 | 285 | guard | `up[x.d]` | env | env: not mutated |  |
| s082 | 286 | guard | `x.n >= term[x.g][x.d]` | live | survived | crash: same graph (427 states, 870 steps); down: 17056 states, mutant 17136 |
| s083 | 287 | guard | `ldr[x.g] # x.d` | env | env: not mutated |  |
| s084 | 288 | guard | `thr[x.g][x.d]` | live | **rule** | both: NoBadWin |
| s085 | 289 | guard | `"leavedrop" \in Fix => ~leaving[x.d]` | live | **rule** | drain: NoBadWin |
| s086 | 290 | guard | `"placedrop" \in Fix => (x.x = "hb" => ts[x.g][x.d] = "held")` | live | **rule** | down: PullsUnderCap |
| s087 | 291 | guard | `term[x.g][x.d] < MaxTerm` | env | env: not mutated |  |
| s088 | 292 | guard | `Wins(x.g, x.d, term[x.g][x.d] + 1)` | live | equivalent | crash: same graph (427 states, 870 steps); down: same graph (17056 states, 47855 steps); drain: same graph (9128 states, 26962 steps); stall: same graph (20094 states, 67603 steps); wire: same graph (28475 states, 113078 steps); vote: same graph (29923 states, 114510 steps); hint: same graph (34337 states, 107909 steps); both: same graph (50236 states, 178191 steps) |
| s089 | 293 | update | `msgs' = msgs \ {x}` | env | env: not mutated |  |
| s090 | 302 | guard | `ts[g][m] = "held"` | env | env: not mutated |  |
| s091 | 303 | guard | `ldr[g] # m` | live | equivalent | crash: same graph (427 states, 870 steps); down: same graph (17056 states, 47855 steps); drain: same graph (9128 states, 26962 steps); stall: same graph (20094 states, 67603 steps); wire: same graph (28475 states, 113078 steps); vote: same graph (29923 states, 114510 steps); hint: same graph (34337 states, 107909 steps); both: same graph (50236 states, 178191 steps) |
| s092 | 304 | guard | `Gone(g, m) \/ bud.late < MaxLate` | env | env: not mutated |  |
| s093 | 305 | update | `ts' = [ts EXCEPT ![g][m] = "idle"]` | live | **rule** | down: CountRight |
| s094 | 306 | update | `rr' = [rr EXCEPT ![m] = @ + 1]` | live | **rule** | down: CountRight |
| s095 | 307 | update | `bud' = [bud EXCEPT !.late = IF Gone(g, m) THEN @ ELSE @ + 1]` | env | env: not mutated |  |
| s096 | 308 | update | `gu' = IF Track /\ bud.lose > 0 THEN gu \cup {g} ELSE gu` | env | env: not mutated |  |
| s097 | 313 | guard | `rr[m] > 0` | env | env: not mutated |  |
| s098 | 314 | update | `rr' = [rr EXCEPT ![m] = @ - 1]` | live | **rule** | crash: CountRight |
| s099 | 315 | update | `cnt' = [cnt EXCEPT ![m] = @ - 1]` | live | **rule** | crash: CountRight |
| s100 | 321 | guard | `ldr[g] # 0` | env | env: not mutated |  |
| s101 | 322 | guard | `xfer[g].t # 0` | env | env: not mutated |  |
| s102 | 323 | guard | `XGone(g) \/ bud.late < MaxLate` | env | env: not mutated |  |
| s103 | 324 | update | `xfer' = [xfer EXCEPT ![g] = NoX]` | live | **rule** | down: Settles |
| s104 | 325 | update | `bud' = [bud EXCEPT !.late = IF XGone(g) THEN @ ELSE @ + 1]` | env | env: not mutated |  |
| s105 | 334 | guard | `x.k = "hint"` | env | env: not mutated |  |
| s106 | 335 | guard | `ldr[x.g] = x.d` | env | env: not mutated |  |
| s107 | 336 | guard | `x.h # x.d` | env | env: not mutated |  |
| s108 | 337 | guard | `~leaving[x.h]` | live | equivalent | crash: same graph (427 states, 870 steps); down: same graph (17056 states, 47855 steps); drain: same graph (9128 states, 26962 steps); stall: same graph (20094 states, 67603 steps); wire: same graph (28475 states, 113078 steps); vote: same graph (29923 states, 114510 steps); hint: same graph (34337 states, 107909 steps); both: same graph (50236 states, 178191 steps) |
| s109 | 338 | update | `msgs' = msgs \ {x}` | env | env: not mutated |  |
| s110 | 339 | update | `pref' = [pref EXCEPT ![x.g] = x.h]` | live | **rule** | hint: HintKept |
| s111 | 340 | update | `xfer' = [xfer EXCEPT ![x.g] = X(x.h, "hint", FALSE)]` | live | survived | crash: same graph (427 states, 870 steps); down: same graph (17056 states, 47855 steps); drain: same graph (9128 states, 26962 steps); stall: same graph (20094 states, 67603 steps); wire: same graph (28475 states, 113078 steps); vote: same graph (29923 states, 114510 steps); hint: 34337 states, mutant 17029 |
| s112 | 341 | update | `hn' = [hn EXCEPT ![x.g] = x.h]` | env | env: not mutated |  |
| s113 | 346 | guard | `x.k = "hint"` | env | env: not mutated |  |
| s114 | 347 | guard | `ldr[x.g] = x.d` | env | env: not mutated |  |
| s115 | 348 | guard | `x.h = x.d` | env | env: not mutated |  |
| s116 | 349 | update | `msgs' = msgs \ {x}` | env | env: not mutated |  |
| s117 | 350 | update | `pref' = [pref EXCEPT ![x.g] = x.h]` | live | **rule** | hint: HintKept |
| s118 | 351 | update | `hn' = [hn EXCEPT ![x.g] = x.h]` | env | env: not mutated |  |
| s119 | 357 | guard | `call.st = "main"` | env | env: not mutated |  |
| s120 | 358 | guard | `main[call.l]` | env | env: not mutated |  |
| s121 | 359 | update | `call' = [call EXCEPT !.st = "res"]` | live | **rule** | stall: NoStuck |
| s122 | 365 | guard | `call.st = "res"` | env | env: not mutated |  |
| s123 | 366 | guard | `ldr[call.g] = call.l` | live | equivalent | crash: same graph (427 states, 870 steps); down: same graph (17056 states, 47855 steps); drain: same graph (9128 states, 26962 steps); stall: same graph (20094 states, 67603 steps); wire: same graph (28475 states, 113078 steps); vote: same graph (29923 states, 114510 steps); hint: same graph (34337 states, 107909 steps); both: same graph (50236 states, 178191 steps) |
| s124 | 367 | guard | `term[call.g][call.l] = call.n` | live | **rule** | stall: NoLateApply |
| s125 | 368 | update | `call' = [call EXCEPT !.st = "done"]` | live | **rule** | stall: NoStuck |

## The mutants of the rules

| mutant | kind | line | change | class | caught by, or the check |
|---|---|---|---|---|---|
| s002.drop | drop-guard | 116 | drop: term[g][v] < t | caught | down: OneLeader |
| s002.flip1 | flip | 116 | < to <= in: /\ term[g][v] < t | caught | down: OneLeader |
| s003.drop | drop-guard | 120 | drop: Cardinality({v \in M : Votes(g, v, t)} \cup {c}) * 2 > N | caught | down: OneLeader |
| s003.flip1 | flip | 120 | > to >= in: /\ Cardinality({v \in M : Votes(g, v, t)} \cup {c}) * 2 > N | equivalent | crash: same graph (427 states, 870 steps); down: same graph (17056 states, 47855 steps); drain: same graph (9128 states, 26962 steps); stall: same graph (20094 states, 67603 steps); wire: same graph (28475 states, 113078 steps); vote: same graph (29923 states, 114510 steps); hint: same graph (34337 states, 107909 steps); both: same graph (50236 states, 178191 steps) |
| s004.drop | drop-update | 129 | drop: term' = [term EXCEPT ![g] = [v \in M \|-> IF v = c \/ Votes(g, v, t) THEN t ELSE term[g]... | caught | crash: OneLeader |
| s005.drop | drop-update | 130 | drop: ldr' = [ldr EXCEPT ![g] = c] | caught | crash: TermRoom |
| s007.drop | drop-update | 132 | drop: xfer' = [xfer EXCEPT ![g] = NoX] | caught | hint: NoStuck |
| s008.drop | drop-update | 133 | drop: ts' = [ts EXCEPT ![g][c] = IF @ = "held" THEN "idle" ELSE @] | caught | crash: CountRight |
| s009.drop | drop-update | 134 | drop: rr' = [rr EXCEPT ![c] = IF ts[g][c] = "held" THEN @ + 1 ELSE @] | caught | crash: CountRight |
| s011.drop | drop-guard | 142 | drop: ldr[g] = 0 | caught | crash: NoDisrupt |
| s012.drop | drop-guard | 143 | drop: thr[g][c] | caught | vote: NoBadWin |
| s014.drop | drop-guard | 145 | drop: Wins(g, c, term[g][c] + 1) | caught | down: OneLeader |
| s016.drop | drop-update | 155 | drop: term' = [term EXCEPT ![g] = [v \in M \|-> IF up[v] THEN term[g][ldr[g]] ELSE term[g][v]]] | caught | crash: Settles |
| s017.drop | drop-update | 156 | drop: cu' = [cu EXCEPT ![g] = [v \in M \|-> IF v = ldr[g] \/ ~up[v] THEN cu[g][v] ELSE IF thr[... | caught | crash: NoStuck |
| s019.drop | drop-guard | 164 | drop: ~main[m] | caught | crash: Settles |
| s020.drop | drop-update | 165 | drop: judged' = [judged EXCEPT ![m] = FALSE] | caught | stall: StallLeadsNone |
| s022.drop | drop-guard | 170 | drop: main[m] | caught | stall: Settles |
| s023.drop | drop-update | 171 | drop: judged' = [judged EXCEPT ![m] = TRUE] | caught | stall: NoStuck |
| s025.drop | drop-update | 178 | drop: thr' = [thr EXCEPT ![g][m] = judged[m]] | caught | stall: StallLeadsNone |
| s027.drop | drop-guard | 188 | drop: ~thr[g][ldr[g]] \/ leaving[ldr[g]] | caught | stall: TermRoom |
| s030.drop | drop-guard | 191 | drop: cu[g][t] = "ok" | caught | drain: TransferSound |
| s033.drop | drop-update | 194 | drop: msgs' = msgs \cup {TN(g, t, "away")} | caught | drain: Settles |
| s035.drop | drop-guard | 204 | drop: ts[g][m] = "idle" | caught | crash: CountRight |
| s036.drop | drop-guard | 205 | drop: pref[g] = m | caught | crash: Settles |
| s039.drop | drop-guard | 208 | drop: thr[g][m] | caught | stall: Settles |
| s040.drop | drop-guard | 209 | drop: ~leaving[m] | caught | drain: Settles |
| s042.drop | drop-update | 211 | drop: wq' = [wq EXCEPT ![m] = @ \cup {g}] | caught | crash: NoStuck |
| s045.drop | drop-guard | 222 | drop: cnt[m] < Cap | caught | crash: TypeOK |
| s045.flip1 | flip | 222 | < to <= in: /\ cnt[m] < Cap | caught | crash: TypeOK |
| s046.drop | drop-guard | 223 | drop: \A h \in wq[m] : Busy[h] <= Busy[g] | caught | crash: BusiestFirst |
| s046.flip1 | flip | 223 | <= to < in: /\ \A h \in wq[m] : Busy[h] <= Busy[g] | caught | crash: NoStuck |
| s052.drop | drop-update | 229 | drop: cnt' = [cnt EXCEPT ![m] = @ + 1] | caught | crash: CountRight |
| s054.drop | drop-update | 231 | drop: ts' = [ts EXCEPT ![g][m] = "held"] | caught | crash: CountRight |
| s055.drop | drop-update | 232 | drop: msgs' = msgs \cup {Ask(g, m)} | caught | crash: Settles |
| s057.drop | drop-guard | 238 | drop: g \in wq[m] | caught | crash: Settles |
| s058.drop | drop-guard | 239 | drop: cnt[m] < Cap | caught | down: TypeOK |
| s058.flip1 | flip | 239 | < to <= in: /\ cnt[m] < Cap | caught | down: TypeOK |
| s059.drop | drop-guard | 240 | drop: \A h \in wq[m] : Busy[h] <= Busy[g] | caught | down: BusiestFirst |
| s059.flip1 | flip | 240 | <= to < in: /\ \A h \in wq[m] : Busy[h] <= Busy[g] | caught | down: NoStuck |
| s060.drop | drop-guard | 241 | drop: ~(pref[g] = m /\ ldr[g] \notin {0, m} /\ cu[g][m] # "no" /\ thr[g][m] /\ ~leaving[m]) | caught | crash: Settles |
| s061.drop | drop-update | 242 | drop: cnt' = [cnt EXCEPT ![m] = @ + 1] | caught | down: CountRight |
| s062.drop | drop-update | 243 | drop: wq' = [wq EXCEPT ![m] = @ \ {g}] | caught | down: Settles |
| s063.drop | drop-update | 244 | drop: ts' = [ts EXCEPT ![g][m] = "idle"] | caught | down: NoStuck |
| s064.drop | drop-update | 245 | drop: rr' = [rr EXCEPT ![m] = @ + 1] | caught | down: CountRight |
| s069.drop | drop-guard | 260 | drop: ~leaving[x.f] | caught | drain: TransferSound |
| s070.drop | drop-guard | 261 | drop: cu[x.g][x.f] # "sick" | caught | stall: TransferSound |
| s071.drop | drop-guard | 262 | drop: cu[x.g][x.f] # "no" | caught | down: TransferSound |
| s073.drop | drop-update | 264 | drop: msgs' = (msgs \ {x}) \cup {TN(x.g, x.f, "hb")} | caught | crash: Settles |
| s076.drop | drop-guard | 272 | drop: ~xfer[g].s | caught | down: Settles |
| s077.drop | drop-guard | 273 | drop: cu[g][xfer[g].t] # "no" | caught | hint: TransferSound |
| s084.drop | drop-guard | 288 | drop: thr[x.g][x.d] | caught | both: NoBadWin |
| s085.drop | drop-guard | 289 | drop: "leavedrop" \in Fix => ~leaving[x.d] | caught | drain: NoBadWin |
| s086.drop | drop-guard | 290 | drop: "placedrop" \in Fix => (x.x = "hb" => ts[x.g][x.d] = "held") | caught | down: PullsUnderCap |
| s093.drop | drop-update | 305 | drop: ts' = [ts EXCEPT ![g][m] = "idle"] | caught | down: CountRight |
| s094.drop | drop-update | 306 | drop: rr' = [rr EXCEPT ![m] = @ + 1] | caught | down: CountRight |
| s098.drop | drop-update | 314 | drop: rr' = [rr EXCEPT ![m] = @ - 1] | caught | crash: CountRight |
| s099.drop | drop-update | 315 | drop: cnt' = [cnt EXCEPT ![m] = @ - 1] | caught | crash: CountRight |
| s103.drop | drop-update | 324 | drop: xfer' = [xfer EXCEPT ![g] = NoX] | caught | down: Settles |
| s110.drop | drop-update | 339 | drop: pref' = [pref EXCEPT ![x.g] = x.h] | caught | hint: HintKept |
| s117.drop | drop-update | 350 | drop: pref' = [pref EXCEPT ![x.g] = x.h] | caught | hint: HintKept |
| s121.drop | drop-update | 359 | drop: call' = [call EXCEPT !.st = "res"] | caught | stall: NoStuck |
| s124.drop | drop-guard | 367 | drop: term[call.g][call.l] = call.n | caught | stall: NoLateApply |
| s125.drop | drop-update | 368 | drop: call' = [call EXCEPT !.st = "done"] | caught | stall: NoStuck |
