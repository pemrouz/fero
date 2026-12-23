# Mutants of RecoverTerms

Made by `models/tools/mutants.py` (decision V5-62; REQUIREMENTS DEV-03, counted by DEV-10 (c) and (d)). `mutants.json` beside this file holds every run, with its TLC line.

- Model: `RecoverTerms.tla`
- Bounds, in the order run: `four` (8426 states), `four-cut` (295467 states), `five-small` (23699 states)
- A run that passes 10 times the model's states on its bound, with nothing broken, is unbounded. Limit: 1500 s a run. TLC workers: 1. TLC 2026.12.16.022133.

**ok: caught 14 of 14 (100.0 %), bar 85 %; flips and swaps 2 of 2 (100.0 %).** Rules 12, made 14, equivalent 0, frame-dead 0. A rule's own drop is caught by construction, so the bar is read on the whole, and the flips and swaps are also given apart.

| kind | made | frame-dead | equivalent | scored | caught | ill-formed | unbounded | timeout | tlc-failed | survived | caught of scored |
|---|---|---|---|---|---|---|---|---|---|---|---|
| drops (guards and updates) | 12 | 0 | 0 | 12 | 12 | 0 | 0 | 0 | 0 | 0 | 100.0 % |
| flips and swaps | 2 | 0 | 0 | 2 | 2 | 0 | 0 | 0 | 0 | 0 | 100.0 % |
| **all** | 14 | 0 | 0 | 14 | 14 | 0 | 0 | 0 | 0 | 0 | 100.0 % |

Not the score: with ill-formed and unbounded counted as caught, 14 of 14.

## The sites and the ablation

Each guard and update dropped alone. A site is a rule only if a property then fails.

| site | line | kind | text | tag | drop | caught by, or the check |
|---|---|---|---|---|---|---|
| s01 | 123 | guard | `c \in Live` | env | env: not mutated |  |
| s02 | 124 | guard | `c \in CfgOf(inc[c])` | env | env: not mutated |  |
| s03 | 125 | guard | `~\E l \in Live : lead[l] /\ inc[l] = inc[c]` | env | env: not mutated |  |
| s04 | 126 | guard | `Maj(CfgOf(inc[c]), Ballot(c))` | env | env: not mutated |  |
| s05 | 127 | guard | `Maj(CfgOf(inc[c]), {q \in Ballot(c) : inc[q] = inc[c]})` | live | equivalent | four: same graph (8426 states, 20975 steps); four-cut: same graph (295467 states, 952295 steps); five-small: same graph (23699 states, 59366 steps) |
| s06 | 128 | update | `term' = [v \in V \|-> IF v \in Hear(c) THEN NT(c) ELSE term[v]]` | env | env: not mutated |  |
| s07 | 129 | update | `lead' = [v \in V \|-> IF v \in Hear(c) THEN v = c ELSE lead[v]]` | env | env: not mutated |  |
| s08 | 130 | update | `log' = [log EXCEPT ![c] = Append(@, E(NT(c), Empty))]` | env | env: not mutated |  |
| s09 | 140 | guard | `lead[l]` | env | env: not mutated |  |
| s10 | 141 | guard | `l \in Live` | env | env: not mutated |  |
| s11 | 142 | guard | `f \in (Live \cap CfgOf(inc[l])) \ {l}` | env | env: not mutated |  |
| s12 | 143 | guard | `term[f] <= term[l]` | env | env: not mutated |  |
| s13 | 144 | guard | `<<log[f], cmt[f], term[f]>> # <<NewLog(l, f, n), NewCmt(l, f, n), term[l]>>` | env | env: not mutated |  |
| s14 | 145 | guard | `inc[f] = inc[l]` | live | **rule** | four-cut: Applied |
| s15 | 146 | update | `log' = [log EXCEPT ![f] = NewLog(l, f, n)]` | env | env: not mutated |  |
| s16 | 147 | update | `cmt' = [cmt EXCEPT ![f] = NewCmt(l, f, n)]` | env | env: not mutated |  |
| s17 | 148 | update | `term' = [term EXCEPT ![f] = term[l]]` | env | env: not mutated |  |
| s18 | 149 | update | `lead' = [lead EXCEPT ![f] = FALSE]` | env | env: not mutated |  |
| s19 | 162 | guard | `~rec` | env | env: not mutated |  |
| s20 | 163 | guard | `~Maj(V, V \ dead)` | env | env: not mutated |  |
| s21 | 164 | guard | `keep # {}` | env | env: not mutated |  |
| s22 | 165 | guard | `keep \subseteq Live` | env | env: not mutated |  |
| s23 | 166 | guard | `c \in keep` | live | **rule** | four: OneHistory |
| s24 | 167 | guard | `\A v \in V \ keep : v \notin Live` | live | **rule** | four: NoDropAnswering |
| s25 | 168 | guard | `Order = "long" => \A u \in keep : Len(log[u]) <= Len(log[c])` | live | equivalent | four: same graph (8426 states, 20975 steps); four-cut: same graph (295467 states, 952295 steps); five-small: same graph (23699 states, 59366 steps) |
| s26 | 169 | guard | `Order = "known" => Knows(c, keep)` | live | **rule** | five-small: KnownKept |
| s27 | 170 | guard | `Order # "long" => \A u \in Elig(keep) : LastTerm(log[u]) <= LastTerm(log[c])` | live | **rule** | four: RaftKept |
| s28 | 171 | guard | `Order # "long" => \A u \in Elig(keep) : LastTerm(log[u]) = LastTerm(log[c]) => Len(log[...` | live | **rule** | four: NoAckLost |
| s29 | 172 | update | `named' = {x \in Vals : (\E u \in keep : InLog(x, log[u])) /\ ~InLog(x, log[c])}` | live | **rule** | four: ListHeld |
| s30 | 173 | update | `past' = Max({cmt[u] : u \in keep})` | live | **rule** | four-cut: ListCovers |
| s31 | 174 | update | `cfg2' = keep` | live | **rule** | four: NoStuck |
| s32 | 175 | update | `log' = [v \in V \|-> IF v \in keep THEN log[c] \o <<E(T0(keep), RR)>> ELSE IF v \in dead...` | live | **rule** | four: Applied |
| s33 | 176 | update | `inc' = [v \in V \|-> IF v \in keep THEN 2 ELSE inc[v]]` | live | **rule** | four: Applied |
| s34 | 177 | update | `cmt' = [v \in V \|-> IF v \in keep THEN Len(log[c]) + 1 ELSE IF v \in dead THEN 0 ELSE c...` | live | **rule** | four: Applied |
| s35 | 178 | update | `term' = [v \in V \|-> IF v \in keep THEN T0(keep) ELSE IF v \in dead THEN 0 ELSE term[v]]` | env | env: not mutated |  |
| s36 | 179 | update | `lead' = [v \in V \|-> IF v \in keep THEN FALSE ELSE lead[v]]` | env | env: not mutated |  |
| s37 | 180 | update | `rec' = TRUE` | env | env: not mutated |  |
| s38 | 181 | update | `clog' = [i \in 1..2 \|-> IF i = 2 THEN log[c] \o <<E(T0(keep), RR)>> ELSE IF V \ keep \s...` | env | env: not mutated |  |

