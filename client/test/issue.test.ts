// What is refused where it is called, with nothing sent and no number taken (client DESIGN 2.3,
// 2.11).
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { codeName } from '../src/codec/code.ts'
import { FeroError, refused } from '../src/error.ts'
import { FROM, refusalOf } from '../src/write.ts'
import { op, open } from '../src/index.ts'
import { Client } from '../src/client.ts'
import { MARK_STREAM } from '../src/codec/record.ts'
import { deep, fails, keyIn, opened, Script, settle, throwsCode, type Any } from './script.ts'

test('the checks at issue refuse, send nothing and take no number (write-surface.3)', async () => {
  const s = new Script()
  const f = await opened(s)
  const k = keyIn(0)
  assert.equal((await fails(f.set(['', 'x'], 1))).code, 'invalid-key')
  assert.equal((await fails(f.set([k, ''], 1))).code, 'invalid-key')
  assert.equal((await fails(f.set(['constructor'], 1))).code, 'invalid-key')
  assert.equal((await fails(f.set([k, 'toString'], 1))).code, 'invalid-key')
  assert.equal((await fails(f.set([k, '__proto__'], 1))).code, 'invalid-key')
  assert.equal((await fails(f.set([k, true], 1))).code, 'invalid-key')
  // A number step at or past 2^53 (V5-61), in the row key, the path and a remove; one below it, and its text, are taken.
  for (const n of [2 ** 53, 2 ** 53 + 2, -(2 ** 53), Infinity]) {
    assert.equal((await fails(f.set([n], 1))).code, 'invalid-key', String(n))
    assert.equal((await fails(f.set([k, 'x', n], 1))).code, 'invalid-key', String(n))
    assert.equal((await fails(f.remove([k, n]))).code, 'invalid-key', String(n))
  }
  assert.equal((await fails(f.set([k, ...Array(10).fill('p')], deep(55)))).code, 'unencodable')
  const e = await fails(f.remove([k, '']))
  assert.deepEqual([e.code, e.outcome, e.resource], ['invalid-key', 'refused', 'orders'])
  assert.equal(s.kind('write').length, 0, 'nothing sent')
  await f.set([k], 1)
  assert.equal(s.last().ask.numbers.number, 1, 'no number taken by a refusal')
  // Below the bound a number step is taken as its text, and so is a text of 2^53's own digits.
  await f.set([k, 2 ** 53 - 1], 2)
  assert.equal(s.last().ask.numbers.number, 2)
  await f.set([k, String(2 ** 53)], 3)
  assert.equal(s.last().ask.numbers.number, 3, 'a text step is no number step')
})

test('an assignment throws a refusal at issue, and so does delete', async () => {
  const s = new Script()
  const f = await opened(s)
  assert.throws(() => { (f.data as Any)[''] = 1 }, (e: unknown) => e instanceof FeroError && e.code === 'invalid-key')
  assert.throws(() => { (f.data as Any).k.n = 1n }, (e: unknown) => e instanceof FeroError && e.code === 'unencodable')
  assert.throws(() => { delete (f.data as Any).k[''] }, (e: unknown) => e instanceof FeroError && e.code === 'invalid-key')
  ;(f.data as Any).k.n = 5
  delete (f.data as Any).k.m
  await settle()
  const [set, remove] = s.kind('write').map((g) => (g.ask.item as { write: { change: unknown } }).write.change)
  assert.deepEqual(set, { type: 'update', rows: ['k'], path: ['n'], at: null, value: 5 })
  assert.deepEqual(remove, { type: 'remove', rows: ['k'], path: ['m'], at: null, value: undefined })
})

test('a key with no text form and a call path with no UTF-8 form are refusals at issue, never a throw (error-shape.1)', async () => {
  const s = new Script()
  const f = await opened(s)
  const bare = Object.create(null) as object
  const loud = { toString: (): string => { throw new Error('no text') } }
  for (const step of [bare, loud]) {
    assert.equal((await fails(f.set([step as never], 1))).code, 'invalid-key')
    assert.equal((await fails(f.remove([step as never]))).code, 'invalid-key')
  }
  const e = await fails((f.data as Any).k['a\ud800'].m() as PromiseLike<unknown>)
  assert.equal([e.code, e.outcome].join(' '), 'unencodable refused')
  assert.equal((await fails(f.set(['k', 'a\ud800'], 1))).code, 'unencodable', 'as a write with the same step')
  assert.equal(s.kind('call').length + s.kind('write').length, 0, 'nothing went out')
})

// ---- The root takes no write ----

