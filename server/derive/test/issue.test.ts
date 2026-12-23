// R-issue and R-bare (server/derive/DESIGN.md 5.4; R1's picks in its 6.1): the deriver's issuer
// on the client's step object, against the client's scripted server. Each test names the rule it
// holds; tools/bite.mjs switches each off in turn and needs some test here red.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { type Got, MEMBERS, Script, opened, settle, settled } from '../../../client/test/script.ts'
import { type Opened } from '../../../client/src/index.ts'
import { type Resource, WRITE_MS } from '../../../client/src/client.ts'
import { type Ack, type Handle } from '../../../client/src/handle.ts'
import { GROUPS } from '../../../client/src/key.ts'
import { FROM, type Issued } from '../../../client/src/write.ts'
import { FeroError } from '../../../client/src/error.ts'
import { MARK_STREAM } from '../../../client/src/codec/record.ts'
import { slotOfText } from '../../../client/src/codec/slot.ts'
import { BARE_EVERY, DONE_PART, Issuer, Streams, WRITES_MAX, hid, joinRow, namePart, partitionOf, sid } from '../issue.ts'

/** The home slot the tests' lives use. */
const HOME = 4095

/** Keys of `totals` in distinct slots, none of them home. */
const KEYS: string[] = []
for (let i = 0, seen = new Set<number>([HOME]); KEYS.length < 4; i++) {
  const k = `o${i}`
  if (!seen.has(slotOfText(k))) {
    seen.add(slotOfText(k))
    KEYS.push(k)
  }
}
const [K0, K1, K2] = KEYS as [string, string, string]
const O0 = slotOfText(K0)
const O1 = slotOfText(K1)
const O2 = slotOfText(K2)

interface Life {
  name: string
  s: Script
  t: Opened
  target: Resource
  groups: Resource
  streams: Streams
  iss: Issuer
  ends: unknown[]
  said: string[]
}

/** The issuer's options but those a test gives. */
const issuer = (l: Omit<Life, 'iss'>, joined: readonly (readonly [number, number])[] = []): Issuer =>
  new Issuer({
    client: l.s.client, target: l.target, groups: l.groups, name: l.name, streams: l.streams, joined, home: HOME,
    end: (e) => { l.ends.push(e) }, say: (line) => { l.said.push(line) },
  })

/** A life of the reader `name` (`totals` by default) on the target `totals`, its target and `#groups` learned; the script answers each write unless `manual`. */
const life = async (o: { joined?: readonly (readonly [number, number])[], manual?: boolean, name?: string } = {}): Promise<Life> => {
  const s = new Script()
  const t = await opened(s, 'totals')
  s.auto.writes = o.manual !== true
  const target = s.client.resource('totals', ['a'])
  const groups = s.client.resource(GROUPS, ['a'])
  await go(s)
  const name = o.name ?? 'totals'
  const base = { name, s, t, target, groups, streams: new Streams(s.client, namePart(name)), ends: [], said: [] }
  return { ...base, iss: issuer(base, o.joined) }
}

/** Lets the client and the script go round until nothing more moves. */
const go = async (s: Script): Promise<void> => {
  for (let i = 0; i < 8; i++) {
    s.pump()
    await settle()
  }
}

/** The hook record `q` of source slot `s` runs with, as `fn(e)` gets it. */
const hookOf = (l: Life, s: number, q: number): object => ({ [FROM]: l.iss.begin(s, q) })

/** What one write ask is: a join, a marked write, a bare mark or a done mark (R5). */
type Sent = ['join', string, string] | ['write', number, bigint, bigint] | ['bare' | 'done', number, bigint, bigint]

const what = (s: Script, g: Got): Sent => {
  const a = g.ask
  const item = a.item
  if (item === null) throw new Error('a write ask with no item')
  if (item.kind === 'mark') return [(a.numbers.stream & (1n << 62n)) === 0n ? 'bare' : 'done', item.slot, a.numbers.number as bigint, a.numbers.stream]
  if (a.numbers.mark !== true) {
    assert.deepEqual(a.resource, s.idOf(GROUPS), 'an unmarked write goes to #groups')
    return ['join', item.write.change.rows[0] as string, item.write.change.rows[1] as string]
  }
  return ['write', slotOfText(item.write.change.rows[0] as string), a.numbers.number, a.numbers.stream]
}

/** The write asks sent from `from` on, done marks but with `dones`. */
const sent = (s: Script, from = 0, dones = false): Sent[] => s.got.slice(from).filter((g) => g.ask.kind === 'write').map((g) => what(s, g)).filter((x) => dones || x[0] !== 'done')

/** The done marks sent from `from` on: each its source slot and the record it names (R5). */
const donesSent = (s: Script, from = 0): [number, bigint][] =>
  sent(s, from, true).filter((x) => x[0] === 'done').map((x) => {
    assert.equal(x[1], HOME, 'a done mark goes to the home slot')
    assert.equal((x[2] as bigint) & 255n, 255n, 'a done mark is a bare mark\'s number')
    return [Number((x[3] as bigint) & 0xfffn), (x[2] as bigint) >> 8n]
  })

/** The write asks sent from `from` on, with their numbers before. */
const befores = (s: Script, from = 0): bigint[] =>
  s.got.slice(from).filter((g) => g.ask.kind === 'write' && g.ask.numbers.mark === true).map((g) => g.ask.numbers.before as bigint)

