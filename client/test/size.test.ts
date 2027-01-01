// Too large at issue (client DESIGN 2.3; write-surface.4): against the frame cap, and against what
// the kernel reckons for a write, a merge and a batch, one byte either side.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { FeroError } from '../src/error.ts'
import { HEAD_MOST, INDEX_MOST, KEY_MORE, OP_MORE, RECORD_MOST, ROOM_MOST, TIE_MORE, TTL_MORE, changeBytes } from '../src/size.ts'
import { op, open } from '../src/index.ts'
import { CAP } from '../src/codec/frame.ts'
import { RETRY, TOO_LARGE } from '../src/codec/code.ts'
import { versionText } from '../src/codec/version.ts'
import { type Change, putSteps } from '../src/codec/change.ts'
import { Writer, varintLen } from '../src/codec/num.ts'
import { slotOfText } from '../src/codec/slot.ts'
import { answer, fails, groupOfSlot, itemBytes, keyIn, lastWrite, manual, notNow, opened, Script, settle, settled, type Any } from './script.ts'

// ---- The frame ----

test('an item that would not fit one frame is too-large', async () => {
  const s = new Script()
  const f = await opened(s)
  assert.equal((await fails(f.set([keyIn(0)], 'x'.repeat(CAP)))).code, 'too-large')
})

test('too-large counts the whole ASK: its head at its most, the resource\'s name in the check, and the item, against the frame cap', async () => {
  const s = new Script()
  // A name this long leaves the item under a record's bound (write-surface.4), so the frame's cap is what refuses.
  const long = CAP - 900_000
  const name = 'n'.repeat(long)
  const f = await opened(s, name)
  const k = keyIn(0)
  const head = HEAD_MOST + varintLen(long) + long + 2
  // A string of n bytes takes n and its length's varint, 3 bytes at this size (about 900 KB).
  let n = CAP - head - 64
  n += CAP - (head + itemBytes(k, 'x'.repeat(n)))
  assert.equal(head + itemBytes(k, 'x'.repeat(n)), CAP, 'a write whose ASK is at most the cap')
  assert.equal((await fails(f.set([k], 'x'.repeat(n + 1)))).code, 'too-large', 'one byte past the cap, the name counted')
  s.auto.writes = false
  const w = f.set([k], 'x'.repeat(n))
  await settle()
  assert.equal(s.kind('write').length, 1, 'at the cap, it is sent')
  assert.ok(s.frames[s.frames.length - 1]!.bytes.length - 12 <= CAP)
  assert.equal(await settled(w), false)
})

test('too-large counts a call\'s path, which rides its head; the client goes on after it', async () => {
  const s = new Script()
  const f = await opened(s)
  s.drive = false
  const c = (f.data as Any)['x'.repeat(5000)].m('y'.repeat(CAP - 2000))
  assert.equal((await fails(c)).code, 'too-large')
  const w = f.set([keyIn(0)], 1)
  assert.doesNotThrow(() => s.pump())
  assert.equal(await settled(w), true, 'a later write goes and is answered')
})

test('a call too-large at the leader on a later copy leaves a hole: no log holds its number, so the next write of its slot does not name it (client DESIGN 2.4, "Holes")', async () => {
  const { s, f } = await manual()
  // A path past a batch and under a frame: the leader refuses the call on every copy and never logs it (spec/SHELL.md 2.6).
  const path = 'x'.repeat(1_100_000)
  const c = (f.data as Any)[path].m(1)
  await settle()
  await notNow(s, s.last(), RETRY)
  assert.equal(s.last().ask.copy, 1, 'its second copy')
  await answer(s, s.last(), { code: TOO_LARGE })
  assert.equal((await fails(c)).code, 'too-large')
  const slot = slotOfText(path)
  let k = 0
  while (slotOfText(`k${k}`) !== slot) k++
  const w = f.set([`k${k}`], 1)
  await settle()
  assert.equal(s.last().ask.numbers.before, 0, 'a number before the leader never takes is answered gap for ever')
  await answer(s, s.last(), { version: { epoch: 0, seq: 1 } })
  assert.equal(await settled(w), true)
})

