# Hosting sketch: findings

**Throwaway.** This is the third sketch of the top-down track (the owner's card 0021, question 4,
option A): roll the first example's three servers onto new code, and put a quiet project to
sleep and wake it, on v5 as it stood on 2026-12-20 (`87e3ecb9`, slice 1 built, the healing
stage on paper). Nothing here is a promise. Each finding is written as an ask of a named stage,
and names the stand-in it rests on. Every number is from the cloud box, so it is provisional.

How it was run: [README.md](README.md). The run summaries are in [runs/](runs).

## The short list

| # | Finding | Ask of | Whose |
|---|---|---|---|
| 1 | A roll works today: 2.1 to 2.7 s for three servers, no write refused | Groups that heal (2.14) | builder |
| 2 | A call can be lost when *any* server stops, not just a leader | Groups that heal (2.7, drain) | builder |
| 3 | Old and new code mix their derived rows, order by order, all through a roll | Groups that heal (2.14) and the deriver | owner |
| 4 | A restart after a crash waits about 9.3 s for the dir's lease | Groups that heal; the hosted stage | owner |
| 5 | A client started while no server is up exits at once, its open never settled | Slice 1's client (a bug) | builder |
| 6 | An open that reaches a server before its app opened the name is refused for good | Groups that heal (2.13); the hosted stage | builder, then owner for the name |
| 7 | Wake: first write 0.5 to 1.1 s after the client's dial, behind a door that holds it | The hosted stage | builder |
| 8 | A quiet project still costs 5 to 7 % of a core a server | Groups that heal (2.9) | owner (a new pin) |
| 9 | A sleeping project of 40 orders holds 203 MB on disk; each wake keeps about 200 MB more | Groups that heal (2.10); the hosted stage | builder |
| 10 | Putting a whole project to sleep is no case of the healing page's stops | Groups that heal (2.7) | builder |
| 11 | A plain TCP proxy can sit in front of the servers today | The hosted stage; open to the network | builder |

## 1. A roll works today, fast

Seen: `roll.ts` stops each server by Ctrl-C (slice 1 has no drain), starts it on build 2, and
waits until it has caught up, then the next. Five runs with no gap: the roll took 2.1 to 2.7 s,
each server 0.67 to 0.97 s from its stop to caught up. 762 writes, none refused: a write that
was out on a stopped server goes again with its number, and the group takes it once. The longest
a write waited was 0.47 to 1.43 s (one write over 1 s, in one run). DEP-01 asks for 10 s or
less, no failed call, no lost or doubled write, and a pause of at most one hand-over.

Stand-in: Ctrl-C, not a drain; a restart that releases its lease cleanly (`dir-lease.12`), so the
new life does not wait.

