# The debugger: its design

This page is the design of `fero debug`, the tool that answers "why is this row like this?", for all its stages. Section 1 is what a person sees. Section 3 says what works at which stage. Section 6 says what is built and what is next. An early tool that builders run from the repo has its own page ([DEBUGGER.md](../spec/DEBUGGER.md)); its parts move here with their tests.

What sits beside it:

- what a server records and how it is replayed: [RECORDER.md](../spec/RECORDER.md); how a live server writes it: [SHELL.md](../spec/SHELL.md) 2.9
- methods, and those that act alone: [METHODS.md](../spec/METHODS.md) and [STEPS.md](../spec/STEPS.md)
- what the tries behind this page found, with their numbers: [SKETCHES.md](../spec/SKETCHES.md) 3

**Words.** *The log* is what was decided, in order, a log for each group. *The recording* is all a server was told, in order: how it came to be decided. *A saved call* is one method call with all it was told and all it did, in a small file of its own. *Outside* is anything that is not fero: a web address, a file, another program.

## 1. What a person sees

The words are `list`, `show`, `row`, `run`, `save` and `watch`. How each is drawn is the command line's to say.

### 1.1 One row's log

fero keeps one log for each key, and the log makes the row. So the debugger opens on that log.

```
$ fero debug orders o12
orders o12, live on this computer, 3 servers, read only

 #1  12:04:01.120  v11  place({ item: 'tea', amount: 2 })   a client     done
 #2  12:04:09.412  v12  set note 'gift'                     a client     done
 #3  12:04:09.915       ship()                              the server   refused: not paid
 #4  12:05:30.002  v14  pay({ card: 'c_81' })               a client     done
>
```

A call is one line of it, and so is a write, whether it was done or refused.

With no row it lists the whole resource, the newest last. Words after `list` keep the lines that hold them: `list pay refused`.

### 1.2 One line, step by step

```
> show 4
pay({ card: 'c_81' }) on orders o12

  12:05:30.002  asked by a client                      127.0.0.1:3378
  12:05:30.003  passed on to the one that leads o12    127.0.0.1:3376
                try 1  read o12 at v12: not paid
                clash: #5 changed o12 meanwhile
                try 2  read o12 at v13: not paid
                       wrote paid true
  12:05:30.013  logged: v14                            127.0.0.1:3376
  12:05:30.014  ended: done                            127.0.0.1:3376
  12:05:30.014  on a second disk too                   127.0.0.1:3377
```

Steps come by cause, never by comparing two servers' clocks. A step no server recorded any more, or that a crash lost, says so in its place.

### 1.3 The row as it was

```
> row 2
orders o12 at v12
{ item: 'tea', amount: 2, note: 'gift' }        note by #2, the rest by #1
```

### 1.4 A call again, with your fix

```
> run 4
#4  pay() on orders o12, again with server.ts: the same
No row was changed, and nothing outside was reached.

> run 4 --with app.ts
#4  pay() on orders o12, again with app.ts: not the same
  then  set paid true
        done
  now   set paid true
        set points 4
        done
No row was changed, and nothing outside was reached.
```

`run pay --with ./app.ts` runs every recorded `pay`, and lists only those that differ.

### 1.5 Send a call, keep it as a test

```
> save 4 --hide card
pay-o12.case, 1 KB: one call, and these values: item 'tea', amount 2, note 'gift'
card is hidden. Run again without it, the call does the same.
```

The person it is sent to needs no servers and no recording:

```
$ fero debug pay-o12.case --with ./app.ts
```

```ts
import { again } from 'fero/debug'
test('pay marks the order paid', async () => {
  const { then, now } = await again('./pay-o12.case', './app.ts')
  assert.deepEqual(now, then)
})
```

`then` is what the call came to, and `now` what it comes to with the code as it is, in the words of 2.2: what it changed and asked, and what it returned or why it was refused. So a test that fails shows the two beside each other. One kept of a bug holds the mended code to what is right: `assert.equal(now.returned, 'paid')`. `same` is stricter: each thing it reads, writes and asks is as it was, and in that order; else `differs` names the first that is not, such as `its write 2`.

### 1.6 Live, stopped, or far away

```
$ fero debug orders                            # running on this computer
$ fero debug .fero/1                           # the folder of a run that stopped
$ fero debug pay-o12.case                      # one saved call
$ fero debug orders --at shop.example.com      # another machine: the network stage
> watch refused                                # new lines as they come, until enter
```