const H = namePart('totals')
const P = partitionOf('totals', H)

/** What a handle rejects with: it must have ended by now. */
const rejection = async (p: PromiseLike<unknown>): Promise<FeroError> => {
  assert.ok(await settled(p), 'the handle has not ended')
  try {
    await p
  } catch (e) {
    assert.ok(e instanceof FeroError, `not a FeroError: ${String(e)}`)
    return e
  }
  throw new Error('it resolved')
}

// ---- R-issue ----

test('the name part is FNV-1a 64 of the UTF-8, its low 50 bits since R5; the partition its lowercase hex (pick 3)', () => {
  // FNV-1a 64 of "a" is af63dc4c8601ec8c; of "" its offset basis, cbf29ce484222325.
  assert.equal(namePart('a'), 0xaf63dc4c8601ec8cn & ((1n << 50n) - 1n))
  assert.equal(namePart(''), 0xcbf29ce484222325n & ((1n << 50n) - 1n))
  // Of "by-day", 5e6fd6150fce07a7, whose bit 50 is set: the name part leaves it out.
  assert.equal(namePart('by-day'), 0x5e6fd6150fce07a7n & ((1n << 50n) - 1n))
  assert.notEqual(namePart('by-day'), 0x5e6fd6150fce07a7n & ((1n << 51n) - 1n))
  assert.notEqual(namePart('é'), namePart('e'), 'over the UTF-8')
  assert.equal(partitionOf('totals', 0x1fn), 'totals/1f')
  assert.equal(partitionOf('totals', 0xabcn), 'totals/abc')
  assert.equal(joinRow(3, 4095), 'j:3:4095')
  assert.throws(() => namePart('\ud800'), 'a name with no UTF-8 form')
})

test('a done stream is the source slot\'s stream with bit 62 set, which no reader stream has; form 5 reads it with bit 50 of the name part (R5, pick 2)', () => {
  assert.equal(hid(H, 5), sid(H, 5) | (1n << 62n))
  const by = namePart('by-day')
  assert.equal(sid(by, 4095) & (1n << 62n), 0n, 'a reader stream keeps bit 62 clear')
  assert.equal((hid(by, 7) & ~MARK_STREAM) >> 12n, by | DONE_PART, 'bits 12 to 62 of a done stream are the name part with bit 50 set')
  assert.throws(() => hid(H, 4096), RangeError)
})

test('a stream is bit 63, the name part, then the source slot (stream-numbers.1; E-61 key-slot, key-name)', async () => {
  assert.equal(sid(H, 5), MARK_STREAM | (H << 12n) | 5n)
  assert.notEqual(sid(namePart('totals'), 5), sid(namePart('counts'), 5), 'two names, two streams')
  assert.notEqual(sid(H, 5), sid(H, 6), 'two source slots, two streams')
  assert.throws(() => sid(H, 4096), RangeError)
  assert.throws(() => sid(H, -1), RangeError)
  const l = await life({ joined: [[5, O0], [6, O0]] })
  l.t.set([K0], 1, { from: hookOf(l, 5, 1) })
  l.t.set([K0, 'n'], 2, { from: hookOf(l, 6, 1) })
  await go(l.s)
  assert.deepEqual(sent(l.s).map((x) => x[3]), [sid(H, 5), sid(H, 6)], 'each source slot writes on its own stream')
  assert.deepEqual(l.ends, [])
})

test('a write\'s number is seq × 256 + w, w counted per record and output slot (srchi-marks.9)', async () => {
  const l = await life({ joined: [[2, O0], [2, O1]] })
  const e = hookOf(l, 2, 3)
  l.t.set([K0], 1, { from: e })
  l.t.set([K0, 'a'], 2, { from: e })
  l.t.set([K1], 3, { from: e })
  l.t.set([K0, 'b'], 4, { from: e })
  l.iss.end()
  await go(l.s)
  assert.deepEqual(sent(l.s).map((x) => [x[0], x[1], x[2]]), [
    ['write', O0, 3n * 256n + 0n], ['write', O0, 3n * 256n + 1n], ['write', O1, 3n * 256n + 0n], ['write', O0, 3n * 256n + 2n],
  ])
  // The next record starts its count again.
  const n = l.s.got.length
  l.t.set([K0], 5, { from: hookOf(l, 2, 4) })
  await go(l.s)
  assert.deepEqual(sent(l.s, n).map((x) => x[2]), [4n * 256n])
  assert.equal(l.iss.counts.writes, 5)
})

test('the 257th write of one record to one output slot is refused too-many-outputs where issued, nothing sent (srchi-marks.10)', async () => {
  const l = await life({ joined: [[2, O0], [2, O1]] })
  const e = hookOf(l, 2, 9)
  const hs: Handle<Ack>[] = []
  for (let i = 0; i < WRITES_MAX; i++) hs.push(l.t.set([K0, `f${i}`], i, { from: e }))
  const over = l.t.set([K0, 'over'], 1, { from: e })
  // Another output slot keeps its own count.
  l.t.set([K1], 1, { from: e })
  await go(l.s)
  const err = await rejection(over)
  assert.deepEqual([err.code, err.outcome], ['too-many-outputs', 'refused'])
  const s = sent(l.s)
  assert.equal(s.length, WRITES_MAX + 1)
  assert.deepEqual(s[WRITES_MAX - 1]?.slice(0, 3), ['write', O0, 9n * 256n + 255n], 'w runs 0 to 255')
  assert.deepEqual(s[WRITES_MAX]?.slice(0, 3), ['write', O1, 9n * 256n])
  assert.ok(!s.some((x) => x[0] === 'write' && x[2] === 10n * 256n), 'nothing runs into the next record\'s numbers')
  assert.deepEqual(l.ends, [], 'the cap\'s refusal is fn\'s to handle; the life goes on')
})

