------------------------------- MODULE Quiet -------------------------------
(***************************************************************************)
(* Quiet groups with failure detection: spec/HEAL.md 2.9, the model of     *)
(* its 5.2 item 8 (LAYERS' owed K-22 and G-30).                             *)
(*                                                                         *)
(* One group on three voters. Each voter is a machine; a machine may crash *)
(* and restart with its disk, and each pair of machines has one link that  *)
(* may be cut and come back. Time moves in ticks. A leader sends a         *)
(* heartbeat every tick; election.ms is E ticks; link pings answer every   *)
(* tick while a link and both its machines are up, for every group at      *)
(* once, quiet or not.                                                     *)
(*                                                                         *)
(* Raft is the port's (pre-vote, check-quorum, terms, a log with a commit  *)
(* index), cut down to what the properties need. Each exchange (a          *)
(* heartbeat and its answer, an append and its answer, an election's       *)
(* pre-vote and vote) is one step. A follower takes the leader's whole     *)
(* log. README.md, "The world", lists what else is cut.                    *)
(*                                                                         *)
(* Node's quiet rules are the design's: quiet-groups.1 to .7 and           *)
(* raft-prevote-checkquorum.7, built from outside the port. Lines marked  *)
(* "@rule <id>" hold a ledger rule; "line:" names a line that is part of  *)
(* how a rule is carried out. Fix names the fixes a variant turns on;     *)
(* Made = "dead" is the planted leader that keeps a dead voter heard.      *)
(***************************************************************************)
EXTENDS Naturals, Sequences, FiniteSets

CONSTANTS
  E,          \* election.ms, in ticks
  MaxTerm,    \* no copy stands past this term
  MaxWrites,  \* writes that arrive, at any copy
  MaxCrash,   \* machine crashes (each may restart)
  MaxCut,     \* link cuts (each may come back)
  MaxIso,     \* cuts of every link of one machine at once
  Late,       \* ticks a QUIET frame may stay on a live link
  StandCalm,  \* NoFalseElection: ticks with no fault before it binds
  CalmCap,    \* NoStuck: ticks with no fault and no write before it binds
  DeafBound,  \* NoDeafLeader: ticks a cut-off copy may keep leading
  HeadBound,  \* Elects: ticks two linked machines may go with no leader
  BurstCap,   \* TimeGoes: steps between two ticks
  Fix,        \* the fixes on (README, what the model found)
  Made,       \* "pings" (the design) or "dead" (the planted leader)
  Track       \* TRUE on the reach bounds: keep the history they read

M == {1, 2, 3}
N == 3
Pairs == {{a, b} : a \in M, b \in M} \ {{a} : a \in M}

VARIABLES
  up, link,                                  \* the world
  term, vote, log, commit,                   \* Raft, on disk
  role, lead, elapsed, active, match, hb,    \* Raft, in memory
  quiet, qlead, idle, pend, msgs,            \* Node
  ping,                                      \* link pings, a pair
  crashes, cuts, isos, writes,               \* the world's budgets
  calm, still, deaf, head, burst, seen       \* what the properties read

raftv  == <<term, vote, log, commit, role, lead, elapsed, active, match, hb>>
nodev  == <<quiet, qlead, idle, pend, msgs>>
worldv == <<up, link, ping, crashes, cuts, isos, writes>>
obsv   == <<calm, still, deaf, head, burst, seen>>
vars   == <<raftv, nodev, worldv, obsv>>

\* An update the mutant tool may drop: Upd(old, new) is new.
Upd(old, new) == new

\* The fix for a count frozen near its timeout (README, finding 4): a
\* follower that goes quiet starts its election count again from 0.
ZeroOnQuiet(c) == IF "quietzero" \in Fix THEN 0 ELSE c
\* The fix for entries sent from a quiet group (README, finding 5): a
\* quiet leader whose Raft sends entries wakes.
SendWakes(q) == IF "sendwakes" \in Fix THEN FALSE ELSE q

Min(a, b) == IF a < b THEN a ELSE b
Max2(a, b) == IF a > b THEN a ELSE b
MaxOf(S) == CHOOSE x \in S : \A y \in S : y <= x
Last(s) == IF s = <<>> THEN 0 ELSE s[Len(s)]
Prefix(s, k) == [i \in 1..Min(k, Len(s)) |-> s[i]]
Link(a, b) == link[{a, b}]
PingAge(a, b) == ping[{a, b}]
\* The voters a copy can reach now: up, by a link that is up.
Reach(l) == {v \in M \ {l} : up[v] /\ Link(l, v)}
Zeros == [v \in M |-> 0]
Msg(k, s, d, n, t) == [k |-> k, s |-> s, d |-> d, n |-> n, t |-> t, age |-> 0]
\* A frame is lost when its link or its receiver is down.
Send(x) == IF up[x.d] /\ Link(x.s, x.d) THEN {x} ELSE {}

\* MUTATE-BEGIN

\* A voter whose link pings answered within election.ms.
Heard(l, v) ==
  /\ PingAge(l, v) < E                                     \* @rule raft-prevote-checkquorum.7

\* A copy that heard its leader within election.ms refuses a vote.
InLease(v) ==
  /\ lead[v] # 0                                           \* @rule raft-prevote-checkquorum.3
  /\ elapsed[v] < E                                        \* @rule raft-prevote-checkquorum.3

\* The log rule: c's log is at least as up to date as v's.
LogOk(c, v) ==
  /\ Last(log[c]) >= Last(log[v])                          \* @rule raft-term-vote.9
  /\ Last(log[c]) = Last(log[v]) => Len(log[c]) >= Len(log[v])   \* @rule raft-term-vote.9

\* v grants c a pre-vote and then its vote.
Grant(c, v) ==
  /\ ~InLease(v)                                           \* @rule raft-prevote-checkquorum.3
  /\ term[v] < term[c] + 1                                 \* @rule raft-term-vote.8
  /\ LogOk(c, v)                                           \* @rule raft-prevote-checkquorum.2

Grants(c) == {v \in Reach(c) : Grant(c, v)}

Wins(c) ==
  /\ Cardinality(Grants(c) \cup {c}) * 2 > N               \* @rule raft-prevote-checkquorum.4

\* Node ticks a copy only while it is up and not quiet.
Ticked(m) ==
  /\ up[m]
  /\ ~quiet[m]                                             \* @rule line:quiet-not-ticked

\* A leader's quorum check falls due at this tick.
Checks(l) ==
  /\ Ticked(l)
  /\ role[l] = "L"
  /\ elapsed[l] + 1 = E                                    \* @rule raft-prevote-checkquorum.6

Quorate(l) ==
  /\ Cardinality(active[l] \cup {l}) * 2 > N               \* @rule raft-prevote-checkquorum.6

\* Entry i of l's log counts toward l's commit under match mt.
Counts(l, mt, i) ==
  /\ log[l][i] = term[l]                                   \* @rule raft-commit.6
  /\ Cardinality({m \in M : mt[m] >= i}) * 2 > N           \* @rule raft-commit.5

\* MUTATE-END

\* The heartbeat answers Node makes for leader l: one from each voter whose
\* pings answered within election.ms; the planted leader makes one from
\* every voter, dead or not.
MadeUp(l) == {v \in M \ {l} : Heard(l, v)}
Answers(l) == IF Made = "dead" THEN M \ {l} ELSE MadeUp(l)
OnWake(l) == IF role[l] = "L" THEN Answers(l) ELSE {}
PlantAll(l) == IF Made = "dead" THEN M \ {l} ELSE {}

Agreed(l, mt) == {i \in 1..Len(log[l]) : Counts(l, mt, i)}
NewCommit(l, mt) == IF Agreed(l, mt) = {} THEN commit[l]
                    ELSE Max2(commit[l], MaxOf(Agreed(l, mt)))

\* The log ends two machines report when their link comes back, both ways.
EndsOn(p) == {Msg("ends", q[1], q[2], Len(log[q[1]]), term[q[1]]) : q \in {r \in p \X p : r[1] # r[2]}}

\* MUTATE-BEGIN

\* An election: c's timer ran out; the pre-vote and the vote are one
\* exchange. It wins with a majority, or stays a pre-candidate. With the
\* fix for a missed QUIET (README, finding 1), a quiet copy asked for a
\* vote wakes; with the fix that holds a wake (finding 2), a leader so
\* woken stays awake for two ticks.
StandWin(c) ==
  /\ up[c]
  /\ ~quiet[c]                                             \* @rule line:quiet-not-ticked
  /\ role[c] # "L"
  /\ elapsed[c] >= E                                       \* @rule raft-term-vote.2
  /\ term[c] < MaxTerm                                     \* env
  /\ Wins(c)                                               \* @rule raft-prevote-checkquorum.4
  /\ term' = [m \in M |-> IF m \in Grants(c) \cup {c} THEN Upd(term[m], term[c] + 1) ELSE term[m]]   \* @rule raft-term-vote.4
  /\ vote' = [m \in M |-> IF m \in Grants(c) \cup {c} THEN Upd(vote[m], c) ELSE vote[m]]   \* @rule raft-term-vote.10
  /\ role' = [m \in M |-> IF m = c THEN "L" ELSE IF m \in Grants(c) THEN Upd(role[m], "F") ELSE role[m]]   \* @rule raft-term-vote.15
  /\ lead' = [m \in M |-> IF m = c THEN c ELSE IF m \in Grants(c) THEN 0 ELSE lead[m]]
  /\ log' = [log EXCEPT ![c] = Append(@, term[c] + 1)]     \* @rule raft-config.3
  /\ match' = [match EXCEPT ![c] = [v \in M |-> IF v = c THEN Len(log[c]) + 1 ELSE 0]]   \* @rule raft-commit.1
  /\ active' = [m \in M |-> IF m = c THEN {}
                            ELSE IF "votewake" \in Fix /\ m \in Reach(c) /\ quiet[m] THEN active[m] \cup Upd({}, OnWake(m))
                            ELSE active[m]]   \* @rule raft-prevote-checkquorum.7
  /\ elapsed' = [m \in M |-> IF m \in Grants(c) \cup {c} THEN Upd(elapsed[m], 0) ELSE elapsed[m]]   \* @rule raft-term-vote.2
  /\ idle' = [idle EXCEPT ![c] = 0]
  /\ quiet' = [m \in M |-> IF "votewake" \in Fix /\ m \in Reach(c) THEN Upd(quiet[m], FALSE) ELSE quiet[m]]   \* @rule line:fix-vote-wakes
  /\ UNCHANGED <<commit, hb, qlead, pend, msgs, worldv>>

StandLose(c) ==
  /\ up[c]
  /\ ~quiet[c]                                             \* @rule line:quiet-not-ticked
  /\ role[c] # "L"
  /\ elapsed[c] >= E                                       \* @rule raft-term-vote.2
  /\ ~Wins(c)                                              \* @rule raft-prevote-checkquorum.4
  /\ role' = [role EXCEPT ![c] = "P"]                      \* @rule raft-prevote-checkquorum.1
  /\ lead' = [lead EXCEPT ![c] = 0]
  /\ elapsed' = [elapsed EXCEPT ![c] = 0]                  \* @rule raft-term-vote.2
  /\ quiet' = [m \in M |-> IF "votewake" \in Fix /\ m \in Reach(c) THEN Upd(quiet[m], FALSE) ELSE quiet[m]]   \* @rule line:fix-vote-wakes
  /\ idle' = [m \in M |-> IF {"votewake", "wakeholds"} \subseteq Fix /\ m \in Reach(c) /\ quiet[m] THEN Upd(idle[m], 0) ELSE idle[m]]   \* @rule line:fix-wake-holds
  /\ active' = [m \in M |-> IF "votewake" \in Fix /\ m \in Reach(c) /\ quiet[m] THEN active[m] \cup Upd({}, OnWake(m)) ELSE active[m]]   \* @rule raft-prevote-checkquorum.7
  /\ UNCHANGED <<term, vote, log, commit, match, hb, qlead, pend, msgs, worldv>>

\* A heartbeat the leader sent at the last tick, and its answer. A copy
\* that follows drops the heartbeats it sent while it led.
Heartbeat(l, f) ==
  /\ <<l, f>> \in hb
  /\ up[l] /\ up[f] /\ Link(l, f)                          \* env
  /\ term[f] <= term[l]                                    \* @rule raft-log.4
  /\ hb' = {h \in hb : h # <<l, f>> /\ h[1] # f}
  /\ term' = [term EXCEPT ![f] = term[l]]                  \* @rule raft-term-vote.14
  /\ vote' = [vote EXCEPT ![f] = IF term[f] < term[l] THEN 0 ELSE @]   \* @rule raft-term-vote.16
  /\ role' = [role EXCEPT ![f] = "F"]                      \* @rule raft-term-vote.17
  /\ lead' = [lead EXCEPT ![f] = l]
  /\ elapsed' = [elapsed EXCEPT ![f] = 0]                  \* @rule raft-term-vote.2
  /\ commit' = [commit EXCEPT ![f] = Max2(@, Min(commit[l], match[l][f]))]   \* @rule raft-commit.7
  /\ active' = [m \in M |-> IF m = l THEN active[l] \cup Upd({}, {f}) ELSE IF m = f THEN {} ELSE active[m]]   \* @rule raft-prevote-checkquorum.5
  /\ match' = [match EXCEPT ![f] = Zeros]                  \* env
  /\ idle' = [idle EXCEPT ![f] = 0]                        \* env
  /\ quiet' = [quiet EXCEPT ![f] = FALSE]                  \* @rule line:leader-frame-wakes
  /\ UNCHANGED <<log, qlead, pend, msgs, worldv>>

\* An append from the leader, and its answer: the follower takes the
\* leader's log. A quiet leader sends one too, to a voter that is behind,
\* when Node steps that voter's made-up answer (HEAL 2.9).
Replicate(l, f) ==
  /\ up[l] /\ up[f] /\ Link(l, f)                          \* env
  /\ role[l] = "L"
  /\ term[f] <= term[l]                                    \* @rule raft-log.4
  /\ match[l][f] < Len(log[l])                             \* @rule raft-log.10
  /\ ~quiet[l] \/ Heard(l, f)                              \* @rule raft-prevote-checkquorum.7
  /\ log' = [log EXCEPT ![f] = log[l]]                     \* @rule raft-log.5
  /\ term' = [term EXCEPT ![f] = term[l]]                  \* @rule raft-term-vote.14
  /\ vote' = [vote EXCEPT ![f] = IF term[f] < term[l] THEN 0 ELSE @]   \* @rule raft-term-vote.16
  /\ role' = [role EXCEPT ![f] = "F"]                      \* @rule raft-term-vote.17
  /\ lead' = [lead EXCEPT ![f] = l]
  /\ elapsed' = [elapsed EXCEPT ![f] = 0]                  \* @rule raft-term-vote.2
  /\ match' = [m \in M |-> IF m = l THEN [match[l] EXCEPT ![f] = Upd(@, Len(log[l]))] ELSE IF m = f THEN Zeros ELSE match[m]]   \* @rule raft-commit.3
  /\ commit' = [m \in M |-> IF m = f THEN Upd(commit[f], Max2(commit[f], commit[l]))
                            ELSE IF m = l THEN Upd(commit[l], NewCommit(l, [match[l] EXCEPT ![f] = Len(log[l])]))
                            ELSE commit[m]]   \* @rule raft-commit.5
  /\ active' = [m \in M |-> IF m = l THEN active[l] \cup Upd({}, {f}) ELSE IF m = f THEN {} ELSE active[m]]   \* @rule raft-prevote-checkquorum.5
  /\ idle' = [idle EXCEPT ![f] = 0]                        \* env
  /\ quiet' = [m \in M |-> IF m = f THEN Upd(quiet[f], FALSE)               \* @rule line:leader-frame-wakes
                          ELSE IF m = l THEN Upd(quiet[l], SendWakes(quiet[l]))   \* @rule line:fix-send-wakes
                          ELSE quiet[m]]
  /\ hb' = {h \in hb : h[1] # f}
  /\ UNCHANGED <<qlead, pend, msgs, worldv>>

\* A frame from the leader meets a higher term: the leader steps down.
Rebuff(l, f) ==
  /\ up[l] /\ up[f] /\ Link(l, f)                          \* env
  /\ role[l] = "L"
  /\ <<l, f>> \in hb \/ (match[l][f] < Len(log[l]) /\ (~quiet[l] \/ Heard(l, f)))   \* @rule line:frame-sent
  /\ term[f] > term[l]                                     \* @rule raft-term-vote.15
  /\ term' = [term EXCEPT ![l] = term[f]]                  \* @rule raft-term-vote.14
  /\ vote' = [vote EXCEPT ![l] = 0]                        \* @rule raft-term-vote.16
  /\ role' = [role EXCEPT ![l] = "F"]                      \* @rule raft-term-vote.15
  /\ lead' = [lead EXCEPT ![l] = 0]
  /\ hb' = {h \in hb : h[1] # l}
  /\ elapsed' = [elapsed EXCEPT ![l] = 0]                  \* @rule raft-term-vote.2
  /\ active' = [active EXCEPT ![l] = {}]                   \* env
  /\ match' = [match EXCEPT ![l] = Zeros]                  \* env
  /\ idle' = [idle EXCEPT ![l] = 0]                        \* env
  /\ UNCHANGED <<log, commit, quiet, qlead, pend, msgs, worldv>>

\* A write is handled: the leader appends it (quiet-groups.5: only awake).
Propose(l) ==
  /\ up[l]
  /\ role[l] = "L"
  /\ ~quiet[l]                                             \* @rule quiet-groups.5
  /\ pend[l] > 0
  /\ log' = [log EXCEPT ![l] = Append(@, term[l])]         \* @rule raft-log.2
  /\ match' = [match EXCEPT ![l][l] = Len(log[l]) + 1]
  /\ pend' = [pend EXCEPT ![l] = @ - 1]
  /\ idle' = [idle EXCEPT ![l] = 0]                        \* @rule quiet-groups.1
  /\ UNCHANGED <<term, vote, commit, role, lead, elapsed, active, hb, quiet, qlead, msgs, worldv>>

\* A write at a follower goes on to the leader it knows (only awake).
Forward(f) ==
  /\ up[f]
  /\ role[f] # "L"
  /\ ~quiet[f]                                             \* @rule quiet-groups.5
  /\ pend[f] > 0
  /\ lead[f] # 0
  /\ up[lead[f]] /\ Link(f, lead[f])                       \* env
  /\ pend' = [pend EXCEPT ![f] = @ - 1, ![lead[f]] = @ + 1]
  /\ UNCHANGED <<raftv, quiet, qlead, idle, msgs, worldv>>

\* quiet-groups.5: a write wakes a quiet copy before it is handled.
WakeWrite(m) ==
  /\ up[m]
  /\ quiet[m]
  /\ pend[m] > 0                                           \* @rule quiet-groups.5
  /\ quiet' = [quiet EXCEPT ![m] = FALSE]                  \* @rule quiet-groups.5
  /\ active' = [active EXCEPT ![m] = @ \cup Upd({}, OnWake(m))]   \* @rule raft-prevote-checkquorum.7
  /\ UNCHANGED <<term, vote, log, commit, role, lead, elapsed, match, hb, qlead, idle, pend, msgs, worldv>>

\* quiet-groups.1 to .3: the leader goes quiet and says "quiet at i".
GoQuiet(l) ==
  /\ up[l]
  /\ role[l] = "L"
  /\ ~quiet[l]
  /\ idle[l] = 2                                           \* @rule quiet-groups.1
  /\ pend[l] = 0                                           \* @rule quiet-groups.1
  /\ commit[l] = Len(log[l])                               \* @rule quiet-groups.1
  /\ \A v \in M \ {l} : Heard(l, v) => match[l][v] >= commit[l]   \* @rule quiet-groups.2
  /\ "leaderwake" \in Fix => Cardinality(MadeUp(l) \cup {l}) * 2 > N   \* @rule line:fix-quiet-needs-majority
  /\ quiet' = [quiet EXCEPT ![l] = TRUE]                   \* @rule quiet-groups.3
  /\ msgs' = msgs \cup UNION {Send(Msg("quiet", l, v, commit[l], term[l])) : v \in M \ {l}}   \* @rule quiet-groups.3
  /\ UNCHANGED <<raftv, qlead, idle, pend, worldv>>

\* quiet-groups.4: a follower told "quiet at i" stops its timer only if it
\* holds i; if it is below i, it asks the leader to wake the group.
HoldQuiet(f, x) ==
  /\ x \in msgs /\ x.k = "quiet" /\ x.d = f /\ up[f]
  /\ <<x.s, f>> \notin hb                                  \* env
  /\ term[f] = x.t                                         \* @rule line:quiet-from-leader
  /\ lead[f] = x.s                                         \* @rule line:quiet-from-leader
  /\ Len(log[f]) >= x.n                                    \* @rule quiet-groups.4
  /\ quiet' = [quiet EXCEPT ![f] = TRUE]                   \* @rule quiet-groups.4
  /\ elapsed' = [elapsed EXCEPT ![f] = ZeroOnQuiet(@)]     \* @rule line:fix-quiet-count-zero
  /\ qlead' = [qlead EXCEPT ![f] = x.s]
  /\ msgs' = msgs \ {x}
  /\ UNCHANGED <<term, vote, log, commit, role, lead, active, match, hb, idle, pend, worldv>>

AskWake(f, x) ==
  /\ x \in msgs /\ x.k = "quiet" /\ x.d = f /\ up[f]
  /\ <<x.s, f>> \notin hb                                  \* env
  /\ term[f] = x.t                                         \* @rule line:quiet-from-leader
  /\ lead[f] = x.s                                         \* @rule line:quiet-from-leader
  /\ Len(log[f]) < x.n                                     \* @rule quiet-groups.4
  /\ msgs' = (msgs \ {x}) \cup Send(Msg("wake", f, x.s, 0, term[f]))   \* @rule quiet-groups.4
  /\ UNCHANGED <<raftv, quiet, qlead, idle, pend, worldv>>

DropQuiet(f, x) ==
  /\ x \in msgs /\ x.k = "quiet" /\ x.d = f /\ up[f]
  /\ <<x.s, f>> \notin hb                                  \* env
  /\ term[f] # x.t \/ lead[f] # x.s                        \* @rule line:quiet-from-leader
  /\ msgs' = msgs \ {x}
  /\ UNCHANGED <<raftv, quiet, qlead, idle, pend, worldv>>

\* The leader, asked to wake, wakes the group.
GetWake(l, x) ==
  /\ x \in msgs /\ x.k = "wake" /\ x.d = l /\ up[l]
  /\ role[l] = "L"
  /\ quiet' = [quiet EXCEPT ![l] = FALSE]                  \* @rule quiet-groups.4
  /\ active' = [active EXCEPT ![l] = @ \cup Upd({}, OnWake(l))]   \* @rule raft-prevote-checkquorum.7
  /\ idle' = [idle EXCEPT ![l] = IF "wakeholds" \in Fix THEN Upd(@, 0) ELSE @]   \* @rule line:fix-wake-holds
  /\ msgs' = msgs \ {x}
  /\ UNCHANGED <<term, vote, log, commit, role, lead, elapsed, match, hb, qlead, pend, worldv>>

DropWake(l, x) ==
  /\ x \in msgs /\ x.k = "wake" /\ x.d = l /\ up[l]
  /\ role[l] # "L"
  /\ msgs' = msgs \ {x}
  /\ UNCHANGED <<raftv, quiet, qlead, idle, pend, worldv>>

\* quiet-groups.6: a quiet follower whose link to the leader has been
\* silent for election.ms wakes the group and may stand.
WakeSilent(f) ==
  /\ up[f]
  /\ quiet[f]
  /\ role[f] # "L"
  /\ qlead[f] \in M                                        \* env
  /\ PingAge(f, qlead[f]) >= E                             \* @rule quiet-groups.6
  /\ quiet' = [quiet EXCEPT ![f] = FALSE]                  \* @rule quiet-groups.6
  /\ msgs' = msgs \cup Send(Msg("wake", f, qlead[f], 0, term[f]))   \* @rule quiet-groups.6
  /\ UNCHANGED <<raftv, qlead, idle, pend, worldv>>

\* quiet-groups.7: a leader told by a returning link that a follower is
\* behind wakes the group.
EndsWake(l, x) ==
  /\ x \in msgs /\ x.k = "ends" /\ x.d = l /\ up[l]
  /\ role[l] = "L"
  /\ x.n < Len(log[l])                                     \* @rule quiet-groups.7
  /\ quiet' = [quiet EXCEPT ![l] = FALSE]                  \* @rule quiet-groups.7
  /\ active' = [active EXCEPT ![l] = @ \cup Upd({}, OnWake(l))]   \* @rule raft-prevote-checkquorum.7
  /\ idle' = [idle EXCEPT ![l] = IF "wakeholds" \in Fix THEN Upd(@, 0) ELSE @]   \* @rule line:fix-wake-holds
  /\ msgs' = msgs \ {x}
  /\ UNCHANGED <<term, vote, log, commit, role, lead, elapsed, match, hb, qlead, pend, worldv>>

EndsKeep(l, x) ==
  /\ x \in msgs /\ x.k = "ends" /\ x.d = l /\ up[l]
  /\ role[l] # "L" \/ x.n >= Len(log[l])                   \* @rule quiet-groups.7
  /\ msgs' = msgs \ {x}
  /\ UNCHANGED <<raftv, quiet, qlead, idle, pend, worldv>>

\* The fix for a deaf quiet leader (README, finding 3): a quiet leader that
\* has heard no majority's pings for election.ms wakes, so Raft's own
\* quorum check runs again.
WakeDeaf(l) ==
  /\ "leaderwake" \in Fix                                  \* env
  /\ up[l]
  /\ quiet[l]
  /\ role[l] = "L"
  /\ ~(Cardinality(MadeUp(l) \cup {l}) * 2 > N)           \* @rule line:fix-leader-wakes
  /\ quiet' = [quiet EXCEPT ![l] = FALSE]                  \* @rule line:fix-leader-wakes
  /\ idle' = [idle EXCEPT ![l] = IF "wakeholds" \in Fix THEN Upd(@, 0) ELSE @]   \* @rule line:fix-wake-holds
  /\ UNCHANGED <<raftv, qlead, pend, msgs, worldv>>

\* MUTATE-END

\* A step that must come before the next tick: a frame due, a heartbeat on
\* a live link, a timer at its end, and Node's own steps at a tick.
Due ==
  \/ \E x \in msgs : x.age >= Late
  \/ \E h \in hb : up[h[1]] /\ up[h[2]] /\ Link(h[1], h[2])
  \/ \E c \in M : elapsed[c] = 2 * E - 1 /\ (ENABLED StandWin(c) \/ ENABLED StandLose(c))
  \/ \E l \in M : \/ ENABLED GoQuiet(l)
                  \/ ENABLED WakeSilent(l)
                  \/ ENABLED WakeDeaf(l)
                  \/ ENABLED WakeWrite(l)
                  \/ ENABLED Propose(l)
                  \/ ENABLED Forward(l)
  \/ \E l \in M : \E f \in M \ {l} : ENABLED Replicate(l, f) \/ ENABLED Rebuff(l, f)

\* A copy that leads after this tick: a leader that does not step down.
Leads(m) == role[m] = "L" /\ ~(Checks(m) /\ ~Quorate(m))

\* MUTATE-BEGIN

\* One tick: Node ticks each copy that is up and awake. A follower's timer
\* moves; a leader's moves, its quorum check runs at E, and it sends a
\* heartbeat to each voter. A quiet leader is not ticked; while it is quiet,
\* Node steps its made-up answers (raft-prevote-checkquorum.7).
Tick ==
  /\ ~Due                                                  \* env
  /\ elapsed' = [m \in M |-> IF ~Ticked(m) THEN elapsed[m]
                             ELSE IF role[m] = "L" THEN (IF Checks(m) THEN 0 ELSE elapsed[m] + 1)
                             ELSE Min(elapsed[m] + 1, 2 * E - 1)]
  /\ role' = [m \in M |-> IF Checks(m) /\ ~Quorate(m) THEN Upd(role[m], "F") ELSE role[m]]   \* @rule raft-prevote-checkquorum.6
  /\ lead' = [m \in M |-> IF Checks(m) /\ ~Quorate(m) THEN 0 ELSE lead[m]]
  /\ active' = [m \in M |->
        IF Ticked(m) /\ role[m] = "L"
          THEN (IF Checks(m) THEN Upd(active[m], {}) ELSE active[m]) \cup PlantAll(m)   \* @rule raft-prevote-checkquorum.5
        ELSE IF up[m] /\ quiet[m] /\ role[m] = "L"
          THEN active[m] \cup Upd({}, Answers(m))          \* @rule raft-prevote-checkquorum.7
        ELSE active[m]]
  /\ hb' = {h \in M \X M : h[1] # h[2] /\ Ticked(h[1]) /\ Leads(h[1]) /\ up[h[2]] /\ Link(h[1], h[2])}   \* @rule line:heartbeat-each-tick
  /\ idle' = [m \in M |-> IF Ticked(m) /\ Leads(m) THEN Upd(idle[m], Min(idle[m] + 1, 2))
                          ELSE IF ~Leads(m) THEN 0 ELSE idle[m]]   \* @rule quiet-groups.1
  /\ match' = [m \in M |-> IF Leads(m) THEN match[m] ELSE Zeros]   \* env
  /\ ping' = [p \in Pairs |-> IF link[p] /\ \A x \in p : up[x] THEN 0 ELSE Min(ping[p] + 1, E)]   \* env
  /\ msgs' = {[x EXCEPT !.age = x.age + 1] : x \in msgs}   \* env
  /\ UNCHANGED <<term, vote, log, commit, quiet, qlead, pend, up, link, crashes, cuts, isos, writes>>

