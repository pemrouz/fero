# The tour

Every call of fero's API on one page, and each line held to what it gives. It is no lesson: it is a
place to look up how something is written, and a check that all of it works as it was planned.

```sh
node server.ts      # terminal 1
node client.ts      # terminal 2
```

```text client.ts
1 the shape: one address, and a verb for each job
2.1 four read verbs
2.2 every link ends by your code, at the first of its ends
2.3 positions: a version inside one partition, a cursor across
2.4 any path: a field reads, links, and has a log and a past of its own
2.5 writes at any path, and rooms
2.6 methods, on the lens where they run
2.9 derive: once a record, and with the row before and after it
2.10 one sync read, only where it is sure
2.13 a table is removed, for everyone who has it open
what comes later says so
```

The numbers are the sections of the tour that the API was planned with
([API-TOUR.md](https://github.com/pemrouz/fero/blob/design/docs/v5-space/API-TOUR.md)). A line marked
`@ts-expect-error` is one that TypeScript refuses, and most of them are run as well, so you can see what
fero says of a mistake that TypeScript did not catch.
