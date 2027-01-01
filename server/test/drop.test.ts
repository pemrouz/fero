// A table's removal on a server (spec/DROP.md 3): what its main thread does with kind 17 and with
// its own app's `fero.drop()`, on a scripted line; then the whole of it on a real server over the
// addon. The client's half is client/test/drop.test.ts.
import { after, test } from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { drop, fero, type ServerOpened } from '../open.ts'
import { fero as live, type Served } from '../index.ts'
import { Main } from '../main.ts'
import { ANSWERS, CALL, DROPPED, OPENED, WAITS } from '../items.ts'
import { settingsNow } from '../shell.ts'
import type { FeroError } from '../../client/src/error.ts'
import { STREAM } from '../../client/src/codec/answer.ts'
import { DONE, RETRY } from '../../client/src/codec/code.ts'
import { Writer } from '../../client/src/codec/num.ts'
import { id16, layout, spanned } from '../../client/test/script.ts'
import type { DropAsk } from '../../client/test/server-half.ts'
import { type Call, type Script, answer, answerItem, aroundMain, callItem, opened, settle, take, waits } from './stub.ts'
import { endAll, ownDir, port, until } from './real.ts'

/** Kind 17's body: call 8's number of a table that was removed. */
const gone = (number: number): Uint8Array => { const w = new Writer(8); w.varint(number); return w.copy() }

const ShortClient = spanned(1_500)
/** What a test on the scripted line has: the line, the main thread, the lines the server said, and its time. */
interface Rig { line: Script, m: Main, said: string[], clock: { now: number }, turn: (...items: [number, Uint8Array][]) => Promise<void> }
const withMain = (fn: (r: Rig) => Promise<void>): Promise<void> => {
  const said: string[] = [], clock = { now: 1_000 }
  return aroundMain({ now: () => clock.now, say: (l) => { said.push(l) }, client: (o) => new ShortClient({ ...o, project: 'shop', lineWait: 50, lease: false }) }, (line, m) => {
    // One step: its takes, what app code does on them, its end.
    const turn = async (...items: [number, Uint8Array][]): Promise<void> => {
      if (items.length > 0) line.takes.push(take(...items))
      m.begin()
      m.turn()
      await settle()
      m.finish()
      await settle()
    }
    return fn({ line, m, said, clock, turn })
  })
}
const opens = (line: Script): string[] => line.calls.filter((c: Call) => c.call === 'open' || c.call === 'close')
  .map((c) => c.call === 'open' ? `open ${c.name}` : c.call === 'close' ? `close ${c.res}${c.dropped ? ' dropped' : ''}` : '')
/** How `p` ended: `done`, or its error's code, outcome and hint. */
const ended = (p: PromiseLike<unknown>): Promise<string> => Promise.resolve(p).then(() => 'done', (e: FeroError) => `${e.code} ${e.outcome}: ${e.hint}`)
const AGAIN = (name: string): string => `The table was removed by fero.drop(), and its rows with it. Open ${name} again for a new, empty one.`
/** The life's client asked what the resource is, by a hint or for a removal: the line answers the last of each, or the one at `at`, that it is the table of id `id`. */
const taught = (line: Script, id = 0x5e, at = -1): [number, Uint8Array][] => [
  line.own().filter((o) => o.ask.kind === 'hint').at(at), line.drops().filter((d) => d.ask.check !== null).at(at),
].filter((o) => o !== undefined).map((o) => [ANSWERS, answerItem(0, answer(o.ask.ask, DONE, { check: { ...layout(), resource: id16(id) } }))])
/** The asks that remove a table, by its id. */
const asked = (line: Script): DropAsk[] => line.drops().filter((d) => d.ask.check === null)

test('a table that another process removed closes here once, by the code that frees its files: every handle is over, and says why', () => withMain(async ({ line, said, turn }) => {
  const a = fero('orders', { server: true }), b = fero('orders', { server: true })
  await turn([OPENED, opened(1)])
  const [x, y] = [await a, await b] as [ServerOpened, ServerOpened]
  const flight = ended(x.set(['k'], 1))
  await turn()
  await turn([DROPPED, gone(1)])
  assert.deepEqual(opens(line), ['open orders', 'close 1 dropped'])
  assert.match(await flight, /^closed (refused|unknown): The table was removed/)
  for (const h of [x, y]) {
    assert.equal(await ended(h.set(['k'], 2)), `closed refused: ${AGAIN('orders')}`)
    assert.throws(() => h.data, (e: FeroError) => e.code === 'closed' && e.hint === AGAIN('orders'))
    assert.deepEqual([await h.close(), await h.close()], [true, false])
    assert.equal(await ended(h.set(['k'], 2)).then((s) => s.startsWith('closed refused: The table')), false, 'a closed handle says so, as any does')
  }
  assert.equal(opens(line).length, 2, 'their close() closes nothing more')
  assert.deepEqual(said, ['orders was removed by fero.drop(), and is closed here.'])
}))

