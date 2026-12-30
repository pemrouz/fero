// The line in development (`link-ends.6`; spec/READS.md pick 14 and C10): the handle of an open
// link that nothing can end, collected, gives one line with its path, and the link runs on. The
// collector is run by hand here, twice, in a macrotask of its own, so a handle that app code let
// go is gone by then.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import v8 from 'node:v8'
import vm from 'node:vm'
import { PassThrough } from 'node:stream'
import { open, type OpenOptions } from '../src/index.ts'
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
  `fero: a link on ${path} was collected while open, with no signal, until or parent; it still runs. End it with disconnect(), a signal or until.`

test('C10 a link with no end whose handle is collected gives one line with its path, and runs on (link-ends.6)', async () => {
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
  assert.deepEqual(s.said.toSorted(), ['orders', `orders.${J}.n`, `orders.${K}`, `orders.${M}`, `orders.${M}.n`].map(line).toSorted())
  got.length = 0
  s.put({ [K]: { n: 2 } })
  await go(s)
  assert.equal(got.length, 2, 'the row\'s link and the root\'s run on')
  await collect()
  assert.equal(s.said.length, 5, 'one line a link')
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

test('C10 out of development no link gives a line (link-ends.6)', async () => {
  const { s, f } = await start(false)
  const drop = (): void => { f.data[K].connect(() => {}) }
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
    await settle()
    await collect()
    assert.deepEqual(s.said, [])
    assert.ok(offHits() > 0, 'the marker was reached')
  } finally { switchAllOn() }
})
