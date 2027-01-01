# 43: seats for a show

A buyer holds up to four seats for 20 seconds and pays for all of them or none. No seat is sold
twice, and a hold nobody pays for goes by itself, even if the buyer or a server dies.

```sh
fero run --servers 3  # terminal 1
node buyer.ts ann     # terminal 2
node buyer.ts bob     # terminal 3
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

Now ann types `pay`, and the seats are sold: `A1 ann  A2 ann`. Or ann types `drop`, or `more` for 20
more seconds. If ann does nothing, or closes the terminal, the seats are free again in
20 seconds.

`fero ls shows` shows which server leads `shows/0`, where this show is, and its pid. Kill it with
`kill -9`. The buyers go on in a second or two.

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
