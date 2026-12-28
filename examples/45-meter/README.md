# 45: meter

Twenty devices send thousands of small readings a second. The servers add them up by device and
minute, and raise an alert when a device passes its limit. The readings themselves are not kept.

```sh
fero run --copies 3   # terminal 1
node board.ts         # terminal 2: this minute's units, and the alerts
node devices.ts       # terminal 3: 2,000 readings a second
```

```text the board
2027-03-01T12:04: 25688 units from 20 devices
2027-03-01T12:04: 29672 units from 20 devices
ALERT oven 2027-03-01T12:04: 2001 units, the limit is 2000
2027-03-01T12:04: 33655 units from 20 devices
```

Start more `devices.ts` in other terminals: they play the same devices, and the sums go up faster.

`fero ls readings` shows which server leads, and its pid. Kill it with `kill -9`. The devices wait a
moment, then go on. Then type `stop` in the devices' terminal. They print what they had an answer for:

```text the end
sent heater 2027-03-01T12:04: 5102
sent oven 2027-03-01T12:04: 5077
the end: answered 52100, failed 0
```

## What to look at

- `rows: false` makes `readings` a stream. An answer means the reading is safe on two servers, but
  no row is kept.
- `usage` is derived from `readings`. Its row `oven 2027-03-01T12:04` is the sum of one device in one
  minute. `op.incr` adds to it, and makes the row the first time.
- `{ from: reading }` is why each reading counts once. All three servers run the function, and one
  may die half way.
- The minute comes from the reading, not from the server's clock. So a late reading still goes to
  its own minute, and every server works out the same row.
- `alerts` is derived from `usage`: one derived resource can feed the next. The guard
  `{ absent: true }` keeps the first alert of a minute and refuses the rest.
- The `ttl` ends a sum or an alert an hour after its last write, so the rows do not pile up.
- The devices send 100 readings at once and wait for the answers. That is fast, and it slows down by
  itself while a leader is missing.
