// Reading the past, the client's half (spec/PAST.md, test P3): `past(pos, { to })` against a log kept
// here and served as `flow`'s reader would: its first `SNAP`s, its feed from the lens's whole value
// on, its end. Seeded runs hold each past's value, walk and steps against a plain fold of the log
// and beside `changes()` from the same place to the same end; then each position and refusal, a
// room's view kept, a link lost on the way, and a server behind what the client has seen.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { type SlotAt } from '../src/codec/cursor.ts'
import { END_CODE, EXPIRED } from '../src/codec/code.ts'
import { type LogRecord } from '../src/codec/record.ts'
import { versionText } from '../src/codec/version.ts'
import { LOG_READ, type Start } from '../src/codec/flow.ts'
import { slotOfText } from '../src/codec/slot.ts'
import { cursorText } from '../src/positions.ts'
import { AGAIN_MS } from '../src/net.ts'
import { FeroError } from '../src/error.ts'
import { switchAllOn, switchOff } from '../src/rule.ts'
import { EPOCH_MS, Script, draws, keyIn, opened, rejection, settle, settled, throwsCode, type Any, type ServerSub } from './script.ts'

const K = keyIn(0)
const NONE = new Uint8Array(0)

// ---- A log of one partition, and its server ----

/** One write: a value set or a remove, on a row or below it. */
interface Did { readonly rows: readonly string[], readonly path: readonly string[], readonly value: unknown }
/** One commit: its records, each with its sequence, its time, and the rows after it. */
interface Made { readonly recs: readonly (Did & { seq: number })[], readonly time: number, readonly after: ReadonlyMap<string, unknown> }

const nameOf = (rows: readonly string[]): string => rows.join('/')
/** `v` with `value` at `path`, a new object at each step. */
const withAt = (v: Any, path: readonly string[], value: unknown): unknown => {
  const [p, ...rest] = path
  if (p === undefined) return value
  const out = { ...v }
  const now = withAt(out[p], rest, value)
  if (now === undefined) delete out[p]
  else out[p] = now
  return out
}
const leaf = (v: unknown, path: readonly string[]): unknown => path.reduce<Any>((x, p) => x?.[p], v)

class Log {
  readonly made: Made[] = []
  readonly slot: number
  /** The sub's first commits are gone: none is fed, and a read that needs one ends `expired`. */
  cut = 0

  constructor(slot: number) { this.slot = slot }

  get seq(): number { return this.made.at(-1)?.recs.at(-1)?.seq ?? 0 }

  /** One commit. */
  add(...did: Did[]): number {
    const after = new Map(this.made.at(-1)?.after)
    const first = this.seq + 1
    for (const d of did) {
      const now = withAt(after.get(nameOf(d.rows)), d.path, d.value)
      if (now === undefined) after.delete(nameOf(d.rows))
      else after.set(nameOf(d.rows), now)
    }
    this.made.push({ recs: did.map((d, i) => ({ ...d, seq: first + i })), time: EPOCH_MS + 10 * (this.made.length + 1), after })
    return this.seq
  }

  /** The sequence right before the commit `i`. */
  before(i: number): number { return this.made[i - 1]?.recs.at(-1)?.seq ?? 0 }
  /** The commit that holds `seq`. */
  of(seq: number): number { return this.made.findIndex((m) => m.recs.some((r) => r.seq === seq)) }
  /** The first commit with a record past `seq`. */
  past(seq: number): number { const i = this.made.findIndex((m) => m.recs.some((r) => r.seq > seq)); return i < 0 ? this.made.length : i }

  /** The lens's value after the first `n` commits: a room's as its rows by key, undefined with none. */
  value(rows: readonly string[], path: readonly string[], n: number, grouped: boolean): unknown {
    const after = this.made[n - 1]?.after
    if (!grouped || rows.length === 2) return leaf(after?.get(nameOf(rows)), path)
    return after === undefined || after.size === 0 ? undefined : Object.fromEntries([...after].map(([name, v]) => [name.slice(name.indexOf('/') + 1), v]))
  }
}

const place = (slot: number, seq: number): SlotAt => ({ slot, at: { epoch: 0, seq } })

