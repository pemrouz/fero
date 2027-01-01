// R-issue and R-done (server/derive/DESIGN.md 5.4): the deriver's issuer on the client's step
// object, against the client's scripted server. Each test names the rule it holds;
// tools/bite.mjs switches each off in turn and needs some test here red.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { fails, MEMBERS, opened, Script, settle, type Got } from '../../../client/test/script.ts'
import { type Opened } from '../../../client/src/index.ts'
import { type Resource } from '../../../client/src/opens.ts'
import { WRITE_MS } from '../../../client/src/attempts.ts'
import { type Ack, type Handle } from '../../../client/src/handle.ts'
import { FROM } from '../../../client/src/write.ts'
import { FeroError } from '../../../client/src/error.ts'
import { MARK_STREAM } from '../../../client/src/codec/record.ts'
import { slotOfText } from '../../../client/src/codec/slot.ts'
import { DONE_EVERY, DONE_PART, Issuer, OutStreams, WRITES_MAX, hid, homeSlot, namePart, sid } from '../issue.ts'

const NAME = 'totals'
const HOME = homeSlot(NAME)

/** Keys of `totals` in distinct slots, none of them home. */
const KEYS: string[] = []
for (let i = 0, seen = new Set<number>([HOME]); KEYS.length < 2; i++) {
  const k = `o${i}`
  if (!seen.has(slotOfText(k))) {
    seen.add(slotOfText(k))
    KEYS.push(k)
  }
}
const [K0, K1] = KEYS as [string, string]
const O0 = slotOfText(K0)
const O1 = slotOfText(K1)

interface Life {
  name: string
  s: Script
  t: Opened
  target: Resource
  streams: OutStreams
  iss: Issuer
  ends: unknown[]
  said: string[]
}

const issuer = (l: Omit<Life, 'iss'>): Issuer =>
  new Issuer({ client: l.s.client, target: l.target, name: l.name, streams: l.streams, end: (e) => { l.ends.push(e) }, say: (line) => { l.said.push(line) } })