test('a name whose hint would not fit one frame is refused bad-name at open', async () => {
  const s = new Script()
  const p = open('n'.repeat(CAP), { hosts: 'a' }, s.client)
  assert.equal(await settled(p), true, 'refused at once')
  const e = await p.then(() => null, (x: unknown) => x)
  assert.ok(e instanceof FeroError)
  assert.equal(e.code, 'bad-name')
  assert.equal(s.drains.length, 0, 'nothing was sent')
})

// ---- A record in an empty batch (spec/SURFACE.md 5.10, 5.12) ----

/** The length `n` at which `make(n)`'s change takes exactly `most` bytes: a text of about 1 MiB takes its length's varint of 3 bytes. */
const sized = (make: (n: number) => Change, most: number): number => {
  const n = most - 64 + (most - changeBytes(make(most - 64)))
  assert.equal(changeBytes(make(n)), most)
  return n
}

test('W1: a write whose record could never fit an empty batch is too-large at issue, nothing sent; one at the bound goes (write-surface.4; spec/SURFACE.md 5.10 pick 1)', async () => {
  const s = new Script()
  const f = await opened(s)
  const k = keyIn(0)
  const most = ROOM_MOST - RECORD_MOST
  assert.equal([RECORD_MOST, OP_MORE, ROOM_MOST].join(), [52, 8, 2 ** 20 - 55].join(), 'the kernel\'s bounds')
  const big = (e: FeroError, what: string): void => {
    assert.equal(e.code, 'too-large', what)
    assert.match(e.hint, /at most 1 MiB/, what)
  }
  // A row's write: the largest the kernel takes goes, one byte more does not.
  const row = sized((n) => ({ type: 'update', rows: [k], path: [], at: null, value: 'x'.repeat(n) }), most)
  big(await fails(f.set([k], 'x'.repeat(row + 1))), 'a row one byte past')
  assert.throws(() => { (f.data as Any)[k] = 'x'.repeat(row + 1) }, (e: unknown) => e instanceof FeroError && e.code === 'too-large')
  // A field's write, and a remove whose path is long.
  const field = sized((n) => ({ type: 'update', rows: [k], path: ['f'], at: null, value: 'x'.repeat(n) }), most)
  big(await fails(f.set([k, 'f'], 'x'.repeat(field + 1))), 'a field one byte past')
  const gone = sized((n) => ({ type: 'remove', rows: [k], path: ['p'.repeat(n)], at: null, value: undefined }), most)
  big(await fails(f.remove([k, 'p'.repeat(gone + 1)])), 'a remove one byte past')
  // An op: 8 bytes less, since its record holds its result.
  const opAt = sized((n) => ({ type: 'update', rows: [k], path: ['p'.repeat(n)], at: null, value: 1 }), most - OP_MORE)
  big(await fails(f.set([k, 'p'.repeat(opAt + 1)], op.incr(1))), 'an op one byte past')
  assert.equal(s.kind('write').length, 0, 'nothing sent')
  await f.set([k], 'x'.repeat(row))
  await f.set([k, 'f'], 'x'.repeat(field))
  await f.remove([k, 'p'.repeat(gone)])
  await f.set([k, 'p'.repeat(opAt)], op.incr(1))
  await f.set([k, 'p'.repeat(opAt + 1)], 1)
  assert.equal(s.kind('write').length, 5, 'at the bound each goes; a plain write of the op\'s key one byte past goes too')
  assert.equal(s.last().ask.numbers.number, 5, 'no number taken by a refusal')
})

/** The fields of a merge of `keys` keys: `keys - 1` small ones and a text of `n` units last. */
const mergeFields = (keys: number, n: number): Record<string, unknown> => {
  const o: Record<string, unknown> = {}
  for (let i = 1; i < keys; i++) o[`k${i}`] = i
  o.pad = 'x'.repeat(n)
  return o
}

