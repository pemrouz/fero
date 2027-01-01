// The debugger's recordings half (spec/DEBUGGER.md 8): world/debug.ts on `base` seeds 1, 2 and 3
// (TEST-08's seeds) and `methods` seed 1, in process. Every write the viewer counts done is in the
// log once, at the viewer's position; a write's hops come in the page's order; a leader life's
// tape cut after a digest, as a hard kill cuts it, marks the writes it sealed last as lost with
// that life's tape and fails on none; search, stepping, the replays and the page.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { readArgs } from '../options.ts'
import { Runner } from '../runner.ts'
import { type SeedTrace, TAPE, events, writeTrace } from '../tape.ts'
import { follow } from '../follow.ts'
import { type Trace, ZERO, whereOf } from '../trace.ts'
import { check, checkTrace, isDone, sealLost } from '../view.ts'
import { type Entry, type Log, type Opened, type Step, Stepper, find, fromTrace, logOf, lostOf, noCalls, noteOf, pageOf, replayCallsOf, replayRun, search, senderOf, show, steps } from '../debug.ts'
import { versionText } from '../../client/src/codec/version.ts'
import { worldOn } from '../../client/src/world.ts'
import { ROOT, Sim, THREADS, type Threads, loadModule, modulePath } from '../wasm.ts'

const module = loadModule(modulePath())
/** TEST-08's seeds, taken before any run (spec/DEBUGGER.md 8). */
const SEEDS = [1, 2, 3]

const scratch = (t: { after: (f: () => void) => void }): string => {
  const at = mkdtempSync(path.join(os.tmpdir(), 'fero-debug-test-'))
  t.after(() => { rmSync(at, { recursive: true, force: true }) })
  return at
}

/** The seeds' traces, run once for every test in this file. */
const runs = new Map<string, { trace: SeedTrace, line: string }>()
const seedTrace = async (config: 'base' | 'methods' | 'two', seed: number, threads: Threads = 'group'): Promise<{ trace: SeedTrace, line: string }> => {
  const k = `${config}-${seed}-${threads}`
  const had = runs.get(k)
  if (had !== undefined) return had
  // With --keep the runner records the seed's history beside its tapes (RECORDER 2.10).
  const keep = mkdtempSync(path.join(os.tmpdir(), 'fero-debug-keep-'))
  const r = new Runner(module, readArgs(['--keep', keep, '--threads', threads], {}))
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

const opened = async (config: 'base' | 'methods' | 'two', seed: number, threads: Threads = 'group'): Promise<Opened> => fromTrace(`${config}-${seed}`, new Sim(module), (await seedTrace(config, seed, threads)).trace)

/** The log's lines that name a write's id. */
const linesOf = (log: Log, id: string): Entry[] => log.entries.filter((e) => e.id === id)

for (const threads of THREADS) test(`every write the viewer counts done is in the log once, at its position, with outcome done, under ${threads}`, async () => {
  let done = 0, client = 0
  for (const seed of SEEDS) {
    const o = await opened('base', seed, threads)
    const log = logOf(o.tr)
    // Each line's batch is one some copy applied; no write is listed twice.
    for (const e of log.entries.slice(0, log.logged)) assert.ok(o.tr.applies.has(`${e.resource}:${e.group}/${e.index}`), `base ${seed}: ${e.n} is applied`)
    const ids = log.entries.filter((e) => e.id !== null).map((e) => e.id)
    assert.equal(new Set(ids).size, ids.length, `base ${seed}: no write twice`)
    // Every write the trace holds is listed: each one the viewer names, and each id a copy arrived with.
    const listed = new Set(ids)
    for (const id of o.tr.arrivals.keys()) if (id.split('/')[0] !== ZERO) assert.ok(listed.has(id), `base ${seed}: ${id} listed`)
    // Section 2's order: resources by name, then group, index and place in the batch.
    const order = (e: Entry): [string, string, number, number, number] => [e.name, e.resource, e.group ?? 0, e.index ?? 0, e.k ?? 0]
    for (let k = 1; k < log.logged; k++) {
      const a = order(log.entries[k - 1] as Entry), b = order(log.entries[k] as Entry)
      const c = a[0] < b[0] ? -1 : a[0] > b[0] ? 1 : a[1] < b[1] ? -1 : a[1] > b[1] ? 1 : a[2] - b[2] || a[3] - b[3] || a[4] - b[4]
      assert.ok(c < 0, `base ${seed}: line ${k} before line ${k + 1}`)
    }
    // A world reads one clock: no clock note shows (section 3, reasoned).
    for (const e of log.entries) assert.ok(!show(o, log, e).some((x) => x.includes('before its cause')), `base ${seed}: ${e.n}'s clock note`)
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
      assert.equal(e.outcome, 'done', `base ${seed}: ${w.label}'s outcome`)
      // The version a user reads: the placed record's, and the answer's.
      const v = path.answers[0]?.version
      assert.equal(e.version, versionText(0, p.seq), `base ${seed}: ${w.label}'s version`)
      assert.equal(v === null || v === undefined ? null : versionText(v.epoch, v.seq), e.version, `base ${seed}: ${w.label}'s answer's version`)
    }
  }
  // What it must show, so it cannot pass by reading nothing: client writes and own writes done.
  assert.ok(client >= 1 && done - client >= 1, `writes done over the three seeds: ${done}, ${client} of them clients'`)
})

