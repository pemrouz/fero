// How many writes, and how many bytes, may wait for an answer (spec/SURFACE.md 5.10 pick 8, 5.19
// picks 9 and 12; write-surface.12, admission-credits.4), and the line a marked write waits in
// past them (srchi-marks.13; C8).
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { CONFLICT, TIMEOUT } from '../src/codec/code.ts'
import { FeroError } from '../src/error.ts'
import { op } from '../src/index.ts'
import { Client } from '../src/client.ts'
import { SESSIONS } from '../src/opens.ts'
import { WRITE_MS } from '../src/attempts.ts'
import { QUEUE_BYTES, QUEUE_MOST } from '../src/queue.ts'
import { NOT_NOW_MS } from '../src/route.ts'
import { MARK_STREAM } from '../src/codec/record.ts'
import { slotOfText } from '../src/codec/slot.ts'
import { fails, granted, itemBytes, keyIn, opened, Script, settle, settled, throwsCode, type Any } from './script.ts'

test('Q1: with 512 app writes unanswered the next is backpressure, retryAfter 50, nothing sent and no number taken; a call goes, a marked write waits in line; one answer lets the line go first, the next the next write (write-surface.12, srchi-marks.13)', async () => {
  const s = new Script()
  const f = await opened(s)
  // A grant of 512, so the queue binds first (spec/SURFACE.md 5.19 pick 11).
  await granted(s, f, 0, QUEUE_MOST)
  const n = s.kind('write').length
  const data = f.data as Any
  const k = keyIn(0)
  assert.equal(QUEUE_MOST, 512)
  for (let i = 0; i < QUEUE_MOST; i++) void f.set([k], i)
  await settle()
  assert.equal(s.kind('write').length - n, 512)
  const e = await fails(f.set([k], 'next'))
  assert.deepEqual([e.code, e.outcome, e.retryAfter, e.key], ['backpressure', 'refused', NOT_NOW_MS, [k]])
  assert.equal(NOT_NOW_MS, 50)
  throwsCode(() => { data[k] = 1 }, 'backpressure')
  assert.equal((await fails(f.remove([k]))).code, 'backpressure')
  assert.equal((await fails(f.set([k, 'n'], op.incr(1)))).code, 'backpressure')
  assert.equal((await fails(f.batch([{ key: [k, 'a'], value: 1 }, { key: [k, 'b'], value: 2 }]))).code, 'backpressure')
  assert.equal((await fails(f.batch([{ key: [k, 'a'], value: 1 }]))).code, 'backpressure')
  await settle()
  assert.equal(s.kind('write').length - n, 512, 'nothing sent')
  // A call is the door: it goes. A deriver's marked write counts as a plain one does, and past
  // the limit waits in line, unsent (5.19 pick 12).
  const c = data[k].m(1)
  const st = s.client.stream(MARK_STREAM | 0x31n)
  const marked = s.client.write(s.client.resource('orders', []), [k], 'update', 1, undefined, { stream: st, number: 1n << 20n })
  assert.ok(!(marked instanceof FeroError))
  await settle()
  assert.equal(s.kind('write').length - n, 512, 'the marked write waits in line')
  assert.equal(await settled(c), true, 'the call goes, and is answered')
  assert.equal(s.kind('call').at(-1)!.ask.numbers.number, 513, 'its number the next in the slot: no refusal took one')
  // One answer: its place goes to the line first.
  s.reply(s.kind('write')[n]!, { code: 0, version: { epoch: 0, seq: 2 } })
  s.flush()
  await settle()
  assert.equal(s.kind('write').length - n, 513, 'the marked write goes')
  assert.equal(s.last().ask.numbers.number, 1n << 20n)
  assert.equal((await fails(f.set([k], 'next'))).code, 'backpressure', 'the freed place was the line\'s')
  // The next answer, and the next write goes, with the next number.
  s.reply(s.kind('write')[n + 1]!, { code: 0, version: { epoch: 0, seq: 3 } })
  s.flush()
  await settle()
  void f.set([k], 'next')
  await settle()
  assert.equal(s.kind('write').length - n, 514)
  assert.equal(s.last().ask.numbers.number, 514)
  assert.equal((await fails(f.set([k], 'again'))).code, 'backpressure', 'full again')
})