test('past seq 2^45 a number passes 2^53 and stays exact, a write\'s and a bare mark\'s (the pair form)', async () => {
  const l = await life({ joined: [[1, O0]] })
  const q = 2 ** 45 + 3
  const e = hookOf(l, 1, q)
  l.t.set([K0], 1, { from: e })
  l.t.set([K0, 'x'], 2, { from: e })
  l.iss.end()
  await go(l.s)
  l.iss.ran(1, q, true)
  await go(l.s)
  const Q = BigInt(q) * 256n
  assert.ok(Q > BigInt(Number.MAX_SAFE_INTEGER))
  assert.deepEqual(sent(l.s).map((x) => [x[0], x[1], x[2]]), [['write', O0, Q], ['write', O0, Q + 1n], ['bare', HOME, Q + 255n]])
  assert.throws(() => l.iss.begin(1, 2 ** 53), RangeError, 'a sequence past 2^53 - 1 is refused where begun')
  assert.throws(() => l.iss.begin(1, 0), RangeError, 'sequences start at 1')
})

test('a write to a slot not joined waits for its join; at its done a bare mark for the record before, then the writes, in order (joined-slots.1)', async () => {
  const l = await life({ manual: true })
  const e = hookOf(l, 4, 7)
  const a = l.t.set([K0], 1, { from: e })
  const b = l.t.set([K0, 'n'], 2, { from: e })
  await go(l.s)
  assert.deepEqual(sent(l.s), [['join', P, joinRow(4, O0)]], 'only the join goes')
  assert.equal(l.iss.joined(4, O0), false)
  assert.equal(l.iss.joined(4, HOME), true, 'home is joined for every source slot, before any write')
  const join = l.s.got.find((g) => g.ask.kind === 'write') as Got
  const g0 = l.s.got.length
  let done = false
  void l.iss.settled().then(() => { done = true })
  await go(l.s)
  assert.equal(done, false, 'the next record waits for the join\'s answer')
  l.s.reply(join, { code: 0, version: { epoch: 0, seq: 1 } })
  l.s.flush()
  await go(l.s)
  assert.equal(done, true)
  assert.equal(l.iss.joined(4, O0), true)
  assert.deepEqual(sent(l.s, g0).map((x) => [x[0], x[1], x[2]]), [['bare', O0, 6n * 256n + 255n], ['write', O0, 7n * 256n], ['write', O0, 7n * 256n + 1n]])
  assert.deepEqual(befores(l.s, g0), [0n, 6n * 256n + 255n, 7n * 256n], 'each chained behind the last, from 0 in a new life')
  assert.equal(l.iss.counts.joins, 1)
  for (const g of l.s.got.slice(g0)) l.s.reply(g, g.ask.item?.kind === 'mark' ? { code: 0 } : { code: 0, version: { epoch: 0, seq: 2 } })
  l.s.flush()
  await go(l.s)
  assert.ok((await a).key !== undefined)
  assert.ok((await b).key !== undefined)
  assert.deepEqual(l.ends, [])
})

test('a join for record 1 sends no bare mark: record 0 is none; the join\'s value names both slots (joined-slots.1)', async () => {
  const l = await life()
  l.t.set([K1], 1, { from: hookOf(l, 0, 1) })
  await go(l.s)
  assert.deepEqual(sent(l.s).map((x) => [x[0], x[1], x[2]]), [['join', P, joinRow(0, O1)], ['write', O1, 256n]])
  const j = l.s.got.find((g) => g.ask.kind === 'write')?.ask.item
  assert.deepEqual(j?.kind === 'write' ? j.write.change.value : null, { s: 0, o: O1 })
})

test('one join per slot: later writes from the same source slot wait behind it, other source slots join on their own (joined-slots.1)', async () => {
  const l = await life({ manual: true })
  l.t.set([K0], 1, { from: hookOf(l, 4, 2) })
  l.iss.end()
  // The next record of slot 4 runs while the join is out: its write waits too.
  l.t.set([K0, 'n'], 2, { from: hookOf(l, 4, 3) })
  l.t.set([K0], 3, { from: hookOf(l, 5, 1) })
  await go(l.s)
  assert.deepEqual(sent(l.s), [['join', P, joinRow(4, O0)], ['join', P, joinRow(5, O0)]])
  const [j4] = l.s.got.filter((g) => g.ask.kind === 'write') as [Got]
  const g0 = l.s.got.length
  l.s.reply(j4, { code: 0, version: { epoch: 0, seq: 1 } })
  l.s.flush()
  await go(l.s)
  assert.deepEqual(sent(l.s, g0).map((x) => [x[0], x[1], x[2]]), [['bare', O0, 1n * 256n + 255n], ['write', O0, 2n * 256n], ['write', O0, 3n * 256n]])
})

