// The debugger's recordings half (spec/DEBUGGER.md 8): world/debug.ts on `base` seeds 1, 2 and 3
// (TEST-08's seeds) and `methods` seed 1, in process. Every write the viewer counts done is in the
// log once, at the viewer's position; a write's hops come in the page's order; a leader life's
// tape cut after a digest, as a hard kill cuts it, marks the writes it sealed last as lost with
// that life's tape and fails on none; search, stepping, the replays and the page.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { mkdtempSync, rmSync } from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { Runner, readArgs } from '../run.ts'
import { type SeedTrace, events, writeTrace } from '../tape.ts'
import { type Trace, follow, isDone } from '../view.ts'
import { type Entry, type Log, type Opened, Stepper, find, fromTrace, logOf, lostOf, noCalls, pageOf, replayCallsOf, replayRun, search, show, steps } from '../debug.ts'
import { ROOT, Sim, loadModule, modulePath } from '../wasm.ts'

const module = loadModule(modulePath())
/** TEST-08's seeds, taken before any run (spec/DEBUGGER.md 8). */
const SEEDS = [1, 2, 3]
/** A digest's tape kind (SHAPES 11.10). */
const DIGEST = 17

const scratch = (t: { after: (f: () => void) => void }): string => {
  const at = mkdtempSync(path.join(os.tmpdir(), 'fero-debug-test-'))
  t.after(() => { rmSync(at, { recursive: true, force: true }) })
  return at
}

/** The seeds' traces, run once for every test in this file. */
const runs = new Map<string, { trace: SeedTrace, line: string }>()
const seedTrace = async (config: 'base' | 'methods', seed: number): Promise<{ trace: SeedTrace, line: string }> => {
  const k = `${config}-${seed}`
  const had = runs.get(k)
  if (had !== undefined) return had
  // With --keep the runner records the seed's history beside its tapes (RECORDER 2.10, R7).
  const keep = mkdtempSync(path.join(os.tmpdir(), 'fero-debug-keep-'))
  const r = new Runner(module, readArgs(['--keep', keep], {}))
  try {
    await r.load()
    const line = await r.seed(config, seed)
    const got = { trace: r.tapes.trace as SeedTrace, line }
    runs.set(k, got)
    return got
  } finally {
    r.close()
    rmSync(keep, { recursive: true, force: true })
  }
}

const opened = async (config: 'base' | 'methods', seed: number): Promise<Opened> => fromTrace(`${config}-${seed}`, new Sim(module), (await seedTrace(config, seed)).trace)

/** The log's lines that name a write's id. */
const linesOf = (log: Log, id: string): Entry[] => log.entries.filter((e) => e.id === id)

test('every write the viewer counts done is in the log once, at its position, with outcome done', async () => {
  let done = 0, client = 0
  for (const seed of SEEDS) {
    const o = await opened('base', seed)
    const log = logOf(o.tr)
    // Each line's batch is one some copy applied; no write is listed twice.
    for (const e of log.entries.slice(0, log.logged)) assert.ok(o.tr.applies.has(`${e.resource}:${e.group}/${e.index}`), `base ${seed}: ${e.n} is applied`)
    const ids = log.entries.filter((e) => e.id !== null).map((e) => e.id)
    assert.equal(new Set(ids).size, ids.length, `base ${seed}: no write twice`)
    for (const w of o.tr.writes()) {
      const path = follow(o.tr, w)
      const at = linesOf(log, w.id)
      assert.equal(at.length, 1, `base ${seed}: ${w.label} listed once`)
      if (!isDone(o.tr, path)) continue
      done++
      if (w.process !== null) client++
      const e = at[0] as Entry
      const p = path.placed[0]
      assert.ok(p !== undefined && e.n <= log.logged, `base ${seed}: ${w.label} in the log`)
      assert.equal(`${e.resource}:${e.group}/${e.index} ${e.slot}:${e.seq}`, `${p.group}/${p.index} ${p.slot}:${p.seq}`, `base ${seed}: ${w.label}'s place`)
      assert.match(e.outcome, /^done/, `base ${seed}: ${w.label}'s outcome`)
    }
  }
  // What it must show, so it cannot pass by reading nothing: client writes and own writes done.
  assert.ok(client >= 1 && done - client >= 1, `writes done over the three seeds: ${done}, ${client} of them clients'`)
})

