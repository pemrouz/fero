// The log over a link, the client's half (spec/LOG.md picks 9 to 13, tests C1 to C6): `changes()`
// against frames the tests write, as `flow`'s reader would send them. C1 the forms and refusals; C2
// the writes that wait for the open; C3 entries and values at, above and below a row; C4 a retry
// before and after the first entry; C5 the commit object's records and the depth 2 cut; C6 the
// line's gate; and the bound: the client holds at most a reader's window and one message.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { type EntryAt, type SlotAt } from '../src/codec/cursor.ts'
import { LOG, LOG_READ } from '../src/codec/flow.ts'
import { BAD_CURSOR, END_CODE, EXPIRED, RETRY } from '../src/codec/code.ts'
import { Writer } from '../src/codec/num.ts'
import { type LogRecord, MARK_STREAM } from '../src/codec/record.ts'
import { versionText } from '../src/codec/version.ts'
import { type Step } from '../src/codec/change.ts'
import { cursorText } from '../src/positions.ts'
import { type Commit, type Entry as Diffed, commit, deliver } from '../src/fold.ts'
import { LiveLink } from '../src/connect.ts'
import { AGAIN_MS } from '../src/net.ts'
import { ended } from '../src/handle.ts'
import { FROM, type Issued } from '../src/write.ts'
import { FeroError } from '../src/error.ts'
import { open } from '../src/index.ts'
import { switchAllOn, switchOff } from '../src/rule.ts'
import { EPOCH_MS, Script, answer, opened, settle, type Any, type ScriptOptions, type ServerSub } from './script.ts'
import { J, K, M, X, change, go, keeper, slot } from './reading.ts'
import { putDelta } from './server-half.ts'

// A run that switches a rule off itself (RULE_OFF, tools/bite.mjs) keeps it off for the file: a
// test that switches one off for itself skips.
const ruleRun = (t: { skip: (m: string) => void }): boolean => {
  if ((process.env.RULE_OFF ?? '') === '') return false
  t.skip('a rule is off for the run')
  return true
}

// ---- The tests' server ----

/** A script with `orders` open, whose log readers' frames the test writes. */
const start = async (opts: ScriptOptions = {}): Promise<{ s: Script, f: Any, data: Any }> => {
  const s = new Script(opts)
  const f: Any = await opened(s)
  s.auto.subs = false
  return { s, f, data: f.data }
}

/** The log readers' SUBs, in order. */
const logs = (s: Script): ServerSub[] => s.subs.filter((x) => x.sub.selector === LOG_READ)
const lastLog = (s: Script): ServerSub => {
  const x = logs(s).at(-1)
  assert.ok(x !== undefined, 'no log reader\'s SUB')
  return x
}

/** The latest log reader's SUB of group `g`. */
const ofGroup = (s: Script, g: number): ServerSub => {
  const x = logs(s).filter((y) => y.sub.group === g).at(-1)
  assert.ok(x !== undefined, `no log reader's SUB of group ${g}`)
  return x
}

/** An entry of a group's log. */
const place = (index: number, count = 0): EntryAt => ({ epoch: 0, index, count })

/** One slot's place. */
const at = (sl: number, seq: number, epoch = 0): { slot: number, at: { epoch: number, seq: number } } => ({ slot: sl, at: { epoch, seq } })

/** A log reader's SNAP of no row at `place`, one part; below a row it holds `row`. */
const snapOn = (s: Script, ss: ServerSub, place: ReturnType<typeof at>[], row?: { key: string, seq: number, value: unknown }): void => {
  s.snap(ss.link, { sub: ss.sub.sub, first: true, last: true, place, at: null, rows: row === undefined ? [] : [{ key: [row.key], version: { epoch: 0, seq: row.seq }, value: row.value }] })
}

/** The root's SNAP: its group's entry `index`, and no slot. */
const rootSnap = (s: Script, ss: ServerSub, index: number): void => { s.snap(ss.link, { sub: ss.sub.sub, first: true, last: true, place: [], at: place(index), rows: [] }) }

/** A DELTA of one run on `ss`, on the root of entry `index`: each record's slot listed at its last sequence there. */
const feed = (s: Script, ss: ServerSub, records: LogRecord[], step = 1, index?: number): number => {
  const top = new Map<number, number>()
  for (const r of records) {
    const b = r.body
    const sl = b.kind === 'change' ? slot(b.change.rows[0] as string) : b.kind === 'outcome' ? slot(b.rows[0] as string) : b.kind === 'mark' ? b.slot : -1
    top.set(sl, Math.max(top.get(sl) ?? 0, r.seq))
  }
  const d = { sub: ss.sub.sub, touched: [...top].sort((a, b) => a[0] - b[0]).map(([sl, seq]) => at(sl, seq)), whole: index !== undefined, runs: [{ timeStep: step, index, records }] }
  s.delta(ss.link, d)
  const w = new Writer(64)
  putDelta(w, d)
  return w.n
}

/** An END on `ss`. */
const endOn = (s: Script, ss: ServerSub, code: number, earliest: ReturnType<typeof at>[] | null = null): void => {
  s.end(ss.link, { sub: ss.sub.sub, code, where: null, earliest })
}

/** A change record of a remove fero made: an expiry, with its reason. */
const expiry = (key: string, seq: number): LogRecord => ({ ...change(key, seq, undefined), body: { kind: 'change', numbers: { stream: 0n, number: 0, floor: 0 }, change: { type: 'remove', rows: [key], path: [], at: null, value: undefined } }, reason: 'ttl' })

/** A change record of a remove of `key`'s row. */
const removal = (key: string, seq: number): LogRecord => ({ ...change(key, seq, undefined), body: { kind: 'change', numbers: { stream: 1n, number: seq, floor: 0 }, change: { type: 'remove', rows: [key], path: [], at: null, value: undefined } } })

/** A row's cursor text, at `place`. */
const cursorOf = (s: Script, place: SlotAt): string => cursorText(s.idOf('orders'), 1, place)

/** The whole resource's cursor text: each group's entry. */
const rootOf = (s: Script, ...groups: [group: number, index: number, count?: number][]): string =>
  cursorText(s.idOf('orders'), 1, groups.map(([group, index, count]) => ({ group, ...place(index, count) })))

/** What a reader's `next()` gave within one settle: an entry, 'done', an error, or 'waits'. */
const probe = (it: AsyncIterator<unknown>): { got: unknown } => {
  const box: { got: unknown } = { got: 'waits' }
  it.next().then((r) => { box.got = r.done === true ? 'done' : r.value }, (e: unknown) => { box.got = e })
  return box
}

/** Every entry a reader gives now, until it waits or ends: the probe of its next() is the last. */
const drain = async (it: AsyncIterator<unknown>): Promise<{ entries: Any[], last: { got: unknown } }> => {
  const entries: Any[] = []
  for (;;) {
    const p = probe(it)
    await settle()
    if (p.got === 'waits' || p.got === 'done' || p.got instanceof Error) return { entries, last: p }
    entries.push(p.got)
  }
}

/** A reader of `lens` with `opts`, and its iterator. */
const reader = (lens: Any, opts?: unknown): { r: Any, it: AsyncIterator<unknown> } => {
  const r = lens.changes(opts)
  return { r, it: r[Symbol.asyncIterator]() }
}

/** The sub's own CREDITs, after its SUB. */
const subCredits = (s: Script, ss: ServerSub): number[] => s.credits.filter((c) => c.link === ss.link && c.sub === ss.sub.sub).map((c) => c.bytes)

const throwsCode = (fn: () => unknown, code: string, hint?: RegExp): void => {
  assert.throws(fn, (e: unknown) => e instanceof FeroError && e.code === code && (hint === undefined || hint.test(e.hint)), `${code}`)
}

// ---- C1: the forms and refusals ----

test('C1: changes() on a row sends one SUB at the call: selector 4 in mode 2, its partition\'s group, the lens, its start and end in the body; then the sub\'s window, 1 MiB unset (changes.1; LOG.md picks 1, 8, 9)', async () => {
  const { s, data } = await start()
  const before = s.subs.length
  data[K].changes()
  await settle()
  assert.equal(s.subs.length - before, 1, 'one SUB, sent with no loop over it')
  const ss = lastLog(s)
  assert.deepEqual([ss.sub.selector, ss.sub.mode, ss.sub.group, ss.sub.key, ss.sub.cursor], [LOG_READ, LOG, 0, null, []])
  assert.deepEqual(ss.sub.log, { rows: [K], path: [], start: { kind: 'place' }, end: { kind: 'never' } }, 'from now, the default, with no end')
  assert.deepEqual(subCredits(s, ss), [2 ** 20], 'its window, sent after its SUB')
  // A field's lens, and one of group 1.
  data[X].a.b.changes({ credit: '64KB' })
  await settle()
  const fx = lastLog(s)
  assert.deepEqual([fx.sub.group, fx.sub.log?.rows, fx.sub.log?.path], [1, [X], ['a', 'b']])
  assert.deepEqual(subCredits(s, fx), [65_536])
})