### 1.7 For scripts, the studio and the dashboard

```
$ fero debug orders o12 --do "show 4" --json
```

Each inside word has one JSON answer, and the text is drawn from it. The studio and the hosted dashboard draw the same answers. How `fero debug` reads its words is the command line's page to say; a word after the resource is always the row, so a row named `list` can be opened.

## 2. How it works

### 2.1 Three records, each for its own question

| Record | Answers | How big | Kept |
|---|---|---|---|
| the log | what was decided, and the row at any point | every write | as long as the resource's history |
| the recording | who asked, when, through which servers, what each call read and was told | 0.4 to 3 times the log's, 3 to 6 times less once compressed | a window: hours |
| a saved call | what this one call did, and what it does with other code | mostly under 1 KB | as long as you like |

The first two a server writes for its own safety and replay; a saved call is cut out of them. **The debugger costs a server nothing**: it only reads what is there.

### 2.2 One answer for each word

Each word is one call of the library ([words.ts](words.ts)), and answers one plain value that goes out as JSON ([types.ts](types.ts)): `list`, `show`, `row`, `run`, `save`; `watch` gives an entry at a time. An app's own tests have `again` ([index.ts](index.ts)), which answers as `run` does. The command's text, the studio and the hosted dashboard are all drawn from that.

**An entry** is one thing asked of a table and all it left: a call, a write, or a row that fero itself took away (`reason` says by which rule: `ttl`, `max`, ...). It holds who asked, the call or the write, the changes it made, and how it ended, with the app's own word where it was refused. A change the log does not have is as it was asked: a value, or the operation with its bounds. So a call that wrote five rows is one entry, and one that was refused and wrote none is one too.

| An entry | Its name |
|---|---|
| that left lines in the log | the place of the first, `orders/0/123.1`: its table, group, index, and its own place in that |
| that left none | the ask's own name, `orders/-/2.k3f9.17`: its table, slot, stream and number |

An entry that has ended keeps its name for good, so an answer kept, or asked of another server, means the same entry. The `#4` a person types is the command's own count of what it printed.

**Which asks leave no line:** a plain write that was refused, and every call on the whole table (`stream-numbers.12`). A refused call on a row leaves the line that it was taken. The others are found on the recording alone, so `list` says how far back that goes. Beside the log's entries they stand where they came between its asks, or, where no one thread had both, where their server's clock puts them. Of a call from before the recordings the log has only the line that it was taken, so it is listed for what it changed or not at all.

**One that did not end** says `gone`: a write a second after it came, if no recording says more, and a call once its server is over, since until then it may still end. A server that runs touches its start's record each second (DISK 2.1), so one untouched for 10 s is over.

**`watch`** gives each entry once, when it has ended and all there is to know of it is there. A line is in the log before the recording says who asked, since each of a server's threads hands its own recording on by itself, so what is a second old is taken as it is. Only a call on a row whose method is known to have ended waits longer, 10 s at most, for its lines: that it was taken, and what it changed, which a busy disk is late with.

fero's own tables, whose names begin with `#`, are listed only when named. A table that is not there is an error that names those that are.

The questions under the words ([source.ts](source.ts)) are all reads: the lines, the asks, a row at a place, a line's story, a call. A folder answers them, stopped or running; so does a reader beside a server on another machine (2.7). The words do not know which it is. A saved call ([calls.ts](calls.ts)) answers the same words but `row` and `watch`, for its one entry.

### 2.3 The list needs no replay

A line comes from the log's rows in the server's journal, and its asker from the recording's. Nothing is replayed. So the list opens at once, works while the server runs, and works when the recording's start is gone. A row is on the list once a commit covers it.

**How a folder is read** ([disk.ts](disk.ts)). As DISK 2.11 says: each group's newest `start` names which lines count, and the highest hold is looked at again after, since a take meanwhile makes another `start` say so. The files are walked once, by their rows' heads; a batch is read when a line of it is asked for. Files only grow, so a later look goes on from where the last one ended. An entry is a line once a commit its folder knows covers it. Of several folders each group's log is their union: copies agree up to a commit. A part of the log a `start` names and that is not there ends the read and is named, never passed over.

**Order.** A group's lines are in its log's order. Two groups have none between them, so their lines are told by their leaders' clocks, a batch at a time.

