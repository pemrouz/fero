# Planted mistakes

Made by `mutate.py` from `mutants.txt`. A mistake is caught when a safety property or `NoStuck` fails on a bound, or when a reach goal can no longer be reached.

**33 of 33 caught (100 %).**

| id | rule | the mistake | caught by | runs |
|---|---|---|---|---|
| m01 | `line:checked-open` | an open's hint counts as every resource's check on the link | Invariant CheckFirst is violated. (small) | 1, 1 s |
| m02 | `line:checked-write` | a write's check counts as every resource's check on the link | Invariant CheckFirst is violated. (small) | 1, 1 s |
| m03 | `line:checked-hint` | a link's own hint counts as every resource's check on the link | Invariant CheckFirst is violated. (small) | 1, 1 s |
| m04 | `line:check-once` | a check rides only the link's first ASK, of either resource | Invariant CheckFirst is violated. (small) | 1, 1 s |
| m05 | `line:check-once` | a write never carries the check | Invariant CheckFirst is violated. (small) | 1, 1 s |
| m06 | `line:fresh-checked` | a new link keeps the lost link's checks | Invariant CheckFirst is violated. (small) | 1, 1 s |
| m07 | `line:fresh-known` | a new link keeps the lost link's answered checks | Invariant CheckFirst is violated. (small) | 1, 0 s |
| m08 | `line:known` | one resource's answered check lets every resource's SUB go | Invariant CheckFirst is violated. (small) | 1, 1 s |
| m09 | `line:known` | an answered check is not kept, so the SUB waits for ever | Invariant NoStuck is violated. (small) | 1, 1 s |
| m10 | `line:sub-after-answer` | a SUB goes with no check answered on its link | Invariant CheckFirst is violated. (small) | 1, 1 s |
| m11 | `line:sub-after-answer` | a SUB goes once any resource's check is answered on the link | Invariant CheckFirst is violated. (small) | 1, 1 s |
| m12 | `line:take-id` | field 12's id goes to the other resource, not the ask's | Invariant OwnId is violated. (small) | 1, 0 s |
| m13 | `line:own-failure` | a failed check fails every open still out on the link | Invariant OwnFault is violated. (small) | 1, 1 s |
| m14 | `line:own-stop` | a refused link hint stops every subscription waiting on the link | Invariant OwnFault is violated. (small) | 1, 1 s |
| m15 | `line:sub-number` | SUBs numbered per resource, not per link: both are 0 | Invariant OwnPicture is violated. (small) | 1, 1 s |
| m16 | `line:ask-number-write` | a write takes no ask number of its own | Invariant OwnAnswer is violated. (small) | 1, 1 s |
| m17 | `line:ask-number-hint` | a link's own hint takes no ask number of its own | Invariant OwnAnswer is violated. (small) | 1, 1 s |
| m18 | `line:ask-number-open` | an open's hint takes no ask number of its own | Invariant OwnAnswer is violated. (small) | 1, 0 s |
| m19 | `line:relay-ended` | a lost link does not end its relay entries: a late answer comes on the next link | Invariant Matched is violated. (small) | 1, 1 s |
| m20 | `line:again-open` | an open's hint out on a lost link does not go again | Invariant NoStuck is violated. (small) | 1, 1 s |
| m21 | `line:again-write` | a write out on a lost link does not go again | Invariant NoStuck is violated. (small) | 1, 1 s |
| m22 | `line:again-sub` | a live subscription does not subscribe again on the next link | Invariant NoStuck is violated. (small) | 1, 1 s |
| m23 | `line:again-sub` | a subscription waiting on a lost link's hint does not go again | Invariant NoStuck is violated. (deep) | 2, 4 s |
| m24 | `line:check` | a check passes on a server that does not hold the resource | Invariant TrueCheck is violated. (small) | 1, 0 s |
| m25 | `line:f12-on-pass` | field 12 describes the other resource, not the ask's | Invariant OwnId is violated. (small) | 1, 0 s |
| m26 | `line:f12-on-pass` | an answer to a passed check carries no field 12 | Invariant OwnFault is violated. (small) | 1, 1 s |
| m27 | `line:relay-keeps` | a relay entry keeps the wrong resource: the relayed field 12 describes the other one | Invariant OwnId is violated. (small) | 1, 1 s |
| m28 | `line:commit-f12` | no answer to a write carries field 12, direct or relayed | the goal of reach-relayed can no longer be reached | 4, 11 s |
| m29 | `line:commit-f12` | field 12 rides a write's answer only when the linked server leads, not a relayed one | the goal of reach-relayed can no longer be reached | 4, 11 s |
| m30 | `line:sub-after-answer` | a SUB goes once its resource's check rode an ASK on the link, before the answer | Invariant SubAfterAnswer is violated. (small) | 1, 1 s |
| m31 | `line:known-only-f12` | any done answer counts as its resource's check answered, field 12 or not | Invariant SubAfterAnswer is violated. (mid) | 3, 10 s |
| m32 | `line:sub-id` | a SUB names the other resource's id once that one is answered on the link | Invariant OwnId is violated. (small) | 1, 1 s |
| m33 | `line:write-id` | a write with no check names the other resource's id once that one is answered on the link | Invariant OwnId is violated. (small) | 1, 1 s |

## Probes: 3 of 3 not caught, as expected

Changes the design says are harmless in this world. They should NOT be caught.

| id | rule | the mistake | caught by | runs |
|---|---|---|---|---|
| x01 | `line:check-id` | the check does not compare field 3 with the name: the client sends zero on a hint and the id it learned on a write, so they never differ here | not caught | 7, 13 s |
| x02 | `line:by-id` | an ask with no check is not refused by field 3: the model's servers know every resource's leader, so the copy is forwarded to a server that holds it; the real Node knows no leader of a resource it does not hold | not caught | 7, 15 s |
| x03 | `line:sub-held` | a SUB of a resource the server does not hold gets a picture: no SUB reaches a server before its resource's check passed there | not caught | 7, 12 s |
