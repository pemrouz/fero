// C-find (spec/HEAL.md 2.13, "Finding" and "The client's numbers"): a client with no `hosts`
// finds its servers through a directory; a check refused, or of another id, drops its address;
// and an open through `hosts` tries the next host on `wrong-cluster` and waits out a `retry`
// (V5-84). Each marker of find.ts and of the drops in opens.ts has a test here that goes red with
// it switched off.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { FeroError } from '../src/error.ts'
import { open } from '../src/index.ts'
import { LOOK_MOST_MS, LOOK_MS, RENDEZVOUS } from '../src/find.ts'
import { AGAIN_MS } from '../src/net.ts'
import { RETRY } from '../src/codec/code.ts'
import { Reader, Refused, Writer } from '../src/codec/num.ts'
import { putLookup, readListing } from '../src/codec/heal.ts'
import { type CheckAnswer } from '../src/codec/answer.ts'
import { GOLDEN, parse } from './golden.ts'
import { Script, keyIn, layout, settled } from './script.ts'
import { hex } from './bytes.ts'

/** A golden file's message: its whole bytes, and its body past the six bytes of its head. */
const golden = (name: string): { bytes: Uint8Array, body: Uint8Array, meaning: Record<string, unknown> } => {
  const { meaning, bytes } = parse(name, readFileSync(new URL(`${name}.txt`, GOLDEN), 'utf8'))
  return { bytes, body: bytes.subarray(6), meaning }
}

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
  const p = open('orders', {}, s.client)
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

test('a check answered retry waits its retry-after and goes again to the same seed (V5-84)', async () => {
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
  s.auto.hints = true
  s.tick(1)
  assert.equal((await p).name, 'orders')
  assert.deepEqual(hinted(s), ['a', 'a'])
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
  // The check named a, b and c; each fails in turn, as a write goes to each.
  s.refuse.add('a').add('b').add('c')
  const w = f.set([keyIn(0)], 1)
  s.pump()
  for (let i = 0; i < 8 && !(await settled(w)); i++) s.tick(AGAIN_MS)
  assert.deepEqual(asked(s).filter((n) => n === 'orders'), ['orders', 'orders'], 'a lookup once each member failed')
  assert.deepEqual(hinted(s), ['x', 'y', 'z'], 'y is dropped, and z checked')
  assert.ok(s.kind('write').some((g) => g.address === 'z' && g.answered), 'the write went to the member the new check named')
  assert.equal((await w).key[0], keyIn(0))
  assert.equal(s.client.resource('orders', []).id[0], 0x5e, 'the id of the first check is kept')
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
