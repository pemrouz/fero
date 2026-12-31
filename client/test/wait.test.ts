// When an attempt goes again and when it gives up (client DESIGN 2.4 and 2.5): the waits after a
// "not now", a link that is lost or cannot be dialed, and a write never sent.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { WRITE_MS } from '../src/attempts.ts'
import { NOT_NOW_MS } from '../src/route.ts'
import { AGAIN_MS } from '../src/net.ts'
import { FeroError, streamHex } from '../src/error.ts'
import { versionText } from '../src/codec/version.ts'
import { slotOfText } from '../src/codec/slot.ts'
import { type Handle } from '../src/handle.ts'
import { type Opened } from '../src/index.ts'
import { type Any, type Got, type Script, answer, codeOf, groupOfSlot, keyIn, layout, manual, notNow, opened, rejection, sent, settle, settled, slotMate, slotOfAsk } from './script.ts'

// ---- Not now (route-smart.2) ----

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

// ---- Behind a call (2.4, "The wait after not now") ----

/** An open resource and one row of it, whose asks the test answers itself. */
const oneRow = async (): Promise<{ s: Script, f: Opened, k: string, row: Any }> => {
  const { s, f } = await manual()
  return { s, f, k: keyIn(0), row: (f.data as Any)[keyIn(0)] }
}

/** Refuses each of `asks` as a leader does while the first call's run is live: the one after it `retry`, the rest `gap`. */
const refuse = async (s: Script, asks: readonly Got[]): Promise<void> => {
  for (const [i, g] of asks.entries()) await answer(s, g, i === 0 ? { code: 142, retryAfter: 0 } : { code: 144 })
}

test('calls to one row go at once, and one told not now goes again on the clock while the call before it runs (V5-112)', async () => {
  const { s, row } = await oneRow()
  const calls = [1, 2, 3].map((n) => row.ping(n) as Handle<unknown>)
  await settle()
  const first = s.kind('call')
  assert.deepEqual(first.map((g) => [g.ask.numbers.number, g.ask.copy]), [[1, 0], [2, 0], [3, 0]], 'each goes once at once')
  const n = s.got.length
  await refuse(s, first.slice(1))
  s.tick(NOT_NOW_MS)
  assert.deepEqual(sent(s, n).sort(), [[2, 1, 'a'], [3, 1, 'a']], 'the first call has no answer yet')
  for (const [i, g] of [first[0]!, ...s.got.slice(n)].entries()) await answer(s, g, { result: { value: i } })
  assert.deepEqual(await Promise.all(calls), [0, 1, 2])
})

test('a call behind a write that waits for a call\'s end waits with it, and goes with it', async () => {
  const { s, f, k, row } = await oneRow()
  void row.ping(1)
  f.set([k], 2)
  void row.ping(3)
  await settle()
  const [call, ...rest] = s.got.filter((g) => g.ask.kind !== 'hint') as [Got, ...Got[]]
  const n = s.got.length
  await refuse(s, rest)
  s.tick(5 * NOT_NOW_MS)
  assert.deepEqual(sent(s, n), [], 'no time ends the wait')
  assert.equal(s.client.due(), 10_000, 'and none asks for a tick but the calls\' deadline')
  await answer(s, call, { result: { value: null } })
  assert.deepEqual(sent(s, n), [[2, 1, 'a'], [3, 1, 'a']])
})

test('writes behind a call go together at its end, in order, up to the next call to the row; one to another row of the slot does not wait for that call', async () => {
  const { s, f, k, row } = await oneRow()
  void row.ping(1)
  for (const v of [2, 3]) f.set([k], v)
  void row.ping(4)
  f.set([k], 5)
  f.set([slotMate(k)], 6)
  await settle()
  const [call, ...rest] = s.got.filter((g) => g.ask.kind !== 'hint') as [Got, ...Got[]]
  const n = s.got.length
  await refuse(s, rest)
  s.tick(NOT_NOW_MS)
  assert.deepEqual(sent(s, n), [])
  await answer(s, call, { result: { value: null } })
  assert.deepEqual(sent(s, n).map((x) => x[0]), [2, 3, 4], 'up to the next call')
  await answer(s, s.got[n + 2]!, { result: { value: null } })
  assert.deepEqual(sent(s, n).map((x) => x[0]), [2, 3, 4, 5, 6])
})

test('an ask behind a call goes when the call ends with no answer: past its deadline, or its link lost', async () => {
  {
    const { s, f, k, row } = await oneRow()
    const c = row.call('ping', 1, { timeout: 200 }) as Handle<unknown>
    const w = f.set([k], 2)
    await settle()
    const n = s.got.length
    await answer(s, s.last(), { code: 142, retryAfter: 0 })
    s.tick(199)
    assert.deepEqual(sent(s, n), [])
    s.tick(1)
    await settle()
    assert.deepEqual(await codeOf(c), ['timeout', 'unknown'])
    assert.deepEqual(sent(s, n), [[2, 1, 'a']], 'the run may be live still')
    await notNow(s, s.last(), 142)
    assert.deepEqual(sent(s, n), [[2, 1, 'a'], [2, 2, 'a']], 'so with no call before it, a clock again')
    await answer(s, s.last(), { version: { epoch: 0, seq: 1 } })
    assert.equal((await w).version, versionText(0, 1))
  }
  {
    const { s, f, k, row } = await oneRow()
    const c = row.ping(1) as Handle<unknown>
    f.set([k], 2)
    await settle()
    const n = s.got.length
    await answer(s, s.last(), { code: 142, retryAfter: 0 })
    s.drop(s.last().link)
    await settle()
    s.tick(AGAIN_MS)
    await settle()
    assert.deepEqual(await codeOf(c), ['unknown', 'unknown'])
    assert.deepEqual(sent(s, n).map((x) => [x[0], x[1]]), [[2, 1]])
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

test('a block-140 code never reaches app code: no-leader and retry are never final (route-smart.2)', async () => {
  const { s, f } = await manual()
  const h = f.set([keyIn(1)], 1)
  await settle()
  await answer(s, s.last(), { code: 142, retryAfter: 0 })
  await answer(s, s.last(), { code: 140, retryAfter: 0 })
  assert.equal(await settled(h), false)
})

// ---- A link lost, or not up yet ----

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

// ---- A write's time ----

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

test('a sent write waits past 10 s: it ends only at a definite answer', async () => {
  const { s, f } = await manual()
  const h = f.set([keyIn(0)], 1)
  await settle()
  s.tick(WRITE_MS * 3)
  assert.equal(await settled(h), false)
})