test('W1: a merge is reckoned as the kernel reckons it, a record a key: at the bound it goes, one byte past it is too-large, nothing sent (write-surface.4; spec/SURFACE.md 5.12, item 2)', async () => {
  const s = new Script()
  const f = await opened(s)
  const k = keyIn(0)
  assert.equal(KEY_MORE, 1, 'the kernel\'s KEY_MORE')
  // For each key, a record's most, the row key's and the empty path's bytes and 1: `parts_most`,
  // with no op's 8.
  const w = new Writer(32)
  putSteps(w, [k])
  putSteps(w, [])
  const each = RECORD_MOST + w.n + KEY_MORE
  const at = [1, 2000].map((keys) => {
    const n = sized((n) => ({ type: 'update', rows: [k], path: [], at: null, value: mergeFields(keys, n) }), ROOM_MOST - RECORD_MOST - keys * each)
    return [keys, n] as const
  })
  for (const [keys, n] of at) {
    const e = await fails(f.set([k], op.merge(mergeFields(keys, n + 1))))
    assert.equal(e.code, 'too-large', `a merge of ${keys} keys one byte past`)
    assert.match(e.hint, /at most 1 MiB/)
  }
  assert.equal(s.kind('write').length, 0, 'nothing sent')
  for (const [keys, n] of at) await f.set([k], op.merge(mergeFields(keys, n)))
  assert.equal(s.kind('write').length, 2, 'at the bound each goes')
})

test('W1: a push is reckoned as the kernel reckons it, a record an item with its path and its index, alone and as a batch\'s item: at the bound it goes, one byte past it is too-large, nothing sent (write-surface.4; spec/SURFACE.md 5.6 picks 15 and 16)', async () => {
  const s = new Script()
  const f = await opened(s)
  const k = keyIn(0)
  assert.equal(INDEX_MOST, 10, 'the kernel\'s INDEX_MOST')
  const w = new Writer(32)
  putSteps(w, [k])
  putSteps(w, ['list'])
  const items = (count: number, n: number): unknown[] => [...Array.from({ length: count - 1 }, (_, i) => i), 'x'.repeat(n)]
  const most = (count: number): number => ROOM_MOST - RECORD_MOST - count * (RECORD_MOST + w.n + INDEX_MOST)
  const push = (count: number, n: number) => ({ type: 'update' as const, rows: [k], path: ['list'], at: null, value: items(count, n) })
  const small = { type: 'update' as const, rows: [k], path: ['a'], at: null, value: 1 }
  for (const count of [1, 2000]) {
    const sentTill = s.kind('write').length
    const n = sized((n) => push(count, n), most(count))
    assert.equal((await fails(f.set([k, 'list'], op.push(...items(count, n + 1))))).code, 'too-large', `${count} items one byte past`)
    const m = sized((n) => push(count, n), most(count) - RECORD_MOST - changeBytes(small))
    const batch = (n: number) => f.batch([{ key: [k, 'a'], value: 1 }, { key: [k, 'list'], value: op.push(...items(count, n)) }])
    assert.equal((await fails(batch(m + 1))).code, 'too-large', `${count} items in a batch one byte past`)
    assert.equal(s.kind('write').length, sentTill, 'nothing sent')
    await f.set([k, 'list'], op.push(...items(count, n)))
    await batch(m)
    assert.equal(s.kind('write').length, sentTill + 2, 'at the bound each goes')
  }
})

test('W1: a batch is reckoned with its items summed: past the bound it is too-large, nothing sent (write-surface.4)', async () => {
  const s = new Script()
  const f = await opened(s)
  const k = keyIn(0)
  const a = 'x'.repeat(500_000)
  const first = changeBytes({ type: 'update', rows: [k], path: ['a'], at: null, value: a })
  const b = sized((n) => ({ type: 'update', rows: [k], path: ['b'], at: null, value: 'x'.repeat(n) }), ROOM_MOST - 2 * RECORD_MOST - first)
  const e = await fails(f.batch([{ key: [k, 'a'], value: a }, { key: [k, 'b'], value: 'x'.repeat(b + 1) }]))
  assert.equal(e.code, 'too-large')
  assert.match(e.hint, /a batch holds at most 1 MiB/)
  // An op's item counts 8 more.
  const ops = sized((n) => ({ type: 'update', rows: [k], path: ['b'.repeat(n)], at: null, value: 1 }), ROOM_MOST - 2 * RECORD_MOST - first - OP_MORE)
  assert.equal((await fails(f.batch([{ key: [k, 'a'], value: a }, { key: [k, 'b'.repeat(ops + 1)], value: op.incr(1) }]))).code, 'too-large')
  assert.equal(s.kind('write').length, 0, 'nothing sent')
  await f.batch([{ key: [k, 'a'], value: a }, { key: [k, 'b'], value: 'x'.repeat(b) }])
  await f.batch([{ key: [k, 'a'], value: a }, { key: [k, 'b'.repeat(ops)], value: op.incr(1) }])
  assert.equal(s.kind('write').length, 2, 'at the bound each goes')
})

