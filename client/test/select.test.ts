// C-select (client DESIGN 5.3; 2.14 picks 5 to 11, 15 and 16): selections against the scripted
// server. Pictures, DELTAs next, dropped and past a gap, kinds 1, 2 and the skipped ones, each
// END, a lost link, a resume, the handover between a whole and a partition, `get`, and a write
// under a selection; with CL3's count of SUBs and CL6. Each test goes red on the mistake it names.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { AGAIN_MS } from '../src/select.ts'
import { FeroError } from '../src/error.ts'
import { Reader, Writer } from '../src/codec/num.ts'
import { type Cursor, readCursor } from '../src/codec/cursor.ts'
import { BACKPRESSURE, BAD_CURSOR, ENDED, EXPIRED, MOVED, ONE_READ, PARTITION, REDEPLOYED, RETRY, STATE, VIEW_TOO_BIG, WHOLE, putDelta, putSnap } from '../src/codec/flow.ts'
import { type LogRecord, MARK_STREAM } from '../src/codec/record.ts'
import { slotOfText } from '../src/codec/slot.ts'
import { versionText } from '../src/codec/version.ts'
import { putValue } from '../src/codec/value.ts'
import { type ServerSub, Script, EPOCH_MS, frameOf, groupOfSlot, keyIn, opened, settle, settled } from './script.ts'

/** The lens and handles as app code holds them, untyped. */
type Any = any // eslint-disable-line @typescript-eslint/no-explicit-any

/** Three keys of group 0, one of group 1. */
const K = keyIn(0)
const J = keyIn(0, 1)
const M = keyIn(0, 2)
const X = keyIn(1)
const slot = slotOfText
const NONE = new Uint8Array(0)

/** A script with `orders` open. */
const start = async (): Promise<{ s: Script, f: Any }> => {
  const s = new Script()
  const f = await opened(s)
  return { s, f }
}

/** The messages the script has put go to the client; its drains and callbacks run. */
const go = async (s: Script): Promise<void> => {
  s.flush()
  await settle()
}

/** The latest SUB of a whole resource's group `g`. */
const whole = (s: Script, g: number): ServerSub => {
  const x = s.subs.filter((y) => y.sub.selector === WHOLE && y.sub.group === g).at(-1)
  assert.ok(x !== undefined, `no SUB of group ${g}`)
  return x
}

/** The latest SUB of selector `sel` for `key`. */
const subOf = (s: Script, sel: number, key: string): ServerSub => {
  const x = s.subs.filter((y) => y.sub.selector === sel && y.sub.key?.[0] === key).at(-1)
  assert.ok(x !== undefined, `no SUB of selector ${sel} for ${key}`)
  return x
}

/** A cursor's text, read back. */
const cursorOf = (text: string): Cursor => readCursor(new Reader(new Uint8Array(Buffer.from(text, 'base64url'))))

/** The sequence a cursor names for `s`, if any. */
const seqIn = (slots: Cursor['slots'], s: number): number | undefined => slots.find((x) => x.slot === s)?.at.seq

/** A callback that keeps what it is handed. */
const keeper = (): { fn: (v: unknown, c: Any) => void, got: { v: unknown, c: Any }[] } => {
  const got: { v: unknown, c: Any }[] = []
  return { fn: (v, c) => { got.push({ v: JSON.parse(JSON.stringify(v ?? null)), c }) }, got }
}

/** A change record of `key` at `seq`. */
const change = (key: string, seq: number, value: unknown, path: string[] = []): LogRecord =>
  ({ seq, more: NONE, body: { kind: 'change', numbers: { stream: 1n, number: seq, floor: 0 }, change: { type: 'update', rows: [key], path, at: null, value } }, tail: NONE })

/** A DELTA of one run on `ss`'s link, its slots touched given. */
const deltaOn = (s: Script, ss: ServerSub, touched: [number, number][], records: LogRecord[], step = 1): void => {
  s.delta(ss.link, { sub: ss.sub.sub, touched: touched.map(([sl, seq]) => ({ slot: sl, at: { epoch: 0, seq } })), runs: [{ timeStep: step, records }] })
}

/** A whole resource's place for group `g`, every slot at the book's sequence but those given. */
const placeOf = (s: Script, g: number, at: Record<number, number> = {}): { slot: number, at: { epoch: number, seq: number } }[] => {
  const out = []
  for (let sl = 0; sl < 4096; sl++) if (groupOfSlot(sl) === g) out.push({ slot: sl, at: { epoch: 0, seq: at[sl] ?? s.book().seq.get(sl) ?? 0 } })
  return out
}

// ---- Selections and their SUBs (picks 5 and 6; CL3) ----

test('a whole resource is one SUB per group, selector 1, state mode, an empty cursor; it is ready only once every group\'s picture is in', async () => {
  const { s, f } = await start()
  s.auto.subs = false
  const h = f.data.connect()
  await settle()
  assert.deepEqual(s.subs.map((x) => [x.sub.selector, x.sub.mode, x.sub.group, x.sub.cursor.length, x.sub.key]), [[WHOLE, STATE, 0, 0, null], [WHOLE, STATE, 1, 0, null]])
  assert.deepEqual([...s.subs[0]!.sub.resource], [...s.idOf('orders')], 'the resource id from its check')
  assert.deepEqual(s.subs.map((x) => x.sub.sub), [0, 1], 'a link counts its subscriptions from 0')
  s.answer(whole(s, 0))
  await go(s)
  assert.throws(() => h.value, (e: unknown) => e instanceof FeroError && e.code === 'not-ready', 'one group\'s picture is not the whole')
  assert.equal(await settled(h.ready), false)
  s.answer(whole(s, 1))
  await go(s)
  assert.equal(await h.ready, h)
  assert.deepEqual(Object.keys(h.value), [])
})

test('a later connect shares the selection: no SUB for a second connect of the root or of a row inside it (CL3)', async () => {
  const { s, f } = await start()
  const a = f.data.connect()
  const b = f.data.connect()
  await a.ready
  await b.ready
  assert.equal(s.subs.length, 2, 'one SUB per group, for both')
  f.data[K].connect()
  f.data[X].n.connect()
  await settle()
  assert.equal(s.subs.length, 2, 'a partition inside the whole sends none')
})

test('a partition outside a whole sends one SUB of selector 2, its key and its slot\'s cursor; inside a whole whose picture of its group is in, none', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  const p = f.data[K].connect()
  await p.ready
  assert.equal(s.subs.length, 1)
  const ss = subOf(s, PARTITION, K)
  assert.deepEqual([ss.sub.mode, ss.sub.group, ss.sub.cursor.length], [STATE, groupOfSlot(slot(K)), 0])
  assert.deepEqual(p.value, { n: 1 })
  const w = f.data.connect()
  await w.ready
  f.data[J].connect()
  await settle()
  assert.equal(s.subs.filter((x) => x.sub.selector === PARTITION).length, 1, 'J sends no SUB: the whole holds its group')
})

test('a SUB goes only where the resource\'s check was answered: on a new link a hint goes first, and a hint refused there stops it with a named fault', async () => {
  const { s, f } = await start()
  s.auto.subs = false
  const h = f.data.connect()
  await settle()
  const first = whole(s, 0)
  s.end(first.link, { sub: first.sub.sub, code: RETRY, where: null, earliest: null })
  await go(s)
  s.tick(AGAIN_MS)
  await settle()
  const again = whole(s, 0)
  assert.notEqual(again.address, first.address, 'it left that server')
  const hints = s.kind('hint').filter((g) => g.address === again.address)
  assert.equal(hints.length, 1, 'a hint with the check went first on the new link')
  assert.equal(hints[0]!.ask.check?.name, 'orders')
  // Now the group 1 subscription moves to a server whose check fails.
  s.wrongCluster.add('orders')
  const one = whole(s, 1)
  s.end(one.link, { sub: one.sub.sub, code: MOVED, where: 'c' === again.address ? 'b' : 'c', earliest: null })
  await go(s)
  const before = s.subs.length
  s.tick(AGAIN_MS)
  await settle()
  assert.equal(s.subs.length, before, 'no SUB where the check failed')
  assert.ok(s.faults.some((e) => e instanceof Error && /check/.test(e.message)), 'one named fault')
  assert.equal(await settled(h.ready), false)
})

// ---- Pictures (pick 7) ----

test('a picture: held rows it lacks are removed, rows whose version differs are put, an unchanged row keeps its object (subscribe.11, .12)', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  s.put({ [J]: { n: 2 } })
  s.put({ [M]: { n: 3 } })
  s.put({ [X]: { n: 4 } })
  const k = keeper()
  const h = f.data.connect(k.fn)
  await h.ready
  await settle()
  const j = h.value[J]
  s.auto.subs = false
  const w0 = whole(s, 0)
  s.end(w0.link, { sub: w0.sub.sub, code: RETRY, where: null, earliest: null })
  await go(s)
  s.tick(AGAIN_MS)
  await settle()
  const again = whole(s, 0)
  assert.ok(again.sub.cursor.length > 0, 'it went with its cursor')
  // The server answers with a picture: K changed, J the same, M gone.
  const book = s.book()
  s.snap(again.link, {
    sub: again.sub.sub, first: true, last: true, place: placeOf(s, 0, { [slot(K)]: 9, [slot(M)]: 9 }),
    rows: [{ key: [K], version: { epoch: 0, seq: 9 }, value: { n: 9 } }, { key: [J], version: book.rows.get(J)!.version, value: { n: 2 } }],
  })
  await go(s)
  assert.deepEqual(Object.keys(h.value).sort(), [J, K, X].sort())
  assert.equal(h.value[J], j, 'an unchanged row keeps its object')
  assert.deepEqual(h.value[K], { n: 9 })
  const last = k.got.at(-1)!.c
  assert.deepEqual(last.diff.map((e: Any) => [e.type, e.key]).sort(), [['remove', M], ['update', K]].sort())
  // A picture's remove names no version (0 to data, no record's): its entry has none.
  const byKey = new Map(last.diff.map((e: Any) => [e.key, e.version]))
  assert.deepEqual([byKey.has(M), byKey.get(M), byKey.get(K)], [true, undefined, versionText(0, 9)], 'the remove\'s entry has no version; the put\'s is the picture row\'s')
  assert.equal(last.time, undefined, 'a picture has no time')
  assert.equal(k.got.length, 2, 'one change')
})

test('a picture in parts goes in as one change, at its last part (subscribe.37)', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  s.put({ [J]: { n: 2 } })
  const k = keeper()
  const h = f.data.connect(k.fn)
  await h.ready
  await settle()
  s.auto.subs = false
  const w0 = whole(s, 0)
  s.end(w0.link, { sub: w0.sub.sub, code: RETRY, where: null, earliest: null })
  await go(s)
  s.tick(AGAIN_MS)
  await settle()
  const again = whole(s, 0)
  s.snap(again.link, { sub: again.sub.sub, first: true, last: false, place: null, rows: [{ key: [K], version: { epoch: 0, seq: 5 }, value: { n: 5 } }] })
  await go(s)
  assert.deepEqual(h.value[K], { n: 1 }, 'nothing goes in before the last part')
  assert.deepEqual(h.value[J], { n: 2 })
  assert.equal(k.got.length, 1)
  s.snap(again.link, { sub: again.sub.sub, first: false, last: true, place: placeOf(s, 0, { [slot(K)]: 5 }), rows: [{ key: [J], version: s.book().rows.get(J)!.version, value: { n: 2 } }] })
  await go(s)
  assert.deepEqual(h.value[K], { n: 5 })
  assert.deepEqual(k.got.map((x) => x.c.diff.map((e: Any) => e.type + ':' + e.key)), [[`add:${K}`, `add:${J}`], [`update:${K}`]], 'one change, no row removed on the way')
})

test('a picture part out of turn closes the link: a part with none begun, a first inside one, a picture for a live subscription', async () => {
  for (const bad of ['no-first', 'two-firsts', 'live'] as const) {
    const { s, f } = await start()
    s.auto.subs = bad === 'live'
    f.data.connect()
    await settle()
    const w0 = whole(s, 0)
    const part = (first: boolean, last: boolean): void => s.snap(w0.link, { sub: w0.sub.sub, first, last, place: last ? placeOf(s, 0) : null, rows: last ? [] : [{ key: [K], version: { epoch: 0, seq: 1 }, value: 1 }] })
    if (bad === 'no-first') part(false, true)
    if (bad === 'two-firsts') { part(true, false); part(true, true) }
    if (bad === 'live') part(true, true)
    await go(s)
    assert.ok(s.closed.includes(w0.link), bad)
    assert.equal(s.faults.length, 1, bad)
  }
})

/** A value's bytes, as a row's bytes hold it (SHAPES 4). */
const valueBytes = (v: unknown): Uint8Array => {
  const w = new Writer(64)
  putValue(w, v)
  return w.copy()
}

