// A write's `timeout` (spec/SURFACE.md 5.10 pick 12; error-shape.3, its write half): how long its
// caller waits. Never sent by then, it never goes; sent, its handle alone ends and the write is
// asked on.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { WRITE_MS } from '../src/attempts.ts'
import { CONFLICT, RETRY } from '../src/codec/code.ts'
import { FeroError } from '../src/error.ts'
import { op } from '../src/index.ts'
import { answer, fails, keyIn, opened, Script, settle, settled, type Any } from './script.ts'

const K = keyIn(0)

/** A script with `orders` open, whose writes the test answers itself. */
const start = async (): Promise<{ s: Script, f: Any }> => {
  const s = new Script()
  const f = await opened(s)
  s.auto.writes = false
  return { s, f }
}

const told = (e: FeroError): unknown[] => [e.code, e.outcome, e.cause, e.key]

test('a write past its timeout with a copy out ends timeout, unknown, once; the write goes again, its answer frees its place, and the next names it below (error-shape.3)', async () => {
  const { s, f } = await start()
  const h = f.set([K], 1, { timeout: '2s' })
  await settle()
  s.tick(1_999)
  await settle()
  assert.equal(await settled(h), false)
  s.tick(1)
  const e = await fails(h)
  assert.deepEqual(told(e), ['timeout', 'unknown', 'unknown', [K]])
  assert.match(e.hint, /may still commit/)
  assert.equal(s.client.open.length, 1, 'the write is asked on')
  s.tick(WRITE_MS)
  await settle()
  const copies = s.kind('write')
  assert.ok(copies.length > 1, 'it went again')
  assert.equal(copies.at(-1)!.ask.numbers.number, copies[0]!.ask.numbers.number)
  const next = f.set([K], 2)
  await settle()
  assert.equal(s.last().ask.numbers.before, copies[0]!.ask.numbers.number, 'the next one waits on how it ended')
  await answer(s, copies.at(-1)!, { code: 0, version: { epoch: 0, seq: 7 } })
  assert.equal(s.client.open.length, 1, 'its answer ends it')
  assert.equal(await settled(next), false)
  assert.equal(s.faults.length, 0)
})

test('its cause is the last answer\'s code', async () => {
  const { s, f } = await start()
  const h = f.set([K], 1, { timeout: 500 })
  await settle()
  await answer(s, s.last(), { code: RETRY, retryAfter: 60_000 })
  s.tick(500)
  assert.deepEqual(told(await fails(h)), ['timeout', 'unknown', 'retry', [K]])
})

test('a write no copy of which left has its timeout to leave, shorter or longer than 10 s, then never goes (admission-credits.2)', async () => {
  const { s, f } = await start()
  // The leader of group 1 can't be reached.
  s.hold.add('b')
  const far = keyIn(1)
  const n = s.kind('write').length
  const short = f.set([far], 1, { timeout: 50 })
  const plain = f.set([far], 2)
  const long = f.set([far], 3, { timeout: '1m' })
  s.tick(50)
  const e = await fails(short)
  assert.deepEqual([e.code, e.outcome], ['timeout', 'refused'])
  assert.match(e.message, /never sent within its timeout/)
  s.tick(WRITE_MS - 50)
  assert.match((await fails(plain)).message, /never sent within 10 s/)
  assert.equal(await settled(long), false)
  s.tick(60_000 - WRITE_MS)
  assert.deepEqual([(await fails(long)).outcome, s.kind('write').length, s.client.open.length], ['refused', n, 0])
})

test('each verb of a write takes it: set, a field\'s set, an op, remove, touch, batch', async () => {
  const { s, f } = await start()
  const data = f.data as Any
  const o = { timeout: 100 }
  const all = [f.set([K], 1, o), data[K].a.set(1, o), data[K].n.set(op.incr(1), o), f.remove([K], o), f.touch([K], { ttl: 5, ...o }),
    f.batch([{ key: [K, 'a'], value: 1 }, { key: [K, 'b'], value: 2 }], o), f.batch([{ key: [K], value: 1 }], o)]
  const bare = f.set([K], 1, { timeout: undefined })
  await settle()
  s.tick(100)
  for (const h of all) assert.deepEqual([(await fails(h)).code], ['timeout'])
  assert.equal(await settled(bare), false, 'undefined is none')
  assert.equal((await fails(f.batch([{ key: [K, 'a'], value: 1 }, { key: [K, 'b'], value: 2 }], { timeout: 0 }))).code, 'bad-arg')
})

test('anything but a Duration from 1 ms to 24 h is bad-arg where issued, nothing sent', async () => {
  const { s, f } = await start()
  const n = s.kind('write').length
  for (const timeout of [0, -1, NaN, '0s', '25h', '5', null, true, 86_400_001]) {
    const e = await fails(f.set([K], 1, { timeout }))
    assert.deepEqual([e.code, e.outcome], ['bad-arg', 'refused'], String(timeout))
    assert.match(e.hint, /from 1 ms to 24 h/)
  }
  await settle()
  assert.equal(s.kind('write').length, n)
})

test('set(fn)\'s timeout is one time for all its tries: past it in a read, timeout and refused, fn not called again; with a write out, that write\'s unknown', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  let calls = 0
  const add = (now: { n: number }): { n: number } => { calls++; return { n: now.n + 1 } }
  const h = f.set([K], add, { timeout: 100 })
  await settle()
  s.tick(60)
  // Its second try has what is left.
  s.auto.subs = false
  await answer(s, s.last(), { code: CONFLICT, current: { epoch: 0, seq: 9 } })
  assert.equal(calls, 1)
  s.tick(40)
  assert.deepEqual(told(await fails(h)), ['timeout', 'refused', undefined, [K]])
  s.auto.subs = true
  const g = f.set([K], add, { timeout: 100 })
  await settle()
  assert.equal(calls, 2)
  s.tick(100)
  const e = await fails(g)
  assert.deepEqual([e.code, e.outcome], ['timeout', 'unknown'])
  assert.match(e.hint, /may still commit/)
  await answer(s, s.last(), { code: CONFLICT, current: { epoch: 0, seq: 10 } })
  assert.equal(calls, 2, 'the answer that comes late starts no try')
  assert.equal(s.client.open.length, 0)
})
