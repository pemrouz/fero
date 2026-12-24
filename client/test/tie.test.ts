// Rows tied to a session, the client's half (spec/SURFACE.md 5.17 picks 1 and 2; client DESIGN
// 2.7). T1: `while: 'session'` ties a whole row's set, plain or an op, on a row's lens and in the
// array form, and a batch's row item, with more-flags bit 1 and the session's stream. T2: every
// other place is refused at issue and nothing is sent. T3: a tied write waits for its session's
// register to be `done`, and so does what its stream sends behind it in its slot. T4: a tied write
// that never left goes under the new session at a lapse, or when a register gets no `done`.
// T5: a client that ties nothing asks for no drain more than before ties.
// `presence-rows.5`'s client half turns T3 red when switched off.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { SESSIONS } from '../src/opens.ts'
import { DEEP } from '../src/key.ts'
import { FROM } from '../src/write.ts'
import { op } from '../src/index.ts'
import { MARK_STREAM } from '../src/codec/record.ts'
import { FeroError, streamHex } from '../src/error.ts'
import { type AskWrite } from '../src/codec/ask.ts'
import { answer, fails, keyIn, lastWrite, opened, Script, settle, settled, type Any, type Got } from './script.ts'

DEEP.add('rooms')

/** A script whose client holds its lease, with `orders` open; its register answered `done` unless `held`. */
const leased = async (held = false): Promise<{ s: Script, f: Awaited<ReturnType<typeof opened>> }> => {
  const s = new Script({ lease: true, sessionMs: 3_000 })
  s.auto.writes = !held
  const f = await opened(s)
  s.pump()
  return { s, f }
}

/** Whether an ask is to `#sessions`, the lease's own. */
const isLease = (s: Script, g: Got): boolean => {
  const id = s.idOf(SESSIONS)
  return g.ask.resource.every((b, k) => b === id[k])
}

/** The app's write asks, in the order sent. */
const writes = (s: Script, from = 0): Got[] => s.got.slice(from).filter((g) => g.ask.kind === 'write' && !isLease(s, g))

/** The lease's asks, in the order sent. */
const leaseAsks = (s: Script): Got[] => s.got.filter((g) => g.ask.kind === 'write' && isLease(s, g))

/** An ask's first write. */
const writeOf = (g: Got): AskWrite => {
  const item = g.ask.item
  assert.ok(item !== null && item.kind === 'write')
  return item.write
}

test('T1: while: \'session\' ties a whole row\'s set, plain or an op, on a row\'s lens and in the array form, with a ttl too, and a batch\'s row item; the stream is the session\'s (5.17 pick 1)', async () => {
  const { s, f } = await leased()
  const k = keyIn(0)
  const data = f.data as Any
  const session = s.client.session.id
  await f.set([k], { a: 1 }, { while: 'session' })
  assert.deepEqual([lastWrite(s).write.tie, lastWrite(s).write.change.path, s.last().ask.numbers.stream], [true, [], session], 'the array form')
  await data[k].set(2, { while: 'session', ttl: '1s' })
  assert.deepEqual([lastWrite(s).write.tie, lastWrite(s).write.ttl], [true, 1000], 'through the lens, with a ttl')
  await data[k].set(op.incr(1), { while: 'session' })
  assert.deepEqual([lastWrite(s).write.tie, lastWrite(s).write.op?.kind], [true, 'add'], 'a whole row\'s op')
  await data[k].set(3, { while: 'session', if: { present: true } })
  assert.deepEqual([lastWrite(s).write.tie, lastWrite(s).write.guard], [true, { kind: 'present' }], 'with its guard')
  await f.set([k], 4)
  assert.equal(lastWrite(s).write.tie, undefined, 'a set with no while ties nothing')
  await f.set([k, 'a'], 5)
  assert.equal(lastWrite(s).write.tie, undefined, 'a field write keeps the tie as it is: it sends none')
  const acks = await f.batch([{ key: [k], value: 1, while: 'session' }, { key: [k, 'b'], value: 2 }])
  assert.equal(acks.length, 2)
  const ask = s.last().ask
  assert.deepEqual([writeOf(s.last()).tie, ask.more?.map((x) => (x.kind === 'write' ? x.write.tie : null))], [true, [undefined]], 'a batch\'s row item')
  await f.batch([{ key: [k], value: 1, ttl: 5, while: 'session' }])
  assert.deepEqual([lastWrite(s).write.tie, lastWrite(s).write.ttl], [true, 5], 'a batch of one item goes as its write')
})

