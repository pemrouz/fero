------------------------------- MODULE ShareWipe -------------------------------
(* One computer, two groups, one log a server life. A group's folder keeps its holds, and for each   *)
(* number a start: the saved rows, the older log lines it stands on, and where the holder's own      *)
(* lines begin. The lines themselves stand in the log files of the lives that wrote them, mixed.     *)
(* A server may take a group at any moment, also from one that is alive or hung. Any step may wait.  *)
(*   Take    hold n + 1                      ReadS   the newest start below my number                *)
(*   ReadF   the lines it names, and its     Begin   my own start, naming every line I read          *)
(*           holder's own lines so far       Save    my start again: rows saved, no older lines      *)
(*   Flush   one flush for all my groups     Look    for each group: is my number the highest?       *)
(*   Check   no group stands on file f       Del     delete f, maybe much later                      *)
EXTENDS Naturals, FiniteSets, TLC
CONSTANTS P, G, MaxH, MaxW, Off, Segs
VARIABLES hold, who, start, log, gone, up, gs, num, cur, got, pend, wait, seg, del, ans, w, old, wiped
vars == <<hold, who, start, log, gone, up, gs, num, cur, got, pend, wait, seg, del, ans, w, old, wiped>>
On(r) == r \notin Off
H == 1..MaxH
F == P \X (1..Segs)
None == [ok |-> FALSE, rows |-> {}, refs |-> {}, from |-> 1]
NoF == <<"none", 0>>
NoC == [n |-> 0, s |-> None]
Init == /\ hold = [g \in G |-> 0] /\ who = [g \in G |-> [n \in H |-> "none"]] /\ start = [g \in G |-> [n \in H |-> None]]
        /\ log = {} /\ gone = {} /\ up = [p \in P |-> TRUE] /\ gs = [p \in P |-> [g \in G |-> "out"]] /\ num = [p \in P |-> [g \in G |-> 0]]
        /\ cur = [p \in P |-> [g \in G |-> NoC]] /\ got = [p \in P |-> [g \in G |-> {}]] /\ pend = [p \in P |-> {}] /\ wait = [p \in P |-> {}]
        /\ seg = [p \in P |-> 1] /\ del = [p \in P |-> NoF] /\ ans = [g \in G |-> {}] /\ w = 0 /\ old = FALSE /\ wiped = {"no"}
Mine(p, g) == ~On("word") \/ who[g][num[p][g]] = p
Max(S) == CHOOSE i \in S : \A j \in S : j <= i
Begun(g, below) == {n \in H : n < below /\ start[g][n].ok}
OwnF(g, n) == {f \in F : f[1] = who[g][n] /\ f[2] >= start[g][n].from /\ f[2] <= seg[f[1]]}
Own(g, n) == {e \in log : e.g = g /\ e.n = n /\ e.f \in OwnF(g, n)}
Lines(g, n) == start[g][n].refs \cup Own(g, n)
Files(g, n) == {e.f : e \in start[g][n].refs} \cup OwnF(g, n)
Ws(es) == {e.w : e \in es}
Take(p, g) == /\ up[p] /\ (On("stop") => p \notin wiped) /\ gs[p][g] = "out" /\ hold[g] < MaxH /\ hold' = [hold EXCEPT ![g] = @ + 1] /\ who' = [who EXCEPT ![g][hold[g] + 1] = p]
              /\ num' = [num EXCEPT ![p][g] = hold[g] + 1] /\ gs' = [gs EXCEPT ![p][g] = "read"]
              /\ UNCHANGED <<start, log, gone, up, cur, got, pend, wait, seg, del, ans, w, old>>
\* the start read is kept as its value: it may be replaced, or its files deleted, before the lines are read
ReadS(p, g) == /\ gs[p][g] = "read" /\ gs' = [gs EXCEPT ![p][g] = "files"]
               /\ cur' = [cur EXCEPT ![p][g] = LET b == Begun(g, num[p][g]) IN IF b = {} THEN [n |-> 0, s |-> None] ELSE [n |-> Max(b), s |-> start[g][Max(b)]]]
               /\ UNCHANGED <<hold, who, start, log, gone, up, num, got, pend, wait, seg, del, ans, w, old>>
ReadF(p, g) == LET c == cur[p][g] h == who[g][c.n]
                   of == IF c.n = 0 THEN {} ELSE {f \in F : f[1] = h /\ f[2] >= c.s.from /\ f[2] <= seg[h]}
                   es == c.s.refs \cup {e \in log : e.g = g /\ e.n = c.n /\ e.f \in of}
                   need == {e.f : e \in c.s.refs} \cup of IN
  /\ gs[p][g] = "files"
  /\ IF need \cap gone # {} /\ On("retry") THEN gs' = [gs EXCEPT ![p][g] = "read"] /\ cur' = [cur EXCEPT ![p][g] = NoC] /\ UNCHANGED got
     ELSE LET r == {e \in es : e.f \notin gone} IN
          /\ got' = [got EXCEPT ![p][g] = c.s.rows \cup Ws(r)] /\ cur' = [cur EXCEPT ![p][g] = [n |-> 0, s |-> [ok |-> TRUE, rows |-> c.s.rows, refs |-> r, from |-> 1]]] /\ gs' = [gs EXCEPT ![p][g] = "begin"]
  /\ UNCHANGED <<hold, who, start, log, gone, up, num, pend, wait, seg, del, ans, w, old>>
Begin(p, g) == /\ gs[p][g] = "begin" /\ start' = (IF Mine(p, g) THEN [start EXCEPT ![g][num[p][g]] = [ok |-> TRUE, rows |-> cur[p][g].s.rows, refs |-> cur[p][g].s.refs, from |-> seg[p]]] ELSE start)
               /\ gs' = [gs EXCEPT ![p][g] = "lead"] /\ cur' = [cur EXCEPT ![p][g] = NoC]
               /\ UNCHANGED <<hold, who, log, gone, up, num, got, pend, wait, seg, del, ans, w, old>>
Write(p, g) == /\ gs[p][g] = "lead" /\ w < MaxW /\ w' = w + 1 /\ pend' = [pend EXCEPT ![p] = @ \cup {[g |-> g, f |-> <<p, seg[p]>>, n |-> num[p][g], w |-> w + 1]}]
               /\ UNCHANGED <<hold, who, start, log, gone, up, gs, num, cur, got, wait, seg, del, ans, old>>
Flush(p) == /\ up[p] /\ pend[p] # {} /\ wait[p] = {} /\ log' = log \cup pend[p] /\ wait' = [wait EXCEPT ![p] = pend[p]] /\ pend' = [pend EXCEPT ![p] = {}]
            /\ UNCHANGED <<hold, who, start, gone, up, gs, num, cur, got, seg, del, ans, w, old>>
Look(p, g) == LET es == {e \in wait[p] : e.g = g} IN
  /\ es # {} /\ wait' = [wait EXCEPT ![p] = @ \ es]
  /\ IF (hold[g] = num[p][g] /\ who[g][hold[g]] = p) \/ ~On("look")
     THEN /\ got' = [got EXCEPT ![p][g] = @ \cup Ws(es)] /\ ans' = [ans EXCEPT ![g] = @ \cup Ws(es)] /\ old' = (old \/ ~(ans[g] \subseteq got[p][g])) /\ UNCHANGED <<gs, num, pend>>
     ELSE /\ gs' = [gs EXCEPT ![p][g] = "out"] /\ num' = [num EXCEPT ![p][g] = 0] /\ got' = [got EXCEPT ![p][g] = {}]
          /\ pend' = [pend EXCEPT ![p] = {e \in @ : e.g # g}] /\ UNCHANGED <<ans, old>>
  /\ UNCHANGED <<hold, who, start, log, gone, up, cur, seg, del, w>>
Roll(p) == /\ up[p] /\ seg[p] < Segs /\ pend[p] = {} /\ wait[p] = {} /\ \E g \in G : gs[p][g] = "lead"
           /\ seg' = [seg EXCEPT ![p] = @ + 1] /\ UNCHANGED <<hold, who, start, log, gone, up, gs, num, cur, got, pend, wait, del, ans, w, old>>
Save(p, g) == /\ gs[p][g] = "lead" /\ {e \in pend[p] \cup wait[p] : e.g = g} = {}
              /\ start' = (IF Mine(p, g) THEN [start EXCEPT ![g][num[p][g]] = [ok |-> TRUE, rows |-> got[p][g], refs |-> {}, from |-> seg[p]]] ELSE start) /\ start' # start
              /\ UNCHANGED <<hold, who, log, gone, up, gs, num, cur, got, pend, wait, seg, del, ans, w, old>>
\* a group does not stand on f: its highest hold has begun, and its start names no line in f
Free(g, f) == LET h == IF On("begun") THEN hold[g] ELSE IF Begun(g, MaxH + 1) = {} THEN 0 ELSE Max(Begun(g, MaxH + 1)) IN
              IF h = 0 THEN TRUE ELSE start[g][h].ok /\ f \notin Files(g, h)
Check(q, f) == /\ up[q] /\ del[q] = NoF /\ f \notin gone /\ f[2] <= seg[f[1]]
               /\ IF On("dead") THEN ~up[f[1]] \/ (f[1] = q /\ f[2] < seg[q]) ELSE f[1] # q
               /\ \A g \in G : Free(g, f)
               /\ del' = [del EXCEPT ![q] = f] /\ UNCHANGED <<hold, who, start, log, gone, up, gs, num, cur, got, pend, wait, seg, ans, w, old>>
Del(q) == /\ up[q] /\ del[q] # NoF /\ gone' = gone \cup {del[q]} /\ del' = [del EXCEPT ![q] = NoF]
          /\ UNCHANGED <<hold, who, start, log, up, gs, num, cur, got, pend, wait, seg, ans, w, old>>
Kill(p) == /\ up[p] /\ up' = [up EXCEPT ![p] = FALSE] /\ gs' = [gs EXCEPT ![p] = [g \in G |-> "dead"]] /\ num' = [num EXCEPT ![p] = [g \in G |-> 0]]
           /\ cur' = [cur EXCEPT ![p] = [g \in G |-> NoC]] /\ got' = [got EXCEPT ![p] = [g \in G |-> {}]] /\ pend' = [pend EXCEPT ![p] = {}] /\ wait' = [wait EXCEPT ![p] = {}]
           /\ del' = [del EXCEPT ![p] = NoF] /\ UNCHANGED <<hold, who, start, log, gone, seg, ans, w, old>>
\* a person deletes data/ while servers are up: its files are gone, its answered writes are given up on purpose
\* the lives that had a log file open: it has no name now, so what they write there is lost
Lives == {p \in P : ~up[p] \/ seg[p] > 1 \/ (\E g \in G : gs[p][g] # "out" \/ \E n \in H : who[g][n] = p) \/ \E e \in log : e.f[1] = p}
Wipe == /\ wiped = {"no"} /\ wiped' = Lives /\ hold' = [g \in G |-> 0] /\ who' = [g \in G |-> [n \in H |-> "none"]] /\ start' = [g \in G |-> [n \in H |-> None]]
        /\ gone' = gone \cup {f \in F : f[1] \in Lives /\ f[2] <= seg[f[1]]} /\ ans' = [g \in G |-> {}] /\ UNCHANGED <<log, up, gs, num, cur, got, pend, wait, seg, del, w, old>>
Next == Wipe \/ (UNCHANGED wiped /\ \E p \in P : \/ Flush(p) \/ Roll(p) \/ Del(p) \/ Kill(p) \/ \E f \in F : Check(p, f)
                     \/ \E g \in G : Take(p, g) \/ ReadS(p, g) \/ ReadF(p, g) \/ Begin(p, g) \/ Write(p, g) \/ Look(p, g) \/ Save(p, g))
Spec == Init /\ [][Next]_vars
Sym == Permutations(P) \cup Permutations(G)
\* whoever takes a group next finds every answered write
Kept == \A g \in G : LET b == Begun(g, MaxH + 1) IN
          ans[g] \subseteq (IF b = {} THEN {} ELSE start[g][Max(b)].rows \cup Ws({e \in Lines(g, Max(b)) : e.f \notin gone}))
NotStale == ~old
\* reached: a file was deleted, both groups have answered writes, and a group has been taken twice
Reach == ~(gone # {} /\ (\A g \in G : ans[g] # {}) /\ \E g \in G : hold[g] = MaxH /\ start[g][MaxH].ok)
=============================================================================
