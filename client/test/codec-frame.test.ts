// Frames (SHAPES 7.1, 7.2) and cursors (3.3), beyond the golden files: the writer's checks and
// the order of the read's, the cap, and what a refusal leaves.
import { test } from 'node:test'
import assert from 'node:assert/strict'
import { Reader, Writer, Refused } from '../src/codec/num.ts'
import { crc32 } from '../src/codec/crc.ts'
import { CAP, DOOR, CREDIT, HEAD, PING, END, SUB, VOTE, REPAIRED, beginFrame, putMessage, readFrame, readHead, readMessage, sealFrame } from '../src/codec/frame.ts'
import { type GroupAt, type Place, type SlotAt, checkCursor, putCursor, putSlots, readCursor, readCursorLoose, readSlots } from '../src/codec/cursor.ts'
import { hex, bytes, refuses, readRefuses, write } from './bytes.ts'

/** A PING, retiring, at 1,700,000,000,000 ms: its message as it stands. */
const putPing = (w: Writer): void => putMessage(w, { verb: PING, flags: 2, body: bytes('0068e5cf8b010000') })

/** A sealed frame of a PING and an END, as the client's link step would make it. */
const frame = (version = 1): Uint8Array => write((w) => {
  beginFrame(w)
  putPing(w)
  putMessage(w, { verb: END, flags: 0, body: bytes('018f') })
  sealFrame(w, version)
})

test('frames: messages written then sealed read back, the header first', () => {
  const b = frame()
  assert.deepEqual(readHead(b), { version: 1, len: b.length - HEAD, crc: new DataView(b.buffer).getUint32(8, true) })
  const f = readFrame(b)
  assert.equal(f.version, 1)
  assert.deepEqual(f.messages.map((m) => [m.verb, m.flags, hex(m.body)]), [[PING, 2, '0068e5cf8b010000'], [END, 0, '018f']])
  // The checksum is over the header's first eight bytes, then the body.
  const plain = Uint8Array.of(...b.subarray(0, 8), ...b.subarray(HEAD))
  assert.equal(new DataView(b.buffer).getUint32(8, true), crc32(plain))
  // A later version reads: the link, not the frame, says which versions it speaks.
  assert.equal(readFrame(frame(2)).version, 2)
  // A body is a view of the frame's bytes.
  const m = readFrame(b).messages[1]
  assert.equal(m?.body.buffer, b.buffer)
})

test('frames: the seal refuses what the read refuses, and leaves the writer as it was', () => {
  const sealed = (put: (w: Writer) => void): Writer => {
    const w = new Writer(0)
    beginFrame(w)
    put(w)
    return w
  }
  const cases: [(w: Writer) => void, Parameters<typeof refuses>[1], number?, number?][] = [
    [() => {}, 'BadLength'],
    [(w) => putPing(w), 'TooBig', 1, 13],
    [(w) => putPing(w), 'Unencodable', 256],
    [(w) => { putPing(w); w.raw(bytes('05000000000000')) }, 'BadVerb'],
    [(w) => w.raw(bytes('1000' + '00000000')), 'VerbNotYet'],
    [(w) => w.raw(bytes('3010' + '00000000')), 'BadFlags'],
    [(w) => w.raw(bytes('3300' + '05000000' + '01')), 'PastEnd'],
    [(w) => w.raw(bytes('33')), 'PastEnd'],
  ]
  for (const [put, why, version = 1, cap = CAP] of cases) {
    const w = sealed(put)
    const before = hex(w.bytes())
    refuses(() => sealFrame(w, version, cap), why, String(why))
    assert.equal(hex(w.bytes()), before, `${why}: the seal changed the writer`)
  }
  // Exactly at the cap seals and reads; one past is refused both ways.
  const w = sealed((x) => putPing(x))
  sealFrame(w, 1, 14)
  assert.equal(readFrame(w.bytes(), 14).messages.length, 1)
  refuses(() => readFrame(w.bytes(), 13), 'TooBig')
})

