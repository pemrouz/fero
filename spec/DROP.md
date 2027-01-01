# Removing a table

`await fero.drop('shop')` removes a whole table: its rows, its history, its name. It is step A14 of [SURFACE.md](SURFACE.md) and holds the rules `resource-drop.1` to `.3` (V5-64). Built. Section 1 has the picks, section 2 how it goes, section 3 what people see, section 4 the files, section 5 a stop at each point, section 6 the bytes, section 7 the tests.

## 1. The picks, one line each

1. **A drop is a few lines in the table's own logs**, so it needs no lock and no server of its own. The table's first group, its **home**, takes the ask; every other group then closes its own door; the home writes the last line.
2. **Nothing new travels.** A group's leader reads the ask from the table's own records, which every server that holds a group keeps (`home-records.1`), as it learns everything else of the table. What it says back goes as growth's records do (HEAL 2.5).
3. **A name is never deleted in the store, only marked.** The mark is made as a founding is, by one exclusive create. So two servers that finish one drop, or one that hung and wakes late, can never take a newer table of that name away.
4. **A folder is moved before anything in it is deleted.** One rename takes the table out of `data/`, and it can happen once for a table. So a crash leaves the whole table, or one that is surely gone.
5. **The app's process closes the table as `close()` does.** The kernel says that the table was dropped, and the ordinary close runs: no second way to end a table.

## 2. How it goes

1. **The ask.** Any process of the project may drop a table, as any may write, until the door is built (V5-24 item 2). A client asks by the name first. A server that has the table open gives its id, once the store has said that this id is not marked (section 4): a server that was away may still have open a table that the others removed, and a drop of that would be told `done` while the name's table lives on. Then the client asks by the id, and any server that has it open takes that ask and holds it. It has the leader of the home group put the record **asked** in the home log, as it sends a group's record there (HEAL 2.5), and asks again each second until its own copy shows it. Each ask, at any server, waits for the one last line.
2. **The doors.** From **asked** on the home group takes no new ask: a write, a call, a read or a subscription is refused `dropped`, a code inside fero. Until that line is committed it is told `retry` instead: a line that only its leader holds may still be lost with it, and then the table lives on, so nobody may have been told that it was removed. The leader of each other group sees **asked** in its server's home records and puts **closed** in its own log. From that line on its group takes none either. Once the line is applied there, the leader tells the home group, which puts **told** in the home log for that group; it says so again each second until its own home records show it.
3. **The mark.** Once every other group is told of, no group of the table takes a write any more, and none ever will. The home's leader has the store mark the table's id as gone (section 4).
4. **The last line.** Then it puts **gone** in the home log. Each server whose copy applies it answers the asks it holds, `done`, and tells the app's process, which closes the table. A leader with other copies closes one election timeout later, so that they hear of the line from it.
5. **The files** go once the close has let the table's folders go (section 4).

*Why the doors come first.* A write taken by one group after the name was free would be answered `done` and be in no table. So a drop is answered only after the last line, and a name can be founded again only after every door is closed.

*A group with no majority* holds the drop up where it is, as it holds up a write. The table is then closed in part: the home refuses, the group that lives on takes writes until it sees **asked**. Once the group is whole again the drop goes on by itself.

*A copy that was away* never hears the last line from a group that has closed. So a copy of a home group that hears of no leader for a second asks the store whether its id is marked, and again each second. A marked one is told as **gone** is. A copy that may not stand for election hears of none either once its leader has been silent for two election timeouts: no election of its own would tell it. A start that takes a table asks so too, before it opens it.

*Who comes later.* A server that has closed the table keeps nothing of it, and one that started since never had it. So whatever names the id of a table that is not open there, a write, a call, a reader, a drop or the check of a name, waits while the server asks the store whether that id is marked, once for all that came in one step and once more for all that came while it asked. A marked one is refused `dropped`, and a drop of it is `done`. One that is not marked is refused as it is without a drop: `wrong-cluster`, or `retry` to a reader and a drop. A client names the id it had in each check it sends for a name (SHAPES 7.5 field 3), on a link it opens anew too, so it hears of the drop from a server that has a newer table of that name as well.

