# 40: chat

Rooms with messages, who is here, who is typing, and how many messages each member has not read.
The lesson: give each kind of fact the life it needs. A message stays, "here" goes with a process,
"typing" goes after 3 seconds, and the servers keep the counts.

```sh
fero run --servers 3      # terminal 1
node member.ts ann tea    # terminal 2: ann, in the room tea
node member.ts bob tea    # terminal 3
```

Type a line in ann's terminal, then one in bob's. Both see both:

```text member.ts ann tea
-- unread: 
-- typing: 
-- here: 
-- here: ann
-- here: ann, bob
-- typing: ann
-- typing: 
ann: hello
-- typing: bob
-- typing: 
bob: hi ann
```

Now try three things:

- Press Ctrl-C at ann's: bob sees at once that ann is gone. Start ann in another room,
  `node member.ts ann cake`. Type in bob's terminal, and ann's shows `-- unread: tea 1`. Back in tea,
  ann sees every message.
- Kill bob's process with `kill -9`. About 10 seconds later the others see that bob is gone.
- `fero ls messages` shows which server leads, and its pid. Kill it: `kill -9 <pid>`. The chat stops
  for about a second and goes on.

## What to look at

- A message is a row with a key of its own, made once by its sender. fero sends it again until it
  has an answer, and it lands once. So there is no code for a retry, and none to drop a copy.
- `-- not sent` with `refused` means that nobody will see the message. With `unknown` they may.
- `here` is written with `{ while: 'session' }`, so it needs no cleaning up. After a long cut,
  such as a closed laptop, the row is gone though they are back. So a member who misses their own
  row writes it again. Their first write after it may be refused `lapsed`: it did not land, and
  `write` in `member.ts` makes it once more.
- `typing` is written with `{ ttl: '3s' }`. A row that ends by itself needs no timer on any screen.
- The deriver in `server.ts` counts each message once, also when a server dies. Unread is that count
  less how many messages the member was shown, kept in the row `seen.<name>`.
- Messages are kept in rooms with `rows: 'grouped'`, as in [17](../17-rooms/README.md). A member has
  a link on their own room, so no message of another room is sent to them.
- Everyone sees a room's messages in one order, a member who comes late too. fero gives each write in
  a room a higher version than the one before, so nobody's clock has a say.
