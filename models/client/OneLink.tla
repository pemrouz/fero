------------------------------ MODULE OneLink ------------------------------
(***************************************************************************)
(* The client model's third part (spec/slices.json): two resources on one  *)
(* link, SHAPES question 26. One client opens two resources, `a` and `b`,  *)
(* writes to each and subscribes to each, on one link at a time to one of  *)
(* two servers. See README.md for the world, the rules and the properties. *)
(*                                                                         *)
(* Fields of a message: t, its kind ("ask", "sub", "ans", "snap" or       *)
(* "end"); n, its ask or subscription number; k, an ask's kind ("hint" or  *)
(* "write"); chk, the resource its check names, None without               *)
(* one; id, field 3, the resource id it names, None for zero; code, an     *)
(* answer's ("done" or "wrong"); f12, the resource field 12 describes,     *)
(* None without it; by, the server that judged it. Field r is the model's  *)
(* own: the resource the message is truly about, which no server or client *)
(* reads.                                                                  *)
(***************************************************************************)
EXTENDS Integers, Sequences, FiniteSets, TLC

CONSTANTS Res,    \* the two resources, model values: a and b
          W,      \* the writes each resource makes
          Drops   \* how many times the client's link may be lost

\* The two resources are alike, so TLC checks one of each pair of states that
\* differ only by swapping them (every property here is alike in both).
Sym == Permutations(Res)
Srv == {"s1", "s2"}
None == "none"
NoSub == -1   \* no SUB number: a number, so it compares with one
Wr == 1..W

\* The server of the client's link number l: s1 first, then the other in turn.
At(l) == IF l % 2 = 0 THEN "s1" ELSE "s2"

Msg(t, n, r, k, chk, id, code, f12, by) ==
  [t |-> t, n |-> n, r |-> r, k |-> k, chk |-> chk, id |-> id, code |-> code, f12 |-> f12, by |-> by]

VARIABLES
  holds,    \* holds[s]: the resources server s holds, picked at the start
  lead,     \* lead[r]: the server that leads r's writes, picked at the start
  ln,       \* the client's link: its number, from 0
  c2s,      \* the link's messages from the client, in order
  s2c,      \* the link's messages to the client, in order
  fly,      \* writes forwarded to their leader, each with its relay entry
  open,     \* open[r]: "new", "out" (its hint is out), "open" (answered) or "failed"
  rid,      \* rid[r]: the id the client holds for r, None until a check's answer
  wst,      \* wst[r][i]: "idle", "out", "done" or "refused"
  sub,      \* sub[r]: "none", "wait" (its link's hint is out), "out", "live" or "stopped"
  sno,      \* sno[r]: the number of r's SUB on this link, NoSub if none
  nsub,     \* the next SUB number on this link
  nask,     \* the next ask number on this link
  checked,  \* the resources whose check rode an ASK on this link (link.checked)
  known,    \* the resources whose check was answered on this link (link.known)
  out,      \* the asks out on this link: [n, k ("open", "hint", "write"), r, i]
  seen,     \* the model's: the resources whose check the linked server read on this link
  told,     \* the model's: the resources whose passed check it answered on this link
  refused,  \* the model's: the resources the client took a refusal for
  broke,    \* the model's: the properties a step broke, by name
  goals     \* the model's: the reach goals a step met, by name

vars == <<holds, lead, ln, c2s, s2c, fly, open, rid, wst, sub, sno, nsub, nask,
          checked, known, out, seen, told, refused, broke, goals>>

Init ==
  /\ holds \in [Srv -> SUBSET Res]
  /\ lead \in {f \in [Res -> Srv] : \A r \in Res : (\E s \in Srv : r \in holds[s]) => r \in holds[f[r]]}
  /\ ln = 0
  /\ c2s = <<>>
  /\ s2c = <<>>
  /\ fly = {}
  /\ open = [r \in Res |-> "new"]
  /\ rid = [r \in Res |-> None]
  /\ wst = [r \in Res |-> [i \in Wr |-> "idle"]]
  /\ sub = [r \in Res |-> "none"]
  /\ sno = [r \in Res |-> NoSub]
  /\ nsub = 0
  /\ nask = 0
  /\ checked = {}
  /\ known = {}
  /\ out = {}
  /\ seen = {}
  /\ told = {}
  /\ refused = {}
  /\ broke = {}
  /\ goals = {}

---------------------------------------------------------------------------
\* The client (client.ts, link.ts and select.ts; client/DESIGN.md 2.2).

\* An open's hint, with the resource's check (2.2 step 3).
OpenHint(r) ==
  /\ open[r] = "new"
  /\ c2s' = Append(c2s, Msg("ask", nask, r, "hint", r, None, None, None, None))
  /\ out' = out \cup {[n |-> nask, k |-> "open", r |-> r, i |-> 0]}
  /\ checked' = checked \cup {r}   \* @rule line:checked-open
  /\ nask' = nask + 1   \* @rule line:ask-number-open
  /\ open' = [open EXCEPT ![r] = "out"]
  /\ UNCHANGED <<holds, lead, ln, s2c, fly, rid, wst, sub, sno, nsub, known, seen, told, refused, broke, goals>>

\* A write, once its resource is open: the check rides its copy unless one of
\* its resource rode an ASK on this link already; else field 3 names it.
Write(r, i) ==
  /\ open[r] = "open"
  /\ wst[r][i] = "idle"
  /\ c2s' = Append(c2s, Msg("ask", nask, r, "write",
              IF r \in checked THEN None ELSE r,   \* @rule line:check-once
              rid[r], None, None, None))   \* @rule line:write-id
  /\ out' = out \cup {[n |-> nask, k |-> "write", r |-> r, i |-> i]}
  /\ checked' = checked \cup {r}   \* @rule line:checked-write
  /\ nask' = nask + 1   \* @rule line:ask-number-write
  /\ wst' = [wst EXCEPT ![r][i] = "out"]
  /\ UNCHANGED <<holds, lead, ln, s2c, fly, open, rid, sub, sno, nsub, known, seen, told, refused, broke, goals>>

\* A subscription, once its resource is open: its SUB goes only where its
\* resource's check was answered on this link; else that link's own hint
\* goes first, once (select.ts #go, client.ts #linkHint).
Sub(r) ==
  /\ open[r] = "open"
  /\ sub[r] \in {"none", "wait"}
  /\ IF r \in known   \* @rule line:sub-after-answer
     THEN /\ c2s' = Append(c2s, Msg("sub", nsub, r, None, None, rid[r], None, None, None))   \* @rule line:sub-id
          /\ sno' = [sno EXCEPT ![r] = nsub]
          /\ nsub' = nsub + 1   \* @rule line:sub-number
          /\ sub' = [sub EXCEPT ![r] = "out"]
          /\ UNCHANGED <<out, nask, checked>>
     ELSE /\ sub[r] = "none"
          /\ c2s' = Append(c2s, Msg("ask", nask, r, "hint", r, None, None, None, None))
          /\ out' = out \cup {[n |-> nask, k |-> "hint", r |-> r, i |-> 0]}
          /\ checked' = checked \cup {r}   \* @rule line:checked-hint
          /\ nask' = nask + 1   \* @rule line:ask-number-hint
          /\ sub' = [sub EXCEPT ![r] = "wait"]
          /\ UNCHANGED <<sno, nsub>>
  /\ UNCHANGED <<holds, lead, ln, s2c, fly, open, rid, wst, known, seen, told, refused, broke, goals>>

\* An answer, taken by the ask out with its number (client.ts #answer, #hintAnswer).
\* The model notes when a write's answer brings field 12: relayed, or, on a
\* later link, first to tell the client its resource's check passed there.
Answer(m, a) ==
  /\ out' = out \ {a}
  /\ broke' = broke \cup (IF m.r # a.r THEN {"OwnAnswer"} ELSE {})
                    \cup (IF m.code = "wrong" /\ m.r \in holds[m.by] THEN {"OwnFault"} ELSE {})
  /\ goals' = IF m.code = "done" /\ m.f12 # None /\ a.k = "write"
              THEN goals \cup (IF m.by # At(ln) THEN {"relayed"} ELSE {})
                         \cup (IF ln >= 1 /\ a.r \notin known THEN {"writeknown"} ELSE {})
              ELSE goals
  /\ IF m.code = "done"
     THEN /\ IF m.f12 # None
             THEN /\ rid' = [rid EXCEPT ![a.r] = m.f12]   \* @rule line:take-id
                  /\ known' = known \cup {a.r}   \* @rule line:known
             ELSE UNCHANGED <<rid, known>>   \* @rule line:known-only-f12
          /\ open' = IF a.k = "open" THEN [open EXCEPT ![a.r] = "open"] ELSE open
          /\ wst' = IF a.k = "write" THEN [wst EXCEPT ![a.r][a.i] = "done"] ELSE wst
          /\ UNCHANGED <<sub, refused>>
     ELSE /\ refused' = refused \cup {m.r}
          /\ open' = IF a.k = "open" THEN [open EXCEPT ![a.r] = "failed"] ELSE open   \* @rule line:own-failure
          /\ wst' = IF a.k = "write" THEN [wst EXCEPT ![a.r][a.i] = "refused"] ELSE wst
          /\ sub' = IF a.k = "hint" THEN [sub EXCEPT ![a.r] = "stopped"] ELSE sub   \* @rule line:own-stop
          /\ UNCHANGED <<rid, known>>
  /\ UNCHANGED sno

\* A SNAP or an END, taken by the subscription with its number. The model
\* notes a SNAP that answers another resource's SUB, and an END from a
\* server that holds the resource.
Picture(m, r) ==
  /\ IF m.t = "snap"
     THEN /\ sub' = [sub EXCEPT ![r] = "live"]
          /\ broke' = IF m.r # r THEN broke \cup {"OwnPicture"} ELSE broke
          /\ UNCHANGED refused
     ELSE /\ sub' = [sub EXCEPT ![r] = "stopped"]
          /\ refused' = refused \cup {m.r}
          /\ broke' = IF m.r \in holds[m.by] THEN broke \cup {"OwnFault"} ELSE broke
  /\ UNCHANGED <<out, goals, rid, known, open, wst, sno>>

ClientRead ==
  /\ s2c # <<>>
  /\ s2c' = Tail(s2c)
  /\ LET m == Head(s2c) IN
       IF m.t = "ans"
       THEN IF \E a \in out : a.n = m.n
            THEN \E a \in out : a.n = m.n /\ Answer(m, a)
            ELSE /\ broke' = broke \cup {"Matched"}
                 /\ UNCHANGED <<out, rid, known, open, wst, sub, sno, refused, goals>>
       ELSE IF \E r \in Res : sno[r] = m.n /\ sub[r] = "out"
            THEN \E r \in Res : sno[r] = m.n /\ sub[r] = "out" /\ Picture(m, r)
            ELSE /\ broke' = broke \cup {"Matched"}
                 /\ UNCHANGED <<out, rid, known, open, wst, sub, sno, refused, goals>>
  /\ UNCHANGED <<holds, lead, ln, c2s, fly, nsub, nask, checked, seen, told>>

\* The link is lost: the next goes to the other server. Nothing is checked or
\* answered on it yet; every ask out and every subscription goes again; a
\* link's own hint is dropped (client.ts #lose, select.ts lost). The servers
\* end the old link's relay entries with no answer (relay.rs ended).
Lose ==
  /\ ln < Drops
  /\ ln' = ln + 1
  /\ c2s' = <<>>
  /\ s2c' = <<>>
  /\ fly' = {}   \* @rule line:relay-ended
  /\ checked' = {}   \* @rule line:fresh-checked
  /\ known' = {}   \* @rule line:fresh-known
  /\ nask' = 0
  /\ nsub' = 0
  /\ out' = {}
  /\ open' = [r \in Res |-> IF open[r] = "out" THEN "new" ELSE open[r]]   \* @rule line:again-open
  /\ wst' = [r \in Res |-> [i \in Wr |-> IF wst[r][i] = "out" THEN "idle" ELSE wst[r][i]]]   \* @rule line:again-write
  /\ sub' = [r \in Res |-> IF sub[r] \in {"wait", "out", "live"} THEN "none" ELSE sub[r]]   \* @rule line:again-sub
  /\ sno' = [r \in Res |-> NoSub]
  /\ seen' = {}
  /\ told' = {}
  /\ UNCHANGED <<holds, lead, rid, refused, broke, goals>>

---------------------------------------------------------------------------
\* The servers (server/DESIGN.md 2.x, an ask's steps 1 to 7; flow's SUB).

\* The model's record of what the linked server read: a message with no check,
\* or a SUB, of a resource whose check it has not read on this link breaks
\* CheckFirst; a SUB of one whose passed check it has not answered on this
\* link breaks SubAfterAnswer; a field 3 that names another resource than the
\* one the message is about breaks OwnId; `extra` names what else it broke.
Read(m, extra) ==
  /\ seen' = IF m.t = "ask" /\ m.chk = m.r THEN seen \cup {m.r} ELSE seen
  /\ broke' = broke \cup extra
       \cup (IF (m.t = "sub" \/ m.chk = None) /\ m.r \notin seen THEN {"CheckFirst"} ELSE {})
       \cup (IF m.id \notin {None, m.r} THEN {"OwnId"} ELSE {})
       \cup (IF m.t = "sub" /\ m.r \notin told THEN {"SubAfterAnswer"} ELSE {})
  /\ goals' = IF ln >= 1 /\ m.t = "ask" /\ m.k = "write" /\ m.chk # None THEN goals \cup {"writecheck"} ELSE goals

\* The linked server reads the next message on the link.
ServerRead ==
  /\ c2s # <<>>
  /\ c2s' = Tail(c2s)
  /\ LET m == Head(c2s)
         s == At(ln)
     IN
     IF m.t = "sub"
     THEN /\ s2c' = Append(s2c, Msg(IF m.id \in holds[s] THEN "snap" ELSE "end",   \* @rule line:sub-held
                                    m.n, m.r, None, None, None, None, None, s))
          /\ Read(m, {})
          /\ UNCHANGED <<fly, told>>
     ELSE
       LET pass == IF m.chk # None
                   THEN m.chk \in holds[s]   \* @rule line:check
                        /\ m.id \in {None, m.chk}   \* @rule line:check-id
                   ELSE m.id \in holds[s]   \* @rule line:by-id
           res == IF m.chk # None THEN m.chk ELSE m.id
           owed == m.chk # None
           f12 == IF owed THEN res ELSE None   \* @rule line:f12-on-pass
       IN
       IF ~pass
       THEN /\ s2c' = Append(s2c, Msg("ans", m.n, m.r, None, None, None, "wrong", None, s))
            /\ Read(m, {})
            /\ UNCHANGED <<fly, told>>
       ELSE IF m.k = "hint"
       THEN /\ s2c' = Append(s2c, Msg("ans", m.n, m.r, None, None, None, "done", f12, s))
            /\ Read(m, IF owed /\ m.r \notin holds[s] THEN {"TrueCheck"} ELSE {})
            /\ told' = IF owed THEN told \cup {m.r} ELSE told
            /\ UNCHANGED fly
       ELSE /\ fly' = fly \cup {[n |-> m.n, r |-> m.r, res |-> res, owed |-> owed, to |-> lead[res]]}   \* @rule line:relay-keeps
            /\ Read(m, {})
            /\ UNCHANGED <<s2c, told>>
  /\ UNCHANGED <<holds, lead, ln, open, rid, wst, sub, sno, nsub, nask, checked, known, out, refused>>

\* A write commits at its leader, the linked server or the other, at some
\* later step, so answers on the link come in any order. Its answer goes on
\* the link, by the reply's tag or, from the other server, by the relay
\* entry, with field 12 for the entry's resource if it is owed.
Commit ==
  /\ fly # {}
  /\ \E e \in fly :
       LET f12 == IF e.owed THEN e.res ELSE None   \* @rule line:commit-f12
       IN
       /\ fly' = fly \ {e}
       /\ s2c' = Append(s2c, Msg("ans", e.n, e.r, None, None, None, "done", f12, e.to))
       /\ IF e.owed
          THEN /\ told' = told \cup {e.r}
               /\ broke' = IF e.r \notin holds[At(ln)] THEN broke \cup {"TrueCheck"} ELSE broke
          ELSE UNCHANGED <<told, broke>>
  /\ UNCHANGED <<holds, lead, ln, c2s, open, rid, wst, sub, sno, nsub, nask, checked, known, out, seen, refused, goals>>

---------------------------------------------------------------------------

\* The design's own steps: everything but a lost link.
Calm ==
  \/ \E r \in Res : OpenHint(r) \/ Sub(r)
  \/ \E r \in Res, i \in Wr : Write(r, i)
  \/ ClientRead
  \/ ServerRead
  \/ Commit

Next == Calm \/ Lose

Spec == Init /\ [][Next]_vars

\* The safety bounds' VIEW: every variable but the reach goals, which no step
\* and no safety property reads, so two states that differ only in the goals
\* met on the way have the same futures and the same verdicts.
Safety == <<holds, lead, ln, c2s, s2c, fly, open, rid, wst, sub, sno, nsub, nask,
            checked, known, out, seen, told, refused, broke>>

---------------------------------------------------------------------------
\* The properties (README.md, fixed before the first run).

TypeOK ==
  /\ ln \in 0..Drops
  /\ open \in [Res -> {"new", "out", "open", "failed"}]
  /\ rid \in [Res -> Res \cup {None}]
  /\ wst \in [Res -> [Wr -> {"idle", "out", "done", "refused"}]]
  /\ sub \in [Res -> {"none", "wait", "out", "live", "stopped"}]
  /\ checked \subseteq Res
  /\ known \subseteq Res

\* The first message of each resource the linked server reads on a link is an
\* ASK that carries that resource's check.
CheckFirst == "CheckFirst" \notin broke

\* A resource's SUB is read on a link only after the server sent, on that
\* link, an answer that passed that resource's check.
SubAfterAnswer == "SubAfterAnswer" \notin broke

\* A passing check's answer comes only from a server that holds the resource.
TrueCheck == "TrueCheck" \notin broke

\* The id the client holds for a resource is that resource's, and every ASK
\* and SUB names its own resource in field 3.
OwnId == (\A r \in Res : rid[r] \in {None, r}) /\ "OwnId" \notin broke

\* An answer is taken by the ask it answers.
OwnAnswer == "OwnAnswer" \notin broke

\* A subscription is live only by the SNAP that answers its own SUB.
OwnPicture == "OwnPicture" \notin broke

\* A refusal comes only from a server that does not hold the resource, and
\* ends only what waited on that resource.
OwnFault ==
  /\ "OwnFault" \notin broke
  /\ \A r \in Res :
       (open[r] = "failed" \/ sub[r] = "stopped" \/ \E i \in Wr : wst[r][i] = "refused") => r \in refused

\* No answer or picture names nothing out on its link.
Matched == "Matched" \notin broke

\* Settled: each open answered or failed; each write of an answered open
\* answered; each subscription of an answered open live on this link or
\* stopped; nothing of a failed open ever sent; nothing in flight.
Settled ==
  /\ c2s = <<>> /\ s2c = <<>> /\ fly = {}
  /\ \A r \in Res :
       /\ open[r] \in {"open", "failed"}
       /\ open[r] = "failed" => (\A i \in Wr : wst[r][i] = "idle") /\ sub[r] = "none"
       /\ open[r] = "open" =>
            /\ \A i \in Wr : wst[r][i] \in {"done", "refused"}
            /\ sub[r] \in {"live", "stopped"}
            /\ sub[r] = "live" => sno[r] # NoSub

\* The stall check: where no step of the design can run, all is settled.
NoStuck == (~ENABLED Calm) => Settled

---------------------------------------------------------------------------
\* Reach checks: each says the goal is never reached; TLC must find it violated.

\* After a lost link, both subscriptions are live on the next link.
ReachBoth == ~(ln >= 1 /\ \A r \in Res : sub[r] = "live")

\* The client takes field 12 from a relayed answer to a write.
ReachRelayed == "relayed" \notin goals

\* On a later link, a write's answer is the first to tell the client its
\* resource's check passed there.
ReachWriteKnown == "writeknown" \notin goals

\* On a later link, a resource's check rides a write.
ReachWriteCheck == "writecheck" \notin goals

\* One resource's open fails while the other's subscription is live.
ReachOneFails == ~(\E r, q \in Res : open[r] = "failed" /\ sub[q] = "live")
=============================================================================
