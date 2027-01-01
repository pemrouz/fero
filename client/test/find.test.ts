// C-find (spec/HEAL.md 2.13, "Finding" and "The client's numbers"): a client with no `hosts`
// finds its servers through a directory; a check refused, or of another id, drops its address;
// and an open through `hosts` tries the next host on `wrong-cluster` and waits out a `retry`
// (V5-84). Each marker of find.ts and of the drops in opens.ts has a test here that goes red with
// it switched off.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { FeroError } from '../src/error.ts'
import { open } from '../src/index.ts'
import { LOOK_MOST_MS, LOOK_MS, RENDEZVOUS } from '../src/find.ts'
import { AGAIN_MS } from '../src/net.ts'
import { RETRY, WRONG_CLUSTER } from '../src/codec/code.ts'
import { Reader, Refused, Writer } from '../src/codec/num.ts'
import { putLookup, readListing } from '../src/codec/heal.ts'
import { type CheckAnswer } from '../src/codec/answer.ts'
import { golden } from './golden.ts'
import { type Any, type Got, Script, keyIn, layout, opened, settled } from './script.ts'
import { bytes, hex, refuses } from './bytes.ts'

/** The names the script's directories were asked, in order. */
const asked = (s: Script): string[] => s.lookups.map((l) => l.name)

/** The addresses the open's hints went to. */
const hinted = (s: Script, name = 'orders'): string[] => s.kind('hint').filter((g) => g.ask.check?.name === name).map((g) => g.address)

/** A layout whose every group's one member is `address`, its leader. */
const at = (address: string): CheckAnswer => {
  const l = layout()
  const members = [{ peer: 9n, id: new Uint8Array(16).fill(9), address }]
  return { ...l, groups: l.groups.map((g) => ({ ...g, members, leader: 0 })) }
}

test('LOOKUP and LISTING are wire\'s golden bytes; a listing of machines, of another kind or past its end is refused by name', () => {
  const lookup = golden('heal-link-lookup-resource')
  const w = new Writer(0)
  putLookup(w, 300, 'orders')
  assert.equal(hex(w.bytes()), hex(lookup.bytes))
  assert.deepEqual(readListing(golden('heal-link-listing-addresses').body), { number: 300, addresses: ['10.0.0.7:47101', '10.0.0.8:47101'] })
  assert.deepEqual(readListing(golden('heal-link-listing-none').body), { number: 4, addresses: [] })
  for (const [name, why] of [['bad-heal-link-listing-count-past', 'PastEnd'], ['bad-heal-link-listing-kind-0', 'BadCode'], ['heal-link-listing-machines', 'BadKind']]) {
    const g = golden(name as string)
    if (g.meaning['refused'] !== undefined) assert.equal(g.meaning['refused'], why)
    assert.throws(() => readListing(g.body), (e: unknown) => e instanceof Refused && e.why === why, name)
  }
  assert.ok(new Reader(lookup.body).varint() === 300)
})

test('a LISTING is refused by wire\'s name, in wire\'s order: a number past 2^53 last, a text\'s own fault before a count past the bytes', () => {
  const wide = 'ffffffffffffff7f'
  for (const [body, why] of [
    [`${wide}0100`, 'UnsafeNumber'], [`${wide}0900`, 'BadCode'], [`${wide}010000`, 'Trailing'], [`${wide}010161`, 'PastEnd'],
    ['01010901ff', 'NotUtf8'], ['0101098000', 'LongVarint'],
  ] as const) refuses(() => readListing(bytes(body)), why, body)
})

test('with no hosts the open asks the default rendezvous with role 3, opens at the listed address, and the directory link closes once no lookup waits', async () => {
  const s = new Script()
  s.listed.set('orders', ['b']).set('#sessions', ['c'])
  const p = open('orders', {}, s.client)
  s.pump()
  const f = await p
  assert.equal(f.name, 'orders')
  assert.deepEqual(asked(s), ['orders', '#sessions'])
  assert.ok(s.lookups.every((l) => l.address === RENDEZVOUS))
  assert.deepEqual(hinted(s), ['b'])
  assert.deepEqual(hinted(s, '#sessions'), ['c'])
  assert.ok(s.closed.includes(s.linkTo(RENDEZVOUS)), 'the directory link closed')
  assert.deepEqual(s.faults, [])
})