// ---- Under a lock (spec/SURFACE.md 5.16) ----

test('a lock\'s bytes count in a record\'s bound, as the kernel\'s lock_more reckons them, its more-flags byte and field 13: a row that fits with no lock may be too-large under one, on a write and on a batch\'s item (write-surface.4; SHAPES 5.2)', async () => {
  const s = new Script()
  const f = await opened(s)
  const k = keyIn(0)
  // `job` at (0, 5): the more-flags byte, the name's length and its 3 bytes, the token's two varints.
  const lock = { name: 'job', token: versionText(0, 5) }
  const row = sized((n) => ({ type: 'update', rows: [k], path: [], at: null, value: 'x'.repeat(n) }), ROOM_MOST - RECORD_MOST)
  const e = await fails(f.set([k], 'x'.repeat(row - 6), { if: { lock } }))
  assert.equal(e.code, 'too-large')
  assert.equal(s.kind('write').length, 0, 'nothing sent')
  await f.set([k], 'x'.repeat(row - 7), { if: { lock } })
  assert.equal(lastWrite(s).write.guard.kind, 'lock', 'at the bound it goes')
  const a = 'x'.repeat(500_000)
  const first = changeBytes({ type: 'update', rows: [k], path: [], at: null, value: a })
  const b = sized((n) => ({ type: 'update', rows: [k], path: ['b'], at: null, value: 'x'.repeat(n) }), ROOM_MOST - 2 * RECORD_MOST - first - 7)
  const be = await fails(f.batch([{ key: [k], value: a, if: { lock } }, { key: [k, 'b'], value: 'x'.repeat(b + 1) }]))
  assert.equal(be.code, 'too-large')
  assert.equal(s.kind('write').length, 1, 'nothing more sent')
  await f.batch([{ key: [k], value: a }, { key: [k, 'b'], value: 'x'.repeat(b + 1) }])
  await f.batch([{ key: [k], value: a, if: { lock } }, { key: [k, 'b'], value: 'x'.repeat(b) }])
  assert.equal(s.kind('write').length, 3, 'with no lock, and at the bound, each goes')
})

// ---- With a ttl (spec/SURFACE.md 5.13) ----

test('C1: a ttl\'s 19 bytes, its end\'s and its length\'s, count in a record\'s bound: a row that fits with no ttl may be too-large with one (write-surface.4; spec/SURFACE.md 5.13 picks 4 and 8)', async () => {
  const s = new Script()
  const f = await opened(s)
  const k = keyIn(0)
  assert.equal(TTL_MORE, 19, 'the kernel\'s TTL_MORE')
  const row = sized((n) => ({ type: 'update', rows: [k], path: [], at: null, value: 'x'.repeat(n) }), ROOM_MOST - RECORD_MOST)
  const e = await fails(f.set([k], 'x'.repeat(row - 18), { ttl: 5 }))
  assert.equal(e.code, 'too-large')
  assert.equal(s.kind('write').length, 0, 'nothing sent')
  await f.set([k], 'x'.repeat(row - 19), { ttl: 5 })
  assert.equal(lastWrite(s).write.ttl, 5, 'at the bound it goes')
})

