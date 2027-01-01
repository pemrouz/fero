// The codec's changes, records and batches (SHAPES 5), beyond the golden files: each writer's
// refusals, the record's length at every size, and the order of the read's checks.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { Reader, Writer, type Why } from '../src/codec/num.ts'
import { crc32 } from '../src/codec/crc.ts'
import { type Change, type Step, changeBits, putChange, readChange, putSteps, readKey } from '../src/codec/change.ts'
import { switchOff, switchAllOn, offHits } from '../src/rule.ts'
import { type LogRecord, MORE_EXPIRY, MORE_TIE, type Outcome, readOutputSlot, lockOf } from '../src/codec/record.ts'
import { putPosition } from '../src/codec/version.ts'
import { type Head, readBatch } from '../src/codec/batch.ts'
import { putText } from '../src/codec/text.ts'
import { hex, bytes, putRefuses, refuses, readRefuses, write } from './bytes.ts'
import { lengthOf, putBatch, putKey, putRecord, putStep, readRecord } from './server-half.ts'

/** A record's field 12, a row's end in writer time: null when more-flags bit 0 is clear. */
const expiryOf = (rec: LogRecord): number | null =>
  ((rec.more[0] ?? 0) & MORE_EXPIRY) === 0 ? null : new Reader(rec.tail).varintOrBig() as number

/** Whether a record ties its row to its stream: more-flags bit 1. */
const tiedOf = (rec: LogRecord): boolean => ((rec.more[0] ?? 0) & MORE_TIE) !== 0

test('changes: the writer refuses what the read would refuse, and keeps its bytes', () => {
  const c = (over: Partial<Change>): Change => ({ type: 'update', rows: ['u1'], path: [], at: null, value: 1, ...over })
  const cases: [Change, Why][] = [
    [c({ rows: [] }), 'EmptyKey'],
    [c({ rows: [2 ** 53] }), 'StepTooBig'],
    [c({ path: [-1] }), 'BadStep'],
    [c({ path: [1.5] }), 'BadStep'],
    [c({ type: 'move' as unknown as Change['type'] }), 'Unencodable'],
    [c({ at: 2 ** 53 }), 'StepTooBig'],
    [c({ rows: ['a' + String.fromCharCode(0xd800)] }), 'NotUtf8'],
    [c({ value: 'a\ud800' }), 'NotUtf8'],
  ]
  for (const [change, why] of cases) {
    const w = new Writer()
    w.u8(1)
    refuses(() => putChange(w, change), why)
    assert.equal(w.n, 1)
  }
  refuses(() => putStep(new Writer(), true as unknown as string), 'BadStep')
  // A string is not a list of steps, and a number is not a text: each would have been written
  // as other bytes, 'u1' as the two steps 'u' and '1', 5 as an empty text.
  for (const put of [
    (w: Writer) => putChange(w, c({ rows: 'u1' as unknown as Step[] })),
    (w: Writer) => putChange(w, c({ path: 'name' as unknown as Step[] })),
    (w: Writer) => putChange(w, c({ rows: undefined as unknown as Step[] })),
    (w: Writer) => putKey(w, 'u1' as unknown as Step[], []),
    (w: Writer) => putSteps(w, {} as unknown as Step[]),
    (w: Writer) => putText(w, 5 as unknown as string),
    (w: Writer) => putText(w, null as unknown as string),
  ]) {
    const w = new Writer()
    w.u8(1)
    refuses(() => put(w), 'Unencodable')
    assert.equal(w.n, 1)
  }
  const removed = write((w) => putChange(w, c({ type: 'remove', value: 'ignored' })))
  assert.deepEqual(readChange(new Reader(removed), 'remove', false), { type: 'remove', rows: ['u1'], path: [], at: null, value: undefined })
  const depth2: Change = { type: 'insert', rows: ['#groups', 7], path: ['m', 0], at: 2 ** 53 - 1, value: { a: [1, 'x'] } }
  assert.deepEqual(readChange(new Reader(write((w) => putChange(w, depth2))), 'insert', true), depth2)
})

const rec = (over: Partial<LogRecord> = {}, change: Partial<Change> = {}): LogRecord => ({
  seq: 5, more: new Uint8Array(0), tail: new Uint8Array(0),
  body: { kind: 'change', numbers: { stream: 9n, number: 3, floor: 2 }, change: { type: 'update', rows: ['u1'], path: ['name'], at: null, value: 'ab', ...change } },
  ...over,
})

test('records: the length is right at every size, in a writer of any room', () => {
  for (const room of [0, 1, 3, 64]) {
    for (let n = 0; n < 300; n += 1) {
      const r = rec({}, { value: 'x'.repeat(n) })
      const w = new Writer(room)
      w.u8(0xee)
      putRecord(w, r)
      const b = w.copy()
      const reader = new Reader(b, 1)
      assert.deepEqual(readRecord(reader), r, `a text of ${n}, room ${room}`)
      assert.ok(reader.done())
      assert.equal(b[0], 0xee)
    }
  }
})

