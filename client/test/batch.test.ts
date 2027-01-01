// C1 and C2 of spec/SURFACE.md 5.8: a batch on the client (picks 1, 2, 9 and 10), on the scripted
// server. Each test names the planted wrong form that turns it red.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { codeNumber } from '../src/codec/code.ts'
import { op } from '../src/index.ts'
import { versionText } from '../src/codec/version.ts'
import { type AskItem, encodeAskItems, putAsk, readAsk } from '../src/codec/ask.ts'
import { Reader, Writer } from '../src/codec/num.ts'
import { readFrame, readMessage } from '../src/codec/frame.ts'
import { fails, keyIn, opened, positionBytes, Script, settle, settled, type Any } from './script.ts'

/** The writes of an ASK: its first and the batch's others. */
const writesOf = (items: { item: AskItem | null, more?: AskItem[] }): AskItem[] => [items.item as AskItem, ...(items.more ?? [])]

test('C1: f.batch sends one ask of count n with one number, and each Ack reads its own version, an op\'s its value (5.8 picks 1 and 2)', async () => {
  const s = new Script()
  const f = await opened(s)
  s.auto.writes = false
  const k = keyIn(0)
  const h = f.batch([{ key: [k, 'a'], value: 1 }, { key: [k, 'n'], value: op.incr(2) }, { key: [k, 'old'], remove: true }])
  await settle()
  const g = s.last()
  assert.equal(s.kind('write').length, 1, 'one ask')
  const ws = writesOf(g.ask)
  assert.equal(ws.length, 3)
  assert.deepEqual(ws.map((w) => (w.kind === 'write' ? [w.write.change.type, w.write.change.rows, w.write.change.path, w.write.change.value, w.write.op?.kind] : null)),
    [['update', [k], ['a'], 1, undefined], ['update', [k], ['n'], 2, 'add'], ['remove', [k], ['old'], undefined, undefined]])
  assert.ok(ws.every((w) => w.kind === 'write' && w.write.marked !== true), 'no item is marked')
  assert.equal(g.ask.numbers.number, 1)
  // The ask on the wire says count 3: read again from its bytes, it is the same.
  const sent = readFrame(s.frames.at(-1)!.bytes).messages.at(-1)!
  assert.equal(writesOf(readAsk(sent.flags, sent.body)).length, 3)
  s.reply(g, { code: 0, version: { epoch: 0, seq: 7 }, result: { value: [[positionBytes(0, 5)], [positionBytes(0, 6), 8], [positionBytes(0, 7)]] } })
  s.flush()
  const acks = await h
  assert.deepEqual(acks.map((a) => [a.key, a.version, a.value]), [
    [[k, 'a'], versionText(0, 5), undefined],
    [[k, 'n'], versionText(0, 6), 8],
    [[k, 'old'], versionText(0, 7), undefined],
  ])
  assert.ok(acks.every((a) => a.attempt !== undefined && a.attempt === acks[0]!.attempt), 'each Ack names the batch\'s attempt')
  assert.ok(acks.every((a, i) => (a.value === undefined) === (i !== 1)), 'only the op\'s Ack has a value')
  // The batch took one number: the stream's next write takes 2.
  s.auto.writes = true
  await f.set([k, 'b'], 1)
  assert.equal(s.last().ask.numbers.number, 2)
})

test('C1: a batch the scripted server commits answers each item\'s version in the batch\'s order (5.8 pick 2)', async () => {
  const s = new Script()
  const f = await opened(s)
  const k = keyIn(1)
  await f.set([k, 'x'], 0)
  const acks = await f.batch([{ key: [k, 'a'], value: 1 }, { key: [k, 'b'], value: 2 }])
  const seqs = acks.map((a) => a.version)
  assert.deepEqual(seqs, [versionText(s.epoch, 2), versionText(s.epoch, 3)])
  assert.deepEqual(s.book().rows.get(JSON.stringify([k]))?.value ?? s.book().rows.values().next().value?.value, { x: 0, a: 1, b: 2 })
})

