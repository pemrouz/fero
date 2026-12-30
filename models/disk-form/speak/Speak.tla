------------------------------- MODULE Speak -------------------------------
(* Three copies of one group, each a voter in a folder of its own (three computers).       *)
(* Servers 1 and 2 stand on computer 1 and may each take its folder at any moment, also    *)
(* from one that is alive or hung. Servers 3 and 4 stand alone on computers 2 and 3.       *)
(* A step of a server that needs its own voice: flush to its own file, look at the hold,   *)
(* and only then say it. Off "look": it says it with no look. Off "readlook": a server     *)
(* gives its voice to a fresh read (its own, or a leader's) with no look.                  *)
EXTENDS Naturals, Sequences, FiniteSets
CONSTANTS MaxT, MaxL, MaxW, MaxH, Off, Reads
VARIABLES hold, file, ph, n, m, out, msgs, ans, w, rd, stale
vars == <<hold, file, ph, n, m, out, msgs, ans, w, rd, stale>>
On(r) == r \notin Off
P == 1..4
V == 1..3
Vo(p) == IF p <= 2 THEN 1 ELSE p - 1
H == 1..MaxH
Zero == [t |-> 0, vote |-> 0, log |-> <<>>]
NoFile == [ok |-> FALSE, d |-> Zero]
Mem(d) == [t |-> d.t, vote |-> d.vote, log |-> d.log, role |-> "f"]
Dur(x) == [t |-> x.t, vote |-> x.vote, log |-> x.log]
NoRd == [p |-> 0, t |-> 0, need |-> {}, got |-> {}]
Init == /\ hold = [v \in V |-> 1] /\ file = [v \in V |-> [h \in H |-> IF h = 1 THEN [ok |-> TRUE, d |-> Zero] ELSE NoFile]]
        /\ ph = [p \in P |-> IF p = 2 THEN "out" ELSE "up"] /\ n = [p \in P |-> IF p = 2 THEN 0 ELSE 1]
        /\ m = [p \in P |-> Mem(Zero)] /\ out = [p \in P |-> {}] /\ msgs = {} /\ ans = {} /\ w = 0 /\ rd = NoRd /\ stale = FALSE
Max(S) == CHOOSE i \in S : \A j \in S : j <= i
Maj(S) == Cardinality(S) >= 2
LT(l) == IF l = <<>> THEN 0 ELSE l[Len(l)][1]
NewestF(v, below) == Max({h \in H : h < below /\ file[v][h].ok})
\* ---- the folder
Take(p) == LET v == Vo(p) IN
  /\ p <= 2 /\ ph[p] = "out" /\ hold[v] < MaxH /\ hold' = [hold EXCEPT ![v] = @ + 1] /\ n' = [n EXCEPT ![p] = hold[v] + 1]
  /\ ph' = [ph EXCEPT ![p] = "read"] /\ UNCHANGED <<file, m, out, msgs, ans, w, rd, stale>>
Read(p) == /\ ph[p] = "read" /\ m' = [m EXCEPT ![p] = Mem(file[Vo(p)][NewestF(Vo(p), n[p])].d)] /\ ph' = [ph EXCEPT ![p] = "begin"]
           /\ UNCHANGED <<hold, file, n, out, msgs, ans, w, rd, stale>>
Begin(p) == /\ ph[p] = "begin" /\ file' = [file EXCEPT ![Vo(p)][n[p]] = [ok |-> TRUE, d |-> Dur(m[p])]] /\ ph' = [ph EXCEPT ![p] = "up"]
            /\ UNCHANGED <<hold, n, m, out, msgs, ans, w, rd, stale>>
Flush(p) == /\ ph[p] = "flush" /\ file' = [file EXCEPT ![Vo(p)][n[p]].d = Dur(m[p])] /\ ph' = [ph EXCEPT ![p] = "look"]
            /\ UNCHANGED <<hold, n, m, out, msgs, ans, w, rd, stale>>
Gone(p) == /\ ph' = [ph EXCEPT ![p] = "out"] /\ n' = [n EXCEPT ![p] = 0] /\ m' = [m EXCEPT ![p] = Mem(Zero)] /\ out' = [out EXCEPT ![p] = {}]
Look(p) == /\ ph[p] = "look"
           /\ IF hold[Vo(p)] = n[p] \/ ~On("look")
              THEN /\ msgs' = msgs \cup out[p] /\ ph' = [ph EXCEPT ![p] = "up"] /\ out' = [out EXCEPT ![p] = {}] /\ UNCHANGED <<n, m>>
              ELSE Gone(p) /\ UNCHANGED msgs
           /\ UNCHANGED <<hold, file, ans, w, rd, stale>>
Kill(p) == p <= 2 /\ ph[p] # "out" /\ Gone(p) /\ UNCHANGED <<hold, file, msgs, ans, w, rd, stale>>
Say(p, x, o) == m' = [m EXCEPT ![p] = x] /\ out' = [out EXCEPT ![p] = o] /\ ph' = [ph EXCEPT ![p] = "flush"]
\* ---- Raft, with whole logs in its messages
Stand(p) == LET v == Vo(p) t == m[p].t + 1 IN
  /\ ph[p] = "up" /\ m[p].t < MaxT /\ m[p].role # "l"
  /\ Say(p, [m[p] EXCEPT !.t = t, !.vote = v, !.role = "c"], {[k |-> "vote", t |-> t, to |-> v, v |-> v]})
  /\ msgs' = msgs \cup {[k |-> "ask", t |-> t, v |-> v, lt |-> LT(m[p].log), li |-> Len(m[p].log)]}
  /\ UNCHANGED <<hold, file, n, ans, w, rd, stale>>
Vote(p) == \E x \in msgs : LET v == Vo(p) y == m[p] IN
  /\ ph[p] = "up" /\ x.k = "ask" /\ x.v # v /\ (x.t > y.t \/ (x.t = y.t /\ y.vote = 0))
  /\ \/ x.lt > LT(y.log) \/ (x.lt = LT(y.log) /\ x.li >= Len(y.log))
  /\ Say(p, [y EXCEPT !.t = x.t, !.vote = x.v, !.role = "f"], {[k |-> "vote", t |-> x.t, to |-> x.v, v |-> v]})
  /\ UNCHANGED <<hold, file, n, msgs, ans, w, rd, stale>>
Lead(p) == /\ ph[p] = "up" /\ m[p].role = "c" /\ Maj({v \in V : [k |-> "vote", t |-> m[p].t, to |-> Vo(p), v |-> v] \in msgs})
           /\ m' = [m EXCEPT ![p].role = "l"] /\ UNCHANGED <<hold, file, ph, n, out, msgs, ans, w, rd, stale>>
Write(p) == LET v == Vo(p) y == m[p] l == Append(m[p].log, <<m[p].t, w + 1>>) IN
  /\ ph[p] = "up" /\ y.role = "l" /\ w < MaxW /\ Len(y.log) < MaxL /\ w' = w + 1
  /\ Say(p, [y EXCEPT !.log = l], {[k |-> "ack", t |-> y.t, v |-> v, len |-> Len(l)]})
  /\ msgs' = msgs \cup {[k |-> "app", t |-> y.t, v |-> v, log |-> l]}
  /\ UNCHANGED <<hold, file, n, ans, rd, stale>>
Pre(a, b) == Len(a) <= Len(b) /\ SubSeq(b, 1, Len(a)) = a
App(p) == \E x \in msgs : LET v == Vo(p) y == m[p] a == [k |-> "ack", t |-> x.t, v |-> v, len |-> Len(x.log)] IN
  /\ ph[p] = "up" /\ x.k = "app" /\ x.v # v /\ x.t >= y.t /\ a \notin msgs
  /\ Say(p, [y EXCEPT !.vote = IF x.t > y.t THEN 0 ELSE @, !.t = x.t, !.role = "f", !.log = IF Pre(x.log, y.log) THEN @ ELSE x.log], {a})
  /\ UNCHANGED <<hold, file, n, msgs, ans, w, rd, stale>>
Com(p) == {i \in 1..Len(m[p].log) : m[p].log[i][1] = m[p].t /\ Maj({v \in V : \E x \in msgs : x.k = "ack" /\ x.t = m[p].t /\ x.v = v /\ x.len >= i})}
Upto(p, i) == {<<j, m[p].log[j][2]>> : j \in 1..i}
Answer(p) == /\ ph[p] = "up" /\ m[p].role = "l" /\ Com(p) # {} /\ ~(Upto(p, Max(Com(p))) \subseteq ans)
             /\ ans' = ans \cup Upto(p, Max(Com(p))) /\ UNCHANGED <<hold, file, ph, n, m, out, msgs, w, rd, stale>>
\* ---- a fresh read: asked of a leader that has an answered write of its term; most voices must still name its term
Ask(p) == /\ Reads /\ rd = NoRd /\ ph[p] = "up" /\ m[p].role = "l" /\ Com(p) # {} /\ rd' = [p |-> p, t |-> m[p].t, need |-> ans, got |-> {}]
          /\ UNCHANGED <<hold, file, ph, n, m, out, msgs, ans, w, stale>>
Voice(p) == /\ rd # NoRd /\ ph[p] = "up" /\ (IF p = rd.p THEN m[p].role = "l" ELSE Vo(p) # Vo(rd.p)) /\ m[p].t = rd.t /\ Vo(p) \notin rd.got
            /\ (On("readlook") => hold[Vo(p)] = n[p]) /\ rd' = [rd EXCEPT !.got = @ \cup {Vo(p)}]
            /\ UNCHANGED <<hold, file, ph, n, m, out, msgs, ans, w, stale>>
Done(p) == /\ rd # NoRd /\ p = rd.p /\ ph[p] = "up" /\ m[p].role = "l" /\ m[p].t = rd.t /\ Com(p) # {} /\ Maj(rd.got)
           /\ stale' = (stale \/ ~(rd.need \subseteq Upto(p, Max(Com(p))))) /\ rd' = NoRd
           /\ UNCHANGED <<hold, file, ph, n, m, out, msgs, ans, w>>
Drop == rd # NoRd /\ (ph[rd.p] = "out" \/ m[rd.p].t # rd.t) /\ rd' = NoRd /\ UNCHANGED <<hold, file, ph, n, m, out, msgs, ans, w, stale>>
Next == \/ Drop \/ \E p \in P : Take(p) \/ Read(p) \/ Begin(p) \/ Flush(p) \/ Look(p) \/ Kill(p) \/ Stand(p) \/ Vote(p) \/ Lead(p) \/ Write(p) \/ App(p) \/ Answer(p) \/ Ask(p) \/ Voice(p) \/ Done(p)
Spec == Init /\ [][Next]_vars
\* a start that is already led: server 1 leads term 1, server 3 voted for it, and one write is answered
L1 == <<<<1, 1>>>>
D1 == [t |-> 1, vote |-> 1, log |-> L1]
InitLed ==
  /\ hold = [v \in V |-> 1]
  /\ file = [v \in V |-> [h \in H |-> IF h = 1 THEN [ok |-> TRUE, d |-> IF v = 3 THEN Zero ELSE D1] ELSE NoFile]]
  /\ ph = [p \in P |-> IF p = 2 THEN "out" ELSE "up"] /\ n = [p \in P |-> IF p = 2 THEN 0 ELSE 1]
  /\ m = [p \in P |-> CASE p = 1 -> [t |-> 1, vote |-> 1, log |-> L1, role |-> "l"] [] p = 3 -> [t |-> 1, vote |-> 1, log |-> L1, role |-> "f"] [] OTHER -> Mem(Zero)]
  /\ out = [p \in P |-> {}] /\ ans = {<<1, 1>>} /\ w = 1 /\ rd = NoRd /\ stale = FALSE
  /\ msgs = {[k |-> "vote", t |-> 1, to |-> 1, v |-> 1], [k |-> "vote", t |-> 1, to |-> 1, v |-> 2], [k |-> "ask", t |-> 1, v |-> 1, lt |-> 0, li |-> 0],
              [k |-> "app", t |-> 1, v |-> 1, log |-> L1], [k |-> "ack", t |-> 1, v |-> 1, len |-> 1], [k |-> "ack", t |-> 1, v |-> 2, len |-> 1]}
SpecLed == InitLed /\ [][Next]_vars
\* no place ever holds two answered writes, and a fresh read lacks none
Agree == \A a, b \in ans : a[1] = b[1] => a = b
NotStale == ~stale
Reach == ~(Cardinality(ans) = MaxL /\ hold[1] = MaxH /\ m[2].role = "l")
=============================================================================
