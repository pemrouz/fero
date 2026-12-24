# Mutants of Drain

Made by `models/tools/mutants.py` (decision V5-62; REQUIREMENTS DEV-03, counted by DEV-10 (c) and (d)). Every run, with its TLC line, was in `mutants.json` beside this file, kept in git at fef77d86.

- Model: `Drain.tla`
- Bounds, in the order run: `d-m1` (1070 states), `d-m2` (11558 states)
- A run that passes 10 times the model's states on its bound, with nothing broken, is unbounded. Limit: 600 s a run. TLC workers: 1. TLC 2026.12.16.022133.

**ok: caught 24 of 24 (100.0 %), bar 85 %; flips and swaps 0 of 0 (-).** Rules 24, made 24, equivalent 0, frame-dead 0. A rule's own drop is caught by construction, so the bar is read on the whole, and the flips and swaps are also given apart.

| kind | made | frame-dead | equivalent | scored | caught | ill-formed | unbounded | timeout | tlc-failed | survived | caught of scored |
|---|---|---|---|---|---|---|---|---|---|---|---|
| drops (guards and updates) | 24 | 0 | 0 | 24 | 24 | 0 | 0 | 0 | 0 | 0 | 100.0 % |
| flips and swaps | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | 0 | - |
| **all** | 24 | 0 | 0 | 24 | 24 | 0 | 0 | 0 | 0 | 0 | 100.0 % |

Not the score: with ill-formed and unbounded counted as caught, 24 of 24.

## The sites and the ablation

Each guard and update dropped alone. A site is a rule only if a property then fails.

| site | line | kind | text | tag | drop | caught by, or the check |
|---|---|---|---|---|---|---|
| s01 | 113 | guard | `cl[i].st = "new"` | env | env: not mutated |  |
| s02 | 114 | guard | `ph[s] # "gone"` | env | env: not mutated |  |
| s03 | 115 | guard | `ph[s] = "drain"` | live | survived | d-m1: 1070 states, mutant 1223 |
| s04 | 116 | update | `cl' = [cl EXCEPT ![i] = C("mv", s, 0, "")]` | live | survived | d-m1: 1070 states, mutant 995 |
| s05 | 121 | guard | `cl[i].st = "new"` | env | env: not mutated |  |
| s06 | 122 | guard | `ph[s] # "gone"` | env | env: not mutated |  |
| s07 | 123 | guard | `ph[s] = "run"` | live | **rule** | d-m1: NoTakeWhileStopping |
| s08 | 124 | guard | `ldr[G(i)] = s` | live | **rule** | d-m1: NoStuck |
| s09 | 125 | guard | `xfer[G(i)] = 0` | live | equivalent | d-m1: same graph (1070 states, 2691 steps); d-m2: same graph (11558 states, 51996 steps) |
| s10 | 126 | update | `cl' = [cl EXCEPT ![i] = C("rn", s, s, "")]` | live | survived | d-m1: 1070 states, mutant 907 |
| s11 | 131 | guard | `cl[i].st = "new"` | env | env: not mutated |  |
| s12 | 132 | guard | `ph[s] # "gone"` | env | env: not mutated |  |
| s13 | 133 | guard | `ph[s] = "run"` | live | **rule** | d-m1: NoTakeWhileStopping |
| s14 | 134 | guard | `ldr[G(i)] \notin {0, s}` | live | ill-formed | d-m1: Error: Evaluating invariant NoStuck failed. Attempted to apply function: <<"gone", "run", "run">> to argument 0, which is not in the domain of the function. |
| s15 | 135 | guard | `Lk(s, ldr[G(i)])` | env | env: not mutated |  |
| s16 | 136 | update | `cl' = [cl EXCEPT ![i] = C("fw", s, ldr[G(i)], "")]` | live | survived | d-m1: 1070 states, mutant 314 |
| s17 | 142 | guard | `cl[i].st = "fw"` | live | ill-formed | d-m1: Error: Attempted to apply function: <<"run", "run", "run">> to argument 0, which is not in the domain of the function. While working on the initial state: /\ lms = FALSE /\ cut = {} /\ sawD = <<{},... |
| s18 | 143 | guard | `ph[cl[i].ld] = "run"` | live | **rule** | d-m1: NoTakeWhileStopping |
| s19 | 144 | guard | `ldr[G(i)] = cl[i].ld` | live | equivalent | d-m1: same graph (1070 states, 2691 steps); d-m2: same graph (11558 states, 51996 steps) |
| s20 | 145 | guard | `xfer[G(i)] = 0` | live | equivalent | d-m1: same graph (1070 states, 2691 steps); d-m2: same graph (11558 states, 51996 steps) |
| s21 | 146 | update | `cl' = [cl EXCEPT ![i] = C("rn", @.at, @.ld, "")]` | live | **rule** | d-m1: Settles |
| s22 | 151 | guard | `cl[i].st = "fw"` | live | ill-formed | d-m1: Error: Attempted to apply function: <<"run", "run", "run">> to argument 0, which is not in the domain of the function. While working on the initial state: /\ lms = FALSE /\ cut = {} /\ sawD = <<{},... |
| s23 | 152 | guard | `ph[cl[i].ld] = "drain" \/ ldr[G(i)] # cl[i].ld \/ xfer[G(i)] # 0` | live | survived | d-m1: 1070 states, mutant 1112 |
| s24 | 153 | update | `cl' = [cl EXCEPT ![i] = C("mv", @.at, @.ld, "")]` | live | **rule** | d-m1: Settles |
| s25 | 159 | guard | `l = ldr[g]` | live | **rule** | d-m1: NoXferWithCalls |
| s26 | 160 | guard | `ph[l] = "drain"` | live | **rule** | d-m1: Settles |
| s27 | 161 | guard | `xfer[g] = 0` | live | survived | d-m1: 1070 states each; only in the model 0 states, 0 steps; only in the mutant 0 states, 180 steps |
| s28 | 162 | guard | `t \in V[g] \ {l}` | live | **rule** | d-m1: Settles |
| s29 | 163 | guard | `t \notin sawD[l]` | live | **rule** | d-m2: NoXferToDraining |
| s30 | 164 | guard | `ph[t] # "gone" /\ Lk(l, t)` | env | env: not mutated |  |
| s31 | 165 | guard | `~RunsIn(l, g)` | live | **rule** | d-m1: NoXferWithCalls |
| s32 | 166 | update | `xfer' = [xfer EXCEPT ![g] = t]` | live | **rule** | d-m1: Settles |
| s33 | 172 | guard | `ph[s] = "drain"` | live | **rule** | d-m1: DrainedTrue |
| s34 | 173 | guard | `~dd[s]` | live | **rule** | d-m2: Settles |
| s35 | 174 | guard | `~AskOut(s)` | live | **rule** | d-m2: DrainedTrue |
| s36 | 175 | guard | `~Running(s)` | live | **rule** | d-m1: DrainedTrue |
| s37 | 176 | update | `dd' = [dd EXCEPT ![s] = TRUE]` | live | **rule** | d-m2: Settles |
| s38 | 183 | guard | `ph[s] = "drain"` | live | **rule** | d-m1: Settles |
| s39 | 184 | guard | `\A g \in Grp : ldr[g] = s => V[g] \ {s} \subseteq sawD[s] \cup {v \in M : ph[v] = "gone"}` | live | **rule** | d-m1: ExitHandsOver |
| s40 | 185 | guard | `~AskOut(s)` | live | **rule** | d-m2: NoCutOff |
| s41 | 186 | guard | `~Runs(s)` | live | **rule** | d-m1: NoCutOff |
| s42 | 187 | guard | `\A g \in Grp : s \in V[g] => FollowerFree(s, g)` | live | **rule** | d-m2: NoCutOff |
| s43 | 194 | guard | `ph[s] = "drain"` | live | **rule** | d-m1: Settles |
| s44 | 195 | guard | `lms` | live | **rule** | d-m1: ExitHandsOver |

