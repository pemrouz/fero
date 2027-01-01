// What an app sees of the servers and of its own links and writes (spec/CLUSTER.md, checks C1 to C4).
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { CONFLICT, MOVED, NO_LEADER } from '../src/codec/code.ts'
import { switchAllOn, switchOff } from '../src/rule.ts'
import { type Any, Script, answer, draws, fails, keyIn, layout, opened, rejection, settle, settled, throwsCode } from './script.ts'
import { hex } from './bytes.ts'

const K = keyIn(0), J = keyIn(0, 1), X = keyIn(1)

const start = async (script: Script = new Script()): Promise<{ s: Script, f: Any }> => ({ s: script, f: await opened(script) })

/** An answer `done` at sequence `seq`. */
const done = (seq: number): Any => ({ code: 0, version: { epoch: 0, seq } })

/** Whether every object under `v` is frozen. */
const frozen = (v: Any): boolean => v === null || typeof v !== 'object' || (Object.isFrozen(v) && Object.values(v).every(frozen))

/** Runs `check` with rule `id` off: it must fail. Where the whole run has one off, that one stays. */
const bites = async (id: string, check: () => Promise<void>): Promise<void> => {
  if ((process.env.RULE_OFF ?? '') !== '') return
  switchOff(id)
  try {
    await assert.rejects(check, `${id} switched off is not seen`)
  } finally { switchAllOn() }
}

// ---- C1: the servers ----

const servers = async (): Promise<void> => {
  const { s, f } = await start()
  const v = f.cluster.value
  assert.equal(v.id, hex(s.idOf('orders')))
  assert.deepEqual(v.members, ['a', 'b', 'c'])
  assert.deepEqual(v.groups, { 0: { leader: 'a' }, 1: { leader: 'b' } })
  assert.equal(v.me.role, 'client')
  assert.match(v.me.id, /^[0-9a-f]{16}$/)
  assert.deepEqual(v.me.peers, ['a'])
  assert.deepEqual(v.links, [])
  assert.ok(frozen(v), 'frozen to its leaves')
  // The same object until something in it changes: a write and a read change nothing of it.
  assert.equal(f.cluster.value, v)
  const w = f.set([K], 1)
  s.pump()
  await w
  assert.equal(f.cluster.value, v, 'a write is no change of it')
  // A write to the other group dials its leader.
  const h = f.set([X], 1)
  s.pump()
  await h
  const two = f.cluster.value
  assert.notEqual(two, v)
  assert.deepEqual([v.me.peers, two.me.peers], [['a'], ['a', 'b']], 'the old one is as it was')
  // Its leader has moved, as an answer says.
  s.auto.writes = false
  const moved = f.set([K], 2)
  await settle()
  await answer(s, s.last(), { code: MOVED, retryAfter: 0, where: 'c' })
  assert.equal(f.cluster.value.groups[0].leader, 'c')
  s.pump()
  await answer(s, s.last(), done(7))
  await moved
  // Its server is gone: who leads is not known, and it is no peer.
  const lost = f.set([K], 3)
  await settle()
  const { address } = s.last()
  s.drop(s.linkTo(address))
  const after = f.cluster.value
  assert.equal(after.groups[0].leader, null)
  assert.ok(two.me.peers.includes(address) && !after.me.peers.includes(address))
  void lost.catch(() => {})
}

test('the servers, who leads, and the connections, as this process knows them: one frozen object until something changes (cluster.1)', async () => {
  await servers()
  await bites('cluster.1', servers)
})

const unknown = async (): Promise<void> => {
  const s = new Script({ untyped: { say: () => {} } })
  s.auto.hints = false
  const open = opened(s, 'orders', { hosts: ['a', 'b', 'c'], connect: { wait: '1s' } })
  s.tick(1_000)
  const f: Any = await open
  const v = f.cluster.value
  assert.deepEqual([v.id, v.members, v.groups], [undefined, undefined, undefined], 'no server has answered: nothing is guessed')
  assert.deepEqual(v.links, [])
  s.auto.hints = true
  for (const g of s.got) if (!g.answered) s.reply(g)
  s.flush()
  s.pump()
  await settle()
  assert.deepEqual(f.cluster.value.members, ['a', 'b', 'c'])
}

