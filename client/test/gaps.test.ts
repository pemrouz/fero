// What C4's second review found no test for (client DESIGN 2.12): the dials against the page's
// values, the code table against SHAPES 11.7, the outcomes, the holes, the checks at issue, the
// links, the opens and a few small points. Each test goes red on the mistake it names.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import fs from 'node:fs'
import { Client, GAP_MS, SESSIONS, WRITE_MS } from '../src/client.ts'
import { CALL_MS } from '../src/call.ts'
import { AGAIN_MS } from '../src/select.ts'
import { FeroError, codeName, streamHex } from '../src/error.ts'
import { HEAD_MOST, nameBytes, stepBytes } from '../src/size.ts'
import { open } from '../src/index.ts'
import { isNamed } from '../src/codec/answer.ts'
import { CAP, HELLO, endMessage, readFrame } from '../src/codec/frame.ts'
import { type AskHead, beginAsk, encodeAskItem } from '../src/codec/ask.ts'
import { putPing, readHello } from '../src/codec/link.ts'
import { Writer } from '../src/codec/num.ts'
import { MARK_STREAM } from '../src/codec/record.ts'
import { type Got, type Reply, Script, frameOf, keyIn, layout, opened, settle, settled } from './script.ts'

/** The lens as app code holds it, untyped. */
type Any = any // eslint-disable-line @typescript-eslint/no-explicit-any

/** A script with an open resource, whose writes and calls it does not answer by itself. */
const manual = async (name = 'orders'): Promise<{ s: Script, f: Awaited<ReturnType<typeof opened>> }> => {
  const s = new Script()
  const f = await opened(s, name)
  s.auto.writes = false
  s.auto.calls = false
  return { s, f }
}

/** Answers `g` and lets the client take it. */
const answer = async (s: Script, g: Got, r: Reply = {}): Promise<void> => {
  s.reply(g, r)
  s.flush()
  await settle()
}

/** What a handle rejects with: it must have ended by now. */
const rejection = async (p: PromiseLike<unknown>): Promise<FeroError> => {
  assert.ok(await settled(p), 'the handle has not ended')
  const e = await Promise.resolve(p).then(() => null, (x: unknown) => x)
  assert.ok(e instanceof FeroError, `not a FeroError: ${String(e)}`)
  return e
}

// ---- The dials, against the values the page writes ----

test('the dials hold the page\'s values: the resend span 1,000 to 2,000 ms, 200 ms after a lost dial, 10 s to send a write, 10 s a call, the frame cap and the head', () => {
  // Pick 8: the resend span, drawn once per client from the world's bytes.
  const spans = new Set<number>()
  for (let i = 0; i < 300; i++) {
    const c = new Client({ project: 'p', wake: () => {} })
    assert.ok(Number.isInteger(c.span) && c.span >= 1000 && c.span <= 2000, `a span of ${c.span}`)
    spans.add(c.span)
  }
  assert.ok(spans.size > 100, 'the span is drawn, not fixed')
  // Pick 5 and pick 8: 200 ms after a lost link or a failed dial; the gap's next tick.
  assert.equal(AGAIN_MS, 200)
  assert.equal(GAP_MS, 1)
  // 2.4: a write never sent within 10 s fails timeout. Pick 0's 8: a call's deadline is 10 s.
  assert.equal(WRITE_MS, 10_000)
  assert.equal(CALL_MS, 10_000)
  // SHAPES 1: 2^22 bytes of body.
  assert.equal(CAP, 4_194_304)
})

test('pick 13: the widest head the writer puts is HEAD_MOST bytes, its check\'s name and its path apart', () => {
  // Every field at its widest, as the writer puts it, so a field the head gains cannot pass the
  // bound unseen: JavaScript numbers at 2^53 - 1, a deriver's marks at 2^64 - 1, the call id too.
  const W = 2 ** 53 - 1
  const M = 2n ** 64n - 1n
  const head: AskHead = {
    ask: W, kind: 'write', resource: new Uint8Array(16).fill(7), check: { name: 'x', version: 255, incarnation: W },
    numbers: { mark: true, stream: MARK_STREAM | 9n, number: M, floor: M, before: M },
    copy: W, callId: W, timeLeft: W, stage: 0, rows: [], path: [],
  }
  // beginAsk puts the message's head and fields 1 to 13 and 19; the body goes after, as it stands.
  const w = new Writer(0)
  const at = beginAsk(w, head, encodeAskItem({ kind: 'mark', slot: 4095 }))
  endMessage(w, at)
  assert.equal(w.n - nameBytes('x')! - stepBytes([], []), HEAD_MOST)
})

