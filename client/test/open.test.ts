// C-open (client DESIGN 5.3): the open's steps, a server's option, the hints, a failed check, a
// check on another link, `close()` mid-write, and the world's bound names. Each marker of
// index.ts and world.ts has a test here that goes red with it switched off (gate 20).
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { SESSIONS } from '../src/opens.ts'
import { AGAIN_MS } from '../src/net.ts'
import { CONFLICT, GAP, MOVED } from '../src/codec/code.ts'
import { FeroError, streamHex } from '../src/error.ts'
import { open, useClient } from '../src/index.ts'
import { binds, install, seeded, uninstall } from '../src/world.ts'
import { readFrame, HELLO, ASK } from '../src/codec/frame.ts'
import { readHello } from '../src/codec/link.ts'
import { readAsk } from '../src/codec/ask.ts'
import { type Ack } from '../src/handle.ts'
import { versionText } from '../src/codec/version.ts'
import { Script, type Any, answer, keyIn, layout, opened, settle, settled } from './script.ts'

/** A rejection's FeroError code, or the error itself when it is not one. */
const codeOf = async (p: PromiseLike<unknown>): Promise<unknown> => {
  if (!await settled(p)) return 'waiting'
  try {
    await p
    return 'resolved'
  } catch (e) {
    return e instanceof FeroError ? e.code : e
  }
}

test('the first frame holds HELLO, the resource\'s hint, then #sessions\' hint; the open resolves when both are answered', async () => {
  const s = new Script()
  const f = await opened(s)
  assert.equal(f.name, 'orders')
  assert.equal(s.frames.length, 1, 'one frame on the seed\'s link')
  const frame = s.frames[0]!
  assert.equal(frame.address, 'a', 'the first seed')
  const ms = readFrame(frame.bytes).messages
  assert.deepEqual(ms.map((m) => m.verb), [HELLO, ASK, ASK])
  const hints = ms.slice(1).map((m) => readAsk(m.flags, m.body))
  assert.deepEqual(hints.map((h) => [h.kind, h.check?.name, h.check?.version, h.check?.incarnation]), [['hint', 'orders', 1, 0], ['hint', SESSIONS, 1, 0]])
  for (const h of hints) {
    assert.equal(h.numbers.stream, s.client.session.id, 'field 5 is the session')
    assert.deepEqual([h.numbers.number, h.numbers.floor, h.numbers.before, h.rows.length, h.path.length], [0, 0, 0, 0, 0])
    assert.ok(h.resource.every((b) => b === 0), 'field 3 is zero on a hint')
    assert.equal(h.timeLeft, s.client.span, 'field 9 is the resend span')
  }
})

test('the client\'s HELLO: its project, protocol 1, lowest 1, role 2, member zero, 16 nonce bytes (links.2)', async () => {
  const s = new Script({ project: 'p1' })
  void open('orders', { hosts: 'a' }, s.client)
  s.auto.hello = false
  s.pump()
  const h = readHello(readFrame(s.frames[0]!.bytes).messages[0]!.body)
  assert.equal(h.project, 'p1')
  assert.deepEqual([h.version, h.lowest, h.role], [1, 1, 'client'])
  assert.ok(h.member.every((b) => b === 0))
  assert.equal(h.nonce.length, 16)
})

test('the nonce is the world\'s bytes, so a seed gives the same HELLO twice', () => {
  const hello = (): Uint8Array => {
    install({ now: () => 0, fill: seeded(7n), binds: () => true })
    try {
      const s = new Script()
      s.auto.hello = false
      void open('orders', { hosts: 'a' }, s.client)
      s.pump()
      return readHello(readFrame(s.frames[0]!.bytes).messages[0]!.body).nonce
    } finally {
      uninstall()
    }
  }
  assert.deepEqual(hello(), hello())
})

test('the open waits for both hints\' answers, not the server\'s HELLO (open.2)', async () => {
  const s = new Script()
  s.auto.hints = false
  const p = open('orders', { hosts: ['a'] }, s.client)
  s.pump()
  assert.equal(await settled(p), false, 'a server reached, the layout not learned')
  s.reply(s.kind('hint')[0]!)
  s.flush()
  assert.equal(await settled(p), false, 'the resource\'s hint answered, #sessions\' not')
  s.reply(s.kind('hint')[1]!)
  s.flush()
  assert.equal(await settled(p), true)
})

