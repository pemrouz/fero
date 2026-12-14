// The recorder's side of the runner (spec/RECORDER.md 5.1, as built at R4): world/tape.ts. A
// seed's trace is read whole, written to a folder and read back the same; its segments and events
// walk its bytes to their end; `tape-calls` bites on a call the tape does not hold or holds
// otherwise; a trap's trace is read through the trap table; the options; and the command's
// `--keep` and `--digests`, and a red seed's trace, with the seed's history since R7.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { mkdtempSync, readFileSync, readdirSync, rmSync } from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { Red, Runner, readArgs } from '../run.ts'
import { type SeedTrace, CALL_KINDS, HEADER, events, firstDifference, readTrace, segments, tapeCalls, writeTrace } from '../tape.ts'
import { ROOT, loadModule, modulePath } from '../wasm.ts'

const wasm = modulePath()
const module = loadModule(wasm)
const RUN = path.join(ROOT, 'world', 'run.ts')
const MAGIC = [0xf5, 0x46, 0x45, 0x52]
const zero = (): Parameters<typeof tapeCalls>[3] => ({ seeds: 0, calls: 0, callEvents: 0, events: 0, tapeBytes: 0, rows: 0, pointers: 0, journalBytes: 0, replays: 0, replayInputs: 0, replayMs: 0 })

/** A fresh folder of the system's temporary folder, removed after the test. */
const scratch = (t: { after: (f: () => void) => void }): string => {
  const at = mkdtempSync(path.join(os.tmpdir(), 'fero-tape-test-'))
  t.after(() => { rmSync(at, { recursive: true, force: true }) })
  return at
}

/** The command in a process of its own. */
const cli = (args: string[], env: Record<string, string> = {}): { code: number | null, out: string, err: string } => {
  const r = spawnSync(process.execPath, [RUN, ...args], { encoding: 'utf8', env: { ...process.env, FERO_WASM: wasm, RULE_OFF: '', ...env } })
  return { code: r.status, out: r.stdout, err: r.stderr }
}

test('a seed\'s trace: every life\'s tape, its events and segments to their end, written and read back the same', async (t) => {
  const r = new Runner(module, readArgs(['--clients', 'rust'], {}))
  try {
    const line = await r.seed('base', 2)
    const trace = r.tapes.trace as SeedTrace
    assert.equal(trace.length, 3)
    assert.match(r.tapes.digest, /^[0-9a-f]{16}$/)
    let lives = 0
    for (const s of trace) {
      lives += s.tapes.length
      for (const tape of s.tapes) {
        assert.deepEqual([...tape.subarray(0, 4)], MAGIC)
        assert.equal(events(tape).reduce((n, e) => n + e.bytes.length, HEADER), tape.length)
      }
      // One segment a life, each naming its life, the first chain numbers rising from 1.
      const segs = segments(s.journal)
      assert.deepEqual(segs.map((g) => g.life), s.tapes.map((_, l) => BigInt(l + 1)))
      assert.equal(segs[0]?.first, 1n)
      assert.equal(segs.reduce((n, g) => n + g.bytes.length, 0), s.journal.length)
    }
    assert.ok(lives > 3, 'a crash made a life past the first')
    const dir = scratch(t)
    const at = writeTrace(dir, 'base', 2, line, trace)
    assert.equal(at, path.join(dir, 'base-2'))
    assert.ok(readdirSync(path.join(at, 's0')).includes('tape-1-0'))
    assert.ok(readdirSync(path.join(at, 's0')).includes('journal-1-1'))
    const back = readTrace(at)
    assert.equal(back.text, line)
    assert.deepEqual(back.trace, trace)
    assert.equal(firstDifference(trace, back.trace), 'the tapes and journals are alike')
    // One byte of an event's body, then of the journal, is named where it is.
    const tape = back.trace[1]?.tapes[0] as Uint8Array
    const e = events(tape)[5] as ReturnType<typeof events>[number]
    const last = e.bytes.byteOffset - tape.byteOffset + e.bytes.length - 1
    tape[last] = (tape[last] as number) ^ 1
    assert.equal(firstDifference(trace, back.trace), `server 1 life 1 event 5 kind ${e.kind}`)
    const j = (back.trace[2] as SeedTrace[number]).journal
    j[100] = (j[100] as number) ^ 1
    back.trace[1] = trace[1] as SeedTrace[number]
    assert.equal(firstDifference(trace, back.trace), 'server 2 journal byte 100')
  } finally {
    r.close()
  }
})

