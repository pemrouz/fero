# Planted mistakes

Made by `mutate.py` from `mutants.txt`. A mistake is caught when a safety property or DONE fails on a bound, or when a reach goal can no longer be reached.

**21 of 22 caught (95 %).**

| id | rule | the mistake | caught by | runs |
|---|---|---|---|---|
| m01 | `number.write` | a record's writes to one slot share one number | Invariant Lost is violated. (d-two) | 3, 3 s |
| m02 | `number.chain` | a send's first number is chained to nothing, not to the life's last number at the slot | Invariant Handled is violated. (d-drop) | 5, 5 s |
| m03 | `number.before` | a copy carries no number before | Invariant Handled is violated. (d-drop) | 5, 5 s |
| m07 | `marks.applied` | the marks are read with the uncommitted tail (srchi-marks.14) | Invariant NoStop is violated. (d-tail-lazy) | 11, 11 s |
| m34 | `done.read` | the cursor is one past the record the done mark names | Invariant Lost is violated. (d-short) | 1, 0 s |
| m35 | `done.read` | the cursor is read from the writes' own marks, the highest record written | Invariant Lost is violated. (d-short) | 1, 0 s |
| m36 | `done.read` | the done mark is not read, so every life starts at record 1, and after a cut a jump starts a life that expires again | the goal of reach-jump can no longer be reached | 18, 24 s |
| m31 | `done.landed` | a done mark goes before its own record's writes are answered | Invariant Lost is violated. (d-short) | 1, 1 s |
| m33 | `done.landed` | a done mark waits for its own record's writes, not for those of the records before it | Invariant Lost is violated. (d-short) | 1, 1 s |
| m15 | `fail.end` | a life whose copies are spent never ends | DONE fails (a deadlock) (d-drop) | 5, 5 s |
| m16 | `expire.when` | a life one record below the floor neither runs nor ends | DONE fails (a deadlock) (d-cut) | 6, 5 s |
| m17 | `expire.read` | the marks are not read again at `expired` (derive-loop.6) | Invariant NoStop is violated. (d-lag) | 7, 7 s |
| m18 | `expire.jump` | a life whose marks read again are exactly at the floor stops | Invariant NoStop is violated. (d-lag) | 7, 7 s |
| m19 | `expire.new` | no jump: a life told `expired` always stops | Invariant NoStop is violated. (d-lag) | 7, 7 s |
| m20 | `expire.caught` | at `expired` the marks are read from a copy that may lag | Invariant NoStop is violated. (d-lag) | 7, 7 s |
| m21 | `read.logend` | the leader judges against its committed log, not its log's end | Invariant Once is violated. (d-tail) | 10, 10 s |
| m22 | `take.rule` | a copy is taken whatever its number before | Invariant Handled is violated. (d-drop) | 5, 5 s |
| m23 | `take.rule` | a copy at the high mark is taken again | Invariant Once is violated. (d-short) | 1, 1 s |
| m24 | `refuse.first` | a refusal on the row is never logged | Invariant Stand is violated. (d-refuse) | 9, 9 s |
| m25 | `answer.commit` | the issuer learns a take when it is appended, not when it commits | DONE fails (a deadlock) (d-tail) | 10, 10 s |
| m26 | `repeat.commit` | a repeat is answered before the high mark's entry commits | Invariant Answer is violated. (d-tail) | 10, 10 s |
| m27 | `repeat.kept` | every repeat is told the kept answer, also where its number has no entry | **not caught** | 23, 26 s |
