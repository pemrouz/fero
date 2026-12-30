-------------------------------- MODULE Wipe --------------------------------
(* One folder of one copy of one group. A process takes it at any moment,   *)
(* also from one that is alive or hung: nothing here asks who is alive.     *)
(* Every step may wait for ever (a hung process), or never come (a kill).   *)
(*   take   make the file hold-n, n one above the highest (exclusive)       *)
(*   read   the newest log that is begun: what it lists, and all it has now *)
(*   begin  make log-n whole (part file, rename): what was read, as a list  *)
(*   write  append to log-n and flush                                       *)
(*   look   is n still the highest hold? only then answer                   *)
EXTENDS Naturals, Sequences, FiniteSets, TLC
CONSTANTS P, MaxHold, MaxWrite, MaxLife, Off
VARIABLES hold, log, pc, n, got, w, ans, old, life, mine  \* life: which data/ this is; mine: the one a process took in
vars == <<hold, log, pc, n, got, w, ans, old, life, mine>>
On(r) == r \notin Off
H == 1..MaxHold
None == [ok |-> FALSE, base |-> {}, own |-> {}]
Init == /\ hold = 0 /\ log = [h \in H |-> None] /\ pc = [p \in P |-> "out"] /\ n = [p \in P |-> 0]
        /\ got = [p \in P |-> {}] /\ w = 0 /\ ans = {} /\ old = FALSE /\ life = 1 /\ mine = [p \in P |-> 0]
Max(S) == CHOOSE i \in S : \A j \in S : j <= i
Take(p) == /\ pc[p] = "out" /\ hold < MaxHold /\ hold' = hold + 1 /\ n' = [n EXCEPT ![p] = hold + 1]
           /\ pc' = [pc EXCEPT ![p] = "read"] /\ mine' = [mine EXCEPT ![p] = life] /\ UNCHANGED <<log, got, w, ans, old, life>>
Newest(p) == LET b == {h \in H : h < n[p] /\ log[h].ok} IN IF b = {} THEN {} ELSE log[Max(b)].base \cup log[Max(b)].own
Read(p) == /\ pc[p] = "read" /\ got' = [got EXCEPT ![p] = Newest(p)] /\ pc' = [pc EXCEPT ![p] = "begin"] /\ UNCHANGED <<hold, log, n, w, ans, old, life, mine>>
Begin(p) == /\ pc[p] = "begin" /\ log' = (IF mine[p] = life THEN [log EXCEPT ![n[p]] = [ok |-> TRUE, base |-> got[p], own |-> {}]] ELSE log)
            /\ pc' = [pc EXCEPT ![p] = "lead"] /\ UNCHANGED <<hold, n, got, w, ans, old, life, mine>>
Write(p) == /\ pc[p] = "lead" /\ w < MaxWrite /\ w' = w + 1
            /\ log' = (IF mine[p] = life THEN [log EXCEPT ![n[p]].own = @ \cup {w + 1}] ELSE log) /\ got' = [got EXCEPT ![p] = @ \cup {w + 1}]
            /\ pc' = [pc EXCEPT ![p] = "look"] /\ UNCHANGED <<hold, n, ans, old, life, mine>>
\* an answer: this write is safe, and the rows this server shows are the newest
Look(p) == /\ pc[p] = "look" /\ IF hold = n[p] /\ (On("word") => mine[p] = life)
                THEN /\ old' = (old \/ ~(ans \subseteq got[p])) /\ ans' = ans \cup got[p] /\ pc' = [pc EXCEPT ![p] = "lead"] /\ UNCHANGED <<n, got>>
                ELSE pc' = [pc EXCEPT ![p] = "out"] /\ n' = [n EXCEPT ![p] = 0] /\ got' = [got EXCEPT ![p] = {}] /\ UNCHANGED <<ans, old>>
           /\ UNCHANGED <<hold, log, w, life, mine>>
Kill(p) == /\ pc[p] # "out" /\ pc' = [pc EXCEPT ![p] = "out"] /\ n' = [n EXCEPT ![p] = 0] /\ got' = [got EXCEPT ![p] = {}] /\ UNCHANGED <<hold, log, w, ans, old, life, mine>>
\* a person deletes data/ while servers are up
Wipe == /\ life < MaxLife /\ life' = life + 1 /\ hold' = 0 /\ log' = [h \in H |-> None] /\ ans' = {} /\ UNCHANGED <<pc, n, got, w, old, mine>>
Next == \E p \in P : Take(p) \/ Read(p) \/ Begin(p) \/ Write(p) \/ Look(p) \/ Kill(p)
        \/ Wipe
Spec == Init /\ [][Next]_vars
Sym == Permutations(P)
\* whoever takes the folder next finds every answered write
Kept == LET b == {h \in H : log[h].ok} IN ans \subseteq (IF b = {} THEN {} ELSE log[Max(b)].base \cup log[Max(b)].own)
NotStale == ~old
Reach == ~(Cardinality(ans) = MaxWrite /\ hold = MaxHold)
=============================================================================