test('C1: each start and end as app code gives it, in the SUB\'s body and field 6 (positions.6, position-args.2; LOG.md pick 10)', async () => {
  const { s, data } = await start()
  const cur = cursorOf(s, at(slot(K), 4))
  const cases: [unknown, unknown, unknown, unknown[]][] = [
    [{ from: 'earliest' }, { kind: 'earliest' }, { kind: 'never' }, []],
    [{ from: -5, to: 'latest' }, { kind: 'back', count: 5 }, { kind: 'place', place: [] }, []],
    [{ from: new Date(EPOCH_MS + 7) }, { kind: 'time', ms: EPOCH_MS + 7 }, { kind: 'never' }, []],
    [{ from: versionText(0, 9), to: versionText(0, 12) }, { kind: 'version', version: { epoch: 0, seq: 9 } }, { kind: 'version', version: { epoch: 0, seq: 12 } }, []],
    [{ from: cur, to: new Date(EPOCH_MS + 50) }, { kind: 'place' }, { kind: 'time', ms: EPOCH_MS + 50 }, [at(slot(K), 4)]],
    [{ from: 'latest', to: cur }, { kind: 'place' }, { kind: 'place', place: [at(slot(K), 4)] }, []],
    // A remove of a row never written is told (0, 0), which no commit holds: the place before them all.
    [{ from: versionText(0, 0), to: versionText(0, 0) }, { kind: 'place' }, { kind: 'place', place: [at(slot(K), 0)] }, [at(slot(K), 0)]],
  ]
  for (const [opts, startAt, end, cursor] of cases) {
    data[K].changes(opts)
    await settle()
    const ss = lastLog(s)
    assert.deepEqual([ss.sub.log?.start, ss.sub.log?.end, ss.sub.cursor], [startAt, end, cursor], JSON.stringify(opts))
  }
  // A promise of a cursor is awaited first: its SUB goes once it resolves.
  const n = logs(s).length
  let give: (c: string) => void = () => {}
  data[K].changes({ from: new Promise<string>((ok) => { give = ok }) })
  await settle()
  assert.equal(logs(s).length, n, 'nothing sent before the promise resolves')
  give(cur)
  await settle()
  assert.deepEqual(lastLog(s).sub.cursor, [at(slot(K), 4)])
})

test('C1: the root reads one SUB a group, each its group\'s; its cursor\'s groups go to their own SUB (LOG.md pick 1)', async () => {
  const { s, data } = await start()
  data.changes({ from: rootOf(s, [0, 3, 2], [1, 8]), to: rootOf(s, [0, 9, 1]) })
  await settle()
  assert.equal(logs(s).length, 2)
  const [a, b] = [ofGroup(s, 0), ofGroup(s, 1)]
  assert.deepEqual([a.sub.group, a.sub.cursor, a.sub.at, a.sub.log], [0, [], place(3, 2), { rows: [], path: [], start: { kind: 'place' }, end: { kind: 'entry', at: place(9, 1) } }])
  assert.deepEqual([b.sub.group, b.sub.cursor, b.sub.at, b.sub.log?.end], [1, [], place(8), { kind: 'place', place: [] }], 'an end that names no place of the group is now')
  assert.deepEqual([subCredits(s, a), subCredits(s, b)], [[2 ** 20], [2 ** 20]])
})

test('C1: credit is a size in binary units, 1KB 1,024 bytes, from 64KB to 64MB; anything else is bad-arg at the call, nothing sent (V5-102; LOG.md pick 8)', async () => {
  const { s, data } = await start()
  for (const [credit, bytes] of [['64KB', 65_536], ['1MB', 2 ** 20], ['64MB', 2 ** 26], ['1.5MB', 1_572_864], ['65536B', 65_536], ['0.0625MB', 65_536], ['64 KB', 65_536]] as const) {
    data[K].changes({ credit })
    await settle()
    assert.deepEqual(subCredits(s, lastLog(s)), [bytes], credit)
  }
  const n = logs(s).length
  for (const credit of ['63KB', '65MB', '1GB', 65_536, '64kb', 'KB', '-64KB', 'NaNKB', null]) {
    throwsCode(() => data[K].changes({ credit }), 'bad-arg', /64KB to 64MB/)
  }
  await settle()
  assert.equal(logs(s).length, n)
})

test('C1: a position that names nothing, or names more than the lens, is refused at the call; a cursor of another resource is bad-cursor; the options are checked (positions.6, position-args.2, log-reader.2, subscribe.35)', async () => {
  const { s, data } = await start()
  const n = logs(s).length
  throwsCode(() => data[K].changes({ from: 5 }), 'bad-position', /negative/)
  throwsCode(() => data[K].changes({ from: 1_700_000_000_000 }), 'bad-position', /Date/)
  throwsCode(() => data[K].changes({ from: new Date(NaN) }), 'bad-position', /valid Date/)
  throwsCode(() => data.changes({ from: versionText(0, 9) }), 'bad-position', /one partition/)
  throwsCode(() => data.changes({ from: -5 }), 'bad-position', /one partition/)
  throwsCode(() => data[K].changes({ to: -5 }), 'bad-position', /End at/)
  throwsCode(() => data[K].changes({ to: 'earliest' }), 'bad-position', /End at/)
  throwsCode(() => data[K].changes({ from: cursorText(new Uint8Array(16).fill(3), 1, at(slot(K), 1)) }), 'bad-cursor', /this resource/)
  throwsCode(() => data[K].changes({ from: cursorOf(s, at(slot(J), 1)) }), 'bad-cursor', /this lens/)
  // The open learned incarnation 1 (script.ts): a cursor of 2 is from before a restore (C9).
  throwsCode(() => data[K].changes({ from: cursorText(s.idOf('orders'), 2, at(slot(K), 1)) }), 'bad-cursor', /at the restore/)
  throwsCode(() => data[K].changes({ to: cursorText(s.idOf('orders'), 0, at(slot(K), 1)) }), 'bad-cursor', /at the restore/)
  throwsCode(() => data[K].changes({ from: 'x'.repeat(30) }), 'bad-cursor')
  throwsCode(() => data[K].changes({ after: 1 }), 'bad-arg', /from, to, credit, signal and until/)
  throwsCode(() => data[K].changes(5), 'bad-arg')
  throwsCode(() => data[K].changes({ signal: {} }), 'bad-arg', /signal/)
  throwsCode(() => data[K].changes({ until: {} }), 'bad-target', /until/)
  await settle()
  assert.equal(logs(s).length, n, 'nothing sent')
  // A promise of a bad position: the loop's first next() rejects with it, and no SUB goes.
  const { it } = reader(data[K], { from: Promise.resolve(5) })
  const p = probe(it)
  await settle()
  assert.ok(p.got instanceof FeroError && p.got.code === 'bad-position')
  assert.equal(logs(s).length, n)
})

test('C1: scan() stays no-such-method, its hint naming what it waits for and no stage of the build (LOG.md pick 12)', async () => {
  const { data } = await start()
  throwsCode(() => data.scan(), 'no-such-method', /pages/)
})

// ---- C2: the writes that wait for the open ----

test('C2: a write to the reader\'s partition made after the call waits until its first SNAP; one made before, and one to another partition, go at once (changes.1; LOG.md pick 9)', async () => {
  const { s, f, data } = await start()
  assert.notEqual(slot(J), slot(K))
  const sent = (): unknown[] => s.kind('write').map((g) => g.ask.item?.kind === 'write' ? g.ask.item.write.change.value : null)
  void f.set([K], 'before')
  data[K].changes()
  void f.set([K], 'after')
  void f.set([J], 'beside')
  void f.set([X], 'other group')
  await settle()
  assert.deepEqual(sent(), ['before', 'beside', 'other group'], 'the write after the call waits')
  const ss = lastLog(s)
  snapOn(s, ss, [at(slot(K), 1)])
  await go(s)
  assert.deepEqual(sent(), ['before', 'beside', 'other group', 'after'], 'it goes once the SNAP says the reader is open')
})

