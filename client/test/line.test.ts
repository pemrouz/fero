// The client's `line: true` option (client DESIGN 2.15), which a server life's own asks use: one
// link, up from the start, no HELLO either way, never closed, and a copy that goes again with no
// wait. With the option off, a write answered `unknown` waits 50 ms.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { Client } from '../src/client.ts'
import type { FeroError } from '../src/error.ts'
import { ASK, HELLO, readFrame } from '../src/codec/frame.ts'
import { type Ask, readAsk } from '../src/codec/ask.ts'
import { type Answer } from '../src/codec/answer.ts'
import { MOVED, NO_LEADER, RETRY, UNKNOWN } from '../src/codec/code.ts'
import { Writer } from '../src/codec/num.ts'
import { putHello } from '../src/codec/link.ts'
import { Script, answerBytes, frameOf, keyIn, layout, opened, spanned } from './script.ts'

/** The ASKs of a drain's frames, each with its link and the verbs of its frame's messages. */
const drained = (c: Client): { asks: { link: number, ask: Ask }[], verbs: number[], dials: number, closes: number } => {
  const d = c.drain()
  const asks: { link: number, ask: Ask }[] = []
  const verbs: number[] = []
  for (const f of d.frames) {
    for (const m of readFrame(f.bytes).messages) {
      verbs.push(m.verb)
      if (m.verb === ASK) asks.push({ link: f.link, ask: readAsk(m.flags, m.body) })
    }
  }
  return { asks, verbs, dials: d.dial.length, closes: d.close.length }
}

/** An answer to `ask`: done with a check for a hint, else of code `code`. */
const answer = (ask: Ask, code = 0): Answer => ({
  ask: ask.ask, stage: 0, code, version: null, skipped: false, retryAfter: null, where: null,
  current: null, reason: null, result: null, home: null,
  check: ask.check !== null && code === 0 ? layout() : null,
})

test('the line client has one link up from its start, sends no HELLO, never closes, and resends a write at once', () => {
  let woken = 0
  const c = new Client({ project: 'shop', wake: () => { woken++ }, line: true, now: 0 })
  const holder = c.hold(c.resource('orders', ['line']))
  c.write(holder, [keyIn(0)], 'update', 1, undefined)
  assert.ok(woken > 0, 'a write wakes the client')
  const first = drained(c)
  assert.equal(first.dials, 0, 'no dial: the line is up from the start')
  assert.ok(first.asks.length > 0 && first.asks.every((a) => a.ask.kind === 'hint'), 'the open\'s hints go first')
  assert.ok(!first.verbs.includes(HELLO), 'no HELLO is sent')
  const link = (first.asks[0] as { link: number }).link
  assert.ok(first.asks.every((a) => a.link === link), 'one link')
  c.deliver(link, frameOf(...first.asks.map((a) => answerBytes(answer(a.ask)))))
  const second = drained(c)
  assert.equal(second.dials, 0)
  const writes = second.asks.filter((a) => a.ask.kind === 'write')
  assert.deepEqual(writes.map((a) => [a.link, a.ask.copy]), [[link, 0]])
  // `unknown` on a write: it goes again in the same turn, no tick of the clock in between.
  c.deliver(link, frameOf(answerBytes(answer((writes[0] as { ask: Ask }).ask, UNKNOWN))))
  c.tick(0)
  const again = drained(c)
  assert.deepEqual(again.asks.filter((a) => a.ask.kind === 'write').map((a) => [a.link, a.ask.copy]), [[link, 1]], 'a resend waits 0 ms')
  assert.equal(again.dials + again.closes, 0)
  // Ending the resource closes no link: the line is no socket.
  assert.ok(c.release(holder))
  assert.equal(drained(c).closes, 0, 'the line never closes')
  const later = c.resource('orders', ['line'])
  c.write(c.hold(later), [keyIn(0)], 'update', 2, undefined)
  const after = drained(c)
  assert.equal(after.dials, 0, 'a later open dials nothing: the line link is still there')
  assert.ok(after.asks.every((a) => a.link === link), 'and goes on the same link')
})

