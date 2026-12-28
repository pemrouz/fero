# 08: rows that end by themselves

A customer holds a tea while they look for their purse. If they never come back, the tea must be
free again, and nobody should have to remember that.

```sh
fero run            # terminal 1
node client.ts      # terminal 2: takes about 4 seconds
```

```text client.ts
ann holds the tea
bob has to wait: conflict
ann asks for more time
3 seconds in, the hold is { who: 'ann' }
4 seconds in, the hold is undefined
bob holds the tea
```

## What to look at

- `{ ttl: '2s' }` gives the row an end. After it, the row is removed, and everyone who watches it
  sees it go. Write `ms`, `s`, `m`, `h` or `d`, or a number of milliseconds.
- `hold.touch()` starts the same time again. `hold.touch({ ttl: '10s' })` gives another.
- `if: { absent: true }` is what makes it a hold: the first to come gets it.
- The server's clock decides, never a client's.
- Setting the whole row again without a `ttl` takes the end away. Changing one field, or `op.merge`,
  keeps it.
