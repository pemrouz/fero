// G4 (spec/GROUPED.md 4): a resource with its rows in groups, as a client reads and writes it.
// Seeded runs of writes, by the app and by others, on a row, a field, a room and several rows at
// once, beside links, loops and reads on a row, a field, a room and the whole, each held against a
// plain object of objects. Then the word itself: what is asked before a server has answered, with
// the word and without, a word that is not the log's, and a stream's client, which reads no rows.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { type Change, type Step } from '../src/codec/change.ts'
import { STREAM } from '../src/codec/answer.ts'
import { ONE_READ, PARTITION } from '../src/codec/flow.ts'
import { FeroError } from '../src/error.ts'
import { type Opened } from '../src/index.ts'
import { offHits, switchAllOn, switchOff } from '../src/rule.ts'
import { versionText } from '../src/codec/version.ts'
import { Script, codeOf, draws, keyIn, lastWrite, opened, positionBytes, rejection, settle, settled, throwsCode, type Any } from './script.ts'

const HOSTS = { hosts: ['a', 'b', 'c'] }
const [A, B, C] = [keyIn(0), keyIn(0, 1), keyIn(1)]
/** A room's own name is a row of it too, and so are another room's, a word of the handle's and digits. */
const ROWS: readonly string[] = [A, B, 'r1', 'get', '7']

/** A script whose `orders` holds its rows in groups, open. */
const start = async (opts: Any = {}): Promise<{ s: Script, f: Any }> => {
  const s = new Script({ grouped: ['orders'] })
  return { s, f: await opened(s, 'orders', { ...HOSTS, linger: { ms: 0 }, ...opts }) }
}

type Rooms = Map<string, Map<string, Any>>

/** Rows as app code gets them, a link's view or a frozen object, as maps: each own key and its value. */
const plain = (rows: Any): Map<string, Any> => new Map(Object.keys(rows).map((k) => [k, rows[k]]))
const roomsOf = (rows: Any): Rooms => new Map(Object.keys(rows).map((k) => [k, plain(rows[k])]))
/** A map whose order says nothing. */
const sorted = <T>(m: Map<string, T>): [string, T][] => [...m].sort(([x], [y]) => (x < y ? -1 : 1))
const same = (got: Map<string, Any>, want: Map<string, Any> | undefined, what: string): void => { assert.deepEqual(sorted(got), sorted(want ?? new Map()), what) }
const sameRooms = (got: Rooms, want: Rooms, what: string): void => {
  const held = new Map([...want].filter(([, rows]) => rows.size > 0))
  assert.deepEqual([...got.keys()].sort(), [...held.keys()].sort(), what)
  for (const [room, rows] of got) same(rows, held.get(room), `${what}, room ${room}`)
}

/** A link of a run, with the rows its commits add up to. */
interface Held { readonly steps: readonly string[], readonly h: Any, readonly rows: Rooms, calls: number, last: Any }