test('a join that fails ends the life with its error, and the writes behind it reject with it (joined-slots.1, derive-loop.9)', async () => {
  const l = await life({ manual: true })
  const a = l.t.set([K0], 1, { from: hookOf(l, 4, 2) })
  const settledP = l.iss.settled()
  settledP.catch(() => undefined)
  await go(l.s)
  const [j] = l.s.got.filter((g) => g.ask.kind === 'write') as [Got]
  l.s.reply(j, { code: 50 })
  l.s.flush()
  await go(l.s)
  assert.equal(l.ends.length, 1)
  assert.equal((l.ends[0] as FeroError).code, 'conflict')
  assert.equal((await rejection(a)).code, 'conflict')
  assert.equal((await rejection(settledP)).code, 'conflict', 'the loop learns the life ended')
  assert.equal(l.iss.stopped, true)
  assert.equal(sent(l.s).filter((x) => x[0] !== 'join').length, 0, 'nothing more is sent')
})

test('a from after its record\'s fn settled, of a record before, or on another resource, is refused bad-arg where issued', async () => {
  const l = await life({ joined: [[1, O0]] })
  const e = hookOf(l, 1, 1)
  l.iss.end()
  const late = l.t.set([K0], 1, { from: e })
  const e2 = hookOf(l, 1, 2)
  const old = l.t.set([K0], 1, { from: e })
  const other = await opened(l.s, 'orders')
  const wrong = other.set(['k'], 1, { from: e2 })
  await go(l.s)
  for (const h of [late, old, wrong]) assert.equal((await rejection(h)).code, 'bad-arg')
  assert.deepEqual(sent(l.s), [], 'nothing sent')
  // The running record's hook still takes writes.
  l.t.set([K0], 1, { from: e2 })
  await go(l.s)
  assert.equal(sent(l.s).length, 1)
})

test('a new life keeps each stream, under the same id, and names 0 before its first write to each slot (pick 4; stream-numbers.3)', async () => {
  const l = await life({ joined: [[3, O0]] })
  l.t.set([K0], 1, { from: hookOf(l, 3, 5) })
  l.iss.end()
  await go(l.s)
  assert.throws(() => issuer(l, [[3, O0]]), /once the one before has stopped/)
  l.iss.stop(new Error('the life ends'))
  const g0 = l.s.got.length
  const next = issuer(l, [[3, O0]])
  l.t.set([K0], 1, { from: { [FROM]: next.begin(3, 5) } })
  l.t.set([K0, 'n'], 1, { from: { [FROM]: next.begin(3, 6) } })
  await go(l.s)
  const asks = l.s.got.slice(g0).filter((g) => g.ask.kind === 'write')
  assert.deepEqual(asks.map((g) => [g.ask.numbers.stream, g.ask.numbers.number, g.ask.numbers.before]),
    [[sid(H, 3), 5n * 256n, 0n], [sid(H, 3), 6n * 256n, 5n * 256n]])
})

test('a refusal on the row that nobody awaited prints one line, once; the life goes on (derive-loop.3)', async () => {
  const l = await life({ joined: [[1, O0], [1, O1]], manual: true })
  const e = hookOf(l, 1, 1)
  const quiet = l.t.set([K0, 'n'], 1, { from: e })
  const heard = l.t.set([K1, 'n'], 1, { from: e })
  let caught: unknown = null
  heard.then(undefined, (x: unknown) => { caught = x })
  await go(l.s)
  for (const g of l.s.got.filter((x) => x.ask.kind === 'write')) l.s.reply(g, { code: 15 })
  l.s.flush()
  await go(l.s)
  assert.equal(l.said.length, 1, 'one line, for the write nobody awaited')
  assert.match(l.said[0] as string, /^fero: derive totals: a marked write to totals at .+ was refused absent-row, and nothing awaited it; the loop goes on$/)
  assert.ok(l.said[0]?.includes(K0))
  assert.equal((caught as FeroError).code, 'absent-row', 'the awaited one rejects, and prints nothing')
  assert.equal(quiet.settled, true)
  assert.deepEqual(l.ends, [], 'the life goes on')
  await go(l.s)
  assert.equal(l.said.length, 1, 'once')
})

test('a shape check\'s bad-shape is a refusal on the row since V5-50: it rejects, prints if nobody awaited it, and the life goes on (srchi-marks.6; pick 8)', async () => {
  const l = await life({ joined: [[1, O0], [1, O1]], manual: true })
  const e = hookOf(l, 1, 1)
  const quiet = l.t.set([K0, 'n', 'x'], 1, { from: e })
  const heard = l.t.set([K1, 'n', 'x'], 1, { from: e })
  let caught: unknown = null
  heard.then(undefined, (x: unknown) => { caught = x })
  await go(l.s)
  for (const g of l.s.got.filter((x) => x.ask.kind === 'write')) l.s.reply(g, { code: 5 })
  l.s.flush()
  await go(l.s)
  assert.deepEqual(l.ends, [], 'the life goes on: the refusal was logged and raised the mark')
  assert.equal(l.iss.stopped, false)
  assert.equal(l.said.length, 1, 'one line, for the write nobody awaited')
  assert.match(l.said[0] as string, /^fero: derive totals: a marked write to totals at .+ was refused bad-shape, and nothing awaited it; the loop goes on$/)
  assert.equal((caught as FeroError).code, 'bad-shape', 'the awaited one rejects, and prints nothing')
  assert.equal(quiet.settled, true)
})

