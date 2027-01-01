// What the words of `fero debug` say (debug/DESIGN.md 5, bar 1) of a run whose two servers share one
// folder: each thing an app asked is one entry, once, and ends as the app heard it end, whether it
// left lines in the log, one, or none.
import { after, test } from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { isDeepStrictEqual } from 'node:util'
import { readVersionText } from '../../client/src/codec/version.ts'
import { fero, op } from '../../server/index.ts'
import { draws } from '../../client/test/script.ts'
import { endAll, ownDir, port, until } from '../../server/test/real.ts'
import type { Change } from '../tries.ts'
import { Case } from '../calls.ts'
import { Copy } from '../disk.ts'
import { type Entry, Folders, NoTable, NotHere, type Story } from '../words.ts'

const scratch = fs.mkdtempSync(path.join(os.tmpdir(), 'fero-debug-words-'))
after(() => { endAll(); fs.rmSync(scratch, { recursive: true, force: true }) })

/** The servers of the first test's run, and their folder, which the others look at too, and all it listed. */
let hosts: readonly string[] = [], dir = '', entries: readonly Entry[] = []

const CODE = `import { fero, op } from ${JSON.stringify(path.join(import.meta.dirname, '..', '..', 'server', 'index.ts'))}
const [dir, host] = process.argv.slice(2)
const at = { server: true, project: 'debug-words', hosts: [host], me: 0, dir }
await fero('shop', { ...at, methods: {
  fill: { at: 'row', async run(n, ctx) { await ctx.at.set({ left: n, note: 'new' }) } },
  sell: { at: 'row', async run({ n }, ctx) {
    const { left } = await ctx.at.get()
    if (left < n) throw new Error('only ' + left + ' left')
    await ctx.at.left.set(left - n)
    return left - n
  } },
  both: { at: 'row', async run({ n }, ctx) { await ctx.at.one.set(n); await ctx.at.two.set(n); await ctx.at.one.set(-n) } },
  take: { at: 'row', async run({ n }, ctx) { await ctx.at.left.set(op.incr(-n, { min: 0 })) } },
  move: async ({ from, to, n }, ctx) => {
    await ctx.data[from].sell({ n })
    await ctx.data[to].fill(n)
    return 'moved'
  },
  async beside(n, ctx) { for (let i = 0; i < 20; i++) await ctx.data.t0.left.set(100 + i) },
} })
await fero('orders', { ...at, check: (next) => next === undefined || next.total >= 0 || 'a total under 0' })
await fero('rooms', { ...at, rows: 'grouped', methods: {
  book: { at: 'partition', async run({ id, who }, ctx) {
    if ((await ctx.at.get())[id] !== undefined) throw new Error('taken')
    ctx.at[id].set({ who })
  } },
  pair: { at: 'partition', async run({ n }, ctx) { await ctx.at.x1.set({ n }); await ctx.at.x2.set({ n: 2 * n }) } },
} })
console.log('up')
`
/** A file of the app's, its code with some of it changed. */
const fileOf = (name: string, ...changes: readonly (readonly [string, string])[]): string => {
  const file = path.join(scratch, name)
  fs.writeFileSync(file, changes.reduce((code, [from, to]) => { assert.ok(code.includes(from), from); return code.replace(from, to) }, CODE))
  return file
}
const SERVER = fileOf('server.ts')

type Any = any
const plain = (v: unknown): unknown => (v === undefined ? undefined : JSON.parse(JSON.stringify(v)))
/** How the app heard a thing end: what it was given, or the code and the reason. */
interface Heard { readonly returned?: unknown, readonly code?: string, readonly reason?: string | null }