\* A machine restarts with its disk (Crash already put its memory back to
\* a boot's: a follower with no leader, not quiet). Its links come back,
\* so each side reports its log ends (quiet-groups.7).
Restart(m) ==
  /\ ~up[m]                                                \* env
  /\ up' = [up EXCEPT ![m] = TRUE]                         \* env
  /\ msgs' = msgs \cup UNION {EndsOn({m, v}) : v \in {u \in M \ {m} : up[u] /\ Link(m, u)}}   \* @rule quiet-groups.7
  /\ UNCHANGED <<raftv, quiet, qlead, idle, pend, ping, link, crashes, cuts, isos, writes>>

\* A cut link comes back: each side reports its log ends (quiet-groups.7).
Restore(p) ==
  /\ ~link[p]                                              \* env
  /\ link' = [link EXCEPT ![p] = TRUE]                     \* env
  /\ msgs' = msgs \cup (IF \A x \in p : up[x] THEN EndsOn(p) ELSE {})   \* @rule quiet-groups.7
  /\ UNCHANGED <<raftv, quiet, qlead, idle, pend, up, ping, crashes, cuts, isos, writes>>

\* MUTATE-END

\* The world's own steps.
\* A crash keeps the disk (term, vote, log, commit) and loses the rest;
\* the memory is put back to what a boot makes (a follower with no
\* leader, not quiet), so a down machine has one state.
Crash(m) ==
  /\ up[m]
  /\ crashes < MaxCrash
  /\ up' = [up EXCEPT ![m] = FALSE]
  /\ crashes' = crashes + 1
  /\ role' = [role EXCEPT ![m] = "F"]
  /\ lead' = [lead EXCEPT ![m] = 0]
  /\ elapsed' = [elapsed EXCEPT ![m] = 0]
  /\ active' = [active EXCEPT ![m] = {}]
  /\ match' = [match EXCEPT ![m] = Zeros]
  /\ quiet' = [quiet EXCEPT ![m] = FALSE]
  /\ qlead' = [qlead EXCEPT ![m] = 0]
  /\ idle' = [idle EXCEPT ![m] = 0]
  /\ msgs' = {x \in msgs : x.s # m /\ x.d # m}
  /\ hb' = {h \in hb : h[1] # m /\ h[2] # m}
  /\ pend' = [pend EXCEPT ![m] = 0]
  /\ UNCHANGED <<term, vote, log, commit, link, ping, cuts, isos, writes>>

Cut(p) ==
  /\ link[p]
  /\ cuts < MaxCut
  /\ link' = [link EXCEPT ![p] = FALSE]
  /\ cuts' = cuts + 1
  /\ msgs' = {x \in msgs : {x.s, x.d} # p}
  /\ hb' = {h \in hb : {h[1], h[2]} # p}
  /\ UNCHANGED <<term, vote, log, commit, role, lead, elapsed, active, match,
                 quiet, qlead, idle, pend, up, ping, crashes, isos, writes>>

\* Every link of one machine is cut at once; each comes back alone.
Isolate(m) ==
  /\ \E p \in Pairs : m \in p /\ link[p]
  /\ isos < MaxIso
  /\ link' = [p \in Pairs |-> IF m \in p THEN FALSE ELSE link[p]]
  /\ isos' = isos + 1
  /\ msgs' = {x \in msgs : x.s # m /\ x.d # m}
  /\ hb' = {h \in hb : h[1] # m /\ h[2] # m}
  /\ UNCHANGED <<term, vote, log, commit, role, lead, elapsed, active, match,
                 quiet, qlead, idle, pend, up, ping, crashes, cuts, writes>>

Arrive(m) ==
  /\ up[m]
  /\ writes < MaxWrites
  /\ writes' = writes + 1
  /\ pend' = [pend EXCEPT ![m] = @ + 1]
  /\ UNCHANGED <<raftv, quiet, qlead, idle, msgs, up, link, ping, crashes, cuts, isos>>

Init ==
  /\ up = [m \in M |-> TRUE]
  /\ link = [p \in Pairs |-> TRUE]
  /\ term = [m \in M |-> 1]
  /\ vote = [m \in M |-> 1]
  /\ log = [m \in M |-> <<1>>]
  /\ commit = [m \in M |-> 1]
  /\ role = [m \in M |-> IF m = 1 THEN "L" ELSE "F"]
  /\ lead = [m \in M |-> 1]
  /\ elapsed = [m \in M |-> 0]
  /\ active = [m \in M |-> IF m = 1 THEN {2, 3} ELSE {}]
  /\ match = [m \in M |-> IF m = 1 THEN [v \in M |-> 1] ELSE Zeros]
  /\ hb = {}
  /\ quiet = [m \in M |-> FALSE]
  /\ qlead = [m \in M |-> 0]
  /\ idle = [m \in M |-> 0]
  /\ pend = [m \in M |-> 0]
  /\ msgs = {}
  /\ ping = [p \in Pairs |-> 0]
  /\ crashes = 0
  /\ cuts = 0
  /\ isos = 0
  /\ writes = 0
  /\ calm = 0
  /\ still = 0
  /\ deaf = [m \in M |-> 0]
  /\ head = 0
  /\ burst = 0
  /\ seen = [allq |-> FALSE, wrote |-> FALSE, qcrash |-> FALSE, detect |-> FALSE,
             lagf |-> 0, lagi |-> 0, caught |-> FALSE, asked |-> FALSE]

(***************************************************************************)
(* What the properties read, kept beside each step.                        *)
(***************************************************************************)
CutOff(m) == role[m] = "L" /\ up[m] /\ Reach(m) = {}

\* Headless: two machines are up and linked, no leader that is up
\* reaches a majority, and a term is left to elect in.
Headless ==
  /\ \E a, b \in M : a # b /\ up[a] /\ up[b] /\ Link(a, b)
  /\ ~\E l \in M : role[l] = "L" /\ up[l] /\ Reach(l) # {}
  /\ \A m \in M : term[m] < MaxTerm

\* The group has settled: every machine and link up with its pings
\* answered, no frame in flight, one leader holding its log committed,
\* every copy holding that log, every copy quiet, nothing waiting. (A
\* follower's commit index may lag: README, what the model found.)
Done ==
  /\ \A m \in M : up[m]
  /\ \A p \in Pairs : link[p] /\ ping[p] = 0
  /\ msgs = {} /\ hb = {}
  /\ \E l \in M :
       /\ role[l] = "L"
       /\ commit[l] = Len(log[l])
       /\ \A m \in M : log[m] = log[l] /\ quiet[m] /\ pend[m] = 0
       /\ \A m \in M \ {l} : role[m] = "F" /\ term[m] = term[l]


\* The history the reach bounds read (Track); kept still otherwise.
QuietLeaders == {l \in M : role[l] = "L" /\ quiet[l]}
\* Followers whose link to a quiet leader comes back (by a link or a
\* restart) while they are below its quiet index.
BackBehind ==
  {f \in M : \E l \in QuietLeaders \ {f} :
     /\ up'[l] /\ up'[f] /\ link'[{l, f}]
     /\ ~(up[f] /\ link[{l, f}])
     /\ Len(log[f]) < commit[l]}
SeenNext ==
  IF ~Track THEN seen
  ELSE LET allq == seen.allq \/ \A m \in M : quiet'[m]
           wrote == seen.wrote \/ (seen.allq /\ \E m \in M : role[m] = "L" /\ up'[m] /\ pend'[m] < pend[m])
           qcrash == seen.qcrash \/ \E l \in M : up[l] /\ ~up'[l] /\ role[l] = "L" /\ quiet[l]
           detect == seen.detect \/ (seen.qcrash /\ (\E m \in M : role'[m] = "L" /\ role[m] # "L")
                                    /\ ~\A x \in M : up'[x])
           newlag == seen.lagf = 0 /\ BackBehind # {}
           lagf == IF newlag THEN CHOOSE f \in BackBehind : TRUE ELSE seen.lagf
           lagi == IF newlag THEN MaxOf({commit[l] : l \in QuietLeaders}) ELSE seen.lagi
           caught == seen.caught \/ (lagf # 0 /\ Len(log'[lagf]) >= lagi)
           asked == seen.asked \/ ((\E x \in msgs \ msgs' : x.k = "quiet")
                                   /\ (\E y \in msgs' \ msgs : y.k = "wake"))
       IN [allq |-> allq, wrote |-> wrote, qcrash |-> qcrash, detect |-> detect,
           lagf |-> lagf, lagi |-> lagi, caught |-> caught, asked |-> asked]

\* calm counts ticks since the last fault (a crash, a restart, a cut, a
\* link back), still since the last write; each stops at CalmCap, and goes
\* to CalmCap once the group has settled (Done), so a settled group that
\* leaves Done with no fault and no write breaks NoStuck.
AfterTick ==
  /\ calm' = IF Done' THEN CalmCap ELSE Min(calm + 1, CalmCap)
  /\ still' = IF Done' THEN CalmCap ELSE Min(still + 1, CalmCap)
  /\ deaf' = [m \in M |-> IF CutOff(m)' THEN Min(deaf[m] + 1, DeafBound + 1) ELSE 0]
  /\ head' = IF Headless' THEN Min(head + 1, HeadBound + 1) ELSE 0
  /\ burst' = 0
  /\ seen' = SeenNext

AfterStep ==
  /\ calm' = IF Done' THEN CalmCap ELSE IF up' # up \/ link' # link THEN 0 ELSE calm
  /\ still' = IF Done' THEN CalmCap ELSE IF writes' # writes THEN 0 ELSE still
  /\ deaf' = [m \in M |-> IF CutOff(m)' THEN deaf[m] ELSE 0]
  /\ head' = IF Headless' THEN head ELSE 0
  /\ burst' = Min(burst + 1, BurstCap + 1)
  /\ seen' = SeenNext

Step ==
  \/ \E c \in M : StandWin(c) \/ StandLose(c)
  \/ \E l \in M : \E f \in M \ {l} : Heartbeat(l, f) \/ Replicate(l, f) \/ Rebuff(l, f)
  \/ \E m \in M : Propose(m) \/ Forward(m) \/ WakeWrite(m) \/ GoQuiet(m)
                  \/ WakeSilent(m) \/ WakeDeaf(m)
  \/ \E m \in M, x \in msgs : HoldQuiet(m, x) \/ AskWake(m, x) \/ DropQuiet(m, x)
                              \/ GetWake(m, x) \/ DropWake(m, x)
                              \/ EndsWake(m, x) \/ EndsKeep(m, x)
  \/ \E m \in M : Restart(m) \/ Crash(m) \/ Arrive(m) \/ Isolate(m)
  \/ \E p \in Pairs : Restore(p) \/ Cut(p)

Next ==
  \/ Tick /\ AfterTick
  \/ Step /\ AfterStep

Spec == Init /\ [][Next]_vars

(***************************************************************************)
(* The properties.                                                         *)
(***************************************************************************)
TypeOK ==
  /\ \A m \in M : commit[m] <= Len(log[m])
  /\ \A m \in M : elapsed[m] \in 0..(2 * E - 1)

\* At most one leader a term.
OneLeader == \A a, b \in M : role[a] = "L" /\ role[b] = "L" /\ term[a] = term[b] => a = b

\* No committed entry is lost: committed parts agree, and none is undone.
Agree == \A a, b \in M : \A i \in 1..Min(commit[a], commit[b]) :
           i <= Len(log[a]) /\ i <= Len(log[b]) => log[a][i] = log[b][i]
KeepCommitted == [][\A m \in M : commit'[m] >= commit[m]
                        /\ Prefix(log'[m], commit[m]) = Prefix(log[m], commit[m])]_vars

\* No follower stands while its leader is up and known to every copy,
\* and every link and machine has been up for StandCalm ticks, quiet or
\* not.
Settled ==
  /\ \A m \in M : up[m]
  /\ \A p \in Pairs : link[p]
  /\ calm >= StandCalm
  /\ \E l \in M : role[l] = "L" /\ \A m \in M \ {l} : lead[m] = l /\ term[m] = term[l]
Stood(c) ==
  /\ role'[c] \in {"P", "L"}
  /\ \/ role[c] = "F"
     \/ role[c] = "P" /\ elapsed'[c] = 0 /\ elapsed[c] # 0
NoFalseElection == [][Settled => \A c \in M : ~Stood(c)]_vars

\* A leader cut off from every voter steps down within DeafBound ticks.
NoDeafLeader == \A m \in M : deaf[m] <= DeafBound

\* Two machines that are up and linked have a leader within HeadBound
\* ticks of losing one, quiet or not (the bounded form of Detects).
Elects == head <= HeadBound

\* A write leaves a copy's queue only while that copy is awake.
WakeBeforeJudge == [][\A m \in M : pend'[m] < pend[m] /\ up'[m] => ~quiet[m]]_vars

\* With every machine and link up, no fault for CalmCap ticks and no write
\* for as long, the group has settled: one leader, every copy holding its
\* log and commit, every copy quiet. (Room: a term is left to elect in.)
Room ==
  \/ \A m \in M : term[m] < MaxTerm
  \/ \E l \in M : role[l] = "L" /\ \A m \in M : term[m] <= term[l]
NoStuck ==
  (/\ \A m \in M : up[m]
   /\ \A p \in Pairs : link[p]
   /\ calm = CalmCap
   /\ still = CalmCap
   /\ Room) => Done

\* Time moves: no run of steps without a tick passes BurstCap.
TimeGoes == burst <= BurstCap

(***************************************************************************)
(* Reach checks: each says a goal is never reached; TLC must break it.     *)
(***************************************************************************)
NotAllQuiet == ~\A m \in M : quiet[m]
NotWroteAfterQuiet == ~seen.wrote
NotDetected == ~seen.detect
NotCaughtUp == ~seen.caught
NotAsked == ~seen.asked
=============================================================================