test('shape-rule.2\'s bad-key and sparse-hole are refusals on the row since V5-59: each rejects, and the life goes on (srchi-marks.6; pick 8)', async () => {
  for (const [code, name] of [[3, 'bad-key'], [17, 'sparse-hole']] as const) {
    const l = await life({ joined: [[1, O0]], manual: true })
    const heard = l.t.set([K0, 'n', 'x'], 1, { from: hookOf(l, 1, 1) })
    let caught: unknown = null
    heard.then(undefined, (x: unknown) => { caught = x })
    await go(l.s)
    for (const g of l.s.got.filter((x) => x.ask.kind === 'write')) l.s.reply(g, { code })
    l.s.flush()
    await go(l.s)
    assert.deepEqual(l.ends, [], `the life goes on: the ${name} was logged and raised the mark`)
    assert.equal(l.iss.stopped, false)
    assert.equal((caught as FeroError).code, name)
  }
})

test('a refusal that leaves no record, or a bare mark\'s failure, ends the life (derive-loop.9; pick 8)', async () => {
  const l = await life({ joined: [[1, O0]], manual: true })
  const a = l.t.set([K0], 1, { from: hookOf(l, 1, 1) })
  a.then(undefined, () => undefined)
  await go(l.s)
  l.s.reply(l.s.last(), { code: 51 })
  l.s.flush()
  await go(l.s)
  assert.equal((l.ends[0] as FeroError).code, 'fenced')
  assert.deepEqual(l.said, [], 'not printed: the life ends instead')
  assert.equal(l.iss.stopped, true)
  // A bare mark's failure.
  const m = await life({ manual: true })
  m.iss.ran(2, 1, true)
  await go(m.s)
  assert.deepEqual(sent(m.s).map((x) => [x[0], x[1], x[2]]), [['bare', HOME, 256n + 255n]])
  m.s.reply(m.s.last(), { code: 5 })
  m.s.flush()
  await go(m.s)
  assert.equal((m.ends[0] as FeroError).code, 'bad-shape')
})

test('stop: writes waiting behind a join reject with its error; nothing more is issued, the hook refuses (pick 10)', async () => {
  const l = await life({ manual: true })
  const e = hookOf(l, 4, 2)
  const a = l.t.set([K0], 1, { from: e })
  await go(l.s)
  const [j] = l.s.got.filter((g) => g.ask.kind === 'write') as [Got]
  const why = new Error('stopped')
  l.iss.stop(why)
  l.s.reply(j, { code: 0, version: { epoch: 0, seq: 1 } })
  l.s.flush()
  await go(l.s)
  await assert.rejects(Promise.resolve(a), (x: unknown) => x === why)
  assert.equal(sent(l.s).length, 1, 'only the join was sent')
  assert.equal((await rejection(l.t.set([K0], 1, { from: e }))).code, 'bad-arg')
  l.iss.ran(4, 2, true)
  await go(l.s)
  assert.equal(sent(l.s).length, 1, 'no bare mark after a stop')
  assert.deepEqual(l.ends, [], 'a stop from the loop is not reported back to it')
})

test('the client\'s own refusals of a write never sent, timeout and destroyed, end the life: its number is a hole (derive-loop.9; pick 8)', async () => {
  // Every link down and never up again: the write is never sent, and times out.
  const l = await life({ joined: [[1, O0]], manual: true })
  for (const a of MEMBERS) {
    l.s.hold.add(a)
    l.s.drop(l.s.linkTo(a))
  }
  const a = l.t.set([K0], 1, { from: hookOf(l, 1, 3) })
  a.then(undefined, () => undefined)
  await go(l.s)
  l.s.tick(WRITE_MS + 1)
  await go(l.s)
  assert.deepEqual([(await rejection(a)).code, (await rejection(a)).outcome], ['timeout', 'refused'])
  assert.equal((l.ends[0] as FeroError | undefined)?.code, 'timeout', 'the life ends')
  assert.deepEqual(l.said, [])
  // The resource destroyed before a copy left.
  const d = await life({ joined: [[1, O0]], manual: true })
  const b = d.t.set([K0], 1, { from: hookOf(d, 1, 3) })
  b.then(undefined, () => undefined)
  await d.t.destroy()
  await go(d.s)
  assert.equal((await rejection(b)).code, 'destroyed')
  assert.equal((d.ends[0] as FeroError | undefined)?.code, 'destroyed', 'the life ends')
  assert.deepEqual(d.said, [])
})

test('a refusal that leaves no record ends the life: wrong-cluster and a not-now code, as fenced does (derive-loop.9; pick 8)', async () => {
  for (const code of [124, 72]) {
    const l = await life({ joined: [[1, O0]], manual: true })
    const a = l.t.set([K0], 1, { from: hookOf(l, 1, 1) })
    a.then(undefined, () => undefined)
    await go(l.s)
    l.s.reply(l.s.last(), { code })
    l.s.flush()
    await go(l.s)
    assert.equal(l.ends.length, 1, `code ${code} ends the life`)
    assert.deepEqual(l.said, [])
  }
})