test('C2: a reader that starts and ends at fixed places holds no write: a cursor, \'earliest\', a version, a time (changes.1, V5-104)', async () => {
  const { s, f, data } = await start()
  const writes = (): number => s.kind('write').length
  const n = writes()
  data.changes({ from: 'earliest' })
  data[K].changes({ from: versionText(0, 9), to: versionText(0, 12) })
  data[K].changes({ from: new Date(EPOCH_MS + 7), to: new Date(EPOCH_MS + 50) })
  data[K].changes({ from: cursorOf(s, at(slot(K), 3)) })
  void f.set([K], 1)
  void f.set([X], 2)
  await settle()
  assert.equal(writes(), n + 2, 'no reader holds them')
})

test('C2: a part that starts or ends at now holds the writes to its own group until its first SNAP: \'latest\' on the root, a count back, an end at now, a cursor that does not name the group (changes.1, V5-104)', async () => {
  const { s, f, data } = await start()
  const all = (): unknown[] => s.kind('write').map((g) => g.ask.item?.kind === 'write' ? g.ask.item.write.change.value : null)
  const n = all().length
  const sent = (): unknown[] => all().slice(n)
  data.changes()
  void f.set([K], 'k')
  void f.set([X], 'x')
  await settle()
  assert.deepEqual(sent(), [], 'each waits for its group\'s part')
  rootSnap(s, ofGroup(s, 0), 0)
  await go(s)
  assert.deepEqual(sent(), ['k'], 'group 0\'s part is open: group 1\'s write still waits')
  rootSnap(s, ofGroup(s, 1), 0)
  await go(s)
  assert.deepEqual(sent(), ['k', 'x'])
  // A count back: the write waits for the first SNAP, not for the found start's.
  data[K].changes({ from: -3 })
  void f.set([K], 'back')
  await settle()
  assert.deepEqual(sent(), ['k', 'x'])
  snapOn(s, lastLog(s), [at(slot(K), 9)])
  await go(s)
  assert.deepEqual(sent(), ['k', 'x', 'back'])
  // An end at now holds, from a fixed start.
  data[K].changes({ from: 'earliest', to: 'latest' })
  void f.set([K], 'end')
  await settle()
  assert.deepEqual(sent(), ['k', 'x', 'back'])
  snapOn(s, lastLog(s), [at(slot(K), 10)])
  await go(s)
  assert.deepEqual(sent(), ['k', 'x', 'back', 'end'])
  // A root cursor that names group 0 alone: group 1's part starts at now.
  data.changes({ from: rootOf(s, [0, 10]) })
  void f.set([K], 'k2')
  void f.set([X], 'x2')
  await settle()
  assert.deepEqual(sent(), ['k', 'x', 'back', 'end', 'k2'])
  rootSnap(s, ofGroup(s, 1), 1)
  await go(s)
  assert.deepEqual(sent(), ['k', 'x', 'back', 'end', 'k2', 'x2'])
})

test('C2: now is no older than what this process has seen: a row\'s reader goes to another server, and the root\'s SUB says what it saw (positions.2; LOG.md pick 9)', async () => {
  const { s, f, data } = await start()
  // Three writes answered: two in group 0, one in group 1.
  const write = async (key: string, seq: number): Promise<void> => {
    s.auto.writes = false
    const w = f.set([key], seq)
    await settle()
    await answer(s, s.last(), { code: 0, version: { epoch: 0, seq } })
    await w
  }
  await write(K, 7)
  await write(M, 4)
  await write(X, 2)
  const all = [at(slot(K), 7), at(slot(M), 4)].sort((a, b) => a.slot - b.slot)
  // A row's start or end at now, and a count back from it, where the server asked lags: again elsewhere.
  for (const opts of [{}, { from: 'earliest', to: 'latest' }, { from: -2 }]) {
    const r = data[K].changes(opts)
    await settle()
    const first = lastLog(s)
    assert.deepEqual(first.sub.cursor, [], 'a place there would be its start')
    snapOn(s, first, [at(slot(K), 6)])
    await settle()
    assert.throws(() => r.cursor, FeroError, 'not open')
    // Another server, once it is dialled and its check passed.
    for (let i = 0; i < 3; i++) { s.tick(AGAIN_MS); await go(s) }
    const second = lastLog(s)
    assert.notEqual(second, first)
    assert.notEqual(second.link, first.link)
    snapOn(s, second, [at(slot(K), 7)])
    await settle()
    s.tick(AGAIN_MS)
    await go(s)
    assert.equal(lastLog(s), second, 'this one holds it')
    r.disconnect()
  }
  // A fixed start and no end do not turn on now.
  const fixed = data[K].changes({ from: 'earliest' })
  await settle()
  const one = lastLog(s)
  snapOn(s, one, [at(slot(K), 6)])
  s.tick(AGAIN_MS)
  await go(s)
  assert.equal(lastLog(s), one)
  fixed.disconnect()
  // The root names them where now stands: as its start, else as its end.
  const asked = (g: number): unknown => { const { cursor, at: place, log } = ofGroup(s, g).sub; return [cursor, place ?? null, log?.end] }
  const text = rootOf(s, [0, 10], [1, 10]), never = { kind: 'never' }, end = (place: SlotAt[]): unknown => ({ kind: 'place', place })
  const two = [at(slot(X), 2)]
  data.changes()
  await settle()
  assert.deepEqual([asked(0), asked(1)], [[all, null, never], [two, null, never]])
  data.changes({ from: 'earliest', to: 'latest' })
  await settle()
  assert.deepEqual([asked(0), asked(1)], [[[], null, end(all)], [[], null, end(two)]])
  data.changes({ from: text, to: 'latest' })
  await settle()
  assert.deepEqual(asked(0), [[], place(10), end(all)])
  data.changes({ from: text, to: text })
  await settle()
  assert.deepEqual(asked(0), [[], place(10), { kind: 'entry', at: place(10) }])
})

test('C2: a reader that ends, or is disconnected, before its SNAP holds nothing more (changes.1)', async () => {
  const { s, f, data } = await start()
  const writes = (): number => s.kind('write').length
  const n = writes()
  const r = data[K].changes()
  void f.set([K], 3)
  await settle()
  assert.equal(writes(), n)
  r.disconnect()
  await settle()
  assert.equal(writes(), n + 1)
  data[K].changes()
  void f.set([K], 4)
  await settle()
  endOn(s, lastLog(s), EXPIRED, [at(slot(K), 1)])
  await go(s)
  assert.equal(writes(), n + 2)
})

test('C2: with changes.1 off a write goes before now\'s SNAP', async (t) => {
  if (ruleRun(t)) return
  switchOff('changes.1')
  try {
    const { s, f, data } = await start()
    const n = s.kind('write').length
    data[K].changes()
    void f.set([K], 1)
    await settle()
    assert.equal(s.kind('write').length, n + 1)
  } finally {
    switchAllOn()
  }
})

// ---- C3: entries and values at, above and below a row ----

test('C3: a row\'s entries: the frozen record, value the whole row a whole-row record wrote, else undefined; partition, each record\'s own version, the run\'s time, source; reason on a remove fero made (changes.2, positions.4)', async () => {
  const { s, data } = await start()
  const { r, it } = reader(data[K])
  await settle()
  const ss = lastLog(s)
  snapOn(s, ss, [at(slot(K), 4)])
  feed(s, ss, [change(K, 5, { n: 1 }), change(K, 6, 2, ['n'])], 3)
  feed(s, ss, [removal(K, 7)], 2)
  feed(s, ss, [expiry(K, 8)], 1)
  await go(s)
  const { entries, last } = await drain(it)
  assert.equal(last.got, 'waits')
  assert.deepEqual(entries.map((e) => [e.rec.type, e.rec.key, e.rec.value, e.value, e.partition, e.version, e.time, e.source, e.reason]), [
    ['update', [K], { n: 1 }, { n: 1 }, K, versionText(0, 5), 3, 'orders', undefined],
    ['update', [K, 'n'], 2, undefined, K, versionText(0, 6), 3, 'orders', undefined],
    ['remove', [K], undefined, undefined, K, versionText(0, 7), 5, 'orders', undefined],
    ['remove', [K], undefined, undefined, K, versionText(0, 8), 6, 'orders', 'ttl'],
  ])
  const [e] = entries
  assert.ok(Object.isFrozen(e) && Object.isFrozen(e.rec) && Object.isFrozen(e.rec.value) && e.value === e.rec.value, 'frozen, and the value is the record\'s, never a copy')
  assert.equal(r.cursor, cursorOf(s, at(slot(K), 8)), 'the cursor after the last entry given')
})

