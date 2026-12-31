---------------------------- MODULE CallStream ----------------------------
(* The stream behind a call: where a call's number sits in its writer's
   stream, and when it counts.  See README.md beside this file.

   One process W makes asks to slot X by a script.  An ask is a plain write
   or a call.  A call's handler runs at the leader of g0 and comes back as
   hand-ins, one per step.  The leader takes an ask by P5's take rule
   (before <= high mark < number).  The candidates are constants: the kernel
   side (Kernel), the client side (Client) and what follows an unknown
   (AfterUnknown).

   The world (not counted as rules) is P5's abstract group: a log and a
   commit index; a leader change keeps the committed part and any prefix of
   the tail; a dropped tail may come back until the next commit.  Only g0
   changes leader.  g1 exists for a handler's write to another group.

   Lines marked  \* @rule <ledger id or new:name>  hold a rule.  Lines
   marked  \* @keeps <ledger id>  hold a rule of today that stays as it is.
   Each planted mistake is a one-line change of one such line (mutants.txt).

   Streams are numbered: 0 is the slot leader's stream, 1 is W's session
   stream, and 1 + i is the stream of run i (its run stream). *)
EXTENDS Naturals, Sequences, FiniteSets

CONSTANTS Kernel,       \* "Ka", "Kag", "Kags", "Kah", "Kbg" or "Kbh"
          Client,       \* "C0" or "C1"
          AfterUnknown, \* "rechain" or "resend"
          Script,       \* "CP", "PCP", "CPPq", "CC", "Nest", "NestPipe", "NestCross", "Chain", "CO", "CPC",
                        \* "WNest", "WNestCross", "CCP", "CCC"
          C,            \* distinct copies of one ask the client may send
          MaxCrash,     \* leader changes of g0
          MaxDup,       \* write copies a relay forwards twice
          MaxLoss,      \* link losses
          Retry,        \* after unknown, a call may be made again with a new number
          Door,         \* a write's first send may be refused outside the log
          Timeout,      \* an ask that waits in the client may time out
          Frame         \* "run": the table and the reading of skipped on (the record);
                        \* "built": both off, as slice 1 builds kag-c0 (the owed run)

ASSUME Frame \in {"run", "built"}

VARIABLES log,        \* log[g]: the leader's log of group g, tail included
          ci,         \* ci[g]: how much of log[g] is committed
          alt,        \* alt[g]: a dropped tail that may still come back
          term,       \* leader changes of g0 so far; a run belongs to one term
          msgs,       \* copies in flight, to g0 or g1
          status,     \* status[a]: what W was told of ask a
          num,        \* num[a]: ask a's stream number (0: not sent yet)
          holes,      \* <<stream, number>>: numbers that will never count
          copies,     \* copies[a]: distinct copies of a sent (the copy number)
          taken,      \* taken[a]: some leader took a copy of call a (ghost)
          retried,    \* retried[a]: the retry was used
          resent,     \* resent[a]: 0 unused, 1 one more copy allowed, 2 sent
          gapped,     \* gapped[a]: refused gap or busy; what the refusal saw
          issuer,     \* issuer[b]: the run that made nested ask b (0: not yet)
          runs,       \* runs: [id, a, n, p, c, pc, t, cancelled]
          rid,        \* the last run id
          held,       \* copies held in Rust, each with the run it waits on
          memMark,    \* stream marks kept only in memory (only under a plant)
          answeredBy, \* answeredBy[a]: the run whose end gave call a its ok (ghost)
          deposed,    \* <<call, number>>: it waited on a leader that changed
          dropped,    \* asks whose copy a leader change lost: they may be sent again
          refusing,   \* refusals outside the log, waiting for their log end to commit
          dups, losses,
          roughAfterRetry,  \* ghost for the live run: a fault after a retry began
          doorBasis         \* ghost: doorBasis[a], the log a refusal of write a told door was judged on

grp == <<log, ci, alt>>
cli == <<status, num, holes, copies, taken, retried, resent, gapped>>
ldr == <<runs, rid, held, memMark, answeredBy, refusing>>
oth == <<term, msgs, issuer, deposed, dropped, dups, losses>>
vars == <<grp, cli, ldr, oth, roughAfterRetry, doorBasis>>

Max(Q) == CHOOSE x \in Q : \A y \in Q : y <= x
Min(Q) == CHOOSE x \in Q : \A y \in Q : x <= y

G  == {"g0", "g1"}
LS == 0     \* the slot leader's stream (hand-ins)
WS == 1     \* W's session stream

-----------------------------------------------------------------------------
(* The scripts.  A step of a handler: a hand-in to a partition ("w"), a
   nested ask through W's server's session ("ask"), or an ask to row r in
   g1 ("other").  The asks are listed in the order they are made: within
   one writer, a lower index was made first. *)

Wr(x)   == [k |-> "w", part |-> x, ask |-> 0]
Ask(b)  == [k |-> "ask", part |-> "-", ask |-> b]
Oth(y)  == [k |-> "other", part |-> y, ask |-> 0]
CallOn(x, in, st) == [kind |-> "call", part |-> x, inside |-> in, steps |-> st]
WriteTo(x)        == [kind |-> "write", part |-> x, inside |-> 0, steps |-> <<>>]

S == CASE Script = "CP"   -> << CallOn("p", 0, <<Wr("p"), Wr("p")>>), WriteTo("p") >>
       [] Script = "PCP"  -> << WriteTo("p"), CallOn("p", 0, <<Wr("p")>>), WriteTo("p") >>
       [] Script = "CPPq" -> << CallOn("p", 0, <<Wr("p")>>), WriteTo("p"), WriteTo("q") >>
       [] Script = "CC"   -> << CallOn("p", 0, <<Wr("p")>>), CallOn("p", 0, <<Wr("p")>>) >>
       [] Script = "Nest" -> << CallOn("p", 0, <<Ask(2), Wr("p")>>), CallOn("p", 1, <<Wr("p")>>) >>
       [] Script = "NestPipe" ->
             << CallOn("p", 0, <<Wr("p"), Ask(3), Wr("p")>>), CallOn("p", 0, <<Wr("p")>>),
                CallOn("p", 1, <<Wr("p")>>) >>
       [] Script = "NestCross" ->
             << CallOn("p", 0, <<Ask(3)>>), CallOn("q", 0, <<Ask(4)>>),
                CallOn("q", 1, <<Wr("q")>>), CallOn("p", 2, <<Wr("p")>>) >>
       [] Script = "Chain" ->
             << CallOn("p", 0, <<Ask(2), Wr("p")>>), CallOn("q", 1, <<Ask(3)>>),
                CallOn("p", 2, <<Wr("p")>>) >>
       [] Script = "CO"   -> << CallOn("p", 0, <<Wr("p"), Oth("r")>>), WriteTo("p") >>
       [] Script = "CPC"  -> << CallOn("p", 0, <<Wr("p"), Wr("p")>>), WriteTo("p"),
                               CallOn("p", 0, <<Wr("p")>>) >>
       [] Script = "CCP"  -> << CallOn("p", 0, <<Wr("p")>>), CallOn("p", 0, <<Wr("p")>>), WriteTo("p") >>
       [] Script = "CCC"  -> << CallOn("p", 0, <<Wr("p"), Wr("p")>>), CallOn("p", 0, <<Wr("p")>>),
                               CallOn("p", 0, <<Wr("p")>>) >>
       [] Script = "WNest" -> << WriteTo("p"), CallOn("p", 0, <<Ask(3), Wr("p")>>), CallOn("p", 2, <<Wr("p")>>) >>
       [] Script = "WNestCross" -> << WriteTo("p"), CallOn("p", 0, <<Ask(4)>>), CallOn("q", 0, <<Ask(5)>>),
                                     CallOn("q", 2, <<Wr("q")>>), CallOn("p", 3, <<Wr("p")>>) >>