test('writes a join released that are not yet sent when the life ends reject with its error (pick 10)', async () => {
  const l = await life({ manual: true })
  const e = hookOf(l, 4, 7)
  const a = l.t.set([K0], 1, { from: e })
  const b = l.t.set([K0, 'n'], 2, { from: e })
  await go(l.s)
  const [j] = l.s.got.filter((g) => g.ask.kind === 'write') as [Got]
  // The target goes while the join is out: the join's bare mark is refused at issue, and the life ends.
  await l.t.destroy()
  l.s.reply(j, { code: 0, version: { epoch: 0, seq: 1 } })
  l.s.flush()
  await go(l.s)
  const why = l.ends[0]
  assert.equal((why as FeroError | undefined)?.code, 'destroyed')
  assert.equal(await rejection(a), why, 'the life\'s own error')
  assert.equal(await rejection(b), why)
})

test('the partition is the target\'s, the name part the reader\'s; a record\'s hook ends when the next begins', async () => {
  const l = await life({ name: 'by-user' })
  const e1 = hookOf(l, 2, 1)
  const e2 = hookOf(l, 2, 2)
  const old = l.t.set([K0], 1, { from: e1 })
  l.t.set([K0], 2, { from: e2 })
  await go(l.s)
  assert.equal((await rejection(old)).code, 'bad-arg', 'record 1\'s hook, after record 2 began')
  assert.deepEqual(sent(l.s).map((x) => x.slice(0, 3)), [['join', `totals/${namePart('by-user').toString(16)}`, joinRow(2, O0)], ['bare', O0, 256n + 255n], ['write', O0, 2n * 256n]])
  assert.equal(sent(l.s)[2]?.[3], sid(namePart('by-user'), 2))
  assert.deepEqual(l.ends, [])
})

test('after a stop: a write already sent still ends at its answer, a refusal prints nothing, and settled() rejects with the stop\'s error', async () => {
  const l = await life({ joined: [[1, O0]], manual: true })
  const a = l.t.set([K0], 1, { from: hookOf(l, 1, 1) })
  a.then(undefined, () => undefined)
  await go(l.s)
  const w = l.s.last()
  const why = new Error('stopped')
  l.iss.stop(why)
  l.s.reply(w, { code: 15 })
  l.s.flush()
  await go(l.s)
  assert.equal((await rejection(a)).code, 'absent-row')
  assert.deepEqual(l.said, [])
  await assert.rejects(l.iss.settled(), (x: unknown) => x === why)
})

// ---- R-bare ----

test('caught up, a record that wrote nothing to a joined slot or home gives each a bare mark (q, 255) (derive-loop.4)', async () => {
  const l = await life({ joined: [[1, O0], [1, O1]] })
  l.t.set([K0], 1, { from: hookOf(l, 1, 4) })
  l.iss.end()
  await go(l.s)
  const g0 = l.s.got.length
  l.iss.ran(1, 4, true)
  await go(l.s)
  const bares = sent(l.s, g0)
  assert.deepEqual(bares.map((x) => [x[0], x[1], x[2]]).sort(), [['bare', HOME, 4n * 256n + 255n], ['bare', O1, 4n * 256n + 255n]].sort(),
    'O0, which the record wrote, gets none')
  assert.ok(bares.every((x) => x[3] === sid(H, 1)))
  // The same record again gives nothing more: each slot's last number is there already.
  const g1 = l.s.got.length
  l.iss.ran(1, 4, true)
  await go(l.s)
  assert.deepEqual(sent(l.s, g1), [])
  assert.equal(l.iss.counts.bares, 2)
  assert.deepEqual(l.ends, [])
})

test('once caught up, every source slot this life ran gets its bare marks, each at its last record, not the last record\'s slot alone (derive-loop.4; 2.5)', async () => {
  const l = await life({ joined: [[1, O0], [2, O1]] })
  // Slot 1's last record runs while the reader is behind: nothing is due yet.
  l.iss.ran(1, 3, false)
  await go(l.s)
  assert.deepEqual(sent(l.s), [])
  // Slot 2's record runs with the queue empty: both slots' idle outputs get their marks.
  l.iss.ran(2, 5, true)
  await go(l.s)
  const got = sent(l.s).map((x) => [x[0], x[1], x[2], x[3]])
  const want = [['bare', HOME, 5n * 256n + 255n, sid(H, 2)], ['bare', O1, 5n * 256n + 255n, sid(H, 2)], ['bare', HOME, 3n * 256n + 255n, sid(H, 1)], ['bare', O0, 3n * 256n + 255n, sid(H, 1)]]
  const key = (x: unknown[]): string => x.map(String).join()
  assert.deepEqual(got.map(key).sort(), want.map(key).sort())
  assert.deepEqual(l.ends, [])
})