/** A record of the log as its bytes say it. */
const wire = (r: Did & { seq: number }): LogRecord => ({
  seq: r.seq, more: NONE, tail: NONE,
  body: { kind: 'change', numbers: { stream: 1n, number: r.seq, floor: 0 }, change: { type: r.value === undefined ? 'remove' : 'update', rows: [...r.rows], path: [...r.path], at: null, value: r.value } },
})

interface Served { readonly start: number, readonly whole: number, readonly end: number, readonly named: number }

/** Where the server has a log read start, begin its feed and end, in commits before it. */
const planned = (log: Log, ss: ServerSub, now: number, grouped: boolean): Served => {
  const b = ss.sub.log as Any, n = log.made.length
  const rows = b.rows as string[], path = b.path as string[]
  const mine = (d: Did): boolean => nameOf(d.rows) === nameOf(rows) || (grouped && rows.length === 1)
  const s = b.start as Start
  const timed = (ms: number): number => { const i = log.made.findIndex((m) => m.time > ms); return i < 0 ? n : i }
  const given = ss.sub.cursor[0]?.at.seq
  let start: number
  if (s.kind === 'earliest') start = 0
  else if (s.kind === 'version') start = log.of(s.version.seq)
  else if (s.kind === 'time') start = timed(s.ms)
  else if (s.kind === 'back') {
    const hit = log.made.slice(0, log.past(given ?? now)).flatMap((m, i) => m.recs.some((r) => mine(r) && r.path.every((p, j) => path[j] === undefined || path[j] === p)) ? [i] : [])
    start = hit.at(-s.count) ?? 0
  } else start = log.past(given ?? now)
  // A past reads on to its row's whole value, which nothing gives a room.
  let whole = start
  if (ss.sub.past === true || path.length > 0) {
    whole = 0
    for (let i = start - 1; i >= 0 && !(grouped && rows.length === 1); i--) if (log.made[i]?.recs.some((r) => mine(r) && r.path.length === 0) === true) { whole = i; break }
  }
  const e = b.end as Any
  let end = e.kind === 'never' ? (ss.sub.past === true ? start : n) : e.kind === 'version' ? log.of(e.version.seq) + 1 : e.kind === 'time' ? timed(e.ms) : log.past(e.place[0]?.at.seq ?? now)
  const named = end
  end = Math.max(end, start + (ss.sub.past === true && s.kind === 'version' ? 1 : 0))
  return { start, whole, end, named }
}

/** Answers a log read as the server does, its feed cut into messages by `cuts`; with `upTo`, no more than that many commits and no end. */
const serve = (s: Script, ss: ServerSub, log: Log, cuts: () => boolean, grouped = false, upTo = Infinity, now = log.seq): Served => {
  const p = planned(log, ss, now, grouped)
  const b = ss.sub.log as Any, rows = b.rows as string[]
  const row = log.made.at(-1)?.after.get(nameOf(rows))
  const deep = ss.sub.past !== true && b.path.length > 0 && row !== undefined
  const snap = (seq: number, had: Any[]): void => { s.snap(ss.link, { sub: ss.sub.sub, first: true, last: true, place: [place(log.slot, seq)], at: null, rows: had }) }
  snap(now, deep ? [{ key: rows, version: { epoch: 0, seq: log.seq }, value: row }] : [])
  if (b.start.kind !== 'place') snap(log.before(p.start), [])
  if (p.whole < log.cut) {
    s.end(ss.link, { sub: ss.sub.sub, code: EXPIRED, where: null, earliest: [place(log.slot, log.before(log.cut))] })
    s.flush()
    return p
  }
  let runs: Any[] = [], at = 0, last = ss.lastTime ?? 0
  const send = (): void => {
    if (runs.length > 0) s.delta(ss.link, { sub: ss.sub.sub, touched: [place(log.slot, at)], runs })
    runs = []
  }
  for (const m of log.made.slice(p.whole, Math.min(p.end, p.whole + upTo))) {
    const recs = m.recs.map(wire)
    runs.push({ timeStep: m.time - last, records: recs })
    last = m.time
    at = recs.at(-1)?.seq ?? at
    if (cuts()) send()
  }
  send()
  if (upTo === Infinity) s.end(ss.link, { sub: ss.sub.sub, code: END_CODE, where: null, earliest: null })
  s.flush()
  return p
}