Asks  == 1..Len(S)
Roots == {a \in Asks : S[a].inside = 0}
IsCall(a) == S[a].kind = "call"
NSteps(a) == Len(S[a].steps)
NW(a) == Cardinality({i \in 1..NSteps(a) : S[a].steps[i].k = "w"})
NO(a) == Cardinality({i \in 1..NSteps(a) : S[a].steps[i].k = "other"})

IsKa == Kernel \in {"Ka", "Kag", "Kags", "Kah"}
\* Each call acts alone (method-steps.1): its writes land together, with its end.
Acts == Kernel = "Kags"
IsKb == Kernel \in {"Kbg", "Kbh"}

-----------------------------------------------------------------------------
(* The switches the planted mistakes turn.  Each is one line. *)

Form == "run"                                       \* @rule new:run.stream
RunStreams == Form = "run" /\ ~(Kernel = "Ka" /\ Client = "C0")   \* @rule new:run.stream
TakeLogged == TRUE                                  \* @rule new:call.take new:call.end
HandToLeader == TRUE                                \* @rule new:hand.stream
LeaderN == Len(log["g0"]) + 1                       \* @rule new:hand.stream
HandLive(r) == r.t = term /\ ~r.cancelled           \* @rule new:hand.late
RetryNew == TRUE                                    \* @rule new:retry.number
ClientWait == Client = "C1"                         \* @rule new:client.wait
TableOn == Frame = "run"                            \* @rule new:call.table
AnswerWaits == TRUE                                 \* @rule writer-judging.10
RepeatLog == SubSeq(log["g0"], 1, ci["g0"])         \* @rule stream-numbers.8
HoldDrop == TRUE                                    \* @rule new:hold.drop
CancelOn == TRUE                                    \* @rule new:call.cancel
RelayUnknown == TRUE                                \* @rule route-forward.1
SkipRead == IF Frame = "run" THEN "unknown" ELSE "ok"   \* @rule new:call.skip
BusyOn == Kernel \in {"Kag", "Kags"}                 \* @rule new:call.busy
Turns == Acts                                       \* @rule method-steps.7
HoldOn == Kernel \in {"Kah", "Kbh"}                 \* @rule new:call.hold

-----------------------------------------------------------------------------
(* Writers and streams.  A root ask's writer is W's session.  A nested
   ask's writer is the run that made it.  Order (A-10) is judged by writer
   for every candidate.  The stream an ask goes in is its writer's, where
   the candidate has run streams; else W's session stream.  Under the first
   form (a plant), a run's asks go in the session's stream and pass a wait
   only if made inside the call they would wait on. *)

Made(a)     == S[a].inside = 0 \/ issuer[a] # 0
Writer(a)   == IF S[a].inside = 0 THEN WS ELSE 1 + issuer[a]
StreamOf(a) == IF RunStreams THEN Writer(a) ELSE WS
RunStream(r) == IF RunStreams THEN 1 + r.id ELSE WS     \* @rule new:hand.stream
Exempt(a, b) == Form = "first" /\ S[a].inside = b

-----------------------------------------------------------------------------
(* The logs *)

CL(g)     == SubSeq(log[g], 1, ci[g])
TailOf(g) == SubSeq(log[g], ci[g] + 1, Len(log[g]))
Marked(e) == e.t \in {"w", "take", "end"}

Rec(g, t, sid, n, x, a, run) ==
    [t |-> t, sid |-> sid, n |-> n, part |-> x, a |-> a, run |-> run,
     seq |-> Len(log[g]) + 1]                                       \* @keeps slot-sequence.1

Hi(L, s) == Max({0} \cup {L[i].n : i \in {j \in DOMAIN L : L[j].sid = s /\ Marked(L[j])}})
\* The high mark a leader reads: at the log end.
HiAt(g, s) == Max({Hi(log[g], s)} \cup                              \* @keeps stream-numbers.4
                  {x[2] : x \in {y \in memMark : y[1] = s /\ g = "g0"}})

CanTake(m, hi) == /\ m.p <= hi                                      \* @keeps stream-numbers.4
                  /\ hi < m.n                                       \* @keeps stream-numbers.4
IsDup(m, hi)   == m.n <= hi                                        \* @keeps stream-numbers.7

-----------------------------------------------------------------------------
(* Runs *)

Ended(r) == r.pc > NSteps(r.a) + 1      \* steps 1..N, then the end step
Live     == {r \in runs : r.t = term /\ ~r.cancelled /\ ~Ended(r)}       \* @keeps writer-judging.5
LiveIds  == {r.id : r \in Live}
RunById(id) == CHOOSE r \in runs : r.id = id
NewRun(m) == [id |-> rid + 1, a |-> m.a, n |-> m.n, p |-> m.p, c |-> m.c,
              pc |-> 1, t |-> term, cancelled |-> FALSE]

\* Every record the run made is committed, and its take or end record is there.
RunCommitted(r) ==
    /\ \A g \in G : \A i \in DOMAIN log[g] : log[g][i].run = r.id => i <= ci[g]             \* @rule writer-judging.10
    /\ TakeLogged => \E i \in 1..ci["g0"] : log["g0"][i].run = r.id /\ log["g0"][i].t \in {"take", "end"}   \* @rule writer-judging.10
    /\ NO(r.a) > 0 => \E i \in 1..ci["g1"] : log["g1"][i].run = r.id                       \* @rule writer-judging.10
    /\ ~\E m \in msgs : m.g = "g1" /\ m.run = r.id

-----------------------------------------------------------------------------
(* The client *)

