# Mutants of Recover

Made by `models/tools/mutants.py` (decision V5-62; REQUIREMENTS DEV-03, counted by DEV-10 (c) and (d)). `mutants.json` beside this file holds every run, with its TLC line.

- Model: `Recover.tla`
- Bounds, in the order run: `window` (64409 states), `crash` (104097 states), `down` (491 states)
- A run that passes 10 times the model's states on its bound, with nothing broken, is unbounded. Limit: 600 s a run. TLC workers: 1. TLC 2026.12.16.022133.

**ok: caught 27 of 27 (100.0 %), bar 85 %; flips and swaps 5 of 5 (100.0 %).** Rules 22, made 29, equivalent 2, frame-dead 0. A rule's own drop is caught by construction, so the bar is read on the whole, and the flips and swaps are also given apart.

| kind | made | frame-dead | equivalent | scored | caught | ill-formed | unbounded | timeout | tlc-failed | survived | caught of scored |
|---|---|---|---|---|---|---|---|---|---|---|---|
| drops (guards and updates) | 22 | 0 | 0 | 22 | 22 | 0 | 0 | 0 | 0 | 0 | 100.0 % |
| flips and swaps | 7 | 0 | 2 | 5 | 5 | 0 | 0 | 0 | 0 | 0 | 100.0 % |
| **all** | 29 | 0 | 2 | 27 | 27 | 0 | 0 | 0 | 0 | 0 | 100.0 % |

Not the score: with ill-formed and unbounded counted as caught, 27 of 27.

## The sites and the ablation

Each guard and update dropped alone. A site is a rule only if a property then fails.

