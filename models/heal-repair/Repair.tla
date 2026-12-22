------------------------------ MODULE Repair ------------------------------
(***************************************************************************)
(* A bad batch, and repair from a peer: spec/HEAL.md 2.12 and 5.2 item 7   *)
(* (`par` on batches, LAYERS 1.6 on the design branch; E-37 there).        *)
(*                                                                         *)
(* One group, three voters (a fourth machine is a spare that healing may  *)
(* add). Each copy keeps its log in the one journal of its process: an     *)
(* entry row has a head (its group, index and term, under the head's own   *)
(* checksum) and, for a batch, the batch under the batch's checksum        *)
(* (SHAPES 5.3, 6.3). A row may go bad on disk: its batch ("body") or its  *)
(* head ("head"). Boot reads every row again:                              *)
(*   - a bad row at the very end of the journal is cut as a torn end       *)
(*     (journal.5, slice 1);                                               *)
(*   - a row whose head does not read, with a row after it, taints the     *)
(*     group, and the process stops (journal.16, slice 1);                 *)
(*   - a batch whose checksum fails below the tail is marked bad, in the   *)
(*     group's bad file, flushed (disk-incarnation.1).                     *)
(* A copy with a bad batch grants no vote and does not stand (par-repair.1 *)
(* and .2). It asks a peer (REPAIR); a peer whose commit covers the batch  *)
(* and whose own copy is good answers with the batch (REPAIRED; .3, .4);  *)
(* the copy checks the batch's checksum before it keeps it (.5), writes   *)
(* it, and clears the mark only once the write is flushed (.6). REPAIR and *)
(* REPAIRED may be lost, late, doubled or damaged on the way.              *)
(*                                                                         *)
(* Raft is cut down (README, "The world"): one leader at a time, elected   *)
(* in one step by a majority of the voters; the leader sends a follower    *)
(* what it lacks in one step; the commit is the leader's.                  *)
(*                                                                         *)
(* A whole-box power cut (Power) stops every machine at once; each may    *)
(* lose the rows no flush covered and come back with its last row torn.   *)
(* Then a row counts toward a commit only once a flush covers it (fl).    *)
(*                                                                         *)
(* Lines marked "@rule <id>" hold a ledger rule; "line:" names a line     *)
(* that is part of how a rule is carried out. Fix names the changes a     *)
(* variant turns on (README, "What the model found").                     *)
(***************************************************************************)
EXTENDS Naturals, Sequences, FiniteSets

CONSTANTS
  Fix,        \* the changes on: "end", "term", "step", "known"
  N,          \* machines 1..N: 1..3 the voters at the start, 4 a spare
  Spare,      \* the spare healing may add (0: none)
  Vals,       \* the client's batches, each a number
  DmgOn,      \* the machines whose disks may go bad
  Kinds,      \* what may go bad: "body" (a batch), "head" (a row's head)
  MaxDmg,     \* bad rows, in all
  SameRow,    \* TRUE: a second bad row is the same index on another copy
  CrashSet,   \* the machines that may crash
  Back,       \* the machines that come back after a crash
  MaxCrash,   \* crashes, in all
  MaxLose,    \* REPAIR or REPAIRED messages lost, in all
  MaxGarble,  \* REPAIRED messages damaged on the way, in all
  RB,         \* TRUE: a read-back finds a bad batch while the copy runs
  Other,      \* TRUE: other groups' rows land in the same journal
  Track,      \* TRUE: keep the reach checks' ghosts
  MaxTerm,    \* the highest term an election may reach
  MaxNet,     \* the most REPAIR and REPAIRED messages in flight after an ask
  Power,      \* whole-box power cuts, in all (0: none)
  Torn,       \* what a torn row has bad: a subset of {"body", "head"}
  RotEnd      \* TRUE: a row goes bad only at the end of a stopped copy's
              \*   journal, after a power cut, and only if a flush covered it

M == 1..N
Voters0 == 1..3
\* Raft's own empty entry has no batch: value 0.
NoB == [t |-> 0, v |-> 0, ok |-> FALSE]
Garbage == 99

Max(S) == CHOOSE x \in S : \A y \in S : y <= x
SetMin(S) == CHOOSE x \in S : \A y \in S : x <= y
Min(a, b) == IF a < b THEN a ELSE b

VARIABLES
  up,        \* up[i]: i runs
  gone,      \* gone[i]: i stopped for good, its group tainted (journal.16)
  term,      \* term[i]: i's term (its hard state rows; never goes bad here)
  lead,      \* lead[i]: i leads its term
  log,       \* log[i]: the entries on i's disk, each [t |-> term, v |-> batch]
  cmt,       \* cmt[i]: i's commit index (its hard state rows)
  after,     \* after[i]: a row follows i's last entry row in its journal
  db,        \* db[i]: indexes whose batch is bad on i's disk
  dh,        \* dh[i]: indexes whose row head is bad on i's disk
  nb,        \* nb[i]: indexes i read bad and holds no good bytes of, in memory
  mark,      \* mark[i]: the bad marks i holds (disk-incarnation.1)
  mf,        \* mf[i]: the group's bad file on i's disk, flushed
  uns,       \* uns[i]: with "end", the index of a bad end boot cut (0: none),
             \*   in the bad file too
  pend,      \* pend[i]: repaired batches written and not yet flushed, <<k, b>>
  done,      \* done[i]: indexes whose repaired batch was kept
  net,       \* REPAIR ("Q") and REPAIRED ("A") messages; a message stays
             \*   until it is lost or dropped, so it may come late or twice
  cfg,       \* the voters
  lrn,       \* the learners healing has added
  out,       \* the voter healing is replacing (0: none)
  ndmg, ncrash, nlose, ngarble,
  clog,      \* ghosts: the longest committed log;
  lost,      \*   a commit that does not extend it;
  ways,      \*   what happened, for the reach checks;
  cw,        \*   cw[i]: i crashed with a repaired batch not yet flushed
  fl,        \* fl[i]: how much of log[i] a flush covers (with Power only)
  tear,      \* tear[i]: a power cut stopped i with rows no flush covered
  npow       \* power cuts so far

netv == <<up, gone, ndmg, ncrash, nlose, ngarble>>
raftv == <<term, lead, log, cmt, after>>
diskv == <<db, dh, nb>>
parv == <<mark, mf, uns, pend, done, net>>
cfgv == <<cfg, lrn, out>>
ghostv == <<clog, lost, ways, cw>>
pwv == <<fl, tear, npow>>
vars == <<netv, raftv, diskv, parv, cfgv, ghostv, pwv>>

Upd(old, new) == new

LastTerm(i) == IF log[i] = <<>> THEN 0 ELSE log[i][Len(log[i])].t
Maj(S) == 2 * Cardinality(S \cap cfg) > Cardinality(cfg)
HasLeader == \E l \in M : lead[l] /\ up[l]
\* Raft's vote: c's log is at least as up to date as q's.
UpToDate(c, q) ==
  \/ LastTerm(c) > LastTerm(q)
  \/ LastTerm(c) = LastTerm(q) /\ Len(log[c]) >= Len(log[q])
\* Every voter that is up hears a candidate's ask and takes its term,
\* whether it votes or not (Raft), and writes it in a row.
Hears == {q \in cfg : up[q]}
NewTerm == 1 + Max({term[q] : q \in Hears})
PendAt(i, k) == {p \in pend[i] : p[1] = k}
\* What i reads at index k: a repaired batch it kept and has not flushed
\* yet, else its own entry; ok is FALSE when it holds no good bytes there.
Read(i, k) ==
  IF PendAt(i, k) # {} THEN (CHOOSE p \in PendAt(i, k) : TRUE)[2]
  ELSE [t |-> log[i][k].t, v |-> log[i][k].v, ok |-> k \notin nb[i]]
\* What i sends in a REPAIRED: the batch as its disk holds it (a repaired
\* batch not yet flushed, from memory); a peer whose disk went bad there,
\* unread, sends the bad bytes.
Serve(i, k) ==
  IF PendAt(i, k) # {} THEN (CHOOSE p \in PendAt(i, k) : TRUE)[2]
  ELSE [t |-> log[i][k].t, v |-> log[i][k].v, ok |-> k \notin nb[i] \cup db[i]]
Entry(b) == [t |-> b.t, v |-> b.v]

\* Boot's read of i's journal (slice 1's, SHELL 2.5): a bad row at the very
\* end is cut as torn (journal.5); a row whose head does not read, with a
\* row after it, taints (journal.16).
EndBad(i) ==
  /\ log[i] # <<>>
  /\ ~after[i]
  /\ Len(log[i]) \in db[i] \cup dh[i]
\* How much of i's log a flush covers. Only a power cut tells it from the
\* log: with Power = 0 every row counts as flushed when it is written.
Flushed(i) == IF Power > 0 THEN fl[i] ELSE Len(log[i])
\* With "flushed": the bad end row lies past the flushed length's mark, so
\* no flush covered it. It is a torn row, and journal.5's cut is safe.
TornEnd(i) == "flushed" \in Fix /\ EndBad(i) /\ Len(log[i]) > Flushed(i)
\* With "head": the bad end row's head reads and only its batch is bad, so
\* boot keeps the row's index and term and marks its batch, as below the
\* tail. A torn row past the flushed mark is still cut.
HeadEnd(i) == "head" \in Fix /\ EndBad(i) /\ Len(log[i]) \notin dh[i] /\ ~TornEnd(i)
Kept(i) == IF EndBad(i) /\ ~HeadEnd(i) THEN Len(log[i]) - 1 ELSE Len(log[i])
\* With "end": boot's cut of a bad end marks the copy unsure (finding F1),
\* but not a torn row it can tell (with "flushed"), nor a row it keeps.
Unsure(i) == "end" \in Fix /\ EndBad(i) /\ ~HeadEnd(i) /\ ~TornEnd(i)
Taints(i) == \E k \in dh[i] : k < Len(log[i]) \/ after[i]
\* The batches boot finds bad below the tail.
Below(i) == {k \in db[i] : k <= Kept(i)}
\* Those, with the marks the group's bad file holds.
BootMarks(i) == Below(i) \cup {k \in mf[i] : k <= Kept(i)}

\* What leader l sends: its log up to the first entry it holds no good
\* bytes of (a batch it cannot read does not pass a follower's check).
Upto(l) == SetMin({Len(log[l])} \cup {k - 1 : k \in nb[l]})
Sent(l) == [x \in 1..Upto(l) |-> Entry(Read(l, x))]
\* Raft's append: the first index where f's log and what l sends differ by
\* term; f keeps what matches, and takes the rest. No cut: f is longer.
Dv(l, f) ==
  SetMin({x \in 1..Min(Len(log[f]), Upto(l)) : log[f][x].t # Sent(l)[x].t}
         \cup {Min(Len(log[f]), Upto(l)) + 1})
Cut(l, f) == IF Dv(l, f) <= Upto(l) THEN Dv(l, f) ELSE Len(log[f]) + 1
NewLog(l, f) ==
  IF Dv(l, f) <= Upto(l)
  THEN SubSeq(log[f], 1, Dv(l, f) - 1) \o SubSeq(Sent(l), Dv(l, f), Upto(l))
  ELSE log[f]
NewCmt(l, f) == Max({cmt[f], Min(cmt[l], Upto(l))})
Below0(S, c) == {k \in S : k < c}
\* With "swap": every voter runs and has told the others its kept log's
\* end and, if unsure, its cut point (the index of the row boot cut); c's
\* log is as up to date as each kept log and reaches each cut point. Then
\* an unsure copy may vote for c. (An unsure copy never stands: its own
\* cut point lies past its log.)
Swap(c) == "swap" \in Fix /\ \A j \in cfg : up[j] /\ UpToDate(c, j) /\ Len(log[c]) >= uns[j]

\* A REPAIR names the index and the term the asker's row head holds.
TermAt(i, k) == IF k \in 1..Len(log[i]) THEN log[i][k].t ELSE 0
Req(f, p, k) == [ty |-> "Q", fr |-> f, to |-> p, k |-> k,
                 b |-> [t |-> TermAt(f, k), v |-> 0, ok |-> FALSE]]
\* f's REPAIR for k to the group's other copies, but those stopped for good.
Asks(f, k) == {Req(f, p, k) : p \in {q \in (cfg \cup lrn) \ {f} : ~gone[q]}}
Rep(p, f, k, b) == [ty |-> "A", fr |-> p, to |-> f, k |-> k, b |-> b]
Note(w) == IF Track THEN ways \cup {w} ELSE ways

\* MUTATE-BEGIN

\* Boot (a restart). Slice 1's read is the frame: the torn end cut, the
\* taint (Stop, below). disk-incarnation.1: a batch whose checksum fails
\* below the tail is marked bad, with the marks of the group's bad file,
\* and the bad file is written again, flushed. With "end": a bad end that
\* boot cut is marked too (README, finding F1).
Restart(i) ==
  /\ ~up[i]                                                     \* env
  /\ ~gone[i]                                                   \* env
  /\ i \in Back                                                 \* env
  /\ ~Taints(i)                                                 \* env
  /\ ~tear[i]                                                   \* env
  /\ up' = [up EXCEPT ![i] = TRUE]                              \* env
  /\ log' = [log EXCEPT ![i] = SubSeq(@, 1, Kept(i))]           \* env
  /\ db' = [db EXCEPT ![i] = {k \in @ : k <= Kept(i)}]          \* env
  /\ dh' = [dh EXCEPT ![i] = {k \in @ : k <= Kept(i)}]          \* env
  /\ after' = [after EXCEPT ![i] = @ /\ ~EndBad(i)]             \* env
  /\ nb' = [nb EXCEPT ![i] = Below(i)]                          \* env
  /\ mark' = [mark EXCEPT ![i] = BootMarks(i)]                 \* @rule disk-incarnation.1
  /\ mf' = [mf EXCEPT ![i] = Below(i) \cup {k \in @ : k <= Kept(i)}]           \* @rule disk-incarnation.1 bad-file
  /\ uns' = [uns EXCEPT ![i] = IF Unsure(i) THEN Len(log[i]) ELSE @]   \* @rule line:end-mark
  /\ fl' = [fl EXCEPT ![i] = IF Power > 0 THEN Kept(i) ELSE @]  \* env
  /\ ways' = IF Track /\ EndBad(i) /\ ~HeadEnd(i) THEN ways \cup {"cut"} \cup (IF Len(log[i]) > Flushed(i) THEN {"torn"} ELSE {})   \* env
             ELSE IF Track /\ cw[i] /\ BootMarks(i) # {} THEN ways \cup {"crashkept"}
             ELSE ways
  /\ UNCHANGED <<gone, ndmg, ncrash, nlose, ngarble, term, lead, cmt, pend, done, net,
                 cfgv, clog, lost, cw, tear, npow>>

\* disk-incarnation.1: a read-back that finds a bad batch while the copy
\* runs marks it, in the bad file too. When a read-back comes is the
\* world's.
ReadBack(i, k) ==
  /\ RB                                                         \* env
  /\ up[i]                                                      \* env
  /\ k \in db[i]                                                \* env
  /\ k \notin mark[i]                                           \* env
  /\ nb' = [nb EXCEPT ![i] = @ \cup {k}]                        \* env
  /\ mark' = [mark EXCEPT ![i] = @ \cup {k}]                    \* @rule disk-incarnation.1 read-back
  /\ mf' = [mf EXCEPT ![i] = @ \cup {k}]                        \* @rule disk-incarnation.1 read-back-file
  /\ UNCHANGED <<netv, raftv, db, dh, uns, pend, done, net, cfgv, ghostv, pwv>>

\* With "step": a leader that holds a bad batch steps down.
Resign(l) ==
  /\ "step" \in Fix                                             \* env
  /\ lead[l]                                                    \* env
  /\ mark[l] # {}                                               \* @rule line:step-down
  /\ lead' = [lead EXCEPT ![l] = FALSE]                         \* @rule line:step-down
  /\ UNCHANGED <<netv, term, log, cmt, after, diskv, parv, cfgv, ghostv, pwv>>

\* Raft's election, in one step: c stands and the voters Q, a majority, vote
\* for it at a new term. par-repair.1 and .2: a copy with a bad batch grants
\* no vote and does not stand. With "end": nor does a copy whose boot cut a
\* bad end, until a leader's append covers it. MaxTerm is the world's bound
\* on terms. The power cut's variants: with "head" a copy with a bad batch
\* votes by its rows' heads; with "swap" an unsure copy votes as Swap
\* says.
Elect(c, Q) ==
  /\ ~HasLeader                                                 \* env
  /\ c \in cfg                                                  \* env
  /\ c \in Q                                                    \* env
  /\ Q \subseteq cfg                                            \* env
  /\ Maj(Q)                                                     \* env
  /\ \A q \in Q : up[q]                                         \* env
  /\ \A q \in Q : UpToDate(c, q)                                \* env
  /\ NewTerm <= MaxTerm                                         \* env
  /\ mark[c] = {}                                               \* @rule par-repair.2
  /\ uns[c] = 0                                                 \* @rule line:end-nostand
  /\ \A q \in Q \ {c} : mark[q] = {} \/ "head" \in Fix          \* @rule par-repair.1
  /\ \A q \in Q \ {c} : uns[q] = 0 \/ Swap(c)                    \* @rule line:end-novote
  /\ term' = [i \in M |-> IF i \in Hears THEN NewTerm ELSE term[i]]              \* env
  /\ lead' = [i \in M |-> i = c]                                \* env
  /\ log' = [log EXCEPT ![c] = Append(@, [t |-> NewTerm, v |-> 0])]              \* env
  /\ after' = [i \in M |-> IF i = c THEN FALSE ELSE IF i \in Hears THEN TRUE ELSE after[i]]   \* env
  /\ UNCHANGED <<netv, cmt, diskv, parv, cfgv, ghostv, pwv>>

\* Raft's append, in one step: leader l sends follower f what it lacks. f
\* keeps what matches by term and takes the rest; a row that replaces an
\* entry is new, so the old entry's mark goes with it. With "end": an
\* append that gives f the leader's whole log clears its bad end's mark.
Send(l, f) ==
  /\ lead[l]                                                    \* env
  /\ up[l]                                                      \* env
  /\ f \in (cfg \cup lrn) \ {l}                                 \* env
  /\ up[f]                                                      \* env
  /\ term[f] <= term[l]                                         \* env
  /\ log' = [log EXCEPT ![f] = NewLog(l, f)]                    \* env
  /\ cmt' = [cmt EXCEPT ![f] = NewCmt(l, f)]                    \* env
  /\ term' = [term EXCEPT ![f] = term[l]]                       \* env
  /\ after' = [after EXCEPT ![f] = IF NewCmt(l, f) # cmt[f] \/ term[l] # term[f] THEN TRUE   \* env
                                   ELSE IF NewLog(l, f) # log[f] THEN FALSE ELSE @]
  /\ db' = [db EXCEPT ![f] = Below0(@, Cut(l, f))]              \* env
  /\ dh' = [dh EXCEPT ![f] = Below0(@, Cut(l, f))]              \* env
  /\ nb' = [nb EXCEPT ![f] = Below0(@, Cut(l, f))]              \* env
  /\ pend' = [pend EXCEPT ![f] = {p \in @ : p[1] < Cut(l, f)}]  \* env
  /\ done' = [done EXCEPT ![f] = Below0(@, Cut(l, f))]          \* env
  /\ mark' = [mark EXCEPT ![f] = Below0(@, Cut(l, f))]          \* @rule line:cut-clears
  /\ mf' = [mf EXCEPT ![f] = Below0(@, Cut(l, f))]              \* @rule line:cut-clears file
  /\ uns' = [uns EXCEPT ![f] = IF Upto(l) = Len(log[l]) THEN 0 ELSE @]   \* @rule line:end-clears
  /\ fl' = [fl EXCEPT ![f] = IF Power > 0 THEN Min(@, Cut(l, f) - 1) ELSE @]   \* env
  /\ UNCHANGED <<netv, lead, net, cfgv, ghostv, tear, npow>>

\* The copy asks its peers for a batch it holds marked bad (REPAIR): the
\* group's other copies, voters and learner, but those stopped for good;
\* and again once none of those asks is on its way. A peer answers when it
\* can, so an ask may wait there. MaxNet is the world's bound on messages
\* in flight.
Ask(f, k) ==
  /\ up[f]                                                      \* env
  /\ k \in mark[f]                                              \* @rule line:ask
  /\ ~\E m \in net : m.ty = "Q" /\ m.fr = f /\ m.k = k           \* env
  /\ Cardinality(net \cup Asks(f, k)) <= MaxNet                 \* env
  /\ net' = net \cup Asks(f, k)                                 \* @rule line:ask
  /\ UNCHANGED <<netv, raftv, diskv, mark, mf, uns, pend, done, cfgv, ghostv, pwv>>

\* par-repair.3 and .4: a peer answers (REPAIRED) only for a batch its
\* commit covers, and only from its own copy when that is not marked bad.
\* The batch goes as the peer's disk holds it. With "known": also when its entry
\* there has the term the REPAIR names (README, finding F4).
Answer(p, m) ==
  /\ m \in net                                                  \* env
  /\ m.ty = "Q"                                                 \* env
  /\ m.to = p                                                   \* env
  /\ up[p]                                                      \* env
  /\ m.k <= Len(log[p])                                         \* env
  /\ cmt[p] >= m.k \/ ("known" \in Fix /\ log[p][m.k].t = m.b.t)  \* @rule par-repair.3
  /\ m.k \notin mark[p]                                         \* @rule par-repair.4
  /\ net' = (net \ {m}) \cup {Rep(p, m.fr, m.k, Serve(p, m.k))} \* @rule line:answer
  /\ UNCHANGED <<netv, raftv, diskv, mark, mf, uns, pend, done, cfgv, ghostv, pwv>>

\* par-repair.5: the copy keeps a REPAIRED for a batch it holds marked bad
\* only if the batch's checksum passes; it writes the batch (the flush
\* comes later). With "term": only if the batch's term is the one its row's
\* head names. The answer may come late or twice; the message stays.
Keep(f, m) ==
  /\ m \in net                                                  \* env
  /\ m.ty = "A"                                                 \* env
  /\ m.to = f                                                   \* env
  /\ up[f]                                                      \* env
  /\ m.k \in mark[f]                                            \* @rule line:wants
  /\ m.b.ok                                                     \* @rule par-repair.5
  /\ "term" \notin Fix \/ m.b.t = TermAt(f, m.k)                \* @rule line:repaired-term
  /\ pend' = [pend EXCEPT ![f] = @ \cup {<<m.k, m.b>>}]         \* @rule par-repair.5 write
  /\ done' = [done EXCEPT ![f] = @ \cup {m.k}]                  \* @rule par-repair.5 kept
  /\ nb' = [nb EXCEPT ![f] = IF m.b.ok THEN @ \ {m.k} ELSE @ \cup {m.k}]   \* env
  /\ ways' = IF ~Track THEN ways                                \* env
             ELSE IF m.fr \notin cfg \/ m.fr \in lrn THEN ways \cup {"across", "outside"}
             ELSE IF out # 0 THEN ways \cup {"across"} ELSE ways
  /\ UNCHANGED <<netv, raftv, db, dh, mark, mf, uns, net, cfgv, clog, lost, cw, pwv>>

\* par-repair.6: the mark clears only once a good batch was kept and its
\* write is flushed; the bad file is written again, flushed.
Clear(f, k) ==
  /\ up[f]                                                      \* env
  /\ k \in mark[f]                                              \* env
  /\ k \in done[f]                                              \* @rule par-repair.6 kept
  /\ \A p \in pend[f] : p[1] # k                                \* @rule par-repair.6 flushed
  /\ mark' = [mark EXCEPT ![f] = @ \ {k}]                       \* @rule par-repair.6
  /\ mf' = [mf EXCEPT ![f] = @ \ {k}]                           \* @rule par-repair.6 bad-file
  /\ done' = [done EXCEPT ![f] = @ \ {k}]                       \* env
  /\ ways' = Note("repair")                                     \* env
  /\ UNCHANGED <<netv, raftv, diskv, uns, pend, net, cfgv, clog, lost, cw, pwv>>

\* MUTATE-END

(***************************************************************************)
(* The frame (not mutated): Raft's commit, the client's writes, check      *)
(* quorum, io's flush of a repaired batch, a REPAIRED the copy drops,      *)
(* healing's steps, boot's taint, and the world.                           *)
(***************************************************************************)

Agree(a, b) == \A x \in 1..Min(Len(a), Len(b)) : a[x] = b[x]

\* Raft's commit: the leader commits n once a majority of the voters hold
\* an entry of its term there, a flush covering it (counted on their logs
\* as they are).
Commit(l, n) ==
  /\ lead[l] /\ up[l]
  /\ n \in cmt[l] + 1 .. Len(log[l])
  /\ log[l][n].t = term[l]
  /\ Maj({j \in M : Flushed(j) >= n /\ log[j][n].t = term[l]})
  /\ cmt' = [cmt EXCEPT ![l] = n]
  /\ after' = [after EXCEPT ![l] = TRUE]
  /\ clog' = IF n > Len(clog) THEN SubSeq(log[l], 1, n) ELSE clog
  /\ lost' = (lost \/ ~Agree(clog, SubSeq(log[l], 1, n)))
  /\ UNCHANGED <<netv, term, lead, log, diskv, parv, cfgv, ways, cw, pwv>>

\* The client sends each batch until it is committed; a leader takes it.
Write(l, v) ==
  /\ lead[l] /\ up[l]
  /\ v \in Vals
  /\ ~\E x \in 1..Len(log[l]) : log[l][x].v = v
  /\ ~\E x \in 1..Len(clog) : clog[x].v = v
  /\ log' = [log EXCEPT ![l] = Append(@, [t |-> term[l], v |-> v])]
  /\ after' = [after EXCEPT ![l] = FALSE]
  /\ UNCHANGED <<netv, term, lead, cmt, diskv, parv, cfgv, ghostv, pwv>>

\* Check quorum: a leader that does not hear a majority of the voters steps
\* down.
StepDown(l) ==
  /\ lead[l]
  /\ ~Maj({j \in M : up[j]})
  /\ lead' = [lead EXCEPT ![l] = FALSE]
  /\ UNCHANGED <<netv, term, log, cmt, after, diskv, parv, cfgv, ghostv, pwv>>

\* io flushes a repaired batch: it is on disk, a row after the copy's last
\* entry row (one journal a process). Where boot then reads it in place of
\* the bad row is the page's to say (README, finding F6).
Flush(f, p) ==
  /\ up[f]
  /\ p \in pend[f]
  /\ p[1] <= Len(log[f])
  /\ log' = [log EXCEPT ![f][p[1]] = Entry(p[2])]
  /\ db' = [db EXCEPT ![f] = IF p[2].ok THEN @ \ {p[1]} ELSE @ \cup {p[1]}]
  /\ dh' = [dh EXCEPT ![f] = @ \ {p[1]}]
  /\ pend' = [pend EXCEPT ![f] = @ \ {p}]
  /\ after' = [after EXCEPT ![f] = TRUE]
  /\ UNCHANGED <<netv, term, lead, cmt, nb, mark, mf, uns, done, net, cfgv, ghostv, pwv>>

\* io flushes the journal (with Power): a flush covers every row i wrote.
\* Raft counts a row toward a commit only then (Commit).
LogSync(i) ==
  /\ Power > 0
  /\ up[i]
  /\ fl[i] < Len(log[i])
  /\ fl' = [fl EXCEPT ![i] = Len(log[i])]
  /\ UNCHANGED <<netv, raftv, diskv, parv, cfgv, ghostv, tear, npow>>

\* A REPAIRED the copy will not keep: its checksum fails, or it is for a
\* batch the copy no longer holds marked bad (a late or doubled answer).
Drop(f, m) ==
  /\ m \in net
  /\ m.ty = "A"
  /\ m.to = f
  /\ up[f]
  /\ ~(m.k \in mark[f] /\ m.b.ok /\ ("term" \notin Fix \/ m.b.t = TermAt(f, m.k)))
  /\ net' = net \ {m}
  /\ ways' = IF ~Track THEN ways
             ELSE IF ~m.b.ok THEN ways \cup {"checksum"}
             ELSE IF m.k \notin mark[f] THEN ways \cup {"ignored"}
             ELSE ways \cup {"term"}
  /\ UNCHANGED <<netv, raftv, diskv, mark, mf, uns, pend, done, cfgv, clog, lost, cw, pwv>>

\* Healing (2.5), one change at a time, by the leader: a voter it cannot
\* reach is replaced by the spare: the spare is added as a learner, which a
\* leader's first append makes a copy; it is promoted once it holds the
\* commit; the voter it replaces is removed, up or not. A promotion or a
\* removal is a Raft entry (an empty entry here) that takes effect when it
\* is appended; the leader starts one only when all it holds is committed
\* in its own term, so the last change is done (Raft's one-at-a-time rule).
Settled(l) ==
  /\ cmt[l] = Len(log[l])
  /\ log[l][cmt[l]].t = term[l]
CfgEntry(l) ==
  /\ log' = [log EXCEPT ![l] = Append(@, [t |-> term[l], v |-> 0])]
  /\ after' = [after EXCEPT ![l] = FALSE]
AddL(l, v) ==
  /\ Spare # 0 /\ lead[l] /\ up[l]
  /\ out = 0 /\ Spare \notin cfg \cup lrn
  /\ v \in cfg /\ ~up[v]
  /\ up[Spare] /\ ~gone[Spare]
  /\ lrn' = {Spare}
  /\ out' = v
  /\ UNCHANGED <<netv, raftv, diskv, parv, cfg, ghostv, pwv>>
Promote(l) ==
  /\ lead[l] /\ up[l]
  /\ Spare \in lrn
  /\ Settled(l)
  /\ Len(log[Spare]) >= cmt[l]
  /\ \A x \in 1..cmt[l] : log[Spare][x] = log[l][x]
  /\ CfgEntry(l)
  /\ cfg' = cfg \cup {Spare}
  /\ lrn' = {}
  /\ UNCHANGED <<netv, term, lead, cmt, diskv, parv, out, ghostv, pwv>>
Remove(l) ==
  /\ lead[l] /\ up[l]
  /\ Spare \in cfg
  /\ out \in cfg
  /\ out # l
  /\ Settled(l)
  /\ CfgEntry(l)
  /\ cfg' = cfg \ {out}
  /\ UNCHANGED <<netv, term, lead, cmt, diskv, parv, lrn, out, ghostv, pwv>>

\* Boot finds a row whose head does not read, with a row after it: the
\* group is tainted and the process stops, for good (journal.16; HEAL 2.12,
\* "What it does not close").
Stop(i) ==
  /\ ~up[i] /\ ~gone[i] /\ ~tear[i]
  /\ Taints(i)
  /\ gone' = [gone EXCEPT ![i] = TRUE]
  /\ ways' = Note("taint")
  /\ UNCHANGED <<up, ndmg, ncrash, nlose, ngarble, raftv, diskv, parv, cfgv, clog, lost, cw, pwv>>

\* The world: a crash (the disk stays; what memory held goes; rows no flush
\* covered stay too, in the machine's page cache); a whole-box power cut; a
\* row going bad on disk; another group's row landing in the journal; a
\* message lost, or a REPAIRED damaged on the way (it may still come whole
\* as well).
Crash(i) ==
  /\ i \in CrashSet /\ up[i] /\ ncrash < MaxCrash
  /\ up' = [up EXCEPT ![i] = FALSE]
  /\ ncrash' = ncrash + 1
  /\ lead' = [lead EXCEPT ![i] = FALSE]
  /\ nb' = [nb EXCEPT ![i] = {}]
  /\ mark' = [mark EXCEPT ![i] = {}]
  /\ pend' = [pend EXCEPT ![i] = {}]
  /\ done' = [done EXCEPT ![i] = {}]
  /\ cw' = [cw EXCEPT ![i] = Track /\ pend[i] # {}]
  /\ UNCHANGED <<gone, ndmg, nlose, ngarble, term, log, cmt, after, db, dh, mf, uns, net,
                 cfgv, clog, lost, ways, pwv>>

\* A whole-box power cut: every machine stops at once (a one-box project,
\* as the first example runs). What memory held goes, and so do messages
\* on their way. A copy whose journal holds rows no flush covered is torn
\* next (Tear), before it may boot.
PowerCut ==
  /\ npow < Power
  /\ \E i \in M : up[i]
  /\ up' = [i \in M |-> FALSE]
  /\ lead' = [i \in M |-> FALSE]
  /\ nb' = [i \in M |-> {}]
  /\ mark' = [i \in M |-> {}]
  /\ pend' = [i \in M |-> {}]
  /\ done' = [i \in M |-> {}]
  /\ net' = {}
  /\ tear' = [i \in M |-> ~gone[i] /\ fl[i] < Len(log[i])]
  /\ npow' = npow + 1
  /\ cw' = [i \in M |-> Track /\ pend[i] # {}]
  /\ UNCHANGED <<gone, ndmg, ncrash, nlose, ngarble, term, log, cmt, after, db, dh, fl, mf, uns,
                 cfgv, clog, lost, ways>>
\* What i's disk kept of the rows no flush covered: the first n rows of its
\* log stay whole (at least those a flush covered); the rest are gone, but
\* the row after the n-th may be left torn, its batch or its head bad
\* (Torn). A commit row past what stayed is gone too. Hard state rows
\* (term and vote) are flushed before any message that relies on them, so
\* they stay.
Tear(i, n, kind) ==
  /\ tear[i]
  /\ n \in fl[i]..Len(log[i])
  /\ kind \in {"none"} \cup Torn
  /\ kind # "none" => n < Len(log[i])
  /\ kind = "body" => log[i][n + 1].v # 0
  /\ log' = [log EXCEPT ![i] = SubSeq(@, 1, IF kind = "none" THEN n ELSE n + 1)]
  /\ db' = [db EXCEPT ![i] = {k \in @ : k <= n} \cup (IF kind = "body" THEN {n + 1} ELSE {})]
  /\ dh' = [dh EXCEPT ![i] = {k \in @ : k <= n} \cup (IF kind = "head" THEN {n + 1} ELSE {})]
  /\ after' = [after EXCEPT ![i] = IF kind = "none" /\ n = Len(log[i]) THEN @ ELSE FALSE]
  /\ cmt' = [cmt EXCEPT ![i] = Min(@, n)]
  /\ tear' = [tear EXCEPT ![i] = FALSE]
  /\ UNCHANGED <<netv, term, lead, nb, parv, cfgv, ghostv, fl, npow>>

\* A row a flush covered goes bad (bit rot). With RotEnd, only the last row
\* of a stopped copy's journal, after a power cut.
Rot(i, k, kind) ==
  /\ i \in DmgOn /\ ~gone[i] /\ ndmg < MaxDmg
  /\ kind \in Kinds
  /\ k \in 1..Len(log[i])
  /\ k \notin db[i] \cup dh[i]
  /\ kind = "body" => log[i][k].v # 0
  /\ ~SameRow => \A j \in M : k \notin db[j] \cup dh[j]
  /\ SameRow /\ ndmg > 0 => \E j \in M \ {i} : k \in db[j] \cup dh[j]
  /\ RotEnd => (~up[i] /\ npow > 0 /\ ~tear[i] /\ k = Len(log[i]) /\ ~after[i] /\ k <= Flushed(i))
  /\ db' = IF kind = "body" THEN [db EXCEPT ![i] = @ \cup {k}] ELSE db
  /\ dh' = IF kind = "head" THEN [dh EXCEPT ![i] = @ \cup {k}] ELSE dh
  /\ ndmg' = ndmg + 1
  /\ UNCHANGED <<up, gone, ncrash, nlose, ngarble, raftv, nb, parv, cfgv, ghostv, pwv>>

OtherRow(i) ==
  /\ Other /\ up[i] /\ ~after[i]
  /\ after' = [after EXCEPT ![i] = TRUE]
  /\ UNCHANGED <<netv, term, lead, log, cmt, diskv, parv, cfgv, ghostv, pwv>>

Lose(m) ==
  /\ m \in net /\ nlose < MaxLose
  /\ net' = net \ {m}
  /\ nlose' = nlose + 1
  /\ UNCHANGED <<up, gone, ndmg, ncrash, ngarble, raftv, diskv, mark, mf, uns, pend, done, cfgv, ghostv, pwv>>

Garble(m) ==
  /\ m \in net /\ m.ty = "A" /\ m.b.ok /\ ngarble < MaxGarble
  /\ net' = net \cup {[m EXCEPT !.b.ok = FALSE]}
  /\ ngarble' = ngarble + 1
  /\ UNCHANGED <<up, gone, ndmg, ncrash, nlose, raftv, diskv, mark, mf, uns, pend, done, cfgv, ghostv, pwv>>

Init ==
  /\ up = [i \in M |-> TRUE]
  /\ gone = [i \in M |-> FALSE]
  /\ term = [i \in M |-> IF i \in Voters0 THEN 1 ELSE 0]
  /\ lead = [i \in M |-> i = 1]
  /\ log = [i \in M |-> IF i \in Voters0 THEN <<[t |-> 1, v |-> 0]>> ELSE <<>>]
  /\ cmt = [i \in M |-> IF i \in Voters0 THEN 1 ELSE 0]
  /\ after = [i \in M |-> TRUE]
  /\ db = [i \in M |-> {}] /\ dh = [i \in M |-> {}] /\ nb = [i \in M |-> {}]
  /\ mark = [i \in M |-> {}] /\ mf = [i \in M |-> {}] /\ uns = [i \in M |-> 0]
  /\ pend = [i \in M |-> {}] /\ done = [i \in M |-> {}]
  /\ net = {}
  /\ cfg = Voters0 /\ lrn = {} /\ out = 0
  /\ ndmg = 0 /\ ncrash = 0 /\ nlose = 0 /\ ngarble = 0
  /\ clog = <<[t |-> 1, v |-> 0]>>
  /\ lost = FALSE /\ ways = {} /\ cw = [i \in M |-> FALSE]
  /\ fl = [i \in M |-> Len(log[i])] /\ tear = [i \in M |-> FALSE] /\ npow = 0

\* The design's steps, Raft's, healing's and the client's, with no fault:
\* the calm steps. A copy asks and answers, keeps, flushes, drops and
\* clears; messages are delivered while they last.
Calm ==
  \/ \E c \in M, Q \in SUBSET M : Elect(c, Q)
  \/ \E l, f \in M : Send(l, f)
  \/ \E l \in M : StepDown(l) \/ Resign(l) \/ Promote(l) \/ Remove(l)
  \/ \E l \in M, n \in 1..8 : Commit(l, n)
  \/ \E l \in M, v \in Vals : Write(l, v)
  \/ \E l, v \in M : AddL(l, v)
  \/ \E f \in M, k \in 1..8 : Ask(f, k)
  \/ \E i \in M, m \in net : Answer(i, m) \/ Keep(i, m) \/ Drop(i, m)
  \/ \E i \in M : \E p \in pend[i] : Flush(i, p)
  \/ \E i \in M, k \in 1..8 : Clear(i, k)
  \/ \E i \in M : LogSync(i)
World ==
  \/ \E i \in M : Crash(i) \/ Restart(i) \/ Stop(i) \/ OtherRow(i)
  \/ PowerCut
  \/ \E i \in M, n \in 0..8, kind \in {"none", "body", "head"} : Tear(i, n, kind)
  \/ \E i \in M, k \in 1..8 : ReadBack(i, k)
  \/ \E i \in M, k \in 1..8, kind \in {"body", "head"} : Rot(i, k, kind)
  \/ \E m \in net : Lose(m) \/ Garble(m)

Next == Calm \/ World
Spec == Init /\ [][Next]_vars

\* Fairness for the repair's own steps, used with RepairEnds: each copy
\* asks, answers, keeps and flushes when it can for long enough, and
\* clears once it can again and again (a doubled answer kept between the
\* flush and the clear disables the clear for a while). The world's steps
\* and Raft's are not fair. Per copy, not per index: on the bounds that
\* check RepairEnds one row goes bad, so a copy holds one mark at most.
Fairness ==
  /\ \A f \in M : WF_vars(\E k \in 1..8 : Ask(f, k))
  /\ \A p, f \in M : WF_vars(\E m \in net : m.fr = f /\ Answer(p, m))
  /\ \A f \in M : WF_vars(\E m \in net : Keep(f, m))
  /\ \A f \in M : WF_vars(\E p \in pend[f] : Flush(f, p))
  /\ \A f \in M : SF_vars(\E k \in 1..8 : Clear(f, k))
FairSpec == Spec /\ Fairness

(***************************************************************************)
(* Properties.                                                             *)
(***************************************************************************)

\* No committed batch is lost or changed: every commit extends the ones
\* before it, and the leader holds every committed entry (read through a
\* bad batch: the bytes are gone, the entry's place and term are not).
NoLostCommit == ~lost
LeaderHasAll ==
  \A l \in M : (lead[l] /\ up[l]) =>
    /\ Len(log[l]) >= Len(clog)
    /\ \A x \in 1..Len(clog) : log[l][x] = clog[x]
\* Every copy that applies an index applies the committed batch there: what
\* a copy reads at each index its commit covers and it does not hold marked
\* bad (what it applies, in order) is the committed entry.
ApplySame ==
  \A i \in M : ~gone[i] =>
    \A k \in 1..Min(cmt[i], Len(log[i])) :
      k \notin mark[i] =>
        /\ k <= Len(clog)
        /\ Read(i, k).ok
        /\ Entry(Read(i, k)) = clog[k]
\* Raft's log matching, on the logs the disks hold: two entries with the
\* same index and term are the same, and so is every entry before them.
LogMatch ==
  \A i, j \in M : (~gone[i] /\ ~gone[j]) =>
    \A k \in 1..Min(Len(log[i]), Len(log[j])) :
      log[i][k].t = log[j][k].t => \A x \in 1..k : log[i][x] = log[j][x]

\* No calm step can run and change anything.
Quiet == ~ENABLED <<Calm>>_vars
\* A machine that is not stopped for good and is up or will come back.
Alive(j) == ~gone[j] /\ (up[j] \/ j \in Back)
\* A good copy of the committed batch at k: on a machine alive, the
\* committed entry, its bytes good on disk and in memory, not marked.
Good(j, k) ==
  /\ Alive(j)
  /\ k <= Len(log[j])
  /\ log[j][k] = clog[k]
  /\ k \notin db[j] \cup dh[j] \cup nb[j] \cup mark[j]
\* Some committed batch has no good copy left anywhere (F-12's case).
Lost == \E k \in 1..Len(clog) : ~\E j \in M : Good(j, k)
\* No good copy, on a machine alive, of the entry i holds marked at k.
NoGood(i, k) ==
  k <= Len(log[i]) /\
  ~\E j \in M : /\ Alive(j)
               /\ k <= Len(log[j])
               /\ log[j][k] = log[i][k]
               /\ k \notin db[j] \cup dh[j] \cup nb[j] \cup mark[j]
\* The edge: the voters alive with no mark are too few for a majority, and
\* a voter holds a batch marked that no copy alive holds good.
Blocked ==
  /\ ~Maj({j \in cfg : Alive(j) /\ mark[j] = {} /\ uns[j] = 0})
  /\ \E i \in cfg : Alive(i) /\ \E k \in mark[i] : NoGood(i, k)
\* Every machine is up, but those stopped for good and those that never
\* come back.
AllBack == \A i \in M : gone[i] \/ up[i] \/ i \notin Back
\* At rest with every machine up (but those stopped for good, and those
\* that never come back), unless a committed batch has no good copy
\* anywhere or the group is at the edge: the group has a leader among its
\* voters; every client batch is committed; no copy of the group holds a
\* bad mark; and, with a spare, every voter is up.
NoStuck ==
  LET atRest == Quiet IN
  (atRest /\ AllBack /\ ~Lost /\ ~Blocked) =>
    /\ \E l \in cfg : lead[l] /\ up[l]
    /\ \A v \in Vals : \E x \in 1..Len(clog) : clog[x].v = v
    /\ \A i \in cfg \cup lrn : ~gone[i] => (mark[i] = {} /\ uns[i] = 0)
    /\ Spare # 0 => \A v \in cfg : up[v] /\ ~gone[v]

\* The group elects again: at rest with every machine up, unless a
\* committed batch has no good copy, a voter leads. NoStuck's first line
\* without the edge's exception. It runs only where no flushed row goes
\* bad, so the edge (F5), which needs one, is not reached there.
Elects == (Quiet /\ AllBack /\ ~Lost) => \E l \in cfg : lead[l] /\ up[l]

\* The term bound never binds where it is meant to have room.
TermRoom == \A i \in M : term[i] < MaxTerm

\* p holds good the entry f holds marked at k: p runs and holds that
\* entry, its bytes good and not marked.
GoodFor(p, f, k) ==
  /\ p # f /\ up[p] /\ ~gone[p]
  /\ k <= Len(log[p]) /\ k <= Len(log[f])
  /\ log[p][k] = log[f][k]
  /\ k \notin db[p] \cup dh[p] \cup nb[p] \cup mark[p]
  /\ PendAt(p, k) = {}
\* f's ask for k can reach p: none is on its way, so f asks its group
\* again, or one is on its way to p. (When the ask to p was lost and
\* another waits at a peer that cannot answer, f's next ask waits: when a
\* copy asks again is traffic, which the frame leaves out.)
Reaches(f, k, p) ==
  LET q == {m \in net : m.ty = "Q" /\ m.fr = f /\ m.k = k} IN
  \/ q = {} /\ p \in cfg \cup lrn
  \/ \E m \in q : m.to = p
\* f runs and holds k marked, and a good copy of the entry is within reach.
Waiting(f, k) == up[f] /\ k \in mark[f] /\ \E p \in M : GoodFor(p, f, k) /\ Reaches(f, k, p)
\* A bad mark clears once a good copy is within reach: no behaviour, fair
\* to the repair's steps, waits on a repair for ever.
RepairEnds == []<>~(\E f \in M, k \in 1..8 : Waiting(f, k))

\* The edge (HEAL 2.12), reached: at rest with every machine up, no leader,
\* and the group blocked by marked batches no copy holds good.
Edge ==
  /\ Quiet
  /\ AllBack
  /\ ~HasLeader
  /\ Blocked

(***************************************************************************)
(* Reach checks: each says a goal is never reached; TLC must find it       *)
(* violated.                                                               *)
(***************************************************************************)
\* A repair completes: a mark clears after the good batch is flushed.
NotRepaired == "repair" \notin ways
\* A repair across a voter change: the kept batch came from a machine that
\* is not a voter (a learner, or a removed voter), or while healing was
\* replacing a voter.
NotAcross == "across" \notin ways
\* A repair from a machine that is not a voter: a learner, or a voter
\* healing removed.
NotOutside == "outside" \notin ways
\* A REPAIRED damaged on the way is refused by its checksum.
NotChecksum == "checksum" \notin ways
\* A doubled or late REPAIRED is ignored.
NotIgnored == "ignored" \notin ways
\* A crash between a repair's write and its flush keeps the mark.
NotCrashKept == "crashkept" \notin ways
\* A damaged head with a row after it stops the copy (tainted).
NotTaint == "taint" \notin ways
\* Boot cuts a bad end.
NotCut == "cut" \notin ways
\* The edge is reached.
NotEdge == ~Edge
\* Boot cuts a torn row (one no flush covered).
NotTorn == "torn" \notin ways
\* After a power cut, the group leads again with every machine up.
NotPowerBack == ~(npow > 0 /\ AllBack /\ \E l \in cfg : lead[l] /\ up[l])
=============================================================================
