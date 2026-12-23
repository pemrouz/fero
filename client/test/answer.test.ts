// C-answer (client DESIGN 5.3): 2.4's table row by row, for a write, a call and a caller-supplied
// stream; each hole case; a new life; the deadlines, a call's `timeout` (`error-shape.3`); and an
// attempt's text, its stream and call id (V5-49; client DESIGN 2.13). Each marker of
// session.ts, call.ts, route.ts and error.ts has a test here that goes red with it switched off.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { GAP_MS, NOT_NOW_MS, SESSIONS, WRITE_MS, type Resource } from '../src/client.ts'
import { AGAIN_MS } from '../src/select.ts'
import { CALL_MS } from '../src/call.ts'
import { FeroError, streamHex } from '../src/error.ts'
import { type Ack, type Handle } from '../src/handle.ts'
import { GROUPS } from '../src/key.ts'
import { FROM, type Issued } from '../src/write.ts'
import { MARK_STREAM } from '../src/codec/record.ts'
import { versionText } from '../src/codec/version.ts'
import { slotOfText } from '../src/codec/slot.ts'
import { op } from '../src/op.ts'
import { type Got, type Reply, Script, keyIn, layout, opened, settle, settled, slotOfAsk, groupOfSlot } from './script.ts'

/** The lens as app code holds it, untyped. */
type Any = any // eslint-disable-line @typescript-eslint/no-explicit-any

/** A script with an open resource, whose writes and calls it does not answer by itself. */
const manual = async (): Promise<{ s: Script, f: Awaited<ReturnType<typeof opened>>, res: Resource }> => {
  const s = new Script()
  const f = await opened(s)
  s.auto.writes = false
  s.auto.calls = false
  return { s, f, res: s.client.resource('orders', ['a']) }
}

/** Answers `g` and lets the client take it. */
const answer = async (s: Script, g: Got, r: Reply = {}): Promise<void> => {
  s.reply(g, r)
  s.flush()
  await settle()
}

/**
 * Answers `g` `code`, `retry` or `no-leader`, with a retry after of 0, as the kernel does, and
 * lets the client's wait pass, so the next copy has gone (2.4, "The wait after not now").
 */
const notNow = async (s: Script, g: Got, code: number): Promise<void> => {
  await answer(s, g, { code, retryAfter: 0 })
  s.tick(NOT_NOW_MS)
  await settle()
}

/** What a handle rejects with: it must have ended by now. */
const rejection = async (p: PromiseLike<unknown>): Promise<unknown> => {
  assert.ok(await settled(p), 'the handle has not ended')
  try {
    await p
  } catch (e) {
    return e
  }
  throw new Error('it resolved')
}

/** A FeroError's code and outcome. */
const codeOf = async (p: PromiseLike<unknown>): Promise<[string, string]> => {
  const e = await rejection(p)
  assert.ok(e instanceof FeroError, `not a FeroError: ${String(e)}`)
  return [e.code, e.outcome]
}

/** The asks sent from `from` on, as [number, copy, address]. */
const sent = (s: Script, from = 0): Array<[unknown, number, string]> => s.got.slice(from).map((g) => [g.ask.numbers.number, g.ask.copy, g.address])

test('done resolves a write with its version; done and skipped, with skipped and no version', async () => {
  const { s, f } = await manual()
  const k = keyIn(0)
  const a = f.set([k], 1)
  const b = f.set([k, 'n'], 2)
  await settle()
  await answer(s, s.got[s.got.length - 2]!, { version: { epoch: 0, seq: 9 } })
  await answer(s, s.last(), { skipped: true })
  const [x, y] = [await a, await b]
  assert.deepEqual([x.version, x.skipped], [versionText(0, 9), undefined])
  assert.equal(x.version, '19', 'the version is its text (SHAPES 3.2)')
  assert.deepEqual([y.version, y.skipped], [undefined, true])
})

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

