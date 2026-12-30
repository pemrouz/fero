// Method calls (client DESIGN 2.2, 2.4): where a call goes, what ends one, its deadline and its
// `timeout` (error-shape.3).
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { NOT_NOW_MS } from '../src/route.ts'
import { AGAIN_MS } from '../src/net.ts'
import { CALL_MS } from '../src/call.ts'
import { FeroError, streamHex } from '../src/error.ts'
import { type Handle } from '../src/handle.ts'
import { answer, codeOf, keyIn, manual, notNow, opened, rejection, Script, sent, settle, type Any, type Reply } from './script.ts'

// ---- Where it goes ----

test('a path call goes to its slot\'s leader; a root call to any linked server, with 0 in its numbers (methods.1)', async () => {
  const s = new Script()
  const f = await opened(s)
  const k = keyIn(1)
  assert.equal(await (f.data as Any)[k].ping(1), 'ping:ok')
  assert.deepEqual([s.last().address, s.last().ask.numbers.number], ['b', 1])
  assert.equal(await (f.data as Any).ping(2), 'ping:ok')
  const root = s.last().ask
  assert.deepEqual([s.last().address, root.numbers.stream, root.numbers.number, root.numbers.floor, root.numbers.before, root.rows], ['a', s.client.session.id, 0, 0, 0, []])
})

test('call(name, arg, opts) is the call by that name, byte for byte, on the root, a row and a field (methods.4)', async () => {
  const one = async (go: (data: Any, k: string) => unknown): Promise<unknown[]> => {
    const s = new Script()
    const f = await opened(s)
    const got = await go(f.data as Any, keyIn(1))
    const { ask, address } = s.last()
    return [got, address, ask.rows, ask.path, ask.numbers.number, ask.call, s.got.length]
  }
  for (const [byName, held] of [
    [(d: Any) => d.ping(1), (d: Any) => d.call('ping', 1)],
    [(d: Any, k: string) => d[k].ping({ n: 1 }), (d: Any, k: string) => d[k].call('ping', { n: 1 })],
    [(d: Any, k: string) => d[k].a.b.ping(), (d: Any, k: string) => d[k].a.b.call('ping')],
    // A name that is no plain word, and one of fero's, which no server declares.
    [(d: Any, k: string) => d[k]['a b'](2, {}), (d: Any, k: string) => d[k].call('a b', 2, {})],
  ] as const) assert.deepEqual(await one(held), await one(byName))
})

test('call() given a name that is not text, or an empty one, is bad-arg with nothing sent; `call` is a verb where it is called alone (methods.4)', async () => {
  const s = new Script()
  const f = await opened(s)
  const from = s.got.length
  for (const odd of [undefined, null, 7, '', ['ping'], (f.data as Any).ping]) {
    const e = await rejection((f.data as Any)[keyIn(0)].call(odd, 1) as Handle<unknown>)
    assert.ok(e instanceof FeroError, String(e))
    assert.deepEqual([e.code, e.outcome, e.key], ['bad-arg', 'refused', [keyIn(0)]])
  }
  assert.equal((await rejection((f.data as Any)['']() as Handle<unknown>) as FeroError).code, 'bad-arg', 'a call of an empty step too')
  assert.equal((await rejection((f.data as Any)[keyIn(0)].call('ping', 1, { once: 'x' }) as Handle<unknown>) as FeroError).code, 'bad-arg', 'its options are checked as a call by name\'s')
  await settle()
  assert.equal(s.got.length, from)
  await (f.data as Any).call.set({ n: 1 })
  assert.deepEqual(await (f.data as Any).call.get(), { n: 1 }, 'a row of that name')
})

test('a wrong method name is sent, and comes back no-such-method', async () => {
  const { s, f } = await manual()
  const c = (f.data as Any).nope(1) as Handle<unknown>
  await settle()
  assert.equal(s.last().ask.call?.method, 'nope')
  await answer(s, s.last(), { code: 22 })
  assert.deepEqual(await codeOf(c), ['no-such-method', 'refused'])
})

test('a call its server refuses bad-path says how a method names its place (call-path.1)', async () => {
  const { s, f } = await manual()
  const c = (f.data as Any).sell(1) as Handle<unknown>
  await settle()
  await answer(s, s.last(), { code: 4 })
  const e = await rejection(c) as FeroError
  assert.deepEqual([e.code, e.outcome], ['bad-path', 'refused'])
  assert.match(e.hint, /^Call it where it is declared: a function on the root, \{ at: 'row', run \} on a row\.$/)
})