test('records: more flags, a tail, a wide stream and the skipped kinds round trip', () => {
  const r1 = rec({ more: bytes('01'), tail: bytes('050aaabb') })
  r1.body = { kind: 'change', numbers: { stream: 2n ** 63n - 1n, number: 2 ** 53 - 1, floor: 0 }, change: { type: 'remove', rows: [1, 'b'], path: [], at: null, value: undefined } }
  const r2: LogRecord = { seq: 2 ** 53 - 1, more: new Uint8Array(0), body: { kind: 'skipped', code: 6, bits: 0x61 }, tail: bytes('0102') }
  const r3: LogRecord = { seq: 0, more: new Uint8Array(0), body: { kind: 'outcome', numbers: { stream: 1n, number: 1, floor: 1 }, rows: ['eu', 'u1'], outcome: { kind: 'call-taken' } }, tail: new Uint8Array(0) }
  for (const r of [r1, r2, r3]) assert.deepEqual(readRecord(new Reader(write((w) => putRecord(w, r)))), r)
})

test('records: a room write that made no record is outcome 4, read as a remove of nothing with room set', () => {
  // SHAPES 5.2 field 11 (spec/SURFACE.md 5.9, "The answers"): the key's one step, no field path, then 4.
  const numbers = { stream: 1n, number: 1, floor: 1 }
  const room: LogRecord = { seq: 3, more: new Uint8Array(0), body: { kind: 'outcome', numbers, rows: ['eu'], outcome: { kind: 'nothing', room: true } }, tail: new Uint8Array(0) }
  const plain: LogRecord = { ...room, body: { kind: 'outcome', numbers, rows: ['eu'], outcome: { kind: 'nothing' } } }
  const [a, b] = [write((w) => putRecord(w, room)), write((w) => putRecord(w, plain))]
  assert.deepEqual(readRecord(new Reader(a)), room)
  assert.deepEqual(readRecord(new Reader(b)), plain)
  // The two differ in the outcome's byte alone, the last: 4 and 2, as wire writes them.
  assert.deepEqual([a.length, a[a.length - 1], b[b.length - 1]], [b.length, 4, 2])
  assert.deepEqual(a.subarray(0, -1), b.subarray(0, -1))
  // An outcome past 4 is refused.
  const bad = a.slice()
  bad[bad.length - 1] = 5
  readRefuses(bad, readRecord, 'BadOutcome')
  // A key of more steps names a row: outcome 4 is refused, both ways, and every other is read.
  for (const rows of [['eu', 'u1'], ['eu', 'u1', 3]]) {
    const of = (outcome: Outcome): LogRecord => ({ ...plain, body: { kind: 'outcome', numbers, rows, outcome } })
    const others: Outcome[] = [{ kind: 'refusal', code: 50 }, { kind: 'call-taken' }, { kind: 'nothing' }]
    for (const o of others) assert.deepEqual(readRecord(new Reader(write((w) => putRecord(w, of(o))))), of(o))
    refuses(() => putRecord(new Writer(), of({ kind: 'nothing', room: true })), 'BadOutcome')
    const row = write((w) => putRecord(w, of({ kind: 'nothing' })))
    row[row.length - 1] = 4
    readRefuses(row, readRecord, 'BadOutcome')
  }
})

test('records: the writer refuses what the read would refuse', () => {
  const cases: [LogRecord, Why][] = [
    [rec({ seq: 2 ** 53 }), 'UnsafeNumber'],
    [rec({ seq: -1 }), 'Unencodable'],
    [rec({ more: bytes('00') }), 'EmptyFlags'],
    [rec({ more: bytes('81') }), 'Unencodable'],
    [rec({ more: bytes('0101') }), 'Unencodable'],
    [{ ...rec(), body: { kind: 'skipped', code: 7, bits: 0 } }, 'MustUnderstand'],
    [{ ...rec(), body: { kind: 'outcome', numbers: { stream: 1n, number: 1, floor: 1 }, rows: ['u1'], outcome: { kind: 'refusal', code: 0 } } }, 'BadOutcome'],
    [{ ...rec(), body: { kind: 'outcome', numbers: { stream: 1n, number: 1, floor: 1 }, rows: [], outcome: { kind: 'nothing' } } }, 'EmptyKey'],
    [{ ...rec(), body: { kind: 'outcome', numbers: { stream: 1n, number: 1, floor: 1 }, rows: ['eu', 'u1'], outcome: { kind: 'nothing', room: true } } }, 'BadOutcome'],
    [{ ...rec(), body: { kind: 'change', numbers: { stream: 2n ** 64n, number: 1, floor: 1 }, change: { type: 'update', rows: ['u'], path: [], at: null, value: 1 } } }, 'Unencodable'],
    [{ ...rec(), body: { kind: 'change', numbers: { stream: 5 as unknown as bigint, number: 1, floor: 1 }, change: { type: 'update', rows: ['u'], path: [], at: null, value: 1 } } }, 'Unencodable'],
    [{ ...rec(), body: { kind: 'change', numbers: { stream: 1n, number: 2 ** 53, floor: 1 }, change: { type: 'update', rows: ['u'], path: [], at: null, value: 1 } } }, 'UnsafeNumber'],
    // A floor alone past 2^53 on a plain stream: never written as 0.
    [{ ...rec(), body: { kind: 'change', numbers: { stream: 1n, number: 1, floor: 2 ** 53 }, change: { type: 'update', rows: ['u'], path: [], at: null, value: 1 } } }, 'UnsafeNumber'],
    [{ ...rec(), body: { kind: 'outcome', numbers: { stream: 1n, number: 1, floor: 2 ** 53 }, rows: ['u1'], outcome: { kind: 'nothing' } } }, 'UnsafeNumber'],
    // A number past 2^53 is refused only after the record's other checks, as the read has it.
    [rec({ seq: 2 ** 53 }, { rows: ['\ud800'] }), 'NotUtf8'],
    [rec({ seq: 2 ** 53 }, { value: 'a\ud800' }), 'NotUtf8'],
    [{ ...rec(), body: { kind: 'outcome', numbers: { stream: 1n, number: 2 ** 53, floor: 2 ** 53 }, rows: ['u1'], outcome: { kind: 'refusal', code: 0 } } }, 'BadOutcome'],
  ]
  for (const [r, why] of cases) {
    const w = new Writer()
    w.u8(3)
    refuses(() => putRecord(w, r), why)
    assert.equal(w.n, 1)
  }
})