test('a row cut across parts is joined, then goes in with its picture as one change (SHAPES question 27; subscribe.37)', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  s.put({ [J]: { n: 2 } })
  const k = keeper()
  const h = f.data.connect(k.fn)
  await h.ready
  await settle()
  s.auto.subs = false
  const w0 = whole(s, 0)
  s.end(w0.link, { sub: w0.sub.sub, code: RETRY, where: null, earliest: null })
  await go(s)
  s.tick(AGAIN_MS)
  await settle()
  const again = whole(s, 0)
  // K's row, 12 bytes, in three pieces: its head ends the first part, a piece alone is the
  // second, and its last piece begins the third, which then ends with J's head, cut too; J's
  // last piece begins the last part.
  const row = valueBytes('abcdefghij')
  const row2 = valueBytes('klmnopqrst')
  assert.equal(row.length, 12)
  const sub = again.sub.sub
  s.snap(again.link, { sub, first: true, last: false, cut: true, place: null, rows: [], head: { key: [K], version: { epoch: 0, seq: 5 }, whole: 12, piece: row.subarray(0, 5) } })
  await go(s)
  s.snap(again.link, { sub, first: false, last: false, cut: true, place: null, piece: row.subarray(5, 9), rows: [] })
  await go(s)
  s.snap(again.link, { sub, first: false, last: false, cut: true, place: null, piece: row.subarray(9), rows: [], head: { key: [J], version: { epoch: 0, seq: 6 }, whole: 12, piece: row2.subarray(0, 6) } })
  await go(s)
  assert.deepEqual(h.value[K], { n: 1 }, 'nothing goes in before the last part')
  assert.equal(k.got.length, 1)
  s.snap(again.link, { sub, first: false, last: true, place: placeOf(s, 0, { [slot(K)]: 5, [slot(J)]: 6 }), piece: row2.subarray(6), rows: [] })
  await go(s)
  assert.equal(h.value[K], 'abcdefghij', 'the rows joined')
  assert.equal(h.value[J], 'klmnopqrst')
  assert.deepEqual(k.got.map((x) => x.c.diff.map((e: Any) => e.type + ':' + e.key)), [[`add:${K}`, `add:${J}`], [`update:${K}`, `update:${J}`]], 'one change')
  assert.deepEqual([s.faults.length, s.closed.length], [0, 0])
})

test('a cut row\'s pieces that do not follow a cut, or do not come to its whole length exactly, close the link (2.10, the reader\'s half)', async () => {
  const row = valueBytes('abcdefghij')
  const head = { key: [K], version: { epoch: 0, seq: 5 }, whole: 12, piece: row.subarray(0, 5) }
  const cases: Record<string, [RegExp, (p: (m: Any) => void, place: Any) => void]> = {
    'a piece with no row cut before it': [/piece with no row cut before it/, (p, place) => {
      p({ first: true, last: false, place: null, rows: [{ key: [J], version: { epoch: 0, seq: 1 }, value: 1 }] })
      p({ first: false, last: true, place, piece: row.subarray(5), rows: [] })
    }],
    'a cut with no piece after it': [/row cut with no piece after it/, (p, place) => {
      p({ first: true, last: false, cut: true, place: null, rows: [], head })
      p({ first: false, last: true, place, rows: [{ key: [J], version: { epoch: 0, seq: 1 }, value: 1 }] })
    }],
    'a middle piece that brings the row to its whole length': [/middle piece that brings its row to its whole length/, (p, place) => {
      p({ first: true, last: false, cut: true, place: null, rows: [], head })
      p({ first: false, last: false, cut: true, place: null, piece: row.subarray(5), rows: [] })
      p({ first: false, last: true, place, piece: new Uint8Array([0]), rows: [] })
    }],
    'a last piece that leaves the row short': [/last piece that brings its row to 11 of 12 bytes/, (p, place) => {
      p({ first: true, last: false, cut: true, place: null, rows: [], head })
      p({ first: false, last: true, place, piece: row.subarray(5, 11), rows: [] })
    }],
    'a last piece past the whole length': [/last piece that brings its row to 13 of 12 bytes/, (p, place) => {
      p({ first: true, last: false, cut: true, place: null, rows: [], head })
      p({ first: false, last: true, place, piece: new Uint8Array([...row.subarray(5), 0]), rows: [] })
    }],
    'joined bytes past one value': [/Trailing|past its value/, (p, place) => {
      p({ first: true, last: false, cut: true, place: null, rows: [], head: { ...head, whole: 13 } })
      p({ first: false, last: true, place, piece: new Uint8Array([...row.subarray(5), 0]), rows: [] })
    }],
  }
  for (const [what, [why, parts]] of Object.entries(cases)) {
    const { s, f } = await start()
    s.put({ [K]: { n: 1 } })
    s.auto.subs = false
    const h = f.data.connect()
    await settle()
    const w0 = whole(s, 0)
    s.answer(whole(s, 1))
    parts((m) => s.snap(w0.link, { sub: w0.sub.sub, ...m }), placeOf(s, 0))
    await go(s)
    assert.ok(s.closed.includes(w0.link), what)
    assert.equal(s.faults.length, 1, what)
    assert.match(String(s.faults[0]), why, what)
    assert.equal(await settled(h.ready), false, `${what}: no row goes in`)
  }
})

test('a cut row completed in a part that then holds whole rows, then a part of whole rows: each row goes in (2.10, the reader\'s half)', async () => {
  const { s, f } = await start()
  s.auto.subs = false
  const h = f.data.connect()
  await settle()
  const w0 = whole(s, 0)
  s.answer(whole(s, 1))
  const row = valueBytes('abcdefghij')
  const sub = w0.sub.sub
  s.snap(w0.link, { sub, first: true, last: false, cut: true, place: null, rows: [], head: { key: [K], version: { epoch: 0, seq: 5 }, whole: 12, piece: row.subarray(0, 5) } })
  s.snap(w0.link, { sub, first: false, last: false, place: null, piece: row.subarray(5), rows: [{ key: [J], version: { epoch: 0, seq: 1 }, value: 2 }] })
  s.snap(w0.link, { sub, first: false, last: true, place: placeOf(s, 0, { [slot(K)]: 5, [slot(J)]: 1, [slot(M)]: 1 }), rows: [{ key: [M], version: { epoch: 0, seq: 1 }, value: 3 }] })
  await go(s)
  assert.deepEqual(s.faults, [])
  assert.equal(await settled(h.ready), true)
  assert.deepEqual([h.value[K], h.value[J], h.value[M]], ['abcdefghij', 2, 3])
})

test('a partition\'s picture and a one-time read whose row is cut take the row joined (2.10, the reader\'s half)', async () => {
  const row = valueBytes('abcdefghij')
  const parts = (s: Script, x: ServerSub): void => {
    s.snap(x.link, { sub: x.sub.sub, first: true, last: false, cut: true, place: null, rows: [], head: { key: [K], version: { epoch: 0, seq: 5 }, whole: 12, piece: row.subarray(0, 5) } })
    s.snap(x.link, { sub: x.sub.sub, first: false, last: true, place: [{ slot: slot(K), at: { epoch: 0, seq: 5 } }], piece: row.subarray(5), rows: [] })
  }
  {
    const { s, f } = await start()
    s.auto.subs = false
    const p = f.data[K].connect()
    await settle()
    parts(s, subOf(s, PARTITION, K))
    await go(s)
    assert.deepEqual(s.faults, [])
    assert.equal(await settled(p.ready), true)
    assert.equal(p.value, 'abcdefghij')
  }
  {
    const { s, f } = await start()
    s.auto.subs = false
    const g = f.data[K].get()
    await settle()
    parts(s, subOf(s, ONE_READ, K))
    await go(s)
    assert.deepEqual(s.faults, [])
    assert.equal(await g, 'abcdefghij')
  }
})

test('a row past 64 KiB joins from its pieces, its buffer growing with them (2.10, the reader\'s half)', async () => {
  const { s, f } = await start()
  s.auto.subs = false
  const h = f.data.connect()
  await settle()
  let w0 = whole(s, 0)
  s.answer(whole(s, 1))
  const text = Array.from({ length: 300_000 }, (_, i) => String.fromCharCode(97 + (i % 26))).join('')
  const row = valueBytes(text)
  let sub = w0.sub.sub
  // Small pieces first, so the buffer doubles; then a first piece past 64 KiB and a piece past
  // twice the buffer, as flow's pieces of about 2 MiB are.
  for (const cut of [[0, 1000, 70_000, 200_000, row.length], [0, 100_000, 290_000, row.length]]) {
    s.snap(w0.link, { sub, first: true, last: false, cut: true, place: null, rows: [], head: { key: [K], version: { epoch: 0, seq: 5 }, whole: row.length, piece: row.subarray(0, cut[1]) } })
    for (let i = 2; i < cut.length - 1; i++) s.snap(w0.link, { sub, first: false, last: false, cut: true, place: null, piece: row.subarray(cut[i - 1], cut[i]), rows: [] })
    s.snap(w0.link, { sub, first: false, last: true, place: placeOf(s, 0, { [slot(K)]: 5 }), piece: row.subarray(cut[cut.length - 2]), rows: [] })
    await go(s)
    assert.deepEqual(s.faults, [], cut.join(' '))
    assert.equal(await settled(h.ready), true)
    assert.equal(h.value[K], text, cut.join(' '))
    // The next picture takes the subscription's place again.
    s.end(w0.link, { sub, code: RETRY, where: null, earliest: null })
    await go(s)
    s.tick(AGAIN_MS)
    await settle()
    w0 = whole(s, 0)
    sub = w0.sub.sub
  }
})

test('a cut row whose joined bytes hold a must-understand value takes a fresh picture, as a whole row\'s does (11.11)', async () => {
  const { s, f } = await start()
  s.auto.subs = false
  f.data.connect()
  await settle()
  const w0 = whole(s, 0)
  s.answer(whole(s, 1))
  const subs = s.subs.length
  // Tag 11 and up reads as bytes the client must understand (SHAPES 4).
  s.snap(w0.link, { sub: w0.sub.sub, first: true, last: false, cut: true, place: null, rows: [], head: { key: [K], version: { epoch: 0, seq: 1 }, whole: 2, piece: new Uint8Array([11]) } })
  s.snap(w0.link, { sub: w0.sub.sub, first: false, last: true, place: placeOf(s, 0), piece: new Uint8Array([0]), rows: [] })
  await go(s)
  assert.equal(s.subs.length, subs + 1, 'again once')
  assert.equal(whole(s, 0).sub.cursor.length, 0, 'with an empty cursor')
  assert.equal(s.closed.length, 0, 'the link stays')
})

test('a picture\'s place that names another group\'s slot, or a row its place does not name, closes the link', async () => {
  for (const bad of ['slot', 'row']) {
    const { s, f } = await start()
    s.auto.subs = false
    f.data.connect()
    await settle()
    const w0 = whole(s, 0)
    const place = bad === 'slot' ? [...placeOf(s, 0), { slot: slot(X), at: { epoch: 0, seq: 0 } }] : placeOf(s, 0).filter((x) => x.slot !== slot(K))
    s.snap(w0.link, { sub: w0.sub.sub, first: true, last: true, place, rows: [{ key: [K], version: { epoch: 0, seq: 1 }, value: 1 }] })
    await go(s)
    assert.ok(s.closed.includes(w0.link), bad)
  }
})

// ---- DELTAs (pick 8) ----

test('the cursor: each slot takes the picture\'s place and moves with each record taken, as the server\'s positions (subscribe.13, .16)', async () => {
  const { s, f } = await start()
  for (let i = 0; i < 3; i++) s.put({ [K]: { n: i } })
  s.put({ [X]: { n: 0 } })
  const h = f.data.connect()
  await h.ready
  const c = cursorOf(h.cursor)
  assert.equal(c.slots.length, 4096, 'every slot')
  assert.deepEqual([seqIn(c.slots, slot(K)), seqIn(c.slots, slot(X)), seqIn(c.slots, slot(J))], [3, 1, 0])
  assert.deepEqual([...c.resource], [...s.idOf('orders')])
  await f.set([K], { n: 9 })
  assert.equal(seqIn(cursorOf(h.cursor).slots, slot(K)), 4)
  assert.equal(s.ends.length, 0, 'no gap')
  assert.equal(s.subs.length, 2, 'CL3: no SUB again')
})

test('a lost link sends its subscriptions to another member with their cursors, the server\'s positions, after 200 ms (subscribe.18, .20; selection.2)', async () => {
  const { s, f } = await start()
  for (let i = 0; i < 3; i++) s.put({ [K]: { n: i } })
  s.put({ [J]: { n: 0 } })
  const h = f.data.connect()
  await h.ready
  await f.set([K], { n: 9 })
  const w0 = whole(s, 0)
  assert.equal(w0.address, 'a', 'the one member linked when it went')
  s.drop(w0.link)
  await settle()
  // A write to group 0, whose leader is a, links to a again: the server it left is up, and is
  // still not taken, whatever order the session's id gives the members.
  const m = f.set([M], { n: 0 })
  await settle()
  s.tick(AGAIN_MS - 1)
  await settle()
  assert.equal(s.subs.length, 2, 'not before 200 ms')
  s.tick(1)
  await settle()
  const again = whole(s, 0)
  assert.notEqual(again, w0)
  assert.notEqual(again.address, w0.address, 'not the server it left')
  assert.equal(seqIn(again.sub.cursor, slot(K)), 4, 'its slot\'s sequence, the server\'s')
  assert.equal(seqIn(again.sub.cursor, slot(J)), 1)
  assert.ok(again.sub.cursor.every((x) => groupOfSlot(x.slot) === 0), 'its group\'s slots alone')
  assert.equal(again.sub.cursor.length, 2048)
  s.put({ [K]: { n: 10 } })
  await settle()
  assert.deepEqual(h.value[K], { n: 10 }, 'resumed with no picture')
  assert.deepEqual(h.value[M], { n: 0 })
  await m
})