const run = async (seed: number): Promise<void> => {
  const draw = draws(seed)
  const one = <T>(xs: readonly T[]): T => xs[draw(xs.length)] as T
  // Every other run keeps the rows of its links past their end.
  const { s, f } = await start(seed % 2 === 0 ? { hold: '1MB' } : {})
  const model: Rooms = new Map()
  const links = new Set<Held>()
  let n = 0

  const rowsOf = (room: string): Map<string, Any> => model.get(room) ?? (model.set(room, new Map()).get(room) as Map<string, Any>)
  /** The model takes a write of `path` in a row; a field's write on no row makes none. */
  const put = (room: string, row: string, path: readonly string[], value: Any): void => {
    const rows = rowsOf(room)
    const next = path.length === 0 ? value : { ...rows.get(row), [path[0] as string]: value }
    if (next === undefined) rows.delete(row)
    else rows.set(row, next)
  }
  const fresh = (): Any => ({ n: ++n, t: 'x'.repeat(draw(3)) })

  const write = async (): Promise<void> => {
    const room = one([A, B, C])
    const row = one(ROWS)
    const there = rowsOf(room).has(row)
    switch (draw(9)) {
      case 0: { const v = fresh(); await f.data[room][row].set(v); return put(room, row, [], v) }
      case 1: { const v = fresh(); await f.set([room, row], v); return put(room, row, [], v) }
      case 2: if (!there) return; await f.at(room, row).n.set(-n); return put(room, row, ['n'], -n)
      case 3: await f.data[room][row].remove(); return put(room, row, [], undefined)
      case 4: {
        const rows: [string, Any][] = ROWS.filter(() => draw(2) === 0).map((k) => [k, fresh()])
        if (rows.length === 0 && rowsOf(room).size === 0) return
        const ack = await f.data[room].set(Object.fromEntries(rows))
        assert.deepEqual(ack.key, [room])
        model.set(room, new Map(rows))
        return
      }
      case 5: if (rowsOf(room).size === 0) return; await f.data[room].remove(); model.delete(room); return
      case 6: {
        const v = fresh(), other = one(ROWS.filter((k) => k !== row))
        await f.batch([{ key: [room, row], value: v }, { key: [room, row, 'm'], value: 1 }, { key: [room, other], remove: true }])
        put(room, row, [], { ...v, m: 1 })
        return put(room, other, [], undefined)
      }
      case 7: {
        await f.data[room][row].set((v: Any) => ({ ...v, k: (v?.k ?? 0) + 1 }))
        const v = rowsOf(room).get(row)
        return put(room, row, [], { ...v, k: (v?.k ?? 0) + 1 })
      }
      default: return others()
    }
  }

  /** Another client's write: several rows of a room in one batch; now and then one row twice, or there and gone. */
  const others = (): void => {
    const room = one([A, B, C])
    const changes: Change[] = []
    for (let i = 1 + draw(4); i > 0; i--) {
      const k = one(ROWS), gone = draw(3) === 0, v = gone ? undefined : fresh()
      changes.push({ type: gone ? 'remove' : 'update', rows: [room, k], path: [], at: null, value: v })
      put(room, k, [], v)
    }
    s.commit(changes)
  }

  /** Each live subscription misses a few batches, and is shown a whole new picture. */
  const again = async (): Promise<void> => {
    s.auto.deltas = false
    for (let i = draw(4); i >= 0; i--) others()
    for (const ss of s.live()) if (ss.live && ss.sub.selector !== ONE_READ) s.pictureOf(ss)
    s.auto.deltas = true
    s.flush()
    await settle()
  }

  /** A link on the whole whose pictures are older than what the links on its rooms have been given: each room stays ahead of them. */
  const late = async (): Promise<void> => {
    s.auto.subs = false
    const from = s.subs.length
    link([])
    await settle()
    const subs = s.subs.slice(from).map((ss) => ({ ss, place: s.placeOf(ss), rows: s.rowsFor(ss), at: s.entryAt(ss.sub.group), n: ss.book.batches.length }))
    for (let i = draw(4); i >= 0; i--) others()
    await settle()
    for (const { ss, place, rows, at, n: seen } of subs) {
      s.snap(ss.link, { sub: ss.sub.sub, first: true, last: true, place, rows, at })
      s.deltaOf(ss, ss.book.batches.slice(seen))
      ss.live = true
    }
    s.auto.subs = true
    s.flush()
    await settle()
  }

  /** What the model holds at `steps`, as maps. */
  const want = (steps: readonly string[]): Any => {
    const [room, row, field] = steps
    const v = row === undefined ? undefined : model.get(room as string)?.get(row)
    return field === undefined ? v : v?.[field]
  }

  const somewhere = (): string[] => one([[], [one([A, B, C])], [one([A, B, C]), one(ROWS)], [one([A, B, C]), one(ROWS), 'n']])
  const link = (steps: readonly string[]): Held => {
    const l: Held = { steps, h: f.at(...steps).connect((v: Any, c: Any) => { told(l, v, c) }), rows: new Map(), calls: 0, last: undefined }
    links.add(l)
    return l
  }

  /** A link's commit: each entry names its room and its row, follows the one before, and its records carry the whole key. */
  const told = (l: Held, v: Any, c: Any): void => {
    const what = `seed ${seed}, a link on [${l.steps}], call ${++l.calls}`
    const [room, row] = l.steps
    assert.equal(c.first, l.calls === 1, what)
    let newest = ''
    for (const e of c.diff) {
      if (room !== undefined) assert.equal(e.partition, room, what)
      if (row !== undefined) assert.equal(e.key, row, what)
      const rows = l.rows.get(e.partition) ?? (l.rows.set(e.partition, new Map()).get(e.partition) as Map<string, Any>)
      // A link on a field is not called for its row's other fields, so its rows move unseen.
      if (l.steps.length < 3) assert.equal(e.prev, rows.get(e.key), `${what}: prev is the row given before, by reference`)
      assert.equal(e.type, e.row === undefined ? 'remove' : e.prev === undefined ? 'add' : 'update', what)
      if (e.row === undefined) rows.delete(e.key)
      else {
        rows.set(e.key, e.row)
        assert.ok(Object.isFrozen(e.row), what)
      }
      if (e.version > newest) newest = e.version
    }
    // A room's version is its newest row's; a whole has none.
    assert.equal(c.version, room === undefined || newest === '' ? undefined : newest, `${what}: its version`)
    for (const r of c.recs()) {
      assert.ok(r.key.length >= 2 && (room === undefined || r.key[0] === room) && (row === undefined || r.key[1] === row), `${what}: a record of [${r.key}]`)
    }
    if (l.steps.length === 3) l.last = v
  }

  const check = async (): Promise<void> => {
    await settle()
    for (const l of links) {
      const what = `seed ${seed}, a link on [${l.steps}]`
      const v = l.h.value
      if (l.steps.length === 0) {
        sameRooms(roomsOf(v), model, what)
        sameRooms(new Map([...l.rows].filter(([, rows]) => rows.size > 0)), model, `${what}, its diffs`)
      } else if (l.steps.length === 1) {
        same(plain(v), model.get(l.steps[0] as string), what)
        same(l.rows.get(l.steps[0] as string) ?? new Map(), model.get(l.steps[0] as string), `${what}, its diffs`)
      } else {
        assert.deepEqual(v, want(l.steps), what)
        if (l.steps.length === 3) assert.deepEqual(l.last, want(l.steps), `${what}, its last call`)
      }
    }
  }

  const read = async (): Promise<void> => {
    const steps = somewhere()
    const what = `seed ${seed}, get() of [${steps}]`
    if (steps.length === 0) {
      if (![...links].some((l) => l.steps.length === 0)) return assert.deepEqual(await codeOf(f.data.get()), ['not-held', 'refused'])
      return sameRooms(roomsOf(await f.data.get()), model, what)
    }
    const v = await f.at(...steps).get()
    if (steps.length === 1) {
      const rows = model.get(steps[0] as string)
      if (rows === undefined || rows.size === 0) return assert.equal(v, undefined, what)
      assert.ok(Object.isFrozen(v), what)
      return same(plain(v), rows, what)
    }
    assert.deepEqual(v, want(steps), what)
    const with_ = await f.at(...steps).get({ version: true })
    assert.deepEqual(with_?.value, want(steps), what)
  }

  for (let i = 0; i < 30; i++) {
    const k = draw(12)
    if (k < 6) await write()
    else if (k < 8) await link(somewhere()).h.ready
    else if (k === 8) { if (links.size > 0) { const l = one([...links]); l.h.disconnect(); links.delete(l) } }
    else if (k === 9) await again()
    else if (k === 10) await late()
    else await read()
    await check()
  }
  for (const l of links) l.h.disconnect()
  await settle()
  assert.deepEqual(s.client.reads.held('orders'), [], `seed ${seed}: no row is left once no link is`)
  assert.deepEqual([...s.printed, ...s.faults], [], `seed ${seed}`)
}