test('C3: a record at or below the reader\'s place is dropped; the cursor moves past a message whose records gave no entry once the loop has taken the entries before it', async () => {
  const { s, data } = await start()
  const { r, it } = reader(data[K])
  await settle()
  const ss = lastLog(s)
  snapOn(s, ss, [at(slot(K), 4)])
  feed(s, ss, [change(K, 4, 'old'), change(K, 5, 'new')])
  await go(s)
  const { entries } = await drain(it)
  assert.deepEqual(entries.map((e) => e.rec.value), ['new'])
  assert.equal(r.cursor, cursorOf(s, at(slot(K), 5)))
})

test('C3: the root\'s entries, of every partition, in log order; each partition its row\'s key', async () => {
  const { s, data } = await start()
  const { it } = reader(data)
  await settle()
  const [a, b] = [ofGroup(s, 0), ofGroup(s, 1)]
  rootSnap(s, a, 0)
  rootSnap(s, b, 0)
  feed(s, a, [change(K, 1, 'k'), change(J, 1, 'j')], 1, 1)
  await go(s)
  feed(s, b, [change(X, 1, 'x')], 1, 1)
  await go(s)
  const { entries } = await drain(it)
  assert.deepEqual(entries.map((e) => [e.partition, e.rec.value]), [[K, 'k'], [J, 'j'], [X, 'x']])
})

test('C3: with positions.4 off each record takes its DELTA\'s listed version', async (t) => {
  if (ruleRun(t)) return
  const { s, data } = await start()
  const { it } = reader(data[K])
  await settle()
  const ss = lastLog(s)
  snapOn(s, ss, [at(slot(K), 4)])
  feed(s, ss, [change(K, 5, 1), change(K, 6, 2)])
  switchOff('positions.4')
  try {
    await go(s)
    const { entries } = await drain(it)
    assert.notDeepEqual(entries.map((e) => e.version), [versionText(0, 5), versionText(0, 6)])
  } finally {
    switchAllOn()
  }
})

test('C3: with changes.2 off a field write\'s entry carries its value', async (t) => {
  if (ruleRun(t)) return
  const { s, data } = await start()
  const { it } = reader(data[K])
  await settle()
  const ss = lastLog(s)
  snapOn(s, ss, [at(slot(K), 4)])
  feed(s, ss, [change(K, 5, 2, ['n'])])
  switchOff('changes.2')
  try {
    await go(s)
    const { entries } = await drain(it)
    assert.equal(entries[0]?.value, 2)
  } finally {
    switchAllOn()
  }
})

/** The entries of a reader on `K.a` from now, its first SNAP holding the row `{ a: 1, b: 2 }`. */
const belowFromNow = async (records: LogRecord[]): Promise<Any[]> => {
  const { s, data } = await start()
  const { it } = reader(data[K].a)
  await settle()
  const ss = lastLog(s)
  snapOn(s, ss, [at(slot(K), 10)], { key: K, seq: 10, value: { a: 1, b: 2 } })
  feed(s, ss, records)
  await go(s)
  assert.deepEqual(s.faults, [])
  return (await drain(it)).entries
}

test('C3: below a row the value starts from the first SNAP\'s row: a record beside the lens gives nothing, one at it always an entry, one above only when the lens\'s value changed, an object from above always; each entry\'s value the lens\'s after it (log-reader.7)', async () => {
  const entries = await belowFromNow([
    change(K, 11, 3, ['b']),
    change(K, 12, 1, ['a']),
    change(K, 13, { a: 1, b: 4 }),
    change(K, 14, { a: 2 }),
    change(K, 15, 1, ['a', 'z']),
    change(K, 16, { a: { z: 1 } }),
    expiry(K, 17),
  ])
  assert.deepEqual(entries.map((e) => [e.version, e.value, e.reason]), [
    [versionText(0, 12), 1, undefined],
    [versionText(0, 14), 2, undefined],
    [versionText(0, 15), { z: 1 }, undefined],
    [versionText(0, 16), { z: 1 }, undefined],
    [versionText(0, 17), undefined, 'ttl'],
  ])
  assert.ok(entries.every((e) => Object.isFrozen(e.value) || typeof e.value !== 'object'))
  assert.deepEqual(entries[0].rec, { type: 'update', key: [K, 'a'], value: 1 }, 'the record as written')
})

test('C3: below a row from a place before now the feed\'s records up to the start are folded, not given; the value is built from the feed, not from the SNAP\'s row (log-reader.7; LOG.md pick 6\'s last point)', async () => {
  const { s, data } = await start()
  const { it } = reader(data[K].a, { from: -2 })
  await settle()
  const ss = lastLog(s)
  snapOn(s, ss, [at(slot(K), 10)], { key: K, seq: 10, value: { a: { x: 1, y: 2 } } })
  snapOn(s, ss, [at(slot(K), 6)])
  feed(s, ss, [change(K, 4, { a: { w: 0 } }), change(K, 6, null, ['a'])])
  feed(s, ss, [change(K, 7, 1, ['a', 'x']), change(K, 8, 2, ['a', 'y']), change(K, 9, 3, ['b'])])
  await go(s)
  const { entries } = await drain(it)
  assert.deepEqual(entries.map((e) => [e.version, e.value]), [[versionText(0, 7), { x: 1 }], [versionText(0, 8), { x: 1, y: 2 }]])
})

test('C3: below a row a found start at now takes the lens\'s value from the first SNAP\'s row, as a start from now does: its feed begins after it (log-reader.7; LOG.md pick 6)', async () => {
  for (const from of [new Date(EPOCH_MS + 7), versionText(0, 10)]) {
    const { s, data } = await start()
    const { it } = reader(data[K].a, { from })
    await settle()
    const ss = lastLog(s)
    snapOn(s, ss, [at(slot(K), 10)], { key: K, seq: 10, value: { a: 1, b: 2 } })
    snapOn(s, ss, [at(slot(K), 10)])
    feed(s, ss, [change(K, 11, { a: 1, b: 9 }), removal(K, 12), change(K, 13, 5, ['a'])])
    await go(s)
    assert.deepEqual(s.faults, [])
    const { entries } = await drain(it)
    assert.deepEqual(entries.map((e) => [e.version, e.value]), [[versionText(0, 12), undefined], [versionText(0, 13), 5]], String(from))
  }
  // On the root, a found start's second SNAP names its entry: it is placed there, and reads on.
  const { s, data } = await start()
  const { it } = reader(data, { from: new Date(EPOCH_MS + 7) })
  await settle()
  const [a, b] = [ofGroup(s, 0), ofGroup(s, 1)]
  for (const ss of [a, b]) for (let i = 0; i < 2; i++) rootSnap(s, ss, 10)
  feed(s, a, [change(K, 11, { a: 1 })], 1, 11)
  await go(s)
  assert.deepEqual(s.faults, [])
  assert.deepEqual((await drain(it)).entries.map((e) => e.version), [versionText(0, 11)])
})

test('C3: below a row from a place before now the feed may begin at a write at the lens, on a row the reader holds none of: the row is folded from a clean object, and the entries after the start carry the lens\'s value (log-reader.7; LOG.md pick 6\'s last point)', async () => {
  const { s, data } = await start()
  const { it } = reader(data[K].a, { from: -2 })
  await settle()
  const ss = lastLog(s)
  snapOn(s, ss, [at(slot(K), 10)], { key: K, seq: 10, value: { a: 3, b: 1 } })
  snapOn(s, ss, [at(slot(K), 6)])
  feed(s, ss, [change(K, 5, 7, ['a']), change(K, 6, 8, ['a'])])
  feed(s, ss, [change(K, 7, 9, ['a']), change(K, 8, { a: 3, b: 1 })])
  await go(s)
  assert.deepEqual(s.faults, [])
  const { entries } = await drain(it)
  assert.deepEqual(entries.map((e) => [e.version, e.value]), [[versionText(0, 7), 9], [versionText(0, 8), 3]])
})

test('C3: a reader below a row folds into a store of its own, whose lane() calls are not the subscriptions\': the client\'s count stays one lane() call a run (CL3)', async () => {
  const { s, data } = await start()
  const { it } = reader(data[K].a)
  await settle()
  const ss = lastLog(s)
  const was = { ...s.client.folds }
  snapOn(s, ss, [at(slot(K), 10)], { key: K, seq: 10, value: { a: 1, b: 2 } })
  feed(s, ss, [change(K, 11, 3, ['a']), change(K, 12, { a: 4 })])
  await go(s)
  assert.equal((await drain(it)).entries.length, 2)
  assert.equal(s.client.folds.lanes - was.lanes, s.client.folds.runs - was.runs)
})