**Who asked** ([tape.ts](tape.ts)). Each copy of a write or a call is an input of the server it came to, so it is on that server's recording as it came: from its own code, over a client's link, or passed on by another server. Table, stream, slot and number (`stream-numbers.2`) name it there and in the log alike. Only the recording's files about a line's time are read, and of those only where each ask is, so a recording of 1 GiB opens as fast as a small one.

**What a method on a row wrote** is in the log in the leader's own stream, with no word of the call (`stream-numbers.12`). Its server handed those writes down with the call's end ([questions.ts](questions.ts)), and a line's time is that server's, to the tick. So the line's call is the one whose last end wrote the row in that tick. Where several did, they are taken in their order, if each write left a line; else the call is not known, and not guessed. The end says what the method returned, or why it refused.

**Several servers of one folder.** The servers that `fero run` starts share a folder (DISK 2.13), each with a recording of its own in it. So a server is named by its address, which its recording's settings hold. One of them leads each table: where the entry's method ended, or where its last copy came and was not passed on from.

**Why a write was refused.** What a server tells its client is no input of its, so it is on no recording. These say it, the first that does:

1. What the server that passed it on was told.
2. The table's methods, for a client's plain write: the server it came to refuses it itself (METHODS pick 19), and a recording says with which methods each table was opened.
3. The row as the log had it when the leader judged it: a condition, a bound or a row not there is judged again, in the leader's own order ([judge.ts](judge.ts)). Which line came before the write is told by the leader's recording, where both asks are. Where that leaves more than one state, and they do not agree, nothing is said.
4. The word of the app's `check`, on the leader's recording. It is asked only of what the leader would take, so it comes last.

**A story** is told from inputs alone, each step by the clock of the server it happened on:

| Step | What says so |
|---|---|
| asked | the ask, on the recording of the server it came to; a resend is a step of its own. The client goes to the leader itself once it knows it, so most asks are passed on by none |
| passed on | the same copy on the recording of another server, over the first one's link |
| told | that server's answer, back on the first one's recording |
| try, made | the call as it ran (2.4): what each try of a method on a row read and wrote, and, on a clash, the entries that changed what it read; what a call on the whole table asked. They have an order but no time |
| ended | the last end of the call's method on a row, on the recording of the row's leader |
| logged | the line itself. Who led is who sent the others the entry in its own term; with no other server's folder, the server that voted for itself and was sent nothing |
| copied | the leader's frame, on the recording of each server that wrote it |

A server killed hard takes the last 200 ms of its recording with it (RECORDER 2.4), so a step may be known only by what another server saw of it. What nobody recorded is not there, and never guessed.

**A row as it was** is the client's own fold (`client/src/fold.ts`) over that row's lines, from the last one before it that wrote it whole. It is the one path every reader's rows take, so the debugger shows what an app saw. Each field names the last entry that changed it.

*(Measured on the cloud box beside other work, so provisional: a folder of 100,000 writes opens in 7 ms, its last 50 lines take 3, every line of one row 11, and all 100,000 a quarter of a second. Who asked for the last 50 takes as long again the first time, for a recording of 27 MB, then nothing to speak of. As entries, of a folder of 100,000 calls and writes, 40 in a hundred refused: the last 50 take half a second the first time, for a recording of 16 MB, and a fortieth of one after; the 1,000 of one row 0.7 s; all of them 4 s.)*

Replaying the kernel (RECORDER 2.7) stays the proof that a recording is whole, and the way to a fault inside fero. It is `fero debug <folder> --check`, never a step of the list.

### 2.4 A call run again

The handler runs alone, in a process of its own, held to **the call's own order of events**: what it did, then what it was told, then what it did next. A write, a read or an own ask that differs, or comes in another order, is the difference shown. How the main thread cut its work into turns does not matter, so nothing about turns is recorded.

**What it did and what it was told are both on the recording** (RECORDER 2.1), on the files of its server's one front thread, in the order the main thread had them. So a call is cut out of the folder alone, by a walk from the file it came up in to the call's end ([front.ts](front.ts), [cut.ts](cut.ts)), and no kernel is replayed. Each file says what stood as it began (RECORDER 2.13), so those before it are not read and may have gone. A line leads to it by the ask's own number, or, for a write that a method on the root asked for, by the stream that call was given. A recording says so where it lacks one of two things: room for all the call was told (RECORDER 2.1), or the file the call came up in, which the window took.

