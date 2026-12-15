----------------------------- MODULE LapseSame -----------------------------
\* For B's figure of the lapse part's planted mistakes (README, "Results on
\* V5-54's design"): whether a mistake not caught changes no step. Each
\* invariant holds in every state the unplanted model reaches if and only if
\* the planted line gives there what the line as written gives, so the planted
\* model's state graph is this one. Run one at a time on lapse-small-group.cfg,
\* with its INVARIANTS line set to that one name.
EXTENDS Lapse

\* m04 (line:match-renew): an older session's answer read as this one's.
E04 == \A m \in net : (m.t = "ar" /\ m.j = ren /\ rout) => m.s = sess
\* m05 (line:match-renew): an older renew's answer read as the one out now.
E05 == \A m \in net : (m.t = "ar" /\ m.s = sess /\ rout) => m.j = ren
\* m06 (line:renew-next): the last renew sent again after its answer.
E06 == \A m \in net : (m.t = "ar" /\ m.s = sess /\ m.j = ren /\ rout /\ m.code = "done") => ren # R
\* m13 (line:s-commit-answer): every waiting answer sent at a commit.
E13 == sc < Len(slog) => AnsS(swait \ Due(swait, sc + 1)) \subseteq (net \cup AnsS(Due(swait, sc + 1)))
=============================================================================