test('records: bit 6 must match the stream, and a number past 2^53 is refused only after wire\'s checks', () => {
  const plain = write((w) => putRecord(w, rec()))
  const marked = plain.slice()
  marked[1] = (marked[1] as number) | 0x40
  readRefuses(marked, readRecord, 'BadMark')
  // A bare mark's kind byte on a plain stream: BadMark after the numbers; without bit 6, BadKind.
  const bare = write((w) => putRecord(w, rec()))
  bare[1] = 0x48
  readRefuses(bare, readRecord, 'BadMark')
  bare[1] = 0x08
  readRefuses(bare, readRecord, 'BadKind')
  // A slot sequence of 2^53: wire takes it; the client refuses it by its own name.
  const wide = (tail: string): Uint8Array => {
    const inner = write((w) => { w.u8(0); w.varintBig(2n ** 53n); w.u64(9n); w.varint(1); w.varint(1); w.raw(bytes(tail)) })
    return write((w) => { w.varint(inner.length); w.raw(inner) })
  }
  readRefuses(wide('0101027531' + '00' + '01'), readRecord, 'UnsafeNumber')
  // The same, with a bad value after it: wire's name wins.
  readRefuses(wide('0101027531' + '00' + '00'), readRecord, 'BadTag')
  readRefuses(bytes('031c0000'), readRecord, 'MustUnderstand')
  readRefuses(bytes('02' + '0000'), readRecord, 'PastEnd')
})

const head: Head = { resource: new Uint8Array(16).fill(1), group: 3, term: 2, base: 5, time: 1700000000000 }

test('batches: a round trip of many records, and a batch written after other bytes', () => {
  const records = Array.from({ length: 40 }, (_, i) => rec({ seq: i }, { value: 'v'.repeat(i * 7) }))
  const w = new Writer(0)
  w.raw(bytes('abcd'))
  putBatch(w, head, records)
  const entry = w.copy().subarray(2)
  assert.deepEqual(readBatch(entry), { head, records })
  const empty = write((x) => putBatch(x, head, []))
  assert.equal(empty.length, 55)
  assert.deepEqual(readBatch(empty), { head, records: [] })
})

test('batches: the writer refuses a head it cannot write, and the read keeps wire\'s order', () => {
  for (const [h, why] of [
    [{ ...head, resource: new Uint8Array(15) }, 'Unencodable'],
    [{ ...head, group: 65536 }, 'Unencodable'],
    [{ ...head, term: 2 ** 53 }, 'UnsafeNumber'],
    [{ ...head, base: 2 ** 53 }, 'UnsafeNumber'],
    [{ ...head, time: 2 ** 53 }, 'UnsafeNumber'],
    [{ ...head, time: -1 }, 'Unencodable'],
  ] as [Head, Why][]) {
    const w = new Writer()
    w.u8(1)
    refuses(() => putBatch(w, h, [rec()]), why)
    assert.equal(w.n, 1)
  }
  // A number past 2^53 in the head or a record is refused once every record is put, as the
  // read refuses it: a record's own fault is named first.
  const lone = rec({}, { rows: ['\ud800'] })
  for (const [h, records, why] of [
    [{ ...head, term: 2 ** 53 }, [rec(), lone], 'NotUtf8'],
    [{ ...head, time: 2 ** 53 }, [rec({}, { value: 'a\ud800' })], 'NotUtf8'],
    [head, [rec({ seq: 2 ** 53 }), rec({}, { value: 'a\ud800' })], 'NotUtf8'],
    [head, [rec({ seq: 2 ** 53 }), rec()], 'UnsafeNumber'],
    [head, {} as unknown as LogRecord[], 'Unencodable'],
  ] as [Head, LogRecord[], Why][]) {
    const w = new Writer()
    w.u8(1)
    refuses(() => putBatch(w, h, records), why)
    assert.equal(w.n, 1)
  }
  const fix = (b: Uint8Array): Uint8Array => {
    const n = b.length - 4
    new DataView(b.buffer, b.byteOffset).setUint32(n, crc32(b, 0, n), true)
    return b
  }
  // A term of 2^53, and a record with a bad tag: wire's name first.
  const wide = write((w) => putBatch(w, head, [rec()]))
  new DataView(wide.buffer).setUint32(26, 0x200000, true)
  refuses(() => readBatch(fix(wide.slice())), 'UnsafeNumber')
  const bent = wide.slice()
  bent[bent.length - 8] = 0x00
  refuses(() => readBatch(fix(bent)), 'BadTag')
  refuses(() => readBatch(bytes('0000')), 'PastEnd')
  // A record's slot sequence of 2^53 in a batch: refused once the batch's records all read.
  const wideRecord = write((w) => putBatch(w, head, [rec({ seq: 2 ** 53 - 1 }), rec()]))
  const at = 51 + 2 // the head, then the record's length and kind
  assert.equal(hex(wideRecord.subarray(at, at + 8)), 'ffffffffffffff0f')
  wideRecord[at + 7] = 0x10
  refuses(() => readBatch(fix(wideRecord.slice())), 'UnsafeNumber')
  wideRecord[wideRecord.length - 8] = 0x00
  refuses(() => readBatch(fix(wideRecord)), 'BadTag')
  // The head's resource id is a copy, never a view of the entry.
  const entry = write((w) => putBatch(w, head, []))
  const got = readBatch(entry)
  entry[4] = 9
  assert.equal(got.head.resource[0], 1)
  const unfixed = write((w) => putBatch(w, head, [rec()]))
  unfixed[30] = (unfixed[30] as number) ^ 1
  refuses(() => readBatch(unfixed), 'BadCrc')
})