test('tape-calls holds the calls made to the tape: one missing, one other or one more is red', async () => {
  const r = new Runner(module, readArgs(['--clients', 'rust'], {}))
  try {
    await r.seed('solo', 1)
    const tapes = (r.tapes.trace as SeedTrace)[0]?.tapes as Uint8Array[]
    const calls = r.tapes.calls(0)
    const c = zero()
    assert.equal(tapeCalls(0, tapes, calls, c), null)
    assert.ok(c.calls > 0 && c.calls === c.callEvents && c.events > c.calls)
    const tape = tapes[0] as Uint8Array
    const first = events(tape).find((e) => e.kind === 14) as ReturnType<typeof events>[number]
    const at = first.bytes.byteOffset - tape.byteOffset
    const cut = (from: number, to: number, put: Uint8Array = new Uint8Array(0)): Uint8Array[] =>
      [Uint8Array.from([...tape.subarray(0, from), ...put, ...tape.subarray(to)]), ...tapes.slice(1)]
    // The first call's event taken away.
    assert.match(tapeCalls(0, cut(at, at + first.bytes.length), calls, zero()) ?? '', /^monitor: tape-calls: server 0 life 1: call 0, of kind 14 /)
    // Its body's last byte changed.
    const other = first.bytes.slice()
    other[other.length - 1] = (other[other.length - 1] as number) ^ 1
    assert.match(tapeCalls(0, cut(at, at + first.bytes.length, other), calls, zero()) ?? '', /: call 0, of kind 14 and \d+ bytes, is event \d+, of kind 14/)
    // A call the runner never made, at the tape's end; and a call made the tape lacks.
    const more = Uint8Array.from([...tape, ...first.bytes])
    assert.match(tapeCalls(0, [more, ...tapes.slice(1)], calls, zero()) ?? '', /: event \d+, a call of kind 14, after the \d+ calls made$/)
    const lacking = calls.map((l, k) => (k === 0 ? [...l, { kind: 11, body: new Uint8Array([1]) }] : l))
    assert.match(tapeCalls(0, tapes, lacking, zero()) ?? '', /calls made and \d+ on the tape: call \d+, of kind 11, is not there$/)
  } finally {
    r.close()
  }
})

test('tape-calls names the life whose calls differ, on a base tape with more than one life', async () => {
  const r = new Runner(module, readArgs(['--clients', 'rust'], {}))
  try {
    let found = false
    for (let seed = 1; seed <= 30 && !found; seed++) {
      await r.seed('base', seed)
      const trace = r.tapes.trace as SeedTrace
      for (const [s, t] of trace.entries()) {
        if (t.tapes.length < 2) continue
        const calls = r.tapes.calls(s)
        const second = t.tapes[1] as Uint8Array
        const call = events(second).find((e) => CALL_KINDS.has(e.kind))
        if (call === undefined) continue
        found = true
        assert.equal(tapeCalls(s, t.tapes, calls, zero()), null)
        const at = call.bytes.byteOffset - second.byteOffset
        const cut = Uint8Array.from([...second.subarray(0, at), ...second.subarray(at + call.bytes.length)])
        const red = tapeCalls(s, [t.tapes[0] as Uint8Array, cut, ...t.tapes.slice(2)], calls, zero()) ?? ''
        assert.match(red, new RegExp(`^monitor: tape-calls: server ${s} life 2: `))
        break
      }
    }
    assert.ok(found, 'no base seed of the first 30 has a server with a second life that took a call')
  } finally {
    r.close()
  }
})

test('a trap\'s trace is read through the trap table: a tape a life, and a journal segment a life', async () => {
  const r = new Runner(module, readArgs(['--plant', 'base', '--clients', 'rust'], { RULE_OFF: 'links.2:rust' }))
  try {
    r.plant(true)
    let red: Red | null = null
    try {
      await r.seed('base', 1)
    } catch (e) {
      if (!(e instanceof Red)) throw e
      red = e
    }
    assert.ok(red !== null && Array.isArray(red.trace), 'a red seed with its trace')
    const trace = red.trace as SeedTrace
    assert.equal(trace.length, 3)
    for (const s of trace) {
      assert.ok(s.tapes.length > 0)
      for (const tape of s.tapes) {
        assert.deepEqual([...tape.subarray(0, 4)], MAGIC)
        assert.equal(events(tape).reduce((n, e) => n + e.bytes.length, HEADER), tape.length)
      }
      assert.equal(segments(s.journal).length, s.tapes.length)
    }
    r.plant(false)
    assert.match(await r.seed('base', 1), /^base 1 /)
  } finally {
    r.close()
  }
})