test('C3: with log-reader.7 off a reader below a row gives an entry for each record on its path, with no value of its own', async (t) => {
  if (ruleRun(t)) return
  switchOff('log-reader.7')
  try {
    const entries = await belowFromNow([change(K, 11, 3, ['b']), change(K, 12, { a: 1, b: 4 })])
    assert.notDeepEqual(entries.map((e) => e.value), [])
  } finally {
    switchAllOn()
  }
})

test('C3: an END end ends the loop once its entries are taken, and closed resolves; expired rejects with the earliest place as a cursor; bad-cursor after a version is bad-position, after a cursor bad-cursor (LOG.md pick 3)', async () => {
  const { s, data } = await start()
  const one = reader(data[K], { to: 'latest' })
  await settle()
  const ss = lastLog(s)
  snapOn(s, ss, [at(slot(K), 4)])
  feed(s, ss, [change(K, 5, 1)])
  endOn(s, ss, END_CODE)
  await go(s)
  const { entries, last } = await drain(one.it)
  assert.deepEqual([entries.length, last.got], [1, 'done'])
  await one.r.closed
  // Expired.
  const two = reader(data[K], { from: 'earliest' })
  await settle()
  endOn(s, lastLog(s), EXPIRED, [at(slot(K), 40)])
  await go(s)
  const e = (await drain(two.it)).last.got as FeroError & { earliest: string }
  assert.ok(e instanceof FeroError && e.code === 'expired')
  assert.equal(e.earliest, cursorOf(s, at(slot(K), 40)), 'the earliest place, as a cursor to read from')
  await assert.rejects(two.r.closed, (x: unknown) => x === e)
  // bad-cursor: after a version, the client knows it sent one.
  const three = reader(data[K], { from: versionText(0, 99) })
  await settle()
  endOn(s, lastLog(s), BAD_CURSOR)
  await go(s)
  const b = (await drain(three.it)).last.got
  assert.ok(b instanceof FeroError && b.code === 'bad-position' && /partition/.test(b.hint), String(b))
  const four = reader(data[K], { from: cursorOf(s, at(slot(K), 99)) })
  await settle()
  endOn(s, lastLog(s), BAD_CURSOR)
  await go(s)
  const c = (await drain(four.it)).last.got
  assert.ok(c instanceof FeroError && c.code === 'bad-cursor', String(c))
})

test('C3: break, disconnect(), signal and until each end the reader: its SUB is ended at the server, the loop is done, closed resolves, and the listeners are dropped', async () => {
  const { s, data } = await start()
  const ended = (ss: ServerSub): boolean => s.ends.some((e) => e.link === ss.link && e.end.sub === ss.sub.sub)
  // break
  const one = data[K].changes()
  await settle()
  const ss1 = lastLog(s)
  snapOn(s, ss1, [at(slot(K), 4)])
  feed(s, ss1, [change(K, 5, 1), change(K, 6, 2)])
  await go(s)
  for await (const e of one) {
    assert.equal((e as Any).rec.value, 1)
    break
  }
  await settle()
  assert.ok(ended(ss1), 'break ends the SUB')
  await one.closed
  // disconnect()
  const two = reader(data[K])
  await settle()
  const p = probe(two.it)
  two.r.disconnect()
  two.r.disconnect()
  await settle()
  assert.equal(p.got, 'done')
  assert.ok(ended(lastLog(s)))
  // signal
  const ac = new AbortController()
  const three = reader(data[K], { signal: ac.signal })
  await settle()
  ac.abort()
  await settle()
  assert.equal(probe(three.it).got, 'waits')
  await settle()
  await three.r.closed
  assert.ok(ended(lastLog(s)))
  const aborted = reader(data[K], { signal: AbortSignal.abort() })
  await aborted.r.closed
  // until: a Node socket's shape, and a browser WebSocket's
  const listeners: (() => void)[] = []
  const sock = { destroyed: false, once: (ev: string, fn: () => void) => { assert.equal(ev, 'close'); listeners.push(fn) }, off: (_ev: string, fn: () => void) => { listeners.splice(listeners.indexOf(fn), 1) } }
  const four = reader(data[K], { until: sock })
  await settle()
  assert.equal(listeners.length, 1)
  listeners[0]!()
  await four.r.closed
  assert.ok(ended(lastLog(s)))
  const shut = reader(data[K], { until: { readyState: 3, close: () => {}, onclose: null, addEventListener: () => {}, removeEventListener: () => {} } })
  await shut.r.closed
  // A reader that ends otherwise drops its until's listener.
  const five = reader(data[K], { until: sock })
  await settle()
  assert.equal(listeners.length, 1)
  five.r.disconnect()
  assert.equal(listeners.length, 0, 'its listener dropped')
})

test('C3: in groups a row\'s reader gives its row\'s records alone: the partition\'s others are counted, not given; a room\'s gives each', async () => {
  const { s, data } = await start({ grouped: ['orders'] })
  const { it } = reader(data[K][J])
  await settle()
  const ss = lastLog(s)
  snapOn(s, ss, [at(slot(K), 0)])
  const two = (row: string, seq: number): LogRecord => ({ ...change(K, seq, { n: seq }), body: { kind: 'change', numbers: { stream: 1n, number: seq, floor: 0 }, change: { type: 'update', rows: [K, row], path: [], at: null, value: { n: seq } } } })
  feed(s, ss, [two(J, 1), two(X, 2), two(J, 3)])
  await go(s)
  const { entries } = await drain(it)
  assert.deepEqual(entries.map((e) => [e.rec.key, e.version]), [[[K, J], versionText(0, 1)], [[K, J], versionText(0, 3)]])
  // A room's gives each, its key whole.
  const room = reader(data[K])
  await settle()
  const all = lastLog(s)
  assert.deepEqual([ss.sub.log?.rows, all.sub.log?.rows], [[K, J], [K]])
  snapOn(s, all, [at(slot(K), 3)])
  feed(s, all, [two(J, 4), two(X, 5)])
  await go(s)
  assert.deepEqual((await drain(room.it)).entries.map((e) => [e.rec.key, e.rec.value]), [[[K, J], { n: 4 }], [[K, X], { n: 5 }]])
})

// ---- C4: a retry before and after the first entry ----

/** A reader's SUB after `END retry` on `ss`, once it goes again. */
const again = async (s: Script, ss: ServerSub): Promise<ServerSub> => {
  endOn(s, ss, RETRY)
  await go(s)
  s.tick(AGAIN_MS)
  await settle()
  const next = lastLog(s)
  assert.notEqual(next, ss, 'it went again')
  return next
}

test('C4: a retry before any SNAP sends the start as given; after the first SNAP, now\'s place, and an end at now as now\'s place (log-reader.5\'s client half; LOG.md pick 9)', async () => {
  const { s, data } = await start()
  reader(data[K], { to: 'latest' })
  await settle()
  const first = lastLog(s)
  const second = await again(s, first)
  assert.deepEqual([second.sub.log?.start, second.sub.cursor, second.sub.log?.end], [{ kind: 'place' }, [], { kind: 'place', place: [] }], 'no SNAP yet: as given')
  snapOn(s, second, [at(slot(K), 7)])
  await go(s)
  const third = await again(s, second)
  assert.deepEqual([third.sub.log?.start, third.sub.cursor, third.sub.log?.end], [{ kind: 'place' }, [at(slot(K), 7)], { kind: 'place', place: [at(slot(K), 7)] }], 'now\'s place, fixed at the first SNAP')
  assert.deepEqual(subCredits(s, third), [2 ** 20], 'each SUB its window')
})

test('C4: a count back before its second SNAP goes again with now\'s place in field 6; a found start after its second SNAP goes as that place; a version before any SNAP as itself', async () => {
  const { s, data } = await start()
  reader(data[K], { from: -3 })
  await settle()
  const a = lastLog(s)
  snapOn(s, a, [at(slot(K), 20)])
  await go(s)
  const b = await again(s, a)
  assert.deepEqual([b.sub.log?.start, b.sub.cursor], [{ kind: 'back', count: 3 }, [at(slot(K), 20)]])
  snapOn(s, b, [at(slot(K), 21)])
  snapOn(s, b, [at(slot(K), 15)])
  await go(s)
  const c = await again(s, b)
  assert.deepEqual([c.sub.log?.start, c.sub.cursor], [{ kind: 'place' }, [at(slot(K), 15)]], 'the start\'s place from its SNAP')
  reader(data[K], { from: versionText(0, 5) })
  await settle()
  const d = await again(s, lastLog(s))
  assert.deepEqual([d.sub.log?.start, d.sub.cursor], [{ kind: 'version', version: { epoch: 0, seq: 5 } }, []])
})

