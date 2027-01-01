# The command line: its design

This page is the design of `fero`, the command a person types. It holds the whole set of commands, for every stage, so that the first ones need no change when the later ones come. Code cites it by section, as "cli/DESIGN.md 2.2".

What sits beside it has its own page: the config's layers are [SURFACE.md](../spec/SURFACE.md) 5.7, a live server [SHELL.md](../spec/SHELL.md) 2.12, finding a resource [HEAL.md](../spec/HEAL.md) 2.13, what a host needs [HOSTED.md](../spec/HOSTED.md).

Words used throughout:

- **Run**: one start of a project's servers on this computer, by `fero run`, or by `node` alone for one server (2.2). It has its own servers, ports and rows. **Server**: one of its processes, numbered from 1.
- **Door**: the socket a run answers other commands on (2.4).
- What comes with **the preview** in 1.2 is built, and its words are settled. The rest of 1.2 is a sketch: each stage brings its own words to the owner, with examples, before it builds them.

## 1. The grammar

### 1.1 One order of words

`fero`, the command, the resource, the row, the field: `fero set orders o-1 address city Paris`. Each step of a key is a word of its own, as a path is a list in code (`orders.set(['o-1', 'address', 'city'], 'Paris')`). So a key may hold `/`, `.` or `@` and is never split.

- **A resource** is `orders`, this folder's, or `shop/orders`, any project's here. A hosted resource has the same form. `--as try` picks a run of either. `--on <address>` names a server elsewhere, `--at <time>` a moment, `--to <name>` where something goes: one flag, one meaning, in every command.
- **A value** is read as JSON, and as text when it is not JSON: `3` is a number, `tea` is text, `'"3"'` is the text 3. What is typed is written or refused, never changed: a word that starts as JSON does (`{`, `[` or `"`) and is none is refused, and so is a number too large to be kept as it is.
- **A time** (`--at`, `--since`) is a length, `1h` for an hour ago; a time of day, `14:05`, the last one there was; or a date, `2027-01-31`, or `"2027-01-31 14:05"`. They are by this computer's clock, and shown so, with the date when it is not today's. One still to come is refused.
- **A command's own flags** are `--word` or `--word value` (or `--word=value`). A word that is a number is never a flag, so `-3` is a value. After `--` no word is a flag: `run` hands those words to the user's file, any other command reads them as its own. `exec` hands on every word from the program's name.
- **A setting** is `--fero.<key>`, read by the config's own rules (SURFACE 5.7) and never by the commands. No command flag repeats a setting under a second name.
- **A secret is never a flag or a word**, since a shell keeps what is typed: it is asked for, or read from a variable.

### 1.2 The commands

| Command | What it does | Comes with |
|---|---|---|
| `init` | writes a small project into this folder | the preview |
| `run [file] [--servers n] [--as name]` | runs the file as n servers, again when a file changes (2.2) | the preview |
| `exec [--as name] <program> [word...]` | starts a program as a client of one run (2.2) | the preview |
| `ls [resource]` | what runs here; or one resource's servers: each one's process id, what it leads and how far behind it is, and on which server its rows are (2.4) | the preview |
| `logs [project] [--as name] [--last n]` | what a run printed, and each new line (2.6) | the preview |
| `get <resource> [row] [field...]` | reads all rows, a row or a field | the preview |
| `set <resource> <row> [field...] <value>` | writes a row or a field | the preview |
| `remove <resource> <row> [field...]` | removes a row or a field | the preview |
| `call <resource> [row...] <method> [value]` | runs a method, on a row or on the whole resource, and prints its answer | the preview |
| `watch <resource> [row...]` | prints each change as it happens | the preview |
| `help [command]` | every command, or one | the preview |
| `get --at <time>`, `watch --since <time>` | the row as it was, the changes from then | the full API |
| `drop <resource>` | deletes a resource (SURFACE 2.13) | the full API |
| `debug <resource, folder or saved call> [row]` | the debugger ([debug/DESIGN.md](../debug/DESIGN.md)) | the full API |
| `--on <address>`, `run --join <address>`, `token` | servers on other machines, who may reach them | the network |
| `backup`, `restore` | a copy of the rows elsewhere, and back | the network |
| `deploy`, `versions`, `rollback`, `scale`, `env`, `login`, `open`, `bill`, `delete` | the hosted version (HOSTED) | hosting |
| `change`, `new`, `test`, `fix`, `refactor`, `review`, `approve`, `decline` | the agent platform | the agent platform |

