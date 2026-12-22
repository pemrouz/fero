----------------------------- MODULE HealElect -----------------------------
(***************************************************************************)
(* Many elections at once after a crash: spec/HEAL.md 5.2 item 5. A       *)
(* machine that leads every group dies; each group elects on its own; the *)
(* machine comes back, and the hand-back brings each group to its         *)
(* preferred member under the cap (HEAL 2.5, "Caps across a process's     *)
(* groups"; 2.6), while the watchdog (2.8) hands a stalled server's groups *)
(* away and keeps it from taking any.                                      *)
(*                                                                         *)
(* Three machines; every group has a voter on each. A machine is one      *)
(* process: a front thread (thread 0, which keeps the cap's one count and  *)
(* judges the main thread) and a kernel thread for each group (V5-67;     *)
(* SHELL 2.15). Threads cross only by hand-offs, which io carries once     *)
(* each, late but never lost or doubled; a crash loses them with the life. *)
(* Frames between machines (the hand-back's ask, TIMEOUT-NOW, a lead hint) *)
(* may be lost, doubled or late.                                           *)
(*                                                                         *)
(* Raft is cut down to what the properties read (README, "The world"): an *)
(* election's pre-vote and vote are one step, an append and its answer are *)
(* one step, a copy holds the leader's whole log or not.                   *)
(*                                                                         *)
(* Lines marked "@rule <id>" hold a ledger rule; "line:" names a line     *)
(* that is part of how a rule is carried out. Fix names the fixes a       *)
(* variant turns on (README, "What the model found").                     *)
(***************************************************************************)
EXTENDS Naturals, Sequences, FiniteSets

CONSTANTS
  Layout,     \* the groups and their preferred members: "two", "three" or "four"
  Cap,        \* the hand-back cap: places a member (the design's 4, scaled)
  MaxTerm,    \* no copy stands past this term
  CrashSet,   \* the machines that may crash (each may restart)
  MaxCrash,   \* crashes in a run
  StallSet,   \* the machines whose main thread may stall (and recover)
  MaxStall,   \* stalls in a run
  LeaveSet,   \* the machines that may say draining
  MaxLeave,   \* drains in a run
  MaxLose,    \* frames lost
  MaxDup,     \* frames doubled
  MaxLate,    \* timers that run out while a frame of theirs is still on its way
  MaxHint,    \* lead hints
  MaxCall,    \* calls whose result a main thread sends (watchdog.4)
  Fix,        \* the fixes on (README, what the model found)
  Track       \* TRUE on the reach bounds: keep the history they read

M == {1, 2, 3}
N == 3
\* "two": groups 1 and 2, both preferred on machine 1. "three": machine 1
\* preferred for groups 1 and 3, machine 2 for group 2. "four": the
\* spread HEAL 2.2 makes for four groups, machines 1, 2, 3, 1.
Pref0 == CASE Layout = "two" -> <<1, 1>>
           [] Layout = "three" -> <<1, 2, 1>>
           [] Layout = "four" -> <<1, 2, 3, 1>>
NG == Len(Pref0)
G == 1..NG
\* Busy[g]: g's recent writes, as its ask carries them; a higher group is
\* busier.
Busy == [g \in G |-> g]

VARIABLES
  up, main, leaving,             \* the world: a machine up; its main thread takes; it says draining
  term, ldr, cu, xfer, pref,     \* each group's Raft, cut down, and its preferred member
  judged, cnt, wq, rr,           \* each process's front thread: the watch and the cap's count
  thr, ts,                       \* each group's thread on each machine
  msgs, call,                    \* frames between machines; the call
  bud,                           \* the world's budgets, used
  gu, hn                         \* what the checks read: groups given up after a loss; each group's last hint taken

world == <<up, main, leaving, bud>>
raft  == <<term, ldr, cu, xfer, pref>>
front == <<judged, cnt, wq, rr>>
grp   == <<thr, ts>>
net   == <<msgs, call>>
core  == <<world, raft, front, grp, net>>
gh    == <<gu, hn>>
vars  == <<core, gh>>

\* An update the mutant tool may drop: Upd(old, new) is new.
Upd(old, new) == new

\* No transfer in flight; a transfer to t, of kind k ("hb" a hand-back,
\* "away" the watchdog's or a drain's hand-over, "hint" a lead hint), its
\* TIMEOUT-NOW sent or not.
NoX == [t |-> 0, k |-> "none", s |-> FALSE]
X(t, k, s) == [t |-> t, k |-> k, s |-> s]

\* A frame: kind, group, from, to, the sender's term, a transfer's kind,
\* a hint's machine, and its copy (1 for a doubled one).
Frame(k, g, f, d, n, x, h) == [k |-> k, g |-> g, f |-> f, d |-> d, n |-> n, x |-> x, h |-> h, c |-> 0]
\* The hand-back's ask, from m to the leader it follows.
Ask(g, m) == Frame("ask", g, m, ldr[g], term[g][m], "hb", 0)
\* TIMEOUT-NOW from g's leader to t, for a transfer of kind k.
TN(g, t, k) == Frame("tn", g, ldr[g], t, term[g][ldr[g]], k, 0)

NoCall == [g |-> 0, l |-> 0, n |-> 0, st |-> "none"]
Keys == {"crash", "stall", "leave", "lose", "dup", "late", "hint", "call"}

\* Nothing of m's hand-back of g is left on its way: no ask from m, no
\* TIMEOUT-NOW to m, and no transfer to m waiting to send one. Then
\* election.ms may pass with no chance left to win.
Gone(g, m) ==
  /\ ~\E x \in msgs : x.g = g /\ ((x.k = "ask" /\ x.f = m) \/ (x.k = "tn" /\ x.d = m))
  /\ ~(xfer[g].t = m /\ ~xfer[g].s)
\* Nothing of g's transfer is left: its TIMEOUT-NOW sent and gone, or its
\* target down before it was sent.
XGone(g) ==
  \/ xfer[g].s /\ ~\E x \in msgs : x.k = "tn" /\ x.g = g /\ x.d = xfer[g].t
  \/ ~xfer[g].s /\ ~up[xfer[g].t]

\* MUTATE-BEGIN

\* v grants a vote at term t: it is up and has not voted in t, one vote a
\* term (raft-term-vote.7, .8; a copy's term is its vote's).
Votes(g, v, t) ==
  /\ up[v]                                                            \* env
  /\ term[g][v] < t                                                   \* @rule raft-term-vote.8

\* c, voting for itself, has a majority at t (raft-prevote-checkquorum.4).
Wins(g, c, t) ==
  /\ Cardinality({v \in M : Votes(g, v, t)} \cup {c}) * 2 > N         \* @rule raft-prevote-checkquorum.4

\* c wins g at term t. Every copy that hears the ask takes t
\* (raft-term-vote.4, .14), a leader among them steps down (.15), c leads
\* and appends its empty entry, so no follower holds its whole log yet
\* (raft-config.3), and a transfer of the old leader's ends with it. If
\* c's thread held a place, the hand-back is won: in the same step the
\* thread hands its place back.
Win(g, c, t) ==
  /\ term' = [term EXCEPT ![g] = [v \in M |-> IF v = c \/ Votes(g, v, t) THEN t ELSE term[g][v]]]   \* @rule raft-term-vote.4
  /\ ldr' = [ldr EXCEPT ![g] = c]                                     \* @rule raft-term-vote.13
  /\ cu' = [cu EXCEPT ![g] = [v \in M |-> "no"]]                      \* @rule raft-config.3
  /\ xfer' = [xfer EXCEPT ![g] = NoX]                                 \* @rule raft-term-vote.15
  /\ ts' = [ts EXCEPT ![g][c] = IF @ = "held" THEN "idle" ELSE @]     \* @rule line:return-on-win
  /\ rr' = [rr EXCEPT ![c] = IF ts[g][c] = "held" THEN @ + 1 ELSE @]  \* @rule line:return-on-win

\* A copy whose timer runs out with no word from a leader stands; its
\* pre-vote and its vote are one step, so it stands only where a majority
\* grants (raft-prevote-checkquorum.1, .4). A copy whose thread knows its
\* main thread stalled is ticked quiesced and never stands (watchdog.2).
Stand(g, c) ==
  /\ up[c]                                                            \* env
  /\ ldr[g] = 0                                                       \* @rule raft-term-vote.2
  /\ thr[g][c]                                                        \* @rule watchdog.2
  /\ term[g][c] < MaxTerm                                             \* env
  /\ Wins(g, c, term[g][c] + 1)                                       \* @rule raft-prevote-checkquorum.4
  /\ Win(g, c, term[g][c] + 1)
  /\ UNCHANGED <<world, pref, judged, cnt, wq, thr, net, gh>>

\* A round of the leader's appends (or heartbeats) and their answers: each
\* follower that is up takes the leader's term (raft-term-vote.14) and its
\* whole log, and its APPENDED says whether its main thread is healthy
\* (watchdog.3). A stalled copy still answers.
Beat(g) ==
  /\ ldr[g] # 0                                                       \* env
  /\ term' = [term EXCEPT ![g] = [v \in M |-> IF up[v] THEN term[g][ldr[g]] ELSE term[g][v]]]   \* @rule raft-term-vote.14
  /\ cu' = [cu EXCEPT ![g] = [v \in M |-> IF v = ldr[g] \/ ~up[v] THEN cu[g][v] ELSE IF thr[g][v] THEN "ok" ELSE "sick"]]   \* @rule watchdog.3
  /\ UNCHANGED <<world, ldr, xfer, pref, front, grp, net, gh>>

\* The front thread judges the main thread once a process (watch.rs),
\* stalled once it has not taken for the watchdog's wait, healthy again
\* once it takes.
JudgeStalled(m) ==
  /\ up[m]                                                            \* env
  /\ ~main[m]                                                         \* @rule watchdog.2
  /\ judged' = [judged EXCEPT ![m] = FALSE]                           \* @rule watchdog.2
  /\ UNCHANGED <<world, raft, cnt, wq, rr, grp, net, gh>>

JudgeHealthy(m) ==
  /\ up[m]                                                            \* env
  /\ main[m]                                                          \* @rule line:judged-healthy
  /\ judged' = [judged EXCEPT ![m] = TRUE]                            \* @rule line:judged-healthy
  /\ UNCHANGED <<world, raft, cnt, wq, rr, grp, net, gh>>

\* Each change is handed to every group's thread, which steps it in its
\* own time.
Tell(g, m) ==
  /\ up[m]                                                            \* env
  /\ thr' = [thr EXCEPT ![g][m] = judged[m]]                          \* @rule line:told-each-group
  /\ UNCHANGED <<world, raft, front, ts, net, gh>>

\* A leader whose thread knows its main thread stalled (watchdog.1), or
\* that says draining or retiring (planner-hints.6), hands g by a transfer
\* to a follower whose last answer said healthy and that holds every
\* entry, and that does not say draining or retiring; with none, it leads
\* on. The target holds every entry, so TIMEOUT-NOW goes at once.
HandAway(g, t) ==
  /\ ldr[g] # 0                                                       \* env
  /\ ~thr[g][ldr[g]] \/ leaving[ldr[g]]                               \* @rule watchdog.1
  /\ xfer[g].t = 0                                                    \* @rule line:one-transfer
  /\ t # ldr[g]                                                       \* env
  /\ cu[g][t] = "ok"                                                  \* @rule watchdog.1
  /\ ~leaving[t]                                                      \* @rule planner-hints.6
  /\ xfer' = [xfer EXCEPT ![g] = X(t, "away", TRUE)]                  \* @rule watchdog.1
  /\ msgs' = msgs \cup {TN(g, t, "away")}                             \* @rule raft-leader-transfer.3
  /\ UNCHANGED <<world, term, ldr, cu, pref, front, grp, call, gh>>

\* The preferred member's thread, once it is live and caught up and does
\* not lead the group (handback.1), asks its front thread for a place; the
\* ask waits in the front's list. A
\* thread that knows its main thread stalled asks for no hand-back
\* (watchdog.2), nor does a machine that says draining or retiring.
AskPlace(g, m) ==
  /\ up[m]                                                            \* env
  /\ ts[g][m] = "idle"                                                \* @rule line:one-ask-a-group
  /\ pref[g] = m                                                      \* @rule handback.1
  /\ ldr[g] # m                                                       \* @rule handback.1
  /\ cu[g][m] # "no"                                                  \* @rule handback.1
  /\ thr[g][m]                                                        \* @rule watchdog.2
  /\ ~leaving[m]                                                      \* @rule planner-hints.6
  /\ ts' = [ts EXCEPT ![g][m] = "wait"]                               \* @rule handback.3
  /\ wq' = [wq EXCEPT ![m] = @ \cup {g}]                              \* @rule handback.3
  /\ UNCHANGED <<world, raft, judged, cnt, rr, thr, net, gh>>

\* The front grants a place while fewer than the cap are out, to the
\* busiest group waiting, by the recent writes its ask carries
\* (handback.3). The group's thread steps the grant and, while it still
\* wants the hand-back, asks the leader it follows for the leadership
\* (handback.1).
Grant(m, g) ==
  /\ up[m]                                                            \* env
  /\ g \in wq[m]                                                      \* @rule line:grant-a-waiting-ask
  /\ cnt[m] < Cap                                                     \* @rule handback.3
  /\ \A h \in wq[m] : Busy[h] <= Busy[g]                              \* @rule handback.3
  /\ pref[g] = m                                                      \* @rule line:grant-still-wanted
  /\ ldr[g] \notin {0, m}                                             \* @rule line:grant-still-wanted
  /\ cu[g][m] # "no"                                                  \* @rule line:grant-still-wanted
  /\ thr[g][m]                                                        \* @rule watchdog.2
  /\ ~leaving[m]                                                      \* @rule planner-hints.6
  /\ cnt' = [cnt EXCEPT ![m] = @ + 1]                                 \* @rule handback.3
  /\ wq' = [wq EXCEPT ![m] = @ \ {g}]                                 \* @rule handback.3
  /\ ts' = [ts EXCEPT ![g][m] = "held"]                               \* @rule handback.3
  /\ msgs' = msgs \cup {Ask(g, m)}                                    \* @rule handback.1
  /\ UNCHANGED <<world, raft, judged, rr, thr, call, gh>>

\* A grant the thread no longer wants goes back at once.
GrantSpare(m, g) ==
  /\ up[m]                                                            \* env
  /\ g \in wq[m]                                                      \* @rule line:grant-a-waiting-ask
  /\ cnt[m] < Cap                                                     \* @rule handback.3
  /\ \A h \in wq[m] : Busy[h] <= Busy[g]                              \* @rule handback.3
  /\ ~(pref[g] = m /\ ldr[g] \notin {0, m} /\ cu[g][m] # "no" /\ thr[g][m] /\ ~leaving[m])   \* @rule line:grant-not-wanted
  /\ cnt' = [cnt EXCEPT ![m] = @ + 1]                                 \* @rule handback.3
  /\ wq' = [wq EXCEPT ![m] = @ \ {g}]                                 \* @rule handback.3
  /\ ts' = [ts EXCEPT ![g][m] = "idle"]                               \* @rule line:grant-not-wanted
  /\ rr' = [rr EXCEPT ![m] = @ + 1]                                   \* @rule line:grant-not-wanted
  /\ UNCHANGED <<world, raft, judged, thr, net, gh>>

\* The leader takes a hand-back ask from the group's preferred member
\* (handback.1, planner-hints.3), with no transfer in flight, and starts a
\* transfer; never to a machine that says draining or retiring
\* (planner-hints.6), nor to one whose answers say its main thread is
\* stalled (watchdog.2, .3). The asker holds the leader's whole log, so
\* TIMEOUT-NOW goes at once (raft-leader-transfer.3); an ask from one that
\* does not is dropped, and its place comes back at election.ms.
TakeAsk(x) ==
  /\ x.k = "ask"                                                      \* env
  /\ ldr[x.g] = x.d                                                   \* env
  /\ x.f = pref[x.g]                                                  \* @rule planner-hints.3
  /\ xfer[x.g].t = 0                                                  \* @rule line:one-transfer
  /\ ~leaving[x.f]                                                    \* @rule planner-hints.6
  /\ cu[x.g][x.f] # "sick"                                            \* @rule watchdog.2
  /\ cu[x.g][x.f] # "no"                                              \* @rule raft-leader-transfer.3
  /\ xfer' = [xfer EXCEPT ![x.g] = X(x.f, "hb", TRUE)]                \* @rule handback.1
  /\ msgs' = (msgs \ {x}) \cup {TN(x.g, x.f, "hb")}                  \* @rule handback.1
  /\ UNCHANGED <<world, term, ldr, cu, pref, front, grp, call, gh>>

\* Once the target holds the leader's whole log, the leader sends it
\* TIMEOUT-NOW (raft-leader-transfer.3).
SendTN(g) ==
  /\ ldr[g] # 0                                                       \* env
  /\ xfer[g].t # 0                                                    \* env
  /\ ~xfer[g].s                                                       \* @rule line:tn-once
  /\ cu[g][xfer[g].t] # "no"                                          \* @rule raft-leader-transfer.3
  /\ xfer' = [xfer EXCEPT ![g].s = TRUE]                              \* @rule raft-leader-transfer.3
  /\ msgs' = msgs \cup {TN(g, xfer[g].t, xfer[g].k)}                  \* @rule raft-leader-transfer.3
  /\ UNCHANGED <<world, term, ldr, cu, pref, front, grp, call, gh>>

\* The target takes TIMEOUT-NOW and stands at once, skipping pre-vote and
\* the lease (raft-leader-transfer.4, .5), unless its thread knows its
\* main thread stalled (watchdog.2: it takes no transfer). With the fixes
\* (README, findings 1 and 2), a copy that says draining or retiring
\* drops it, and so does one that holds no place for a hand-back's.
TakeTN(x) ==
  /\ x.k = "tn"                                                       \* env
  /\ up[x.d]                                                          \* env
  /\ x.n >= term[x.g][x.d]                                            \* @rule line:older-term-dropped
  /\ ldr[x.g] # x.d                                                   \* env
  /\ thr[x.g][x.d]                                                    \* @rule watchdog.2
  /\ "leavedrop" \in Fix => ~leaving[x.d]                             \* @rule line:fix-leaving-drops-tn
  /\ "placedrop" \in Fix => (x.x = "hb" => ts[x.g][x.d] = "held")     \* @rule line:fix-no-place-drops-tn
  /\ term[x.g][x.d] < MaxTerm                                         \* env
  /\ Wins(x.g, x.d, term[x.g][x.d] + 1)                               \* @rule raft-leader-transfer.5
  /\ msgs' = msgs \ {x}                                                \* env
  /\ Win(x.g, x.d, term[x.g][x.d] + 1)
  /\ UNCHANGED <<world, pref, judged, cnt, wq, thr, call, gh>>

\* A hand-back not won within election.ms plus jitter frees its place
\* (handback.4). The time is the world's: it has passed once nothing of
\* the hand-back is left on its way, or earlier while a frame of it is
\* late (MaxLate).
GiveUp(g, m) ==
  /\ ts[g][m] = "held"                                                \* env
  /\ ldr[g] # m                                                       \* @rule handback.4
  /\ Gone(g, m) \/ bud.late < MaxLate                                 \* env
  /\ ts' = [ts EXCEPT ![g][m] = "idle"]                               \* @rule handback.4
  /\ rr' = [rr EXCEPT ![m] = @ + 1]                                   \* @rule handback.4
  /\ bud' = [bud EXCEPT !.late = IF Gone(g, m) THEN @ ELSE @ + 1]     \* env
  /\ gu' = IF Track /\ bud.lose > 0 THEN gu \cup {g} ELSE gu          \* env
  /\ UNCHANGED <<up, main, leaving, raft, judged, cnt, wq, thr, net, hn>>

\* The front steps a returned place.
FrontRet(m) ==
  /\ rr[m] > 0                                                        \* env
  /\ rr' = [rr EXCEPT ![m] = @ - 1]                                   \* @rule line:front-steps-return
  /\ cnt' = [cnt EXCEPT ![m] = @ - 1]                                 \* @rule handback.3
  /\ UNCHANGED <<world, raft, judged, wq, grp, net, gh>>

\* Raft's own: a transfer not done within an election timeout is given up,
\* and the leader takes writes again (raft-leader-transfer.6).
Abort(g) ==
  /\ ldr[g] # 0                                                       \* env
  /\ xfer[g].t # 0                                                    \* env
  /\ XGone(g) \/ bud.late < MaxLate                                   \* env
  /\ xfer' = [xfer EXCEPT ![g] = NoX]                                 \* @rule raft-leader-transfer.6
  /\ bud' = [bud EXCEPT !.late = IF XGone(g) THEN @ ELSE @ + 1]       \* env
  /\ UNCHANGED <<up, main, leaving, term, ldr, cu, pref, front, grp, net, gh>>

\* A lead hint reaches the group's leader: it sets the preferred member, so
\* the hand-back does not undo it (planner-hints.3), and moves the
\* leadership at once by a transfer, never waiting for the hand-back
\* (planner-hints.4); never to a machine that says draining or retiring
\* (planner-hints.6).
TakeHint(x) ==
  /\ x.k = "hint"                                                     \* env
  /\ ldr[x.g] = x.d                                                   \* env
  /\ x.h # x.d                                                        \* env
  /\ ~leaving[x.h]                                                    \* @rule planner-hints.6
  /\ msgs' = msgs \ {x}                                                \* env
  /\ pref' = [pref EXCEPT ![x.g] = x.h]                               \* @rule planner-hints.3
  /\ xfer' = [xfer EXCEPT ![x.g] = X(x.h, "hint", FALSE)]             \* @rule planner-hints.4
  /\ hn' = [hn EXCEPT ![x.g] = x.h]                                   \* env
  /\ UNCHANGED <<world, term, ldr, cu, front, grp, call, gu>>

\* A hint that names the leader itself sets the preferred member only.
TakeHintHere(x) ==
  /\ x.k = "hint"                                                     \* env
  /\ ldr[x.g] = x.d                                                   \* env
  /\ x.h = x.d                                                        \* env
  /\ msgs' = msgs \ {x}                                                \* env
  /\ pref' = [pref EXCEPT ![x.g] = x.h]                               \* @rule planner-hints.3
  /\ hn' = [hn EXCEPT ![x.g] = x.h]                                   \* env
  /\ UNCHANGED <<world, term, ldr, cu, xfer, front, grp, call, gu>>

\* The main thread takes again and sends the call's result to the group's
\* thread on its machine.
Answer ==
  /\ call.st = "main"                                                 \* env
  /\ main[call.l]                                                     \* env
  /\ call' = [call EXCEPT !.st = "res"]                               \* @rule line:result-handed-off
  /\ UNCHANGED <<world, raft, front, grp, msgs, gh>>

\* The thread applies the result only while it leads at the term it took
\* the call in; a deposed leader drops it (watchdog.4).
Apply ==
  /\ call.st = "res"                                                  \* env
  /\ ldr[call.g] = call.l                                             \* @rule watchdog.4
  /\ term[call.g][call.l] = call.n                                    \* @rule watchdog.4
  /\ call' = [call EXCEPT !.st = "done"]                              \* @rule watchdog.4
  /\ UNCHANGED <<world, raft, front, grp, msgs, gh>>

\* MUTATE-END

(***************************************************************************)
(* Frames a copy cannot take: each is dropped (the complement of the      *)
(* takes above, as the design writes them).                                *)
(***************************************************************************)
AskOk(x) ==
  /\ ldr[x.g] = x.d /\ x.f = pref[x.g] /\ xfer[x.g].t = 0
  /\ ~leaving[x.f] /\ cu[x.g][x.f] = "ok"
TNOk(x) ==
  /\ up[x.d] /\ x.n >= term[x.g][x.d] /\ ldr[x.g] # x.d /\ thr[x.g][x.d]
  /\ ("leavedrop" \in Fix => ~leaving[x.d])
  /\ ("placedrop" \in Fix => (x.x = "hb" => ts[x.g][x.d] = "held"))
  /\ term[x.g][x.d] < MaxTerm
  /\ Cardinality({v \in M : up[v] /\ term[x.g][v] < term[x.g][x.d] + 1} \cup {x.d}) * 2 > N
HintOk(x) == ldr[x.g] = x.d /\ (x.h # x.d => ~leaving[x.h])
Ok(x) == CASE x.k = "ask" -> AskOk(x) [] x.k = "tn" -> TNOk(x) [] x.k = "hint" -> HintOk(x)

Discard(x) ==
  /\ ~Ok(x)
  /\ msgs' = msgs \ {x}
  /\ UNCHANGED <<world, raft, front, grp, call, gh>>

\* A deposed leader's thread drops a late result (watchdog.4's other half).
DropResult ==
  /\ call.st = "res"
  /\ ~(ldr[call.g] = call.l /\ term[call.g][call.l] = call.n)
  /\ call' = [call EXCEPT !.st = "dropped"]
  /\ UNCHANGED <<world, raft, front, grp, msgs, gh>>

(***************************************************************************)
(* The world's own steps.                                                  *)
(***************************************************************************)
\* A crash loses the life's memory: the front's count and list, each
\* thread's state, the hand-offs between them, and the frames on their way
\* to it. The disk (each copy's term) stays. A drain or a stall ends with
\* the life.
Crash(m) ==
  /\ up[m]
  /\ m \in CrashSet
  /\ bud.crash < MaxCrash
  /\ up' = [up EXCEPT ![m] = FALSE]
  /\ main' = [main EXCEPT ![m] = TRUE]
  /\ leaving' = [leaving EXCEPT ![m] = FALSE]
  /\ bud' = [bud EXCEPT !.crash = @ + 1]
  /\ ldr' = [g \in G |-> IF ldr[g] = m THEN 0 ELSE ldr[g]]
  /\ xfer' = [g \in G |-> IF ldr[g] = m THEN NoX ELSE xfer[g]]
  /\ cu' = [g \in G |-> IF ldr[g] = m THEN [v \in M |-> "no"] ELSE [cu[g] EXCEPT ![m] = "no"]]
  /\ judged' = [judged EXCEPT ![m] = TRUE]
  /\ cnt' = [cnt EXCEPT ![m] = 0]
  /\ wq' = [wq EXCEPT ![m] = {}]
  /\ rr' = [rr EXCEPT ![m] = 0]
  /\ thr' = [g \in G |-> [thr[g] EXCEPT ![m] = TRUE]]
  /\ ts' = [g \in G |-> [ts[g] EXCEPT ![m] = "idle"]]
  /\ msgs' = {x \in msgs : x.d # m}
  /\ call' = IF call.l = m /\ call.st \in {"main", "res"} THEN [call EXCEPT !.st = "lost"] ELSE call
  /\ UNCHANGED <<term, pref, gh>>

Restart(m) ==
  /\ ~up[m]
  /\ up' = [up EXCEPT ![m] = TRUE]
  /\ UNCHANGED <<main, leaving, bud, raft, front, grp, net, gh>>

\* The main thread stops taking while a call or notices wait.
Stall(m) ==
  /\ up[m]
  /\ main[m]
  /\ m \in StallSet
  /\ bud.stall < MaxStall
  /\ main' = [main EXCEPT ![m] = FALSE]
  /\ bud' = [bud EXCEPT !.stall = @ + 1]
  /\ UNCHANGED <<up, leaving, raft, front, grp, net, gh>>

\* It takes again.
Recover(m) ==
  /\ up[m]
  /\ ~main[m]
  /\ main' = [main EXCEPT ![m] = TRUE]
  /\ UNCHANGED <<up, leaving, bud, raft, front, grp, net, gh>>

\* A machine says draining in its pings; every peer sees it at once.
Leave(m) ==
  /\ up[m]
  /\ ~leaving[m]
  /\ m \in LeaveSet
  /\ bud.leave < MaxLeave
  /\ leaving' = [leaving EXCEPT ![m] = TRUE]
  /\ bud' = [bud EXCEPT !.leave = @ + 1]
  /\ UNCHANGED <<up, main, raft, front, grp, net, gh>>

Lose(x) ==
  /\ bud.lose < MaxLose
  /\ msgs' = msgs \ {x}
  /\ bud' = [bud EXCEPT !.lose = @ + 1]
  /\ UNCHANGED <<up, main, leaving, raft, front, grp, call, gh>>

\* A frame is doubled; the copy may arrive at any later time.
Dup(x) ==
  /\ x.c = 0
  /\ bud.dup < MaxDup
  /\ msgs' = msgs \cup {[x EXCEPT !.c = 1]}
  /\ bud' = [bud EXCEPT !.dup = @ + 1]
  /\ UNCHANGED <<up, main, leaving, raft, front, grp, call, gh>>

\* The planner sends a lead hint for g, naming h, to g's leader.
Hint(g, h) ==
  /\ bud.hint < MaxHint
  /\ ldr[g] # 0
  /\ up[h]
  /\ msgs' = msgs \cup {Frame("hint", g, 0, ldr[g], 0, "none", h)}
  /\ bud' = [bud EXCEPT !.hint = @ + 1]
  /\ UNCHANGED <<up, main, leaving, raft, front, grp, call, gh>>

\* A client's call reaches g's leader, which hands it to its main thread.
Call(g) ==
  /\ bud.call < MaxCall
  /\ ldr[g] # 0
  /\ call' = [g |-> g, l |-> ldr[g], n |-> term[g][ldr[g]], st |-> "main"]
  /\ bud' = [bud EXCEPT !.call = @ + 1]
  /\ UNCHANGED <<up, main, leaving, raft, front, grp, msgs, gh>>

(***************************************************************************)
(* The spec.                                                               *)
(***************************************************************************)
Init ==
  /\ up = [m \in M |-> TRUE]
  /\ main = [m \in M |-> TRUE]
  /\ leaving = [m \in M |-> FALSE]
  /\ term = [g \in G |-> [m \in M |-> 1]]
  /\ ldr = [g \in G |-> 1]
  /\ cu = [g \in G |-> [m \in M |-> IF m = 1 THEN "no" ELSE "ok"]]
  /\ xfer = [g \in G |-> NoX]
  /\ pref = Pref0
  /\ judged = [m \in M |-> TRUE]
  /\ cnt = [m \in M |-> 0]
  /\ wq = [m \in M |-> {}]
  /\ rr = [m \in M |-> 0]
  /\ thr = [g \in G |-> [m \in M |-> TRUE]]
  /\ ts = [g \in G |-> [m \in M |-> "idle"]]
  /\ msgs = {}
  /\ call = NoCall
  /\ bud = [k \in Keys |-> 0]
  /\ gu = {}
  /\ hn = [g \in G |-> 0]

Deliver(x) ==
  \/ TakeAsk(x) \/ TakeTN(x) \/ TakeHint(x) \/ TakeHintHere(x) \/ Discard(x)

Calm ==
  \/ \E g \in G, m \in M :
       \/ Stand(g, m) \/ Tell(g, m) \/ HandAway(g, m) \/ AskPlace(g, m)
       \/ Grant(m, g) \/ GrantSpare(m, g) \/ GiveUp(g, m)
  \/ \E g \in G : Beat(g) \/ SendTN(g) \/ Abort(g)
  \/ \E m \in M : JudgeStalled(m) \/ JudgeHealthy(m) \/ FrontRet(m)
  \/ \E x \in msgs : TakeAsk(x)
  \/ \E x \in msgs : TakeTN(x)
  \/ \E x \in msgs : TakeHint(x)
  \/ \E x \in msgs : TakeHintHere(x)
  \/ \E x \in msgs : Discard(x)
  \/ Answer \/ Apply \/ DropResult

World ==
  \/ \E m \in M : Crash(m) \/ Restart(m) \/ Stall(m) \/ Recover(m) \/ Leave(m)
  \/ \E x \in msgs : Lose(x) \/ Dup(x)
  \/ \E g \in G, h \in M : Hint(g, h)
  \/ \E g \in G : Call(g)

\* A new leader of g in this step.
NewLeader(g) == ldr'[g] # 0 /\ ldr'[g] # ldr[g]
\* The TIMEOUT-NOW this step took for g, if any.
TookTN(g) == {x \in msgs \ msgs' : x.k = "tn" /\ x.g = g}

Next == Calm \/ World
Spec == Init /\ [][Next]_vars

\* Each calm step is weakly fair, and so is each frame's delivery to its
\* group and machine: a frame on its way is taken in the end.
DeliverTo(g, d) == \E x \in msgs : x.g = g /\ x.d = d /\ Deliver(x)
Fairness ==
  /\ \A g \in G, m \in M :
       /\ WF_core(Stand(g, m)) /\ WF_core(Tell(g, m)) /\ WF_core(HandAway(g, m))
       /\ WF_core(AskPlace(g, m)) /\ WF_core(Grant(m, g)) /\ WF_core(GrantSpare(m, g))
       /\ WF_core(GiveUp(g, m))
       /\ WF_core(DeliverTo(g, m))
  /\ \A g \in G : WF_core(Beat(g)) /\ WF_core(SendTN(g)) /\ WF_core(Abort(g))
  /\ \A m \in M : WF_core(JudgeStalled(m)) /\ WF_core(JudgeHealthy(m)) /\ WF_core(FrontRet(m))
  /\ WF_core(Answer) /\ WF_core(Apply) /\ WF_core(DropResult)
FairSpec == Spec /\ Fairness

(***************************************************************************)
(* Properties.                                                             *)
(***************************************************************************)
TypeOK ==
  /\ \A g \in G : ldr[g] \in 0..N /\ \A m \in M : term[g][m] \in 1..MaxTerm
  /\ \A m \in M : cnt[m] \in 0..Cap /\ rr[m] \in 0..NG

\* At most one leader a group a term. The model keeps one leader a group,
\* so two leaders at once cannot be written in it; what makes them
\* impossible is checked instead: each new leader's term is above every
\* copy's term before it won, and a majority took that term in the win,
\* each from a lower one (a copy votes once a term, raft-term-vote.8, and
\* two majorities meet).
NewTerm(g) == term'[g][ldr'[g]]
OneLeader ==
  [][\A g \in G : NewLeader(g) =>
       /\ \A m \in M : NewTerm(g) > term[g][m]
       /\ Cardinality({v \in M : term[g][v] < NewTerm(g) /\ term'[g][v] = NewTerm(g)}) * 2 > N]_vars

\* No copy takes a leadership while its thread knows its main thread is
\* stalled (watchdog.2), and no transfer moves a leadership to a machine
\* that says draining or retiring (planner-hints.6).
NoBadWin ==
  [][\A g \in G : NewLeader(g) =>
       /\ thr[g][ldr'[g]]
       /\ TookTN(g) # {} => ~leaving[ldr'[g]]]_vars

\* A stand only when the group has no live leader (pre-vote and the lease).
NoDisrupt == [][\A g \in G : NewLeader(g) /\ TookTN(g) = {} => ldr[g] = 0]_vars

\* The cap (handback.3): a member holds at most Cap places at once,
\* counted across its groups by one count, and the count is right: the
\* places held, granted on their way, and returned on their way.
CapHeld == \A m \in M : Cardinality({g \in G : ts[g][m] = "held"}) <= Cap
CountRight == \A m \in M :
  cnt[m] = Cardinality({g \in G : ts[g][m] = "held"}) + rr[m]

\* Every leadership the hand-back pulls back is pulled under a place.
PullsUnderCap ==
  [][\A g \in G : (NewLeader(g) /\ \E x \in TookTN(g) : x.x = "hb") => ts[g][ldr'[g]] = "held"]_vars

\* A member pulls back at most Cap leaderships at a time (handback.3): a
\* hand-back won counts with the places its thread's groups hold.
CapPulls ==
  [][\A g \in G : (NewLeader(g) /\ \E x \in TookTN(g) : x.x = "hb") =>
        Cardinality({h \in G : ts[h][ldr'[g]] = "held"} \cup {g}) <= Cap]_vars

\* The front grants the busiest group waiting first (handback.3).
BusiestFirst ==
  [][\A m \in M, g \in G : (g \in wq[m] \ wq'[m] /\ cnt'[m] > cnt[m]) => \A h \in wq[m] : Busy[h] <= Busy[g]]_vars

\* A result is applied only by the leader of the term that took its call
\* (watchdog.4).
NoLateApply ==
  [][(call.st = "res" /\ call'.st = "done") => (ldr[call.g] = call.l /\ term[call.g][call.l] = call.n)]_vars

\* A transfer pauses its group's writes until it is won or given up
\* (raft-leader-transfer.6), so none starts toward a machine that cannot
\* take it: never one that says draining or retiring (planner-hints.6), a
\* hand-over or hand-back only to a follower whose answers say healthy
\* (watchdog.1, .2, .3), and TIMEOUT-NOW only to a follower that holds the
\* leader's whole log (raft-leader-transfer.3).
Started(g) == xfer'[g].t # 0 /\ (xfer'[g].t # xfer[g].t \/ xfer'[g].k # xfer[g].k)
TransferSound ==
  [][/\ \A g \in G : Started(g) =>
          /\ ~leaving[xfer'[g].t]
          /\ xfer'[g].k \in {"away", "hb"} => cu[g][xfer'[g].t] = "ok"
     /\ \A x \in msgs' \ msgs : (x.k = "tn" /\ x.c = 0) => cu[x.g][x.d] # "no"]_vars

\* No calm step can run and change anything.
AtRest == ~ENABLED <<Calm>>_core
AllUp == \A m \in M : up[m]
Healthy(m) == up[m] /\ main[m]
Fit(m) == Healthy(m) /\ ~leaving[m]
Free ==
  /\ \A m \in M : cnt[m] = 0 /\ wq[m] = {} /\ rr[m] = 0
  /\ \A g \in G, m \in M : ts[g][m] = "idle"

\* At rest with every machine up: every place is back, and every group has
\* a leader (while some machine's main thread takes), its preferred member
\* if that one is healthy and not leaving (handback.1), and no transfer;
\* and a call's result is applied or dropped, unless its main thread is
\* still stalled (watchdog.4).
\* No bound's term limit is ever reached on the design (each bound's
\* MaxTerm leaves room), so a rest that the limit cut fails here too.
NoStuck ==
  (AtRest /\ AllUp) =>
    /\ Free
    /\ \A g \in G :
         /\ (\E m \in M : Healthy(m)) => ldr[g] # 0
         /\ Fit(pref[g]) => ldr[g] = pref[g]
         /\ xfer[g].t = 0
    /\ call.st # "res"
    /\ call.st = "main" => ~main[call.l]

\* At rest with a majority up and a main thread that takes, every group has
\* a leader: a stalled copy still votes (watchdog.2, HEAL 2.8).
Elects ==
  (AtRest /\ Cardinality({m \in M : up[m]}) * 2 > N /\ \E m \in M : Healthy(m)) =>
    \A g \in G : ldr[g] # 0

\* At rest, while some machine is fit, no group is led by a machine that is
\* stalled or says draining: each was handed away (watchdog.1, clean-stop.7).
StallLeadsNone ==
  (AtRest /\ \E m \in M : Fit(m)) =>
    \A g \in G : ldr[g] # 0 => Fit(ldr[g])

\* At rest with every machine up, a group whose last lead hint named a
\* healthy machine that is not leaving is led by it: the hand-back does not
\* undo the hint (planner-hints.3).
HintKept ==
  (AtRest /\ AllUp) => \A g \in G : (hn[g] # 0 /\ Fit(hn[g])) => ldr[g] = hn[g]

\* The model's term limit is never reached: it cuts no run of the design.
TermRoom == \A g \in G, m \in M : term[g][m] < MaxTerm

\* Every fair run comes to rest.
Settles == <>[]AtRest

(***************************************************************************)
(* Reach checks: each says a goal is never reached; TLC must find it      *)
(* violated.                                                               *)
(***************************************************************************)
\* Every group re-elected while machine 1, which led them all, is down.
NotReElected == ~(~up[1] /\ \A g \in G : ldr[g] \notin {0, 1})
\* After machine 1 crashed and came back, every group led by its preferred
\* member again, by the hand-back: a term past the one another machine won
\* while machine 1 was down (one crash leaves no other way to term 3).
NotPrefBack == ~(bud.crash > 0 /\ up[1] /\ \A g \in G : ldr[g] = pref[g] /\ term[g][ldr[g]] >= 3)
\* A member's places all out and a group of its waiting for one.
NotCapFull == ~(\E m \in M : cnt[m] = Cap /\ wq[m] # {})
\* With no crash, machine 1, which led every group, stalled and every
\* group handed away, each by its own transfer.
NotAllAway == ~(bud.crash = 0 /\ ~main[1] /\ \A g \in G : ldr[g] \notin {0, 1})
\* A hand-back given up after a frame was lost, its place back, and the
\* group then led by its preferred member.
NotBackAfterLoss == ~(\E g \in gu : ldr[g] = pref[g] /\ cnt[pref[g]] = 0)
\* A group elects a leader with the vote of a copy whose main thread is
\* stalled (watchdog.2: a stalled copy still votes).
NoStalledVote ==
  [][\A g \in G : (NewLeader(g) /\ TookTN(g) = {}) =>
       \A v \in M \ {ldr'[g]} : ~main[v] => term'[g][v] = term[g][v]]_vars
\* A copy wins after its front judged its main thread stalled, before its
\* thread was told: the hand-off's lag (README, what the model found).
NoLagWin == [][\A g \in G : NewLeader(g) => judged[ldr'[g]]]_vars
=============================================================================
