// D4 (spec/METHODS.md): a write or a call that ended refused or unknown, and whose handle no one
// read within a second, is one line (`error-shape.2`). In a process, live-exit.test.ts; in a handler,
// server/test/unread.test.ts.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { FeroError } from '../src/error.ts'
import { type Ack, type Handle } from '../src/handle.ts'
import { CONFLICT } from '../src/codec/code.ts'
import { UNREAD_MAX, UNREAD_MS } from '../src/unread.ts'
import { answer, keyIn, manual, opened, rejection, Script, settle, type Any } from './script.ts'

const K = keyIn(0)
/** A key refused where it is issued. */
const BAD = ''

/** A call or a write of `f`, answered `code`, its handle let go. */
const failed = async (s: Script, issue: () => unknown, code = CONFLICT): Promise<void> => {
  issue()
  await settle()
  await answer(s, s.last(), { code })
}

/** What the lines say, each cut at the code: the verb and the path. */
const heads = (s: Script): string[] => s.said.map((l) => l.replace(/^fero: (.*?) failed.*$/, '$1'))

test('a write refused with no one reading it is one line a second after it ended, by a tick: its verb, its path, its code and its hint (error-shape.2)', async () => {
  const { s, f } = await manual()
  let e: unknown = null
  await failed(s, () => { (f.data as Any)[K].note.set('a') })
  s.tick(UNREAD_MS - 1)
  assert.deepEqual(s.said, [])
  s.tick(1)
  // The same refusal, read, for its words.
  const read = f.set([K, 'note'], 'a')
  await settle()
  await answer(s, s.last(), { code: CONFLICT })
  e = await rejection(read)
  assert.ok(e instanceof FeroError)
  assert.deepEqual(s.said, [`fero: set() on orders/${K}/note failed and nothing read its answer: conflict (refused): a reason. ${e.hint}`])
  s.tick(10 * UNREAD_MS)
  assert.equal(s.said.length, 1, 'once')
  assert.deepEqual(s.printed, [], 'it is no throw of the app\'s code')
})

test('each way to ask is said by its verb and its path: set, remove, touch, a batch, a call, on a row, a field and the root', async () => {
  const { s, f } = await manual()
  const d = f.data as Any
  await failed(s, () => { f.set([K], 1) })
  await failed(s, () => { d[K].remove() })
  await failed(s, () => { d[K].touch({ ttl: 5000 }) })
  await failed(s, () => { f.batch([{ key: [K], value: 1 }, { key: [K], value: 2 }]) })
  await failed(s, () => { d[K].add(1) })
  await failed(s, () => { d.sweep() })
  await failed(s, () => { d[K].a.b.call('odd name', 1) })
  s.tick(UNREAD_MS)
  assert.deepEqual(heads(s), [`set() on orders/${K}`, `remove() on orders/${K}`, `touch() on orders/${K}`, 'batch() on orders', `add() on orders/${K}`, 'sweep() on orders', `odd name() on orders/${K}/a/b`])
})

test('one refused where it is issued, and one that ends unknown, are said too; one that is done is not', async () => {
  const { s, f } = await manual()
  f.set([BAD], 1)
  // Its deadline passes with a copy out: it may have run.
  ;(f.data as Any)[K].add(1, { timeout: 50 })
  await settle()
  s.tick(60)
  await settle()
  f.set([K], 1)
  await settle()
  await answer(s, s.last(), { code: 0, version: { epoch: 0, seq: 1 } })
  s.tick(UNREAD_MS)
  assert.equal(s.said.length, 2)
  assert.match(s.said[0]!, /^fero: set\(\) on orders\/ failed and nothing read its answer: invalid-key \(refused\): /)
  assert.match(s.said[1]!, /^fero: add\(\) on orders\/\S+ failed and nothing read its answer: timeout \(unknown\)/)
})

test('a handle read within the second prints nothing, by then, by catch, by finally, before it ends or after', async () => {
  const { s, f } = await manual()
  const read: ((h: Handle<Ack>) => unknown)[] = [
    (h) => h.then(undefined, () => {}),
    (h) => h.catch(() => {}),
    (h) => h.finally(() => {}).catch(() => {}),
    async (h) => { try { await h } catch { /* read */ } },
  ]
  for (const go of read) {
    const early = f.set([K], 1)
    go(early)
    await settle()
    await answer(s, s.last(), { code: CONFLICT })
    const late = f.set([K], 1)
    await settle()
    await answer(s, s.last(), { code: CONFLICT })
    s.tick(UNREAD_MS - 1)
    go(late)
    await settle()
    s.tick(UNREAD_MS)
    await settle()
  }
  assert.deepEqual(s.said, [])
})

