// TEST-08's test (spec/RECORDER.md 2.10, as built at R7): world/view.ts. On `base` seeds 1, 2
// and 3, every write answered `done`, a client's or a server's own, is found once and in time
// order: its input, its ask in one sealed batch, its record at one position on every copy and in
// every DELTA, and its answer at that position; and every write the runner saw told done is one
// the viewer checked. What the seeds must show is counted, so the test cannot pass by reading
// nothing. The check's rows: each fault planted in what the viewer found
// is red by its name, RP10's join by the ask number alone among them. Hop 9 on `derive` seed 1;
// the lines, the page and the command.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { mkdtempSync, readFileSync, rmSync } from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { Runner, readArgs } from '../run.ts'
import { type SeedTrace, writeTrace } from '../tape.ts'
import { type Counts, type Hop, type Path, Trace, check, checkTrace, follow, hops, isDone, page, pick, text, worldSource } from '../view.ts'
import { ROOT, Sim, loadModule, modulePath } from '../wasm.ts'
import { versionText } from '../../client/src/codec/version.ts'

const wasm = modulePath()
const module = loadModule(wasm)
/** TEST-08's seeds: the first three of gate 16, taken before any run (2.10, R7's picks). */
const SEEDS = [1, 2, 3]

/** A fresh folder of the system's temporary folder, removed after the test. */
const scratch = (t: { after: (f: () => void) => void }): string => {
  const at = mkdtempSync(path.join(os.tmpdir(), 'fero-view-test-'))
  t.after(() => { rmSync(at, { recursive: true, force: true }) })
  return at
}

/** Runs one seed with its history kept beside its tapes, and reads it as the viewer does; gives its line too. */
const seedTrace = async (r: Runner, sim: Sim, config: 'base' | 'derive' | 'disk', seed: number): Promise<{ tr: Trace, line: string, trace: SeedTrace }> => {
  const line = await r.seed(config, seed)
  const trace = r.tapes.trace as SeedTrace
  return { tr: new Trace(`${config}-${seed}`, worldSource(sim, `${config}-${seed}`, trace)), line, trace }
}

test('TEST-08: every write answered done on base seeds 1 to 3 is found once and in time order', async (t) => {
  const r = new Runner(module, readArgs(['--keep', scratch(t), '--threads', 'one'], {}))
  const sim = new Sim(module)
  const sum: Counts = { done: 0, own: 0, lease: 0, forwards: 0, shared: 0, delta: 0, lost: 0 }
  try {
    await r.load()
    for (const seed of SEEDS) {
      const done0 = r.counts.tally.done, own0 = r.counts.ownDone
      const { tr } = await seedTrace(r, sim, 'base', seed)
      const c = checkTrace(tr)
      assert.equal(c.red, null, `base seed ${seed}`)
      // Every write the runner saw told done is one the viewer found and checked (changed in the
      // build, stricter: an own write forwarded to a server read before its own was missed).
      assert.equal(c.counts.done - c.counts.own, r.counts.tally.done - done0, `base seed ${seed}: client writes done`)
      // The runner counts its apps' own writes; a life's lease writes, since the server's S5b, are
      // own writes the viewer follows too, counted apart.
      assert.equal(c.counts.own - c.counts.lease, r.counts.ownDone - own0, `base seed ${seed}: own writes done`)
      for (const k of Object.keys(sum) as (keyof Counts)[]) sum[k] += c.counts[k]
    }
  } finally {
    r.close()
  }
  // What the seeds must show (R7's picks), each at 1 or more.
  assert.ok(sum.done - sum.own > 0, `client writes done: ${JSON.stringify(sum)}`)
  // A world's check never passes a write by a lost tape end (spec/DEBUGGER.md 4).
  assert.equal(sum.lost, 0)
  assert.ok(sum.own - sum.lease > 0, 'own writes done')
  assert.ok(sum.lease > 0, 'a lease\'s write done (S5b)')
  assert.ok(sum.forwards > 0, 'a forward')
  assert.ok(sum.shared > 0, 'an ask number another link of the same server life carried (RP10\'s ground)')
  assert.ok(sum.delta > 0, 'a write in another client\'s DELTA')
})