test('caught up, a slot whose write was open at the last pass gets its bare mark when that write is answered (derive-loop.4; 2.5)', async () => {
  const l = await life({ joined: [[1, O0]], manual: true })
  l.t.set([K0], 1, { from: hookOf(l, 1, 2) })
  l.iss.end()
  await go(l.s)
  const w = l.s.last()
  const ga = l.s.got.length
  l.iss.ran(1, 2, true)
  l.iss.ran(1, 3, true)
  await go(l.s)
  assert.ok(!sent(l.s, ga).some((x) => x[1] === O0), 'O0\'s write is open at both passes')
  for (const g of l.s.got.slice(ga)) l.s.reply(g, { code: 0 })
  const g0 = l.s.got.length
  // No record comes after: the answer alone must bring O0's mark for record 3.
  l.s.reply(w, { code: 0, version: { epoch: 0, seq: 1 } })
  l.s.flush()
  await go(l.s)
  assert.deepEqual(sent(l.s, g0).map((x) => [x[0], x[1], x[2]]), [['bare', O0, 3n * 256n + 255n]])
  assert.deepEqual(l.ends, [])
})

test('a slot whose write is answered while the reader is behind gets its bare mark at the next caught-up pass (derive-loop.4; 2.5)', async () => {
  const l = await life({ joined: [[1, O0], [2, O1]], manual: true })
  l.t.set([K0], 1, { from: hookOf(l, 1, 2) })
  l.iss.end()
  await go(l.s)
  const w = l.s.last()
  const ga = l.s.got.length
  l.iss.ran(1, 2, true)
  l.iss.ran(1, 3, true)
  await go(l.s)
  assert.ok(!sent(l.s, ga).some((x) => x[1] === O0), 'O0\'s write is open at both passes')
  // Slot 2 runs behind; the write is answered then.
  l.iss.ran(2, 5, false)
  for (const g of l.s.got.slice(ga)) l.s.reply(g, { code: 0 })
  l.s.reply(w, { code: 0, version: { epoch: 0, seq: 1 } })
  l.s.flush()
  await go(l.s)
  assert.ok(!sent(l.s, ga).some((x) => x[1] === O0), 'behind, no pass yet')
  const g0 = l.s.got.length
  l.iss.ran(2, 6, true)
  await go(l.s)
  assert.ok(sent(l.s, g0).some((x) => x[0] === 'bare' && x[1] === O0 && x[2] === 3n * 256n + 255n), 'caught up, slot 1 is passed again')
  assert.deepEqual(l.ends, [])
})

test('behind, an idle joined slot gets a bare mark only once 64 records have run since its last (derive-loop.4; pick 9)', async () => {
  const l = await life({ joined: [[1, O0]] })
  for (let q = 1; q < BARE_EVERY; q++) l.iss.ran(1, q, false)
  await go(l.s)
  assert.deepEqual(sent(l.s), [], '63 records, none')
  l.iss.ran(1, BARE_EVERY, false)
  await go(l.s)
  assert.deepEqual(sent(l.s).map((x) => [x[0], x[1], x[2]]).sort(), [['bare', HOME, 64n * 256n + 255n], ['bare', O0, 64n * 256n + 255n]].sort())
  // A write resets the count for its slot only.
  const g0 = l.s.got.length
  l.t.set([K0], 1, { from: hookOf(l, 1, 65) })
  l.iss.end()
  await go(l.s)
  l.iss.ran(1, 65, false)
  for (let q = 66; q < 65 + BARE_EVERY; q++) l.iss.ran(1, q, false)
  await go(l.s)
  assert.deepEqual(sent(l.s, g0).map((x) => [x[0], x[1], x[2]]), [['write', O0, 65n * 256n], ['bare', HOME, 128n * 256n + 255n]])
  assert.deepEqual(l.ends, [])
})

test('a slot with a write of its stream unanswered, or not joined, gets no bare mark (derive-loop.4; pick 9)', async () => {
  const l = await life({ joined: [[1, O0]], manual: true })
  l.t.set([K0], 1, { from: hookOf(l, 1, 2) })
  l.iss.end()
  await go(l.s)
  const w = l.s.last()
  const g0 = l.s.got.length
  l.iss.ran(1, 2, true)
  l.iss.ran(1, 3, true)
  await go(l.s)
  assert.deepEqual(sent(l.s, g0).map((x) => [x[0], x[1], x[2]]), [['bare', HOME, 2n * 256n + 255n], ['bare', HOME, 3n * 256n + 255n]],
    'O0\'s write is out; O1 and O2 are not joined')
  for (const g of l.s.got.slice(g0)) l.s.reply(g, { code: 0 })
  l.s.reply(w, { code: 0, version: { epoch: 0, seq: 1 } })
  l.s.flush()
  await go(l.s)
  const g1 = l.s.got.length
  l.iss.ran(1, 4, true)
  await go(l.s)
  assert.deepEqual(sent(l.s, g1).map((x) => [x[0], x[1], x[2]]).sort(), [['bare', HOME, 4n * 256n + 255n], ['bare', O0, 4n * 256n + 255n]].sort(),
    'answered, O0 is idle again')
  assert.ok(!sent(l.s).some((x) => x[0] === 'bare' && x[1] === O2))
  assert.deepEqual(l.ends, [])
})

test('a slot whose write was refused on the row is idle again: it gets bare marks (derive-loop.4)', async () => {
  const l = await life({ joined: [[1, O0]], manual: true })
  const a = l.t.set([K0], 1, { from: hookOf(l, 1, 2) })
  a.then(undefined, () => undefined)
  l.iss.end()
  await go(l.s)
  l.s.reply(l.s.last(), { code: 50 })
  l.s.flush()
  await go(l.s)
  assert.equal((await rejection(a)).code, 'conflict')
  const g0 = l.s.got.length
  l.iss.ran(1, 3, true)
  await go(l.s)
  assert.deepEqual(sent(l.s, g0).map((x) => [x[0], x[1], x[2]]).sort(), [['bare', HOME, 3n * 256n + 255n], ['bare', O0, 3n * 256n + 255n]].sort())
  assert.deepEqual(l.ends, [])
})

