// C-link (client DESIGN 5.3): one frame a link a turn (CL1), a bad checksum or decode, the
// messages a client is never sent, HELLO, PING, and an answer taken only on its own link. Then
// C4 (spec/READS.md picks 10 and 13): what a live link's `closed` and `ready` give at its end,
// and a read of its value after it.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { EventEmitter } from 'node:events'
import { inspect } from 'node:util'
import { Writer } from '../src/codec/num.ts'
import { CAP, HEAD, readFrame } from '../src/codec/frame.ts'
import { putHello } from '../src/codec/link.ts'
import { putAsk } from '../src/codec/ask.ts'
import { PARTITION, putEnd } from '../src/codec/flow.ts'
import { BAD_CURSOR, END_CODE, EXPIRED, REDEPLOYED, VIEW_TOO_BIG, codeName } from '../src/codec/code.ts'
import { printer } from '../src/fault.ts'
import { FeroError } from '../src/error.ts'
import { offHits, switchAllOn, switchOff } from '../src/rule.ts'
import { type Answer } from '../src/codec/answer.ts'
import { type Handle } from '../src/handle.ts'
import { answerBytes, frameOf, frameRaw, keyIn, opened, PROJECT, rejection, Script, settle, settled, type Any, type Got, type ServerSub } from './script.ts'
import { J, K, change, go, slot, start, subOf, whole } from './reading.ts'
import { putPing } from './server-half.ts'

/** A message's bytes, from its writer. */
const bytesOf = (put: (w: Writer) => void): Uint8Array => {
  const w = new Writer(64)
  put(w)
  return w.copy()
}

/** A done answer to `g`, as the script would put it. */
const done = (g: Got, seq = 1): Answer => ({
  ask: g.ask.ask, stage: 0, code: 0, version: { epoch: 0, seq }, skipped: false, retryAfter: null, where: null,
  current: null, reason: null, result: null, check: null, home: null,
})

/** A script with an open resource and a write out on link a, not answered. */
const oneOut = async (): Promise<{ s: Script, h: Handle<unknown>, g: Got, link: number }> => {
  const s = new Script()
  const f = await opened(s)
  s.auto.writes = false
  const h = f.set([keyIn(0)], 1) as Handle<unknown>
  await settle()
  const g = s.last()
  return { s, h, g, link: g.link }
}

/** The link closed, a fault was taken, and the write went again to the next guess. */
const closedAndResent = async (s: Script, link: number, h: Handle<unknown>): Promise<void> => {
  await settle()
  assert.ok(s.closed.includes(link), 'the link closed')
  assert.equal(s.faults.length, 1, 'one fault')
  assert.equal(await settled(h), false)
  assert.deepEqual([s.last().address, s.last().ask.copy], ['b', 1], 'the write went again to the next guess')
}

test('one frame a link a turn, whatever the asks (write-surface.13; CL1)', async () => {
  const s = new Script()
  const f = await opened(s)
  const before = s.client.tally.frames
  const hs: PromiseLike<unknown>[] = []
  for (let i = 0; i < 5; i++) hs.push(f.set([keyIn(0, i)], i), f.set([keyIn(1, i)], i))
  hs.push((f.data as Any)[keyIn(1)].ping(1), (f.data as Any).ping(2))
  await settle()
  const sent = s.frames.slice(1)
  assert.deepEqual(sent.map((x) => [s.address(x.link), readFrame(x.bytes).messages.length]), [['a', 6], ['b', 7]],
    'a: its five writes and the root call; b: its HELLO, its five writes and the path call')
  for (const d of s.drains) {
    const links = d.frames.map((x) => x.link)
    assert.equal(new Set(links).size, links.length, 'no link has two frames in one drain')
  }
  await Promise.all(hs)
  assert.equal(s.client.tally.frames - before, 2)
})

test('past the frame cap a turn\'s messages take more frames, each under the cap', async () => {
  const s = new Script()
  const f = await opened(s)
  // Five writes, each under a record's bound of about 1 MiB (write-surface.4), pass the cap together.
  const big = 'x'.repeat(1_000_000)
  await Promise.all([0, 1, 2, 3, 4].map((i) => f.set([keyIn(0, i)], big)))
  const frames = s.frames.filter((x) => x.bytes.length > 1_000_000)
  assert.equal(frames.length, 2)
  for (const x of frames) assert.ok(x.bytes.length - HEAD <= CAP)
})