test('Q1: the waiting writes\' bytes count too: 64 writes near 1 MiB, and the next past 64 MiB is backpressure, while a small one goes; one that takes them to 2^26 exactly goes, one byte more is refused; the line has no limit (write-surface.12)', async () => {
  const s = new Script()
  const f = await opened(s)
  s.auto.writes = false
  const k = keyIn(0)
  const big = 'x'.repeat(1_040_000)
  for (let i = 0; i < 64; i++) void f.set([k], big)
  await settle()
  assert.equal(s.kind('write').length, 64)
  assert.ok(64 * itemBytes(k, big) <= QUEUE_BYTES && 65 * itemBytes(k, big) > QUEUE_BYTES)
  const e = await fails(f.set([k], big))
  assert.deepEqual([e.code, e.retryAfter], ['backpressure', NOT_NOW_MS])
  void f.set([k], 'small')
  await settle()
  assert.equal(s.kind('write').length, 65, 'a write that fits goes')
  // The edge: the bytes left to 2^26, as one write's item.
  const left = QUEUE_BYTES - 64 * itemBytes(k, big) - itemBytes(k, 'small')
  let n = left - 16
  while (itemBytes(k, 'x'.repeat(n)) < left) n++
  const edge = 'x'.repeat(n)
  assert.deepEqual([itemBytes(k, edge), itemBytes(k, `${edge}x`)], [left, left + 1])
  assert.equal((await fails(f.set([k], `${edge}x`))).code, 'backpressure', 'one byte past 2^26')
  void f.set([k], edge)
  await settle()
  assert.equal(s.kind('write').length, 66, 'at 2^26 exactly, it goes')
  assert.equal((await fails(f.set([k], 0))).code, 'backpressure', 'and then the smallest write is past it')
  // On the line, a server's own asks, nothing is counted.
  const line = new Client({ project: 'shop', wake: () => {}, line: true, now: 0 })
  const held = line.hold(line.resource('orders', ['line']))
  for (let i = 0; i <= QUEUE_MOST; i++) assert.ok(!(line.write(held, [k], 'update', i, undefined) instanceof FeroError), String(i))
})

test('Q1: with 512 app writes unanswered, set(fn) is backpressure where it is issued: the verb rejects and the assignment throws, fn is never called and nothing is sent (write-surface.12)', async () => {
  const s = new Script()
  const f = await opened(s)
  s.auto.writes = false
  const data = f.data as Any
  const k = keyIn(0)
  for (let i = 0; i < QUEUE_MOST; i++) void f.set([k], i)
  await settle()
  const frames = s.frames.length
  const subs = s.subs.length
  let calls = 0
  const fn = (): number => {
    calls++
    return 1
  }
  const e = await fails(f.set([k], fn))
  assert.deepEqual([e.code, e.outcome, e.retryAfter, e.key], ['backpressure', 'refused', NOT_NOW_MS, [k]])
  throwsCode(() => { data[k] = fn }, 'backpressure')
  throwsCode(() => { data[k].n = fn }, 'backpressure')
  await settle()
  assert.equal(calls, 0, 'fn is never called')
  assert.equal(s.subs.length, subs, 'no read is sent')
  assert.equal(s.frames.length, frames, 'nothing is sent')
})