test('gap: the write goes again at the next tick with every lower open write of its stream and slot, in order (stream-numbers.6)', async () => {
  const { s, f } = await manual()
  const k = keyIn(0)
  f.set([k, 'a'], 1)
  f.set([k, 'b'], 2)
  const w3 = f.set([k, 'c'], 3)
  f.set([keyIn(0, 1)], 4)
  await settle()
  const n = s.got.length
  await answer(s, s.got[n - 2]!, { code: 144 })
  assert.deepEqual(sent(s, n), [], 'not in the turn the gap came')
  s.tick(GAP_MS)
  assert.deepEqual(sent(s, n), [[1, 1, 'a'], [2, 1, 'a'], [3, 1, 'a']])
  await answer(s, s.last(), { version: { epoch: 0, seq: 3 } })
  assert.equal((await w3).version, versionText(0, 3))
})

test('gap on a call: it goes again alone; gap on a write leaves a lower call that is out', async () => {
  const { s, f } = await manual()
  const k = keyIn(0)
  ;(f.data as Any)[k].ping(1)
  f.set([k], 2)
  ;(f.data as Any)[k].ping(3)
  await settle()
  const [c1, w2, c3] = s.got.slice(-3)
  let n = s.got.length
  await answer(s, w2!, { code: 144 })
  s.tick(GAP_MS)
  assert.deepEqual(sent(s, n), [[2, 1, 'a']], 'the call out is not sent again')
  n = s.got.length
  await answer(s, c3!, { code: 144 })
  s.tick(GAP_MS)
  assert.deepEqual(sent(s, n), [[3, 1, 'a']], 'the call goes again alone')
  assert.equal(c1!.answered, false)
})

test('a write behind a call that is out meets gap again and again: one copy a tick, none in the same turn', async () => {
  const { s, f } = await manual()
  const k = keyIn(0)
  ;(f.data as Any)[k].ping(1)
  f.set([k], 2)
  await settle()
  for (let i = 0; i < 5; i++) {
    const n = s.kind('write').length
    await answer(s, s.last(), { code: 144 })
    assert.equal(s.kind('write').length, n, 'not again in the turn the gap came')
    s.tick(GAP_MS)
    assert.equal(s.kind('write').length, n + 1, 'again at the next tick')
  }
  assert.equal(s.now, 5 * GAP_MS)
})

test('a failed dial waits before the next guess: no storm of dials with the clock still', async () => {
  const { s, f } = await manual()
  const h = f.set([keyIn(1)], 1)
  await settle()
  s.drive = false
  for (const m of ['a', 'b', 'c']) s.refuse.add(m)
  s.drop(s.linkTo('b'))
  s.drop(s.linkTo('a'))
  const from = s.drains.length
  s.pump(1000)
  const dials = s.drains.slice(from).flatMap((d) => d.dial).length
  assert.deepEqual([dials, s.woken], [1, false], 'one dial, to the next guess, then a wait')
  s.drive = true
  s.refuse.clear()
  s.tick(AGAIN_MS - 1)
  assert.equal(s.drains.flatMap((d) => d.dial).length, 3, 'the two first links and c')
  s.tick(1)
  assert.deepEqual([s.last().address, s.last().ask.copy], ['a', 1])
  assert.equal(await settled(h), false)
})

test('retry: again after retry-after, to the same guess (route-smart.2)', async () => {
  const { s, f } = await manual()
  const h = f.set([keyIn(0)], 1)
  await settle()
  const n = s.got.length
  await answer(s, s.last(), { code: 142, retryAfter: 50 })
  s.tick(49)
  assert.deepEqual(sent(s, n), [])
  s.tick(1)
  assert.deepEqual(sent(s, n), [[1, 1, 'a']])
  assert.equal(await settled(h), false)
})

test('no-leader: again after retry-after, to the group\'s next member (route-smart.2)', async () => {
  const { s, f } = await manual()
  s.check = layout(255, 255)
  const h = f.set([keyIn(0)], 1)
  await settle()
  const n = s.got.length
  await notNow(s, s.last(), 140)
  assert.deepEqual(sent(s, n), [[1, 1, 'b']])
  await notNow(s, s.last(), 140)
  assert.deepEqual(sent(s, n), [[1, 1, 'b'], [1, 2, 'c']])
  await answer(s, s.last(), { version: { epoch: 0, seq: 1 } })
  assert.equal((await h).version, versionText(0, 1))
})

