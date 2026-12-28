# 09: who is here

A row can belong to the process that wrote it. When that process ends, by Ctrl-C or by a crash, the
row goes too.

```sh
fero run                  # terminal 1
node visitor.ts ann       # terminal 2
node visitor.ts bob       # terminal 3
```

```text visitor.ts ann
here: 
here: ann
here: ann, bob
here: ann
```

Press Ctrl-C at bob's. About 10 seconds later ann's screen shows ann alone.

## What to look at

- `{ while: 'session' }` ties the row to this process. fero hears from every client every few
  seconds. When it has heard nothing for 10 seconds, it removes the client's tied rows.
- So a short network cut does not make anyone leave. After a longer one the row is gone, and a
  process that comes back must write it again.
- To leave at once, remove the row yourself first: `await here.data.bob.remove()`.
- Use it for what is only true while someone is connected: who is online, who is typing, which
  worker has which job.