## The mutants of the rules

| mutant | kind | line | change | class | caught by, or the check |
|---|---|---|---|---|---|
| s07.drop | drop-guard | 123 | drop: ph[s] = "run" | caught | d-m1: NoTakeWhileStopping |
| s08.drop | drop-guard | 124 | drop: ldr[G(i)] = s | caught | d-m1: NoStuck |
| s13.drop | drop-guard | 133 | drop: ph[s] = "run" | caught | d-m1: NoTakeWhileStopping |
| s18.drop | drop-guard | 143 | drop: ph[cl[i].ld] = "run" | caught | d-m1: NoTakeWhileStopping |
| s21.drop | drop-update | 146 | drop: cl' = [cl EXCEPT ![i] = C("rn", @.at, @.ld, "")] | caught | d-m1: Settles |
| s24.drop | drop-update | 153 | drop: cl' = [cl EXCEPT ![i] = C("mv", @.at, @.ld, "")] | caught | d-m1: Settles |
| s25.drop | drop-guard | 159 | drop: l = ldr[g] | caught | d-m1: NoXferWithCalls |
| s26.drop | drop-guard | 160 | drop: ph[l] = "drain" | caught | d-m1: Settles |
| s28.drop | drop-guard | 162 | drop: t \in V[g] \ {l} | caught | d-m1: Settles |
| s29.drop | drop-guard | 163 | drop: t \notin sawD[l] | caught | d-m2: NoXferToDraining |
| s31.drop | drop-guard | 165 | drop: ~RunsIn(l, g) | caught | d-m1: NoXferWithCalls |
| s32.drop | drop-update | 166 | drop: xfer' = [xfer EXCEPT ![g] = t] | caught | d-m1: Settles |
| s33.drop | drop-guard | 172 | drop: ph[s] = "drain" | caught | d-m1: DrainedTrue |
| s34.drop | drop-guard | 173 | drop: ~dd[s] | caught | d-m2: Settles |
| s35.drop | drop-guard | 174 | drop: ~AskOut(s) | caught | d-m2: DrainedTrue |
| s36.drop | drop-guard | 175 | drop: ~Running(s) | caught | d-m1: DrainedTrue |
| s37.drop | drop-update | 176 | drop: dd' = [dd EXCEPT ![s] = TRUE] | caught | d-m2: Settles |
| s38.drop | drop-guard | 183 | drop: ph[s] = "drain" | caught | d-m1: Settles |
| s39.drop | drop-guard | 184 | drop: \A g \in Grp : ldr[g] = s => V[g] \ {s} \subseteq sawD[s] \cup {v \in M : ph[v] = "gone"} | caught | d-m1: ExitHandsOver |
| s40.drop | drop-guard | 185 | drop: ~AskOut(s) | caught | d-m2: NoCutOff |
| s41.drop | drop-guard | 186 | drop: ~Runs(s) | caught | d-m1: NoCutOff |
| s42.drop | drop-guard | 187 | drop: \A g \in Grp : s \in V[g] => FollowerFree(s, g) | caught | d-m2: NoCutOff |
| s43.drop | drop-guard | 194 | drop: ph[s] = "drain" | caught | d-m1: Settles |
| s44.drop | drop-guard | 195 | drop: lms | caught | d-m1: ExitHandsOver |

## Text the tool did not read as a site

- line 188: GoOut is an action defined outside the marked regions, so nothing in it is mutated: /\ GoOut(s)
- line 196: GoOut is an action defined outside the marked regions, so nothing in it is mutated: /\ GoOut(s)