test('changes: each key writer leaves the writer as it was when it refuses, and a refused key read leaves its output', () => {
  const lone = 'a' + String.fromCharCode(0xd800)
  const cases: Array<[(w: Writer) => void, string]> = [
    [(w) => putStep(w, lone), 'NotUtf8'],
    [(w) => putSteps(w, ['a', -1]), 'BadStep'],
    [(w) => putKey(w, ['a'], [2 ** 53]), 'StepTooBig'],
    [(w) => putKey(w, ['a', lone], []), 'NotUtf8'],
  ]
  for (const [put, why] of cases) {
    const w = new Writer()
    w.raw(bytes('aabbcc'))
    refuses(() => put(w), why as never)
    assert.equal(hex(w.bytes()), 'aabbcc')
  }
  const out: { rows: Step[], path: Step[] } = { rows: ['kept'], path: ['kept'] }
  readRefuses(bytes('0101016102'), (r) => readKey(r, out), 'PastEnd')
  assert.deepEqual(out, { rows: ['kept'], path: ['kept'] })
})

test('records: kinds 4 and 7 and change type 3 must be understood, in wire\'s order', () => {
  // Kind 3 is an expiry, read as a remove with its reason.
  for (const kind of [0x10, 0x1c, 0x03, 0x07, 0x0f, 0x17]) readRefuses(bytes('03' + hex(Uint8Array.of(kind)) + '0000'), readRecord, 'MustUnderstand')
  // An outcome with change type 3: the type is read first, as wire reads it.
  readRefuses(bytes('03' + '07' + '0000'), readRecord, 'MustUnderstand')
})

test('C-codec: subscribe.42 switched off steps over a must-understand code, and on refuses it', () => {
  const kind7 = bytes('04' + '1c' + '05' + 'aabb')
  try {
    switchOff('subscribe.42')
    const r = new Reader(kind7)
    assert.deepEqual(readRecord(r).body, { kind: 'skipped', code: 7, bits: 0 })
    assert.ok(r.done())
    assert.ok(offHits() > 0, 'the marker was not reached')
  } finally { switchAllOn() }
  readRefuses(kind7, readRecord, 'MustUnderstand')
})

test('records: a plain stream\'s number or floor reads as a number, and from 2^53 on as a bigint', () => {
  const wide = (number: bigint, floor: bigint): Uint8Array => {
    const inner = write((w) => { w.u8(0); w.varint(5); w.u64(9n); w.varintBig(number); w.varintBig(floor); w.raw(bytes('0101027531' + '00' + '01')) })
    return write((w) => { w.varint(inner.length); w.raw(inner) })
  }
  for (const [number, floor] of [[2n ** 53n, 1n], [1n, 2n ** 53n], [2n ** 64n - 1n, 2n ** 64n - 1n], [2n ** 53n - 1n, 2n ** 53n - 1n]] as const) {
    const b = wide(number, floor)
    const r = readRecord(new Reader(b))
    const kept = (v: bigint): number | bigint => v < 2n ** 53n ? Number(v) : v
    assert.deepEqual((r.body as { numbers: unknown }).numbers, { stream: 9n, number: kept(number), floor: kept(floor) })
    assert.deepEqual(write((w) => putRecord(w, r)), b, 'written back as it came')
  }
})

test('records: bit 6 is checked where wire checks it, after the numbers', () => {
  const b = write((w) => putRecord(w, rec()))
  b[1] = (b[1] as number) | 0x40
  const cut = b.slice(0, 6)
  cut[0] = 5
  readRefuses(cut, readRecord, 'PastEnd')
})

const DERIVER = (1n << 63n) | (0x10d39cf61f152e4an & ((1n << 51n) - 1n)) << 12n | 7n