\* The number before n: the highest number made below it that is not a hole.
Before(a, n) == Max({0} \cup {k \in 1..(n - 1) : <<StreamOf(a), k>> \notin holes})   \* @keeps stream-numbers.2
NextNum(s) == 1 + Max({0} \cup {num[b] : b \in {b \in Asks : num[b] # 0 /\ StreamOf(b) = s}}   \* @keeps stream-numbers.1
                         \cup {h[2] : h \in {h \in holes : h[1] = s}})

\* Ask b was made before ask a.  Within one writer a lower index was made
\* first.  A retry is a new ask, made when its call is told unknown, so after
\* every other ask: the worlds with Retry run the script CP, whose asks are
\* all made at the start and which has one call, so at most one retry.
MadeBefore(b, a) == b # a /\ (b < a \/ retried[a])                  \* @rule new:retry.number

\* C1: no later ask to a partition while the writer's earlier call to it is
\* unanswered.  A retried call was answered unknown, which ends the wait; its
\* retry is made later, so only asks made after the retry wait on it.
Blocked(a) == ClientWait /\ \E b \in Asks :
    /\ MadeBefore(b, a) /\ Made(b) /\ IsCall(b) /\ S[b].part = S[a].part      \* @rule new:client.wait
    /\ StreamOf(b) = StreamOf(a)                                     \* @rule new:run.stream
    /\ num[b] # 0 /\ status[b] = "none" /\ ~retried[b]              \* @rule new:client.wait
    /\ ~Exempt(a, b)

\* When a first send may go.  C0: root asks in the order made (numbers follow
\* the order made).  C1: in the order made within one writer and partition.
\* A retried call was sent, so it holds back no later ask; its retry, made
\* after every other ask, goes once the asks made before it have gone.
FirstOk(a) ==
    /\ Made(a)
    /\ IF Client = "C0"
       THEN \A b \in Roots : (MadeBefore(b, a) /\ S[a].inside = 0) => (num[b] # 0 \/ retried[b])     \* @keeps stream-numbers.1
       ELSE /\ \A b \in Asks : (MadeBefore(b, a) /\ Made(b) /\ Writer(b) = Writer(a) /\ S[b].part = S[a].part)
                                 => (num[b] # 0 \/ status[b] = "timeout" \/ retried[b])  \* @rule stream-numbers.1
            /\ ~Blocked(a)

Copy(a, n, c, f) == [g |-> "g0", a |-> a, sid |-> StreamOf(a), n |-> n,
                     p |-> Before(a, n), c |-> c, f |-> f, run |-> 0]     \* @keeps stream-numbers.2

\* What the leader shows the client after a gap or busy: a copy is sent again
\* only once this changed.
View(a) == <<HiAt("g0", StreamOf(a)), LiveIds, term, Before(a, num[a])>>

Latest(m) == m.n = num[m.a] /\ m.c = copies[m.a] /\ status[m.a] = "none"  \* @keeps client-sessions.1
\* The latest copy of ask a is still on its way to g0.
InFlight(a) == \E m \in msgs : m.g = "g0" /\ m.a = a /\ m.n = num[a] /\ m.c = copies[a]

RechainHoles(a) == {<<StreamOf(a), num[a]>>}                         \* @rule new:number.rechain

\* After unknown, one rule: retry, resend or rechain.
\* With Retry: a new ask, the retry, is made now, with a new number that it
\* takes at its first send (SendFirst).  The call itself keeps its unknown
\* and is not sent again, so its number is a hole.  The ask's status is from
\* now on the retry's.
AfterU(a, st) ==
    /\ gapped' = [gapped EXCEPT ![a] = <<>>]
    /\ IF Retry /\ ~retried[a]
       THEN /\ retried' = [retried EXCEPT ![a] = TRUE]
            /\ num' = [num EXCEPT ![a] = IF RetryNew THEN 0 ELSE @]                         \* @rule new:retry.number
            /\ holes' = IF RetryNew THEN holes \cup {<<StreamOf(a), num[a]>>} ELSE holes   \* @rule new:retry.number
            /\ status' = [status EXCEPT ![a] = "none"]
            /\ copies' = [copies EXCEPT ![a] = 0]
            /\ taken' = [taken EXCEPT ![a] = FALSE]
            /\ UNCHANGED resent
       ELSE IF AfterUnknown = "resend" /\ resent[a] = 0
       THEN /\ resent' = [resent EXCEPT ![a] = 1]
            /\ status' = [status EXCEPT ![a] = "none"]
            /\ UNCHANGED <<retried, num, holes, copies, taken>>
       ELSE /\ status' = [status EXCEPT ![a] = st]
            /\ holes' = holes \cup RechainHoles(a)
            /\ UNCHANGED <<retried, num, copies, taken, resent>>

SetStatus(a, x) ==
    /\ status' = [status EXCEPT ![a] = x]
    /\ UNCHANGED <<num, holes, copies, taken, retried, resent, gapped>>

\* A repeat answered "skipped": on a call the caller reads it as unknown.
SkipTell(a) ==
    IF IsCall(a) /\ SkipRead = "unknown"
    THEN AfterU(a, "skipped")
    ELSE IF IsCall(a) THEN SetStatus(a, "ok")
    ELSE SetStatus(a, "skipped")

-----------------------------------------------------------------------------
(* The leader of g0 judges a copy.  hs is the held set the step leaves,
   before anything this copy adds. *)

\* Run r makes copy m wait (busy, or held): same writer and partition, and m
\* is not a copy of r's own call.  The kernel tells a copy of the running
\* call by its number, so a retry, which has a new number, waits like any
\* later ask.
Blocks(r, m) == /\ StreamOf(r.a) = m.sid /\ S[r.a].part = S[m.a].part   \* @rule new:call.busy new:call.hold
                /\ r.n # m.n /\ ~Exempt(m.a, r.a)
\* Copy m is refused busy.  A call that acts alone is not, behind another that
\* does: the two run one after the other, in the order they were taken.
Busy(m, hi) == BusyOn /\ m.n > hi /\ ~(Acts /\ IsCall(m.a)) /\ \E r \in Live : Blocks(r, m)   \* @rule new:call.busy
HeldNow(m, hi) ==
    \/ Kernel = "Kah" /\ m.n > hi /\ \E r \in Live : Blocks(r, m)                     \* @rule new:call.hold
    \/ Kernel = "Kbh" /\ m.p > hi /\ \E r \in Live : StreamOf(r.a) = m.sid /\ r.n = m.p   \* @rule new:call.hold
HoldRun(m, hi) ==
    Min({r.id : r \in {r \in Live : IF Kernel = "Kah" THEN Blocks(r, m)
                                    ELSE StreamOf(r.a) = m.sid /\ r.n = m.p}})

\* K-b forms: an ask taken with a number before below a running call's
\* number ends that run.
CancelBy(m) ==
    IF IsKb /\ CancelOn
    THEN {IF /\ r.t = term /\ ~r.cancelled /\ ~Ended(r)                   \* @rule new:call.cancel
             /\ StreamOf(r.a) = m.sid /\ m.p < r.n /\ r.n < m.n           \* @rule new:call.cancel
          THEN [r EXCEPT !.cancelled = TRUE] ELSE r : r \in runs}         \* @rule new:call.cancel
    ELSE runs

Refuse(m, hi, hs) ==        \* gap or busy: answered at once; the writer sends again
    /\ Latest(m)
    /\ gapped' = [gapped EXCEPT ![m.a] = <<hi, LiveIds, term, m.p>>]
    /\ held' = hs
    /\ UNCHANGED <<log, status, num, holes, copies, taken, retried, resent, runs, rid, memMark, answeredBy>>

Repeat(m, hs) ==            \* a copy at or below the mark
    LET a  == m.a
        dn == {r \in runs : r.a = a /\ r.n = m.n /\ r.t = term /\ ~r.cancelled /\ Ended(r)}   \* @keeps stream-numbers.8
        rec == {i \in DOMAIN RepeatLog : RepeatLog[i].sid = m.sid /\ RepeatLog[i].n = m.n
                                         /\ Marked(RepeatLog[i])}
        inlog == {i \in DOMAIN log["g0"] : log["g0"][i].sid = m.sid /\ log["g0"][i].n = m.n
                                           /\ Marked(log["g0"][i])}
    IN /\ held' = hs
       /\ UNCHANGED <<log, runs, rid, memMark>>
       /\ Latest(m)
       /\ IF IsCall(a) /\ dn # {}                                        \* @keeps stream-numbers.8
          THEN \* the answer of a call that ended in this term is kept
               LET r == CHOOSE r \in dn : TRUE IN
               /\ RunCommitted(r)                                   \* @keeps stream-numbers.8
               /\ SetStatus(a, "ok")
               /\ answeredBy' = [answeredBy EXCEPT ![a] = r.id]
          ELSE IF rec # {}
          THEN /\ IF RepeatLog[CHOOSE i \in rec : TRUE].t = "w"         \* @keeps stream-numbers.8
                  THEN SetStatus(a, "ok") ELSE SkipTell(a)
               /\ UNCHANGED answeredBy
          ELSE IF inlog # {}
          THEN FALSE        \* only in the tail: wait until it commits; @keeps stream-numbers.8
          ELSE SkipTell(a) /\ UNCHANGED answeredBy    \* no record: the answer is not kept; @keeps stream-numbers.8

Judge(m, hs) ==
    LET a  == m.a
        hi == HiAt("g0", m.sid)
    IN
    IF HoldOn /\ HeldNow(m, hi)
    THEN /\ held' = hs \cup {[m |-> m, run |-> HoldRun(m, hi)]}         \* @rule new:call.hold
         /\ UNCHANGED <<log, status, num, holes, copies, taken, retried, resent, gapped,
                        runs, rid, memMark, answeredBy>>
    ELSE IF Busy(m, hi)                                             \* @rule new:call.busy
    THEN Refuse(m, hi, hs)                                          \* @rule new:call.busy
    ELSE IF TableOn /\ IsCall(a) /\ \E r \in Live : r.a = a /\ r.n = m.n   \* @rule new:call.table
    THEN \* a copy of a running call waits for that run's answer
         /\ LET r == CHOOSE r \in Live : r.a = a /\ r.n = m.n      \* @rule new:call.table
            IN runs' = (runs \ {r}) \cup {[r EXCEPT !.c = Max({@, m.c})]}   \* @rule new:call.table
         /\ held' = hs
         /\ UNCHANGED <<log, status, num, holes, copies, taken, retried, resent, gapped,
                        rid, memMark, answeredBy>>
    ELSE IF CanTake(m, hi)
    THEN /\ held' = hs
         /\ UNCHANGED <<status, num, holes, copies, retried, resent, gapped, answeredBy>>
         /\ IF ~IsCall(a)
            THEN /\ log' = [log EXCEPT !["g0"] = Append(@,
                             Rec("g0", "w", m.sid, m.n, S[a].part, a, 0))]   \* @keeps stream-numbers.5
                 /\ runs' = CancelBy(m)
                 /\ UNCHANGED <<taken, rid, memMark>>
            ELSE IF IsKa
            THEN /\ IF TakeLogged
                    THEN /\ log' = [log EXCEPT !["g0"] = Append(@,
                                     Rec("g0", "take", m.sid, m.n, "-", a, rid + 1))]   \* @rule new:call.take
                         /\ UNCHANGED memMark
                    ELSE /\ memMark' = memMark \cup {<<m.sid, m.n>>}
                         /\ UNCHANGED log
                 /\ runs' = runs \cup {NewRun(m)}
                 /\ rid' = rid + 1
                 /\ taken' = [taken EXCEPT ![a] = @ \/ m.n = num[a]]
            ELSE \* K-b: the run starts; its number counts only at its end
                 /\ runs' = CancelBy(m) \cup {NewRun(m)}
                 /\ rid' = rid + 1
                 /\ taken' = [taken EXCEPT ![a] = @ \/ m.n = num[a]]
                 /\ UNCHANGED <<log, memMark>>
    ELSE IF IsDup(m, hi)
    THEN Repeat(m, hs)
    ELSE Refuse(m, hi, hs)                                          \* gap: @keeps stream-numbers.6

