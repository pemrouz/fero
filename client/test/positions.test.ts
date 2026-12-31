import { test } from 'node:test'
import assert from 'node:assert/strict'
import { type Pos, Positions, base64url, cursorOfOther, cursorText, fromBase64url, logReadOf, placeIn, posOf, withGroup } from '../src/positions.ts'
import { type GroupAt, type Place, putCursor } from '../src/codec/cursor.ts'
import { Writer } from '../src/codec/num.ts'
import { versionText } from '../src/codec/version.ts'
import { FeroError } from '../src/error.ts'
import { offHits, switchAllOn, switchOff } from '../src/rule.ts'
import { type ChangesOf, type Cursor, type Version } from '../src/log.ts'

// A seeded byte source, so a failure names bytes that come again.
const bytesOf = (n: number, seed: number): Uint8Array => {
  const out = new Uint8Array(n)
  let x = seed | 1
  for (let i = 0; i < n; i++) {
    x ^= x << 13; x ^= x >>> 17; x ^= x << 5
    out[i] = x & 255
  }
  return out
}

test('base64url: each length 0 to 64 and every byte value read as Node reads base64url, with no padding', () => {
  for (let n = 0; n <= 64; n++) {
    for (const seed of [1, 7, 99]) {
      const b = bytesOf(n, seed + n)
      assert.equal(base64url(b), Buffer.from(b).toString('base64url'), `${n} bytes, seed ${seed}`)
    }
  }
  const every = Uint8Array.from({ length: 256 * 3 }, (_, i) => (i * 7) & 255)
  assert.equal(base64url(every), Buffer.from(every).toString('base64url'))
})

test('base64url read back: each length and seed as written, and a text of another form refused', () => {
  for (let n = 0; n <= 64; n++) {
    for (const seed of [1, 7, 99]) {
      const b = bytesOf(n, seed + n)
      assert.deepEqual(fromBase64url(base64url(b)), b, `${n} bytes, seed ${seed}`)
    }
  }
  // A length of 1 more than 4's multiple, a letter past the alphabet, padding, and bits left over
  // past the last byte (a second text of the same bytes) do not read.
  for (const t of ['A', 'AAAAA', 'AA=A', 'AA==', 'A+', 'A/', 'AB', 'AAB']) assert.equal(fromBase64url(t), null, t)
  assert.deepEqual(fromBase64url('AA'), new Uint8Array(1))
  assert.deepEqual(fromBase64url('AAA'), new Uint8Array(2))
})

test('a cursor\'s text: its bytes in base64url, a row\'s and a whole\'s of one group to many, some 35 characters and 10 a group more at most', () => {
  const id = bytesOf(16, 3)
  for (const groups of [0, 1, 2, 64]) {
    const place: Place = groups === 0 ? { slot: 4095, at: { epoch: 0, seq: 2 ** 40 } } : Array.from({ length: groups }, (_, group) => ({ group, epoch: 0, index: 10 ** 9 + group, count: 0 }))
    const w = new Writer(64)
    putCursor(w, { resource: id, incarnation: 5, place })
    const text = cursorText(id, 5, place)
    assert.equal(text, Buffer.from(w.bytes()).toString('base64url'), `${groups} groups`)
    // A version's text is 14 characters at most (`positions.6`).
    assert.ok(text.length >= 28 && text.length <= 38 + 12 * Math.max(0, groups - 1), `${groups} groups: ${text.length}`)
  }
})

test('a group\'s place set in a whole\'s: a new list that rises, the one before as it was', () => {
  const at = (group: number, index: number): GroupAt => ({ group, epoch: 0, index, count: 0 })
  let all: readonly GroupAt[] = []
  for (const [x, want] of [[at(3, 1), [[3, 1]]], [at(0, 5), [[0, 5], [3, 1]]], [at(3, 2), [[0, 5], [3, 2]]], [at(1, 7), [[0, 5], [1, 7], [3, 2]]], [at(9, 1), [[0, 5], [1, 7], [3, 2], [9, 1]]], [at(0, 6), [[0, 6], [1, 7], [3, 2], [9, 1]]]] as const) {
    const was = JSON.stringify(all)
    const next = withGroup(all, x)
    assert.deepEqual(next.map((g) => [g.group, g.index]), want)
    assert.equal(JSON.stringify(all), was)
    all = next
  }
  assert.deepEqual([placeIn(all, 1), placeIn(all, 2), placeIn(null, 1), placeIn({ slot: 3, at: { epoch: 0, seq: 1 } }, 7)], [at(1, 7), null, null, { slot: 3, at: { epoch: 0, seq: 1 } }])
})