test('each thing asked is one entry, and ends as the app heard it', { timeout: 120_000 }, async (t) => {
  hosts = [`127.0.0.1:${await port()}`, `127.0.0.1:${await port()}`]
  dir = ownDir(scratch)
  const servers = []
  for (const h of hosts) {
    const s = fero.spawn(SERVER, [dir, h])
    servers.push(s)
    await until('a server', () => s.out.includes('up'))
  }
  // The second follows the first, which holds the tables, and passes on what it is asked.
  const at = { project: 'debug-words', hosts: [hosts[1] as string] }
  const shop = await fero('shop', at) as Any, orders = await fero('orders', at) as Any, rooms = await fero('rooms', { ...at, rows: 'grouped' }) as Any
  const close = (): Promise<unknown> => Promise.all([shop.close(), orders.close(), rooms.close()])
  t.after(close)
  const watched: Entry[] = [], stop = new AbortController(), watch = new Folders([dir])
  const watching = (async () => { for await (const e of watch.watch({}, stop.signal)) watched.push(e) })()
  const draw = draws(7), heard = new Map<string, Heard>()
  const ask = async (id: string, p: Promise<unknown>, write: boolean): Promise<void> => {
    try {
      const v = await p
      heard.set(id, write ? {} : { returned: plain(v) })
    } catch (e) {
      const { code, reason } = e as { code: string, reason?: string }
      heard.set(id, { code, reason: reason ?? null })
    }
  }
  const began = Date.now()
  await Promise.all([0, 1, 2].map((i) => ask(`fill ${i}`, shop.data[`t${i}`].fill(40 + i), false)))
  await orders.data.o1.set({ total: 1 })
  const stale = (await orders.data.o1.get({ version: true })).version
  for (let i = 0; i < 40; i++) {
    const n = 1 + i / 1000
    await Promise.all([
      ask(`sell ${n}`, shop.data[`t${draw(3)}`].sell({ n }), false),
      ask(`sell ${n + 90}`, shop.data[`t${draw(3)}`].sell({ n: n + 90 }), false),
      ask(`set ${i}`, orders.data[`o${draw(3)}`].set({ total: draw(3) === 0 ? -1 - i : i, i }), true),
      ask(`add ${n}`, orders.data.o1.total.set(op.incr(n)), true),
      ask(`cap ${n}`, orders.data.o1.total.set(op.incr(n, { max: 30 })), true),
      ask(`if ${i}`, orders.data.o1.set({ total: i, if: i }, { if: { version: stale } }), true),
      ask(`book ${i}`, rooms.data[`r${draw(2)}`].book({ id: `b${draw(9)}`, who: i }), false),
      ask(`move ${n}`, shop.data.move({ from: `t${draw(3)}`, to: `m${i}`, n }), false),
      ask(`both ${n}`, shop.data[`t${draw(3)}`].both({ n }), false),
      ask(`take ${n * 9}`, shop.data[`t${draw(3)}`].take({ n: n * 9 }), false),
      ask(`add ${n + 5000}`, orders.data.none.total.set(op.incr(n + 5000)), true),
      ask(`plain ${i}`, shop.data.t1.set({ plain: i }), true),
      ...(i % 8 === 0 ? [ask(`move ${n + 700}`, shop.data.move({ from: `t${draw(3)}`, to: `m${i}`, n: n + 700 }), false)] : []),
    ])
  }
  // A method on the whole table is not alone, so what it writes makes the others run again.
  for (let round = 0; round < 5; round++) await Promise.all([0, 1, 2, 3, 4, 5, 6, 7, 8, 9].map((i) => ask(`sell ${2 + (round * 10 + i) / 1000}`, shop.data.t0.sell({ n: 2 + (round * 10 + i) / 1000 }), false))
    .concat(ask(`beside ${round}`, shop.data.beside({ n: round }), false)))
  await orders.data.brief.set({ total: 0 }, { ttl: 1 })
  await orders.data.o1.remove()
  await ask('pair 2', rooms.data.r0.pair({ n: 2 }), false)
  await close()

  const look = new Folders([dir])
  await until('every end', () => {
    look.more()
    entries = look.list().entries
    return entries.every((e) => e.end !== null) && ['o1', 'brief'].every((r) => entries.some((e) => e.row[0] === r && e.changes.some((c) => c.type === 'remove')))
  }, 10_000)
  const idOf = (e: Entry): string | null => {
    if (e.by === 'method') return null
    const arg = e.call?.arg as Any, value = e.changes[0]?.value as Any
    if (e.call !== null) return e.call.method === 'fill' ? `fill ${arg - 40}` : e.call.method === 'book' ? `book ${arg.who}` : `${e.call.method} ${arg.n}`
    return e.op !== null ? `${e.op.max === null ? 'add' : 'cap'} ${e.op.value}` : value?.plain !== undefined ? `plain ${value.plain}` : value?.if !== undefined ? `if ${value.if}` : value?.i !== undefined ? `set ${value.i}` : null
  }
  const met: Record<string, number> = {}
  const found = new Set<string>()
  for (const e of entries) {
    const id = idOf(e)
    if (id === null) continue
    assert.ok(!found.has(id), `${id} once`)
    found.add(id)
    const h = heard.get(id)
    assert.ok(h !== undefined, `${id} was asked`)
    met[e.end === 'refused' ? e.code! : e.end!] = (met[e.end === 'refused' ? e.code! : e.end!] ?? 0) + 1
    assert.notEqual(e.end, 'gone', `${id}: ${JSON.stringify([h, e])}`)
    assert.equal(e.code ?? undefined, h.code, id)
    if (e.call !== null) assert.deepEqual(plain(e.returned), h.returned, id)
    if (e.code !== null && e.code !== 'absent-row') assert.equal(e.reason, h.reason, id)
    assert.equal(e.by, 'client')
    assert.ok(e.time >= began - 100 && e.time <= Date.now())
    assert.equal(e.version === null, e.end !== 'done' || e.changes.length === 0, `${id}: a version where it changed something`)
  }
  assert.deepEqual([...heard.keys()].filter((k) => !found.has(k)), [], 'nothing asked is missing')
  for (const k of ['done', 'threw', 'rule', 'conflict', 'absent-row', 'methods-only']) assert.ok((met[k] ?? 0) > 5, `${k}: ${JSON.stringify(met)}`)
  // Who watched saw each of them once, as it ended.
  await until('the last of them', () => watched.length >= entries.length, 10_000)
  stop.abort()
  await watching
  watch.close()
  const byName = (all: readonly Entry[]): Entry[] => [...all].sort((a, b) => (a.at < b.at ? -1 : 1))
  assert.deepEqual(byName(watched), byName(entries))
  const gone = entries.filter((e) => e.row[0] === 'brief')
  assert.deepEqual(gone.map((e) => [e.by, e.end, e.reason]), [['client', 'done', null], ['fero', 'done', 'ttl']])
  for (const s of servers) s.child.kill('SIGTERM')
  await Promise.all(servers.map((s) => s.exited))
  look.close()
})