/** The log reads the client sent. */
const reads = (s: Script): ServerSub[] => s.subs.filter((x) => x.sub.selector === LOG_READ)

const begin = async (grouped = false): Promise<{ s: Script, f: Any, data: Any, log: Log }> => {
  const s = new Script(grouped ? { grouped: ['orders'] } : {})
  const f: Any = await opened(s, 'orders', { hosts: ['a', 'b', 'c'], linger: { ms: 0 } } as Any)
  s.auto.subs = false
  return { s, f, data: f.data, log: new Log(slotOfText(K)) }
}

/** A past of `lens`, answered from the log. */
const read = async (s: Script, log: Log, lens: Any, pos: unknown, opts?: unknown, grouped = false): Promise<Any> => {
  const was = lens.past(pos, opts)
  await settle()
  serve(s, reads(s).at(-1) as ServerSub, log, () => false, grouped)
  await settle()
  return was
}

/** A log of five commits, each the row set whole. */
const held = async (): Promise<{ s: Script, f: Any, data: Any, log: Log }> => {
  const x = await begin()
  for (let n = 1; n <= 5; n++) x.log.add({ rows: [K], path: [], value: { n } })
  return x
}

const seqOf = (log: Log, version: string | undefined): number => log.made.flatMap((m) => m.recs).find((r) => versionText(0, r.seq) === version)?.seq ?? -1

/** A value as plain data, a room's view among them. */
const plain = (v: unknown): unknown => (v === undefined ? undefined : JSON.parse(JSON.stringify(v)))
const sorted = (v: unknown): unknown => (v !== null && typeof v === 'object' ? Object.fromEntries(Object.entries(v).sort(([x], [y]) => (x < y ? -1 : 1)).map(([k, x]) => [k, sorted(x)])) : v)
const same = (got: unknown, want: unknown, what: string): void => { assert.deepEqual(sorted(plain(got)), sorted(plain(want)), what) }

const cursorOf = (s: Script, log: Log, seq: number): string => cursorText(s.idOf('orders'), 1, place(log.slot, seq))

// ---- A run ----

/** Every record `changes()` gives the lens from `from` to `to`, as commits: each one's number in the log. */
const changesOf = async (s: Script, log: Log, lens: Any, from: unknown, to: unknown, grouped: boolean): Promise<number[]> => {
  const r = lens.changes({ from, to })
  const entries: Any[] = []
  const done = (async () => { for await (const e of r) entries.push(e) })()
  await settle()
  serve(s, reads(s).at(-1) as ServerSub, log, () => false, grouped)
  await settle()
  await done
  return [...new Set(entries.map((e) => log.of(seqOf(log, e.version))))]
}