test('C4: a reader from \'earliest\' has no cursor before its second SNAP names its start: the log\'s start would end expired where a cut was made before it opened (LOG.md pick 2)', async () => {
  const { s, data } = await start()
  const { r } = reader(data[K], { from: 'earliest' })
  await settle()
  throwsCode(() => r.cursor, 'not-ready')
  const a = lastLog(s)
  snapOn(s, a, [at(slot(K), 20)])
  await go(s)
  throwsCode(() => r.cursor, 'not-ready')
  snapOn(s, a, [at(slot(K), 4)])
  await go(s)
  assert.equal(r.cursor, cursorOf(s, at(slot(K), 4)))
})

test('C4: a reader from \'earliest\' takes its second SNAP\'s place, where a cut left it, as its cursor; a retry before its first entry sends that place, not the log\'s start (LOG.md picks 2, 6)', async () => {
  const { s, data } = await start()
  const { r } = reader(data[K], { from: 'earliest' })
  await settle()
  const a = lastLog(s)
  snapOn(s, a, [at(slot(K), 20)])
  snapOn(s, a, [at(slot(K), 4)])
  await go(s)
  assert.equal(r.cursor, cursorOf(s, at(slot(K), 4)), 'the cut\'s place')
  const b = await again(s, a)
  assert.deepEqual([b.sub.log?.start, b.sub.cursor], [{ kind: 'place' }, [at(slot(K), 4)]], 'sent again from it')
})

test('C4: after an entry a retry sends the reader\'s place, the start never again; the records it took come again and are dropped', async () => {
  const { s, data } = await start()
  const { it } = reader(data[K], { from: -3 })
  await settle()
  const a = lastLog(s)
  snapOn(s, a, [at(slot(K), 20)])
  snapOn(s, a, [at(slot(K), 15)])
  feed(s, a, [change(K, 16, 'one'), change(K, 18, 'two')])
  await go(s)
  const b = await again(s, a)
  assert.deepEqual([b.sub.log?.start, b.sub.cursor], [{ kind: 'place' }, [at(slot(K), 18)]])
  snapOn(s, b, [at(slot(K), 20)])
  feed(s, b, [change(K, 18, 'two'), change(K, 20, 'three')])
  await go(s)
  const { entries } = await drain(it)
  assert.deepEqual(entries.map((e) => e.rec.value), ['one', 'two', 'three'])
})

test('C4: on the root from a cursor that does not name a group, that group starts at now: its place is its first SNAP\'s, the cursor names it once known, and read again from that cursor the group goes on from there (log-reader.5)', async () => {
  const { s, data } = await start()
  const { r } = reader(data, { from: rootOf(s, [0, 3]) })
  await settle()
  const [a, b] = [ofGroup(s, 0), ofGroup(s, 1)]
  assert.deepEqual([a.sub.at, b.sub.at], [place(3), undefined])
  rootSnap(s, a, 5)
  await go(s)
  throwsCode(() => r.cursor, 'not-ready')
  rootSnap(s, b, 8)
  await go(s)
  assert.equal(r.cursor, rootOf(s, [0, 3], [1, 8]))
  r.disconnect()
  reader(data, { from: r.cursor })
  await settle()
  assert.deepEqual([ofGroup(s, 0).sub.at, ofGroup(s, 1).sub.at], [place(3), place(8)])
})

// ---- PL3: a whole resource's place (LOG.md, "A whole resource's place") ----

test('PL3: on the root a loop stopped after each entry of a batch and taken up again gives each entry once: the cursor says how many of the entry\'s records were read, none once its last change is given (V5-110)', async () => {
  const outcome = (key: string, seq: number): LogRecord => ({ ...change(key, seq, null), body: { kind: 'outcome', numbers: { stream: 1n, number: seq, floor: 0 }, rows: [key], outcome: { kind: 'nothing' } } })
  const batch = [outcome(K, 5), change(K, 6, 'a'), change(J, 3, 'b'), outcome(J, 4), removal(K, 7), outcome(M, 9)]
  const [gave, counts] = [['a', 'b', undefined, 'c'], [0, 2, 3, 0, 0]]
  for (let stop = 0; stop <= 4; stop++) {
    const { s, data } = await start()
    // Both entries in one message: the first one's end is told by its run alone.
    const send = (ss: ServerSub): void => {
      s.delta(ss.link, { sub: ss.sub.sub, touched: [at(slot(K), 7), at(slot(J), 5), at(slot(M), 9)].sort((a, b) => a.slot - b.slot), whole: true, runs: [{ timeStep: 1, index: 41, records: batch }, { timeStep: 1, index: 43, records: [change(J, 5, 'c')] }] })
    }
    const one = reader(data, { from: rootOf(s, [0, 40], [1, 7]) })
    await settle()
    rootSnap(s, ofGroup(s, 0), 43)
    rootSnap(s, ofGroup(s, 1), 7)
    send(ofGroup(s, 0))
    await go(s)
    const got: unknown[] = []
    for (let i = 0; i < stop; i++) got.push(((await one.it.next()).value as Any).rec.value)
    const { cursor } = one.r
    assert.equal(cursor, rootOf(s, [0, stop === 0 ? 40 : stop === 4 ? 43 : 41, counts[stop]], [1, 7]), `after ${stop}`)
    one.r.disconnect()
    const two = reader(data, { from: cursor })
    await settle()
    const ss = ofGroup(s, 0)
    rootSnap(s, ss, 43)
    rootSnap(s, ofGroup(s, 1), 7)
    // The server sends from the entry the place names, whole where records of it are left.
    if (stop < 3) feed(s, ss, batch, 1, 41)
    if (stop < 4) feed(s, ss, [change(J, 5, 'c')], 1, 43)
    // An entry that gives the loop nothing moves its place too.
    feed(s, ss, [outcome(K, 8)], 1, 44)
    await go(s)
    const rest = await drain(two.it)
    assert.deepEqual([...got, ...rest.entries.map((e) => e.rec.value)], gave, `after ${stop}`)
    assert.equal(two.r.cursor, rootOf(s, [0, 44], [1, 7]))
    assert.deepEqual(s.faults, [])
  }
})

test('PL3: a retry sends the root\'s place as it is, inside an entry or after it, and what comes again is dropped', async () => {
  const { s, data } = await start()
  const { r, it } = reader(data, { from: rootOf(s, [0, 41, 1], [1, 7]) })
  await settle()
  rootSnap(s, ofGroup(s, 1), 7)
  const a = await again(s, ofGroup(s, 0))
  assert.deepEqual([a.sub.log?.start, a.sub.at], [{ kind: 'place' }, place(41, 1)])
  rootSnap(s, a, 41)
  feed(s, a, [change(K, 6, 'a'), change(K, 7, 'b')], 1, 41)
  await go(s)
  const b = await again(s, a)
  assert.deepEqual([b.sub.log?.start, b.sub.at], [{ kind: 'place' }, place(41)], 'the entry was read whole, taken by the loop or not')
  rootSnap(s, b, 42)
  // One at its place and one below it come again, then the next.
  feed(s, b, [change(K, 6, 'a'), change(K, 7, 'b')], 1, 41)
  feed(s, b, [change(K, 8, 'c')], 1, 42)
  await go(s)
  assert.deepEqual((await drain(it)).entries.map((e) => e.rec.value), ['b', 'c'])
  assert.equal(r.cursor, rootOf(s, [0, 42], [1, 7]))
})