test('a listing that names nothing is asked again after 100 ms, then twice the last, at most 5 s, and never given up (soft-directory.10)', async () => {
  const s = new Script()
  s.listed.set('#sessions', ['a'])
  const p = open('orders', { connect: { wait: '10m' } }, s.client)
  s.pump()
  const times: number[] = [0]
  const waits = [LOOK_MS, 200, 400, 800, 1600, 3200, LOOK_MOST_MS, LOOK_MOST_MS]
  for (const wait of waits) {
    s.tick(wait - 1)
    assert.equal(asked(s).filter((n) => n === 'orders').length, times.length, `not before ${wait} ms`)
    s.tick(1)
    times.push(s.now)
    assert.equal(asked(s).filter((n) => n === 'orders').length, times.length, `again after ${wait} ms`)
  }
  assert.equal(await settled(p), false)
  s.listed.set('orders', ['b'])
  s.tick(LOOK_MOST_MS)
  assert.equal((await p).name, 'orders')
  // A listing with an address starts the wait again: a later miss waits 100 ms.
  assert.deepEqual(hinted(s), ['b'])
})

test('a directory link that fails is asked again at the next rendezvous address, after the wait', async () => {
  const s = new Script()
  s.directories.add('d1').add('d2')
  s.refuse.add('d1')
  s.listed.set('orders', ['a']).set('#sessions', ['a'])
  const p = open('orders', { rendezvous: ['d1', 'd2'] }, s.client)
  s.pump()
  assert.deepEqual(s.drains.flatMap((d) => d.dial.map((x) => x.address)), ['d1'])
  s.tick(LOOK_MS)
  assert.equal((await p).name, 'orders')
  assert.ok(s.lookups.every((l) => l.address === 'd2'))
})

test('a hosts address whose check is wrong-cluster is dropped and the next tried; once each is dropped the open ends wrong-cluster (soft-directory.8, V5-84)', async () => {
  const s = new Script()
  s.wrongAt.add('a')
  const f = await (async () => {
    const p = open('orders', { hosts: ['a', 'b'] }, s.client)
    s.pump()
    return p
  })()
  assert.equal(f.name, 'orders')
  assert.deepEqual(hinted(s), ['a', 'b'])
  const t = new Script()
  t.wrongAt.add('a').add('b')
  const q = open('orders', { hosts: ['a', 'b'] }, t.client)
  t.pump()
  const e = await q.then(() => null, (x: unknown) => x)
  assert.ok(e instanceof FeroError)
  assert.deepEqual([e.code, e.outcome], ['wrong-cluster', 'refused'])
  assert.deepEqual(hinted(t), ['a', 'b'])
})

test('a `retry` begins the round of hosts again: one that had not the table yet is asked once more (spec/DROP.md 3)', async () => {
  const s = new Script()
  s.auto.hints = false
  const p = open('orders', { hosts: ['a', 'b'] }, s.client)
  const turns = async (n: number, a: number): Promise<void> => {
    for (let i = 0; i < n && !await settled(p); i++) {
      s.pump()
      for (const g of s.kind('hint')) if (!g.answered) s.reply(g, g.address === 'a' ? { code: a } : { code: RETRY, retryAfter: 100 })
      s.flush()
      s.tick(50)
    }
  }
  await turns(20, WRONG_CLUSTER)
  assert.equal(await settled(p), false)
  await turns(40, 0)
  assert.equal(await settled(p), true, 'b alone was asked')
})

test('a listed address whose check is wrong-cluster is dropped; once each is, the name is looked up again after the wait (soft-directory.8)', async () => {
  const s = new Script()
  s.wrongAt.add('x').add('y')
  s.listed.set('orders', ['x', 'y']).set('#sessions', ['a'])
  const p = open('orders', {}, s.client)
  s.pump()
  assert.deepEqual(hinted(s), ['x', 'y'])
  assert.deepEqual(asked(s).filter((n) => n === 'orders'), ['orders'])
  s.listed.set('orders', ['b'])
  s.tick(LOOK_MS - 1)
  assert.equal(await settled(p), false)
  s.tick(1)
  assert.equal((await p).name, 'orders')
  assert.deepEqual(hinted(s), ['x', 'y', 'b'])
})

