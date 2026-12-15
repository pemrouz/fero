--------------------------- MODULE LapseMajority ---------------------------
\* The #sessions majority model, owed by slice 1 (BUILD 5 item 12; slices.json):
\* whether a plain write needs #sessions to have a majority. On V5-54's design
\* (Fence "group"), a write is judged in its own group with no read of #sessions,
\* and it goes before its session's register commits (the client page's pick 13).
\* Lapse.tla's safety properties are checked on every interleaving, those where
\* #sessions commits nothing among them (lapse-small-group, lapse-main-group).
\* This goal adds that such an interleaving reaches a write its client was told
\* done: TLC must find ReachNoMajority violated (lapse-reach-nomajority.cfg).
EXTENDS Lapse

\* A write told done while #sessions has committed nothing at all.
ReachNoMajority == ~(\E w \in Wr : wst[w].st = "done" /\ sc = 0)
=============================================================================
