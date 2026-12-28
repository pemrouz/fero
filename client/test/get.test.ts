// `get()` against the scripted server (client DESIGN 2.9; CL6): from the store or by one trip, the
// root's, a version beside the value (spec/SURFACE.md 5.5), the positions it carries, and its
// refusals. Each test goes red on the mistake it names.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { AGAIN_MS } from '../src/net.ts'
import { BAD_CURSOR, EXPIRED, MOVED, RETRY, VIEW_TOO_BIG } from '../src/codec/code.ts'
import { CAP } from '../src/codec/frame.ts'
import { FeroError } from '../src/error.ts'
import { Writer } from '../src/codec/num.ts'
import { ONE_READ, PARTITION, STATE, putSnap } from '../src/codec/flow.ts'
import { versionText } from '../src/codec/version.ts'
import { type ServerSub, Script, EPOCH_MS, frameOf, groupOfSlot, settle, settled } from './script.ts'
import { K, J, M, slot, start, go, whole, subOf, seqIn, change, deltaOn, plain } from './reading.ts'

// ---- A row ----

test('get on a row not held: one SUB of selector 3 with its slot\'s floor; its picture\'s row, frozen; nothing kept; END end settles it (get.1, positions.2, subscribe.28)', async () => {
  const { s, f } = await start()
  const ack = await f.set([K], { n: 1, deep: { x: 1 } })
  assert.equal(ack.version, versionText(0, 1))
  const v = await f.data[K].get()
  assert.deepEqual(v, { n: 1, deep: { x: 1 } })
  assert.ok(Object.isFrozen(v) && Object.isFrozen(v.deep), 'frozen deeply')
  const r = subOf(s, ONE_READ, K)
  assert.deepEqual([r.sub.mode, r.sub.group], [STATE, groupOfSlot(slot(K))])
  assert.deepEqual(r.sub.cursor, [{ slot: slot(K), at: { epoch: 0, seq: 1 } }], 'its floor: the highest position seen')
  assert.deepEqual(s.client.reads.held('orders'), [], 'nothing kept')
  assert.equal(s.client.reads.live, 0, 'settled')
  assert.equal(await f.data[K].deep.x.get(), 1)
  assert.equal(await f.data[J].get(), undefined, 'no row')
  assert.deepEqual(subOf(s, ONE_READ, J).sub.cursor, [], 'a slot never seen: no floor')
  assert.equal(s.faults.length, 0)
})

test('get on a held row answers from the store with no trip (get.2; CL6)', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  const w = f.data.connect()
  await w.ready
  const before = s.subs.length
  assert.deepEqual(await f.data[K].get(), { n: 1 })
  assert.equal(await f.data[K].n.get(), 1)
  assert.equal(await f.data[J].get(), undefined)
  assert.equal(s.subs.length, before, 'no trip')
  const t = await start()
  t.s.put({ [K]: { n: 1 } })
  const p = t.f.data[K].connect()
  await p.ready
  const n = t.s.subs.length
  assert.equal(await t.f.data[K].n.get(), 1)
  assert.equal(t.s.subs.length, n, 'a ready partition holds it too')
})

test('get() on a partition whose own SUB stopped makes a trip: a stopped subscription holds nothing', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  const p = f.data[K].connect()
  await p.ready
  const ps = subOf(s, PARTITION, K)
  s.end(ps.link, { sub: ps.sub.sub, code: BAD_CURSOR, where: null, earliest: null })
  await go(s)
  s.put({ [K]: { n: 2 } })
  await settle()
  const before = s.subs.length
  assert.deepEqual(await f.data[K].get(), { n: 2 }, 'the server\'s row, not the stopped one')
  assert.equal(s.subs.length, before + 1, 'a trip')
  assert.equal(subOf(s, ONE_READ, K).sub.selector, ONE_READ)
})

