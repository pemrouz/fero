---------------------------- MODULE CallStreamReach ----------------------------
(* The reach checks.  A model that can do nothing is safe, so each property's
   premise must be reachable.  Each check below says "the premise is never
   reached"; TLC must find it violated.

   Some premises are events, not states: a stale run's hand-in dropped, a
   copy refused and later taken.  So this module adds one variable, seen,
   that notes those events as the steps happen.  It changes no step of the
   model.  The safety runs use CallStream.tla itself, without seen.  A check
   that reads no event runs under NSpec, where seen stays empty (below). *)
EXTENDS CallStream
VARIABLE seen   \* events so far, each <<kind, i, j>>

\* Copies taken off the network by a leader.  A call's new copy also takes
\* its dead copies off (SendCopy): those were never judged.
Gone   == {m \in msgs \ msgs' : ~\E m2 \in msgs' \ msgs : m2.g = "g0" /\ m2.a = m.a}
Judged2 == Gone \cup {h.m : h \in held \ held'}        \* copies judged in this step
Same   == term' = term

\* Asks a leader took in this step: a write's entry, or a call's run.
TakenNow ==
    {a \in Asks :
       \/ /\ Same /\ Len(log'["g0"]) = Len(log["g0"]) + 1
          /\ LET e == log'["g0"][Len(log'["g0"])] IN e.t = "w" /\ e.run = 0 /\ e.a = a
       \/ \E r \in runs' : r.a = a /\ r.id > rid}

Refused(m) == gapped'[m.a] # <<>> /\ gapped'[m.a] # gapped[m.a]
WasBusy(m) == Busy(m, HiAt("g0", m.sid))

Ev ==
       \* a stale run's hand-in dropped
       {<<"stale", r.id, 0>> :
          r \in {r \in runs : /\ ~Ended(r) /\ r.pc <= NSteps(r.a)
                              /\ S[r.a].steps[r.pc].k = "w" /\ ~HandLive(r)
                              /\ \E r2 \in runs' : r2.id = r.id /\ r2.pc = r.pc + 1}}
       \* a leader change, with the commit index it found
  \cup (IF term' > term THEN {<<"lc", term, ci["g0"]>>} ELSE {})
       \* a Revive: the runs of this term are made stale by it; a hand-in in
       \* the dropped tail comes back
  \cup (IF /\ term' > term /\ alt["g0"] # <<>> /\ alt["g0"] # TailOf("g0")
           /\ log'["g0"] = CL("g0") \o alt["g0"]
        THEN {<<"revive", term, 0>>} \cup
             {<<"back", e.run, e.seq>> :
                e \in {alt["g0"][i] : i \in {i \in DOMAIN alt["g0"] : alt["g0"][i].sid = LS}}}
        ELSE {})
       \* a copy of a call reached the leader while that call ran
  \cup {<<"wait", m.a, 0>> :
          m \in {m \in Gone : m.g = "g0" /\ IsCall(m.a) /\ \E r \in Live : r.a = m.a /\ r.n = m.n}}
       \* a second copy of a call a leader took reached a leader after a leader change
  \cup {<<"second", m.a, 0>> :
          m \in {m \in Gone : m.g = "g0" /\ IsCall(m.a)
                              /\ \E r \in runs : r.a = m.a /\ r.t < term /\ r.c # m.c}}
       \* refused gap or busy, held
  \cup {<<IF WasBusy(m) THEN "busy" ELSE "gap", m.a, 0>> : m \in {m \in Judged2 : m.g = "g0" /\ Refused(m)}}
  \cup {<<"held", h.m.a, 0>> : h \in held' \ held}
       \* ... and later taken
  \cup {<<"gaptaken", a, 0>> : a \in {a \in TakenNow : <<"gap", a, 0>> \in seen}}
  \cup {<<"busytaken", a, 0>> : a \in {a \in TakenNow : <<"busy", a, 0>> \in seen}}
  \cup {<<"heldtaken", a, 0>> : a \in {a \in TakenNow : <<"held", a, 0>> \in seen}}

RInit == Init /\ seen = {}
RNext == Next /\ seen' = seen \cup Ev
RSpec == RInit /\ [][RNext]_<<vars, seen>>
\* For a check that reads no event: seen stays empty, so the run walks the
\* safety run's states, not the many more that seen splits them into.  seen
\* holds back no step, so the model's own states are the same under RSpec
\* and NSpec.  The n-skipped checks run so (NotSkipped reads only status).
NSpec == RInit /\ [][Next /\ UNCHANGED seen]_<<vars, seen>>

Kinds == {x[1] : x \in seen}

\* A change of ask a2 committed after a leader change at or after term t.
LateEffect(a2, x, t) ==
    \E e \in seen : e[1] = "lc" /\ e[2] >= t /\ \E j \in Effects(a2, x) : j > e[3]

\* A committed record of ask a (its write, take or end record).
Committed(a) == \E i \in DOMAIN CL("g0") : CL("g0")[i].a = a /\ CL("g0")[i].sid # LS /\ Marked(CL("g0")[i])

AllOk == \A a \in Asks : status[a] = "ok"

\* r-ok: every ask answered ok, after a leader change: each call by a run
\* that started after one.
NotOk == ~(AllOk /\ \A a \in Asks : IsCall(a) => (answeredBy[a] # 0 /\ RunById(answeredBy[a]).t > 0))
\* r-o1: a call on p answered ok, and a later ask of W to p committed a change.
NotO1 == ~\E a1, a2 \in Asks :
    /\ a1 < a2 /\ IsCall(a1) /\ S[a1].part = "p" /\ status[a1] = "ok" /\ answeredBy[a1] # 0
    /\ Made(a2) /\ Writer(a1) = Writer(a2) /\ Effects(a2, "p") # {}
\* r-o1-fault: the same, the later change committed after a leader change
\* that came after the call was taken.
NotO1Fault == ~\E a1, a2 \in Asks :
    /\ a1 < a2 /\ IsCall(a1) /\ S[a1].part = "p" /\ status[a1] = "ok" /\ answeredBy[a1] # 0
    /\ Made(a2) /\ Writer(a1) = Writer(a2)
    /\ LateEffect(a2, "p", RunById(answeredBy[a1]).t)
\* r-unknown: a call answered unknown, and W's next ask to slot X committed.
NotUnknown == ~\E a1, a2 \in Roots :
    a1 < a2 /\ IsCall(a1) /\ status[a1] = "unknown" /\ Committed(a2)
\* r-revive: a run made stale by a Revive.
NotRevive == ~\E r \in runs : <<"revive", r.t, 0>> \in seen
\* r-back: a hand-in in a dropped tail came back and committed.
NotBack == ~\E i \in DOMAIN CL("g0") : CL("g0")[i].sid = LS /\ <<"back", CL("g0")[i].run, CL("g0")[i].seq>> \in seen
\* r-stale: a stale run's hand-in was dropped.
NotStale == "stale" \notin Kinds
\* r-dup: a write's copy was delivered twice (a copy was kept, and every
\* write copy has since left the network).
NotDup == ~(dups > 0 /\ ~\E m \in msgs : m.g = "g0" /\ ~IsCall(m.a))
\* r-second: a second copy of a taken call reached a leader after a leader change.
NotSecond == "second" \notin Kinds
\* r-wait: a copy of a call reached the leader while that call ran.
NotWait == "wait" \notin Kinds
\* r-skip: W was told skipped for a call, and holds it as its answer: the
\* state NoFalseSkip judges.  (Under resend a first skip turns at once into
\* one more copy, so the event alone would not reach NoFalseSkip's premise.)
NotSkip == ~\E a \in Asks : IsCall(a) /\ status[a] = "skipped"
\* r-nest, r-nest-pipe, r-nest-cross, r-chain: every call answered ok.
NotNest      == ~AllOk
NotNestPipe  == ~AllOk
NotNestCross == ~AllOk
NotChain     == ~AllOk
\* r-other: the handler's write to g1 committed and its call answered ok.
NotOther == ~\E a \in Asks : IsCall(a) /\ NO(a) > 0 /\ status[a] = "ok"
                             /\ \E i \in DOMAIN CL("g1") : CL("g1")[i].a = a
\* r-retry: a retried call, with its new number, answered ok.
NotRetry == ~\E a \in Asks : retried[a] /\ status[a] = "ok"
\* r-wait-c1: an ask waited in the client behind a call to its partition.
NotWaitC1 == ~\E a \in Asks : Made(a) /\ num[a] = 0 /\ status[a] = "none" /\ Blocked(a)
\* r-timeout: a waiting ask failed timeout, and a later ask of W to slot X committed.
NotTimeout == ~\E a1, a2 \in Roots : a1 < a2 /\ status[a1] = "timeout" /\ Committed(a2)
\* r-gap, r-busy, r-hold: an ask refused gap (busy; held) and later taken.
NotGap  == "gaptaken" \notin Kinds
\* r-turns: a call taken while an earlier one of its writer to its partition is live.
NotTurns == ~\E q, r \in Live : q.id < r.id /\ StreamOf(q.a) = StreamOf(r.a) /\ S[q.a].part = S[r.a].part
NotBusy == "busytaken" \notin Kinds
NotHold == "heldtaken" \notin Kinds
\* t-again (a trace test of the call copy rule): a call's copy was sent again before any take, and the run of
\* that later copy gave the call its ok (world dup).
NotAgain == ~\E a \in Asks : /\ IsCall(a) /\ status[a] = "ok" /\ answeredBy[a] # 0
                             /\ RunById(answeredBy[a]).c > 1
\* r-cancel: the cancel rule ended a run.
NotCancel == ~\E r \in runs : r.cancelled
\* x-await: O1Await judges a pair.  A run
\* made a committed change after its nested call answered ok, and a run that
\* answered that call, or a call it awaited in turn, made a committed change
\* in the same partition.
NotAwait == ~\E b \in Asks : \E i, j \in DOMAIN CL("g0") : AwaitPair(b, i, j)

\* The owed run (README, "The owed run", section 2): the premises of the
\* properties it adds.
\* r-door: a write told door (DoorTrue's premise).
NotDoor     == ~\E a \in Asks : status[a] = "door"
\* r-door-back: a write told door on a log that was not empty (DoorRests).
NotDoorBack == ~\E a \in Asks : status[a] = "door" /\ Len(doorBasis[a]) > 0
\* r-door-tail: a refusal at the door judged on a log end that has not committed yet (what m45 answers early)
NotDoorTail == ~\E x \in refusing : x.at > ci["g0"]
\* n-skipped: an ask told skipped.  On kag-c0b (as built) this premise must
\* not be reached (configs.py, want "unreached"; README, "The owed run",
\* section 1).
NotSkipped  == ~\E a \in Asks : status[a] = "skipped"
=============================================================================