test('Q1: any end of a waiting write frees its place, not done alone: a conflict, an unknown outcome, a destroy and a timeout each let one more write go (write-surface.12)', async () => {
  const s = new Script()
  const f = await opened(s)
  const g = await opened(s)
  await granted(s, f, 0, QUEUE_MOST)
  const n = s.kind('write').length
  // Group 1's leader never comes up, so a write there is never sent and times out.
  s.hold.add('b')
  const k = keyIn(0)
  void g.set([k], 'on the second handle')
  void f.set([keyIn(1)], 'never sent')
  for (let i = 0; i < QUEUE_MOST - 2; i++) void f.set([k], i)
  await settle()
  assert.equal((await fails(f.set([k], 'next'))).code, 'backpressure', 'full')
  /** One more write goes, and then the queue is full again. */
  const oneGoes = async (after: string): Promise<void> => {
    const h = f.set([k], after)
    await settle()
    assert.equal(await settled(h), false, `after ${after}, the next write goes`)
    assert.equal((await fails(f.set([k], 'more'))).code, 'backpressure', `after ${after}, one place alone`)
  }
  const sent = s.kind('write').slice(n)
  s.reply(sent[1]!, { code: CONFLICT })
  s.flush()
  await settle()
  await oneGoes('a conflict')
  // Code 90 from the leader: it may have committed, so its outcome is unknown.
  s.reply(sent[2]!, { code: TIMEOUT })
  s.flush()
  await settle()
  await oneGoes('an unknown outcome')
  await g.destroy()
  await oneGoes('a destroy')
  s.tick(WRITE_MS)
  await settle()
  await oneGoes('a timeout')
})

test('Q1: each write of a set(fn) holds a place: with 511 others it fills the queue, and its answer frees it (write-surface.12)', async () => {
  const s = new Script()
  const f = await opened(s)
  await granted(s, f, 0, QUEUE_MOST)
  const n = s.kind('write').length
  const k = keyIn(0)
  for (let i = 0; i < QUEUE_MOST - 1; i++) void f.set([k], i)
  const j = keyIn(0, 1)
  const h = f.set([j], () => ({ n: 1 }))
  await settle()
  const w = s.kind('write').at(-1)!
  const item = w.ask.item
  assert.ok(item !== null && item.kind === 'write')
  assert.deepEqual([s.kind('write').length - n, item.write.change.rows], [QUEUE_MOST, [j]], 'the set(fn)\'s write went, the 512th')
  assert.equal((await fails(f.set([k], 'next'))).code, 'backpressure', 'it fills the queue')
  s.reply(w, { code: 0, version: { epoch: 0, seq: 9 } })
  s.flush()
  await settle()
  assert.equal(await settled(h), true)
  const next = f.set([k], 'next')
  await settle()
  assert.equal(await settled(next), false, 'its answer freed its place')
})

test('Q1: the lease\'s writes are fero\'s own and never count: a renew goes while 512 app writes wait (write-surface.12)', async () => {
  const s = new Script({ lease: true, sessionMs: 3_000 })
  const f = await opened(s)
  s.auto.writes = false
  const k = keyIn(0)
  for (let i = 0; i < QUEUE_MOST; i++) void f.set([k], i)
  await settle()
  assert.equal((await fails(f.set([k], 'next'))).code, 'backpressure', 'full')
  const id = s.idOf(SESSIONS)
  const lease = (): number => s.kind('write').filter((g) => g.ask.resource.every((b, i) => b === id[i])).length
  assert.equal(lease(), 1, 'the register, answered at the open')
  s.tick(1_000)
  await settle()
  assert.equal(lease(), 2, 'the renew goes')
})

/** 64 writes near 1 MiB to `k`, sent and unanswered: the queue's bytes near 64 MiB, room for small ones alone. */
const nearFull = async (s: Script, f: Any, k: string): Promise<string> => {
  s.auto.writes = false
  const big = 'x'.repeat(1_040_000)
  for (let i = 0; i < 64; i++) void f.set([k], big)
  await settle()
  return big
}