/** A change's place among its row's. */
const seqOf = (c: Change): number => readVersionText(c.version!).seq

test('the row at an entry is what the changes up to it make of it, and each field names the one that gave it its value', () => {
  const look = new Folders([dir]), rows = new Map<string, { at: string, change: Change, table: string }[]>()
  for (const e of entries) for (const change of e.version === null ? [] : e.changes) {
    const key = `${e.table} ${change.row.join('/')}`
    rows.set(key, [...rows.get(key) ?? [], { at: e.at, change, table: e.table }])
  }
  let some = 0
  for (const all of rows.values()) {
    let value: Any, found: Any, fields: Record<string, string> = {}
    all.sort((a, b) => seqOf(a.change) - seqOf(b.change))
    for (const [i, { at, change: c }] of all.entries()) {
      // `before` is the row as its entry found it, however often that changed it.
      const again = all[i - 1]?.at === at, before = again ? found : value, was = fields
      found = before
      value = c.type === 'remove' ? undefined : c.path.length === 0 ? c.value : { ...value, [c.path[0]!]: c.value }
      fields = Object.fromEntries(Object.keys(value ?? {}).map((f) => [f, before !== undefined && f in before && isDeepStrictEqual(before[f], value[f]) ? was[f]! : at]))
      if (all[i + 1]?.at === at || !again && i % 7 !== 0 && i < all.length - 2) continue
      const r = look.row(at, c.row)
      assert.deepEqual([plain(r.value), plain(r.before), r.fields, r.version], [plain(value), plain(before), fields, value === undefined ? null : c.version], at)
      some++
    }
  }
  assert.ok(some > 50, `${some}`)
  const { at } = entries.find((e) => e.call?.method === 'pair')!
  assert.deepEqual([look.row(at), look.row(at, ['r0', 'x1'])].map((r) => [r.row, r.value]), [[['r0', 'x2'], { n: 4 }], [['r0', 'x1'], { n: 2 }]], 'the last row it changed, or the one asked for')
  assert.throws(() => look.row(at, ['r0', 'x3']), NotHere)
  look.close()
})

