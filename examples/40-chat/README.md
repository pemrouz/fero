# 40: chat

Rooms with messages, who is here, who is typing, and how many messages each member has not read.
The lesson: give each kind of fact the life it needs. A message stays, "here" goes with a process,
"typing" goes after 3 seconds, and the servers keep the counts.

```sh
node server.ts 1          # terminal 1
node server.ts 2          # terminal 2
node server.ts 3          # terminal 3
node member.ts ann tea    # terminal 4: ann, in the room tea
node member.ts bob tea    # terminal 5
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

- Press Ctrl-C at ann's, and start her in another room: `node member.ts ann cake`. Type in bob's
  terminal, and hers shows `-- unread: tea 1`. When she goes back to tea, she sees what she missed.
- Kill bob's process with `kill -9`. About 10 seconds later the others see him gone.
- Kill the server whose last line names `messages/0`, with the pid it printed: `kill -9 <pid>`. The
  chat stops for about a second and goes on. Start that server again with the same command.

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
- Each member gets the messages of every room, and picks their own room's. A client cannot ask for
  some of the rows yet.
- Messages sent within a moment may change places on a screen, even two of one member. fero keeps
  an order for each row, not for a room. On the start they are sorted by their senders' clocks.
- **To start from nothing, stop all three servers and delete `data/`**, never one server's folder alone.
