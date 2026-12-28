// An attempt's numbers, its call id and its text (client DESIGN 2.6, 2.7; SHAPES 2 and 7.5): each
// stream's own, a stream the caller gives, and a new life.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { SESSIONS } from '../src/opens.ts'
import { GAP_MS } from '../src/attempts.ts'
import { FeroError, streamHex } from '../src/error.ts'
import { type Ack, type Handle } from '../src/handle.ts'
import { MARK_STREAM } from '../src/codec/record.ts'
import { slotOfText } from '../src/codec/slot.ts'
import { answer, codeOf, keyIn, manual, opened, rejection, Script, sent, settle, settled, type Any, type Got } from './script.ts'

// ---- Numbers ----

test('each client takes a new session id (client-sessions.2)', () => {
  const a = new Script().client.session.id
  const b = new Script().client.session.id
  assert.notEqual(a, b)
  assert.equal(a & MARK_STREAM, 0n, 'bit 63 is clear')
})

test('the floor is the lowest open number (stream-numbers.9)', async () => {
  const { s, f } = await manual()
  const k = keyIn(0)
  const w1 = f.set([k, 'a'], 1)
  f.set([k, 'b'], 2)
  await settle()
  assert.deepEqual(s.got.slice(-2).map((g) => g.ask.numbers.floor), [1, 1])
  await answer(s, s.got[s.got.length - 2]!, { version: { epoch: 0, seq: 1 } })
  await w1
  f.set([k, 'c'], 3)
  await settle()
  assert.deepEqual([s.last().ask.numbers.number, s.last().ask.numbers.floor, s.last().ask.numbers.before], [3, 2, 2])
})

test('two resources keep their own numbers in a slot: a write to the second names 0 before it', async () => {
  const s = new Script()
  const f = await opened(s)
  const u = await opened(s, 'users')
  s.auto.writes = false
  const k = keyIn(0)
  f.set([k], 1)
  await settle()
  await answer(s, s.last(), { version: { epoch: 0, seq: 1 } })
  const h = u.set([k], 2)
  await settle()
  const n = s.got.length
  assert.deepEqual([s.last().ask.numbers.number, s.last().ask.numbers.before, s.last().ask.numbers.floor], [1, 0, 1], 'users\' first write to the slot')
  await answer(s, s.last(), { version: { epoch: 0, seq: 1 } })
  assert.equal((await h).key[0], k)
  assert.deepEqual(sent(s, n), [])
})

test('each resource\'s asks carry its own resource id (field 3)', async () => {
  const s = new Script()
  const f = await opened(s)
  const u = await opened(s, 'users')
  await f.set([keyIn(0)], 1)
  const a = s.last().ask.resource
  await u.set([keyIn(0)], 1)
  const b = s.last().ask.resource
  assert.deepEqual([a[0], b[0]], [s.idOf('orders')[0], s.idOf('users')[0]])
  assert.notEqual(a[0], b[0])
  assert.notEqual(b[0], s.idOf(SESSIONS)[0])
})

test('gap sends again only the lower open writes of the same resource\'s stream', async () => {
  const s = new Script()
  const f = await opened(s)
  const u = await opened(s, 'users')
  s.auto.writes = false
  const k = keyIn(0)
  f.set([k], 1)
  u.set([k, 'a'], 2)
  u.set([k, 'b'], 3)
  await settle()
  const [, u1, u2] = s.got.slice(-3)
  const n = s.got.length
  await answer(s, u2!, { code: 144 })
  s.tick(GAP_MS)
  assert.deepEqual(s.got.slice(n).map((g) => [g.ask.check?.name ?? null, g.ask.resource[0], g.ask.numbers.number]), [[null, u1!.ask.resource[0], 1], [null, u1!.ask.resource[0], 2]])
})

// ---- Call ids (V5-49) ----