test('its name is free: an open after it may say other rows, and is a table of its own, which an old handle\'s close() leaves open', () => withMain(async ({ line, turn }) => {
  const a = fero('orders', { server: true })
  await turn([OPENED, opened(1)])
  const x = await a as ServerOpened
  await turn([DROPPED, gone(1)])
  const b = fero('orders', { server: true, rows: false })
  await turn([OPENED, opened(2, STREAM)])
  const y = await b as ServerOpened
  assert.equal(await x.close(), true)
  assert.deepEqual(opens(line), ['open orders', 'close 1 dropped', 'open orders'])
  // A plain close leaves the name as its first open here said it (server/DESIGN.md 2.10 check 8).
  await y.close()
  assert.match(await ended(fero('orders', { server: true })), /^config/)
}))

test('an open that still waits goes on to the new table of its name, and hears nothing of the one removed', () => withMain(async ({ line, m, said, turn }) => {
  const a = fero('orders', { server: true })
  await turn([WAITS, waits(1, 500)])
  await turn([DROPPED, gone(1)])
  assert.deepEqual(opens(line), ['open orders', 'close 1 dropped', 'open orders'])
  assert.deepEqual([said.length, m.holders()], [1, []], 'it was told that it waits, and no more')
  await turn([OPENED, opened(2)])
  const x = await a as ServerOpened
  assert.equal(x.name, 'orders')
  await x.close()
  assert.equal(opens(line).at(-1), 'close 2')
}))

test('a table removed as it opens here may still be said to be open: the open that went on is for the next one', () => withMain(async ({ line, turn }) => {
  const a = fero('orders', { server: true, methods: { one: () => 1 } })
  await turn([DROPPED, gone(1)])
  await turn([OPENED, opened(1)], [CALL, callItem(9, 3, 'one', null, [], [])])
  assert.deepEqual(opens(line), ['open orders', 'close 1 dropped', 'open orders'])
  let open = false
  void a.then(() => { open = true })
  await turn()
  assert.equal(open, false, 'the removed table opened it')
  await turn([OPENED, opened(2)])
  assert.equal((await a as ServerOpened).name, 'orders')
}))

test('the line of a table closed here already is passed over', () => withMain(async ({ line, turn }) => {
  const a = fero('orders', { server: true })
  await turn([OPENED, opened(1)])
  await (await a as ServerOpened).close()
  await turn([DROPPED, gone(1)])
  assert.deepEqual(opens(line), ['open orders', 'close 1'])
}))

test('this process\'s own drop asks through the life\'s client, and resolves once the table has closed here, whichever is told first; an open beside it waits for it', () => withMain(async ({ line, said, turn }) => {
  for (const [first, n] of [['the answer', 1], ['the last line', 3]] as const) {
    const a = fero('orders', { server: true })
    await turn([OPENED, opened(n)])
    await a
    let over = ''
    const p = ended(drop('orders')).then((e) => { over = e })
    await turn()
    await turn(...taught(line, 0x50 + n))
    const ask = asked(line).at(-1)!.ask.ask
    const beside = fero('orders', { server: true })
    beside.catch(() => {})
    const done: [number, Uint8Array] = [ANSWERS, answerItem(0, answer(ask, DONE))], last: [number, Uint8Array] = [DROPPED, gone(n)]
    await turn(first === 'the answer' ? done : last)
    assert.equal(over, first === 'the answer' ? '' : 'done', first)
    await turn(first === 'the answer' ? last : done)
    await p
    assert.equal(over, 'done', first)
    assert.deepEqual(opens(line).slice(-3), ['open orders', `close ${n} dropped`, 'open orders'], `${first}: the open beside it came after`)
    await turn([OPENED, opened(n + 1)])
    await (await beside as ServerOpened).close()
  }
  assert.deepEqual(said, [], 'whoever removes it is not told that it was')
}))

