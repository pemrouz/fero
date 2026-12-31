// C-open (client DESIGN 5.3): the open's steps, a server's option, the hints, a failed check, a
// check on another link, `close()` mid-write, and the world's bound names. Each marker of
// index.ts and world.ts has a test here that goes red with it switched off (gate 20).
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { SESSIONS } from '../src/opens.ts'
import { AGAIN_MS } from '../src/net.ts'
import { BAD_CURSOR, CONFLICT, GAP, MOVED, NO_LEADER } from '../src/codec/code.ts'
import { FeroError, streamHex } from '../src/error.ts'
import { type Opened, open, useClient } from '../src/index.ts'
import type { OpenOptions } from '../src/types.ts'
import { binds, install, seeded, uninstall } from '../src/world.ts'
import { readFrame, HELLO, ASK } from '../src/codec/frame.ts'
import { readHello } from '../src/codec/link.ts'
import { readAsk } from '../src/codec/ask.ts'
import { type Ack } from '../src/handle.ts'
import { versionText } from '../src/codec/version.ts'
import { Script, type Any, answer, keyIn, layout, opened, rejection, settle, settled, throwsCode } from './script.ts'
import { K, X, go, plain, whole } from './reading.ts'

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
  for (const opts of [{ hosts: 'a', rendezvous: 'x' }, { hosts: 'a', project: 'p' }, { hosts: 'a', hold: 'asked' }, { hosts: 'a', hold: true }, { hosts: [] }, { hosts: [''] }, { rendezvous: [] }, { rendezvous: [3] }]) {
    const e = await open('other', opts as never, s.client).then(() => null, (x: unknown) => x)
    assert.ok(e instanceof FeroError && e.code === 'config' && e.outcome === 'refused', JSON.stringify(opts))
  }
  const r = await open('other', { hosts: 'a', rendezvous: 'x' } as never, s.client).catch((x: FeroError) => x)
  assert.match((r as FeroError).hint, /not both/)
  assert.equal(await codeOf(open('', { hosts: 'a' }, s.client)), 'bad-name')
  assert.equal(await codeOf(open('#sessions', { hosts: 'a' }, s.client)), 'bad-name')
})

