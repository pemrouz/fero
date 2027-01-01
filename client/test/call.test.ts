// Method calls (client DESIGN 2.2, 2.4, 2.6): where a call goes, what ends one, its options, its
// deadline and its `timeout` (error-shape.3), and `retry` (methods.11, .13; spec/METHODS.md D3).
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { NOT_NOW_MS } from '../src/route.ts'
import { AGAIN_MS } from '../src/net.ts'
import { CALL_MS } from '../src/call.ts'
import { FeroError, refused, streamHex } from '../src/error.ts'
import { type Handle } from '../src/handle.ts'
import { op } from '../src/op.ts'
import { answer, codeOf, keyIn, manual, notNow, nowhere, opened, rejection, Script, sent, settle, settled, type Any, type Got, type Reply } from './script.ts'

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

test('an op as a call\'s argument is bad-arg where issued, nothing sent: under a word of op\'s, the hint is the write that was meant', async () => {
  const s = new Script()
  const f = await opened(s)
  const row = (f.data as Any)[keyIn(0)]
  const n = s.got.length
  const meant = await rejection(row.merge({ left: op.incr(-1), at: op.now() })) as FeroError
  assert.deepEqual([meant.code, meant.outcome], ['bad-arg', 'refused'])
  assert.match(meant.message, /an op in a method's argument$/)
  assert.match(meant.hint, /^merge\(\) on a lens calls a method of your app\. Give set the op: set\(op\.merge\(\.\.\.\)\), or several for one row as items of f\.batch\(\[\.\.\.\]\)\.$/)
  const own = await rejection(row.sell(op.incr(-1))) as FeroError
  assert.deepEqual([own.code, own.hint], ['bad-arg', 'Pass the method plain data, and let it write the op.'])
  assert.equal(s.got.length, n)
})

test('a wrong method name is sent, and comes back no-such-method', async () => {
  const { s, f } = await manual()
  const c = (f.data as Any).nope(1) as Handle<unknown>
  await settle()
  assert.equal(s.last().ask.call?.method, 'nope')
  await answer(s, s.last(), { code: 22 })
  assert.deepEqual(await codeOf(c), ['no-such-method', 'refused'])
})

test('a call its server refuses bad-path says where the method is called, and a handler\'s own says its own words (call-path.1)', async () => {
  const { s, f } = await manual()
  const own = 'fero: bad-path (refused): a method that is called on a row'
  for (const [reason, message, hint] of [
    ['row', /a method that is called on a row/, 'Call it there: data[key].name(arg).'],
    ['root', /a method that is called on the whole resource/, 'Call it there: data.name(arg).'],
    ['partition', /a method that is called on a partition/, 'Call it there: data[partition].name(arg).'],
    [own, /^fero: bad-path \(refused\): a method that is called on a row$/, refused('bad-path', 'orders').hint],
  ] as const) {
    const c = (f.data as Any).sell(1) as Handle<unknown>
    await settle()
    await answer(s, s.last(), { code: 4, reason })
    const e = await rejection(c) as FeroError
    assert.deepEqual([e.code, e.outcome, e.reason, e.hint], ['bad-path', 'refused', reason, hint])
    assert.match(e.message, message)
  }
})

test('a refused call brings its server\'s reason whatever the code, and says whether what it wrote stays (method-steps.3)', async () => {
  const { s, f } = await manual()
  const kept = /so nothing it wrote was kept\.$/
  for (const [on, code, current, hint] of [
    ['row', 56, null, kept], ['row', 50, { epoch: 0, seq: 3 }, kept], ['row', 54, null, /in a method called on the root\.$/],
    ['root', 50, { epoch: 0, seq: 3 }, /What it wrote before that stays\.$/], ['root', 54, null, /./],
  ] as const) {
    const c = (on === 'row' ? (f.data as Any)['u1'] : f.data as Any).sell(1) as Handle<unknown>
    await settle()
    await answer(s, s.last(), { code, current, reason: 'its own words' })
    const e = await rejection(c) as FeroError
    assert.deepEqual([e.outcome, e.reason], ['refused', 'its own words'], `${code} on the ${on}`)
    assert.match(e.hint, hint, `${code} on the ${on}`)
  }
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

test('a root call goes where the server that lost the table says: to the holder, or with none known to the next member; that one not there, to any again (spec/DISK.md 2.6)', async () => {
  const { s, f } = await manual()
  const at = async (got: Got, reply: Reply): Promise<string> => {
    await answer(s, got, reply)
    s.tick(NOT_NOW_MS)
    await settle()
    return s.kind('call').at(-1)!.address
  }
  const h = (f.data as Any).ping(1) as Handle<unknown>
  await settle()
  assert.equal(s.last().address, 'a')
  assert.equal(await at(s.last(), { code: 141, where: 'b', retryAfter: 5 }), 'b')
  assert.equal(await at(s.last(), { code: 140 }), 'c', 'the member after b')
  s.refuse.add('b')
  s.drop(s.linkTo('b'))
  assert.equal(await at(s.last(), { code: 141, where: 'b' }), 'c', 'b does not answer its dial')
  s.tick(AGAIN_MS)
  await settle()
  const c = s.last()
  assert.equal(c.address, 'a')
  assert.deepEqual([c.ask.numbers.number, c.ask.rows], [0, []])
  await answer(s, c, { result: { value: 'pong' } })
  assert.equal(await h, 'pong')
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

test('a write\'s later copy answered methods-only leaves a hole, as a first copy does: no server logs that refusal, so the next call names no number below it', async () => {
  const { s, f } = await manual()
  const k = keyIn(0)
  const w = f.set([k], 1)
  await settle()
  await answer(s, s.last(), { code: 140 })
  await settle()
  s.tick(AGAIN_MS)
  await settle()
  assert.equal(s.last().ask.copy, 1, 'no-leader: the write went again')
  await answer(s, s.last(), { code: 20, reason: 'ping' })
  assert.deepEqual(await codeOf(w), ['methods-only', 'refused'])
  void (f.data as Any)[k].ping(1).then(() => {}, () => {})
  await settle()
  assert.deepEqual([s.last().ask.numbers.number, s.last().ask.numbers.before], [2, 0])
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

test('a call\'s options are a plain object of timeout, from 1 ms to 24 h, and retry: true; anything else is bad-arg where issued, nothing sent and no number taken (methods.11; 2.11)', async () => {
  const s = new Script()
  const f = await opened(s)
  const k = keyIn(0)
  const from = s.got.length
  const DAY = 24 * 60 * 60 * 1_000
  for (const [odd, hint] of [
    // Called twice with the same once name: taken and dropped, the handler would run twice.
    [{ once: 'order-981' }, /^Leave once out of the call: it is not built yet\.$/],
    [{ retry: true, once: 'order-981' }, /^Leave once out/],
    ...[{ retry: false }, { retry: 1 }, { retry: 'true' }].map((o) => [o, /^Pass retry: true, or leave it out\.$/]),
    ...[0, -1, NaN, Infinity, DAY + 0.5, DAY + 1, '0s', '25h', '1.0001d', '5', '', '5 sec', null, true, 5n].map((timeout) => [{ timeout }, /timeout: a Duration from 1 ms to 24 h/]),
    ...[null, 'order-981', 7, [], () => ({}), new Date(0), { wait: 5 }, { [Symbol('timeout')]: 5 }, Object.defineProperty({}, 'timeout', { get: () => 5, enumerable: true })]
      .map((o) => [o, /timeout: a Duration from 1 ms to 24 h, such as '5s', and retry: true/]),
  ] as [unknown, RegExp][]) {
    for (const at of [f.data as Any, (f.data as Any)[k]]) {
      const e = await rejection(at.pay(1, odd) as Handle<unknown>)
      assert.ok(e instanceof FeroError, String(e))
      assert.deepEqual([e.code, e.outcome], ['bad-arg', 'refused'], String(odd))
      assert.match(e.hint, hint)
    }
  }
  // A root call names no row: its error's key is empty, and its own, whatever app code did to another's.
  for (let i = 0; i < 2; i++) {
    const e = await rejection((f.data as Any).ping(1, { once: 'order-981' }) as Handle<unknown>) as FeroError
    assert.deepEqual(e.key, [])
    ;(e.key as string[]).push('mine')
  }
  await settle()
  assert.equal(s.got.length, from, 'nothing sent')
  // The refused calls took no number, and a call's deadline is the time its ask has left.
  let n = 0
  for (const [given, ms] of [
    [undefined, CALL_MS], [{}, CALL_MS], [{ timeout: undefined, retry: undefined }, CALL_MS], [Object.assign(Object.create(null) as object, { timeout: 7 }), 7],
    [{ timeout: 1 }, 1], [{ timeout: 0.2 }, 1], [{ timeout: '5s' }, 5_000], [{ timeout: '1.5s', retry: true }, 1_500], [{ timeout: '24h' }, DAY], [{ timeout: DAY }, DAY],
  ] as [object | undefined, number][]) {
    assert.equal(await (f.data as Any)[k].pay(1, given), 'pay:ok')
    assert.deepEqual([s.last().ask.numbers.number, s.last().ask.timeLeft], [++n, ms])
  }
  assert.equal(s.got.length - from, n)
})

// ---- `retry` (methods.11, .13) ----

/** A call with `retry` to group `group`, its first copy out: what was sent since, as [number, before, copy, call id, address]. */
const retried = async (group: number, opts: object = {}, on?: { s: Script, f: Awaited<ReturnType<typeof opened>> }) => {
  const { s, f } = on ?? await manual()
  const k = keyIn(group)
  const from = s.got.length
  const c = (f.data as Any)[k].sell(2, { retry: true, ...opts }) as Handle<unknown>
  await settle()
  const asks = (): unknown[] => s.got.slice(from).filter((g) => g.ask.kind === 'call').map((g) => [g.ask.numbers.number, g.ask.numbers.before, g.ask.copy, g.ask.callId, g.address])
  return { s, f, k, c, asks }
}

test('retry: a call lost with its link is asked anew, under a new number and call id, the lost number a hole, and its one handle ends at the answer (methods.11, methods.13)', async () => {
  const { s, f, k, c, asks } = await retried(1)
  assert.deepEqual(asks(), [[1, 0, 0, 1, 'b']])
  s.drop(s.linkTo('b'))
  await settle()
  assert.equal(await settled(c), false)
  assert.deepEqual(asks(), [[1, 0, 0, 1, 'b'], [2, 0, 0, 2, 'c']], 'at once, to the group\'s next guess')
  // Lost again, and told a write went between: no number is used twice.
  const w = f.set([k], 1) as Handle<unknown>
  await settle()
  const first = s.got.find((g) => g.ask.kind === 'call' && g.address === 'c') as Got
  s.drop(first.link)
  await settle()
  s.pump()
  const calls = asks()
  assert.deepEqual(calls.at(-1), [4, 3, 0, 4, 'a'])
  await answer(s, s.got.findLast((g) => g.ask.kind === 'call') as Got, { result: { value: 'sold' } })
  assert.equal(await c, 'sold')
  // An answer to a lost ask, come late, is no one's.
  await answer(s, first, { result: { value: 'late' } })
  assert.equal(await c, 'sold')
  assert.equal(await settled(w), false, 'the write goes on')
})

test('retry: over an answer of unknown, after the wait of a copy not taken; a call on the root goes to the next server with no number (methods.11)', async () => {
  const { s, f, c, asks } = await retried(0)
  await answer(s, s.last(), { code: 91 })
  assert.equal(asks().length, 1)
  s.tick(NOT_NOW_MS - 1)
  await settle()
  assert.equal(asks().length, 1)
  s.tick(1)
  await settle()
  assert.deepEqual(asks(), [[1, 0, 0, 1, 'a'], [2, 0, 0, 2, 'a']])
  await answer(s, s.last(), {})
  assert.equal(await settled(c), true)
  const from = s.got.length
  const root = (f.data as Any).sell(1, { retry: true }) as Handle<unknown>
  await settle()
  const lost = s.last()
  s.drop(lost.link)
  await settle()
  s.pump()
  const asked = s.got.slice(from).filter((g) => g.ask.kind === 'call')
  assert.deepEqual(asked.map((g) => [g.ask.numbers.number, g.ask.copy, g.ask.callId]), [[0, 0, 3], [0, 0, 4]])
  assert.notEqual(asked[1]?.address, lost.address)
  await answer(s, asked[1] as Got, { result: { value: 7 } })
  assert.equal(await root, 7)
})

test('retry: a call no copy of which left is the same ask still; one that threw, or was refused, is not asked again (methods.11, methods.13)', async () => {
  const on = await manual()
  on.s.hold.add('b')
  const held = await retried(1, {}, on)
  held.s.drop(held.s.linkTo('b'))
  held.s.tick(AGAIN_MS)
  await settle()
  assert.deepEqual(held.asks(), [[1, 0, 0, 1, 'c']], 'never sent: its number is not lost')
  for (const [code, want] of [[56, ['threw', 'refused']], [22, ['no-such-method', 'refused']]] as const) {
    const { s, c, asks } = await retried(0)
    await answer(s, s.last(), { code })
    assert.deepEqual(await codeOf(c), want)
    s.tick(NOT_NOW_MS)
    await settle()
    assert.equal(asks().length, 1)
  }
})

test('a throw says what stays of what the method wrote: nothing of one called on a row, which acts alone (method-steps.3)', async () => {
  const { s, f } = await manual()
  for (const [make, want] of [
    [() => (f.data as Any)[keyIn(0)].ping(1), /nothing it wrote was kept/],
    [() => (f.data as Any).ping(1), /Writes it made before the throw stay/],
  ] as const) {
    const c = make() as Handle<unknown>
    await settle()
    await answer(s, s.last(), { code: 56 })
    assert.match((await rejection(c) as FeroError).hint, want)
  }
})

test('retry: an ask lost before may have run, so whatever refuses a later one, the call\'s outcome is unknown (methods.11)', async () => {
  for (const code of [56, 22, 4, 11, 124]) {
    const { s, c, asks } = await retried(1)
    s.drop(s.linkTo('b'))
    await settle()
    assert.equal(asks().length, 2)
    await (code === 124 ? nowhere(s, c) : answer(s, s.last(), { code }))
    assert.equal((await codeOf(c))[1], 'unknown', String(code))
  }
})

test('retry: its deadline is the call\'s, from when it was made: no ask after it, and it ends timeout (methods.11; error-shape.3)', async () => {
  const { s, c, asks } = await retried(1, { timeout: 1_000 })
  s.tick(600)
  s.drop(s.linkTo('b'))
  await settle()
  assert.deepEqual([asks().length, s.last().ask.timeLeft], [2, 400])
  s.tick(399)
  await settle()
  assert.equal(await settled(c), false)
  s.tick(1)
  assert.deepEqual(await codeOf(c), ['timeout', 'unknown'])
  s.drop(s.linkTo('c'))
  s.tick(CALL_MS)
  await settle()
  assert.equal(asks().length, 2)
  // Lost with no server left to ask: the outcome is still what the lost ask makes it.
  const alone = await retried(1, { timeout: 1_000 })
  for (const a of ['a', 'b', 'c']) alone.s.hold.add(a)
  alone.s.drop(alone.s.linkTo('b'))
  alone.s.tick(1_000)
  assert.deepEqual(await codeOf(alone.c), ['timeout', 'unknown'])
})

test('retry: a call lost after its session lapsed is asked anew in the session now (methods.13; 2.7)', async () => {
  const s = new Script({ lease: true, sessionMs: 3_000 })
  const f = await opened(s)
  s.auto.writes = false
  s.auto.calls = false
  const old = s.client.session
  const { c } = await retried(0, { timeout: '1m' }, { s, f })
  s.tick(1_000)
  // The renew of the lease meets another's version: the session lapsed.
  const renew = s.got.findLast((g) => g.ask.kind === 'write') as Got
  await answer(s, renew, { code: 50, current: { epoch: 0, seq: 9 } })
  s.pump()
  assert.notEqual(s.client.session, old)
  const lost = s.got.findLast((g) => g.ask.kind === 'call') as Got
  await answer(s, lost, { code: 91 })
  s.tick(NOT_NOW_MS)
  await settle()
  const anew = s.got.findLast((g) => g.ask.kind === 'call') as Got
  assert.deepEqual([anew.ask.numbers.stream, anew.ask.numbers.number, anew.ask.copy], [s.client.session.id, 1, 0])
  await answer(s, anew, { result: { value: 1 } })
  assert.equal(await c, 1)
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