const run = async (seed: number): Promise<void> => {
  const draw = draws(seed), one = <T>(xs: readonly T[]): T => xs[draw(xs.length)] as T
  const grouped = seed % 2 === 0
  const { s, f, log } = await begin(grouped)
  const names = grouped ? [[K, 'r1'], [K, 'r2'], [K, 'get']] : [[K]]
  let n = 0
  const did = (now: ReadonlyMap<string, unknown>): Did => {
    const rows = one(names), there = now.get(nameOf(rows))
    const field = there !== null && typeof there === 'object'
    switch (draw(field ? 9 : 3)) {
      case 0: return { rows, path: [], value: { a: n++, b: { c: draw(3) } } }
      case 1: return { rows, path: [], value: draw(3) === 0 ? n++ : { a: draw(3) } }
      case 2: return there === undefined ? { rows, path: [], value: { a: draw(3), b: { c: n++ } } } : { rows, path: [], value: undefined }
      case 3: case 4: return { rows, path: ['a'], value: draw(3) }
      case 5: return { rows, path: ['a'], value: undefined }
      case 6: case 7: return { rows, path: ['b', 'c'], value: draw(3) }
      default: return { rows, path: ['d'], value: n++ }
    }
  }
  for (let i = 0; i < 6 + draw(30); i++) {
    const commit: Did[] = []
    let now: ReadonlyMap<string, unknown> = log.made.at(-1)?.after ?? new Map()
    for (let j = draw(4) === 0 ? 3 : 1; j > 0; j--) {
      const d = did(now)
      // A field below one that is not there is refused, so no log holds it.
      if (d.path.length === 2 && typeof (now.get(nameOf(d.rows)) as Any)?.b !== 'object') continue
      commit.push(d)
      const next = new Map(now), v = withAt(next.get(nameOf(d.rows)), d.path, d.value)
      if (v === undefined) next.delete(nameOf(d.rows))
      else next.set(nameOf(d.rows), v)
      now = next
    }
    if (commit.length > 0) log.add(...commit)
  }
  const total = log.made.length
  const lenses: { rows: string[], path: string[], lens: Any }[] = (grouped ? [[[K], []], [[K, 'r1'], []], [[K, 'get'], ['a']], [[K, 'r2'], ['b', 'c']]] : [[[K], []], [[K], ['a']], [[K], ['b']], [[K], ['b', 'c']]])
    .map(([rows, path]) => ({ rows, path, lens: f.at(...rows as string[], ...path as string[]) }) as Any)
  for (let i = 0; i < 6; i++) {
    const { rows, path, lens } = one(lenses)
    const some = (): number => one(one(log.made).recs).seq
    const at = (version: boolean): unknown => {
      switch (draw(version ? 6 : 4)) {
        case 0: return 'latest'
        case 1: return new Date(EPOCH_MS + 10 * draw(total + 2) + draw(2))
        case 2: return cursorOf(s, log, draw(log.seq + 1))
        case 3: return 'earliest'
        case 4: return -1 - draw(4)
        default: return versionText(0, some())
      }
    }
    const pos = at(true), to = draw(2) === 0 ? undefined : one(['latest', new Date(EPOCH_MS + 10 * draw(total + 2)), versionText(0, some()), cursorOf(s, log, draw(log.seq + 1))])
    const p = lens.past(pos, to === undefined ? undefined : { to })
    await settle()
    const ss = reads(s).at(-1) as ServerSub
    const { start, whole, end, named } = serve(s, ss, log, () => draw(3) === 0, grouped)
    const isVersion = typeof pos === 'string' && pos.length < 15 && pos !== 'latest' && pos !== 'earliest'
    await settle()
    const was = await p
    const what = `seed ${seed}, ${[...rows, ...path].join('.')} from ${String(pos)} to ${String(to)}: commits ${whole}, ${start} to ${end} of ${total}`
    const value = (k: number): unknown => log.value(rows, path, k, grouped)
    const asked = start + (isVersion ? 1 : 0)
    same(was.value, value(asked), what)
    // The walk: the commits changes() gives records of from there to there, each with the value after it.
    const all = await changesOf(s, log, lens, 'earliest', 'latest', grouped)
    const want = all.filter((k) => k >= start && k < end)
    // A cursor inside a commit: changes() gives its records from there on, a past the commit whole.
    const inside = typeof pos === 'string' && log.made.some((m) => m.recs.slice(0, -1).some((r) => cursorOf(s, log, r.seq) === pos))
    if (named > start && !inside) assert.deepEqual(await changesOf(s, log, lens, pos, to ?? pos, grouped), want, `${what}: changes()`)
    const walk = [...was] as [unknown, Any][]
    const numbers = walk.map(([, c]) => log.of(seqOf(log, c.version)))
    assert.deepEqual(numbers, want, `${what}: its walk`)
    for (const [j, k] of numbers.entries()) {
      const [v, c] = walk[j] as [unknown, Any]
      same(v, value(k + 1), `${what}: walked to ${k}`)
      assert.equal(c.time, (log.made[k] as Made).time, what)
      assert.equal(c.first, false, what)
      assert.equal(c.cursor, cursorOf(s, log, log.before(k + 1)), what)
      assert.deepEqual(c.recs().map((r: Any) => r.version ?? r.at ?? null).length, (log.made[k] as Made).recs.filter((r) => rows.length === 1 || nameOf(r.rows) === nameOf(rows)).length, what)
      for (const d of c.diff) {
        const name = grouped ? `${K}/${d.key}` : d.key
        same(d.prev, (log.made[k - 1] as Made | undefined)?.after.get(name), `${what}: prev of ${d.key} at ${k}`)
        same(d.row, (log.made[k] as Made).after.get(name), `${what}: row of ${d.key} at ${k}`)
      }
    }
    // Its steps on, to the end.
    const on = all.filter((k) => k >= asked && k < end)
    for (let k = 1; k <= on.length; k++) same(was.step(k)?.value, value((on[k - 1] as number) + 1), `${what}: step ${k}`)
    assert.equal(was.step(on.length + 1), undefined, `${what}: past the far edge`)
    // Its steps back, to where the value is known whole: for a row or a field the commit that set its
    // row whole, which counts as having made it, since what it changed is not known.
    const isRoom = grouped && rows.length === 1
    const opens = log.made.findIndex((m, k) => k >= whole && m.recs.some((r) => isRoom || nameOf(r.rows) === nameOf(rows)))
    const edge = !isRoom && opens >= 0 && opens < start
    const back = log.made.map((_, k) => k).filter((k) => k >= whole && k < asked && (all.includes(k) || (edge && k === opens))).reverse()
    const made = (j: number): string | undefined => (back[j] === undefined ? undefined : versionText(0, lastOf(log, back[j], rows, grouped)))
    const steps = back.length - (edge ? 1 : 0)
    assert.equal(was.version, made(0), `${what}: its version`)
    for (let k = 1; k <= steps; k++) {
      const older = was.step(-k)
      same(older?.value, value(back[k - 1] as number), `${what}: step ${-k}`)
      assert.equal(older.version, made(k), `${what}: step ${-k}'s version`)
      same(older.step(k).value, was.value, `${what}: step ${-k} and on again`)
      if (made(k) !== undefined) assert.equal([...older][0]?.[1].version, made(k), `${what}: step ${-k}'s walk begins with its own commit`)
    }
    assert.equal(was.step(-steps - 1), undefined, `${what}: past the near edge, after ${steps}`)
    // Its place, asked for again, holds the same.
    const from = was.step(one([0, -steps, on.length]))
    same((await read(s, log, lens, from.cursor, undefined, grouped)).value, from.value, `${what}: from its cursor`)
    same(was.value, value(asked), `${what}: still`)
    assert.deepEqual(s.faults, [], what)
  }
}

