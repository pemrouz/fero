// A table's removal as a client does it and hears of it (spec/DROP.md 3): every line of the page's
// "What people see" that is a client's. Node's half is server/test/drop.test.ts.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { DROPPED, RETRY } from '../src/codec/code.ts'
import { putDropAsk } from '../src/codec/heal.ts'
import { Writer } from '../src/codec/num.ts'
import { slotOfStep } from '../src/codec/slot.ts'
import { drop } from '../src/drop.ts'
import type { FeroError } from '../src/error.ts'
import { type Opened, open } from '../src/index.ts'
import { AGAIN_MS } from '../src/net.ts'
import type { DropOptions } from '../src/types.ts'
import { golden } from './golden.ts'
import { type Any, type Got, type GotDrop, Script, fails, keyIn, opened, settle, settled } from './script.ts'

const HOSTS = ['a', 'b', 'c']

/** `fero.drop('orders')` on the script's client, its first drain run. */
const start = (s: Script, opts: DropOptions = { hosts: HOSTS }): Promise<void> => {
  const p = drop('orders', opts, () => s.client)
  p.catch(() => {})
  s.pump()
  return p
}

/** The servers answer `d`: done, unless `code` says another. */
const answer = async (s: Script, d: GotDrop, code = 0): Promise<void> => {
  s.reply(d, { code })
  s.flush()
  await settle()
  s.pump()
}

/** Steps the script's time on by `ms`, in ticks small enough for every wait inside it. */
const wait = (s: Script, ms: number): void => { for (let t = 0; t < ms; t += 50) s.tick(50) }

const root = (f: Opened): Any => f.data as Any

test('the ask\'s bytes are the golden file\'s', () => {
  const w = new Writer()
  putDropAsk(w, 7, Uint8Array.from({ length: 16 }, (_, i) => 0x10 + i), 5000)
  assert.deepEqual(w.copy(), golden('heal-ask-system-drop').bytes)
})

test('it learns the table\'s id as an open does, asks the server that gave it, and resolves at its done; the client ends with it', async () => {
  const s = new Script()
  const p = start(s)
  assert.equal(s.drops.length, 1)
  const [d] = s.drops as [GotDrop]
  assert.deepEqual([d.address, d.id], ['a', s.idOf('orders')])
  assert.equal(s.client.waits(), true, 'the process is held while it waits')
  assert.equal(await settled(p), false)
  await answer(s, d)
  assert.equal(await p, undefined)
  assert.equal(s.client.waits(), false)
  assert.equal(s.closed.length, 1, 'its link closed')
  assert.deepEqual(s.faults, [])
})

test('a name that no server of `hosts` has is gone already; one server that says no is not enough', async () => {
  const s = new Script()
  s.wrongAt.add('a')
  s.hold.add('b')
  const p = start(s)
  wait(s, 1000)
  assert.equal(await settled(p), false, 'b has not answered')
  const t = new Script()
  t.wrongCluster.add('orders')
  const q = start(t)
  for (let i = 0; i < 20 && !await settled(q); i++) wait(t, 100)
  assert.equal(await settled(q), true)
  await q
  assert.equal(t.drops.length, 0)
})

test('with no server it is refused `timeout`, nothing removed; once one was asked, the outcome is unknown', async () => {
  const s = new Script()
  for (const h of HOSTS) s.refuse.add(h)
  const p = start(s, { hosts: HOSTS, timeout: '2s' })
  wait(s, 1900)
  assert.equal(await settled(p), false)
  wait(s, 200)
  const e = await fails(p)
  assert.deepEqual([e.code, e.outcome, e.resource], ['timeout', 'refused', 'orders'])
  assert.match(e.message, /Missing: a, b, c/)
  assert.match(e.hint, /Nothing was removed/)
  assert.equal(s.client.waits(), false)
  const t = new Script()
  const q = start(t, { hosts: HOSTS, timeout: 2000 })
  assert.equal(t.drops.length, 1)
  wait(t, 2100)
  const u = await fails(q)
  assert.deepEqual([u.code, u.outcome], ['timeout', 'unknown'])
  assert.match(u.hint, /fero\.drop\(\) again/)
})

test('left out, it waits 10 s', async () => {
  const s = new Script()
  const p = start(s)
  wait(s, 9900)
  assert.equal(await settled(p), false)
  wait(s, 200)
  assert.equal((await fails(p)).code, 'timeout')
})

test('a server that is lost, or says retry, is asked again, or another is', async () => {
  const s = new Script()
  const p = start(s)
  s.drop(s.drops[0]!.link)
  for (let i = 0; i < 40 && s.drops.length < 2; i++) wait(s, 50)
  assert.equal(s.drops.length, 2)
  assert.notEqual(s.drops[1]!.link, s.drops[0]!.link)
  await answer(s, s.drops[1]!, RETRY)
  assert.equal(await settled(p), false)
  wait(s, AGAIN_MS + 50)
  assert.equal(s.drops.length, 3)
  await answer(s, s.drops[2]!)
  await p
})

