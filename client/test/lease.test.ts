// C7 (client DESIGN 2.7, 2.19): C-open's renew rows and C-answer's lapse rows, on the scripted
// server. The lease's register at the first open, its renews guarded by version, one out at a
// time; a renew's `conflict`, the session's lapse: a new session at once, while the old one's open
// writes go on to their own answers, `done` or `lapsed` (V5-54). `presence-rows.1` and
// `client-sessions.5`'s client half each turn a row red when switched off.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { Client } from '../src/client.ts'
import { SESSIONS } from '../src/opens.ts'
import { streamHex } from '../src/error.ts'
import { SESSION_MS, leaseKey } from '../src/lease.ts'
import { versionText } from '../src/codec/version.ts'
import { answer, fails, keyIn, MEMBERS, opened, Script, settle, settled, type Got } from './script.ts'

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

test('the register: one plain write of count 0 to the session\'s row, at the first open', async () => {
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
  // Its done, more than a span after it was made: the next renew at once, naming its version.
  await answer(s, leaseAsks(s).at(-1) as Got, { code: 0, version: { epoch: 0, seq: 77 } })
  const before = leaseAsks(s).length
  s.tick(1)
  const r2 = leaseOf(leaseAsks(s)[before] as Got)
  assert.deepEqual([r2.value, r2.version], [2, versionText(0, 77)])
  // And so on: its done at once, the next a span after it, never sooner.
  await answer(s, leaseAsks(s).at(-1) as Got, { code: 0, version: { epoch: 0, seq: 78 } })
  for (let k = 0; k < 9; k++) s.tick(100)
  assert.equal(leaseAsks(s).length, before + 1, 'a renew before its span')
  s.tick(100)
  assert.deepEqual([leaseAsks(s).length, leaseOf(leaseAsks(s).at(-1) as Got).value], [before + 2, 3])
  assert.equal(s.client.leaseWrites, 4)
})

test('a renew\'s conflict is the lapse: a new session at once, its register alone, and its own count from 0', async () => {
  const { s } = await leased(3_000)
  s.auto.writes = false
  const old = s.client.session
  // Two renews done, so the old session's count is 2.
  for (const seq of [5, 6]) {
    s.tick(1_000)
    await answer(s, leaseAsks(s).at(-1) as Got, { code: 0, version: { epoch: 0, seq } })
  }
  s.tick(1_000)
  const renew = leaseAsks(s).at(-1) as Got
  assert.equal(leaseOf(renew).value, 3)
  const n = leaseAsks(s).length
  await answer(s, renew, { code: 50, current: { epoch: 0, seq: 9 } })
  s.pump()
  assert.notEqual(s.client.session, old)
  assert.notEqual(s.client.session.id, old.id)
  assert.equal(leaseAsks(s).length, n + 1, 'the lapse writes one lease write: the new session\'s register')
  const reg = leaseOf(leaseAsks(s).at(-1) as Got)
  assert.deepEqual([reg.key, reg.value, reg.version, reg.stream], [leaseKey(s.client.session.id), 0, null, s.client.session.id])
  // The new session's renews count from its register.
  await answer(s, leaseAsks(s).at(-1) as Got, { code: 0, version: { epoch: 0, seq: 10 } })
  s.tick(1_000)
  const r = leaseOf(leaseAsks(s).at(-1) as Got)
  assert.deepEqual([r.key, r.value, r.version], [leaseKey(s.client.session.id), 1, versionText(0, 10)])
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
  const ids = s.client.streamIds
  await answer(s, leaseAsks(s).at(-1) as Got, { code: 50, current: { epoch: 0, seq: 9 } })
  s.pump()
  assert.notEqual(s.client.session.id, old)
  assert.equal(s.client.streamIds, ids + 1, 'the old session is held while its writes are open')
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
  const e = await fails(b)
  assert.deepEqual([e.code, e.outcome], ['lapsed', 'refused'])
  assert.match(e.hint, /lapsed before a server took it/)
  assert.equal(e.attempt, `${streamHex(old)}-${gb.ask.callId}`)
  // Its last write ended: the old session is let go.
  s.turn()
  assert.equal(s.client.streamIds, ids)
  // A write made after the lapse rides the new session.
  f.set([keyIn(0, 1)], 3)
  s.pump()
  const fresh = s.got.at(-1) as Got
  assert.equal(fresh.ask.numbers.stream, s.client.session.id)
})