test('a record at or below its slot\'s cursor is dropped (selection.3)', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  s.put({ [K]: { n: 2 } })
  const k = keeper()
  const h = f.data.connect(k.fn)
  await h.ready
  await settle()
  s.deltaOf(whole(s, 0), [s.book().batches[0]!])
  await go(s)
  assert.deepEqual(h.value[K], { n: 2 })
  assert.equal(k.got.length, 1, 'no call')
  assert.equal(s.ends.length, 0)
})

test('a record past the next is a gap: END, and SUB again from the cursor, the record not taken (subscribe.14)', async () => {
  const { s, f } = await start()
  const h = f.data.connect()
  await h.ready
  s.auto.deltas = false
  s.put({ [K]: { n: 1 } })
  const b2 = s.put({ [K]: { n: 2 } })
  const w0 = whole(s, 0)
  s.deltaOf(w0, [b2])
  await go(s)
  assert.equal(h.value[K], undefined, 'not taken')
  assert.deepEqual(s.ends.map((e) => [e.link, e.end.sub, e.end.code]), [[w0.link, w0.sub.sub, ENDED]])
  s.tick(AGAIN_MS)
  await settle()
  const again = whole(s, 0)
  assert.notEqual(again, w0)
  assert.equal(seqIn(again.sub.cursor, slot(K)), 0)
})

test('after a DELTA, a listed slot whose cursor is behind is a gap', async () => {
  const { s, f } = await start()
  const h = f.data.connect()
  await h.ready
  const w0 = whole(s, 0)
  deltaOn(s, w0, [[slot(K), 1], [slot(J), 4]], [change(K, 1, 1)], EPOCH_MS)
  await go(s)
  assert.equal(s.ends.length, 1)
  assert.deepEqual(h.value[K], 1, 'the record before it was taken')
})

test('kinds 1 and 2 move the cursor only, with no lane() call; a marked change folds as any change', async () => {
  const { s, f } = await start()
  const h = f.data.connect()
  await h.ready
  const w0 = whole(s, 0)
  const lanes = s.client.folds.lanes
  const outcome: LogRecord = { seq: 1, more: NONE, body: { kind: 'outcome', numbers: { stream: 1n, number: 1, floor: 0 }, rows: [K], outcome: { kind: 'nothing' } }, tail: NONE }
  const mark: LogRecord = { seq: 1, more: NONE, body: { kind: 'mark', numbers: { mark: true, stream: MARK_STREAM | 5n, number: 255n, floor: 0n }, slot: slot(J) }, tail: NONE }
  deltaOn(s, w0, [[slot(K), 1], [slot(J), 1]], [outcome, mark], EPOCH_MS)
  await go(s)
  assert.equal(s.client.folds.lanes, lanes, 'a run of kinds 1 and 2 alone makes no call')
  const c = cursorOf(h.cursor)
  assert.deepEqual([seqIn(c.slots, slot(K)), seqIn(c.slots, slot(J))], [1, 1])
  const marked: LogRecord = { seq: 2, more: NONE, body: { kind: 'change', numbers: { mark: true, stream: MARK_STREAM | 5n, number: 512n, floor: 0n }, change: { type: 'update', rows: [K], path: [], at: null, value: 7 } }, tail: NONE }
  deltaOn(s, w0, [[slot(K), 2]], [marked])
  await go(s)
  assert.equal(h.value[K], 7)
  assert.equal(s.ends.length, 0)
  assert.equal(s.faults.length, 0)
})

test('a skipped record: on a whole link a fresh picture at once, at the same server; on a partition\'s link its cursor moves', async () => {
  const { s, f } = await start()
  const h = f.data.connect()
  await h.ready
  const w0 = whole(s, 0)
  const skipped: LogRecord = { seq: 1, more: NONE, body: { kind: 'skipped', code: 5, bits: 0 }, tail: new Uint8Array([1, 2]) }
  // The server holds the record it sends, so its fresh picture's place is past it.
  s.book().seq.set(slot(K), 1)
  deltaOn(s, w0, [[slot(K), 1]], [skipped], EPOCH_MS)
  await go(s)
  const again = whole(s, 0)
  assert.notEqual(again, w0)
  assert.equal(again.address, w0.address)
  assert.equal(again.sub.cursor.length, 0, 'a fresh picture')
  assert.equal(s.ends.length, 1)
  // A partition's link: the slot is the partition's.
  const t = await start()
  const p = t.f.data[K].connect()
  await p.ready
  const ps = subOf(t.s, PARTITION, K)
  deltaOn(t.s, ps, [[slot(K), 3]], [{ ...skipped, seq: 3 }], EPOCH_MS)
  await go(t.s)
  assert.equal(seqIn(cursorOf(p.cursor).slots, slot(K)), 3)
  assert.equal(t.s.ends.length, 0)
})

test('on a partition\'s link records skip sequences: one up to the listed sequence is taken and the cursor moves to it; past it, a bare mark, or another key closes the link', async () => {
  const { s, f } = await start()
  const p = f.data[K].connect()
  await p.ready
  const ps = subOf(s, PARTITION, K)
  deltaOn(s, ps, [[slot(K), 7]], [change(K, 5, 'five')], EPOCH_MS)
  await go(s)
  assert.equal(p.value, 'five')
  assert.equal(seqIn(cursorOf(p.cursor).slots, slot(K)), 7, 'the listed sequence, the other partitions\' records counted')
  assert.equal(s.ends.length, 0)
  for (const bad of ['past', 'mark', 'key'] as const) {
    const t = await start()
    const q = t.f.data[K].connect()
    await q.ready
    const qs = subOf(t.s, PARTITION, K)
    const rec = bad === 'past' ? change(K, 9, 1)
      : bad === 'mark' ? { seq: 2, more: NONE, body: { kind: 'mark', numbers: { mark: true, stream: MARK_STREAM | 5n, number: 255n, floor: 0n }, slot: slot(K) }, tail: NONE } as LogRecord
        : change(J, 2, 1)
    deltaOn(t.s, qs, [[slot(K), 3]], [rec], EPOCH_MS)
    await go(t.s)
    assert.ok(t.s.closed.includes(qs.link), bad)
  }
})

test('a DELTA before its picture, a record of a slot it does not list or of another group, and a frame for a number the link never named close the link', async () => {
  for (const bad of ['early', 'unlisted', 'group', 'number'] as const) {
    const { s, f } = await start()
    s.auto.subs = bad === 'early' ? false : true
    const h = f.data.connect()
    if (bad !== 'early') await h.ready
    else await settle()
    const w0 = whole(s, 0)
    if (bad === 'early') deltaOn(s, w0, [[slot(K), 1]], [change(K, 1, 1)])
    if (bad === 'unlisted') deltaOn(s, w0, [[slot(J), 1]], [change(K, 1, 1)])
    if (bad === 'group') deltaOn(s, w0, [[slot(X), 1]], [change(X, 1, 1)])
    if (bad === 'number') deltaOn(s, { ...w0, sub: { ...w0.sub, sub: 99 } }, [[slot(K), 1]], [change(K, 1, 1)])
    await go(s)
    assert.ok(s.closed.includes(w0.link), bad)
    assert.equal(s.faults.length, 1, bad)
  }
})

// ---- Ends (pick 9) ----

test('END retry, backpressure and moved: again after 200 ms, at another member or where moved names; a frame for the old number is dropped (subscribe.10)', async () => {
  for (const code of [RETRY, BACKPRESSURE, MOVED]) {
    const { s, f } = await start()
    s.put({ [K]: { n: 1 } })
    const h = f.data.connect()
    await h.ready
    const w0 = whole(s, 0)
    s.end(w0.link, { sub: w0.sub.sub, code, where: code === MOVED ? 'c' : null, earliest: null })
    await go(s)
    s.tick(AGAIN_MS - 1)
    await settle()
    assert.equal(s.subs.length, 2, `${code}: not before 200 ms`)
    s.auto.subs = false
    s.tick(1)
    await settle()
    const again = whole(s, 0)
    assert.notEqual(again, w0, String(code))
    if (code === MOVED) assert.equal(again.address, 'c')
    else assert.notEqual(again.address, w0.address, String(code))
    assert.ok(again.sub.cursor.length > 0, `${code}: with its cursor`)
    // A picture for the old number, late: dropped.
    s.snap(w0.link, { sub: w0.sub.sub, first: true, last: true, place: placeOf(s, 0), rows: [{ key: [K], version: { epoch: 0, seq: 9 }, value: 'stale' }] })
    await go(s)
    assert.deepEqual(h.value[K], { n: 1 }, `${code}: an old subscription's picture is not taken`)
    assert.equal(s.faults.length, 0, String(code))
    assert.equal(s.ends.length, 0, `${code}: the server ended it, so the client sends no END`)
  }
})

test('END end, bad-cursor, expired, redeployed and view-too-big stop the subscription with one named fault; the handle keeps its value', async () => {
  for (const code of [ENDED, BAD_CURSOR, EXPIRED, REDEPLOYED, VIEW_TOO_BIG]) {
    const { s, f } = await start()
    s.put({ [K]: { n: 1 } })
    const h = f.data.connect()
    await h.ready
    const w0 = whole(s, 0)
    s.end(w0.link, { sub: w0.sub.sub, code, where: null, earliest: code === EXPIRED ? [{ slot: slot(K), at: { epoch: 0, seq: 1 } }] : null })
    await go(s)
    s.tick(AGAIN_MS * 5)
    await settle()
    assert.equal(s.subs.length, 2, `${code}: not sent again`)
    assert.equal(s.faults.length, 1, String(code))
    assert.match(String(s.faults[0]), /stopped/)
    assert.deepEqual(h.value[K], { n: 1 }, `${code}: the last value stays`)
    assert.equal(s.closed.length, 0, `${code}: the link stays up`)
    assert.equal(await settled(h.closed), false)
  }
})

test('a lost link is never read as expired: a selection and a one-time read go elsewhere and no one is told (subscribe.21)', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  const h = f.data.connect()
  await h.ready
  const w0 = whole(s, 0)
  s.drop(w0.link)
  await settle()
  s.tick(AGAIN_MS)
  await settle()
  assert.equal(s.faults.length, 0, 'nothing stopped')
  assert.notEqual(whole(s, 0), w0, 'the whole goes again')
  const one = await start()
  one.s.auto.subs = false
  let told: unknown = 'nothing'
  Promise.resolve(one.f.data[K].get()).catch((e: unknown) => { told = e })
  await settle()
  const r = subOf(one.s, ONE_READ, K)
  one.s.drop(r.link)
  await settle()
  one.s.tick(AGAIN_MS)
  await settle()
  assert.equal(told, 'nothing', 'the read is not refused')
  assert.notEqual(subOf(one.s, ONE_READ, K), r, 'it goes again')
})

test('END expired ends the reader: no later frame is taken, it is not sent again, and its caller is told (subscribe.22)', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  const h = f.data.connect()
  await h.ready
  const w0 = whole(s, 0)
  const at = [{ slot: slot(K), at: { epoch: 0, seq: 1 } }]
  s.end(w0.link, { sub: w0.sub.sub, code: EXPIRED, where: null, earliest: at })
  await go(s)
  deltaOn(s, w0, [[slot(K), 2]], [change(K, 2, { n: 2 })])
  await go(s)
  s.tick(AGAIN_MS * 5)
  await settle()
  assert.deepEqual(h.value[K], { n: 1 }, 'it read no further')
  assert.equal(s.subs.length, 2, 'not sent again')
  assert.equal(s.faults.length, 1, 'told')
  assert.match(String(s.faults[0]), /END expired/)
  // A one-time read's caller is told by its refusal.
  const one = await start()
  one.s.auto.subs = false
  const g = one.f.data[K].get()
  let told: unknown = 'nothing'
  Promise.resolve(g).catch((e: unknown) => { told = e })
  await settle()
  const r = subOf(one.s, ONE_READ, K)
  one.s.end(r.link, { sub: r.sub.sub, code: EXPIRED, where: null, earliest: at })
  await go(one.s)
  assert.ok(told instanceof FeroError && told.code === 'expired', String(told))
})

test('a must-understand record: a fresh picture at the same server; one in that picture too stops it with a named fault', async () => {
  const { s, f } = await start()
  const h = f.data.connect()
  await h.ready
  const w0 = whole(s, 0)
  // A skipped record of kind 5, its kind byte made kind 7, which must be understood.
  const w = new Writer(64)
  putDelta(w, { sub: w0.sub.sub, touched: [{ slot: slot(K), at: { epoch: 0, seq: 1 } }], runs: [{ timeStep: 1, records: [{ seq: 1, more: NONE, body: { kind: 'skipped', code: 5, bits: 0 }, tail: NONE }] }] })
  const delta = w.copy()
  assert.equal(delta[delta.length - 2], 5 << 2)
  delta[delta.length - 2] = 7 << 2
  s.deliver(w0.link, frameOf(delta))
  await settle()
  const fresh = whole(s, 0)
  assert.notEqual(fresh, w0)
  assert.equal(fresh.address, w0.address)
  assert.equal(fresh.sub.cursor.length, 0)
  assert.equal(s.closed.length, 0, 'the link stays')
  // Its picture holds a value of a tag past the base set: it stops.
  s.auto.subs = false
  const again = (): ServerSub => whole(s, 0)
  s.end(fresh.link, { sub: fresh.sub.sub, code: RETRY, where: null, earliest: null })
  await go(s)
  s.tick(AGAIN_MS)
  await settle()
  const out = new Writer(64)
  putSnap(out, { sub: again().sub.sub, first: true, last: true, place: placeOf(s, 0), rows: [{ key: [K], version: { epoch: 0, seq: 1 }, value: new Uint8Array([0xab, 0xcd]) }] })
  const snap = out.copy()
  const at = snap.findIndex((b, i) => b === 10 && snap[i + 1] === 2 && snap[i + 2] === 0xab)
  snap[at] = 11
  const subs = s.subs.length
  s.deliver(again().link, frameOf(snap))
  await settle()
  assert.equal(s.subs.length, subs + 1, 'again once, with an empty cursor')
  assert.equal(whole(s, 0).sub.cursor.length, 0)
  s.deliver(whole(s, 0).link, frameOf(snapFor(snap, whole(s, 0).sub.sub)))
  await settle()
  assert.equal(s.subs.length, subs + 1, 'not again')
  assert.ok(s.faults.some((e) => /must understand/.test(String(e))))
  assert.equal(await settled(h.closed), false)
})