-----------------------------------------------------------------------------
(* Steps of the client *)

\* A first send, a retry's too: it takes the next number of its writer's
\* stream.  (A retry holds a number here only under the plant s05, which
\* keeps the call's old number for it.)
SendFirst(a) ==
    /\ status[a] = "none" /\ copies[a] = 0 /\ (num[a] = 0 \/ retried[a]) /\ FirstOk(a)
    /\ LET n == IF num[a] # 0 THEN num[a] ELSE NextNum(StreamOf(a)) IN
       /\ num' = [num EXCEPT ![a] = n]
       /\ copies' = [copies EXCEPT ![a] = 1]
       /\ msgs' = msgs \cup {Copy(a, n, 1, TRUE)}
    /\ UNCHANGED <<grp, status, holes, taken, retried, resent, gapped, ldr,
                   term, issuer, deposed, dropped, dups, losses>>

\* A call sent again: a new copy of a call that was sent before.
CallAgain(a) == IsCall(a) /\ copies[a] > 0
\* The copies a call's new copy replaces.  A call is sent again only after a
\* server that did not take it answered no-leader or retry, so the earlier
\* copies of its number are gone and none is held.  Under the need probe s17
\* a relay answered retry, so its forward may still be taken: nothing is gone.
Dead(a) == IF CallAgain(a) /\ RelayUnknown
           THEN {m \in msgs : m.g = "g0" /\ m.a = a /\ m.n = num[a]} ELSE {}   \* @keeps route-smart.2

\* A new distinct copy.  A call is sent again only while no leader has taken it.
SendCopy(a) ==
    /\ status[a] = "none" /\ num[a] # 0 /\ copies[a] < C
    /\ CallAgain(a) => (~taken[a] \/ ~RelayUnknown)                  \* @rule route-forward.1
    /\ (CallAgain(a) /\ RelayUnknown) => ~\E h \in held : h.m.a = a /\ h.m.n = num[a]   \* @keeps route-smart.2
    /\ copies' = [copies EXCEPT ![a] = @ + 1]
    /\ msgs' = (msgs \ Dead(a)) \cup {Copy(a, num[a], copies[a] + 1, TRUE)}
    /\ gapped' = [gapped EXCEPT ![a] = <<>>]
    /\ dropped' = dropped \ {a}        \* the new copy takes the place of a lost one
    /\ UNCHANGED <<grp, status, num, holes, taken, retried, resent, ldr,
                   term, issuer, deposed, dups, losses>>

\* After gap or busy: the same copy again, its number before named afresh,
\* once something it would meet has changed.
GapResend(a) ==
    /\ status[a] = "none" /\ gapped[a] # <<>> /\ View(a) # gapped[a]
    /\ msgs' = msgs \cup {Copy(a, num[a], copies[a], FALSE)}
    /\ gapped' = [gapped EXCEPT ![a] = <<>>]
    /\ UNCHANGED <<grp, status, num, holes, copies, taken, retried, resent, ldr,
                   term, issuer, deposed, dropped, dups, losses>>

\* A copy a leader change lost (a write whose entry may be gone, a held ask
\* answered no-leader): the same copy again.
DroppedResend(a) ==
    /\ a \in dropped /\ status[a] = "none" /\ copies[a] > 0
    /\ ~InFlight(a)
    /\ msgs' = msgs \cup {Copy(a, num[a], copies[a], FALSE)}
    /\ dropped' = dropped \ {a}
    /\ UNCHANGED <<grp, cli, ldr, term, issuer, deposed, dups, losses>>

\* Resend after unknown: one more copy with the same number.
UnknownResend(a) ==
    /\ resent[a] = 1 /\ status[a] = "none"
    /\ resent' = [resent EXCEPT ![a] = 2]
    /\ copies' = [copies EXCEPT ![a] = @ + 1]
    /\ msgs' = msgs \cup {Copy(a, num[a], copies[a] + 1, TRUE)}
    /\ UNCHANGED <<grp, status, num, holes, taken, retried, gapped, ldr,
                   term, issuer, deposed, dropped, dups, losses>>

\* A call that waited on a leader that changed is told unknown.
ToldUnknown(a) ==
    /\ <<a, num[a]>> \in deposed /\ status[a] = "none"
    /\ deposed' = {d \in deposed : d[1] # a}
    /\ dropped' = dropped \ {a}
    /\ AfterU(a, "unknown")                                         \* @keeps writer-judging.3
    /\ UNCHANGED <<grp, ldr, term, msgs, issuer, dups, losses>>

\* W loses its link and tells itself unknown, while the call may still run.
LinkLoss(a) ==
    /\ IsCall(a) /\ status[a] = "none" /\ num[a] # 0 /\ copies[a] > 0
    /\ losses < MaxLoss
    /\ losses' = losses + 1
    /\ deposed' = {d \in deposed : d[1] # a}
    /\ dropped' = dropped \ {a}
    /\ AfterU(a, "unknown")
    /\ UNCHANGED <<grp, ldr, term, msgs, issuer, dups>>

\* An ask that waits in the client fails timeout; it was never sent.
TimeOut(a) ==
    /\ Timeout /\ Client = "C1"
    /\ status[a] = "none" /\ num[a] = 0 /\ Made(a) /\ ~FirstOk(a)
    /\ ~\E b \in Asks : status[b] = "timeout"
    /\ SetStatus(a, "timeout")
    /\ UNCHANGED <<grp, ldr, oth>>

\* A call's answer: once its run ended and each of its records committed.
AnswerCall(a) ==
    /\ IsCall(a) /\ status[a] = "none"
    /\ ~InFlight(a)
    /\ \E r \in runs :
         /\ r.a = a /\ r.n = num[a] /\ r.t = term /\ ~r.cancelled /\ Ended(r)   \* @rule writer-judging.10
         /\ AnswerWaits => RunCommitted(r)                          \* @rule writer-judging.10
         /\ answeredBy' = [answeredBy EXCEPT ![a] = r.id]
    /\ SetStatus(a, "ok")
    /\ UNCHANGED <<grp, runs, rid, held, memMark, refusing, oth>>

\* A write's answer: once its entry committed (P5's Learn), and only as the
\* answer to its latest copy (client-sessions.1).
AnswerWrite(a) ==
    /\ ~IsCall(a) /\ status[a] = "none" /\ num[a] # 0
    /\ ~InFlight(a) /\ gapped[a] = <<>>                             \* @keeps client-sessions.1
    /\ \E i \in 1..ci["g0"] : /\ log["g0"][i].t = "w" /\ log["g0"][i].a = a
                              /\ log["g0"][i].sid = StreamOf(a) /\ log["g0"][i].n = num[a]
    /\ SetStatus(a, "ok")
    /\ UNCHANGED <<grp, ldr, oth>>

