// A server that says nothing (client DESIGN 2.4; `link-pings.5`): a frozen one still takes a link,
// so the client asks it for a sign of life and leaves it when none comes.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { open } from '../src/index.ts'
import { TICK_MS } from '../src/net.ts'
import { switchAllOn, switchOff } from '../src/rule.ts'
import { WAITS } from '../src/silence.ts'
import { fails, keyIn, opened, Script, settle, settled, type Any } from './script.ts'

/** A row of group 0, which `a` leads. */
const K = keyIn(0)

const start = async (): Promise<{ s: Script, f: Any }> => {
  const s = new Script({ silence: WAITS })
  return { s, f: await opened(s) }
}

/** The script's time to `at`, a live client's tick at a time. */
const until = async (s: Script, at: number): Promise<void> => {
  while (s.now < at) {
    s.tick(Math.min(TICK_MS, at - s.now))
    await settle()
  }
}

test('a write out to a server that froze: one PING a second later, and 2 s after it the link is closed and the write lands at another', async () => {
  const { s, f } = await start()
  const link = s.linkTo('a')
  s.frozen.add('a')
  const h = f.set([K], 1)
  await settle()
  const at = s.now
  await until(s, at + WAITS.ask - TICK_MS)
  assert.equal(s.pings.length, 0)
  await until(s, at + WAITS.ask + TICK_MS)
  assert.deepEqual(s.pings.map((p) => [p.address, p.clock]), [['a', 0]], 'one question, which names no time')
  await until(s, at + WAITS.ask + WAITS.patience - TICK_MS)
  assert.deepEqual([s.pings.length, s.closed.length, await settled(h)], [1, 0, false])
  await until(s, at + WAITS.ask + WAITS.patience + 3 * TICK_MS)
  assert.deepEqual(s.closed, [link])
  assert.equal(await settled(h), true)
  assert.notEqual(s.last().address, 'a')
  assert.equal(s.faults.length, 0, 'a lost link is no fault')
})

test('a server that answers keeps its link, however long an ask takes: asked after 1 s, then every 5 s', async () => {
  const { s, f } = await start()
  s.auto.calls = false
  const h = f.data[K].slow(1, { timeout: '60s' })
  await settle()
  const at = s.now
  await until(s, at + 30_000)
  assert.deepEqual(s.pings.map((p) => Math.floor((p.at - at) / 1000)), [1, 6, 11, 16, 21, 26])
  assert.deepEqual([s.closed.length, await settled(h)], [0, false])
  s.reply(s.last(), { code: 0, result: { value: 7 } })
  s.flush()
  assert.equal(await h, 7)
})

test('a link that nothing waits on is not asked, and its silence begins with the next ask', async () => {
  const { s, f } = await start()
  await until(s, 20_000)
  assert.equal(s.pings.length, 0)
  s.frozen.add('a')
  void f.set([K], 1)
  await settle()
  await until(s, 20_000 + WAITS.ask - TICK_MS)
  assert.equal(s.pings.length, 0)
  await until(s, 20_000 + WAITS.ask + 2 * TICK_MS)
  assert.equal(s.pings.length, 1)
})

test('a link with a subscription alone is asked after 5 s, and a frozen server\'s rows come from another', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  const got: unknown[] = []
  const live = f.data[K].connect((row: Any) => { got.push(row?.n) })
  await settle()
  const address = s.subs[0]!.address
  await until(s, s.now + 12_000)
  assert.equal(s.pings.length, 2, 'it answers')
  s.frozen.add(address)
  const at = s.now
  await until(s, at + WAITS.live + WAITS.patience + 1_000)
  assert.notEqual(s.subs.at(-1)!.address, address)
  s.put({ [K]: { n: 2 } })
  await settle()
  assert.equal(got.at(-1), 2)
  live.disconnect()
})