test('off the line, retry or no-leader with a retry after of 0 waits 50 ms, not 49; a retry after above 0 is waited as it is (2.4, "The wait after not now")', async () => {
  for (const code of [140, 142]) {
    const { s, f } = await manual()
    f.set([keyIn(0)], 1)
    await settle()
    const n = s.got.length
    await answer(s, s.last(), { code, retryAfter: 0 })
    assert.deepEqual(sent(s, n), [], `${code}: not at once`)
    s.tick(NOT_NOW_MS - 1)
    assert.deepEqual(sent(s, n), [], `${code}: not at 49 ms`)
    s.tick(1)
    assert.deepEqual(sent(s, n).map((x) => x[1]), [1], `${code}: at 50 ms`)
    // A retry after the server names is taken as it is, shorter or longer than 50 ms.
    await answer(s, s.last(), { code, retryAfter: 70 })
    s.tick(69)
    assert.deepEqual(sent(s, n).map((x) => x[1]), [1], `${code}: not before its 70 ms`)
    s.tick(1)
    assert.deepEqual(sent(s, n).map((x) => x[1]), [1, 2], `${code}: at its 70 ms`)
    await answer(s, s.last(), { code, retryAfter: 5 })
    s.tick(5)
    assert.deepEqual(sent(s, n).map((x) => x[1]), [1, 2, 3], `${code}: at its 5 ms`)
  }
})

test('off the line, a new leader of the copy\'s group ends its wait at once: a check\'s answer or a moved; the leader it held, or another group\'s, does not (2.4)', async () => {
  // A check's answer names group 0's leader, c, where the client knew none.
  {
    const { s, f } = await manual()
    f.set([keyIn(0)], 1)
    await settle()
    await answer(s, s.last(), { code: 140, retryAfter: 0 })
    s.tick(10)
    // Group 0 has no leader known: the next write goes to its next member, b, on a new link, with the check.
    s.check = layout(2, 1)
    f.set([keyIn(0, 1)], 2)
    await settle()
    const b = s.last()
    assert.deepEqual([b.address, b.ask.check !== null], ['b', true])
    const n = s.got.length
    await answer(s, b, { version: { epoch: 0, seq: 1 } })
    assert.deepEqual(sent(s, n), [[1, 1, 'c']], 'the waiting copy went at once, to the leader learned')
  }
  // A moved names group 0's leader, c.
  {
    const { s, f } = await manual()
    f.set([keyIn(0)], 1)
    f.set([keyIn(0, 1)], 2)
    await settle()
    const [a, b] = s.kind('write')
    await answer(s, a!, { code: 140, retryAfter: 0 })
    s.tick(10)
    const n = s.got.length
    await answer(s, b!, { code: 141, where: 'c', retryAfter: 0 })
    const went = s.got.slice(n).map((g) => [slotOfAsk(g.ask), g.ask.copy, g.address])
    assert.deepEqual(went.sort(), [[slotOfAsk(a!.ask), 1, 'c'], [slotOfAsk(b!.ask), 1, 'c']].sort(), 'the moved copy and the waiting one, both at once')
  }
  // retry from the leader it holds; then a check's answer that names that leader again, and a new leader of group 1.
  {
    const { s, f } = await manual()
    f.set([keyIn(0)], 1)
    await settle()
    const n = s.got.length
    await answer(s, s.last(), { code: 142, retryAfter: 0 })
    s.check = layout(0, 2)
    f.set([keyIn(1)], 2)
    await settle()
    const b = s.last()
    assert.deepEqual([b.address, b.ask.check !== null], ['b', true])
    await answer(s, b, { version: { epoch: 0, seq: 1 } })
    assert.deepEqual(sent(s, n).filter((x) => x[0] === 1 && x[1] === 1), [], 'no new leader of its group: it waits')
    s.tick(NOT_NOW_MS)
    assert.deepEqual(sent(s, n).filter((x) => x[0] === 1 && x[1] === 1), [[1, 1, 'a']], 'then goes at 50 ms, to the leader it held')
  }
  // A retry after above 0 has no early end.
  {
    const { s, f } = await manual()
    f.set([keyIn(0)], 1)
    f.set([keyIn(0, 1)], 2)
    await settle()
    const [a, b] = s.kind('write')
    await answer(s, a!, { code: 142, retryAfter: 70 })
    const n = s.got.length
    await answer(s, b!, { code: 141, where: 'c', retryAfter: 0 })
    const went = (): unknown[] => s.got.slice(n).map((g) => [slotOfAsk(g.ask), g.ask.copy, g.address])
    assert.deepEqual(went(), [[slotOfAsk(b!.ask), 1, 'c']], 'only the moved copy')
    s.tick(69)
    assert.deepEqual(went(), [[slotOfAsk(b!.ask), 1, 'c']])
    s.tick(1)
    assert.deepEqual(went(), [[slotOfAsk(b!.ask), 1, 'c'], [slotOfAsk(a!.ask), 1, 'c']])
  }
})

