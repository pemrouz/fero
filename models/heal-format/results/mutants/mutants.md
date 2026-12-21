# Mutants of Format

Made by `models/tools/mutants.py` (decision V5-62; REQUIREMENTS DEV-03, counted by DEV-10 (c) and (d)). `mutants.json` beside this file holds every run, with its TLC line.

- Model: `Format.tla`
- Bounds, in the order run: `roll` (5790 states), `after` (2875 states), `lead` (3863 states), `alter` (5028 states), `differs` (14 states), `split` (52790 states)
- A run that passes 10 times the model's states on its bound, with nothing broken, is unbounded. Limit: 600 s a run. TLC workers: 1. TLC 2026.12.16.022133.

**ok: caught 30 of 30 (100.0 %), bar 85 %; flips and swaps 7 of 7 (100.0 %).** Rules 23, made 30, equivalent 0, frame-dead 0. A rule's own drop is caught by construction, so the bar is read on the whole, and the flips and swaps are also given apart.

| kind | made | frame-dead | equivalent | scored | caught | ill-formed | unbounded | timeout | tlc-failed | survived | caught of scored |
|---|---|---|---|---|---|---|---|---|---|---|---|
| drops (guards and updates) | 23 | 0 | 0 | 23 | 23 | 0 | 0 | 0 | 0 | 0 | 100.0 % |
| flips and swaps | 7 | 0 | 0 | 7 | 7 | 0 | 0 | 0 | 0 | 0 | 100.0 % |
| **all** | 30 | 0 | 0 | 30 | 30 | 0 | 0 | 0 | 0 | 0 | 100.0 % |

Not the score: with ill-formed and unbounded counted as caught, 30 of 30.

## The sites and the ablation

Each guard and update dropped alone. A site is a rule only if a property then fails.

