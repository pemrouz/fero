# The disk form: a group's copy in a folder any server may take

*Nothing on this page is built yet: SHELL 1.3, 2.3 to 2.5 and HEAL 2.1, 2.3 and 2.10 still say what runs today, and each step in 6 moves its part of them here as it lands. "Checked", "modelled", "measured" and "reasoned" mean what they say elsewhere in the spec, and "searched" that a small program walked every order of steps; the models named below are in [models/disk-form/](../models/disk-form/README.md).*

## 0. The picks, one line each

1. A table's group has one copy on a computer, in its own folder. The folder is the voter, not a server. *(agreed)*
2. Every group a server start holds writes into that start's one log, as the journal does today. The measured write path stays. *(measured: the laptop's timing of a log a group against one shared log)*
3. A server takes a group by making the next hold file, exclusively. It takes first and reads second.
4. After each flush, and before any other use of the folder's voice, it looks whether its hold is still the highest: two `stat` calls, in a fixed order.
5. A table is held whole until groups can be handed over: group 0 first, and only its holder takes the others. A table taken away ends that table alone. A log file that lost its name, as when `data/` is deleted, stops the whole server.
6. What a holder stands on is one file, `start`, written whole: the saved rows, ranges of older log lines, and the term, vote and commit.
7. A log file is deleted only under four rules, in order.
8. On one computer, a table is founded through today's store, `objects/` beside the roots, while one computer may have several roots. Once it has one, the server that takes the home group and finds its log empty founds, and the store goes.
9. A copy's id is its root's, drawn once when `data/` is made. It no longer depends on a server's address.
10. Build order: the folder and the take on one computer (D1), saves and deletes (D2), handing groups between servers (D3), a follower in memory (D4), a second form in the test world (D5), then several machines.

## 1. Where it sits

**The storage part's face.** fero asks the storage part two things for each group: who holds it now, and what its newest safe state is. Its calls are `make`, `find`, `join`, `add`, `fresh`, `pass`, `read`, `rows`, `need` and `leave`; it says `start`, `safe`, `holder`, `gained`, `placed`, `dropped`, `lost`, `write`, `want rows`, `room`, `waits` and `broken`. *(The face was tried against Postgres as a second form; it is written down in kernel DESIGN 2.11, not here.)*

**The line goes above replication.** The kernel's core hears `Gained`, `Appended`, `Committed`, `Apply`, `Dropped` and `Lost` and hands out a sealed batch; only `kernel/src/consensus/` names Raft *(checked: `kernel/src/input.rs`)*. So the disk form is that part of the kernel (Raft, the copy's config, healing's records) together with `io`'s journal and its folders. This page is the disk form's files on one computer. Raft stays in the kernel, so no commit gains a thread hop and the test world still replays it *(reasoned)*.

**What a root is.** A root is the folder a server is given (`.fero/<project>/` by default). Every server started with that root on one computer shares it. In tests, each extra root plays an extra computer. Today's three servers, each with its own dir, become three roots: three computers, so three copies, and growth from one voter to three works as it does now *(reasoned)*.

## 2. How it works

### 2.1 The tree

```
<root>/
  project                         the project, made once (dir-lease.19)
  <table>.json                    the table's settings, for people
  data/
    #id                           the root's id: 16 random bytes, made once by exclusive create
    <table>/<g>/                  group g's copy, the table's name written as below
      hold-<n>                    taken by number n: its server start's word; "let go" appended on a clean stop
      start-<n>-<word>            what number n stands on (2.4), written whole
      rows/rows-<n>-<word>-<index> saved rows at an index (2.7)
    #held/<table>                 a table this root holds a copy of: its id, 16 bytes, made once (2.9)
    #log/
      <word>                      a server start's record: pid, start time, boot id, pid namespace, host, address; touched each second
      <word>-<chain>              its log segments, by their first row's chain number
      <word>-spare-<n>, <word>-reserve, <word>-condemned
      <word>-hosts-<n>            the other hosts' disk ids this start kept (HEAL 2.1), a new file whole for each one more
  runs/<time>/                    output, node and tape files (recording); safe to delete
```

Every name a server start makes carries its word, a random `u64` drawn at the start, written as 16 hex digits. Only `hold-<n>` carries a bare number, since the exclusive create needs a name every taker can guess. The word takes the place of today's epoch: there is no root-wide lock to count epochs under, and a word stays unique when someone deletes `data/` and the numbers start again *(modelled: `ShareWipe.tla` breaks in 14 steps with the number alone; finished clean at 3,003,805 states with the word)*.

