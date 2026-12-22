# A thread a group, or a shared set of threads: how the two are compared

Written 2026-12-21, before either version ran. Nothing below moves once the first timed run of either version has started. A rule may get stricter after that, never looser. The final choice is the owner's; this page fixes how the readings turn into a recommendation, so the recommendation cannot be bent to fit them.

## The two versions, and the control

- **`group`**: each group has a kernel thread of its own, made at the group's first open, and one front thread (V5-67; [spec/SHELL.md](../../spec/SHELL.md) 2.15). The plan in force.
- **`shared`**: a fixed set of kernel threads made at start, one a processor unless told otherwise and at least two, and one front thread. Each group is given to one thread at its first open and stays there for the life. A resource's own two groups are never on the same thread.
- **`one`**: every group on one thread, the shape before V5-67. It is the control: it shows what each version gains, and how much the box moves between runs.

A mix (a shared set, with a thread of its own for a busy group) is built by nobody, so it is not judged. If the readings show each version losing where the other wins, the report says so and names the mix as an idea, with no numbers claimed for it.

## Known before this page was written

- SHELL 2.15 item 1's reasons for a thread a group: two busy resources may land on one shared thread, and sharing needs a placement rule.
- The design review's small loop, not fero: 200 groups that wake every 5 ms used 37 % of a processor with a thread each and 1.8 % on 4 threads. It is a claim to check. No threshold below is taken from it.
- Each builder's own list of weak spots. No reading of either version had been seen.

Two of the design's own requirements pull opposite ways, and both are used below:
- **Many groups**: a process holds 2,000 groups or more (SC-10), and 2,000 idle ones cost at most 1 % of a processor (PERF-12).
- **Overload**: a group pushed past its limit leaves other groups unaffected (F-19).

## Checks before any reading counts

A version that fails one goes back to its builder with the evidence, and nothing is timed until it passes.

1. **It is what it says.** From the running process and its files: the setting in every node file; the kernel threads by name and number; which groups each thread holds. `group`: one group a thread. `shared`: the count asked for, no thread made after start, no resource with both its groups on one thread, and no group that moves.
2. **`group` is the plan's own.** When both run from one binary, `group` there and `group` at the plan's own tip are compared: the code by its diff, and row 1 by three runs each.
3. **It is correct.** Its builder's gates are green, and in our own runs: every answered write is in the journal once after a kill and a restart; each kernel thread's tape replays to the same state; no lock and no wait (`blocks` 0); no tape bytes lost.
4. **No code moves during the timed runs.** A fix to either version after they start means both versions run again, in full.

## How a reading is taken

