------------------------------ MODULE RowMark ------------------------------
(***************************************************************************)
(* The row store's window mark: spec/ROWSTORE.md part 2 ("One writer",    *)
(* "Windows", "Saved bytes and the mark", "A read by the main thread",    *)
(* "Bounded chunks", "Long rows") and part 3 (a cut at one log position), *)
(* at the grain of single loads and stores. spec/HEAL.md 5.2 item 6.      *)
(*                                                                         *)
(* Three threads share one region of the row store. The kernel thread     *)
(* edits places across windows and is the only writer. The main thread   *)
(* takes closed windows and reads places as of its last take. One cut    *)
(* reader reads every place, in order, as of the cut's position.          *)
(*                                                                         *)
(* Each step is one atomic load or store of one word, or a write into     *)
(* memory no other thread can reach yet. Memory is sequentially           *)
(* consistent (README, "What it leaves out"). A place's bytes are two     *)
(* words, so a copy made during an edit can be torn. Each edit writes a  *)
(* new value, the edit's number, into both words.                         *)
(*                                                                         *)
(* Lines marked "@rule <id>" hold a ledger rule; "line:" names a line     *)
(* that is part of how a rule is carried out. Plant names the planted     *)
(* mistakes a config turns on; Fix names the changes a variant turns on   *)
(* (README, "What the model found").                                      *)
(***************************************************************************)
EXTENDS Naturals, Sequences, FiniteSets

CONSTANTS
  NP,       \* places: 1..NP
  LongP,    \* the places whose row is kept apart from the place (long rows)
  MaxEdit,  \* the kernel's edits, in all
  MaxWin,   \* the last window the kernel may open (wakes, in all: MaxWin - 1)
  MaxRead,  \* the main thread's reads, in all
  MaxCut,   \* cuts, in all
  Plant,    \* planted mistakes on: "markafter", "nolook", "freeearly",
            \* "bitafter", "cutnolook" (README, "The plants")
  Fix       \* changes on: "hold", "ptrfirst" (README, "What the model found")

P == 1..NP
\* Buffers: 1..NP hold each place's bytes at the start (a short row's are
\* in its place, and never move). Each edit makes at most two more: a saved
\* copy of a short row or a long row's new buffer, and the cut's copy.
NB == NP + 2 * MaxEdit
\* Saved copies (a window's): at most one an edit.
NE == MaxEdit
NoEnt == [pl |-> 0, w |-> 0, om |-> 0, nx |-> 0, b |-> 0]

VARIABLES
  \* Shared memory. Only the kernel stores to it; the take stores tk.
  buf,     \* buf[b]: buffer b's two words of bytes
  ptr,     \* ptr[p]: the buffer that holds place p's bytes (a short row's: p)
  mark,    \* mark[p]: the newest window in which the kernel edited p (0: none)
  head,    \* head[p]: p's newest saved copy (an entry; 0: none)
  ent,     \* ent[e]: a saved copy: its place, its window, the mark it copied
           \* (om), the older copy it links to (nx), and its bytes' buffer
  bit,     \* bit[p]: the cut's mark, one bit a place
  csav,    \* csav[p]: the cut's saved copy of p (a buffer; 0: none)
  cut,     \* "open" or "closed"
  wo,      \* the open window; every window below it is closed
  tk,      \* the last window the main thread took (the main thread's own word)
  \* The allocator's books, and the long-row buffers the cut holds ("hold").
  lb,      \* the buffers allocated and not freed
  le,      \* the saved copies (entries) allocated and not freed
  nb, ne,  \* the last buffer and entry allocated
  held,    \* the buffers the cut holds until it closes
  \* The kernel thread's own state.
  kpc,     \* where it is in an edit ("idle" between steps)
  kp,      \* the place it edits
  kf,      \* TRUE: this edit is the place's first in the open window
  ks,      \* the last take it has seen (it loads tk)
  nedit, ncut,
  \* The main thread's own state.
  mpc, mp, m1, mo, ms, mw, nread,
  \* The cut reader's own state.
  cpc, ci, co, cw,
  \* Ghosts: only the properties read them.
  val,     \* val[p]: p's value, as the kernel's last finished edit left it
  cval,    \* the values when the last window closed
  tkval,   \* the values as of the main thread's last take
  cutval,  \* the values at the cut's position
  msrc,    \* where the main thread's read got its bytes: "place", "closed", "open"
  mlook,   \* TRUE: the read's second look saw the mark change
  kfin,    \* the kernel's edits ended
  nfin,    \* the main thread's reads ended with a result
  cn       \* the places the cut reader has read in this cut

shv == <<buf, ptr, mark, head, ent, bit, csav, cut, wo, tk>>
alv == <<lb, le, nb, ne, held>>
kv == <<kpc, kp, kf, ks, nedit, ncut>>
mv == <<mpc, mp, m1, mo, ms, mw, nread, msrc, mlook>>
cv == <<cpc, ci, co, cw>>
gv == <<val, cval, tkval, cutval, kfin, nfin, cn>>
vars == <<shv, alv, kv, mv, cv, gv>>

Cur == {ptr[p] : p \in P}

\* Where each thread goes next. A planted mistake changes the order of the
\* kernel's stores, or drops a reader's second look.
EditStep == IF kp \in LongP /\ kf THEN "swap" ELSE "w1"
AfterHead == IF "markafter" \in Plant THEN "cut" ELSE "mark"
AfterMark == IF "markafter" \in Plant THEN "idle" ELSE "cut"
AfterCSave == IF "bitafter" \in Plant THEN EditStep ELSE "bit"
AfterBit == IF "bitafter" \in Plant THEN "idle" ELSE EditStep
AfterEdit ==
  CASE "markafter" \in Plant /\ kf -> "mark"
    [] "bitafter" \in Plant /\ cut = "open" /\ ~bit[kp] /\ csav[kp] # 0 -> "bit"
    [] OTHER -> "idle"
AfterCopy == IF "nolook" \in Plant THEN "got" ELSE "look2"
AfterCCopy == IF "cutnolook" \in Plant THEN "got" ELSE "look2"
\* With "ptrfirst" the cut reader loads a place's buffer before its first
\* look at the bit.
CutAt(p) == IF p \in LongP /\ "ptrfirst" \in Fix THEN "c0" ELSE "look"
AfterCPtr == IF "ptrfirst" \in Fix THEN "look" ELSE "c1"
CopyFrom(p) == IF p \in LongP /\ "ptrfirst" \notin Fix THEN "c0" ELSE "c1"
\* A short row's bytes are in its place (buffer p), so a copy loads no
\* buffer word first; a long row's buffer is a fact word of the place.
CopyAt(p) == IF p \in LongP THEN "c0" ELSE "c1"
CoAt == IF ci \in LongP THEN co ELSE ci
\* The kernel's own words go back to their start when an edit ends.
KDone(x, z, nxt) == IF nxt = "idle" THEN z ELSE x
KEnd(nxt) == IF nxt = "idle" THEN 1 ELSE 0
\* With "hold" the cut holds each long row's buffer as it was at the cut's
\* position until the cut closes.
HeldAt == IF "hold" \in Fix THEN {ptr[p] : p \in LongP} ELSE {}

\* The windows the main thread has taken, seen by the kernel: their saved
\* copies and bytes. "freeearly" frees a window's at its close instead.
Gone == {e \in le : ent[e].w <= tk}
GoneB == {ent[e].b : e \in Gone}
Early == IF "freeearly" \in Plant THEN {e \in le : ent[e].w = wo} ELSE {}
EarlyB == {ent[e].b : e \in Early}
\* A buffer the cut held that is no longer current and no saved copy names.
Dead(H) == {b \in H : b \notin Cur /\ ~\E e \in le : ent[e].b = b}

Upd(old, new) == new

Init ==
  /\ buf = [b \in 1..NB |-> <<0, 0>>]
  /\ ptr = [p \in P |-> p]
  /\ mark = [p \in P |-> 0]
  /\ head = [p \in P |-> 0]
  /\ ent = [e \in 1..NE |-> NoEnt]
  /\ bit = [p \in P |-> FALSE]
  /\ csav = [p \in P |-> 0]
  /\ cut = "closed"
  /\ wo = 1
  /\ tk = 0
  /\ lb = P
  /\ le = {}
  /\ nb = NP
  /\ ne = 0
  /\ held = {}
  /\ kpc = "idle"
  /\ kp = 0
  /\ kf = FALSE
  /\ ks = 0
  /\ nedit = 0
  /\ ncut = 0
  /\ mpc = "idle"
  /\ mp = 0
  /\ m1 = 0
  /\ mo = 0
  /\ ms = 0
  /\ mw = <<0, 0>>
  /\ nread = 0
  /\ cpc = "idle"
  /\ ci = 0
  /\ co = 0
  /\ cw = <<0, 0>>
  /\ val = [p \in P |-> 0]
  /\ cval = [p \in P |-> 0]
  /\ tkval = [p \in P |-> 0]
  /\ cutval = [p \in P |-> 0]
  /\ msrc = "none"
  /\ mlook = FALSE
  /\ kfin = 0
  /\ nfin = 0
  /\ cn = 0

\* MUTATE-BEGIN

(***************************************************************************)
(* The kernel thread. An edit of place p: the first in the open window    *)
(* copies the place's facts and bytes into the window's saved bytes,      *)
(* links the copy to the older one, and only then sets the mark. While a  *)
(* cut is open, the first edit after its position copies the place into   *)
(* the cut's saved bytes and then sets the place's bit. Then the bytes,   *)
(* one word a store; a long row's first edit in a window writes a new     *)
(* buffer instead, and the old buffer becomes the saved copy.             *)
(***************************************************************************)
\* The first edit of p in the open window, a short row: its facts and a
\* copy of its bytes go into the window's saved bytes, linked to the older
\* copy. No other thread can reach that memory yet, so this is one step.
FirstShort(p) ==
  /\ kpc = "idle"                                               \* @rule line:between-steps
  /\ nedit < MaxEdit                                            \* env
  /\ p \notin LongP                                             \* env
  /\ mark[p] < wo                                               \* @rule line:first-in-window
  /\ buf' = [buf EXCEPT ![nb + 1] = buf[ptr[p]]]                \* @rule line:save-bytes
  /\ ent' = [ent EXCEPT ![ne + 1] = [pl |-> p, w |-> wo, om |-> mark[p], nx |-> head[p], b |-> nb + 1]]   \* @rule line:save-facts line:link-older
  /\ lb' = lb \cup {nb + 1}                                     \* env
  /\ le' = le \cup {ne + 1}                                     \* env
  /\ nb' = nb + 1                                               \* env
  /\ ne' = ne + 1                                               \* env
  /\ kpc' = "head"                                              \* @rule line:link-older
  /\ kp' = p                                                    \* @rule line:edit-place
  /\ kf' = TRUE                                                 \* @rule line:first-in-window
  /\ nedit' = nedit + 1                                         \* env
  /\ UNCHANGED <<ptr, mark, head, bit, csav, cut, wo, tk, held, ks, ncut, mv, cv, gv>>

\* The same, a long row: its facts; the buffer that holds its bytes now
\* becomes the saved copy's (the edit writes a new one, Swap).
FirstLong(p) ==
  /\ kpc = "idle"                                               \* @rule line:between-steps
  /\ nedit < MaxEdit                                            \* env
  /\ p \in LongP                                                \* env
  /\ mark[p] < wo                                               \* @rule line:first-in-window
  /\ ent' = [ent EXCEPT ![ne + 1] = [pl |-> p, w |-> wo, om |-> mark[p], nx |-> head[p], b |-> ptr[p]]]   \* @rule line:old-buffer-saved line:link-older
  /\ le' = le \cup {ne + 1}                                     \* env
  /\ ne' = ne + 1                                               \* env
  /\ kpc' = "head"                                              \* @rule line:link-older
  /\ kp' = p                                                    \* @rule line:edit-place
  /\ kf' = TRUE                                                 \* @rule line:first-in-window
  /\ nedit' = nedit + 1                                         \* env
  /\ UNCHANGED <<buf, ptr, mark, head, bit, csav, cut, wo, tk, lb, nb, held, ks, ncut, mv, cv, gv>>

\* A later edit in the same window copies nothing.
Again(p) ==
  /\ kpc = "idle"                                               \* @rule line:between-steps
  /\ nedit < MaxEdit                                            \* env
  /\ mark[p] >= wo                                              \* @rule line:again-in-window
  /\ kpc' = "cut"                                               \* @rule line:again-copies-nothing
  /\ kp' = p                                                    \* @rule line:edit-place
  /\ kf' = FALSE                                                \* @rule line:again-in-window
  /\ nedit' = nedit + 1                                         \* env
  /\ UNCHANGED <<shv, alv, ks, ncut, mv, cv, gv>>

\* The place names its newest saved copy (a fact word in the place).
Link ==
  /\ kpc = "head"                                               \* @rule line:link-older
  /\ head' = [head EXCEPT ![kp] = ne]                           \* @rule line:link-place
  /\ kpc' = AfterHead                                           \* @rule line:mark-after-save
  /\ UNCHANGED <<buf, ptr, mark, ent, bit, csav, cut, wo, tk, alv, kp, kf, ks, nedit, ncut, mv, cv, gv>>

\* Only then the mark: the newest window in which the kernel edited p.
Mark ==
  /\ kpc = "mark"                                               \* @rule line:mark-after-save
  /\ mark' = [mark EXCEPT ![kp] = wo]                           \* @rule line:mark-after-save
  /\ kpc' = AfterMark                                           \* @rule line:mark-after-save
  /\ kp' = KDone(kp, 0, AfterMark)                              \* env
  /\ kf' = KDone(kf, FALSE, AfterMark)                          \* env
  /\ kfin' = kfin + KEnd(AfterMark)                             \* env
  /\ UNCHANGED <<buf, ptr, head, ent, bit, csav, cut, wo, tk, alv, ks, nedit, ncut, mv, cv, val, cval, tkval, cutval, nfin, cn>>

\* ROWSTORE part 3: the first edit of p after the cut's position copies the
\* place into the cut's saved bytes.
CutSave ==
  /\ kpc = "cut"                                                \* @rule line:cut-save
  /\ cut = "open"                                               \* @rule line:cut-save
  /\ ~bit[kp]                                                   \* @rule line:cut-save-once
  /\ buf' = [buf EXCEPT ![nb + 1] = buf[ptr[kp]]]               \* @rule line:cut-save
  /\ csav' = [csav EXCEPT ![kp] = nb + 1]                       \* @rule line:cut-save
  /\ lb' = lb \cup {nb + 1}                                     \* env
  /\ nb' = nb + 1                                               \* env
  /\ kpc' = AfterCSave                                          \* @rule line:bit-after-save
  /\ UNCHANGED <<ptr, mark, head, ent, bit, cut, wo, tk, le, ne, held, kp, kf, ks, nedit, ncut, mv, cv, gv>>

CutSkip ==
  /\ kpc = "cut"                                                \* @rule line:cut-save
  /\ cut = "closed" \/ bit[kp]                                  \* @rule line:cut-save-once
  /\ kpc' = EditStep                                            \* @rule line:edit-after-marks
  /\ UNCHANGED <<shv, alv, kp, kf, ks, nedit, ncut, mv, cv, gv>>

\* And then the place's bit.
Bit ==
  /\ kpc = "bit"                                                \* @rule line:bit-after-save
  /\ bit' = [bit EXCEPT ![kp] = TRUE]                           \* @rule line:bit-after-save
  /\ kpc' = AfterBit                                            \* @rule line:edit-after-marks
  /\ kp' = KDone(kp, 0, AfterBit)                               \* env
  /\ kf' = KDone(kf, FALSE, AfterBit)                           \* env
  /\ kfin' = kfin + KEnd(AfterBit)                              \* env
  /\ UNCHANGED <<buf, ptr, mark, head, ent, csav, cut, wo, tk, alv, ks, nedit, ncut, mv, cv, val, cval, tkval, cutval, nfin, cn>>

\* The edit in place: a short row, or a long row's later edit in its window.
W1 ==
  /\ kpc = "w1"                                                 \* @rule line:edit-after-marks
  /\ buf' = [buf EXCEPT ![ptr[kp]][1] = nedit]                  \* @rule line:edit-bytes
  /\ kpc' = "w2"                                                \* @rule line:edit-bytes
  /\ UNCHANGED <<ptr, mark, head, ent, bit, csav, cut, wo, tk, alv, kp, kf, ks, nedit, ncut, mv, cv, gv>>

W2 ==
  /\ kpc = "w2"                                                 \* @rule line:edit-bytes
  /\ buf' = [buf EXCEPT ![ptr[kp]][2] = nedit]                  \* @rule line:edit-bytes
  /\ val' = [val EXCEPT ![kp] = nedit]                          \* env
  /\ kpc' = AfterEdit                                           \* @rule line:edit-bytes
  /\ kp' = KDone(kp, 0, AfterEdit)                              \* env
  /\ kf' = KDone(kf, FALSE, AfterEdit)                          \* env
  /\ kfin' = kfin + KEnd(AfterEdit)                             \* env
  /\ UNCHANGED <<ptr, mark, head, ent, bit, csav, cut, wo, tk, alv, ks, nedit, ncut, mv, cv, cval, tkval, cutval, nfin, cn>>

\* Long rows: the first edit in a window writes a new buffer, and then the
\* place names it. The old buffer is the saved copy's (FirstLong).
Swap ==
  /\ kpc = "swap"                                               \* @rule line:edit-after-marks
  /\ buf' = [buf EXCEPT ![nb + 1] = <<nedit, nedit>>]           \* @rule line:long-new-buffer
  /\ ptr' = [ptr EXCEPT ![kp] = nb + 1]                         \* @rule line:long-new-buffer
  /\ lb' = lb \cup {nb + 1}                                     \* env
  /\ nb' = nb + 1                                               \* env
  /\ val' = [val EXCEPT ![kp] = nedit]                          \* env
  /\ kpc' = AfterEdit                                           \* @rule line:long-new-buffer
  /\ kp' = KDone(kp, 0, AfterEdit)                              \* env
  /\ kf' = KDone(kf, FALSE, AfterEdit)                          \* env
  /\ kfin' = kfin + KEnd(AfterEdit)                             \* env
  /\ UNCHANGED <<mark, head, ent, bit, csav, cut, wo, tk, le, ne, held, ks, nedit, ncut, mv, cv, cval, tkval, cutval, nfin, cn>>

\* main-wake.1: the kernel closes the open window at a wake only once the
\* main thread has taken since the last wake.
Wake ==
  /\ kpc = "idle"                                               \* @rule line:between-steps
  /\ wo < MaxWin                                                \* env
  /\ ks >= wo - 1                                               \* @rule main-wake.1
  /\ wo' = wo + 1                                               \* @rule line:close-window
  /\ cval' = val                                                \* env
  /\ le' = le \ Early                                           \* env
  /\ lb' = lb \ EarlyB                                          \* env
  /\ UNCHANGED <<buf, ptr, mark, head, ent, bit, csav, cut, tk, nb, ne, held, kv, mv, cv, val, tkval, cutval, kfin, nfin, cn>>

\* The kernel sees a take (it loads the main thread's word) and frees the
\* saved bytes of every window taken. With "hold", not a buffer the cut
\* holds.
See ==
  /\ kpc = "idle"                                               \* @rule line:between-steps
  /\ ks < tk                                                    \* @rule line:see-take
  /\ ks' = tk                                                   \* @rule line:see-take
  /\ le' = le \ Gone                                            \* @rule line:free-taken
  /\ lb' = lb \ (GoneB \ held)                                  \* @rule line:free-taken line:hold
  /\ UNCHANGED <<shv, nb, ne, held, kpc, kp, kf, nedit, ncut, mv, cv, gv>>

\* ROWSTORE part 3: a cut opens between two kernel steps, at the applied
\* position; every bit is clear. The cut reader starts at place 1.
COpen ==
  /\ kpc = "idle"                                               \* @rule line:between-steps
  /\ cut = "closed"                                             \* @rule line:one-cut
  /\ ncut < MaxCut                                              \* env
  /\ cpc = "idle"                                               \* env
  /\ cut' = "open"                                              \* @rule line:cut-open
  /\ held' = HeldAt                                             \* @rule line:hold
  /\ cpc' = CutAt(1)                                            \* env
  /\ ci' = 1                                                    \* env
  /\ ncut' = ncut + 1                                           \* env
  /\ cutval' = val                                              \* env
  /\ cn' = 0                                                    \* env
  /\ UNCHANGED <<buf, ptr, mark, head, ent, bit, csav, wo, tk, lb, le, nb, ne, kpc, kp, kf, ks, nedit, mv, co, cw, val, cval, tkval, kfin, nfin>>

\* The cut closes when its reader is done: its saved bytes go, its bits
\* clear, and the buffers it held go if nothing else names them.
CClose ==
  /\ kpc = "idle"                                               \* @rule line:between-steps
  /\ cut = "open"                                               \* @rule line:cut-close
  /\ cpc = "done"                                               \* @rule line:cut-close
  /\ cut' = "closed"                                            \* @rule line:cut-close
  /\ bit' = [p \in P |-> FALSE]                                 \* @rule line:cut-close
  /\ csav' = [p \in P |-> 0]                                    \* @rule line:cut-close
  /\ lb' = lb \ ({csav[p] : p \in P} \cup Dead(held))           \* @rule line:cut-free
  /\ held' = {}                                                 \* @rule line:hold
  /\ cpc' = "idle"                                              \* env
  /\ ci' = 0                                                    \* env
  /\ UNCHANGED <<buf, ptr, mark, head, ent, wo, tk, le, nb, ne, kv, mv, co, cw, gv>>

(***************************************************************************)
(* The main thread. A take takes every closed window. A read of place p,  *)
(* as of the last take: look at the mark; if it names a window not taken, *)
(* follow the saved copies back to the oldest made since the take.        *)
(* Otherwise copy the place, one word a load, and look at the mark again; *)
(* if it changed, read the saved copy as before.                          *)
(***************************************************************************)
\* main-wake.1: the main thread waits for its wake and never polls.
Take ==
  /\ mpc = "idle"                                               \* @rule line:reader-between-reads
  /\ tk < wo - 1                                                \* @rule main-wake.1
  /\ tk' = wo - 1                                               \* @rule line:take-all
  /\ tkval' = cval                                              \* env
  /\ UNCHANGED <<buf, ptr, mark, head, ent, bit, csav, cut, wo, alv, kv, mv, cv, val, cval, cutval, kfin, nfin, cn>>

ReadOld(p) ==
  /\ mpc = "idle"                                               \* @rule line:reader-between-reads
  /\ nread < MaxRead                                            \* env
  /\ mark[p] <= tk                                              \* @rule row-store.3 look
  /\ mpc' = CopyAt(p)                                           \* @rule row-store.3 copy
  /\ mp' = p                                                    \* @rule line:read-place
  /\ m1' = mark[p]                                              \* @rule line:second-look
  /\ mo' = p                                                    \* @rule row-store.3 copy
  /\ nread' = nread + 1                                         \* env
  /\ UNCHANGED <<shv, alv, kv, ms, mw, msrc, mlook, cv, gv>>

ReadNew(p) ==
  /\ mpc = "idle"                                               \* @rule line:reader-between-reads
  /\ nread < MaxRead                                            \* env
  /\ mark[p] > tk                                               \* @rule row-store.3 look
  /\ mpc' = "head"                                              \* @rule line:follow-saved
  /\ mp' = p                                                    \* @rule line:read-place
  /\ nread' = nread + 1                                         \* env
  /\ UNCHANGED <<shv, alv, kv, m1, mo, ms, mw, msrc, mlook, cv, gv>>

\* The copy: the place's buffer (a fact word), then its two words.
MPtr ==
  /\ mpc = "c0"                                                 \* @rule row-store.3 copy
  /\ mo' = ptr[mp]                                              \* @rule row-store.3 copy
  /\ mpc' = "c1"                                                \* @rule row-store.3 copy
  /\ UNCHANGED <<shv, alv, kv, mp, m1, ms, mw, nread, msrc, mlook, cv, gv>>

MC1 ==
  /\ mpc = "c1"                                                 \* @rule row-store.3 copy
  /\ mw' = [mw EXCEPT ![1] = buf[mo][1]]                        \* @rule row-store.3 copy
  /\ mpc' = "c2"                                                \* @rule row-store.3 copy
  /\ UNCHANGED <<shv, alv, kv, mp, m1, mo, ms, nread, msrc, mlook, cv, gv>>

MC2 ==
  /\ mpc = "c2"                                                 \* @rule row-store.3 copy
  /\ mw' = [mw EXCEPT ![2] = buf[mo][2]]                        \* @rule row-store.3 copy
  /\ mpc' = AfterCopy                                           \* @rule line:second-look
  /\ msrc' = "place"                                            \* env
  /\ UNCHANGED <<shv, alv, kv, mp, m1, mo, ms, nread, mlook, cv, gv>>

\* The second look: the mark as the first look saw it, so the copy holds.
MSame ==
  /\ mpc = "look2"                                              \* @rule line:second-look
  /\ mark[mp] = m1                                              \* @rule line:second-look
  /\ mpc' = "got"                                               \* @rule line:second-look
  /\ UNCHANGED <<shv, alv, kv, mp, m1, mo, ms, mw, nread, msrc, mlook, cv, gv>>

\* It changed: the kernel began an edit during the copy.
MChanged ==
  /\ mpc = "look2"                                              \* @rule line:second-look
  /\ mark[mp] # m1                                              \* @rule line:second-look
  /\ mpc' = "head"                                              \* @rule line:second-look
  /\ mlook' = TRUE                                              \* env
  /\ UNCHANGED <<shv, alv, kv, mp, m1, mo, ms, mw, nread, msrc, cv, gv>>

\* Follow the saved copies: the newest first (a fact word in the place).
MHead ==
  /\ mpc = "head"                                               \* @rule line:follow-saved
  /\ ms' = head[mp]                                             \* @rule line:follow-saved
  /\ mpc' = "entry"                                             \* @rule line:follow-saved
  /\ UNCHANGED <<shv, alv, kv, mp, m1, mo, mw, nread, msrc, mlook, cv, gv>>

\* A copy whose own mark names a window not taken: go to the older one.
MBack ==
  /\ mpc = "entry"                                              \* @rule line:follow-saved
  /\ ent[ms].om > tk                                            \* @rule line:oldest-since-take
  /\ ms' = ent[ms].nx                                           \* @rule line:follow-saved
  /\ UNCHANGED <<shv, alv, kv, mpc, mp, m1, mo, mw, nread, msrc, mlook, cv, gv>>

\* The oldest copy made since the take: read its bytes.
MHit ==
  /\ mpc = "entry"                                              \* @rule line:follow-saved
  /\ ent[ms].om <= tk                                           \* @rule line:oldest-since-take
  /\ mw' = buf[ent[ms].b]                                       \* @rule line:read-saved
  /\ mpc' = "got"                                               \* @rule line:read-saved
  /\ msrc' = IF ent[ms].w < wo THEN "closed" ELSE "open"        \* env
  /\ UNCHANGED <<shv, alv, kv, mp, m1, mo, ms, nread, mlook, cv, gv>>

\* The read is done; its own words go back to their start.
MDone ==
  /\ mpc = "got"                                                \* @rule line:reader-between-reads
  /\ mpc' = "idle"                                              \* @rule line:reader-between-reads
  /\ mp' = 0                                                    \* env
  /\ m1' = 0                                                    \* env
  /\ mo' = 0                                                    \* env
  /\ ms' = 0                                                    \* env
  /\ mw' = <<0, 0>>                                             \* env
  /\ msrc' = "none"                                             \* env
  /\ mlook' = FALSE                                             \* env
  /\ nfin' = nfin + 1                                           \* env
  /\ UNCHANGED <<shv, alv, kv, nread, cv, val, cval, tkval, cutval, kfin, cn>>

(***************************************************************************)
(* The cut reader goes through the places in order. A place whose bit is  *)
(* set is read from the cut's saved copy. Any other is copied, and then   *)
(* the bit is looked at again, as in part 2.                              *)
(***************************************************************************)
CPtr ==
  /\ cpc = "c0"                                                 \* @rule row-store.5 copy
  /\ co' = ptr[ci]                                              \* @rule row-store.5 copy
  /\ cpc' = AfterCPtr                                           \* @rule row-store.5 copy
  /\ UNCHANGED <<shv, alv, kv, mv, ci, cw, gv>>

CLookSet ==
  /\ cpc = "look"                                               \* @rule row-store.5 look
  /\ bit[ci]                                                    \* @rule row-store.5 look
  /\ cpc' = "saved"                                             \* @rule row-store.5 look
  /\ UNCHANGED <<shv, alv, kv, mv, ci, co, cw, gv>>

CLookClear ==
  /\ cpc = "look"                                               \* @rule row-store.5 look
  /\ ~bit[ci]                                                   \* @rule row-store.5 look
  /\ cpc' = CopyFrom(ci)                                        \* @rule row-store.5 copy
  /\ co' = CoAt                                                 \* @rule row-store.5 copy
  /\ UNCHANGED <<shv, alv, kv, mv, ci, cw, gv>>

CC1 ==
  /\ cpc = "c1"                                                 \* @rule row-store.5 copy
  /\ cw' = [cw EXCEPT ![1] = buf[co][1]]                        \* @rule row-store.5 copy
  /\ cpc' = "c2"                                                \* @rule row-store.5 copy
  /\ UNCHANGED <<shv, alv, kv, mv, ci, co, gv>>

CC2 ==
  /\ cpc = "c2"                                                 \* @rule row-store.5 copy
  /\ cw' = [cw EXCEPT ![2] = buf[co][2]]                        \* @rule row-store.5 copy
  /\ cpc' = AfterCCopy                                          \* @rule line:cut-second-look
  /\ UNCHANGED <<shv, alv, kv, mv, ci, co, gv>>

CSame ==
  /\ cpc = "look2"                                              \* @rule line:cut-second-look
  /\ ~bit[ci]                                                   \* @rule line:cut-second-look
  /\ cpc' = "got"                                               \* @rule line:cut-second-look
  /\ UNCHANGED <<shv, alv, kv, mv, ci, co, cw, gv>>

CSetNow ==
  /\ cpc = "look2"                                              \* @rule line:cut-second-look
  /\ bit[ci]                                                    \* @rule line:cut-second-look
  /\ cpc' = "saved"                                             \* @rule line:cut-second-look
  /\ UNCHANGED <<shv, alv, kv, mv, ci, co, cw, gv>>

CSaved ==
  /\ cpc = "saved"                                              \* @rule row-store.5 saved
  /\ cw' = buf[csav[ci]]                                        \* @rule row-store.5 saved
  /\ cpc' = "got"                                               \* @rule row-store.5 saved
  /\ UNCHANGED <<shv, alv, kv, mv, ci, co, gv>>

CNext ==
  /\ cpc = "got"                                                \* @rule line:cut-in-order
  /\ ci < NP                                                    \* @rule line:cut-in-order
  /\ ci' = ci + 1                                               \* @rule line:cut-in-order
  /\ cpc' = CutAt(ci + 1)                                       \* @rule line:cut-in-order
  /\ co' = 0                                                    \* env
  /\ cw' = <<0, 0>>                                             \* env
  /\ cn' = cn + 1                                               \* env
  /\ UNCHANGED <<shv, alv, kv, mv, val, cval, tkval, cutval, kfin, nfin>>

CEnd ==
  /\ cpc = "got"                                                \* @rule line:cut-in-order
  /\ ci >= NP                                                   \* @rule line:cut-in-order
  /\ cpc' = "done"                                              \* @rule line:cut-close
  /\ co' = 0                                                    \* env
  /\ cw' = <<0, 0>>                                             \* env
  /\ cn' = cn + 1                                               \* env
  /\ UNCHANGED <<shv, alv, kv, mv, ci, val, cval, tkval, cutval, kfin, nfin>>

\* MUTATE-END

Begin(p) == FirstShort(p) \/ FirstLong(p) \/ Again(p)
KMid == Link \/ Mark \/ CutSave \/ CutSkip \/ Bit \/ W1 \/ W2 \/ Swap
Kernel == (\E p \in P : Begin(p)) \/ KMid \/ Wake \/ See \/ COpen \/ CClose
MMid == MPtr \/ MC1 \/ MC2 \/ MSame \/ MChanged \/ MHead \/ MBack \/ MHit \/ MDone
Main == Take \/ (\E p \in P : ReadOld(p) \/ ReadNew(p)) \/ MMid
CMid == CPtr \/ CLookSet \/ CLookClear \/ CC1 \/ CC2 \/ CSame \/ CSetNow \/ CSaved \/ CNext \/ CEnd
Next == Kernel \/ Main \/ CMid

Spec == Init /\ [][Next]_vars

(***************************************************************************)
(* Properties.                                                             *)
(***************************************************************************)
Pcs == {"idle", "head", "mark", "cut", "bit", "w1", "w2", "swap"}
TypeOK ==
  /\ buf \in [1..NB -> (0..MaxEdit) \X (0..MaxEdit)]
  /\ ptr \in [P -> 1..NB]
  /\ mark \in [P -> 0..MaxWin]
  /\ head \in [P -> 0..NE]
  /\ bit \in [P -> BOOLEAN]
  /\ csav \in [P -> 0..NB]
  /\ cut \in {"open", "closed"}
  /\ wo \in 1..MaxWin
  /\ tk \in 0..MaxWin
  /\ ks \in 0..MaxWin
  /\ lb \subseteq 1..NB
  /\ le \subseteq 1..NE
  /\ held \subseteq 1..NB
  /\ nb \in NP..NB
  /\ ne \in 0..NE
  /\ kpc \in Pcs
  /\ kp \in 0..NP
  /\ mp \in 0..NP
  /\ mo \in 0..NB
  /\ ms \in 0..NE
  /\ ci \in 0..NP
  /\ co \in 0..NB
  /\ mpc \in {"idle", "c0", "c1", "c2", "look2", "head", "entry", "got"}
  /\ cpc \in {"idle", "c0", "look", "c1", "c2", "look2", "saved", "got", "done"}

\* row-store.3: every read by the main thread returns the place's value as
\* of the end of the last window it took.
MainReadRight == mpc = "got" => mw = <<tkval[mp], tkval[mp]>>

\* row-store.5 (ROWSTORE part 3): every cut read returns the place's value
\* at the cut's position.
CutReadRight == cpc = "got" => cw = <<cutval[ci], cutval[ci]>>

\* No read touches freed bytes: no reader's next load is from a buffer or
\* a saved copy that has been freed.
NoFreedTouch ==
  /\ mpc \in {"c1", "c2"} => mo \in lb
  /\ mpc = "entry" => (ms \in le /\ (ent[ms].om <= tk => ent[ms].b \in lb))
  /\ cpc \in {"c1", "c2"} => co \in lb
  /\ cpc = "saved" => csav[ci] \in lb
  /\ Cur \subseteq lb

\* The kernel never waits for a reader, and a read never waits for the
\* kernel: in every state, a thread in the middle of its work can take its
\* next step, whatever the others are doing.
KernelGoes ==
  /\ kpc # "idle" => ENABLED <<KMid>>_vars
  /\ (kpc = "idle" /\ nedit < MaxEdit) => \A p \in P : ENABLED <<Begin(p)>>_vars
MainGoes ==
  /\ mpc # "idle" => ENABLED <<MMid>>_vars
  /\ (mpc = "idle" /\ nread < MaxRead) => \A p \in P : ENABLED <<ReadOld(p) \/ ReadNew(p)>>_vars
CutGoes == cpc \notin {"idle", "done"} => ENABLED <<CMid>>_vars

\* ROWSTORE: a read may need at most two saved copies of a place, one in
\* the closed window and one in the open one; and a read loads only copies
\* made since its take.
TwoCopies ==
  /\ \A p \in P : Cardinality({e \in le : ent[e].pl = p /\ ent[e].w > tk}) <= 2
  /\ mpc = "entry" => (ms \in DOMAIN ent /\ ent[ms].w > tk)

\* Memory is bounded: saved bytes of at most the closed window not yet seen
\* taken and the open one, one copy a place each; the cut's, at most one a
\* place, and the long-row buffers it holds; nothing else.
MemBound ==
  /\ wo - 1 <= ks + 1
  /\ \A e \in le : ent[e].w > ks
  /\ \A e, f \in le : (e # f /\ ent[e].pl = ent[f].pl) => ent[e].w # ent[f].w
  /\ lb \subseteq Cur \cup {ent[e].b : e \in le} \cup {csav[p] : p \in P} \cup held
  /\ Cardinality(held) <= Cardinality(LongP)
  /\ cut = "closed" => (held = {} /\ \A p \in P : csav[p] = 0 /\ ~bit[p])

\* ROWSTORE part 3: the cut reader reads each place once, in order, and is
\* done only when it has read them all.
CutWhole ==
  /\ cn <= NP
  /\ cpc \notin {"idle", "done"} => ci = cn + 1
  /\ cpc = "done" => cn = NP

\* At rest (no step can run): every thread is idle, every bound is spent,
\* every edit and read begun has ended, every closed window has been taken
\* and seen, and the only saved bytes left are the open window's.
AtRest == ~ENABLED <<Next>>_vars
NoStuck ==
  AtRest =>
    /\ kpc = "idle" /\ mpc = "idle" /\ cpc = "idle" /\ cut = "closed"
    /\ nedit = MaxEdit /\ nread = MaxRead /\ ncut = MaxCut /\ wo = MaxWin
    /\ kfin = MaxEdit /\ nfin = MaxRead
    /\ tk = wo - 1 /\ ks = tk
    /\ \A e \in le : ent[e].w = wo
    /\ lb = Cur \cup {ent[e].b : e \in le}
    /\ held = {}

(***************************************************************************)
(* Reach checks: each says a goal is never reached; TLC must find it      *)
(* violated.                                                               *)
(***************************************************************************)
\* A main read that needed the closed window's saved copy.
NoClosedCopy == ~(mpc = "got" /\ msrc = "closed")
\* A main read that needed the open window's saved copy, by its second look.
NoOpenByLook == ~(mpc = "got" /\ msrc = "open" /\ mlook)
\* A main read that used the closed window's copy while the open window
\* also holds one: it walked past the newer copy to the older.
NoWalkBack == ~(mpc = "got" /\ msrc = "closed" /\ \E e \in le : ent[e].pl = mp /\ ent[e].w = wo)
\* A torn copy (two words of two edits), which the second look throws away.
NoTorn == ~(mpc = "look2" /\ mw[1] # mw[2])
\* A cut read of a place edited after the cut opened.
NoCutEdited == ~(cpc = "got" /\ val[ci] # cutval[ci])
\* A window's saved bytes freed.
NoFreedWindow == ~(\E e \in 1..ne : e \notin le)
\* A place with two saved copies made since the take.
NoTwo == ~(\E p \in P : Cardinality({e \in le : ent[e].pl = p /\ ent[e].w > tk}) = 2)
\* A long row's old buffer freed with its window.
NoLongFreed == ~(\E e \in 1..ne : e \notin le /\ ent[e].pl \in LongP /\ ent[e].b \notin lb)
\* With "hold": the cut reader copies a buffer that only the cut keeps.
NoHeldUse == ~(cpc \in {"c1", "c2"} /\ co \in Dead(held))
=============================================================================