for (const threads of THREADS) test(`a write's hops come by identity and cause: steps in order, and one thread's hops by input, under ${threads}`, async () => {
  const o = await opened('base', 1, threads)
  let checked = 0
  for (const w of o.tr.writes()) {
    const path = follow(o.tr, w)
    if (!isDone(o.tr, path)) continue
    const hs = steps(o.tr, path)
    // Step 1: each forward after the direct copy of its copy number. Step 4: the sealing server's
    // commit and fold first, then the other servers' by number.
    for (const [k, h] of hs.entries()) {
      const f = path.arrivals.find((x) => h.step === 1 && h.at !== null && x.via === 'member' && x.s === h.at.s && x.l === h.at.l && x.k === h.at.k && x.n === h.at.n)
      if (f === undefined) continue
      const d = hs.findIndex((x) => x.step === 1 && x.at !== null && path.arrivals.some((y) => y.via !== 'member' && y.copy === f.copy && y.s === x.at?.s && y.l === x.at.l && y.k === x.at.k && y.n === x.at.n))
      if (d >= 0) assert.ok(d < k, `${w.label}: a forward before its copy`)
    }
    const p = path.placed[0]
    const seal = p === undefined ? undefined : path.seals.find((b) => b.key === p.key)
    const servers = [...new Set(hs.filter((h) => h.step === 4 && h.at !== null).map((h) => h.at?.s))]
    if (seal !== undefined) assert.deepEqual(servers, [seal.s, ...servers.filter((x) => x !== seal.s).sort((x, y) => (x ?? 0) - (y ?? 0))], `${w.label}: the copies' order`)
    for (let k = 1; k < hs.length; k++) {
      const a = hs[k - 1], b = hs[k]
      assert.ok(a !== undefined && b !== undefined && a.step <= b.step, `${w.label}: step ${a?.step} before ${b?.step}`)
      if (a.step !== b.step || a.at === null || b.at === null) continue
      for (const x of hs.slice(0, k)) {
        if (x.step === b.step && x.at !== null && x.at.s === b.at.s && x.at.l === b.at.l && x.at.k === b.at.k) assert.ok(x.at.n <= b.at.n, `${w.label}: step ${b.step} on ${whereOf(b.at)}, input ${x.at.n} before ${b.at.n}`)
      }
    }
    checked++
  }
  assert.ok(checked > 20, `writes checked: ${checked}`)
})