test('on the line a copy refused no-leader, retry or moved, or a write\'s told unknown, waits the line wait, or goes at once at resend() (SHELL 2.8)', () => {
  const writes = (c: Client): Ask[] => drained(c).asks.filter((a) => a.ask.kind === 'write').map((a) => a.ask)
  // A not-now refusal carries its wait, which the line does not take: its own is the line wait.
  const notNow = (ask: Ask, code: number): Answer => ({ ...answer(ask, code), retryAfter: code === UNKNOWN ? null : 5, where: code === MOVED ? 'b' : null })
  for (const code of [NO_LEADER, RETRY, MOVED, UNKNOWN]) {
    const c = new Client({ project: 'shop', wake: () => {}, line: true, now: 0, lineWait: 50 })
    c.write(c.hold(c.resource('orders', ['line'])), [keyIn(0)], 'update', 1, undefined)
    const first = drained(c)
    const link = (first.asks[0] as { link: number }).link
    c.deliver(link, frameOf(...first.asks.map((a) => answerBytes(answer(a.ask)))))
    const [w] = writes(c)
    assert.ok(w !== undefined)
    assert.equal(c.due(), c.span, 'its answer not come, it goes again the resend span later')
    c.deliver(link, frameOf(answerBytes(notNow(w, code))))
    c.tick(0)
    assert.deepEqual(writes(c), [], 'the copy waits')
    assert.equal(c.due(), 50, 'due() names it')
    c.tick(49)
    assert.deepEqual(writes(c), [])
    c.tick(50)
    const [again] = writes(c)
    assert.equal(again?.copy, 1, 'it goes again once its wait has passed')
    assert.equal(c.due(), 50 + c.span)
    // Refused again; a leader change the main thread sees ends the wait at once.
    c.deliver(link, frameOf(answerBytes(notNow(again as Ask, code))))
    c.tick(50)
    assert.deepEqual(writes(c), [])
    assert.equal(c.due(), 100)
    c.resend()
    assert.equal(c.due(), 50, 'now')
    assert.deepEqual(writes(c).map((a) => a.copy), [2], 'resend() sends it now')
    c.resend()
    assert.deepEqual(writes(c), [], 'and only once')
  }
  // With no line wait (the world's), the copy goes in the same turn: due() names now.
  const c = new Client({ project: 'shop', wake: () => {}, line: true, now: 0 })
  c.write(c.hold(c.resource('orders', ['line'])), [keyIn(0)], 'update', 1, undefined)
  const first = drained(c)
  const link = (first.asks[0] as { link: number }).link
  c.deliver(link, frameOf(...first.asks.map((a) => answerBytes(answer(a.ask)))))
  const [w] = writes(c)
  c.deliver(link, frameOf(answerBytes({ ...answer(w as Ask, NO_LEADER), retryAfter: 5 })))
  assert.equal(c.due(), 0)
  assert.deepEqual(writes(c).map((a) => a.copy), [1])
  assert.throws(() => new Client({ project: 'shop', wake: () => {}, line: true, lineWait: -1 }), /line wait/)
})

test('a deadline counts from the driver\'s clock, not from the last tick, and due() names it', async () => {
  let t = 0
  const c = new Client({ project: 'shop', wake: () => {}, line: true, clock: () => t, lineWait: 50 })
  const holder = c.hold(c.resource('orders', ['line']))
  const how: string[] = []
  const ask = (what: string, h: unknown): void => { (h as Promise<unknown>).catch((e: FeroError) => { how.push(`${what} ${e.code} ${e.outcome} at ${t}`) }) }
  // Three seconds with no tick, as an idle server's client has between two renews.
  t = 3_000
  ask('call', c.call(holder, [keyIn(0)], 'ping', 1, { timeout: 200 }))
  ask('write', c.write(holder, [keyIn(1)], 'update', 1, { timeout: 300 }))
  c.write(holder, [keyIn(1, 1)], 'update', 1, undefined)
  const first = drained(c)
  const link = (first.asks[0] as { link: number }).link
  c.deliver(link, frameOf(...first.asks.map((a) => answerBytes(answer(a.ask)))))
  assert.equal(drained(c).asks.length, 3)
  for (const at of [3_200, 3_300]) {
    assert.equal(c.due(), at)
    for (t = at - 1; t <= at; t++) { c.tick(t); await new Promise((ok) => { setImmediate(ok) }) }
  }
  assert.equal(c.due(), 3_000 + c.span, 'the write with no timeout goes again')
  assert.deepEqual(how, ['call timeout unknown at 3200', 'write timeout unknown at 3300'])
})

