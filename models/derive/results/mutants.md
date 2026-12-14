# Planted mistakes

Made by `mutate.py` from `mutants.txt`. A mistake is caught when a safety property or DONE fails on a bound, or when a reach goal can no longer be reached.

**28 of 29 caught (96 %).**

| id | rule | the mistake | caught by | runs |
|---|---|---|---|---|
| m01 | `number.write` | a record's writes to one slot share one number | DONE fails (a deadlock) (d-two) | 8, 223 s |
| m02 | `number.chain` | a send's first number is chained to nothing, not to the life's last number at the slot | Invariant Handled is violated. (d-drop) | 3, 18 s |
| m03 | `number.before` | a copy carries no number before | Invariant Handled is violated. (d-drop) | 3, 19 s |
| m04 | `joined.home` | J leaves out Q's join | Invariant Lost is violated. (d-drop) | 3, 37 s |
| m05 | `marks.lowest` | the cursor comes from the highest mark, not the lowest | Invariant Lost is violated. (d-bare) | 2, 3 s |
| m06 | `cursor.again` | the cursor is r, so record r counts as run (E-61's K09) | Invariant NoStop is violated. (d-bare) | 2, 2 s |
| m07 | `marks.applied` | the marks are read with the uncommitted tail (srchi-marks.14) | Invariant NoStop is violated. (d-tail) | 9, 383 s |
| m08 | `marks.kept` | the marks are read again after J, at the barrier, not kept from before the home row | Invariant Lost is violated. (d-twice) | 10, 490 s |
| m09 | `home.commit` | the barrier does not wait for the home row's commit | Invariant Lost is violated. (d-bare) | 2, 17 s |
| m10 | `barrier.wait` | J may be read one entry before the home row. *After its run:* that read leaves out the home row alone, which holds no join, so it is the design's read, and it stays here, not caught; m28 is what it meant | **not caught** | 16, 807 s |
| m11 | `record.joined` | the next record runs before the last one's joins are answered | DONE fails (a deadlock) (d-tail-gc) | 1, 1 s |
| m12 | `join.bare` | a join's bare mark names the record that needed the join, not the one before | Invariant Handled is violated. (d-tail-gc) | 1, 1 s |
| m13 | `join.commit` | a slot's writes go once its join is appended, before it commits. *After its first run:* no bound then caught it, since with two records a cursor cannot pass the record that joined; d-tail-gc3, written after, has three | Invariant Lost is violated. (d-tail-gc3) | 10, 472 s |
| m14 | `bare.after` | a bare mark pass goes before the record's joins are answered | Invariant NoStop is violated. (d-bare) | 2, 8 s |
| m15 | `fail.end` | a life whose copies are spent never ends | DONE fails (a deadlock) (d-tail-gc) | 1, 0 s |
| m16 | `expire.when` | a life one record below the floor neither runs nor ends | DONE fails (a deadlock) (d-cut) | 4, 58 s |
| m17 | `expire.read` | the marks are not read again at `expired` (derive-loop.6) | Invariant NoStop is violated. (d-bare) | 2, 5 s |
| m18 | `expire.jump` | a life whose marks read again are exactly at the floor stops | Invariant NoStop is violated. (d-bare) | 2, 5 s |
| m19 | `expire.new` | no jump: a life told `expired` always stops | Invariant NoStop is violated. (d-bare) | 2, 4 s |
| m20 | `expire.caught` | at `expired` the marks are read from a copy that may lag | Invariant NoStop is violated. (d-lag) | 5, 111 s |
| m21 | `read.logend` | the leader judges against its committed log, not its log's end | Invariant Once is violated. (d-tail) | 9, 424 s |
| m22 | `take.rule` | a copy is taken whatever its number before | Invariant Handled is violated. (d-drop) | 3, 29 s |
| m23 | `take.rule` | a copy at the high mark is taken again | Invariant Once is violated. (d-tail-gc) | 1, 1 s |
| m24 | `refuse.first` | a refusal on the row is never logged | Invariant Stand is violated. (d-refuse) | 7, 245 s |
| m25 | `answer.commit` | the issuer learns a take when it is appended, not when it commits | DONE fails (a deadlock) (d-tail) | 9, 318 s |
| m26 | `repeat.commit` | a repeat is answered before the high mark's entry commits | Invariant Answer is violated. (d-tail) | 9, 275 s |
| m27 | `repeat.kept` | every repeat is told the kept answer, also where its number has no entry | Invariant Answer is violated. (d-tail-gc) | 1, 1 s |
| m28 | `barrier.wait` | J may be read without the entry just before the home row (m10 as meant) | Invariant Lost is violated. (d-drop) | 3, 55 s |
| m29 | `marks.first` | no marks read at a life's start, so every life starts at record 1, and after a cut a jump starts a life that expires again | Invariant Ends is violated. (d-bare) | 2, 8 s |

## Probes: 2 of 2 not caught, as expected

Changes the design says are harmless in this world. They should NOT be caught.

| id | rule | the mistake | caught by | runs |
|---|---|---|---|---|
| x02 | `bare.idle` | bare marks go to the slots the record wrote too, chained after its writes | TIMEOUT on d-drop | 3, 1939 s |
| x03 | `barrier.wait` | J is read at the commit point, a copy that does not lag | not caught | 16, 950 s |
