--------------------------- MODULE HealFound ---------------------------
(* Slice 2's founding: spec/HEAL.md 5.2 items 2 and 3, the server's half.

   One resource name of one project.  Machines open it.  An opener whose
   settings name one box writes a candidate id, sealed, then asks the box's
   store to create it, only if absent; it founds only if the stored id is
   its candidate, else it drops the candidate and adopts the stored id.  An
   opener whose settings name another box never asks the store: it finds the
   name through the soft directory and adopts the id a resource check names.

   The founder makes the home group alone; the first entry holds the slot
   table and a group record for each other group, naming the founder as its
   first voter.  Each group then grows from one voter: a placement of three
   (or of every known machine while fewer are known), learners first, both
   promotions back to back.  Its preferred member is none until the
   placement first names three (or every known machine), then picked.

   The leaders learn machines from the directory's listing and the members
   record, and dial a listed machine before they place or add it (LAYERS 8.2
   step 9 with the directory and the dials).  A server links to the
   directory and announces itself once it holds the id, again on every new
   link.  The directory keeps an entry only while the link that made it
   lives; a link can be cut, a machine can crash, and the directory's host
   can die and be taken over, so the listing loses entries and learns them
   again.  The client's half is HealFind.tla.

   Lines marked \* @rule <id> hold a ledger rule; \* @rule line:<name> marks
   a line that carries out a rule and has no id of its own.  The marks for
   the mutant tool are as models/tools/README.md says. *)
EXTENDS Naturals, FiniteSets, Sequences, TLC