test('a frame whose checksum is wrong closes its link (links.3)', async () => {
  const { s, h, g, link } = await oneOut()
  const bad = frameOf(answerBytes(done(g)))
  bad[8] = (bad[8] as number) ^ 1
  s.deliver(link, bad)
  await closedAndResent(s, link, h)
})

test('a frame that does not decode closes its link (links.3)', async () => {
  const { s, h, g, link } = await oneOut()
  const whole = frameOf(answerBytes(done(g)))
  s.deliver(link, whole.subarray(0, whole.length - 1))
  await closedAndResent(s, link, h)
})

test('an answer whose message does not decode closes its link', async () => {
  const { s, h, g, link } = await oneOut()
  const m = answerBytes(done(g))
  m[1] = 0x10
  assert.equal(frameRaw(answerBytes(done(g))).length, frameOf(answerBytes(done(g))).length)
  assert.deepEqual(frameRaw(answerBytes(done(g))), frameOf(answerBytes(done(g))), 'frameRaw seals as sealFrame does')
  s.deliver(link, frameRaw(m))
  await closedAndResent(s, link, h)
})

test('a message a client is never sent closes its link: an ASK, an END, a second HELLO', async () => {
  const msgs = [
    bytesOf((w) => putAsk(w, {
      ask: 0, kind: 'hint', resource: new Uint8Array(16), check: { name: 'x', version: 1, incarnation: 0 },
      numbers: { stream: 1n, number: 0, floor: 0, before: 0 }, copy: 0, callId: 0, timeLeft: 0, stage: 0, rows: [], path: [], item: null, call: null,
    })),
    bytesOf((w) => putEnd(w, { sub: 1, code: 143, where: null, earliest: null })),
    bytesOf((w) => putHello(w, { project: PROJECT, version: 1, lowest: 1, role: 'member', member: new Uint8Array(16).fill(9), disk: new Uint8Array(16), nonce: new Uint8Array(16), hashes: [], folds: [] })),
  ]
  for (const m of msgs) {
    const { s, h, link } = await oneOut()
    s.deliver(link, frameOf(m))
    await closedAndResent(s, link, h)
  }
})

test('the server\'s HELLO must name the client\'s project and role 1, else the link closes', async () => {
  for (const [project, role, why] of [['other', 'member', /its server is in the project other/], [PROJECT, 'client', /a HELLO of a client/]] as const) {
    const s = new Script({ serverProject: project })
    // No hint is answered, so the one fault is the HELLO's, not an answer before it.
    s.auto.hints = false
    if (role === 'client') {
      s.auto.hello = false
      void opened(s)
      await settle()
      const link = s.linkTo('a')
      s.bytes(link, bytesOf((w) => putHello(w, { project: PROJECT, version: 1, lowest: 1, role: 'client', member: new Uint8Array(16), disk: new Uint8Array(16), nonce: new Uint8Array(16), hashes: [], folds: [] })))
      s.flush()
    } else {
      void opened(s)
      await settle()
    }
    s.pump()
    assert.ok(s.closed.includes(s.linkTo('a')), `${project} ${role}: the link closed`)
    assert.equal(s.faults.length, 1)
    assert.match(String(s.faults[0]), why)
  }
})

test('a server of another project gives one line an address, which names it and both projects, however often it is dialed', async () => {
  const lines: string[] = []
  const s = new Script({ serverProject: 'other', untyped: { fault: undefined, print: printer((line) => { lines.push(line) }, ['file:']) } })
  void opened(s)
  for (let i = 0; i < 20; i++) {
    await settle()
    s.tick(1_000)
  }
  assert.ok(s.closed.length > 5, `dialed again and again: ${s.closed.length}`)
  assert.deepEqual(lines, ['a', 'b', 'c'].map((a) => `fero: the link to ${a} threw (LinkFault: fero: its server is in the project other, not ${PROJECT}); fero carried on`))
})

