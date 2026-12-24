# Question 25. What `touch()` with no ttl resets a row's end to

**Answered 2026-12-24 (see the end); open from 2026-12-24.** One question, yours under V5-40: it is a byte shape and a form users write.

API.md says `touch()` keeps a row's value and resets its ttl. A record holds a row's end as a time (SHAPES 5.2 field 12), not the length it came from, so no copy knows the length. So `touch()` with no ttl is refused `bad-arg` today ([SURFACE](../SURFACE.md) 5.13 pick 7, 7.3 item 26), while `touch({ ttl: '30s' })` works.

The use it is for is a heartbeat:

```ts
await presence.data[me].set(state, { ttl: '30s' })
setInterval(() => presence.data[me].touch(), 10_000)   // today: bad-arg
```

When it is due: now. Nothing built waits on it, and the form stays `bad-arg` until it is answered. The rows rule (`rows: { ttl }`, later in this slice) is framed after it, since B leans on it. Silence is never a yes.

## A (recommended): each record that sets an end keeps its length

A record that sets an end also carries the length it came from, a new field after field 12, only when field 12 is there. The leader keeps each row's length beside its end. `touch()` resets the end to writer time now plus that length. On a row with no end it is refused `bad-arg`, as now, until the rows rule gives one.

The case for it: it does what API.md promises, exactly, on every copy and after a new leader takes over. Rows with no ttl cost nothing.

The case against: a byte shape change, so the format's version rises and the golden byte files are made again. About 4 bytes more on each record with a ttl, and about 16 bytes of memory for each row with an end. A small step of work in the kernel, the client and the simulator.

## B: `touch()` takes the resource's rows rule ttl

On a resource that declares `rows: { ttl }`, `touch()` resets the end to now plus that ttl. Anywhere else it is `bad-arg`. No bytes change.

The case for it: nothing new on the wire. A heartbeat resource most often has one length for all its rows.

The case against: a row written with its own ttl, `set(v, { ttl: '1h' })`, on a resource whose rule says 30 s, is touched to 30 s, which would surprise. It waits for the rows rule to be built.

## C: `touch()` always names its ttl

The no-ttl form goes from API.md and the types: `touch({ ttl })` only, until a lease is built. Nothing to build.

The case for it: no cost and no surprise.

The case against: the app repeats the length at each touch, and a form API.md promised goes.

## Left out

Working the length out as the end less the time of the write that set it. That time is stamped when the batch is sealed, up to a step after the write was judged, so the length would shrink by up to a step at each touch, and a heartbeat row would end early.

## Answer

2026-12-24: A, recorded as V5-81 (docs/DECISIONS.md).
