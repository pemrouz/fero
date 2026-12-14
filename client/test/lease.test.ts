// C7 (client DESIGN 2.7, 2.19): C-open's renew rows and C-answer's lapse rows, on the scripted
// server. The lease's register at the first open, its renews guarded by version, one out at a
// time; a renew's `conflict`, the session's lapse: a new session at once, while the old one's open
// writes go on to their own answers, `done` or `lapsed` (V5-54). `presence-rows.1` and
// `client-sessions.5`'s client half each turn a row red when switched off.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { SESSIONS } from '../src/client.ts'
import { FeroError, streamHex } from '../src/error.ts'
import { SESSION_MS, leaseKey } from '../src/lease.ts'
import { versionText } from '../src/codec/version.ts'
import { type Got, type Reply, Script, keyIn, opened, settle, settled } from './script.ts'

/** A script whose client holds its lease, with its open of `orders` answered. */
const leased = async (sessionMs = SESSION_MS): Promise<{ s: Script, f: Awaited<ReturnType<typeof opened>> }> => {
  const s = new Script({ lease: true, sessionMs })
  const f = await opened(s)
  return { s, f }
}

/** The asks to `#sessions`' lease rows, in the order sent. */
const leaseAsks = (s: Script): Got[] => {
  const id = s.idOf(SESSIONS)
  return s.got.filter((g) => g.ask.kind === 'write' && g.ask.resource.every((b, k) => b === id[k]))
}

/** A write ask's row key, value and guard's version text (null: none). */
const leaseOf = (g: Got): { key: string, value: unknown, version: string | null, stream: bigint, number: unknown } => {
  const item = g.ask.item
  if (item === null || item.kind !== 'write') throw new Error('not a write')
  const w = item.write
  const version = w.guard.kind === 'version' ? versionText(w.guard.version.epoch, w.guard.version.seq) : null
  return { key: w.change.rows[0] as string, value: w.change.value, version, stream: g.ask.numbers.stream, number: g.ask.numbers.number }
}

/** Answers `g` and lets the client take it. */
const answer = async (s: Script, g: Got, r: Reply = {}): Promise<void> => {
  s.reply(g, r)
  s.flush()
  await settle()
}

/** What a handle rejects with. */
const rejection = async (p: PromiseLike<unknown>): Promise<FeroError> => {
  assert.ok(await settled(p), 'the handle has not ended')
  try {
    await p
  } catch (e) {
    assert.ok(e instanceof FeroError, `not a FeroError: ${String(e)}`)
    return e
  }
  throw new Error('it resolved')
}

test('the register: one plain write of count 0 to the session\'s row, at the first open (2.19 picks 2, 3)', async () => {
  const { s } = await leased()
  const asks = leaseAsks(s)
  assert.equal(asks.length, 1)
  const l = leaseOf(asks[0] as Got)
  assert.deepEqual([l.key, l.value, l.version, l.stream], [leaseKey(s.client.session.id), 0, null, s.client.session.id])
  assert.equal(leaseKey(0x0123456789abcdefn), '0123456789abcdef')
  // A second open makes no second register.
  await opened(s, 'items')
  assert.equal(leaseAsks(s).length, 1)
})

test('a renew: a span after the last done, the count plus 1, guarded by that done\'s version, one out at a time (2.19 pick 4; presence-rows.1)', async () => {
  const { s } = await leased(3_000)
  s.auto.writes = false
  // The register was answered by the script's own done: its version is the guard's.
  const reg = s.got.find((g) => leaseAsks(s).includes(g)) as Got
  assert.ok(reg.answered)
  s.tick(999)
  assert.equal(leaseAsks(s).length, 1, 'no renew before a span')
  s.tick(1)
  const asks = leaseAsks(s)
  assert.equal(asks.length, 2, 'a renew a span (session.ms / 3) after the register\'s done')
  const r1 = leaseOf(asks[1] as Got)
  assert.equal(r1.value, 1)
  assert.equal(r1.key, leaseKey(s.client.session.id))
  assert.ok(r1.version !== null)
  // One out at a time: past another span with no answer, only the renew's own resend goes.
  s.tick(2_500)
  const again = leaseAsks(s).slice(2)
  assert.ok(again.every((g) => leaseOf(g).value === 1 && leaseOf(g).number === r1.number), 'a second renew went while one was out')
  // Its done: the next renew a span later names its version.
  await answer(s, leaseAsks(s).at(-1) as Got, { code: 0, version: { epoch: 0, seq: 77 } })
  const before = leaseAsks(s).length
  s.tick(1_000)
  const r2 = leaseOf(leaseAsks(s)[before] as Got)
  assert.deepEqual([r2.value, r2.version], [2, versionText(0, 77)])
})