test('a write\'s hops come by identity and cause: steps in order, and one life\'s hops by input', async () => {
  const o = await opened('base', 1)
  let checked = 0
  for (const w of o.tr.writes()) {
    const path = follow(o.tr, w)
    if (!isDone(o.tr, path)) continue
    const hs = steps(o.tr, path)
    for (let k = 1; k < hs.length; k++) {
      const a = hs[k - 1], b = hs[k]
      assert.ok(a !== undefined && b !== undefined && a.step <= b.step, `${w.label}: step ${a?.step} before ${b?.step}`)
      if (a.step !== b.step || a.at === null || b.at === null) continue
      for (const x of hs.slice(0, k)) {
        if (x.step === b.step && x.at !== null && x.at.s === b.at.s && x.at.l === b.at.l) assert.ok(x.at.n <= b.at.n, `${w.label}: step ${b.step} on server ${b.at.s} life ${b.at.l}, input ${x.at.n} before ${b.at.n}`)
      }
    }
    checked++
  }
  assert.ok(checked > 20, `writes checked: ${checked}`)
})

/** Base seed 1 with one leader life's tape cut after a digest, as a hard kill cuts it (8, row 3). */
const cutTrace = (trace: SeedTrace, tr: Trace): { cut: SeedTrace, s: number, l: number } => {
  // The life that sealed the most batches, and its seals' inputs.
  const by = new Map<string, Map<string, number>>()
  for (const bs of tr.seals.values()) {
    for (const b of bs) {
      const k = `${b.s}/${b.l}`
      if (!by.has(k)) by.set(k, new Map())
      const m = by.get(k) as Map<string, number>
      if (!m.has(b.key)) m.set(b.key, b.n)
    }
  }
  const [life, seals] = [...by].sort((a, b) => b[1].size - a[1].size || (a[0] < b[0] ? -1 : 1))[0] as [string, Map<string, number>]
  const [s, l] = life.split('/').map(Number) as [number, number]
  const ns = [...seals.values()].sort((a, b) => a - b)
  const tenth = ns[ns.length - 10] as number
  // Its tenth-last seal's input, and the digest before it: the tape is cut after that digest.
  const tape = trace[s]?.tapes[l - 1] as Uint8Array
  const evs = events(tape)
  let inputs = 0, end = -1
  for (const ev of evs) {
    if (ev.kind === DIGEST) {
      if (inputs < tenth) end = ev.bytes.byteOffset - tape.byteOffset + ev.bytes.length
      continue
    }
    inputs++
  }
  assert.ok(end > 0, 'a digest before the tenth-last seal')
  const cut = trace.map((t) => ({ ...t, tapes: [...t.tapes] })) as SeedTrace
  cut.run = trace.run
  cut.history = trace.history
  ;(cut[s] as SeedTrace[number]).tapes[l - 1] = tape.subarray(0, end)
  return { cut, s, l }
}

test('a tape cut after a digest, as a hard kill cuts it: the writes it sealed last read lost with that life\'s tape, none fails', async () => {
  const whole = await opened('base', 1)
  const { trace } = await seedTrace('base', 1)
  const { cut, s, l } = cutTrace(trace, whole.tr)
  const o = fromTrace('base-1-cut', new Sim(module), cut)
  // The cut life still replays the same: the cut is a hard kill's, not a broken tape.
  const r = replayRun(o)
  assert.equal(r.same, r.lives, r.lines.join('\n'))
  // The same log, line for line, but the outcomes and who asked.
  const a = logOf(whole.tr), b = logOf(o.tr)
  const place = (e: Entry): string => `${e.n} ${e.name}/${e.group} ${e.index}.${e.k} ${e.slot}:${e.seq} ${e.version} ${e.what} ${e.key}`
  assert.deepEqual(b.entries.slice(0, b.logged).map(place), a.entries.slice(0, a.logged).map(place))
  // The whole trace has no lost line; the cut one has, naming the cut life as its term's leader.
  let lost = 0
  for (const e of a.entries) assert.ok(e.id === null || !show(whole, a, e).some((x) => / lost with /.test(x)), `whole: ${e.n}`)
  for (const e of b.entries) {
    if (e.id === null) continue
    const lines = show(o, b, e)
    assert.ok(!lines.some((x) => /none on any tape/.test(x)), lines.join('\n'))
    if (lines.some((x) => x.includes(`judged and sealed: lost with the end of server ${s} life ${l}'s tape (it led group `))) lost++
  }
  assert.ok(lost >= 1, `writes lost with server ${s} life ${l}'s tape: ${lost}`)
  // And `list` finds them by their outcome.
  assert.ok(search(b, ['lost']).length >= 1)
  for (const e of b.entries) {
    const w = e.id === null ? undefined : b.writes.get(e.id)
    if (w !== undefined) assert.equal(lostOf(whole.tr, follow(whole.tr, w)), null)
  }
})

