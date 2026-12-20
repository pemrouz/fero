------------------------------- MODULE Props -------------------------------
(***************************************************************************)
(* The second toy of mutants.py's self test: the forms a broken property  *)
(* takes. x leads and y follows one step behind, up to K; then both go    *)
(* back to 0. Each step that moves x flips the bit t. At each wrap f[1]   *)
(* keeps t and f[2] flips. On the big bound (K = 2) Skip may move both    *)
(* at once from 0. Peek is a later slice's step: t is only ever 0 or 1    *)
(* here, so it never runs. What the tool must find on each line is in     *)
(* expected.json, written before the tool first ran on this file.         *)
(***************************************************************************)
EXTENDS Naturals

CONSTANT K
VARIABLES x, y, t, f
vars == <<x, y, t, f>>

Upd(old, new) == new

Init == x = 0 /\ y = 0 /\ t = 0 /\ f = <<0, 0>>

\* MUTATE-BEGIN

Lead ==
  /\ x = y
  /\ x < K
  /\ x' = x + 1
  /\ t' = 1 - t
  /\ UNCHANGED <<y, f>>

Follow ==
  /\ y + 1 = x
  /\ y' = y + 1
  /\ UNCHANGED <<x, t, f>>

Wrap ==
  /\ y = K
  /\ x' = 0
  /\ y' = 0
  /\ t' = 1 - t
  /\ f' = [f EXCEPT ![1] = Upd(@, t), ![2] = Upd(@, 1 - @)]

Skip ==
  /\ x + 1 < K
  /\ x' = x + 1
  /\ y' = y + 1
  /\ t' = 1 - t
  /\ UNCHANGED f

Peek ==
  /\ t > 1
  /\ t' \in 0..40                                        \* later: slice 9
  /\ UNCHANGED <<x, y, f>>

\* MUTATE-END

Next == Lead \/ Follow \/ Wrap \/ Skip \/ Peek

Spec == Init /\ [][Next]_vars /\ WF_vars(Next)

\* The properties. Both is one property with two parts, a state part and a
\* step part. TLC names each part by its place in this file.
Both == [](x <= K) /\ [][x' = 0 => y' = 0 /\ f[2]' # f[2]]_<<x, y>>
Moves == [][t' # t]_x
Live == []<>(x = K)
=============================================================================