- **Same machine, in turns.** Five rounds. Odd rounds run `one`, `group`, `shared`; even rounds run them backwards. Nothing else runs on the box.
- **Two set-ups.** *Three*: three servers on loopback with every leader on server 1, as `perf/pins` runs them. *Alone*: one server that is a cluster of one, held to all processors but one, with the clients on the last. On the cloud box *three* crowds four processors, so *alone* shows the threads' own shape better there.
- **`shared` runs at its own default count** for the processors the server may use. Other counts are run once and recorded, never judged.
- **Our own clients send on a clock** (rows 3 to 13; rows 1 and 2 keep `perf/pins`' own), and a write's delay counts from when it was due, so a slow server cannot hide its own waits. If the clients' processor is 90 % busy or more, the run is void and is made again. A void run is reported. A second void run at the same point ends the row as not read.
- **Rates are set from the control alone.** Where a row says "half", it is half of what `one` answered flat out in that row's set-up, read before either version runs and written in this folder.
- **A real difference** needs both: all five runs of one version better than all five of the other, and the middle runs apart by at least 5 % for writes a second, 10 % for a median delay, 20 % for a 99th percentile delay, and 20 % for processor time or memory, each gap counted against the smaller of the two. Anything less is "no difference seen", whichever way it leans.

## The rows

"p99" is the delay that 99 writes in 100 beat. A **heavy** reading can decide alone (the rule below); a row marked "heavy" is always heavy when it counts, unless it says less. The others count one each.

Rows 3, 5 and 6 share one cause, how many threads there are, and rows 10, 11 and 12 share another, who sits beside whom. Each side has three on purpose, so neither cause is counted more often than the other.

| # | Question | How | Counts for a version when |
|---|---|---|---|
| 1, heavy | One busy resource: writes a second | *three*, `perf09` | it is really faster. A real gap of 10 % or more is heavy; 5 to 10 % counts one |
| 2, heavy | One busy resource: delay | *three*, `perf08` (one write in flight) and `perf08-load` (50,000 a second) | its p99 is really lower in either, and not really higher in the other. A gap of 25 % or more is heavy; 20 to 25 % counts one |
| 3 | A small quiet project | *three*, 4 resources (8 groups) open and idle for 60 s; server 1's processor time and memory | it really uses less processor time, by at least 0.5 % of a processor; or really less memory, by at least 5 MB |
| 4, heavy | 2,000 groups at all (SC-10) | *alone*, 1,000 resources opened, each written once, then one written 1,000 times a second | the other cannot open them all and answer within 120 s, stops, or answers that one resource with a p99 over twice its own at 8 groups, and it does none of these |
| 5 | 2,000 quiet groups: cost | the same process, idle for 60 s; and 100 and 500 groups, recorded | it really uses less processor time, by at least 1 % of a processor (PERF-12's whole allowance) |
| 6 | Memory an idle resource | row 5's process against its own at 8 groups, divided out | it really uses less, by at least 2 KB a resource (SC-13's whole allowance) |
| 7 | A busy resource among 500 quiet groups | *alone*; the busy one at 1,000 writes a second, then flat out | its p99 is really lower, or its writes a second really higher, and the other of the two is not really worse |
| 8 | Many busy resources at once: total | *alone*; 4 and 16 resources flat out; 2 and 64 recorded | its total is really higher at 4 or at 16, and not really lower at the other |
| 9 | Many busy resources at once: the worst one | *alone*; 4 and 16 resources at half; the slowest resource's p99, and at flat out the slowest resource's writes over the fastest's | the slowest resource's p99 is really lower at 4 or at 16, and not really higher at the other |
| 10 | Two busy resources that share threads | *alone*; two resources flat out, picked so that `shared` puts both on the same two threads. Beside it, two that it puts apart, recorded, with how often a random pair lands together | its total is really higher. Heavy when the other's total is under 90 % of what one busy resource gets by itself |
| 11, heavy | A light resource beside a slow one | *alone*; the light one at 200 writes a second, its neighbour on the same threads under `shared`: (a) at half; (b) flat out (F-19); (c) sending a picture of a million rows to a new watcher; (d) closed and opened again with a million rows | the light one's p99 is really lower in any of them. Heavy when the other's p99 is over 10 ms in (a), (c) or (d), or over 100 ms in (b), or it is refused or changes leader, and its own is not |
| 12 | A stuck thread | *three*, 16 resources at 100 writes a second each; one busy kernel thread of server 1 held still from outside for 50 ms, 2 s and 30 s | fewer resources stop answering, or they come back sooner, at 2 s or at 30 s. Whether the main thread waits on the stuck one is recorded for both |
| 13 | A restart with 500 groups | *three*, server 1 killed and started again; the time until every resource answers, and until server 1 has every group | it is really quicker, by 20 % |
| 14 | Code and risk | the lines each needs that the other does not, tests apart; the mechanisms only one needs; the bugs found in each by its reviews and by our own planted mistakes; whether the simulated world runs it | it needs at least 500 fewer lines of code, or a whole mechanism less, and has no open bug the other does not |
| 15 | Healing and hosting | [spec/HEAL.md](../../spec/HEAL.md) and [spec/HOSTED.md](../../spec/HOSTED.md) read line by line: what each version makes harder, easier or leaves to another decision | fewer later steps need new work or a new decision because of it; each is listed, so a reader can check the count |

Rows 5 and 6 are read on servers whose quiet groups still tick, since the healing stage's quiet groups are not built. A quiet group's thread is meant to park with no tick (HEAL 2.9), which would take most of `group`'s idle cost away. So beside row 5 goes a floor: a bare program with as many parked threads, woken only as often as the members' pings would wake them. If the floor is within 1 % of a processor, row 5 is marked "goes away with quiet groups" and counts for neither.

## Settled while the tools were tried

Written the same day, before either version had run. Only the control (today's one thread) had been read, in short tries of the tools. No row, threshold or rule above moves.

- *Paced writes past 1,000 a second leave on 1 ms marks*, the writes due in that millisecond together. One by one, each write is a frame and a step of its own, and "half" of the control's flat out rate then filled its thread.
- *Rows 12 and 13 leave the leads where the elections put them.* The test dial that hands every lead to server 1 stopped writes for 5 s after server 1 was killed, on the control; without it the longest wait was 1.0 s. 
- *Row 11's (c) and (d) run on a server of their own*, so the journal a restore reads holds the same writes under every version.
- *Row 12's clients* try the next server once their oldest write has waited 1 s. A resource counts as stopped when one of its two groups has a stretch of over 200 ms with no answer (see 2026-12-22 below).
- *Row 13's "back"* counts from the end of the server's start, since a start after a kill first waits out the dead one's lock, up to 10 s and the same for every version. It ends when the server has answered a write to both groups of every resource, sent to it alone (see 2026-12-22 below).
- *Busy resources keep 16,384 writes in flight between them*, as PERF-09 does.
- *Row 5's floor* wakes each parked thread for each ping of two other members at the kernel's own spacing for a quiet link (`ping_ms`, 100 ms), since HEAL 2.9 has a ping wake a quiet group's thread.
- *Lost wakes (`blocks`) are a reading in rows 3 to 13*, written beside each run, and void a run only in rows 1 and 2, as `perf/pins` has it. The counter counts a wake that comes over 10 ms late, and with more busy threads than processors a sender can lose its processor between its send and its wake. Voiding those runs would hide the very cost those rows look for. Check 3 still wants 0 with one busy resource on a server alone. Found on a short try of `group` at a commit before its review fixes, not a timed run.
- *A pin that misses its own bar* (rows 1 and 2) is still a reading here: the rows compare the versions, not the bars.

Heard or seen of the versions by then, none of it a timed run of this comparison: `group`'s builder read it slower than the control at a commit before its review fixes (182,000 writes a second against 246,000, and a worse p99 with one write in flight), and named a cause in the code. At the same commit our tools could not open 1,000 resources within 120 s, and an idle server used about 1 % of a processor a group. Both were sent back to the builder, and the second builder was told the same.

Later the same night, still before any timed run, the tools were fitted to the build that runs all three settings, at its commit 31c650cc, which was named for that and not for timing. Two things from it. On three threads no two resources share none, so row 10's second pair, recorded and never counted, is one that shares a single thread. And short checks of the runner (a tenth of a pin, a run each, on a box not quiet) were seen for rows 1 to 13; both versions' delays in row 2 read worse than the control's there, and close to each other.

On 2026-12-22, before any timed run: check 3's own run is written (`run.py --kept` and `kept/`). Three servers, 16 resources written 100 times a second each, each server killed and started again in turn; then the three dirs are read: every answered write there once and in its own group, every copy the same, every thread's tape replayed. It was seen red on a write no log holds, on a write under another resource's name and on a tape with one bit turned. Its servers may count `blocks`, as in rows 3 to 13. By then `group`'s builder had also said, of the fixed commit it named, that 1,000 opens took 100 to 120 s there, that an idle thread's tick costs about 0.33 % of a processor, and that its delay with one write in flight still reads worse than the base's; and `shared`'s page gives readings of its own. None of them is taken here.

The same day, still before any timed run, short checks on `group`'s fixed commit (2eaba9ed) showed four faults of our own tools. They are mended here, for every version alike:

- *A resource half stopped was not seen.* A held thread stops one of a resource's two groups, and the other went on answering, so the resource's own gap stayed short. Rows 12 and 13 now read the longest stretch for each group, and the worse one counts. This can only show more stops than before, and it bears on `shared` more, whose thread holds several groups.
- *The rule for "stopped"* was written one way here and another way in the runner, and as written it could see nothing at a hold of 30 s, since the clients move on after 1 s. It is 200 ms at every hold.
- *Writes went to the two groups unevenly*, and those meant to reach both groups of a resource (two rows each) all fell in one. Each flow's writes now go to its two groups in turn.
- *Row 13 asked the server's health*, which neither version hands to every kernel thread yet (HT5). "Back" is now read from outside, and how many groups server 1 leads is not written.

A run of row 4 that cannot open its 1,000 resources keeps what it read at 100 and 500 groups. Seen in those checks: `group` could not open them in 120 s, twice; and a thread held still stopped one resource of 16 at 2 s, and all 16 for a second at 4 s, one run each on the mended tools.

**What is timed**, written on 2026-12-22 before the first timed run:

- *Two builds.* `group`, and the control `one`, run from the plan's own build, 2eaba9ed. `shared` runs from its own, dde97488, which holds 2eaba9ed. The one binary of `shared` also runs `group`, but with changes of its own (a step's end looks only at the groups it touched, Raft's ticks go in turns). So check 2 comes first: `perf09`, three runs of each build's `group` in turns. If one is really faster (all three runs, and the middles 5 % apart), `group` is timed on that build in every row, so the thread a group is judged at its best. If not, on 2eaba9ed. The client is one program for all.
- *Check 1, one word of it.* It asks that `shared` makes no thread after start. It makes its threads at the first opens, until it has its count, and none after (seen with a count of 3: 2 beside the front after the first resource, 3 after the second, and no more over 24 opens, 4 closes and 4 reopens; no group moved). Every row opens its resources before its window, so no reading holds the making of one. It is taken as met, and said here since the words are not met to the letter.
- *Our own planted mistakes*, nine, each one line. Four in parts only `shared` has: all four caught by its tests. Five in parts both have (a full inbox that loses its order, a close that leaves the tables before its hand-off, the bytes sent told to one thread alone, a take recorded with no threads, a late thread not handed the last ping): none caught by the tests of either.

## How to run it

```
cd perf/threads && cargo build --release
python3 run.py <out> --calibrate          # the control alone: rates.json
python3 run.py <out> --pairs              # two names that share threads: pairs.json
python3 run.py <out>                      # rows 3 to 13, five rounds, about 3 hours
python3 pins.py <out> --build <form>=<folder> ...   # rows 1 and 2
python3 judge.py <out>                    # each row, then what the rule gives
python3 judge.py --selftest               # ends `ok threads judge`
(cd kept && cargo build --release) && python3 run.py <out> --kept   # check 3's own run: ends `ok kept`
```

Rows 1 and 2 run by `perf/pins`, each run's output kept as `<out>/<pin>/<form>-<round>.txt`. Rows 14 and 15 and row 5's floor (`target/release/parked`) go in `<out>/hand.json`. `run.py --short` checks the runner and gives no reading.

## From rows to a recommendation

1. **Heavy rows first.** If they all point one way, that version is recommended.
2. **If they split, or none is heavy**, each row counts one, the heavy ones too. A lead of two or more is recommended, with what is lost by it said beside it.
3. **Otherwise there is no winner**, and the report says so. The plan in force, `group`, then stays, since a change costs work and staying does not.

The report gives every row, including those that count for neither, and what this rule gives. If the judge would choose otherwise, the report gives both, and why.

## What each machine can say

- *The cloud box* (4 processors, shared, provisional under V5-41) can settle rows 3 to 6 and 12 to 15, which are counts, sizes and yes-or-no answers. For the others it shows a direction.
- *The laptop* (12 processors) is needed for rows 1 and 2, where the project's speed bars live, and for rows 7 to 11, where the answer may change with free processors to spread over. If a cloud reading and a laptop reading disagree, the laptop's stands.
- The first report says which way the rule points on the cloud readings alone, and which rows could turn it on the laptop.

## What both versions must support

1. `FERO_BARE_THREADS` picks the setting. `shared`'s count can be set, and its default follows the processors the process may use.
2. `crates/io`'s `Server` can be driven by a program of ours as `bare` drives it: any number of resources opened, closed and opened again in one process, up to 1,000 at once.
3. The setting, each kernel thread's number and the groups it holds can be read from outside, from the node files or a printed line. Threads are named `fero-kernel-<k>`.
4. With the same names opened in the same order, groups land on the same threads.
5. The meter prints a line a kernel thread, as SHELL 5.5 says.
6. One commit to run, named when its gates are green and its review is fixed.