test('a leader that died is not named again while the others still name it, and is once it is back', async () => {
  const { s, f } = await start()
  const seen: (string | null)[] = []
  f.cluster.connect((v: Any) => { if (v.groups[0].leader !== seen.at(-1)) seen.push(v.groups[0].leader) })
  /** Steps on for a second. The others name `where`, which answers no write. */
  const go = async (where: string): Promise<void> => {
    for (let i = 0; i < 20; i++) {
      s.tick(50)
      for (const g of s.kind('write')) if (!g.answered && g.address !== where) await answer(s, g, i % 2 === 0 ? { code: MOVED, retryAfter: 50, where } : { code: NO_LEADER, retryAfter: 50, check: s.check })
      s.pump()
      await settle()
    }
  }
  await settle()
  s.auto.writes = false
  s.refuse.add('a')
  const w = f.set([K], 1)
  await settle()
  s.drop(s.linkTo('a'))
  await go('a')
  assert.deepEqual(seen, ['a', null])
  // It is back, and leads.
  s.refuse.delete('a')
  await go('a')
  assert.deepEqual(seen, ['a', null, 'a'])
  // It dies again, and another leads; that one dies, and the first leads once more.
  s.refuse.add('a')
  s.drop(s.linkTo('a'))
  await go('a')
  s.check = layout(2)
  await go('c')
  assert.deepEqual(seen, ['a', null, 'a', null, 'c'])
  s.check = layout(0)
  s.auto.writes = true
  s.refuse.delete('a')
  // Its link's wait before it tries again has a drawn part, so time goes in small steps.
  for (let i = 0; i < 60; i++) {
    s.pump()
    s.tick(50)
    await settle()
  }
  await w
  assert.deepEqual(seen, ['a', null, 'a', null, 'c', 'a'])
})

test('what no server has said is undefined, never empty (cluster.2)', async () => {
  await unknown()
  await bites('cluster.2', unknown)
})

test('after close() its values throw ended, and its calls are refused', async () => {
  const { s, f } = await start()
  const other: Any = await opened(s)
  const { cluster } = f
  await f.close()
  throwsCode(() => cluster.value, 'ended')
  throwsCode(() => cluster.writes.value, 'ended')
  throwsCode(() => cluster.connect(() => {}), 'closed')
  assert.equal((await fails(cluster.writes.lookup('0-1'))).code, 'closed')
  assert.deepEqual(other.cluster.value.members, ['a', 'b', 'c'], 'another handle goes on')
})

// ---- C2: the links ----

const links = async (): Promise<void> => {
  for (let seed = 1; seed <= 12; seed++) {
    const n = draws(seed)
    const s = new Script({ grouped: ['rooms'] })
    const f: Any = await opened(s), rooms: Any = await opened(s, 'rooms')
    const whole: Any = seed % 3 === 0 ? await (async () => {
      const p = opened(s, 'orders', { hosts: ['a', 'b', 'c'], hold: 'all' })
      for (let i = 0; i < 5; i++) { await settle(); s.pump() }
      return p
    })() : null
    // The script serves no log: nothing here needs an answer.
    s.auto.subs = false
    const open: { text: string, end: () => void }[] = []
    const lenses: (readonly [Any, Any, string[]])[] = [
      [f, f.data, []], [f, f.data[K], [K]], [f, f.data[K].stock, [K, 'stock']], [f, f.data[X], [X]],
      [rooms, rooms.data[J], [J]], [rooms, rooms.data[J].m1, [J, 'm1']], [rooms, rooms.data[J].m1.text, [J, 'm1', 'text']],
    ]
    for (let step = 0; step < 40; step++) {
      if (n(3) < 2 || open.length === 0) {
        const [of, lens, path] = lenses[n(lenses.length)]!
        const kind = n(3) === 0 ? 'changes' : 'connect'
        const text = JSON.stringify([of === f ? 'orders' : 'rooms', path, kind])
        const [way, stop] = [n(3), new AbortController()]
        const h = way === 1 ? kind === 'connect' ? lens.connect(() => {}, { signal: stop.signal }) : lens.changes({ signal: stop.signal }) : lens[kind]()
        // A loop that breaks ends its link too.
        const end = way === 1 ? () => { stop.abort() } : way === 2 ? () => { void h[Symbol.asyncIterator]().return() } : () => { h.disconnect() }
        open.push({ text, end })
      } else open.splice(n(open.length), 1)[0]!.end()
      await settle()
      const want = new Map<string, number>(whole === null ? [] : [[JSON.stringify(['orders', [], 'hold']), 1]])
      for (const { text } of open) want.set(text, (want.get(text) ?? 0) + 1)
      const got = [['orders', f], ['rooms', rooms]].flatMap(([name, g]: Any) => g.cluster.value.links.map((l: Any) => [JSON.stringify([name, l.path, l.kind]), l.count]))
      assert.deepEqual(new Map(got), want, `seed ${seed}, step ${step}`)
      assert.equal(got.length, want.size)
    }
  }
}