test('records: a deriver\'s stream marks its change, outcome and bare mark, and no other stream does', () => {
  const numbers = { mark: true, stream: DERIVER, number: 300n * 256n + 1n, floor: 300n * 256n + 1n } as const
  const change = rec({ body: { kind: 'change', numbers, change: { type: 'update', rows: ['u1'], path: [], at: null, value: 5 } } })
  const outcome = rec({ body: { kind: 'outcome', numbers, rows: ['u1'], outcome: { kind: 'refusal', code: 7 } } })
  const bare = rec({ body: { kind: 'mark', numbers: { ...numbers, number: 300n * 256n + 255n, floor: 300n * 256n + 255n }, slot: 9 } })
  for (const r of [change, outcome, bare]) {
    const b = write((w) => putRecord(w, r))
    assert.equal((b[1] as number) & 0x40, 0x40, 'bit 6 is not set on a deriver\'s record')
    assert.deepEqual(readRecord(new Reader(b)), r)
  }
  assert.equal(hex(write((w) => putRecord(w, { ...bare, seq: 7 }))), '1248' + '07' + '07a0e452f161cfb9' + 'ffd904' + 'ffd904' + '0900', 'not record-bare-mark\'s bytes')
  // A plain stream never sets bit 6.
  assert.equal((write((w) => putRecord(w, rec()))[1] as number) & 0x40, 0)
})

test('records: the writer refuses numbers whose mark is not the stream\'s, and a bare mark it cannot write as one', () => {
  const w = new Writer()
  w.u8(1)
  const marks = (stream: bigint) => ({ mark: true as const, stream, number: 255n, floor: 255n })
  const bare = (numbers: LogRecord['body'] extends infer B ? B extends { kind: 'mark', numbers: infer N } ? N : never : never, slot: number): LogRecord => rec({ body: { kind: 'mark', numbers, slot } })
  refuses(() => putRecord(w, bare({ stream: 9n, number: 255, floor: 255 }, 9)), 'BadMark')
  refuses(() => putRecord(w, bare(marks(9n), 9)), 'BadMark')
  refuses(() => putRecord(w, bare({ stream: DERIVER, number: 255, floor: 255 }, 9)), 'BadMark')
  refuses(() => putRecord(w, bare(marks(DERIVER), 4096)), 'BadSlot')
  refuses(() => putRecord(w, bare(marks(DERIVER), -1)), 'Unencodable')
  refuses(() => putRecord(w, bare(marks(DERIVER), 0.5)), 'Unencodable')
  refuses(() => putRecord(w, bare({ ...marks(DERIVER), number: 1n << 64n }, 9)), 'Unencodable')
  refuses(() => putRecord(w, bare({ ...marks(DERIVER), floor: 5 as unknown as bigint }, 9)), 'Unencodable')
  // The writer's order: BadMark before BadSlot and before a slot sequence of 2^53.
  refuses(() => putRecord(w, bare({ stream: 9n, number: 255, floor: 255 }, 4096)), 'BadMark')
  refuses(() => putRecord(w, { ...bare({ stream: 9n, number: 255, floor: 255 }, 9), seq: 2 ** 53 }), 'BadMark')
  // `mark: false` says the same as no mark.
  const plainFalse: LogRecord = rec({ body: { kind: 'change', numbers: { mark: false, stream: 9n, number: 3, floor: 2 }, change: { type: 'update', rows: ['u1'], path: ['name'], at: null, value: 'ab' } } })
  assert.equal(hex(write((v) => putRecord(v, plainFalse))), hex(write((v) => putRecord(v, rec()))))
  // A change or outcome: numbers that say mark on a plain stream, or not on a deriver's.
  refuses(() => putRecord(w, rec({ body: { kind: 'change', numbers: marks(9n), change: { type: 'update', rows: ['u'], path: [], at: null, value: 1 } } })), 'BadMark')
  refuses(() => putRecord(w, rec({ body: { kind: 'outcome', numbers: { stream: DERIVER, number: 1, floor: 1 }, rows: ['u'], outcome: { kind: 'nothing' } } })), 'BadMark')
  assert.equal(w.n, 1)
})

test('records: a bare mark\'s slot past 4,095 is refused, and every slot round trips', () => {
  const bareAt = (slot: number, number = 255n): LogRecord => rec({ body: { kind: 'mark', numbers: { mark: true, stream: DERIVER, number, floor: number }, slot } })
  for (const slot of [0, 255, 256, 4095]) {
    const b = write((w) => putRecord(w, bareAt(slot)))
    assert.deepEqual(readRecord(new Reader(b)), bareAt(slot))
  }
  const past = write((w) => putRecord(w, bareAt(4095)))
  past[past.length - 1] = 0x10
  past[past.length - 2] = 0x00
  readRefuses(past, readRecord, 'BadSlot')
  // A slot past 4,095 is refused before a slot sequence of 2^53, as wire refuses it.
  const wideSeq = write((w) => {
    const inner = write((v) => { v.u8(0x48); v.varintBig(2n ** 53n); v.u64(DERIVER); v.varint(255); v.varint(255); v.u16(4096) })
    w.varint(inner.length)
    w.raw(inner)
  })
  readRefuses(wideSeq, readRecord, 'BadSlot')
  // The output slot's own read leaves the reader where it was.
  const r = new Reader(bytes('0010'))
  refuses(() => readOutputSlot(r), 'BadSlot')
  assert.equal(r.at, 0)
})

test('records: a mark past 2^53 reads whole, as a bigint, up to 2^64 - 1', () => {
  // A source sequence past 2^45 makes a mark past 2^53 (server/derive/DESIGN.md 2.2).
  for (const number of [2n ** 53n + 1n, 2n ** 53n + 255n, 2n ** 64n - 1n]) {
    const numbers = { mark: true, stream: DERIVER, number, floor: number } as const
    // A marked change and outcome as well as a bare mark: most records on a derived slot are changes.
    for (const body of [
      { kind: 'change', numbers, change: { type: 'update', rows: ['u1'], path: [], at: null, value: 5 } },
      { kind: 'outcome', numbers, rows: ['u1'], outcome: { kind: 'nothing' } },
      { kind: 'mark', numbers, slot: 9 },
    ] as const) {
      const r = rec({ body: body as LogRecord['body'] })
      const b = write((w) => putRecord(w, r))
      assert.deepEqual(readRecord(new Reader(b)), r)
    }
  }
})

