# 43: seats for a show

A buyer holds up to four seats for 20 seconds and pays for all of them or none. No seat is sold
twice, and a hold nobody pays for goes by itself, even if the buyer or a server dies.

```sh
node server.ts 1      # terminal 1
node server.ts 2      # terminal 2
node server.ts 3      # terminal 3
node buyer.ts ann     # terminal 4
node buyer.ts bob     # terminal 5
```

Type `hold A1 A2` as ann. Both buyers see the plan change: `-` is free, `ann?` is held by ann.

```text ann
A1 -  A2 -  A3 -  A4 -  B1 -  B2 -  B3 -  B4 -  C1 -  C2 -  C3 -  C4 -
A1 ann?  A2 ann?  A3 -  A4 -  B1 -  B2 -  B3 -  B4 -  C1 -  C2 -  C3 -  C4 -
you hold A1 A2
```

Type `hold A2 A3` as bob. A2 is taken, so bob gets neither:

```text bob
no hold: conflict
```

Now ann types `pay`, and the seats are hers: `A1 ann  A2 ann`. She can also type `drop`, or `more`
for 20 more seconds. If she does nothing, or closes her terminal, her seats are free again in
20 seconds.

Kill the server whose last line names `shows/0` with `kill -9` and its pid. The buyers go on in a
second or two. Start it again with the same command.

## What to look at

- A show is **one row**, with a field for each seat. A batch writes one row only, so this is what
  lets four seats change together.
- Each write of a batch has a guard, `if: { equals: ... }`. A seat must be free to be held, and
  held by you to be paid for. If one guard fails, nothing is written, and the code is `conflict`.
- The hold is a second row, in `holds`, with `{ ttl: '20s' }`. A ttl is a row's, never a field's.
  `more` is a `touch`: the same 20 seconds again.
- When a hold goes, the deriver in `server.ts` frees its seats. It works on when a server dies, and
  its guard leaves a seat alone that was sold in the meantime. So `pay` need not end the hold.
- The seats of a hold that ran out may come free one by one, since a deriver writes no batch.
- The limit of four is checked by the buyer's own program. fero has no rules of yours on the server
  for plain writes yet.