test('a server\'s option on a client\'s open is refused config (open.1)', async () => {
  for (const opts of [{ server: true }, { listen: ':0' }, { methods: {} }, { dir: '/tmp/x' }, { rows: {} }, { copies: 3 }, { standbys: 0 }]) {
    const s = new Script()
    const p = open('orders', { hosts: ['a'], ...opts } as never, s.client)
    s.pump()
    const e = await p.then(() => null, (x: unknown) => x)
    assert.ok(e instanceof FeroError && e.code === 'config', JSON.stringify(opts))
    assert.match(e.message, /a server's option on a client's open/, JSON.stringify(opts))
  }
})

test('server: false, hosts and rendezvous are taken; any other key, both lists, and an empty one, are refused config', async () => {
  const s = new Script()
  const f = await opened(s, 'orders', { server: false, hosts: 'a' })
  assert.equal(f.name, 'orders')
  for (const opts of [{ hosts: 'a', rendezvous: 'x' }, { hosts: 'a', project: 'p' }, { hosts: 'a', hold: 'all' }, { hosts: [] }, { hosts: [''] }, { rendezvous: [] }, { rendezvous: [3] }]) {
    const e = await open('other', opts as never, s.client).then(() => null, (x: unknown) => x)
    assert.ok(e instanceof FeroError && e.code === 'config' && e.outcome === 'refused', JSON.stringify(opts))
  }
  const r = await open('other', { hosts: 'a', rendezvous: 'x' } as never, s.client).catch((x: FeroError) => x)
  assert.match((r as FeroError).hint, /not both/)
  assert.equal(await codeOf(open('', { hosts: 'a' }, s.client)), 'bad-name')
  assert.equal(await codeOf(open('#sessions', { hosts: 'a' }, s.client)), 'bad-name')
})

test('the reading keys: linger: { ms } and connect: { wait } in the call, each in its range, else config; left out, 1000 ms and 10 s; the first open of a name sets them (spec/READS.md pick 15; 7.3 item 46)', async () => {
  const s = new Script()
  await opened(s, 'orders', { hosts: 'a', linger: { ms: 250 }, connect: { wait: '2s' } })
  const res = s.client.resource('orders', [])
  assert.deepEqual([res.linger, res.wait], [250, 2000])
  await opened(s, 'orders', { hosts: 'a', linger: { ms: 9 } })
  assert.deepEqual([s.client.resource('orders', []).linger], [250], 'a later open keeps the first open\'s')
  await opened(s, 'items', { hosts: 'a' })
  const items = s.client.resource('items', [])
  assert.deepEqual([items.linger, items.wait], [1000, 10_000], 'the defaults')
  // A wait's range is the Duration's as given, before it is rounded up: 100.5 is 101.
  for (const [ms, wait, is] of [[0, 100, 100], [60_000, 600_000, 600_000], [undefined, '10m', 600_000], [1, '100ms', 100], [2, 100.5, 101], [3, '100.5ms', 101]] as const) {
    const t = new Script()
    await opened(t, 'x', { hosts: 'a', linger: { ms }, connect: { wait } } as never)
    const r = t.client.resource('x', [])
    assert.deepEqual([r.linger, r.wait], [ms ?? 1000, is])
  }
  for (const [opts, said] of [
    [{ linger: 5 }, /linger 5: it must be \{ ms \}/], [{ linger: { ms: 5, n: 1 } }, /linger object: it must be \{ ms \}/],
    [{ linger: { ms: -1 } }, /linger\.ms -1: it must be a whole number of milliseconds from 0 to 60000/], [{ linger: { ms: 60_001 } }, /linger\.ms 60001/],
    [{ linger: { ms: 1.5 } }, /linger\.ms 1\.5/], [{ linger: { ms: '5' } }, /linger\.ms "5"/],
    [{ connect: { wait: 99 } }, /connect\.wait 99: it must be a Duration from 100 ms to 10 minutes/], [{ connect: { wait: '11m' } }, /connect\.wait "11m"/],
    [{ connect: { wait: 600_001 } }, /connect\.wait 600001/], [{ connect: { wait: 99.5 } }, /connect\.wait 99\.5: it must be/],
    [{ connect: { wait: '99.5ms' } }, /connect\.wait "99\.5ms"/], [{ connect: { wait: 600_000.5 } }, /connect\.wait 600000\.5/],
    [{ connect: { wait: '500' } }, /connect\.wait "500"/], [{ connect: 'soon' }, /connect "soon": it must be \{ wait \}/],
  ] as const) {
    const e = await open('other', { hosts: 'a', ...opts } as never, s.client).then(() => null, (x: unknown) => x)
    assert.ok(e instanceof FeroError && e.code === 'config', JSON.stringify(opts))
    assert.match(e.message, said, JSON.stringify(opts))
  }
})