// Under `Inside` (spec/SHELL.md 5.1, as built at H4c), on `disk`: no tape holds a Raft fact, so the
// appended, commit and apply hops come from the replay's sent view, and the check holds the same.
test('TEST-08 under Inside: every write answered done on disk seeds 1 to 3 is found once and in time order', async (t) => {
  const r = new Runner(module, readArgs(['--keep', scratch(t), '--threads', 'one'], {}))
  const sim = new Sim(module)
  let done = 0, appended = 0, commits = 0
  try {
    await r.load()
    for (const seed of SEEDS) {
      const done0 = r.counts.tally.done
      const { tr } = await seedTrace(r, sim, 'disk', seed)
      assert.deepEqual(tr.gaps, [], `disk seed ${seed}: every life replays`)
      const c = checkTrace(tr)
      assert.equal(c.red, null, `disk seed ${seed}`)
      assert.equal(c.counts.done - c.counts.own, r.counts.tally.done - done0, `disk seed ${seed}: client writes done`)
      done += c.counts.done
      appended += tr.appended.length
      commits += tr.commits.length
    }
  } finally {
    r.close()
  }
  assert.ok(done > 0 && appended > 0 && commits > 0, `done ${done}, appended ${appended}, commits ${commits}`)
})

test('the check\'s rows: each fault planted in what the viewer found is red by its name', async (t) => {
  const r = new Runner(module, readArgs(['--keep', scratch(t), '--threads', 'one'], {}))
  const sim = new Sim(module)
  let tr: Trace
  try {
    await r.load()
    tr = (await seedTrace(r, sim, 'base', 1)).tr
  } finally {
    r.close()
  }
  // A client write answered done whose latest copy's ask number another link of its life carried.
  const paths = tr.writes().map((w) => follow(tr, w)).filter((p) => isDone(tr, p))
  const p = paths.find((x) => x.w.process !== null && x.latest !== null && tr.answers.filter((a) => a.s === x.latest?.s && a.ask === x.latest.ask).length > 1) as Path
  assert.ok(p !== undefined, 'such a write')
  assert.equal(check(tr, p), null)
  const latest = p.latest as NonNullable<Path['latest']>
  const answer = p.answers[0] as Path['answers'][number]
  const placed = p.placed[0] as Path['placed'][number]
  const seal = p.seals.find((b) => b.key === placed.key) as Path['seals'][number]
  // The seal after the answer, with what follows the seal moved too, so no earlier check fires.
  const shifted = (x: Path, sl: Path['seals'][number], an: Path['answers'][number]): Path => {
    const d = an.t - sl.t + 1
    return { ...x, seals: x.seals.map((b) => (b.key === sl.key ? { ...b, t: b.t + d } : b)), appended: x.appended === null ? null : { ...x.appended, t: x.appended.t + d }, applies: x.applies.map((b) => ({ ...b, t: b.t + d })) }
  }
  // A write another client's DELTA held and its callback followed.
  const other = paths.find((x) => x.second.some((y) => y.hit !== null && !y.picture && y.callback !== null)) as Path
  assert.ok(other !== undefined, 'a write with a DELTA and a callback')
  assert.equal(check(tr, other), null)
  const calledBack: Path = { ...other, second: other.second.map((y) => (y.hit === null || y.callback === null ? y : { ...y, callback: { ...y.callback, at: y.hit.t - 1 } })) }
  const rows: [string, Path, RegExp][] = [
    // RP10's row: the answer joined by the ask number alone, on the copy's server.
    ['RP10', { ...p, answers: tr.answers.filter((a) => a.s === latest.s && a.ask === latest.ask) }, /: its answer: \d+ found to ask \d+ on link \d+ of server \d life \d+$/],
    ['no answer', { ...p, answers: [] }, /: its answer: 0 found/],
    ['another version', { ...p, answers: [{ ...answer, version: { epoch: 0, seq: placed.seq + 1 } }] }, /: its answer: version 0\.\d+, not its record's 0\.\d+ \(\d+:\d+\)$/],
    ['not done', { ...p, answers: [{ ...answer, code: 50 }] }, /: its answer: code 50, not done$/],
    ['its input twice', { ...p, arrivals: [...p.arrivals, { ...latest }] }, /: its input: its latest copy, \d+, arrived 2 times$/],
    ['no seal', { ...p, seals: [] }, /: its ask: no batch proposed holds it$/],
    ['two committed seals', { ...p, seals: [...p.seals, { ...seal }] }, /: its ask: 2 of its sealed batches are the one committed$/],
    ['two records', { ...p, placed: [...p.placed, { ...placed, index: placed.index + 1 }] }, /: its record: 2 committed, at /],
    ['other bytes on a copy', { ...p, applies: [...p.applies, { ...(p.applies[0] as Path['applies'][number]), key: 'other' }] }, /: its record: index \d+ of group \S+ holds other bytes on another copy$/],
    ['a DELTA at another place', { ...p, carried: [{ ...latest, link: 9, sub: 0, slot: placed.slot, epoch: placed.epoch, seq: placed.seq + 1, resource: placed.resource }] }, /: its record: a DELTA on server \d life \d+ link 9 carries it at \d+:\d+ epoch 0, not \d+:\d+ epoch 0$/],
    ['the history line before its answer', { ...p, w: { ...p.w, told: { ...(p.w.told as NonNullable<Path['w']['told']>), at: answer.t - 1 } } }, /: out of time order: its answer before its history line \(\d+ ms after \d+ ms\)$/],
    ['the history line at another version', { ...p, w: { ...p.w, told: { ...(p.w.told as NonNullable<Path['w']['told']>), version: versionText(0, placed.seq + 1) } } }, /: its history line: version 0\.\d+, not its record's 0\.\d+ \(\d+:\d+\)$/],
    ['a seal after its leader\'s appended', { ...p, seals: p.seals.map((b) => (b.key === placed.key ? { ...b, t: b.t + 1000 } : b)) }, /: out of time order: its seal before the leader's appended \(\d+ ms after \d+ ms\)$/],
    // Whole positions: only an epoch changes, the sequence is the record's.
    ['another epoch in the answer', { ...p, answers: [{ ...answer, version: { epoch: 1, seq: placed.seq } }] }, /: its answer: version 1\.\d+, not its record's 0\.\d+ \(\d+:\d+\)$/],
    ['another epoch in the history line', { ...p, w: { ...p.w, told: { ...(p.w.told as NonNullable<Path['w']['told']>), version: versionText(1, placed.seq) } } }, /: its history line: version 1\.\d+, not its record's 0\.\d+ \(\d+:\d+\)$/],
    ['another epoch in a DELTA', { ...p, carried: [{ ...latest, link: 9, sub: 0, slot: placed.slot, epoch: placed.epoch + 1, seq: placed.seq, resource: placed.resource }] }, /: its record: a DELTA on server \d life \d+ link 9 carries it at \d+:\d+ epoch 1, not \d+:\d+ epoch 0$/],
    // Each time-order check, planted wrong on a path the viewer found.
    ['the call after its first arrival', { ...p, w: { ...p.w, invoked: (p.arrivals[0] as Path['arrivals'][number]).t + 1 } }, /: out of time order: the call before its first arrival \(\d+ ms after \d+ ms\)$/],
    ['no copy before the seal', { ...p, arrivals: p.arrivals.map((a) => (a.s === seal.s && a.l === seal.l ? { ...a, n: seal.n + 1 } : a)) }, /: out of time order: no copy arrived on server \d life \d+ before its seal$/],
    ['the seal after a copy\'s apply', { ...p, applies: p.applies.map((x) => ({ ...x, t: seal.t - 1 })) }, /: out of time order: its seal before server \d's apply \(\d+ ms after -?\d+ ms\)$/],
    ['the latest copy after its answer', { ...p, latest: { ...latest, t: answer.t + 1 } }, /: out of time order: its latest copy before its answer \(\d+ ms after \d+ ms\)$/],
    ['the seal after its answer', shifted(p, seal, answer), /: out of time order: its seal before its answer \(\d+ ms after \d+ ms\)$/],
    ['a DELTA before its server\'s apply', { ...p, carried: [{ ...latest, s: (p.applies[0] as Path['applies'][number]).s, l: (p.applies[0] as Path['applies'][number]).l, n: 0, link: 9, sub: 0, slot: placed.slot, epoch: placed.epoch, seq: placed.seq, resource: placed.resource }] }, /: out of time order: a DELTA on server \d life \d+ before that life applied it$/],
    ['a callback before its DELTA', calledBack, /: out of time order: client \d's DELTA before its callback \(\d+ ms after -?\d+ ms\)$/],
    ['no appended fact', { ...p, appended: null }, /: on the leader's disk: no appended fact for its index on the sealing server$/],
  ]
  for (const [name, planted, want] of rows) assert.match(check(tr, planted) ?? 'green', want, name)
  // No quiet skip: a viewer that finds no SUB for a DELTA is red, whatever the writes say.
  assert.equal(checkTrace(tr).red, null)
  assert.ok(tr.heard.length > 0, 'DELTAs were sent')
  const subs = tr.subs.splice(0)
  assert.match(checkTrace(tr).red ?? 'green', /^view base-1: its DELTA's SUB: a (DELTA|SNAP) on server \d life \d+ link \d+ to sub \d+ has no SUB before it on that link$/, 'no SUB found')
  tr.subs.push(...subs)
  // The trace's own count: a client write its history shows done that the viewer does not follow is red.
  assert.equal(checkTrace(tr).red, null)
  const lines = tr.lines as NonNullable<Trace['lines']>
  const gone = lines.findIndex((x) => x.type === 'invoke' && x.process === p.w.process && x.number === p.w.number && x.slot === p.w.slot)
  assert.ok(gone >= 0, 'the write\'s invoke line')
  const [dropped] = lines.splice(gone, 1)
  assert.match(checkTrace(tr).red ?? 'green', /^view base-1: its history count: \d+ client writes answered done in the history, \d+ followed$/, 'a done write not followed')
  lines.splice(gone, 0, dropped as NonNullable<typeof dropped>)
  assert.equal(checkTrace(tr).red, null)
})

test('hop 9 on derive seed 1: the deriver\'s take, its marked write, that write\'s record and its answer', async (t) => {
  const r = new Runner(module, readArgs(['--keep', scratch(t), '--threads', 'one'], {}))
  const sim = new Sim(module)
  let tr: Trace
  try {
    await r.load()
    tr = (await seedTrace(r, sim, 'derive', 1)).tr
  } finally {
    r.close()
  }
  assert.equal(checkTrace(tr).red, null)
  const found = (h: Hop[], what: RegExp): boolean => h.some((x) => x.t !== null && what.test(x.what))
  let whole = 0
  for (const w of tr.writes()) {
    const p = follow(tr, w)
    if (!isDone(tr, p) || !w.label.includes(' orders/')) continue
    const h = p.deriver as Hop[]
    if (found(h, /^the deriver takes its batch/) && found(h, /^its marked write goes down/) && found(h, /^its record in totals, /) && found(h, /^its answer: done/)) whole++
  }
  assert.ok(whole > 0, 'an orders write with every part of hop 9')
  const totals = tr.writes().map((w) => follow(tr, w)).find((x) => isDone(tr, x) && x.w.label.includes(' totals/'))
  assert.ok(totals !== undefined, 'a totals write done')
  assert.deepEqual(totals.deriver, ['the write is to totals, not the deriver\'s source'])
})

test('the lines, the page, --write and the command', async (t) => {
  const dir = scratch(t)
  const r = new Runner(module, readArgs(['--keep', dir, '--threads', 'one'], {}))
  const sim = new Sim(module)
  let tr: Trace, line: string, trace: SeedTrace
  try {
    await r.load()
    ;({ tr, line, trace } = await seedTrace(r, sim, 'base', 2))
  } finally {
    r.close()
  }
  // The default: the first client write the history answers done.
  const w = pick(tr, null)
  assert.match(w.label, /^client \d's write \d+, (write|cas) (orders|totals)\/p\d+ = /)
  assert.equal(w.told?.type, 'ok')
  assert.match(pick(tr, '3:2').label, /^client 3's write 2, /)
  assert.match(pick(tr, 's0:1').label, /^server 0's own write 1, to (orders|totals|#sessions)$/)
  assert.throws(() => pick(tr, 'x'), /--write is /)
  assert.throws(() => pick(tr, '3:9999'), /client 3 has no write 9999/)
  const lines = text(tr, follow(tr, w))
  assert.match(lines[0] as string, /^view base-2: config base seed 2$/)
  assert.ok(lines.some((l) => / the call \(its invoke line\)  -$/.test(l)))
  assert.ok(lines.some((l) => /judged and sealed in a batch of group \d, committed at index \d+  \d+:\d+$/.test(l)))
  assert.ok(lines.some((l) => /the answer: an ANSWER on link \d+ to ask \d+, code 0  \d+:\d+$/.test(l)))
  assert.ok(lines.some((l) => /  no deriver: base runs none  -$/.test(l)))
  assert.equal(hops(tr, follow(tr, w)).length, lines.length - 2)
  const html = page(['a <b> & "c"'])
  assert.match(html, /^<!DOCTYPE html>\n/)
  assert.ok(html.includes('a &lt;b&gt; &amp; &quot;c&quot;') && !/<script|src=|href=/.test(html))
  // The command, on the trace as `--keep` writes it.
  const at = writeTrace(dir, 'base', 2, line, trace)
  const run = (args: string[]): { code: number | null, out: string } => {
    const x = spawnSync(process.execPath, [path.join(ROOT, 'world', 'view.ts'), ...args], { encoding: 'utf8', env: { ...process.env, FERO_WASM: wasm } })
    return { code: x.status, out: x.stdout + x.stderr }
  }
  let c = run(['--check', at])
  assert.equal(c.code, 0, c.out)
  assert.match(c.out, /^ok view: 1 traces, \d+ writes$/m)
  const file = path.join(dir, 'view.html')
  c = run([at, '--write', '3:1', '--html', file])
  assert.equal(c.code, 0, c.out)
  assert.match(c.out, /^the write: client 3's write 1, /m)
  assert.ok(readFileSync(file, 'utf8').includes('the write: client 3\'s write 1, '))
})
