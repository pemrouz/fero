# Probe P6: the markers

How it came to be: [the page before 2026-12-23](https://github.com/pemrouz/fero/blob/06104b4d/probes/p6/README.md).

## The question and the verdict

A rule is **proven** when some test fails without it. To show that for every rule, a test build must switch each one off in turn and see what goes red. That needs a **marker**: a wrapper in the code that carries the rule's id. Is that cheap enough to do every night, and can enough rules be switched?

**Passed**, on the owner's reading of both lines ([V5-32](../../docs/DECISIONS.md)):

| The kill line | Read on the cloud box |
|---|---|
| Over 30 minutes, projected to 640 rules | 21 minutes with 4 workers, 28 with one, on 4 cores |
| Under 80 % of rules can be switched | 85.4 % (70 of 82: 72 Raft rules and 10 from TypeScript) |

What the owner's reading fixed:

- **The nightly pass is short runs, on several cores.** On one core it read 46 minutes, and with every full test 6.5 hours. A change still runs the full tests of the rules it touches.
- **A field that a message carries counts as a switch** if the marker can blank it. So does a guard whose off branch the marker adds. On the plan's first list, which left the fields out, the share was 75.6 %, a kill.
- **No rule id is typed on a test.** That was the fallback. It goes stale by hand.
- **The Raft port stays unmarked.** The probe marked a throwaway copy.

## What was built, and is in use

| Piece | Where |
|---|---|
| The Rust marker, `rule!` | [crates/rule](../../crates/rule/src/lib.rs) |
| The TypeScript marker, `rule()`, and its test side | [client/src/rule.ts](../../client/src/rule.ts), [rule-env.ts](../../client/src/rule-env.ts) |
| The scan of every marker | [tools/rule-scan.mjs](../../tools/rule-scan.mjs) |

**Switched off** means that the marked code does not run and a value written at the marker stands in for it. A block is skipped, a guard lets everything through, a shaped value is left plain. A normal Rust build has no switch at all: the marked and the unmarked port gave the same machine code. In TypeScript a marker costs about 0.5 ns in a hot loop.

## What it found that still binds

- **The time is the number of rules times the tests' own time.** So keep a rule's tests short, and run one process for each rule.
- **A run that loops counts as caught, but it is dear.** Tie a timeout to the time the test takes when green, not to a fixed 30 s.
- **A red counts only if the marker was reached.** `RULE_HIT_FILE` names a file that is made when it is.
- **A rule that can be switched off is proven coarsely.** One wrong edge is harder to catch than a whole rule gone. P1's run of [planted mistakes](../../crates/raft-harness/mutate/RESULTS.md) stays the finer net for Raft.
- **The scan reads text, with no parser.** An id it does not know fails loudly. A marker it misses is missed in silence.
- **Four Raft rules had no test that fails without them** (58 of 62 did). No test reaches `raft-snapshot.2` and `.3`, and the harness fixes the random part that `raft-term-vote.3` asks for. Those three are open in [STATUS](../../STATUS.md). `raft-snapshot.9` was reached and stayed green in the port; the kernel has since marked its own half of it, with a test (`crates/kernel/src/snap.rs`).
- **etcd's 41 files are not enough for Raft.** Only the edge value check catches `raft-commit.6` and `raft-snapshot.7`. Only the random scripts catch seven more: `raft-config.2`, `.5`, `.8`, `.11`, `raft-leader-transfer.5`, `.6` and `raft-readindex.1`. A change to the port needs all three.

## What it does not cover, and what is owed

- **The nightly pass that fills the ledger is not built.** `spec/ledger.json` has a `tests` and a `proof` field for each rule, and no run writes them.
- **The 30 minutes were never read on the real tests.** The projection rests on Raft's tests and on nine rules of a TypeScript prototype. V5-32 asks for it to be measured again.
- **A mistake on an unmarked line.** The plan's second net, small changes to lines outside every marker, was not part of the probe.

## How to run the markers today

| Command | What it does |
|---|---|
| `node tools/rule-scan.mjs` | lists the markers against the ledger; ends `ok rule-scan` |
| `node tools/bite.mjs` | switches each TypeScript id off under its own tests: the gate `bite` |
| `sim-run kernel-events --off <id>` | one kernel rule off, on the tables of events |
| `sim-run lead-plants --option kag-c0 --only <id>` | one kernel rule off, on the seeds |
| `RULE_OFF=<id> node world/run.ts --plant <config>` | one id off, on the test world's seeds |
| `node world/tally.ts` | counts how many of slice 1's 136 switched ids some test or seed catches ([server DESIGN](../../server/DESIGN.md) 4.4) |

`cargo build --release -p sim-run` builds the runner. What a kernel marker that you add or move must show is gate 10 ([kernel DESIGN](../../crates/kernel/DESIGN.md) 5.4). Two nightly gates, `world-plants` and `tally`, switch ids off with no one asking; `tally` runs without the world's seeds.

The probe's own scripts left the tree. They are in git [at 06104b4d](https://github.com/pemrouz/fero/tree/06104b4d/probes/p6).
