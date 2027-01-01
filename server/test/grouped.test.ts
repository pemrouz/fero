// G5 (spec/GROUPED.md 4): a server's rows in groups, on a scripted line whose call 6 a small row
// store answers (rowstore.ts). The handle's `data` against a plain object of objects, seeded: the
// whole, a room, a row and a view of each, before and after each take. What a link's function gets,
// and what it costs. Then a handler's `get()` at a room: its rows, its waits, its refusals.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import type { Main } from '../main.ts'
import { lifeData } from '../backing.ts'
import { NOTICES } from '../items.ts'
import { aroundMain, take, type Script } from './stub.ts'
import { type Change, OUT, Rows } from './rowstore.ts'
import { brief, finish, open } from './runs.ts'
import { at, root, said, withRig } from './waits.ts'
import { Client } from '../../client/src/client.ts'
import { slotOfText } from '../../client/src/codec/slot.ts'
import { versionText } from '../../client/src/codec/version.ts'
import { draws } from '../../client/test/script.ts'

type Any = any
type Rooms = Map<string, Map<string, Any>>

/** `orders` open with its rows in groups, its `data`, and the row store that answers for it. */
const withData = (fn: (x: { line: Script, m: Main, rows: Rows, d: Any }) => Promise<void> | void): Promise<void> =>
  aroundMain({ data: lifeData(), client: (o) => new Client({ ...o, project: 'shop', lease: false }) }, async (line, m) => {
    const rows = new Rows()
    line.answer = (_res, q) => rows.answer(q)
    const h = await open(line, m, undefined, 0, 'grouped')
    await fn({ line, m, rows, d: h.data as Any })
  })

const reads = (line: Script): number => line.calls.filter((c) => c.call === 'read').length
/** An object of a map's rooms, each an object of its rows that pass `keep`; a room with none left out. */
const plain = (rooms: Rooms, keep: (v: Any) => boolean = () => true): Any => Object.fromEntries([...rooms].flatMap(([p, of]) => {
  const own = [...of].filter(([, v]) => keep(v))
  return own.length === 0 ? [] : [[p, Object.fromEntries(own)]]
}))
/** What a link's function was handed, copied out whole: its rooms, or its rows. */
const copy = (rows: Any): Any => JSON.parse(JSON.stringify(rows))

const PARTS = ['general', 'a', 'b1', '7', '__proto__x']
const KEYS = ['m1', 'm2', '7', 'general', 'z', 'constructor1']
const two = (v: Any): boolean => v.n % 2 === 0

test('seeded: a server\'s rows in groups, at every lens and in a view of each, are the rows its takes left, and each commit names the rows it changed by partition and key', async () => {
  assert.deepEqual([...new Set(PARTS.map((p) => slotOfText(p) >= 2048))].length, 2, 'rooms of both groups')
  let commits = 0
  for (let seed = 1; seed <= 60; seed++) {
    await withData(({ line, m, rows, d }) => {
      const n = draws(seed)
      const pick = (of: string[]): string => of[n(of.length)] as string
      const model: Rooms = new Map()
      const change = (): Change => {
        const [p, k] = [pick(PARTS), pick(KEYS)]
        const room = model.get(p) ?? new Map<string, Any>()
        if (n(4) === 0) {
          if (room.delete(k) && room.size === 0) model.delete(p)
          return [[p, k], OUT]
        }
        const v = { n: n(50), at: [p, k] }
        room.set(k, v)
        model.set(p, room)
        return [[p, k], v]
      }
      for (let i = 0; i < n(20); i++) {
        const [key, v] = change()
        if (v !== OUT) rows.put(key, v)
        else for (const place of rows.places.values()) if (JSON.stringify(place.key) === JSON.stringify(key)) place.there = false
      }
      const room = pick(PARTS)
      const key = pick(KEYS)
      /** Each link: what it was last handed, and the state its commits' changes give. */
      const links: { last: Any, want: () => Any, diff: Map<string, Any> }[] = []
      const link = (lens: Any, want: () => Any): void => {
        const l = { last: undefined as Any, want, diff: new Map<string, Any>() }
        lens.connect((v: Any, c: Any) => {
          l.last = v
          commits++
          for (const e of c.diff) {
            const name = `${e.partition}/${e.key}`
            if (e.op === 'remove') l.diff.delete(name)
            else l.diff.set(name, e.row)
          }
        })
        links.push(l)
      }
      link(d, () => plain(model))
      link(d.filter(two), () => plain(model, two))
      link(d.at(room), () => plain(model)[room] ?? {})
      link(d.at(room).filter(two), () => plain(model, two)[room] ?? {})
      const rowSets: Any[] = []
      d.at(room, key).connect((v: Any) => { rowSets.push(v) })
      const sum = d.sum('n')
      const check = (what: string): void => {
        assert.deepEqual(d.get(), plain(model), what)
        assert.deepEqual(d.at(room).get(), plain(model)[room], what)
        assert.deepEqual(d.at(room, key).get(), model.get(room)?.get(key), what)
        assert.equal(sum.get() ?? 0, [...model.values()].flatMap((r) => [...r.values()]).reduce((a, v) => a + v.n, 0), what)
        links.forEach((l, i) => {
          const want = l.want()
          assert.deepEqual(copy(l.last), want, `${what}, link ${i}`)
          const flat = i < 2 ? Object.entries(want).flatMap(([p, of]) => Object.entries(of as object).map(([k, v]) => [`${p}/${k}`, v])) : Object.entries(want).map(([k, v]) => [`${room}/${k}`, v])
          assert.deepEqual([...l.diff].sort(), flat.sort(), `${what}, link ${i}'s changes`)
        })
        assert.deepEqual(rowSets.at(-1), model.get(room)?.get(key), what)
      }
      check(`seed ${seed}, at first`)
      for (let step = 0; step < 6; step++) {
        const changes = Array.from({ length: 1 + n(5) }, change)
        const items = rows.items(changes, n(3) === 0 ? 'again' : 'listened')
        if (items.length === 0) continue
        line.takes.push(take(...items))
        m.turn()
        check(`seed ${seed}, take ${step}`)
      }
    })
  }
  assert.ok(commits > 1_000, `${commits} commits`)
})