test('frames: a message is put as it stands only with a verb read here and its named flags', () => {
  const w = new Writer()
  w.u8(9)
  for (const [verb, flags, why] of [
    [DOOR, 0, 'VerbNotYet'], [VOTE, 0, 'VerbNotYet'], [REPAIRED, 0, 'VerbNotYet'], [CREDIT, 1, 'BadFlags'],
    [0x05, 0, 'BadVerb'], [0x40, 0, 'BadVerb'], [0x00, 0, 'BadVerb'],
    [SUB, 16, 'BadFlags'], [PING, 4, 'BadFlags'], [0x21, 0x80, 'BadFlags'], [0x20, 2, 'BadFlags'],
    [256, 0, 'Unencodable'], [PING, -1, 'Unencodable'],
  ] as const) {
    refuses(() => putMessage(w, { verb, flags, body: new Uint8Array(0) }), why, `verb ${verb} flags ${flags}`)
  }
  refuses(() => putMessage(w, { verb: PING, flags: 0, body: [1] as unknown as Uint8Array }), 'Unencodable')
  assert.equal(w.n, 1)
  putMessage(w, { verb: 0x21, flags: 0x7f, body: bytes('0102') })
  assert.equal(hex(w.bytes()), '09' + '217f' + '02000000' + '0102')
})

test('frames: the read checks the header, then the checksum, then the walk', () => {
  const b = frame()
  // The header's faults come first, in wire's order.
  const bent = (i: number, v: number): Uint8Array => { const c = b.slice(); c[i] = v; return c }
  refuses(() => readFrame(b.subarray(0, 11)), 'PastEnd')
  refuses(() => readFrame(bent(0, 0xf4)), 'BadMagic')
  refuses(() => readFrame(bent(3, 1)), 'NotZero')
  refuses(() => readFrame(bent(7, 1)), 'TooBig')
  refuses(() => readFrame(b.subarray(0, b.length - 1)), 'PastEnd')
  refuses(() => readFrame(Uint8Array.of(...b, 0)), 'Trailing')
  // Two faults in the header: wire's order names the first. The magic before the reserved
  // field, the reserved field before a length of 0, and each before bytes that are missing.
  const two = (...set: [number, number][]): Uint8Array => { const c = b.slice(); for (const [i, v] of set) c[i] = v; return c }
  refuses(() => readFrame(two([0, 0xf4], [3, 1])), 'BadMagic')
  refuses(() => readFrame(two([0, 0xf4], [4, 0])), 'BadMagic')
  refuses(() => readFrame(two([3, 1], [4, 0])), 'NotZero')
  refuses(() => readFrame(two([3, 1], [7, 1])), 'NotZero')
  refuses(() => readHead(Uint8Array.of(0xf4)), 'BadMagic')
  refuses(() => readHead(Uint8Array.of(0xf4, 1, 1, 0)), 'BadMagic')
  refuses(() => readHead(Uint8Array.of(0xf5, 1, 1, 0)), 'NotZero')
  refuses(() => readHead(Uint8Array.of(0xf5, 1, 0, 0, 0, 0, 0, 0)), 'PastEnd')
  // A changed byte in a message is a bad checksum, whatever fault it makes.
  refuses(() => readFrame(bent(HEAD, 0x10)), 'BadCrc')
  refuses(() => readFrame(bent(HEAD + 1, 0x80)), 'BadCrc')
  // With the checksum made right, the walk names the fault.
  const fixed = (c: Uint8Array): Uint8Array => {
    const body = Uint8Array.of(...c.subarray(0, 8), ...c.subarray(HEAD))
    new DataView(c.buffer).setUint32(8, crc32(body), true)
    return c
  }
  refuses(() => readFrame(fixed(bent(HEAD, 0x10))), 'VerbNotYet')
  refuses(() => readFrame(fixed(bent(HEAD + 1, 0x80))), 'BadFlags')
  refuses(() => readFrame(fixed(bent(HEAD + 2, 0x40))), 'PastEnd')
  refuses(() => readFrame(fixed(bent(HEAD + 2, 9))), 'BadVerb')
  // A message's read leaves the reader where it was when it refuses.
  readRefuses(bytes('0300' + '08000000' + '00'), readMessage, 'PastEnd')
  readRefuses(bytes('0304'), readMessage, 'BadFlags')
  readRefuses(bytes('02'), readMessage, 'VerbNotYet')
  const r = new Reader(bytes('3300' + '02000000' + '018f' + 'ee'))
  const m = readMessage(r)
  assert.deepEqual([m.verb, m.flags, hex(m.body)], [END, 0, '018f'])
  assert.equal(r.at, 8)
})

