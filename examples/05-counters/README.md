# 05: counters

Three buyers take tea from one shelf at the same time. No count is lost, and nobody buys a tea that
is not there.

```sh
node server.ts      # terminal 1: puts 60 teas on the shelf
node buyer.ts       # terminals 2, 3 and 4
```

Each buyer takes one about three times a second, and ends when the shelf is empty:

```text the end of a buyer
bought one, 2 left
bought one, 0 left
none left: I bought 20
```

To fill the shelf again, start the server again.

## What to look at

- `op.incr(-1, { min: 0 })` does not send a number. It sends "take one, but never go below 0", and
  the server works it out, one buyer after the other. The answer's `value` is the new count.
- Below `min`, or above `max`, the write is refused `conflict` and nothing changes.
- Compare `stock.set(stock - 1)`: two buyers who read 5 both write 4, and one sale is lost.
- `op.max(x)` and `op.min(x)` keep the larger or the smaller of what is there and `x`: a high
  score, a lowest price.
- The server writes too, as `shop.set(['tea'], { stock: 60 })`: on a server you write with
  `shop.set(path, value)`, and a path is a list, the key first.