test('an assignment and a delete, which have no handle to read, are said at the next tick, a set(fn)\'s own throw too', async () => {
  const { s, f } = await manual()
  const d = f.data as Any
  await failed(s, () => { d[K].n = 5 })
  assert.deepEqual(s.said, [], 'not from inside the turn that took the answer')
  s.tick(1)
  assert.deepEqual(heads(s), [`set() on orders/${K}/n`])
  await failed(s, () => { delete d[K] })
  s.tick(1)
  assert.deepEqual(heads(s).slice(1), [`remove() on orders/${K}`])
  s.auto.subs = true
  d[K] = () => { throw new Error('boom') }
  await settle()
  s.pump()
  await settle()
  s.tick(1)
  assert.equal(s.said.length, 3)
  assert.match(s.said[2]!, new RegExp(`^fero: set\\(\\) on orders/${K} failed and nothing read its answer: Error: boom, at \\S+unread\\.test\\.ts:\\d+:\\d+$`))
})

test('those alike that fall due together are one line, which says how many more there were', async () => {
  const { s, f } = await manual()
  for (let i = 0; i < 5; i++) f.set([BAD], i)
  f.remove([BAD])
  await settle()
  s.tick(UNREAD_MS)
  assert.equal(s.said.length, 2)
  assert.match(s.said[0]!, / \(and 4 more\)$/)
  assert.doesNotMatch(s.said[1]!, /more\)$/)
})

test('at most 64 wait: past that the new ones are counted, and the line says so', async () => {
  const { s, f } = await manual()
  for (let i = 0; i < 100; i++) f.set([BAD], i)
  assert.equal(s.client.unread.size, UNREAD_MAX)
  s.tick(UNREAD_MS)
  assert.equal(s.said.length, 1)
  assert.match(s.said[0]!, / \(and 99 more\)$/)
  assert.equal(s.client.unread.size, 0)
})

test('those read make room for a new one, so a loop that reads each refusal hides none that is not read', async () => {
  const { s, f } = await manual()
  for (let i = 0; i < 10 * UNREAD_MAX; i++) await rejection(f.set([BAD], i))
  f.remove([BAD])
  s.tick(UNREAD_MS)
  assert.deepEqual(heads(s), ['remove() on orders/'])
  assert.doesNotMatch(s.said[0]!, /more\)$/)
})

test('a loop that fails for ever faster than 64 a second still prints about once a second', async () => {
  const { s, f } = await manual()
  let made = 0
  for (let t = 0; t < 10 * UNREAD_MS; t += 10) {
    for (let i = 0; i < 10; i++, made++) f.set([BAD], i)
    s.tick(10)
  }
  // 64 come in 70 ms, and are due a second later at as many ticks.
  assert.ok(s.said.length >= 9 && s.said.length <= 80, `${s.said.length} lines`)
  const told = s.said.reduce((n, l) => n + 1 + Number(/\(and (\d+) more\)$/.exec(l)?.[1] ?? 0), 0)
  s.tick(UNREAD_MS)
  const last = s.said.reduce((n, l) => n + 1 + Number(/\(and (\d+) more\)$/.exec(l)?.[1] ?? 0), 0)
  assert.ok(told < made)
  assert.equal(last, made, 'every one is told or counted')
})

test('a failure that waits to be read holds the process and names its tick; after it, neither', async () => {
  const { s, f } = await manual()
  assert.deepEqual([s.client.waits(), s.client.due()], [false, null])
  const t = s.client.now
  f.set([BAD], 1)
  assert.deepEqual([s.client.waits(), s.client.due()], [true, t + UNREAD_MS])
  s.tick(UNREAD_MS)
  assert.deepEqual([s.client.waits(), s.client.due(), s.said.length], [false, null, 1])
  // One that is read holds it no more, and prints nothing.
  const h = f.set([BAD], 1)
  assert.equal(s.client.waits(), true)
  await rejection(h)
  assert.equal(s.client.waits(), false)
  s.tick(UNREAD_MS)
  assert.equal(s.said.length, 1)
})

test('with no tick to come, what waits is said once the code that ran has had its turn, and so is what comes after', async () => {
  const s = new Script()
  const f = await opened(s)
  s.auto.writes = false
  const turn = (): Promise<void> => new Promise((ok) => { setImmediate(ok) })
  f.set([K], 1)
  const read = f.set([K, 'n'], 1)
  await settle()
  await f.close()
  s.client.unread.end()
  await rejection(read)
  assert.deepEqual(s.said, [], 'the reader after the close() comes first')
  await turn()
  assert.deepEqual(heads(s), [`set() on orders/${K}`])
  assert.match(s.said[0]!, /: closed \(unknown\): /)
  await rejection(f.set([K], 2))
  f.remove([K])
  await turn()
  assert.deepEqual(heads(s).slice(1), [`remove() on orders/${K}`])
  assert.match(s.said[1]!, /: closed \(refused\): /)
})

test('a path and a name with control characters print as one line, cut', async () => {
  const { s, f } = await manual()
  await failed(s, () => { (f.data as Any)[K]['a\nb'].call('x'.repeat(500) + '\u2028y', 1) })
  s.tick(UNREAD_MS)
  assert.equal(s.said.length, 1)
  assert.match(s.said[0]!, /^fero: x{79}…\(\) on orders\/\S+\/a b failed /)
  assert.ok(![...s.said[0]!].some((c) => c < ' ' || c === '\u2028'))
  assert.ok(s.said[0]!.length < 1_000)
})
