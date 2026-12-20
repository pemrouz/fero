------------------------------ MODULE Squeeze ------------------------------
(***************************************************************************)
(* The third model of mutants.py's self test: a counter with three        *)
(* guards. The self test runs its ablation with HEAVY set to squeeze.py,  *)
(* which makes TLC fail on the drop of each guard: the JVM cannot start,  *)
(* TLC runs out of memory, and a run takes longer than the time limit.    *)
(* What the tool must find is in expected.json, written before the tool   *)
(* first ran on this file.                                                 *)
(***************************************************************************)
EXTENDS Naturals

VARIABLE n

Init == n = 0

\* MUTATE-BEGIN

Up ==
  /\ n < 2
  /\ n < 3
  /\ n < 4
  /\ n' = n + 1

\* MUTATE-END

Spec == Init /\ [][Up]_n

Small == n <= 2
=============================================================================
