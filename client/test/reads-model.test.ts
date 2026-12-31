// The client's reads against a plain model of the log (client DESIGN 2.8, 2.9). Rows change at
// random, copies of the servers answer late and behind, links and subscriptions are cut, and the
// app connects, disconnects and reads, inside its callbacks too. The model keeps each row's value
// at each sequence of its slot. At each callback a link's rows are the model's at the place its
// commit names, no slot's place goes back, and its diffs add up to its value; a get() is never
// older than the floor it began with. At the end each link holds the last rows, and nothing is
// left once all have ended. Seeded, so every run draws the same steps.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { AGAIN_MS } from '../src/net.ts'
import { type Change } from '../src/codec/change.ts'
import { BACKPRESSURE, END_CODE, MOVED, RETRY } from '../src/codec/code.ts'
import { type EntryAt, type SlotAt } from '../src/codec/cursor.ts'
import { ONE_READ, PARTITION, WHOLE, type Run } from '../src/codec/flow.ts'
import { versionText } from '../src/codec/version.ts'
import { type Batch, type ServerSub, MEMBERS, groupOfSlot, settle, type Any } from './script.ts'
import { K, X, cursorOf, slot, start } from './reading.ts'

/** A key that shares `k`'s slot, so a partition's place counts another partition's records. */
const twin = (k: string): string => {
  for (let i = 0; ; i++) if (slot(`t${i}`) === slot(k)) return `t${i}`
}
const KEYS = [K, twin(K), X, '5', '007', '-1', '4294967295', 'length', 'prototype', 'é😀', ' ']

/** A fixed draw (mulberry32), so every run is the same. */
const draws = (seed: number): ((n: number) => number) => {
  let x = seed
  return (n) => {
    x = (x + 0x6d2b79f5) | 0
    let t = Math.imul(x ^ (x >>> 15), 1 | x)
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t
    return ((t ^ (t >>> 14)) >>> 0) % n
  }
}

/** A row's value from sequence `seq` of its slot on; undefined where it is not there. */
interface At { seq: number, value: unknown }
/** A group's state after some of its batches. */
interface State { rows: Map<string, At>, seqs: Map<number, number> }
/** A link as the app holds it: the rows its diffs add up to, and the place it was told: its slot's, or each group's entry. */
interface Held { key: string | null, h: Any, rows: Map<string, unknown>, at: Map<number, number>, calls: number }