-----------------------------------------------------------------------------
(* Steps of the leaders *)

Deliver(m) ==
    /\ m \in msgs /\ m.g = "g0"
    /\ msgs' = msgs \ {m}
    /\ Judge(m, held)
    /\ UNCHANGED <<ci, alt, term, issuer, deposed, dropped, dups, losses, refusing>>

\* A relay forwards a write's copy twice: the copy stays for one more arrival.
DeliverKeep(m) ==
    /\ m \in msgs /\ m.g = "g0" /\ ~IsCall(m.a)                      \* @keeps client-sessions.14
    /\ dups < MaxDup /\ ~Door                                       \* @keeps client-sessions.14
    /\ dups' = dups + 1
    /\ Judge(m, held)
    /\ UNCHANGED <<ci, alt, term, msgs, issuer, deposed, dropped, losses, refusing>>

\* A write's first send refused outside the log: it takes no number.  The
\* refusal leaves the leader only once the log end it was judged on has
\* committed.
DoorRefuse(m) ==
    /\ m \in msgs /\ m.g = "g0" /\ Door /\ ~IsCall(m.a)
    /\ m.c = 1 /\ m.f                                              \* @keeps client-sessions.7
    /\ Latest(m)
    /\ LET hi == HiAt("g0", m.sid) IN
       /\ ~(HoldOn /\ HeldNow(m, hi))
       /\ ~Busy(m, hi)
       /\ CanTake(m, hi)
    /\ msgs' = msgs \ {m}
    /\ refusing' = refusing \cup {[a |-> m.a, n |-> m.n, c |-> m.c, at |-> Len(log["g0"]),
                                   basis |-> log["g0"]]}
    /\ UNCHANGED <<grp, cli, runs, rid, held, memMark, answeredBy,
                   term, issuer, deposed, dropped, dups, losses>>

DoorAnswer(x) ==
    /\ x \in refusing
    /\ ci["g0"] >= x.at                                             \* @keeps writer-judging.2
    /\ refusing' = refusing \ {x}
    /\ IF x.n = num[x.a] /\ x.c = copies[x.a] /\ status[x.a] = "none"   \* @keeps client-sessions.1
       THEN /\ status' = [status EXCEPT ![x.a] = "door"]
            /\ holes' = holes \cup {<<StreamOf(x.a), x.n>>}
       ELSE UNCHANGED <<status, holes>>
    /\ UNCHANGED <<grp, num, copies, taken, retried, resent, gapped, runs, rid, held, memMark,
                   answeredBy, oth>>

\* A held copy is judged once the live run it waits on has ended.  A copy
\* that is not the ask's latest may also just go: its answer would change
\* nothing (recv.latest).
Release(h) ==
    /\ h \in held
    /\ \E r \in runs : r.id = h.run /\ r.t = term /\ (Ended(r) \/ r.cancelled)   \* @rule new:call.hold
    /\ \/ Judge(h.m, held \ {h})
       \/ /\ ~Latest(h.m)
          /\ held' = held \ {h}
          /\ UNCHANGED <<log, cli, runs, rid, memMark, answeredBy>>
    /\ UNCHANGED <<ci, alt, term, msgs, issuer, deposed, dropped, dups, losses, refusing>>