test('off the line, a root call refused no-leader with a retry after of 0 waits 50 ms (2.4)', async () => {
  const { s, f } = await manual()
  ;(f.data as Any).ping(1)
  await settle()
  const n = s.got.length
  await answer(s, s.last(), { code: 140, retryAfter: 0 })
  s.tick(NOT_NOW_MS - 1)
  assert.deepEqual(sent(s, n), [])
  s.tick(1)
  assert.deepEqual(sent(s, n).map((x) => [x[0], x[1]]), [[0, 1]])
})

// ---- How it ends ----

test('a call resolves with its result; done and skipped reads as ok', async () => {
  const { s, f } = await manual()
  const k = keyIn(1)
  const a = (f.data as Any)[k].ping({ n: 1 }) as Handle<unknown>
  const b = (f.data as Any)[k].ping(2) as Handle<unknown>
  await settle()
  const [ga, gb] = s.kind('call')
  assert.deepEqual([ga!.ask.rows, ga!.ask.call], [[k], { method: 'ping', arg: { n: 1 } }])
  await answer(s, ga!, { result: { value: 'pong' } })
  await answer(s, gb!, { skipped: true })
  assert.equal(await a, 'pong')
  assert.equal(await b, undefined)
})

test('unknown on a call: final, outcome unknown, and its number a hole (stream-numbers.14)', async () => {
  const { s, f } = await manual()
  const k = keyIn(0)
  const c = (f.data as Any)[k].ping(1) as Handle<unknown>
  await settle()
  const n = s.got.length
  await answer(s, s.last(), { code: 91 })
  assert.deepEqual(await codeOf(c), ['unknown', 'unknown'])
  assert.deepEqual(sent(s, n), [], 'not sent again')
  f.set([k], 2)
  await settle()
  assert.deepEqual([s.last().ask.numbers.number, s.last().ask.numbers.before], [2, 0], 'the call\'s number is a hole')
})

test('a call\'s later copy answered bad-shape: refused, and no hole (V5-50)', async () => {
  const { s, f } = await manual()
  const k = keyIn(0)
  const c = (f.data as Any)[k].ping(1) as Handle<unknown>
  await settle()
  await answer(s, s.last(), { code: 140 })
  await settle()
  s.tick(AGAIN_MS)
  await settle()
  assert.equal(s.last().ask.copy, 1, 'no-leader: the call went again')
  await answer(s, s.last(), { code: 5 })
  assert.deepEqual(await codeOf(c), ['bad-shape', 'refused'])
  f.set([k], 2)
  await settle()
  assert.deepEqual([s.last().ask.numbers.number, s.last().ask.numbers.before], [2, 1])
})

test('a lost link: a call whose copy left is unknown, and its number a hole (stream-numbers.14)', async () => {
  const { s, f } = await manual()
  const k = keyIn(1)
  const c = (f.data as Any)[k].ping(1) as Handle<unknown>
  await settle()
  s.drop(s.linkTo('b'))
  assert.deepEqual(await codeOf(c), ['unknown', 'unknown'])
  assert.equal((await rejection(c) as FeroError).attempt, `${streamHex(s.client.session.id)}-1`)
  f.set([k], 2)
  await settle()
  assert.deepEqual([s.last().ask.numbers.number, s.last().ask.numbers.before], [2, 0])
})

test('a call\'s options are not built yet: { once }, { retry } and any other are bad-arg where issued, nothing sent and no number taken (2.11)', async () => {
  const s = new Script()
  const f = await opened(s)
  const k = keyIn(0)
  const from = s.got.length
  // Called twice with the same once name: before, each went out and the handler ran twice.
  for (const make of [
    () => (f.data as Any)[k].pay(1, { once: 'order-981' }),
    () => (f.data as Any)[k].pay(1, { once: 'order-981' }),
    () => (f.data as Any).ping(1, { once: 'order-981' }),
    () => (f.data as Any)[k].pay(1, { retry: true }),
    () => (f.data as Any)[k].pay(1, { timeout: 5 }),
  ]) {
    const e = await rejection(make() as Handle<unknown>)
    assert.ok(e instanceof FeroError, String(e))
    assert.deepEqual([e.code, e.outcome], ['bad-arg', 'refused'])
    assert.match(e.hint, /^Leave (once|retry|timeout) out of the call: it is not built yet\.$/)
  }
  // A root call names no row: its error's key is empty, and its own, whatever app code did to another's.
  for (let i = 0; i < 2; i++) {
    const e = await rejection((f.data as Any).ping(1, { once: 'order-981' }) as Handle<unknown>) as FeroError
    assert.deepEqual(e.key, [])
    ;(e.key as string[]).push('mine')
  }
  for (const odd of [null, 'order-981', 7]) {
    const e = await rejection((f.data as Any)[k].pay(1, odd) as Handle<unknown>)
    assert.ok(e instanceof FeroError, String(e))
    assert.equal(e.code, 'bad-arg', String(odd))
  }
  await settle()
  assert.equal(s.got.length, from, 'nothing sent')
  // A call with no options, or undefined, or an object with no key, goes as before, and its
  // number is the session's first: the refused calls took none.
  assert.equal(await (f.data as Any)[k].pay(1), 'pay:ok')
  assert.equal(s.last().ask.numbers.number, 1)
  assert.equal(await (f.data as Any)[k].pay(2, undefined), 'pay:ok')
  assert.equal(await (f.data as Any)[k].pay(3, {}), 'pay:ok')
  assert.equal(s.got.length - from, 3)
})