CONSTANTS N,          \* machines 1..N; a peer id's order is the number's
          G,          \* groups the size hint asks for; group 0 is the home group
          Box2,       \* the machines on the second box; the rest are on box 1
          Late,       \* the world: machines that start only later
          X,          \* the world: stale addresses in the directory at the start:
                      \*   11 another project's server, 12 another resource's
          MaxCrash,   \* the world: machine crashes
          MaxCut,     \* the world: live links to the directory that are cut
          PickRule,   \* the preferred member's pick: "voter" (handback.6 as
                      \*   written: the first voter the placement names) or
                      \*   "named" (the first machine the placement names)
          CountFrom,  \* where growth counts preferred members: "records" (the
                      \*   home table) or "live" (the groups' own state)
          SlotRule,   \* slot-move.22 (slice 3 today): no slot opens in a group
                      \*   with too few voters; a switch, off or on
          GrowFix,    \* FALSE: growth.2 as written; TRUE: the fixed variant,
                      \*   which promotes from one voter to two only while the
                      \*   resource has two machines (see the README)
          MaxChg      \* the churn bound: config changes with no outside event

M      == 1..N
Groups == 0..(G - 1)
Box(m) == IF m \in Box2 THEN 2 ELSE 1
\* Every machine's rendezvous names box 1's directory.  So a machine's
\* settings name one box only when it is on box 1 (genesis-conditional-create.7).
OneBox(m) == Box(m) = 1

Min(a, b) == IF a < b THEN a ELSE b
Set(s) == {s[i] : i \in 1..Len(s)}
Seqs == UNION {{s \in [1..k -> M] : \A i, j \in 1..k : i # j => s[i] # s[j]} : k \in 2..3}

Upd(old, new) == new

VARIABLES
  st,        \* st[m]: "off" (not started yet), "up" or "down"
  disk,      \* disk[m]: the dir's file for the name: none, a candidate, or an id
  store,     \* store[b]: the id box b's store holds for the name (0: none)
  holds,     \* holds[m]: the groups m holds a copy of (files)
  voters, learners,
  caught,    \* caught[g]: learners that hold the commit index and answer now
  place,     \* place[g]: the stored placement, in order
  pref, lead,
  rec,       \* rec[g]: the home log's group record: its first voter and its
             \* preferred member (the config's part is left out: Members is the truth)
  table,     \* the slot table is in the home log
  opened,    \* opened[g]: g's log opened its share of the slots
  dhost,     \* the server hosting box 1's directory (0: none)
  dl,        \* dl[m]: m's current link to the directory is up
  old,       \* machines with an older link the directory still thinks alive
  en,        \* the directory's entries: machines listed for the name
  eno,       \* the entries owned by an older link
  xs,        \* the stale foreign entries still listed
  rch,       \* machines a leader's link has reached within evict.after
  gone,      \* machines gone to the leaders (silent past evict.after)
  made,      \* ghost: how often each group's log was made
  chg,       \* ghost: config changes since the last outside event
  crashes, cuts

vars == <<st, disk, store, holds, voters, learners, caught, place, pref, lead,
          rec, table, opened, dhost, dl, old, en, eno, xs, rch, gone,
          made, chg, crashes, cuts>>

Up(m) == st[m] = "up"
NoRec == [fv |-> 0, p |-> 0]

\* A group works: its leader is up and a majority of its voters are up.
Works(g) == /\ lead[g] # 0 /\ Up(lead[g])
            /\ 2 * Cardinality({v \in voters[g] : Up(v)}) > Cardinality(voters[g])

DirUp == dhost # 0 /\ Up(dhost)

\* The members record: every machine in a group's config (as the truth; the
\* record's lag is E-51's, not this model's).
Members == UNION {voters[h] \cup learners[h] : h \in Groups}
\* The machines group g's leader knows: the directory's listing, the members
\* record and its own config.
Known(g) == en \cup Members \cup voters[g] \cup learners[g]
\* Three, or every known machine while fewer are known.
Target(g) == Min(3, Cardinality(Known(g)))
\* A leader reaches itself and the machines its link reached.
Reached(g) == rch \cup {lead[g]}
\* A leader is never gone to itself.
LiveCand(g) == {m \in Known(g) : m \notin gone \/ m = lead[g]}

\* How many groups prefer m, as growth counts them.
PC(m) == IF CountFrom = "records"
         THEN Cardinality({h \in Groups : rec[h].p = m})
         ELSE Cardinality({h \in Groups : pref[h] = m})
Key(m) == PC(m) * 100 + m
\* Least preferred first, ties broken by peer id.
Ordered(P) == \A i, j \in 1..Len(P) : i < j => Key(P[i]) < Key(P[j])
FirstIn(P, S) == P[CHOOSE i \in 1..Len(P) : P[i] \in S /\ \A j \in 1..(i - 1) : P[j] \notin S]
Choose(g, P) == IF PickRule = "voter" THEN FirstIn(P, voters[g]) ELSE P[1]

\* The group record as the group's leader would write it.
RecOf(g) == [fv |-> rec[g].fv, p |-> pref[g]]

\* The resource check at an address: project, name and id (0 for none).
Answer(a) == CASE a = 11 -> [p |-> 2, n |-> 1, id |-> 11]
               [] a = 12 -> [p |-> 1, n |-> 2, id |-> 12]
               [] OTHER  -> IF Up(a) /\ holds[a] # {} /\ disk[a].k = "id"
                            THEN [p |-> 1, n |-> 1, id |-> disk[a].v]
                            ELSE [p |-> 1, n |-> 0, id |-> 0]
Listing == en \cup xs

\* slot-move.22's count: the resource's machines, the known ones and every
\* one a stored placement names.
Need(g) == Min(3, Cardinality(Known(g) \cup UNION {Set(place[h]) : h \in Groups}))
IdHolders == {m \in M : disk[m].k = "id"}

Init == /\ st = [m \in M |-> IF m \in Late THEN "off" ELSE "up"]
        /\ disk = [m \in M |-> [k |-> "none", v |-> 0]]
        /\ store = [b \in 1..2 |-> 0]
        /\ holds = [m \in M |-> {}]
        /\ voters = [g \in Groups |-> {}]
        /\ learners = [g \in Groups |-> {}]
        /\ caught = [g \in Groups |-> {}]
        /\ place = [g \in Groups |-> <<>>]
        /\ pref = [g \in Groups |-> 0]
        /\ lead = [g \in Groups |-> 0]
        /\ rec = [g \in Groups |-> NoRec]
        /\ table = FALSE
        /\ opened = [g \in Groups |-> FALSE]
        /\ dhost = 1
        /\ dl = [m \in M |-> FALSE]
        /\ old = {} /\ en = {} /\ eno = {}
        /\ xs = X
        /\ rch = {} /\ gone = {}
        /\ made = [g \in Groups |-> 0]
        /\ chg = 0
        /\ crashes = 0 /\ cuts = 0

----------------------------------------------------------------------------
\* MUTATE-BEGIN
(* Founding through the store (HEAL 2.3 steps 2 to 5, and "Across boxes") *)

\* Step 2: the candidate, sealed in the life's folder before the store is asked.
Cand(m) ==
  /\ Up(m)                                                        \* env
  /\ OneBox(m)                                                    \* @rule genesis-conditional-create.7
  /\ disk[m].k = "none"                                           \* @rule genesis-conditional-create.2
  /\ disk' = [disk EXCEPT ![m] = [k |-> "cand", v |-> m]]         \* @rule genesis-conditional-create.2 candidate
  /\ UNCHANGED <<st, store, holds, voters, learners, caught, place, pref, lead, rec, table, opened, dhost, dl, old, en, eno, xs, rch, gone, made, chg, crashes, cuts>>

\* Step 3: the store's conditional create, one exclusive file create on the box.
Put(m) ==
  /\ Up(m)                                                        \* env
  /\ disk[m].k = "cand"                                           \* @rule line:ask-after-candidate
  /\ store[Box(m)] = 0                                            \* @rule genesis-conditional-create.1
  /\ store' = [store EXCEPT ![Box(m)] = disk[m].v]                \* @rule store-calls.1
  /\ UNCHANGED <<st, disk, holds, voters, learners, caught, place, pref, lead, rec, table, opened, dhost, dl, old, en, eno, xs, rch, gone, made, chg, crashes, cuts>>

\* Steps 4 and 5: on the answer or after a restart it reads the stored id; it
\* is the candidate, so it founds: the home group with itself as the only
\* voter; the first entry holds the slot table, a first placement naming the
\* founder alone, and a record of each group naming the founder as first
\* voter (growth.5) and no preferred member.
Found(m) ==
  /\ Up(m)                                                        \* env
  /\ disk[m].k = "cand"                                           \* @rule line:read-candidate
  /\ store[Box(m)] = disk[m].v                                    \* @rule genesis-conditional-create.3
  /\ disk' = [disk EXCEPT ![m] = [k |-> "id", v |-> disk[m].v]]   \* @rule genesis-conditional-create.3 founds
  /\ voters' = [voters EXCEPT ![0] = {m}]                         \* @rule genesis-conditional-create.4
  /\ lead' = [lead EXCEPT ![0] = m]                               \* @rule genesis-conditional-create.4 lead
  /\ place' = [place EXCEPT ![0] = <<m>>]                         \* @rule genesis-conditional-create.4 placement
  /\ holds' = [holds EXCEPT ![m] = {0}]                           \* @rule genesis-conditional-create.4 copy
  /\ table' = TRUE                                                \* @rule genesis-conditional-create.4 table
  /\ opened' = [opened EXCEPT ![0] = ~SlotRule]                   \* @rule genesis-conditional-create.8 home
  /\ rec' = [g \in Groups |-> [fv |-> m, p |-> 0]]                \* @rule growth.5
  /\ made' = [made EXCEPT ![0] = @ + 1]                           \* env
  /\ UNCHANGED <<st, store, learners, caught, pref, dhost, dl, old, en, eno, xs, rch, gone, chg, crashes, cuts>>

\* Step 4, the other way: another id is stored, so it drops its candidate,
\* adopts the stored id and keeps it in its dir.
Drop(m) ==
  /\ Up(m)                                                        \* env
  /\ disk[m].k = "cand"                                           \* @rule line:read-candidate-other
  /\ store[Box(m)] # 0                                            \* @rule line:adopt-stored
  /\ store[Box(m)] # disk[m].v                                    \* @rule genesis-conditional-create.3 other
  /\ disk' = [disk EXCEPT ![m] = [k |-> "id", v |-> store[Box(m)]]]   \* @rule genesis-conditional-create.5
  /\ UNCHANGED <<st, store, holds, voters, learners, caught, place, pref, lead, rec, table, opened, dhost, dl, old, en, eno, xs, rch, gone, made, chg, crashes, cuts>>

\* Across boxes: an opener whose settings name another box finds the name
\* through the directory and adopts the id a resource check names; while no
\* directory lists a holder it waits, and it never founds.
Join(m, a) ==
  /\ Up(m)                                                        \* env
  /\ ~OneBox(m)                                                   \* @rule genesis-conditional-create.7 join
  /\ disk[m].k = "none"                                           \* @rule genesis-conditional-create.6
  /\ DirUp                                                        \* env
  /\ a \in Listing                                                \* @rule line:join-listed
  /\ Answer(a).p = 1                                              \* @rule soft-directory.8 project
  /\ Answer(a).n = 1                                              \* @rule soft-directory.8 resource
  /\ disk' = [disk EXCEPT ![m] = [k |-> "id", v |-> Answer(a).id]]    \* @rule genesis-conditional-create.6 keeps
  /\ UNCHANGED <<st, store, holds, voters, learners, caught, place, pref, lead, rec, table, opened, dhost, dl, old, en, eno, xs, rch, gone, made, chg, crashes, cuts>>

\* Only the machine a group record names makes the group, and only once.
Make(g, m) ==
  /\ Up(m)                                                        \* env
  /\ g # 0                                                        \* @rule line:make-other
  /\ rec[g].fv = m                                                \* @rule growth.5 first voter
  /\ g \notin holds[m]                                            \* @rule growth.5 once
  /\ holds' = [holds EXCEPT ![m] = @ \cup {g}]                    \* @rule growth.5 copy
  /\ voters' = [voters EXCEPT ![g] = {m}]                         \* @rule growth.5 voter
  /\ lead' = [lead EXCEPT ![g] = m]                               \* @rule growth.5 lead
  /\ place' = [place EXCEPT ![g] = <<m>>]                         \* @rule growth.5 placement
  /\ opened' = [opened EXCEPT ![g] = ~SlotRule]                   \* @rule genesis-conditional-create.8
  /\ made' = [made EXCEPT ![g] = @ + 1]                           \* env
  /\ UNCHANGED <<st, disk, store, learners, caught, pref, rec, table, dhost, dl, old, en, eno, xs, rch, gone, chg, crashes, cuts>>

\* A group opens its own share of the slot table by an entry in its own log,
\* which applies the seed rows of those slots, before its first write: its
\* first entry (the home group's is the founding entry), in Found and Make.
\* With slot-move.22 on, the open waits for enough voters, here.
\* @rule slot-move.22 (slice 3 today; a switch): enough voters first
Open(g) ==
  /\ Works(g)                                                     \* env
  /\ SlotRule                                                     \* later: 3
  /\ ~opened[g]                                                   \* later: 3
  /\ Cardinality(voters[g]) >= Need(g)                            \* later: 3
  /\ opened' = [opened EXCEPT ![g] = TRUE]                        \* later: 3
  /\ UNCHANGED <<st, disk, store, holds, voters, learners, caught, place, pref, lead, rec, table, dhost, dl, old, en, eno, xs, rch, gone, made, chg, crashes, cuts>>

----------------------------------------------------------------------------
(* Growth from one voter (HEAL 2.4) and the preferred member (HEAL 2.2) *)

\* The shared part of a placement write: three, or every known machine while
\* fewer are known, keeping the voters, least preferred first.
PlaceOk(g, P) ==
  /\ Works(g)                                                     \* env
  /\ Len(place[g]) < 3                                            \* @rule growth.1
  /\ Len(P) = Target(g)                                           \* @rule growth.1 three or every listed
  /\ Len(P) > Len(place[g])                                       \* @rule growth.1 again as machines come
  /\ voters[g] \subseteq Set(P)                                   \* @rule growth.1 keeping its voters
  /\ Set(P) \subseteq Reached(g)                                  \* @rule healing-self.16
  /\ Ordered(P)                                                   \* @rule line:place-order
  /\ place' = [place EXCEPT ![g] = P]                             \* @rule growth.1 written

\* The write that picks the preferred member: none was picked yet, or the
\* one picked left the placement.
PlacePick(g, P) ==
  /\ PlaceOk(g, P)
  /\ pref[g] = 0 \/ pref[g] \notin Set(P)                         \* @rule handback.5
  /\ pref' = [pref EXCEPT ![g] = Choose(g, P)]                    \* @rule handback.6
  /\ UNCHANGED <<st, disk, store, holds, voters, learners, caught, lead, rec, table, opened, dhost, dl, old, en, eno, xs, rch, gone, made, chg, crashes, cuts>>

PlaceKeep(g, P) ==
  /\ PlaceOk(g, P)
  /\ pref[g] # 0                                                  \* @rule handback.5 picked
  /\ pref[g] \in Set(P)                                           \* @rule handback.5 kept
  /\ UNCHANGED <<st, disk, store, holds, voters, learners, caught, pref, lead, rec, table, opened, dhost, dl, old, en, eno, xs, rch, gone, made, chg, crashes, cuts>>

\* To use a machine, a leader first dials one the directory lists or the
\* members record names.
Dial(m) ==
  /\ \E g \in Groups : Works(g)                                   \* env
  /\ m \in en \cup Members                                        \* @rule healing-self.17
  /\ m \notin rch                                                 \* @rule line:dial-new
  /\ Up(m)                                                        \* env
  /\ rch' = rch \cup {m}                                          \* @rule healing-self.17 reached
  /\ gone' = gone \ {m}                                           \* @rule link-pings.4
  /\ UNCHANGED <<st, disk, store, holds, voters, learners, caught, place, pref, lead, rec, table, opened, dhost, dl, old, en, eno, xs, made, chg, crashes, cuts>>

\* Learners first: a placed machine is added as a learner.
AddLearner(g, m) ==
  /\ Works(g)                                                     \* env
  /\ m \in Set(place[g])                                          \* @rule healing-self.15
  /\ m \notin voters[g] \cup learners[g]                          \* @rule line:add-new
  /\ m \in rch                                                    \* @rule healing-self.16 add
  /\ chg <= MaxChg                                                \* env
  /\ learners' = [learners EXCEPT ![g] = @ \cup {m}]              \* @rule healing-self.2
  /\ chg' = chg + 1                                               \* env
  /\ UNCHANGED <<st, disk, store, holds, voters, caught, place, pref, lead, rec, table, opened, dhost, dl, old, en, eno, xs, rch, gone, made, crashes, cuts>>

\* Promotion: only a caught-up learner the placement names; from one voter
\* only when every other placed machine is caught up too, so both go back
\* to back.
Promote(g, m) ==
  /\ Works(g)                                                     \* env
  /\ m \in learners[g]                                            \* @rule line:promote-learner
  /\ m \in caught[g]                                              \* @rule learners.3
  /\ m \in Set(place[g])                                          \* @rule healing-self.15 promote
  /\ Cardinality(voters[g]) = 1 => Set(place[g]) \ voters[g] \subseteq caught[g]   \* @rule growth.2
  /\ GrowFix /\ Cardinality(voters[g]) = 1 => Len(place[g]) = 3 \/ Cardinality(Known(g)) <= 2   \* @rule growth.2 fixed
  /\ chg <= MaxChg                                                \* env
  /\ voters' = [voters EXCEPT ![g] = @ \cup {m}]                  \* @rule healing-self.5
  /\ learners' = [learners EXCEPT ![g] = @ \ {m}]                 \* @rule healing-self.5 learner
  /\ chg' = chg + 1                                               \* env
  /\ UNCHANGED <<st, disk, store, holds, caught, place, pref, lead, rec, table, opened, dhost, dl, old, en, eno, xs, rch, gone, made, crashes, cuts>>

\* A group left at two voters with fewer than three live candidates steps
\* back to one, unless the resource has only two machines.
StepBack(g, m) ==
  /\ Works(g)                                                     \* env
  /\ Cardinality(voters[g]) = 2                                   \* @rule growth.3
  /\ Cardinality(LiveCand(g)) < 3                                 \* @rule growth.3 live
  /\ Cardinality(Known(g)) > 2                                    \* @rule growth.3 two machines
  /\ m \in voters[g]                                              \* @rule line:stepback-voter
  /\ m # lead[g]                                                  \* @rule line:stepback-other
  /\ chg <= MaxChg                                                \* env
  /\ voters' = [voters EXCEPT ![g] = @ \ {m}]                     \* @rule growth.3 voter
  /\ learners' = [learners EXCEPT ![g] = @ \cup {m}]              \* @rule growth.3 learner
  /\ chg' = chg + 1                                               \* env
  /\ UNCHANGED <<st, disk, store, holds, caught, place, pref, lead, rec, table, opened, dhost, dl, old, en, eno, xs, rch, gone, made, crashes, cuts>>

\* A learner that is gone to the leader is dropped from the config.
DropLearner(g, m) ==
  /\ Works(g)                                                     \* env
  /\ m \in learners[g]                                            \* @rule line:drop-learner
  /\ m \in gone                                                   \* @rule growth.4
  /\ chg <= MaxChg                                                \* env
  /\ learners' = [learners EXCEPT ![g] = @ \ {m}]                 \* @rule growth.4 dropped
  /\ caught' = [caught EXCEPT ![g] = @ \ {m}]                     \* @rule line:drop-caught
  /\ chg' = chg + 1                                               \* env
  /\ UNCHANGED <<st, disk, store, holds, voters, place, pref, lead, rec, table, opened, dhost, dl, old, en, eno, xs, rch, gone, made, crashes, cuts>>

\* A group record is written again whenever it differs from the group.
RecWrite(g) ==
  /\ Works(g)                                                     \* env
  /\ Works(0)                                                     \* env
  /\ CountFrom = "records"                                        \* env
  /\ RecOf(g) # rec[g]                                            \* @rule meta-directory.1
  /\ rec' = [rec EXCEPT ![g] = RecOf(g)]                          \* @rule meta-directory.1 written
  /\ UNCHANGED <<st, disk, store, holds, voters, learners, caught, place, pref, lead, table, opened, dhost, dl, old, en, eno, xs, rch, gone, made, chg, crashes, cuts>>

----------------------------------------------------------------------------
(* The soft directory's machine listing (HEAL 2.13) *)

\* When the host stops, another server of the box hosts it, with an empty table.
Host(m) ==
  /\ Up(m)                                                        \* env
  /\ Box(m) = 1                                                   \* env
  /\ dhost = 0                                                    \* @rule soft-directory.6
  /\ dhost' = m                                                   \* @rule soft-directory.6 hosts
  /\ UNCHANGED <<st, disk, store, holds, voters, learners, caught, place, pref, lead, rec, table, opened, dl, old, en, eno, xs, rch, gone, made, chg, crashes, cuts>>

\* Once it holds the id, a server links to the seed directory and announces
\* itself as a machine for the name, again on every new link; the new
\* announcement takes over an entry an older link made.
Link(m) ==
  /\ Up(m)                                                        \* env
  /\ DirUp                                                        \* env
  /\ disk[m].k = "id"                                             \* @rule soft-directory.2
  /\ ~dl[m]                                                       \* @rule soft-directory.7
  /\ dl' = [dl EXCEPT ![m] = TRUE]                                \* @rule soft-directory.7 linked
  /\ en' = en \cup {m}                                            \* @rule soft-directory.3
  /\ eno' = eno \ {m}                                             \* @rule soft-directory.11
  /\ UNCHANGED <<st, disk, store, holds, voters, learners, caught, place, pref, lead, rec, table, opened, dhost, old, xs, rch, gone, made, chg, crashes, cuts>>

\* An older link silent for 20 of the host's beats drops only the entries it
\* made: a later announcement owns an entry it took over.
Notice(m) ==
  /\ DirUp                                                        \* env
  /\ m \in old                                                    \* @rule soft-directory.4
  /\ old' = old \ {m}                                             \* @rule soft-directory.4 closed
  /\ en' = en \ (eno \cap {m})                                    \* @rule soft-directory.4 entries
  /\ eno' = eno \ {m}                                             \* @rule line:notice-owned
  /\ UNCHANGED <<st, disk, store, holds, voters, learners, caught, place, pref, lead, rec, table, opened, dhost, dl, xs, rch, gone, made, chg, crashes, cuts>>
\* MUTATE-END

----------------------------------------------------------------------------
(* The world: Raft, timers and faults.  Not rules of this model. *)

\* A learner catches up: it holds the commit index and answers now; its
\* copy is born from the leader's frame.  A machine that answers is reached
\* and not gone (link-pings.4).
CatchUp(g, m) ==
  /\ Works(g) /\ m \in learners[g] /\ m \notin caught[g] /\ Up(m)
  /\ caught' = [caught EXCEPT ![g] = @ \cup {m}]
  /\ holds' = [holds EXCEPT ![m] = @ \cup {g}]
  /\ rch' = rch \cup {m}
  /\ gone' = gone \ {m}
  /\ UNCHANGED <<st, disk, store, voters, learners, place, pref, lead, rec, table, opened, dhost, dl, old, en, eno, xs, made, chg, crashes, cuts>>

\* Raft elects a voter that is up while a majority is up.
Elect(g, m) ==
  /\ lead[g] # 0 /\ ~Up(lead[g])
  /\ m \in voters[g] /\ Up(m)
  /\ 2 * Cardinality({v \in voters[g] : Up(v)}) > Cardinality(voters[g])
  /\ lead' = [lead EXCEPT ![g] = m]
  /\ UNCHANGED <<st, disk, store, holds, voters, learners, caught, place, pref, rec, table, opened, dhost, dl, old, en, eno, xs, rch, gone, made, chg, crashes, cuts>>

\* evict.after passes: a reached machine that is down is gone to the leaders.
Gone(m) ==
  /\ m \in rch /\ ~Up(m)
  /\ rch' = rch \ {m}
  /\ gone' = gone \cup {m}
  /\ UNCHANGED <<st, disk, store, holds, voters, learners, caught, place, pref, lead, rec, table, opened, dhost, dl, old, en, eno, xs, made, chg, crashes, cuts>>

\* The stale foreign entries' links go silent too.
NoticeX(a) ==
  /\ DirUp /\ a \in xs
  /\ xs' = xs \ {a}
  /\ UNCHANGED <<st, disk, store, holds, voters, learners, caught, place, pref, lead, rec, table, opened, dhost, dl, old, en, eno, rch, gone, made, chg, crashes, cuts>>

\* A machine crashes.  Its links die; the directory thinks its link alive
\* until it notices.  If it hosted the directory, the table is lost.
Crash(m) ==
  /\ Up(m) /\ crashes < MaxCrash
  /\ st' = [st EXCEPT ![m] = "down"]
  /\ crashes' = crashes + 1
  /\ caught' = [g \in Groups |-> caught[g] \ {m}]
  /\ chg' = 0
  /\ IF m = dhost
     THEN /\ dhost' = 0 /\ dl' = [x \in M |-> FALSE] /\ old' = {}
          /\ en' = {} /\ eno' = {} /\ xs' = {}
     ELSE /\ dl' = [dl EXCEPT ![m] = FALSE]
          /\ old' = IF dl[m] THEN old \cup {m} ELSE old
          /\ eno' = IF dl[m] THEN eno \cup (en \cap {m}) ELSE eno
          /\ UNCHANGED <<dhost, en, xs>>
  /\ UNCHANGED <<disk, store, holds, voters, learners, place, pref, lead, rec, table, opened, rch, gone, made, cuts>>

Restart(m) ==
  /\ st[m] = "down"
  /\ st' = [st EXCEPT ![m] = "up"]
  /\ chg' = 0
  /\ UNCHANGED <<disk, store, holds, voters, learners, caught, place, pref, lead, rec, table, opened, dhost, dl, old, en, eno, xs, rch, gone, made, crashes, cuts>>

StartLate(m) ==
  /\ st[m] = "off"
  /\ st' = [st EXCEPT ![m] = "up"]
  /\ chg' = 0
  /\ UNCHANGED <<disk, store, holds, voters, learners, caught, place, pref, lead, rec, table, opened, dhost, dl, old, en, eno, xs, rch, gone, made, crashes, cuts>>

\* A live link to the directory is cut; the directory thinks it alive until
\* it notices, and the server links again.
Cut(m) ==
  /\ Up(m) /\ dl[m] /\ m # dhost /\ cuts < MaxCut
  /\ cuts' = cuts + 1
  /\ chg' = 0
  /\ dl' = [dl EXCEPT ![m] = FALSE]
  /\ old' = old \cup {m}
  /\ eno' = eno \cup (en \cap {m})
  /\ UNCHANGED <<st, disk, store, holds, voters, learners, caught, place, pref, lead, rec, table, opened, dhost, en, xs, rch, gone, made, crashes>>

----------------------------------------------------------------------------

\* The design's own steps and the world's timers: no fault, no outside event.
Calm ==
  \/ \E m \in M : \/ Cand(m) \/ Put(m) \/ Found(m) \/ Drop(m) \/ Dial(m)
                  \/ Host(m) \/ Link(m) \/ Notice(m) \/ Gone(m)
  \/ \E m \in Box2, a \in M \cup X : Join(m, a)
  \/ \E g \in Groups : Open(g) \/ RecWrite(g)
  \/ \E g \in Groups, m \in M : \/ Make(g, m) \/ AddLearner(g, m) \/ Promote(g, m)
                                \/ StepBack(g, m) \/ DropLearner(g, m)
                                \/ CatchUp(g, m) \/ Elect(g, m)
  \/ \E g \in Groups, P \in Seqs : PlacePick(g, P) \/ PlaceKeep(g, P)
  \/ \E a \in X : NoticeX(a)

Rough == \E m \in M : Crash(m) \/ Restart(m) \/ StartLate(m) \/ Cut(m)

Next == Calm \/ Rough
Spec == Init /\ [][Next]_vars
\* For the settle check: a calm step that can run, and changes something,
\* is taken in the end.  Faults and moves are not fair: they may never come.
FairSpec == Spec /\ WF_vars(Calm)

----------------------------------------------------------------------------
(* Properties *)

AllUp == \A m \in M : Up(m)
Quiet == ~ENABLED Calm

Grown(g) == /\ Len(place[g]) = Min(3, N)
            /\ voters[g] = Set(place[g])
            /\ learners[g] = {}

\* OneId: no two copies of one name hold two ids, and each holds the id box
\* 1's store holds; no box that is not alone in its settings ever asks the
\* store (none of its machines holds a candidate, and its store stays empty).
OneId == /\ \A m \in IdHolders : disk[m].v = store[1]
         /\ \A m \in M : ~OneBox(m) => disk[m].k # "cand"
         /\ store[2] = 0

\* Each group's log is made once.
OneLog == \A g \in Groups : made[g] <= 1

\* Adopt: an opener takes an id only while it holds none, and keeps it.
Adopt == [][\A m \in M : disk[m].k = "id" => disk'[m] = disk[m]]_vars

\* HomeFirst: the step that makes the home group makes it with the founder
\* as the only voter, and its first entry holds the slot table, a first
\* placement naming the founder alone, and a record of each group that names
\* the founder as first voter and no preferred member.
HomeFirst == [][(voters[0] = {} /\ voters'[0] # {}) =>
                \E m \in M : /\ voters'[0] = {m} /\ lead'[0] = m
                             /\ place'[0] = <<m>> /\ table'
                             /\ \A g \in Groups : rec'[g].fv = m /\ rec'[g].p = 0
                             /\ disk'[m] = [k |-> "id", v |-> store[1]]]_vars

\* A leader is a voter; the preferred member is placed; only a machine that
\* holds the id is placed, a voter or a learner.
LeadVoter == \A g \in Groups : lead[g] # 0 => lead[g] \in voters[g]
PrefPlaced == \A g \in Groups : pref[g] # 0 => pref[g] \in Set(place[g])
PlacedHold == \A g \in Groups : \A m \in Set(place[g]) \cup voters[g] \cup learners[g] :
                 disk[m].k = "id"

\* Back to back: a promotion from one voter to two, while the placement names
\* three, happens only when the other placed machine is caught up too.
B2B == [][\A g \in Groups : (Cardinality(voters[g]) = 1 /\ Cardinality(voters'[g]) = 2
                             /\ Len(place[g]) = 3)
                            => Set(place[g]) \ voters'[g] \subseteq caught[g]]_vars

\* Done: founding, growth and the hand-back finished, the records agree and
\* the directory lists every machine.
Done == /\ \A m \in M : disk[m].k = "id"
        /\ \A g \in Groups : /\ Grown(g) /\ opened[g] /\ pref[g] # 0
                             /\ CountFrom = "records" => rec[g] = RecOf(g)
        /\ DirUp /\ old = {} /\ xs = {} /\ en = M

\* At rest, when no calm step can run.  TLC computes ENABLED once a state,
\* so the four rest properties are parts of one invariant, Rest; each part
\* is named, and a trace shows which fails.
\* GrowThree: each group's voters equal its placement, three or every
\* machine, with every machine up; and a working group never rests at two
\* voters while a third machine is known, but for a resource of two machines.
GrowThreeAt == /\ AllUp => \A g \in Groups : Grown(g)
               /\ \A g \in Groups : (Works(g) /\ Cardinality(voters[g]) = 2)
                                    => Cardinality(Known(g)) <= 2
\* Spread: with every machine up, no machine is preferred for more groups
\* than an even share, rounded up, plus one.
SpreadAt == AllUp => \A m \in M : Cardinality({g \in Groups : pref[g] = m}) <= (G + N - 1) \div N + 1
\* Table: the directory lists exactly the machines that are up and hold the id.
TableAt == DirUp => /\ en = {m \in M : Up(m) /\ disk[m].k = "id"}
                    /\ xs = {}
\* NoStuck: with every machine up, a state at rest is done.
NoStuckAt == AllUp => Done
Rest == Quiet => GrowThreeAt /\ SpreadAt /\ TableAt /\ NoStuckAt

\* Settles: every fair run comes to rest and stays there.  It fails when
\* calm steps loop, or when a calm step stays able to run but changes
\* nothing, so that the rest properties above would never be read.
Settles == <>[]Quiet

\* The churn bound: few config changes with no outside event.
NoChurn == chg <= MaxChg

\* slot-move.22's question (HEAL 7.3 item 5): no group holds its slots open,
\* and so takes writes, at one voter while three machines hold the id.
\* Evidence for the owner; checked on its own bounds, not with the rules.
NoLonelyWrites == \A g \in Groups : ~(opened[g] /\ Cardinality(voters[g]) = 1
                                      /\ Cardinality(IdHolders) >= 3)

\* The spread bound's schedule (a CONSTRAINT, the world's, on that bound
\* only): every group's first placement, and its pick, comes before any group
\* adds a learner, and the groups then grow one at a time.  The picks are
\* what the bound is for; growth with groups side by side is the other
\* bounds'.
SpreadSchedule ==
  /\ (\E g \in Groups : learners[g] # {} \/ Cardinality(voters[g]) > 1) => \A g \in Groups : pref[g] # 0
  /\ Cardinality({g \in Groups : ~Grown(g) /\ (learners[g] # {} \/ Cardinality(voters[g]) > 1)}) <= 1

\* Reach checks: each says a goal is never reached; TLC must find it violated.
NotDone == ~(AllUp /\ Done)
NotThree == ~(\E g \in Groups : Cardinality(voters[g]) = 3 /\ Works(g))
NotJoined == ~(\E m \in Box2 : \E g \in Groups : m \in voters[g])
NotSpread == ~(AllUp /\ Done /\ \A g, h \in Groups : g # h => pref[g] # pref[h])
NotRelisted == ~(AllUp /\ Done /\ cuts > 0 /\ crashes > 0)
\* A group stepped back: one voter, a learner that is caught up and was a
\* voter (it is the first voter of no other group and not the group's
\* founder), and a placed machine gone.
NotSteppedBack == ~(\E g \in Groups : /\ Cardinality(voters[g]) = 1 /\ Len(place[g]) = 3
                                     /\ \E d \in Set(place[g]) : d \in gone
                                     /\ \E m \in learners[g] : m \in caught[g] /\ crashes > 0 /\ chg > 0)
\* A gone learner was dropped: a placed machine that is gone is in no config.
NotDropped == ~(\E g \in Groups : \E d \in Set(place[g]) :
                   d \in gone /\ d # rec[g].fv /\ d \notin voters[g] \cup learners[g])
=============================================================================