/** A SNAP's bytes with its sub number set to `n`, below 128. */
const snapFor = (snap: Uint8Array, n: number): Uint8Array => {
  const b = snap.slice()
  // The message head is 6 bytes; the body starts with the sub number, one byte here.
  b[6] = n
  return b
}

test('a version past 2^53 or a number step in a key stops the subscription with a named fault, before anything folds', async () => {
  for (const bad of ['version', 'step', 'picture'] as const) {
    const { s, f } = await start()
    // A partition's link, where a new epoch is no gap (pick 8), and a whole's.
    s.auto.subs = bad !== 'picture'
    const h = bad === 'version' ? f.data[K].connect() : f.data.connect()
    if (bad !== 'picture') await h.ready
    else await settle()
    const ss = bad === 'version' ? subOf(s, PARTITION, K) : whole(s, 0)
    const lanes = s.client.folds.lanes
    const rec = bad === 'step'
      ? { seq: 1, more: NONE, body: { kind: 'change', numbers: { stream: 1n, number: 1, floor: 0 }, change: { type: 'update', rows: [K], path: [3], at: null, value: 1 } }, tail: NONE } as LogRecord
      : change(K, 1, 1)
    if (bad === 'picture') s.snap(ss.link, { sub: ss.sub.sub, first: true, last: true, place: placeOf(s, 0), rows: [{ key: [K], version: { epoch: 64, seq: 1 }, value: 1 }] })
    else s.delta(ss.link, { sub: ss.sub.sub, touched: [{ slot: slot(K), at: { epoch: bad === 'version' ? 64 : 0, seq: 1 } }], runs: [{ timeStep: 1, records: [rec] }] })
    await go(s)
    assert.equal(s.client.folds.lanes, lanes, bad)
    assert.deepEqual(s.client.reads.held('orders'), [], bad)
    assert.equal(s.faults.length, 1, bad)
    assert.match(String(s.faults[0]), /stopped/, bad)
    assert.equal(s.closed.length, 0, `${bad}: the network link stays`)
    const n = s.subs.length
    s.tick(AGAIN_MS * 3)
    await settle()
    assert.equal(s.subs.length, n, bad)
  }
})

// ---- The handover (pick 10; selection.4, .5) ----

test('the handover: a whole\'s picture behind a partition leaves its row; the whole\'s records at or below its cursor are dropped; once the whole reaches it, the partition ends its SUB', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  s.put({ [K]: { n: 2 } })
  const k = keeper()
  const p = f.data[K].connect(k.fn)
  await p.ready
  const ps = subOf(s, PARTITION, K)
  s.auto.subs = false
  const w = f.data.connect()
  await settle()
  s.answer(whole(s, 1))
  const w0 = whole(s, 0)
  s.snap(w0.link, { sub: w0.sub.sub, first: true, last: true, place: placeOf(s, 0, { [slot(K)]: 1 }), rows: [{ key: [K], version: { epoch: 0, seq: 1 }, value: { n: 1 } }] })
  await go(s)
  assert.equal(await settled(w.ready), false, 'behind the partition\'s place, this process\'s floor, in K\'s slot: not ready yet')
  assert.deepEqual(p.value, { n: 2 }, 'no row goes back')
  assert.equal(s.ends.length, 0, 'the partition keeps its SUB')
  w0.live = true
  s.deltaOf(w0, [s.book().batches[1]!])
  await go(s)
  await w.ready
  assert.deepEqual(w.value[K], { n: 2 })
  assert.deepEqual(p.value, { n: 2 })
  assert.deepEqual(s.ends.map((e) => [e.link, e.end.sub]), [[ps.link, ps.sub.sub]], 'the whole reached it: the partition ends its SUB')
  s.put({ [K]: { n: 3 } })
  await settle()
  assert.deepEqual(p.value, { n: 3 }, 'it reads the whole\'s rows')
  assert.deepEqual(k.got.map((x) => x.v), [{ n: 2 }, { n: 3 }])
})

test('the handover at once: a whole\'s picture at or past the partition\'s cursor ends its SUB', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  const p = f.data[K].connect()
  await p.ready
  const ps = subOf(s, PARTITION, K)
  const w = f.data.connect()
  await w.ready
  assert.deepEqual(s.ends.map((e) => [e.link, e.end.sub]), [[ps.link, ps.sub.sub]])
  s.put({ [K]: { n: 2 } })
  await settle()
  assert.deepEqual(p.value, { n: 2 })
})

test('when the whole ends, a partition it covered subscribes again from the whole\'s place for its slot, its row kept (selection.5)', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  s.put({ [K]: { n: 2 } })
  s.put({ [J]: { n: 3 } })
  const w = f.data.connect()
  await w.ready
  const p = f.data[K].connect()
  await p.ready
  assert.equal(s.subs.length, 2)
  w.disconnect()
  await settle()
  const ps = subOf(s, PARTITION, K)
  assert.deepEqual(ps.sub.cursor, [{ slot: slot(K), at: { epoch: 0, seq: 2 } }])
  assert.deepEqual(p.value, { n: 2 })
  assert.deepEqual(s.client.reads.held('orders'), [K], 'J, held by no selection now, is removed')
  s.put({ [K]: { n: 4 } })
  await settle()
  assert.deepEqual(p.value, { n: 4 })
})

// ---- Ending a selection ----

test('the last disconnect sends END on each subscription at once, and the rows no selection holds are removed; disconnect twice is safe (subscribe.27)', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  s.put({ [X]: { n: 2 } })
  const a = f.data.connect()
  const b = f.data.connect()
  await a.ready
  a.disconnect()
  await settle()
  assert.equal(s.ends.length, 0, 'b still holds it')
  b.disconnect()
  b.disconnect()
  await settle()
  assert.deepEqual(s.ends.map((e) => [e.end.sub, e.end.code]).sort(), [[0, ENDED], [1, ENDED]])
  assert.deepEqual(s.client.reads.held('orders'), [])
  assert.equal(s.client.reads.live, 0)
  await a.closed
  await b.closed
  const c = f.data.connect()
  await c.ready
  assert.equal(s.subs.length, 4, 'a new selection, new SUBs')
})

test('destroy ends the selections with their ENDs, settles their handles\' closed and refuses a read in flight destroyed', async () => {
  const { s, f } = await start()
  // A second resource keeps the links up.
  await opened(s, 'items')
  const h = f.data[K].connect()
  await h.ready
  s.auto.subs = false
  const g = f.data[X].n.get()
  await settle()
  await f.destroy()
  await settle()
  await h.closed
  const e = await Promise.resolve(g).then(() => null, (x: unknown) => x)
  assert.ok(e instanceof FeroError && e.code === 'destroyed' && e.outcome === 'refused', String(e))
  assert.equal(s.client.reads.live, 0)
  assert.deepEqual(s.ends.map((x) => x.end.sub).sort(), s.subs.map((x) => x.sub.sub).sort(), 'an END for each SUB')
})

// ---- get() (pick 15) ----

test('get on a row not held: one SUB of selector 3 with its slot\'s floor; its picture\'s row, frozen; nothing kept; END end settles it (get.1, positions.2, subscribe.28)', async () => {
  const { s, f } = await start()
  const ack = await f.set([K], { n: 1, deep: { x: 1 } })
  assert.equal(ack.version, versionText(0, 1))
  const v = await f.data[K].get()
  assert.deepEqual(v, { n: 1, deep: { x: 1 } })
  assert.ok(Object.isFrozen(v) && Object.isFrozen(v.deep), 'frozen deeply')
  const r = subOf(s, ONE_READ, K)
  assert.deepEqual([r.sub.mode, r.sub.group], [STATE, groupOfSlot(slot(K))])
  assert.deepEqual(r.sub.cursor, [{ slot: slot(K), at: { epoch: 0, seq: 1 } }], 'its floor: the highest position seen')
  assert.deepEqual(s.client.reads.held('orders'), [], 'nothing kept')
  assert.equal(s.client.reads.live, 0, 'settled')
  assert.equal(await f.data[K].deep.x.get(), 1)
  assert.equal(await f.data[J].get(), undefined, 'no row')
  assert.deepEqual(subOf(s, ONE_READ, J).sub.cursor, [], 'a slot never seen: no floor')
  assert.equal(s.faults.length, 0)
})

test('get on a held row answers from the store with no trip (get.2; CL6)', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  const w = f.data.connect()
  await w.ready
  const before = s.subs.length
  assert.deepEqual(await f.data[K].get(), { n: 1 })
  assert.equal(await f.data[K].n.get(), 1)
  assert.equal(await f.data[J].get(), undefined)
  assert.equal(s.subs.length, before, 'no trip')
  const t = await start()
  t.s.put({ [K]: { n: 1 } })
  const p = t.f.data[K].connect()
  await p.ready
  const n = t.s.subs.length
  assert.equal(await t.f.data[K].n.get(), 1)
  assert.equal(t.s.subs.length, n, 'a ready partition holds it too')
})

test('get on the root: with the whole ready, a plain object of its rows, frozen; else not-held', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  const e = await Promise.resolve(f.data.get()).then(() => null, (x: unknown) => x)
  assert.ok(e instanceof FeroError && e.code === 'not-held', String(e))
  const w = f.data.connect()
  await w.ready
  const all = await f.data.get()
  assert.deepEqual(all, { [K]: { n: 1 } })
  assert.ok(Object.isFrozen(all[K]))
})

// ---- get({ version: true }) (spec/SURFACE.md 5.5, tests C1 to C3; get.3) ----

test('C1: get({ version: true }) on a held row answers { value, version } from the store, the write\'s ack.version, with no trip; a removed row answers undefined (get.3)', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 }, [J]: { n: 2 } })
  const w = f.data.connect()
  await w.ready
  const ack = await f.set([K], { n: 3, deep: { x: 1 } })
  assert.equal(ack.version, versionText(0, 2))
  const before = s.subs.length
  const trips = s.client.folds.heldTrips
  const v = await f.data[K].get({ version: true })
  assert.deepEqual(v, { value: { n: 3, deep: { x: 1 } }, version: ack.version })
  assert.ok(Object.isFrozen(v) && Object.isFrozen(v.value), 'frozen, as get() gives a row')
  assert.deepEqual(await f.data[K].deep.x.get({ version: true }), { value: 1, version: ack.version }, 'a field: the row\'s version')
  assert.deepEqual(await f.data[K].gone.get({ version: true }), { value: undefined, version: ack.version }, 'a missing field: the row is there')
  assert.deepEqual(await f.data[K].get(), { n: 3, deep: { x: 1 } }, 'with no argument, the value alone')
  const gone = await f.remove([J])
  assert.equal(typeof gone.version, 'string')
  assert.equal(await f.data[J].get({ version: true }), undefined, 'a removed row')
  assert.equal(await f.data[M].get({ version: true }), undefined, 'a row never written')
  assert.equal(s.subs.length, before, 'no trip')
  assert.equal(s.client.folds.heldTrips, trips, 'CL6')
  // A partition's own selection holds its row too.
  const t = await start()
  t.s.epoch = 2
  t.s.put({ [K]: { n: 1 } })
  const p = t.f.data[K].connect()
  await p.ready
  const n = t.s.subs.length
  assert.deepEqual(await t.f.data[K].get({ version: true }), { value: { n: 1 }, version: versionText(2, 1) })
  assert.equal(t.s.subs.length, n, 'no trip')
  assert.equal(s.faults.length + t.s.faults.length, 0)
})

test('C2: get({ version: true }) on a row not held: one SUB of selector 3, and the picture row\'s version as text; no row, undefined; nothing kept (get.3, get.1)', async () => {
  const { s, f } = await start()
  s.epoch = 1
  s.put({ [K]: { n: 1, deep: { x: 1 } } })
  s.epoch = 3
  s.put({ [K]: { n: 2, deep: { x: 2 } } })
  const v = await f.data[K].get({ version: true })
  assert.deepEqual(v, { value: { n: 2, deep: { x: 2 } }, version: versionText(3, 2) })
  assert.ok(Object.isFrozen(v) && Object.isFrozen(v.value.deep), 'frozen deeply')
  const r = subOf(s, ONE_READ, K)
  assert.deepEqual([r.sub.mode, r.sub.group], [STATE, groupOfSlot(slot(K))])
  assert.deepEqual(await f.data[K].deep.x.get({ version: true }), { value: 2, version: versionText(3, 2) })
  assert.deepEqual(await f.data[K].none.get({ version: true }), { value: undefined, version: versionText(3, 2) })
  const reads = s.subs.filter((x) => x.sub.selector === ONE_READ).length
  assert.equal(reads, 3, 'one SUB a read')
  assert.equal(await f.data[J].get({ version: true }), undefined, 'no row')
  s.put({ [J]: { n: 1 } })
  s.put({ [J]: undefined })
  assert.equal(await f.data[J].get({ version: true }), undefined, 'a removed row')
  assert.deepEqual(s.client.reads.held('orders'), [], 'nothing kept')
  assert.equal(s.client.reads.live, 0, 'settled')
  assert.equal(s.faults.length, 0)
})