\* The leader of g1 takes an ask by the take rule.  g1 never changes leader,
\* so a copy it cannot take yet waits.
DeliverOther(m) ==
    /\ m \in msgs /\ m.g = "g1"
    /\ CanTake(m, HiAt("g1", m.sid))
    /\ log' = [log EXCEPT !["g1"] = Append(@, Rec("g1", "w", m.sid, m.n, "r", m.a, m.run))]
    /\ msgs' = msgs \ {m}
    /\ UNCHANGED <<ci, alt, cli, ldr, term, issuer, deposed, dropped, dups, losses>>

OtherN(s) == 1 + Cardinality({m \in msgs : m.g = "g1" /\ m.sid = s})
               + Cardinality({i \in DOMAIN log["g1"] : log["g1"][i].sid = s})

\* A hand-in: one handler write, judged and appended at once.
HandIn(r, x) ==
    IF ~HandLive(r)
    THEN UNCHANGED <<log, memMark>>        \* a stale run's hand-in is dropped: @rule new:hand.late
    ELSE IF HandToLeader
    THEN /\ log' = [log EXCEPT !["g0"] = Append(@,
                      Rec("g0", "w", LS, LeaderN, x, r.a, r.id))]      \* @rule new:hand.stream
         /\ UNCHANGED memMark
    ELSE \* (a plant) the hand-in carries the call's stream and number
         LET m == [p |-> r.p, n |-> r.n] IN
         /\ IF CanTake(m, HiAt("g0", StreamOf(r.a)))
            THEN log' = [log EXCEPT !["g0"] = Append(@,
                           Rec("g0", "w", StreamOf(r.a), r.n, x, r.a, r.id))]
            ELSE UNCHANGED log
         /\ UNCHANGED memMark

\* The end of a run.  K-b forms: the end record, if the take rule allows it.
EndStep(r) ==
    LET hi == HiAt("g0", StreamOf(r.a))
        ok == IsKb /\ r.t = term /\ ~r.cancelled /\ CanTake([p |-> r.p, n |-> r.n], hi)   \* @rule new:call.end
    IN IF ok /\ TakeLogged
       THEN /\ log' = [log EXCEPT !["g0"] = Append(@,
                         Rec("g0", "end", StreamOf(r.a), r.n, "-", r.a, r.id))]   \* @rule new:call.end
            /\ UNCHANGED memMark
       ELSE IF ok
       THEN /\ memMark' = memMark \cup {<<StreamOf(r.a), r.n>>}
            /\ UNCHANGED log
       ELSE UNCHANGED <<log, memMark>>

\* A call that acts alone: all its writes in one go, with its end, once no
\* earlier one to its partition is live.
Alone(r) ==
    /\ Acts /\ r \in runs /\ ~Ended(r)
    /\ Turns => ~\E q \in Live : q.id < r.id /\ S[q.a].part = S[r.a].part     \* @rule method-steps.7
    /\ LET st == S[r.a].steps
           w(i) == [Rec("g0", "w", LS, LeaderN + i - 1, st[i].part, r.a, r.id) EXCEPT !.seq = @ + i - 1]
       IN log' = IF HandLive(r) THEN [log EXCEPT !["g0"] = @ \o [i \in DOMAIN st |-> w(i)]] ELSE log
    /\ runs' = (runs \ {r}) \cup {[r EXCEPT !.pc = NSteps(r.a) + 2]}
    /\ UNCHANGED <<ci, alt, cli, rid, held, memMark, answeredBy, refusing, oth>>

Hand(r) ==
    /\ ~Acts /\ r \in runs /\ ~Ended(r)
    /\ LET st == S[r.a].steps
           r2 == [r EXCEPT !.pc = @ + 1]
       IN IF r.pc > Len(st)
          THEN /\ EndStep(r)
               /\ runs' = (runs \ {r}) \cup {r2}
               /\ UNCHANGED <<msgs, issuer>>
          ELSE LET s == st[r.pc] IN
          IF s.k = "w"
          THEN /\ HandIn(r, s.part)
               /\ runs' = (runs \ {r}) \cup {r2}
               /\ UNCHANGED <<msgs, issuer>>
          ELSE IF s.k = "other"
          THEN \* an ask to g1 through W's server's session, live or stale alike
               LET sid == RunStream(r)
                   n   == OtherN(sid)
               IN /\ msgs' = msgs \cup {[g |-> "g1", a |-> r.a, sid |-> sid, n |-> n,
                                         p |-> n - 1, c |-> 1, f |-> TRUE, run |-> r.id]}
                  /\ runs' = (runs \ {r}) \cup {r2}
                  /\ UNCHANGED <<log, memMark, issuer>>
          ELSE IF issuer[s.ask] = 0
          THEN \* make the nested ask; the step after waits for its answer
               /\ issuer' = [issuer EXCEPT ![s.ask] = r.id]
               /\ UNCHANGED <<log, memMark, msgs, runs>>
          ELSE /\ status[s.ask] # "none"
               /\ runs' = (runs \ {r}) \cup {r2}
               /\ UNCHANGED <<log, memMark, msgs, issuer>>
    /\ UNCHANGED <<ci, alt, cli, rid, held, answeredBy, refusing, term, deposed, dropped,
                   dups, losses>>

Commit(g) ==
    /\ ci[g] < Len(log[g])
    /\ ci' = [ci EXCEPT ![g] = @ + 1]
    /\ alt' = [alt EXCEPT ![g] = <<>>]
    /\ UNCHANGED <<log, cli, ldr, oth>>

-----------------------------------------------------------------------------
(* A leader change of g0: P5's Crash and Revive.  Every run of the old term
   goes stale, held asks drop (answered no-leader), kept answers go, and
   each call that waited may be told unknown. *)

Waiting == {a \in Asks : /\ IsCall(a) /\ status[a] = "none"                 \* @keeps writer-judging.3
                         /\ \E r \in runs : r.a = a /\ r.t = term /\ r.n = num[a] /\ r.c = copies[a]}
LostWrites == {a \in Asks : /\ ~IsCall(a) /\ status[a] = "none" /\ num[a] # 0 /\ gapped[a] = <<>>
                            /\ ~InFlight(a)
                            /\ ~\E h \in held : h.m.a = a
                            /\ ~\E x \in refusing : x.a = a
                            /\ ~\E i \in 1..ci["g0"] : log["g0"][i].sid = StreamOf(a)
                                                       /\ log["g0"][i].n = num[a]}

LeaderChange ==
    /\ term < MaxCrash
    /\ term' = term + 1
    /\ held' = IF HoldDrop THEN {} ELSE held                       \* @rule new:hold.drop
    /\ deposed' = deposed \cup {<<a, num[a]>> : a \in Waiting}       \* @keeps writer-judging.3
    /\ dropped' = dropped \cup LostWrites \cup (IF HoldDrop THEN {h.m.a : h \in held} ELSE {})
                          \cup {x.a : x \in refusing}
    /\ refusing' = {}
    /\ memMark' = {}
    /\ UNCHANGED <<ci, cli, runs, rid, answeredBy, msgs, issuer, dups, losses>>

\* The new leader keeps any prefix of the tail, the whole tail included.
Crash ==
    /\ \E k \in 0..Len(TailOf("g0")) :
         /\ log' = [log EXCEPT !["g0"] = CL("g0") \o SubSeq(TailOf("g0"), 1, k)]
         /\ alt' = IF k < Len(TailOf("g0")) THEN [alt EXCEPT !["g0"] = TailOf("g0")] ELSE alt
    /\ LeaderChange