test('the call id counts every attempt of the stream, across its resources, and each copy\'s field 19 is its attempt\'s (SHAPES 7.5 field 19)', async () => {
  const s = new Script()
  const f = await opened(s)
  const u = await opened(s, 'users')
  s.auto.writes = false
  s.auto.calls = false
  const hex = streamHex(s.client.session.id)
  // The first attempt waits on a link still dialing while the later ones go first.
  s.hold.add('b')
  const parked = f.set([keyIn(1)], 1)
  const hs = [u.set([keyIn(0)], 1), f.set([keyIn(0)], 2), u.set([keyIn(0)], 3)]
  const c = (u.data as Any)[keyIn(0)].ping(1) as Handle<unknown>
  await settle()
  s.up(s.linkTo('b'))
  await settle()
  const byId = new Map<number, Got>()
  for (const g of s.got.filter((x) => x.ask.kind !== 'hint')) {
    await answer(s, g, g.ask.kind === 'call' ? { result: null } : { version: { epoch: 0, seq: g.ask.callId } })
    byId.set(g.ask.callId, g)
  }
  const texts = (await Promise.all([parked, ...hs])).map((a) => a.attempt)
  await c
  assert.deepEqual(texts, [1, 2, 3, 4].map((n) => `${hex}-${n}`), 'one count for the stream, whatever the resource')
  assert.deepEqual([...byId.keys()].sort(), [1, 2, 3, 4, 5], 'each ask\'s field 19 is its attempt\'s call id')
  assert.equal(byId.get(1)!.address, 'b', 'the parked attempt kept its call id, taken at issue')
  assert.equal(byId.get(5)!.ask.kind, 'call')
})

test('each copy carries its attempt\'s call id in field 19, the same on every copy; a hint carries 0 (SHAPES 7.5 field 19)', async () => {
  const { s, f } = await manual()
  const k = keyIn(0)
  const h = f.set([k], 1)
  await settle()
  const first = s.last()
  await answer(s, first, { code: 91 })
  s.tick(s.client.span)
  const again = s.last()
  assert.notEqual(again, first, 'the write went again')
  const c = (f.data as Any)[k].ping(1) as Handle<unknown>
  await settle()
  const call = s.last()
  assert.equal(call.ask.kind, 'call')
  assert.deepEqual([first.ask.copy, first.ask.callId, again.ask.copy, again.ask.callId, call.ask.callId], [0, 1, 1, 1, 2])
  const hints = s.kind('hint')
  assert.ok(hints.length > 0, 'the open sent a hint')
  assert.ok(hints.every((g) => g.ask.callId === 0), 'a hint\'s call id is 0')
  await answer(s, again, { version: { epoch: 0, seq: 1 } })
  await answer(s, call, { result: null })
  await h
  await c
})

test('an attempt\'s text is its stream in hex and its call id, its count of attempts from 1, a root call\'s too (SHAPES 2)', async () => {
  const s = new Script()
  const f = await opened(s)
  await f.set([keyIn(0)], 1)
  await f.set([keyIn(1)], 1)
  const ack = await f.set([keyIn(0)], 2)
  const hex = streamHex(s.client.session.id)
  assert.equal(hex.length, 16)
  assert.equal(ack.attempt, `${hex}-3`)
  s.auto.writes = false
  const h = f.set([keyIn(0)], 3)
  await settle()
  await answer(s, s.last(), { code: 19 })
  const e = await rejection(h) as FeroError
  assert.deepEqual([e.code, e.attempt], ['invalid', `${hex}-4`])
  s.auto.calls = false
  const root = (f.data as Any).ping(1) as Handle<unknown>
  await settle()
  assert.deepEqual([s.last().ask.rows, s.last().ask.numbers.number], [[], 0])
  await answer(s, s.last(), { code: 22 })
  const r = await rejection(root) as FeroError
  assert.deepEqual([r.code, r.attempt], ['no-such-method', `${hex}-5`])
})

// ---- A stream the caller gives ----