| site | line | kind | text | tag | drop | caught by, or the check |
|---|---|---|---|---|---|---|
| s01 | 158 | guard | `Alter` | env | env: not mutated |  |
| s02 | 159 | guard | `St(log[Home], Len(log[Home])) < 2` | env | env: not mutated |  |
| s03 | 160 | guard | `ldr[Home] # 0` | env | env: not mutated |  |
| s04 | 161 | update | `log' = [log EXCEPT ![Home] = Append(@, E("set", 2))]` | live | survived | roll: same graph (5790 states, 18240 steps); after: same graph (2875 states, 8874 steps); lead: same graph (3863 states, 11224 steps); alter: 5028 states, mutant 8 |
| s05 | 167 | guard | `g # Home` | env | env: not mutated |  |
| s06 | 168 | guard | `ldr[g] # 0` | env | env: not mutated |  |
| s07 | 169 | guard | `s <= St(log[Home], Known(Home, ldr[g]))` | live | **rule** | alter: TakeAfterHome |
| s08 | 170 | guard | `Tk(g, log[g], Len(log[g])) < s` | live | **rule** | alter: TakeAfterHome |
| s09 | 171 | update | `log' = [log EXCEPT ![g] = Append(@, E("take", s))]` | live | **rule** | alter: NoStuck |
| s10 | 176 | guard | `~answered` | live | equivalent | roll: same graph (5790 states, 18240 steps); after: same graph (2875 states, 8874 steps); lead: same graph (3863 states, 11224 steps); alter: same graph (5028 states, 22359 steps); differs: same graph (14 states, 19 steps); split: same graph (52790 states, 230429 steps) |
| s11 | 177 | guard | `\A g \in Grp : Tk(g, log[g], cmt[g]) >= 2` | live | **rule** | alter: AnswerAfterAll |
| s12 | 178 | update | `answered' = TRUE` | live | **rule** | alter: NoStuck |
| s13 | 185 | guard | `"rtake" \in Fix` | env | env: not mutated |  |
| s14 | 186 | guard | `g # Home` | env | env: not mutated |  |
| s15 | 187 | guard | `ldr[g] # 0` | env | env: not mutated |  |
| s16 | 188 | guard | `r <= Rv(log[Home], Known(Home, ldr[g]))` | live | **rule** | split: TakeAfterHome |
| s17 | 189 | guard | `Rt(g, log[g], Len(log[g])) < r` | live | **rule** | alter: TakeAfterHome |
| s18 | 190 | guard | `Speaks(code[ldr[g]], r)` | live | **rule** | split: TakeAfterHome |
| s19 | 191 | update | `log' = [log EXCEPT ![g] = Append(@, E("rt", r))]` | live | **rule** | split: NoStuck |
| s20 | 197 | guard | `"rtake" \in Fix` | env | env: not mutated |  |
| s21 | 198 | guard | `ldr[g] # 0` | env | env: not mutated |  |
| s22 | 199 | guard | `~Fits(g, ldr[g], ldr[g])` | live | **rule** | roll: Settles |
| s23 | 200 | update | `ldr' = [ldr EXCEPT ![g] = 0]` | live | **rule** | split: WritableOnOthers |
| s24 | 201 | update | `has' = [has EXCEPT ![g][ldr[g]] = Len(log[g])]` | env | env: not mutated |  |
| s25 | 207 | guard | `~roll` | env | env: not mutated |  |
| s26 | 208 | guard | `~Differs` | live | **rule** | differs: NoWrongFold |
| s27 | 209 | update | `roll' = TRUE` | env | env: not mutated |  |
| s28 | 217 | guard | `~up[m]` | env | env: not mutated |  |
| s29 | 218 | guard | `c \in (IF m = D THEN {1} ELSE {code[m]}) \cup (IF roll THEN {2} ELSE {})` | env | env: not mutated |  |
| s30 | 219 | guard | `m # D /\ roll => c = 2` | env | env: not mutated |  |
| s31 | 220 | guard | `c \in Allowed(OpenSet(m))` | live | **rule** | alter: RunsAllowed |
| s32 | 221 | update | `up' = [up EXCEPT ![m] = TRUE]` | env | env: not mutated |  |
| s33 | 222 | update | `code' = [code EXCEPT ![m] = c]` | env | env: not mutated |  |
| s34 | 223 | update | `stale' = (stale \/ (m = D /\ c = 2 /\ OwnSet(D) < 2))` | env | env: not mutated |  |
| s35 | 229 | guard | `"rv" \in Raise` | env | env: not mutated |  |
| s36 | 230 | guard | `roll` | env | env: not mutated |  |
| s37 | 231 | guard | `ldr[Home] # 0` | env | env: not mutated |  |
| s38 | 232 | guard | `v > Rv(log[Home], Len(log[Home]))` | live | **rule** | roll: NoLower |
| s39 | 233 | guard | `Counted(v)` | live | **rule** | roll: RaiseWhenAble |
| s40 | 234 | update | `log' = [log EXCEPT ![Home] = Append(@, E("rv", v))]` | live | **rule** | roll: NoStuck |
| s41 | 240 | guard | `"fv" \in Raise` | env | env: not mutated |  |
| s42 | 241 | guard | `roll` | env | env: not mutated |  |
| s43 | 242 | guard | `ldr[g] # 0` | env | env: not mutated |  |
| s44 | 243 | guard | `v > Fv(log[g], Len(log[g]))` | live | **rule** | roll: NoLower |
| s45 | 244 | guard | `Counted(v)` | live | **rule** | roll: RaiseWhenAble |
| s46 | 245 | update | `log' = [log EXCEPT ![g] = Append(@, E("fv", v))]` | live | **rule** | roll: NoStuck |
| s47 | 251 | guard | `up[m]` | env | env: not mutated |  |
| s48 | 252 | guard | `Len(used[g][m]) < Known(g, m)` | live | ill-formed | roll: Error: Attempted to access index 2 of tuple <<[k \|-> "set", v \|-> 2]>> which is out of bounds. While working on the initial state: /\ has = (0 :> <<1, 1, 1>>) /\ nw = 0 /\ log = (0 :> <<[k \|-> "set... |
| s49 | 253 | guard | `v = Fv(log[g], Len(used[g][m]) + 1)` | live | **rule** | roll: NoWrongFold |
| s50 | 254 | guard | `CanRun(code[m], v)` | live | **rule** | after: NoWrongFold |
| s51 | 255 | update | `used' = [used EXCEPT ![g][m] = Append(@, FoldRes(code[m], v))]` | live | **rule** | roll: NoStuck |
| s52 | 261 | guard | `nw < MaxW` | env | env: not mutated |  |
| s53 | 262 | guard | `ldr[g] # 0` | env | env: not mutated |  |
| s54 | 263 | guard | `CanRun(code[ldr[g]], Fv(log[g], Len(log[g])))` | live | equivalent | roll: same graph (5790 states, 18240 steps); after: same graph (2875 states, 8874 steps); lead: same graph (3863 states, 11224 steps); alter: same graph (5028 states, 22359 steps); differs: same graph (14 states, 19 steps); split: same graph (52790 states, 230429 steps) |
| s55 | 264 | guard | `Speaks(code[ldr[g]], RvSeen(g, ldr[g]))` | live | equivalent | roll: same graph (5790 states, 18240 steps); after: same graph (2875 states, 8874 steps); lead: same graph (3863 states, 11224 steps); alter: same graph (5028 states, 22359 steps); differs: same graph (14 states, 19 steps); split: same graph (52790 states, 230429 steps) |
| s56 | 265 | update | `log' = [log EXCEPT ![g] = Append(@, E("w", 0))]` | env | env: not mutated |  |
| s57 | 266 | update | `nw' = nw + 1` | env | env: not mutated |  |
| s58 | 274 | guard | `ldr[g] = 0` | env | env: not mutated |  |
| s59 | 275 | guard | `up[c]` | env | env: not mutated |  |
| s60 | 276 | guard | `Maj(Ballot(g, c))` | env | env: not mutated |  |
| s61 | 277 | guard | `StandOK(g, c)` | live | **rule** | after: Settles |
| s62 | 278 | guard | `Maj({v \in Ballot(g, c) : VoteOK(g, v, c)})` | live | equivalent | roll: same graph (5790 states, 18240 steps); after: same graph (2875 states, 8874 steps); lead: same graph (3863 states, 11224 steps); alter: same graph (5028 states, 22359 steps); differs: same graph (14 states, 19 steps); split: same graph (52790 states, 230429 steps) |
| s63 | 279 | update | `ldr' = [ldr EXCEPT ![g] = c]` | env | env: not mutated |  |
| s64 | 280 | update | `log' = [log EXCEPT ![g] = SubSeq(@, 1, has[g][c])]` | env | env: not mutated |  |
| s65 | 281 | update | `has' = [has EXCEPT ![g] = [v \in M \|-> Min2(@[v], has[g][c])]]` | env | env: not mutated |  |

## The mutants of the rules

| mutant | kind | line | change | class | caught by, or the check |
|---|---|---|---|---|---|
| s07.drop | drop-guard | 169 | drop: s <= St(log[Home], Known(Home, ldr[g])) | caught | alter: TakeAfterHome |
| s07.flip1 | flip | 169 | <= to < in: /\ s <= St(log[Home], Known(Home, ldr[g])) | caught | alter: NoStuck |
| s08.drop | drop-guard | 170 | drop: Tk(g, log[g], Len(log[g])) < s | caught | alter: TakeAfterHome |
| s08.flip1 | flip | 170 | < to <= in: /\ Tk(g, log[g], Len(log[g])) < s | caught | alter: TakeAfterHome |
| s09.drop | drop-update | 171 | drop: log' = [log EXCEPT ![g] = Append(@, E("take", s))] | caught | alter: NoStuck |
| s11.drop | drop-guard | 177 | drop: \A g \in Grp : Tk(g, log[g], cmt[g]) >= 2 | caught | alter: AnswerAfterAll |
| s11.flip1 | flip | 177 | >= to > in: /\ \A g \in Grp : Tk(g, log[g], cmt[g]) >= 2 | caught | alter: NoStuck |
| s12.drop | drop-update | 178 | drop: answered' = TRUE | caught | alter: NoStuck |
| s16.drop | drop-guard | 188 | drop: r <= Rv(log[Home], Known(Home, ldr[g])) | caught | split: TakeAfterHome |
| s16.flip1 | flip | 188 | <= to < in: /\ r <= Rv(log[Home], Known(Home, ldr[g])) | caught | split: NoStuck |
| s17.drop | drop-guard | 189 | drop: Rt(g, log[g], Len(log[g])) < r | caught | alter: TakeAfterHome |
| s17.flip1 | flip | 189 | < to <= in: /\ Rt(g, log[g], Len(log[g])) < r | caught | alter: TakeAfterHome |
| s18.drop | drop-guard | 190 | drop: Speaks(code[ldr[g]], r) | caught | split: TakeAfterHome |
| s19.drop | drop-update | 191 | drop: log' = [log EXCEPT ![g] = Append(@, E("rt", r))] | caught | split: NoStuck |
| s22.drop | drop-guard | 199 | drop: ~Fits(g, ldr[g], ldr[g]) | caught | roll: Settles |
| s23.drop | drop-update | 200 | drop: ldr' = [ldr EXCEPT ![g] = 0] | caught | split: WritableOnOthers |
| s26.drop | drop-guard | 208 | drop: ~Differs | caught | differs: NoWrongFold |
| s31.drop | drop-guard | 220 | drop: c \in Allowed(OpenSet(m)) | caught | alter: RunsAllowed |
| s38.drop | drop-guard | 232 | drop: v > Rv(log[Home], Len(log[Home])) | caught | roll: NoLower |
| s38.flip1 | flip | 232 | > to >= in: /\ v > Rv(log[Home], Len(log[Home])) | caught | roll: NoLower |
| s39.drop | drop-guard | 233 | drop: Counted(v) | caught | roll: RaiseWhenAble |
| s40.drop | drop-update | 234 | drop: log' = [log EXCEPT ![Home] = Append(@, E("rv", v))] | caught | roll: NoStuck |
| s44.drop | drop-guard | 243 | drop: v > Fv(log[g], Len(log[g])) | caught | roll: NoLower |
| s44.flip1 | flip | 243 | > to >= in: /\ v > Fv(log[g], Len(log[g])) | caught | roll: NoLower |
| s45.drop | drop-guard | 244 | drop: Counted(v) | caught | roll: RaiseWhenAble |
| s46.drop | drop-update | 245 | drop: log' = [log EXCEPT ![g] = Append(@, E("fv", v))] | caught | roll: NoStuck |
| s49.drop | drop-guard | 253 | drop: v = Fv(log[g], Len(used[g][m]) + 1) | caught | roll: NoWrongFold |
| s50.drop | drop-guard | 254 | drop: CanRun(code[m], v) | caught | after: NoWrongFold |
| s51.drop | drop-update | 255 | drop: used' = [used EXCEPT ![g][m] = Append(@, FoldRes(code[m], v))] | caught | roll: NoStuck |
| s61.drop | drop-guard | 277 | drop: StandOK(g, c) | caught | after: Settles |
