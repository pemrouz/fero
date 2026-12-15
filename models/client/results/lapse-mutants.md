# Planted mistakes

Made by `mutate.py` from `lapse-mutants.txt`. A mistake is caught when a safety property fails on a bound, or when a reach goal can no longer be reached.

**16 of 20 caught (80 %).**

| id | rule | the mistake | caught by | runs |
|---|---|---|---|---|
| m01 | `line:send-open` | a copy of a write goes whatever its state: before it is made, or after its answer | Invariant OnceEach is violated. (lapse-small-group) | 1, 3 s |
| m02 | `presence-rows.1` | the session's register and renews are never sent | the goal of lapse-reach-lapselost can no longer be reached | 2, 0 s |
| m03 | `line:write-done` | any answer to a write ends it done, a `lapsed` one too | the goal of lapse-reach-refused can no longer be reached | 7, 147 s |
| m04 | `line:match-renew` | an answer to an ask of an older session is read as this session's | TIMEOUT on lapse-main-group | 8, 1232 s |
| m05 | `line:match-renew` | an answer to an older ask of the session is read as the answer to the ask open now | TIMEOUT on lapse-main-group | 8, 1251 s |
| m06 | `line:renew-next` | after its last renew is answered, the client sends that renew again | TIMEOUT on lapse-main-group | 8, 1248 s |
| m07 | `line:wait-answers` | at a conflict the client tells each open write unknown, as before the fix, and does not wait for its group's answer | Invariant NoTakeAfterTold is violated. (lapse-small-group) | 1, 1 s |
| m08 | `line:new-life` | after a conflict the client keeps the lapsed session for its next asks | the goal of lapse-reach-newlife can no longer be reached | 3, 15 s |
| m09 | `stream-numbers.7` | a copy of an ask already in the log is written again, not judged a repeat | Invariant SessOnce is violated. (lapse-small-group) | 1, 0 s |
| m10 | `line:renew-row` | a renew of a lapsed session is written, not refused conflict | the goal of lapse-reach-newlife can no longer be reached | 3, 20 s |
| m11 | `client-sessions.9` | a conflict rests on the commit point, not on the log end it read, so it can go before the lapse commits | Invariant ConflictCommitted is violated. (lapse-small-group) | 1, 0 s |
| m12 | `presence-rows.2` | the lapse writer lapses a session whose row it does not hold | Invariant SessOnce is violated. (lapse-small-group) | 1, 0 s |
| m13 | `line:s-commit-answer` | at a commit of #sessions every waiting answer goes, not only those resting on it | TIMEOUT on lapse-main-group | 8, 1244 s |
| m14 | `writer-judging.3` | a new leader of #sessions keeps the old leader's waiting answers and sends them at its own commits | Invariant RenewCommitted is violated. (lapse-small-group) | 1, 1 s |
| m15 | `line:apply-committed` | a server's copy of #sessions applies an entry that has not committed | Invariant TypeOK is violated. (lapse-small-group) | 1, 0 s |
| m16 | `line:g-repeat-first` | a copy of a write already in G's log is not judged a repeat | Invariant OnceEach is violated. (lapse-small-group) | 1, 0 s |
| m17 | `line:g-gone` | G's leader does not read the lapse in G's own log, only in its server's copy of #sessions | Invariant NoTakeAfterTold is violated. (lapse-small-group) | 1, 2 s |
| m18 | `line:g-write-gone` | G never writes the lapse into its own log | the goal of lapse-reach-fedunknown can no longer be reached | 4, 125 s |
| m19 | `line:g-commit-answer` | at a commit of G every waiting answer goes, `lapsed` before its entry commits among them | Invariant NoTakeAfterTold is violated. (lapse-main-group) | 8, 47 s |
| m20 | `line:g-loss-unknown` | a new leader of G keeps the old leader's waiting answers and sends them at its own commits | Invariant ToldNeverLands is violated. (lapse-small-group) | 1, 1 s |

## Probes: 1 of 1 not caught, as expected

Changes the design says are harmless in this world. They should NOT be caught.

| id | rule | the mistake | caught by | runs |
|---|---|---|---|---|
| x01 | `line:fence` | G's leader first waits until its server's copy of #sessions has applied #sessions' commit point, as "group" did before V5-54: G's own log decides what is told, so the wait only delays | not caught | 7, 713 s |