test('off the line, a copy refused not now with a check that names a new leader of its group goes at once (2.4)', async () => {
  const { s, f } = await manual()
  f.set([keyIn(0)], 1)
  await settle()
  await answer(s, s.last(), { code: 140, retryAfter: 0 })
  s.tick(10)
  // Group 0 has no leader known: the next write goes to b on a new link, with the check, and is refused no-leader there.
  s.check = layout(2, 1)
  f.set([keyIn(0, 1)], 2)
  await settle()
  const b = s.last()
  assert.deepEqual([b.address, b.ask.check !== null], ['b', true])
  const n = s.got.length
  await answer(s, b, { code: 140, retryAfter: 0 })
  const again = s.got.slice(n).filter((g) => slotOfAsk(g.ask) === slotOfAsk(b.ask))
  assert.deepEqual(again.map((g) => [g.ask.copy, g.address]), [[1, 'c']], 'the refused copy went at once, to the leader its check named')
})

test('off the line, a waiting copy of group 1 goes at once when group 1\'s leader changes, and not when group 0\'s does (2.4)', async () => {
  const { s, f } = await manual()
  f.set([keyIn(1)], 1)
  f.set([keyIn(0)], 2)
  await settle()
  const writes = s.kind('write')
  const one = writes.find((g) => groupOfSlot(slotOfAsk(g.ask)) === 1)
  const zero = writes.find((g) => groupOfSlot(slotOfAsk(g.ask)) === 0)
  const slotOne = slotOfAsk(one!.ask)
  await answer(s, one!, { code: 142, retryAfter: 0 })
  const n = s.got.length
  // A moved of group 0 names c: the copy of group 1 does not go, the moved copy does.
  await answer(s, zero!, { code: 141, where: 'c', retryAfter: 0 })
  assert.deepEqual(s.got.slice(n).map((g) => slotOfAsk(g.ask)), [slotOfAsk(zero!.ask)], 'only group 0\'s copy went')
  // A moved of group 1 names c: the waiting copy goes at once, to c.
  f.set([keyIn(1, 1)], 3)
  await settle()
  const third = s.last()
  const m = s.got.length
  await answer(s, third, { code: 141, where: 'c', retryAfter: 0 })
  const went = s.got.slice(m).map((g) => [slotOfAsk(g.ask), g.ask.copy, g.address])
  assert.ok(went.some((x) => x[0] === slotOne && x[1] === 1 && x[2] === 'c'), 'the waiting copy of group 1 went at once, to c')
})