test('an ANSWER before the server\'s HELLO closes the link', async () => {
  const s = new Script()
  s.auto.hello = false
  s.auto.hints = false
  void opened(s, 'orders', { hosts: ['a', 'b'] })
  await settle()
  const g = s.kind('hint')[0]!
  s.deliver(g.link, frameOf(answerBytes({ ...done(g), version: null, check: s.check })))
  await settle()
  assert.equal(s.faults.length, 1)
  assert.ok(s.closed.includes(g.link))
})

test('a PING is read and dropped; a PING that does not decode closes the link', async () => {
  const { s, h, g, link } = await oneOut()
  s.deliver(link, frameOf(bytesOf((w) => putPing(w, { clock: 5, draining: true, retiring: false }))))
  await settle()
  assert.equal(s.faults.length, 0)
  const ping = bytesOf((w) => putPing(w, { clock: 5, draining: false, retiring: false }))
  ping[1] = 0x04
  s.deliver(link, frameRaw(ping))
  await closedAndResent(s, link, h)
  assert.equal(g.answered, false)
})

test('field 1 counts a link\'s asks from 0', async () => {
  const s = new Script()
  const f = await opened(s)
  await f.set([keyIn(0)], 1)
  await f.set([keyIn(1)], 1)
  await f.set([keyIn(0, 1)], 1)
  assert.deepEqual(s.got.map((g) => [g.address, g.ask.ask]), [['a', 0], ['a', 1], ['a', 2], ['b', 0], ['a', 3]])
})

test('an answer is taken only on the link its ask went out on', async () => {
  const s = new Script()
  const f = await opened(s)
  s.auto.writes = false
  const h = f.set([keyIn(1)], 1) as Handle<unknown>
  await settle()
  const g = s.last()
  assert.equal(g.address, 'b')
  s.deliver(s.linkTo('a'), frameOf(answerBytes(done(g))))
  await settle()
  assert.equal(await settled(h), false, 'an answer on another link is not the write\'s')
  assert.ok(s.closed.includes(s.linkTo('a')), 'link a had no ask 0 out: it closes')
  s.reply(g, { version: { epoch: 0, seq: 1 } })
  s.flush()
  assert.equal(await settled(h), true)
})

test('an answer an ask cannot get closes the link: end, stale-attempt, empty, a done with no version', async () => {
  for (const r of [{ code: 143 }, { code: 145 }, { code: 146 }, { code: 0 }]) {
    const { s, h, g, link } = await oneOut()
    s.deliver(link, frameOf(answerBytes({ ...done(g), version: null, ...r })))
    await closedAndResent(s, link, h)
  }
})

// ---- C4 (spec/READS.md pick 10): what a live link's `closed` and `ready` give at its end ----

/** A Node socket by its shape: `once`, `off` and `destroyed`. */
const socket = (): EventEmitter & { destroyed: boolean, shut: () => void } => {
  const e = Object.assign(new EventEmitter(), { destroyed: false, shut: () => {} })
  e.shut = () => { e.destroyed = true; e.emit('close') }
  return e
}

/** A stop with no code of its own: a DELTA whose version is past 2^53, on a row's SUB. */
const pastVersion = (s: Script, ss: ServerSub): void => {
  s.delta(ss.link, { sub: ss.sub.sub, touched: [{ slot: slot(K), at: { epoch: 64, seq: 1 } }], runs: [{ timeStep: 1, records: [change(K, 1, 1)] }] })
}

const isCode = (e: unknown, code: string): boolean => e instanceof FeroError && e.code === code && e.outcome === 'refused'

test('C4 closed is made when first read and is one promise; read first after the end, it is settled then (connect.7)', async () => {
  const { s, f } = await start()
  s.put({ [K]: { n: 1 } })
  const h = f.data[K].connect()
  await h.ready
  assert.equal(h.closed, h.closed, 'one promise')
  assert.equal(await settled(h.closed), false, 'live')
  const g = f.data[K].connect()
  await g.ready
  g.disconnect()
  assert.equal(await settled(g.closed), true, 'made after its end: resolved')
  const ss = subOf(s, PARTITION, K)
  s.end(ss.link, { sub: ss.sub.sub, code: BAD_CURSOR, where: null, earliest: null })
  await go(s)
  assert.ok(isCode(await rejection(h.closed), 'bad-cursor'), 'made before the end: rejects')
})

