// C3 (spec/READS.md pick 12): how a link ends. Each end runs once and drops the other ends'
// listeners (`link-ends.2`); `until` takes a Node socket, stream or response, a `ws` socket or a
// WebSocket, by shape, and refuses an HTTP request and anything else `bad-target` (`link-ends.3`);
// a signal or a target carries one listener however many links name it (`link-ends.5`).
// `changes()` ends the same way.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { FeroError } from '../src/error.ts'
import { offHits, switchAllOn, switchOff } from '../src/rule.ts'
import { type Any, rejection, settle, settled } from './script.ts'
import { J, K, start } from './reading.ts'

/** An AbortSignal by its shape, which counts its listeners. */
const signal = (): Any => {
  const fns = new Set<() => void>()
  let adds = 0
  return {
    aborted: false,
    adds: () => adds,
    live: () => fns.size,
    addEventListener(ev: string, fn: () => void) { assert.equal(ev, 'abort'); adds++; fns.add(fn) },
    removeEventListener(_ev: string, fn: () => void) { fns.delete(fn) },
    abort() { this.aborted = true; for (const fn of [...fns]) fn() },
  }
}

/** A target that closes: `kind` names its shape. Its listeners are counted. */
const target = (kind: 'node' | 'ws' | 'browser' | 'request', closed = false): Any => {
  const fns = new Set<() => void>()
  let adds = 0
  const add = (ev: string, fn: () => void): void => { assert.equal(ev, 'close'); adds++; fns.add(fn) }
  const drop = (_ev: string, fn: () => void): void => { fns.delete(fn) }
  const t: Any = { adds: () => adds, live: () => fns.size }
  t.shut = () => {
    if (kind === 'node' || kind === 'request') t.destroyed = true
    else t.readyState = 3
    for (const fn of [...fns]) { if (kind !== 'browser') fns.delete(fn); fn() }
  }
  if (kind === 'node' || kind === 'request') Object.assign(t, { destroyed: closed, once: add, off: drop })
  if (kind === 'request') t.method = 'GET'
  if (kind === 'ws') Object.assign(t, { readyState: closed ? 2 : 1, once: add, removeListener: drop })
  if (kind === 'browser') Object.assign(t, { readyState: closed ? 3 : 1, close: () => {}, onclose: null, addEventListener: add, removeEventListener: drop })
  return t
}

const throwsCode = (fn: () => unknown, code: string, hint?: RegExp): void => {
  assert.throws(fn, (e: unknown) => e instanceof FeroError && e.code === code && (hint === undefined || hint.test(e.hint)), code)
}

test('C3 each end runs once, however often it is called, and drops the other ends\' listeners: disconnect(), a signal, an until, the resource\'s close (link-ends.2)', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  for (const end of ['disconnect', 'signal', 'until', 'close'] as const) {
    const { s: t, f: g } = end === 'close' ? await start() : { s, f }
    const sig = signal()
    const sock = target('node')
    const h = g.data[K].connect({ signal: sig, until: sock })
    await settle()
    assert.equal(sig.live(), 1, end)
    assert.equal(sock.live(), 1, end)
    if (end === 'disconnect') h.disconnect()
    else if (end === 'signal') sig.abort()
    else if (end === 'until') sock.shut()
    else await g.close()
    assert.equal(sig.live(), 0, `${end}: the signal's listener dropped`)
    assert.equal(sock.live(), 0, `${end}: the target's listener dropped`)
    h.disconnect()
    sig.abort()
    sock.shut()
    assert.equal(await settled(h.closed), true, `${end}: closed resolves`)
    assert.deepEqual(t.faults, [])
  }
  // A callback's link the same, and nothing is called after its end.
  const sig = signal()
  const got: unknown[] = []
  const h = f.data[K].connect((v: unknown) => { got.push(v) }, { signal: sig })
  await h.ready
  sig.abort()
  await f.set([K], { n: 2 })
  await settle()
  assert.equal(got.length, 1, 'no call after its signal')
  h.disconnect()
})

test('C3 a signal named by 1,000 links carries one listener, gone with the last; its abort ends each; get() and changes() share it (link-ends.5)', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 }, [J]: { n: 2 } })
  // The script answers no log read: no SUB is answered here, and none needs to be.
  s.auto.subs = false
  const sig = signal()
  const hs: Any[] = []
  for (let i = 0; i < 1000; i++) hs.push((i % 2 === 0 ? f.data[K] : f.data[J].n).connect({ signal: sig }))
  const r = f.data[K].changes({ signal: sig })
  const waits = f.data[K].get({ when: () => false, signal: sig })
  waits.catch(() => {})
  await settle()
  assert.equal(sig.adds(), 1, 'one listener')
  assert.equal(sig.live(), 1)
  for (const h of hs.slice(1)) h.disconnect()
  r.disconnect()
  assert.equal(sig.live(), 1, 'one link and a get still name it')
  sig.abort()
  assert.equal(sig.live(), 0, 'gone with the last')
  assert.equal(await settled(hs[0].closed), true)
  assert.equal((await waits.then(() => null, (e: unknown) => e) as FeroError).code, 'aborted')
  // A new link joins again: one listener again.
  const again = signal()
  const a = f.data[K].connect({ signal: again })
  const b = f.data[J].connect({ signal: again })
  assert.equal(again.adds(), 1)
  a.disconnect()
  b.disconnect()
  assert.equal(again.live(), 0)
  assert.deepEqual(s.faults, [])
})

