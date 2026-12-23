---------------------------- MODULE RecoverTerms ----------------------------
(***************************************************************************)
(* The recover command's log order, with terms: spec/HEAL.md 2.15, 7.2     *)
(* items 10 and 12, 7.3 item 2.                                            *)
(*                                                                         *)
(* One group of N voters (3 to 5) runs Raft with terms: an election by     *)
(* Raft's vote rule (a vote only for a log at least as up to date), the    *)
(* leader's empty entry at the start of its term, appends with the log     *)
(* matching check (a follower drops the part a leader replaces), and a    *)
(* commit by a majority of an entry of the leader's own term. A write is   *)
(* acknowledged to the client once it is committed. A leader may lose its  *)
(* lead (a crash and a restart, or a cut from the rest), a copy may be cut *)
(* off and heal, and voters may die for good: the world's steps.          *)
(*                                                                         *)
(* Once the voters left alive are no majority, the operator's recover      *)
(* command runs on the copies that answer (recover.1 to .3 and             *)
(* meta-directory.2). It picks one answering copy's log by the order under *)
(* test (Order), lists the writes that may be lost, and restarts the group *)
(* on the answering copies from that log, with the recover record at its  *)
(* end, as a new config of incarnation 2. A copy takes no Raft message of  *)
(* another incarnation (the fence).                                        *)
(*                                                                         *)
(* Order: "long", the words as written (the longest log; any of the       *)
(* longest); "raft", the page's reading (the last entry's term, then the   *)
(* length); "known", the order the README names (a log that holds every    *)
(* entry an answering copy knows is committed, then the last entry's term, *)
(* then the length).                                                       *)
(*                                                                         *)
(* Lines marked "@rule <id>" hold a ledger rule; "line:" names a line     *)
(* that is part of how a rule is carried out.                             *)
(***************************************************************************)
EXTENDS Naturals, Sequences, FiniteSets, TLC

CONSTANTS
  Order,     \* the order the command picks a log by: "long", "raft", "known"
  Voters,    \* the voters, the group's config at the start (3 to 5)
  W,         \* the client's writes 1..W, sent in order, each once
  MaxLose,   \* leads lost, in all (a leader's crash and restart, or its cut)
  NDie,      \* voters that die for good, all at once (the majority lost)
  MaxCut     \* copies cut off from every other machine, in all

V == Voters
Vals == 1..W
Empty == 0     \* the value of a leader's empty entry
RR == 9        \* the value of the recover record

Max(S) == CHOOSE x \in S : \A y \in S : y <= x
Min(a, b) == IF a < b THEN a ELSE b

VARIABLES
  dead,      \* the voters that died; they never come back
  cut,       \* the copies cut off from every other machine now
  nlose,     \* leads lost so far
  ncut,      \* cuts so far
  term,      \* term[v]: v's term
  lead,      \* lead[v]: v leads its term
  log,       \* log[v]: v's entries, each [t |-> its term, v |-> its value]
  cmt,       \* cmt[v]: v's commit index
  inc,       \* inc[v]: v's incarnation: 1 the old group, 2 the recovered one
  cfg2,      \* the recovered group's config: the copies the command kept
  sent,      \* the client's writes sent so far: 1..sent
  rec,       \* the recovery ran
  named,     \* recover.1: the writes the listing names
  past,      \* recover.1: and any write acknowledged past this index
             \*   (99: no listing yet)
  clog,      \* ghosts: clog[i], incarnation i's committed log, the writes
             \*   the client was told are done;
  lost       \*   a commit that did not extend its incarnation's committed
             \*   log

worldv == <<dead, cut, nlose, ncut>>
recv == <<rec, named, past>>
vars == <<worldv, term, lead, log, cmt, inc, cfg2, sent, recv, clog, lost>>

E(t, x) == [t |-> t, v |-> x]
\* The copies that run and are not cut off: they answer each other and the
\* operator's command.
Live == V \ (dead \cup cut)
CfgOf(i) == IF i = 1 THEN V ELSE cfg2
Maj(S, Q) == 2 * Cardinality(Q \cap S) > Cardinality(S)
LastTerm(L) == IF L = <<>> THEN 0 ELSE L[Len(L)].t
\* Raft's order: log a is at least as up to date as log b.
UpToDate(a, b) ==
  \/ LastTerm(a) > LastTerm(b)
  \/ LastTerm(a) = LastTerm(b) /\ Len(a) >= Len(b)
InLog(x, L) == \E k \in 1..Len(L) : L[k].v = x
\* c's election: the voters that hear its ask (they run, are not cut off,
\* and are copies of its group's incarnation), the new term, and the
\* voters whose log c's is at least as up to date as.
Hear(c) == {q \in Live \cap CfgOf(inc[c]) : inc[q] = inc[c]}
NT(c) == 1 + Max({term[q] : q \in Hear(c)})
Ballot(c) == {q \in Live \cap CfgOf(inc[c]) : UpToDate(log[c], log[q])}
\* Raft's append of leader l's log up to n to follower f, the log matching
\* check done as the leader does it (it backs off to the last index where
\* f agrees): f drops each entry whose term differs from l's there, and
\* all after it, and takes l's; what it holds past n it keeps if nothing
\* differed. Its commit rises to l's, but not past n.
Conflict(l, f, n) == \E x \in 1..Min(n, Len(log[f])) : log[f][x].t # log[l][x].t
NewLog(l, f, n) ==
  IF Conflict(l, f, n) \/ Len(log[f]) < n THEN SubSeq(log[l], 1, n) ELSE log[f]
NewCmt(l, f, n) == Max({cmt[f], Min(cmt[l], n)})
\* How much of l's log f agrees with, by term: a heartbeat's reach.
Agree(l, f) ==
  Max({k \in 0..Min(Len(log[l]), Len(log[f])) : \A x \in 1..k : log[f][x].t = log[l][x].t})
\* The known order: u's log holds every entry an answering copy in keep
\* knows is committed (each one's log up to its commit).
Knows(u, keep) ==
  \A x \in keep : cmt[x] <= Len(log[u]) /\ SubSeq(log[u], 1, cmt[x]) = SubSeq(log[x], 1, cmt[x])
Elig(keep) == IF Order = "known" THEN {u \in keep : Knows(u, keep)} ELSE keep
\* The recovered group's term: the highest an answering copy holds. With
\* the fence, the new group's terms need not start above the old ones
\* (HEAL 2.15).
T0(keep) == Max({term[v] : v \in keep})

\* MUTATE-BEGIN

\* Raft's election, in one step: c stands at a new term. Every voter of
\* its group that runs and is not cut off hears the ask and takes the term;
\* each votes for c if c's log is at least as up to date as its own; a
\* majority's votes elect it. The leader starts its term with an empty
\* entry (etcd's). HEAL 2.15: a vote of another incarnation is dropped.
Elect(c) ==
  /\ c \in Live                                                   \* env
  /\ c \in CfgOf(inc[c])                                          \* env
  /\ ~\E l \in Live : lead[l] /\ inc[l] = inc[c]                  \* env
  /\ Maj(CfgOf(inc[c]), Ballot(c))                                \* env
  /\ Maj(CfgOf(inc[c]), {q \in Ballot(c) : inc[q] = inc[c]})      \* @rule line:fence-vote
  /\ term' = [v \in V |-> IF v \in Hear(c) THEN NT(c) ELSE term[v]]     \* env
  /\ lead' = [v \in V |-> IF v \in Hear(c) THEN v = c ELSE lead[v]]     \* env
  /\ log' = [log EXCEPT ![c] = Append(@, E(NT(c), Empty))]        \* env
  /\ UNCHANGED <<worldv, cmt, inc, cfg2, sent, recv, clog, lost>>

\* Raft's append: leader l sends f its log up to n: its whole log, or a
\* heartbeat up to what f agrees with, which raises f's commit and no more
\* (a message cut short by its size, or one lost, is one of these sent
\* earlier; README, "The world"). f takes it only from a leader of a term
\* at least its own. HEAL 2.15: a copy takes no Raft frame
\* of another incarnation.
Copy(l, f, n) ==
  /\ lead[l]                                                      \* env
  /\ l \in Live                                                   \* env
  /\ f \in (Live \cap CfgOf(inc[l])) \ {l}                        \* env
  /\ term[f] <= term[l]                                           \* env
  /\ <<log[f], cmt[f], term[f]>> # <<NewLog(l, f, n), NewCmt(l, f, n), term[l]>>   \* env
  /\ inc[f] = inc[l]                                              \* @rule line:fence-append
  /\ log' = [log EXCEPT ![f] = NewLog(l, f, n)]                   \* env
  /\ cmt' = [cmt EXCEPT ![f] = NewCmt(l, f, n)]                   \* env
  /\ term' = [term EXCEPT ![f] = term[l]]                         \* env
  /\ lead' = [lead EXCEPT ![f] = FALSE]                           \* env
  /\ UNCHANGED <<worldv, inc, cfg2, sent, recv, clog, lost>>

\* recover.1 to .3 and meta-directory.2: the operator's command, for a
\* group whose voters left alive are no majority (the operator's call). It
\* runs on the copies that answer it (each runs and is not cut off). It
\* refuses while a voter it would drop answers; it picks one answering
\* copy's log by Order; it lists the writes that may be lost: every write
\* an answering copy holds that the picked log lacks, and any write
\* acknowledged past the highest commit an answering copy knows; and it
\* restarts the group on the answering copies from that log, with the
\* recover record at its end, committed, as a new config of incarnation 2.
Recover(keep, c) ==
  /\ ~rec                                                         \* env
  /\ ~Maj(V, V \ dead)                                            \* env
  /\ keep # {}                                                    \* env
  /\ keep \subseteq Live                                          \* env
  /\ c \in keep                                                   \* @rule recover.3 one-of-them
  /\ \A v \in V \ keep : v \notin Live                            \* @rule recover.2
  /\ Order = "long" => \A u \in keep : Len(log[u]) <= Len(log[c])   \* @rule recover.3 longest
  /\ Order = "known" => Knows(c, keep)                            \* @rule line:known-commit
  /\ Order # "long" => \A u \in Elig(keep) : LastTerm(log[u]) <= LastTerm(log[c])   \* @rule recover.3 last-term
  /\ Order # "long" => \A u \in Elig(keep) : LastTerm(log[u]) = LastTerm(log[c]) => Len(log[u]) <= Len(log[c])   \* @rule recover.3 then-length
  /\ named' = {x \in Vals : (\E u \in keep : InLog(x, log[u])) /\ ~InLog(x, log[c])}   \* @rule recover.1
  /\ past' = Max({cmt[u] : u \in keep})                           \* @rule recover.1 past
  /\ cfg2' = keep                                                 \* @rule recover.3 config
  /\ log' = [v \in V |-> IF v \in keep THEN log[c] \o <<E(T0(keep), RR)>> ELSE IF v \in dead THEN <<>> ELSE log[v]]   \* @rule recover.3 restart
  /\ inc' = [v \in V |-> IF v \in keep THEN 2 ELSE inc[v]]        \* @rule meta-directory.2
  /\ cmt' = [v \in V |-> IF v \in keep THEN Len(log[c]) + 1 ELSE IF v \in dead THEN 0 ELSE cmt[v]]   \* @rule line:restart-commit
  /\ term' = [v \in V |-> IF v \in keep THEN T0(keep) ELSE IF v \in dead THEN 0 ELSE term[v]]   \* env
  /\ lead' = [v \in V |-> IF v \in keep THEN FALSE ELSE lead[v]]           \* env
  /\ rec' = TRUE                                                  \* env
  /\ clog' = [i \in 1..2 |-> IF i = 2 THEN log[c] \o <<E(T0(keep), RR)>> ELSE IF V \ keep \subseteq dead THEN <<>> ELSE clog[1]]   \* env
  /\ UNCHANGED <<worldv, sent, lost>>

\* MUTATE-END

(***************************************************************************)
(* Raft's commit, check quorum and a stale leader, the client's writes,    *)
(* and the world (not mutated).                                            *)
(***************************************************************************)

\* Raft's commit: a leader commits n once a majority of its config, copies
\* of its incarnation, hold an entry of its own term there (a voter that
\* died since counts: it answered before). The writes up to n are
\* acknowledged.
Commit(l, n) ==
  /\ lead[l]
  /\ l \in Live
  /\ log[l][n].t = term[l]
  /\ Maj(CfgOf(inc[l]), {v \in CfgOf(inc[l]) : inc[v] = inc[l] /\ Len(log[v]) >= n /\ log[v][n].t = term[l]})
  /\ cmt' = [cmt EXCEPT ![l] = n]
  /\ clog' = [clog EXCEPT ![inc[l]] = IF n > Len(@) THEN SubSeq(log[l], 1, n) ELSE @]
  /\ lost' = (lost \/ SubSeq(log[l], 1, Min(n, Len(clog[inc[l]]))) # SubSeq(clog[inc[l]], 1, Min(n, Len(clog[inc[l]]))))
  /\ UNCHANGED <<worldv, term, lead, log, inc, cfg2, sent, recv>>

\* The client sends its next write to a leader, which appends it.
Write(l) ==
  /\ lead[l]
  /\ l \in Live
  /\ sent < W
  /\ log' = [log EXCEPT ![l] = Append(@, E(term[l], sent + 1))]
  /\ sent' = sent + 1
  /\ UNCHANGED <<worldv, term, lead, cmt, inc, cfg2, recv, clog, lost>>

\* Check quorum: a leader that hears no majority of its config's copies of
\* its incarnation steps down. A cut leader hears only itself.
Hears(l) == IF l \in Live THEN {v \in Live : inc[v] = inc[l]} ELSE {l}
StepDown(l) ==
  /\ lead[l]
  /\ ~Maj(CfgOf(inc[l]), Hears(l))
  /\ lead' = [lead EXCEPT ![l] = FALSE]
  /\ UNCHANGED <<worldv, term, log, cmt, inc, cfg2, sent, recv, clog, lost>>

\* A leader that hears a copy of its incarnation at a higher term takes the
\* term and steps down.
Stale(l, f) ==
  /\ lead[l]
  /\ l \in Live
  /\ f \in Live \cap CfgOf(inc[l])
  /\ inc[f] = inc[l]
  /\ term[f] > term[l]
  /\ lead' = [lead EXCEPT ![l] = FALSE]
  /\ term' = [term EXCEPT ![l] = term[f]]
  /\ UNCHANGED <<worldv, log, cmt, inc, cfg2, sent, recv, clog, lost>>

\* The world: a leader loses its lead (it crashes and comes back, its disk
\* whole, or it is cut from the rest and steps down, and the cut heals);
\* NDie voters die for good, all at once, once (a voter that dies earlier
\* is one that takes no part from then on, which the steps already allow);
\* a copy is cut off from every other machine; every cut heals at once.
Lose(l) ==
  /\ dead = {}
  /\ lead[l]
  /\ nlose < MaxLose
  /\ lead' = [lead EXCEPT ![l] = FALSE]
  /\ nlose' = nlose + 1
  /\ UNCHANGED <<dead, cut, ncut, term, log, cmt, inc, cfg2, sent, recv, clog, lost>>

Fall(S) ==
  /\ dead = {}
  /\ Cardinality(S) = NDie
  /\ dead' = S
  /\ lead' = [v \in V |-> lead[v] /\ v \notin S]
  /\ UNCHANGED <<cut, nlose, ncut, term, log, cmt, inc, cfg2, sent, recv, clog, lost>>

Cut(v) ==
  /\ v \in V \ (dead \cup cut)
  /\ ncut < MaxCut
  /\ cut' = cut \cup {v}
  /\ ncut' = ncut + 1
  /\ UNCHANGED <<dead, nlose, term, lead, log, cmt, inc, cfg2, sent, recv, clog, lost>>

Heal ==
  /\ cut # {}
  /\ cut' = {}
  /\ UNCHANGED <<dead, nlose, ncut, term, lead, log, cmt, inc, cfg2, sent, recv, clog, lost>>

Init ==
  /\ dead = {} /\ cut = {} /\ nlose = 0 /\ ncut = 0
  /\ term = [v \in V |-> 0]
  /\ lead = [v \in V |-> FALSE]
  /\ log = [v \in V |-> <<>>]
  /\ cmt = [v \in V |-> 0]
  /\ inc = [v \in V |-> 1]
  /\ cfg2 = {}
  /\ sent = 0
  /\ rec = FALSE /\ named = {} /\ past = 99
  /\ clog = [i \in 1..2 |-> <<>>]
  /\ lost = FALSE

\* The design's steps and Raft's, with no fault: the calm steps. The
\* operator has asked for the recovery once the group has lost its
\* majority, so the command is a calm step too.
Calm ==
  \/ \E c \in V : Elect(c)
  \/ \E l, f \in V : \E n \in {Len(log[l]), Agree(l, f)} : Copy(l, f, n)
  \/ \E l \in V : \E n \in cmt[l] + 1 .. Len(log[l]) : Commit(l, n)
  \/ \E l \in V : Write(l) \/ StepDown(l)
  \/ \E l, f \in V : Stale(l, f)
  \/ \E keep \in SUBSET V, c \in V : Recover(keep, c)
World ==
  \/ \E v \in V : Lose(v) \/ Cut(v)
  \/ \E S \in SUBSET V : Fall(S)
  \/ Heal

Next == Calm \/ World
Spec == Init /\ [][Next]_vars

(***************************************************************************)
(* Properties.                                                             *)
(***************************************************************************)

\* Raft's own safety, in each incarnation (the frame): two entries with the
\* same index and term are the same, and so is all before them; one leader
\* a term; no commit is lost or changed; each copy's log up to its commit
\* is its incarnation's committed log.
LogMatch ==
  \A a, b \in V : inc[a] = inc[b] =>
    \A k \in 1..Min(Len(log[a]), Len(log[b])) :
      log[a][k].t = log[b][k].t => SubSeq(log[a], 1, k) = SubSeq(log[b], 1, k)
OneLeader ==
  \A a, b \in V : (lead[a] /\ lead[b] /\ inc[a] = inc[b] /\ term[a] = term[b]) => a = b
NoLostCommit == ~lost
Applied ==
  \A v \in V :
    /\ cmt[v] <= Len(log[v])
    /\ cmt[v] <= Len(clog[inc[v]])
    /\ SubSeq(log[v], 1, cmt[v]) = SubSeq(clog[inc[v]], 1, cmt[v])

\* The recovery's step, and what it reads and makes: the copies that
\* answer it (each runs and is not cut off); the writes the old group
\* acknowledged (its committed log then: client writes, not empty entries);
\* and the log it restarted from (the recovered group's committed log, but
\* the recover record at its end).
Recovering == ~rec /\ rec'
Ack == clog[1]
Acked(k) == Ack[k].v \in Vals
Holds(u, k) == k <= Len(log[u]) /\ log[u][k] = Ack[k]
RL == SubSeq(clog'[2], 1, Len(clog'[2]) - 1)
KeptAt(k) == k <= Len(RL) /\ RL[k] = Ack[k]
\* The logs each order would pick from the answering copies' logs.
LongTop == {u \in Live : \A x \in Live : Len(log[x]) <= Len(log[u])}
RaftTop == {u \in Live : \A x \in Live : UpToDate(log[u], log[x])}
KnownTop == {u \in Live : Knows(u, Live) /\ \A x \in Live : Knows(x, Live) => UpToDate(log[u], log[x])}

\* recover.3: no acknowledged write that an answering copy held is lost:
\* the restarted log holds it, at its index.
NoAckLost ==
  [][Recovering =>
       \A k \in 1..Len(Ack) : (Acked(k) /\ \E u \in Live : Holds(u, k)) => KeptAt(k)]_vars
\* recover.3, the known order: every entry an answering copy knew was
\* committed is in the restarted log, at its index.
KnownKept ==
  [][Recovering =>
       \A u \in Live : cmt[u] <= Len(RL) /\ SubSeq(RL, 1, cmt[u]) = SubSeq(log[u], 1, cmt[u])]_vars
\* recover.3: one history. The restarted log is a log an answering copy
\* held, so no entry is mixed from two copies. (That every copy of the
\* recovered group then holds it is Applied.)
OneHistory == [][Recovering => \E u \in Live : RL = log[u]]_vars
\* recover.1: the listing is right. Every acknowledged write the restart
\* does not keep is in it: named, or past the index it gives; every write
\* an answering copy held that the restart does not keep is named; and it
\* names no write the restart keeps.
ListCovers ==
  [][Recovering =>
       \A k \in 1..Len(Ack) : Acked(k) => (KeptAt(k) \/ Ack[k].v \in named' \/ k > past')]_vars
ListHeld ==
  [][Recovering =>
       \A u \in Live : \A k \in 1..Len(log[u]) :
         log[u][k].v \in Vals => (InLog(log[u][k].v, RL) \/ log[u][k].v \in named')]_vars
ListExact == [][Recovering => \A x \in named' : ~InLog(x, RL)]_vars
\* The known order is never worse than Raft's: every committed entry that
\* a log Raft's order would pick holds is in the restarted log, at its
\* index.
RaftKept ==
  [][Recovering =>
       \A k \in 1..Len(Ack) : (\E b \in RaftTop : Holds(b, k)) => KeptAt(k)]_vars
\* recover.2: the command drops no voter that answers.
NoDropAnswering == [][Recovering => \A v \in V \ cfg2' : v \notin Live]_vars

\* No calm step can run and change anything.
Quiet == ~ENABLED <<Calm>>_vars
Cur == IF rec THEN 2 ELSE 1
\* At rest with every machine that lives up and no cut: if the voters left
\* alive are no majority, the recovery has run; the group in force has a
\* leader, which has committed its whole log; and the client has sent every
\* write.
NoStuck ==
  (cut = {} /\ Quiet) =>
    /\ ~Maj(V, V \ dead) => rec
    /\ \E l \in Live : lead[l] /\ inc[l] = Cur
    /\ \A l \in Live : (lead[l] /\ inc[l] = Cur) => cmt[l] = Len(log[l])
    /\ sent = W

(***************************************************************************)
(* Reach checks: each says a goal is never reached; TLC must find it       *)
(* violated.                                                               *)
(***************************************************************************)
\* The recovery runs.
NotRecovered == ~rec
\* The recovery keeps an acknowledged write that only one of two or more
\* answering copies held.
NotOneHeld ==
  [][~(/\ Recovering
       /\ Cardinality(Live) > 1
       /\ \E k \in 1..Len(Ack) :
            Acked(k) /\ KeptAt(k) /\ Cardinality({u \in Live : Holds(u, k)}) = 1)]_vars
\* The words as written and the page's reading pick different logs: no
\* longest log is the one Raft's order picks.
NotDiffer ==
  [][~(Recovering /\ \A a \in LongTop, b \in RaftTop : log[a] # log[b])]_vars
\* The recovery runs while an acknowledged write is held by no answering
\* copy (the listing's "past" clause is needed).
NotUnheld ==
  [][~(Recovering /\ \E k \in 1..Len(Ack) : Acked(k) /\ ~\E u \in Live : Holds(u, k))]_vars
\* The known order and Raft's pick different logs.
NotKnownDiffer ==
  [][~(Recovering /\ \A a \in KnownTop, b \in RaftTop : log[a] # log[b])]_vars
\* After the recovery, a copy of the old incarnation answers again (a cut
\* that healed): the fence has frames to drop.
NotBack == ~(rec /\ \E v \in Live : inc[v] = 1)
\* The recovered group commits a client's write.
NotNewWrite == ~(rec /\ \E k \in 1..Len(clog[2]) : clog[2][k].v \in Vals /\ \E j \in 1..k : clog[2][j].v = RR)
\* Two pasts the command cannot tell apart (five voters, two writes):
\* three voters dead; copy a holds write 1 in term 1, copy b write 2 in
\* term 2, both at term 3; neither knows any commit, nor leads. In one past
\* write 1 was acknowledged, in the other write 2.
Sight ==
  /\ ~rec
  /\ cut = {}
  /\ Cardinality(dead) = 3
  /\ \E a, b \in V \ dead :
       /\ a # b
       /\ log[a] = <<E(1, Empty), E(1, 1)>> /\ term[a] = 3 /\ cmt[a] = 0 /\ ~lead[a]
       /\ log[b] = <<E(2, Empty), E(2, 2)>> /\ term[b] = 3 /\ cmt[b] = 0 /\ ~lead[b]
NotSightOne == ~(Sight /\ InLog(1, clog[1]))
NotSightTwo == ~(Sight /\ InLog(2, clog[1]))

\* The voters are alike: a bound may name them as a symmetry set.
Sym == Permutations(V)
=============================================================================