test('G4: writes, links and reads on a row, a field, a room and the whole against a plain object of objects, 300 seeds', async () => {
  for (let seed = 1; seed <= 300; seed++) await run(seed)
})

test('G4: a row link\'s commit is its row\'s alone, its version the row\'s, one object for the row\'s links; a write beside the row calls none of them (commit-object.3)', async () => {
  const { s, f } = await start()
  s.commit([{ type: 'update', rows: [A, 'r1'], path: [], at: null, value: { n: 1 } }])
  const got: Any[] = [], field: Any[] = []
  f.data[A].r1.connect((v: Any, c: Any) => { got.push([v, c]) })
  f.data[A].r1.n.connect((v: Any, c: Any) => { field.push([v, c]) })
  await settle()
  await f.data[A].r2.set({ n: 2 })
  assert.deepEqual([got.length, field.length], [1, 1], 'a write beside the row')
  s.commit([
    { type: 'update', rows: [A, 'r1'], path: ['n'], at: null, value: 5 },
    { type: 'update', rows: [A, 'r2'], path: ['n'], at: null, value: 6 },
  ])
  await settle()
  const [[v, c], [, same]] = [got[1], field[1]]
  assert.deepEqual(v, { n: 5 })
  assert.equal(c, same, 'one object')
  assert.deepEqual(c.diff.map((e: Any) => [e.partition, e.key, e.row]), [[A, 'r1', { n: 5 }]])
  assert.deepEqual(c.recs().map((r: Any) => r.key), [[A, 'r1', 'n']])
  assert.equal(c.version, c.diff[0].version)
  assert.equal(c.version, (await f.data[A].r1.get({ version: true })).version)
})