test('a story: who asked, through which server, each try and what made it run again, and where it was logged', () => {
  const look = new Folders([dir])
  const met = { again: 0, made: 0, other: 0 }
  for (const e of entries) {
    const { entry, steps } = look.show(e.at), what = steps.map((s) => s.what)
    assert.deepEqual(entry, e)
    if (e.by !== 'fero') assert.equal(what[0], 'asked', e.at)
    assert.deepEqual(steps.filter((s) => s.what === 'logged').map((s) => s.server), e.at.includes('/-/') ? [] : [e.by === 'fero' ? null : hosts[0]], `${e.at}: the first server holds every table`)
    // A method on the whole table runs where it was asked.
    for (const s of steps) if (s.server !== hosts[0] && e.by !== 'fero') { assert.ok(s.server === hosts[1] && ['asked', 'passed on', 'told', ...(e.row.length === 0 ? ['made', 'ended'] : [])].includes(s.what), `${e.at}: ${s.what} at the other`); met.other++ }
    if (e.call === null) continue
    const tries = steps.filter((s) => s.what === 'try')
    if (e.row.length > 0) {
      const last = tries.at(-1)!
      assert.equal(last.end, e.end === 'done' ? 'stands' : 'refused')
      assert.deepEqual([last.code, last.reason], [e.code, e.reason])
      if (e.end === 'done') assert.deepEqual(last.changes.map((c, i) => [c.row, c.path, c.op === null ? c.value : e.changes[i]?.value]), e.changes.map((c) => [c.row, c.path, c.value]), 'the last try is the one that was kept')
    } else {
      const made = steps.filter((s) => s.what === 'made'), mine = entries.filter((x) => x.within === e.at)
// Two rows' entries stand by two threads' clocks, so here in no order.
      const said = (x: { row: readonly unknown[], code: string | null, reason: string | null, call: { method: string | null } | null }, version: string | null): string => JSON.stringify([x.row, x.code, x.reason, x.call === null ? version : x.call.method])
      assert.deepEqual(made.map((m) => said(m, m.changes[0]?.version ?? null)).sort(), mine.map((x) => said(x, x.version)).sort(), 'what it asked, as it was told')
      met.made += made.length
    }
    for (const t of tries.slice(0, -1)) {
      assert.equal(t.end, 'clash')
      for (const at of t.moved) {
        const by = entries.find((x) => x.at === at)!
        assert.equal(by.within !== null || by.call !== null, true)
        assert.ok(by.changes.some((c) => c.row[0] === e.row[0] && seqOf(c) > readVersionText(t.reads[0]!.version!).seq))
      }
      if (t.moved.length > 0) met.again++
    }
  }
  assert.ok(met.again > 0 && met.made > 50 && met.other > 0, JSON.stringify(met))
  look.close()
})

test('part of the list: the newest, a row\'s own, and those with some words in them', () => {
  const look = new Folders([dir]), of = (w: Parameters<Folders['list']>[0]): readonly string[] => look.list(w).entries.map((e) => e.at)
  const all = entries.map((e) => e.at)
  for (const last of [1, 7, 60, 10_000]) assert.deepEqual(of({ last }), all.slice(-last))
  const on = (row: readonly string[]): readonly Entry[] => entries.filter((e) => [e.row, ...e.changes.map((c) => c.row)].some((r) => row.every((s, i) => r[i] === s)))
  for (const row of [['o1'], ['t0'], ['r0'], ['r1', 'b3']]) {
    assert.deepEqual(of({ row }), on(row).map((e) => e.at), `${row}`)
    assert.deepEqual(of({ row, last: 5 }), on(row).slice(-5).map((e) => e.at), `the last of ${row}`)
  }
  assert.deepEqual(of({ words: ['sell', 'refused', 'threw'] }), entries.filter((e) => e.call?.method === 'sell' && e.end === 'refused').map((e) => e.at))
  assert.deepEqual(of({ words: ['move', 'refused', 'threw'], last: 2 }), entries.filter((e) => e.call?.method === 'move' && e.end === 'refused').slice(-2).map((e) => e.at))
  assert.deepEqual(of({ table: 'rooms' }), entries.filter((e) => e.table === 'rooms').map((e) => e.at))
  assert.throws(() => look.list({ table: 'order' }), (e: unknown) => e instanceof NoTable && e.tables.join() === 'orders,rooms,shop')
  assert.throws(() => look.show('orders/0/99999.0'), /in none of these folders/)
  look.close()
})