**Names in `data/`.** fero's own entries begin with `#`, as fero's own tables do (`#sessions`), and a name an app opens may not (`bad-name`); fero opens no table named `#id`, `#log` or `#held`, and a server refuses each from a link, so no table meets them. A table's folder, and its file in `#held/`, is its name with `/`, `\`, `:`, `%` and every byte below 0x20 written `%` and two hex digits, and a leading `.` too; so any name an app may open has a folder, and two names never share one. A name past 200 bytes so written keeps its first 180 and ends `%~` and the 16 hex digits of its hash (no written name has `%~` otherwise). `<table>.json` takes the same form. A file system that does not tell two names apart (letters that differ in case or form, as macOS does by default) would still give two tables one folder: so `start` names its table, a server never takes one folder for two tables, and a take that finds another table's name there is refused `config`, naming both *(the builder's pick; reasoned)*.

Gone from today's tree: `lock`, `takeover`, the side files, `e<epoch>/`, `retired-<epoch>/`, `boot-<epoch>`, `resource-<hash>-<epoch>`. Beside the roots, today's founding store `objects/` stays until a computer has one root (2.9).

### 2.2 A server start

A server start flushes the root and `data/`, whether it made what is in them or found it there: a start killed between a make and its flush leaves a name the power may still take, with every answer under it. The `project` file is made as a hold and the root's id are (2.3, 2.9), whole or not at all, so of starts at the same moment on an empty root one makes each and the others read it. It draws its word, writes `#log/<word>` whole (a side name, then a rename) and flushes it and `#log/`. Its lease thread touches that one file each `touch_ns` (1 s), not each hold, so a thousand groups cost one touch a second *(the builder's pick)*. A taker judges a holder by this record, as the lock record is judged today: on another machine never; in this boot and pid namespace by its pid, dead at once; else by its touch, hung after `lease_ns` (10 s) and two more touches and a poll (`dir-lease.3` to `.6`). A judgment never makes a take safe; it only says when to take. Safety comes from the hold and the look (2.3, 2.5).

Its journal is today's: one stream, rounds, group commit, segments made at full size ahead, the reserve (SHELL 2.3). Chain numbers start at 1 each server start. Several server starts write their own files in `#log/` at once.