test('G4: a loop over a room merges its rows one by one, a key of two rooms kept apart on the whole\'s', async () => {
  const { s, f } = await start()
  const it = f.data.connect()[Symbol.asyncIterator]()
  await it.next()
  const put = (room: string, key: string, n: number): void => { s.commit([{ type: 'update', rows: [room, key], path: [], at: null, value: { n } }]) }
  put(A, 'r1', 1)
  put(B, 'r1', 2)
  put(A, 'r1', 3)
  await settle()
  const { value: [rows, c] } = await it.next()
  assert.deepEqual(c.diff.map((e: Any) => [e.type, e.partition, e.key, e.row.n]).sort(), [['add', A, 'r1', 3], ['add', B, 'r1', 2]].sort())
  assert.deepEqual([rows[A].r1, rows[B].r1], [{ n: 3 }, { n: 2 }])
})

test('G4: a room\'s read is one trip for the room, a row\'s for that row alone; a room has no version of its own', async () => {
  const { s, f } = await start()
  s.commit(['r1', 'r2'].map((k, i): Change => ({ type: 'update', rows: [A, k], path: [], at: null, value: { n: i } })))
  const from = s.subs.length
  assert.deepEqual(await f.data[A].get(), { r1: { n: 0 }, r2: { n: 1 } })
  assert.deepEqual(await f.data[A].r2.get(), { n: 1 })
  assert.equal(await f.data[A].none.get(), undefined)
  assert.equal(await f.data[B].get(), undefined, 'a room with no row')
  assert.deepEqual(s.subs.slice(from).map((x) => [x.sub.selector, x.sub.key]), [[ONE_READ, [A]], [ONE_READ, [A, 'r2']], [ONE_READ, [A, 'none']], [ONE_READ, [B]]])
  assert.deepEqual(await codeOf(f.data[A].get({ version: true })), ['bad-arg', 'refused'])
  assert.deepEqual(s.client.reads.held('orders'), [], 'nothing kept')
})

test('G4: a batch whose last write is of an older row is seen at its newest: its handle waits for the room\'s link, and the next read starts past it (positions.2; subscribe.25)', async () => {
  const { s, f } = await start()
  s.auto.writes = s.auto.deltas = false
  const room = f.data[A].connect()
  await room.ready
  const made = f.batch([{ key: [A, 'r1'], value: { n: 1 } }, { key: [A, 'gone'], remove: true }])
  await settle()
  const batch = s.commit([{ type: 'update', rows: [A, 'r1'], path: [], at: null, value: { n: 1 } }])
  // A remove of nothing is told its row's version as it stands, and the batch's is its last write's.
  s.reply(s.last(), { code: 0, version: { epoch: 0, seq: 0 }, result: { value: [[positionBytes(0, 1)], [positionBytes(0, 0)]] } })
  s.flush()
  await settle()
  assert.equal(await settled(made), false, 'the link does not show it yet')
  s.deltaOf(s.subs.at(-1)!, [batch])
  s.flush()
  assert.deepEqual((await made).map((x: Any) => x.version), [versionText(0, 1), versionText(0, 0)])
  assert.deepEqual({ ...room.value }, { r1: { n: 1 } })
  room.disconnect()
  await f.data[A].get()
  assert.deepEqual(s.subs.at(-1)!.sub.cursor.map((x) => x.at), [{ epoch: 0, seq: 1 }])
})