**Servers stop, die and are added with no command.** A server that ends is healed around, one that is started joins, and a clean stop hands its work over first (HEAL 2.7). So no command drains a server or takes one out. Servers that are down with their disks whole are started again and go on from the log, however many went down. One case needs a person: most of a resource's disks are lost for good. The servers left cannot tell a destroyed one from one they cannot reach, and going on may drop the last answered writes (HEAL 2.15). It has no command either. On one computer it cannot happen, as the servers share a disk; for servers on other machines see 7.3.

A command of a later stage is not in `help` until it is built. A word that is no command is answered with the nearest one.

### 1.3 What every command keeps to

- **Exit codes**: 0, done; 1, it failed; 2, it was asked wrongly, and nothing was changed.
- **`--json`** prints what a program reads: one JSON value, or one a line for `run` and `watch`. The text form is for people and may change; the JSON form's fields only grow.
- **Results go to standard output, everything else to standard error**, so `fero get orders --json > rows.json` holds rows alone.
- **An error is two lines**: what went wrong, then what to do next. A `FeroError` shows its own words, its reason and its hint; one whose outcome is unknown says that no answer came, and to read the row before trying again.
- **With no terminal it never waits for a person.** A command that must ask ends 2, having changed nothing.
- **A command that can lose rows** says what will be lost and asks for the resource's name to be typed; `--yes` says it for a script.

## 2. How it is built

### 2.1 The folder

| File | Holds |
|---|---|
| `index.ts` | the package's `bin`: the table of commands, and the one place that ends the process |
| `ask.ts` | the words read into a command, its names and its flags (1.1) |
| `out.ts` | how a result, a table, a change and an error are printed (1.3) |
| `run.ts` | `fero run`: the servers, their restarts, the roll (2.2) |
| `copy.ts` | loaded before the user's file in each server: health, a clean stop, the files it loaded (2.3) |
| `door.ts` | asking every run on this computer (2.4) |
| `time.ts` | a time as it is typed and shown (1.1) |
| `place.ts` | the config a command reads, which run it names, and how a project's name is shown |
| `find.ts` | which run and which resource a command is about (1.1, 2.4) |
| `debug.ts`, `code.ts`, `story.ts` | `fero debug` and its words; which file has the code a call is run again with; what is printed of each answer (2.7) |
| `init.ts`, `ls.ts`, `exec.ts`, `logs.ts`, `rows.ts` | `init`; `ls`; `exec`; `logs` (2.6); `get`, `set`, `remove`, `call`, `watch` (2.5) |

A run's folder, its ports and its door are `server/folder.ts`'s, since a server started by `node` alone has them too (2.2).

A command is one object: its name, its words, its flags, one line about it, and `run`. Its name is written there and nowhere else, so a changed name is one line. `cli/` imports files of `server/`, of `client/src/` and, for `fero debug`, of `debug/`, Node's own modules and nothing else, which the packed build checks; `server/` and `client/` never import `cli/`, which the walls check.

The command is the project's own: `npx fero` runs the package the project installed, so the servers and the command are always one version.

### 2.2 `fero run`

**The user's file runs as it is.** `node server.ts` is one server of the folder's (below), and `fero run server.ts` starts the same file with the settings that are the run's to give as flags (`--fero.hosts`, its own address alone, `.me`, `.dir`), which win over the call's own. So a file written with fixed ports runs under both. Those three given to `fero run` are refused; any other setting goes on to the servers. With no `rendezvous` the servers use the box's own, `127.0.0.1:3376`.