It reads the hosts' disk ids from every `<word>-hosts-<n>` in `#log/` that reads, of any word, with a record or not: each host's from the oldest such file that names it, by its modified time, so the first one kept stands, and none goes when a record is deleted or two starts keep at once *(the builder's pick)*. A root is at one address: one heard at a host and then at another that has none kept is kept for the other, and the first is again a host not heard; and a host heard on this server's own root is not kept *(the builder's pick: a Node made with one peer id at two hosts does not start)*.

Before it holds anything, the start raises its soft file limit to the hard one, since it keeps one open hold file a group *(reasoned: 2,000 groups pass a soft limit of 1,024)*.

### 2.3 Taking a group

A server takes a group nobody holds: no hold yet, the highest hold let go, or its holder dead or hung. In order (`dir-lease.2`, `.13`):

1. **Take.** Make `hold-<n+1>`, n the highest listed, with its word in it, whole or not at all: the line is written to a side file, `hold-<n+1>-<word>.new`, flushed, and hard-linked onto the name, which fails when the name is taken; then the group folder is flushed. *(A hold made by an exclusive create and then written has no word in it for a moment, and a taker that read it then took a live server for a dead one.)* The table's folder and its groups' are made before, and flushed into their parents (`data/`, `data/<table>/`), and so are ones found there with no `start` in them: a taker killed between the make and the flush leaves a folder the power may still take, with every write answered from it since, while a `start` is written only after that flush. Keep the file open for the life of the hold. On a taken name, list and judge again. A side file a crash left goes with the old holds (2.5). **Then list the folder again:** a hold above n+1 means this take lost, so close the file and judge again. Listing and making are two steps, and old holds are deleted, so a taker held up between them can make an old number beside the true holder *(searched: three servers up to `hold-5`, broken in 19 steps without the second list, clean at 9,484,042 states with it)*. **All of it goes through one open folder:** the taker opens the group's folder, and its lists, its side files, the link, the `start` it reads, the one it writes and its deletes name files under the open folder, not under the path. A path names whatever folder is there now, so a taker held up while the table's folder was deleted and made again would put its hold, or its `start`, into the new holder's folder, with a number the new holder never looks for *(found in the test world: two holders, and answered writes lost)*. In a folder deleted since, every make fails, and the take begins again; one moved aside takes the hold with it, and the look, which goes by path, finds it lost. The table's id is written into `start` (2.9) the same way: in a folder in which this server's own hold still stands. *(The builder's pick, how: names under `/proc/self/fd/<fd>/`, the open folder's own. A server needs `/proc` anyway, to judge a process by its pid. A port to a system without such names would have its second list show the hold it judged too, take its own file out if not, and begin again; what stays open there is a folder made again that has a hold of that number already.)* **A take that does not end with both groups lets go every hold it made** (2.6), whether it was beaten, its read refused, or it found while it waited for group 1 that group 0 is no longer its own, for which it looks each time it judges again. A beaten one then begins again. *(Else two takers each keep one group and wait for the other for ever.)*
2. **Read.** Read the newest `start` below n+1 (by the word `hold-<n>` names), the saved rows it names, the older ranges it names, and the lines of holder n from where its start says they begin to where its chain stops. A torn end and a bad row in the file of a start whose process is gone are judged as boot judges them today (SHELL 2.5), for this group's rows. A holder that is not proven gone may be writing while the file is read, so a bad row with whole rows after it can be a round half seen: read again from the bad row before judging. **Nothing is taken for empty that may hold rows.** A range with no log file is a missing file (below): a server start's first file has its name flushed before any `start` names that server start (step 4). A file whose head or first row does not read is empty only with no whole row in it or after it, as a cut leaves one; with one, it is a bad row with rows after it. *(A killed holder's log deleted or damaged so was read as empty: every write it had answered was gone, and nothing said so.)*
3. **Flush what was read.** `fdatasync` each log file read, by a read-only handle, before anything names it. A killed holder's last lines may be in the page cache alone *(read: today's boot does this, SHELL 2.5)*. A flush that fails marks this server start condemned (`<word>-condemned`), and the take is refused. A take that finds the mark of the server start it would take after, or whose lines it would read, refuses that table and marks nothing: no flush of its own failed, and its other tables are sound.
4. **Write `start-<n+1>-<word>`** whole (a side name, a rename, a flush of the file and the folder) before the holder adds anything (`dir-lease.16`), and only once this server start's first log file is named and `#log/` flushed (SHELL 2.3).
5. **Lead.** Give the kernel the rows and the log as read; with one copy it stands at once (HEAL 2.4). The restore's pieces (SHELL 2.6) number the rows read from 1, in the order read, and end where they end, not at the kernel's own chain number, since they come from several server starts' files; a group the take read no row of comes as one empty last piece *(the builder's pick: a piece's chain numbers say only the order)*. Each take only adds ranges after those it found, so a trace reads what any life's numbers name from the newest `start` alone, whichever server start is the older.

Take first, read second: with the order reversed a write is lost in 1,345 states *(modelled: `Take.tla`)*. Two servers that split a dead one's groups each do this for their own groups, both read the dead start's files, and neither changes them. A line an old holder writes later is in no `start`, so it counts for nothing.

**A missing file.** A file that a `start` names and that is not there, or a file whose rows stop, with nothing written after them, before the place where the range or the next file says they end: look at the hold, read the newest `start` again. If this server is still the highest and the `start` still names the file, the table stops `broken` and says so *(reasoned: a guard; `Share.tla` finishes clean with or without it)*.

**A deleted folder.** A copy begun anew under the root's old peer id would be a voter that forgot: the others still count its votes, and the rows it said it had. So a root remembers each table it holds a copy of outside that table's folder, in `#held/` (2.9), and a take that finds the table there and, in a group's folder, no hold or no `start` is refused: the group had both before `#held/` named the table, and never lacks either after. The table is broken (below, `journal-unreadable`), and says that its folder was deleted and what a person can do: put it back and start the server again, or, to have this server take a new copy, stop it and delete its `data/`, which makes it a new peer. The take looks before it makes anything, so an `rm -rf` under way ends, and again where its read finds no `start`, for a delete that passed between the two. A server that loses a table this way while it runs is refused when it asks again (2.6). A root whose `data/` was deleted whole remembers nothing, and rightly: it has a new id.

**A broken table stops alone** *(the builder's pick)*. A take that is refused, for a file or a folder as above, a log that cannot be read, a group whose rows do not follow (`group-tainted`), another start's mark (step 3) or two names in one folder (`config`), says nothing about the server's other tables, so they go on. Every kernel thread is told the table is lost with no holder (2.6). An open that waits for it fails with the refusal's code and words; one that was answered before stands with no leader, its rows as they were. The server's log says it once and health lists it, as [server/DESIGN.md](../server/DESIGN.md) 2.10 says. The tables of one server start share its log, so a row there that does not read breaks each table whose read passes it. A broken table stays so for the life of the server start: nothing is taken again until a start reads the folder anew. The server itself stops only for its own disk: its own write or flush that failed, or a folder it cannot list or make, whatever the table.

### 2.4 What `start` says

`start-<n>-<word>` names, for its group: the table's name, the copy's id, the table's id (before the first entry, a candidate or a kept one, 2.9), the hold number and word; the term, vote and commit at the take or the last save; the newest saved rows (file, index, term, or none); for each older hold whose lines are still needed, in the order of the holds, its server start's word and a range of chain numbers that count (one server start may appear more than once); and the chain number from which this holder's own lines begin.

**Where its own lines begin** is after everything this server start has queued for the journal, not after what it has written: the journal thread gives the place, asked through the same queue as the rows. A server start that lost or let go a table and takes it again may still have the older hold's lines in the queue; inside the new range, the next taker would read an old line at an index already filled, which either replaces an answered write (Raft's rule) or stops the restore (the kernel's check that a restore's entry rows follow each other) *(searched: broken in 16 steps with "after the last line written", clean at 857,059 states with "after the last line queued")*. *(The builder's pick, how: a table lost is taken again only once each kernel thread that held a group of it asks for its folder, and a thread asks once every row it handed the journal is flushed; the place, read once the new holds are made, is the chain number the journal thread gives next, so every older line of the table is below it.)*

**Ranges, not a number in each row** *(the builder's pick)*. One server start may hold a group, let it go and take it again inside one file. A range of chain numbers says exactly which of its rows count, so no row needs a holder number and the journal row keeps its shape (SHAPES 6.3). The term, vote and commit in `start` are why a group taken in the middle of a file never needs that file's head: after a save, `start` names no older lines, and the vote is still there.

### 2.5 The look

**When.** After each flush, for each group with an answer waiting on rows that flush covered; and before the folder's voice is used any other way: a vote, an append's acknowledgement, a leader counting its own copy, and a fresh read, its own or a leader's (`dir-lease.8`). *(Modelled: `Speak.tla`, three computers with real voting and two servers on the first that may take its folder at any moment: finished at 5,450,558 states with no answered write lost and no stale fresh read. With no look before a fresh read it shows old rows in 21 steps.)*

**How: two `stat` calls a group, in order, and one name a round.** First `hold-<n+1>` must be absent. Then `hold-<n>` must have the device and inode of the hold file this server keeps open. And once a round, the segment being written must still have its name: `rm -rf data/` deletes one file at a time, so a server that makes a table's folder anew after the delete passed it has a good hold and a log file with no name *(searched: broken in 6 steps in either order of the delete; clean with the third look)*. An inode that is open is never reused, so a `hold-<n>` made anew after `data/` was deleted or moved aside has another one; no read of the word is needed *(reasoned)*. The order is a rule: look for `hold-<n+1>` first. *(Checked: `look.py` walks every order of the two looks and the two deletes; it breaks in each of the other three ways.)*

**The segment's name is asked of the open file, not by a `stat`** *(the builder's pick)*. When a segment is opened for writing, its name must be the open file's, by device and inode; the system is then asked the open file's own name (`/proc/self/fd/<n>`), and each look asks it again. Another answer means the file, or a folder above it, was deleted or moved. A `stat` of the name each round reads the file's times, and on a kernel that keeps fine times (Linux 6.13 on) the next write to a file whose times were read stores a new one, which the next flush writes too *(measured on the cloud box, provisional: a round of one 200-byte write and its flush took 45 µs, 86 with the `stat`, and 47 with the open file's name asked; the cause is reasoned, from a `statx` that asks for the inode alone, which cost the round nothing)*.

**Old holds** are deleted lowest number first, and never the highest. With the other order, C at 3 deletes `hold-2` before `hold-1`, and A at 1 finds no `hold-2` and its own file, and answers a write C never read *(checked: `look.py`)*. Old holds, old `start` files and old `rows/` files go only after this holder's own new `start` is written and flushed, and then a look passed: without the look, a beaten holder that saves deletes the rows the next taker read of in the old `start`; without the `start` first, a holder that dies there leaves nothing to stand on.

**A lost table reaches its kernel thread before the mark of the same flush**, since a mark covers all of that thread's groups: a mark first would release the lost table's answers with the others'.

**A round with no answer waiting looks at nothing**, the segment neither. **So a holder looks at each touch too:** after each touch of its record (`touch_ns`, 1 s) the lease thread looks at group 0's hold, the one a taker makes first, of each table this start holds. When one fails it asks the journal's thread for the look it makes after a flush, which tells the loss in the order above; the journal's rounds pay nothing. Without it a beaten holder that nobody writes to never learns that its table went, and leads on, its readers waiting on rows that stand still *(found in the test world, 5.1)*. *(Measured on the cloud box, provisional: 2.8 ms a touch with 1,000 tables, 0.3% of one core, on a thread that does nothing else.)*

**A fresh read** waits for a look that begins after it was asked. Node names the read's group in the step's buffer, and the journal thread looks for it before its next write, so a read waits for no `fdatasync`, neither its own nor one of the rows queued beside it; the look is answered to the thread as its last durable mark given again (SHAPES 10.4). A leader's word for another server's read waits the same way, and so does a follower's word to a leader that counts voices for one. Reads asked while a look is out share the next one *(the builder's pick; a buffer marked "flush", as a restore marks one, would have a read wait for a write and a flush it does not need)*.

**Its cost** *(measured on the cloud box, provisional; `crates/io/tests/look_time.rs`)*. A round of one 100-byte row a group, from its hand-in to its mark, p50 in µs:

| Groups with an answer waiting | The segment's look alone | Each hold's look too | The holds' looks by themselves |
|---|---|---|---|
| 1 | 73 | 74 | 0.7 |
| 16 | 185 | 194 | 16 |
| 1,000 | 762 | 1,818 | 903 |

So a hold's look costs about 1 µs, and only a round with many hundreds of groups in it feels it. A fresh read waits 12 to 15 µs more on a quiet journal and 44 to 49 beside rows flushed back to back (p99 171 to 190). One server's writes, against the code before the look, are level inside the box's noise: one write in flight 248 µs at p50 against 238, and 377,000 a second against 370,000 with 256 in flight. PERF-08's bar stands.

### 2.6 Lost, gone and let go

**Beaten** (a group's look fails): the table is lost. In D1 a table is held whole (2.10), so losing any of its groups lets the others go too. Its answers that wait are never given; its copy is closed whole, as `Drive::close` closes a resource today; a client asking is told `moved`, with the new holder's address from its record, and a client whose rows of the table come from here is sent there too, since these rows stand still from now on: each `SUB` a client's link holds of the table, and each that comes while it is lost, is ended `END moved` with that address (SHAPES 7.6), or, a new one with no address known, `END retry`. How *(the builder's pick)*: the journal thread hands every kernel thread the table's loss, by the hand-off that names a holder to an open that waits (SHAPES 10.4, form 15), with no address when no live server holds the table, as when its folder was deleted; an ask is then told `no-leader`, as of any group with none. A write judged and not answered is told `unknown`, as when a table closes. The open the server was given still stands, so the table's thread asks for the folder again in the step that loses it, with no new open: the ask goes to the store's thread once the thread's rows are flushed (2.4), waits while another server holds it (2.10), takes it when that server stops or dies, and its copies start again from its log *(the builder's pick: a table a server holds and one it waits for are then the only two states an app's open has, and losing one is going back to waiting)*. Other tables go on *(modelled: `Share.tla`, losing one group leaves the others alone)*.

**Gone** (the round's look of the segment fails): `data/` was deleted or moved. The server stops whole, since its log has no name and a table it took again would be written into a deleted file *(modelled: `ShareWipe.tla`, 9 steps without the stop)*. The stop, `dir-held`, says which file went: the log file, or the record (2.2). If only one table's folder went, the log still has its name, so only that table is lost.

**A clean stop** flushes, then appends "let go" to each highest hold it has, with the chain number where its own lines stop, flushes those, and only then deletes its record `#log/<word>`, last. A start with no record is gone (2.2, 2.8). The next server takes at once, with no wait for a lease. The hold itself stays: deleted, the numbers would start again. The same "let go" line, with where the lines stop, ends a table a server lets go while it runs on (the tidier; later the hand-over), so no open range is left over its own log.

**A hung holder that wakes** may write more lines into its own files. No `start` names them, and its next look ends the group or the server. The client sends the write again; the write's id keeps it from counting twice.

### 2.7 Saving

A save writes the group's rows (HEAL 2.10's cut, built in `snap.rs`) to `rows/rows-<n>-<word>-<index>`, flushes it and the folder, then replaces this holder's `start` by one that names the rows and no lines below them. It saves when the log since its last save is as big as all the server's saved rows together and 64 MiB at least, or when a learner needs one; and a taker saves at once when what it read is small, or when its `start` would name more than a few server starts' ranges, as every save under `fero run` is a new server start *(the builder's pick)*. A group with nothing new since its save is never saved again for the log's sake; but before a delete, an idle group's `start` is written again with a later place for its own lines and the same rows file, with no rows written, so its open range never pins the log for ever.

