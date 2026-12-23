# Shared kernel threads

Shape state: **chosen** (the owner's, 2026-12-22, V5-71). A server runs a fixed number of kernel threads, which its groups share. It was built as an experiment beside V5-67's shape, a kernel thread a group ([SHELL.md](SHELL.md) 2.15, step HT), so the two could be measured side by side, and it takes that shape's place. A thread a group and one thread stay as settings. Sections 1 to 7 are as the experiment wrote them; section 8 is what changed with the choice.

## 1. The question

A thread a group costs a thread for each group, busy or not. A server with 200 quiet groups runs 200 threads, each waking every 5 ms for its tick. A server with four processors and nine kernel threads has more threads than processors when they are all busy. SHELL 2.15 item 1 weighed a pool of two threads and left it, because two busy resources would share a thread. This page takes a larger pool, one thread a processor, and asks what it costs and what it saves.

## 2. The shape

**One difference.** Everything in 2.15 stays: the front thread, the routing table, the hub, the hand-offs (tape kind 23), a tape a thread, the journal thread's chain numbers. Only one thing changes: how many threads are made. Under `group` a group's first open always makes a thread. Under `shared` it makes one until there are T, and from then on the group goes to one of the T.

So `group` is `shared` with no limit on T, and with T large enough the two are the same program.

**Picks**, each written before the code.

1. *T.* The processors the process may use, not the machine's (`std::thread::available_parallelism` reads the process's affinity), and at least 2. A dial sets another number, at least 2. The front thread is one more: it holds no group and does little.
2. *Never together.* A resource's two groups are never on one thread. This is the rule that keeps V5-67's gain for one busy resource, and it is why T is at least 2.
3. *Where a group goes.* System resources (names that start with `#`) are counted apart from the app's, since they do little. A group goes to the thread that holds the fewest open groups of its own kind (app or system); then the fewest open groups in all; then, for group 0, the fewest groups 0, since a home thread has a little more to do; then the lowest number. While fewer than T threads are made, a group goes to a new one. Group 1 is placed after group 0, by the same rule, its resource's other thread left out.
4. *Pinned for the life.* A group keeps its thread until the process ends. A close leaves the pin, and a reopen goes back to it. The own row numbers of 2.15 (HT2) need this: a group's rows in a life are all one thread's. A closed group does not count in pick 3.
5. *No moving.* A group does not move between threads while it runs. If two busy resources land on one thread they share it, and that is this shape's known weak spot. Moving a leadership to another server is the way out that already exists; moving a group between threads of one server is left as an open point.
6. *A thread made late* gets its links as under `group` (2.15 item 3). Once T threads are made, no open makes one, so no hand-over happens after that.
7. *Form 4* (a thread's lapses) goes only to a thread that holds no open group, so to every one just made. A thread that holds one has stepped every form 2 and 7 itself: its Node holds the life's lapsed sessions and the waiting ones, for every resource it holds or opens later. And it must not get one: on the thread whose own lapse waits, form 4 would hold that session's attempts for good, since no form 7 comes back to the sender. *(Since the live server's step the relay hands the sender form 7 with 0 when an open did tell it; [SHELL.md](SHELL.md) 2.15, "HT5 on shared threads: the picks", 2.)*
8. *A lapse* (2.15 item 3, "A session's lapse") now reaches threads that hold several resources. Forms 2 and 7 go to every thread but the sender, the thread of `#sessions`' other group too, because it may hold another resource's group. An attempt on `#sessions` itself is never held: a lapse is fed to every group of every *other* resource. The sender's own thread holds nothing back: the apply and the feed are one step there, as under `one`.
9. *Own row numbers.* A thread numbers every row it hands the journal, whichever of its groups wrote it. So own row n is the n-th row, in chain order, of all the groups the thread has held in the life. A restore names its group and says how many rows the group itself wrote in this life, which is what to read. Its thread hands it to the reader once every row the thread handed out before it is durable. A replay takes the thread's groups from the opens on its own tape (form 10).
10. *A take.* The hub lays a resource's two groups' notices side by side by the group each notice names, not by the thread that gave it, since a thread now gives notices of several resources. The order of the other kinds is as in 2.15.
11. *One group's long work beside another's.* A restore's pieces are stepped one a turn, with the other inputs in between, so a large resource that opens does not stop its thread's other groups. Under `shared` a piece holds at most 64 KiB of rows, or one row, where `group`'s holds 1 MiB (measured on the cloud box, so provisional: a piece of 1 MiB takes over 10 ms, one of 64 KiB 16 µs at the middle; the open takes as long). One large batch is one row, and takes what it takes a follower: up to 8 ms in that run. A picture's walk is bounded a step already.
12. *A step's cost.* A step must not cost more because its thread holds many quiet groups, or groups with readers and nothing new for them. Node's loops over every group it holds, at the end of each step, go over the groups the step touched, and `flow`'s over every subscription go over those with something to send. This is measured before and after (section 4).
13. *A setting of the same binary.* `FERO_BARE_THREADS=shared`, with T in `FERO_BARE_CORES`, beside `one` and `group`. The node record says `threads shared`, and its `group` field says `opened`: the groups are the ones the tape opens. Each open also prints which threads its two groups went to, in `bare`. The same names opened in the same order land on the same threads: the placer reads no clock and no load.