test('a write\'s copy and a hint carry the client\'s span as their time left (field 9)', async () => {
  const s = new Script()
  const f = await opened(s)
  await f.set([keyIn(0)], 1)
  assert.equal(s.kind('write')[0]!.ask.timeLeft, s.client.span)
  assert.ok(s.kind('hint').every((g) => g.ask.timeLeft === s.client.span))
})

// ---- The code table, against SHAPES 11.7 read as the spec writes it ----

/** SHAPES 11.7's codes, read from spec/SHAPES.md's table, not from the client. */
const shapesCodes = (): Map<number, string> => {
  const text = fs.readFileSync(new URL('../../spec/SHAPES.md', import.meta.url), 'utf8')
  const from = text.indexOf('### 11.7 Refusal codes')
  const to = text.indexOf('### 11.8', from)
  assert.ok(from > 0 && to > from, 'SHAPES 11.7 was not found')
  const codes = new Map<number, string>()
  for (const line of text.slice(from, to).split('\n')) {
    if (!/^\| \d+ to \d+ \|/.test(line)) continue
    const cell = line.split('|')[3] ?? ''
    for (const m of cell.matchAll(/(\d+) `([a-z-]+)`/g)) codes.set(Number(m[1]), m[2] as string)
  }
  return codes
}

test('the client names each code as SHAPES 11.7 does, all 77, and the codec reads those and done alone', () => {
  const codes = shapesCodes()
  assert.equal(codes.size, 77)
  for (let n = 0; n < 256; n++) {
    assert.equal(codeName(n), codes.get(n) ?? null, `code ${n}`)
    assert.equal(isNamed(n), n === 0 || codes.has(n), `the codec on code ${n}`)
  }
})

// ---- Outcomes ----

test('on copy 0, the may-have-committed codes (90 to 99) reject unknown, and every other refusal refused (pick 17)', async () => {
  const { s, f } = await manual()
  // unknown (91) on a write is not final: the write goes again (2.4); a call takes it below.
  const codes = [...shapesCodes().keys()].filter((n) => n < 140 && n !== 91)
  for (const code of codes) {
    const h = f.set([keyIn(0)], 1)
    await settle()
    await answer(s, s.last(), { code })
    const e = await rejection(h)
    assert.deepEqual([e.code, e.outcome], [codeName(code), code >= 90 && code < 100 ? 'unknown' : 'refused'], `code ${code}`)
  }
  for (const code of [90, 91, 92, 93, 50, 22, 75]) {
    const c = (f.data as Any)[keyIn(0)].m(1)
    await settle()
    await answer(s, s.last(), { code })
    const e = await rejection(c)
    assert.deepEqual([e.code, e.outcome], [codeName(code), code >= 90 ? 'unknown' : 'refused'], `a call's code ${code}`)
  }
})

test('a refusal\'s retry-after reaches the FeroError', async () => {
  const { s, f } = await manual()
  const h = f.set([keyIn(0)], 1)
  await settle()
  await answer(s, s.last(), { code: 75, retryAfter: 1234 })
  assert.equal((await rejection(h)).retryAfter, 1234)
})

test('a hint answered a not-now code (70 to 89) goes again after its retry-after, not before', async () => {
  const s = new Script()
  s.auto.hints = false
  const p = open('orders', { hosts: ['a', 'b'] }, s.client)
  s.pump()
  const g = s.kind('hint').find((x) => x.ask.check?.name === 'orders')!
  s.reply(g, { code: 75, retryAfter: 300 })
  s.flush()
  s.pump()
  const copies = (): number => s.kind('hint').filter((x) => x.ask.check?.name === 'orders').length
  s.tick(299)
  assert.equal(copies(), 1, 'not before its retry-after')
  s.tick(1)
  assert.equal(copies(), 2)
  assert.equal(s.kind('hint').at(-1)!.address === 'a' || s.kind('hint').at(-2)!.address === 'a', true, 'to the same seed')
  s.auto.hints = true
  for (const h of s.kind('hint')) if (!h.answered) s.reply(h)
  s.flush()
  s.pump()
  assert.equal((await p).name, 'orders')
})

