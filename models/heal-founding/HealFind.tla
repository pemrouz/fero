--------------------------- MODULE HealFind ---------------------------
(* Slice 2's founding: spec/HEAL.md 5.2 item 3, the client's half: finding a
   resource through the soft directory (HEAL 2.13; E-51's D1 and fix 2).

   One resource of one project, already founded (HealFound.tla founds it).
   Its copies sit on some machines, and healing moves them.  Each server
   links to every seed directory and announces each copy it holds, again on
   every new link, and takes an entry back once it stops holding that copy.
   An entry lives only while the link that made it lives: a directory drops
   an older link once it is silent for 20 of its beats, with only the
   entries that link made.  A directory's host can die; another server of
   its box takes the address over, with an empty table.

   A client asks a directory for an address and checks it against the
   resource (the project and the name), takes the resource's id from its
   first check and holds every later link to that id, and learns the members
   from the resource.  When its copy fails it tries the members it learned;
   once every one has failed it asks the directory again, still trying them;
   a lookup that finds nothing is asked again after a growing delay.  A dead
   server's address can be taken for good by another project's server, and
   a directory can list stale addresses of another project or resource.

   The client works in rounds: in one round it tries each address at most
   once.  A round that finds nothing waits; the wait ends with a new round,
   which tries every member again.  A retry in a world where nothing changed
   meets the same answers, so the wait ends only after something changed
   (cdirty, the world's flag): a client waiting in a world that is calm has
   tried everything there is.

   Lines marked \* @rule <id> hold a ledger rule; \* @rule line:<name> marks
   a line that carries out a rule and has no id of its own.  The marks for
   the mutant tool are as models/tools/README.md says. *)
EXTENDS Naturals, FiniteSets, TLC

CONSTANTS N,          \* machines 1..N, each a server of this project
          Dirs,       \* the seed directories, one a box: a subset of {1, 2}
          Box2,       \* the machines on box 2; the rest are on box 1
          Copies0,    \* the machines that hold a copy at the start
          X,          \* the world: stale addresses the directories may list:
                      \*   11 another project's server, 12 another resource's
                      \*   server, 13 this name under another id
          First13,    \* the world: 13 is listed from the start (a probe);
                      \*   else it is listed only once the client holds its id
          MaxCrash,   \* the world: machine crashes
          MaxSteal,   \* the world: a dead machine's address taken for good by
                      \*   another project's server
          MaxMove,    \* the world: copies healing moves
          MaxCut,     \* the world: live links to a directory that are cut
          MaxCCut     \* the world: the client's link cut

M == 1..N
BoxOf(m) == IF m \in Box2 THEN 2 ELSE 1
Upd(old, new) == new

VARIABLES
  st,        \* st[m]: "up" or "down"
  stolen,    \* addresses another project's server took for good
  copy,      \* the machines that hold a copy
  dhost,     \* dhost[d]: the server hosting directory d (0: none)
  dl,        \* dl[m]: the directories m holds a current link to
  ann,       \* ann[m]: the directories m announced its copy to on that link
  old,       \* old[d]: machines with an older link d still thinks alive
  er,        \* er[d]: the machines d lists for the resource
  ero,       \* ero[d]: the entries an older link made
  xs,        \* xs[d]: the stale addresses d still lists
  a13,       \* the world: 13 was listed once
  cnext,     \* the client: the address it checks now (0: none)
  clink,     \* the client: the address it holds as its copy (0: none)
  cid,       \* the client: the resource's id from its first check (0: none)
  cknown,    \* the client: the members it learned from the resource
  cfail,     \* the client: the addresses that failed in this round
  cwait,     \* the client: waiting after a round that found nothing
  cdirty,    \* the world: something changed since the client's round began
  crashes, steals, moves, cuts, ccuts

vars == <<st, stolen, copy, dhost, dl, ann, old, er, ero, xs, a13, cnext, clink,
          cid, cknown, cfail, cwait, cdirty, crashes, steals, moves, cuts, ccuts>>

Up(m) == st[m] = "up" /\ m \notin stolen
DirUp(d) == dhost[d] # 0 /\ Up(dhost[d])
\* The members the resource names: the machines that hold a copy.
Members == copy

\* The resource check at an address: the project, the name and the id the
\* process there answers for (0: none).
Answer(a) == CASE a = 11 -> [p |-> 2, n |-> 1, id |-> 11]
               [] a = 12 -> [p |-> 1, n |-> 2, id |-> 12]
               [] a = 13 -> [p |-> 1, n |-> 1, id |-> 13]
               [] a \in stolen -> [p |-> 2, n |-> 1, id |-> 11]
               [] OTHER -> IF st[a] = "up"
                           THEN IF a \in copy THEN [p |-> 1, n |-> 1, id |-> 1]
                                ELSE [p |-> 1, n |-> 0, id |-> 0]
                           ELSE [p |-> 0, n |-> 0, id |-> 0]
Listing(d) == er[d] \cup xs[d]
\* An address the client may keep: this resource, under the id it holds.
Good(a) == Answer(a).p = 1 /\ Answer(a).n = 1 /\ (cid = 0 \/ Answer(a).id = cid)
\* A live copy of the resource, under its one id.
Live(a) == Answer(a).p = 1 /\ Answer(a).n = 1 /\ Answer(a).id = 1

Init == /\ st = [m \in M |-> "up"]
        /\ stolen = {}
        /\ copy = Copies0
        /\ dhost = [d \in Dirs |-> CHOOSE m \in M : BoxOf(m) = d /\ \A k \in M : BoxOf(k) = d => m <= k]
        /\ dl = [m \in M |-> {}]
        /\ ann = [m \in M |-> {}]
        /\ old = [d \in Dirs |-> {}]
        /\ er = [d \in Dirs |-> {}]
        /\ ero = [d \in Dirs |-> {}]
        /\ xs = [d \in Dirs |-> IF First13 THEN X ELSE X \ {13}]
        /\ a13 = First13
        /\ cnext = 0 /\ clink = 0 /\ cid = 0 /\ cknown = {} /\ cfail = {}
        /\ cwait = FALSE /\ cdirty = FALSE
        /\ crashes = 0 /\ steals = 0 /\ moves = 0 /\ cuts = 0 /\ ccuts = 0

----------------------------------------------------------------------------
\* MUTATE-BEGIN
(* The soft directory (HEAL 2.13) *)

\* When a directory's host stops, another server of its box hosts it, with
\* an empty table.
Host(d, m) ==
  /\ Up(m)                                                        \* env
  /\ BoxOf(m) = d                                                 \* env
  /\ ~DirUp(d)                                                    \* @rule soft-directory.6
  /\ dhost' = [dhost EXCEPT ![d] = m]                             \* @rule soft-directory.6 hosts
  /\ cdirty' = TRUE                                               \* env
  /\ UNCHANGED <<st, stolen, copy, dl, ann, old, er, ero, xs, a13, cnext, clink, cid, cknown, cfail, cwait, crashes, steals, moves, cuts, ccuts>>

\* Across machines, every server links to every seed directory.
Link(m, d) ==
  /\ Up(m)                                                        \* env
  /\ DirUp(d)                                                     \* env
  /\ d \notin dl[m]                                               \* @rule soft-directory.7
  /\ dl' = [dl EXCEPT ![m] = @ \cup {d}]                          \* @rule soft-directory.7 linked
  /\ UNCHANGED <<st, stolen, copy, dhost, ann, old, er, ero, xs, a13, cnext, clink, cid, cknown, cfail, cwait, cdirty, crashes, steals, moves, cuts, ccuts>>

\* A server announces each copy it holds, again on every new link; a later
\* announcement takes an entry over from an older link.
Announce(m, d) ==
  /\ DirUp(d)                                                     \* env
  /\ d \in dl[m]                                                  \* @rule soft-directory.3
  /\ m \in copy                                                   \* @rule soft-directory.1
  /\ d \notin ann[m]                                              \* @rule line:announce-once
  /\ ann' = [ann EXCEPT ![m] = @ \cup {d}]                        \* @rule line:announced
  /\ er' = [er EXCEPT ![d] = @ \cup {m}]                          \* @rule soft-directory.1 entry
  /\ ero' = [ero EXCEPT ![d] = @ \ {m}]                           \* @rule soft-directory.11
  /\ cdirty' = TRUE                                               \* env
  /\ UNCHANGED <<st, stolen, copy, dhost, dl, old, xs, a13, cnext, clink, cid, cknown, cfail, cwait, crashes, steals, moves, cuts, ccuts>>

\* A server takes an entry back as soon as it stops holding that copy.
Withdraw(m, d) ==
  /\ DirUp(d)                                                     \* env
  /\ d \in ann[m]                                                 \* @rule line:withdraw-announced
  /\ m \notin copy                                                \* @rule soft-directory.5
  /\ ann' = [ann EXCEPT ![m] = @ \ {d}]                           \* @rule line:withdrawn
  /\ er' = [er EXCEPT ![d] = @ \ {m}]                             \* @rule soft-directory.5 entry
  /\ cdirty' = TRUE                                               \* env
  /\ UNCHANGED <<st, stolen, copy, dhost, dl, old, ero, xs, a13, cnext, clink, cid, cknown, cfail, cwait, crashes, steals, moves, cuts, ccuts>>

\* An older link silent for 20 of the host's beats is dropped, with only the
\* entries it made.
Notice(d, m) ==
  /\ DirUp(d)                                                     \* env
  /\ m \in old[d]                                                 \* @rule soft-directory.4
  /\ old' = [old EXCEPT ![d] = @ \ {m}]                           \* @rule soft-directory.4 closed
  /\ er' = [er EXCEPT ![d] = @ \ (ero[d] \cap {m})]               \* @rule soft-directory.4 entries
  /\ ero' = [ero EXCEPT ![d] = @ \ {m}]                           \* @rule line:notice-owned
  /\ cdirty' = TRUE                                               \* env
  /\ UNCHANGED <<st, stolen, copy, dhost, dl, ann, xs, a13, cnext, clink, cid, cknown, cfail, cwait, crashes, steals, moves, cuts, ccuts>>

----------------------------------------------------------------------------
(* Finding a resource (HEAL 2.13) *)

\* The client tries a member it learned that has not failed in this round.
Redial(a) ==
  /\ clink = 0                                                    \* @rule line:redial-unlinked
  /\ cnext = 0                                                    \* @rule line:redial-one
  /\ ~cwait                                                       \* @rule line:redial-not-waiting
  /\ a \in cknown                                                 \* @rule soft-directory.9 members
  /\ a \notin cfail                                               \* @rule line:redial-untried
  /\ cnext' = a                                                   \* @rule soft-directory.9 tries
  /\ UNCHANGED <<st, stolen, copy, dhost, dl, ann, old, er, ero, xs, a13, clink, cid, cknown, cfail, cwait, cdirty, crashes, steals, moves, cuts, ccuts>>

\* Once every member it learned has failed, it asks a directory.
Ask(d, a) ==
  /\ clink = 0                                                    \* @rule line:ask-unlinked
  /\ cnext = 0                                                    \* @rule line:ask-one
  /\ ~cwait                                                       \* @rule line:ask-not-waiting
  /\ cknown \subseteq cfail                                       \* @rule soft-directory.9
  /\ DirUp(d)                                                     \* env
  /\ a \in Listing(d)                                             \* @rule line:ask-listed
  /\ a \notin cfail                                               \* @rule line:ask-untried
  /\ cnext' = a                                                   \* @rule line:ask-given
  /\ UNCHANGED <<st, stolen, copy, dhost, dl, ann, old, er, ero, xs, a13, clink, cid, cknown, cfail, cwait, cdirty, crashes, steals, moves, cuts, ccuts>>

\* A round that found nothing: every member failed and no directory that
\* answers gives an address not tried.  It waits a growing delay.
AskNone ==
  /\ clink = 0                                                    \* @rule line:asknone-unlinked
  /\ cnext = 0                                                    \* @rule line:asknone-one
  /\ ~cwait                                                       \* @rule line:asknone-not-waiting
  /\ cknown \subseteq cfail                                       \* @rule soft-directory.9 none
  /\ \A d \in Dirs : ~DirUp(d) \/ Listing(d) \subseteq cfail      \* @rule soft-directory.10
  /\ cwait' = TRUE                                                \* @rule soft-directory.10 waits
  /\ UNCHANGED <<st, stolen, copy, dhost, dl, ann, old, er, ero, xs, a13, cnext, clink, cid, cknown, cfail, cdirty, crashes, steals, moves, cuts, ccuts>>

\* After the delay it begins a new round, never giving up: it tries the
\* members it knew again, and asks again.
Retry ==
  /\ cwait                                                        \* @rule soft-directory.10 delay
  /\ cdirty                                                       \* env
  /\ cwait' = FALSE                                               \* @rule soft-directory.10 again
  /\ cfail' = {}                                                  \* @rule soft-directory.9 keeps trying
  /\ cdirty' = FALSE                                              \* env
  /\ UNCHANGED <<st, stolen, copy, dhost, dl, ann, old, er, ero, xs, a13, cnext, clink, cid, cknown, crashes, steals, moves, cuts, ccuts>>

\* The resource check: it keeps the address only if it names the same
\* project and resource, and the id the client took first.
Keep ==
  /\ cnext # 0                                                    \* @rule line:keep-given
  /\ Answer(cnext).p = 1                                          \* @rule soft-directory.8
  /\ Answer(cnext).n = 1                                          \* @rule soft-directory.8 resource
  /\ cid = 0 \/ Answer(cnext).id = cid                            \* @rule soft-directory.13
  /\ clink' = cnext                                               \* @rule soft-directory.8 kept
  /\ cnext' = 0                                                   \* @rule line:keep-used
  /\ cid' = Answer(cnext).id                                      \* @rule soft-directory.13 first
  /\ cknown' = Members                                            \* @rule soft-directory.9 learns
  /\ cfail' = {}                                                  \* @rule line:keep-fresh
  /\ UNCHANGED <<st, stolen, copy, dhost, dl, ann, old, er, ero, xs, a13, cwait, cdirty, crashes, steals, moves, cuts, ccuts>>

\* Any other answer drops the address, and the client tries the next.
Refuse ==
  /\ cnext # 0                                                    \* @rule line:refuse-given
  /\ ~Good(cnext)                                                 \* @rule soft-directory.8 drops
  /\ cnext' = 0                                                   \* @rule soft-directory.8 next
  /\ cfail' = cfail \cup {cnext}                                  \* @rule line:refuse-mark
  /\ UNCHANGED <<st, stolen, copy, dhost, dl, ann, old, er, ero, xs, a13, clink, cid, cknown, cwait, cdirty, crashes, steals, moves, cuts, ccuts>>

\* It learns the members again from the resource when they change; any copy
\* hands out the records it has.
Learn ==
  /\ clink # 0                                                    \* @rule line:learn-linked
  /\ Good(clink)                                                  \* @rule home-records.2
  /\ cknown # Members                                             \* @rule soft-directory.9 again
  /\ cknown' = Members                                            \* @rule home-records.1
  /\ UNCHANGED <<st, stolen, copy, dhost, dl, ann, old, er, ero, xs, a13, cnext, clink, cid, cfail, cwait, cdirty, crashes, steals, moves, cuts, ccuts>>
\* MUTATE-END

----------------------------------------------------------------------------
(* The world: timers and faults.  Not rules of this model. *)

\* The stale entries' links go silent too.
NoticeX(d, a) ==
  /\ DirUp(d) /\ a \in xs[d]
  /\ xs' = [xs EXCEPT ![d] = @ \ {a}]
  /\ cdirty' = TRUE
  /\ UNCHANGED <<st, stolen, copy, dhost, dl, ann, old, er, ero, a13, cnext, clink, cid, cknown, cfail, cwait, crashes, steals, moves, cuts, ccuts>>

\* An entry for this name under another id appears, once the client holds
\* its id (a probe lists it from the start instead).
Appear13(d) ==
  /\ 13 \in X /\ ~a13 /\ cid # 0 /\ DirUp(d)
  /\ a13' = TRUE
  /\ xs' = [xs EXCEPT ![d] = @ \cup {13}]
  /\ cdirty' = TRUE
  /\ UNCHANGED <<st, stolen, copy, dhost, dl, ann, old, er, ero, cnext, clink, cid, cknown, cfail, cwait, crashes, steals, moves, cuts, ccuts>>

\* The client sees that the copy it holds no longer answers as its own.
Lost ==
  /\ clink # 0 /\ ~Good(clink)
  /\ clink' = 0
  /\ cfail' = {clink}
  /\ cdirty' = FALSE
  /\ UNCHANGED <<st, stolen, copy, dhost, dl, ann, old, er, ero, xs, a13, cnext, cid, cknown, cwait, crashes, steals, moves, cuts, ccuts>>

\* A machine crashes: its links die, and each directory thinks them alive
\* until it notices; a directory it hosted loses its table.
Crash(m) ==
  /\ Up(m) /\ crashes < MaxCrash
  /\ crashes' = crashes + 1
  /\ st' = [st EXCEPT ![m] = "down"]
  /\ LET lost == {d \in Dirs : dhost[d] = m}
         kept == dl[m] \ lost
     IN /\ dhost' = [d \in Dirs |-> IF d \in lost THEN 0 ELSE dhost[d]]
        /\ dl' = [k \in M |-> IF k = m THEN {} ELSE dl[k] \ lost]
        /\ ann' = [k \in M |-> IF k = m THEN {} ELSE ann[k] \ lost]
        /\ old' = [d \in Dirs |-> IF d \in lost THEN {} ELSE IF d \in kept THEN old[d] \cup {m} ELSE old[d]]
        /\ er' = [d \in Dirs |-> IF d \in lost THEN {} ELSE er[d]]
        /\ ero' = [d \in Dirs |-> IF d \in lost THEN {} ELSE IF d \in kept THEN ero[d] \cup (er[d] \cap {m}) ELSE ero[d]]
        /\ xs' = [d \in Dirs |-> IF d \in lost THEN {} ELSE xs[d]]
  /\ cdirty' = TRUE
  /\ UNCHANGED <<stolen, copy, a13, cnext, clink, cid, cknown, cfail, cwait, steals, moves, cuts, ccuts>>

Restart(m) ==
  /\ st[m] = "down" /\ m \notin stolen
  /\ st' = [st EXCEPT ![m] = "up"]
  /\ cdirty' = TRUE
  /\ UNCHANGED <<stolen, copy, dhost, dl, ann, old, er, ero, xs, a13, cnext, clink, cid, cknown, cfail, cwait, crashes, steals, moves, cuts, ccuts>>

\* A dead machine's address is taken for good by another project's server.
Steal(m) ==
  /\ st[m] = "down" /\ m \notin stolen /\ steals < MaxSteal
  /\ steals' = steals + 1
  /\ stolen' = stolen \cup {m}
  /\ cdirty' = TRUE
  /\ UNCHANGED <<st, copy, dhost, dl, ann, old, er, ero, xs, a13, cnext, clink, cid, cknown, cfail, cwait, crashes, moves, cuts, ccuts>>

\* Healing moves a copy from one machine to another that is up.
Move(a, b) ==
  /\ a \in copy /\ b \notin copy /\ Up(b) /\ moves < MaxMove
  /\ moves' = moves + 1
  /\ copy' = (copy \ {a}) \cup {b}
  /\ cdirty' = TRUE
  /\ UNCHANGED <<st, stolen, dhost, dl, ann, old, er, ero, xs, a13, cnext, clink, cid, cknown, cfail, cwait, crashes, steals, cuts, ccuts>>

\* A live link to a directory is cut; the directory thinks it alive until it
\* notices, and the server links again.
Cut(m, d) ==
  /\ Up(m) /\ d \in dl[m] /\ dhost[d] # m /\ cuts < MaxCut
  /\ cuts' = cuts + 1
  /\ dl' = [dl EXCEPT ![m] = @ \ {d}]
  /\ ann' = [ann EXCEPT ![m] = @ \ {d}]
  /\ old' = [old EXCEPT ![d] = @ \cup {m}]
  /\ ero' = [ero EXCEPT ![d] = @ \cup (er[d] \cap {m})]
  /\ UNCHANGED <<st, stolen, copy, dhost, er, xs, a13, cnext, clink, cid, cknown, cfail, cwait, cdirty, crashes, steals, moves, ccuts>>

\* The client's link is cut.  The copy itself may still answer, so a later
\* round may find it again: the world counts as changed.
CCut ==
  /\ clink # 0 /\ ccuts < MaxCCut
  /\ ccuts' = ccuts + 1
  /\ clink' = 0
  /\ cfail' = {clink}
  /\ cdirty' = TRUE
  /\ UNCHANGED <<st, stolen, copy, dhost, dl, ann, old, er, ero, xs, a13, cnext, cid, cknown, cwait, crashes, steals, moves, cuts>>

----------------------------------------------------------------------------

\* The design's own steps and the world's timers: no fault, no move.
Calm ==
  \/ \E d \in Dirs, m \in M : \/ Host(d, m) \/ Link(m, d) \/ Announce(m, d)
                              \/ Withdraw(m, d) \/ Notice(d, m)
  \/ \E d \in Dirs, a \in M \cup X : Ask(d, a)
  \/ \E d \in Dirs, a \in X : NoticeX(d, a)
  \/ \E a \in M : Redial(a)
  \/ AskNone \/ Retry \/ Keep \/ Refuse \/ Learn \/ Lost

\* Faults, moves and the world's late entries.
Rough ==
  \/ \E m \in M : Crash(m) \/ Restart(m) \/ Steal(m)
  \/ \E a, b \in M : Move(a, b)
  \/ \E m \in M, d \in Dirs : Cut(m, d)
  \/ \E d \in Dirs : Appear13(d)
  \/ CCut

Next == Calm \/ Rough
Spec == Init /\ [][Next]_vars
\* For the settle check: a calm step that can run, and changes something,
\* is taken in the end.  Faults and moves are not fair: they may never come.
FairSpec == Spec /\ WF_vars(Calm)

----------------------------------------------------------------------------
(* Properties *)

Quiet == ~ENABLED Calm
\* Every machine up, but those whose address was taken for good.
AllUp == \A m \in M \ stolen : st[m] = "up"
LiveCopies == {m \in copy : Up(m)}

\* NoForeign (E-51's D1): the client never takes another project's or
\* resource's server, or a server that holds no copy, for its copy; and
\* every link after the first holds the id the first took.
NoForeign == [][(clink' # 0 /\ clink' # clink) =>
                 /\ Answer(clink').p = 1 /\ Answer(clink').n = 1
                 /\ (cid = 0 \/ Answer(clink').id = cid)]_vars
\* The id the client holds is the resource's one id (with 13 listed only
\* once it holds one).
RightId == cid \in {0, 1}

\* At rest (no calm step can run), in one invariant so that TLC computes
\* ENABLED once a state; each part is named.
\* Finds (E-51's FIND and CONN): when a directory that answers lists a live
\* copy, or a member the client learned is a live copy, the client holds a
\* live copy; so also while every directory is down.
FindsAt == ((\E d \in Dirs : DirUp(d) /\ \E a \in Listing(d) : Live(a))
            \/ (\E a \in cknown : Live(a)))
           => (clink # 0 /\ Live(clink))
\* Table (E-51's REBUILD): each directory that answers lists exactly the
\* live copies, and no stale entry.
TableAt == \A d \in Dirs : DirUp(d) => /\ er[d] = LiveCopies
                                       /\ xs[d] = {}
\* NoStuck: with every machine up and a live copy, the client holds a live
\* copy and knows the members.
NoStuckAt == (AllUp /\ LiveCopies # {}) => (clink # 0 /\ Live(clink) /\ cknown = Members)
Rest == Quiet => FindsAt /\ TableAt /\ NoStuckAt

\* Settles: every fair run comes to rest and stays there.  It fails when
\* calm steps loop, or when a calm step stays able to run but changes
\* nothing, so that the rest properties above would never be read.
Settles == <>[]Quiet

\* Reach checks: each says a goal is never reached; TLC must find it violated.
NotFound == ~(clink # 0 /\ Live(clink))
\* Found again from the directory: the copy it held moved and every member
\* it knew failed, and it holds a live copy again.
NotRefound == ~(clink # 0 /\ Live(clink) /\ moves > 0 /\ clink \notin Copies0)
\* Found while every directory is down: the client went on from a member.
NotConn == ~(clink # 0 /\ Live(clink) /\ \A d \in Dirs : ~DirUp(d))
\* Found while a stale entry of another project or resource is listed.
NotPastForeign == ~(clink # 0 /\ Live(clink) /\ \E d \in Dirs : xs[d] \cap {11, 12} # {})
\* The client learned the members again while it kept its link (an action
\* check on the step).
NotRelearned == [][~(clink # 0 /\ clink' = clink /\ cknown' # cknown)]_vars
\* The client, holding the resource's id, checked this name under another id
\* and refused it (an action check: the step itself is never taken).
NotPast13 == [][~(cnext = 13 /\ cid = 1 /\ cnext' = 0 /\ clink' = 0)]_vars
=============================================================================