test('a server that takes a link and gives no HELLO is left after 2 s, for the open\'s next one', async () => {
  const s = new Script({ silence: WAITS })
  s.frozen.add('a')
  const p = open('orders', { hosts: ['a', 'b', 'c'] }, s.client)
  s.pump()
  await until(s, WAITS.patience - TICK_MS)
  assert.equal(await settled(p), false)
  await until(s, WAITS.patience + 1_000)
  assert.equal(await settled(p), true)
  assert.equal(s.pings.length, 0, 'none before the HELLO')
})

test('bytes that end no frame are a sign of life', async () => {
  const { s, f } = await start()
  s.frozen.add('a')
  void f.set([K], 1)
  await settle()
  for (let i = 0; i < 20; i++) {
    await until(s, s.now + 900)
    s.client.heard(s.linkTo('a'))
  }
  assert.deepEqual([s.pings.length, s.closed.length], [0, 0])
})

/** `a` alone answers dials. It freezes with a write out until the client left it, and is back: how long the client waited after its PING. */
const lostOnce = async (s: Script, f: Any): Promise<number> => {
  s.frozen.add('a')
  const [pings, closed] = [s.pings.length, s.closed.length]
  const h = f.set([K], 1)
  await settle()
  for (let i = 0; i < 1_000 && s.pings.length === pings; i++) await until(s, s.now + TICK_MS)
  const from = s.now
  for (let i = 0; i < 10_000 && s.closed.length === closed; i++) await until(s, s.now + TICK_MS)
  const took = s.now - from
  s.frozen.delete('a')
  for (let i = 0; i < 1_000 && !(await settled(h)); i++) await until(s, s.now + 100)
  assert.equal(await settled(h), true)
  return took
}

test('a server left that was only slow doubles the wait, to 32 s at most, and each minute halves it', async () => {
  const { s, f } = await start()
  s.refuse.add('b').add('c')
  s.drop(s.linkTo('b'))
  s.drop(s.linkTo('c'))
  const waits: number[] = []
  for (let i = 0; i < 6; i++) waits.push(Math.round((await lostOnce(s, f)) / 1000))
  assert.deepEqual(waits, [2, 4, 8, 16, 32, 32])
  await until(s, s.now + 5 * 60_000)
  assert.equal(Math.round((await lostOnce(s, f)) / 1000), 2)
})

test('a client that slept past the time reads its sockets before it leaves a link', async () => {
  const { s, f } = await start()
  s.auto.calls = false
  const h = f.data[K].slow(1, { timeout: '24h' })
  await settle()
  s.frozen.add('a')
  await until(s, s.now + WAITS.ask + TICK_MS)
  assert.equal(s.pings.length, 1)
  s.tick(3_600_000)
  await settle()
  assert.equal(s.closed.length, 0, 'the first tick past it')
  s.frozen.delete('a')
  s.client.heard(s.linkTo('a'))
  await until(s, s.now + 900)
  assert.deepEqual([s.closed.length, await settled(h)], [0, false])
})

test('a call out to a server that froze ends unknown, as with any lost link, well before its deadline', async () => {
  const { s, f } = await start()
  s.frozen.add('a')
  const h = f.data[K].pay(1, { timeout: '60s' })
  await settle()
  await until(s, s.now + WAITS.ask + WAITS.patience + 1_000)
  const e = await fails(h)
  assert.deepEqual([e.code, e.outcome], ['unknown', 'unknown'])
})

test('a client given no times asks nothing and leaves nothing', async () => {
  const s = new Script()
  const f = await opened(s) as Any
  s.frozen.add('a')
  void f.set([K], 1)
  await settle()
  await until(s, 20_000)
  assert.deepEqual([s.pings.length, s.closed.length], [0, 0])
})

test('link-pings.5 off: a silent link is kept, and the write waits with it', async () => {
  const { s, f } = await start()
  switchOff('link-pings.5')
  try {
    s.frozen.add('a')
    const h = f.set([K], 1)
    await settle()
    await until(s, s.now + 20_000)
    assert.deepEqual([s.closed.length, await settled(h)], [0, false])
  } finally {
    switchAllOn()
  }
})