test('a one-time read goes again after 200 ms on retry or a lost link, and is refused with the code of any other END', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  s.auto.subs = false
  const g = f.data[K].get()
  await settle()
  const r = subOf(s, ONE_READ, K)
  s.end(r.link, { sub: r.sub.sub, code: RETRY, where: null, earliest: null })
  await go(s)
  s.tick(AGAIN_MS)
  await settle()
  const r2 = subOf(s, ONE_READ, K)
  assert.notEqual(r2, r)
  s.answer(r2)
  await go(s)
  assert.deepEqual(await g, { n: 1 })
  const h = f.data[J].get()
  await settle()
  const r3 = subOf(s, ONE_READ, J)
  s.end(r3.link, { sub: r3.sub.sub, code: VIEW_TOO_BIG, where: null, earliest: null })
  await go(s)
  const e = await Promise.resolve(h).then(() => null, (x: unknown) => x)
  assert.ok(e instanceof FeroError && e.code === 'view-too-big' && e.outcome === 'refused', String(e))
})

// ---- The root ----

test('get on the root: with the whole ready, a plain object of its rows, frozen; else not-held', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  const e = await Promise.resolve(f.data.get()).then(() => null, (x: unknown) => x)
  assert.ok(e instanceof FeroError && e.code === 'not-held', String(e))
  const w = f.data.connect()
  await w.ready
  const all = await f.data.get()
  assert.deepEqual(all, { [K]: { n: 1 } })
  assert.ok(Object.isFrozen(all[K]))
})

test('get() on the root gives a frozen object: no row can be added, removed or put in its place', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  const w = f.data.connect()
  await w.ready
  const all = await f.data.get()
  assert.ok(Object.isFrozen(all), 'the object itself, not only its rows')
  assert.throws(() => { all[J] = 1 }, TypeError)
  assert.throws(() => { delete all[K] }, TypeError)
  assert.ok(Object.isFrozen(all[K]))
})

test('get() on the root with a stopped group behind the floor is refused not-held, a FeroError, at once or while it waits', async () => {
  const notHeld = (e: unknown): boolean => e instanceof FeroError && e.code === 'not-held' && e.outcome === 'refused' && /connect\(\) the root again/.test(e.hint ?? '')
  // The group stops; then a write in it raises the floor past its place.
  {
    const { s, f } = await start()
    s.put({ [K]: { n: 1 } })
    const w = f.data.connect()
    await w.ready
    const w0 = whole(s, 0)
    s.end(w0.link, { sub: w0.sub.sub, code: BAD_CURSOR, where: null, earliest: null })
    await go(s)
    await f.set([K], { n: 2 })
    const all = f.data.get()
    assert.equal(await settled(all), true, 'it does not wait for a place that never moves')
    await assert.rejects(Promise.resolve(all), notHeld)
  }
  // A root get waits for the floor; then the group stops.
  {
    const { s, f } = await start()
    s.put({ [K]: { n: 1 } })
    const w = f.data.connect()
    await w.ready
    s.auto.deltas = false
    await settle()
    f.set([K], { n: 2 })
    await settle()
    const all = f.data.get()
    assert.equal(await settled(all), false, 'it waits for the whole to reach the floor')
    const w0 = whole(s, 0)
    s.end(w0.link, { sub: w0.sub.sub, code: BAD_CURSOR, where: null, earliest: null })
    await go(s)
    assert.equal(await settled(all), true, 'the stop refuses it')
    await assert.rejects(Promise.resolve(all), notHeld)
  }
  // A stopped group at the floor: the whole's rows, as its value shows them.
  {
    const { s, f } = await start()
    s.put({ [K]: { n: 1 } })
    const w = f.data.connect()
    await w.ready
    const w1 = whole(s, 1)
    s.end(w1.link, { sub: w1.sub.sub, code: BAD_CURSOR, where: null, earliest: null })
    await go(s)
    assert.deepEqual(plain(await f.data.get()), { [K]: { n: 1 } })
  }
})

// ---- With its version (spec/SURFACE.md 5.5, tests C1 to C3; get.3) ----