test('C4 an end for a reason rejects closed with its code: each END code, on the whole and on a row; a stop with no code gives ended; ready, still to come, rejects the same (connect.8)', async () => {
  for (const code of [END_CODE, BAD_CURSOR, EXPIRED, REDEPLOYED, VIEW_TOO_BIG]) {
    for (const on of ['whole', 'row'] as const) {
      const { s, f } = await start()
      s.put({ [K]: { n: 1 } })
      const h = on === 'whole' ? f.data.connect() : f.data[K].connect()
      const when = (on === 'whole' ? f.data : f.data[K]).get({ when: () => false })
      await h.ready
      const ss = on === 'whole' ? whole(s, 0) : subOf(s, PARTITION, K)
      s.end(ss.link, { sub: ss.sub.sub, code, where: null, earliest: code === EXPIRED ? [{ slot: slot(K), at: { epoch: 0, seq: 1 } }] : null })
      await go(s)
      const name = codeName(code) as string
      const e = await rejection(h.closed)
      assert.ok(isCode(e, name), `${on} ${name}: ${String(e)}`)
      assert.equal(await h.ready, h, `${on} ${name}: ready had resolved, and stays so`)
      assert.ok(isCode(await rejection(when), name), `${on} ${name}: get({ when }) is told too`)
      assert.equal(s.client.reads.live, 0, `${on} ${name}: the selection ended`)
      if (on === 'whole') assert.deepEqual(s.ends.map((x) => x.end.sub), [whole(s, 1).sub.sub], `${name}: END on the other group's SUB`)
    }
  }
  // A stop with no code: ended.
  const { s, f } = await start()
  const h = f.data[K].connect()
  await h.ready
  pastVersion(s, subOf(s, PARTITION, K))
  await go(s)
  const e = await rejection(h.closed)
  assert.ok(isCode(e, 'ended'), String(e))
  assert.match((e as FeroError).hint, /cannot read/)
  // Before its picture: ready rejects with the code, as closed does.
  const t = await start()
  t.s.auto.subs = false
  const g = t.f.data[K].connect()
  const ready = g.ready
  await settle()
  const ts = subOf(t.s, PARTITION, K)
  t.s.end(ts.link, { sub: ts.sub.sub, code: BAD_CURSOR, where: null, earliest: null })
  await go(t.s)
  assert.ok(isCode(await rejection(ready), 'bad-cursor'))
  assert.ok(isCode(await rejection(g.ready), 'bad-cursor'), 'read first after the end')
  assert.ok(isCode(await rejection(g.closed), 'bad-cursor'))
})