test('an open with no client is a named fault; useClient names the process\'s client', async () => {
  useClient(null)
  await assert.rejects(open('orders', { hosts: 'a' }), /no client runs in this process yet/)
  const s = new Script()
  useClient(s.client)
  try {
    const p = open('orders', { hosts: 'a' })
    s.pump()
    assert.equal((await p).name, 'orders')
  } finally {
    useClient(null)
  }
})

test('a hint whose link is lost goes to the next seed after 200 ms', async () => {
  const s = new Script()
  s.refuse.add('a')
  const p = open('orders', { hosts: ['a', 'b'] }, s.client)
  s.pump()
  assert.deepEqual(s.drains.flatMap((d) => d.dial.map((x) => x.address)), ['a'])
  s.tick(AGAIN_MS - 1)
  assert.deepEqual(s.drains.flatMap((d) => d.dial.map((x) => x.address)), ['a'])
  s.tick(1)
  assert.deepEqual(s.drains.flatMap((d) => d.dial.map((x) => x.address)), ['a', 'b'])
  assert.equal((await p).name, 'orders')
})

test('a hint with no answer on a link that stays up goes again after the resend span, as its next copy', async () => {
  const s = new Script()
  s.auto.hints = false
  const p = open('orders', { hosts: ['a', 'b'] }, s.client)
  s.pump()
  const n = s.kind('hint').length
  assert.deepEqual(s.kind('hint').map((g) => g.ask.copy), [0, 0])
  s.tick(s.client.span - 1)
  assert.equal(s.kind('hint').length, n, 'not before the span')
  s.tick(1)
  assert.deepEqual(s.kind('hint').slice(n).map((g) => [g.address, g.ask.check?.name, g.ask.copy, g.ask.timeLeft]),
    [['a', 'orders', 1, s.client.span], ['a', SESSIONS, 1, s.client.span]])
  s.auto.hints = true
  s.tick(s.client.span)
  assert.equal((await p).name, 'orders')
})

test('a check\'s answer that names a group with no member closes its link as a fault; the hint goes to the next seed', async () => {
  const s = new Script()
  const c = layout()
  c.groups[1] = { ...c.groups[1]!, members: [], leader: 255 }
  s.check = c
  const p = open('orders', { hosts: ['a', 'b'] }, s.client)
  assert.doesNotThrow(() => s.pump())
  assert.equal(s.faults.length, 1)
  assert.ok(s.closed.includes(s.linkTo('a')))
  assert.equal(await settled(p), false)
  s.check = layout()
  s.tick(AGAIN_MS)
  assert.equal((await p).name, 'orders')
})

test('a hint answered moved goes where it names, and the open resolves: no code of block 140 reaches app code', async () => {
  const s = new Script()
  s.auto.hints = false
  const p = open('orders', { hosts: ['a', 'b'] }, s.client)
  s.pump()
  const g = s.kind('hint').find((x) => x.ask.check?.name === 'orders')!
  assert.equal(g.address, 'a')
  s.reply(g, { code: MOVED, where: 'c', retryAfter: 0 })
  s.flush()
  s.pump()
  assert.equal(await settled(p), false)
  const to = s.kind('hint').filter((x) => x.ask.check?.name === 'orders').map((x) => x.address)
  assert.deepEqual(to, ['a', 'c'], 'the next copy goes to the address moved names')
  assert.equal(s.faults.length, 0)
  s.auto.hints = true
  for (const h of s.kind('hint')) if (!h.answered) s.reply(h)
  s.flush()
  s.pump()
  assert.equal((await p).name, 'orders')
})