## 3. A resource with more groups than threads

Today every resource has exactly two groups, so with T at least 2 this cannot happen. Moving slots between groups is slice 3's, and with it a resource may have more groups. The rule then:

- *Spread evenly.* With G groups and T threads, each thread holds at most G / T of the resource's groups, rounded up. Two groups of one resource share a thread only once every thread has one.
- *What is lost: nothing that was there.* A resource can then use every kernel thread there is, and there is one a processor. A thread a group would run G threads on the same processors.
- *What it needs.* Node would have to hold several groups of one resource under `Group`, each with its own chunk list, and the row number on the line, 2p + g, would become G' p + g with G' fixed at the resource's founding. Both are needed at slice 3 for a third group under either shape, but for the first: only this shape puts two groups of one resource in one Node.
- *Weighed.* Refusing the open: a limit a user would meet. Making more threads for that resource: that is `group` again, with more busy threads than processors. Neither is taken.

It is not built here, since nothing today can reach it.

## 4. How this page's code is checked

Fixed before any run. These are this branch's own checks; the comparison with `group` has its own rules, written elsewhere, and is not judged here.

*Rows*, each seen red on a wrong build before it is kept:

- S1. The placer: never two groups of a resource on one thread; never more than T threads; the counts by kind differ by at most one between threads when only opens happen; a reopen goes back to its thread; with no limit it gives what `group` gives.
- S2. Two resources crossed on two threads (each thread holds group 0 of one and group 1 of the other): each opens once, with one kind 10 and both halves.
- S3. A take over crossed resources: each resource's notices side by side. Red with the parts laid out by thread.
- S4. A root call's end goes to its own thread after another resource of that thread closed. Red with the call's resource read from the thread.
- S5. A lapse with `#sessions` crossed with an app's resource: no session's end before the apply, the attempts held on the other `#sessions` thread too, and an attempt on `#sessions` not held. A resource opened later on a running thread knows the life's lapsed sessions with no form 4.
- S6. A restore on a thread whose other group wrote rows, read from the journal and replayed `same`. Red with own rows counted as the group's.
- S7. A large restore beside a busy group: the busy group's asks are stepped between its pieces.
- S8. Every row of 2.15 that `group` passes on real processes, under `shared` too, with T 2 and with T 4.

*A step's cost*: Node on one thread, one busy group and q quiet ones, q from 0 to 255, counted in instructions. The busy group's write must cost at most 1.1 times as much with 63 quiet groups beside it as with 1.

