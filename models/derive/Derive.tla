------------------------------- MODULE Derive -------------------------------
(* The model the deriver's page owes (server/derive/DESIGN.md 5.5, its picks).

   A deriver reads one source slot's records and writes outputs to output
   slots P and Q, with its marks on them: each output is a number on the
   reader's stream at its slot, q * K + w for record q's w-th write there,
   and a bare mark is q * K + (K - 1), "all of record q" (w 255 in the
   bytes).  The slot's leader keeps the stream's high mark and takes a copy
   only above it, with its number before at or below it (P5's take rule).

   What this model adds to P5's OneNumberDerived.tla, from the page's 2.1 to
   2.7: two processes under one name on one stream; each process's own copy
   of each group, which may lag; the home row and its barrier; the joined
   set J read from `#groups`, and the marks read before it; a join before a
   record's first write to a new slot, with a bare mark for the record
   before; bare marks to idle joined slots; the cursor; a refusal on
   the row logged on its first send; failures that end a life; and the
   source's floor, `expired`, the jump and the stop.

   R5 (the page's 6.5, picks 2 and 3): K is a constant; slot D is the done
   stream, which holds only bare marks, each sent once its record has run
   and each write of it and of the life's records before it is answered;
   the cursor is the higher of r - 1 under the lowest mark and the record
   the done stream names (Rule "done"), and the committed restart point,
   to which cuts go, is read by that rule in every bound.

   A group is P5's: a log, a commit point, and an uncommitted tail a leader
   change may drop in part and bring back.  Copies may be lost.  Lines
   marked @rule are the design's; mutate.py plants mistakes on them. *)
EXTENDS Naturals, Sequences, FiniteSets

CONSTANTS Procs,    \* the processes under the one name
          Lives,    \* lives a process may start (a jump after `expired` is not counted)
          R,        \* source records
          World,    \* which writes fn makes: "short", "bare", "two", "refuse", "w"
          C,        \* copies of one write, bare mark, join or home row
          MaxCrash, \* leader changes, over all groups
          Crashy,   \* the groups whose leader may change (the others commit as they append)
          MaxLost,  \* copies lost
          MaxDown,  \* crashes of a process
          MaxFlip,  \* flips of the row condition
          Cut,      \* "none", "restart" (to the committed restart point) or "any"
          Order,    \* "marks" (the design) or "joins" (J read first, a variant)
          Barrier,  \* the barrier on (the design) or off (a variant)
          K,        \* numbers a record has at one slot; its last, K - 1, is a bare mark's
          Rule,     \* the cursor: "done" (the design), "back" (r - 1 always) or "at" (r always)
          DoneSlot, \* where done marks go: "D", a stream of their own (the design), or "H"
          LogFirst, \* a refusal logged on its first send (the design)
          Lag,      \* the marks read from a copy that may lag (else from the commit point)
          Catch     \* at `expired`, the marks read once each copy has its group's commit point

VARIABLES log, ci, alt, net, flag, floor, ps, refd, bad, seen,
          crashes, lost, downs, flips, calm, ext
vars == <<log, ci, alt, net, flag, floor, ps, refd, bad, seen,
          crashes, lost, downs, flips, calm, ext>>

BARE == K - 1
G     == {"b0", "b1", "gc"}
Outs  == {"P", "Q"}
\* H is home's slot on the reader's stream; D, the done stream (R5).
Slots == {"P", "Q", "H", "D"}
GroupOf(o) == IF o = "Q" THEN "b1" ELSE "b0"

SetMax(S) == IF S = {} THEN 0 ELSE CHOOSE x \in S : \A y \in S : y <= x
SetMin(S) == CHOOSE x \in S : \A y \in S : x <= y
Max2(a, b) == IF a >= b THEN a ELSE b

(* ---- what fn writes: for record q, its writes in order, each to a slot,
   with or without a condition on the row ---- *)
Wr(o)  == [o |-> o, c |-> FALSE]
Wc(o)  == [o |-> o, c |-> TRUE]
Table(q) ==
  CASE World = "short"  -> IF q = 1 THEN <<Wr("P"), Wr("Q")>> ELSE <<Wr("P")>>
    [] World = "bare"   -> IF q = 1 THEN <<Wr("P")>> ELSE <<Wr("Q")>>
    [] World = "two"    -> IF q = 1 THEN <<Wr("P"), Wr("P")>> ELSE <<Wr("Q")>>
    [] World = "refuse" -> IF q = 1 THEN <<Wr("P")>> ELSE <<Wc("Q")>>
    [] World = "w"      -> CASE q = 1 -> <<Wr("P"), Wr("Q")>>
                             [] q = 2 -> <<Wr("Q")>>
                             [] OTHER -> <<Wc("P"), Wr("P")>>
    \* Home's rows written K times on the reader's stream (v-home).
    [] World = "home"   -> <<Wr("P")>> \o [i \in 1..K |-> Wr("H")]

Count(q, o) == Cardinality({i \in 1..Len(Table(q)) : Table(q)[i].o = o})
WroteTo(q, o) == Count(q, o) > 0
\* Record q's numbers at slot o, in the order fn makes them.
WSeq(q, o) == [i \in 1..Count(q, o) |-> q * K + i - 1]                  \* @rule number.write
Writes(q) == UNION {{[o |-> o, n |-> q * K + w] : w \in 0..(Count(q, o) - 1)} : o \in Slots}
\* Whether number n at slot o is a write (else a bare mark): a record's K-th
\* write at a slot has a bare mark's number.
IsW(o, n) == n % K < Count(n \div K, o)
AllOuts == UNION {Writes(q) : q \in 1..R}
\* Whether the write numbered n at slot o has a condition on the row.
CondOf(o, n) == LET q == n \div K
                    w == n % K
                IN  \E i \in 1..Len(Table(q)) :
                       /\ Table(q)[i].o = o /\ Table(q)[i].c
                       /\ Cardinality({j \in 1..i : Table(q)[j].o = o}) - 1 = w

(* ---- logs ---- *)
CL(g)   == SubSeq(log[g], 1, ci[g])
TailOf(g) == SubSeq(log[g], ci[g] + 1, Len(log[g]))
IsMark(e) == e.t \in {"w", "r", "b"}
\* The stream's high mark at slot o in log L: the highest number it holds there.
Hi(L, o) == SetMax({L[i].n : i \in {j \in DOMAIN L : IsMark(L[j]) /\ L[j].o = o}})
Has(L, o, n) == \E i \in DOMAIN L : IsMark(L[i]) /\ L[i].o = o /\ L[i].n = n
HasJ(L, o) == \E i \in DOMAIN L : L[i].t = "j" /\ L[i].o = o

(* ---- marks, J and the cursor, read from a prefix of each group ---- *)
CommittedPre == [g \in G |-> CL(g)]
JFrom(pre) == {o \in Outs : HasJ(pre["gc"], o)} \cup {"H"}             \* @rule joined.home
\* The done stream's mark names record d: every record up to d is done.
DoneOf(mk) == IF mk[DoneSlot] % K = BARE THEN mk[DoneSlot] \div K ELSE 0
Cursor(mk, J) ==
    LET M == SetMin({mk[o] : o \in J})                                  \* @rule marks.lowest
        r == M \div K
        d == DoneOf(mk)                                                 \* @rule done.read
    IN  CASE Rule = "at"   -> IF M = 0 THEN 0 ELSE r
          [] Rule = "back" -> IF M = 0 THEN 0 ELSE r - 1
          [] OTHER         -> Max2(IF M = 0 THEN 0 ELSE r - 1, d)       \* @rule cursor.again
\* The marks are read from the process's own copies of P's and Q's groups.
\* With Lag, a copy's applied point is taken at the read, anywhere from the
\* point of the process's last read (0 after a crash) to the commit point,
\* and kept: one copy's catching up step by step adds no states that way.
\* Without Lag the marks are read at the commit point: a copy that lags gives
\* lower marks, which only moves the cursor back, so LOST, HANDLED and the
\* rest hold all the same (a reduction); NOSTOP does not, and bounds with Lag
\* judge it.  `#groups` is read from the process's own copy too, at any point
\* from the home row (the barrier) to the commit point.
Outg == {"b0", "b1"}
Reads(p) == IF Lag THEN {[b0 |-> x, b1 |-> y] : x \in ps[p].ap.b0..ci.b0, y \in ps[p].ap.b1..ci.b1}
            ELSE {[b0 |-> ci.b0, b1 |-> ci.b1]}
MarksAt(a) == [o \in Slots |-> Hi(SubSeq(log[GroupOf(o)], 1, a[GroupOf(o)]), o)]  \* @rule marks.applied
KeepAp(a) == IF Lag THEN a ELSE [b0 |-> 0, b1 |-> 0]
JAt(a) == JFrom([g \in G |-> SubSeq(log[g], 1, a)])
\* The committed restart point: the cursor a life would compute from every
\* group's committed state, by the design's rule in every bound and variant
\* (so a variant's cursor is judged against the cuts the design allows).
CRP == LET mk == MarksAt([b0 |-> ci.b0, b1 |-> ci.b1])
           M == SetMin({mk[o] : o \in JFrom(CommittedPre)})
       IN  Max2(IF M = 0 THEN 0 ELSE M \div K - 1, DoneOf(mk))

(* ---- what is done ---- *)
OutDone(x) == Has(CL(GroupOf(x.o)), x.o, x.n) \/ x \in refd
RecDone(q) == \A x \in Writes(q) : OutDone(x)
Goal == \A x \in AllOuts : OutDone(x)

HomeId(p, l) == p * 10 + l
HomeIdx(p) == LET L == CL("gc")
                  S == {i \in DOMAIN L : L[i].t = "h" /\ L[i].n = HomeId(p, ps[p].l)}
              IN  SetMax(S)

Fresh(l, st) == [l |-> l, st |-> st, cur |-> 1, mk |-> [o \in Slots |-> 0],
                 J |-> {"H"}, pj |-> {}, q |-> [o \in Slots |-> <<>>],
                 pv |-> [o \in Slots |-> 0], out |-> {}, hc |-> 0, hpos |-> 0,
                 jc |-> [o \in Outs |-> 0], ap |-> [b0 |-> 0, b1 |-> 0]]

Init == /\ log = [g \in G |-> <<>>] /\ ci = [g \in G |-> 0] /\ alt = [g \in G |-> <<>>]
        /\ net = {} /\ flag = FALSE /\ floor = 1
        /\ ps = [p \in Procs |-> Fresh(1, "begin")]
                /\ refd = {} /\ bad = {} /\ seen = {}
        /\ crashes = 0 /\ lost = 0 /\ downs = 0 /\ flips = 0
        /\ calm = FALSE /\ ext = [p \in Procs |-> FALSE]

\* f, a first send, is kept only where a first send's refusal is not logged.
Copy(k, o, n, b, p, f) == [k |-> k, o |-> o, n |-> n, b |-> b, p |-> p, l |-> ps[p].l, f |-> f /\ ~LogFirst]
InFlight(k, o, n, p) == \E m \in net : m.k = k /\ m.o = o /\ m.n = n /\ m.p = p /\ m.l = ps[p].l

(* ---- a life's start: marks, home, barrier, J, cursor ---- *)
Begin(p) ==
    /\ ps[p].st = "begin"
    /\ \E a \in Reads(p) :
         ps' = [ps EXCEPT ![p].mk = IF Order = "marks" THEN MarksAt(a) ELSE @,  \* @rule marks.first
                          ![p].ap = IF Order = "marks" THEN KeepAp(a) ELSE @,
                          ![p].st = "home", ![p].hc = 1]
    /\ net' = net \cup {Copy("h", "H", HomeId(p, ps[p].l), 0, p, TRUE)}
    /\ UNCHANGED <<log, ci, alt, flag, floor, refd, bad, seen, crashes, lost, downs, flips, calm, ext>>

HomeDone(p) ==
    /\ ps[p].st = "home" /\ HomeIdx(p) > 0                              \* @rule home.commit
    /\ ps' = [ps EXCEPT ![p].st = "bar", ![p].hpos = HomeIdx(p)]
    /\ UNCHANGED <<log, ci, alt, net, flag, floor, refd, bad, seen, crashes, lost, downs, flips, calm, ext>>

\* The cursor is taken: LOST is judged here, on what is committed now.
Run(p, mk, J, a) ==
    LET c == Cursor(mk, J) IN
    /\ bad' = IF \A q \in 1..c : RecDone(q) THEN bad ELSE bad \cup {"LOST"}
    /\ ps' = [ps EXCEPT ![p].mk = mk, ![p].J = J, ![p].cur = c + 1, ![p].st = "run",
                        ![p].ap = KeepAp(a)]

Bar(p) ==
    /\ ps[p].st = "bar"
    /\ \E a \in (IF Barrier THEN ps[p].hpos ELSE 0)..ci["gc"] :        \* @rule barrier.wait
         IF Order = "marks"
         THEN Run(p, ps[p].mk, JAt(a), ps[p].ap)                                  \* @rule marks.kept
         ELSE /\ ps' = [ps EXCEPT ![p].J = JAt(a), ![p].st = "marks"]
              /\ UNCHANGED bad
    /\ UNCHANGED <<log, ci, alt, net, flag, floor, refd, seen, crashes, lost, downs, flips, calm, ext>>

\* The variant's second read: the marks after J.
MarksLate(p) ==
    /\ ps[p].st = "marks"
    /\ \E a \in Reads(p) : Run(p, MarksAt(a), ps[p].J, a)
    /\ UNCHANGED <<log, ci, alt, net, flag, floor, refd, seen, crashes, lost, downs, flips, calm, ext>>

(* ---- records ---- *)
\* Sending: each number of seq goes to slot o at once, chained behind the one
\* before it, the first behind the life's last number there.  A copy waits in
\* flight; a held write waits in q until its join is answered.  (Sending in
\* the step that makes the number is a reduction: a write not sent before a
\* crash is a copy lost.)
Befores(s, o, seq) == [i \in DOMAIN seq |-> IF i = 1 THEN s.pv[o] ELSE seq[i - 1]]   \* @rule number.chain
Copies(p, s, o, seq) ==
    {[k |-> "x", o |-> o, n |-> seq[i], b |-> Befores(s, o, seq)[i], p |-> p, l |-> s.l, f |-> ~LogFirst]  \* @rule number.before
       : i \in DOMAIN seq}
Items(s, o, seq) ==
    {[o |-> o, n |-> seq[i], b |-> Befores(s, o, seq)[i], c |-> 1] : i \in DOMAIN seq}
LastOr(seq, d) == IF seq = <<>> THEN d ELSE seq[Len(seq)]
\* Life state s after sending each slot's seq of sq, and the copies sent.
AfterSend(s, sq) == [s EXCEPT !.pv = [o \in Slots |-> LastOr(sq[o], s.pv[o])],
                              !.out = s.out \cup UNION {Items(s, o, sq[o]) : o \in Slots}]
SentBy(p, s, sq) == UNION {Copies(p, s, o, sq[o]) : o \in Slots}

\* fn runs record cur in one step: its writes to joined slots go; a slot not
\* in J gets its join first, and its writes wait in q.  The record before has
\* its joins answered.
Rec(p) ==
    LET s == ps[p]
        q == s.cur
        NJ == {o \in Outs : WroteTo(q, o) /\ o \notin s.J}
        sq == [o \in Slots |-> IF o \notin NJ THEN WSeq(q, o) ELSE <<>>]
    IN
    /\ s.st = "run" /\ s.pj = {} /\ q <= R /\ q >= floor                \* @rule record.joined
    /\ ps' = [ps EXCEPT ![p] = [AfterSend(s, sq) EXCEPT
                                  !.q = [o \in Slots |-> IF o \in NJ THEN WSeq(q, o) ELSE <<>>],
                                  !.pj = NJ,
                                  !.jc = [o \in Outs |-> IF o \in NJ THEN 1 ELSE s.jc[o]],
                                  !.cur = q + 1]]
    /\ net' = net \cup SentBy(p, s, sq) \cup {Copy("j", o, 0, 0, p, TRUE) : o \in NJ}
    /\ UNCHANGED <<log, ci, alt, flag, floor, refd, bad, seen, crashes, lost, downs, flips, calm, ext>>

\* A join answered: the slot joins J; a bare mark for the record before the
\* one that needed it goes, then the writes that waited.
JoinDone(p, o) ==
    LET s == ps[p]
        r == s.cur - 1
        sq == [x \in Slots |-> IF x = o
                               THEN (IF r > 1 THEN <<(r - 1) * K + BARE>> ELSE <<>>) \o s.q[o]   \* @rule join.bare
                               ELSE <<>>]
    IN
    /\ s.st = "run" /\ o \in s.pj /\ HasJ(CL("gc"), o)                  \* @rule join.commit
    /\ ps' = [ps EXCEPT ![p] = [AfterSend(s, sq) EXCEPT !.J = s.J \cup {o}, !.pj = s.pj \ {o},
                                                        !.q[o] = <<>>]]
    /\ net' = net \cup SentBy(p, s, sq)
    /\ UNCHANGED <<log, ci, alt, flag, floor, refd, bad, seen, crashes, lost, downs, flips, calm, ext>>