test('C1: get({ version: true }) on a held row answers { value, version } from the store, the write\'s ack.version, with no trip; a removed row answers undefined (get.3)', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 }, [J]: { n: 2 } })
  const w = f.data.connect()
  await w.ready
  const ack = await f.set([K], { n: 3, deep: { x: 1 } })
  assert.equal(ack.version, versionText(0, 2))
  const before = s.subs.length
  const trips = s.client.folds.heldTrips
  const v = await f.data[K].get({ version: true })
  assert.deepEqual(v, { value: { n: 3, deep: { x: 1 } }, version: ack.version })
  assert.ok(Object.isFrozen(v) && Object.isFrozen(v.value), 'frozen, as get() gives a row')
  assert.deepEqual(await f.data[K].deep.x.get({ version: true }), { value: 1, version: ack.version }, 'a field: the row\'s version')
  assert.deepEqual(await f.data[K].gone.get({ version: true }), { value: undefined, version: ack.version }, 'a missing field: the row is there')
  assert.deepEqual(await f.data[K].get(), { n: 3, deep: { x: 1 } }, 'with no argument, the value alone')
  const gone = await f.remove([J])
  assert.equal(typeof gone.version, 'string')
  assert.equal(await f.data[J].get({ version: true }), undefined, 'a removed row')
  assert.equal(await f.data[M].get({ version: true }), undefined, 'a row never written')
  assert.equal(s.subs.length, before, 'no trip')
  assert.equal(s.client.folds.heldTrips, trips, 'CL6')
  // A partition's own selection holds its row too.
  const t = await start()
  t.s.epoch = 2
  t.s.put({ [K]: { n: 1 } })
  const p = t.f.data[K].connect()
  await p.ready
  const n = t.s.subs.length
  assert.deepEqual(await t.f.data[K].get({ version: true }), { value: { n: 1 }, version: versionText(2, 1) })
  assert.equal(t.s.subs.length, n, 'no trip')
  assert.equal(s.faults.length + t.s.faults.length, 0)
})

test('C2: get({ version: true }) on a row not held: one SUB of selector 3, and the picture row\'s version as text; no row, undefined; nothing kept (get.3, get.1)', async () => {
  const { s, f } = await start()
  s.epoch = 1
  s.put({ [K]: { n: 1, deep: { x: 1 } } })
  s.epoch = 3
  s.put({ [K]: { n: 2, deep: { x: 2 } } })
  const v = await f.data[K].get({ version: true })
  assert.deepEqual(v, { value: { n: 2, deep: { x: 2 } }, version: versionText(3, 2) })
  assert.ok(Object.isFrozen(v) && Object.isFrozen(v.value.deep), 'frozen deeply')
  const r = subOf(s, ONE_READ, K)
  assert.deepEqual([r.sub.mode, r.sub.group], [STATE, groupOfSlot(slot(K))])
  assert.deepEqual(await f.data[K].deep.x.get({ version: true }), { value: 2, version: versionText(3, 2) })
  assert.deepEqual(await f.data[K].none.get({ version: true }), { value: undefined, version: versionText(3, 2) })
  const reads = s.subs.filter((x) => x.sub.selector === ONE_READ).length
  assert.equal(reads, 3, 'one SUB a read')
  assert.equal(await f.data[J].get({ version: true }), undefined, 'no row')
  s.put({ [J]: { n: 1 } })
  s.put({ [J]: undefined })
  assert.equal(await f.data[J].get({ version: true }), undefined, 'a removed row')
  assert.deepEqual(s.client.reads.held('orders'), [], 'nothing kept')
  assert.equal(s.client.reads.live, 0, 'settled')
  assert.equal(s.faults.length, 0)
})

test('C3: get()\'s other arguments, and { version: true } on the root, are bad-arg where called, and nothing is sent (spec/SURFACE.md 5.5 pick 3)', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  const w = f.data.connect()
  await w.ready
  const subs = s.subs.length
  const drains = s.drains.length
  const fails = async (p: unknown): Promise<FeroError> => {
    const e = await Promise.resolve(p).then(() => null, (x: unknown) => x)
    assert.ok(e instanceof FeroError, String(e))
    return e
  }
  const getter = Object.defineProperty({}, 'version', { get: () => true, enumerable: true })
  // Not a plain object, or a version hidden: each looks like { version: true } and is not it.
  const inherits = Object.create({ fresh: true }, { version: { value: true, enumerable: true } })
  const hidden = Object.defineProperty({}, 'version', { value: true })
  const made = new (class Opts { version = true })()
  const odd = [[{ fresh: true }], [{ when: 'x' }], [{ version: false }], [{}], [{ version: true, fresh: true }], [{ version: 1 }],
    [{ version: true }, 2], [{ version: 'true' }], [getter], [{ version: true, [Symbol('s')]: 1 }], [[true]], [true],
    [inherits], [hidden], [made]]
  for (const args of odd) {
    const e = await fails(f.data[K].get(...args))
    assert.equal(e.code, 'bad-arg', String(args))
    assert.match(e.hint, /\{ version: true \}/, 'the hint names the one option built')
  }
  const root = await fails(f.data.get({ version: true }))
  assert.equal(root.code, 'bad-arg')
  assert.match(root.hint, /a row's lens/)
  // Not built yet on the root, in 2.11's words: the hint makes no rule of it.
  assert.match(root.hint, /on the root it is not built yet\.$/)
  assert.doesNotMatch(root.hint, /has none/)
  assert.equal(s.subs.length, subs, 'no SUB')
  assert.equal(s.drains.length, drains, 'nothing sent')
  assert.deepEqual(await f.data[K].get(undefined), { n: 1 }, 'undefined is no argument, as before')
  const bare = Object.assign(Object.create(null), { version: true })
  assert.equal((await f.data[K].get(bare)).version, versionText(0, 1), 'a plain object with no prototype is { version: true }')
  assert.deepEqual(await f.data.get(), { [K]: { n: 1 } })
})

