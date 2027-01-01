// C-alone (client DESIGN 2.4, "Resends and deadlines"; spec/DISK.md 2.14): servers that share a folder
// are one member, each names itself as it in a check's answer, and each knows which of them holds a
// group. So once a group's holder is lost, what was for it goes to another of them, at once to one
// whose link is up. Every step here but the named waits is at one moment of the client's clock.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { type OpenOptions } from '../src/types.ts'
import { type Opened } from '../src/index.ts'
import { AGAIN_MS } from '../src/net.ts'
import { NOT_NOW_MS } from '../src/route.ts'
import { MOVED, NO_LEADER } from '../src/codec/code.ts'
import { type CheckAnswer, NO_LEADER_HINT } from '../src/codec/answer.ts'
import { type Any, type Got, Script, answer, keyIn, layout, opened, settle } from './script.ts'

/** The check's answer of the server at `address`: it names itself alone, and as the leader of the groups it holds. */
const at = (address: string, ...holds: number[]): CheckAnswer => {
  const members = [{ peer: 9n, id: new Uint8Array(16).fill(9), address }]
  const l = layout()
  return { ...l, groups: l.groups.map((g) => ({ ...g, members, leader: holds.includes(g.number) ? 0 : NO_LEADER_HINT })) }
}

const DONE = { skipped: true }

/** A client of `orders` in a folder of three servers, of which a holds group 0 and b group 1. Writes and calls are answered by hand. */
const folder = async (opts?: OpenOptions): Promise<{ s: Script, f: Opened }> => {
  const s = new Script()
  s.checkAt.set('a', at('a', 0)).set('b', at('b', 1)).set('c', at('c'))
  const f = await opened(s, 'orders', opts)
  s.auto.writes = s.auto.calls = false
  return { s, f }
}

/** A write to the `n`th key of `group`, out at the server it went to first. */
const write = async (s: Script, f: Opened, group: number, n = 0): Promise<Got> => {
  void f.set([keyIn(group, n)], 1)
  await settle()
  return s.last()
}

/** As `folder`, the whole resource read at a; then a sent the client to b for group 1. */
const both = async (): Promise<{ s: Script, f: Opened }> => {
  const { s, f } = await folder()
  const h = (f.data as Any).connect()
  s.pump()
  await h.ready
  assert.deepEqual(s.live().map((x) => x.address), ['a', 'a'])
  await answer(s, await write(s, f, 1), { code: MOVED, where: 'b' })
  assert.equal(s.last().address, 'b')
  await answer(s, s.last(), DONE)
  return { s, f }
}

/** The server at `address` is killed: its link is lost, and a dial of it is refused. */
const kill = async (s: Script, address: string): Promise<void> => {
  s.refuse.add(address)
  s.drop(s.linkTo(address))
  s.pump()
  await settle()
}

const dials = (s: Script): string[] => s.drains.flatMap((d) => d.dial.map((x) => x.address))

test('a holder is killed: the write out there, and each ask and subscription after it, go to another server at once, and nobody dials the dead one', async () => {
  const { s, f } = await both()
  const out = await write(s, f, 0)
  assert.equal(out.address, 'a')
  const before = dials(s).length
  await kill(s, 'a')
  assert.deepEqual([s.last().ask.kind, s.last().address, s.last().ask.copy], ['write', 'b', 1])
  void ((f.data as Any)[keyIn(0)].ping(1) as Promise<unknown>).catch(() => {})
  await settle()
  assert.deepEqual([s.last().ask.kind, s.last().address], ['call', 'b'])
  s.tick(0)
  assert.deepEqual(s.live().map((x) => x.address).filter((x) => x !== 'a'), ['b', 'b'], 'each group is read at b')
  assert.equal(dials(s).length, before)
})

test('the other server names the dead one still: that is dialed once more, and the ask after it waits as after any not now', async () => {
  const { s, f } = await both()
  await write(s, f, 0)
  await kill(s, 'a')
  const before = dials(s).length
  await answer(s, s.last(), { code: MOVED, where: 'a' })
  assert.deepEqual(dials(s).slice(before), ['a'])
  const n = s.kind('write').length
  s.tick(NOT_NOW_MS - 1)
  assert.equal(s.kind('write').length, n, 'the wait bounds the round')
  s.tick(1)
  assert.deepEqual([s.kind('write').length, s.last().address], [n + 1, 'b'])
  // It knows of no holder: the next server is asked.
  await answer(s, s.last(), { code: NO_LEADER })
  s.tick(NOT_NOW_MS)
  await settle()
  assert.equal(s.last().address, 'c')
})

test('a client that asked a alone dials the next server at once, and the ones after it in turn, 200 ms apart, however many asks wait', async () => {
  const { s, f } = await folder()
  await write(s, f, 0)
  await write(s, f, 0, 1)
  s.refuse.add('b')
  const before = dials(s).length
  // The check's hint goes round the hosts beside them, from a on.
  const dialed = () => dials(s).slice(before).filter((x) => x !== 'a')
  await kill(s, 'a')
  assert.deepEqual(dialed(), ['b'])
  s.tick(AGAIN_MS - 1)
  assert.deepEqual(dialed(), ['b'])
  s.tick(1)
  await settle()
  assert.deepEqual(dialed(), ['b', 'c'])
  assert.deepEqual(s.kind('write').slice(-2).map((g) => [g.address, g.ask.copy]), [['c', 1], ['c', 1]])
})

test('no other server is known to have the resource: each whose link is up is asked its check at once, and what waits goes to one that answers (soft-directory.9)', async () => {
  const s = new Script()
  s.listed.set('#sessions', ['a']).set('orders', ['a']).set('things', ['b'])
  s.checkAt.set('a', at('a', 0, 1)).set('b', at('b'))
  const f = await opened(s, 'orders', {})
  await opened(s, 'things', {})
  s.auto.writes = s.auto.listings = false
  await write(s, f, 0)
  await kill(s, 'a')
  assert.deepEqual(s.kind('hint').filter((g) => g.ask.check?.name === 'orders').map((g) => g.address), ['a', 'b'])
  assert.deepEqual([s.last().ask.kind, s.last().address], ['write', 'b'])
  await answer(s, s.last(), DONE)
  assert.equal(s.client.open.length, 0)
})

test('a server that no other stands beside is dialed again after 200 ms, as ever', async () => {
  const { s, f } = await folder({ hosts: ['a'] })
  await write(s, f, 0)
  await kill(s, 'a')
  const before = dials(s).length
  s.tick(AGAIN_MS - 1)
  assert.equal(dials(s).length, before)
  s.refuse.clear()
  s.tick(1)
  await settle()
  assert.equal(s.last().address, 'a')
})