/** Base seed 5 with the tape of one leader life's thread cut after a digest, as a hard kill cuts it (8, row 4). */
const cutTrace = (trace: SeedTrace, tr: Trace): { cut: SeedTrace, s: number, l: number, thread: number } => {
  // The life's thread that sealed the most batches, and its seals' inputs and terms.
  const by = new Map<string, Map<string, { n: number, term: string }>>()
  for (const bs of tr.seals.values()) {
    for (const b of bs) {
      const k = `${b.s}/${b.l}/${b.k}`
      if (!by.has(k)) by.set(k, new Map())
      const m = by.get(k) as Map<string, { n: number, term: string }>
      if (!m.has(b.key)) m.set(b.key, { n: b.n, term: `${b.group}/${b.term}` })
    }
  }
  const [life, seals] = [...by].sort((a, b) => b[1].size - a[1].size || (a[0] < b[0] ? -1 : 1))[0] as [string, Map<string, { n: number, term: string }>]
  const [s, l, thread] = life.split('/').map(Number) as [number, number, number]
  const ns = [...seals.values()].sort((a, b) => a.n - b.n)
  // Its tenth-last seal's input, or a later one, so that each term it loses seals of keeps one on the
  // tape: rule 1 finds a term's leader by such a seal (spec/DEBUGGER.md 4). The tape is cut after
  // the digest before that input.
  const keeps = (n: number): boolean => ns.every((x) => x.n < n || ns.some((y) => y.n < n && y.term === x.term))
  const tenth = (ns.slice(-10).find((x) => keeps(x.n)) as { n: number }).n
  const tape = trace[s]?.tapes[l - 1]?.[thread] as Uint8Array
  const evs = events(tape)
  let inputs = 0, end = -1
  for (const ev of evs) {
    if (ev.kind === TAPE.digest) {
      if (inputs < tenth) end = ev.bytes.byteOffset - tape.byteOffset + ev.bytes.length
      continue
    }
    inputs++
  }
  assert.ok(end > 0, 'a digest before the tenth-last seal')
  const cut = trace.map((t) => ({ ...t, tapes: [...t.tapes] })) as SeedTrace
  cut.run = trace.run
  cut.history = trace.history
  ;(cut[s] as SeedTrace[number]).tapes[l - 1] = (trace[s]?.tapes[l - 1] as Uint8Array[]).map((x, k) => (k === thread ? tape.subarray(0, end) : x))
  return { cut, s, l, thread }
}