test('G4: a link\'s view of a room, and a room of the whole\'s, are live, and throw ended after the link\'s end, one taken before it too (link-ends.7)', async () => {
  const { s, f } = await start()
  const room = f.data[A].connect(), whole = f.data.connect()
  await Promise.all([room.ready, whole.ready])
  const [mine, every] = [room.value, whole.value]
  assert.deepEqual([Object.keys(mine), Object.keys(every), every[A], A in every], [[], [], undefined, false], 'a room with no row')
  await f.data[A].r1.set({ n: 1 })
  const part = every[A]
  assert.deepEqual([mine.r1, 'r1' in mine, { ...part }, JSON.stringify(every)], [{ n: 1 }, true, { r1: { n: 1 } }, JSON.stringify({ [A]: { r1: { n: 1 } } })])
  assert.throws(() => { 'use strict'; part.r1 = 2 }, TypeError)
  whole.disconnect()
  for (const read of [() => every[A], () => part.r1, () => Object.keys(part), () => 'r1' in part]) throwsCode(read, 'ended')
  assert.deepEqual(mine.r1, { n: 1 }, 'the other link\'s goes on')
  room.disconnect()
  throwsCode(() => mine.r1, 'ended')
  assert.deepEqual(s.faults, [])
})

test('G4: get({ when }) on a room is given undefined while it has no row, and resolves with its rows as they are then', async () => {
  const { s, f } = await start()
  const seen: Any[] = []
  const p = f.data[A].get({ when: (rows: Any) => { seen.push(rows === undefined ? null : Object.keys(rows)); return rows !== undefined && 'r2' in rows } })
  await settle()
  assert.deepEqual([seen, await settled(p)], [[null], false])
  s.commit([{ type: 'update', rows: [A, 'r1'], path: [], at: null, value: 1 }])
  await settle()
  s.commit([{ type: 'update', rows: [A, 'r2'], path: [], at: null, value: 2 }])
  const rows = await p
  assert.deepEqual([seen, rows, Object.isFrozen(rows)], [[null, ['r1'], ['r1', 'r2']], { r1: 1, r2: 2 }, true])
  const gone = f.data[A].get({ when: (r: Any) => r === undefined })
  await f.data[A].remove()
  assert.equal(await gone, undefined)
})

test('G4: a room\'s rows are kept under a hold as a size, and shown again at once (share.3)', async () => {
  const { s, f } = await start({ hold: '1MB' })
  s.commit(['r1', 'r2'].map((k, i): Change => ({ type: 'update', rows: [A, k], path: [], at: null, value: { n: i } })))
  const h = f.data[A].connect()
  await h.ready
  h.disconnect()
  await settle()
  assert.deepEqual(s.client.reads.held('orders'), [])
  const again = f.data[A].connect()
  await again.ready
  assert.deepEqual({ ...again.value }, { r1: { n: 0 }, r2: { n: 1 } })
  assert.equal(s.subs.filter((x) => x.sub.selector === PARTITION).at(-1)?.sub.cursor.length, 1, 'it goes on from its place')
})

