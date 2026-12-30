// C-fold (client DESIGN 5.3; 2.14 picks 3, 12 to 14): the fold into `data` 5, versions, `prev`,
// the commit object, the first call and throws; with CL3's count of `lane()` calls and commit
// objects per run. Each test goes red on the mistake it names.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import { dirname, join, resolve } from 'node:path'
import { fileURLToPath } from 'node:url'
import { FeroError } from '../src/error.ts'
import { Reader } from '../src/codec/num.ts'
import { readCursor } from '../src/codec/cursor.ts'
import { type LogRecord } from '../src/codec/record.ts'
import { type Change } from '../src/codec/change.ts'
import { versionText } from '../src/codec/version.ts'
import { EPOCH_MS, opened, Script, settle, settled, type Any, type ServerSub } from './script.ts'
import { start, J, K, NONE, X, slot } from './reading.ts'

const SRC = resolve(dirname(fileURLToPath(import.meta.url)), '../src')

/** A script with `orders` open and its whole resource connected with `fn`, ready. */
const ready = async (fn?: (v: unknown, c: Any) => void): Promise<{ s: Script, f: Any, h: Any }> => {
  const s = new Script()
  const f: Any = await opened(s)
  const h = f.data.connect(fn)
  await h.ready
  await settle()
  return { s, f, h }
}

/** The latest SUB of the whole resource's group 0. */
const w0 = (s: Script): ServerSub => s.subs.filter((x) => x.sub.selector === 1 && x.sub.group === 0).at(-1)!

/** A change record at `seq`. */
const rec = (seq: number, c: Partial<Change> & { rows: string[] }): LogRecord =>
  ({ seq, more: NONE, body: { kind: 'change', numbers: { stream: 1n, number: seq, floor: 0 }, change: { type: 'update', path: [], at: null, value: undefined, ...c } }, tail: NONE })

/** One DELTA on group 0's subscription: its runs, each a time step and records; its slots touched from the records. */
const delta = async (s: Script, runs: { step: number, records: LogRecord[] }[]): Promise<void> => {
  const ss = w0(s)
  const last = new Map<number, number>()
  for (const r of runs) for (const x of r.records) {
    const b = x.body
    if (b.kind === 'change') last.set(slot(b.change.rows[0] as string), x.seq)
  }
  const touched = [...last].sort((a, b) => a[0] - b[0]).map(([sl, seq]) => ({ slot: sl, at: { epoch: 0, seq } }))
  s.delta(ss.link, { sub: ss.sub.sub, touched, runs: runs.map((r) => ({ timeStep: r.step, records: r.records })) })
  s.flush()
  await settle()
}

/** A callback that keeps the very values it is handed; reading.ts's keeps a copy of each. */
const keeper = (): { fn: (v: unknown, c: Any) => void, got: { v: unknown, c: Any }[] } => {
  const got: { v: unknown, c: Any }[] = []
  return { fn: (v, c) => { got.push({ v, c }) }, got }
}

test('a run\'s change records go to lane() in one call with their versions, one commit object, one entry per changed row (fold-all.1; CL3)', async () => {
  const k = keeper()
  const { s, h } = await ready(k.fn)
  const lanes = s.client.folds.lanes
  const runs = s.client.folds.runs
  const commits = s.client.folds.commits
  await delta(s, [{ step: EPOCH_MS, records: [rec(1, { rows: [K], value: { n: 1, m: 1 } }), rec(2, { rows: [K], path: ['n'], value: 2 }), rec(1, { rows: [J], value: 'j' })] }])
  assert.equal(s.client.folds.lanes - lanes, 1, 'one lane() call a run')
  assert.equal(s.client.folds.commits - commits, 1, 'one commit object a run')
  assert.equal(s.client.folds.runs - runs, 1, 'CL3 counts the run once')
  assert.deepEqual(h.value[K], { n: 2, m: 1 }, 'the field write folded')
  assert.equal(h.value[J], 'j')
  const c = k.got.at(-1)!.c
  assert.equal(c.first, false)
  assert.deepEqual(c.diff.map((e: Any) => [e.type, e.key, e.partition, e.version]), [['add', K, K, versionText(0, 2)], ['add', J, J, versionText(0, 1)]])
  assert.deepEqual(c.diff[0].row, { n: 2, m: 1 })
  assert.equal(c.version, undefined, 'a whole\'s commit names no version')
  assert.equal(seqOf(c.cursor, slot(K)), 2, 'its cursor: the place right after it')
  assert.ok(Object.isFrozen(c) && Object.isFrozen(c.diff) && Object.isFrozen(c.diff[0]) && Object.isFrozen(c.diff[0].row))
})

