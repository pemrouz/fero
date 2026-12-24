------------------------------- MODULE Steady -------------------------------
(***************************************************************************)
(* The clean-stop model's third reading: a leave under steady writes      *)
(* (spec/HEAL.md 7.2 item 15, with 2.7), and what a group is left with.   *)
(*                                                                         *)
(* Leave.tla's leave, rule for rule, with these changes (README, "The    *)
(* third reading"), and leave.ms and again.ms read as timers:              *)
(*  - writes never stop: a write may come at any step, without a budget.  *)
(*    The log stays finite because a write entry that no index sits on   *)
(*    is merged away (Norm, below): every read of an index here is an     *)
(*    order between indexes, so the log keeps only the entries some index *)
(*    names, and the config and placement entries;                        *)
(*  - the page's lean: once the leaver has dropped a yes, its copy of     *)
(*    that group takes no append past its log's end (held) until again.ms *)
(*    passes, and a group whose yes holds keeps holding until the leaver  *)
(*    goes;                                                                *)
(*  - properties that read what a group is left with.                      *)
(*                                                                         *)
(* Lines marked "@rule <id>" hold a ledger rule; "line:" names a line     *)
(* that is part of how a rule is carried out. Fix names the fixes a       *)
(* variant turns on.                                                       *)
(***************************************************************************)
EXTENDS Naturals, Sequences, FiniteSets

CONSTANTS
  N,          \* machines 1..N
  Shape,      \* the groups: "one", "solo", "pair" or "lrn3" (below)
  Lead1,      \* the first group's first leader
  Lead2,      \* the second group's, in "pair"
  Lv,         \* the leaver
  Late,       \* machines that start later (a spare that shows up)
  Back,       \* machines that may start again after a crash or a stop
  MaxCut,     \* link cuts (each may heal)
  MaxCrash,   \* crashes of machines other than the leaver
  Writes,     \* TRUE: writes come at any step, without end; FALSE: none
  Window,     \* 0: no other limit; k > 0: a write comes only while fewer
              \* than k entries wait uncommitted (clients wait for answers)
  Timed,      \* TRUE: leave.ms and again.ms come only as "The world" says
  Fix         \* the fixes on: "goindex", "deadask", "majhold" (Leave's),
              \* "lean" (the hold), "again" (its end at again.ms),
              \* "liftyes" (a variant: a yes ends the hold), "nohold" (a
              \* variant: the yes reads no hold of the voters left)

M == 1..N
\* "one": one group on machines 1 to 3. "solo": one group whose only voter
\* is 1, with 2 a learner. "pair": two groups, both on 1 to 3, so the
\* leaver has no spare in either. "lrn3": one group whose voters are 2 to 4,
\* with 1 a learner.
V0 == CASE Shape = "one" -> <<{1, 2, 3}>>
        [] Shape = "pair" -> <<{1, 2, 3}, {1, 2, 3}>>
        [] Shape = "solo" -> <<{1}>>
        [] Shape = "lrn3" -> <<{2, 3, 4}>>
L0 == CASE Shape = "solo" -> <<{2}>>
        [] Shape = "lrn3" -> <<{1}>>
        [] OTHER -> [g \in DOMAIN V0 |-> {}]
Lead0 == IF Shape = "pair" THEN <<Lead1, Lead2>> ELSE <<Lead1>>
Grp == DOMAIN V0
Pairs == {{a, b} : a \in M, b \in M} \ {{a} : a \in M}

VARIABLES
  ph,       \* each machine: "off" (not started), "run", "stop" (leaving),
            \* "out" (left for good), "down" (crashed or stopped as a crash)
  begun,    \* the leave has begun
  cut,      \* the links cut
  saw,      \* saw[a]: the machines a has heard say retiring in their pings
  lms,      \* leave.ms has passed since the leave began
  log,      \* log[g]: the group's log, a sequence of entries
  has,      \* has[g][m]: how many entries m's copy holds (a follower's)
  cmt,      \* cmt[g]: the commit index
  ldr,      \* ldr[g]: the leader, or 0
  xfer,     \* xfer[g]: the hand-over's target, or 0
  msgs,     \* the leaver's asks to leaders and their answers, in flight
  gok,      \* gok[g]: the index a yes from g's leader named, or 0
  held,     \* held[g]: the leaver's copy of g takes no append (the lean)
  fault,    \* a link was cut or a machine crashed, once in the run
  ncut, ncrash   \* the world's budgets

vars == <<ph, begun, cut, saw, lms, log, has, cmt, ldr, xfer, msgs, gok, held, fault, ncut, ncrash>>

\* An entry: a config (voters v, learners l), a placement (v), or a write.
C(v, l) == [t |-> "c", v |-> v, l |-> l]
P(p) == [t |-> "p", v |-> p, l |-> {}]
W == [t |-> "w", v |-> {}, l |-> {}]

Min(a, b) == IF a < b THEN a ELSE b
MinOf(S) == CHOOSE x \in S : \A y \in S : x <= y
Up(m) == ph[m] \in {"run", "stop"}
Lk(a, b) == a = b \/ {a, b} \notin cut
\* b answers a now: b is up and their link is up.
Ans(a, b) == Up(b) /\ Lk(a, b)
Maj(S, V) == Cardinality(S \cap V) * 2 > Cardinality(V)
\* S meets every majority of V: a majority of three, half of four.
Meets(S, V) == Cardinality(S \cap V) * 2 >= Cardinality(V)
\* What a copy holds: the leader holds the whole log.
Hold(g, m) == IF m = ldr[g] THEN Len(log[g]) ELSE has[g][m]
Last(g, k, t) == CHOOSE i \in 1..k : log[g][i].t = t /\ \A j \in i+1..k : log[g][j].t # t
CfgAt(g, k) == log[g][Last(g, k, "c")]
Vot(g) == CfgAt(g, cmt[g]).v
Lrn(g) == CfgAt(g, cmt[g]).l
Plc(g) == log[g][Last(g, cmt[g], "p")].v
LVot(g) == CfgAt(g, Len(log[g])).v
\* A config or placement entry in flight.
Pending(g) == \E k \in cmt[g]+1..Len(log[g]) : log[g][k].t # "w"
\* a heard b say retiring; a leaver knows it of itself.
Ret(a, b) == b \in saw[a] \/ (a = b /\ ph[a] = "stop")
Add(g, e) == [log EXCEPT ![g] = Append(@, e)]
\* The groups the leaver holds a copy of.
Mine == {g \in Grp : Lv \in V0[g] \cup L0[g]}
\* The voters of the newest config in the leaver's own copy: what it knows.
LOwn(g) == IF Hold(g, Lv) = 0 THEN {} ELSE CfgAt(g, Hold(g, Lv)).v
\* The voters the leaver hears now, in group g, by its own copy.
Hear(g) == {v \in LOwn(g) \ {Lv} : Ans(Lv, v)}
\* The voters left whose holds the leader's yes reads: each of them as
\* written; with "majhold", those that answer leader l.
Left(g, l) == IF "majhold" \in Fix THEN {v \in Vot(g) \ {Lv} : Ans(l, v)} ELSE Vot(g) \ {Lv}
\* The least that they hold.
LeftHold(g, l) == MinOf({Hold(g, v) : v \in Left(g, l)})
\* The hold keeps g from committing: an entry waits, and the voters of the
\* leader's newest config that hold it or would take it, the leaver held,
\* are not a majority (the group commits on the voters left alone).
Stalled(g) ==
  /\ ldr[g] # 0
  /\ cmt[g] < Len(log[g])
  /\ ~Maj({v \in LVot(g) : Hold(g, v) > cmt[g] \/ (v # Lv /\ Ans(ldr[g], v))}, LVot(g))

\* A machine goes down: the groups it leads lose their leader, and every
\* message to or from it is lost.
GoDown(m, to) ==
  /\ ph' = [ph EXCEPT ![m] = to]
  /\ has' = [g \in Grp |-> IF ldr[g] = m THEN [has[g] EXCEPT ![m] = Len(log[g])] ELSE has[g]]
  /\ ldr' = [g \in Grp |-> IF ldr[g] = m THEN 0 ELSE ldr[g]]
  /\ xfer' = [g \in Grp |-> IF ldr[g] = m THEN 0 ELSE xfer[g]]
  /\ msgs' = {x \in msgs : m \notin {x.s, x.d}}

\* MUTATE-BEGIN

\* clean-stop.3: in the leaver's own view, something can carry group g
\* without it: the voters it hears, with it, are a majority, and one of
\* them does not say retiring and could stand in.
Carry(g) ==
  /\ Maj(Hear(g) \cup {Lv}, LOwn(g))                         \* @rule clean-stop.3 a live majority
  /\ \E v \in Hear(g) : ~Ret(Lv, v)                          \* @rule clean-stop.3 one could stand in

\* In leader l's view, a spare can still replace the leaver in g (HEAL
\* 2.5): a machine the placement names that is not yet a voter answers l,
\* or a machine not placed, that says nothing, answers l and could be
\* picked.
Heals(g, l) ==
  \/ \E s \in Plc(g) \ Vot(g) : Ans(l, s)                      \* @rule healing-self.15 placed, and live
  \/ \E s \in M \ Plc(g) : ~Ret(l, s) /\ Ans(l, s)            \* @rule healing-self.16 a spare it reaches

\* The lean (HEAL 7.2 item 15): a copy the leaver holds takes no append.
Takes(g, f) ==
  /\ f # Lv \/ ~held[g]                                      \* @rule line:lean-takes-no-append

\* HEAL 2.5 steps 1 to 3: a placed machine said it is retiring, or is gone;
\* the leader picks a machine not placed, which its own link reaches, and
\* writes the new placement into the log before any add.
Place(g, l, r, s) ==
  /\ l = ldr[g]                                              \* @rule line:the-leader-heals
  /\ ~Pending(g)                                             \* @rule line:one-change
  /\ r \in Plc(g)                                            \* @rule healing-self.15 placed
  /\ Ret(l, r) \/ ph[r] = "out"                              \* @rule healing-self.15 said retiring, or gone
  /\ s \notin Plc(g)                                         \* @rule healing-self.15 not placed
  /\ ~Ret(l, s)                                              \* @rule meta-members.2
  /\ Ans(l, s)                                               \* @rule healing-self.16
  /\ log' = Add(g, P((Plc(g) \ {r}) \cup {s}))               \* @rule healing-self.15 written first
  /\ UNCHANGED <<ph, begun, cut, saw, lms, has, cmt, ldr, xfer, msgs, gok, held, fault, ncut, ncrash>>

\* Step 4: add a placed machine as a learner.
AddLearner(g, l, s) ==
  /\ l = ldr[g]                                              \* @rule line:the-leader-heals
  /\ ~Pending(g)                                             \* @rule line:one-change
  /\ s \in Plc(g)                                            \* @rule healing-self.15 adds the placed
  /\ s \notin Vot(g) \cup Lrn(g)                             \* @rule healing-self.1
  /\ ~Ret(l, s)                                              \* @rule meta-members.2
  /\ Ans(l, s)                                               \* @rule healing-self.16
  /\ log' = Add(g, C(Vot(g), Lrn(g) \cup {s}))               \* @rule healing-self.2
  /\ UNCHANGED <<ph, begun, cut, saw, lms, has, cmt, ldr, xfer, msgs, gok, held, fault, ncut, ncrash>>

\* Step 6: promote the learner from three voters to four, once it holds
\* the commit index and answers now.
Promote(g, l, s) ==
  /\ l = ldr[g]                                              \* @rule line:the-leader-heals
  /\ ~Pending(g)                                             \* @rule line:one-change
  /\ s \in Lrn(g)                                            \* @rule healing-self.3
  /\ Cardinality(Vot(g)) = 3                                 \* @rule healing-self.4
  /\ s \in Plc(g)                                            \* @rule healing-self.15 promotes the placed
  /\ ~Ret(l, s)                                              \* @rule meta-members.2
  /\ Ans(l, s)                                               \* @rule healing-self.14
  /\ Hold(g, s) >= cmt[g]                                    \* @rule learners.3
  /\ log' = Add(g, C(Vot(g) \cup {s}, Lrn(g) \ {s}))         \* @rule healing-self.5
  /\ UNCHANGED <<ph, begun, cut, saw, lms, has, cmt, ldr, xfer, msgs, gok, held, fault, ncut, ncrash>>

\* Step 7: remove the voter the placement leaves out, from four to three,
\* once the voters left answer and hold the commit index.
Remove(g, l, r) ==
  /\ l = ldr[g]                                              \* @rule line:the-leader-heals
  /\ ~Pending(g)                                             \* @rule line:one-change
  /\ Cardinality(Vot(g)) = 4                                 \* @rule healing-self.10
  /\ r \in Vot(g)                                            \* @rule healing-self.6
  /\ r \notin Plc(g)                                         \* @rule healing-self.11
  /\ \A v \in Vot(g) \ {r} : Ans(l, v)                       \* @rule healing-self.12 answer
  /\ \A v \in Vot(g) \ {r} : Hold(g, v) >= cmt[g]            \* @rule healing-self.12 hold
  /\ log' = Add(g, C(Vot(g) \ {r}, Lrn(g)))                  \* @rule healing-self.13
  /\ UNCHANGED <<ph, begun, cut, saw, lms, has, cmt, ldr, xfer, msgs, gok, held, fault, ncut, ncrash>>

\* clean-stop.5: a leave that has reached leave.ms cannot finish because a
\* voter is dead; the leader removes the dead voter first.
RemoveDead(g, l, d) ==
  /\ l = ldr[g]                                              \* @rule line:the-leader-heals
  /\ ~Pending(g)                                             \* @rule line:one-change
  /\ lms                                                     \* @rule clean-stop.5 at leave.ms
  /\ Ret(l, Lv)                                              \* @rule clean-stop.5 a leave
  /\ "deadask" \in Fix => \E x \in msgs : x.t = "ask" /\ x.g = g /\ x.d = l   \* @rule line:fix-dead-on-ask
  /\ Lv \in Vot(g)                                           \* @rule clean-stop.5 the leaver a voter
  /\ d \in Vot(g) \ {Lv, l}                                  \* @rule clean-stop.5 a voter
  /\ ~Ans(l, d)                                              \* @rule clean-stop.5 dead
  /\ ~Maj({v \in Vot(g) \ {Lv} : Ans(l, v)}, Vot(g))         \* @rule clean-stop.5 cannot finish
  /\ log' = Add(g, C(Vot(g) \ {d}, Lrn(g)))                  \* @rule clean-stop.5 removes it
  /\ UNCHANGED <<ph, begun, cut, saw, lms, has, cmt, ldr, xfer, msgs, gok, held, fault, ncut, ncrash>>

\* clean-stop.4: an only voter that retires first promotes a caught-up
\* learner ...
PromoteOnly(g, l, s) ==
  /\ l = ldr[g]                                              \* @rule line:the-leader-heals
  /\ ~Pending(g)                                             \* @rule line:one-change
  /\ ph[l] = "stop"                                          \* @rule clean-stop.4 retires
  /\ Vot(g) = {l}                                            \* @rule clean-stop.4 an only voter
  /\ s \in Lrn(g)                                            \* @rule clean-stop.4 a learner
  /\ ~Ret(l, s)                                              \* @rule meta-members.2
  /\ Ans(l, s)                                               \* @rule healing-self.14
  /\ Hold(g, s) >= cmt[g]                                    \* @rule clean-stop.4 caught up
  /\ log' = Add(g, C({l, s}, Lrn(g) \ {s}))                  \* @rule clean-stop.4 promotes
  /\ UNCHANGED <<ph, begun, cut, saw, lms, has, cmt, ldr, xfer, msgs, gok, held, fault, ncut, ncrash>>

\* ... hands over, and is then removed from two voters (also the leave's
\* way on after clean-stop.5 removed a dead voter).
RemoveTwo(g, l) ==
  /\ l = ldr[g]                                              \* @rule line:the-leader-heals
  /\ ~Pending(g)                                             \* @rule line:one-change
  /\ Cardinality(Vot(g)) = 2                                 \* @rule clean-stop.4 from two voters
  /\ Lv \in Vot(g)                                           \* @rule clean-stop.4 the leaver a voter
  /\ l # Lv                                                  \* @rule clean-stop.4 after the hand-over
  /\ Ret(l, Lv)                                              \* @rule clean-stop.4 said retiring
  /\ log' = Add(g, C(Vot(g) \ {Lv}, Lrn(g)))                 \* @rule clean-stop.4 removed
  /\ UNCHANGED <<ph, begun, cut, saw, lms, has, cmt, ldr, xfer, msgs, gok, held, fault, ncut, ncrash>>

\* The leaver hands away each group it leads (HEAL 0 pick 15), only to a
\* voter that does not say retiring.
HandOver(g, l, t) ==
  /\ l = ldr[g]                                              \* @rule line:the-leader-heals
  /\ l = Lv                                                  \* @rule line:leaver-hands-over
  /\ ph[l] = "stop"                                          \* @rule meta-members.1
  /\ xfer[g] = 0                                             \* @rule line:one-hand-over
  /\ t \in Vot(g) \ {l}                                      \* @rule handback.2
  /\ ~Ret(l, t)                                              \* @rule planner-hints.6
  /\ Ans(l, t)                                               \* @rule line:hand-to-caught-up
  /\ xfer' = [xfer EXCEPT ![g] = t]                          \* @rule planner-hints.6 hands over
  /\ UNCHANGED <<ph, begun, cut, saw, lms, log, has, cmt, ldr, msgs, gok, held, fault, ncut, ncrash>>

\* A write reaches the group's leader, at any step and without end. A
\* leader with a hand-over in flight refuses it (slice 1's moved); one that
\* has appended its own removal takes no new write.
Write(g, l) ==
  /\ Writes                                                  \* env
  /\ l = ldr[g]                                              \* env
  /\ Window = 0 \/ Len(log[g]) < cmt[g] + Window             \* env: the clients' window
  /\ ph[l] # "stop"                                          \* @rule line:stop-takes-no-ask
  /\ xfer[g] = 0                                             \* @rule line:hand-over-refuses
  /\ l \in LVot(g)                                           \* @rule clean-stop.6
  /\ log' = Add(g, W)                                        \* env
  /\ UNCHANGED <<ph, begun, cut, saw, lms, has, cmt, ldr, xfer, msgs, gok, held, fault, ncut, ncrash>>

\* The leaver, a follower, asks the group's leader whether it may go
\* (LAYERS 8.9: a leaving follower must ask the leader).
GoAsk(g, l) ==
  /\ ph[Lv] = "stop"                                         \* @rule clean-stop.2 a leaver
  /\ g \in Mine                                              \* @rule clean-stop.2 a group it is in
  /\ gok[g] = 0                                              \* @rule line:ask-once
  /\ l = ldr[g]                                              \* @rule line:ask-the-leader
  /\ l # Lv                                                  \* @rule line:ask-the-leader not itself
  /\ Lk(Lv, l)                                               \* env
  /\ ~\E x \in msgs : x.g = g                                \* @rule line:ask-once in flight
  /\ msgs' = msgs \cup {[t |-> "ask", g |-> g, s |-> Lv, d |-> l, i |-> 0]}   \* @rule clean-stop.2 asks
  /\ UNCHANGED <<ph, begun, cut, saw, lms, log, has, cmt, ldr, xfer, gok, held, fault, ncut, ncrash>>

\* The leader says yes once, in its own view, the voters left have the
\* config, can commit without the leaver, and hold every committed entry.
\* Its yes names the least index the voters left hold.
GoAnswer(x) ==
  /\ x.t = "ask"
  /\ x.d = ldr[x.g]                                          \* @rule line:the-leader-answers
  /\ Lk(x.d, Lv)                                             \* env
  /\ Lv \in saw[x.d]                                          \* env: the retiring ping, sent first on the link, came first
  /\ ~Pending(x.g)                                           \* @rule clean-stop.2 the new config
  /\ Maj({v \in Vot(x.g) \ {Lv} : Ans(x.d, v)}, Vot(x.g))    \* @rule clean-stop.2 can commit without it
  /\ "nohold" \notin Fix => \A v \in Left(x.g, x.d) : Hold(x.g, v) >= cmt[x.g]   \* @rule clean-stop.2 hold every committed entry
  /\ Lv \notin Vot(x.g) \/ ~Heals(x.g, x.d)                   \* @rule clean-stop.1 healed, or no spare
  /\ msgs' = (msgs \ {x}) \cup {[t |-> "ok", g |-> x.g, s |-> x.d, d |-> Lv, i |-> LeftHold(x.g, x.d)]}   \* @rule clean-stop.2 answers
  /\ UNCHANGED <<ph, begun, cut, saw, lms, log, has, cmt, ldr, xfer, gok, held, fault, ncut, ncrash>>

\* The leaver takes the yes and keeps the index it names.
GoTake(x) ==
  /\ x.t = "ok"
  /\ ph[Lv] = "stop"                                         \* @rule line:a-leaver-takes
  /\ gok' = [gok EXCEPT ![x.g] = x.i]                        \* @rule clean-stop.2 may go
  /\ msgs' = msgs \ {x}                                      \* @rule line:taken
  /\ UNCHANGED <<ph, begun, cut, saw, lms, log, has, cmt, ldr, xfer, held, fault, ncut, ncrash>>

\* "goindex": a yes whose index is below the leaver's own copy no longer
\* holds (the leaver took entries since), so it drops it and asks again.
\* The lean: from that drop its copy of g holds (takes no append).
GoAgain(g) ==
  /\ "goindex" \in Fix                                       \* env
  /\ ph[Lv] = "stop"                                         \* @rule line:fix-go-index a leaver
  /\ gok[g] > 0                                              \* @rule line:fix-go-index a yes held
  /\ Hold(g, Lv) > gok[g]                                    \* @rule line:fix-go-index again
  /\ gok' = [gok EXCEPT ![g] = 0]                            \* @rule line:fix-go-index dropped
  /\ held' = [held EXCEPT ![g] = "lean" \in Fix]             \* @rule line:lean-holds once dropped
  /\ UNCHANGED <<ph, begun, cut, saw, lms, log, has, cmt, ldr, xfer, msgs, fault, ncut, ncrash>>

\* The lean's end: again.ms passes and the hold ends; the copy takes
\* appends again (and a yes it holds then drops at its next append).
AgainMs(g) ==
  /\ "again" \in Fix                                         \* env
  /\ held[g]                                                 \* @rule line:lean-again a hold
  /\ Timed => Stalled(g)                                     \* env: again.ms outlasts a yes's round trip ("The world")
  /\ held' = [held EXCEPT ![g] = FALSE]                      \* @rule line:lean-again ends it
  /\ UNCHANGED <<ph, begun, cut, saw, lms, log, has, cmt, ldr, xfer, msgs, gok, fault, ncut, ncrash>>

\* clean-stop.2: the leaver exits once every group it is in said yes, and
\* it leads none.
Exit ==
  /\ ph[Lv] = "stop"                                         \* @rule clean-stop.2 a leaver
  /\ \A g \in Mine : gok[g] > 0                              \* @rule clean-stop.2 every group
  /\ "goindex" \in Fix => \A g \in Mine : Hold(g, Lv) <= gok[g]   \* @rule line:fix-go-index
  /\ \A g \in Grp : ldr[g] # Lv                              \* @rule line:hands-every-group-away
  /\ GoDown(Lv, "out")
  /\ UNCHANGED <<begun, cut, saw, lms, log, cmt, gok, held, fault, ncut, ncrash>>

\* clean-stop.3: at leave.ms, a leaver that nothing can carry a group
\* without stops as a crash would; otherwise it waits.
CrashStop(g) ==
  /\ ph[Lv] = "stop"                                         \* @rule clean-stop.3 a leaver
  /\ lms                                                     \* @rule clean-stop.3 at leave.ms
  /\ g \in Mine                                              \* @rule clean-stop.3 a group it is in
  /\ Lv \in LOwn(g)                                          \* @rule clean-stop.3 a voter there
  /\ ~Carry(g)                                               \* @rule clean-stop.3 nothing can carry it
  /\ GoDown(Lv, "down")
  /\ UNCHANGED <<begun, cut, saw, lms, log, cmt, gok, held, fault, ncut, ncrash>>

\* MUTATE-END

(***************************************************************************)
(* Raft, cut down (the port's; not mutated). As Leave.tla, but a copy the *)
(* leaver holds takes no append (Takes, above).                           *)
(***************************************************************************)

Own(g, m) == IF has[g][m] = 0 THEN {} ELSE CfgAt(g, has[g][m]).v
Leaving(g, m) ==
  /\ has[g][m] > 0
  /\ Last(g, has[g][m], "c") > cmt[g]
  /\ Last(g, has[g][m], "c") > 1
  /\ m \in CfgAt(g, Last(g, has[g][m], "c") - 1).v
Elect(g, c) ==
  /\ ldr[g] = 0
  /\ Up(c)
  /\ c \in Own(g, c) \/ Leaving(g, c)
  /\ Maj({v \in Own(g, c) : Ans(c, v) /\ has[g][v] <= has[g][c]}, Own(g, c))
  /\ ldr' = [ldr EXCEPT ![g] = c]
  /\ log' = [log EXCEPT ![g] = SubSeq(@, 1, has[g][c])]
  /\ has' = [has EXCEPT ![g] = [m \in M |-> Min(@[m], has[g][c])]]
  /\ cmt' = [cmt EXCEPT ![g] = Min(@, has[g][c])]
  /\ UNCHANGED <<ph, begun, cut, saw, lms, xfer, msgs, gok, held, fault, ncut, ncrash>>

StepDown(g) ==
  /\ ldr[g] # 0
  /\ \/ ldr[g] \notin Vot(g) \cup LVot(g)
     \/ ~Maj({v \in LVot(g) : Ans(ldr[g], v)}, LVot(g))
  /\ has' = [has EXCEPT ![g][ldr[g]] = Len(log[g])]
  /\ ldr' = [ldr EXCEPT ![g] = 0]
  /\ xfer' = [xfer EXCEPT ![g] = 0]
  /\ UNCHANGED <<ph, begun, cut, saw, lms, log, cmt, msgs, gok, held, fault, ncut, ncrash>>

Replicate(g, f) ==
  /\ ldr[g] # 0
  /\ f # ldr[g]
  /\ Ans(ldr[g], f)
  /\ f \in Vot(g) \cup Lrn(g) \cup LVot(g) \cup CfgAt(g, Len(log[g])).l
  /\ has[g][f] < Len(log[g])
  /\ Takes(g, f)
  /\ has' = [has EXCEPT ![g][f] = Len(log[g])]
  /\ UNCHANGED <<ph, begun, cut, saw, lms, log, cmt, ldr, xfer, msgs, gok, held, fault, ncut, ncrash>>

Agreed(g) == {k \in cmt[g]..Len(log[g]) : Maj({v \in M : Hold(g, v) >= k}, LVot(g))}
Commit(g) ==
  /\ ldr[g] # 0
  /\ \E k \in Agreed(g) : k > cmt[g]
  /\ cmt' = [cmt EXCEPT ![g] = CHOOSE k \in Agreed(g) : \A j \in Agreed(g) : j <= k]
  /\ UNCHANGED <<ph, begun, cut, saw, lms, log, has, ldr, xfer, msgs, gok, held, fault, ncut, ncrash>>

CanReach(g) ==
  /\ xfer[g] # 0
  /\ ldr[g] # 0
  /\ xfer[g] \in LVot(g)
  /\ Ans(ldr[g], xfer[g])
  /\ Maj({v \in Vot(g) : Ans(xfer[g], v)}, Vot(g))
XferWin(g) ==
  /\ CanReach(g)
  /\ has[g][xfer[g]] = Len(log[g])
  /\ has' = [has EXCEPT ![g][ldr[g]] = Len(log[g])]
  /\ ldr' = [ldr EXCEPT ![g] = xfer[g]]
  /\ xfer' = [xfer EXCEPT ![g] = 0]
  /\ UNCHANGED <<ph, begun, cut, saw, lms, log, cmt, msgs, gok, held, fault, ncut, ncrash>>
XferAbort(g) ==
  /\ xfer[g] # 0
  /\ ~CanReach(g)
  /\ xfer' = [xfer EXCEPT ![g] = 0]
  /\ UNCHANGED <<ph, begun, cut, saw, lms, log, has, cmt, ldr, msgs, gok, held, fault, ncut, ncrash>>

(***************************************************************************)
(* The log's window (not mutated). Every read of an index in this spec is *)
(* an order between two indexes, or the config or placement entry last at *)
(* or before one. So a write entry that no index sits on can be merged    *)
(* away, and every index above it moved down one, with no read changed.   *)
(* Norm does it for every such entry at once, and sets the leader's own   *)
(* has, which nothing reads while it leads, to the log's end. A state     *)
(* with nothing to merge is canonical; every other step needs one.        *)
(***************************************************************************)

Fixed(g) == IF ldr[g] = 0 THEN has[g] ELSE [has[g] EXCEPT ![ldr[g]] = Len(log[g])]
Seen(g) == {Fixed(g)[m] : m \in M} \cup {cmt[g], Len(log[g]), gok[g]}
           \cup {x.i : x \in {y \in msgs : y.g = g}}
Kept(g) == {k \in 1..Len(log[g]) : log[g][k].t # "w" \/ k \in Seen(g)}
Rank(g, k) == Cardinality({j \in Kept(g) : j <= k})
Canon == \A g \in Grp : Kept(g) = 1..Len(log[g]) /\ Fixed(g) = has[g]
Norm ==
  /\ ~Canon
  /\ log' = [g \in Grp |-> [i \in 1..Cardinality(Kept(g)) |->
               log[g][CHOOSE k \in Kept(g) : Rank(g, k) = i]]]
  /\ has' = [g \in Grp |-> [m \in M |-> Rank(g, Fixed(g)[m])]]
  /\ cmt' = [g \in Grp |-> Rank(g, cmt[g])]
  /\ gok' = [g \in Grp |-> Rank(g, gok[g])]
  /\ msgs' = {[x EXCEPT !.i = Rank(x.g, x.i)] : x \in msgs}
  /\ UNCHANGED <<ph, begun, cut, saw, lms, ldr, xfer, held, fault, ncut, ncrash>>

(***************************************************************************)
(* The world (not mutated).                                                *)
(***************************************************************************)

Begin ==
  /\ ~begun
  /\ ph[Lv] = "run"
  /\ ph' = [ph EXCEPT ![Lv] = "stop"]
  /\ begun' = TRUE
  /\ UNCHANGED <<cut, saw, lms, log, has, cmt, ldr, xfer, msgs, gok, held, fault, ncut, ncrash>>

Ping(a, b) ==
  /\ a # b
  /\ Up(a) /\ Up(b) /\ Lk(a, b)
  /\ (ph[a] = "stop") # (a \in saw[b])
  /\ saw' = [saw EXCEPT ![b] = IF ph[a] = "stop" THEN @ \cup {a} ELSE @ \ {a}]
  /\ UNCHANGED <<ph, begun, cut, lms, log, has, cmt, ldr, xfer, msgs, gok, held, fault, ncut, ncrash>>

\* The leave's own steps (CrashStop, which waits for leave.ms, aside).
Moves ==
  \/ \E g \in Grp, l, r, s \in M : Place(g, l, r, s)
  \/ \E g \in Grp, l, s \in M : AddLearner(g, l, s) \/ Promote(g, l, s) \/ PromoteOnly(g, l, s)
  \/ \E g \in Grp, l, r \in M : Remove(g, l, r) \/ RemoveDead(g, l, r)
  \/ \E g \in Grp, l \in M : RemoveTwo(g, l)
  \/ \E g \in Grp, l, t \in M : HandOver(g, l, t)
  \/ \E g \in Grp, l \in M : GoAsk(g, l)
  \/ \E x \in msgs : GoAnswer(x) \/ GoTake(x)
  \/ \E g \in Grp : GoAgain(g)
  \/ Exit

\* leave.ms. Timed: it is longer than a leave takes when nothing is wrong,
\* so it passes only while the leave is held up: none of the leave's own
\* steps can run, no ping is on its way, no learner that answers its
\* leader is catching up (a promotion waits on it), and no config or
\* placement entry waits on copies that answer and take appends (it would
\* commit within a round trip). Raft's other steps are not waited on:
\* under steady writes they never end. Untimed: any time after the leave
\* began, as Leave.tla.
CatchingUp == \E g \in Grp : ldr[g] # 0 /\ \E m \in Lrn(g) : Ans(ldr[g], m) /\ Hold(g, m) < cmt[g]
ConfigWaits == \E g \in Grp :
  /\ ldr[g] # 0
  /\ Pending(g)
  /\ Maj({v \in LVot(g) : Ans(ldr[g], v) /\ Takes(g, v)}, LVot(g))
Pings == \E a, b \in M : Ping(a, b)
LeaveMs ==
  /\ ph[Lv] = "stop"
  /\ ~lms
  /\ Timed => ~ENABLED <<Moves>>_vars /\ ~ENABLED Pings /\ ~CatchingUp /\ ~ConfigWaits
  /\ lms' = TRUE
  /\ UNCHANGED <<ph, begun, cut, saw, log, has, cmt, ldr, xfer, msgs, gok, held, fault, ncut, ncrash>>

Stale(x) ==
  /\ \/ x.t = "ask" /\ x.d # ldr[x.g]
     \/ x.t = "ok" /\ ph[Lv] # "stop"
  /\ msgs' = msgs \ {x}
  /\ UNCHANGED <<ph, begun, cut, saw, lms, log, has, cmt, ldr, xfer, gok, held, fault, ncut, ncrash>>

\* The variant "liftyes": the hold ends once a yes is taken.
LiftAtYes(g) ==
  /\ "liftyes" \in Fix
  /\ held[g]
  /\ gok[g] > 0
  /\ held' = [held EXCEPT ![g] = FALSE]
  /\ UNCHANGED <<ph, begun, cut, saw, lms, log, has, cmt, ldr, xfer, msgs, gok, fault, ncut, ncrash>>

Cut(p) ==
  /\ ncut < MaxCut
  /\ p \notin cut
  /\ cut' = cut \cup {p}
  /\ ncut' = ncut + 1
  /\ fault' = TRUE
  /\ msgs' = {x \in msgs : {x.s, x.d} # p}
  /\ UNCHANGED <<ph, begun, saw, lms, log, has, cmt, ldr, xfer, gok, held, ncrash>>

Mend(p) ==
  /\ p \in cut
  /\ cut' = cut \ {p}
  /\ UNCHANGED <<ph, begun, saw, lms, log, has, cmt, ldr, xfer, msgs, gok, held, fault, ncut, ncrash>>

Crash(m) ==
  /\ ncrash < MaxCrash
  /\ m # Lv
  /\ Up(m)
  /\ ncrash' = ncrash + 1
  /\ fault' = TRUE
  /\ GoDown(m, "down")
  /\ UNCHANGED <<begun, cut, saw, lms, log, cmt, gok, held, ncut>>

\* A machine down starts again with its disk, as a new process: it says
\* nothing and holds nothing back.
Restart(m) ==
  /\ m \in Back
  /\ ph[m] = "down"
  /\ ph' = [ph EXCEPT ![m] = "run"]
  /\ held' = IF m = Lv THEN [g \in Grp |-> FALSE] ELSE held
  /\ UNCHANGED <<begun, cut, saw, lms, log, has, cmt, ldr, xfer, msgs, gok, fault, ncut, ncrash>>

Arrive(m) ==
  /\ ph[m] = "off"
  /\ ph' = [ph EXCEPT ![m] = "run"]
  /\ UNCHANGED <<begun, cut, saw, lms, log, has, cmt, ldr, xfer, msgs, gok, held, fault, ncut, ncrash>>

Init ==
  /\ ph = [m \in M |-> IF m \in Late THEN "off" ELSE "run"]
  /\ begun = FALSE
  /\ cut = {}
  /\ saw = [m \in M |-> {}]
  /\ lms = FALSE
  /\ log = [g \in Grp |-> <<C(V0[g], L0[g]), P(V0[g] \cup L0[g])>>]
  /\ has = [g \in Grp |-> [m \in M |-> IF m \in V0[g] \cup L0[g] THEN 2 ELSE 0]]
  /\ cmt = [g \in Grp |-> 2]
  /\ ldr = [g \in Grp |-> Lead0[g]]
  /\ xfer = [g \in Grp |-> 0]
  /\ msgs = {}
  /\ gok = [g \in Grp |-> 0]
  /\ held = [g \in Grp |-> FALSE]
  /\ fault = FALSE
  /\ ncut = 0
  /\ ncrash = 0

Design ==
  \/ \E g \in Grp, l, r, s \in M : Place(g, l, r, s)
  \/ \E g \in Grp, l, s \in M : AddLearner(g, l, s) \/ Promote(g, l, s) \/ PromoteOnly(g, l, s)
  \/ \E g \in Grp, l, r \in M : Remove(g, l, r) \/ RemoveDead(g, l, r)
  \/ \E g \in Grp, l \in M : RemoveTwo(g, l)
  \/ \E g \in Grp, l, t \in M : HandOver(g, l, t)
  \/ \E g \in Grp, l \in M : GoAsk(g, l)
  \/ \E x \in msgs : GoAnswer(x) \/ GoTake(x)
  \/ \E g \in Grp : GoAgain(g) \/ AgainMs(g)
  \/ Exit
  \/ \E g \in Grp : CrashStop(g)
Raft ==
  \/ \E g \in Grp, c \in M : Elect(g, c)
  \/ \E g \in Grp : StepDown(g) \/ Commit(g) \/ XferWin(g) \/ XferAbort(g)
  \/ \E g \in Grp, f \in M : Replicate(g, f)
Timers ==
  \/ \E a, b \in M : Ping(a, b)
  \/ LeaveMs
  \/ \E x \in msgs : Stale(x)
  \/ \E g \in Grp : LiftAtYes(g)
Calm == Design \/ Raft \/ Timers
World ==
  \/ Begin
  \/ \E g \in Grp, l \in M : Write(g, l)
  \/ \E p \in Pairs : Cut(p) \/ Mend(p)
  \/ \E m \in M : Crash(m) \/ Restart(m) \/ Arrive(m)

Next == Norm \/ (Canon /\ (Calm \/ World))
Spec == Init /\ [][Next]_vars

\* The changes a leader makes at its checks: healing's, and the leave's.
Heal ==
  \/ \E g \in Grp, l, r, s \in M : Place(g, l, r, s)
  \/ \E g \in Grp, l, s \in M : AddLearner(g, l, s) \/ Promote(g, l, s) \/ PromoteOnly(g, l, s)
  \/ \E g \in Grp, l, r \in M : Remove(g, l, r) \/ RemoveDead(g, l, r)
  \/ \E g \in Grp, l \in M : RemoveTwo(g, l)

\* Fair: every calm step that can run, runs; the checks a leader makes at
\* each answer (healing's changes, the yes) and the two timers are strongly
\* fair, since under steady writes they hold only at moments (one formula
\* each; the yes one a group). The messages of each group are fair on
\* their own, so one group's cannot starve another's. Writes keep coming,
\* a cut heals, and the window's merge runs. Crashes, cuts and the leave's
\* start are not fair. In FairStay a machine down may stay down for good;
\* FairSpec adds that a machine in Back starts again in the end (a crash
\* for good is the bounds' with Back empty).
FairStay ==
  /\ Spec
  /\ WF_vars(Norm)
  /\ SF_vars(Heal)
  /\ \A g \in Grp : SF_vars(\E x \in msgs : x.g = g /\ GoAnswer(x))
  /\ SF_vars(\E g \in Grp : AgainMs(g))
  /\ SF_vars(LeaveMs)
  /\ \A g \in Grp, l \in M : WF_vars(GoAsk(g, l))
  /\ \A g \in Grp, l, t \in M : WF_vars(HandOver(g, l, t))
  /\ \A g \in Grp : WF_vars(\E x \in msgs : x.g = g /\ (GoTake(x) \/ Stale(x)))
  /\ \A g \in Grp : WF_vars(GoAgain(g)) /\ WF_vars(LiftAtYes(g))
  /\ WF_vars(Exit)
  /\ \A g \in Grp : WF_vars(CrashStop(g))
  /\ \A g \in Grp, c \in M : WF_vars(Elect(g, c)) /\ WF_vars(Replicate(g, c))
  /\ \A g \in Grp : WF_vars(StepDown(g)) /\ WF_vars(Commit(g)) /\ WF_vars(XferWin(g)) /\ WF_vars(XferAbort(g))
  /\ \A a, b \in M : WF_vars(Ping(a, b))
  /\ WF_vars(\E g \in Grp, l \in M : Write(g, l))
  /\ \A p \in Pairs : WF_vars(Mend(p))
FairSpec == FairStay /\ \A m \in Back : WF_vars(Restart(m))

\* The same, but the yes only weakly fair: a leader that can say yes only
\* at moments may never say it (a variant's spec).
FairWeak ==
  /\ Spec
  /\ WF_vars(Norm)
  /\ SF_vars(Heal)
  /\ \A g \in Grp : WF_vars(\E x \in msgs : x.g = g /\ GoAnswer(x))
  /\ SF_vars(\E g \in Grp : AgainMs(g))
  /\ SF_vars(LeaveMs)
  /\ \A g \in Grp, l \in M : WF_vars(GoAsk(g, l))
  /\ \A g \in Grp, l, t \in M : WF_vars(HandOver(g, l, t))
  /\ \A g \in Grp : WF_vars(\E x \in msgs : x.g = g /\ (GoTake(x) \/ Stale(x)))
  /\ \A g \in Grp : WF_vars(GoAgain(g)) /\ WF_vars(LiftAtYes(g))
  /\ WF_vars(Exit)
  /\ \A g \in Grp : WF_vars(CrashStop(g))
  /\ \A g \in Grp, c \in M : WF_vars(Elect(g, c)) /\ WF_vars(Replicate(g, c))
  /\ \A g \in Grp : WF_vars(StepDown(g)) /\ WF_vars(Commit(g)) /\ WF_vars(XferWin(g)) /\ WF_vars(XferAbort(g))
  /\ \A a, b \in M : WF_vars(Ping(a, b))
  /\ WF_vars(\E g \in Grp, l \in M : Write(g, l))
  /\ \A p \in Pairs : WF_vars(Mend(p))

(***************************************************************************)
(* Properties. Leave.tla's, each read the same way; the window's merge is *)
(* a step that moves indexes, so the action properties that compare the   *)
(* log across a step leave it out.                                        *)
(***************************************************************************)

LeadUp == \A g \in Grp : ldr[g] # 0 => Up(ldr[g])

NoLoss == \A g \in Grp :
  Meets({v \in Vot(g) : ph[v] # "out" /\ Hold(g, v) >= cmt[g]}, Vot(g))

KeepCommitted == [][Norm \/ \A g \in Grp :
  /\ cmt'[g] >= cmt[g]
  /\ Len(log'[g]) >= cmt[g]
  /\ SubSeq(log'[g], 1, cmt[g]) = SubSeq(log[g], 1, cmt[g])]_vars

OneChange == \A g \in Grp :
  Cardinality({k \in cmt[g]+1..Len(log[g]) : log[g][k].t # "w"}) <= 1

ExitSafe == [][ph'[Lv] = "out" /\ ph[Lv] # "out" =>
  \A g \in Mine :
    /\ ldr[g] # Lv
    /\ Maj(Vot(g) \ {Lv}, Vot(g))
    /\ Maj(LVot(g) \ {Lv}, LVot(g))]_vars

NoShrink == [][\A g \in Grp :
  Len(log'[g]) > Len(log[g]) /\ log'[g][Len(log'[g])].t = "c" =>
    ~(Lv \in LVot(g) /\ Lv \notin LVot(g)' /\ Cardinality(LVot(g)) = 3)]_vars

NoPickRetiring == [][\A g \in Grp :
  (Len(log'[g]) > Len(log[g]) /\ ldr[g] # 0 /\ Lv \in saw[ldr[g]]) =>
    LET e == log'[g][Len(log'[g])]
        p == log[g][Last(g, Len(log[g]), "p")].v
        c == CfgAt(g, Len(log[g])) IN
      /\ e.t = "p" => Lv \notin e.v \ p
      /\ e.t = "c" => Lv \notin (e.v \ c.v) \cup (e.l \ (c.v \cup c.l))]_vars

NoXferToRetiring == \A g \in Grp : xfer[g] # 0 => xfer[g] \notin saw[ldr[g]] \cup {Lv}

HealSteps == [][\A g \in Grp :
  (Len(log'[g]) > Len(log[g]) /\ ldr[g] # 0 /\ log'[g][Len(log'[g])].t = "c") =>
    LET e == log'[g][Len(log'[g])]
        c == CfgAt(g, Len(log[g]))
        p == log[g][Last(g, Len(log[g]), "p")].v
        l == ldr[g] IN
      /\ \A m \in (e.v \cup e.l) \ (c.v \cup c.l) : m \in p /\ Ans(l, m)
      /\ \A m \in e.v \ c.v :
           /\ m \in c.l
           /\ Cardinality(c.v) \in {1, 3}
           /\ Hold(g, m) >= cmt[g]
           /\ Ans(l, m)]_vars

NoWriteAfterOwnRemoval == [][\A g \in Grp :
  Len(log'[g]) > Len(log[g]) /\ ldr'[g] = ldr[g] /\ log'[g][Len(log'[g])].t = "w" =>
    ldr[g] \in LVot(g)]_vars

Quiet == ~ENABLED (Norm \/ (Canon /\ Calm))
AllUp == \A m \in M : ph[m] \in {"run", "stop", "out"} \/ (ph[m] = "down" /\ m \notin Back /\ m # Lv)
Spare(g) == \E s \in M : ph[s] = "run" /\ s \notin Vot(g) \cup Lrn(g) /\ \A a \in M : s \notin saw[a]
Done ==
  /\ begun => ph[Lv] # "stop"
  /\ \A g \in Grp : Maj({v \in Vot(g) : Up(v)}, Vot(g)) =>
       /\ ldr[g] # 0
       /\ ~Pending(g)
       /\ cmt[g] = Len(log[g])
       /\ (ph[Lv] = "out" /\ Lv \in Vot(g)) => ~Spare(g)
NoStuck == (Quiet /\ AllUp /\ cut = {}) => Done

(***************************************************************************)
(* The third reading's properties.                                         *)
(***************************************************************************)

\* Question 1: on every fair run, writes never stopping, a leave ends: by
\* an exit, or by a stop as a crash (clean-stop.3).
LeaveEnds == (ph[Lv] = "stop") ~> (ph[Lv] # "stop")

\* Question 2: what a group is left with.
\* clean-stop.1: in a run with no cut and no crash, the leaver leaves a
\* group as one of its voters only while no spare is up to take its seat.
CalmThree == [][(~fault /\ ph[Lv] # "out" /\ ph'[Lv] = "out") =>
  \A g \in Mine : Lv \in Vot(g) => \A s \in M \ (Vot(g) \cup {Lv}) : ph[s] # "run"]_vars
\* clean-stop.3 and .4: in a run with no cut and no crash, a leave ends by
\* an exit, never by a stop as a crash, so no group waits for a restart.
CalmExit == ~fault => ph[Lv] # "down"
\* clean-stop.4's order: in a run with no cut and no crash, no group is
\* left without a leader by the leave (the leaver hands over first).
CalmLead == ~fault => \A g \in Grp : ldr[g] # 0
\* clean-stop.3's timing: a leaver stops as a crash only at leave.ms.
StopLate == ph[Lv] = "down" => lms
\* clean-stop.5's timing: a voter other than the leaver leaves a config of
\* three voters or fewer only at leave.ms.
RemovedLate == [][\A g \in Grp :
  (Len(log'[g]) > Len(log[g]) /\ log'[g][Len(log'[g])].t = "c") =>
    LET e == log'[g][Len(log'[g])]
        c == CfgAt(g, Len(log[g])) IN
      (Cardinality(c.v) <= 3 /\ (c.v \ {Lv}) \ e.v # {}) => lms]_vars

(***************************************************************************)
(* Reach checks: each says a goal is never reached; TLC must find it       *)
(* violated.                                                               *)
(***************************************************************************)
\* A leave finishes under steady writes.
NotLeft == ph[Lv] # "out"
\* The lean's cost: the leaver holds and the group commits nothing, its
\* other voters not a majority that answers.
NotStalled == ~\E g \in Grp : held[g] /\ Stalled(g)
\* A group done and holding while the leaver waits on its other group.
NotHeldDone == ~\E g, h \in Grp : held[g] /\ gok[g] > 0 /\ gok[h] = 0
\* The leaver gone and swapped out for the spare.
NotSwapped == ~(ph[Lv] = "out" /\ \A g \in Mine : Lv \notin Vot(g) /\ Cardinality(Vot(g)) = 3)
\* A leaver that dropped a yes and held exits.
NotHeldLeft == ~(ph[Lv] = "out" /\ \E g \in Grp : held[g])
=============================================================================
