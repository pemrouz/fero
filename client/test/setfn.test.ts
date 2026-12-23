// A8's set(fn) (spec/SURFACE.md 5.10 picks 3 to 7; tests F1 to F7): a read, a call of fn, a write
// guarded by what was read, and again on a conflict, at or past the conflict's current. Each test
// names the rule whose plant turns it red (tools/bite.mjs).
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { CONFLICT } from '../src/codec/code.ts'
import { FeroError } from '../src/error.ts'
import { type Ack } from '../src/handle.ts'
import { TRIES } from '../src/setfn.ts'
import { op } from '../src/index.ts'
import { ONE_READ, WHOLE } from '../src/codec/flow.ts'
import { type AskItem } from '../src/codec/ask.ts'
import { slotOfText } from '../src/codec/slot.ts'
import { versionText } from '../src/codec/version.ts'
import { type Batch, type Got, type ServerSub, Script, keyIn, opened, settle, settled } from './script.ts'

/** The lens as app code holds it, untyped. */
type Any = any // eslint-disable-line @typescript-eslint/no-explicit-any

const K = keyIn(0)

/** A script with `orders` open, whose writes the test answers itself. */
const start = async (): Promise<{ s: Script, f: Any }> => {
  const s = new Script()
  const f = await opened(s)
  s.auto.writes = false
  return { s, f }
}

/** What a handle rejects with. */
const fails = async (p: PromiseLike<unknown>): Promise<unknown> => {
  assert.ok(await settled(p), 'the handle has not ended')
  try {
    await p
  } catch (e) {
    return e
  }
  throw new Error('it resolved')
}

/** A write's item. */
const itemOf = (g: Got): AskItem & { kind: 'write' } => {
  const item = g.ask.item
  assert.ok(item !== null && item.kind === 'write')
  return item
}

/** The writes sent so far. */
const writes = (s: Script): Got[] => s.kind('write')

/** The one-time reads sent so far. */
const reads = (s: Script): ServerSub[] => s.subs.filter((x) => x.sub.selector === ONE_READ)

/** A batch's version, as an answer carries it. */
const at = (b: Batch): { epoch: number, seq: number } => ({ epoch: 0, seq: b.recs[0]!.rec.seq })

/** Answers `g`, and lets the client take it. */
const answer = async (s: Script, g: Got, r: Parameters<Script['reply']>[1]): Promise<void> => {
  s.reply(g, r)
  s.flush()
  await settle()
}

test('F1: a row that changes under set(fn): it reads again, calls fn with the new row and wins (write-surface.7)', async () => {
  const { s, f } = await start()
  const v1 = at(s.put({ [K]: { n: 1 } }))
  const seen: unknown[] = []
  const h = f.set([K], (now: { n: number }) => {
    seen.push(now)
    return { n: now.n + 1 }
  })
  await settle()
  assert.deepEqual(seen, [{ n: 1 }])
  const first = itemOf(writes(s)[0]!)
  assert.deepEqual(first.write.change.value, { n: 2 })
  assert.deepEqual(first.write.guard, { kind: 'version', version: v1 }, 'guarded by the version it read')
  const v2 = at(s.put({ [K]: { n: 5 } }))
  await answer(s, writes(s)[0]!, { code: CONFLICT, current: v2 })
  assert.deepEqual(seen, [{ n: 1 }, { n: 5 }], 'fn again, with the row at v2')
  const second = itemOf(writes(s)[1]!)
  assert.deepEqual(second.write.change.value, { n: 6 })
  assert.deepEqual(second.write.guard, { kind: 'version', version: v2 })
  assert.equal(await settled(h), false, 'no answer yet')
  await answer(s, writes(s)[1]!, { code: 0, version: { epoch: 0, seq: 9 } })
  const ack = await h as Ack
  assert.deepEqual([ack.key, ack.version], [[K], versionText(0, 9)], 'the write\'s Ack')
  assert.ok(Object.isFrozen(seen[0]), 'fn gets the row frozen')
  assert.equal(s.faults.length, 0)
})