test('T2: while on a field, a remove, set(fn), a touch, a merge, a room write, a marked write, a caller\'s stream or a client with no lease, or any while but \'session\', is refused at issue and nothing is sent (5.17 pick 1)', async () => {
  const { s, f } = await leased()
  const k = keyIn(0)
  const data = f.data as Any
  const rooms = (await opened(s, 'rooms')).data as Any
  const n = s.kind('write').length
  const cases: [PromiseLike<unknown>, string, RegExp, string][] = [
    [f.set([k, 'a'], 1, { while: 'session' }), 'field-ttl', /a field takes none/, 'a field'],
    [data[k].n.set(op.incr(1), { while: 'session' }), 'field-ttl', /a field takes none/, 'an op on a field'],
    [f.batch([{ key: [k], value: 1 }, { key: [k, 'a'], value: 2, while: 'session' }]), 'field-ttl', /a field takes none/, 'a field item'],
    [f.remove([k], { while: 'session' }), 'bad-arg', /out of a remove/, 'a remove'],
    [data[k].remove({ while: 'session' }), 'bad-arg', /out of a remove/, 'a remove on the lens'],
    [f.batch([{ key: [k], remove: true, while: 'session' }, { key: [k, 'a'], value: 2 }]), 'bad-arg', /out of a remove item/, 'a remove item'],
    [f.set([k], () => 1, { while: 'session' }), 'bad-arg', /out of set\(fn\)/, 'set(fn)'],
    [data[k].touch({ ttl: 5, while: 'session' }), 'bad-arg', /out of a touch/, 'a touch'],
    [f.touch([k], { ttl: 5, while: 'session' }), 'bad-arg', /out of a touch/, 'a touch, the array form'],
    [data[k].set(op.merge({ a: 1 }), { while: 'session' }), 'bad-arg', /out of op\.merge/, 'a merge'],
    [rooms[keyIn(0)].set({ u1: 1 }, { while: 'session' }), 'bad-arg', /takes none/, 'a room write'],
    [f.set([k], 1, { from: { [FROM]: () => 'taken' }, while: 'session' }) as PromiseLike<unknown>, 'bad-arg', /a deriver's write/, 'a marked write'],
  ]
  for (const v of ['row', 'Session', true, 1, null, undefined, {}]) {
    cases.push([f.set([k], 1, { while: v }), 'bad-arg', /Give while: 'session'/, `while: ${String(v)}`])
    cases.push([f.batch([{ key: [k], value: 1, while: v }]), 'bad-arg', /Give while: 'session'/, `an item's while: ${String(v)}`])
  }
  for (const [h, code, hint, what] of cases) {
    const e = await fails(h)
    assert.deepEqual([e.code, e.outcome], [code, 'refused'], what)
    assert.match(e.hint, hint, what)
  }
  // On a stream its caller gave: no lease covers it (client DESIGN 2.4).
  const res = s.client.resource('orders', [])
  const given = s.client.write(res, [k], 'update', 1, { while: 'session' }, { stream: s.client.stream(0x77n, false), number: 1n })
  assert.ok(given instanceof FeroError && given.code === 'bad-arg' && /no lease covers/.test(given.hint))
  const marked = s.client.write(res, [k], 'update', 1, { while: 'session' }, { stream: s.client.stream(MARK_STREAM | 9n), number: 1n })
  assert.ok(marked instanceof FeroError && marked.code === 'bad-arg' && /no lease covers/.test(marked.hint))
  await settle()
  assert.equal(s.kind('write').length, n, 'nothing sent')
  // A client with no lease ties nothing.
  const plain = new Script()
  const g = await opened(plain)
  const m = plain.kind('write').length
  for (const h of [g.set([k], 1, { while: 'session' }), (g.data as Any)[k].set(1, { while: 'session' }), g.batch([{ key: [k], value: 1, while: 'session' }, { key: [k, 'a'], value: 2 }])]) {
    const e = await fails(h)
    assert.equal(e.code, 'bad-arg')
    assert.match(e.hint, /with its lease/)
  }
  await settle()
  assert.equal(plain.kind('write').length, m, 'nothing sent')
})

test('T3: a tied write waits until its session\'s register is done, and so does what its stream sends after it in its slot; then they go in the order made (5.17 pick 2; presence-rows.5)', async () => {
  const { s, f } = await leased(true)
  const [reg] = leaseAsks(s) as [Got]
  assert.equal(reg.answered, false, 'the register is out')
  const k = keyIn(0)
  const other = keyIn(1)
  const before = f.set([k], 0)
  const tied = f.set([k], 1, { while: 'session' })
  const behind = f.set([k, 'a'], 2)
  const elsewhere = f.set([other], 3)
  const tiedBatch = f.batch([{ key: [other, 'b'], value: 1 }, { key: [other], value: 4, while: 'session' }])
  s.pump()
  await settle()
  // The write before the tied one and the one in another group go; the tied one and the one after it in its slot wait.
  const out = writes(s)
  assert.deepEqual(out.map((g) => writeOf(g).change.rows[0]), [k, other], 'only the untied writes outside the wait went')
  assert.deepEqual(s.client.open.filter((a) => a.state === 'lease').length, 3, 'the tied write, the one behind it and the tied batch wait')
  assert.equal(s.client.waits(), true)
  // Not even a while later: a write waits for the register, not for a time.
  s.tick(2_000)
  assert.equal(writes(s).some((g) => writeOf(g).tie === true || writeOf(g).change.path[0] === 'a'), false, 'a write went before its register was done')
  const latest = (g: Got): Got => writes(s).findLast((x) => x.ask.callId === g.ask.callId) as Got
  await answer(s, latest(out[0] as Got), { code: 0, version: { epoch: 0, seq: 1 } })
  await answer(s, latest(out[1] as Got), { code: 0, version: { epoch: 0, seq: 2 } })
  assert.equal(await settled(before), true)
  assert.equal(await settled(elsewhere), true)
  // The register's done: each goes, in the order made, with the session's numbers rising.
  const from = s.got.length
  await answer(s, leaseAsks(s).at(-1) as Got, { code: 0, version: { epoch: 0, seq: 3 } })
  s.pump()
  await settle()
  const then = writes(s, from)
  assert.equal(then.length, 3)
  const [t, b, tb] = then as [Got, Got, Got]
  assert.deepEqual([writeOf(t).tie, writeOf(b).tie, t.ask.numbers.stream, b.ask.numbers.stream], [true, undefined, s.client.session.id, s.client.session.id])
  assert.ok((t.ask.numbers.number as number) < (b.ask.numbers.number as number), 'the tied write goes before the one made after it')
  assert.equal(b.ask.numbers.before, t.ask.numbers.number, 'the one behind names the tied one as its number before: no gap')
  assert.deepEqual([tb.ask.more?.length, tb.ask.more?.[0]?.kind === 'write' ? tb.ask.more[0].write.tie : null], [1, true], 'the tied batch')
  for (const g of then) await answer(s, g, { code: 0, version: { epoch: 0, seq: 9 } })
  for (const h of [tied, behind, tiedBatch]) assert.equal(await settled(h), true)
  // Once registered, a tied write goes at once.
  f.set([k], 5, { while: 'session' })
  s.pump()
  assert.equal(writeOf(s.last()).tie, true)
  assert.equal(s.client.open.filter((a) => a.state === 'lease').length, 0)
})

test('T3: a tied write that waits for its register past 10 s ends timeout, refused, never sent, and frees what waited behind it', async () => {
  const { s, f } = await leased(true)
  const k = keyIn(0)
  const tied = f.set([k], 1, { while: 'session' })
  const behind = f.set([k, 'a'], 2)
  s.pump()
  assert.equal(writes(s).length, 0)
  s.tick(10_000)
  const e = await fails(tied)
  assert.deepEqual([e.code, e.outcome], ['timeout', 'refused'])
  assert.deepEqual([(await fails(behind)).code], ['timeout'], 'made in the same turn, it waited as long')
  assert.equal(writes(s).length, 0, 'neither was sent')
  assert.equal(s.client.open.filter((a) => a.state === 'lease').length, 0)
})

test('T4: at a lapse, a tied write that never left goes under the new session, with its numbers, and waits for its register; a write that left goes on under the old one (5.17 pick 2; client-sessions.5)', async () => {
  const { s, f } = await leased()
  s.auto.writes = false
  const old = s.client.session
  const k = keyIn(0)
  // One tied write left before the lapse.
  const sent = f.set([k], 0, { while: 'session' })
  s.pump()
  const [gone] = writes(s) as [Got]
  assert.equal(gone.ask.numbers.stream, old.id)
  s.tick(1_000)
  const renew = leaseAsks(s).at(-1) as Got
  // In the turn of the lapse, before any drain: a tied write and a plain one, made, not sent.
  const tied = f.set([k], 1, { while: 'session' })
  const plain = f.set([k, 'a'], 2)
  s.reply(renew, { code: 50, current: { epoch: 0, seq: 9 } })
  s.flush()
  assert.notEqual(s.client.session, old, 'the lapse made a new session')
  s.pump()
  await settle()
  const fresh = s.client.session
  // The plain write goes under the old session, its number before passing over the moved one's.
  const after = writes(s).filter((g) => g.ask.callId !== gone.ask.callId || g.ask.numbers.stream !== old.id)
  const p = after.find((g) => writeOf(g).change.path.length === 1) as Got
  assert.ok(p !== undefined, 'the plain write went')
  assert.equal(p.ask.numbers.stream, old.id)
  assert.equal(p.ask.numbers.before, gone.ask.numbers.number, 'the moved write\'s old number is a hole')
  assert.equal(after.some((g) => writeOf(g).tie === true && g.ask.numbers.stream !== fresh.id), false, 'a tied write went under the old session')
  assert.equal(after.filter((g) => writeOf(g).tie === true).length, 0, 'the moved write waits for the new register')
  const reg = leaseAsks(s).at(-1) as Got
  assert.equal(reg.ask.numbers.stream, fresh.id)
  await answer(s, reg, { code: 0, version: { epoch: 0, seq: 10 } })
  s.pump()
  await settle()
  const moved = writes(s).filter((g) => writeOf(g).tie === true && g.ask.numbers.stream === fresh.id)
  assert.equal(moved.length, 1)
  const m = moved[0] as Got
  assert.deepEqual([m.ask.numbers.number, m.ask.numbers.before, m.ask.copy], [1, 0, 0], 'the new session\'s first number, as a first copy')
  await answer(s, m, { code: 0, version: { epoch: 0, seq: 11 } })
  const ack = (await tied) as { attempt: string }
  assert.equal(ack.attempt, `${streamHex(fresh.id)}-${m.ask.callId}`, 'its Ack names it under the new session')
  // The write that left goes on under its own session, to its own answer.
  s.tick(2_100)
  const again = writes(s).filter((g) => g.ask.callId === gone.ask.callId && g.ask.numbers.stream === old.id)
  assert.ok(again.length >= 2, 'the write that left went again under the old session')
  await answer(s, again.at(-1) as Got, { code: 60 })
  assert.equal((await fails(sent)).code, 'lapsed')
  await answer(s, writes(s).findLast((g) => g.ask.callId === p.ask.callId && g.ask.numbers.stream === old.id) as Got, { code: 0, version: { epoch: 0, seq: 12 } })
  assert.equal(await settled(plain), true)
})

test('T4: a register that gets no done takes a new session a span later, and the tied writes that waited go under it', async () => {
  const { s, f } = await leased(true)
  const [reg] = leaseAsks(s) as [Got]
  const old = s.client.session
  const k = keyIn(0)
  const tied = f.set([k], 1, { while: 'session' })
  const behind = f.set([k, 'a'], 2)
  s.pump()
  await answer(s, reg, { code: 75 })
  s.tick(1_000)
  const fresh = s.client.session
  assert.notEqual(fresh, old)
  // The write behind went under the old session at once: nothing ties it to a register.
  const b = writes(s).find((g) => writeOf(g).change.path.length === 1) as Got
  assert.ok(b !== undefined)
  assert.deepEqual([b.ask.numbers.stream, b.ask.numbers.before], [old.id, 0], 'its number before passes over the moved one\'s')
  assert.equal(writes(s).some((g) => writeOf(g).tie === true), false, 'the tied write waits for the new register')
  const reg2 = leaseAsks(s).at(-1) as Got
  assert.equal(reg2.ask.numbers.stream, fresh.id)
  await answer(s, reg2, { code: 0, version: { epoch: 0, seq: 4 } })
  s.pump()
  await settle()
  const t = writes(s).find((g) => writeOf(g).tie === true) as Got
  assert.deepEqual([t.ask.numbers.stream, t.ask.numbers.number], [fresh.id, 1])
  await answer(s, t, { code: 0, version: { epoch: 0, seq: 5 } })
  await answer(s, b, { code: 0, version: { epoch: 0, seq: 6 } })
  for (const h of [tied, behind]) assert.equal(await settled(h), true)
})

test('T5: while no tied write waits, a register\'s done asks for no drain, so a client that ties nothing steps as before ties', async () => {
  const { s } = await leased(true)
  const [reg] = leaseAsks(s) as [Got]
  s.drive = false
  assert.equal(s.woken, false)
  s.reply(reg, { code: 0, version: { epoch: 0, seq: 1 } })
  s.flush()
  await settle()
  assert.equal(s.woken, false, 'the register\'s done asked for a drain')
})