test('what has it open hears at once: a write the door refused, one with no answer, a link, a loop, a later read, a later write', async () => {
  const s = new Script()
  s.auto.writes = false
  const f = await opened(s)
  const [k, other] = [keyIn(0), keyIn(1)]
  s.put({ [k]: 1 })
  const h = root(f)[k].connect()
  h.closed.catch(() => {})
  s.pump()
  await settle()
  assert.equal(h.value, 1)
  s.auto.subs = false
  const loop = (async () => { for await (const _ of root(f)[keyIn(0, 1)].changes()) { /* each */ } })()
  loop.catch(() => {})
  await settle()
  s.pump()
  const [door, late] = [root(f)[k].set(2), root(f)[other].set(3)]
  for (const w of [door, late]) w.catch(() => {})
  for (let i = 0; i < 20 && s.kind('write').length < 2; i++) wait(s, 50)
  const [a, b] = s.kind('write')
  assert.ok(b !== undefined, 'both were sent')
  s.reply(a!, { code: DROPPED })
  s.flush()
  await settle()
  s.pump()
  const codes = async (p: PromiseLike<unknown>): Promise<[string, string]> => {
    const e = await fails(p)
    assert.match(e.hint, /removed by fero\.drop\(\).* Open orders again for a new, empty one/)
    return [e.code, e.outcome]
  }
  assert.deepEqual(await codes(door), ['closed', 'refused'])
  assert.deepEqual(await codes(late), ['closed', 'unknown'], 'it was sent, and has no answer')
  assert.deepEqual(await codes(h.closed), ['closed', 'refused'])
  assert.deepEqual(await codes(loop), ['closed', 'refused'])
  assert.throws(() => h.value, (e: FeroError) => e.code === 'ended' && /removed by fero\.drop\(\)/.test(e.hint))
  assert.deepEqual(await codes(root(f)[k].set(4)), ['closed', 'refused'])
  assert.deepEqual(await codes(root(f)[k].get()), ['closed', 'refused'])
  assert.equal(await f.close(), true, 'its handle closes as any')
  s.anew('orders')
  const g = await opened(s)
  assert.notEqual(g, f)
  assert.equal(s.faults.length + s.printed.length, 0)
})

test('an END that says dropped ends all that reads the table; another table goes on', async () => {
  const s = new Script()
  const [f, g] = [await opened(s), await opened(s, 'users')]
  const [h, u] = [root(f).connect(), root(g).connect()]
  h.closed.catch(() => {})
  s.pump()
  await settle()
  const ss = s.subs.find((x) => x.sub.resource.every((b, i) => b === s.idOf('orders')[i]))!
  s.end(ss.link, { sub: ss.sub.sub, code: DROPPED, earliest: null, where: null, at: null, reason: null } as Any)
  s.flush()
  await settle()
  s.pump()
  assert.equal((await fails(h.closed)).code, 'closed')
  s.put({ [keyIn(0)]: 1 }, 'users')
  s.pump()
  assert.deepEqual(Object.keys(u.value), [keyIn(0)])
})

test('a handle this client has open ends with its own drop, and the name opened again is a table of its own', async () => {
  const s = new Script()
  const f = await opened(s)
  const p = start(s)
  await answer(s, s.drops[0]!)
  await p
  assert.equal((await fails(root(f)[keyIn(0)].set(1))).code, 'closed')
  // A server that is behind still has the old one open: it is asked again, and nothing of that is opened.
  let g: Opened | undefined
  const opens = opened(s).then((x) => { g = x })
  const n = s.kind('hint').length
  for (let i = 0; i < 20; i++) wait(s, 50)
  await settle()
  assert.equal(g, undefined)
  assert.ok(s.kind('hint').length > n + 1)
  s.anew('orders')
  for (let i = 0; i < 20; i++) wait(s, 50)
  await opens
  await root(g as unknown as Opened)[keyIn(0)].set(1)
  assert.deepEqual(s.kind('write').at(-1)!.ask.resource, s.idOf('orders'))
})

test('a server that is behind gives the table that went, and the others none yet: each is asked again until one has the new table', async () => {
  const s = new Script()
  for (const h of HOSTS) s.otherIdAt.add(h)
  const f = await opened(s)
  const p = start(s)
  await answer(s, s.drops[0]!)
  await p
  assert.equal((await fails(root(f)[keyIn(0)].set(1))).code, 'closed')
  s.otherIdAt.clear()
  s.otherIdAt.add('c')
  s.wrongAt.add('a').add('b')
  const again = open('orders', { hosts: HOSTS }, s.client)
  s.pump()
  wait(s, 1000)
  assert.equal(await settled(again), false)
  s.wrongAt.clear()
  for (let i = 0; i < 40 && !await settled(again); i++) wait(s, 50)
  assert.equal(await settled(again), true, 'c alone was asked')
  await again
})

test('a link whose server has not the table open goes to another that has; once each refused it, it ends `wrong-cluster`', async () => {
  for (const all of [false, true]) {
    const s = new Script()
    const f = await opened(s)
    for (const h of all ? HOSTS : ['a']) s.wrongAt.add(h)
    for (const h of HOSTS) if (s.linkTo(h) >= 0) s.drop(s.linkTo(h))
    let end = ''
    const h = root(f).connect(() => { end = 'a picture' })
    h.closed.catch((e: FeroError) => { end = e.code })
    s.pump()
    for (let i = 0; i < 60 && end === ''; i++) {
      wait(s, 50)
      await settle()
    }
    assert.equal(end, all ? 'wrong-cluster' : 'a picture')
  }
})