test('C3: get()\'s other arguments, and { version: true } on the root, are bad-arg where called, and nothing is sent (spec/SURFACE.md 5.5 pick 3)', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  const w = f.data.connect()
  await w.ready
  const subs = s.subs.length
  const drains = s.drains.length
  const fails = async (p: unknown): Promise<FeroError> => {
    const e = await Promise.resolve(p).then(() => null, (x: unknown) => x)
    assert.ok(e instanceof FeroError, String(e))
    return e
  }
  const getter = Object.defineProperty({}, 'version', { get: () => true, enumerable: true })
  // Not a plain object, or a version hidden: each looks like { version: true } and is not it (AV's review).
  const inherits = Object.create({ fresh: true }, { version: { value: true, enumerable: true } })
  const hidden = Object.defineProperty({}, 'version', { value: true })
  const made = new (class Opts { version = true })()
  const odd = [[{ fresh: true }], [{ when: 'x' }], [{ version: false }], [{}], [{ version: true, fresh: true }], [{ version: 1 }],
    [{ version: true }, 2], [{ version: 'true' }], [getter], [{ version: true, [Symbol('s')]: 1 }], [[true]], [true],
    [inherits], [hidden], [made]]
  for (const args of odd) {
    const e = await fails(f.data[K].get(...args))
    assert.equal(e.code, 'bad-arg', String(args))
    assert.match(e.hint, /\{ version: true \}/, 'the hint names the one option built')
  }
  const root = await fails(f.data.get({ version: true }))
  assert.equal(root.code, 'bad-arg')
  assert.match(root.hint, /a row's lens/)
  // Not built yet on the root, in 2.11's words: the hint makes no rule of it (AV's review).
  assert.match(root.hint, /on the root it is not built yet\.$/)
  assert.doesNotMatch(root.hint, /has none/)
  assert.equal(s.subs.length, subs, 'no SUB')
  assert.equal(s.drains.length, drains, 'nothing sent')
  assert.deepEqual(await f.data[K].get(undefined), { n: 1 }, 'undefined is no argument, as before')
  const bare = Object.assign(Object.create(null), { version: true })
  assert.equal((await f.data[K].get(bare)).version, versionText(0, 1), 'a plain object with no prototype is { version: true }')
  assert.deepEqual(await f.data.get(), { [K]: { n: 1 } })
})

test('a one-time read goes again after 200 ms on retry or a lost link, and is refused with the code of any other END', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  s.auto.subs = false
  const g = f.data[K].get()
  await settle()
  const r = subOf(s, ONE_READ, K)
  s.end(r.link, { sub: r.sub.sub, code: RETRY, where: null, earliest: null })
  await go(s)
  s.tick(AGAIN_MS)
  await settle()
  const r2 = subOf(s, ONE_READ, K)
  assert.notEqual(r2, r)
  s.answer(r2)
  await go(s)
  assert.deepEqual(await g, { n: 1 })
  const h = f.data[J].get()
  await settle()
  const r3 = subOf(s, ONE_READ, J)
  s.end(r3.link, { sub: r3.sub.sub, code: VIEW_TOO_BIG, where: null, earliest: null })
  await go(s)
  const e = await Promise.resolve(h).then(() => null, (x: unknown) => x)
  assert.ok(e instanceof FeroError && e.code === 'view-too-big' && e.outcome === 'refused', String(e))
})

// ---- A write under a selection (pick 16) ----

test('a write under a selection resolves once the selection has its version, and shows then (subscribe.25, .26; write-surface.10)', async () => {
  const { s, f } = await start()
  const h = f.data.connect()
  await h.ready
  s.auto.deltas = false
  let shown: unknown = 'not yet'
  const w = f.set([K], { n: 1 })
  w.then(() => { shown = h.value[K] })
  await settle()
  assert.ok(s.kind('write').at(-1)!.answered, 'its done came')
  assert.equal(await settled(w), false, 'it waits for the selection')
  assert.equal(h.value[K], undefined, 'no optimistic copy')
  s.deltaOf(whole(s, 0), [s.book().batches.at(-1)!])
  await go(s)
  assert.equal((await w).version, versionText(0, 1))
  assert.deepEqual(shown, { n: 1 }, 'it shows when it resolves')
})

test('a write resolves at its answer where no selection holds it, and when its holder ends first (subscribe.24)', async () => {
  const { s, f } = await start()
  s.auto.deltas = false
  await f.set([K], 1)
  const h = f.data.connect()
  await h.ready
  const w = f.set([K], 2)
  await settle()
  assert.equal(await settled(w), false)
  h.disconnect()
  await settle()
  assert.equal(await settled(w), true, 'its holder ended: its answer came, so it resolves')
  const p = f.data[X].connect()
  await p.ready
  const x = f.set([X], 3)
  const y = f.set([J], 4)
  await settle()
  assert.equal(await settled(x), false, 'a ready partition holds X')
  assert.equal(await settled(y), true, 'J is held by none')
})

// ---- C5's review: what its two reviews found, each test red on the code before its fix ----

test('a callback that disconnects its whole mid-DELTA: the DELTA\'s later runs are not folded, and no row comes back after the prune', async () => {
  const { s, f } = await start()
  let h: Any = null
  let calls = 0
  h = f.data.connect(() => {
    calls++
    if (calls === 2) h.disconnect()
  })
  await h.ready
  await settle()
  const w0 = whole(s, 0)
  s.delta(w0.link, {
    sub: w0.sub.sub, touched: [{ slot: slot(K), at: { epoch: 0, seq: 1 } }, { slot: slot(J), at: { epoch: 0, seq: 1 } }],
    runs: [{ timeStep: EPOCH_MS, records: [change(K, 1, 1)] }, { timeStep: 1, records: [change(J, 1, 2)] }],
  })
  await go(s)
  assert.equal(calls, 2, 'no call after the disconnect')
  assert.deepEqual(s.client.reads.held('orders'), [], 'no selection holds a row')
  assert.equal(s.client.reads.live, 0)
  assert.equal(s.faults.length, 0)
})

test('a whole that its own callback disconnects, after a partition behind it handed over: the partition subscribes again and follows later writes', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  s.put({ [K]: { n: 2 } })
  const p = f.data[K].connect()
  await p.ready
  const ps = subOf(s, PARTITION, K)
  s.auto.subs = false
  let w: Any = null
  w = f.data.connect((_v: unknown, c: Any) => { if (!c.first) w.disconnect() })
  await settle()
  s.answer(whole(s, 1))
  const w0 = whole(s, 0)
  // The whole's picture is behind the partition in K's slot: the whole is not ready yet.
  s.snap(w0.link, { sub: w0.sub.sub, first: true, last: true, place: placeOf(s, 0, { [slot(K)]: 1 }), rows: [{ key: [K], version: { epoch: 0, seq: 1 }, value: { n: 1 } }] })
  await go(s)
  w0.live = true
  // One DELTA reaches the partition's cursor: the whole is ready and the partition hands over.
  deltaOn(s, w0, [[slot(K), 2], [slot(J), 1]], [change(K, 2, { n: 2 }), change(J, 1, 'j')], EPOCH_MS)
  await go(s)
  await w.ready
  assert.ok(s.ends.some((e) => e.link === ps.link && e.end.sub === ps.sub.sub), 'handed over')
  // The next commit's callback disconnects the whole: the partition subscribes again.
  s.auto.subs = true
  s.put({ [K]: { n: 3 } })
  await settle()
  assert.equal(seqIn(subOf(s, PARTITION, K).sub.cursor, slot(K)), 3, 'from the whole\'s place')
  s.put({ [K]: { n: 4 } })
  await settle()
  assert.deepEqual(p.value, { n: 4 }, 'it follows later writes')
  assert.deepEqual(await f.data[K].get(), { n: 4 })
  assert.equal(s.faults.length, 0)
})

test('destroy() inside a callback, with a second DELTA for the same subscription in the frame: it is dropped, with no fault', async () => {
  const { s, f } = await start()
  // A second resource keeps the links up.
  await opened(s, 'items')
  let n = 0
  const h = f.data.connect((_v: unknown, c: Any) => { if (!c.first && ++n === 1) f.destroy() })
  await h.ready
  await settle()
  const w0 = whole(s, 0)
  deltaOn(s, w0, [[slot(K), 1]], [change(K, 1, 1)], EPOCH_MS)
  deltaOn(s, w0, [[slot(J), 1]], [change(J, 1, 2)])
  await go(s)
  assert.equal(n, 1)
  assert.deepEqual(s.faults, [])
  assert.deepEqual(s.closed, [])
  assert.equal(s.client.reads.live, 0)
})

test('a link forgets a subscription once it ended: one-time reads, a disconnect and a subscription sent again keep no number past its next; a late frame for a forgotten number is dropped', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  for (let i = 0; i < 20; i++) assert.deepEqual(await f.data[K].get(), { n: 1 })
  assert.equal(s.client.numbered, 0, 'each read ended, its number forgotten')
  const r = subOf(s, ONE_READ, K)
  // A late frame for a forgotten number: dropped, with no fault.
  s.end(r.link, { sub: r.sub.sub, code: ENDED, where: null, earliest: null })
  await go(s)
  assert.deepEqual([s.faults.length, s.closed.length], [0, 0])
  const h = f.data.connect()
  await h.ready
  assert.equal(s.client.numbered, 2, 'one SUB per group')
  for (let i = 0; i < 6; i++) {
    const w0 = whole(s, 0)
    s.end(w0.link, { sub: w0.sub.sub, code: RETRY, where: null, earliest: null })
    await go(s)
    s.tick(AGAIN_MS)
    await settle()
  }
  assert.ok(s.client.numbered <= 3, `a subscription sent again keeps its number before, no more: ${s.client.numbered}`)
  h.disconnect()
  await settle()
  assert.equal(s.client.numbered, 0, 'the selection ended: its numbers forgotten')
  // A number the link never named is still a fault.
  const link = whole(s, 1).link
  s.end(link, { sub: 99, code: ENDED, where: null, earliest: null })
  await go(s)
  assert.ok(s.closed.includes(link))
})

test('a write whose record lands in a DELTA\'s first run resolves then, though a later run of that DELTA is a gap or a skipped record', async () => {
  for (const later of ['gap', 'skipped'] as const) {
    const { s, f } = await start()
    const h = f.data.connect()
    await h.ready
    s.auto.deltas = false
    const w = f.set([K], { n: 1 })
    await settle()
    assert.equal(await settled(w), false, `${later}: it waits for the selection`)
    // No answer to the SUB that follows: the write must resolve by the DELTA alone.
    s.auto.subs = false
    const w0 = whole(s, 0)
    const second: LogRecord = later === 'gap' ? change(J, 3, 'gap') : { seq: 1, more: NONE, body: { kind: 'skipped', code: 5, bits: 0 }, tail: NONE }
    s.delta(w0.link, {
      sub: w0.sub.sub, touched: [{ slot: slot(K), at: { epoch: 0, seq: 1 } }, { slot: slot(J), at: { epoch: 0, seq: later === 'gap' ? 3 : 1 } }],
      runs: [{ timeStep: EPOCH_MS, records: [change(K, 1, { n: 1 })] }, { timeStep: 1, records: [second] }],
    })
    await go(s)
    assert.deepEqual(h.value[K], { n: 1 }, `${later}: the first run is in`)
    assert.equal(s.ends.length, 1, `${later}: the second run sends the subscription again`)
    assert.equal(await settled(w), true, `${later}: its version is in the store, so it resolves now`)
  }
})

test('a write under a selection whose picture is still to come waits for it, for a whole and for a partition (subscribe.25)', async () => {
  for (const which of ['part', 'whole'] as const) {
    const { s, f } = await start()
    s.auto.subs = false
    const h = which === 'part' ? f.data[K].connect() : f.data.connect()
    await settle()
    const w = f.set([K], 1)
    await settle()
    assert.ok(s.kind('write').at(-1)!.answered, `${which}: its done came`)
    assert.equal(await settled(w), false, `${which}: it waits for the selection's picture`)
    for (const ss of s.subs) if (!ss.live) s.answer(ss)
    await go(s)
    assert.equal(await settled(w), true, `${which}: the picture holds it`)
    assert.equal(which === 'part' ? h.value : h.value[K], 1)
  }
})

test('get() on a partition whose own SUB stopped makes a trip: a stopped subscription holds nothing', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  const p = f.data[K].connect()
  await p.ready
  const ps = subOf(s, PARTITION, K)
  s.end(ps.link, { sub: ps.sub.sub, code: BAD_CURSOR, where: null, earliest: null })
  await go(s)
  s.put({ [K]: { n: 2 } })
  await settle()
  const before = s.subs.length
  assert.deepEqual(await f.data[K].get(), { n: 2 }, 'the server\'s row, not the stopped one')
  assert.equal(s.subs.length, before + 1, 'a trip')
  assert.equal(subOf(s, ONE_READ, K).sub.selector, ONE_READ)
})

// ---- M-mono: no read here gives a row older than a position this process has seen ----