test('F2: giving up: every write refused conflict, fn is called 8 times and 8 writes are sent, then it rejects with the eighth (write-surface.7)', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 0 } })
  let calls = 0
  const h = f.set([K], (now: { n: number }) => {
    calls++
    return { n: now.n + 1 }
  })
  await settle()
  let last = { epoch: 0, seq: 0 }
  for (let i = 1; i <= TRIES; i++) {
    assert.equal(writes(s).length, i, `try ${i}: one write`)
    last = at(s.put({ [K]: { n: i * 10 } }))
    await answer(s, writes(s)[i - 1]!, { code: CONFLICT, current: last })
  }
  assert.equal(TRIES, 8)
  assert.equal(calls, 8, 'fn called 8 times')
  assert.equal(writes(s).length, 8, '8 writes sent')
  const e = await fails(h)
  assert.ok(e instanceof FeroError)
  assert.deepEqual([e.code, e.outcome, e.current], ['conflict', 'refused', versionText(last.epoch, last.seq)], 'the eighth, as it came')
  assert.deepEqual(e.key, [K])
  await settle()
  assert.equal(writes(s).length, 8, 'no ninth')
})

test('F3: fn giving undefined writes nothing and answers undefined; a missing row calls fn(undefined) and goes with if: { absent: true } (write-surface.7)', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  const nothing = f.set([K], () => undefined)
  assert.equal(await nothing, undefined)
  assert.equal(writes(s).length, 0, 'nothing written')
  const J = keyIn(0, 1)
  const seen: unknown[] = []
  const h = f.set([J], (now: unknown) => {
    seen.push(now)
    return { n: 1 }
  })
  await settle()
  assert.deepEqual(seen, [undefined])
  const w = itemOf(writes(s)[0]!)
  assert.deepEqual(w.write.change, { type: 'update', rows: [J], path: [], at: null, value: { n: 1 } })
  assert.deepEqual(w.write.guard, { kind: 'absent' }, 'guard kind 3 on the row')
  await answer(s, writes(s)[0]!, { code: 0, version: { epoch: 0, seq: 3 } })
  assert.equal(((await h) as Ack).version, versionText(0, 3))
  // An op from fn is taken as a set's: its operand goes, guarded.
  const o = f.set([K, 'c'], () => op.incr(2))
  await settle()
  const w2 = itemOf(writes(s)[1]!)
  assert.equal(w2.write.change.value, 2)
  assert.deepEqual(w2.write.op, { kind: 'add' })
  assert.deepEqual(w2.write.guard, { kind: 'absent' }, 'nothing read at the field: its absence')
  await answer(s, writes(s)[1]!, { code: 0, version: { epoch: 0, seq: 4 }, result: { value: 2 } })
  assert.equal(((await o) as Ack).value, 2)
})

test('F4: on a field, a missing field, or a field of a missing row, goes with if: { absent: true } on the field; a field that holds a value goes with if: { equals: now }, the value read (write-surface.8; spec/SURFACE.md 5.11)', async () => {
  const { s, f } = await start()
  const v1 = at(s.put({ [K]: { n: 1 } }))
  void v1
  const seen: unknown[] = []
  const a = f.data[K].m.set((now: unknown) => {
    seen.push(now)
    return 7
  })
  await settle()
  const w = itemOf(writes(s)[0]!)
  assert.deepEqual(w.write.change, { type: 'update', rows: [K], path: ['m'], at: null, value: 7 })
  assert.deepEqual(w.write.guard, { kind: 'absent' }, 'the field\'s absence, not the row\'s version')
  const J = keyIn(0, 1)
  const b = f.set([J, 'm'], () => 1)
  await settle()
  assert.deepEqual(itemOf(writes(s)[1]!).write.guard, { kind: 'absent' }, 'a field of a missing row: the leader refuses it absent-row')
  assert.deepEqual(seen, [undefined])
  const held: unknown[] = []
  const c = f.set([K, 'n'], (now: unknown) => {
    held.push(now)
    return 2
  })
  await settle()
  assert.deepEqual(held, [1], 'fn called with the value the field holds')
  const w3 = itemOf(writes(s)[2]!)
  assert.deepEqual([w3.write.change.path, w3.write.change.value], [['n'], 2])
  assert.deepEqual(w3.write.guard, { kind: 'equals', value: 1 }, 'the value read, not the row\'s version')
  await answer(s, writes(s)[0]!, { code: 0, version: { epoch: 0, seq: 5 } })
  await answer(s, writes(s)[1]!, { code: 0, version: { epoch: 0, seq: 6 } })
  await answer(s, writes(s)[2]!, { code: 0, version: { epoch: 0, seq: 7 } })
  await a
  await b
  assert.equal(((await c) as Ack).version, versionText(0, 7))
})