/** The last record of the commit `k` on the lens's rows. */
const lastOf = (log: Log, k: number, rows: readonly string[], grouped: boolean): number =>
  ((log.made[k] as Made).recs.filter((r) => (grouped && rows.length === 1) || nameOf(r.rows) === nameOf(rows)).at(-1) as { seq: number }).seq

test('P3: seeded pasts of a row, a field, a room and a row of one are the plain fold of the log at their place; the walk gives the commits changes() does, each with the value after it, and the steps go both ways (past-reader.2, .4, .5)', async () => {
  for (let seed = 1; seed <= 200; seed++) await run(seed)
})

// ---- What goes, and what is refused ----

test('P3: past() sends one SUB, flagged, with its start and end as changes() sends them, and no end unless one is given; each position reads at its own place', async () => {
  const { s, data, log } = await held()
  const cur = cursorOf(s, log, 4)
  const cases: [pos: unknown, to: unknown, start: unknown, end: unknown, cursor: unknown[], value: unknown][] = [
    [versionText(0, 2), undefined, { kind: 'version', version: { epoch: 0, seq: 2 } }, { kind: 'never' }, [], { n: 2 }],
    [versionText(0, 0), undefined, { kind: 'place' }, { kind: 'never' }, [place(log.slot, 0)], undefined],
    [-3, undefined, { kind: 'back', count: 3 }, { kind: 'never' }, [], { n: 2 }],
    [new Date(EPOCH_MS + 30), 'latest', { kind: 'time', ms: EPOCH_MS + 30 }, { kind: 'place', place: [] }, [], { n: 3 }],
    [cur, new Date(EPOCH_MS + 50), { kind: 'place' }, { kind: 'time', ms: EPOCH_MS + 50 }, [place(log.slot, 4)], { n: 4 }],
    ['earliest', cur, { kind: 'earliest' }, { kind: 'place', place: [place(log.slot, 4)] }, [], undefined],
    ['latest', undefined, { kind: 'place' }, { kind: 'never' }, [], { n: 5 }],
    [Promise.resolve(cur), undefined, { kind: 'place' }, { kind: 'never' }, [place(log.slot, 4)], { n: 4 }],
  ]
  for (const [pos, to, startAt, end, cursor, value] of cases) {
    const n = reads(s).length
    const was = await read(s, log, data[K], pos, to === undefined ? undefined : { to })
    assert.equal(reads(s).length, n + 1, 'one SUB')
    const { sub } = reads(s).at(-1) as ServerSub
    assert.deepEqual([sub.past, sub.key, sub.cursor, sub.log], [true, null, cursor, { rows: [K], path: [], start: startAt, end }], String(pos))
    same(was.value, value, String(pos))
  }
  assert.deepEqual(s.credits.filter((c) => c.sub === reads(s)[0]?.sub.sub).map((c) => c.bytes), [2 ** 20], 'a window, as a reader\'s')
})

