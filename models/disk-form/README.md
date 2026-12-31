# The disk form's models

A model study. No product code. TLA+ models and small searches of [spec/DISK.md](../../spec/DISK.md): a group's copy in a folder any server may take, on one computer and then three. Each `.cfg` is one bound; [results/runs.txt](results/runs.txt) keeps a line for each run (a trace of n states is n − 1 steps), and the page cites these files by name.

Each claim is marked: *(checked)* by TLC, or by a search that walks every order of steps, on every reachable state at the stated bound; *(measured)* a count or a time from a run here; *(reasoned)* argued and not run.

## The question

Can servers on one computer take a group's folder from each other at any moment, also from one that is alive or hung, with no answered write lost and no old rows shown as new? With one log for each server start, shared by all its groups? With `data/` deleted under them? And with three computers voting, can a fresh read be answered from a folder that was just taken away?

## The files

- [group/Take.tla](group/Take.tla): one folder of one copy of one group, three processes. Take (make `hold-n`, n one above the highest), read the newest begun log, begin a log of one's own, write, and look before an answer. Bounds: `ok`, `reach` (every step is reached), `nolook` (no look before an answer), `noorder` (read before take). It gives each taker the true next number; the list and the make as two steps are in `search/names.py`.
- [group/Wipe.tla](group/Wipe.tla): `Take.tla` with `data/` deleted at any moment, so the numbers start again. Bounds: `word` (names carry the server start's word), `noword`.
- [share/Share.tla](share/Share.tla): one computer, two groups, one log a server start, two or three servers; takes, kills, hangs, saves and late deletes. A group's folder keeps its holds and a `start` for each, naming the saved rows, the older log lines it stands on, and where the holder's own lines begin. Bounds: `ok2` (two servers, two files each), `ok3` (three servers), `reach`, `nolook`, `nodead` (a hung server's file deleted), `nobegun2` (a file deleted while a taker reads), `noretry2` (no second read after a missing file).
- [share-wipe/ShareWipe.tla](share-wipe/ShareWipe.tla): `Share.tla` with one deletion of `data/` at any moment. Bounds: `word`, `noword`, `nostop` (a server whose log lost its name goes on).
- [speak/Speak.tla](speak/Speak.tla): three computers with real voting (terms, votes, whole logs); servers 1 and 2 on the first may take its folder from each other at any moment; fresh reads. Bounds: `led_ok`, `led_reach`, `led_nolook` (a voice given with no look), `led_noreadlook` (a voice for a fresh read with no look).
- [follow/Follow.tla](follow/Follow.tla): one computer, one group, three servers; one that waits for the group reads its holder's folder and lines as they grow, and applies what it read once a look says the hold is still the highest (DISK 2.13). Takes, writes and kills at any moment. Bounds: `ok`, `reach`, `nolook` (no look after the follower's read), `nostand` (a taker leads with no look after its `start`).
- [search/look.py](search/look.py): the look's two `stat` calls in each order, and old holds deleted lowest or highest first.
- [search/names.py](search/names.py): taking by "list the folder, make the highest + 1", with and without a second list after the make, and with holders that leave older holds standing.
- [search/ranges.py](search/ranges.py): where a holder's own lines begin in `start`: after the last line written, or after the last line queued.
- [search/wipe.py](search/wipe.py): `rm -rf data/` one file at a time, in either order, and a server that asks for its log file's name only when a hold is gone, or at every round.

Run a model in its folder: `java -cp tla2tools.jar tlc2.TLC -workers 1 -config <bound>.cfg <Module>.tla`. Run a search: `python3 search/<name>.py`.

## In short

- **Taking first and reading second, with a look before each answer, loses nothing** on one group (`Take ok`, 85,184 states), on two groups sharing one log a server start (`Share ok2`, 1,306,703; `ok3`, 400,031), with `data/` deleted at any moment (`Wipe word`, 287,944; `ShareWipe word`, 3,003,805), and with three computers voting and fresh reads (`Speak led_ok`) *(checked)*.
- **A server that follows never holds a line that a later holder has not,** and a take finds every line its own following applied (`Follow ok`, 519,994 states) *(checked)*; with no look after its read it does, in 13 steps.
- **Each rule is needed.** With any one of them off, an answered write is lost or old rows are shown: no look, read before take, no word in the names, a hung server's file deleted, a file deleted while a taker reads, no stop when the log has no name, no look before a fresh read's voice *(checked: each off bound is violated, results/runs.txt gives the trace length)*.
- **The second read after a missing file is a guard:** `Share` finishes clean without it too (`noretry2`) *(checked)*.
- **The searches** find the three gaps the page closes: a taker held up between its list and its make, a holder whose own lines begin after what it wrote rather than what it queued, and a server that asks for its log's name only once a hold is gone. Each is broken without the fix and clean with it *(checked)*, and the look's two orders hold in one way out of four (`look.py`).

## What the models leave out

The bytes of `start` and of the holds, torn and bad rows, the flush of the parents of folders made, the touch of a start record and how a dead or hung server is judged (today's lock rules, kept), and the hand-over of a group between two live servers (DISK D3). These are *reasoned* on the page, or tested by the rows tables DISK 5 names.