/** The sequence a cursor's text names for `s`. */
const seqOf = (text: string, s: number): number | undefined =>
  readCursor(new Reader(new Uint8Array(Buffer.from(text, 'base64url')))).slots.find((x) => x.slot === s)?.at.seq

test('prev is the row before the run, by reference; a run that changes no row is no commit and calls no one (commit-object.2)', async () => {
  const k = keeper()
  const { s, h } = await ready(k.fn)
  await delta(s, [{ step: EPOCH_MS, records: [rec(1, { rows: [K], value: { n: 1 } })] }])
  const before = h.value[K]
  assert.equal(h.value[K], before, 'two reads of an unchanged row give one object')
  await delta(s, [{ step: 1, records: [rec(2, { rows: [K], path: ['n'], value: 5 })] }])
  const c = k.got.at(-1)!.c
  assert.equal(c.diff[0].type, 'update')
  assert.equal(c.diff[0].prev, before, 'prev is the old row')
  assert.deepEqual(c.diff[0].row, { n: 5 })
  const calls = k.got.length
  const commits = s.client.folds.commits
  await delta(s, [{ step: 1, records: [rec(3, { rows: [K], type: 'remove', path: ['none'] })] }])
  assert.equal(k.got.length, calls, 'nothing changed: no call')
  assert.equal(s.client.folds.commits, commits)
  await delta(s, [{ step: 1, records: [rec(4, { rows: [K], type: 'remove' })] }])
  const r = k.got.at(-1)!.c.diff[0]
  assert.deepEqual([r.type, r.row, r.prev], ['remove', undefined, { n: 5 }])
})

test('one commit object per selection per commit, shared by every link on it; a partition\'s holds its entry and its version (commit-object.1)', async () => {
  const a = keeper()
  const b = keeper()
  const p = keeper()
  const { s, f } = await ready(a.fn)
  f.data.connect(b.fn)
  f.data[K].connect(p.fn)
  await settle()
  const commits = s.client.folds.commits
  const { delivered, made } = s.client.folds
  await delta(s, [{ step: EPOCH_MS, records: [rec(1, { rows: [K], value: 1 }), rec(1, { rows: [J], value: 2 })] }])
  assert.equal(a.got.at(-1)!.c, b.got.at(-1)!.c, 'one object')
  assert.equal(s.client.folds.commits - commits, 2, 'the whole\'s and the partition\'s')
  assert.deepEqual([s.client.folds.delivered - delivered, s.client.folds.made - made], [2, 2], 'CL3: one object for each selection handed the run')
  const pc = p.got.at(-1)!.c
  assert.deepEqual(pc.diff.map((e: Any) => e.key), [K])
  assert.equal(pc.version, versionText(0, 1))
  assert.equal(pc.time, EPOCH_MS)
})

