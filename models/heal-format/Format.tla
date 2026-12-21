------------------------------- MODULE Format -------------------------------
(***************************************************************************)
(* A format raise with a copy down: spec/HEAL.md 2.14 ("Settings",         *)
(* "Versions", "Fold version", "A roll") and 5.2 item 10; NOTES 40,        *)
(* slice 2.                                                                *)
(*                                                                         *)
(* Three machines hold every group of one resource. Machine D is the copy  *)
(* that goes down: it may come back on the old build or the new one, at    *)
(* any time. The others are rolled onto the new build. An alter first      *)
(* adds the new build's code hash to the settings record; each group takes *)
(* it up by an entry in its own log, and the alter is answered once every  *)
(* group has. Once a roll runs, the home group's leader raises the         *)
(* resource's version by a home log entry, and each group's leader raises  *)
(* its fold version by an entry in its own log, each only once the copies  *)
(* are counted able. Each copy folds each committed entry under the fold   *)
(* version in force at its index, and stops before one it cannot run. A    *)
(* leader judges a write only if it can run the fold version at its log    *)
(* end and speak the resource version.  With "rtake", each other group     *)
(* takes a raised resource version up by an entry in its own log, and a    *)
(* leader that cannot run or speak what its logs name steps down.          *)
(*                                                                         *)
(* Raft is cut down to one log a group, a prefix of it on each copy, a     *)
(* commit at what a majority holds, and an election won with a majority    *)
(* of the copies that are up and hold no more (README, "The world").       *)
(*                                                                         *)
(* Lines marked "@rule <id>" hold a ledger rule; "line:" names a line     *)
(* that is part of how a rule is carried out. Count picks how the raise   *)
(* counts a copy; Fix names the fixes a variant turns on (README, "What   *)
(* the model found").                                                     *)
(***************************************************************************)
EXTENDS Naturals, Sequences, FiniteSets

CONSTANTS
  NG,        \* the groups: 1 (the home group alone) or 2 (and one more)
  Count,     \* how a raise counts the copies: "live", "last" or "now"
  Fix,       \* the fixes on: "stand", "vote", "peerset", "rtake"
  From,      \* where a run starts: "start", "rolled" or "raised" (Init)
  Lead,      \* the machine that leads every group at the start
  Alter,     \* TRUE: the alter that adds build 2's hash is made in the run
  Raise,     \* the raises the roll makes: "rv" (the resource's), "fv" (fold)
  Differs,   \* TRUE: the new build folds version 1 differently
  MaxStop,   \* stops of machines 1 and 2, together (a roll's stop is one)
  MaxDown,   \* stops of machine D
  MaxW       \* client writes, over all groups

N == 3
M == 1..N
D == 3
Grp == 0..(NG - 1)
Home == 0
Vers == 1..2

Max(S) == CHOOSE x \in S : \A y \in S : y <= x
Min2(a, b) == IF a < b THEN a ELSE b

\* An entry: k is its kind, v its number. "fv" names the fold version in
\* force from its index (fold-version.1); "rv" raises the resource's version
\* (home log); "set" is an alter's settings version (home log); "take" is a
\* group taking a settings version up (its own log); "rt" is a group taking
\* a raised resource version up (its own log, with "rtake"); "w" is a
\* client's write. Below a group's first such entry, version 1 is in force: the
\* founding entry, which the model leaves out of the logs.
E(k, v) == [k |-> k, v |-> v]

\* The number of the last entry at or below n whose kind is k, or 1.
Last(L, n, k) ==
  LET S == {i \in 1..n : L[i].k = k}
  IN IF S = {} THEN 1 ELSE L[Max(S)].v
Fv(L, n) == Last(L, n, "fv")
Rv(L, n) == Last(L, n, "rv")
St(L, n) == Last(L, n, "set")
Tk(g, L, n) == IF g = Home THEN St(L, n) ELSE Last(L, n, "take")
\* The resource version a group's own log names: the home log's raise in
\* the home group, a take-up in any other.
Rt(g, L, n) == IF g = Home THEN Rv(L, n) ELSE Last(L, n, "rt")

\* Settings version 1 allows the old build's code hash; version 2, the
\* alter a roll makes first, allows the old and the new (meta-catalog.2).
Allowed(s) == IF s >= 2 THEN {1, 2} ELSE {1}
\* Build 1 runs fold version 1 and speaks resource version 1; build 2 runs
\* and speaks 1 and 2.
CanRun(c, v) == v <= c
Speaks(c, r) == r <= c
\* What build c's fold of an entry under fold version v gives: v, or 0 for
\* a version it cannot run, or 9 when the new build folds version 1
\* differently (Differs; fold-version.7).
FoldRes(c, v) ==
  IF ~CanRun(c, v) THEN 0 ELSE IF Differs /\ c = 2 /\ v = 1 THEN 9 ELSE v

VARIABLES
  up,        \* up[m]: m runs
  code,      \* code[m]: the build m runs, or last ran: 1 old, 2 new
  log,       \* log[g]: group g's log (the leader's copy, its tail included)
  has,       \* has[g][m]: how much of log[g] m holds (not read while m leads)
  cmt,       \* cmt[g]: group g's commit index
  ldr,       \* ldr[g]: g's leader, or 0
  used,      \* used[g][m]: m's fold of g in this life: per index, what it gave
  roll,      \* the operator has started a roll onto build 2
  answered,  \* the alter has been answered
  nstop, ndown, nw,
  gap,       \* ghost: D stopped after the roll began and before the raise
  stale      \* ghost: D opened on build 2 while its own copy lacked the alter

vars == <<up, code, log, has, cmt, ldr, used, roll, answered, nstop, ndown,
          nw, gap, stale>>

\* What m holds of g: a leader holds its whole log.
Has(g, m) == IF ldr[g] = m THEN Len(log[g]) ELSE has[g][m]
\* The committed part of g that m holds.
Known(g, m) == Min2(Has(g, m), cmt[g])
Maj(S) == Cardinality(S) * 2 > N

\* The settings version m's own copy of the home log has committed.
OwnSet(m) == St(log[Home], Known(Home, m))
\* The settings record an open is checked against: as written, the
\* opener's own; with "peerset", the committed one, as a peer's resource
\* check hands it out (home-records.2).
OpenSet(m) == IF "peerset" \in Fix THEN St(log[Home], cmt[Home]) ELSE OwnSet(m)

\* How a raise to v counts the copies, from the builds their HELLOs said (a
\* link is up while both ends run, and a HELLO says the build): "live",
\* every copy that runs; "last", every copy's last word, kept while it is
\* down; "now", every copy, each running now.
Counted(v) ==
  CASE Count = "live" -> \A m \in M : up[m] => CanRun(code[m], v)
    [] Count = "last" -> \A m \in M : CanRun(code[m], v)
    [] OTHER -> \A m \in M : up[m] /\ CanRun(code[m], v)

\* Raft's vote: a copy that is up votes for c if it holds no more.
Ballot(g, c) == {v \in M : up[v] /\ Has(g, v) <= Has(g, c)}
\* With "stand", c stands only if its build can run the fold version and
\* speak the resource versions its own logs name; with "vote", v votes for
\* c only if c's build (its HELLO said it) can run and speak those that v's
\* own logs name. With "rtake", a leader that cannot steps down.
Fits(g, v, c) ==
  /\ CanRun(code[c], Fv(log[g], Has(g, v)))
  /\ Speaks(code[c], Rv(log[Home], Has(Home, v)))
  /\ Speaks(code[c], Rt(g, log[g], Has(g, v)))
StandOK(g, c) == "stand" \notin Fix \/ Fits(g, c, c)
VoteOK(g, v, c) == "vote" \notin Fix \/ Fits(g, v, c)

\* The resource version m goes by when it judges a write in g: what its home
\* copy holds, as written; with "rtake", in a group other than the home
\* group, the version that group's own log has taken up.
RvSeen(g, m) ==
  IF g # Home /\ "rtake" \in Fix THEN Rt(g, log[g], Has(g, m)) ELSE Rv(log[Home], Has(Home, m))

Raised ==
  /\ Rv(log[Home], cmt[Home]) = 2
  /\ "fv" \in Raise => \A g \in Grp : Fv(log[g], cmt[g]) = 2
  /\ "rtake" \in Fix => \A g \in Grp : Rt(g, log[g], cmt[g]) = 2

\* MUTATE-BEGIN

\* The operator's alter that adds build 2's code hash: one home log entry.
\* An alter whose entry a leader change dropped is made again.
AlterAdd ==
  /\ Alter                                                   \* env
  /\ St(log[Home], Len(log[Home])) < 2                       \* env
  /\ ldr[Home] # 0                                           \* env
  /\ log' = [log EXCEPT ![Home] = Append(@, E("set", 2))]    \* @rule meta-catalog.2
  /\ UNCHANGED <<up, code, has, cmt, ldr, used, roll, answered, nstop, ndown, nw, gap, stale>>

\* A group takes a settings version up, by an entry in its own log, once
\* the home log has committed it (as its leader's home copy holds it).
TakeUp(g, s) ==
  /\ g # Home                                                \* env
  /\ ldr[g] # 0                                              \* env
  /\ s <= St(log[Home], Known(Home, ldr[g]))                 \* @rule meta-catalog.5 home-committed
  /\ Tk(g, log[g], Len(log[g])) < s                          \* @rule line:take-once
  /\ log' = [log EXCEPT ![g] = Append(@, E("take", s))]      \* @rule meta-catalog.5 own-entry
  /\ UNCHANGED <<up, code, has, cmt, ldr, used, roll, answered, nstop, ndown, nw, gap, stale>>

\* The alter is answered once its entry has committed in every group.
AnswerAlter ==
  /\ ~answered                                               \* @rule line:answer-once
  /\ \A g \in Grp : Tk(g, log[g], cmt[g]) >= 2               \* @rule meta-catalog.5 answered
  /\ answered' = TRUE                                        \* @rule meta-catalog.5 answers
  /\ UNCHANGED <<up, code, log, has, cmt, ldr, used, roll, nstop, ndown, nw, gap, stale>>

\* With "rtake": a group other than the home group takes a raised resource
\* version up, by an entry in its own log, once its leader's home copy has
\* the raise committed, and only if its leader can speak it.
TakeRv(g, r) ==
  /\ "rtake" \in Fix                                          \* env
  /\ g # Home                                                \* env
  /\ ldr[g] # 0                                              \* env
  /\ r <= Rv(log[Home], Known(Home, ldr[g]))                 \* @rule line:rv-take-after-home
  /\ Rt(g, log[g], Len(log[g])) < r                          \* @rule line:rv-take-once
  /\ Speaks(code[ldr[g]], r)                                 \* @rule line:rv-take-speaks
  /\ log' = [log EXCEPT ![g] = Append(@, E("rt", r))]        \* @rule line:rv-take-up
  /\ UNCHANGED <<up, code, has, cmt, ldr, used, roll, answered, nstop, ndown, nw, gap, stale>>

\* With "rtake": a leader that cannot run or speak what its own logs name
\* steps down (the resource check of cluster-version.3, on itself).
StepDown(g) ==
  /\ "rtake" \in Fix                                          \* env
  /\ ldr[g] # 0                                              \* env
  /\ ~Fits(g, ldr[g], ldr[g])                                \* @rule line:unable-steps-down
  /\ ldr' = [ldr EXCEPT ![g] = 0]                            \* @rule line:unable-steps-down leaves
  /\ has' = [has EXCEPT ![g][ldr[g]] = Len(log[g])]          \* env
  /\ UNCHANGED <<up, code, log, cmt, used, roll, answered, nstop, ndown, nw, gap, stale>>

\* The operator starts a roll onto build 2. A build that would fold a
\* record differently is refused before any copy stops.
RollStart ==
  /\ ~roll                                                   \* env
  /\ ~Differs                                                \* @rule fold-version.7
  /\ roll' = TRUE                                            \* env
  /\ UNCHANGED <<up, code, log, has, cmt, ldr, used, answered, nstop, ndown, nw, gap, stale>>

\* A machine that is down starts again, on a build the world picks: the
\* rolled machines on build 2 once the roll runs, D on build 1 or, once the
\* roll runs, 2. Its open is refused unless the settings record allows the
\* build's code hash.
Start(m, c) ==
  /\ ~up[m]                                                  \* env
  /\ c \in (IF m = D THEN {1} ELSE {code[m]}) \cup (IF roll THEN {2} ELSE {})   \* env
  /\ m # D /\ roll => c = 2                                  \* env
  /\ c \in Allowed(OpenSet(m))                               \* @rule meta-catalog.1
  /\ up' = [up EXCEPT ![m] = TRUE]                           \* env
  /\ code' = [code EXCEPT ![m] = c]                          \* env
  /\ stale' = (stale \/ (m = D /\ c = 2 /\ OwnSet(D) < 2))   \* env
  /\ UNCHANGED <<log, has, cmt, ldr, used, roll, answered, nstop, ndown, nw, gap>>

\* The home group's leader raises the resource's version, by a home log
\* entry, once every copy is counted able to speak it; never lower.
RaiseRv(v) ==
  /\ "rv" \in Raise                                           \* env
  /\ roll                                                    \* env
  /\ ldr[Home] # 0                                           \* env
  /\ v > Rv(log[Home], Len(log[Home]))                       \* @rule cluster-version.5
  /\ Counted(v)                                              \* @rule cluster-version.2
  /\ log' = [log EXCEPT ![Home] = Append(@, E("rv", v))]     \* @rule cluster-version.2 home-entry
  /\ UNCHANGED <<up, code, has, cmt, ldr, used, roll, answered, nstop, ndown, nw, gap, stale>>

\* A group's leader raises its fold version, by an entry in its own log,
\* once every copy is counted able to run it.
RaiseFv(g, v) ==
  /\ "fv" \in Raise                                           \* env
  /\ roll                                                    \* env
  /\ ldr[g] # 0                                              \* env
  /\ v > Fv(log[g], Len(log[g]))                             \* @rule line:fold-version-up
  /\ Counted(v)                                              \* @rule fold-version.6
  /\ log' = [log EXCEPT ![g] = Append(@, E("fv", v))]        \* @rule fold-version.1
  /\ UNCHANGED <<up, code, has, cmt, ldr, used, roll, answered, nstop, ndown, nw, gap, stale>>

\* A copy folds its next committed entry under the fold version in force at
\* that index, and only if its build can run it.
Fold(g, m, v) ==
  /\ up[m]                                                   \* env
  /\ Len(used[g][m]) < Known(g, m)                           \* @rule fold-all.1
  /\ v = Fv(log[g], Len(used[g][m]) + 1)                     \* @rule fold-version.4
  /\ CanRun(code[m], v)                                      \* @rule fold-version.5
  /\ used' = [used EXCEPT ![g][m] = Append(@, FoldRes(code[m], v))]   \* @rule fold-all.1 applies
  /\ UNCHANGED <<up, code, log, has, cmt, ldr, roll, answered, nstop, ndown, nw, gap, stale>>

\* A client's write, judged by g's leader: only if the leader can run the
\* fold version at its log end and speak the resource version it goes by.
Write(g) ==
  /\ nw < MaxW                                               \* env
  /\ ldr[g] # 0                                              \* env
  /\ CanRun(code[ldr[g]], Fv(log[g], Len(log[g])))           \* @rule fold-version.5 judges
  /\ Speaks(code[ldr[g]], RvSeen(g, ldr[g]))                 \* @rule cluster-version.3 judges
  /\ log' = [log EXCEPT ![g] = Append(@, E("w", 0))]         \* env
  /\ nw' = nw + 1                                            \* env
  /\ UNCHANGED <<up, code, has, cmt, ldr, used, roll, answered, nstop, ndown, gap, stale>>

\* An election in a group with no leader: c wins with a majority of the
\* copies that are up and hold no more than it (Raft). With "stand", a copy
\* that cannot run or speak what its own logs name does not stand; with
\* "vote", each voter also checks c's build against its own logs.
Elect(g, c) ==
  /\ ldr[g] = 0                                              \* env
  /\ up[c]                                                   \* env
  /\ Maj(Ballot(g, c))                                       \* env
  /\ StandOK(g, c)                                           \* @rule line:unable-does-not-stand
  /\ Maj({v \in Ballot(g, c) : VoteOK(g, v, c)})             \* @rule line:vote-checks-versions
  /\ ldr' = [ldr EXCEPT ![g] = c]                            \* env
  /\ log' = [log EXCEPT ![g] = SubSeq(@, 1, has[g][c])]      \* env
  /\ has' = [has EXCEPT ![g] = [v \in M |-> Min2(@[v], has[g][c])]]   \* env
  /\ UNCHANGED <<up, code, cmt, used, roll, answered, nstop, ndown, nw, gap, stale>>

\* MUTATE-END

(***************************************************************************)
(* Raft's copying and the world (not mutated).                             *)
(***************************************************************************)

\* The highest index a majority holds, given h for the followers.
CommitIdx(g, h) ==
  Max({cmt[g]} \cup {k \in 1..Len(log[g]) :
        Maj({v \in M : (IF ldr[g] = v THEN Len(log[g]) ELSE h[g][v]) >= k})})

\* g's leader sends its log to m, which takes it whole; the commit moves.
Copy(g, m) ==
  /\ ldr[g] # 0
  /\ up[m]
  /\ m # ldr[g]
  /\ has[g][m] < Len(log[g])
  /\ has' = [has EXCEPT ![g][m] = Len(log[g])]
  /\ cmt' = [cmt EXCEPT ![g] = CommitIdx(g, has')]
  /\ UNCHANGED <<up, code, log, ldr, used, roll, answered, nstop, ndown, nw, gap, stale>>

\* A machine stops: a crash, or a roll's stop. Its disk stays; its fold
\* (in memory) goes, to be made again from its log when it starts; the
\* groups it led have no leader.
Crash(m) ==
  /\ up[m]
  /\ IF m = D THEN ndown < MaxDown ELSE nstop < MaxStop
  /\ up' = [up EXCEPT ![m] = FALSE]
  /\ used' = [g \in Grp |-> [used[g] EXCEPT ![m] = <<>>]]
  /\ has' = [g \in Grp |-> IF ldr[g] = m THEN [has[g] EXCEPT ![m] = Len(log[g])] ELSE has[g]]
  /\ ldr' = [g \in Grp |-> IF ldr[g] = m THEN 0 ELSE ldr[g]]
  /\ ndown' = IF m = D THEN ndown + 1 ELSE ndown
  /\ nstop' = IF m = D THEN nstop ELSE nstop + 1
  /\ gap' = (gap \/ (m = D /\ roll /\ ~Raised))
  /\ UNCHANGED <<code, log, cmt, roll, answered, nw, stale>>

\* Where a run starts. "start": every machine on build 1, the logs at their
\* founding; without Alter, the alter is made and answered before the run.
\* "rolled": the alter is answered and every machine runs build 2, nothing
\* raised yet. "raised": the roll is done and the raise committed and
\* folded everywhere.
Log0(g) ==
  IF From = "raised"
  THEN IF g = Home THEN <<E("set", 2), E("rv", 2), E("fv", 2)>> ELSE <<E("take", 2), E("rt", 2), E("fv", 2)>>
  ELSE IF Alter /\ From = "start" THEN <<>>
  ELSE IF g = Home THEN <<E("set", 2)>> ELSE <<E("take", 2)>>

Init ==
  /\ up = [m \in M |-> TRUE]
  /\ code = [m \in M |-> IF From = "start" THEN 1 ELSE 2]
  /\ log = [g \in Grp |-> Log0(g)]
  /\ has = [g \in Grp |-> [m \in M |-> Len(Log0(g))]]
  /\ cmt = [g \in Grp |-> Len(Log0(g))]
  /\ ldr = [g \in Grp |-> Lead]
  /\ used = [g \in Grp |-> [m \in M |-> [i \in 1..Len(Log0(g)) |-> Fv(Log0(g), i)]]]
  /\ roll = (From # "start")
  /\ answered = (~Alter \/ From # "start")
  /\ nstop = 0 /\ ndown = 0 /\ nw = 0
  /\ gap = FALSE /\ stale = FALSE

\* The design's steps and Raft's, with no fault: the calm steps.
Calm ==
  \/ \E g \in Grp, m \in M : Copy(g, m)
  \/ \E g \in Grp, m \in M, v \in Vers : Fold(g, m, v)
  \/ \E g \in Grp, c \in M : Elect(g, c)
  \/ \E g \in Grp : TakeUp(g, 2)
  \/ AnswerAlter
  \/ \E g \in Grp, r \in Vers : TakeRv(g, r)
  \/ \E g \in Grp : StepDown(g)
  \/ \E v \in Vers : RaiseRv(v)
  \/ \E g \in Grp, v \in Vers : RaiseFv(g, v)
\* Stops and starts, the operator's alter and roll, and writes: the world's.
World ==
  \/ \E m \in M : Crash(m)
  \/ \E m \in M, c \in 1..2 : Start(m, c)
  \/ AlterAdd
  \/ RollStart
  \/ \E g \in Grp : Write(g)

Next == Calm \/ World
Spec == Init /\ [][Next]_vars

FairSpec ==
  /\ Spec
  /\ \A g \in Grp, m \in M : WF_vars(Copy(g, m))
  /\ \A g \in Grp, m \in M, v \in Vers : WF_vars(Fold(g, m, v))
  /\ \A g \in Grp, c \in M : WF_vars(Elect(g, c))
  /\ \A g \in Grp : WF_vars(TakeUp(g, 2))
  /\ WF_vars(AnswerAlter)
  /\ \A g \in Grp, r \in Vers : WF_vars(TakeRv(g, r))
  /\ \A g \in Grp : WF_vars(StepDown(g))
  /\ \A v \in Vers : WF_vars(RaiseRv(v))
  /\ \A g \in Grp, v \in Vers : WF_vars(RaiseFv(g, v))

(***************************************************************************)
(* Properties.                                                             *)
(***************************************************************************)

\* The entry a step appends to g's log, if any.
Grew(g) == Len(log'[g]) > Len(log[g])
New(g) == log'[g][Len(log'[g])]

\* fold-version.4: every copy folds each entry under the fold version in
\* force at its index (and so only under one its build can run: an entry
\* it cannot run would give 0, and one folded differently 9).
NoWrongFold ==
  \A g \in Grp, m \in M : \A i \in 1..Len(used[g][m]) : used[g][m][i] = Fv(log[g], i)

\* Two copies that folded the same entries hold the same rows.
SameRows ==
  \A g \in Grp, a, b \in M :
    \A i \in 1..Len(used[g][a]) : i <= Len(used[g][b]) => used[g][a][i] = used[g][b][i]

\* cluster-version.2, fold-version.6: a raise entry is written only while
\* every copy of the resource's groups runs a build that can speak or run
\* it (a copy that is down runs none).
RaiseWhenAble == [][\A g \in Grp :
  (Grew(g) /\ New(g).k \in {"rv", "fv"}) => \A m \in M : up[m] /\ CanRun(code[m], New(g).v)]_vars

\* cluster-version.5: the committed resource version and each group's
\* committed fold version never go down, and a raise entry names a version
\* above the one in force at the log end it joins.
NoLower == [][/\ Rv(log'[Home], cmt'[Home]) >= Rv(log[Home], cmt[Home])
              /\ \A g \in Grp : Fv(log'[g], cmt'[g]) >= Fv(log[g], cmt[g])
              /\ \A g \in Grp : Rt(g, log'[g], cmt'[g]) >= Rt(g, log[g], cmt[g])
              /\ \A g \in Grp : (Grew(g) /\ New(g).k = "rv") => New(g).v > Rv(log[g], Len(log[g]))
              /\ \A g \in Grp : (Grew(g) /\ New(g).k = "fv") => New(g).v > Fv(log[g], Len(log[g]))]_vars

\* The resource version in force for a write in g: the one the home log
\* has committed, as written; with "rtake", in a group other than the home
\* group, the one g's own log has taken up, at its end.
RvForce(g) ==
  IF g # Home /\ "rtake" \in Fix THEN Rt(g, log[g], Len(log[g])) ELSE Rv(log[Home], cmt[Home])

\* fold-version.5, cluster-version.3: a write is judged only by a leader
\* that can run the fold version at its log end and speak the resource
\* version in force.
NoServeUnable == [][\A g \in Grp :
  (Grew(g) /\ New(g).k = "w") =>
    /\ CanRun(code[ldr[g]], Fv(log[g], Len(log[g])))
    /\ Speaks(code[ldr[g]], RvForce(g))]_vars

\* meta-catalog.5: the alter is answered only once every group has
\* committed its take-up; a group takes a version up, one above the one
\* its log holds, only once the home log has committed it.
AnswerAfterAll == [][(answered' /\ ~answered) => \A g \in Grp : Tk(g, log[g], cmt[g]) >= 2]_vars
\* The same for a resource version's take-up ("rtake"), whose leader must
\* also speak it.
TakeAfterHome == [][\A g \in Grp \ {Home} :
  /\ (Grew(g) /\ New(g).k = "take") =>
       /\ St(log[Home], cmt[Home]) >= New(g).v
       /\ New(g).v > Tk(g, log[g], Len(log[g]))
  /\ (Grew(g) /\ New(g).k = "rt") =>
       /\ Rv(log[Home], cmt[Home]) >= New(g).v
       /\ New(g).v > Rt(g, log[g], Len(log[g]))
       /\ Speaks(code[ldr[g]], New(g).v)]_vars

\* meta-catalog.1: every machine that runs, runs a build the committed
\* settings record allows.
RunsAllowed == \A m \in M : up[m] => code[m] \in Allowed(St(log[Home], cmt[Home]))

\* The frame: a leader runs.
LeadUp == \A g \in Grp : ldr[g] # 0 => up[ldr[g]]

\* No calm step can run and change anything.
Quiet == ~ENABLED <<Calm>>_vars
Done ==
  \A g \in Grp : /\ ldr[g] # 0
                 /\ cmt[g] = Len(log[g])
                 /\ \A m \in M : Len(used[g][m]) = cmt[g]
AllNew == \A m \in M : up[m] /\ code[m] = 2
\* At rest with every machine up on one build: every group leads, commits
\* and is folded everywhere, an alter in the home log is answered, and on
\* the new build the raise has ended.
NoStuck ==
  (Quiet /\ \A m \in M : up[m] /\ code[m] = code[1]) =>
    /\ Done
    /\ St(log[Home], Len(log[Home])) >= 2 => answered
    /\ AllNew => Raised
\* At rest with every machine up and the two rolled ones on the new build,
\* whatever D runs: every group has a leader that can judge a write.
WritableOnOthers ==
  (Quiet /\ (\A m \in M : up[m]) /\ \A r \in M \ {D} : code[r] = 2) =>
    \A g \in Grp : /\ ldr[g] # 0
                   /\ CanRun(code[ldr[g]], Fv(log[g], Len(log[g])))
                   /\ Speaks(code[ldr[g]], Rv(log[Home], cmt[Home]))
\* Every fair run comes to rest.
Settles == <>[]Quiet

(***************************************************************************)
(* Reach checks: each says a goal is never reached; TLC must find it       *)
(* violated.                                                               *)
(***************************************************************************)
\* The raise ends: the resource version and every fold version committed.
NotRaised == ~Raised
\* D, back on the old build after a raise, holds the raise and is refused
\* (its fold stops before it), while a write after the raise commits.
NotOldRefused == ~(
  /\ up[D] /\ code[D] = 1 /\ Raised
  /\ \E g \in Grp :
       /\ Has(g, D) >= cmt[g]
       /\ Len(used[g][D]) < cmt[g]
       /\ \E i \in 1..cmt[g] : log[g][i].k = "w" /\ Fv(log[g], i) = 2)
\* D, down after the roll began and before the raise, comes back on the new
\* build after the raise and serves: its fold has reached every commit.
NotBackServes == ~(gap /\ Raised /\ up[D] /\ code[D] = 2 /\ \A g \in Grp : Len(used[g][D]) = cmt[g])
\* D opens on the new build while its own copy lacks the alter.
NotStaleBack == ~stale
\* D, on the old build, leads a group other than the home group while its
\* own home copy has the raise committed: the window "rtake" closes.
NotUnableLeads == ~(\E g \in Grp \ {Home} :
  ldr[g] = D /\ code[D] = 1 /\ Rv(log[Home], Known(Home, D)) = 2)
=============================================================================