for (const [name, code] of [['gap', GAP]] as const) {
  test(`a hint answered ${name} closes its link as a fault, and the hint goes to the next seed: the open never ends with it`, async () => {
    const s = new Script()
    s.auto.hints = false
    const p = open('orders', { hosts: ['a', 'b'] }, s.client)
    s.pump()
    const g = s.kind('hint').find((x) => x.ask.check?.name === 'orders')!
    s.reply(g, { code })
    s.flush()
    s.pump()
    assert.equal(s.faults.length, 1)
    assert.ok(s.closed.includes(g.link))
    assert.equal(await settled(p), false, 'the open has not ended')
    s.auto.hints = true
    s.tick(AGAIN_MS)
    assert.equal((await p).name, 'orders')
    assert.ok(s.kind('hint').some((x) => x.address === 'b'))
  })
}

test('a failed check answers wrong-cluster, and the open ends with it', async () => {
  const s = new Script()
  s.wrongCluster.add('orders')
  const p = open('orders', { hosts: 'a' }, s.client)
  s.pump()
  const e = await p.then(() => null, (x: unknown) => x)
  assert.ok(e instanceof FeroError)
  assert.deepEqual([e.code, e.outcome], ['wrong-cluster', 'refused'])
})

test('a check a server answers timeout keeps its code\'s hint: it left the client', async () => {
  const s = new Script()
  s.auto.hints = false
  const p = open('orders', { hosts: 'a' }, s.client)
  s.pump()
  const h = s.got.find((g) => g.ask.kind === 'hint')
  assert.ok(h !== undefined, 'the open sent its hint')
  s.reply(h, { code: 90 })
  s.flush()
  await settle()
  const e = await p.then(() => null, (x: unknown) => x)
  assert.ok(e instanceof FeroError)
  assert.equal(e.code, 'timeout')
  assert.doesNotMatch(e.hint, /never left/, 'a server answered it')
})

test('an open whose check failed is forgotten: a later open of the name starts again', async () => {
  const s = new Script()
  s.wrongCluster.add('orders')
  const p = open('orders', { hosts: 'a' }, s.client)
  s.pump()
  assert.equal(await codeOf(p), 'wrong-cluster')
  s.wrongCluster.clear()
  const q = open('orders', { hosts: 'a' }, s.client)
  s.pump()
  assert.equal(await settled(q), true)
  assert.equal((await q).name, 'orders')
})

test('a hint\'s done with no check closes its link, and the hint goes to the next seed', async () => {
  const s = new Script()
  s.auto.hints = false
  const p = open('orders', { hosts: ['a', 'b'] }, s.client)
  s.pump()
  const g = s.kind('hint')[0]!
  s.reply(g, { check: null })
  s.flush()
  assert.equal(s.faults.length, 1)
  s.auto.hints = true
  s.tick(AGAIN_MS)
  assert.deepEqual(s.kind('hint').map((x) => [x.address, x.ask.check?.name]), [['a', 'orders'], ['a', SESSIONS], ['b', 'orders'], ['b', SESSIONS]])
  assert.equal((await p).name, 'orders')
})

test('a resource\'s first ASK on a new link carries the check; later ones do not', async () => {
  const s = new Script()
  const f = await opened(s)
  await f.set([keyIn(1)], 1)
  await f.set([keyIn(1, 1)], 2)
  await f.set([keyIn(0)], 3)
  const writes = s.kind('write')
  assert.deepEqual(writes.map((g) => [g.address, g.ask.check?.name ?? null]), [['b', 'orders'], ['b', null], ['a', null]])
  assert.deepEqual(writes[0]!.ask.check, { name: 'orders', version: 1, incarnation: 1 }, 'the incarnation the hint learned')
  assert.ok(writes.every((g) => g.ask.resource.every((b) => b === 0x5e)), 'field 3 is the resource id the hint learned')
})