test('a whole whose picture is behind this process\'s floor is not ready until its DELTAs reach it; get() meanwhile makes a trip', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  await f.set([K], { n: 2 })
  s.auto.subs = false
  const w = f.data.connect()
  await settle()
  s.answer(whole(s, 1))
  const w0 = whole(s, 0)
  // A lagging copy's picture: K at 1, where this process's own write is at 2.
  s.snap(w0.link, { sub: w0.sub.sub, first: true, last: true, place: placeOf(s, 0, { [slot(K)]: 1 }), rows: [{ key: [K], version: { epoch: 0, seq: 1 }, value: { n: 1 } }] })
  await go(s)
  assert.equal(await settled(w.ready), false, 'not ready behind the floor')
  assert.throws(() => w.value, (e: unknown) => e instanceof FeroError && e.code === 'not-ready')
  s.auto.subs = true
  const before = s.subs.length
  assert.deepEqual(await f.data[K].get(), { n: 2 }, 'never the older row')
  assert.equal(s.subs.length, before + 1, 'a trip')
  w0.live = true
  s.deltaOf(w0, [s.book().batches[1]!])
  await go(s)
  await w.ready
  assert.deepEqual(w.value[K], { n: 2 })
})

test('a partition\'s own picture behind this process\'s floor is not taken: it goes again elsewhere after 200 ms', async () => {
  const { s, f } = await start()
  await f.set([K], 1)
  s.auto.subs = false
  const k = keeper()
  const p = f.data[K].connect(k.fn)
  await settle()
  const ps = subOf(s, PARTITION, K)
  s.snap(ps.link, { sub: ps.sub.sub, first: true, last: true, place: [{ slot: slot(K), at: { epoch: 0, seq: 0 } }], rows: [] })
  await go(s)
  assert.equal(await settled(p.ready), false, 'not taken')
  assert.deepEqual(s.ends.map((e) => [e.link, e.end.sub]), [[ps.link, ps.sub.sub]])
  s.auto.subs = true
  s.tick(AGAIN_MS)
  await settle()
  const again = subOf(s, PARTITION, K)
  assert.notEqual(again.address, ps.address, 'elsewhere')
  await p.ready
  assert.equal(p.value, 1)
  assert.deepEqual(k.got.map((x) => x.v), [1], 'the app never saw the row go back')
})

test('a partition that reads a whole behind this process\'s floor is ready once the whole reaches it; a root get() waits for it too', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  const w = f.data.connect()
  await w.ready
  s.auto.deltas = false
  const ack = f.set([K], { n: 2 })
  const ackJ = f.set([J], 'j')
  await settle()
  assert.equal(await settled(ack), false, 'the whole has not reached it')
  const p = f.data[K].connect()
  await settle()
  assert.equal(await settled(p.ready), false, 'the whole is behind the floor in K\'s slot')
  const all = f.data.get()
  assert.equal(await settled(all), false, 'the root read waits')
  s.deltaOf(whole(s, 0), s.book().batches.slice(-2))
  await go(s)
  await p.ready
  assert.deepEqual(p.value, { n: 2 })
  assert.deepEqual(await all, { [K]: { n: 2 }, [J]: 'j' })
  await ack
  await ackJ
})

// ---- get()'s failures are FeroErrors (error-shape.1) ----

test('a one-time read whose check is refused on its link rejects with that code, a FeroError, outcome refused', async () => {
  const { s, f } = await start()
  s.auto.subs = false
  const g = f.data[K].get()
  await settle()
  const r = subOf(s, ONE_READ, K)
  s.wrongCluster.add('orders')
  s.end(r.link, { sub: r.sub.sub, code: MOVED, where: r.address === 'c' ? 'b' : 'c', earliest: null })
  await go(s)
  s.tick(AGAIN_MS)
  await settle()
  const e = await Promise.resolve(g).then(() => null, (x: unknown) => x)
  assert.ok(e instanceof FeroError && e.code === 'wrong-cluster' && e.outcome === 'refused', String(e))
  assert.deepEqual(e.key, [K])
})

test('a one-time read that stops with no wire code, a must-understand item in its fresh picture or a key with a number step, rejects ended, a FeroError, and prints one fault line', async () => {
  for (const bad of ['must', 'number'] as const) {
    const { s, f } = await start()
    s.auto.subs = false
    const g = f.data[K].get()
    await settle()
    if (bad === 'must') {
      // A row whose value carries a tag this client does not know: twice, the second in the fresh picture.
      const picture = (ss: ServerSub): Uint8Array => {
        const out = new Writer(64)
        putSnap(out, { sub: ss.sub.sub, first: true, last: true, place: [{ slot: slot(K), at: { epoch: 0, seq: 1 } }], rows: [{ key: [K], version: { epoch: 0, seq: 1 }, value: new Uint8Array([0xab, 0xcd]) }] })
        const b = out.copy()
        b[b.findIndex((x, i) => x === 10 && b[i + 1] === 2 && b[i + 2] === 0xab)] = 11
        return b
      }
      s.deliver(subOf(s, ONE_READ, K).link, frameOf(picture(subOf(s, ONE_READ, K))))
      await settle()
      s.deliver(subOf(s, ONE_READ, K).link, frameOf(picture(subOf(s, ONE_READ, K))))
      await settle()
    } else {
      const r = subOf(s, ONE_READ, K)
      s.snap(r.link, { sub: r.sub.sub, first: true, last: true, place: [{ slot: slot(K), at: { epoch: 0, seq: 1 } }], rows: [{ key: [K, 5], version: { epoch: 0, seq: 1 }, value: 1 }] })
      await go(s)
    }
    const e = await Promise.resolve(g).then(() => null, (x: unknown) => x)
    assert.ok(e instanceof FeroError && e.code === 'ended' && e.outcome === 'refused', `${bad}: ${String(e)}`)
    assert.deepEqual(e.key, [K], bad)
    assert.match(e.hint, /this client cannot read, so get\(\) cannot answer it/, `${bad}: its own hint, not the block's`)
    assert.equal(s.faults.length, 1, `${bad}: one named fault`)
    assert.equal(s.closed.length, 0, `${bad}: the link stays`)
  }
})

test('a later connect on a selection one of whose subscriptions stopped takes that group, or that partition, again as one fresh picture (hold.1)', async () => {
  // A whole stopped for group 0 before its picture: the next connect sends group 0 again.
  {
    const { s, f } = await start()
    s.put({ [K]: { n: 1 } })
    s.auto.subs = false
    const a = f.data.connect()
    await settle()
    s.answer(whole(s, 1))
    const w0 = whole(s, 0)
    s.end(w0.link, { sub: w0.sub.sub, code: BAD_CURSOR, where: null, earliest: null })
    await go(s)
    assert.equal(s.faults.length, 1)
    const b = f.data.connect()
    await settle()
    const again = whole(s, 0)
    assert.notEqual(again, w0, 'a SUB for the group it lacks')
    assert.deepEqual(again.sub.cursor, [], 'one fresh picture')
    s.answer(again)
    await go(s)
    await a.ready
    await b.ready
    assert.deepEqual(b.value[K], { n: 1 })
  }
  // A ready whole stopped for group 0: the next connect takes it again, and catches up.
  {
    const { s, f } = await start()
    s.put({ [K]: { n: 1 } })
    const a = f.data.connect()
    await a.ready
    const w0 = whole(s, 0)
    s.end(w0.link, { sub: w0.sub.sub, code: BAD_CURSOR, where: null, earliest: null })
    await go(s)
    s.put({ [K]: { n: 2 } })
    await settle()
    assert.deepEqual(a.value[K], { n: 1 }, 'stopped: it keeps its last value')
    f.data.connect()
    await settle()
    assert.deepEqual(whole(s, 0).sub.cursor, [])
    assert.deepEqual(a.value[K], { n: 2 }, 'the fresh picture is in')
  }
  // A partition whose own SUB stopped: the next connect on it takes it again.
  {
    const { s, f } = await start()
    s.put({ [K]: { n: 1 } })
    const p = f.data[K].connect()
    await p.ready
    const ps = subOf(s, PARTITION, K)
    s.end(ps.link, { sub: ps.sub.sub, code: BAD_CURSOR, where: null, earliest: null })
    await go(s)
    s.put({ [K]: { n: 2 } })
    await settle()
    f.data[K].connect()
    await settle()
    assert.notEqual(subOf(s, PARTITION, K), ps)
    assert.deepEqual(subOf(s, PARTITION, K).sub.cursor, [])
    assert.deepEqual(p.value, { n: 2 })
  }
})

test('get() on the root gives a frozen object: no row can be added, removed or put in its place', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  const w = f.data.connect()
  await w.ready
  const all = await f.data.get()
  assert.ok(Object.isFrozen(all), 'the object itself, not only its rows')
  assert.throws(() => { all[J] = 1 }, TypeError)
  assert.throws(() => { delete all[K] }, TypeError)
  assert.ok(Object.isFrozen(all[K]))
})

// ---- C5's review: mistakes planted in the live link that no test caught; each test goes red on its own ----

/** A view's rows as a plain object. */
const plain = (v: unknown): unknown => JSON.parse(JSON.stringify(v))

test('a resume may send again the batch that holds its cursor\'s record, as flow does: the record at the cursor is dropped and the rest taken, with no gap (selection.3)', async () => {
  const { s, f } = await start()
  s.overlap = true
  s.put({ [K]: { n: 1 } })
  const k = keeper()
  const h = f.data.connect(k.fn)
  await h.ready
  await settle()
  s.put({ [K]: { n: 2 } })
  await settle()
  const w0 = whole(s, 0)
  s.drop(w0.link)
  await settle()
  s.put({ [J]: { n: 3 } })
  s.tick(AGAIN_MS)
  await settle()
  const again = whole(s, 0)
  assert.equal(seqIn(again.sub.cursor, slot(K)), 2)
  assert.deepEqual(plain(h.value), { [K]: { n: 2 }, [J]: { n: 3 } })
  assert.equal(s.ends.length, 0, 'no gap')
  assert.equal(s.subs.length, 4, 'no SUB again')
  assert.deepEqual(k.got.slice(1).map((x) => x.c.diff.map((e: Any) => e.key)), [[K], [J]], 'the record at the cursor makes no call')
})

test('on a partition\'s link a record at or below its cursor is dropped too, the value it carries not shown (selection.3)', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  s.put({ [K]: { n: 2 } })
  const k = keeper()
  const p = f.data[K].connect(k.fn)
  await p.ready
  await settle()
  const ps = subOf(s, PARTITION, K)
  deltaOn(s, ps, [[slot(K), 2]], [change(K, 1, 'old'), change(K, 2, 'old too')], EPOCH_MS)
  await go(s)
  assert.deepEqual(p.value, { n: 2 })
  assert.equal(k.got.length, 1, 'no call')
  assert.deepEqual([s.ends.length, s.faults.length], [0, 0])
})

test('positions come from a picture\'s place, a DELTA\'s slots touched, an END\'s earliest place and a refusal\'s current version, and a lower one never lowers them: a one-time read carries the highest (positions.2)', async () => {
  const floor = (s: Script, key: string): number | undefined => seqIn(subOf(s, ONE_READ, key).sub.cursor, slot(key))
  // A picture's place: a one-time read's own.
  {
    const { s, f } = await start()
    s.put({ [K]: 1 })
    s.put({ [K]: 2 })
    await f.data[K].get()
    assert.equal(floor(s, K), undefined, 'none seen yet')
    await f.data[K].get()
    assert.equal(floor(s, K), 2, 'a picture\'s place')
  }
  // A DELTA's slots touched: past the record it carries.
  {
    const { s, f } = await start()
    const p = f.data[K].connect()
    await p.ready
    deltaOn(s, subOf(s, PARTITION, K), [[slot(K), 7]], [change(K, 5, 'five')], EPOCH_MS)
    await go(s)
    p.disconnect()
    await settle()
    await f.data[K].get()
    assert.equal(floor(s, K), 7, 'a DELTA\'s slots touched')
  }
  // An END's earliest place; then a picture behind it lowers nothing.
  {
    const { s, f } = await start()
    s.put({ [K]: 1 })
    s.auto.subs = false
    const g = f.data[K].get()
    await settle()
    const r = subOf(s, ONE_READ, K)
    s.end(r.link, { sub: r.sub.sub, code: EXPIRED, where: null, earliest: [{ slot: slot(K), at: { epoch: 0, seq: 7 } }] })
    await go(s)
    await assert.rejects(Promise.resolve(g), (e: unknown) => e instanceof FeroError && e.code === 'expired')
    s.auto.subs = true
    assert.equal(await f.data[K].get(), 1)
    assert.equal(floor(s, K), 7, 'an END\'s earliest place')
    await f.data[K].get()
    assert.equal(floor(s, K), 7, 'the picture\'s place at 1 does not lower it')
  }
  // A refusal's current version.
  {
    const { s, f } = await start()
    s.auto.writes = false
    const w = f.set([K], 1)
    await settle()
    s.reply(s.kind('write').at(-1)!, { code: 50, current: { epoch: 0, seq: 4 } })
    s.flush()
    await assert.rejects(Promise.resolve(w), (e: unknown) => e instanceof FeroError && e.code === 'conflict')
    await f.data[K].get()
    assert.equal(floor(s, K), 4, 'a refusal\'s current version')
  }
})