for (const threads of THREADS) test(`a tape cut after a digest, as a hard kill cuts it: the writes it sealed last read lost with that thread's tape, none fails, under ${threads}`, async () => {
  // A seed that tells the story under each setting: its cut tape still holds a seal of each term
  // it leads, and a write whose seal the cut lost was answered on another tape.
  const seed = { one: 2, group: 3, shared2: 5, shared3: 2, shared4: 3 }[threads]
  const whole = await opened('base', seed, threads)
  const { trace } = await seedTrace('base', seed, threads)
  const { cut, s, l, thread } = cutTrace(trace, whole.tr)
  const o = fromTrace(`base-${seed}-cut`, new Sim(module), cut)
  // The cut tape still replays the same: the cut is a hard kill's, not a broken tape. But a world's
  // tapes lose no end, so with several threads the life's line view is red: a call's part is gone
  // (spec/SHELL.md 2.15).
  const r = replayRun(o)
  if (threads === 'one') assert.equal(r.same, r.lives, r.lines.join('\n'))
  else {
    assert.equal(r.same, r.lives - 1, r.lines.join('\n'))
    assert.match(r.lines.find((x) => !x.includes(': same (')) ?? '', new RegExp(`^server ${s} life ${l}: life ${l}: .*thread ${thread}\\b`))
    assert.equal(o.tr.gaps.length, 1, o.tr.gaps.join('\n'))
  }
  // The same log, line for line, but the outcomes and who asked.
  const a = logOf(whole.tr), b = logOf(o.tr)
  const place = (e: Entry): string => `${e.n} ${e.name}/${e.group} ${e.index}.${e.k} ${e.slot}:${e.seq} ${e.version} ${e.what} ${e.key}`
  assert.deepEqual(b.entries.slice(0, b.logged).map(place), a.entries.slice(0, a.logged).map(place))
  // The whole trace has no lost line; the cut one has, naming the cut life as its term's leader.
  let lost = 0
  const at = whereOf({ s, l, k: thread })
  for (const e of a.entries) assert.ok(e.id === null || !show(whole, a, e).some((x) => / lost with /.test(x)), `whole: ${e.n}`)
  for (const e of b.entries) {
    if (e.id === null) continue
    const lines = show(o, b, e)
    assert.ok(!lines.some((x) => /none on any tape/.test(x)), lines.join('\n'))
    if (lines.some((x) => x.includes(`judged and sealed: lost with the end of ${at}'s tape (it led group `))) lost++
  }
  assert.ok(lost >= 1, `writes lost with ${at}'s tape: ${lost}`)
  // And `list` finds them by their outcome.
  assert.ok(search(b, ['lost']).length >= 1)
  // A world's tapes lose nothing, so the viewer's check takes no lost end there: a write the cut
  // lost the seal of, but answered on another tape, is red by its seal (spec/DEBUGGER.md 4).
  const answered = [...b.writes.values()].map((w) => follow(o.tr, w)).filter((p) => isDone(o.tr, p) && p.answers.length === 1 && sealLost(o.tr, p) !== null)
  assert.ok(answered.length >= 1, 'a write whose seal the cut lost, answered on another tape')
  for (const p of answered) assert.match(check(o.tr, p) ?? 'green', /: its ask: no batch proposed holds it$/)
  assert.notEqual(checkTrace(o.tr).red, null)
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
  // Each form names only its own lines: no key on this seed holds a colon or a version's text.
  assert.ok(!log.entries.some((x) => x.key.includes(':')))
  assert.deepEqual(search(log, [`${e.slot}:${e.seq}`]), log.entries.filter((x) => x.slot === e.slot && x.seq === e.seq))
  assert.deepEqual(search(log, [`v${e.version}`]), log.entries.filter((x) => x.version === e.version))
  assert.deepEqual(search(log, [e.attempt]), log.entries.filter((x) => x.attempt === e.attempt || x.key.includes(e.attempt)))
  assert.deepEqual(search(log, [e.key, `v${e.version}`]), log.entries.filter((x) => x.key.includes(e.key) && x.version === e.version))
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
  // From the last line, a search wraps to the top.
  st.at = log.entries.length - 1
  const top = (log.entries[0] as Entry).key
  assert.equal(head(st.command(`/${top}`)), `#${(log.entries.find((x) => x.key.toLowerCase().includes(top.toLowerCase())) as Entry).n}`)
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

for (const threads of THREADS) test(`a write sealed on no tape that no life is known to have led names the thread of each copy with no answer, under ${threads}`, async () => {
  const { tr } = await opened('base', 1, threads)
  // A copy on a group's thread; its batch's seal taken away, with a later seal of its group on the same tape, so rule 1 names none.
  const p = tr.writes().map((w) => follow(tr, w)).find((x) => isDone(tr, x) && x.arrivals.some((a) => threads === 'one' || a.k > 0) && x.seals.length === 1 && sealLost(tr, { ...x, seals: [] }) === null)
  assert.ok(p !== undefined, 'such a write')
  const a = p.arrivals.find((x) => threads === 'one' || x.k > 0) as (typeof p.arrivals)[number]
  const quiet = { ...a, ask: 2 ** 39 }
  assert.deepEqual(tr.answersTo(quiet), [])
  assert.deepEqual(lostOf(tr, { ...p, seals: [], arrivals: [quiet] }), { lives: [{ s: a.s, l: a.l, k: a.k }], why: 'it took a copy and its tape ends with no answer to it' })
})

test('replay of a real run\'s folder: a life with a thread that has no view is named by that thread', async (t) => {
  const folder = scratch(t)
  mkdirSync(path.join(folder, 's0'))
  const { trace } = await seedTrace('base', 1)
  const put = (file: string, x: Uint8Array | string): void => writeFileSync(path.join(folder, 's0', file), x)
  for (const l of [1, 2, 3]) for (const [k, tape] of ((trace[0] as SeedTrace[number]).tapes[0] as Uint8Array[]).slice(0, 3).entries()) put(`${l}-${k}.tape`, tape)
  put('1-2.gap', 'differs at input 7 by its effects\n')
  put('2-0.gap', 'differs at input 9 by its effects\n')
  for (const l of [1, 2, 3]) put(`${l}.threads`, 'group')
  const r = replayRun({ ...await opened('base', 1), folder, world: null })
  assert.deepEqual([r.lives, r.same], [3, 1])
  assert.deepEqual(r.lines.slice(0, 2), ['server 0 life 1: thread 2: differs at input 7 by its effects', 'server 0 life 2: differs at input 9 by its effects'])
  assert.match(r.lines[2] as string, /^server 0 life 3: same \(\d+ inputs on 3 threads, replayed by io's example trace\)$/)
})

for (const threads of THREADS) test(`replay: each life of seed 1 the same; a digest changed on one tape differs there, and the command fails, under ${threads}`, async (t) => {
  const r = replayRun(await opened('base', 1, threads))
  assert.ok(r.lives >= 3)
  assert.equal(r.same, r.lives, r.lines.join('\n'))
  for (const l of r.lines) assert.match(l, threads === 'one' ? /^server \d+ life \d+: same \(\d+ inputs\)$/ : /^server \d+ life \d+: same \(\d+ inputs(?: on \d+ threads)?\)$/)
  // One byte of the last digest of server 0 life 1's last thread changed: that life differs by its effects, the rest are the same.
  const { trace, line } = await seedTrace('base', 1, threads)
  const bad = trace.map((x) => ({ ...x, tapes: [...x.tapes] })) as SeedTrace
  bad.run = trace.run
  bad.history = trace.history
  const tapes = (trace[0] as SeedTrace[number]).tapes[0] as Uint8Array[]
  const tape = tapes.at(-1) as Uint8Array
  const last = events(tape).filter((ev) => ev.kind === TAPE.digest).pop()
  assert.ok(last !== undefined)
  const copy = tape.slice()
  const at = last.bytes.byteOffset - tape.byteOffset + last.bytes.length - 1
  copy[at] = (copy[at] as number) ^ 1
  ;(bad[0] as SeedTrace[number]).tapes[0] = [...tapes.slice(0, -1), copy]
  const q = replayRun(fromTrace('base-1-bad', new Sim(module), bad))
  assert.equal(q.same, q.lives - 1, q.lines.join('\n'))
  assert.match(q.lines[0] as string, threads === 'one' ? /^server 0 life 1: life 1: differs at input \d+ .*its effects$/ : new RegExp(`^server 0 life 1: life 1 thread ${tapes.length - 1}: differs at input \\d+ .*its effects$`))
  const folder = writeTrace(scratch(t), 'base', 1, line, bad)
  const c = spawnSync(process.execPath, ['--experimental-strip-types', path.join(ROOT, 'world', 'debug.ts'), folder, 'replay'], { encoding: 'utf8' })
  assert.equal(c.status, 1, c.stdout + c.stderr)
  assert.match(c.stdout, new RegExp(`^FAIL debug replay: 1 of ${q.lives} lives differ$`, 'm'))
})

test('calls: each method call of methods seed 1 replays alone the same; a real run says why not', async () => {
  const o = await opened('methods', 1)
  assert.equal(noCalls(o), null)
  const calls = await replayCallsOf(o)
  assert.ok(calls.length >= 1)
  for (const c of calls) assert.equal(c.differs, null, `${c.server}/${c.life}/${c.link}:${c.ask}`)
  // The replay's own world is taken away at its end, so a world can run after it in the same process.
  assert.equal(worldOn(), false)
  assert.match(noCalls({ ...o, world: null }) ?? '', /^a real run's calls are not replayed yet/)
  // The command on a real run's folder says so and ends 2.
  const real = mkdtempSync(path.join(os.tmpdir(), 'fero-debug-real-'))
  try {
    mkdirSync(path.join(real, 's0'))
    const c = spawnSync(process.execPath, ['--experimental-strip-types', path.join(ROOT, 'world', 'debug.ts'), real, 'calls'], { encoding: 'utf8' })
    assert.equal(c.status, 2, c.stdout + c.stderr)
    assert.match(c.stdout, /^debug: a real run's calls are not replayed yet/m)
  } finally {
    rmSync(real, { recursive: true, force: true })
  }
  assert.match(noCalls(await opened('base', 1)) ?? '', /methods and checked traces alone/)
})

test('the page: nothing from outside, and the same bytes twice', async () => {
  const o = await opened('base', 1)
  const a = pageOf(o, logOf(o.tr)), b = pageOf(o, logOf(o.tr))
  assert.equal(a, b)
  assert.ok(!a.includes('http') && !a.includes('src='))
  assert.match(a, /<input id="q"/)
  // Every text is escaped: a folder's name with markup in it reads as text.
  const c = pageOf({ ...o, folder: '<x y="1">&' }, logOf(o.tr))
  assert.ok(c.includes('&lt;x y=&quot;1&quot;&gt;&amp;') && !c.includes('<x y='))
})

test('the clock note: a hop whose clock reads before its cause\'s on another server says so, by how much', () => {
  const h = (t: number, cause: number): Step => ({ step: 4, at: null, t, who: 'server 0 life 1', what: 'folded', pos: '-', cause: { s: 2, t: cause } })
  assert.equal(noteOf(h(922, 925)), '  (this clock reads 3 ms before its cause\'s on server 2)')
  assert.equal(noteOf(h(925, 925)), '')
  assert.equal(noteOf(h(926, 925)), '')
  assert.equal(noteOf({ step: 4, at: null, t: 1, who: '-', what: '-', pos: '-' }), '')
})

for (const threads of THREADS) test(`a forward's cause is the copy on its link's other end, when several writers share one identity, under ${threads}`, async () => {
  // `two` runs a second deriver under the same name, so each record's write has a copy on two
  // servers with the same copy number (spec/DEBUGGER.md 3, step 1). Seeds 1 and 3 were picked
  // because pairing by copy number alone puts some forwards under the other server's copy.
  let forwards = 0
  for (const seed of [1, 3]) {
    // Client 1's two scripted frames in another form (a float of 2.0, a NaN; `scripted.ts`): the server
    // reads each in its legal form and may forward it, and the client's strict reader reads no copy of
    // it, so its forward has no copy to come from. Each has a stream of its own; no other write may.
    const o = await opened('two', seed, threads)
    const log = logOf(o.tr)
    for (const e of log.entries) {
      if (e.id === null) continue
      const w = log.writes.get(e.id)
      if (w === undefined) continue
      const p = follow(o.tr, w)
      const hs = steps(o.tr, p)
      if (p.arrivals.length > 0 && p.arrivals.every((a) => a.via === 'member')) {
        assert.match(e.id, /\/00000100000000(14|15)\//, `two ${seed} #${e.n}: forwarded with no copy of it read`)
        continue
      }
      for (const [i, h] of hs.entries()) {
        assert.equal(noteOf(h), '', `two ${seed} #${e.n}: one clock, no note: ${h.what}`)
        if (!h.what.startsWith('the ask is forwarded')) continue
        forwards++
        assert.ok(h.cause !== undefined, `two ${seed} #${e.n}: a forward with no sender: ${h.what}`)
        assert.notEqual(h.cause.s, h.at?.s, `two ${seed} #${e.n}: a forward's sender is another server`)
        // Listed after its sender's direct copy, with nothing but direct copies and forwards before it.
        const before = hs.slice(0, i)
        assert.ok(before.some((x) => x.at?.s === h.cause?.s && x.t === h.cause?.t && !x.what.startsWith('the ask is forwarded')), `two ${seed} #${e.n}: after its sender's copy`)
      }
      // The sender is the kernel thread the forward's ask number carries, and no other.
      for (const f of p.arrivals.filter((x) => x.via === 'member')) {
        assert.equal(senderOf(o.tr, p, f)?.k, Math.floor(f.ask / 2 ** 40), `two ${seed} #${e.n}: its sender's thread`)
        assert.equal(senderOf(o.tr, p, { ...f, ask: f.ask + 2 ** 40 }), null, `two ${seed} #${e.n}: no copy on another thread`)
      }
    }
  }
  assert.ok(forwards > 100, `two: ${forwards} forwards`)
})