test('close() answers writes in flight closed: unknown once a copy left, refused before (open.6)', async () => {
  const s = new Script()
  const f = await opened(s)
  s.auto.writes = false
  s.hold.add('b')
  const out = f.set([keyIn(0)], 1)
  const unsent = f.set([keyIn(1)], 2)
  s.pump()
  assert.equal(s.kind('write').length, 1, 'the write to b waits for its link')
  assert.equal(await f.close(), true)
  assert.equal(await settled(out), true)
  const e1 = await out.then(() => null, (x: unknown) => x) as FeroError
  const e2 = await unsent.then(() => null, (x: unknown) => x) as FeroError
  assert.deepEqual([e1.code, e1.outcome], ['closed', 'unknown'])
  assert.deepEqual([e2.code, e2.outcome], ['closed', 'refused'])
  const hex = streamHex(s.client.session.id)
  assert.deepEqual([e1.attempt, e2.attempt], [`${hex}-1`, `${hex}-2`], 'each names its own attempt')
  const later = await f.set([keyIn(0)], 3).then(() => null, (x: unknown) => x) as FeroError
  assert.equal(later.code, 'closed')
  assert.equal(await f.close(), false, 'a second close')
})

test('a write close() refused before it left never leaves later', async () => {
  const s = new Script()
  const f = await opened(s)
  await opened(s, 'users')
  s.hold.add('b')
  const h = f.set([keyIn(1)], 1)
  await settle()
  await f.close()
  assert.deepEqual(await codeOf(h), 'closed')
  const n = s.got.length
  s.up(s.linkTo('b'))
  await settle()
  assert.deepEqual(s.got.slice(n).map((g) => [g.address, g.ask.kind]), [], 'no copy left after close()')
})

test('close() closes its handle alone: another handle of the name writes on (open.6)', async () => {
  const s = new Script()
  const f1 = await opened(s)
  const f2 = await opened(s)
  s.auto.writes = false
  const w = f2.set([keyIn(0)], 1)
  await settle()
  assert.equal(await f1.close(), true)
  assert.equal(await settled(w), false, 'the other handle\'s write in flight is not answered')
  assert.equal(await codeOf(f1.set([keyIn(0)], 2)), 'closed', 'the closed handle writes no more')
  const n = s.kind('write').length
  const later = f2.set([keyIn(0, 1)], 3)
  await settle()
  assert.equal(s.kind('write').length, n + 1, 'the other handle writes on')
  s.reply(s.kind('write')[0]!, { version: { epoch: 0, seq: 1 } })
  s.reply(s.last(), { version: { epoch: 0, seq: 2 } })
  s.flush()
  assert.deepEqual([await codeOf(w), await codeOf(later)], ['resolved', 'resolved'])
  assert.equal(await f1.close(), false, 'a second close of the same handle')
  assert.deepEqual(s.closed, [], 'a handle is left, so no link closes')
})

test('close() answers only its own handle\'s writes in flight; the resource ends at its last handle', async () => {
  const s = new Script()
  const f1 = await opened(s)
  const f2 = await opened(s)
  s.auto.writes = false
  const w1 = f1.set([keyIn(0)], 1)
  const w2 = f2.set([keyIn(0, 1)], 2)
  const raw = s.client.write(s.client.resource('orders', ['a']), [keyIn(0, 2)], 'update', 3, undefined) as PromiseLike<unknown>
  await settle()
  await f1.close()
  assert.deepEqual([await codeOf(w1), await settled(w2), await settled(raw)], ['closed', false, false])
  await f2.close()
  assert.deepEqual([await codeOf(w2), await codeOf(raw)], ['closed', 'closed'], 'the last handle ends the resource and every write of it')
  s.pump()
  assert.deepEqual(s.closed.sort(), [s.linkTo('a')], 'the last handle of the last resource closes the links')
})

test('once the last resource ends, the next open starts again: its hint and #sessions\' go on a new link', async () => {
  const s = new Script()
  const f = await opened(s)
  await f.close()
  s.pump()
  const n = s.kind('hint').length
  const g = await opened(s, 'users', { hosts: 'a' })
  assert.equal(g.name, 'users')
  assert.deepEqual(s.kind('hint').slice(n).map((x) => x.ask.check?.name), ['users', SESSIONS])
})

test('the links close when the last resource is closed, not before', async () => {
  const s = new Script()
  const f = await opened(s)
  const g = await opened(s, 'totals', { hosts: 'a' })
  await f.set([keyIn(1)], 1)
  await f.close()
  s.pump()
  assert.deepEqual(s.closed, [])
  await g.close()
  s.pump()
  assert.deepEqual(s.closed.sort(), [s.linkTo('a'), s.linkTo('b')].sort())
})

