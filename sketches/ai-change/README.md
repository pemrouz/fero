# Sketch: try a code change on recorded calls

**Throwaway.** This folder is a sketch from the top-down track: it tries, on today's code, how the agent platform's core step would work, to find early what the lower stages must give it. Nothing here is product code, a promise or a gate. It is not checked by the repo's walls, type check or tests, and it may stop working as the code moves on. Its findings are in [FINDINGS.md](FINDINGS.md).

The step it sketches: someone (a person or an agent) changes a method's code. Before the change goes live, every recorded call is run again against the old code and the new, and the calls whose answers or writes differ are listed, in plain words.

## Run it

From the repo's top, with what `world/README.md` asks for (Rust with its WASM target, Go, and `data` linked by `node tools/data.mjs`):

```sh
# The test world: record methods seeds 1 to 20, then try each change.
node --experimental-strip-types sketches/ai-change/diff.ts --seeds 1..20 sketches/ai-change/changes/*.ts

# Three real servers on loopback (the addon built: cargo build --release -p node), then the same.
node --experimental-strip-types sketches/ai-change/real/run.ts
node --experimental-strip-types sketches/ai-change/real/run.ts --kill   # server 1 killed and started again
```

## What is here

| File | What it does |
|---|---|
| `diff.ts` | Records `methods` seeds of the test world, replays every call with the old handlers (each must be the same, byte for byte), then with each change, once on the record alone and once with the stand-ins, and prints what moved. `--json <file>` keeps it. |
| `compare.ts` | A copy of `world/calls.ts` (the replay of one method call, RECORDER 2.8) at v5 `87e3ecb9`, bent: a call goes on after its first difference, both sides are kept, the stand-ins below, and `replayReal`, the same walk over a real run's folder. |
| `words.ts` | A call's two sides read into plain words: its answer, its writes, its own asks. |
| `changes/` | Six changes, each a file that exports `change`: what an agent might write. |
| `real/` | The real half: `app.ts` (`orders` with a `place` method, old and new), `server.ts` and `client.ts` (from `examples/01`, cut down), and `run.ts`, which runs them, makes the trace with `io`'s example `trace`, and replays. |

## The stand-ins

Each finding says which of these it rests on.

- **The record's answers for changed writes.** When the new code writes another value to the same place, the replay feeds it the answer the old write got, as if the judge would have said the same.
- **A callee's new end.** Each call is replayed alone, so a caller is fed its callee's recorded answer. With the stand-ins on, a callee whose end moved feeds its new end to its caller (only where the caller was told the callee's own end, not an `unknown`), and the replay runs again until no end moves.
- **Assumed `done`.** A write or own ask that the record holds no answer for is answered `done` at the next step, with a made-up version, as a judge on a fork might answer it.