test('records: BadMark is refused before the body is read, as wire refuses it', () => {
  // Bit 6 on a plain stream with a bad value after: BadMark, not BadTag.
  const bad = write((w) => putRecord(w, rec({}, { value: 1 })))
  bad[1] = (bad[1] as number) | 0x40
  bad[bad.length - 2] = 0x0c
  readRefuses(bad, readRecord, 'BadMark')
  // A bare mark on a plain stream with a slot past 4,095: BadMark, not BadSlot.
  const bare = write((w) => {
    const inner = write((v) => { v.u8(0x48); v.varint(1); v.u64(9n); v.varint(255); v.varint(255); v.u16(4096) })
    w.varint(inner.length)
    w.raw(inner)
  })
  readRefuses(bare, readRecord, 'BadMark')
})

test('records: a bare mark\'s kind byte takes no type, no at, and no more flags', () => {
  const head = (kind: number, more = ''): Uint8Array => write((w) => {
    const inner = write((v) => { v.u8(kind); v.raw(bytes(more)); v.varint(7); v.u64(DERIVER); v.varint(255); v.varint(255); v.u16(9) })
    w.varint(inner.length)
    w.raw(inner)
  })
  for (const kind of [0x49, 0x4a, 0x68, 0x69]) readRefuses(head(kind), readRecord, 'BadKind')
  readRefuses(head(0x4b), readRecord, 'MustUnderstand')
  // No bare mark sets a more flag (SHAPES 5.2): BadKind, both ways.
  const withMore = rec({ seq: 7, more: bytes('01'), body: { kind: 'mark', numbers: { mark: true, stream: DERIVER, number: 255n, floor: 255n }, slot: 9 } })
  refuses(() => putRecord(new Writer(), withMore), 'BadKind')
  readRefuses(head(0xc8, '01'), readRecord, 'BadKind')
  const plain = { ...withMore, more: new Uint8Array(0) }
  assert.equal(hex(head(0x48)), hex(write((w) => putRecord(w, plain))))
  assert.deepEqual(readRecord(new Reader(head(0x48))), plain)
})

test('records: the tail and the more flags are copies, never views of the frame', () => {
  const frame = write((w) => putRecord(w, rec({ more: bytes('01'), tail: bytes('050aaabb') })))
  const got = readRecord(new Reader(frame))
  frame.fill(0)
  assert.equal(hex(got.tail), '050aaabb')
  assert.equal(hex(got.more), '01')
})

test('records: an expiry (kind 3) reads as the remove of a whole row with its reason, and each other form is refused by wire\'s name', () => {
  // spec/SURFACE.md 5.13 pick 3; wire's tests/ttl.rs T3. The slot leader's own stream, its number
  // and floor the slot sequence.
  const numbers = { stream: 0n, number: 8, floor: 8 }
  const expiry = (reason: LogRecord['reason'], rows = ['l']): LogRecord => ({
    seq: 8, more: new Uint8Array(0), tail: new Uint8Array(0), reason,
    body: { kind: 'change', numbers, change: { type: 'remove', rows, path: [], at: null, value: undefined } },
  })
  for (const reason of ['ttl', 'max', 'where', 'session'] as const) {
    const b = write((w) => putRecord(w, expiry(reason)))
    assert.equal(b[1], 2 | (3 << 2), 'the one kind byte: a remove of record kind 3')
    assert.equal(b[b.length - 1], ['ttl', 'max', 'where', 'session'].indexOf(reason) + 1, 'the reason, last')
    const r = new Reader(b)
    assert.deepEqual(readRecord(r), expiry(reason))
    assert.ok(r.done())
  }
  // As wire's golden file msg-delta-expiry has it.
  assert.equal(hex(write((w) => putRecord(w, expiry('ttl')))), '120e08000000000000000008080101016c0001')
  const good = write((w) => putRecord(w, expiry('ttl')))
  const at = (i: number, v: number): Uint8Array => { const b = good.slice(); b[i] = v; return b }
  // The reason: 0 and 5 and up are BadOutcome.
  for (const v of [0, 5, 255]) readRefuses(at(good.length - 1, v), readRecord, 'BadOutcome')
  // Any other kind byte of kind 3: an update, `at`, more flags; change type 3 stays MustUnderstand.
  for (const k of [0x0c, 0x0d, 0x2e, 0x8e]) readRefuses(at(1, k), readRecord, 'BadKind')
  readRefuses(at(1, 0x0f), readRecord, 'MustUnderstand')
  // Bit 6 against a plain stream: BadKind, the kind byte read first.
  readRefuses(at(1, 0x4e), readRecord, 'BadKind')
  // A field path: BadOutcome.
  const path = write((w) => { const inner = write((v) => { v.u8(0x0e); v.varint(8); v.u64(0n); v.varint(8); v.varint(8); v.raw(bytes('0101016c' + '010101' + '61' + '01')) }); w.varint(inner.length); w.raw(inner) })
  readRefuses(path, readRecord, 'BadOutcome')
  // The writer refuses what the read refuses.
  refuses(() => putRecord(new Writer(), expiry('later' as never)), 'BadOutcome')
  refuses(() => putRecord(new Writer(), { ...expiry('ttl'), more: bytes('01') }), 'BadKind')
  const upd = expiry('ttl')
  refuses(() => putRecord(new Writer(), { ...upd, body: { kind: 'change', numbers, change: { type: 'update', rows: ['l'], path: [], at: null, value: 1 } } }), 'BadKind')
  refuses(() => putRecord(new Writer(), { ...upd, body: { kind: 'change', numbers, change: { type: 'remove', rows: ['l'], path: ['a'], at: null, value: undefined } } }), 'BadOutcome')
})

