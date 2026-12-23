// Replay (spec/RECORDER.md 2.7): world/replay.ts and the recorder's `replay` check. A green seed's
// every tape replays the same, inside the runner and from its folder; a digest changed is named;
// the kept seeds under world/seeds/ give their lines; the fault seed made again holds 2.5's test;
// `run.txt` is written and read back; RP9's swap keeps the digests where they are.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { cpSync, existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { spawnSync } from 'node:child_process'
import os from 'node:os'
import path from 'node:path'
import { readArgs } from '../options.ts'
import { Runner } from '../runner.ts'
import { FAULT, SEEDS, faultSeed, replayTrace, swapped, traceFolders } from '../replay.ts'
import { type SeedTrace, type ServerTrace, TAPE, events, readRun, readTrace, replayServer, runText, writeTrace } from '../tape.ts'
import { ROOT, Sim, THREADS, type Threads, loadModule, modulePath } from '../wasm.ts'

const module = loadModule(modulePath())

/** A fresh folder of the system's temporary folder, removed after the test. */
const scratch = (t: { after: (f: () => void) => void }): string => {
  const at = mkdtempSync(path.join(os.tmpdir(), 'fero-replay-test-'))
  t.after(() => { rmSync(at, { recursive: true, force: true }) })
  return at
}

test('a green seed\'s tapes replay the same in the runner, and again from its folder', async (t) => {
  for (const threads of THREADS) await green(t, threads)
})

/** `base` seed 2 under a setting, as the test above holds it. */
const green = async (t: { after: (f: () => void) => void }, threads: Threads): Promise<void> => {
  const r = new Runner(module, readArgs(['--clients', 'rust', '--threads', threads], {}))
  try {
    const before = r.tapes.counts.replays
    const line = await r.seed('base', 2)
    const trace = r.tapes.trace as SeedTrace
    const tapes = trace.reduce((n, s) => n + s.tapes.flat().length, 0)
    assert.equal(r.tapes.counts.replays - before, tapes, 'every tape of the seed replayed')
    assert.ok(r.tapes.counts.replayInputs > 0)
    assert.deepEqual(trace.run, { config: 'base', seed: 2n, every: 1, ringCap: null, ruleOff: null, rot: null, threads })
    const at = writeTrace(scratch(t), 'base', 2, line, trace)
    assert.equal(readFileSync(path.join(at, 'run.txt'), 'utf8'), `config base seed 2 every 1 ring-cap none rule-off none rot none threads ${threads}\n`)
    const back = readTrace(at).trace
    const replayed = replayTrace(module, back)
    assert.match(replayed, /^server 0 same \(\d+ inputs, \d+ lives\); server 1 same \(\d+ inputs, \d+ lives\); server 2 same \(\d+ inputs, \d+ lives\)$/)
    // A digest's byte changed: the replay names that input's effects.
    const life = back[1]?.tapes[0] as Uint8Array[]
    const n = life.length - 1
    const tape = life[n] as Uint8Array
    const ev = events(tape)
    const digest = ev.findIndex((e) => e.kind === TAPE.digest)
    const d = ev[digest] as { bytes: Uint8Array }
    d.bytes[d.bytes.length - 1] = (d.bytes[d.bytes.length - 1] as number) ^ 1
    assert.match(replayTrace(module, back), new RegExp(`; server 1 life 1${n === 0 ? '' : ` thread ${n}`}: differs at input 1 \\(event 0, kind ${ev[0]?.kind}\\): its effects; `))
  } finally {
    r.close()
  }
}

test('a trace with readers replays with the ring cap its run.txt names', async () => {
  const r = new Runner(module, readArgs(['--readers'], {}))
  try {
    await r.load()
    await r.seed('base', 1)
    const trace = r.tapes.trace as SeedTrace
    assert.equal(trace.run?.ringCap, 1)
    assert.doesNotMatch(replayTrace(module, trace), /differs|fault/)
    // Made with flow's own ring cap, the replay differs: the dial matters, here to the frames a
    // TypeScript client's subscription is sent.
    const run = trace.run
    assert.ok(run !== undefined)
    assert.match(replayTrace(module, Object.assign([...trace], { run: { ...run, ringCap: null } })), /differs|fault/)
  } finally {
    r.close()
  }
})

test('each kept seed under world/seeds/ replays to its want line', () => {
  const folders = traceFolders(SEEDS)
  assert.ok(folders.length >= 1, 'the fault seed is kept')
  for (const at of folders) {
    const want = readFileSync(path.join(at, 'want.txt'), 'utf8').trimEnd()
    assert.equal(replayTrace(module, readTrace(at).trace), want, at)
  }
})