/** A life of the reader `name` on the target `totals`, learned; the script answers each write unless `manual`. */
const life = async (o: { manual?: boolean, name?: string } = {}): Promise<Life> => {
  const s = new Script()
  const t = await opened(s, 'totals')
  s.auto.writes = o.manual !== true
  const target = s.client.resource('totals', ['a'])
  await go(s)
  const name = o.name ?? NAME
  const base = { name, s, t, target, streams: new OutStreams(s.client, namePart(name)), ends: [], said: [] }
  return { ...base, iss: issuer(base) }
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

/** One marked ask: a write or a done mark, its output slot, its number and its stream. */
type Sent = ['write' | 'done', number, bigint, bigint]

const what = (g: Got): Sent => {
  const { item, numbers } = g.ask
  if (item === null) throw new Error('a write ask with no item')
  assert.equal(numbers.mark, true, 'a deriver sends marked asks alone')
  const slot = item.kind === 'mark' ? item.slot : slotOfText(item.write.change.rows[0] as string)
  assert.equal(item.kind === 'mark', (numbers.stream & (1n << 62n)) !== 0n, 'bare marks go on done streams, and only they')
  return [item.kind === 'mark' ? 'done' : 'write', slot, numbers.number as bigint, numbers.stream]
}

const asks = (s: Script, from = 0): Got[] => s.got.slice(from).filter((g) => g.ask.kind === 'write')

/** The marked writes sent from `from` on. */
const sent = (s: Script, from = 0): Sent[] => asks(s, from).map(what).filter((x) => x[0] === 'write')

/** The done marks sent from `from` on: each its source slot and the record it names. */
const donesSent = (s: Script, from = 0): [number, bigint][] =>
  asks(s, from).map(what).filter((x) => x[0] === 'done').map((x) => {
    assert.equal(x[1], HOME, 'a done mark goes to the home slot')
    assert.equal(x[2] & 255n, 255n, 'a done mark is a bare mark\'s number')
    return [Number(x[3] & 0xfffn), x[2] >> 8n]
  })

/** Answers the asks sent from `from` on and not yet answered: each write done, or refused with `code`. */
const answer = async (l: Life, from = 0, code = 0): Promise<void> => {
  for (const g of asks(l.s, from).filter((x) => !x.answered)) {
    l.s.reply(g, code !== 0 || g.ask.item?.kind === 'mark' ? { code } : { code, version: { epoch: 0, seq: 1 } })
  }
  l.s.flush()
  await go(l.s)
}

const H = namePart(NAME)

// ---- R-issue ----

test('the name part is FNV-1a 64 of the UTF-8, its low 50 bits', () => {
  // FNV-1a 64 of "a" is af63dc4c8601ec8c; of "" its offset basis, cbf29ce484222325.
  assert.equal(namePart('a'), 0xaf63dc4c8601ec8cn & ((1n << 50n) - 1n))
  assert.equal(namePart(''), 0xcbf29ce484222325n & ((1n << 50n) - 1n))
  // Of "by-day", 5e6fd6150fce07a7, whose bit 50 is set: the name part leaves it out.
  assert.equal(namePart('by-day'), 0x5e6fd6150fce07a7n & ((1n << 50n) - 1n))
  assert.notEqual(namePart('by-day'), 0x5e6fd6150fce07a7n & ((1n << 51n) - 1n))
  assert.notEqual(namePart('é'), namePart('e'), 'over the UTF-8')
  assert.throws(() => namePart('\ud800'), 'a name with no UTF-8 form')
})

test('a done stream is the source slot\'s stream with bit 62 set, which no reader stream has; form 5 reads it with bit 50 of the name part', () => {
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
  const l = await life()
  l.t.set([K0], 1, { from: hookOf(l, 5, 1) })
  l.t.set([K0, 'n'], 2, { from: hookOf(l, 6, 1) })
  await go(l.s)
  assert.deepEqual(sent(l.s).map((x) => x[3]), [sid(H, 5), sid(H, 6)], 'each source slot writes on its own stream')
  assert.deepEqual(l.ends, [])
})

test('a write\'s number is seq × 256 + w, w counted per record and output slot (srchi-marks.9)', async () => {
  const l = await life()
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
  const l = await life()
  const e = hookOf(l, 2, 9)
  const hs: Handle<Ack>[] = []
  for (let i = 0; i < WRITES_MAX; i++) hs.push(l.t.set([K0, `f${i}`], i, { from: e }))
  const over = l.t.set([K0, 'over'], 1, { from: e })
  // Another output slot keeps its own count.
  l.t.set([K1], 1, { from: e })
  await go(l.s)
  const err = await fails(over)
  assert.deepEqual([err.code, err.outcome], ['too-many-outputs', 'refused'])
  const s = sent(l.s)
  assert.equal(s.length, WRITES_MAX + 1)
  assert.deepEqual(s[WRITES_MAX - 1]?.slice(0, 3), ['write', O0, 9n * 256n + 255n], 'w runs 0 to 255')
  assert.deepEqual(s[WRITES_MAX]?.slice(0, 3), ['write', O1, 9n * 256n])
  assert.ok(!s.some((x) => x[0] === 'write' && x[2] === 10n * 256n), 'nothing runs into the next record\'s numbers')
  assert.deepEqual(l.ends, [], 'the cap\'s refusal is fn\'s to handle; the life goes on')
})

test('past seq 2^45 a number passes 2^53 and stays exact, a write\'s and a done mark\'s (srchi-marks.10)', async () => {
  const l = await life()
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
  assert.deepEqual(asks(l.s).map(what).map((x) => [x[0], x[1], x[2]]), [['write', O0, Q], ['write', O0, Q + 1n], ['done', HOME, Q + 255n]])
  assert.throws(() => l.iss.begin(1, 2 ** 53), RangeError, 'a sequence past 2^53 - 1 is refused where begun')
  assert.throws(() => l.iss.begin(1, 0), RangeError, 'sequences start at 1')
})

test('a write goes at once, whatever output slot it is the first to, each chained behind the slot\'s last (stream-numbers.2)', async () => {
  const l = await life({ manual: true })
  const e = hookOf(l, 4, 7)
  l.t.set([K0], 1, { from: e })
  l.t.set([K1], 2, { from: e })
  l.t.set([K0, 'n'], 3, { from: e })
  await go(l.s)
  assert.deepEqual(asks(l.s).map((g) => [what(g)[1], g.ask.numbers.number, g.ask.numbers.before]),
    [[O0, 7n * 256n, 0n], [O1, 7n * 256n, 0n], [O0, 7n * 256n + 1n, 7n * 256n]])
  assert.deepEqual(l.ends, [])
})

test('a from after its record\'s fn settled, of a record before, or on another resource, is refused bad-arg where issued', async () => {
  const l = await life()
  const e = hookOf(l, 1, 1)
  l.iss.end()
  const late = l.t.set([K0], 1, { from: e })
  const e2 = hookOf(l, 1, 2)
  const old = l.t.set([K0], 1, { from: e })
  const other = await opened(l.s, 'orders')
  const wrong = other.set(['k'], 1, { from: e2 })
  await go(l.s)
  for (const h of [late, old, wrong]) assert.equal((await fails(h)).code, 'bad-arg')
  assert.deepEqual(sent(l.s), [], 'nothing sent')
  // The running record's hook still takes writes.
  l.t.set([K0], 1, { from: e2 })
  await go(l.s)
  assert.equal(sent(l.s).length, 1)
})

test('a new life keeps each stream, under the same id, and names 0 before its first write to each slot (stream-numbers.3)', async () => {
  const l = await life()
  l.t.set([K0], 1, { from: hookOf(l, 3, 5) })
  l.iss.end()
  await go(l.s)
  assert.throws(() => issuer(l), /once the one before has stopped/)
  l.iss.stop(new Error('the life ends'))
  const g0 = l.s.got.length
  const next = issuer(l)
  l.t.set([K0], 1, { from: { [FROM]: next.begin(3, 5) } })
  l.t.set([K0, 'n'], 1, { from: { [FROM]: next.begin(3, 6) } })
  await go(l.s)
  assert.deepEqual(asks(l.s, g0).map((g) => [g.ask.numbers.stream, g.ask.numbers.number, g.ask.numbers.before]),
    [[sid(H, 3), 5n * 256n, 0n], [sid(H, 3), 6n * 256n, 5n * 256n]])
})

test('a refusal on the row that nobody awaited prints one line, once; the life goes on (derive-loop.3)', async () => {
  const l = await life({ manual: true })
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

test('a shape check\'s bad-shape is a refusal on the row: it rejects, prints if nobody awaited it, and the life goes on (srchi-marks.6)', async () => {
  const l = await life({ manual: true })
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

test('the shape rules\' bad-key, absent-path and sparse-hole are refusals on the row: each rejects, and the life goes on (srchi-marks.6)', async () => {
  for (const [code, name] of [[3, 'bad-key'], [16, 'absent-path'], [17, 'sparse-hole']] as const) {
    const l = await life({ manual: true })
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

test('a refusal that leaves no record, or a done mark\'s failure, ends the life (derive-loop.9)', async () => {
  const l = await life({ manual: true })
  const a = l.t.set([K0], 1, { from: hookOf(l, 1, 1) })
  a.then(undefined, () => undefined)
  await go(l.s)
  l.s.reply(l.s.last(), { code: 51 })
  l.s.flush()
  await go(l.s)
  assert.equal((l.ends[0] as FeroError).code, 'fenced')
  assert.deepEqual(l.said, [], 'not printed: the life ends instead')
  assert.equal(l.iss.stopped, true)
  // A done mark's failure.
  const m = await life({ manual: true })
  m.iss.ran(2, 1, true)
  await go(m.s)
  assert.deepEqual(donesSent(m.s), [[2, 1n]])
  m.s.reply(m.s.last(), { code: 5 })
  m.s.flush()
  await go(m.s)
  assert.equal((m.ends[0] as FeroError).code, 'bad-shape')
})

test('after a stop nothing more is issued and the hook refuses; a write already sent still ends at its answer, and prints nothing', async () => {
  const l = await life({ manual: true })
  const e = hookOf(l, 1, 1)
  const a = l.t.set([K0], 1, { from: e })
  a.then(undefined, () => undefined)
  await go(l.s)
  l.iss.stop(new Error('stopped'))
  assert.equal((await fails(l.t.set([K0], 1, { from: e }))).code, 'bad-arg')
  await answer(l, 0, 15)
  assert.equal((await fails(a)).code, 'absent-row')
  l.iss.ran(1, 1, true)
  await go(l.s)
  assert.equal(asks(l.s).length, 1, 'no done mark after a stop')
  assert.deepEqual(l.said, [])
  assert.deepEqual(l.ends, [], 'a stop from the loop is not reported back to it')
})

test('after a stop a write that leaves no record ends the later ones of its slot, which would meet gap for ever (stream-numbers.2)', async () => {
  const l = await life({ manual: true })
  const e = hookOf(l, 1, 1)
  const [a, b] = [l.t.set([K0], 1, { from: e }), l.t.set([K0], 2, { from: e })]
  for (const h of [a, b]) h.then(undefined, () => undefined)
  await go(l.s)
  l.iss.stop(new Error('stopped'))
  l.s.reply(asks(l.s)[0] as Got, { code: 71 })
  l.s.flush()
  await go(l.s)
  assert.deepEqual([(await fails(a)).code, (await fails(b)).code], ['disk-full', 'unknown'])
  assert.deepEqual(l.ends, [])
})

test('the refusals of a life before, which the next one\'s start ended, leave the next one\'s writes alone (stream-numbers.3)', async () => {
  const l = await life({ manual: true })
  const a = l.t.set([K0], 1, { from: hookOf(l, 1, 1) })
  a.then(undefined, () => undefined)
  await go(l.s)
  l.iss.stop(new Error('stopped'))
  l.iss = issuer(l)
  const b = l.t.set([K0], 1, { from: hookOf(l, 1, 1) })
  b.then(undefined, () => undefined)
  assert.equal((await fails(a)).code, 'unknown')
  await go(l.s)
  await answer(l)
  await b
  assert.deepEqual(l.ends, [])
})

test('a new life sends a done mark below one the life before sent and never had: its done streams start again too (stream-numbers.3)', async () => {
  const l = await life({ manual: true })
  l.iss.ran(2, 5, true)
  await go(l.s)
  await answer(l, 0, 71)
  assert.equal((l.ends[0] as FeroError).code, 'disk-full')
  // Its cursor is an older done mark, so it runs older records again, one by one.
  l.iss = issuer(l)
  l.iss.ran(2, 4, true)
  await go(l.s)
  assert.deepEqual(donesSent(l.s), [[2, 5n], [2, 4n]])
  assert.equal(l.ends.length, 1, 'the second life goes on')
})

test('the client\'s own refusals of a write never sent, timeout and closed, end the life: its number is a hole (derive-loop.9)', async () => {
  // Every link down and never up again: the write is never sent, and times out.
  const l = await life({ manual: true })
  for (const a of MEMBERS) {
    l.s.hold.add(a)
    l.s.drop(l.s.linkTo(a))
  }
  const a = l.t.set([K0], 1, { from: hookOf(l, 1, 3) })
  a.then(undefined, () => undefined)
  await go(l.s)
  l.s.tick(WRITE_MS + 1)
  await go(l.s)
  assert.deepEqual([(await fails(a)).code, (await fails(a)).outcome], ['timeout', 'refused'])
  assert.equal((l.ends[0] as FeroError | undefined)?.code, 'timeout', 'the life ends')
  assert.deepEqual(l.said, [])
  // The resource closed before a copy left.
  const d = await life({ manual: true })
  const b = d.t.set([K0], 1, { from: hookOf(d, 1, 3) })
  b.then(undefined, () => undefined)
  await d.t.close()
  await go(d.s)
  assert.equal((await fails(b)).code, 'closed')
  assert.equal((d.ends[0] as FeroError | undefined)?.code, 'closed', 'the life ends')
  assert.deepEqual(d.said, [])
})

test('a refusal that leaves no record ends the life: wrong-cluster and a not-now code, as fenced does (derive-loop.9)', async () => {
  for (const code of [124, 72]) {
    const l = await life({ manual: true })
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

test('the streams are the reader name\'s, and so is the home slot; a record\'s hook ends when the next begins', async () => {
  const l = await life({ name: 'by-user' })
  const e1 = hookOf(l, 3, 1)
  const e2 = hookOf(l, 2, 2)
  const old = l.t.set([K0], 1, { from: e1 })
  l.t.set([K0], 2, { from: e2 })
  l.iss.end()
  l.iss.ran(2, 2, true)
  await go(l.s)
  assert.equal((await fails(old)).code, 'bad-arg', 'the first hook, after the second began')
  const h = namePart('by-user')
  assert.deepEqual(asks(l.s).map(what), [['write', O0, 2n * 256n, sid(h, 2)], ['done', slotOfText('by-user'), 2n * 256n + 255n, hid(h, 2)]])
  assert.deepEqual(l.ends, [])
})

// ---- R-done ----

test('caught up, a done mark names the last record run once each of its writes is answered, on its done stream at home (srchi-marks.11)', async () => {
  const l = await life({ manual: true })
  const e = hookOf(l, 1, 3)
  l.t.set([K0], 1, { from: e })
  l.t.set([K1], 1, { from: e })
  l.iss.end()
  l.iss.ran(1, 3, true)
  await go(l.s)
  const [w0, w1] = asks(l.s) as [Got, Got]
  l.s.reply(w1, { code: 0, version: { epoch: 0, seq: 1 } })
  l.s.flush()
  await go(l.s)
  assert.deepEqual(donesSent(l.s), [], 'a write of record 3 is open: no done mark yet')
  l.s.reply(w0, { code: 0, version: { epoch: 0, seq: 1 } })
  l.s.flush()
  await go(l.s)
  assert.deepEqual(donesSent(l.s), [[1, 3n]], 'at its answer, with no record after it')
  const done = asks(l.s).find((g) => g.ask.numbers.stream === hid(H, 1))
  assert.equal(done?.ask.numbers.before, 0n, 'a life\'s first done mark names 0 before it')
  assert.equal(l.iss.counts.dones, 1)
  assert.deepEqual(l.ends, [])
})

test('a done mark names the record below the slot\'s lowest record with a write unanswered; a refusal on the row is an answer (srchi-marks.11)', async () => {
  const l = await life({ manual: true })
  for (const q of [2, 3]) {
    l.t.set([K0], q, { from: hookOf(l, 1, q) }).then(undefined, () => undefined)
    l.iss.end()
    l.iss.ran(1, q, q === 3)
  }
  await go(l.s)
  const [w2, w3] = asks(l.s) as [Got, Got]
  l.s.reply(w3, { code: 0, version: { epoch: 0, seq: 2 } })
  l.s.flush()
  await go(l.s)
  assert.deepEqual(donesSent(l.s), [], 'record 2\'s write is open: record 1 at most, which this life did not run, so none')
  l.s.reply(w2, { code: 50 })
  l.s.flush()
  await go(l.s)
  assert.deepEqual(donesSent(l.s), [[1, 3n]], 'record 2\'s write refused on the row: records 2 and 3 are done')
  assert.deepEqual(l.ends, [])
})

test('a done mark names a record whose fn has settled: not the one still running, nor a newer one queued (derive-loop.5)', async () => {
  const l = await life()
  l.iss.queued(1, 10)
  l.iss.ran(1, 5, true)
  await go(l.s)
  assert.deepEqual(donesSent(l.s), [[1, 5n]])
  // Record 6 runs and its first write is answered, but it may make another.
  const e = hookOf(l, 1, 6)
  l.t.set([K0], 1, { from: e })
  await go(l.s)
  assert.deepEqual(donesSent(l.s), [[1, 5n]])
  l.t.set([K0, 'n'], 2, { from: e })
  l.iss.end()
  l.iss.ran(1, 6, true)
  await go(l.s)
  assert.deepEqual(donesSent(l.s), [[1, 5n], [1, 6n]])
  assert.deepEqual(l.ends, [])
})

test('a batch of answers makes one done mark, and a slot has one out at a time: the next names all that was done meanwhile', async () => {
  const l = await life({ manual: true })
  const run = (from: number, to: number): void => {
    for (let q = from; q <= to; q++) {
      l.t.set([K0], q, { from: hookOf(l, 1, q) })
      l.iss.end()
      l.iss.ran(1, q, q === to)
    }
  }
  run(1, 10)
  await go(l.s)
  await answer(l)
  assert.deepEqual(donesSent(l.s), [[1, 10n]], 'ten answers, one mark')
  const g0 = l.s.got.length
  run(11, 12)
  await go(l.s)
  for (const g of asks(l.s, g0)) l.s.reply(g, { code: 0, version: { epoch: 0, seq: 1 } })
  l.s.flush()
  await go(l.s)
  run(13, 13)
  await go(l.s)
  assert.deepEqual(donesSent(l.s, g0), [], 'the first is still out')
  await answer(l)
  assert.deepEqual(donesSent(l.s, g0), [[1, 13n]])
  assert.deepEqual(l.ends, [])
})

test('behind, one done mark goes in 64 records, for the source slot owed longest; caught up, every owed slot\'s at once', async () => {
  const l = await life()
  // Three source slots in turn, none of which runs 64 records of its own.
  let q = 0
  for (let i = 0; i < 3 * DONE_EVERY; i++) {
    if (i % 3 === 0) q++
    l.iss.ran(i % 3, q, false)
    await go(l.s)
    assert.equal(donesSent(l.s).length, Math.floor((i + 1) / DONE_EVERY), `after ${i + 1} records`)
  }
  assert.deepEqual(donesSent(l.s).map((x) => x[0]), [0, 1, 2], 'each in its turn')
  const g0 = l.s.got.length
  l.iss.ran(0, q + 1, true)
  await go(l.s)
  assert.deepEqual(donesSent(l.s, g0).sort(), [[0, BigInt(q + 1)], [1, BigInt(q)]], 'slot 2\'s last mark named its last record')
  assert.equal(l.iss.counts.dones, 5)
  assert.deepEqual(l.ends, [])
})

test('behind, a slot whose mark waits for an answer does not hold up another\'s, and gets its own once answered', async () => {
  const l = await life({ manual: true })
  l.t.set([K0], 1, { from: hookOf(l, 1, 1) })
  l.iss.end()
  l.iss.ran(1, 1, false)
  for (let i = 1; i < DONE_EVERY; i++) l.iss.ran(2, i, false)
  await go(l.s)
  assert.deepEqual(donesSent(l.s), [[2, BigInt(DONE_EVERY - 1)]])
  await answer(l)
  assert.deepEqual(donesSent(l.s).length, 1, 'behind, the next waits for 64 more records')
  for (let i = 0; i < DONE_EVERY; i++) l.iss.ran(3, i + 1, false)
  await go(l.s)
  assert.deepEqual(donesSent(l.s)[1], [1, 1n])
  assert.deepEqual(l.ends, [])
})