- **The file** is the one named, else the `main` of the nearest `package.json`.
- **A project is its folder**: the one of the nearest `package.json`. Its name is the folder's and 8 characters of its path, as in `shop-3f9a2c1e`, so that two checkouts never meet, and a server and a client in one folder agree with nothing set. A person sees `shop`, and may type it; the whole name is shown where two are alike, and in `--json`. The code, a flag, a file or `FERO_PROJECT` may name it instead (SURFACE 5.7).
- **A folder has any number of runs**, each with rows, ports and servers of its own. The first is `1`. Another `fero run` beside it takes the next free number, and `--as try` names one. A run other than the first adds its name to the project: `shop@2`, `shop@try`. A program is told its run by the setting `run`, which only a flag or `FERO_RUN` carries: `fero run` sets it for its servers, `fero exec` for a client, and `fero.spawn` for what a server of a run starts. A client that no server has answered for a second, while its own run is not up and others of its project are, names those and how to join one, and goes on waiting for its own.
- **The rows are in the folder**, under `.fero/`. A run's folder there is `.fero/<run>/`: `run.json`, its addresses; its log (2.6); and the rows and recordings of its servers, which share them: one holds each table, and the others follow it in memory ([DISK](../spec/DISK.md) 2.13). The ports are picked once, free ones between 21000 and 31999, and kept, so that a client left running finds its servers again. A run of an older fero, which kept a folder a server (`m1`), is refused `dir-version` and stays as it is. The user alone can read `.fero/`, and its own `.gitignore` keeps it out of a commit. Each start flushes the names above them before a server runs, made now or found there, so a power cut takes no folder with answered rows in it. No log and no tape in it is deleted yet: the debugger reads old lives there too.
- **A folder that moves keeps its rows.** The rows are of one project, so `.fero/project.json` keeps its name and the folder it was in. A moved folder is still that project. A copied one is not, as the folder it was copied from is still there: its rows are refused, and it starts with none once `.fero/` is deleted. Two folders with one project, by a copy and a move or by `FERO_PROJECT`, are never up at once.
- **`node server.ts` alone is a run of one server** (V5-96), when nothing sets its `hosts`, `me` or `dir` ([CONFIG.md](../spec/CONFIG.md) pick 18). It is the run a `fero run` would be: the one `FERO_RUN` names, else the first that is not up, with the same folder, address, rows and door, so either may go on with the other's rows, also where that run had more servers. It says on standard error which run it is and where its rows are. Rows of another project it refuses, with what to do instead. It has no restart on a change or after a crash, no server beside it and no log: those are `fero run`'s.
- **`--servers`** is 1 to 9: as many as the run had last when nothing is said, and 1 at first. It may be another number at each start, since the rows are the run's and not a server's. They are on the disk once, however many servers there are, so more of them keep a resource up when one dies and keep nothing more safe. `--copies`, the flag's first name, is answered with this one.

**A server's states** are `starting`, `up`, `stopping` and `down`. It is up when its health answers and each group it holds knows its leader. One that ends after it was up is started again after a second. One that ends before it was up has a fault in its code, so it waits for a file to change. What a server started and left behind ends with it.

**A changed file** restarts the servers one at a time: stop, start, wait until it is up and has every write its leaders had. Those that were not up go first and together. If one does not come up, the rest keep the old code and the run says so. Only files a server loaded count, those of `node_modules` left out, and one it looked for and did not find, once it is there. Each is looked at ten times a second and not followed by the system's events, which miss a folder that is replaced whole and never come from some disks.