test('a conflict on an app\'s write is no lapse', async () => {
  const { s, f } = await leased(3_000)
  s.auto.writes = false
  const id = s.client.session.id
  const w = f.set([keyIn(0)], 1, { if: { version: versionText(0, 1) } })
  s.pump()
  await answer(s, s.got.at(-1) as Got, { code: 50, current: { epoch: 0, seq: 2 } })
  assert.equal((await fails(w)).code, 'conflict')
  assert.equal(s.client.session.id, id)
  assert.equal(leaseAsks(s).length, 1)
})

test('a register ended with no done is followed, a span later, by a new session\'s register', async () => {
  const s = new Script({ lease: true, sessionMs: 3_000 })
  s.auto.writes = false
  await opened(s)
  s.pump()
  const id = s.client.session.id
  // `busy` (75), a not-now code, ends a write; so would `timeout` or `wrong-cluster`.
  await answer(s, leaseAsks(s)[0] as Got, { code: 75 })
  assert.equal(s.client.session.id, id, 'no new session before the span')
  s.tick(999)
  assert.equal(leaseAsks(s).length, 1)
  s.tick(1)
  assert.notEqual(s.client.session.id, id)
  const reg = leaseOf(leaseAsks(s).at(-1) as Got)
  assert.deepEqual([leaseAsks(s).length, reg.key, reg.value, reg.version, reg.stream], [2, leaseKey(s.client.session.id), 0, null, s.client.session.id])
  assert.equal(s.client.leaseWrites, 2)
})

test('a renew ended by a not-now code goes on a span later, the count plus 1, with the same guard', async () => {
  const { s } = await leased(3_000)
  s.auto.writes = false
  const id = s.client.session.id
  s.tick(1_000)
  const r1 = leaseOf(leaseAsks(s).at(-1) as Got)
  await answer(s, leaseAsks(s).at(-1) as Got, { code: 75 })
  s.tick(999)
  assert.equal(leaseAsks(s).length, 2, 'no renew before the span')
  s.tick(1)
  const r2 = leaseOf(leaseAsks(s).at(-1) as Got)
  assert.deepEqual([leaseAsks(s).length, r2.value, r2.version, r2.stream], [3, 2, r1.version, id])
  // Its done: the lease goes on as before.
  await answer(s, leaseAsks(s).at(-1) as Got, { code: 0, version: { epoch: 0, seq: 40 } })
  s.tick(1_000)
  assert.deepEqual([leaseOf(leaseAsks(s).at(-1) as Got).value, leaseOf(leaseAsks(s).at(-1) as Got).version], [3, versionText(0, 40)])
  assert.equal(s.client.session.id, id)
})

test('a renew whose `done` was longer than a span on its way is followed by the next at once (2.7)', async () => {
  // Through an outage: the old leader logged the renew at the time it came, and the next leader
  // committed it 13 s later, when its lease had ended.
  const { s } = await leased(3_000)
  s.auto.writes = false
  s.tick(1_000)
  for (const [late, more] of [[1_000, 0], [1_001, 1]] as const) {
    const n = leaseAsks(s).length, renew = leaseAsks(s).at(-1) as Got, { value } = leaseOf(renew)
    s.tick(late)
    const seq = 20 + n
    await answer(s, leaseAsks(s).at(-1) as Got, { code: 0, version: { epoch: 0, seq } })
    const sent = leaseAsks(s).length
    s.tick(1)
    assert.equal(leaseAsks(s).length - sent, more, `a renew ${late} ms on its way`)
    if (more === 0) s.tick(999)
    const next = leaseOf(leaseAsks(s).at(-1) as Got)
    assert.deepEqual([next.value, next.version], [value as number + 1, versionText(0, seq)])
  }
})

test('a renew never sent for 10 s, with no server there, goes again at once (2.7)', async () => {
  const { s } = await leased(3_000)
  const id = s.client.session.id, writes = s.client.leaseWrites
  for (const address of MEMBERS) {
    s.refuse.add(address)
    if (s.linkTo(address) >= 0) s.drop(s.linkTo(address))
  }
  s.tick(1_000)
  assert.equal(s.client.leaseWrites, writes + 1)
  for (let ms = 0; ms < 9_900; ms += 100) s.tick(100)
  assert.equal(s.client.leaseWrites, writes + 1)
  s.tick(101)
  await settle()
  s.tick(1)
  assert.equal(s.client.leaseWrites, writes + 2, 'the next renew waited')
  assert.equal(s.client.session.id, id)
})

