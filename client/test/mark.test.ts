// What the deriver asks of the client (client DESIGN 2.15): marked writes and bare marks, the hook
// that takes a write in place of the queue, and the lens held at a row.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { FeroError, streamHex } from '../src/error.ts'
import { type Ack, type Handle } from '../src/handle.ts'
import { GROUPS } from '../src/key.ts'
import { FROM, type Issued } from '../src/write.ts'
import { MARK_STREAM } from '../src/codec/record.ts'
import { slotOfText } from '../src/codec/slot.ts'
import { op } from '../src/op.ts'
import { answer, keyIn, manual, rejection, settle, settled, slotOfAsk, type Got } from './script.ts'

// ---- A marked write (srchi-marks.6) ----

test('a deriver\'s marked write: its numbers are marks, and a conflict on copy 0 is logged, no hole (srchi-marks.6)', async () => {
  const { s, res } = await manual()
  const st = s.client.stream(MARK_STREAM | 3n)
  const k = keyIn(0)
  const big = (1n << 60n) + 1n
  const h = s.client.write(res, [k], 'update', 1, undefined, { stream: st, number: big }) as Handle<Ack>
  await settle()
  assert.deepEqual([s.last().ask.numbers.mark, s.last().ask.numbers.number], [true, big])
  assert.equal((s.last().ask.item as { write: { marked: boolean } }).write.marked, true)
  await answer(s, s.last(), { code: 50, current: { epoch: 0, seq: 1 } })
  assert.equal((await rejection(h) as FeroError).code, 'conflict')
  s.client.write(res, [k], 'update', 2, undefined, { stream: st, number: big + 2n })
  await settle()
  assert.equal(s.last().ask.numbers.before, big, 'a marked write\'s conflict is in the log')
  await answer(s, s.last(), { code: 19 })
  s.client.write(res, [k], 'update', 3, undefined, { stream: st, number: big + 4n })
  await settle()
  assert.equal(s.last().ask.numbers.before, big, 'another refusal on copy 0 is a hole')
})

test('a deriver\'s marked write: a bad-shape on copy 0 is a refusal on the row, logged, no hole (srchi-marks.6; V5-50)', async () => {
  const { s, res } = await manual()
  const st = s.client.stream(MARK_STREAM | 5n)
  const k = keyIn(0)
  const big = (1n << 60n) + 1n
  const h = s.client.write(res, [k], 'update', 1, undefined, { stream: st, number: big }) as Handle<Ack>
  await settle()
  await answer(s, s.last(), { code: 5 })
  assert.deepEqual([(await rejection(h) as FeroError).code, (await rejection(h) as FeroError).outcome], ['bad-shape', 'refused'])
  s.client.write(res, [k], 'update', 2, undefined, { stream: st, number: big + 2n })
  await settle()
  assert.equal(s.last().ask.numbers.before, big, 'a marked write\'s bad-shape is in the log')
})

test('a deriver\'s marked write: bad-key and sparse-hole on copy 0 are refusals on the row, logged, no hole (srchi-marks.6; shape-rule.2, V5-59)', async () => {
  for (const [code, name, mark] of [[3, 'bad-key', 6n], [17, 'sparse-hole', 7n]] as const) {
    const { s, res } = await manual()
    const st = s.client.stream(MARK_STREAM | mark)
    const k = keyIn(0)
    const big = (1n << 60n) + 1n
    const h = s.client.write(res, [k], 'update', 1, undefined, { stream: st, number: big }) as Handle<Ack>
    await settle()
    await answer(s, s.last(), { code })
    assert.deepEqual([(await rejection(h) as FeroError).code, (await rejection(h) as FeroError).outcome], [name, 'refused'])
    s.client.write(res, [k], 'update', 2, undefined, { stream: st, number: big + 2n })
    await settle()
    assert.equal(s.last().ask.numbers.before, big, `a marked write's ${name} is in the log`)
  }
})

// ---- A bare mark ----

test('a deriver\'s bare mark goes by its output slot; its done has no version (SHAPES 7.5 field 4)', async () => {
  const { s, res } = await manual()
  const st = s.client.stream(MARK_STREAM | 4n)
  const h = s.client.mark(res, st, 3000, 11n) as Handle<Ack>
  await settle()
  assert.deepEqual([s.last().address, s.last().ask.item], ['b', { kind: 'mark', slot: 3000 }])
  await answer(s, s.last(), {})
  assert.deepEqual([await settled(h), s.faults.length], [true, 0], 'the mark resolved, and no link closed')
  const ack = await h
  assert.deepEqual([ack.version, ack.skipped], [undefined, undefined])
})

