// Pictures against the scripted server (client DESIGN 2.8, "A picture"; 2.10, "The reader's half
// of a cut row"): one change whatever its parts, a row cut across them, and each part that closes
// the link. Each test goes red on the mistake it names.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { AGAIN_MS } from '../src/net.ts'
import { RETRY } from '../src/codec/code.ts'
import { ONE_READ, PARTITION } from '../src/codec/flow.ts'
import { versionText } from '../src/codec/version.ts'
import { Script, groupOfSlot, settle, settled, type Any, type ServerSub } from './script.ts'
import { K, J, M, X, slot, start, go, whole, subOf, keeper, placed, placeOf, valueBytes, plain } from './reading.ts'

// ---- What a picture changes ----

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
  assert.ok(placed(again), 'it went with its cursor')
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
  // A live partition's fresh picture on its own number (a skip's, subscribe.34) that lacks its row.
  const t = await start()
  t.s.put({ [K]: { n: 1 } })
  const pk = keeper()
  const p = t.f.data[K].connect(pk.fn)
  await p.ready
  const qs = subOf(t.s, PARTITION, K)
  t.s.auto.deltas = false
  t.s.put({ [K]: undefined })
  t.s.snap(qs.link, { sub: qs.sub.sub, first: true, last: true, place: [{ slot: slot(K), at: { epoch: 0, seq: t.s.book().seq.get(slot(K)) ?? 0 } }], rows: [] })
  await go(t.s)
  assert.equal(p.value, undefined, 'removed')
  // The picture's remove names no version: the entry has none, and so has c.version.
  const rc = pk.got.at(-1)!.c
  assert.deepEqual(rc.diff.map((e: Any) => [e.type, e.key, e.version]), [['remove', K, undefined]])
  assert.equal(rc.version, undefined)
  assert.deepEqual(t.s.client.reads.held('orders'), [])
  assert.equal(t.s.faults.length, 0)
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

// ---- In parts (subscribe.37) ----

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
  const parts = s.client.folds.parts
  s.snap(again.link, { sub: again.sub.sub, first: true, last: false, place: null, rows: [{ key: [K], version: { epoch: 0, seq: 5 }, value: { n: 5 } }] })
  await go(s)
  assert.deepEqual(h.value[K], { n: 1 }, 'nothing goes in before the last part')
  assert.equal(s.client.folds.parts, parts + 1, 'the part is counted as it comes')
  assert.deepEqual(h.value[J], { n: 2 })
  assert.equal(k.got.length, 1)
  s.snap(again.link, { sub: again.sub.sub, first: false, last: true, place: placeOf(s, 0, { [slot(K)]: 5 }), rows: [{ key: [J], version: s.book().rows.get(J)!.version, value: { n: 2 } }] })
  await go(s)
  assert.deepEqual(h.value[K], { n: 5 })
  assert.deepEqual(k.got.map((x) => x.c.diff.map((e: Any) => e.type + ':' + e.key)), [[`add:${K}`, `add:${J}`], [`update:${K}`]], 'one change, no row removed on the way')
})

test('the first picture of a whole goes in a part at a time, in its order, where no one else reads the rows; with a row\'s link there, as one change', async () => {
  const keys = Array.from({ length: 12_000 }, (_, i) => `r${i}`).filter((key) => groupOfSlot(slot(key)) === 0).slice(0, 5_000)
  for (const beside of [false, true]) {
    const { s, f } = await start()
    s.put(Object.fromEntries(keys.map((key, n) => [key, { n }])))
    const row = beside ? f.data[keys[7] as string].connect() : null
    await go(s)
    const { lanes } = s.client.folds
    const k = keeper()
    const h = f.data.connect(k.fn)
    await go(s)
    await h.ready
    await settle()
    assert.equal(s.client.folds.lanes - lanes, beside ? 1 : 5)
    assert.deepEqual(Object.entries(h.value).map(([key, v]: Any) => [key, v.n]).sort((a, b) => a[1] - b[1]), keys.map((key, n) => [key, n]))
    if (!beside) assert.deepEqual(Object.keys(h.value), keys, 'the order it came in')
    assert.equal(k.got.length, 1, 'one commit told, every row in it')
    assert.equal(k.got[0]?.c.diff.length, keys.length)
    assert.deepEqual(row?.value, beside ? { n: 7 } : undefined)
  }
})

test('a picture part out of turn closes the link: a part with none begun, a first inside one', async () => {
  for (const bad of ['no-first', 'two-firsts'] as const) {
    const { s, f } = await start()
    s.auto.subs = false
    f.data.connect()
    await settle()
    const w0 = whole(s, 0)
    const part = (first: boolean, last: boolean): void => s.snap(w0.link, { sub: w0.sub.sub, first, last, place: last ? placeOf(s, 0) : null, rows: last ? [] : [{ key: [K], version: { epoch: 0, seq: 1 }, value: 1 }] })
    if (bad === 'no-first') part(false, true)
    if (bad === 'two-firsts') { part(true, false); part(true, true) }
    await go(s)
    assert.ok(s.closed.includes(w0.link), bad)
    assert.equal(s.faults.length, 1, bad)
  }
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

// ---- A row cut across parts (SHAPES question 27) ----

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