test('hold is \'all\' or a size from 1MB, 1,048,576 bytes; anything else is refused config, with the words to give it (open.3, share.3; 7.3 item 46)', async () => {
  for (const hold of ['1MB', '200MB', '1048576B', '1024KB', '1.5MB', '2TB'] as const) {
    const s = new Script()
    const f = await opened(s, 'orders', { hosts: 'a', hold })
    assert.equal(s.subs.length, 0, `${hold}: a size asks for no rows`)
    assert.equal(await f.close(), true)
  }
  const s = new Script()
  for (const hold of ['1023KB', '0.5MB', 2 ** 20, '200mb', 'MB', '-1MB', 'ALL', null, true]) {
    const e = await open('orders', { hosts: 'a', hold } as never, s.client).catch((x: unknown) => x) as FeroError
    assert.equal(e.code, 'config', String(hold))
    assert.match(e.message, /it must be 'all' or a size from 1MB/)
    assert.match(e.hint, /'200MB'/)
  }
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

// ---- C7: hold: 'all', connect.wait and a group that is down (spec/READS.md picks 18 to 20) ----

/** An open of `orders` on `s`, pumped once: it may wait. */
const opening = (s: Script, opts: OpenOptions = {}): Promise<Opened> => {
  const p = open('orders', { hosts: ['a', 'b'], linger: { ms: 0 }, ...opts }, s.client)
  p.catch(() => {})
  s.pump()
  return p
}
const code = async (p: PromiseLike<unknown>): Promise<unknown> => (await rejection(p) as FeroError).code
/** The live SUBs of `s`'s servers. */
const live = (s: Script): number => s.live().length
/** The group's `SUB` of `ss`'s whole stops for good. */
const stops = async (s: Script, g: number): Promise<void> => {
  const w = whole(s, g)
  w.ended = true
  s.end(w.link, { sub: w.sub.sub, code: BAD_CURSOR, where: null, earliest: null })
  await go(s)
}

test('C7 hold: \'all\' resolves only once every group\'s first picture is in; get() then answers from the store, and f.data.connect() shares the open\'s rows, which stay until close() (open.3)', async () => {
  const s = new Script()
  s.put({ [K]: { n: 1 } })
  s.put({ [X]: { n: 2 } })
  s.auto.subs = false
  const p = opening(s, { hold: 'all' })
  await settle()
  assert.equal(live(s), 2, 'a SUB a group, with no connect()')
  assert.equal(await settled(p), false, 'the layout alone is not the rows')
  s.answer(whole(s, 0))
  await go(s)
  assert.equal(await settled(p), false, 'one group\'s picture is not every group\'s')
  assert.equal(s.client.waits(), true, 'the open holds the process meanwhile')
  s.answer(whole(s, 1))
  await go(s)
  const f: Any = await p
  const n = s.subs.length
  assert.deepEqual(await f.data.get(), { [K]: { n: 1 }, [X]: { n: 2 } })
  assert.deepEqual(await f.data[X].n.get(), 2)
  const h = f.data.connect()
  await h.ready
  assert.deepEqual(h.value[K], { n: 1 })
  h.disconnect()
  s.tick(60_000)
  await settle()
  assert.deepEqual([s.subs.length, live(s)], [n, 2], 'no SUB of its own, and the rows stay after its end')
  s.put({ [K]: { n: 3 } })
  await settle()
  assert.deepEqual(await f.data[K].get(), { n: 3 }, 'and move with each write')
  assert.equal(s.subs.length, n)
  await f.close()
  assert.equal(s.client.reads.live, 0, 'close() ends them')
})

test('C7 where an open holds every row, an operator left of connect() is no-such-method on each of the process\'s handles; at the close of that open alone the whole lingers, and it is not-held again (line.2; pick 18)', async () => {
  const s = new Script()
  s.put({ [K]: { n: 1 } })
  const plain: Any = await opening(s, { linger: { ms: 500 } })
  throwsCode(() => plain.data.sum('n'), 'not-held')
  const all: Any = await opening(s, { hold: 'all' })
  throwsCode(() => all.data.sum('n'), 'no-such-method')
  throwsCode(() => plain.data.sum('n'), 'no-such-method')
  assert.deepEqual(await plain.data.get(), { [K]: { n: 1 } })
  await all.close()
  throwsCode(() => plain.data.sum('n'), 'not-held')
  assert.equal(await code(plain.data.get()), 'not-held', 'no one holds the whole now')
  s.pump()
  assert.equal(live(s), 2, 'it lingers')
  s.tick(500)
  assert.equal(live(s), 0)
})

test('C7 a stop of the whole an open holds: before its pictures the open rejects with the code and lets go; after, a root get() that waits, and one made then, is refused not-held, with one fault line (selection.6; pick 20)', async () => {
  {
    const s = new Script()
    s.auto.subs = false
    const p = opening(s, { hold: 'all' })
    await settle()
    await stops(s, 1)
    assert.equal(await code(p), 'bad-cursor')
    assert.deepEqual(s.faults, [], 'its rejection says so, no line')
    assert.equal(s.client.over, true, 'no handle is left, so the resource ended')
  }
  const s = new Script()
  s.put({ [K]: { n: 1 } })
  const f: Any = await opening(s, { hold: 'all' })
  // A write's answer is past the whole's place: a root get() waits for its DELTA.
  s.auto.deltas = false
  void f.set([K], { n: 2 })
  await settle()
  const g = f.data.get()
  assert.equal(await settled(g), false)
  const faults = s.faults.length
  await stops(s, 0)
  assert.equal(await code(g), 'not-held', 'the read that waited')
  assert.equal(await code(f.data.get()), 'not-held', 'and one made after')
  throwsCode(() => f.data.sum('n'), 'not-held')
  assert.equal(s.faults.length, faults + 1, 'one line says the hold stopped')
  assert.equal(live(s), 0, 'no SUB is left behind it')
  assert.deepEqual(await f.data[K].get(), { n: 2 }, 'a row is read from a server')
})

test('C7 an open that waits for its pictures is refused closed as the client ends', async () => {
  const s = new Script()
  s.auto.subs = false
  const p = opening(s, { hold: 'all' })
  await settle()
  s.client.end()
  assert.equal(await code(p), 'closed')
})

test('C7 with no server up, the open says who is missing after connect.wait, once, and resolves: writes, reads and links wait, value is not-ready, and nothing reads as empty; each goes on once a server answers (open.4)', async () => {
  const s = new Script()
  s.put({ [K]: { n: 1 } })
  s.put({ [X]: { n: 2 } })
  s.hold.add('a')
  const p = opening(s, { connect: { wait: '2s' } })
  assert.equal(s.client.due(), 2000, 'the client asks for a tick then')
  s.tick(1999)
  assert.equal(await settled(p), false)
  s.tick(1)
  assert.equal(await settled(p), true)
  assert.deepEqual(s.said, ['fero: no server of orders in the project shop answered in 2 s, so open() goes on without one, and what needs one waits for it. Missing: a, b.'])
  const f: Any = await p
  assert.equal((await opening(s)).name, 'orders', 'a later open of the name does not wait again')
  const [row, field, none, w] = [f.data[K].get(), f.data[X].n.get(), f.data.none.get(), f.data.new.set({ n: 9 })]
  const [h, part] = [f.data.connect(), f.data[K].connect()]
  const [root, when] = [f.data.get(), f.data[K].get({ when: (v: Any) => v?.n === 1 })]
  const waits = [row, field, none, w, h.ready, part.ready, root, when]
  s.tick(500)
  for (const x of waits) assert.equal(await settled(x), false)
  throwsCode(() => h.value, 'not-ready')
  throwsCode(() => part.value, 'not-ready')
  assert.equal(await code(f.data[K].get({ signal: AbortSignal.abort() })), 'aborted')
  const timed = f.data[K].get({ timeout: 100 })
  s.tick(100)
  assert.equal(await code(timed), 'aborted')
  assert.deepEqual([s.got.length, s.subs.length, s.said.length], [0, 0, 1])
  // The server comes up.
  s.hold.clear()
  s.up(s.linkTo('a'))
  s.pump()
  await settle()
  assert.deepEqual([await row, await field, await none], [{ n: 1 }, 2, undefined])
  await w
  await h.ready
  await part.ready
  assert.deepEqual(await when, { n: 1 })
  // The write was in flight as it was asked, so it may show it or not.
  assert.deepEqual({ ...(await root), new: { n: 9 } }, { [K]: { n: 1 }, [X]: { n: 2 }, new: { n: 9 } })
  assert.deepEqual(h.value[X], { n: 2 })
  s.tick(60_000)
  assert.equal(s.said.length, 1, 'said once')
})

test('C7 connect.wait says nothing once the open resolved, or was closed or refused; a server that answers only retry is missing too; with no hosts it names the directories, or what they listed', async () => {
  const s = new Script()
  const f = await opening(s, { connect: { wait: 100 } })
  s.tick(100)
  assert.deepEqual([s.said, s.client.due()], [[], null])
  await f.close()
  const t = new Script()
  t.auto.hints = false
  const p = opening(t, { connect: { wait: 100 } })
  t.client.end()
  assert.equal(await code(p), 'closed')
  t.tick(100)
  assert.deepEqual(t.said, [])
  const u = new Script()
  u.auto.hints = false
  const q = opening(u, { hosts: 'a', connect: { wait: 100 } })
  for (const g of u.kind('hint')) u.reply(g, { code: NO_LEADER, retryAfter: 1000 })
  u.flush()
  u.tick(100)
  assert.equal(await settled(q), true)
  assert.match(u.said[0] as string, /^fero: no server of orders in the project shop answered in 0\.1 s, .* Missing: a\.$/)
  const v = new Script()
  const r = opening(v, { hosts: undefined, connect: { wait: 100 } })
  v.tick(100)
  assert.equal(await settled(r), true)
  assert.match(v.said[0] as string, / in the project shop .* No address came from the directory at 127\.0\.0\.1:3376: check that its server runs, and is in that project\.$/)
  const x = new Script()
  x.listed.set('orders', ['c'])
  x.hold.add('c')
  void opening(x, { hosts: undefined, connect: { wait: 100 } })
  x.tick(100)
  assert.match(x.said[0] as string, / Missing: c\.$/)
})

test('C7 hold: \'all\' and connect.wait: with no server it resolves too, and a root get() waits for every picture; once one answered it waits for the pictures alone, however long (open.3, open.4)', async () => {
  const s = new Script()
  s.put({ [K]: { n: 1 } })
  s.auto.hints = false
  const p = opening(s, { hold: 'all', connect: { wait: 100 } })
  s.tick(100)
  assert.equal(await settled(p), true)
  const f: Any = await p
  const g = f.data.get()
  assert.equal(await settled(g), false)
  throwsCode(() => f.data.connect().value, 'not-ready')
  s.auto.hints = true
  for (const x of s.kind('hint')) s.reply(x)
  await go(s)
  assert.deepEqual(await g, { [K]: { n: 1 } })
  const t = new Script()
  t.auto.subs = false
  const q = opening(t, { hold: 'all', connect: { wait: 100 } })
  t.tick(60_000)
  assert.equal(await settled(q), false, 'a group with no picture is not a server missing')
  assert.deepEqual(t.said, [])
})

test('C7 with the resource\'s servers up and none of the session\'s, the line names the session\'s resource, and hold: \'all\' still waits for its pictures (open.3, open.4)', async () => {
  const s = new Script()
  s.put({ [K]: { n: 1 } })
  Object.assign(s.auto, { hints: false, subs: false })
  const p = opening(s, { hold: 'all', connect: { wait: 100 } })
  const asked = s.kind('hint')
  assert.deepEqual([...new Set(asked.map((g) => g.ask.check?.name))].toSorted(), [SESSIONS, 'orders'])
  for (const g of asked) if (g.ask.check?.name === 'orders') s.reply(g)
  await go(s)
  s.tick(100)
  assert.match(s.said[0] as string, /^fero: no server of #sessions in the project shop answered in 0\.1 s, /)
  assert.equal(await settled(p), false)
  for (const g of [0, 1]) s.answer(whole(s, g))
  await go(s)
  const f: Any = await p
  assert.deepEqual([await f.data.get(), s.said.length], [{ [K]: { n: 1 } }, 1])
})

test('C7 links made before the layout is known: the whole sends one SUB a group once it is, and the partition gives way to it as one made after does (open.4; selection.4)', async () => {
  const s = new Script()
  s.put({ [K]: { n: 1 } })
  s.hold.add('a')
  const p = opening(s, { hosts: 'a', connect: { wait: 100 } })
  s.tick(100)
  const f: Any = await p
  const part = f.data[K].connect()
  s.hold.clear()
  s.up(s.linkTo('a'))
  s.pump()
  // Nothing has run since the layout came.
  const h = f.data.connect()
  await go(s)
  await h.ready
  await part.ready
  assert.deepEqual([s.subs.length, live(s)], [3, 2])
  s.put({ [K]: { n: 2 } })
  await go(s)
  assert.deepEqual([plain(h.value), plain(part.value)], [{ [K]: { n: 2 } }, { n: 2 }])
})

test('C7 a server that refuses the check for good after the open went on: what waited, and what comes later, is refused with its code', async () => {
  const s = new Script({ lease: true })
  s.hold.add('a')
  const f: Any = await (async () => { const p = opening(s, { hosts: 'a', connect: { wait: 100 } }); s.tick(100); return p })()
  const h = f.data.connect()
  const log = f.data.changes()
  const waits = [f.data[K].set(1), f.data[K].get(), f.data.get(), f.data[K].set((v: Any) => v), h.ready, h.closed, log.closed]
  s.wrongCluster.add('orders')
  s.hold.clear()
  s.up(s.linkTo('a'))
  s.pump()
  for (const x of waits) assert.equal(await code(x), 'wrong-cluster')
  assert.equal(await code(f.data[K].set(2)), 'wrong-cluster')
  assert.equal(await code(f.data[K].get()), 'wrong-cluster')
  throwsCode(() => f.data.connect(), 'wrong-cluster')
  assert.equal(await f.close(), true)
  assert.deepEqual([s.client.over, s.client.waits(), s.client.due()], [true, false, null])
})

test('C7 close() on a handle whose open went on and was then refused leaves a later open of the name its writes', async () => {
  const s = new Script()
  s.hold.add('a')
  const p = opening(s, { hosts: 'a', connect: { wait: 100 } })
  s.tick(100)
  const old: Any = await p
  s.wrongCluster.add('orders')
  s.hold.clear()
  s.up(s.linkTo('a'))
  s.pump()
  assert.equal(await code(old.data[K].get()), 'wrong-cluster')
  s.wrongCluster.clear()
  const f: Any = await opening(s, { hosts: 'b' })
  s.auto.writes = false
  const w = f.data[K].set({ n: 1 })
  await settle()
  assert.equal(await old.close(), true)
  assert.equal(await settled(w), false, 'still in flight')
  s.auto.writes = true
  for (const x of s.kind('write')) s.reply(x)
  await go(s)
  await w
  assert.deepEqual(await f.data[K].get(), { n: 1 })
})

test('C7 a root get() with a group down waits for its picture, with a whole held; it never answers from the live groups alone (selection.6)', async () => {
  const s = new Script()
  const f: Any = await opening(s)
  s.put({ [K]: { n: 1 } })
  s.put({ [X]: { n: 2 } })
  assert.equal(await code(f.data.get()), 'not-held', 'with no whole held it is refused')
  s.auto.subs = false
  const h = f.data.connect()
  await settle()
  s.answer(whole(s, 0))
  await go(s)
  const all = f.data.get()
  const short = f.data.get({ timeout: '1s' })
  s.tick(1000)
  assert.equal(await code(short), 'aborted', 'its timeout ends the wait')
  assert.equal(await settled(all), false, 'group 1 is down')
  s.answer(whole(s, 1))
  await go(s)
  assert.deepEqual(await all, { [K]: { n: 1 }, [X]: { n: 2 } })
  h.disconnect()
})