const at = (slot: number, epoch: number, seq: number): SlotAt => ({ slot, at: { epoch, seq } })
const resource = new Uint8Array(16).fill(7)

const group = (g: number, epoch: number, index: number, count = 0): GroupAt => ({ group: g, epoch, index, count })

test('cursors: a row\'s slot and a whole\'s groups round trip; the read and the writer refuse the same forms', () => {
  const all = Array.from({ length: 4096 }, (_, i) => at(i, i % 3, i * 1000))
  const places: Place[] = [at(0, 0, 1), at(4095, 3, 300), [group(0, 0, 0)], [group(0, 0, 300), group(7, 3, 2 ** 40, 12), group(65535, 1, 2 ** 47 - 1)]]
  for (const place of places) {
    const c = { resource, incarnation: 2 ** 53 - 1, place }
    const r = new Reader(write((w) => putCursor(w, c)))
    assert.deepEqual(readCursor(r), c)
    assert.ok(r.done())
  }
  const cases: [SlotAt[], Parameters<typeof refuses>[1]][] = [
    [[], 'BadCursor'],
    [[...all, at(4095, 0, 0)], 'BadCursor'],
    [[at(3, 0, 1), at(3, 0, 2)], 'BadCursor'],
    [[at(9, 0, 1), at(3, 0, 2)], 'BadCursor'],
    [[at(4096, 0, 1)], 'BadSlot'],
    [[at(1.5, 0, 1)], 'Unencodable'],
    [[at(1, 2 ** 16, 1)], 'EpochTooBig'],
    [[at(1, 0, 2 ** 47)], 'SeqTooBig'],
  ]
  for (const [slots, why] of cases) {
    const w = new Writer()
    w.u8(1)
    if (slots.length === 1) refuses(() => putCursor(w, { resource, incarnation: 0, place: slots[0] as SlotAt }), why)
    refuses(() => putSlots(w, slots, false), why, 'slots')
    assert.equal(w.n, 1, `${why}: the writer moved`)
  }
  const wrong: [GroupAt[], Parameters<typeof refuses>[1]][] = [
    [[], 'BadCursor'],
    [[group(3, 0, 1), group(3, 0, 2)], 'BadCursor'],
    [[group(9, 0, 1), group(3, 0, 2)], 'BadCursor'],
    [[group(65536, 0, 1)], 'Unencodable'],
    [[group(1, 2 ** 16, 1)], 'EpochTooBig'],
    [[group(1, 0, 2 ** 47)], 'SeqTooBig'],
    [[group(1, 0, 0, 1)], 'BadCount'],
    [[group(1, 0, 3, 2 ** 53)], 'UnsafeNumber'],
  ]
  for (const [place, why] of wrong) {
    const w = new Writer()
    w.u8(1)
    refuses(() => putCursor(w, { resource, incarnation: 0, place }), why)
    assert.equal(w.n, 1, `${why}: the writer moved`)
  }
  refuses(() => putCursor(new Writer(), { resource: new Uint8Array(15), incarnation: 0, place: at(0, 0, 0) }), 'Unencodable')
  refuses(() => putCursor(new Writer(), { resource, incarnation: -1, place: at(0, 0, 0) }), 'Unencodable')
  // An empty run of slots is legal only where the caller says so, as a SUB's "from now".
  assert.deepEqual(readSlots(new Reader(bytes('00')), true), [])
  readRefuses(bytes('00'), (r) => readSlots(r, false), 'BadCursor')
})

