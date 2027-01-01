# Status

Where v5 stands, what is next, the open bugs, and what waits on the owner. One screen: a line leaves when it stops being true, and `tools/tidy.mjs` caps the page. What was built when is in git; each part's open points are in section 7.2 of its page; the owner's decisions are in [docs/DECISIONS.md](docs/DECISIONS.md).

## Where things stand

The plan is ten slices ([spec/slices.json](spec/slices.json)). `node tools/grid.mjs` prints the map of every rule.

| Slice | State |
|---|---|
| 0, ground | Done. Its verdicts are on [one sheet](probes/README.md). Owed: P7, the commit path on three separate disks, before the first release. |
| 1, one write | Built, and [three servers](examples/20-kill-a-server/README.md) run, two killed in turn. A server's groups share a fixed set of kernel threads (V5-71). Left: its speed. PERF-09 and PERF-11 miss on shared threads, and P4 with calls. Three cuts the rule did not keep, the owner kept: one seal over several inputs (V5-82), the take made ahead, which brings P4's plain case within its bar (V5-85), and a smaller tape (V5-98). |
| 2, groups that heal | Under way ([spec/HEAL.md](spec/HEAL.md) 6). The kernel's half of G2 to G5 and G8 to G14 is built as pure state. Of it, a full disk works in a running server: data writes are refused `disk-full` while the disk is short and taken again once space is freed; and idle groups go quiet, stop ticking and let their kernel threads park; and each server keeps a table of the machines it knows, by a peer id made from its folder's id, so a wiped dir comes back as a new peer and a member silent for 10 minutes is gone in health; a dir keeps each other host's disk id once it has heard it, so a host wiped after that is a new peer no copy gives a vote, and two servers that restart while the third is down elect; the test world's `wipe` is red only at its end (`finish` or `voters`), since growth's two promotions are one joint change (V5-100); and a name first opened is founded through the store: its id is drawn and kept in the dir and the store, its home group logs the first entry, and a reopen opens with the id once kept; an open whose store names an id no running server holds says so in the server's log and in health. A server given a `rendezvous` address hosts its box's soft directory, or takes the host's place when it stops, and announces there each resource it holds; the TypeScript client given no `hosts` finds each resource there; a server asked for a name its dir holds but has not opened yet answers `retry` (V5-84). A group founded on one server grows to three voters, both new ones in one joint change, as the second and third servers come, while the test world's `heal` and `wipe` stay red until Node heals a dead copy. G1's speed reading by HEAL 5.1's method missed, 4.6 % slower against a 2 % bar, which the owner accepted (V5-80). The disk part's first steps are built ([spec/DISK.md](spec/DISK.md) 6, checked by [models/disk-form](models/disk-form/README.md)): servers of one computer may start on one folder. Each holds its share of the groups and follows the rest in memory: its app reads every row, and a write goes to the server that holds its group (2.13). A new server is handed its share, and the others share out what one that stops held (2.14). `fero run --copies 3` does not use this yet: it keeps three folders. Its saves are in: a server writes each group's rows to a file beside its work, and a restart reads those and the log after them, not the whole log (after 1.3 GB of writes 0.13 s in place of 2.7 at 10,000 rows; cloud box). No log file is deleted yet. The test world's `base`, `crash`, `short`, `quiet`, `directory`, `grow` and `shared-root` are green on 200 seeds under both thread settings. |
| 3, slot move | Not started. Two models hold ([models/slot-move](models/slot-move/README.md)). |
| 4, full API | Under way ([spec/SURFACE.md](spec/SURFACE.md) 6). Built: config, versions on reads, ops and guards, batches, merges, rooms, `set(fn)`, `ttl` and `touch` (with no ttl too, V5-81), one notice a row a take (V5-72), locks and fences, rows tied to a session, which a clean end ends at once (V5-111), resources that keep no rows (`rows: false`), and credits: writes paced by their group's grant (`write.grant`, V5-99), a deriver's marked writes in line past the queue, a client link's credit, and a paused reader's skip to a fresh picture, folded as one change a row. The log over a link (A6, [spec/LOG.md](spec/LOG.md)) is built. So are the reads (A7, [spec/READS.md](spec/READS.md)): a client's own, `get({ fresh: true })` at the group's leader (V5-107), and a whole resource's version, its place in the log (V5-110). Methods in full (A9, [spec/METHODS.md](spec/METHODS.md)): a method's place and name, `call()`, `timeout` and `retry`, the line of a failure nobody read, and a handler's reads, `set(fn)`, `touch()`, room writes, `ctx.signal`, `ctx.now()` and `ctx.id()`, all in a call's replay. A method called on a row or a partition acts alone there ([spec/STEPS.md](spec/STEPS.md), V5-69), but for its hold; one called on the root reads its server's copy, never behind what it was told. A call's answer names where its run wrote, so its caller's next read is never behind it; a wrong name is told the names there are (V5-109). A resource's own `check(next, now)` on each write ([spec/RULES.md](spec/RULES.md), V5-115), a web page as a client ([spec/BROWSER.md](spec/BROWSER.md)), and typed rows ([spec/TYPES.md](spec/TYPES.md)). |
| 5 to 10 | On the `design` branch: served views, libraries, the door and tools, past one process, hosted, agents (V5-65). Built ahead of them: the [command line](cli/DESIGN.md) for one computer (V5-89). |