\* A pass of bare marks for the last record run, to each joined slot it did
\* not write (one step, so the order of slots in a pass adds no states).
BareMark(p) ==
    LET s == ps[p]
        r == s.cur - 1
        n == r * K + BARE
        Idle == {o \in s.J : ~WroteTo(r, o) /\ s.pv[o] < n /\ o # DoneSlot}  \* @rule bare.idle
        sq == [o \in Slots |-> IF o \in Idle THEN <<n>> ELSE <<>>]
    IN
    /\ s.st = "run" /\ s.pj = {} /\ r >= 1 /\ Idle # {}                 \* @rule bare.after
    /\ ps' = [ps EXCEPT ![p] = AfterSend(s, sq)]
    /\ net' = net \cup SentBy(p, s, sq)
    /\ UNCHANGED <<log, ci, alt, flag, floor, refd, bad, seen, crashes, lost, downs, flips, calm, ext>>

(* ---- copies sent again, and a life that fails ---- *)
Resend(p) ==
    \E it \in ps[p].out :
      /\ it.c < C /\ ~InFlight("x", it.o, it.n, p)
      \* Only while no copy was taken: a copy at or below the high mark adds nothing (a reduction).
      /\ ~Has(log[GroupOf(it.o)], it.o, it.n)
      /\ net' = net \cup {Copy("x", it.o, it.n, it.b, p, FALSE)}
      /\ ps' = [ps EXCEPT ![p].out = (@ \ {it}) \cup {[it EXCEPT !.c = @ + 1]}]
      /\ UNCHANGED <<log, ci, alt, flag, floor, refd, bad, seen, crashes, lost, downs, flips, calm, ext>>

JoinResend(p, o) ==
    /\ ps[p].st = "run" /\ o \in ps[p].pj /\ ~HasJ(log["gc"], o)
    /\ ps[p].jc[o] < C /\ ~InFlight("j", o, 0, p)
    /\ net' = net \cup {Copy("j", o, 0, 0, p, FALSE)}
    /\ ps' = [ps EXCEPT ![p].jc[o] = @ + 1]
    /\ UNCHANGED <<log, ci, alt, flag, floor, refd, bad, seen, crashes, lost, downs, flips, calm, ext>>

HomeResend(p) ==
    /\ ps[p].st = "home"
    /\ ~\E i \in DOMAIN log["gc"] : log["gc"][i].t = "h" /\ log["gc"][i].n = HomeId(p, ps[p].l)
    /\ ps[p].hc < C /\ ~InFlight("h", "H", HomeId(p, ps[p].l), p)
    /\ net' = net \cup {Copy("h", "H", HomeId(p, ps[p].l), 0, p, FALSE)}
    /\ ps' = [ps EXCEPT ![p].hc = @ + 1]
    /\ UNCHANGED <<log, ci, alt, flag, floor, refd, bad, seen, crashes, lost, downs, flips, calm, ext>>

\* Spent: no answer, every copy sent, none in flight, and none in the log.
Spent(p) ==
    LET s == ps[p] IN
    \/ \E it \in s.out : it.c = C /\ ~InFlight("x", it.o, it.n, p)
                         /\ ~Has(log[GroupOf(it.o)], it.o, it.n)
    \/ \E o \in s.pj : s.jc[o] = C /\ ~InFlight("j", o, 0, p) /\ ~HasJ(log["gc"], o)
    \/ s.st = "home" /\ s.hc = C /\ ~InFlight("h", "H", HomeId(p, s.l), p)
       /\ ~\E i \in DOMAIN log["gc"] : log["gc"][i].t = "h" /\ log["gc"][i].n = HomeId(p, s.l)

Fail(p) ==
    /\ ps[p].st \notin {"gone", "stopped"} /\ Spent(p)                  \* @rule fail.end
    /\ ps' = [ps EXCEPT ![p] = [Fresh(ps[p].l, "gone") EXCEPT !.ap = ps[p].ap]]
    /\ seen' = seen \cup {"fail"}
    /\ UNCHANGED <<log, ci, alt, net, flag, floor, refd, bad, crashes, lost, downs, flips, calm, ext>>

NewLife(p) ==
    /\ ps[p].st = "gone"
    /\ ps[p].l < Lives \/ (calm /\ ~ext[p])
    /\ ext' = IF ps[p].l < Lives THEN ext ELSE [ext EXCEPT ![p] = TRUE]
    /\ ps' = [ps EXCEPT ![p] = [Fresh(ps[p].l + 1, "begin") EXCEPT !.ap = ps[p].ap]]
    /\ UNCHANGED <<log, ci, alt, net, flag, floor, refd, bad, seen, crashes, lost, downs, flips, calm>>

(* ---- `expired`: the next record is below the floor ---- *)
Expired(p) ==
    LET s == ps[p]
    IN
    /\ s.st = "run" /\ s.pj = {} /\ s.cur <= R /\ s.cur < floor                \* @rule expire.when
    /\ \E a \in s.hpos..ci["gc"],
          b \in IF Catch THEN {[b0 |-> ci.b0, b1 |-> ci.b1]} ELSE Reads(p) :  \* @rule expire.caught
       LET c == Cursor(MarksAt(b), JAt(a)) IN                           \* @rule expire.read
       IF c + 1 >= floor                                                \* @rule expire.jump
       THEN /\ ps' = [ps EXCEPT ![p] = [Fresh(s.l + 1, "begin") EXCEPT !.ap = KeepAp(b)]]  \* @rule expire.new
            /\ seen' = seen \cup {"jump"}
       ELSE /\ ps' = [ps EXCEPT ![p] = [Fresh(s.l, "stopped") EXCEPT !.ap = KeepAp(b)]]
            /\ seen' = seen \cup {"stop"}
    /\ UNCHANGED <<log, ci, alt, net, flag, floor, refd, bad, crashes, lost, downs, flips, calm, ext>>

(* ---- leaders ---- *)
\* Each process's open item with e's number is answered.
Settled(st, e) ==
    IF IsMark(e) THEN [p \in Procs |-> [st[p] EXCEPT !.out = {it \in @ : ~(it.o = e.o /\ it.n = e.n)}]]
    ELSE st

\* In a group whose leader cannot change (not in Crashy), an entry commits as
\* it is appended (a reduction: read before its commit, it only gives lower
\* marks and later answers).
Append1(g, e) ==
    /\ log' = [log EXCEPT ![g] = Append(@, e)]
    /\ ci' = IF g \in Crashy THEN ci ELSE [ci EXCEPT ![g] = @ + 1]

\* The sender's item is answered: it leaves the life's open items.
Answered(m) ==
    IF ps[m.p].l = m.l
    THEN [ps EXCEPT ![m.p].out = {it \in @ : ~(it.o = m.o /\ it.n = m.n)}]
    ELSE ps

DeliverX(m) ==
    LET g == GroupOf(m.o)
        hi == Hi(log[g], m.o)                                           \* @rule read.logend
        t == IF ~IsW(m.o, m.n) THEN "b"
             ELSE IF CondOf(m.o, m.n) /\ ~flag THEN "r" ELSE "w"
    IN
    /\ m \in net /\ m.k = "x"
    \* One life's copies to one slot arrive in number order: one ordered link
    \* to each leader, a copy sent again in order (E-61's).
    /\ ~\E m2 \in net : m2.k = "x" /\ m2.p = m.p /\ m2.l = m.l /\ m2.o = m.o /\ m2.n < m.n
    /\ \/ /\ m.b <= hi /\ hi < m.n                                      \* @rule take.rule
          /\ IF t = "r" /\ ~LogFirst /\ m.f                             \* @rule refuse.first
             THEN /\ refd' = refd \cup {[o |-> m.o, n |-> m.n]}
                  /\ ps' = Answered(m)
                  /\ UNCHANGED <<log, ci>>
             ELSE /\ Append1(g, [t |-> t, o |-> m.o, n |-> m.n])
                  /\ ps' = IF g \notin Crashy THEN Settled(ps, [t |-> t, o |-> m.o, n |-> m.n]) ELSE ps \* @rule answer.commit
                  /\ UNCHANGED refd
          /\ UNCHANGED bad
       \/ /\ m.n <= hi
          \* A repeat is answered once the high mark's entry has committed:
          \* the kept answer if its number has an entry, else `skipped`.
          /\ Hi(CL(g), m.o) >= m.n                                      \* @rule repeat.commit
          \* The leader reads its log to the end: the kept answer if an entry
          \* has the number, else `skipped`.  ANSWER: a kept answer's entry
          \* is committed.  HANDLED: no write (a bare mark may) is skipped.
          /\ LET kept == Has(log[g], m.o, m.n) IN                       \* @rule repeat.kept
             bad' = bad \cup (IF kept /\ ~Has(CL(g), m.o, m.n) THEN {"ANSWER"} ELSE {})
                        \cup (IF ~kept /\ IsW(m.o, m.n) THEN {"HANDLED"} ELSE {})
          /\ ps' = Answered(m)
          /\ UNCHANGED <<log, ci, refd>>
       \/ /\ m.b > hi                                                   \* a gap: not taken
          /\ UNCHANGED <<log, ci, refd, ps, bad>>
    /\ net' = net \ {m}
    /\ UNCHANGED <<alt, flag, floor, seen, crashes, lost, downs, flips, calm, ext>>

\* Joins and home rows are plain writes to `#groups`: a row already there is not written again.
DeliverG(m) ==
    /\ m \in net /\ m.k \in {"j", "h"}
    /\ LET e == IF m.k = "j" THEN [t |-> "j", o |-> m.o, n |-> 0] ELSE [t |-> "h", o |-> "H", n |-> m.n]
       IN  IF \E i \in DOMAIN log["gc"] : log["gc"][i] = e THEN UNCHANGED <<log, ci>>
           ELSE Append1("gc", e)
    /\ net' = net \ {m}
    /\ UNCHANGED <<alt, flag, floor, ps, refd, bad, seen, crashes, lost, downs, flips, calm, ext>>

\* A done mark (R5): the latest record d of p's life that has run, its joins
\* answered, with each write of it and of the life's records before it
\* answered (records at or below the life's cursor were done when it began).
\* A bare mark for d goes on the done stream.  Two reductions: the mark is
\* taken, or not, in the step that sends it, and that step comes before any
\* other once the mark is due (Next).  A mark taken later, or never, only
\* leaves a cursor and the restart point lower; a mark is true when sent,
\* so its chain adds nothing the take rule judges here.
Landed(p) ==
    LET s == ps[p]
        Ok(d) == /\ (d < s.cur - 1 \/ s.pj = {})                          \* @rule done.run
                 /\ ~\E it \in s.out : IsW(it.o, it.n) /\ it.n \div K <= d  \* @rule done.landed
    IN  IF s.st = "run" THEN SetMax({d \in 1..(s.cur - 1) : Ok(d)}) ELSE 0
DoneDue(p) == Landed(p) > 0 /\ Hi(log[GroupOf(DoneSlot)], DoneSlot) < Landed(p) * K + BARE
DoneMark(p) ==
    /\ DoneDue(p)
    /\ Append1(GroupOf(DoneSlot), [t |-> "b", o |-> DoneSlot, n |-> Landed(p) * K + BARE])
    /\ UNCHANGED <<alt, net, flag, floor, ps, refd, bad, seen, crashes, lost, downs, flips, calm, ext>>

(* ---- groups ---- *)
\* An entry commits; each process's item with its number is answered (the
\* issuer learns at commit; a reduction: the other process learns too).
Commit(g) ==
    /\ g \in Crashy /\ ci[g] < Len(log[g])
    /\ ci' = [ci EXCEPT ![g] = @ + 1]
    /\ alt' = [alt EXCEPT ![g] = <<>>]
    /\ ps' = Settled(ps, log[g][ci[g] + 1])
    /\ UNCHANGED <<log, net, flag, floor, refd, bad, seen, crashes, lost, downs, flips, calm, ext>>

Crash(g) ==
    /\ ~calm /\ g \in Crashy /\ crashes < MaxCrash /\ TailOf(g) # <<>>
    /\ \E k \in 0..(Len(TailOf(g)) - 1) :
         log' = [log EXCEPT ![g] = CL(g) \o SubSeq(TailOf(g), 1, k)]
    /\ alt' = [alt EXCEPT ![g] = TailOf(g)]
    /\ crashes' = crashes + 1
    /\ seen' = IF \E i \in DOMAIN TailOf(g) : TailOf(g)[i].t = "w" THEN seen \cup {"drop"} ELSE seen
    /\ UNCHANGED <<ci, net, flag, floor, ps, refd, bad, lost, downs, flips, calm, ext>>

Revive(g) ==
    /\ ~calm /\ g \in Crashy /\ crashes < MaxCrash /\ alt[g] # <<>> /\ alt[g] # TailOf(g)
    /\ log' = [log EXCEPT ![g] = CL(g) \o alt[g]]
    /\ alt' = [alt EXCEPT ![g] = TailOf(g)]
    /\ crashes' = crashes + 1
    /\ UNCHANGED <<ci, net, flag, floor, ps, refd, bad, seen, lost, downs, flips, calm, ext>>

(* ---- faults ---- *)
Lose(m) ==
    /\ ~calm /\ lost < MaxLost /\ m \in net
    /\ net' = net \ {m} /\ lost' = lost + 1
    /\ UNCHANGED <<log, ci, alt, flag, floor, ps, refd, bad, seen, crashes, downs, flips, calm, ext>>

\* A crash of the process's server: its life ends.
Down(p) ==
    /\ ~calm /\ downs < MaxDown /\ ps[p].st \notin {"gone", "stopped"}
    /\ ps' = [ps EXCEPT ![p] = Fresh(ps[p].l, "gone")]
    /\ downs' = downs + 1
    /\ UNCHANGED <<log, ci, alt, net, flag, floor, refd, bad, seen, crashes, lost, flips, calm, ext>>

Flip ==
    /\ ~calm /\ flips < MaxFlip
    /\ flag' = ~flag /\ flips' = flips + 1
    /\ UNCHANGED <<log, ci, alt, net, floor, ps, refd, bad, seen, crashes, lost, downs, calm, ext>>

CutLog ==
    /\ ~calm /\ Cut # "none"
    /\ \E f \in (floor + 1)..(R + 1) :
         /\ Cut = "any" \/ f <= CRP + 1                                 \* @keeps cut.restart
         /\ floor' = f
    /\ UNCHANGED <<log, ci, alt, net, flag, ps, refd, bad, seen, crashes, lost, downs, flips, calm, ext>>

GoCalm ==
    /\ ~calm /\ calm' = TRUE
    /\ UNCHANGED <<log, ci, alt, net, flag, floor, ps, refd, bad, seen, crashes, lost, downs, flips, ext>>

CalmNext ==
    \/ \E p \in Procs : \/ Begin(p) \/ HomeDone(p) \/ Bar(p) \/ MarksLate(p) \/ Rec(p)
                        \/ \E o \in Outs : JoinDone(p, o) \/ JoinResend(p, o)
                        \/ BareMark(p)
                        \/ Resend(p) \/ HomeResend(p) \/ Fail(p) \/ NewLife(p) \/ Expired(p)
    \/ \E m \in net : DeliverX(m) \/ DeliverG(m)
    \/ \E g \in G : Commit(g)

\* In calm, a state where every output is done, or every process stopped where
\* cuts go anywhere, may stay as it is; any other calm state with no step left
\* is a deadlock, which TLC reports: DONE fails.
Ended == (Goal \/ (Cut = "any" /\ \A p \in Procs : ps[p].st = "stopped"))
Rest == calm /\ Ended /\ UNCHANGED vars

\* A done mark that is due goes before any other step (a reduction, above).
Next ==
    IF \E p \in Procs : DoneDue(p) THEN \E p \in Procs : DoneMark(p)
    ELSE \/ CalmNext \/ Rest
         \/ \E m \in net : Lose(m)
         \/ \E g \in G : Crash(g) \/ Revive(g)
         \/ \E p \in Procs : Down(p)
         \/ Flip \/ CutLog \/ GoCalm

Spec == Init /\ [][Next]_vars

(* ---- properties (server/derive/DESIGN.md 5.5, pick 7) ---- *)
TypeOK == /\ floor \in 1..(R + 1) /\ bad \subseteq {"LOST", "HANDLED", "ANSWER"}
          /\ \A p \in Procs : ps[p].st \in {"begin", "home", "bar", "marks", "run", "gone", "stopped"}

\* ONCE: no number is committed twice at a slot.
Once == \A g \in {"b0", "b1"} : \A i, j \in 1..ci[g] :
          (i # j /\ IsMark(log[g][i]) /\ IsMark(log[g][j]) /\ log[g][i].o = log[g][j].o)
             => log[g][i].n # log[g][j].n
\* STAND: no output both taken and refused.
Stand == \A x \in AllOuts :
           ~(\E i \in 1..ci[GroupOf(x.o)] : LET e == log[GroupOf(x.o)][i] IN e.t = "w" /\ e.o = x.o /\ e.n = x.n)
           \/ ~((\E i \in 1..ci[GroupOf(x.o)] : LET e == log[GroupOf(x.o)][i] IN e.t = "r" /\ e.o = x.o /\ e.n = x.n)
                \/ x \in refd)
Lost == "LOST" \notin bad
Handled == "HANDLED" \notin bad
Answer == "ANSWER" \notin bad
\* NOSTOP: where cuts stop at the committed restart point, no process stops `expired`.
NoStop == Cut # "any" => \A p \in Procs : ps[p].st # "stopped"
\* DONE is TLC's deadlock check (Rest above): outside calm GoCalm is always
\* enabled, and in calm only calm steps are.
\* ENDS (added after probe x01's run, which did not end): a process starts
\* a bounded number of lives.  NewLife gives at most Lives + 1 (one in calm);
\* a jump needs a cut past the life's next record, and the floor rises at
\* most R times; J may grow by each output slot, which may lower a cursor
\* once more.  A loop of lives that never ends (a jump into a life that
\* expires again) breaks it, where TLC would otherwise run without end.
Ends == \A p \in Procs : ps[p].l <= Lives + 1 + R + Cardinality(Outs)

(* ---- reach goals: each must be violated, to show the model gets there ---- *)
NotJump == "jump" \notin seen
NotStop == "stop" \notin seen
NotFail == "fail" \notin seen
NotDrop == "drop" \notin seen
NotGoal == ~Goal
\* Both processes ran a record in the same life span.
NotBoth == ~(\A p \in Procs : ps[p].st = "run" /\ ps[p].cur > 1)
=============================================================================