\* A dropped tail comes back with a later leader.
Revive ==
    /\ alt["g0"] # <<>> /\ alt["g0"] # TailOf("g0")
    /\ log' = [log EXCEPT !["g0"] = CL("g0") \o alt["g0"]]
    /\ alt' = [alt EXCEPT !["g0"] = TailOf("g0")]
    /\ LeaderChange

-----------------------------------------------------------------------------

Init == /\ log = [g \in G |-> <<>>] /\ ci = [g \in G |-> 0] /\ alt = [g \in G |-> <<>>]
        /\ term = 0 /\ msgs = {}
        /\ status = [a \in Asks |-> "none"] /\ num = [a \in Asks |-> 0] /\ holes = {}
        /\ copies = [a \in Asks |-> 0] /\ taken = [a \in Asks |-> FALSE]
        /\ retried = [a \in Asks |-> FALSE] /\ resent = [a \in Asks |-> 0]
        /\ gapped = [a \in Asks |-> <<>>] /\ issuer = [a \in Asks |-> 0]
        /\ runs = {} /\ rid = 0 /\ held = {} /\ memMark = {}
        /\ answeredBy = [a \in Asks |-> 0]
        /\ deposed = {} /\ dropped = {} /\ refusing = {} /\ dups = 0 /\ losses = 0
        /\ roughAfterRetry = FALSE
        /\ doorBasis = [a \in Asks |-> <<>>]

\* Every rough step notes a retried call still open, for the live run.
RoughMark == roughAfterRetry' = (roughAfterRetry \/ (Retry /\ \E a \in Asks : retried[a] /\ status[a] = "none"))

\* The steps of the design itself: no fault, no extra copy.
CalmStep == \/ \E a \in Asks : \/ SendFirst(a)
                               \/ GapResend(a) \/ DroppedResend(a) \/ UnknownResend(a)
                               \/ ToldUnknown(a) \/ AnswerCall(a) \/ AnswerWrite(a)
            \/ \E m \in msgs : Deliver(m) \/ DeliverOther(m)
            \/ \E r \in runs : Hand(r) \/ Alone(r)
            \/ \E h \in held : Release(h)
            \/ \E x \in refusing : DoorAnswer(x)
            \/ \E g \in G : Commit(g)
\* when a write is told door, the ghost keeps the basis of the refusal answered
DoorGhost == doorBasis' = [a \in Asks |->
    IF status[a] # "door" /\ status'[a] = "door"
    THEN (CHOOSE x \in refusing \ refusing' : x.a = a).basis
    ELSE doorBasis[a]]
Calm == CalmStep /\ UNCHANGED roughAfterRetry /\ DoorGhost

\* Faults and the world's choices.
RoughStep == \/ \E a \in Asks : \/ SendCopy(a) /\ copies[a] > 0
                                \/ LinkLoss(a)
                                \/ TimeOut(a)
             \/ \E m \in msgs : DeliverKeep(m) \/ DoorRefuse(m)
             \/ Crash \/ Revive
Rough == RoughStep /\ RoughMark /\ UNCHANGED doorBasis

Next == Calm \/ Rough

Spec == Init /\ [][Next]_vars

-----------------------------------------------------------------------------
(* Properties *)

\* ONCE: no (stream, number) is committed twice, in any stream.
Once == \A g \in G : LET L == CL(g) IN
          \A i, j \in DOMAIN L :
            (i < j /\ Marked(L[i]) /\ Marked(L[j])) => ~(L[i].sid = L[j].sid /\ L[i].n = L[j].n)

\* IN ORDER: each of W's streams has rising committed numbers in log order,
\* and the numbers it skips are holes.
InOrder == \A g \in G : LET L == CL(g) IN
             \A s \in {L[i].sid : i \in DOMAIN L} \ {LS} :
               LET Q == SelectSeq(L, LAMBDA e : e.sid = s /\ Marked(e)) IN
               \A i \in DOMAIN Q :
                 LET lo == IF i = 1 THEN 0 ELSE Q[i - 1].n IN
                 /\ lo < Q[i].n
                 /\ \A k \in (lo + 1)..(Q[i].n - 1) : g = "g0" /\ <<s, k>> \in holes

\* SEQ: the slot's positions are 1, 2, 3, ...
SlotSeq == \A i \in DOMAIN CL("g0") : CL("g0")[i].seq = i