## 3. What people see

- **The caller**: `await fero.drop(name, options?)`, in a server and in a client, a page too. The options are an open's `project`, `hosts` and `rendezvous`, and `timeout`, 10 s as a call's. In a server's own process that server does it, unless the call names other servers. It gives nothing back, and resolves once the table is gone and has closed in this process too: an open right after it founds a new, empty table. A table of fero's own, whose name begins with `#`, is refused `bad-name`.
- **A name that is not there** resolves, as a remove of nothing does, in a server's own process, which opens it for the drop, a new table where there was none, and drops that. A client's drop needs a server that has the table open, since one that does not can't say whether it is there. So it asks until its `timeout` and is then refused `timeout`, with a hint that says nothing was removed; once a server was asked to drop it, the `timeout` is `unknown`, since the drop goes on there. One call removes one table: asked again, of any server, it names the id the first one gave, so it never takes a newer table of the name. Where the table goes by another's drop before this one has its id, the call is for the name's next table.
- **A table that is in a server's folder and not open there** is opened for the drop, in that server's process, whatever rows it holds, and closed with it. A broken one (DISK 2.3) rejects with the error its open gives.
- **A server whose app has the table open** says in its log that it was removed. If that was all it had open it stops, as at its last `close()`, and says so.
- **An open that waits** for a table that goes meanwhile goes on, to the new one of its name.
- **Everyone else who has it open** hears at once. What is in flight answers `closed`, `unknown` where the write may have landed before the door closed and `refused` where the server said it came after. Links reject `closed`, a loop ends by throwing it, and a later read throws `ended`. Each error's hint says that the table was removed, by `fero.drop`, since the app's own `close()` gives the same codes (7.3 item 2 of SURFACE). A handle of the table stays closed when its name is opened again.
- **A name opened again** is a new table with a new id. A position kept from the old one is refused `bad-cursor`, since it carries the old id. A writer's first write to each slot of it names no number before it (`stream-numbers.3`), since its log has none of the writer's, and an answer that comes late from the old table says nothing of the new one. A client that opens the name while no server it knows by `hosts` has opened it again is refused `wrong-cluster`, as for any name no folder holds yet (V5-84).
- **Servers that open the name again one after the other** look like one to a client. What a server that has not the table open refuses, a write, a link or its check, goes to another server of the table, and ends `wrong-cluster` once each of them has refused it. An open never takes a table that this client knows was removed from a server that is behind, and that answer, or a `retry`, has it ask each of `hosts` again, one that had none before too.
- **A deriver** whose source or target is dropped stops for good, and its line says why ([server/derive/DESIGN.md](../server/derive/DESIGN.md) 2.1).
- **What was recorded of it** stays in `runs/` until that is tidied. `fero debug <name>` looks for the table the name has now, so it finds it no more.
- **Its bytes are on the disk for a while yet.** No read gives its rows any more, but they lie in the log that the tables of a server start share, and in `runs/`, until those files go (4). So do those of a row that was removed.

## 4. The files

**The mark.** The store names a table's id by a file `id-<hash of the name>` in `objects/` (SHAPES 6.12). A drop makes `gone.<id>` beside it, empty, by exclusive create, flushed with the folder; one that is there already is this drop's or an earlier try's. The name's file stays. A founding reads the name's file, and while the id in it is marked goes to the next name in line, `id-<hash>.<that id>`, and creates there. So every step is a create that only one server can win, and nothing is ever taken away (`store-calls.1`). A dropped name costs two small files for good, until `objects/` itself goes (DISK 2.9).

**A root alone** has no store (DISK 2.9). Its marks are in its own `data/#gone/`, beside the folders of the tables that went, where each server of the root finds them, and a dropped name costs the mark alone: the next table of it is founded under a new candidate, as any is there. Once others join the root, a server of it puts its marks in the store as it starts, before it reads its own tables and puts their ids there. So no other root opens a table that went, and the name's next table is next in line.