test('off the line, a new leader of one resource does not end the wait of another\'s copy (2.4)', async () => {
  const { s, f } = await manual()
  const other = await opened(s, 'other')
  s.auto.writes = false
  f.set([keyIn(0)], 1)
  other.set([keyIn(0)], 1)
  await settle()
  const writes = s.kind('write')
  const mine = writes.find((g) => g.ask.resource[0] === 0x5e)
  const theirs = writes.find((g) => g.ask.resource[0] !== 0x5e)
  await answer(s, mine!, { code: 142, retryAfter: 0 })
  const n = s.got.length
  await answer(s, theirs!, { code: 141, where: 'c', retryAfter: 0 })
  const went = s.got.slice(n).map((g) => [g.ask.resource[0], g.ask.copy, g.address])
  assert.deepEqual(went, [[theirs!.ask.resource[0], 1, 'c']], 'the other resource\'s moved copy went; this one\'s waits')
  s.tick(NOT_NOW_MS)
  assert.ok(s.got.slice(n).some((g) => g.ask.resource[0] === 0x5e && g.ask.copy === 1), 'and goes at 50 ms')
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

test('a block-140 code never reaches app code: no-leader and retry are never final (route-smart.2)', async () => {
  const { s, f } = await manual()
  const h = f.set([keyIn(1)], 1)
  await settle()
  await answer(s, s.last(), { code: 142, retryAfter: 0 })
  await answer(s, s.last(), { code: 140, retryAfter: 0 })
  assert.equal(await settled(h), false)
})

test('moved: where becomes the group\'s leader, and the write goes again there (route-smart.1)', async () => {
  const { s, f } = await manual()
  const h = f.set([keyIn(0)], 1)
  await settle()
  const n = s.got.length
  await answer(s, s.last(), { code: 141, where: 'c', retryAfter: 0 })
  assert.deepEqual(sent(s, n), [[1, 1, 'c']])
  s.check = layout(2, 1)
  await answer(s, s.last(), { version: { epoch: 0, seq: 1 } })
  await h
  f.set([keyIn(0, 1)], 2)
  await settle()
  assert.equal(s.last().address, 'c', 'the next write of the group goes to the new leader')
})

test('unknown on a write: again after 50 ms, with the same number, and at once at a new leader of its group (2.4)', async () => {
  {
    const { s, f } = await manual()
    const h = f.set([keyIn(0)], 1)
    await settle()
    const n = s.got.length
    await answer(s, s.last(), { code: 91 })
    s.tick(NOT_NOW_MS - 1)
    assert.deepEqual(sent(s, n), [])
    s.tick(1)
    assert.deepEqual(sent(s, n), [[1, 1, 'a']])
    assert.equal(await settled(h), false)
  }
  {
    const { s, f } = await manual()
    f.set([keyIn(0)], 1)
    f.set([keyIn(0, 1)], 2)
    await settle()
    const [a, b] = s.kind('write')
    await answer(s, a!, { code: 91 })
    const n = s.got.length
    await answer(s, b!, { code: 141, where: 'c', retryAfter: 0 })
    const went = s.got.slice(n).map((g) => [slotOfAsk(g.ask), g.ask.copy, g.address])
    assert.ok(went.some((x) => x[0] === slotOfAsk(a!.ask) && x[1] === 1 && x[2] === 'c'), 'it went at once, to the new leader')
  }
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

test('a refusal on copy 0 rejects with a FeroError and makes its number a hole (client-sessions.7; stream-numbers.2; error-shape.1)', async () => {
  const { s, f } = await manual()
  const k = keyIn(0)
  const h = f.set([k, 'n'], 1)
  await settle()
  await answer(s, s.last(), { code: 19, reason: 'n must be even' })
  const e = await rejection(h)
  assert.ok(e instanceof FeroError)
  assert.deepEqual([e.code, e.outcome, e.resource, e.key, e.reason], ['invalid', 'refused', 'orders', [k, 'n'], 'n must be even'])
  assert.ok(e.hint.length > 0)
  f.set([k], 2)
  await settle()
  assert.deepEqual([s.last().ask.numbers.number, s.last().ask.numbers.before], [2, 0])
})

test('a refusal on a later copy is logged: no hole', async () => {
  const { s, f } = await manual()
  const k = keyIn(0)
  const h = f.set([k], 1)
  await settle()
  await notNow(s, s.last(), 142)
  await answer(s, s.last(), { code: 50, current: { epoch: 0, seq: 4 } })
  const e = await rejection(h) as FeroError
  assert.deepEqual([e.code, e.current], ['conflict', versionText(0, 4)], 'current is a version\'s text')
  f.set([k], 2)
  await settle()
  assert.equal(s.last().ask.numbers.before, 1)
})

test('a block-90 code from the server: outcome unknown, since a copy left', async () => {
  const { s, f } = await manual()
  const h = f.set([keyIn(0)], 1)
  await settle()
  await answer(s, s.last(), { code: 90 })
  assert.deepEqual(await codeOf(h), ['timeout', 'unknown'])
})

test('wrong-cluster on any copy: final, and a hole', async () => {
  const { s, f } = await manual()
  const k = keyIn(1)
  const h = f.set([k], 1)
  await settle()
  await notNow(s, s.last(), 142)
  await answer(s, s.last(), { code: 124 })
  assert.deepEqual(await codeOf(h), ['wrong-cluster', 'refused'])
  f.set([k], 2)
  await settle()
  assert.equal(s.last().ask.numbers.before, 0)
})

test('wrong-cluster on a later copy, after a copy that may have been taken: outcome unknown', async () => {
  const { s, f } = await manual()
  const h = f.set([keyIn(1)], 1)
  await settle()
  s.drop(s.linkTo('b'))
  await settle()
  assert.deepEqual([s.last().address, s.last().ask.copy], ['c', 1])
  await answer(s, s.last(), { code: 124 })
  assert.deepEqual(await codeOf(h), ['wrong-cluster', 'unknown'], 'copy 0 left and was never answered')
})

test('a not-now code (70 to 89) on a later copy: outcome unknown once an earlier copy may have been taken, and its retry-after', async () => {
  const { s, f } = await manual()
  const h = f.set([keyIn(0)], 1)
  await settle()
  s.tick(s.client.span)
  assert.equal(s.last().ask.copy, 1, 'copy 0 had no answer in the resend span')
  await answer(s, s.last(), { code: 75, retryAfter: 120 })
  const e = await rejection(h) as FeroError
  assert.deepEqual([e.code, e.outcome, e.retryAfter], ['busy', 'unknown', 120])
})

test('a not-now code on copy 0: outcome refused, its retry-after, and a hole', async () => {
  const { s, f } = await manual()
  const k = keyIn(0)
  const h = f.set([k], 1)
  await settle()
  await answer(s, s.last(), { code: 72, retryAfter: 30 })
  const e = await rejection(h) as FeroError
  assert.deepEqual([e.code, e.outcome, e.retryAfter], ['backpressure', 'refused', 30])
  assert.match(e.hint, /retryAfter/)
  f.set([k], 2)
  await settle()
  assert.deepEqual([s.last().ask.numbers.number, s.last().ask.numbers.before], [2, 0])
})

test('a not-now code on a later copy makes its number a hole: the server never logs it (client-sessions.7; the server page 2.5)', async () => {
  const { s, f } = await manual()
  const k = keyIn(0)
  const h = f.set([k], 1)
  await settle()
  s.tick(s.client.span)
  assert.equal(s.last().ask.copy, 1, 'copy 0 had no answer in the resend span')
  await answer(s, s.last(), { code: 72, retryAfter: 30 })
  assert.deepEqual(await codeOf(h), ['backpressure', 'unknown'])
  f.set([k], 2)
  await settle()
  assert.deepEqual([s.last().ask.numbers.number, s.last().ask.numbers.before], [2, 0], 'no later write names it before')
})

test('bad-shape, the kernel\'s answer for a field write below bytes, on copy 0: refused and a hole (client-sessions.7; V5-50)', async () => {
  const { s, f } = await manual()
  const k = keyIn(0)
  const h = f.set([k, 'b', 'x'], 1)
  await settle()
  await answer(s, s.last(), { code: 5 })
  assert.deepEqual(await codeOf(h), ['bad-shape', 'refused'])
  f.set([k], 2)
  await settle()
  assert.deepEqual([s.last().ask.numbers.number, s.last().ask.numbers.before], [2, 0])
})

test('bad-shape on a later copy, after a copy that may have been taken: refused, and no hole (client-sessions.7; V5-50)', async () => {
  const { s, f } = await manual()
  const k = keyIn(1)
  const h = f.set([k, 'b', 'x'], 1)
  await settle()
  s.drop(s.linkTo('b'))
  await settle()
  assert.deepEqual([s.last().address, s.last().ask.copy], ['c', 1])
  await answer(s, s.last(), { code: 5 })
  assert.deepEqual(await codeOf(h), ['bad-shape', 'refused'], 'the resend\'s refusal is logged: copy 0, if it comes, meets it')
  f.set([k], 2)
  await settle()
  assert.deepEqual([s.last().ask.numbers.number, s.last().ask.numbers.before], [2, 1], 'the logged refusal is no hole')
})

test('bad-shape on a later copy, every earlier copy answered not taken: refused, and no hole (V5-50)', async () => {
  const { s, f } = await manual()
  const k = keyIn(0)
  const h = f.set([k, 'b', 'x'], 1)
  await settle()
  await notNow(s, s.last(), 142)
  assert.equal(s.last().ask.copy, 1)
  await answer(s, s.last(), { code: 5 })
  assert.deepEqual(await codeOf(h), ['bad-shape', 'refused'])
  f.set([k], 2)
  await settle()
  assert.deepEqual([s.last().ask.numbers.number, s.last().ask.numbers.before], [2, 1])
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

test('only the latest copy\'s answer counts (client-sessions.1)', async () => {
  const { s, f } = await manual()
  const h = f.set([keyIn(0)], 1)
  await settle()
  const first = s.last()
  s.tick(s.client.span)
  assert.deepEqual(s.got.slice(-2).map((g) => g.ask.copy), [0, 1], 'the resend span passed: copy 1 went')
  const second = s.last()
  await answer(s, first, { code: 19 })
  assert.equal(await settled(h), false, 'copy 0\'s answer is not taken')
  await answer(s, second, { version: { epoch: 0, seq: 2 } })
  assert.equal((await h).version, versionText(0, 2))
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

test('a copy answered not taken clears only itself: after it, a lost copy and a later wrong-cluster read unknown (pick 17)', async () => {
  const { s, res } = await manual()
  const h = s.client.write(res, [keyIn(0)], 'update', 1, undefined) as Handle<Ack>
  await settle()
  await notNow(s, s.last(), 142)
  const g1 = s.last()
  assert.equal(g1.ask.copy, 1)
  s.drop(g1.link)
  s.pump()
  await settle()
  const g2 = s.last()
  assert.equal(g2.ask.copy, 2)
  await answer(s, g2, { code: 124 })
  assert.deepEqual(await codeOf(h), ['wrong-cluster', 'unknown'], 'copy 1 left with no answer, so it may have been taken')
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

test('bad-key and sparse-hole on copy 0 of a plain write: refused and a hole, as any final refusal (client-sessions.7; V5-59)', async () => {
  for (const [code, name] of [[3, 'bad-key'], [17, 'sparse-hole']] as const) {
    const { s, f } = await manual()
    const k = keyIn(0)
    const h = f.set([k, 'b', 'x'], 1)
    await settle()
    await answer(s, s.last(), { code })
    assert.deepEqual(await codeOf(h), [name, 'refused'])
    f.set([k], 2)
    await settle()
    assert.deepEqual([s.last().ask.numbers.number, s.last().ask.numbers.before], [2, 0])
  }
})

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

test('a lost link: a write\'s copy out goes again at once to the next guess', async () => {
  const { s, f } = await manual()
  const h = f.set([keyIn(1)], 1)
  await settle()
  const n = s.got.length
  s.drop(s.linkTo('b'))
  await settle()
  assert.deepEqual(sent(s, n), [[1, 1, 'c']])
  await answer(s, s.last(), { version: { epoch: 0, seq: 1 } })
  await h
})

test('a failed dial: what waited on it goes again as it was, not counted, to the next guess after a wait', async () => {
  const { s, f } = await manual()
  s.hold.add('b')
  f.set([keyIn(1)], 1)
  await settle()
  assert.equal(s.kind('write').length, 0)
  s.drop(s.linkTo('b'))
  await settle()
  assert.equal(s.kind('write').length, 0, 'not at once')
  s.tick(AGAIN_MS)
  assert.deepEqual(sent(s, 0).filter((x) => x[2] !== 'a'), [[1, 0, 'c']])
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

test('a write never sent within 10 s fails timeout, refused, and its number is a hole', async () => {
  const { s, f } = await manual()
  s.hold.add('b')
  const k = keyIn(1)
  const h = f.set([k], 1)
  await settle()
  s.tick(WRITE_MS - 1)
  assert.equal(await settled(h), false)
  s.tick(1)
  assert.deepEqual(await codeOf(h), ['timeout', 'refused'])
  assert.equal((await rejection(h) as FeroError).attempt, `${streamHex(s.client.session.id)}-1`)
  assert.deepEqual(s.client.session.open('orders', slotOfText(k)), [])
})

test('a write refused timeout never leaves later: no copy waits on a link that is still dialing', async () => {
  const { s, f } = await manual()
  s.hold.add('b')
  const h = f.set([keyIn(1)], 1)
  await settle()
  s.tick(WRITE_MS)
  assert.deepEqual(await codeOf(h), ['timeout', 'refused'])
  const n = s.got.length
  s.up(s.linkTo('b'))
  await settle()
  assert.deepEqual(sent(s, n), [], 'no copy left after the refusal')
})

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

test('a write waiting on a dialing link goes as copy 0 once the link is up', async () => {
  const { s, f } = await manual()
  s.hold.add('b')
  const h = f.set([keyIn(1)], 1)
  await settle()
  assert.equal(s.kind('write').length, 0)
  s.up(s.linkTo('b'))
  await settle()
  assert.deepEqual(sent(s, 0).filter((x) => x[2] === 'b'), [[1, 0, 'b']])
  await answer(s, s.last(), { version: { epoch: 0, seq: 1 } })
  assert.equal(await settled(h), true)
})

test('a sent write waits past 10 s: it ends only at a definite answer', async () => {
  const { s, f } = await manual()
  const h = f.set([keyIn(0)], 1)
  await settle()
  s.tick(WRITE_MS * 3)
  assert.equal(await settled(h), false)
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

test('a wrong method name is sent, and comes back no-such-method', async () => {
  const { s, f } = await manual()
  const c = (f.data as Any).nope(1) as Handle<unknown>
  await settle()
  assert.equal(s.last().ask.call?.method, 'nope')
  await answer(s, s.last(), { code: 22 })
  assert.deepEqual(await codeOf(c), ['no-such-method', 'refused'])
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

// ---- The deriver's asks (2.15) ----

test('a handle says whether it was awaited: its promise is made at the first then (2.15 pick 1)', async () => {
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

test('#groups is held at depth 2: a key\'s first two steps are its row, routed by the first (2.15 pick 2)', async () => {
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

test('a write the hook took goes out later on a reader\'s stream with its number, marked, its key\'s text in its Ack (2.15 pick 3)', async () => {
  const { s, f, res } = await manual()
  let took: Issued | null = null
  const e = { [FROM]: (w: Issued) => { took = w; return 'held' } }
  assert.equal(f.set([keyIn(0), 'n'], 7, { from: e }), 'held')
  const w = took as unknown as Issued
  assert.deepEqual(w.text, [keyIn(0), 'n'])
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

test('a write the hook took is encoded once, at the hook: it sends what fn handed in, whatever its value holds later (2.15 pick 3; write-surface.2)', async () => {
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

test('a caller\'s stream may start a new life under its own id: numbers forgotten, old attempts ended, its count of attempts going on (2.15 pick 4)', async () => {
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