test('G4: a write\'s options go with a row\'s two steps: ttl, while, if, and set(fn) reads its row alone', async () => {
  const s = new Script({ grouped: ['orders'], lease: true, sessionMs: 3_000 })
  const f = await opened(s) as Any
  await settle()
  const row = f.data[A].r1
  await row.set(1, { ttl: '30s' })
  assert.deepEqual(lastWrite(s).write.change.rows, [A, 'r1'])
  await row.set((v: Any) => v + 1)
  assert.deepEqual(s.subs.at(-1)?.sub.key, [A, 'r1'])
  assert.equal(await row.get(), 2)
  await f.data[A].r2.set({ n: 1 }, { while: 'session' })
  assert.deepEqual(s.kind('write').at(-1)?.ask.item, { ...lastWrite(s), write: { ...lastWrite(s).write, change: { ...lastWrite(s).write.change, rows: [A, 'r2'] } } })
})

// ---- The word, and what is asked before a server answers ----

/** An open with no server up, past its `connect.wait`; `up()` brings the servers. */
const early = async (grouped: boolean, opts: Any = {}): Promise<{ s: Script, f: Any, up: () => Promise<void> }> => {
  const s = new Script(grouped ? { grouped: ['orders'] } : {})
  s.hold.add('a')
  const p = opened(s, 'orders', { hosts: ['a'], linger: { ms: 0 }, connect: { wait: '1s' }, ...opts })
  s.tick(1000)
  const f = await p as Any
  return { s, f, up: async () => { s.hold.clear(); s.up(s.linkTo('a')); await settle(); s.tick(500); await settle() } }
}

test('G4: an open that says rows: \'grouped\' asks at once, before a server answers, and each ask goes out with the room\'s two steps', async () => {
  const { s, f, up } = await early(true, { rows: 'grouped' })
  const asks = [f.data[A].r1.set({ n: 1 }), f.batch([{ key: [A, 'r2'], value: 2 }, { key: [A, 'r3'], value: 3 }]), f.data[A].r1.get(), f.data[A].get()]
  const links = [f.data.connect(), f.data[A].connect(), f.data[A].r1.connect()]
  await up()
  for (const x of [...asks, ...links.map((h) => h.ready)]) await x
  assert.deepEqual(links.map((h, i) => (i === 0 ? { ...h.value[A] } : i === 1 ? { ...h.value } : h.value)), [{ r1: { n: 1 }, r2: 2, r3: 3 }, { r1: { n: 1 }, r2: 2, r3: 3 }, { n: 1 }])
  assert.deepEqual(s.faults, [])
})

test('G4: with no word and no server yet, a key is taken for a plain row\'s: each ask and each link of it is refused config at the answer, unsent, its hint the word; what comes after is right (resource-shape.1)', async () => {
  const { s, f, up } = await early(true)
  const row = f.data[A].r1
  const bad = [row.set({ n: 1 }), row.set((v: Any) => v), f.data[B].remove(), f.batch([{ key: [A, 'r2'], value: 2 }]), row.get(), f.data[A].get(), f.data[A].get({ when: () => true }), f.data[A].ping()]
  const links = [f.data[A].connect(), row.connect(), f.data.connect()]
  const reader = row.changes()[Symbol.asyncIterator]().next()
  const sent = s.got.length
  await up()
  const errors = [...await Promise.all(bad.map(rejection)), ...await Promise.all(links.map((h) => rejection(h.closed))), await rejection(reader)] as FeroError[]
  for (const e of errors) {
    assert.ok(e instanceof FeroError, String(e))
    assert.deepEqual([e.code, e.outcome], ['config', 'refused'], e.message)
    assert.match(e.hint, /Open it with \{ rows: 'grouped' \}/)
  }
  assert.deepEqual(s.got.slice(sent).filter((g) => g.ask.kind !== 'hint'), [], 'no write or call was sent')
  await row.set({ n: 1 })
  assert.deepEqual(lastWrite(s).write.change.rows, [A, 'r1'])
  const h = f.data.connect()
  await h.ready
  assert.deepEqual(h.value[A].r1, { n: 1 })
  assert.deepEqual(await f.data[A].get(), { r1: { n: 1 } })
})