test('the slots where a place is behind what was seen: one it does not name holds nothing', () => {
  const p = new Positions()
  p.seeAll([{ slot: 3, at: { epoch: 0, seq: 4 } }, { slot: 9, at: { epoch: 1, seq: 1 } }, { slot: 12, at: { epoch: 0, seq: 2 } }])
  const places = new Map([[3, { epoch: 0, seq: 4 }], [9, { epoch: 0, seq: 50 }]])
  assert.deepEqual(p.behind(places), [[9, { epoch: 1, seq: 1 }], [12, { epoch: 0, seq: 2 }]])
  assert.deepEqual(p.behind(places, { covers: (slot) => slot > 9 }), [[12, { epoch: 0, seq: 2 }]])
  assert.deepEqual(p.behind(new Map([...places, [9, { epoch: 1, seq: 1 }], [12, { epoch: 0, seq: 3 }]])), [])
})

// Positions as app code gives them at the call (spec/LOG.md pick 10): each form read, each
// refusal by its code, the root's, and a log read's SUB made of a start and an end.
const ID = bytesOf(16, 11)
const OTHER = bytesOf(16, 12)
const cursorFor = (id: Uint8Array, place: Place = { slot: 655, at: { epoch: 0, seq: 12 } }): string => cursorText(id, 3, place)
const code = (p: unknown): string | null => (p instanceof FeroError ? p.code : null)

test('C1 positions: each form reads as its kind, a text told apart by its length (positions.6)', async () => {
  assert.deepEqual(posOf('earliest', false, 'r', 'from'), { kind: 'earliest' })
  assert.deepEqual(posOf('latest', true, 'r', 'from'), { kind: 'latest' })
  for (const [epoch, seq] of [[0, 0], [0, 1], [0, 2 ** 45 - 1], [3, 7], [0xffff, 2 ** 47 - 1]] as const) {
    const t = versionText(epoch, seq)
    assert.ok(t.length >= 2 && t.length <= 14, t)
    assert.deepEqual(posOf(t, false, 'r', 'from'), { kind: 'version', version: { epoch, seq } }, t)
  }
  const c = cursorFor(ID)
  assert.ok(c.length >= 28, c)
  assert.deepEqual(posOf(c, true, 'r', 'from'), { kind: 'cursor', cursor: { resource: ID, incarnation: 3, place: { slot: 655, at: { epoch: 0, seq: 12 } } } })
  assert.deepEqual(posOf(-1, false, 'r', 'from'), { kind: 'back', count: 1 })
  assert.deepEqual(posOf(-(2 ** 53 - 1), false, 'r', 'from'), { kind: 'back', count: 2 ** 53 - 1 })
  assert.deepEqual(posOf(new Date(0), true, 'r', 'from'), { kind: 'time', ms: 0 })
  assert.deepEqual(posOf(new Date(1767000000000), true, 'r', 'to'), { kind: 'time', ms: 1767000000000 })
  // A promise of a cursor is awaited first.
  const later = posOf(Promise.resolve(c), true, 'r', 'from')
  assert.ok(later instanceof Promise)
  assert.equal(((await later) as { kind: string }).kind, 'cursor')
  assert.equal(code(await posOf(Promise.resolve(5), false, 'r', 'from')), 'bad-position')
})