test('a caller-supplied stream: its numbers rise and skip, and before names the last made (stream-numbers.2)', async () => {
  const { s, res } = await manual()
  const st = s.client.stream(0x77n)
  const k = keyIn(0)
  s.client.write(res, [k], 'update', 1, undefined, { stream: st, number: 5n })
  s.client.write(res, [k], 'update', 2, undefined, { stream: st, number: 9n })
  await settle()
  assert.deepEqual(s.got.slice(-2).map((g) => [g.ask.numbers.stream, g.ask.numbers.number, g.ask.numbers.before]), [[0x77n, 5, 0], [0x77n, 9, 5]])
  assert.throws(() => s.client.write(res, [k], 'update', 3, undefined, { stream: st, number: 9n }), RangeError)
})

test('a deriver\'s stream passes over no hole: a write made after one that left no record names it, so it cannot land first (stream-numbers.2)', async () => {
  // Each stream has a write out, and its answer, a refusal that leaves no record, is read in the
  // turn that sends the stream's next write.
  for (const [id, before] of [[0x79n, 0n], [MARK_STREAM | 0x79n, 256n]] as const) {
    const { s, res } = await manual()
    const st = s.client.stream(id)
    const k = keyIn(0)
    const first = s.client.write(res, [k], 'update', 1, undefined, { stream: st, number: 256n }) as Handle<Ack>
    await settle()
    const g = s.last()
    s.client.write(res, [k], 'update', 2, undefined, { stream: st, number: 512n })
    s.reply(g, { code: 71 })
    s.flush()
    await settle()
    assert.deepEqual(await codeOf(first), ['disk-full', 'refused'])
    assert.deepEqual([s.last().ask.numbers.number, s.last().ask.numbers.before].map(BigInt), [512n, before])
  }
})

test('a caller-supplied stream: unknown sends the write again with the same number', async () => {
  const { s, res } = await manual()
  const st = s.client.stream(0x78n)
  s.client.write(res, [keyIn(1)], 'update', 1, undefined, { stream: st, number: 4n })
  await settle()
  const n = s.got.length
  await answer(s, s.last(), { code: 91 })
  s.tick(s.client.span)
  assert.deepEqual(sent(s, n), [[4, 1, 'b']])
})

test('a caller\'s number on a plain stream is refused at issue from 2^53, so no drain throws; a mark stream takes it', async () => {
  const { s, res } = await manual()
  const st = s.client.stream(0x7cn)
  assert.throws(() => s.client.write(res, [keyIn(0)], 'update', 1, undefined, { stream: st, number: 2n ** 53n }), /below 2\^53/)
  assert.throws(() => s.client.write(res, [keyIn(0)], 'update', 1, undefined, { stream: st, number: 2n ** 64n - 1n }), /below 2\^53/)
  assert.doesNotThrow(() => s.tick(s.client.span + 1))
  assert.equal(s.client.open.length, 0, 'nothing was issued')
  s.client.write(res, [keyIn(0)], 'update', 1, undefined, { stream: st, number: 2n ** 53n - 1n })
  await settle()
  assert.equal(s.last().ask.numbers.number, 2 ** 53 - 1)
  const d = s.client.stream(MARK_STREAM | 9n)
  s.client.write(res, [keyIn(0)], 'update', 1, undefined, { stream: d, number: 2n ** 60n })
  await settle()
  assert.equal(s.last().ask.numbers.number, 2n ** 60n)
})

