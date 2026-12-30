-------------------------------- MODULE Take --------------------------------
(* One folder of one copy of one group. A process takes it at any moment,   *)
(* also from one that is alive or hung: nothing here asks who is alive.     *)
(* Every step may wait for ever (a hung process), or never come (a kill).   *)
(*   take   make the file hold-n, n one above the highest (exclusive)       *)
(*   read   the newest log that is begun: what it lists, and all it has now *)
(*   begin  make log-n whole (part file, rename): what was read, as a list  *)
(*   write  append to log-n and flush                                       *)
(*   look   is n still the highest hold? only then answer                   *)
EXTENDS Naturals, Sequences, FiniteSets, TLC
CONSTANTS P, MaxHold, MaxWrite, Off
VARIABLES hold, log, pc, n, got, w, ans, old
vars == <<hold, log, pc, n, got, w, ans, old>>
On(r) == r \notin Off
H == 1..MaxHold
None == [ok |-> FALSE, base |-> {}, own |-> {}]
Init == /\ hold = 0 /\ log = [h \in H |-> None] /\ pc = [p \in P |-> "out"] /\ n = [p \in P |-> 0]
        /\ got = [p \in P |-> {}] /\ w = 0 /\ ans = {} /\ old = FALSE
Max(S) == CHOOSE i \in S : \A j \in S : j <= i
Take(p) == /\ pc[p] = "out" /\ hold < MaxHold /\ hold' = hold + 1 /\ n' = [n EXCEPT ![p] = hold + 1]
           /\ pc' = [pc EXCEPT ![p] = "read"] /\ UNCHANGED <<log, got, w, ans, old>>
Newest(p) == LET b == {h \in H : h < n[p] /\ log[h].ok} IN IF b = {} THEN {} ELSE log[Max(b)].base \cup log[Max(b)].own
Read(p) == /\ pc[p] = "read" /\ got' = [got EXCEPT ![p] = Newest(p)] /\ pc' = [pc EXCEPT ![p] = "begin"] /\ UNCHANGED <<hold, log, n, w, ans, old>>
Begin(p) == /\ pc[p] = "begin" /\ log' = [log EXCEPT ![n[p]] = [ok |-> TRUE, base |-> got[p], own |-> {}]]
            /\ pc' = [pc EXCEPT ![p] = "lead"] /\ UNCHANGED <<hold, n, got, w, ans, old>>
Write(p) == /\ pc[p] = "lead" /\ w < MaxWrite /\ w' = w + 1
            /\ log' = [log EXCEPT ![n[p]].own = @ \cup {w + 1}] /\ got' = [got EXCEPT ![p] = @ \cup {w + 1}]
            /\ pc' = [pc EXCEPT ![p] = "look"] /\ UNCHANGED <<hold, n, ans, old>>
\* an answer: this write is safe, and the rows this server shows are the newest
Look(p) == /\ pc[p] = "look" /\ IF hold = n[p] \/ ~On("look")
                THEN /\ old' = (old \/ ~(ans \subseteq got[p])) /\ ans' = ans \cup got[p] /\ pc' = [pc EXCEPT ![p] = "lead"] /\ UNCHANGED <<n, got>>
                ELSE pc' = [pc EXCEPT ![p] = "out"] /\ n' = [n EXCEPT ![p] = 0] /\ got' = [got EXCEPT ![p] = {}] /\ UNCHANGED <<ans, old>>
           /\ UNCHANGED <<hold, log, w>>
Kill(p) == /\ pc[p] # "out" /\ pc' = [pc EXCEPT ![p] = "out"] /\ n' = [n EXCEPT ![p] = 0] /\ got' = [got EXCEPT ![p] = {}] /\ UNCHANGED <<hold, log, w, ans, old>>
\* the wrong way: read first, then take
Early(p) == /\ ~On("order") /\ pc[p] = "out" /\ got' = [got EXCEPT ![p] = LET b == {h \in H : log[h].ok} IN IF b = {} THEN {} ELSE log[Max(b)].base \cup log[Max(b)].own]
            /\ pc' = [pc EXCEPT ![p] = "early"] /\ UNCHANGED <<hold, log, n, w, ans, old>>
Early2(p) == /\ pc[p] = "early" /\ hold < MaxHold /\ hold' = hold + 1 /\ n' = [n EXCEPT ![p] = hold + 1] /\ pc' = [pc EXCEPT ![p] = "begin"] /\ UNCHANGED <<log, got, w, ans, old>>
Next == \E p \in P : Take(p) \/ Read(p) \/ Begin(p) \/ Write(p) \/ Look(p) \/ Kill(p) \/ Early(p) \/ Early2(p)
Spec == Init /\ [][Next]_vars
Sym == Permutations(P)
\* whoever takes the folder next finds every answered write
Kept == LET b == {h \in H : log[h].ok} IN ans \subseteq (IF b = {} THEN {} ELSE log[Max(b)].base \cup log[Max(b)].own)
NotStale == ~old
Reach == ~(Cardinality(ans) = MaxWrite /\ hold = MaxHold)
=============================================================================