test('a bare mark takes the next call id, as a write does (SHAPES 7.5 field 19)', async () => {
  const { s, res } = await manual()
  const st = s.client.stream(MARK_STREAM | 0x31n)
  const w = s.client.write(res, [keyIn(0)], 'update', 1, undefined, { stream: st, number: 1n << 20n }) as Handle<Ack>
  const m = s.client.mark(res, st, 3000, 2n << 20n) as Handle<Ack>
  await settle()
  const asks = s.kind('write')
  assert.deepEqual(asks.map((g) => [g.ask.item?.kind, g.ask.callId]).sort(), [['mark', 2], ['write', 1]])
  for (const g of asks) await answer(s, g, g.ask.item?.kind === 'mark' ? {} : { version: { epoch: 0, seq: 1 } })
  const hex = streamHex(MARK_STREAM | 0x31n)
  assert.deepEqual([(await w).attempt, (await m).attempt], [`${hex}-1`, `${hex}-2`])
  s.client.write(res, [keyIn(0)], 'update', 2, undefined, { stream: st, number: 3n << 20n })
  await settle()
  assert.equal(s.last().ask.callId, 3, 'the mark moved the count on')
})

test('a bare mark with no answer in the resend span goes again, as a write does', async () => {
  const { s, res } = await manual()
  const st = s.client.stream(MARK_STREAM | 6n)
  const h = s.client.mark(res, st, 3000, 11n) as Handle<Ack>
  await settle()
  const markAsks = (): Got[] => s.got.filter((g) => (g.ask.item as { kind?: string } | null)?.kind === 'mark')
  assert.equal(markAsks().length, 1)
  s.tick(s.client.span + 1)
  await settle()
  const marks = markAsks()
  assert.deepEqual(marks.map((g) => g.ask.copy), [0, 1])
  await answer(s, marks[1] as Got, {})
  assert.equal(await settled(h), true)
})

test('a bare mark\'s done with a version is an answer it cannot get: its link closes', async () => {
  const { s, res } = await manual()
  const st = s.client.stream(MARK_STREAM | 5n)
  const h = s.client.mark(res, st, 3000, 11n) as Handle<Ack>
  await settle()
  const g = s.last()
  await answer(s, g, { version: { epoch: 0, seq: 5 } })
  assert.equal(s.faults.length, 1)
  assert.ok(s.closed.includes(g.link))
  assert.equal(await settled(h), false, 'the mark goes again')
})

// ---- The hook (2.15) ----

