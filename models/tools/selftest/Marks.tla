------------------------------- MODULE Marks -------------------------------
(***************************************************************************)
(* The self test's reading check: how mutants.py reads the marks on forms *)
(* the toy does not hold. It is never model checked; each mutant the tool *)
(* makes from it only has to parse. What the tool must read is in         *)
(* marks.json, written before the tool first read this file.              *)
(***************************************************************************)
EXTENDS Naturals, Sequences

CONSTANT N
VARIABLES f, s, x, y

Upd(old, new) == new

Init == f = [i \in 1..2 |-> 0] /\ s = <<>> /\ x = 0 /\ y = 0
Send(v) == x' = v /\ UNCHANGED <<f, s, y>>
\* MUTATE-BEGIN

Small(v) == v < 3
Twice(v) == 2 * v                                         \* env

Bump(i) ==
  LET Go(v) == x' = v /\ y' = y
  IN /\ i \in DOMAIN f
     /\ f[i] =< N
     /\ \/ /\ x \leq 3
           /\ y > 0
        \/ y = 0
     /\ "a<b" # "/\\ c"                       \* a string: no flip, no bullet
     (* /\ x < 1, in a comment: no site *)
     /\ f' = [f EXCEPT ![i] = Upd(@, @ + 1), ![3 - i] = 0]
     /\ Go(1)

Push ==
  /\ Len(s) < N                                           \* env
  /\ s' = s \o <<x, y, x>>
  /\ x' \in {0, 1}
  /\ y' = IF x < 2 THEN y ELSE 0
  /\ UNCHANGED f

Pull == /\ s # <<>>
        /\ Len(s) >= 2                                    \* later: slice 9
        /\ s' = Tail(s)
        /\ x' = Head(s)
        /\ y' = y
        /\ f' = f

Turn ==
  /\ IF /\ x > 0
        /\ y > 0
     THEN x' = 0
     ELSE x' = 1
  /\ \E v \in {0, 1} : y' = v
  /\ UNCHANGED <<f, s>>

OneLine == /\ x' = x + 1 /\ UNCHANGED <<f, s, y>>

NoBullets == y = 0 /\ x' = 5 /\ UNCHANGED <<f, s, y>>

Out ==
  /\ x > 2
  /\ Send(1)

Cond ==
  /\ IF x = 0 THEN y' = 1 ELSE y' = 2
  /\ UNCHANGED <<f, s, x>>

Pick ==
  /\ CASE y > 0 -> x' = 0
       [] OTHER -> x' = 1
  /\ UNCHANGED <<f, s, y>>

Nest ==
  /\ /\ x > 1
     /\ y > 1
  /\ f' = [f EXCEPT ![1] = Upd(@, 0), ![2] = Upd(@, 1)]
  /\ UNCHANGED <<s, x, y>>

\* MUTATE-END

Next == (\E i \in 1..2 : Bump(i)) \/ Push \/ Pull \/ Turn \/ OneLine \/ NoBullets
        \/ Out \/ Cond \/ Pick \/ Nest
=============================================================================
