# Mutants of Quiet

Made by `models/tools/mutants.py` (decision V5-62; REQUIREMENTS DEV-03, counted by DEV-10 (c) and (d)). `mutants.json` beside this file holds every run, with its TLC line.

- Model: `Quiet.tla`
- Bounds, in the order run: `w` (7327 states), `cut` (17283 states), `crash` (27144 states), `iso` (172616 states)
- A run that passes 10 times the model's states on its bound, with nothing broken, is unbounded. Limit: 900 s a run. TLC workers: 1. TLC 2026.12.16.022133.

**ok: caught 79 of 80 (98.8 %), bar 85 %; flips and swaps 7 of 8 (87.5 %).** Rules 72, made 84, equivalent 4, frame-dead 0. A rule's own drop is caught by construction, so the bar is read on the whole, and the flips and swaps are also given apart.

| kind | made | frame-dead | equivalent | scored | caught | ill-formed | unbounded | timeout | tlc-failed | survived | caught of scored |
|---|---|---|---|---|---|---|---|---|---|---|---|
| drops (guards and updates) | 72 | 0 | 0 | 72 | 72 | 0 | 0 | 0 | 0 | 0 | 100.0 % |
| flips and swaps | 12 | 0 | 4 | 8 | 7 | 0 | 0 | 0 | 0 | 1 | 87.5 % |
| **all** | 84 | 0 | 4 | 80 | 79 | 0 | 0 | 0 | 0 | 1 | 98.8 % |

Not the score: with ill-formed and unbounded counted as caught, 79 of 80.

## The sites and the ablation

Each guard and update dropped alone. A site is a rule only if a property then fails.