test('each path this process has links open on, once for each kind, with how many (cluster.3)', async () => {
  await links()
  await bites('cluster.3', links)
})

test('a link\'s time is the oldest\'s, and a get() or a past() on its way is none', async () => {
  const { s, f } = await start()
  const before = Date.now()
  const h = f.data[K].connect()
  const [{ since }] = f.cluster.value.links
  assert.ok(since >= before && since <= Date.now())
  await new Promise((r) => setTimeout(r, 3))
  f.data[K].connect()
  assert.deepEqual(f.cluster.value.links, [{ path: [K], kind: 'connect', count: 2, since }])
  h.disconnect()
  assert.ok(f.cluster.value.links[0].since > since)
  s.auto.subs = false
  void f.data[X].get().catch(() => {})
  void f.data[X].past(-1).catch(() => {})
  await settle()
  assert.equal(f.cluster.value.links.length, 1)
})

// ---- C3: the writes ----

const writes = async (): Promise<void> => {
  const { s, f } = await start()
  s.auto.writes = false
  const { writes: w } = f.cluster
  assert.deepEqual(w.value, [])
  const h = f.set([K, 'left'], 1)
  const [row] = w.value
  assert.deepEqual({ ...row, attempt: '' }, { attempt: '', key: [K, 'left'], state: 'pending' })
  const said = w.lookup(row.attempt)
  await settle()
  assert.equal(await settled(said), false)
  await answer(s, s.last(), done(7))
  const ack = await h
  assert.equal(ack.attempt, row.attempt)
  assert.deepEqual(w.value, [], 'a committed write leaves it')
  assert.deepEqual(await said, { ...row, state: 'committed', version: ack.version })
  // Refused: it stays, with its code.
  const no = f.set([K], 2)
  await settle()
  await answer(s, s.last(), { code: CONFLICT, current: { epoch: 0, seq: 7 } })
  const e = await fails(no)
  const refused = { attempt: e.attempt, key: [K], state: 'refused', code: 'conflict' }
  assert.deepEqual(w.value, [refused])
  assert.deepEqual(await w.lookup(e.attempt!), refused)
  // Told `unknown` at its timeout, and then committed after all.
  const late = f.set([K], 3, { timeout: '1s' })
  await settle()
  s.tick(1_000)
  const t = await fails(late)
  assert.match(t.hint, /cluster\.writes\.lookup/)
  assert.deepEqual(w.value, [refused, { attempt: t.attempt, key: [K], state: 'unknown', code: 'timeout' }])
  const how = w.lookup(t.attempt!)
  await settle()
  assert.equal(await settled(how), false)
  await answer(s, s.kind('write').at(-1)!, done(8))
  assert.equal((await how).state, 'committed')
  assert.deepEqual(w.value, [refused])
  assert.equal((await w.lookup(t.attempt!)).state, 'committed', 'asked again, it is known still')
  // And one refused after its caller was told `unknown`.
  const bad = f.set([K], 4, { timeout: '1s' })
  await settle()
  s.tick(1_000)
  const b = await fails(bad)
  await answer(s, s.kind('write').at(-1)!, { code: CONFLICT, current: { epoch: 0, seq: 9 } })
  assert.equal((await w.lookup(b.attempt!)).state, 'refused')
  // A call says its method.
  s.auto.calls = false
  const call = f.data[K].take(1)
  await settle()
  assert.deepEqual(w.value.at(-1).method, 'take')
  await answer(s, s.last(), { code: 0, result: { value: 5 } })
  assert.equal(await call, 5)
  // What this process did not make, or has forgotten, it cannot say.
  assert.equal(await w.lookup('00000000000000ff-1'), undefined)
  assert.equal(await w.lookup(ack.attempt), undefined)
  assert.ok(frozen(w.value))
}

test('the writes on their way, those that were refused, and how one ended after all (cluster.4)', async () => {
  await writes()
  await bites('cluster.4', writes)
})

