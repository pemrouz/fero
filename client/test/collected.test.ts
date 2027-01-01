// The line in development (`link-ends.6`; spec/READS.md pick 14 and C10): the handle of an open
// link that nothing can end, collected, leaves the link running, and a second on the same path
// gives one line with the path. The collector is run by hand here, twice, in a macrotask of its own, so a handle that app code let
// go is gone by then.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import v8 from 'node:v8'
import vm from 'node:vm'
import { PassThrough } from 'node:stream'
import { open } from '../src/index.ts'
import type { OpenOptions } from '../src/types.ts'
import { startClient, stopClient } from '../src/live.ts'
import { half } from '../src/node.ts'
import { offHits, switchAllOn, switchOff } from '../src/rule.ts'
import { Script, settle, type Any } from './script.ts'
import { J, K, M, go, keeper } from './reading.ts'

v8.setFlagsFromString('--expose-gc')
const gc = vm.runInNewContext('gc') as () => void

const later = (): Promise<void> => new Promise((ok) => { setTimeout(ok, 0) })
/** The collector runs, and then what a registry was told of it. */
const collect = async (): Promise<void> => {
  for (let i = 0; i < 2; i++) { await later(); gc() }
  await later()
}

/** A script whose client is told the app is in development, unless not, with `orders` open and rows in it. */
const start = async (development = true, opts: Partial<OpenOptions> = {}): Promise<{ s: Script, f: Any }> => {
  const s = new Script({ untyped: { development } })
  const o = open('orders', { hosts: ['a', 'b', 'c'], linger: { ms: 0 }, ...opts }, s.client)
  s.pump()
  await go(s)
  s.put({ [K]: { n: 1 }, [J]: { n: 1 }, [M]: { n: 1 } })
  const f = await o as Any
  await go(s)
  return { s, f }
}

const line = (path: string): string =>
  `fero: another link on ${path} was collected while open, with no signal, until or parent; each of them still runs. End such a link with disconnect(), a signal or until.`

test('C10 a link with no end whose handle is collected runs on, and a second on its path gives one line with the path (link-ends.6)', async () => {
  const { s, f } = await start()
  const { fn, got } = keeper()
  // Made in a function of its own, whose frame is gone when the collector runs.
  const drop = async (): Promise<void> => {
    f.data[K].connect(fn)
    f.data[J].n.connect(fn)
    f.data.connect(fn)
    // One whose `ready` was waited for: the promise gives the handle, and does not keep it.
    await f.data[M].connect(fn).ready
    void f.data[M].n.connect(fn).ready
  }
  await drop()
  await go(s)
  assert.deepEqual(s.said, [], 'a handle not collected yet says nothing')
  await collect()
  assert.deepEqual(s.said, [], 'one on a path may be meant to live as long as the program')
  await drop()
  await go(s)
  await collect()
  assert.deepEqual(s.said.toSorted(), ['orders', `orders.${J}.n`, `orders.${K}`, `orders.${M}`, `orders.${M}.n`].map(line).toSorted())
  got.length = 0
  s.put({ [K]: { n: 2 } })
  await go(s)
  assert.equal(got.length, 4, 'the row\'s two links and the root\'s run on')
  await collect()
  assert.equal(s.said.length, 5, 'one line a link')
})

test('C10 a lost link that has ended counts for nothing: the next on its path gives no line (link-ends.6)', async () => {
  const { s, f } = await start()
  const drop = (on: Any): void => { on.data[K].connect(() => {}) }
  drop(f)
  await go(s)
  await collect()
  await f.close()
  const again = open('orders', { hosts: ['a', 'b', 'c'] }, s.client)
  s.pump()
  await go(s)
  const g = await again as Any
  drop(g)
  await go(s)
  await collect()
  assert.deepEqual(s.said, [])
  drop(g)
  await go(s)
  await collect()
  assert.deepEqual(s.said, [line(`orders.${K}`)])
})