test('C4 an end by the app resolves closed: disconnect(), a signal, an until, close(); before the first picture, ready rejects aborted (connect.10; 7.3 item 47\'s lean)', async () => {
  for (const by of ['disconnect', 'signal', 'until', 'close'] as const) {
    for (const at of ['after', 'before'] as const) {
      const { s, f } = await start()
      s.put({ [K]: { n: 1 } })
      s.auto.subs = at === 'after'
      const ac = new AbortController()
      const sock = socket()
      const h = f.data[K].connect({ signal: ac.signal, until: sock })
      const ready = h.ready
      if (at === 'after') await ready
      else await settle()
      if (by === 'disconnect') h.disconnect()
      else if (by === 'signal') ac.abort()
      else if (by === 'until') sock.shut()
      else await f.close()
      await settle()
      const what = `${by}, ${at} the picture`
      assert.equal(await settled(h.closed), true, what)
      assert.equal(await h.closed, undefined, `${what}: closed resolves`)
      if (at === 'after') {
        assert.equal(await ready, h, what)
      } else {
        const e = await rejection(ready)
        assert.ok(isCode(e, 'aborted'), `${what}: ${String(e)}`)
        assert.match((e as FeroError).message, by === 'close' ? /close\(\)/ : by === 'disconnect' ? /disconnect\(\)/ : by === 'signal' ? /signal/ : /until/, what)
        assert.ok(isCode(await rejection(h.ready), 'aborted'), `${what}: read first after the end`)
      }
      assert.equal(s.faults.length, 0, `${what}: no line`)
    }
  }
  // On a row held here too, an end in the turn of connect() comes before the link's first step,
  // which a microtask makes: ready rejects aborted, as on a row not held, and no call comes.
  for (const withFn of [false, true]) {
    const { s, f } = await start()
    s.put({ [K]: { n: 1 } })
    await f.data[K].connect().ready
    let calls = 0
    const h = withFn ? f.data[K].connect(() => { calls++ }) : f.data[K].connect()
    h.disconnect()
    assert.ok(isCode(await rejection(h.ready), 'aborted'), `a callback: ${withFn}`)
    assert.equal(await h.closed, undefined)
    assert.equal(calls, 0)
  }
  // A signal aborted before connect() ends the link before its picture, on a row held or not.
  for (const held of [false, true]) {
    for (const withFn of [false, true]) {
      const { s, f } = await start()
      s.put({ [K]: { n: 1 } })
      if (held) await f.data[K].connect().ready
      const ac = new AbortController()
      ac.abort()
      let calls = 0
      const h = withFn ? f.data[K].connect(() => { calls++ }, { signal: ac.signal }) : f.data[K].connect({ signal: ac.signal })
      const what = `held: ${held}, a callback: ${withFn}`
      assert.ok(isCode(await rejection(h.ready), 'aborted'), what)
      assert.equal(await h.closed, undefined, what)
      await settle()
      assert.equal(calls, 0, what)
      assert.equal(s.faults.length, 0, what)
    }
  }
})

test('C4 a link that ends for a reason with closed never read prints one fault line: one a stop, however many links; none once every link read closed (connect.7)', async () => {
  for (const read of [0, 1, 2]) {
    const { s, f } = await start()
    s.put({ [K]: { n: 1 } })
    const hs = [f.data[K].connect(), f.data[K].n.connect()]
    for (const h of hs) await h.ready
    for (const h of hs.slice(0, read)) void h.closed
    const ss = subOf(s, PARTITION, K)
    s.end(ss.link, { sub: ss.sub.sub, code: BAD_CURSOR, where: null, earliest: null })
    await go(s)
    assert.equal(s.faults.length, read === 2 ? 0 : 1, `${read} of 2 read closed`)
    if (read < 2) assert.match(String(s.faults[0]), /stopped: END bad-cursor/)
    for (const h of hs) assert.ok(isCode(await rejection(h.closed), 'bad-cursor'))
  }
  // A name into an array ends a link for a reason too (lens.6), a microtask after connect()
  // returned, so closed read at once is read in time, on a row held here or not.
  for (const held of [false, true]) {
    for (const read of [false, true]) {
      const { s, f } = await start()
      s.put({ [K]: { items: [1] } })
      if (held) await f.data[K].connect().ready
      const h = f.data[K].items.length.connect()
      if (read) void h.closed
      await settle()
      assert.equal(s.faults.length, read ? 0 : 1, `held: ${held}, closed read: ${read}`)
      assert.ok(isCode(await rejection(h.closed), 'bad-path'))
      assert.ok(isCode(await rejection(h.ready), 'bad-path'))
    }
  }
})