test('the last 100 writes that were refused stay, and each resource has its own', async () => {
  const { s, f } = await start()
  const other: Any = await opened(s, 'stock')
  s.auto.writes = false
  const attempts: string[] = []
  for (let i = 0; i < 101; i++) {
    const h = f.set([K], i)
    await settle()
    await answer(s, s.last(), { code: CONFLICT, current: { epoch: 0, seq: 7 } })
    attempts.push((await fails(h)).attempt!)
  }
  assert.deepEqual(f.cluster.writes.value.map((r: Any) => r.attempt), attempts.slice(1))
  assert.equal(await f.cluster.writes.lookup(attempts[0]!), undefined)
  assert.deepEqual(other.cluster.writes.value, [])
  // Close tells who still asks: nobody can say.
  const h = f.set([K], 1)
  const [row] = f.cluster.writes.value.slice(-1)
  const said = f.cluster.writes.lookup(row.attempt)
  await settle()
  await f.close()
  assert.equal((await rejection(h) as Any).code, 'closed')
  assert.equal((await said).state, 'unknown')
})

// ---- C4: connect(fn) ----

test('connect(fn) gives the value a microtask later, then one call for all that changed before it, until it ends', async () => {
  const { s, f } = await start()
  const got: Any[] = [], rows: number[] = [], signal = new AbortController()
  const h = f.cluster.connect((v: Any) => { got.push(v) })
  f.cluster.writes.connect((w: Any) => { rows.push(w.length) }, { signal: signal.signal })
  assert.equal(got.length, 0, 'never inside the call')
  await settle()
  assert.deepEqual([got.length, rows], [1, [0]])
  assert.equal(got[0], f.cluster.value)
  const links = [K, J, X].map((k) => f.data[k].connect())
  await settle()
  assert.equal(got.length, 2, 'three links, one call')
  assert.equal(got[1].links.length, 3)
  // One that comes and goes before the call, and a write, change nothing.
  f.data[K].stock.connect().disconnect()
  s.auto.writes = false
  const w = f.set([keyIn(0, 3)], 1)
  await settle()
  assert.equal(got.length, 2)
  assert.deepEqual(rows, [0, 1])
  signal.abort()
  await answer(s, s.last(), done(7))
  await w
  assert.deepEqual(rows, [0, 1], 'ended by its signal')
  h.disconnect()
  h.disconnect()
  links[0].disconnect()
  await settle()
  assert.equal(got.length, 2, 'ended by disconnect()')
  assert.equal(s.client.waits(), true, 'two links are open still')
  links[1].disconnect()
  links[2].disconnect()
  assert.equal(s.client.waits(), false)
  // An open listener holds the process, as a link does, until its handle closes.
  f.cluster.connect(() => {})
  assert.equal(s.client.waits(), true)
  const other: Any = await opened(s)
  await f.close()
  await settle()
  assert.equal(s.client.waits(), false)
  await other.close()
})

test('a throw in fn is one line, and the next change calls it again', async () => {
  const lines: unknown[] = []
  const { s, f } = await start(new Script({ untyped: { print: (...x: unknown[]) => { lines.push(x) } } }))
  let calls = 0
  f.cluster.connect(() => { calls++; throw new Error('mine') })
  await settle()
  f.data[K].connect()
  await settle()
  assert.deepEqual([calls, lines.length], [2, 2])
  throwsCode(() => f.cluster.connect(), 'bad-arg', /cluster\.connect\(\(now\)/)
  throwsCode(() => f.cluster.writes.connect(() => {}, { from: 1 }), 'bad-arg')
  assert.equal(s.faults.length, 0)
})

test('while someone listens a server is asked each second who leads, so an app that only watches sees a leader move; with nobody, none is', async () => {
  const { s, f } = await start()
  const hints = (): number => s.kind('hint').filter((g: Any) => g.ask.check.name === 'orders').length
  const before = hints()
  s.tick(5_000)
  assert.equal(hints(), before, 'nobody listens')
  const got: Any[] = []
  const all = Array.from({ length: 3 }, (_, i) => f.cluster.connect((v: Any) => { if (i === 0) got.push(v) }))
  await settle()
  for (let ms = 0; ms < 3_000; ms += 100) { s.tick(100); s.pump() }
  await settle()
  assert.deepEqual([hints(), got.length], [before + 3, 1], 'three that listen ask as one, and nothing has changed')
  s.check = layout(2, 2)
  s.tick(1_000)
  s.pump()
  await settle()
  assert.deepEqual([got.length, got[1].groups], [2, { 0: { leader: 'c' }, 1: { leader: 'c' } }])
  for (const h of all) h.disconnect()
  const after = hints()
  s.tick(5_000)
  assert.equal(hints(), after)
})