test('C1: a batch\'s row item with a ttl counts its 19 bytes in the batch\'s bound, as the kernel\'s hand_most does: one byte past it is too-large, nothing sent; at it the batch goes (write-surface.4; spec/SURFACE.md 5.13 pick 8)', async () => {
  const s = new Script()
  const f = await opened(s)
  const k = keyIn(0)
  assert.equal(TTL_MORE, 19, 'the kernel\'s TTL_MORE')
  const a = 'x'.repeat(500_000)
  const first = changeBytes({ type: 'update', rows: [k], path: [], at: null, value: a })
  const b = sized((n) => ({ type: 'update', rows: [k], path: ['b'], at: null, value: 'x'.repeat(n) }), ROOM_MOST - 2 * RECORD_MOST - first - TTL_MORE)
  const e = await fails(f.batch([{ key: [k], value: a, ttl: 5 }, { key: [k, 'b'], value: 'x'.repeat(b + 1) }]))
  assert.equal(e.code, 'too-large')
  assert.match(e.hint, /a batch holds at most 1 MiB/)
  assert.equal(s.kind('write').length, 0, 'nothing sent')
  // With no ttl the same items fit: the 19 bytes are what take it past.
  await f.batch([{ key: [k], value: a }, { key: [k, 'b'], value: 'x'.repeat(b + 1) }])
  await f.batch([{ key: [k], value: a, ttl: 5 }, { key: [k, 'b'], value: 'x'.repeat(b) }])
  assert.equal(s.kind('write').length, 2, 'at the bound it goes')
})

test('C1: a touch counts a ttl\'s 19 bytes with a ttl and with none, since its record holds an end and a length either way: one byte past the bound is too-large, nothing sent; at it the touch goes (write-surface.4; spec/SURFACE.md 5.13 picks 7 and 8)', async () => {
  const s = new Script()
  const f = await opened(s)
  const touchOf = (k: string): Change => ({ type: 'update', rows: [k], path: [], at: null, value: undefined })
  const n = sized((m) => touchOf('x'.repeat(m)), ROOM_MOST - RECORD_MOST - TTL_MORE)
  // A row key of `m` bytes in group 0, as keyIn finds one.
  const keyOf = (m: number): string => {
    for (let i = 0; ; i++) {
      const k = `${i}`.padStart(m, 'x')
      if (groupOfSlot(slotOfText(k)) === 0) return k
    }
  }
  for (const opts of [undefined, { ttl: 5 }]) {
    assert.equal((await fails(f.touch([keyOf(n + 1)], opts))).code, 'too-large', `ttl ${opts?.ttl}`)
  }
  assert.equal(s.kind('write').length, 0, 'nothing sent')
  await f.touch([keyOf(n)])
  await f.touch([keyOf(n)], { ttl: 5 })
  assert.equal(s.kind('write').length, 2, 'at the bound each goes')
})

// ---- With a tie (spec/SURFACE.md 5.17) ----

test('C1: a tie\'s more-flags byte counts in a record\'s bound, as the kernel reckons it, alone and in a batch: a row that fits untied may be too-large tied (write-surface.4; spec/SURFACE.md 5.17)', async () => {
  const s = new Script({ lease: true })
  const f = await opened(s)
  const k = keyIn(0)
  assert.equal(TIE_MORE, 1, 'the kernel\'s u64::from(w.tie)')
  const row = sized((n) => ({ type: 'update', rows: [k], path: [], at: null, value: 'x'.repeat(n) }), ROOM_MOST - RECORD_MOST)
  const writes = (): number => s.kind('write').filter((g) => g.ask.item?.kind === 'write' && g.ask.item.write.tie === true).length
  assert.equal((await fails(f.set([k], 'x'.repeat(row), { while: 'session' }))).code, 'too-large')
  await f.set([k], 'x'.repeat(row))
  await f.set([k], 'x'.repeat(row - 1), { while: 'session' })
  assert.equal(writes(), 1, 'at the bound it goes, tied')
  const a = 'x'.repeat(500_000)
  const first = changeBytes({ type: 'update', rows: [k], path: [], at: null, value: a })
  const b = sized((n) => ({ type: 'update', rows: [k], path: ['b'], at: null, value: 'x'.repeat(n) }), ROOM_MOST - 2 * RECORD_MOST - first - TIE_MORE)
  assert.equal((await fails(f.batch([{ key: [k], value: a, while: 'session' }, { key: [k, 'b'], value: 'x'.repeat(b + 1) }]))).code, 'too-large')
  await f.batch([{ key: [k], value: a }, { key: [k, 'b'], value: 'x'.repeat(b + 1) }])
  await f.batch([{ key: [k], value: a, while: 'session' }, { key: [k, 'b'], value: 'x'.repeat(b) }])
  assert.equal(writes(), 2, 'at the batch\'s bound it goes, tied')
})
