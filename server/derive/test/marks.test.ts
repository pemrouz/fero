// R-marks (server/derive/DESIGN.md 5.4; R2's picks in its 6.2): a life's start, its marks, the
// barrier, the claim, the joined set and the cursors, on the client's scripted server with a
// hand-made `#groups` behind it. Each test names the rule it holds; server/test/derive-bite.ts
// switches each off in turn and needs some test here red.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { Script, opened, settle, settled } from '../../../client/test/script.ts'
import { GROUPS } from '../../../client/src/write.ts'
import { FeroError } from '../../../client/src/error.ts'
import { type Parts } from '../../../client/src/codec/version.ts'
import { slotOfText } from '../../../client/src/codec/slot.ts'
import { namePart, partitionOf, sid } from '../issue.ts'
import { type GroupRow, type Local, type MarkAt, type Restart, claimRow, cursorOf, homeRow, homeSlot, joinOf, lowest, restart } from '../marks.ts'

const key = (p: string, row: string): string => `${p}\n${row}`

/**
 * `#groups` behind the scripted server: it answers each write by applying it, a version guard
 * judged against the row's version (a row never written is at 0.0), and keeps a local copy that
 * stands as of the last `take()`, as call 6's reads do.
 */
class Groups {
  readonly s: Script
  readonly committed = new Map<string, GroupRow>()
  applied = new Map<string, GroupRow>()
  /** The target's marks, as call 6's marks form would give them. */
  marks: MarkAt[] = []
  /** What happened, in order: `marks`, `write <row>`, `take`. */
  readonly log: string[] = []
  #epoch = 0
  #seq = 0
  #waiters: (() => void)[] = []

  constructor(s: Script) { this.s = s }