test('C3 until: a Node socket, stream or response, a ws socket, a WebSocket; one close listener a target; one already closed, or a signal already aborted, ends the link at once and sends nothing (link-ends.3, .5)', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  for (const kind of ['node', 'ws', 'browser'] as const) {
    const t = target(kind)
    const hs = Array.from({ length: 100 }, () => f.data[K].connect({ until: t }))
    await settle()
    assert.equal(t.adds(), 1, `${kind}: one close listener`)
    t.shut()
    for (const h of hs) assert.equal(await settled(h.closed), true, kind)
    assert.equal(t.live(), 0, kind)
  }
  await settle()
  const subs = s.subs.length
  for (const until of [target('node', true), target('ws', true), target('browser', true)]) {
    const h = f.data[J].connect({ until })
    assert.equal(await settled(h.closed), true, 'ended at once')
    assert.equal(until.adds(), 0, 'no listener')
  }
  const gone = new AbortController()
  gone.abort()
  const h = f.data[J].connect({ signal: gone.signal })
  assert.equal(await settled(h.closed), true)
  await settle()
  assert.equal(s.subs.length, subs, 'no SUB')
})

test('C3 until refuses an HTTP request and anything else bad-target, and connect() its other arguments bad-arg, where called; changes() the same (link-ends.3)', async () => {
  const { s, f } = await start()
  const subs = s.subs.length
  const fn = (): void => {}
  for (const until of [target('request'), {}, { addEventListener: () => {} }, { on: () => {}, emit: () => {} }, 5, 'x', null]) {
    throwsCode(() => f.data[K].connect({ until }), 'bad-target')
    throwsCode(() => f.data[K].connect(fn, { until }), 'bad-target')
    throwsCode(() => f.data[K].changes({ until }), 'bad-target')
  }
  throwsCode(() => f.data[K].connect({ until: target('request') }), 'bad-target', /request/)
  for (const args of [[5], [{ x: 1 }], [fn, fn], [fn, 5], [f.data[J]], [{ signal: {} }], [fn, { signal: true }], [{ signal: null }], [fn, {}, 1]]) {
    throwsCode(() => f.data[K].connect(...args), 'bad-arg')
  }
  throwsCode(() => f.data[K].connect({ once: true }), 'bad-arg', /get\(\)/)
  throwsCode(() => f.data[K].connect({ from: 1 }), 'bad-arg', /changes\(/)
  throwsCode(() => f.data[K].connect({ at: 1 }), 'bad-arg', /past\(/)
  // A key an object inherits steers nowhere: the hint is the plain one.
  for (const k of ['constructor', 'toString', '__proto__']) throwsCode(() => f.data[K].connect(JSON.parse(`{"${k}": 1}`)), 'bad-arg', /^connect\(\) takes signal and until\.$/)
  throwsCode(() => f.data[K].changes({ signal: {} }), 'bad-arg', /signal/)
  // A signal that cannot drop its listener is none: at its end the link could not let go.
  const half = { aborted: false, addEventListener: () => {} }
  throwsCode(() => f.data[K].connect({ signal: half }), 'bad-arg', /signal/)
  throwsCode(() => f.data[K].changes({ signal: half }), 'bad-arg', /signal/)
  assert.equal(((await rejection(f.data[K].get({ signal: half }))) as FeroError).code, 'bad-arg')
  // Options are a plain object of data properties, for connect(), get() and changes() alike.
  const getter = Object.defineProperty({}, 'signal', { get: () => new AbortController().signal, enumerable: true })
  const made = new (class Opts { credit = '1MB' })()
  for (const o of [getter, made, Object.defineProperty({}, 'from', { value: 'latest' }), { [Symbol('s')]: 1 }]) {
    throwsCode(() => f.data[K].changes(o), 'bad-arg')
    throwsCode(() => f.data[K].connect(o), 'bad-arg')
    assert.equal(((await rejection(f.data[K].get(o))) as FeroError).code, 'bad-arg')
  }
  await settle()
  assert.equal(s.subs.length, subs, 'nothing sent')
  // Each form is taken.
  const sig = new AbortController()
  for (const h of [f.data[K].connect({}), f.data[K].connect(undefined, { signal: sig.signal }), f.data[K].connect(fn, { until: undefined }), f.data[K].connect(fn, undefined)]) h.disconnect()
})

// Last in the file: switchAllOn() turns on a rule that RULE_OFF switched off.
test('C3 the markers bite switched off: link-ends.2 leaves the other ends\' listeners, .3 takes an HTTP request, .5 puts a listener a link', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  try {
    switchOff('link-ends.2')
    const sig = signal()
    f.data[K].connect({ signal: sig }).disconnect()
    assert.equal(sig.live(), 1, 'off: its listener stays')
    assert.ok(offHits() > 0)
    switchOff('link-ends.3')
    f.data[K].connect({ until: target('request') }).disconnect()
    assert.ok(offHits() > 0)
    switchOff('link-ends.5')
    const many = signal()
    const hs = [f.data[K].connect({ signal: many }), f.data[K].connect({ signal: many })]
    assert.equal(many.adds(), 2, 'off: a listener a link')
    assert.ok(offHits() > 0)
    for (const h of hs) h.disconnect()
  } finally { switchAllOn() }
})