Ask of the healing stage (2.14, G10's frame): DEP-01's time is within reach before the drain is
built. So the drain's work is the calls (finding 2) and the pause. Write the pause as a number
in G10's frame: today's no-drain pause is about one election, 0.5 to 1.4 s here.

## 2. A call can be lost when any server stops

Seen: at 20 calls a second, one call of 154 was answered `unknown` (final: its number is a hole,
and it is not sent again, `stream-numbers.14`), 3 ms after it was made, just as server 1 stopped.
Server 1 led no `orders` group: the call went through it to the leader, and the link closed
under it. Over all 9 runs, the other 840 calls were answered. Writes never fail this way, since they go again by number;
calls do not go again.

Stand-in: Ctrl-C with no drain.

Ask of the healing stage (2.7): a drain (and a leave) must also empty its client links, not only
hand on its leadership. In order: stop taking new asks from clients (answer them with a code that
says "not taken", so they go elsewhere); wait until every ask it forwarded has its answer; then
close. Today the page speaks of a write caught in a hand-over, refused `moved`, and of
leadership; a call forwarded by a follower that drains is not covered.

## 3. Old and new code mix their derived rows

Seen: each server runs the deriver under one name, so during a roll old code (build 1) and new
code (build 2) derive side by side, and whichever write lands first wins each order. In 8 of 9
runs the `b:` rows flip between the builds order by order for the roll's whole length, for
example `b1 x81, b2 x2, b1 x4, b2 x1, b1 x5, b2 x1, b1 x3, b2 x55`; with a crash restart (finding
4) 43 and 63 flips over about 20 s. Old code takes rows back after new code has derived some in
every run that flips, and so does a new build that crashes (one run). Method calls are answered by both builds too, by whichever leads.

Stand-in: a build number in place of a code hash; slice 1 has no code identity, no settings
record and no fold version.

Ask of the healing stage (2.14) and the deriver's page: say what a deriver and a method do
during a roll that changes app code. Users see this, so the choice is the owner's. Options, each
with its cost: (a) accept the mix and say so (no cost to build; users cannot tell when new code
"took over"); (b) one cut-over per deriver: once a life on the new code hash has run, a life on
an older one stops (a code epoch in the claim row; a few rules); (c) pause each deriver for the
roll (simple; outputs lag the roll's length). The page's "a roll adds the new code hash first
and removes the old one only after" (`meta-catalog.2`) allows (a) as written.

## 4. A restart after a crash waits for the lease

Seen: a roll by SIGKILL took 30.0 and 30.1 s, each server about 10 s, of which 9.3 s is the new
life waiting out the dead holder's lease (`dir-lease.6`: a holder judged dead by its pid is still
watched for the rest of its lease). A new build that crashes once costs the same 10 s. A clean
stop releases the lease, so a Ctrl-C restart takes about 0.1 s to start.

Ask: a host or supervisor that restarts a crashed server (systemd, a container runner, `fero
deploy`) pays 10 s a crash, which is the bar for a whole roll. Two ways, both the owner's since
they touch a rule's text or a dial users see: a shorter lease (SHELL 7.2's dials, now 10 s, a
touch each 1 s), or no wait for a holder whose pid is seen dead in this boot and namespace (SHELL
2.5 says the rule's text asks for the wait; the question is whether a dead pid needs it, as a
holder judged by its lease alone does). For the healing
stage, before G10's roll and the crash configurations; for the hosted stage, where restarts are
the host's.

## 5. A client started while no server is up exits at once

Seen: `node sketches/hosting/client.ts` with no server listening ends in 0.24 s with Node's
"unsettled top-level await" warning: `await fero('orders', ...)` never settles, no error is
given, and the process is gone. The client's timers are unref'd (`client/src/world.ts`'s
`every` and `later`), and with the dials refused no socket is left, so Node has nothing to wait
on. The sketch keeps a timer of its own to get past it.

Ask of slice 1's client, as a bug for STATUS: while an open or an ask waits, keep the process
alive and keep dialing with a backoff; or reject the open with a plain error. Today the first
example only works if the servers start first. Hosting needs the first form: a client must ride
a sleeping project's wake.

## 6. An open that comes too early is refused for good

Seen: with a door that wakes the servers and hands them its ports (`sleep.ts --door hand`), 3 of
4 wakes failed: the client's open of `totals` was refused `wrong-cluster` ("the server holds
another resource of that name, or none"), a final refusal, and the client ended. A server's
links are up about 100 to 300 ms before its app code has opened its resources; an ask with a
resource check that names a resource the server has not opened yet gets `wrong-cluster`
(`crates/kernel/src/route.rs`, the resource check). The same can hit a client that opens a
resource while one server restarts in a roll.

Ask of the healing stage (2.13, finding a resource, and boot): a server that has not yet opened a
name it may come to hold should answer "not here yet, ask again" (a not-taken code, as `retry`),
and `wrong-cluster` only for a name it knows it does not hold; or it takes no client link until
its app's first opens are done. The words users see are the owner's. Ask of the hosted stage: its
front door holds a client until the project is ready, as the proxy stand-in did (finding 7).

