// C1 of spec/READS.md (SURFACE 5.21): `at(...keys)` builds the lens the Proxy builds (`lens.4`,
// pick 22), and a step into an array by a name is `bad-path` where it is read (`lens.6`, pick 23):
// by `get()`, and by a link, whose `ready` and `closed` reject. And the words fero keeps on a lens
// (`methods.5`; spec/METHODS.md, D2). Each test goes red on the mistake it names.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import { FeroError } from '../src/error.ts'
import { type LensHost, isTaken, lens } from '../src/lens.ts'
import { switchAllOn, switchOff } from '../src/rule.ts'
import { Script, lastWrite, opened, rejection, settle, settled, throwsCode, type Any } from './script.ts'
import { K, start } from './reading.ts'

// ---- at() (lens.4) ----

test('C1 at(): on the handle and on every lens, the same lens as the Proxy\'s steps, and the same write', async () => {
  const s = new Script()
  const f: Any = await opened(s)
  const same = (a: Any, b: Any): void => { assert.equal(String(a), String(b)) }
  same(f.at(K, 'n'), f.data[K].n)
  same(f.data.at(K, 'n'), f.data[K].n)
  same(f.data[K].at('a', 'b'), f.data[K].a.b)
  same(f.data[K].a.at('b').at('c'), f.data[K].a.b.c)
  same(f.at(), f.data)
  assert.equal(typeof f.at(K), 'function', 'a lens')
  // A write through it is the write of the Proxy's lens.
  await f.at(K, 'n').set(5)
  const a = lastWrite(s).write.change
  await f.data[K].n.set(5)
  const b = lastWrite(s).write.change
  assert.deepEqual([a.rows, a.path], [b.rows, b.path])
  assert.deepEqual([a.rows, a.path], [[K], ['n']])
})

test('C1 at(): a finite number is its text; any other kind, and __proto__, is bad-key at the call', async () => {
  const s = new Script()
  const f: Any = await opened(s)
  for (const [n, text] of [[1, '1'], [0, '0'], [-0, '0'], [1.5, '1.5'], [-2, '-2'], [1e21, '1e+21']] as const) {
    assert.equal(String(f.at(n)), `orders.${text}`, String(n))
    assert.equal(String(f.at(n)), String(f.data[n]), String(n))
  }
  await f.at(1, 'n').set(2)
  assert.deepEqual([lastWrite(s).write.change.rows, lastWrite(s).write.change.path], [['1'], ['n']], 'the row of the text 1')
  // The same write as the Proxy's, for every number: a step is text once it is a lens's.
  for (const n of [1, -0, 1.5, 1e21, 2 ** 60]) {
    const a = await f.at(n, n).set(1)
    const b = await f.data[n][n].set(1)
    assert.equal(a.version !== undefined && b.version !== undefined, true, String(n))
    assert.deepEqual(a.key, b.key, String(n))
  }
  await f.at(K, 3).set(2)
  assert.deepEqual(lastWrite(s).write.change.path, ['3'])
  const sent = s.got.length
  for (const k of [Number.NaN, Infinity, -Infinity, 1n, null, undefined, true, {}, [], ['a'], Symbol('k'), () => 1, f.data.x, new String('a')]) {
    throwsCode(() => f.at(k), 'bad-key')
    throwsCode(() => f.data[K].at('a', k), 'bad-key')
  }
  throwsCode(() => f.at('__proto__'), 'bad-key', /__proto__/)
  throwsCode(() => f.data.at(K, '__proto__'), 'bad-key')
  throwsCode(() => f.data[K].at('a', '__proto__', 'b'), 'bad-key')
  assert.equal(s.got.length, sent, 'nothing sent')
})

test('C1 at(): a probe name is a key like any other', async () => {
  const s = new Script()
  const f: Any = await opened(s)
  for (const p of ['then', 'toJSON', 'constructor', '$$typeof', 'asymmetricMatch', 'nodeType', 'subscribe']) {
    assert.equal(f.data[p], undefined, `${p} through the Proxy reads undefined`)
    assert.equal(String(f.at(p)), `orders.${p}`)
    assert.equal(String(f.at(K, p, 'x')), `orders.${K}.${p}.x`)
    assert.equal(typeof f.at(p), 'function')
  }
  // Awaiting one gives it back: its own `then` is a probe.
  const t = f.at('then')
  assert.equal(await t, t)
  await f.at('then').set(1)
  assert.deepEqual(lastWrite(s).write.change.rows, ['then'])
})

// ---- A name into an array (lens.6) ----

const ROW = { items: [10, 20], a: { b: 1 } }