| site | line | kind | text | tag | drop | caught by, or the check |
|---|---|---|---|---|---|---|
| s001 | 91 | guard | `PingAge(l, v) < E` | live | **rule** | iso: NoDeafLeader |
| s002 | 95 | guard | `lead[v] # 0` | live | **rule** | crash: Elects |
| s003 | 96 | guard | `elapsed[v] < E` | live | survived | w: same graph (7327 states, 16972 steps); cut: 17283 states, mutant 16320 |
| s004 | 100 | guard | `Last(log[c]) >= Last(log[v])` | live | survived | w: same graph (7327 states, 16972 steps); cut: same graph (17283 states, 40834 steps); crash: same graph (27144 states, 75754 steps); iso: 172616 states, mutant 172282 |
| s005 | 101 | guard | `Last(log[c]) = Last(log[v]) => Len(log[c]) >= Len(log[v])` | live | equivalent | w: same graph (7327 states, 16972 steps); cut: same graph (17283 states, 40834 steps); crash: same graph (27144 states, 75754 steps); iso: same graph (172616 states, 504260 steps) |
| s006 | 105 | guard | `~InLease(v)` | live | survived | w: same graph (7327 states, 16972 steps); cut: 17283 states, mutant 14522 |
| s007 | 106 | guard | `term[v] < term[c] + 1` | live | equivalent | w: same graph (7327 states, 16972 steps); cut: same graph (17283 states, 40834 steps); crash: same graph (27144 states, 75754 steps); iso: same graph (172616 states, 504260 steps) |
| s008 | 107 | guard | `LogOk(c, v)` | live | survived | w: same graph (7327 states, 16972 steps); cut: same graph (17283 states, 40834 steps); crash: same graph (27144 states, 75754 steps); iso: 172616 states, mutant 172282 |
| s009 | 112 | guard | `Cardinality(Grants(c) \cup {c}) * 2 > N` | live | **rule** | cut: Agree |
| s010 | 116 | guard | `up[m]` | live | survived | w: same graph (7327 states, 16972 steps); cut: same graph (17283 states, 40834 steps); crash: 27144 states, mutant 49712 |
| s011 | 117 | guard | `~quiet[m]` | live | **rule** | w: NoStuck |
| s012 | 121 | guard | `Ticked(l)` | live | equivalent | w: same graph (7327 states, 16972 steps); cut: same graph (17283 states, 40834 steps); crash: same graph (27144 states, 75754 steps); iso: same graph (172616 states, 504260 steps) |
| s013 | 122 | guard | `role[l] = "L"` | live | survived | w: same graph (7327 states, 16972 steps); cut: 17283 states, mutant 17211 |
| s014 | 123 | guard | `elapsed[l] + 1 = E` | live | survived | w: 7327 states, mutant 7209 |
| s015 | 126 | guard | `Cardinality(active[l] \cup {l}) * 2 > N` | live | **rule** | iso: NoDeafLeader |
| s016 | 130 | guard | `log[l][i] = term[l]` | live | equivalent | w: same graph (7327 states, 16972 steps); cut: same graph (17283 states, 40834 steps); crash: same graph (27144 states, 75754 steps); iso: same graph (172616 states, 504260 steps) |
| s017 | 131 | guard | `Cardinality({m \in M : mt[m] >= i}) * 2 > N` | live | equivalent | w: same graph (7327 states, 16972 steps); cut: same graph (17283 states, 40834 steps); crash: same graph (27144 states, 75754 steps); iso: same graph (172616 states, 504260 steps) |
| s018 | 158 | guard | `up[c]` | live | equivalent | w: same graph (7327 states, 16972 steps); cut: same graph (17283 states, 40834 steps); crash: same graph (27144 states, 75754 steps); iso: same graph (172616 states, 504260 steps) |
| s019 | 159 | guard | `~quiet[c]` | live | equivalent | w: same graph (7327 states, 16972 steps); cut: same graph (17283 states, 40834 steps); crash: same graph (27144 states, 75754 steps); iso: same graph (172616 states, 504260 steps) |
| s020 | 160 | guard | `role[c] # "L"` | live | equivalent | w: same graph (7327 states, 16972 steps); cut: same graph (17283 states, 40834 steps); crash: same graph (27144 states, 75754 steps); iso: same graph (172616 states, 504260 steps) |
| s021 | 161 | guard | `elapsed[c] >= E` | live | unbounded | crash: 1557735 states generated, 271440 distinct states found, 0 states left on queue. |
| s022 | 162 | guard | `term[c] < MaxTerm` | env | env: not mutated |  |
| s023 | 163 | guard | `Wins(c)` | live | **rule** | cut: Agree |
| s024 | 164 | update | `Upd(term[m], term[c] + 1)` | live | **rule** | cut: OneLeader |
| s025 | 165 | update | `Upd(vote[m], c)` | live | survived | w: same graph (7327 states, 16972 steps); cut: 17283 states each; only in the model 14334 states, 35432 steps; only in the mutant 14334 states, 35432 steps |
| s026 | 166 | update | `Upd(role[m], "F")` | live | survived | w: same graph (7327 states, 16972 steps); cut: 17283 states, mutant 17383 |
| s027 | 167 | update | `lead' = [m \in M \|-> IF m = c THEN c ELSE IF m \in Grants(c) THEN 0 ELSE lead[m]]` | live | survived | w: same graph (7327 states, 16972 steps); cut: 17283 states, mutant 17689 |
| s028 | 168 | update | `log' = [log EXCEPT ![c] = Append(@, term[c] + 1)]` | live | **rule** | iso: NoStuck |
| s029 | 169 | update | `match' = [match EXCEPT ![c] = [v \in M \|-> IF v = c THEN Len(log[c]) + 1 ELSE 0]]` | live | survived | w: same graph (7327 states, 16972 steps); cut: 17283 states, mutant 15677 |
| s030 | 171 | update | `Upd({}, OnWake(m))` | live | survived | w: same graph (7327 states, 16972 steps); cut: 17283 states, mutant 17483 |
| s031 | 173 | update | `Upd(elapsed[m], 0)` | live | **rule** | cut: TypeOK |
| s032 | 174 | update | `idle' = [idle EXCEPT ![c] = 0]` | live | equivalent | w: same graph (7327 states, 16972 steps); cut: same graph (17283 states, 40834 steps); crash: same graph (27144 states, 75754 steps); iso: same graph (172616 states, 504260 steps) |
| s033 | 175 | update | `Upd(quiet[m], FALSE)` | live | survived | w: same graph (7327 states, 16972 steps); cut: 17283 states, mutant 10203 |
| s034 | 179 | guard | `up[c]` | live | equivalent | w: same graph (7327 states, 16972 steps); cut: same graph (17283 states, 40834 steps); crash: same graph (27144 states, 75754 steps); iso: same graph (172616 states, 504260 steps) |
| s035 | 180 | guard | `~quiet[c]` | live | equivalent | w: same graph (7327 states, 16972 steps); cut: same graph (17283 states, 40834 steps); crash: same graph (27144 states, 75754 steps); iso: same graph (172616 states, 504260 steps) |
| s036 | 181 | guard | `role[c] # "L"` | live | equivalent | w: same graph (7327 states, 16972 steps); cut: same graph (17283 states, 40834 steps); crash: same graph (27144 states, 75754 steps); iso: same graph (172616 states, 504260 steps) |
| s037 | 182 | guard | `elapsed[c] >= E` | live | **rule** | w: NoFalseElection |
| s038 | 183 | guard | `~Wins(c)` | live | **rule** | crash: Elects |
| s039 | 184 | update | `role' = [role EXCEPT ![c] = "P"]` | live | survived | w: same graph (7327 states, 16972 steps); cut: 17283 states each; only in the model 1238 states, 2766 steps; only in the mutant 1238 states, 2766 steps |
| s040 | 185 | update | `lead' = [lead EXCEPT ![c] = 0]` | live | **rule** | cut: NoStuck |
| s041 | 186 | update | `elapsed' = [elapsed EXCEPT ![c] = 0]` | live | **rule** | cut: TimeGoes |
| s042 | 187 | update | `Upd(quiet[m], FALSE)` | live | **rule** | cut: NoStuck |
| s043 | 188 | update | `Upd(idle[m], 0)` | live | **rule** | cut: NoStuck |
| s044 | 189 | update | `Upd({}, OnWake(m))` | live | survived | w: same graph (7327 states, 16972 steps); cut: 17283 states, mutant 17295 |
| s045 | 195 | guard | `<<l, f>> \in hb` | live | **rule** | crash: NoStuck |
| s046 | 196 | guard | `up[l] /\ up[f] /\ Link(l, f)` | env | env: not mutated |  |
| s047 | 197 | guard | `term[f] <= term[l]` | live | **rule** | iso: NoStuck |
| s048 | 198 | update | `hb' = {h \in hb : h # <<l, f>> /\ h[1] # f}` | live | **rule** | w: TimeGoes |
| s049 | 199 | update | `term' = [term EXCEPT ![f] = term[l]]` | live | equivalent | w: same graph (7327 states, 16972 steps); cut: same graph (17283 states, 40834 steps); crash: same graph (27144 states, 75754 steps); iso: same graph (172616 states, 504260 steps) |
| s050 | 200 | update | `vote' = [vote EXCEPT ![f] = IF term[f] < term[l] THEN 0 ELSE @]` | live | equivalent | w: same graph (7327 states, 16972 steps); cut: same graph (17283 states, 40834 steps); crash: same graph (27144 states, 75754 steps); iso: same graph (172616 states, 504260 steps) |
| s051 | 201 | update | `role' = [role EXCEPT ![f] = "F"]` | live | **rule** | cut: NoFalseElection |
| s052 | 202 | update | `lead' = [lead EXCEPT ![f] = l]` | live | **rule** | cut: NoStuck |
| s053 | 203 | update | `elapsed' = [elapsed EXCEPT ![f] = 0]` | live | **rule** | w: NoFalseElection |
| s054 | 204 | update | `commit' = [commit EXCEPT ![f] = Max2(@, Min(commit[l], match[l][f]))]` | live | survived | w: 7327 states, mutant 7263 |
| s055 | 205 | update | `Upd({}, {f})` | live | survived | w: 7327 states, mutant 7361 |
| s056 | 206 | update | `match' = [match EXCEPT ![f] = Zeros]` | env | env: not mutated |  |
| s057 | 207 | update | `idle' = [idle EXCEPT ![f] = 0]` | env | env: not mutated |  |
| s058 | 208 | update | `quiet' = [quiet EXCEPT ![f] = FALSE]` | live | survived | w: 7327 states, mutant 8253 |
| s059 | 215 | guard | `up[l] /\ up[f] /\ Link(l, f)` | env | env: not mutated |  |
| s060 | 216 | guard | `role[l] = "L"` | live | **rule** | w: TypeOK |
| s061 | 217 | guard | `term[f] <= term[l]` | live | equivalent | w: same graph (7327 states, 16972 steps); cut: same graph (17283 states, 40834 steps); crash: same graph (27144 states, 75754 steps); iso: same graph (172616 states, 504260 steps) |
| s062 | 218 | guard | `match[l][f] < Len(log[l])` | live | **rule** | w: TimeGoes |
| s063 | 219 | guard | `~quiet[l] \/ Heard(l, f)` | live | survived | w: same graph (7327 states, 16972 steps); cut: 17283 states, mutant 20955 |
| s064 | 220 | update | `log' = [log EXCEPT ![f] = log[l]]` | live | **rule** | w: TypeOK |
| s065 | 221 | update | `term' = [term EXCEPT ![f] = term[l]]` | live | survived | w: same graph (7327 states, 16972 steps); cut: 17283 states, mutant 16963 |
| s066 | 222 | update | `vote' = [vote EXCEPT ![f] = IF term[f] < term[l] THEN 0 ELSE @]` | live | survived | w: same graph (7327 states, 16972 steps); cut: 17283 states each; only in the model 8582 states, 22208 steps; only in the mutant 8582 states, 22208 steps |
| s067 | 223 | update | `role' = [role EXCEPT ![f] = "F"]` | live | **rule** | cut: OneLeader |
| s068 | 224 | update | `lead' = [lead EXCEPT ![f] = l]` | live | survived | w: same graph (7327 states, 16972 steps); cut: 17283 states, mutant 16899 |
| s069 | 225 | update | `elapsed' = [elapsed EXCEPT ![f] = 0]` | live | **rule** | iso: NoFalseElection |
| s070 | 226 | update | `Upd(@, Len(log[l]))` | live | **rule** | w: TimeGoes |
| s071 | 227 | update | `Upd(commit[f], Max2(commit[f], commit[l]))` | live | survived | w: 7327 states, mutant 7084 |
| s072 | 228 | update | `Upd(commit[l], NewCommit(l, [match[l] EXCEPT ![f] = Len(log[l])]))` | live | **rule** | w: NoStuck |
| s073 | 230 | update | `Upd({}, {f})` | live | survived | w: 7327 states each; only in the model 378 states, 1084 steps; only in the mutant 378 states, 1084 steps |
| s074 | 231 | update | `idle' = [idle EXCEPT ![f] = 0]` | env | env: not mutated |  |
| s075 | 232 | update | `Upd(quiet[f], FALSE)` | live | survived | w: 7327 states, mutant 7016 |
| s076 | 233 | update | `Upd(quiet[l], SendWakes(quiet[l]))` | live | equivalent | w: same graph (7327 states, 16972 steps); cut: same graph (17283 states, 40834 steps); crash: same graph (27144 states, 75754 steps); iso: same graph (172616 states, 504260 steps) |
| s077 | 235 | update | `hb' = {h \in hb : h[1] # f}` | live | survived | w: same graph (7327 states, 16972 steps); cut: same graph (17283 states, 40834 steps); crash: same graph (27144 states, 75754 steps); iso: 172616 states, mutant 202302 |
| s078 | 240 | guard | `up[l] /\ up[f] /\ Link(l, f)` | env | env: not mutated |  |
| s079 | 241 | guard | `role[l] = "L"` | live | survived | w: same graph (7327 states, 16972 steps); cut: same graph (17283 states, 40834 steps); crash: 27144 states, mutant 41734 |
| s080 | 242 | guard | `<<l, f>> \in hb \/ (match[l][f] < Len(log[l]) /\ (~quiet[l] \/ Heard(l, f)))` | live | survived | w: same graph (7327 states, 16972 steps); cut: 17283 states, mutant 24593 |
| s081 | 243 | guard | `term[f] > term[l]` | live | **rule** | w: NoFalseElection |
| s082 | 244 | update | `term' = [term EXCEPT ![l] = term[f]]` | live | survived | w: same graph (7327 states, 16972 steps); cut: same graph (17283 states, 40834 steps); crash: same graph (27144 states, 75754 steps); iso: 172616 states, mutant 168152 |
| s083 | 245 | update | `vote' = [vote EXCEPT ![l] = 0]` | live | survived | w: same graph (7327 states, 16972 steps); cut: same graph (17283 states, 40834 steps); crash: same graph (27144 states, 75754 steps); iso: 172616 states, mutant 185188 |
| s084 | 246 | update | `role' = [role EXCEPT ![l] = "F"]` | live | **rule** | iso: OneLeader |
| s085 | 247 | update | `lead' = [lead EXCEPT ![l] = 0]` | live | survived | w: same graph (7327 states, 16972 steps); cut: same graph (17283 states, 40834 steps); crash: same graph (27144 states, 75754 steps); iso: 172616 states each; only in the model 17958 states, 65424 steps; only in the mutant 17958 states, 65424 steps |
| s086 | 248 | update | `hb' = {h \in hb : h[1] # l}` | live | survived | w: same graph (7327 states, 16972 steps); cut: same graph (17283 states, 40834 steps); crash: same graph (27144 states, 75754 steps); iso: 172616 states, mutant 212568 |
| s087 | 249 | update | `elapsed' = [elapsed EXCEPT ![l] = 0]` | live | survived | w: same graph (7327 states, 16972 steps); cut: same graph (17283 states, 40834 steps); crash: same graph (27144 states, 75754 steps); iso: 172616 states, mutant 176318 |
| s088 | 250 | update | `active' = [active EXCEPT ![l] = {}]` | env | env: not mutated |  |
| s089 | 251 | update | `match' = [match EXCEPT ![l] = Zeros]` | env | env: not mutated |  |
| s090 | 252 | update | `idle' = [idle EXCEPT ![l] = 0]` | env | env: not mutated |  |
| s091 | 257 | guard | `up[l]` | live | equivalent | w: same graph (7327 states, 16972 steps); cut: same graph (17283 states, 40834 steps); crash: same graph (27144 states, 75754 steps); iso: same graph (172616 states, 504260 steps) |
| s092 | 258 | guard | `role[l] = "L"` | live | **rule** | w: NoFalseElection |
| s093 | 259 | guard | `~quiet[l]` | live | **rule** | w: WakeBeforeJudge |
| s094 | 260 | guard | `pend[l] > 0` | live | unbounded | w: 471426 states generated, 73270 distinct states found, 0 states left on queue. |
| s095 | 261 | update | `log' = [log EXCEPT ![l] = Append(@, term[l])]` | live | survived | w: 7327 states, mutant 1987 |
| s096 | 262 | update | `match' = [match EXCEPT ![l][l] = Len(log[l]) + 1]` | live | survived | w: 7327 states, mutant 6241 |
| s097 | 263 | update | `pend' = [pend EXCEPT ![l] = @ - 1]` | live | unbounded | w: 461678 states generated, 73270 distinct states found, 0 states left on queue. |
| s098 | 264 | update | `idle' = [idle EXCEPT ![l] = 0]` | live | survived | w: 7327 states, mutant 16039 |
| s099 | 269 | guard | `up[f]` | live | equivalent | w: same graph (7327 states, 16972 steps); cut: same graph (17283 states, 40834 steps); crash: same graph (27144 states, 75754 steps); iso: same graph (172616 states, 504260 steps) |
| s100 | 270 | guard | `role[f] # "L"` | live | ill-formed | w: java.lang.RuntimeException : Attempted to apply function: ({1, 2} :> TRUE @@ {1, 3} :> TRUE @@ {2, 3} :> TRUE) to argument {1}, which is not in the domain of the function. |
| s101 | 271 | guard | `~quiet[f]` | live | **rule** | w: WakeBeforeJudge |
| s102 | 272 | guard | `pend[f] > 0` | live | unbounded | w: 533300 states generated, 73270 distinct states found, 0 states left on queue. |
| s103 | 273 | guard | `lead[f] # 0` | live | equivalent | w: same graph (7327 states, 16972 steps); cut: same graph (17283 states, 40834 steps); crash: same graph (27144 states, 75754 steps); iso: same graph (172616 states, 504260 steps) |
| s104 | 274 | guard | `up[lead[f]] /\ Link(f, lead[f])` | env | env: not mutated |  |
| s105 | 275 | update | `pend' = [pend EXCEPT ![f] = @ - 1, ![lead[f]] = @ + 1]` | live | **rule** | w: TimeGoes |
| s106 | 280 | guard | `up[m]` | live | equivalent | w: same graph (7327 states, 16972 steps); cut: same graph (17283 states, 40834 steps); crash: same graph (27144 states, 75754 steps); iso: same graph (172616 states, 504260 steps) |
| s107 | 281 | guard | `quiet[m]` | live | **rule** | w: TimeGoes |
| s108 | 282 | guard | `pend[m] > 0` | live | **rule** | w: NoStuck |
| s109 | 283 | update | `quiet' = [quiet EXCEPT ![m] = FALSE]` | live | **rule** | w: TimeGoes |
| s110 | 284 | update | `Upd({}, OnWake(m))` | live | survived | w: 7327 states each; only in the model 567 states, 1987 steps; only in the mutant 567 states, 1987 steps |
| s111 | 289 | guard | `up[l]` | live | equivalent | w: same graph (7327 states, 16972 steps); cut: same graph (17283 states, 40834 steps); crash: same graph (27144 states, 75754 steps); iso: same graph (172616 states, 504260 steps) |
| s112 | 290 | guard | `role[l] = "L"` | live | equivalent | w: same graph (7327 states, 16972 steps); cut: same graph (17283 states, 40834 steps); crash: same graph (27144 states, 75754 steps); iso: same graph (172616 states, 504260 steps) |
| s113 | 291 | guard | `~quiet[l]` | live | **rule** | w: NoStuck |
| s114 | 292 | guard | `idle[l] = 2` | live | **rule** | cut: NoStuck |
| s115 | 293 | guard | `pend[l] = 0` | live | **rule** | w: TimeGoes |
| s116 | 294 | guard | `commit[l] = Len(log[l])` | live | equivalent | w: same graph (7327 states, 16972 steps); cut: same graph (17283 states, 40834 steps); crash: same graph (27144 states, 75754 steps); iso: same graph (172616 states, 504260 steps) |
| s117 | 295 | guard | `\A v \in M \ {l} : Heard(l, v) => match[l][v] >= commit[l]` | live | equivalent | w: same graph (7327 states, 16972 steps); cut: same graph (17283 states, 40834 steps); crash: same graph (27144 states, 75754 steps); iso: same graph (172616 states, 504260 steps) |
| s118 | 296 | guard | `"leaderwake" \in Fix => Cardinality(MadeUp(l) \cup {l}) * 2 > N` | live | survived | w: same graph (7327 states, 16972 steps); cut: same graph (17283 states, 40834 steps); crash: same graph (27144 states, 75754 steps); iso: 172616 states, mutant 255137 |
| s119 | 297 | update | `quiet' = [quiet EXCEPT ![l] = TRUE]` | live | **rule** | w: TimeGoes |
| s120 | 298 | update | `msgs' = msgs \cup UNION {Send(Msg("quiet", l, v, commit[l], term[l])) : v \in M \ {l}}` | live | **rule** | w: NoFalseElection |
| s121 | 304 | guard | `x \in msgs /\ x.k = "quiet" /\ x.d = f /\ up[f]` | live | **rule** | w: NoFalseElection |
| s122 | 305 | guard | `<<x.s, f>> \notin hb` | env | env: not mutated |  |
| s123 | 306 | guard | `term[f] = x.t` | live | equivalent | w: same graph (7327 states, 16972 steps); cut: same graph (17283 states, 40834 steps); crash: same graph (27144 states, 75754 steps); iso: same graph (172616 states, 504260 steps) |
| s124 | 307 | guard | `lead[f] = x.s` | live | **rule** | cut: NoStuck |
| s125 | 308 | guard | `Len(log[f]) >= x.n` | live | equivalent | w: same graph (7327 states, 16972 steps); cut: same graph (17283 states, 40834 steps); crash: same graph (27144 states, 75754 steps); iso: same graph (172616 states, 504260 steps) |
| s126 | 309 | update | `quiet' = [quiet EXCEPT ![f] = TRUE]` | live | **rule** | w: NoFalseElection |
| s127 | 310 | update | `elapsed' = [elapsed EXCEPT ![f] = ZeroOnQuiet(@)]` | live | **rule** | iso: NoFalseElection |
| s128 | 311 | update | `qlead' = [qlead EXCEPT ![f] = x.s]` | live | **rule** | crash: Elects |
| s129 | 312 | update | `msgs' = msgs \ {x}` | live | **rule** | w: TimeGoes |
| s130 | 316 | guard | `x \in msgs /\ x.k = "quiet" /\ x.d = f /\ up[f]` | live | equivalent | w: same graph (7327 states, 16972 steps); cut: same graph (17283 states, 40834 steps); crash: same graph (27144 states, 75754 steps); iso: same graph (172616 states, 504260 steps) |
| s131 | 317 | guard | `<<x.s, f>> \notin hb` | env | env: not mutated |  |
| s132 | 318 | guard | `term[f] = x.t` | live | equivalent | w: same graph (7327 states, 16972 steps); cut: same graph (17283 states, 40834 steps); crash: same graph (27144 states, 75754 steps); iso: same graph (172616 states, 504260 steps) |
| s133 | 319 | guard | `lead[f] = x.s` | live | survived | w: same graph (7327 states, 16972 steps); cut: same graph (17283 states, 40834 steps); crash: same graph (27144 states, 75754 steps); iso: 172616 states, mutant 178436 |
| s134 | 320 | guard | `Len(log[f]) < x.n` | live | **rule** | w: NoStuck |
| s135 | 321 | update | `msgs' = (msgs \ {x}) \cup Send(Msg("wake", f, x.s, 0, term[f]))` | live | equivalent | w: same graph (7327 states, 16972 steps); cut: same graph (17283 states, 40834 steps); crash: same graph (27144 states, 75754 steps); iso: same graph (172616 states, 504260 steps) |
| s136 | 325 | guard | `x \in msgs /\ x.k = "quiet" /\ x.d = f /\ up[f]` | live | **rule** | iso: NoStuck |
| s137 | 326 | guard | `<<x.s, f>> \notin hb` | env | env: not mutated |  |
| s138 | 327 | guard | `term[f] # x.t \/ lead[f] # x.s` | live | **rule** | w: NoFalseElection |
| s139 | 328 | update | `msgs' = msgs \ {x}` | live | **rule** | cut: TimeGoes |
| s140 | 333 | guard | `x \in msgs /\ x.k = "wake" /\ x.d = l /\ up[l]` | live | **rule** | w: NoStuck |
| s141 | 334 | guard | `role[l] = "L"` | live | equivalent | w: same graph (7327 states, 16972 steps); cut: same graph (17283 states, 40834 steps); crash: same graph (27144 states, 75754 steps); iso: same graph (172616 states, 504260 steps) |
| s142 | 335 | update | `quiet' = [quiet EXCEPT ![l] = FALSE]` | live | survived | w: same graph (7327 states, 16972 steps); cut: 17283 states, mutant 17301 |
| s143 | 336 | update | `Upd({}, OnWake(l))` | live | survived | w: same graph (7327 states, 16972 steps); cut: 17283 states each; only in the model 28 states, 94 steps; only in the mutant 28 states, 94 steps |
| s144 | 337 | update | `Upd(@, 0)` | live | **rule** | cut: TimeGoes |
| s145 | 338 | update | `msgs' = msgs \ {x}` | live | **rule** | cut: TimeGoes |
| s146 | 342 | guard | `x \in msgs /\ x.k = "wake" /\ x.d = l /\ up[l]` | live | **rule** | w: NoFalseElection |
| s147 | 343 | guard | `role[l] # "L"` | live | survived | w: same graph (7327 states, 16972 steps); cut: 17283 states, mutant 17423 |
| s148 | 344 | update | `msgs' = msgs \ {x}` | live | **rule** | crash: TimeGoes |
| s149 | 350 | guard | `up[f]` | live | equivalent | w: same graph (7327 states, 16972 steps); cut: same graph (17283 states, 40834 steps); crash: same graph (27144 states, 75754 steps); iso: same graph (172616 states, 504260 steps) |
| s150 | 351 | guard | `quiet[f]` | live | **rule** | cut: TimeGoes |
| s151 | 352 | guard | `role[f] # "L"` | live | **rule** | cut: TimeGoes |
| s152 | 353 | guard | `qlead[f] \in M` | env | env: not mutated |  |
| s153 | 354 | guard | `PingAge(f, qlead[f]) >= E` | live | **rule** | w: NoStuck |
| s154 | 355 | update | `quiet' = [quiet EXCEPT ![f] = FALSE]` | live | **rule** | cut: TimeGoes |
| s155 | 356 | update | `msgs' = msgs \cup Send(Msg("wake", f, qlead[f], 0, term[f]))` | live | survived | w: same graph (7327 states, 16972 steps); cut: 17283 states, mutant 17113 |
| s156 | 362 | guard | `x \in msgs /\ x.k = "ends" /\ x.d = l /\ up[l]` | live | survived | w: 7327 states, mutant 12475 |
| s157 | 363 | guard | `role[l] = "L"` | live | survived | w: same graph (7327 states, 16972 steps); cut: same graph (17283 states, 40834 steps); crash: 27144 states, mutant 28520 |
| s158 | 364 | guard | `x.n < Len(log[l])` | live | survived | w: same graph (7327 states, 16972 steps); cut: 17283 states, mutant 20147 |
| s159 | 365 | update | `quiet' = [quiet EXCEPT ![l] = FALSE]` | live | survived | w: same graph (7327 states, 16972 steps); cut: 17283 states, mutant 17153 |
| s160 | 366 | update | `Upd({}, OnWake(l))` | live | survived | w: same graph (7327 states, 16972 steps); cut: 17283 states, mutant 16903 |
| s161 | 367 | update | `Upd(@, 0)` | live | survived | w: same graph (7327 states, 16972 steps); cut: 17283 states, mutant 20041 |
| s162 | 368 | update | `msgs' = msgs \ {x}` | live | **rule** | cut: TimeGoes |
| s163 | 372 | guard | `x \in msgs /\ x.k = "ends" /\ x.d = l /\ up[l]` | live | **rule** | w: NoFalseElection |
| s164 | 373 | guard | `role[l] # "L" \/ x.n >= Len(log[l])` | live | survived | w: same graph (7327 states, 16972 steps); cut: 17283 states, mutant 18271 |
| s165 | 374 | update | `msgs' = msgs \ {x}` | live | **rule** | cut: TimeGoes |
| s166 | 381 | guard | `"leaderwake" \in Fix` | env | env: not mutated |  |
| s167 | 382 | guard | `up[l]` | live | equivalent | w: same graph (7327 states, 16972 steps); cut: same graph (17283 states, 40834 steps); crash: same graph (27144 states, 75754 steps); iso: same graph (172616 states, 504260 steps) |
| s168 | 383 | guard | `quiet[l]` | live | **rule** | iso: TimeGoes |
| s169 | 384 | guard | `role[l] = "L"` | live | survived | w: same graph (7327 states, 16972 steps); cut: same graph (17283 states, 40834 steps); crash: 27144 states, mutant 28136 |
| s170 | 385 | guard | `~(Cardinality(MadeUp(l) \cup {l}) * 2 > N)` | live | **rule** | w: NoStuck |
| s171 | 386 | update | `quiet' = [quiet EXCEPT ![l] = FALSE]` | live | **rule** | iso: TimeGoes |
| s172 | 387 | update | `Upd(@, 0)` | live | survived | w: same graph (7327 states, 16972 steps); cut: same graph (17283 states, 40834 steps); crash: same graph (27144 states, 75754 steps); iso: 172616 states, mutant 192448 |
| s173 | 417 | update | `elapsed' = [m \in M \|-> IF ~Ticked(m) THEN elapsed[m] ELSE IF role[m] = "L" THEN (IF Ch...` | live | **rule** | cut: NoStuck |
| s174 | 420 | update | `Upd(role[m], "F")` | live | **rule** | iso: NoDeafLeader |
| s175 | 421 | update | `lead' = [m \in M \|-> IF Checks(m) /\ ~Quorate(m) THEN 0 ELSE lead[m]]` | live | survived | w: same graph (7327 states, 16972 steps); cut: same graph (17283 states, 40834 steps); crash: same graph (27144 states, 75754 steps); iso: 172616 states each; only in the model 5884 states, 19374 steps; only in the mutant 5884 states, 19374 steps |
| s176 | 424 | update | `Upd(active[m], {})` | live | **rule** | iso: NoDeafLeader |
| s177 | 426 | update | `Upd({}, Answers(m))` | live | survived | w: same graph (7327 states, 16972 steps); cut: 17283 states, mutant 16437 |
| s178 | 428 | update | `hb' = {h \in M \X M : h[1] # h[2] /\ Ticked(h[1]) /\ Leads(h[1]) /\ up[h[2]] /\ Link(h[...` | live | **rule** | w: NoFalseElection |
| s179 | 429 | update | `Upd(idle[m], Min(idle[m] + 1, 2))` | live | **rule** | w: NoStuck |
| s180 | 431 | update | `match' = [m \in M \|-> IF Leads(m) THEN match[m] ELSE Zeros]` | env | env: not mutated |  |
| s181 | 432 | update | `ping' = [p \in Pairs \|-> IF link[p] /\ \A x \in p : up[x] THEN 0 ELSE Min(ping[p] + 1, E)]` | env | env: not mutated |  |
| s182 | 433 | update | `msgs' = {[x EXCEPT !.age = x.age + 1] : x \in msgs}` | env | env: not mutated |  |
| s183 | 440 | guard | `~up[m]` | env | env: not mutated |  |
| s184 | 441 | update | `up' = [up EXCEPT ![m] = TRUE]` | env | env: not mutated |  |
| s185 | 442 | update | `msgs' = msgs \cup UNION {EndsOn({m, v}) : v \in {u \in M \ {m} : up[u] /\ Link(m, u)}}` | live | survived | w: same graph (7327 states, 16972 steps); cut: same graph (17283 states, 40834 steps); crash: 27144 states, mutant 6395 |
| s186 | 447 | guard | `~link[p]` | env | env: not mutated |  |
| s187 | 448 | update | `link' = [link EXCEPT ![p] = TRUE]` | env | env: not mutated |  |
| s188 | 449 | update | `msgs' = msgs \cup (IF \A x \in p : up[x] THEN EndsOn(p) ELSE {})` | live | survived | w: same graph (7327 states, 16972 steps); cut: 17283 states, mutant 8196 |