test('P3: what past() refuses, each as a promise that rejects, with no SUB sent: the whole resource, a position that is none, an option it has not, a closed resource\'s', async () => {
  const { s, f, data } = await held()
  const n = reads(s).length
  const code = async (p: PromiseLike<unknown>): Promise<unknown[]> => { const e = await rejection(p); assert.ok(e instanceof FeroError); return [e.code, e.outcome, e.hint] }
  const [all, , hint] = await code(data.past(new Date()))
  assert.equal(all, 'bad-arg')
  assert.match(String(hint), /changes\(\{ from: new Date/)
  for (const bad of [undefined, null, 5, 0, -1.5, 'yesterday', {}, Promise.resolve(5)]) assert.equal((await code(data[K].past(bad)))[0], 'bad-position', String(bad))
  assert.equal((await code(data[K].past(-1, { to: -1 })))[0], 'bad-position', 'an end is no count back')
  for (const bad of [5, null, { from: -1 }, { credit: '1MB' }, { signal: 1 }, { timeout: 'soon' }]) assert.equal((await code(data[K].past(-1, bad)))[0], 'bad-arg', JSON.stringify(bad))
  assert.equal((await code(data[K].past('latest', { signal: AbortSignal.abort() })))[0], 'aborted')
  assert.equal(reads(s).length, n, 'nothing sent')
  await f.close()
  assert.equal((await code(data[K].past(-1)))[0], 'closed')
})

test('P3: a start past what the log keeps rejects `expired` with the earliest place, and a past from there reads', async () => {
  const { s, data, log } = await held()
  log.cut = 3
  const e = await read(s, log, data[K], versionText(0, 2)).then(() => null, (x: unknown) => x) as FeroError & { earliest: string }
  assert.deepEqual([e.code, e.earliest], ['expired', cursorOf(s, log, 3)])
  same((await read(s, log, data[K], versionText(0, 5))).value, { n: 5 }, 'a place the log still holds')
})

test('P3: a past is a value: once it resolves it holds no SUB and nothing of the client, and reads on with its resource closed (past-reader.3)', async () => {
  const { s, f, data, log } = await held()
  assert.equal(s.client.waits(), false)
  const p = data[K].past(versionText(0, 2), { to: 'latest' })
  await settle()
  assert.equal(s.client.waits(), true, 'while it is read, as for a get()')
  serve(s, reads(s).at(-1) as ServerSub, log, () => true)
  const was = await p
  await settle()
  assert.equal(s.client.waits(), false, 'nothing waits')
  assert.equal(s.subs.filter((x) => !x.ended && x.sub.selector === LOG_READ && !s.ends.some((e) => e.end.sub === x.sub.sub)).length, 1, 'the server ended its SUB, and the client sent no END')
  log.add({ rows: [K], path: [], value: { n: 6 } })
  await f.close()
  assert.deepEqual([was.value, was.step(1).value, was.step(3).value, was.step(4)], [{ n: 2 }, { n: 3 }, { n: 5 }, undefined])
  assert.ok(Object.isFrozen(was))
  assert.throws(() => { was.value.n = 9 }, TypeError, 'a frozen row')
  for (const bad of [0.5, NaN, '1', undefined, 2 ** 53]) throwsCode(() => was.step(bad), 'bad-arg', /step\(1\)/)
})

test('P3: a room\'s value is fixed at its place: read beside its later steps and after them, each row as it was there, and undefined where the room had none (past-reader.2)', async () => {
  const { s, data, log } = await begin(true)
  log.add({ rows: [K, 'r1'], path: [], value: { n: 1 } })
  log.add({ rows: [K, 'r2'], path: [], value: { n: 2 } }, { rows: [K, 'r1'], path: ['n'], value: 3 })
  log.add({ rows: [K, 'r1'], path: [], value: undefined })
  log.add({ rows: [K, 'r2'], path: [], value: undefined })
  const was = await read(s, log, data[K], versionText(0, 1), { to: 'latest' }, true)
  const at = [0, 1, 2, 3, 4].map((k) => was.step(k - 1)?.value)
  const want = [undefined, { r1: { n: 1 } }, { r1: { n: 3 }, r2: { n: 2 } }, { r2: { n: 2 } }, undefined]
  for (let round = 0; round < 2; round++) assert.deepEqual(at.map(plain), want)
  const two = at[2] as Any
  assert.deepEqual([Object.keys(two).sort(), 'r1' in two, 'r3' in two, two.r3, two.r1 === was.step(1).value.r1], [['r1', 'r2'], true, false, undefined, true])
  assert.throws(() => { two.r1 = 1 }, 'a view takes no write')
  assert.deepEqual([...was].map(([v, c]) => [plain(v), c.diff.length]), want.slice(1).map((v, i) => [v, [1, 2, 1, 1][i]]))
})

test('P3: the value a past gives says its version and its place: none before the first commit, and its cursor is one changes() and past() read from', async () => {
  const { s, data, log } = await held()
  const none = await read(s, log, data[K], 'earliest')
  assert.deepEqual([none.value, none.version, none.cursor, [...none], none.step(-1), none.step(1)], [undefined, undefined, cursorOf(s, log, 0), [], undefined, undefined])
  const was = await read(s, log, data[K], versionText(0, 4))
  assert.deepEqual([was.version, was.cursor, [...was].map(([v, c]) => [v, c.version, c.first])], [versionText(0, 4), cursorOf(s, log, 4), [[{ n: 4 }, versionText(0, 4), false]]])
  // The commit its feed began with: the row it set whole is known, and not what was there before.
  const back = was.step(-1)
  assert.deepEqual([back.value, back.version, back.cursor, back.step(-1)], [{ n: 3 }, versionText(0, 3), cursorOf(s, log, 3), undefined])
  assert.deepEqual([...back].map(([v, c]) => [v, c.first, c.diff[0].type, c.diff[0].prev]), [[{ n: 3 }, true, 'add', undefined], [{ n: 4 }, false, 'update', { n: 3 }]])
})

// ---- On its way ----

/** The SUB of the past after its server sent it away. */
const next = async (s: Script): Promise<ServerSub> => {
  const n = reads(s).length
  s.tick(AGAIN_MS)
  await settle()
  assert.equal(reads(s).length, n + 1, 'it went again')
  return reads(s).at(-1) as ServerSub
}

test('P3: a link lost in the middle of the window begins it again, folded once, from the start and to the end the first answer fixed', async () => {
  const { s, data, log } = await held()
  for (const [pos, to] of [[-3, 'latest'], [versionText(0, 3), 'latest'], [new Date(EPOCH_MS + 25), 'latest'], ['latest', undefined]] as [unknown, unknown][]) {
    const now = log.seq, first = log.made.length
    const p = data[K].past(pos, to === undefined ? undefined : { to })
    await settle()
    const one = reads(s).at(-1) as ServerSub
    const { start } = serve(s, one, log, () => true, false, 2)
    await settle()
    assert.equal(await settled(p), false)
    // More is written while it is between servers: none of it is the past's.
    log.add({ rows: [K], path: [], value: { n: log.seq + 1 } })
    s.drop(one.link)
    const two = await next(s)
    const version = (one.sub.log as Any).start.kind === 'version'
    assert.deepEqual([two.sub.past, two.sub.log?.start.kind, two.sub.cursor], [true, version ? 'version' : 'place', version ? [] : [place(log.slot, log.before(start))]], String(pos))
    serve(s, two, log, () => false)
    const was = await p
    same(was.value, { n: start + (version ? 1 : 0) }, String(pos))
    assert.deepEqual([...was].map(([, c]) => log.of(seqOf(log, c.version))), log.made.slice(start, first).map((_, i) => start + i), `${String(pos)}: each commit once, and none past ${now}`)
  }
})

test('P3: a past from now is not read from a server behind what the client has seen: it goes to another (M-mono); one from a version is, as its start is fixed', async () => {
  const { s, f, data, log } = await held()
  // A write of this client's own, answered at sequence 6.
  log.add({ rows: [K], path: [], value: { n: 6 } })
  while (s.book().seq.get(log.slot) !== 6) await f.set([K], { n: 6 })
  for (const pos of ['latest', -1, new Date(EPOCH_MS + 900)]) {
    const p = data[K].past(pos)
    await settle()
    const one = reads(s).at(-1) as ServerSub
    serve(s, one, log, () => false, false, Infinity, 5)
    await settle()
    assert.equal(await settled(p), false, `${String(pos)}: not from a server at 5`)
    const two = await next(s)
    assert.notEqual(two.address, one.address, 'another server')
    serve(s, two, log, () => false)
    same((await p).value, { n: pos === -1 ? 5 : 6 }, String(pos))
  }
  const p = data[K].past(versionText(0, 3))
  await settle()
  serve(s, reads(s).at(-1) as ServerSub, log, () => false, false, Infinity, 5)
  same((await p).value, { n: 3 }, 'a version')
  // What it sees only after the ask went sends nothing away, or a busy row would never be read.
  s.auto.subs = true
  const link = data[K].connect(() => {})
  await link.ready
  s.auto.subs = false
  const busy = data[K].past('latest')
  await settle()
  s.commit([{ type: 'update', rows: [K], path: [], at: null, value: { n: 7 } }])
  await settle()
  assert.deepEqual(link.value, { n: 7 })
  serve(s, reads(s).at(-1) as ServerSub, log, () => false)
  same((await busy).value, { n: 6 }, 'now, as it was asked')
})

test('P3: signal and timeout end the wait `aborted`, its SUB is ended at the server and nothing of it stays; the resource\'s close ends it `closed`', async () => {
  const { s, f, data, log } = await held()
  const gone = (ss: ServerSub): boolean => s.ends.some((e) => e.link === ss.link && e.end.sub === ss.sub.sub)
  const ac = new AbortController()
  const one = data[K].past(-1, { signal: ac.signal })
  await settle()
  const ss = reads(s).at(-1) as ServerSub
  ac.abort()
  await settle()
  assert.deepEqual([(await rejection(one) as FeroError).code, gone(ss), s.client.waits()], ['aborted', true, false])
  const two = data[K].past(-1, { timeout: 50 })
  await settle()
  serve(s, reads(s).at(-1) as ServerSub, log, () => true, false, 1)
  s.tick(51)
  await settle()
  const e = await rejection(two) as FeroError
  assert.deepEqual([e.code, gone(reads(s).at(-1) as ServerSub), s.client.waits()], ['aborted', true, false])
  assert.match(e.message, /past\(\)/)
  const three = data[K].past(-1)
  await settle()
  await f.close()
  assert.equal((await rejection(three) as FeroError).code, 'closed')
})

// ---- Each rule switched off ----

test('P3: each rule of a past bites when it is off', { skip: (process.env.RULE_OFF ?? '') !== '' }, async () => {
  const { s, data, log } = await begin(true)
  log.add({ rows: [K, 'r1'], path: [], value: 1 })
  log.add({ rows: [K, 'r1'], path: [], value: 2 })
  log.add({ rows: [K, 'r1'], path: [], value: 3 })
  const was = (): Promise<Any> => read(s, log, data[K], versionText(0, 2), { to: 'latest' }, true)
  const off = async (id: string, sees: (p: Any) => unknown, want: unknown, without: unknown): Promise<void> => {
    assert.deepEqual(sees(await was()), want, id)
    switchOff(id)
    try { assert.deepEqual(sees(await was()), without, `${id}, off`) } finally { switchAllOn() }
  }
  await off('past-reader.2', (p) => p.value.r1, 2, 3)
  await off('past-reader.4', (p) => [p.step(2), p.step(-3)].map((x) => x?.version), [undefined, undefined], [versionText(0, 3), undefined])
  await off('past-reader.5', (p) => [...p].length, 2, 3)
  await off('past-reader.3', () => s.client.waits(), false, true)
})