/** Some of `all`, spread over it. */
const some = <T>(all: readonly T[], n: number): T[] => { assert.ok(all.length >= n); return all.filter((_, i) => i % Math.ceil(all.length / n) === 0) }

test('a call that has ended is under way until its line is there, and that of what it changed', (t) => {
  const last = Object.getOwnPropertyDescriptor(Copy.prototype, 'last')!.get!
  t.mock.timers.enable({ apis: ['Date'], now: 0 })
  for (const [end, by] of [['done', 'client'], ['refused', 'client'], ['refused', 'method']] as const) {
    const e = entries.findLast((e) => e.call?.method === 'sell' && e.end === end && e.by === by)!, many = e.changes.length
    const [, group, index] = /\/(\d+)\/(\d+)\.\d+$/.exec(e.at)!.map(Number)
    // With no line of it yet, and with the one alone that says it was taken, which is all that a refused one leaves.
    for (const [to, soon] of [[index! - 1, null], [index!, many === 0 ? end : null]] as const) {
      const copy = t.mock.getter(Copy.prototype, 'last', function (this: Copy) { return Math.min(last.call(this), this.table === e.table && this.group === group ? to : Infinity) })
      const look = new Folders([dir]), at = (ms: number): unknown => {
        t.mock.timers.setTime(e.time + ms)
        look.more()
        return look.list({ table: 'shop' }).entries.filter((x) => Math.abs(x.time - e.time) < 50 && x.by === by && isDeepStrictEqual(x.call, e.call)).map((x) => [x.end, x.changes.length])
      }
      assert.deepEqual([at(3000), at(11_000)], [[[soon, 0]], [[end, 0]]], `${end} ${by}`)
      copy.mock.restore()
      assert.deepEqual(at(3000), [[end, many]])
      look.close()
    }
  }
})

