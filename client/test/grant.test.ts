// The grant for writes (spec/SURFACE.md 5.19 picks 7, 8 and 10; admission-credits.1 and .2): a
// group keeps at most its grant of writes out, 256 until a server hands one; past it a write
// waits, and so does each later attempt of its stream, resource and slot; one that waits past its
// deadline ends `timeout`, never sent. C5 to C7.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { GRANT_FIRST, WRITE_MS } from '../src/attempts.ts'
import { GAP } from '../src/codec/code.ts'
import { MARK_STREAM } from '../src/codec/record.ts'
import { slotOfText } from '../src/codec/slot.ts'
import { FeroError } from '../src/error.ts'
import { SESSIONS } from '../src/opens.ts'
import { fails, granted, keyIn, opened, Script, settle, settled, type Any } from './script.ts'

const done = (seq: number): { code: number, version: { epoch: number, seq: number } } => ({ code: 0, version: { epoch: 0, seq } })

test('C5: a group keeps at most its grant out, 256 until a server hands one, then the last one handed; a lower grant recalls none, a higher lets the waiting go at once; another group\'s writes go on (admission-credits.1)', async () => {
  const s = new Script()
  const f = await opened(s)
  s.auto.writes = false
  const [k0, k1] = [keyIn(0), keyIn(1)]
  assert.equal(GRANT_FIRST, 256)
  for (let i = 0; i < GRANT_FIRST + 2; i++) void f.set([k0], i)
  await settle()
  assert.equal(s.kind('write').length, GRANT_FIRST, '256 out to group 0, two wait')
  void f.set([k1], 'another group')
  await settle()
  assert.equal(s.kind('write').length, GRANT_FIRST + 1, 'group 1 is not held')
  const sent = s.kind('write')
  // A grant of 2: the writes out stay out, and none goes until fewer than 2 are.
  s.reply(sent[0]!, { ...done(1), grant: 2 })
  s.flush()
  await settle()
  assert.equal(s.kind('write').length, GRANT_FIRST + 1, '255 out, past a grant of 2')
  for (let i = 1; i < GRANT_FIRST - 1; i++) s.reply(sent[i]!, done(i + 1))
  s.flush()
  await settle()
  assert.equal(s.kind('write').length, GRANT_FIRST + 2, 'one out, so the oldest waiting goes')
  assert.equal(s.last().ask.numbers.number, GRANT_FIRST + 1)
  // A grant of 512 with the next answer: the last waiting goes.
  s.reply(sent[GRANT_FIRST - 1]!, { ...done(GRANT_FIRST), grant: 512 })
  s.flush()
  await settle()
  assert.equal(s.kind('write').length, GRANT_FIRST + 3)
  assert.equal(s.last().ask.numbers.number, GRANT_FIRST + 2)
})

test('C5: a marked write counts against the grant; a call and a bare mark do not, and the lease\'s writes are fero\'s own (admission-credits.1)', async () => {
  const s = new Script({ lease: true, sessionMs: 3_000 })
  const f = await opened(s)
  await granted(s, f, 0, 1)
  const n = s.kind('write').length
  const k = keyIn(0)
  const res = s.client.resource('orders', [])
  // A write made 1 ms after the register goes again after its renew, whatever span was drawn.
  s.tick(1)
  const st = s.client.stream(MARK_STREAM | 0x31n)
  const marked = s.client.write(res, [k], 'update', 1, undefined, { stream: st, number: 1n })
  const waits = s.client.write(res, [k], 'update', 2, undefined, { stream: st, number: 2n })
  assert.ok(!(marked instanceof FeroError) && !(waits instanceof FeroError))
  await settle()
  assert.equal(s.kind('write').length - n, 1, 'the marked write takes the one place, the next waits')
  const other = s.client.stream(MARK_STREAM | 0x32n)
  const mark = s.client.mark(res, other, slotOfText(keyIn(0, 1)), 1n)
  assert.ok(!(mark instanceof FeroError))
  const call = (f.data as Any)[keyIn(0, 1)].m(1)
  s.tick(999)
  await settle()
  assert.equal(s.kind('write').length - n, 3, 'the bare mark goes, and the lease\'s renew')
  assert.equal(s.last().ask.item?.kind, 'write', 'the renew')
  assert.equal(await settled(call), true, 'the call goes, and is answered')
})

test('C6: behind a write that waits for its grant, each later attempt of its stream, resource and slot waits, a call too, and they go in the order made, each write when a place frees; a call in another slot goes (admission-credits.1)', async () => {
  const s = new Script()
  const f = await opened(s)
  await granted(s, f, 0, 1)
  const n = s.got.length
  const data = f.data as Any
  const k = keyIn(0)
  void f.set([k], 'a')
  void f.set([k], 'b')
  const c = data[k].m(1)
  void f.set([k], 'd')
  const elsewhere = data[keyIn(0, 1)].m(2)
  await settle()
  const got = (): string[] => s.got.slice(n).map((g) => `${g.ask.kind} ${g.ask.numbers.number}`)
  assert.deepEqual(got(), ['write 1', 'call 1'], 'a goes, and the call in another slot; b, its call and d wait')
  assert.equal(await settled(elsewhere), true)
  assert.equal(await settled(c), false)
  s.reply(s.got[n]!, done(2))
  s.flush()
  await settle()
  assert.deepEqual(got(), ['write 1', 'call 1', 'write 2', 'call 3'], 'a\'s place goes to b, and the call behind it with it; d waits for a place')
  s.reply(s.got[n + 2]!, done(3))
  s.flush()
  await settle()
  assert.deepEqual(got(), ['write 1', 'call 1', 'write 2', 'call 3', 'write 4'])
  // Each went after the numbers below it, so none met gap: each names the one before.
  assert.deepEqual(s.got.slice(n + 2).map((g) => g.ask.numbers.before), [1, 2, 3])
})