// ---- Its deadline ----

test('a call refused timeout, never sent, never leaves later; no answer came, so its cause is unknown, and its number is a hole (error-shape.3)', async () => {
  const { s, f } = await manual()
  s.hold.add('b')
  const k = keyIn(1)
  const c = (f.data as Any)[k].ping(1) as Handle<unknown>
  await settle()
  s.tick(CALL_MS)
  const e = await rejection(c)
  assert.ok(e instanceof FeroError)
  assert.deepEqual([e.code, e.outcome, e.cause, e.attempt], ['timeout', 'refused', 'unknown', `${streamHex(s.client.session.id)}-1`])
  assert.match(e.hint, /did not commit/, 'a timeout that never left needs no look at the row')
  const n = s.got.length
  s.up(s.linkTo('b'))
  await settle()
  assert.deepEqual(sent(s, n), [], 'no copy left after the refusal')
  f.set([k], 2)
  await settle()
  assert.deepEqual([s.last().ask.numbers.number, s.last().ask.numbers.before], [2, 0], 'the call\'s number is a hole')
})

test('a call\'s field 9 is its deadline less now; never sent by its deadline, it fails timeout, refused', async () => {
  const { s, f } = await manual()
  const k = keyIn(0)
  ;(f.data as Any)[k].ping(1)
  await settle()
  assert.equal(s.last().ask.timeLeft, CALL_MS)
  await answer(s, s.last(), { code: 142, retryAfter: 3000 })
  s.tick(3000)
  assert.equal(s.last().ask.timeLeft, CALL_MS - 3000)
  s.hold.add('b')
  const c = (f.data as Any)[keyIn(1)].ping(2) as Handle<unknown>
  s.tick(CALL_MS)
  assert.deepEqual(await codeOf(c), ['timeout', 'refused'])
})

/** A call to group 0 whose copy left, with its last answer `last`, then its deadline passes. */
const pastDeadline = async (last?: Reply): Promise<{ s: Script, f: Awaited<ReturnType<typeof opened>>, e: unknown, k: string }> => {
  const { s, f } = await manual()
  const k = keyIn(0)
  const c = (f.data as Any)[k].ping(1) as Handle<unknown>
  await settle()
  if (last !== undefined) await answer(s, s.last(), last)
  s.tick(CALL_MS)
  return { s, f, e: await rejection(c), k }
}

test('a call past its deadline after a copy left: timeout, outcome unknown, its last answer\'s code as its cause; its number a hole (error-shape.3)', async () => {
  const { s, f, e, k } = await pastDeadline()
  assert.ok(e instanceof FeroError)
  assert.deepEqual([e.code, e.outcome, e.cause, e.attempt], ['timeout', 'unknown', 'unknown', `${streamHex(s.client.session.id)}-1`])
  assert.match(e.hint, /Look at the row/)
  f.set([k], 2)
  await settle()
  assert.equal(s.last().ask.numbers.before, 0, 'the call\'s number is a hole')
  const after = (await pastDeadline({ code: 142, retryAfter: 60_000 })).e
  assert.ok(after instanceof FeroError)
  assert.deepEqual([after.code, after.outcome, after.cause], ['timeout', 'unknown', 'retry'])
})

test('a call past its deadline names the last of its answers as its cause, not the first', async () => {
  const { s, f } = await manual()
  const k = keyIn(0)
  const c = (f.data as Any)[k].ping(1) as Handle<unknown>
  await settle()
  await notNow(s, s.last(), 142)
  const again = s.last()
  assert.equal(again.ask.copy, 1, 'the call went again')
  await answer(s, again, { code: 140, retryAfter: 60_000 })
  s.tick(CALL_MS)
  const e = await rejection(c)
  assert.ok(e instanceof FeroError)
  assert.deepEqual([e.code, e.outcome, e.cause], ['timeout', 'unknown', 'no-leader'])
})