test('a check answered retry waits its retry-after, then goes to the next seed, and comes back round to it (V5-84)', async () => {
  const s = new Script()
  s.auto.hints = false
  const p = open('orders', { hosts: ['a', 'b'] }, s.client)
  s.pump()
  const [g, sessions] = s.kind('hint')
  assert.ok(g !== undefined && sessions !== undefined)
  s.reply(sessions)
  s.reply(g, { code: RETRY, retryAfter: 100 })
  s.flush()
  s.tick(99)
  assert.deepEqual(hinted(s), ['a'])
  s.tick(1)
  assert.deepEqual(hinted(s), ['a', 'b'], 'the next seed after the wait')
  const next = s.kind('hint').filter((x) => x.address === 'b' && !x.answered)[0]
  assert.ok(next !== undefined)
  s.reply(next, { code: RETRY, retryAfter: 100 })
  s.flush()
  s.auto.hints = true
  s.tick(100)
  assert.equal((await p).name, 'orders')
  assert.deepEqual(hinted(s), ['a', 'b', 'a'], 'and round to the first again')
})

test('once a check is answered its members are the seeds; once each failed the name is looked up again, and a check of another id there is dropped (soft-directory.9, .13)', async () => {
  const s = new Script()
  s.listed.set('orders', ['x']).set('#sessions', ['x'])
  const p = open('orders', {}, s.client)
  s.pump()
  const f = await p
  assert.deepEqual(asked(s), ['orders', '#sessions'])
  // The directory lists y and z now; y holds another resource of the name, z this one, and its
  // check names z alone.
  s.listed.set('orders', ['y', 'z'])
  s.otherIdAt.add('y')
  s.check = at('z')
  // The check named a, b and c; each fails in turn, as a write goes to each. No lookup goes while
  // one of them has not failed, and one goes once the last has.
  s.refuse.add('a').add('b').add('c')
  const failed = (): number => new Set(s.drains.flatMap((d) => d.dial.map((x) => x.address)).filter((x) => s.refuse.has(x))).size
  const lookups = (): number => asked(s).filter((n) => n === 'orders').length
  const w = f.set([keyIn(0)], 1)
  s.pump()
  const seen: [number, number][] = [[failed(), lookups()]]
  for (let i = 0; i < 8 && !(await settled(w)); i++) {
    s.tick(AGAIN_MS)
    seen.push([failed(), lookups()])
  }
  for (const [n, l] of seen) assert.ok(n === 3 || l === 1, `a lookup once ${n} of 3 members failed: ${JSON.stringify(seen)}`)
  assert.ok(seen.some(([n]) => n === 1) && seen.some(([n]) => n === 2), `the members failed one at a time: ${JSON.stringify(seen)}`)
  assert.deepEqual(asked(s).filter((n) => n === 'orders'), ['orders', 'orders'], 'a lookup once each member failed')
  assert.deepEqual(hinted(s), ['x', 'y', 'z'], 'y is dropped, and z checked')
  assert.ok(s.kind('write').some((g) => g.address === 'z' && g.answered), 'the write went to the member the new check named')
  assert.equal((await w).key[0], keyIn(0))
  assert.equal(s.client.resource('orders', []).id[0], 0x5e, 'the id of the first check is kept')
})

test('a client with hosts that learned one member asks its hosts again once that one fails: its live view and its writes go on there (soft-directory.9)', async () => {
  const s = new Script()
  // A server that has met no other yet names itself alone.
  s.check = at('a')
  const p = open('orders', { hosts: ['a', 'b', 'c'] }, s.client)
  s.pump()
  const f: Any = await p
  const h = f.data.connect()
  s.pump()
  await h.ready
  assert.ok(s.live().every((x) => x.address === 'a'))
  assert.deepEqual(hinted(s), ['a'])
  // The group has grown since, that server dies, and another leads.
  s.check = layout(1, 1)
  s.refuse.add('a')
  s.drop(s.linkTo('a'))
  const w = f.set([keyIn(0)], 1)
  s.pump()
  for (let i = 0; i < 20 && !(await settled(w)); i++) s.tick(AGAIN_MS)
  assert.equal((await w).key[0], keyIn(0))
  assert.deepEqual(hinted(s), ['a', 'b'], 'one hint, to the first host that takes it')
  assert.ok(s.live().filter((x) => x.address !== 'a').length >= layout().groups.length, 'each group is read elsewhere')
  assert.equal(h.value[keyIn(0)], 1)
  assert.deepEqual(s.faults, [])
})