Read (instructions of `Node::step` for one write, its commit and its take, by callgrind on `a_step_s_cost_beside_quiet_groups` in the kernel's `tests/threads.rs`):

| quiet groups | a write before | a write after | a tick before | a tick after |
|---|---|---|---|---|
| 1 | 66,090 | 64,842 | | 2,657 |
| 63 | 139,143 | 64,407 | 63,784 | 3,328 |
| 255 | | 65,014 | | 3,922 |

Before, the rule failed at 2.1 times. After, it holds at 1.0, with 255 quiet groups too. The loops that went over every group were the seal, the hand-offs, the wake and the take in Node, and each copy's floor at a tick. The ticks here are the shell's, every 5 ms; a Raft tick, every 50 ms, still steps every copy, as it must until quiet groups are built. With the feature `tally`, which the test world turns on, Node checks at every step's end that no group it passed over owed anything.

*Found on v5 with ttl's code* (2026-12-23). An expiry record is made only at a seal, so a group that takes no write never removed a row past its ttl once its seal looked at the touched groups alone. Each thread's Node now keeps a heap of wakes, pushed at a seal when a group owes its earliest end (a flag in the group's table of ends) and read at each step's end, so a quiet group is touched when its earliest end passes and at no other step; a plain write's and a tick's counts do not move (spec/SURFACE.md 5.13, "Found on v5"). When a quiet group's thread parks with no tick (spec/HEAL.md's G11), its earliest wake must become a timer the shell keeps.

*The same with readers.* A quiet group may still have live subscriptions, and `flow` looked at every subscription of every link at each step's end. The same bar holds for it: with 63 quiet groups, each with a live subscription of one client, the busy group's write must cost at most 1.1 times as much as with none. Read, the same way:

| quiet groups | subscriptions each | a write before | a write after | a tick before | a tick after |
|---|---|---|---|---|---|
| 0 | | 64,383 | 64,003 | 1,985 | 1,891 |
| 63 | 1 | 286,936 | 67,534 | 57,673 | 2,559 |
| 63 | 4 | | 67,297 | | 2,144 |
| 255 | 1 | 1,102,628 | 62,550 | 263,572 | 3,127 |

Before, 4.5 times at 63 and 17 times at 255. After, 1.06 at most. `flow` now keeps the list of the subscriptions that may have something to send, and a seal goes over those alone, in the same order, so its frames are the same bytes. With its feature `tally`, on in the test world, it checks at every seal that nothing it passed over had anything to send. A server of one kernel thread gains the same.

*Under `one` and `group` nothing moves*: their rows, golden files and world lines as before.

*What the test world showed.* `--threads shared2`, `shared3` and `shared4` run its 13 configurations with groups that share that many threads, through the same placer the shell uses. At T 2 and T 4: 200 seeds of each configuration green, 200 more of six of them, and, with the world's threads free to run behind one another, 100 of each again; 26 of 26 runs made twice gave the same lines, and all 12 forms of hand-off were stepped. Two seeds went red, each for a check of the world's own and none for the code: a call replayed apart from its step's take, and a batch that came after its reader's end; both are mended there, with their rows. The counts of what the seeds reach were held to `one`'s by the rule HT3 fixed. Fourteen fell outside it over T 2 and T 4: three `lapsed` counts that a few busy seeds make (221 under `one` against 992 and 654 on `cut`, 252 against 25 on `cut-one`), and eleven counts mostly under ten, one of 155 against 68. On 200 other seeds of six configurations, those looked at again (`cut-one`, `crash`, `derive`, `methods`, `text-key`) moved both ways, so they are read as chance. One may be more: `cut-one`'s writes refused for a gap, 2 under `one` in 400 seeds, 13 at T 2 and 6 at T 4. Such a write is sent again and answered, and every seed is green.

## 5. On real threads: the picks

What `crates/io` does for this shape, picked before its code. It is built on step HT4's threads, queues and hub ([SHELL.md](SHELL.md) 2.15, as built at HT4), and changes them only where a line below says so.

14. *One placer for both.* The hub asks `kernel::hub::Seats` for every open and tells it every close: with no limit under `group`, with T under `shared`. So the two settings run the same code, and the test world, which uses the same placer, says the same threads as the shell.
15. *The setting.* `io::tape::Threads::Shared(T)`, one value, so no setting can hold a T that means nothing. `Threads::shared()` gives the T of pick 1. A T under 2 is refused at the start, `config`.
16. *The node record.* Under `shared` its `threads` field is `shared`, followed by `cores=<T>`; its `group` field is `opened`, and the front's stays `none`. Under `one` and `group` the record is byte for byte what it was.
17. *What a thread keeps for its other groups is dropped at a close.* Every kernel thread keeps a table of which thread holds each open resource, for its hand-offs. Under `group` an entry left behind costs little. Here a server may open and close many resources on few threads, so a close takes the entry out, on every thread, after the close's own hand-offs. This is done under `group` too.
18. *A tick reads no group it has no need of.* At each 5 ms tick a thread published the state of its copies and summed the records of every group it holds. Under `shared` it publishes resource 1's groups alone, by name, and the sum is made only while the meter is on.
19. *A lapse's forms 2 and 7* go to every other thread (pick 8). Under `group` the thread of `#sessions`' other group is left out, as HT4 built it.
20. *Form 4* goes to a thread only when no open group is on it, before this open (pick 7). The hub's table knows.
21. *A take* is merged by the table (`Router::merge`), so each root call is kept under its own resource, and a close of one resource leaves the others' calls their way back.
22. *Pieces.* The reader's pieces are at most 64 KiB under `shared`, or the journal's dial when that is less (pick 11).
23. *What can be read from outside.* `Server::seats(<number>)` gives an open resource's two threads. A thread's view names the groups open on it now. `bare` prints `seats <number> <thread of group 0> <thread of group 1>` once its resource is open, and a meter line a thread whose `group=` holds those groups with commas between, or `none`.
24. *The switches.* `FERO_BARE_THREADS=shared`, and `FERO_BARE_CORES=<T>`, 2 or more, which is refused without it: a run that asks for a T must not silently run another shape.
25. *A replay* reads which groups a thread held from the opens on its own tape, in the order they first opened, as the test world does.

The rows, on real queues, sockets and dirs, each with the wrong build that must turn it red:

- R1. Every row of HT4 (`tests/groups.rs`) under `group`, T 2 and T 4, with other resources open on the same threads.
- R2. Three resources opened, closed and opened again on T 2: never more than two threads beside the front, the seats of the placer, a reopen on its old threads with its rows back, and the table on each thread empty of closed ones. Red with the entry left at a close; red with a thread made past T.
- R3. A root call of one resource answered after another resource of its thread closed. Red with the take merged by the thread's one group.
- R4. A dir written with T 2, three resources crossed on the threads and one closed and opened again, replays `same` on every thread. Red with the thread's rows counted as one group's.
- R5. Three servers under `shared`, each with its own T, serve one cluster through leader kills (`tests/three.rs`), and their tapes replay `same` (`tests/recorder.rs`). T is one server's own matter: nothing on a link tells it.
- R6. `bare`: `shared` with `FERO_BARE_CORES`, its node records, seats line and meter lines; `FERO_BARE_CORES` alone, or 1, refused.

## 6. A thread's Raft ticks go in turns

*What was seen.* Every copy of a group takes a Raft tick every 50 ms: a leader sends its heartbeats, a follower counts towards an election. Node gives every copy its tick in one step. With 1,000 quiet resources on three threads, that step took some 4 ms on the cloud box (provisional), 20 times a second, and a busy group on the same thread waits behind it. It is the same thing picks 11 and 12 are about: one group's step must not wait for the work of hundreds of others.

26. *Turns.* A Raft tick's 50 ms are cut into 10 turns of 5 ms, which is how often the shell ticks. Each copy has one turn, and takes its Raft tick in it, so it still takes one every 50 ms. A copy that opens goes to the first turn that holds fewer than 32, and once every turn holds 32, to the one that holds the fewest, the lowest number at a tie. So a thread with 32 copies or fewer steps them all at once, and its heartbeats still go in one frame a peer; one with more sends more and smaller frames, at most one a peer each 5 ms. Only `Threads::Group` has turns, `shared` and `group` alike, where a thread of one group has it in the first: under `one`, and with one copy, every tick falls exactly where it fell.
27. *A late tick.* Each turn that has passed since the last tick is taken, and a copy takes as many Raft ticks as its turn came round, at most an election timeout's worth, as before.

Weighed: a tick of its own time for each copy, from its open (opens come in bursts, at a boot above all, so the ticks would still fall together); a lower cost a copy (some 3,200 instructions, spread over Raft and Node, no one place to cut; quiet groups are slice 2's answer to that, and will take most of these ticks away); a turn for every copy even with few (more frames for nothing).

*Checks*, fixed before the code:

- S9. With 100 led groups on one thread, no step of the shell's ticks gives a Raft tick to more than 32 copies, and in any 50 ms each copy takes exactly one. Red with every copy in one turn.
- S10. After a gap of 120 ms each copy has taken its two or three, and the next ones follow on time; after one of a second, ten each.
- S11. The world's lines do not move, under any setting: none of its threads holds more than 32 copies, and its Raft tick is no longer than its own tick, so nothing there could tick apart. So the turns are held by the two rows above, and on real threads by a server of 40 resources on two threads, whose tapes replay `same`.

*As built, and what it read* (cloud, provisional; Node alone, with no thread or socket). 667 led groups on one thread, 20 runs of 80 ticks of 5 ms: with one turn, a step that gives the Raft ticks took 0.7 to 1.9 ms, one step in ten; with ten turns each step takes 0.13 ms at the middle and 0.19 ms at p90. One step a run stays near 1 ms, the first after all 667 were won, whose floors are looked at together. The whole work is the same within 3 %. With 32 groups nothing moves but some noise. A tick now sends up to ten frames a peer each 50 ms, not one, once a thread holds more than 32 groups. S9 is red with every copy in one turn, with a close that leaves its copies' places taken, and with turns forgotten between ticks; S10 is red without the cap.

## 7. After the review of the shell's half

One adversarial review read sections 5 and 6, their code and rows, ran a random stress over them and planted eight mistakes of its own. It found no write lost, no wrong answer and no tape that did not replay. What it found, and what changes, fixed before the code:

28. *A restore beside a flood* (pick 11 fell short). One piece a turn is no share at all when a turn may take 4,096 inputs: beside a flood on one group, a resource of 40 MB on the same thread took some 10 seconds to open, against 0.2 without the flood, and 100 empty ones took 4 seconds, against 0.12 (cloud, provisional). *Now* a shared thread gives the pieces that wait and its other inputs turns of equal time: after a piece it steps others for as long as the piece took, one at least, and then the next piece. So an open takes about twice what it takes alone, and what is beside it runs at about half its speed while it lasts, whatever the sizes. Under `one` and `group` every piece the reader hands is stepped in one go again, as before this page: there is nothing to share under `group`, and `one` is not this page's to change. *Weighed:* a piece each fixed number of inputs (one row of 8 MB is a piece too, and costs hundreds of times a common one); a bound on a turn's time for every input (moves the loop of `one` and `group`).
29. *The meter's entries applied.* The count followed the resource with the lowest id alone, so on a shared thread it missed most of the work, and moved at a close. Node now counts each entry it applies, whichever group's, and the meter reads that count. With one resource it is the number it was.
30. *Resource 1's published state* (pick 18) stopped at its close, and a reopen, under a new number, did not bring it back: under `group` too, where the table's entry left behind had kept it. The hub now says at each open whether the name is the life's first, and the thread publishes that one.
31. *A tick with an earlier time* gives no Raft tick, as before section 6; its count of turns would have gone below zero. No clock of the shell's goes back.

The rows, each with the wrong build that must turn it red:

- R7, in place of S7's old form. A resource of over 1,000 pieces opens beside a flood (four clients, thousands of asks in flight, one a frame) on a group of its two threads. On each thread's tape asks are stepped between the pieces, and fewer than 64 on average between one piece and the next; the most pieces in a row with something waiting is one. Red with one piece a turn, where thousands go between; red with every piece in one go. (The number of turns, written here first, tells nothing: a turn with no ask waiting is short, and there may be many. Nor does the middle gap, written second: with one piece a turn most turns are short too, and a few hold thousands, so the row passed that wrong build.)
- R8. In R2's and R4's lives each open's kind 10 comes, a fresh point of each is reached, and a listen gives notices of both groups. Red with an older thread not told of one made late; with a point asked of the home thread alone; with a listen told to it alone.
- R9. A resource with writes on their way to its log is closed and opened again at once, many times: each open's kind 10 comes, and every answered write is there. Red with a restore asked for once the group's own count of rows is durable, which is not the thread's.
- R6 also holds the meter: writes to each resource in turn raise the threads' `records` by their number and `applied` with them. Red with the first group's records alone; red with the lowest id's entries alone.
- R2 also holds pick 30: resource 1 closed, opened again and written moves the published state.
- S9 also closes copies of a later turn, and opens them again: each still takes one Raft tick every 50 ms. Red with a close that clears the first turn alone.

Two of the eight plants have no row on real threads: which threads a lapse's forms go to (picks 19 and 20). No lapse runs in `io` before step HT5; the kernel's and the test world's rows hold them.

*As built, and what it read* (cloud, provisional). The resource of 40 MB beside the flood opens in 0.29 seconds, against 10 before and 0.13 with no flood, and the flood goes on at 85,000 writes a second meanwhile; under `group` the same open takes 0.16 and under `one` 0.35. The 100 empty ones take 0.21 seconds, against 4. In R7 some 3 asks go between two pieces, against 244 with one piece a turn. Every wrong build named above was seen red. The review also found that a clean stop can end as a halt when a client leaves just before it, under `group` and here alike: that is step HT4's, and is mended there.

*After step HT4's review fixes were merged.* Under heavy load on the box three rows of `tests/shared.rs` failed now and then, each by what the row took for granted. R5 read the copies' logs once the first resource's were level, while a server started again still caught up the others, and called answered writes lost that the other two held; it now waits until the three servers hold as many change records in all. In R5 too, a client that came to a server before it had opened the resource was refused `wrong-cluster` and stopped ([HEAL](HEAL.md) 2.13's open that comes too early, which one thread has as well); `load` may now be told to expect that, and goes to the next server. R7's flood ran dry on a slow flush, all its asks in flight and unanswered, so there were none to take a turn; its clients now hold 65,536 in flight, not 4,096, each of one group, so each thread has a flood of its own. Its bars stand as they were.

*After step HT4's second fix round was merged* ([SHELL.md](SHELL.md) 2.15). Its rows run here too, with two resources beside `orders`. Three things meet this page:

- *Who is told of an open* (pick 17). A resource's place in the table goes to its two threads alone, and so does its end at a close; before, every thread was told. A thread's table so holds the open resources it runs a group of, and the front's holds none. A new thread is still told every other thread's line queue under `shared`, not its partner's alone, since any of them may come to hold any group: at most T times, however many resources open.
- *The stop that ended as a halt.* R7 had met it in 3 runs of 36, three at a time on 4 processors. With the fix, 60 runs of 60 are clean.
- *Opens and idle time*, by that round's own readings (`crates/io/tests/opens.rs`, `IO_THREADS=shared`; one server, T 4, 4 processors, cloud, provisional). 1,000 resources open in 0.07 s and a write on each group is `done` at 1.05 s; under `one` in the same sitting 0.59 s and 3.87 s. An open puts 5 items on the threads' queues once every thread is made. Idle, with each group's write answered, the server takes 6.4 % of a processor at 4 resources, 8.9 % at 50 and 10.9 % at 100; under `one` 3.7, 6.0 and 8.3 %.

## 8. Chosen: the picks

The two shapes were read side by side on the cloud box by rules fixed before the first run, and the owner chose this one on 2026-12-22. What moves with the choice, each pick written before its code:

32. *What a server runs when nothing is said.* `bare` runs `shared` when `FERO_BARE_THREADS` is unset, with T by pick 1; `group` and `one` are asked for by name, and so `FERO_BARE_CORES` alone sets T. The addon and the line's tests stay on `one` until step HT5 moves them. The test world still runs `group` when nothing is said, since its kept seed lines are of that setting; its move is a step of its own, with the lines made again.
33. *Two weak spots, open.* The reading found a light resource's p99 at 45 ms while a neighbour of a million rows on its threads was restored, against 4.5 ms with a thread a group: pick 28 gives the restore half of the thread's time. And a thread held still for 2 s stopped 8 resources of 16, against 1. Neither is mended here.
34. *The five mistakes no row caught.* The reading planted nine mistakes; five, in what `group` and `shared` both use, left the rows of `tests/groups.rs` and `tests/shared.rs` green. Three get a row there, under both settings: `Sent` told to one thread alone (each thread sends a link four times its cap, and every change must come), a take's record that names no thread (every thread is gathered as often as the records name it), and a late thread not handed the last `PING` (pings 20 s apart, so none comes by itself in time). The fourth, a full inbox that loses its order, is red in the links table already (`a_full_inbox_holds_frames_in_order`). The fifth, a close whose `Unroute` goes before its hand-off, has no row, since it can change no answer (reasoned from the code, not run). A thread that steps something between the two finds no place for the resource and drops a hand-off to its other group: a leader's name, or half of an open or of a fresh point. The thread it was for is about to close the same resource, and the close ends all three. `Unroute` stays last, as the plain order.
35. *A thread held for 30 s, traced* (2026-12-22, cloud, provisional; the reading's own runner, three servers, 16 resources). The reading had every resource stopped, the longest for some 27 s, in both shapes. Most of that was the test's client, not the servers.
    - *What the servers do.* The held thread's inbox of member frames fills after some 2 to 4 s. Its server then stops reading its member links, which close as silent after 1 s, and each new link stops the same way. The server's other threads hear no follower, so they give up their leads within about a second. The two other servers led every group within about 5 s of the hold's start, and nothing changed again until the thread went on.
    - *What the client did.* It asked the cut-off server again after each `no-leader`, for as long as the hold lasted. The product's client goes on to the next server (`route-smart.2`). With a client that does, the longest stop was 6.2 s. That rest was an ask forwarded to the cut-off server: a relay ends at the ask's time left (`route-forward.3`), which this client gives as 5 s and never sends a copy before. With 1.5 s, as the product's client gives a write (1 to 2 s), the longest was 2.6 s with shared threads and 2.7 s with a thread a group, two runs each, and 1.0 s with one kernel thread.
    - *What stays.* (a) A relay does not end when the leader's link goes down, though its answer can come on no other link. A write then waits up to 2 s and a call up to its deadline of 10 s, in every shape, `one` too, whenever a leader's machine goes silent. Ending it at once with the same `unknown` is a small change in `relay.rs`; it moves the world's seed lines, so it is a step of its own. *Built since* (server/DESIGN.md 2.5, "The leader's link down"). (b) One held thread still takes its whole server out of the cluster for as long as it is held. Frames kept apart for each thread would let the others go on. It closes with slice 2's watchdog (HEAL 2.8), which today watches the main thread alone. (c) The main thread waits for a held thread if a take gathers from it: a turn of 30 s in 2 of 4 runs with a thread a group, in none with shared threads.