test('on the line, an ask behind a call of its own stream goes when the call ends, and due() says nothing of it (2.4)', () => {
  const c = new Client({ project: 'shop', wake: () => {}, line: true, now: 0, lineWait: 50 })
  const holder = c.hold(c.resource('orders', ['line']))
  c.call(holder, [keyIn(0)], 'ping', 1, undefined)
  c.write(holder, [keyIn(0)], 'update', 1, undefined)
  const first = drained(c)
  const link = (first.asks[0] as { link: number }).link
  c.deliver(link, frameOf(...first.asks.map((a) => answerBytes(answer(a.ask)))))
  const [call, write] = drained(c).asks
  c.deliver(link, frameOf(answerBytes({ ...answer((write as { ask: Ask }).ask, RETRY), retryAfter: 5 })))
  assert.equal(c.due(), 10_000, 'the call\'s own deadline, and nothing before it')
  c.tick(1_000)
  assert.deepEqual(drained(c).asks, [])
  c.deliver(link, frameOf(answerBytes(answer((call as { ask: Ask }).ask))))
  assert.deepEqual(drained(c).asks.map((a) => [a.ask.kind, a.ask.copy]), [['write', 1]])
})

test('due() names the earliest not-now wait before a resend, which is a span after its copy (SHELL 2.8)', () => {
  const writes = (c: Client): { link: number, ask: Ask }[] => drained(c).asks.filter((a) => a.ask.kind === 'write')
  const c = new Client({ project: 'shop', wake: () => {}, line: true, now: 0, lineWait: 50 })
  const holder = c.hold(c.resource('orders', ['line']))
  c.write(holder, [keyIn(0)], 'update', 1, undefined)
  c.write(holder, [keyIn(0, 1)], 'update', 2, undefined)
  const first = drained(c)
  const link = (first.asks[0] as { link: number }).link
  c.deliver(link, frameOf(...first.asks.map((a) => answerBytes(answer(a.ask)))))
  const [w1, w2] = writes(c)
  assert.ok(w1 !== undefined && w2 !== undefined)
  assert.equal(c.due(), c.span, 'both out: their resend')
  // The first copy is refused at 0 ms, the second at 10 ms: they are due at 50 and at 60.
  c.deliver(link, frameOf(answerBytes({ ...answer(w1.ask, NO_LEADER), retryAfter: 5 })))
  c.tick(10)
  c.deliver(link, frameOf(answerBytes({ ...answer(w2.ask, RETRY), retryAfter: 5 })))
  c.tick(10)
  assert.equal(c.due(), 50, 'the earlier one, not the later')
  c.tick(50)
  assert.equal(writes(c).length, 1, 'the first copy went')
  assert.equal(c.due(), 60, 'the second is next')
  c.tick(60)
  assert.equal(writes(c).length, 1, 'the second copy went')
  assert.equal(c.due(), 50 + c.span, 'no wait is left: the first copy\'s resend')
})