test('time: a subscription\'s first run\'s step is milliseconds since 1970, each later one adds its step; each run is a commit of its own (subscribe.41, connect.3)', async () => {
  const k = keeper()
  const { s } = await ready(k.fn)
  const calls = k.got.length
  await delta(s, [{ step: EPOCH_MS, records: [rec(1, { rows: [K], value: 1 })] }, { step: 5, records: [rec(2, { rows: [K], value: 2 })] }])
  assert.deepEqual(k.got.slice(calls).map((x) => [x.v === undefined, x.c.time, x.c.diff[0].row]), [[false, EPOCH_MS, 1], [false, EPOCH_MS + 5, 2]])
  await delta(s, [{ step: 10, records: [rec(3, { rows: [K], value: 3 })] }])
  assert.equal(k.got.at(-1)!.c.time, EPOCH_MS + 15)
  // The script's own DELTAs: a write's run carries the script's clock.
  s.now = 1234
  const t = keeper()
  const r = await ready(t.fn)
  r.s.now = 1234
  await r.f.set([K], 1)
  assert.equal(t.got.at(-1)!.c.time, EPOCH_MS + 1234)
})

test('ready comes after the first call, so what waited for it finds what the callback wrote and may end the link (connect.3)', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  // Once as the picture comes, once on a selection ready already.
  for (const lens of [f.data[K], f.data[K]]) {
    const got: unknown[] = []
    const h = lens.connect((v: unknown) => { got.push(v) })
    await h.ready
    h.disconnect()
    assert.deepEqual(got, [{ n: 1 }])
  }
})

test('the first call: a microtask after connect() returns, its own commit with the rows held as adds; it may end its own link (link-ends.4)', async () => {
  const { s, f } = await ready()
  await f.set([K], { n: 1 })
  await f.set([X], { n: 2 })
  const got: Any[] = []
  let h: Any = null
  h = f.data.connect((v: Any, c: Any) => {
    got.push([Object.keys(v).sort(), c.first, c.diff.map((e: Any) => [e.type, e.key]).sort(), c.time])
    h.disconnect()
  })
  assert.equal(got.length, 0, 'not inside connect()')
  await Promise.resolve()
  assert.equal(got.length, 1, 'a microtask later')
  assert.deepEqual(got[0], [[K, X].sort(), true, [['add', K], ['add', X]].sort(), undefined])
  await f.set([K], { n: 3 })
  assert.equal(got.length, 1, 'it ended its own link: no call after')
  assert.equal(s.printed.length, 0)
  // A link on a field is called only when its value changes.
  const n: unknown[] = []
  f.data[K].n.connect((v: unknown) => { n.push(v) })
  await settle()
  await f.set([K, 'm'], 1)
  await f.set([K, 'n'], 4)
  assert.deepEqual(n, [3, 4])
})

test('the handle: value throws not-ready until the picture is in, then is the store\'s; ready, closed, cursor and a bound disconnect; no then (connect.1, .2, .5)', async () => {
  const s = new Script()
  const f: Any = await opened(s)
  s.auto.subs = false
  const h = f.data[K].connect()
  await settle()
  assert.throws(() => h.value, (e: unknown) => e instanceof FeroError && e.code === 'not-ready')
  assert.throws(() => h.cursor, (e: unknown) => e instanceof FeroError && e.code === 'not-ready')
  assert.equal('then' in h, false)
  assert.equal(await h, h, 'awaiting a handle gives it, unread')
  s.answer(s.subs[0]!)
  s.flush()
  assert.equal(await h.ready, h)
  assert.equal(h.value, undefined, 'no row')
  assert.equal(seqOf(h.cursor, slot(K)), 0)
  const off = h.disconnect
  off()
  off()
  await h.closed
  assert.throws(() => f.data[K].connect(5), (e: unknown) => e instanceof FeroError && e.code === 'bad-arg')
})

test('a throwing callback is one printer line; the link and the fold go on (fault.1)', async () => {
  let calls = 0
  const { s, h } = await ready((_v, c) => {
    calls++
    if (!c.first) throw new Error('app code threw')
  })
  await delta(s, [{ step: EPOCH_MS, records: [rec(1, { rows: [K], value: 1 })] }])
  await delta(s, [{ step: 1, records: [rec(2, { rows: [K], value: 2 })] }])
  assert.equal(calls, 3)
  assert.equal(s.printed.length, 2)
  assert.equal(s.faults.length, 0)
  assert.equal(s.closed.length, 0)
  assert.equal(h.value[K], 2)
})