test('the root takes no write: bad-path', async () => {
  const s = new Script()
  const f = await opened(s)
  assert.equal((await fails(f.set([], 1))).code, 'bad-path')
  assert.throws(() => (f.data as Any)(), (e: unknown) => e instanceof FeroError && e.code === 'bad-path')
  assert.equal((await fails(f.set('a' as never, 1))).code, 'bad-path', 'a path that is not an array')
})

test('W2: a write at the root, in every form, is bad-path with nothing sent, its hint naming the ways and fero.drop (write-surface.5; spec/SURFACE.md 5.10 pick 2)', async () => {
  const s = new Script()
  const f = await opened(s)
  const data = f.data as Any
  const root = (e: FeroError, form: string): void => {
    assert.equal(e.code, 'bad-path', form)
    assert.match(e.hint, /each row, or each room, on its own/, form)
    assert.match(e.hint, /fero\.drop\(name\), which is not built yet/, form)
  }
  root(await fails(f.set([], 1)), 'f.set([], v)')
  root(await fails(f.remove([])), 'f.remove([])')
  root(await fails(data.set(1)), 'f.data.set(v)')
  root(await fails(data.remove()), 'f.data.remove()')
  root(await fails(f.batch([{ key: [], value: 1 }])), 'a batch item of key []')
  root(await fails(f.batch([{ key: [keyIn(0)], value: 1 }, { key: [], remove: true }])), 'a second item of key []')
  root(await fails(f.set([], () => 1)), 'set(fn) at the root')
  root(await fails(data.set(() => 1)), 'f.data.set(fn)')
  assert.equal(s.kind('write').length, 0, 'nothing sent')
})

// ---- What is not built yet ----

test('what is not built yet is refused where it is called, and its hint says so', async () => {
  const s = new Script()
  const f = await opened(s)
  const lens = (f.data as Any).k
  throwsCode(() => lens.at('x'), 'bad-path', /not built yet/)
  throwsCode(() => lens.changes(), 'no-such-method', /not built yet/)
  throwsCode(() => lens.past(), 'no-such-method', /not built yet/)
  // batch() is the handle's (spec/SURFACE.md 5.8 pick 9): on a lens, its hint names it there.
  throwsCode(() => lens.batch([]), 'no-such-method', /f\.batch/)
  throwsCode(() => lens.scan(), 'no-such-method', /not built yet/)
  // get's and connect's options: get() and connect() themselves are built.
  const g = await fails(lens.get({ consistency: 'any' }))
  assert.equal(g.code, 'bad-arg')
  assert.match(g.hint, /not built yet/)
  throwsCode(() => lens.connect({ signal: null }), 'bad-target', /not built yet/)
  throwsCode(() => lens.connect(5), 'bad-arg', /not built yet/)
  for (const opts of [{ while: 'session' }, { once: 'x' }, { timeout: 5 }, { if: { lock: 'x' } }, { if: { version: '11', equals: 1 } }, { from: {} }, 5]) {
    const e = await fails(f.set(['k'], 1, opts))
    assert.equal(e.code, 'bad-arg', JSON.stringify(opts))
  }
  const h = f.set(['k'], 1)
  assert.equal((await fails(h.received)).code, 'bad-arg')
  assert.equal((await fails(h.replicated)).code, 'bad-arg')
  await h
})