test('an attempt told `lapsed` is news of the lapse: a new session at once, once, and a renew out then says nothing of it (2.7)', async () => {
  const { s, f } = await leased(3_000)
  s.auto.writes = false
  const old = s.client.session.id
  // 1 ms after the register, so they go again after its renew, whatever span was drawn.
  s.tick(1)
  const a = f.set([keyIn(0)], 1), b = f.set([keyIn(1)], 2)
  s.pump()
  const [ga, gb] = s.got.filter((g) => g.ask.kind === 'write' && !leaseAsks(s).includes(g)) as [Got, Got]
  s.tick(999)
  const renew = leaseAsks(s).at(-1) as Got, n = leaseAsks(s).length
  await answer(s, ga, { code: 60 })
  s.pump()
  assert.equal((await fails(a)).code, 'lapsed')
  const id = s.client.session.id
  assert.notEqual(id, old, 'the client waited for its next renew')
  const reg = leaseOf(leaseAsks(s).at(-1) as Got)
  assert.deepEqual([leaseAsks(s).length, reg.key, reg.value, reg.version], [n + 1, leaseKey(id), 0, null])
  // The next write rides the new session.
  f.set([keyIn(0, 1)], 3)
  s.pump()
  assert.equal((s.got.at(-1) as Got).ask.numbers.stream, id)
  // More news of the old session's end changes nothing.
  await answer(s, gb, { code: 60 })
  assert.equal((await fails(b)).code, 'lapsed')
  await answer(s, renew, { code: 50, current: { epoch: 0, seq: 9 } })
  s.pump()
  assert.deepEqual([s.client.session.id, leaseAsks(s).length], [id, n + 1])
  // The new session's lease goes on.
  await answer(s, leaseAsks(s).at(-1) as Got, { code: 0, version: { epoch: 0, seq: 10 } })
  s.tick(1_000)
  const next = leaseOf(leaseAsks(s).at(-1) as Got)
  assert.deepEqual([next.key, next.value, next.version], [leaseKey(id), 1, versionText(0, 10)])
})

test('a renew answered unknown, gap or retry goes again as the same attempt, and its later done counts', async () => {
  const { s } = await leased(3_000)
  s.auto.writes = false
  s.tick(1_000)
  const first = leaseAsks(s).at(-1) as Got
  for (const code of [91, 144, 142]) {
    const n = leaseAsks(s).length
    await answer(s, leaseAsks(s).at(-1) as Got, { code })
    s.tick(2_000)
    const again = leaseAsks(s).slice(n)
    assert.ok(again.length >= 1, `no copy again after code ${code}`)
    for (const g of again) assert.deepEqual([g.ask.callId, leaseOf(g).value, leaseOf(g).number], [first.ask.callId, 1, leaseOf(first).number])
  }
  await answer(s, leaseAsks(s).at(-1) as Got, { code: 0, version: { epoch: 0, seq: 50 } })
  const n = leaseAsks(s).length
  s.tick(1_000)
  assert.deepEqual([leaseAsks(s).length, leaseOf(leaseAsks(s).at(-1) as Got).value, leaseOf(leaseAsks(s).at(-1) as Got).version], [n + 1, 2, versionText(0, 50)])
})

test('a close stops the lease and ends a renew out; the next first open registers a new session', async () => {
  const { s, f } = await leased(3_000)
  s.auto.writes = false
  const id = s.client.session.id
  s.tick(1_000)
  const renew = leaseAsks(s).at(-1) as Got
  assert.equal(leaseOf(renew).value, 1)
  f.close()
  s.pump()
  const n = leaseAsks(s).length
  // No renew and no copy of the one out: it ended `closed` with the links.
  s.tick(20_000)
  assert.equal(leaseAsks(s).length, n)
  const drains = s.drains.length
  s.tick(1_000)
  assert.equal(s.drains.length, drains, 'a tick after the close asks for a drain: something still waits')
  s.auto.writes = true
  await opened(s, 'items')
  s.pump()
  const after = leaseAsks(s).slice(n)
  assert.equal(after.length, 1, 'only the new register goes')
  const reg = leaseOf(after[0] as Got)
  assert.notEqual(s.client.session.id, id, 'a session registered once is registered again')
  assert.deepEqual([reg.key, reg.value, reg.version, reg.stream], [leaseKey(s.client.session.id), 0, null, s.client.session.id])
})