A call's events, in the order its run had them:

| It did | It was told |
|---|---|
| on a row: a question, with every write of the try so far, and what it reads or its end | that it stands, with each write's result and each row read; or which write is refused, or that another write beat the try |
| on the root: an ask of its own, each copy its client sent | the answer to each, and those that came with it in one turn |
| a read of its server's copy of the rows | the rows, or later, that the wait ended |
| a time, an id or a stream asked of `ctx` | that one |
| its end | |

What one turn told a call reaches it together, since a handler that waits for two things may go on by either. A handler that waits for a clock of its own reads at a moment no recording has, and whose read a read was is not recorded either. So it gets the first its server made of those rows between what the call was told before and what it was told next. It is waited for as long as it took then, a minute at most.

**A method that acts alone** runs once a try. A try is given the reads its round recorded, and the writes of the steps before it in that round. What it hands in must be the same bytes, with the same check for each thing it read. So a clash is shown with what the try read and which line changed it.

**With changed code**, the first thing that differs is shown, and then the call is run on to its end. That is done in a test world of its own ([spec/WORLD.md](../spec/WORLD.md)): one server with the app's methods and its check, holding the rows the call read, at the time it began. So the kernel itself judges what the new code writes, and a call it makes of another method of the table runs that one. What comes out is a call of the same form, which can be saved and run again.

- **A row the call never read** is not in the call. Out of a folder the new code is given it as the log had it when the call came (1.3), or right before the call changed it, and run on again over that too. Out of a file, or where the log does not go back to it, the code is told that the row is not there, and the row is named, since live it may have been. So is a place in a row of which the call read another place alone.
- **A row it wrote in and did not read before** was there, since the write stood, and the call does not say what else was in it. Out of a folder it is looked up too. Out of a file it has nothing else in it, and is named where the new code goes by more than that it is there.
- **No other call runs there**, so a clash with one is not seen again. What the last try read is what the world holds.

**A call that ended its server.** What nothing catches, a throw in a timer or in a promise no one waits for, ends a server's process, as Node.js ends any (SHELL 2.8). The last thing in its recording is then the call that did it, with its argument and the rows it read, though the log may have no line of it. Run again, the throw is named with its place in the app's file; the call is given a moment after its last act for it. A call whose server ended first, by a throw or a kill, is also run on to its end, as with changed code: so a mended one shows that it gets there.

**The code is the app's own file**, as it is now. It is loaded whole, and its open of the call's table gives the methods and the check; no server starts, and the file goes no further than that open. An open before it gives a handle whose every call never ends.

**A call run again never reaches outside.** A handler may charge a card. So the process that runs it opens no connection, looks up no name, starts no program and writes no file. One that tries is stopped, and told with the address it wanted. A handler that catches that goes on, and is held to what it then does. Node's own permission switch keeps files, programs, workers and native code from the process, and what would leave by the network is stopped at each of Node's ways out. This guards against a mistake, not against code written to get out: the code is the app's own, and a saved call holds none. Once outside answers are recorded (`tapes.1`), it gets those.

**Not repeatable.** A handler that reads the clock or draws random numbers itself, and not through `ctx`, does something new each time. So each call is run twice, and one whose two runs differ is named so.

**What the code prints** is in the answer, once, as it came. Of the runs it takes to know all this, the one that is told of is heard: the first where the call does the same, else the one run on to its end.

### 2.5 A saved call

A text file, JSON that a person can read and change: the call, and then what its handler did, in order, each thing with what came of it. It holds no key of the server, no address, no other call, and no row the call did not read.

```json
{
  "fero": "a saved call",
  "form": 1,
  "table": "orders",
  "row": ["o-1"],
  "method": "sell",
  "arg": 5,
  "time": "2027-01-01T18:20:04.312Z",
  "steps": [
    { "read": ["o-1"], "value": { "item": "tea", "left": 2 }, "version": "14" },
    { "threw": "only 2 left" }
  ]
}
```

A **step** ([file.ts](file.ts)) is what the handler did in one go, before it waited for an answer: one act, or a list of them.