// ---- Holes ----

test('a write that times out never sent is a hole: the next write in its slot names 0 before it', async () => {
  const { s, f } = await manual()
  s.hold.add('b')
  const k = keyIn(1)
  const h = f.set([k], 1)
  await settle()
  s.tick(WRITE_MS)
  assert.equal((await rejection(h)).code, 'timeout')
  f.set([k], 2)
  s.up(s.linkTo('b'))
  s.pump()
  const w = s.kind('write').at(-1)!
  assert.deepEqual([w.ask.numbers.number, w.ask.numbers.before], [2, 0])
})

test('a write destroy() ends after a copy left is a hole: the next write in its slot names 0 before it', async () => {
  const { s, f } = await manual()
  const k = keyIn(0)
  f.set([k], 1)
  await settle()
  await f.destroy()
  const g = await opened(s)
  s.auto.writes = false
  g.set([k], 2)
  await settle()
  const w = s.kind('write').at(-1)!
  assert.deepEqual([w.ask.numbers.number, w.ask.numbers.before], [2, 0])
})

test('a call out with no answer is never sent again, however long it waits', async () => {
  const { s, f } = await manual()
  void (f.data as Any)[keyIn(0)].m(1)
  await settle()
  const n = s.kind('call').length
  for (let i = 0; i < 4; i++) s.tick(s.client.span)
  assert.equal(s.kind('call').length, n)
})

test('gap sends again its write and the lower open writes of its slot, never a higher one', async () => {
  const { s, f } = await manual()
  const k = keyIn(0)
  f.set([k, 'a'], 1)
  f.set([k, 'b'], 2)
  f.set([k, 'c'], 3)
  await settle()
  const n = s.got.length
  await answer(s, s.got[n - 2]!, { code: 144 })
  s.tick(GAP_MS)
  assert.deepEqual(s.got.slice(n).map((g) => g.ask.numbers.number), [1, 2])
})

// ---- Checks at issue ----

test('each of Object.prototype\'s twelve names is invalid-key, in the row key and in the path; nothing is sent', async () => {
  const { s, f } = await manual()
  const names = ['__defineGetter__', '__defineSetter__', '__lookupGetter__', '__lookupSetter__', '__proto__', 'constructor',
    'hasOwnProperty', 'isPrototypeOf', 'propertyIsEnumerable', 'toLocaleString', 'toString', 'valueOf']
  assert.deepEqual(names.slice().sort(), Object.getOwnPropertyNames(Object.prototype).sort())
  const n = s.got.length
  for (const name of names) {
    assert.equal((await rejection(f.set([name], 1))).code, 'invalid-key', name)
    assert.equal((await rejection(f.set([keyIn(0), 'x', name], 1))).code, 'invalid-key', name)
  }
  await settle()
  assert.equal(s.got.length, n)
})

test('a field write nests to 60 with its path and value together, and no further', async () => {
  const { s, f } = await manual()
  const nest = (d: number): unknown => {
    let v: unknown = 1
    for (let i = 0; i < d; i++) v = { x: v }
    return v
  }
  const path = Array.from({ length: 10 }, (_, i) => `f${i}`)
  const ok = f.set([keyIn(0), ...path], nest(50))
  await settle()
  assert.equal(await settled(ok), false, 'path 10 and value 50 make 60, which goes out')
  assert.equal(s.kind('write').length, 1)
  assert.equal((await rejection(f.set([keyIn(0), ...path], nest(51)))).code, 'unencodable')
  assert.equal((await rejection(f.set([keyIn(0)], nest(61)))).code, 'unencodable')
})

test('a bare mark goes only on a deriver\'s stream, bit 63 set', async () => {
  const { s } = await manual()
  const res = s.client.resource('orders', ['a'])
  assert.throws(() => s.client.mark(res, s.client.session, 0, 1n), RangeError)
  const d = s.client.stream(MARK_STREAM | 5n)
  assert.doesNotThrow(() => s.client.mark(res, d, 0, 1n))
})

// ---- Links ----