test('the last close ends the session: one copy of a remove of its lease row, then the links close, and no answer is waited for (2.7, "A clean end")', async () => {
  const { s, f } = await leased(3_000)
  const items = await opened(s, 'items')
  const row = leaseKey(s.client.session.id)
  const n = leaseAsks(s).length
  await f.close()
  s.pump()
  assert.equal(leaseAsks(s).length, n, 'not while another resource is open')
  s.auto.writes = false
  void items.set([keyIn(0)], 1).then(() => {}, () => {})
  await settle()
  const sent = s.got.length
  await items.close()
  s.pump()
  const bye = s.got.slice(sent)
  assert.deepEqual(bye.map((g) => [leaseOf(g).key, g.ask.item?.kind === 'write' && g.ask.item.write.change.type, leaseOf(g).version, leaseOf(g).number]), [[row, 'remove', null, 2]])
  assert.ok(s.closed.includes((bye[0] as Got).link), 'its link closes behind it')
  s.tick(20_000)
  assert.equal(s.got.length, sent + 1, 'it goes once')
})

test('the last close sends nothing for a session with no done register, or whose link is not up, and dials nothing', async () => {
  for (const registered of [false, true]) {
    const s = new Script({ lease: true, sessionMs: 3_000 })
    s.auto.writes = registered
    const f = await opened(s)
    s.pump()
    if (registered) for (const g of new Set(s.got.map((x) => x.link))) s.drop(g)
    const [n, dials] = [s.got.length, s.drains.flatMap((d) => d.dial).length]
    await f.close()
    s.pump()
    assert.deepEqual([s.got.length, s.drains.flatMap((d) => d.dial).length], [n, dials], String(registered))
  }
})

test('session.ms is a whole number of at least 3', () => {
  for (const sessionMs of [0, 2, 2.5, Number.NaN, -3]) assert.throws(() => new Script({ lease: true, sessionMs }), RangeError)
  assert.doesNotThrow(() => new Script({ lease: true, sessionMs: 3 }))
})

test('session.ms is no option of the client (V5-61): the type refuses it and the running code ignores it', () => {
  // A span the lease refuses (below 3) is not read: the client is made, and its lease is API 9's.
  assert.doesNotThrow(() => {
    // @ts-expect-error the options have no `sessionMs`
    const c = new Client({ project: 'shop', wake: () => {}, now: 0, lease: true, sessionMs: 2 })
    c.resource('orders', ['a'])
  })
})

test('a client with no span of its own renews at a third of 10,000 ms, and a `sessionMs` given in JavaScript changes nothing (V5-61)', async () => {
  // The plain client (no subclass span): the page's 10,000 ms, so its renew beat is 3,333 ms.
  for (const untyped of [undefined, { sessionMs: 2 }, { sessionMs: 90_000 }]) {
    const s = new Script({ lease: true, untyped })
    await opened(s)
    s.auto.writes = true
    assert.equal(s.client.leaseWrites, 1, 'the register')
    s.tick(3_332)
    assert.equal(leaseAsks(s).length, 1, 'no renew before a third of 10,000 ms')
    s.tick(1)
    assert.equal(leaseAsks(s).length, 2, 'a renew at a third of 10,000 ms')
  }
})

test('the lease is off on the line and when asked: no write to #sessions', async () => {
  const s = new Script({ lease: false })
  await opened(s)
  s.tick(5_000)
  assert.equal(leaseAsks(s).length, 0)
})

test('waits(): an idle client with a lease renew in flight holds nothing (SHELL 2.12)', async () => {
  const s = new Script({ lease: true, sessionMs: 3_000 })
  assert.equal(s.client.waits(), false, 'no resource, no wait')
  const f = await opened(s)
  assert.equal(s.client.waits(), false, 'open and registered: idle')
  s.auto.writes = false
  s.tick(1_000)
  const renew = leaseAsks(s).at(-1) as Got
  assert.equal(leaseAsks(s).length, 2, 'a renew went')
  assert.equal(renew.answered, false, 'and is in flight')
  assert.equal(s.client.waits(), false, 'an idle client with a renew in flight holds nothing')
  void f
})