test('C8: past the limit a marked write waits in line, unsent, a bare mark of its stream behind it, another stream\'s going; a plain write is backpressure behind the line though it fits; a freed place goes to the line first, and the line tells it is short (srchi-marks.13)', async () => {
  const s = new Script()
  const f = await opened(s)
  const k = keyIn(0)
  const big = await nearFull(s, f, k)
  const n = s.kind('write').length
  const res = s.client.resource('orders', [])
  const st = s.client.stream(MARK_STREAM | 0x31n)
  const other = s.client.stream(MARK_STREAM | 0x32n)
  assert.equal(s.client.short, true)
  const marked = s.client.write(res, [k], 'update', big, undefined, { stream: st, number: 5n })
  const behind = s.client.mark(res, st, slotOfText(k), 6n)
  const goes = s.client.mark(res, other, slotOfText(k), 1n)
  assert.ok(!(marked instanceof FeroError) && !(behind instanceof FeroError) && !(goes instanceof FeroError), 'a marked write is never refused backpressure')
  let told = false
  void s.client.whenShort().then(() => { told = true })
  await settle()
  assert.equal(s.client.short, false)
  assert.deepEqual(s.kind('write').slice(n).map((g) => [g.ask.item?.kind, g.ask.numbers.number]), [['mark', 1n]], 'only the other stream\'s mark goes')
  const e = await fails(f.set([k], 'small'))
  assert.deepEqual([e.code, e.retryAfter, e.message.endsWith('would pass 64 MiB')], ['backpressure', NOT_NOW_MS, true], 'a small write would fit, but not past the line')
  assert.equal(told, false)
  // One big answer frees its bytes: the line takes them first, in order.
  s.reply(s.kind('write')[0]!, { code: 0, version: { epoch: 0, seq: 1 } })
  s.flush()
  await settle()
  assert.deepEqual(s.kind('write').slice(n + 1).map((g) => [g.ask.item?.kind, g.ask.numbers.number]), [['write', 5n], ['mark', 6n]])
  assert.deepEqual([s.client.short, told], [true, true])
  assert.equal(await settled(marked as PromiseLike<unknown>), false, 'it waits for its answer, as any write')
})

test('C8: a marked write in line ends timeout at its deadline, unsent, and the line is short again; its number was never kept, so the next marked write names none before it (srchi-marks.13, admission-credits.2)', async () => {
  const s = new Script()
  const f = await opened(s)
  const k = keyIn(0)
  const big = await nearFull(s, f, k)
  const n = s.kind('write').length
  const res = s.client.resource('orders', [])
  const st = s.client.stream(MARK_STREAM | 0x31n)
  const marked = s.client.write(res, [k], 'update', big, undefined, { stream: st, number: 5n }) as Promise<unknown>
  await settle()
  assert.equal(s.client.short, false)
  s.tick(WRITE_MS)
  const e = await fails(marked)
  assert.deepEqual([e.code, e.outcome], ['timeout', 'refused'])
  assert.equal(s.client.short, true)
  const next = s.client.write(res, [k], 'update', 1, undefined, { stream: st, number: 7n })
  assert.ok(!(next instanceof FeroError))
  await settle()
  // The big writes went again at the deadline, with no answer: the marked ones alone.
  const sent = s.kind('write').slice(n).filter((g) => typeof g.ask.numbers.number === 'bigint')
  assert.deepEqual(sent.map((g) => [g.ask.numbers.number, g.ask.numbers.before]), [[7n, 0n]], 'number 5 was never kept: 7 names none before it')
})

test('C8: while the line holds a marked write, a set(fn) is backpressure at issue though it fits: fn is never called and no read is sent (srchi-marks.13)', async () => {
  const s = new Script()
  const f = await opened(s)
  const k = keyIn(0)
  const big = await nearFull(s, f, k)
  const res = s.client.resource('orders', [])
  const marked = s.client.write(res, [k], 'update', big, undefined, { stream: s.client.stream(MARK_STREAM | 0x31n), number: 5n })
  assert.ok(!(marked instanceof FeroError))
  await settle()
  assert.equal(s.client.short, false, 'the marked write waits in line')
  const subs = s.subs.length
  let calls = 0
  const e = await fails(f.set([keyIn(0, 1)], () => { calls++; return 1 }))
  assert.deepEqual([e.code, e.retryAfter], ['backpressure', NOT_NOW_MS])
  await settle()
  assert.deepEqual([calls, s.subs.length - subs], [0, 0], 'fn never called, no read sent')
})