test('a listed address whose dial fails has failed; once each listed address has, the name is looked up again after the wait (HEAL 2.13)', async () => {
  const s = new Script()
  s.refuse.add('x')
  s.listed.set('orders', ['x']).set('#sessions', ['a'])
  const p = open('orders', {}, s.client)
  s.pump()
  const lookups = (): number => asked(s).filter((n) => n === 'orders').length
  assert.equal(lookups(), 1)
  s.listed.set('orders', ['b'])
  s.tick(LOOK_MS - 1)
  assert.equal(lookups(), 1, 'not before the wait')
  s.tick(1)
  assert.equal(lookups(), 2, 'a lookup after the wait')
  for (let i = 0; i < 10 && !(await settled(p)); i++) s.tick(AGAIN_MS)
  assert.equal((await p).name, 'orders')
  assert.equal(hinted(s).at(-1), 'b')
})

test('once a member answers again, a lookup not yet sent is called off, and a listing still out changes no seed (soft-directory.9)', async () => {
  const s = new Script()
  s.listed.set('orders', ['x']).set('#sessions', ['x'])
  const f = await (async () => {
    const p = open('orders', {}, s.client)
    s.pump()
    return p
  })()
  const lookups = (): number => asked(s).filter((n) => n === 'orders').length
  // Each member fails, and the directory lists nothing: lookups go with the growing wait.
  s.listed.delete('orders')
  s.refuse.add('a').add('b').add('c')
  const w = f.set([keyIn(0)], 1)
  s.pump()
  for (let i = 0; i < 8 && lookups() < 3; i++) s.tick(AGAIN_MS)
  assert.ok(lookups() >= 3, 'lookups while every member has failed')
  // The members come back: a check is answered, the write settles, and no lookup goes again.
  s.refuse.clear()
  for (let i = 0; i < 40 && !(await settled(w)); i++) s.tick(AGAIN_MS)
  assert.equal((await w).key[0], keyIn(0))
  const after = lookups()
  for (let i = 0; i < 12; i++) s.tick(5000)
  assert.equal(lookups(), after, 'no lookup once a member answered')
  // A lookup out when a member answers: its listing, when it comes, changes no seed.
  s.auto.listings = false
  for (const m of ['a', 'b', 'c']) {
    s.refuse.add(m)
    s.drop(s.linkTo(m))
  }
  const v = f.set([keyIn(0)], 2)
  s.pump()
  for (let i = 0; i < 8 && lookups() === after; i++) s.tick(AGAIN_MS)
  assert.equal(lookups(), after + 1, 'a lookup once each failed again')
  const out = s.lookups.at(-1)
  assert.ok(out !== undefined)
  s.refuse.clear()
  for (let i = 0; i < 40 && !(await settled(v)); i++) s.tick(AGAIN_MS)
  await v
  const hints = hinted(s).length
  s.listing(out.link, out.number, ['y'])
  s.pump()
  for (let i = 0; i < 4; i++) s.tick(AGAIN_MS)
  assert.equal(hinted(s).length, hints, 'no hint to the stale listing')
  assert.ok(!s.drains.some((d) => d.dial.some((x) => x.address === 'y')), 'y never dialled')
  for (let i = 0; i < 12; i++) s.tick(5000)
  assert.equal(lookups(), after + 1, 'and no lookup after it')
})

test('an attempt\'s check of another id than the first closes its link as a fault, and the write goes on elsewhere (soft-directory.13)', async () => {
  const s = new Script()
  const p = open('orders', { hosts: ['a', 'b', 'c'] }, s.client)
  s.pump()
  const f = await p
  // The write's group 1 is led by b, whose link carries no check yet: its answer names id 0x77.
  s.otherIdAt.add('b')
  const w = f.set([keyIn(1)], 1)
  s.pump()
  for (let i = 0; i < 6 && !(await settled(w)); i++) s.tick(AGAIN_MS)
  assert.ok(s.faults.some((e) => e instanceof Error && /another resource id/.test(e.message)), 'a link fault')
  assert.equal(s.client.resource('orders', []).id[0], 0x5e)
  assert.ok(s.kind('write').some((g) => g.address !== 'b' && g.answered))
  await w
})