// ---- The floor it carries (positions.2) ----

test('positions come from a picture\'s place, a DELTA\'s slots touched, an END\'s earliest place and a refusal\'s current version, and a lower one never lowers them: a one-time read carries the highest (positions.2)', async () => {
  const floor = (s: Script, key: string): number | undefined => seqIn(subOf(s, ONE_READ, key).sub.cursor, slot(key))
  // A picture's place: a one-time read's own.
  {
    const { s, f } = await start()
    s.put({ [K]: 1 })
    s.put({ [K]: 2 })
    await f.data[K].get()
    assert.equal(floor(s, K), undefined, 'none seen yet')
    await f.data[K].get()
    assert.equal(floor(s, K), 2, 'a picture\'s place')
  }
  // A DELTA's slots touched: past the record it carries.
  {
    const { s, f } = await start()
    const p = f.data[K].connect()
    await p.ready
    deltaOn(s, subOf(s, PARTITION, K), [[slot(K), 7]], [change(K, 5, 'five')], EPOCH_MS)
    await go(s)
    p.disconnect()
    await settle()
    await f.data[K].get()
    assert.equal(floor(s, K), 7, 'a DELTA\'s slots touched')
  }
  // An END's earliest place; then a picture behind it lowers nothing.
  {
    const { s, f } = await start()
    s.put({ [K]: 1 })
    s.auto.subs = false
    const g = f.data[K].get()
    await settle()
    const r = subOf(s, ONE_READ, K)
    s.end(r.link, { sub: r.sub.sub, code: EXPIRED, where: null, earliest: [{ slot: slot(K), at: { epoch: 0, seq: 7 } }] })
    await go(s)
    await assert.rejects(Promise.resolve(g), (e: unknown) => e instanceof FeroError && e.code === 'expired')
    s.auto.subs = true
    assert.equal(await f.data[K].get(), 1)
    assert.equal(floor(s, K), 7, 'an END\'s earliest place')
    await f.data[K].get()
    assert.equal(floor(s, K), 7, 'the picture\'s place at 1 does not lower it')
  }
  // A refusal's current version.
  {
    const { s, f } = await start()
    s.auto.writes = false
    const w = f.set([K], 1)
    await settle()
    s.reply(s.kind('write').at(-1)!, { code: 50, current: { epoch: 0, seq: 4 } })
    s.flush()
    await assert.rejects(Promise.resolve(w), (e: unknown) => e instanceof FeroError && e.code === 'conflict')
    await f.data[K].get()
    assert.equal(floor(s, K), 4, 'a refusal\'s current version')
  }
})

test('a fenced\'s current is no position seen: the fence is a lock\'s token, the version of another row\'s write, which may sit in another slot or group (positions.2; spec/SURFACE.md 5.16)', async () => {
  const floor = (s: Script, key: string): number | undefined => seqIn(subOf(s, ONE_READ, key).sub.cursor, slot(key))
  const { s, f } = await start()
  s.auto.writes = false
  const w = f.set([K], 1, { if: { lock: { name: 'job', token: versionText(0, 1) } } })
  await settle()
  s.reply(s.kind('write').at(-1)!, { code: 51, current: { epoch: 0, seq: 40 } })
  s.flush()
  await assert.rejects(Promise.resolve(w), (e: unknown) => e instanceof FeroError && e.code === 'fenced' && e.current === versionText(0, 40))
  await f.data[K].get()
  assert.equal(floor(s, K), undefined, 'the fence is not a floor')
})