test('C1 lens.6: get() of a step into an array by a name rejects bad-path, held or not; by an index it reads', async () => {
  for (const held of [false, true]) {
    const { s, f } = await start()
    s.put({ [K]: ROW })
    if (held) await f.data[K].connect().ready
    const trips = s.subs.length
    for (const name of ['length', '01', '-1', 'x', '1.0', '4294967295']) {
      const e = await rejection(f.data[K].items[name].get())
      assert.ok(e instanceof FeroError && e.code === 'bad-path', `${name}, ${held ? 'held' : 'a trip'}: ${String(e)}`)
      assert.deepEqual(e.key, [K, 'items', name])
      assert.ok(e instanceof FeroError && e.code === 'bad-path')
      const v = await rejection(f.data[K].items[name].get({ version: true }))
      assert.ok(v instanceof FeroError && v.code === 'bad-path', `${name} with its version`)
      const deeper = await rejection(f.data[K].items[name].x.get())
      assert.ok(deeper instanceof FeroError && deeper.code === 'bad-path', `${name}.x`)
    }
    assert.equal(await f.data[K].items[0].get(), 10)
    assert.equal(await f.data[K].items['1'].get(), 20)
    assert.equal(await f.data[K].items[5].get(), undefined, 'past its end: no value, no refusal')
    assert.equal(await f.data[K].a.length.get(), undefined, 'a name into an object is a field')
    if (held) assert.equal(s.subs.length, trips, 'no trip')
  }
})

test('C1 lens.6: a link that steps into an array by a name: its ready and closed reject bad-path, and no call comes', async () => {
  const { s, f } = await start()
  s.put({ [K]: ROW })
  for (const withFn of [false, true]) {
    const calls: unknown[] = []
    const h = withFn ? f.data[K].items.length.connect((v: unknown) => { calls.push(v) }) : f.data[K].items.length.connect()
    const r = await rejection(h.ready)
    assert.ok(r instanceof FeroError && r.code === 'bad-path', String(r))
    const c = await rejection(h.closed)
    assert.ok(c instanceof FeroError && c.code === 'bad-path')
    assert.deepEqual(calls, [])
  }
  // A link it was fine for, until a commit made an array of what it steps into by a name: it
  // ends at that commit, with a callback or with none.
  for (const withFn of [true, false]) {
    const { s: t, f: g } = await start()
    t.put({ [K]: ROW })
    const calls: unknown[] = []
    const h = withFn ? g.data[K].a.b.connect((v: unknown) => { calls.push(v) }) : g.data[K].a.b.connect()
    await h.ready
    await settle()
    assert.equal(await settled(h.closed), false, 'live')
    t.put({ [K]: { a: [5] } })
    await settle()
    const c = await rejection(h.closed)
    assert.ok(c instanceof FeroError && c.code === 'bad-path', `a callback: ${withFn}`)
    t.put({ [K]: { a: { b: 2 } } })
    await settle()
    assert.deepEqual(calls, withFn ? [1] : [], 'none after its end')
    assert.equal(t.printed.length, 0)
  }
})

// ---- Fero's own words (methods.5) ----

test('C1: isTaken() is each word the lens hands to no method, read from its own source: on a row, and on the root', () => {
  const text = fs.readFileSync(new URL('../src/lens.ts', import.meta.url), 'utf8')
  const words = [...new Set([...text.matchAll(/'([$\w]+)'/g)].map((m) => m[1] as string))]
  assert.ok(words.length > 45, `${words.length} words`)
  const called: string[] = []
  const no = (): never => { throw new Error('a verb') }
  const host: LensHost = { name: 'orders', every: true, write: no, touch: no, get: no, connect: no, changes: no, past: no,
    call: (_steps, method) => { called.push(String(method)) } }
  for (const path of [['k'], []]) {
    for (const w of [...words, 'sell', 'toString']) {
      called.length = 0
      let l = lens(host, path) as Any
      try { l = l[w]; l('x') } catch { /* not a method's */ }
      assert.equal(isTaken(w, path.length === 1), called[0] !== w, `${w} on [${path}]`)
    }
  }
})

// Last, since a switch here ends a rule RULE_OFF switched off for the file.
test('C1: the markers bite switched off', async () => {
  const { s, f } = await start()
  s.put({ [K]: ROW })
  try {
    // Off, a key is taken as its text whatever its kind.
    switchOff('lens.4')
    assert.doesNotThrow(() => f.at('__proto__'))
    // Off, a name steps into an array as into an object: its length is read.
    switchOff('lens.6')
    assert.equal(await f.data[K].items.length.get(), 2)
  } finally {
    switchAllOn()
  }
})