test('C1: a batch of one goes as a plain write, answered [ack]; an empty list answers [] and sends nothing (5.8 pick 9)', async () => {
  const s = new Script()
  const f = await opened(s)
  const k = keyIn(0)
  const n = s.kind('write').length
  const frames = s.frames.length
  assert.deepEqual(await f.batch([]), [])
  await settle()
  assert.equal(s.kind('write').length, n)
  assert.equal(s.frames.length, frames)
  const one = await f.batch([{ key: [k], value: { a: 1 } }])
  assert.equal(s.kind('write').length, n + 1)
  assert.equal(s.last().ask.more, undefined, 'a plain write: no later writes')
  assert.equal(one.length, 1)
  assert.deepEqual(one[0]!.key, [k])
  assert.equal(typeof one[0]!.version, 'string')
})

test('C1: each refusal at issue rejects with its code and sends nothing (5.8 pick 9; write-surface.6, srchi-marks.15)', async () => {
  const s = new Script()
  const f = await opened(s)
  const k = keyIn(0)
  const other = keyIn(0, 1)
  const n = s.kind('write').length
  const encodes = s.client.tally.encodes
  const bad: [unknown, unknown, string, RegExp?][] = [
    [{ key: [k], value: 1 }, undefined, 'bad-arg', /an array of items/],
    [[5], undefined, 'bad-arg', /\{ key, value \}/],
    [[null], undefined, 'bad-arg', /\{ key, value \}/],
    [[[k]], undefined, 'bad-arg', /\{ key, value \}/],
    [[{ key: [k], value: 1, once: 'x' }], undefined, 'bad-arg', /\{ key, value \}/],
    [[{ key: [k], value: 1, remove: true }], undefined, 'bad-arg'],
    [[{ key: [k] }], undefined, 'bad-arg'],
    [[{ key: [k], remove: false }], undefined, 'bad-arg'],
    [[{ key: k, value: 1 }], undefined, 'bad-path', /as an array/],
    [[{ key: [], value: 1 }], undefined, 'bad-path'],
    [[{ key: [''], value: 1 }], undefined, 'invalid-key'],
    [[{ key: [k], value: 1n }, { key: [k, 'a'], value: 1 }], undefined, 'unencodable'],
    [[{ key: [k], value: () => 1 }], undefined, 'bad-arg', /each item a value: a function goes to set\(fn\)/],
    [[{ key: [k], value: 1, if: { lock: 'x' } }], undefined, 'bad-arg', /if: \{ equals: value \}/],
    [[{ key: [k], value: 1, if: { equals: 1, absent: true } }], undefined, 'bad-arg'],
    [[{ key: [k], value: 1, if: { equals: () => 1 } }, { key: [k, 'a'], value: 1 }], undefined, 'unencodable'],
    // This client has no lease, so no row of it is tied (spec/SURFACE.md 5.17 pick 1).
    [[{ key: [k], value: 1, while: 'session' }], undefined, 'bad-arg', /with its lease/],
    [[{ key: [k], value: 1, while: 'row' }], undefined, 'bad-arg', /while: 'session'/],
    [[{ key: [k, 'a'], value: { b: op.incr(1) } }, { key: [k, 'c'], value: 1 }], undefined, 'bad-arg', /whole value/],
    [[{ key: [k, 'a'], value: op.push() }], undefined, 'bad-arg', /the items to put/],
    // A merge or a push makes fields' records, so its item has no ttl or while.
    [[{ key: [k], value: op.merge({ a: 1 }), ttl: '1s' }, { key: [k, 'c'], value: 1 }], undefined, 'field-ttl', /op.merge writes fields/],
    [[{ key: [k], value: op.push(1), ttl: 'x' }], undefined, 'field-ttl', /op.push writes fields/],
    [[{ key: [k], value: op.push(1), while: 'session' }], undefined, 'bad-arg', /out of op.push/],
    [[{ key: [k, 'a'], value: op.merge({ a: 1 }) }, { key: [k, 'c'], value: 1 }], undefined, 'bad-arg', /Merge into a row/],
    // Items in two partitions (write-surface.6).
    [[{ key: [k, 'a'], value: 1 }, { key: [other, 'a'], value: 2 }], undefined, 'cross-partition', /one partition/],
    [[{ key: [k], value: 1 }, { key: [keyIn(1)], value: 2 }], undefined, 'cross-partition'],
    // A batch takes no mark (srchi-marks.15), and `once` is not built yet.
    [[{ key: [k], value: 1 }, { key: [k, 'a'], value: 2 }], { from: {} }, 'bad-arg', /takes no mark/],
    [[{ key: [k], value: 1 }, { key: [k, 'a'], value: 2 }], { once: 'x' }, 'bad-arg', /not built yet/],
    [[{ key: [k], value: 1 }, { key: [k, 'a'], value: 2 }], 5, 'bad-arg'],
  ]
  for (const [writes, opts, code, hint] of bad) {
    const e = await fails(f.batch(writes as Any, opts))
    assert.equal(e.code, code, JSON.stringify(writes, (_k, v) => (typeof v === 'bigint' ? `${v}n` : v)))
    assert.equal(e.outcome, 'refused')
    if (hint !== undefined) assert.match(e.hint, hint)
  }
  await settle()
  assert.equal(s.kind('write').length, n, 'nothing was sent')
  assert.equal(s.client.open.length, 0)
  assert.ok(s.client.tally.encodes - encodes <= 1, 'only the codec\'s own refusal encoded')
})