test('PL3: a row read from a whole\'s place starts at its group\'s entry, which the server finds: a second SNAP says the row\'s place, and the cursor is the one given until then; a row\'s cursor on the root is bad-cursor', async () => {
  const { s, data } = await start()
  const from = rootOf(s, [0, 41, 2], [1, 7])
  const { r, it } = reader(data[K], { from, to: rootOf(s, [0, 50, 1]) })
  await settle()
  const a = lastLog(s)
  assert.deepEqual([a.sub.at, a.sub.cursor, a.sub.log], [place(41, 2), [], { rows: [K], path: [], start: { kind: 'place' }, end: { kind: 'entry', at: place(50, 1) } }])
  assert.equal(r.cursor, from, 'the place it was given')
  snapOn(s, a, [at(slot(K), 9)])
  await go(s)
  assert.equal(r.cursor, from)
  // Cut before its place came, it goes again as given.
  const b = await again(s, a)
  assert.deepEqual([b.sub.at, b.sub.cursor], [place(41, 2), []])
  snapOn(s, b, [at(slot(K), 9)])
  snapOn(s, b, [at(slot(K), 6)])
  feed(s, b, [change(K, 6, 'had'), change(K, 7, 'new')])
  await go(s)
  assert.deepEqual((await drain(it)).entries.map((e) => e.rec.value), ['new'])
  assert.equal(r.cursor, cursorOf(s, at(slot(K), 7)))
  const c = await again(s, b)
  assert.deepEqual([c.sub.at, c.sub.cursor], [undefined, [at(slot(K), 7)]], 'then from its own')
  // A group the place does not name: the row starts at now.
  data[X].changes({ from: rootOf(s, [0, 41]) })
  await settle()
  assert.deepEqual([lastLog(s).sub.at, lastLog(s).sub.cursor, lastLog(s).sub.log?.start], [undefined, [], { kind: 'place' }])
  throwsCode(() => data.changes({ from: cursorOf(s, at(slot(K), 4)) }), 'bad-cursor', /whole resource/)
  throwsCode(() => data.changes({ to: cursorOf(s, at(slot(K), 4)) }), 'bad-cursor', /whole resource/)
})

test('PL3: a root reader that expired names the earliest place in each group: the one that ended by its END, the others where the loop will be, or their log\'s start, or, begun at now, left out', async () => {
  for (const [opts, open, want] of [
    [{ from: 'earliest' }, false, [[0, 90], [1, 0]]],
    [{ from: 'earliest' }, true, [[0, 90], [1, 9]]],
    [undefined, false, [[0, 90]]],
    ['cursor', false, [[0, 90], [1, 7]]],
  ] as [unknown, boolean, [number, number][]][]) {
    const { s, data } = await start()
    const { r, it } = reader(data, opts === 'cursor' ? { from: rootOf(s, [0, 3], [1, 7]) } : opts)
    await settle()
    const [a, b] = [ofGroup(s, 0), ofGroup(s, 1)]
    if (open) {
      rootSnap(s, b, 9)
      rootSnap(s, b, 8)
      feed(s, b, [change(X, 1, 'x')], 1, 9)
    }
    s.end(a.link, { sub: a.sub.sub, code: EXPIRED, where: null, earliest: null, at: place(90) })
    await go(s)
    const { entries, last } = await drain(it)
    assert.equal(entries.length, open ? 1 : 0, 'what waited is given first')
    assert.ok(last.got instanceof FeroError && last.got.code === 'expired')
    assert.equal((last.got as Any).earliest, rootOf(s, ...want))
    await assert.rejects(r.closed)
  }
})

// ---- C5: the commit object's records, and the depth 2 cut ----

test('C5: a connect commit\'s c.recs() is its run\'s records as Rec, frozen, made once and shared by the links; c.text() their JSON, made once; a partition\'s holds its row\'s alone (commit-object.4)', async () => {
  const s = new Script()
  const f: Any = await opened(s)
  s.put({ [K]: { n: 1 }, [J]: { n: 2 } })
  const a = keeper()
  const b = keeper()
  const row = keeper()
  f.data.connect(a.fn)
  f.data.connect(b.fn)
  f.data[K].connect(row.fn)
  await settle()
  s.commit([
    { type: 'update', rows: [K], path: ['n'], at: null, value: 5 },
    { type: 'update', rows: [J], path: [], at: null, value: { n: 6 } },
    { type: 'remove', rows: [K], path: ['gone'], at: null, value: undefined },
  ])
  await settle()
  const c = a.got.at(-1)!.c
  assert.equal(c, b.got.at(-1)!.c, 'one commit object')
  const recs = c.recs()
  assert.deepEqual(recs, [
    { type: 'update', key: [K, 'n'], value: 5 },
    { type: 'update', key: [J], value: { n: 6 } },
    { type: 'remove', key: [K, 'gone'], value: undefined },
  ])
  assert.ok(Object.isFrozen(recs) && recs.every((x: Any) => Object.isFrozen(x)))
  assert.equal(c.recs(), recs, 'made once')
  assert.equal(c.text(), JSON.stringify(recs))
  assert.equal(c.text(), c.text())
  assert.deepEqual(row.got.at(-1)!.c.recs(), [{ type: 'update', key: [K, 'n'], value: 5 }, { type: 'remove', key: [K, 'gone'], value: undefined }], 'its row\'s records alone')
})

test('C5: where no record made the commit, each row put is a whole-row set and each row gone a remove: a first commit, and a skip\'s picture (V5-103); text() refuses bytes', async () => {
  const s = new Script()
  const f: Any = await opened(s)
  s.put({ [K]: { n: 1 }, [J]: { n: 2 } })
  const k = keeper()
  f.data.connect(k.fn)
  await settle()
  const byKey = (recs: readonly Any[]): Any[] => [...recs].sort((x, y) => (x.key[0] < y.key[0] ? -1 : 1))
  assert.deepEqual(byKey(k.got[0]!.c.recs()), byKey([{ type: 'update', key: [K], value: { n: 1 } }, { type: 'update', key: [J], value: { n: 2 } }]))
  // Bytes have no JSON text.
  s.put({ [M]: new Uint8Array([1, 2]) })
  await settle()
  const c = k.got.at(-1)!.c
  assert.ok(c.recs()[0].value instanceof Uint8Array)
  assert.throws(() => c.text(), (e: unknown) => e instanceof FeroError && /recs\(\)/.test(e.hint))
  // A skip's picture: K newer, J and M gone.
  const ss = s.subs.filter((x) => x.sub.selector === 1 && x.sub.group === 0).at(-1)!
  s.auto.deltas = false
  const place = [...Array(2048).keys()].map((sl) => at(sl, sl === slot(K) ? 9 : (s.book().seq.get(sl) ?? 0)))
  s.snap(ss.link, { sub: ss.sub.sub, first: true, last: true, place, rows: [{ key: [K], version: { epoch: 0, seq: 9 }, value: { n: 9 } }] })
  await go(s)
  assert.deepEqual(s.faults, [])
  assert.deepEqual(byKey(k.got.at(-1)!.c.recs()), byKey([{ type: 'remove', key: [J], value: undefined }, { type: 'remove', key: [M], value: undefined }, { type: 'update', key: [K], value: { n: 9 } }]))
})

test('C5: with commit-object.4 off a commit gives no records', async (t) => {
  if (ruleRun(t)) return
  const s = new Script()
  const f: Any = await opened(s)
  const k = keeper()
  f.data.connect(k.fn)
  await settle()
  switchOff('commit-object.4')
  try {
    s.put({ [K]: 1 })
    await settle()
    assert.deepEqual(k.got.at(-1)!.c.recs(), [])
  } finally {
    switchAllOn()
  }
})

/** A link of a room `p`: on its row `path[0]`, or a field below it. */
const deepLink = (path: readonly Step[], value: () => unknown, got: Commit[]): LiveLink => {
  const l = new LiveLink({
    resource: 'chat', key: ['p'], ready: () => true, value: () => value(), cursor: () => () => '', first: () => commit({ lanes: 0, runs: 0, commits: 0, delivered: 0, made: 0, heldTrips: 0, parts: 0, versions: 0 }, true, true, [], undefined, undefined, () => ''),
    drop: () => {}, print: () => {}, fault: () => {},
  }, path, (_v, c) => { got.push(c) })
  l.first = 'done'
  return l
}

const tally = { lanes: 0, runs: 0, commits: 0, delivered: 0, made: 0, heldTrips: 0, parts: 0, versions: 0 }
const entry = (key: string, n: number): Diffed => Object.freeze({ type: 'update' as const, key, partition: 'room', row: { n }, prev: undefined, version: versionText(0, n) })

