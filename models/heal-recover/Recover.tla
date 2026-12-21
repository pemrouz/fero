------------------------------ MODULE Recover ------------------------------
(***************************************************************************)
(* The home group's recovery window: spec/HEAL.md 2.15 and 5.2 item 9;     *)
(* LAYERS 8.4 fix 4 and E-51 on the design branch.                        *)
(*                                                                         *)
(* Four machines. Machines 1, 2 and 3 hold the home group (group 0), whose *)
(* config is the three of them, at incarnation 1. Machine D (4) holds a    *)
(* copy of another group of the resource and no copy of the home group:   *)
(* it keeps the home records by a reader on the home log (home-records.1). *)
(* One client writes.                                                      *)
(*                                                                         *)
(* The operator's recover command, run on machine Op, restarts the home    *)
(* group on the copies that answer, from the longest log any of them      *)
(* holds, at incarnation 2. Dropped copies may only be cut off: two of     *)
(* them are a majority of the old config and can go on under incarnation  *)
(* 1 (the window). An old copy learns of the recovery from a Raft frame of *)
(* the new incarnation, or from a resource check that names it, and then  *)
(* stops and comes back as a new copy. A copy takes no Raft frame of      *)
(* another incarnation. A client holds the home incarnation from its      *)
(* check and refuses an answer on a link whose check gave a lower one.    *)
(*                                                                         *)
(* Raft is cut down: each incarnation's group has one log (a lineage);    *)
(* each copy holds a prefix of it; an election is won by a majority of    *)
(* the config that holds no more; the commit is the highest index a       *)
(* majority holds (README, "The world").                                  *)
(*                                                                         *)
(* Lines marked "@rule <id>" hold a ledger rule; "line:" names a line     *)
(* that is part of how a rule is carried out. Fix names the changes a     *)
(* variant turns on (README, "What the model found").                    *)
(***************************************************************************)
EXTENDS Naturals, Sequences, FiniteSets

CONSTANTS
  Fix,       \* the changes on: "answer", "push", "tell"
  Lead0,     \* the home group's leader at the start (0: none yet)
  Op,        \* the server the operator asks to recover (one of 1..3)
  CrashSet,  \* the machines that may crash
  MaxCrash,  \* crashes, in all
  Cut0,      \* the links between servers cut at the start
  Cuts,      \* the links between servers that may be cut, each a set of two
  MaxCut,    \* cuts, in all
  Askers,    \* the servers whose asks to other servers the world may send
  Lc0,       \* each server link's check at the start: 0 none made yet, 1 made
  Regrow,    \* TRUE: healing adds machines to the recovered group as learners
  CliSrv,    \* the servers the client may reach
  Track,     \* TRUE: keep the reach checks' ghosts (ways, win, refused)
  MaxW       \* the client's writes

Srv == 1..4
D == 4
HM == 1..3
Ws == 1..MaxW
Lins == 0..2
Pairs == {p \in SUBSET Srv : Cardinality(p) = 2}
\* The recover record, as a log entry; a client's write is its number.
R == 0

Max(S) == CHOOSE x \in S : \A y \in S : y <= x
Min(a, b) == IF a < b THEN a ELSE b

VARIABLES
  up,        \* up[m]: m runs
  cuts,      \* the links cut now
  ncrash, ncut,
  cp,        \* cp[m]: m's copy of the home group: inc, its incarnation (0
             \* for none); lin, the lineage whose log it holds; has, how much
  llog,      \* llog[i]: the log of lineage i: 1 the old group, 2 the
             \* recovered one (0 is empty)
  cmt,       \* cmt[i]: lineage i's commit index
  ldr,       \* ldr[i]: lineage i's leader, or 0
  cfg2,      \* the recovered group's config: the copies the command kept
  lrn,       \* the learners healing has added to the recovered group
  rinc,      \* the home incarnation D's reader holds
  lc,        \* lc[p]: the incarnation the check on server link p passed
             \* at, in this link's life (0: none)
  cinc,      \* the home incarnation the client holds (0: none yet)
  cchk,      \* cchk[m]: the incarnation the check on the client's link to
             \* m passed at, in this link's life (0: none)
  sent,      \* <<w, m, i>>: write w taken by m into lineage i, unanswered
             \* (its answer goes once w is committed in i, and may come late)
  acked,     \* acked[w]: the lineage the client took w's answer from, or 0
  rec,       \* ghosts: the recovery ran;
  lst,       \*   the list: writes past this index may be lost (99: none);
  pre, pcmt, \*   lineage 1's log and commit at the recovery;
  khas,      \*   the most any kept copy held then;
  crossed,   \*   a copy took a Raft frame of another incarnation;
  ways,      \*   how old copies learned of the recovery;
  win,       \*   lineage 1 committed a write after the recovery;
  refused    \*   the client refused an answer

netv == <<up, cuts, ncrash, ncut>>
raftv == <<llog, cmt, ldr, cfg2, lrn>>
cliv == <<sent, acked>>
ghostv == <<rec, lst, pre, pcmt, khas, crossed, ways, win, refused>>
vars == <<netv, cp, raftv, rinc, lc, cinc, cchk, cliv, ghostv>>

Inc(m) == cp[m].inc
Lin(m) == cp[m].lin
Hs(m) == cp[m].has
\* The home incarnation m says on a resource check: its copy's, or, for D
\* while it holds none, its reader's.
Hinc(m) == IF Inc(m) > 0 THEN Inc(m) ELSE rinc
Cfg(i) == IF i = 1 THEN HM ELSE IF i = 2 THEN cfg2 ELSE {}
Lrn(i) == IF i = 2 THEN lrn ELSE {}
Linked(a, b) == a # b /\ up[a] /\ up[b] /\ {a, b} \notin cuts
\* v answers the server s the operator asks.
Answers(s, v) == v = s \/ Linked(s, v)
Maj(i, S) == 2 * Cardinality(S) > Cardinality(Cfg(i))
Same(i, S) == {v \in S : Inc(v) = i}
Holders(i, k) == {v \in Same(i, Cfg(i)) : Lin(v) = i /\ Hs(v) >= k}
CommitIdx(i) == Max({cmt[i]} \cup {k \in 1..Len(llog[i]) : Maj(i, Holders(i, k))})
\* Raft's vote: the copies of i's config, up and linked to c, that hold no
\* more than c, whatever their incarnation (the fence is a rule).
Ballot(i, c) == {v \in Cfg(i) : up[v] /\ (v = c \/ Linked(c, v)) /\ Hs(v) <= Hs(c)}
InLog(w, L) == \E k \in 1..Len(L) : L[k] = w
Committed(i) == SubSeq(llog[i], 1, Min(cmt[i], Len(llog[i])))
\* A new copy of incarnation i: empty, born from (or waiting for) a frame.
New(i) == [inc |-> i, lin |-> i, has |-> 0]
\* The groups m led, once its copy stops: none.
Unlead(m) == [j \in Lins |-> IF ldr[j] = m THEN 0 ELSE ldr[j]]
Wants == \E w \in Ws : acked[w] = 0
\* The client holds a link it can use to a leader: checked, at no lower an
\* incarnation than the client holds (or it would refuse the answers).
Usable(x) == cchk[x] > 0 /\ cchk[x] >= cinc /\ Inc(x) > 0 /\ ldr[Inc(x)] = x
\* The client looks for a leader, a check on each new link, only while it
\* has a write to make and no link it can use (soft-directory.9).
Seeks == Wants /\ ~\E x \in Srv : Usable(x)
\* a sends Raft frames to its config's voters: as their leader, or as a
\* candidate while it hears no leader.
Sends(a) == IF ldr[Inc(a)] \in {0, a} THEN TRUE ELSE ~Linked(a, ldr[Inc(a)])
\* With "push", a server makes the check again on a link whose check passed
\* below its own home incarnation, or on a new link.
PushNow(a, b) == a # b /\ "push" \in Fix /\ lc[{a, b}] < Hinc(a)
\* Why a's ask to b carries a check: the world's ask (an asker's first on
\* the link), or a push.
Asks(a, b) == (a # b /\ a \in Askers /\ lc[{a, b}] = 0) \/ PushNow(a, b)

Upd(old, new) == new

\* MUTATE-BEGIN

\* recover.1 to .3, meta-directory.2: the operator's command, on server Op.
\* It lists the writes that may be lost (every write past the end of the
\* log it keeps), refuses while a voter it would drop answers, and restarts
\* the group on the copies that answer, from the longest log any of them
\* holds, as a new config. The recovered group is incarnation 2, in its own
\* log (the recover record) and in what its copies say on a check.
Recover(keep, k) ==
  /\ ~rec                                                      \* env
  /\ up[Op]                                                    \* env
  /\ Op \in keep                                               \* env
  /\ keep \subseteq {v \in HM : Inc(v) = 1 /\ Answers(Op, v)}  \* env
  /\ k \in {Hs(v) : v \in keep}                                \* env
  /\ \A v \in HM \ keep : ~Answers(Op, v)                      \* @rule recover.2
  /\ \A v \in keep : Hs(v) <= k                                \* @rule recover.3 longest
  /\ lst' = k                                                  \* @rule recover.1
  /\ cfg2' = keep                                              \* @rule recover.3 config
  /\ llog' = [llog EXCEPT ![2] = SubSeq(llog[1], 1, k) \o <<R>>]   \* @rule meta-directory.2 own-log
  /\ cp' = [v \in Srv |-> IF v \in keep THEN [inc |-> 2, lin |-> 2, has |-> k + 1] ELSE cp[v]]   \* @rule recover.3 meta-directory.2
  /\ cmt' = [cmt EXCEPT ![2] = k + 1]                          \* env
  /\ ldr' = [ldr EXCEPT ![1] = IF @ \in keep THEN 0 ELSE @]    \* env
  /\ rec' = TRUE                                               \* env
  /\ pre' = llog[1]                                            \* env
  /\ pcmt' = cmt[1]                                            \* env
  /\ khas' = Max({Hs(v) : v \in keep})                         \* env
  /\ UNCHANGED <<netv, lrn, rinc, lc, cinc, cchk, cliv, crossed, ways, win, refused>>

\* Raft's append in lineage i, from its leader to a copy of its config or a
\* learner. HEAL 2.15: a copy takes no Raft frame of another incarnation.
Copy(i, f) ==
  /\ ldr[i] # 0                                                \* env
  /\ f \in (Cfg(i) \cup Lrn(i)) \ {ldr[i]}                     \* env
  /\ Linked(ldr[i], f)                                         \* env
  /\ Lin(f) # i \/ Hs(f) < Len(llog[i])                        \* env
  /\ Inc(f) = i                                                \* @rule line:fence-append
  /\ cp' = [cp EXCEPT ![f] = [inc |-> Inc(f), lin |-> i, has |-> Len(llog[i])]]   \* env
  /\ crossed' = (crossed \/ Inc(f) # i)                        \* env
  /\ UNCHANGED <<netv, raftv, rinc, lc, cinc, cchk, cliv, rec, lst, pre, pcmt, khas, ways, win, refused>>

\* Raft's election in lineage i. HEAL 2.15: a vote ask of another
\* incarnation is dropped, so only copies of i vote.
Elect(i, c) ==
  /\ ldr[i] = 0                                                \* env
  /\ c \in Cfg(i)                                              \* env
  /\ up[c]                                                     \* env
  /\ Inc(c) = i /\ Lin(c) = i                                  \* env
  /\ Maj(i, Ballot(i, c))                                      \* env
  /\ Maj(i, Same(i, Ballot(i, c)))                             \* @rule line:fence-vote
  /\ ldr' = [ldr EXCEPT ![i] = c]                              \* env
  /\ llog' = [llog EXCEPT ![i] = SubSeq(@, 1, Hs(c))]          \* env
  /\ cp' = [v \in Srv |-> IF Lin(v) = i THEN [cp[v] EXCEPT !.has = Min(@, Hs(c))] ELSE cp[v]]   \* env
  /\ crossed' = (crossed \/ ~Maj(i, Same(i, Ballot(i, c))))    \* env
  /\ UNCHANGED <<netv, cmt, cfg2, lrn, rinc, lc, cinc, cchk, cliv, rec, lst, pre, pcmt, khas, ways, win, refused>>

\* HEAL 2.15, meta-directory.3: a frame of a higher incarnation reaches a
\* machine the leader sends to: its copy stops and comes back as a new copy
\* of that incarnation, born from the frame (one that holds no copy, as D,
\* is born from it).
FrameUp(i, f) ==
  /\ ldr[i] # 0                                                \* env
  /\ f \in (Cfg(i) \cup Lrn(i)) \ {ldr[i]}                     \* env
  /\ Linked(ldr[i], f)                                         \* env
  /\ Inc(f) < i                                                \* @rule line:frame-higher
  /\ cp' = [cp EXCEPT ![f] = New(i)]                           \* @rule meta-directory.3 new-copy
  /\ ldr' = Unlead(f)                                          \* env
  /\ ways' = IF Track /\ Inc(f) = 1 THEN ways \cup {"frame"} ELSE ways   \* env
  /\ UNCHANGED <<netv, llog, cmt, cfg2, lrn, rinc, lc, cinc, cchk, cliv, rec, lst, pre, pcmt, khas, crossed, win, refused>>

\* With "answer": a copy that gets a frame of a lower incarnation drops it
\* and answers with its own; the sender stops and comes back as a new copy.
Bounce(a, b) ==
  /\ "answer" \in Fix                                          \* env
  /\ Inc(a) > 0                                                \* env
  /\ a \in Cfg(Inc(a))                                         \* env
  /\ b \in Cfg(Inc(a)) \ {a}                                   \* env
  /\ Linked(a, b)                                              \* env
  /\ Sends(a)                                                  \* env
  /\ Inc(b) > Inc(a)                                           \* @rule line:fence-answers
  /\ cp' = [cp EXCEPT ![a] = New(Inc(b))]                      \* @rule meta-directory.3 new-copy
  /\ ldr' = Unlead(a)                                          \* env
  /\ ways' = IF Track THEN ways \cup {"reply"} ELSE ways      \* env
  /\ UNCHANGED <<netv, llog, cmt, cfg2, lrn, rinc, lc, cinc, cchk, cliv, rec, lst, pre, pcmt, khas, crossed, win, refused>>

\* The client's first ask on its link to m carries the check: the same home
\* incarnation, or the client's first contact, passes, and the client holds
\* the server's. A check made again (with "tell") is made on a new link: the
\* old link's answers in flight go with it (a link keeps its order, so they
\* would have come before).
CPass(m) ==
  /\ Seeks                                                     \* env
  /\ m \in CliSrv                                              \* env
  /\ cchk[m] = 0 \/ ("tell" \in Fix /\ cchk[m] < cinc)         \* @rule line:recheck-lower
  /\ up[m]                                                     \* env
  /\ cinc = 0 \/ cinc = Hinc(m)                                \* @rule line:check-same
  /\ cchk' = [cchk EXCEPT ![m] = Hinc(m)]                      \* @rule line:link-holds
  /\ cinc' = Hinc(m)                                           \* @rule line:client-holds
  /\ sent' = {s \in sent : s[2] # m}                           \* @rule line:relink
  /\ UNCHANGED <<netv, cp, raftv, rinc, lc, acked, ghostv>>

\* meta-directory.3 by a client's check: the client names a higher home
\* incarnation than m's copy holds; the copy stops and comes back as a new
\* copy, and the ask is answered wrong-cluster.
CUp(m) ==
  /\ Seeks                                                     \* env
  /\ m \in CliSrv                                              \* env
  /\ cchk[m] = 0 \/ ("tell" \in Fix /\ cchk[m] < cinc)         \* @rule line:recheck-lower
  /\ up[m]                                                     \* env
  /\ Inc(m) > 0                                                \* env
  /\ cinc > Inc(m)                                             \* @rule meta-directory.3 check-higher
  /\ cp' = [cp EXCEPT ![m] = New(cinc)]                        \* @rule meta-directory.3 new-copy
  /\ ldr' = Unlead(m)                                          \* env
  /\ ways' = IF Track THEN ways \cup {"client"} ELSE ways     \* env
  /\ UNCHANGED <<netv, llog, cmt, cfg2, lrn, rinc, lc, cinc, cchk, cliv, rec, lst, pre, pcmt, khas, crossed, win, refused>>

\* With "tell": a failed check is answered with the server's home
\* incarnation, and a client that holds a lower one takes it; and a link
\* whose check gave a lower incarnation than the client holds is checked
\* again on its next ask (the guard above each check).
CDown(m) ==
  /\ "tell" \in Fix                                            \* env
  /\ Seeks                                                     \* env
  /\ m \in CliSrv                                              \* env
  /\ cchk[m] = 0 \/ ("tell" \in Fix /\ cchk[m] < cinc)         \* @rule line:recheck-lower
  /\ up[m]                                                     \* env
  /\ cinc > 0                                                  \* env
  /\ cinc < Hinc(m)                                            \* @rule line:tell-higher
  /\ cinc' = Hinc(m)                                           \* @rule line:client-takes-higher
  /\ UNCHANGED <<netv, cp, raftv, rinc, lc, cchk, cliv, ghostv>>

\* A server's ask carries the check (meta-directory.7): the same home
\* incarnation passes, and the link holds it.
SPass(a, b) ==
  /\ Linked(a, b)                                              \* env
  /\ Asks(a, b)                                                \* env
  /\ Hinc(a) = Hinc(b)                                         \* @rule line:check-same
  /\ lc' = [lc EXCEPT ![{a, b}] = IF @ = 0 THEN Hinc(a) ELSE @]   \* @rule line:check-once
  /\ UNCHANGED <<netv, cp, raftv, rinc, cinc, cchk, cliv, ghostv>>

\* meta-directory.7, meta-directory.3 by a server's check: the asker names a
\* higher home incarnation than b's copy holds; the copy stops and comes
\* back as a new copy.
SUp(a, b) ==
  /\ Linked(a, b)                                              \* env
  /\ Asks(a, b)                                                \* env
  /\ Inc(b) > 0                                                \* env
  /\ Hinc(a) > Inc(b)                                          \* @rule meta-directory.7 check-higher
  /\ cp' = [cp EXCEPT ![b] = New(Hinc(a))]                     \* @rule meta-directory.3 new-copy
  /\ ldr' = Unlead(b)                                          \* env
  /\ ways' = IF Track THEN ways \cup {IF a = D THEN "member" ELSE "home"} ELSE ways   \* env
  /\ UNCHANGED <<netv, llog, cmt, cfg2, lrn, rinc, lc, cinc, cchk, cliv, rec, lst, pre, pcmt, khas, crossed, win, refused>>

\* home-records.1: D, which holds no copy of the home group, keeps the home
\* records by a reader on the home log, from a home copy it has a link to;
\* it never takes a lower incarnation than it holds.
Read(m) ==
  /\ Inc(D) = 0                                                \* env
  /\ Linked(D, m)                                              \* env
  /\ Inc(m) > 0                                                \* env
  /\ Inc(m) >= rinc                                            \* @rule line:reader-no-lower
  /\ rinc' = Inc(m)                                            \* @rule home-records.1
  /\ ways' = IF Track /\ Inc(m) > rinc THEN ways \cup {"log"} ELSE ways   \* env
  /\ UNCHANGED <<netv, cp, raftv, lc, cinc, cchk, cliv, rec, lst, pre, pcmt, khas, crossed, win, refused>>

\* HEAL 2.15: once w is committed in the lineage i that took it, m's answer
\* comes on the link the ask went on, at any later time while that link
\* lives (late too, after m's copy stopped). The client takes it only on a
\* link whose check gave the home incarnation it holds, or a higher one; it
\* refuses a lower one.
Take(w, m, i) ==
  /\ <<w, m, i>> \in sent                                      \* env
  /\ cchk[m] > 0                                               \* env
  /\ InLog(w, Committed(i))                                    \* env
  /\ cchk[m] >= cinc                                           \* @rule line:client-refuses-lower
  /\ acked' = [acked EXCEPT ![w] = IF @ = 0 THEN i ELSE @]     \* env
  /\ sent' = sent \ {<<w, m, i>>}                              \* env
  /\ UNCHANGED <<netv, cp, raftv, rinc, lc, cinc, cchk, ghostv>>

\* MUTATE-END

(***************************************************************************)
(* Raft's commit and check quorum, healing's growth, the client's writes   *)
(* and its refusal, and the world (not mutated).                           *)
(***************************************************************************)

Commit(i) ==
  /\ CommitIdx(i) > cmt[i]
  /\ cmt' = [cmt EXCEPT ![i] = CommitIdx(i)]
  /\ win' = (win \/ (Track /\ rec /\ i = 1))
  /\ UNCHANGED <<netv, cp, llog, ldr, cfg2, lrn, rinc, lc, cinc, cchk, cliv,
                 rec, lst, pre, pcmt, khas, crossed, ways, refused>>

\* A leader that does not hear a majority of its config's copies of its
\* incarnation steps down (check quorum).
StepDown(i) ==
  /\ ldr[i] # 0
  /\ ~Maj(i, {v \in Same(i, Cfg(i)) : v = ldr[i] \/ Linked(ldr[i], v)})
  /\ ldr' = [ldr EXCEPT ![i] = 0]
  /\ UNCHANGED <<netv, cp, llog, cmt, cfg2, lrn, rinc, lc, cinc, cchk, cliv, ghostv>>

\* Healing grows the recovered group: its leader adds a machine it reaches
\* as a learner, up to three copies. Which machine is healing's pick.
Grow(m) ==
  /\ Regrow
  /\ rec
  /\ ldr[2] # 0
  /\ m \notin cfg2 \cup lrn
  /\ Linked(ldr[2], m)
  /\ Cardinality(cfg2 \cup lrn) < 3
  /\ lrn' = lrn \cup {m}
  /\ UNCHANGED <<netv, cp, llog, cmt, ldr, cfg2, rinc, lc, cinc, cchk, cliv, ghostv>>

\* The client sends write w on its checked link to m, which takes it if it
\* leads its lineage. It does not send where it would refuse the answer. A leader whose log already holds w (a copy sent
\* before, or one the recovery kept) takes it once: it answers it from its
\* stream's kept answer once w is committed (stream numbers).
Send(m, w) ==
  /\ acked[w] = 0
  /\ cchk[m] > 0
  /\ cchk[m] >= cinc
  /\ Inc(m) > 0
  /\ ldr[Inc(m)] = m
  /\ <<w, m, Inc(m)>> \notin sent
  /\ llog' = IF InLog(w, llog[Inc(m)]) THEN llog ELSE [llog EXCEPT ![Inc(m)] = Append(@, w)]
  /\ cp' = IF InLog(w, llog[Inc(m)]) THEN cp ELSE [cp EXCEPT ![m].has = Len(llog[Inc(m)]) + 1]
  /\ sent' = sent \cup {<<w, m, Inc(m)>>}
  /\ UNCHANGED <<netv, cmt, ldr, cfg2, lrn, rinc, lc, cinc, cchk, acked, ghostv>>

\* The client drops an answer on a link whose check gave a lower home
\* incarnation than it holds (the other side of Take's rule).
Refuse(w, m, i) ==
  /\ <<w, m, i>> \in sent
  /\ cchk[m] > 0
  /\ InLog(w, Committed(i))
  /\ cchk[m] < cinc
  /\ sent' = sent \ {<<w, m, i>>}
  /\ refused' = (refused \/ Track)
  /\ UNCHANGED <<netv, cp, raftv, rinc, lc, cinc, cchk, acked,
                 rec, lst, pre, pcmt, khas, crossed, ways, win>>

\* A crash: the machine's links go, with their checks and the answers on
\* them; its disk stays; it leads nothing.
Crash(m) ==
  /\ m \in CrashSet
  /\ up[m]
  /\ ncrash < MaxCrash
  /\ up' = [up EXCEPT ![m] = FALSE]
  /\ ncrash' = ncrash + 1
  /\ ldr' = Unlead(m)
  /\ lc' = [p \in Pairs |-> IF m \in p THEN 0 ELSE lc[p]]
  /\ cchk' = [cchk EXCEPT ![m] = 0]
  /\ sent' = {s \in sent : s[2] # m}
  /\ UNCHANGED <<cuts, ncut, cp, llog, cmt, cfg2, lrn, rinc, cinc, acked, ghostv>>

Restart(m) ==
  /\ ~up[m]
  /\ up' = [up EXCEPT ![m] = TRUE]
  /\ UNCHANGED <<cuts, ncrash, ncut, cp, raftv, rinc, lc, cinc, cchk, cliv, ghostv>>

\* A cut ends the link's life, and its check with it; a heal makes a new
\* link, with no check yet.
Cut(p) ==
  /\ p \in Cuts \ cuts
  /\ ncut < MaxCut
  /\ cuts' = cuts \cup {p}
  /\ ncut' = ncut + 1
  /\ lc' = [lc EXCEPT ![p] = 0]
  /\ UNCHANGED <<up, ncrash, cp, raftv, rinc, cinc, cchk, cliv, ghostv>>

\* A heal mends every cut link at once.
Heal ==
  /\ cuts # {}
  /\ cuts' = {}
  /\ UNCHANGED <<up, ncrash, ncut, cp, raftv, rinc, lc, cinc, cchk, cliv, ghostv>>

Init ==
  /\ up = [m \in Srv |-> TRUE]
  /\ cuts = Cut0 /\ ncrash = 0 /\ ncut = 0
  /\ cp = [m \in Srv |-> IF m \in HM THEN New(1) ELSE New(0)]
  /\ llog = [i \in Lins |-> <<>>]
  /\ cmt = [i \in Lins |-> 0]
  /\ ldr = [i \in Lins |-> IF i = 1 THEN Lead0 ELSE 0]
  /\ cfg2 = {} /\ lrn = {}
  /\ rinc = 1
  /\ lc = [p \in Pairs |-> IF p \in Cut0 THEN 0 ELSE Lc0]
  /\ cinc = 0 /\ cchk = [m \in Srv |-> 0]
  /\ sent = {} /\ acked = [w \in Ws |-> 0]
  /\ rec = FALSE /\ lst = 99 /\ pre = <<>> /\ pcmt = 0 /\ khas = 0
  /\ crossed = FALSE /\ ways = {} /\ win = FALSE /\ refused = FALSE

\* The design's steps, Raft's and the client's, with no fault: the calm
\* steps. A server's check is calm only as a push. The operator has asked
\* for one recovery at the start: the command must run once Op is up, so
\* it is a calm step too; when it runs is the world's pick, as any step's.
Calm ==
  \/ \E keep \in SUBSET HM, k \in 0..4 : Recover(keep, k)
  \/ \E i \in 1..2, c \in Srv : Elect(i, c)
  \/ \E i \in 1..2, f \in Srv : Copy(i, f) \/ FrameUp(i, f)
  \/ \E i \in 1..2 : Commit(i) \/ StepDown(i)
  \/ \E a, b \in Srv : Bounce(a, b)
  \/ \E a, b \in Srv : PushNow(a, b) /\ (SPass(a, b) \/ SUp(a, b))
  \/ \E m \in Srv : Read(m) \/ Grow(m) \/ CPass(m) \/ CUp(m) \/ CDown(m)
  \/ \E m \in Srv, w \in Ws : Send(m, w)
  \/ \E m \in Srv, w \in Ws, i \in 1..2 : Take(w, m, i) \/ Refuse(w, m, i)
\* Crashes, cuts and the servers' own asks: the world's.
World ==
  \/ \E m \in Srv : Crash(m) \/ Restart(m)
  \/ \E p \in Pairs : Cut(p)
  \/ Heal
  \/ \E a \in Askers, b \in Srv \ Askers : (lc[{a, b}] = 0) /\ (SPass(a, b) \/ SUp(a, b))

Next == Calm \/ World
Spec == Init /\ [][Next]_vars

FairSpec ==
  /\ Spec
  /\ WF_vars(\E keep \in SUBSET HM, k \in 0..4 : Recover(keep, k))
  /\ \A i \in 1..2, c \in Srv : WF_vars(Elect(i, c))
  /\ \A i \in 1..2, f \in Srv : WF_vars(Copy(i, f)) /\ WF_vars(FrameUp(i, f))
  /\ \A i \in 1..2 : WF_vars(Commit(i)) /\ WF_vars(StepDown(i))
  /\ \A a, b \in Srv : WF_vars(Bounce(a, b))
  /\ \A a, b \in Srv : WF_vars(PushNow(a, b) /\ (SPass(a, b) \/ SUp(a, b)))
  /\ \A m \in Srv : WF_vars(Read(m)) /\ WF_vars(Grow(m))
  /\ \A m \in Srv : WF_vars(CPass(m)) /\ WF_vars(CUp(m)) /\ WF_vars(CDown(m))
  /\ \A m \in Srv, w \in Ws : WF_vars(Send(m, w))
  /\ \A m \in Srv, w \in Ws, i \in 1..2 :
       WF_vars(Take(w, m, i)) /\ WF_vars(Refuse(w, m, i))

(***************************************************************************)
(* Properties.                                                             *)
(***************************************************************************)

\* HEAL 2.15: no Raft frame crosses incarnations. A copy holds only its own
\* incarnation's log, and no step took a frame or a vote of another.
NoMix == \A m \in Srv : Lin(m) = Inc(m)
NoCross == ~crossed

\* Raft's own safety, in the cut-down Raft: a log never drops below its
\* commit.
RaftKept == \A i \in 1..2 : cmt[i] <= Len(llog[i])

\* The frame: a leader runs and is a copy of its lineage.
LeadUp == \A i \in 1..2 : ldr[i] # 0 => up[ldr[i]] /\ Inc(ldr[i]) = i

\* The client holds at least the incarnation each of its links' checks gave.
ClientHolds == \A m \in Srv : cchk[m] <= cinc

\* No one goes back: the client's held incarnation and the one each server
\* says on a check never go down.
NoGoBack == [][/\ cinc' >= cinc
               /\ \A m \in Srv : Hinc(m)' >= Hinc(m)]_vars

\* HEAL 2.15: a client that holds the new incarnation takes no answer from
\* the old one: a write it takes as committed is then the new group's.
ClientNoOld ==
  [][\A w \in Ws : (acked[w] = 0 /\ acked'[w] # 0 /\ cinc = 2) => acked'[w] = 2]_vars

\* recover.1: no write is lost that the command did not list. A write that
\* was committed at the recovery, at an index the list does not name, is in
\* the recovered log; a write the client took from the recovered group
\* stays committed there.
NoLostUnlisted ==
  rec =>
    /\ \A k \in 1..Min(pcmt, lst) : k <= Len(llog[2]) /\ llog[2][k] = pre[k]
    /\ \A w \in Ws : acked[w] = 2 => InLog(w, Committed(2))

\* recover.3: the recovered log holds everything any kept copy held.
KeepsHeld ==
  rec => /\ Len(llog[2]) >= khas
         /\ \A k \in 1..khas : llog[2][k] = pre[k]

\* recover.2: the command drops no voter that answers the server it runs on.
NoDropAnswering ==
  [][(~rec /\ rec') => \A v \in HM \ cfg2' : ~Answers(Op, v)]_vars

\* No calm step can run and change anything.
Quiet == ~ENABLED <<Calm>>_vars
\* At rest, every machine up and every link whole.
Calmed == Quiet /\ (\A m \in Srv : up[m]) /\ cuts = {}
Cur == IF rec THEN 2 ELSE 1
\* At rest with every machine up and every link whole: the recovery has
\* run; the group in force has a leader and has committed its log; no
\* answer is in flight; and every machine says the incarnation in force on
\* a check (D by its reader: home-records.1).
NoStuck ==
  Calmed => /\ rec
            /\ ldr[Cur] # 0
            /\ cmt[Cur] = Len(llog[Cur])
            /\ \A s \in sent : ~InLog(s[1], Committed(s[3]))
            /\ \A m \in Srv : Hinc(m) = Cur
\* ... and, after a recovery, no copy of the old incarnation is left.
NoOldLeft == (Calmed /\ rec) => \A m \in Srv : Inc(m) # 1
\* ... and the client has had each of its writes answered.
ClientServed == Calmed => ~Wants
\* At rest, no machine that holds the new incarnation has a live link to a
\* copy of the old one (whatever else is down or cut): once one reaches an
\* old copy, the old copy learns.
EndsOnReach ==
  Quiet => \A a, b \in Srv : (Linked(a, b) /\ Hinc(a) = 2) => Inc(b) # 1
\* The four at rest, with Quiet found once: the bounds' invariant.
Rest ==
  LET q == Quiet
      calmed == q /\ (\A m \in Srv : up[m]) /\ cuts = {}
  IN /\ calmed => /\ rec
                  /\ ldr[Cur] # 0
                  /\ cmt[Cur] = Len(llog[Cur])
                  /\ \A s \in sent : ~InLog(s[1], Committed(s[3]))
                  /\ \A m \in Srv : Hinc(m) = Cur
                  /\ rec => \A m \in Srv : Inc(m) # 1
                  /\ ~Wants
     /\ q => \A a, b \in Srv : (Linked(a, b) /\ Hinc(a) = 2) => Inc(b) # 1
\* Never at rest, every machine up and every link whole, while the old
\* group has a leader and has committed a write since the recovery: the
\* window does not stay open (implied by NoOldLeft; with Track, for the
\* design as written).
WindowShut == ~(Calmed /\ win /\ ldr[1] # 0)
\* Every fair run comes to rest.
Settles == <>[]Quiet

(***************************************************************************)
(* Reach checks: each says a goal is never reached; TLC must find it       *)
(* violated.                                                               *)
(***************************************************************************)
\* The operator's command runs.
NotRecovered == ~rec
\* The recovered group takes a write the client then takes as committed.
NotNewWrite == ~\E w \in Ws : acked[w] = 2
\* D, a member of another group, learns the new incarnation by the home log.
NotByLog == "log" \notin ways
\* An old copy learns it from a check by D, another group's member.
NotByMember == "member" \notin ways
\* An old copy learns it from a check by a new home copy.
NotByHome == "home" \notin ways
\* An old copy learns it from a client's check.
NotByClient == "client" \notin ways
\* An old copy learns it from a Raft frame of the new incarnation.
NotByFrame == "frame" \notin ways
\* An old copy learns it from the answer to a frame it sent ("answer").
NotByReply == "reply" \notin ways
\* The window: the old copies commit a write under the old incarnation
\* after the recovery.
NotWindow == ~win
\* The client refuses an answer from the old incarnation.
NotRefused == ~refused
=============================================================================