test('C1 positions: any other value is bad-position at the call, a text that is no cursor bad-cursor', () => {
  for (const v of [0, 5, 1.5, -1.5, -0, Number.NaN, -Infinity, Infinity, -(2 ** 53), 2 ** 60, 5n, -5n, null, undefined, true, {}, [], ['latest'], () => 1, Symbol('x')]) {
    assert.equal(code(posOf(v, false, 'r', 'from')), 'bad-position', String(typeof v === 'symbol' ? 'a symbol' : v))
  }
  // A bare number is never a time (position-args.2), whatever its size.
  assert.match((posOf(1767000000000, false, 'r', 'from') as FeroError).message, /no count back/)
  for (const d of [new Date(Number.NaN), new Date(-1)]) assert.equal(code(posOf(d, false, 'r', 'from')), 'bad-position', String(d))
  // A text of 1, or of 15 to 27 characters, is neither a version nor a cursor.
  for (const n of [0, 1, 15, 20, 27]) assert.equal(code(posOf('2'.repeat(n), false, 'r', 'from')), 'bad-position', `${n} characters`)
  for (const t of ['Earliest', 'now', 'z1', '20', '1!', 'é1']) assert.equal(code(posOf(t, false, 'r', 'from')), 'bad-position', t)
  // 28 or more is a cursor's length: one that does not read is a bad cursor (subscribe.35's text).
  const c = cursorFor(ID)
  for (const t of ['A'.repeat(28), c + 'A', c.slice(0, -1) + '!', c + c, c.slice(0, 28)]) {
    assert.equal(code(posOf(t, false, 'r', 'from')), 'bad-cursor', t)
  }
})

test('C1 positions: a version or a count back on the root is bad-position (log-reader.2); the rest read there', () => {
  assert.equal(code(posOf(-5, true, 'r', 'from')), 'bad-position')
  assert.equal(code(posOf(versionText(0, 9), true, 'r', 'from')), 'bad-position')
  assert.equal(code(posOf(versionText(0, 9), true, 'r', 'to')), 'bad-position')
  for (const v of ['earliest', 'latest', cursorFor(ID), new Date(5)]) assert.equal(code(posOf(v, true, 'r', 'from')), null, String(v))
  assert.match((posOf(-5, true, 'shop', 'from') as FeroError).message, /from: a count back on the root/)
  assert.equal((posOf(-5, true, 'shop', 'from') as FeroError).resource, 'shop')
})

/** The resource a cursor is checked against: `ID` at incarnation 3, as `cursorFor` makes them, unless told. */
const RES = (incarnation = 3, id = ID): { id: Uint8Array, incarnation: number, name: string } => ({ id, incarnation, name: 'r' })

test('C1 positions: a cursor of another resource is bad-cursor (subscribe.35)', () => {
  const mine = posOf(cursorFor(ID), false, 'r', 'from') as Pos
  const theirs = posOf(cursorFor(OTHER), false, 'r', 'from') as Pos
  assert.equal(cursorOfOther(mine, RES()), null)
  assert.equal(code(cursorOfOther(theirs, RES())), 'bad-cursor')
  assert.equal(cursorOfOther({ kind: 'latest' }, RES()), null)
})

test('C9 positions: a cursor of another incarnation of the resource is bad-cursor, against the incarnation the open learned (subscribe.35)', () => {
  // Every incarnation is 0 until a recovery raises one (meta-directory.2), so the test makes them by hand.
  const at3 = posOf(cursorFor(ID), false, 'r', 'from') as Pos
  assert.equal(cursorOfOther(at3, RES(3)), null)
  for (const now of [0, 2, 4, 2 ** 53 - 1]) {
    const e = cursorOfOther(at3, RES(now))
    assert.equal(code(e), 'bad-cursor', `the open learned ${now}`)
    assert.match((e as FeroError).message, /from before a restore/)
    assert.equal((e as FeroError).resource, 'r')
  }
  // Another resource is named as that first, whatever its incarnation.
  assert.match((cursorOfOther(posOf(cursorFor(OTHER), false, 'r', 'from') as Pos, RES(0)) as FeroError).message, /another resource/)
  // An end is checked as a start is.
  const end = posOf(cursorText(ID, 0, { slot: 655, at: { epoch: 0, seq: 12 } }), false, 'r', 'to') as Pos
  assert.equal(code(cursorOfOther(end, RES(3))), 'bad-cursor')
  assert.equal(cursorOfOther(end, RES(0)), null)
})

