------------------------------- MODULE Follow ------------------------------
(* One computer, one group: a server that waits for the group reads its holder's folder and lines as *)
(* they grow (spec/DISK.md D4), and applies what it read once a look says the hold it read of is     *)
(* still the highest. A line is in the page cache from the write on, so another process reads it     *)
(* before its flush, and a killed holder's stays.                                                    *)
(*   Take    hold n + 1             ReadS   the newest start below my number                         *)
(*   ReadF   its lines so far       Begin   my own start, naming every line I read                   *)
(*   Stand   is my number still the highest? then it leads                                           *)
(*   Write   a line into the cache  Look    after a flush: is my number the highest? then answered   *)
(*   FStart  the newest start       FRead   its lines so far, past those I have                      *)
(*   FLook   is it still the highest hold? then applied, else begin again                            *)
EXTENDS Naturals, FiniteSets, TLC
CONSTANTS P, MaxH, MaxW, Off
VARIABLES hold, who, start, log, up, gs, num, cur, wait, ans, w, fs, fcur, seen, over
vars == <<hold, who, start, log, up, gs, num, cur, wait, ans, w, fs, fcur, seen, over>>
On(r) == r \notin Off
H == 1..MaxH
None == [ok |-> FALSE, refs |-> {}]
NoC == [n |-> 0, refs |-> {}]
Max(S) == CHOOSE i \in S : \A j \in S : j <= i
Begun(below) == {n \in H : n < below /\ start[n].ok}
Own(n) == {e \in log : e.n = n}
Lines(n) == start[n].refs \cup Own(n)
Init == /\ hold = 0 /\ who = [n \in H |-> "none"] /\ start = [n \in H |-> None] /\ log = {} /\ up = [p \in P |-> TRUE]
        /\ gs = [p \in P |-> "out"] /\ num = [p \in P |-> 0] /\ cur = [p \in P |-> NoC] /\ wait = [p \in P |-> {}]
        /\ ans = {} /\ w = 0 /\ fs = [p \in P |-> "idle"] /\ fcur = [p \in P |-> NoC] /\ seen = [p \in P |-> {}] /\ over = FALSE
\* taken at any moment, also from one alive or hung; the follower's own reading ends with it
Take(p) == /\ up[p] /\ gs[p] = "out" /\ hold < MaxH /\ hold' = hold + 1 /\ who' = [who EXCEPT ![hold + 1] = p] /\ num' = [num EXCEPT ![p] = hold + 1]
           /\ gs' = [gs EXCEPT ![p] = "read"] /\ fs' = [fs EXCEPT ![p] = "idle"] /\ fcur' = [fcur EXCEPT ![p] = NoC]
           /\ UNCHANGED <<start, log, up, cur, wait, ans, w, seen, over>>
ReadS(p) == /\ gs[p] = "read" /\ gs' = [gs EXCEPT ![p] = "files"]
            /\ cur' = [cur EXCEPT ![p] = LET b == Begun(num[p]) IN IF b = {} THEN NoC ELSE [n |-> Max(b), refs |-> start[Max(b)].refs]]
            /\ UNCHANGED <<hold, who, start, log, up, num, wait, ans, w, fs, fcur, seen, over>>
ReadF(p) == /\ gs[p] = "files" /\ gs' = [gs EXCEPT ![p] = "begin"]
            /\ cur' = [cur EXCEPT ![p].refs = @ \cup {e \in log : e.n = cur[p].n}]
            /\ UNCHANGED <<hold, who, start, log, up, num, wait, ans, w, fs, fcur, seen, over>>
Begin(p) == /\ gs[p] = "begin" /\ start' = [start EXCEPT ![num[p]] = [ok |-> TRUE, refs |-> cur[p].refs]] /\ gs' = [gs EXCEPT ![p] = "stand"]
            /\ UNCHANGED <<hold, who, log, up, num, cur, wait, ans, w, fs, fcur, seen, over>>
\* the take's last look, before the kernel has a row of what it read
\* over: a taker had applied a line its own read did not find, or missed one below a line it had
Stand(p) == /\ gs[p] = "stand" /\ cur' = [cur EXCEPT ![p] = NoC]
            /\ IF hold = num[p] \/ ~On("stand")
               THEN /\ gs' = [gs EXCEPT ![p] = "lead"] /\ seen' = [seen EXCEPT ![p] = cur[p].refs] /\ UNCHANGED num
                    /\ over' = (over \/ ~(seen[p] \subseteq cur[p].refs) \/ \E x \in seen[p], y \in cur[p].refs : y.w < x.w /\ y \notin seen[p])
               ELSE gs' = [gs EXCEPT ![p] = "out"] /\ num' = [num EXCEPT ![p] = 0] /\ UNCHANGED <<seen, over>>
            /\ UNCHANGED <<hold, who, start, log, up, wait, ans, w, fs, fcur>>
Write(p) == /\ gs[p] = "lead" /\ w < MaxW /\ w' = w + 1 /\ LET e == [n |-> num[p], w |-> w + 1] IN log' = log \cup {e} /\ wait' = [wait EXCEPT ![p] = @ \cup {e}]
            /\ UNCHANGED <<hold, who, start, up, gs, num, cur, ans, fs, fcur, seen, over>>
Look(p) == /\ wait[p] # {} /\ wait' = [wait EXCEPT ![p] = {}]
           /\ IF hold = num[p] THEN ans' = ans \cup wait[p] /\ seen' = [seen EXCEPT ![p] = @ \cup wait[p]] /\ UNCHANGED <<gs, num>>
              ELSE gs' = [gs EXCEPT ![p] = "out"] /\ num' = [num EXCEPT ![p] = 0] /\ UNCHANGED <<ans, seen>>
           /\ UNCHANGED <<hold, who, start, log, up, cur, w, fs, fcur, over>>
FStart(p) == /\ up[p] /\ gs[p] = "out" /\ fs[p] = "idle" /\ Begun(MaxH + 1) # {} /\ fs' = [fs EXCEPT ![p] = "read"]
             /\ fcur' = [fcur EXCEPT ![p] = LET n == Max(Begun(MaxH + 1)) IN [n |-> n, refs |-> start[n].refs]]
             /\ UNCHANGED <<hold, who, start, log, up, gs, num, cur, wait, ans, w, seen, over>>
FRead(p) == /\ fs[p] = "read" /\ fs' = [fs EXCEPT ![p] = "look"] /\ fcur' = [fcur EXCEPT ![p].refs = @ \cup {e \in log : e.n = fcur[p].n}]
            /\ UNCHANGED <<hold, who, start, log, up, gs, num, cur, wait, ans, w, seen, over>>
FLook(p) == /\ fs[p] = "look" /\ gs[p] = "out"
            /\ IF hold = fcur[p].n \/ ~On("look") THEN seen' = [seen EXCEPT ![p] = @ \cup fcur[p].refs] /\ fs' = [fs EXCEPT ![p] = "read"] /\ UNCHANGED fcur
               ELSE fs' = [fs EXCEPT ![p] = "idle"] /\ fcur' = [fcur EXCEPT ![p] = NoC] /\ UNCHANGED seen
            /\ UNCHANGED <<hold, who, start, log, up, gs, num, cur, wait, ans, w, over>>
Kill(p) == /\ up[p] /\ up' = [up EXCEPT ![p] = FALSE] /\ gs' = [gs EXCEPT ![p] = "dead"] /\ num' = [num EXCEPT ![p] = 0] /\ cur' = [cur EXCEPT ![p] = NoC]
           /\ wait' = [wait EXCEPT ![p] = {}] /\ fs' = [fs EXCEPT ![p] = "idle"] /\ fcur' = [fcur EXCEPT ![p] = NoC] /\ seen' = [seen EXCEPT ![p] = {}]
           /\ UNCHANGED <<hold, who, start, log, ans, w, over>>
Next == \E p \in P : Take(p) \/ ReadS(p) \/ ReadF(p) \/ Begin(p) \/ Stand(p) \/ Write(p) \/ Look(p) \/ FStart(p) \/ FRead(p) \/ FLook(p) \/ Kill(p)
Spec == Init /\ [][Next]_vars
Sym == Permutations(P)
\* what a follower that is not taking has applied is in the log every later holder stands on, with nothing missed below it
Sound == \A p \in P : (up[p] /\ gs[p] = "out" /\ seen[p] # {}) => LET b == Begun(MaxH + 1) IN
          /\ seen[p] \subseteq Lines(Max(b))
          /\ \A x \in seen[p], y \in Lines(Max(b)) : y.w < x.w => y \in seen[p]
Warm == ~over
Kept == ans \subseteq (IF Begun(MaxH + 1) = {} THEN {} ELSE Lines(Max(Begun(MaxH + 1))))
Reach == ~(\E p \in P : up[p] /\ gs[p] = "lead" /\ num[p] = MaxH /\ seen[p] # {} /\ Cardinality(ans) >= 2)
=============================================================================