// ---- Its refusals (error-shape.1) ----

test('a one-time read whose check is refused on its link rejects with that code, a FeroError, outcome refused', async () => {
  const { s, f } = await start()
  s.auto.subs = false
  const g = f.data[K].get()
  await settle()
  const r = subOf(s, ONE_READ, K)
  s.wrongCluster.add('orders')
  s.end(r.link, { sub: r.sub.sub, code: MOVED, where: r.address === 'c' ? 'b' : 'c', earliest: null })
  await go(s)
  s.tick(AGAIN_MS)
  await settle()
  const e = await Promise.resolve(g).then(() => null, (x: unknown) => x)
  assert.ok(e instanceof FeroError && e.code === 'wrong-cluster' && e.outcome === 'refused', String(e))
  assert.deepEqual(e.key, [K])
})

test('a one-time read that stops with no wire code, a must-understand item in its fresh picture or a key with a number step, rejects ended, a FeroError, and prints one fault line', async () => {
  for (const bad of ['must', 'number'] as const) {
    const { s, f } = await start()
    s.auto.subs = false
    const g = f.data[K].get()
    await settle()
    if (bad === 'must') {
      // A row whose value carries a tag this client does not know: twice, the second in the fresh picture.
      const picture = (ss: ServerSub): Uint8Array => {
        const out = new Writer(64)
        putSnap(out, { sub: ss.sub.sub, first: true, last: true, place: [{ slot: slot(K), at: { epoch: 0, seq: 1 } }], rows: [{ key: [K], version: { epoch: 0, seq: 1 }, value: new Uint8Array([0xab, 0xcd]) }] })
        const b = out.copy()
        b[b.findIndex((x, i) => x === 10 && b[i + 1] === 2 && b[i + 2] === 0xab)] = 11
        return b
      }
      s.deliver(subOf(s, ONE_READ, K).link, frameOf(picture(subOf(s, ONE_READ, K))))
      await settle()
      s.deliver(subOf(s, ONE_READ, K).link, frameOf(picture(subOf(s, ONE_READ, K))))
      await settle()
    } else {
      const r = subOf(s, ONE_READ, K)
      s.snap(r.link, { sub: r.sub.sub, first: true, last: true, place: [{ slot: slot(K), at: { epoch: 0, seq: 1 } }], rows: [{ key: [K, 5], version: { epoch: 0, seq: 1 }, value: 1 }] })
      await go(s)
    }
    const e = await Promise.resolve(g).then(() => null, (x: unknown) => x)
    assert.ok(e instanceof FeroError && e.code === 'ended' && e.outcome === 'refused', `${bad}: ${String(e)}`)
    assert.deepEqual(e.key, [K], bad)
    assert.match(e.hint, /this client cannot read, so get\(\) cannot answer it/, `${bad}: its own hint, not the block's`)
    assert.equal(s.faults.length, 1, `${bad}: one named fault`)
    assert.equal(s.closed.length, 0, `${bad}: the link stays`)
  }
})

test('a row key no SUB can hold, past one frame or with a lone surrogate, is refused where get(), connect() or set(fn) is called, a FeroError; the client goes on sending (error-shape.1)', async () => {
  for (const [key, code] of [['x'.repeat(CAP), 'too-large'], ['\ud800', 'unencodable']] as const) {
    const { s, f } = await start()
    const isCode = (e: unknown): boolean => e instanceof FeroError && e.code === code && e.outcome === 'refused'
    await assert.rejects(async () => { await f.data[key].get() }, isCode, `get(): ${code}`)
    assert.throws(() => f.data[key].connect(), isCode, `connect(): ${code}`)
    await assert.rejects(async () => { await f.data[key].set(() => 1) }, isCode, `set(fn): ${code}`)
    assert.equal(s.subs.length, 0)
    const ack = await f.set([K], 1)
    assert.equal(ack.version, versionText(0, 1), 'a later write goes')
  }
})