test('once each address a directory listed is dropped or has failed, the next lookup goes to the next rendezvous address (soft-directory.10; HEAL 2.13)', async () => {
  for (const why of ['refused', 'wrong'] as const) {
    const s = new Script()
    s.auto.listings = false
    s.directories.add('d1').add('d2')
    // d1 lists an address this client cannot use, for as long as it is asked; d2 lists a server.
    ;(why === 'refused' ? s.refuse : s.wrongAt).add('x')
    const p = open('orders', { rendezvous: ['d1', 'd2'] }, s.client)
    s.pump()
    let answered = 0
    for (let i = 0; i < 300 && !(await settled(p)); i++) {
      for (; answered < s.lookups.length; answered++) {
        const l = s.lookups[answered] as Script['lookups'][number]
        s.listing(l.link, l.number, l.address === 'd1' && l.name === 'orders' ? ['x'] : ['a'])
      }
      s.flush()
      s.pump()
      s.tick(100)
    }
    assert.ok(s.lookups.some((l) => l.address === 'd2' && l.name === 'orders'), `${why}: 30 s on, d2 was never asked: ${s.lookups.length} lookups, each at d1`)
    assert.equal((await p).name, 'orders')
  }
})

test('a check answered while a lookup is out starts the wait again too: the next empty listing is asked again after 100 ms (HEAL 2.13)', async () => {
  const s = new Script()
  s.listed.set('orders', ['x']).set('#sessions', ['x'])
  const p = open('orders', {}, s.client)
  s.pump()
  const f = await p
  const lookups = (): number => asked(s).filter((n) => n === 'orders').length
  const until = async (done: () => boolean | Promise<boolean>, what: string): Promise<void> => {
    for (let i = 0; i < 400 && !(await done()); i++) s.tick(50)
    assert.ok(await done(), what)
  }
  // Each member fails and the directory lists nothing, until the wait is long.
  s.listed.delete('orders')
  s.refuse.add('a').add('b').add('c')
  const w = f.set([keyIn(0)], 1)
  s.pump()
  await until(() => lookups() >= 6, 'lookups while every member has failed')
  // A member answers a check while a lookup is out; then the listing comes, naming nothing.
  s.auto.listings = false
  const before = lookups()
  await until(() => lookups() > before, 'a lookup left out')
  const out = s.lookups.at(-1) as Script['lookups'][number]
  s.refuse.clear()
  await until(() => settled(w), 'the write went to a member')
  s.listing(out.link, out.number, [])
  s.flush()
  s.pump()
  // Each member fails once more: a lookup goes at once, and the one after it 100 ms on.
  s.auto.listings = true
  const again = lookups()
  s.refuse.add('a').add('b').add('c')
  for (const m of ['a', 'b', 'c']) s.drop(s.linkTo(m))
  const v = f.set([keyIn(0)], 2)
  s.pump()
  await until(() => lookups() > again, 'a lookup once each member failed again')
  const at = s.now
  await until(() => lookups() > again + 1, 'a second lookup')
  assert.ok(s.now - at <= LOOK_MS, `the second lookup went ${s.now - at} ms after the first, not ${LOOK_MS}`)
  s.refuse.clear()
  await until(() => settled(v), 'the second write')
})

test('a root call goes to a server of its resource, never to one whose check was refused or that holds another resource alone (soft-directory.8)', async () => {
  for (const x of ['refused', 'apart'] as const) {
    const s = new Script()
    s.auto.calls = false
    // x's link is the first made and stays up: it refused the check of orders, or was never asked it.
    if (x === 'refused') s.wrongAt.add('x')
    else {
      const items = open('items', { hosts: ['x'] }, s.client)
      s.pump()
      await items
    }
    const p = open('orders', { hosts: x === 'refused' ? ['x', 'a'] : ['a'] }, s.client)
    s.pump()
    const f = await p
    const c = (f.data as { total: (n: number) => PromiseLike<unknown> }).total(1)
    s.pump()
    const [g] = s.kind('call')
    assert.ok(g !== undefined, `${x}: the call went out`)
    assert.equal(g.address, 'a', `${x}: the root call went to ${g.address}`)
    s.reply(g, { code: 0, result: { value: 'ok' } })
    s.flush()
    assert.equal(await c, 'ok')
  }
})