| site | line | kind | text | tag | drop | caught by, or the check |
|---|---|---|---|---|---|---|
| s01 | 149 | guard | `~rec` | env | env: not mutated |  |
| s02 | 150 | guard | `up[Op]` | env | env: not mutated |  |
| s03 | 151 | guard | `Op \in keep` | env | env: not mutated |  |
| s04 | 152 | guard | `keep \subseteq {v \in HM : Inc(v) = 1 /\ Answers(Op, v)}` | env | env: not mutated |  |
| s05 | 153 | guard | `k \in {Hs(v) : v \in keep}` | env | env: not mutated |  |
| s06 | 154 | guard | `\A v \in HM \ keep : ~Answers(Op, v)` | live | **rule** | window: NoDropAnswering |
| s07 | 155 | guard | `\A v \in keep : Hs(v) <= k` | live | **rule** | window: KeepsHeld |
| s08 | 156 | update | `lst' = k` | live | **rule** | window: NoLostUnlisted |
| s09 | 157 | update | `cfg2' = keep` | live | **rule** | window: NoDropAnswering |
| s10 | 158 | update | `llog' = [llog EXCEPT ![2] = SubSeq(llog[1], 1, k) \o <<R>>]` | live | **rule** | window: RaftKept |
| s11 | 159 | update | `cp' = [v \in Srv \|-> IF v \in keep THEN [inc \|-> 2, lin \|-> 2, has \|-> k + 1] ELSE cp[v]]` | live | **rule** | window: Rest |
| s12 | 160 | update | `cmt' = [cmt EXCEPT ![2] = k + 1]` | env | env: not mutated |  |
| s13 | 161 | update | `ldr' = [ldr EXCEPT ![1] = IF @ \in keep THEN 0 ELSE @]` | env | env: not mutated |  |
| s14 | 162 | update | `rec' = TRUE` | env | env: not mutated |  |
| s15 | 163 | update | `pre' = llog[1]` | env | env: not mutated |  |
| s16 | 164 | update | `pcmt' = cmt[1]` | env | env: not mutated |  |
| s17 | 165 | update | `khas' = Max({Hs(v) : v \in keep})` | env | env: not mutated |  |
| s18 | 171 | guard | `ldr[i] # 0` | env | env: not mutated |  |
| s19 | 172 | guard | `f \in (Cfg(i) \cup Lrn(i)) \ {ldr[i]}` | env | env: not mutated |  |
| s20 | 173 | guard | `Linked(ldr[i], f)` | env | env: not mutated |  |
| s21 | 174 | guard | `Lin(f) # i \/ Hs(f) < Len(llog[i])` | env | env: not mutated |  |
| s22 | 175 | guard | `Inc(f) = i` | live | **rule** | window: NoMix |
| s23 | 176 | update | `cp' = [cp EXCEPT ![f] = [inc \|-> Inc(f), lin \|-> i, has \|-> Len(llog[i])]]` | env | env: not mutated |  |
| s24 | 177 | update | `crossed' = (crossed \/ Inc(f) # i)` | env | env: not mutated |  |
| s25 | 183 | guard | `ldr[i] = 0` | env | env: not mutated |  |
| s26 | 184 | guard | `c \in Cfg(i)` | env | env: not mutated |  |
| s27 | 185 | guard | `up[c]` | env | env: not mutated |  |
| s28 | 186 | guard | `Inc(c) = i /\ Lin(c) = i` | env | env: not mutated |  |
| s29 | 187 | guard | `Maj(i, Ballot(i, c))` | env | env: not mutated |  |
| s30 | 188 | guard | `Maj(i, Same(i, Ballot(i, c)))` | live | **rule** | window: NoCross |
| s31 | 189 | update | `ldr' = [ldr EXCEPT ![i] = c]` | env | env: not mutated |  |
| s32 | 190 | update | `llog' = [llog EXCEPT ![i] = SubSeq(@, 1, Hs(c))]` | env | env: not mutated |  |
| s33 | 191 | update | `cp' = [v \in Srv \|-> IF Lin(v) = i THEN [cp[v] EXCEPT !.has = Min(@, Hs(c))] ELSE cp[v]]` | env | env: not mutated |  |
| s34 | 192 | update | `crossed' = (crossed \/ ~Maj(i, Same(i, Ballot(i, c))))` | env | env: not mutated |  |
| s35 | 200 | guard | `ldr[i] # 0` | env | env: not mutated |  |
| s36 | 201 | guard | `f \in (Cfg(i) \cup Lrn(i)) \ {ldr[i]}` | env | env: not mutated |  |
| s37 | 202 | guard | `Linked(ldr[i], f)` | env | env: not mutated |  |
| s38 | 203 | guard | `Inc(f) < i` | live | **rule** | window: NoGoBack |
| s39 | 204 | update | `cp' = [cp EXCEPT ![f] = New(i)]` | live | equivalent | window: same graph (64409 states, 205723 steps); crash: same graph (104097 states, 343873 steps); down: same graph (491 states, 1263 steps) |
| s40 | 205 | update | `ldr' = Unlead(f)` | env | env: not mutated |  |
| s41 | 206 | update | `ways' = IF Track /\ Inc(f) = 1 THEN ways \cup {"frame"} ELSE ways` | env | env: not mutated |  |
| s42 | 212 | guard | `"answer" \in Fix` | env | env: not mutated |  |
| s43 | 213 | guard | `Inc(a) > 0` | env | env: not mutated |  |
| s44 | 214 | guard | `a \in Cfg(Inc(a))` | env | env: not mutated |  |
| s45 | 215 | guard | `b \in Cfg(Inc(a)) \ {a}` | env | env: not mutated |  |
| s46 | 216 | guard | `Linked(a, b)` | env | env: not mutated |  |
| s47 | 217 | guard | `Sends(a)` | env | env: not mutated |  |
| s48 | 218 | guard | `Inc(b) > Inc(a)` | live | equivalent | window: same graph (64409 states, 205723 steps); crash: same graph (104097 states, 343873 steps); down: same graph (491 states, 1263 steps) |
| s49 | 219 | update | `cp' = [cp EXCEPT ![a] = New(Inc(b))]` | live | equivalent | window: same graph (64409 states, 205723 steps); crash: same graph (104097 states, 343873 steps); down: same graph (491 states, 1263 steps) |
| s50 | 220 | update | `ldr' = Unlead(a)` | env | env: not mutated |  |
| s51 | 221 | update | `ways' = IF Track THEN ways \cup {"reply"} ELSE ways` | env | env: not mutated |  |
| s52 | 230 | guard | `Seeks` | env | env: not mutated |  |
| s53 | 231 | guard | `m \in CliSrv` | env | env: not mutated |  |
| s54 | 232 | guard | `cchk[m] = 0 \/ ("tell" \in Fix /\ cchk[m] < cinc)` | live | survived | window: 64409 states, mutant 68065 |
| s55 | 233 | guard | `up[m]` | env | env: not mutated |  |
| s56 | 234 | guard | `cinc = 0 \/ cinc = Hinc(m)` | live | **rule** | window: ClientHolds |
| s57 | 235 | update | `cchk' = [cchk EXCEPT ![m] = Hinc(m)]` | live | **rule** | window: Rest |
| s58 | 236 | update | `cinc' = Hinc(m)` | live | **rule** | window: ClientHolds |
| s59 | 237 | update | `sent' = {s \in sent : s[2] # m}` | live | **rule** | window: ClientNoOld |
| s60 | 244 | guard | `Seeks` | env | env: not mutated |  |
| s61 | 245 | guard | `m \in CliSrv` | env | env: not mutated |  |
| s62 | 246 | guard | `cchk[m] = 0 \/ ("tell" \in Fix /\ cchk[m] < cinc)` | live | equivalent | window: same graph (64409 states, 205723 steps); crash: same graph (104097 states, 343873 steps); down: same graph (491 states, 1263 steps) |
| s63 | 247 | guard | `up[m]` | env | env: not mutated |  |
| s64 | 248 | guard | `Inc(m) > 0` | env | env: not mutated |  |
| s65 | 249 | guard | `cinc > Inc(m)` | live | **rule** | window: NoGoBack |
| s66 | 250 | update | `cp' = [cp EXCEPT ![m] = New(cinc)]` | live | survived | window: 64409 states, mutant 64885 |
| s67 | 251 | update | `ldr' = Unlead(m)` | env | env: not mutated |  |
| s68 | 252 | update | `ways' = IF Track THEN ways \cup {"client"} ELSE ways` | env | env: not mutated |  |
| s69 | 260 | guard | `"tell" \in Fix` | env | env: not mutated |  |
| s70 | 261 | guard | `Seeks` | env | env: not mutated |  |
| s71 | 262 | guard | `m \in CliSrv` | env | env: not mutated |  |
| s72 | 263 | guard | `cchk[m] = 0 \/ ("tell" \in Fix /\ cchk[m] < cinc)` | live | survived | window: 64409 states, mutant 66275 |
| s73 | 264 | guard | `up[m]` | env | env: not mutated |  |
| s74 | 265 | guard | `cinc > 0` | env | env: not mutated |  |
| s75 | 266 | guard | `cinc < Hinc(m)` | live | **rule** | window: ClientHolds |
| s76 | 267 | update | `cinc' = Hinc(m)` | live | **rule** | window: Rest |
| s77 | 273 | guard | `Linked(a, b)` | env | env: not mutated |  |
| s78 | 274 | guard | `Asks(a, b)` | env | env: not mutated |  |
| s79 | 275 | guard | `Hinc(a) = Hinc(b)` | live | **rule** | crash: Rest |
| s80 | 276 | update | `lc' = [lc EXCEPT ![{a, b}] = IF @ = 0 THEN Hinc(a) ELSE @]` | live | survived | window: 64409 states, mutant 17938 |
| s81 | 283 | guard | `Linked(a, b)` | env | env: not mutated |  |
| s82 | 284 | guard | `Asks(a, b)` | env | env: not mutated |  |
| s83 | 285 | guard | `Inc(b) > 0` | env | env: not mutated |  |
| s84 | 286 | guard | `Hinc(a) > Inc(b)` | live | **rule** | window: NoGoBack |
| s85 | 287 | update | `cp' = [cp EXCEPT ![b] = New(Hinc(a))]` | live | **rule** | window: Rest |
| s86 | 288 | update | `ldr' = Unlead(b)` | env | env: not mutated |  |
| s87 | 289 | update | `ways' = IF Track THEN ways \cup {IF a = D THEN "member" ELSE "home"} ELSE ways` | env | env: not mutated |  |
| s88 | 296 | guard | `Inc(D) = 0` | env | env: not mutated |  |
| s89 | 297 | guard | `Linked(D, m)` | env | env: not mutated |  |
| s90 | 298 | guard | `Inc(m) > 0` | env | env: not mutated |  |
| s91 | 299 | guard | `Inc(m) >= rinc` | live | **rule** | window: NoGoBack |
| s92 | 300 | update | `rinc' = Inc(m)` | live | **rule** | window: Rest |
| s93 | 301 | update | `ways' = IF Track /\ Inc(m) > rinc THEN ways \cup {"log"} ELSE ways` | env | env: not mutated |  |
| s94 | 310 | guard | `<<w, m, i>> \in sent` | env | env: not mutated |  |
| s95 | 311 | guard | `cchk[m] > 0` | env | env: not mutated |  |
| s96 | 312 | guard | `InLog(w, Committed(i))` | env | env: not mutated |  |
| s97 | 313 | guard | `cchk[m] >= cinc` | live | **rule** | window: ClientNoOld |
| s98 | 314 | update | `acked' = [acked EXCEPT ![w] = IF @ = 0 THEN i ELSE @]` | env | env: not mutated |  |
| s99 | 315 | update | `sent' = sent \ {<<w, m, i>>}` | env | env: not mutated |  |

