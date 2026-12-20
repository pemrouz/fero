------------------------------- MODULE Toy -------------------------------
(***************************************************************************)
(* The toy model of mutants.py's self test. Two processes share a lock    *)
(* with one place: held counts its holders. A holder does one unit of    *)
(* work, logs it with the bin it went to (the two bins are used in        *)
(* turn), and lets the lock go. Beside it is a stock of units that anyone *)
(* may fill or take from, keeping one unit in reserve. What the tool must *)
(* find on each line is in expected.json, written before the tool first   *)
(* ran on this file.                                                       *)
(***************************************************************************)
EXTENDS Naturals, Sequences, FiniteSets

CONSTANTS Max, Cap
VARIABLES held, pc, done, log, bin, n
vars == <<held, pc, done, log, bin, n>>

Procs == {1, 2}
Bins == <<"a", "b">>

\* An update the tool may drop: Upd(old, new) is new; its mutant keeps old.
Upd(old, new) == new

Init ==
  /\ held = 0
  /\ pc = [p \in Procs |-> "idle"]
  /\ done = 0
  /\ log = <<>>
  /\ bin = 1
  /\ n = 0

\* MUTATE-BEGIN

Acquire(p) ==
  /\ pc[p] = "idle"
  /\ held < 1
  /\ done < Max                                          \* env
  /\ held' = held + 1
  /\ pc' = [pc EXCEPT ![p] = "cs"]
  /\ UNCHANGED <<done, log, bin, n>>

Work(p) ==
  /\ pc[p] = "cs"
  /\ done' = IF done < Max THEN done + 1 ELSE Max
  /\ log' = log \o <<"start", Bins[bin]>>
  /\ pc' = [pc EXCEPT ![p] = Upd(@, "out")]
  /\ UNCHANGED <<held, bin, n>>

Release(p) ==
  /\ pc[p] = "out"
  /\ log[Len(log) - 1] = "start"
  /\ held' = held - 1
  /\ bin' = IF bin < 2 THEN bin + 1 ELSE 1
  /\ pc' = [pc EXCEPT ![p] = "idle"]
  /\ UNCHANGED <<done, log, n>>

Fill ==
  /\ n < Cap
  /\ n' = n + 1
  /\ UNCHANGED <<held, pc, done, log, bin>>

Take ==
  /\ n > 1
  /\ done >= 1                                           \* later: slice 3
  /\ n' = n - 1
  /\ UNCHANGED <<held, pc, done, log, bin>>

\* MUTATE-END

Next ==
  \/ \E p \in Procs : Acquire(p) \/ Work(p) \/ Release(p)
  \/ Fill
  \/ Take

Spec == Init /\ [][Next]_vars

\* The properties, in the order the cfgs check them.
Mutex == \A p, q \in Procs : p # q => pc[p] = "idle" \/ pc[q] = "idle"
Held == held = Cardinality({p \in Procs : pc[p] # "idle"})
LogOk == /\ Len(log) = 2 * done
         /\ \A i \in 1..done : log[2 * i - 1] = "start"
InTurn == \A i \in 1..(done - 1) : log[2 * i] # log[2 * i + 2]
Stock == n >= 0
=============================================================================