test('an async callback that throws is one printer line, its promise\'s rejection never left unhandled to stop the process (fault.1)', async () => {
  const unhandled: unknown[] = []
  const count = (e: unknown): void => { unhandled.push(e) }
  process.on('unhandledRejection', count)
  try {
    const later = new Error('app code threw')
    const { s, f, h } = await ready(async () => { throw later })
    await f.set([K], 1)
    // Node says a rejection is unhandled once the microtasks are done.
    await new Promise((resolve) => { setImmediate(resolve) })
    assert.deepEqual(unhandled, [])
    assert.deepEqual(s.printed, [later, later], 'the first call\'s and the commit\'s')
    assert.equal(h.value[K], 1)
  } finally {
    process.off('unhandledRejection', count)
  }
})

test('Object.freeze on the root\'s value is refused and changes nothing: every link shares the view, and its rows can still be listed (connect.1)', async () => {
  const { s, f, h } = await ready()
  await f.set([K], 1)
  assert.throws(() => Object.freeze(h.value), TypeError)
  await f.set([J], 2)
  assert.deepEqual({ ...h.value }, { [K]: 1, [J]: 2 })
  assert.deepEqual({ ...f.data.connect().value }, { [K]: 1, [J]: 2 }, 'another link\'s too')
  assert.equal(s.faults.length, 0)
})

test('a record data refuses goes to the fault sink and the rest of the run folds (fold-all.4)', async () => {
  const { s, h } = await ready()
  await delta(s, [{ step: EPOCH_MS, records: [rec(1, { rows: [K], type: 'insert', path: ['x'], value: 1 }), rec(1, { rows: [J], value: 'j' })] }])
  assert.equal(h.value[J], 'j')
  assert.equal(s.faults.length, 1, 'data\'s refusal, named')
  assert.equal(s.closed.length, 0, 'the link stays')
  await delta(s, [{ step: 1, records: [rec(2, { rows: [J], value: 'k' })] }])
  assert.equal(h.value[J], 'k')
})

test('rows are frozen when handed out; one store per resource, fed by every selection (whole-hold.1)', async () => {
  const { s, f, h } = await ready()
  await f.set([K], { n: { m: 1 } })
  const p = f.data[K].connect()
  await p.ready
  assert.equal(p.value, h.value[K], 'the partition and the whole read one row')
  assert.ok(Object.isFrozen(p.value) && Object.isFrozen(p.value.n))
  assert.throws(() => { p.value.n.m = 2 }, TypeError)
  assert.throws(() => { h.value[K] = 1 }, TypeError)
  await opened(s, 'items')
  assert.deepEqual(s.client.reads.held('items'), [], 'another resource, another store')
  assert.equal(await settled(p.closed), false)
})