## 7. Wake time

Seen: `sleep.ts` (the proxy door, the default) woke the project 9 times from a cold dir, the
first life included. From the client's first dial to its first write `done`: 535, 579, 745, 775,
779, 879, 896, 898 and 1,076 ms; 0 writes refused, 0 calls failed, every order kept across each
sleep. Of that: the three processes up 300 to 470 ms after the dial (Node, the addon, the dir and
boot), their resources open 0 to 260 ms later, then the first election and the write. DEP-04
asks writes within 1.5 s of waking.

Stand-in: the door (finding 11), which starts the servers at the first dial and holds the client
until each server printed that its resources are open.

Ask of the hosted stage: a front door that holds dials until the project is ready is part of the
product, not only the sketch. Of the healing stage: `small-project-timers.1` (a small or
sleeping project's smaller `election.ms`) is about a quiet group waking inside a running
process; a whole project woken from its dirs is the hosted stage's, and its 1.5 s should be
measured that way at that stage.

## 8. A quiet project still costs CPU

Seen: three servers with no write for 3 s and then 10 s more: 4.6 to 6.9 % of a core a server,
about 15 to 20 % of a core for the project. By thread, a server's share: the kernel thread 2.7 to
3.4 %, the main thread 1.4 to 2.1 %, the link threads 0.5 to 1.1 %. Some of the main thread's
share is the sketch's own timers (a health read each 100 ms, a total each 250 ms).

Ask of the healing stage (2.9, quiet groups): set a number for what an idle process may cost,
written before the code, as a pin. Hosting plans how many sleeping-but-running projects fit a
machine from it (SC-11, many projects a process). A new pin is the owner's. Today both the
kernel's 5 ms tick and the main thread's 10 ms timer run while idle.

## 9. A sleeping project's disk

Seen: after 40 orders and a clean stop, the three dirs hold 203 MB: each server's 64 MiB
journal segment, made at full size (`journal.18`). Each wake is a new life, which keeps the old
one's folder (`retired-<k>/`) and makes a new 64 MiB segment: about 200 MB more kept a wake, and
while it runs a 64 MiB spare a server on top (607 MB just after the first wake). After three
lives and a clean stop the project holds 608 MB for 70 orders.

Ask of the healing stage (2.10): the trim must also free old lives' journal segments once their
rows are in group segments or a snapshot, and a small project needs a small first segment (a
dial, grown as it fills), or every sleeping project costs at least 200 MB. Of the hosted stage: a
sleeping project's data moves to the object-store tier.

## 10. Putting a whole project to sleep

Seen: today a sleep is three Ctrl-Cs, done in 14 to 18 ms, all clean. Under the healing page as
written, a Ctrl-C without `FERO_SUPERVISED` is a leave, and stopping all of a group's voters one
after another makes the last ones stop as a crash would, at `leave.ms` (2.7). With
`FERO_SUPERVISED` each is a drain, and the last one has no caught-up voter to hand on to.

Ask of the healing stage (2.7): name a whole-project stop (every member at once, for a sleep or a
move to another machine): no hand-over, no leave, no wait, each lease released, so the wake
starts at once, as today.

## 11. A proxy can sit in front of the servers

Seen: the proxy door listens on the ports the client names and pipes each connection to a
server's own port; nothing in fero changed, and every wake ran clean. A link's `HELLO` checks the
project and the cluster, not the address the client dialled.

Ask of the hosted stage: keep it so (do not tie a cluster's identity to the address a client
dials). Of "open to the network" (stage 7): when links get TLS, say how a door passes or ends TLS
(a name a server, SNI).

## What the sketch did not try

A roll across two kernel builds (the healing stage's OPS-05 run), a roll at 1,000 or 10,000
resources, a project moved between machines, the object-store tier, and a laptop reading. A
drain does not exist yet, so finding 1's pause is the no-drain pause.
