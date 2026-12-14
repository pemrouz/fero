------------------------------- MODULE Lapse -------------------------------
(***************************************************************************)
(* The client model's second part (spec/slices.json): a session lapse that *)
(* has not committed. One client with sessions one after another, its      *)
(* lease in `#sessions`, and its writes to one data group `G`, on servers   *)
(* whose copies of `#sessions` apply its log at their own pace. Raft is     *)
(* abstract. See README.md, "The lapse part", for the world, the rules and *)
(* the properties, all written before this model.                          *)
(*                                                                         *)
(* A message has the fields t, its kind ("w" a write's copy, "r" a copy of *)
(* a session's ask to `#sessions`, "aw" and "ar" their answers); w, the     *)
(* write; s, the session; j, the session's ask (0 its register, then its   *)
(* renews); c, the copy's slot (0 on an answer); code, an answer's.        *)
(***************************************************************************)
EXTENDS Integers, Sequences, FiniteSets, TLC

CONSTANTS Srv,       \* the servers, model values
          W,         \* the client's writes
          R,         \* the renews of a session
          Lives,     \* the sessions the client may take, one after another
          Changes,   \* the leader changes, of either group, in all
          Restarts,  \* the restarts of a server's copy of #sessions, in all
          Copies,    \* the copies of one ask in flight at once
          Fence      \* "none", as designed; "read", the change the server page names
                     \* if this fails: G's leader takes a session's write only once
                     \* its copy of #sessions has applied what #sessions had
                     \* committed when it asked (a read of #sessions' commit point);
                     \* "group": each group writes a lapse into its own log, and the
                     \* client waits for each write's own answer (README, the fix)

Sym == Permutations(Srv)
Wr == 1..W
Life == 1..Lives
Cp == 1..Copies
NoW == 0

Msg(t, w, s, j, c, code) == [t |-> t, w |-> w, s |-> s, j |-> j, c |-> c, code |-> code]
Ent(k, s, j) == [k |-> k, s |-> s, j |-> j]    \* an entry of #sessions' log
Ask(s, j) == Ent(IF j = 0 THEN "reg" ELSE "ren", s, j)
Lapse(s) == Ent("lapse", s, 0)
Wait(w, s, j, code, at) == [w |-> w, s |-> s, j |-> j, code |-> code, at |-> at]

VARIABLES
  sess,    \* the client's session now
  ren,     \* the number of that session's ask to #sessions now: 0 its register, then 1..R
  rout,    \* whether that ask is open
  wst,     \* wst[w]: [st |-> "idle", "open", "done" or "told", s |-> its session]
  net,     \* the copies and answers in flight
  sl,      \* the leader of #sessions
  slog,    \* #sessions' log, as its leader holds it
  sc,      \* #sessions' commit point
  swait,   \* answers waiting at #sessions' leader for the commit they rest on
  gl,      \* the leader of G
  glog,    \* G's log, as its leader holds it: [w, s] a write taken
  gc,      \* G's commit point
  gwait,   \* answers waiting at G's leader
  gpend,   \* with Fence "read": copies G's leader holds, each with the commit point it read
  sapp,    \* sapp[x]: how much of #sessions' log server x's copy has applied
  nchg,    \* the leader changes so far
  nrst,    \* the restarts so far
  told,    \* the model's: the writes the client told unknown at a lapse
  broke,   \* the model's: the properties a step broke, by name
  goals,   \* the model's: the reach goals a step met, by name
  unk,     \* the model's: the client's asks to #sessions answered unknown, <<s, j>>
  lost     \* the model's: the sessions whose lapse a leader change lost

vars == <<sess, ren, rout, wst, net, sl, slog, sc, swait, gl, glog, gc, gwait, gpend, sapp,
          nchg, nrst, told, broke, goals, unk, lost>>

\* The index of entry e in log l, 0 if it is not there.
Idx(l, e) == IF \E i \in 1..Len(l) : l[i] = e THEN CHOOSE i \in 1..Len(l) : l[i] = e ELSE 0

\* A session's row at #sessions' log end: registered and not lapsed.
Row(s) == Idx(slog, Ask(s, 0)) > 0 /\ Idx(slog, Lapse(s)) = 0

\* The session's lapse has committed in #sessions.
Committed(s) == \E i \in 1..sc : slog[i] = Lapse(s)

\* The sessions lapsed for server x's copy of G: their lapse is in what x applied.
Lapsed(x) == {s \in Life : \E i \in 1..sapp[x] : slog[i] = Lapse(s)}

\* The answers sent for waits ws. An answer its client can only drop is not sent:
\* one to an ask the client has moved past, and any unknown to a write, which
\* leaves the write open to go again, as its timer does (client/DESIGN.md 2.4).
LiveS(a) == a.s = sess /\ a.j = ren /\ rout
LiveG(a) == wst[a.w].st = "open" /\ wst[a.w].s = a.s
AnsS(ws) == {Msg("ar", NoW, a.s, a.j, 0, a.code) : a \in {b \in ws : LiveS(b)}}
AnsG(ws) == {Msg("aw", a.w, a.s, 0, 0, a.code) : a \in {b \in ws : LiveG(b)}}

\* With Fence "group": a session's lapse in G's own log, as G's leader holds it.
Gone(s) == [w |-> NoW, s |-> s]
FenceAt(s) == Idx(glog, Gone(s))
Due(ws, c) == {a \in ws : a.at <= c}

Init ==
  /\ sess = 1
  /\ ren = 0
  /\ rout = TRUE
  /\ wst = [w \in Wr |-> [st |-> "idle", s |-> 1]]
  /\ net = {}
  /\ sl \in Srv
  /\ slog = <<>>
  /\ sc = 0
  /\ swait = {}
  /\ gl \in Srv
  /\ glog = <<>>
  /\ gc = 0
  /\ gwait = {}
  /\ gpend = {}
  /\ sapp = [x \in Srv |-> 0]
  /\ nchg = 0
  /\ nrst = 0
  /\ told = {}
  /\ broke = {}
  /\ goals = {}
  /\ unk = {}
  /\ lost = {}

Model == <<told, broke, goals, unk, lost>>
SessG == <<sl, slog, sc, swait>>
GG == <<gl, glog, gc, gwait, gpend>>

---------------------------------------------------------------------------
\* The client (client/DESIGN.md 2.4 and 2.7; C7 is not built).

\* A write, made in the session live now; it need not wait for the register.
Issue(w) ==
  /\ wst[w].st = "idle"
  /\ wst' = [wst EXCEPT ![w] = [st |-> "open", s |-> sess]]
  /\ UNCHANGED <<sess, ren, rout, net, sapp, nchg, nrst>> /\ UNCHANGED SessG /\ UNCHANGED GG /\ UNCHANGED Model

\* A copy of an open write, the first or again (its timer, a lost link), same number.
SendW(w, c) ==
  /\ wst[w].st = "open"   \* @rule line:send-open
  /\ Msg("w", w, wst[w].s, 0, c, "") \notin net
  /\ net' = net \cup {Msg("w", w, wst[w].s, 0, c, "")}
  /\ UNCHANGED <<sess, ren, rout, wst, sapp, nchg, nrst>> /\ UNCHANGED SessG /\ UNCHANGED GG /\ UNCHANGED Model

\* A copy of the session's open ask to #sessions, its register or a renew.
SendR(c) ==
  /\ rout
  /\ Msg("r", NoW, sess, ren, c, "") \notin net
  /\ net' = net \cup {Msg("r", NoW, sess, ren, c, "")}   \* @rule presence-rows.1
  /\ UNCHANGED <<sess, ren, rout, wst, sapp, nchg, nrst>> /\ UNCHANGED SessG /\ UNCHANGED GG /\ UNCHANGED Model

\* A write's answer. `done` ends it; `unknown` leaves it open, to go again.
RecvW(m) ==
  /\ m \in net
  /\ m.t = "aw"
  /\ net' = net \ {m}
  /\ IF wst[m.w].st = "open" /\ wst[m.w].s = m.s /\ m.code = "done"   \* @rule line:write-done
     THEN /\ wst' = [wst EXCEPT ![m.w].st = "done"]
          /\ goals' = IF m.s > 1 THEN goals \cup {"newlife"} ELSE goals
          /\ UNCHANGED <<told, broke>>
     ELSE IF wst[m.w].st = "open" /\ wst[m.w].s = m.s /\ m.code = "lapsed"   \* @rule line:write-lapsed
     THEN \* With Fence "group": the write is told it never landed.
          /\ wst' = [wst EXCEPT ![m.w].st = "told"]
          /\ told' = told \cup {m.w}
          /\ broke' = broke \cup (IF \E i \in 1..gc : glog[i].w = m.w THEN {"ToldNeverLands"} ELSE {})
          /\ goals' = goals \cup {"refused"}
     ELSE UNCHANGED <<wst, goals, told, broke>>
  /\ UNCHANGED <<sess, ren, rout, sapp, nchg, nrst, unk, lost>> /\ UNCHANGED SessG /\ UNCHANGED GG

\* The answer to the session's ask to #sessions. An answer to an older ask is dropped.
RecvR(m) ==
  /\ m \in net
  /\ m.t = "ar"
  /\ net' = net \ {m}
  /\ IF m.s = sess /\ m.j = ren /\ rout   \* @rule line:match-renew
     THEN CASE m.code = "done" ->
                 /\ IF ren < R THEN ren' = ren + 1 ELSE ren' = ren
                 /\ rout' = (ren < R)   \* @rule line:renew-next
                 /\ goals' = goals \cup (IF <<m.s, m.j>> \in unk THEN {"renewunknown"} ELSE {})
                                   \cup (IF m.s \in lost /\ m.j > 0 THEN {"lapselost"} ELSE {})
                 /\ broke' = broke \cup (IF \E i \in 1..sc : slog[i] = Ask(sess, ren) THEN {}
                                        ELSE {"RenewCommitted"})
                 /\ UNCHANGED <<sess, wst, told, unk>>
            [] m.code = "conflict" ->
                 \* The lapse: each open write told unknown, the next session, its register.
                 /\ broke' = broke \cup (IF Committed(m.s) THEN {} ELSE {"ConflictCommitted"})
                 /\ IF Fence = "group"   \* @rule line:wait-answers
                    THEN UNCHANGED <<told, wst>>
                    ELSE /\ told' = told \cup {w \in Wr : wst[w].st = "open" /\ wst[w].s = sess}
                         /\ wst' = [w \in Wr |-> IF wst[w].st = "open" /\ wst[w].s = sess   \* @rule line:told
                                                 THEN [wst[w] EXCEPT !.st = "told"] ELSE wst[w]]
                 /\ sess' = sess + 1   \* @rule line:new-life
                 /\ ren' = 0
                 /\ rout' = TRUE
                 /\ UNCHANGED <<goals, unk>>
            [] OTHER -> UNCHANGED <<sess, ren, rout, wst, told, broke, goals, unk>>
     ELSE UNCHANGED <<sess, ren, rout, wst, told, broke, goals, unk>>
  /\ UNCHANGED <<sapp, nchg, nrst, lost>> /\ UNCHANGED SessG /\ UNCHANGED GG

---------------------------------------------------------------------------
\* #sessions (server/DESIGN.md 2.12; the kernel's DESIGN 2.6 and 2.7).

\* The copy m read; answers resting on a commit already made go at once, the rest wait.
SPut(m, ws) ==
  /\ net' = (net \ {m}) \cup AnsS(Due(ws, sc))
  /\ swait' = swait \cup (ws \ Due(ws, sc))

\* The leader reads a copy of a session's ask, on its log end.
SRead(m) ==
  /\ m \in net
  /\ m.t = "r"
  /\ LET e == Ask(m.s, m.j)
         i == Idx(slog, e)
     IN IF i > 0   \* @rule stream-numbers.7
        THEN /\ SPut(m, {Wait(NoW, m.s, m.j, "done", i)})
             /\ slog' = slog
        ELSE IF m.j = 0 \/ Row(m.s)   \* @rule line:renew-row
        THEN /\ slog' = Append(slog, e)
             /\ net' = net \ {m}
             /\ swait' = swait \cup {Wait(NoW, m.s, m.j, "done", Len(slog) + 1)}
        ELSE \* A conflict rests on the log end as it stood: given once that commits.
             /\ SPut(m, {Wait(NoW, m.s, m.j, "conflict", Len(slog))})   \* @rule client-sessions.9
             /\ slog' = slog
  /\ UNCHANGED <<sess, ren, rout, wst, sl, sc, sapp, nchg, nrst>> /\ UNCHANGED GG /\ UNCHANGED Model

\* The lapse writer, on the leader: a session whose row it holds, as an entry.
\* A session of the last life never lapses, which bounds the lives.
SLapse(s) ==
  /\ s < Lives
  /\ Row(s)   \* @rule presence-rows.2
  /\ slog' = Append(slog, Lapse(s))
  /\ UNCHANGED <<sess, ren, rout, wst, net, sl, sc, swait, sapp, nchg, nrst>> /\ UNCHANGED GG /\ UNCHANGED Model

\* A commit: the answers resting on it go out from the leader that judged them.
SCommit ==
  /\ sc < Len(slog)
  /\ sc' = sc + 1
  /\ net' = net \cup AnsS(Due(swait, sc + 1))   \* @rule line:s-commit-answer
  /\ swait' = swait \ Due(swait, sc + 1)
  /\ broke' = broke \cup (IF \E i \in 1..sc : slog[i] = slog[sc + 1] THEN {"SessOnce"} ELSE {})
  /\ UNCHANGED <<sess, ren, rout, wst, sl, slog, gl, glog, gc, gwait, gpend, sapp, nchg, nrst>>
  /\ UNCHANGED <<told, goals, unk, lost>>

\* A leader change: the committed entries and some prefix of the rest are kept;
\* every answer waiting at the old leader is answered unknown (writer-judging.3).
SChange(x, k) ==
  /\ nchg < Changes
  /\ k \in sc..Len(slog)
  /\ sl' = x
  /\ slog' = SubSeq(slog, 1, k)   \* @rule line:s-keep
  /\ swait' = {}   \* @rule writer-judging.3
  /\ unk' = unk \cup {<<a.s, a.j>> : a \in {b \in swait : LiveS(b)}}
  /\ nchg' = nchg + 1
  /\ lost' = lost \cup {s \in Life : \E i \in (k + 1)..Len(slog) : slog[i] = Lapse(s)}
  /\ UNCHANGED <<sess, ren, rout, wst, net, sc, sapp, nrst, told, broke, goals>> /\ UNCHANGED GG

---------------------------------------------------------------------------
\* Each server's copy of #sessions, and the feed to its copy of G
\* (server/DESIGN.md 2.12 item 5: fed only from an applied entry).

\* Server x's copy applies one more committed entry. A lapse applied where G is
\* led answers that session's waiting writes unknown; their entries stay.
SApply(x) ==
  /\ sapp[x] < sc   \* @rule line:apply-committed
  /\ sapp' = [sapp EXCEPT ![x] = sapp[x] + 1]
  /\ LET e == slog[sapp[x] + 1]
         ws == {a \in gwait : a.s = e.s}
     IN IF e.k = "lapse" /\ x = gl /\ Fence # "group"   \* @rule line:feed-waiting
        THEN /\ gwait' = gwait \ ws
             /\ broke' = broke \cup (IF Committed(e.s) THEN {} ELSE {"UnknownCommitted"})
        ELSE UNCHANGED <<gwait, broke>>
  /\ UNCHANGED <<sess, ren, rout, wst, net, gl, glog, gc, gpend, nchg, nrst, told, goals, unk, lost>> /\ UNCHANGED SessG

\* A restart: the copy replays from its journal, which may know less of the commit.
SRestart(x, k) ==
  /\ nrst < Restarts
  /\ k \in 0..(sapp[x] - 1)
  /\ sapp' = [sapp EXCEPT ![x] = k]   \* @rule line:replay
  /\ nrst' = nrst + 1
  /\ goals' = goals \cup (IF \E i \in (k + 1)..sapp[x] : slog[i].k = "lapse" THEN {"replay"} ELSE {})
  /\ UNCHANGED <<sess, ren, rout, wst, net, nchg, told, broke, unk, lost>> /\ UNCHANGED SessG /\ UNCHANGED GG

---------------------------------------------------------------------------
\* The data group G (the kernel's DESIGN, "A lapse committed in #sessions").

\* With Fence "group": a repeat first, as any repeat; then a session whose lapse is in
\* G's own log is refused `lapsed`, once that entry commits; a session lapsed for
\* this server's copy and not yet in G's log gets the entry first; else taken.
JudgeG(m, rest) ==
  LET e == [w |-> m.w, s |-> m.s]
      i == Idx(glog, e)
      f == FenceAt(m.s)
  IN IF i > 0   \* @rule line:g-repeat-first
     THEN /\ net' = rest \cup (IF i <= gc THEN AnsG({Wait(m.w, m.s, 0, "done", i)}) ELSE {})
          /\ gwait' = gwait \cup (IF i <= gc THEN {} ELSE {Wait(m.w, m.s, 0, "done", i)})
          /\ UNCHANGED <<glog, broke, goals>>
     ELSE IF f > 0   \* @rule line:g-gone
     THEN /\ net' = rest \cup (IF f <= gc THEN AnsG({Wait(m.w, m.s, 0, "lapsed", f)}) ELSE {})
          /\ gwait' = gwait \cup (IF f <= gc THEN {} ELSE {Wait(m.w, m.s, 0, "lapsed", f)})
          /\ UNCHANGED <<glog, broke, goals>>
     ELSE IF m.s \in Lapsed(gl)   \* @rule line:g-write-gone
     THEN /\ net' = rest
          /\ glog' = Append(glog, Gone(m.s))
          /\ gwait' = gwait \cup {Wait(m.w, m.s, 0, "lapsed", Len(glog) + 1)}
          /\ broke' = broke \cup (IF Committed(m.s) THEN {} ELSE {"UnknownCommitted"})
          /\ goals' = goals \cup {"fedunknown"}
     ELSE /\ net' = rest
          /\ glog' = Append(glog, e)
          /\ gwait' = gwait \cup {Wait(m.w, m.s, 0, "done", Len(glog) + 1)}
          /\ broke' = broke \cup (IF Committed(m.s) THEN {"NoTakeAfterLapse"} ELSE {})
                            \cup (IF m.w \in told THEN {"NoTakeAfterTold"} ELSE {})
          /\ UNCHANGED goals

\* G's leader judges a copy of a write: refused unknown when its session is lapsed
\* for this server's copy; a repeat waits for its entry's commit; else taken.
\* `rest` is what stays in flight or held once the copy is judged.
Judge(m, rest) ==
  /\ LET e == [w |-> m.w, s |-> m.s]
         i == Idx(glog, e)
     IN IF Fence = "group" THEN JudgeG(m, rest)
        ELSE IF m.s \in Lapsed(gl)   \* @rule client-sessions.5
        THEN /\ net' = rest
             /\ broke' = broke \cup (IF Committed(m.s) THEN {} ELSE {"UnknownCommitted"})
             /\ goals' = goals \cup {"fedunknown"}
             /\ UNCHANGED <<glog, gwait>>
        ELSE IF i > 0   \* @rule stream-numbers.8
        THEN /\ net' = rest \cup (IF i <= gc THEN AnsG({Wait(m.w, m.s, 0, "done", i)}) ELSE {})
             /\ gwait' = gwait \cup (IF i <= gc THEN {} ELSE {Wait(m.w, m.s, 0, "done", i)})
             /\ UNCHANGED <<glog, broke, goals>>
        ELSE /\ net' = rest
             /\ glog' = Append(glog, e)
             /\ gwait' = gwait \cup {Wait(m.w, m.s, 0, "done", Len(glog) + 1)}
             /\ broke' = broke \cup (IF Committed(m.s) THEN {"NoTakeAfterLapse"} ELSE {})
                               \cup (IF m.w \in told THEN {"NoTakeAfterTold"} ELSE {})
             /\ UNCHANGED goals
  /\ UNCHANGED <<sess, ren, rout, wst, gl, gc, sapp, nchg, nrst, told, unk, lost>> /\ UNCHANGED SessG

\* G's leader reads a copy of a write. As designed, and with "group", it judges it
\* at once. With "read" it holds it with #sessions' commit point as it reads it now.
GRead(m) ==
  /\ m \in net
  /\ m.t = "w"
  /\ IF Fence # "read"   \* @rule line:fence
     THEN Judge(m, net \ {m}) /\ UNCHANGED gpend
     ELSE /\ gpend' = gpend \cup {[m |-> m, ri |-> sc]}
          /\ net' = net \ {m}
          /\ UNCHANGED <<sess, ren, rout, wst, gl, glog, gc, gwait, sapp, nchg, nrst>>
          /\ UNCHANGED SessG /\ UNCHANGED Model

\* With "read": a held copy is judged once this server's copy has applied the
\* commit point read for it.
GTake(p) ==
  /\ p \in gpend
  /\ sapp[gl] >= p.ri   \* @rule line:fence-wait
  /\ gpend' = gpend \ {p}
  /\ Judge(p.m, net)

\* A commit of G: a write whose entry commits is answered done by its leader.
GCommit ==
  /\ gc < Len(glog)
  /\ gc' = gc + 1
  /\ net' = net \cup AnsG(Due(gwait, gc + 1))   \* @rule line:g-commit-answer
  /\ gwait' = gwait \ Due(gwait, gc + 1)
  /\ broke' = broke \cup
       IF glog[gc + 1].w = NoW THEN {}
       ELSE (IF Committed(glog[gc + 1].s) THEN {"NoCommitAfterLapse"} ELSE {})
            \cup (IF \E i \in 1..gc : glog[i].w = glog[gc + 1].w THEN {"OnceEach"} ELSE {})
            \cup (IF glog[gc + 1].w \in told /\ Fence = "group" THEN {"ToldNeverLands"} ELSE {})
  /\ UNCHANGED <<sess, ren, rout, wst, gl, glog, gpend, sapp, nchg, nrst, told, goals, unk, lost>> /\ UNCHANGED SessG

\* A leader change of G, as of #sessions.
GChange(x, k) ==
  /\ nchg < Changes
  /\ k \in gc..Len(glog)
  /\ gl' = x
  /\ glog' = SubSeq(glog, 1, k)   \* @rule line:g-keep
  /\ gwait' = {}   \* @rule line:g-loss-unknown
  /\ gpend' = {}
  /\ nchg' = nchg + 1
  /\ UNCHANGED <<sess, ren, rout, wst, net, gc, sapp, nrst>> /\ UNCHANGED SessG /\ UNCHANGED Model

\* A copy or an answer lost.
Lose(m) ==
  /\ m \in net
  /\ net' = net \ {m}
  /\ UNCHANGED <<sess, ren, rout, wst, sapp, nchg, nrst>> /\ UNCHANGED SessG /\ UNCHANGED GG /\ UNCHANGED Model

Next ==
  \/ \E w \in Wr : Issue(w) \/ \E c \in Cp : SendW(w, c)
  \/ \E c \in Cp : SendR(c)
  \/ \E m \in net : RecvW(m) \/ RecvR(m) \/ SRead(m) \/ GRead(m) \/ Lose(m)
  \/ \E s \in Life : SLapse(s)
  \/ SCommit \/ GCommit
  \/ \E p \in gpend : GTake(p)
  \/ \E x \in Srv : SApply(x) \/ \E k \in 0..Len(slog) : SRestart(x, k) \/ SChange(x, k)
  \/ \E x \in Srv, k \in 0..Len(glog) : GChange(x, k)

Spec == Init /\ [][Next]_vars

\* The safety bounds' VIEW: every variable the steps or the properties read.
Safety == <<sess, ren, rout, wst, net, sl, slog, sc, swait, gl, glog, gc, gwait, gpend, sapp,
            nchg, nrst, told, broke>>

---------------------------------------------------------------------------
\* The properties (README.md, "The lapse part"), each checked at its step.

TypeOK ==
  /\ sess \in Life
  /\ ren \in 0..R
  /\ \A w \in Wr : wst[w].st \in {"idle", "open", "done", "told"} /\ wst[w].s \in Life
  /\ sl \in Srv /\ gl \in Srv
  /\ sc \in 0..Len(slog) /\ gc \in 0..Len(glog)
  /\ \A x \in Srv : sapp[x] \in 0..sc

ConflictCommitted == "ConflictCommitted" \notin broke
UnknownCommitted == "UnknownCommitted" \notin broke
NoTakeAfterLapse == "NoTakeAfterLapse" \notin broke
NoTakeAfterTold == "NoTakeAfterTold" \notin broke
NoCommitAfterLapse == "NoCommitAfterLapse" \notin broke
OnceEach == "OnceEach" \notin broke
ToldNeverLands == "ToldNeverLands" \notin broke
RenewCommitted == "RenewCommitted" \notin broke
SessOnce == "SessOnce" \notin broke

\* The reach checks: each must be violated.
ReachLapseLost == "lapselost" \notin goals
ReachNewLife == "newlife" \notin goals
ReachFedUnknown == "fedunknown" \notin goals
ReachReplay == "replay" \notin goals
ReachRenewUnknown == "renewunknown" \notin goals
ReachRefused == "refused" \notin goals
=============================================================================