test('records: the writer refuses an expiry on a deriver\'s stream, whose kind byte the read refuses', () => {
  const rec: LogRecord = {
    seq: 8, more: new Uint8Array(0), tail: new Uint8Array(0), reason: 'ttl',
    body: { kind: 'change', numbers: { mark: true, stream: 1n << 63n, number: 8n, floor: 8n }, change: { type: 'remove', rows: ['l'], path: [], at: null, value: undefined } },
  }
  putRefuses(putRecord, rec, 'BadKind')
})

test('records: a whole-row set\'s row end (field 12) and its length (field 15) ride in the tail, behind more-flags bit 0', () => {
  for (const [end, length] of [[1, 1], [1, 30_000], [6_001, 6_000], [2 ** 40, 2 ** 40 - 5], [2 ** 53 - 1, 2 ** 53 - 1]]) {
    const tail = write((w) => { w.varint(end as number); w.varint(length as number) })
    const r = rec({ more: bytes('01'), tail }, { path: [], value: { a: 1 } })
    const b = write((w) => putRecord(w, r))
    assert.equal((b[1] as number) & 0x80, 0x80)
    assert.equal(b[2], 0x01)
    const back = readRecord(new Reader(b))
    assert.deepEqual(back, r)
    assert.deepEqual([expiryOf(back), lengthOf(back)], [end, length])
  }
  assert.deepEqual([expiryOf(rec()), lengthOf(rec())], [null, null], 'no bit 0: no end')
  assert.deepEqual([expiryOf(rec({ more: bytes('02'), tail: bytes('05') })), lengthOf(rec({ more: bytes('02'), tail: bytes('0506') }))], [null, null], 'another bit: no end')
})

/** Field 13's bytes: a lock's name as text, then its token as a position. */
const lockBytes = (name: string, epoch: number, seq: number): Uint8Array => write((w) => { putText(w, name); putPosition(w, epoch, seq) })

test('records: a lock (field 13) rides in the tail behind more-flags bit 2, after field 12 and before field 15', () => {
  const lock = lockBytes('job', 1, 5)
  const [end, length] = [write((w) => w.varint(1000)), write((w) => w.varint(400))]
  for (const [more, tail, ending, len] of [['04', lock, null, null], ['05', new Uint8Array([...end, ...lock, ...length]), 1000, 400]] as const) {
    const r = rec({ more: bytes(more), tail }, { path: [], value: null })
    const back = readRecord(new Reader(write((w) => putRecord(w, r))))
    assert.deepEqual(back, r)
    assert.deepEqual(lockOf(back), { name: 'job', token: { epoch: 1, seq: 5 } })
    assert.deepEqual([expiryOf(back), lengthOf(back)], [ending, len])
  }
  // A remove of nothing under a lock: record-nothing-lock's bytes.
  const nothing: LogRecord = { seq: 6, more: bytes('04'), body: { kind: 'outcome', numbers: { stream: 9n, number: 4, floor: 4 }, rows: ['u1'], outcome: { kind: 'nothing' } }, tail: lock }
  const b = write((w) => putRecord(w, nothing))
  assert.equal(hex(b), '1a' + '84' + '04' + '06' + '0900000000000000' + '04' + '04' + '010102753100' + '02' + '036a6f62' + '0105')
  assert.deepEqual(lockOf(readRecord(new Reader(b))), { name: 'job', token: { epoch: 1, seq: 5 } })
  assert.equal(lockOf(rec()), null, 'no bit 2: no lock')
  assert.equal(lockOf(rec({ more: bytes('01'), tail: bytes('0506') })), null, 'bit 0 alone: no lock')
})

test('records: a tie (more-flags bit 1) rides with no field on a whole-row update, beside an end and a lock', () => {
  const lock = lockBytes('job', 1, 5)
  const end = write((w) => { w.varint(1000); w.varint(400) })
  const cases = [['02', new Uint8Array(0)], ['03', end], ['06', lock], ['07', new Uint8Array([...end.subarray(0, 2), ...lock, ...end.subarray(2)])]] as const
  for (const [more, tail] of cases) {
    const r = rec({ more: bytes(more), tail }, { path: [], value: { at: 1 } })
    const back = readRecord(new Reader(write((w) => putRecord(w, r))))
    assert.deepEqual(back, r)
    assert.equal(tiedOf(back), true)
    assert.equal(expiryOf(back), more === '03' || more === '07' ? 1000 : null)
  }
  assert.equal(tiedOf(rec({}, { path: [] })), false, 'no bit 1: no tie')
  assert.equal(tiedOf(rec({ more: bytes('01'), tail: end }, { path: [] })), false, 'bit 0 alone: no tie')
})