test('C4 no rejection of ready or closed is ever unhandled, and an app that awaits one still sees it (connect.7)', async () => {
  const seen: unknown[] = []
  const take = (e: unknown): void => { seen.push(e) }
  process.on('unhandledRejection', take)
  try {
    const { s, f } = await start()
    s.put({ [K]: { n: 1 } })
    s.auto.subs = false
    // Read and never awaited: a reason's end before the picture, an app's end before it, a
    // reason's end after it, and a name into an array.
    const a = f.data[K].connect()
    const b = f.data[J].connect()
    for (const h of [a, b]) { void h.ready; void h.closed }
    await settle()
    const sa = subOf(s, PARTITION, K)
    s.end(sa.link, { sub: sa.sub.sub, code: BAD_CURSOR, where: null, earliest: null })
    b.disconnect()
    await go(s)
    s.auto.subs = true
    const c = f.data[K].n.connect()
    await c.ready
    void c.closed
    pastVersion(s, subOf(s, PARTITION, K))
    s.put({ [J]: { items: [1] } })
    const d = f.data[J].items.length.connect()
    void d.ready
    void d.closed
    await go(s)
    await new Promise((ok) => { setImmediate(ok) })
    await new Promise((ok) => { setImmediate(ok) })
    assert.deepEqual(seen, [], 'none unhandled')
    assert.ok(isCode(await rejection(a.ready), 'bad-cursor'))
    assert.ok(isCode(await rejection(a.closed), 'bad-cursor'))
    assert.ok(isCode(await rejection(b.ready), 'aborted'))
    assert.ok(isCode(await rejection(c.closed), 'ended'))
    assert.ok(isCode(await rejection(d.closed), 'bad-path'))
  } finally {
    process.off('unhandledRejection', take)
  }
})

// Last, since a switch here ends a rule RULE_OFF switched off for the file.
test('C4 after a link\'s end its value throws ended, on a row, a field and the root, and so does a read through a view of the whole taken before; a row taken from it stays the app\'s (link-ends.7)', async () => {
  const ended = (f: () => unknown, what: string): void => {
    assert.throws(f, (e: unknown) => isCode(e, 'ended') && /after/.test((e as FeroError).message), what)
  }
  for (const by of ['disconnect', 'END', 'close'] as const) {
    // A row's and a field's link, then the root's: an END ends one selection.
    {
      const { s, f } = await start()
      s.put({ [K]: { n: 1, m: { x: 2 } } })
      const [row, field] = [f.data[K].connect(), f.data[K].m.x.connect()]
      await row.ready
      await field.ready
      void row.closed
      void field.closed
      const taken = row.value
      const cursor = row.cursor
      if (by === 'disconnect') for (const h of [row, field]) h.disconnect()
      else if (by === 'close') await f.close()
      else {
        const ss = subOf(s, PARTITION, K)
        s.end(ss.link, { sub: ss.sub.sub, code: BAD_CURSOR, where: null, earliest: null })
        await go(s)
      }
      ended(() => row.value, `${by}: a row's value`)
      ended(() => field.value, `${by}: a field's value`)
      assert.deepEqual(taken, { n: 1, m: { x: 2 } }, `${by}: a row taken stays the app's`)
      assert.equal(row.cursor, cursor, `${by}: the cursor still says where it ended`)
    }
    const { s, f } = await start()
    s.put({ [K]: { n: 1, m: { x: 2 } }, [J]: { n: 3 } })
    const [root, other] = [f.data.connect(), f.data.connect()]
    await root.ready
    await other.ready
    void root.closed
    void other.closed
    const [view, live] = [root.value, other.value]
    assert.notEqual(view, live, 'each link on the root has its own view')
    const kept = view[K]
    assert.equal(inspect(view), inspect({ ...view }), 'console.log says the rows')
    if (by === 'disconnect') root.disconnect()
    else if (by === 'close') await f.close()
    else {
      const ss = whole(s, 0)
      s.end(ss.link, { sub: ss.sub.sub, code: BAD_CURSOR, where: null, earliest: null })
      await go(s)
    }
    ended(() => root.value, `${by}: the root's value`)
    ended(() => view[J], `${by}: a row read through the view taken before`)
    ended(() => Object.keys(view), `${by}: the view's keys`)
    ended(() => K in view, `${by}: a key's test`)
    ended(() => Object.getOwnPropertyDescriptor(view, K), `${by}: a row's descriptor`)
    ended(() => Object.hasOwn(view, J), `${by}: an own key's test`)
    ended(() => ({ ...view }), `${by}: a spread of the view`)
    assert.deepEqual(kept, { n: 1, m: { x: 2 } }, `${by}: a row taken from the view stays the app's`)
    if (by === 'disconnect') {
      assert.deepEqual(Object.keys(other.value).sort(), [J, K].sort(), 'another link on the root reads on')
      assert.deepEqual(live[J], { n: 3 }, 'and so does its view')
    }
    assert.equal(s.faults.length, 0)
  }
  // A link that ends before its picture: its value is ended, not not-ready.
  const { s, f } = await start()
  s.auto.subs = false
  const h = f.data[K].connect()
  await settle()
  h.disconnect()
  ended(() => h.value, 'ended before its picture')
  // A callback's value on the root is its link's view, and so is a loop's.
  const t = await start()
  t.s.put({ [K]: { n: 1 } })
  let seen: Any = null
  const cb = t.f.data.connect((v: unknown) => { seen = v })
  await cb.ready
  assert.equal(seen, cb.value, 'the callback is handed the link\'s view')
  cb.disconnect()
  ended(() => seen[K], 'the callback\'s view after its end')
  let turned: Any = null
  for await (const [v] of t.f.data.connect()) {
    turned = v
    assert.deepEqual(turned[K], { n: 1 })
    break
  }
  ended(() => turned[K], 'a loop\'s view after break')
})