**The folder.** A server lets a dropped table go at its close, and the last of a folder's servers to do so frees it, on its store thread:

1. It lets its own holds of the table go. An ask of the old id finds no table here from then on.
2. It reads the id in the table's `start`; one that goes away under the read is looked for again. Another id, or none: a newer table, or its folder has moved, so nothing is done. A group that another live server holds (DISK 2.14): nothing is done either, since that server comes here at its own close.
3. It renames `data/<table>/` to `data/#gone/<table>-<id>/` and flushes both folders. A rename onto a folder that holds something fails, and what was moved there is never emptied whole. So a table's folder moves once, and a second server that comes late moves nothing, not even a newer table.
4. It makes the empty file `gone` in it, then deletes the groups' folders. The folder with its one empty file stays.

The table's note, `#held/<table>`, stays too. It says that a copy of that id must be there (DISK 2.9), which `#gone/` answers; the next table of the name writes its own over it. To delete it could take a newer table's.

A log file is held back only by a `start` in a table's folder (DISK 2.8), so the lines of a dropped table hold nothing once its folder is gone; the file goes as any does.

**Whoever meets a marked id.** A take that finds the id of its table marked frees it as above, and then takes the name anew: the server that held it ended before it was done. A table open here, asked for again once lost or read for the first time, is told that it is gone, as by the last line.

**At a start.** Each mark in `#gone/` is put in the store, if the root has one now. Each folder there with more in it than its one file is finished, from step 4. Each table whose id is marked is freed from step 1, before its id is given to anyone. The listings of `data/` pass `#gone` by.

## 5. A stop at each point

| The stop comes | What is there | Who goes on |
|---|---|---|
| before **asked** commits | nothing | the client asks again |
| after **asked**, or **closed** in some groups | a table that refuses, in part or whole | each group's next leader, from its own records |
| after the last **told**, before the mark | every door closed | the home's next leader makes the mark |
| after the mark, before **gone** | a marked id | the home's next leader, whose mark is there already; or a start, which frees the table |
| after **gone**, before the rename | as above | each server at its close or its next start, or the next open of the name |
| after the rename | a folder in `#gone/` | the next start |

An ask that had no answer is asked again, and finds the drop under way, or no such table, which is `done`.

## 6. Bytes

*Slice 4's draft.* One system record (SHAPES 8), code 7, **drop**, must understand, in the home log and in every group's: a kind `u8`, then a group `u16`.

| Kind | Log | Meaning |
|---|---|---|
| 1 | every group's | This group takes no ask from this line on. In the home log it is **asked**, in another group's **closed**. The group is the log's own |
| 2 | home | **Told**: the group named has applied its kind 1 |
| 3 | home | **Gone**: the table's id is marked in the store. The group is 0 |

Any other kind does not decode. The ask is an `ASK` of kind 6, a system record asked of the home group (SHAPES 7.5), with a record of kind 1, or of kind 2 between servers. Before this a client's link could send no kind 6; now it can send a kind 1. It may name the table by the resource check, its id then zeros: that one is answered as a check is, `done` with the id, and drops nothing. One that names the id is answered `done` once this server's copy has applied kind 3, or `retry` where the table is not open; a server's is answered as its group record is. One code is added, 147 **dropped**, inside fero only: what a closed door answers, on an `ANSWER` and on an `END`. A saved copy's table 9 holds the records in force (SHAPES 9).

Three forms of the store's ask are added to tape kind 5 (SHAPES 10.4): mark an id, and ask whether one is marked, with the number 0 for an id of no table open here; and one for freeing its files, which has no answer, and so has the one that lets go of a table closed alone (DISK 2.6). The main thread's list gains one item: the table of a number was dropped.

## 7. The tests

Written before the code. Each is red with its rule off, or with the fault it names.