test('records: a more flag a kind never sets is BadKind, and fields 12, 13 and 15 read strictly, both ways', () => {
  const lock = lockBytes('job', 0, 7)
  const numbers = { stream: 1n, number: 1, floor: 1 }
  const outcome = (o: Outcome, more: string, tail: Uint8Array): LogRecord => ({ seq: 1, more: bytes(more), body: { kind: 'outcome', numbers, rows: o.kind === 'nothing' && o.room ? ['g1'] : ['u1'], outcome: o }, tail })
  const tied = (stream: bigint, change: Partial<Change>): LogRecord => ({ seq: 1, more: bytes('02'), tail: new Uint8Array(0), body: { kind: 'change', numbers: { stream, number: 1, floor: 1 }, change: { type: 'update', rows: ['u1'], path: [], at: null, value: 1, ...change } } })
  const cases: [LogRecord, Why][] = [
    [rec({ more: bytes('02'), tail: lock }), 'BadKind'],
    [rec({ more: bytes('02') }), 'BadKind'],
    [tied(0n, {}), 'BadKind'],
    [tied(9n, { type: 'insert' }), 'BadKind'],
    [tied(9n, { type: 'remove', value: undefined }), 'BadKind'],
    [tied(9n, { type: 'insert', rows: ['#groups', 7], at: 2 }), 'BadKind'],
    [outcome({ kind: 'nothing' }, '02', new Uint8Array(0)), 'BadKind'],
    [outcome({ kind: 'nothing' }, '06', lock), 'BadKind'],
    [rec({ more: bytes('08'), tail: lock }), 'BadKind'],
    [rec({ more: bytes('40'), tail: lock }), 'BadKind'],
    [rec({ more: bytes('8104'), tail: lock }), 'BadKind'],
    [outcome({ kind: 'nothing' }, '01', bytes('05')), 'BadKind'],
    [outcome({ kind: 'nothing' }, '05', new Uint8Array([5, ...lock])), 'BadKind'],
    [outcome({ kind: 'refusal', code: 50 }, '04', lock), 'BadKind'],
    [outcome({ kind: 'call-taken' }, '04', lock), 'BadKind'],
    [outcome({ kind: 'nothing', room: true }, '04', lock), 'BadKind'],
    [{ seq: 1, more: bytes('04'), body: { kind: 'mark', numbers: { mark: true, stream: 1n << 63n, number: 1n, floor: 1n }, slot: 9 }, tail: lock }, 'BadKind'],
    [rec({ more: bytes('01') }), 'PastEnd'],
    [rec({ more: bytes('04') }), 'PastEnd'],
    [rec({ more: bytes('04'), tail: lock.subarray(0, -1) }), 'PastEnd'],
    [rec({ more: bytes('05'), tail: bytes('05') }), 'PastEnd'],
    // Field 12, an end of 0, which no stamp makes; field 15, the end's length: none after the end, 0,
    // or past 2^53 - 1 (spec/SURFACE.md 5.13 pick 4).
    [rec({ more: bytes('01'), tail: bytes('0001') }), 'BadTtl'],
    [rec({ more: bytes('05'), tail: new Uint8Array([0, ...lock, 1]) }), 'BadTtl'],
    [rec({ more: bytes('01'), tail: bytes('05') }), 'BadTtl'],
    [rec({ more: bytes('03'), tail: bytes('05') }, { path: [] }), 'BadTtl'],
    [rec({ more: bytes('05'), tail: new Uint8Array([5, ...lock]) }), 'BadTtl'],
    [rec({ more: bytes('01'), tail: bytes('0500') }), 'BadTtl'],
    [rec({ more: bytes('01'), tail: bytes('058080808080808010') }), 'BadTtl'],
    [rec({ more: bytes('04'), tail: bytes('01ff0000') }), 'NotUtf8'],
    [rec({ more: bytes('04'), tail: bytes('00808080801000') }), 'EpochTooBig'],
  ]
  for (const [r, why] of cases) {
    const w = new Writer()
    w.u8(3)
    refuses(() => putRecord(w, r), why)
    assert.equal(w.n, 1)
    // The same bytes laid out by hand, as the writer would put them, are refused by the read.
    const lay = write((v) => {
      const inner = write((x) => {
        const body = r.body
        const kind = body.kind === 'change' ? 0x80 | changeBits(body.change) : body.kind === 'outcome' ? 0x84 : 0xc8
        x.u8(kind)
        x.raw(r.more)
        x.varint(r.seq)
        if (body.kind === 'mark') {
          x.u64(body.numbers.stream)
          x.varintBig(body.numbers.number as bigint)
          x.varintBig(body.numbers.floor as bigint)
          x.u16(body.slot)
        } else if (body.kind !== 'skipped') {
          x.u64(body.numbers.stream)
          x.varint(body.numbers.number as number)
          x.varint(body.numbers.floor as number)
          if (body.kind === 'change') putChange(x, body.change)
          else {
            putSteps(x, body.rows)
            x.varint(0)
            const o = body.outcome
            if (o.kind === 'refusal') x.raw(new Uint8Array([1, o.code]))
            else x.u8(o.kind === 'call-taken' ? 3 : o.room ? 4 : 2)
          }
        }
        x.raw(r.tail)
      })
      v.varint(inner.length)
      v.raw(inner)
    })
    readRefuses(lay, readRecord, why)
  }
})