  get local(): Local {
    return {
      marks: (h) => {
        this.log.push('marks')
        return this.marks.filter((m) => (m.stream >> 12n) === ((1n << 51n) | h))
      },
      row: (p, row) => this.applied.get(key(p, row)) ?? null,
      rows: (p) => [...this.applied].filter(([k]) => k.startsWith(`${p}\n`)).map(([k, r]) => [k.slice(p.length + 1), r.value] as const),
      taken: () => new Promise<void>((resolve) => { this.#waiters.push(resolve) }),
    }
  }

  /** Commits a row as another process would. */
  put(p: string, row: string, value: unknown): Parts {
    const version = { epoch: this.#epoch, seq: ++this.#seq }
    this.committed.set(key(p, row), { version, value })
    return version
  }

  /** A new leader's term: versions go on in the next epoch, their sequences from 1 again. */
  newEpoch(): void {
    this.#epoch++
    this.#seq = 0
  }

  /** Answers each `#groups` write not yet answered, in the order sent. */
  answer(): void {
    const groups = this.s.idOf(GROUPS)
    for (const g of this.s.got) {
      const item = g.ask.item
      if (g.answered || g.ask.kind !== 'write' || item?.kind !== 'write') continue
      if (!g.ask.resource.every((b, i) => b === groups[i])) continue
      const [p, row] = item.write.change.rows as [string, string]
      this.log.push(`write ${row}`)
      const guard = item.write.guard
      if (guard.kind === 'version') {
        const at = this.committed.get(key(p, row))?.version ?? { epoch: 0, seq: 0 }
        if (at.epoch !== guard.version.epoch || at.seq !== guard.version.seq) {
          this.s.reply(g, { code: 50 })
          continue
        }
      }
      this.s.reply(g, { code: 0, version: this.put(p, row, item.write.change.value) })
    }
    this.s.flush()
  }

  /** A take: the local copy catches up with what is committed, up to sequence `upTo` only when given, as a copy that lags. */
  take(upTo = Infinity): void {
    this.applied = new Map([...this.committed].filter(([, r]) => r.version.seq <= upTo))
    this.log.push('take')
    const w = this.#waiters
    this.#waiters = []
    for (const f of w) f()
  }
}

/** A server's client, its `#groups` learned, and the store behind it. */
const server = async (): Promise<{ s: Script, g: Groups }> => {
  const s = new Script()
  await opened(s, 'totals')
  s.auto.writes = false
  s.client.resource(GROUPS, ['a'])
  for (let i = 0; i < 4; i++) {
    s.pump()
    await settle()
  }
  return { s, g: new Groups(s) }
}

/** Rounds of the client, the store's answers and, unless told not to, a take, until `ps` settle. */
const drive = async (s: Script, g: Groups, ps: readonly Promise<unknown>[], o: { takes?: boolean, rounds?: number } = {}): Promise<void> => {
  for (let i = 0; i < (o.rounds ?? 30); i++) {
    if ((await Promise.all(ps.map((p) => settled(p)))).every((x) => x)) return
    s.pump()
    await settle()
    g.answer()
    await settle()
    if (o.takes !== false) g.take()
    await settle()
  }
}

const TARGET = 'totals'
const NAME = 'by-day'
const H = namePart(NAME)
const P = partitionOf(TARGET, H)
const HOME = homeSlot(NAME)

const start = (s: Script, g: Groups, name = NAME, h = H): Promise<Restart> =>
  restart({ client: s.client, groups: s.client.resource(GROUPS, ['a']), target: TARGET, name, h, local: g.local })

/** A source slot's stream's mark at an output slot. */
const at = (s: number, o: number, q: number, w: number): MarkAt => ({ slot: o, stream: sid(H, s), mark: BigInt(q) * 256n + BigInt(w) })

/** Why `p` rejected; it must have. */
const why = async (p: Promise<unknown>): Promise<unknown> => {
  assert.ok(await settled(p), 'not settled')
  try {
    await p
  } catch (e) {
    return e
  }
  throw new Error('it resolved')
}

// ---- The cursor and the lowest ----

test('cursorOf: the record a mark names runs again, whatever its w (derive-loop.1; 2.4 step 4)', () => {
  assert.equal(cursorOf(0n), 0n, 'no mark: from the start')
  assert.equal(cursorOf(7n * 256n + 255n), 6n, 'w 255: record 7 again')
  assert.equal(cursorOf(7n * 256n + 0n), 6n, 'w 0: record 7 again')
  assert.equal(cursorOf(7n * 256n + 254n), 6n, 'w 254: record 7 again')
  assert.equal(cursorOf(1n * 256n + 3n), 0n, 'record 1 again: from the start')
  assert.equal(cursorOf(5n), 0n, 'no real mark is below 256')
  const big = (1n << 61n) + 3n
  assert.equal(cursorOf(big * 256n + 255n), big - 1n, 'past 2^53, exact')
})

test('a record\'s 256th write to home shares a bare mark\'s number; its join to a new slot not committed, the record runs again (2.4 step 4)', () => {
  // A life joined nothing but home. Record 1 made 256 writes to a row in the home slot, the last
  // numbered 1 × 256 + 255, and one to a new slot, whose join was out when the life ended.
  const home = 4000
  const low = lowest(H, [at(1, home, 1, 255)], [], home)
  assert.deepEqual([...low], [[1, 256n + 255n]])
  assert.equal(cursorOf(low.get(1) as bigint), 0n, 'record 1 runs again, and its write to the new slot joins and goes')
})

test('the lowest is over each source slot\'s joined slots and home, a slot with no mark reading 0 (srchi-marks.11)', () => {
  const [A, B] = [100, 200]
  const H0 = 4000
  // Each row: marks, joined set, then the lowest per source slot.
  const rows: [MarkAt[], [number, number][], [number, bigint][]][] = [
    [[at(1, A, 5, 255), at(1, B, 3, 255), at(1, H0, 9, 255)], [[1, A], [1, B]], [[1, 3n * 256n + 255n]]],
    [[at(1, A, 5, 255), at(1, H0, 2, 255)], [[1, A]], [[1, 2n * 256n + 255n]]],
    // A joined slot with no mark yet: 0, not the lowest of the marked (K13, marks-marked).
    [[at(1, A, 5, 255), at(1, H0, 9, 255)], [[1, A], [1, B]], [[1, 0n]]],
    // Home with no mark: 0, home counts for every source slot (K08).
    [[at(1, A, 5, 255)], [[1, A]], [[1, 0n]]],
    // A source slot with only a home mark, and one with a join and no mark.
    [[at(2, H0, 4, 255)], [[3, A]], [[2, 4n * 256n + 255n], [3, 0n]]],
    // A mark at a slot not joined does not count.
    [[at(1, A, 2, 255), at(1, H0, 6, 255)], [], [[1, 6n * 256n + 255n]]],
  ]
  for (const [marks, joined, want] of rows) assert.deepEqual([...lowest(H, marks, joined, H0)].sort(), want, JSON.stringify(want.map(([s, m]) => [s, String(m)])))
  assert.throws(() => lowest(H, [{ slot: A, stream: sid(namePart('other'), 1), mark: 1n }], [], H0), /not one of name part/)
  assert.throws(() => lowest(H, [{ slot: A, stream: 1n, mark: 1n }], [], H0), /not one of name part/, 'bit 63 clear')
  assert.throws(() => lowest(H, [at(1, 4096, 1, 255)], [], H0), /a mark at slot 4096/)
  assert.deepEqual([...lowest(H, [at(1, H0, 9, 255), at(1, H0, 4, 255)], [], H0)], [[1, 4n * 256n + 255n]], 'two marks at one slot: the lower')
  assert.deepEqual([...lowest(H, [at(1, H0, 4, 255), at(1, H0, 9, 255)], [], H0)], [[1, 4n * 256n + 255n]], 'in either order')
  // No home slot (joined-slots.2 off): a mark at the home slot's number counts for nothing.
  assert.deepEqual([...lowest(H, [at(1, A, 5, 255), at(1, H0, 2, 255)], [[1, A]], null)], [[1, 5n * 256n + 255n]], 'no home: over the joined slots alone')
})

test('a joined-slot row reads as two whole slots below 4,096; other rows are left alone (pick 5)', () => {
  assert.deepEqual(joinOf('j:3:4095'), [3, 4095])
  assert.deepEqual(joinOf('j:0:0'), [0, 0])
  assert.equal(joinOf('home:x'), null)
  assert.equal(joinOf(claimRow(H)), null)
  for (const bad of ['j:', 'j:1', 'j:01:2', 'j:1:02', 'j:1:4096', 'j:4096:1', 'j:1:2:3', 'j:-1:2', 'j:1:2 ']) assert.throws(() => joinOf(bad), /does not read/, bad)
})

// ---- A life's start ----

test('restart reads the marks first, then writes home and passes the barrier, then claims, then reads the joined set', async () => {
  const { s, g } = await server()
  g.marks = [at(1, 100, 7, 3), at(1, HOME, 9, 255)]
  g.put(P, 'j:1:100', { s: 1, o: 100 })
  g.take()
  const p = start(s, g)
  await drive(s, g, [p])
  const r = await p
  assert.deepEqual(g.log.filter((x) => x !== 'take'), ['marks', `write ${homeRow(NAME)}`, `write ${claimRow(H)}`])
  assert.equal(r.home, HOME)
  assert.deepEqual(r.joined, [[1, 100]])
  assert.deepEqual([...r.lowest], [[1, 7n * 256n + 3n]])
  assert.deepEqual([...r.cursors], [[1, 6n]], 'record 7 had a write taken, not done: it runs again')
  assert.deepEqual(g.committed.get(key(P, homeRow(NAME)))?.value, { slot: HOME })
  assert.deepEqual(g.committed.get(key(P, claimRow(H)))?.value, { name: NAME })
})

test('the barrier: the start waits until the local copy holds its home row, so a join committed before it is seen (joined-slots.2)', async () => {
  const { s, g } = await server()
  // A join another life committed and the local copy has not taken yet; its marks went past it.
  g.marks = [at(1, HOME, 9, 255)]
  g.put(P, 'j:1:100', { s: 1, o: 100 })
  const p = start(s, g)
  // The home write is answered, but nothing is taken: the start waits.
  await drive(s, g, [p], { takes: false, rounds: 6 })
  assert.equal(await settled(p), false, 'it waits for the local copy')
  assert.ok(g.log.includes(`write ${homeRow(NAME)}`))
  await drive(s, g, [p])
  const r = await p
  assert.deepEqual(r.joined, [[1, 100]], 'the join is seen')
  assert.deepEqual([...r.cursors], [[1, 0n]], 'and its slot, with no mark, holds the cursor at 0')
})

test('the barrier wants its own home row\'s version: one an earlier life wrote does not pass it (joined-slots.2)', async () => {
  const { s, g } = await server()
  // An earlier life's home row is in the local copy; a join committed after it is not.
  g.put(P, homeRow(NAME), { slot: HOME })
  g.take()
  g.put(P, 'j:1:100', { s: 1, o: 100 })
  const p = start(s, g)
  await drive(s, g, [p], { takes: false, rounds: 6 })
  assert.equal(await settled(p), false, 'the old row\'s version is below the answer\'s')
  await drive(s, g, [p])
  assert.deepEqual((await p).joined, [[1, 100]])
})

test('the barrier waits until the local copy reaches the home row, however many takes that needs (joined-slots.2)', async () => {
  const { s, g } = await server()
  g.marks = [at(1, HOME, 9, 255)]
  const join = g.put(P, 'j:1:100', { s: 1, o: 100 })
  const p = start(s, g)
  // Takes that stop short of the home row: the copy lags behind the join.
  for (let i = 0; i < 4; i++) {
    s.pump()
    await settle()
    g.answer()
    await settle()
    g.take(join.seq - 1)
    await settle()
  }
  assert.ok(g.log.includes(`write ${homeRow(NAME)}`))
  assert.equal(await settled(p), false, 'takes that do not reach the home row do not pass it')
  await drive(s, g, [p])
  assert.deepEqual((await p).joined, [[1, 100]])
})

test('the barrier compares versions with their epochs: an earlier life\'s row at a higher sequence of an older epoch does not pass it', async () => {
  const { s, g } = await server()
  for (let i = 0; i < 9; i++) g.put(P, `x:${i}`, i)
  g.put(P, homeRow(NAME), { slot: HOME })
  g.take()
  // A new epoch: the home write's answer is (1, 2), below the old row's (0, 10) by sequence alone.
  g.newEpoch()
  g.put(P, 'j:1:100', { s: 1, o: 100 })
  const p = start(s, g)
  await drive(s, g, [p], { takes: false, rounds: 6 })
  assert.equal(await settled(p), false)
  await drive(s, g, [p])
  assert.deepEqual((await p).joined, [[1, 100]])
})

test('a home write that fails ends the start with its error', async () => {
  const { s, g } = await server()
  const p = start(s, g)
  p.catch(() => undefined)
  s.pump()
  await settle()
  const home = s.got.find((x) => x.ask.kind === 'write')
  assert.ok(home !== undefined)
  s.reply(home, { code: 5 })
  s.flush()
  await settle()
  const e = await why(p)
  assert.ok(e instanceof FeroError)
  assert.equal(e.code, 'bad-shape')
})

test('the claim: none, it is written under version 0 and the life goes on; its own, no write; another\'s, config naming both', async () => {
  {
    const { s, g } = await server()
    const p = start(s, g)
    await drive(s, g, [p])
    await p
    const claim = s.got.find((x) => x.ask.item?.kind === 'write' && x.ask.item.write.change.rows[1] === claimRow(H))
    const guard = claim?.ask.item?.kind === 'write' ? claim.ask.item.write.guard : null
    assert.deepEqual(guard, { kind: 'version', version: { epoch: 0, seq: 0 } }, 'a guard only a row never written passes')
  }
  {
    const { s, g } = await server()
    g.put(P, claimRow(H), { name: NAME })
    g.take()
    const p = start(s, g)
    await drive(s, g, [p])
    await p
    assert.ok(!g.log.includes(`write ${claimRow(H)}`), 'its own claim: nothing written')
  }
  {
    const { s, g } = await server()
    g.put(P, claimRow(H), { name: 'by-week' })
    g.take()
    const p = start(s, g)
    p.catch(() => undefined)
    await drive(s, g, [p])
    const e = await why(p)
    assert.ok(e instanceof FeroError)
    assert.equal(e.code, 'config')
    assert.match(e.hint, /"by-day" another name: "by-week" already derives into totals/)
    assert.match(e.message, /by-day.*by-week/)
    assert.ok(!g.log.includes(`write ${claimRow(H)}`), 'another\'s claim: nothing written')
    assert.deepEqual(g.committed.get(key(P, claimRow(H)))?.value, { name: 'by-week' }, 'nothing removed')
  }
})

test('two names under one name part start together: the claim\'s race goes to one, the other stops config (pick 4)', async () => {
  for (const first of [0, 1]) {
    const { s, g } = await server()
    const names = first === 0 ? ['by-day', 'by-week'] : ['by-week', 'by-day']
    const ps = names.map((n) => start(s, g, n, H))
    for (const p of ps) p.catch(() => undefined)
    await drive(s, g, ps)
    const ends = await Promise.allSettled(ps)
    const won = ends.filter((x) => x.status === 'fulfilled').length
    assert.equal(won, 1, `exactly one name goes on (round ${first})`)
    const lost = ends.find((x) => x.status === 'rejected')
    assert.equal(lost?.status === 'rejected' ? (lost.reason as FeroError).code : null, 'config')
    const holder = (g.committed.get(key(P, claimRow(H)))?.value as { name: string }).name
    assert.equal(ends[names.indexOf(holder)]?.status, 'fulfilled', 'the claim\'s holder is the one that goes on')
  }
})

test('a claim a crash left stands: its name\'s next life goes on, another name stops, in either order (pick 4)', async () => {
  for (const order of [['by-day', 'by-week'], ['by-week', 'by-day']] as const) {
    const { s, g } = await server()
    g.put(P, claimRow(H), { name: 'by-day' })
    g.take()
    for (const n of order) {
      const p = start(s, g, n, H)
      p.catch(() => undefined)
      await drive(s, g, [p])
      if (n === 'by-day') await p
      else assert.equal(((await why(p)) as FeroError).code, 'config')
    }
  }
})

test('a claim race lost to conflict: the barrier again, then the winner\'s claim is read (pick 4)', async () => {
  const { s, g } = await server()
  const p = start(s, g)
  p.catch(() => undefined)
  // Rounds until this life's claim is sent, read none, and is not yet judged.
  const claimSent = (): boolean => s.got.some((x) => x.ask.item?.kind === 'write' && x.ask.item.write.change.rows[1] === claimRow(H))
  for (let i = 0; i < 20 && !claimSent(); i++) {
    s.pump()
    await settle()
    g.answer()
    await settle()
    g.take()
    await settle()
  }
  assert.ok(claimSent())
  // Another name's claim commits first.
  g.put(P, claimRow(H), { name: 'by-week' })
  await drive(s, g, [p])
  assert.equal(((await why(p)) as FeroError).code, 'config')
  assert.equal(g.log.filter((x) => x === `write ${homeRow(NAME)}`).length, 2, 'the home row again: the barrier passed again')
  assert.equal(g.log.filter((x) => x === `write ${claimRow(H)}`).length, 1)
})

test('two lives of one name start together: both go on, one claim written and one refused (the two configuration)', async () => {
  const { s, g } = await server()
  const ps = [start(s, g), start(s, g)]
  await drive(s, g, ps)
  await Promise.all(ps)
  assert.equal(g.log.filter((x) => x === `write ${claimRow(H)}`).length, 2, 'both tried; one lost the race and read its own name')
})

test('a claim row with no name stops the life, as another name\'s does (pick 4)', async () => {
  const { s, g } = await server()
  g.put(P, claimRow(H), {})
  g.take()
  const p = start(s, g)
  p.catch(() => undefined)
  await drive(s, g, [p])
  assert.equal(((await why(p)) as FeroError).code, 'config')
})

test('#groups destroyed: the start ends destroyed, a FeroError', async () => {
  const { s, g } = await server()
  const groups = s.client.resource(GROUPS, ['a'])
  s.client.destroy(groups)
  const p = restart({ client: s.client, groups, target: TARGET, name: NAME, h: H, local: g.local })
  p.catch(() => undefined)
  await drive(s, g, [p])
  const e = await why(p)
  assert.ok(e instanceof FeroError)
  assert.equal(e.code, 'destroyed')
})

test('a claim answered done but skipped is no win: the barrier again, then the claim read again (pick 4)', async () => {
  const { s, g } = await server()
  const p = start(s, g)
  p.catch(() => undefined)
  const claimAsk = (): typeof s.got[number] | undefined => s.got.find((x) => !x.answered && x.ask.item?.kind === 'write' && x.ask.item.write.change.rows[1] === claimRow(H))
  for (let i = 0; i < 20 && claimAsk() === undefined; i++) {
    s.pump()
    await settle()
    g.answer()
    await settle()
    g.take()
    await settle()
  }
  // Another name's claim is in; this life's claim is answered skipped, as a repeat whose kept answer is gone.
  g.put(P, claimRow(H), { name: 'by-week' })
  s.reply(claimAsk() as typeof s.got[number], { code: 0, skipped: true })
  s.flush()
  await drive(s, g, [p])
  assert.equal(((await why(p)) as FeroError).code, 'config')
})

test('a home write answered done but skipped is written again, as often as it is: the barrier needs a version (pick 3)', async () => {
  const { s, g } = await server()
  const p = start(s, g)
  const homes = (): typeof s.got => s.got.filter((x) => x.ask.item?.kind === 'write' && x.ask.item.write.change.rows[1] === homeRow(NAME))
  // The first two home writes are answered skipped, one after the other.
  for (let i = 0; i < 2; i++) {
    s.pump()
    await settle()
    const home = homes()[i]
    assert.ok(home !== undefined && !home.answered, `home write ${i + 1} sent`)
    s.reply(home, { code: 0, skipped: true })
    s.flush()
    await settle()
  }
  await drive(s, g, [p])
  await p
  assert.equal(g.log.filter((x) => x === `write ${homeRow(NAME)}`).length, 1, 'the third home write, which the store judged')
  assert.equal(homes().length, 3)
})

test('the claim\'s write throwing what is not a FeroError ends the start with it, after one try (pick 4)', async () => {
  const { s, g } = await server()
  const write = s.client.write.bind(s.client)
  let claims = 0
  const boom = new TypeError('a fault in the client')
  s.client.write = (...a: Parameters<typeof write>): ReturnType<typeof write> => {
    if ((a[1] as readonly string[])[1] === claimRow(H)) {
      claims++
      throw boom
    }
    return write(...a)
  }
  const p = start(s, g)
  p.catch(() => undefined)
  await drive(s, g, [p])
  assert.equal(await why(p), boom)
  assert.equal(claims, 1)
})

test('the home slot is the slot of the name\'s text; the rows\' keys', () => {
  assert.equal(homeSlot('by-day'), slotOfText('by-day'))
  assert.equal(homeRow('by-day'), 'home:by-day')
  assert.equal(claimRow(0xabcn), 'claim:abc')
})