test('G4: with no word and no server yet, a link on the whole and an open\'s hold name no key, so they go on with the log\'s word', async () => {
  const { f, up } = await early(true, { hold: 'all' })
  const h = f.data.connect()
  await up()
  await h.ready
  await f.data[A].r1.set({ n: 1 })
  assert.deepEqual([{ ...h.value[A] }, await f.data.get()], [{ r1: { n: 1 } }, { [A]: { r1: { n: 1 } } }])
  // Beside a key taken wrongly the hold goes on too: only what the app asked is refused.
  const two = await early(true, { hold: 'all' })
  const w = two.f.data[A].r1.set({ n: 1 })
  await two.up()
  assert.deepEqual(await codeOf(w), ['config', 'refused'])
  assert.deepEqual(await two.f.data.get(), {})
  await two.f.data[A].r1.set({ n: 2 })
  assert.deepEqual(await two.f.data.get(), { [A]: { r1: { n: 2 } } })
})

test('G4: an open whose word is not the log\'s is refused config, naming both, before the answer or after; a word that is none is refused at once (resource-shape.1)', async () => {
  const refused = async (p: Promise<Opened>, says: RegExp): Promise<void> => {
    const e = await rejection(p)
    assert.ok(e instanceof FeroError && e.code === 'config', String(e))
    assert.match(e.message, says)
  }
  for (const [grouped, rows, says] of [[true, true, /rows: true, where its log holds rows: 'grouped'$/], [false, 'grouped', /rows: 'grouped', where its log holds rows: true$/]] as const) {
    const s = new Script(grouped ? { grouped: ['orders'] } : {})
    await refused(opened(s, 'orders', { ...HOSTS, rows } as Any), says)
    // A later open with no word, or with the right one, is a fresh one.
    await opened(s)
    await opened(s, 'orders', { ...HOSTS, rows: grouped ? 'grouped' : true } as Any)
    await refused(opened(s, 'orders', { ...HOSTS, rows } as Any), says)
  }
  // Gone on without a server: its handle's asks are refused so at the answer, and after it.
  const { f, up, s } = await early(true, { rows: true })
  await refused(opened(s, 'orders', { hosts: ['a'], rows: 'grouped' } as Any), /rows: 'grouped', where this client holds rows: true$/)
  const w = f.data[A].set(1)
  await up()
  for (const p of [w, f.data[A].get()]) assert.deepEqual(await codeOf(p), ['config', 'refused'])
  await refused(opened(new Script(), 'orders', { ...HOSTS, rows: 'rooms' } as Any), /rows "rooms": it must be true, 'grouped' or false$/)
})

test('G4: a stream\'s client refuses every read no-rows, its hold too, once it knows; a write goes out, one made before the answer too (stream-rows.2)', async () => {
  const s = new Script()
  s.shapes.set('orders', STREAM)
  const f = await opened(s) as Any
  for (const p of [f.data[A].get(), f.data.get(), f.data[A].set((v: Any) => v), f.data[A].past(-1)]) assert.deepEqual(await codeOf(p), ['no-rows', 'refused'])
  throwsCode(() => f.data.connect(), 'no-rows', /changes\(\)/)
  throwsCode(() => f.data[A].connect(), 'no-rows')
  await f.data[A].set({ n: 1 })
  assert.deepEqual(await codeOf(opened(s, 'orders', { ...HOSTS, hold: 'all' })), ['no-rows', 'refused'])
  const e = await early(false, { hold: 'all' })
  e.s.shapes.set('orders', STREAM)
  const [w, r, h, p] = [e.f.data[A].set({ n: 2 }), e.f.data[A].get(), e.f.data.connect(), e.f.data[A].past(-1)]
  await e.up()
  await w
  assert.deepEqual([await codeOf(r), await codeOf(h.closed), await codeOf(p)], Array(3).fill(['no-rows', 'refused']))
})

// Last in the file: switchAllOn() turns on a rule that RULE_OFF switched off.
test('G4 the marker bites switched off: with resource-shape.1 off an open\'s own word stands, whatever its log holds', async () => {
  try {
    switchOff('resource-shape.1')
    const s = new Script({ grouped: ['orders'] })
    const f = await opened(s, 'orders', { ...HOSTS, rows: true } as Any) as Any
    await f.data[A].set({ n: 1 })
    assert.deepEqual(lastWrite(s).write.change.rows, [A] as Step[])
    assert.ok(offHits() > 0)
  } finally {
    switchAllOn()
  }
})
