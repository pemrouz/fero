# What the dashboard sketch found

A top-down sketch (card 0021): the hosted service's page for one project, mocked on one machine
over a live run of the first example (three servers, one client writing an order every 50 ms and
calling a method every 250 ms). It ran on v5 at `8e0fa66b`. Each run: 20 s steady, the leader of
`orders/0` killed with `SIGKILL`, 10 s down, started again on its dir, then the recordings taken
while the project ran. Four runs; every number is from this cloud box, so provisional.

## What held

- **A kill reads well.** The killed server's groups had no leader for 0.6 to 1.1 s. No write and
  no call was refused (0 of about 670 writes and 135 calls a run); the slowest write took 417
  and 826 ms in the two runs that kept it, and the p99 of the last 400 was 204 to 412 ms
  *(checked: the host's timelines; `shots/run.json` is the last run's)*.
- **A restart reads well.** Started 10 s after the kill, so its old lease had run out, the
  server was up in 0.1 s and caught up in 0.7 to 0.9 s. (Started at once, it waits for the old
  lease, 9.3 s in the hosting sketch; the page shows that as "starting: waits for its old lease".)
- **Recordings can be taken live.** A copy of the three dirs, `io`'s example `trace` on the copy
  and the viewer took 2.9 to 4.0 s for four lives and about 4,300 writes, and every life
  replayed the same. The viewer's `readReal`, `follow` and `hops` worked unchanged inside a web
  server.

## Asks

1. **Slice 4, the read surface (OPS-08; the builder's).** Health can be read only inside the
   server's own process (call 4 on its main thread). Here each server printed it four times a
   second and the host read the prints, as the first example's check does. A host must not
   depend on owning a server's output. OPS-08's numbers (`f.cluster.value`, and `fero ls` in
   slice 7) should carry what this page needed: for each group its role, term, leader, commit
   and applied; the member links; the durable mark; the server's life, its up time, memory,
   CPU and disk used.
2. **Slice 4, the read surface (OPS-08; the builder's).** Call 4 knows nothing of clients or
   traffic. The page's writes, calls, refusals and times came from the client's own prints, so
   it could not show who is connected, which server a client talks to, or a refusal another
   client saw. OPS-08 already names writes a second and clients per copy; add calls a second
   and refusals by code, plain numbers here, before slice 7's metrics.
3. **Slice 2, groups that heal (the builder's).** A server that is down shows only as a peer
   link fewer on the others ("1 of 2 linked"). The page knew which one and since when only
   because the host owns the processes. Call 4 should name each member, its link state and when
   it was last heard, so a `fero ls` run by a user can say "server 2 down for 8 s".
4. **Slice 2, groups that heal (the builder's).** A killed life's folder keeps its 64 MiB
   spare segment as well as its journal: after one kill and restart, that server's dir was
   258 to 270 MB against 131 to 133 MB for the others *(checked: `retired-1/spare-1-2`)*. The
   trim should clear a retired folder's spare. (The hosting sketch saw the same growth per wake.)
5. **The recordings, slice 4 (OPS-04; the replay tool's).** Taking the recordings copied 400 to
   540 MB to read about 10 MB of tape: `trace` needs the journals (without them every life
   gives a gap), and each journal file is 64 MiB on disk however little it holds. A "take the
   recordings" step should copy only the written part of each journal and skip the spares, or
   read a live dir in place.
6. **The recordings, slice 4 or 7 (the replay tool's; slice 7's live half).** Each tape missed
   its last 0.2 to 0.7 s: on a running server it is still in the 64 KiB buffer, and on the
   killed one it was lost with the crash (0.4 to 0.7 s). This confirms the debugger sketch's
   asks 2 and 3 (spec/SKETCHES.md): a time bound on the buffer would make both short and known.
7. **The recordings, slice 4 (the replay tool's).** The page could name a write only as the
   viewer does, by its link, slot and number ("server 3 life 1 link 3's write 204"). It could
   not show `order-395`, tell a `stamp` call's write from an order, or find a write by its key.
   Same as the debugger sketch's ask 5, still open; a list of 4,300 writes needs it.
8. **Slice 4, the tools' words (anything users see: a card when it is settled).** Call 4 gives
   a leader as its place in `hosts` plus 1, the viewer counts servers from 0, and the example
   counts from 1; the page had to translate each. One way to number servers wherever a user
   sees it.
9. **Slice 9, hosted (for spec/HOSTED.md's list).** Two needs the list does not hold yet: health
   and traffic read from outside each server's process (asks 1 to 3), and recordings taken from
   a live project without stopping it (asks 5 and 6; OPS-04's live half is slice 7's).

## For the thread building the replay tool

Asks 5, 6 and 7 are its. Also: the page used the viewer's exports as a library, so keeping
`readReal`, `follow` and `hops` callable from another program is worth a line on its page; and
the hop table needs times on one clock (here the servers' and the host's agreed within about
50 ms, on one machine; across machines see the debugger sketch's ask 4).

## Cost

About 25 % CPU and 112 to 147 MB of memory a server at 20 writes and 4 calls a second, with the
sketch's own health print four times a second *(provisional, cloud box)*.