test('each link\'s HELLO carries a fresh nonce', async () => {
  const s = new Script()
  const f = await opened(s)
  f.set([keyIn(0)], 1)
  f.set([keyIn(1)], 2)
  await settle()
  const nonces = s.frames.flatMap((x) => readFrame(x.bytes).messages.filter((m) => m.verb === HELLO).map((m) => streamHexOf(readHello(m.body).nonce)))
  assert.ok(nonces.length >= 2)
  assert.equal(new Set(nonces).size, nonces.length)
})

/** Bytes as hex, to compare. */
const streamHexOf = (b: Uint8Array): string => [...b].map((x) => x.toString(16).padStart(2, '0')).join('')

test('the client wakes its driver once until the drain comes, however many asks it makes', () => {
  let wakes = 0
  const c = new Client({ project: 'shop', wake: () => { wakes++ } })
  const res = c.resource('orders', ['a'])
  assert.equal(wakes, 1)
  for (let i = 0; i < 5; i++) c.write(res, [keyIn(0)], 'update', i, undefined)
  c.tick(5)
  assert.equal(wakes, 1, 'once until the drain')
  c.drain()
  c.write(res, [keyIn(0)], 'update', 9, undefined)
  assert.equal(wakes, 2)
})

test('a turn\'s messages stay in one frame up to the cap: the frame is not split early', async () => {
  const { s, f } = await manual()
  s.drive = false
  // Four writes, each under a record's bound of about 1 MiB (write-surface.4), fill the frame near its cap.
  const big = 'x'.repeat(Math.floor(CAP / 4) - 1024)
  for (let i = 0; i < 4; i++) f.set([keyIn(0, i)], big)
  s.pump()
  const frames = s.drains.at(-1)!.frames
  assert.equal(frames.length, 1)
  assert.ok(frames[0]!.bytes.length - 12 > CAP - 10_000, 'near the cap, in one frame')
})

// ---- Opens and routing ----

test('#sessions\' hint is sent once, however many resources open', async () => {
  const s = new Script()
  await opened(s, 'orders')
  await opened(s, 'users')
  await opened(s, 'items')
  assert.equal(s.kind('hint').filter((g) => g.ask.check?.name === SESSIONS).length, 1)
})

test('a failure of #sessions\' hint ends every open waiting on it', async () => {
  const s = new Script()
  s.wrongCluster.add(SESSIONS)
  const p = open('orders', { hosts: 'a' }, s.client)
  const q = open('users', { hosts: 'a' }, s.client)
  s.pump()
  for (const x of [p, q]) {
    const e = await rejection(x)
    assert.equal(e.code, 'wrong-cluster')
  }
})

test('a newer check\'s answer is taken: its leader hint routes the next write', async () => {
  const { s, f } = await manual()
  const k = keyIn(0)
  f.set([k], 1)
  await settle()
  assert.equal(s.last().address, 'a')
  s.check = layout(2, 1)
  // The answer carries a check when the ask did; this one is put by hand.
  await answer(s, s.last(), { version: { epoch: 0, seq: 1 }, check: { ...layout(2, 1), resource: s.idOf('orders') } })
  f.set([k], 2)
  await settle()
  assert.equal(s.last().address, 'c')
})

// ---- Small points ----

test('a stream\'s hex is 16 digits, zeros first', () => {
  assert.equal(streamHex(1n), '0000000000000001')
  assert.equal(streamHex(0xabcn), '0000000000000abc')
  assert.equal(streamHex((1n << 64n) - 1n), 'ffffffffffffffff')
})

test('a copy\'s bytes are the bytes made at issue: a value changed after issue does not change them (write-surface.2)', async () => {
  const { s, f } = await manual()
  const v: { n: number, list: number[] } = { n: 1, list: [1, 2] }
  f.set([keyIn(0)], v)
  await settle()
  const at = s.kind('write').length
  v.n = 99
  v.list.push(3)
  s.tick(s.client.span)
  assert.equal(s.kind('write').length, at + 1, 'a second copy went')
  assert.deepEqual(s.kind('write').at(-1)!.ask.item, s.kind('write').at(-2)!.ask.item)
  assert.deepEqual((s.kind('write').at(-1)!.ask.item as Any).write.change.value, { n: 1, list: [1, 2] })
})

// ---- What the second review's planted mistakes passed ----