test('C10 a link that app code can still end gives no line: its handle or its disconnect held, a signal, an until, a loop; nor one that has ended (link-ends.6)', async () => {
  const { s, f } = await start()
  const { fn } = keeper()
  const gone: WeakRef<object>[] = []
  const held: unknown[] = []
  const signal = new AbortController()
  const until = new PassThrough()
  const letGo = (h: Any): Any => { gone.push(new WeakRef(h)); return h }
  const drop = (): void => {
    letGo(f.data[K].connect(fn, { signal: signal.signal }))
    letGo(f.data[K].connect(fn, { until }))
    letGo(f.data[K].connect(fn)).disconnect()
    held.push(f.data[J].connect(fn))
    held.push(f.data[J].n.connect(fn).disconnect)
    // A loop over a handle nothing else names.
    held.push(f.data[K].connect()[Symbol.asyncIterator]())
  }
  drop()
  await go(s)
  await collect()
  assert.deepEqual(gone.map((r) => r.deref()), [undefined, undefined, undefined], 'their handles were collected')
  assert.deepEqual(s.said, [])
  // Held to here.
  assert.equal(held.length, 3)
  ;(held[1] as () => void)()
  signal.abort()
  until.destroy()
})

test('C10 what fero holds for itself gives no line: an open\'s whole, and a get() that waits (link-ends.6)', async () => {
  const { s, f } = await start(true, { hold: 'all' } as Partial<OpenOptions>)
  const p = f.data[K].get({ when: (v: Any) => v.n === 5 })
  await go(s)
  await collect()
  assert.deepEqual(s.said, [])
  s.put({ [K]: { n: 5 } })
  await go(s)
  assert.deepEqual(await p, { n: 5 })
})

test('C10 a row\'s key goes into the line cleaned: one line, whatever is in it', async () => {
  const { s, f } = await start()
  const drop = (): void => { f.data['a\nfero: b\u001b[2J'].connect(() => {}) }
  drop()
  drop()
  await go(s)
  await collect()
  assert.equal(s.said.length, 1)
  assert.doesNotMatch(s.said[0] as string, /[\n\u001b]/)
  assert.match(s.said[0] as string, /^fero: another link on orders\.a.*fero: b/)
})

test('C10 a client on Node told that the app is in development gives the line (link-ends.6)', async () => {
  const lines: string[] = []
  const write = process.stderr.write
  process.stderr.write = ((x: Any) => { lines.push(String(x)); return true }) as typeof write
  try {
    // No server is there: the open goes on without one.
    const client = startClient(half, 'p', true)
    const f = await open('orders', { hosts: ['127.0.0.1:1'], connect: { wait: 100 } }, client) as Any
    const drop = (): void => { f.data[K].connect(() => {}) }
    drop()
    drop()
    await collect()
    await f.close()
  } finally {
    process.stderr.write = write
    stopClient()
  }
  assert.deepEqual(lines.filter((x) => x.includes('collected')), [`${line(`orders.${K}`)}\n`])
})

test('C6 the last close(), and the client\'s end, let go of every row a size keeps, though app code holds a handle of a link: one whose link had ended, and one whose link ends so (share.3)', async () => {
  for (const ends of ['close', 'client']) {
    const { s, f } = await start(false, { hold: '1MB' } as Partial<OpenOptions>)
    const rows: WeakRef<object>[] = []
    const visit = async (): Promise<Any> => {
      const h = f.data[K].connect()
      await h.ready
      rows.push(new WeakRef(h.value))
      h.disconnect()
      const g = f.data[J].connect()
      await g.ready
      rows.push(new WeakRef(g.value))
      // The last to end: the store still names the last row it let go of.
      return f.data[M].connect().ready
    }
    const held = await visit()
    await go(s)
    await collect()
    assert.notEqual(rows[0]?.deref(), undefined, 'K is kept')
    if (ends === 'close') await f.close(); else s.client.end()
    await go(s)
    await collect()
    assert.deepEqual(rows.map((r) => r.deref()), [undefined, undefined], ends)
    // Held to here.
    assert.throws(() => held.value, { code: 'ended' })
  }
})

test('C10 out of development no link gives a line (link-ends.6)', async () => {
  const { s, f } = await start(false)
  const drop = (): void => { f.data[K].connect(() => {}) }
  drop()
  drop()
  await settle()
  await collect()
  assert.deepEqual(s.said, [])
})

// Last in the file: a test that switches a rule off resets every rule after it.
test('C10 the marker bites: off, a handle collected gives no line (link-ends.6)', async () => {
  try {
    switchOff('link-ends.6')
    const { s, f } = await start()
    const drop = (): void => { f.data[K].connect(() => {}) }
    drop()
    drop()
    await settle()
    await collect()
    assert.deepEqual(s.said, [])
    assert.ok(offHits() > 0, 'the marker was reached')
  } finally { switchAllOn() }
})