test('a call run again does what it did, and with changed code what that would have done then', { timeout: 120_000 }, async () => {
  const look = new Folders([dir]), calls = entries.filter((e) => e.call !== null)
  const of = (method: string, end: string): Entry[] => calls.filter((e) => e.call?.method === method && e.end === end)
  const did = (e: Entry): unknown => plain([e.changes.map((c) => ({ ...c, version: null })), e.code, e.reason, e.returned])
  for (const [method, end] of [['sell', 'done'], ['sell', 'refused'], ['book', 'done'], ['book', 'refused'], ['move', 'done'], ['move', 'refused'], ['beside', 'done']] as const) {
    await Promise.all(some(of(method, end), 2).map(async (e) => {
      const { then, ...ran } = await look.run(e.at, SERVER)
      assert.deepEqual(ran, { same: true, differs: null, now: null, repeats: true, reached: [], threw: null, lacks: [], printed: '' }, e.at)
      assert.deepEqual(plain([then.changes, then.code, then.reason, then.returned]), did(e), e.at)
      assert.deepEqual(then.made.length, entries.filter((x) => x.within === e.at).length)
    }))
  }
  // One that now takes two more: each sale leaves two less, and the one that had too little is refused as it was.
  const more = fileOf('more.ts', ['ctx.at.left.set(left - n)', "console.log('takes', n + 2)\n    ctx.at.left.set(left - n - 2)"])
  await Promise.all(some(of('sell', 'done'), 3).map(async (e) => {
    const { same, now, printed } = await look.run(e.at, more)
    assert.deepEqual([same, now?.changes.map((c) => c.value), now?.returned, printed], [false, e.changes.map((c) => c.value as number - 2), e.returned, `takes ${(e.call?.arg as Any).n + 2}\n`])
  }))
  const [no] = of('sell', 'refused') as [Entry]
  assert.equal((await look.run(no.at, more)).same, true)
  // One that reads a row it did not then is given it as it was when the call came, and told of one that was not there.
  const reads = fileOf('reads.ts', ["    return 'moved'", "    return [await ctx.data.t1.get(), await ctx.data.none.get()]"])
  for (const e of some(of('move', 'done').filter((e) => (e.call?.arg as Any).from !== 't1'), 2)) {
    const { now, lacks } = await look.run(e.at, reads)
    const was = entries.filter((x) => x.row[0] === 't1' && x.changes.length > 0).filter((x) => look.show(x.at).steps.some((s) => s.what === 'logged' && s.time! <= e.time)).at(-1)
    assert.deepEqual([plain(now?.returned), lacks], [[plain(look.row(was!.at).value), null], []])
  }
  // One that wrote in a row it did not read is given the row, and its op comes to what it came to.
  const wrote = fileOf('wrote.ts', ['{ await ctx.at.left.set(op.incr(-n, { min: 0 })) }', '{ ctx.at.by.set(1); await ctx.at.left.set(op.incr(-n, { min: 0 })); return ctx.at.get() }'])
  for (const e of some(of('take', 'done'), 2)) {
    const { now, lacks } = await look.run(e.at, wrote)
    assert.deepEqual([plain(now?.returned), lacks], [{ ...look.row(e.at).value as object, by: 1 }, []])
  }
  const write = entries.find((e) => e.call === null)!
  await assert.rejects(look.run(write.at, SERVER), /is a write: only a call runs again/)
  await assert.rejects(look.run(no.at, fileOf('none.ts', ["await fero('shop'", "await fero('shops'"])), /opens no server of shop; it opened shops, orders, rooms/)
  look.close()
})

test('a call kept as a file tells its own story, and runs again with no folder', { timeout: 120_000 }, async () => {
  const look = new Folders([dir])
  const find = (method: string, end: string): Entry => entries.findLast((e) => e.call?.method === method && e.end === end)!
  for (const e of [find('sell', 'refused'), find('book', 'done'), find('move', 'refused')]) {
    const { text, values, ...kept } = await look.save(e.at, SERVER)
    assert.deepEqual(kept, { same: true, differs: null, reached: [], threw: null })
    if (e.row.length > 0) assert.deepEqual(values['row']?.[0], e.row[0])
    const one = new Case(text), { entries: [entry], recorded } = one.list()
    assert.deepEqual([entry?.call, entry?.end, entry?.code, entry?.reason, plain(entry?.returned), recorded], [e.call, e.end, e.code, e.reason, plain(e.returned), null])
    const steps = (s: Story): unknown => plain(s.steps.filter((x) => x.what === 'try' || x.what === 'made').map((x) => ({ ...x, server: null, moved: [] })))
    assert.deepEqual(steps(one.show(entry!.at)), steps(look.show(e.at)))
    assert.equal((await one.run(entry!.at, SERVER)).same, true)
    assert.equal((await one.save(entry!.at, SERVER)).text, text, 'kept again, it is the same file')
  }
  // Mended, and then kept: the file holds the call as it was, and the code it is run with takes it another way.
  const mended = fileOf('mended.ts', ['if (left < n)', 'if (left < n && n < 90)']), no = entries.findLast((e) => e.call?.method === 'sell' && (e.call.arg as Any).n > 90 && e.reason!.length > 20)!
  const { text, same } = await look.save(no.at, mended, ['left'])
  assert.equal(same, null)
  assert.ok(!text.includes(String(no.reason!.match(/only (\S+) left/)![1])), 'the row\'s count is hidden')
  const one = new Case(text), [entry] = one.list().entries
  assert.equal((await one.run(entry!.at, SERVER)).same, true)
  assert.equal((await one.run(entry!.at, mended)).now?.code, null)
  const moved = find('move', 'done').at
  await assert.rejects(look.save(moved, fileOf('other.ts', ["    return 'moved'", "    return await ctx.data.t1.get()"])), /what one on the whole table read is known only from the code it ran with/)
  look.close()
})