test('cursors: the read\'s order, and an incarnation past 2^53 refused last', () => {
  const good = write((w) => putCursor(w, { resource, incarnation: 2, place: at(0, 0, 1) }))
  const head = hex(good.subarray(0, 18))
  readRefuses(bytes('03' + head.slice(2) + '01' + '0000' + '0001'), readCursor, 'BadCode')
  readRefuses(bytes('00' + head.slice(2) + '01' + '0000' + '0001'), readCursor, 'BadCode')
  // A row's names one slot; a whole's groups rise, each with its place.
  readRefuses(bytes(head + '02' + '0000' + '0001' + '0900' + '0000'), readCursor, 'BadCursor')
  const whole2 = '02' + head.slice(2)
  assert.deepEqual(readCursor(new Reader(bytes(whole2 + '01' + '0700' + '00ac02' + '05'))).place, [group(7, 0, 300, 5)])
  readRefuses(bytes(whole2 + '00'), readCursor, 'BadCursor')
  readRefuses(bytes(whole2 + '02' + '0700' + '0001' + '00' + '0700' + '0002' + '00'), readCursor, 'BadCursor')
  readRefuses(bytes(whole2 + '01' + '0700' + '0000' + '01'), readCursor, 'BadCount')
  readRefuses(bytes(whole2 + '01' + '0700' + '0001'), readCursor, 'PastEnd')
  readRefuses(bytes(whole2 + '01' + '0700' + '0001' + '808080808080' + '8010'), readCursor, 'UnsafeNumber')
  readRefuses(good.subarray(0, 10), readCursor, 'PastEnd')
  // A count past 4,096, however it is written, before any slot is read.
  readRefuses(bytes(head + '8120'), readCursor, 'BadCursor')
  readRefuses(bytes(head + 'ffffffffffffffffff01'), readCursor, 'BadCursor')
  readRefuses(bytes(head + 'ffffffffffffffffff02'), readCursor, 'BigVarint')
  readRefuses(bytes(head + '8000'), readCursor, 'LongVarint')
  // BadSlot is seen before the slots' order.
  readRefuses(bytes('02' + '0900' + '0001' + '0010' + '0001'), (r) => readSlots(r, false), 'BadSlot')
  readRefuses(bytes('02' + '0900' + '0001' + '0900' + '0001'), (r) => readSlots(r, false), 'BadCursor')
  readRefuses(bytes(head + '01' + '0900' + '808004' + '01'), readCursor, 'EpochTooBig')
  // An incarnation of 2^53: wire reads it; the client refuses it, once the slots read.
  const wide = (slots: string): Uint8Array => write((w) => { w.u8(1); w.raw(resource); w.varintBig(2n ** 53n); w.raw(bytes(slots)) })
  readRefuses(wide('01' + '0000' + '0001'), readCursor, 'UnsafeNumber')
  readRefuses(wide('00'), readCursor, 'BadCursor')
  // A cursor that is all of its bytes, as wire's golden reader reads one: the cursor, then
  // Trailing, then the incarnation. A byte after a cursor of incarnation 2^53 is Trailing, as
  // wire names it; the client's own name comes only once that check has passed.
  const whole = (b: Uint8Array): unknown => {
    const r = new Reader(b)
    const c = readCursorLoose(r)
    if (!r.done()) throw new Refused('Trailing')
    checkCursor(c)
    return c
  }
  const incarnation53 = '01' + '01'.repeat(16) + '80808080808080' + '10' + '01' + '0000' + '0000'
  refuses(() => whole(bytes(incarnation53 + 'ff')), 'Trailing')
  refuses(() => whole(bytes(incarnation53)), 'UnsafeNumber')
  readRefuses(bytes(incarnation53 + 'ff'), readCursor, 'UnsafeNumber')
  const loose = new Reader(bytes(incarnation53 + 'ff'))
  assert.equal(readCursorLoose(loose).incarnation, Infinity)
  assert.equal(loose.at, 30)
  readRefuses(bytes('03' + incarnation53.slice(2)), readCursorLoose, 'BadCode')
  refuses(() => putCursor(new Writer(), { resource, incarnation: 2 ** 53, place: at(0, 0, 0) }), 'UnsafeNumber')
  refuses(() => putCursor(new Writer(), { resource, incarnation: 2 ** 53, place: [] }), 'BadCursor')
  // The resource id is a copy, never a view of the bytes.
  const c = readCursor(new Reader(good))
  good[1] = 0
  assert.equal(c.resource[0], 7)
})