test('F4: after a conflict, set(fn) on a field reads again, calls again and goes with if: { equals: now } of the value it now holds, an object among them (write-surface.8)', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  const seen: unknown[] = []
  const h = f.set([K, 'm'], (now: { c?: number } | undefined) => {
    seen.push(now)
    return { c: (now?.c ?? 0) + 1 }
  })
  await settle()
  assert.deepEqual(itemOf(writes(s)[0]!).write.guard, { kind: 'absent' })
  const v2 = at(s.put({ [K]: { n: 1, m: { c: 3, d: [1, 'x'] } } }))
  await answer(s, writes(s)[0]!, { code: CONFLICT, current: v2 })
  await settle()
  assert.deepEqual(seen, [undefined, { c: 3, d: [1, 'x'] }], 'called again with the field read again')
  const w = itemOf(writes(s)[1]!)
  assert.deepEqual([w.write.change.path, w.write.change.value], [['m'], { c: 4 }])
  assert.deepEqual(w.write.guard, { kind: 'equals', value: { c: 3, d: [1, 'x'] } }, 'the field read, whole')
  // Changed again under it: conflict once more, and the third try is guarded by the newest.
  const v3 = at(s.put({ [K]: { n: 1, m: { c: 9 } } }))
  await answer(s, writes(s)[1]!, { code: CONFLICT, current: v3 })
  await settle()
  assert.deepEqual(itemOf(writes(s)[2]!).write.guard, { kind: 'equals', value: { c: 9 } })
  await answer(s, writes(s)[2]!, { code: 0, version: { epoch: 0, seq: 20 } })
  assert.equal(((await h) as Ack).version, versionText(0, 20))
  assert.equal(writes(s).length, 3)
})

test('F5: held, the retry waits for the fold to pass the conflict\'s current, then reads the store (write-surface.9)', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  const w = f.data.connect()
  await w.ready
  s.auto.deltas = false
  const seen: unknown[] = []
  const h = f.set([K], (now: { n: number }) => {
    seen.push(now)
    return { n: now.n + 1 }
  })
  await settle()
  assert.deepEqual(seen, [{ n: 1 }], 'from the store')
  const subs = s.subs.length
  const b = s.put({ [K]: { n: 5 } })
  await answer(s, writes(s)[0]!, { code: CONFLICT, current: at(b) })
  await settle()
  assert.deepEqual(seen, [{ n: 1 }], 'no call before the fold has the row at current')
  assert.equal(writes(s).length, 1, 'no write')
  assert.equal(s.subs.length, subs, 'no read sent')
  const whole = s.subs.filter((x) => x.sub.selector === WHOLE && x.sub.group === 0).at(-1)!
  s.deltaOf(whole, [b])
  s.flush()
  await settle()
  assert.deepEqual(seen, [{ n: 1 }, { n: 5 }], 'then fn with the new row')
  assert.deepEqual(itemOf(writes(s)[1]!).write.guard, { kind: 'version', version: at(b) })
  assert.equal(s.subs.length, subs, 'from the store')
  void h
})

test('F5: held, the read after the wait is made once the whole frame is folded, never inside the fold: fn gets the row of the frame\'s last DELTA (spec/SURFACE.md 5.10 pick 3)', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  const w = f.data.connect()
  await w.ready
  s.auto.deltas = false
  const seen: unknown[] = []
  const h = f.set([K], (now: { n: number }) => {
    seen.push(now)
    return { n: now.n + 1 }
  })
  await settle()
  const b = s.put({ [K]: { n: 5 } })
  const b2 = s.put({ [K]: { n: 7 } })
  await answer(s, writes(s)[0]!, { code: CONFLICT, current: at(b) })
  // One frame with two DELTAs: the first passes current, the second changes the row again.
  const whole = s.subs.filter((x) => x.sub.selector === WHOLE && x.sub.group === 0).at(-1)!
  s.deltaOf(whole, [b, b2])
  s.flush()
  await settle()
  assert.deepEqual(seen, [{ n: 1 }, { n: 7 }], 'the row after the frame, not the row inside it')
  assert.deepEqual(itemOf(writes(s)[1]!).write.guard, { kind: 'version', version: at(b2) })
  void h
})