test('a bare mark names the record fn ran, never a newer one queued (derive-loop.5)', async () => {
  const l = await life({ joined: [[1, O0]] })
  l.iss.queued(1, 10)
  l.iss.ran(1, 5, true)
  await go(l.s)
  assert.deepEqual(sent(l.s).map((x) => [x[1], x[2]]).sort(), [[HOME, 5n * 256n + 255n], [O0, 5n * 256n + 255n]].sort())
  assert.deepEqual(l.ends, [])
})

test('a life with no home slot, as joined-slots.2 switched off leaves it, bare-marks only its joined slots', async () => {
  const l = await life({ joined: [[1, O0]] })
  l.iss.stop(new Error('replaced'))
  const none = new Issuer({
    client: l.s.client, target: l.target, groups: l.groups, name: l.name, streams: l.streams, joined: [[1, O0]], home: null,
    end: (e) => { l.ends.push(e) }, say: (line) => { l.said.push(line) },
  })
  none.ran(1, 5, true)
  none.ran(2, 5, true)
  await go(l.s)
  assert.deepEqual(sent(l.s).map((x) => [x[0], x[1], x[2]]), [['bare', O0, 5n * 256n + 255n]], 'no home, and nothing for a source slot with no join')
  assert.equal(none.joined(1, HOME), false)
  assert.deepEqual(l.ends, [])
})

// ---- R-done (R5, the page's 6.5 pick 2) ----

test('caught up, a done mark names the last record run once each of its writes is answered, on its done stream at home (derive-loop.1; R5)', async () => {
  const l = await life({ joined: [[1, O0]], manual: true })
  l.t.set([K0], 1, { from: hookOf(l, 1, 3) })
  l.iss.end()
  await go(l.s)
  const w = l.s.last()
  const ga = l.s.got.length
  l.iss.ran(1, 3, true)
  await go(l.s)
  assert.deepEqual(donesSent(l.s), [], 'record 3\'s write is open: no done mark yet')
  for (const g of l.s.got.slice(ga)) l.s.reply(g, { code: 0 })
  l.s.reply(w, { code: 0, version: { epoch: 0, seq: 1 } })
  l.s.flush()
  await go(l.s)
  assert.deepEqual(donesSent(l.s), [[1, 3n]], 'at its answer, with no record after it')
  const done = l.s.got.find((g) => g.ask.numbers.stream === hid(H, 1))
  assert.equal(done?.ask.numbers.before, 0n, 'a life\'s first done mark names 0 before it')
  assert.equal(l.iss.counts.dones, 1)
  assert.deepEqual(l.ends, [])
})

test('a done mark names the record below the slot\'s lowest record with a write unanswered; a refusal on the row is an answer (derive-loop.1; R5)', async () => {
  const l = await life({ joined: [[1, O0]], manual: true })
  l.t.set([K0], 1, { from: hookOf(l, 1, 2) }).then(undefined, () => undefined)
  l.iss.end()
  await go(l.s)
  const w2 = l.s.last()
  l.iss.ran(1, 2, false)
  l.t.set([K0], 2, { from: hookOf(l, 1, 3) }).then(undefined, () => undefined)
  l.iss.end()
  await go(l.s)
  const w3 = l.s.last()
  l.s.reply(w3, { code: 0, version: { epoch: 0, seq: 2 } })
  l.s.flush()
  l.iss.ran(1, 3, true)
  await go(l.s)
  assert.deepEqual(donesSent(l.s), [], 'record 2\'s write is open: record 1 at most, which this life did not run, so none')
  const g0 = l.s.got.length
  l.s.reply(w2, { code: 50 })
  l.s.flush()
  await go(l.s)
  assert.deepEqual(donesSent(l.s, g0), [[1, 3n]], 'record 2\'s write refused on the row: records 2 and 3 are done')
  assert.deepEqual(l.ends, [])
})

test('behind, a done mark goes once 64 records have run since the last; caught up, every owed slot\'s at once (R5)', async () => {
  const l = await life()
  for (let q = 1; q < BARE_EVERY; q++) l.iss.ran(1, q, false)
  l.iss.ran(2, 5, false)
  await go(l.s)
  assert.deepEqual(donesSent(l.s), [])
  l.iss.ran(1, BARE_EVERY, false)
  await go(l.s)
  assert.deepEqual(donesSent(l.s), [[1, BigInt(BARE_EVERY)]])
  const g0 = l.s.got.length
  l.iss.ran(1, BARE_EVERY + 1, true)
  await go(l.s)
  const key = (x: [number, bigint]): string => `${x[0]}/${x[1]}`
  assert.deepEqual(donesSent(l.s, g0).map(key).sort(), [[1, BigInt(BARE_EVERY + 1)], [2, 5n]].map((x) => key(x as [number, bigint])).sort(), 'slot 2 ran behind: its mark goes at the caught-up pass')
  assert.deepEqual(l.ends, [])
})
