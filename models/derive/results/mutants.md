# Planted mistakes

Made by `mutate.py` from `mutants.txt`. A mistake is caught when a safety property or DONE fails on a bound, or when a reach goal can no longer be reached.

**31 of 32 caught (96 %).**

| id | rule | the mistake | caught by | runs |
|---|---|---|---|---|
| m01 | `number.write` | a record's writes to one slot share one number | Invariant Lost is violated. (d-two) | 1, 3 s |
| m02 | `number.chain` | a send's first number is chained to nothing, not to the life's last number at the slot | Invariant Handled is violated. (d-drop) | 1, 2 s |
| m03 | `number.before` | a copy carries no number before | Invariant Handled is violated. (d-drop) | 1, 2 s |
| m04 | `joined.home` | J leaves out Q's join | Invariant Lost is violated. (d-drop) | 1, 5 s |
| m05 | `marks.lowest` | the cursor comes from the highest mark, not the lowest | Invariant Lost is violated. (d-bare) | 1, 3 s |
| m06 | `cursor.again` | the cursor is r, so record r counts as run (E-61's K09) | Invariant Lost is violated. (d-home) | 3, 236 s |
| m07 | `marks.applied` | the marks are read with the uncommitted tail (srchi-marks.14) | Invariant NoStop is violated. (d-tail) | 1, 12 s |
| m08 | `marks.kept` | the marks are read again after J, at the barrier, not kept from before the home row | Invariant Lost is violated. (d-twice) | 1, 3 s |
| m09 | `home.commit` | the barrier does not wait for the home row's commit | Invariant Lost is violated. (d-bare) | 1, 4 s |
| m10 | `barrier.wait` | J may be read one entry before the home row. *After its run:* that read leaves out the home row alone, which holds no join, so it is the design's read, and it stays here, not caught; m28 is what it meant | **not caught** | 16, 807 s |
| m11 | `record.joined` | the next record runs before the last one's joins are answered | Invariant Lost is violated. (d-tail-gc) | 1, 2 s |
| m12 | `join.bare` | a join's bare mark names the record that needed the join, not the one before | Invariant Handled is violated. (d-tail-gc) | 1, 2 s |
| m13 | `join.commit` | a slot's writes go once its join is appended, before it commits. *After its first run:* no bound then caught it, since with two records a cursor cannot pass the record that joined; d-tail-gc3, written after, has three | Invariant Lost is violated. (d-tail-gc3) | 1, 9 s |
| m14 | `bare.after` | a bare mark pass goes before the record's joins are answered | Invariant NoStop is violated. (d-bare) | 1, 6 s |
| m15 | `fail.end` | a life whose copies are spent never ends | DONE fails (a deadlock) (d-tail-gc) | 1, 1 s |
| m16 | `expire.when` | a life one record below the floor neither runs nor ends | DONE fails (a deadlock) (d-cut) | 1, 2 s |
| m17 | `expire.read` | the marks are not read again at `expired` (derive-loop.6) | Invariant NoStop is violated. (d-bare) | 1, 8 s |
| m18 | `expire.jump` | a life whose marks read again are exactly at the floor stops | Invariant NoStop is violated. (d-bare) | 1, 7 s |
| m19 | `expire.new` | no jump: a life told `expired` always stops | Invariant NoStop is violated. (d-bare) | 1, 8 s |
| m20 | `expire.caught` | at `expired` the marks are read from a copy that may lag | Invariant NoStop is violated. (d-lag) | 1, 5 s |
| m21 | `read.logend` | the leader judges against its committed log, not its log's end | Invariant Once is violated. (d-tail) | 1, 5 s |
| m22 | `take.rule` | a copy is taken whatever its number before | Invariant Handled is violated. (d-drop) | 1, 2 s |
| m23 | `take.rule` | a copy at the high mark is taken again | Invariant Once is violated. (d-tail-gc) | 1, 2 s |
| m24 | `refuse.first` | a refusal on the row is never logged | Invariant Stand is violated. (d-refuse) | 1, 6 s |
| m25 | `answer.commit` | the issuer learns a take when it is appended, not when it commits | DONE fails (a deadlock) (d-tail) | 1, 4 s |
| m26 | `repeat.commit` | a repeat is answered before the high mark's entry commits | Invariant Answer is violated. (d-tail) | 1, 4 s |
| m27 | `repeat.kept` | every repeat is told the kept answer, also where its number has no entry | Invariant Answer is violated. (d-tail-gc) | 1, 3 s |
| m28 | `barrier.wait` | J may be read without the entry just before the home row (m10 as meant) | Invariant Lost is violated. (d-drop) | 1, 6 s |
| m29 | `marks.first` | no marks read at a life's start, so every life starts at record 1, and after a cut a jump starts a life that expires again | Invariant Ends is violated. (d-bare) | 1, 70 s |
| m30 | `done.run` | a done mark goes before its record's joins are answered, while writes wait for them | Invariant Lost is violated. (d-tail-gc) | 1, 1 s |
| m31 | `done.landed` | a done mark goes before its own record's writes are answered | Invariant Lost is violated. (d-tail-gc) | 1, 2 s |
| m32 | `done.read` | the done mark is read from home's slot on the reader's stream, not from the done stream | Invariant Lost is violated. (d-tail-gc) | 1, 2 s |

## Probes: 2 of 2 not caught, as expected

Changes the design says are harmless in this world. They should NOT be caught.

| id | rule | the mistake | caught by | runs |
|---|---|---|---|---|
| x02 | `bare.idle` | bare marks go to the slots the record wrote too, chained after its writes | TIMEOUT on d-drop | 3, 1939 s |
| x03 | `barrier.wait` | J is read at the commit point, a copy that does not lag | not caught | 16, 950 s |