## The mutants of the rules

| mutant | kind | line | change | class | caught by, or the check |
|---|---|---|---|---|---|
| s001.drop | drop-guard | 91 | drop: PingAge(l, v) < E | caught | iso: NoDeafLeader |
| s001.flip1 | flip | 91 | < to <= in: /\ PingAge(l, v) < E | caught | iso: NoDeafLeader |
| s002.drop | drop-guard | 95 | drop: lead[v] # 0 | caught | crash: Elects |
| s009.drop | drop-guard | 112 | drop: Cardinality(Grants(c) \cup {c}) * 2 > N | caught | cut: Agree |
| s009.flip1 | flip | 112 | > to >= in: /\ Cardinality(Grants(c) \cup {c}) * 2 > N | equivalent | w: same graph (7327 states, 16972 steps); cut: same graph (17283 states, 40834 steps); crash: same graph (27144 states, 75754 steps); iso: same graph (172616 states, 504260 steps) |
| s011.drop | drop-guard | 117 | drop: ~quiet[m] | caught | w: NoStuck |
| s015.drop | drop-guard | 126 | drop: Cardinality(active[l] \cup {l}) * 2 > N | caught | iso: NoDeafLeader |
| s015.flip1 | flip | 126 | > to >= in: /\ Cardinality(active[l] \cup {l}) * 2 > N | equivalent | w: same graph (7327 states, 16972 steps); cut: same graph (17283 states, 40834 steps); crash: same graph (27144 states, 75754 steps); iso: same graph (172616 states, 504260 steps) |
| s023.drop | drop-guard | 163 | drop: Wins(c) | caught | cut: Agree |
| s024.drop | drop-update | 164 | drop: Upd(term[m], term[c] + 1) | caught | cut: OneLeader |
| s028.drop | drop-update | 168 | drop: log' = [log EXCEPT ![c] = Append(@, term[c] + 1)] | caught | iso: NoStuck |
| s031.drop | drop-update | 173 | drop: Upd(elapsed[m], 0) | caught | cut: TypeOK |
| s037.drop | drop-guard | 182 | drop: elapsed[c] >= E | caught | w: NoFalseElection |
| s037.flip1 | flip | 182 | >= to > in: /\ elapsed[c] >= E | survived | w: same graph (7327 states, 16972 steps); cut: 17283 states, mutant 11893 |
| s038.drop | drop-guard | 183 | drop: ~Wins(c) | caught | crash: Elects |
| s040.drop | drop-update | 185 | drop: lead' = [lead EXCEPT ![c] = 0] | caught | cut: NoStuck |
| s041.drop | drop-update | 186 | drop: elapsed' = [elapsed EXCEPT ![c] = 0] | caught | cut: TimeGoes |
| s042.drop | drop-update | 187 | drop: Upd(quiet[m], FALSE) | caught | cut: NoStuck |
| s043.drop | drop-update | 188 | drop: Upd(idle[m], 0) | caught | cut: NoStuck |
| s045.drop | drop-guard | 195 | drop: <<l, f>> \in hb | caught | crash: NoStuck |
| s047.drop | drop-guard | 197 | drop: term[f] <= term[l] | caught | iso: NoStuck |
| s047.flip1 | flip | 197 | <= to < in: /\ term[f] <= term[l] | caught | w: deadlock |
| s048.drop | drop-update | 198 | drop: hb' = {h \in hb : h # <<l, f>> /\ h[1] # f} | caught | w: TimeGoes |
| s051.drop | drop-update | 201 | drop: role' = [role EXCEPT ![f] = "F"] | caught | cut: NoFalseElection |
| s052.drop | drop-update | 202 | drop: lead' = [lead EXCEPT ![f] = l] | caught | cut: NoStuck |
| s053.drop | drop-update | 203 | drop: elapsed' = [elapsed EXCEPT ![f] = 0] | caught | w: NoFalseElection |
| s060.drop | drop-guard | 216 | drop: role[l] = "L" | caught | w: TypeOK |
| s062.drop | drop-guard | 218 | drop: match[l][f] < Len(log[l]) | caught | w: TimeGoes |
| s062.flip1 | flip | 218 | < to <= in: /\ match[l][f] < Len(log[l]) | caught | w: TimeGoes |
| s064.drop | drop-update | 220 | drop: log' = [log EXCEPT ![f] = log[l]] | caught | w: TypeOK |
| s067.drop | drop-update | 223 | drop: role' = [role EXCEPT ![f] = "F"] | caught | cut: OneLeader |
| s069.drop | drop-update | 225 | drop: elapsed' = [elapsed EXCEPT ![f] = 0] | caught | iso: NoFalseElection |
| s070.drop | drop-update | 226 | drop: Upd(@, Len(log[l])) | caught | w: TimeGoes |
| s072.drop | drop-update | 228 | drop: Upd(commit[l], NewCommit(l, [match[l] EXCEPT ![f] = Len(log[l])])) | caught | w: NoStuck |
| s081.drop | drop-guard | 243 | drop: term[f] > term[l] | caught | w: NoFalseElection |
| s081.flip1 | flip | 243 | > to >= in: /\ term[f] > term[l] | caught | cut: NoStuck |
| s084.drop | drop-update | 246 | drop: role' = [role EXCEPT ![l] = "F"] | caught | iso: OneLeader |
| s092.drop | drop-guard | 258 | drop: role[l] = "L" | caught | w: NoFalseElection |
| s093.drop | drop-guard | 259 | drop: ~quiet[l] | caught | w: WakeBeforeJudge |
| s101.drop | drop-guard | 271 | drop: ~quiet[f] | caught | w: WakeBeforeJudge |
| s105.drop | drop-update | 275 | drop: pend' = [pend EXCEPT ![f] = @ - 1, ![lead[f]] = @ + 1] | caught | w: TimeGoes |
| s105.swap1 | swap | 275 | swap parts 1 and 2 in: pend' = [pend EXCEPT ![f] = @ - 1, ![lead[f]] = @ + 1] | equivalent | w: same graph (7327 states, 16972 steps); cut: same graph (17283 states, 40834 steps); crash: same graph (27144 states, 75754 steps); iso: same graph (172616 states, 504260 steps) |
| s107.drop | drop-guard | 281 | drop: quiet[m] | caught | w: TimeGoes |
| s108.drop | drop-guard | 282 | drop: pend[m] > 0 | caught | w: NoStuck |
| s108.flip1 | flip | 282 | > to >= in: /\ pend[m] > 0 | caught | w: NoStuck |
| s109.drop | drop-update | 283 | drop: quiet' = [quiet EXCEPT ![m] = FALSE] | caught | w: TimeGoes |
| s113.drop | drop-guard | 291 | drop: ~quiet[l] | caught | w: NoStuck |
| s114.drop | drop-guard | 292 | drop: idle[l] = 2 | caught | cut: NoStuck |
| s115.drop | drop-guard | 293 | drop: pend[l] = 0 | caught | w: TimeGoes |
| s119.drop | drop-update | 297 | drop: quiet' = [quiet EXCEPT ![l] = TRUE] | caught | w: TimeGoes |
| s120.drop | drop-update | 298 | drop: msgs' = msgs \cup UNION {Send(Msg("quiet", l, v, commit[l], term[l])) : v \in M \ {l}} | caught | w: NoFalseElection |
| s121.drop | drop-guard | 304 | drop: x \in msgs /\ x.k = "quiet" /\ x.d = f /\ up[f] | caught | w: NoFalseElection |
| s124.drop | drop-guard | 307 | drop: lead[f] = x.s | caught | cut: NoStuck |
| s126.drop | drop-update | 309 | drop: quiet' = [quiet EXCEPT ![f] = TRUE] | caught | w: NoFalseElection |
| s127.drop | drop-update | 310 | drop: elapsed' = [elapsed EXCEPT ![f] = ZeroOnQuiet(@)] | caught | iso: NoFalseElection |
| s128.drop | drop-update | 311 | drop: qlead' = [qlead EXCEPT ![f] = x.s] | caught | crash: Elects |
| s129.drop | drop-update | 312 | drop: msgs' = msgs \ {x} | caught | w: TimeGoes |
| s134.drop | drop-guard | 320 | drop: Len(log[f]) < x.n | caught | w: NoStuck |
| s134.flip1 | flip | 320 | < to <= in: /\ Len(log[f]) < x.n | caught | w: NoStuck |
| s136.drop | drop-guard | 325 | drop: x \in msgs /\ x.k = "quiet" /\ x.d = f /\ up[f] | caught | iso: NoStuck |
| s138.drop | drop-guard | 327 | drop: term[f] # x.t \/ lead[f] # x.s | caught | w: NoFalseElection |
| s139.drop | drop-update | 328 | drop: msgs' = msgs \ {x} | caught | cut: TimeGoes |
| s140.drop | drop-guard | 333 | drop: x \in msgs /\ x.k = "wake" /\ x.d = l /\ up[l] | caught | w: NoStuck |
| s144.drop | drop-update | 337 | drop: Upd(@, 0) | caught | cut: TimeGoes |
| s145.drop | drop-update | 338 | drop: msgs' = msgs \ {x} | caught | cut: TimeGoes |
| s146.drop | drop-guard | 342 | drop: x \in msgs /\ x.k = "wake" /\ x.d = l /\ up[l] | caught | w: NoFalseElection |
| s148.drop | drop-update | 344 | drop: msgs' = msgs \ {x} | caught | crash: TimeGoes |
| s150.drop | drop-guard | 351 | drop: quiet[f] | caught | cut: TimeGoes |
| s151.drop | drop-guard | 352 | drop: role[f] # "L" | caught | cut: TimeGoes |
| s153.drop | drop-guard | 354 | drop: PingAge(f, qlead[f]) >= E | caught | w: NoStuck |
| s153.flip1 | flip | 354 | >= to > in: /\ PingAge(f, qlead[f]) >= E | caught | crash: Elects |
| s154.drop | drop-update | 355 | drop: quiet' = [quiet EXCEPT ![f] = FALSE] | caught | cut: TimeGoes |
| s162.drop | drop-update | 368 | drop: msgs' = msgs \ {x} | caught | cut: TimeGoes |
| s163.drop | drop-guard | 372 | drop: x \in msgs /\ x.k = "ends" /\ x.d = l /\ up[l] | caught | w: NoFalseElection |
| s165.drop | drop-update | 374 | drop: msgs' = msgs \ {x} | caught | cut: TimeGoes |
| s168.drop | drop-guard | 383 | drop: quiet[l] | caught | iso: TimeGoes |
| s170.drop | drop-guard | 385 | drop: ~(Cardinality(MadeUp(l) \cup {l}) * 2 > N) | caught | w: NoStuck |
| s170.flip1 | flip | 385 | > to >= in: /\ ~(Cardinality(MadeUp(l) \cup {l}) * 2 > N) | equivalent | w: same graph (7327 states, 16972 steps); cut: same graph (17283 states, 40834 steps); crash: same graph (27144 states, 75754 steps); iso: same graph (172616 states, 504260 steps) |
| s171.drop | drop-update | 386 | drop: quiet' = [quiet EXCEPT ![l] = FALSE] | caught | iso: TimeGoes |
| s173.drop | drop-update | 417 | drop: elapsed' = [m \in M \|-> IF ~Ticked(m) THEN elapsed[m] ELSE IF role[m] = "L" THEN (IF Ch... | caught | cut: NoStuck |
| s174.drop | drop-update | 420 | drop: Upd(role[m], "F") | caught | iso: NoDeafLeader |
| s176.drop | drop-update | 424 | drop: Upd(active[m], {}) | caught | iso: NoDeafLeader |
| s178.drop | drop-update | 428 | drop: hb' = {h \in M \X M : h[1] # h[2] /\ Ticked(h[1]) /\ Leads(h[1]) /\ up[h[2]] /\ Link(h[... | caught | w: NoFalseElection |
| s179.drop | drop-update | 429 | drop: Upd(idle[m], Min(idle[m] + 1, 2)) | caught | w: NoStuck |

