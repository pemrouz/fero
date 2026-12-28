# The command line: its design

This page is the design of `fero`, the command a person types. It holds the whole set of commands, for every stage, so that the first ones need no change when the later ones come. Code cites it by section, as "cli/DESIGN.md 2.2".

What sits beside it has its own page: the config's layers are [SURFACE.md](../spec/SURFACE.md) 5.7, a live server [SHELL.md](../spec/SHELL.md) 2.12, finding a resource [HEAL.md](../spec/HEAL.md) 2.13, recover HEAL 2.15, what a host needs [HOSTED.md](../spec/HOSTED.md).

Words used throughout:

- **Run**: one start of a project's servers on this computer, by `fero run`. It has its own servers, ports and folder. **Server**: one of its processes, numbered from 1.
- **Door**: the socket a run answers other commands on (2.4).
- What comes with **the preview** in 1.2 is built. Everything else there is the plan its stage builds.

## 1. The grammar

### 1.1 One order of words

`fero`, the command, the resource, the row, the field: `fero set orders o-1 address city Paris`. Each step of a key is a word of its own, as a path is a list in code (`orders.set(['o-1', 'address', 'city'], 'Paris')`). So a key may hold `/`, `.` or `@` and is never split.

- **A resource** is `orders`, this folder's project, or `shop/orders`, another project's. A hosted resource has the same form. `--on <address>` names a server elsewhere, `--at <time>` a moment, `--to <name>` where something goes: one flag, one meaning, in every command.
- **A value** is read as JSON, and as text when it is not JSON: `3` is a number, `tea` is text, `'"3"'` is the text 3.
- **A command's own flags** are `--word` or `--word value` (or `--word=value`). A word that is a number is never a flag, so `-3` is a value. After `--` every word is the user's file's.
- **A setting** is `--fero.<key>`, read by the config's own rules (SURFACE 5.7) and never by the commands. No command flag repeats a setting under a second name.
- **A secret is never a flag or a word**, since a shell keeps what is typed: it is asked for, or read from a variable.

### 1.2 The commands

| Command | What it does | Comes with |
|---|---|---|
| `init` | writes a small project into this folder | the preview |
| `run [file] [--copies n] [--as name]` | runs the file as n servers, again when a file changes (2.2) | the preview |
| `ls [resource]` | what runs here; or one resource's servers and who is behind | the preview |
| `get <resource> [row] [field...]` | reads all rows, a row or a field | the preview |
| `set <resource> <row> [field...] <value>` | writes a row or a field | the preview |
| `remove <resource> <row> [field...]` | removes a row or a field | the preview |
| `watch <resource> [row]` | prints each change as it happens | the preview |
| `help [command]` | every command, or one | the preview |
| `recover <resource>` | brings a resource back when most of its servers are gone for good (HEAL 2.15) | healing |
| `drain <server>`, `undrain <server>` | moves everything off a server that will come back, or takes that back (HEAL 2.7) | healing |
| `leave <server>` | takes a server out for good (HEAL 2.7) | healing |
| `call <resource> <method> [row] [value]` | runs a method | the full API |
| `get --at <time>`, `watch --since <time>` | the row as it was, the changes from then | the full API |
| `drop <resource>` | deletes a resource (SURFACE 2.13) | the full API |
| `debug <resource, folder or saved call> [row]` | the debugger (SURFACE 2.14, RECORDER) | the full API |
| `--on <address>`, `token`, `join` | servers on other machines, who may reach them | the network |
| `move`, `alter`, `export`, `import` | placement hints, settings, rows out and in | growing |
| `deploy`, `logs`, `versions`, `rollback`, `restore`, `scale`, `env`, `login`, `open`, `bill`, `delete` | the hosted version (HOSTED) | hosting |
| `change`, `new`, `test`, `fix`, `refactor`, `review`, `approve`, `decline` | the agent platform | the agent platform |

A command of a later stage is not in `help` until it is built. A word that is no command is answered with the nearest one.

### 1.3 What every command keeps to

- **Exit codes**: 0, done; 1, it failed; 2, it was asked wrongly, and nothing was changed.
- **`--json`** prints what a program reads: one JSON value, or one a line for `run` and `watch`. The text form is for people and may change; the JSON form's fields only grow.
- **Results go to standard output, everything else to standard error**, so `fero get orders --json > rows.json` holds rows alone.
- **An error is two lines**: what went wrong, then what to do next. A `FeroError` shows its own words and hint.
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
| `door.ts` | the run's socket, and asking every run on this computer (2.4) |
| `place.ts` | the project's folder, a run's folder and its ports (2.2) |
| `init.ts`, `ls.ts`, `rows.ts` | `init`; `ls`; `get`, `set`, `remove`, `watch` (2.5) |

A command is one object: its name, its words, its flags, one line about it, and `run`. Its name is written there and nowhere else, so a changed name is one line. `cli/` imports files of `server/` and `client/src/`, Node's own modules and nothing else, which the packed build checks; `server/` and `client/` never import `cli/`, which the walls check.