test('a second open of an open name resolves at once on the same resource', async () => {
  const s = new Script()
  await opened(s)
  const hints = s.kind('hint').length
  const p = open('orders', { hosts: 'a' }, s.client)
  assert.equal(await settled(p), true)
  assert.equal(s.kind('hint').length, hints)
})

test('under a world, a name the world does not bind reads as unbound (world.1)', () => {
  install({ now: () => 0, fill: seeded(1n), binds: (n) => n === 'orders' })
  try {
    assert.equal(binds('orders'), true)
    assert.equal(binds('other'), false)
  } finally {
    uninstall()
  }
  assert.equal(binds('other'), true, 'live, every name is bound')
})

test('a refused open with no other resource leaves nothing: its links close, the lease stops, and the next open, at another host, starts as the first did (2.2)', async () => {
  for (const both of [false, true]) {
    const what = both ? 'both checks refused' : 'only its own check refused'
    const s = new Script({ lease: true, sessionMs: 3_000 })
    if (both) s.wrongAt.add('a')
    else s.wrongCluster.add('orders')
    const p = open('orders', { hosts: 'a' }, s.client)
    s.pump()
    assert.equal(await codeOf(p), 'wrong-cluster')
    assert.deepEqual(s.closed.map((l) => s.address(l)), ['a'], `${what}: its link closes`)
    const n = s.got.length
    s.tick(5_000)
    assert.equal(s.got.length, n, `${what}: no lease goes on`)
    s.wrongCluster.clear()
    s.check = layout(1, 1)
    await opened(s, 'orders', { hosts: 'b' })
    assert.deepEqual(s.got.slice(n).map((g) => [g.address, g.ask.kind]), [['b', 'hint'], ['b', 'hint'], ['b', 'write']],
      `${what}: the open's hint, #sessions' and one register go to the new host`)
  }
})

test('close() of a resource\'s last handle ends nothing of another resource: its write in flight, and its set(fn) that waits to read again, go on (open.6)', async () => {
  const s = new Script()
  const f = await opened(s)
  const stock = await opened(s, 'stock')
  const [k, k2] = [keyIn(0), keyIn(1)]
  s.put({ [k]: 1 }, 'stock')
  const row = (stock.data as Any)[k]
  row.connect()
  s.pump()
  await settle()
  s.auto.writes = false
  const fn = stock.set([k], (now: unknown) => Number(now) + 1)
  await settle()
  // A conflict past what the selection holds: it waits for the row's next version.
  await answer(s, s.last(), { code: CONFLICT, current: { epoch: 0, seq: 2 } })
  const w = stock.set([k2], 7)
  await settle()
  const out = s.last()
  await f.close()
  await settle()
  assert.equal(await settled(fn), false, 'the set(fn) waits on')
  assert.equal(await settled(w), false, 'the write is still out')
  await answer(s, out, { version: { epoch: 0, seq: 1 } })
  assert.equal((await w).version, versionText(0, 1))
  s.put({ [k]: 10 }, 'stock')
  await settle()
  await answer(s, s.last(), { version: { epoch: 0, seq: 3 } })
  s.put({ [k]: 11 }, 'stock')
  await settle()
  assert.equal((await fn as Ack).version, versionText(0, 3), 'read again, and written')
})

test('once the last resource has ended or was refused, the client asks for no tick: no lease and no lookup is due (2.2)', async () => {
  const refused = new Script({ lease: true })
  refused.wrongCluster.add('orders')
  const p = open('orders', { hosts: 'a' }, refused.client)
  refused.pump()
  assert.equal(await codeOf(p), 'wrong-cluster')
  assert.equal(refused.client.due(), null)
  // A directory that lists nothing: the lookups of the open and of `#sessions` go on until it ends.
  const s = new Script({ lease: true })
  const q = open('orders', {}, s.client)
  s.pump()
  assert.equal(s.client.finding(), true)
  s.client.end()
  assert.equal(await codeOf(q), 'closed')
  assert.deepEqual([s.client.finding(), s.client.due()], [false, null])
})