test('the store is written only by fold.ts (write-surface.10)', () => {
  for (const name of fs.readdirSync(SRC)) {
    if (!name.endsWith('.ts')) continue
    const text = fs.readFileSync(join(SRC, name), 'utf8')
    if (name !== 'fold.ts') assert.ok(!/\.apply\(/.test(text), `${name} writes a store`)
  }
})

// ---- Faults once made, each held by a test ----

test('a read of the store makes no data handle: one kept per key ever read would grow without end; two reads give one object (data-store.5)', async () => {
  const { runtime, store } = await import('../src/data.ts')
  const st = store(runtime(), () => {})
  const keys = Array.from({ length: 2000 }, (_, i) => `r${i}`)
  st.apply(keys.map((k) => ({ type: 0, key: [k], value: { k } })), keys.map((_, i) => i + 1), true)
  // Every data handle is a Proxy: count the ones made while the rows are read.
  const real = globalThis.Proxy
  let made = 0
  globalThis.Proxy = new real(real, { construct: (t, args, nt) => { made++; return Reflect.construct(t, args, nt) } })
  let same = true
  try {
    for (const k of keys) same &&= st.row(k) === st.row(k)
  } finally {
    globalThis.Proxy = real
  }
  assert.equal(made, 0, 'no handle made, so none kept')
  assert.ok(same, 'two reads of an unchanged row give the same object')
  assert.deepEqual(st.row('r7'), { k: 'r7' })
  assert.equal(st.row('none'), undefined)
})

test('a run is one data commit, whatever its records: the Runtime\'s count rises by one a run (data-lane.2; CL3)', async () => {
  const { s } = await ready()
  const before = s.client.rt.seq
  await delta(s, [{ step: EPOCH_MS, records: [rec(1, { rows: [K], value: { n: 1 } }), rec(2, { rows: [K], path: ['n'], value: 5 }), rec(1, { rows: [J], value: 'j' })] }])
  assert.equal(s.client.rt.seq - before, 1, 'one commit for three records')
  await delta(s, [{ step: 1, records: [rec(3, { rows: [K], value: 3 })] }, { step: 1, records: [rec(2, { rows: [J], value: 'k' })] }])
  assert.equal(s.client.rt.seq - before, 3, 'one a run')
})

test('each record keeps its own version: after a run of K at 1, K.n at 2 and J at 1, a new link\'s first commit names K at 2 and J at 1 (data-store.2)', async () => {
  const { s, f } = await ready()
  await delta(s, [{ step: EPOCH_MS, records: [rec(1, { rows: [K], value: { n: 1 } }), rec(2, { rows: [K], path: ['n'], value: 5 }), rec(1, { rows: [J], value: 'j' })] }])
  let first: Any = null
  f.data.connect((_v: unknown, c: Any) => { first = c })
  await settle()
  assert.deepEqual(Object.fromEntries(first.diff.map((e: Any) => [e.key, e.version])), { [K]: versionText(0, 2), [J]: versionText(0, 1) })
})

test('a throw in a first call is one printer line; a throw in one link\'s call skips none of the others\' (fault.1)', async () => {
  const { s, f } = await ready()
  let threw = false
  const caught = (): void => { threw = true }
  process.once('uncaughtException', caught)
  try {
    f.data.connect(() => { throw new Error('the first call threw') })
    await settle()
  } finally {
    process.removeListener('uncaughtException', caught)
  }
  assert.equal(threw, false, 'never thrown out of the microtask')
  assert.equal(s.printed.length, 1)
  const got: string[] = []
  f.data.connect((_v: unknown, c: Any) => { if (!c.first) throw new Error('x') })
  f.data.connect((_v: unknown, c: Any) => { if (!c.first) got.push('b') })
  await settle()
  await f.set([K], 1)
  assert.deepEqual(got, ['b'], 'the link after the throwing one is called')
})

test('connect then disconnect before the first microtask: no call, and closed resolves', async () => {
  const { f } = await ready()
  let calls = 0
  const h = f.data.connect(() => { calls++ })
  h.disconnect()
  await settle()
  assert.equal(calls, 0)
  assert.equal(await settled(h.closed), true)
})

test('a partition\'s first commit holds its own row alone, with its version (commit-object.1)', async () => {
  const { s, f } = await ready()
  await f.set([K], { n: 1 })
  await f.set([J], { n: 2 })
  await f.set([K], { n: 3 })
  let first: Any = null
  f.data[K].connect((_v: unknown, c: Any) => { first = c })
  await settle()
  assert.deepEqual(first.diff.map((e: Any) => [e.type, e.key, e.version]), [['add', K, versionText(0, 2)]])
  assert.equal(first.version, versionText(0, 2))
  assert.equal(s.faults.length, 0)
})

test('C4: c.version on a row\'s link is the write\'s ack.version and its entry\'s, on a field\'s link the row\'s, on a first commit the row\'s at the picture; a whole\'s has none; made once, when first read (connect.9)', async () => {
  const w = keeper()
  const { s, f } = await ready(w.fn)
  const p = keeper()
  const n = keeper()
  f.data[K].connect(p.fn)
  f.data[K].n.connect(n.fn)
  await settle()
  const firstNone = p.got.at(-1)!.c
  const made = (): number => s.client.folds.versions ?? 0
  const before = made()
  const ack = await f.set([K], { n: 1 })
  await settle()
  const pc = p.got.at(-1)!.c
  assert.notEqual(pc, firstNone)
  assert.equal(made(), before, 'a commit no callback reads makes no version text')
  assert.equal(pc.version, ack.version)
  assert.equal(made(), before + 1, 'made when first read')
  assert.equal(pc.version, pc.version, 'the same string')
  assert.equal(made(), before + 1, 'read twice, made once')
  assert.equal(pc.diff[0].version, ack.version, 'the entry\'s version')
  assert.equal(n.got.at(-1)!.c.version, ack.version, 'a field\'s link: the row\'s version')
  assert.equal(w.got.at(-1)!.c.version, undefined, 'a whole\'s commit has none')
  assert.equal(firstNone.version, undefined, 'a first commit with no row there')
  // A second write, of a field: the row's version after it.
  const ack2 = await f.set([K, 'n'], 2)
  await settle()
  assert.equal(p.got.at(-1)!.c.version, ack2.version)
  assert.notEqual(ack2.version, ack.version)
  // A new link's first commit: the row's version at its picture.
  let first: Any = null
  f.data[K].connect((_v: unknown, c: Any) => { first = c })
  await settle()
  assert.equal(first.first, true)
  assert.equal(first.version, ack2.version)
  // A removed row: the remove's version, the row's last change.
  const gone = await f.remove([K])
  await settle()
  const rc = p.got.at(-1)!.c
  assert.equal(rc.diff[0].type, 'remove')
  assert.equal(rc.version, gone.version)
  // Commits nobody reads: none made.
  const quiet = made()
  const calls = p.got.length
  await f.set([K], { n: 7 })
  await f.set([K], { n: 8 })
  await settle()
  assert.equal(p.got.length - calls, 2, 'two commits')
  assert.equal(made(), quiet, 'no text for commits nobody read')
  assert.equal(s.faults.length, 0)
})

test('C4: one run of K at 1, K.n at 2 and J at 1: each partition\'s c.version is its own row\'s last change, its own entry\'s (connect.9)', async () => {
  const { s, f } = await ready()
  const k = keeper()
  const j = keeper()
  f.data[K].connect(k.fn)
  f.data[J].connect(j.fn)
  await settle()
  await delta(s, [{ step: EPOCH_MS, records: [rec(1, { rows: [K], value: { n: 1 } }), rec(2, { rows: [K], path: ['n'], value: 5 }), rec(1, { rows: [J], value: 'j' })] }])
  const kc = k.got.at(-1)!.c
  const jc = j.got.at(-1)!.c
  assert.deepEqual([kc.first, jc.first], [false, false])
  assert.deepEqual([kc.diff[0].key, jc.diff[0].key], [K, J])
  // A place taken from the row's first record, or another row's, gives the wrong version.
  assert.equal(kc.version, versionText(0, 2), 'K: its last record, K.n at 2')
  assert.equal(kc.version, kc.diff[0].version)
  assert.equal(jc.version, versionText(0, 1), 'J: its own record, not K\'s')
  assert.equal(jc.version, jc.diff[0].version)
  assert.equal(s.faults.length, 0)
})

test('C4: a fresh picture\'s commit on a ready partition\'s link: c.version is the row\'s version in the picture, its entry\'s (connect.9, subscribe.12)', async () => {
  const { s, f } = await ready()
  s.put({ [K]: { n: 1 } })
  await settle()
  const k = keeper()
  f.data[K].connect(k.fn)
  await settle()
  assert.equal(k.got.at(-1)!.c.version, versionText(0, 1))
  // The next write is held back, then a skipped record makes the whole take a fresh picture,
  // which brings it: the picture's put is the partition's one commit of differences.
  s.auto.deltas = false
  s.put({ [K]: { n: 2 } })
  const ws = w0(s)
  const skipped: LogRecord = { seq: 2, more: NONE, body: { kind: 'skipped', code: 5, bits: 0 }, tail: new Uint8Array([1, 2]) }
  s.delta(ws.link, { sub: ws.sub.sub, touched: [{ slot: slot(K), at: { epoch: 0, seq: 2 } }], runs: [{ timeStep: 1, records: [skipped] }] })
  s.flush()
  await settle()
  assert.notEqual(w0(s), ws, 'a fresh picture')
  const c = k.got.at(-1)!.c
  assert.equal(c.first, false)
  assert.deepEqual(c.diff.map((e: Any) => [e.type, e.key, e.version]), [['update', K, versionText(0, 2)]])
  assert.deepEqual(k.got.at(-1)!.v, { n: 2 })
  assert.equal(c.version, versionText(0, 2), 'the picture row\'s version')
  assert.equal(c.version, c.diff[0].version)
  assert.equal(s.faults.length, 0)
})

test('C7: an entry\'s version is data\'s, the row\'s after the commit: a last record data refuses names none of its own (data-sink.4; spec/SURFACE.md 5.5, "A diff entry\'s version")', async () => {
  const { s, f } = await ready()
  const k = keeper()
  f.data[K].connect(k.fn)
  await settle()
  await delta(s, [{ step: EPOCH_MS, records: [rec(1, { rows: [K], value: { n: 1 } })] }])
  // (a) A row there: a field write at 2, then a nested insert at 3, which data refuses.
  await delta(s, [{ step: 1, records: [rec(2, { rows: [K], path: ['n'], value: 2 }), rec(3, { rows: [K], type: 'insert', path: ['x'], value: 1 })] }])
  assert.equal(s.faults.length, 1, 'data\'s refusal, named')
  const c = k.got.at(-1)!.c
  assert.deepEqual(c.diff.map((e: Any) => [e.type, e.key, e.version]), [['update', K, versionText(0, 2)]], 'the entry: the record applied')
  assert.equal(c.version, versionText(0, 2), 'c.version: the same')
  const got = await f.data[K].get({ version: true })
  assert.deepEqual(got, { value: { n: 2 }, version: versionText(0, 2) }, 'get({ version: true }) agrees')
  // (b) A row removed: its remove at 4, then a field write at 5, which data refuses (the row is gone).
  await delta(s, [{ step: 1, records: [rec(4, { rows: [K], type: 'remove' }), rec(5, { rows: [K], path: ['n'], value: 3 })] }])
  assert.equal(s.faults.length, 2, 'data\'s refusal, named')
  const r = k.got.at(-1)!.c
  assert.deepEqual(r.diff.map((e: Any) => [e.type, e.key, e.version]), [['remove', K, versionText(0, 4)]], 'the entry: the remove\'s version')
  assert.equal(r.version, versionText(0, 4), 'c.version: the same')
  assert.equal(await f.data[K].get({ version: true }), undefined)
})

// ---- An entry's version, from `data`'s diff ----

test('a run whose writes on a row cancel out gives its entry and c.version the row\'s version after the run, as get({ version: true }) does (data-sink.4)', async () => {
  const { s, f } = await ready()
  const k = keeper()
  f.data[K].connect(k.fn)
  await settle()
  await delta(s, [{ step: EPOCH_MS, records: [rec(1, { rows: [K], value: { n: 1 } })] }])
  // (a) n to 2 at 2, then back to 1 at 3: every leaf the run wrote reads as before, so data's
  // diff leaves the row out, while its version column holds 3.
  await delta(s, [{ step: 1, records: [rec(2, { rows: [K], path: ['n'], value: 2 }), rec(3, { rows: [K], path: ['n'], value: 1 })] }])
  const a = k.got.at(-1)!.c
  assert.deepEqual(a.diff.map((e: Any) => [e.type, e.key, e.version]), [['update', K, versionText(0, 3)]], 'the entry: the version column\'s')
  assert.equal(a.version, versionText(0, 3), 'c.version: the same')
  assert.deepEqual(await f.data[K].get({ version: true }), { value: { n: 1 }, version: versionText(0, 3) }, 'get({ version: true }) agrees')
  // (b) a field x set at 4, then removed at 5.
  await delta(s, [{ step: 1, records: [rec(4, { rows: [K], path: ['x'], value: 5 }), rec(5, { rows: [K], type: 'remove', path: ['x'] })] }])
  const b = k.got.at(-1)!.c
  assert.deepEqual(b.diff.map((e: Any) => [e.type, e.key, e.version]), [['update', K, versionText(0, 5)]], 'the entry: the version column\'s')
  assert.equal(b.version, versionText(0, 5), 'c.version: the same')
  assert.deepEqual(await f.data[K].get({ version: true }), { value: { n: 1 }, version: versionText(0, 5) }, 'get({ version: true }) agrees')
  assert.equal(s.faults.length, 0)
})

test('a fold whose fault throws past its commit leaves no version behind for a later run to read', async () => {
  const { runtime, store } = await import('../src/data.ts')
  const { fold, runWrite } = await import('../src/fold.ts')
  // As a server's life's client: a fault throws (server/main.ts's maker).
  const fault = (e: unknown): never => { throw e }
  const st = store(runtime(), fault)
  const f = { store: st, tally: { lanes: 0, runs: 0, commits: 0, delivered: 0, made: 0, heldTrips: 0, parts: 0 }, fault }
  const at = (seq: number, type: Change['type'], path: string[], value?: unknown): { change: Change, version: { epoch: number, seq: number } } =>
    ({ change: { type, rows: [K], path, at: null, value }, version: { epoch: 0, seq } })
  fold(f, runWrite([at(1, 'update', [], { n: 1 })]))
  // n to 5 at 6, then a nested insert at 7, which data refuses: the fault throws out of the fold.
  assert.throws(() => fold(f, runWrite([at(6, 'update', ['n'], 5), at(7, 'insert', ['x'], 1)])), /nested insert/)
  assert.equal(st.version(K), 6)
  // n to 8 at 8, then back to 5 at 9: data's diff leaves the row out; its column holds 9.
  const got = fold(f, runWrite([at(8, 'update', ['n'], 8), at(9, 'update', ['n'], 5)]))
  assert.deepEqual(got.map((e) => [e.type, e.key, e.version]), [['update', K, versionText(0, 9)]])
  assert.equal(st.version(K), 9)
})

test('a write whose diff no one reads leaves no commit behind: the rows a selection\'s end removed are let go with it', async () => {
  const { runtime, store } = await import('../src/data.ts')
  const { foldIn, pictureWrite } = await import('../src/fold.ts')
  const st = store(runtime(), () => {})
  const f = { store: st, tally: { lanes: 0, runs: 0, commits: 0, delivered: 0, made: 0, heldTrips: 0, parts: 0 }, fault: () => {} }
  foldIn(f, pictureWrite([], [{ key: K, version: { epoch: 0, seq: 1 }, value: { n: 1 } }]))
  assert.deepEqual([st.row(K), st.changed().size], [{ n: 1 }, 0])
  foldIn(f, pictureWrite([K], []))
  assert.deepEqual([st.keys(), st.changed().size], [[], 0])
  assert.deepEqual([f.tally.lanes, f.tally.runs], [2, 2])
})