test('the fault seed made again: one server faults at its last input with the run\'s text, the rest replay the same', async () => {
  const c = await faultSeed(module, null)
  assert.equal(c.red, null, c.red ?? '')
  assert.match(c.text, /^batch-checksum\.1: entry \d+ does not read as a batch: BadCrc$/)
  assert.equal(c.trace?.run?.rot, FAULT.server)
  const kept = path.join(SEEDS, 'fault', `${FAULT.config}-${FAULT.seed}`)
  assert.equal(c.line, readFileSync(path.join(kept, 'want.txt'), 'utf8').trimEnd(), 'the kept seed is this tree\'s')
})

// Under `Inside` (spec/SHELL.md 5.1), on `disk`: the first batch a restore on server 1 applies, of
// a row no earlier input of its handed Node, goes bad, so the faulting replay's last input is a
// boot piece (kind 6). Seed 2 is the first from 1 with such a restore since a client's copy refused
// `retry` or `no-leader` waits 50 ms (client DESIGN 2.4, "The wait after not now"), which moved the
// world's lines; before, seed 3 was, since a member link's lost message goes again (spec/SHELL.md
// 5.1), and before that seed 4, since R12's pointers: a row a frame in its pointer form names was
// handed to Node by that frame, and seed 2's was one.
test('the fault seed under Inside: server 1 faults at a boot piece with the run\'s text, the rest replay the same', async () => {
  const c = await faultSeed(module, null, { config: 'disk', seed: 2, server: 1 })
  assert.equal(c.red, null, c.red ?? '')
  assert.match(c.text, /^batch-checksum\.1: /)
  assert.match(c.line, /server 1 fault at life \d+(?: thread \d+)? input \d+ \(event \d+, kind 6\): batch-checksum\.1: /)
})

test('run.txt: written and read back; a line of another form is refused; a trace without one is not replayed', (t) => {
  const run = { config: 'methods' as const, seed: 7n, every: null, ringCap: 1, ruleOff: 'input-recorder.1', rot: 2, threads: 'group' as const }
  assert.equal(runText(run), 'config methods seed 7 every off ring-cap 1 rule-off input-recorder.1 rot 2 threads group')
  assert.deepEqual(readRun(runText(run)), run)
  assert.throws(() => readRun('config nowhere seed 1 every 1 ring-cap none rule-off none rot none'), /run\.txt does not read/)
  assert.throws(() => readRun('config base seed 1'), /run\.txt does not read/)
  // One kept before a server's groups had threads of their own ran on one Node.
  assert.equal(readRun('config base seed 1 every 1 ring-cap none rule-off none rot none').threads, 'one')
  assert.throws(() => readRun('config base seed 1 every 1 ring-cap none rule-off none rot none threads two'), /run\.txt does not read/)
  const at = path.join(scratch(t), 'base-1')
  writeTrace(path.dirname(at), 'base', 1, 'line', [])
  assert.equal(existsSync(path.join(at, 'run.txt')), false)
  writeFileSync(path.join(at, 'seed.txt'), 'line\n')
  assert.throws(() => replayTrace(module, readTrace(at).trace), /no run\.txt/)
})

test('RP9\'s swap: two neighbouring inputs change places, the digests stay where they were', () => {
  const kept = readTrace(path.join(SEEDS, 'fault', `${FAULT.config}-${FAULT.seed}`)).trace
  const tape = kept[0]?.tapes[0]?.[0] as Uint8Array
  const before = events(tape), after = events(swapped(tape, 2))
  assert.equal(after.length, before.length)
  const kinds = (ev: ReturnType<typeof events>): number[] => ev.map((e) => e.kind)
  const inputs = before.filter((e) => e.kind !== TAPE.digest), moved = after.filter((e) => e.kind !== TAPE.digest)
  assert.deepEqual(moved[2]?.bytes, inputs[3]?.bytes)
  assert.deepEqual(moved[3]?.bytes, inputs[2]?.bytes)
  assert.deepEqual(after.filter((e) => e.kind === TAPE.digest).map((e) => [...e.bytes]), before.filter((e) => e.kind === TAPE.digest).map((e) => [...e.bytes]))
  assert.deepEqual(kinds(after).map((k) => k === TAPE.digest), kinds(before).map((k) => k === TAPE.digest), 'each digest at its place')
  assert.throws(() => swapped(tape, inputs.length - 1), /no inputs/)
})

test('a replay that traps names the fault, and its instance is made fresh, so the next replay runs', () => {
  const kept = readTrace(path.join(SEEDS, 'fault', `${FAULT.config}-${FAULT.seed}`)).trace
  const run = kept.run
  assert.ok(run !== undefined)
  const sim = new Sim(module)
  const faulted = replayServer(sim, run, FAULT.server, kept[FAULT.server] as ServerTrace)
  assert.equal(faulted.same, false)
  // The bad batch comes in a later life's boot piece, kind 6.
  assert.match(faulted.text, /^fault at life \d+(?: thread \d+)? input \d+ \(event \d+, kind 6\): batch-checksum\.1: entry \d+ does not read as a batch: BadCrc$/)
  assert.equal(sim.panicText(), '', 'a fresh instance')
  assert.equal(replayServer(sim, run, 0, kept[0] as ServerTrace).same, true)
})