test('a link on every row gives a room for each first key, one object a link, each row frozen; what it costs is what is read', async () => {
  await withData(async ({ line, m, rows, d }) => {
    for (const [p, k, v] of [['general', 'm1', { n: 1 }], ['general', 'm2', { n: 2 }], ['tea', 'm1', { n: 3 }]] as const) rows.put([p, k], v)
    const seen: Any[] = []
    d.connect((r: Any) => { seen.push(r) })
    line.calls.length = 0
    const all = seen[0]
    assert.equal(reads(line), 0, 'a function that reads no row has none made')
    assert.deepEqual(all.general.m1, { n: 1 })
    assert.ok(Object.isFrozen(all.general.m1))
    assert.equal(reads(line), 1, 'a room asked for is read once, in the store\'s two rows a call')
    assert.deepEqual([all.none, 'none' in all, 'tea' in all, all.general.m9, 'm2' in all.general], [undefined, false, true, undefined, true])
    await Promise.resolve()
    line.calls.length = 0
    assert.deepEqual(Object.keys(all), ['general', 'tea'])
    assert.deepEqual(Object.keys(all.general), ['m1', 'm2'])
    assert.equal(JSON.stringify(all), '{"general":{"m1":{"n":1},"m2":{"n":2}},"tea":{"m1":{"n":3}}}')
    assert.equal(all.none, undefined)
    assert.equal(reads(line), 2, 'one pass gave every room and every row')
    const kept = all.general
    line.takes.push(rows.take([[['general', 'm1'], { n: 9 }], [['tea', 'm1'], OUT]], 'listened'))
    m.turn()
    assert.equal(seen[1], all)
    assert.deepEqual([kept.m1, Object.keys(all)], [{ n: 9 }, ['general']], 'live, a room\'s object too')
    // A room's link: one read for one row.
    const room: Any[] = []
    d.at('general').connect((r: Any) => { room.push(r) })
    line.calls.length = 0
    assert.deepEqual(room[0].m2, { n: 2 })
    assert.equal(reads(line), 1)
    assert.deepEqual([copy(room[0]), room[0].m9, 'm1' in room[0]], [{ m1: { n: 9 }, m2: { n: 2 } }, undefined, true])
  })
})

test('a key of any length but two breaks the source: no row of it is read by a name that is not its own', async () => {
  for (const key of [['general'], ['general', 'm1', 'x'], ['general', 7]]) {
    await withData(({ rows, d }) => {
      rows.put(key, 1)
      assert.throws(() => d.get(), /not two text steps/)
    })
  }
  await withData(({ line, m, rows, d }) => {
    d.connect(() => {})
    line.takes.push(take(...rows.items([['general', 1]], 'listened')))
    assert.equal(rows.items([['general', 2]], 'listened')[0]?.[0], NOTICES)
    assert.throws(() => { m.turn() }, /not two text steps/)
  })
})