test('C1: a merge and a push go as a batch\'s items, one Ack each: a push\'s has the new length, a merge\'s no value (spec/SURFACE.md 5.6 pick 16)', async () => {
  const s = new Script()
  const f = await opened(s)
  s.auto.writes = false
  const k = keyIn(0)
  const h = f.batch([{ key: [k], value: op.merge({ a: 1, b: 2 }) }, { key: [k, 'list'], value: op.push(3, 4) }, { key: [k, 'at'], value: op.now('1s') }])
  await settle()
  assert.deepEqual(writesOf(s.last().ask).map((w) => (w.kind === 'write' ? [w.write.change.path, w.write.change.value, w.write.op] : null)), [
    [[], { a: 1, b: 2 }, { kind: 'merge' }], [['list'], [3, 4], { kind: 'push' }], [['at'], 1000, { kind: 'now' }],
  ])
  s.reply(s.last(), { code: 0, version: { epoch: 0, seq: 9 }, result: { value: [[positionBytes(0, 6)], [positionBytes(0, 8), 5], [positionBytes(0, 9), 77]] } })
  s.flush()
  const acks = await h
  assert.deepEqual(acks.map((a) => [a.version, a.value]), [[versionText(0, 6), undefined], [versionText(0, 8), 5], [versionText(0, 9), 77]])
})

test('C1: a refused batch rejects with one FeroError, its code, its current and the key of its item refused (5.8 picks 9 and 12)', async () => {
  const s = new Script()
  const f = await opened(s)
  s.auto.writes = false
  const k = keyIn(0)
  const h = f.batch([{ key: [k], value: 1, if: { absent: true } }, { key: [k, 'a'], value: 2 }])
  await settle()
  s.reply(s.last(), { code: codeNumber('conflict'), current: { epoch: 0, seq: 4 }, item: 1 })
  s.flush()
  const e = await fails(h)
  assert.equal(e.code, 'conflict')
  assert.equal(e.outcome, 'refused')
  assert.equal(e.current, versionText(0, 4))
  assert.deepEqual(e.key, [k, 'a'])
  assert.equal(typeof e.attempt, 'string')
})