test('search, and the refs that name a line', async () => {
  const o = await opened('base', 1)
  const log = logOf(o.tr)
  const e = log.entries.find((x) => x.what === 'write' && x.name === 'orders') as Entry
  assert.ok(e !== undefined)
  for (const word of [e.key, `v${e.version}`, `${e.slot}:${e.seq}`, e.attempt, `${e.name}/${e.group}:${e.index}`]) assert.ok(search(log, [word]).includes(e), word)
  assert.deepEqual(search(log, ['no-such-key-anywhere']), [])
  assert.equal(find(log, `#${e.n}`), e)
  assert.equal(find(log, `${e.name}/${e.group}:${e.index}.${e.k}`), e)
  assert.equal(find(log, `${e.name}@${e.slot}:${e.seq}`), e)
  assert.throws(() => find(log, 'nonsense'), /is not a ref/)
})

test('stepping: n, n, p, /<key> and q, from a pipe as from a person', async (t) => {
  const o = await opened('base', 1)
  const log = logOf(o.tr)
  const st = new Stepper(o, log)
  const head = (out: string[] | null): string => (out?.[0] ?? '').split('  ')[0] as string
  assert.equal(head(st.here()), '#1')
  assert.equal(head(st.command('n')), '#2')
  assert.equal(head(st.command('n')), '#3')
  assert.equal(head(st.command('p')), '#2')
  const key = (log.entries[4] as Entry).key
  const want = log.entries.slice(2).find((x) => x.key.toLowerCase().includes(key.toLowerCase())) as Entry
  assert.equal(head(st.command(`/${key}`)), `#${want.n}`)
  assert.equal(st.command('q'), null)
  // The command on a kept trace, its commands on its input.
  const { trace, line } = await seedTrace('base', 1)
  const dir = scratch(t)
  const folder = writeTrace(dir, 'base', 1, line, trace)
  const r = spawnSync(process.execPath, ['--experimental-strip-types', path.join(ROOT, 'world', 'debug.ts'), folder, 'step'], { input: 'n\nn\np\nq\n', encoding: 'utf8' })
  assert.equal(r.status, 0, r.stdout + r.stderr)
  const heads = r.stdout.split('\n').filter((x) => /^#\d+ /.test(x)).map((x) => x.split('  ')[0])
  assert.deepEqual(heads, ['#1', '#2', '#3', '#2'])
})

test('replay: each life of seed 1 the same', async () => {
  const r = replayRun(await opened('base', 1))
  assert.ok(r.lives >= 3)
  assert.equal(r.same, r.lives, r.lines.join('\n'))
  for (const l of r.lines) assert.match(l, /^server \d+ life \d+: same \(\d+ inputs\)$/)
})

test('calls: each method call of methods seed 1 replays alone the same; a real run says why not', async () => {
  const o = await opened('methods', 1)
  assert.equal(noCalls(o), null)
  const calls = await replayCallsOf(o)
  assert.ok(calls.length >= 1)
  for (const c of calls) assert.equal(c.differs, null, `${c.server}/${c.life}/${c.link}:${c.ask}`)
  assert.match(noCalls({ ...o, world: null }) ?? '', /^a real run's calls are not replayed yet/)
  assert.match(noCalls(await opened('base', 1)) ?? '', /methods traces alone/)
})

test('the page: nothing from outside, and the same bytes twice', async () => {
  const o = await opened('base', 1)
  const a = pageOf(o, logOf(o.tr)), b = pageOf(o, logOf(o.tr))
  assert.equal(a, b)
  assert.ok(!a.includes('http') && !a.includes('src='))
  assert.match(a, /<input id="q"/)
})