test('with --every 16 a seed replays green, a server that restarted too: a tape that holds fewer digests than inputs', async () => {
  const r = new Runner(module, readArgs(['--every', '16'], {}))
  let restarted = 0, lives = 0
  try {
    await r.load()
    const before = r.tapes.counts.replays
    for (let seed = 1; seed <= 6; seed++) {
      await r.seed('base', seed)
      const trace = r.tapes.trace as SeedTrace
      assert.equal(trace.run?.every, 16)
      for (const s of trace) {
        lives += s.tapes.flat().length
        if (s.tapes.length >= 2) restarted++
        // A tape with a digest at each 16th input holds far fewer digests than inputs.
        for (const tape of s.tapes[0] as Uint8Array[]) {
          const ev = events(tape)
          const digests = ev.filter((e) => e.kind === TAPE.digest).length
          assert.equal(digests, Math.floor((ev.length - digests) / 16), `seed ${seed}: a digest each 16 inputs`)
        }
      }
    }
    assert.ok(restarted >= 1, 'one of the seeds restarts a server')
    assert.equal(r.tapes.counts.replays - before, lives, 'every tape of every life of every seed replayed, with the replay monitor green')
  } finally {
    r.close()
  }
})

test('a kept seed the code has outrun fails by saying it is out of date, and how to make it again', (t) => {
  const at = path.join(scratch(t), 'fault', 'base-1')
  cpSync(path.join(SEEDS, 'fault', 'base-1'), at, { recursive: true })
  const want = readFileSync(path.join(at, 'want.txt'), 'utf8').trimEnd()
  writeFileSync(path.join(at, 'want.txt'), `${want.replace('server 0 same', 'server 0 differs')}\n`)
  const r = spawnSync(process.execPath, [path.join(ROOT, 'world', 'replay.ts'), at], { encoding: 'utf8', env: { ...process.env, FERO_WASM: modulePath() } })
  assert.equal(r.status, 1, r.stdout + r.stderr)
  assert.match(r.stdout, /^FAIL replay [^\n]*: the kept seed is out of date with the code: it replays to server 0 same /)
  assert.match(r.stdout, /Make it again: (node world\/replay\.ts --fault --keep world\/seeds\/fault|make the trace)/)
  assert.doesNotMatch(r.stdout, / \/ want /)
  // The kept seed as it is stays green.
  const ok = spawnSync(process.execPath, [path.join(ROOT, 'world', 'replay.ts'), path.join(SEEDS, 'fault', 'base-1')], { encoding: 'utf8', env: { ...process.env, FERO_WASM: modulePath() } })
  assert.equal(ok.status, 0, ok.stdout + ok.stderr)
})

test('a kept trace of a cut seed names the ring the module gives its configuration, and replays from the module\'s dials; a ring cap its run.txt names is used', async (t) => {
  const r = new Runner(module, readArgs(['--config', 'cut'], {}))
  try {
    await r.load()
    // The world's TypeScript keeps no copy of a configuration's dials: the run info's ring is the
    // module's.
    assert.equal(r.sim.flowDial('cut', 0), 8192)
    const line = await r.seed('cut', 1)
    const trace = r.tapes.trace as SeedTrace
    assert.equal(trace.run?.ringCap, 8192, 'the run info names the config\'s ring cap')
    const at = writeTrace(scratch(t), 'cut', 1, line, trace)
    assert.match(readFileSync(path.join(at, 'run.txt'), 'utf8'), /^config cut seed 1 every 1 ring-cap 8192 /)
    assert.doesNotMatch(replayTrace(module, readTrace(at).trace), /differs|fault/)
    // Take the cap out of the run.txt: the folder still replays, from the configuration's own dials
    // in the module (since the client's C9c).
    writeFileSync(path.join(at, 'run.txt'), readFileSync(path.join(at, 'run.txt'), 'utf8').replace('ring-cap 8192', 'ring-cap none'))
    assert.doesNotMatch(replayTrace(module, readTrace(at).trace), /differs|fault/)
    // A ring cap the run.txt names is the one used, and it matters: another one differs.
    writeFileSync(path.join(at, 'run.txt'), readFileSync(path.join(at, 'run.txt'), 'utf8').replace('ring-cap none', 'ring-cap 1'))
    assert.match(replayTrace(module, readTrace(at).trace), /differs|fault/)
  } finally {
    r.close()
  }
})