test('a table not open here is opened to be removed, whatever rows it holds, and closed with it; or at a removal that is refused', () => withMain(async ({ line, clock, turn }) => {
  const p = ended(drop('log'))
  await turn([OPENED, opened(1, STREAM)])
  await turn(...taught(line))
  await turn([ANSWERS, answerItem(0, answer(asked(line)[0]!.ask.ask, DONE))], [DROPPED, gone(1)])
  assert.equal(await p, 'done')
  assert.deepEqual(opens(line), ['open log', 'close 1 dropped'])
  const q = ended(drop('bills', { timeout: 300 }))
  await turn([OPENED, opened(2)])
  await turn(...taught(line, 0x5f))
  await turn([ANSWERS, answerItem(0, answer(asked(line)[1]!.ask.ask, RETRY, { retryAfter: 10 }))])
  clock.now += 400
  await turn()
  assert.match(await q, /^timeout unknown/)
  assert.deepEqual(opens(line).slice(2), ['open bills', 'close 2'])
}))

test('a removal asked here whose table goes before it knew its id goes on to the next table of the name', () => withMain(async ({ line, turn }) => {
  const a = fero('orders', { server: true })
  await turn([OPENED, opened(1)])
  await a
  let over = ''
  const p = ended(drop('orders')).then((e) => { over = e })
  await turn()
  await turn([DROPPED, gone(1)])
  assert.deepEqual([over, opens(line)], ['', ['open orders', 'close 1 dropped', 'open orders']], 'another removal took that one')
  await turn([OPENED, opened(2)])
  await turn(...taught(line, 0x5f))
  await turn([ANSWERS, answerItem(0, answer(asked(line).at(-1)!.ask.ask, DONE))], [DROPPED, gone(2)])
  await p
  assert.deepEqual([over, opens(line).slice(3)], ['done', ['close 2 dropped']])
}))

test('a table whose last handle closes while its removal goes on closes at the removal\'s end, or at its refusal', () => withMain(async ({ line, clock, turn }) => {
  for (const [n, goes] of [[1, true], [2, false]] as const) {
    const a = fero('orders', { server: true })
    await turn([OPENED, opened(n)])
    const x = await a as ServerOpened
    const p = ended(drop('orders', { timeout: '5s' }))
    await turn()
    await turn(...taught(line, 0x5d + n))
    assert.equal(await x.close(), true)
    assert.equal(opens(line).at(-1), 'open orders', 'the removal lost its table')
    if (goes) await turn([ANSWERS, answerItem(0, answer(asked(line).at(-1)!.ask.ask, DONE))], [DROPPED, gone(n)])
    else {
      clock.now += 6_000
      await turn()
    }
    assert.match(await p, goes ? /^done$/ : /^timeout unknown/)
    assert.equal(opens(line).at(-1), goes ? `close ${n} dropped` : `close ${n}`)
  }
}))

test('an open waits for each removal of its table here, whichever was asked last', () => withMain(async ({ line, m, clock, turn }) => {
  const a = fero('orders', { server: true })
  await turn([OPENED, opened(1)])
  const x = await a as ServerOpened
  const p = ended(drop('orders', { timeout: '20s' })), q = ended(drop('orders', { timeout: '5s' }))
  await turn()
  await turn(...taught(line), ...taught(line, 0x5e, 0))
  clock.now += 6_000
  await turn()
  assert.match(await q, /^timeout unknown/)
  // An open that went on as the last one ended would ask again for ever, and hold the thread.
  let over = false
  void ended(m.dropping('orders')!).then(() => { over = true })
  await settle()
  assert.equal(over, false, 'the open waits for no removal that is under way')
  const b = fero('orders', { server: true })
  await turn([ANSWERS, answerItem(0, answer(asked(line)[0]!.ask.ask, DONE))], [DROPPED, gone(1)])
  assert.equal(await p, 'done')
  assert.deepEqual(opens(line).slice(-2), ['close 1 dropped', 'open orders'])
  await turn([OPENED, opened(2)])
  assert.deepEqual([await x.close(), opens(line).length], [true, 3])
  assert.equal(await (await b as ServerOpened).close(), true)
  assert.equal(opens(line).at(-1), 'close 2')
}))