test('F5: a destroy() while set(fn) waits for the fold ends it destroyed, with nothing more sent, and the process waits no more (write-surface.9)', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  const w = f.data.connect()
  await w.ready
  s.auto.deltas = false
  let calls = 0
  const h = f.set([K], (now: { n: number }) => {
    calls++
    return { n: now.n + 1 }
  })
  await settle()
  const b = s.put({ [K]: { n: 5 } })
  await answer(s, writes(s)[0]!, { code: CONFLICT, current: at(b) })
  await settle()
  assert.equal(calls, 1, 'it waits for the fold')
  await f.destroy()
  const e = await fails(h)
  assert.ok(e instanceof FeroError)
  assert.deepEqual([e.code, e.outcome, e.key], ['destroyed', 'refused', [K]])
  await settle()
  assert.equal(calls, 1, 'fn is not called again')
  assert.equal(writes(s).length, 1, 'no write after it')
  assert.equal(s.client.waits(), false, 'nothing holds the process')
})

test('F5: with two handles, a destroy() of the other leaves a waiting set(fn) waiting, and a destroy() of its own ends it destroyed (write-surface.9)', async () => {
  const { s, f } = await start()
  const g = await opened(s)
  s.put({ [K]: { n: 1 } })
  const w = f.data.connect()
  await w.ready
  s.auto.deltas = false
  const seen: unknown[] = []
  const mine = f.set([K], (now: { n: number }) => {
    seen.push(now)
    return { n: now.n + 1 }
  })
  let theirs = 0
  const other = g.set([K], (now: { n: number }) => {
    theirs++
    return { n: now.n + 2 }
  })
  await settle()
  assert.equal(writes(s).length, 2)
  const b = s.put({ [K]: { n: 5 } })
  await answer(s, writes(s)[0]!, { code: CONFLICT, current: at(b) })
  await answer(s, writes(s)[1]!, { code: CONFLICT, current: at(b) })
  await settle()
  await g.destroy()
  const e = await fails(other)
  assert.ok(e instanceof FeroError)
  assert.equal(e.code, 'destroyed', 'its own handle\'s destroy() ends it')
  assert.equal(await settled(mine), false, 'the other handle\'s set(fn) still waits')
  const whole = s.subs.filter((x) => x.sub.selector === WHOLE && x.sub.group === 0).at(-1)!
  s.deltaOf(whole, [b])
  s.flush()
  await settle()
  assert.deepEqual(seen, [{ n: 1 }, { n: 5 }], 'it reads again once the fold has passed current')
  assert.equal(theirs, 1, 'the destroyed one is not called again')
  assert.equal(writes(s).length, 3, 'one write more, the waiting one\'s')
  assert.deepEqual(itemOf(writes(s)[2]!).write.change.value, { n: 6 })
  const b2 = s.put({ [K]: { n: 6 } })
  await answer(s, writes(s)[2]!, { code: 0, version: at(b2) })
  s.deltaOf(whole, [b2])
  s.flush()
  await settle()
  assert.equal(((await mine) as Ack).version, versionText(0, at(b2).seq), 'and wins')
})

test('F5: not held, the second one-time read\'s cursor names the conflict\'s current, a position seen (write-surface.9, held by positions.2)', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  const h = f.set([K], (now: { n: number }) => ({ n: now.n + 1 }))
  await settle()
  assert.equal(reads(s).length, 1)
  const b = s.put({ [K]: { n: 5 } })
  await answer(s, writes(s)[0]!, { code: CONFLICT, current: at(b) })
  await settle()
  assert.equal(reads(s).length, 2, 'a second read')
  assert.deepEqual(reads(s)[1]!.sub.cursor, [{ slot: slotOfText(K), at: at(b) }], 'its floor, the conflict\'s current')
  assert.deepEqual(itemOf(writes(s)[1]!).write.change.value, { n: 6 })
  void h
})