test('readArgs: --every, --keep and --digests, and what goes not together', () => {
  const o = readArgs(['--every', '1024', '--keep', 'kept', '--digests'], {})
  assert.deepEqual([o.every, o.keep, o.digests], [1024, path.resolve('kept'), true])
  assert.equal(readArgs(['--every', 'off'], {}).every, null)
  assert.equal(readArgs([], {}).every, 1)
  for (const bad of [['--every', '0'], ['--every', 'x'], ['--keep'], ['--every', 'off', '--keep', 'k'], ['--every', 'off', '--digests']]) {
    assert.throws(() => readArgs(bad, {}), Error, bad.join(' '))
  }
})

test('the command: --keep\'s folders, --digests\' lines, and a red seed\'s trace', (t) => {
  const dir = scratch(t)
  const histories = scratch(t)
  let r = cli(['--config', 'solo', '--seeds', '1..2', '--keep', dir, '--digests', '--history', histories])
  assert.equal(r.code, 0, r.out + r.err)
  assert.match(r.out, /^ok world: solo seeds 1\.\.2, 2 green, typescript clients$/m)
  assert.match(r.out, /^solo 1 [^\n]*\ntrace solo 1 [0-9a-f]{16}\nsolo 2 [^\n]*\ntrace solo 2 [0-9a-f]{16}\n/)
  assert.match(r.err, /^tape solo: 2 seeds read; a seed: line calls [\d.]+, call events [\d.]+, /m)
  assert.deepEqual(readdirSync(dir).sort(), ['solo-1', 'solo-2'])
  assert.equal(readFileSync(path.join(dir, 'solo-1', 'seed.txt'), 'utf8'), `${r.out.split('\n')[0]}\n`)
  // R7: a kept trace holds the seed's history, the lines `--history` writes (RECORDER 2.10).
  const history = readFileSync(path.join(dir, 'solo-1', 'history.jsonl'), 'utf8')
  assert.ok(history.split('\n').length > 10, 'the history has its lines')
  assert.equal(history, readFileSync(path.join(histories, 'solo-1.jsonl'), 'utf8'))
  assert.equal(readTrace(path.join(dir, 'solo-1')).trace.history, history)
  // A red seed: tape-read names it, and its trace is kept where `--keep` says.
  r = cli(['--plant', 'solo', '--seeds', '1..1', '--keep', dir], { RULE_OFF: 'input-recorder.2:rust' })
  assert.equal(r.code, 0, r.out + r.err)
  assert.match(r.out, /^ok plant input-recorder\.2: red on solo seed 1, monitor: tape-read: server 0 life 1: /m)
  assert.match(r.err, new RegExp(`^trace: ${path.join(dir, 'solo-1').replace(/[.]/g, '\\.')}$`, 'm'))
  assert.match(readFileSync(path.join(dir, 'solo-1', 'seed.txt'), 'utf8'), /tape-read/)
  assert.match(readFileSync(path.join(dir, 'solo-1', 'history.jsonl'), 'utf8'), /"type":"invoke"/, 'a red seed\'s trace holds its history to the red')
  // With the tapes off no trace is read, and the error stream says so.
  r = cli(['--config', 'solo', '--seeds', '1..1', '--every', 'off'])
  assert.equal(r.code, 0, r.out + r.err)
  assert.match(r.err, /^tape solo: off, tape-read and tape-calls do not run$/m)
})

test('RP4 is red by tape-calls, which runs before the strict read', (t) => {
  const dir = scratch(t)
  const r = cli(['--plant', 'solo', '--seeds', '1..1', '--keep', dir], { RULE_OFF: 'input-recorder.6:rust' })
  assert.equal(r.code, 0, r.out + r.err)
  assert.match(r.out, /^ok plant input-recorder\.6: red on solo seed 1, monitor: tape-calls: server 0 life 1: \d+ calls made and 0 on the tape: call 0, /m)
})