test('no hint or message a user reads names a build step or a slice', async () => {
  const s = new Script()
  const f = await opened(s)
  const lens = (f.data as Any).k
  const texts: string[] = []
  const take = (e: unknown): void => {
    if (e instanceof FeroError) texts.push(e.hint, e.message)
    else if (e instanceof Error) texts.push(e.message)
  }
  const tryIt = (fn: () => unknown): void => { try { fn() } catch (e) { take(e) } }
  for (const fn of [() => lens.at('x'), () => lens.changes(), () => lens.past(), () => lens.batch([]), () => lens.scan(),
    () => lens.connect({ until: 1 }), () => lens.connect(5), () => (f.data as Any).filter(1)]) tryIt(fn)
  take(await fails(lens.get({ consistency: 'any' })))
  for (const w of [f.set(['k'], 1n), f.set(['k'], 1, { while: 'session' }), f.set(['k'], 1, { if: { lock: 'x' } })]) take(await fails(w))
  // A ttl's and a touch's refusals (spec/SURFACE.md 5.13 pick 12), and the leader's bad-arg of a
  // touch with no ttl (pick 7).
  for (const w of [f.set(['k'], 1, { ttl: 0 }), f.set(['k', 'n'], 1, { ttl: 5 }), f.remove(['k'], { ttl: 5 }), f.touch(['k'], { ttl: 5, lease: 5 }),
    f.touch(['k', 'n'], { ttl: 5 }), f.set(['k'], () => 1, { ttl: 5 })]) take(await fails(w))
  const leader = { ask: 0, stage: 0, code: 7, version: null, skipped: false, retryAfter: null, where: null, current: null, reason: null, result: null, methods: 0, check: null }
  take(refusalOf(leader as Any, { outcome: 'refused', resource: 'r', key: ['k'] }, true))
  // set(fn)'s refusals (spec/SURFACE.md 5.10 picks 2, 4, 6 and 7).
  for (const w of [f.set([], () => 1), f.set(['k'], () => 1, { from: {} }), f.set(['k'], () => 1, { if: { absent: true } }), f.set(['k'], () => () => 1)]) take(await fails(w))
  take(await fails(f.batch([{ key: ['k'], value: () => 1 }])))
  const h = f.set(['k'], 1)
  take(await fails(h.received))
  take(await fails(h.replicated))
  await h
  for (const opts of [{ hosts: 'a', rendezvous: 'x' }, { hosts: 'a', hold: 'all' }, { hosts: [] }, { rendezvous: [] }]) {
    take(await open('x', opts as Any, s.client).then(() => null, (e: unknown) => e))
  }
  take(await open('x', { hosts: 'a' }).then(() => null, (e: unknown) => e))
  for (let n = 0; n < 256; n++) {
    const name = codeName(n)
    if (name !== null) take(refused(name, 'r'))
  }
  // A link fault's text, which the fault printer shows: a SUB, which a client is never sent.
  s.bytes(s.last().link, Uint8Array.of(0x30, 0, 0, 0, 0, 0))
  s.flush()
  assert.ok(s.faults.length > 0)
  for (const e of s.faults) take(e)
  assert.ok(texts.length > 80)
  for (const t of texts) assert.doesNotMatch(t, /\b(slice|step) ?[0-9A-Z]|\b[A-Z][0-9]+[a-z]?\b/, t)
})

// ---- Methods only (spec/SURFACE.md 5.10) ----

test('M1: with a method table known, a client\'s plain write in each form is methods-only, its hint naming the methods, and no frame is sent; a call and a get go (write-surface.14)', async () => {
  const s = new Script()
  const f = await opened(s)
  const data = f.data as Any
  const k = keyIn(0)
  s.client.resource('orders', []).methods = ['add', 'close']
  const frames = s.frames.length
  const only = (e: FeroError, form: string): void => {
    assert.deepEqual([e.code, e.outcome], ['methods-only', 'refused'], form)
    assert.equal(e.hint, 'Call one of its methods: add, close.', form)
  }
  only(await fails(f.set([k], 1)), 'set')
  only(await fails(f.remove([k])), 'remove')
  only(await fails(data[k].n.set(op.incr(1))), 'an op')
  only(await fails(f.batch([{ key: [k], value: 1 }, { key: [k, 'a'], value: 2 }])), 'a batch')
  only(await fails(f.set([k], () => 1)), 'set(fn)')
  only(await fails(f.set([k], 1, { from: { [FROM]: () => 'taken' } }) as PromiseLike<unknown>), 'a deriver\'s marked write')
  assert.throws(() => { data[k] = 1 }, (e: unknown) => e instanceof FeroError && e.code === 'methods-only')
  only(await fails(f.set([''], 1)), 'before any other check')
  await settle()
  assert.equal(s.frames.length, frames, 'no frame sent')
  assert.equal(await data[k].add(1), 'add:ok', 'a call goes')
  assert.equal(await data[k].get(), undefined, 'a read goes')
  // On the line nothing is refused so: a server's own write is its handler's.
  const line = new Client({ project: 'shop', wake: () => {}, line: true, now: 0 })
  const res = line.resource('orders', ['line'])
  res.methods = ['add']
  assert.ok(!(line.write(line.hold(res), [k], 'update', 1, undefined) instanceof FeroError))
})

test('M1: with a method table known, a bare mark is methods-only, and no frame is sent (write-surface.15)', async () => {
  const s = new Script()
  await opened(s)
  const res = s.client.resource('orders', [])
  res.methods = ['add']
  const frames = s.frames.length
  const st = s.client.stream(MARK_STREAM | 0x31n)
  const m = s.client.mark(res, st, 3000, 1n << 20n)
  assert.ok(m instanceof FeroError)
  assert.deepEqual([m.code, m.hint], ['methods-only', 'Call one of its methods: add.'])
  await settle()
  assert.equal(s.frames.length, frames)
  res.methods = []
  assert.ok(!(s.client.mark(res, st, 3000, 1n << 20n) instanceof FeroError), 'with no table, it goes')
})