test('C7: a write that waits for its grant past 10 s ends timeout, refused, never sent, and its number is a hole; the write after it goes as if it never was (admission-credits.2)', async () => {
  const s = new Script()
  const f = await opened(s)
  await granted(s, f, 0, 1)
  const n = s.kind('write').length
  const k = keyIn(0)
  void f.set([k], 'a')
  const b = f.set([k], 'b')
  await settle()
  s.tick(WRITE_MS - 1)
  await settle()
  assert.equal(await settled(b), false, 'not yet')
  s.tick(1)
  const e = await fails(b)
  assert.deepEqual([e.code, e.outcome, e.message.endsWith('never sent within 10 s')], ['timeout', 'refused', true])
  // a's latest copy, which went again with no answer meanwhile.
  s.reply(s.kind('write').filter((g) => g.ask.numbers.number === 1).at(-1)!, done(2))
  s.flush()
  await settle()
  const c = f.set([k], 'c')
  await settle()
  const sent = s.kind('write').slice(n).filter((g) => g.ask.numbers.number !== 1)
  assert.deepEqual(sent.map((g) => [g.ask.numbers.number, g.ask.numbers.before]), [[3, 1]], 'b never sent; c names a before it')
  assert.equal(await settled(c), false)
})

test('C5: a higher grant on an answer that ends nothing lets the waiting go at once: a gap keeps its write out, and two writes waiting go (admission-credits.1)', async () => {
  const s = new Script()
  const f = await opened(s)
  await granted(s, f, 0, 1)
  const n = s.kind('write').length
  void f.set([keyIn(0)], 'a')
  void f.set([keyIn(0, 1)], 'b')
  void f.set([keyIn(0, 2)], 'c')
  await settle()
  assert.equal(s.kind('write').length - n, 1, 'a out, b and c wait')
  s.reply(s.kind('write')[n]!, { code: GAP, grant: 3 })
  s.flush()
  await settle()
  assert.deepEqual(s.kind('write').slice(n + 1).map((g) => g.ask.item?.kind === 'write' && g.ask.item.write.change.rows[0]), [keyIn(0, 1), keyIn(0, 2)], 'b and c go with the answer, a still out')
})

test('C5: a write holds its place from its first copy: one waiting for its link holds none, and takes one as its copy goes (admission-credits.1)', async () => {
  const s = new Script()
  s.hold.add('b')
  const f = await opened(s)
  s.auto.writes = false
  void f.set([keyIn(1)], 1)
  await settle()
  const [a] = s.client.open.filter((x) => x.resource === 'orders')
  assert.deepEqual([a?.state, a?.place], ['wait', null], 'it waits for group 1\'s leader, with no place')
  s.hold.delete('b')
  s.up(s.linkTo('b'))
  s.pump()
  await settle()
  assert.deepEqual([a?.state, a?.place?.out], ['out', 1], 'its copy went, holding the place')
})

test('C5: a resource ended at its last handle drops its grants: opened again, its groups start at 256 (admission-credits.1)', async () => {
  const s = new Script()
  const f = await opened(s)
  const g = await opened(s, 'totals', { hosts: 'a' })
  await granted(s, f, 0, 1)
  await f.close()
  const again = await opened(s)
  const n = s.kind('write').length
  for (let i = 0; i < 3; i++) void again.set([keyIn(0, i)], i)
  await settle()
  assert.equal(s.kind('write').length - n, 3, 'three out, not the old grant of 1')
  await g.close()
})

test('C5: the lease\'s writes are fero\'s own and take no place: a renew goes while a write to #sessions holds the one place its group grants (admission-credits.1)', async () => {
  const s = new Script({ lease: true, sessionMs: 3_000 })
  s.auto.writes = false
  await opened(s)
  const id = s.idOf(SESSIONS)
  const lease = (): typeof s.got => s.kind('write').filter((g) => g.ask.resource.every((b, i) => b === id[i]))
  const [register] = lease()
  assert.ok(register !== undefined, 'the register')
  s.reply(register, { code: 0, version: { epoch: 0, seq: 1 }, grant: 1 })
  s.flush()
  await settle()
  const item = register.ask.item
  assert.ok(item?.kind === 'write')
  const key = item.write.change.rows[0] as string
  assert.ok(!(s.client.write(s.client.resource(SESSIONS, []), [key], 'update', 9, undefined) instanceof FeroError))
  await settle()
  assert.equal(lease().length, 2, 'the write to #sessions goes')
  s.tick(1_000)
  await settle()
  // By its number: the write before it, still with no answer, may go again in that tick.
  assert.deepEqual([...new Set(lease().map((g) => g.ask.numbers.number))], [1, 2, 3], 'the renew goes, waiting for no grant')
})

test('C6: behind a write that waits for its grant, an attempt of its stream in another slot goes, though its number there is higher (admission-credits.1)', async () => {
  const s = new Script()
  const f = await opened(s)
  await granted(s, f, 0, 1)
  const data = f.data as Any
  const [a, b] = [keyIn(0), keyIn(0, 1)]
  // b's slot reaches number 3, each write answered in turn.
  for (let i = 1; i <= 3; i++) {
    void f.set([b], i)
    await settle()
    s.reply(s.last(), done(i + 1))
    s.flush()
    await settle()
  }
  void f.set([a], 1)
  void f.set([a], 2)
  await settle()
  const calls = s.kind('call').length
  const c = data[b].m(1)
  await settle()
  assert.equal(s.kind('call').length - calls, 1, 'the call in b\'s slot goes: a\'s waiting write is of another slot')
  assert.equal(s.kind('call').at(-1)!.ask.numbers.number, 4)
  assert.equal(await settled(c), true)
})