test('C5: in groups a row link\'s and a field link\'s commit holds its row\'s entries and records alone, one object for the links of a row (commit-object.3)', () => {
  const rows = new Map<string, unknown>([['m1', { n: 1, text: 'a' }], ['m2', { n: 2 }]])
  const g1: Commit[] = []
  const g2: Commit[] = []
  const g3: Commit[] = []
  const gAll: Commit[] = []
  let round = 0
  const links = [
    deepLink(['m1'], () => ({ ...(rows.get('m1') as object), round }), g1),
    deepLink(['m1', 'n'], () => round, g2),
    deepLink(['m2'], () => ({ ...(rows.get('m2') as object), round }), g3),
    deepLink([], () => round, gAll),
  ]
  round = 1
  const recs = [{ type: 'update' as const, rows: ['room', 'm1'], path: ['n'], at: null, value: 1 }, { type: 'update' as const, rows: ['room', 'm2'], path: [], at: null, value: { n: 2 } }]
  deliver(tally, links, () => commit(tally, true, false, [entry('m1', 1), entry('m2', 2)], 5, undefined, () => '', () => recs), () => {}, true)
  const [c1, c2, c3, cAll] = [g1[0], g2[0], g3[0], gAll[0]] as Commit[]
  assert.ok(c1 !== undefined && c2 !== undefined && c3 !== undefined && cAll !== undefined)
  assert.equal(c1, c2, 'one object for the links of a row')
  assert.deepEqual(c1.diff.map((e) => e.key), ['m1'])
  assert.deepEqual(c3.diff.map((e) => e.key), ['m2'])
  assert.deepEqual(cAll.diff.map((e) => e.key), ['m1', 'm2'], 'the partition\'s link takes the whole commit')
  assert.deepEqual(c1.recs().map((r) => r.key), [['room', 'm1', 'n']])
  assert.deepEqual(c3.recs().map((r) => r.key), [['room', 'm2']])
  assert.equal(c1.time, 5)
})

test('C5: with commit-object.3 off a row link in groups takes the whole commit', (t) => {
  if (ruleRun(t)) return
  switchOff('commit-object.3')
  try {
    const got: Commit[] = []
    deliver(tally, [deepLink(['m1'], () => 2, got)], () => commit(tally, true, false, [entry('m1', 1), entry('m2', 2)], 5, undefined, () => ''), () => {}, true)
    assert.deepEqual(got[0]?.diff.map((e) => e.key), ['m1', 'm2'], 'the whole commit')
  } finally {
    switchAllOn()
  }
})

// ---- C6: the line's gate ----

/** 64 writes near 1 MiB to `M`, sent and unanswered: the queue near its bytes, so a marked write waits in line. */
const nearFull = async (s: Script, f: Any): Promise<string> => {
  s.auto.writes = false
  const huge = 'x'.repeat(1_040_000)
  for (let i = 0; i < 64; i++) void f.set([M], huge)
  await settle()
  return huge
}

/** A marked write whose `from` is `e`, through the write's hook, issued on a deriver's stream: it waits in line. */
const markedFrom = (s: Script, f: Any, e: Any, huge: string, stream: bigint): void => {
  let took: Issued | null = null
  f.set([M], huge, { from: { ...e, [FROM]: (w: Issued) => { took = w; return ended('orders', true, null) } } })
  const h = s.client.writeGiven(s.client.resource('orders', []), took as unknown as Issued, { stream: s.client.stream(MARK_STREAM | stream), number: 256n })
  assert.ok(!(h instanceof FeroError))
}

test('C6: a reader whose entry is a lined write\'s from yields its next entry only once the line is short; another reader goes on (srchi-marks.13)', async () => {
  const { s, f, data } = await start()
  const mine = reader(data[K])
  const theirs = reader(data[X])
  await settle()
  for (const [ss, k] of [[ofGroup(s, 0), K], [ofGroup(s, 1), X]] as const) {
    snapOn(s, ss, [at(slot(k), 3)])
    feed(s, ss, [change(k, 4, 'a'), change(k, 5, 'b')])
  }
  await go(s)
  const huge = await nearFull(s, f)
  const first = probe(mine.it)
  await settle()
  assert.equal((first.got as Any).rec.value, 'a')
  markedFrom(s, f, first.got, huge, 0x41n)
  await settle()
  assert.equal(s.client.short, false, 'the marked write waits in line')
  const next = probe(mine.it)
  await settle()
  assert.equal(next.got, 'waits', 'the reader its entry came from yields nothing more')
  const other = await drain(theirs.it)
  assert.deepEqual(other.entries.map((e) => e.rec.value), ['a', 'b'], 'another reader goes on')
  // One answer frees room: the line goes, and the reader with it.
  s.reply(s.kind('write')[0]!, { code: 0, version: { epoch: 0, seq: 1 } })
  s.flush()
  await settle()
  assert.equal(s.client.short, true)
  assert.equal((next.got as Any).rec?.value, 'b')
})

test('C6: with srchi-marks.13 off the reader yields past a lined write', async (t) => {
  if (ruleRun(t)) return
  const { s, f, data } = await start()
  const { it } = reader(data[K])
  await settle()
  const ss = lastLog(s)
  snapOn(s, ss, [at(slot(K), 3)])
  feed(s, ss, [change(K, 4, 'a'), change(K, 5, 'b')])
  await go(s)
  const huge = await nearFull(s, f)
  const first = probe(it)
  await settle()
  markedFrom(s, f, first.got, huge, 0x42n)
  await settle()
  assert.equal(s.client.short, false)
  switchOff('srchi-marks.13')
  try {
    const next = probe(it)
    await settle()
    assert.equal((next.got as Any)?.rec?.value, 'b')
  } finally {
    switchAllOn()
  }
})

// ---- The bound: a reader's window and one message ----

test('the bound: a slow loop pauses its own reader; the client holds at most its window and one message, frees nothing it holds, and frees what the loop took once each message\'s entries are taken, a quarter of its window at a time (LOG.md pick 8, the bounds)', async () => {
  const { s, data } = await start()
  const { it } = reader(data[K], { credit: '64KB' })
  await settle()
  const ss = lastLog(s)
  snapOn(s, ss, [at(slot(K), 0)])
  await go(s)
  const W = 65_536
  // flow's count of the reader's bytes: framed while it is below the window, each free taken off.
  let out = 0
  let seq = 0
  let counted = 1
  const sizes: number[] = []
  const serve = async (): Promise<void> => {
    const credits = subCredits(s, ss)
    for (const b of credits.slice(counted)) out -= b
    counted = credits.length
    while (out < W) {
      const n = feed(s, ss, [change(K, ++seq, 'v'.repeat(3000)), change(K, ++seq, 'w'.repeat(3000))])
      sizes.push(n)
      out += n
    }
    await go(s)
  }
  await serve()
  const most = Math.max(...sizes)
  assert.deepEqual(subCredits(s, ss), [W], 'nothing freed while the loop takes nothing')
  assert.ok(out <= W + most, `holds ${out}, at most ${W} and one message`)
  // The loop takes 12 entries, 6 messages: what it took is freed, and only that.
  for (let i = 0; i < 12; i++) {
    probe(it)
    await settle()
  }
  const freed = subCredits(s, ss).slice(1)
  assert.ok(freed.length > 0 && freed.every((b) => b >= W / 4), `frees ${freed.join(', ')}`)
  // Six messages' bytes, and the SNAP's, freed at once.
  assert.ok(freed.reduce((a, b) => a + b, 0) <= 6 * most + 64, 'no byte of a message whose entries wait')
  await serve()
  assert.ok(out <= W + most)
  // The loop takes all: all is freed but less than a quarter of the window, which waits for more.
  await drain(it)
  const all = subCredits(s, ss).slice(1).reduce((a, b) => a + b, 0)
  const sent = sizes.reduce((a, b) => a + b, 0)
  assert.ok(sent - all < W / 4 && all <= sent + 64, `${sent} sent, ${all} freed`)
  assert.deepEqual(s.faults, [])
})

test('C1 a reader made after an open that went on without a server waits: its SUBs go once one answers, its cursor read against the layout then, and a write made after it waits for its start (open.4; changes.1)', async () => {
  const s = new Script()
  s.auto.subs = false
  s.hold.add('a')
  const p = open('orders', { hosts: 'a', connect: { wait: 100 } }, s.client)
  s.pump()
  s.tick(100)
  const f: Any = await p
  const from = cursorOf(s, at(slot(K), 4))
  const [now, after, ended] = [f.data[K].changes(), f.data[K].changes({ from }), f.data.changes()]
  const other = f.data.changes({ from: cursorText(s.idOf('other'), 1, at(slot(K), 4)) })
  const w = f.data[K].set(1)
  await settle()
  assert.equal(logs(s).length, 0)
  ended.disconnect()
  await ended.closed
  s.hold.clear()
  s.up(s.linkTo('a'))
  s.pump()
  await settle()
  assert.deepEqual(logs(s).map((x) => [x.sub.group, x.sub.cursor.length]), [[0, 0], [0, 1]], 'the first at now, the second at its cursor')
  await assert.rejects(other.closed, (e: unknown) => e instanceof FeroError && e.code === 'bad-cursor')
  assert.equal(s.kind('write').length, 0, 'the write waits for its reader\'s start')
  for (const ss of logs(s)) snapOn(s, ss, [at(slot(K), 4)])
  await go(s)
  await w
  assert.equal(s.kind('write').length, 1)
  now.disconnect()
  after.disconnect()
})