test('on the line a hint told retry, no-leader or moved waits the line wait too, and due() names it: a resource another server holds makes no step after step', () => {
  for (const code of [RETRY, NO_LEADER, MOVED]) {
    const c = new Client({ project: 'shop', wake: () => {}, line: true, now: 0, lineWait: 50 })
    c.hold(c.resource('orders', ['line']))
    const hints = (): { link: number, ask: Ask }[] => drained(c).asks.filter((a) => a.ask.kind === 'hint' && a.ask.check?.name === 'orders')
    const [first] = hints()
    assert.ok(first !== undefined)
    c.deliver(first.link, frameOf(answerBytes({ ...answer(first.ask, code), where: code === MOVED ? 'b' : null, retryAfter: 5 })))
    assert.equal(hints().length, 0, `${code}: not in the turn that took the answer`)
    assert.equal(c.due(), 50, `${code}: due after the line wait`)
    c.tick(49)
    assert.equal(hints().length, 0, `${code}: nor before it`)
    c.tick(50)
    assert.deepEqual(hints().map((a) => [a.link, a.ask.copy]), [[first.link, 1]], `${code}: then once`)
    assert.equal(c.due(), c.span, `${code}: then no more than a resend, of the hint for the sessions' table, out since 0`)
  }
})

test('with the option off, a write answered unknown waits 50 ms, and a HELLO is sent', async () => {
  const s = new Script()
  const f = await opened(s)
  s.auto.writes = false
  f.set([keyIn(0)], 1)
  await Promise.resolve()
  s.pump()
  const first = s.last()
  assert.ok(s.frames.some((x) => readFrame(x.bytes).messages.some((m) => m.verb === HELLO)), 'a socket link says HELLO')
  s.reply(first, { code: UNKNOWN })
  s.flush()
  const n = s.kind('write').length
  s.tick(0)
  assert.equal(s.kind('write').length, n, 'no resend at once')
  s.tick(49)
  assert.equal(s.kind('write').length, n, 'none a tick before')
  s.tick(1)
  assert.equal(s.kind('write').length, n + 1, 'it goes again at 50 ms (2.4)')
})

test('a HELLO on the line is a fault of the line link, though it names the project and a member', () => {
  const faults: { link: number, e: unknown }[] = []
  const c = new Client({ project: 'shop', wake: () => {}, line: true, now: 0, fault: (link, e) => { faults.push({ link, e }) } })
  const holder = c.hold(c.resource('orders', ['line']))
  c.write(holder, [keyIn(0)], 'update', 1, undefined)
  const link = (drained(c).asks[0] as { link: number }).link
  const w = new Writer(64)
  putHello(w, { project: 'shop', version: 1, lowest: 1, role: 'member', member: new Uint8Array(16).fill(7), disk: new Uint8Array(16), nonce: new Uint8Array(16).fill(1), hashes: [], folds: [] })
  c.deliver(link, frameOf(w.copy()))
  assert.equal(faults.length, 1, 'the HELLO is refused')
  assert.equal(faults[0]?.link, link)
  assert.match(String((faults[0]?.e as Error).message), /a HELLO on the line/)
})

test('the line client holds a lease only when asked, and says when its next renew is due (server DESIGN 2.12)', () => {
  for (const lease of [false, true]) {
    const c = new (spanned(1_500))({ project: 'shop', wake: () => {}, line: true, now: 0, ...(lease ? { lease } : {}) })
    c.hold(c.resource('orders', ['line']))
    const first = drained(c)
    const link = (first.asks[0] as { link: number }).link
    c.deliver(link, frameOf(...first.asks.map((a) => answerBytes(answer(a.ask)))))
    const writes = drained(c).asks.filter((a) => a.ask.kind === 'write')
    assert.equal(writes.length, lease ? 1 : 0, lease ? 'the register, beside the open' : 'no lease on the line unless asked')
    assert.equal(c.due(), lease ? c.span : null, 'no renew is due while the register is out: its resend')
    if (!lease) continue
    c.deliver(link, frameOf(answerBytes({ ...answer((writes[0] as { ask: Ask }).ask), version: { epoch: 0, seq: 1 } })))
    assert.equal(c.due(), 500, 'the renew is due a third of session.ms after the done')
    c.tick(499)
    assert.equal(drained(c).asks.length, 0)
    c.tick(500)
    assert.equal(drained(c).asks.filter((a) => a.ask.kind === 'write').length, 1, 'the renew goes when due')
    assert.equal(c.due(), 500 + c.span, 'and none is due while it is out')
  }
})