test('the handover waits for the whole to reach the partition\'s cursor: a whole DELTA short of it leaves the partition its SUB (pick 10)', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  s.put({ [K]: { n: 2 } })
  const p = f.data[K].connect()
  await p.ready
  const ps = subOf(s, PARTITION, K)
  s.auto.subs = false
  const w = f.data.connect()
  await settle()
  s.answer(whole(s, 1))
  const w0 = whole(s, 0)
  s.snap(w0.link, { sub: w0.sub.sub, first: true, last: true, place: placeOf(s, 0, { [slot(K)]: 1 }), rows: [{ key: [K], version: { epoch: 0, seq: 1 }, value: { n: 1 } }] })
  await go(s)
  w0.live = true
  s.put({ [J]: { n: 5 } })
  await settle()
  assert.equal(s.ends.length, 0, 'the whole is at 1 in K\'s slot, the partition at 2: no handover yet')
  assert.deepEqual(p.value, { n: 2 })
  s.deltaOf(w0, [s.book().batches[1]!])
  await go(s)
  await w.ready
  assert.deepEqual(s.ends.map((e) => [e.link, e.end.sub]), [[ps.link, ps.sub.sub]], 'it reached it: the handover')
  assert.deepEqual(plain(w.value), { [K]: { n: 2 }, [J]: { n: 5 } })
})

test('a partition sends its own SUB while the whole\'s picture of its group is not in, or once the whole stopped there (selection.4)', async () => {
  const { s, f } = await start()
  s.auto.subs = false
  f.data.connect()
  await settle()
  f.data[K].connect()
  await settle()
  assert.equal(s.subs.filter((x) => x.sub.selector === PARTITION).length, 1, 'no picture of its group yet: its own SUB')
  const t = await start()
  const w = t.f.data.connect()
  await w.ready
  const w1 = whole(t.s, 1)
  t.s.end(w1.link, { sub: w1.sub.sub, code: BAD_CURSOR, where: null, earliest: null })
  await go(t.s)
  t.f.data[X].connect()
  t.f.data[K].connect()
  await settle()
  assert.deepEqual(t.s.subs.filter((x) => x.sub.selector === PARTITION).map((x) => x.sub.key?.[0]), [X], 'X\'s group stopped: its own SUB; K\'s goes on: none')
})

test('a picture cut after its first part, by END backpressure or a lost link, leaves no part behind: the next picture is taken whole (subscribe.37)', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  s.cuts = 1
  const h = f.data.connect()
  await settle()
  assert.equal(s.ends.length, 0)
  s.tick(AGAIN_MS)
  await settle()
  assert.equal(await settled(h.ready), true, 'the fresh picture is taken')
  assert.deepEqual(plain(h.value), { [K]: { n: 1 } })
  assert.deepEqual([s.faults.length, s.closed.length], [0, 0])
  // A lost link after a first part.
  const t = await start()
  t.s.put({ [K]: { n: 1 } })
  t.s.auto.subs = false
  const g = t.f.data.connect()
  await settle()
  const w0 = whole(t.s, 0)
  t.s.answer(whole(t.s, 1))
  t.s.snap(w0.link, { sub: w0.sub.sub, first: true, last: false, place: null, rows: [{ key: [K], version: { epoch: 0, seq: 1 }, value: { n: 1 } }] })
  await go(t.s)
  t.s.drop(w0.link)
  await settle()
  t.s.auto.subs = true
  t.s.tick(AGAIN_MS)
  await settle()
  assert.equal(await settled(g.ready), true, 'the next picture is taken')
  assert.deepEqual(plain(g.value), { [K]: { n: 1 } })
  assert.deepEqual(t.s.faults, [])
})

test('a picture cut inside a cut row, by a lost link, leaves no piece behind: the next picture is taken whole (subscribe.37)', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  s.auto.subs = false
  const g = f.data.connect()
  await settle()
  const w0 = whole(s, 0)
  s.answer(whole(s, 1))
  s.snap(w0.link, { sub: w0.sub.sub, first: true, last: false, cut: true, place: null, rows: [], head: { key: [K], version: { epoch: 0, seq: 1 }, whole: 12, piece: valueBytes('abcdefghij').subarray(0, 5) } })
  await go(s)
  s.drop(w0.link)
  await settle()
  s.auto.subs = true
  s.tick(AGAIN_MS)
  await settle()
  assert.equal(await settled(g.ready), true, 'the next picture is taken')
  assert.deepEqual(plain(g.value), { [K]: { n: 1 } })
  assert.deepEqual(s.faults, [])
})

test('a lost link sends again a subscription whose picture had not come (subscribe.18)', async () => {
  const { s, f } = await start()
  s.auto.subs = false
  const h = f.data.connect()
  await settle()
  const w0 = whole(s, 0)
  s.drop(w0.link)
  await settle()
  s.auto.subs = true
  s.tick(AGAIN_MS)
  await settle()
  assert.equal(s.subs.length, 4, 'each group again')
  assert.equal(await settled(h.ready), true)
})

test('a subscription sent again takes its first run\'s time step as milliseconds since 1970 (subscribe.41)', async () => {
  const { s, f } = await start()
  const k = keeper()
  const h = f.data.connect(k.fn)
  await h.ready
  await settle()
  s.put({ [K]: { n: 1 } })
  await settle()
  assert.equal(k.got.at(-1)!.c.time, EPOCH_MS)
  const w0 = whole(s, 0)
  s.end(w0.link, { sub: w0.sub.sub, code: RETRY, where: null, earliest: null })
  await go(s)
  s.tick(AGAIN_MS)
  await settle()
  s.put({ [K]: { n: 2 } })
  await settle()
  assert.deepEqual(h.value[K], { n: 2 })
  assert.equal(k.got.at(-1)!.c.time, EPOCH_MS + AGAIN_MS, 'the server\'s new subscription starts its time again')
})

test('after a skipped record\'s fresh-picture SUB, a frame in flight for the number before it is dropped, not taken by the new one (subscribe.10)', async () => {
  const { s, f } = await start()
  const h = f.data.connect()
  await h.ready
  const w0 = whole(s, 0)
  const skipped: LogRecord = { seq: 1, more: NONE, body: { kind: 'skipped', code: 5, bits: 0 }, tail: NONE }
  s.book().seq.set(slot(K), 1)
  s.auto.subs = false
  deltaOn(s, w0, [[slot(K), 1]], [skipped], EPOCH_MS)
  await go(s)
  const fresh = whole(s, 0)
  assert.notEqual(fresh, w0)
  assert.equal(fresh.link, w0.link, 'the same link')
  deltaOn(s, w0, [[slot(J), 1]], [change(J, 1, 'late')])
  await go(s)
  assert.deepEqual([s.faults.length, s.closed.length], [0, 0], 'dropped')
  s.answer(fresh)
  await go(s)
  assert.equal(h.value[J], undefined)
  assert.deepEqual(s.faults, [])
})

test('when the whole stops for one group, only the partitions of that group subscribe on their own (selection.5)', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  s.put({ [X]: { n: 2 } })
  const w = f.data.connect()
  await w.ready
  const pk = f.data[K].connect()
  const px = f.data[X].connect()
  await pk.ready
  await px.ready
  assert.equal(s.subs.length, 2)
  const w1 = whole(s, 1)
  s.end(w1.link, { sub: w1.sub.sub, code: BAD_CURSOR, where: null, earliest: null })
  await go(s)
  await settle()
  assert.deepEqual(s.subs.filter((x) => x.sub.selector === PARTITION).map((x) => x.sub.key?.[0]), [X])
  assert.deepEqual([pk.value, px.value], [{ n: 1 }, { n: 2 }])
})

test('a whole is not ready while its pictures\' places leave a slot out, though every group\'s picture is in (selection.1)', async () => {
  const { s, f } = await start()
  s.auto.subs = false
  const w = f.data.connect()
  await settle()
  s.answer(whole(s, 1))
  const w0 = whole(s, 0)
  s.snap(w0.link, { sub: w0.sub.sub, first: true, last: true, place: placeOf(s, 0).filter((x) => x.slot !== slot(M)), rows: [] })
  await go(s)
  assert.equal(await settled(w.ready), false, 'M\'s slot has no place')
  assert.deepEqual(s.faults, [])
})

test('a partition\'s picture: one holding another row closes the link and puts nothing; one that lacks its row removes it (subscribe.11)', async () => {
  const { s, f } = await start()
  s.auto.subs = false
  f.data[K].connect()
  await settle()
  const ps = subOf(s, PARTITION, K)
  s.snap(ps.link, { sub: ps.sub.sub, first: true, last: true, place: [{ slot: slot(K), at: { epoch: 0, seq: 1 } }], rows: [{ key: [K], version: { epoch: 0, seq: 1 }, value: 1 }, { key: [J], version: { epoch: 0, seq: 1 }, value: 2 }] })
  await go(s)
  assert.ok(s.closed.includes(ps.link))
  assert.deepEqual(s.client.reads.held('orders'), [])
  // A partition whose own SUB stopped keeps its row; taken again, its fresh picture lacks it.
  const t = await start()
  t.s.put({ [K]: { n: 1 } })
  const pk = keeper()
  const p = t.f.data[K].connect(pk.fn)
  await p.ready
  const qs = subOf(t.s, PARTITION, K)
  t.s.end(qs.link, { sub: qs.sub.sub, code: BAD_CURSOR, where: null, earliest: null })
  await go(t.s)
  assert.deepEqual(p.value, { n: 1 })
  t.s.put({ [K]: undefined })
  t.f.data[K].connect()
  await settle()
  assert.equal(p.value, undefined, 'removed')
  // The picture's remove names no version: the entry has none, and so has c.version.
  const rc = pk.got.at(-1)!.c
  assert.deepEqual(rc.diff.map((e: Any) => [e.type, e.key, e.version]), [['remove', K, undefined]])
  assert.equal(rc.version, undefined)
  assert.deepEqual(t.s.client.reads.held('orders'), [])
})

// ---- C5's recheck: what it found; each test red on the code before its fix ----

test('a whole stopped for one group keeps that group\'s rows when another selection ends: its handles keep their last value (pick 3\'s amendment after the recheck; pick 9)', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  s.put({ [X]: { n: 2 } })
  const w = f.data.connect()
  await w.ready
  const w1 = whole(s, 1)
  s.end(w1.link, { sub: w1.sub.sub, code: BAD_CURSOR, where: null, earliest: null })
  await go(s)
  await settle()
  assert.deepEqual([w.value[K], w.value[X]], [{ n: 1 }, { n: 2 }], 'the stop keeps the last value')
  // A partition of the other group, read from the whole, connected and let go.
  const pk = f.data[K].connect()
  await pk.ready
  pk.disconnect()
  await go(s)
  await settle()
  assert.deepEqual([w.value[K], w.value[X]], [{ n: 1 }, { n: 2 }], 'no log removed X: it stays')
  assert.deepEqual(s.client.reads.held('orders').sort(), [K, X].sort())
  // A partition of the stopped group, on its own SUB, let go: the whole still holds X.
  const px = f.data[X].connect()
  await px.ready
  px.disconnect()
  await go(s)
  await settle()
  assert.deepEqual(w.value[X], { n: 2 })
  // A later connect takes the stopped group again as one fresh picture. Until it is in, another
  // selection's end still keeps X; the picture then replaces the group's rows.
  s.put({ [X]: undefined })
  s.auto.subs = false
  const w2 = f.data.connect()
  await settle()
  const pk2 = f.data[K].connect()
  await pk2.ready
  pk2.disconnect()
  await go(s)
  await settle()
  assert.deepEqual(w.value[X], { n: 2 }, 'kept until the fresh picture is in')
  s.answer(whole(s, 1))
  await go(s)
  await settle()
  assert.equal(w.value[X], undefined, 'the fresh picture lacks X: removed')
  // Once the whole ends, nothing holds them.
  w2.disconnect()
  w.disconnect()
  await go(s)
  await settle()
  assert.deepEqual(s.client.reads.held('orders'), [])
})

test('a partition not ready yet, reading a whole behind the floor, is ready once the whole ends or stops for its group: it takes one fresh picture, and a write under it resolves (selection.5)', async () => {
  for (const how of ['disconnect', 'bad-cursor'] as const) {
    const { s, f } = await start()
    s.put({ [K]: { n: 1 } })
    const w = f.data.connect()
    await w.ready
    s.auto.deltas = false
    const ack = f.set([K], { n: 2 })
    await settle()
    const p = f.data[K].connect()
    await settle()
    assert.equal(await settled(p.ready), false, `${how}: the whole is behind the floor in K's slot`)
    s.auto.deltas = true
    if (how === 'disconnect') {
      w.disconnect()
    } else {
      const w0 = whole(s, 0)
      s.end(w0.link, { sub: w0.sub.sub, code: BAD_CURSOR, where: null, earliest: null })
    }
    await go(s)
    s.tick(AGAIN_MS)
    await settle()
    assert.equal(await settled(p.ready), true, `${how}: its picture makes it ready`)
    assert.deepEqual(p.value, { n: 2 }, how)
    assert.equal(await settled(ack), true, `${how}: the write under it resolves`)
    assert.deepEqual(subOf(s, PARTITION, K).sub.cursor, [], `${how}: one fresh picture, not the whole's place`)
    const later = f.set([K], { n: 3 })
    await settle()
    assert.equal(await settled(later), true, `${how}: a later write resolves`)
    assert.deepEqual(p.value, { n: 3 }, how)
  }
})