### 2.8 Deleting a log file

In this order, all of them:
1. The file is an older one of this start's own, or one of a server start whose process is **gone**. Hung is not gone.
2. For every group, its highest hold has a `start`, and that `start` names no range in the file. A hold with no `start` yet means a taker is reading: keep the file.
3. No recording points into it (`input-recorder.4`); a log file stays while its server start's recording is there, and the tidying of `runs/` by size counts both.
4. No reader, pin or history window of a group in this server still reads it (`tier.10`).

*(Modelled: `Share.tla`, one computer, two groups, two or three servers, takes at any moment, kills, hangs, two log files each, saves and late deletes: finished clean at 1,306,703 and 400,031 states. Deleting a hung server's file loses a write in 9 steps; deleting while a taker reads, in 15.)* A table nobody opens would keep old files for ever, so the server that tidies takes such a group, saves it and lets it go; that needs no app code.

### 2.9 Founding on one computer, and the ids

**The root's id.** `data/#id` is made once, by a side file hard-linked onto the name, so two servers that start at once agree on it. It is the copy's id for every group on this root, and the peer id is the first eight bytes of its hash (HEAL 2.1 changes to say so). A server at a new address with the same root is the same peer; a root whose `data/` was deleted is a new one, as a wiped dir is today.

**What a root remembers.** `#held/<table>` holds the table's id. It is made whole or not at all (as a hold is, 2.3), flushed with `#held/` and `data/`, and never touched again. The store's thread makes it once the create below is answered and before it passes the answer on: so before any copy of the table opens here under that id, and before a `start` marks an id kept, which a copy does only after its first entry. *(The builder's pick, since the mark comes too late: a founder answers from its first entry, and a folder deleted between that entry and the mark would let the same server found a second log under the same id.)* A take that writes a `start` marked kept makes the file where it is not there, as in a root an older fero made. Every order of the writes and a crash is safe: a candidate with no `#held/` file has no copy yet, and its next taker asks the store again; a candidate with one is a founder cut off before it was done, and goes on, since its folder has its hold and its `start`; a kept id always has one *(a row of `io` stops a founding at each of its disk calls, and deletes the folder after)*. A founding has three flushes more for it, and nothing after a founding has any.

**Founding, while a computer may have several roots.** The opener of a table with no folder makes `data/<table>/` and group 0's folder, and takes `hold-1` there. A taker of group 0 whose read finds an empty log founds as HEAL 2.3 says: its candidate id is the table's id in its `start`, marked a candidate and written whole before the store is asked; the store is today's, `objects/` beside the roots, one for the computer; the store thread looks at group 0's hold before the create, and if it was lost takes the table again and waits (2.10). An adopted id is kept the same way, marked kept. A taker that finds a first entry takes the id in it. A server start's read of `start` at boot, for the ids it knows, takes in every table, one whose holder looks live with them, so a client that asks before the app's open is told to wait and not that no such table is here (HEAL 2.13). The read may be old by the time it takes the table, as other starts share the root; so the take's answer to the opener (HEAL 2.3) is what the take found: a write is answered with the candidate `start` holds, if any, and the opener goes on with that one; a write or a create is answered kept when `start` holds the id or the take read the first entry, and the opener opens with that id and asks nothing more (`genesis-conditional-create.6`) *(the builder's pick: else a server whose boot read a candidate another then founded asks the store, hears its own candidate and founds a second first entry)*. *(Checked: `HealFound`'s sixth reading. The take alone founds once for each root, not once for each computer: two roots of one computer each find an empty log and found, `OneId` broken in 5 states; with one store for the computer every run holds.)*

**A copy deleted that was the only one.** The store still names the table's id, and no root has a copy under it. Another root of the computer might, for all a server knows, so none founds the table again, whether its folder went or `data/` whole: each open of it waits with no leader, and the server's line says what ends that, the copy put back, or, with every server stopped, the store's file of the table deleted ([server/DESIGN.md](../server/DESIGN.md) 2.10). Once the store goes, a root's `data/` is all there is: one deleted whole begins every table anew, and a table deleted whole, its folder and its `#held/` file, begins anew under a new id. A command that deletes a table must delete both, the folder first: D3 and D4's page.

**When the store goes.** Once `fero run --servers 3` shares one root (D3 and D4 in), a computer has one root, and the take founds alone: the candidate needs no mark, since a founder that dies before its first entry is flushed answered nobody, and the next taker founds with its own id *(checked: the same reading, every run with one take for a computer holds, a crash included)*. Then `objects/` goes, and with it `store-calls.1`; `genesis-conditional-create.7` is said of the take. Several machines still found only where the settings name one computer.

### 2.10 A table is held whole, until D3

In D1 a server takes a table's group 0 first, and only group 0's holder takes the others; who loses group 0 lets the others go. A second group would need the table's id, which only group 0's log has, and a half-held table is a state nothing needs yet. So the kernel closes a whole table, as now, and a group's own close comes with D3.

**What the second server's own code sees.** An open of a table that a live server holds waits, and says who holds it, by its address; it takes the table the moment that server stops or dies, and its open then goes on. A client asking the second server is told `moved`. How: the waiting take reads the holder's address from its record and hands it to the kernel thread whose open waits (a hand-off, SHAPES 10.4), which says that the open waits (kind 15, each time the holder is another; server/DESIGN.md 2.10's log line and health say it once) and answers a client's check of that name, not open here, `moved` with the address in place of `retry` *(the builder's pick)*. The `moved` carries the first wait an early `retry` has (HEAL 2.13), so a client that two servers send to each other never asks in a loop with no wait; and an address that is this server's own, as the record of a dead start moved here from another computer may hold, sends nobody anywhere: the answer is `retry`. A name whose id the start read at boot opens at once, before its take is judged; when that take then waits, the table is told lost to its kernel threads, with the holder's address, and from there on it is a lost table that waits (2.6). D3 adds the hand-over, a group at a time, with this rule: a server that takes another group reads the table's id from group 0, flushes what it read, and looks at group 0's highest hold once more.

**A root that came from another computer.** The record of its last holder names that computer, and a start on another machine is never judged dead (2.2), so each open here waits for good. That is the rule, not a fault: from here nobody can tell a server that stopped from one that runs on there with the same folder. The line in the server's log names the holder: its address, its computer (the machine id) and its record, `data/#log/<word>`. A person who knows that server is gone deletes that one file. A start with no record is gone (2.6), so the take goes on at its next poll, with every line the old start wrote; and if the old server did run after all, it finds its record gone at its next touch and stops (2.2).

**`fero run --servers 3` keeps three roots** until D3 and D4 are both in: shared by three servers, one root would give one that works and two that wait.

### 2.11 Reading a root with no server

A person, the debugger or `unpack` reads a group by its newest `start`, as a taker does, but never makes a hold and never deletes. It reads only files a `start` names, so it never reads an old holder's late lines as the group's. After reading, it looks at the highest hold again; if it changed, a take came meanwhile, and it reads again.

### 2.12 Refused, and open

- **A network or synced folder** is refused at the start: another machine's new file may be seen late, so the look could lie. The start checks the filesystem kind of `data/` *(reasoned)*.
- **A copied root** (another computer, or two containers from one image) is one voter twice, and no number or word catches it. With one copy it is a fork nobody mixes up until the two meet; with three it could break the vote. Open, to be settled before several machines, not before D1 (7).

## 3. Bytes

- `hold-<n>`: a line `fero-hold 1 word=<16 hex> made=<ns>`, and a second line `let-go <ns> upto=<chain>` once let go, `upto` the chain number where the holder's own lines stop; a torn second line, or one with no `upto`, counts as not let go (SHAPES 6.1 gains it).
- `#log/<word>`: today's lock record's line, with the address (SHAPES 6.1).
- `#held/<table>`: the table's id, 16 bytes.
- `start-<n>-<word>`: a file of SHAPES 6.2's header form (kind `start`), then the fields of 2.4, under one checksum.
- Segments keep SHAPES 6.2 and 6.3 byte for byte; the header's epoch field holds the word and its member field the root's id. The journal's format version goes from 2 to 3, so an old dir is refused and not misread.

## 4. Rules

The `dir-lease` family is said again of holds, in place: `.1` (a hold made in one atomic step), `.2` (take before read), `.3` to `.7` (the start record judged and touched as the lock is today), `.8` (the look, per group), `.13` (a new, higher number), `.14` (names carry the word), `.16` (`start` written whole before any add), `.17` (older lines read only within a `start`'s ranges), `.18` (roll by a new file). `.9` to `.12` (the takeover marker) and `.15` (retired folders) retire, since an exclusive create of the next hold does their work. New: the second list after a take; own lines begin after what is queued; the look's order, and the segment's name once a round; old holds deleted lowest first, and old files only after a new `start` and a look; a lost table reaches its thread before the mark; beaten ends the table; gone stops the server; let go, with where the lines stop; a table held whole. `journal.9` and `.10` become the delete rule of 2.8; `disk-incarnation.2` is said of the root's id; `genesis-conditional-create.7` and `store-calls.1` stay as they are until the store goes (2.9). The count stays inside slice 2's budget plus its 5 % (ledger-gate).

## 5. Tests

- **Rows tables** in `io` over `FaultDisk`: each step of the take killed at each point; a taker held up between the list and the make; a table let go and taken again by one server with lines still queued; a hung holder that wakes; `data/` deleted and moved aside under a live server, and `rm -rf data/` one file at a time under two servers; one table's folder deleted; each order of the look and of the deletes, the three bad ones red (`look.py`'s cases); an idle group beside a busy one, the log staying bounded; a missing file found once and twice.
- **The test world** gains roots shared by several servers, a server that hangs past the lease, and `data/` deleted under a live server: 5.1. Every kept line moves once, with the file names and the start order.
- **The models** (`models/disk-form/`): `Take.tla`, `Wipe.tla`, `Share.tla`, `ShareWipe.tla`, `Speak.tla`, and the searches `look.py`, `names.py`, `ranges.py`, `wipe.py`, run again with the page; `HealFound`'s sixth reading, the take in place of the store (2.9), done.
- **Timing**: the look (2.5), a take with and without saved rows, and a clean stop's hand to the next server.

### 5.1 The test world's shared root

*Fixed before the code and before any run. The world is SHELL 5.1's; `crates/sim/src/full_root.rs` holds what is new.*

**The world.** Three servers of one computer share one root: one disk, one root id, so one peer id, and no member link, since a server on this server's own root is no peer. Two clients, `orders` and `totals`, `base`'s chaos with no scripted frames, each flush taking one of E-01's times as on `disk`. The world stands in for `io` in a small form of its own:
- A server start's word is its server and its life. It has its own lines in the log. A row handed over is queued, reaches the file when the next flush starts, and is flushed when that lands.
- A table is one folder with one line of numbered holds for both its groups (`io` keeps one a group; its tables of 5 hold that half), each with the `start` written for it: the ranges, where its own lines begin, the table's id and its mark.
- A take goes by steps, each at a tick of its server, 0 to 3 ticks after the one before, drawn: judge the highest hold; make the next; list again; read the newest `start` and the lines it names, flush them and write the new `start`; look, delete the old holds, answer. One take in eight is held up for 20 to 99 ticks between its list and its make.
- A server touches its record at each tick. One not touched for 20 ticks is hung, and its tables may be taken. It looks at each table it holds at rest twice in that time, rarer than `io`'s each touch (2.5), so a beaten holder has longer to do harm.
- Node is handed what `io` hands it: the store's answers (kind 5), the holder of a table waited for or lost (kind 23, form 15), a loss before the mark of the same flush, a fresh read's look as the last mark again, and a restore's and a read-back's rows numbered from 1 in the order read (kinds 6 and 22).

**The configurations and their faults**, each drawn from the world's own stream, so no other configuration draws or hashes otherwise:

| Fault | Where | Odds |
|---|---|---|
| A server is killed: its queued rows go, its written ones stay | both | two in three of the crashes `base`'s chaos draws |
| A server stops clean: all flushed, its tables let go, its record deleted | both | the other third |
| A server hangs, then goes on where it was | both | each server 0 to 2 times a seed, from a tick in 20 to 379, for 5 to 84 ticks |
| The computer crashes: every server down for 3 to 12 ticks, every line no flush covered lost | both | half the seeds, once, at a tick in 100 to 299 |
| Something is deleted under live servers | `root-gone` | each seed once, at a tick in 100 to 299: half the time `data/` whole, else one table's folder, drawn |

`shared-root` runs with the product's clients and with the Rust driver's. `root-gone` runs with the Rust driver's alone: a deleted table begins again at entry 1, and the product's clients' monitors read each log from its first entry.

**The monitor `root`**, five clauses. A plant is the rule named switched off in the world's own stand-in, or in the kernel where it says so; each is to be red by the clause named, or by one that reads the same slip later (`raft`, `one-leader`, a restore the kernel refuses), on some seed of 1 to 200 of `shared-root`, `group`, except where a scripted run is named.

| Clause | It is red when | Its rules | Its plants |
|---|---|---|---|
| (1) `beaten` | a server applies an entry, and so may answer from it, once a later hold's `start` was written that does not name it | `dir-lease.8` | the look always passes; the mark handed before the loss (a dial of the world) |
| (2) `lost` | an entry any copy applied is not at its index, in its term, in what a reader finds: read at each new `start`, after a crash of the computer from flushed lines alone, and at the end. Entries applied before the table's folder went are let off | `dir-lease.2`, `.13`, `.16` | read before the hold is made; no second list; `start` left unflushed |
| (3) `fresh` | a fresh point the product's clients ask is reached below the highest commit any server's lines hold at the call: the `fresh` monitor every configuration has, over the servers of the root | `dir-lease.8` | the kernel's `dir-lease.8/read` |
| (4) `reader` | a row a take, or a reader with no server (2.11), counts was written under a hold after the next hold's take had read | `dir-lease.17`, `.16` | the ranges passed over, a start's lines read to their end; its own lines said to begin after the last line flushed, asked before its queued rows are (`dir-lease.16/place`) |
| (5) `rest` | the seed does not settle: once calm, each table is held by one live server whose copies lead and have applied all they hold, every open there is answered, every other live server's open waits and was last told that server's address, and each client's write has its last answer, so each client followed | 2.6, 2.10 | the holder's address never told (a dial of the world) |

- *No second list* needs two more takes while one is held up; if no seed of 1 to 1,000 reaches it, a scripted run in `sim`'s tests does.
- `raft`, `one-leader`, `one-id`, `journal`, `frames`, `node-asks` and `flow` read this world as any other. `finish` reads each table on the server that holds it. `durable`'s majority and `voters` (2) are of several copies, and a shared root has one: clause (2) reads it.
- A refusal of a first send waits for no mark once the log end it was judged on has committed (`client-sessions.7`), so a beaten holder can still give one, as a leader cut off on another computer can. It is counted (`late-refusals`), not red: 2.5 asks no look of it.
- *Reach*, over seeds 1 to 200 of each, counted and printed: a table taken from a server killed, from one that let go and from one that hangs; a hung server that wakes with lines queued and finds a table lost; a table taken again by a server that lost it; a make that lost to another's; a second list that gave way; a computer's crash that lost lines; and on `root-gone` a server that stopped `gone` and a table founded again. Each is above 0, or named here as not reached.
- *What must not move*: no other configuration shares a root, so every other line stays the same byte for byte.

**Found.** The first runs found four faults, of `io` and of this page: a beaten holder at rest that looked at nothing (2.5 now has a look at each touch); a restore at boot that waited behind a live holder (2.10); a hold made by its path in a folder made again (2.3 step 1); and a table founded a second time under its old id after its folder went (2.9's `#held/`). They are mended, the world does as `io` does, and no dial stands in for any of it. The frame above did not move. Seeds 1 to 1,000 under `group` and under `one`, where no range is named:
- **`shared-root`** is green, with the Rust driver's clients and with the product's, but for `one` 782 with the product's: no client there had a view open before the writing ended, so none wrote, and the runner lets no seed pass with nothing written. One seed in nine under `one` has a single write for the same reason.
- **`root-gone`** is red on every seed, 1 to 6,000 under both, by clause (5) `rest` alone, and only for the tables deleted: while `objects/` stands, a table whose only copy went is founded by nobody (2.9). It ends in words of its own, `finish: a deleted folder left it unsettled`, or `a deleted data/` on the 3,011 seeds that delete `data/` whole, so `--may-fail` lets off this and no other red. Every other clause and monitor is green, and no seed stops a server but by its `data/` gone.
- **Each plant is red**, first on the seed named, `group`: `dir-lease.2` 1; `.8` 1 (`raft`; clause (1) on 8); `.13` 198 (`finish`: one server holds other rows); `.16` 6; `.16/place` 10 (`one-leader`); `.17` 1; the mark handed first 3; the holder never told 1; and, with the product's clients, `dir-lease.8/read` 1. So no scripted run is needed for `.13`. `.16` is red by clause (5), no more by (2): a `start` lost in a crash of the computer leaves `#held/` alone, so the table is refused and its rows are not read as none.
- **Two more plants**, for what was mended: `dir-lease.8/rest`, the look at rest, 23 (`one` 79), by clause (5); and `disk-incarnation.2/note`, `#held/` not read, on `root-gone` 436, a second log under one id that stops the server's process.
- **Reach**, seeds 1 to 200 of each setting together: taken new 750, from one killed 1,699, let go 542, hung 465; lost by one that woke 276; taken again 361; a make that lost 3,279; a second list that gave way 163; lines a crash lost 258; late refusals 35. On `root-gone`, stopped `gone` 574, a take refused by `#held/` 1,462. A table founded again is not reached there, and may not be: with `disk-incarnation.2/note` off it is.
- **`replay` does not read a shared root**: a server's trace holds its own rows alone, and a group's log there is several servers'.

## 6. Order of work

- **D1.** The tree, the server start, the take of a whole table, the look, lost and gone, let go, the restore from `start`, founding through today's store with the candidate in `start`, an open that waits for a table held elsewhere and `moved` for its clients. Kernel: a fresh read waits for a look; a lost table closes before its flush's mark. `io`: `dir.rs`, `lease.rs`, `boot.rs`, `store.rs` and `reader.rs` give way to the hold, the start and reads by range.
- **D2.** Saves into `rows/` (`snap.rs` wired), the delete rule, the tidier for tables nobody opens.
- **D3.** Handing a group to another server of the root, one at a time, and the client following it.
- **D4.** A follower with no folder, in memory, so a take reads only the tail.
- **D5.** A tiny second form in the test world (a map with a conditional write) that passes the same answer tests.
- **Once a computer has one root** (D3 and D4): founding by the take, and `objects/` goes (2.9).
- Then several machines, each with its own root.

## 7. Open points

1. A copied root (2.12). Before several machines.
2. How many groups a table starts with. Measure open time, memory and idle cost at 2, 6 and 12 groups a table, with ten tables open. If 6 costs little it is the builder's pick, with a line to the owner; if it costs much, it is the owner's, with the numbers. The test world keeps 2, with one setting at 6.
3. Who gives a group to a joining server, and how a save does not move every group away and back (D3).
4. Two roots on one computer named in one `hosts` list, once the store goes (2.9): refused at the start, or founding only at the root named first. Before the store goes.