| An act | What came of it, beside it |
|---|---|
| `read`: a row, and the `path` in it | its `value`, or `none`; the row's `version`, or `own` where the call wrote it first. Past the last thing there, what it `reaches` and the steps `left`. Of a partition or the table, its `rows` |
| `set`, `insert`, `remove`: a row, with the `path`, the `value`, and the `op`, `if` or `ttl` it was asked with | the `version` it left, where the write is no part of a method on a row, which has one for all; what an op came to, its `result`; or the code it was `refused` with, and the `current` version, the rest of its batch `dropped` with it |
| `batch`: its writes | as of a write, each its own |
| `call`: a row, the `method` and its `arg` | what it `returned`, or `threw` |
| `check`: a row the table's check is asked about | the row as it was `found`, and as the call `leaves` it |
| `returned`, `done`, `threw` or `refused`: its end | |

`clash` says another write came between, so the handler began again; `unanswered`, that its server told it no more. A method on the whole table may do other things while it waits, so there a step is what it did once it was told something. Where that was not the answer to the step before, an ask has its number, `ask`, and the step that had the answer names it, `answer`; `ms` is when, from the call's start; and `waited` is a read that waited for its value to come. `given` has the times and ids the handler took from `ctx`. A `row` is there for a method on a row, a `path` for one below it, and `rows` for a resource of two levels. What JSON has no word for is an object of one key: `{ "$undefined": true }`, `$int`, `$number`, `$bytes`.

The file has the handler's own acts alone, and none of what fero did to carry them: a question asked again for want of room, the copies of an ask, their numbers, where each one went. So it still runs when a later fero sends the same in another way, and it is small: of the test world's calls half are under 0.25 KB, and nine in ten under 0.7 KB. Its `form` is a number, and a fero that does not know it says so. Once a server records which code it runs, the file names that too.

`save` runs the call from the file's own text before it gives it, in the same kind of process as 2.4's, so a file that is there runs the same. **With code that has changed**, which is how a mended bug becomes a test, a call on a row is kept as well: it was told each thing it read. One on the whole table is not, since which of its server's reads were its own shows only as the code it ran with reads them again.

`save` prints every value the file holds, by name: a field's own; the act's word, such as `arg`, `value` or `returned`, for one that is no field; and `row` for a step of a row's key. `--hide <name>` puts a stand-in in place of each value under that name, wherever the call has it, and runs the call again; if it then does something else, it says so, since the value matters to the bug. A stand-in is of the same kind, and a text's is as long, with its letters, digits and signs where they were, so what the handler checks still holds: a card `4242-4242` becomes `0000-0000`. Two values hidden stay two. A text or a number of four characters or more is hidden inside other texts too; what the handler worked out from a hidden value in some other way is in the printed list. A true or false has no stand-in.

A whole recording is never what a person sends: it holds every user's values and the server's secret keys (SHELL 2.9). To give one to a fero developer, stop the server and copy its folder, knowing that.

### 2.6 Live, on one machine

The debugger opens the server's folder from its own process and reads the files as they grow. The server is not asked, does not know, and holds no lock for it. A quiet server hands its recording on every 200 ms, so a live line is at most about that late.

A file read while it is written may name a journal row that is not whole yet. That is where the recording ends for now, as after a crash, and the next look goes on from it.

### 2.7 On another machine

**Questions go there; recordings do not come here.** The machine that holds the folder runs the same reader beside its server, in a process of its own at low priority, started by the first question and gone after the last. The door (the network stage) takes the words of 2.2 from a caller whose token allows it, and each answer has a cap. So a debugger attached to a live cluster cannot slow its servers' threads, and no recording leaves the machine.

For a cluster the debugger asks each server and joins their steps by what they are of: a write's own number, a batch's term and index. Never by time.

### 2.8 Calls kept for longer

A saved call is small, so keeping them for days is cheap: at 10 calls a second, a week is about 5 GB, and near 1 GB once compressed *(reasoned, from 0.8 KB a call)*. They are cut out of the recording's closed files by the same reader, before the window drops them, so the server's threads do nothing for it. That is what "run last week's calls on this change" reads.

## 3. What works at which stage

| Stage | You can open | New then |
|---|---|---|
| the full API, and the first one-machine preview | folders, stopped or running; a saved call | all of 1.1 to 1.7 but `--at` |
| healing done | the same, after old log was trimmed | rows from the newest snapshot below the place asked |
| libraries | | outside answers given to a call run again (`tapes.1`) |
| the network | a cluster far away, with a token | 2.7; who asked, by the name their token carries; trace ids (OPS-11(b)) |
| hosted | a project, from its dashboard | the words over the dashboard's own link; calls kept for days (2.8) |
| agents | a fork | a changed call judged over the real rows, all of them; a week's calls run on a change |

