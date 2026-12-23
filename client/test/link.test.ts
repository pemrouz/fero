// C-link (client DESIGN 5.3): one frame a link a turn (CL1), a bad checksum or decode, the
// messages a client is never sent, HELLO, PING, and an answer taken only on its own link.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { Writer } from '../src/codec/num.ts'
import { CAP, HEAD, readFrame } from '../src/codec/frame.ts'
import { putHello, putPing } from '../src/codec/link.ts'
import { putAsk } from '../src/codec/ask.ts'
import { putEnd } from '../src/codec/flow.ts'
import { type Answer } from '../src/codec/answer.ts'
import { type Handle } from '../src/handle.ts'
import { type Got, PROJECT, Script, answerBytes, frameOf, frameRaw, keyIn, opened, settle, settled } from './script.ts'

/** The lens as app code holds it, untyped. */
type Any = any // eslint-disable-line @typescript-eslint/no-explicit-any

/** A message's bytes, from its writer. */
const bytesOf = (put: (w: Writer) => void): Uint8Array => {
  const w = new Writer(64)
  put(w)
  return w.copy()
}

/** A done answer to `g`, as the script would put it. */
const done = (g: Got, seq = 1): Answer => ({
  ask: g.ask.ask, stage: 0, code: 0, version: { epoch: 0, seq }, skipped: false, retryAfter: null, where: null,
  current: null, reason: null, result: null, methods: 0, check: null,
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
    bytesOf((w) => putHello(w, { project: PROJECT, version: 1, lowest: 1, role: 'member', member: new Uint8Array(16).fill(9), nonce: new Uint8Array(16) })),
  ]
  for (const m of msgs) {
    const { s, h, link } = await oneOut()
    s.deliver(link, frameOf(m))
    await closedAndResent(s, link, h)
  }
})

test('the server\'s HELLO must name the client\'s project and role 1, else the link closes', async () => {
  for (const [project, role, why] of [['other', 'member', /a HELLO of the project other/], [PROJECT, 'client', /a HELLO of a client/]] as const) {
    const s = new Script({ serverProject: project })
    // No hint is answered, so the one fault is the HELLO's, not an answer before it.
    s.auto.hints = false
    if (role === 'client') {
      s.auto.hello = false
      void opened(s)
      await settle()
      const link = s.linkTo('a')
      s.bytes(link, bytesOf((w) => putHello(w, { project: PROJECT, version: 1, lowest: 1, role: 'client', member: new Uint8Array(16), nonce: new Uint8Array(16) })))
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