test('C4 an ended link\'s cursor is where it ended, while its selection lingers and once a link takes it back (share.2; connect.9)', async () => {
  for (const on of ['row', 'root'] as const) {
    const s = new Script()
    const f: Any = await opened(s, 'orders', { hosts: ['a', 'b', 'c'], linger: { ms: 500 } } as Any)
    s.put({ [K]: { n: 1 } })
    const lens = (): Any => (on === 'row' ? f.data[K] : f.data)
    const h = lens().connect()
    await h.ready
    const cursor = h.cursor
    h.disconnect()
    s.put({ [K]: { n: 2 } })
    await go(s)
    assert.equal(h.cursor, cursor, `${on}: lingering, its selection moved on`)
    const again = lens().connect()
    await again.ready
    s.put({ [K]: { n: 3 } })
    await go(s)
    assert.notEqual(again.cursor, cursor, `${on}: the link taken back is at its selection's place`)
    assert.equal(h.cursor, cursor, `${on}: taken back, its selection moved on again`)
    again.disconnect()
  }
})

test('C4 link-ends.7 bites switched off: a value, and a view taken before, read the store after the end', async () => {
  try {
    switchOff('link-ends.7')
    const { s, f } = await start()
    s.put({ [K]: { n: 1 } })
    // A second link on each keeps the selection, so the store still holds the row.
    const [row, root, keep, keepRoot] = [f.data[K].connect(), f.data.connect(), f.data[K].connect(), f.data.connect()]
    for (const h of [row, root, keep, keepRoot]) await h.ready
    const view = root.value
    row.disconnect()
    root.disconnect()
    assert.deepEqual(row.value, { n: 1 }, 'off: the value reads the store')
    assert.deepEqual(view[K], { n: 1 }, 'off: the old view reads the store')
    assert.ok(offHits() > 0)
  } finally { switchAllOn() }
})

test('C4 the markers bite switched off: connect.7 prints a line though closed was read, .8 resolves closed at a stop, .10 leaves ready waiting', async () => {
  try {
    switchOff('connect.7')
    {
      const { s, f } = await start()
      const h = f.data[K].connect()
      await h.ready
      void h.closed
      const ss = subOf(s, PARTITION, K)
      s.end(ss.link, { sub: ss.sub.sub, code: BAD_CURSOR, where: null, earliest: null })
      await go(s)
      assert.equal(s.faults.length, 1, 'off: a line, though closed was read')
      assert.ok(offHits() > 0)
    }
    switchOff('connect.8')
    {
      const { s, f } = await start()
      const h = f.data[K].connect()
      await h.ready
      const ss = subOf(s, PARTITION, K)
      s.end(ss.link, { sub: ss.sub.sub, code: BAD_CURSOR, where: null, earliest: null })
      await go(s)
      assert.equal(await h.closed, undefined, 'off: closed resolves')
      assert.ok(offHits() > 0)
    }
    switchOff('connect.10')
    {
      const { s, f } = await start()
      s.auto.subs = false
      const h = f.data[K].connect()
      await settle()
      h.disconnect()
      assert.equal(await settled(h.ready), false, 'off: ready waits')
      assert.ok(offHits() > 0)
    }
  } finally { switchAllOn() }
})
