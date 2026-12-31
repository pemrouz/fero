# 09: who is here

A row can belong to the process that wrote it. When that process ends, by Ctrl-C or by a crash, the
row goes too.

```sh
node server.ts            # terminal 1
node visitor.ts ann       # terminal 2
node visitor.ts bob       # terminal 3
```

```text visitor.ts ann
here: 
here: ann
here: ann, bob
here: ann
```

Press Ctrl-C at bob's. Ann's screen shows ann alone.

## What to look at

- `{ while: 'session' }` ties the row to this process. When the process ends, the row goes at once.
- `kill -9` or a lost network says no goodbye. fero hears from every client every few seconds, and
  when it has heard nothing for 10 seconds, it removes the client's tied rows.
- So a short network cut does not make anyone leave. After a longer one the row is gone, and a
  process that comes back must write it again.
- Use it for what is only true while someone is connected: who is online, who is typing, which
  worker has which job.