const run = async (seed: number, steps: number, hold?: string, linger = 0): Promise<void> => {
  const draw = draws(seed)
  const one = <T>(xs: readonly T[]): T => xs[draw(xs.length)] as T
  const { s, f } = await start(hold, linger)
  s.auto.subs = false
  s.auto.deltas = false
  const book = s.book()
  const batches: Batch[][] = [[], []]
  const states: State[][] = [0, 1].map(() => [{ rows: new Map(), seqs: new Map() }])
  const past = new Map<string, At[]>(KEYS.map((k) => [k, [{ seq: 0, value: undefined }]]))
  const at = (k: string, seq: number): At => past.get(k)!.filter((x) => x.seq <= seq).at(-1)!
  let n = 0

  /** The model takes the batches committed since the last time. */
  let taken = 0
  const learn = (): void => {
    for (const b of book.batches.slice(taken)) {
      const was = states[b.group]!.at(-1)!
      const now: State = { rows: new Map(was.rows), seqs: new Map(was.seqs) }
      for (const r of b.recs) {
        const { rows, path, type, value } = (r.rec.body as { change: Change }).change
        const k = rows[0] as string
        let v: unknown = type === 'remove' ? undefined : value
        if (path.length > 0) {
          const row = { ...(now.rows.get(k)!.value as Record<string, unknown>) }
          if (type === 'remove') delete row[path[0]!]
          else row[path[0]!] = value
          v = row
        }
        now.seqs.set(r.slot, r.rec.seq)
        if (v === undefined) now.rows.delete(k)
        else now.rows.set(k, { seq: r.rec.seq, value: v })
        past.get(k)!.push({ seq: r.rec.seq, value: v })
      }
      states[b.group]!.push(now)
      batches[b.group]!.push(b)
    }
    taken = book.batches.length
  }
  const change = (k: string): Change => {
    const had = book.rows.get(k)?.value
    const of = (type: Change['type'], path: string[], value?: unknown): Change => ({ type, rows: [k], path, at: null, value })
    const roll = draw(10)
    if (typeof had === 'object' && roll < 4) return of('update', [one(['a', '0', 'length'])], ++n)
    if (typeof had === 'object' && roll < 5) return of('remove', ['a'])
    if (had !== undefined && roll < 7) return of('remove', [])
    return of('update', [], roll === 9 ? 5 : { a: ++n, b: { c: n } })
  }

  // ---- The servers: each subscription is served by a copy that may be behind ----

  const live = (): ServerSub[] => s.subs.filter((x) => !x.ended)
  const end = (x: ServerSub, code: number): void => {
    s.end(x.link, { sub: x.sub.sub, code, where: code === MOVED ? one(MEMBERS) : null, earliest: null })
    x.ended = true
  }
  /** How many batches of its group each subscription has had. */
  const had = new Map<ServerSub, number>()
  const answer = (x: ServerSub, last: boolean): void => {
    const { sub } = x
    const g = sub.group
    const root = sub.selector === WHOLE
    const key = sub.key?.[0] as string
    const all = batches[g]!
    const i = last ? all.length : Math.max(0, all.length - draw(4))
    const { rows, seqs } = states[g]![i]!
    // A copy behind the cursor sends no picture (`subscribe.2`).
    if (root ? (sub.at?.index ?? 0) > i : sub.cursor.some((c) => c.at.seq > (seqs.get(c.slot) ?? 0))) return end(x, RETRY)
    x.live = true
    if (sub.at !== undefined && draw(5) > 0) {
      had.set(x, (sub.at as EntryAt).index)
      return
    }
    if (sub.selector === PARTITION && sub.cursor.length > 0 && draw(5) > 0) {
      const from = new Map(sub.cursor.map((c) => [c.slot, c.at.seq]))
      const next = all.findIndex((b) => b.recs.some((r) => r.rec.seq > (from.get(r.slot) ?? Infinity)))
      had.set(x, next < 0 ? all.length : next)
      return
    }
    const place: SlotAt[] = []
    for (let sl = 0; sl < 4096; sl++) {
      if (root ? groupOfSlot(sl) === g && seqs.has(sl) : sl === slot(key)) place.push({ slot: sl, at: { epoch: 0, seq: seqs.get(sl) ?? 0 } })
    }
    const out = [...rows].filter(([k]) => sub.selector === WHOLE || k === key).map(([k, r]) => ({ key: [k], version: { epoch: 0, seq: r.seq }, value: r.value }))
    const cut = out.length > 1 && draw(2) === 0 ? 1 : 0
    if (cut === 1) {
      s.snap(x.link, { sub: sub.sub, first: true, last: false, place: null, rows: out.slice(0, 1) })
      if (!last && draw(4) === 0) return end(x, BACKPRESSURE)
    }
    s.snap(x.link, { sub: sub.sub, first: cut === 0, last: true, place, at: root ? { epoch: 0, index: i, count: 0 } : null, rows: out.slice(cut) })
    if (sub.selector === ONE_READ) end(x, END_CODE)
    had.set(x, i)
  }
  const serve = (x: ServerSub, last: boolean): void => {
    const from = had.get(x)
    if (from === undefined) return answer(x, last)
    const all = batches[x.sub.group]!
    const to = last ? all.length : Math.min(all.length, from + 1 + draw(3))
    const touched = new Map<number, number>()
    const runs: Run[] = []
    for (const b of all.slice(from, to)) {
      const recs = b.recs.filter((r) => x.sub.selector !== PARTITION || (r.rec.body as { change: Change }).change.rows[0] === x.sub.key?.[0])
      if (recs.length === 0) continue
      for (const r of b.recs) if (recs.some((y) => y.slot === r.slot)) touched.set(r.slot, r.rec.seq)
      runs.push({ timeStep: 1, index: b.index, records: recs.map((r) => r.rec) })
    }
    had.set(x, to)
    if (runs.length === 0) return
    s.delta(x.link, { sub: x.sub.sub, touched: [...touched].sort((a, b) => a[0] - b[0]).map(([sl, seq]) => ({ slot: sl, at: { epoch: 0, seq } })), runs })
  }

  // ---- The app ----

  const links: Held[] = []
  const wrong: unknown[] = []
  const told = (l: Held, v: Any, c: Any): void => {
    assert.ok(links.includes(l), 'no call after its end')
    assert.equal(c.first, l.calls++ === 0)
    const { place } = cursorOf(c.cursor)
    assert.equal('slot' in place, l.key !== null)
    for (const [i, to] of 'slot' in place ? [[place.slot, place.at.seq] as const] : place.map((x) => [x.group, x.index] as const)) {
      assert.ok(to >= (l.at.get(i) ?? 0), 'no place goes back')
      l.at.set(i, to)
    }
    // A row at the link's place: at its slot's sequence, or in its group's state after that entry.
    const there = (k: string): At => {
      const sl = slot(k), g = groupOfSlot(sl)
      return at(k, 'slot' in place ? place.at.seq : states[g]![l.at.get(g)!]!.seqs.get(sl) ?? 0)
    }
    for (const e of c.diff) {
      if (!c.first) assert.equal(e.prev, l.rows.get(e.key), 'prev, by reference')
      assert.equal(e.type, e.row === undefined ? 'remove' : l.rows.has(e.key) ? 'update' : 'add')
      if (e.version !== undefined) assert.equal(e.version, versionText(0, there(e.key).seq))
      if (e.row === undefined) l.rows.delete(e.key)
      else l.rows.set(e.key, e.row)
    }
    for (const k of l.key === null ? KEYS : [l.key]) {
      const row = l.key === null ? v[k] : v
      assert.equal(row, l.rows.get(k), `${k}: the diffs give the value`)
      assert.deepEqual(row, there(k).value, `${k}: the row at the place`)
    }
  }
  const connect = (key: string | null): void => {
    const l: Held = { key, h: null, rows: new Map(), at: new Map(), calls: 0 }
    links.push(l)
    l.h = (key === null ? f.data : f.data[key]).connect((v: unknown, c: unknown) => {
      try {
        told(l, v, c)
      } catch (e) {
        wrong.push(e)
      }
      const roll = draw(12)
      if (roll === 0) disconnect(one(links))
      else if (roll === 1) connect(one(KEYS))
      else if (roll === 2) connect(null)
      else if (roll === 3) get(one(KEYS))
    })
  }
  const disconnect = (l: Held | undefined): void => {
    if (l === undefined) return
    links.splice(links.indexOf(l), 1)
    l.h.disconnect()
  }
  let reads = 0
  const get = (k: string): void => {
    const floor = s.client.reads.positions(s.client.resource('orders', ['a'])).at(slot(k))?.seq ?? 0
    reads++
    f.data[k].get({ version: true }).then((got: { value: unknown, version: string } | undefined) => {
      reads--
      const fits = past.get(k)!.filter((x) => x.seq >= at(k, floor).seq)
      const same = got === undefined ? fits.find((x) => x.value === undefined) : fits.find((x) => versionText(0, x.seq) === got.version)
      assert.ok(same !== undefined, `${k}: a get() at or past its floor`)
      assert.deepEqual(got?.value, same.value)
    }).catch((e: unknown) => { wrong.push(e) })
  }
  const step = (roll: number): void => {
    if (roll < 22) {
      const g = draw(2)
      const keys = new Set([1, 2, 3].map(() => one(KEYS)).filter((k) => groupOfSlot(slot(k)) === g))
      if (keys.size > 0) s.commit([...keys].map(change))
    } else if (roll < 30) void f.set([one(KEYS)], { a: ++n })
    else if (roll < 44) connect(draw(3) === 0 ? null : one(KEYS))
    else if (roll < 54) disconnect(one(links))
    else if (roll < 60) get(one(KEYS))
    else if (roll < 85) {
      const x = one(live())
      if (x === undefined) return
      if (roll < 82) serve(x, false)
      else end(x, one([RETRY, BACKPRESSURE, MOVED]))
    } else if (roll < 87) {
      const link = one(live())?.link
      if (link === undefined) return
      for (const x of live()) if (x.link === link) x.ended = true
      s.drop(link)
    } else if (roll < 92) s.tick(AGAIN_MS)
  }
  const check = (): void => {
    if (wrong.length > 0) throw wrong[0]
    assert.deepEqual([s.faults, s.printed, s.closed], [[], [], []])
  }

  for (let i = 0; i < steps; i++) {
    step(draw(100))
    s.pump()
    learn()
    if (draw(2) === 0) s.flush()
    await settle()
    check()
  }
  // Every server catches up and answers.
  for (let i = 0; i < 8; i++) {
    for (const x of live()) serve(x, true)
    s.flush()
    await settle()
    s.tick(AGAIN_MS)
    await settle()
  }
  check()
  assert.equal(reads, 0, 'every get() was answered')
  for (const l of links) {
    assert.ok(l.calls > 0, 'every link had its first call')
    for (const k of l.key === null ? KEYS : [l.key]) assert.deepEqual(l.key === null ? l.h.value[k] : l.h.value, book.rows.get(k)?.value, `${k}: the last row`)
  }
  const keys = [...new Set(links.map((l) => l.key))]
  assert.deepEqual(live().map((x) => x.sub.key?.[0] ?? null).sort(), (keys.includes(null) ? [null, null] : keys).sort(), 'one SUB a group under a whole, else one a partition (selection.1, .4)')
  while (links.length > 0) disconnect(links[0])
  s.tick(linger)
  s.pump()
  assert.deepEqual([live(), s.client.reads.held('orders'), s.client.waits()], [[], [], false], 'nothing is left')
}

test('a client\'s links and reads show the log\'s rows at their place, under random writes, late copies, cuts and callbacks that connect and disconnect (selection.3 to .5, positions.2)', async () => {
  for (let seed = 100; seed < 200; seed++) {
    await run(seed, 45).catch((e: unknown) => { throw new Error(`seed ${seed}: ${e instanceof Error ? e.stack : String(e)}`) })
  }
})

test('the same with a linger, a hold as a size, or both: selections taken back inside their linger, and by the rows they left (share.2, share.3)', async () => {
  for (let seed = 200; seed < 350; seed++) {
    const [hold, linger] = [['1MB', 0], [undefined, 300], ['1MB', 300]][seed % 3] as [string | undefined, number]
    await run(seed, 60, hold, linger).catch((e: unknown) => { throw new Error(`seed ${seed}: ${e instanceof Error ? e.stack : String(e)}`) })
  }
})
