// C-alone (client DESIGN 2.4, "Resends and deadlines"; spec/DISK.md 2.14): servers that share a folder
// are one member, a check's answer names each that lives and the one that holds each group. So once a group's holder is lost, what was for it goes to the last other one that answered a
// check; and once that one is lost, the rest are asked. Every step here but the named waits is at one
// moment of the client's clock.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { type OpenOptions } from '../src/types.ts'
import { type Opened } from '../src/index.ts'
import { AGAIN_MS } from '../src/net.ts'
import { NOT_NOW_MS } from '../src/route.ts'
import { MOVED } from '../src/codec/code.ts'
import { type CheckAnswer, NO_LEADER_HINT } from '../src/codec/answer.ts'
import { type Any, type Got, Script, answer, codeOf, keyIn, layout, nowhere, opened, settle, settled } from './script.ts'

/** A check's answer of a server of a folder: each server of `live`, as one member, and who holds each group. */
const names = (live: readonly string[], ...holders: string[]): CheckAnswer => {
  const members = live.map((address) => ({ peer: 9n, id: new Uint8Array(16).fill(9), address }))
  const l = layout()
  return { ...l, groups: l.groups.map((g, k) => ({ ...g, members, leader: live.includes(holders[k] ?? '') ? live.indexOf(holders[k] as string) : NO_LEADER_HINT })) }
}

const DONE = { skipped: true }

/** A client of `orders` in a folder of the servers `live`, of which a holds group 0 and b, if it lives, group 1. Writes and calls are answered by hand. */
const folder = async (opts?: OpenOptions, live = ['a', 'b', 'c']): Promise<{ s: Script, f: Opened }> => {
  const s = new Script()
  for (const server of live) s.checkAt.set(server, names(live, 'a', live[1] ?? 'a'))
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

/** As `folder`, the whole resource read at a, and group 1 written once, at b, as a named it. */
const both = async (): Promise<{ s: Script, f: Opened }> => {
  const { s, f } = await folder()
  const h = (f.data as Any).connect()
  s.pump()
  await h.ready
  assert.deepEqual(s.live().map((x) => x.address), ['a', 'a'])
  await answer(s, await write(s, f, 1), DONE)
  assert.equal(s.last().address, 'b')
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
})

test('asks of two groups sent to the dead one end no wait of each other', async () => {
  const { s, f } = await both()
  await write(s, f, 0)
  await kill(s, 'a')
  const x = s.last()
  const y = await write(s, f, 1, 1)
  await answer(s, x, { code: MOVED, where: 'a' })
  s.tick(NOT_NOW_MS / 2)
  await answer(s, y, { code: MOVED, where: 'a' })
  const n = s.kind('write').length
  const after = (ms: number): number => {
    s.tick(ms)
    return s.kind('write').length - n
  }
  assert.deepEqual([after(NOT_NOW_MS / 2 - 1), after(1), after(NOT_NOW_MS / 2 - 1), after(1)], [0, 1, 1, 2])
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
  s.checkAt.set('a', names(['a'], 'a', 'a')).set('b', names(['a', 'b'], 'a', 'a'))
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

test('a host that refuses the check, or has the name and not the resource yet, is no other server of it: what waits goes on at the first one once that is back (soft-directory.8)', async () => {
  for (const other of ['refuses', 'waits']) {
    const { s, f } = await folder({ hosts: ['a', 'd'] }, ['a'])
    if (other === 'refuses') s.wrongAt.add('d')
    else s.earlyAt.add('d')
    const h = (f.data as Any).connect()
    s.pump()
    await h.ready
    const w = f.set([keyIn(0)], 1)
    await settle()
    await kill(s, 'a')
    for (let k = 0; k < 10; k++) s.tick(AGAIN_MS)
    assert.deepEqual(s.kind('write').filter((g) => g.address !== 'a'), [], other)
    s.refuse.clear()
    s.auto.writes = true
    for (let k = 0; k < 10; k++) s.tick(AGAIN_MS)
    await settle()
    assert.equal(await settled(w), true, other)
    assert.deepEqual(s.live().map((x) => x.address).slice(-2), ['a', 'a'], other)
  }
})

test('a server that no other stands beside is dialed again after 200 ms, as ever', async () => {
  const { s, f } = await folder({ hosts: ['a'] }, ['a'])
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

test('an app that was given one server, or found it, goes on at another of its folder at once, and the one after that in turn', async () => {
  for (const opts of [{ hosts: ['a'] }, {}]) {
    const s = new Script()
    s.listed.set('#sessions', ['a']).set('orders', ['a'])
    for (const server of ['a', 'b', 'c']) s.checkAt.set(server, names(['a', 'b', 'c'], 'a', 'a'))
    const f = await opened(s, 'orders', opts)
    s.auto.writes = s.auto.listings = false
    await write(s, f, 0)
    s.refuse.add('b')
    for (const server of ['b', 'c']) s.checkAt.set(server, names(['b', 'c'], 'c', 'c'))
    await kill(s, 'a')
    s.tick(AGAIN_MS)
    s.pump()
    await settle()
    assert.deepEqual([s.last().ask.kind, s.last().address, s.last().ask.copy], ['write', 'c', 1], JSON.stringify(opts))
    await answer(s, s.last(), DONE)
    assert.equal(s.client.open.length, 0)
  }
})

test('every server of the folder is shown, and who holds each group, whichever of them answered last', async () => {
  const { s, f } = await folder()
  const all = (): unknown[] => [f.cluster.value.members, Object.values(f.cluster.value.groups ?? {}).map((g) => g.leader)]
  assert.deepEqual(all(), [['a', 'b', 'c'], ['a', 'b']], 'with nothing written')
  await answer(s, await write(s, f, 1), DONE)
  assert.deepEqual([s.last().address, all()], ['b', [['a', 'b', 'c'], ['a', 'b']]])
})

test('one server of the folder has the table open no more: what went to it goes to the next one, and all that is asked at once ends once each refused it once', async () => {
  const { s, f } = await folder()
  const from = s.got.length
  for (const server of ['b', 'c']) s.checkAt.set(server, names(['a', 'b', 'c'], 'b', 'b'))
  const one = await write(s, f, 0)
  await answer(s, one, { code: 124 })
  s.tick(NOT_NOW_MS)
  await settle()
  await answer(s, s.last(), DONE)
  await answer(s, await write(s, f, 0, 1), DONE)
  assert.deepEqual(s.got.slice(from).filter((g) => g.ask.kind === 'write').map((g) => g.address), ['a', 'b', 'b'])
  const many = Array.from({ length: 20 }, (_, n) => f.set([keyIn(0, n + 2)], 1))
  await settle()
  await nowhere(s, Promise.all(many))
  for (const w of many) assert.deepEqual(await codeOf(w), ['wrong-cluster', 'refused'])
})
