------------------------------- MODULE Leave -------------------------------
(***************************************************************************)
(* A clean stop behind a partition: spec/HEAL.md 5.2 item 4, the leave     *)
(* (HEAL 2.7, LAYERS 8.9 B).                                               *)
(*                                                                         *)
(* One machine, Lv, leaves for good. It says retiring in its pings; every *)
(* group it is in heals around it (HEAL 2.5); it hands away each group it *)
(* leads; it exits once, in every group, the voters left have the config, *)
(* can commit without it and hold every committed entry (clean-stop.2),   *)
(* or, at leave.ms, stops as a crash would when nothing can carry a group *)
(* without it (clean-stop.3). Each fact it acts on comes to it by a       *)
(* message: a ping, an append, the leader's answer to its ask.            *)
(*                                                                         *)
(* Raft is cut down to what the properties read (README, "The world"):    *)
(* one log a group, each copy holding a prefix of it; a copy uses the     *)
(* newest config it holds, as Raft's one-at-a-time changes do; healing    *)
(* reads the committed one.                                                *)
(*                                                                         *)
(* Lines marked "@rule <id>" hold a ledger rule; "line:" names a line     *)
(* that is part of how a rule is carried out. Fix names the fixes a       *)
(* variant turns on (README, "What the model found").                     *)
(***************************************************************************)
EXTENDS Naturals, Sequences, FiniteSets

CONSTANTS
  N,          \* machines 1..N
  Shape,      \* the groups: "one", "two" or "solo" (below)
  Lead1,      \* the first group's first leader
  Lead2,      \* the second group's, in "two"
  Lv,         \* the leaver
  Late,       \* machines that start later (a spare that shows up)
  Back,       \* machines that may start again after a crash or a stop
  MaxW,       \* writes, at any group
  MaxCut,     \* link cuts (each may heal)
  MaxCrash,   \* crashes of machines other than the leaver
  Fix         \* the fixes on: "goindex", "deadask", "majhold"

M == 1..N
\* "one": one group on machines 1 to 3. "two": two groups, on 1 to 3 and on
\* 1, 3 and 4, so each is the other's spare. "solo": one group whose only
\* voter is 1, with 2 a learner.
V0 == CASE Shape = "one" -> <<{1, 2, 3}>>
        [] Shape = "two" -> <<{1, 2, 3}, {1, 3, 4}>>
        [] Shape = "solo" -> <<{1}>>
L0 == IF Shape = "solo" THEN <<{2}>> ELSE [g \in DOMAIN V0 |-> {}]
Lead0 == IF Shape = "two" THEN <<Lead1, Lead2>> ELSE <<Lead1>>
Grp == DOMAIN V0
\* The links that may be cut. In "two" only the leaver's: the question
\* there is a leaver cut off from part of its groups.
Pairs == IF Shape = "two" THEN {{Lv, m} : m \in M \ {Lv}}
         ELSE {{a, b} : a \in M, b \in M} \ {{a} : a \in M}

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
  nw, ncut, ncrash   \* the world's budgets

vars == <<ph, begun, cut, saw, lms, log, has, cmt, ldr, xfer, msgs, gok, nw, ncut, ncrash>>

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
\* written; with "majhold", those that answer leader l (which the yes
\* needs to be a majority).
Left(g, l) == IF "majhold" \in Fix THEN {v \in Vot(g) \ {Lv} : Ans(l, v)} ELSE Vot(g) \ {Lv}
\* The least that they hold.
LeftHold(g, l) == MinOf({Hold(g, v) : v \in Left(g, l)})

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
\* picked. (Second reading: the first form waited whenever the placement
\* left the leaver out, also once the spare it names had died.)
Heals(g, l) ==
  \/ \E s \in Plc(g) \ Vot(g) : Ans(l, s)                      \* @rule healing-self.15 placed, and live
  \/ \E s \in M \ Plc(g) : ~Ret(l, s) /\ Ans(l, s)            \* @rule healing-self.16 a spare it reaches

\* HEAL 2.5 steps 1 to 3: a placed machine said it is retiring, or is gone
\* (silent past evict.after, as a machine that left for good always comes
\* to be; the model takes no other gone, README "What it leaves out"); the leader
\* picks a machine not placed, which its own link reaches, and writes the
\* new placement into the log before any add.
Place(g, l, r, s) ==
  /\ l = ldr[g]                                              \* @rule line:the-leader-heals
  /\ ~Pending(g)                                             \* @rule line:one-change
  /\ r \in Plc(g)                                            \* @rule healing-self.15 placed
  /\ Ret(l, r) \/ ph[r] = "out"                              \* @rule healing-self.15 said retiring, or gone
  /\ s \notin Plc(g)                                         \* @rule healing-self.15 not placed
  /\ ~Ret(l, s)                                              \* @rule meta-members.2
  /\ Ans(l, s)                                               \* @rule healing-self.16
  /\ log' = Add(g, P((Plc(g) \ {r}) \cup {s}))               \* @rule healing-self.15 written first
  /\ UNCHANGED <<ph, begun, cut, saw, lms, has, cmt, ldr, xfer, msgs, gok, nw, ncut, ncrash>>

\* Step 4: add a placed machine as a learner.
AddLearner(g, l, s) ==
  /\ l = ldr[g]                                              \* @rule line:the-leader-heals
  /\ ~Pending(g)                                             \* @rule line:one-change
  /\ s \in Plc(g)                                            \* @rule healing-self.15 adds the placed
  /\ s \notin Vot(g) \cup Lrn(g)                             \* @rule healing-self.1
  /\ ~Ret(l, s)                                              \* @rule meta-members.2
  /\ Ans(l, s)                                               \* @rule healing-self.16
  /\ log' = Add(g, C(Vot(g), Lrn(g) \cup {s}))               \* @rule healing-self.2
  /\ UNCHANGED <<ph, begun, cut, saw, lms, has, cmt, ldr, xfer, msgs, gok, nw, ncut, ncrash>>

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
  /\ UNCHANGED <<ph, begun, cut, saw, lms, has, cmt, ldr, xfer, msgs, gok, nw, ncut, ncrash>>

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
  /\ UNCHANGED <<ph, begun, cut, saw, lms, has, cmt, ldr, xfer, msgs, gok, nw, ncut, ncrash>>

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
  /\ UNCHANGED <<ph, begun, cut, saw, lms, has, cmt, ldr, xfer, msgs, gok, nw, ncut, ncrash>>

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
  /\ UNCHANGED <<ph, begun, cut, saw, lms, has, cmt, ldr, xfer, msgs, gok, nw, ncut, ncrash>>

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
  /\ UNCHANGED <<ph, begun, cut, saw, lms, has, cmt, ldr, xfer, msgs, gok, nw, ncut, ncrash>>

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
  /\ UNCHANGED <<ph, begun, cut, saw, lms, log, has, cmt, ldr, msgs, gok, nw, ncut, ncrash>>

\* A write reaches the group's leader. A leader with a hand-over in flight
\* refuses it (slice 1's moved); one that has appended its own removal
\* takes no new write.
Write(g, l) ==
  /\ nw < MaxW                                               \* env
  /\ l = ldr[g]                                              \* env
  /\ ph[l] # "stop"                                          \* @rule line:stop-takes-no-ask
  /\ xfer[g] = 0                                             \* @rule line:hand-over-refuses
  /\ l \in LVot(g)                                           \* @rule clean-stop.6
  /\ log' = Add(g, W)                                        \* env
  /\ nw' = nw + 1                                            \* env
  /\ UNCHANGED <<ph, begun, cut, saw, lms, has, cmt, ldr, xfer, msgs, gok, ncut, ncrash>>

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
  /\ UNCHANGED <<ph, begun, cut, saw, lms, log, has, cmt, ldr, xfer, gok, nw, ncut, ncrash>>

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
  /\ \A v \in Left(x.g, x.d) : Hold(x.g, v) >= cmt[x.g]       \* @rule clean-stop.2 hold every committed entry
  /\ Lv \notin Vot(x.g) \/ ~Heals(x.g, x.d)                   \* @rule clean-stop.1 healed, or no spare
  /\ msgs' = (msgs \ {x}) \cup {[t |-> "ok", g |-> x.g, s |-> x.d, d |-> Lv, i |-> LeftHold(x.g, x.d)]}   \* @rule clean-stop.2 answers
  /\ UNCHANGED <<ph, begun, cut, saw, lms, log, has, cmt, ldr, xfer, gok, nw, ncut, ncrash>>

\* The leaver takes the yes and keeps the index it names.
GoTake(x) ==
  /\ x.t = "ok"
  /\ ph[Lv] = "stop"                                         \* @rule line:a-leaver-takes
  /\ gok' = [gok EXCEPT ![x.g] = x.i]                        \* @rule clean-stop.2 may go
  /\ msgs' = msgs \ {x}                                      \* @rule line:taken
  /\ UNCHANGED <<ph, begun, cut, saw, lms, log, has, cmt, ldr, xfer, nw, ncut, ncrash>>

\* With the fix "goindex": a yes whose index is below the leaver's own copy
\* no longer holds (the leaver took entries since), so it asks again.
GoAgain(g) ==
  /\ "goindex" \in Fix                                       \* env
  /\ ph[Lv] = "stop"                                         \* @rule line:fix-go-index a leaver
  /\ gok[g] > 0                                              \* @rule line:fix-go-index a yes held
  /\ Hold(g, Lv) > gok[g]                                    \* @rule line:fix-go-index again
  /\ gok' = [gok EXCEPT ![g] = 0]                            \* @rule line:fix-go-index dropped
  /\ UNCHANGED <<ph, begun, cut, saw, lms, log, has, cmt, ldr, xfer, msgs, nw, ncut, ncrash>>

\* clean-stop.2: the leaver exits once every group it is in said yes, and
\* it leads none.
Exit ==
  /\ ph[Lv] = "stop"                                         \* @rule clean-stop.2 a leaver
  /\ \A g \in Mine : gok[g] > 0                              \* @rule clean-stop.2 every group
  /\ "goindex" \in Fix => \A g \in Mine : Hold(g, Lv) <= gok[g]   \* @rule line:fix-go-index
  /\ \A g \in Grp : ldr[g] # Lv                              \* @rule line:hands-every-group-away
  /\ GoDown(Lv, "out")
  /\ UNCHANGED <<begun, cut, saw, lms, log, cmt, gok, nw, ncut, ncrash>>

\* clean-stop.3: at leave.ms, a leaver that nothing can carry a group
\* without stops as a crash would; otherwise it waits.
CrashStop(g) ==
  /\ ph[Lv] = "stop"                                         \* @rule clean-stop.3 a leaver
  /\ lms                                                     \* @rule clean-stop.3 at leave.ms
  /\ g \in Mine                                              \* @rule clean-stop.3 a group it is in
  /\ Lv \in LOwn(g)                                          \* @rule clean-stop.3 a voter there
  /\ ~Carry(g)                                               \* @rule clean-stop.3 nothing can carry it
  /\ GoDown(Lv, "down")
  /\ UNCHANGED <<begun, cut, saw, lms, log, cmt, gok, nw, ncut, ncrash>>

\* MUTATE-END

(***************************************************************************)
(* Raft, cut down (the port's; not mutated).                              *)
(***************************************************************************)

\* The voters of the newest config in m's own copy.
Own(g, m) == IF has[g][m] = 0 THEN {} ELSE CfgAt(g, has[g][m]).v
\* m's copy ends with a config entry, not yet committed, that removes m:
\* m is still a voter until that entry commits, as in the port, where a
\* config takes effect once applied (second reading; see the README).
Leaving(g, m) ==
  /\ has[g][m] > 0
  /\ Last(g, has[g][m], "c") > cmt[g]
  /\ Last(g, has[g][m], "c") > 1
  /\ m \in CfgAt(g, Last(g, has[g][m], "c") - 1).v
\* An election: c, a voter of the newest config in its own copy (or one
\* whose removal there is not committed), wins with a majority of that
\* config's voters that answer it and hold no more than it does. Entries
\* past c's copy are dropped from the log (they were never committed,
\* unless a property below fails).
Elect(g, c) ==
  /\ ldr[g] = 0
  /\ Up(c)
  /\ c \in Own(g, c) \/ Leaving(g, c)
  /\ Maj({v \in Own(g, c) : Ans(c, v) /\ has[g][v] <= has[g][c]}, Own(g, c))
  /\ ldr' = [ldr EXCEPT ![g] = c]
  /\ log' = [log EXCEPT ![g] = SubSeq(@, 1, has[g][c])]
  /\ has' = [has EXCEPT ![g] = [m \in M |-> Min(@[m], has[g][c])]]
  /\ cmt' = [cmt EXCEPT ![g] = Min(@, has[g][c])]
  /\ UNCHANGED <<ph, begun, cut, saw, lms, xfer, msgs, gok, nw, ncut, ncrash>>

\* Check quorum: a leader that no majority of its newest config answers,
\* or that has committed its own removal, steps down.
StepDown(g) ==
  /\ ldr[g] # 0
  /\ \/ ldr[g] \notin Vot(g) \cup LVot(g)
     \/ ~Maj({v \in LVot(g) : Ans(ldr[g], v)}, LVot(g))
  /\ has' = [has EXCEPT ![g][ldr[g]] = Len(log[g])]
  /\ ldr' = [ldr EXCEPT ![g] = 0]
  /\ xfer' = [xfer EXCEPT ![g] = 0]
  /\ UNCHANGED <<ph, begun, cut, saw, lms, log, cmt, msgs, gok, nw, ncut, ncrash>>

\* An append and its answer: f takes the leader's whole log. The leader
\* sends to every member of its committed config and of the newest.
Replicate(g, f) ==
  /\ ldr[g] # 0
  /\ f # ldr[g]
  /\ Ans(ldr[g], f)
  /\ f \in Vot(g) \cup Lrn(g) \cup LVot(g) \cup CfgAt(g, Len(log[g])).l
  /\ has[g][f] < Len(log[g])
  /\ has' = [has EXCEPT ![g][f] = Len(log[g])]
  /\ UNCHANGED <<ph, begun, cut, saw, lms, log, cmt, ldr, xfer, msgs, gok, nw, ncut, ncrash>>

\* The leader's commit index: the highest index a majority of its newest
\* config's voters hold (one change at a time, so a majority of the newest
\* meets every majority of the one before).
Agreed(g) == {k \in cmt[g]..Len(log[g]) : Maj({v \in M : Hold(g, v) >= k}, LVot(g))}
Commit(g) ==
  /\ ldr[g] # 0
  /\ \E k \in Agreed(g) : k > cmt[g]
  /\ cmt' = [cmt EXCEPT ![g] = CHOOSE k \in Agreed(g) : \A j \in Agreed(g) : j <= k]
  /\ UNCHANGED <<ph, begun, cut, saw, lms, log, has, ldr, xfer, msgs, gok, nw, ncut, ncrash>>

\* The hand-over's target is a voter of the newest config, reachable, and
\* a majority answers it.
CanReach(g) ==
  /\ xfer[g] # 0
  /\ ldr[g] # 0
  /\ xfer[g] \in LVot(g)
  /\ Ans(ldr[g], xfer[g])
  /\ Maj({v \in Vot(g) : Ans(xfer[g], v)}, Vot(g))
\* Once the leader has caught it up, it wins at once.
XferWin(g) ==
  /\ CanReach(g)
  /\ has[g][xfer[g]] = Len(log[g])
  /\ has' = [has EXCEPT ![g][ldr[g]] = Len(log[g])]
  /\ ldr' = [ldr EXCEPT ![g] = xfer[g]]
  /\ xfer' = [xfer EXCEPT ![g] = 0]
  /\ UNCHANGED <<ph, begun, cut, saw, lms, log, cmt, msgs, gok, nw, ncut, ncrash>>
\* A hand-over not won within election.ms ends: one whose target cannot be
\* reached, or cannot win. (A reachable target is caught up and wins
\* within election.ms.)
XferAbort(g) ==
  /\ xfer[g] # 0
  /\ ~CanReach(g)
  /\ xfer' = [xfer EXCEPT ![g] = 0]
  /\ UNCHANGED <<ph, begun, cut, saw, lms, log, has, cmt, ldr, msgs, gok, nw, ncut, ncrash>>

(***************************************************************************)
(* The world (not mutated).                                                *)
(***************************************************************************)

\* The leave begins: the leaver says retiring in its pings, first.
Begin ==
  /\ ~begun
  /\ ph[Lv] = "run"
  /\ ph' = [ph EXCEPT ![Lv] = "stop"]
  /\ begun' = TRUE
  /\ UNCHANGED <<cut, saw, lms, log, has, cmt, ldr, xfer, msgs, gok, nw, ncut, ncrash>>

\* A ping from a to b carries whether a says retiring.
Ping(a, b) ==
  /\ a # b
  /\ Up(a) /\ Up(b) /\ Lk(a, b)
  /\ (ph[a] = "stop") # (a \in saw[b])
  /\ saw' = [saw EXCEPT ![b] = IF ph[a] = "stop" THEN @ \cup {a} ELSE @ \ {a}]
  /\ UNCHANGED <<ph, begun, cut, lms, log, has, cmt, ldr, xfer, msgs, gok, nw, ncut, ncrash>>

LeaveMs ==
  /\ ph[Lv] = "stop"
  /\ ~lms
  /\ lms' = TRUE
  /\ UNCHANGED <<ph, begun, cut, saw, log, has, cmt, ldr, xfer, msgs, gok, nw, ncut, ncrash>>

\* A message that no longer means anything is dropped: an ask at a machine
\* that does not lead, or a yes for a leaver that no longer leaves.
Stale(x) ==
  /\ \/ x.t = "ask" /\ x.d # ldr[x.g]
     \/ x.t = "ok" /\ ph[Lv] # "stop"
  /\ msgs' = msgs \ {x}
  /\ UNCHANGED <<ph, begun, cut, saw, lms, log, has, cmt, ldr, xfer, gok, nw, ncut, ncrash>>

\* A link is cut: every message on it is lost.
Cut(p) ==
  /\ ncut < MaxCut
  /\ p \notin cut
  /\ cut' = cut \cup {p}
  /\ ncut' = ncut + 1
  /\ msgs' = {x \in msgs : {x.s, x.d} # p}
  /\ UNCHANGED <<ph, begun, saw, lms, log, has, cmt, ldr, xfer, gok, nw, ncrash>>

Mend(p) ==
  /\ p \in cut
  /\ cut' = cut \ {p}
  /\ UNCHANGED <<ph, begun, saw, lms, log, has, cmt, ldr, xfer, msgs, gok, nw, ncut, ncrash>>

\* A machine other than the leaver crashes; its disk stays.
Crash(m) ==
  /\ ncrash < MaxCrash
  /\ m # Lv
  /\ Up(m)
  /\ ncrash' = ncrash + 1
  /\ GoDown(m, "down")
  /\ UNCHANGED <<begun, cut, saw, lms, log, cmt, gok, nw, ncut>>

\* A machine down starts again with its disk, as a new process: it says
\* nothing (a leaver stopped by hand and started again comes back as the
\* same voter, clean-stop.1).
Restart(m) ==
  /\ m \in Back
  /\ ph[m] = "down"
  /\ ph' = [ph EXCEPT ![m] = "run"]
  /\ UNCHANGED <<begun, cut, saw, lms, log, has, cmt, ldr, xfer, msgs, gok, nw, ncut, ncrash>>

\* A late machine starts.
Arrive(m) ==
  /\ ph[m] = "off"
  /\ ph' = [ph EXCEPT ![m] = "run"]
  /\ UNCHANGED <<begun, cut, saw, lms, log, has, cmt, ldr, xfer, msgs, gok, nw, ncut, ncrash>>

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
  /\ nw = 0
  /\ ncut = 0
  /\ ncrash = 0

\* The design's steps and Raft's: calm steps, with no fault.
Design ==
  \/ \E g \in Grp, l, r, s \in M : Place(g, l, r, s)
  \/ \E g \in Grp, l, s \in M : AddLearner(g, l, s) \/ Promote(g, l, s) \/ PromoteOnly(g, l, s)
  \/ \E g \in Grp, l, r \in M : Remove(g, l, r) \/ RemoveDead(g, l, r)
  \/ \E g \in Grp, l \in M : RemoveTwo(g, l)
  \/ \E g \in Grp, l, t \in M : HandOver(g, l, t)
  \/ \E g \in Grp, l \in M : GoAsk(g, l)
  \/ \E x \in msgs : GoAnswer(x) \/ GoTake(x)
  \/ \E g \in Grp : GoAgain(g)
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
Calm == Design \/ Raft \/ Timers
World ==
  \/ Begin
  \/ \E g \in Grp, l \in M : Write(g, l)
  \/ \E p \in Pairs : Cut(p) \/ Mend(p)
  \/ \E m \in M : Crash(m) \/ Restart(m) \/ Arrive(m)

Next == Calm \/ World
Spec == Init /\ [][Next]_vars

\* Fair: every calm step that can run, runs. The world's steps are not.
FairSpec ==
  /\ Spec
  /\ \A g \in Grp, l, r, s \in M : WF_vars(Place(g, l, r, s))
  /\ \A g \in Grp, l, s \in M : WF_vars(AddLearner(g, l, s)) /\ WF_vars(Promote(g, l, s)) /\ WF_vars(PromoteOnly(g, l, s))
  /\ \A g \in Grp, l, r \in M : WF_vars(Remove(g, l, r)) /\ WF_vars(RemoveDead(g, l, r))
  /\ \A g \in Grp, l \in M : WF_vars(RemoveTwo(g, l)) /\ WF_vars(GoAsk(g, l))
  /\ \A g \in Grp, l, t \in M : WF_vars(HandOver(g, l, t))
  /\ WF_vars(\E x \in msgs : GoAnswer(x) \/ GoTake(x) \/ Stale(x))
  /\ \A g \in Grp : WF_vars(GoAgain(g))
  /\ WF_vars(Exit)
  /\ \A g \in Grp : WF_vars(CrashStop(g))
  /\ \A g \in Grp, c \in M : WF_vars(Elect(g, c)) /\ WF_vars(Replicate(g, c))
  /\ \A g \in Grp : WF_vars(StepDown(g)) /\ WF_vars(Commit(g)) /\ WF_vars(XferWin(g)) /\ WF_vars(XferAbort(g))
  /\ \A a, b \in M : WF_vars(Ping(a, b))
  /\ WF_vars(LeaveMs)

(***************************************************************************)
(* Properties.                                                             *)
(***************************************************************************)

\* A leader is up. (One that committed its own removal steps down next.)
LeadUp == \A g \in Grp : ldr[g] # 0 => Up(ldr[g])

\* No committed entry is lost: the copies that hold the commit index and
\* did not leave for good meet every majority of the committed config.
NoLoss == \A g \in Grp :
  Meets({v \in Vot(g) : ph[v] # "out" /\ Hold(g, v) >= cmt[g]}, Vot(g))

\* No committed entry changes, and the commit index never goes down.
KeepCommitted == [][\A g \in Grp :
  /\ cmt'[g] >= cmt[g]
  /\ Len(log'[g]) >= cmt[g]
  /\ SubSeq(log'[g], 1, cmt[g]) = SubSeq(log[g], 1, cmt[g])]_vars

\* At most one config or placement entry in flight a group.
OneChange == \A g \in Grp :
  Cardinality({k \in cmt[g]+1..Len(log[g]) : log[g][k].t # "w"}) <= 1

\* A clean exit leaves, in every group the leaver was in, a committed and
\* a newest config whose voters other than the leaver are a majority, and
\* no group led by it.
ExitSafe == [][ph'[Lv] = "out" /\ ph[Lv] # "out" =>
  \A g \in Mine :
    /\ ldr[g] # Lv
    /\ Maj(Vot(g) \ {Lv}, Vot(g))
    /\ Maj(LVot(g) \ {Lv}, LVot(g))]_vars

\* clean-stop.1: a retiring voter is never removed from three voters.
NoShrink == [][\A g \in Grp :
  Len(log'[g]) > Len(log[g]) /\ log'[g][Len(log'[g])].t = "c" =>
    ~(Lv \in LVot(g) /\ Lv \notin LVot(g)' /\ Cardinality(LVot(g)) = 3)]_vars

\* meta-members.2: a leader that heard the leaver say retiring never newly
\* places it, adds it or promotes it.
NoPickRetiring == [][\A g \in Grp :
  (Len(log'[g]) > Len(log[g]) /\ ldr[g] # 0 /\ Lv \in saw[ldr[g]]) =>
    LET e == log'[g][Len(log'[g])]
        p == log[g][Last(g, Len(log[g]), "p")].v
        c == CfgAt(g, Len(log[g])) IN
      /\ e.t = "p" => Lv \notin e.v \ p
      /\ e.t = "c" => Lv \notin (e.v \ c.v) \cup (e.l \ (c.v \cup c.l))]_vars

\* planner-hints.6: no hand-over goes to a machine its leader heard say
\* retiring.
NoXferToRetiring == \A g \in Grp : xfer[g] # 0 => xfer[g] \notin saw[ldr[g]] \cup {Lv}

\* Second reading. The healing steps a leave rides on (HEAL 2.5): a config
\* entry adds only machines the stored placement names and that answer the
\* leader (healing-self.15, .16); it makes a voter only of a learner
\* (healing-self.3), from three voters to four, or from one to two for an
\* only voter (healing-self.4, clean-stop.4), and only one that holds the
\* commit index and answers the leader now (learners.3, healing-self.14).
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

\* clean-stop.6: a leader that has appended its own removal takes no write.
NoWriteAfterOwnRemoval == [][\A g \in Grp :
  Len(log'[g]) > Len(log[g]) /\ ldr'[g] = ldr[g] /\ log'[g][Len(log'[g])].t = "w" =>
    ldr[g] \in LVot(g)]_vars

\* No calm step can run.
Quiet == ~ENABLED Calm
\* Every machine is up, or left for good, or is down for good; a leaver
\* stopped as a crash is not up, and its group waits for its restart
\* (clean-stop.3).
AllUp == \A m \in M : ph[m] \in {"run", "stop", "out"} \/ (ph[m] = "down" /\ m \notin Back /\ m # Lv)
\* A spare for g: up, says nothing, holds no seat in g.
Spare(g) == \E s \in M : ph[s] = "run" /\ s \notin Vot(g) \cup Lrn(g) /\ \A a \in M : s \notin saw[a]
\* At rest with every machine up and every link whole: the leave is over;
\* every group that can work has a leader, nothing in flight and its log
\* committed; a voter that said retiring is still in a group only while no
\* spare could take its place (clean-stop.1).
Done ==
  /\ begun => ph[Lv] # "stop"
  /\ \A g \in Grp : Maj({v \in Vot(g) : Up(v)}, Vot(g)) =>
       /\ ldr[g] # 0
       /\ ~Pending(g)
       /\ cmt[g] = Len(log[g])
       /\ (ph[Lv] = "out" /\ Lv \in Vot(g)) => ~Spare(g)
NoStuck == (Quiet /\ AllUp /\ cut = {}) => Done
\* Every fair run comes to rest.
Settles == <>[]Quiet

(***************************************************************************)
(* Reach checks: each says a goal is never reached; TLC must find it       *)
(* violated.                                                               *)
(***************************************************************************)
NotLeft == ph[Lv] # "out"
NotStoppedBehind == ~(ph[Lv] = "down" /\ cut # {})
NotSwapped == ~(ph[Lv] = "out" /\ \A g \in Mine : Lv \notin Vot(g) /\ Cardinality(Vot(g)) = 3)
NotAbsent == ~(ph[Lv] = "out" /\ \E g \in Mine : Lv \in Vot(g))
NotDeadRemoved == ~(ph[Lv] = "out" /\ \E g \in Mine : Cardinality(Vot(g)) = 1)
\* Cut off from part of its groups: stopped at leave.ms while it could still
\* hear a majority of another group.
NotPartStop == ~(ph[Lv] = "down" /\ \E g, h \in Mine : g # h /\ Hear(g) = {} /\ Maj(Hear(h) \cup {Lv}, Vot(h)))
\* The absent voter swapped out once a late spare came.
NotLateSwap == ~(ph[Lv] = "out" /\ \A g \in Mine : Lv \notin Vot(g))

\* A probe, not a frame property: with the links that are cut left cut, the
\* leave still ends.
LeaveEnds == <>(ph[Lv] # "stop")
=============================================================================