test('a partition the whole hands over to again reads it from the floor it holds then, not the one it held before it left (selection.5)', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  const a = f.data.connect()
  await a.ready
  s.auto.deltas = false
  await settle()
  f.set([K], { n: 2 })
  await settle()
  const k = keeper()
  const p = f.data[K].connect(k.fn)
  await settle()
  // The whole ends before it reaches the floor, 2: the partition goes on its own, its picture held.
  s.auto.subs = false
  a.disconnect()
  await settle()
  // A write raises the floor to 3; then a new whole's picture comes from a copy at 2.
  f.set([K], { n: 3 })
  await settle()
  const b = f.data.connect()
  await settle()
  s.answer(whole(s, 1))
  const w0 = whole(s, 0)
  s.snap(w0.link, { sub: w0.sub.sub, first: true, last: true, place: placeOf(s, 0, { [slot(K)]: 2 }), rows: [{ key: [K], version: { epoch: 0, seq: 2 }, value: { n: 2 } }] })
  await go(s)
  assert.equal(await settled(p.ready), false, 'the whole is at 2, behind the floor of 3')
  w0.live = true
  s.deltaOf(w0, [s.book().batches.at(-1)!])
  await go(s)
  await b.ready
  await p.ready
  assert.deepEqual(p.value, { n: 3 })
  assert.deepEqual(k.got.map((x) => x.v), [{ n: 3 }], 'the app never saw the row at 2')
})

test('get() on the root with a stopped group behind the floor is refused not-held, a FeroError, at once or while it waits (pick 15)', async () => {
  const notHeld = (e: unknown): boolean => e instanceof FeroError && e.code === 'not-held' && e.outcome === 'refused' && /connect\(\) the root again/.test(e.hint ?? '')
  // The group stops; then a write in it raises the floor past its place.
  {
    const { s, f } = await start()
    s.put({ [K]: { n: 1 } })
    const w = f.data.connect()
    await w.ready
    const w0 = whole(s, 0)
    s.end(w0.link, { sub: w0.sub.sub, code: BAD_CURSOR, where: null, earliest: null })
    await go(s)
    await f.set([K], { n: 2 })
    const all = f.data.get()
    assert.equal(await settled(all), true, 'it does not wait for a place that never moves')
    await assert.rejects(Promise.resolve(all), notHeld)
  }
  // A root get waits for the floor; then the group stops.
  {
    const { s, f } = await start()
    s.put({ [K]: { n: 1 } })
    const w = f.data.connect()
    await w.ready
    s.auto.deltas = false
    await settle()
    f.set([K], { n: 2 })
    await settle()
    const all = f.data.get()
    assert.equal(await settled(all), false, 'it waits for the whole to reach the floor')
    const w0 = whole(s, 0)
    s.end(w0.link, { sub: w0.sub.sub, code: BAD_CURSOR, where: null, earliest: null })
    await go(s)
    assert.equal(await settled(all), true, 'the stop refuses it')
    await assert.rejects(Promise.resolve(all), notHeld)
  }
  // A stopped group at the floor: the whole's rows, as its value shows them.
  {
    const { s, f } = await start()
    s.put({ [K]: { n: 1 } })
    const w = f.data.connect()
    await w.ready
    const w1 = whole(s, 1)
    s.end(w1.link, { sub: w1.sub.sub, code: BAD_CURSOR, where: null, earliest: null })
    await go(s)
    assert.deepEqual(plain(await f.data.get()), { [K]: { n: 1 } })
  }
})

// ---- C5's recheck: mistakes planted that every test let through; each test goes red on its own ----

test('a write in a group whose whole subscription stopped resolves at its answer: a stopped subscription holds nothing (pick 16)', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  const w = f.data.connect()
  await w.ready
  const w0 = whole(s, 0)
  s.end(w0.link, { sub: w0.sub.sub, code: BAD_CURSOR, where: null, earliest: null })
  await go(s)
  const ack = f.set([K], { n: 2 })
  await settle()
  assert.ok(s.kind('write').at(-1)!.answered)
  assert.equal(await settled(ack), true, 'it waits for no place that never moves')
})

test('a ready whole\'s fresh picture behind this process\'s floor is not taken: it goes again elsewhere, and the older row is never shown', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  const k = keeper()
  const h = f.data.connect(k.fn)
  await h.ready
  await f.set([K], { n: 2 })
  assert.deepEqual(h.value[K], { n: 2 })
  // A skipped record on the whole link: a fresh picture at the same server, from a copy at 1.
  s.auto.subs = false
  const w0 = whole(s, 0)
  deltaOn(s, w0, [[slot(K), 2]], [{ seq: 2, more: NONE, body: { kind: 'skipped', code: 5, bits: 0 }, tail: NONE }])
  await go(s)
  const fresh = whole(s, 0)
  assert.deepEqual(fresh.sub.cursor, [])
  s.snap(fresh.link, { sub: fresh.sub.sub, first: true, last: true, place: placeOf(s, 0, { [slot(K)]: 1 }), rows: [{ key: [K], version: { epoch: 0, seq: 1 }, value: { n: 1 } }] })
  await go(s)
  assert.deepEqual(h.value[K], { n: 2 }, 'not the row at 1')
  assert.ok(s.ends.some((e) => e.link === fresh.link && e.end.sub === fresh.sub.sub), 'it leaves that copy')
  s.auto.subs = true
  s.tick(AGAIN_MS)
  await settle()
  assert.notEqual(whole(s, 0).address, fresh.address, 'elsewhere')
  assert.deepEqual(h.value[K], { n: 2 })
  assert.deepEqual(k.got.map((x) => (x.v as Any)[K]), [{ n: 1 }, { n: 2 }], 'the row never went back to 1')
})

test('a whole behind the floor is not ready at a DELTA short of it: floor 3, a DELTA to 2 (pick 7)', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  await f.set([K], { n: 2 })
  await f.set([K], { n: 3 })
  s.auto.subs = false
  const w = f.data.connect()
  await settle()
  s.answer(whole(s, 1))
  const w0 = whole(s, 0)
  s.snap(w0.link, { sub: w0.sub.sub, first: true, last: true, place: placeOf(s, 0, { [slot(K)]: 1 }), rows: [{ key: [K], version: { epoch: 0, seq: 1 }, value: { n: 1 } }] })
  await go(s)
  w0.live = true
  s.deltaOf(w0, [s.book().batches[1]!])
  await go(s)
  assert.equal(await settled(w.ready), false, 'at 2, short of 3')
  s.deltaOf(w0, [s.book().batches[2]!])
  await go(s)
  await w.ready
  assert.deepEqual(w.value[K], { n: 3 })
})

test('a stopped subscription leaves its link\'s numbers, and a later connect\'s restart adds only its own (C5\'s review: a link keeps no subscription it no longer serves)', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  const w = f.data.connect()
  await w.ready
  assert.equal(s.client.numbered, 2)
  const w0 = whole(s, 0)
  s.end(w0.link, { sub: w0.sub.sub, code: BAD_CURSOR, where: null, earliest: null })
  await go(s)
  assert.equal(s.client.numbered, 1, 'the stopped one is forgotten')
  f.data.connect()
  await settle()
  assert.equal(s.client.numbered, 2, 'its restart takes one number')
  // A partition's own subscription too.
  const t = await start()
  const p = t.f.data[K].connect()
  await p.ready
  assert.equal(t.s.client.numbered, 1)
  const ps = subOf(t.s, PARTITION, K)
  t.s.end(ps.link, { sub: ps.sub.sub, code: BAD_CURSOR, where: null, earliest: null })
  await go(t.s)
  assert.equal(t.s.client.numbered, 0)
  t.f.data[K].connect()
  await settle()
  assert.equal(t.s.client.numbered, 1)
})

test('a later connect\'s restart reads the stopped group as lacking until its fresh picture is in: get() makes a trip meanwhile (hold.1)', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  const w = f.data.connect()
  await w.ready
  const w0 = whole(s, 0)
  s.end(w0.link, { sub: w0.sub.sub, code: BAD_CURSOR, where: null, earliest: null })
  await go(s)
  s.put({ [K]: { n: 2 } })
  s.auto.subs = false
  f.data.connect()
  await settle()
  const g = f.data[K].get()
  await settle()
  const r = subOf(s, ONE_READ, K)
  s.answer(r)
  await go(s)
  assert.deepEqual(await g, { n: 2 }, 'the server\'s row, by a trip')
})

test('a later connect on a partition whose own SUB stopped, while the whole reads its group, sends no SUB: the whole takes it over (pick 9)', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  s.put({ [K]: { n: 2 } })
  const p = f.data[K].connect()
  await p.ready
  const ps = subOf(s, PARTITION, K)
  s.auto.subs = false
  const w = f.data.connect()
  await settle()
  s.answer(whole(s, 1))
  const w0 = whole(s, 0)
  // The whole's picture is at 1 in K's slot, behind the partition at 2: no handover yet.
  s.snap(w0.link, { sub: w0.sub.sub, first: true, last: true, place: placeOf(s, 0, { [slot(K)]: 1 }), rows: [{ key: [K], version: { epoch: 0, seq: 1 }, value: { n: 1 } }] })
  await go(s)
  s.end(ps.link, { sub: ps.sub.sub, code: BAD_CURSOR, where: null, earliest: null })
  await go(s)
  f.data[K].connect()
  await settle()
  assert.equal(s.subs.filter((x) => x.sub.selector === PARTITION).length, 1, 'no SUB of its own')
  w0.live = true
  s.deltaOf(w0, [s.book().batches[1]!])
  await go(s)
  await w.ready
  s.auto.subs = true
  s.put({ [K]: { n: 3 } })
  await settle()
  assert.deepEqual(p.value, { n: 3 }, 'it follows the whole')
})

// ---- waits(): what holds a live process (SHELL 2.12, "A client started before its servers") ----

test('waits(): a get() with no answer holds, and lets go once it is answered; a write\'s done parked for a selection holds, and lets go once the selection has its version', async () => {
  {
    const { s, f } = await start()
    assert.equal(s.client.waits(), false, 'idle: nothing waits')
    s.auto.subs = false
    const g = f.data[K].get()
    await settle()
    assert.equal(s.client.waits(), true, 'a get() with no answer holds')
    s.answer(subOf(s, ONE_READ, K))
    await go(s)
    assert.equal(await g, undefined, 'no row')
    assert.equal(s.client.waits(), false, 'answered: it lets go')
  }
  {
    const { s, f } = await start()
    const h = f.data.connect()
    await h.ready
    s.auto.deltas = false
    const w = f.set([K], { n: 1 })
    await settle()
    assert.ok(s.kind('write').at(-1)!.answered, 'its done came')
    assert.equal(await settled(w), false, 'it waits for the selection')
    assert.equal(s.client.waits(), true, 'a done parked for a selection holds')
    s.deltaOf(whole(s, 0), [s.book().batches.at(-1)!])
    await go(s)
    await w
    assert.equal(s.client.waits(), true, 'resolved, but the connect() link is open: it holds (2.12, "An open connect() holds its process until it ends")')
    h.disconnect()
    assert.equal(s.client.waits(), false, 'the link ended: it lets go')
  }
})

// C4 of spec/SURFACE.md 5.13 (pick 11): an expiry, record kind 3, folds as any whole remove.
// Planted: kind 3 folded as nothing (select.ts) turns it red.

/** An expiry of `key` at `seq`: the slot leader's own stream, its number and floor the slot's sequence (stream-numbers.12). */
const expiryOf = (key: string, seq: number): LogRecord => ({
  seq, more: NONE, tail: NONE, reason: 'ttl',
  body: { kind: 'change', numbers: { stream: 0n, number: seq, floor: seq }, change: { type: 'remove', rows: [key], path: [], at: null, value: undefined } },
})

test('C4: an expiry record (kind 3, reason ttl) in a DELTA removes its row from a whole resource\'s selection, its diff a remove (writer-time.5)', async () => {
  const { s, f } = await start()
  const k = keeper()
  const h = f.data.connect(k.fn)
  await h.ready
  const w0 = whole(s, 0)
  deltaOn(s, w0, [[slot(K), 1], [slot(J), 1]], [change(K, 1, { n: 1 }), change(J, 1, 2)], EPOCH_MS)
  await go(s)
  assert.deepEqual([h.value[K], h.value[J]], [{ n: 1 }, 2])
  deltaOn(s, w0, [[slot(K), 2]], [expiryOf(K, 2)], EPOCH_MS + 1)
  await go(s)
  assert.equal(h.value[K], undefined, 'gone')
  assert.equal(h.value[J], 2, 'another row stays')
  const last = k.got.at(-1)!.c
  assert.deepEqual(last.diff.map((e: Any) => [e.type, e.key]), [['remove', K]])
  assert.equal(seqIn(cursorOf(h.cursor).slots, slot(K)), 2, 'the cursor moved past it')
  assert.deepEqual([s.ends.length, s.faults.length], [0, 0])
})

test('C4: an expiry record in a partition\'s DELTA removes its row (writer-time.5)', async () => {
  const { s, f } = await start()
  const p = f.data[K].connect()
  await p.ready
  const ps = subOf(s, PARTITION, K)
  deltaOn(s, ps, [[slot(K), 1]], [change(K, 1, { n: 1 })], EPOCH_MS)
  await go(s)
  assert.deepEqual(p.value, { n: 1 })
  deltaOn(s, ps, [[slot(K), 2]], [expiryOf(K, 2)], EPOCH_MS + 1)
  await go(s)
  assert.equal(p.value, undefined, 'gone')
  assert.deepEqual([s.ends.length, s.faults.length], [0, 0])
})