test('a renew\'s conflict is the lapse: a new session at once, and its register (2.19 pick 5)', async () => {
  const { s } = await leased(3_000)
  s.auto.writes = false
  const old = s.client.session
  s.tick(1_000)
  const renew = leaseAsks(s).at(-1) as Got
  assert.equal(leaseOf(renew).value, 1)
  await answer(s, renew, { code: 50, current: { epoch: 0, seq: 9 } })
  s.pump()
  assert.notEqual(s.client.session, old)
  assert.notEqual(s.client.session.id, old.id)
  const reg = leaseOf(leaseAsks(s).at(-1) as Got)
  assert.deepEqual([reg.key, reg.value, reg.version, reg.stream], [leaseKey(s.client.session.id), 0, null, s.client.session.id])
})

test('at a lapse no open write is told anything: each goes again in its old session and ends at its own answer (V5-54; client-sessions.5)', async () => {
  const { s, f } = await leased(3_000)
  s.auto.writes = false
  const old = s.client.session.id
  const a = f.set([keyIn(0)], 1)
  const b = f.set([keyIn(1)], 2)
  s.pump()
  const [ga, gb] = s.got.filter((g) => g.ask.kind === 'write' && !leaseAsks(s).includes(g)) as [Got, Got]
  s.tick(1_000)
  await answer(s, leaseAsks(s).at(-1) as Got, { code: 50, current: { epoch: 0, seq: 9 } })
  s.pump()
  assert.notEqual(s.client.session.id, old)
  assert.equal(await settled(a), false, 'a write of the old session ended at the lapse')
  assert.equal(await settled(b), false, 'a write of the old session ended at the lapse')
  // Its copy goes again with the old stream and its number.
  const from = s.got.length
  s.tick(2_100)
  const copies = s.got.slice(from).filter((g) => g.ask.kind === 'write' && !leaseAsks(s).includes(g))
  assert.ok(copies.length >= 2, 'the old session\'s writes did not go again')
  for (const g of copies) assert.equal(g.ask.numbers.stream, old)
  const ca = copies.findLast((g) => g.ask.callId === ga.ask.callId) as Got
  const cb = copies.findLast((g) => g.ask.callId === gb.ask.callId) as Got
  assert.deepEqual([ca.ask.numbers.number, cb.ask.numbers.number], [ga.ask.numbers.number, gb.ask.numbers.number])
  // One landed: done. The other never will: `lapsed`, final, outcome refused, with its hint.
  await answer(s, ca, { code: 0, version: { epoch: 0, seq: 3 } })
  await answer(s, cb, { code: 60 })
  assert.equal(((await a) as { version: string }).version, versionText(0, 3))
  const e = await rejection(b)
  assert.deepEqual([e.code, e.outcome], ['lapsed', 'refused'])
  assert.match(e.hint, /lapsed before a server took it/)
  assert.equal(e.attempt, `${streamHex(old)}-${gb.ask.callId}`)
  // A write made after the lapse rides the new session.
  f.set([keyIn(0, 1)], 3)
  s.pump()
  const fresh = s.got.at(-1) as Got
  assert.equal(fresh.ask.numbers.stream, s.client.session.id)
})

test('a conflict on an app\'s write, or on the register, is no lapse (2.19 pick 6)', async () => {
  const s = new Script({ lease: true, sessionMs: 3_000 })
  s.auto.writes = false
  const f = await opened(s)
  s.pump()
  const id = s.client.session.id
  // The register refused `conflict`: no lapse, and the lease renews no more (`failed`).
  await answer(s, leaseAsks(s)[0] as Got, { code: 50, current: { epoch: 0, seq: 2 } })
  assert.equal(s.client.session.id, id)
  s.tick(5_000)
  assert.equal(leaseAsks(s).length, 1)
  const w = f.set([keyIn(0)], 1, { if: { version: versionText(0, 1) } })
  s.pump()
  await answer(s, s.got.at(-1) as Got, { code: 50, current: { epoch: 0, seq: 2 } })
  assert.equal((await rejection(w)).code, 'conflict')
  assert.equal(s.client.session.id, id)
})

test('no renew once the last resource is destroyed: the lease stops with #sessions (2.19 pick 9)', async () => {
  const { s, f } = await leased(3_000)
  f.destroy()
  s.pump()
  const n = leaseAsks(s).length
  s.tick(5_000)
  assert.equal(leaseAsks(s).length, n)
})

test('the lease is off on the line and when asked (2.19 picks 8, 13): no write to #sessions', async () => {
  const s = new Script({ lease: false })
  await opened(s)
  s.tick(5_000)
  assert.equal(leaseAsks(s).length, 0)
})