test('one id, one stream: a second stream or a new life on an id the client holds is refused, so no two attempts share a text (SHAPES 2)', async () => {
  const { s, res } = await manual()
  const st = s.client.stream(0x7bn)
  const k = keyIn(0)
  s.client.write(res, [k], 'update', 1, undefined, { stream: st, number: 5n })
  await settle()
  assert.throws(() => s.client.stream(0x7bn), /held by another stream/)
  assert.throws(() => s.client.stream(s.client.session.id), /held by another stream/, 'the session\'s id')
  const other = s.client.stream(0x7cn)
  assert.throws(() => st.newLife(0x7cn), /a new life takes a new id/)
  assert.throws(() => st.newLife(-1n), /8 bytes/)
  assert.throws(() => st.newLife(2n ** 64n), /8 bytes/)
  // A refused new life leaves the stream and the client's ids as they were.
  assert.deepEqual([st.id, st.life, st.open('orders', slotOfText(k))], [0x7bn, 0, [5n]])
  assert.throws(() => s.client.stream(0x7bn), /held by another stream/, 'the id is still held')
  s.client.write(res, [k], 'update', 2, undefined, { stream: st, number: 6n })
  await settle()
  assert.deepEqual([s.last().ask.numbers.stream, s.last().ask.numbers.before, s.last().ask.callId], [0x7bn, 5, 2], 'its numbers and count kept')
  st.newLife(0x7dn)
  assert.throws(() => s.client.stream(0x7dn), /held by another stream/, 'the new life holds its new id')
  assert.doesNotThrow(() => s.client.stream(0x7bn), 'the old id is free once its stream moved on')
  s.client.write(res, [k], 'update', 1, undefined, { stream: other, number: 1n })
  await settle()
  assert.deepEqual([s.last().ask.numbers.stream, s.last().ask.callId], [0x7cn, 1])
})

test('a stream another client made is refused at issue: its ids and its lives are that client\'s', async () => {
  const { s, res } = await manual()
  const b = new Script()
  const foreign = b.client.stream(0x55n)
  const deriver = b.client.stream(MARK_STREAM | 0x55n)
  assert.throws(() => s.client.write(res, [keyIn(0)], 'update', 1, undefined, { stream: foreign, number: 1n }), /did not make/)
  assert.throws(() => s.client.mark(res, deriver, 3000, 1n), /did not make/)
  await settle()
  assert.deepEqual([s.kind('write').length, s.client.open.length, foreign.calls, foreign.open('orders', slotOfText(keyIn(0)))], [0, 0, 0, []], 'nothing was issued or taken')
})

test('a stream\'s call ids end below 2^53 in one life: the next attempt is refused at issue, so no drain throws', async () => {
  const { s, res } = await manual()
  const st = s.client.stream(0x7en)
  st.calls = 2 ** 53 - 2
  const h = s.client.write(res, [keyIn(0)], 'update', 1, undefined, { stream: st, number: 1n }) as Handle<Ack>
  await settle()
  assert.equal(s.last().ask.callId, 2 ** 53 - 1)
  await answer(s, s.last(), { version: { epoch: 0, seq: 1 } })
  assert.equal((await h).attempt, `${streamHex(0x7en)}-9007199254740991`, 'the call id in decimal')
  assert.throws(() => s.client.write(res, [keyIn(0)], 'update', 2, undefined, { stream: st, number: 2n }), /below 2\^53/)
  assert.deepEqual(st.open('orders', slotOfText(keyIn(0))), [], 'the refused write took no number')
  assert.doesNotThrow(() => s.tick(s.client.span + 1))
  st.newLife(0x7fn)
  s.client.write(res, [keyIn(0)], 'update', 2, undefined, { stream: st, number: 1n })
  await settle()
  assert.equal(s.last().ask.callId, 1, 'a new life counts from 1 again')
})

// ---- A new life ----

test('a new life: each slot\'s first ask names 0 before it (stream-numbers.3)', async () => {
  const { s, res } = await manual()
  const st = s.client.stream(0x79n)
  const k = keyIn(0)
  const h = s.client.write(res, [k], 'update', 1, undefined, { stream: st, number: 5n }) as Handle<Ack>
  await settle()
  await answer(s, s.last(), { version: { epoch: 0, seq: 1 } })
  await h
  st.newLife(0x7an)
  s.client.write(res, [k], 'update', 2, undefined, { stream: st, number: 7n })
  await settle()
  assert.deepEqual([s.last().ask.numbers.stream, s.last().ask.numbers.number, s.last().ask.numbers.before], [0x7an, 7, 0])
})