test('a write the hook took goes out later on a reader\'s stream with its number, marked, its key\'s text in its Ack (2.15)', async () => {
  const { s, f, res } = await manual()
  let took: Issued | null = null
  const e = { [FROM]: (w: Issued) => { took = w; return 'held' } }
  assert.equal(f.set([keyIn(0), 'n'], 7, { from: e }), 'held')
  const w = took as unknown as Issued
  assert.deepEqual(w.key.text, [keyIn(0), 'n'])
  assert.equal(w.body.kind === 'item' ? w.body.marked : null, true, 'the hook\'s encode is marked: only a deriver\'s e carries a hook')
  await settle()
  const n = s.got.length
  const st = s.client.stream(MARK_STREAM | 0x123n)
  const h = s.client.writeGiven(res, w, { stream: st, number: 3n * 256n + 1n }) as Handle<Ack>
  await settle()
  assert.equal(s.got.length, n + 1)
  const ask = s.last().ask
  assert.deepEqual([ask.numbers.stream, ask.numbers.number, ask.numbers.before], [MARK_STREAM | 0x123n, 3n * 256n + 1n, 0n])
  assert.equal(ask.item?.kind === 'write' ? ask.item.write.marked : null, true, 'bit 6')
  await answer(s, s.last(), { version: { epoch: 0, seq: 2 } })
  assert.deepEqual((await h).key, [keyIn(0), 'n'])
  // A plain stream, or another resource, is refused.
  assert.throws(() => s.client.writeGiven(res, w, { stream: s.client.stream(0x55n), number: 4n }), /a deriver's stream/)
  assert.throws(() => s.client.writeGiven(s.client.resource('other', ['a']), w, { stream: st, number: 900n }), RangeError)
})

test('A2: an op the hook took keeps its kind and bounds, and goes out with them, marked; its ack.value is the result', async () => {
  const { s, f, res } = await manual()
  let took: Issued | null = null
  const e = { [FROM]: (w: Issued) => { took = w; return 'held' } }
  assert.equal(f.set([keyIn(0), 'n'], op.incr(2, { max: 9 }), { from: e }), 'held')
  const w = took as unknown as Issued
  assert.deepEqual([w.change.value, w.op], [2, { kind: 'bounded', min: null, max: { value: 9 } }])
  const h = s.client.writeGiven(res, w, { stream: s.client.stream(MARK_STREAM | 0x31n), number: 256n }) as Handle<Ack>
  await settle()
  const item = s.last().ask.item
  assert.deepEqual(item?.kind === 'write' ? [item.write.marked, item.write.change.value, item.write.op] : null,
    [true, 2, { kind: 'bounded', min: null, max: { value: 9 } }])
  await answer(s, s.last(), { version: { epoch: 0, seq: 3 }, result: { value: 5 } })
  assert.equal((await h).value, 5)
})

test('a write the hook took is encoded once, at the hook: it sends what fn handed in, whatever its value holds later (2.15; write-surface.2)', async () => {
  const { s, f, res } = await manual()
  let took: Issued | null = null
  const e = { [FROM]: (w: Issued) => { took = w; return 'held' } }
  const v = { n: 1, inner: { m: [1] } }
  const before = s.client.tally.encodes
  f.set([keyIn(0)], v, { from: e })
  v.n = 2
  v.inner.m.push(2)
  const h = s.client.writeGiven(res, took as unknown as Issued, { stream: s.client.stream(MARK_STREAM | 0x9n), number: 256n }) as Handle<Ack>
  await settle()
  const item = s.last().ask.item
  assert.deepEqual(item?.kind === 'write' ? item.write.change.value : null, { n: 1, inner: { m: [1] } })
  assert.equal(s.client.tally.encodes - before, 1, 'one encode, at the hook')
  // The destroyed resource's refusal comes at issue.
  await f.destroy()
  const late = s.client.writeGiven(res, took as unknown as Issued, { stream: s.client.stream(MARK_STREAM | 0xan), number: 512n })
  assert.ok(late instanceof FeroError)
  assert.equal(late.code, 'destroyed')
  void h
})

// ---- Lenses and handles (2.15) ----

test('a handle says whether it was awaited: its promise is made at the first then (2.15)', async () => {
  const { s, f } = await manual()
  const a = f.set([keyIn(0)], 1) as Handle<Ack>
  const b = f.set([keyIn(0)], 2) as Handle<Ack>
  assert.deepEqual([a.awaited, b.awaited], [false, false])
  void b.then(() => undefined, () => undefined)
  assert.deepEqual([a.awaited, b.awaited], [false, true])
  await settle()
  for (const g of s.got.slice(-2)) s.reply(g, { code: 50 })
  s.flush()
  await settle()
  assert.deepEqual([a.settled, a.awaited], [true, false], 'a refusal nobody awaited stays unawaited')
})

test('#groups is held at depth 2: a key\'s first two steps are its row, routed by the first (2.15)', async () => {
  const { s } = await manual()
  const g = s.client.resource(GROUPS, ['a'])
  s.client.listen(g, () => undefined)
  await settle()
  const part = 'totals/1f'
  const h = s.client.write(g, [part, 'j:3:5'], 'update', { s: 3, o: 5 }, undefined) as Handle<Ack>
  await settle()
  const ask = s.last().ask
  assert.equal(ask.item?.kind, 'write')
  const w = ask.item?.kind === 'write' ? ask.item.write : null
  assert.deepEqual([w?.change.rows, w?.change.path], [[part, 'j:3:5'], []])
  assert.equal(slotOfAsk(ask), slotOfText(part), 'its slot is its partition\'s')
  await answer(s, s.last(), { version: { epoch: 0, seq: 1 } })
  assert.deepEqual((await h).key, [part, 'j:3:5'])
  // A field of a row, under its two steps.
  s.client.write(g, [part, 'j:3:5', 'o'], 'update', 6, undefined)
  await settle()
  const v = s.last().ask.item
  assert.deepEqual(v?.kind === 'write' ? [v.write.change.rows, v.write.change.path] : null, [[part, 'j:3:5'], ['o']])
  // One step is no row of #groups; a user resource stays at depth 1.
  const one = s.client.write(g, [part], 'update', 1, undefined)
  assert.ok(one instanceof FeroError)
  assert.equal(one.code, 'bad-path')
  s.client.write(s.client.resource('orders', ['a']), ['k', 'n'], 'update', 1, undefined)
  await settle()
  const u = s.last().ask.item
  assert.deepEqual(u?.kind === 'write' ? [u.write.change.rows, u.write.change.path] : null, [['k'], ['n']])
})