## 4. What it asks of the other parts

Nothing asks for a change in the kernel now.

| What | Whose page | When |
|---|---|---|
| A run's own stream id is on the tape before its first use, so a replay finds it without a guess | [METHODS.md](../spec/METHODS.md) pick 13 | with the methods in full |
| A step's reads and hand-ins stay in the order of the line's calls, each hand-in naming its call and each check what it read | SURFACE 2.17 | with methods that act alone |
| Each life's folder names the code it ran | HEAL 2.14 | healing |
| A sign-in token never reaches the recording: the link checks it, and the recording gets who it is | the door's page | with the door |

## 5. Tests

The bars are fixed here, before the code.

1. **The list is the log** ([test/log.test.ts](test/log.test.ts), [test/world.test.ts](test/world.test.ts) and [test/words.test.ts](test/words.test.ts)). On the world's `base` seeds 1 to 3, and a real run with a leader killed, the list has each record some two copies hold and a commit covers, once, and equals the early tool's, which replays. On two servers of one folder, each thing an app asked is one entry, and ends with the value, or the code and word, the app was given. `watch` beside them gives just those, once each.
2. **Every call the same** ([test/saved.test.ts](test/saved.test.ts) and [test/real.test.ts](test/real.test.ts)). On `methods` traces and a real run with a kill, each call that reads no clock of its own runs again the same, and so it does saved to a file, in a new process that has nothing else. On the real run a call cut out of the folder alone is the one cut out of a replay of the whole life; and out of the same recording in files of 20 kB, the one cut from the file it came up in on. For methods that act alone, each try of each call, checks byte for byte.
3. **A change is caught** ([test/real.test.ts](test/real.test.ts)). A planted change in a handler makes exactly the calls it touches differ, and no other. A row that only the new code reads is given it as it was then ([test/words.test.ts](test/words.test.ts)).
4. **Watching costs nothing.** On a steady load with the debugger attached every other 4 seconds, the calls a second and the p99 with it are within 3 % of those without, on the laptop. A live line is at most 250 ms late.
5. **Never outside** ([test/again.test.ts](test/again.test.ts)). A handler that fetches, opens a socket, sends a packet, starts a program or writes a file is stopped when run again, and a listener planted beside it hears nothing.
6. **What a saved call holds** ([test/real.test.ts](test/real.test.ts), [test/saved.test.ts](test/saved.test.ts)). No byte of the server's seed or keys, and no value of another call planted beside it. A hidden value is nowhere in the file.
7. **The last call** ([test/ended.test.ts](test/ended.test.ts)). A call that throws where nothing catches it is on the recording its server left. Cut out of that folder and run again, it throws the same, and with the mended code it does not.
8. **The file's form** ([test/file.test.ts](test/file.test.ts)). Each act of 2.5's table, and each thing a handler may be told, is in the file as the table says; out of it, the call tells the same story as out of the recording, and runs again the same. 2.5's example is such a file.

## 6. Order of work

1. **D1, one library.** `debug/` with the folder source: the list with no replay, a story, a row; the early tool's tests kept. *Built.*
2. **D2, calls.** A call cut out of a recording, run again, saved; changed code; nothing outside. *Built.*
3. **D3, the command.** Its answers, in this folder: `list`, `show`, `row`. `run`, `save`, `watch`, for a folder and a saved call. *Built.* Its words and text, in `cli/`. *Built.*
4. **D4, a long life.** RECORDER 2.13 step 4: a replay from a restart point. A call needs none.
5. **D5, far away.** With the network stage.

## 7. Open points

### 7.1 The builder's

- **1. Closed** (2.3): a row's older value is the client's own fold over the log, in the debugger's process.
- **2. Closed** (RECORDER 2.1): a handler that reads 50 MB would put it on the recording, so what calls are told has a budget there. A call past it does not run again, and is told so.

### 7.2 The owner's

- **1. The saved call's file.** People will keep these as tests, so its form stays readable by later versions. Before `save` is out.
- **2. How long calls are kept** by default, and whether a value can be marked so the debugger never shows it. Before the hosted stage.