test('C1: a batch sent again gives each Ack what its answer says: a version of no bytes is none, and no list gives none at all (5.8 pick 16)', async () => {
  const k = keyIn(0)
  const answers: [Any, unknown[]][] = [
    [{ result: { value: [[new Uint8Array()], [positionBytes(0, 9), 7]] } }, [[undefined, undefined], [versionText(0, 9), 7]]],
    [{}, [[undefined, undefined], [undefined, undefined]]],
  ]
  for (const [answer, said] of answers) {
    const s = new Script()
    const f = await opened(s)
    s.auto.writes = false
    const h = f.batch([{ key: [k, 'a'], remove: true }, { key: [k, 'n'], value: op.incr(1) }])
    await settle()
    s.reply(s.last(), { code: 0, version: { epoch: 0, seq: 9 }, ...answer })
    s.flush()
    const acks = await h
    assert.deepEqual(acks.map((a) => a.key), [[k, 'a'], [k, 'n']])
    assert.deepEqual(acks.map((a) => [a.version, a.value]), said)
  }
})

test('C1: a batch\'s done whose list is not one version an item closes the link, and the batch goes again', async () => {
  const bads: unknown[] = [
    [[positionBytes(0, 5)]],
    [[positionBytes(0, 5)], [positionBytes(0, 6)], [positionBytes(0, 7)]],
    [[positionBytes(0, 5)], ['6']],
    [[positionBytes(0, 5)], [positionBytes(0, 6), 1, 2]],
    [[positionBytes(0, 5)], [new Uint8Array([0, 6, 0])]],
    'a list',
  ]
  for (const value of bads) {
    const s = new Script()
    const f = await opened(s)
    s.auto.writes = false
    const k = keyIn(0)
    const h = f.batch([{ key: [k, 'a'], value: 1 }, { key: [k, 'b'], value: 2 }])
    await settle()
    const g = s.last()
    s.reply(g, { code: 0, version: { epoch: 0, seq: 6 }, result: { value } })
    s.flush()
    await settle()
    assert.ok(s.closed.includes(g.link), `closed on ${JSON.stringify(value)}`)
    assert.equal(s.faults.length, 1, 'one fault')
    assert.equal(await settled(h), false, 'the batch waits to go again')
    // Short of the lowest resend span there is, so it goes again once.
    s.tick(999)
    assert.deepEqual([s.last().ask.copy, writesOf(s.last().ask).length], [1, 2], 'it went again, whole')
  }
})

test('C1: the codec puts a batch\'s writes once and reads them back; a count past its writes, a mark and a bare mark are refused (W1\'s twin)', () => {
  const k = keyIn(0)
  const w = (path: string, v: number): { change: Any, guard: Any } => ({ change: { type: 'update', rows: [k], path: [path], at: null, value: v }, guard: { kind: 'none' } })
  const body = encodeAskItems([w('a', 1), w('b', 2), w('c', 3)])
  assert.equal(body.kind === 'item' ? body.count : 0, 3)
  assert.throws(() => encodeAskItems([w('a', 1)]), /fewer than two/)
  assert.throws(() => encodeAskItems([w('a', 1), { ...w('b', 2), marked: true }]), /marked/)
  const ask: Any = {
    ask: 1, kind: 'write', resource: new Uint8Array(16), check: null, numbers: { stream: 5n, number: 1, floor: 0, before: 0 },
    copy: 0, callId: 1, timeLeft: 0, stage: 0, rows: [], path: [],
    item: { kind: 'write', write: w('a', 1) }, more: [{ kind: 'write', write: w('b', 2) }], call: null,
  }
  const out = new Writer(64)
  putAsk(out, ask)
  const m = readMessage(new Reader(out.copy()))
  const back = readAsk(m.flags, m.body)
  assert.deepEqual(writesOf(back).map((x) => (x.kind === 'write' ? x.write.change.path : null)), [['a'], ['b']])
  assert.throws(() => putAsk(new Writer(64), { ...ask, more: [{ kind: 'mark', slot: 1 }] }), /bare mark/)
  assert.throws(() => putAsk(new Writer(64), { ...ask, more: [{ kind: 'write', write: { ...w('b', 2), marked: true } }] }), /marked/)
})