The command is the project's own: `npx fero` runs the package the project installed, so the servers and the command are always one version.

### 2.2 `fero run`

**The user's file runs as it is.** `node server.ts` keeps working, and `fero run server.ts` starts the same file with its settings as flags (`--fero.project`, `.hosts`, `.me`, `.dir`, `.rendezvous`), which win over the call's own. So a file written with fixed ports runs under both.

- **The file** is the one named, else the `main` of the nearest `package.json`.
- **The project** is what the config gives, else the `name` in the nearest `package.json`. With `--as try-2` it is `shop@try-2`: a second run with rows of its own.
- **The folder** is `.fero/<project>/` beside that `package.json`. It holds `run.json`, the run's project and addresses, and one folder a server, `m1` to `mN`. The ports are picked once, free ones between 21000 and 31999, and kept, since a server's name in its cluster is made of its address (SHELL 2.7). The run's user alone can read `.fero/`, which holds every row, and its own `.gitignore` keeps it out of a commit. Nothing in it is ever tidied: the debugger reads old lives there too.
- **`--copies`** is 1, 3 or 5, and 1 when nothing was said. It is fixed by the first run of that folder: another number later is refused until growing is built, naming `--as`.
- **One run a project a computer.** A project that already runs here is refused, naming the folder it runs from, since the box's directory would hand a client either one.

**A server's states** are `starting`, `up`, `stopping` and `down`. It is up when its health answers and each group it holds knows its leader. One that ends after it was up is started again after a second. One that ends before it was up has a fault in its code, so it waits for a file to change.

**A changed file** restarts the servers one at a time: stop, start, wait until it is up and has every write its leaders had. Those that were not up go first and together, since they may need each other to choose a leader. If one does not come up, the rest keep the old code and the run says so. Only files a server loaded count, those of `node_modules` left out.

**Ctrl-C** asks each server for a clean stop and waits 15 s (`fero.spawn`'s grace); a second one kills them. The servers are not in the terminal's own group, so one Ctrl-C reaches the run alone. A run that is killed hard leaves no server behind: each sees its channel close, and stops.

### 2.3 In each server

`copy.ts` is loaded by Node's `--import` before the user's file. It speaks over Node's own channel between parent and child, so no message is added to the wire and no code to `server/`:

- *health*: the server's own (`health()` of `server/shell.ts`), or nothing before it has started;
- *stop*: the user's own Ctrl-C handler when the file has one, else the server's stop and exit 0. Once the product stops cleanly on Ctrl-C by itself (`open.7`) this is that, and the run sets `FERO_SUPERVISED`, so a stop is a drain and not a leave (HEAL 2.7);
- *loaded*: each of the user's files as Node loads it, for the restart.

The channel never keeps a server alive.

### 2.4 The door

Each run listens on a socket file, `~/.fero/run/<pid>.sock`, in a folder only its user can open. A caller connects, gets the run's state as one line of JSON, and the run closes. `fero ls` asks every socket in the folder; one nobody answers is a dead run's and is deleted. `ls <resource>` ends 1 when the resource takes no writes, for a script. There is no list to keep true and no port to find.

This is the preview's way to see health from outside. A client that hears a resource's own health (`f.cluster`, SURFACE 2.8) replaces it for `ls <resource>`, and then `ls` works on servers no `fero run` started and on other machines; the list of runs stays here.

### 2.5 Reading and writing rows

`get`, `set`, `remove` and `watch` are a client like any other: a live link, the open, one verb. The run gives the project and the addresses. With no run in this folder they come from the config, and the box's directory finds the servers (HEAL 2.13). One row is read by a `get()` of its own, never the whole resource. An open or an answer that takes over 5 s ends 1.

A name no server holds would wait for ever through the directory (V5-84), so a resource the run does not list is refused at once, naming those it has.

## 5. How it is tested

Each file of `cli/test/` runs alone, and at the same time as the others.

- `ask.test.ts`, `out.test.ts`, `place.test.ts`: the words, the printing, the folders and ports, as tables, with no server.
- `run.test.ts`: three real servers, each command a process of its own, in a project and a home folder of the test's own. Rows set, read, watched and removed; the user's own client by plain `node`; the leader killed, writes taken by the others, and it is back; a file changed, and every server on the new code; a file broken, and two servers left on the old; Ctrl-C, and no process and no socket left. The watcher must have seen each change once.
- `runs.test.ts`: code broken from the start and mended; a file that starts no server; two runs of one project with rows of their own; a run killed hard, and no server left.
- `tools/pack.mjs --test --addon`: the installed package, as a new user has it: `fero init`, `fero run`, the starter's client, `fero get`.

## 7. Open

### 7.2 The builder's

1. `ls` shows a server's lag by its last commit against its leader's. Bytes, memory and clients come with `f.cluster`.
2. Windows has no socket file: a named pipe there, when Windows servers are built (V5-27).

### 7.3 The owner's

1. The words of 1.2, asked 2026-12-28. The three with a real choice: a key as separate words or joined by `/`; `ls <resource>` or a `status` of its own; `leave` or `drain --for-good`.