`data` 5 is built on its `data-5` branch, at the pin in `tools/data.mjs`, all but the raise of its schedule version, which waits on its publish. It is not on npm yet ([spec/SURFACE.md](spec/SURFACE.md) 2.15).

**Speed.** Bars are judged on the owner's laptop alone (V5-41); a cloud number is advice. The sittings on shared threads are [2026-12-23](perf/laptop/results/2026-12-23/README.md), [2026-12-24](perf/laptop/results/2026-12-24/README.md), [2026-12-25](perf/laptop/results/2026-12-25/README.md), [2026-12-27](perf/laptop/results/2026-12-27/README.md) and the disk round's [2026-12-28](perf/laptop/results/2026-12-28/README.md).

| Bar | Asked | Last read there |
|---|---|---|
| PERF-09, writes a second for each server | 500,000 | 445,000 with the smaller tape |
| PERF-11, deliveries a second for each core | 3,000,000 | 1,137,000 |
| P4's batch line in a live server, p99 | 0.3 ms | plain holds, 0.25 ms pooled; 1.02 ms with calls in V5-42's form, V5-113's not read yet |
| PK1 to PK3 and PK6, the kernel beside the best probe | [kernel DESIGN](crates/kernel/DESIGN.md) 5.6 | missed; owed by the first release (V5-63) |
| E-62, a version's text | 50 ns | 55 to 61 ns |

**A rise to look into** (kernel DESIGN 5.6), on the cloud box as built: at credits' first part PK2 read 3.086, 3.833 and 4.951 times best's, the middle of three, each above the highest kept (3.041, 3.826, 4.900), and PK4 4.444 against its bar of 4.278, while the counts moved −2.51 to +0.80 instructions a record. After v5 747ac3b4's merge, two runs each in turn in one folder, v5 reads alike: PK2 3.131 and 3.149, 3.818 and 3.801, 5.164 and 4.770 against the tip's 3.123 and 3.134, 3.848 and 3.813, 5.172 and 4.896; PK4 4.462 and 4.370 against 4.402 and 4.435; a record 5,205 instructions against 5,195. So the rise is v5's, not credits'. Not run with link-time optimisation. At Node's door V5-99's field costs a plain write 44.2 instructions (SURFACE 5.19, "The lines").

## Next

1. **Slice 1's speed:** delivery's round ([client/DESIGN.md](client/DESIGN.md) 2.10, "What a delivery costs") is done: its three steps and a 5 ms wait before a delivery took PERF-11 from 611,556 to 1,154,120 on the laptop (V5-91, V5-92). The disk round is done too ([probes/disk](probes/disk/README.md)): of four designs one is in, a smaller tape, which took PERF-09 from 401,046 to 445,096 (V5-98).
2. **Healing:** the kernel's pieces wired into Node, the shell and the test world, one example that kills a server and heals.
3. **Full API:** the test world for an app's own tests ([spec/SURFACE.md](spec/SURFACE.md) section 6).
4. **Clean-up:** the pages say what is true now; the code follows, a small step at a time. [tools/tidy.json](tools/tidy.json) names the files still over their cap.

## Open bugs

1. **A take that something listens to stops the server past 4 GiB of notices** in one group. Legal writes can reach it: about 32 rows near 64 MiB changed in one take. No wrong answer goes out ([spec/SURFACE.md](spec/SURFACE.md) 7.2 item 30). Closes with `row-store.8` in slice 2.
2. **The client model's lapse part catches 16 of 20 planted mistakes**, bar 17; accepted for slice 1 with the bar missed (V5-57, [models/client](models/client/README.md)). Closes when a wider model catches 17.
3. **Raft: a plain `u64` sum may panic where Go's wraps**, on a run longer than one node and four messages, on the copy's own numbers alone. A peer cannot cause it (`links.7`). Closes with an edge value check over longer runs ([crates/raft-harness](crates/raft-harness/README.md)).
4. **A table's folder and its `#held/` note both deleted by hand, `#id` kept,** begin that copy anew under its old vote: with copies on several computers an answered write can be lost. One gone is refused ([DISK](spec/DISK.md) 2.3), both look new. Closes with several machines (DISK 6): a leader refuses a voter with a log below its answers.
5. **`op.now()` can step back after a change of leader:** a batch may be stamped below the time its writes were judged at. Closes with the full API's next part.

## Waiting on the owner

Each is written out, with a lean, in section 7.3 of its page, and is asked when its step is near.

- **Full API** ([spec/SURFACE.md](spec/SURFACE.md) 7.3): the words users read in hints and refusals, a room write's answer, which web pages may open a link, and whether a client may filter a whole resource with no named view.
- **Healing** ([spec/HEAL.md](spec/HEAL.md) 7.3): the recover call's words, the hint call, defaults users see, a power cut of a whole box.