test('a call to a table that is open here for its removal alone starts nothing: this server has no methods for it', () => withMain(async ({ line, turn }) => {
  const p = ended(drop('orders'))
  await turn([OPENED, opened(1)])
  await turn([CALL, callItem(1, 7, 'add', 1, [], [], 'orders')])
  await turn(...taught(line))
  await turn([ANSWERS, answerItem(0, answer(asked(line)[0]!.ask.ask, DONE))], [DROPPED, gone(1)])
  assert.equal(await p, 'done')
  assert.deepEqual(line.calls.flatMap((c) => (c.call === 'handIn' ? c.ends : [])), [])
}))

test('a name or an option that is wrong is refused before the line hears of it', () => withMain(async ({ line }) => {
  assert.match(await ended(drop('#sessions')), /^bad-name/)
  assert.match(await ended(drop('orders', { server: true })), /^config/)
  assert.match(await ended(drop('orders', { timeout: 'soon' })), /^bad-arg/)
  assert.equal(line.calls.length, 0)
}))

const scratch = fs.mkdtempSync(path.join(os.tmpdir(), 'fero-drop-'))
after(() => {
  endAll()
  fs.rmSync(scratch, { recursive: true, force: true })
})
/** What is under `dir`, or nothing once it has gone. */
const under = (dir: string): string[] => { try { return fs.readdirSync(dir, { recursive: true }).map(String).sort() } catch { return [] } }

for (const threads of ['one', 'group']) {
  test(`a real server, groups on ${threads === 'one' ? 'one thread' : 'a thread each'}: a table is removed for everyone who has it open, its files go, its name is a new table, and the last one's removal ends the server`, { timeout: 60_000 }, async (t) => {
    process.env['FERO_PINS_THREADS'] = threads
    t.after(() => { endAll(); delete process.env['FERO_PINS_THREADS'] })
    const said = t.mock.method(console, 'error', () => {})
    const host = `127.0.0.1:${await port()}`, dir = ownDir(scratch), data = path.join(dir, 'data')
    const at = { project: 'drop-test', hosts: [host] }
    const keep = await live('keep', { ...at, server: true, me: 0, dir }) as Served
    const mine = await live('orders', { server: true }) as Served
    await Promise.all(Array.from({ length: 20 }, (_, i) => mine.set([`r${i}`], { n: i })))
    const theirs = await live('orders', { ...at, server: false })
    let seen = 0
    const loop = ended((async () => { for await (const _ of theirs.data.changes({ from: 'earliest' })) seen++ })())
    await until('the loop read the rows', () => seen >= 20)
    assert.ok(under(data).some((f) => f.startsWith(`orders${path.sep}1${path.sep}`)))

    await live.drop('orders')
    assert.equal(await ended(mine.set(['r0'], 1)), `closed refused: ${AGAIN('orders')}`)
    assert.equal(await loop, `closed refused: ${AGAIN('orders')}`)
    assert.match(await ended(theirs.data['r0'].set(1)), /^closed refused: The table was removed/)
    await until('its files went', () => under(data).filter((f) => /orders/.test(f) && !f.startsWith('#held')).length === 2)
    assert.match(under(data).filter((f) => /orders/.test(f) && !f.startsWith('#held')).join(' '), /^#gone.orders-[0-9a-f]{32} #gone.orders-[0-9a-f]{32}.gone$/)

    // The same name, asked for at once by another open, with methods the first table had not.
    const again = await live('orders', { server: true, methods: { n: { at: 'any', run: () => 7 } } }) as Served
    const fresh = await live('orders', { ...at, server: false })
    assert.equal(await fresh.data['r0'].get(), undefined)
    assert.equal(await (fresh.data as unknown as { n(): PromiseLike<unknown> }).n(), 7)

    // As a client asks, which this process's server hears of as any other does.
    await live.drop('orders', at)
    await until('the server closed it', () => said.mock.calls.length > 0)
    assert.match(await ended(again.set(['r0'], 1)), /^closed refused: The table was removed/)
    await live.drop('never')
    assert.ok(settingsNow() !== null)
    await live.drop('keep', at)
    await until('the server ended', () => settingsNow() === null)
    assert.deepEqual(said.mock.calls.map((c) => c.arguments[0]), ['orders was removed by fero.drop(), and is closed here.', 'keep was removed by fero.drop(), and is closed here. This server has nothing else open, so it stops.'])
    assert.equal(await keep.close(), true)
  })
}