## Text the tool did not read as a site

- line 164: an IF in no site, whose condition holds no site, so its condition is not mutated: /\ term' = [m \in M \|-> IF m \in Grants(c) \cup {c} THEN Upd(term[m...
- line 165: an IF in no site, whose condition holds no site, so its condition is not mutated: /\ vote' = [m \in M \|-> IF m \in Grants(c) \cup {c} THEN Upd(vote[m...
- line 166: an IF in no site, whose condition holds no site, so its condition is not mutated: /\ role' = [m \in M \|-> IF m = c THEN "L" ELSE IF m \in Grants(c) T...
- line 166: an IF in no site, whose condition holds no site, so its condition is not mutated: /\ role' = [m \in M \|-> IF m = c THEN "L" ELSE IF m \in Grants(c) T...
- line 170: an IF in no site, whose condition holds no site, so its condition is not mutated: /\ active' = [m \in M \|-> IF m = c THEN {}
- line 171: an IF in no site, whose condition holds no site, so its condition is not mutated: ELSE IF "votewake" \in Fix /\ m \in Reach(c) /\ quiet[m] THEN activ...
- line 173: an IF in no site, whose condition holds no site, so its condition is not mutated: /\ elapsed' = [m \in M \|-> IF m \in Grants(c) \cup {c} THEN Upd(ela...
- line 175: an IF in no site, whose condition holds no site, so its condition is not mutated: /\ quiet' = [m \in M \|-> IF "votewake" \in Fix /\ m \in Reach(c) TH...
- line 187: an IF in no site, whose condition holds no site, so its condition is not mutated: /\ quiet' = [m \in M \|-> IF "votewake" \in Fix /\ m \in Reach(c) TH...
- line 188: an IF in no site, whose condition holds no site, so its condition is not mutated: /\ idle' = [m \in M \|-> IF {"votewake", "wakeholds"} \subseteq Fix ...
- line 189: an IF in no site, whose condition holds no site, so its condition is not mutated: /\ active' = [m \in M \|-> IF "votewake" \in Fix /\ m \in Reach(c) /...
- line 205: an IF in no site, whose condition holds no site, so its condition is not mutated: /\ active' = [m \in M \|-> IF m = l THEN active[l] \cup Upd({}, {f})...
- line 205: an IF in no site, whose condition holds no site, so its condition is not mutated: /\ active' = [m \in M \|-> IF m = l THEN active[l] \cup Upd({}, {f})...
- line 226: an IF in no site, whose condition holds no site, so its condition is not mutated: /\ match' = [m \in M \|-> IF m = l THEN [match[l] EXCEPT ![f] = Upd(...
- line 226: an IF in no site, whose condition holds no site, so its condition is not mutated: /\ match' = [m \in M \|-> IF m = l THEN [match[l] EXCEPT ![f] = Upd(...
- line 227: an IF in no site, whose condition holds no site, so its condition is not mutated: /\ commit' = [m \in M \|-> IF m = f THEN Upd(commit[f], Max2(commit[...
- line 228: an IF in no site, whose condition holds no site, so its condition is not mutated: ELSE IF m = l THEN Upd(commit[l], NewCommit(l, [match[l] EXCEPT ![f...
- line 230: an IF in no site, whose condition holds no site, so its condition is not mutated: /\ active' = [m \in M \|-> IF m = l THEN active[l] \cup Upd({}, {f})...
- line 230: an IF in no site, whose condition holds no site, so its condition is not mutated: /\ active' = [m \in M \|-> IF m = l THEN active[l] \cup Upd({}, {f})...
- line 232: an IF in no site, whose condition holds no site, so its condition is not mutated: /\ quiet' = [m \in M \|-> IF m = f THEN Upd(quiet[f], FALSE)
- line 233: an IF in no site, whose condition holds no site, so its condition is not mutated: ELSE IF m = l THEN Upd(quiet[l], SendWakes(quiet[l]))
- line 337: an IF in no site, whose condition holds no site, so its condition is not mutated: /\ idle' = [idle EXCEPT ![l] = IF "wakeholds" \in Fix THEN Upd(@, 0...
- line 367: an IF in no site, whose condition holds no site, so its condition is not mutated: /\ idle' = [idle EXCEPT ![l] = IF "wakeholds" \in Fix THEN Upd(@, 0...
- line 387: an IF in no site, whose condition holds no site, so its condition is not mutated: /\ idle' = [idle EXCEPT ![l] = IF "wakeholds" \in Fix THEN Upd(@, 0...
- line 416: Due is an action defined outside the marked regions, so nothing in it is mutated: /\ ~Due
- line 416: a tag on a line that starts no site: /\ ~Due
- line 420: an IF in no site, whose condition holds no site, so its condition is not mutated: /\ role' = [m \in M \|-> IF Checks(m) /\ ~Quorate(m) THEN Upd(role[m...
- line 423: an IF in no site, whose condition holds no site, so its condition is not mutated: IF Ticked(m) /\ role[m] = "L"
- line 424: an IF in no site, whose condition holds no site, so its condition is not mutated: THEN (IF Checks(m) THEN Upd(active[m], {}) ELSE active[m]) \cup Pla...
- line 425: an IF in no site, whose condition holds no site, so its condition is not mutated: ELSE IF up[m] /\ quiet[m] /\ role[m] = "L"
- line 429: an IF in no site, whose condition holds no site, so its condition is not mutated: /\ idle' = [m \in M \|-> IF Ticked(m) /\ Leads(m) THEN Upd(idle[m], ...
- line 430: an IF in no site, whose condition holds no site, so its condition is not mutated: ELSE IF ~Leads(m) THEN 0 ELSE idle[m]]
