# 12: changes

fero keeps every change, not only the newest rows. A client can read them from any point, such as
where it stopped last time.

```sh
node server.ts             # terminal 1
node stock.ts tea 10       # terminal 2
node stock.ts tea 7
node stock.ts tea 4
node news.ts
```

A row holds only its newest value, `4`. The news has them all:

```text news.ts
tea is 10
tea is 7
tea is 4
```

Now change more, and ask for the news again. With no number, `stock.ts` takes the row away:

```sh
node stock.ts tea 2
node stock.ts tea
node news.ts
```

It tells only what is new:

```text news.ts again
tea is 2
tea is gone
```

Run it once more, and there is `nothing new`.

## What to look at

- `stock.data.changes({ from, to })` is every change from one point to another, in a `for await`
  loop. `'earliest'` is the first change there is, and `'latest'` is now.
- Leave out `to` and the loop never ends: it waits for the next change. Leave out `from` too and it
  starts now.
- `changes.cursor` is the place after the last change the loop gave you. Here it is kept in fero
  too, in a row of `places`, so the news can run on another computer next time.
- The place is written after the news is told. If the program dies between the two, it tells the
  same news again next time, but it never misses any.
- One row's changes come in their order. Those of two rows may come in any order. `time` on each
  says when it was written.
- Ask one row and you can count back: `stock.data.tea.changes({ from: -3, to: 'latest' })` is its
  last three changes. What was written at the same moment counts as one, so there may be more.
- A live link ([02](../02-live/README.md)) is for showing how things are now. A slow one skips
  to the newest rows. `changes` skips nothing.