## The mutants of the rules

| mutant | kind | line | change | class | caught by, or the check |
|---|---|---|---|---|---|
| s14.drop | drop-guard | 145 | drop: inc[f] = inc[l] | caught | four-cut: Applied |
| s23.drop | drop-guard | 166 | drop: c \in keep | caught | four: OneHistory |
| s24.drop | drop-guard | 167 | drop: \A v \in V \ keep : v \notin Live | caught | four: NoDropAnswering |
| s26.drop | drop-guard | 169 | drop: Order = "known" => Knows(c, keep) | caught | five-small: KnownKept |
| s27.drop | drop-guard | 170 | drop: Order # "long" => \A u \in Elig(keep) : LastTerm(log[u]) <= LastTerm(log[c]) | caught | four: RaftKept |
| s27.flip1 | flip | 170 | <= to < in: /\ Order # "long" => \A u \in Elig(keep) : LastTerm(log[u]) <= Last... | caught | four: NoStuck |
| s28.drop | drop-guard | 171 | drop: Order # "long" => \A u \in Elig(keep) : LastTerm(log[u]) = LastTerm(log[c]) => Len(log[... | caught | four: NoAckLost |
| s28.flip1 | flip | 171 | <= to < in: /\ Order # "long" => \A u \in Elig(keep) : LastTerm(log[u]) = LastT... | caught | four: NoStuck |
| s29.drop | drop-update | 172 | drop: named' = {x \in Vals : (\E u \in keep : InLog(x, log[u])) /\ ~InLog(x, log[c])} | caught | four: ListHeld |
| s30.drop | drop-update | 173 | drop: past' = Max({cmt[u] : u \in keep}) | caught | four-cut: ListCovers |
| s31.drop | drop-update | 174 | drop: cfg2' = keep | caught | four: NoStuck |
| s32.drop | drop-update | 175 | drop: log' = [v \in V \|-> IF v \in keep THEN log[c] \o <<E(T0(keep), RR)>> ELSE IF v \in dead... | caught | four: Applied |
| s33.drop | drop-update | 176 | drop: inc' = [v \in V \|-> IF v \in keep THEN 2 ELSE inc[v]] | caught | four: Applied |
| s34.drop | drop-update | 177 | drop: cmt' = [v \in V \|-> IF v \in keep THEN Len(log[c]) + 1 ELSE IF v \in dead THEN 0 ELSE c... | caught | four: Applied |