test('a new life ends the old life\'s open asks unknown: none goes out under the new id, and a number given again is new', async () => {
  const { s, res } = await manual()
  const st = s.client.stream(0x77n)
  const k = keyIn(0)
  const h = s.client.write(res, [k], 'update', 1, undefined, { stream: st, number: 5n }) as Handle<Ack>
  await settle()
  st.newLife(0x99n)
  assert.deepEqual(await codeOf(h), ['unknown', 'unknown'], 'its copy left, so it may have committed')
  assert.equal((await rejection(h) as FeroError).attempt, `${streamHex(0x77n)}-1`, 'the old life\'s id and call id')
  s.tick(s.client.span)
  assert.equal(s.got.filter((g) => g.ask.numbers.stream === 0x99n).length, 0, 'the old life\'s write never goes under the new id')
  const h2 = s.client.write(res, [k], 'update', 2, undefined, { stream: st, number: 5n }) as Handle<Ack>
  await settle()
  assert.deepEqual([s.last().ask.numbers.stream, s.last().ask.numbers.number, s.last().ask.copy, s.last().ask.numbers.before, s.last().ask.numbers.floor], [0x99n, 5, 0, 0, 5])
  await answer(s, s.last(), { version: { epoch: 0, seq: 1 } })
  assert.equal(await settled(h2), true)
})

test('a new life before any copy left ends the old life\'s ask refused: it cannot have committed (2.7)', async () => {
  const { s, res } = await manual()
  const st = s.client.stream(0x7dn)
  const h = s.client.write(res, [keyIn(0)], 'update', 1, undefined, { stream: st, number: 5n }) as Handle<Ack>
  st.newLife(0x7en)
  assert.deepEqual(await codeOf(h), ['unknown', 'refused'])
  await settle()
  assert.equal(s.kind('write').length, 0, 'no copy went out')
})

test('a new life counts its attempts from 1 again (SHAPES 7.5 field 19)', async () => {
  const { s, res } = await manual()
  s.auto.writes = true
  const st = s.client.stream(0x7bn)
  const k = keyIn(0)
  await (s.client.write(res, [k], 'update', 1, undefined, { stream: st, number: 1n }) as Handle<Ack>)
  const a2 = await (s.client.write(res, [k], 'update', 1, undefined, { stream: st, number: 2n }) as Handle<Ack>)
  assert.equal(a2.attempt, `${streamHex(0x7bn)}-2`)
  st.newLife(0x7cn)
  const b1 = await (s.client.write(res, [k], 'update', 1, undefined, { stream: st, number: 1n }) as Handle<Ack>)
  assert.equal(b1.attempt, `${streamHex(0x7cn)}-1`)
})

test('a caller\'s stream may start a new life under its own id: numbers forgotten, old attempts ended, its count of attempts going on (2.15)', async () => {
  const { s, res } = await manual()
  const st = s.client.stream(MARK_STREAM | 0x77n)
  const k = keyIn(0)
  const a = s.client.write(res, [k], 'update', 1, undefined, { stream: st, number: 300n }) as Handle<Ack>
  await settle()
  assert.equal(s.last().ask.callId, 1)
  st.newLife(MARK_STREAM | 0x77n)
  assert.deepEqual(await codeOf(a), ['unknown', 'unknown'], 'the old life\'s open attempt ends')
  s.client.write(res, [k], 'update', 2, undefined, { stream: st, number: 300n })
  await settle()
  const ask = s.last().ask
  assert.deepEqual([ask.numbers.stream, ask.numbers.number, ask.numbers.before, ask.callId], [MARK_STREAM | 0x77n, 300n, 0n, 2], 'the same number again, 0 before it, the next call id')
  assert.equal(st.life, 1)
  // A session's new life takes a new id.
  assert.throws(() => s.client.session.newLife(s.client.session.id), /a session's new life takes a new id/)
})