## The mutants of the rules

| mutant | kind | line | change | class | caught by, or the check |
|---|---|---|---|---|---|
| s06.drop | drop-guard | 154 | drop: \A v \in HM \ keep : ~Answers(Op, v) | caught | window: NoDropAnswering |
| s07.drop | drop-guard | 155 | drop: \A v \in keep : Hs(v) <= k | caught | window: KeepsHeld |
| s07.flip1 | flip | 155 | <= to < in: /\ \A v \in keep : Hs(v) <= k | caught | window: Rest |
| s08.drop | drop-update | 156 | drop: lst' = k | caught | window: NoLostUnlisted |
| s09.drop | drop-update | 157 | drop: cfg2' = keep | caught | window: NoDropAnswering |
| s10.drop | drop-update | 158 | drop: llog' = [llog EXCEPT ![2] = SubSeq(llog[1], 1, k) \o <<R>>] | caught | window: RaftKept |
| s11.drop | drop-update | 159 | drop: cp' = [v \in Srv \|-> IF v \in keep THEN [inc \|-> 2, lin \|-> 2, has \|-> k + 1] ELSE cp[v]] | caught | window: Rest |
| s22.drop | drop-guard | 175 | drop: Inc(f) = i | caught | window: NoMix |
| s30.drop | drop-guard | 188 | drop: Maj(i, Same(i, Ballot(i, c))) | caught | window: NoCross |
| s38.drop | drop-guard | 203 | drop: Inc(f) < i | caught | window: NoGoBack |
| s38.flip1 | flip | 203 | < to <= in: /\ Inc(f) < i | caught | crash: RaftKept |
| s56.drop | drop-guard | 234 | drop: cinc = 0 \/ cinc = Hinc(m) | caught | window: ClientHolds |
| s57.drop | drop-update | 235 | drop: cchk' = [cchk EXCEPT ![m] = Hinc(m)] | caught | window: Rest |
| s58.drop | drop-update | 236 | drop: cinc' = Hinc(m) | caught | window: ClientHolds |
| s59.drop | drop-update | 237 | drop: sent' = {s \in sent : s[2] # m} | caught | window: ClientNoOld |
| s65.drop | drop-guard | 249 | drop: cinc > Inc(m) | caught | window: NoGoBack |
| s65.flip1 | flip | 249 | > to >= in: /\ cinc > Inc(m) | caught | window: RaftKept |
| s75.drop | drop-guard | 266 | drop: cinc < Hinc(m) | caught | window: ClientHolds |
| s75.flip1 | flip | 266 | < to <= in: /\ cinc < Hinc(m) | equivalent | window: same graph (64409 states, 205723 steps); crash: same graph (104097 states, 343873 steps); down: same graph (491 states, 1263 steps) |
| s76.drop | drop-update | 267 | drop: cinc' = Hinc(m) | caught | window: Rest |
| s79.drop | drop-guard | 275 | drop: Hinc(a) = Hinc(b) | caught | crash: Rest |
| s84.drop | drop-guard | 286 | drop: Hinc(a) > Inc(b) | caught | window: NoGoBack |
| s84.flip1 | flip | 286 | > to >= in: /\ Hinc(a) > Inc(b) | caught | window: RaftKept |
| s85.drop | drop-update | 287 | drop: cp' = [cp EXCEPT ![b] = New(Hinc(a))] | caught | window: Rest |
| s91.drop | drop-guard | 299 | drop: Inc(m) >= rinc | caught | window: NoGoBack |
| s91.flip1 | flip | 299 | >= to > in: /\ Inc(m) >= rinc | equivalent | window: same graph (64409 states, 205723 steps); crash: same graph (104097 states, 343873 steps); down: same graph (491 states, 1263 steps) |
| s92.drop | drop-update | 300 | drop: rinc' = Inc(m) | caught | window: Rest |
| s97.drop | drop-guard | 313 | drop: cchk[m] >= cinc | caught | window: ClientNoOld |
| s97.flip1 | flip | 313 | >= to > in: /\ cchk[m] >= cinc | caught | window: Rest |