const ROOM = ((): string => { for (let k = 0; ; k++) if (slotOfText(`r${k}`) >= 2048) return `r${k}` })()
/** Another room of `ROOM`'s slot. */
const BESIDE = ((): string => { for (let k = 0; ; k++) if (`q${k}` !== ROOM && slotOfText(`q${k}`) === slotOfText(ROOM)) return `q${k}` })()

test('a handler\'s get() in groups: a row, a field of it, a room and every room, frozen; a room has no version, and with none of its rows there, no value', async () => {
  const got: unknown[] = []
  await withRig(async (ctx) => {
    got.push(await at(ctx, ROOM, 'm1').get(), await at(ctx, ROOM, 'm1', 'n').get(), await at(ctx, ROOM, 'm1').get({ version: true }))
    got.push(await at(ctx, ROOM).get(), await at(ctx, 'none').get(), await root(ctx).get())
    got.push(await said(at(ctx, ROOM).get({ version: true })), await said(at(ctx, ROOM, 'm1', 'tags', 'length').get()))
    const whole = await at(ctx, ROOM).get() as Any
    got.push([Object.isFrozen(whole), Object.isFrozen(whole.m1.tags)])
  }, async (x) => {
    x.rows.put([ROOM, 'm1'], { n: 1, tags: ['a'] })
    x.rows.put([ROOM, 'm2'], { n: 2 })
    x.rows.put(['tea', 'm1'], { n: 3 })
    await x.start()
    const room = { m1: { n: 1, tags: ['a'] }, m2: { n: 2 } }
    assert.deepEqual(got, [room.m1, 1, { value: room.m1, version: versionText(0, 1) }, room, undefined, { [ROOM]: room, tea: { m1: { n: 3 } } }, 'bad-arg refused', 'bad-path refused', [true, true]])
    assert.deepEqual(x.line.calls.flatMap((c) => (c.call === 'read' ? [c.q.form] : [])), ['key', 'key', 'key', 'pass', 'pass', 'pass', 'pass', 'key', 'pass'], 'a row is one read, and a room a pass of its own rows alone')
  }, 'grouped')
})

test('a handler\'s get() of a room waits for its own write there: its newest row says it, and a point where no row can', async () => {
  for (const what of ['set', 'removed', 'beside'] as const) {
    const got: unknown[] = []
    await withRig(async (ctx) => {
      const row = at(ctx, ROOM, 'm1')
      await (what === 'removed' ? row.remove() : row.set({ n: 2 }))
      got.push('told')
      got.push(await at(ctx, what === 'beside' ? BESIDE : ROOM).get())
    }, async (x) => {
      x.rows.put([ROOM, 'm1'], { n: 1 }) // seq 1
      x.rows.put([ROOM, 'm2'], { n: 5 }) // seq 2
      const [w] = await x.start()
      await x.done(w, 3)
      assert.deepEqual([got, x.points], [['told'], 1], `${what}: the copy may be behind`)
      await x.rowsCome([[ROOM, 'm1'], what === 'removed' ? OUT : { n: 2 }]) // seq 3
      if (what === 'set') return assert.deepEqual(got[1], { m1: { n: 2 }, m2: { n: 5 } })
      assert.equal(got.length, 1, `${what}: nothing the read sees says it`)
      await x.point(1)
      assert.deepEqual(got[1], what === 'removed' ? { m2: { n: 5 } } : undefined)
    }, 'grouped')
  }
})

test('get({ when }) on a room is tested after each change of a row of it, a remove too, and of no other room', async () => {
  const seen: unknown[] = []
  await withRig(async (ctx) => {
    return await at(ctx, ROOM).get({ when: (v: Any) => { seen.push(v === undefined ? v : Object.keys(v)); return v?.m3 !== undefined } })
  }, async (x) => {
    x.rows.put([ROOM, 'm1'], 1)
    x.rows.put([ROOM, 'm2'], 1)
    await x.start()
    await x.rowsCome([[BESIDE, 'm1'], 1])
    await x.rowsCome([[ROOM, 'm1'], OUT])
    await x.rowsCome([[BESIDE, 'm1'], 2])
    await x.rowsCome([[ROOM, 'm2'], OUT])
    await x.rowsCome([[ROOM, 'm3'], 1])
    assert.deepEqual(seen, [['m1', 'm2'], ['m2'], undefined, ['m3']])
    assert.deepEqual(finish(x.line, x.m).map(brief), [['ended', { m3: 1 }]])
  }, 'grouped')
})