- `crates/kernel/tests/drop.rs`, over one group and two, by hand: **D1** the order, line by line, with a thread for all and a thread a group; **D2** each door refuses a write, a call, a batch, a read and a subscription from its line on, at the log end and not at the apply, on a leader that won after the line was written too, and says `dropped` only once the line is committed; **D3** a home leader lost at each point, and the next one carries on and writes no line twice that matters; **D4** asks at two servers, one drop, both answered; **D5** a copy saved and loaded in the middle knows where the drop is.
- `crates/io/tests/drop.rs`, on a real folder, which has the rows of a table closed alone too (DISK 2.6): **F1** a drop, then the same name founded again: new id, no old row, the old folder gone, the note the new table's; **F2** a stop at each disk call of the mark, the rename and the deletes, then a start: the whole table, or none of it, and never one that is refused; **F3** two servers that free one table, one of them stopped at each disk call of it in turn while the other frees it and a new table is founded: the new one keeps its folder, and the one stopped goes on; **F4** two folders and one store: the one that was down frees its copy at its start; a folder alone drops with no store, and the one that joins it later has the name's next table, and never the one that went; **F5** an open of the name that a drop overtakes at each disk call of its take founds the name anew; **F6** two servers that share one folder's groups: the last to let go frees it; **F7** an ask of a dropped table's id is told that it is gone, whichever way it comes; **F8** an open of the name that comes just before the drop's own free founds it.
- `client/test/drop.test.ts` and `server/test/drop.test.ts`: every line of section 3.
- **The world `drop`** (SURFACE 5.1), below.
- **SC-13's drop clause** (V5-64): from the ask to the last file gone, under `settle.ms`, read on a real server with 1,000 and 300,000 rows.

### The world

`drop` is `methods`' world, three servers and two clients under crashes, cuts and lost leaders, with one table more, `stock`. What the seed draws:

- **A client** links the whole of `stock` and, a tick, writes one of four rows (1 in 5, at most 4 writes out), reads one fresh (1 in 20), and drops the table (1 in 125, one drop at a time). Each write has the id of the table whose handle it is made on and a number no other has. Once its link says that the table was removed it opens the name again, within 60 ticks.
- **A server life** opens `stock`, writes two rows, and one life in three drops it at a drawn tick. Once the table went it opens the name again, within 60 ticks.
- On half the seeds `stock` has a method, and every write is a call of it. A server life writes nothing there, since a server's own handle calls none.
- **In the heal** nobody drops. Each client and server opens the name again at once, and each client writes one row more to the table it then has.

The monitors:

- `no-done-after`: once a drop is told done, no write that starts later on a handle of a table that was open before that drop was asked is told `done`.
- `no-old-row`: a handle's links and reads give only rows that were written on a handle of the same table.
- `drop-keeps`: at the seed's end each client's link on the last table shows every row that a write to it was told `done` for, at that write or a later one.
- `dropped-freed`, in the simulator: at the seed's end no server holds a dropped table open, or its rows, its log or its note; and no step writes a row of one that its server freed.
- An open, a link, a write or a drop ends only with the codes of section 3, each by the heal, and two kinds end in one way more:
  - **A write** may also end `unknown`, on a seed where it is a call, since a call whose answer was lost is not run again; and `lapsed`, when its client's session did lapse while it was out. Never `timeout`.
  - `open-refused`: **an open** may be refused `wrong-cluster`, which says that no server has the table open, only when each server had it closed at some moment since the open began, between two tables of the name; a server that crashed since counts as one that had. It is made again within 60 ticks.

**The reading**: seeds 1 to 200 twice with the same lines and 1 to 1,000 once, green, with a thread for all and with a thread a group. In 200 seeds each of these happens: a drop told done, a write told `done`, one refused and one unknown at a drop, a name open three times in one seed, a server that crashes while a drop is under way, and one that is down as a table goes. **The plants**: `resource-drop.1` and `resource-drop.2` off are each red within 20 seeds, at both settings.

## 8. What it costs

Two lines in the home log and, for each other group, one in its own and one in the home's. One file made in the store, one rename, and the deletes. With one server and two groups that is four commits, 3 to 5 ms with the deletes *(measured on the cloud box, provisional)*. A table that is never dropped pays one test of a flag where its asks are judged.