test('C1 positions: the markers bite switched off', () => {
  const t = versionText(0, 9)
  const cases: [string, () => unknown, string | null][] = [
    // Off, every text is read as a cursor: a version is then a bad cursor.
    ['positions.6', () => code(posOf(t, false, 'r', 'from')), 'bad-cursor'],
    // Off, a bare number is a time.
    ['position-args.2', () => posOf(5, false, 'r', 'from'), null],
    // Off, a count back on the root is taken.
    ['log-reader.2', () => posOf(-5, true, 'r', 'from'), null],
    ['subscribe.35', () => cursorOfOther(posOf(cursorFor(OTHER), false, 'r', 'from') as Pos, RES()), null],
  ]
  for (const [id, run, off] of cases) {
    try {
      switchOff(id)
      const got = run()
      if (off === null) assert.ok(!(got instanceof FeroError), `${id} off: still refused`)
      else assert.equal(got, off, id)
      assert.ok(offHits() > 0, `${id}: the marker was not reached`)
    } finally { switchAllOn() }
  }
  assert.deepEqual(posOf(t, false, 'r', 'from'), { kind: 'version', version: { epoch: 0, seq: 9 } })
})

test('C1 a log read\'s plan of a start and an end: the places cursors gave beside the codes, and no count back or \'earliest\' as an end', () => {
  const read = (from: unknown, to: unknown, root = false): unknown => {
    const m = logReadOf(posOf(from, root, 'r', 'from') as Pos, to === undefined ? null : posOf(to, root, 'r', 'to') as Pos, 'r')
    return m instanceof FeroError ? m.code : [m.from, m.start, m.to, m.end]
  }
  const row = { slot: 655, at: { epoch: 0, seq: 12 } }, groups = [{ group: 0, epoch: 0, index: 7, count: 2 }]
  const place = { kind: 'place', place: [] }
  assert.deepEqual(read('latest', undefined), [null, { kind: 'place' }, null, { kind: 'never' }])
  assert.deepEqual(read(cursorFor(ID), 'latest'), [row, { kind: 'place' }, null, place])
  assert.deepEqual(read('earliest', cursorFor(ID, groups), true), [null, { kind: 'earliest' }, groups, place])
  assert.deepEqual(read(cursorFor(ID, groups), cursorFor(ID)), [groups, { kind: 'place' }, row, place])
  assert.deepEqual(read(versionText(0, 3), versionText(0, 9)), [null, { kind: 'version', version: { epoch: 0, seq: 3 } }, null, { kind: 'version', version: { epoch: 0, seq: 9 } }])
  assert.deepEqual(read(-5, new Date(9)), [null, { kind: 'back', count: 5 }, null, { kind: 'time', ms: 9 }])
  assert.deepEqual(read(new Date(5), undefined, true), [null, { kind: 'time', ms: 5 }, null, { kind: 'never' }])
  // A count back and 'earliest' are starts, never ends.
  assert.equal(read('latest', -5), 'bad-position')
  assert.equal(read('latest', 'earliest'), 'bad-position')
})

// The types' half of pick 10, on changes()'s signature: a count back typed number, a positive
// count, a version or a count back on the root, and a credit that is no size's text do not
// type-check. Checked by the client's type check (`typecheck`), never run.
const typed = (row: ChangesOf<true>, root: ChangesOf<false>, v: Version, cur: Cursor, n: number): void => {
  const back = -5
  row({ from: -5 })
  row({ from: back, to: 'latest' })
  row({ from: v, to: v })
  row({ from: cur, credit: '64KB' })
  row({ from: new Date(0), to: new Date(1) })
  row({ from: Promise.resolve(cur), signal: new AbortController().signal })
  root()
  root({ from: 'earliest', to: cur })
  root({ from: new Date(0) })
  // @ts-expect-error a count back typed number, most often a time
  row({ from: n })
  // @ts-expect-error a count back is negative
  row({ from: 5 })
  // @ts-expect-error a version names one partition
  root({ from: v })
  // @ts-expect-error a count back names one partition
  root({ from: -5 })
  // @ts-expect-error a version's text as a plain string is no Version
  row({ from: '38S9' })
  // @ts-expect-error a credit is a size's text
  row({ credit: 65_536 })
}
void typed
