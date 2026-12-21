------------------------------- MODULE Drain -------------------------------
(***************************************************************************)
(* A drain, the calls through a stopping server, and a whole project       *)
(* stopped at once: spec/HEAL.md 2.7 ("A drain", "Calls are not cut off",  *)
(* "A whole project stops at once"), LAYERS 8.9 A.                         *)
(*                                                                         *)
(* Servers drain: each says draining in its pings, takes no new call,      *)
(* finishes the calls it runs, was forwarded or forwarded, hands every     *)
(* group it leads to a voter that does not say draining, stays a voter,    *)
(* says drained once nothing is out, and exits. A draining follower stays  *)
(* until each group's leader that also drains says drained or its link     *)
(* closes. Each wait ends at leave.ms at the latest, and a call still out  *)
(* then ends unknown.                                                      *)
(*                                                                         *)
(* A drain changes no config, so Raft is cut down to a leader per group,   *)
(* a commit that needs a majority of the group's voters linked to the      *)
(* leader, a step down and a transfer; no election (README, "The world"). *)
(* A call is one client ask of one group, followed from the client to its  *)
(* answer.                                                                 *)
(*                                                                         *)
(* Lines marked "@rule <id>" hold a ledger rule; "line:" names a line     *)
(* that is part of how a rule is carried out. Fix names the fixes a       *)
(* variant turns on (README, "What the model found").                     *)
(***************************************************************************)
EXTENDS Naturals, Sequences, FiniteSets

CONSTANTS
  Shape,      \* the groups: "one", "pair" or "cross" (below)
  Stop,       \* the machines a supervisor stops; each drains
  Together,   \* TRUE: every drain in Stop starts in one step
  NCall,      \* the calls, 1..NCall; call i is to group 1, 2, 1, ... in turn
  MaxCut,     \* link cuts (each may heal)
  Fix         \* the fixes on: "keepmajority"

\* "one": one group on machines 1 to 3, led by 1. "pair": two machines, two
\* groups on both, each led by one, so each leads a group the other
\* follows. "cross": three machines, two groups on all three, led by 1 and 2.
N == IF Shape = "pair" THEN 2 ELSE 3
M == 1..N
V == CASE Shape = "one" -> <<{1, 2, 3}>>
       [] Shape = "pair" -> <<{1, 2}, {1, 2}>>
       [] Shape = "cross" -> <<{1, 2, 3}, {1, 2, 3}>>
Lead0 == IF Shape = "one" THEN <<1>> ELSE <<1, 2>>
Grp == DOMAIN V
Calls == 1..NCall
Pairs == {{a, b} : a \in M, b \in M} \ {{a} : a \in M}

VARIABLES
  ph,       \* ph[m]: "run", "drain" (said draining, stopping), "gone" (exited)
  dd,       \* dd[m]: m says drained in its pings
  sawD,     \* sawD[a]: the machines a has heard say draining
  sawDd,    \* sawDd[a]: the machines a has heard say drained
  lms,      \* leave.ms has passed since every stop the supervisor asks began
  ldr,      \* ldr[g]: the leader, or 0
  xfer,     \* xfer[g]: the hand-over's target, or 0
  cl,       \* cl[i]: call i, [st, at, ld, why] (below)
  cut, ncut

vars == <<ph, dd, sawD, sawDd, lms, ldr, xfer, cl, cut, ncut>>

\* A call: st is "new" (the client has it), "fw" (at, a follower, forwarded
\* it to ld, which has not taken it), "rn" (ld runs it), "bk" (ld answered
\* done, the answer on its way back to at), "done", "mv" (answered moved
\* or no-leader: the client goes elsewhere) or "uk" (unknown); why says
\* what ended it unknown: "lms" (a wait reached leave.ms), "fault" (a link
\* cut) or "stop" (nothing but a stop).
C(st, at, ld, why) == [st |-> st, at |-> at, ld |-> ld, why |-> why]
G(i) == ((i - 1) % Len(V)) + 1

Maj(S, W) == Cardinality(S \cap W) * 2 > Cardinality(W)
Lk(a, b) == a = b \/ {a, b} \notin cut
\* a's link to b is closed: b exited, or the link is cut and silent.
Closed(a, b) == ph[b] = "gone" \/ {a, b} \in cut
\* An ask s forwarded that has no answer yet.
AskOut(s) == \E i \in Calls : cl[i].at = s /\ cl[i].ld # s /\ cl[i].st \in {"fw", "rn", "bk"}
\* A call of group g that s runs or was forwarded and has not ended.
RunsIn(s, g) == \E i \in Calls : G(i) = g /\ cl[i].ld = s /\ cl[i].st \in {"fw", "rn"}
Runs(s) == \E g \in Grp : RunsIn(s, g)
\* A call s runs now (taken, not yet answered).
Running(s) == \E i \in Calls : cl[i].ld = s /\ cl[i].st = "rn"
\* Call i goes through s and is out.
Thru(i, s) ==
  \/ cl[i].at = s /\ cl[i].ld # s /\ cl[i].st \in {"fw", "rn", "bk"}
  \/ cl[i].ld = s /\ cl[i].st \in {"fw", "rn"}
\* Why a call ends unknown now: a cut, or a wait at leave.ms, or else the
\* stop alone.
Why == IF ncut > 0 THEN "fault" ELSE IF lms THEN "lms" ELSE "stop"
\* s exits: each call out through it ends unknown, and each group it leads
\* has no leader.
GoOut(s) ==
  /\ ph' = [ph EXCEPT ![s] = "gone"]
  /\ cl' = [i \in Calls |-> IF Thru(i, s) THEN C("uk", cl[i].at, cl[i].ld, Why) ELSE cl[i]]
  /\ ldr' = [g \in Grp |-> IF ldr[g] = s THEN 0 ELSE ldr[g]]
  /\ xfer' = [g \in Grp |-> IF ldr[g] = s THEN 0 ELSE xfer[g]]

\* A follower may go, as to group g: as written, once g's leader, if it
\* says draining, says drained or its link closes. With "keepmajority",
\* also at once while the voters left that do not say draining are a
\* majority without it.
FollowerFree(s, g) ==
  LET l == ldr[g] IN
  IF l \in {0, s} THEN TRUE
  ELSE \/ ("keepmajority" \notin Fix /\ l \notin sawD[s])
       \/ l \in sawDd[s]
       \/ Closed(s, l)
       \/ ("keepmajority" \in Fix /\ Maj({v \in V[g] \ {s} : ph[v] # "gone" /\ v \notin sawD[s]}, V[g]))

\* MUTATE-BEGIN

\* A client's ask reaches s. A stopping server answers it moved, naming
\* the group's leader or the hand-over's target, or no-leader (HEAL 2.7).
Refuse(i, s) ==
  /\ cl[i].st = "new"                                        \* env
  /\ ph[s] # "gone"                                          \* env
  /\ ph[s] = "drain"                                         \* @rule line:stop-answers-moved
  /\ cl' = [cl EXCEPT ![i] = C("mv", s, 0, "")]
  /\ UNCHANGED <<ph, dd, sawD, sawDd, lms, ldr, xfer, cut, ncut>>

\* A leader that does not stop, with no hand-over in flight, runs it.
RunNew(i, s) ==
  /\ cl[i].st = "new"                                        \* env
  /\ ph[s] # "gone"                                          \* env
  /\ ph[s] = "run"                                           \* @rule line:stop-takes-no-ask
  /\ ldr[G(i)] = s                                           \* @rule line:leader-runs
  /\ xfer[G(i)] = 0                                          \* @rule line:hand-over-refuses
  /\ cl' = [cl EXCEPT ![i] = C("rn", s, s, "")]
  /\ UNCHANGED <<ph, dd, sawD, sawDd, lms, ldr, xfer, cut, ncut>>

\* A follower that does not stop forwards it to the leader it knows.
Forward(i, s) ==
  /\ cl[i].st = "new"                                        \* env
  /\ ph[s] # "gone"                                          \* env
  /\ ph[s] = "run"                                           \* @rule line:stop-takes-no-ask
  /\ ldr[G(i)] \notin {0, s}                                 \* @rule line:forward-to-leader
  /\ Lk(s, ldr[G(i)])                                        \* env
  /\ cl' = [cl EXCEPT ![i] = C("fw", s, ldr[G(i)], "")]
  /\ UNCHANGED <<ph, dd, sawD, sawDd, lms, ldr, xfer, cut, ncut>>

\* The leader takes a forwarded call: not while it stops, nor once it no
\* longer leads, nor in a hand-over.
TakeFwd(i) ==
  /\ cl[i].st = "fw"                                         \* @rule line:a-forwarded-call
  /\ ph[cl[i].ld] = "run"                                    \* @rule line:stop-takes-no-call
  /\ ldr[G(i)] = cl[i].ld                                    \* @rule line:leader-runs
  /\ xfer[G(i)] = 0                                          \* @rule line:hand-over-refuses
  /\ cl' = [cl EXCEPT ![i] = C("rn", @.at, @.ld, "")]
  /\ UNCHANGED <<ph, dd, sawD, sawDd, lms, ldr, xfer, cut, ncut>>

\* Otherwise it answers moved, and the follower hands the answer on.
RefuseFwd(i) ==
  /\ cl[i].st = "fw"                                         \* @rule line:a-forwarded-call
  /\ ph[cl[i].ld] = "drain" \/ ldr[G(i)] # cl[i].ld \/ xfer[G(i)] # 0   \* @rule line:stop-takes-no-call
  /\ cl' = [cl EXCEPT ![i] = C("mv", @.at, @.ld, "")]
  /\ UNCHANGED <<ph, dd, sawD, sawDd, lms, ldr, xfer, cut, ncut>>

\* A stopping leader hands a group away, by a transfer, to a voter that
\* does not say draining, once that group's calls at it have ended.
HandOver(g, l, t) ==
  /\ l = ldr[g]                                              \* @rule line:the-leader-hands-over
  /\ ph[l] = "drain"                                         \* @rule clean-stop.7 hands over
  /\ xfer[g] = 0                                             \* @rule line:one-hand-over
  /\ t \in V[g] \ {l}                                        \* @rule handback.2
  /\ t \notin sawD[l]                                        \* @rule planner-hints.6
  /\ ph[t] # "gone" /\ Lk(l, t)                              \* env
  /\ ~RunsIn(l, g)                                           \* @rule line:hand-over-after-calls
  /\ xfer' = [xfer EXCEPT ![g] = t]
  /\ UNCHANGED <<ph, dd, sawD, sawDd, lms, ldr, cl, cut, ncut>>

\* A stopping server says drained once it has no ask out and no call
\* running.
SayDrained(s) ==
  /\ ph[s] = "drain"                                         \* @rule line:drained-when-stopping
  /\ ~dd[s]                                                  \* @rule line:drained-once
  /\ ~AskOut(s)                                              \* @rule line:drained-no-ask-out
  /\ ~Running(s)                                             \* @rule line:drained-no-call
  /\ dd' = [dd EXCEPT ![s] = TRUE]
  /\ UNCHANGED <<ph, sawD, sawDd, lms, ldr, xfer, cl, cut, ncut>>

\* The drain ends: s exits once it leads no group that has a voter not
\* draining to hand to, has no ask out and no call running, and, as a
\* follower, need not stay.
Exit(s) ==
  /\ ph[s] = "drain"                                         \* @rule clean-stop.7 exits
  /\ \A g \in Grp : ldr[g] = s => V[g] \ {s} \subseteq sawD[s] \cup {v \in M : ph[v] = "gone"}   \* @rule line:no-one-to-hand-to
  /\ ~AskOut(s)                                              \* @rule route-forward.3
  /\ ~Runs(s)                                                \* @rule line:exit-after-calls
  /\ \A g \in Grp : s \in V[g] => FollowerFree(s, g)         \* @rule line:follower-stays
  /\ GoOut(s)
  /\ UNCHANGED <<dd, sawD, sawDd, lms, cut, ncut>>

\* At leave.ms every wait ends: s exits, and a call still out through it
\* ends unknown.
ExitAtMs(s) ==
  /\ ph[s] = "drain"                                         \* @rule line:exit-at-ms
  /\ lms                                                     \* @rule line:exit-at-ms
  /\ GoOut(s)
  /\ UNCHANGED <<dd, sawD, sawDd, lms, cut, ncut>>

\* MUTATE-END

(***************************************************************************)
(* Raft and the links, cut down (not mutated).                             *)
(***************************************************************************)

\* g's leader l reaches a majority of g's voters that have not exited.
CanCommit(g, l) == Maj({v \in V[g] : ph[v] # "gone" /\ Lk(l, v)}, V[g])

\* A running call commits; a forwarded one's answer goes back.
Commit(i) ==
  /\ cl[i].st = "rn"
  /\ ldr[G(i)] = cl[i].ld
  /\ CanCommit(G(i), cl[i].ld)
  /\ cl' = [cl EXCEPT ![i] = C(IF @.at = @.ld THEN "done" ELSE "bk", @.at, @.ld, "")]
  /\ UNCHANGED <<ph, dd, sawD, sawDd, lms, ldr, xfer, cut, ncut>>
Back(i) ==
  /\ cl[i].st = "bk"
  /\ Lk(cl[i].at, cl[i].ld)
  /\ cl' = [cl EXCEPT ![i] = C("done", @.at, @.ld, "")]
  /\ UNCHANGED <<ph, dd, sawD, sawDd, lms, ldr, xfer, cut, ncut>>

\* Check quorum: a leader that reaches no majority steps down, and each
\* call it runs ends unknown (the forwarder's wait ends, route-forward.3);
\* one forwarded to it and not taken is answered moved (RefuseFwd).
StepDown(g) ==
  /\ ldr[g] # 0
  /\ ~CanCommit(g, ldr[g])
  /\ ldr' = [ldr EXCEPT ![g] = 0]
  /\ xfer' = [xfer EXCEPT ![g] = 0]
  /\ cl' = [i \in Calls |-> IF G(i) = g /\ cl[i].ld = ldr[g] /\ cl[i].st = "rn"
                            THEN C("uk", cl[i].at, cl[i].ld, Why) ELSE cl[i]]
  /\ UNCHANGED <<ph, dd, sawD, sawDd, lms, cut, ncut>>

\* A transfer wins once its target is reached; a call the old leader still
\* runs then ends unknown. One whose target cannot be reached ends.
XferWin(g) ==
  /\ xfer[g] # 0
  /\ ldr[g] # 0
  /\ ph[xfer[g]] # "gone"
  /\ Lk(ldr[g], xfer[g])
  /\ ldr' = [ldr EXCEPT ![g] = xfer[g]]
  /\ xfer' = [xfer EXCEPT ![g] = 0]
  /\ cl' = [i \in Calls |-> IF G(i) = g /\ cl[i].ld = ldr[g] /\ cl[i].st = "rn"
                            THEN C("uk", cl[i].at, cl[i].ld, Why) ELSE cl[i]]
  /\ UNCHANGED <<ph, dd, sawD, sawDd, lms, cut, ncut>>
XferAbort(g) ==
  /\ xfer[g] # 0
  /\ ph[xfer[g]] = "gone" \/ ~Lk(ldr[g], xfer[g])
  /\ xfer' = [xfer EXCEPT ![g] = 0]
  /\ UNCHANGED <<ph, dd, sawD, sawDd, lms, ldr, cl, cut, ncut>>

\* A round of a's pings reaches every machine linked to it at once, with
\* a's draining and drained flags (README, "The world").
Hears(b, a) == b # a /\ ph[b] # "gone" /\ Lk(a, b)
Ping(a) ==
  /\ ph[a] # "gone"
  /\ \E b \in M : Hears(b, a) /\ ((ph[a] = "drain") # (a \in sawD[b]) \/ dd[a] # (a \in sawDd[b]))
  /\ sawD' = [b \in M |-> IF ~Hears(b, a) THEN sawD[b] ELSE IF ph[a] = "drain" THEN sawD[b] \cup {a} ELSE sawD[b] \ {a}]
  /\ sawDd' = [b \in M |-> IF ~Hears(b, a) THEN sawDd[b] ELSE IF dd[a] THEN sawDd[b] \cup {a} ELSE sawDd[b] \ {a}]
  /\ UNCHANGED <<ph, dd, lms, ldr, xfer, cl, cut, ncut>>

(***************************************************************************)
(* The world (not mutated).                                                *)
(***************************************************************************)

\* A supervisor stops some servers: each says draining in its pings.
Begin(S) ==
  /\ S # {}
  /\ S \subseteq Stop
  /\ Together => S = Stop
  /\ \A s \in S : ph[s] = "run"
  /\ ph' = [m \in M |-> IF m \in S THEN "drain" ELSE ph[m]]
  /\ UNCHANGED <<dd, sawD, sawDd, lms, ldr, xfer, cl, cut, ncut>>

\* One flag for every wait: it is set only once every stop has begun, so
\* no wait ends before its own leave.ms (README, "The world").
LeaveMs ==
  /\ \A m \in Stop : ph[m] # "run"
  /\ ~lms
  /\ lms' = TRUE
  /\ UNCHANGED <<ph, dd, sawD, sawDd, ldr, xfer, cl, cut, ncut>>

\* A link is cut: a forwarded call on it loses its answer, and the
\* forwarder's wait ends unknown (route-forward.3).
Cut(p) ==
  /\ ncut < MaxCut
  /\ p \notin cut
  /\ cut' = cut \cup {p}
  /\ ncut' = ncut + 1
  /\ cl' = [i \in Calls |-> IF cl[i].at # cl[i].ld /\ {cl[i].at, cl[i].ld} = p /\ cl[i].st \in {"fw", "rn", "bk"}
                            THEN C("uk", cl[i].at, cl[i].ld, "fault") ELSE cl[i]]
  /\ UNCHANGED <<ph, dd, sawD, sawDd, lms, ldr, xfer>>
Mend(p) ==
  /\ p \in cut
  /\ cut' = cut \ {p}
  /\ UNCHANGED <<ph, dd, sawD, sawDd, lms, ldr, xfer, cl, ncut>>

Init ==
  /\ ph = [m \in M |-> "run"]
  /\ dd = [m \in M |-> FALSE]
  /\ sawD = [m \in M |-> {}]
  /\ sawDd = [m \in M |-> {}]
  /\ lms = FALSE
  /\ ldr = [g \in Grp |-> Lead0[g]]
  /\ xfer = [g \in Grp |-> 0]
  /\ cl = [i \in Calls |-> C("new", 0, 0, "")]
  /\ cut = {}
  /\ ncut = 0

\* The design's steps and Raft's, with no fault: the calm steps.
Calm ==
  \/ \E i \in Calls : TakeFwd(i) \/ RefuseFwd(i) \/ Commit(i) \/ Back(i)
  \/ \E g \in Grp, l, t \in M : HandOver(g, l, t)
  \/ \E s \in M : SayDrained(s) \/ Exit(s) \/ ExitAtMs(s)
  \/ \E g \in Grp : StepDown(g) \/ XferWin(g) \/ XferAbort(g)
  \/ \E a \in M : Ping(a)
\* A client's ask arriving, the stops, leave.ms and the links: the world's.
World ==
  \/ \E i \in Calls, s \in M : Refuse(i, s) \/ RunNew(i, s) \/ Forward(i, s)
  \/ \E S \in SUBSET M : Begin(S)
  \/ LeaveMs
  \/ \E p \in Pairs : Cut(p) \/ Mend(p)

Next == Calm \/ World
Spec == Init /\ [][Next]_vars

FairSpec ==
  /\ Spec
  /\ \A i \in Calls : WF_vars(TakeFwd(i)) /\ WF_vars(RefuseFwd(i)) /\ WF_vars(Commit(i)) /\ WF_vars(Back(i))
  /\ \A g \in Grp, l, t \in M : WF_vars(HandOver(g, l, t))
  /\ \A s \in M : WF_vars(SayDrained(s)) /\ WF_vars(Exit(s)) /\ WF_vars(ExitAtMs(s))
  /\ \A g \in Grp : WF_vars(StepDown(g)) /\ WF_vars(XferWin(g)) /\ WF_vars(XferAbort(g))
  /\ \A a \in M : WF_vars(Ping(a))

(***************************************************************************)
(* Properties.                                                             *)
(***************************************************************************)

\* HEAL 2.7: no call ends unknown before leave.ms, unless a link was cut.
NoCutOff == \A i \in Calls : cl[i].st = "uk" => cl[i].why # "stop"

\* HEAL 2.7: a stopping server takes no new call, from a client or
\* forwarded: a call starts to run, or is forwarded, only at or by a
\* server that does not say draining.
NoTakeWhileStopping == [][\A i \in Calls :
  /\ (cl'[i].st = "rn" /\ cl[i].st # "rn") => ph[cl'[i].ld] = "run"
  /\ (cl'[i].st = "fw" /\ cl[i].st # "fw") => ph[cl'[i].at] = "run"]_vars

\* planner-hints.6: no hand-over starts to a machine its leader heard say
\* draining.
NoXferToDraining == [][\A g \in Grp :
  (xfer'[g] # 0 /\ xfer[g] = 0) => xfer'[g] \notin sawD[ldr[g]]]_vars

\* HEAL 2.7: a hand-over starts only once the group's calls at its leader
\* have ended.
NoXferWithCalls == [][\A g \in Grp :
  (xfer'[g] # 0 /\ xfer[g] = 0 /\ ldr'[g] = ldr[g]) => ~RunsIn(ldr[g], g)]_vars

\* Second reading. clean-stop.7: a drain that exits before leave.ms leads
\* no group that still has a voter that does not stop: it handed each away.
ExitHandsOver == [][\A s \in M :
  (ph[s] = "drain" /\ ph'[s] = "gone" /\ ~lms) =>
    \A g \in Grp : ldr[g] = s => \A v \in V[g] \ {s} : ph[v] # "run"]_vars

\* A server that says drained has no ask out and no call running.
DrainedTrue == \A s \in M : dd[s] /\ ph[s] # "gone" => ~AskOut(s) /\ ~Running(s)

\* clean-stop.7: a drain changes no config and a leader leads only while it
\* is a voter that has not exited.
LeadLive == \A g \in Grp : ldr[g] # 0 => ph[ldr[g]] # "gone" /\ ldr[g] \in V[g]

\* No calm step can run.
Quiet == ~ENABLED Calm
\* At rest with every link whole, once the supervisor has stopped every
\* machine it stops, every drain has ended and every call that a client
\* sent has its answer.
Done ==
  /\ \A m \in M : ph[m] # "drain"
  /\ \A i \in Calls : cl[i].st \in {"new", "done", "mv", "uk"}
NoStuck == (Quiet /\ cut = {} /\ \A m \in Stop : ph[m] # "run") => Done
\* Every fair run comes to rest.
Settles == <>[]Quiet

(***************************************************************************)
(* Reach checks: each says a goal is never reached; TLC must find it       *)
(* violated.                                                               *)
(***************************************************************************)
\* A drain ends, before leave.ms.
NotDrained == ~(~lms /\ \E m \in M : ph[m] = "gone")
\* A whole project's stop ends with every server gone, before leave.ms.
NotAllGone == ~(~lms /\ \A m \in M : ph[m] = "gone")
\* A forwarded call answered done across a drain.
NotFwdAcross == ~\E i \in Calls :
  /\ cl[i].st = "done"
  /\ cl[i].at # cl[i].ld
  /\ ph[cl[i].at] = "drain" \/ ph[cl[i].ld] # "run"
=============================================================================