test('a name that is another table now: each slot\'s first write there names no number before it, and a late answer of the old one says nothing', async () => {
  const s = new Script()
  s.auto.writes = false
  const old = await opened(s)
  const other = await opened(s, 'users')
  const k = keyIn(0)
  const write = async (f: Opened, value: number): Promise<[Got, PromiseLike<unknown>]> => {
    const p = root(f)[k].set(value)
    p.catch(() => {})
    wait(s, 50)
    return [s.kind('write').at(-1)!, p]
  }
  const done = async (g: Got, seq: number): Promise<void> => {
    s.reply(g, { version: { epoch: 0, seq } })
    s.flush()
    await settle()
    s.pump()
  }
  for (const n of [1, 2]) await done((await write(old, n))[0], n * 256)
  const [late, left] = await write(old, 3)
  assert.deepEqual([late.ask.numbers.number, late.ask.numbers.before], [3, 2])
  // The app closes it, and while it has none of the name open the table is removed and made again.
  assert.equal(await old.close(), true)
  await fails(left)
  s.anew('orders')
  const now = await opened(s)
  await done(late, 9 * 256)
  assert.deepEqual(s.faults, [], 'its link stays')
  const [g, p] = await write(now, 4)
  assert.deepEqual(g.ask.resource, s.idOf('orders'))
  assert.deepEqual([g.ask.numbers.before, g.ask.numbers.floor], [0, g.ask.numbers.number])
  await done(g, 256)
  await p
  const read = root(now)[k].get()
  wait(s, 50)
  assert.deepEqual(s.subs.at(-1)!.sub.cursor, [{ slot: slotOfStep(k), at: { epoch: 0, seq: 256 } }], 'its floor is its own write\'s place')
  read.catch(() => {})
  const [h] = await write(now, 5)
  assert.equal(h.ask.numbers.before, g.ask.numbers.number)
  await other.close()
})

test('a server that came later says so at the check, which names the table this client had: its links end `closed`', async () => {
  const s = new Script()
  const f = await opened(s)
  const first = s.kind('hint').find((g) => g.ask.check?.name === 'orders')!
  assert.deepEqual(first.ask.resource, new Uint8Array(16), 'the first check knows none')
  const h = root(f).connect()
  h.closed.catch(() => {})
  s.pump()
  await settle()
  s.auto.hints = false
  const n = s.got.length
  for (const ss of s.subs) s.drop(ss.link)
  let check: Got | undefined
  for (let i = 0; i < 40 && check === undefined; i++) {
    wait(s, 50)
    check = s.got.slice(n).find((g) => g.ask.kind === 'hint' && g.ask.check?.name === 'orders')
  }
  assert.deepEqual(check?.ask.resource, s.idOf('orders'))
  s.reply(check!, { code: DROPPED, check: null })
  s.flush()
  await settle()
  s.pump()
  const e = await fails(h.closed)
  assert.deepEqual([e.code, e.outcome], ['closed', 'refused'])
  assert.match(e.hint, /removed by fero\.drop\(\)/)
  assert.deepEqual(s.faults, [])
})

test('one call removes one table: a server asked next is asked for the one the first gave, not by the name', async () => {
  const s = new Script()
  const p = start(s)
  await answer(s, s.drops[0]!, RETRY)
  s.anew('orders')
  for (let i = 0; i < 40 && s.drops.length < 2; i++) wait(s, 50)
  assert.deepEqual(s.drops[1]!.id, s.drops[0]!.id)
  await answer(s, s.drops[1]!)
  await p
  for (let i = 0; i < 20; i++) wait(s, 50)
  assert.equal(s.drops.length, 2, 'the next table of the name is not asked for')
})

test('the client\'s stop ends a drop that waits, `closed`', async () => {
  const s = new Script()
  s.auto.hints = false
  const p = start(s)
  s.client.end('stopClient()')
  const e = await fails(p)
  assert.deepEqual([e.code, e.outcome], ['closed', 'refused'])
})

test('a name that begins with # is fero\'s own; an option it does not know, and a timeout that is no Duration, are refused, nothing sent', async () => {
  const s = new Script()
  const code = async (name: string, opts?: unknown): Promise<string> => (await fails(drop(name, opts as DropOptions, () => s.client))).code
  assert.equal(await code('#sessions', { hosts: 'a' }), 'bad-name')
  assert.equal(await code('', { hosts: 'a' }), 'bad-name')
  for (const opts of [null, 3, { hosts: [] }, { hosts: 'a', rendezvous: 'b' }, { hosts: 'a', copies: 3 }]) assert.equal(await code('orders', opts), 'config')
  for (const timeout of [0, 'soon', '25h']) assert.equal(await code('orders', { hosts: 'a', timeout }), 'bad-arg')
  assert.equal(s.frames.length, 0)
})