test('a directory whose link is lost with a lookup out turns the next lookup to the next address, a check answered since or not (HEAL 2.13)', async () => {
  const s = new Script()
  s.listed.set('orders', ['a']).set('#sessions', ['a'])
  s.directories.add('d1').add('d2')
  const p = open('orders', { rendezvous: ['d1', 'd2'] }, s.client)
  s.pump()
  const f = await p
  const fail = (): void => {
    s.refuse.add('a').add('b').add('c')
    for (const m of ['a', 'b', 'c']) if (s.linkTo(m) >= 0) s.drop(s.linkTo(m))
    s.pump()
  }
  const settles = async (w: PromiseLike<unknown>): Promise<void> => {
    for (let i = 0; i < 100 && !(await settled(w)); i++) s.tick(50)
    assert.ok(await settled(w), 'the write went to a member')
  }
  const all = (): Script['lookups'] => s.lookups.filter((l) => l.name === 'orders')
  const lookups = async (more: number): Promise<Script['lookups'][number]> => {
    for (let i = 0; i < 100 && all().length < more; i++) s.tick(50)
    return all()[more - 1] as Script['lookups'][number]
  }
  // Each member fails, so a lookup goes; a member answers a check while it is out.
  s.auto.listings = false
  const n = all().length
  fail()
  const w = f.set([keyIn(0)], 1)
  const out = await lookups(n + 1)
  s.refuse.clear()
  await settles(w)
  s.drop(out.link)
  fail()
  const v = f.set([keyIn(0)], 2)
  const next = await lookups(n + 2)
  assert.deepEqual([out.address, next?.address], ['d1', 'd2'], 'the directory whose link was lost is asked again')
  s.refuse.clear()
  await settles(v)
})

test('a directory that takes the dial and never answers does not hold the open: the next rendezvous address is asked (soft-directory.10)', async () => {
  const s = new Script()
  s.auto.listings = false
  // d1 is a paused process: its box takes the link, and no answer comes. d2 lists a server.
  s.directories.add('d1').add('d2')
  const p = open('orders', { rendezvous: ['d1', 'd2'] }, s.client)
  s.pump()
  let answered = 0
  for (let i = 0; i < 600 && !(await settled(p)); i++) {
    for (; answered < s.lookups.length; answered++) {
      const l = s.lookups[answered] as Script['lookups'][number]
      if (l.address === 'd2') s.listing(l.link, l.number, ['a'])
    }
    s.flush()
    s.pump()
    s.tick(100)
  }
  assert.ok(s.lookups.some((l) => l.address === 'd2'), `${s.now / 1000} s on, d2 was never asked: ${s.lookups.length} lookups, each at d1`)
  assert.equal((await p).name, 'orders')
})

test('a write whose check one server refused goes to another, and a root call passes over the one that did (soft-directory.8, spec/DROP.md 3)', async () => {
  const s = new Script()
  s.auto.calls = false
  const f = await opened(s)
  // Every link drops, and a comes back as a server of another cluster at its old address.
  s.auto.writes = false
  s.wrongAt.add('a')
  for (const m of ['a', 'b']) if (s.linkTo(m) >= 0) s.drop(s.linkTo(m))
  const w = [f.set([keyIn(0)], 1), f.set([keyIn(1)], 1)]
  s.pump()
  for (let i = 0; i < 40 && s.kind('write').some((g) => !g.answered); i++) {
    for (const g of s.kind('write')) if (!g.answered) s.reply(g, g.address === 'a' ? { code: WRONG_CLUSTER } : { code: 0, version: { epoch: 0, seq: 1 } })
    s.flush()
    s.tick(50)
  }
  await Promise.all(w)
  // a's link is the first made and stays up; b answered the check.
  const c = (f.data as unknown as { total: (n: number) => PromiseLike<unknown> }).total(1)
  s.pump()
  const [g] = s.kind('call')
  assert.equal(g?.address, 'b', `the root call went to ${g?.address}`)
  s.reply(g as Got, { code: 0, result: { value: 'ok' } })
  s.flush()
  assert.equal(await c, 'ok')
})