**Ctrl-C** asks each server for a clean stop and waits 15 s (`fero.spawn`'s grace); a second one kills them. The servers are not in the terminal's own group, so one Ctrl-C reaches the run alone. A run that is killed hard leaves no server behind: each sees its channel close, and stops.

### 2.3 In each server

`copy.ts` is loaded by Node's `--import` before the user's file. It speaks over Node's own channel between parent and child, so no message is added to the wire:

- *health*: the server's own (`health()` of `server/shell.ts`) and the project it runs with, or nothing before it has started;
- *stop*: what Ctrl-C does there: the user's own handler when the file has one, else the server's clean stop and exit 0 (`open.7`). Once that stop hands the server's work over, the run sets `FERO_SUPERVISED`, so a stop is a drain and not a leave (HEAL 2.7);
- *loaded*: each of the user's files as Node loads it, or looks for it in vain, for the restart.

The channel never keeps a server alive. A program the user's file forks does not load `copy.ts`: it is no server of the run.

### 2.4 The door

Each run listens on a socket in a folder named by its project, `~/.fero/run/shop-3f9a2c1e.d/`, that only its user can open: `fero run` for its servers, a server that `node` alone started for itself. It moves that folder into place, its socket listening already, before it starts anything. The system lets one such folder be there, so no two processes are one run, and a second start in a project's folder is its next run, whichever way either was started. A server that another one starts with `fero.spawn` is told its parent's run, so it needs one of its own: `fero.spawn('other.ts', ['--fero.run=other'])`. No client finds a server by it: that is the box's directory's (HEAL 2.13). A caller connects, gets the run's state as one line of JSON, and the run closes. `fero ls` asks every run that has a door; a socket nobody listens on is a dead run's and is deleted. A server or a run that does not answer is shown so. `ls <resource>` ends 1 when the resource takes no writes, for a script. There is no list to keep true and no port to find. Where the home folder's path is too long for a socket a run has no door: `fero ls` does not see it, and a second start is refused by its port.

**How a resource is.** `ls <resource>` ends with one line. `fine`: each of its groups has a server that leads it, one for them all or one each (DISK 2.14), and the line names them and says whether another would take over. `choosing a leader`: none does, and one is about to. `stopped`: none does, and a server that is up does not answer; it may hold the rows, and nobody takes them from a process that lives (DISK 2.2). A resource is as its group that is worst off. A server that follows leads nothing, and is behind by the writes it has not read yet. The copies are those of a group's voters, each a computer's own: one, until servers run on several.

This is the preview's way to see health from outside. A client that hears a resource's own health (`f.cluster`, SURFACE 2.8) replaces it for `ls <resource>`, and then `ls` works on servers whose places were set by hand and on other machines; the list of runs stays here.

### 2.5 Reading and writing rows

`get`, `set`, `remove`, `call` and `watch` are a client like any other: a live link, the open, one verb. The run gives the project and the addresses. With no run in this folder they come from the config, and the box's directory finds the servers (HEAL 2.13). One row is read by a `get()` of its own, never the whole resource. An open or an answer of which nothing comes for 5 s ends 1. A whole resource comes in parts, so a `get` of a long one waits for as long as they keep coming.

A resource that has methods is changed by them alone, so `set` and `remove` are refused there, the hint naming the methods. `call` runs one: once, for as long as a call may take (METHODS pick 4). What it throws is printed in its own words, and one called where it is not declared is told how it is typed. On a row it acts alone ([STEPS.md](../spec/STEPS.md)), so a throw keeps nothing it wrote. Its words stand as in code: `fero call shop tea sell 2` is `shop.data.tea.sell(2)`.

Two words after the resource are a row and its method, unless the second is JSON, as `5` and `'["a"]'` are: that is a value, and the first is a method of the whole resource. When the resource has no method of the second word's name but has one of the first's, they are a method of the whole resource and its value: `fero call shop greet Ann`. The server's answer to the first try says so, and it comes before anything runs, so no method runs twice. A text value that is also a method's name is typed as JSON: `'"sell"'`.

**Rows in groups** ([GROUPED.md](../spec/GROUPED.md)) are named by two words, the room's and the row's own: `fero get chat general m1`. One word is then a room: `get` prints its rows, `set` takes them all as one JSON object and says how many it has now, which shows a row written with its room left out, `remove` empties it, and `watch` prints its changes. The command learns which it is from the open's answer, so nothing more is typed. The whole prints the room in a column of its own, and as JSON each room holds its rows, which is what `fero.world({ rows })` takes. In `call` the words before the method are as many as the path to what it is called on: none, a room, or a room and a row.

**Back in time.** `get --at <time>` is the row, the field or the room as it was then ([PAST.md](../spec/PAST.md)); a whole resource has no past to read, so it is refused there, naming `watch --since`. `watch --since <time>` prints each change from then on with its time, then those to come, from the one log ([LOG.md](../spec/LOG.md)). The log says what was written and not what was there before, so a row is read once as it was right before its first change, and kept from there.

A name no server holds would wait for ever through the directory (V5-84), so a resource the run does not list is refused at once, naming those it has.

### 2.6 The log

A run adds each line it prints to `.fero/<run>/log`: the time, a server's number or what the run did, and the text, with a tab between. At 10 MB the file becomes `log.1` and a new one begins. `fero logs` prints the last 200 lines, then each new one until the run ends; `--last 50` prints 50 and ends. It reads the file, so it works after the run has ended, and a run started in one terminal is followed in another. A server that `node` alone started prints in its own terminal and keeps no log, and `fero logs` says so.

### 2.7 `fero debug`

`fero debug orders o-1` prints what was asked of one row, the oldest first, a line each: a call, a write, or a row that fero itself took away. Then it takes words at a prompt. `show 3` prints one of them step by step, `row 3` the row right after it, `run 3` runs that call again on the code as it is now, `save 3` keeps it in a file, `watch` prints each new line until enter, `list refused` the lines with that name or value in them, and `help` the words there are. Without a row it lists the last 50 of every row. What the answers are is the debugger's ([debug/DESIGN.md](../debug/DESIGN.md) 2.2); how they are typed and read is this page's.

- **It needs no server.** It reads the run's folder, `.fero/1`, so it works on servers that are up, on a run that ended, and where every server of a run is down. A door (2.4) is asked only which run is meant; with none up it is the one named by `--as`, else the first, else the only one there was. A first word that is a path, `.fero/2`, is a run's folder, and its resource is the word after it: so is a run of another folder read once it has ended.
- **A number** is given to an entry when it is first named, and stays its own while the prompt is open. An entry's whole name, which `--json` prints, never changes, and is taken in place of a number.
- **A refusal** is told in the app's own words where it has some, as in `refused: only 1 left`. One of fero's own is its code, and `show` adds the reason. Both come from the recording, which reaches the disk about a fifth of a second behind the answer.
- **The code a call is run again with** is the file the run was started with, or, once that has ended, its project's main file, unless `--with` names another. It runs in a process of its own, which changes no row and reaches nothing outside (debug/DESIGN 2.4); what the app prints there is told with the rest. What it does now is told beside what it did then, only where the two differ.
- **`save`** writes a new file in this folder, named by the method and the row, and never over another. It prints every value the file holds, by name, so that a person sees them before they send it; `--hide card` keeps a stand-in for each value under that name. `fero debug sell-o-1.case` takes the file in place of a resource, where there is no run and no folder; with `--with server.ts` it runs the call with that code, and ends.
- **`watch`** prints an entry once, when it has ended. Enter or Ctrl-C goes back to the prompt. In a script it goes on until it is told to stop, so `fero debug orders --do "watch refused"` in a second terminal shows each refusal as it comes.
- **A long value** is cut in the list, so that how the entry ended is always seen. `show` and `row` print it whole.
- **In a script** `--do "show 3"` does one thing and ends; its numbers are those of the list it would have printed. `--json` prints the library's answer as it is. With nobody at the keyboard the list is printed, and no word is waited for.
- The library is loaded by this command alone, so the others start as fast as they did.

## 5. How it is tested

Each file of `cli/test/` runs alone, and at the same time as the others.

- `ask.test.ts`, `out.test.ts`, `story.test.ts`, `time.test.ts`, `place.test.ts`, `logs.test.ts`, `rows.test.ts`: the words, the printing, what `debug` prints of each answer, times, the folders and ports, the log's file, how long an answer is waited for, with no server.
- `ls.test.ts`: what `ls` makes of what the servers say, with no server; then the server that holds a resource standing still, going on, killed and back.
- `past.test.ts`: a row, a field and a room as they were at a time, and the changes since, with what was there before each, over a real server.
- `debug.test.ts`: a row's entries listed, one step by step, and the row after it, over two real servers; the same once the run has ended, and by its folder; what is asked wrongly; a call run again on the same code and on changed code; a watch; a call saved, and run again where there is no run; and the prompt, its words typed through pipes the process takes for a terminal.
- `store.test.ts`: a resource's folder deleted by hand, which breaks it and is said; the whole data folder deleted, and the resource is new.
- `run.test.ts`: three real servers, each command a process of its own, in a project and a home folder of the test's own. Rows set, read, watched and removed; the user's own client by plain `node`; the leader killed, writes taken by another, and it is back; a file changed, and every server on the new code; a file broken, and two servers left on the old; Ctrl-C, and no process and no socket left; the same rows with five servers, then with one. The watcher must have seen each change once.
- `runs.test.ts`: code broken from the start and mended; a file that starts no server; a file made after its import, and a folder replaced; what the user's file forks and starts; a setting given to the run; two runs of one folder with rows of their own, a client that joins the second, and its log followed to its end; a run killed hard, and no server left; a folder moved with its rows, and its copy refused.
- `node.test.ts`: `node server.ts` with nothing set: `node client.ts` and each command find it, a second start beside it is another run, and after its stop `fero run` has its rows; Ctrl-C; a start with some of `hosts`, `me` and `dir`. And a resource with methods: `set` and `remove` refused, `call` run on a row and on the whole.
- `restart.test.ts`: three servers and the run killed at once with writes on their way, and `fero run` again: every answered write is there.
- `tools/pack.mjs --test --addon`: the installed package, as a new user has it: `fero init`, `fero run`, the starter's client, `fero get`.

## 7. Open

### 7.2 The builder's

1. `ls` shows a server's lag by its last commit against its leader's. Bytes, memory and clients come with `f.cluster`.
2. A project made in a folder whose first one was moved away has that one's name until it has rows. The two are never up at once (2.2), so nothing is mixed.
3. `fero set` writes plain values alone. `op.incr`, `op.now` and `op.push` have no word here: a method does the same.
4. A test runner's workers each need a run of their own: a number from the runner, as `FERO_RUN`. It comes with testing.
5. A command that reaches another computer must name its project: a folder's name means nothing there.
6. Whether a person needs a way to say that a server is never coming back, sooner than the 10 minutes healing waits (HEAL `evict.after`).
7. Windows has no socket file: a named pipe there, when Windows servers are built (V5-27).

### 7.3 The owner's

1. The words of each later stage (1.2), one stage at a time, before it is built. None is waiting.
2. How a person says that a resource's disks are lost for good, once servers run on several machines. The one to try first: `fero run --join` asks it, when a server is started in place of a lost one. It calls the server's own `recover` (HEAL 2.15).