RunsWithRec(a) == {CL("g0")[i].run : i \in {i \in DOMAIN CL("g0") : CL("g0")[i].a = a /\ CL("g0")[i].run # 0}}

\* ONE RUN: without Retry, one run of a call at most has committed records in g0.
OneRun == ~Retry => \A a \in Asks : IsCall(a) => Cardinality(RunsWithRec(a)) <= 1

\* With Retry: one run at most per (call, number).
OneRunPerNumber == Retry => \A a \in Asks : IsCall(a) =>
    \A k \in {RunById(id).n : id \in RunsWithRec(a)} :
      Cardinality({id \in RunsWithRec(a) : RunById(id).n = k}) <= 1

\* OK IS TRUE: a call told ok got it from a run that made every step, each of
\* whose records is committed in its group; a write told ok is committed.
OkTrue == \A a \in Asks : status[a] = "ok" =>
    IF ~IsCall(a)
    THEN \E i \in DOMAIN CL("g0") : /\ CL("g0")[i].t = "w" /\ CL("g0")[i].a = a
                                    /\ CL("g0")[i].sid = StreamOf(a) /\ CL("g0")[i].n = num[a]
    ELSE /\ answeredBy[a] # 0
         /\ LET r == RunById(answeredBy[a]) IN
            /\ r.a = a /\ Ended(r)
            /\ Cardinality({i \in DOMAIN CL("g0") : CL("g0")[i].run = r.id /\ CL("g0")[i].t = "w"}) = NW(a)
            /\ Cardinality({i \in DOMAIN CL("g1") : CL("g1")[i].run = r.id}) = NO(a)
            /\ \A g \in G : \A i \in DOMAIN log[g] : log[g][i].run = r.id => i <= ci[g]

\* NO FALSE SKIP: an ask told skipped has its number committed, and no run of
\* it is live at the leader.
NoFalseSkip == \A a \in Asks : status[a] = "skipped" =>
    /\ \E i \in DOMAIN CL("g0") : /\ CL("g0")[i].sid = StreamOf(a) /\ CL("g0")[i].n = num[a]
                                  /\ Marked(CL("g0")[i])
    /\ ~\E r \in runs : r.a = a /\ r.t = term /\ ~r.cancelled /\ ~Ended(r)

\* A finished state: every ask made has its last answer, no run is live,
\* nothing is held, every entry is committed, no ask to g1 is in flight.
Finished == /\ \A a \in Asks : Made(a) => status[a] # "none"
            /\ \A r \in runs : Ended(r)
            /\ held = {} /\ refusing = {}
            /\ \A g \in G : ci[g] = Len(log[g])
            /\ ~\E m \in msgs : m.g = "g1"

\* NO STUCK: a state where no calm step can run is a finished state.
NoStuck == (~ENABLED Calm) => Finished

\* For the "always can finish" check (CallStreamLive.tla and agef.py).
Goal   == Finished /\ (Retry => \A a \in Asks : retried[a] => status[a] = "ok")
Judged == ~roughAfterRetry

\* ORDER (A-10, read by writer): for two asks of one writer to one partition,
\* made in that order, every committed change of the first comes before every
\* committed change of the second.  O1Def asks it only when the first has a
\* definite answer; O1All always.
\*
\* A retried call is two asks: piece 0, the call itself, made at its script
\* place, which keeps unknown; and piece 1, its retry, made after every other
\* ask (MadeBefore), whose answer is the ask's status.  Their changes are told
\* apart by run number: the runs of the retry's number are the retry's.  An
\* ask that was not retried is piece 0 alone.
Effects(a, x) == {i \in DOMAIN CL("g0") : /\ CL("g0")[i].t = "w" /\ CL("g0")[i].a = a
                                          /\ CL("g0")[i].part = x}
Definite(a) == status[a] \in {"ok", "door", "timeout"}
Piece(a, k) == IF k = 0 THEN Made(a) ELSE retried[a]
PieceEff(a, k, x) ==
    IF ~retried[a] THEN (IF k = 0 THEN Effects(a, x) ELSE {})
    ELSE {i \in Effects(a, x) : (RunById(CL("g0")[i].run).n = num[a]) = (k = 1)}
PieceDef(a, k) == Definite(a) /\ (retried[a] = (k = 1))
\* piece k1 of a1 was made before piece k2 of a2
PieceFirst(a1, k1, a2, k2) == IF k1 = 0 /\ k2 = 0 THEN a1 < a2 ELSE k1 = 0 /\ k2 = 1
O1(def) == \A a1, a2 \in Asks, k1, k2 \in {0, 1} :
    (/\ Piece(a1, k1) /\ Piece(a2, k2) /\ PieceFirst(a1, k1, a2, k2)
     /\ Made(a1) /\ Made(a2) /\ Writer(a1) = Writer(a2)
     /\ (def => PieceDef(a1, k1)))
    => \A x \in {"p", "q"} : \A i \in PieceEff(a1, k1, x), j \in PieceEff(a2, k2, x) : i < j
O1Def == O1(TRUE)
O1All == O1(FALSE)

\* ORDER ACROSS AN AWAITED CALL (recorded, not required).  Read by writer,
\* O1Def judges no pair on the scripts Nest, NestCross and Chain: each
\* nested ask is its own run's writer.  This shows the order a user reads
\* there: a change a run makes after its nested call b answered ok comes
\* after every change, in that partition, of the run that answered b, and
\* of the runs that answered the calls that run awaited in turn (Chain: call
\* 1 awaits 2, which awaits 3, which writes p).  It follows from OkTrue: a
\* call answers ok only once its run ended and every record of it
\* committed, and a run ends only after each call it awaits has its answer.
\*
\* A handler step after the step that awaits b runs only once b has its last
\* answer (Hand), and ok is a last answer.  Which step made a hand-in is read
\* from the log: a run's hand-ins are appended in step order, and once the
\* run is stale or cancelled every later one is dropped, so the k-th hand-in
\* of a run in the log comes from its k-th write step.
RECURSIVE Awaited(_)
Awaited(b) == {b} \cup UNION {Awaited(c) : c \in {c \in Asks : S[c].inside = b /\ status[c] = "ok"}}
AskStep(a, b) == CHOOSE j \in 1..NSteps(a) : S[a].steps[j].k = "ask" /\ S[a].steps[j].ask = b
WBefore(a, j) == Cardinality({k \in 1..(j - 1) : S[a].steps[k].k = "w"})
HandNo(i) == Cardinality({k \in 1..i : log["g0"][k].t = "w" /\ log["g0"][k].run = log["g0"][i].run})
\* Committed change i was made after its run awaited b, which answered ok;
\* committed change j, in the same partition, is of a run that answered b
\* or a call b's run awaited in turn.
AwaitPair(b, i, j) ==
    /\ S[b].inside # 0 /\ status[b] = "ok"
    /\ CL("g0")[i].t = "w" /\ CL("g0")[i].run # 0 /\ CL("g0")[i].a = S[b].inside
    /\ HandNo(i) > WBefore(S[b].inside, AskStep(S[b].inside, b))
    /\ CL("g0")[j].t = "w" /\ CL("g0")[j].run # 0
    /\ \E c \in Awaited(b) : answeredBy[c] = CL("g0")[j].run
    /\ CL("g0")[j].part = CL("g0")[i].part
O1Await == \A b \in Asks : \A i, j \in DOMAIN CL("g0") : AwaitPair(b, i, j) => j < i

\* Recorded: without Retry, a call's writes to g1 come from one run at most.
OtherOnce == ~Retry => \A a \in Asks :
    Cardinality({CL("g1")[i].run : i \in {i \in DOMAIN CL("g1") : CL("g1")[i].a = a}}) <= 1

-----------------------------------------------------------------------------
(* The properties the owed run adds (V5-44 item 3; README, The owed run) *)

\* DOOR TRUE: a write told door (refused outside the log) has no committed entry.
DoorTrue == \A a \in Asks : status[a] = "door" =>
    ~\E i \in DOMAIN CL("g0") : CL("g0")[i].t = "w" /\ CL("g0")[i].a = a

\* NO FALSE SKIP, OWN RECORD: an ask told skipped has a committed record of its
\* own, not only its number.
NoFalseSkipOwn == \A a \in Asks : status[a] = "skipped" =>
    \E i \in DOMAIN CL("g0") : /\ CL("g0")[i].sid = StreamOf(a) /\ CL("g0")[i].n = num[a]
                               /\ Marked(CL("g0")[i]) /\ CL("g0")[i].a = a

\* OK FROM ITS OWN NUMBER: a call told ok got it from a run of its current number.
OkOwnNumber == \A a \in Asks : (IsCall(a) /\ status[a] = "ok" /\ answeredBy[a] # 0) =>
    \E r \in runs : r.id = answeredBy[a] /\ r.n = num[a]

\* NO LOST OK: a call is not told skipped while a run of its number ended in
\* this term with every record committed (its kept answer would be ok).
\* Written out, not through RunCommitted, whose lines carry mistakes.
NoLostOk == \A a \in Asks : (IsCall(a) /\ status[a] = "skipped") =>
    ~\E r \in runs : /\ r.a = a /\ r.n = num[a] /\ r.t = term /\ ~r.cancelled /\ Ended(r)
                    /\ \A g \in G : \A i \in DOMAIN log[g] : log[g][i].run = r.id => i <= ci[g]
                    /\ ~\E m \in msgs : m.g = "g1" /\ m.run = r.id

\* DOOR RESTS (gap 1): the log a write's door refusal was judged on is still
\* the start of g0's log: every later leader holds what the refusal read.
DoorRests == \A a \in Asks : status[a] = "door" =>
    /\ Len(doorBasis[a]) <= Len(log["g0"])
    /\ SubSeq(log["g0"], 1, Len(doorBasis[a])) = doorBasis[a]

=============================================================================