test('F6: set(fn) takes no from and no if; ttl on a field is field-ttl; nothing sent (srchi-marks.15)', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  const from = await fails(f.set([K], () => 1, { from: {} }))
  assert.ok(from instanceof FeroError)
  assert.deepEqual([from.code, from.hint], ['bad-arg', 'Leave from out: set(fn) takes no mark.'])
  const cond = await fails(f.set([K], () => 1, { if: { version: versionText(0, 1) } }))
  assert.ok(cond instanceof FeroError)
  assert.equal(cond.code, 'bad-arg')
  assert.match(cond.hint, /its own guard/)
  const ttl = await fails(f.set([K, 'm'], () => 1, { ttl: 5 }))
  assert.ok(ttl instanceof FeroError)
  assert.equal(ttl.code, 'field-ttl')
  for (const o of [{ ttl: 5 }, { once: 'x' }, { timeout: 5 }]) {
    const e = await fails(f.set([K], () => 1, o))
    assert.ok(e instanceof FeroError)
    assert.equal(e.code, 'bad-arg', JSON.stringify(o))
  }
  await settle()
  assert.equal(writes(s).length + reads(s).length, 0, 'nothing sent: not even a read')
})

test('F7: a throw from fn rejects with it; fn giving a function is bad-arg; an assignment of a function makes a set(fn)\'s write', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  const boom = new Error('boom')
  assert.equal(await fails(f.set([K], () => { throw boom })), boom, 'the throw itself')
  const fn = await fails(f.set([K], () => () => 1))
  assert.ok(fn instanceof FeroError)
  assert.equal(fn.code, 'bad-arg')
  assert.equal(writes(s).length, 0, 'nothing sent')
  f.data[K] = (now: { n: number }) => ({ n: now.n + 10 })
  await settle()
  const w = itemOf(writes(s)[0]!)
  assert.deepEqual(w.write.change.value, { n: 11 })
  assert.equal(w.write.guard.kind, 'version')
  // A refusal at issue of an assignment of a function throws there.
  assert.throws(() => { f.data[''] = () => 1 }, (e: unknown) => e instanceof FeroError && e.code === 'invalid-key')
  await answer(s, writes(s)[0]!, { code: 0, version: { epoch: 0, seq: 7 } })
  await settle()
})

test('F7: an assignment\'s set(fn) has no reader, so a throw from its fn, and the refusal that ends it, each go to the fault printer; a verb\'s go to its handle alone (fault.1)', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  const data = f.data as Any
  const boom = new Error('boom')
  data[K] = () => { throw boom }
  await settle()
  assert.deepEqual(s.printed, [boom], 'the throw, printed')
  // A fn that gives a function ends it bad-arg, nothing written.
  data[K].n = () => () => 2
  await settle()
  assert.equal(s.printed.length, 2)
  const e = s.printed[1]
  assert.ok(e instanceof FeroError)
  assert.equal(e.code, 'bad-arg', 'the refusal, printed')
  // Giving up after 8 conflicts is printed once, at the end.
  data[K] = (now: { n: number }) => ({ n: now.n + 1 })
  for (let i = 1; i <= TRIES; i++) {
    await settle()
    await answer(s, writes(s)[i - 1]!, { code: CONFLICT, current: at(s.put({ [K]: { n: i } })) })
  }
  await settle()
  assert.equal(s.printed.length, 3)
  assert.equal((s.printed[2] as FeroError).code, 'conflict')
  // A verb's handle is the app's to read: nothing is printed for it.
  const h = f.set([K], () => { throw boom })
  assert.equal(await fails(h), boom)
  data[K] = () => undefined
  await settle()
  assert.equal(s.printed.length, 3, 'nothing more printed')
  assert.equal(writes(s).length, TRIES)
})

test('F7: an async fn gives a promise, which is no value: unencodable, its hint naming the promise, nothing sent; a promise that rejects is not left unhandled', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  const e = await fails(f.set([K], async (now: { n: number }) => ({ n: now.n + 1 })))
  assert.ok(e instanceof FeroError)
  assert.equal(e.code, 'unencodable')
  assert.equal(e.hint, 'Give back the new value itself, not a promise: fn cannot be async.')
  const later = new Error('later')
  const r = await fails(f.set([K], async () => { throw later }))
  assert.ok(r instanceof FeroError)
  assert.equal(r.code, 'unencodable')
  await settle()
  assert.deepEqual(s.printed, [later], 'its rejection, printed')
  assert.equal(writes(s).length, 0, 'nothing written')
})