test('a root call goes to a server whose link is up before it dials a seed', async () => {
  const { s, f } = await manual()
  s.auto.calls = true
  // Group 1's leader is b: a write there brings b's link up.
  f.set([keyIn(1)], 1)
  await settle()
  s.drop(s.linkTo('a'))
  s.pump()
  const dials = s.drains.flatMap((d) => d.dial.map((x) => x.address)).length
  assert.equal(await (f.data as Any).ping(1), 'ping:ok')
  assert.equal(s.last().address, 'b')
  assert.equal(s.drains.flatMap((d) => d.dial.map((x) => x.address)).length, dials, 'no seed was dialed')
})

test('a root call with no link up turns through the seeds as its dials fail, never one seed for ever (pick 16)', async () => {
  const s = new Script()
  const f = await opened(s, 'orders', { hosts: ['a', 'b', 'c'] })
  s.refuse.add('a')
  s.drop(s.linkTo('a'))
  s.pump()
  const before = s.drains.flatMap((d) => d.dial.map((x) => x.address)).length
  const h = (f.data as Any).ping(1) as Promise<unknown>
  await settle()
  for (let t = 0; t < 4; t++) s.tick(AGAIN_MS)
  await settle()
  const dials = s.drains.flatMap((d) => d.dial.map((x) => x.address)).slice(before)
  assert.deepEqual(dials.slice(0, 2), ['a', 'b'], 'the dial after a failed one goes to the next seed')
  assert.equal(await h, 'ping:ok')
  assert.equal(s.kind('call').at(-1)?.address, 'b')
})

test('a PING before the server\'s HELLO closes the link', async () => {
  const s = new Script()
  s.auto.hello = false
  s.auto.hints = false
  void open('orders', { hosts: ['a', 'b'] }, s.client)
  s.pump()
  const w = new Writer(16)
  putPing(w, { clock: 5, draining: false, retiring: false })
  s.deliver(s.linkTo('a'), frameOf(w.copy()))
  s.pump()
  assert.equal(s.faults.length, 1)
  assert.match(String(s.faults[0]), /PING before/)
  assert.ok(s.closed.includes(s.linkTo('a')))
})

test('any server value but false is a server\'s option on a client\'s open: refused config (open.1)', async () => {
  const s = new Script()
  for (const server of [true, 1, 'yes', {}, null]) {
    const e = await rejection(open('orders', { hosts: 'a', server } as Any, s.client))
    assert.equal(e.code, 'config', String(server))
  }
})

test('a marked write\'s floor is the lowest open mark of its slot, not its own number (stream-numbers.9)', async () => {
  const { s } = await manual()
  const res = s.client.resource('orders', ['a'])
  const st = s.client.stream(MARK_STREAM | 7n)
  const k = keyIn(0)
  s.client.write(res, [k], 'update', 1, undefined, { stream: st, number: 5n })
  s.client.write(res, [k], 'update', 2, undefined, { stream: st, number: 9n })
  await settle()
  assert.deepEqual([s.last().ask.numbers.number, s.last().ask.numbers.floor], [9n, 5n])
})

test('a lost link sends again only the attempts whose latest copy was on it', async () => {
  const { s, f } = await manual()
  f.set([keyIn(0)], 1)
  f.set([keyIn(0, 1)], 2)
  await settle()
  const [w1, w2] = s.kind('write').slice(-2) as [Got, Got]
  assert.deepEqual([w1.address, w2.address], ['a', 'a'])
  // A newer check's answer names c group 0's leader; w1's copy 0 stays out on a, unanswered.
  await answer(s, w2, { version: { epoch: 0, seq: 1 }, check: { ...layout(2, 1), resource: s.idOf('orders') } })
  s.tick(s.client.span)
  assert.deepEqual([s.last().address, s.last().ask.copy], ['c', 1], 'w1\'s copy 1 went to c')
  const n = s.kind('write').length
  s.drop(w1.link)
  s.pump()
  s.tick(AGAIN_MS)
  assert.equal(s.kind('write').length, n, 'its latest copy is out on c: losing a sends nothing again')
})

test('a resource destroyed before its hint left sends no hint', async () => {
  const s = new Script()
  await opened(s)
  s.drive = false
  const res = s.client.resource('gone', ['a'])
  s.client.destroy(res)
  s.pump()
  assert.equal(s.kind('hint').filter((g) => g.ask.check?.name === 'gone').length, 0)
})