test('C2: a field write and a field item given ttl or while are field-ttl, before anything else; a row\'s while on a client with no lease is bad-arg (5.8 pick 10, 5.13 pick 12, 5.17 pick 1; field-records.2)', async () => {
  const s = new Script()
  const f = await opened(s)
  const k = keyIn(0)
  const data = f.data as Any
  const n = s.kind('write').length
  for (const opts of [{ ttl: 5 }, { while: 'session' }, { ttl: 5, if: { present: true } }]) {
    const e = await fails(f.set([k, 'a'], 1, opts))
    assert.equal(e.code, 'field-ttl', JSON.stringify(opts))
    assert.match(e.hint, /a row's: a field takes none/)
    assert.equal((await fails(data[k].a.b.set(1, opts))).code, 'field-ttl')
    assert.equal((await fails(f.remove([k, 'a'], opts))).code, 'field-ttl')
    // A row's ttl is taken (C3 of 5.13); its while is bad-arg on a client with no lease (5.17 pick 1).
    if (!('ttl' in opts)) assert.equal((await fails(f.set([k], 1, opts))).code, 'bad-arg', 'a row\'s while on a client with no lease')
  }
  for (const tie of [{ ttl: 5 }, { while: 'session' }]) {
    const e = await fails(f.batch([{ key: [k], value: 1 }, { key: [k, 'a'], value: 2, ...tie }]))
    assert.equal(e.code, 'field-ttl')
    assert.deepEqual(e.key, [k, 'a'])
  }
  assert.equal((await fails(f.batch([{ key: [k], value: 1, while: 'session' }, { key: [k, 'a'], value: 2 }]))).code, 'bad-arg')
  await settle()
  assert.equal(s.kind('write').length, n, 'nothing was sent')
})

// C3 of spec/SURFACE.md 5.13: a batch's row item's ttl and an item's expired guard. Planted: the
// ttl dropped where an item is encoded (askOf) turns it red.

test('C3: a batch\'s row item takes its own ttl, as a set\'s, and any item an expired guard, guard kind 6; a remove item\'s ttl is bad-arg (spec/SURFACE.md 5.13 picks 10 and 12)', async () => {
  const s = new Script()
  const f = await opened(s)
  const k = keyIn(0)
  s.auto.writes = false
  void f.batch([{ key: [k], value: { a: 1 }, ttl: '2s' }, { key: [k, 'b'], value: 2, if: { expired: true } }, { key: [k], value: 3, ttl: 7, if: { expired: true } }])
  await settle()
  const ws = writesOf(s.last().ask)
  assert.deepEqual(ws.map((w) => (w.kind === 'write' ? [w.write.change.path, w.write.ttl, w.write.guard.kind] : null)),
    [[[], 2000, 'none'], [['b'], undefined, 'expired'], [[], 7, 'expired']])
  // The ask's bytes read back the same.
  const sent = readFrame(s.frames.at(-1)!.bytes).messages.at(-1)!
  assert.deepEqual(writesOf(readAsk(sent.flags, sent.body)).map((w) => (w.kind === 'write' ? w.write.ttl : null)), [2000, undefined, 7])
  s.auto.writes = true
  // A batch of one goes as that one write, its ttl with it.
  await f.batch([{ key: [k], value: 1, ttl: 5 }])
  const one = s.last().ask.item
  assert.ok(one !== null && one.kind === 'write')
  assert.equal(one.write.ttl, 5)
  const n = s.kind('write').length
  for (const [items, code] of [
    [[{ key: [k], remove: true, ttl: 5 }, { key: [k, 'a'], value: 1 }], 'bad-arg'],
    [[{ key: [k], value: 1, ttl: 0 }, { key: [k, 'a'], value: 1 }], 'bad-arg'],
    [[{ key: [k], value: 1, ttl: '-1s' }], 'bad-arg'],
    [[{ key: [k, 'a'], value: 1, ttl: '1s' }], 'field-ttl'],
    [[{ key: [k], value: 1, if: { expired: false } }], 'bad-arg'],
  ] as const) {
    assert.equal((await fails(f.batch(items as Any))).code, code, JSON.stringify(items))
  }
  await settle()
  assert.equal(s.kind('write').length, n, 'nothing sent')
})
